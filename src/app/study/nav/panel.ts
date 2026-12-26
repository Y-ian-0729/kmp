// KMP 学习区 · 阅读页左侧的「目录 / 缩略图」面板（批 2-B）
//
// ── 用户看到什么 ──────────────────────────────────────────────────
// 阅读页工具栏最左多一个「目录」按钮。点它，左边滑出一个面板，顶部两个页签：
//   目录    —— 章节目录，点一行就跳过去
//   缩略图  —— 每页一张小图，点一张就跳过去
// 再点一次按钮、或点面板右上角 ×、或按 Esc，面板收起来。
//
// ── 为什么是"滑出面板"而不是"新开一页" ──────────────────────────────
// 目录是**边看边用**的东西：找章节、跳过去、继续读。新开一页会打断阅读节奏，
// 而且回来时还得重新找位置。滑出面板在阅读页内部，关掉就是原来那页，位置不丢。
//
// ── 三条不许越的线 ────────────────────────────────────────────────
// ① **没有就直说**。这份文档没有目录（纯文本、源码、扫描件）时显示一句
//    「这份文档没有目录」，**不放任何灰按钮、不放假条目**。
// ② **缩略图不许一次全画**。300 页的书一次请求 300 张位图，等于把后端和内存一起打死；
//    只画"面板里看得见的那几张"，滚到哪画到哪（`IntersectionObserver`）。
// ③ **拿不到缩略图就显示占位**，不许伪造一张图，也不许让格子塌掉（高度按 aspect 先占好）。

import type { NavItem, NavTarget } from "./outline";
import type { Bookmark } from "../../types";
import { log } from "../../log";
import { errText, t } from "../../locale";

/** 面板上一次挂多少个目录行。超过就分批挂 —— 2000 行一次性 append 会让开面板卡半秒。 */
const OUTLINE_BATCH = 200;

/** 缩略图格子宽度（CSS px）。高度由 aspect 算，缺省按 A4 竖版 1.414。 */
const THUMB_W = 96;

/** 缩略图只为前 600 页建格子，并在接近可视区后再载入图片。 */
export const MAX_THUMBS = 600;
let nextPanelId = 0;

/** 面板要显示的就绪状态。 */
export interface NavPanelData {
  outline: NavItem[];
  dropped: number;
}

/**
 * 书签页签要的外部能力（批 2-C）。
 *
 * 面板自己不碰 IPC、不碰渲染器 —— 与目录/缩略图同一条纪律：
 * 面板只管把数据画成行，取数据与跳转由 `Reader` 注入。
 */
export interface NavBookmarkOps {
  /** 取这份文档的全部书签（已按书里顺序排好）。 */
  load: () => Promise<Bookmark[]>;
  /** 点某条书签之后往哪跳。 */
  onJump: (b: Bookmark) => void;
  /** 改名。`label` 传空串 = 恢复自动命名。 */
  onRename: (b: Bookmark, label: string) => Promise<void>;
  /** 删除。 */
  onRemove: (b: Bookmark) => Promise<void>;
}

/** 面板外部要提供的能力，全部由 Reader 注入（面板自己不碰 IPC、不碰渲染器）。 */
export interface NavPanelOptions {
  /** 放在哪个容器里（阅读页的 `.reader`）。 */
  host: HTMLElement;
  /** 取目录。每次打开面板都重新取一次 —— 文档可能刚换过缩放、重排过 DOM。 */
  loadOutline: () => Promise<NavPanelData>;
  /** 这份文档一共多少页；`null` = 它没有"页"这个概念（Markdown / 网页 / 源码）。 */
  pageCount: () => number | null;
  /** 取一页的缩略图 data URL；拿不到返回 `null`（面板显示"暂无小图"）。 */
  loadThumb: (page: number) => Promise<string | null>;
  /** 点目录/缩略图之后往哪跳。 */
  onJump: (target: NavTarget) => void;
  requestClose?: () => void;
  /** 书签页签的三项能力（批 2-C）。 */
  bookmarks: NavBookmarkOps;
  /** 把一条书签渲染成给人看的名字（前端按位置生成，不落盘）。 */
  bookmarkLabel: (b: Bookmark) => string;
}

