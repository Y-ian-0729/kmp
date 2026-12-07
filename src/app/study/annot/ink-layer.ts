// KMP 学习区 · 手写批注**层**（渲染 + 指针，重构步骤 3）
//
// ── 两条**铁律**（都有本会话实证，违反会静默出错）──────────────────────
//   ① 本层**不得产生任何文本节点**。提示/页码一律走 `data-*` + CSS `content: attr()`
//      （同 `lazy.ts` 的 `data-hold`）。本会话已因骨架占位文案「第 1 页」进了容器
//      文本索引，把 PDF 锚点从 21 打到 20 —— 批注层若也塞文本，会以同样的方式毁掉
//      容器文本度量（而画面上毫无异常）。
//   ② canvas 类名**不得**用 `.study-doc__canvas` —— `Reader.savePageBitmap` 与
//      `selftest/study.ts` 靠它认「页面像素」。固定用 `.study-ink-canvas`。
//   ③ **区域菜单不得挂进 `.study-doc` 子树**（A 系列 9b）。菜单含「打开」「删除圈选」
//      两个中文词，塞进页子树会以铁律① 那种方式毁掉容器文本度量（画面上毫无异常）。
//      ⇒ 本层只**发现**命中并回调，浮层由 `RegionMenu` 挂在 `Reader.el` 上。
//
// ── 为什么必须调 `PointerEvent.getCoalescedEvents()` ────────────────────
// WebView 按 **60 Hz** 派发 pointermove，而手写笔采样 **240 Hz**（小米平板 5 Pro /
// Apple Pencil 都是）。不取合并事件 ⇒ **每 4 个采样点丢 3 个**，笔画明显滞后、
// 曲线变折线。现在就写进去，后续小米平板适配零改动。
//
// ── 为什么坐标一律页内比例 ──────────────────────────────────────────────
// 页盒尺寸在打开后仍会被改写（`lazy.ts::paintImage` 按源像素重写 width/height）
// ⇒ 像素坐标会失效。比例坐标天然跟随缩放/DPR/重排。

import { AnnotStore, type InkToolSaved, type Lasso, type Stroke } from './annot-store';
// A 系列 9a：命中测试的**唯一**实现（本层只发现"点到了哪个圈"，不自己写一份）
import { pickLassoAt, tapTolerance } from './hit';
import { t } from '../../locale';

/** 批注 canvas 的类名（**唯一**，见铁律②）。 */
export const INK_CANVAS_CLASS = 'study-ink-canvas';

/**
 * 交互模式：查看（不接收指针）/ 笔 / 橡皮 / **荧光笔**（2026-11-14 批 4 新增）。
 *
 * ── 2026-11-18 起没有 `'lasso'` 了（master 拍板「彻底删」）──────────────────
 * 书页里"自己拖多边形出卡"这条路线整条删除：圈改由**全局圈选**（Alt+1）画、
 * 再由阅读页把那次选区落成一条**痕迹**（只画、不再能拖）。
 * 于是本层不再需要"正在圈的那个多边形"这个状态，也不再派发任何套索回调。
 * 痕迹的**点击**仍然归本层判（`hitRegionAt`），但入口是阅读页的 document click。
 */
export type InkMode = 'view' | 'pen' | 'eraser' | 'marker';

/**
 * 荧光笔的不透明度。
 *
 * ── 为什么必须是"半透明"而不是"另一个颜色" ──────────────────────────────
 * 荧光笔的**全部价值**是"能透出底下的字"。不透明的黄色笔 = 拿一块黄胶布把书糊了。
 * 0.32 是实测取值：再高就看不清字，再低就看不见划过。
 */
export const MARKER_ALPHA = 0.32;

/**
 * 荧光笔的笔宽倍数（相对普通笔）。
 *
 * 真实荧光笔笔头就是宽扁的；屏幕上也一样 —— 用普通笔的宽度划重点，
 * 视觉上根本不像"划重点"，像"画了根线"。
 */
export const MARKER_WIDTH_SCALE = 3;

/**
 * 压力 → 笔宽的比例区间。`0` 压力 ⇒ `MIN` 倍，`1` 压力 ⇒ `MAX` 倍。
 *
 * 中值取 1.0 是有意的：`0.5` 压力（鼠标/触摸板的等价压力、以及老笔迹的缺省）
 * 正好还原成"原来那根笔宽"，所以**没有压感的设备看到的线条粗细与从前一模一样**。
 */
export const PRESSURE_MIN_SCALE = 0.45;
export const PRESSURE_MAX_SCALE = 1.55;

/** 采样抽稀阈值（屏幕 CSS px）：两采样点相距小于它就不记。 */
const THIN_PX = 2;

/** 命中测试的**安全垫**（屏幕 CSS px）：离边线 ≤ 它也算命中。 */
const TAP_TOL_CSS = 4;

