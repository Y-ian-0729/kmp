/** 阅读页缩放 —— 档位口径 + 「这个格式该走哪条放大路」的唯一判定处。
 *
 *  ── 为什么需要这一层（2026-11-13）───────────────────────────────────
 *  13 种格式放大，物理上只有三条真路，混用会出三种完全不同的毛病：
 *
 *  ① `pages`（PDF）：页面是 canvas 位图 + 文字层两块拼起来的。
 *     放大必须**重新按新倍率重画**，不能只把整块 DOM 放大 ——
 *     否则位图被拉伸发虚、而文字层的选中框会与画面错位（圈选圈到隔壁的字）。
 *
 *  ② `framed`（网页、电子书）：正文在 `iframe` 里，自带样式。
 *     倍率写进**画框内部**的 `documentElement`，**并且画框自己的宽度也乘倍率**。
 *     只改内部 ⇒ 内部可用宽被压窄（实测 400 → 250）、网页重新折行 = "字变大版式变挤"；
 *     连宽度一起改 ⇒ 内部可用宽仍是 400、每段高 49.6 → 79.3（正好 1.6 倍）= 整块等比。
 *     写在画框外层的祖先上只会把整块画框当图片拉伸（实测段高、行数、字号全不变）。
 *
 *  ③ `flow`（Word / Markdown / 纯文本 / 源码 / 数据 / 表格 / 幻灯片 / 认不出）：
 *     用 CSS `zoom` **并把宽度一起写成 `calc(100% * 倍率)`**。
 *     ⚠ 2026-11-14 批 6-① 之前这里写的是「只加 zoom、零横向溢出」—— 那是错的：
 *       只加 zoom 的效果是容器宽不变、字变大 ⇒ 重排换行（实测首段高 74.4 → 198.3、
 *       行数 3 → 8），看着像调字号，不是 master 要的「类似图片的等比例缩放」。
 *       现在连宽度一起放大：首段高 74.4 → 119.0（1.6 倍）、渲染宽 385 → 616（1.6 倍）、
 *       **行数一行没变**。代价是必然出现横向滚动条（master 已拍板「允许」）。
 *     `transform:scale` 仍然禁止：它不重排也不改布局宽，只会发虚并把内容裁掉。
 *
 *  ④ `raster`（图片）：`zoom` 同样有效，但放大到超过原图像素就会被拉虚。
 *     这里只负责算出「到几倍就不再清晰了」，到顶后由调用方如实提示，不假装还能放大。
 *
 *  ── 一条不许越的线 ─────────────────────────────────────────────────
 *  倍率**只按整数百分点**走（10% 一格），且统一走 `clampZoom()` 收口。
 *  别处自己写 `Math.min(3, x)` 迟早与这里分叉，症状是「界面显示 300%，
 *  实际只放了 2.8 倍」这种只在极端档位才显形的错。
 */
import type { DocFormat } from "../ipc";

/** 最小倍率（50%）。再小正文就看不清了，没有意义。 */
export const ZOOM_MIN = 0.5;
/** 最大倍率（300%）。 */
export const ZOOM_MAX = 3;
/** 一档 = 10%（master 2026-11-13 拍板「细」）。 */
export const ZOOM_STEP = 0.1;
/** 默认倍率 = 100%，即「适合宽度」那个状态。 */
export const ZOOM_DEFAULT = 1;

/** 四类放大路。名字即行为，读代码的人不必再去别处查。 */
export type ZoomRoad = "pages" | "framed" | "flow" | "raster";

/**
 * 这个格式走哪条放大路。
 *
 * ⚠ 新增格式时必须在这里给个归属（`Record` 是穷尽的，漏一个 tsc 就报错）——
 *   这正是要写成 `Record<DocFormat, ...>` 而不是一串 `if` 的原因：
 *   漏掉的格式会悄悄退回「认不出」那条，用户看到的是「这类文件点了缩放没反应」。
 */
