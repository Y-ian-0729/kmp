/**
 * 学习区 · 网页（`.html`）的原生渲染 —— 2026-11-13 · 甲方案（master 拍板）
 *
 * ── 它替掉的是谁 ────────────────────────────────────────────────────────────
 * 以前 `.html` 与 `.md` 共用一个通道（`flow.ts::renderFlow`），走 `sanitizeHtml`：
 * 用 DOMParser 只取 `<body>`、把 `<style>/<link>/<script>` 全部删掉。
 * 删 `<script>` 是对的（安全底线），但**连 `<style>` 一起删**就等于：
 * 一份从网上存下来的网页，它自带的底色、字体、标题样式全没了，只剩一堆
 * 裸文字堆在 KMP 自己的青绿配色里 —— master 的原话是「和浏览器差别这么大」。
 *
 * ── 现在的做法 ──────────────────────────────────────────────────────────────
 * 给这一页开一个**独立画框**（`<iframe srcdoc>`），让网页带着自己的装修
 * 显示在里面。实测（`tools-tmp/md-layout-demo/csp-iframe-test.html` 等）：
 *   · `srcdoc` 在本应用的 CSP 下**能用**（`contentDocument` 可读）；
 *   · `blob:` 与 `data:` 两种装法都被 CSP 拦死（contentDocument 为 null）；
 *   · 必须配 `sandbox="allow-same-origin"` —— 加了它，网页自带的 `<style>`
 *     照常生效，而内联 `<script>` 与 `onerror` 一律不跑（两条都实测过）。
 *     ⚠ **绝不能**加 `allow-scripts`；那等于把任意网页的脚本放进本应用里跑。
 *
 * ── master 拍板的三条 ────────────────────────────────────────────────────
 * ① 圈选功能照旧（画框外面那张手写画布仍然盖在上面，见 Reader.ts）。
 * ② 画框里**不许自己滚动**：`scrolling="no"` + 高度按内容撑开，用外面那根大滚动条。
 *    内部滚动会让写字/套索的坐标和眼睛看到的位置对不上。
 * ③ 同目录的本地 `.css` 也要生效（master 追加的「补」）——
 *    网页写成 `<link rel=stylesheet href="style.css">` 时，那个相对路径的基准是
 *    **应用自己的页面地址**、不是文档目录，所以必须由后端读出来内联（见 `inlineLocalCss`）。
 *
 * ── 三条做不到（别假装做到了）──────────────────────────────────────────────
 * ① 网页里的脚本永远不跑 ⇒ 靠 JS 才出现的内容（点开才展开的目录、JS 画的图表）
 *    不会出现。这是安全底线，不放开。
 * ② 网页引用的**外网**图片 / 字体仍然不显示（CSP 的 `img-src 'self' data:`）。
 * ③ 同目录图片靠 `study_doc_image_data_url` 转成 `data:` 再塞回去（与 md 同一条口子），
 *    所以"图片在文档旁边"能显示，"图片在 `images/子目录`"也能显示；
 *    但**外链图片**（`https://…`）不显示。
 *
 * ── 2026-11-13 第二修：`vh` / `vw` 会把画框拉爆（master 实测报「被截断拉长」）──
 * 现象：颜色和排版都对了，但页面被截断、被拉得老长。
 *
 * 根因（用 master 那份真 `README.html`（`min-height:74vh`）跑 headless 实测）：
 * `vh` 指的是**画框自己的视口高度**，而画框高度又是我们按"内容有多高"写上去的
 * ⇒ 画框变高 → 74vh 变高 → 内容更高 → 画框再变高 …… 不收敛。四轮实测：
 *     设 400   → 需要 7290（+6890 被截掉）
 *     设 7290  → 需要 12240（+4950）
 *     设 12240 → 需要 15903（+3663）
 *     设 15903 → 需要 18613（+2710）
 * 首屏那块从 445px 一路被吹到 5395px；`scrolling="no"` 又让被截掉的部分滚不到，
 * 于是"截断"与"拉长"两个症状同时出现。
 *
 * 修法（master 拍板「甲」）：把网页里的 `Nvh` / `Nvw` 改写成
 * `calc(N * var(--kmp-visible-h) / 100)`，基准取**当前学习区阅读区真正看得见的那块**
 * （= 阅读页外层那个滚动容器的可视高度/宽度，`measureViewport`）。
 * 用 CSS 变量而不是直接烤成 px 的原因：窗口拉大拉小只要重设变量，网页自己就跟着重排，
 * 不必整份重新渲染。实测把 74vh 换成固定基准后**第 2 轮就收敛**（7437 → 7437）。
 *
 * 必然代价（已如实告知 master 并获接受）：浏览器里的「屏幕」是浏览器窗口，
 * KMP 里没有等价物，只能用阅读区当替身 ⇒ 带 vh 的网页与浏览器里**高度会略有差异**，
 * 做不到一像素不差。
 */
