// KMP 学习区 · PDF 渲染器（批3）
//
// ══ 本文件最重要的一个决定：worker 怎么加载 ══════════════════════════════
//
// 实测 `src-tauri/tauri.conf.json` 的 CSP：
//   default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline';
//   img-src 'self' data:; ... object-src 'none'; base-uri 'self'; frame-ancestors 'none'
// **没有 `worker-src`** ⇒ worker 回落到 `default-src 'self'`，即只允许**同源** worker。
//
// 而 pdf.js 只有在 worker 与页面**不同源**时才去做 blob: 包装：
//   pdf.mjs:16301  if (!PDFWorker._isSameOrigin(window.location, workerSrc))
//   pdf.mjs:16302      workerSrc = PDFWorker._createCDNWrapper(new URL(workerSrc, window.location).href);
//   pdf.mjs:16246  _createCDNWrapper = url => URL.createObjectURL(new Blob([...]))
// ⇒ 只要给 pdf.js 一个**同源** URL，它就 `new Worker(同源URL)`，不产生 blob:，
//   CSP 的 `'self'` 直接覆盖，**不需要放宽 CSP**。
//
// 所以级① 用 vite 的 `?url` 把 worker 变成同源 asset。下面 `probeSameOriginWorker`
// 逐条验证"同源 URL 真的能起 worker"，而不是假设它能 —— 假设错了会得到
// "PDF 渲染成空白"这种最难查的失败。
//
// 降级链（逐级试，结果写进交付证据）：
//   级① 同源 `?url` worker                      ← 本文件
//   级② 主线程（fake worker）                    ← 本文件
//   级③ Rust 侧 pdf-extract 纯文本（丢版式）      ← study/parse.rs，属**未达标**降级
//
// ── 另一条**独立**的降级：图像解码的 wasm 资产（2026-09-29 真文档实测发现）─────
// 上面三级说的是“worker 怎么起、文字怎么来”；这条说的是“**位图能不能被解出来**”，
// 两者互不相干，所以单独列。
// pdfjs-dist 6.x 把 JBIG2 与 CCITT G4 的解码搬进了 wasm，资产必须由**宿主**提供
//（`getDocument({ wasmUrl, useWasm })`）。漏了它的症状是**整页空白**，
// 而页数、文本层、锚点、区域检测**全都正常** —— 断言与截图都发现不了。
// 详见 `pdfWasmUrl()` 与 `renderPdf()` 里的注释。
//
// 级② 为什么可行：`import("pdfjs-dist/build/pdf.worker.mjs")` 会挂
// `globalThis.pdfjsWorker`（pdf.worker.mjs:65078），于是 pdf.js 在
// `#initialize()` 的**第一行**就走进 `#setupFakeWorker()`（pdf.mjs:16293）
// —— 根本不创建 Worker，也就不受 worker-src 约束。

// ⚠ 2026-09-30 批 T11：pdf.js 从**静态 import 改为按需加载**（下面 `loadPdfjs()`）。
//
// 为什么必须改（T5 已实证，那是"平板主壳完全起不来"的根因）：
//   pdfjs-dist 6.3.289 在**模块顶层**执行
//     `typeof Iterator.prototype.join != "function" && (Iterator.prototype.join = …)`
//   （上游 `node_modules/pdfjs-dist/build/pdf.mjs:797-801`），而 `Iterator` 是 ES2025 全局。
//   平板 WebView 是 Chromium 116（`typeof Iterator === "undefined"`，实测）
//   ⇒ **模块求值期**抛 ReferenceError ⇒ **同一个 chunk 里所有更靠后的代码都不执行**
//   ⇒ `main.ts` 的 boot 一行没跑 ⇒ Router/侧边栏从未创建 ⇒ 整个主壳空白。
//   静态 import 把"PDF 这个可选功能"和"主壳"绑进了同一个 chunk —— 那正是隐含耦合。
//   改动态 import 之后 pdf.js 落进**独立 chunk**，只有真的要用 PDF 时才求值。
//
// 类型仍走**类型专用 import**（`Pdfjs`，编译期擦除、不进运行时，也不会把 pdf.js 拉进主 chunk）。
import type * as Pdfjs from "pdfjs-dist";
// ⚠ 必须是 `?url`：把 worker 变成**同源 asset**，而不是内联/打包进主 chunk。
//    若这里被内联成 data: URL，CSP 的 'self' 不允许 data: worker，级① 立刻失效
//    —— probeSameOriginWorker 对此有显式断言。
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";
// 老内核兜底（2026-11-20 · 包 1 A2）：把 pdf.js 6.3 要的新语言能力补上。
//
// ⚠ 这里的 import 是**普通静态 import**，看起来跟「按需加载」相矛盾，但不矛盾：
//    这个模块**不 import pdf.js**，只是一堆 `if (typeof … !== 'function')` 判断，
//    体积一两 KB、求值无副作用、不会把 pdf.js 拉进主 chunk。
//    而它必须在 `import("pdfjs-dist")` **之前**跑完 —— 用静态 import 是最稳的保证，
//    靠「在 loadPdfjs 里先 await 一个动态 import」会在某些打包路径下被提升顺序。
import { installEs2025Polyfills, missingPdfEngineGlobals } from "./es-polyfills";
import { errText, t } from "../../locale";

/** pdf.js 模块的运行时形状（= `import("pdfjs-dist")` 的返回类型）。 */
type PdfjsModule = typeof import("pdfjs-dist");

/** 按需加载的**唯一缓存**（成功才缓存；失败清空，见 `loadPdfjs`）。 */
let pdfjsModule: Promise<PdfjsModule> | null = null;