const ROAD_OF: Record<DocFormat, ZoomRoad> = {
  pdf: "pages",
  html: "framed",
  epub: "framed",
  // ── 阶段 1A（2026-11-15）：md / txt 改成**固定页**之后，放大路也要跟着改 ──
  // 它们现在是「一页一页定宽高的纸」（见 `render/paged.ts`），与 PDF 的页盒
  // 是同一形状 ⇒ 必须走 `pages`，否则：
  //   · 「适合整页」会回答"这种格式没有固定页"（现在是有的）；
  //   · 窗口一变就走 `applyFlowZoom` 重排正文 —— 那正是 master 要根治的现象。
  // ⚠ 这条与 `Reader.ts` 里成品页那条打开链是**一对**：只改一边，
  //   打开看到的是纸、缩放却按连续流重排，症状是"一拉窗口字就重排了"。
  //
  // 阶段 1B：`docx` 也接进来了（成品页里每页一个定宽高的纸盒）。
  md: "pages",
  txt: "pages",
  docx: "pages",
  // ── 阶段 1C / 阶段 2（2026-11-16）：这批格式也进了成品页 ────────────────
  // 它们同样被切成"定宽高的纸"（见 `products.ts::buildGenericPages`），
  // 所以放大路必须是 `pages`。
  //
  // ⚠ `image` 从 `raster` 挪到 `pages` 是**有代价**的，如实记在这里：
  //   `raster` 那条路会算出"再放大就糊了"的上限并如实提示（`maxZoomForRaster`）。
  //   改成固定纸之后，纸是矢量盒子，放大只是把纸吹大 —— 图会跟着虚，
  //   但我们**不再拦**（因为文本页在同一份文档列表里必须行为一致，
  //   只对图片拦会让"为什么这张能放到 300%、那张到 150% 就不动了"变成新谜题）。
  //   实测 240×120 的样例图放到 300% 只是变大、不报错，可接受。
  code: "pages",
  data: "pages",
  sheet: "pages",
  slides: "pages",
  word: "pages",
  image: "pages",
  unknown: "flow",
};

export function zoomRoadOf(fmt: DocFormat): ZoomRoad {
  return ROAD_OF[fmt] ?? "flow";
}

/**
 * 把任意倍率收进允许范围，并对齐到 10% 的格。
 *
 * 非有限值（`NaN` / `Infinity`）一律退回默认 100% —— 它们只可能来自坏存档或
 * 除零，退回默认比抛错好：用户至少还能读文档。
 */
export function clampZoom(z: number): number {
  if (!Number.isFinite(z) || z <= 0) return ZOOM_DEFAULT;
  if (z < ZOOM_MIN) return ZOOM_MIN;
  if (z > ZOOM_MAX) return ZOOM_MAX;
  // 对齐到格：用「四舍五入到 0.1」而不是累加，避免 0.1 的二进制误差
  // 攒成 0.30000000000000004 这种显示成「30%」却与 30% 不相等的值。
  return Math.round(z * 10) / 10;
}

/** 上一档 / 下一档。`dir = 1` 放大，`dir = -1` 缩小。 */
export function stepZoom(z: number, dir: 1 | -1): number {
  const cur = clampZoom(z);
  return clampZoom(Math.round((cur + dir * ZOOM_STEP) * 10) / 10);
}

/** 给界面用的「120%」。四舍五入取整，永不带小数。 */
export function zoomPercent(z: number): string {
  return `${Math.round(clampZoom(z) * 100)}%`;
}

/** 存档里读回来的倍率 → 可用倍率。`0` / 缺省 / 坏的都算「没记过」，用默认值。 */
export function normalizeStoredZoom(z: number | null | undefined): number {
  if (z === null || z === undefined) return ZOOM_DEFAULT;
  if (!Number.isFinite(z) || z <= 0) return ZOOM_DEFAULT;
  return clampZoom(z);
}

/** 当前显示内核支不支持 CSS `zoom`。不支持就别把按钮放出来假装能用。 */
export function supportsCssZoom(): boolean {
  try {
    return typeof CSS !== "undefined" && typeof CSS.supports === "function"
      ? CSS.supports("zoom", "1.5")
      : false;
  } catch {
    return false;
  }
}

