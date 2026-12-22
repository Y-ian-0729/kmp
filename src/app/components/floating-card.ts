// 悬浮知识卡外壳（**全应用唯一的一套**）
//
// ── 这文件解决什么问题（master 2026-10-22 拍板）──────────────────────────
// 拍板原文：「知识卡片重做 UI **全换** —— 不只读书页弹窗，卡片页点开详情、
// 图谱里点节点那些地方也一起换成同一个悬浮卡样式。」
//
// 改动前三处三套：
//   ① 读书页：360px 常驻**右栏** + 底部抽屉降级（`Reader` 的 `.reader__card`）
//   ② 卡片页 / 图谱 / 搜索栏：**右侧 460px 抽屉**（`CardDetail` 的 `.detail-panel`）
//   ③ 悬浮会话窗（panel.html）：沿 ② 的样式但窗口只有 380px 宽
// 于是同一个知识卡片在三个地方长得不一样，改一次版式要改三处 —— 这文件把
// "外面那层壳（浮层 + 卡盒 + 关闭 + Esc）"抽成一份，内容由调用方填。
//
// ── 硬约束（都是 master 逐条拍的，不许"优化"）────────────────────────────
//   · **一次只显示一张**：`openFloatCard` 先把宿主机里已有的浮层删掉再建。
//     （不做"上一张/下一张"翻页，关掉再点下一张。）
//   · **卡片后面不变暗**：浮层背景一律透明，不遮罩、不模糊。
//     ⚠ demo 里那层 `rgba(15,32,30,.28)` + `backdrop-filter:blur(3px)` 是**示意**，
//       实装按拍板去掉 —— 所以这里连 `backdrop` 元素都没有。
//   · 卡片宽度固定 680px 级（拍板「就这么大」），不再随窗口加宽。
//
// ── 为什么 Esc 监听挂在 `document` 且必须在关闭时摘掉 ─────────────────────
// 挂 `window`/`document` 的监听**不会**随 DOM 移除自动消失（本项目的
// `Reader.inkKeyHandler` 就是被同一件事咬过一次：切页后仍会响应）。忘了摘的
// 症状是"关掉卡片以后按 Esc 还会把别处关掉"，肉眼极难归因。

// ★ 样式**必须由这里 import**，不能写进 styles.css：
//   `styles.css` 只被主窗（`index.html`）引用，悬浮会话窗（`panel.html`）
//   只引 `tokens.css`。谁 import 了这个模块谁就拿到这套版式，不会出现
//   "主窗好看、悬浮窗一堆裸块"的第二套。（`card-detail.css` 同理，同一个理由。）
import "./floating-card.css";
import { t } from '../locale';

/** 浮层（透明、铺满、只负责居中与拦点击）。 */
export const FLOAT_LAYER_CLASS = 'kmp-float';
/** 卡盒（真正有边框阴影的那一层）。 */
export const FLOAT_CARD_CLASS = 'kmp-float__card';
/** 打开态（`display:flex`）。关掉就整层移除，不靠这个类切显示。 */
export const FLOAT_ON_CLASS = 'kmp-float--on';

export interface FloatCardHandle {
  /** 浮层根（`position:fixed`） */
  layer: HTMLElement;
  /** 卡盒：调用方往这里塞内容 */
  card: HTMLElement;
  /** 卡身（自动创建：滚动区 + padding） */
  body: HTMLElement;
  /** 卡头（自动创建：标题 + 右侧关闭键）；传 `title:null` 时只剩关闭键 */
  head: HTMLElement;
  /** 卡脚（自动创建，默认空；调用方自己 append） */
  foot: HTMLElement;
  /**
   * 关掉这张卡。
   *
   * 幂等：重复调用不会报错（Esc 与点 ✕ 可能同时触发）。
   * 关掉时会先摘 Esc 监听，再跑 `onClose`（回调里可以放心去改别处的 DOM）。
   */
  close(): void;
}

