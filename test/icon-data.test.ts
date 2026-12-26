import { describe, expect, it } from 'vitest';
import { ICONS } from '../src/app/icon-data';
import { iconSvg, setIcon, type IconName } from '../src/app/icons';

describe('图标渲染', () => {
  it('每个图标都是有效的独立 SVG，实心元素和描边样式均保留', () => {
    const parser = new DOMParser();
    for (const key of Object.keys(ICONS) as IconName[]) {
      const xml = parser.parseFromString(iconSvg(key), 'image/svg+xml');
      const svg = xml.documentElement;
      expect(svg.tagName, key).toBe('svg');
      expect(svg.getAttribute('viewBox')).toBe('0 0 24 24');
      expect(svg.getAttribute('stroke')).toBe('currentColor');
      expect(svg.childElementCount).toBeGreaterThan(0);
      for (const fill of svg.querySelectorAll('.fill')) {
        expect(fill.getAttribute('fill')).toBe('currentColor');
        expect(fill.getAttribute('stroke')).toBe('none');
      }
    }
  });

  it('多处使用同一图标时样式互不影响', () => {
    const a = document.createElement('button');
    const b = document.createElement('button');
    setIcon(a, 'search');
    a.firstElementChild!.classList.add('selected');
    setIcon(b, 'search');
    expect(b.firstElementChild?.classList.contains('selected')).toBe(false);
  });
});
