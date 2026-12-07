// KMP 学习区 · 「全量制作页面位图」的单例任务执行器（需求 C · 批 C1）
//
// ── 它解决什么 ──────────────────────────────────────────────────────────
// 需求原话（master）：「在上传时就一起把制作过程全部完成，而不是等到用户使用时
// 再制作，这会严重影响体验」。
// 在这之前，页面位图的**唯一生产者**是阅读页的 `Reader.savePageBitmap`（滚到哪存到哪）
// ⇒ 用户每翻到一段没读过的内容，都要现场走一次 pdf.js 光栅化（实测未缓存区滚动
// 8 秒 45 页会产生 **42 个 longtask / 累计 2684 ms**，几乎一页一个）。
// 本模块把这件事挪到**导入之后**一次做完：做完全本 ⇒ 阅读页永远命中磁盘位图
// ⇒ 既不必读那 71 MB 的 PDF 字节，也不必现场渲染。
//
// ── 为什么是**模块级单例**，而不是页面里的一个对象 ──────────────────────
// 与批 J3 的 `ocr-job.ts` 同一条理由：页面（`pages/Study.ts` / `pages/Reader.ts`）
// 会随路由**卸载**。循环写在页面实例里，卸载时要么被显式取消（那就违背"上传时做完"），
// 要么变成一个没人持有的游离 Promise（看起来还能跑，但状态、进度、取消入口全丢）。
// ⇒ 放模块级：模块的生命周期 = webview 的生命周期 ⇒ 任务与路由**无关**。
//
// ── 为什么不用 `setInterval` / `requestAnimationFrame` 驱动 ─────────────
// 窗口被遮挡 / 最小化时，Chromium 会把这两类回调节流到分钟级。
// 本模块的循环只由 **await 链**推进（IPC 往返 + pdf.js 渲染 + 编码），不走定时器队列。
//
// ── 页序必须 1 → N（不是乱序）──────────────────────────────────────────
// 前几页先做出来 ⇒ 用户中途打开这本书，从第 1 页起就已经全是位图（不必现场渲染）。
// 这是整个设计里唯一一条"不阻塞体验"的机制。
//
// ── 后端：**零新增命令** ───────────────────────────────────────────────
// `study_page_bitmap_put` 已经能吃任意图片字节（Rust 侧 `image::load_from_memory`
// 自己嗅探格式）⇒ 这里递 JPEG 直接可用；`study_job_start/status/update/finish`
// 是既有的任务状态机（批 J1），进度与摘要直接复用它的单分量（页数）。
// ⇒ IPC 面零变化（`tools/audit_invoke_keys.py` 零新增、`tests/ipc_contract.rs` 零改动）。
// ⚠ 不做：给 `job.rs` 的 `text_done`/`text_total` 改名。它现在确实名不副实
//   （位图任务里没有"文字"），但改名要动 4 条命令的线上 JSON + 5 个单测，
//   收益只是措辞 ⇒ 已登记在计划文件里，本批不动。
//
// ── ⚠ 已知边界（如实记，不粉饰）─────────────────────────────────────────
// ① **已消失**（批 2）：旧实现里「pdf.js 把页面画进 canvas 是主线程工作 ⇒ 每页 60–100 ms
//    顿挫」——现在渲染与 JPEG 编码全在 `render/store-raster.worker.ts` 里，界面线程
//    不解析 PDF、不建画布、不编码。**这一条若被改回来（把渲染挪回界面线程），
//    用户会重新经历"整本加工期间整个应用发木"**；钉它的是
//    `mod reader_does_not_start_jobs_tests` 与 `selftest` 的 `bitmap_job_fills_all_pages`。
// ② WebView2 在窗口最小化时**可能**整体暂停渲染进程的调度。真被暂停也不丢进度：
//    已做完的页在 `pages_cache` 里是**冻结落盘**的（存在即跳过），恢复后循环从
//    当前位置继续，不会重跑、不会错位。
//
// ── 两个入口，同一个执行器（批 2：入口 ② 已删）───────────────────────
// ① 导入成功后（`Study.importFiles` / `importPaths`）；
// ② 卡片上的「补齐离线数据」按钮。
// **打开文档不再起任务**（master 拍板：加工只在上传后做，打开就是成品）——
// 那一处曾让用户一边读书一边等了 8 分 14 秒，见 `Reader.ts` 里 `openLazyPdf` 的注释。
// 两者**可能同时发生**（导入完立刻点卡片）⇒ 统一走 `requestBitmapJob()`：
// 幂等（同一份不重复起）+ 排队（同时只有一轮在跑，其余等着）。
// `startBitmapJob()` 保留"忙了就 throw"的语义 —— 那是"调用方保证已经判过忙闲"。