/**
 * T28 · 笔/橡皮/套索模式下是否**忽略 `touch`**（手掌误触 / 手指）。
 *
 * ── 为什么必须用 `pointerType`，而 `isPrimary` 不够 ─────────────────────
 * `isPrimary` 的语义是「**该 pointerType 的**主指针」⇒ **第一根落下的手指自己就是
 * primary**。只按 `isPrimary` 过滤，能修"多指互相覆盖"，但**挡不住手掌**（手掌单独
 * 落下时它是 primary）。⇒ 挡手掌只能用 `pointerType`（T23 P0#1 的第二个受害面）。
 *
 * ── 为什么是**黑名单 touch**，不是**白名单 pen** ────────────────────────
 * 白名单 `pen` 会把 `mouse` 一起挡掉 ⇒ `selftest/study.ts` 的合成探针
 * （`pointerType: 'mouse'`）**全部失效**，G3 会整体变红。黑名单只挡 `touch`，
 * 鼠标与手写笔一律放行。
 *
 * ⚠ **产品取舍（卡 §3.2 方案 B，需 master 追认）**：置 `true` ⇒ 手指在笔/橡皮/套索
 *   模式下画不了线（换来手掌拒识）；置 `false` ⇒ 退回"手指可画"，但手掌误触仍在
 *   （只剩 `isPrimary` 那一层保护）。**`view` 模式不受影响** —— "手指点已有圈 ⇒ 弹菜单"
 *   是平板最自然的动作，必须留着。
 */
const REJECT_TOUCH_IN_DRAW_MODES = true;

export interface InkLayerOptions {
  /** 笔色（默认近黑）。2026-11-14 批 4 起由笔盒给出，不再写死。 */
  color?: string;
  /** 归一化笔宽（相对页宽）。默认 0.004（≈500px 页宽下的 2px）。 */
  width?: number;
  /** 橡皮命中阈值（页内比例）。默认 0.02。 */
  eraserTol?: number;
  /** 初始模式（新挂的层要跟上当前工具栏状态）。 */
  mode?: InkMode;
  /** 落笔/擦除发生后的回调（Reader 用来刷新撤销按钮可用态）。 */
  onChanged?: () => void;
}

/**
 * 一页的手写层。挂在页盒（`.study-doc__page`，`position:relative`）内，**最后 append**（最上层）。
 */
export class InkLayer {
  /** canvas 元素（自检据此查类名/文本贡献）。 */
  readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private readonly ro: ResizeObserver | null;
  private mode: InkMode;
  private cssW = 1;
  private cssH = 1;
  /** 正在画的这一笔（未落盘）；`null` = 没在画。 */
  private live: Stroke | null = null;
  private lastScreen: [number, number] | null = null;
  /**
   * T28 · **当前接管交互的指针 id**（`pointerdown` 时记下，`pointerup` 时清空）。
   *
   * ── 为什么必须有它 ────────────────────────────────────────────────────
   * 本层的 `live` / `lastScreen` 是**单槽**。没有归属检查时，**任意一根**指针的
   * `move`/`up` 都会写进"别人"的那一格：
   *   · 第二根 `down` **无条件重建** `live` ⇒ 第一根的轨迹丢失；
   *   · 两指 `move` 共用 `lastScreen` ⇒ 抽稀阈值（`THIN_PX`）被**跨指**比较 ⇒ 跳变线段；
   *   · 任意一根 `up` 都会**终结**当前笔画 ⇒ 落盘一条混合轨迹。
   * ⇒ 只认「主指针 + 它自己的 move/up」这一条链（T23 P0#1）。
   */
  private activePointerId: number | null = null;
  /**
   * 增量绘制的游标：**画布上已经画到 `live.points` 的第几个顶点**。
   *
   * `redraw()` 会把它归位成 `live.points.length`（整页重画之后新点全在画布上了）；
   * `extendLive()` 每画完一段就推进它。两者任一漏改的后果都是**重影或断线**：
   *   · 游标偏小 ⇒ 同一段画两遍（半透明荧光笔下立刻看得出发黑）；
   *   · 游标偏大 ⇒ 中间一段没画（笔迹中间缺一块，而落盘的数据是完整的）。
   */
  private drawnUpTo = 0;
  /**
   * 上一次**有效**的压力值（默认 0.5 = 鼠标/触摸板的等价压力）。
   *
   * 两个用途：① `pointerup` 那帧 `pressure` 恒 0，补点时拿它兜底（否则每笔末尾
   * 缩成尖）；② 没有压力硬件的设备全程都用它 ⇒ 线条粗细与从前一致。
   */
  private lastPressure = 0.5;
  /**
   * 是否**显示**已存的圈选痕迹（批 6-③，master 拍板「2、对」）。
   *
   * 两件事它一起管，少一件都会露馅：
   *   · 画不画 —— 关掉时 `redraw()` 跳过所有 `lassos`，屏幕上干干净净只有原文；
   *   · 点不点得到 —— `hitRegionAt()` 关掉时直接返回 `null`。
   * 只做前者的话，用户看着空白页面点一下却打开一张卡，比不隐藏更吓人。
   *
   * ⚠ 这里的初值只是"没接到指令前先别乱画"；真状态由 Reader 建层时用
   *   `setShowRegions()` 盖上（来自 `study_annot.showRegions`，默认 true）。
   */
  private showRegions = false;
  /**
   * 橡皮的圆形光标（批 6-④，master：「橡皮也要显示粗细」）。
   *
   * ── 为什么不能用 CSS 的 `cursor: crosshair` 了事 ────────────────────────
   * 系统光标大小是死的，用户看不出"我现在选的是细还是粗"。
   * 而橡皮的粗细**不是装饰**：它会决定你一次擦掉多少墨迹，选错了要么擦不动、
   * 要么一擦一片。橡皮在纸上是个有直径的圆 —— 屏幕上就该看得见那个圆。
   *
   * 只在橡皮模式下显示；`pointer-events: none` 保证它不挡自己（否则画布收不到事件）。
   */
  private eraserCursor: HTMLElement | null = null;
  private disposed = false;