/**
 * 每张已打开的浮层 → 它自己的关闭函数。
 *
 * ⚠ **必须有这张表**：`closeFloatCard` 只删 DOM 的话，那张卡挂在 `document` 上的
 *   Esc 监听**还在**（DOM 移除不会摘掉 window/document 级监听）。症状是"开过三张卡、
 *   关掉之后按一次 Esc 会把当前页连关三次" —— 而且完全看不出是谁干的。
 *   用 `WeakMap` 是因为它随元素回收，不必手动清理残留键。
 */
const closers = new WeakMap<HTMLElement, () => void>();

export interface OpenFloatOptions {
  /** 卡头标题；`null` = 内容自己有标题（读书页的解释卡就是这样），卡头只留关闭键 */
  title?: string | null;
  /** 标题下方的标签行文字（每项一个小圆角标签）；空数组 = 不显示这一行 */
  tags?: string[];
  /** 无障碍对话框名（读屏用）。缺省用 title，再缺省用「知识卡片」 */
  dialogLabel?: string;
  /** 关闭后要做的事（例如把读书页的"已定位"提示复原） */
  onClose?: () => void;
  /**
   * 用户触发关闭（Esc / × / 点空白）之前问一句：**现在能不能关？**
   *
   * 返回 `false` ⇒ 不关（调用方通常在这里把"关闭"改成"取消编辑"）。
   *
   * ⚠ 只挡**用户触发**的关闭；页面切换、宿主清场这类"强制关闭"不受它影响
   *   （否则切页后卡片会赖在屏幕上不走）。
   */
  canClose?: (reason: 'escape' | 'dismiss') => boolean;
}

/**
 * 打开一张悬浮卡（**会先关掉宿主机里已有的那张**）。
 *
 * `host` 是"卡片归属的页面根"（读书页 `Reader.el` / 卡片页 root / `.app-content`）。
 * 为什么不 append 到 `document.body`：放 body 里就与页面的生命周期脱钩 ——
 * 切页时 `Router` 清空的是 `#app-content`，body 里的浮层会**留在屏幕上**，
 * 而症状是"切到别的页还挂着一张旧卡"。挂 host 则随页面一起被清掉。
 */