import { log } from "../log";
import {
  studyDocBytes,
  studyDocMeta,
  studyJobFinish,
  studyJobStart,
  studyJobStatus,
  studyJobUpdate,
  studyPageBitmaps,
  type JobStateDto,
} from "./ipc";
import { startStoreRaster, type RasterHandle, type RasterTally } from "./render/store-raster";
import { errText, t } from "../locale";

/**
 * 递后端的「转换程度」。**用户不再选档**（master 拍板 Q4-A：不恢复三档转换程度）
 * ⇒ 这里固定一个值。后端 `job::Degree` 目前对它没有行为差异，它只是状态里的一个字段。
 */
const JOB_DEGREE = "standard";

export type BitmapJobPhase = "running" | "done" | "cancelled" | "failed";

/** 给 UI 的一份只读快照。 */
export interface BitmapJobView {
  docId: string;
  /** 页区间（1-based 闭区间） */
  from: number;
  to: number;
  phase: BitmapJobPhase;
  /** 已走完的页数（含"盘上已有、直接跳过"的），进度的分子 */
  done: number;
  /** 总页数，进度的分母 */
  total: number;
  /**
   * 总进度百分比（0–100）。
   * `null` = 总量还不可知（任务刚起）⇒ UI 必须走**不确定态**，不许画成 0%。
   * 0% 会让用户以为卡住了，而真相是"总量还不知道"。
   */
  percent: number | null;
  label: string;
  /**
   * **本次任务的实际产出**（收尾后才有）。
   *
   * 为什么必须有：任务跑成功 ≠ 用户看得出做了什么。若这份文档的位图早就缓存过，
   * 界面上只写"已完成（1–699 页）"—— 那是**范围**不是**产出**
   * ⇒ 用户看到的是"转了一圈，什么都没变"。
   */
  summary: string | null;
  error: string | null;
}

type Listener = (v: BitmapJobView | null) => void;

/**
 * 本趟**第一张**由后台线程画出来的页的痕迹（自检判据用它钉住渲染尺度）。
 *
 * ⚠ 这是**观测面**而非常规数据：界面线程已经拿不到画布了，若不留这条痕迹，
 *   "长边必须 1600"这条契约就从"可验证"退化成"靠注释保证"。
 *   字段名与 `RasterTally.firstPage` 逐字一致，免得两边各起一套名字。
 */
export interface RasterProof {
  page: number;
  width: number;
  height: number;
  b64Len: number;
  isJpeg: boolean;
}

let current: BitmapJobView | null = null;
/**
 * 每份文档**最后一次收尾时算出的产出摘要**（`toView` 会把它带进快照）。
 *
 * ⚠ 用 Map 而不是单个变量（批 C2 修）：C1 时同时只有一个任务，单槽够用；
 *   但列表页有 N 张卡片、后端也能同时持有 N 份状态 ⇒ 单槽会把 A 文档的摘要
 *   挂到 B 文档的状态上（**串台**，而且界面看着完全正常，查不出来）。
 */
