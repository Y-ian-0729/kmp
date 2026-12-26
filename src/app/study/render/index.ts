// KMP 学习区 · 渲染统一入口（批3）
//
// 阅读页与自检都**只**经过这里，不直接调具体渲染器 —— 这样"新增一种格式"
// 的改动面被限制在本文件的一个 `switch` 分支里，阅读页不必了解任何格式细节。
//
// 分派表（与 `study/parse.rs::detect_format` 的取值一一对应）：
//   pdf   → pdf.ts    （pdf.js：canvas 像素 + 文本层）
//   docx  → docx.ts   （docx-preview：按原 OOXML 排版）
//   md/html/txt → flow.ts（按原文标记 / 原样）
//   image → image.ts  （原图，data: URL 以合 CSP）

import type { DocFormat } from "../ipc";
import { formatShortNameOf, fallbackTip, supportedHint } from "../format-meta";
import type { EpubRenderOutcome } from "./epub";
import { renderPdf } from "./pdf";
import { renderFlow } from "./flow";
// 2026-11-13（html 原生渲染 · 甲方案）：网页走独立画框。
// 它是**静态** import，但拉不动任何第三方库（只用到 ipc），不影响上面那次首屏减负。
import { renderHtmlNative } from "./html-native";
// 2026-11-13（批 2-A 缩放）：网页/电子书的画框**按内容定高**，而缩放只改画框
// **内部**的 `documentElement.zoom`、画框自身宽高不变 ⇒ 原来那套"高度只在宽变时
// 重量"的口子看不见它。阅读页改完倍率必须喊一声，否则新内容被旧高度裁掉一截。
export { refitFramedHeight } from "./html-native";
import { renderImage } from "./image";
import { renderCodeBytes } from "./code";
import { decodeTextSmart } from "./text-detect";
import { t } from '../../locale';
// ── 2026-11-12 首屏减负（隐患 B）──────────────────────────────────────────
// `epub` / `sheet` / `slides` / `office-text` 四家分别拉着 epubjs、xlsx、
// pptx-preview、jszip —— 四个库合计五百万字节左右。它们原先在这里是**静态**
// import，而 `Router.ts` 又静态引 `Study`，于是"用户打开应用看一眼首页，
// 学习区四种格式的解析库已经全部下载并解析完了"。
//
// 改成**真打开那种文件时**才 `import()`：不打开就一个字节都不加载。
// 判断依据不是"我觉得重"，而是实测 —— 改前首屏 chunk 5.6 MB，改后见
// `project-docs/学习助手/·隐患修整.md` 的对照表。
//
// ⚠ 只用 `import type` 引类型（编译期擦除、不产生运行时依赖），
//   值必须走下面 `case` 里的动态 `import()`；把这些名字挪回静态 import
//   就等于把这次优化原样撤销。
type EpubModule = typeof import("./epub");
// docx-preview 约 0.93 MB，但只有用户**真的打开 .docx** 时才会用到 ——
// 与 epub/sheet 同样的按需加载（第 1 轮评审 Q-05：它此前是静态 import，
// 于是首屏包体里白担了一半）。
type DocxModule = typeof import("./docx");
type SheetModule = typeof import("./sheet");
type SlidesModule = typeof import("./slides");
type OfficeTextModule = typeof import("./office-text");

