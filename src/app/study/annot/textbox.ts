// KMP 学习区 · 可编辑文本框（批 9 · 2026-11-15）
//
// 结构：`OverlayLayer` 负责"钉在纸上"（滚动/缩放跟随），本文件负责"框本身"
// （外观、编辑、拖动、删除）。两者分开是因为它们失败的样子完全不同：
// 前者坏了是"位置跑偏"，后者坏了是"字打不进去"。
//
// ── 为什么用 `textarea` 而不是 `contenteditable` ──────────────────────────
// master 拍板（2026-11-14）用 `textarea`。理由记在调研报告里：
// `contenteditable` 要自己处理富文本的粘贴清洗、选区、以及最麻烦的
// **中文输入法合成事件**（`compositionstart/update/end`），而我们要的只是
// "一格里能打多行字"。`textarea` 是浏览器原生控件，输入法由它自己接管，
// 我们一个字都不用写 —— 这是"少写代码 = 少出错"的典型场合。
//
// ── 为什么外观存 id 不存 CSS ──────────────────────────────────────────────
// 存 id（`plain`/`sticky`/…），渲染时再查表。反过来的话，用户以后调了配色，
// 老框会永远停在旧配色上，看起来像"有的框坏了"。
//
// ── 撤销点的边界（与 `annot-store.ts` 的 `markUndoPoint` 配套）───────────
// 笔迹天然有边界（一笔 = 一次 addStroke）。文本框没有：拖动会每帧改 x/y，
// 打字会每个字改 text。这里的约定是：
//   ① 进入编辑态 = 一个撤销点（之后这一轮打字全部算一步）；
//   ② 开始拖动 = 一个撤销点（一次拖动全部算一步）；
//   ③ 换外观 = 一个撤销点（逐个点过去不至于把栈撑爆）。

import { installOutsideClose } from '../disclosure';
import { iconSvg } from '../../icons';
import { ANCHOR_CHARS, findAnchorInDom, pickNearest } from '../nav/anchor';
import type { AnnotStore, TextBox } from './annot-store';
import type { OverlayBox, OverlayLayer } from './overlay';
import { t } from '../../locale';

/**
 * 锚点至少要有几个"非空白字符"才值得存。
 *
 * 与 `Reader.captureAnchor` 同一条判据：少于 4 个字的锚点在正文里几乎必然
 * 命中一大片（"这一页""如图"），拿它定位等于随机跳。宁可不存（退回比例），
 * 也不要存一个永远对不上的串 —— 后者会让用户觉得"每次都乱跳"。
 */
const ANCHOR_MIN_CHARS = 4;

/** 外观预设。`kind` 只用来分组显示，不参与渲染。 */
export interface TextBoxStyle {
  id: string;
  label: string;
  kind: 'plain' | 'solid';
}

/**
 * 8 种外观：透明 4 种（`plain`）+ 不透明 4 种（`solid`）。
 *
 * ⚠ 加新预设要同时改 `src\styles.css` 里的 `.kmp-tbox[data-style="<id>"]` 规则，
 *   否则新预设会渲染成"没样式"的裸框 —— 画面不报错，只是难看。
 */
/** **是函数不是常量**：模块级数组在 import 那一刻求值，那时语言还没加载完。 */
export function textboxStyles(): TextBoxStyle[] {
  return [
  { id: 'plain', label: t('textbox.TEXTBOX_STYLES.01'), kind: 'plain' },
  { id: 'solid', label: t('textbox.TEXTBOX_STYLES.02'), kind: 'plain' },
  { id: 'dashed', label: t('textbox.TEXTBOX_STYLES.03'), kind: 'plain' },
  { id: 'bar', label: t('textbox.TEXTBOX_STYLES.04'), kind: 'plain' },
  { id: 'card', label: t('textbox.TEXTBOX_STYLES.05'), kind: 'solid' },
  { id: 'sticky', label: t('textbox.TEXTBOX_STYLES.06'), kind: 'solid' },
  { id: 'shadow', label: t('textbox.TEXTBOX_STYLES.07'), kind: 'solid' },
  { id: 'dark', label: t('textbox.TEXTBOX_STYLES.08'), kind: 'solid' },
  ];
}

/** 默认外观（新放一个框时用）。 */
export const DEFAULT_TEXTBOX_STYLE = 'sticky';

/** 新框默认占页面的比例。 */
const NEW_BOX = { w: 0.32, h: 0.12 };

/** 判定"是点击还是拖动"的位移阈值（沿用 `ink-layer.ts` 的 6px）。 */
const DRAG_THRESHOLD_PX = 6;

interface MountedPage {
  pageEl: HTMLElement;
  /** 本页当前所有框元素，按 store 里的顺序。 */
  els: Map<string, HTMLElement>;
}

/**
 * 文本框层的对外接口。`Reader` 只跟这几个方法打交道。
 */
