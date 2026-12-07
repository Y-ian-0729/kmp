/**
 * 成品页的读写编排（阶段 1A：md/txt → 1B：+docx → 1C：+image → 阶段 2：其余格式）。
 *
 * ── 这一层解决什么 ──────────────────────────────────────────────────────
 * 分页本身在 `paged.ts`，磁盘在 `products.rs`。夹在中间的三件事放在这里：
 *   ① **秒开**：清单有效 ⇒ 直接按页读 HTML 摆出来，不重排；
 *   ② **建成品**：清单没有 ⇒ 排一次，边排边落盘，最后写清单；
 *   ③ **失效**：源文件换了 / 页宽变了 / 引擎版本变了 ⇒ 重排并覆盖。
 *
 * ── 为什么页宽是"存档里的固定值"，不是"现在的窗口宽"──────────────────────
 * 这正是 master 要的那件事：**拉窗口，正文不动**。窗口宽只决定"纸放大到多大"，
 * 不决定"每行排多少个字"。所以打开成品时**从不重新量可用宽**去排版。
 *
 * ⚠ 唯一例外：**第一次排版**（还没有成品）必须知道页宽。那时取的可用宽会被
 *   永久记进清单 —— 之后换窗口、换全屏，都按这个数走。
 */
import {
  studyDocBytes,
  studyProductsClear,
  studyProductsImage,
  studyProductsManifest,
  studyProductsManifestPut,
  studyProductsPage,
  studyProductsPutPage,
  type ProductManifest,
} from "../ipc";
import {
  bodyHtmlOf,
  defaultGeometry,
  paginateInto,
  type PagedGeometry,
} from "./paged";
import { renderFlow } from "./flow";
import { renderDocxSections } from "./docx";
import { decodeFlowText, renderDoc } from "./index";
import { t } from '../../locale';

/**
 * 走成品页的格式。
 *
 * ── 为什么是这些、而不是全部 ─────────────────────────────────────────────
 * · `md` / `txt` / `docx` / `code` / `data` / `word` / `sheet` / `slides`：
 *   产出是**一棵可以搬来搬去的 DOM**（段落、表格、代码行、幻灯片块），
 *   所以能切进固定页盒，享受"拉窗口不动 + 秒开"。
 * · `image`：内容只有一个 `<img>`，没有"排版"可预计算 —— 但它同样需要
 *   **固定纸**（见下面 `IMAGE_BODY_CLASS` 那段），所以也走成品页，
 *   只是页内容不落盘（原图就在磁盘上，再存一份 base64 等于把文件翻倍）。
 * · `html` / `epub`：正文活在一个**独立浏览上下文**（`<iframe srcdoc>`）里。
 *   把它们装进纸盒要穿透 iframe 的内部排版，越界风险高；本轮保持画框路，
 *   但**画框宽度同样是存档值**，所以"拉窗口不动"这一条对它们也成立。
 * · `pdf`：早就是"一次性落盘"的成品页（位图 + 页盒），不必再包一层。
 */
export const PRODUCT_FORMATS = new Set([
  "md",
  "txt",
  "docx",
  "image",
  "code",
  "data",
  "sheet",
  "slides",
  "word",
]);

/** 成品页路径能处理的格式集合。 */
export type ProductFormat =
  | "md"
  | "txt"
  | "docx"
  | "image"
  | "code"
  | "data"
  | "sheet"
  | "slides"
  | "word";

/**
 * docx 正文容器的样式身份。
 *
 * `docx` 这个类名**必须带上**：docx-preview 自生成的 CSS 全部以 `.docx` 为前缀
 * （`.docx p{margin:0pt;min-height:1em}`、`.docx table{border-collapse:collapse}`、
 * `.docx span{white-space:pre-wrap}`…）。成品页只存段落内容、不存外层
 * `<section class="docx">`，所以这个类名由正文容器自己提供。
 */
const DOCX_BODY_CLASS = "docx";

/**
 * 图片正文容器的样式身份（见 `styles.css` 里同名的三条规则）。
 *
 * 为什么图片也要"一张纸"：图片的显示尺寸现在只受 `max-width:100%` 约束，
 * 于是窗口一宽图就变大、一窄就变小 —— 而用户圈在图上某一处的批注是按
 * **页内比例**存的，纸变了大小比例虽然不变，但"看起来图被拉来拉去"这件事
 * 本身就是 master 说的"渲染器和页面对不上"。纸固定之后图就钉在那里。
 */
const IMAGE_BODY_CLASS = "study-pg__body--image";

/** 通用装箱（code/sheet/slides/word/data）的正文容器身份。 */
const FLOW_BODY_CLASS = "study-doc__flow";

