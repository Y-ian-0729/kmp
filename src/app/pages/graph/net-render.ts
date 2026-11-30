// 知识图谱 · 网络渲染器（Canvas 2D + d3 式物理）
//
// 定位：只负责「把一份 {节点, 边} 画成可拖拽的网络」，不碰业务、不碰路由、不碰 Tauri。
//   调用方（`Graph.ts`）负责取数与详情抽屉；本类只上报「用户点了哪个节点」。
//
// 物理取自 d3-force 的算法，数值对标 Obsidian 内置模拟器（解包 obsidian.asar → /sim.js）：
//   forceManyBody(-1e3).distanceMin(30) · forceCollide(60,.5) · forceLink(250)
//   积分 x += (vx *= 0.6) · alphaMin .001 / alphaDecay .0228
// 本图节点半径约 5.5，Obsidian 是 60 ⇒ 距离与强度按同一比例缩小。
//
// ⚠ 三条稳定性纪律（都是踩过的，别删）：
//   ① 弹簧方向必须是 source→target 靠近（写反会指数发散，实测第 7 帧飞到 1e5）；
//   ② 必须有速度上限（极小距离时力会瞬时极大，这是安全阀不是调参）；
//   ③ 向心用「带死区的软边界」，不能用全局 forceCenter（会把图压到中心再靠斥力反弹）。

import type { GraphNode, GraphEdge } from "../Graph";

export interface NetOptions {
  /** 用户点了某个节点（单击）。 */
  onPick?: (id: number) => void;
  /**
   * 用户点了某条"有卡片在背后"的线（目前只有桥卡线）。
   *
   * ★ 2026-11-12 · 指令一百零九（master m08666 第 3 条）：桥卡在图谱上不是点，
   *   而是一条线；点这条线就该把那张卡打开。所以边也要有回调 ——
   *   只给 `cardId`，打开卡片是调用方（`Graph.ts`）的事。
   */
  onPickEdge?: (cardId: number) => void;
  /**
   * 用户点了某条"相似连线"（只有把相似连线打开之后才可能发生）。
   *
   * ★ 2026-11-12 · 指令一百零九（master m08519 原话）：点了这根线先问
   *   「是否探寻 {关键词1} 与 {关键词2} 之间的联系」，确认了才生成卡片。
   *   所以这里只上报两端是谁，弹窗与生成都交给调用方。
   */
  onPickSimilar?: (aId: number, bId: number, sim: number) => void;
}

interface NetNode {
  id: number;
  label: string;
  disp: string;
  /** `term` = 谱系兜底球（没有学科卡的学科才会出现）；`card` = 卡片。 */
  kind: "term" | "card";
  /** 卡片细分（后端 `GraphNode.card_kind`）：`subject` 学科卡 / `single` 单关键词卡 /
   *  `multi` 多关键词卡 / 空串 = 不是卡片（谱系兜底球）。
   *
   *  ★ 2026-11-12 · 指令一百零七：图谱上不再有"名词点"，三种点全是卡片，
   *  所以"点是什么"不能再靠 `kind` 三选一，得看这一个字段。 */
  cardKind: string;
  r: number;
  x: number;
  y: number;
  vx: number;
  vy: number;
  fx: number | null;
  fy: number | null;
  deg: number;
  comp: number;
  node: GraphNode;
}

// 2026-10-21：删掉了 "sib"（同一次圈选的兄弟链）。后端 graph.rs 已不再派生
// `origin='related'` 的边 —— 那条规则把所有圈选卡当成一组兄弟串成长链，
// 于是 16 张材料卡和「MiniMax 订阅套餐」被连在一起（master 报的「完全错误的分类」）。
// 2026-11-12（指令一百零七 / master m07121）：**删掉 "tree"**。
// 名词点从图上撤走后，树内部的枝也不再画 —— 剩下的层级边全是「卡 → 卡」或
// 「学科卡 → 卡」，master m07126 第 3 条要求它们「变成一样的线」，于是统一走 "hier"。
// ★ 2026-11-12 · 指令一百零九（master m08519 / m08666 / m08920）新增两档：
//   "similar" = 同学科两张单关键词卡的"词义很近"，**最细最淡、默认不画**，
//               点了才出现一根，用来问"要不要探寻这两个词的联系"；
//   "bridge"  = 一张已经生成好的桥卡。它不画成点，就画成两端之间这根线
//               （master m08666 第 3 条原话：「桥卡就是图谱上的一种连线」）。
type EdgeKind = "own" | "hier" | "kw" | "dom" | "similar" | "bridge";

interface NetEdge {
  s: NetNode;
  t: NetNode;
  type: EdgeKind;
  /** keyword 边：这两张卡共享的概念（显示在悬停提示里）。 */
  words?: string[];
  /** keyword 边的共享个数 = 权重（越大线越粗）。 */
  weight?: number;
  /** bridge 边代表的那张桥卡的 id —— 点这根线就是要打开它。 */
  cardId?: number;
  /** similar 边的相似度（0~1）。悬停时显示成「相似度 0.71」。 */
  sim?: number;
}

/** 物理常量（与 demo 同一套，已实测稳定）。 */
const P = {
  // ★ 2026-11-18（master m08277）：斥力 -235 → -900。
  //   为什么：master 的原话是「我这边的节点之间互斥力比较小」，量过之后确实如此 ——
  //   Obsidian 的默认斥力是 1000（滑杆 10 下发 r³），我们只有 235，**小 4.25 倍**。
  //   斥力决定"两点在不受弹簧牵制时能推多远"，平衡距离大致按 √斥力 增长
  //   ⇒ 235→900（3.83 倍）在纸面上约等于把间距拉开 1.96 倍。
  //   没有照抄 1000：我们一张图三十几张卡，Obsidian 那个值配的是几百个点，
  //   直接搬会让图散到需要缩得很小才装得下（上一版 demo 就是这么糊成一团的）。
  charge: -900,
  chargeMin2: 24 * 24,
  chargeMax2: 640 * 640,
  // keyword 边比 own/短距更"近"：同概念的卡天然该挨着，
  // 距离给 62、刚度给 0.9 ⇒ 它们会在图上聚成一簇。
  // dom（同一谱系）：给得**松**（dist 110 / str 0.22）：它只是提示"同类"，
  // 不该把不相关的卡硬拽到一起 —— 实测纯学科连边会把图织成毛球，默认关。
  linkDist: { own: 58, hier: 96, kw: 62, dom: 110, similar: 92, bridge: 70 } as Record<EdgeKind, number>,
  linkStr: { own: 0.9, hier: 0.82, kw: 0.9, dom: 0.22, similar: 0.18, bridge: 0.5 } as Record<EdgeKind, number>,
  // ★ 2026-11-18（master m08277）：点间最小空隙 14 → 46。
  //   配合下面"点按连线数变大"（8~22 像素），两个点的中心至少要隔 62~90 像素。
  //   原来 14 配 5 像素的圆，中心只隔 25 像素 —— 这就是"像一把芝麻"的直接原因。
  collide: 46,
  // ★ 2026-11-18（master m08277）：软墙半径 195 → 330。
  //   原来整张图被压在一个直径 390 的圆盘里，28 个点挤在里面怎么调都显密。
  //   放宽到 330 只是"允许图铺得更开"，不等于一定铺开 —— 真铺多开由斥力决定。
  softR: 330,
  boundStr: 0.042,
  velDecay: 0.6,
  alphaDecay: 0.0228,
  alphaMin: 0.001,
  dragAlpha: 0.34,
  vMax: 26,
  // ★ 2026-11-12（master m08203）：新数据进来时，先把力导向**同步算完**再画第一帧。
  //   settleTicks 是迭代上限（从 alpha=0.42 衰减到 alphaMin 约需 262 次，留足余量）；
  //   settleBudgetMs 是时间预算，几千个节点时到点就收手，防止主线程卡住。
  //   两者都是"上限"，先到先停 —— 正常 34 个节点几毫秒就收敛完了。
  settleTicks: 420,
  settleBudgetMs: 90,

  // ★ 2026-11-18（master m08436 问「能不能做节点与不相连的线之间的互斥力」，
  //   m08521 拍板「做，pad16」；m08792 指出"仍然有穿点"后重做）：
  //   把节点从"与它不相连的线"上抬开时留多少空隙 —— **单位是屏幕像素，不是世界坐标**。
  //
  // ── 上一版为什么失败了（m08792 的现象：点还是被线穿过）──
  // 上一版把 16 当**世界坐标**用（`need = nd.r + 16`），而画点用的是
  // `nd.r / Math.sqrt(scale)` —— 也就是说屏幕上的圆被放大了 1/√scale 倍
  // （本图 scale≈0.47 ⇒ 放大 1.46 倍），线距却被压了 scale 倍。
  // 结果：世界里留了 16px 余量，屏幕上一算其实是 **−3px**（线明明还在圆里）。
  // 探针量的也是世界坐标，于是"探针显示 0 穿点、眼睛看到还在穿"。
  // ⇒ 一切长度都必须先折算到屏幕空间再比。
  //
  // ── 为什么是"梯度"而不是一个固定值 ──
  // 这张图里「物理科学」有 18 根线呈放射状，夹在射线之间的点光靠一次推是出不去的
  // （推出去就撞上旁边那根线，两根线越挤它越没地方站）。实测单值 pad：
  //   pad 10 → 默认口径清干净，但全开还剩 1 处 −1.8px，加多少趟都消不掉
  //   pad 12 / 14 / 16 单值 → 各有 1~2 处消不掉（推太大反而把点推进别的线）
  // 改成"每趟换一个更大的目标，从 8 一路撑到 16"，点就被一点一点挤出去了：
  //   默认口径（48 条可见线）：穿点 4 → **0**，离线最近 7.9px
  //   全开口径（66 条可见线）：穿点 7 → **0**，离线最近 1.7px
  // 终点 16 就是 master 拍的那个数 —— 只是不再一次性要求它，而是分五步走到。
  edgePadRamp: [8, 10, 12, 14, 16],
  /**
   * 整个梯度最多重跑几遍（见 `pushOffEdges()` 里的说明）。
   *
   * 为什么需要重跑：抬开会把包围盒撑大 ⇒ `fitView` 把 scale 压小 ⇒
   * 同样"16 屏幕像素"对应更大的世界距离。推的过程中尺子在变，
   * 最后一遍用的已经不是最终那把尺子。实测真机上默认口径 0 穿点、
   * 打开「相似连线」后还差 −4.78px。外套几轮、每轮用最新尺子，才真的清零。
   * 4 是上限（大多数情况第 2 轮就 `still === 0` 退出了）。
   */
  edgePushOuter: 4,
  /** 抬开的最大轮数（每趟内部）。实测 40 轮内必收敛（每轮 0.3~0.9ms）。 */
  edgePushRounds: 40,
  /** 每轮把推力乘掉这么多。**必须递减** —— 固定力度推到第 51 轮还有 9 个点解决不掉。 */
  edgePushDecay: 0.88,
  /** 第一轮用多大比例的"整段挪到位"。0.9 略小于 1，是为了别一下弹过头。 */
  edgePushStart: 0.9,
  /** 点与点之间要留的屏幕间隙（抬开会把点挤到邻居身上，收尾要补回来）。 */
  edgeGapPx: 8,
};

interface Theme {
  accent: string;
  accentInk: string;
  accentLight: string;
  warn: string;
  warnInk: string;
  warnLight: string;
  /** 多关键词卡专用紫色（master m07126 第 4 条：要和单关键词卡区分开）。 */
  multi: string;
  multiInk: string;
  multiLight: string;
  text: string;
  muted: string;
  canvasBg: string;
}

function readTheme(): Theme {
  const cs = getComputedStyle(document.documentElement);
  const g = (n: string, d: string) => cs.getPropertyValue(n).trim() || d;
  return {
    accent: g("--color-accent", "#0fa6a4"),
    accentInk: g("--color-accent-ink", "#0f766e"),
    accentLight: g("--color-accent-light", "#2dd4bf"),
    warn: g("--color-warn", "#f59e0b"),
    warnInk: g("--color-warn-ink", "#b45309"),
    warnLight: "#fbbf24",
    multi: g("--color-multi", "#8b5cf6"),
    multiInk: g("--color-multi-ink", "#6d28d9"),
    multiLight: g("--color-multi-light", "#a78bfa"),
    text: g("--color-text", "#1e293b"),
    muted: g("--color-text-muted", "#5f6b80"),
    canvasBg: g("--color-bg", "#f3f7f7"),
  };
}

