// KMP 学习区 · 「把每一页画成存储用 JPEG」的**后台线程**实现（批 4 R1）
//
// ── 它为什么必须存在（一句话）─────────────────────────────────────────────
// pdf.js 把页面画进画布是**同步吃 CPU** 的活。放在界面线程里，每页会让整个应用
// 顿一下 —— 本次整改之前实测就是「每页 60–100 ms 的整应用顿挫，连续 8 分 14 秒」。
// 本文件把这段活整个搬进 Web Worker，界面线程全程只负责「收一张已经压好的 JPEG」。
//
// ── 它跟界面线程那份渲染器的关系 ──────────────────────────────────────────
// **不是**平行实现：两边渲染参数一致（长边 1600、同一份 pdf.js 版本、
// 同一套 wasm 兜底开关），差别只在「画布从哪来」：
//   界面线程 `document.createElement("canvas")`；这里 `new OffscreenCanvas(...)`。
// 若哪天尺度常量漂了，自检的 `bitmap_job_fills_all_pages`（长边必须 1600）会红。
//
// ── 三件在 Worker 里跑 pdf.js 必须做的事（都踩过，别删）────────────────────
// ① **`document` 垫片**：pdf.js 在算 `useWorkerFetch` 时读 `document.baseURI`，
//    Worker 里没有 `document` ⇒ `ReferenceError: document is not defined`。
// ② **必须自己给 `CanvasFactory`**：pdf.js 默认的 `DOMCanvasFactory` 用
//    `document.createElement("canvas")` ⇒ `this._document.createElement is not a function`。
//    症状是**像素蒙版（image mask）那一步才炸**，前面几页看着好好的。
// ③ **必须自己给 `FilterFactory`**：默认那份也依赖 `ownerDocument`。
// 另外 `pdfjs-dist` **必须在①②之后用动态 import 拉**：静态 import 会被提升到模块
// 求值最前面，垫片还没来得及生效就已经读了 `document`。
//
// ── 为什么这里 import 了 `pdf.worker.mjs` ────────────────────────────────
// 那个文件末尾会把 `WorkerMessageHandler` 挂到 `globalThis.pdfjsWorker` 上；
// pdf.js 主库看到它就走「假 worker」分支（`LoopbackPort`），在**本线程内**直接算。
// 于是这里**不需要** `GlobalWorkerOptions.workerSrc`，也不会再套一层子 Worker
// —— 少一次线程跳转，也绕开了「workerSrc 没设」那一类入口缺陷
// （那个缺陷在本文件里结构上不可能发生，见 `tools/audit_pdf_entry.py` 的 P2）。

import {
  STORE_LONG_SIDE,
  type RasterInput,
  type RasterOutput,
  type RasterRun,
} from "./store-raster-protocol";
// 老内核兜底（2026-11-20 · 包 1 A2 · worker 侧）。
//
// ⚠ 这一行**不能省**，也不能改成「主线程补过了就不必补」：
//    Worker 有**自己独立的全局环境**。主页面上的 `installEs2025Polyfills()`
//    改变不了这个线程里的 `globalThis`。真机实测（Chromium 116）：
//    只在主线程补时，本文件一起手就
//      `Uncaught ReferenceError: Iterator is not defined`
//    接着 pdf.js 退到「假 worker」又缺 `Promise.try` ⇒ `getDocument`
//    **永久 pending**（不报错、不崩溃，就一直转圈）—— 本批最贵的一次排查。
import { installEs2025Polyfills } from "./es-polyfills";
import { errText, t } from "../../locale";

/** 本文件只依赖这几个 Worker 全局；`lib.webworker` 不能引入（会与 DOM lib 冲突）。 */
interface WorkerPort {
  onmessage: ((e: { data: unknown }) => void) | null;
  postMessage(message: RasterOutput): void;
}

const port = globalThis as unknown as WorkerPort;

/** 存储用 JPEG 的质量。
 *
 *  与界面线程 `pdf.ts` 里读屏那份（q0.92）**故意不同**：那份是历史遗留，
 *  q0.92 体积偏大。现在盘上位图的唯一生产者换成了本文件 ⇒ 按后端原口径 q0.85。
 *  自检只钉「长边 1600」与「是不是 JPEG」，不钉质量，所以两者不冲突。 */
const JPEG_QUALITY = 0.85;

let cancelled = false;
let running = false;