  constructor(
    private readonly pageEl: HTMLElement,
    private readonly page: number,
    private readonly store: AnnotStore,
    private readonly opts: InkLayerOptions = {},
  ) {
    this.mode = opts.mode ?? 'view';
    const c = document.createElement('canvas');
    c.className = INK_CANVAS_CLASS;
    c.dataset.page = String(page);
    c.dataset.inkMode = this.mode;
    // 对读屏器隐藏：它是手写层，不含可读内容（也呼应铁律①）。
    c.setAttribute('aria-hidden', 'true');
    this.canvas = c;
    const ctx = c.getContext('2d');
    if (!ctx) throw new Error(t('inklayer.top.01'));
    this.ctx = ctx;

    // 追加到最后 = 最上层（与懒路径 `onPainted` 里挂层同一口径；查看态下
    // pointer-events:none，点得到下面的文字层与可点内容）。
    pageEl.appendChild(c);

    this.onPointerDown = this.onPointerDown.bind(this);
    this.onPointerMove = this.onPointerMove.bind(this);
    this.onPointerUp = this.onPointerUp.bind(this);
    c.addEventListener('pointerdown', this.onPointerDown);
    c.addEventListener('pointermove', this.onPointerMove);
    c.addEventListener('pointerup', this.onPointerUp);
    c.addEventListener('pointercancel', this.onPointerUp);

    // 先按当前几何定一次 backing store；页盒随后可能被 `paintImage` 改写 ⇒ 用观察器跟。
    this.resize();
    if (typeof ResizeObserver !== 'undefined') {
      this.ro = new ResizeObserver(() => this.resize());
      this.ro.observe(pageEl);
    } else {
      this.ro = null;
    }

    // 懒加载本页笔迹并重绘（`load` 回来后若已 dispose 就不画）。
    void store
      .load(page)
      .then(() => {
        if (!this.disposed) this.redraw();
      })
      .catch((e) => console.warn(`[ui:ink] 第 ${page} 页批注加载失败：${String(e)}`));
    // 批 6-④：建层时如果已经在橡皮模式（滚动时新挂的页），圆圈要一起建出来。
    this.syncEraserCursor();
  }

  /** 切模式（查看 / 笔 / 橡皮 / 荧光笔）。 */
  setMode(mode: InkMode): void {
    if (this.disposed) return;
    this.mode = mode;
    this.canvas.dataset.inkMode = mode;
    if (mode === 'view') this.live = null;
    // 批 6-④：只有橡皮模式才显示圆形光标（别的模式显示一个圆只会让人以为画了个圈）。
    this.syncEraserCursor();
    this.redraw();
  }

  /**
   * 换笔（颜色 / 粗细 / 是否荧光笔）—— 工具栏笔盒改了之后调它。
   *
   * ── 为什么要这个入口（2026-11-14 批 4）───────────────────────────────
   * `opts` 是构造函数注入 readonly 的，一经创建就改不了。而笔盒是**随时**能改的
   * （用户写着写着换个红笔），不可能为了换色把整层 canvas 拆了重建 ——
   * 那会把正在写的这一笔和整页重绘的开销一起丢掉。
   * 所以落笔时**现读**这几个值，这里只负责把最新的偏好塞进去。
   */
  setInkStyle(color: string, width: number): void {
    this.opts.color = color;
    this.opts.width = width;
  }