/**
 * `flow` / `raster` 两路的施加方式：`zoom` + 把宽度一起按倍率放大。
 *
 * ── 为什么要连宽度一起改（2026-11-14 批 6-①，master 纠正）─────────────
 * 只写 `zoom` 的效果是「字变大、容器宽度不变」⇒ 每行塞不下就重排换行，
 * 读起来像"字号被调大"，而不是"整页被放大"。master 的原话是要「类似图片的缩放，
 * 全部等比例缩放」，所以必须让**宽度也跟着倍率走**。
 *
 * ── 为什么写成 `calc(100% * z)` 而不是算成固定像素 ───────────────────────
 * 固定像素要在每次容器宽度变化时重算（窗口一拉就得再调一次），漏一次就是
 * "窗口变大后右边永远空一块"。实测 `calc(100% * z)` 会自己跟着容器走：
 * 容器 385 → 300 时渲染宽 616 → 456，倍率关系一点没变（`tools-tmp/zoom-uniform/probe2.html`）。
 *
 * ── 实测数据（同一台机器，容器 385px）──────────────────────────────────
 *   100%          首段高 74.4、渲染宽 385、无横向滚动
 *   只写 zoom 1.6 首段高 198.3、渲染宽 385（**重排，行数 3→8**）← 旧的错误做法
 *   zoom+宽×1.6   首段高 119.0、渲染宽 616（**正好 1.6 倍，行数不变**）← 现在这条
 *   zoom+宽×2     首段高 148.8、渲染宽 770（正好 2 倍）
 *
 * ⚠ 放大后**必然**出现横向滚动条，这不是 bug，是"像图片一样放大"的必然结果
 *   （master 2026-11-14 拍板「允许」）。`transform: scale` 那条路仍然禁止：
 *   它不重排也不改布局宽，只会发虚并把内容裁掉。
 *
 * 传 1 时**清掉**这三个属性而不是写回原值 —— 留着会让元素多一层独立的
 * 缩放上下文，`position:fixed` 的子元素（解释卡浮层）行为会变。
 *
 * ── 为什么还必须一起写 `max-width`（2026-11-14 第二次纠正）──────────────
 * 上一版只写了 `zoom` + `width`，真机上表现成「百分比数字变了、画面一点没变，
 * 也没有横向滚动条」。根因不在缩放，在**别处的 CSS 把这层锁死了**：
 * `.reader__doc { max-width: 100% }`（`styles.css:5014`）与
 * `.page-reader__doc { max-width: 100% }`（`styles.css:4401`）。
 * CSS 里 `max-width` 优先于 `width` ⇒ `width: calc(100% * 1.6)` 被硬钳回容器宽，
 * 于是元素宽度一像素没变（实测：加 max-width 前 scrollWidth 900 == clientWidth 900，
 * 补上 `max-width: calc(100% * z)` 后 scrollWidth 1426 > 900，1368px 的正文真的出现了）。
 * 同时也解释了为什么「只能缩小」：`z < 1` 时 `width` 更小，max-width 钳不到它。
 */
export function applyFlowZoom(el: HTMLElement | null, z: number): void {
  if (!el) return;
  const want = clampZoom(z);
  if (want === 1) {
    el.style.removeProperty("zoom");
    el.style.removeProperty("width");
    el.style.removeProperty("max-width");
    return;
  }
  el.style.setProperty("zoom", String(want));
  el.style.setProperty("width", `calc(100% * ${want})`);
  el.style.setProperty("max-width", `calc(100% * ${want})`);
}

/**
 * `framed` 一路：倍率写进画框内部，**同时把画框自己的宽度按倍率放大**。
 *
 * ── 为什么必须连画框宽度一起改（2026-11-14 批 6-①，master 纠正）──────────
 * 只改内部 `documentElement.zoom` 的效果是把"内部可用宽"压窄
 * （实测 `body.clientWidth` 400 → 250），网页于是重新折行 —— 读起来就是
 * "字变大了、版式挤了"，而不是 master 要的「整块等比放大」。
 * 画框宽度也乘倍率之后，内部可用宽回到 400，每段高 49.6 → 79.3（正好 1.6 倍），
 * **不重排**，整块变宽变大，由外层横向滚动条兜住。
 *
 * ⚠ 画框高度不用在这里算：`html-native.ts::watchHeight` 量的是
 * `documentElement.scrollHeight`，它**已经含倍率**（实测 616 → 985），
 * 再乘一次就会把内容放大成两倍高度、底下留一大片空白。
 *
 * 读不到内部文档（CSP 拦掉 / 还没 load 完）就什么都不做并返回 `false`，
 * 由调用方决定要不要提示 —— 不要在这里抛错，缩放失败不该让整篇文档打不开。
 */