import { studyDocAssetText, studyDocImageDataUrl } from "../ipc";
import { t } from '../../locale';

/** iframe 加载的等待上限（毫秒）。超时也继续走，只是文字可能还没到。 */
const LOAD_TIMEOUT_MS = 5000;

/** 准备阶段（内联样式表 / 图片）的总预算：超了就不再等，先让用户读起来。 */
const PREPARE_TIMEOUT_MS = 8000;

/**
 * 网页里 `Nvh` / `Nvw` 的「1% 屏幕」拿什么当基准（master 拍板「甲」）。
 *
 * `h` = 阅读区**真正看得见的高度**（阅读页外层滚动容器的可视高度）；
 * `w` = 画框自己的宽度（网页就是在这个宽度里排的，用别人的宽度反而不一致）。
 * 两者都不小于 `MIN_*`，否则退到兜底值 —— 自检宿主是 `height:1px` 的离屏盒子，
 * 拿它当基准会把整页压成一条线。
 */
export interface Viewport {
  h: number;
  w: number;
}

const MIN_VIEWPORT_H = 240;
const MIN_VIEWPORT_W = 240;
const FALLBACK_VIEWPORT_H = 800;
const FALLBACK_VIEWPORT_W = 900;

export interface HtmlNativeOutcome {
  /** 判据 1 的 T_dom 来源：画框里正文的文字。 */
  text: string;
  /** 画框本身（给需要二次定位的东西用，例如电子书的目录跳转）。 */
  frame?: HTMLIFrameElement;
}

/**
 * 装配一个"独立画框"并等它把内容画出来。
 *
 * 抽出来的原因：`.html` 与电子书（EPUB）现在共用同一套画框 ——
 * 两者的处境一样：**内容自带版式**，塞进外层文档就会被应用的样式表冲掉。
 * 区别只在"内容从哪来"：`.html` 是文件里的一个字符串，电子书是压缩包里
 * 几十个章节文件拼起来。所以这里只留"装配 + 量高 + 取文字"这三件事，
 * 具体内容交给调用方传进来的 `build` 造。
 *
 * `build` 会拿到当前的 `Viewport`（1% 屏幕的基准），因为它要在生成 HTML 时
 * 就把 `vh`/`vw` 改写掉 —— 顺序反了就会踩"画框被自己撑爆"那个坑。
 */