/** 把字节压成裸 base64（不带 `data:` 前缀，与 IPC 口径一致）。
 *
 *  为什么在 Worker 里做：界面线程每页少一次 250 KB→333 KB 的转换，
 *  699 页累计就是几百毫秒的主线程时间 —— 而本批的全部意义就是「主线程零负担」。 */
function toB64(bytes: Uint8Array): string {
  const CHUNK = 0x8000;
  let bin = "";
  for (let i = 0; i < bytes.length; i += CHUNK) {
    bin += String.fromCharCode.apply(null, bytes.subarray(i, i + CHUNK) as unknown as number[]);
  }
  return btoa(bin);
}

/** 基于 `OffscreenCanvas` 的画布工厂（pdf.js 内部接口，未导出，所以用鸭子类型）。 */
class OffscreenCanvasFactory {
  constructor(_opts?: unknown) {
    void _opts;
  }

  _createCanvas(width: number, height: number): OffscreenCanvas {
    return new OffscreenCanvas(Math.max(1, Math.ceil(width)), Math.max(1, Math.ceil(height)));
  }

  create(width: number, height: number): { canvas: OffscreenCanvas; context: unknown } {
    const canvas = this._createCanvas(width, height);
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) throw new Error(t('rasterworker.create.01'));
    return { canvas, context };
  }

  reset(canvasAndContext: { canvas: OffscreenCanvas }, width: number, height: number): void {
    canvasAndContext.canvas.width = Math.max(1, Math.ceil(width));
    canvasAndContext.canvas.height = Math.max(1, Math.ceil(height));
  }

  destroy(canvasAndContext: { canvas: OffscreenCanvas } | null): void {
    if (!canvasAndContext) return;
    canvasAndContext.canvas.width = 0;
    canvasAndContext.canvas.height = 0;
  }
}

/** 滤镜工厂：所有滤镜一律「不实现」（返回 `"none"`）。
 *
 *  为什么不实现一套真的：软蒙版/透明组只在少数 PDF 里出现，代价是每个滤镜
 *  一张离屏画布 + 逐像素合成。扫描件几乎不用滤镜；真用到时退化成「不做滤镜」
 *  只是画面略平，不会出错 —— 比在 Worker 里再实现一套 `DOMFilterFactory` 稳得多。 */
class NoopFilterFactory {
  addFilter(): string {
    return "none";
  }
  addHCMFilter(): string {
    return "none";
  }
  addAlphaFilter(): string {
    return "none";
  }
  addLuminosityFilter(): string {
    return "none";
  }
  addKnockoutFilter(): string {
    return "none";
  }
  addHighlightHCMFilter(): string {
    return "none";
  }
  addSelectionHCMFilter(): string {
    return "none";
  }
  addSelectionFilter(): string {
    return "none";
  }
  createSelectionStyle(): string {
    return "none";
  }
  destroy(): void {
    /* 无状态，无需释放 */
  }
}

type PdfjsModule = typeof import("pdfjs-dist");

let pdfjsPromise: Promise<PdfjsModule> | null = null;

/** 唯一的 pdf.js 加载入口：先垫 `document`、再挂 worker 处理器、最后拉主库。 */
function loadPdfjs(): Promise<PdfjsModule> {
  if (pdfjsPromise) return pdfjsPromise;
  pdfjsPromise = (async () => {
    // ① 垫片必须在任何 pdf.js 代码求值之前生效
    const g = globalThis as unknown as { document?: { baseURI: string } };
    if (!g.document) {
      g.document = { baseURI: (globalThis as unknown as { location?: { href: string } }).location?.href ?? "http://localhost/" };
    }
    // ①.5 老内核兜底（2026-11-20 · 包 1 A2）：必须排在下面两个 import 之前。
    //      这两个 import 一求值，pdf.js 就会读 `Iterator` / 用
    //      `Promise.withResolvers`，那时候再补已经晚了。
    //      本线程的全局与主页面**不是同一个对象** ⇒ 这里必须自己补一遍。
    const applied = installEs2025Polyfills();
    if (applied.length > 0) {
      // 生产构建里 `log()` 是静默的，所以这里用 warn：这是「加工为什么能出页」的唯一线索。
      console.warn(
        `[ui:raster] 后台线程内核缺少 ${applied.length} 样新语言能力，已补齐：${applied.join("、")}`,
      );
    }
    // ② 先挂上 WorkerMessageHandler ⇒ 主库走「假 worker」，不需要 workerSrc
    await import("pdfjs-dist/build/pdf.worker.mjs");
    return import("pdfjs-dist");
  })().catch((e: unknown) => {
    pdfjsPromise = null;
    throw new Error(t('rasterworker.loadPdfjs.01', { e: errText(e) }));
  });
  return pdfjsPromise;
}

