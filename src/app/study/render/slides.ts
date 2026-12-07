// KMP 学习区 · 幻灯片渲染器（2026-11-12 Office 纯前端批）
//
// 用 `pptx-preview`（纯 JS，内部靠 jszip 拆 OOXML + 自己排版）把 .pptx 画成
// **一页页真实的幻灯片**：背景、图片、形状、文字框的位置与字号都按原文件来。
//
// ── 为什么不用 COM / LibreOffice（用户 m06834 的硬约束）────────────────────
// 「你不能调用我电脑的下载的一些转换吧，因为要考虑到用户的啊，万一用户没有装怎么办」
// ⇒ 整条链必须自带能力。pptx-preview 是纯前端实现，打进包里就能用。
//
// ── 为什么是"纵向排列所有页"而不是"一页一翻"──────────────────────────────
// KMP 阅读页是滚动式的（滚到底触发位置记忆），而 `mode: "slide"` 是绝对定位的
// 单页翻页器，会吃掉滚轮事件。用 `mode: "list"` 把所有页按顺序排下来，
// 滚动、位置记忆、批注层**全部零改动**就沿用现有行为。
//
// ── ⚠ CSP 相关的两个事实（已核对 `pptx-preview.es.js` 源码）────────────────
// ① 图片走 `data:` —— 源码里是 `"data:".concat(mime)...concat(base64)`，
//    落在 CSP `img-src 'self' data:` 之内，不需要放开任何东西。
// ② 媒体（音频/视频）走 `URL.createObjectURL`（`blob:`）—— 本项目 CSP **不含**
//    `blob:`，所以嵌入的音视频会放不出来。这是**幻灯片里的多媒体**，
//    正文文字与图片不受影响。要彻底解决得改 CSP，而 CSP 只增不减是既定纪律
//    ⇒ 这里如实记为已知限制，不做假动作。
//
// ── 2026-11-13 第二档（master 拍板）：宽度跟着窗口走 + 显示页数 ─────────────
// 原来的问题是"宽度只在打开那一刻算一次"：窗口变宽后幻灯片仍卡在旧宽度、
// 右边留一大片空白，而且界面上看不出这份文件有多少页。
//
// ⚠ 为什么宽度变了必须**整个销毁重建**而不是改个 style：
//    `pptx-preview` 的缩放比例与每页盒子高度是在 `init()` 那一刻算好、写成
//    内联样式的（`_calcScaleAndRenderPort`：`scale = options.width / pptx.width`，
//    `renderPort.height = pptx.height * scale`），事后改 CSS 只会把内容
//    拉变形而不会重排。它的 API 也只给 `init/history/destroy` 这一条路。
//
// ⚠ 为什么要有"宽度差 40px 才重建"这道闸：
//    重建要重新解一遍整个 zip，一份 100 页的课件要几百毫秒。窗口拖动时
//    宽度是连续变化的，不做阈值就会连着重建十几次，界面一直闪。
//    40px 是"肉眼能看出排版变了"的下限。
//
// ── 失败路径 ─────────────────────────────────────────────────────────────
// `.ppt`（老二进制）pptx-preview 读不了（它只认 OOXML zip）⇒ 在调用方分流，
// 这里只管 .pptx，出错则放说明卡、不抛异常。

import { init } from "pptx-preview";
import { errText, t } from "../../locale";

export interface SlidesRenderOutcome {
  text: string;
  /** 幻灯片页数 */
  pages: number;
}

/** 渲染宽度上限（容器再宽也不无限拉伸，幻灯片本来有固定版面比例）。 */
const MAX_WIDTH = 960;
/** 渲染宽度下限（再窄排版就挤成一坨）。 */
const MIN_WIDTH = 320;
/** 宽度变化超过这个值才重建（见文件头"为什么要有这道闸"）。 */
const WIDTH_STEP = 40;
/** 窗口拖动停下来多久之后才重建。 */
const RESIZE_DEBOUNCE_MS = 220;

/**
 * 把一份 .pptx 渲染进 `container`。
 *
 * @param fileName 仅用于失败文案（"哪份文件打不开"）
 */