/**
 * 引擎能力门槛（批 T11 §4.3）：**在加载 pdf.js 之前**先验内核有没有它要的全局。
 *
 * ── 为什么必须有它（否则就是"半修"）────────────────────────────────────
 * pdf.js 6.3 的入口在模块顶层就引用 `Iterator`（见文件头），且正文里**直接使用**
 * `Promise.withResolvers`（Chrome 119+；实测那处**不是 polyfill**）。
 * 缺任一项 ⇒ PDF 一定不可用，但症状是"整页空白 / 白屏 / 点了没反应"——
 * 恰好是本项目最忌讳的**静默失效**。
 * ⇒ 这里提前拦下并说清原因，让 Reader 的渲染失败提示
 *   （`Reader.ts` 的 `page-reader__error`：`这份文档没能渲染出来：<e>`）能显示**人话**。
 *
 * ⚠ 判据是"这两个全局够不够用"，不是"版本号够不够新"：都在 ⇒ 放行（不误伤新内核）。
 */
function assertPdfEngineCapable(): void {
  // ── 2026-11-20 · 包 1（master 拍板 A2）：先补再验，不再「缺就拒」─────────
  //
  // 原先这里只做一件事：缺 `Iterator` / `Promise.withResolvers` 就抛。
  // 后果是平板上 PDF **整条链不可用**（Chromium 116 缺 25 样），而系统 WebView
  // 由厂商决定、用户改不了 ⇒ 等于把 PDF 挂在了别人手里。
  //
  // 现在改成「先把 25 样补齐，再验最低门槛」：
  //   · 新内核（桌面 WebView2、将来的新平板）：补丁一样都不补（全部已存在）
  //     ⇒ 行为与改之前**完全一致**；
  //   · 老内核（本机平板 Chromium 116）：补齐后门槛过 ⇒ PDF 可用。
  // 实测依据（平板真机）：补 25 样后同一本 PDF 完整渲染成功，
  // 首页 40ms、3 页共 192ms、非白像素 6.6%（真画出内容，不是白屏）。
  const applied = installEs2025Polyfills();
  if (applied.length > 0) {
    // 用 warn 不用 log：`log()` 只在开发构建输出，生产里看不到（见 src/app/log.ts）。
    // 这一行在真机上就是「PDF 为什么现在能开了」的唯一线索，必须留。
    console.warn(`[ui:pdf] 内核缺少 ${applied.length} 样新语言能力，已补齐：${applied.join("、")}`);
  }
  // 补完再验：极少数内核上某些内建属性是 non-configurable（补不上），
  // 那种情况下照旧如实报错 —— 不许因为「我补过了」就假装能跑。
  const missing = missingPdfEngineGlobals();
  if (missing.length === 0) return;
  throw new Error(
    t('pdfr.assertPdfEngineCapable.01', { p1: missing.join(" / ") }) +
      t('pdfr.assertPdfEngineCapable.02'),
  );
}


/**
 * pdf.js 的**唯一加载入口**（按需 + 幂等；失败不缓存）。
 *
 * ⚠ `openPdfTask` / `resolvePdfWorker` 两个出口都先 `await` 它，谁都不会在"未加载"时用句柄。
 */
function loadPdfjs(): Promise<PdfjsModule> {
  if (!pdfjsModule) {
    assertPdfEngineCapable();
    pdfjsModule = import("pdfjs-dist").catch((e: unknown) => {
      // 失败清缓存：把 WebView 升级完之后**不必重启 App** 就能再试一次。
      pdfjsModule = null;
      throw new Error(t('pdfr.loadPdfjs.01', { e: errText(e) }));
    });
  }
  return pdfjsModule;
}

export type PdfWorkerMode = "same-origin-url" | "main-thread";

export interface PdfWorkerDecision {
  mode: PdfWorkerMode;
  /** 为什么落到这一级（写进交付证据，也是排查现场的唯一线索） */
  reason: string;
}

/** 图像解码 wasm 资产在产物里的目录名。
 *
 *  与 `vite.config.ts::pdfWasmAssets` 写进 `dist/` 的位置**一一对应** ——
 *  改一处不改另一处，症状就是“整页空白”（见 `renderPdf` 里那段）。
 *  必须以 `/` 结尾：pdf.js 是把它当**目录前缀**拼文件名的。 */
const WASM_DIR = "wasm/";

/**
 * pdf.js v6 的 wasm 资产目录，返回**同源绝对 URL**（以 `/` 结尾）。
 *
 * ── 为什么必须是绝对 URL，不能写 `"wasm/"` ──────────────────────────────
 * 解码器有两条取资产的路径，**解析基准不同**：
 *   · wasm 本体：`FetchBinaryData` 消息 → **主线程** fetch，基准是 `document.baseURI`；
 *   · JS 兜底：worker 里 `import(wasmUrl + "jbig2_nowasm_fallback.js")`，
 *     相对路径的基准是 **worker 自己的位置**（`/assets/pdf.worker.min-*.mjs`）
 *     ⇒ 变成 `/assets/wasm/…` ⇒ 404。
 * 绝对 URL 与“谁在解析”无关，两条路径都对。
 *
 * 自检的 `pdf_wasm_asset_reachable` 按**同一个函数**取值去 `fetch`，
 * 所以“自检绿”与“渲染真的取得到”是同一条路径，不是两份口径。
 */
export function pdfWasmUrl(): string {
  return new URL(WASM_DIR, document.baseURI).href;
}

/** 量不出宽度时的兜底缩放（容器还没布局，`clientWidth === 0`）。
 *
 *  ⚠ 它**不再是**"页面的最大缩放"（2026-11-14 第五轮纠正）：
 *    · 旧注释写着"上限管别把 A4 撑破阅读栏"，于是 `fitScale` 里乘的是
 *      `min(1.4, avail / baseWidth)`。而阅读页的页盒在**扫描件那条路上**是
 *      `avail × 倍率`（`lazy.ts` 的 `pageBox`），两条路因此对不上：
 *      真书《材料科学基础》页宽 514.49pt、容器 900px ⇒ 旧公式给 `514.49 × 1.4 = 720z`，
 *      而页盒是 `900z` —— **永远差 80%**。用户从 130% 跳到 140% 时会触发
 *      "改走 pdf.js 重画"，画面从 1170px 掉到 1008px：倍率变大、画面反而变小。
 *    · 现在页面宽度**只有一个口径**：`可用宽 × 用户倍率`（= 标准 PDF 阅读器的
 *      "适合宽度"再乘倍率）。`avail / baseWidth` 本身就实现了"别撑破阅读栏"，
 *      不需要再压一个 1.4。
 */