/**
 * 一页的宽高比（A4 竖向 = 297/210 ≈ 1.414）。
 *
 * 页宽固定后页高就跟死，否则"一张纸"的长宽比每份文档都不同，
 * 用户体验上会像"每本书的纸不一样大"。
 */
const PAGE_ASPECT = Math.SQRT2;

/** 收藏：已加载的清单（同一份文档不必反复问后端）。 */
const manifests = new Map<string, ProductManifest | null>();

/**
 * 正文容器的样式身份：md 与 txt 走的是**两套完全不同的排版规则**
 * （`.study-doc__md` 有标题字号/段落间距，`.study-doc__txt` 是 `pre-wrap` 保原样）。
 *
 * ⚠ 从 `flow.ts` 的产物的类名里**原样取**，不在这里手抄一份 ——
 *   手抄的话，将来 `flow.ts` 改了类名，分页之后的排版会静默变成默认样式
 *   （标题和正文一样大、段落挤在一起），而代码上只是"两个字符串没对上"。
 */
function bodyClassFor(flow: HTMLElement): string {
  const cs = Array.from(flow.classList).filter((c) => c !== "study-doc__flow");
  const all = ["study-doc__flow", ...cs];
  return all.join(" ");
}

/** 某格式的正文容器样式身份（秒开路径用；排一次那条路从产物里取）。 */
function bodyClassForFormat(format: ProductFormat): string {
  if (format === "docx") return DOCX_BODY_CLASS;
  if (format === "image") return IMAGE_BODY_CLASS;
  // md / txt：样式身份必须与 `flow.ts` 建出来的那一个一致（它按格式加类）。
  if (format === "md" || format === "txt") return `study-doc__flow study-doc__${format}`;
  // 其余格式的版式规则挂在**具体元素**上（`.study-doc__code`、`.study-doc__sheet`…），
  // 正文容器只需要"是一块流"这个身份。
  return FLOW_BODY_CLASS;
}

/** 忘了这份文档的清单缓存（重排后必须调，否则一直读旧数）。 */
export function forgetProduct(docPath: string): void {
  manifests.delete(docPath);
}

/**
 * 算这次排版用的固定几何。
 *
 * `availWidth` 只在**第一次**排版时用到；已有成品时**必须传清单里的值**
 * （见文件头那段说明）。
 */
export function geometryOf(pageWidth: number): PagedGeometry {
  const w = Math.max(320, Math.round(pageWidth));
  return defaultGeometry(w, Math.round(w * PAGE_ASPECT));
}

/**
 * 把 docx 的那份 CSS 装进文档里（同一份文档只装一次）。
 *
 * ⚠ 为什么必须装：成品页只存段落内容、不存外层 `<section class="docx">`，
 *   而 docx 的段落间距 / 表格边框 / `pre-wrap` 全靠 docx-preview 自生成的那份
 *   `<style>`（823 字符，全部以 `.docx` 为前缀）。不装它，秒开时整页退回
 *   浏览器默认样式（字挤成一行、表格没有边框）。
 *
 * ⚠ 为什么从清单里读而不是"每次重新生成"：秒开那条路**根本没有跑 docx-preview**，
 *   生成不出这份 CSS；而重建一次 docx 只为了拿 CSS，等于把"秒开"作废。
 */
function ensureDocxCss(host: HTMLElement, css: string): void {
  if (css.trim() === "") return;
  const doc = host.ownerDocument;
  // 挂在 host 上而不是 `document.head`：离开阅读页时它跟着 DOM 一起消失，
  // 不会给下一次打开别的文档留下"上一本书的斜体规则"。
  const existing = host.querySelector<HTMLStyleElement>("style[data-kmp-docx-css]");
  if (existing) {
    if (existing.textContent !== css) existing.textContent = css;
    return;
  }
  const style = doc.createElement("style");
  style.setAttribute("data-kmp-docx-css", "");
  style.textContent = css;
  host.appendChild(style);
}

/**
 * 图片页的内容：把原图渲进已经建好的那张纸里。
 *
 * ── 为什么图片的页内容**不落盘** ─────────────────────────────────────────
 * 原图本来就在磁盘上（`study_doc_bytes` 一次读回）。把它的 base64 再存一份进
 * `p00001.html`，等于让每张图占两份空间（一张 3.5MB 的图 base64 之后 4.7MB），
 * 而"秒开"能省下的那点时间还不如多读一次盘。所以图片成品只存**清单**
 * （页数、页宽、页高），页内容每次现场渲 —— 它没有"排版"可预计算。
 */