// 自检要按与生产**同一条路径**取 wasm 资产 URL（见 `pdf.ts::pdfWasmUrl`）——
// 若自检自己拼一份 URL，两边漂移时"自检绿 + 渲染空白"会同时成立。
export { pdfWasmUrl } from "./pdf";
// ⚠ 重构步骤 2′：`buildOcrTextLayer` / `ocrBBox` 与三个 `Ocr*Dto` 的再导出已删
//   （`render/ocr-layer.ts` 整文件删除 —— OCR 链不再存在）。
// 批 C1：`openOcrDoc`/`closeOcrDoc` 改名为 `openJobDoc`/`closeJobDoc`（服务通用任务），
//   并新增 `pageJpegForStore`（全量位图任务的取像素入口）。
export { closeJobDoc, openJobDoc, pageJpegForStore, pagePngAtOcrScale } from "./pdf";
// 批 C3：阅读页的位图落盘也走**同一个**编码函数（各写一份 `toBlob('image/jpeg')`
// 迟早分叉 —— 一边改了质量/格式，另一边还是老的，而两边盘上都是 JPEG，看不出来）。
export { canvasJpegB64 } from "./pdf";
// P2（2026-09-29）：按需加载 —— 阅读页"滚到哪画到哪"。
//   · `openReaderDoc` / `paintPdfPageInto`：没有页面位图时的兜底（pdf.js 单页）；
//   · `LazyPages`：建骨架 + 观察可见性。
// ⚠ 重构步骤 2′：`detectInkRegions` 的再导出已随自动检出整条删除。
// 全部从**这一个入口**出去：阅读页若绕过它直接 `import "./render/pdf"`，
// 就多出一条"谁在解析 pdf.js 类型"的隐含依赖。
export { openReaderDoc, paintPdfPageInto } from "./pdf";
// 重构步骤 6：HTML 路径的套索**内容类型分流**（文字 / 公式源码 / 图片字节 / SVG）。
// 自检要按与生产**同一个函数**取载荷 —— 自检自己再写一份抽取就等于测了平行实现。
export { resolveHtmlLassoPayload, pointInPolygon } from "./html-lasso";
// 载荷类型要给 `Reader` 用（`htmlPayload` getter 的返回类型）—— 类型也从本入口出门，
// 否则阅读页得绕过统一入口去 `import "./html-lasso"`。
export type { HtmlLassoKind, HtmlLassoPayload } from "./html-lasso";
// P3：原生文字层 PDF 走懒路径用的两个出口（几何一次取完 / 文字层逐页建）
export { buildPdfTextLayerInto, pdfPageGeometries } from "./pdf";
// `fitScale` 是"页面缩放"的**唯一**纯函数：既有路径与懒路径都用它，
// 两条路的页盒才可能逐像素同源（各写一份 `min(1.4, avail/ptW)` 迟早分叉）。
export { fitScale } from "./pdf";
export {
  LazyPages,
  firstPageAt,
  pageBox,
  PAGE_CLASS,
  PAGE_IMG_CLASS,
  PAGE_HOLD_CLASS,
  // 自检要按类名查文字层（量"这一页有没有字"）；按本文件"自检只经过渲染
  // 统一入口"的口径在这里再导出（出处仍是 `lazy.ts`）。
  TEXT_LAYER_CLASS,
} from "./lazy";

export interface DocRenderOutcome {
  /** 渲染后 DOM 的 `textContent`（判据1 的 T_dom 来源；图片恒为 ""） */
  text: string;
  /** PDF：页数（判据2） */
  pages?: number;
  /** docx：渲染出的 `table` 数（判据3） */
  tables?: number;
  /** docx：渲染出的 `img` 数（判据3） */
  images?: number;
  /** docx：收口成 KaTeX 的 OMML 公式数（重构步骤 6 · `docx_omml_renders_katex`） */
  math?: number;
  /** image：原图是否解码出像素（判据4 对图片的"非空"判据） */
  imgOk?: boolean;
  /**
   * PDF：worker 落在降级链哪一级（`same-origin-url`=级① / `main-thread`=级②）。
   *
   * 为什么要把这个"实现细节"一路带到自检结果里：开工指令 §二 高危① 要求
   * **记录每级结果**。CSP 一旦真的拦掉了 worker，症状是"PDF 画出来了但很卡"或
   * "空白"，两种都不报错；只有把级别写进证据，事后才能判断当时走的是哪条路。
   */
  workerMode?: string;
  /** PDF：落到该级的原因（排查现场的唯一线索） */
  workerReason?: string;
  /**
   * 2026-11-12 格式扩展批：**这个格式当前渲不出来**，容器里放的是解释卡。
   *
   * 为什么要把"渲不出来"当成正常返回值而不是抛异常：
   * 抛异常会让阅读页走"打开失败"的通用错误路径（右下角一条红提示），
   * 而用户真正需要的是**页面上说清怎么办**（另存为 .docx 之类）。
   * 有值时 `text` 是解释卡的文字，`pages/images` 都没有意义。
   */
  unsupported?: DocFormat;
  /** epub：书名、作者、目录、章节数（阅读页的目录侧栏用它） */
  epub?: EpubRenderOutcome;
  /** sheet：渲染出了几张工作表（判据用） */
  sheets?: number;
  /** sheet：实际渲染出来的行数（所有工作表合计） */
  sheetRows?: number;
  /** sheet：内容被截断（界面已说明，这里只是把事实带出去） */
  sheetTruncated?: boolean;
  /** slides：幻灯片页数 */
  slides?: number;
  /** word / slides 走"正文提取"时抽到的段数（0 = 什么都没抽到，页面是说明卡） */
  extractParagraphs?: number;
}

