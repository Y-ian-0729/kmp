// KMP 学习区 · 批注**浮层基座**（批 9 · 2026-11-15）
//
// ── 这一层为什么必须存在（而不是把元素直接塞进页面）────────────────────
// 自检铁律 `annot_layer_has_no_text_node`（`study::mod.rs` + `selftest/study.ts`）：
//   ① `inkSubtreeTextLen == 0`
//   ② `inkChildNodeCount == 0`
//   ③ `docTextLen == docTextLenAfterRemovingInk`
// 第③条量的是 `.reader__doc` 这棵子树的 `textContent`。文本框里**全是字**，
// 一旦挂进 `.reader__doc`（哪怕是挂在页元素上），第③条当场变红，而**画面毫无异常**
// —— 这正是本项目最忌讳的那种失效（判据替你说话，你却在看截图）。
//
// ⚠ 立项实证（`RegionMenu.ts:6-13` 记着的那次）：懒路径的占位文案「第 1 页」
//   落在页边界上，把 PDF 锚点从 21 打到了 20。文案只有一个字符串，判据掉了一整格。
//   文本框是几百个字 —— 后果只会更严重。
//
// ⇒ 结论：**新元素一律挂 `Reader.el`（`.page.page-reader`），`position: fixed`**，
//   绝不出现在 `.reader__doc` / `.study-doc__page` 的子树里。
//
// ── 挂固定定位之后要自己维护的两件事 ────────────────────────────────────
// `position: fixed` 相对**视口**定位，不跟着 `.reader__doc` 滚。所以：
//   ① 用户滚动 → 必须按页元素新的 `getBoundingClientRect()` 重算屏幕位置；
//   ② 用户缩放 / 进全屏 → 页元素尺寸变了、但**不产生 scroll 事件**，
//      必须由调用方（`Reader.applyZoom` / `relayoutForHost`）显式喊一声 `syncNow()`。
// 漏掉②的症状是"缩放之后框跑到别处去了，滚一下才回来"——很典型的静默错位。
//
// ── 为什么节流是 80ms 定时器而不是 rAF ───────────────────────────────────
// 本项目实测过 rAF 版本在这里**一次都没生效**（`Reader.ts:2750-2752` 的注释记着）。
// 80ms 是既有范式（`Reader.ts:1163-1178`）。

/** 一个浮层元素在**页内**的矩形，四个数都是比例 `[0,1]`。 */
export interface OverlayBox {
  /** x，相对页宽。默认是左上角；`anchor === 'center'` 时是中心点。 */
  x: number;
  /** y，相对页高。默认是左上角；`anchor === 'center'` 时是中心点。 */
  y: number;
  /** 宽，相对页宽。 */
  w: number;
  /** 高，相对页高。 */
  h: number;
  /**
   * `x/y` 指的是哪个点（2026-11-15 批 9 · 插入图片）。
   *
   * 文本框用左上角（缺省 `'top-left'`）；图片用**中心点**（`'center'`）——
   * 因为图片会旋转，而旋转是绕中心转的：若按左上角存，转 90° 之后整张图
   * 会甩出去一大截（左上角不在旋转中心上，会被转到别的地方）。
   */
  anchor?: 'top-left' | 'center';
  /** 顺时针旋转角（度）。文本框不用；图片用它写 `transform: rotate()`。 */
  rot?: number;
  /**
   * **固定像素尺寸**（2026-11-15 批 10 · 标注钉点）。
   *
   * 给了这个值就**忽略** `w/h`，宽高都取它，且**不随纸张倍率缩放**。
   *
   * ── 为什么钉点必须固定像素 ──────────────────────────────────────────────
   * 钉点是"指向某一处的标记"。页缩到 50% 时若它跟着缩成 12px，
   * 手指/鼠标就点不中了 —— 标记点不中等于这个功能失效。
   * 反过来放到 300% 时如果它变成 72px，又会盖住正文。
   * 所以它在屏幕上的大小恒定，只有**位置**跟着纸走。
   */
  fixedPx?: number;
  /**
   * **按内容找回来的纵向位置**（批 11 · 2026-11-15，`y` 的替代方案）。
   *
   * 返回"框顶边相对**页元素顶边**的像素距离"，返回 `null` 表示"这次算不出来，
   * 请退回用 `y` 比例"。
   *
   * ── 为什么需要这个东西（master 报"框位置闪动、和页面对不上"）──────────
   * `y` 是相对**页高**的比例。PDF 一页就是真的一页，比例稳定；但 md / txt /
   * docx 这类连续滚动文档整篇只算一页，页高就是整篇文章的高度（实测 22495px）。
   * 于是 `y = 0.149` 表示"从文章顶往下 3352px"—— 而用户想的是"贴在这一段
   * 旁边"。文档高度一变（图片加载完、窗口变宽导致折行变化），同一个比例就
   * 落到别的段落上。改成按原文锚点找回那一行、再用 `dy` 微调，才不会漂。
   *
   * 做成**回调**而不是一个数：`place()` 每帧都可能调（滚动时），而页面高度
   * 与锚点命中结果会随渲染变化 —— 存成数就意味着调用方要自己猜什么时候失效。
   * 调用方负责在里面做缓存，这里只管每帧问一次。
   */
  yPx?: () => number | null;
}