async function paintImagePage(
  docPath: string,
  pageEl: HTMLElement,
  geometry: PagedGeometry,
): Promise<void> {
  const body = pageEl.querySelector<HTMLElement>(`.${"study-pg__body"}`);
  if (!body) return;
  body.replaceChildren();
  const bytes = await studyDocBytes(docPath);
  const scratch = document.createElement("div");
  // 复用现成的图片渲染器（它负责魔数嗅探、data URL、加载失败兜底）。
  await renderDoc(scratch, bytes, "image", docPath, undefined, 1);
  for (const child of Array.from(scratch.childNodes)) body.appendChild(child);
  // 纸宽写死之后，图片必须"装得下"而不是"按原尺寸顶出去"。
  body.classList.add(IMAGE_BODY_CLASS);
  body.style.left = `${geometry.padX}px`;
  body.style.right = `${geometry.padX}px`;
  body.style.top = `${geometry.padY}px`;
  body.style.bottom = `${geometry.padY}px`;
}

/** 建一张空纸（不装箱，内容由调用方填）。 */
function newEmptyPage(
  geometry: PagedGeometry,
  pageNo: number,
  bodyClass: string,
): { el: HTMLElement; body: HTMLElement } {
  const el = document.createElement("div");
  el.className = "study-doc__page";
  el.dataset.page = String(pageNo);
  el.style.width = `${geometry.pageWidth}px`;
  el.style.height = `${geometry.pageHeight}px`;
  el.style.setProperty("--total-scale-factor", "1");
  const body = document.createElement("div");
  body.className = `study-pg__body ${bodyClass}`.trim();
  body.style.left = `${geometry.padX}px`;
  body.style.right = `${geometry.padX}px`;
  body.style.top = `${geometry.padY}px`;
  body.style.bottom = `${geometry.padY}px`;
  el.appendChild(body);
  return { el, body };
}

/**
 * 成品页的"按页懒读"。
 *
 * ── 为什么不是直接复用 `lazy.ts::LazyPages` ──────────────────────────────
 * `LazyPages` 是给 PDF 用的：它自己建页盒、自己管文本层，并且把"页里放什么"
 * 完全交给 `bitmapOf`。成品页这边页盒已经由 `loadProduct` 摆好了（Reader 也
 * 已经按这些元素挂了手写层，换元素会让墨迹层全掉），所以这里只做四件事：
 * 盯视口、读一页、填进**已有的**页盒、补图。
 *
 * ── 三条照抄 `lazy.ts` 的纪律 ────────────────────────────────────────────
 * ① 骨架先全建出来（滚动条高度 = 文档总长；手写层挂载点必须稳定）；
 * ② 占位文案走 `data-hold` + CSS `content: attr()`，**绝不写 textContent**
 *    （会污染"容器文本 == 正文文本"这条判据）；
 * ③ 自己"探"真正的滚动容器，**不许退回被观察元素本身**（它的高度等于内容高度，
 *    会让所有页一次性判定为可见 ⇒ 懒读退化成全读）。
 */

/** 占位块类名（与 `lazy.ts` 同一个，样式在 `styles.css`）。 */
const PAGE_HOLD_CLASS = "study-doc__page-hold";

/** 一次打开里"已取过的图"（名称 → data URI）。离开这本书就释放，**不是常驻缓存**。 */
type ImageCache = Map<string, string>;

interface LazyCtx {
  host: HTMLElement;
  docPath: string;
  total: number;
  geometry: PagedGeometry;
  bodyClass: string;
  pageEls: HTMLElement[];
  images: ImageCache;
  inlining: Set<string>;
  done: boolean[];
  busy: Set<number>;
  io: IntersectionObserver | null;
  disposed: boolean;
}

/** 每个文档一份（同一时刻只读一本书）。 */
const lazies = new Map<string, ProductLazy>();

function findScroller(from: HTMLElement | null): HTMLElement {
  let node: HTMLElement | null = from?.parentElement ?? null;
  while (node) {
    const style = getComputedStyle(node);
    const oy = style.overflowY;
    if ((oy === "auto" || oy === "scroll" || oy === "overlay") && node.clientHeight > 0) {
      return node;
    }
    node = node.parentElement;
  }
  return document.documentElement;
}

/** 页内所有"图还没补"的占位 `<img>`。 */
function pendingImgs(pageEl: HTMLElement): HTMLImageElement[] {
  return Array.from(pageEl.querySelectorAll<HTMLImageElement>("img[data-kmp-img]")).filter(
    (img) => !img.dataset.kmpImgDone,
  );
}

export class ProductLazy {
  private readonly ctx: LazyCtx;
  /** 每读进一页就报一次"已有几页有字"（进度条用）。 */
  private progressSink: ((painted: number, total: number) => void) | null = null;

