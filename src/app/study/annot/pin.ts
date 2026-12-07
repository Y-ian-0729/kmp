// KMP 学习区 · 标注钉点（批 10 · 2026-11-15）
//
// 一颗钉在纸上的小图标，点开写一段说明；长按可以拖着挪位置。
//
// ── 和文本框 / 图片的分工 ─────────────────────────────────────────────────
// 三种浮层共用 `OverlayLayer`（负责"钉在纸上"：滚动、缩放、全屏跟随），
// 但各自只管自己的那件事：
//   · `textbox.ts` —— 一块可以打字、拖动、换外观的区域；
//   · `imagebox.ts` —— 一张可以拖、缩、转的图；
//   · 本文件 —— **一个点**。它没有宽高，只有位置和一段说明。
// 合并成一个类会让"失败的样子"混在一起：框坏了是"字打不进去"，
// 图坏了是"位置跑偏"，钉点坏了是"点了没反应" —— 排查时完全不是一回事。
//
// ── 为什么钉点在屏幕上恒定 22px（不随纸张倍率放大）──────────────────────
// 它是"指向"而不是"内容"。页缩到 50% 时若跟着缩成 11px，鼠标就点不中了；
// 标记点不中等于这个功能失效。所以 `overlay` 里给它 `fixedPx`，宽高写死，
// 只有**位置**跟着纸走。
//
// ── 为什么单击是"打开卡片"、长按才是"拖动" ───────────────────────────────
// master 的原始需求就是这两条（m01795：「点击图标可编辑tooltip内容，
// 长按可以移动图标位置」）。顺序不能反：若单击就能拖，用户想改文字时
// 会先把它挪走 2px；若长按才开卡片，用户点一下没反应会以为坏了。
//
// ── 长按的三件套（抄 `card-menu.ts:540-572`，一条都不能漏）──────────────
//   · 长按成功后**吃掉紧接着的那次 click**（否则"拖动"和"弹卡片"同时发生）；
//   · 抑制 `contextmenu` 800ms（部分 WebView 长按也会派发右键菜单，
//     不去重会同时冒两个东西）；
//   · `pointerup` / `pointercancel` / `pointerleave` **三个都要清定时器**
//     （只清一个的症状是：手指抬起后卡片才冒出来 —— "幽灵卡片"）。
// ⚠ 与 `card-menu.ts` 的唯一区别：那里只认 `pointerType === 'touch'`
//   （鼠标有右键，桌面长按不该弹菜单）；这里**鼠标和触摸都要支持** ——
//   桌面用户没有"长按"这个习惯但也没有别的入口，不给他就没法挪钉点。

import { installOutsideClose } from '../disclosure';
import { iconSvg } from '../../icons';
import type { AnnotStore, Pin } from './annot-store';
import type { OverlayLayer } from './overlay';
import { t } from '../../locale';

/** 钉点的三种图标样式。`svg` 是画在圆底上的图形。 */
export interface PinStyle {
  id: string;
  label: string;
  svg: string;
}

/**
 * 三种样式。未知 id 一律按第一种画（见 `normalizeKind`）——
 * 以后加第四种时老存档不会整个消失。
 */
/**
 * **是函数不是常量** —— 模块级数组在 `import` 那一刻求值，那时 `loadLocale()`
 * 还没跑完，`t()` 只能拿到中文，界面切了语言而这三个提示名还是中文。
 */
export function pinStyles(): PinStyle[] {
  return [
  { id: 'dot', label: t('pin.PIN_STYLES.01'), svg: '<circle cx="12" cy="12" r="5"/>' },
  { id: 'flag', label: t('pin.PIN_STYLES.02'), svg: '<path d="M8 20V4.5M8 5h9l-2.2 3.2L17 11H8"/>' },
  {
    id: 'star',
    label: t('pin.PIN_STYLES.03'),
    svg: '<path d="M12 4.5l2.3 4.7 5.2.8-3.8 3.6.9 5.2-4.6-2.4-4.6 2.4.9-5.2L4.5 10l5.2-.8z"/>',
  },
  ];
}

export const DEFAULT_PIN_KIND = 'dot';

/** 钉点在屏幕上的固定边长（px）。见文件头「为什么恒定 22px」。 */
export const PIN_SIZE_PX = 22;