/**
 * 「真要给不出原件的样子」时各自的原因。
 *
 * 2026-11-12 起，只有 `unknown` 还会走到这张卡上：
 *   · sheet / slides（xlsx/xls/csv/ods、pptx）→ 由 SheetJS 与 pptx-preview **真渲染**
 *   · word / slides 的老二进制（doc/wps/ppt/odp）→ 由 `office-text.ts` **抽正文**
 * 但如果某天某条分支退了回去，这里的原因仍然是给人看的，所以逐条留住、按新能力改写。
 */
/** **是函数不是常量**：模块级 Record 在 import 那一刻求值，那时语言还没加载完。 */
function fallbackReason(f: DocFormat): string {
  switch (f) {
    case 'word':
      return t('renderidx.FALLBACK_REASON.01');
    case 'sheet':
      return t('renderidx.FALLBACK_REASON.02');
    case 'slides':
      return t('renderidx.FALLBACK_REASON.03');
    case 'unknown':
      return t('renderidx.FALLBACK_REASON.04');
    default:
      return "";
  }
}

/**
 * `txt` 分支用的解码：**先试 GBK，猜错了再退回 UTF-8**。
 *
 * 为什么不直接 `decodeUtf8`：Windows 上大量 .txt 是记事本按 GBK（ANSI）存的，
 * 用 UTF-8 宽松模式读不报错、只是把每个汉字变成一串 `�`，用户看到的就是
 * 「一打开全是乱码」且没有任何提示。`text-detect.ts` 走的是严格解码，
 * 能真的判断「这份文件到底是 UTF-8 还是 GBK」，猜错的代价只是多一次尝试。
 *
 * Rust 侧的 `read_text_file` 也做了同样的事，这里的顺序与它保持一致：
 * UTF-8 严格 → GB18030 严格 → 宽松 UTF-8（`lossy: true`）。
 */
/**
 * 把正文类文档的字节解成字符串（公开，供成品页那条链复用）。
 *
 * ⚠ 只有一份解码实现：成品页第一次排版要自己解一遍正文，如果另写一份，
 *   两份口径迟早分叉（BOM / GBK 兜底 / lossy 警告各不相同）。
 */
export function decodeFlowText(bytes: ArrayBuffer): string {
  const r = decodeTextSmart(bytes);
  if (r.lossy) {
    // 两种严格解码都不成立 ⇒ 多半不是纯文本。给一句能自圆其说的提示，
    // 但仍把宽松 UTF-8 的结果渲染出来（原文里可能夹着少量二进制段）。
    console.warn("[study-doc] 文本编码两种严格解码都不成立，已按宽松 UTF-8 显示");
  }
  return r.text;
}

/**
 * 把一份文档渲染进 `container`（调用前须为空）。
 *
 * `container` 会挂上 `study-doc` 类与 `data-format` —— 样式全部由
 * `styles.css` 里 `.study-doc*` 这一组**只作用于本容器**的规则提供，
 * 不出现任何会改变原文排版的全局规则（批3 UI 契约）。
 */