/** #rrggbb → rgba()，用于按透明度取色。 */
function rgba(hex: string, a: number): string {
  const h = hex.replace("#", "");
  const n = h.length === 3 ? h.split("").map((c) => c + c).join("") : h;
  const r = parseInt(n.slice(0, 2), 16);
  const g = parseInt(n.slice(2, 4), 16);
  const b = parseInt(n.slice(4, 6), 16);
  return `rgba(${r},${g},${b},${a})`;
}

export class GraphNetwork {
  private host: HTMLElement;
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private emptyEl: HTMLElement | null = null;
  private opts: NetOptions;
  private theme: Theme;

  private nodes: NetNode[] = [];
  private edges: NetEdge[] = [];
  private byId = new Map<number, NetNode>();
  private detailOf = new Map<number, GraphNode>();

  private alpha = 0;
  private alphaTarget = 0;
  private raf = 0;
  private W = 0;
  private H = 0;
  private dpr = 1;
  private scale = 1;
  private panX = 0;
  private panY = 0;
  private hoverId: number | null = null;
  private focusId: number | null = null;
  private drag: NetNode | null = null;
  private panning = false;
  private lastX = 0;
  private lastY = 0;
  private downX = 0;
  private downY = 0;
  private moved = false;
  private ro: ResizeObserver | null = null;
  private jig = 1;
  private coreLabel = new Set<number>();
  private showAll = false;
  /** 归属层（谱系节点 → 卡片）默认关：它只说明「属于哪一类」，不是概念关系。 */
  private showOwn = false;
  /**
   * 相似连线开关，默认关（master m08519 原话「这根线是最细的，且默认不显示，
   * 但是要有一个按钮可以让其显示」）。
   *
   * 为什么默认不显示：它表达的是"词义相近"这种**候选**关系，不是用户确认过的
   * 语义关系；一打开就是满屏淡虚线，反而把真正的关键词线淹掉。
   */
  private showSimilar = false;
  /** 当前悬停的 keyword 边（用于显示「因为 XX」）。 */
  private hoverEdge: { e: NetEdge; x: number; y: number } | null = null;
  /**
   * 按下时压住的那条"有卡片在背后"的线。
   *
   * ★ 2026-11-12 · 指令一百零九：桥卡不是点、是一根线，所以"点开桥卡"这件事
   *   只能发生在**抬起**的那一刻（`onUp`）——按下时先记下来，只要中途拖动了
   *   （`moved` 为真）就作废，免得用户想平移画面却把卡片弹出来。
   */
  private downEdge: NetEdge | null = null;
  private dead = false;
  /**
   * 用户是否已经自己操作过视图（缩放/平移/捏合）。
   *
   * ★ 2026-10-22（清单第 5 条）：这个标记决定「散热结束时要不要再适配一次」。
   *   用户在放大看某个谱系时，被自动 fitView 抢回全景会很恼火 ——
   *   只有用户全程没动过手，才允许自动重适配。
   */
  private userMoved = false;
  /**
   * 散热是否已经收尾过一次（保证只自动重适配一次，不会反复抢视图）。
   *
   * 为什么要等散热结束再适配：`seed()` 只是**初排**，之后 `alpha=0.42` 的力导向
   * 会把原本挤在一起的簇推散（斥力 + 软边界），几十帧后节点范围可能比初排大出
   * 一倍以上。初排时算的那次 fitView 是按"还没散开"的范围算的，
   * 散热结束后图就装不下了 —— 这就是「打开图谱只看到中间一部分」的第二个原因。
   */
  private settledOnce = false;

  /**
   * 上一次「适配过视野时」的宽高，用来在尺寸变化时把画面挪到新的中心。
   *
   * ★ 2026-11-12（master m11435 拍板的 G 项）：`resize()` 以前每次都 `fitView(true)`，
   *   于是窗口一抖、侧栏一收，用户刚放大的那一块就被拽回全景。现在只平移半个宽高差。
   */
  private WPrev = 0;
  private HPrev = 0;
  /** 是否已经拿到过"有节点时的尺寸"并适配过一次（只做一次，之后不再自动抢视野）。 */
  private sizedOnce = false;

  /**
   * 抬开线段前后的实测对照（2026-11-18 · 只为验证 pad16 真的起作用）。
   *
   * 为什么要存一份而不是只看现状：抬开是**幂等**的 —— 重跑一次不会再有变化，
   * 所以"现在的 gap 很小"无法区分「本来就是圆的」和「抬了但没抬够」。
   * 存下抬开前的读数，才看得出这一刀到底削掉了多少。
   */
  private gapBefore: ReturnType<GraphNetwork["edgeGapProbe"]> | null = null;

  /**
   * 力导向**停稳之后、抬开之前**的坐标快照（2026-11-18 · master m08792 之后加）。
   *
   * 为什么要有它：抬开是"按屏幕空间重新投影位置"，如果每次都在**上一次抬开的结果**
   * 上再抬一次，反复开关「相似连线」就会一圈一圈把点往外挪（实测会漂 10.9px）。
   * 存一份"没抬过的原始布局"，每次都从它出发重算 ⇒ 同一个视图开关来回切，
   * 结果每次都一样（实验实测漂移 0.000px）。
   *
   * 什么时候作废：数据变了（`setData`）、画布尺寸变了导致重新 `settleNow`、
   * 用户手动拖过节点 —— 这三种都该让下一次抬开基于新布局，所以在这些地方清掉。
   */
  private restPos: Map<number, { x: number; y: number }> | null = null;

  // ── 触摸（平板）状态 ────────────────────────────────
  // 为什么不用「再补一套 touch 监听」：Pointer Events 已经把鼠标/手指/笔统一了。
  // 两套并存时，手指轻点在安卓 WebView 上会**同时**产生 pointer 与合成 mouse 事件
  // （2026-10-20 在小米平板 5 实测：轻点 → pointerdown + mousedown 各一次），
  // 于是 onPick 会被调两次、详情抽屉开两次。所以这里只留 pointer 一套。
  private pointers = new Map<number, { x: number; y: number }>();
  private pinch: { dist: number; scale: number } | null = null;

  constructor(host: HTMLElement, opts: NetOptions = {}) {
    this.host = host;
    this.opts = opts;
    this.theme = readTheme();

    const wrap = document.createElement("div");
    wrap.className = "kmp-net";
    this.canvas = document.createElement("canvas");
    this.canvas.className = "kmp-net__canvas";
    wrap.appendChild(this.canvas);
    host.appendChild(wrap);

    const ctx = this.canvas.getContext("2d");
    if (!ctx) throw new Error("canvas 2d 上下文不可用");
    this.ctx = ctx;

    // 只绑 Pointer 一套（鼠标 / 手指 / 手写笔都走它），理由见字段区的注释。
    this.canvas.addEventListener("pointerdown", this.onDown);
    window.addEventListener("pointermove", this.onMove);
    window.addEventListener("pointerup", this.onUp);
    window.addEventListener("pointercancel", this.onUp);
    this.canvas.addEventListener("wheel", this.onWheel, { passive: false });

    this.ro = new ResizeObserver(() => this.resize());
    this.ro.observe(wrap);

    this.resize();
    // ★ 2026-11-12（G 项）：以前是 `this.loop()` —— 直接开始那台"无论有没有事做
    //   都每帧回调一次"的循环。现在动画循环会自己睡，开局交给 `kick()` 就行
    //   （没有要算的东西时它一帧都不排）。
    this.kick();
  }

  // ── 数据 ────────────────────────────────────────────
  /**
   * 装数据并重排。
   *
   * 会额外补一类 `own` 边：谱系节点 → 属于它的知识节点。
   * 为什么前端还要补：后端 `graph_get` 只为**顶层卡（depth=0）**补「谱系 → 卡」的
   * hierarchy 边；有 parent_id 的追问卡后端不补（它已经有真实父子线兜底）。
   * 补上归属后，切到「谱系归属」时每张卡才都能看到自己属于哪一类。
   * 已存在同对边时跳过，不会画两条。
   */
  setData(nodes: GraphNode[], edges: GraphEdge[]): void {
    this.nodes = [];
    this.edges = [];
    this.byId.clear();
    this.detailOf.clear();

    const list: NetNode[] = [];
    for (const n of nodes) {
      const isCat = n.node_type === "category";
      const ck = n.card_kind ?? "";
      const item: NetNode = {
        id: n.id,
        label: n.title || "（无标题）",
        disp: n.title || "（无标题）",
        kind: isCat ? "term" : "card",
        cardKind: isCat ? "" : ck,
        // ★ 2026-11-12 · 指令一百零七：三种点靠大小也能一眼分开 ——
        //   学科卡最大（7.2，它是这一门的总入口）、多关键词卡次之（5.8，桥卡）、
        //   单关键词卡最小（5.4，最常见）。谱系兜底球 6.2（没有学科卡的学科才出现）。
        r: isCat ? 6.2 : ck === "subject" ? 7.2 : ck === "multi" ? 5.8 : 5.4,
        x: 0,
        y: 0,
        vx: 0,
        vy: 0,
        fx: null,
        fy: null,
        deg: 0,
        comp: -1,
        node: n,
      };
      list.push(item);
      this.byId.set(n.id, item);
      this.detailOf.set(n.id, n);
    }

    const es: NetEdge[] = [];
    for (const e of edges) {
      const s = this.byId.get(e.src);
      const t = this.byId.get(e.dst);
      if (!s || !t || s === t) continue;
      if (e.origin === "keyword") {
        // 唯一表达真实语义的边：两张卡讲了同一个概念。
        // weight = 共享了几个概念（后端算好），越大线越粗。
        es.push({
          s,
          t,
          type: "kw",
          words: [...new Set(e.shared_words ?? [])],
          weight: typeof e.weight === "number" ? e.weight : 1,
        });
        s.deg++;
        t.deg++;
        continue;
      }
      if (e.origin === "domain") {
        // V17：同一 ISCED 谱系的卡（设置里手动打开才有）。语义比 keyword 弱得多，
        // 所以画成**灰色点线**、力也松，只当"同类提示"，不喧宾夺主。
        es.push({
          s,
          t,
          type: "dom",
          words: [...new Set(e.shared_words ?? [])],
          weight: typeof e.weight === "number" ? e.weight : 1,
        });
        s.deg++;
        t.deg++;
        continue;
      }
      if (e.origin === "similar") {
        // ★ 指令一百零九：同学科两张单关键词卡的"词义很近"。
        // 这是**候选**，不是结论 —— 所以最细最淡、默认不画，
        // 也不参与力导向（deg 不加），否则一整片虚线会把布局拽乱。
        es.push({
          s,
          t,
          type: "similar",
          words: [...new Set(e.shared_words ?? [])],
          sim: typeof e.weight === "number" ? e.weight : 0,
        });
        continue;
      }
      if (e.origin === "bridge") {
        // ★ 指令一百零九：一张已经生成好的桥卡，画成两端之间的一根线
        // （master m08666 第 3 条：「桥卡就是图谱上的一种连线，已经有的桥卡
        //   点击那条连线就可以显示」）。桥卡自己不出现在 nodes 里。
        const cid = typeof e.weight === "number" ? e.weight : 0;
        if (!cid) continue;
        es.push({ s, t, type: "bridge", cardId: cid });
        s.deg++;
        t.deg++;
        continue;
      }
      // 其余都按层级/归属画（含谱系节点 → 顶层卡的 hierarchy 边）。
      // 旧数据里可能残留 origin='related'，也走这条：它最多是一条普通细线，
      // 不会再被当成「兄弟」加大力度。
      // ★ 2026-11-12 · 指令一百零七：所有层级边（卡→卡、学科卡→卡）**长得一样**，
      //   这是 master m07126 第 3 条的原话「变成一样的线」。不再有 "tree" 这一档。
      es.push({ s, t, type: "hier" });
      s.deg++;
      t.deg++;
    }
    // 归属：谱系节点 → 它下面的知识节点
    for (const n of nodes) {
      if (n.node_type !== "knowledge" || n.category_id == null) continue;
      // ★ 2026-11-12 · 指令一百零七：卡片现在要么挂学科卡、要么挂上一张卡，
      //   这两种边的后端都已经给了（origin='card'）。下面这段只剩下"兜底"用途 ——
      //   没有学科卡的学科、以及压根爬不到父卡的卡，才补一条到谱系球的 own 边。
      //   已经存在同对边时会被下面的去重跳过，不会画两条。
      const from = this.byId.get(n.category_id);
      const to = this.byId.get(n.id);
      if (!from || !to || from === to) continue;
      if (es.some((e) => (e.s === from && e.t === to) || (e.s === to && e.t === from))) continue;
      es.push({ s: from, t: to, type: "own" });
      from.deg++;
      to.deg++;
    }

    this.nodes = list;
    this.edges = es;
    // 新数据进来 ⇒ 旧布局的基线作废（抬开必须基于这次算出来的新布局重算）
    this.restPos = null;
    this.gapBefore = null;

    // ★ 2026-11-18（master m08277 · 选项 A 第 2 条）：
    //   点的大小改为**按连线数算**，与 Obsidian 同一个思路。
    //
    //   为什么必须等这里才算：`deg` 是在上面遍历 edges 时一条一条累加的，
    //   节点刚构造出来时 deg 全是 0，那时算大小只会得到「所有点一样小」。
    //
    //   公式：`clamp(√(deg+1)×3, 8, 24)` —— 与 Obsidian 的
    //   `clamp(√(weight+1)×3, 8, 30)` 只把上限从 30 收到 24。
    //   为什么收：Obsidian 的图动辄几百个点、世界坐标上千，我们的画布是
    //   910×562 装三十几个点，30 半径的点在屏幕上会互相粘住。
    //
    //   为什么用 √ 不用线性：连线数 1 → 18 差 18 倍。线性会让枢纽大得离谱、
    //   叶子小成一个像素；√ 之后 1 条线是 8、18 条线是 13，主次看得见但不失控。
    //
    //   为什么**不给学科卡/谱系球加下限**（我第一版加过 20，是错的）：
    //   那会让「语言」这种只有 1 条连线的学科卡和「物理科学」的 18 条一样大，
    //   等于把"谁是这个图的主体"这个信息抹掉了 —— 实测截图里三个学科球
    //   一样大，反而看不出结构。学科卡本来就靠青绿色区分，不需要再靠尺寸。
    for (const nd of list) {
      nd.r = Math.max(8, Math.min(24, Math.sqrt(nd.deg + 1) * 3));
    }

    this.computeComponents();
    this.seed();

    // 新数据 = 新布局：把「已自动适配过」和「用户动过视图」两个标记都清掉，
    // 否则刷新/改数据后图会停在上一次的缩放上（而节点位置已经全变了）。
    this.settledOnce = false;
    this.userMoved = false;

    this.alpha = 0.42;
    this.alphaTarget = 0;

    // ★ 2026-11-12（master m08203）：**打开即终态**。
    //
    // 以前的做法是「先画初排的样子，再让力导向慢慢散开，等散热结束才补一次适配」。
    // 实测（真机 9444 埋点）：第一帧 631ms 出现，2227ms 才真正停稳 —— 也就是说
    // 打开图谱后有两秒多，画面在动、比例也没定，用户看到的是「先挤成一团再弹开」。
    //
    // 现在改成：数据一进来，就在**同一帧内**把力导向跑到收敛（同步迭代，不委托给
    // requestAnimationFrame），然后立刻 fitView + draw。用户打开时看到的第一帧
    // 就已经是稳定、完整、装得下的那个样子，中间的变化过程彻底消失。
    //
    // 为什么这样不会卡：迭代次数有上限（settleTicks），还有时间预算（settleBudgetMs），
    // 先到先停。34 个节点实测几毫秒跑完；即使画到几千个节点，也只是这一帧多花几十毫秒，
    // 换来的是「不用等两秒」。
    //
    // ⚠ 收敛后 alpha 会低于 alphaMin，`loop()` 里的 tick() 立刻返回 false，
    //   于是不会再有人反复重排；节点被拖动时才由 onDown 重新把 alpha 提起来。
    this.settleNow();
    this.syncEmpty();
    // ★ 2026-11-12（G 项）：`settleNow()` 撞到时间预算没算完时会把 `alpha` 留着，
    //   指望原来的"永远在跑的循环"接着收尾。现在循环会自己睡，必须显式叫醒它。
    //   已经收敛的情况（绝大多数）alpha 已是 0，这里 kick 一帧也只是空转一次就睡回去。
    this.kick();
  }