const PAGE_SCALE_FALLBACK = 1.4;

/**
 * 按容器可用宽算"刚好放下"的缩放，再乘上用户选的倍率。
 *
 * ── 唯一口径（2026-11-14 第五轮定稿，别再改回去）──────────────────────
 * 页面在屏幕上的宽度 = `availWidth × zoom`，**两条渲染路线必须一样**：
 *   · 扫描件：`lazy.ts::pageBox(availWidth × zoom)`
 *   · 文字层 PDF：`baseWidth × fitScale(baseWidth, availWidth, zoom)`
 * 所以这里**只能是** `(availWidth / baseWidth) × zoom`，不能带任何上限。
 *
 * 一旦给 `fitScale` 加"最大 1.4 倍"这类上限，两条路就会出现固定比例差
 * （旧实现差 80%），而缩放恰好跨过"改用 pdf.js 重画"的门槛时，
 * 画面宽度会从 `avail × z` 突然掉到 `baseWidth × 1.4 × z` ⇒
 * **倍率在涨、画面在缩**（master 实测 130% → 140% 就是这样）。
 *
 * 量不出宽度（容器还没布局，`clientWidth === 0`）时退回 `PAGE_SCALE_FALLBACK`：
 * 那种情况下任何取值都无从判断，硬编一个"安全值"只会在别处出问题。
 *
 * ⚠ 全项目只有这一个函数算页面缩放，调用点共 4 处
 *   （本文件 `paintCanvasInto` / `buildPdfTextLayerInto` / `renderPdf` 逐页文字层，
 *   以及 `Reader.ts` 懒路径的页盒宽）。**加参数后必须逐处补上倍率**，
 *   漏一处不会报错，症状是「画面放大了、但文字层没放大」⇒ 圈选圈到隔壁的字，
 *   看着一切正常、极难查。
 */
export function fitScale(baseWidth: number, availWidth: number, zoom = 1): number {
  const z = Number.isFinite(zoom) && zoom > 0 ? zoom : 1;
  if (baseWidth <= 0 || availWidth <= 0) return PAGE_SCALE_FALLBACK * z;
  // 适合宽度（`avail / baseWidth`）× 用户倍率。**不许再套 min()**：
  // 那会让"文字层 PDF"与"扫描件"的页宽出现固定比例差，症状见上面的注释。
  return (availWidth / baseWidth) * z;
}

let cached: PdfWorkerDecision | null = null;

/**
 * 探测并确定 worker 加载方式。结果**进程内缓存**：
 * pdf.js 的 `GlobalWorkerOptions.workerSrc` 是全局单例，反复改写没有意义，
 * 且每次渲染都重新探测会在同一进程里打出多条互相矛盾的日志。
 */
export async function resolvePdfWorker(): Promise<PdfWorkerDecision> {
  if (cached) return cached;
  const decision = await probeSameOriginWorker(workerUrl);
  cached = decision;

  // 运行时句柄：pdf.js 到这里才被真正加载（唯一加载入口 = `loadPdfjs`）。
  // ⚠ 局部变量名仍叫 `pdfjsLib`：`tools/audit_pdf_entry.py` 的 P2 不变量
  //   （"只有 resolvePdfWorker 能写 workerSrc"）按**字面量**扫描，改名会让那条守卫失明。
  const pdfjsLib = await loadPdfjs();

  // 两级都要设 workerSrc：
  //   级① —— pdf.js 直接拿它 new Worker
  //   级② —— 走 #mainThreadWorkerMessageHandler 分支，其实读不到它；
  //           但设上无害，且万一 pdf.js 将来改变判定顺序也不会因"未设置"而 throw
  pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;

  if (decision.mode === "main-thread") {
    // 级②：让 `globalThis.pdfjsWorker` 存在，pdf.js 便不再创建 Worker。
    // 动态 import：这 2.2MB 的模块只在降级时才进内存，正常路径不付这份代价。
    await import("pdfjs-dist/build/pdf.worker.mjs");
  }
  // ⚠ 前缀用项目约定的 `[ui:<模块>]`（不是 `[study:pdf]`）。
  //   理由不是"统一好看"，是**可检索性**：worker 加载方式出问题时，
  //   排查的人按 `[ui:` 捞日志 —— 前缀不统一 ⇒ 痕迹存在但捞不到 ⇒ 等于没记。
  //   （同族 `ui:reader` / `ui:ink` / `ui:card` / `ui:docx` … 共 8 个运行期模块都是这个前缀；
  //     `[study:*]` 那一族是自检层的 `[study:selftest]`，不是运行期 UI。）
  console.warn(`[ui:pdf] worker 加载方式=${decision.mode} 原因=${decision.reason}`);
  return decision;
}

/** 自检用：取上次探测结果（未探测过则为 null，不触发探测）。 */
export function pdfWorkerDecision(): PdfWorkerDecision | null {
  return cached;
}

/**
 * 逐条验证同源 worker 可用性。任一条不成立 ⇒ 级②。
 *
 * 为什么要三条而不是一条：三种失败**症状相同**（PDF 空白/worker 静默起不来）
 * 但根因完全不同，只查一条会把"资源 404"误判成"CSP 拦截"，
 * 于是证据里写下的原因是错的 —— 那比没有原因更糟。
 */