const summaryByDoc = new Map<string, string>();
/** 正在跑的那一个（同时最多一个：串行）。 */
let active: { docId: string; cancel: boolean } | null = null;
/**
 * **正在启动中**的那一个（批 C2 加的占位）。
 *
 * ── 它挡的是什么窗口 ────────────────────────────────────────────────
 * `startBitmapJob` 的第一个 `await` 是 `studyDocBytes()`（读整份文档），
 * 而它把 `active` 设上是在那**之后** ⇒ 从"出队"到"占住"之间存在一段空档。
 * 导入 + 打开 + 卡片按钮三处**同时**触发时，第二次请求正好会落进这段空档
 * ⇒ 又入队一次 ⇒ 同一份文档被做两遍（第二遍全程走"跳过"，白跑几百次 IPC）。
 * 钉它的是判据 `bitmap_job_request_is_idempotent`（连调 3 次，轮数只许 +1）。
 */
let starting: string | null = null;
/** 待办队列（去重）。见 `requestBitmapJob`。 */
const pending: string[] = [];
/** 是否已有一个 `drainQueue` 在跑（保证队列**串行**消费）。 */
let draining = false;
/**
 * **整个队列**（含当前这一轮）跑完的 promise；队列空时为 `null`。见 `bitmapJobIdle`。
 *
 * 为什么需要它（批 C2 冷跑实测）：`startBitmapJob` 的第一个 `await` 是
 * `studyDocBytes()`，在那之前 `running` 还是 `null`。而冷跑时 pdf.js + worker + wasm
 * 首次加载要几百毫秒 ⇒ "已出队但 `running` 还没建立"的空档**真的会被观测到**
 * ⇒ 只看 `running` 的等待会立刻返回，调用方据此以为"任务已经做完了"。
 * 实测症状：冷跑 44 通过 / 2 失败，热跑 46 通过 / 0 失败。
 */
let queueDone: Promise<void> | null = null;
/** 本进程已启动过的任务轮数。**给自检当可见痕迹**：幂等要求每次请求只 +1。 */
let runs = 0;
/**
 * 正在跑的那个循环。
 * ⚠ 单独存一份而不是读 `active`：`active` 在收尾的 `finally` 里就被清空了，
 *   而"这一轮跑到哪了/自检要等它结束"必须在那之后**仍然拿得到**。
 */
let running: Promise<void> | null = null;
/**
 * 当前这一趟的后台线程句柄（取消用）。
 *
 * 为什么要单独存：`cancelBitmapJob()` 是**页面上的按钮**调进来的，它必须能把
 * "停"递到 Worker 里 —— 光设 `active.cancel = true` 只能让界面线程将来不再接手，
 * 后台线程会自顾自画完 699 页（用户点了取消，风扇却还在转）。
 */
let rasterHandle: RasterHandle | null = null;
/**
 * 最近一趟里**第一张由后台线程画出来的页**的自证痕迹。
 *
 * ── 为什么需要它 ──────────────────────────────────────────────────────
 * 渲染搬进 Worker 之后，界面线程**再也拿不到画布**了。旧版自检判据
 * `bitmap_job_fills_all_pages` 是"趁任务句柄还开着，在界面线程再渲一页量长边"——
 * 那条路现在不存在（界面线程不解析 PDF、不建画布）。
 * 若不补这条痕迹，判据只剩"盘上有页"⇒ **尺度漂了（渲 2200 或 800）也照样绿**，
 * 而尺度正是"体积白涨 1.9 倍"和"看着糊"的分界。
 */
let lastRasterProof: RasterProof | null = null;
const listeners = new Set<Listener>();

function emit(): void {
  const v = current ? { ...current } : null;
  for (const fn of Array.from(listeners)) {
    try {
      fn(v);
    } catch (e) {
      // 一个订阅者抛异常不许打断其它订阅者（更不许打断任务本身）
      log(`[ui:bitmap-job] 订阅者异常：${String(e)}`);
    }
  }
}

/**
 * 后端状态 → 展示快照。
 *
 * `percent` 的分母 = `text_total`（本模块的语义是"总页数"，见文件头关于字段名的说明）。
 * 总量为 0（任务刚起）⇒ `null`（不确定态），**不是 0**。
 */