  /**
   * 同步把力导向跑到收敛，然后适配视图。
   *
   * ★ 2026-11-12（master m08203）：只在 `setData()` 里调一次，目的是让第一帧就是终态。
   * 与 `loop()` 的关系：`loop()` 仍保留「散热结束补一次适配」的兜底逻辑（用于拖动、
   * 捏合折算等会让 alpha 回升的场合），但正常打开时 alpha 已经降到 alphaMin 以下，
   * 那条分支根本不会触发 —— 也就是说不会出现"先等两秒再适配"。
   */
  private settleNow(): void {
    if (this.nodes.length === 0) return;
    const t0 = typeof performance !== "undefined" ? performance.now() : Date.now();
    const nowMs = () => (typeof performance !== "undefined" ? performance.now() : Date.now());
    let ticks = 0;
    let solved = false;
    while (ticks < P.settleTicks) {
      if (!this.tick()) {
        solved = true;
        break;
      }
      ticks++;
      // 时间预算：每 16 次查一次表，几千个节点也不会把一帧拖成几秒
      if ((ticks & 15) === 0 && nowMs() - t0 > P.settleBudgetMs) break;
    }
    // ★ 2026-11-18（master m08521「做，pad16」）：力算停了之后，把"被不相连的线
    //   穿过去的点"抬开。
    //
    // 为什么必须放在这里、且只在这里：
    //   · 试过放进 tick() 当成一股力（11 组强度）—— 全失败。这股力每轮都被弹簧/
    //     斥力/碰撞冲掉：强度小了不起作用，大到起作用时图已经变形（实测点距中位
    //     从 83px 掉到 62px）。它是"力"，就得跟别的力抢。
    //   · 也试过"抬完再跑 60 轮力" —— 抬好的又退回去 7 个。
    //   ⇒ 抬开必须是**最后一步**：图彻底停稳之后直接改坐标，不再算力。
    //   这和 d3 的 forceCollide 是同一个套路（位置式，不是速度式）。
    if (solved) {
      // ★ 2026-11-18：抬开前先量一次，抬完再量一次，把两次结果挂到实例上
      //   （`__kmpEdgeGap` 读的是抬开后的现状；`__kmpEdgeGapBefore` 是抬开前的）。
      //   没有这两个数就只能靠截图猜，而截图判据已被证明不可靠（见 edgeGapProbe 注释）。
      this.gapBefore = this.edgeGapProbe();
      // ★ 每次都重取基线：这里刚算出一份全新的布局，上一轮抬开留下的基线已作废。
      this.restPos = null;
      this.pushOffEdges();
    }
    this.fitView(true);
    if (!solved) {
      // 没算完（节点太多，撞到时间预算）⇒ **别把 alpha 清零**，
      // 让 loop() 接着把它算完；`settledOnce` 留在 false，收尾时还会再适配一次。
      // 这一条是"宁可多动一下，也不要停在一个半散开的姿势上"。
      this.draw();
      return;
    }
    // 收敛后把残余速度清零，避免第一帧画出来时节点还带着"上一刻的速度"
    for (const nd of this.nodes) {
      nd.vx = 0;
      nd.vy = 0;
    }
    this.alpha = 0;
    this.alphaTarget = 0;
    this.draw();
  }

  /**
   * ★ 2026-11-18（master m08436 问、m08521 拍板「做，pad16」）：
   * 把"被不相连的线穿过去的点"抬到线外。
   *
   * ── 为什么用"直接改坐标"而不是"加一股力" ──
   * 试过把这个排斥力写成 tick() 里的第 ⑦ 步，扫了 11 组强度：轻了毫无作用
   * （线穿点 5→5），重了图已经变形（点距中位 83→62px、连线中位 145→168px）。
   * 原因很朴素 —— 它每轮都要和弹簧、斥力、碰撞抢，抢不过就被冲掉。
   * "直接改坐标"没有第二轮：改完就定格。d3 的 forceCollide 用的也是这一招。
   *
   * ── 为什么只抬"看得见的线" ──
   * 默认 `showOwn = false`、`showSimilar = false`，即 own / similar / bridge
   * 三类线默认不画。若对着看不见的线挪点，用户看到的是"点莫名其妙让开一截"。
   * 实测默认口径（hier + kw + dom 共 48 条）里被穿的点有 2 个，全开才有 5 个。
   *
   * ── 为什么推力必须一轮比一轮小 ──
   * 固定力度推到第 51 轮还有 9 个点解决不掉（会来回弹）。乘 0.88 递减后
   * 60 轮内必收敛，实测累计 0.9~1.2ms。
   */
  /**
   * 按当前节点包围盒算一次"能装下全部节点的缩放"，与 `fitView()` 里那条公式一致。
   *
   * 为什么要单独算而不是直接读 `this.scale`：`settleNow()` 的顺序是
   * `pushOffEdges()` → `fitView(true)`，也就是说抬开的时候 `this.scale` 还是
   * **上一次**适配留下的旧值（甚至可能是拖动后的手动缩放值）。抬开要按屏幕像素
   * 算余量，用错 scale 就等于又回到"世界里够、屏幕上穿"那个老毛病。
   */
  private fitScaleNow(): number {
    if (this.nodes.length === 0) return this.scale;
    let minx = Infinity;
    let maxx = -Infinity;
    let miny = Infinity;
    let maxy = -Infinity;
    for (const n of this.nodes) {
      if (n.x < minx) minx = n.x;
      if (n.x > maxx) maxx = n.x;
      if (n.y < miny) miny = n.y;
      if (n.y > maxy) maxy = n.y;
    }
    const w = Math.max(1, maxx - minx);
    const h = Math.max(1, maxy - miny);
    const pad = Math.min(240, Math.max(40, Math.max(w, h) * 0.08));
    return Math.max(0.08, Math.min(this.W / (w + pad * 2), this.H / (h + pad * 2), 2.1));
  }