async function probeSameOriginWorker(url: string): Promise<PdfWorkerDecision> {
  if (!url) {
    return { mode: "main-thread", reason: t('pdfr.probeSameOriginWorker.01') };
  }
  if (url.startsWith("data:")) {
    return {
      mode: "main-thread",
      reason: t('pdfr.probeSameOriginWorker.02'),
    };
  }
  if (url.startsWith("blob:")) {
    return {
      mode: "main-thread",
      reason: t('pdfr.probeSameOriginWorker.03'),
    };
  }

  // 条①：CSP 是否允许构造 worker。
  // 被 worker-src/default-src 拦掉时 `new Worker` **同步**抛 SecurityError。
  try {
    const probe = new Worker(url, { type: "module" });
    probe.terminate();
  } catch (e) {
    return {
      mode: "main-thread",
      reason: t('pdfr.probeSameOriginWorker.04', { e: errText(e) }),
    };
  }

  // 条②：资源是否真的取得到。
  // 404 时 `new Worker` **不抛**，只在异步 error 事件里失败 —— 只查条①会把
  // "文件没打进产物"漏过去，然后 PDF 静默空白。
  try {
    const res = await fetch(url);
    if (!res.ok) {
      return { mode: "main-thread", reason: t('pdfr.probeSameOriginWorker.05', { status: res.status }) };
    }
    const ct = res.headers.get("content-type") ?? "";
    if (!/javascript|ecmascript/i.test(ct)) {
      // MIME 不对时浏览器拒绝作为 module worker 执行（严格 MIME 检查）
      return { mode: "main-thread", reason: t('pdfr.probeSameOriginWorker.06', { p1: ct || t('pdfr.probeSameOriginWorker.07') }) };
    }
  } catch (e) {
    return { mode: "main-thread", reason: t('pdfr.probeSameOriginWorker.08', { e: errText(e) }) };
  }

  return {
    mode: "same-origin-url",
    reason: t('pdfr.probeSameOriginWorker.09', { url: url }),
  };
}

/**
 * 文档句柄登记表（key → pdf.js 文档）。
 *
 * ── 为什么要留着它 ────────────────────────────────────────────────────
 * OCR 要拿"**原生分辨率**的整页像素"，而屏幕上的 canvas 只有 660px（fit 缩放）。
 * 重新 `getDocument` 一次太贵（71 MB 要重新解析），所以渲染时把那次的句柄留下，
 * 之后按页离屏渲染。
 * ⚠ 代价：**句柄不能 destroy**（destroy 之后 `getPage` 会抛）。见 `renderPdf` 尾部的注释。
 */
/**
 * 打开一份 PDF 的**唯一入口**。
 *
 * ── 为什么必须只有一个入口（实测教训）──────────────────────────────────
 * `GlobalWorkerOptions.workerSrc` 是 pdf.js 的**全局单例**，且只在
 * `resolvePdfWorker()` 里设置一次。此前它的唯一调用点在 `renderPdf()` 内部 ——
 * 也就是暗含"必须先渲染过一份 PDF"这个前提。
 * 任务是**第二条**开文档的路径（它不渲染任何页），于是从列表页直接点「制作」时
 * worker 从未被设置，`getDocument` 直接抛：
 *     Error: No "GlobalWorkerOptions.workerSrc" specified.
 * ⇒ 把初始化钉在唯一的开文档入口里，而不是靠"记得在每处补一行"。
 *   将来出现第三条路径时，只要它走这里就不会再漏。
 */
async function openPdfTask(bytes: ArrayBuffer): Promise<Pdfjs.PDFDocumentLoadingTask> {
  await resolvePdfWorker();
  // 句柄：上一步已把 pdf.js 加载完（resolvePdfWorker → loadPdfjs），这里只是取回来。
  // ⚠ 仍叫 `pdfjsLib`，理由同 `resolvePdfWorker` 里那段（守 `audit_pdf_entry.py` 的 P1）。
  const pdfjsLib = await loadPdfjs();
  return pdfjsLib.getDocument({
    data: new Uint8Array(bytes),
    wasmUrl: pdfWasmUrl(),
    useWasm: false,
  });
}

const pdfDocs = new Map<
  string,
  { task: Pdfjs.PDFDocumentLoadingTask; doc: Pdfjs.PDFDocumentProxy }
>();

/**
 * **任务专用**的文档句柄（与阅读页的分开存，互不干扰）。
 *
 * ⚠ 2026-09-30 批 C1 改名：`ocrDocs`/`openOcrDoc`/`closeOcrDoc` → `jobDocs`/`openJobDoc`/`closeJobDoc`。
 *   OCR 链在重构步骤 2′ 已整条删除，这两个函数服务的是**通用任务**（现在的唯一使用者
 *   是 `study/bitmap-job.ts` 的全量位图制作）⇒ 旧名字会让人以为还有一条 OCR 链。
 *
 * ── 为什么不能共用一张表 ────────────────────────────────────────────────
 * 两边的键都是**文档路径**。共用时，一方收尾 `destroy()` 会把另一方的句柄
 * 一起销毁 —— 症状只是"另一侧突然取不到像素"，不报错、看不出原因。
 * 分离之后两边各自的生命周期完全独立。
 */
const jobDocs = new Map<
  string,
  { task: Pdfjs.PDFDocumentLoadingTask; doc: Pdfjs.PDFDocumentProxy }
>();

/**
 * 给任务开一份**独立**的文档句柄（不渲染任何页面）。
 *
 * ⚠ 任务**不能**复用阅读页的句柄：用户可能是从列表页直接点「制作」的，
 *   压根没打开过这份文档 ⇒ 那时阅读页的表里是空的。
 */
export async function openJobDoc(key: string, bytes: ArrayBuffer): Promise<number> {
  const task = await openPdfTask(bytes);
  const doc = await task.promise;
  const old = jobDocs.get(key);
  if (old && old.doc !== doc) {
    try {
      await old.task.destroy();
    } catch {
      /* 旧句柄销毁失败不影响本次 */
    }
  }
  jobDocs.set(key, { task, doc });
  return doc.numPages;
}