interface OverlayItem {
  el: HTMLElement;
  pageEl: HTMLElement;
  box: OverlayBox;
}

/** 滚动/尺寸变化后重算位置的最小间隔（毫秒）。 */
const SYNC_THROTTLE_MS = 80;

/**
 * 批注浮层的**容器 + 定位器**。
 *
 * 用法：`attach(el, pageEl, box)` 把一个元素钉在某页的某个比例位置，
 * 之后只管改 `box`（`update`）并让基座自己跟随滚动/缩放。
 */
export class OverlayLayer {
  /** 所有浮层元素的父节点。`pointer-events: none`，不挡正文。 */
  readonly root: HTMLElement;
  private readonly items = new Map<HTMLElement, OverlayItem>();
  private timer: number | null = null;
  private raf = 0;
  private scrollHandler: (() => void) | null = null;
  private resizeHandler: (() => void) | null = null;
  private observer: ResizeObserver | null = null;
  private destroyed = false;

  constructor(
    readerEl: HTMLElement,
    private readonly scroller: HTMLElement,
  ) {
    const root = document.createElement('div');
    root.className = 'kmp-ovl';
    // 层级 10：**低于**吸顶工具栏（20），高于正文（auto）——
    // 这样框滚到工具栏底下会自然地"钻进去"，而不是盖住工具按钮。
    root.style.zIndex = '10';
    root.setAttribute('aria-hidden', 'false');
    readerEl.appendChild(root);
    this.root = root;

    // ① 滚动：真正在滚的是 `#app-content`（`Reader.root`）。
    //    `.reader__doc-scroll` 的 `overflow-y` 是 `clip`（懒加载要靠它区分滚动器），
    //    所以它自己不会发 scroll 事件 —— 盯它等于什么都不盯。
    //
    // ── 批 11（2026-11-15 master 报"框和页面对不上、有延时"）──────────────
    // 这里原来是 `this.schedule()`，而 `schedule()` 是**防抖**：每次 scroll
    // 都清掉上一个定时器 ⇒ 只要手还在滚，`syncNow()` 一次都不执行，停手
    // 80ms 后才蹦到位。实测（长 md，连续滚 240px 共 60 帧）框的 `left/top`
    // 全程一动不动，停手 350ms 才跳过去 —— 用户看到的就是"框粘住了"。
    //
    // 滚动必须**每帧跟**：滚动本身已经由浏览器按帧节流，再叠一层 80ms 只会
    // 制造可见的错位。改 `requestAnimationFrame` 合并同一帧内的多次 scroll。
    const onScroll = () => this.scheduleScroll();
    this.scrollHandler = onScroll;
    scroller.addEventListener('scroll', onScroll, { passive: true });

    // ② 窗口尺寸：拉窗口 / 进出全屏都会触发。
    const onResize = () => this.schedule();
    this.resizeHandler = onResize;
    window.addEventListener('resize', onResize);

    // ③ 容器尺寸：侧栏折叠、顶栏隐藏这类变化**不触发** `resize`
    //    （窗口没变，变的是内部可用宽），只有 `ResizeObserver` 能兜住。
    if (typeof ResizeObserver !== 'undefined') {
      this.observer = new ResizeObserver(() => this.schedule());
      this.observer.observe(scroller);
    }
  }

