// KMP Phase 5：列表多元素错峰入场助手（stagger）
// 对给定列表元素按 DOM 顺序索引递增设置 transition-delay（步长 stepMs，默认 40ms），
// 并将元素从「opacity 0 + translateY(8px)」过渡到「opacity 1 + translateY(0)」（180-220ms ease-out）。
// 复位：过渡结束后移除内联 opacity/transform（避免挡住 :hover 的 translateY），仅保留 transition-delay。
// 保留 transition-delay 的原因：①-A1 自检需在 DOM 实测前 3 个元素 delay 严格递增；
// 残留 delay 的副作用（hover 延迟）已由 styles.css 中的 `.xx:hover { transition-delay: 0s !important }` 消除。

function finishEnter(this: HTMLElement): void {
  this.style.removeProperty('opacity');
  this.style.removeProperty('transform');
}

export function staggerEnter(items: HTMLElement[], stepMs = 40): void {
  if (!items.length) return;
  for (let i = 0; i < items.length; i++) {
    const el = items[i];
    el.style.transitionDelay = (i * stepMs) + 'ms';
    el.style.opacity = '0';
    el.style.transform = 'translateY(8px)';
  }
  // 强制一次重排，确保首帧隐藏态生效后再进入终态触发过渡
  void items[0].offsetWidth;
  for (const el of items) {
    el.style.opacity = '1';
    el.style.transform = 'translateY(0)';
    // 复用卡片可能在过渡结束前就被筛走。相同监听器只注册一次。
    el.addEventListener('transitionend', finishEnter, { once: true });
  }
}

/** 供自检读取某一页面指定 selector 前 n 个元素的 transition-delay 数值（DOM 实测，ms）。 */
export function readStaggerDelays(root: HTMLElement, selector: string, n = 3): number[] {
  const els = Array.from(root.querySelectorAll<HTMLElement>(selector)).slice(0, n);
  return els.map((el) => {
    const v = el.style.transitionDelay || getComputedStyle(el).transitionDelay || '0s';
    const ms = parseFloat(v);
    return Number.isNaN(ms) ? 0 : ms;
  });
}
