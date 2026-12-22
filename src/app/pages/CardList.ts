// KMP 卡片列表页 #/cards + 详情面板（ · Phase 3 · v1.3 §4.2-§4.3/§4.5）
// grid 列表每张 = title + status 徽章 + 下次复习日；字段缺失显式「—」。
// 点卡调用 get_card(path) 拉 frontmatter 全键值 + 正文（>500 字给「展开/收起」）；× 或 Esc 关闭，hash 不变。
// 禁止前端造 demo 卡片。
//
// 2026-09-24 视觉对齐 scheme-b-vault demo：
//   · 卡片结构从 .card-cell 迁移到 .knowledge-card（与 demo 完全一致）
//   · 新增 .overview-card 学习概览
//   · 筛选 chip 改为 .filter-chip 样式
//
// ★ 2026-09-27（删除薄弱、去掉 score、只留「已掌握」）：
//   · 概览里的「薄弱」→「待复习」；`statusVariant` 从 4 档历史字面值收敛为 2 档；
//   · 删掉「复习进度 %」进度条（它的数值来自 score，已下线）；
//   · 删掉两个**死控件**：
//       「编辑」原来跳 `#/editor?path=…` —— 而 `#/editor` **根本不是路由**
//       （当时 Router 只登记了 #/ / #/vault / #/settings，其它一律渲染"该路由已下线"占位），
//       点了只会看到一句占位文本；「更多」则从来没有监听。
//     按"做不到就删掉、不留假按钮"的纪律一并移除。
//
// ★ 2026-11-13（卡片区优化 · 方案 B）：**卡片内容层重排**。
//   改动前每张卡 = 标题 + 「卡片编号 <文件名>。」+ 「N 天前更新」——
//   第二行是**文件名的复读**（`c.name` 与 `c.title` 几乎相同），信息量为零；
//   而卡片正文里的一句话结论、关键词、要点**一个都没显示**（正文在后端被 `let (fm, _body)` 丢掉了）。
//   现在卡面显示的是它本来就有的内容：
//     卡头：类型 pill（圈选/术语/桥接/点读，**配色与图谱同一套家族色**）+ 内容标记（N 要点 / 含截图）
//     主体：标题 + 一句话结论（详情面板里那个青色块的同一句）
//     标签：关键词（**能点** —— 点了直接打开对应的概念卡，与详情面板同一套做法）
//     页脚：已掌握 · 更新时间 · 卡片编号
//   另：`.list-view` 从「只是变成一列」重做成横向信息条（宽屏一行能扫二十张）。
//   ⚠ 数据来源变了：`list_cards` 现在多回传 `lead / keywords / points / has_image / kind`，
//     口径见后端 `card_excerpt.rs`（与 `CardDetail.ts` 的 `splitCardBody` 同一套规则）。

import './card-list.css';
import { chooseCard } from '../card-matches';
import { hasCardDraft, confirmCardLeave } from '../card-draft';
import { invoke } from "@tauri-apps/api/core";
import { staggerEnter } from "../stagger";
import { setIcon } from "../icons";
import { type CardRow } from "../types";
import { log as log } from "../log";
import {
  closeCardDetail,
  openCardDetail,
} from "../components/CardDetail";
import { attachCardMenu, openCardBatchDelete } from "../card-menu";
// ★ 2026-11-14：列表视图把结论压成一行、关键词压到两个 ⇒ 被截掉的内容
//   得有个办法看到（悬停浮层）。
import { attachHoverTip } from "../components/HoverTip";
import { parseHash, buildHash } from "../components/Router";
import { kindOf, typeBadge, typeTitle } from "../card-kind";
import { isPendingLead, normalizeTitle } from "../card-body";
// ★ 2026-12-10（语言卡进卡片区）：点开语言卡要渲染它的**内容层**。
//   只取 `renderLangBody`（不带气泡外壳/动作条的那个出口）—— 卡片区给的是浮层，
//   不是面板里的对话气泡，多一层 `.msg` 会多一圈边框、还顶出三个没样式的裸按钮。
import { renderLangBody } from "../lang/render";
import type { LangCard as LangCardData } from "../lang/types";
import { openFloatCard } from "../components/floating-card";
import { currentLocale, errText, formatDayLabel, formatMonthYear, joinList, t } from "../locale";

/**
 * 卡片的「图谱家族」—— 与图谱同一套（青绿学科 / 紫多关键词 / 橙单关键词 / 蓝点读）。
 *
 * 判定规则在 `app/card-kind.ts`（**唯一实现**）：后端 `list_cards` 已经回传 `kind`，
 * 没有时按 origin + 关键词数兜底推一遍 —— 与后端 `card_excerpt::kind_of` 同规则。
 */
function cardKindOf(c: CardRow): string {
  return kindOf(c.origin, (c.keywords ?? []).length, c.kind);
}

/**
 * 筛选键（批 B2）。
 *
 * ★ 为什么从"按 status 字面值筛"改为**语义键**：
 *   改动前 chip 是按卡片 `status` 现算出来的（于是出现「了解中 12」「已掌握 3」这种
 *   **把内部字段值当筛选项**的界面），而且筛选状态**不读也不写 hash**
 *   —— 于是"点统计卡 → 看那批卡"根本不可能实现。
 *   现在固定五个语义键：与仪表盘/概览的统计卡一一对应，
 *   并且 `filter` 写进 hash ⇒ 可下钻、可后退、可分享。
 */
// ★ 2026-10-20：复习（今日到期）与「已掌握」体系下线 ⇒ 筛选键从 5 个收敛为 2 个。
// 2026-11-12 · （「要与关键词知识卡片有一定外观上的区别，
// 能够通过类别快速筛选」）：多了第三个键 `bridge` = 桥卡（两个词的联系）。
// 桥卡不是圈选来的，是用户在图上点了「相似连线」后才生成的，所以必须能单独筛出来，
// 否则它会混在普通卡里，用户没法回头找"我上次生成的那张联系卡"。
//
// ★ 2026-11-19 · + m08617（原文：「在卡片区的这些分类改一下：全部、圈选卡、
//   关系卡（这个就是现在的桥卡，改一个名字）、点读卡。默认显示所有卡片包括点读卡，
//   只有用户点击其他类别才会单独显示那个类别的卡」/「1、加第五个，名词卡（也就是术语卡）
//   2、不要7日新增了」）⇒ 最终五格：
//
//     全部 / 圈选卡 / 关系卡 / 名词卡 / 点读卡
//
//   与旧版的三处语义变化，都写在这里免得下次又改回去：
//     · 「桥卡」**改名**「关系卡」（它表达的是"两件事的联系"，不是"桥"这个比喻）；
//       `origin` 值仍是 `bridge`，只改给人看的字。
//     · **删掉「7 日新增」**：它跟其余四格不是同一个维度（一个是时间窗口、一个是卡片来历），
//       混在一排里点起来像"多选一"，实际上"7 日新增的关系卡"根本表达不出来。
//     · **收掉「含点读卡」那个独立开关**：以前它默认关、单独一位，因为点读卡数量会把列表灌满；
//       但"默认看不到自己刚生成的卡"本身就是 bug 级体验。现在「全部」**默认就含点读卡**，
//       想单独看点读卡就点「点读卡」那一格 —— 一个维度一件事，不再有第二个开关。
// ★ 2026-12-10（语言卡进卡片区 · 用户 m05060 拍板「A 方案 + 合并」）：
//   分类结构从五格重排为**一格五键 + 语言二级**：
//
//     全部 / 概念卡 / 关系卡 / 点读卡 / 语言
//                                     └ 单词 / 句子 / 长文（选中「语言」才展开）
//
//   两处语义变化，都写在这里免得下次又改回去：
//     · **「圈选卡」与「名词卡」合并成「概念卡」**：两者都是概念卡，只差生成路径
//       （圈选生成 / 术语抽取），用户基本分不清；语言卡进来后这一行的混乱更明显。
//       判定做并集：`origin` 为空串（老卡/圈选）、`capture`、`term` 都算概念卡。
//     · **新增「语言」一格**，语言卡**不并进「全部」**（口径见 `load()` 那段注释）。
//
//   ⚠ 第二行（单词/句子/长文）是**懒出现**的：只在 `filter === 'lang'` 时渲染。
//     不点语言的人看到的还是原来那一行，不会多一层要读的东西。
type FilterKey = 'all' | 'concept' | 'bridge' | 'study' | 'lang';

/** 语言卡二级分类（只有 `filter === 'lang'` 时有意义）。 */
type LangKindKey = 'all' | 'word' | 'sentence' | 'passage';

/** 桥卡（界面上叫「关系卡」）的 origin 值（后端 `bridge_card::BRIDGE_ORIGIN`，两处必须一致）。 */
const BRIDGE_ORIGIN = 'bridge';
/** 术语卡（界面上并入「概念卡」）的 origin 值（后端 `term_cards::TERM_CARD_ORIGIN`）。 */
const TERM_ORIGIN = 'term';
/** 点读卡的 origin 值（学习区圈选生成）。 */
const STUDY_ORIGIN = 'study';
/** 语言卡的 origin 值（后端 `lang::store::list_rows` 恒写 `lang`）。 */
const LANG_ORIGIN = 'lang';

/**
 * 筛选键 → 界面上的名字。
 *
 * ⚠ 必须是**函数**，不能是常量：模块级常量在导入时求值，那一刻界面语言还没
 * 读出来，	() 只能给中文 —— 切到英文后筛选条上仍然是「全部 / 概念 / 关系」。
 * i18n P3 之前只有中文一份，这个错不会显形。
 */
const FILTER_KEYS = ['all', 'concept', 'bridge', 'study', 'lang'] as const;
function filterLabel(k: FilterKey): string {
  switch (k) {
    case 'all':
      return t('cardlist.FILTER_LABEL.01');
    case 'concept':
      return t('cardlist.FILTER_LABEL.02');
    case 'bridge':
      return t('cardlist.FILTER_LABEL.03');
    case 'study':
      return t('cardlist.FILTER_LABEL.04');
    case 'lang':
      return t('cardlist.FILTER_LABEL.05');
  }
}

/** 语言卡二级分类键（顺序即界面顺序，不要按数量重排）。 */
const LANG_KIND_KEYS = ['all', 'word', 'sentence', 'passage'] as const;
function langKindLabel(k: LangKindKey): string {
  switch (k) {
    case 'all':
      return t('cardlist.LANG_KIND.01');
    case 'word':
      return t('cardlist.LANG_KIND.02');
    case 'sentence':
      return t('cardlist.LANG_KIND.03');
    case 'passage':
      return t('cardlist.LANG_KIND.04');
  }
}

/**
 * 后端回传的 `lang_kind`（**任意字符串**，可能是空串或将来新增的形态）→ 界面字。
 *
 * 与 `langKindLabel` 分开：那个收的是**我们自己的枚举**（`LangKindKey`），
 * 这个收的是磁盘上的值。认不出来的形态**原样显示**而不是回落到"全部" ——
 * 回落到"全部"会让一张长文卡的副标题写着"全部"，比显示一个英文词更莫名其妙。
 */
function langKindName(raw: string | undefined): string {
  const k = (raw ?? '').trim().toLowerCase();
  if (k === 'word' || k === 'sentence' || k === 'passage') return langKindLabel(k);
  return (raw ?? '').trim();
}

/** 日历里的一天。 */
interface CalDay {
  /** `YYYY-MM-DD` */
  date: string;
  /** 日��� */
  day: number;
  /** 是否属于当前显示的月份（否则是上下月的补白格） */
  inMonth: boolean;
  /** 当天的卡片数 */
  count: number;
}

/**
 * 生成一个月的日历格子（6 行 × 7 列，周一开头）。
 *
 * 为什么固定 6 行：有些月份需要 5 行、有些需要 6 行；固定 6 行 ⇒ 日历高度不变，
 * 翻月时不会"跳"一下（视觉上的稳定比省 30px 高度重要）。
 */