  /** 把一个元素钉在 `pageEl` 的 `box` 位置。重复 attach 会覆盖。 */
  attach(el: HTMLElement, pageEl: HTMLElement, box: OverlayBox): void {
    this.items.set(el, { el, pageEl, box });
    if (el.parentElement !== this.root) this.root.appendChild(el);
    this.place(el);
  }

  /** 改比例矩形并立即重排（拖动 / 缩放时高频调用，本身不做防抖）。 */
  update(el: HTMLElement, box: OverlayBox): void {
    const it = this.items.get(el);
    if (!it) return;
    it.box = box;
    this.place(el);
  }

  /** 摘下（元素**不**从 DOM 移除，调用方自己决定去留）。 */
  detach(el: HTMLElement): void {
    this.items.delete(el);
  }

  /** 防抖重排（尺寸变化用：resize / `ResizeObserver`）。 */
  schedule(): void {
    if (this.destroyed) return;
    if (this.timer !== null) window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => {
      this.timer = null;
      this.syncNow();
    }, SYNC_THROTTLE_MS);
  }

  /**
   * 每帧重排（滚动用，批 11 新增）。
   *
   * 与 `schedule()` 的分工：滚动是**连续位移**，框必须与纸同步移动，晚一帧
   * 都看得出来；而窗口 resize / 侧栏折叠是**离散跳变**，用 80ms 防抖能省掉
   * 一堆中间态重排（拖窗口时每像素一发）。
   *
   * 同一帧内多次 scroll 只会排一次（`raf` 非 0 时直接返回）。
   */
  scheduleScroll(): void {
    if (this.destroyed) return;
    if (this.raf !== 0) return;
    this.raf = window.requestAnimationFrame(() => {
      this.raf = 0;
      this.syncNow();
    });
  }

  /**
   * 立即重排全部浮层。**缩放后必须显式调一次**（缩放不产生 scroll/resize）。
   */
  syncNow(): void {
    if (this.destroyed) return;
    for (const el of this.items.keys()) this.place(el);
  }

  /**
   * 按页元素**当前**的屏幕矩形，算出一个元素的 `left/top/width/height`。
   *
   * ── 为什么每帧都读 `getBoundingClientRect()`，不缓存页矩形 ────────────────
   * 页矩形会因为懒加载画图、缩放、全屏而变，而这三件事**都可能没有事件**
   * （懒加载是异步改样式、缩放是同步改 DOM）。缓存就得猜什么时候失效 ——
   * 本项目已经因为"同一个量算两遍/缓存错"栽过好几次。
   * 代价是每帧几个 `getBoundingClientRect()`，对几十个框完全可接受。
   */
  private place(el: HTMLElement): void {
    const it = this.items.get(el);
    if (!it) return;
    const r = it.pageEl.getBoundingClientRect();
    // 页元素被移出文档（切文档 / 懒加载重建）⇒ 矩形全 0，别把它摆到左上角。
    if (r.width <= 0 || r.height <= 0) {
      el.style.visibility = 'hidden';
      return;
    }
    const w = it.box.fixedPx ? it.box.fixedPx : Math.max(8, it.box.w * r.width);
    // ── 高度也按**页宽**折算，不按页高（批 9 · 真机踩出来的）────────────
    // 反例：Markdown / txt / docx 整篇只有"一页"（`HTML_DOC_PAGE`），页高
    // 是整篇文章的高度（实测 17427px）。按页高算 `h=0.12` 会得到一个
    // **2091px 高的空框** —— 一按就铺满三屏，用户以为程序坏了。
    // 按页宽折算则两端都对：PDF 一页 872 宽 ⇒ 105px 高；长文 873 宽 ⇒
    // 同样 105px，且缩放时跟着纸一起放大（与宽度的缩放同源）。
    // 钉点（`fixedPx`）是正方形，宽高同值。
    const h = it.box.fixedPx ? it.box.fixedPx : Math.max(8, it.box.h * r.width);

    // ── `x/y` 指的是左上角还是中心点（批 9 · 图片是中心点）──────────────
    // 图片要旋转，而旋转绕中心 ⇒ 存中心点。这里统一换算成左上角再摆。
    const cx = r.left + it.box.x * r.width;
    // ── 纵向落点：优先问 `yPx`（按原文锚点算出来的像素），算不出来才用比例 ──
    // （批 11 · 2026-11-15）连续滚动文档整篇只有一"页"，`y` 比例等于"从文章顶
    // 往下百分之几"，文档高度一变框就漂。调用方（`textbox.ts`）用这句话的原文
    // 找回那一行、再给一个相对页元素顶边的像素值 —— 那才是"贴在哪儿"的真相。
    // `yPx` 返回 null（没锚点 / 没命中 / 页还没渲染好）时一律退回比例，行为与
    // 老存档一致，**不会因为加了新机制反而变差**。
    let cy = r.top + it.box.y * r.height;
    if (it.box.yPx) {
      const px = it.box.yPx();
      if (px !== null && Number.isFinite(px)) cy = r.top + px;
    }
    const centered = it.box.anchor === 'center';
    const left = centered ? cx - w / 2 : cx;
    const top = centered ? cy - h / 2 : cy;

    // 旋转（文本框不传 `rot`，这里就是 0，等于不写）。
    // 绕中心转 ⇒ 中心点不动、但轴对齐范围会扩大到对角线的外接方框，
    // 所以判"在不在视口"要用外接方框，否则一张转了 45° 的图会在边角提前消失。
    const rot = it.box.rot ?? 0;
    const halfDiag = Math.hypot(w, h) / 2;
    const visLeft = centered ? cx - halfDiag : left;
    const visTop = centered ? cy - halfDiag : top;
    const visW = centered ? halfDiag * 2 : w;
    const visH = centered ? halfDiag * 2 : h;

    // 完全在视口外就不必画了（PDF 可以有几百页，每页都可能带框/图）——
    // 只设 `visibility`，不改 `display`，避免反复触发重排。
    //
    // ── 批 11：**先写几何，再判可见**（2026-11-15）─────────────────────────
    // 原来这里判完不可见就 `return`，连 `left/top` 都不写 ⇒ 元素停在
    // `left:auto;top:auto`（即容器左上角）。一旦"算出的位置"因为任何原因
    // 偏到了视口外，元素就**永远**不再被写位置，检查元素时看到的是
    // `visibility: hidden` 且 position 全空 —— 这正是"框凭空消失"的现场。
    // 改成先把几何无条件写进去，再单独控制 `visibility`：位置永远是
    // "此刻算出来的那个真值"，只是这一帧看不见而已。
    el.style.left = `${left}px`;
    el.style.top = `${top}px`;
    el.style.width = `${w}px`;
    el.style.height = `${h}px`;
    const vh = window.innerHeight;
    const vw = window.innerWidth;
    const visible =
      visTop + visH > 0 && visTop < vh && visLeft + visW > 0 && visLeft < vw;
    el.style.visibility = visible ? 'visible' : 'hidden';
    // 只在有旋转时写 transform（写一次空的会影响子元素定位基准）。
    if (rot) {
      el.style.transformOrigin = 'center center';
      el.style.transform = `rotate(${rot}deg)`;
    } else {
      el.style.transformOrigin = '';
      el.style.transform = '';
    }
    // 把角度也暴露成自定义属性：子元素（删除小条、角度标签）靠它**反向**
    // 转回来保持水平 —— 否则图转 32° 之后，小条上的按钮文字也是歪的，
    // 既难认也难点（真机截图里就是这样）。
    el.style.setProperty('--img-rot', `${rot}deg`);
    // 字号跟着框宽走（"贴在纸上"的语义：纸放大，字一起放大）。
    // 上下限是为了极端比例下仍然可读 / 不撑破。
    const font = Math.max(10, Math.min(40, w / 14));
    el.style.setProperty('--tbox-font', `${font.toFixed(2)}px`);
  }

  /** 拆掉监听与容器（`Reader.unmount` 必须调）。 */
  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    if (this.timer !== null) {
      window.clearTimeout(this.timer);
      this.timer = null;
    }
    if (this.raf !== 0) {
      window.cancelAnimationFrame(this.raf);
      this.raf = 0;
    }
    if (this.scrollHandler) {
      this.scroller.removeEventListener('scroll', this.scrollHandler);
      this.scrollHandler = null;
    }
    if (this.resizeHandler) {
      window.removeEventListener('resize', this.resizeHandler);
      this.resizeHandler = null;
    }
    this.observer?.disconnect();
    this.observer = null;
    this.items.clear();
    this.root.remove();
  }
}
