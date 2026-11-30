/** 阅读页「双指捏合缩放」── 手势源（唯一职责：把两根手指的距离变化翻译成一个倍率）。
 *
 *  ── 为什么单独一个文件，而不是塞进 `Reader.ts`（2026-11-20）─────────────
 *  `Reader.ts` 已经 5800 行。缩放这件事它管的是「倍率落到 DOM 上」（`applyZoom`），
 *  而「两根手指现在张开到几倍」是另一件事：它要知道手指、要知道滚动位置、
 *  松手时还要把预览擦干净。混在一起以后改手势就会碰到页盒重排的代码。
 *
 *  ── 三件难事，这里是分别怎么办的 ────────────────────────────────────
 *  ① **捏合过程中绝不能真重排**。`render/lazy.ts:338 relayout()` 会把每页的
 *     位图与文字层全删了重画（一次 2~5 页），逐帧做必卡。⇒ 捏合中只给
 *     `.reader__doc-scroll` 加一个 CSS `zoom` 当**预览**（位图被拉伸 ⇒ 略虚，
 *     这是 master 2026-11-20 明确接受的那点虚），**松手才**把最终倍率交回去，
 *     由 `Reader.setZoom()` 走真正的重排（一次捏合 = 一次重排）。
 *  ② **预览要以手指中点为原点**。纯加 `zoom` 会让内容以左上角为原点放大，
 *     手指按着的地方会往外跑。所以这里同时补偿 `scrollLeft/scrollTop` ——
 *     公式见 `applyPreview` 的注释（就一行减法，但推错了会"越捏越跑"）。
 *  ③ **不能和手写笔、单指滚动打架**。`pointerType === 'pen'` 一律无视（笔模式
 *     本来就该画线，不该缩放）；只有**恰好两根手指**才进入捏合，第三根落下即作废。
 *
 *  ── 为什么不引第三方库（2026-11-20 调研结论）──────────────────────────
 *  `@use-gesture/vanilla` / `hammerjs` / `interactjs` 都只解决「识别两根手指」，
 *  而上面三件难事一件都不管；`interactjs` 还自带 `transform` 缩放的语义，与本项目
 *  「禁 transform、必须重排」直接冲突。识别本身只有几十行（图谱页 `net-render.ts`
 *  早就有一份同样思路的实现，在平板上验证过）。
 *
 *  ── 一条不许越的线 ──────────────────────────────────────────────────
 *  这里**只算倍率、只做预览**，绝不自己写 `zoom` 这个真实状态、也绝不自己调
 *  `relayout()`。真实倍率只有 `Reader.setZoom()` 一个出口（`zoom.ts` 顶部写着
 *  为什么：四条放大路各写一遍必然分叉，分叉的症状是"画面放大了但文字层没放大"）。
 */
import { ZOOM_MAX, ZOOM_MIN, clampZoom } from "./zoom";

/**
 * 两指距离相对起始变化超过这个比例，才算「这是捏合，不是两指滑动」。
 *
 * 2% 的来源：10 寸屏上两指起始距离约 300~500 px，2% 就是 6~10 px 的位移 ——
 * 比手指自身抖动大，又小于人做一次缩放意图的最小动作。太小会把双指滚动误判成
 * 缩放，太大则"轻轻一捏没反应"。
 */
const PINCH_CONFIRM = 0.02;

/** 一根手指的当前位置（只留算距离要用的两个数）。 */
interface Finger {
  x: number;
  y: number;
}