  /**
   * 换橡皮的**命中半径**（页内比例，批 6-④）。
   *
   * 与 `setInkStyle` 同一套理由：`opts` 是构造时注入的，而橡皮粗细是随时能改的。
   * 顺带把屏幕上那个圆形光标重画一遍 —— 改了粗细却还显示旧圆圈，
   * 用户会以为"选了细档但橡皮还是那么大"。
   */
  setEraserTol(tol: number): void {
    this.opts.eraserTol = tol;
    const c = this.eraserCursor;
    if (c && !c.hidden) this.sizeEraserCursor(c);
  }

  /**
   * 显示 / 隐藏已存的圈选痕迹（批 6-③）。
   *
   * 与 `setInkStyle` 同一种用法：Reader 的「显示圈选」键一次改所有页的层。
   * 只有这个值真的变了才重绘 —— 每次点都整页重画一遍的话，699 页的书里
   * 已挂的层会被无谓地刷一遍（虽然只有几十页，但完全没必要）。
   */
  setShowRegions(on: boolean): void {
    if (this.showRegions === on) return;
    this.showRegions = on;
    this.redraw();
  }

  /**
   * 显示 / 隐藏橡皮光标（批 6-④）。
   *
   * 时机：`setMode` 里调一次（进/出橡皮模式）；`onPointerMove` 里跟着手指走。
   * 只在橡皮模式存在 —— 其它模式下这个元素压根不挂进文档（不是靠 CSS 藏），
   * 免得"看不见但还在"的盒子去挡文字选择。
   */
  private syncEraserCursor(): void {
    if (this.disposed) return;
    if (this.mode !== 'eraser') {
      if (this.eraserCursor) {
        this.eraserCursor.remove();
        this.eraserCursor = null;
      }
      return;
    }
    if (!this.eraserCursor) {
      const ring = document.createElement('div');
      // ⚠ 铁律①：**不设任何文本**，纯几何由 CSS 画。
      ring.className = 'study-ink-eraser-ring';
      ring.setAttribute('aria-hidden', 'true');
      this.pageEl.appendChild(ring);
      this.eraserCursor = ring;
    }
    this.sizeEraserCursor(this.eraserCursor);
  }

  /**
   * 按当前命中半径把那个圆圈画成**真实大小**。
   *
   * 直径 = 2 × 半径 × 页宽。半径是页内比例 ⇒ 换算回像素必须乘回 `cssW`，
   * 否则放大到 200% 时光圈还是原大小，用户量着圆圈擦会把字擦掉更多。
   */
  private sizeEraserCursor(ring: HTMLElement): void {
    const tol = this.opts.eraserTol ?? 0.02;
    const d = Math.max(6, tol * this.cssW * 2);
    ring.style.width = `${d.toFixed(1)}px`;
    ring.style.height = `${d.toFixed(1)}px`;
  }

  /** 跟着指针移动圆圈（client 坐标 → 页盒内的 CSS 像素）。 */
  private moveEraserCursor(clientX: number, clientY: number): void {
    const ring = this.eraserCursor;
    if (!ring) return;
    const r = this.pageEl.getBoundingClientRect();
    const d = parseFloat(ring.style.width) || 0;
    // 减半个直径 = 让圆圈**以指针为圆心**，而不是左上角对着指针。
    ring.style.left = `${(clientX - r.left - d / 2).toFixed(1)}px`;
    ring.style.top = `${(clientY - r.top - d / 2).toFixed(1)}px`;
    ring.hidden = false;
  }


  resize(): void {
    if (this.disposed) return;
    const rect = this.pageEl.getBoundingClientRect();
    const w = Math.max(1, Math.round(rect.width));
    const h = Math.max(1, Math.round(rect.height));
    const dpr = window.devicePixelRatio || 1;
    this.cssW = w;
    this.cssH = h;
    // 顶点数 = CSS 尺寸 × DPR（否则高分屏发虚）。
    this.canvas.width = Math.max(1, Math.round(w * dpr));
    this.canvas.height = Math.max(1, Math.round(h * dpr));
    // 批 6-④：圆圈直径按页宽算 ⇒ 页盒一变（缩放/换窗口大小）必须重算，
    // 否则放大到 200% 之后光标还是原大小，用户照圆圈边擦会把字擦掉更多。
    if (this.eraserCursor) this.sizeEraserCursor(this.eraserCursor);
    this.redraw();
  }

  /** 从 store 的缓存**整页重绘**（不清空之外的任何状态；调用方保证已 load）。 */
  redraw(): void {
    if (this.disposed) return;
    const dpr = window.devicePixelRatio || 1;
    this.ctx.setTransform(1, 0, 0, 1, 0, 0);
    this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.ctx.lineJoin = 'round';
    this.ctx.lineCap = 'round';
    const page = this.store.cached(this.page);
    if (page) {
      for (const s of page.strokes) this.drawStroke(s);
      // 重开文档时**回显已存的套索**（实线描边）—— 圈过的形状必须看得见，
      // 否则用户会以为"圈子没存住"（而磁盘上其实有）。
      // 批 6-③：但「显示圈选」关掉时不画（这就是这个键的全部意义）。
      if (this.showRegions) {
        for (const l of page.lassos) this.drawLassoShape(l.polygon);
      }
    }
    if (this.live) {
      this.drawStroke(this.live);
      // 整页重画之后，`live` 的所有点都已经在画布上了 ⇒ 增量游标归位。
      this.drawnUpTo = this.live.points.length;
    }
  }

