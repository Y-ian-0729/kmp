// KMP 学习区 · 「后台光栅化」的界面线程驱动（批 4 R1）
//
// ── 它做什么 ────────────────────────────────────────────────────────────
// 把「整份文档的每一页 → 存储用 JPEG」这件事交给一个 Web Worker
// （`store-raster.worker.ts`），界面线程只做两件事：
//   ① 把整份字节和「要不要跳过哪几页」递进去；
//   ② 每回来一页，就把裸 base64 递给后端落盘、并回报进度。
// 于是**渲染与编码全程不占界面线程** —— 这是「上传时可以慢，但绝不能卡」的实现。
//
// ── 为什么每页单独递一次 IPC，而不是攒一批 ──────────────────────────────
// 断点续做的粒度就是"页"：每页一落盘，进程被杀 / 用户关窗 / 取消，
// 已经做完的页都在盘上（`pages_cache` 的"存在即跳过"保证不重做）。
// 攒批会让"崩在中间"损失一整批。
//
// ── 失败与取消 ──────────────────────────────────────────────────────────
//  · 单页失败**不中断整本**（与旧循环同一条纪律），由调用方计入失败数；
//  · 取消在页边界生效（`cancel()` 递一条消息，Worker 画完手上这页就停）；
//  · 打开文档失败（文档坏了 / 一页都没有）⇒ `onError`，由调用方决定怎么显示。
//
// ⚠ 本文件**不**碰后端任务状态机（`study_job_*`）—— 那是 `bitmap-job.ts` 的事。
//   这里只负责"页 → JPEG 字节"。职责分开是为了让两者能独立自检。

import { log } from "../../log";
import { studyPageBitmapPut } from "../ipc";
import { STORE_LONG_SIDE, type RasterOutput, type RasterRun } from "./store-raster-protocol";
import { errText, t } from "../../locale";

export { STORE_LONG_SIDE };

/** 一趟后台加工的进度与产出（调用方拿它写任务状态）。 */
export interface RasterTally {
  written: number;
  cached: number;
  failed: number;
  bytes: number;
  /** 已走完的页数（含跳过的）。 */
  done: number;
  /** 本次要走的页数。 */
  total: number;
  /**
   * 本趟**第一张由后台线程画出来的页**的自证痕迹（没有新页时为 `null`）。
   *
   * 为什么要留它：渲染搬进 Worker 之后，界面线程**再也拿不到**画布尺寸 ⇒
   * 「尺度漂没漂」（长边必须 1600）就没有观测面了。自检判据
   * `bitmap_job_fills_all_pages` 的 `srcLong/srcIsJpeg` 正是从这里取的。
   */
  firstPage: {
    page: number;
    width: number;
    height: number;
    b64Len: number;
    isJpeg: boolean;
  } | null;
}

export interface RasterHooks {
  /** 每页走完（含跳过）回调一次：`done` 从 1 数到 `total`。 */
  onProgress?: (t: RasterTally) => void;
  /** 单页失败（已计入 `tally.failed`）。 */
  onPageFail?: (page: number, message: string) => void;
  /** 整趟失败（打不开文档等）—— 之后不会再有回调。 */
  onError?: (message: string) => void;
}

/** 一趟后台加工的句柄。 */
export interface RasterHandle {
  /** 取消：在页边界生效，已做完的页保留。 */
  cancel: () => void;
  /** 等这一趟真的结束（正常跑完 / 取消 / 失败都会 resolve）。 */
  done: Promise<RasterTally>;
}

/**
 * 起一趟后台加工。
 *
 * **立刻返回**，不等任何一页 —— 调用方拿 `handle.done` 去等收尾。
 * 这里唯一会 await 的是 `studyPageBitmapPut`（每页一次，但那是后端写盘，
 * 不占界面线程的渲染时间；并且它现在是 `#[tauri::command(async)]`，跑在线程池）。
 */