  /** 注册进度回调（阅读页用它把"已显示 N/M 页"报给用户）。 */
  setProgressSink(fn: ((painted: number, total: number) => void) | undefined): void {
    this.progressSink = fn ?? null;
  }

  constructor(
    host: HTMLElement,
    docPath: string,
    total: number,
    geometry: PagedGeometry,
    bodyClass: string,
    pageEls: HTMLElement[],
  ) {
    this.ctx = {
      host,
      docPath,
      total,
      geometry,
      bodyClass,
      pageEls,
      images: new Map(),
      inlining: new Set(),
      done: new Array<boolean>(total).fill(false),
      busy: new Set<number>(),
      io: null,
      disposed: false,
    };
  }

  /**
   * 已填好的页数（有字的页）。
   *
   * ⚠ 与"页盒数量"不是一回事：骨架是**一次全摆完**的，所以 `pageEls.length`
   *   一上来就等于总页数；这个数只数真的读进内容的那些。进度条要用后者报，
   *   否则会出现"一打开就 12/12 页"，而那时只有一页有字。
   */
  get painted(): number {
    return this.ctx.done.filter(Boolean).length;
  }

  /** 真正失败的页数（读不出来 / 图取不到）。 */
  get failed(): number {
    return this.ctx.pageEls.filter((el) => el.dataset.productFailed === "1").length;
  }

  /** 开始盯视口：第一页立刻读，其余滚近了再读。 */
  start(): void {
    const { host, pageEls } = this.ctx;
    // 每页先摆一个占位块（文案走 CSS `content: attr()`）。
    for (let i = 0; i < pageEls.length; i += 1) {
      const hold = document.createElement("div");
      hold.className = PAGE_HOLD_CLASS;
      hold.dataset.hold = t('products.start.01', { p1: i + 1 });
      pageEls[i].appendChild(hold);
    }
    if (typeof IntersectionObserver === "undefined") {
      // 没有观察器（老内核/自检夹具）就当"全部可见"，宁可多读也别白屏。
      // 第 1 页那次单独记下来给 `firstPaint` 等（顺序与另一支一致）。
      this.firstJob = this.paint(1);
      for (let p = 2; p <= this.ctx.total; p += 1) void this.paint(p);
      return;
    }
    const root = findScroller(host);
    const margin = Math.max(300, root.clientHeight * 1.5);
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (!e.isIntersecting) continue;
          const page = Number((e.target as HTMLElement).dataset.productPage ?? "0");
          if (page > 0) void this.paint(page);
        }
      },
      { root, rootMargin: `${margin}px 0px ${margin}px 0px`, threshold: 0 },
    );
    this.ctx.io = io;
    for (let i = 0; i < pageEls.length; i += 1) io.observe(pageEls[i]);
    // 第一页主动画：`firstPaint` 的语义是"打开完成 = 首屏有字"。
    // 把这次读的 Promise 记下来 —— `firstPaint()` 要**等它**，不能直接再 `paint(1)`：
    // 那时第 1 页正在读（`busy`），`paint` 会立刻返回，`done[0]` 还是 false，
    // 于是被误判成"成品读不出来"、白跑一次重排。
    this.firstJob = this.paint(1);
  }

  /** 第 1 页那次读的 Promise（`firstPaint` 用来等待）。 */
  private firstJob: Promise<void> | null = null;

  /**
   * 读一页并填进页盒，然后把这一页的图一张张补上。
   *
   * 幂等：同一页并发调用只会读一次；`dispose()` 之后不再动作。
   */
  async paint(page: number): Promise<void> {
    const c = this.ctx;
    if (c.disposed || page < 1 || page > c.total) return;
    if (c.done[page - 1] || c.busy.has(page)) return;
    c.busy.add(page);
    try {
      let html: string;
      try {
        html = await studyProductsPage(c.docPath, page);
      } catch (err) {
        // 清单说做完了、这一页却读不出来 ⇒ 这份成品坏了。
        // ⚠ 不许"跳过继续摆"（会得到一本缺页的书而封面页码全对）；
        //   也不许静默留白 —— 把原因写在这一页上，并让**下次打开**重排。
        console.warn("[study-doc] 成品页读失败：", page, err);
        this.markFailed(page, t('products.paint.01'));
        manifests.set(c.docPath, null);
        return;
      }
      if (c.disposed) return;
      const el = c.pageEls[page - 1];
      if (!el || !el.isConnected) return;
      const body = el.querySelector<HTMLElement>(".study-pg__body");
      if (!body) return;
      body.innerHTML = html;
      delete body.dataset.productPending;
      el.querySelector(`.${PAGE_HOLD_CLASS}`)?.remove();
      c.done[page - 1] = true;
      // 报"已有几页有字"（不是"摆了几张纸"）—— 骨架是一次全摆完的。
      this.progressSink?.(this.painted, c.total);
      // 图不阻塞"字可见"：先让文字上屏，再一张张补。
      void this.fillImages(page);
    } finally {
      c.busy.delete(page);
    }
  }

  /** 把这一页的 `data-kmp-img` 占位逐张换成真的 `src`。 */
  private async fillImages(page: number): Promise<void> {
    const c = this.ctx;
    const el = c.pageEls[page - 1];
    if (!el || c.disposed) return;
    const imgs = pendingImgs(el);
    for (const img of imgs) {
      const name = img.dataset.kmpImg ?? "";
      if (!name) continue;
      let uri = c.images.get(name);
      if (!uri) {
        try {
          const b64 = await studyProductsImage(c.docPath, name);
          // mime 从扩展名推（后端只写 png/jpg/gif/webp/bmp 五种）。
          const ext = name.split(".").pop() ?? "";
          const mime =
            ext === "png"
              ? "image/png"
              : ext === "gif"
                ? "image/gif"
                : ext === "webp"
                  ? "image/webp"
                  : ext === "bmp"
                    ? "image/bmp"
                    : "image/jpeg";
          uri = `data:${mime};base64,${b64}`;
          c.images.set(name, uri);
        } catch (err) {
          console.warn("[study-doc] 图片侧文件取不到：", name, err);
          img.dataset.kmpImgFailed = "1";
          continue;
        }
      }
      if (c.disposed) return;
      img.src = uri;
      img.dataset.kmpImgDone = "1";
    }
  }

  /** 在这一页上写清"为什么它是空的"（文案仍走 `data-hold`，不写文本节点）。 */
  private markFailed(page: number, why: string): void {
    const el = this.ctx.pageEls[page - 1];
    if (!el) return;
    el.dataset.productFailed = "1";
    let hold = el.querySelector<HTMLElement>(`.${PAGE_HOLD_CLASS}`);
    if (!hold) {
      hold = document.createElement("div");
      hold.className = PAGE_HOLD_CLASS;
      el.appendChild(hold);
    }
    hold.dataset.hold = why;
  }

  /**
   * 打开阅读页后主动把首屏那几页读出来（给 `firstPaint` 用）。
   *
   * @returns `true` = 首屏那页真读进来了；`false` = 读不出来（清单说做完了、
   *   成品页却没了 / 塌了）。**调用方必须处理 `false`**：把骨架拆掉、改成重排一次，
   *   否则用户看到的是一本"页数全对、内容全空"的书，而进度条还在说「正在打开成品」。
   */
  async firstPaint(): Promise<boolean> {
    // ⚠ `start()` 里已经发起了第 1 页的读取，这里必须**等那次**，而不是再喊一遍：
    // `paint` 有 `busy` 闸，重复调用会立刻返回，`done[0]` 还是 false ⇒ 假失败。
    if (this.firstJob) await this.firstJob;
    else await this.paint(1);
    return this.ctx.done[0] === true;
  }

  dispose(): void {
    this.ctx.disposed = true;
    this.ctx.io?.disconnect();
    this.ctx.io = null;
    // 图只活在"这一次打开"里 —— 离开就放掉，不占常驻内存（master 明确要求不加缓存）。
    this.ctx.images.clear();
  }
}