  /**
   * **增量绘制**：只把 `live` 里新到的顶点与它前面那一段画上去（不清屏、不动旧笔迹）。
   *
   * ── 为什么非要有它（2026-11-14 批 4 · 实测驱动）─────────────────────────
   * 原来每次 `pointermove` 都走 `redraw()` —— 清屏 + 把整页**所有**笔迹重画一遍。
   * headless 实测（1000×1400 画布、一帧预算 16.7 ms）：
   *   页面上 0 条 6.95 ms / 30 条 15.30 ms / **60 条 26.00 ms** / 100 条 **41.91 ms**
   * ⇒ 一页写到三四十笔时，写字就已经开始发涩了（与压感无关，是既有问题）。
   * 换成本方法后：**0.002 ms/段，且与页面上已有多少笔迹完全无关**。
   *
   * ── 为什么不能"只重画这一段"之外的更聪明做法 ──────────────────────────
   * 笔迹是连续的折线，新的一段必须接着上一段画（否则接缝处会断开）；
   * 而擦除/撤销/缩放/换页本来就会改变整页内容 ⇒ 那些仍走 `redraw()`。
   */
  private extendLive(): void {
    if (this.disposed || !this.live) return;
    const pts = this.live.points;
    // `drawnUpTo` 是"画布上已经画到第几个顶点"。新段的起点是它前一个顶点。
    let start = this.drawnUpTo - 1;
    if (start < 0) start = 0;
    if (pts.length <= start + 1) return;
    this.ctx.lineJoin = 'round';
    this.ctx.lineCap = 'round';
    this.drawStrokeRange(this.live, start, pts.length);
    this.drawnUpTo = pts.length;
  }

  /**
   * 画一条圈选痕迹（实线、淡紫）。
   *
   * ── 2026-11-18 起只有一个样式 ────────────────────────────────────────────
   * 以前有 `live` 参数（正在圈的预览用蓝色虚线）。书内不再能拖圈 ⇒ 预览这一态
   * 不存在了，痕迹**只有**"已存下来的"这一种样子。
   */
  private drawLassoShape(poly: [number, number][]): void {
    if (poly.length < 2) return;
    this.ctx.save();
    this.ctx.strokeStyle = '#7c3aed';
    this.ctx.lineWidth = 1.2;
    this.ctx.beginPath();
    for (let i = 0; i < poly.length; i += 1) {
      const [x, y] = poly[i];
      const px = x * this.cssW;
      const py = y * this.cssH;
      if (i === 0) this.ctx.moveTo(px, py);
      else this.ctx.lineTo(px, py);
    }
    const [x0, y0] = poly[0];
    this.ctx.lineTo(x0 * this.cssW, y0 * this.cssH);
    this.ctx.stroke();
    this.ctx.restore();
  }

  /**
   * 把页内比例笔宽换算成这一笔实际画出来的 CSS px 宽度。
   *
   * 三件事叠在一起：工具（荧光笔要宽）、压力（粗细变化）、页宽（比例坐标）。
   */
  private strokeWidthPx(s: Stroke, pressure?: number): number {
    const base = Math.max(0.5, s.width * this.cssW);
    if (s.tool === 'marker') {
      // 荧光笔：不打压感（真实荧光笔的笔头滚轮不感知压力，硬加只会让重点时粗时细）。
      return Math.max(0.5, base * MARKER_WIDTH_SCALE);
    }
    if (pressure === undefined) return base;
    // 缺压力数据时 `drawStroke` 不会走到这里；有数据时按区间线性映射。
    const p = Math.min(1, Math.max(0, pressure));
    const scale = PRESSURE_MIN_SCALE + (PRESSURE_MAX_SCALE - PRESSURE_MIN_SCALE) * p;
    return Math.max(0.5, base * scale);
  }

  /** 整条笔迹（`redraw` 用）。 */
  private drawStroke(s: Stroke): void {
    this.drawStrokeRange(s, 0, s.points.length);
  }