function toView(st: JobStateDto): BitmapJobView {
  const percent =
    st.text_total > 0 ? Math.min(100, Math.round((st.text_done / st.text_total) * 100)) : null;
  return {
    docId: st.doc_id,
    from: st.from,
    to: st.to,
    phase: st.phase,
    done: st.text_done,
    total: st.text_total,
    percent,
    label: labelOf(st, percent),
    // 摘要是前端算的、不属于后端状态 ⇒ 从**每文档**暂存里取（见 `summaryByDoc`）。
    // ⚠ 必须按 `doc_id` 取：单槽会让不同文档的摘要互相覆盖（批 C2 修）。
    summary: st.phase === "running" ? null : (summaryByDoc.get(st.doc_id) ?? null),
    error: st.error,
  };
}

/** 卡片上那行字。**只陈述事实**：不写"即将完成"这类会撒谎的措辞。 */
function labelOf(st: JobStateDto, percent: number | null): string {
  if (st.phase === "done") return t('bitmapjob.labelOf.01', { from: st.from, to: st.to });
  if (st.phase === "cancelled") return t('bitmapjob.labelOf.02');
  if (st.phase === "failed") return t('bitmapjob.labelOf.03', { p1: st.error ?? t('bitmapjob.labelOf.04') });
  const pct = percent === null ? "" : t('bitmapjob.labelOf.06', { pct: percent });
  return t('bitmapjob.labelOf.05', { text_done: st.text_done, text_total: st.text_total, pct: pct });
}

function setFromState(st: JobStateDto): BitmapJobView {
  current = toView(st);
  emit();
  return current;
}

/** 订阅进度（返回退订函数）。页面卸载时**必须**退订，否则回调打到已拆的 DOM 上。 */
export function subscribeBitmapJob(fn: Listener): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

/** 当前任务快照（`null` = 本进程还没启动过任何制作任务）。 */
export function bitmapJobSnapshot(): BitmapJobView | null {
  return current ? { ...current } : null;
}

/**
 * 这份文档是否**正在制作**（含"刚出队、句柄还没开好"那一小段，见 `starting`）。
 *
 * ⚠ 必须把 `starting` 算进来：`startBitmapJob` 会先 `await studyDocBytes()`
 *   （读整份文档）再把 `active` 设上 —— 中间那段空档里 `active` 还是 `null`。
 */
export function bitmapJobBusyFor(docId: string): boolean {
  return (active !== null && active.docId === docId) || starting === docId;
}

/** 本进程已启动过的任务轮数。**给自检当可见痕迹**：幂等要求每次请求只 +1。 */
export function bitmapJobRuns(): number {
  return runs;
}

/**
 * 最近一趟后台线程真的渲出了多大一张图（`null` = 还没跑过 / 那趟全走跳过）。
 *
 * ⚠ 这是**尺度契约的唯一观测面**：渲染搬进 Worker 之后界面线程拿不到画布，
 *   自检若还想去界面线程渲一页来量长边，那它量的是自己而不是生产路径。
 *   判据见后端 `bitmap_job_fills_all_pages`（`srcLong` 必须是 1600）。
 */
export function bitmapJobRasterProof(): RasterProof | null {
  return lastRasterProof ? { ...lastRasterProof } : null;
}

/** 这份文档是否在**队列里等着**（卡片据此显示"排队中"）。 */
export function bitmapJobQueued(docId: string): boolean {
  return pending.includes(docId);
}

/**
 * 「请求制作」：**幂等 + 会排队**的统一入口（批 C2）。
 *
 * 三个地方会调它，而且**可能同时发生**（导入完立刻打开那份文档）：
 *   ① 导入成功后；② 打开文档时发现位图没做全；③ 卡片上的「补齐离线数据」。
 * 所以它不能像 `startBitmapJob` 那样"忙了就 throw"—— 用户看到的是"补齐失败"，
 * 而真相只是"要等一会儿"。
 *   · 正在做这一份（含 `starting` 空档）⇒ 忽略；
 *   · 已在队列里 ⇒ 忽略；
 *   · 正在做**别的**文档 ⇒ 排队，前一个收尾后自动接着做。
 */
