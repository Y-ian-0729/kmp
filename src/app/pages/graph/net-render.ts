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

import { collide, fittedView, separate, project, type EdgeLayout, type Point } from "./edge-layout";
import type { GraphNode, GraphEdge } from "../Graph";
import { t, joinList } from '../../locale';

// Canvas 不继承 CSS。每次绘制时读取当前语言的字体栈。
function graphFontFamily(): string {
  try {
    const v = getComputedStyle(document.documentElement).getPropertyValue("--font-sans").trim();
    if (v) return v;
  } catch {
    /* 非浏览器环境（测试）或样式表没加载 */
  }
  return 'system-ui, sans-serif';
}

export interface NetOptions {
  /** 用户点了某个节点（单击）。 */
  onPick?: (id: number) => void;
  /** 在画布空白处轻点，取消选中。 */
  onClear?: () => void;
  /** 点击已生成的桥卡线。 */
  onPickEdge?: (cardId: number) => void;
  /** 点击候选连线，是否创建桥卡由调用方确认。 */
  onPickSimilar?: (aId: number, bId: number, sim: number) => void;
}

interface NetNode extends Point {
  index: number;
  id: number;
  label: string;
  disp: string;
  /** `term` = 谱系兜底球（没有学科卡的学科才会出现）；`card` = 卡片。 */
  kind: "term" | "card";
  /** subject 学科卡，single 单关键词卡，multi 多关键词卡，空串表示兜底球。 */
  cardKind: string;
  r: number;
  vx: number;
  vy: number;
  fx: number | null;
  fy: number | null;
  deg: number;
  comp: number;
}

// 相似线是候选关系，桥卡线是已生成的卡片，二者共用一个显示开关。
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
  charge: -900,
  chargeMin2: 24 * 24,
  chargeMax2: 640 * 640,
  // keyword 边比 own/短距更"近"：同概念的卡天然该挨着，
  // 距离给 62、刚度给 0.9 ⇒ 它们会在图上聚成一簇。
  // dom（同一谱系）：给得**松**（dist 110 / str 0.22）：它只是提示"同类"，
  // 不该把不相关的卡硬拽到一起 —— 实测纯学科连边会把图织成毛球，默认关。
  linkDist: { own: 58, hier: 96, kw: 62, dom: 110, similar: 92, bridge: 70 } as Record<EdgeKind, number>,
  linkStr: { own: 0.9, hier: 0.82, kw: 0.9, dom: 0.22, similar: 0.18, bridge: 0.5 } as Record<EdgeKind, number>,
  collide: 46,
  softR: 330,
  boundStr: 0.042,
  velDecay: 0.6,
  alphaDecay: 0.0228,
  alphaMin: 0.001,
  dragAlpha: 0.34,
  vMax: 26,
  // 同步完成小图布局，超出预算后交给动画帧续算。
  settleTicks: 420,
  settleBudgetMs: 90,
};

interface Theme {
  accent: string;
  accentInk: string;
  accentLight: string;
  warn: string;
  warnInk: string;
  warnLight: string;
 /** 多关键词卡专用紫色（第 4 条：要和单关键词卡区分开）。 */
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
    canvasBg: g("--color-surface", "#fff"),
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

function pairKey(a: number, b: number): string {
  return a < b ? a + ":" + b : b + ":" + a;
}

export class GraphNetwork {
  private host: HTMLElement;
  private canvas: HTMLCanvasElement;
  private announcement = document.createElement("span");
  private zoomBadge = document.createElement("span");
  private zoomTimer = 0;
  private percent = new Intl.NumberFormat(document.documentElement.lang || undefined, { style: "percent" });
  private ctx: CanvasRenderingContext2D;
  private emptyEl: HTMLElement | null = null;
  private opts: NetOptions;
  private theme: Theme;
  private themeName = document.documentElement.dataset.theme;

  private nodes: NetNode[] = [];
  private edges: NetEdge[] = [];
  private byId = new Map<number, NetNode>();
  private visible: NetEdge[] = [];

  private alpha = 0;
  private alphaTarget = 0;
  private raf = 0;
  private W = 0;
  private H = 0;
  private dpr = 1;
  private scale = 1;
  private minScale = 0.16;
  private panX = 0;
  private panY = 0;
  private hoverId: number | null = null;
  private focusId: number | null = null;
  /** 按下只记录目标，超过容差后才开始移动节点或画布。 */
  private press: {
    x: number; y: number; tolerance: number; moved: boolean;
    node: NetNode | null; edge: NetEdge | null;
  } | null = null;
  private ro: ResizeObserver | null = null;
  private jig = 1;
  private coreLabel = new Set<number>();
  private showAll = false;
  private showSimilar = false;
  /** 当前悬停的 keyword 边（用于显示「因为 XX」）。 */
  private hoverEdge: { e: NetEdge; x: number; y: number } | null = null;
  private dead = false;
  // 仅在用户未操作过视图时，允许布局收尾自动适配一次。
  private userMoved = false;
  private settledOnce = false;
  private gapBefore: ReturnType<GraphNetwork["edgeGapProbe"]> | null = null;

  // 每次避让都从同一份力导向基线出发。缓存相同窗口和拓扑的两个开关状态。
  private restPos: Point[] | null = null;
  private separated = new Map<boolean, Point[]>();
  private worker: Worker | null = null;
  private separateOnSettle = false;

  // Pointer Events 兼容鼠标、触屏、手写笔，避免合成 mouse 事件二次触发。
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
    this.canvas.setAttribute("role", "group");
    this.canvas.setAttribute("aria-label", t('nav.graph'));
    this.canvas.setAttribute("aria-keyshortcuts", "ArrowLeft ArrowRight ArrowUp ArrowDown Enter Space 0 - = Plus");
    const hint = document.createElement("span");
    hint.className = "kmp-net__hint";
    hint.textContent = t('graph.keyboardHint');
    hint.setAttribute("aria-hidden", "true");
    this.canvas.setAttribute("aria-description", hint.textContent);
    this.announcement.className = "kmp-net__announcement";
    this.announcement.setAttribute("role", "status");
    this.zoomBadge.className = "kmp-net__zoom";
    this.zoomBadge.hidden = true;
    wrap.append(this.canvas, hint, this.announcement, this.zoomBadge);
    host.appendChild(wrap);

