// KMP 学习区 · 全局圈选 → 书页痕迹的**界面这半边**（2026-11-18 · B 步）
//
// ── 这个文件为什么存在 ──────────────────────────────────────────────
// 用户在书页上按 Alt+1 圈一段话，走的仍然是**屏幕圈选**那条老路
// （截屏 → 判读 → 写卡）。书籍这一侧需要「在书页上补画一圈形状一样的痕迹」，
// 让他可以点它开卡、右键删它、眼睛按钮一起隐藏。
//
// 后端只负责**通知三件事**（`src-tauri/src/trace_bridge.rs`）：
//   ① `trace-lasso-captured` 松手那刻的几何（早期，形状立刻锁定）
//   ② `trace-card-ready`     卡片落库后的编号
//   ③ `trace-lasso-failed`   这一次没出卡
//
// 这个文件负责把它们**配对**（靠 `seq`），并在配好之后交给"当下正在读的那本书"。
//
// ── 为什么"要不要落"这件事只在这里判 ────────────────────────────────
// master 的硬规矩是「拿不准就不落痕迹、宁缺勿歪」。这条规矩必须只有**一个**
// 执行点，否则两边判得不一样就会出现"有时落有时不落"的鬼现象。
// 所以后端完全不做判断（它连页面在哪都不知道），判断全在这里 + `Reader` 里。
//
// ── 2026-11-18 第二轮修复（master 拍板「方案二」）──────────────────────
// 真机事故：圈完书上什么都没有。根因是「这块像素上显示的是不是这本书」被放在
// **界面收到通知之后**才问（`isFocused()` / `document.hasFocus()`），而判读浮窗
// 在松手后 25 毫秒就抢走焦点（真机日志 45.998 通知 → 46.026 浮窗 VISIBLE）
// ⇒ 每一次正常圈选都被判「不是当前活动窗口」而静默丢掉。
//
// 改法（三条，缺一不可）：
//   1. **判定搬回松手那一瞬**：由主程序在 `capture.rs` 里问系统（最前面那个窗口
//      是不是我们 + 圈内取 3～5 点各问"这点上是谁"），结论随几何一起递过来
//      （`TraceCapturedEvent.verdict`）。界面**不再**问"现在谁在前台"。
//   2. 界面这边只保留**与焦点无关**的取数（缩放比、窗口位置），它们不受抢焦点影响。
//   3. 每一次"落 / 不落"都调 `trace_log` 写一行**档案日志**。前端自己的 `log()`
//      只在开发构建里输出（`src/app/log.ts`），用户那份程序里一个字都不留 ——
//      这正是这次查不动问题的直接原因。
//
// ── 依赖方向（严格分层，照 `pos-flush.ts` 的成熟做法）────────────────
//   main.ts → trace-link.ts（只负责"把事件交过来"）
//   Reader  → trace-link.ts（挂载时**登记**自己，卸载时撤销）
//   main.ts 拿不到 Reader 实例，也不需要知道它的存在。

import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { log } from "../log";
import { isAndroidSync } from "../platform";
import { errText, t } from "../locale";

/**
 * 松手那一刻，主程序对「这块像素上显示的是不是我们自己的书窗」的判定快照。
 *
 * ⚠ 它由 `capture.rs` 的 `probe_verdict` 在**松手那一瞬**采集，
 *   不是这里去问的 —— 详见文件头"第二轮修复"第 1 条。
 */
export interface TraceVerdict {
  /** 松手那刻，系统说最前面的顶层窗口是不是我们自己的。 */
  appForeground: boolean;
  /** 圈内取样点数（3～5 个）。 */
  samples: number;
  /** 其中多少个点上，系统说"这一点的顶层窗口是我们自己的"。 */
  hits: number;
  /** 第一个取不到结果的点（`null` = 全部取到了）。有一点取不到就整体不落。 */
  unknown: [number, number] | null;
  /** 取样点坐标，只为写日志时说清"取的是哪几个点"。 */
  picks: [number, number][];
}

/** ① 后端递来的圈选几何（物理像素 + 虚拟屏坐标）。 */
export interface TraceCapturedEvent {
  seq: number;
  /** 闭合外轮廓，已减掉圈选过程中的滚动量 ⇒ 描述"起笔那一刻"的形状。 */
  points: [number, number][];
  x: number;
  y: number;
  w: number;
  h: number;
  /** 非零 ⇒ 圈选中途滚过屏幕（形状已经不可靠）。 */
  scrollX: number;
  scrollY: number;
  imagePath: string;
  /** 松手那刻的判定（缺失 = 老版本后端，按"不落"处理）。 */
  verdict?: TraceVerdict;
}