export function applyFramedZoom(frame: HTMLIFrameElement | null, z: number): boolean {
  if (!frame) return false;
  let doc: Document | null = null;
  try {
    doc = frame.contentDocument;
  } catch {
    return false;
  }
  if (!doc || !doc.documentElement) return false;
  const want = clampZoom(z);
  // ── 阶段 2（2026-11-16）：基准宽度从"容器百分比"改成"量出来的像素值" ──
  // 画框的宽度现在是**钉死**的（见 `html-native.ts`，宽度一跟窗口走，
  // 网页就重新折行、圈选位置全漂）。所以放大不能再写 `calc(100% * z)` ——
  // 那会让宽度重新跟着容器走。改成 `基准宽 × 倍率`。
  const base = Number(frame.dataset.baseWidth ?? "") || frame.getBoundingClientRect().width;
  if (want === 1) {
    doc.documentElement.style.removeProperty("zoom");
    if (base > 0) frame.style.width = `${Math.round(base)}px`;
    else frame.style.removeProperty("width");
    const box = frame.parentElement;
    if (box instanceof HTMLElement && base > 0) box.style.width = `${Math.round(base)}px`;
    return true;
  }
  doc.documentElement.style.setProperty("zoom", String(want));
  if (base > 0) frame.style.width = `${Math.round(base * want)}px`;
  else frame.style.setProperty("width", `calc(100% * ${want})`);
  const box = frame.parentElement;
  if (box instanceof HTMLElement && base > 0) box.style.width = `${Math.round(base * want)}px`;
  return true;
}

/**
 * `framed` 一路的**撤销**：把画框宽度还原（切文档 / 关缩放时用）。
 *
 * 单独给一个函数，是因为"倍率回到 1"和"画框还没建好"是两种不同处境：
 * 前者要清属性，后者什么都不该做。混在一个函数里迟早有人传 null 进去。
 */
export function clearFramedZoom(frame: HTMLIFrameElement | null): void {
  if (!frame) return;
  // 阶段 2（2026-11-16）：画框宽度是钉死的基准像素值，不是"没写就自动"。
  // 所以"撤掉缩放"要还原成基准宽，而不是 removeProperty（那会让它退回
  // `width:100%`，网页立刻重新折行 —— 正是这个阶段在修的病）。
  const base = Number(frame.dataset.baseWidth ?? "") || 0;
  if (base > 0) {
    frame.style.width = `${Math.round(base)}px`;
    const box = frame.parentElement;
    if (box instanceof HTMLElement) box.style.width = `${Math.round(base)}px`;
  } else {
    frame.style.removeProperty("width");
  }
  try {
    const doc = frame.contentDocument;
    doc?.documentElement?.style.removeProperty("zoom");
  } catch {
    /* 读不到内部文档就算了：画框已经不在了 */
  }
}

/**
 * 缩放锚点：缩放前记下「屏幕正中间那块内容」的位置，缩放后把它推回原处。
 *
 * ── 为什么要这个东西（2026-11-14 批 7，master 明确要求）───────────────────
 * master 的原话是「放大缩小都要以当前界面的中心为原点，这样的观感更加好」。
 * 而 pdf.js 自己的注释写着：**不指定 origin 时，缩放会固定住可见区域左上角**
 * （`web/pdf_viewer.js`，原文 "If not specified, scaling will fix the top-left
 * corner of the visible PDF area."）。钉左上角的结果就是：点「+」时你正看着的
 * 那段内容往右下跑、视线上移，必须手动找回来 —— 这正是 master 说的"观感不好"。
 *
 * ── 做法为什么是"量两次坐标"而不是"算公式" ──────────────────────────────
 * 四条放大路（PDF 重排页盒 / 网页写画框内部 / 文字写 zoom / 图片）改的都是
 * **不同的东西**，能算出"内容左移了多少像素"的公式每路一个，写四份必然分叉
 * （本项目已经因为这个栽过一次：`fitScale` 与页盒宽各算一遍，差 80%）。
 * 所以这里绕开公式：缩放前量某个元素在屏幕上的位置，缩放后重量一次，
 * **差值直接补进滚动条**。四条路自动都对，因为它们改完 DOM 之后位置一定变了。
 *
 * 为什么取"元素"而不是"某个坐标点"：内容会重排，坐标点没有身份；元素有。
 */