export async function renderDoc(
  container: HTMLElement,
  bytes: ArrayBuffer,
  fmt: DocFormat,
  /** 文档键（阅读页传路径）。只有 pdf 用它：OCR 要复用这次解析出来的文档句柄。 */
  key?: string,
  /** pdf 专用：**逐页**回调（该页渲完即调）。手写层 / 位图落盘据此逐页做，不必等整本渲完。 */
  onPage?: (pageNo: number, total: number, pageEl: HTMLElement) => void,
  /**
   * 用户选的缩放倍率（1 = 「适合宽度」）。只有 pdf 的"打开时全画"这条路径要它；
   * 其余格式的放大是给人已渲染好的 DOM 加 `zoom`，由 `Reader` 统一施加，
   * 不必穿到这里来（穿进来反而会让每个渲染器各自实现一遍放大）。
   */
  zoom = 1,
): Promise<DocRenderOutcome> {
  container.classList.add("study-doc");
  container.dataset.format = fmt;

  switch (fmt) {
    case "pdf": {
      const r = await renderPdf(container, bytes, key, onPage, zoom);
      return {
        text: r.text,
        pages: r.pages,
        workerMode: r.workerMode,
        workerReason: r.workerReason,
      };
    }
    case "docx": {
      const { renderDocx } = (await import("./docx")) as DocxModule;
      const r = await renderDocx(container, bytes);
      return { text: r.text, tables: r.tables, images: r.images, math: r.math };
    }
    case "md":
    case "txt": {
      // `key` 传下去：md 正文里的相对路径图片靠它定位到文档所在目录
      // （`flow.ts` 的 `resolveDocImages`）。txt 用不到，传了也无害。
      const r = renderFlow(container, decodeFlowText(bytes), fmt, key);
      return { text: r.text };
    }
    // ── 2026-11-13（html 原生渲染 · 甲方案，master 拍板）────────────────
    // `.html` 从上面那个合并分支里**拆出来了**：md/txt 走"按语义排版"，
    // 而网页自带版式，必须原样装进一个独立画框（iframe）才不失真。
    // 旧通道会连 `<style>` 一起删掉，网页只剩裸文字 —— 那是 master 报的
    // 「和浏览器差别这么大」的唯一原因。沙箱不放开脚本，详见 `html-native.ts`。
    case "html": {
      const r = await renderHtmlNative(container, decodeFlowText(bytes), key);
      return { text: r.text };
    }
    // ── 2026-11-12 格式扩展批：下面 6 个分支是本批新增 ──────────────────
    // ── 2026-11-13 补：`code` / `data` 也要 `await` ─────────────────────
    // `renderCodeBytes` 现在是 async —— 它在**打开源码文件时**才动态加载
    // highlight.js（193 种语言，minify 1057.6 KB）。这个体积绝不能进首屏，
    // 所以这里虽然多了一个 `await`，实际是把 1MB 从"每次启动"挪到"看源码时"。
    case "code": {
      return await renderCodeBytes(container, bytes, fileNameHint(key), {});
    }
    case "data": {
      // data 比 code 多一步：JSON 会被重排成缩进格式（压缩成一行的接口返回、package.json
      // 直接读几乎没法看）。非 JSON 的 yaml/toml 原样，见 `prettifyJson` 的文件注释。
      return await renderCodeBytes(container, bytes, fileNameHint(key), { prettyJson: true });
    }
    case "epub": {
      // 打开 epub 才把 epubjs 拉进来（约 1.1 MB 源码）。
      const { renderEpub } = (await import("./epub")) as EpubModule;
      const r = await renderEpub(container, bytes);
      return { text: r.text, images: r.images, epub: r };
    }
    case "image": {
      const r = await renderImage(container, bytes);
      return { text: r.text, imgOk: r.imgOk };
    }
    case "sheet": {
      // ── 2026-11-12 Office 纯前端批：表格不再是"打不开" ──────────────────
      // xlsx/xlsm/xls/csv/tsv/ods 全部由 SheetJS 解成**真格子**渲染。
      // 老 .xls（BIFF8）也能读 —— SheetJS 自己实现了 BIFF 记录流解析，
      // 不依赖用户的 Excel。失败（加密/损坏）时内部已放说明卡、不抛异常。
      //
      // 打开表格才把 SheetJS 拉进来（首屏减负，见文件头）。
      const { renderSheet } = (await import("./sheet")) as SheetModule;
      const r = renderSheet(container, bytes, fileNameHint(key));
      return {
        text: r.text,
        sheets: r.sheets,
        sheetRows: r.rows,
        sheetTruncated: r.truncated,
      };
    }
    case "slides": {
      // pptx 走 pptx-preview 真渲染（背景/图片/形状/文字框位置都按原文件）；
      // 老 .ppt/.odp 它读不了 ⇒ 退化成"抽出每页文字"并在页面顶部交底。
      //
      // 判据是"扩展名是不是 OOXML zip"：pptx-preview 只认 zip 包，
      // 所以 pptm（宏）/ potx·potm（模板）同样能读；ops 与 odp·otp 走正文提取。
      const fileName = fileNameHint(key);
      const ext = extOf(fileName);
      const isOoxml = ext === "pptx" || ext === "pptm" || ext === "potx" || ext === "potm";
      if (isOoxml) {
        const { renderSlides } = (await import("./slides")) as SlidesModule;
        const r = await renderSlides(container, bytes, fileName);
        return { text: r.text, slides: r.pages };
      }
      const { renderOldSlides } = (await import("./office-text")) as OfficeTextModule;
      const r = await renderOldSlides(container, bytes, fileName);
      return { text: r.text, extractParagraphs: r.paragraphs };
    }
    case "word": {
      // docx 在 case "docx" 里走 docx-preview（完整排版）。到这里的只有
      // doc/dot/wps/wpt/rtf/odt/ott —— 纯前端没有排版渲染器，给正文。
      const { renderWordText } = (await import("./office-text")) as OfficeTextModule;
      const r = await renderWordText(container, bytes, fileNameHint(key));
      return { text: r.text, extractParagraphs: r.paragraphs };
    }
    case "unknown":
    default: {
      // ★ 为什么这里需要一个"什么都不做只解释"的分支（而不是报错或空白）──────
      // 走到这里的只有**真认不出**的文件（扩展名不在表里、内容也不像文本）。
      // 但"读不了"和"没反应"是两回事：界面上必须说清"为什么打不开、
      // 你可以怎么办"，而不是留一片白 —— 这正是本次需求
      //（用户看到"一直显示转换中"）要解决的核心体验问题。
      const notice = buildFallbackNotice(fmt, fileNameHint(key));
      container.appendChild(notice);
      return { text: container.textContent ?? "", unsupported: fmt };
    }
  }
}