    const ctx = this.canvas.getContext("2d");
    if (!ctx) throw new Error(t('netrender.top.01'));
    this.ctx = ctx;

    // 只绑 Pointer 一套（鼠标 / 手指 / 手写笔都走它），理由见字段区的注释。
    this.canvas.addEventListener("pointerdown", this.onDown);
    this.canvas.addEventListener("pointerleave", this.onLeave);
    this.canvas.addEventListener("lostpointercapture", this.onCancel);
    window.addEventListener("pointermove", this.onMove);
    window.addEventListener("pointerup", this.onUp);
    window.addEventListener("pointercancel", this.onCancel);
    window.addEventListener("blur", this.onBlur);
    this.canvas.addEventListener("wheel", this.onWheel, { passive: false });
    this.canvas.addEventListener("keydown", this.onKey);
    this.canvas.addEventListener("blur", this.onLeave);

    this.ro = new ResizeObserver(() => this.resize());
    this.ro.observe(wrap);

    this.resize();
  }

  // own 归属边只用于连通分量和节点大小，相似候选不参与物理和连通性。
  private updateVisible(): void {
    this.visible = this.edges.filter(e => e.type !== "own" &&
      (this.showSimilar || (e.type !== "similar" && e.type !== "bridge")));
  }

  private stopWorker(): void {
    this.worker?.terminate();
    this.worker = null;
  }

  private resetLayout(): void {
    this.stopWorker();
    this.separateOnSettle = false;
    this.restPos = null;
    this.separated.clear();
  }

  setData(nodes: GraphNode[], edges: GraphEdge[]): void {
    this.hideZoom();
    this.cancelGesture();
    this.clearHover();
    this.focusId = null;
    this.byId.clear();
    this.nodes = nodes.map((n, index) => {
      const isCat = n.node_type === "category";
      const item: NetNode = {
        index, id: n.id,
        label: n.title || t('netrender.item.01'),
        disp: n.title || t('netrender.item.02'),
        kind: isCat ? "term" : "card",
        cardKind: isCat ? "" : n.card_kind ?? "",
        r: 0, x: 0, y: 0, vx: 0, vy: 0,
        fx: null, fy: null, deg: 0, comp: -1,
      };
      this.byId.set(n.id, item);
      return item;
    });

    this.edges = [];
    const connected = new Set<string>();
    const add = (edge: NetEdge) => {
      this.edges.push(edge);
      connected.add(pairKey(edge.s.id, edge.t.id));
      if (edge.type !== "similar") {
        edge.s.deg++;
        edge.t.deg++;
      }
    };
    for (const e of edges) {
      const s = this.byId.get(e.src);
      const t = this.byId.get(e.dst);
      if (!s || !t || s === t) continue;
      const weight = typeof e.weight === "number" ? e.weight : undefined;
      if (e.origin === "keyword" || e.origin === "domain") {
        add({
          s, t, type: e.origin === "keyword" ? "kw" : "dom",
          words: [...new Set(e.shared_words)], weight: weight ?? 1,
        });
      } else if (e.origin === "similar") {
        add({ s, t, type: "similar", sim: weight ?? 0 });
      } else if (e.origin === "bridge") {
        if (weight) add({ s, t, type: "bridge", cardId: weight });
      } else {
        add({ s, t, type: "hier" });
      }
    }

    // 缺少显式连线时补谱系归属。按无向点对查重，不对每张卡扫描整张图。
    for (const n of nodes) {
      if (n.node_type !== "knowledge" || n.category_id == null) continue;
      const s = this.byId.get(n.category_id);
      const t = this.byId.get(n.id);
      if (s && t && s !== t && !connected.has(pairKey(s.id, t.id))) add({ s, t, type: "own" });
    }
    this.updateVisible();
    this.resetLayout();
    this.gapBefore = null;
    for (const nd of this.nodes) nd.r = Math.max(8, Math.min(24, Math.sqrt(nd.deg + 1) * 3));

    this.computeComponents();
    this.seed();
    this.settledOnce = false;
    this.userMoved = false;
    this.alpha = this.nodes.length ? 0.42 : 0;
    this.alphaTarget = 0;
    this.settleNow();
    this.syncEmpty();
    this.draw();
    if (this.alpha > 0) this.kick();
  }

  private settleNow(): void {
    if (this.nodes.length === 0) return;
    const start = performance.now();
    for (let ticks = 0; ticks < P.settleTicks; ticks++) {
      if (!this.tick()) {
        // 末尾直接改坐标，再施力会撤销避让结果。
        this.gapBefore = this.edgeGapProbe();
        this.pushOffEdges(true);
        for (const nd of this.nodes) nd.vx = nd.vy = 0;
        this.alpha = 0;
        this.settledOnce = true;
        break;
      }
      if (performance.now() - start > P.settleBudgetMs) break;
    }
    this.fitView();
  }

  private fitView(): void {
    if (!this.nodes.length) return;
    const { scale, panX, panY } = fittedView(this.nodes, this.W, this.H);
    this.scale = scale;
    // 超大图适配后可能小于 0.16。此时滚轮向下不能反而放大。
    this.minScale = Math.min(0.16, scale);
    this.panX = panX;
    this.panY = panY;
  }