/** 关闭任务句柄（任务收尾时调，别把几十 MB 的文档一直吊着）。 */
export async function closeJobDoc(key: string): Promise<void> {
  const e = jobDocs.get(key);
  if (!e) return;
  jobDocs.delete(key);
  try {
    await e.task.destroy();
  } catch {
    /* 收尾失败不阻断 */
  }
}

/**
 * 把**一页的像素**画进 `pageEl`（canvas 插在文字层之前）。返回 canvas 与字符层要的 viewport。
 *
 * ── 为什么必须抽成"唯一实现"────────────────────────────────────────────
 * 页面的 DOM 形状（canvas 在文字层之前、`--total-scale-factor` 的值、
 * `dpr` 的换算、`page.cleanup()` 的时机）有一整套隐含契约，CSS 与锚点层都依赖它。
 * P2 之后有**两条**进入路径（打开时全画 / 滚到才画）——
 * 各写一份的话，两条路会在这四个细节上慢慢分叉，而症状只是"懒加载的页看着有点歪"。
 */
async function paintCanvasInto(
  pageEl: HTMLElement,
  page: Pdfjs.PDFPageProxy,
  avail: number,
  zoom = 1,
): Promise<{ canvas: HTMLCanvasElement; viewport: Pdfjs.PageViewport }> {
  // 先按 scale=1 量出该页原始尺寸，再据此算"刚好放进容器"的缩放（见 `fitScale`）。
  const baseViewport = page.getViewport({ scale: 1 });
  const scale = fitScale(baseViewport.width, avail, zoom);
  const viewport = page.getViewport({ scale });
  // TextLayer 内部用 `--total-scale-factor` 换算字号与尺寸，它必须等于 viewport 的 scale
  // （否则文字层与画布错位）。
  pageEl.style.setProperty("--total-scale-factor", String(scale));

  const canvas = document.createElement("canvas");
  canvas.className = "study-doc__canvas";
  // 按设备像素比放大位图、按 CSS px 缩回显示：Retina / 125% 缩放下不糊
  const dpr = window.devicePixelRatio || 1;
  const cssW = Math.floor(viewport.width);
  const cssH = Math.floor(viewport.height);
  canvas.width = Math.floor(cssW * dpr);
  canvas.height = Math.floor(cssH * dpr);
  canvas.style.width = `${cssW}px`;
  canvas.style.height = `${cssH}px`;
  // 插在**最前**：树序必须是 canvas → 文字层 → 手写层（手写层在最上面）
  pageEl.insertBefore(canvas, pageEl.firstChild);

  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error(t('pdfr.paintCanvasInto.01'));
  await page.render({
    canvasContext: ctx,
    canvas,
    viewport,
    transform: dpr === 1 ? undefined : [dpr, 0, 0, dpr, 0, 0],
  }).promise;

  // 页盒显式写死：懒路径的骨架盒是**按比例占位**的，这里把它校正到真实像素尺寸。
  // 两条路径写同一组数 ⇒ eager 侧写的值与 canvas 的 CSS 尺寸恒等，等于没有变化。
  pageEl.style.width = `${cssW}px`;
  pageEl.style.height = `${cssH}px`;
  return { canvas, viewport };
}

/**
 * 为**阅读页**打开一份文档句柄（懒路径用；除打开句柄外不做任何事）。
 *
 * ── 为什么必须是独立出口而不是复用 `renderPdf` ──────────────────────────
 * 懒路径的前提就是"**先不画任何页**"。而 `renderPdf` 的语义是"打开并画完整本"，
 * 复用它等于把 P2 想避开的 70 s 又请回来。
 * ⚠ 句柄仍然登记在 `pdfDocs` 里（阅读页那张表）—— 别新建第三张表：
 *   `pagePngAtOcrScale`（套索取原生像素）会两张表都查，多一张就查不到，
 *   而症状只是"圈选时取不到像素"。
 */
export async function openReaderDoc(
  key: string,
  bytes: ArrayBuffer,
): Promise<Pdfjs.PDFDocumentProxy> {
  const task = await openPdfTask(bytes);
  const doc = await task.promise;
  const old = pdfDocs.get(key);
  if (old && old.doc !== doc) {
    try {
      // 销毁的是 **loadingTask**（`PDFDocumentProxy` 只有 `cleanup()`）
      await old.task.destroy();
    } catch {
      /* 旧句柄销毁失败不影响本次 */
    }
  }
  pdfDocs.set(key, { task, doc });
  return doc;
}

/**
 * 懒路径的兜底：把**单独一页**画进已存在的页元素。
 *
 * ⚠ **不碰文字层**，一个字符都不加：
 *   · 原生文字层 PDF 的文字层由 `buildPdfTextLayerInto` 在**打开时一次建全**
 *     （见 `Reader.renderDoc`），这里再建一遍只会叠层、把行整层抹掉；
 *   · 扫描件在重构步骤 2′ 之后**没有文字层**（OCR 链已整条删除），本来就没东西可建。
 *   容器文本量（T_dom）不许被"画像素"顺手改掉 —— 那类改动**不报错**，
 *   只表现为"出来的卡内容对不上"。
 */
export async function paintPdfPageInto(
  pageEl: HTMLElement,
  doc: Pdfjs.PDFDocumentProxy,
  pageNo: number,
  avail: number,
  zoom = 1,
): Promise<void> {
  const page = await doc.getPage(pageNo);
  try {
    await paintCanvasInto(pageEl, page, avail, zoom);
  } finally {
    // 渲完就还资源：699 页的页对象全留着会吃掉可观内存
    page.cleanup();
  }
}

/**
 * 逐页的**原始尺寸**（scale=1，pt）。懒路径用它算页盒比例。
 *
 * 为什么整本一次取完：`getPage` × 699 实测只要 **≈103 ms**（P2 的拆项实测），
 * 而它是唯一能给出"这一页多大"的东西 —— 用它换来的是"骨架一建好就是正确的尺寸"，
 * 于是**画上去不会引起任何回流位移**（懒加载最怕的就是"图一出来整页往下跳"）。
 */