export function requestBitmapJob(docId: string): void {
  if (bitmapJobBusyFor(docId)) return;
  if (pending.includes(docId)) return;
  pending.push(docId);
  emit();
  if (queueDone === null) {
    // 把**整条队列**的生命周期记下来：`bitmapJobIdle()` 靠它才能等到"真的没活了"
    queueDone = drainQueue().finally(() => {
      queueDone = null;
    });
  }
}

/**
 * 串行消费待办队列。
 *
 * ⚠ 队首**先占位（`starting`）再启动**：`startBitmapJob` 的第一个 `await` 之前
 *   有一段"已出队但还没占住"的空档，不占位的话同一份文档会被入队两次。
 */
async function drainQueue(): Promise<void> {
  if (draining) return;
  draining = true;
  try {
    while (pending.length > 0) {
      if (active) {
        // 前一个还在跑 ⇒ 等它收尾。
        // ⚠ 不变量：`active !== null ⇒ running !== null`（`startBitmapJob` 里两行相邻、
        //   中间没有 await）⇒ 这里不会忙等。
        await waitCurrentRun();
        continue;
      }
      const id = pending.shift();
      if (id === undefined) continue;
      starting = id;
      try {
        await startBitmapJob(id);
        // 等这一轮真的收尾，保证队列**串行**（否则第二份会撞上"已在做"而 throw）
        // ⚠ 用 `waitCurrentRun` 而不是 `bitmapJobIdle`：后者会返回 `queueDone`（本函数的 promise）
        await waitCurrentRun();
      } catch (e) {
        // 起不来（文件没了 / 一页都没有）只记账，别让队列卡死
        log(`[ui:bitmap-job] 队列里的「${id}」起不来（跳过）：${String(e)}`);
      } finally {
        starting = null;
        emit();
      }
    }
  } finally {
    draining = false;
  }
}

/**
 * 读一份文档的任务状态：**纯查询，不改模块内的"当前任务"单槽**。
 *
 * ⚠ 与 `refreshBitmapJobFromBackend` 的区别：后者会把结果写进 `current`
 *   （"把这份装成当前任务"的语义，给**阅读页**用）。列表页有 N 张卡片，
 *   挨个调后者 ⇒ 互相覆盖，只有最后一张显示得对。
 */
export async function fetchBitmapJobView(docId: string): Promise<BitmapJobView | null> {
  if (active?.docId === docId) return bitmapJobSnapshot();
  if (current?.docId === docId) return { ...current };
  const st = await studyJobStatus(docId);
  return st ? toView(st) : null;
}

/**
 * 「这份文档该不该补做位图」—— 阅读页用（那里打开时**免费**拿到了总页数）。
 *
 * 抽成纯函数是为了让自检能断**真值表**：条件写反的症状只是"打开变慢"
 * （位图不全 ⇒ 现场渲染兜底 ⇒ 界面完全正常），没有别的观测面。
 */
export function shouldBackfillBitmaps(cachedPages: number, totalPages: number): boolean {
  // 总页数未知（0 / 读不到）⇒ 什么都不做：宁可慢一次，也不要在"不知道要不要做"时起任务
  return totalPages > 0 && cachedPages < totalPages;
}

