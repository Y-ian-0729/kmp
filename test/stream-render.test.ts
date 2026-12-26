import { describe, expect, it } from 'vitest';
import { renderMarkdown } from '../src/app/markdown';
import { splitBlocks, StreamRenderer, stripStruct } from '../src/stream-render';

describe('流式段落更新', () => {
  it('只替换尾段，跨片段遇到结构标记后停止改写正文', () => {
    const el = document.createElement('div');
    const stream = new StreamRenderer(el);
    stream.append('**第一段**\n\n第二段');
    stream.flush();
    const first = el.firstElementChild;
    stream.append('的后半截\n\n[KMP_SU');
    stream.flush();
    stream.append('GGEST]{"key":"secret"}');
    stream.flush();
    expect(el.firstElementChild).toBe(first);
    expect(el.textContent?.trim()).toBe('第一段\n第二段的后半截');
    const last = el.lastChild;
    stream.append('more');
    stream.flush();
    expect(el.lastChild).toBe(last);
    expect(stream.text).toContain('secret');
    expect(stream.visibleText).toBe('**第一段**\n\n第二段的后半截\n\n');
  });

  it('空行不能封住仍在生成的围栏代码块，逐字符分段和整段产生相同 DOM', () => {
    const el = document.createElement('div');
    const stream = new StreamRenderer(el);
    const fence = String.fromCharCode(96).repeat(3);
    const code = fence + 'js\none();\n\n\n  two();\n' + fence;
    const full = 'A\r\n \r\n' + code + '\n\nB\nC\n\nD';
    expect(splitBlocks(full)).toEqual(['A\r', code, 'B\nC', 'D']);
    for (const c of full) {
      stream.append(c);
      stream.flush();
      const expected = splitBlocks(stripStruct(stream.text)).map(renderMarkdown).join('');
      expect(el.innerHTML).toBe(expected);
    }
    expect(el.querySelector('pre')?.textContent).toContain('two();');
  });

  it('完成后保留跨段引用，重置会取消旧帧并保留错误提示', async () => {
    const el = document.createElement('div');
    const stream = new StreamRenderer(el);
    stream.append('旧片段');
    const full = '[a][id]\n\n[id]: https://example.org/';
    expect(stream.finish(full + '\n[KMP_SUGGEST]{}')).toBe(full);
    expect(el.querySelector('a')?.href).toBe('https://example.org/');
    stream.reset();
    stream.append('<img src=x onerror=alert()>');
    stream.flush();
    expect(el.querySelector('img')).toBeNull();
    stream.append('会被撤回');
    stream.reset();
    el.textContent = '错误提示';
    await new Promise(requestAnimationFrame);
    expect(el.textContent).toBe('错误提示');
  });
});