/**
 * 阅读页的导航面板。
 *
 * 生命周期：`new` → `open()` / `toggle()` → `close()` → `dispose()`。
 * 面板元素**常驻**在 DOM 里，开关只改 `hidden` 与一个 data 属性，
 * 这样反复开合不用重建 DOM，也不会因为重建丢失页签状态。
 */
export class NavPanel {
  private readonly o: NavPanelOptions;
  private readonly root: HTMLElement;
  private readonly scroller: HTMLElement;
  private readonly tabButtons: HTMLButtonElement[] = [];
  private readonly panes = new Map<string, HTMLElement>();
  private activeTab = "outline";
  private outlineLoaded = false;
  private readonly thumbCells: HTMLElement[] = [];
  private currentPage = 0;
  private thumbUrls = new Map<number, string>();
  private thumbObserver: IntersectionObserver | null = null;
  private disposed = false;
  /** 面板是否开着。`hidden` 属性是最终裁判，这个是给调用方查状态用的。 */
  private openState = false;

  constructor(opts: NavPanelOptions) {
    this.o = opts;

    const root = document.createElement("aside");
    root.className = "reader__nav";
    root.dataset.role = "nav-panel";
    root.id = 'reader-nav-' + (++nextPanelId);
    root.hidden = true;
    root.setAttribute("aria-label", t('navpanel.top.01'));

    // 头部：标题 + 关闭
    const head = document.createElement("div");
    head.className = "reader__nav-head";

    const title = document.createElement("span");
    title.className = "reader__nav-title";
    title.textContent = t('navpanel.top.02');
    head.appendChild(title);

    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "reader__nav-close";
    closeBtn.textContent = "×";
    closeBtn.title = t('navpanel.top.03');
    closeBtn.setAttribute("aria-label", t('navpanel.top.04'));
    closeBtn.addEventListener("click", opts.requestClose ?? (() => this.close()));
    head.appendChild(closeBtn);
    root.appendChild(head);

    // 页签
    const tabs = document.createElement("div");
    tabs.className = "reader__nav-tabs";
    tabs.setAttribute("role", "tablist");
    for (const [id, label] of [
      ["outline", t('navpanel.top.05')],
      ["thumbs", t('navpanel.top.06')],
      ["marks", t('navpanel.top.07')],
    ] as const) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "reader__nav-tab";
      b.dataset.tab = id;
      b.id = root.id + '-tab-' + id;
      b.setAttribute("aria-controls", root.id + '-pane-' + id);
      b.setAttribute("role", "tab");
      b.textContent = label;
      b.addEventListener("click", () => this.setTab(id));
      tabs.appendChild(b);
      this.tabButtons.push(b);
    }
    tabs.addEventListener("keydown", e => {
      const index = this.tabButtons.indexOf(e.target as HTMLButtonElement);
      if (index < 0 || e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
      const n = this.tabButtons.length;
      const next = e.key === "ArrowLeft" ? (index + n - 1) % n
        : e.key === "ArrowRight" ? (index + 1) % n
        : e.key === "Home" ? 0 : e.key === "End" ? n - 1 : -1;
      if (next < 0) return;
      e.preventDefault();
      e.stopPropagation();
      this.tabButtons[next].focus({ preventScroll: true });
      this.tabButtons[next].click();
    });
    root.appendChild(tabs);

    // 内容区（自己滚，不占正文的滚动条）
    const scroller = document.createElement("div");
    scroller.className = "reader__nav-body";
    root.appendChild(scroller);
    this.scroller = scroller;

    for (const id of ["outline", "thumbs", "marks"] as const) {
      const pane = document.createElement("div");
      pane.className = "reader__nav-pane";
      pane.dataset.pane = id;
      pane.id = root.id + '-pane-' + id;
      pane.setAttribute("role", "tabpanel");
      pane.setAttribute("aria-labelledby", root.id + '-tab-' + id);
      pane.hidden = id !== "outline";
      scroller.appendChild(pane);
      this.panes.set(id, pane);
    }

    // Esc 关闭：只在面板开着时抢键，关着时一个键都不碰。
    this.root = root;
    this.o.host.appendChild(root);
    this.setTab("outline");
  }