/**
 * 卡片上该不该显示「补齐离线数据」。
 *
 * ── 判据为什么是「一页都没有」，而不是「没做全」──────────────────────
 * 列表页**拿不到总页数**：`study_doc_meta` 要 lopdf 全量加载整份 PDF
 * （真书 71 MB）⇒ 挂在列表上就是"进一次学习区加载 N 份文档"。
 * 而"做过一部分、还没做全"的那些由**阅读页**那条路覆盖
 * （打开时 `total` 是免费的，见 `shouldBackfillBitmaps`）。
 *
 *   · 内置样例 ⇒ 永不显示：它是每次启动重新生成的只读夹具；
 *   · 正在做 / 排队中 ⇒ 不显示（那时那一行显示的是进度）；
 *   · 已经有位图 ⇒ 不显示（要重做请先「清理离线数据」，Q3-A）。
 */
export function shouldOfferBitmapFill(
  cachedPages: number,
  isBuiltin: boolean,
  busy: boolean,
  queued: boolean,
): boolean {
  if (isBuiltin) return false;
  if (busy || queued) return false;
  return cachedPages === 0;
}

/**
 * 等**所有**已排队的活干完（**自检用**）。
 *
 * 没有任务在跑时返回一个已 resolve 的 promise（不是 `null`，调用方不必判空）。
 * 任务**已经结束**时也要能 await 到它的收尾 ⇒ 读 `queueDone` / `running`，不读 `active`。
 *
 * ⚠ 不能只看 `running`（批 C2 修）：`startBitmapJob` 的第一个 `await` 是
 *   `studyDocBytes()`，在它返回之前 `running` 还是 `null` ⇒ 只看 `running` 会
 *   **立刻返回**，而那时任务才刚要开始跑 ⇒ 调用方以为"做完了"。
 *   冷跑时 pdf.js / worker / wasm 首次加载慢，这个空档是**实测踩到**的
 *   （冷跑 44/2，热跑 46/0 —— 只有冷跑那轮踩得到）。
 */
export function bitmapJobIdle(): Promise<void> {
  return queueDone ?? running ?? Promise.resolve();
}

/**
 * 等"当前这一轮"跑完。**只能在 `drainQueue` 内部用**。
 *
 * 不能用 `bitmapJobIdle()`：它优先返回 `queueDone`，而 `queueDone` 就是
 * `drainQueue()` 自己的 promise ⇒ 在队列循环里 await 它 = **自己等自己**（死锁）。
 */
function waitCurrentRun(): Promise<void> {
  return running ?? Promise.resolve();
}

/**
 * 从后端读一次状态（卡片挂载时用：任务可能是**别的页面**起的）。
 *
 * 读不到就什么都不做 —— 这个方法的作用是"补上内存里没有的那份状态"，
 * 不是"把内存清空"。
 */
export async function refreshBitmapJobFromBackend(docId: string): Promise<BitmapJobView | null> {
  if (active?.docId === docId) return bitmapJobSnapshot();
  const st = await studyJobStatus(docId);
  if (!st) return null;
  current = toView(st);
  emit();
  return { ...current };
}

/**
 * 起一次「全量制作页面位图」。
 *
 * ⚠ **不 await 整个过程** —— 立刻返回，卡片马上就能显示进度。也就是说：
 *   调用方看到 `resolve` 只代表"任务已受理"，不代表"做完了"。
 *   完成要靠 `subscribeBitmapJob` 或 `bitmapJobIdle()`。
 *
 * 页区间固定 `1..总页数`（页序 1→N）。**已在盘上的页由跳过表跳过**，不重复上传。
 */
export async function startBitmapJob(docId: string): Promise<BitmapJobView> {
  if (active) {
    throw new Error(
      active.docId === docId
        ? t('bitmapjob.startBitmapJob.01')
        : t('bitmapjob.startBitmapJob.02', { docId: active.docId }),
    );
  }
  // ① 整份字节：`study_doc_bytes` 现在是 `#[tauri::command(async)]` ⇒ 读盘跑在线程池里，
  //    界面线程只是等一个 promise。
  const bytes = await studyDocBytes(docId);
  // ② 页数：走 `study_doc_meta`（后端 lopdf，同样已 async）。
  //    ⚠ **不能**再像旧版那样在界面线程 `openJobDoc()` 解析整份 PDF —— 那是批 2 消灭的
  //      「打开即卡」之一，而这里其实只需要一个数字。
  const meta = await studyDocMeta(docId);
  const pages = meta.pages ?? 0;
  let st: JobStateDto;
  try {
    if (pages <= 0) throw new Error(t('bitmapjob.startBitmapJob.03', { pages: pages }));
    st = await studyJobStart(docId, JOB_DEGREE, 1, pages);
  } catch (e) {
    throw e;
  }
  active = { docId, cancel: false };
  runs += 1;
  const v = setFromState(st);
  running = runLoop(docId, st.from, st.to, bytes);
  return v;
}

