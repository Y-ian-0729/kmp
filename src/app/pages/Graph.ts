// KMP 知识图谱页（#/graph）
//
// 只有一张图：**卡片网络**（Canvas 2D + d3 式物理），取代原「六镜」。
//
// 为什么把六镜拆掉（2026-10-20 master 裁决）：
//   · 主题图谱依赖「先有主题才有图」，全库只有 1 个主题 0 个成员 —— 实际是空的；
//   · 层级树依赖 parent_id，全库只有 6 条非空 —— 同样画不出东西；
//   · 问题树 / 技能路径 / 论证本来就是占位文案，从来没有真实数据；
//   · 时间线是唯一有真数据的，已移到「卡片」模块（`#/cards` → Timeline）。
//   ⇒ 与其留四个空镜头让用户以为功能坏了，不如只留一张真的能用的图。
//
// 数据源不变：`graph_get`（节点 + 后端派生边）。正文不随图下发，抽屉打开时按 id 单取。
// 交互：拖节点（邻居被物理带走）/ 拖空白平移 / 滚轮缩放 / 单击开详情 / 悬停高亮邻域。

import { invoke } from "@tauri-apps/api/core";
import { errText, t } from "../locale";
import { backToLinkedCard } from '../learning';
import { confirmCardLeave, hasCardDraft, watchCardDraft } from '../card-draft';
import { openCardEditor, openModal } from "../card-menu";
import { beginCardLookup, closeCardDetail } from "../components/CardDetail";
import { getSearchBarActions, setSearchBarCompact } from "../components/SearchBar";
import { setIcon, type IconName } from "../icons";
import { log as log } from "../log";
import { GraphNetwork } from "./graph/net-render";
import "./graph/graph.css";

// 后端返回的图谱结构（与 graph.rs 对齐）
export interface GraphNode {
  id: number;
  code: string;
  title: string;
  summary: string;
  /**
   * 正文**不在**图谱载荷里（2026-09-23）。
   *
   * 实测全库 body_md 合计 383,189 字符，JSON 后约 1.10 MB，占载荷约 90%；
   * 而组网/树/时间线三镜**一个字段都不用它** —— 唯一消费点是详情抽屉的编辑框。
   * 改成抽屉打开时按 id 单取（`graph_node_body`），载荷降到约 0.13 MB。
   */
  /**
   * `category` = 谱系兜底球（只在某个学科**没有**学科卡时才出现）；
   * `knowledge` = 卡片（**三种都是卡片**：学科卡 / 单关键词卡 / 多关键词卡）。
   *
 * ★ 2026-11-12 · ：名词点从图上撤掉了。
   * 以前还有个 `tree` 值代表“学科名词树上的一个名词点”，现在名词只在后台算位置，
   * 图上只要是点就一定是能点开看解释的卡片。
   */
  node_type: 'category' | 'knowledge';
  /** 卡片细分（★ 2026-11-12 新增）：`subject` 学科卡 / `single` 单关键词卡 /
   *  `multi` 多关键词卡 / 空串 = 不是卡片（谱系兜底球）。
   *
   *  为什么要这个字段：三种点**长得不一样**（学科卡青绿最大、单关键词卡橙、
   *  多关键词卡紫且带一圈细环），但 `node_type` 只有 `knowledge` 一个值，
   *  单靠它分不出“这是哪种卡”。 */
  card_kind?: string;
  parent_id: number | null;
  category_id: number | null;
  depth: number;
  got: boolean;
  starred: boolean;
  path_label: string;
  created_at: number;
  // 阶段 F：记忆体系元数据
  kind_tags: string;
  /** **概念关键词**（V15）：这张卡讲的是哪些概念本身。图谱据此建 `keyword` 边 ——
   *  这是唯一表达真实语义的连线来源。旧卡为空数组。 */
  keywords: string[];       // 逗号分隔: question/answer/concept/claim/evidence/card
  mastery: string;         // new/learning/mastered
  /** **谱系代号**（V17 · 2026-10-21）：这张卡属于哪个 ISCED-F 2013 窄域（如 `["061"]`）。
 * 一张卡**只挂一个**（「只挂一个（票数最多的）」）。
   *  **只做分组/上色，默认不参与建边**；选项打开时后端才追加 `origin='domain'` 的灰点线。 */
  domains?: string[];
  /** 谱系代号的**显示名**（后端用内嵌的 29 个 ISCED 常量翻译好再下发，与 `domains` 一一对应）。
   *  为什么不由前端自己翻：29 个名字只存在于 Rust 侧常量里，前端再抄一份必然漂移。 */
  domain_labels?: string[];
  /** 这张卡/这个名词在学科名词树里的**真实路径**，如 `信息与通信技术/软件工程/编程语言/Python`。
   *
 * 为什么需要（拍板 A）：图上只画"有卡的名词"，中间那几层被藏掉了，
   *  看着像"Python 直接属于信息与通信技术"。真实位置得能在抽屉里查到，否则就是骗人。
   *  空 = 没落位 / 不参与（动作卡、多关键词卡）。 */
  tree_path?: string;
}

export interface GraphEdge {
  src: number;
  dst: number;
  rel_type: string;
 // ★ 2026-11-12新增 'card'：卡片之间的层级边（卡→卡、学科卡→卡）。
 // 第 3 条要求它们「变成一样的线」，前端统一按普通层级线画。
  // 旧的 'tree'（学科名词树的枝）已随名词点一起撤掉。
  origin: string; // 'hierarchy' | 'explicit' | 'keyword' | 'domain' | 'card'
  // 2026-10-21：'related' 已从后端删除 —— 它把「同一次圈选」当成「同一类」，
  // 于是 16 张材料卡和 MiniMax 订阅套餐被串成一条长链（master 报的「完全错误的分类」）。
  // 旧数据里可能还有这个 origin，前端仍按普通层级线画，不再特判。
  /**
   * 关系强度。**仅显式关系**（`origin='explicit'`，即 `graph_edge` 表里有行）有值；
   * 派生的层级/谱系边后端返回 `null`（库里没有对应行，权重无从谈起）。
   *
   * 2026-09-22：后端此前根本没查这个字段，前端也就无从编辑 ⇒
   * `edge_update_weight` 命令虽在、却没有任何入口，权重恒为写入时的 1.0。
   */
  weight: number | null;
  /** 仅 `origin='keyword'` 有值：两张卡共享的概念。悬停连线时显示「因为 CPU」。 */
  shared_words?: string[];
}

export interface GraphData {
  nodes: GraphNode[];
  edges: GraphEdge[];
}

/** 显式关系类型闭集（阶段 F；与后端 graph.rs REL_TYPES 一一对应）。 */
function relTypes(): { key: string; label: string }[] {
  return [
    { key: 'parent', label: t('graph.REL_TYPES.01') },
    { key: 'child', label: t('graph.REL_TYPES.02') },
    { key: 'related', label: t('graph.REL_TYPES.03') },
    { key: 'decompose', label: t('graph.REL_TYPES.04') },
    { key: 'answer', label: t('graph.REL_TYPES.05') },
    { key: 'link', label: t('graph.REL_TYPES.06') },
    { key: 'prerequisite', label: t('graph.REL_TYPES.07') },
    { key: 'support', label: t('graph.REL_TYPES.08') },
    { key: 'rebut', label: t('graph.REL_TYPES.09') },
  ];
}

/** kind 标签闭集（与后端校验一致）。 */
const KIND_TAGS = ['question', 'answer', 'concept', 'claim', 'evidence', 'card'];



export class GraphPage {
  private root: HTMLElement;
  private data: GraphData | null = null;
  /** 卡片或抽屉关闭后清除。鼠标临时经过的节点由画布自己管理。 */
  private focusId: number | null = null;
  private pickVersion = 0;
  private loadVersion = 0;
  private initialLocated = false;
  private wantLabels = false;
  private net: GraphNetwork | null = null;
  /**
   * 画布左上角那条「临时话」小条。
   *
 * ★ 2026-11-19（「我不想要这一部分」+ m08156「可以有，但是不要占这么多空间」+
   *   m08157 拍板方案 A）：原来画布顶上有一条常驻行，左边写「44 节点 · 3 学科 · 40 关键词」，
   *   右边放四颗按钮，还兼着三种临时提示（加载失败 / 正在重新绘制… / 重新绘制失败）。
   *   现在按钮已经搬去搜索栏那一行，而那行数字 master 明确不要了 ——
   *   于是整行拆掉，只把**临时话**留下，改成浮在画布左上角的一条小标签：
   *   平时 `hidden`（一个字都不占），有话说时才出现，说完自己消失。
   *
   * ⚠ 不要把它塞进 `#vault-graph-content`：`load()` 每次都会 `container.textContent=''`，
   *   它会被一起清掉。挂在本页 `wrap` 上、绝对定位盖在画布之上，才是稳的。
   */
  private toastEl: HTMLElement | null = null;
  /** 「临时话」自动收起的定时器（`ok` 态用；连点几下时后一次要顶掉前一次）。 */
  private toastTimer: number | null = null;
  /**
   * 「相似连线」开关的**用户意图**。
   *
 * ★ 2026-11-12：以前这个状态只活在画布对象里，而「刷新」会
   *   重建画布（`new GraphNetwork`）⇒ 按钮还是亮的绿底、线却全没了，
   *   再点一次反而把它关掉。用户看到的是「点了没用，再点还是没用」。
   *   现在把意图记在这儿，重建画布后按它恢复。
   */
  private wantSimilar = false;
  /** 「相似连线」那颗按钮（重建画布后要按 `wantSimilar` 恢复它的绿底）。 */
  private simBtn!: HTMLButtonElement;
  private labelBtn!: HTMLButtonElement;
  private refreshBtn!: HTMLButtonElement;
  private vectorVersion = 0;
  /**
   * 本页是否已经被换走（`unmount()` 之后为 true）。
   *
 * ★ 2026-11-12（拍板的 F 项）：`runRedraw` 会每 2 秒问一次
   *   「还剩几张没排完」，最长问 10 分钟，问完直接 `await this.load()`。
   *   以前这条链**没有任何退出判据** —— 用户切到别的页面后它照样跑完，
   *   `load()` 又会往早已换掉的容器里新建一个画布引擎（白耗电，且旧引擎
   *   的动画循环从此没人能停）。现在每个异步回合开头都先看这个标记。
   */
  private disposed = false;
  /**
   * 四颗功能键被搬去搜索栏那一行之后，它们在**本页**留下的空壳（`null` = 没搬）。
   *
   * ★ 2026-11-19（master「图谱区的功能键按钮与搜索框放在同一行」）：
   *   按钮的 DOM 归搜索栏的插槽，但它的**行为**（点一下重画/重判）属于本页 ——
   *   所以拆成两件事：按钮元素由本页建、挂到插槽；本页只记一个"卸下来时摘走什么"的锚点。
   *   ⛔ 不要把按钮建进 `wrap` 再 `appendChild` 搬走：搬走之后 `wrap` 里是空的，
   *      `this.root.textContent=''` 清的是 `wrap`，插槽里那份**清不到**（切页残留）。
   */
  private barInSlot: HTMLElement | null = null;
  /**
   * 左下角那条「有几张卡只有记录、没有文件」的提示条。
   *
   * ★ 2026-11-27（master 方案 B）：图谱以前只读数据库，不核对磁盘 ——
   *   数据库里有行、磁盘上却没有 `.md` 的卡照样画成一个点，点开永远打不开。
   *   现在这类点**根本不画**，但也不能悄悄瞒着人，所以左下角常驻一句话说清数目，
   *   点它能看清单。挂在 `wrap` 上而不是画布里（`load()` 会清画布）。
   */
  private ghostEl: HTMLElement | null = null;
  /** 本次被隐藏的「只有记录、没有文件」的节点（清单用）。 */
  private ghostNodes: GraphNode[] = [];

