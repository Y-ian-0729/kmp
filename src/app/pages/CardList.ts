import './card-list.css';
import { chooseCard } from '../card-matches';
import { hasCardDraft, confirmCardLeave } from '../card-draft';
import { invoke } from "@tauri-apps/api/core";
import { staggerEnter } from "../stagger";
import { createIcon, setIcon } from "../icons";
import { type CardRow } from "../types";
import { log as log } from "../log";
import {
  beginCardLookup,
  closeCardDetail,
  loading,
  openCardDetail,
} from "../components/card-lookup";
import { cardToast } from "../card-dialog";
import { attachCardMenu, openCardBatchDelete } from "../card-menu";
import { attachHoverTip } from "../components/HoverTip";
import { parseHash, buildHash } from "../components/Router";
import { kindOf, typeBadge, typeTitle } from "../card-kind";
import { isPendingLead, normalizeTitle } from "../card-body";
import { renderLangBody } from "../lang/render";
import type { LangCard as LangCardData } from "../lang/types";
import { openFloatCard } from "../components/floating-card";
import { currentLocale, errText, formatDayLabel, formatMonthYear, joinList, t } from "../locale";

function cardKindOf(c: CardRow): string {
  return kindOf(c.origin, (c.keywords ?? []).length, c.kind);
}

type FilterKey = typeof FILTER_KEYS[number];

/** 语言卡二级分类（只有 `filter === 'lang'` 时有意义）。 */
type LangKindKey = typeof LANG_KIND_KEYS[number];

const LANG_ORIGIN = 'lang';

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

function langKindName(raw: string | undefined): string {
  const k = (raw ?? '').trim().toLowerCase();
  if (k === 'word' || k === 'sentence' || k === 'passage') return langKindLabel(k);
  return (raw ?? '').trim();
}

/** 日历里的一天。 */
interface CalDay {
  date: string;
  day: number;
  inMonth: boolean;
  count: number;
}

// 日历和同名卡选择保留原始顺序。各分类首次显示时才生成排序副本。
class Catalog {
  byTitle = new Map<string, CardRow[]>();
  groups: Record<FilterKey, CardRow[]> = { all: [], concept: [], bridge: [], study: [], lang: [] };
  languages: Record<LangKindKey, CardRow[]> = { all: this.groups.lang, word: [], sentence: [], passage: [] };
  dates = new Map<string, string[]>();
  langDates = new Map<string, string[]>();
  private searchText = new WeakMap<CardRow, string>();
  private sorted = new Map<CardRow[], CardRow[]>();
  private locale = currentLocale();

  constructor(rows: CardRow[]) {
    for (const row of rows) {
      const origin = (row.origin ?? '').trim().toLowerCase();
      const lang = origin === LANG_ORIGIN;
      if (lang) {
        this.groups.lang.push(row);
        const kind = (row.lang_kind ?? '').trim().toLowerCase();
        if (kind === 'word' || kind === 'sentence' || kind === 'passage') this.languages[kind].push(row);
      } else {
        this.groups.all.push(row);
        if (!origin || origin === 'capture' || origin === 'term') this.groups.concept.push(row);
        if (origin === 'bridge' || origin === 'study') this.groups[origin].push(row);
        const key = normalizeTitle(row.title);
        const group = this.byTitle.get(key) ?? [];
        group.push(row);
        this.byTitle.set(key, group);
      }
      const date = (row.created ?? '').trim();
      if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) continue;
      const dates = lang ? this.langDates : this.dates;
      const titles = dates.get(date) ?? [];
      titles.push(row.title);
      dates.set(date, titles);
    }
  }

  ordered(filter: FilterKey, kind: LangKindKey): CardRow[] {
    if (this.locale !== currentLocale()) {
      this.sorted.clear();
      this.locale = currentLocale();
    }
    const group = filter === 'lang' ? this.languages[kind] : this.groups[filter];
    let rows = this.sorted.get(group);
    if (!rows) {
      const { compare } = new Intl.Collator(this.locale);
      rows = group.slice().sort((a, b) => (b.mtime_ms ?? 0) - (a.mtime_ms ?? 0) ||
        compare(a.name ?? '', b.name ?? ''));
      this.sorted.set(group, rows);
    }
    return rows;
  }

  matches(c: CardRow, query: string): boolean {
    let text = this.searchText.get(c);
    if (text === undefined) {
      text = [c.title, c.name, c.path, c.lead, c.keywords?.join(' ')].join(' ').toLowerCase();
      this.searchText.set(c, text);
    }
    return text.includes(query);
  }
}