/** 一次捏合从按下到松手的全过程状态。 */
interface Gesture {
  /** 起始时两根手指的距离（≤0 时不进入捏合，见 `begin`）。 */
  dist0: number;
  /** 起始时阅读页的真实倍率（预览与最终倍率都以它为基准）。 */
  baseZoom: number;
  /** 起始时的滚动位置（补偿预览偏移要用）。 */
  scrollLeft0: number;
  scrollTop0: number;
  /** 手指中点在**内容坐标系**里的位置（不含滚动量，见 `applyPreview`）。 */
  midX0: number;
  midY0: number;
  /** 预览目标（`.reader__doc-scroll`）；拿不到就是 null ⇒ 这次只有倍率、没有视觉预览。 */
  preview: HTMLElement | null;
  /** 上一次真的写进 DOM 的预览倍率（用来避免每像素都写一次样式）。 */
  lastRatio: number;
  /**
   * 这次手势是否**已经确认**是在捏合（而不是两根手指同向滑 = 想滚动）。
   *
   * ── 为什么需要这个标记（2026-11-20 加，理由是同向双指滚动）──────────────
   * 平板阅读时「两根手指一起往下滑」是很自然的滚动动作，它和捏合在**按下那一刻
   * 完全同形**（都是两根手指）。如果一上来就 `preventDefault`，滚动就被吃掉了。
   * ⇒ 先用「两指距离变化超过 2%」当作"这是捏合"的判据，越过之后才拦默认动作、
   *   才开始做预览；越过之前一个字节都不碰，两指滑动照旧滚。
   */
  pinched: boolean;
}

export interface PinchZoomOptions {
  /** 接手势的那一层：阅读栏滚动容器（`#app-content` 那一级）。 */
  surface: HTMLElement;
  /** 读当前真实倍率。 */
  getZoom: () => number;
  /** 捏合期间被视觉缩放的那块（`.reader__doc-scroll`）；返回 null 表示不做预览。 */
  getPreviewTarget: () => HTMLElement | null;
  /** 松手提交：传**已钳好**的倍率，由调用方走它自己唯一的缩放出口。 */
  commit: (zoom: number) => void;
  /** 捏合中已经到顶/到底（调用方负责提示，本文件不碰 UI 文案）。 */
  onLimit?: (dir: 1 | -1) => void;
  /** 捏合**开始**时喊一声（调用方用它退出「适合整页」模式等）。 */
  onBegin?: () => void;
}

/**
 * 双指捏合 → 倍率。
 *
 * 用法：`new PinchZoom({...}).attach(surface)`；离开阅读页时 `dispose()`。
 * 画框内部（网页 / 电子书）要用 `attach(iframe.contentDocument)` 再挂一份 ——
 * `iframe` 里有独立的事件流，内部的手指事件不会冒泡到父文档（同 `Reader.attachFrameWheel`
 * 的理由，那段注释写在 2026-11-14）。
 */
export class PinchZoom {
  private readonly o: PinchZoomOptions;
  /** 当前压在屏幕上的手指（按 pointerId）。只收 `touch`，笔与鼠标一律不入表。 */
  private readonly fingers = new Map<number, Finger>();
  /** 正在进行的捏合；null = 没有捏合。 */
  private g: Gesture | null = null;
  /** 已经挂上的目标（用于 dispose；HTMLElement 与 Document 都收）。 */
  private readonly targets: Array<HTMLElement | Document> = [];
  private disposed = false;

  constructor(opts: PinchZoomOptions) {
    this.o = opts;
  }

  /** 挂到一层上（阅读栏，或画框内部的 document）。重复挂同一个目标会被忽略。 */
  attach(target: HTMLElement | Document): void {
    if (this.disposed) return;
    if (this.targets.includes(target)) return;
    this.targets.push(target);
    // `passive: false`：移动时要能 `preventDefault`（挡住 WebView 自己的横向滚动），
    // 否则两根手指在水平方向张开时，页面会同时往一边滑。
    const opt = { passive: false } as AddEventListenerOptions;
    target.addEventListener("pointerdown", this.onDown as EventListener, opt);
    target.addEventListener("pointermove", this.onMove as EventListener, opt);
    target.addEventListener("pointerup", this.onUp as EventListener);
    target.addEventListener("pointercancel", this.onAbort as EventListener);
  }