  constructor(container: HTMLElement, private readonly initialCode: string | null = null) {
    this.root = container;
    this.render();
    this.load();
    // 无头验证挂钩（2026-09-23）：canvas 里没有可被选择器点中的节点元素，改成按 id 选中。
    // 与既有的 `window.__labInvokeLog` 同属测试面，不影响生产行为。
    (window as unknown as Record<string, unknown>).__kmpGraphPick = (id: number) => this.selectNode(id);
 // 无头验证挂钩（2026-11-12 · ）：交出桥卡线/相似线的屏幕中点，
    // 让"点线"只点一次就能验 —— 不要再靠全画布扫描（那样会把界面拖死）。
    (window as unknown as Record<string, unknown>).__kmpEdgeProbe = () => this.net?.edgeMidpoints() ?? [];
 // 无头验证挂钩（2026-11-18 · 「做，pad16」）：交出「点离不相连的线有多远」。
    // 抬开效果靠截图验不了（像素判据会把标签文字、白描边误判成线），只能问渲染器本身。
    (window as unknown as Record<string, unknown>).__kmpEdgeGap = () =>
      this.net?.edgeGapProbe() ?? null;
    window.addEventListener('keydown', this.onKeyDown);
    this.root.addEventListener('kmp-card-detail', this.onCardDetail);
    this.root.addEventListener('kmp-graph-locate', this.onLocate);
  }

  private setFocus(id: number | null, center = false) {
    this.focusId = id;
    this.net?.focus(id, center);
  }

  // 卡内点关键词、追问、返回或从搜索打开时，也跟随实际显示的卡片。
  private onCardDetail = (event: Event) => {
    const code = (event as CustomEvent<string | null>).detail;
    if (code != null) this.root.querySelector('.vault-graph__drawer')?.remove();
    const node = code ? this.data?.nodes.find(n => n.code === code) : null;
    this.setFocus(node?.id ?? null);
  };

  private onLocate = async (event: Event) => {
    const code = (event as CustomEvent<string>).detail;
    const version = this.pickVersion;
    if (!await confirmCardLeave() || this.disposed || version !== this.pickVersion) return;
    const target = this.data?.nodes.find(n => n.code === code);
    if (!target) {
      this.setToast(t('learn.noNode'), 'error');
      return;
    }
    this.pickVersion++;
    closeCardDetail(this.root);
    this.setFocus(target.id, true);
  };

  private async clearSelection() {
    const version = ++this.pickVersion;
    if (this.root.querySelector('.detail-panel, .vault-graph__drawer')) {
      // 画布已收到取消选中的点击。编辑没有结束时，先保留这张卡的高亮。
      if (hasCardDraft()) this.setFocus(this.focusId);
      if (!await confirmCardLeave() || !this.isCurrent(version)) return;
    }
    const returnFocus = this.root.querySelector('.vault-graph__drawer')?.contains(document.activeElement);
    this.beginSelection(null);
    if (returnFocus) this.root.querySelector('canvas')?.focus({ preventScroll: true });
  }