  get isOpen(): boolean {
    return this.openState;
  }

  /**
   * 面板根元素（批 6-⑥ 用）。
   *
   * 为什么要暴露它：`Reader` 要让"点外面收起来"把触发按钮（工具栏上的「目录」）
   * 也算作内部 —— 否则点按钮收起时，`pointerdown` 先判成外部点击关掉、
   * 紧接着 `click` 又把它开回来，表现是"点了没反应"。
   * 那套监听的触发按钮只有 `Reader` 知道，所以这里只交出根元素。
   */
  get element(): HTMLElement {
    return this.root;
  }

  /** 开面板。已经开着时只做一次"重新取目录"（文档可能变了）。 */
  async open(): Promise<void> {
    if (this.disposed) return;
    this.openState = true;
    this.root.hidden = false;
    this.root.dataset.open = "true";
    this.tabButtons.find(b => b.tabIndex === 0)?.focus({ preventScroll: true });
    if (this.activeTab === "thumbs") this.showThumbs();
    await this.refreshOutline();
    if (!this.openState || this.disposed) return;
    if (this.activeTab === "marks") await this.refreshBookmarks();
  }

  close(): void {
    if (this.disposed) return;
    this.openState = false;
    this.root.hidden = true;
    delete this.root.dataset.open;
  }

  toggle(): void {
    if (this.openState) this.close();
    else void this.open();
  }

  /**
   * 外部（`Reader.addBookmark`）加完/改完之后调用：如果书签页签正开着，就重画它。
   *
   * 为什么不无条件重画：面板多半是关着的，一次多余的 IO + DOM 重建没有意义。
   * 为什么不干脆"下次切到书签页再拉"：用户刚点完「加书签」，眼神就在面板上，
   * 这时候看不到新加的那条会以为没加成。
   */
  refreshMarksIfOpen(): void {
    if (this.disposed || !this.openState) return;
    if (this.activeTab !== "marks") return;
    void this.refreshBookmarks();
  }

  /** 切到书签页签（`Reader` 加完书签想直接把用户带过去时用）。 */
  showMarks(): void {
    if (this.disposed) return;
    this.setTab("marks");
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    // 状态也要一起收干净（2026-11-13 探针抓出）：只摘 DOM 不改 `openState`，
    // 调用方 `dispose()` 之后再问 `isOpen` 会得到 `true` —— 一个已经不存在的面板
    // 报"我还开着"，任何据此判断"要不要再关一次"的代码都会走错分支。
    this.openState = false;
    this.thumbObserver?.disconnect();
    this.thumbObserver = null;
    this.root.remove();
    this.thumbUrls.clear();
  }

  // ── 页签 ──────────────────────────────────────────────────────

  private setTab(id: string): void {
    this.activeTab = id;
    for (const b of this.tabButtons) {
      const on = b.dataset.tab === id;
      b.setAttribute("aria-selected", on ? "true" : "false");
      b.tabIndex = on ? 0 : -1;
      b.dataset.active = on ? "true" : "false";
    }
    for (const [pid, pane] of this.panes) pane.hidden = pid !== id;
    if (id === "thumbs") this.showThumbs();
    if (id === "marks") void this.refreshBookmarks();
  }

  // ── 目录页 ────────────────────────────────────────────────────