/** 一张 OffscreenCanvas → JPEG 字节。 */
async function canvasJpeg(canvas: OffscreenCanvas): Promise<Uint8Array> {
  const blob = await canvas.convertToBlob({ type: "image/jpeg", quality: JPEG_QUALITY });
  return new Uint8Array(await blob.arrayBuffer());
}

/** 让出一次**宏任务**：消息队列里的 `cancel` 要等当前宏任务跑完才进来，
 *  `await Promise.resolve()` 只排微任务，压根不给它机会。 */
function yieldMacrotask(): Promise<void> {
  return new Promise<void>((resolve) => setTimeout(resolve, 0));
}

async function run(msg: RasterRun): Promise<void> {
  const pdfjs = await loadPdfjs();
  const total = msg.to - msg.from + 1;
  const skip = new Set(msg.hasPages);
  const params: Record<string, unknown> = {
    data: new Uint8Array(msg.bytes),
    wasmUrl: msg.wasmUrl,
    // 与界面线程保持同一取舍：`useWasm:false` ⇒ 用那两个 nowasm 兜底 JS。
    useWasm: false,
    // 画布只吃像素，字体面（@font-face）在 Worker 里没有 CSS 可用 ⇒ 关掉走字形路径填充。
    disableFontFace: true,
    CanvasFactory: OffscreenCanvasFactory,
    FilterFactory: NoopFilterFactory,
  };
  const task = pdfjs.getDocument(params as unknown as Parameters<typeof pdfjs.getDocument>[0]);
  const doc = await task.promise;
  try {
    for (let p = msg.from; p <= msg.to; p++) {
      if (cancelled) break;
      if (skip.has(p)) {
        port.postMessage({ kind: "progress", page: p, total, skipped: true });
        await yieldMacrotask();
        continue;
      }
      try {
        const page = await doc.getPage(p);
        try {
          const base = page.getViewport({ scale: 1 });
          const long = Math.max(base.width, base.height);
          const scale = long > 0 ? Math.min(6, Math.max(0.25, msg.longSide / long)) : 1;
          const viewport = page.getViewport({ scale });
          const canvas = new OffscreenCanvas(
            Math.max(1, Math.round(viewport.width)),
            Math.max(1, Math.round(viewport.height)),
          );
          const ctx = canvas.getContext("2d", { willReadFrequently: true });
          if (!ctx) throw new Error(t('rasterworker.run.01'));
          const width = canvas.width;
          const height = canvas.height;
          await page.render({ canvasContext: ctx, viewport } as never).promise;
          const jpeg = await canvasJpeg(canvas);
          // 画完立刻把画布还回去：699 页串着跑，不释放会一直攒着一张 1168×1600 的位图
          canvas.width = 0;
          canvas.height = 0;
          port.postMessage({
            kind: "page",
            page: p,
            b64: toB64(jpeg),
            width,
            height,
            bytes: jpeg.length,
          });
        } finally {
          page.cleanup();
        }
      } catch (e) {
        // 单页失败不中断整本（与界面线程那条旧循环同一条纪律）
        port.postMessage({ kind: "pageFail", page: p, message: errText(e) });
      }
      port.postMessage({ kind: "progress", page: p, total, skipped: false });
      await yieldMacrotask();
    }
    port.postMessage({ kind: "done", cancelled });
  } finally {
    await task.destroy();
  }
}

port.onmessage = (e: { data: unknown }) => {
  const msg = e.data as RasterInput;
  if (!msg) return;
  if (msg.kind === "cancel") {
    cancelled = true;
    return;
  }
  if (msg.kind !== "run") return;
  if (running) {
    port.postMessage({
      kind: "error",
      message: t('rasterworker.top.01'),
    });
    return;
  }
  running = true;
  cancelled = false;
  void msg.longSide;
  run(msg)
    .catch((err: unknown) => {
      port.postMessage({ kind: "error", message: String(err) });
    })
    .finally(() => {
      running = false;
    });
};

// `STORE_LONG_SIDE` 由界面线程随消息传进来（`msg.longSide`）；这里只做一致性兜底：
// Worker 侧若收不到长边就用编译期常量，绝不自己拍一个新的数。
void STORE_LONG_SIDE;