export class TextBoxLayer {
  private readonly pages = new Map<number, MountedPage>();
  private selected: { page: number; id: string } | null = null;
  private editing: { page: number; id: string; ta: HTMLTextAreaElement } | null = null;
  private outsideOff: (() => void) | null = null;
  private destroyed = false;
  /**
   * 锚点命中缓存（批 11 · 2026-11-15）。键 `${pageNo}|${boxId}`。
   *
   * ── 为什么必须有这张表 ────────────────────────────────────────────────
   * `OverlayLayer.place()` 在滚动时**每帧**都会问一次"这个框该在哪"，
   * 而算锚点内部是 `TreeWalker` 扫一遍全文。一篇长 md 几十万字，
   * 每秒扫 60 遍会把滚动直接拖成幻灯片（真机上表现为"框跟着抖、页面卡顿"）。
   * 缓存成立的条件写在 `resolveY()` 里：同一页元素 + 同一句锚点 + 页宽没变
   * —— 这三样只要有一件变了，文字的行位置就一定变了，必须重扫。
   */
  private readonly spots = new Map<
    string,
    {
      pageEl: HTMLElement;
      anchor: string;
      width: number;
      /** 命中的那一行顶边相对页元素顶边的像素；`null` = 这次没命中。 */
      topPx: number | null;
    }
  >();
  /**
   * 已经尝试过"老框换算锚点"的框（`${pageNo}|${boxId}`）。
   * 只在本会话内有效：换算不成（PDF / 空白处）也记下，避免每次重新挂载
   * 都把全文再扫一遍 —— 那是几百毫秒的卡顿，用户会以为程序死了。
   */
  private readonly migrated = new Set<string>();

  constructor(
    private readonly overlay: OverlayLayer,
    private readonly store: AnnotStore,
    /** 保存后回调（用来刷新撤销按钮）。 */
    private readonly onChanged: () => void,
    /** 一条给用户看的短提示（复用 `Reader.tip`）。 */
    private readonly tip: (text: string) => void,
  ) {}

  /**
   * 挂载一页的框。幂等：同一页重复调不会造重复元素。
   *
   * 调用点与手写层一致（`Reader.mountInkForPage`）—— 懒加载的 PDF 只有
   * "这一页真的画出来了"才会被叫到，所以几百页不会一次性造几千个框。
   */
  async mountPage(pageNo: number, pageEl: HTMLElement): Promise<void> {
    if (this.destroyed) return;
    const existing = this.pages.get(pageNo);
    if (existing) {
      // ── 同一个页码、但页元素已经换了一个（批 9 · 真机踩出来的）──────────
      // 非 PDF 文档整篇只用一页号（`HTML_DOC_PAGE=1`），而 `renderDoc` 在
      // 切文档 / 重开 / 重新渲染时会**重建** `.reader__doc`。旧元素成了
      // 游离节点，`getBoundingClientRect()` 全 0 ⇒ 框永远 `visibility:hidden`
      // （现象：重开文档后框明明在 JSON 里，屏幕上却没有）。
      // 这里把锚点换成新的页元素，并把已建好的框重新挂一次。
      if (existing.pageEl !== pageEl) {
        existing.pageEl = pageEl;
        for (const [id, el] of existing.els) {
          const box = this.store.textboxes(pageNo).find((t) => t.id === id);
          if (box) this.overlay.attach(el, pageEl, this.toOverlay(pageNo, pageEl, box));
        }
        // 换了页元素 ⇒ 旧缓存里的像素值（相对**旧**元素顶边）全部作废。
        for (const key of Array.from(this.spots.keys())) {
          if (key.startsWith(`${pageNo}|`)) this.spots.delete(key);
        }
        this.overlay.syncNow();
      }
      return;
    }
    const mounted: MountedPage = { pageEl, els: new Map() };
    this.pages.set(pageNo, mounted);
    let boxes: TextBox[] = [];
    try {
      const p = await this.store.load(pageNo);
      boxes = p.textboxes ?? [];
    } catch {
      // 读不到就当没有框。**不要**弹错：进页面看到一屏红字比没框更糟。
      boxes = [];
    }
    // 等待期间可能已经被卸载（用户切走了）。
    if (this.destroyed || this.pages.get(pageNo) !== mounted) return;
    for (const box of boxes) this.createEl(pageNo, pageEl, box);
    this.overlay.syncNow();
    // 老存档的框只有 `y` 比例、没有锚点 —— 在连续滚动文档上那个比例会漂。
    // 挂载完成后顺手换算一次（详见 `migrateLegacy`）。
    void this.migrateLegacy(pageNo, pageEl);
  }

  /** 卸载一页（`Reader` 目前不用调，留着给以后懒加载回收）。 */
  unmountPage(pageNo: number): void {
    const m = this.pages.get(pageNo);
    if (!m) return;
    for (const el of m.els.values()) {
      this.overlay.detach(el);
      el.remove();
    }
    m.els.clear();
    this.pages.delete(pageNo);
    // 锚点缓存也要跟着清：这一页的 DOM 已经拆了，缓存里记的像素位置对不上
    // 任何东西了。不清的话，重新挂载会拿到"上一世"的坐标（现象是框落在
    // 上一个同名段落的附近，看起来像"迁移错了"）。
    for (const key of Array.from(this.spots.keys())) {
      if (key.startsWith(`${pageNo}|`)) this.spots.delete(key);
    }
  }