  /**
   * 把"与节点不相连的线"从节点身上让开（2026-11-18 · master m08436 问、m08521 拍板、
   * m08792 指出仍穿点后重做）。
   *
   * ── 为什么用"直接改坐标"而不是"加一股力" ──
   * 试过写成 tick() 里的第 ⑦ 步，扫了 11 组强度：轻了毫无作用（线穿点 5→5），
   * 重了图已经变形（点距中位 83→62px、连线中位 145→168px）。原因很朴素 ——
   * 它每轮都要和弹簧、斥力、碰撞抢，抢不过就被冲掉。"直接改坐标"没有第二轮。
   *
   * ── 为什么只抬"看得见的线" ──
   * 默认 `showOwn = false`、`showSimilar = false`，即 own / similar / bridge 默认不画。
   * 对着看不见的线挪点，用户看到的是"点莫名其妙让开一截"。
   *
   * ── 全部换算到**屏幕空间**（这是上一版失败的根本原因）──
   * 画点用 `nd.r / sqrt(scale)`，画线用 `世界坐标 * scale`。所以：
   *   屏幕上半径 = nd.r / sqrt(scale)  （比世界值大 1/√scale 倍，本图约 1.46 倍）
   *   屏幕上线距 = 世界距离 * scale    （被压小 scale 倍，本图约 0.47 倍）
   * 上一版把 `nd.r + 16` 当世界间隙用 ⇒ 屏幕上实际是 −3px（线还在圆里），
   * 而探针也按世界口径量，于是"探针 0 穿点、眼睛看到在穿"。
   *
   * ── 为什么目标间隙要分五趟递增 ──
   * 这张图「物理科学」有 18 根线呈放射状，夹在射线之间的点一次推不出去
   * （推开就撞上旁边那根）。实测单值 pad 无论取 10/12/14/16 都会剩 1~2 处死角；
   * 改成 8→10→12→14→16 逐趟撑开，默认口径穿点 4→0、全开 7→0。
   *
   * ── 为什么每趟都从 `restPos` 恢复 ──
   * 否则反复开关「相似连线」会在上次结果上继续抬，一圈圈往外漂（实测 10.9px）。
   */
  private pushOffEdges(): void {
    const visible = this.edges.filter((e) => {
      if (e.type === "own" && !this.showOwn) return false;
      if (!this.showSimilar && (e.type === "similar" || e.type === "bridge")) return false;
      return true;
    });
    if (visible.length === 0 || this.nodes.length === 0) return;

    // ① 存/取基线：第一趟之前把"没抬过的布局"记下来；之后每次都从它出发
    if (!this.restPos) {
      const snap = new Map<number, { x: number; y: number }>();
      for (const nd of this.nodes) snap.set(nd.id, { x: nd.x, y: nd.y });
      this.restPos = snap;
    }
    for (const nd of this.nodes) {
      const b = this.restPos.get(nd.id);
      if (!b) continue;
      // 被钉住的节点（有 fx/fy）不许动 —— 那是用户亲手摆的位置
      if (nd.fx != null || nd.fy != null) continue;
      nd.x = b.x;
      nd.y = b.y;
    }

    // ② 逐趟抬高目标间隙，每趟内部轮次递减
    //
    // ★ 2026-11-18 实测补的外层（`edgePushOuter`）：**为什么一遍不够**。
    //   每一趟用的 scale 是"那一刻的包围盒"算出来的。点被推开 → 包围盒变大 →
    //   fitView 会把 scale 压小 → 同样 16 屏幕像素对应更大的世界距离。
    //   也就是说"边推边把尺子改小"，最后一遍用的尺子已经不是最终的那把了。
    //   实测（kmp-ui-layout 真机）：默认口径 0 穿点，但打开「相似连线」后
    //   切变量还差 −4.78px —— 就是这把尺子前后不一致造成的。
    //   修法：整个梯度外面再套几轮，每轮都用**最新包围盒**重算尺子，
    //   直到量出来确实没有穿点为止（有上限，绝不会死循环）。
    const n = this.nodes.length;
    for (let outer = 0; outer < P.edgePushOuter; outer++) {
      for (const padS of P.edgePadRamp) {
        const scale = this.fitScaleNow();
        const invSqrt = 1 / Math.sqrt(scale);
        let weight = P.edgePushStart;
        let total = 0;
        for (let round = 0; round < P.edgePushRounds; round++) {
          let hits = 0;
          // 线：把点抬到"屏幕上离线 padS 像素"的位置
          for (const nd of this.nodes) {
            if (nd.fx != null || nd.fy != null) continue;
            const need = (nd.r * invSqrt + padS) / scale;
            for (const e of visible) {
              if (e.s.id === nd.id || e.t.id === nd.id) continue;
              const ax = e.s.x;
              const ay = e.s.y;
              const abx = e.t.x - ax;
              const aby = e.t.y - ay;
              const ab2 = abx * abx + aby * aby || 1e-6;
              let tt = ((nd.x - ax) * abx + (nd.y - ay) * aby) / ab2;
              if (tt < 0) tt = 0;
              else if (tt > 1) tt = 1;
              const dx = nd.x - (ax + abx * tt);
              const dy = nd.y - (ay + aby * tt);
              const d = Math.sqrt(dx * dx + dy * dy);
              if (d >= need) continue;
              // 正好压在中点：没有"离哪边更近"可依，往上抬
              const ux = d >= 1e-6 ? dx / d : 0;
              const uy = d >= 1e-6 ? dy / d : 1;
              const push = (need - d) * weight;
              nd.x += ux * push;
              nd.y += uy * push;
              hits++;
              total++;
            }
          }
          // 点与点：抬开会把点挤到邻居身上，同一轮里一起撑开（屏幕口径）
          let hitNode = 0;
          for (let i = 0; i < n; i++) {
            const a = this.nodes[i];
            for (let j = i + 1; j < n; j++) {
              const b = this.nodes[j];
              const needW = ((a.r + b.r) * invSqrt + P.edgeGapPx) / scale;
              let dx = b.x - a.x;
              let dy = b.y - a.y;
              let d2 = dx * dx + dy * dy;
              if (d2 <= 0) {
                dx = this.jiggle();
                dy = this.jiggle();
                d2 = dx * dx + dy * dy;
              }
              if (d2 >= needW * needW) continue;
              const d = Math.sqrt(d2);
              const half = ((needW - d) / d) * 0.5 * weight;
              const aFree = a.fx == null && a.fy == null;
              const bFree = b.fx == null && b.fy == null;
              if (aFree && bFree) {
                a.x -= dx * half;
                a.y -= dy * half;
                b.x += dx * half;
                b.y += dy * half;
              } else if (aFree) {
                // 对手被钉住 ⇒ 让开两倍，否则永远挤不出去
                a.x -= dx * half * 2;
                a.y -= dy * half * 2;
              } else if (bFree) {
                b.x += dx * half * 2;
                b.y += dy * half * 2;
              }
              hitNode++;
            }
          }
          hits += hitNode;
          if (hits === 0) break;
          weight = Math.max(0.05, weight * P.edgePushDecay);
        }
        // 这一趟已经没有任何冲突 ⇒ 后面更大的目标也不用再试了
        if (total === 0) break;
      }
      // 用最终尺子量一遍：真的没有"线穿点"就收工
      const s2 = this.fitScaleNow();
      const inv2 = 1 / Math.sqrt(s2);
      let still = 0;
      for (const nd of this.nodes) {
        for (const e of visible) {
          if (e.s.id === nd.id || e.t.id === nd.id) continue;
          const ax = e.s.x;
          const ay = e.s.y;
          const abx = e.t.x - ax;
          const aby = e.t.y - ay;
          const ab2 = abx * abx + aby * aby || 1e-6;
          let tt = ((nd.x - ax) * abx + (nd.y - ay) * aby) / ab2;
          if (tt < 0) tt = 0;
          else if (tt > 1) tt = 1;
          const gx = nd.x - (ax + abx * tt);
          const gy = nd.y - (ay + aby * tt);
          if (Math.sqrt(gx * gx + gy * gy) * s2 - nd.r * inv2 < 0) {
            still++;
            break;
          }
        }
      }
      if (still === 0) break;
    }
  }

  /** 清空（切页时用）。 */
  clear(): void {
    this.nodes = [];
    this.edges = [];
    this.byId.clear();
    this.detailOf.clear();
    this.restPos = null;
    this.gapBefore = null;
    this.syncEmpty();
    this.draw();
  }

  /** 高亮某个节点；center=true 时同时把它带到视野中心。 */
  focus(id: number | null, center = true): void {
    this.focusId = id;
    const n = id == null ? null : this.byId.get(id);
    if (n && center) {
      // 用户主动点了某个节点 = 他想看这一个 ⇒ 记成"动过视图"，
      // 免得散热结束时的自动适配把他拉回全景。
      this.userMoved = true;
      this.panX = -n.x * this.scale;
      this.panY = -n.y * this.scale;
    }
    this.draw();
  }

  // ★ 2026-11-12（master m08417）：原来的 `toggleOwn()`（谱系归属开关）已删除。
  //   它对应工具栏那颗已删掉的「谱系归属」按钮。`showOwn` 字段留着但永远是 false ——
  //   `draw()`/`tick()` 里那些 `e.type === "own" && !this.showOwn` 的分支仍然成立，
  //   于是这类线永远不画、也不参与力导向。留着而不是整套删掉，是因为
  //   `setData()` 里还有一段兜底逻辑会为「没有父卡、只能挂谱系球」的卡补 `own` 边；
  //   将来若真出现这种卡，改 `showOwn` 的默认值就能重新让它可见。

  /** 全部标签开关，返回切换后的状态。 */
  toggleAllLabels(): boolean {
    this.showAll = !this.showAll;
    this.draw();
    return this.showAll;
  }

  /**
   * 把缩放与平移恢复成「刚好装下整张图」。
   *
   * 为什么需要它：平板上没有滚轮，捏合缩放一旦放太大或拖到空白处，
   * 用户没法自己找回来（触屏没有双击回中之类的通用手势）。
   * 桌面上也有用 —— 拖散了按一下就能回正。
   */
  resetView(): void {
    this.fitView(true);
    this.draw();
  }

  unmount(): void {
    this.dead = true;
    cancelAnimationFrame(this.raf);
    this.ro?.disconnect();
    this.ro = null;
    this.canvas.removeEventListener("pointerdown", this.onDown);
    this.canvas.removeEventListener("wheel", this.onWheel);
    window.removeEventListener("pointermove", this.onMove);
    window.removeEventListener("pointerup", this.onUp);
    window.removeEventListener("pointercancel", this.onUp);
    this.pointers.clear();
    this.pinch = null;
    this.host.textContent = "";
  }

  // ── 内部 ────────────────────────────────────────────
  private syncEmpty(): void {
    if (this.nodes.length === 0) {
      if (!this.emptyEl) {
        const el = document.createElement("div");
        el.className = "kmp-net__empty";
        el.innerHTML =
          '<div class="kmp-net__empty-title">这里还没有节点</div>' +
          '<div class="kmp-net__empty-desc">去「学习区」圈选一段内容，或者用悬浮球抓一张卡片，' +
          "图谱会自动长出来。</div>";
        this.emptyEl = el;
        this.host.querySelector(".kmp-net")?.appendChild(el);
      }
    } else if (this.emptyEl) {
      this.emptyEl.remove();
      this.emptyEl = null;
    }
  }

  private computeComponents(): void {
    const adj = new Map<number, number[]>();
    for (const n of this.nodes) adj.set(n.id, []);
    for (const e of this.edges) {
      // ★ 指令一百零九：相似线是**候选**，不算"连在一起"。
      //   否则默认不画的那批淡线也会把几个簇并成一个，标签就会挑错人
      //   （这正是指令一百零七修过的那类毛病）。
      if (e.type === "similar") continue;
      adj.get(e.s.id)?.push(e.t.id);
      adj.get(e.t.id)?.push(e.s.id);
    }
    let c = 0;
    for (const n of this.nodes) {
      if (n.comp >= 0) continue;
      n.comp = c;
      const st = [n];
      while (st.length) {
        const u = st.pop();
        if (!u) continue;
        for (const v of adj.get(u.id) ?? []) {
          const vn = this.byId.get(v);
          if (vn && vn.comp < 0) {
            vn.comp = c;
            st.push(vn);
          }
        }
      }
      c++;
    }

    // 每个分量的「核心」= 度数最高；同名节点加序号避免标签完全重叠
    const core = new Map<number, NetNode>();
    const size = new Map<number, number>();
    for (const n of this.nodes) {
      size.set(n.comp, (size.get(n.comp) ?? 0) + 1);
      const cur = core.get(n.comp);
      if (!cur || n.deg > cur.deg) core.set(n.comp, n);
    }
    this.coreLabel.clear();
    // 默认标签规则（master m08147 拍板「乙」）：
    // ① 所有学科卡一律写名字 —— 学科是最高的骨架，绝不能被它下面的卡顶掉；
    // ② 每个连通簇再补一个「连线最多」的点，普通卡的名字也不至于整片消失；
    // ③ 单点簇不补（只有它自己，写了也没信息量）。
    // 起因（m08099）：原来只挑「度数最高」的一个点写名字，平局时按数组顺序挑。
    // 「语言」学科下面只挂着一张「批评」，两者各 1 条线打平，名字就写到了「批评」身上。
    for (const n of this.nodes) {
      if (n.cardKind === "subject") this.coreLabel.add(n.id);
    }
    core.forEach((n, k) => {
      if ((size.get(k) ?? 0) > 1) this.coreLabel.add(n.id);
    });

    const seen = new Map<string, number>();
    for (const n of this.nodes) {
      const k = seen.get(n.label) ?? 0;
      seen.set(n.label, k + 1);
      n.disp = k === 0 ? n.label : `${n.label} ${k + 1}`;
    }
  }

  /**
   * 初排：先按连通簇打包（黄金角螺旋 + 碰撞检测），簇内按 BFS 分层径向。
   * 为什么不用力导向做初排：42 个节点也要几百帧才收敛，低帧率环境永远等不到；
   * 而且每次打开位置都不同，认不出结构。力只负责后续微调与拖拽弹性。
   */
  private seed(): void {
    const groups = new Map<number, NetNode[]>();
    for (const n of this.nodes) {
      if (!groups.has(n.comp)) groups.set(n.comp, []);
      groups.get(n.comp)?.push(n);
    }
    const list = [...groups.values()].sort((a, b) => b.length - a.length);

    const placed: { x: number; y: number; R: number; g: NetNode[] }[] = [];
    list.forEach((g, i) => {
      const R = 34 + 12.5 * Math.sqrt(g.length);
      let px = 0;
      let py = 0;
      if (i > 0) {
        let ok = false;
        let t = 0;
        while (!ok && t < 700) {
          const ang = i * 2.39996 + t * 0.37;
          const rad = 26 + 26 * Math.sqrt(i) + t * 6.5;
          px = Math.cos(ang) * rad;
          py = Math.sin(ang) * rad;
          ok = placed.every((p) => Math.hypot(p.x - px, p.y - py) > p.R + R + 24);
          t++;
        }
      }
      placed.push({ x: px, y: py, R, g });
    });

    const adj = new Map<number, number[]>();
    for (const n of this.nodes) adj.set(n.id, []);
    for (const e of this.edges) {
      if (e.type === "own") continue;   // 归属不参与结构分层
      adj.get(e.s.id)?.push(e.t.id);
      adj.get(e.t.id)?.push(e.s.id);
    }

    for (const p of placed) {
      const root = p.g.reduce((a, b) => (b.deg > a.deg ? b : a), p.g[0]);
      const depth = new Map<number, number>([[root.id, 0]]);
      const q: NetNode[] = [root];
      while (q.length) {
        const u = q.shift();
        if (!u) continue;
        for (const v of adj.get(u.id) ?? []) {
          const vn = this.byId.get(v);
          if (vn && !depth.has(v)) {
            depth.set(v, (depth.get(u.id) ?? 0) + 1);
            q.push(vn);
          }
        }
      }
      const layers = new Map<number, NetNode[]>();
      for (const n of p.g) {
        const d = depth.get(n.id) ?? 0;
        if (!layers.has(d)) layers.set(d, []);
        layers.get(d)?.push(n);
      }
      for (const [d, arr] of layers) {
        arr.forEach((n, k) => {
          if (d === 0 && arr.length === 1) {
            n.x = p.x;
            n.y = p.y;
            return;
          }
          const ring = d === 0 ? 0 : 24 + 40 * d;
          const a = (k / Math.max(1, arr.length)) * Math.PI * 2 + d * 0.72;
          n.x = p.x + Math.cos(a) * ring;
          n.y = p.y + Math.sin(a) * ring;
        });
      }
    }

    this.fitView(true);
    // 数据一进来看的就是"装得下"的全景 ⇒ 往后尺寸变化不该再抢视野（G 项）。
    this.sizedOnce = true;
  }

