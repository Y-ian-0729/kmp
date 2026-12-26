// KMP 学习区 · **按需加载的页面骨架**（P2）
//
// ══ 这一层存在的唯一理由（实测数据）══════════════════════════════════════
//
// 打开一份 699 页的扫描书，原来要做两件事：
//   ① 读整个 PDF（71.5 MiB）；
//   ② 从第 1 页**光栅化到第 699 页**。
//
// P2 开工前实测（`runs/measure-open-cost.mjs`，真书、Node、纯解析）：
//
//     读文件（OS 缓存命中）              28.9 ms
//     getDocument()（解析器启动）        93.9 ms
//     getPage × 699                    ~103  ms
//     getTextContent × 699             ~307  ms
//     ─────────────────────────────────────────
//     非光栅化合计                      ≈0.53 s
//
// ⇒ **"打开就等 70 秒"里 99% 是光栅化**，不是读字节、不是解析、不是建文字层。
//   （那本书 699 页里 628 页是 CCITT G4，pdf.js v6 走 JS 兜底解码，单页约 100 ms。）
//
// 所以本模块只做一件事：**把"画哪一页"从"打开时全画"改成"滚到才画"**。
//
// ══ 两条来源的优先级 ════════════════════════════════════════════════════
//   ① **页面位图**（P1 落盘的，`study-pages/<key>/v1/NNNNN.jpg`）
//      —— 打开 pdf.js 都不需要，一页 ≈253 KB 直接显示；
//   ② 没有位图 ⇒ 才回落 `fallback`（pdf.js 单页光栅化）。
// 顺序不能反：位图是"制作时已经付过的那一次渲染"，重算一遍是纯粹的浪费。
//
// ══ 为什么骨架要**先全部建出来**（而不是滚到再建）════════════════════════
// 两件事都要求 DOM 里**页序完整**：
//   · 滚动条高度 = 文档总长。按需建页 ⇒ 高度一直在变 ⇒ 拖动滚动条会跳；
//   · 页元素必须**先存在**，手写层 / 套索层的挂载点才稳定
//     （它们挂到已画出像素的页上，见 `Reader.mountInkLayer`）。
//     ⚠ 历史上还有第三个理由 —— 锚点映射 `anchors/map.ts::alignNorm` 是双指针 +
//       有限前瞻，DOM 缺页就整篇错位。**该模块已随批 1b 删除**，此理由作废；
//       前两条仍然成立，所以「先建全」的结论不变（别顺手改成滚到再建）。
// 骨架很便宜（一个 div + 一个文字层 div），贵的是像素 ⇒ 只懒加载像素。
//
// ══ 页盒必须"先知道"（否则滚动会跳）════════════════════════════════════
// 页盒比例由调用方给（`aspectOf`）。扫描件的比例来自 OCR 缓存里那一页的
// `width/height`（**同一页、同一份渲染**，天然同源）——不必为了量比例去开 pdf.js。
//
// ══ 滚动容器是**探**出来的，不是调用方给的（实测踩过）══════════════════
// 最初把 `root` 交给调用方传，阅读页传了 `.reader__doc-scroll` —— 那个名字里
// 有 "scroll"，但 CSS 给的是 `overflow-y: visible`，真正能滚的是更外层的
// `#app-content`。**root 传错时的症状极其隐蔽**：root 的盒子高度等于整个内容高度
// （实测 506047px）⇒ 每一页都判定为"在视野内" ⇒ 观察器一次放行全部 699 页
// ⇒ "按需加载"退化成"打开时全画完"（实测首屏 **30.6 s**，与没改一样）。
// 它不报错、DOM 也长得对，只有量一下 root 的高度才看得出来。
// ⇒ 与其把这条知识写在文档里指望调用方记住，不如**让本模块自己探**。

/** 页面容器类名。**必须与 `pdf.ts` 的逐页渲染一致**（CSS 与锚点都按它查）。 */
import { errText, t } from "../../locale";
export const PAGE_CLASS = "study-doc__page";
/** 文字层类名。`pdf.ts` 建原生文字层、自检查"逐页文字量"两处共用同一个名字。
 *
 * ⚠ 2026-10-11 订正（审计整改 B4-(b)）：原来这里还点了 `buildOcrTextLayer` ——
 *   那个函数所在的 `render/ocr-layer.ts` 已随重构步骤 2′（`9476468`）整文件删除，
 *   扫描页因此**没有**文字层（`Reader.ts::showNotPrepared` 就是要说明这件事）。 */