/** ② 卡片落库后的编号。 */
export interface TraceCardEvent {
  seq: number;
  code: string;
  title: string;
  /** `false` = 这次圈中了一块以前圈过的区域，后端复用了旧卡（照样要绑）。 */
  isNew: boolean;
}

/** ③ 这一次没出卡。 */
export interface TraceFailedEvent {
  seq: number;
  why: string;
}

/** 一个"可以落"的决定：拿到编号之后调它。 */
export interface TraceCommit {
  /** 给日志用的一句话（落哪本书哪一页、形状几个点）。 */
  reason: string;
  /** 把痕迹写进批注并绑上这张卡。失败不抛（痕迹绝不能拖累出卡主链）。 */
  commit: (code: string, title: string) => Promise<void>;
}

/**
 * 「当下正在读的那本书」交给我们的入口。
 *
 * `prepare` 收到**已经换算成 CSS 像素、且已通过全部前置判定**的几何；
 * 它自己判断这块区域落在哪一页、要不要落。返回 `null` = 这一本不落。
 */
export interface TraceTarget {
  prepare: (ev: TraceCapturedEvent, cssPoints: [number, number][]) => TraceCommit | null;
}

interface Pending {
  seq: number;
  at: number;
  commit: TraceCommit;
  timer: number;
}

/** 当前挂着的阅读页（`null` = 不在阅读页 ⇒ 事件直接丢弃）。 */
let target: TraceTarget | null = null;
/** 等编号的圈选（按 `seq`）。 */
const pending = new Map<number, Pending>();

/**
 * 等编号的上限。判读 + 写卡可能很慢（流式回答要几十秒），
 * 所以这里给得宽；超时只是把这条丢掉，不会留下半条痕迹。
 */
const PENDING_TTL_MS = 180_000;

/**
 * 连着圈两下时，**前一个**作废的判定窗口。
 *
 * 依据（施工计划第 3 条）：用户误连按两次 Alt+1 时，前一次是他不想要的；
 * 但真连着圈两处也是正常用法 —— 所以只在"前一个还没等到卡、且相隔这么近"
 * 时才判它作废，并写一条日志（不弹窗）。
 */
const SUPERSEDE_MS = 1200;

/** 圈内取样点至少要有几个才算数（计划里定的是 3～5 个）。 */
const MIN_SAMPLES = 3;
/** 圈内取样点里"是书窗"的票数占比门槛（必须**过半**）。 */
const HIT_RATIO = 0.5;

/**
 * 写一行**档案日志**。
 *
 * ⚠ 为什么不能只用 `log()`：`src/app/log.ts` 的实现是
 *   `if (import.meta.env.DEV) console.log(...)` —— 用户那份程序里**一个字都不留**。
 *   2026-11-18 那次真机事故查不动，就是因为所有"为什么不落"的理由都被这条吞掉了。
 *
 * ⚠ 写失败绝不能影响功能（痕迹是锦上添花，出卡才是主链）⇒ 全程 `catch`。
 */
async function traceLog(line: string): Promise<void> {
  log(`[TRACE] ${line}`);
  try {
    await invoke("trace_log", { line });
  } catch {
    /* 档案日志写不进去时什么也不做：绝不因为记日志而打断落痕迹或出卡 */
  }
}

export function registerTraceTarget(t: TraceTarget): void {
  // 路由是单页替换，同一时刻只可能有一个阅读页活着；后者覆盖前者是对的。
  target = t;
}

export function unregisterTraceTarget(t: TraceTarget): void {
  if (target === t) target = null;
}

/** 清掉所有待定的圈选（阅读页卸载时调，避免旧几何被绑到新书上）。 */
export function dropAllPending(why: string): void {
  if (pending.size === 0) return;
  void traceLog(t('trace.dropAllPending.01', { size: pending.size, why: why }));
  for (const p of pending.values()) window.clearTimeout(p.timer);
  pending.clear();
}

/**
 * 界面这边**唯一**需要的窗口数据：缩放比 + 窗口位置。
 *
 * ⚠ 这里刻意**不**问"是不是前台/有没有最小化" —— 那些问题已经在主程序
 *   松手那一刻问完了（`TraceVerdict`）。而且这两项取数**与焦点无关**：
 *   判读浮窗抢走焦点不会让它们变化，所以可以放心在这么晚的时候取。
 */
interface Geom {
  ok: boolean;
  why: string;
  scale: number;
  originX: number;
  originY: number;
}