export async function renderFramedHtml(
  container: HTMLElement,
  build: (vp: Viewport) => Promise<string> | string,
  boxClass: string = "study-doc__flow study-doc__html-native",
  frameTitle: string = t('htmlnative.renderFramedHtml.01')
): Promise<HtmlNativeOutcome> {
  const box = document.createElement("div");
  box.className = boxClass;

  const frame = document.createElement("iframe");
  frame.className = "study-doc__html-frame";
  // ① 样式放行、脚本不放行。实测：加 allow-scripts 内联脚本就会真跑。
  frame.setAttribute("sandbox", "allow-same-origin");
  // ② master 拍板：画框内不许自己滚动（高度由下面 watchHeight 撑开）。
  frame.setAttribute("scrolling", "no");
  frame.setAttribute("title", frameTitle);
  frame.setAttribute("referrerpolicy", "no-referrer");

  // ── 画框宽度**钉死**（阶段 2 · 2026-11-16）────────────────────────────
  // 网页的排版宽度就是它自己的"纸宽"。以前这里是 `width:100%`（跟着窗口走），
  // 后果与 md/txt 那批一模一样：拉宽窗口 → 网页重新折行 → 用户上次看到
  // "在第三行末尾"的那个词跑到别处去了，批注和圈选全部对不上。
  // 现在量一次当下可用宽、写死成像素，之后无论窗口怎么拉都不变
  // （放大时由 `applyFramedZoom` 按这个基准宽度乘倍率，也不重新折行）。
  //
  // 为什么不用 `paginateInto` 把它切成一页一页：网页正文活在 iframe 自己的
  // 文档里，外层拿不到它的行盒，切不动；强行按像素裁切会把一行切成两半。
  // 画框固定宽 + 高度随内容长 = 网页保持原版式且不再漂，这是能兑现的最大值。
  const fixedWidth = Math.round(container.getBoundingClientRect().width) || 720;
  frame.dataset.baseWidth = String(fixedWidth);
  frame.style.width = `${fixedWidth}px`;
  box.style.width = `${fixedWidth}px`;
  box.dataset.fixedWidth = "1";
  box.appendChild(frame);
  container.appendChild(box);

  const prepared = await build(measureViewport(frame));
  const loaded = onceLoad(frame);
  // srcdoc 而不是 document.write：后者会污染外层文档的历史记录，
  // 而且在页面已经加载完之后写会直接把外层页面冲掉。
  frame.srcdoc = prepared;
  await loaded;

  const doc = safeContentDocument(frame);
  if (!doc) {
    // allow-same-origin 下不该发生。真发生了就只能当空正文，
    // 不能抛错 —— 抛错会让整份文档打不开，比"没文字"更糟。
    console.warn("[ui:html] 画框里的文档读不到（跨源），按空正文处理");
    return { text: "", frame };
  }

  watchHeight(frame, doc);
  return { text: visibleText(doc), frame };
}

/**
 * 渲染一份 `.html`。
 *
 * 返回的 `text` 必须是从**画框里**读出来的正文文字：
 * `renderDoc` 的 `text` 是命中率判据（片段命中率 ≥99/100）的 T_dom 来源，
 * 而 iframe 的正文不在外层 DOM 里 —— 从 `contentDocument.body.textContent` 取。
 * 忘了回填 ⇒ 判据当场红，且是"网页这一份永远 0 命中"那种红。
 */
export async function renderHtmlNative(
  container: HTMLElement,
  source: string,
  docPath?: string
): Promise<HtmlNativeOutcome> {
  return renderFramedHtml(
    container,
    (vp) => prepareHtml(source, docPath, vp),
    "study-doc__flow study-doc__html-native",
    t('htmlnative.renderHtmlNative.01')
  );
}

/**
 * 画框里的**可见文字**（判据 1 的 T_dom）。
 *
 * 不能直接 `body.textContent`：`<style>` 写在 body 里是合法且常见的写法（很多
 * "单文件网页"都这么干），它的 CSS 文本会混进 textContent，把 T_dom 撑脏、
 * 命中率跟着掉。复制一份再摘掉这些"看得见但不算正文"的节点最省事。
 */
function visibleText(doc: Document): string {
  const body = doc.body;
  if (!body) return "";
  const clone = body.cloneNode(true) as HTMLElement;
  clone.querySelectorAll("style, script, noscript, template").forEach((el) => el.remove());
  return clone.textContent ?? "";
}

/** 等 iframe 的 `load`，超时也放行（返回而不是抛错）。 */
function onceLoad(frame: HTMLIFrameElement): Promise<void> {
  return new Promise<void>((resolve) => {
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      resolve();
    };
    frame.addEventListener("load", finish, { once: true });
    window.setTimeout(finish, LOAD_TIMEOUT_MS);
  });
}

/** 取画框里的文档；跨源时返回 null（不抛错）。 */
function safeContentDocument(frame: HTMLIFrameElement): Document | null {
  try {
    return frame.contentDocument ?? null;
  } catch {
    return null;
  }
}