  private pushOffEdges(initial = false): void {
    this.stopWorker();
    const n = this.nodes.length;
    if (!n || !this.visible.length) return;
    // 物理仍在运行时，等最后一帧再投影，避免异步结果覆盖拖动和后续积分。
    if (this.alpha >= P.alphaMin || this.alphaTarget > 0) {
      this.separateOnSettle = true;
      return;
    }

    const apply = (points: Point[]) => {
      for (const nd of this.nodes) {
        nd.x = points[nd.index].x;
        nd.y = points[nd.index].y;
      }
    };
    const cached = this.separated.get(this.showSimilar);
    if (cached) return apply(cached);

    const baseline = this.restPos ??= this.nodes.map(({ x, y }) => ({ x, y }));
    const task: EdgeLayout = {
      nodes: this.nodes.map(nd => ({ ...baseline[nd.index], r: nd.r })),
      edges: this.visible.map(e => [e.s.index, e.t.index]),
      width: this.W, height: this.H, jig: this.jig,
    };
    const commit = (result: ReturnType<typeof separate>) => {
      this.jig = result.jig;
      this.separated.set(this.showSimilar, result.nodes);
      apply(result.nodes);
    };

    // 小图首帧直接呈现终态。大图先画可交互的力导向结果，耗时避让只传几何信息。
    if (n * (n / 2 + task.edges.length) > 4000 && typeof Worker !== "undefined") {
      try {
        const worker = new Worker(new URL("./edge-layout.worker.ts", import.meta.url), { type: "module" });
        this.worker = worker;
        const finish = (result: ReturnType<typeof separate>) => {
          if (worker !== this.worker) return;
          this.stopWorker();
          const focused = this.focusId == null ? null : this.byId.get(this.focusId);
          const centered = focused && this.panX === -focused.x * this.scale && this.panY === -focused.y * this.scale;
          commit(result);
          if (initial && !this.userMoved) this.fitView();
          else if (focused && centered) {
            this.panX = -focused.x * this.scale;
            this.panY = -focused.y * this.scale;
          }
          this.draw();
        };
        worker.onmessage = e => finish(e.data);
        worker.onerror = () => {
          if (worker === this.worker) finish(separate(task));
        };
        worker.postMessage(task);
        return;
      } catch {
        this.stopWorker();
      }
    }
    commit(separate(task));
  }

  /** 清空（切页时用）。 */
  clear(): void {
    this.hideZoom();
    this.cancelGesture();
    this.clearHover();
    this.focusId = null;
    this.nodes = [];
    this.edges = [];
    this.byId.clear();
    this.visible = [];
    this.alpha = this.alphaTarget = 0;
    this.resetLayout();
    this.gapBefore = null;
    this.syncEmpty();
    this.draw();
  }