export interface ZoomAnchor {
  el: Element;
  /** 缩放前，该元素左上角相对**滚动容器**视口左上角的偏移（像素）。 */
  top: number;
  left: number;
  /**
   * 画框内部那层（网页 / 电子书专用）。
   *
   * 为什么必须有这一层：这两种格式的正文住在 `iframe` 里，缩放改的是**画框内部**
   * 的 `documentElement.zoom`。量外层 `iframe` 元素是没用的 —— 它的左上角一动
   * 不动（只是高度变高），于是算出来的位移恒为 0，症状是"文字类居中了、网页
   * 电子书照旧从顶上跳"。必须钻进画框去量里面那块文字。
   *
   * `top`/`left` 同样已换算成"相对外层滚动容器"的偏移，这样还原时两条路走同一
   * 套减法，不用写两个分支的公式。
   */
  inner?: { el: Element; top: number; left: number };
}

/** 从一串元素里挑出"正文里的那块"（跳过 html/body 这种整块的）。 */
function pickContent(stack: Element[]): Element | null {
  for (const one of stack) {
    const tag = one.tagName;
    if (tag === "HTML" || tag === "BODY") continue;
    return one;
  }
  return null;
}

/**
 * 记下屏幕正中间是哪个元素、它在哪。
 *
 * 为什么必须用 `elementsFromPoint` 而不是 `elementFromPoint`：正中间常常压着
 * 工具栏、提示条、解释卡浮层，`elementFromPoint` 只会返回最上面那个 —— 它不在
 * 正文里，量它也白量。用 `elementsFromPoint` 拿到整串，取第一个落在正文子树里
 * 的，才是真正"被看着的那块内容"。
 *
 * ⚠ 注意 `Reader.ts` 里另有一处判据**禁止**用它（`view_mode_region_click_uses_
 * geometry_not_element_from_point`）：那是圈选点击命中，画布在查看态
 * `pointer-events:none`，`elementFromPoint` 拿到的是画布底下的文字 ⇒ 必须靠
 * 几何反查。**两处用途不同，不冲突**：这里要的恰恰是"我眼睛看到的是哪块文字"。
 */
export function captureZoomAnchor(
  host: HTMLElement | null,
  scroller: HTMLElement | null,
): ZoomAnchor | null {
  if (!host || !scroller) return null;
  const box = scroller.getBoundingClientRect();
  if (box.width <= 0 || box.height <= 0) return null;
  const cx = box.left + box.width / 2;
  const cy = box.top + box.height / 2;
  let stack: Element[] = [];
  try {
    stack = typeof document.elementsFromPoint === "function"
      ? document.elementsFromPoint(cx, cy)
      : [];
    if (stack.length === 0) {
      const one = document.elementFromPoint(cx, cy);
      if (one) stack = [one];
    }
  } catch {
    return null;
  }
  let el: Element | null = null;
  for (const one of stack) {
    if (host.contains(one)) {
      el = one;
      break;
    }
  }
  if (!el) return null;
  const r = el.getBoundingClientRect();

  // 网页 / 电子书：正中间落在 `iframe` 上 ⇒ 钻进画框里再量一次。
  const frame = el as HTMLIFrameElement;
  if (frame.tagName === "IFRAME") {
    const inner = captureInsideFrame(frame, box, cx, cy);
    if (inner) return { el, top: r.top - box.top, left: r.left - box.left, inner };
  }
  return { el, top: r.top - box.top, left: r.left - box.left };
}

