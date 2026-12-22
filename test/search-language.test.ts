import { afterEach, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { bindLangPanel } from '../src/app/lang/bind';
import { SearchBar } from '../src/app/components/SearchBar';

const handlers = vi.hoisted(() => new Map<string, (ev: {payload: unknown}) => void>());
vi.mock('@tauri-apps/api/event', async (load) => ({
  ...await load<typeof import('@tauri-apps/api/event')>(),
  listen: vi.fn(async (key, fn) => { handlers.set(key, fn); return () => handlers.delete(key); }),
}));
vi.mock('@tauri-apps/api/core', async (load) => ({
  ...await load<typeof import('@tauri-apps/api/core')>(),
  invoke: vi.fn().mockResolvedValue('temp.md'),
}));

afterEach(() => { vi.useRealTimers(); vi.clearAllMocks(); });

it('清空后忽略晚到的搜索结果', async () => {
  vi.useFakeTimers();
  const host = document.createElement('div');
  new SearchBar().mount(host);
  const input = host.querySelector('input')!;
  let finish!: (result: unknown) => void;
  vi.mocked(invoke).mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
  input.value = '旧搜索词';
  input.dispatchEvent(new Event('input'));
  await vi.advanceTimersByTimeAsync(350);
  expect(invoke).toHaveBeenCalledWith('query_recall', expect.objectContaining({ evidence: '旧搜索词' }));
  input.value = '';
  input.dispatchEvent(new Event('input'));
  finish({ hits: [{ file: 'old.md', title: '迟到的结果' }] });
  await vi.advanceTimersByTimeAsync(0);
  expect(host.querySelector<HTMLElement>('.searchbar__results')?.hidden).toBe(true);
  expect(host.textContent).not.toContain('迟到的结果');
});

it('翻译先后顺序不影响原文，加入复习会保存当前词条', async () => {
  const msgs = document.createElement('div');
  bindLangPanel({ msgs, scrollSoon: vi.fn(), clearJudging: vi.fn() });
  const done = handlers.get('t03-lang-card')!;
  const sentence = { kind: 'sentence', literal: '你好', idiomatic: '你好' };
  done({ payload: { card: sentence, text: 'Hi', source: 'ocr' } });
  done({ payload: { card: sentence, text: 'Hello', source: 'selection' } });
  const word = { kind: 'word', headword: 'hello', senses: [], examples: [], forms: [], collocations: [], confusables: [] };
  done({ payload: { card: word, text: 'hello', source: 'selection' } });
  const bars = msgs.querySelectorAll('.kbar');
  bars[0].querySelector('button')!.click();
  expect(invoke).toHaveBeenCalledWith('lang_save_card', { card: { ...sentence, original: 'Hi' }, source: 'ocr' });
  expect(bars[2].querySelectorAll('button')).toHaveLength(2);
  const save = bars[2].querySelector<HTMLButtonElement>('[data-lang-action="save"]')!;
  vi.mocked(invoke).mockResolvedValueOnce({ path: '_lang/hello.md', due: '2027-01-04' });
  save.click();
  save.click();
  expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'lang_save_card')).toHaveLength(2);
  expect(invoke).toHaveBeenCalledWith('lang_save_card', { card: word, source: 'selection' });
  await Promise.resolve();
  expect(msgs.textContent).toContain('2027-01-04');
});