  private resize(): void {
    const box = this.host.querySelector<HTMLElement>(".kmp-net");
    if (!box) return;
    const rect = box.getBoundingClientRect();
    this.dpr = Math.min(window.devicePixelRatio || 1, 2);
    this.W = Math.max(1, Math.round(rect.width));
    this.H = Math.max(1, Math.round(rect.height));
    this.canvas.width = this.W * this.dpr;
    this.canvas.height = this.H * this.dpr;
    this.canvas.style.width = `${this.W}px`;
    this.canvas.style.height = `${this.H}px`;
    this.ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    // ★ 2026-11-12（master m11435 拍板的 G 项）：**尺寸变化不再抢视野**。
    //
    // 以前这里无条件 `fitView(true)` —— 而 `ResizeObserver` 观察的是画布外壳，
    // 侧边栏折叠、窗口拖一下、甚至打开开发者工具都会触发。用户刚把某一块放大看清，
    // 手一抖窗口宽度变了，视野就被拽回全景，缩放白费。
    //
    // 现在只做两件事：把旧中心的画面尽量留在新中心（平移半个宽高差），
    // 以及**在还没有任何用户视角时**适配一次。
    const changed = this.W !== this.WPrev || this.H !== this.HPrev;
    const firstSized = !this.sizedOnce && this.nodes.length > 0 && !this.userMoved;
    if (!firstSized && changed && !this.userMoved && this.nodes.length > 0) {
      this.panX += (this.W - this.WPrev) / 2;
      this.panY += (this.H - this.HPrev) / 2;
    }
    this.WPrev = this.W;
    this.HPrev = this.H;
    if (firstSized) {
      this.sizedOnce = true;
      this.fitView(true);
    }
    this.draw();
  }

  /**
   * 把整张图缩放到「刚好装得下」。
   *
   * ★ 2026-10-22（master 清单第 5 条）：两处改动，解决"打开图谱只看到中间一坨、
   *   边缘谱系在画布外"。
   *
   * ① **缩放下限从 0.26 降到 0.08**。
   *    旧值 `Math.max(0.26, ...)` 的意思是"再小也不缩到 0.26 以下"。当节点铺开的范围
   *    比画布大 4 倍以上时（卡片一多必然如此），这个下限会**否决**适配计算结果 ——
   *    于是 fitView 算出的 s 被抬到 0.26，画面又溢出画布，看起来就是"没适配"。
   *    0.08 是同类工具常用的下限（再小文字成一条线，不如让用户自己放大）。
   *    滚轮缩放的硬下限本来就允许到 0.16（见 onWheel 的 clamp），这里放宽到 0.08
   *    与它不冲突：fitView 只自动摆一次，用户一旦手动缩放就掌握主动。
   *
   * ② **内边距从固定的 ±200 改成按内容规模的相对值**。
   *    固定 200 在 10 个节点的小图上等于凭空多留一大圈；在几千个节点的大图上又小到
   *    可以忽略。改成 `内容尺寸 × 0.08` 并夹在 [40, 240]：小图不空、大图不贴边。
   *
   * ⚠ 这里只算 scale/pan，不 draw —— 调用方自己决定何时重绘（seed 里连调，松手时也要）。
   */
  private fitView(force = false): void {
    if (this.nodes.length === 0) return;
    let minx = Infinity;
    let maxx = -Infinity;
    let miny = Infinity;
    let maxy = -Infinity;
    for (const n of this.nodes) {
      if (n.x < minx) minx = n.x;
      if (n.x > maxx) maxx = n.x;
      if (n.y < miny) miny = n.y;
      if (n.y > maxy) maxy = n.y;
    }
    const w = Math.max(1, maxx - minx);
    const h = Math.max(1, maxy - miny);
    // 内边距随内容规模走：小图别空一大片，大图别把节点压到画布边上
    const pad = Math.min(240, Math.max(40, Math.max(w, h) * 0.08));
    const s = Math.max(0.08, Math.min(this.W / (w + pad * 2), this.H / (h + pad * 2), 2.1));
    if (!force && Math.abs(s - this.scale) < 0.01) return;
    this.scale = s;
    this.panX = -((minx + maxx) / 2) * s;
    this.panY = -((miny + maxy) / 2) * s;
  }

  private jiggle(): number {
    this.jig = (this.jig * 16807) % 2147483647;
    return (this.jig / 2147483647 - 0.5) * 1e-6;
  }

  private tick(): boolean {
    if (this.alpha < P.alphaMin && this.alphaTarget === 0) return false;
    const A = this.alpha;
    const n = this.nodes.length;

    // ① 斥力
    for (let i = 0; i < n; i++) {
      const a = this.nodes[i];
      for (let j = i + 1; j < n; j++) {
        const b = this.nodes[j];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let l = dx * dx + dy * dy;
        if (l === 0) {
          dx = this.jiggle();
          dy = this.jiggle();
          l = dx * dx + dy * dy;
        }
        if (l > P.chargeMax2) continue;
        if (l < P.chargeMin2) l = Math.sqrt(P.chargeMin2 * l);
        const w = (P.charge * A) / l;
        a.vx += dx * w;
        a.vy += dy * w;
        b.vx -= dx * w;
        b.vy -= dy * w;
      }
    }

    // ② 弹簧（方向：source 朝 target 靠近）
    for (const e of this.edges) {
      if (e.type === "own" && !this.showOwn) continue;   // 默认不拉
      // ★ 指令一百零九：相似线是"候选"，**永远不参与力导向** ——
      //   一旦让它拽，开会串的卡会被拉成一坨，用户看到的布局就撒谎了。
      if (e.type === "similar") continue;
      const dx = e.t.x - e.s.x;
      const dy = e.t.y - e.s.y;
      const d = Math.sqrt(dx * dx + dy * dy) || 1e-6;
      const k = ((d - P.linkDist[e.type]) / d) * P.linkStr[e.type] * A * 0.5;
      e.s.vx += dx * k;
      e.s.vy += dy * k;
      e.t.vx -= dx * k;
      e.t.vy -= dy * k;
    }

    // ③ 碰撞
    for (let it = 0; it < 2; it++) {
      for (let i = 0; i < n; i++) {
        const a = this.nodes[i];
        for (let j = i + 1; j < n; j++) {
          const b = this.nodes[j];
          const min = a.r + b.r + P.collide;
          let dx = b.x - a.x;
          let dy = b.y - a.y;
          let d2 = dx * dx + dy * dy;
          if (d2 <= 0) {
            dx = this.jiggle();
            dy = this.jiggle();
            d2 = dx * dx + dy * dy;
          }
          if (d2 < min * min) {
            const d = Math.sqrt(d2);
            const push = ((min - d) / d) * 0.5;
            a.x -= dx * push;
            a.y -= dy * push;
            b.x += dx * push;
            b.y += dy * push;
          }
        }
      }
    }

    // ④ 软边界（带死区，近处不施力）
    for (const nd of this.nodes) {
      const dd = Math.sqrt(nd.x * nd.x + nd.y * nd.y);
      if (dd > P.softR) {
        const f = (dd - P.softR) * P.boundStr * A;
        nd.vx -= (nd.x / dd) * f;
        nd.vy -= (nd.y / dd) * f;
      }
    }

    // ⑤ 限速
    for (const nd of this.nodes) {
      if (nd.vx > P.vMax) nd.vx = P.vMax;
      else if (nd.vx < -P.vMax) nd.vx = -P.vMax;
      if (nd.vy > P.vMax) nd.vy = P.vMax;
      else if (nd.vy < -P.vMax) nd.vy = -P.vMax;
    }

    // ⑥ 积分
    for (const nd of this.nodes) {
      if (nd.fx != null) {
        nd.x = nd.fx;
        nd.vx = 0;
      } else {
        nd.vx *= P.velDecay;
        nd.x += nd.vx;
      }
      if (nd.fy != null) {
        nd.y = nd.fy;
        nd.vy = 0;
      } else {
        nd.vy *= P.velDecay;
        nd.y += nd.vy;
      }
    }

    this.alpha += (this.alphaTarget - this.alpha) * P.alphaDecay;
    return true;
  }

  /**
   * 请求让动画循环再跑起来（幂等，重复调用没有副作用）。
   *
   * ★ 2026-11-12（master m11435 拍板的 G 项）：`loop()` 原来无论有没有事做，
   *   结尾都无条件排下一帧 ⇒ 图早就静止了，屏幕上一个像素都不动，主线程照样
   *   每秒被叫醒 60 次。笔记本上这就是"一直占着一点 CPU、风扇不歇"。
   *   现在改成：**没活干就不排帧**，谁需要动谁调 `kick()` 把自己叫醒。
   *
   * `this.raf` 的三个取值：
   *   · `0`  = 睡着（可以 kick）；
   *   · `-1` = 正在这一帧里跑（踢不动，也不需要踢）；
   *   · `>0` = 已经预约了下一帧（不用重复预约）。
   */
  private kick(): void {
    if (this.dead) return;
    if (this.raf !== 0) return;
    this.raf = requestAnimationFrame(this.loop);
  }

  private loop = (): void => {
    // -1 = "正在这一帧里"：这段时间里任何 kick() 都会被忽略，
    // 免得 tick 途中有人调 kick、结尾又排一帧，变成两条循环并行跑。
    this.raf = -1;
    if (this.dead) {
      this.raf = 0;
      return;
    }
    // ★ 2026-10-22（清单第 5 条）：**散热刚结束的那一帧再适配一次**。
    //
    // `tick()` 返回 false = 这次画完就不用再算了（alpha 已低于 alphaMin 且无目标）。
    // 那一刻才是布局真正稳定的时刻 —— 节点已经散到最终位置，
    // 此时 fitView 算出来的才是"真的能装下全部谱系"的那个比例。
    //
    // 三个闸门缺一不可：
    //   · `!this.settledOnce`：只做一次，否则之后每次拖动收尾都会抢视图；
    //   · `!this.userMoved`：用户自己缩放过就不抢（他要看细节，不是看全景）；
    //   · `this.nodes.length > 0`：空图不摆。
    const running = this.tick();
    if (running) {
      this.draw();
      // 还在散热 ⇒ 继续排下一帧；这是唯一会自己续命的出口。
      this.raf = requestAnimationFrame(this.loop);
      return;
    }
    if (!this.settledOnce && this.nodes.length > 0) {
      // ⚠ `nodes.length > 0` 必须写在设置 `settledOnce` 的**同一个条件里**：
      //    开机第一帧图还没加载（alpha=0 ⇒ tick() 立刻返回 false），
      //    若那时就把 settledOnce 置真，真正加载完的图永远不会被自动适配。
      this.settledOnce = true;
      if (!this.userMoved) {
        this.fitView(true);
        this.draw();
      }
    }
    // ★ 2026-11-12（G 项）：到这里说明**没有东西要算了**（alpha 降到阈值以下、
    //   也没有拖动目标），画面已经静止。以前这里照样排下一帧，于是 60fps 空转
    //   一直到切页为止。现在就让循环睡下（`raf = 0`），等真正有变化时由
    //   `kick()` 叫醒 —— 入口见 `onDown`（拖节点）、`jiggleIn`、`onWheel` 之后
    //   的 `kick()` 调用点。
    this.raf = 0;
  };