async function geom(): Promise<Geom> {
  const bad = (why: string): Geom => ({ ok: false, why, scale: 1, originX: 0, originY: 0 });
  // ── 安卓分支（2026-11-20 · 包3）：窗口就是全屏、原点就是 0 ──────────────
  //
  // 平板实测：`plugin:window|inner_position` 直接回 `window not found`
  // （窗 label 不是 `main`，且安卓上没有"窗口在虚拟屏上的位置"这个概念），
  // `getCurrentWindow()` 那条路只会把每一次圈选都判成"拿不到窗口位置"而丢掉。
  //
  // 但安卓上这两样本来就有确定的答案：
  //   ① 缩放比 = `devicePixelRatio`（平板实测 2.25，与截图 2560/1138 完全吻合）；
  //   ② 原点 = (0,0) —— WebView 铺满整屏（`enableEdgeToEdge()`），
  //      截图与视口左上角是同一个点（顶部状态栏那部分由后端 `contentTop` 补回来）。
  if (isAndroidSync()) {
    const dpr = window.devicePixelRatio;
    if (!(dpr > 0)) return bad(t('trace.geom.01', { dpr: dpr }));
    return { ok: true, why: "", scale: dpr, originX: 0, originY: 0 };
  }
  let win;
  try {
    win = getCurrentWindow();
  } catch (e) {
    return bad(t('trace.geom.02', { e: errText(e) }));
  }
  try {
    const scale = await win.scaleFactor();
    let originX = 0;
    let originY = 0;
    try {
      const p = await win.innerPosition();
      originX = p.x;
      originY = p.y;
    } catch {
      return bad(t('trace.geom.03'));
    }
    return { ok: true, why: "", scale: scale > 0 ? scale : 1, originX, originY };
  } catch (e) {
    return bad(t('trace.geom.04', { e: errText(e) }));
  }
}

/**
 * 按 master 拍板的五条规则检查主程序送来的判定。
 *
 * 返回空串 = 通过；否则返回一句人能读的原因（写档案日志用）。
 *
 * ⚠ 这一处是「宁缺勿歪」的**唯一**执行点，改动它等于改产品规则。
 *
 * ⚠ 导出是给**自检**用的（`selftest/study.ts` 拿六种输入逐条比对"该放行/该否决"）。
 *   生产路径只有 `onTraceCaptured` 一处调用它 —— 自检测的就是同一个函数，
 *   不是另抄一份，否则规则改了而判据还绿。
 */
export function checkVerdict(v: TraceVerdict | undefined): string {
  if (!v) return t('trace.checkVerdict.01');
  if (!v.appForeground) return t('trace.checkVerdict.02');
  if (!(v.samples >= MIN_SAMPLES)) {
    return t('trace.checkVerdict.03', { samples: v.samples, MIN_SAMPLES: MIN_SAMPLES });
  }
  if (v.unknown) {
    // 硬规则（施工计划第三节）：有一个点问不出结果就整体不落 —— 那一幅图不可信。
    return t('trace.checkVerdict.04', { p1: v.unknown[0], p2: v.unknown[1] });
  }
  const ratio = v.hits / v.samples;
  if (!(ratio > HIT_RATIO)) {
    return t('trace.checkVerdict.05', { hits: v.hits, samples: v.samples });
  }
  return "";
}

/** 屏幕物理像素 → 界面 CSS 像素（相对窗口内容区左上角）。 */
function toCssPoints(
  pts: [number, number][],
  scale: number,
  originX: number,
  originY: number,
): [number, number][] {
  return pts.map(([px, py]) => [(px - originX) / scale, (py - originY) / scale]);
}

/** 多边形+矩形的相交覆盖率（0~1），网格采样 —— 只用来判"主要落在这一页里吗"。 */
export function coverageInRect(
  points: [number, number][],
  rect: { left: number; top: number; right: number; bottom: number },
): number {
  if (points.length < 3) return 0;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const [x, y] of points) {
    if (x < minX) minX = x;
    if (y < minY) minY = y;
    if (x > maxX) maxX = x;
    if (y > maxY) maxY = y;
  }
  const w = maxX - minX;
  const h = maxY - minY;
  if (!(w > 0) || !(h > 0)) return 0;
  // 24×24 = 576 个采样点：判 80% 这个量级绰绰有余，且是纯算术、不会抖。
  const N = 24;
  let insidePoly = 0;
  let insideBoth = 0;
  for (let i = 0; i < N; i++) {
    for (let j = 0; j < N; j++) {
      const x = minX + ((i + 0.5) / N) * w;
      const y = minY + ((j + 0.5) / N) * h;
      if (!pointInPoly(points, x, y)) continue;
      insidePoly++;
      if (x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom) {
        insideBoth++;
      }
    }
  }
  return insidePoly === 0 ? 0 : insideBoth / insidePoly;
}