  /** 高亮某个节点；center=true 时同时把它带到视野中心。 */
  focus(id: number | null, center = true): void {
    const hadHover = this.clearHover();
    const n = id == null ? null : this.byId.get(id);
    if (!center && !hadHover && this.focusId === (n?.id ?? null)) return;
    this.focusId = n?.id ?? null;
    if (n && center) {
      // 用户主动点了某个节点 = 他想看这一个 ⇒ 记成"动过视图"，
      // 免得散热结束时的自动适配把他拉回全景。
      this.userMoved = true;
      this.panX = -n.x * this.scale;
      this.panY = -n.y * this.scale;
    }
    this.draw();
  }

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
    this.clearHover();
    this.fitView();
    this.draw();
  }

  unmount(): void {
    this.dead = true;
    this.hideZoom();
    this.stopWorker();
    cancelAnimationFrame(this.raf);
    this.ro?.disconnect();
    this.ro = null;
    this.canvas.removeEventListener("pointerdown", this.onDown);
    this.canvas.removeEventListener("pointerleave", this.onLeave);
    this.canvas.removeEventListener("lostpointercapture", this.onCancel);
    this.canvas.removeEventListener("wheel", this.onWheel);
    this.canvas.removeEventListener("keydown", this.onKey);
    this.canvas.removeEventListener("blur", this.onLeave);
    window.removeEventListener("pointermove", this.onMove);
    window.removeEventListener("pointerup", this.onUp);
    window.removeEventListener("pointercancel", this.onCancel);
    window.removeEventListener("blur", this.onBlur);
    this.cancelGesture();
    this.host.textContent = "";
  }

  // ── 内部 ────────────────────────────────────────────
  private syncEmpty(): void {
    this.canvas.tabIndex = this.nodes.length ? 0 : -1;
    if (this.nodes.length === 0) {
      if (!this.emptyEl) {
        const el = document.createElement("div");
        el.className = "kmp-net__empty";
        el.innerHTML =
          t('netrender.syncEmpty.01');
        this.emptyEl = el;
        this.host.querySelector(".kmp-net")?.appendChild(el);
      }
    } else if (this.emptyEl) {
      this.emptyEl.remove();
      this.emptyEl = null;
    }
  }

  private neighbors(skip: EdgeKind): NetNode[][] {
    const links: NetNode[][] = this.nodes.map(() => []);
    for (const { s, t, type } of this.edges) {
      if (type === skip) continue;
      links[s.index].push(t);
      links[t.index].push(s);
    }
    return links;
  }

  private computeComponents(): void {
    const adj = this.neighbors("similar");
    let c = 0;
    for (const n of this.nodes) {
      if (n.comp >= 0) continue;
      n.comp = c;
      const stack = [n];
      while (stack.length) {
        const u = stack.pop()!;
        for (const v of adj[u.index]) {
          if (v.comp >= 0) continue;
          v.comp = c;
          stack.push(v);
        }
      }
      c++;
    }
    this.updateCoreLabels();
    this.numberLabels();
  }

  // 所有学科卡和每个非孤立分量中连接最多的节点默认显示标签。
  private updateCoreLabels(): void {
    this.coreLabel.clear();
    const core = new Map<number, NetNode>();
    const multiple = new Set<number>();
    for (const n of this.nodes) {
      if (n.cardKind === "subject") this.coreLabel.add(n.id);
      const cur = core.get(n.comp);
      if (cur) multiple.add(n.comp);
      if (!cur || n.deg > cur.deg) core.set(n.comp, n);
    }
    for (const c of multiple) this.coreLabel.add(core.get(c)!.id);
  }

  private numberLabels(): void {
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

    // 已放置的簇按影响范围登记到网格。簇按半径降序，后来的候选半径不会更大。
    type Cluster = Point & { r: number };
    const grid = new Map<string, Cluster[]>();
    const cell = (v: number) => Math.floor(v / 128);
    const adj = this.neighbors("own");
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
          const nearby = grid.get(cell(px) + ":" + cell(py));
          ok = !nearby?.some(p => Math.hypot(p.x - px, p.y - py) <= p.r + R + 24);
          t++;
        }
      }
      const span = R * 2 + 24;
      const cluster = { x: px, y: py, r: R };
      for (let x = cell(px - span); x <= cell(px + span); x++) {
        for (let y = cell(py - span); y <= cell(py + span); y++) {
          const key = x + ":" + y;
          const bucket = grid.get(key);
          if (bucket) bucket.push(cluster);
          else grid.set(key, [cluster]);
        }
      }
      if (g.length === 1) {
        g[0].x = px;
        g[0].y = py;
        return;
      }

      const root = g.reduce((a, b) => b.deg > a.deg ? b : a);
      const depth = new Map<number, number>([[root.id, 0]]);
      const q: NetNode[] = [root];
      for (let head = 0; head < q.length; head++) {
        const u = q[head];
        for (const v of adj[u.index]) {
          if (depth.has(v.id)) continue;
          depth.set(v.id, depth.get(u.id)! + 1);
          q.push(v);
        }
      }
      const layers = new Map<number, NetNode[]>();
      for (const n of g) {
        const d = depth.get(n.id) ?? 0;
        if (!layers.has(d)) layers.set(d, []);
        layers.get(d)?.push(n);
      }
      for (const [d, arr] of layers) {
        arr.forEach((n, k) => {
          const ring = d === 0 ? 0 : 24 + 40 * d;
          const a = (k / arr.length) * Math.PI * 2 + d * 0.72;
          n.x = px + Math.cos(a) * ring;
          n.y = py + Math.sin(a) * ring;
        });
      }
    });
  }

  private resize(): void {
    const box = this.host.querySelector<HTMLElement>(".kmp-net");
    if (!box) return;
    const rect = box.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = Math.max(1, Math.round(rect.width));
    const height = Math.max(1, Math.round(rect.height));
    if (this.W === width && this.H === height && this.dpr === dpr) return;

    this.clearHover();
    const pending = this.worker != null;
    this.separated.clear();
    this.W = width;
    this.H = height;
    this.dpr = dpr;
    this.canvas.width = width * dpr;
    this.canvas.height = height * dpr;
    this.canvas.style.width = width + "px";
    this.canvas.style.height = height + "px";
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    // 画布变换已包含中心点。侧栏开合时只对从未操作过的视角重新适配。
    if (!this.userMoved) this.fitView();
    if (pending) this.pushOffEdges();
    this.draw();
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
      if (e.type === "own") continue;
 // ★ 相似线是"候选"，**永远不参与力导向** ——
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

    // ③ 两轮碰撞，拖动的固定坐标在积分阶段恢复。
    for (let it = 0; it < 2; it++) collide(this.nodes, P.collide, () => this.jiggle());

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

  // 物理模拟、滚轮缩放和平移共用一帧，输入状态仍逐个事件更新。
  private kick(): void {
    if (!this.dead && !this.raf) this.raf = requestAnimationFrame(this.loop);
  }

  private loop = (): void => {
    this.raf = 0;
    if (this.dead) return;
    if (this.tick()) {
      this.kick();
    } else {
      if (this.separateOnSettle) {
        this.separateOnSettle = false;
        this.pushOffEdges();
      }
      if (!this.settledOnce && this.nodes.length) {
        this.settledOnce = true;
        if (!this.userMoved) this.fitView();
      }
    }
    this.draw();
  };

  private toScreen(x: number, y: number): { x: number; y: number } {
    return { x: x * this.scale + this.W / 2 + this.panX, y: y * this.scale + this.H / 2 + this.panY };
  }

  private toWorld(sx: number, sy: number): { x: number; y: number } {
    return { x: (sx - this.W / 2 - this.panX) / this.scale, y: (sy - this.H / 2 - this.panY) / this.scale };
  }

  private draw(): void {
    if (this.themeName !== document.documentElement.dataset.theme) {
      this.themeName = document.documentElement.dataset.theme;
      this.theme = readTheme();
    }
    const th = this.theme;
    const ctx = this.ctx;
    ctx.clearRect(0, 0, this.W, this.H);

    const rel = new Set<number>();
    const pid = this.hoverId ?? this.focusId;
    if (pid != null) {
      rel.add(pid);
      for (const e of this.visible) {
        if (e.s.id === pid) rel.add(e.t.id);
        else if (e.t.id === pid) rel.add(e.s.id);
      }
    }
    const active = rel.size > 0;

    ctx.save();
    ctx.translate(this.W / 2 + this.panX, this.H / 2 + this.panY);
    ctx.scale(this.scale, this.scale);

    // 只跳过同侧完全出界的几何体，留足放大、描边和阴影空间。标签单独按原规则绘制。
    const left = (-160 - this.W / 2 - this.panX) / this.scale;
    const right = (160 + this.W / 2 - this.panX) / this.scale;
    const top = (-160 - this.H / 2 - this.panY) / this.scale;
    const bottom = (160 + this.H / 2 - this.panY) / this.scale;
    for (const e of this.visible) {
      if ((e.s.x < left && e.t.x < left) || (e.s.x > right && e.t.x > right) ||
          (e.s.y < top && e.t.y < top) || (e.s.y > bottom && e.t.y > bottom)) continue;
      const hot = e.s.id === pid || e.t.id === pid;
      const dim = active && !hot;
      if (e.type === "kw") {
        // 共享概念：唯一"真的有关系"的线。
        // 粗细随共享概念数（1 个 → 2.2px，≥4 个 → 4.6px），但设上限：
        //   再粗就会盖住节点本身。
        const w = Math.min(4.6, 1.6 + (e.weight ?? 1) * 0.9);
        ctx.setLineDash([]);
        ctx.strokeStyle = hot
          ? rgba(th.accentInk, 1)
          : rgba(th.accent, dim ? 0.12 : 0.82);
        ctx.lineWidth = (hot ? w + 1.4 : w) / this.scale;
      } else if (e.type === "similar") {
        ctx.setLineDash([5 / this.scale, 4 / this.scale]);
        ctx.strokeStyle = rgba(th.accent, hot ? 0.9 : dim ? 0.08 : 0.62);
        ctx.lineWidth = (hot ? 1.8 : 1.1) / this.scale;
      } else if (e.type === "bridge") {
 // ★ （原话：「不要紫色实线」；
 // 原话：「已经生成桥卡的是青绿色的实线」）：
        //   青绿实线 = 这里已经有一张写好的桥卡，是实体、点了就能看。
        //   线宽比相似虚线粗一点，让"已生成"和"还没生成"闭着眼睛也能分辨。
        ctx.setLineDash([]);
        ctx.strokeStyle = rgba(th.accent, hot ? 0.95 : dim ? 0.1 : 0.78);
        ctx.lineWidth = (hot ? 2.2 : 1.5) / this.scale;
      } else if (e.type === "dom") {
        // 同一谱系：**点线 + 更淡**。它是"标签相同"，不是"内容相关"，
        // 视觉上必须明显弱于 kw 的青绿实线，否则用户会以为两张卡讲同一件事。
        ctx.setLineDash([2 / this.scale, 5 / this.scale]);
        ctx.strokeStyle = rgba(th.muted, hot ? 0.6 : dim ? 0.04 : 0.24);
        ctx.lineWidth = (hot ? 1.3 : 0.8) / this.scale;
      } else {
        // hierarchy（追问产生的父子）：**刻意弱化成细灰线** ——
        // 它是结构关系，不是「这两张卡讲同一个概念」。青绿粗线留给 keyword。
        ctx.setLineDash([]);
        ctx.strokeStyle = rgba(th.muted, hot ? 0.85 : dim ? 0.05 : 0.45);
        ctx.lineWidth = (hot ? 2.2 : 1.5) / this.scale;
      }
      ctx.beginPath();
      ctx.moveTo(e.s.x, e.s.y);
      ctx.lineTo(e.t.x, e.t.y);
      ctx.stroke();
    }
    ctx.setLineDash([]);

    // 节点
    for (const nd of this.nodes) {
      if (nd.x < left || nd.x > right || nd.y < top || nd.y > bottom) continue;
      const isHot = nd.id === pid;
      const dim = active && !rel.has(nd.id);
      const r = (nd.r * (isHot ? 1.5 : 1)) / Math.sqrt(this.scale);
      ctx.globalAlpha = dim ? 0.38 : 1;
      ctx.beginPath();
      ctx.arc(nd.x, nd.y, r, 0, Math.PI * 2);
 // ★ 2026-11-12 · 三种卡片三套色（第 4 条）——
      //   学科卡青绿（一门的总入口）、单关键词卡橙（最常见）、多关键词卡紫（桥卡）。
      //   颜色不再表示"点的种类"，而是表示"这是哪一类卡片"，所以三档分开写。
      let fill = isHot ? th.warnLight : th.warn;
      let glow = rgba(th.warn, 0.3);
      if (nd.kind === "term") {
        fill = isHot ? th.accentLight : th.accent;
        glow = rgba(th.accent, 0.3);
      } else if (nd.cardKind === "subject") {
        fill = isHot ? th.accentLight : th.accent;
        glow = rgba(th.accent, 0.34);
      } else if (nd.cardKind === "multi") {
        fill = isHot ? th.multiLight : th.multi;
        glow = rgba(th.multi, 0.3);
      }
      ctx.fillStyle = fill;
      ctx.shadowColor = glow;
      ctx.shadowBlur = isHot ? 14 : 7;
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
          ctx.strokeStyle = rgba(th.multiLight, 0.7);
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
    ctx.font = `12px ${graphFontFamily()}`;
    // 平时保留原来的位置和顺序。高亮时先给当前标题留位，再排邻居和其他标签。
    const occupied: { left: number; right: number; y: number }[] = [];
    const label = (nd: NetNode) => {
      const inRel = rel.has(nd.id);
      if (!inRel && !this.showAll && !this.coreLabel.has(nd.id)) return;
      const sp = this.toScreen(nd.x, nd.y);
      if (sp.x < -90 || sp.x > this.W + 90 || sp.y < -40 || sp.y > this.H + 40) return;
      let x = sp.x;
      let py = sp.y - nd.r / Math.sqrt(this.scale) - 13;
      if (active) {
        const half = Math.min(this.W / 2, ctx.measureText(nd.disp).width / 2 + 3);
        const gap = nd.r * (nd.id === pid ? 1.5 : 1) * Math.sqrt(this.scale) + 12;
        if (inRel) {
          x = Math.max(half, Math.min(x, this.W - half));
          py = sp.y - gap;
        }
        const left = x - half;
        const right = x + half;
        const fits = (y: number) => y >= 9 && y <= this.H - 9 &&
          !occupied.some(b => Math.abs(y - b.y) < 16 && b.right > left && b.left < right);
        if (!fits(py)) {
          if (!fits(sp.y + gap)) return;
          py = sp.y + gap;
        }
        occupied.push({ left, right, y: py });
        ctx.globalAlpha = inRel ? 1 : 0.55;
      }
      ctx.lineWidth = 3.6;
      ctx.strokeStyle = active || this.themeName === "dark" ? th.canvasBg : "rgba(255,255,255,.96)";
      const maxWidth = active ? Math.max(1, this.W - 6) : undefined;
      ctx.strokeText(nd.disp, x, py, maxWidth);
      ctx.fillStyle =
        nd.id === pid
          ? th.text
          : nd.kind === "term"
            ? th.accentInk
            : nd.cardKind === "subject"
              ? th.accentInk
              : nd.cardKind === "multi"
                ? th.multiInk
                : th.warnInk;
      ctx.fillText(nd.disp, x, py, maxWidth);
    };
    if (active) {
      for (const id of rel) {
        const node = this.byId.get(id);
        if (node) label(node);
      }
    }
    for (const node of this.nodes) {
      if (!rel.has(node.id)) label(node);
    }
    ctx.globalAlpha = 1;
    if (this.hoverEdge) this.drawEdgeHint(this.hoverEdge);
  }

  /** 气泡最后画，避免被圆点和文字挡住，已有选中节点时也能查看连线。 */
  private drawEdgeHint({ e, x, y }: { e: NetEdge; x: number; y: number }): void {
    let label: string;
    if (e.type === "bridge") label = t('netrender.label.02');
    else if (e.type === "similar") {
      const sim = typeof e.sim === "number" ? e.sim.toFixed(2) : "—";
      label = t('netrender.label.03', { sim });
    } else if (e.type === "kw" && e.words?.length) {
      label = t('netrender.label.01', { p1: joinList(e.words.slice(0, 4), 'conjunction') });
    } else if (e.type === "dom" && e.words?.length) {
      label = t('netrender.label.04', { p1: joinList(e.words.slice(0, 2), 'conjunction') });
    } else return;
    const ctx = this.ctx;
    const width = Math.min(ctx.measureText(label).width + 16, this.W - 8);
    if (width <= 16) return;
    const bx = Math.max(4, Math.min(x + 12, this.W - width - 4));
    const by = y < 30 ? y + 5 : y - 26;
    ctx.save();
    ctx.fillStyle = e.type === "dom" ? "rgba(90,90,99,.94)" : "rgba(15,118,110,.94)";
    ctx.beginPath();
    ctx.roundRect(bx, by, width, 22, 6);
    ctx.fill();
    ctx.fillStyle = "#fff";
    ctx.textAlign = "left";
    ctx.fillText(label, bx + 8, by + 11, width - 16);
    ctx.restore();
  }

  /** 给无头测试提供可点位置，避开优先级更高的节点。 */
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
      nodeScreen.push({ x: sp.x, y: sp.y, r: this.hitRadius(n) + 6 });
    }
    for (const e of this.edges) {
      if (e.type !== "bridge" && e.type !== "similar") continue;
 // ★ 2026-11-12：桥卡线和相似线一起受开关管。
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

  /** 以屏幕像素记录避让前后的最小间隙、穿点数和距离最近的节点。 */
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
    const visible = this.visible;
    const { scale } = fittedView(this.nodes, this.W, this.H);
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
        const g = project(nd, e.s, e.t).distance * scale - nd.r * invSqrt;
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
 // ★ 踩到的真问题：桥卡线的两端，**往往也正好有一根相似线**
    //   （相似度够高才值得建桥卡，所以两者天然重叠）。原来这里是"谁先命中就返回谁"，
    //   而数组里相似线排在桥卡线前面 ⇒ 点一根已经有卡的桥卡线，弹出的却是
    //   「是否探寻 A 与 B 之间的联系」—— 已经建过还问要不要建，纯属捣乱。
    //   改法：按**优先级**挑（桥卡 > 关键词 > 谱系 > 相似），同优先级才比距离。
    const rank = (t: NetEdge["type"]): number =>
      t === "bridge" ? 0 : t === "kw" ? 1 : t === "dom" ? 2 : 3;
    let best: { e: NetEdge; x: number; y: number } | null = null;
    let bestRank = 99;
    let bestDist = Infinity;
    for (const e of this.visible) {
      if (e.type === "hier") continue;
      const a = this.toScreen(e.s.x, e.s.y);
      const b = this.toScreen(e.t.x, e.t.y);
      if ((a.x < sx - 6 && b.x < sx - 6) || (a.x > sx + 6 && b.x > sx + 6) ||
          (a.y < sy - 6 && b.y < sy - 6) || (a.y > sy + 6 && b.y > sy + 6)) continue;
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

  private hitRadius(n: NetNode, touch = false): number {
    // 画圆时半径先除以 √scale，画布变换又乘以 scale。这里用屏幕像素。
    const hot = n.id === (this.hoverId ?? this.focusId);
    const radius = (n.r * (hot ? 1.5 : 1) + (n.cardKind === "multi" ? 2.6 : 0)) * Math.sqrt(this.scale);
    return Math.max(touch ? 12 : 7, radius + (touch ? 4 : 2));
  }

  private hit(sx: number, sy: number, touch = false): NetNode | null {
    let best: NetNode | null = null;
    let bd = Infinity;
    for (const n of this.nodes) {
      const sp = this.toScreen(n.x, n.y);
      const rr = this.hitRadius(n, touch);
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

  // 先点后线。悬停提示和实际点开必须指向同一个对象。
  private targetAt(x: number, y: number, touch = false) {
    const node = this.hit(x, y, touch);
    return { node, edge: node ? null : this.hitEdge(x, y) };
  }

  private clearHover(): boolean {
    const changed = this.hoverId != null || this.hoverEdge != null;
    this.hoverId = null;
    this.hoverEdge = null;
    if (this.announcement.textContent) this.announcement.textContent = "";
    this.canvas.style.cursor = "";
    return changed;
  }

  private onLeave = (): void => {
    if (this.clearHover()) this.draw();
  };

  private endPress(): void {
    if (this.press?.moved && this.press.node) {
      this.press.node.fx = null;
      this.press.node.fy = null;
      this.alphaTarget = 0;
    }
    this.press = null;
    this.canvas.classList.remove("kmp-net--panning");
  }

  private cancelGesture(): void {
    this.endPress();
    this.pinch = null;
    const ids = Array.from(this.pointers.keys());
    this.pointers.clear();
    for (const id of ids) {
      if (this.canvas.hasPointerCapture?.(id)) this.canvas.releasePointerCapture(id);
    }
  }

  private onBlur = (): void => {
    this.cancelGesture();
    this.onLeave();
  };

  private onCancel = (ev: PointerEvent): void => {
    if (this.pointers.has(ev.pointerId)) this.onBlur();
  };

  private onDown = (ev: PointerEvent): void => {
    if (ev.button !== 0 || this.dead) return;
    const p = this.localPoint(ev);
    this.pointers.set(ev.pointerId, p);
    if (ev.isTrusted) this.canvas.setPointerCapture?.(ev.pointerId);
    if (this.pointers.size > 1) {
      this.endPress();
      this.onLeave();
      const m = this.pinchMetrics();
      if (m) this.pinch = { dist: Math.max(1, m.dist), scale: this.scale };
      return;
    }

    const touch = ev.pointerType === "touch";
    const { node, edge } = this.targetAt(p.x, p.y, touch);
    this.press = { ...p, node, edge: edge?.e ?? null, tolerance: touch ? 7 : 3, moved: false };
  };

  private onMove = (ev: PointerEvent): void => {
    if (this.dead) return;
    if (this.pointers.size === 0) {
      if (ev.pointerType !== "mouse") return;
      // 详情浮卡、侧栏可能盖在画布上，只测坐标会穿透到下方的节点。
      if (ev.target !== this.canvas || ev.buttons) {
        if (this.hoverId != null || this.hoverEdge) this.onLeave();
        return;
      }
      const { x, y } = this.localPoint(ev);
      if (x < 0 || y < 0 || x > this.W || y > this.H) return this.onLeave();
      const { node, edge } = this.targetAt(x, y);
      const id = node?.id ?? null;
      if (id === this.hoverId && edge?.e === this.hoverEdge?.e &&
          edge?.x === this.hoverEdge?.x && edge?.y === this.hoverEdge?.y) return;
      this.hoverId = id;
      this.hoverEdge = edge;
      this.canvas.style.cursor = edge ? "help" : node ? "pointer" : "";
      this.draw();
      return;
    }

    const previous = this.pointers.get(ev.pointerId);
    if (!previous) return;
    const p = this.localPoint(ev);
    this.pointers.set(ev.pointerId, p);
    if (this.pinch) {
      const m = this.pinchMetrics();
      if (!m) return;
      this.zoomAt(m.cx, m.cy, this.pinch.scale * Math.max(1, m.dist) / this.pinch.dist);
      return;
    }

    const press = this.press;
    if (!press) return;
    const from = press.moved ? previous : press;
    const node = press.node;
    if (!press.moved) {
      if (Math.hypot(p.x - press.x, p.y - press.y) <= press.tolerance) return;
      press.moved = true;
      this.userMoved = true;
      this.clearHover();
      this.canvas.classList.add("kmp-net--panning");
      if (node) {
        this.resetLayout();
        this.alphaTarget = P.dragAlpha;
        this.alpha = Math.max(this.alpha, P.dragAlpha);
        this.kick();
      }
    }

    // 按最初抓住的位置移动，手指落在圆点边缘时不会突然跳到圆心。
    const dx = p.x - from.x;
    const dy = p.y - from.y;
    if (node) {
      node.x += dx / this.scale;
      node.y += dy / this.scale;
      node.fx = node.x;
      node.fy = node.y;
    } else {
      this.panX += dx;
      this.panY += dy;
      this.kick();
    }
  };

  private onUp = (ev: PointerEvent): void => {
    if (!this.pointers.delete(ev.pointerId)) return;
    // 捏合后的最后一根手指松开时也不算点击。
    if (this.pinch) {
      if (!this.pointers.size) this.pinch = null;
      return;
    }
    const press = this.press;
    this.endPress();
    this.onLeave();
    if (!press || press.moved) return;
    const p = this.localPoint(ev);
    if (Math.hypot(p.x - press.x, p.y - press.y) > press.tolerance) return;
    const { node, edge } = press;
    if (node) this.opts.onPick?.(node.id);
    else if (edge?.type === "bridge" && edge.cardId) this.opts.onPickEdge?.(edge.cardId);
    else if (edge?.type === "similar") this.opts.onPickSimilar?.(edge.s.id, edge.t.id, edge.sim ?? 0);
    else {
      if (this.focusId != null) this.focus(null, false);
      this.opts.onClear?.();
    }
  };

  private hideZoom = (): void => {
    window.clearTimeout(this.zoomTimer);
    this.zoomBadge.hidden = true;
  };

  private showZoom(): void {
    window.clearTimeout(this.zoomTimer);
    this.zoomBadge.textContent = this.percent.format(this.scale);
    this.zoomBadge.hidden = false;
    this.zoomTimer = window.setTimeout(this.hideZoom, 1000);
  }

  private zoomAt(sx: number, sy: number, scale: number): void {
    this.userMoved = true;
    const w = this.toWorld(sx, sy);
    this.scale = Math.min(4.2, Math.max(this.minScale, scale));
    this.panX = sx - this.W / 2 - w.x * this.scale;
    this.panY = sy - this.H / 2 - w.y * this.scale;
    this.showZoom();
    this.kick();
  }

  private onWheel = (ev: WheelEvent): void => {
    ev.preventDefault();
    this.cancelGesture();
    this.clearHover();
    const rect = this.canvas.getBoundingClientRect();
    const unit = ev.deltaMode === 1 ? 16 : ev.deltaMode === 2 ? this.H : 1;
    this.zoomAt(ev.clientX - rect.left, ev.clientY - rect.top, this.scale * Math.pow(1.0015, -ev.deltaY * unit));
  };

  // 键盘预览沿用悬停高亮，不改变已打开的卡片。Tab 离开即恢复原来的选中态。
  private onKey = (ev: KeyboardEvent): void => {
    if (!this.nodes.length || this.pointers.size || ev.defaultPrevented || ev.isComposing ||
        ev.ctrlKey || ev.altKey || ev.metaKey || (ev.shiftKey && ev.key !== "+")) return;
    if (document.querySelector("dialog[open],.kmp-modal-mask,.kmp-ctxmenu,.img-lb")) return;
    const id = this.hoverId ?? this.focusId;
    const current = id == null ? null : this.byId.get(id);
    if (ev.key === "0") {
      ev.preventDefault();
      this.resetView();
      this.showZoom();
      return;
    }
    if (ev.key === "+" || ev.key === "=" || ev.key === "-") {
      ev.preventDefault();
      this.hoverEdge = null;
      let p = current ? this.toScreen(current.x, current.y) : { x: this.W / 2, y: this.H / 2 };
      if (p.x < 0 || p.y < 0 || p.x > this.W || p.y > this.H) p = { x: this.W / 2, y: this.H / 2 };
      this.zoomAt(p.x, p.y, ev.key === "-" ? this.scale / 1.2 : this.scale * 1.2);
      return;
    }
    const dx = ev.key === "ArrowLeft" ? -1 : ev.key === "ArrowRight" ? 1 : 0;
    const dy = ev.key === "ArrowUp" ? -1 : ev.key === "ArrowDown" ? 1 : 0;
    const activate = ev.key === "Enter" || ev.key === " ";
    if (!dx && !dy && !activate) return;
    ev.preventDefault();
    if (activate && current) {
      if (!ev.repeat) this.opts.onPick?.(current.id);
      return;
    }
    // 首次使用从画布中心最近的节点开始，之后优先沿箭头方向找邻近点。
    const origin = current ?? this.toWorld(this.W / 2, this.H / 2);
    let best = Infinity;
    let next: NetNode | undefined;
    for (const n of this.nodes) {
      const x = n.x - origin.x, y = n.y - origin.y;
      if (current && x * dx + y * dy <= 0) continue;
      const side = current ? x * dy - y * dx : 0;
      const score = x * x + y * y + 3 * side * side;
      if (score < best) {
        next = n;
        best = score;
      }
    }
    if (!next) return;
    const p = this.toScreen(next.x, next.y);
    if (p.x < 28 || p.y < 44 || p.x > this.W - 28 || p.y > this.H - 44) {
      this.userMoved = true;
      this.panX += this.W / 2 - p.x;
      this.panY += this.H / 2 - p.y;
    }
    this.clearHover();
    this.hoverId = next.id;
    this.announcement.textContent = next.disp;
    this.draw();
  };

  /** 开关"相似连线"（工具栏第 4 颗）。返回新状态。 */
  toggleSimilar(): boolean {
    this.clearHover();
    this.showSimilar = !this.showSimilar;
    this.updateVisible();
    this.pushOffEdges();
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
    this.clearHover();
 // ★ 2026-11-12：这一对既然已经有桥卡了，那根"还只是候选"的虚线就该退场。
    //   留着的后果是同一对卡上虚实两根叠在一起，用户分不清哪根是"已经有了"。
    this.edges = this.edges.filter(
      (x) => !(x.type === "similar" && ((x.s === sa && x.t === sb) || (x.s === sb && x.t === sa))),
    );
    this.edges.push({ s: sa, t: sb, type: "bridge", cardId });
    if (this.showSimilar) this.stopWorker();
    this.separated.delete(true);
    this.updateVisible();
    sa.deg++;
    sb.deg++;
    this.updateCoreLabels();
    this.draw();
    return true;
  }

  /**
   * 只换掉"相似连线"这一批边，**不动布局、不动视野**。
   *
 * ★ 2026-11-12。他原话：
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
    this.clearHover();
    const fixed = this.edges.filter(e => e.type !== "similar");
    const bridges = new Set<string>();
    for (const e of fixed) if (e.type === "bridge") bridges.add(pairKey(e.s.id, e.t.id));

    const start = fixed.length;
    for (const e of edges) {
      if (e.origin !== "similar") continue;
      const s = this.byId.get(e.src);
      const t = this.byId.get(e.dst);
      if (!s || !t || s === t || bridges.has(pairKey(s.id, t.id))) continue;
      fixed.push({ s, t, type: "similar", sim: typeof e.weight === "number" ? e.weight : 0 });
    }
    const added = fixed.length - start;
    // 向量补算经常返回完全相同的连线。权重只影响气泡，顺序或端点变化才影响布局。
    // 不可见的 own 边可能排在候选之后，换边时它们移到前面不改变任何几何关系。
    const previous = this.edges.filter(e => e.type !== "own");
    let cursor = 0;
    const unchanged = fixed.length === this.edges.length && fixed.every(e => {
      if (e.type === "own") return true;
      const old = previous[cursor++];
      return old.s === e.s && old.t === e.t;
    });
    if (!unchanged) {
      if (this.showSimilar) this.stopWorker();
      this.separated.delete(true);
    }
    this.edges = fixed;
    this.updateVisible();
    this.draw();
    return added;
  }

  /** 原地更新标题和重名序号，保留缩放、平移和拖动后的位置。 */
  refreshLabels(id?: number, title?: string): void {
    const node = id == null ? null : this.byId.get(id);
    if (node && title) node.label = title;
    this.numberLabels();
    this.draw();
  }
}