/** 丢掉某本书的懒读状态（离开阅读页时调）。 */
export function disposeProductLazy(docPath: string): void {
  const l = lazies.get(docPath);
  if (!l) return;
  l.dispose();
  lazies.delete(docPath);
}

/**
 * 等到"首屏那一页真的填上了字"。
 *
 * 为什么阅读页要等它：`loadProduct` 现在只**摆空纸**，正文是随后异步读进来的。
 * 如果打开流程不等第一页，`renderProductPages` 返回时页盒是空的 —— 那时立刻跑的
 * 老批注迁移、`setPagedTotal`、挂墨迹层都还是对的（它们只认页盒，不认内容），
 * 但**用户视角的"打开了"会变成"打开了一张白纸"**。所以这里等第一页上屏再算打开完成。
 *
 * 读失败不抛，而是返回 `false`（`paint` 内部已把原因写在这一页上）。
 *
 * @returns `true` = 首屏那一页真有字；`false` = 这份成品读不出来 ——
 *   **调用方必须改成重排一次**，否则用户看到的是"页数全对、内容全空"的书，
 *   而进度条还在说「正在打开成品」（那是假话，比慢更糟）。
 */
export async function productFirstPaint(docPath: string): Promise<boolean> {
  const l = lazies.get(docPath);
  if (!l) return false;
  try {
    return await l.firstPaint();
  } catch (err) {
    console.warn("[study-doc] 成品首屏没读出来（这一页会显示原因）：", err);
    return false;
  }
}