export const TEXT_LAYER_CLASS = "study-doc__text-layer";
/** 位图 `<img>`（懒路径的视觉）。 */
export const PAGE_IMG_CLASS = "study-doc__page-img";
/** pdf.js 兜底渲染出来的 `<canvas>`（`pdf.ts::paintCanvasInto` 建的）。
 *
 * ⚠ 这个常量与 `pdf.ts` 里写死的 `"study-doc__canvas"` 是**同一个类名**，
 *   改一处必须改另一处 —— 缩放重排要靠它把上一倍率的画面清掉（`relayout`），
 *   名字对不上就清不掉，症状是"放大后旧图和新的叠在一起"。 */
export const CANVAS_CLASS = "study-doc__canvas";
/** 还没画出来时的占位（**不许留白**：空白页与坏页长得一模一样）。 */
export const PAGE_HOLD_CLASS = "study-doc__page-hold";

export interface LazyPagesOptions {
  /** 总页数（≥1）。 */
  pages: number;
  /** 正文栏可用宽（CSS px）。页盒宽度按它算（与原 `fitScale` 的口径一致）。 */
  availWidth: number;
  /**
   * 该页的**页盒宽度**（CSS px）。不传则一律用 `availWidth`。
   *
   * ── 为什么要有它 ────────────────────────────────────────────────────────
   * 既有路径的宽度是 `ptW × min(1.4, avail/ptW)` = `min(1.4·ptW, avail)`
   * —— **有个 1.4 倍的上限**（原页很窄时不把它放大到糊）。
   * 骨架若一律用 `availWidth`，窄页就会比既有路径宽 ⇒ 两条路径的页盒不一致：
   * 冷启动多一次回流，`reader_no_overflow` 也可能因此报警。
   * 传上它之后，两条路径的页盒**同源**（调用方传的正是同一个 `fitScale` 的结果）。
   */
  widthOf?: (page: number) => number;
  /** 该页的页盒比例（高 ÷ 宽）。未知就返回默认值（调用方保证 > 0）。 */
  aspectOf: (page: number) => number;
  /** 取这一页的位图 `data:` URL；**没有就返回 `null`**（不许抛）。 */
  bitmapOf: (page: number) => Promise<string | null>;
  /** 没有位图时的兜底：把这一页画进 `pageEl`（pdf.js 单页光栅化）。 */
  fallback?: (page: number, pageEl: HTMLElement) => Promise<void>;
  /** 一页**画完了**（调用方据此挂热区层 / 统计进度）。 */
  onPainted?: (page: number, pageEl: HTMLElement) => void;
  /** 开始处理某一页（UI 显示"正在渲染第 N 页"）。 */
  onLoading?: (page: number) => void;
  /** 一页处理失败（画了占位）。**必须可见**，不许静默。 */
  onFailed?: (page: number, err: unknown) => void;
  /**
   * 提前加载的"屏数"。1.5 表示可视区上下各多 1.5 屏。
   *
   * 为什么给余量：滚动是连续的，等一页**进入可视区**才开始加载 ⇒ 用户滚到哪
   * 哪才转圈。余量把"看得见的"变成"马上要看得见的"，滚动才不顿。
   * 但余量也不能大：那等于把"按需"退回"批量"（每页 100 ms × 余量页数）。
   */
  marginScreens?: number;
}

/**
 * 一页的页盒尺寸（CSS px）。
 *
 * 抽成纯函数是为了让它**可断言**：页盒算错不会报错，只会让 canvas 与文字层错位、
 * 或让滚动条高度不稳 —— 两种都只有人手滚一遍才发现。
 */
export function pageBox(availWidth: number, aspect: number): { w: number; h: number } {
  const w = Math.max(1, Math.floor(availWidth));
  return { w, h: Math.max(1, Math.round(w * aspect)) };
}

/**
 * 页盒在文档里从上往下顺排。找首个底边触到 y 的下标，越过末页返回长度。
 * 每次读取当前几何，适用于缩放、混合纸张尺寸和懒加载改写过的页高。
 */
export function firstPageAt(pages: ArrayLike<HTMLElement>, y: number): number {
  let lo = 0;
  let hi = pages.length;
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2);
    if (pages[mid].getBoundingClientRect().bottom < y) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/**
 * 按需加载的页面骨架。
 *
 * 生命周期：`new LazyPages(host, opts)` → 立刻建出 N 个空页盒 →
 * `start()` 才开始观察（**调用方要先建好文字层再 start**，见 `Reader.ts`）。
 */