  /**
   * 画一条笔迹从下标 `from` 到 `to` 的部分。
   *
   * ── 两条路，按"有没有真实压力数据"分 ────────────────────────────────────
   *  · **没有压力**（老笔迹、鼠标、触摸板）：一条 path 一次 `stroke()` —— 这是最快
   *    的画法，也是 2026-11-14 之前的画法，**粗细与从前逐像素一致**。
   *  · **有压力**：逐段画（每段一个 `lineWidth`）。canvas 的 `lineWidth` 只对
   *    **后续**的 `stroke()` 生效，一条 path 上画不出渐变粗细 —— 想要压力感只能
   *    一段一段来。实测一段 0.002 ms，600 点的笔 = 1.2 ms，可接受。
   */
  private drawStrokeRange(s: Stroke, from: number, to: number): void {
    const n = s.points.length;
    if (n === 0 || to <= from) return;
    if (from >= n) return;
    const end = Math.min(to, n);
    this.ctx.save();
    this.ctx.strokeStyle = s.color;
    this.ctx.fillStyle = s.color;
    if (s.tool === 'marker') this.ctx.globalAlpha = MARKER_ALPHA;

    const hasPressure = !!s.pressures && s.pressures.length === n;
    if (!hasPressure) {
      this.ctx.lineWidth = this.strokeWidthPx(s);
      if (n === 1 || from === 0 && end === 1) {
        const [x, y] = s.points[0];
        const w = this.ctx.lineWidth;
        this.ctx.beginPath();
        this.ctx.arc(x * this.cssW, y * this.cssH, w / 2, 0, Math.PI * 2);
        this.ctx.fill();
        this.ctx.restore();
        return;
      }
      this.ctx.beginPath();
      for (let i = from; i < end; i += 1) {
        const [x, y] = s.points[i];
        const px = x * this.cssW;
        const py = y * this.cssH;
        if (i === from) this.ctx.moveTo(px, py);
        else this.ctx.lineTo(px, py);
      }
      this.ctx.stroke();
      this.ctx.restore();
      return;
    }

    // 有压力：逐段画。单点仍然画一个圆（否则刚落笔的那一下看不见）。
    if (n === 1) {
      const w = this.strokeWidthPx(s, s.pressures![0]);
      const [x, y] = s.points[0];
      this.ctx.beginPath();
      this.ctx.arc(x * this.cssW, y * this.cssH, w / 2, 0, Math.PI * 2);
      this.ctx.fill();
      this.ctx.restore();
      return;
    }
    const startSeg = Math.max(1, from === 0 ? 1 : from);
    for (let i = startSeg; i < end; i += 1) {
      const [x0, y0] = s.points[i - 1];
      const [x1, y1] = s.points[i];
      // 用**两端压力的平均**给这一段定宽：取起点那端会让"提笔变细"慢半段。
      const w = this.strokeWidthPx(s, (s.pressures![i - 1] + s.pressures![i]) / 2);
      this.ctx.lineWidth = w;
      this.ctx.beginPath();
      this.ctx.moveTo(x0 * this.cssW, y0 * this.cssH);
      this.ctx.lineTo(x1 * this.cssW, y1 * this.cssH);
      this.ctx.stroke();
    }
    this.ctx.restore();
  }

  /** 屏幕坐标 → 页内比例（钳到 [0,1]，避免溢出的浮点把笔迹甩到页外）。 */
  private norm(e: { clientX: number; clientY: number }): [number, number] {    const r = this.pageEl.getBoundingClientRect();
    const w = r.width || 1;
    const h = r.height || 1;
    const x = Math.min(1, Math.max(0, (e.clientX - r.left) / w));
    const y = Math.min(1, Math.max(0, (e.clientY - r.top) / h));
    return [x, y];
  }

  private onPointerDown(e: PointerEvent): void {
    if (this.disposed) return;
    // ── T28 · 手势区分（T23 P0#1）──────────────────────────────────────────
    // ① **多指只认主指针**。本层的单槽状态见 `activePointerId` 的注释 ——
    //    非主指针的 down 一旦放进来，就会重建 `live` 并污染 `lastScreen`。
    // ⚠ 必须放在**最前面**。
    if (!e.isPrimary) return;
    // ② 笔/橡皮/荧光笔模式**忽略 touch**（手掌误触即画线 / 即擦除）。见常量注释里的取舍。
    if (REJECT_TOUCH_IN_DRAW_MODES && this.mode !== 'view' && e.pointerType === 'touch') return;
    // ③ 记下归属：此后只有这个 pointerId 的 move/up 才会被处理。
    this.activePointerId = e.pointerId;
    if (this.mode === 'view') {
      // view 模式**完全**不处理指针（本层是 pointer-events:none，其实也到不了这里）。
      // 痕迹的点击由阅读页的 document click + `hitRegionAt` 承担 —— 那样才能在
      // 「画布不吃事件」的前提下既穿透又点得中。
      return;
    }
    e.preventDefault();
    try {
      this.canvas.setPointerCapture(e.pointerId);
    } catch {
      /* 某些合成事件没有可捕获的 pointerId —— 不影响后续 move/up */
    }
    if (this.mode === 'pen' || this.mode === 'marker') {
      const p = this.norm(e);
      this.lastScreen = [e.clientX, e.clientY];
      const tool: InkToolSaved = this.mode === 'marker' ? 'marker' : 'pen';
      this.live = {
        id: 'live',
        tool,
        color: this.opts.color ?? (tool === 'marker' ? '#fbbf24' : '#111827'),
        width: this.opts.width ?? 0.004,
        points: [p],
        // 逐点对齐的压力（`pen` 与 `marker` 都收；`marker` 渲染侧不消费）。
        pressures: [this.pressureOf(e)],
      };
      this.drawnUpTo = 0;
      this.redraw();
    } else {
      // 批 6-④：按下的那一下先把圆圈挪到位，再擦 —— 否则第一下擦的地方
      // 与圆圈显示的位置差半个屏幕高度的概率不大，但差一截很常见（圆圈还停在上一处）。
      this.moveEraserCursor(e.clientX, e.clientY);
      void this.eraseAt(e.clientX, e.clientY);
    }
  }