  private toScreen(x: number, y: number): { x: number; y: number } {
    return { x: x * this.scale + this.W / 2 + this.panX, y: y * this.scale + this.H / 2 + this.panY };
  }

  private toWorld(sx: number, sy: number): { x: number; y: number } {
    return { x: (sx - this.W / 2 - this.panX) / this.scale, y: (sy - this.H / 2 - this.panY) / this.scale };
  }

  private draw(): void {
    const ctx = this.ctx;
    const t = this.theme;
    ctx.clearRect(0, 0, this.W, this.H);

    const rel = new Set<number>();
    const pid = this.hoverId ?? this.focusId;
    if (pid != null) {
      rel.add(pid);
      for (const e of this.edges) {
        if (e.type === "own" && !this.showOwn) continue;
        // 已经藏起来的线不该再"点亮"它两端的邻居，否则悬停一张卡时，
        // 隐藏线牵扯到的远端点会莫名一起变亮。
        if (!this.showSimilar && (e.type === "similar" || e.type === "bridge")) continue;
        if (e.s.id === pid) rel.add(e.t.id);
        else if (e.t.id === pid) rel.add(e.s.id);
      }
    }
    const active = rel.size > 0;

    ctx.save();
    ctx.translate(this.W / 2 + this.panX, this.H / 2 + this.panY);
    ctx.scale(this.scale, this.scale);

    // 边
    for (const e of this.edges) {
      if (e.type === "own" && !this.showOwn) continue;
      // ★ 2026-11-12（master m10440 原话：「我希望哪些形成了桥卡的连线在关闭
      //   相似连线时也会隐藏」）：
      //   桥卡线（青绿**实线**）和相似线（青绿**虚线**）本质是同一件事的两个阶段 ——
      //   "这两个词的意思很近" → "已经为它写过一张卡"。所以它们归同一个开关管：
      //   开关控制的是"这一类线要不要看"，不是"这张卡存不存在"。
      //   以前只有虚线受控、实线一直挂着，于是关掉开关屏幕上也还留着一片青绿线，
      //   看起来就像开关没起作用。
      if (!this.showSimilar && (e.type === "similar" || e.type === "bridge")) continue;
      const hot = active && rel.has(e.s.id) && rel.has(e.t.id);
      const dim = active && !hot;
      if (e.type === "kw") {
        // 共享概念：唯一"真的有关系"的线。
        // 粗细随共享概念数（1 个 → 2.2px，≥4 个 → 4.6px），但设上限：
        //   再粗就会盖住节点本身。
        const w = Math.min(4.6, 1.6 + (e.weight ?? 1) * 0.9);
        ctx.setLineDash([]);
        ctx.strokeStyle = hot
          ? rgba(t.accentInk, 1)
          : rgba(t.accent, dim ? 0.12 : 0.82);
        ctx.lineWidth = (hot ? w + 1.4 : w) / this.scale;
      } else if (e.type === "own") {
        const oa = hot ? 0.95 : dim ? 0.08 : 0.5;
        const grad = ctx.createLinearGradient(e.s.x, e.s.y, e.t.x, e.t.y);
        grad.addColorStop(0, rgba(t.accent, oa));
        grad.addColorStop(1, rgba(t.warnInk, oa * 0.55));
        ctx.strokeStyle = grad;
        ctx.setLineDash([4.2 / this.scale, 3.2 / this.scale]);
        ctx.lineWidth = (hot ? 2 : 1.35) / this.scale;
      } else if (e.type === "similar") {
        // ★ 指令一百零九 · master m09667 原话：「我要的是还没有生成桥卡的是青绿色的
        //   虚线，已经生成桥卡的是青绿色的实线」。
        //   所以这一档（还没生成桥卡、只是"意思接近"的候选）画成**青绿虚线**，
        //   和下面那一档（已经有桥卡了）用同一种颜色，只靠虚实区分。
        //   以前这里是极淡的紫色点线（alpha 0.2、线宽 0.6），实测基本看不见，
        //   这次整体提亮提粗：不悬停也能看清这是一根线，但不至于抢过关键词实线。
        if (!this.showSimilar) continue;
        ctx.setLineDash([5 / this.scale, 4 / this.scale]);
        ctx.strokeStyle = rgba(t.accent, hot ? 0.9 : dim ? 0.08 : 0.62);
        ctx.lineWidth = (hot ? 1.8 : 1.1) / this.scale;
      } else if (e.type === "bridge") {
        // ★ 指令一百零九（master m08920 原话：「不要紫色实线」；
        //   master m09667 原话：「已经生成桥卡的是青绿色的实线」）：
        //   青绿实线 = 这里已经有一张写好的桥卡，是实体、点了就能看。
        //   线宽比相似虚线粗一点，让"已生成"和"还没生成"闭着眼睛也能分辨。
        ctx.setLineDash([]);
        ctx.strokeStyle = rgba(t.accent, hot ? 0.95 : dim ? 0.1 : 0.78);
        ctx.lineWidth = (hot ? 2.2 : 1.5) / this.scale;
      } else if (e.type === "dom") {
        // 同一谱系：**点线 + 更淡**。它是"标签相同"，不是"内容相关"，
        // 视觉上必须明显弱于 kw 的青绿实线，否则用户会以为两张卡讲同一件事。
        ctx.setLineDash([2 / this.scale, 5 / this.scale]);
        ctx.strokeStyle = rgba(t.muted, hot ? 0.6 : dim ? 0.04 : 0.24);
        ctx.lineWidth = (hot ? 1.3 : 0.8) / this.scale;
      } else {
        // hierarchy（追问产生的父子）：**刻意弱化成细灰线** ——
        // 它是结构关系，不是「这两张卡讲同一个概念」。青绿粗线留给 keyword。
        ctx.setLineDash([]);
        ctx.strokeStyle = rgba(t.muted, hot ? 0.85 : dim ? 0.05 : 0.45);
        ctx.lineWidth = (hot ? 2.2 : 1.5) / this.scale;
      }
      ctx.beginPath();
      ctx.moveTo(e.s.x, e.s.y);
      ctx.lineTo(e.t.x, e.t.y);
      ctx.stroke();
    }
    ctx.setLineDash([]);

    // 边的悬停提示：keyword → 「这条线：因为 CPU、GPU」；domain → 「这条线：同属 物理科学」
    //
    // ★ 2026-11-11（master 报告「鼠标压到连线上，橙色光点飞到错误位置」）：
    //   这里必须用 save/restore 把「气泡」圈起来。原因：
    //   气泡要按屏幕像素画（不受缩放平移影响），下面那句 setTransform(this.dpr,...)
    //   会把上面 translate+scale 摆好的「世界坐标系」**整个清掉**，而它不会自己恢复；
    //   于是紧接着画节点时，节点以为还在世界坐标里，坐标数字被当成屏幕像素直接落点 ——
    //   越放大、越平移，错位越夸张（实测画布 800×600、缩放 1.8 时偏 580,420 像素）。
    //   包起来之后，气泡照旧走屏幕坐标，节点照旧走世界坐标，两边互不干扰。
    if (this.hoverEdge && !active) {
      const { e, x, y } = this.hoverEdge;
      ctx.save(); // ← 记住「世界坐标系」，画完气泡再 restore 回来
      if (e.type === "kw" && e.words && e.words.length) {
        // 文案前缀「这条线」是给 master 那句「问号像出错」的回应：
        // 让气泡自己说清它是「在解释这条线」，而不是报错。
        const label = `这条线：因为 ${e.words.slice(0, 4).join("、")}`;
        ctx.font = '12px "PingFang SC","Microsoft YaHei",system-ui,sans-serif';
        const wTxt = ctx.measureText(label).width + 16;
        // 气泡往右延伸，靠近画布右边缘时往回夹一下，否则会被切掉半个字。
        const bx = Math.min(x + 12, this.W - wTxt - 4);
        ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
        ctx.fillStyle = "rgba(15,118,110,.94)";
        ctx.beginPath();
        ctx.roundRect(bx, y - 26, wTxt, 22, 6);
        ctx.fill();
        ctx.fillStyle = "#fff";
        ctx.textBaseline = "middle";
        ctx.textAlign = "left";
        ctx.fillText(label, bx + 8, y - 15);
        ctx.textAlign = "center";
      } else if (e.type === "bridge") {
        // ★ 指令一百零九（master m08666 第 3 条）：桥卡就是一根线，所以气泡要说清
        // "线上有东西，点它打开"。文案前缀沿用「这张卡：」，和别的线区分开。
        const label = "这张卡：两个词的联系（点一下打开）";
        ctx.font = '12px "PingFang SC","Microsoft YaHei",system-ui,sans-serif';
        const wTxt = ctx.measureText(label).width + 16;
        const bx = Math.min(x + 12, this.W - wTxt - 4);
        ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
        ctx.fillStyle = "rgba(15,118,110,.94)";
        ctx.beginPath();
        ctx.roundRect(bx, y - 26, wTxt, 22, 6);
        ctx.fill();
        ctx.fillStyle = "#fff";
        ctx.textBaseline = "middle";
        ctx.textAlign = "left";
        ctx.fillText(label, bx + 8, y - 15);
        ctx.textAlign = "center";
      } else if (e.type === "similar") {
        // ★ 指令一百零九：只是报数，不承诺任何关系 —— 下面让用户自己决定要不要问。
        // 气泡底色也跟着线走青绿（master m09667：一律青绿，只有虚实之分）。
        const sim = typeof e.sim === "number" ? e.sim.toFixed(2) : "—";
        const label = `相似度 ${sim}（点一下，问要不要聊聊）`;
        ctx.font = '12px "PingFang SC","Microsoft YaHei",system-ui,sans-serif';
        const wTxt = ctx.measureText(label).width + 16;
        const bx = Math.min(x + 12, this.W - wTxt - 4);
        ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
        ctx.fillStyle = "rgba(15,118,110,.94)";
        ctx.beginPath();
        ctx.roundRect(bx, y - 26, wTxt, 22, 6);
        ctx.fill();
        ctx.fillStyle = "#fff";
        ctx.textBaseline = "middle";
        ctx.textAlign = "left";
        ctx.fillText(label, bx + 8, y - 15);
        ctx.textAlign = "center";
      } else if (e.type === "dom" && e.words && e.words.length) {
        // V17：同一 ISCED 谱系提示。文案刻意与「因为」区分开 ——
        // 「因为 X」= 讲同一件事（强），「同属 X」= 只是同一门类（弱）。
        const label = `这条线：同属 ${e.words.slice(0, 2).join("、")}`;
        ctx.font = '12px "PingFang SC","Microsoft YaHei",system-ui,sans-serif';
        const wTxt = ctx.measureText(label).width + 16;
        const bx = Math.min(x + 12, this.W - wTxt - 4);
        ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
        ctx.fillStyle = "rgba(90,90,99,.94)";
        ctx.beginPath();
        ctx.roundRect(bx, y - 26, wTxt, 22, 6);
        ctx.fill();
        ctx.fillStyle = "#fff";
        ctx.textBaseline = "middle";
        ctx.textAlign = "left";
        ctx.fillText(label, bx + 8, y - 15);
        ctx.textAlign = "center";
      }
      // ★ 画完气泡一定要还原：不还原的话，下面画节点就会退回到「没缩放没平移」的
      //   原始画布坐标，节点的橙色光点会飞到错误位置（就是 master 报的那个现象）。
      ctx.restore();
    }

    // 节点
    for (const nd of this.nodes) {
      const isHot = nd.id === this.hoverId || nd.id === this.focusId;
      const dim = active && !rel.has(nd.id);
      const r = (nd.r * (isHot ? 1.5 : 1)) / Math.sqrt(this.scale);
      ctx.globalAlpha = dim ? 0.16 : 1;
      ctx.beginPath();
      ctx.arc(nd.x, nd.y, r, 0, Math.PI * 2);
      // ★ 2026-11-12 · 指令一百零七：三种卡片三套色（master m07126 第 4 条）——
      //   学科卡青绿（一门的总入口）、单关键词卡橙（最常见）、多关键词卡紫（桥卡）。
      //   颜色不再表示"点的种类"，而是表示"这是哪一类卡片"，所以三档分开写。
      let fill = isHot ? t.warnLight : t.warn;
      let glow = rgba(t.warn, 0.3);
      if (nd.kind === "term") {
        fill = isHot ? t.accentLight : t.accent;
        glow = rgba(t.accent, 0.3);
      } else if (nd.cardKind === "subject") {
        fill = isHot ? t.accentLight : t.accent;
        glow = rgba(t.accent, 0.34);
      } else if (nd.cardKind === "multi") {
        fill = isHot ? t.multiLight : t.multi;
        glow = rgba(t.multi, 0.3);
      }
      ctx.fillStyle = fill;
      ctx.shadowColor = glow;
      ctx.shadowBlur = isHot ? 14 : nd.kind === "term" ? 7 : 7;
      ctx.fill();
      ctx.shadowBlur = 0;
      if (nd.kind === "card") {
        ctx.strokeStyle = "rgba(255,255,255,.92)";
        // 学科卡描边粗一点：它比普通卡大，细描边会显得"没锁边"。
        ctx.lineWidth = (nd.cardKind === "subject" ? 1.4 : 1.1) / Math.sqrt(this.scale);
        ctx.stroke();
        // 多关键词卡再加一圈细环：除了颜色，形状上也和单关键词卡分开 ——
        // 有人分不清橙紫（色弱 / 屏幕偏色），多这一圈就不靠颜色也认得出来。
        if (nd.cardKind === "multi") {
          ctx.beginPath();
          ctx.arc(nd.x, nd.y, r + 2.6 / Math.sqrt(this.scale), 0, Math.PI * 2);
          ctx.strokeStyle = rgba(t.multiLight, 0.7);
          ctx.lineWidth = 1.1 / Math.sqrt(this.scale);
          ctx.stroke();
        }
      }
      ctx.globalAlpha = 1;
    }
    ctx.restore();

    // 标签（屏幕坐标，字号固定）
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.font = '12px "PingFang SC","Microsoft YaHei",system-ui,sans-serif';
    for (const nd of this.nodes) {
      const sp = this.toScreen(nd.x, nd.y);
      if (sp.x < -90 || sp.x > this.W + 90 || sp.y < -40 || sp.y > this.H + 40) continue;
      const inRel = rel.has(nd.id);
      const show =
        nd.id === this.hoverId || nd.id === this.focusId || inRel || this.showAll || this.coreLabel.has(nd.id);
      if (!show) continue;
      // ★ 2026-11-18（master m08277）：这里原来是 `nd.r * Math.sqrt(this.scale)`，
      //   而上面画点用的是 `nd.r / Math.sqrt(this.scale)` —— 两个方向反着乘。
      //   缩放小于 1（多数情况）时标签偏进点的内部，压在圆上读不清。
      //   这次点变大 8~22 像素后这个错更显眼，所以一并按"点的真实屏幕半径"对齐。
      const py = sp.y - nd.r / Math.sqrt(this.scale) - 13;
      ctx.lineWidth = 3.6;
      ctx.strokeStyle = "rgba(255,255,255,.96)";
      ctx.strokeText(nd.disp, sp.x, py);
      ctx.fillStyle =
        nd.id === this.hoverId || nd.id === this.focusId
          ? t.text
          : nd.kind === "term"
            ? t.accentInk
            : nd.cardKind === "subject"
              ? t.accentInk
              : nd.cardKind === "multi"
                ? t.multiInk
                : t.warnInk;
      ctx.fillText(nd.disp, sp.x, py);
    }
  }