/**
 * 秒开：清单有效就按页摆出来。
 *
 * ⚠ 这条路上**不渲染正文**，所以正文容器的样式身份只能由格式推出来
 *   （`md` → `study-doc__flow study-doc__md`）。它与 `flow.ts` 里那一份必须一致，
 *   靠 `bodyClassFor` 的注释里那条纪律保证：新增格式时两处一起改。
 *
 * ── 2026-11-19（master「PPT 每次打开都要渲染」）：改成**先摆骨架、滚到才读** ──
 * 原来这里是"把 N 页逐页读回来、全读完才 append"，于是用户要盯着进度条等 3~7 秒
 * 才看到第一页。可是真机上那份 12 页 PPT 的成品共 105 MB（图片 base64 占 102 MB），
 * 一次全搬本来就没有必要：**这一页的标记只有 18 KB**。
 *
 * 现在的顺序：
 *   ① 按清单里的页宽页高**立刻**把 N 张空纸摆出来（滚动条高度、手写层挂载点
 *      都靠它们，`lazy.ts` 的文件头注释里记着同一条纪律）；
 *   ② 头几页（视口内 + 一屏半余量）马上读、马上填；
 *   ③ 其余页用 `IntersectionObserver` 盯着，滚近了才读；
 *   ④ 每页填完再把该页的图一张张补上（`data-kmp-img` → `src`），
 *      同一张图在**这一次打开里**只取一次。
 *
 * @returns `null` = 没有可用成品（调用方去走"排一次"）
 */
export async function loadProduct(
  host: HTMLElement,
  docPath: string,
  format: ProductFormat,
  onPage?: (pageNo: number, total: number, pageEl: HTMLElement) => void,
  onProgress?: (painted: number, total: number) => void,
): Promise<{ manifest: ProductManifest; pages: number } | null> {
  let m = manifests.get(docPath);
  if (m === undefined) {
    m = await studyProductsManifest(docPath).catch(() => null);
    manifests.set(docPath, m);
  }
  if (!m || !m.complete || m.pages <= 0) return null;

  const geometry = geometryOf(m.pageWidth);
  const bodyClass = bodyClassForFormat(format);
  if (format === "docx") ensureDocxCss(host, m.styleCss);

  // ── 图片：清单只记了"一页"，页内容现场渲（见 `paintImagePage` 的说明）──
  if (format === "image") {
    const { el } = newEmptyPage(geometry, 1, bodyClass);
    host.appendChild(el);
    try {
      await paintImagePage(docPath, el, geometry);
    } catch (err) {
      console.warn("[study-doc] 图片成品页渲不出来，改走重排：", err);
      host.removeChild(el);
      manifests.set(docPath, null);
      return null;
    }
    onPage?.(1, 1, el);
    return { manifest: m, pages: 1 };
  }

  // ① 骨架先全摆出来。
  const pageEls: HTMLElement[] = [];
  for (let p = 1; p <= m.pages; p += 1) {
    const { el, body } = newEmptyPage(geometry, p, bodyClass);
    // 记下页码：懒读时要知道"这一格是第几页"（`dataset.page` 已经有一个，
    // 但那一个是给读屏/调试看的；这里另存一份是因为 `paintSavedPage` 会重建
    // 页盒——见下面 `fill` 里为什么用 `dataset.productPage` 而不是元素引用）。
    el.dataset.productPage = String(p);
    body.dataset.productPending = "1";
    pageEls.push(el);
    host.appendChild(el);
    onPage?.(p, m.pages, el);
  }

  // ②③④ 懒读 + 补图。
  const lazy = new ProductLazy(host, docPath, m.pages, geometry, bodyClass, pageEls);
  lazy.setProgressSink(onProgress);
  lazies.set(docPath, lazy);
  lazy.start();
  return { manifest: m, pages: m.pages };
}

/**
 * 排一次并把每页落盘。
 *
 * @param availWidth 只在"还没有成品"时用来定页宽
 */