/**
 * 量出内容的真实高度并写回画框 —— 这样外面那根大滚动条才有内容可滚。
 *
 * 只在**宽度或可见高度变了**时重量：`iframe` 高度一变自己也会触发 observer，
 * 不加这个判断就是无限循环（高度改 → 观察 → 再改高度）。
 *
 * 2026-11-13 第二修起还多一件事：变量（`--kmp-visible-h/w`）要在窗口变化时重设。
 * 网页里的 `74vh` 已经改写成 `calc(74 * var(--kmp-visible-h) / 100)`，
 * 只要变量跟着窗口走，网页自己就重排，不必整份重新渲染。
 */
function watchHeight(frame: HTMLIFrameElement, doc: Document): void {
  let lastWidth = -1;
  let lastVisibleH = -1;

  const fit = () => {
    const rect = frame.getBoundingClientRect();
    const width = Math.round(rect.width);
    if (width <= 0) return;

    const vp = measureViewport(frame);
    const changed = width !== lastWidth || vp.h !== lastVisibleH;
    // 变量必须在"量高度"之前写好：网页的 min-height/height 全靠它。
    applyViewportVars(doc, vp);
    if (!changed) {
      const height = measureHeight(doc);
      if (height > 0 && Math.abs(rect.height - height) > 1) frame.style.height = `${height}px`;
      return;
    }
    lastWidth = width;
    lastVisibleH = vp.h;

    const height = measureHeight(doc);
    if (height > 0 && Math.abs(rect.height - height) > 1) {
      frame.style.height = `${height}px`;
    }
  };

  // 缩放的施加方（`zoom.ts::applyFramedZoom`）只改画框内部的 `documentElement.zoom`，
  // 画框**自己**的宽高不变 ⇒ 上面那个只认"宽/可见高变化"的判据看不见它，
  // `ResizeObserver` 也不会响（它观察的是外层盒子）。
  // 于是这里登记一个"请重量一次"的口子：改完倍率由调用方敲一下，画框才会长到新高度，
  // 否则放大后的内容会被旧的 `height` 裁掉一截（看着像"放大后只剩半页"）。
  framedRefit.set(frame, () => {
    lastWidth = -1;
    lastVisibleH = -1;
    fit();
  });

  fit();
  // 图片 / 字体是加载完才占位的，量一次往往偏小 ⇒ 再补两次并挂一个延迟。
  requestAnimationFrame(fit);
  requestAnimationFrame(() => requestAnimationFrame(fit));
  window.setTimeout(fit, 400);

  const host = frame.parentElement;
  if (host && typeof ResizeObserver !== "undefined") {
    const ro = new ResizeObserver(() => fit());
    ro.observe(host);
    // 画框被移除后 observer 自己会失效，这里只兜一个明确的解绑时机。
    window.setTimeout(() => ro.disconnect(), 60000);
  }
}

/** 画框 → 「重量一次高度」的口子。键是画框本身，画框拆掉后自然被回收。 */
const framedRefit = new WeakMap<HTMLIFrameElement, () => void>();

/**
 * 改完画框内的倍率后敲一下：让画框重新长到新高度。
 *
 * 返回 `false` 表示这个画框不是本模块造的（或已经拆了）—— 调用方当没事发生即可，
 * 不要报错：缩放失败不该让用户读不了文档。
 */
export function refitFramedHeight(frame: HTMLIFrameElement | null): boolean {
  if (!frame) return false;
  const fn = framedRefit.get(frame);
  if (!fn) return false;
  fn();
  // 图片与延迟布局的字体要过一帧才占位，再补一次
  requestAnimationFrame(fn);
  window.setTimeout(fn, 120);
  return true;
}

/** 内容高度：三种取法取最大，不同浏览器/不同写法落在不同的那个上。 */
function measureHeight(doc: Document): number {
  const de = doc.documentElement;
  const body = doc.body;
  const candidates = [
    de?.scrollHeight ?? 0,
    body?.scrollHeight ?? 0,
    de?.offsetHeight ?? 0,
    body?.offsetHeight ?? 0,
  ];
  return Math.max(0, Math.round(Math.max(...candidates)));
}