  /** 清掉并重建全部已挂载页（撤销 / 重置 / 换文档之后调）。 */
  async refreshAll(): Promise<void> {
    if (this.destroyed) return;
    const pages = Array.from(this.pages.keys());
    const pageEls = new Map<number, HTMLElement>();
    for (const no of pages) {
      const m = this.pages.get(no);
      if (m) pageEls.set(no, m.pageEl);
    }
    this.closeEditor();
    this.selected = null;
    for (const no of pages) this.unmountPage(no);
    for (const [no, el] of pageEls) await this.mountPage(no, el);
  }

  /**
   * 在页面中央放一个新框并立刻进入编辑。
   *
   * `pageNo` / `pageEl` 由调用方给（`Reader` 知道当前视口中心在哪一页）。
   *
   * ⚠ 这里**不能**靠 `mountPage` 把新框挂上去：`mountPage` 是幂等的
   * （同一页只扫一次盘），而这一页在打开文档时早就挂过了 ⇒ 再调它会直接
   * `return`，新框永远不出现（实测症状：点了按钮、磁盘上 json 里也有框，
   * 屏幕上什么都没有）。所以"这一页已挂"时直接补一个元素。
   */
  async createAt(pageNo: number, pageEl: HTMLElement): Promise<void> {
    // ── 位置：以**屏幕中心**为准，而不是"页的下半部分" ────────────────────
    // 反例（实测踩过）：非 PDF 文档整篇就是"一页"（`HTML_DOC_PAGE`），
    // 若按 `y = 0.5 - h/2` 放，框会落在**整篇文档**的正中间 —— 那是一篇
    // 长文里几十屏之外的位置，用户点完按钮屏幕上什么都没有。
    // ⇒ 先量页元素当前在屏幕上的矩形，把"屏幕中心"换算成页内比例。
    const r = pageEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    let cx = 0.5;
    let cy = 0.5;
    // `NEW_BOX.h` 是**页宽的百分比**（见 overlay.ts `place()` 里的说明），
    // 而 `y` 是**页高的百分比**。两者单位不同，换算时漏一步就会把框
    // 甩到屏幕外几千像素（真机踩过：Markdown 整篇 17427px 高，
    // 差 0.06 × 17427 ≈ 1045px，框直接跑到上一屏去了）。
    let halfH = 0;
    if (r.width > 0 && r.height > 0) {
      cx = (vw / 2 - r.left) / r.width;
      cy = (vh / 2 - r.top) / r.height;
      halfH = (NEW_BOX.h * r.width) / 2 / r.height;
    }
    const x = Math.min(1 - NEW_BOX.w, Math.max(0, cx - NEW_BOX.w / 2));
    const y = Math.min(1 - halfH * 2, Math.max(halfH, cy - halfH));

    // ── 顺手记下"贴在正文哪句话上"（批 11 · 2026-11-15）─────────────────
    // 光存 `y` 比例在连续滚动文档上是不可用的：整篇只有一"页"，`y` 等于
    // "从文章顶往下百分之几"，文章高度一变框就漂到别的段落去（master 报的
    // "位置闪动"就是这么来的）。这里用准星那一行的原文当锚点，`dy` 记
    // "框顶边相对那一行顶边往下多少（页宽比例）"。
    // 取不到（点在空白/画框上）就存空串 —— 行为退回纯比例，与老存档一致。
    const spot = this.captureSpot(pageEl, vh / 2);

    const id = await this.store.addTextbox(pageNo, {
      x,
      y,
      w: NEW_BOX.w,
      h: NEW_BOX.h,
      style: DEFAULT_TEXTBOX_STYLE,
      text: '',
      anchor: spot?.anchor ?? '',
      dy: spot?.dy ?? 0,
    });
    const box = this.store.textboxes(pageNo).find((t) => t.id === id);
    if (!box) {
      this.tip(t('textbox.createAt.01'));
      return;
    }
    let mounted = this.pages.get(pageNo);
    if (!mounted) {
      mounted = { pageEl, els: new Map() };
      this.pages.set(pageNo, mounted);
    }
    const el = this.createEl(pageNo, pageEl, box);
    this.select(pageNo, id);
    this.beginEdit(pageNo, id);
    this.onChanged();
    void el;
  }

  /** 当前是否有框处于编辑态（`Reader` 判断要不要让 Ctrl+Z 走浏览器）。 */
  isEditing(): boolean {
    return this.editing !== null;
  }

  /** 把 `Reader` 的全局 Delete 键转给这里。返回 true 表示"我处理了"。 */
  handleDeleteKey(): boolean {
    if (this.editing) return false; // 在输入框里，删字不是删框
    const sel = this.selected;
    if (!sel) return false;
    void this.remove(sel.page, sel.id);
    return true;
  }