/** 长按多久算"要拖动"（毫秒）。与 `card-menu.ts` 同一个数。 */
const LONG_PRESS_MS = 500;

/** 长按期间手指/鼠标移动超过这个距离就取消（那是在滚动页面，不是长按）。 */
const LONG_PRESS_MOVE_PX = 12;

/** 拖动开始后，判定"真的在拖"的位移阈值（沿用 6px 惯例）。 */
const DRAG_THRESHOLD_PX = 6;

/** 卡片与钉点之间的距离（px）。 */
const CARD_GAP = 10;

interface MountedPage {
  pageEl: HTMLElement;
  els: Map<string, HTMLElement>;
}

interface OpenCard {
  page: number;
  id: string;
  el: HTMLElement;
  ta: HTMLTextAreaElement;
  off: () => void;
  onScroll: () => void;
}

function normalizeKind(kind: string): string {
  return pinStyles().some((s) => s.id === kind) ? kind : DEFAULT_PIN_KIND;
}

/**
 * 标注钉点层。`Reader` 只跟这几个方法打交道。
 */
export class PinLayer {
  private readonly pages = new Map<number, MountedPage>();
  private selected: { page: number; id: string } | null = null;
  private card: OpenCard | null = null;
  private destroyed = false;
  /** 长按成功后的静音窗口（吃掉随后那次 click / contextmenu）。 */
  private suppressClickUntil = 0;
  private suppressCtxUntil = 0;

  constructor(
    private readonly overlay: OverlayLayer,
    private readonly store: AnnotStore,
    /** 保存后回调（刷新撤销按钮）。 */
    private readonly onChanged: () => void,
    /** 一条给用户看的短提示（复用 `Reader.tip`）。 */
    private readonly tip: (text: string) => void,
  ) {}

  /** 挂载一页的钉点。幂等；页元素换了会重挂锚点（同 `textbox.ts` 的理由）。 */
  async mountPage(pageNo: number, pageEl: HTMLElement): Promise<void> {
    if (this.destroyed) return;
    const existing = this.pages.get(pageNo);
    if (existing) {
      if (existing.pageEl !== pageEl) {
        // `renderDoc` 会重建 `.reader__doc`，旧页元素成游离节点
        // （`getBoundingClientRect()` 全 0）⇒ 钉点永远 hidden。
        existing.pageEl = pageEl;
        for (const [id, el] of existing.els) {
          const pin = this.store.pins(pageNo).find((p) => p.id === id);
          if (pin) this.overlay.attach(el, pageEl, this.toOverlay(pin));
        }
        this.overlay.syncNow();
      }
      return;
    }
    const mounted: MountedPage = { pageEl, els: new Map() };
    this.pages.set(pageNo, mounted);
    let pins: Pin[] = [];
    try {
      const p = await this.store.load(pageNo);
      pins = p.pins ?? [];
    } catch {
      // 读不到就当没有钉点。绝不弹错：进页面看到一屏红字比没钉点更糟。
      pins = [];
    }
    if (this.destroyed || this.pages.get(pageNo) !== mounted) return;
    for (const pin of pins) this.createEl(pageNo, pageEl, pin);
    this.overlay.syncNow();
  }

  /** 卸载一页（留作以后懒加载回收用）。 */
  unmountPage(pageNo: number): void {
    const m = this.pages.get(pageNo);
    if (!m) return;
    if (this.card && this.card.page === pageNo) this.closeCard();
    for (const el of m.els.values()) {
      this.overlay.detach(el);
      el.remove();
    }
    m.els.clear();
    this.pages.delete(pageNo);
  }

  /** 清掉并重建全部已挂载页（撤销 / 重置之后调）。 */
  async refreshAll(): Promise<void> {
    if (this.destroyed) return;
    const pageEls = new Map<number, HTMLElement>();
    for (const [no, m] of this.pages) pageEls.set(no, m.pageEl);
    this.closeCard();
    this.selected = null;
    for (const no of Array.from(this.pages.keys())) this.unmountPage(no);
    for (const [no, el] of pageEls) await this.mountPage(no, el);
  }