/**
 * 量「1% 屏幕」的基准（master 拍板「甲」：拿学习区阅读区真正看得见的那块）。
 *
 * 为什么要往上找滚动容器：阅读页真正的滚动容器是 `#app-content`（`Reader.ts` 里
 * 记着这个坑），`.reader__doc-scroll` 是 `overflow-y: clip`。从画框往上走，
 * 第一个 `clientHeight > 0` 且 overflow-y 为 auto/scroll/overlay 的祖先就是
 * 「用户眼睛实际能看到的那块」。找不到就退回兜底常量。
 */
function measureViewport(frame: HTMLIFrameElement): Viewport {
  const w = frame.getBoundingClientRect().width;
  let visibleH = 0;
  let node: HTMLElement | null = frame.parentElement;
  while (node) {
    const oy = getComputedStyle(node).overflowY;
    if ((oy === "auto" || oy === "scroll" || oy === "overlay") && node.clientHeight > 0) {
      visibleH = node.clientHeight;
      break;
    }
    node = node.parentElement;
  }

  return {
    h: Math.max(MIN_VIEWPORT_H, Math.round(visibleH > 0 ? visibleH : FALLBACK_VIEWPORT_H)),
    w: Math.max(MIN_VIEWPORT_W, Math.round(w > 0 ? w : FALLBACK_VIEWPORT_W)),
  };
}

/**
 * 把网页自带 CSS 里的 `Nvh` / `Nvw` 改写成"跟着变量走"的形式。
 *
 * 为什么不能直接烤成 `592px`：窗口一拉大，网页里所有按屏幕比例定的块都得跟着变，
 * 烤死就变成"窗口变它不变"。改成 `calc(N * var(--kmp-visible-h) / 100)` 之后，
 * 只要重设那个变量，网页自己就重排了，不用把整份文档重新渲染一遍。
 *
 * ⚠ **媒体查询里不能用 var()** —— `@media (min-height: 50vh)` 这种条件里放
 * `calc(... var(--x) ...)` 会让整条媒体查询被当作无效而丢弃（屏幕变宽变窄时该
 * 隐藏/该变成两栏的规则会全部失效）。所以 `@media` 块内的 vh/vw 走另一条路：
 * 直接按当前基准换算成固定的 px。代价是窗口尺寸变了之后那条阈值不跟着动
 * （浏览器里会动），这是"画框里没有真正的浏览器窗口"必然要付的账，已告知 master。
 *
 * 另外三个细节：
 * ① 只认"数字 + 单位"，`--kmp-visible-h` 这种变量名里出现 vh 不算；
 * ② `svh/lvh/dvh`（移动端小/大视口）一起收掉 —— 桌面上它们和 `vh` 同义；
 * ③ 这个函数是幂等的：`calc(74 * var(--kmp-visible-h) / 100)` 再跑一遍不会二次改写。
 */