export function startStoreRaster(
  docId: string,
  bytes: ArrayBuffer,
  from: number,
  to: number,
  hasPages: number[],
  hooks: RasterHooks = {},
): RasterHandle {
  const tally: RasterTally = {
    written: 0,
    cached: 0,
    failed: 0,
    bytes: 0,
    done: 0,
    total: Math.max(0, to - from + 1),
    firstPage: null,
  };
  const skip = new Set(hasPages);
  let cancelled = false;
  let finished = false;

  // `new URL(..., import.meta.url)` 是 Vite 认可的写法：产物会被拆成独立 chunk，
  // 落在同源 `assets/` 下 ⇒ CSP 的 `default-src 'self'` 直接允许，不用改 tauri.conf.json。
  //
  // ⚠ 选项**必须是纯字面量对象**（2026-10-22 实测踩坑）：
  //   写成 `{ type: "module", name: `kmp-…:${docId}` } as WorkerOptions` 会让
  //   `pnpm build` **直接失败**：
  //     [vite:worker-import-meta-url] Vite is unable to parse the worker options
  //     as the value is not static.
  //   原因是 Vite 在打包期对这段 `new Worker(...)` 做静态解析，而动态模板串 + TS 的
  //   `as` 转换把该位置变成了非字面量节点。后果极其隐蔽：`tsc` / `eslint` / 三个
  //   审计脚本全绿，只有真去打前端包时才炸 ⇒ 千万别为了"给线程起个名字"把这两样加回来
  //   （线程名字对排查没帮助，日志里本来就带 docId）。
  let worker: Worker;
  try {
    worker = new Worker(new URL("./store-raster.worker.ts", import.meta.url), {
      type: "module",
    });
  } catch (e) {
    const msg = t('rasterstore.msg.01', { e: errText(e) });
    log(`[ui:raster] ${msg}`);
    hooks.onError?.(msg);
    return { cancel: () => undefined, done: Promise.resolve(tally) };
  }

  /** 每页落盘是**串行**的：`page` 消息按页序到达，但落盘要 await ⇒ 排个链。 */
  let chain: Promise<void> = Promise.resolve();

  const finish = (err: string | null): void => {
    if (finished) return;
    finished = true;
    try {
      worker.terminate();
    } catch (e) {
      log(`[ui:raster] 关线程异常（不影响结果）：${String(e)}`);
    }
    if (err) hooks.onError?.(err);
  };

  const donePromise = new Promise<RasterTally>((resolve) => {
    worker.onmessage = (e: MessageEvent<RasterOutput>) => {
      const msg = e.data;
      if (!msg) return;
      if (msg.kind === "page") {
        if (!tally.firstPage) {
          tally.firstPage = {
            page: msg.page,
            width: msg.width,
            height: msg.height,
            b64Len: msg.b64.length,
            isJpeg: msg.b64.startsWith("/9j/"),
          };
        }
        chain = chain.then(async () => {
          try {
            const n = await studyPageBitmapPut(docId, msg.page, msg.b64);
            if (n > 0) {
              tally.written += 1;
              tally.bytes += n;
              skip.add(msg.page);
            } else {
              // 0 = 盘上已经有了（清单读完之后又被别处补上）
              tally.cached += 1;
            }
          } catch (err) {
            tally.failed += 1;
            log(`[ui:raster] 第 ${msg.page} 页落盘失败（继续）：${String(err)}`);
            hooks.onPageFail?.(msg.page, String(err));
          }
        });
        return;
      }
      if (msg.kind === "pageFail") {
        tally.failed += 1;
        log(`[ui:raster] 第 ${msg.page} 页渲染失败（继续）：${msg.message}`);
        hooks.onPageFail?.(msg.page, msg.message);
        return;
      }
      if (msg.kind === "progress") {
        if (msg.skipped) tally.cached += 1;
        tally.done += 1;
        hooks.onProgress?.({ ...tally });
        return;
      }
      if (msg.kind === "error") {
        log(`[ui:raster] 后台线程报错：${msg.message}`);
        finish(msg.message);
        // 等已排队的落盘都结束再交账，否则"已经写进去的页"会漏统计
        void chain.then(() => resolve(tally));
        return;
      }
      if (msg.kind === "done") {
        if (msg.cancelled) cancelled = true;
        finish(null);
        void chain.then(() => resolve(tally));
      }
    };
    worker.onerror = (e: ErrorEvent) => {
      const msg = e?.message ? String(e.message) : t('rasterstore.msg.02');
      log(`[ui:raster] onerror：${msg}`);
      finish(msg);
      void chain.then(() => resolve(tally));
    };

    const run: RasterRun = {
      kind: "run",
      docId,
      bytes,
      wasmUrl: absoluteWasmUrl(),
      from,
      to,
      longSide: STORE_LONG_SIDE,
      hasPages: Array.from(skip),
    };
    // 整份字节**转移**过去（不是拷贝）：71 MB 拷一份既慢又白占内存。
    try {
      worker.postMessage(run, [bytes]);
    } catch (e) {
      // 有些环境对 transfer 列表挑剔（老 WebView2）；退化成拷贝也别让任务起不来
      log(`[ui:raster] 字节转移失败，退化为拷贝：${String(e)}`);
      worker.postMessage(run);
    }
  });

  return {
    cancel: () => {
      if (finished) return;
      cancelled = true;
      try {
        worker.postMessage({ kind: "cancel" });
      } catch (e) {
        log(`[ui:raster] 递取消消息失败：${String(e)}`);
      }
    },
    done: donePromise.then((t) => {
      void cancelled;
      return t;
    }),
  };
}

/**
 * wasm 兜底资源的绝对 URL。
 *
 * ⚠ 必须**绝对**且由界面线程算好：Worker 里没有 `document`，
 *   而 pdf.js 自己解析相对路径时会以 **Worker 脚本位置**为基准（`/assets/wasm/…`）⇒ 404。
 *   这里复用 `pdf.ts` 的 `pdfWasmUrl()`（它已经按 `document.baseURI` 拼好）。
 */
function absoluteWasmUrl(): string {
  try {
    return new URL("wasm/", document.baseURI).href;
  } catch (e) {
    log(`[ui:raster] wasm 目录 URL 拼不出来（退回相对）：${String(e)}`);
    return "wasm/";
  }
}