export async function pdfPageGeometries(
  doc: Pdfjs.PDFDocumentProxy,
): Promise<{ width: number; height: number }[]> {
  const out: { width: number; height: number }[] = [];
  for (let i = 1; i <= doc.numPages; i++) {
    const page = await doc.getPage(i);
    const vp = page.getViewport({ scale: 1 });
    out.push({ width: vp.width, height: vp.height });
    page.cleanup();
  }
  return out;
}

/**
 * 把**一页的原生文字层**建进已存在的页元素（懒路径用；不画像素）。
 *
 * ── 为什么文字层必须"一次建全"，而像素可以懒 ────────────────────────────
 * ⚠ 原始理由已成历史：当初是因为 `anchors/map.ts::alignNorm` 拿文字层做双指针
 *   对齐（DOM 里少一段文字 ⇒ 两侧顺序对不上 ⇒ 整篇错位，O6-4 修的正是这类）；
 *   **该模块已随批 1b 删除**。
 * 但结论**刻意保留**：文字层是 pdf.js 的定位协议（`--total-scale-factor` / `inset:0`），
 * 属 master 明令不许动的排版资产 ⇒ 不要顺手把它改成「滚到才建」。
 *
 * ⚠ **不碰 canvas**：像素由 `paintPdfPageInto` 那条路负责；两件事分开，
 *   才能让"文字层已就绪"与"这一页画出来了"各自独立成立。
 */
export async function buildPdfTextLayerInto(
  pageEl: HTMLElement,
  doc: Pdfjs.PDFDocumentProxy,
  pageNo: number,
  avail: number,
  zoom = 1,
): Promise<number> {
  const layer = pageEl.querySelector<HTMLElement>(".study-doc__text-layer");
  if (!layer) return 0;
  const page = await doc.getPage(pageNo);
  try {
    const base = page.getViewport({ scale: 1 });
    const viewport = page.getViewport({ scale: fitScale(base.width, avail, zoom) });
    // TextLayer 用 `--total-scale-factor` 换算字号与尺寸，必须等于 viewport 的 scale
    pageEl.style.setProperty("--total-scale-factor", String(viewport.scale));
    const tc = await page.getTextContent();
    // 运行时句柄（按需加载的唯一入口；这里只是取回来）
    const pdfjsLib = await loadPdfjs();
    const tl = new pdfjsLib.TextLayer({ textContentSource: tc, container: layer, viewport });
    await tl.render();
    let n = 0;
    for (const it of tc.items) if ("str" in it && typeof it.str === "string") n += it.str.length;
    return n;
  } finally {
    page.cleanup();
  }
}

export interface OcrPagePng {
  png: string;
  width: number;
  height: number;
}

/** OCR 的目标长边（像素）。≈ 一页 7 in ⇒ ≈300 dpi，是 OCR 的舒适区。 */
const OCR_TARGET_LONG_SIDE = 2200;
/** 缩放上下限：下限保证不糊，上限防住"离谱尺寸页"把内存打爆。 */
const OCR_MIN_SCALE = 1.5;
const OCR_MAX_SCALE = 6;

/**
 * 把某页按 **OCR 尺度**离屏渲染成 PNG（裸 base64）。
 *
 * 为什么是"离屏重渲"而不是"抓屏幕上的 canvas"：fit 缩放下 canvas 只有 660×903，
 * 而源图是 2112×2894 —— 直接抓等于把分辨率砍到 1/3 再喂给 OCR。
 * 那个损失**不会报错**，只会让识别率悄悄变差（正是本项目最怕的静默失效）。
 */
export async function pagePngAtOcrScale(key: string, pageNo: number): Promise<OcrPagePng | null> {
  // 两个登记表都看：`pdfDocs` 是阅读页渲完留下的，`jobDocs` 是**任务自己的**。
  // 任务必须能在用户不在阅读页时独立取像素 —— 否则"切到别的功能也继续"不成立。
  const doc = pdfDocs.get(key)?.doc ?? jobDocs.get(key)?.doc;
  if (!doc) return null;
  const page = await doc.getPage(pageNo);
  const base = page.getViewport({ scale: 1 });
  const longSide = Math.max(base.width, base.height);
  const scale = Math.min(OCR_MAX_SCALE, Math.max(OCR_MIN_SCALE, OCR_TARGET_LONG_SIDE / longSide));
  const vp = page.getViewport({ scale });
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.floor(vp.width));
  canvas.height = Math.max(1, Math.floor(vp.height));
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  await page.render({ canvasContext: ctx, canvas, viewport: vp }).promise;
  const url = canvas.toDataURL("image/png");
  // 渲完就还资源：699 页的页对象全留着会吃掉可观内存
  page.cleanup();
  return {
    png: url.replace(/^data:image\/png;base64,/, ""),
    width: canvas.width,
    height: canvas.height,
  };
}

/** 页面位图的**存储尺度**（长边，像素）。
 *
 * ⚠ 必须与后端 `pages_cache::STORE_MAX_SIDE`(1600) **一致** —— 两边漂了不会报错，
 *   只会让磁盘体积白涨（前端渲大了）或让显示变糊（前端渲小了）。
 *   G3 的 `bitmap_job_fills_all_pages` 用**字面量 1600** 把这一对钉住。
 *
 * ── 为什么不沿用 OCR 那套"渲 2200 再让后端缩到 1600" ────────────────────
 * 那等于多算 1.9 倍的像素（纯白烧 CPU + 主线程时间）。位图只服务**显示**，
 * 所以直接渲到存储尺度。
 */
const STORE_TARGET_LONG_SIDE = 1600;
/** 渲染色缩放的上下限：上限防"离谱尺寸页"把内存打爆，下限防小页被放大到荒谬。 */
const STORE_MIN_SCALE = 0.25;
const STORE_MAX_SCALE = 6;