  /**
   * 按**屏幕坐标**查这一下点没点中某个圈（批 6-③）。
   *
   * ── 为什么要有它（master 报「固定的圈选既无法再次打开也无法删除和选择」）──
   * 画布在查看态是 `pointer-events: none`（**故意的**：不挡文字选择与滚动）
   * ⇒ `pointerdown` 一次都到不了本层。所以由 Reader 在**文档根**上听 `click`，
   * 先按页盒矩形找出命中的页、再交给那一页的层调这个方法。
   * 「不挡穿透」与「能点中」这两件本来互斥的事，靠"画布不吃事件、但保留几何查询
   * 能力"同时成立。
   *
   * @returns 命中的圈；没命中返回 `null`（调用方据此决定当没事发生）。
   */
  public hitRegionAt(clientX: number, clientY: number): Lasso | null {
    if (this.disposed) return null;
    // 批 6-③：关掉「显示圈选」时**连点也点不到** —— 屏幕上没有圈，却点出
    // 「打开/删除」菜单，比不隐藏更让人摸不着头脑（master 拍板「2、对」）。
    if (!this.showRegions) return null;
    return this.pickRegionAtPoint(clientX, clientY);
  }

  private pickRegionAtPoint(clientX: number, clientY: number): Lasso | null {
    const lassos = this.store.lassos(this.page);
    if (lassos.length === 0) return null;
    const [px, py] = this.norm({ clientX, clientY });
    // ⚠ 折算公式在 `hit.ts::tapTolerance`（**唯一**实现，自检探针也调它）——
    //   两处各写一份的话，分叉的症状是"点得中/点不中"这种看不出原因的差异。
    const tol = tapTolerance(
      this.cssW,
      this.cssH,
      this.opts.width ?? 0.004,
      TAP_TOL_CSS,
    );
    return pickLassoAt(lassos, px, py, tol);
  }

  /**
   * 取这次采样的压力（0..1）。
   *
   * ── 为什么鼠标/触摸板要固定给 0.5 而不是 0 或 1 ──────────────────────────
   * `PointerEvent.pressure` 对**不支持的设备**的标准值是：按下 0.5、抬起 0。
   * 0.5 正好落在 `PRESSURE_MIN_SCALE..MAX_SCALE` 的中点（映射回 1.0 倍）
   * ⇒ 鼠标画出来的线条粗细与 2026-11-14 之前**逐像素一致**。
   * 若给 0（最细）或 1（最粗），所有鼠标用户都会觉得"笔坏了"。
   *
   * ⚠ `pointerup` 那一帧的 `pressure` 恒为 0（规范如此），所以抬手补点时会用
   *   上一个点的压力兜底 —— 否则每一笔的末尾都会缩成一个尖。
   */
  private pressureOf(e: PointerEvent): number {
    const p = typeof e.pressure === 'number' ? e.pressure : 0;
    // 0 在规范里既表示"抬起了"也表示"设备不支持"；这里统一当"没有新信息"。
    if (!(p > 0)) return this.lastPressure;
    return Math.min(1, Math.max(0.01, p));
  }

  private onPointerMove(e: PointerEvent): void {
    if (this.mode === 'view' || this.disposed) return;
    // T28：只处理**归属指针**的 move —— 别的指头动一下不得写进这一笔（跨指污染）。
    if (e.pointerId !== this.activePointerId) return;
    if (this.mode === 'eraser') {
      // 批 6-④：拖的时候把圆圈跟着挪（`pointerdown` 那一下也要挪，
      // 否则第一下擦的位置和圆圈显示的位置对不上）。
      this.moveEraserCursor(e.clientX, e.clientY);
      void this.eraseAt(e.clientX, e.clientY);
      return;
    }
    if (!this.live) return;
    e.preventDefault();
    // ★ 手写笔 240Hz vs WebView 60Hz：不取合并事件会丢 3/4 采样点。
    const coalesced = typeof e.getCoalescedEvents === 'function' ? e.getCoalescedEvents() : [];
    const list = coalesced.length > 0 ? coalesced : [e];
    for (const ce of list) {
      this.pushPoint(ce.clientX, ce.clientY, this.pressureOf(ce));
    }
    // ★ 增量绘制：只画新到的那一小段（不是整页重画）。
    //   实测：整页重画在 60 条笔迹时 26 ms/次（超一帧预算），增量 0.002 ms/段且与条数无关。
    this.extendLive();
  }