  /**
   * Esc 关闭：卡片面板优先，其次是抽屉。
   *
   * 为什么挂在这里：卡片面板和图谱抽屉都是本页自己弹出来的浮层，
   * 而 `CardList` 的 Esc 只挂在卡片页 —— 在图谱页按 Esc 此前**什么都没发生**，
   * 面板盖住整块画布、只能靠点右上角的小叉跑掉。
   */
  private onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== 'Escape' || e.defaultPrevented || e.isComposing || e.keyCode === 229 ||
        e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    if (document.querySelector('dialog[open],.kmp-modal-mask,.kmp-ctxmenu,.img-lb')) return;
    if (!this.root.querySelector('.detail-panel, .vault-graph__drawer')) {
      if (e.target instanceof HTMLElement && e.target.matches('input, textarea, [contenteditable="true"]')) return;
      if (this.initialCode && backToLinkedCard()) return;
    }
    void this.clearSelection();
  };

  private render() {
    // ⚠ 先摘再清：按钮此刻在**搜索栏的插槽**里，不在下面这棵子树里。
    this.detachBar();
    this.root.textContent = '';
    const wrap = document.createElement('div');
    wrap.className = 'vault-graph';

    // ── 画布左上角那条「临时话」小条 ──────────────────────────────────────
    //
 // ★ 2026-11-19（/ m08156 / m08157 拍板方案 A）：
    //   画布顶上那条常驻行（左边统计、右边按钮）**整条拆掉**了。
    //   拆掉的是"平时一直占着 54px 的那一行"，不是"临时要说的话"：
    //   加载失败、正在重新绘制…还剩 N 张、重新绘制失败、刚生成一张联系卡，
    //   这四句话仍然必须说 —— 只是改成浮在画布左上角，说完就收。
    //
    //   `hidden` 初值是 `true`：没有话说的时候它连 1px 都不占（这是 master
    //   要的"不要占这么多空间"）；`pointer-events:none` 见样式，免得挡住
    //   画布左上的节点拖不动。
    const toast = document.createElement('div');
    toast.className = 'vault-graph__toast';
    toast.hidden = true;
    toast.setAttribute('role', 'status');
    this.toastEl = toast;

    // ── 画布左下角：「有 N 张卡只有记录、没有文件」────────────────────────
    //
    // ★ 2026-11-27（master 方案 B）：这类卡在图上已经被**隐藏**（见 `load()`），
    //   但隐藏本身不能是"偷偷删掉" —— 左下角常驻一句实话，点开能看清单。
    //   和 `toast` 一样挂在本页 `wrap` 上：`load()` 清的是画布内部，清不到这里。
    const ghost = document.createElement('button');
    ghost.type = 'button';
    ghost.setAttribute('aria-haspopup', 'dialog');
    ghost.className = 'vault-graph__ghost';
    ghost.hidden = true;
    ghost.addEventListener('click', () => this.showGhostList());
    this.ghostEl = ghost;

    // 按钮仍在搜索栏右侧。窄窗口收起文字时保留可访问名称和键盘提示。
    const actions = document.createElement('div');
    actions.className = 'vault-graph__actions';
    actions.setAttribute('role', 'group');
    actions.setAttribute('aria-label', t('nav.graph'));
    const action = (icon: IconName, title: string, hint = title) => {
      const button = document.createElement('button');
      button.className = 'vault-graph__refresh';
      button.type = 'button';
      button.title = hint;
      button.setAttribute('aria-label', title);
      button.setAttribute('aria-controls', 'vault-graph-content');
      const glyph = document.createElement('span');
      glyph.className = 'vault-graph__refresh-icon';
      glyph.setAttribute('aria-hidden', 'true');
      setIcon(glyph, icon);
      const text = document.createElement('span');
      text.className = 'vault-graph__action-label';
      text.textContent = title;
      button.append(glyph, text);
      actions.appendChild(button);
      return button;
    };
    this.labelBtn = action('cards', t('graph.render.01'));
    this.labelBtn.addEventListener('click', () => {
      if (!this.net) return;
      this.wantLabels = this.net.toggleAllLabels();
      this.syncToggles();
    });

    this.simBtn = action('link', t('graph.simText.01'), t('graph.render.02'));
    this.simBtn.addEventListener('click', () => {
      if (!this.net) return;
      if (this.toastEl?.dataset.source === 'similar') this.clearToast();
      this.wantSimilar = this.net.toggleSimilar();
      this.syncToggles();
      this.resetVectorStatus();
      if (this.wantSimilar) void this.ensureVectors();
    });
    this.syncToggles();

    // 刷新只读本地数据并恢复全景，重新绘制涉及模型调用，必须先确认。
    this.refreshBtn = action('refresh', t('graph.render.04'), t('graph.render.03'));
    this.refreshBtn.addEventListener('click', () => {
      if (this.refreshBtn.getAttribute('aria-busy') !== 'true') void this.load();
    });
    const redraw = action('tree', t('graph.redrawText.01'), t('graph.render.05'));
    redraw.setAttribute('aria-haspopup', 'dialog');
    redraw.addEventListener('click', async () => {
      if (redraw.getAttribute('aria-busy') === 'true') return;
      redraw.setAttribute('aria-busy', 'true');
      try {
        await this.runRedraw(redraw);
      } finally {
        redraw.removeAttribute('aria-busy');
      }
    });

    const content = document.createElement('div');
    content.className = 'vault-graph__content';
    content.id = 'vault-graph-content';
    wrap.appendChild(content);
    // 小条挂在画布**之后**（同一个定位祖先里），绝对定位盖在画布左上角。
    wrap.appendChild(toast);
    // 左下角那条「有 N 张卡只有记录、没有文件」同理，只是贴左下。
    wrap.appendChild(ghost);

    this.root.appendChild(wrap);

    // ── 四颗按钮放哪：优先搜索栏右侧插槽（与搜索框同一行）──────────────────
    //
 // ★ 2026-11-19（原话「将图谱区的功能键按钮与搜索框放在同一行，
    //   搜索框不需要这么长」）。为什么要跨出本页的容器：搜索栏是 `.app-main` 的
    //   常驻兄弟节点，**不在本页子树里** —— 想和它同行，只能把按钮挂进它。
    //
    // 取不到插槽（搜索栏被隐藏/还没建）就退回本页顶上一行：宁可回到旧位置，
    // 也不能让四颗按钮消失 —— 那是本页唯一的"刷新/重画/显示标签"入口。
 // ★ 2026-11-19（方案 A）：这条退路**不再常驻** ——
    //   只有在取不到插槽的那一刻才把这一行插进 DOM，正常路径下页面里
    //   除了画布什么都没有（那是 master 要的"不要占这么多空间"）。
    const slot = getSearchBarActions();
    if (slot) {
      slot.appendChild(actions);
      this.barInSlot = actions;
 // ★ 2026-11-19（「搜索框不需要这么长」）：只有图谱页把搜索框收窄
      //   —— 别处（卡片区、设置…）的搜索框宽度保持原样。切页时在 `unmount()` 里还原。
      setSearchBarCompact(true);
    } else {
      const fallback = document.createElement('div');
      fallback.className = 'vault-graph__bar';
      fallback.appendChild(actions);
      wrap.insertBefore(fallback, content);
      this.barInSlot = null;
    }
  }

  private detachBar(): void {
    setSearchBarCompact(false);
    this.barInSlot?.remove();
    this.barInSlot = null;
  }

  private syncToggles(): void {
    for (const [button, active] of [[this.labelBtn, this.wantLabels], [this.simBtn, this.wantSimilar]] as const) {
      button.classList.toggle('active', active);
      button.setAttribute('aria-pressed', String(active));
    }
  }

  private setLoading(container: HTMLElement, loading: boolean): void {
    container.setAttribute('aria-busy', String(loading));
    this.refreshBtn.setAttribute('aria-busy', String(loading));
    this.refreshBtn.setAttribute('aria-disabled', String(loading));
    this.simBtn.disabled = this.labelBtn.disabled = loading || !this.net;
  }

  private resetVectorStatus(): void {
    this.vectorVersion++;
    this.simBtn.removeAttribute('aria-busy');
    this.simBtn.querySelector('.vault-graph__action-label')!.textContent = t('graph.simText.01');
  }

  /**
   * 往画布左上角那条小条里写一句临时话。
   *
   * `state` 只有三种，样式跟着变（见 `.vault-graph__toast[data-state]`）：
   *   · `'busy'` —— 正在干一件事（加载中 / 重新绘制中），钉子一样留着，
   *     **不自动收**：它要说的是"还没完"，自己消失就等于骗人。
   *   · `'error'` —— 出错了（加载失败 / 重新绘制失败），同样不自动收，
   *     等下一次成功覆盖它或者用户离开页面。
   *   · `'ok'` —— 一句话通知（比如"已生成联系卡"），5 秒后自己收。
   *
   * ⚠ 这里必须给 `dataset.state` 一个确定值：只有 `'error'` 才变红字，
   *   换成 `'ok'`/`'busy'` 时一定要把旧的 `error` 抹掉，否则红字会一直留着。
   */
  private setToast(text: string, state: 'busy' | 'error' | 'ok', source = ''): void {
    const el = this.toastEl;
    if (!el || this.disposed) return;
    if (this.toastTimer != null) {
      window.clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    el.textContent = text;
    el.dataset.state = state;
    el.dataset.source = source;
    el.hidden = text.trim() === '';
    if (state === 'ok' && !el.hidden) {
      this.toastTimer = window.setTimeout(() => {
        this.toastTimer = null;
        // 页面可能已经被换走 —— 那时 `toastEl` 指向的元素早就不在文档里了。
        if (this.disposed) return;
        this.clearToast();
      }, 5000);
    }
  }

  /** 收掉那条小条（回到"一个字都不占"的状态）。 */
  private clearToast(): void {
    if (this.toastTimer != null) {
      window.clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    const el = this.toastEl;
    if (!el) return;
    el.hidden = true;
    el.textContent = '';
    delete el.dataset.state;
    delete el.dataset.source;
  }

  private async load() {
    if (this.disposed) return;
    const container = this.root.querySelector<HTMLElement>('#vault-graph-content');
    if (!container) return;
    const version = ++this.loadVersion;
    this.setLoading(container, true);
    this.resetVectorStatus();
    this.clearToast();
    if (this.ghostEl) this.ghostEl.hidden = true;
    if (!this.root.querySelector('.detail-panel, .vault-graph__drawer')) {
      this.pickVersion++;
      this.beginSelection(null);
    }
    this.clearNetwork();
    container.textContent = '';
    const skel = document.createElement('div');
    skel.className = 'vault-graph__skel';
    skel.setAttribute('role', 'status');
    skel.textContent = t('graph.load.01');
    container.appendChild(skel);

    try {
      const data = await invoke<GraphData>('graph_get');
      // 等数据的这一两百毫秒里用户可能已经切走了 —— 那就别再往下画。
      if (this.disposed || version !== this.loadVersion) return;
      // ★ 2026-11-27（master 方案 B）：**先核对磁盘，再画。**
      //
      //   老问题（master 报「重复节点、点不开」）：图谱只读数据库，而卡片的
      //   `.md` 文件是写卡线程异步落的 —— 去重命中或写卡失败时**只有库行、没有文件**。
      //   这类行照样被画成一个点，点开必然找不到卡（`openCardDetailByCode` 只打日志返回 null），
      //   表现就是"点了没反应"。同一段内容先后建两张卡时，还会在图上出现两个一样的点。
      //
      //   现在：拉一次磁盘上真实存在的卡片清单，把「只有库行、没有文件」的节点
      //   **从图上剔除**，并在左下角说清剔了几个。不删任何数据 —— 只是不画出来。
      //   核对失败（比如读盘出错）就**照旧全画**：宁可显示坏点，也不能因为一次辅助查询
      //   把整张图吞掉。
      const kept = await this.dropGhostNodes(data, version);
      if (this.disposed || version !== this.loadVersion) return;
      this.data = kept;
      if (!kept.nodes.some(n => n.id === this.focusId)) this.focusId = null;
      log(
        `[vault:graph] loaded ${kept.nodes.length} nodes, ${kept.edges.length} edges` +
          (this.ghostNodes.length ? `（隐藏 ${this.ghostNodes.length} 个无文件节点）` : ''),
      );
      this.renderGraph();
      if (this.initialCode && !this.initialLocated) {
        this.initialLocated = true;
        const target = kept.nodes.find(n => n.code === this.initialCode);
        if (target) {
          this.setFocus(target.id, true);
          this.setToast(t('learn.graphBack'), 'ok');
        } else this.setToast(t('learn.noNode'), 'error');
      }
    } catch (e) {
      if (this.disposed || version !== this.loadVersion) return;
      this.clearNetwork();
      container.textContent = '';
      const err = document.createElement('div');
      err.className = 'vault-graph__error';
      const message = document.createElement('span');
      message.textContent = t('graph.load.02') + errText(e);
      const retry = document.createElement('button');
      retry.className = 'vault-graph__retry';
      retry.type = 'button';
      retry.textContent = t('panelUI.retry');
      retry.addEventListener('click', () => {
        this.refreshBtn.focus({ preventScroll: true });
        void this.load();
      }, { once: true });
      err.append(message, retry);
      container.appendChild(err);
      // ★ 2026-10-22（补错误态采集时发现的两个真缺陷）：
      //   ① 工具栏左上角那个统计位**永远停在「加载中…」** —— 它只在
      //      `renderGraph()` 末尾被写入，而失败时根本走不到那儿。
      //      用户看到的是「加载中…」+ 中间一句错误，像是还在转圈。
      //   ② 错误文字用 `.vault-graph__error` 的 `--color-accent-ink`（青色）——
      //      那是全站「提示/可点」的颜色，读起来像建议而不像失败。
      //   两处都在这里一并纠正：小条改成明确的「加载失败」，并打上状态标记
      //   供样式与自检识别（自检按 `data-state="error"` 断言，而不是靠读中文）。
      //
 // ★ 2026-11-19（方案 A）：这句话从"画布顶上那一行"搬到了
      //   画布**里面**的左上角小条；画布正中那句红字（`.vault-graph__error`）
      //   照旧保留 —— 一个说"整体什么情况"，一个说"具体什么原因"。
      this.setToast(t('graph.load.03'), 'error');
      console.error('[vault:graph] load failed:', e);
    } finally {
      if (!this.disposed && version === this.loadVersion) this.setLoading(container, false);
    }
  }

  /** 图谱仅需磁盘上的卡片编号。保留分类和无编号节点，核对失败时显示全量。 */
  private async dropGhostNodes(data: GraphData, version: number, request?: number): Promise<GraphData> {
    const stale = () => this.disposed || version !== this.loadVersion ||
      (request != null && request !== this.vectorVersion);
    let onDisk: Set<string>;
    try {
      onDisk = new Set(await invoke<string[]>('list_card_codes'));
    } catch (e) {
      if (stale()) return data;
      this.ghostNodes = [];
      log(`[vault:graph] 核对磁盘失败，照旧全画：` + String(e));
      this.syncGhost();
      return data;
    }

    if (stale()) return data;
    this.ghostNodes = [];
    const keptNodes: GraphNode[] = [];
    for (const n of data.nodes) {
      if (n.node_type === 'knowledge' && n.code && !onDisk.has(n.code)) {
        this.ghostNodes.push(n);
        continue;
      }
      keptNodes.push(n);
    }
    // 被剔掉的节点，连着它的边一起剔 —— 否则会画出指向空处的线。
    if (this.ghostNodes.length) {
      const gone = new Set(this.ghostNodes.map((n) => n.id));
      const keptEdges = data.edges.filter((e) => !gone.has(e.src) && !gone.has(e.dst));
      this.syncGhost();
      return { nodes: keptNodes, edges: keptEdges };
    }
    this.syncGhost();
    return data;
  }

  /** 把「隐藏了几个」写到画布左下角那条上（0 个就藏起来）。 */
  private syncGhost(): void {
    const el = this.ghostEl;
    if (!el) return;
    const n = this.ghostNodes.length;
    if (n <= 0) {
      el.hidden = true;
      el.textContent = '';
      return;
    }
    el.hidden = false;
    el.textContent = t('graph.syncGhost.01', { n: n });
  }

  /** 点左下角那条：把被隐藏的卡列出来，说清它们为什么打不开。 */
  private showGhostList(): void {
    if (!this.ghostNodes.length) return;
    const body = document.createElement('div');
    body.className = 'kmp-modal__text';
    const tip = document.createElement('p');
    tip.textContent =
      t('graph.showGhostList.01');
    body.appendChild(tip);
    const ul = document.createElement('ul');
    ul.className = 'vault-graph__ghost-list';
    const MAX = 30;
    for (const n of this.ghostNodes.slice(0, MAX)) {
      const li = document.createElement('li');
      li.textContent = n.title || t('graph.showGhostList.02', { id: n.id });
      ul.appendChild(li);
    }
    body.appendChild(ul);
    if (this.ghostNodes.length > MAX) {
      const more = document.createElement('p');
      more.textContent = t('graph.showGhostList.03', { p1: this.ghostNodes.length - MAX });
      body.appendChild(more);
    }
    const why = document.createElement('p');
    why.textContent =
      t('graph.showGhostList.04');
    body.appendChild(why);
    openModal({
      title: t('graph.showGhostList.05', { p1: this.ghostNodes.length }),
      content: body,
      actions: [{ label: t('graph.showGhostList.06'), primary: true, run() {} }],
    });
  }

  /**
   * 重新绘制：先问一句（写清要花 token、要等多久），再调命令，然后轮询到待落位归零。
   *
 * 2026-11-11 · 原话：「点击要有一个确认提示，是否进行重新自动绘制，
   * 绘制会消耗少量token，需要等待大约多少时间」。
   * ⇒ 确认框里必须出现两件事：**会花 token**、**大概等多久**。
   *   时间不能编：实测单张约 0.8 秒（19:39 那次 34 张跑了 28 秒），
   *   按「每张 1 秒」给上界，宁可说多了让人有心理准备。
   */
  private async runRedraw(btn: HTMLButtonElement): Promise<void> {
    const label = btn.querySelector('.vault-graph__action-label')!;
    if (btn.disabled) return;
    let willDo = 0;
    try {
      const s = await invoke<{ placed: number; pending: number }>('domain_tree_status');
      willDo = s.placed + s.pending;
    } catch {
      willDo = 0;
    }
    if (this.disposed) return;
    // 一张卡一次请求；判不出数量就按「全部卡片」泛泛地说，绝不编一个具体数字。
    const secs = willDo > 0 ? Math.max(5, willDo) : 30;
    const human = secs >= 60 ? t('graph.human.01', { p1: Math.round(secs / 60) }) : t('graph.human.02', { secs: secs });
 // ★ 2026-11-12（第 3 条）：确认框从系统 `window.confirm` 换成站内 modal。
    const ok = await this.confirmModal({
      title: t('graph.ok.01'),
      desc: willDo > 0 ? t('graph.ok.02', { willDo: willDo, human: human }) : t('graph.ok.03'),
      lines: [
        t('graph.ok.04'),
        t('graph.ok.05'),
      ],
      okText: t('graph.ok.06'),
    });
    if (!ok || this.disposed) return;

    const old = label.textContent ?? t('graph.old.01');
    btn.disabled = true;
    label.textContent = t('graph.runRedraw.01');
 // ★ 2026-11-19（方案 A）：进度话改成画布左上角那条小条。
    //   `'busy'` 态**不自动收** —— 它要说的是"还没完"，自己消失就等于骗人。
    this.setToast(t('graph.runRedraw.02'), 'busy');
    try {
      const n = await invoke<number>('domain_tree_rebuild');
      log(`[vault:graph] redraw started, reset ${n} cards`);
      // 每 2 秒问一次；上限 10 分钟（比确认框里说的上界宽裕很多，防卡死）。
      const deadline = Date.now() + 10 * 60 * 1000;
      while (Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 2000));
        // ★ 2026-11-12（F 项）：用户切走了就别再问了 —— 后台落位线程照常在跑，
        //   它不依赖这个页面；页面没了还每 2 秒问一次纯属白耗电。
        if (this.disposed) {
          log('[vault:graph] 页面已换走，停止追问绘制进度');
          return;
        }
        let pending = -1;
        try {
          const s = await invoke<{ pending: number; placed: number }>('domain_tree_status');
          pending = s.pending;
          this.setToast(t('graph.runRedraw.03', { pending: pending, placed: s.placed }), 'busy');
        } catch {
          // 读状态失败不算失败：落位线程还在后台跑，继续等
        }
        if (pending === 0) break;
      }
      // 重新拉一次图，让用户立刻看到新位置
      await this.load();
      log('[vault:graph] redraw finished');
    } catch (e) {
      log(`[vault:graph] redraw failed: ${String(e)}`);
      // 失败话**不自动收**：它要说的是"这事没成"，得留到用户看见或页面离开。
      this.setToast(t('graph.runRedraw.04') + errText(e), 'error');
    } finally {
      btn.disabled = false;
      label.textContent = old;
    }
  }

  /**
   * 第一次打开「相似连线」时补算关键词向量。
   *
   * 为什么需要这一步：向量是随开机后台算的，但老库升级上来、或者模型第一次跑，
   * 都可能一个都还没有 —— 那时开关打开了却一根线都看不见，用户只会觉得"坏了"。
   * 这里当场补一次（几十个词只要几十毫秒）。算不动就只记日志、不弹错，
   * 因为"没有相似线"不是错误状态。
   */
  private async ensureVectors(): Promise<void> {
    const version = this.loadVersion;
    const request = this.vectorVersion;
    const current = () => !this.disposed && version === this.loadVersion && request === this.vectorVersion && this.wantSimilar;
    this.simBtn.setAttribute('aria-busy', 'true');
    try {
      const st = await invoke<{ ready: boolean; cards: number; uncovered: number }>(
        'keyword_embed_status',
      );
      if (!current()) return;
      if (!st.ready) {
        // ★ 2026-11-20：原来是"只记日志、界面一动不动" —— 用户点了按钮、
        //   按钮还亮了起来（`classList.toggle('active')` 在点击时就执行了），
        //   然后一根线都没有、一句话都没有，这就是"假按钮"。
        //   现在两条路都走：把开关弹回去（按钮不亮 = 没开），
        //   并在页面上说明为什么，而不是只在 devtools 里留一行日志。
        //   平板上这是必然路径：向量模型要 Windows 专用的 onnxruntime.dll，
        //   安卓根本没有这个库，所以「相似连线」在平板上永远不可用。
        this.wantSimilar = false;
        if (this.net?.isSimilarShown()) this.net.toggleSimilar();
        // 按钮自己的高亮也要一起撤 —— 点击那一刻已经 `classList.toggle('active', true)` 过了。
        this.syncToggles();
        log('[vault:graph] 相似连线：模型没载入（缺少随包模型文件），本功能不可用');
        this.setToast(t('graph.ensureVectors.01'), 'error', 'similar');
        return;
      }
      this.simBtn.querySelector('.vault-graph__action-label')!.textContent = t('graph.ensureVectors.02');
      // 现算一次（几十个词只要几十毫秒）。后端是幂等的：已经有的词直接跳过。
      const rep = await invoke<{ added: number; total: number; elapsed_ms: number }>(
        'keyword_embed_ensure',
      );
      if (!current()) return;
      log(`[vault:graph] 向量补算 total=${rep.total} added=${rep.added} ${rep.elapsed_ms}ms`);
 // ★ 2026-11-12：**只换相似边，不重排、不动视野**。
      //   原来这里走的是 `setData()`，而它末尾必然 `settleNow()` → `fitView(true)`，
      //   于是"只是想把藏起来的线显示出来"变成了"整张图跳回全景"。
      //   节点一个都没变，位置就没有任何理由变。
      const fresh = await invoke<GraphData>('graph_get');
      // ★ 2026-11-12（F 项）：切走了就到此为止，别再碰已经不存在的画布。
      if (!current()) return;
      // ★ 2026-11-27（方案 B）：这里也要过一遍同样的"踢掉无文件节点"，
      //   否则 `this.data` 会和画布上真正画着的点对不上 —— `selectNode` 就会
      //   拿一份含有幽灵点的数据去找节点，出现"看着踢掉了、其实还在数据里"。
      const kept = await this.dropGhostNodes(fresh, version, request);
      if (!current()) return;
      this.data = kept;
      const added = this.net?.setSimilarEdges(this.data.edges) ?? 0;
      log(`[vault:graph] 相似连线补上 ${added} 根`);
 // ★ 2026-11-19（方案 A）：`this.updateStat` 已随统计行一起删除。
      //   当年它存在的理由是"数字要和屏幕一致"，现在没有数字了，也就没有撒谎的机会。
      // ★ 2026-12-07（i18n P0-B4 的 C 兜底）：**线少不等于坏了**。
      //   随包嵌入模型是中文词表（`bge-small-zh-v1.5`），日/韩/泰/德/西/法的词
      //   整段切不出来、退化成同一个 `[UNK]` 向量。后端已经把这些词挡掉了
      //   （否则它们两两余弦 1.0，会把图谱连成一团假线球），代价是**这些卡没有相似连线**。
      //   这件事必须说出来 —— 否则非中文用户看到"我的卡之间没有连线"，
      //   只会以为功能坏了，而实际上系统做的正是对的事。
      // ⚠ 用 `'ok'` 不用 `'error'`：这不是错误，是"功能弱一档"。
      //   也**不覆盖**上面 `ready=false` 那条 error —— 那条已经 return 了。
      // ⚠ 只在 `added` 之后说：先把能连的连上，再说"有些连不上"，
      //   顺序反了会让人以为一条都没连上。
      if (st.uncovered > 0) {
        log(`[vault:graph] 有 ${st.uncovered} 个关键词超出中文词表覆盖范围，不参与相似连线`);
        this.setToast(t('graph.ensureVectors.03', { n: st.uncovered }), 'ok', 'similar');
      }
    } catch (e) {
      if (!current()) return;
      log('[vault:graph] 相似连线失败：' + String(e));
      this.setToast(t('cardmenu.openModal.01', { e: errText(e) }), 'error', 'similar');
    } finally {
      if (!this.disposed && request === this.vectorVersion) this.resetVectorStatus();
    }
  }

  /**
   * 点了一根桥卡线 → 打开那张桥卡。
   *
   * 桥卡不是图上节点，手里只有线的 `weight` 里带的卡片 id，没有 `code`；
   * 而打开卡片浮层必须靠 `code` 才能定位 .md 文件。所以先问后端要编号。
   * 查不到就把原因写进日志 —— 绝不"点了没反应"。
   */
  private async openBridgeByCardId(cardId: number): Promise<void> {
    const version = ++this.pickVersion;
    if (!await confirmCardLeave() || !this.isCurrent(version)) return;
    this.beginSelection(null);
    const lookup = beginCardLookup(this.root);
    try {
      const info = await invoke<{ id: number; code: string; title: string }>('bridge_card_info', {
        id: cardId,
      });
      if (!this.isCurrent(version) || !lookup.current()) return;
      const fake: GraphNode = {
        id: info.id,
        code: info.code,
        title: info.title,
        summary: '',
        node_type: 'knowledge',
        parent_id: null,
        category_id: null,
        depth: 1,
        got: false,
        starred: false,
        path_label: '',
        created_at: 0,
        kind_tags: '',
        mastery: 'new',
        keywords: [],
        domain_labels: [],
        domains: [],
        card_kind: 'bridge',
      };
      await this.openCardPanel(fake, version, lookup);
    } catch (e) {
      if (!this.isCurrent(version) || !lookup.current()) return;
      this.setToast(errText(e), 'error');
      log(`[vault:graph] 打开桥卡 #${cardId} 失败：` + String(e));
    }
  }
  /**
   * 点了一根相似线 → 先问一句，确认了才花 token 生成桥卡。
   *
 * 原话：「当用户点击这根线时会出现一个提示"是否探寻
   * {关键词1} 与 {关键词2} 之间的联系"，用户点击确定就会生成一种新的知识卡片」。
   * 所以：① 必须先把两个词写进问句里 ② 取消必须真的什么都不做 ③ 生成完要能看见。
   */
  private async askBridge(aId: number, bId: number, sim: number): Promise<void> {
    const version = this.pickVersion;
    if (!this.data) return;
    const a = this.data.nodes.find((n) => n.id === aId);
    const b = this.data.nodes.find((n) => n.id === bId);
    // 关键词是数组（一张卡可以有多个词）；取第一个当"这根线说的是哪个词"。
    const ka = (a?.keywords ?? []).find((x) => x.trim()) ?? a?.title ?? 'A';
    const kb = (b?.keywords ?? []).find((x) => x.trim()) ?? b?.title ?? 'B';
 // ★ 2026-11-12（第 3 条原话：「优化一下所有提示的显示效果，
    //   要是在界面中间的符合 ui 主体的提示 modal」）：
    //   原来这里是 `window.confirm` —— 系统弹窗、白底方块、挡在窗口外面，跟应用完全不像。
    //   换成站内 `openModal`（`.kmp-modal*` 那套全站在用的样式），居中、圆角、跟 UI 一致。
    //   用 Promise 包一层：等用户按了按钮再继续往下走，取消就什么都不做。
    const ok = await this.confirmModal({
      title: t('graph.ok.07'),
      desc: t('graph.ok.08', { ka: ka, kb: kb, p1: sim.toFixed(2) }),
      lines: [
        t('graph.ok.09'),
        t('graph.ok.10'),
        t('graph.ok.11'),
      ],
      okText: t('graph.ok.12'),
    });
    if (!ok || !this.isCurrent(version)) return;
    // 生成是真的慢（实测 4~5 秒，模型抽风时十几秒）。给一个明确的"正在写"提示层，
    // 让人知道点了有用、不是没反应；它不可取消（后端已经在跑了）。
    const busy = this.busyModal(t('graph.busy.01'), t('graph.busy.02', { ka: ka, kb: kb }));
    try {
      const r = await invoke<{ id: number; created: boolean }>('bridge_create', {
        aId,
        bId,
      });
      if (this.disposed) return;
 // ★ 2026-11-19（方案 A）：这句"办成了"的通知改成小条，
      //   `'ok'` 态 5 秒后自己收 —— 它是这件事的句号，不该常驻。
      this.setToast(
        r.created
          ? t('graph.askBridge.01', { ka: ka, kb: kb })
          : t('graph.askBridge.02', { ka: ka, kb: kb }),
        'ok',
      );
      // 只补一根线，不整张图重排 —— 重排会把用户刚调好的视野推翻。
      this.net?.addBridgeEdge(aId, bId, r.id);
      if (this.isCurrent(version)) await this.openBridgeByCardId(r.id);
    } catch (e) {
      if (this.disposed) return;
      log(`[vault:graph] bridge_create 失败：` + String(e));
      this.alertModal(t('graph.askBridge.03'), errText(e));
    } finally {
      busy.close();
    }
  }

  /**
   * 居中的确认弹窗（站内 UI，不是系统 `window.confirm`）。
   *
   * 为什么自己包一层：`openModal` 是「按哪个按钮就跑哪段代码」的回调式接口，
   * 而这里的调用方全是 `await` 风格。包成 Promise 后，调用点读起来跟原来一样直白，
   * 也不会出现"忘了关窗"或"关窗后 Promise 永远不落地"。
   */
  private confirmModal(o: {
    title: string;
    desc?: string;
    lines: string[];
    okText: string;
  }): Promise<boolean> {
    return new Promise((resolve) => {
      const body = document.createElement('div');
      body.className = 'kmp-modal__text';
      for (const line of o.lines) {
        const p = document.createElement('p');
        p.textContent = line;
        body.appendChild(p);
      }
      let answered = false;
      openModal({
        title: o.title,
        desc: o.desc,
        content: body,
        actions: [
          { label: t('graph.confirmModal.01'), run: () => { answered = true; resolve(false); } },
          { label: o.okText, primary: true, run: () => { answered = true; resolve(true); } },
        ],
        // 点遮罩 / 按 Esc 也算"不干了"：不收尾的话调用方会一直等下去。
        onClose: () => {
          if (!answered) resolve(false);
        },
      });
    });
  }

  /** 只有一句话的提示弹窗（替代 `window.alert`）。 */
  private alertModal(title: string, text: string): void {
    const body = document.createElement('div');
    body.className = 'kmp-modal__text';
    const p = document.createElement('p');
    p.textContent = text;
    body.appendChild(p);
    openModal({
      title,
      content: body,
      actions: [{ label: t('graph.alertModal.01'), primary: true, run: () => {} }],
    });
  }

  /**
   * 忙碌提示层：只显示一行"正在做什么"，**没有按钮**。
   *
   * 之所以不做成可取消：后端 `bridge_create` 一旦发出去就拦不住，
   * 给一个"取消"按钮只能骗人。这里只需要让人知道"点了有用、正在等"。
   * 调用方拿到 `close()`，在 `finally` 里关掉 —— 成功失败都要关，否则会一直盖着。
   */
  private busyModal(title: string, desc: string): { close: () => void } {
    const body = document.createElement('div');
    body.className = 'kmp-modal__text';
    const p = document.createElement('p');
    p.textContent = t('graph.busyModal.01');
    body.appendChild(p);
    return openModal({ title, desc, content: body, actions: [] });
  }

  private clearNetwork(): void {
    this.net?.unmount();
    this.net = null;
  }

  private renderGraph() {
    const container = this.root.querySelector<HTMLElement>('#vault-graph-content');
    if (!container || !this.data) return;
    this.clearNetwork();
    container.textContent = '';

    this.net = new GraphNetwork(container, {
      onPick: (id) => this.selectNode(id),
      onClear: () => void this.clearSelection(),
 // ★ （第 3 条）：桥卡在图谱上是一根线，
      //   点它就该打开那张卡 —— 但它不是节点，手里没有 code，得先问后端。
      onPickEdge: (cardId) => void this.openBridgeByCardId(cardId),
      // 相似线：先问一句「是否探寻 A 与 B 之间的联系」，确认了才生成。
      onPickSimilar: (a, b, sim) => void this.askBridge(a, b, sim),
    });
    this.net.setData(this.data.nodes, this.data.edges);
    if (this.wantLabels) this.net.toggleAllLabels();
 // ★ 2026-11-12：画布是新建的，`showSimilar` 回到 false。
    //   用户上一次已经把「相似连线」打开过，那重建之后还应该开着 ——
    //   否则按钮亮着绿底而线全不见了（他说的就是"点了没用"）。
    if (this.wantSimilar && !this.net.isSimilarShown()) this.net.toggleSimilar();
    this.syncToggles();
    if (this.focusId != null) this.net.focus(this.focusId, false);
  }

 // ★ 2026-11-19（方案 A）：`updateStat` 与它统计的那一行**整段删除**。
  //   历史：这行字从 2026-11-17 起被压缩过、又被删掉连线类措辞，最后还是显得占地方；
  //   master 定的是「平时不要它，只有临时话要说时才在画布左上角浮出来」。
  //   所以现在连"点"的统计也不常驻了 —— 要看规模，画布本身就是规模。

  unmount() {
 // ★ 2026-11-12（拍板的 F 项）：
    //   ① 先立标记，让还在飞的 `runRedraw()` 轮询 / `ensureVectors()` 在下一回合自己退出；
    //   ② 把两个无头验证挂钩从 window 上摘掉 —— 以前它们留着旧页面的闭包，
    //      切页后调用等于往一个已经拆掉的画布上派活。
    this.disposed = true;
    // ★ 2026-11-19：四颗按钮挂在搜索栏插槽里（不在本页子树）⇒ 必须显式摘走，
    //   否则切到别的页面后，那条常驻搜索栏右侧还挂着图谱页的按钮。
    this.detachBar();
    // 小条那 5 秒的定时器也要清掉：留着它会在页面已经拆了之后还醒一次
    // （回调里虽有 `disposed` 保险，但定时器本身没必要活过页面）。
    if (this.toastTimer != null) {
      window.clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    const w = window as unknown as Record<string, unknown>;
    delete w.__kmpGraphPick;
    delete w.__kmpEdgeProbe;
    delete w.__kmpEdgeGap;
    window.removeEventListener('keydown', this.onKeyDown);
    this.root.removeEventListener('kmp-card-detail', this.onCardDetail);
    this.root.removeEventListener('kmp-graph-locate', this.onLocate);
    if (!hasCardDraft()) closeCardDetail(this.root);
    this.clearNetwork();
  }

  // ────────── 选中节点 ──────────
  //
 // 2026-10-21：「知识节点点开的内容应该就是卡片，现在完全不同了」。
  // 以前这里弹出的是一个**编辑表单**（标题输入框 / 元数据三态 / 关系编辑器 / 正文 textarea），
  // 和卡片文件本身长得完全两样 —— 用户点开节点想看"这张卡写了什么"，看到的却是一堆表单。
  //
  // 现在分两路：
  //   · 知识节点 → 直接看**卡片本身**（复用卡片详情面板，与「卡片」页是同一份实现）
  //   · 谱系节点 → 还是那个只读抽屉（谱系没有卡片，只有名字和归属）
  // 表单没有消失，只是收进卡片右上角的「元数据与关系」里 —— 不静默删掉已有能力。
  private isCurrent(version: number) {
    return !this.disposed && version === this.pickVersion;
  }

  private beginSelection(id: number | null) {
    this.root.querySelector('.vault-graph__drawer')?.remove();
    closeCardDetail(this.root);
    this.setFocus(id);
  }

  private async selectNode(id: number) {
    const version = ++this.pickVersion;
    if (!await confirmCardLeave() || !this.isCurrent(version) || !this.data) return;
    const node = this.data.nodes.find((n) => n.id === id);
    if (!node) {
      // ★ 2026-11-27（master 方案 A）：以前这里是 `if (!node) return;` ——
      //   静默返回，用户点了一下什么都没发生，还以为界面卡了。
      //   真实场景：画布还是刷新前那张（节点已被剔掉/数据已换），点上去就成了空击。
      //   现在明确说一句，并给出唯一的下一步（刷新）。
      this.setToast(t('graph.selectNode.01'), 'error');
      log(`[vault:graph] selectNode 找不到 id=${id}（画布与数据不同步）`);
      return;
    }
    this.beginSelection(id);
    if (node.node_type === 'knowledge') {
      await this.openCardPanel(node, version);
      return;
    }
    this.renderDrawer(node);
  }

  /** 知识节点：把卡片正文摊开给人看（不是表单）。 */
  private async openCardPanel(node: GraphNode, version: number, lookup = beginCardLookup(this.root)) {
    if (!node.code) {
      this.setFocus(null);
      log(`[vault:graph] 节点 #${node.id} 没有 code，无法定位卡片文件（不猜）`);
      // ★ 2026-11-27（master 方案 A）：原来这里只打日志就 return —— 界面上零反馈。
      this.alertModal(
        t('graph.openCardPanel.01'),
        t('graph.openCardPanel.02', { p1: node.title || t('graph.openCardPanel.08') }),
      );
      return;
    }
 // ★ 2026-11-12 修的真问题（「点击并确认成功建立了一张桥卡，
    //   但是……再次点击只会再次提示一遍，而不是打开已有的与之对应的桥卡」）：
    //   桥卡的数据库行是同步写好的，但 `.md` 文件是交给后台写卡线程慢慢落的
    //   （实测晚 100~300ms）。而按 code 找卡片扫的是**磁盘上的 .md**，
    //   于是刚生成完立刻打开必然"找不到"—— `openCardDetailByCode` 只打日志就返回 null，
    //   表现就是"点了没反应"。这里给它几次重试，把这条时间差抹平。
    //   只有桥卡会重试：普通卡的文件早就存在，重试反而会把真正的缺失拖成 3 秒空白。
    let hit = await lookup.open(node.code, node.title);
    if (!this.isCurrent(version) || (!hit && !lookup.current())) return;
    if (!hit && node.card_kind === 'bridge') {
      for (let i = 0; i < 12 && !hit; i++) {
        await new Promise((r) => setTimeout(r, 400));
        if (!this.isCurrent(version) || !lookup.current()) return;
        hit = await lookup.open(node.code, node.title);
        if (!this.isCurrent(version) || (!hit && !lookup.current())) return;
      }
      if (!hit) {
        log(`[vault:graph] 桥卡 #${node.id} 的文件一直没出现 code=${node.code}`);
        this.alertModal(t('graph.openCardPanel.04'), t('graph.openCardPanel.05'));
        return;
      }
    }
    // ★ 2026-11-27（master 方案 A）：**非桥卡找不到文件时也必须说话。**
    //   以前这里是直接往下走，然后靠下面 `if (!foot) return;` 静默收场 ——
    //   用户看到的就是"点了完全没反应"，这就是 master 报的"重复节点点不开"。
    //   正常路径下这类节点已在 `dropGhostNodes()` 里被隐藏，走不到这儿；
    //   但如果核对磁盘那一步失败过（照旧全画），就靠这里兜住。
    if (!hit) {
      this.setFocus(null);
      log(`[vault:graph] 卡片 #${node.id} code=${node.code} 磁盘上没有文件`);
      this.alertModal(
        t('graph.openCardPanel.06'),
        t('graph.openCardPanel.07', { p1: node.title || t('graph.openCardPanel.08') }),
      );
      return;
    }
    // 卡是异步渲染出来的，等它进了 DOM 再挂工具按钮。
    //
 // ★ 2026-11-11（拍板「甲」）：卡头 → 卡脚。
    //   原先塞在卡头 `.detail-panel__head` 里，会把标题挤窄（实测长标题从
    //   560px 掉到 393px、多折一行）；而卡片区点开同一张卡没有这两颗按钮
    //   ⇒ 两处看起来不一样。现在挪到卡片底部那条一直空着的卡脚，
    //   卡头结构两边完全一致。
    //   卡脚为空时是零高度的空盒子；一旦有内容，floating-card.css 的
    //   `.kmp-float__foot:not(:empty)` 会自动给它加上内边距和一条分隔线。
    //   选择器用后代选择器，宿主换没换壳都能命中。
    const foot = this.root.querySelector<HTMLElement>('.detail-panel .kmp-float__foot');
    if (!foot) {
      // ★ 2026-11-27（master 方案 A）：这里原本也是一句静默 `return`。
      //   卡片文件找到了、详情也开了，只是没抓到卡脚 —— 两颗工具按钮挂不上。
      //   卡片本身是能看的，所以不弹窗打断；但要留下痕迹，便于以后排查样式改动。
      log(`[vault:graph] 卡片 #${node.id} 已打开但没找到卡脚，工具按钮未挂上`);
      return;
    }

    const tools = document.createElement('div');
    tools.className = 'vault-graph__card-tools';

    const editBtn = document.createElement('button');
    editBtn.type = 'button';
    editBtn.className = 'vault-graph__card-tool';
    editBtn.textContent = t('graph.openCardPanel.09');
 // ★ 2026-11-12 · （第 3 条「看可以、改不行」）：
    //   学科卡的名字与说明都是随包预置的，改了下次启动又会被覆盖回去，
    //   给一个能点但白点的按钮就是假按钮。所以直接置灰，并把原因写在悬停提示里。
    const isSubject = node.card_kind === 'subject';
    if (isSubject) {
      editBtn.disabled = true;
      editBtn.setAttribute('aria-disabled', 'true');
      editBtn.title = t('graph.openCardPanel.10');
    } else {
      editBtn.addEventListener('click', () => {
        if (!hit) return;
        void openCardEditor({ path: hit.path, title: hit.title }, () => void this.load());
      });
    }

    const metaBtn = document.createElement('button');
    metaBtn.type = 'button';
    metaBtn.className = 'vault-graph__card-tool';
    metaBtn.textContent = t('graph.openCardPanel.11');
    metaBtn.addEventListener('click', async () => {
      if (!await confirmCardLeave() || !metaBtn.isConnected || this.disposed) return;
      this.pickVersion++;
      this.beginSelection(node.card_kind === 'bridge' ? null : node.id);
      this.renderDrawer(node);
    });

    tools.appendChild(editBtn);
    tools.appendChild(metaBtn);
    // 挂到卡脚（卡脚本身 `justify-content: flex-end` ⇒ 自然靠右）。
    // 不再动卡头：关闭键始终留在卡头最右，手不用找。
    foot.appendChild(tools);
  }

  /** 抽屉：谱系节点只读；知识节点是「元数据与关系」表单。 */
  private renderDrawer(node: GraphNode) {
    const id = node.id;
 // ★ 2026-11-12 · 学科卡“看可以、改不行” ——
    // 名字、正文、关键词全是随包预置，改了下次启动又被覆盖回去。
    // 这里统一用一个判据，避免每个字段各写一遍、漏掉一处就多一个假按钮。
    const isSubject = node.card_kind === 'subject';
    // 移除已有抽屉（如果存在）
    const oldDrawer = this.root.querySelector('.vault-graph__drawer');
    if (oldDrawer) oldDrawer.remove();

    const drawer = document.createElement('div');
    drawer.className = 'vault-graph__drawer';

    const header = document.createElement('div');
    header.className = 'vault-graph__drawer-header';
    const h = document.createElement('h3');
    // 2026-10-21：category 节点现在是 ISCED-F 2013 的「谱系」，名字来自标准、不可改，
    // 所以抽屉里要如实说「谱系」，而不是旧的「分类」（那套按 path 取名的假分类已删）。
    // 知识节点的抽屉不再承担"看卡片"的职责（那已改成直接看卡片本体），
    // 它现在是卡片背后的工具面板，所以标题如实写「元数据与关系」。
 // ★ 2026-11-12 · 名词点已撤，只剩两种 —— 谱系兜底球、卡片。
    h.textContent = node.node_type === 'category' ? t('graph.renderDrawer.01') : t('graph.renderDrawer.02');
    const close = document.createElement('button');
    close.className = 'vault-graph__drawer-close';
    // C26：纯图标按钮必须给可访问名称，否则读屏只念「按钮」。
    close.setAttribute('aria-label', t('graph.renderDrawer.03'));
    close.title = t('graph.renderDrawer.04');
    setIcon(close, 'close');
    close.addEventListener('click', () => void this.clearSelection());
    header.appendChild(h);
    header.appendChild(close);
    drawer.appendChild(header);

    const body = document.createElement('div');
    body.className = 'vault-graph__drawer-body';

    // —— 阶段 F：记忆体系元数据状态（kind 多选；mastery 三态已于 2026-10-22 删除）——
    const kindSet = new Set<string>((node.kind_tags || '').split(',').map((s) => s.trim()).filter(Boolean));

    // 标题：知识节点可编辑；谱系节点只读（名字来自 ISCED-F 2013 标准，后端也会拒改）
    const titleRow = document.createElement('div');
    titleRow.className = 'vault-graph__field';
    const label = document.createElement('label');
    label.textContent = t('graph.renderDrawer.05');
    const input = document.createElement('input');
    // ★ 2026-11-12：学科卡同样只读（名字随包预置，后端 `graph_rename` 会拒改）。
    if (node.node_type !== 'knowledge' || isSubject) {
      // 2026-10-21：谱系名来自 ISCED-F 2013 的 29 个固定类别，手改会和标准打架，
      // 后端 `graph_rename` 也会直接报错。所以这里不放输入框 —— 不放假输入框。
      const ro = document.createElement('p');
      ro.className = 'vault-graph__path';
      ro.textContent = node.title;
      titleRow.appendChild(label);
      titleRow.appendChild(ro);
      body.appendChild(titleRow);
      input.value = node.title; // 下方统一逻辑仍读它，不改也不会用到
    } else {
      input.className = 'vault-graph__input';
      input.value = node.title;
      // C26：与可见 label 关联（此前只是并排摆放，语义上无关 —— 读屏读不出这是"标题"）。
      label.htmlFor = 'graph-drawer-title';
      input.id = 'graph-drawer-title';
      titleRow.appendChild(label);
      titleRow.appendChild(input);
      body.appendChild(titleRow);
    }

    // 摘要（只读）
    if (node.node_type === 'knowledge' && node.summary) {
      const summaryRow = document.createElement('div');
      summaryRow.className = 'vault-graph__field';
      const sLabel = document.createElement('label');
      sLabel.textContent = t('graph.renderDrawer.06');
      const p = document.createElement('p');
      p.className = 'vault-graph__summary';
      p.textContent = node.summary;
      summaryRow.appendChild(sLabel);
      summaryRow.appendChild(p);
      body.appendChild(summaryRow);
    }

    // 2026-10-21：原来这里有一栏「分类」= `path_label`（= path 里最早那张卡的标题，
    // 纯属巧合，比如「固体材料的结构」）。现在 `path_label` 与下面的「谱系」chips
    // 是同一个 ISCED 类别名，画两遍只会让人以为有两个概念，所以整栏删掉，
    // 谱系只在下面那一处显示。

 // —— 名词树位置（2026-11-11 · + 拍板 A）——
    //
    // 图上只画"真的住着卡片的名词"，中间空的那几层被藏掉了，
    // 所以视觉上可能是「Python → 信息与通信技术」，看不出它其实在很深处。
    // master 的拍板是：线不做特殊标记，**真实路径在抽屉里给人查** —— 就在这里。
    if (node.tree_path && node.tree_path.trim() !== '') {
      const pathRow = document.createElement('div');
      pathRow.className = 'vault-graph__field';
      const pLabel = document.createElement('label');
      pLabel.textContent = t('graph.renderDrawer.07');
      pathRow.appendChild(pLabel);
      const pp = document.createElement('p');
      pp.className = 'vault-graph__path';
      // 库里的 path 形如 `061/信息与通信技术/软件工程/编程语言/Python`：
      // 开头那段三位代号是学科号，对人没意义，去掉。
      const parts = node.tree_path.split('/').filter(Boolean);
      const shown = /^\d{3}$/.test(parts[0] || '') ? parts.slice(1) : parts;
      pp.textContent = shown.join(' → ');
      pathRow.appendChild(pp);
      // 补一句大白话：图上看到的层级可能比这条路径浅，不解释会让人以为数据丢了。
      const hint = document.createElement('p');
      hint.className = 'vault-graph__path';
      hint.style.opacity = '0.7';
      hint.textContent = t('graph.renderDrawer.08');
      pathRow.appendChild(hint);
      body.appendChild(pathRow);
    }

    // —— 学科 + 概念关键词（都只读）——
    //
    // 为什么要在这里显示：这两样是**图谱连线的全部依据**，而它们此前在界面上
    // 完全不可见 —— 用户看到两张卡之间多了一条线，却没有任何地方能查到"为什么连上"。
    // 悬停能看见「因为 XXX」，但那是瞬时提示，鼠标一移就没了。
    //
    // ⚠ 只读，不给编辑：谱系是模型判的 ISCED 29 类之一、关键词是圈选里逐字抄来的，
    //   让人手改只会让它们和模型下次输出打架。要看的是"系统认成什么"。
    //   2026-10-21：以前这里叫「学科」并显示 4 位国标代号，已整体换成 ISCED-F 29 类。
    if (node.node_type === 'knowledge') {
      const kw = node.keywords || [];
      const kwRow = document.createElement('div');
      kwRow.className = 'vault-graph__field';
      const kwLabel = document.createElement('label');
      kwLabel.textContent = t('graph.renderDrawer.09');
      kwRow.appendChild(kwLabel);
      if (kw.length === 0) {
        // 旧卡没有关键词 —— 明说「没有」，而不是留一块空白让人以为加载失败。
        const none = document.createElement('p');
        none.className = 'vault-graph__path';
        none.textContent = t('graph.renderDrawer.10');
        kwRow.appendChild(none);
      } else {
        const box = document.createElement('div');
        box.className = 'kmp-meta__chips';
        for (const w of kw) {
          const chip = document.createElement('span');
          chip.className = 'kmp-meta__chip active';
          chip.textContent = w;
          box.appendChild(chip);
        }
        kwRow.appendChild(box);
      }
      body.appendChild(kwRow);

      const doms = node.domain_labels || [];
      const domRow = document.createElement('div');
      domRow.className = 'vault-graph__field';
      const domLabel = document.createElement('label');
 // 2026-10-21：「学科」→「谱系」。一张卡只挂一个，所以这里
      // 正常只会看到一个标签；留数组是为了兼容旧数据与未来的多标签展示，不表示现在会多选。
      domLabel.textContent = t('graph.renderDrawer.11');
      domRow.appendChild(domLabel);
      if (doms.length === 0) {
        const none = document.createElement('p');
        none.className = 'vault-graph__path';
        none.textContent = '—';
        domRow.appendChild(none);
      } else {
        const box = document.createElement('div');
        box.className = 'kmp-meta__chips';
        for (const d of doms) {
          const chip = document.createElement('span');
          chip.className = 'kmp-meta__chip active';
          chip.textContent = d;
          box.appendChild(chip);
        }
        domRow.appendChild(box);
      }
      body.appendChild(domRow);
    }

    // —— 阶段 F：元数据（掌握度 / 类型标签 / 置信度，仅知识节点）——
    if (node.node_type === 'knowledge') {
      const metaRow = document.createElement('div');
      metaRow.className = 'vault-graph__field vault-graph__field--full';

      const mLabel = document.createElement('label');
      mLabel.textContent = t('graph.renderDrawer.12');
      metaRow.appendChild(mLabel);

      // 2026-10-22（master 清单第 3 条）：删掉「未学 / 进行中 / 已掌握」三态切换。
      //
      // 为什么删：master 拍板把「已掌握」这个概念整体从界面上拿掉（会话面板的
      // 「✓ 已掌握 / ★ 星标」同批删除，见 panel.ts 的 attachKnowledgeBar）。
      // 三者删掉之后，界面上再没有任何地方能改这个值 —— 也就不存在"图谱里改了、
      // 别处看不到"的分叉。
      //
      // ⚠ 后端 `graph_meta_save` 的 `mastery` 参数**保留必填**，保存时原值回传
      //   （见下方 saveBtn：`mastery: node.mastery || 'new'`）。理由：改后端签名要连带
      //   改 4 处单元测试（graph.rs 的 meta 保存用例），而"原值回传"在语义上等于
      //   "用户没动过这一项"，既不引入新行为，也不动库结构。
      //   同理 `GraphNode.mastery` 字段保留 —— 它还被历史数据与 `got` 的兼容同步读。

      // 类型标签多选 chips
      const chips = document.createElement('div');
      chips.className = 'kmp-meta__chips';
      for (const k of KIND_TAGS) {
        const c = document.createElement('button');
        c.type = 'button';
        c.className = 'kmp-meta__chip' + (kindSet.has(k) ? ' active' : '');
        c.textContent = k;
        c.setAttribute('aria-pressed', String(kindSet.has(k)));
        c.addEventListener('click', () => {
          if (kindSet.has(k)) kindSet.delete(k);
          else kindSet.add(k);
          c.classList.toggle('active', kindSet.has(k));
          c.setAttribute('aria-pressed', String(kindSet.has(k)));
        });
        chips.appendChild(c);
      }
      metaRow.appendChild(chips);

      body.appendChild(metaRow);

      // —— 阶段 F：显式关系编辑器 ——
      const relRow = document.createElement('div');
      relRow.className = 'vault-graph__field vault-graph__field--full';
      const rLabel = document.createElement('label');
      rLabel.textContent = t('graph.renderDrawer.13');
      relRow.appendChild(rLabel);

      const relList = document.createElement('div');
      relList.className = 'kmp-rel__list';
      relRow.appendChild(relList);

      // 添加表单
      const addRow = document.createElement('div');
      addRow.className = 'kmp-rel__add';
      const typeSel = document.createElement('select');
      typeSel.className = 'kmp-rel__select';
      typeSel.id = rLabel.htmlFor = 'graph-drawer-relation';
      const types = relTypes();
      for (const r of types) {
        const opt = document.createElement('option');
        opt.value = r.key;
        opt.textContent = r.label;
        typeSel.appendChild(opt);
      }
      const targetSel = document.createElement('select');
      targetSel.className = 'kmp-rel__select';
      const selfOpt = document.createElement('option');
      selfOpt.value = '0';
      selfOpt.textContent = t('graph.renderDrawer.14');
      targetSel.setAttribute('aria-label', selfOpt.textContent);
      targetSel.appendChild(selfOpt);
      for (const n of this.data?.nodes ?? []) {
        if (n.id === node.id || n.node_type !== 'knowledge') continue;
        const opt = document.createElement('option');
        opt.value = String(n.id);
        opt.textContent = n.title;
        targetSel.appendChild(opt);
      }
      const polInput = document.createElement('input');
      polInput.className = 'kmp-rel__pol';
      polInput.placeholder = t('graph.renderDrawer.15');
      polInput.setAttribute('aria-label', polInput.placeholder);
      polInput.style.display = 'none';
      const syncPol = () => {
        polInput.style.display = typeSel.value === 'support' || typeSel.value === 'rebut' ? 'inline-block' : 'none';
      };
      typeSel.addEventListener('change', syncPol);
      syncPol();
      const addBtn = document.createElement('button');
      addBtn.type = 'button';
      addBtn.className = 'kmp-rel__add-btn';
      addBtn.textContent = t('graph.renderDrawer.16');
      addBtn.addEventListener('click', async () => {
        const dst = parseInt(targetSel.value, 10);
        if (!dst) {
          alert(t('graph.renderDrawer.17'));
          return;
        }
        addBtn.disabled = true;
        try {
          await invoke('edge_add', {
            src: node.id,
            dst,
            relType: typeSel.value,
            weight: 1.0,
            polarity: polInput.value.trim() || null,
            note: null,
          });
          if (!drawer.isConnected || this.disposed) return;
          await this.load();
          if (drawer.isConnected && !this.disposed) renderRelations();
        } catch (e) {
          alert(t('graph.renderDrawer.18') + errText(e));
        } finally {
          addBtn.disabled = false;
        }
      });
      addRow.appendChild(typeSel);
      addRow.appendChild(targetSel);
      addRow.appendChild(polInput);
      addRow.appendChild(addBtn);
      relRow.appendChild(addRow);

      const renderRelations = () => {
        relList.textContent = '';
        const mine = (this.data?.edges ?? []).filter((e) => e.origin === 'explicit' && (e.src === node.id || e.dst === node.id));
        if (mine.length === 0) {
          const empty = document.createElement('div');
          empty.className = 'kmp-rel__empty';
          empty.textContent = t('graph.renderRelations.01');
          relList.appendChild(empty);
          return;
        }
        const byId = new Map(this.data?.nodes.map(n => [n.id, n]));
        for (const e of mine) {
          const other = e.src === node.id ? e.dst : e.src;
          const otherNode = byId.get(other);
          const relDef = types.find((r) => r.key === e.rel_type) ?? { key: e.rel_type, label: e.rel_type };
          const row = document.createElement('div');
          row.className = 'kmp-rel__item';
          const txt = document.createElement('span');
          txt.textContent = `${e.src === node.id ? '→' : '←'} ${relDef.label} · ${otherNode?.title ?? '#' + other}`;
          row.appendChild(txt);
          // 权重编辑（2026-09-22 接线 `edge_update_weight`）。
          //
          // 为什么是「失焦/回车提交」而不是每条边配一个「保存」按钮：边可能有很多条，
          // 每行两个按钮会让列表非常吵；而权重是个小数字，改完就想立刻走。
          // 非法值一律**回滚显示**到原值，不留下一个「看起来改了其实没生效」的数字。
          const w = document.createElement('input');
          w.type = 'number';
          w.className = 'kmp-rel__weight';
          w.min = '0.1';
          w.step = '0.1';
          w.value = String(e.weight ?? 1);
          w.title = t('graph.renderRelations.02');
          w.setAttribute('aria-label', t('graph.renderRelations.03'));
          const commitWeight = async () => {
            if (w.readOnly) return;
            const base = e.weight ?? 1;
            const v = Number(w.value);
            if (!Number.isFinite(v) || v <= 0) {
              alert(t('graph.commitWeight.01'));
              w.value = String(base);
              return;
            }
            if (v === base) return; // 没改就不打后端
            w.readOnly = true;
            try {
              await invoke('edge_update_weight', {
                src: e.src,
                dst: e.dst,
                relType: e.rel_type,
                weight: v,
              });
              e.weight = v; // 本地同步，避免「改了但显示还是旧值」
            } catch (err) {
              alert(t('graph.commitWeight.02') + errText(err));
              w.value = String(base);
            } finally {
              w.readOnly = false;
            }
          };
          w.addEventListener('blur', () => void commitWeight());
          w.addEventListener('keydown', (ev) => {
            if (ev.key === 'Enter') {
              ev.preventDefault();
              w.blur(); // 走 blur 的统一提交路径，避免两份提交逻辑
            }
          });
          row.appendChild(w);

          const del = document.createElement('button');
          del.type = 'button';
          del.className = 'kmp-rel__del';
          del.textContent = t('graph.renderRelations.04');
          del.addEventListener('click', async () => {
            del.disabled = true;
            try {
              await invoke('edge_remove', { src: e.src, dst: e.dst, relType: e.rel_type });
              if (!drawer.isConnected || this.disposed) return;
              await this.load();
              if (drawer.isConnected && !this.disposed) renderRelations();
            } catch (err) {
              alert(t('graph.renderRelations.05') + errText(err));
            } finally {
              del.disabled = false;
            }
          });
          row.appendChild(del);
          relList.appendChild(row);
        }
      };
      renderRelations();
      body.appendChild(relRow);
    }

    // 正文（编辑框，仅知识节点；学科卡除外 —— 它的正文不能改。）
    if (node.node_type === 'knowledge' && !isSubject) {
      const bodyRow = document.createElement('div');
      bodyRow.className = 'vault-graph__field vault-graph__field--full';
      const bLabel = document.createElement('label');
      bLabel.textContent = t('graph.renderDrawer.19');
      const ta = document.createElement('textarea');
      ta.className = 'vault-graph__textarea';
      ta.id = bLabel.htmlFor = 'graph-drawer-body';
      ta.placeholder = t('graph.renderDrawer.20');
      ta.rows = 12;
      ta.disabled = true;
      const error = document.createElement('span');
      error.setAttribute('role', 'alert');
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.className = 'vault-graph__retry';
      retry.textContent = t('panelUI.retry');
      retry.hidden = true;

      // 正文单独加载。失败时允许原地重试，保留已改的标题与标签，避免空内容覆盖正文。
      const loadBody = async () => {
        retry.disabled = true;
        error.hidden = true;
        ta.setAttribute('aria-busy', 'true');
        try {
          const md = await invoke<string>('graph_node_body', { id });
          if (!drawer.isConnected || this.disposed) return;
          ta.defaultValue = ta.value = md || '';
          ta.disabled = false;
          const save = drawer.querySelector<HTMLButtonElement>('.vault-graph__save');
          if (save) save.disabled = false;
          if (!retry.hidden && document.activeElement === document.body) ta.focus({ preventScroll: true });
          retry.hidden = true;
        } catch (err) {
          if (!drawer.isConnected || this.disposed) return;
          error.textContent = t('cardmenu.openModal.01', { e: errText(err) });
          error.hidden = false;
          retry.disabled = retry.hidden = false;
        } finally {
          ta.removeAttribute('aria-busy');
        }
      };
      retry.addEventListener('click', () => void loadBody());
      bodyRow.append(bLabel, ta, error, retry);
      void loadBody();
      body.appendChild(bodyRow);
    }

    if (node.node_type === 'knowledge' && !isSubject) {
      const footer = document.createElement('div');
      footer.className = 'vault-graph__drawer-footer';
      const saveBtn = document.createElement('button');
      saveBtn.className = 'vault-graph__save';
      saveBtn.disabled = true;
      saveBtn.textContent = t('graph.renderDrawer.22');
      const bodyInput = body.querySelector<HTMLTextAreaElement>('.vault-graph__textarea')!;
      const initialKinds = new Set(kindSet);
      let saving = false;
      const finish = () => {
        const returnFocus = drawer.contains(document.activeElement);
        drawer.remove();
        this.setFocus(null);
        if (returnFocus) this.root.querySelector('canvas')?.focus({ preventScroll: true });
      };
      const save = async (): Promise<boolean> => {
        if (saving || bodyInput.disabled) return false;
        const newTitle = input.value.trim();
        if (!newTitle) {
          alert(t('graph.renderDrawer.23'));
          return false;
        }
        saving = true;
        saveBtn.disabled = true;
        input.readOnly = bodyInput.readOnly = true;
        const chips = body.querySelectorAll<HTMLButtonElement>('button.kmp-meta__chip');
        chips.forEach(chip => { chip.disabled = true; });
        try {
          const bodyMd = bodyInput.value;
          await invoke('graph_save_body', { id, title: newTitle, bodyMd });
          // 阶段 F：元数据一并保存（mastery ↔ got 兼容同步由后端处理）
          // 2026-10-22：三态按钮已删，`mastery` 改为**原值回传** —— 用户界面上改不到它，
          // 这里就不该产生新值。后端仍要求该参数必填（校验 new/learning/mastered）。
          await invoke('graph_meta_save', {
            id,
            kindTags: [...kindSet].join(','),
            mastery: node.mastery || 'new',
          });
          if (!drawer.isConnected || this.disposed) return true;
          const current = this.data?.nodes.find(n => n.id === id);
          if (current) {
            current.title = newTitle;
            current.kind_tags = [...kindSet].join(',');
          }
          finish();
          this.net?.refreshLabels(id, newTitle);
          return true;
        } catch (e) {
          alert(t('graph.renderDrawer.24') + errText(e));
          console.error('[vault:graph] save failed:', e);
          return false;
        } finally {
          saving = false;
          saveBtn.disabled = input.readOnly = bodyInput.readOnly = false;
          chips.forEach(chip => { chip.disabled = false; });
        }
      };
      watchCardDraft({
        owner: drawer, title: node.title, saving: () => saving, save, discard: finish,
        dirty: () => saving || input.value !== node.title || bodyInput.value !== bodyInput.defaultValue ||
          initialKinds.size !== kindSet.size || [...initialKinds].some(k => !kindSet.has(k)),
      });
      saveBtn.addEventListener('click', () => void save());
      saveBtn.setAttribute('aria-keyshortcuts', 'Control+S Meta+S');
      drawer.addEventListener('keydown', event => {
        if (event.defaultPrevented || event.isComposing || event.altKey || event.shiftKey ||
            !(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 's') return;
        event.preventDefault();
        if (!event.repeat) void save();
      });
      footer.appendChild(saveBtn);
      body.appendChild(footer);
    } else {
      // 2026-10-21：谱系节点没有任何可改的东西 —— 名字来自 ISCED-F 2013，
      // 卡片归属由模型判、卡片自己改不了谱系。所以不给「保存」按钮，
      // 只留一句实话，免得放一颗按了没反应的假按钮。
      // ★ 2026-11-12：学科卡也走这一支，但它是卡片不是谱系 —— 得说对原因。
      const note = document.createElement('div');
      note.className = 'vault-graph__drawer-footer';
      const p = document.createElement('p');
      p.className = 'vault-graph__path';
      p.textContent = isSubject
        ? t('graph.renderDrawer.25')
        : t('graph.renderDrawer.26');
      note.appendChild(p);
      body.appendChild(note);
    }

    drawer.appendChild(body);
    this.root.appendChild(drawer);
    drawer.setAttribute('role', 'region');
    drawer.setAttribute('aria-label', h.textContent);
    close.focus({ preventScroll: true });
  }
}