export interface StorePageJpeg {
  /** **裸 base64**（不带 `data:image/jpeg;base64,` 前缀，与 `study_page_bitmap_put` 同口径） */
  jpeg: string;
  width: number;
  height: number;
}

/**
 * 把某页按**存储尺度**离屏渲成 JPEG（`study/bitmap-job.ts` 的取像素入口）。
 *
 * ── 为什么只认**任务自己的**句柄（`jobDocs`）────────────────────────────
 * 任务可以从**列表页**起（用户压根没打开过这份文档）⇒ 阅读页那张表是空的。
 * 反过来，若在这里回落到 `pdfDocs`，任务收尾的 `destroy()` 就有可能伤到阅读页
 * —— 那正是两张表分开存的理由（见 `jobDocs` 上面的注释）。
 *
 * ── 为什么用 `toBlob` 而不是 `toDataURL` ────────────────────────────────
 * 实测（1167×1600 画布）：同步 `toDataURL('image/png')` **63–69 ms**（全程占主线程），
 * 而异步 `toBlob('image/jpeg', 0.92)` 只要 **17–20 ms** 且编码不占主线程；
 * 载荷从 2.49 MB 掉到 ≈195 KB。这两条合起来是滚动卡顿（B-NEW）的同一个修法。
 */
export async function pageJpegForStore(
  key: string,
  pageNo: number,
): Promise<StorePageJpeg | null> {
  const doc = jobDocs.get(key)?.doc;
  if (!doc) return null;
  const page = await doc.getPage(pageNo);
  try {
    const base = page.getViewport({ scale: 1 });
    const longSide = Math.max(base.width, base.height);
    const scale = Math.min(
      STORE_MAX_SCALE,
      Math.max(STORE_MIN_SCALE, STORE_TARGET_LONG_SIDE / longSide),
    );
    const vp = page.getViewport({ scale });
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(vp.width));
    canvas.height = Math.max(1, Math.round(vp.height));
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;
    await page.render({ canvasContext: ctx, canvas, viewport: vp }).promise;
    const jpeg = await canvasJpegB64(canvas);
    if (!jpeg) return null;
    return { jpeg, width: canvas.width, height: canvas.height };
  } finally {
    // 渲完就还资源：699 页的页对象全留着会吃掉可观内存
    page.cleanup();
  }
}

/**
 * canvas → **裸 base64 JPEG**（异步，不占主线程）。
 *
 * 两个调用方（都是"把一页画布变成要落盘的缓存"）：
 *   · `pageJpegForStore`（批 C1，全量位图任务，渲到 store 尺度）；
 *   · `Reader.savePageBitmap`（批 C3，阅读页滚到哪存到哪的安全网）。
 *
 * ⚠ 刻意不用 `btoa(String.fromCharCode(...bytes))`：那样要把整幅位图展开成
 *   调用参数字符串，1600 长边的一张图会直接**爆栈**（实测踩过，25 万字节就炸）。
 *   `FileReader.readAsDataURL` 由浏览器在后台做这次转换，且本身是异步的。
 */
export function canvasJpegB64(canvas: HTMLCanvasElement): Promise<string | null> {
  return new Promise((resolve) => {
    canvas.toBlob(
      (blob) => {
        if (!blob) {
          resolve(null);
          return;
        }
        const fr = new FileReader();
        fr.onload = () => {
          const s = typeof fr.result === "string" ? fr.result : "";
          // ⚠ 前缀按 **MIME 通配**（原先是硬编码 `image\/jpeg`）：编码格式一换，
          //   硬编码的 replace 会**静默不匹配** ⇒ 裸 base64 变成带 `data:` 前缀的串
          //   ⇒ 后端 `decode_b64` 解不开，而报错点离这里很远。
          resolve(s.replace(/^data:[^;]*;base64,/, ""));
        };
        fr.onerror = () => resolve(null);
        fr.readAsDataURL(blob);
      },
      "image/jpeg",
      0.92,
    );
  });
}

export interface PdfRenderOutcome {
  pages: number;
  /** 渲染后 DOM 里可见文字（未归一化；归一化与比对由 Rust 侧统一做） */
  text: string;
  workerMode: PdfWorkerMode;
  workerReason: string;
}

/**
 * 渲染 PDF：逐页 canvas（像素）+ 透明文本层（可选中、且是判据1 的 T_dom 来源）。
 *
 * 为什么必须叠加文本层而不是只画 canvas：
 *   ① 判据1 取的是容器 `textContent` —— 只画 canvas 则 textContent 为空，命中率 0；
 *   ② 批4 的锚点层要落在**文字**上，没有文本层就没有可点的字。
 * 文本层由 pdf.js 官方 `TextLayer` 生成：它把每个文字片段绝对定位到与 canvas
 * 完全重合的位置（left/top 用百分比、字号用 `--total-scale-factor` 换算），
 * 文字色透明 —— 视觉上仍是原文，交互上是真文字。这正是 pdf.js 自家阅读器的做法。
 */