export async function buildProduct(
  host: HTMLElement,
  docPath: string,
  format: ProductFormat,
  availWidth: number,
  onPage?: (pageNo: number, total: number, pageEl: HTMLElement) => void,
): Promise<{ manifest: ProductManifest; pages: number }> {
  // 旧的成品先清掉：页宽变了之后旧页与新页混在一起是最难查的一类错。
  await studyProductsClear(docPath).catch(() => undefined);
  manifests.set(docPath, null);

  const geometry = geometryOf(availWidth);

  // ── 图片：一页纸 + 现场渲图。清单里 pages=1，页文件一个都不写。 ─────────
  if (format === "image") {
    const { el } = newEmptyPage(geometry, 1, IMAGE_BODY_CLASS);
    host.appendChild(el);
    await paintImagePage(docPath, el, geometry);
    onPage?.(1, 1, el);
    const stored = await studyProductsManifestPut(docPath, {
      schema: 0,
      engine: "",
      pageWidth: geometry.pageWidth,
      pageHeight: geometry.pageHeight,
      pages: 1,
      complete: true,
      format,
      bytes: 0,
      sourceSig: "",
      builtAt: 0,
      styleCss: "",
    });
    manifests.set(docPath, stored);
    return { manifest: stored, pages: 1 };
  }

  const { pageEls, styleCss } = await buildPaged(host, docPath, format, geometry);

  // 边排边存：一遍写盘，不必再遍历一次 DOM。
  for (let i = 0; i < pageEls.length; i += 1) {
    const html = bodyHtmlOf(pageEls[i]);
    try {
      await studyProductsPutPage(docPath, i + 1, html);
    } catch (err) {
      // 单页写失败不许打断阅读：这本书记忆里已经排好，用户照样能看，
      // 只是下次打开还得排一遍。如实记日志，不假装成功。
      console.warn("[study-doc] 成品页写失败（下次会重排）：", i + 1, err);
    }
    onPage?.(i + 1, pageEls.length, pageEls[i]);
  }

  const manifest: ProductManifest = {
    schema: 0, // 后端回填，传什么都会被覆盖
    engine: "",
    pageWidth: geometry.pageWidth,
    pageHeight: geometry.pageHeight,
    pages: pageEls.length,
    complete: true,
    format,
    bytes: 0,
    sourceSig: "",
    builtAt: 0,
    styleCss,
  };
  const stored = await studyProductsManifestPut(docPath, manifest);
  manifests.set(docPath, stored);
  return { manifest: stored, pages: pageEls.length };
}

/** 一次排版的中间结果：页盒 + 正文容器的样式身份。 */
interface BuiltPages {
  pageEls: HTMLElement[];
  bodyClass: string;
  /** docx 的 CSS（其它格式是空串：它们的排版规则在 `styles.css` 里）。 */
  styleCss: string;
}

/** 按格式把"一棵 DOM"切成页。 */
async function buildPaged(
  host: HTMLElement,
  docPath: string,
  format: ProductFormat,
  geometry: PagedGeometry,
): Promise<BuiltPages> {
  if (format === "docx") return buildDocxPages(host, docPath, geometry);
  if (format === "md" || format === "txt") {
    return buildFlowPages(host, docPath, format, geometry);
  }
  return buildGenericPages(host, docPath, format, geometry);
}

/** md / txt：连续正文 ⇒ 按行切进固定页盒。 */
async function buildFlowPages(
  host: HTMLElement,
  docPath: string,
  format: "md" | "txt",
  geometry: PagedGeometry,
): Promise<BuiltPages> {
  const bytes = await studyDocBytes(docPath);
  const flowHost = document.createElement("div");
  renderFlow(flowHost, decodeFlowText(bytes), format, docPath);
  const flow = flowHost.firstElementChild as HTMLElement | null;
  if (!flow) {
    throw new Error(t('products.buildFlowPages.01'));
  }
  const bodyClass = bodyClassFor(flow);
  const { pageEls } = paginateInto(host, flow, geometry, bodyClass);
  return { pageEls, bodyClass, styleCss: "" };
}

/**
 * docx：先用 docx-preview 渲出一棵 DOM，再把 `article` 里的块**逐块搬进**
 * 同一套分页器（阶段 1B）。
 *
 * ── 为什么不直接"每个 `section.docx` 当一张纸"────────────────────────────
 * 实测 docx-preview 只按**显式分页符**切 section，不按内容高度切：一份没有
 * 分页符的长文档会被渲成**一个几万像素高的 section**。把它当一张纸，要么
 * 页高跟着内容走（那就不是"固定宽高的纸"，拉窗口照样重排、笔迹照样漂），
 * 要么定高裁剪（后半截内容直接看不见）。两条都不能接受。
 *
 * 所以这里只借它"把 OOXML 翻成 DOM"的能力，**分页仍然用我们自己的算法**：
 * 段落能按行切、表格与图片整块挪页 —— 与 md/txt 完全同一套纪律。
 *
 * ⚠ 代价（如实记）：显式分页符会失去"强制换页"的语义（内容会被连续填满）。
 *   若将来遇到大量依赖分页符的文档，需要给分页器加"强制断页"标记。
 */