  /** 拆掉一切（`Reader.unmount` 必须调）。 */
  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.closeEditor();
    this.outsideOff?.();
    this.outsideOff = null;
    for (const no of Array.from(this.pages.keys())) this.unmountPage(no);
    this.selected = null;
    this.spots.clear();
  }

  // ── 内部 ────────────────────────────────────────────────────────────────

  private createEl(pageNo: number, pageEl: HTMLElement, box: TextBox): HTMLElement {
    const el = document.createElement('div');
    el.className = 'kmp-tbox';
    el.dataset.role = 'kmp-textbox';
    el.dataset.id = box.id;
    el.dataset.style = textboxStyles().some((s) => s.id === box.style)
      ? box.style
      : DEFAULT_TEXTBOX_STYLE;
    el.tabIndex = 0;
    el.setAttribute('role', 'group');
    el.setAttribute('aria-label', t('textbox.createEl.01', { p1: box.text.slice(0, 20) || t('textbox.createEl.02') }));

    const text = document.createElement('div');
    text.className = 'kmp-tbox__text';
    el.appendChild(text);

    const bar = document.createElement('div');
    bar.className = 'kmp-tbox__bar';
    el.appendChild(bar);

    this.bindPointer(el, pageNo, box.id);
    this.pages.get(pageNo)?.els.set(box.id, el);
    this.overlay.attach(el, pageEl, this.toOverlay(pageNo, pageEl, box));
    this.paintText(el, box);
    this.paintBar(el, pageNo, box);
    return el;
  }

  /**
   * 把存档里的框换算成浮层要的矩形（批 11 加的 `yPx` 就在这里接）。
   *
   * `y` 比例仍然传下去 —— 它是**兜底**：锚点还没命中（页面刚渲染、文字层还在
   * 建）或这份文档本来就没锚点（PDF）时，浮层会退回去用它，与老行为一致。
   */
  private toOverlay(pageNo: number, pageEl: HTMLElement, box: TextBox): OverlayBox {
    const base: OverlayBox = { x: box.x, y: box.y, w: box.w, h: box.h };
    if (!box.anchor) return base;
    base.yPx = () => this.resolveY(pageNo, pageEl, box);
    return base;
  }

  /**
   * 用原文锚点算出"框顶边相对页元素顶边多少像素"。算不出来返回 `null`。
   *
   * ── 为什么要缓存（批 11）────────────────────────────────────────────────
   * `OverlayLayer.place()` 在滚动时**每帧**都会问一次（60 次/秒）。而这里内部
   * 是 `TreeWalker` 扫全文找一段话 —— 一篇长 md 有几十万字，每帧扫一遍会
   * 直接把滚动拖成幻灯片。所以按"页元素 + 锚点 + 页宽"三个键缓存：只有这三样
   * 变了才需要重扫（页宽变 = 缩放/换窗口，这时位置本来就该重算）。
   */
  private resolveY(pageNo: number, pageEl: HTMLElement, box: TextBox): number | null {
    const r = pageEl.getBoundingClientRect();
    if (r.width <= 0) return null;
    const key = `${pageNo}|${box.id}`;
    const hit = this.spots.get(key);
    // 缓存只在"同一页元素 + 同一句锚点 + 页宽没变"时有效。
    // 页宽一变（缩放 / 窗口变宽导致折行变化）文字行高和行位置都会动，
    // 旧的像素值立刻过期 —— 必须重扫。
    if (
      hit &&
      hit.pageEl === pageEl &&
      hit.anchor === box.anchor &&
      Math.abs(hit.width - r.width) < 1
    ) {
      return hit.topPx === null ? null : hit.topPx + box.dy * r.width;
    }
    const found = this.locateAnchor(pageEl, box, r);
    this.spots.set(key, {
      pageEl,
      anchor: box.anchor,
      width: r.width,
      topPx: found,
    });
    if (found === null) return null;
    return found + box.dy * r.width;
  }

  /**
   * 真的去正文里捞一次锚点，返回那一行**顶边相对页元素顶边**的像素。
   *
   * 多个命中时不是随便挑第一个，而是挑"离上次记住的比例位置最近"的那个 ——
   * 页眉页脚、模板句、目录里的同名条目都会命中（`nav/anchor.ts` 文件头记着
   * 那次「60 段同款文字把人送回全文顶部」的实测）。
   */
  private locateAnchor(pageEl: HTMLElement, box: TextBox, r: DOMRect): number | null {
    let hits: HTMLElement[] = [];
    try {
      hits = findAnchorInDom(pageEl, box.anchor);
    } catch {
      return null;
    }
    if (hits.length === 0) return null;
    // 用 `y` 比例算出的那个期望位置当"最接近"的判据（它是旧口径，作为
    // "大致在哪儿"的先验完全够用；锚点只负责把精度从"整篇百分比"提到"某一行"）。
    const want = box.y * r.height;
    const landing = (el: HTMLElement): number => {
      const b = el.getBoundingClientRect();
      return b.top - r.top;
    };
    const best = pickNearest(hits, landing, want);
    if (!best) return null;
    const px = landing(best);
    return Number.isFinite(px) ? px : null;
  }

  /**
   * 从屏幕上某一点取一小段原文当锚点，并算出 `dy`（框顶边相对那一行顶边）。
   *
   * 实现口径与 `Reader.captureAnchor` 一致（`caretRangeFromPoint` 取准星所在
   * 字符往后 `ANCHOR_CHARS` 个字、压平空白）—— 这两处必须用同一套，
   * 否则"框按 A 算法存、位置记忆按 B 算法存"，以后调一处另一处就悄悄错位。
   */
  private captureSpot(
    pageEl: HTMLElement,
    clientY: number,
    /** 框顶边此刻在屏幕上的 y。默认 = 屏幕中心（放新框时框就在中心）。 */
    topScreenY: number = window.innerHeight / 2,
  ): { anchor: string; dy: number } | null {
    const doc = document as Document & {
      caretRangeFromPoint?(x: number, y: number): Range | null;
    };
    if (typeof doc.caretRangeFromPoint !== 'function') return null;
    const r = pageEl.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    // 取页宽中间偏左一点：正文永远在那一带，而最右侧常是空白/滚动条。
    const x = r.left + Math.min(r.width / 2, 240);
    let range: Range | null = null;
    try {
      range = doc.caretRangeFromPoint(x, clientY);
    } catch {
      return null;
    }
    if (!range) return null;
    const node = range.startContainer;
    if (node.nodeType !== Node.TEXT_NODE) return null;
    if (node.ownerDocument !== document) return null;
    const text = node.textContent ?? '';
    const start = range.startOffset;
    let slice = text.slice(start, start + ANCHOR_CHARS);
    // 准星常落在行尾（一行读到头），往后只剩一两个字 ⇒ 往前补一段。
    if (slice.replace(/\s+/g, '').length < ANCHOR_MIN_CHARS) {
      const back = Math.max(0, start - (ANCHOR_CHARS - slice.length));
      slice = text.slice(back, start + slice.length);
    }
    const anchor = slice.replace(/\s+/g, ' ').trim();
    if (anchor.replace(/\s+/g, '').length < ANCHOR_MIN_CHARS) return null;
    // `dy`：框顶边相对这一行顶边的距离。
    // 用行元素自己的矩形，而不是光标矩形 —— 光标矩形只有一行字高，
    // 而我们要的是"这一行所在的那一块"，两者在窄屏折行时差很多。
    const host = node.parentElement;
    let lineTop = clientY;
    if (host && pageEl.contains(host)) {
      lineTop = host.getBoundingClientRect().top;
    }
    const dy = (topScreenY - lineTop) / r.width;
    return { anchor, dy: Number.isFinite(dy) ? dy : 0 };
  }

  /**
   * 不看屏幕、只按"离页顶多少像素"取锚点（批 11 真机抓出的补丁）。
   *
   * ── 为什么 `captureSpot` 不够 ────────────────────────────────────────────
   * `caretRangeFromPoint` 是**视口命中测试**：目标点在屏幕外时它返回 `null`。
   * 迁移发生在"打开文档的瞬间"，那时绝大多数老框都在屏幕外
   * （实测长 md 上 4 个框只有 2 个在视口里 ⇒ 只有 2 个迁移成功，另 2 个
   * 永远是 `anchor=""`，一滚动就消失）。为了迁移去改滚动条更糟：
   * 用户会看到文档自己乱跳。
   *
   * ── 做法 ─────────────────────────────────────────────────────────────────
   * 直接在正文里走一遍文字节点，取**纵向覆盖目标像素**的那一个，
   * 再在它内部二分出离目标最近的那个字符，从那里取 `ANCHOR_CHARS` 个字。
   * 全程只读 DOM，不动滚动位置。
   */
  private spotOffscreen(pageEl: HTMLElement, topPx: number): { anchor: string; dy: number } | null {
    const r = pageEl.getBoundingClientRect();
    if (r.width <= 0 || !Number.isFinite(topPx)) return null;
    const wantY = r.top + topPx;
    const range = document.createRange();
    const walker = document.createTreeWalker(pageEl, NodeFilter.SHOW_TEXT);
    let bestNode: Text | null = null;
    let bestTop = 0;
    let bestGap = Infinity;
    let node = walker.nextNode() as Text | null;
    while (node) {
      const raw = node.textContent ?? '';
      if (raw.replace(/\s+/g, '').length >= ANCHOR_MIN_CHARS) {
        try {
          range.selectNodeContents(node);
        } catch {
          node = walker.nextNode() as Text | null;
          continue;
        }
        const rect = range.getBoundingClientRect();
        // 空节点（`display:none`、尚未排版）给的是全 0 矩形，直接跳过。
        if (rect.height > 0 || rect.width > 0) {
          const gap = wantY < rect.top ? rect.top - wantY : wantY > rect.bottom ? wantY - rect.bottom : 0;
          if (gap < bestGap) {
            bestGap = gap;
            bestNode = node;
            bestTop = rect.top;
          }
          if (gap === 0) break;
        }
      }
      node = walker.nextNode() as Text | null;
    }
    if (!bestNode) return null;
    const text = bestNode.textContent ?? '';
    // ① 在节点内部二分：找"字符矩形顶边离 wantY 最近"的下标。
    let lo = 0;
    let hi = Math.max(0, text.length - 1);
    let at = 0;
    let lineTop = bestTop;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      let charRect: DOMRect | null = null;
      try {
        range.setStart(bestNode, mid);
        range.setEnd(bestNode, Math.min(text.length, mid + 1));
        charRect = range.getBoundingClientRect();
      } catch {
        charRect = null;
      }
      if (!charRect || (charRect.height === 0 && charRect.width === 0)) {
        hi = mid - 1;
        continue;
      }
      if (charRect.top <= wantY) {
        at = mid;
        lineTop = charRect.top;
        lo = mid + 1;
      } else {
        hi = mid - 1;
      }
    }
    // ② 从那个下标往后取一段原文（与 `captureSpot` 完全同一口径）。
    let start = at;
    let slice = text.slice(start, start + ANCHOR_CHARS);
    if (slice.replace(/\s+/g, '').length < ANCHOR_MIN_CHARS) {
      start = Math.max(0, at - (ANCHOR_CHARS - slice.length));
      slice = text.slice(start, at + slice.length);
    }
    const anchor = slice.replace(/\s+/g, ' ').trim();
    if (anchor.replace(/\s+/g, '').length < ANCHOR_MIN_CHARS) return null;
    const dy = (topPx - (lineTop - r.top)) / r.width;
    return { anchor, dy: Number.isFinite(dy) ? dy : 0 };
  }

  /**
   * 把**老存档**里只有 `y` 比例、没有锚点的框就地换算成锚点语义（批 11）。
   *
   * ── 为什么不是"一次性迁移脚本"而是"挂载时顺手补" ─────────────────────────
   * 迁移要读正文、要能 `caretRangeFromPoint`，只有"这一页真的渲染出来了"
   * 才做得到。写成一个独立迁移器就得先保证所有文档都被打开过一遍 ——
   * 做不到，而且会在某个后台环节悄悄改掉用户从没打开过的文件。
   * 所以口径是：**谁被打开，谁就在挂载时把自己那几个老框换算掉**；
   * 换算完立刻落盘，下次打开走的就是新语义。
   *
   * ── 失败怎么办 ───────────────────────────────────────────────────────────
   * 取不到锚点（PDF、空白处、纯图片文件）就原样留着 `anchor=""`，
   * 行为退回纯比例 —— 与迁移前完全一致，**不会因为迁移反而变差**。
   * 用 `migrated` 记住"这次会话已经试过"，避免每次挂载重扫全文。
   */
  private async migrateLegacy(pageNo: number, pageEl: HTMLElement): Promise<void> {
    const boxes = this.store.textboxes(pageNo);
    const todo = boxes.filter((b) => !b.anchor && !this.migrated.has(`${pageNo}|${b.id}`));
    if (todo.length === 0) return;
    const r = pageEl.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return;
    // 扫描期间把框自己让开：`caretRangeFromPoint` 是**命中测试**，
    // 点在框上会取到框里的字（那是用户填的内容，不是原文），
    // 用它当锚点等于把框钉在自己身上，越走越偏。
    const rescued: HTMLElement[] = [];
    for (const el of this.pages.get(pageNo)?.els.values() ?? []) {
      if (el.style.pointerEvents !== 'none') {
        el.style.pointerEvents = 'none';
        rescued.push(el);
      }
    }
    try {
      for (const box of todo) {
        this.migrated.add(`${pageNo}|${box.id}`);
        const topPx = box.y * r.height;
        const topY = r.top + topPx;
        // 在视口里就先用命中测试（它知道"这一行到底在屏幕哪儿"），
        // 屏幕外（打开文档那一刻的常态）改用只看 DOM 的 `spotOffscreen`。
        const onScreen = topY > 0 && topY < window.innerHeight;
        // 准星取"框顶边稍下方一点"：正好压在框顶边时常常落在行间空白上。
        const spot = onScreen
          ? (this.captureSpot(pageEl, topY + 6, topY) ?? this.spotOffscreen(pageEl, topPx))
          : this.spotOffscreen(pageEl, topPx);
        if (!spot) continue;
        await this.store.updateTextbox(
          pageNo,
          box.id,
          { anchor: spot.anchor, dy: spot.dy },
          // 迁移不是用户的编辑动作 ⇒ 不压撤销栈（否则用户按一次撤销就会
          // 把刚打开文档时做的迁移撤掉，看起来像"位置又漂回去了"）。
          { snapshot: false, flush: false },
        );
      }
      await this.store.flushNow(pageNo);
      // 换算出来的锚点要立刻生效：把这几页的框按新矩形重挂一次。
      for (const [id, el] of this.pages.get(pageNo)?.els ?? []) {
        const box = this.store.textboxes(pageNo).find((t) => t.id === id);
        if (box) this.overlay.attach(el, pageEl, this.toOverlay(pageNo, pageEl, box));
      }
      this.overlay.syncNow();
    } catch {
      // 迁移失败不影响显示：框仍按老比例摆着。
    } finally {
      for (const el of rescued) el.style.pointerEvents = '';
    }
  }

  private paintText(el: HTMLElement, box: TextBox): void {
    const text = el.querySelector<HTMLElement>('.kmp-tbox__text');
    if (!text) return;
    const empty = box.text.trim().length === 0;
    text.textContent = empty ? t('textbox.paintText.01') : box.text;
    el.classList.toggle('is-empty', empty);
    el.setAttribute('aria-label', t('textbox.paintText.02', { p1: box.text.slice(0, 20) || t('textbox.paintText.03') }));
  }

  /** 选中态里的那条外观/删除小条。 */
  private paintBar(el: HTMLElement, pageNo: number, box: TextBox): void {
    const bar = el.querySelector<HTMLElement>('.kmp-tbox__bar');
    if (!bar) return;
    bar.textContent = '';
    for (const preset of textboxStyles()) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'kmp-tbox__style';
      b.dataset.styleId = preset.id;
      b.dataset.tip = preset.label;
      b.setAttribute('aria-label', preset.label);
      b.setAttribute('aria-pressed', preset.id === el.dataset.style ? 'true' : 'false');
      // ── 外观按钮画**小样**，不画同一个图标（批 9 · 真机看了截图才发现的）
      // 八个按钮都放同一个方框图标时，用户根本分不出哪个是"便签"哪个是
      // "虚线框"——等于把选择权交给运气。这里每颗按钮里放一个 12×12 的
      // 迷你块，底色/描边/左侧竖条全部由 `.kmp-tbox__style[data-style-id]`
      // 在 CSS 里按预设画，跟真正贴上去的效果是同一套配色。
      const demo = document.createElement('i');
      b.appendChild(demo);
      b.addEventListener('click', (e) => {
        e.stopPropagation();
        void this.applyStyle(pageNo, box.id, preset.id);
      });
      bar.appendChild(b);
    }
    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'kmp-tbox__del';
    del.dataset.tip = t('textbox.paintBar.01');
    del.setAttribute('aria-label', t('textbox.paintBar.02'));
    del.innerHTML = iconSvg('trash');
    del.addEventListener('click', (e) => {
      e.stopPropagation();
      void this.remove(pageNo, box.id);
    });
    bar.appendChild(del);
  }

  private async applyStyle(pageNo: number, id: string, styleId: string): Promise<void> {
    await this.store.updateTextbox(pageNo, id, { style: styleId }, { snapshot: true });
    const el = this.pages.get(pageNo)?.els.get(id);
    if (el) {
      el.dataset.style = styleId;
      const box = this.store.textboxes(pageNo).find((t) => t.id === id);
      if (box) this.paintBar(el, pageNo, box);
    }
    this.onChanged();
  }

  private select(pageNo: number, id: string): void {
    if (this.selected && (this.selected.page !== pageNo || this.selected.id !== id)) {
      this.paintSelected(false);
    }
    this.selected = { page: pageNo, id };
    this.paintSelected(true);
  }

  private paintSelected(on: boolean): void {
    const sel = this.selected;
    if (!sel) return;
    const el = this.pages.get(sel.page)?.els.get(sel.id);
    if (!el) return;
    el.classList.toggle('is-selected', on);
  }

  /**
   * 点空白处 = 取消选中。
   *
   * 由 `Reader` 的 document 级 click 调（框自己吃不到"点在框外"的事件）。
   */
  clearSelectionUnlessInside(target: Element | null): void {
    if (!target) return;
    if (target.closest('.kmp-tbox')) return;
    if (target.closest('.reader__toolrail, .reader__notice')) return;
    this.clearSelection();
  }

  private clearSelection(): void {
    if (!this.selected) return;
    this.paintSelected(false);
    this.selected = null;
  }

  /**
   * 指针纪律：**逐字抄 `ink-layer.ts:552-578`**。
   * 这三条每一条都是踩过的坑，不要"简化"：
   *   ① `isPrimary` —— 多指时只认第一根手指；
   *   ② `setPointerCapture` 包 try/catch —— 合成事件可能没有可捕获的 pointerId；
   *   ③ 6px 阈值 —— 不加的话"点一下想选中"会变成"手一抖把它挪走 2px"。
   */
  private bindPointer(el: HTMLElement, pageNo: number, id: string): void {
    let drag: {
      pointerId: number;
      startX: number;
      startY: number;
      pageRect: DOMRect;
      box: TextBox;
      moved: boolean;
      snapshotted: boolean;
    } | null = null;

    el.addEventListener('pointerdown', (e) => {
      if (!e.isPrimary) return;
      if (this.editing && this.editing.id === id) return; // 在打字，别拖
      const box = this.store.textboxes(pageNo).find((t) => t.id === id);
      if (!box) return;
      const pageEl = this.pages.get(pageNo)?.pageEl;
      if (!pageEl) return;
      drag = {
        pointerId: e.pointerId,
        startX: e.clientX,
        startY: e.clientY,
        pageRect: pageEl.getBoundingClientRect(),
        box: { ...box },
        moved: false,
        snapshotted: false,
      };
      // ── 顺序有讲究（批 9 · 真机踩出来的）────────────────────────────────
      // 先"选中"再"捕获指针"。原先是反的：`setPointerCapture` 抛错
      // （合成事件没有可捕获的 pointerId 时就会抛）会把后面的 select()
      // 一起吞掉，表现为"点了框没反应、小条不出现"，而真机上偶尔能对上。
      // 所以：① select 放前面 ② 捕获自己包 try/catch。
      this.select(pageNo, id);
      try {
        el.setPointerCapture?.(e.pointerId);
      } catch {
        /* 合成事件可能没有可捕获的 pointerId，拖拽照样能用 */
      }
    });

    el.addEventListener('pointermove', (e) => {
      if (!drag || e.pointerId !== drag.pointerId) return;
      const dx = e.clientX - drag.startX;
      const dy = e.clientY - drag.startY;
      if (!drag.moved && Math.abs(dx) < DRAG_THRESHOLD_PX && Math.abs(dy) < DRAG_THRESHOLD_PX) {
        return;
      }
      if (!drag.moved) {
        drag.moved = true;
        el.classList.add('is-dragging');
      }
      if (!drag.snapshotted) {
        // 一次拖动只算一个撤销点（松手之前不再压栈）。
        this.store.markUndoPoint(pageNo);
        drag.snapshotted = true;
      }
      const r = drag.pageRect;
      const nx = Math.min(1 - drag.box.w, Math.max(0, drag.box.x + dx / Math.max(1, r.width)));
      const ny = Math.min(1 - drag.box.h, Math.max(0, drag.box.y + dy / Math.max(1, r.height)));
      // ── 有锚点的框：拖动必须**同时挪 `dy`**（批 11 · 2026-11-15）─────────
      // `dy` 是"框顶边相对锚点那一行顶边"的距离（页宽比例）。只改 `x/y`
      // 不改 `dy` 的话，浮层会认为"锚点仍钉在原来那一行"⇒ 松手瞬间框又
      // 弹回原位（存档里锚点也还是旧的），用户会觉得"拖不动"。
      // 所以这里把鼠标纵向位移换算成 `dy` 的增量，一起写进去。
      const nextDy = drag.box.anchor
        ? drag.box.dy + dy / Math.max(1, r.width)
        : drag.box.dy;
      const next: TextBox = { ...drag.box, x: nx, y: ny, dy: nextDy };
      // 用 `attach` 而不是 `update`：`update` 只换矩形，而 `yPx` 回调里
      // 闭包着**旧的** `box`（旧 `dy`），拖完一滚动就跳回原位。重挂一次
      // 才能保证浮层拿到的是刚算出来的那个 `dy`。
      const mounted = this.pages.get(pageNo);
      if (mounted) {
        this.overlay.attach(el, mounted.pageEl, this.toOverlay(pageNo, mounted.pageEl, next));
      }
      void this.store.updateTextbox(
        pageNo,
        id,
        drag.box.anchor ? { x: nx, y: ny, dy: nextDy } : { x: nx, y: ny },
        { snapshot: false, flush: false },
      );
    });

    const endDrag = (e: PointerEvent) => {
      if (!drag || e.pointerId !== drag.pointerId) return;
      const moved = drag.moved;
      drag = null;
      el.classList.remove('is-dragging');
      try {
        el.releasePointerCapture?.(e.pointerId);
      } catch {
        /* 已经自己释放了 */
      }
      if (moved) {
        void this.store.flushNow(pageNo).then(() => this.onChanged());
      }
    };
    el.addEventListener('pointerup', endDrag);
    el.addEventListener('pointercancel', endDrag);

    el.addEventListener('dblclick', (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.beginEdit(pageNo, id);
    });
  }

  /** 弹成 `textarea` 进入编辑。 */
  private beginEdit(pageNo: number, id: string): void {
    if (this.editing && this.editing.id === id) return;
    this.closeEditor();
    const el = this.pages.get(pageNo)?.els.get(id);
    const box = this.store.textboxes(pageNo).find((t) => t.id === id);
    if (!el || !box) return;

    this.store.markUndoPoint(pageNo);

    const ta = document.createElement('textarea');
    ta.className = 'kmp-tbox__input';
    ta.value = box.text;
    ta.spellcheck = false;
    ta.dataset.role = 'kmp-textbox-input';
    el.classList.add('is-editing');
    el.appendChild(ta);
    this.editing = { page: pageNo, id, ta };

    // 第一次输入就把预览藏掉（不然字会重影）。
    const onInput = () => {
      el.classList.add('has-text');
      void this.store.updateTextbox(
        pageNo,
        id,
        { text: ta.value },
        { snapshot: false, flush: false },
      );
    };
    ta.addEventListener('input', onInput);

    // Esc 退出编辑（**不**冒泡给阅读页的 Esc 全屏退出）。
    ta.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        this.closeEditor();
        return;
      }
      // Ctrl+Enter 也当"写完了"。
      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
        e.preventDefault();
        this.closeEditor();
      }
    });

    // 点外面 = 写完了。
    this.outsideOff = installOutsideClose({
      panel: el,
      trigger: null,
      onClose: () => this.closeEditor(),
    });

    ta.focus();
    ta.setSelectionRange(ta.value.length, ta.value.length);
    void ta;
  }

  /** 退出编辑并落盘。 */
  private closeEditor(): void {
    const eds = this.editing;
    if (!eds) return;
    this.editing = null;
    this.outsideOff?.();
    this.outsideOff = null;
    const el = this.pages.get(eds.page)?.els.get(eds.id);
    const value = eds.ta.value;
    eds.ta.remove();
    if (el) {
      el.classList.remove('is-editing');
      const box = this.store.textboxes(eds.page).find((t) => t.id === eds.id);
      if (box) this.paintText(el, { ...box, text: value });
    }
    void this.store.flushNow(eds.page).then(() => this.onChanged());
  }

  private async remove(pageNo: number, id: string): Promise<void> {
    if (this.editing && this.editing.id === id) this.closeEditor();
    const ok = await this.store.removeTextbox(pageNo, id);
    if (!ok) {
      this.tip(t('textbox.remove.01'));
      return;
    }
    const m = this.pages.get(pageNo);
    const el = m?.els.get(id);
    if (el) {
      this.overlay.detach(el);
      el.remove();
      m?.els.delete(id);
    }
    if (this.selected?.id === id) this.selected = null;
    this.onChanged();
    this.tip(t('textbox.remove.02'));
  }
}
