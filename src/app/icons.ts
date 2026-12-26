import { ICONS } from './icon-data';

// KMP 图标系统（UIplan 全面替换 emoji）
// 风格：线性 stroke-based，stroke-width 1.6，linecap/linejoin: round，24x24 viewBox
// 参考：Lucide / Phosphor / Tabler，对标 Linear / Notion / Vercel 视觉规范

export type IconName = keyof typeof ICONS;

/**
 * 返回 SVG 字符串（不含外层 span，便于直接 innerHTML 注入）。
 * 调用方负责包 <span class="icon"> 容器或直接塞入 .nav-item__icon 等。
 *
 * 这里统一注入线性描边规范（fill="none" stroke="currentColor" …），
 * 保证无论外层是否有 .icon 样式，SVG 都能正确渲染；
 * 对 .fill 类元素额外保留实心填充（如历史 weak 图标里的提示点；该图标已随薄弱体系下线）。
 */
export function iconSvg(name: IconName): string {
  const raw = ICONS[name];
  if (!raw) return '';
  const shape = raw.replace(/class="fill"/g, 'fill="currentColor" stroke="none" class="fill"');
  return `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${shape}</svg>`;
}

// 同一个图标的 SVG 只解析一次。克隆模板，调用方改样式不会影响别的卡片。
const templates = new Map<IconName, Element>();

export function setIcon(el: HTMLElement, name: IconName): void {
  let svg = templates.get(name);
  if (!svg) {
    const host = document.createElement('span');
    host.innerHTML = iconSvg(name);
    if (!host.firstElementChild) {
      el.replaceChildren();
      return;
    }
    svg = host.firstElementChild;
    templates.set(name, svg);
  }
  el.replaceChildren(svg.cloneNode(true));
}

export function createIcon(name: IconName, className = 'nav-item__icon'): HTMLSpanElement {
  const span = document.createElement('span');
  span.className = className;
  span.setAttribute('aria-hidden', 'true');
  setIcon(span, name);
  return span;
}