export class LazyPages {
  /** 页容器（`.study-doc` 本体）——调用方已经把它挂进 DOM。 */
  readonly el: HTMLElement;
  private readonly o: LazyPagesOptions;
  private readonly pageEls: HTMLElement[] = [];
  private readonly done: boolean[] = [];
  private readonly busy = new Set<number>();
  private io: IntersectionObserver | null = null;
  private started = false;
  /**
   * 本实例**已作废**（`dispose()` 置位）。
   *
   * ⚠ 为什么需要它：只 `disconnect()` 观察器**挡不住在飞的任务** ——
   *   `paint()` 里的 `await bitmapOf / paintImage / fallback` 期间用户可能就切走了路由，
   *   回来后 `onPainted` 照样触发 ⇒ 调用方会在**已拆的页面**上重建资源。
   *   判据：`study_lazy_dispose_tests`。
   */
  private disposed = false;
  /** 第一页画完（成功或失败都兑现）。 */
  private firstDone: () => void = () => {};
  /**
   * **首屏可见**的承诺 —— `Reader.ready` 等它。
   *
   * ── 为什么"打开完成"必须等于"首屏可见" ──────────────────────────────────
   * 骨架建好只说明"页盒摆好了"，用户看到的是空白占位。若 `ready` 在骨架就绪时
   * 就兑现，调用方（以及**自检**）会在"还没有任何像素"的时刻去量几何、挂热区 ——
   * 量到的是 0×0，而画面上看着正常。实测就是这么让 G3 的 PDF 判据时红时绿的。
   */
  readonly firstPaint: Promise<void>;
  private paintedCount = 0;
  private failedCount = 0;

  constructor(host: HTMLElement, opts: LazyPagesOptions) {
    this.el = host;
    this.o = opts;
    this.firstPaint = new Promise<void>((resolve) => {
      this.firstDone = resolve;
    });
    const aspect0 = safeAspect(opts.aspectOf(1), 1.414);
    for (let i = 1; i <= opts.pages; i += 1) {
      const aspect = safeAspect(opts.aspectOf(i), aspect0);
      const box = pageBox(opts.widthOf ? opts.widthOf(i) : opts.availWidth, aspect);
      const pageEl = document.createElement("div");
      pageEl.className = PAGE_CLASS;
      pageEl.dataset.page = String(i);
      // 显式页盒：占位态与画完态**同一个盒子** ⇒ 画上去不会引起任何回流位移。
      // （原路径靠 canvas 的固有尺寸把盒子撑开，本条路径没有 canvas 可撑。）
      pageEl.style.width = `${box.w}px`;
      pageEl.style.height = `${box.h}px`;
      // 文字层里包着 span 的定位换算要用它；懒路径恒为 1（没有 viewport 缩放），
      // 只有 pdf.js 兜底那一页会把它改成真实 scale。
      pageEl.style.setProperty("--total-scale-factor", "1");

      const hold = document.createElement("div");
      hold.className = PAGE_HOLD_CLASS;
      // ⚠ 文案走 **CSS `content: attr()`**，不写 `textContent`（见 `styles.css` 那条规则）
      //   —— 往容器里写字符就破坏「容器文本 == 正文文本」，而占位文案恰好落在**页边界**上，
      //   会少包一个单元（锚点时代实测：PDF 锚点 21 → 20，而文字层逐页字数完全正常）。
      //   ⚠ 锚点链已随批 1b 删除，但「页元素不得产生文本节点」这条纪律**仍然有效**
      //     （手写 / 套索层同理，见 G3 的 `annot_layer_has_no_text_node`）。
      hold.dataset.hold = t('lazy.top.01', { i: i });
      hold.setAttribute("aria-hidden", "true");
      pageEl.appendChild(hold);

      const layer = document.createElement("div");
      layer.className = TEXT_LAYER_CLASS;
      pageEl.appendChild(layer);

      host.appendChild(pageEl);
      this.pageEls.push(pageEl);
      this.done.push(false);
    }
  }

  /** 页元素（下标 0 = 第 1 页）。调用方建文字层/挂锚点要用它。 */
  get pages(): HTMLElement[] {
    return this.pageEls;
  }

  /** 已画出的页数（进度用）。 */
  get painted(): number {
    return this.paintedCount;
  }