  /**
   * 在屏幕中央放一颗新钉点，并立刻弹卡片让用户写。
   *
   * 位置换算与 `textbox.ts:createAt` 同一条纪律：以**屏幕中心**为准，
   * 不以"页的下半部分"为准 —— 非 PDF 整篇只有一页时，按页比例放会让
   * 钉点落在几十屏之外。
   */
  async createAt(pageNo: number, pageEl: HTMLElement): Promise<void> {
    const r = pageEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    let cx = 0.5;
    let cy = 0.5;
    if (r.width > 0 && r.height > 0) {
      cx = (vw / 2 - r.left) / r.width;
      cy = (vh / 2 - r.top) / r.height;
    }
    const x = Math.min(1, Math.max(0, cx));
    const y = Math.min(1, Math.max(0, cy));

    const id = await this.store.addPin(pageNo, {
      x,
      y,
      kind: DEFAULT_PIN_KIND,
      text: '',
    });
    const pin = this.store.pins(pageNo).find((p) => p.id === id);
    if (!pin) {
      this.tip(t('pin.createAt.01'));
      return;
    }
    let mounted = this.pages.get(pageNo);
    if (!mounted) {
      mounted = { pageEl, els: new Map() };
      this.pages.set(pageNo, mounted);
    }
    const el = this.createEl(pageNo, pageEl, pin);
    this.select(pageNo, id);
    this.openCard(pageNo, id, el);
    this.onChanged();
  }

  /** 是否有卡片开着（`Reader` 判断要不要让 Esc 先关卡片）。 */
  isCardOpen(): boolean {
    return this.card !== null;
  }

  /**
   * 把 `Reader` 的全局 Delete 键转给这里。返回 true 表示"我处理了"。
   *
   * ⚠ 不要在"卡片开着"时一律返回 false：卡片一开就 `focus()` 到 textarea，
   *   而 `Reader.inkKeyHandler` 开头已有 `isTypingTarget(e.target)` 挡着
   *   —— 正在卡片里打字时按 Delete，根本走不到这里。
   *   再拦一层的结果是：选中一颗钉点后按 Delete 永远没反应（真机实测过）。
   *   正确判据只有"有没有选中"。
   */
  handleDeleteKey(): boolean {
    const sel = this.selected;
    if (!sel) return false;
    void this.remove(sel.page, sel.id);
    return true;
  }