/** 取消请求的结果。
 *
 * ★ 2026-11-12（拍板的 F 项）：以前这个函数无参、无返回值，
 *   而界面上的「取消制作」是画在**某一本书**的卡片上的 ⇒ 用户点 A 书取消时，
 *   实际停掉的可能是后台正在跑的 B 书，状态行却写着「已请求停止「A」的制作」。
 *   现在把「到底停的是谁」变成返回值，让界面自己按事实说话。
 */
export type CancelResult =
  /** 停了，而且停的确实是你要停的那本。 */
  | 'cancelled'
  /** 有任务在跑，但不是你点的那本 —— 没动它。 */
  | 'mismatch'
  /** 现在没有任何任务在跑（可能刚好做完）。 */
  | 'idle';

/** 当前正在制作的那本书（没任务时为 null）。界面用它把按钮画在正确的书上。 */
export function activeBitmapDocId(): string | null {
  return active?.docId ?? null;
}

/** 请求取消。循环在**页边界**响应（一页渲到一半打断是白跑）。
 *
 *  `docId` 给了就只停这一本：对不上时返回 `'mismatch'` 并且**什么都不做**，
 *  免得用户点 A 书却把 B 书的活掐了。不给则停当前那一轮（保持旧行为）。
 */
export function cancelBitmapJob(docId?: string): CancelResult {
  if (!active) return 'idle';
  if (docId !== undefined && active.docId !== docId) return 'mismatch';
  active.cancel = true;
  rasterHandle?.cancel();
  log(`[ui:bitmap-job] 已请求取消（${active.docId}）`);
  return 'cancelled';
}

/**
 * 正文循环。
 *
 * 四条纪律写在实现里，而不是只写在文档里：
 *  ① **单页失败不中断整本** —— 一页坏了让 699 页白跑是荒谬的代价；
 *  ② **每页完成后立刻回写后端** —— 进度条是"已经落盘的事实"，不是预测；
 *  ③ **收尾一定终止后台线程** —— 71 MB 的文档与一张 1168×1600 的画布不能一直吊着；
 *  ④ **摘要说产出不说范围**（见 `summaryOf`）。
 *
 * ⚠ 本函数现在**不含任何渲染**：渲染与 JPEG 编码全在 `store-raster.worker.ts` 里。
 *   这里只做三件事：起趟、转发进度、收尾算账。
 */