// 周一开头，固定六行，避免切换月份时高度跳动。
function buildCalMonth(year: number, month: number, counts: Map<string, string[]>): CalDay[] {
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
      count: counts.get(date)?.length ?? 0,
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
const otherDialog = () => document.querySelector('.kmp-modal-mask, .kmp-ctxmenu, .img-lb, dialog[open]');

export class CardList {
  private catalog = new Catalog([]);
  private cardsByRow = new WeakMap<CardRow, { el: HTMLElement; days: number }>();
  private cardLayout = '';
  private thumbnails = typeof IntersectionObserver === 'undefined' ? undefined : new IntersectionObserver(entries => {
    for (const entry of entries) {
      if (!entry.isIntersecting || !entry.target.isConnected) continue;
      const img = entry.target as HTMLImageElement;
      this.thumbnails?.unobserve(img);
      const cardPath = img.closest<HTMLElement>('.knowledge-card')?.dataset.path;
      const rel = img.dataset.rel;
      if (!cardPath || !rel) continue;
      void invoke<string>('card_asset_data_url', { cardPath, rel }).then(url => {
        if (!this.disposed && url.startsWith('data:image/')) img.src = url;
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
  private displayed: CardRow[] = [];
  private opening?: { row: CardRow; article?: HTMLElement };
  private syncPager?: () => void;
  private anchor?: string;
  private ready = false;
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
  private langKind: LangKindKey = 'all';
  private searchEl!: HTMLInputElement;
  private clearEl!: HTMLButtonElement;
  private resetEl!: HTMLButtonElement;
  private chipsEl!: HTMLElement;
  private langChipsEl!: HTMLElement;

  // ── 批量管理（2026-10-22，master 清单第 7 条前半）──
  /** 批量工具条本体（默认 `hidden`，进入批量态才显示） */
  private batchBarEl!: HTMLElement;
  /** 工具条左侧的「已选 N 张」 */
  private batchInfoEl!: HTMLElement;
  /** 「删除所选」（没选中时 `disabled`） */
  private batchDeleteBtn!: HTMLButtonElement;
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
    const LEGACY_FILTER: Record<string, FilterKey> = { capture: 'concept', term: 'concept' };
    const mapped = LEGACY_FILTER[f] ?? (f as FilterKey);
    this.filter = (FILTER_KEYS as readonly string[]).includes(mapped) ? mapped : 'all';
    this.query = params.get('q') ?? '';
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

    const cal = document.createElement('div');
    cal.className = 'cal';
    cal.innerHTML = t('cardlist.renderSkeleton.01');
    const calIcon = cal.querySelector('.cal__toggle-icon') as HTMLElement;
    if (calIcon) setIcon(calIcon, 'calendar');
    page.appendChild(cal);
    this.calEl = cal;
    const toggle = cal.querySelector<HTMLButtonElement>('[data-cal-toggle]')!;
    toggle.addEventListener('click', () => {
      this.calOpen = !this.calOpen;
      this.renderCalendar();
    });
    const rangeClear = document.createElement('button');
    rangeClear.className = 'cal__clear';
    rangeClear.type = 'button';
    rangeClear.hidden = true;
    rangeClear.title = t('cardlist.renderCalendar.12');
    rangeClear.setAttribute('aria-label', rangeClear.title);
    setIcon(rangeClear, 'close');
    rangeClear.onclick = () => {
      this.setDateRange('', '');
      toggle.focus({ preventScroll: true });
    };
    toggle.after(rangeClear);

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
    input.setAttribute('aria-controls', 'card-wall');
    input.setAttribute('aria-keyshortcuts', 'Control+f Meta+f');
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
    const shortcut = document.createElement('kbd');
    shortcut.textContent = 'Ctrl F';
    shortcut.setAttribute('aria-hidden', 'true');
    searchWrap.append(shortcut);
    bar.appendChild(searchWrap);
    this.searchEl = input;
    this.clearEl = clear;

    const filters = document.createElement('div');
    filters.className = 'card-toolbar__filters';

    const chips = document.createElement('div');
    chips.className = 'filter-chips card-toolbar__chips';
    chips.setAttribute('role', 'group');
    chips.setAttribute('aria-label', t('cardlist.renderSkeleton.07'));
    filters.appendChild(chips);
    this.chipsEl = chips;
    const reset = document.createElement('button');
    reset.type = 'button';
    reset.className = 'card-toolbar__reset';
    reset.textContent = t('cardlist.renderGrid.08');
    reset.onclick = () => this.resetFilters();
    this.resetEl = reset;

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

    const batchEnter = document.createElement('button');
    batchEnter.type = 'button';
    batchEnter.className = 'card-toolbar__batch';
    batchEnter.textContent = t('cardlist.renderSkeleton.08');
    batchEnter.title = t('cardlist.renderSkeleton.09');
    batchEnter.setAttribute('aria-pressed', 'false');
    batchEnter.addEventListener('click', () => {
      if (this.batchMode) this.exitBatch();
      else this.enterBatch();
    });
    bar.appendChild(batchEnter);
    this.batchBtn = batchEnter;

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
      if (e.isComposing || e.keyCode === 229 || otherDialog()) return;
      if (e.key === 'ArrowDown' || e.key === 'Enter') {
        e.preventDefault();
        this.renderGrid(false);
        this.focusCard(0);
        return;
      }
      if (e.key !== 'Escape' || !input.value) return;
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
      const visible = this.visible().filter(c => this.selected.has(c.path));
      this.selected = new Set(visible.length < this.selected.size ? visible.map(c => c.path) : []);
      this.renderGrid(false);
      if (keep.hidden) this.batchSelectAll.focus();
    });
    review.addEventListener('click', () => {
      this.reviewSelected = !this.reviewSelected;
      this.renderGrid(false);
    });

    const selectAll = document.createElement('button');
    selectAll.type = 'button';
    selectAll.className = 'batch-bar__btn';
    selectAll.textContent = t('cardlist.renderSkeleton.10');
    selectAll.setAttribute('aria-keyshortcuts', 'Control+a Meta+a');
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
      this.anchor = undefined;
      // 「全选可见」而不是「全选」：用户筛了"名词卡"再全选，意图明显是那一类，
      // 把隐藏的其它卡也勾上等于越过他的筛选条件。
      const vis = this.visible();
      const allOn = vis.every((c) => this.selected.has(c.path));
      for (const c of vis) {
        if (allOn) this.selected.delete(c.path);
        else this.selected.add(c.path);
      }
      this.renderGrid(false);
    });

    batchDel.addEventListener('click', () => {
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

    const cardPage = document.createElement('div');
    cardPage.className = 'card-page';

    const wall = document.createElement('div');
    wall.className = 'card-wall';
    wall.classList.toggle('list-view', sessionStorage.getItem('kmp-cards-view') === 'list');
    wall.id = 'card-wall';
    for (let i = 0; i < 6; i++) {
      const sk = document.createElement('div');
      sk.className = 'knowledge-card skel';
      sk.setAttribute('aria-hidden', 'true');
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
    this.listEl.setAttribute('aria-busy', 'true');
    this.countEl.textContent = t('cardsUI.loading');
    this.syncBatch(this.displayed);
    try {
      const all = await invoke<CardRow[]>('list_cards', {
        includeStudy: true,
        includeLang: true,
      });
      if (this.disposed || this.generation !== generation) return;
      const paths = new Set(all.map(row => row.path));
      this.selected.forEach(path => { if (!paths.has(path)) this.selected.delete(path); });
      this.catalog = new Catalog(all);
      this.cardsByRow = new WeakMap();
      this.thumbnails?.disconnect();
      this.ready = true;
      this.listEl.setAttribute('aria-busy', 'false');
      this.renderChips();
      // 日历上的圆点依赖每张卡的创建日 ⇒ 数据到了才画
      this.renderCalendar();
      this.renderGrid();
      const scrollHost = this.root.closest<HTMLElement>('#app-content');
      if (scrollHost && this.gridScroll) scrollHost.scrollTop = this.gridScroll;
      this.gridScroll = 0;
      this.markPageLoad();
      log(`[page:cards] list=${this.catalog.groups.all.length} lang=${this.catalog.groups.lang.length}`);
    } catch (e) {
      if (this.disposed || this.generation !== generation) return;
      this.ready = false;
      this.listEl.setAttribute('aria-busy', 'false');
      this.countEl.textContent = '';
      this.displayed = [];
      this.syncPager?.();
      this.syncToolbar();
      this.syncBatch(this.displayed);
      this.thumbnails?.disconnect();
      this.listEl.replaceChildren();
      console.error('[page:cards] 加载失败:', e);
      const empty = document.createElement('div');
      empty.className = 'empty empty--err';
      empty.setAttribute('role', 'alert');
      empty.textContent = t('cardlist.load.01') + errText(e);
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.className = 'card-empty__reset';
      retry.textContent = t('cardsUI.retry');
      retry.addEventListener('click', () => {
        retry.disabled = true;
        void this.load();
      });
      empty.append(retry);
      this.listEl.appendChild(empty);
    }
  }

  private visible(): CardRow[] {
    if (this.reviewSelected) return this.catalog.ordered('all', 'all')
      .concat(this.catalog.ordered('lang', 'all')).filter(row => this.selected.has(row.path));
    const rows = this.catalog.ordered(this.filter, this.langKind);
    const q = this.query.toLowerCase();
    if (!this.dateFrom && !q) return rows;
    return rows.filter(row => {
      if (this.dateFrom) {
        const date = (row.created ?? '').trim();
        if (date < this.dateFrom || date > this.dateTo) return false;
      }
      return !q || this.catalog.matches(row, q);
    });
  }

  private syncToolbar() {
    this.clearEl.hidden = this.reviewSelected || !this.searchEl.value;
    this.searchEl.disabled = this.reviewSelected;
    this.resetEl.hidden = !this.query && !this.dateFrom && this.filter === 'all';
    this.batchBtn.disabled = !this.ready && !this.batchMode;
    this.calEl.hidden = this.reviewSelected;
    this.chipsEl.parentElement!.hidden = this.reviewSelected;
    this.langChipsEl.hidden = this.filter !== 'lang';
    const activate = (group: HTMLElement, key: string, value: string) => {
      for (const el of group.querySelectorAll<HTMLElement>('.filter-chip')) {
        const on = el.dataset[key] === value;
        el.classList.toggle('active', on);
        el.setAttribute('aria-pressed', String(on));
      }
    };
    activate(this.chipsEl, 'filter', this.filter);
    activate(this.langChipsEl, 'langKind', this.langKind);
  }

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

  private renderCalendar(focusDay?: string) {
    if (!this.calEl) return;
    const title = this.calEl.querySelector('[data-cal-title]') as HTMLElement | null;
    const meta = this.calEl.querySelector('[data-cal-meta]') as HTMLElement | null;
    const panel = this.calEl.querySelector('[data-cal-panel]') as HTMLElement | null;
    const toggle = this.calEl.querySelector('[data-cal-toggle]') as HTMLButtonElement | null;
    if (!title || !meta || !panel || !toggle) return;
    this.calEl.querySelector<HTMLButtonElement>('.cal__clear')!.hidden = !this.dateFrom;

    const year = Math.floor(this.calMonth / 12);
    const month = this.calMonth % 12;
    title.textContent = formatMonthYear(year, month + 1);

    const counts = this.filter === 'lang' ? this.catalog.langDates : this.catalog.dates;
    const prefix = `${year}-${String(month + 1).padStart(2, '0')}`;
    let total = 0;
    let days = 0;
    for (const [d, titles] of counts) {
      if (!d.startsWith(prefix)) continue;
      total += titles.length;
      days += 1;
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

    const focused = panel.contains(document.activeElement) ? document.activeElement as HTMLButtonElement : null;
    const focusIndex = focused ? Array.from(panel.querySelectorAll('button')).indexOf(focused) : -1;
    focusDay ??= focused?.dataset.date;
    panel.textContent = '';
    const today = todayStr();

    // ── 左半：月视图 ──────────────────────────────────────────────
    const calBox = document.createElement('div');
    calBox.className = 'cal__cal';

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
        if (!on && !rd.to.startsWith(prefix)) {
          this.calMonth = Number(rd.to.slice(0, 4)) * 12 + Number(rd.to.slice(5, 7)) - 1;
        }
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
    const cursor = focusDay ?? [this.dateFrom, today, monthFirst].find(d => d.startsWith(prefix));
    grid.addEventListener('keydown', e => {
      const date = (e.target as HTMLElement).dataset.date;
      if (!date || e.isComposing || e.altKey || e.metaKey || e.ctrlKey || otherDialog()) return;
      const delta = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1
        : e.key === 'ArrowUp' ? -7 : e.key === 'ArrowDown' ? 7 : 0;
      if (!delta) return;
      e.preventDefault();
      const nextDay = shiftDay(date, delta);
      if (!nextDay.startsWith(prefix)) {
        this.calMonth += Math.sign(delta);
        this.renderCalendar(nextDay);
        return;
      }
      const next = grid.querySelector<HTMLButtonElement>(`[data-date="${nextDay}"]`)!;
      grid.querySelector<HTMLButtonElement>('[tabindex="0"]')!.tabIndex = -1;
      next.tabIndex = 0;
      next.focus();
    });
    for (const cell of buildCalMonth(year, month, counts)) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'cal__day';
      b.dataset.date = cell.date;
      b.tabIndex = cell.date === cursor ? 0 : -1;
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
      b.setAttribute('aria-label', b.title);
      b.setAttribute('aria-pressed', String(b.classList.contains('is-in-range')));
      if (cell.date === today) b.setAttribute('aria-current', 'date');
      // ★ **每一天都能点**（原来只有"有卡的日子"能点 —— 用户反馈"日期筛选功能不全"）：
      //   没卡的日子点下去得到空列表，也得给个明确反馈，而不是一颗点不动的死格。
      b.addEventListener('click', (ev) => {
        if (!cell.inMonth) this.calMonth += cell.date < monthFirst ? -1 : 1;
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
    for (const [d, entries] of monthDays) {
      const row = document.createElement('button');
      row.type = 'button';
      row.className = 'cal__agenda-item';
      if (d === this.dateFrom) row.classList.add('is-on');
      const dt = document.createElement('span');
      dt.className = 'cal__agenda-date';
      dt.textContent = this.dateLabel(d);
      const titles = joinList(entries, 'conjunction');
      const ts = document.createElement('span');
      ts.className = 'cal__agenda-titles';
      ts.textContent = titles;
      const num = document.createElement('span');
      num.className = 'cal__agenda-n';
      num.textContent = t('cardlist.renderCalendar.24', { n: entries.length });
      row.append(dt, ts, num);
      row.addEventListener('click', () => {
        this.setDateRange(this.dateFrom === d ? '' : d, this.dateFrom === d ? '' : d);
      });
      agenda.appendChild(row);
    }
    panel.appendChild(agenda);
    if (focusDay) grid.querySelector<HTMLButtonElement>('[tabindex="0"]')?.focus();
    else if (focusIndex >= 0) panel.querySelectorAll('button')[focusIndex]?.focus();
  }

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

  private renderChips() {
    const chip = (label: string, count: number, onClick: () => void) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'filter-chip';
      const n = document.createElement('span');
      n.className = 'card-filter-count';
      n.textContent = String(count);
      b.append(label + ' ', n);
      b.onclick = onClick;
      return b;
    };
    this.chipsEl.replaceChildren(...FILTER_KEYS.map(key => {
      const b = chip(filterLabel(key), this.catalog.groups[key].length, () => this.setFilter(key));
      b.dataset.filter = key;
      return b;
    }), this.resetEl);
    this.langChipsEl.replaceChildren(...LANG_KIND_KEYS.map(key => {
      const b = chip(langKindLabel(key), this.catalog.languages[key].length, () => this.setLangKind(key));
      b.classList.add('filter-chip--sub');
      b.dataset.langKind = key;
      return b;
    }));
  }

  private setLangKind(key: LangKindKey) {
    this.langKind = key;
    this.renderGrid();
  }

  private setFilter(key: FilterKey) {
    this.filter = key;
    this.renderCalendar();
    this.renderGrid();
  }

  private resetFilters() {
    this.reviewSelected = false;
    this.query = '';
    this.filter = 'all';
    this.langKind = 'all';
    this.dateFrom = '';
    this.dateTo = '';
    if (this.searchEl) this.searchEl.value = '';
    this.setFilter('all');
    this.searchEl.focus();
  }

  // ── 批量管理（2026-10-22，master 清单第 7 条前半）──

  /** 进入批量选择态。清空上次的选中（换了模式就该从不选开始，而不是继承旧集合）。 */
  private async enterBatch() {
    if (hasCardDraft() && !(await confirmCardLeave())) return;
    if (this.disposed || !this.ready) return;
    this.closeDetail();
    this.batchMode = true;
    this.selected.clear();
    this.batchBarEl.hidden = false;
    this.root.classList.add('is-batch');
    this.syncBatchBtn();
    this.renderGrid();
    this.batchSelectAll.focus({ preventScroll: true });
  }

  /** 退出批量选择态，恢复"点卡片=打开详情"。 */
  private exitBatch() {
    this.anchor = undefined;
    this.reviewSelected = false;
    this.batchMode = false;
    this.selected.clear();
    this.batchBarEl.hidden = true;
    this.root.classList.remove('is-batch');
    this.syncBatchBtn();
    this.renderGrid();
    if (!this.ready) this.syncToolbar();
    (this.ready ? this.batchBtn : this.listEl.querySelector<HTMLButtonElement>('.card-empty__reset'))?.focus({ preventScroll: true });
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

  private toggleSelect(path: string, card: HTMLElement, extend: boolean) {
    const index = this.displayed.findIndex(c => c.path === path);
    if (index < 0) return;
    const anchor = extend && this.anchor ? this.displayed.findIndex(c => c.path === this.anchor) : -1;
    const focused = card.contains(document.activeElement);
    const on = !this.selected.has(path);
    if (anchor < 0) this.anchor = path;
    const start = anchor < 0 ? index : Math.min(anchor, index);
    for (let i = start; i <= Math.max(anchor, index); i++) {
      const row = this.displayed[i];
      if (on) this.selected.add(row.path);
      else this.selected.delete(row.path);
      this.markSelected(this.cardsByRow.get(row)!.el, on);
    }
    if (!this.reviewSelected) {
      this.syncBatch(this.displayed);
      return;
    }
    this.renderGrid(false);
    if (focused) {
      if (this.reviewSelected) this.focusCard(Math.min(start, this.displayed.length - 1));
      else this.batchSelectAll.focus();
    }
  }

  private markSelected(card: HTMLElement, on: boolean) {
    card.classList.toggle('is-selected', on);
    card.setAttribute('aria-checked', String(on));
    const check = card.querySelector<HTMLInputElement>('.knowledge-card__check');
    if (check) check.checked = on;
  }

  private syncBatch(list?: CardRow[]) {
    if (!this.batchMode) return;
    list ??= this.visible();
    const n = this.selected.size;
    const visible = list.filter(row => this.selected.has(row.path)).length;
    const hidden = n - visible;
    const busy = !this.ready || this.listEl.getAttribute('aria-busy') === 'true';
    this.batchInfoEl.textContent = hidden
      ? t('cardsUI.hidden', { n, hidden }) : t('cardlist.syncBatch.01', { n });
    this.batchKeep.hidden = !n || this.reviewSelected;
    this.batchKeep.disabled = this.batchReview.disabled = busy;
    this.batchKeep.textContent = visible && hidden ? t('cardsUI.keep', { n: visible }) : t('cardsUI.clear');
    this.batchReview.hidden = !n;
    this.batchReview.setAttribute('aria-pressed', String(this.reviewSelected));
    this.batchReview.textContent = this.reviewSelected ? t('cardsUI.filters') : t('cardsUI.review', { n });
    this.batchSelectAll.hidden = this.reviewSelected;
    this.batchSelectAll.disabled = busy || !list.length;
    this.batchSelectAll.textContent = visible && visible === list.length
      ? t('cardsUI.unselect') : t('cardlist.renderSkeleton.10');
    this.batchDeleteBtn.disabled = this.previewing || busy || !n || hidden > 0;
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
    this.displayed = list;
    if (this.anchor && !list.some(row => row.path === this.anchor)) this.anchor = undefined;
    this.syncPager?.();
    this.syncToolbar();
    this.syncBatch(list);
    this.countEl.textContent = this.listEl.getAttribute('aria-busy') === 'true' ? t('cardsUI.loading') : t('cardsUI.count', { n: list.length });
    if (!list.length) this.listEl.replaceChildren();
    const source = this.reviewSelected ? list : this.catalog.groups[this.filter === 'lang' ? 'lang' : 'all'];
    if (source.length === 0 && !this.query) {
      const empty = document.createElement('div');
      empty.className = 'empty';
      // 语言卡一张都没有时，说清楚"从哪儿来"——否则用户以为这功能坏了。
      empty.textContent =
        this.filter === 'lang' ? t('cardlist.renderGrid.09') : t('cardlist.renderGrid.01');
      this.listEl.appendChild(empty);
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
      const actions = document.createElement('div');
      actions.className = 'card-empty__actions';
      if (this.query && this.filter !== 'lang') {
        const language = document.createElement('button');
        language.type = 'button';
        language.className = 'card-empty__reset';
        language.textContent = t('cardsUI.language');
        language.addEventListener('click', () => {
          this.langKind = 'all';
          this.setFilter('lang');
        });
        actions.append(language);
      }
      actions.append(btn);
      wrap.append(actions);
      this.listEl.appendChild(wrap);
      return;
    }
    this.updateCards(list, animate);
  }

  private updateCards(rows: CardRow[], animate: boolean) {
    const layout = [this.batchMode, this.isListView(), currentLocale()].join('/');
    if (layout !== this.cardLayout) {
      this.cardsByRow = new WeakMap();
      this.cardLayout = layout;
      this.thumbnails?.disconnect();
    }
    const now = Date.now();
    const nodes = rows.map(row => {
      const days = Math.max(0, Math.floor((now - (row.mtime_ms ?? 0)) / 86_400_000));
      const cached = this.cardsByRow.get(row);
      if (!cached || cached.days !== days) {
        const el = this.renderCard(row, days);
        this.cardsByRow.set(row, { el, days });
        return el;
      }
      const el = cached.el;
      if (this.batchMode) {
        const checked = this.selected.has(row.path);
        if (el.classList.contains('is-selected') !== checked) this.markSelected(el, checked);
      }
      return el;
    });
    // 筛选通常只增删少量节点。保留仍在原位的卡片与已经解码的缩略图。
    const keep = new Set(nodes);
    for (let el = this.listEl.firstElementChild; el;) {
      const next = el.nextElementSibling;
      if (!keep.has(el as HTMLElement)) el.remove();
      el = next;
    }
    let cursor = this.listEl.firstElementChild;
    for (const el of nodes) {
      if (el === cursor) cursor = cursor.nextElementSibling;
      else this.listEl.insertBefore(el, cursor);
    }
    if (animate && !window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) {
      staggerEnter(nodes.slice(0, 10), 24);
    }
  }

  private renderCard(c: CardRow, days: number): HTMLElement {
    const updatedLabel = days === 0 ? t('cardlist.updatedLabel.01') : t('cardlist.updatedLabel.02', { days: days });

    const card = document.createElement('article');
    card.className = 'knowledge-card';
    card.dataset.name = c.name;
    card.dataset.path = c.path;
    card.dataset.kind = cardKindOf(c);
    card.tabIndex = 0;
    card.setAttribute('role', 'button');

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
        this.toggleSelect(c.path, card, e.shiftKey);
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

    const ph = (c.lang_phonetic ?? '').trim();
    if (ph) {
      const phEl = document.createElement('div');
      phEl.className = 'card-phonetic';
      phEl.textContent = ph;
      card.appendChild(phEl);
    }

    const kwLine = document.createElement('div');
    kwLine.className = 'card-kwline';
    const norm = (s: string) => s.replace(/\s+/g, '').toLowerCase();
    const titleKey = norm(c.title);
    const allKws = (c.keywords ?? []).filter((kw) => norm(kw) !== titleKey);
    const maxKw = this.isListView() ? 2 : 3;
    const kws = allKws.slice(0, maxKw);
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
    const isPlaceholderLead = isPendingLead(leadText);
    if (isPlaceholderLead) {
      lead.classList.add('card-lead--pending');
      lead.textContent = t('cardlist.bare.01');
    } else {
      lead.textContent = leadText;
    }
    if (lead.textContent) {
      card.appendChild(lead);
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

    const foot = document.createElement('div');
    foot.className = 'card-foot';
    const time = document.createElement('span');
    time.className = 'card-time';
    time.append(createIcon('clock', 'icon'), updatedLabel);
    const kind = document.createElement('span');
    const origin = c.origin?.toLowerCase();
    kind.className = 'card-category';
    kind.textContent = origin === 'lang' ? langKindName(c.lang_kind) || filterLabel('lang') : typeBadge(origin);
    if (origin !== 'lang') kind.title = typeTitle(origin);
    kind.prepend(createIcon(origin === 'bridge' ? 'link' : origin === 'study' ? 'bookmark'
      : origin === 'lang' ? 'book' : origin === 'capture' ? 'region' : 'card', 'icon'));
    foot.append(kind, time);
    card.insertBefore(foot, title);
    if (kwLine.childElementCount) card.append(kwLine);

    const activate = (e: MouseEvent | KeyboardEvent) => {
      if (this.batchMode) this.toggleSelect(c.path, card, e.shiftKey);
      else void this.openDetail(c);
    };
    card.addEventListener('click', activate);
    card.addEventListener('keydown', e => {
      if (e.isComposing || e.keyCode === 229 || e.altKey || e.ctrlKey || e.metaKey || otherDialog()) return;
      if (e.key.startsWith('Arrow') || e.key === 'Home' || e.key === 'End') {
        e.preventDefault();
        const i = this.displayed.indexOf(c);
        const columns = this.isListView() ? 1 : getComputedStyle(this.listEl).gridTemplateColumns.split(' ').length;
        const target = e.key === 'Home' ? 0 : e.key === 'End' ? this.displayed.length - 1
          : e.key === 'ArrowLeft' ? i - 1 : e.key === 'ArrowRight' ? i + 1
          : e.key === 'ArrowUp' ? i - columns : i + columns;
        if (target < 0 && e.key === 'ArrowUp' && !this.searchEl.disabled) this.searchEl.focus();
        else this.focusCard(target);
        return;
      }
      if (e.key !== 'Enter' && e.key !== ' ') return;
      e.preventDefault();
      if (!e.repeat) activate(e);
    });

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
    return (this.catalog.byTitle.get(normalizeTitle(keyword)) ?? []).filter(row => row.path !== current);
  }

  private focusCard(index: number) {
    const card = this.cardsByRow.get(this.displayed[index])?.el;
    if (!card?.isConnected) return;
    card.focus({ preventScroll: true });
    card.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }

  // 翻页只沿当前可见列表走。追问和关键词保留自己的返回链，编辑时不接管方向键。
  private attachPager = (panel: HTMLElement, path: string) => {
    const pager = document.createElement('div');
    pager.className = 'card-pager';
    const position = document.createElement('span');
    position.setAttribute('role', 'status');
    const button = (direction: number) => {
      const b = document.createElement('button');
      b.type = 'button';
      const key = direction < 0 ? 'ArrowLeft' : 'ArrowRight';
      const label = t(direction < 0 ? 'cardsUI.previous' : 'cardsUI.next');
      b.title = label + (direction < 0 ? ' (←)' : ' (→)');
      b.setAttribute('aria-label', label);
      b.setAttribute('aria-keyshortcuts', key);
      setIcon(b, 'chevron');
      b.onclick = () => {
        const index = this.displayed.findIndex(row => row.path === path);
        const next = this.displayed[index + direction];
        if (index >= 0 && next && !this.opening) void this.openDetail(next);
      };
      return b;
    };
    const prev = button(-1);
    const next = button(1);
    pager.append(prev, position, next);
    panel.querySelector('.detail-panel__close')?.before(pager);
    this.syncPager = () => {
      const index = this.displayed.findIndex(row => row.path === path);
      pager.hidden = index < 0 || this.displayed.length < 2;
      prev.disabled = index <= 0;
      next.disabled = index < 0 || index + 1 >= this.displayed.length;
      position.textContent = (index + 1) + ' / ' + this.displayed.length;
      pager.setAttribute('aria-busy', String(!!this.opening));
    };
    this.syncPager();
    panel.addEventListener('keydown', e => {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
      if (e.defaultPrevented || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey || e.isComposing ||
        e.keyCode === 229 || otherDialog() || pager.hidden || panel.classList.contains('is-editing') ||
        (e.target as HTMLElement).closest('input,textarea,select,[contenteditable],pre,audio,video') ||
        window.getSelection()?.isCollapsed === false) return;
      e.preventDefault();
      if (!e.repeat) (e.key === 'ArrowLeft' ? prev : next).click();
    });
  };

  private async openDetail(c: CardRow) {
    if (this.opening?.row === c || this.disposed || this.batchMode) return;
    const request = { row: c, article: this.cardsByRow.get(c)?.el };
    this.opening?.article?.removeAttribute('aria-busy');
    this.opening = request;
    request.article?.setAttribute('aria-busy', 'true');
    this.syncPager?.();
    const onClose = () => {
      this.syncPager = undefined;
      queueMicrotask(() => {
        if (this.disposed || this.batchMode || this.hasDetailPanel() || otherDialog()) return;
        if (document.activeElement === document.body || this.listEl.contains(document.activeElement)) {
          this.focusCard(this.displayed.findIndex(row => row.path === c.path));
        }
      });
    };
    try {
      if (c.origin?.trim().toLowerCase() !== LANG_ORIGIN) {
        await openCardDetail(this.root, c.path, c.title, { onClose, onBrowse: this.attachPager });
      } else {
        await this.openLangDetail(c, onClose);
      }
    } finally {
      if (this.opening === request) {
        this.opening = undefined;
        request.article?.removeAttribute('aria-busy');
        this.syncPager?.();
      }
    }
  }

  private async openLangDetail(c: CardRow, onClose: () => void) {
    const request = beginCardLookup(this.root);
    if (hasCardDraft() && !(await confirmCardLeave())) return;
    if (!request.current()) return;
    let body: HTMLElement;
    try {
      const card = await invoke<LangCardData>('lang_read_card', { path: c.path });
      if (!request.current() || this.disposed || hasCardDraft() || this.batchMode) return;
      body = renderLangBody(card, { skipHeadword: true });
    } catch (e) {
      if (request.current()) cardToast(t('cardlist.openDetail.01', { title: c.title, err: errText(e) }), 'err');
      return;
    }
    loading.delete(this.root);
    const kindName = langKindName(c.lang_kind);
    const handle = openFloatCard(this.root, {
      title: c.title, tags: kindName ? [kindName] : [], dialogLabel: c.title,
      onClose: () => { loading.delete(this.root); onClose(); },
    });
    handle.card.dataset.name = c.name;
    handle.card.dataset.path = c.path;
    handle.body.appendChild(body);
    this.attachPager(handle.card, c.path);
  }

  private markPageLoad() {
    performance.mark('cardlist-page-load-end');
    performance.measure('cardlist-page-load', 'cardlist-page-load-start', 'cardlist-page-load-end');
    const m = performance.getEntriesByName('cardlist-page-load').pop() as PerformanceMeasure | undefined;
    if (m) document.documentElement.dataset.pageLoadMs = m.duration.toFixed(0);
  }

  private closeDetail() {
    this.opening?.article?.removeAttribute('aria-busy');
    this.opening = undefined;
    closeCardDetail(this.root);
  }

  private onViewChange = (e: Event) => {
    const mode = (e as CustomEvent).detail as 'grid' | 'list';
    sessionStorage.setItem('kmp-cards-view', mode);
    this.listEl.classList.toggle('list-view', mode === 'list');
    this.renderGrid(false);
  };

  private onKeyDown = (e: KeyboardEvent) => {
    if (e.isComposing || e.keyCode === 229 || e.defaultPrevented || otherDialog()) return;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && !this.hasDetailPanel()) {
      if (e.key.toLowerCase() === 'f' && !this.searchEl.disabled) {
        e.preventDefault();
        this.searchEl.focus();
        this.searchEl.select();
      } else if (e.key.toLowerCase() === 'a' && this.batchMode && !this.batchSelectAll.disabled && !this.reviewSelected &&
        (this.listEl.contains(document.activeElement) || this.batchBarEl.contains(document.activeElement))) {
        e.preventDefault();
        for (const row of this.displayed) this.selected.add(row.path);
        this.renderGrid(false);
      }
      return;
    }
    if (e.key === 'Escape') {
      if (this.hasDetailPanel() || this.opening) {
        this.closeDetail();
        return;
      }
      // 批量态先退出批量，再清筛选 —— 顺序反了的话，按一次 Esc 会同时
      // 退出批量**并**清掉筛选，用户会觉得自己刚才那一步被"撤销"了。
      if (this.batchMode) {
        if (this.reviewSelected && !this.batchReview.disabled) this.batchReview.click();
        else this.exitBatch();
        return;
      }
      if (this.calOpen) {
        this.calOpen = false;
        this.renderCalendar();
        this.calEl.querySelector<HTMLButtonElement>('[data-cal-toggle]')?.focus();
        return;
      }
      if (this.query) {
        this.clearEl.click();
        return;
      }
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
    return this.catalog.groups.all.length;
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
    this.cardsByRow = new WeakMap();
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