  /**
   * 命中某条"能用鼠标问一句"的边（阈值 6px）。
   *
   * ★ 指令一百零九：多了两种 ——
   *   `bridge`（背后有一张桥卡，点它可以打开）；
   *   `similar`（只在相似连线打开时才认，否则它根本没画出来，认了就是骗人）。
   */
  /**
   * 无头验证挂钩（2026-11-12 · 指令一百零九）：把"桥卡线 / 相似线"的**屏幕坐标**交出来。
   *
   * 为什么需要它：canvas 里没有任何可被选择器点中的元素，而"点线"这件事
   * 只有真在地图上按下-抬起才算验过。以前靠**全画布扫描点击**去碰运气，
   * 一次要点几万下，直接把界面拖死（master 2026-11-12 当场看到窗口卡住不动）。
   * 现在让页面自己算出线的中点，测试只点一次即可。
   */
  edgeMidpoints(): {
    type: string;
    x: number;
    y: number;
    ax: number;
    ay: number;
    bx: number;
    by: number;
    cardId?: number;
    sim?: number;
  }[] {
    const out: {
      type: string;
      x: number;
      y: number;
      ax: number;
      ay: number;
      bx: number;
      by: number;
      cardId?: number;
      sim?: number;
    }[] = [];
    // 取一个"线上、但离所有结点都足够远"的点：直接取中点经常落在某个结点上，
    // 而点击是结点优先（hit 先于 hitEdge），于是测试会点到卡片、以为线点不到。
    const nodeScreen: { x: number; y: number; r: number }[] = [];
    for (const n of this.nodes) {
      const sp = this.toScreen(n.x, n.y);
      nodeScreen.push({ x: sp.x, y: sp.y, r: Math.max(9, (n.r / Math.sqrt(this.scale)) * 1.9) + 10 });
    }
    for (const e of this.edges) {
      if (e.type !== "bridge" && e.type !== "similar") continue;
      // ★ 2026-11-12（master m10440）：桥卡线和相似线一起受开关管。
      if (!this.showSimilar) continue;
      const a = this.toScreen(e.s.x, e.s.y);
      const b = this.toScreen(e.t.x, e.t.y);
      let px = (a.x + b.x) / 2;
      let py = (a.y + b.y) / 2;
      let bestGap = -1;
      for (let tt = 0.2; tt <= 0.801; tt += 0.05) {
        const cx = a.x + (b.x - a.x) * tt;
        const cy = a.y + (b.y - a.y) * tt;
        let gap = Infinity;
        for (const ns of nodeScreen) gap = Math.min(gap, Math.hypot(cx - ns.x, cy - ns.y) - ns.r);
        if (gap > bestGap) {
          bestGap = gap;
          px = cx;
          py = cy;
        }
        if (gap > 6) break;
      }
      out.push({
        type: e.type,
        x: px,
        y: py,
        ax: a.x,
        ay: a.y,
        bx: b.x,
        by: b.y,
        cardId: e.cardId,
        sim: e.sim,
      });
    }
    return out;
  }

  /**
   * 无头验证挂钩（2026-11-18 · master m08521「做，pad16」）：
   * 把「点离不相连的线有多远」的真实数值交出来。
   *
   * 为什么必须做这个：抬开效果没法靠截图验。试过两种像素判据都不可靠 ——
   *   ①在节点圆周外侧找线像素，可是黑色标签文字、相邻节点的白色描边、
   *     青绿粗线都会被误判成"线"，同一份代码换个阈值结论就反过来；
   *   ②比对两次截图的节点质心，但连拍两张的哈希本来就不同（hover 状态、
   *     动画时序、DPR 取整），没法当"没生效"的证据。
   * 而这里给的是渲染器内存里的坐标，是这件事的**唯一事实来源**。
   *
   * 返回值全部是**屏幕像素**（2026-11-18 改口径）：
   *   `penetrating` = 线从点身上穿过去的个数（gap < 0，最该消灭的）
   *   `near`        = 线擦着点皮过的个数（0 ≤ gap < 8，看上去像粘在一起）
   *   `minGap`      = 全部节点里最差的那个 gap
   *   `worst`       = 最差几个节点的明细，便于定位"夹心"那种特例
   *
   * ⚠ **为什么必须是屏幕像素**：上一版按世界坐标量（`世界距离 − nd.r`），
   * 报出"0 穿点"，可 master 截图上分明有线穿过点。原因是画点时圆被放大了
   * `1/√scale` 倍（本图约 1.46 倍），而线距被压了 `scale` 倍（约 0.47 倍）。
   * 世界里还留 14px 余量，换算到屏幕就是 **−3px**，线明明还在圆里。
   * 探针和眼睛必须在同一个坐标系里，否则这个口子只会骗自己。
   */
  edgeGapProbe(): {
    visibleEdges: number;
    nodes: number;
    penetrating: number;
    near: number;
    minGap: number;
    before: {
      penetrating: number;
      near: number;
      minGap: number;
    } | null;
    worst: { id: number; label: string; gap: number; edge: string }[];
  } {
    const visible = this.edges.filter((e) => {
      if (e.type === "own" && !this.showOwn) return false;
      if (!this.showSimilar && (e.type === "similar" || e.type === "bridge")) return false;
      return true;
    });
    const scale = this.fitScaleNow();
    const invSqrt = 1 / Math.sqrt(scale);
    const rows: { id: number; label: string; gap: number; edge: string }[] = [];
    let penetrating = 0;
    let near = 0;
    let minGap = Infinity;
    for (const nd of this.nodes) {
      let gap = Infinity;
      let from = "";
      for (const e of visible) {
        if (e.s.id === nd.id || e.t.id === nd.id) continue;
        const ax = e.s.x;
        const ay = e.s.y;
        const abx = e.t.x - ax;
        const aby = e.t.y - ay;
        const ab2 = abx * abx + aby * aby || 1e-6;
        let tt = ((nd.x - ax) * abx + (nd.y - ay) * aby) / ab2;
        if (tt < 0) tt = 0;
        else if (tt > 1) tt = 1;
        const dx = nd.x - (ax + abx * tt);
        const dy = nd.y - (ay + aby * tt);
        // 世界距离 → 屏幕距离（×scale），世界半径 → 屏幕半径（÷√scale）
        const g = Math.sqrt(dx * dx + dy * dy) * scale - nd.r * invSqrt;
        if (g < gap) {
          gap = g;
          from = `${e.s.label}→${e.t.label}`;
        }
      }
      if (gap === Infinity) continue;
      if (gap < 0) penetrating++;
      else if (gap < 8) near++;
      if (gap < minGap) minGap = gap;
      rows.push({ id: nd.id, label: nd.label, gap: Number(gap.toFixed(2)), edge: from });
    }
    rows.sort((a, b) => a.gap - b.gap);
    return {
      visibleEdges: visible.length,
      nodes: this.nodes.length,
      penetrating,
      near,
      minGap: Number((minGap === Infinity ? 0 : minGap).toFixed(2)),
      // 抬开前的读数（只留三个总数，明细不需要）。null = 还没做过抬开那一步。
      before: this.gapBefore
        ? {
            penetrating: this.gapBefore.penetrating,
            near: this.gapBefore.near,
            minGap: this.gapBefore.minGap,
          }
        : null,
      worst: rows.slice(0, 5),
    };
  }

  private hitEdge(sx: number, sy: number): { e: NetEdge; x: number; y: number } | null {
    // ★ 指令一百零九踩到的真问题：桥卡线的两端，**往往也正好有一根相似线**
    //   （相似度够高才值得建桥卡，所以两者天然重叠）。原来这里是"谁先命中就返回谁"，
    //   而数组里相似线排在桥卡线前面 ⇒ 点一根已经有卡的桥卡线，弹出的却是
    //   「是否探寻 A 与 B 之间的联系」—— 已经建过还问要不要建，纯属捣乱。
    //   改法：按**优先级**挑（桥卡 > 关键词 > 谱系 > 相似），同优先级才比距离。
    const rank = (t: NetEdge["type"]): number =>
      t === "bridge" ? 0 : t === "kw" ? 1 : t === "dom" ? 2 : 3;
    let best: { e: NetEdge; x: number; y: number } | null = null;
    let bestRank = 99;
    let bestDist = Infinity;
    for (const e of this.edges) {
      // ★ 2026-11-12（master m10440）：桥卡线和相似线一起受开关管。
      //   看不见的线不能还能点到 —— 否则鼠标在空白处变成问号、点一下还冒出卡片。
      if (!this.showSimilar && (e.type === "similar" || e.type === "bridge")) continue;
      if (e.type !== "kw" && e.type !== "dom" && e.type !== "bridge" && e.type !== "similar") continue;
      const a = this.toScreen(e.s.x, e.s.y);
      const b = this.toScreen(e.t.x, e.t.y);
      const vx = b.x - a.x;
      const vy = b.y - a.y;
      const len2 = vx * vx + vy * vy;
      if (len2 < 1) continue;
      const tt = Math.max(0, Math.min(1, ((sx - a.x) * vx + (sy - a.y) * vy) / len2));
      const px = a.x + tt * vx;
      const py = a.y + tt * vy;
      const d = Math.hypot(sx - px, sy - py);
      if (d > 6) continue;
      const r = rank(e.type);
      if (r < bestRank || (r === bestRank && d < bestDist)) {
        bestRank = r;
        bestDist = d;
        best = { e, x: px, y: py };
      }
    }
    return best;
  }