async function buildDocxPages(
  host: HTMLElement,
  docPath: string,
  geometry: PagedGeometry,
): Promise<BuiltPages> {
  const bytes = await studyDocBytes(docPath);
  const scratch = document.createElement("div");
  const out = await renderDocxSections(scratch, bytes, geometry.pageWidth);
  if (out.sections.length === 0) {
    throw new Error(t('products.buildDocxPages.01'));
  }
  ensureDocxCss(host, out.styleCss);

  // 把所有节的 `article` 内容按顺序汇成一棵连续正文，再交给分页器。
  // 只搬 `article` 的**子节点**：`section` 自己是"一张纸的外壳"，
  // 而我们马上要按自己的页高重新建纸。
  const flowHost = document.createElement("div");
  const flow = document.createElement("div");
  flow.className = "docx";
  flowHost.appendChild(flow);
  for (const sec of out.sections) {
    const article = sec.querySelector("article") ?? sec;
    for (const child of Array.from(article.childNodes)) {
      flow.appendChild(child);
    }
  }
  if (flow.childNodes.length === 0) {
    throw new Error(t('products.buildDocxPages.02'));
  }

  const { pageEls } = paginateInto(host, flow, geometry, DOCX_BODY_CLASS);
  return { pageEls, bodyClass: DOCX_BODY_CLASS, styleCss: out.styleCss };
}

/**
 * 通用装箱：code / data / sheet / slides / word。
 *
 * ── 为什么这些可以共用一条路（而不是各写一份）────────────────────────────
 * 它们的渲染器**都是往容器里 append 若干块**（`<pre>`、`<section><table>`、
 * 幻灯片宿主 `<div>`、说明 `<p>`），产出的一律是可以搬来搬去的普通 DOM。
 * 所以只需要"在固定宽度下渲一次 → 把顶层节点搬进分页器"。
 *
 * ⚠ 关键一条：先把 `scratch` 的宽度**写死成将来那张纸的宽度**再渲。
 *   在自然宽度下渲出来的东西（尤其是表格的列宽、代码的折行）与纸里
 *   那个宽度下的排版不是一回事 —— 这正是"渲染器和页面对不上"的老病根。
 */
async function buildGenericPages(
  host: HTMLElement,
  docPath: string,
  format: ProductFormat,
  geometry: PagedGeometry,
): Promise<BuiltPages> {
  const bytes = await studyDocBytes(docPath);
  // ── 排版宽度必须是"纸里真正的可用宽"，不是纸宽（阶段 2 · 2026-11-16）────
  // 一开始这里写的是 `scratch.style.width = pageWidth`（整张纸的宽）。于是
  // 幻灯片按 873 宽排出来、而纸里的正文区只有 725 宽（两边各 74 页边距）
  // ⇒ 多出来的 148 像素被页盒 `overflow:hidden` 裁掉，右半边内容看不见。
  // 实测证据：纸 873、正文区 725，pptx 的包裹层 `width:960px`、溢出 236px。
  //
  // 为什么不能只在 `slides.ts` 里改：它读的是 `container.clientWidth`，
  // 而脱离文档的临时容器 `clientWidth` 恒为 0（退回它自己的 960 兜底）。
  // 所以这里做两件事：① 宽度按可用宽算；② 把临时容器挂进文档量一次，
  // 让所有按 `clientWidth` 排版的分支（幻灯片）拿到真值。
  //
  // 挂的是 `document.body` 上的离屏夹层，不是阅读页容器：挂在阅读页里会让
  // 绝对定位元素参与滚动区域计算，给读者凭空多出一条横向滚动条 ——
  // 自检里就有 `hScroll` 判据会因此变红。
  const availWidth = Math.max(200, Math.round(geometry.pageWidth - geometry.padX * 2));
  const holder = document.createElement("div");
  holder.style.cssText =
    "position:fixed;left:-20000px;top:0;visibility:hidden;pointer-events:none;z-index:-1;";
  const scratch = document.createElement("div");
  scratch.className = "study-doc";
  scratch.style.width = `${availWidth}px`;
  holder.appendChild(scratch);
  document.body.appendChild(holder);

  const flow = document.createElement("div");
  flow.className = FLOW_BODY_CLASS;
  try {
    await renderDoc(scratch, bytes, format, docPath, undefined, 1);
    for (const child of Array.from(scratch.childNodes)) flow.appendChild(child);
  } finally {
    // 无论渲染成功与否，临时夹层都必须拆掉：留着会一直占着布局与内存。
    holder.remove();
  }
  if (flow.childNodes.length === 0) {
    throw new Error(t('products.buildGenericPages.01'));
  }

  const { pageEls } = paginateInto(host, flow, geometry, FLOW_BODY_CLASS);
  return { pageEls, bodyClass: FLOW_BODY_CLASS, styleCss: "" };
}