/** 从文档键（阅读页传的是完整路径）里取文件名，给语言识别 / 提示文案用。 */
function fileNameHint(key?: string): string {
  if (key === undefined || key === "") return "";
  const seg = key.split(/[\\/]/).filter((s) => s !== "");
  return seg[seg.length - 1] ?? key;
}

/**
 * 读不了时的"解释卡"。
 *
 * 三条信息缺一不可：
 *   ① 这份文件**是什么**（文件名 + 判出的类目）—— 让用户确认没拿错文件
 *   ② **为什么**读不了（每种格式的原因不同，见 `fallbackReason()`）
 *   ③ **怎么办**（另存为 / 换格式的具体动作）
 * 只有 ①②没有③，等于换了个地方报错。
 */
function buildFallbackNotice(fmt: DocFormat, fileName: string): HTMLElement {
  const box = document.createElement("div");
  box.className = "study-doc__fallback";

  const h = document.createElement("div");
  h.className = "study-doc__fallback-title";
  const suffix = extOf(fileName);
  h.textContent =
    fileName === ""
      ? t('renderidx.buildFallbackNotice.01', { p1: formatShortNameOf(fmt) })
      : t('renderidx.buildFallbackNotice.02', { fileName: fileName });
  box.appendChild(h);

  const why = document.createElement("p");
  why.className = "study-doc__fallback-why";
  why.textContent = fallbackReason(fmt);
  box.appendChild(why);

  const tip = document.createElement("p");
  tip.className = "study-doc__fallback-tip";
  tip.textContent = fallbackTip(suffix) ?? t('renderidx.buildFallbackNotice.03', { SUPPORTED_HINT: supportedHint() });
  box.appendChild(tip);

  return box;
}

/** 文件名的小写扩展名（不含点）；没有扩展名返回空串。 */
function extOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}