export function openFloatCard(host: HTMLElement, opts: OpenFloatOptions = {}): FloatCardHandle {
  // 一次只显示一张：先清场（含它自己的 Esc 监听，见 `closeFloatCard`）
  closeFloatCard(host);

  const layer = document.createElement('div');
  layer.className = `${FLOAT_LAYER_CLASS} ${FLOAT_ON_CLASS}`;
  // 浮层本身不是内容，只是"居中 + 拦住下面的点击"的外框 ⇒ 对读屏器隐藏，
  // 真正的语义挂在卡盒的 role=dialog 上。
  layer.setAttribute('aria-hidden', 'false');

  const card = document.createElement('div');
  card.className = `${FLOAT_CARD_CLASS} detail-panel`;
  card.setAttribute('role', 'dialog');
  card.setAttribute('aria-modal', 'true');
  card.setAttribute('aria-label', opts.dialogLabel ?? opts.title ?? t('fcard.openFloatCard.01'));

  // ── 卡头 ──
  const head = document.createElement('div');
  head.className = 'detail-panel__head';
  const hi = document.createElement('div');
  hi.className = 'kmp-float__hi';
  const titleText = opts.title ?? null;
  if (titleText !== null) {
    const h = document.createElement('h2');
    h.className = 'detail-panel__title';
    h.textContent = titleText;
    hi.appendChild(h);
  }
  if (opts.tags && opts.tags.length) {
    const tags = document.createElement('div');
    tags.className = 'detail-panel__kw';
    tags.dataset.role = 'float-tags';
    for (const t of opts.tags) {
      const chip = document.createElement('span');
      chip.className = 'detail-panel__kw-chip';
      chip.textContent = t;
      chip.dataset.keyword = t;
      tags.appendChild(chip);
    }
    hi.appendChild(tags);
  }
  const closeBtn = document.createElement('button');
  closeBtn.type = 'button';
  closeBtn.className = 'detail-panel__close';
  closeBtn.textContent = '×';
  closeBtn.title = t('fcard.openFloatCard.02');
  closeBtn.setAttribute('aria-label', t('fcard.openFloatCard.03'));
  head.appendChild(hi);
  head.appendChild(closeBtn);

  // ── 卡身 / 卡脚 ──
  const body = document.createElement('div');
  body.className = 'kmp-float__body';
  const foot = document.createElement('div');
  foot.className = 'kmp-float__foot';

  card.appendChild(head);
  card.appendChild(body);
  card.appendChild(foot);
  layer.appendChild(card);
  const previous = document.activeElement as HTMLElement | null;
  const previousPath = previous?.closest<HTMLElement>('.knowledge-card')?.dataset.path;
  host.appendChild(layer);

  // ── 关闭 ──
  let closed = false;
  const onKey = (e: KeyboardEvent): void => {
    if (e.isComposing || e.keyCode === 229 || e.defaultPrevented ||
      document.querySelector('.kmp-modal-mask, .kmp-ctxmenu, .img-lb, dialog[open]')) return;
    const layers = document.querySelectorAll('.kmp-float');
    if (layers[layers.length - 1] !== layer) return;
    if (e.key === 'Tab' && layer.contains(document.activeElement)) {
      const controls = Array.from(card.querySelectorAll<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), textarea:not(:disabled), summary, [tabindex="0"], a[href]',
      )).filter(el => !el.closest('[hidden]') && el.getClientRects().length);
      const first = controls[0];
      const last = controls[controls.length - 1];
      if (first && document.activeElement === (e.shiftKey ? first : last)) {
        e.preventDefault();
        (e.shiftKey ? last : first).focus();
      }
    }
    // 只认裸 Esc：带修饰键的 Esc 是别人的快捷键，抢了会莫名吞掉上层交互
    if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey) {
      e.preventDefault();
      e.stopImmediatePropagation();
      close('escape');
    }
  };
  // 真正关闭（不询问）：页面切换 / 宿主清场走这条。
  const doClose = (): void => {
    if (closed) return;
    closed = true;
    document.removeEventListener('keydown', onKey, true);
    closers.delete(layer);
    const returnFocus = layer.contains(document.activeElement);
    layer.remove();
    if (returnFocus) {
      const target = previous?.isConnected ? previous : previousPath
        ? Array.from(host.querySelectorAll<HTMLElement>('.knowledge-card')).find(el => el.dataset.path === previousPath)
        : null;
      target?.focus({ preventScroll: true });
    }
    opts.onClose?.();
  };
  // 用户触发的关闭：先问 `canClose`。
  const close = (reason: 'escape' | 'dismiss' = 'dismiss'): void => {
    if (closed) return;
    if (opts.canClose && opts.canClose(reason) === false) return;
    doClose();
  };
  // ⚠ 表里放的是 `doClose`（强制关），不是 `close` ——
  //   `closeFloatCard` 是"清场"，不该被 canClose 拦下（否则切页后卡片赖着不走）。
  closers.set(layer, doClose);

  closeBtn.addEventListener('click', () => close());
  // 点浮层空白处（不是卡盒）也关：卡片后面不变暗，用户不会以为"外面是蒙层"，
  // 所以给一个自然的退出动作，而不是逼他去找 ✕。
  layer.addEventListener('pointerdown', (e) => {
    if (e.target === layer) close();
  });
  document.addEventListener('keydown', onKey, true);
  closeBtn.focus();

  return { layer, card, body, head, foot, close };
}

/** 关掉宿主机里的悬浮卡（没有就什么都不做）。 */
export function closeFloatCard(host: HTMLElement): void {
  const layers = Array.from(host.querySelectorAll<HTMLElement>(`.${FLOAT_LAYER_CLASS}`));
  for (const l of layers) {
    // 优先走它自己的 close（会摘 Esc 监听）；表里没有才退回裸删。
    const fn = closers.get(l);
    if (fn) fn();
    else l.remove();
  }
}

/** 当前是否挂着一张悬浮卡（自检与"点依据跳回"用）。 */
export function floatCardOpen(host: HTMLElement): boolean {
  return host.querySelector(`.${FLOAT_LAYER_CLASS}`) !== null;
}