function rewriteViewportUnits(css: string, vp: Viewport): string {
  // ① 先把 @media 块整体换成"固定 px 版本"（块里不能再出现 var()）。
  const baked = css.replace(/@media[^{]*\{(?:[^{}]*\{[^{}]*\}[^{}]*)*\}/gi, (block) =>
    vhVwToPx(block, vp)
  );
  // ② 剩下的（普通规则、@supports 等）用变量版本，窗口一变就跟着重排。
  return vhVwToVar(baked);
}

/** `Nvh` → `calc(N * var(--kmp-visible-h) / 100)`；`Nvw` 同理。 */
function vhVwToVar(css: string): string {
  return css
    .replace(
      /([\d.]+)\s*(?:svh|lvh|dvh|vh)\b/gi,
      (_, n) => `calc(${n} * var(--kmp-visible-h) / 100)`
    )
    .replace(
      /([\d.]+)\s*(?:svw|lvw|dvw|vw)\b/gi,
      (_, n) => `calc(${n} * var(--kmp-visible-w) / 100)`
    );
}

/** `Nvh` → `固定 px`（只给媒体查询条件用）。 */
function vhVwToPx(css: string, vp: Viewport): string {
  return css
    .replace(/([\d.]+)\s*(?:svh|lvh|dvh|vh)\b/gi, (_, n) =>
      `${Math.round((parseFloat(n) / 100) * vp.h)}px`
    )
    .replace(/([\d.]+)\s*(?:svw|lvw|dvw|vw)\b/gi, (_, n) =>
      `${Math.round((parseFloat(n) / 100) * vp.w)}px`
    );
}

/** 把基准写进画框文档的根元素上（`rewriteViewportUnits` 的产物靠它）。 */
function applyViewportVars(doc: Document, vp: Viewport): void {
  const root = doc.documentElement;
  if (!root) return;
  root.style.setProperty("--kmp-visible-h", `${vp.h}px`);
  root.style.setProperty("--kmp-visible-w", `${vp.w}px`);
}

/**
 * 把一堆片段 + 一堆样式表拼成一份完整文档（供电子书这类"内容自己凑出来"的场景）。
 *
 * 与 `prepareHtml` 的分工：那边是"一个文件解析成文档"，这边是"我们自己造文档"。
 * 相同的是两件必须做的事：
 * ① `vh`/`vw` 改写（`baseCss` 与每一份 `sheets` 都要过 `rewriteViewportUnits`）；
 * ② 基准变量写进根元素 —— 不然改写出来的 `calc(...)` 没有值可用。
 *
 * 顺序：`baseCss` → 书/文档自带样式表 → 正文。
 * 同优先级后来者胜，所以书自己的排版一定压在我们那层底样式之上。
 */
export function composeFramedDocument(
  bodyHtml: string,
  sheets: string[],
  vp: Viewport,
  baseCss = ""
): string {
  const styles: string[] = [];
  if (baseCss.trim() !== "") styles.push(rewriteViewportUnits(baseCss, vp));
  for (const css of sheets) {
    if (css.trim() !== "") styles.push(rewriteViewportUnits(css, vp));
  }
  const vars = `:root{--kmp-visible-h:${vp.h}px;--kmp-visible-w:${vp.w}px}`;
  const styleTags = [vars, ...styles].map((css) => `<style>${css}</style>`).join("\n");
  return [
    "<!DOCTYPE html>",
    '<html lang="zh-CN">',
    "<head>",
    '<meta charset="utf-8">',
    styleTags,
    "</head>",
    `<body>${bodyHtml}</body>`,
    "</html>",
  ].join("\n");
}

/**
 * 把原始 HTML 整理成"可以塞进画框"的样子。
 *
 * 顺序有讲究：先删危险/会跑偏的东西（脚本、`<base>`、乱指编码的 meta），
 * 再补 UTF-8 声明（原文已经被我们解码成字符串了，原来的 `charset=gbk`
 * 现在只会把中文变成乱码），然后改写 `vh/vw`，最后才开始读本文件/图片。
 */
async function prepareHtml(source: string, docPath: string | undefined, vp: Viewport): Promise<string> {
  const doc = new DOMParser().parseFromString(source, "text/html");

  // ① 脚本：沙箱已经不让跑，这里删掉是为了不在 DOM 里留下"看起来能跑"的东西。
  doc.querySelectorAll("script").forEach((el) => el.remove());
  // ② `<base>`：它会把所有相对路径改指到别处，等于绕过"只读文档目录"。
  doc.querySelectorAll("base").forEach((el) => el.remove());
  // ③ 编码声明：原文件的字节已经由后端解码成字符串了。
  //    留着 `charset=gbk` 会让浏览器按 GBK 再解一次我们已经解好的 UTF-8 文字 ⇒ 乱码。
  doc
    .querySelectorAll('meta[charset], meta[http-equiv="content-type"], meta[http-equiv="Content-Type"]')
    .forEach((el) => el.remove());
  const head = doc.head;
  if (head) {
    const meta = doc.createElement("meta");
    meta.setAttribute("charset", "utf-8");
    head.insertBefore(meta, head.firstChild);
  }

  // ④ `vh` / `vw` 改写：**必须先做**，否则后面量出来的高度会把自己越撑越高。
  applyViewportVars(doc, vp);
  rewriteInlineStyleTags(doc, vp);
  rewriteStyleAttributes(doc, vp);

  // ⑤ 本地样式表 → `<style>` 内联（master 追加的「补」）。外链 CSS 里也可能有 vh。
  await inlineLocalCss(doc, docPath, vp);
  // ⑥ 本地图片 → `data:` URL（与 md 同一条取图口子）。
  await inlineLocalImages(doc, docPath);

  return `<!DOCTYPE html>${doc.documentElement.outerHTML}`;
}

/** 网页自己写在 `<style>` 标签里的 `vh` / `vw`。 */
function rewriteInlineStyleTags(doc: Document, vp: Viewport): void {
  doc.querySelectorAll("style").forEach((style) => {
    const css = style.textContent ?? "";
    if (css === "") return;
    const next = rewriteViewportUnits(css, vp);
    if (next !== css) style.textContent = next;
  });
}

/** 网页写在元素 `style="..."` 属性里的 `vh` / `vw`。 */
function rewriteStyleAttributes(doc: Document, vp: Viewport): void {
  doc.querySelectorAll("[style]").forEach((el) => {
    const css = el.getAttribute("style") ?? "";
    if (css === "") return;
    const next = rewriteViewportUnits(css, vp);
    if (next !== css) el.setAttribute("style", next);
  });
}

/** 是否是"文档旁边的本地文件"（外链 / data / 锚点都不算）。 */
function isLocalRef(href: string): boolean {
  const v = href.trim();
  if (v === "") return false;
  const lower = v.toLowerCase();
  return !(
    lower.startsWith("http:") ||
    lower.startsWith("https:") ||
    lower.startsWith("//") ||
    lower.startsWith("data:") ||
    lower.startsWith("#") ||
    lower.startsWith("javascript:")
  );
}

/** 网页引用的本地 `.css`：读出来塞成 `<style>`，读不到的就把这条 `<link>` 摘掉。 */async function inlineLocalCss(doc: Document, docPath: string | undefined, vp: Viewport): Promise<void> {
  const links = Array.from(doc.querySelectorAll("link[rel]"));
  if (links.length === 0) return;
  const deadline = Date.now() + PREPARE_TIMEOUT_MS;

  for (const link of links) {
    const rel = (link.getAttribute("rel") ?? "").toLowerCase().split(/\s+/);
    if (!rel.includes("stylesheet")) continue;
    const href = (link.getAttribute("href") ?? "").trim();

    if (!docPath || !isLocalRef(href)) {
      // 外链样式表在 CSP（style-src 'self' 'unsafe-inline'）下本来就取不到，
      // 留着只会产生一条失败请求；摘掉更干净，也不改变显示结果。
      link.remove();
      continue;
    }
    if (Date.now() > deadline) {
      console.warn("[ui:html] 本地样式表准备超时，这条跳过：", href);
      link.remove();
      continue;
    }
    try {
      const css = await studyDocAssetText(docPath, href);
      const style = doc.createElement("style");
      // 外链样式表里也可能写着 `min-height: 74vh` —— 一起改写，否则同一个坑换个地方踩。
      style.textContent = rewriteViewportUnits(css, vp);
      link.replaceWith(style);
    } catch (err) {
      console.warn("[ui:html] 本地样式表读不到，这条跳过：", href, err);
      link.remove();
    }
  }
}

/** 网页里的本地图片：转 `data:` 再塞回去；读不到就保持原样（裂图，但文字照常）。 */
async function inlineLocalImages(doc: Document, docPath?: string): Promise<void> {
  const images = Array.from(doc.querySelectorAll("img[src]"));
  if (images.length === 0 || !docPath) return;
  const deadline = Date.now() + PREPARE_TIMEOUT_MS;

  for (const img of images) {
    const src = (img.getAttribute("src") ?? "").trim();
    if (!isLocalRef(src)) continue; // 外链图 / data 图：CSP 会拦或本来就对，不动
    if (Date.now() > deadline) {
      console.warn("[ui:html] 本地图片准备超时，这张保持原样：", src);
      continue;
    }
    try {
      const url = await studyDocImageDataUrl(docPath, src);
      img.setAttribute("src", url);
    } catch (err) {
      console.warn("[ui:html] 网页里的图片读不到，保持不显示：", src, err);
    }
  }
}
