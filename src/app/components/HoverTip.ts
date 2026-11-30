// 悬停浮层（HoverTip）—— 卡片区用来显示**被截断掉的内容**。
//
// ── 为什么要有它 ──────────────────────────────────────────────────────
// 列表视图为了「所有行一样高」，把结论压成一行、关键词压到两个。
// 压掉的内容不能就这么消失 —— 用户得有个办法看到全文。
//
// ── 两种形态，分别对应两件不同的事 ─────────────────────────────────────
//   ① 纯文本（`text`）：**读**。用在结论上 —— 内容是一句话，不需要交互。
//   ② 可点列表（`items`）：**导航**。用在关键词上 —— 词本身就是入口，
//      悬停出来的浮层里每个词都还能点，直接跳到对应的概念卡。
//      （这跟卡面上点词的行为完全一致，见 `CardList.findByTitle`。）
//
// ── 三条容易做砸的地方，这里都处理了 ───────────────────────────────────
//   ① **扫视时到处弹**：鼠标扫过一排卡片就弹一个 tooltip，是最招人烦的行为。
//      ⇒ 延迟 180ms 才显示，鼠标没停住就不弹。
//   ② **没截断也弹**：内容完整时弹一个一模一样的东西，纯噪音。
//      ⇒ 纯文本形态会先量一次 `scrollWidth > clientWidth`，没被截断就不弹。
//   ③ **浮层挡住要看的东西**：浮层默认在下方；下方放不下就翻到上方；
//      横向贴边修正，永远不出视口。
//
// ── 为什么浮层挂在 `document.body` 而不是卡片里 ────────────────────────
//   卡片上有点词就打开对应概念卡的监听。浮层若在卡片内，点浮层里的词会
//   冒泡到卡片 ⇒ 变成"打开这张卡"而不是"打开那个词"。挂到 body 就断开了。

import "./hover-tip.css";

/** 浮层里的一项（可点）。 */
export interface TipItem {
  /** 显示的文字 */
  label: string;
  /** 点击时做什么（不给就是纯文字） */
  onClick?: () => void;
}

/** 浮层内容。 */
export interface TipOptions {
  /** 纯文本形态：显示这段文字（结论全文） */
  text?: string;
  /** 列表形态：显示这些可点项（全部关键词） */
  items?: TipItem[];
  /** 顶部的小标题（如「关键词 · 4」） */
  title?: string;
  /**
   * **即使目标没被截断也要弹**。
   *
   * 默认口径是"没截断就不弹"（弹一个和眼前一模一样的东西纯是噪音）。
   * 但有些提示**不是被截掉的内容**，而是"这个元素是干什么的"——
   * 比如关键词 chip 上的「打开「deepseek 开放平台」的卡片」。
   * 那类提示必须由调用方显式说一声，否则会被默认口径吃掉。
   */
  always?: boolean;
}

/** 浮层根（全局只有一份，重复用同一个节点）。 */
let tipEl: HTMLElement | null = null;
let tipBody: HTMLElement | null = null;
let tipTitle: HTMLElement | null = null;
let showTimer = 0;
let hideTimer = 0;
/** 当前浮层挂在谁身上（滚��/切页时要把浮层收回去） */
let owner: HTMLElement | null = null;

const SHOW_DELAY = 180;
/** 鼠标离开后还留一点时间 —— 允许鼠标移进浮层点词 */
const HIDE_GRACE = 120;

function ensureTip(): HTMLElement {
  if (tipEl && tipBody && tipTitle) return tipEl;
  tipEl = document.createElement('div');
  tipEl.className = 'hover-tip';
  tipEl.setAttribute('role', 'tooltip');
  tipEl.hidden = true;

  tipTitle = document.createElement('div');
  tipTitle.className = 'hover-tip__title';
  tipTitle.hidden = true;

  tipBody = document.createElement('div');
  tipBody.className = 'hover-tip__body';

  tipEl.appendChild(tipTitle);
  tipEl.appendChild(tipBody);
  document.body.appendChild(tipEl);
  return tipEl;
}

function cancelTimers(): void {
  if (showTimer) { window.clearTimeout(showTimer); showTimer = 0; }
  if (hideTimer) { window.clearTimeout(hideTimer); hideTimer = 0; }
}

function hideNow(): void {
  cancelTimers();
  if (tipEl) tipEl.hidden = true;
  owner = null;
}

/**
 * 把浮层放到目标元素附近。
 *
 * 默认在**下方**；下方空间不够就翻到**上方**；横向始终夹在视口内。
 */