async function runLoop(
  docId: string,
  from: number,
  to: number,
  bytes: ArrayBuffer,
): Promise<void> {
  const tally = { written: 0, cached: 0, failed: 0, bytes: 0 };
  /** 进度回写的串行链：IPC 会并发，乱序回来会让进度条倒退。 */
  let progressChain: Promise<void> = Promise.resolve();
  try {
    // ① 一次拿"跳过表"：盘上已有的页不必重新渲染，更不必把 ≈250 KB 的载荷再传一遍
    //    （旧实现里一次 IPC + 后端转码 ≈49 ms，699 页里若已有 187 页就是白烧 9 秒）。
    //    拿不到就退化成"全部重做" —— 后端本来就有"存在即跳过"语义，最坏只白跑一遍。
    let has: number[] = [];
    try {
      const list = await studyPageBitmaps(docId);
      has = list.pages;
    } catch (e) {
      log(`[ui:bitmap-job] 位图清单读不到（退化成全部重做）：${String(e)}`);
    }

    const handle = startStoreRaster(docId, bytes, from, to, has, {
      onProgress: (t) => {
        // ② 每页走完就回写后端进度（"已经落盘的事实"，不是预测）。
        //    串行排在 `progressChain` 上：IPC 会并发，乱序回来会让进度条倒退。
        progressChain = progressChain.then(async () => {
          const st = await studyJobUpdate(docId, t.done);
          if (st) setFromState(st);
        });
      },
      onError: (msg) => log(`[ui:bitmap-job] 后台线程报错：${msg}`),
    });
    rasterHandle = handle;
    if (active?.cancel) handle.cancel();
    const t: RasterTally = await handle.done;
    // 等最后几次进度回写落地，再算摘要 / 收尾 —— 否则终态可能被一条迟到的
    // `running` 覆盖（进度条卡在 698/699 而任务其实已经结束）。
    await progressChain.catch(() => undefined);
    tally.written = t.written;
    tally.cached = t.cached;
    tally.failed = t.failed;
    tally.bytes = t.bytes;
    // 留下"本趟真的渲出了多大一张图"的痕迹（自检判据唯一还能看到的尺度证据）。
    if (t.firstPage) lastRasterProof = t.firstPage;

    log(
      `[ui:bitmap-job] 循环结束 新存=${tally.written} 已有=${tally.cached} 失败=${tally.failed}`,
    );
    // ⚠ 摘要必须在 `studyJobFinish` **之前**算好：`toView` 只在非 running 时才带上它。
    summaryByDoc.set(docId, summaryOf(tally, from, to));
    const st = await studyJobFinish(docId, active?.cancel ?? false, null);
    if (st) setFromState(st);
  } catch (e) {
    // 失败必须**显式**：让卡片显示原因，而不是进度条悄悄消失
    const msg = errText(e);
    log(`[ui:bitmap-job] 任务失败：${msg}`);
    summaryByDoc.set(docId, summaryOf(tally, from, to));
    try {
      const st = await studyJobFinish(docId, false, msg);
      if (st) setFromState(st);
    } catch (e2) {
      log(`[ui:bitmap-job] 收尾也失败了：${String(e2)}`);
    }
  } finally {
    // ③ 后台线程的终止由 `startStoreRaster` 内部负责（每条终止路径都会 terminate）；
    //    这里只清引用，防止下次任务误用上一趟的句柄。
    rasterHandle = null;
    active = null;
    // 收尾后再广播一次：`active` 已清空，卡片据此解除"制作中"
    emit();
  }
}

/**
 * 收尾摘要：**描述产出，不描述范围**。
 *
 * 为什么强调这点：卡片上原来只写"已完成（1–699 页）"—— 那是**范围**。
 * 用户真正想知道的是"这次到底做了什么"：新存了几张、命中了几张、失败几张。
 * 实测那次 21 页的任务范围是 10–30，产出却是"新识别 0 页 + 页面位图 +63 张"
 * —— 两者天差地别。
 *
 * ⚠ 数字为 0 也要写出来："新存 0"是一条**有用的事实**（说明这些页早就做过了），
 *   比省掉它更能解释"为什么看起来什么都没发生"。
 */
function summaryOf(
  r: { written: number; cached: number; failed: number; bytes: number },
  from: number,
  to: number,
): string {
  const parts = [
    t('bitmapjob.parts.01', { p1: r.written + r.cached + r.failed }),
    t('bitmapjob.parts.02', { written: r.written }),
    t('bitmapjob.parts.03', { cached: r.cached }),
    t('bitmapjob.parts.04', { failed: r.failed }),
  ];
  if (r.bytes > 0) parts.push(`+${humanMB(r.bytes)}`);
  return t('bitmapjob.summaryOf.01', { from: from, to: to, p1: parts.join("｜") });
}

/** 字节 → "12.3 MB"。只用于任务摘要文案。 */
function humanMB(bytes: number): string {
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