  /**
   * 摘掉**单独一个**目标（其余目标继续工作）。
   *
   * ── 为什么必须有这个方法（2026-11-24 代码评审发现的泄漏）──────────────
   * 阅读页的 HTML 画框是**每次渲染新建**的 Document（`Reader.attachFrameWheel`
   * 在 `openLazyPdf` / `renderEager` 之后调 `attach(frame.contentDocument)`）。
   * 改动前只有 `dispose()` 能摘监听，而它要等离开阅读页才调 —— 于是每翻一页
   * 就往 `targets` 里多 push 一个已废弃的 Document：
   *   · 监听越积越多（每次捏合会被多个旧 Document 各触发一遍）；
   *   · 旧 Document 被本对象的数组强引用着，**整个画框回收不掉**。
   * 症状是连续翻几十页后内存持续上涨、捏合反应变慢。
   *
   * 对正在被摘掉的目标做一次 `cancel()`：手指若正压在那个画框上，
   * 不 cancel 的话 `this.g` 会指向已拆掉的 DOM，后续 pointerup 永远等不到。
   */
  detach(target: HTMLElement | Document): void {
    const i = this.targets.indexOf(target);
    if (i < 0) return;
    this.cancel();
    this.targets.splice(i, 1);
    target.removeEventListener("pointerdown", this.onDown as EventListener);
    target.removeEventListener("pointermove", this.onMove as EventListener);
    target.removeEventListener("pointerup", this.onUp as EventListener);
    target.removeEventListener("pointercancel", this.onAbort as EventListener);
  }

  /** 摘掉全部监听并清掉预览（不 `dispose` 的话，离开阅读页后回调会打到已拆的 DOM 上）。 */
  dispose(): void {
    this.disposed = true;
    this.cancel();
    for (const t of this.targets) {
      t.removeEventListener("pointerdown", this.onDown as EventListener);
      t.removeEventListener("pointermove", this.onMove as EventListener);
      t.removeEventListener("pointerup", this.onUp as EventListener);
      t.removeEventListener("pointercancel", this.onAbort as EventListener);
    }
    this.targets.length = 0;
    this.fingers.clear();
  }

  /** 当前是不是正在捏合（自检 / 调试可读）。 */
  get pinching(): boolean {
    return this.g !== null;
  }

  // ── 下面全是事件处理 ──────────────────────────────────────────────────