  private async refreshOutline(): Promise<void> {
    const pane = this.panes.get("outline");
    if (!pane) return;

    // 第一次打开才显示"正在读取"，之后重开不闪 —— 目录通常在手里了。
    if (!this.outlineLoaded) {
      pane.replaceChildren(makeNote(t('navpanel.refreshOutline.01')));
    }

    let data: NavPanelData;
    try {
      data = await this.o.loadOutline();
    } catch (e) {
      // 取不到就如实说，**不显示一个空目录冒充"这本书没有章节"**。
      pane.replaceChildren(makeNote(t('navpanel.refreshOutline.02', { e: errText(e) }), true));
      this.outlineLoaded = true;
      log("[ui:nav] 目录读取失败", e);
      return;
    }
    if (this.disposed) return;
    this.outlineLoaded = true;

    if (data.outline.length === 0) {
      pane.replaceChildren(makeNote(t('navpanel.refreshOutline.03')));
      return;
    }

    const frag = document.createDocumentFragment();
    const rows = data.outline.slice(0, OUTLINE_BATCH);
    for (const item of rows) frag.appendChild(this.makeOutlineRow(item));
    if (data.outline.length > rows.length) {
      const more = document.createElement("button");
      more.type = "button";
      more.className = "reader__nav-more";
      more.textContent = t('navpanel.refreshOutline.04', { p1: data.outline.length - rows.length });
      more.addEventListener("click", () => {
        // 续挂：把剩下的补上，然后把这条按钮去掉。
        const rest = data.outline.slice(rows.length);
        const f = document.createDocumentFragment();
        for (const it of rest) f.appendChild(this.makeOutlineRow(it));
        pane.replaceChild(f, more);
      });
      frag.appendChild(more);
    }
    if (data.dropped > 0) {
      frag.appendChild(makeNote(t('navpanel.refreshOutline.05', { p1: data.outline.length, dropped: data.dropped })));
    }
    pane.replaceChildren(frag);
  }

  private makeOutlineRow(item: NavItem): HTMLElement {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "reader__nav-item";
    // 缩进用 CSS 变量，不用 padding 字符串拼接 —— 后者会让每一行的样式各不一样。
    b.style.setProperty("--nav-depth", String(Math.max(0, Math.min(6, item.depth))));
    b.textContent = item.label;
    b.title = item.label;
    b.addEventListener("click", () => {
      this.o.onJump(item.target);
      // 目录里点完不关面板：用户常常要连着翻好几章（真实阅读习惯）。
    });
    return b;
  }

  // ── 书签页 ────────────────────────────────────────────────────

  /**
   * 重画书签页签。
   *
   * 三件事都要如实说：读失败、一条都没有、有 N 条。**不许**把读失败画成
   * "还没有书签" —— 那会让用户以为书签丢了，然后重新加一遍。
   */
  private async refreshBookmarks(): Promise<void> {
    const pane = this.panes.get("marks");
    if (!pane || this.disposed) return;

    let items: Bookmark[];
    try {
      items = await this.o.bookmarks.load();
    } catch (e) {
      pane.replaceChildren(makeNote(t('navpanel.refreshBookmarks.01', { e: errText(e) }), true));
      log("[ui:nav] 书签读取失败", e);
      return;
    }
    if (this.disposed) return;

    if (items.length === 0) {
      pane.replaceChildren(
        makeNote(t('navpanel.refreshBookmarks.02')),
      );
      return;
    }

    const frag = document.createDocumentFragment();
    for (const b of items) frag.appendChild(this.makeBookmarkRow(b));
    frag.appendChild(
      makeNote(t('navpanel.refreshBookmarks.03', { length: items.length })),
    );
    pane.replaceChildren(frag);
  }