export async function renderSlides(
  container: HTMLElement,
  bytes: ArrayBuffer,
  fileName: string,
): Promise<SlidesRenderOutcome> {
  const host = document.createElement("div");
  host.className = "study-doc__slides";
  container.appendChild(host);

  const caption = document.createElement("div");
  caption.className = "study-doc__slides-count";
  container.appendChild(caption);

  // 每次重建都要一份**新的** ArrayBuffer：字节要喂给 jszip 解包，
  // 共享同一个引用会有"第二次打开变成空白"这类难复现的怪事。
  const source = bytes.slice(0);

  const targetWidth = (): number => {
    const avail = container.clientWidth > 0 ? container.clientWidth : MAX_WIDTH;
    return Math.max(MIN_WIDTH, Math.min(Math.round(avail), MAX_WIDTH));
  };

  let previewer: ReturnType<typeof init> | null = null;
  let mountedWidth = 0;
  let disposed = false;
  // 单独记页数：`previewer` 在 try/catch 之后被 TS 收窄成 null，
  // 直接读它的 getter 会报"属性不存在于 never"。
  let totalPages = 0;

  const setCaption = (n: number): void => {
    caption.textContent = n > 0 ? t('slidesr.setCaption.01', { n: n }) : "";
  };

  /** 卸掉旧实例、按给定宽度重画一遍。 */
  const mount = async (width: number): Promise<void> => {
    if (previewer) {
      try {
        previewer.destroy();
      } catch {
        // 销毁失败不该影响重建：旧 DOM 反正马上被清掉。
      }
      previewer = null;
    }
    host.textContent = "";
    const p = init(host, {
      // "list" = 所有页纵向排开（见文件头：为了配合阅读页的滚动与位置记忆）
      mode: "list",
      width,
      // ⚠ 不传 height：传了 pptx-preview 会给包裹层加 `overflow-y:auto` 变成
      //   内部滚动条，阅读页外层滚动就管不到它了（滚轮到边界会"卡住"）。
    });
    await p.preview(source.slice(0));
    if (disposed) return;
    previewer = p;
    mountedWidth = width;
    totalPages = p.slideCount ?? 0;
    setCaption(totalPages);
  };

  try {
    await mount(targetWidth());
  } catch (e) {
    host.remove();
    caption.remove();
    const notice = document.createElement("div");
    notice.className = "study-doc__fallback";
    const ti = document.createElement("div");
    ti.className = "study-doc__fallback-title";
    ti.textContent = t('slidesr.renderSlides.01', { fileName: fileName });
    notice.appendChild(ti);
    const why = document.createElement("p");
    why.className = "study-doc__fallback-why";
    why.textContent = t('slidesr.renderSlides.02', { e: errText(e) });
    notice.appendChild(why);
    const tip = document.createElement("p");
    tip.className = "study-doc__fallback-tip";
    tip.textContent = t('slidesr.renderSlides.03');
    notice.appendChild(tip);
    container.appendChild(notice);
    return { text: container.textContent ?? "", pages: 0 };
  }

  // ── 跟随窗口宽度重画 ────────────────────────────────────────────────
  // 观察的是容器（不是 host）：host 的内容会被整个替换掉，观察它会自己触发自己。
  let timer: number | null = null;
  const ro = new ResizeObserver(() => {
    if (disposed) return;
    // 容器已经被换出文档（切走页面）⇒ 停掉观察，别让它一直占着内存。
    if (!container.isConnected) {
      disposed = true;
      try {
        ro.disconnect();
      } catch {
        // 忽略
      }
      return;
    }
    if (timer !== null) window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      timer = null;
      if (disposed) return;
      const next = targetWidth();
      if (Math.abs(next - mountedWidth) < WIDTH_STEP) return;
      void mount(next).catch((e: unknown) => {
        // 重建失败**不回退成错误卡**：页面上已经有内容了，宁可维持旧宽度，
        // 也不该因为一次 resize 把好好的课件变成一张"打不开"。
        console.warn("[ui:slides] 宽度变化后重画失败，保持原样：", e);
      });
    }, RESIZE_DEBOUNCE_MS);
  });
  try {
    ro.observe(container);
  } catch {
    // 老 webview 没有 ResizeObserver 时静默降级：只是不跟随窗口，不影响阅读。
  }

  return { text: container.textContent ?? "", pages: totalPages };
}