function buildCalMonth(year: number, month: number, counts: Map<string, number>): CalDay[] {
  const first = new Date(year, month, 1);
  // getDay(): 0=周日 → 转成"周一为第一列"
  const offset = (first.getDay() + 6) % 7;
  const out: CalDay[] = [];
  for (let i = 0; i < 42; i++) {
    const d = new Date(year, month, 1 - offset + i);
    const date = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    out.push({
      date,
      day: d.getDate(),
      inMonth: d.getMonth() === month,
      count: counts.get(date) ?? 0,
    });
  }
  return out;
}

/** 今天的日期（本地时区，`YYYY-MM-DD`）。 */
function todayStr(): string {
  const d = new Date();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${d.getFullYear()}-${m}-${day}`;
}

// Search terms live only in this window until the vault is reopened.
let remembered: { hash: string; scroll: number; calendar: boolean } | undefined;

export class CardList {
  private byTitle = new Map<string, CardRow[]>();
  private thumbnails = typeof IntersectionObserver === 'undefined' ? undefined : new IntersectionObserver(entries => {
    for (const entry of entries) {
      if (!entry.isIntersecting || !entry.target.isConnected) continue;
      const img = entry.target as HTMLImageElement;
      this.thumbnails?.unobserve(img);
      const cardPath = img.closest<HTMLElement>('.knowledge-card')?.dataset.path;
      const rel = img.dataset.rel;
      if (!cardPath || !rel) continue;
      void invoke<string>('card_asset_data_url', { cardPath, rel }).then(url => {
        if (img.isConnected && url.startsWith('data:image/')) img.src = url;
        else img.remove();
      }).catch(() => img.remove());
    }
  });
  private batchSelectAll!: HTMLButtonElement;
  private batchKeep!: HTMLButtonElement;
  private batchReview!: HTMLButtonElement;
  private reviewSelected = false;
  private previewing = false;
  private countEl!: HTMLElement;
  private gridScroll = 0;
  private generation = 0;
  private searchTimer = 0;
  private disposed = false;
  private openingLanguage = 0;
  private ready = false;
  private cards: CardRow[] = [];
  /**
   * 语言卡（`origin === 'lang'`）单独一份。
   *
   * ★ 2026-12-10：与 `this.cards` 分开存，是这一轮最省事的一个决定 ——
   *   日历 / 批量全选 / 关键词跳卡 / `totalCardCount()` 全都只读 `this.cards`，
   *   语言卡不进去就自动被这些逻辑忽略，不用在每处加一个 `if (isLang)`。
   *   只有 `visible()` 在 `filter === 'lang'` 时才换用这一份。
   */
  private langCards: CardRow[] = [];
  private root: HTMLElement;
  /** 日历当前显示的月份（`year * 12 + month`，0 起算） */
  private calMonth: number;
  /** 日历是否展开（默认收起：卡片区是找卡的地方，日历是偶尔用的筛选器） */
  private calOpen = false;
  /** 日期筛选起点（`YYYY-MM-DD`；空串 = 不筛） */
  private dateFrom = '';
  /** 日期筛选终点（**含**当天；空串 = 不筛） */
  private dateTo = '';
  /** 日历容器 */
  private calEl!: HTMLElement;
  /** 工具栏里的「批量管理」按钮（进出批量态都靠它） */
  private batchBtn!: HTMLButtonElement;
  private listEl!: HTMLElement;

  // ── U12：搜索 / 筛选状态（`filter` 与 hash 双向同步，见 setFilter/initFromHash）──
  private query = '';
  private filter: FilterKey = 'all';
  /**
   * 语言卡的二级分类（`单词 / 句子 / 长文`）。
   *
   * ★ 2026-12-10：只在 `filter === 'lang'` 时有意义，但**不随切走而清零** ——
   *   用户「语言 → 单词」看完再点「全部」找一张卡，回头再点「语言」时
   *   期望回到刚才那一格，而不是又被重置成「全部语言卡」。
   */
  private langKind: LangKindKey = 'all';
 // ★ 2026-11-19（+ m08617）：`includeStudy` 这个独立开关**已删除**。
  //   它当初存在的理由是"点读卡太多会把列表灌满"，代价是"刚生成的卡默认看不见"。
  //   现在「全部」默认就含点读卡（`load()` 固定传 `{ includeStudy: true }`），
  //   想只看点读卡就点「点读卡」那一格 —— 一个维度一件事。
  private searchEl!: HTMLInputElement;
  private clearEl!: HTMLButtonElement;
  private chipsEl!: HTMLElement;
  /**
   * 语言卡二级分类那一行的宿主（默认 `hidden`，只有选中「语言」才出现）。
   *
   * 为什么单独一个容器而不是塞进 `chipsEl`：两行是不同的维度
   * （第一行 = 卡片来历，第二行 = 语言卡形态），混在一个 flex 容器里
   * 会在窄窗口下被挤成同一行，语义就看不出来了。
   */
  private langChipsEl!: HTMLElement;
 // ★ 2026-11-19：`activeChipEl` 字段已删 —— 「当前筛选：X ×」
  //   那一枚药丸整块下线的同时，它的宿主元素也不再创建（见 `render()` 里那段说明）。

  // ── 批量管理（2026-10-22，master 清单第 7 条前半）──
  /** 批量工具条本体（默认 `hidden`，进入批量态才显示） */
  private batchBarEl!: HTMLElement;
  /** 工具条左侧的「已选 N 张」 */
  private batchInfoEl!: HTMLElement;
  /** 「删除所选」（没选中时 `disabled`） */
  private batchDeleteBtn!: HTMLButtonElement;
  /**
   * 已勾选的卡片路径。
   *
   * 存 `path` 而不是索引：列表会重排（清单第 8 条改成新→旧）也会被筛选，
   * 索引一秒就失效，而 path 在整页生命周期里稳定。
   */
  private selected = new Set<string>();
  /** 是否处于批量选择态（`renderCard` 的点击语义由它决定） */
  private batchMode = false;

  constructor(container: HTMLElement) {
    this.root = container;
    // 日历默认显示**本月**
    const now = new Date();
    this.calMonth = now.getFullYear() * 12 + now.getMonth();
    // ★ 先读 hash 再渲染：否则会先画一次"全部"再跳成筛选态，闪一下
    this.initFromHash();
    this.renderSkeleton();
    performance.mark('cardlist-page-load-start');
    void this.load();
    window.addEventListener('keydown', this.onKeyDown);
    // 顶栏「网格/列表」切换（2026-10-20 接线；此前只被已删除的概览页监听）
    window.addEventListener('kmp-cards-view', this.onViewChange);
    window.addEventListener('kmp-card-changed', this.onChanged);
  }

  /**
   * 从 hash 读初始筛选/搜索词（批 B2）。
   *
   * 支持 `#/cards?filter=term&q=xxx&from=2026-11-01&to=2026-11-19`（2026-10-20 起基址是
   * `#/cards`，不再是记忆库的 `#/vault?tab=learn`）。
   * 未知的 filter 值一律回落 `all`（**不猜**）——否则打错一个参数就得到一片空列表，
   * 而用户完全不知道为什么。
   * ★ 2026-11-19：老的 `filter=added7`（7 日新增，已删）与 `&study=1`（含点读卡开关，已删）
   *   落到这里时都**不认识** ⇒ filter 回落 `all`、`study` 参数直接忽略。
   *   也就是说老的分享链接不会报错，只是"7 日新增"那格显示成全部分类 —— 这是可接受的降级，
   *   因为点读卡现在本来就在「全部」里。
   */
  private initFromHash() {
    const restore = remembered && (location.hash === '#/cards' || remembered.hash === location.hash);
    const { params } = parseHash(restore ? remembered?.hash : undefined);
    if (restore && remembered) {
      this.gridScroll = remembered.scroll;
      this.calOpen = remembered.calendar;
    }
    const kind = params.get('kind') as LangKindKey;
    if (LANG_KIND_KEYS.includes(kind)) this.langKind = kind;
    const f = params.get('filter') ?? '';
    // ★ 2026-12-10：「圈选卡」+「名词卡」合并成「概念卡」之后，老链接里的
    //   `filter=capture` / `filter=term` 不能直接回落到 `all` —— 那会让一条
    //   分享出来的链接**静默变成另一个视图**（用户以为"我筛的还是那批卡"，
    //   其实看到的是全部）。两个老键都映射到 `concept`，因为它们合并后
    //   本来就是同一格；这比"回落到全部"更接近用户当初点下去的意思。
    const LEGACY_FILTER: Record<string, FilterKey> = { capture: 'concept', term: 'concept' };
    const mapped = LEGACY_FILTER[f] ?? (f as FilterKey);
    this.filter = (FILTER_KEYS as readonly string[]).includes(mapped) ? mapped : 'all';
    this.query = params.get('q') ?? '';
    // ★ 2026-11-13：日历的日期筛选也进 hash（可分享、可后退）。
    //   格式必须是 `YYYY-MM-DD`，否则一律当"没筛"（不猜）。
    // ★ 2026-11-13（用户反馈第 1 条）：日期筛选**扩成区间**。
    //   `date=YYYY-MM-DD` = 单日（老链接格式不变）；`from`/`to` = 区间。
    //   两条都认 ⇒ 老的分享链接不会失效。
    const one = params.get('date') ?? '';
    const from = params.get('from') ?? '';
    const to = params.get('to') ?? '';
    const isDate = (v: string) => /^\d{4}-\d{2}-\d{2}$/.test(v);
    if (isDate(from) && isDate(to) && from <= to) {
      this.dateFrom = from;
      this.dateTo = to;
    } else if (isDate(one)) {
      this.dateFrom = one;
      this.dateTo = one;
    }
    // ★ 日历要**跟着筛选日期翻到那个月** —— 否则从链接进来时，
    //   日历停在当月、列表却被按另一天筛着，两边对不上（看起来像 bug）。
    if (this.dateFrom) {
      const m = /^(\d{4})-(\d{2})/.exec(this.dateFrom);
      if (m) this.calMonth = Number(m[1]) * 12 + Number(m[2]) - 1;
    }
  }

  private renderSkeleton() {
    this.root.textContent = '';
    const page = document.createElement('div');
    page.className = 'page page-cardlist';

    // ── 日历（可折叠 · 按日期筛选）──
    //
    // ★ 2026-11-13（卡片区 v3 · 用户反馈第 1 条）：原来这块是"学习概览"——
    //   一条 14 天 sparkline。问题是**看不出任何日期信息**：看不出今天几号、
    //   哪几天有产出、能不能按某一天看。用户在卡片页最想干的事之一就是
    //   "我那天圈了些什么"，所以这里换成**真日历**。
    //
    //   · 收起时是一行：`2026 年 11 月 · 本月 3 张 · 展开`（不占首屏）
    //   · 展开后是月视图：有卡的日期带一个小圆点，点一下就按那天筛选
    //   · 每天的张数由**前端的 `created` 字段**聚合（零额外请求）
    const cal = document.createElement('div');
    cal.className = 'cal';
    cal.innerHTML = t('cardlist.renderSkeleton.01');
    const calIcon = cal.querySelector('.cal__toggle-icon') as HTMLElement;
    if (calIcon) setIcon(calIcon, 'calendar');
    page.appendChild(cal);
    this.calEl = cal;
    cal.querySelector('[data-cal-toggle]')?.addEventListener('click', () => {
      this.calOpen = !this.calOpen;
      this.renderCalendar();
    });

    // ── U12 常驻工具栏：搜索 + 状态筛选 + 结果计数 ──
    const bar = document.createElement('div');
    bar.className = 'filter-bar card-toolbar';
    bar.setAttribute('role', 'search');

    const searchWrap = document.createElement('div');
    searchWrap.className = 'search-input-wrap card-toolbar__search';
    const icon = document.createElement('span');
    icon.className = 'search-icon card-toolbar__icon';
    icon.setAttribute('aria-hidden', 'true');
    setIcon(icon, 'search');
    const input = document.createElement('input');
    input.type = 'search';
    input.className = 'search-input card-toolbar__input';
    input.id = 'card-search';
    // ★ placeholder 短一点：原来那句太长会被输入框截断成"在本页筛选：标题 / 关键词 / 结…"
    //   （用户反馈第 3 条），读起来像坏掉了。完整口径放到 title/aria 里。
    input.value = this.query;
    input.placeholder = t('cardsUI.search');
    input.title = t('cardlist.renderSkeleton.03');
    input.setAttribute('aria-label', t('cardlist.renderSkeleton.04'));
    input.autocomplete = 'off';
    const clear = document.createElement('button');
    clear.type = 'button';
    clear.className = 'card-toolbar__clear';
    clear.setAttribute('aria-label', t('cardlist.renderSkeleton.05'));
    clear.title = t('cardlist.renderSkeleton.06');
    setIcon(clear, 'close');
    clear.hidden = true;
    searchWrap.appendChild(icon);
    searchWrap.appendChild(input);
    searchWrap.appendChild(clear);
    bar.appendChild(searchWrap);
    this.searchEl = input;
    this.clearEl = clear;

    // ★ 2026-12-10（A 方案）：两行筛选 chip 共用一个**纵向容器**。
    //   为什么必须包一层：`.card-toolbar` 是 `flex-wrap: wrap` 的横排容器，
    //   把两行 chip 直接当它的孩子时，"换行"发生在**工具栏**这一层 ——
    //   第一行 chip 会被搜索框和「批量管理」挤扁，四个子 chip 又被挤到第一行
    //   的右边（看上去像六个同层选项），或者被拆成两处换行。
    //   包成一个纵向 flex 的容器之后，换行只发生在容器**内部**，
    //   工具栏看到的始终是"一个筛选块"，位置与改动前完全一样。
    const filters = document.createElement('div');
    filters.className = 'card-toolbar__filters';

    const chips = document.createElement('div');
    chips.className = 'filter-chips card-toolbar__chips';
    chips.setAttribute('role', 'group');
    chips.setAttribute('aria-label', t('cardlist.renderSkeleton.07'));
    filters.appendChild(chips);
    this.chipsEl = chips;

    // 语言卡二级分类 —— **懒出现**的第二行。
    //   只在选中「语言」时 `hidden = false`，其余时候完全不占位（`hidden` 而不是
    //   空 div：空 div 在 flex 里仍会占一个 gap，第一行就会莫名其妙地缩一截）。
    //   `role=group` + 独立 `aria-label`：读屏软件把它读成"另一组筛选"，不是第一行的续。
    const langChips = document.createElement('div');
    langChips.className = 'filter-chips card-toolbar__chips card-toolbar__chips--sub';
    langChips.setAttribute('role', 'group');
    langChips.setAttribute('aria-label', t('cardlist.renderSkeleton.13'));
    langChips.hidden = true;
    filters.appendChild(langChips);
    this.langChipsEl = langChips;

    bar.appendChild(filters);
    const count = document.createElement('span');
    count.className = 'card-results-count';
    count.setAttribute('role', 'status');
    this.countEl = count;
    bar.append(count);

    // ★ 2026-11-13（用户反馈第 3 条）：**删掉「共 N 张」**。
    //   「全部」chip 已经说明了总量，再写一遍是冗余；而筛选后的张数
    //   由下面的「当前筛选」提示承担（那才是筛选时才需要的信息）。

    // ★ 2026-11-13（用户反馈第 3 条）：**「今日回顾」整块下线**。
    //   故事轨道（一屏一张的翻页）是个"额外的产品概念"，但这一页的职责是
    //   **找卡 + 读卡**；回顾这类动作交给别处更合适。它还占着工具栏一个显眼位置。

    // 「批量管理」入口（2026-10-22，master 清单第 7 条前半）
    //
    // 放在工具栏最右、计数之后：它是一次「进入另一种模式」的动作，
    // 不是筛选条件，所以不跟 chips 混在一起。
    const batchEnter = document.createElement('button');
    batchEnter.type = 'button';
    batchEnter.className = 'card-toolbar__batch';
    batchEnter.textContent = t('cardlist.renderSkeleton.08');
    batchEnter.title = t('cardlist.renderSkeleton.09');
    batchEnter.setAttribute('aria-pressed', 'false');
    // ★ 2026-11-13（用户反馈第 2 条）：这个按钮**要能来回切**。
    //   以前只能进不能出 —— 退出得去下面那条工具栏找「退出批量」，
    //   同一个动作两个入口，用户会以为按钮坏了。
    batchEnter.addEventListener('click', () => {
      if (this.batchMode) this.exitBatch();
      else this.enterBatch();
    });
    bar.appendChild(batchEnter);
    this.batchBtn = batchEnter;

 // ★ 2026-11-19：**「当前筛选：X（N 张）×」整块下线**。
    //
    //   原来它是"点统计卡 → 列表只剩一半"的可见凭证（批 B2）。但它有两个问题：
    //   ① 它是工具栏里的第 7 个孩子，五颗 chip + 搜索框 + 批量管理一挤，
    //      **必然换行** —— 点一下分类，工具栏从 42px 涨到 81px，卡片整体下移 31px，
    //      看着像页面"跳了一下"；
    //   ② 信息本来就重复：五颗 chip 上各写着本类张数（「圈选卡 26」），
    //      chip 自身的高亮就是"当前是哪一类"的凭证。
    //   现在筛选的可见凭证只剩两处：chip 高亮 + 「（N 张）」在日历行的下钻文案里。
    //   ⚠ 不要再把它加回来压成第二行 —— master 明确"不需要后面出现的选择项"。

    const schedule = () => {
      window.clearTimeout(this.searchTimer);
      this.query = input.value.trim();
      this.reviewSelected = false;
      this.clearEl.hidden = !input.value;
      // Never leave a stale enabled delete button while the results are updating.
      this.batchDeleteBtn.disabled = true;
      this.searchTimer = window.setTimeout(() => this.renderGrid(false), 70);
    };
    input.addEventListener('input', event => {
      if (!(event as InputEvent).isComposing) schedule();
    });
    input.addEventListener('compositionend', schedule);
    input.addEventListener('keydown', e => {
      if (e.isComposing || e.keyCode === 229 || e.key !== 'Escape' || !input.value) return;
      e.preventDefault();
      e.stopPropagation();
      clear.click();
    });
    clear.addEventListener('click', () => {
      input.value = '';
      this.query = '';
      input.focus();
      this.renderGrid();
    });

    page.insertBefore(bar, cal);

    // ── 批量管理工具条（2026-10-22，master 清单第 7 条前半）──
    //
    // 为什么是"按需出现"而不是常驻一行勾选框：
    //   卡片页 99% 的时间是"找一张卡点开看"。常驻勾选框会让每次点击都多一个
    //   "我是要点开还是要勾选"的歧义，而且点击卡片的手感会变（点到左侧勾选区就没反应）。
    //   点「批量管理」才进入选择态，退出就恢复原样。
    const batchBar = document.createElement('div');
    batchBar.className = 'batch-bar';
    batchBar.hidden = true;

    const batchInfo = document.createElement('div');
    batchInfo.className = 'batch-bar__info';
    batchInfo.setAttribute('role', 'status');
    batchBar.appendChild(batchInfo);
    const keep = document.createElement('button');
    const review = document.createElement('button');
    for (const button of [keep, review]) {
      button.type = 'button';
      button.className = 'batch-bar__btn';
      batchBar.append(button);
    }
    this.batchKeep = keep;
    this.batchReview = review;
    keep.addEventListener('click', () => {
      this.selected = new Set(this.visible().filter(c => this.selected.has(c.path)).map(c => c.path));
      this.renderGrid(false);
    });
    review.addEventListener('click', () => {
      this.reviewSelected = !this.reviewSelected;
      this.renderGrid(false);
    });

    const selectAll = document.createElement('button');
    selectAll.type = 'button';
    selectAll.className = 'batch-bar__btn';
    selectAll.textContent = t('cardlist.renderSkeleton.10');
    batchBar.appendChild(selectAll);
    this.batchSelectAll = selectAll;

    const batchDel = document.createElement('button');
    batchDel.type = 'button';
    batchDel.className = 'batch-bar__btn is-danger';
    batchDel.textContent = t('cardlist.renderSkeleton.11');
    batchDel.disabled = true;
    batchBar.appendChild(batchDel);

    const batchExit = document.createElement('button');
    batchExit.type = 'button';
    batchExit.className = 'batch-bar__btn';
    batchExit.textContent = t('cardlist.renderSkeleton.12');
    batchBar.appendChild(batchExit);

    page.appendChild(batchBar);

    this.batchBarEl = batchBar;
    this.batchInfoEl = batchInfo;
    this.batchDeleteBtn = batchDel;

    selectAll.addEventListener('click', () => {
      // 「全选可见」而不是「全选」：用户筛了"名词卡"再全选，意图明显是那一类，
      // 把隐藏的其它卡也勾上等于越过他的筛选条件。
      const vis = this.visible();
      const allOn = vis.every((c) => this.selected.has(c.path));
      for (const c of vis) {
        if (allOn) this.selected.delete(c.path);
        else this.selected.add(c.path);
      }
      this.syncBatch();
      this.renderGrid();
    });

    batchDel.addEventListener('click', () => {
      // ★ 2026-12-10：从**当前这一份源**里挑 —— 语言格下选中的是语言卡，
      //   去 `this.cards` 里找一张都找不到，按钮会变成"点了没反应"。
      const picked = this.visible().filter(c => this.selected.has(c.path));
      if (!picked.length || picked.length !== this.selected.size || batchDel.disabled) return;
      batchDel.disabled = this.previewing = true;
      const generation = this.generation;
      void openCardBatchDelete(
        picked.map((c) => ({ path: c.path, title: c.title, name: c.name })),
        () => {
          closeCardDetail(this.root);
          // 删完退出批量态：选中集合里的路径已经不存在了，留在批量态只会让工具条显示
          // "已选 5 张"而列表里一张勾都没有 —— 看起来像卡住了。
          this.exitBatch();
        },
        () => {
          if (this.disposed || this.generation !== generation || !this.batchMode || picked.length !== this.selected.size) return false;
          const visible = new Set(this.visible().map(row => row.path));
          return picked.every(row => visible.has(row.path) && this.selected.has(row.path));
        },
      ).finally(() => {
        this.previewing = false;
        this.syncBatch();
      });
    });

    batchExit.addEventListener('click', () => this.exitBatch());

    // ── 卡片墙 + 分栏阅读区 ────────────────────────────────────────────
    //
    // ★ 2026-11-13（卡片区 v3）：
    //   · `.card-page` 是一行：左边卡片墙、右边常驻阅读区。
    //     默认只有墙（阅读区 `hidden`）；点卡片进入阅读态（`is-read`），
    //     墙收窄成索引列、阅读区从右边滑出。
    //   · **阅读区位置固定**（Superhuman 式分栏的核心）：换卡时内容原地替换，
    //     眼睛不用重新找位置 —— 这是浮层做不到的。
    const cardPage = document.createElement('div');
    cardPage.className = 'card-page';

    const wall = document.createElement('div');
    wall.className = 'card-wall';
    wall.classList.toggle('list-view', sessionStorage.getItem('kmp-cards-view') === 'list');
    wall.id = 'card-wall';
    for (let i = 0; i < 6; i++) {
      const sk = document.createElement('div');
      sk.className = 'knowledge-card skel';
      sk.textContent = '…';
      wall.appendChild(sk);
    }
    cardPage.appendChild(wall);

    page.appendChild(cardPage);
    // `listEl` = 卡片墙（自检与外部代码按 `.knowledge-card` 找卡片，不依赖容器 id）。
    this.listEl = wall;
    this.root.appendChild(page);
    this.syncToolbar();
  }

  private onChanged = () => { void this.load(); };

  private async load() {
    const generation = ++this.generation;
    try {
 // ★ 2026-11-19（「默认显示所有卡片包括点读卡」）：
      //   `includeStudy` **恒为 true** —— 拉全量，再在前端按分类格分。
      //   以前传的是 `this.includeStudy`（默认 false = 后端不返回点读卡），
      //   于是"刚在书里点出来的卡在卡片区找不到"，只能去翻一个默认关着的开关。
      //   现在分类由 `matchesFilter` 在前端做，后端只负责"给全"。
      //
      // ★ 2026-12-10（语言卡进卡片区）：`includeLang: true` —— **一次 IPC 拿两类卡**，
      //   到这里再按 `origin` 分成两份。
      //   为什么不在点「语言」那一格时再去拉：`_lang/` 只有几十个文件，
      //   而"点一下格子数字才跳出来"会让筛选条看起来像没反应。
      //   分成两份而不是混在一个数组里，是为了让**既有逻辑一行都不用改**：
      //   日历、批量全选、关键词跳卡（`findByTitle`）、`totalCardCount()`
      //   全部只看 `this.cards`（知识卡），语言卡天然碰不到它们。
      const all = await invoke<CardRow[]>('list_cards', {
        includeStudy: true,
        includeLang: true,
      });
      if (this.disposed || this.generation !== generation) return;
      const paths = new Set(all.map(row => row.path));
      this.selected.forEach(path => { if (!paths.has(path)) this.selected.delete(path); });
      this.byTitle.clear();
      this.cards = all.filter((c) => (c.origin ?? '').trim().toLowerCase() !== LANG_ORIGIN);
      this.langCards = all.filter((c) => (c.origin ?? '').trim().toLowerCase() === LANG_ORIGIN);
      for (const row of this.cards) {
        const key = normalizeTitle(row.title);
        const entries = this.byTitle.get(key) ?? [];
        entries.push(row);
        this.byTitle.set(key, entries);
      }
      this.ready = true;
      this.renderChips();
      // 日历上的圆点依赖每张卡的创建日 ⇒ 数据到了才画
      this.renderCalendar();
      this.renderGrid();
      const scrollHost = this.root.closest<HTMLElement>('#app-content');
      if (scrollHost && this.gridScroll) scrollHost.scrollTop = this.gridScroll;
      this.gridScroll = 0;
      this.markPageLoad();
      log(`[page:cards] list=${this.cards.length} lang=${this.langCards.length}`);
    } catch (e) {
      if (this.disposed || this.generation !== generation) return;
      this.ready = false;
      this.batchDeleteBtn.disabled = true;
      this.listEl.replaceChildren();
      console.error('[page:cards] 加载失败:', e);
      const empty = document.createElement('div');
      empty.className = 'empty empty--err';
      empty.textContent = t('cardlist.load.01') + errText(e);
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.className = 'card-empty__reset';
      retry.textContent = t('cardsUI.retry');
      retry.addEventListener('click', () => void this.load());
      empty.append(retry);
      this.listEl.appendChild(empty);
    }
  }

  /**
   * 拉「近 14 天每日新增」并画柱状图。
   *
   * 为什么要走独立命令 `card_daily_new`（而不是拿 `list_cards` 自己算）：
   *   列表行里**没有创建日期**，只有 `mtime_ms`（最后修改时间）。
   *   用 mtime 冒充"新增"，编辑一张旧卡就会让它跳进"今天新增"——
   *   用户看到"我今天学了 5 张新卡"，其实一张新的都没有。
   */
  /**
   * 单个卡片是否命中当前筛选键（与仪表盘/概览的统计卡口径**逐字一致**）。
   *
 * ★ 2026-11-19（+ m08617）：五格全部**互斥**，一次只命中一格。
   *   判定一律看 frontmatter 的 `origin`（用户可以改标题，改了还应该能被筛出来），
   *   「圈选卡」= **没有**任何特殊 origin 的普通卡（含老卡的空串）。
   */
  /**
   * 单个卡片是否命中当前筛选键。
   *
   * ★ 2026-12-10（用户 m05060「合并」）：从五格改为**四格 + 语言**，全部互斥：
   *
   *     全部 / 概念卡 / 关系卡 / 点读卡 / 语言
   *
   *   · **概念卡** = 原「圈选卡」∪ 原「名词卡」：两者都是概念卡，只差生成路径
   *     （圈选生成 / 术语抽取），用户基本分不清。
   *     `origin` 为空串的**老卡**也算进来（批9 口径：缺 origin 的老卡都来自圈选）。
   *   · **语言卡**不进「全部」（`load()` 把两类卡分成两个数组，`matchesFilter`
   *     只作用于 `this.cards`）—— 所以这里根本没有 `case 'lang'`。
   *     它走 `visible()` 的另一条分支，判定在 `matchesLangFilter()`。
   */
  private matchesFilter(c: CardRow): boolean {
    const origin = (c.origin ?? '').trim().toLowerCase();
    switch (this.filter) {
      case 'all':
        return true;
      case 'concept':
        // 概念卡 = 圈选（含老卡空串）∪ 术语。
        // ⚠ `subject`（学科卡）**不在**这个范围内：它本来也不进卡片区，
        //   但真出现时不该被算成"我圈的概念卡"。
        return origin === '' || origin === 'capture' || origin === TERM_ORIGIN;
      case 'bridge':
 // 关系卡（原「桥卡」，）：靠 frontmatter 的 origin 判，不靠标题。
        return origin === BRIDGE_ORIGIN;
      case 'study':
        // 点读卡：在学习区里圈出来的卡。
        return origin === STUDY_ORIGIN;
      case 'lang':
        // 语言卡**不经过这里**（它们不在 `this.cards` 里）。返回 false 而不是 true，
        // 是为了万一将来有人把两类混进同一个数组时，「全部」不会悄悄多出语言卡。
        return false;
      default:
        return true;
    }
  }

  /**
   * 语言卡的二级筛选（`单词 / 句子 / 长文`）。
   *
   * `langKind` 是三档形态（后端 frontmatter `kind`），与图谱家族那个 `kind` 不是一回事
   * —— 语言卡上 `kind` 恒为 `"lang"`，形态在 `lang_kind` 里（见 `types.ts`）。
   */
  private matchesLangFilter(c: CardRow): boolean {
    if (this.langKind === 'all') return true;
    return (c.lang_kind ?? '').trim().toLowerCase() === this.langKind;
  }

  /**
   * 当前要渲染的卡片。
   *
   * ★ 2026-10-22（master 清单第 8 条）：**默认按时间由新到旧**。
   *
   * 为什么在这里排而不是在 `load()` 里排：
   *   `visible()` 是"筛选 + 搜索"的唯一出口，筛出来的结果内部也必须是新的在前；
   *   如果只排 `this.cards`，筛完的顺序就回到后端给的原始顺序了。
   *
   * 排序键用 `mtime_ms`（文件修改时间，秒级毫秒戳）而不是"创建日期"：
   *   `list_cards` 返回的字段里**没有创建日期**（只有 name/path/title/code/anchor/
   *   text_key/origin/status/last_review/due/mtime_ms），拿 mtime 当"最近改动"是
   *   这个接口唯一能给出的时间含义。它在界面上对应卡片底部那句「今天更新 / N 天前更新」，
   *   两者口径一致 —— 不会出现"排在前面但写着 3 天前"这种自相矛盾。
   *
   * 同刻兜底按 `name` 升序：mtime 相同的卡（批量创建/同一秒复制）每次刷新顺序会跳，
   * 加一个稳定次级键就不会了。
   */
  private visible(): CardRow[] {
    if (this.reviewSelected) return [...this.cards, ...this.langCards].filter(row => this.selected.has(row.path));
    const q = this.query.toLowerCase();
    // ★ 2026-12-10：语言卡与知识卡**同一套**搜索/日期/排序，只是源数组不同。
    //   合成一条路径（而不是复制一份函数）靠的是 `matchesOne` 这个闭包 ——
    //   筛选判定那一段有 20 行注释，复制一份必然漂移。
    const src = this.filter === 'lang' ? this.langCards : this.cards;
    const matchesOne = (c: CardRow): boolean =>
      this.filter === 'lang' ? this.matchesLangFilter(c) : this.matchesFilter(c);
    const list = src.filter((c) => {
      if (!matchesOne(c)) return false;
      // ★ 2026-11-13：日历的日期筛选（按 frontmatter `created`，**区间**口径）。
      if (this.dateFrom) {
        const d = (c.created ?? '').trim();
        // 没有创建日的卡不参与日期筛选（frontmatter 缺了 ⇒ 不知道是哪天）
        if (!d || d < this.dateFrom || d > this.dateTo) return false;
      }
      if (!q) return true;
      // ★ 2026-11-13：检索面从「标题/文件名/路径」扩到「**关键词 + 一句话结论**」。
      //   为什么：卡面上现在显示了结论与关键词，用户看到"部署"两个字却搜不到那张卡，
      //   是最典型的"界面给了承诺、检索没兑现"。口径与卡面**同一份数据**（后端回的
      //   `lead` / `keywords`），不另造一套。
      const hay = [
        c.title ?? '',
        c.name ?? '',
        c.path ?? '',
        c.lead ?? '',
        (c.keywords ?? []).join(' '),
      ]
        .join(' ')
        .toLowerCase();
      return hay.includes(q);
    });
    return list.sort((a, b) => {
      const da = a.mtime_ms ?? 0;
      const db = b.mtime_ms ?? 0;
      if (db !== da) return db - da;
      // 并列时按名字排；语种跟着界面走（见 shelf-view 同款注释）
      return String(a.name ?? '').localeCompare(String(b.name ?? ''), currentLocale());
    });
  }

  private syncToolbar() {
    this.clearEl.hidden = this.reviewSelected || !this.searchEl.value;
    this.searchEl.disabled = this.reviewSelected;
    this.batchBtn.disabled = !this.ready && !this.batchMode;
    this.calEl.hidden = this.reviewSelected;
    this.chipsEl.parentElement!.hidden = this.reviewSelected;
    // ★ 2026-12-10：一格五键全是**互斥**筛选键，不再有 `dataset.toggle` 那种并集开关
    //   （「含点读卡」已删），所以这里只剩一条分支。
    this.chipsEl.querySelectorAll<HTMLElement>('.filter-chip').forEach((el) => {
      const on = el.dataset.filter === this.filter;
      el.classList.toggle('active', on);
      el.setAttribute('aria-pressed', on ? 'true' : 'false');
    });
    // 二级行：只有选中「语言」才出现（`hidden` 不占位），并同步它自己的高亮。
    if (this.langChipsEl) {
      this.langChipsEl.hidden = this.filter !== 'lang';
      this.langChipsEl.querySelectorAll<HTMLElement>('.filter-chip').forEach((el) => {
        const on = el.dataset.langKind === this.langKind;
        el.classList.toggle('active', on);
        el.setAttribute('aria-pressed', on ? 'true' : 'false');
      });
    }

 // ★ 2026-11-19：「当前筛选：X（N 张）×」整块下线，
    //   详见 `render()` 里那段说明。这里只保留 chip 高亮这一件事。
    //   筛选后的张数不再单独播报 —— 五颗 chip 上各自写着本类张数。
  }

  // ══════════════════════════════════════════════════════════════════
  // 日历（可折叠 · 按日期筛选）
  // ══════════════════════════════════════════════════════════════════

  /** 每天有多少张卡（按 frontmatter `created` 聚合；没写创建日的卡不计入）。 */
  private dateCounts(): Map<string, number> {
    const out = new Map<string, number>();
    // ★ 2026-12-10：圆点跟着**当前这一份源**走 —— 在「语言」格上时，
    //   日历该显示语言卡的分布。若恒用 `this.cards`，切到语言格后会出现
    //   "日历上满是小圆点、点进去却一片空"（那些天只有知识卡）。
    //   与 `visible()` 同一条源选择规则，两处不能分叉。
    const src = this.filter === 'lang' ? this.langCards : this.cards;
    for (const c of src) {
      const d = (c.created ?? '').trim();
      if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) continue;
      out.set(d, (out.get(d) ?? 0) + 1);
    }
    return out;
  }

  /** `2026-11-13` → `11 月 13 日`（界面上用的短写法）。 */
  private dateLabel(date: string): string {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
    if (!m) return date;
    return t('cardlist.dateLabel.01', { p1: Number(m[2]), p2: Number(m[3]) });
  }

  /** 当前日期筛选的标签：单日 `11 月 13 日`，区间 `11 月 7 日 – 11 月 13 日`。 */
  private dateRangeLabel(): string {
    if (!this.dateFrom) return '';
    if (this.dateFrom === this.dateTo) return this.dateLabel(this.dateFrom);
    return `${this.dateLabel(this.dateFrom)} – ${this.dateLabel(this.dateTo)}`;
  }

  /**
   * 画日历。
   *
   * 收起时是一行（月份 + 本月产出 + 展开提示），展开时是月视图：
   * 有卡的日期带一个小圆点，点一下按那天筛选。
   */
  private renderCalendar() {
    if (!this.calEl) return;
    const title = this.calEl.querySelector('[data-cal-title]') as HTMLElement | null;
    const meta = this.calEl.querySelector('[data-cal-meta]') as HTMLElement | null;
    const panel = this.calEl.querySelector('[data-cal-panel]') as HTMLElement | null;
    const toggle = this.calEl.querySelector('[data-cal-toggle]') as HTMLButtonElement | null;
    if (!title || !meta || !panel || !toggle) return;

    const year = Math.floor(this.calMonth / 12);
    const month = this.calMonth % 12;
    title.textContent = formatMonthYear(year, month + 1);

    const counts = this.dateCounts();
    const prefix = `${year}-${String(month + 1).padStart(2, '0')}`;
    let total = 0;
    let days = 0;
    for (const [d, n] of counts) {
      if (!d.startsWith(prefix)) continue;
      total += n;
      if (n > 0) days += 1;
    }
    // 收起时那一行：筛选生效时优先显示"正在按哪段时间看"
    meta.textContent = this.dateFrom
      ? t('cardlist.renderCalendar.02', { p1: this.dateRangeLabel() })
      : t('cardlist.renderCalendar.03', { total: total, days: days });

    toggle.setAttribute('aria-expanded', this.calOpen ? 'true' : 'false');
    panel.hidden = !this.calOpen;
    // ★ 收起时把面板内容清空：`hidden` 生效与否都无所谓（不留悬挂 DOM）。
    if (!this.calOpen) {
      panel.textContent = '';
      return;
    }

    panel.textContent = '';

    const today = todayStr();

    // ── 左半：月视图 ──────────────────────────────────────────────
    const calBox = document.createElement('div');
    calBox.className = 'cal__cal';

    // 头部：上一月 / 月份 / 下一月 / 回到本日
    //
    // ★ 2026-11-13（用户反馈第 1 条）：原来是「回到本月」—— 只把视图翻回当月，
    //   并不筛选任何东西；用户要的是**回到今天看今天**。所以改成「回到本日」，
    //   点了直接按今天筛，并把视图翻到今天所在的月。
    const head = document.createElement('div');
    head.className = 'cal__head';
    const prev = document.createElement('button');
    prev.type = 'button';
    prev.className = 'cal__nav';
    prev.textContent = '‹';
    prev.title = t('cardlist.renderCalendar.04');
    prev.setAttribute('aria-label', t('cardlist.renderCalendar.05'));
    prev.addEventListener('click', () => {
      this.calMonth -= 1;
      this.renderCalendar();
    });
    const label = document.createElement('div');
    label.className = 'cal__month';
    label.textContent = formatMonthYear(year, month + 1);
    const next = document.createElement('button');
    next.type = 'button';
    next.className = 'cal__nav';
    next.textContent = '›';
    next.title = t('cardlist.renderCalendar.07');
    next.setAttribute('aria-label', t('cardlist.renderCalendar.08'));
    next.addEventListener('click', () => {
      this.calMonth += 1;
      this.renderCalendar();
    });
    const back = document.createElement('button');
    back.type = 'button';
    back.className = 'cal__today';
    back.textContent = t('cardlist.renderCalendar.09');
    back.title = t('cardlist.renderCalendar.10', { today: formatDayLabel(today) });
    back.addEventListener('click', () => {
      const n = new Date();
      this.calMonth = n.getFullYear() * 12 + n.getMonth();
      this.setDateRange(today, today);
    });
    head.append(prev, label, next, back);
    calBox.appendChild(head);

    // ── 快捷区间：把"日期筛选"补完整 ──────────────────────────────
    //
    // 只有"点某一天"的话，"我这周抓了什么"这种问题答不了 ——
    // 逐日点七次不叫筛选，叫手工活。所以给一排快捷区间。
    const shiftDay = (date: string, delta: number): string => {
      const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
      if (!m) return date;
      const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
      d.setDate(d.getDate() + delta);
      return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    };
    const lastDayOfMonth = (() => {
      const d = new Date(year, month + 1, 0);
      return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    })();
    const monthFirst = `${year}-${String(month + 1).padStart(2, '0')}-01`;

    const ranges = document.createElement('div');
    ranges.className = 'cal__ranges';
    const rangeDefs: Array<{ label: string; title: string; from: string; to: string }> = [
      { label: t('cardlist.rangeDefs.01'), title: t('cardlist.rangeDefs.02'), from: today, to: today },
      { label: t('cardlist.rangeDefs.03'), title: t('cardlist.rangeDefs.04'), from: shiftDay(today, -6), to: today },
      { label: t('cardlist.rangeDefs.05'), title: t('cardlist.rangeDefs.06'), from: shiftDay(today, -29), to: today },
      { label: t('cardlist.rangeDefs.07'), title: t('cardlist.rangeDefs.08', { month: formatMonthYear(year, month + 1) }), from: monthFirst, to: lastDayOfMonth },
    ];
    for (const rd of rangeDefs) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'cal__range';
      b.textContent = rd.label;
      b.title = rd.title;
      const on = this.dateFrom === rd.from && this.dateTo === rd.to;
      if (on) b.classList.add('is-on');
      b.setAttribute('aria-pressed', on ? 'true' : 'false');
      b.addEventListener('click', () => {
        this.setDateRange(on ? '' : rd.from, on ? '' : rd.to);
      });
      ranges.appendChild(b);
    }
    // 「全部日期」= 取消日期筛选（跟点两次同一天等价，但更好找）
    const clearRange = document.createElement('button');
    clearRange.type = 'button';
    clearRange.className = 'cal__range cal__range--clear';
    clearRange.textContent = t('cardlist.renderCalendar.11');
    clearRange.title = t('cardlist.renderCalendar.12');
    if (!this.dateFrom) clearRange.classList.add('is-on');
    clearRange.setAttribute('aria-pressed', !this.dateFrom ? 'true' : 'false');
    clearRange.addEventListener('click', () => this.setDateRange('', ''));
    ranges.appendChild(clearRange);
    calBox.appendChild(ranges);

    // ── 星期表头（周一开头）──
    const week = document.createElement('div');
    week.className = 'cal__week';
    for (const w of [t('cardlist.renderCalendar.13'), t('cardlist.renderCalendar.14'), t('cardlist.renderCalendar.15'), t('cardlist.renderCalendar.16'), t('cardlist.renderCalendar.17'), t('cardlist.renderCalendar.18'), t('cardlist.renderCalendar.19')]) {
      const sp = document.createElement('span');
      sp.textContent = w;
      week.appendChild(sp);
    }
    calBox.appendChild(week);

    // ── 日期格子 ──
    const grid = document.createElement('div');
    grid.className = 'cal__grid';
    for (const cell of buildCalMonth(year, month, counts)) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'cal__day';
      b.dataset.date = cell.date;
      if (!cell.inMonth) b.classList.add('is-out');
      if (cell.date === today) b.classList.add('is-today');
      // 落在当前筛选区间里的日子整段高亮（区间比单日常见）
      if (this.dateFrom && cell.date >= this.dateFrom && cell.date <= this.dateTo) {
        b.classList.add('is-in-range');
      }
      if (this.dateFrom && this.dateFrom === this.dateTo && cell.date === this.dateFrom) {
        b.classList.add('is-on');
      }
      const num = document.createElement('span');
      num.className = 'cal__day-num';
      num.textContent = String(cell.day);
      b.appendChild(num);
      if (cell.count > 0) {
        b.classList.add('has-cards');
        const dot = document.createElement('i');
        dot.className = 'cal__dot';
        b.appendChild(dot);
      }
      b.title =
        cell.count > 0
          ? t('cardlist.renderCalendar.20', { date: formatDayLabel(cell.date), count: cell.count })
          : t('cardlist.renderCalendar.21', { date: formatDayLabel(cell.date) });
      // ★ **每一天都能点**（原来只有"有卡的日子"能点 —— 用户反馈"日期筛选功能不全"）：
      //   没卡的日子点下去得到空列表，也得给个明确反馈，而不是一颗点不动的死格。
      b.addEventListener('click', (ev) => {
        const shift = (ev as MouseEvent).shiftKey;
        // Shift+点：从当前选中的那一天拉出一段区间
        if (shift && this.dateFrom && this.dateFrom === this.dateTo && this.dateFrom !== cell.date) {
          const from = this.dateFrom <= cell.date ? this.dateFrom : cell.date;
          const to = this.dateFrom <= cell.date ? cell.date : this.dateFrom;
          this.setDateRange(from, to);
          return;
        }
        // 再点一次同一天 = 取消筛选（点两下比找"清除"按钮快）
        if (this.dateFrom === cell.date && this.dateTo === cell.date) {
          this.setDateRange('', '');
          return;
        }
        this.setDateRange(cell.date, cell.date);
      });
      grid.appendChild(b);
    }
    calBox.appendChild(grid);
    panel.appendChild(calBox);

    // 右半：本月产出清单 —— 同一件事的第二个入口（按天看，而不是按格看）
    const agenda = document.createElement('div');
    agenda.className = 'cal__agenda';
    const ah = document.createElement('div');
    ah.className = 'cal__agenda-h';
    ah.textContent = t('cardlist.renderCalendar.22');
    agenda.appendChild(ah);

    const monthDays = Array.from(counts.entries())
      .filter(([d]) => d.startsWith(prefix))
      .sort((a, b) => (a[0] < b[0] ? 1 : -1));
    if (monthDays.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'cal__agenda-empty';
      empty.textContent = t('cardlist.renderCalendar.23');
      agenda.appendChild(empty);
    }
    for (const [d, n] of monthDays) {
      const row = document.createElement('button');
      row.type = 'button';
      row.className = 'cal__agenda-item';
      if (d === this.dateFrom) row.classList.add('is-on');
      const dt = document.createElement('span');
      dt.className = 'cal__agenda-date';
      dt.textContent = this.dateLabel(d);
      // ★ 2026-12-10：与 `dateCounts()` 同源 —— 否则在「语言」格上时，
      //   右边的日期条会数出 N 张、标题却只列得出知识卡的标题（甚至一个都列不出）。
      const titles = joinList(
        (this.filter === 'lang' ? this.langCards : this.cards)
          .filter((c) => (c.created ?? '').trim() === d)
          .map((c) => c.title),
        'conjunction',
      );
      const ts = document.createElement('span');
      ts.className = 'cal__agenda-titles';
      ts.textContent = titles;
      const num = document.createElement('span');
      num.className = 'cal__agenda-n';
      num.textContent = t('cardlist.renderCalendar.24', { n: n });
      row.append(dt, ts, num);
      row.addEventListener('click', () => {
        this.setDateRange(this.dateFrom === d ? '' : d, this.dateFrom === d ? '' : d);
      });
      agenda.appendChild(row);
    }
    panel.appendChild(agenda);
  }

  /**
   * 按日期**区间**筛选（写进 hash ⇒ 可分享、可后退）。
   *
   * · 单日 = `from === to`（hash 里仍写 `date=`，老链接格式不变）
   * · 区间 = `from` / `to` 两个参数
   * · 两个都传空串 = 清除日期筛选
   */
  private setDateRange(from: string, to: string) {
    const ok = /^\d{4}-\d{2}-\d{2}$/.test(from) && /^\d{4}-\d{2}-\d{2}$/.test(to);
    this.dateFrom = ok ? from : '';
    this.dateTo = ok ? to : '';
    this.renderCalendar();
    this.renderGrid();
  }

  private stateHash() {
    const single = !!this.dateFrom && this.dateFrom === this.dateTo;
    return buildHash('#/cards', {
      filter: this.filter === 'all' ? undefined : this.filter,
      q: this.query || undefined,
      kind: this.filter === 'lang' && this.langKind !== 'all' ? this.langKind : undefined,
      date: single ? this.dateFrom : undefined,
      from: single ? undefined : this.dateFrom || undefined,
      to: single ? undefined : this.dateTo || undefined,
    });
  }

  /**
   * 渲染筛选 chips —— **一格五键 + 语言二级行**。
   *
   * 改动前是"按卡片 status 现算"，于是出现「了解中 12」「已掌握 3」这类
   * **把内部字段值当筛选项**的界面；而且筛选状态不写 hash ⇒ 无法下钻。
   * 现在键集固定、与统计卡一一对应，点一下就把 filter 写进 hash。
   *
 * ★ 2026-12-10（用户 m05060「A 方案 + 合并」）：最终五格
   *   `全部 / 概念卡 / 关系卡 / 点读卡 / 语言`；
   *   选中「语言」时下方展开 `全部 / 单词 / 句子 / 长文`。
   *   · **合并**：「圈选卡」+「名词卡」→「概念卡」（两者都是概念卡，只差生成路径）。
   *   · **语言卡不进「全部」**：「全部」= 全部**知识卡**。两类卡信息结构不同
   *     （语言卡没有结论句/关键词/互链），卡面模板共用不了，混进来「全部」就没意义。
   *
   * ★ 计数改为**一次遍历算完所有桶**。原实现是「临时换 filter 再换回来」
   *   （每格全表遍历一遍），五格 = 五遍；加语言卡与二级行后会变成九遍。
   *   现在两遍：知识卡一遍出四桶、语言卡一遍出四桶。
   *   ⚠ 桶的口径必须与 `matchesFilter` / `matchesLangFilter` **逐字一致**，
   *     否则"格子上写 3、点进去 2 张"这种鬼现象必然出现。
   *
   * ⚠ 五格的**顺序就是 master 报的顺序**，不要按数量或字母重排 ——
   *   用户是照着这个顺序认地方的。
   */
  private renderChips() {
    if (!this.chipsEl) return;
    this.chipsEl.textContent = '';

    // ── 一次遍历：知识卡四桶 ──
    const n = { all: 0, concept: 0, bridge: 0, study: 0 };
    for (const c of this.cards) {
      const origin = (c.origin ?? '').trim().toLowerCase();
      n.all += 1;
      // 与 `matchesFilter` 的 `case 'concept'` 同一条判定
      if (origin === '' || origin === 'capture' || origin === TERM_ORIGIN) n.concept += 1;
      if (origin === BRIDGE_ORIGIN) n.bridge += 1;
      if (origin === STUDY_ORIGIN) n.study += 1;
    }

    const keys: FilterKey[] = ['all', 'concept', 'bridge', 'study', 'lang'];
    for (const key of keys) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'filter-chip';
      b.dataset.filter = key;
      // 「语言」那格的数字是**语言卡总数**（不受二级分类影响）——
      // 一格上的数回答"这类一共多少张"，二级行的数才回答"细分各多少张"。
      const count =
        key === 'lang' ? this.langCards.length : n[key as 'all' | 'concept' | 'bridge' | 'study'];
      b.textContent = `${filterLabel(key)} ${count}`;
      b.setAttribute('aria-pressed', 'false');
      b.addEventListener('click', () => this.setFilter(key));
      this.chipsEl.appendChild(b);
    }

    this.renderLangChips();
  }

  /**
   * 语言卡的二级分类行（`全部 / 单词 / 句子 / 长文`）。
   *
   * 同样一次遍历出四桶。行本身的显隐在 `syncToolbar()` 里切 ——
   * 这里只管内容，避免"渲染时顺手改可见性"两处打架。
   */
  private renderLangChips() {
    if (!this.langChipsEl) return;
    this.langChipsEl.textContent = '';
    const n: Record<LangKindKey, number> = {
      all: this.langCards.length,
      word: 0,
      sentence: 0,
      passage: 0,
    };
    for (const c of this.langCards) {
      const k = (c.lang_kind ?? '').trim().toLowerCase();
      if (k === 'word') n.word += 1;
      else if (k === 'sentence') n.sentence += 1;
      else if (k === 'passage') n.passage += 1;
    }
    for (const key of LANG_KIND_KEYS) {
      const b = document.createElement('button');
      b.type = 'button';
      // `filter-chip--sub`：二级行视觉上比第一行轻一档（见 styles.css 那段）
      b.className = 'filter-chip filter-chip--sub';
      b.dataset.langKind = key;
      b.textContent = `${langKindLabel(key)} ${n[key]}`;
      b.setAttribute('aria-pressed', 'false');
      b.addEventListener('click', () => this.setLangKind(key));
      this.langChipsEl.appendChild(b);
    }
  }

  /**
   * 切换语言卡的二级分类。
   *
   * 与 `setFilter` 分开是因为它**不进 hash**：hash 里只有第一级的 `filter`。
   * 二级是"进了语言那一格之后再细分"，分享一条 `#/cards?filter=lang&lk=word`
   * 对没存过词卡的人毫无意义。切走再切回来沿用上次的选择（`langKind` 不清零）。
   */
  private setLangKind(key: LangKindKey) {
    this.langKind = key;
    this.renderGrid();
  }

  /**
   * 切换筛选键 —— **唯一入口**，同时把 `filter` 写进 hash（批 B2）。
   *
   * ⚠ 用 `history.replaceState` 而不是 `location.hash = ...`：
   *   后者每点一次就往历史里堆一条，连点三下筛选要按四次后退才回得去。
   *   replaceState 只改当前条目 ⇒ 后退键仍回到"进这个页面之前"，符合直觉。
   *   并**保持 `tab` 参数不变**（否则会把用户从「学习」Tab 弹走）。
   */
  private setFilter(key: FilterKey) {
    this.filter = key;
    this.renderCalendar();
    this.renderGrid();
  }

  private resetFilters() {
    this.reviewSelected = false;
    this.query = '';
    this.filter = 'all';
    // ★ 2026-12-10：二级分类也归零 —— 否则下次再点进「语言」时，
    //   界面停在"单词"上而用户以为那是默认态。
    this.langKind = 'all';
    this.dateFrom = '';
    this.dateTo = '';
    if (this.searchEl) this.searchEl.value = '';
    this.renderCalendar();
    this.setFilter('all');
  }

 // ★ 2026-11-19（「不要7日新增了」+ m08530「默认显示所有卡片包括点读卡」）：
  //   这里原来有一个 `setIncludeStudy(v)` —— 「含点读卡」开关的唯一入口。
  //   它连同那个开关一起**删除**了：现在 `load()` 恒拉全量，「点读卡」是五格里的一格，
  //   分类完全在前端 `matchesFilter` 完成，不再有"要重新向后端要一次数据"的路径。

  // ── 批量管理（2026-10-22，master 清单第 7 条前半）──

  /** 进入批量选择态。清空上次的选中（换了模式就该从不选开始，而不是继承旧集合）。 */
  private async enterBatch() {
    if (hasCardDraft() && !(await confirmCardLeave())) return;
    closeCardDetail(this.root);
    this.batchMode = true;
    this.selected.clear();
    this.batchBarEl.hidden = false;
    this.root.classList.add('is-batch');
    this.syncBatch();
    this.syncBatchBtn();
    this.renderGrid();
    this.batchSelectAll.focus({ preventScroll: true });
  }

  /** 退出批量选择态，恢复"点卡片=打开详情"。 */
  private exitBatch() {
    this.reviewSelected = false;
    this.batchMode = false;
    this.selected.clear();
    this.batchBarEl.hidden = true;
    this.root.classList.remove('is-batch');
    this.syncBatch();
    this.syncBatchBtn();
    this.renderGrid();
    this.batchBtn.focus({ preventScroll: true });
  }

  /** 「批量管理」按钮的状态（进出批量态时切成同一个按钮，不要两个入口）。 */
  private syncBatchBtn() {
    if (!this.batchBtn) return;
    this.batchBtn.hidden = this.batchMode;
    this.batchBtn.textContent = this.batchMode ? t('cardlist.syncBatchBtn.01') : t('cardlist.syncBatchBtn.02');
    this.batchBtn.setAttribute('aria-pressed', this.batchMode ? 'true' : 'false');
    this.batchBtn.title = this.batchMode
      ? t('cardlist.syncBatchBtn.03')
      : t('cardlist.syncBatchBtn.04');
  }

  /**
   * 批量态下的单个勾选/取消。
   *
   * 手动 `syncBatch()` 而不是靠 `renderGrid()` 全量重画：勾一张卡就把整个列表重建，
   * 滚动位置会跳、`staggerEnter` 会重放动画 —— 视觉上像"闪了一下"。
   * 这里只切换那一张卡的类名。
   */
  private toggleSelect(path: string, card: HTMLElement) {
    const on = !this.selected.has(path);
    if (on) this.selected.add(path);
    else this.selected.delete(path);
    card.classList.toggle('is-selected', on);
    card.setAttribute('aria-checked', String(on));
    const check = card.querySelector<HTMLInputElement>('.knowledge-card__check');
    if (check) check.checked = on;
    if (this.reviewSelected) this.renderGrid(false);
    else this.syncBatch();
  }

  private syncBatch(list = this.visible()) {
    if (!this.batchMode) return;
    const n = this.selected.size;
    const visible = list.filter(row => this.selected.has(row.path)).length;
    const hidden = n - visible;
    this.batchInfoEl.textContent = hidden
      ? t('cardsUI.hidden', { n, hidden }) : t('cardlist.syncBatch.01', { n });
    this.batchKeep.hidden = !hidden;
    this.batchKeep.textContent = visible ? t('cardsUI.keep', { n: visible }) : t('cardsUI.clear');
    this.batchReview.hidden = !hidden && !this.reviewSelected;
    this.batchReview.textContent = this.reviewSelected ? t('cardsUI.filters') : t('cardsUI.review', { n });
    this.batchSelectAll.hidden = this.reviewSelected;
    this.batchSelectAll.disabled = !list.length;
    this.batchSelectAll.textContent = visible && visible === list.length
      ? t('cardsUI.unselect') : t('cardlist.renderSkeleton.10');
    this.batchDeleteBtn.disabled = this.previewing || !this.ready || !n || hidden > 0;
    this.batchDeleteBtn.textContent = n && !hidden ? t('cardlist.syncBatch.02', { n }) : t('cardlist.syncBatch.03');
  }

  private isListView(): boolean {
    return this.listEl.classList.contains('list-view');
  }

  private renderGrid(animate = true) {
    window.clearTimeout(this.searchTimer);
    if (!this.ready || this.disposed) return;
    const next = this.stateHash();
    if (location.hash.split('?')[0] === '#/cards' && location.hash !== next) {
      history.replaceState(history.state, '', next);
    }
    if (!this.selected.size) this.reviewSelected = false;
    const list = this.visible();
    this.syncToolbar();
    this.syncBatch(list);
    this.countEl.textContent = t('cardsUI.count', { n: list.length });
    this.thumbnails?.disconnect();
    this.listEl.textContent = '';
    // ★ 2026-12-10：空态判断看**当前这一份源**。以前只看 `this.cards`，
    //   于是在「语言」格上、库里有语言卡但没有知识卡时，会显示
    //   「还没有卡片」——明明右边该有东西。两处（这里与下面 `p2`）同口径。
    const source = this.reviewSelected ? list : this.filter === 'lang' ? this.langCards : this.cards;
    if (source.length === 0 && !this.query) {
      const empty = document.createElement('div');
      empty.className = 'empty';
      // 语言卡一张都没有时，说清楚"从哪儿来"——否则用户以为这功能坏了。
      empty.textContent =
        this.filter === 'lang' ? t('cardlist.renderGrid.09') : t('cardlist.renderGrid.01');
      this.listEl.appendChild(empty);
      this.syncToolbar();
      return;
    }
    if (list.length === 0) {
      const wrap = document.createElement('div');
      wrap.className = 'card-empty';
      const title = document.createElement('div');
      title.className = 'card-empty__title';
      title.textContent = t('cardlist.renderGrid.02');
      const d = document.createElement('div');
      d.className = 'card-empty__desc';
      const parts: string[] = [];
      if (this.query) parts.push(t('cardlist.renderGrid.03', { query: this.query }));
      // 语言格下的空态要报**二级分类**（"单词"），不是"语言"——
      // 报"语言"会让用户以为整类都空了。
      if (this.filter === 'lang') {
        if (this.langKind !== 'all') parts.push(t('cardlist.renderGrid.04', { p1: langKindLabel(this.langKind) }));
      } else if (this.filter !== 'all') {
        parts.push(t('cardlist.renderGrid.04', { p1: filterLabel(this.filter) }));
      }
      if (this.dateFrom) parts.push(t('cardlist.renderGrid.05', { p1: this.dateRangeLabel() }));
      d.textContent = parts.length
        ? t('cardlist.renderGrid.06', { p1: parts.join(' + '), p2: source.length })
        : t('cardlist.renderGrid.07', { p1: source.length });
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'card-empty__reset';
      btn.textContent = t('cardlist.renderGrid.08');
      btn.addEventListener('click', () => this.resetFilters());
      wrap.appendChild(title);
      wrap.appendChild(d);
      if (this.query && this.filter !== 'lang') {
        const language = document.createElement('button');
        language.type = 'button';
        language.className = 'card-empty__reset';
        language.textContent = t('cardsUI.language');
        language.addEventListener('click', () => {
          this.langKind = 'all';
          this.setFilter('lang');
        });
        wrap.append(language);
      }
      wrap.appendChild(btn);
      this.listEl.appendChild(wrap);
      this.syncToolbar();
      return;
    }
    const fragment = document.createDocumentFragment();
    for (const c of list) fragment.append(this.renderCard(c));
    this.listEl.append(fragment);
    if (animate) {
      // Bound the delay for large collections and respect reduced motion.
      if (!window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) {
        staggerEnter(Array.from(this.listEl.querySelectorAll<HTMLElement>('.knowledge-card')).slice(0, 10), 24);
      }
    }
    this.syncToolbar();
  }

  private renderCard(c: CardRow): HTMLElement {
    const days = Math.max(0, Math.floor((Date.now() - (c.mtime_ms ?? 0)) / 86_400_000));
    const updatedLabel = days === 0 ? t('cardlist.updatedLabel.01') : t('cardlist.updatedLabel.02', { days: days });

    const card = document.createElement('article');
    card.className = 'knowledge-card';
    card.dataset.name = c.name;
    card.dataset.path = c.path;
    // ★ 2026-11-13（v3.3 回归）：卡片**回到今天第一版（方案 B）** ——
    //   类型区分靠 `data-kind` 驱动的左侧色条 + 类型 pill，**不再整卡着色**。
    //   `data-kind` = 图谱家族（与 `app/card-kind.ts` 同一套），仍是唯一的颜色依据。
    card.dataset.kind = cardKindOf(c);
    card.tabIndex = 0;
    card.setAttribute('role', 'button');

    // 批量态：卡片左侧长出一个勾选框，点击整张卡 = 勾选/取消（不再打开详情）。
    //
    // 为什么勾选框只在批量态存在：非批量态下多一个可点区域会让"点卡片打开详情"出现
    // 死区（点在勾选框上不响应），这是最常见的一种"点了没反应"投诉来源。
    if (this.batchMode) {
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.tabIndex = -1;
      box.className = 'knowledge-card__check';
      box.checked = this.selected.has(c.path);
      box.setAttribute('aria-label', t('cardlist.renderCard.01', { title: c.title }));
      // 勾选框自己也要处理点击：点击会冒泡到 card 的 click，若两边都切换就会切两次
      box.addEventListener('click', (e) => {
        e.stopPropagation();
        this.toggleSelect(c.path, card);
      });
      card.appendChild(box);
      if (box.checked) card.classList.add('is-selected');

      // 批量态下整张卡是"多选项"，不是按钮 —— 读屏软件据此播报
      card.setAttribute('role', 'checkbox');
      card.setAttribute('aria-checked', box.checked ? 'true' : 'false');
    }

    // ── 标题 ────────────────────────────────────────────────────────────
    const title = document.createElement('div');
    title.className = 'card-title';
    title.textContent = c.title || c.name;
    card.appendChild(title);

    // ── 音标（只有语言卡有）────────────────────────────────────────────
    //
    // ★ 2026-12-10：单词卡多一行 `/ˈwɜːd/`。这是"背单词"和"看概念卡"最直观的差别，
    //   卡面上有音标，一眼就知道这一格是词卡，不用去读 pill。
    //   句子/长文卡没有音标（`lang_phonetic` 为空）⇒ 这一段整个不出现。
    const ph = (c.lang_phonetic ?? '').trim();
    if (ph) {
      const phEl = document.createElement('div');
      phEl.className = 'card-phonetic';
      phEl.textContent = ph;
      card.appendChild(phEl);
    }
    // ★ 2026-11-14（用户反馈）：**整卡不再挂原生 `title`**。
    //   原来这里写的是 `card.title = \`${c.title}\n${typeLabel}：${typeTitle}\``，
    //   靠浏览器的原生 title 提示承载"这张卡是怎么来的"。
    //   ⚠ 但原生 title 有三个躲不掉的问题：
    //     ① **样式是系统级的**（白底黑字的小黄框），与整套深色浮层完全不搭；
    //     ② Chrome 的规则是"悬停元素自己没有 title 时，往上找最近的祖先"——
    //        所以悬停**结论文字**时，整卡的 title 也会弹出来，
    //        结果它和我们的深色浮层**叠在一起**（用户实拍就是这个现象）；
    //     ③ 内容本身冗余：标题已经显示在卡面上了，又抄一遍。
    //   ⇒ 类型信息改放**详情浮层**里的一行小字（见 `CardDetail.ts`），
    //     那里才是"想读这张卡"的场合；列表上只留扫读要用的内容。

    // ── 关键词栏（小一号、不加粗）──────────────────────────────────────
    //
    // ★ 2026-11-14（用户定下的结构）：标题 → 关键词 → 结论 → 时间。
    //   关键词原来是**药丸**，现在改成一行安静的文字（`deepseek · 开放平台`），
    //   与设计稿的「封面 A」一致。
    //   ⚠ 但**保留可点**：真有对应概念卡时点它仍能跳过去（与详情面板同一套纪律），
    //   只是外观退成文字，不做成标签。
    const kwLine = document.createElement('div');
    kwLine.className = 'card-kwline';
    // ★ 2026-11-17（布局优化 batch 2）：**与标题重复的关键词不再渲染**。
    //
    // 起因（实测）：这一版所有卡的 `keywords[0]` 就是标题本身 —— 14 张卡
    // `kwSameAsTitle` 全为 true，于是每张卡第二行都是「离子键」这种
    // 与第一行一模一样的字，一屏 14 张 = 14 行纯重复。
    //
    // ⚠ 这是**显示层**过滤，不动卡片数据：正文里那个词还在，详情面板、
    //   搜索、图谱连线全都照旧。理由是"重复"是版面的毛病，不是数据的毛病。
    // ⚠ 只滤掉**与标题逐字相同**的那些，其它关键词原样保留 —— 有真词的卡
    //   这一行完全不变（图谱里 32 张单关键词卡大多如此）。
    const norm = (s: string) => s.replace(/\s+/g, '').toLowerCase();
    const titleKey = norm(c.title);
    const allKws = (c.keywords ?? []).filter((kw) => norm(kw) !== titleKey);
    // ★ 2026-11-14：列表视图只显示 **2 个**关键词（那一列窄，三个词塞不下），
    //   网格视图仍是 3 个。超出的用尾部省略号 / 「+N」表示。
    const maxKw = this.isListView() ? 2 : 3;
    const kws = allKws.slice(0, maxKw);
    // ★ 2026-11-14：先算 `more` —— 下面挂 chip 提示时要拿它做判断。
    const more = allKws.length - kws.length;
    kws.forEach((kw, i) => {
      if (i > 0) {
        const sep = document.createElement('span');
        sep.className = 'card-kwsep';
        sep.textContent = '·';
        kwLine.appendChild(sep);
      }
      const hits = this.related(kw, c.path);
      const chip = document.createElement(hits.length ? 'button' : 'span');
      chip.className = 'card-kw';
      chip.textContent = kw;
      if (hits.length) {
        chip.setAttribute('type', 'button');
        chip.dataset.keyword = kw;
        chip.classList.add('card-kw--link');
        chip.title = t('cardlist.renderCard.02', { kw });
        chip.addEventListener('click', e => {
          e.stopPropagation();
          chooseCard(kw, hits, (path, title) => void openCardDetail(this.root, path, title));
        });
        chip.addEventListener('keydown', e => e.stopPropagation());
      }
      kwLine.appendChild(chip);
    });
    if (more > 0) {
      const m = document.createElement('span');
      m.className = 'card-kw card-kw--more';
      // 列表视图用「…」（尾部省略号），网格视图用「+N」（明说还剩几个）。
      // 两个视图口径不同是刻意的：列表那一列只有 190px，「+2」会挤掉词本身。
      m.textContent = this.isListView() ? '…' : `+${more}`;
      kwLine.appendChild(m);
    }
    if (kwLine.childElementCount > 0) card.appendChild(kwLine);

    // ── 悬停：把**被省略掉的关键词**露出来 ─────────────────────────────
    //
    // 关键词不是普通文字 —— 每个词都是**入口**（点它打开对应的概念卡）。
    // 所以浮层给的是一份**可点的列表**，而不是一串纯文本。
    if (more > 0) {
      attachHoverTip(kwLine, () => ({
        title: t('cardlist.renderCard.03', { length: allKws.length }),
        items: allKws.map((kw) => {
          const hits = this.related(kw, c.path);
          return {
            label: kw,
            onClick: hits.length
              ? () => chooseCard(kw, hits, (path, title) => void openCardDetail(this.root, path, title))
              : undefined,
          };
        }),
      }));
    }

    // 一句话结论：详情面板里那个青色块的同一句（后端从正文抽的同一份数据）
    const lead = document.createElement('div');
    lead.className = 'card-lead';
    const leadText = c.lead ?? '';
    // ★ 2026-11-17（布局优化 batch 2）：**占位结论不按正文排版**。
    //
    // 起因（实测）：14 张卡的结论全是「<标题>：解释待补充。」—— 这是后端
    //   在正文还没写时按既有口径补的占位（term_cards.rs:294），不是"摘要"。
    //   原来它和真结论一样吃 `card-lead` 的字号与两行截断，于是每张卡
    //   正文位置都躺着一句重复标题的假摘要，一屏 14 张 = 14 句。
    //
    // 处理：**换成一枚浅灰小字标记，不再占正文位置**。事实没被抹掉
    //   （用户仍然知道这张卡还没解释），只是不让它冒充内容。
    //   真结论（哪怕只有几个字）走原来的 `card-lead`，一个字都不变。
    //
    // ★ 2026-12-07 · i18n：**整句换成当前语种**，不再做「掐头」手术。
    //   原来这里是 `leadText.replace(/^.*?[：:]/, '')` —— 把「<标题>：」前缀
    //   切掉、只留尾巴。中文界面看着没问题，但英文界面上那串尾巴仍然是中文
    //   （数据里写的就是中文），于是 `|| t('cardlist.bare.01')` 这条兜底
    //   **永远走不到**（`replace` 的结果非空）⇒ 界面上直接露出一句中文。
    //   现在判据与文案分家：
    //   判「是不是占位」交给 `card-body.ts::isPendingLead`（判的是**磁盘数据**），
    //   显示用 `cardlist.bare.01`（判的是**界面语种**）。
    //
    //   ⚠ 这里用**短的** `bare.01`（「解释待补充」），不用详情面板那条长句：
    //     它是一枚 11px 的行内 pill，长句会把卡片顶成两行。语义上两个 key
    //     也不一样 —— 短的那条只说「还没有解释」，长的那条还交代了"这卡是
    //     自动补建的"（详情面板有整块宽度交代这件事）。
    const isPlaceholderLead = isPendingLead(leadText);
    if (isPlaceholderLead) {
      lead.classList.add('card-lead--pending');
      lead.textContent = t('cardlist.bare.01');
    } else {
      lead.textContent = leadText;
    }
    if (!lead.textContent) {
      // 取不到结论就不显示这一段 —— 留一块空白比写一句"暂无摘要"干净
      lead.remove();
    } else {
      card.appendChild(lead);
      // ★ 2026-11-14：列表视图把结论压成一行 ⇒ 悬停看全文。
      //   浮层组件会先量一次有没有被截断，**没截断就不弹**（不制造噪音）。
      // ⚠ 占位那枚不挂浮层：它本身就是"没有内容"的说明，弹出来还是同一句。
      if (!isPlaceholderLead) attachHoverTip(lead, () => ({ text: c.lead ?? '' }));
    }

    if (c.image && this.thumbnails && !this.isListView()) {
      const image = document.createElement('img');
      image.className = 'card-list-thumb';
      image.alt = '';
      image.decoding = 'async';
      image.dataset.rel = c.image;
      image.addEventListener('error', () => image.remove(), { once: true });
      card.appendChild(image);
      this.thumbnails.observe(image);
    }

    // ── 底部：制作时间（字号小）────────────────────────────────────────
    //
    // ★ 2026-11-14（用户定下的结构最后一段）：只留时间。
    //   「已掌握」绿标与卡片编号都撤了 —— 前者是复习体系的残留（10-20 已下线），
    //   后者对用户没有意义却占着页脚最显眼的位置。
    const foot = document.createElement('div');
    foot.className = 'card-foot';
    const time = document.createElement('span');
    time.className = 'card-time';
    const clockIcon = document.createElement('span');
    clockIcon.className = 'icon';
    clockIcon.setAttribute('aria-hidden', 'true');
    setIcon(clockIcon, 'clock');
    time.appendChild(clockIcon);
    time.appendChild(document.createTextNode(updatedLabel));
    const kind = document.createElement('span');
    const origin = c.origin?.toLowerCase();
    kind.className = 'card-category';
    kind.textContent = origin === 'lang' ? langKindName(c.lang_kind) || filterLabel('lang') : typeBadge(origin);
    if (origin !== 'lang') kind.title = typeTitle(origin);
    const badgeIcon = document.createElement('span');
    badgeIcon.className = 'icon';
    badgeIcon.setAttribute('aria-hidden', 'true');
    setIcon(badgeIcon, origin === 'bridge' ? 'link' : origin === 'study' ? 'bookmark'
      : origin === 'lang' ? 'book' : origin === 'capture' ? 'region' : 'card');
    kind.prepend(badgeIcon);
    foot.append(kind, time);
    card.insertBefore(foot, title);
    if (kwLine.childElementCount) card.append(kwLine);

    card.addEventListener('click', () => {
      if (this.batchMode) {
        this.toggleSelect(c.path, card);
        return;
      }
      // ★ 2026-11-13（v3.4）：点卡片 = **原版** —— 页面正中弹出那张悬浮卡
      //   （`renderCardDetail` → `openFloatCard`）。右侧分栏那一版撤掉了。
      void this.openDetail(c);
    });
    card.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        if (this.batchMode) {
          this.toggleSelect(c.path, card);
          return;
        }
        void this.openDetail(c);
      }
    });

    // 右键菜单：编辑 / 删除（共享实现，见 app/card-menu.ts）
    // 删除后必须**先关详情**再重拉列表 —— 详情面板里还挂着已删那张卡的内容，
    // 不关就会留下一个"看得见但已经不存在"的面板。
    // 批量态下不挂右键菜单：那时用户要的是"勾选集合"，弹出一个只作用于单张卡的菜单
    // 会让人以为"右键删了就等于把勾选的都删了"。
    if (!this.batchMode) {
      // `lang` 标记让菜单在语言卡上**只给删除**（「编辑」会把 JSON 数据块
      // 当普通正文回写，详见 `CardRef.lang` 那段注释）。
      const moreBtn = document.createElement('button');
      moreBtn.type = 'button';
      moreBtn.className = 'card-list-menu';
      moreBtn.title = t('panel.moreOps');
      moreBtn.setAttribute('aria-label', t('settings-ui.renderGear.02', { label: c.title }));
      moreBtn.setAttribute('aria-haspopup', 'menu');
      setIcon(moreBtn, 'more');
      moreBtn.addEventListener('keydown', e => e.stopPropagation());
      moreBtn.addEventListener('click', e => {
        e.stopPropagation();
        const { left, bottom } = moreBtn.getBoundingClientRect();
        card.dispatchEvent(new MouseEvent('contextmenu', { clientX: left, clientY: bottom }));
      });
      if (!kwLine.childElementCount) card.append(kwLine);
      kwLine.append(moreBtn);
      attachCardMenu(
        card,
        {
          path: c.path,
          title: c.title,
          name: c.name,
          lang: (c.origin ?? '').trim().toLowerCase() === LANG_ORIGIN,
        },
        () => {
          closeCardDetail(this.root);
        }
      );
    }

    return card;
  }

  private related(keyword: string, current: string): CardRow[] {
    if (this.batchMode) return [];
    return (this.byTitle.get(normalizeTitle(keyword)) ?? []).filter(row => row.path !== current);
  }

  private async openDetail(c: CardRow) {
    ++this.openingLanguage;
    if ((c.origin ?? '').trim().toLowerCase() === LANG_ORIGIN) {
      if (hasCardDraft() && !(await confirmCardLeave())) return;
      await this.openLangDetail(c);
      return;
    }
    await openCardDetail(this.root, c.path, c.title);
  }

  private async openLangDetail(c: CardRow) {
    const request = this.openingLanguage;
    try {
      const card = await invoke<LangCardData>('lang_read_card', { path: c.path });
      if (this.disposed || request !== this.openingLanguage || hasCardDraft() || this.batchMode) return;
      closeCardDetail(this.root);
      // ⚠ 标题与副标题必须**通过 options 传**，不能在返回后去 `querySelector` 补 ——
      //   `openFloatCard` 是"没传 title 就不创建 `<h2>`、没传 tags 就不创建
      //   `.detail-panel__kw`"（见 floating-card.ts:120-138）。先建后补会拿到 null，
      //   表现是浮层顶部空着一块、只剩一个 ✕。
      const kindName = langKindName(c.lang_kind);
      const handle = openFloatCard(this.root, {
        title: c.title,
        tags: kindName ? [kindName] : [],
        dialogLabel: c.title,
      });
      handle.card.dataset.name = c.name;
      handle.body.textContent = '';
      // `skipHeadword`：浮层头部（title）已经写着这个词，内容层不再重复一遍。
      handle.body.appendChild(renderLangBody(card, { skipHeadword: true }));
    } catch (e) {
      console.error('[page:cards] lang_read_card 失败:', e);
      const err = document.createElement('div');
      this.root.querySelector('.cardlist-error')?.remove();
      err.textContent = t('cardlist.openDetail.01', { title: c.title, err: errText(e) });
      this.root.appendChild(err).className = 'cardlist-error';
    }
  }

  private markPageLoad() {
    performance.mark('cardlist-page-load-end');
    performance.measure('cardlist-page-load', 'cardlist-page-load-start', 'cardlist-page-load-end');
    const m = performance.getEntriesByName('cardlist-page-load').pop() as PerformanceMeasure | undefined;
    if (m) document.documentElement.dataset.pageLoadMs = m.duration.toFixed(0);
  }

  /**
   * 关闭当前打开的卡（Esc 走这条）。
   *
   * ★ 2026-11-13（v3.4）：这里曾被改成"优先关右侧分栏阅读区"，
   *   现在打开方式已经回到**原版浮层**，所以恢复成"关掉宿主里的浮层"。
   */
  private closeDetail() {
    closeCardDetail(this.root);
  }

  private onViewChange = (e: Event) => {
    const mode = (e as CustomEvent).detail as 'grid' | 'list';
    sessionStorage.setItem('kmp-cards-view', mode);
    this.listEl.classList.toggle('list-view', mode === 'list');
    this.renderGrid(false);
  };

  private onKeyDown = (e: KeyboardEvent) => {
    if (e.isComposing || e.keyCode === 229 || e.defaultPrevented ||
      document.querySelector('.kmp-modal-mask, .kmp-ctxmenu, .img-lb, dialog[open]')) return;
    if (e.key === 'Escape') {
      if (this.root.querySelector('.detail-panel')) {
        this.closeDetail();
        return;
      }
      // 批量态先退出批量，再清筛选 —— 顺序反了的话，按一次 Esc 会同时
      // 退出批量**并**清掉筛选，用户会觉得自己刚才那一步被"撤销"了。
      if (this.batchMode) {
        this.exitBatch();
        return;
      }
      if (this.calOpen) {
        this.calOpen = false;
        this.renderCalendar();
        return;
      }
      if (this.query) {
        this.clearEl.click();
        return;
      }
      // ★ 2026-12-10：语言格下的二级分类也算"筛过"—— 在「语言 · 单词」上按 Esc
      //   应该先回到「语言 · 全部」，而不是一步跳回"全部卡片"（那等于连大类也丢了）。
      if (this.filter === 'lang' && this.langKind !== 'all') {
        this.setLangKind('all');
        return;
      }
      if (this.dateFrom) this.setDateRange('', '');
      else if (this.filter !== 'all') this.resetFilters();
    }
  };

  public currentCardCount(): number {
    return this.root.querySelectorAll('.knowledge-card:not(.skel)').length;
  }
  public totalCardCount(): number {
    return this.cards.length;
  }
  /** 供自检读当前筛选状态（批 B2：`status` → `filter`，语义键）。 */
  public filterState(): { query: string; filter: FilterKey } {
    return { query: this.query, filter: this.filter };
  }
  public hasDetailPanel(): boolean {
    return !!this.root.querySelector('.detail-panel');
  }

  public unmount() {
    this.disposed = true;
    this.thumbnails?.disconnect();
    remembered = {
      hash: this.stateHash(),
      scroll: this.root.closest<HTMLElement>('#app-content')?.scrollTop ?? 0,
      calendar: this.calOpen,
    };
    window.clearTimeout(this.searchTimer);
    closeCardDetail(this.root);
    window.removeEventListener('kmp-card-changed', this.onChanged);
    window.removeEventListener('keydown', this.onKeyDown);
    window.removeEventListener('kmp-cards-view', this.onViewChange);
  }
}
