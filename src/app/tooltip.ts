// 悬停提示（tooltip）——2026-11-14 批 7
//
// 为什么自己写一个：项目里此前只有零散的原生 title=""（8 处），而原生 title 有三个毛病：
//   ① 要悬停 1~2 秒才出（读者会以为按钮没用）；② 长相由系统决定，深色主题下白底黑字很扎眼；
//   ③ 无法跟随项目的圆角/阴影/字号体系。
// Reader 底部那条 this.tip() 是"操作完告诉你结果"的，跟"悬停解释这是什么"是两件事，不能复用。
//
// 设计要点（都是踩过的坑，改之前先读一遍）：
//   1. 只用一个浮层 + 整个 document 上的事件委托。
//      因为阅读页工具栏是每次状态变化就重建按钮的，绑在节点上的 mouseenter 会随重绘一起丢掉。
//   2. 靠窗口右边时把气泡往左收，避免被裁掉（贴边的全屏按钮最容易中招）。
//   3. 滚动、按键、按下、窗口变化一律立刻收起——否则气泡会"飘"在一个已经不在原位的东西上。
//   4. 只用 pointer 事件，不碰 click，所以不会影响按钮本身的行为。

const TIP_DELAY_MS = 400;
const TIP_EDGE_GAP = 8;

let tipEl: HTMLDivElement | null = null;
let showTimer: number | null = null;
let currentHost: HTMLElement | null = null;
let installed = false;

function ensureEl(): HTMLDivElement {
  if (tipEl && tipEl.isConnected) return tipEl;
  const el = document.createElement('div');
  el.className = 'kmp-tip';
  el.setAttribute('role', 'tooltip');
  el.hidden = true;
  document.body.appendChild(el);
  tipEl = el;
  return el;
}

function clearTimer(): void {
  if (showTimer !== null) {
    window.clearTimeout(showTimer);
    showTimer = null;
  }
}

/** 立刻收起气泡（但不解除委托监听，下次悬停还能出） */
export function hideTooltip(): void {
  clearTimer();
  currentHost = null;
  if (tipEl) {
    tipEl.hidden = true;
    tipEl.textContent = '';
  }
}

function place(host: HTMLElement): void {
  const el = ensureEl();
  const text = host.dataset.tip || '';
  if (!text) return;

  el.textContent = text;
  el.hidden = false;

  const r = host.getBoundingClientRect();
  const w = el.offsetWidth;
  const h = el.offsetHeight;

  // 水平：默认居中对齐按钮；贴边就往回收，保证整颗气泡都在窗口里
  let left = r.left + r.width / 2 - w / 2;
  const maxLeft = window.innerWidth - w - TIP_EDGE_GAP;
  if (left > maxLeft) left = maxLeft;
  if (left < TIP_EDGE_GAP) left = TIP_EDGE_GAP;

  // 垂直：优先放在下方；下方放不下就翻到上方
  let top = r.bottom + 8;
  if (top + h > window.innerHeight - TIP_EDGE_GAP) {
    top = r.top - h - 8;
    if (top < TIP_EDGE_GAP) top = TIP_EDGE_GAP;
  }

  el.style.left = `${Math.round(left)}px`;
  el.style.top = `${Math.round(top)}px`;
}

/** 给一个元素显示提示（供 ?tip= 之类的预览场景直接调用） */
export function showTooltipFor(host: HTMLElement): void {
  clearTimer();
  currentHost = host;
  place(host);
}

/**
 * 装上全局委托。可重复调用，内部保证只装一次。
 * App 外壳启动时调一次即可（见 main.ts）。
 */
export function installTooltip(): void {
  if (installed) return;
  installed = true;

  const findHost = (target: EventTarget | null): HTMLElement | null => {
    if (!(target instanceof Element)) return null;
    const host = target.closest<HTMLElement>('[data-tip]');
    if (!host) return null;
    if (!host.dataset.tip) return null;
    return host;
  };

  document.addEventListener('pointerover', (e) => {
    const host = findHost(e.target);
    if (!host || host === currentHost) return;
    clearTimer();
    currentHost = host;
    showTimer = window.setTimeout(() => {
      if (currentHost === host && host.isConnected) place(host);
    }, TIP_DELAY_MS);
  });

  document.addEventListener('pointerout', (e) => {
    const host = findHost(e.target);
    if (!host) return;
    // 在自己内部从子节点移到父节点不算离开
    const to = e.relatedTarget;
    if (to instanceof Node && host.contains(to)) return;
    if (currentHost === host) hideTooltip();
  });

  document.addEventListener('pointerdown', hideTooltip, true);
  document.addEventListener('keydown', hideTooltip);
  window.addEventListener('scroll', hideTooltip, true);
  window.addEventListener('resize', hideTooltip);
  window.addEventListener('blur', hideTooltip);
}