/** 在画框内部找"正中间那块文字"，并把坐标换算到外层滚动容器的坐标系。 */
function captureInsideFrame(
  frame: HTMLIFrameElement,
  box: DOMRect,
  cx: number,
  cy: number,
): ZoomAnchor["inner"] | null {
  let doc: Document | null = null;
  try {
    doc = frame.contentDocument;
  } catch {
    return null;
  }
  if (!doc) return null;
  const frameRect = frame.getBoundingClientRect();
  const ix = cx - frameRect.left;
  const iy = cy - frameRect.top;
  let stack: Element[] = [];
  try {
    stack = typeof doc.elementsFromPoint === "function" ? doc.elementsFromPoint(ix, iy) : [];
  } catch {
    return null;
  }
  const innerEl = pickContent(stack);
  if (!innerEl) return null;
  const ir = innerEl.getBoundingClientRect();
  return {
    el: innerEl,
    top: frameRect.top + ir.top - box.top,
    left: frameRect.left + ir.left - box.left,
  };
}

/**
 * 把锚点推回原处（缩放后调一次）。
 *
 * 只调 `scrollTop` / `scrollLeft`，**不改内容**。差值小于半像素就不动：
 * 浏览器把 `scrollTop` 吸附到设备像素，反复写会攒出"每缩放一次漂一点"。
 *
 * 返回 `false` 表示没法还原（元素已经不在了 / 滚动容器没了），调用方据此
 * 决定要不要提示 —— 不要在这里抛错，缩放本身已经成功了。
 */
export function restoreZoomAnchor(anchor: ZoomAnchor | null, scroller: HTMLElement | null): boolean {
  if (!anchor || !scroller) return false;
  const box = scroller.getBoundingClientRect();
  if (box.width <= 0 || box.height <= 0) return false;

  let curTop: number;
  let curLeft: number;
  if (anchor.inner) {
    // 画框内部：先确认画框还在、里面那块还在，再把两层坐标加起来。
    if (!anchor.el.isConnected || !anchor.inner.el.isConnected) return false;
    const frame = anchor.el as HTMLIFrameElement;
    const fr = frame.getBoundingClientRect();
    if (fr.width <= 0 || fr.height <= 0) return false;
    const ir = anchor.inner.el.getBoundingClientRect();
    curTop = fr.top + ir.top;
    curLeft = fr.left + ir.left;
  } else {
    if (!anchor.el.isConnected) return false;
    const r = anchor.el.getBoundingClientRect();
    curTop = r.top;
    curLeft = r.left;
  }

  const dTop = curTop - box.top - anchor.top;
  const dLeft = curLeft - box.left - anchor.left;
  if (dTop >= 0.5 || dTop <= -0.5) scroller.scrollTop += dTop;
  if (dLeft >= 0.5 || dLeft <= -0.5) scroller.scrollLeft += dLeft;
  return true;
}

/**
 * `raster` 一路：放到几倍就到顶了。
 *
 * 算法：找出容器里**实际显示着位图**的元素（`img` / 页面位图 / `canvas`），
 * 比「它现在显示的宽」与「它原始像素宽」，比值就是「再加倍就发虚」的临界点。
 * 取所有素材里最小的那个比值 —— 一页糊就算糊，不能因为别的页还很清晰就说没问题。
 *
 * 返回 `null` 表示量不出来（还没有图 / 全部解码失败），此时**不设上限**：
 * 与其按一个猜的数字卡住用户，不如让他自己看到模糊。
 */
export function maxZoomForRaster(root: HTMLElement | null, currentZoom: number): number | null {
  if (!root) return null;
  const z = clampZoom(currentZoom);
  const cands: number[] = [];
  const imgs = Array.from(root.querySelectorAll<HTMLImageElement>("img"));
  for (const img of imgs) {
    const nw = img.naturalWidth;
    const box = img.getBoundingClientRect().width;
    if (nw <= 0 || box <= 0) continue;
    // box 是「已含当前倍率」的显示宽 ⇒ 先还原成 1 倍下的宽，再算上限
    const base = box / z;
    if (base <= 0) continue;
    cands.push((nw / base) / (window.devicePixelRatio || 1));
  }
  const canvases = Array.from(root.querySelectorAll<HTMLCanvasElement>("canvas"));
  for (const c of canvases) {
    const box = c.getBoundingClientRect().width;
    if (box <= 0 || c.width <= 0) continue;
    const base = box / z;
    if (base <= 0) continue;
    cands.push(c.width / base);
  }
  if (cands.length === 0) return null;
  const cap = Math.min(...cands);
  return Number.isFinite(cap) && cap > 0 ? clampZoom(cap) : null;
}