  private hit(sx: number, sy: number): NetNode | null {
    let best: NetNode | null = null;
    let bd = Infinity;
    for (const n of this.nodes) {
      const sp = this.toScreen(n.x, n.y);
      const rr = Math.max(9, (n.r / Math.sqrt(this.scale)) * 1.9) + 4;
      const dx = sp.x - sx;
      const dy = sp.y - sy;
      const d = dx * dx + dy * dy;
      if (d < rr * rr && d < bd) {
        bd = d;
        best = n;
      }
    }
    return best;
  }

  /** 画布局部坐标（鼠标 / 手指 / 笔统一）。 */
  private localPoint(ev: PointerEvent): { x: number; y: number } {
    const rect = this.canvas.getBoundingClientRect();
    return { x: ev.clientX - rect.left, y: ev.clientY - rect.top };
  }

  /** 两指中点与间距（捏合用）。 */
  private pinchMetrics(): { cx: number; cy: number; dist: number } | null {
    if (this.pointers.size < 2) return null;
    const pts = Array.from(this.pointers.values());
    const a = pts[0];
    const b = pts[1];
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    return { cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2, dist: Math.hypot(dx, dy) };
  }

  private onDown = (ev: PointerEvent): void => {
    // 只认主键 / 触摸（右键、中键留给浏览器默认行为）
    if (ev.pointerType === "mouse" && ev.button !== 0) return;
    const p = this.localPoint(ev);
    this.pointers.set(ev.pointerId, p);

    // 第二根手指落下 ⇒ 进入捏合缩放，并撤掉「拖节点 / 平移」这些单指动作，
    // 否则两指一起划会把画布平移出去（实测会很晕）。
    if (this.pointers.size === 2) {
      const m = this.pinchMetrics();
      if (m) {
        this.pinch = { dist: Math.max(1, m.dist), scale: this.scale };
        if (this.drag) {
          this.drag.fx = null;
          this.drag.fy = null;
          this.drag = null;
        }
        this.alphaTarget = 0;
        this.panning = false;
        this.canvas.classList.remove("kmp-net--panning");
      }
      return;
    }
    if (this.pointers.size > 2) return;

    const hit = this.hit(p.x, p.y);
    this.downX = p.x;
    this.downY = p.y;
    this.moved = false;
    this.lastX = p.x;
    this.lastY = p.y;
    // ★ 指令一百零九：没有点中节点时，看看是不是压在了一条"有东西在背后"的线上。
    //   这里只记下来，真正触发在 `onUp`（中途拖动就作废，见 `downEdge` 的注释）。
    this.downEdge = hit ? null : this.hitEdge(p.x, p.y)?.e ?? null;
    if (hit) {
      this.drag = hit;
      hit.fx = hit.x;
      hit.fy = hit.y;
      this.alphaTarget = P.dragAlpha;
      this.alpha = Math.max(this.alpha, P.dragAlpha);
      // ★ 2026-11-12（G 项）：拖动要把力导向叫醒 —— 循环现在会自己睡。
      this.kick();
    } else {
      this.panning = true;
      // 注意：这里**不**置 `userMoved` —— 点在空白处只是"按下"，可能根本没拖动。
      // 真正拖动发生在 `onMove` 的 panning 分支里，那里才置位。
      this.canvas.classList.add("kmp-net--panning");
    }
  };

  private onMove = (ev: PointerEvent): void => {
    if (this.dead) return;

    if (this.pointers.has(ev.pointerId)) {
      this.pointers.set(ev.pointerId, this.localPoint(ev));
    }

    // 捏合缩放：两指间距比决定缩放倍数，锚点取两指中点（和滚轮同一套公式）
    if (this.pinch) {
      const m = this.pinchMetrics();
      if (!m) return;
      this.userMoved = true;
      const ns = Math.min(4.2, Math.max(0.16, this.pinch.scale * (Math.max(1, m.dist) / this.pinch.dist)));
      const w = this.toWorld(m.cx, m.cy);
      this.scale = ns;
      this.panX = m.cx - this.W / 2 - w.x * this.scale;
      this.panY = m.cy - this.H / 2 - w.y * this.scale;
      this.moved = true;
      this.draw();
      return;
    }

    // 鼠标悬停（没有按下时才走这里；手指没有 hover 概念，pointerType=touch 会跳过）
    if (this.pointers.size === 0 && ev.pointerType === "mouse") {
      const p = this.localPoint(ev);
      if (p.x < 0 || p.y < 0 || p.x > this.W || p.y > this.H) {
        if (this.hoverId != null) {
          this.hoverId = null;
          this.draw();
        }
        return;
      }
      // 先试边、再试节点：边细，不单独判定的话几乎点不中「因为 XX」。
      const eh = this.hitEdge(p.x, p.y);
      const hit = eh ? null : this.hit(p.x, p.y);
      const id = hit ? hit.id : null;
      // ★ 2026-11-11（master 拍板「B：保留问号，用气泡说清」）：
      //   "help" 在中文 Windows 上长成「箭头右下角带问号」，看着像报错。
      //   master 选择不改形状、靠气泡文案把意思讲明白（气泡已改成「这条线：因为 XX」）——
      //   鼠标一看就懂「这是在解释这条线」，不会误以为程序出错。
      this.canvas.style.cursor = eh ? "help" : hit ? "pointer" : "grab";
      if (eh !== this.hoverEdge || id !== this.hoverId) {
        this.hoverEdge = eh;
        this.hoverId = id;
        this.draw();
      }
      return;
    }

    if (!this.pointers.has(ev.pointerId)) return;
    const { x: sx, y: sy } = this.localPoint(ev);
    if (Math.abs(sx - this.downX) > 3 || Math.abs(sy - this.downY) > 3) this.moved = true;

    if (this.drag) {
      const w = this.toWorld(sx, sy);
      this.drag.fx = w.x;
      this.drag.fy = w.y;
      return;
    }
    if (this.panning) {
      this.userMoved = true;
      this.panX += sx - this.lastX;
      this.panY += sy - this.lastY;
      this.lastX = sx;
      this.lastY = sy;
      this.draw();
    }
  };

  private onUp = (ev: PointerEvent): void => {
    this.pointers.delete(ev.pointerId);

    // 捏合收尾：还剩一根手指时不要接着平移（会突然跳一下），直接清干净等下一轮
    if (this.pinch) {
      this.pinch = null;
      this.pointers.clear();
      this.drag = null;
      this.panning = false;
      this.canvas.classList.remove("kmp-net--panning");
      return;
    }
    if (this.pointers.size > 0) return;

    if (this.drag) {
      this.drag.fx = null;
      this.drag.fy = null;
      this.alphaTarget = 0;
      // ★ 2026-11-18：用户亲手拖过节点 ⇒ 布局已经不是基线那份了，
      //   作废基线，下次开/关「相似连线」时按新布局重新算。
      this.restPos = null;
      if (!this.moved) this.opts.onPick?.(this.drag.id);
      this.drag = null;
    }
    // ★ 指令一百零九：点线（桥卡线打开卡片；相似线先问一句再生成）。
    //   只认"没拖动过"的抬起 —— 平移画面时手也会从线上松开，不该弹卡。
    const de = this.downEdge;
    this.downEdge = null;
    if (de && !this.moved) {
      if (de.type === "bridge" && de.cardId) {
        this.opts.onPickEdge?.(de.cardId);
      } else if (de.type === "similar") {
        this.opts.onPickSimilar?.(de.s.id, de.t.id, de.sim ?? 0);
      }
    }
    if (this.panning) {
      this.panning = false;
      this.canvas.classList.remove("kmp-net--panning");
    }
  };

  private onWheel = (ev: WheelEvent): void => {
    ev.preventDefault();
    this.userMoved = true;
    const rect = this.canvas.getBoundingClientRect();
    const sx = ev.clientX - rect.left;
    const sy = ev.clientY - rect.top;
    const k = Math.pow(1.0015, -ev.deltaY);
    const ns = Math.min(4.2, Math.max(0.16, this.scale * k));
    const w = this.toWorld(sx, sy);
    this.scale = ns;
    this.panX = sx - this.W / 2 - w.x * this.scale;
    this.panY = sy - this.H / 2 - w.y * this.scale;
    this.draw();
  };

  /** 供详情抽屉保存后刷新用：只重算核心标签，不重置布局。 */
  /** 开关"相似连线"（工具栏第 4 颗）。返回新状态。 */
  toggleSimilar(): boolean {
    this.showSimilar = !this.showSimilar;
    // ★ 2026-11-18（实测补的一刀）：桥接/相似线是**开关打开后才出现**的，
    //   而抬开那一步只在布局收敛时按"当时看得见的线"跑过一次。不补这一句，
    //   打开开关就会冒出两三处新的"线穿点"。
    //
    // ★ 2026-11-18 改：**关掉时也要重跑**。因为抬开会把点从线上挪开十几像素，
    //   关掉线后那些挪动没有必要，白让图变形。`pushOffEdges()` 会先从基线恢复
    //   再按"现在看得见的线"重算 ⇒ 关掉就等于回到未抬开的布局。
    //   重跑一次约 3ms，且因为是"从基线重算"，反复开关不会把图越推越远。
    if (this.nodes.length > 0) this.pushOffEdges();
    this.draw();
    return this.showSimilar;
  }

  /** 当前"相似连线"是否显示。 */
  isSimilarShown(): boolean {
    return this.showSimilar;
  }

  /**
   * 把后端刚生成的桥卡线塞进当前画面，不用整张图重排。
   *
   * 为什么不让调用方直接 `load()`：重新拉数据会把用户刚调好的缩放/位置全部推翻
   * （`setData()` 末尾必然 `fitView`），点一根线生成一张卡就把视野弹回全景，很恼人。
   * 这里只补一条边，布局保持原样。
   */
  addBridgeEdge(a: number, b: number, cardId: number): boolean {
    const sa = this.byId.get(a);
    const sb = this.byId.get(b);
    if (!sa || !sb || sa === sb) return false;
    if (this.edges.some((e) => e.type === "bridge" && e.cardId === cardId)) return true;
    // ★ 2026-11-12（master m09985）：这一对既然已经有桥卡了，那根"还只是候选"的虚线就该退场。
    //   留着的后果是同一对卡上虚实两根叠在一起，用户分不清哪根是"已经有了"。
    this.edges = this.edges.filter(
      (x) => !(x.type === "similar" && ((x.s === sa && x.t === sb) || (x.s === sb && x.t === sa))),
    );
    this.edges.push({ s: sa, t: sb, type: "bridge", cardId });
    sa.deg++;
    sb.deg++;
    this.computeComponents();
    this.draw();
    return true;
  }

  /**
   * 只换掉"相似连线"这一批边，**不动布局、不动视野**。
   *
   * ★ 2026-11-12（master m09985）。他原话：
   *   「点击相似联线按钮，图谱就回到了初始位置，而不是只是把隐藏的线显示出来」
   *   病根：点按钮时为了"先把向量补算出来"，走的是 `graph_get` → `setData()`，
   *   而 `setData()` 末尾必然 `settleNow()` → `fitView(true)` ⇒ 用户调好的视野被推翻。
   *   可是"补算向量"这件事跟"重新排版"根本没关系：节点没变、位置没理由变。
   *   ⇒ 补算完只把相似的边换掉，其余原封不动。
   *
   * 换边的规矩：
   *   · 先摘掉所有 `similar` 边（旧的阈值可能变了，留着就是错的）；
   *   · 再按新数据重新配对，**拿不到节点的边直接丢掉**（后端可能给了本地没有的卡）；
   *   · 相似边不计 `deg`（它不是"关系"，不该参与力导向，也不该影响核心标签）。
   */
  setSimilarEdges(edges: GraphEdge[]): number {
    this.edges = this.edges.filter((e) => e.type !== "similar");
    let added = 0;
    for (const e of edges) {
      if (e.origin !== "similar") continue;
      const s = this.byId.get(e.src);
      const t = this.byId.get(e.dst);
      if (!s || !t || s === t) continue;
      // 已经生成过桥卡的那一对，不再画"相似"虚线（实线才是它的真身）。
      const hasBridge = this.edges.some(
        (x) => x.type === "bridge" && ((x.s === s && x.t === t) || (x.s === t && x.t === s)),
      );
      if (hasBridge) continue;
      this.edges.push({
        s,
        t,
        type: "similar",
        words: [...new Set(e.shared_words ?? [])],
        sim: typeof e.weight === "number" ? e.weight : 0,
      });
      added++;
    }
    // 相似边不参与连通簇判定（`computeComponents` 里已经跳过它），这里重算只为稳妥。
    this.computeComponents();
    this.draw();
    return added;
  }

  refreshLabels(): void {
    this.computeComponents();
    this.draw();
  }
}