  /** 画不出来的页数（**必须报出去**，否则"有几页是空的"永远没人知道）。 */
  get failed(): number {
    return this.failedCount;
  }

  /** 观察所有页（幂等）。`forceFirst=false` 时**不**主动画第 1 页（缩放重排用）。 */
  start(forceFirst = true): void {
    if (this.started) return;
    // ⚠ 卸载之后再 `start()`（例如调用方在 `dispose()` 之后才补漏）不该重新挂观察器。
    if (this.disposed) return;
    this.started = true;
    const scroller = findScroller(this.el);
    const margin = Math.round(scroller.clientHeight * (this.o.marginScreens ?? 1.5));
    this.io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (!e.isIntersecting) continue;
          const n = Number((e.target as HTMLElement).dataset.page ?? "0");
          if (n >= 1) void this.paint(n);
        }
      },
      { root: scroller, rootMargin: `${margin}px 0px ${margin}px 0px`, threshold: 0 },
    );
    for (const el of this.pageEls) this.io.observe(el);
    // 第一页**主动**画（不等观察器）：它是用户看到的那一页，也是自检量的那一页。
    // 观察器是异步的，"谁先进视野"取决于布局时机 ⇒ 不该让首屏依赖它。
    // ⚠ 缩放重排时不能这么做：用户可能正读到第 200 页，主动画第 1 页纯属白烧一次渲染。
    if (forceFirst) void this.paint(1);
  }

  /**
   * 画一页（幂等：同一页只画一次）。
   *
   * ⚠ **失败也要**`done`**，并留一个写着原因的占位**：不留的话这一页会永远空白，
   *   而"空白页"与"原件就是空白页"完全一样 —— 本项目最忌讳的静默失效。
   */
  async paint(page: number): Promise<void> {
    if (this.disposed) return;
    const i = page - 1;
    const pageEl = this.pageEls[i];
    if (!pageEl || this.done[i] || this.busy.has(page)) return;
    this.busy.add(page);
    this.o.onLoading?.(page);
    try {
      const url = await this.o.bitmapOf(page);
      // ⚠ 静默失效防护（C-桌面端-01 · 2026-10-02）：下面三个 `this.disposed` 检查
      //   **不是**多余的防御，是本模块原来**缺**的那一环。
      //   `dispose()` 原本只 `disconnect()` 观察器，**没有"我已卸载"这个状态**，
      //   而卸载恰恰发生在下面这些 `await` 期间（用户读着读着就切走路由）——
      //   于是 `onPainted` 会在 `Reader.unmount()` 跑完之后照常触发，
      //   `mountInkForPage` 往**已清空**的 `inkLayers` 里塞进一个新层，
      //   而 `unmount()` 已经跑完了 ⇒ **那一层的 ResizeObserver 与指针监听永远不会被 dispose**。
      //   判据：`study_lazy_dispose_tests`。
      if (this.disposed) return;
      if (url) {
        // ⚠ **必须 await**：`paint()` 一返回，`onPainted` 就会去量这一页的几何并挂热区。
        //   不等解码（`naturalWidth === 0`）时量到的是 0×0 —— 热区全落在原点，
        //   而画面上看着完全正常（这正是"看得见、断言看不见"那一类缺陷）。
        const painted = await this.paintImage(pageEl, url);
        if (this.disposed) return;
        // ── 显示缓存不够大了就换一条路（2026-11-14 第四轮）───────────────
        // 位图是**长边 1600 的显示缓存**，放大到超过它的源像素就只能"糊着放大"。
        // 而 pdf.js 能按倍率重新光栅化：扫描件里嵌的那张原图分辨率通常远高于缓存
        // ⇒ 真的能放出更多细节，不是把糊图拉大。
        // 只在**明显超过**源像素时才走这一步：每次都要读整本字节 + 解析（实测 ≈0.13 s
        // 起，71 MB 那个文件另算），随便动一下就付这笔是不值当的。
        // 失败了就留着放大的位图 —— 宁可略糊，也不能因为重光栅化失败而变成空白页。
        const dpr = window.devicePixelRatio || 1;
        const cap = painted.naturalW / dpr;
        if (this.o.fallback && painted.w > cap * 1.02) {
          const img = pageEl.querySelector(`.${PAGE_IMG_CLASS}`);
          try {
            await this.o.fallback(page, pageEl);
            if (this.disposed) return;
            img?.remove();
            this.clearHold(pageEl);
          } catch (e) {
            // 不静默：这一页会比要求的略糊，原因写进 onFailed 会误报"没显示"，
            // 所以只说一句，画面保持可用。
            console.warn(
              `[ui:reader] 第 ${page} 页放大重渲染失败，改用放大后的位图：${errText(e)}`,
            );
          }
        }
      } else if (this.o.fallback) {
        await this.o.fallback(page, pageEl);
        if (this.disposed) return;
        this.clearHold(pageEl);
      } else {
        this.clearHold(pageEl);
        this.setHoldText(pageEl, t('lazy.paint.01', { page: page }));
      }
      this.done[i] = true;
      this.paintedCount += 1;
      this.o.onPainted?.(page, pageEl);
    } catch (e) {
      // 卸载后不再往已拆的 DOM 上写占位、也不再回调 —— 失败也走同一条纪律。
      if (this.disposed) return;
      this.done[i] = true;
      this.failedCount += 1;
      // 占位文案里带原因：用户看到的是"这一页为什么没出来"，而不是一片白
      this.setHoldText(pageEl, t('lazy.paint.02', { page: page, e: errText(e) }));
      this.o.onFailed?.(page, e);
    } finally {
      this.busy.delete(page);
      const el = this.pageEls[i];
      if (el) this.io?.unobserve(el);
      // 第一次画完（无论成败）就兑现 `firstPaint` —— 失败也会在页面上留下原因，
      // 不该让调用方无限等一个"永远不会有像素"的承诺。
      this.firstDone();
    }
  }

  /**
   * 阅读页缩放：按**新倍率**重排页盒，然后把可见页重画一遍。
   *
   * ── 为什么不能只给容器加 CSS `zoom`（2026-11-13）────────────────────────
   * PDF 的页面像素是 canvas 位图。给容器加 `zoom` 等于把那张位图当图片拉伸
   * ⇒ 放大就发虚，而 PDF 本身是矢量的，**本可以重画出清晰的字**。
   * 所以这里改成"改页盒尺寸 + 重新光栅化"，代价是要重画一遍可见页。
   *
   * ── 为什么保留页元素而不是整块重建 ─────────────────────────────────────
   * 手写层 / 套索层是挂在页元素上的（`Reader.mountInkForPage`）。整块重建会让
   * 用户正在写的那一笔、刚圈出来的框全部丢掉；而只改尺寸的话，手写层的
   * `ResizeObserver` 会自动按新尺寸重绘（笔宽是**相对页宽的比例**，跟着变粗是对的）。
   *
   * `widthOf` 变了才传：不传表示"宽度一律用 `availWidth`"（扫描件就是这种）。
   */
  relayout(availWidth: number, widthOf?: (page: number) => number): void {
    if (this.disposed) return;
    this.o.availWidth = availWidth;
    this.o.widthOf = widthOf;

    const aspect0 = safeAspect(this.o.aspectOf(1), 1.414);
    for (let i = 1; i <= this.pageEls.length; i += 1) {
      const pageEl = this.pageEls[i - 1];
      if (!pageEl) continue;
      const aspect = safeAspect(this.o.aspectOf(i), aspect0);
      const box = pageBox(widthOf ? widthOf(i) : availWidth, aspect);
      pageEl.style.width = `${box.w}px`;
      pageEl.style.height = `${box.h}px`;
      // 旧倍率画出来的像素必须清掉：留着的话新页盒里会嵌着上一倍率的图
      // （尺寸对不上 ⇒ 看着像"只有一半"或"糊成一片"）。
      for (const old of Array.from(
        pageEl.querySelectorAll<HTMLElement>(`.${PAGE_IMG_CLASS}, .${CANVAS_CLASS}`),
      )) {
        old.remove();
      }
      // 文字层也要重来：它的 span 是**按旧 viewport 的 scale** 绝对定位的，
      // 不重建立刻就与画面错位（症状是"看着没问题、圈选圈到隔壁的字"）。
      const layer = pageEl.querySelector<HTMLElement>(`.${TEXT_LAYER_CLASS}`);
      if (layer) layer.textContent = '';
      delete pageEl.dataset.textLayer;
      this.done[i - 1] = false;
    }
    this.busy.clear();
    this.paintedCount = 0;
    this.failedCount = 0;

    // 观察器重挂：页盒尺寸变了，`IntersectionObserver` 的可见性判定也要按新的来。
    this.io?.disconnect();
    this.io = null;
    const wasStarted = this.started;
    this.started = false;
    // `false` = 不主动画第 1 页：用户可能正读到第 200 页，让观察器去画眼前这几页。
    if (wasStarted) {
      this.start(false);
      // ⚠ 光靠"重挂观察器"是不够的（2026-11-14 第四轮）：上面刚把每页的
      //   `img/canvas/文字层` 全删了、`done` 也清了，**页面上此刻是空的**。
      //   观察器对"已经在视野里"的元素到底会不会再回调一次，取决于浏览器
      //   有没有重新计算相交状态 —— 实测在真实窗口里就不一定，而在离屏/虚拟时钟
      //   下**一次都不回调**。真让它空着，症状就是"点放大，整页变白，滚走再滚回来
      //   才恢复"，比不放大更糟。
      //   ⇒ 这里直接按几何把"现在就在视野里"的那几页重画掉，不依赖观察器。
      this.repaintVisible();
    }
  }

  /**
   * 把**当前落在视野里**的页重画一遍（缩放重排后调用）。
   *
   * 用几何而不是观察器：观察器是异步的、且对"已相交元素重新 observe"的回调时机
   * 各浏览器不一致；而"我现在看到的是哪几页"在这一刻用 `getBoundingClientRect`
   * 就能确定。范围上下一屏都算上（`marginScreens`），避免用户一滚就看到空白。
   */
  private repaintVisible(): void {
    if (this.disposed) return;
    const scroller = findScroller(this.el);
    if (!scroller) return;
    const view = scroller.getBoundingClientRect();
    const margin = scroller.clientHeight * (this.o.marginScreens ?? 1.5);
    const top = view.top - margin;
    const bottom = view.bottom + margin;
    for (let i = firstPageAt(this.pageEls, top); i < this.pageEls.length; i += 1) {
      const r = this.pageEls[i].getBoundingClientRect();
      if (r.top > bottom) break;
      if (r.height > 0) void this.paint(i + 1);
    }
  }

  /** 立刻画**全部**页（自检 / "我要一次看完"用）。 */
  async paintAll(): Promise<void> {
    this.start();
    for (let i = 1; i <= this.pageEls.length; i += 1) await this.paint(i);
  }

  /**
   * 拆掉观察器**并宣告本实例已作废**（路由切走时必须调）。
   *
   * ⚠ 静默失效防护（C-桌面端-01 · 2026-10-02）：原来只 `disconnect()` 观察器。
   *   那只防住了**观察器**这一路（注释里写的"否则回调打到已卸载的 DOM 上"），
   *   **漏了在飞任务**这一路：`bitmapOf` / `paintImage` / `fallback` 都是异步的，
   *   用户读着读着切走路由时它们仍在飞，回来后会照常调 `onPainted`。
   *   而 `Reader.mountInkForPage` 会往**已清空**的 `inkLayers` 里塞进一个新层
   *   ⇒ 那一层的 `ResizeObserver` 与指针监听**永远不会被 dispose**，
   *   且它通过闭包持有整个 `Reader` 实例 ⇒ 整页被吊住。
   *   ⇒ `disposed` 必须在 `dispose()` 里置位，并由 `paint()` 在**每个 await 之后**复查。
   */
  dispose(): void {
    this.disposed = true;
    this.io?.disconnect();
    this.io = null;
  }

  /**
   * 把一页位图画上去，返回"本来可以用"和"实际用了"两个宽度。
   *
   * ── 三个细节都是"静默"的坑 ──────────────────────────────────────────────
   *  ① **必须等解码完**（`await`）才返回：`paint()` 返回就意味着"这一页画好了"，
   *     调用方立刻会去量它的几何挂热区。若图还没解码（`naturalWidth === 0`），
   *     量到的是 0×0 的盒子 —— 热区全部落在原点，而画面上看着完全正常。
   *  ② **`naturalWidth === 0` 必须报错**：`<img>` 加载失败**不抛**，只会尺寸为 0
   *     ⇒ 页盒塌成一条线，看起来像"这一页本来就没有内容"。
   *  ③ ⚠ **曾经在这里把宽度钳到源像素宽，那是一个真 bug**（2026-11-14 第四轮改掉）：
   *     旧代码 `w = Math.min(boxW, nw / dpr)` 的本意是"别拿糊图冒充原文"，
   *     但位图是**显示缓存**（`STORE_MAX_SIDE = 1600`，实测那本真书每页 1168×1600），
   *     而当窗口够宽时 `z = 1` 就已经把页盒顶到 1168 —— 于是**任何倍率都被钳回 1168**，
   *     症状正是 master 报的「百分比数字变、画面一动不动」。
   *     ⇒ 现在一律尊重页盒宽（放大就真的放大），清晰度的责任交给调用方：
   *       `paint()` 发现"要画得比源像素还大"时会改用 `fallback`（pdf.js 按倍率重光栅化，
   *       天然扫描件里嵌的是**原分辨率**图，能真的放出更多细节）。
   *     `naturalW` 就是拿来做这个判断的：`w > naturalW / dpr` 说明这张显示缓存不够用了。
   */
  private async paintImage(
    pageEl: HTMLElement,
    url: string,
  ): Promise<{ w: number; naturalW: number }> {
    const img = document.createElement("img");
    img.className = PAGE_IMG_CLASS;
    img.alt = "";
    img.decoding = "async";
    // 图片插在文字层**之前**：与 `pdf.ts` 的 canvas→textLayer 顺序一致，
    // 否则热区层（追加在最后）与文字层的层叠关系会反。
    pageEl.insertBefore(img, pageEl.firstChild);
    await decodeInto(img, url);

    const nw = img.naturalWidth;
    const nh = img.naturalHeight;
    if (nw <= 0 || nh <= 0) {
      throw new Error(t('lazy.paintImage.01'));
    }
    const boxW = Number.parseFloat(pageEl.style.width) || nw;
    const w = Math.max(1, boxW);
    const h = Math.max(1, Math.round((w * nh) / nw));
    img.style.width = `${w}px`;
    img.style.height = `${h}px`;
    pageEl.style.width = `${w}px`;
    pageEl.style.height = `${h}px`;
    this.clearHold(pageEl);
    return { w, naturalW: nw };
  }

  private clearHold(pageEl: HTMLElement): void {
    pageEl.querySelector(`.${PAGE_HOLD_CLASS}`)?.remove();
  }

  private setHoldText(pageEl: HTMLElement, text: string): void {
    const hold = pageEl.querySelector<HTMLElement>(`.${PAGE_HOLD_CLASS}`);
    // 同上：一律走 `data-hold` + CSS `content`，绝不落成文本节点
    if (hold) hold.dataset.hold = text;
  }
}