/** 射线法（与 `annot/hit.ts` 同一套判据，这里自带一份避免跨模块耦合）。 */
function pointInPoly(points: [number, number][], x: number, y: number): boolean {
  let inside = false;
  for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
    const [xi, yi] = points[i];
    const [xj, yj] = points[j];
    const hit = yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi;
    if (hit) inside = !inside;
  }
  return inside;
}

/**
 * 自检专用：把"取窗口缩放/位置"这一步换掉。
 *
 * 为什么需要这个缝：自检期阅读页挂在**离屏测量容器**里，`innerPosition()` 之类
 * 虽然与焦点无关，但为了自检可复现（不被用户窗口位置影响），仍然留一个口子。
 *
 * 传 `null` = 恢复真实取数（生产路径**永远**是 `null`，这个缝不影响线上行为）。
 *
 * ⚠ 判定本身**不再**走这个缝 —— 自检直接把 `verdict` 放进事件里，
 *   走的就是生产那条路（这才是"测的是真路"）。
 */
let geomOverride: (() => Promise<Geom>) | null = null;

export function setTraceGateForSelfTest(fn: (() => Promise<Geom>) | null): void {
  geomOverride = fn;
}

async function geomOrOverride(): Promise<Geom> {
  return geomOverride ? geomOverride() : geom();
}

/** ① 圈选松手。 */
export async function onTraceCaptured(ev: TraceCapturedEvent): Promise<void> {
  if (!target) {
    // 正常且常见：用户没在阅读页上（在桌面/别的程序里圈）。
    void traceLog(t('trace.onTraceCaptured.01', { seq: ev.seq }));
    return;
  }
  if (ev.scrollX !== 0 || ev.scrollY !== 0) {
    // 硬规则（施工计划第 2 条 d）：偏移的痕迹比没有更糟。
    void traceLog(
      t('trace.onTraceCaptured.02', { seq: ev.seq, scrollX: ev.scrollX, scrollY: ev.scrollY }),
    );
    return;
  }
  if (ev.points.length < 3) {
    void traceLog(t('trace.onTraceCaptured.03', { seq: ev.seq, p1: ev.points.length }));
    return;
  }
  const verdictWhy = checkVerdict(ev.verdict);
  if (verdictWhy) {
    void traceLog(t('trace.onTraceCaptured.04', { seq: ev.seq, verdictWhy: verdictWhy }));
    return;
  }
  const g = await geomOrOverride();
  if (!g.ok) {
    void traceLog(t('trace.onTraceCaptured.05', { seq: ev.seq, why: g.why }));
    return;
  }
  const cssPoints = toCssPoints(ev.points, g.scale, g.originX, g.originY);
  const commit = target.prepare(ev, cssPoints);
  if (!commit) return; // prepare 自己已写清楚"为什么不落"

  // 连圈两下：前一个还没等到卡、而且贴得很近 ⇒ 判它作废。
  const now = Date.now();
  for (const [seq, old] of pending) {
    if (seq !== ev.seq && now - old.at < SUPERSEDE_MS) {
      window.clearTimeout(old.timer);
      pending.delete(seq);
      void traceLog(t('trace.onTraceCaptured.06', { seq: seq, seq2: ev.seq }));
    }
  }
  const timer = window.setTimeout(() => {
    if (pending.delete(ev.seq)) {
      void traceLog(t('trace.timer.01', { seq: ev.seq, p1: PENDING_TTL_MS / 1000 }));
    }
  }, PENDING_TTL_MS);
  pending.set(ev.seq, { seq: ev.seq, at: now, commit, timer });
  void traceLog(t('trace.onTraceCaptured.07', { seq: ev.seq, reason: commit.reason }));
}

/** ② 卡片落库：把痕迹绑上去。 */
export async function onTraceCard(ev: TraceCardEvent): Promise<void> {
  const p = pending.get(ev.seq);
  if (!p) {
    // 常见且正常：那次圈选本来就没落在书上（圈到桌面/别的程序），或者已超时。
    return;
  }
  pending.delete(ev.seq);
  window.clearTimeout(p.timer);
  if (!ev.code) {
    void traceLog(t('trace.onTraceCard.01', { seq: ev.seq }));
    return;
  }
  void traceLog(t('trace.onTraceCard.02', { seq: ev.seq, p1: p.commit.reason, code: ev.code }));
  await p.commit.commit(ev.code, ev.title);
}

/** ③ 这次没出卡：丢掉待定的那条。 */
export function onTraceFailed(ev: TraceFailedEvent): void {
  const p = pending.get(ev.seq);
  if (!p) return;
  pending.delete(ev.seq);
  window.clearTimeout(p.timer);
  void traceLog(t('trace.onTraceFailed.01', { seq: ev.seq, why: ev.why }));
}