function place(el: HTMLElement, target: HTMLElement): void {
  const r = target.getBoundingClientRect();
  const t = el.getBoundingClientRect();
  const gap = 8;
  const margin = 10;

  // 上下：优先下方，下方不够就上方
  const below = window.innerHeight - r.bottom;
  const above = r.top;
  const putBelow = below >= t.height + gap || below >= above;
  let top = putBelow ? r.bottom + gap : r.top - t.height - gap;

  // 横向：居中，贴边时夹住
  let left = r.left + r.width / 2 - t.width / 2;
  left = Math.max(margin, Math.min(left, window.innerWidth - t.width - margin));
  top = Math.max(margin, Math.min(top, window.innerHeight - t.height - margin));

  el.style.left = `${Math.round(left)}px`;
  el.style.top = `${Math.round(top)}px`;
}

function render(target: HTMLElement, opts: TipOptions): void {
  const el = ensureTip();
  if (!tipTitle || !tipBody) return;

  tipTitle.textContent = opts.title ?? '';
  tipTitle.hidden = !opts.title;

  tipBody.textContent = '';
  if (opts.text !== undefined) {
    tipBody.classList.add('hover-tip__body--text');
    tipBody.textContent = opts.text;
  } else {
    tipBody.classList.remove('hover-tip__body--text');
    for (const it of opts.items ?? []) {
      const row = document.createElement(it.onClick ? 'button' : 'span');
      row.className = 'hover-tip__item';
      if (it.onClick && row instanceof HTMLButtonElement) {
        row.type = 'button';
        row.addEventListener('click', (ev) => {
          ev.preventDefault();
          ev.stopPropagation();
          it.onClick?.();
          hideNow();
        });
      }
      row.textContent = it.label;
      tipBody.appendChild(row);
    }
  }

  el.hidden = false;
  place(el, target);
}

function show(target: HTMLElement, opts: TipOptions): void {
  cancelTimers();
  owner = target;
  render(target, opts);
}

function hideSoon(): void {
  if (showTimer) { window.clearTimeout(showTimer); showTimer = 0; }
  if (hideTimer) { window.clearTimeout(hideTimer); hideTimer = 0; }
  hideTimer = window.setTimeout(hideNow, HIDE_GRACE);
}

/**
 * 给元素挂一个悬停浮层。
 *
 * `opts` 可以是函数（每次悬停时再算）—— 卡片区的关键词个数随视图变，
 * 用函数能保证浮层里显示的永远是当下的真实内容。
 */
export function attachHoverTip(
  el: HTMLElement,
  opts: TipOptions | (() => TipOptions | null)
): void {
  const resolve = (): TipOptions | null =>
    typeof opts === 'function' ? opts() : opts;

  const onEnter = (): void => {
    const o = resolve();
    if (!o) return;
    // 纯文本形态：**没被截断就不弹**（弹一个一模一样的东西纯是噪音）。
    // ⚠ `always` 是唯一的例外：调用方明确说"这个提示不是被截掉的内容"时，
    //   由它负责（否则「打开「x」的卡片」这种提示永远弹不出来）。
    if (!o.always && o.text !== undefined && el.scrollWidth <= el.clientWidth + 1) return;
    if (o.items && o.items.length === 0) return;
    cancelTimers();
    // 延迟显示：扫过一排卡片时不停弹窗
    showTimer = window.setTimeout(() => {
      showTimer = 0;
      const oo = resolve();
      if (oo) show(el, oo);
    }, SHOW_DELAY);
  };

  const onLeave = (): void => {
    hideSoon();
  };

  el.addEventListener('mouseenter', onEnter);
  el.addEventListener('mouseleave', onLeave);
  el.addEventListener('focus', () => {
    const o = resolve();
    if (o) show(el, o);
  });
  el.addEventListener('blur', hideNow);

  // 浮层自己也要能"活着"（鼠标移进去点词）——移出浮层才关
  el.addEventListener('mouseenter', () => { if (hideTimer) { window.clearTimeout(hideTimer); hideTimer = 0; } });
  el.addEventListener('mouseleave', hideSoon);
}

/** 页面滚动 / 窗口尺寸变了 ⇒ 浮层的位置就过期了，直接收起来。 */
export function dismissHoverTips(): void {
  hideNow();
}

if (typeof window !== 'undefined') {
  window.addEventListener('scroll', () => { if (owner) hideNow(); }, true);
  window.addEventListener('resize', () => { if (owner) hideNow(); });
}