export async function renderPdf(
  container: HTMLElement,
  bytes: ArrayBuffer,
  /** 文档键（阅读页传路径）。给了它才会把句柄留下来供 OCR 复用。 */
  key?: string,
  /**
   * **逐页**回调：该页渲完时立刻调一次。
   *
   * ── 为什么必须有它（实测驱动的回归修复）──────────────────────────────
   * 页面附加层（手写层）原来是「`renderPdf` 返回之后」才一次性建的
   * ⇒ 必须等**全部页**渲完；699 页要 ~70 s，期间一页也写不了字。
   * 逐页就绪 ⇒ 第一页立刻可用，其余随进度陆续出现。
   *
   * ⚠ 重构步骤 2′：原来第 4 个参数是**自动检出的绘制块区域**（`detectInkRegions`），
   *   那条链已整条删除 ⇒ 参数缩成三份（页号 / 总页数 / 页元素）。
   */
  onPage?: (
    pageNo: number,
    /** 总页数 —— 渲染进度条要它 */
    total: number,
    pageEl: HTMLElement,
  ) => void,
  /**
   * 用户选的缩放倍率（1 = 「适合宽度」）。阅读页的缩放按钮会把当前倍率传进来，
   * 于是"打开时就把整本画完"这条老路径也能按倍率画，而不是只有懒路径认倍率
   * （两条路各认一套的话，同一份文档换个入口打开，页就大小不一）。
   */
  zoom = 1,
): Promise<PdfRenderOutcome> {
  const decision = await resolvePdfWorker();

  // 保留 loadingTask：`destroy()` 在**它**身上（`PDFDocumentProxy` 只有 `cleanup()`）。
  // 不 destroy 的话每渲染一份 PDF 就多留一个 worker，自检连渲染多份时会累积。
  //
  // ── v6 的第二个坑：JBIG2 **与 CCITT G4** 的解码搬进了 wasm ────────────────
  // pdfjs-dist 6.x 把这两者合并进同一个解码器（worker 里
  // `class JBig2CCITTFaxImage extends WasmImage`，`_filename = "jbig2.wasm"`），
  // 资产由宿主给。**不传 `wasmUrl` 时它的行为是“静默丢掉这张图”**：
  //   取 wasm 404 → 退 JS 兜底（`jbig2_nowasm_fallback.js`）也 404 →
  //   `throw new Jbig2Error("JBig2 failed to initialize")` → `getOperatorList`
  //   捕获后**跳过该 XObject**，只留一条 warning。
  // 于是整页渲染成**空白**，症状与“原件本来就是空白页”一模一样。实测 699 页
  // 扫描书：**628 个 CCITT 页全白 / 71 个 JPEG 页正常** —— 恰好等于两种编码的页数，
  // 这正是“不是原件问题、也不是渲染管线坏了，而是**一种解码器没资产**”的指纹。
  //
  // `useWasm: false` 强制走 pdf.js 官方**纯 JS 兜底**（`jbig2_nowasm_fallback.js`
  // 就是它为无 wasm 环境发的）。于是**不必**在 CSP 上开 `'wasm-unsafe-eval'` ——
  // 与上面“同源 worker 不需要放宽 CSP”是同一个取舍（CSP 只增不减，能不放宽就不放宽）。
  // 代价：G4 解码走 JS（Node 侧 A/B 实测单页 open+decode 同量级，都约 100ms）。
  // 若将来嫌慢：把 `useWasm` 改回 true，并在 `tauri.conf.json` 的 script-src 里加
  // `'wasm-unsafe-eval'` —— 这两处是配套的，改一处不改另一处会退回“整页空白”。
  const task = await openPdfTask(bytes);
  const doc = await task.promise;
  if (key) {
    // 同键的旧句柄先销毁，否则反复打开同一份文档会累积
    const old = pdfDocs.get(key);
    if (old && old.doc !== doc) {
      try {
        // ⚠ 销毁的是 **loadingTask**，不是 doc：本版 pdf.js 的
        //   `PDFDocumentProxy` 只有 `cleanup()`，`destroy()` 在 task 上。
        //   （写错的话 tsc 会报 "Property 'destroy' does not exist" —— 它抓出来了。）
        await old.task.destroy();
      } catch {
        /* 旧句柄销毁失败不影响本次 */
      }
    }
    pdfDocs.set(key, { task, doc });
  }
  const total: number = doc.numPages;
  let text = "";

  // 可用宽**只在开头量一次**：逐页量会在第一页画完后变（第一页撑宽了容器，
  // 于是第二页算出的缩放与第一页不同）—— 同一份 PDF 各页大小不一，那不是"原文"。
  const avail = container.clientWidth;

  for (let i = 1; i <= total; i++) {
    const page = await doc.getPage(i);
    // TextLayer 要一个 viewport；缩放口径与 `paintCanvasInto` 完全一致（同一个 `fitScale`）。
    // ⚠ 这里**只**为文字层算它：像素那一份在 `paintCanvasInto` 里自己算，
    //   两处用的是同一个纯函数 ⇒ 不存在"画布与文字层各用一个 scale"的可能。
    const baseViewport = page.getViewport({ scale: 1 });
    const viewport = page.getViewport({ scale: fitScale(baseViewport.width, avail, zoom) });

    const pageEl = document.createElement("div");
    pageEl.className = "study-doc__page";
    pageEl.dataset.page = String(i);
    const textLayerEl = document.createElement("div");
    textLayerEl.className = "study-doc__text-layer";
    pageEl.appendChild(textLayerEl);
    container.appendChild(pageEl);

    // 像素部分走**唯一实现**（与懒路径同一份代码，见 `paintCanvasInto`）
    await paintCanvasInto(pageEl, page, avail, zoom);

    const tc = await page.getTextContent();
    // 运行时句柄（按需加载的唯一入口；这里只是取回来）
    const pdfjsLib = await loadPdfjs();
    const layer = new pdfjsLib.TextLayer({
      textContentSource: tc,
      container: textLayerEl,
      viewport,
    });
    await layer.render();


    for (const it of tc.items) {
      if ("str" in it && typeof it.str === "string") text += it.str;
    }
    text += "\n";
    // 逐页就绪 ⇒ 立刻交给调用方（阅读页据此当场挂上那一页的手写层、把位图落盘）
    if (onPage) onPage(i, total, pageEl);
    page.cleanup();
  }

  // ⚠ **有 key 时不销毁**：`pagePngAtOcrScale` 还要用这个句柄按页离屏渲染。
  //   `task.destroy()` 之后 `getPage` 会抛，套索就永远拿不到原生像素了 ——
  //   而症状只是"套索取整页图一直返回 null"，看起来像圈选失败，其实是句柄被自己销毁了。
  if (!key) {
    await task.destroy();
  }
  return {
    pages: total,
    text,
    workerMode: decision.mode,
    workerReason: decision.reason,
  };
}