/**
 * 设 `src` 并**等它解码完**（成功或失败都要有个结果）。
 *
 * 监听先挂、`src` 后设：反过来的话，data URL 在极端情况下可能先完成再挂监听，
 * 那一页就会永远停在"正在加载"（而没有任何报错）。
 */
function decodeInto(img: HTMLImageElement, url: string): Promise<void> {
  const done = new Promise<void>((resolve, reject) => {
    img.addEventListener("load", () => resolve(), { once: true });
    // 坏字节走这里。**不 reject 就会被当成"画好了"** ⇒ 页盒为 0 且无人知晓。
    img.addEventListener("error", () => reject(new Error(t('lazy.done.01'))), { once: true });
  });
  img.src = url;
  return done;
}

/**
 * 找**真正的滚动容器**（`IntersectionObserver` 的 `root`）。
 *
 * 取"最近的、`overflow-y` 是 auto/scroll 的祖先"。
 * ⚠ 只按 `overflow` 判、不额外加"当前是否真的溢出"：新增页之前容器还没溢出，
 *   但**它仍然是那个容器** —— 加一条随渲染时机变化的动态条件只会更难查。
 */
export function findScroller(from: HTMLElement): HTMLElement {
  let el: HTMLElement | null = from.parentElement;
  while (el) {
    const oy = getComputedStyle(el).overflowY;
    if ((oy === "auto" || oy === "scroll" || oy === "overlay") && el.clientHeight > 0) {
      return el;
    }
    el = el.parentElement;
  }
  // 一个都找不到（例如离屏宿主里没设 overflow）：退回**视口**。
  // ⚠ 绝不能退回 `from` —— 它的高度等于内容高度，会让全部页一次性"可见"。
  return document.documentElement;
}

/** 比例守卫：非有限、非正、离谱大的都给默认值（页盒塌陷/爆高一屏都很难查）。 */
function safeAspect(a: number, fallback: number): number {
  if (!Number.isFinite(a) || a <= 0) return fallback;
  return Math.min(20, Math.max(0.05, a));
}