  private onDown = (ev: PointerEvent): void => {
    // 只认手指。笔一律无视：手写笔在平板上就是"写字"，要是能被当成缩放，
    // 用户描一笔就放大一次 —— 这是本项目最不能接受的那种"功能互相打架"。
    if (ev.pointerType === "pen") return;
    // 鼠标（桌面）也收进来：开发者用鼠标没法捏合，但多一根手指的判定不该被影响。
    if (ev.pointerType === "mouse" && this.fingers.size > 0) return;
    this.fingers.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });

    if (this.fingers.size > 2) {
      // 三根以上：这次不算捏合（宁可什么都不做，也不要忽然跳到某个倍率）。
      this.cancel();
      return;
    }
    if (this.fingers.size === 2) this.begin();
  };

  private onMove = (ev: PointerEvent): void => {
    const f = this.fingers.get(ev.pointerId);
    if (!f) return;
    f.x = ev.clientX;
    f.y = ev.clientY;
    const g = this.g;
    if (!g) return;
    // 手指少了一根（或换了一组）⇒ 这不是同一个捏合了，直接作废。
    if (this.fingers.size !== 2) {
      this.cancel();
      return;
    }
    const m = this.metrics();
    if (!m) return;
    const ratio = m.dist / g.dist0;
    // 还没确认是捏合：两指同向滑（想滚动）时 `ratio` 一直在 1 附近，
    // 这里什么都不做，也不拦默认动作 ⇒ 双指滚动照旧可用。
    if (!g.pinched) {
      if (Math.abs(ratio - 1) < PINCH_CONFIRM) return;
      g.pinched = true;
      // 确认是捏合的那一刻，把基准重设成"当前"手指距离：
      // 否则那 2% 的死区会被算进去，用户要先把虚位捏掉才有反应。
      g.dist0 = m.dist;
      g.baseZoom = this.o.getZoom();
      g.scrollLeft0 = this.o.surface.scrollLeft;
      g.scrollTop0 = this.o.surface.scrollTop;
      const base = g.preview ?? this.o.surface;
      const r = base.getBoundingClientRect();
      g.midX0 = m.cx - r.left + g.scrollLeft0;
      g.midY0 = m.cy - r.top + g.scrollTop0;
      this.o.onBegin?.();
      if (ev.cancelable) ev.preventDefault();
      return;
    }
    this.applyPreview(g, ratio);
    // 捏合时别让 WebView 再去滚页面：滚了之后补偿公式算出来的位置就歪了。
    if (ev.cancelable) ev.preventDefault();
  };

  private onUp = (ev: PointerEvent): void => {
    if (!this.fingers.has(ev.pointerId)) return;
    this.fingers.delete(ev.pointerId);
    if (this.fingers.size >= 2) return; // 还剩两根以上，继续
    this.finish();
  };

  /**
   * 系统把指针收走了（来电、提醒弹出、手势被判给别的窗口）。
   *
   * 与 `onUp` 的区别是**不提交倍率**：这类中断发生时用户的手指并没有"松开"，
   * 提交上去等于替他做了决定。`cancel()` 会擦掉预览、回到捏合开始的滚动位置。
   */
  private onAbort = (ev: PointerEvent): void => {
    if (!this.fingers.has(ev.pointerId)) return;
    this.fingers.delete(ev.pointerId);
    this.cancel();
  };

  // ── 捏合的三个阶段 ────────────────────────────────────────────────────

  /** 第二根手指落下：记下基准（距离、倍率、滚动位置、中点）。 */
  private begin(): void {
    const m = this.metrics();
    if (!m || m.dist <= 0) return;
    const surface = this.o.surface;
    const preview = this.o.getPreviewTarget();
    // 中点换算到「内容坐标系」：屏幕坐标减去预览块左上角，再加回滚动量。
    // 预览块的左上角已经含了滚动偏移，所以这里算出来的 midX0/midY0 是
    // **不会被滚动量影响**的内容坐标 —— `applyPreview` 直接拿它做乘法。
    const base = preview ?? surface;
    const r = base.getBoundingClientRect();
    this.g = {
      dist0: m.dist,
      baseZoom: this.o.getZoom(),
      scrollLeft0: surface.scrollLeft,
      scrollTop0: surface.scrollTop,
      midX0: m.cx - r.left + surface.scrollLeft,
      midY0: m.cy - r.top + surface.scrollTop,
      preview,
      lastRatio: 1,
      pinched: false,
    };
    // 注意：这里**不**喊 `onBegin`、也**不**动 DOM。原因见 `pinched` 字段的注释 ——
    // 两指刚落下的那一刻还分不清是"捏合"还是"两指滚动"。
  }

  /**
   * 捏合中：只改预览，不重排。
   *
   * `ratio` 是"现在两指距离 / 起始距离"，最终倍率 = `baseZoom × ratio`，
   * 钳在 `[ZOOM_MIN, ZOOM_MAX]`。
   *
   * ── 偏移补偿的公式（推错了会"越捏越跑"）──────────────────────────────
   * 预览块被 `zoom = k` 放大后，内容坐标 `x` 在屏幕上的位置从 `L + x - s0`
   * 变成 `L + x·k - s`（L = 预览块布局左边缘，s = 滚动量）。
   * 要让起始中点 `mid0` 一直停在原地：`L + mid0·k - s = L + mid0 - s0`
   * ⇒ `s = s0 + mid0·(k - 1)`。两个方向各算一次，就是下面两行。
   *
   * ⚠ 只补偿**相对起始**的那个变化量（每次都从 `s0` 重算，不是累加），
   *   否则每帧的误差会攒起来，松手时位置已经飘出屏幕。
   */
  private applyPreview(g: Gesture, ratio: number): void {
    const want = clampZoom(g.baseZoom * ratio);
    const k = want / g.baseZoom;
    if (Math.abs(k - g.lastRatio) < 0.004) return; // 变化太小，不写样式（省一次重排）
    g.lastRatio = k;
    if (want >= ZOOM_MAX && ratio > 1) this.o.onLimit?.(1);
    else if (want <= ZOOM_MIN && ratio < 1) this.o.onLimit?.(-1);

    const surface = this.o.surface;
    if (g.preview) {
      // CSS `zoom` 而不是 `transform`：`transform` 不改布局尺寸，会被
      // `.reader__doc-scroll { overflow-y: clip }` 在底部裁掉一截；
      // 而 `zoom` 会让元素自身的布局尺寸跟着变，滚动范围自然跟上。
      g.preview.style.zoom = String(k);
    }
    surface.scrollLeft = g.scrollLeft0 + g.midX0 * (k - 1);
    surface.scrollTop = g.scrollTop0 + g.midY0 * (k - 1);
  }

  /** 手指离开后：擦掉预览，把最终倍率交给调用方（一次真正的重排）。 */
  private finish(): void {
    const g = this.g;
    if (!g) return;
    this.g = null;
    // ── 从头到尾都没越过捏合判据 ⇒ 这是「两指滚动」或「两指轻点」──
    // 一个字节都不能碰：既不复位滚动（用户刚滑到哪儿就得待在哪儿），也不提交倍率。
    if (!g.pinched) return;
    const k = g.lastRatio;
    if (g.preview) g.preview.style.zoom = "";
    // 回到起始滚动位置再提交：提交时 `applyZoom` 会用「屏幕中心」重新做锚点，
    // 而预览是「手指中点」为原点，两者不一致的话松手瞬间会跳一下。
    // 先复位到捏合开始那一刻，跳变就只剩"中心锚点"这一套逻辑，最可预期。
    const surface = this.o.surface;
    surface.scrollLeft = g.scrollLeft0;
    surface.scrollTop = g.scrollTop0;
    if (Math.abs(k - 1) < 0.004) return; // 基本没动（比如只是两指轻点）⇒ 不重排
    this.o.commit(clampZoom(g.baseZoom * k));
  }

  /** 中途作废（第三根手指、指针取消、或组件卸载）：擦预览、不提交。 */
  private cancel(): void {
    const g = this.g;
    this.g = null;
    this.fingers.clear();
    if (!g) return;
    // 还没确认是捏合 ⇒ 滚动位置是用户自己滚的，不许复位（同 `finish` 的理由）。
    if (!g.pinched) return;
    if (g.preview) g.preview.style.zoom = "";
    this.o.surface.scrollLeft = g.scrollLeft0;
    this.o.surface.scrollTop = g.scrollTop0;
  }

  /** 取前两根手指的中点与距离；不足两根返回 null。 */
  private metrics(): { cx: number; cy: number; dist: number } | null {
    if (this.fingers.size !== 2) return null;
    const it = this.fingers.values();
    const a = it.next().value as Finger | undefined;
    const b = it.next().value as Finger | undefined;
    if (!a || !b) return null;
    const dx = a.x - b.x;
    const dy = a.y - b.y;
    return {
      cx: (a.x + b.x) / 2,
      cy: (a.y + b.y) / 2,
      // 起始距离下限 1px：两指几乎重合时 `dist` 会是 0/极小值，
      // 一做除法就得到 Infinity ⇒ 倍率瞬间跳到 300%。宁可这次不缩放。
      dist: Math.max(1, Math.hypot(dx, dy)),
    };
  }
}