  private onPointerUp(e: PointerEvent): void {
    if (this.disposed) return;
    // T28：只有**归属指针**抬手才终结当前手势 —— 否则另一根手指先抬起就会把
    // 这一笔画"提前收尾"（落盘一条不完整的轨迹），而真正的那根抬手时已无 `live` 可收。
    // ⚠ `pointercancel` 是同一个 pointerId ⇒ 仍会进来（`e.type` 的排除在下面）。
    if (e.pointerId !== this.activePointerId) return;
    this.activePointerId = null;
    if ((this.mode !== 'pen' && this.mode !== 'marker') || !this.live) return;
    // 收尾前把合并事件里剩下的点补进来（抬起这一帧可能还有采样）。
    const coalesced = typeof e.getCoalescedEvents === 'function' ? e.getCoalescedEvents() : [];
    const list = coalesced.length > 0 ? coalesced : [e];
    for (const ce of list) this.pushPoint(ce.clientX, ce.clientY, this.pressureOf(ce));

    const stroke = this.live;
    this.live = null;
    this.lastScreen = null;
    this.drawnUpTo = 0;
    if (stroke.points.length === 0) {
      this.redraw();
      return;
    }
    const points = stroke.points;
    void this.store
      .addStroke(this.page, points, {
        color: stroke.color,
        width: stroke.width,
        tool: stroke.tool,
        pressures: stroke.pressures,
      })
      .then(() => {
        this.opts.onChanged?.();
        this.redraw();
      })
      .catch((err) => {
        console.warn(`[ui:ink] 第 ${this.page} 页笔迹落盘失败：${String(err)}`);
        this.redraw();
      });
  }

  /** 距离抽稀后再记一个点（阈值 ~2px 屏幕）。`pressure` 与点**等长**地记进 `pressures`。 */
  private pushPoint(clientX: number, clientY: number, pressure?: number): void {
    if (!this.live) return;
    if (this.lastScreen) {
      const dx = clientX - this.lastScreen[0];
      const dy = clientY - this.lastScreen[1];
      if (Math.hypot(dx, dy) < THIN_PX) return;
    }
    const p = pressure !== undefined ? pressure : this.lastPressure;
    this.lastPressure = p;
    this.lastScreen = [clientX, clientY];
    this.live.points.push(this.norm({ clientX, clientY }));
    // ⚠ 压力必须与 points **同时 push** —— 分两处 push 迟早错位一格，
    //   而错位的症状只是"这一笔粗细怪怪的"，看不出原因。
    if (!this.live.pressures) this.live.pressures = [];
    this.live.pressures.push(p);
  }

  private async eraseAt(clientX: number, clientY: number): Promise<void> {
    const p = this.norm({ clientX, clientY });
    const tol = this.opts.eraserTol ?? 0.02;
    try {
      const res = await this.store.eraseAt(this.page, p[0], p[1], tol);
      // 批 6-④：`eraseAt` 现在返回「有没有变化 / 抹掉几段 / 抹掉几个顶点」，
      // 不再是"被删的那一条"（挖段之后"那一条"这个概念就不存在了）。
      // 只有真有变化才重画 —— 在空白处空擦一下也整页重画，屏幕上什么都看不出，
      // 但用户会觉得"橡皮粘手"。
      if (res.changed) {
        this.redraw();
        this.opts.onChanged?.();
      }
    } catch (err) {
      console.warn(`[ui:ink] 第 ${this.page} 页擦除失败：${String(err)}`);
    }
  }

  /** 这一层属于第几页（批 6-③：Reader 要靠它把"点中的页"反查回层）。 */
  get pageNo(): number {
    return this.page;
  }

  /** 画布元素（只读；Reader 用它算"这一点落在哪一页上"）。 */
  get canvasEl(): HTMLCanvasElement {
    return this.canvas;
  }

  /** 卸载：断观察器、摘监听、移除 canvas。 */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.ro?.disconnect();
    this.canvas.removeEventListener('pointerdown', this.onPointerDown);
    this.canvas.removeEventListener('pointermove', this.onPointerMove);
    this.canvas.removeEventListener('pointerup', this.onPointerUp);
    this.canvas.removeEventListener('pointercancel', this.onPointerUp);
    // 批 6-④：圆圈是挂在页盒里的另一个元素，不摘掉就会留一个孤儿跟着页飘。
    if (this.eraserCursor) {
      this.eraserCursor.remove();
      this.eraserCursor = null;
    }
    this.canvas.remove();
  }
}