  /** 点空白处 = 收起卡片 + 取消选中。 */
  clearSelectionUnlessInside(target: Element | null): void {
    if (!target) return;
    if (target.closest('.kmp-pin, .kmp-pin__card')) return;
    if (target.closest('.reader__toolrail, .reader__notice')) return;
    this.closeCard();
    this.clearSelection();
  }

  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.closeCard();
    for (const no of Array.from(this.pages.keys())) this.unmountPage(no);
    this.selected = null;
  }

  // ── 内部 ────────────────────────────────────────────────────────────────

  private toOverlay(pin: Pin): {
    x: number;
    y: number;
    w: number;
    h: number;
    anchor: 'center';
    fixedPx: number;
  } {
    // `w/h` 在 `fixedPx` 存在时会被忽略，这里填 0 只是满足类型。
    return { x: pin.x, y: pin.y, w: 0, h: 0, anchor: 'center', fixedPx: PIN_SIZE_PX };
  }

  private createEl(pageNo: number, pageEl: HTMLElement, pin: Pin): HTMLElement {
    const el = document.createElement('button');
    el.type = 'button';
    el.className = 'kmp-pin';
    el.dataset.role = 'kmp-pin';
    el.dataset.id = pin.id;
    el.dataset.kind = normalizeKind(pin.kind);
    el.setAttribute('aria-label', t('pin.createEl.01', { p1: pin.text.slice(0, 20) || t('pin.createEl.02') }));
    el.innerHTML = this.pinSvg(el.dataset.kind);

    this.bindPointer(el, pageNo, pin.id);
    this.pages.get(pageNo)?.els.set(pin.id, el);
    this.overlay.attach(el, pageEl, this.toOverlay(pin));
    return el;
  }

  private pinSvg(kind: string): string {
    const all = pinStyles();
    const style = all.find((s) => s.id === kind) ?? all[0];
    return `<svg viewBox="0 0 24 24" aria-hidden="true">${style.svg}</svg>`;
  }

  private paintKind(el: HTMLElement, kind: string): void {
    el.dataset.kind = normalizeKind(kind);
    el.innerHTML = this.pinSvg(el.dataset.kind);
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

  private clearSelection(): void {
    if (!this.selected) return;
    this.paintSelected(false);
    this.selected = null;
  }

  /**
   * 指针纪律：`isPrimary` / `setPointerCapture` 包 try-catch / 6px 阈值
   * （抄 `ink-layer.ts:552-578`，三条每条都是踩过的坑）。
   *
   * 这里多一层状态机，因为"单击"和"长按拖动"共用同一个 `pointerdown`：
   *   `press`（按下，等 500ms 长按）→ `drag`（长按成功，开始跟手）→ 松手
   * 中间任何一步被取消（移动太多 / pointercancel / pointerleave）都回 idle。
   */
  private bindPointer(el: HTMLElement, pageNo: number, id: string): void {
    let press: {
      pointerId: number;
      startX: number;
      startY: number;
      timer: number | null;
      armed: boolean;
    } | null = null;

    let drag: {
      pointerId: number;
      startX: number;
      startY: number;
      pageRect: DOMRect;
      x0: number;
      y0: number;
      moved: boolean;
      snapshotted: boolean;
    } | null = null;

    // 长按成功后，紧接着那一次 click 不许开卡片（否则拖完立刻弹卡片）。
    el.addEventListener(
      'click',
      (e) => {
        if (Date.now() < this.suppressClickUntil) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        e.preventDefault();
        e.stopPropagation();
        if (this.card && this.card.id === id) {
          this.closeCard();
          return;
        }
        this.select(pageNo, id);
        this.openCard(pageNo, id, el);
      },
      true,
    );

    // 部分 WebView 长按会派发 contextmenu，不去重会同时冒两个东西。
    el.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (Date.now() < this.suppressCtxUntil) return;
      // 右键不是长按，但在这里给同一个入口（桌面用户更习惯右键）。
      this.select(pageNo, id);
      this.openCard(pageNo, id, el);
    });

    const clearPressTimer = () => {
      if (press?.timer != null) {
        window.clearTimeout(press.timer);
        press.timer = null;
      }
    };

    el.addEventListener('pointerdown', (e) => {
      if (!e.isPrimary) return;
      if (e.button !== 0 && e.pointerType === 'mouse') return;
      const pin = this.store.pins(pageNo).find((p) => p.id === id);
      const pageEl = this.pages.get(pageNo)?.pageEl;
      if (!pin || !pageEl) return;
      // 长按计时期间**不要** preventDefault：那会挡住页面滚动。
      press = {
        pointerId: e.pointerId,
        startX: e.clientX,
        startY: e.clientY,
        timer: window.setTimeout(() => {
          if (!press) return;
          press.timer = null;
          // 长按成功：进入拖动，并把随后派生的事件静音。
          this.suppressClickUntil = Date.now() + 800;
          this.suppressCtxUntil = Date.now() + 800;
          drag = {
            pointerId: e.pointerId,
            startX: e.clientX,
            startY: e.clientY,
            pageRect: pageEl.getBoundingClientRect(),
            x0: pin.x,
            y0: pin.y,
            moved: false,
            snapshotted: false,
          };
          this.select(pageNo, id);
          el.classList.add('is-dragging');
          try {
            el.setPointerCapture?.(e.pointerId);
          } catch {
            /* 合成事件可能没有可捕获的 pointerId */
          }
        }, LONG_PRESS_MS),
        armed: true,
      };
    });

    el.addEventListener('pointermove', (e) => {
      // ① 还在等长按：移动太多就取消（那是在滚页面）。
      if (press && press.timer != null) {
        if (
          Math.abs(e.clientX - press.startX) > LONG_PRESS_MOVE_PX ||
          Math.abs(e.clientY - press.startY) > LONG_PRESS_MOVE_PX
        ) {
          clearPressTimer();
          press = null;
        }
        return;
      }
      // ② 已经进入拖动：跟手。
      if (!drag || e.pointerId !== drag.pointerId) return;
      const dx = e.clientX - drag.startX;
      const dy = e.clientY - drag.startY;
      if (!drag.moved && Math.abs(dx) < DRAG_THRESHOLD_PX && Math.abs(dy) < DRAG_THRESHOLD_PX) {
        return;
      }
      drag.moved = true;
      if (!drag.snapshotted) {
        // 一次拖动只算一个撤销点。
        this.store.markUndoPoint(pageNo);
        drag.snapshotted = true;
      }
      const r = drag.pageRect;
      const nx = Math.min(1, Math.max(0, drag.x0 + dx / Math.max(1, r.width)));
      const ny = Math.min(1, Math.max(0, drag.y0 + dy / Math.max(1, r.height)));
      this.overlay.update(el, {
        x: nx,
        y: ny,
        w: 0,
        h: 0,
        anchor: 'center',
        fixedPx: PIN_SIZE_PX,
      });
      void this.store.updatePin(pageNo, id, { x: nx, y: ny }, { snapshot: false, flush: false });
    });

    const endPress = (e: PointerEvent) => {
      if (press && e.pointerId === press.pointerId) {
        clearPressTimer();
        press = null;
      }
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
        // 拖完把卡片重新贴到新位置（开着的才需要）。
        if (this.card && this.card.id === id) this.placeCard();
      }
    };
    el.addEventListener('pointerup', endPress);
    // ⚠ 三个都要（只清一个的症状：手指抬起后卡片才冒出来）。
    el.addEventListener('pointercancel', endPress);
    el.addEventListener('pointerleave', (e) => {
      // 鼠标离开元素时若还在"等长按"，取消；正在拖（已 setPointerCapture）时不取消。
      if (press && press.timer != null && e.pointerType === 'mouse') {
        clearPressTimer();
        press = null;
      }
    });
  }

  // ── 卡片 ────────────────────────────────────────────────────────────────

  private openCard(pageNo: number, id: string, el: HTMLElement): void {
    if (this.card && this.card.page === pageNo && this.card.id === id) {
      this.placeCard();
      return;
    }
    this.closeCard();
    const pin = this.store.pins(pageNo).find((p) => p.id === id);
    if (!pin) return;

    const card = document.createElement('div');
    card.className = 'kmp-pin__card';
    card.dataset.role = 'kmp-pin-card';
    card.dataset.id = id;
    card.setAttribute('role', 'dialog');
    card.setAttribute('aria-label', t('pin.openCard.01'));

    const head = document.createElement('div');
    head.className = 'kmp-pin__head';
    for (const style of pinStyles()) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'kmp-pin__kind';
      b.dataset.kindId = style.id;
      b.dataset.tip = t('pin.openCard.02', { label: style.label });
      b.setAttribute('aria-label', style.label);
      b.setAttribute('aria-pressed', normalizeKind(pin.kind) === style.id ? 'true' : 'false');
      b.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${style.svg}</svg>`;
      b.addEventListener('click', (e) => {
        e.stopPropagation();
        void this.applyKind(pageNo, id, style.id);
      });
      head.appendChild(b);
    }
    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'kmp-pin__del';
    del.dataset.tip = t('pin.openCard.03');
    del.setAttribute('aria-label', t('pin.openCard.04'));
    del.innerHTML = iconSvg('trash');
    del.addEventListener('click', (e) => {
      e.stopPropagation();
      void this.remove(pageNo, id);
    });
    head.appendChild(del);
    card.appendChild(head);

    const ta = document.createElement('textarea');
    ta.className = 'kmp-pin__input';
    ta.dataset.role = 'kmp-pin-input';
    ta.spellcheck = false;
    ta.placeholder = t('pin.openCard.05');
    ta.value = pin.text;
    card.appendChild(ta);

    // ⚠ 挂 `document.body` 而不是浮层根：卡片是"悬在界面上的小窗"，
    //   不该被浮层根的任何指针/层级设置牵连（浮层根是 `pointer-events:none`，
    //   子元素得各自打开，容易漏）。它不参与"钉在纸上"，所以也不需要 overlay。
    document.body.appendChild(card);

    const onInput = () => {
      ellipsisLabel(el, ta.value);
      void this.store.updatePin(
        pageNo,
        id,
        { text: ta.value },
        { snapshot: false, flush: false },
      );
    };
    ta.addEventListener('input', onInput);

    ta.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        // 卡片自己吃掉 Esc：不要让阅读页顺势退出全屏。
        e.preventDefault();
        e.stopPropagation();
        this.closeCard();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
        e.preventDefault();
        this.closeCard();
      }
    });

    const off = installOutsideClose({
      panel: card,
      trigger: el,
      onClose: () => this.closeCard(),
    });

    // 滚动 / 窗口变化时卡片要跟着钉点走（它挂在 body 上，不会自己跟）。
    // 用 80ms 定时器节流，不用 rAF（项目实测 rAF 版在这里一次都没生效）。
    let timer: number | null = null;
    const onScroll = () => {
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = null;
        if (this.card?.el === card) this.placeCard();
      }, 80);
    };
    window.addEventListener('scroll', onScroll, { capture: true, passive: true });
    window.addEventListener('resize', onScroll, { passive: true });

    this.card = {
      page: pageNo,
      id,
      el: card,
      ta,
      off: () => {
        off();
        window.removeEventListener('scroll', onScroll, { capture: true } as EventListenerOptions);
        window.removeEventListener('resize', onScroll);
        if (timer !== null) window.clearTimeout(timer);
      },
      onScroll,
    };
    this.placeCard();
    ta.focus();
    ta.setSelectionRange(ta.value.length, ta.value.length);
  }

  /**
   * 把卡片摆到钉点旁边：优先右下，放不下就翻到另一侧，最后夹进视口。
   *
   * 不引 floating-ui（研究报告里的结论）：这里只有"四方向翻转 + 夹取"
   * 两个动作，二十行够了，而引库要加 8.2KB 和一条新依赖。
   */
  private placeCard(): void {
    const c = this.card;
    if (!c) return;
    const pinEl = this.pages.get(c.page)?.els.get(c.id);
    if (!pinEl) {
      this.closeCard();
      return;
    }
    const pr = pinEl.getBoundingClientRect();
    // 钉点被滚出视野 ⇒ 卡片也没意义了，收起来（否则它孤零零挂在屏幕角上）。
    if (pr.bottom < 0 || pr.top > window.innerHeight) {
      this.closeCard();
      return;
    }
    const cw = c.el.offsetWidth;
    const ch = c.el.offsetHeight;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const edge = 8;

    let left = pr.right + CARD_GAP;
    if (left + cw > vw - edge) left = pr.left - CARD_GAP - cw;
    if (left < edge) left = Math.max(edge, Math.min(pr.left, vw - cw - edge));

    let top = pr.top;
    if (top + ch > vh - edge) top = vh - ch - edge;
    if (top < edge) top = edge;

    c.el.style.left = `${Math.round(left)}px`;
    c.el.style.top = `${Math.round(top)}px`;
  }

  private closeCard(): void {
    const c = this.card;
    if (!c) return;
    this.card = null;
    c.off();
    const value = c.ta.value;
    c.el.remove();
    void this.store
      .updatePin(c.page, c.id, { text: value }, { snapshot: false, flush: false })
      .then(() => this.store.flushNow(c.page))
      .then(() => this.onChanged());
    const el = this.pages.get(c.page)?.els.get(c.id);
    if (el) ellipsisLabel(el, value);
  }

  private async applyKind(pageNo: number, id: string, kind: string): Promise<void> {
    await this.store.updatePin(pageNo, id, { kind }, { snapshot: true });
    const el = this.pages.get(pageNo)?.els.get(id);
    if (el) this.paintKind(el, kind);
    const card = this.card;
    if (card && card.id === id) {
      for (const b of Array.from(card.el.querySelectorAll<HTMLButtonElement>('.kmp-pin__kind'))) {
        b.setAttribute('aria-pressed', b.dataset.kindId === kind ? 'true' : 'false');
      }
    }
    this.onChanged();
  }

  private async remove(pageNo: number, id: string): Promise<void> {
    if (this.card && this.card.id === id) this.closeCard();
    const ok = await this.store.removePin(pageNo, id);
    if (!ok) {
      this.tip(t('pin.remove.01'));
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
    this.tip(t('pin.remove.02'));
  }
}

/** 更新钉点的无障碍标签（截前 20 字，空的话写"空"）。 */
function ellipsisLabel(el: HTMLElement, text: string): void {
  el.setAttribute('aria-label', t('pin.ellipsisLabel.01', { p1: text.slice(0, 20) || t('pin.ellipsisLabel.02') }));
}