  /**
   * 一条书签：名字（可点跳转）+ 改名 + 删除。
   *
   * 名字用 `this.o.bookmarkLabel(b)` 算 —— 用户没起名时按位置生成
   * （"第 12 页" / "读到 63% 附近"）。**这份"显示名"不落盘**：
   * 位置一变它就跟着变，而且不占存档。
   */
  private makeBookmarkRow(b: Bookmark): HTMLElement {
    const row = document.createElement("div");
    row.className = "reader__nav-mark";
    row.dataset.id = b.id;

    const jump = document.createElement("button");
    jump.type = "button";
    jump.className = "reader__nav-item reader__nav-mark-go";
    const shown = this.o.bookmarkLabel(b);
    jump.textContent = shown;
    jump.title = b.label ? t('navpanel.makeBookmarkRow.01', { label: b.label }) : t('navpanel.makeBookmarkRow.02', { shown: shown });
    jump.addEventListener("click", () => this.o.bookmarks.onJump(b));
    row.appendChild(jump);

    const rename = document.createElement("button");
    rename.type = "button";
    rename.className = "reader__nav-mark-act";
    rename.textContent = t('navpanel.makeBookmarkRow.03');
    rename.title = t('navpanel.makeBookmarkRow.04');
    rename.addEventListener("click", () => {
      const next = window.prompt(t('navpanel.next.01'), b.label || shown);
      if (next === null) return; // 用户点了取消
      void this.o.bookmarks
        .onRename(b, next.trim())
        .then(() => this.refreshBookmarks())
        .catch((e: unknown) => {
          // 失败要让人看见：**不静默**。用一个临时提示行，不打断阅读。
          row.append(makeNote(t('navpanel.makeBookmarkRow.05', { e: errText(e) }), true));
          log(`[ui:nav] 书签改名失败 ${b.id}`, e);
        });
    });
    row.appendChild(rename);

    const del = document.createElement("button");
    del.type = "button";
    del.className = "reader__nav-mark-act reader__nav-mark-act--danger";
    del.textContent = t('navpanel.makeBookmarkRow.06');
    del.title = t('navpanel.makeBookmarkRow.07');
    del.addEventListener("click", () => {
      // 删除是不可恢复的（书签没有回收站），所以要问一句。
      const ok = window.confirm(t('navpanel.ok.01', { shown: shown }));
      if (!ok) return;
      void this.o.bookmarks
        .onRemove(b)
        .then(() => this.refreshBookmarks())
        .catch((e: unknown) => {
          row.append(makeNote(t('navpanel.makeBookmarkRow.08', { e: errText(e) }), true));
          log(`[ui:nav] 书签删除失败 ${b.id}`, e);
        });
    });
    row.appendChild(del);

    return row;
  }

  // ── 缩略图页 ──────────────────────────────────────────────────

  setPage(page: number): void {
    if (page === this.currentPage) return;
    this.thumbCells[this.currentPage - 1]?.removeAttribute("aria-current");
    this.currentPage = page;
    this.thumbCells[page - 1]?.setAttribute("aria-current", "page");
  }

  private showThumbs(): void {
    if (!this.thumbCells.length) this.buildThumbs();
    const cell = this.thumbCells[this.currentPage - 1];
    if (!cell) return;
    // 只移动面板自己的滚动条，避免 scrollIntoView 带动正文。
    const view = this.scroller.getBoundingClientRect();
    const box = cell.getBoundingClientRect();
    if (box.top < view.top || box.bottom > view.bottom) {
      this.scroller.scrollTop += box.top - view.top - (view.height - box.height) / 2;
    }
  }

  private buildThumbs(): void {
    const pane = this.panes.get("thumbs");
    if (!pane) return;

    const total = this.o.pageCount();
    if (total === null) {
      pane.replaceChildren(makeNote(t('navpanel.buildThumbs.01')));
      return;
    }
    if (total <= 0) {
      pane.replaceChildren(makeNote(t('navpanel.buildThumbs.02')));
      return;
    }
    pane.replaceChildren();
    if (total > MAX_THUMBS) {
      pane.appendChild(makeNote(t('navpanel.buildThumbs.03', { total, MAX_THUMBS })));
    }
    const grid = document.createElement("div");
    grid.className = "reader__nav-grid";
    const limit = Math.min(total, MAX_THUMBS);
    for (let p = 1; p <= limit; p += 1) {
      const cell = document.createElement("button");
      cell.type = "button";
      cell.className = "reader__nav-thumb";
      cell.dataset.page = String(p);
      cell.style.width = `${THUMB_W}px`;
      // 先按 A4 竖版占好高度：不给高度的话格子会随着图片陆续到位一路往下跳。
      cell.style.height = `${Math.round(THUMB_W * 1.414)}px`;
      cell.title = t('navpanel.buildThumbs.04', { p: p });
      cell.setAttribute("aria-label", t('navpanel.buildThumbs.05', { p: p }));
      const ph = document.createElement("span");
      ph.className = "reader__nav-thumb-ph";
      ph.textContent = String(p);
      cell.appendChild(ph);
      cell.addEventListener("click", () => this.o.onJump({ kind: "page", page: p }));
      grid.appendChild(cell);
      if (p === this.currentPage) cell.setAttribute("aria-current", "page");
      this.thumbCells.push(cell);
    }
    pane.appendChild(grid);

    // 只画看得见的：观察器的根就是面板自己的滚动区。
    const io = new IntersectionObserver(
      (entries) => {
        for (const en of entries) {
          if (!en.isIntersecting) continue;
          const cell = en.target as HTMLElement;
          io.unobserve(cell);
          const p = Number.parseInt(cell.dataset.page ?? "0", 10);
          if (p > 0) void this.paintThumb(cell, p);
        }
      },
      { root: this.scroller, rootMargin: "240px 0px", threshold: 0 },
    );
    this.thumbObserver = io;
    for (const c of this.thumbCells) io.observe(c);
  }

  private async paintThumb(cell: HTMLElement, page: number): Promise<void> {
    if (this.disposed) return;
    const cached = this.thumbUrls.get(page);
    if (cached) {
      this.fillThumb(cell, cached);
      return;
    }
    try {
      const url = await this.o.loadThumb(page);
      if (this.disposed) return;
      if (!url) {
        // 这一页没做位图。**不伪造**，格子留着页码，滚过去能读。
        cell.dataset.empty = "true";
        return;
      }
      this.thumbUrls.set(page, url);
      this.fillThumb(cell, url);
    } catch (e) {
      // 单页失败不刷屏、不弹窗：缩略图是辅助，正文照读。
      cell.dataset.empty = "true";
      log(`[ui:nav] 第 ${page} 页缩略图取不到`, e);
    }
  }

  private fillThumb(cell: HTMLElement, url: string): void {
    const img = document.createElement("img");
    img.className = "reader__nav-thumb-img";
    img.alt = "";
    img.decoding = "async";
    // 先挂 load 再设 src：反过来的话，缓存命中时 load 可能已经走完，回调永远不响。
    img.addEventListener("load", () => {
      const nw = img.naturalWidth;
      const nh = img.naturalHeight;
      if (nw > 0 && nh > 0) {
        const h = Math.round((THUMB_W * nh) / nw);
        cell.style.height = `${Math.max(1, h)}px`;
      }
    });
    img.src = url;
    cell.replaceChildren(img);
    cell.dataset.done = "true";
  }
}

/** 一句话说明（空态、失败态、截断告知都用它）。和正文完全一样的字号与颜色。 */
function makeNote(text: string, isErr = false): HTMLElement {
  const p = document.createElement("p");
  p.className = "reader__nav-note";
  if (isErr) p.dataset.err = "true";
  p.textContent = text;
  return p;
}

/** 目录为空时给上层用的一句人话（Reader 在"没有目录"时也用它提示一次）。 */
export function emptyOutlineNote(): string {
  return t('navpanel.EMPTY_OUTLINE_NOTE.01');
}
