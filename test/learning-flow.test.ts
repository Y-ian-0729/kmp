import { beforeEach, describe, expect, it, vi } from 'vitest';
import { initTextSize, textSizeControl } from '../src/app/text-size';
import { backToLinkedCard, hasSource, locateInGraph, practiceRecall, resumeLinkedCard, returnToSource } from '../src/app/learning';

const mock = vi.hoisted(() => ({
  source: vi.fn(), leave: vi.fn(), open: vi.fn(), close: vi.fn(),
}));
vi.mock('../src/app/study/ipc', () => ({ studyCardSource: mock.source }));
vi.mock('../src/app/card-draft', () => ({ confirmCardLeave: mock.leave }));
vi.mock('../src/app/components/card-lookup', () => ({
  openCardDetailByCode: mock.open, closeCardDetail: mock.close,
}));
vi.mock('../src/app/log', () => ({ log: vi.fn() }));

const tick = () => new Promise<void>(resolve => setTimeout(resolve, 0));

beforeEach(() => {
  vi.clearAllMocks();
  document.body.innerHTML = '<main id="app-content"></main>';
  history.replaceState(null, '', '#/cards?q=light');
  resumeLinkedCard('#/settings');
  mock.leave.mockResolvedValue(true);
  mock.open.mockResolvedValue({ path: 'card.md' });
  localStorage.clear();
});

describe('返回与自测', () => {
  it('用精确编号跳转，返回后打开原卡，保留筛选参数', async () => {
    const from = location.hash;
    locateInGraph('id+7#1');
    await tick();
    expect(location.hash).toBe('#/graph?focus=id%2B7%231');
    resumeLinkedCard(location.hash);
    expect(mock.open).not.toHaveBeenCalled();
    history.replaceState(null, '', from);
    resumeLinkedCard(from);
    await tick();
    expect(mock.open).toHaveBeenCalledWith(document.querySelector('main'), 'id+7#1');
    expect(backToLinkedCard()).toBe(false);
  });

  it('放弃跳转时留下修改，不关闭原卡', async () => {
    mock.leave.mockResolvedValue(false);
    locateInGraph('a');
    await tick();
    expect(location.hash).toBe('#/cards?q=light');
    expect(mock.close).not.toHaveBeenCalled();
  });

  it('直接转到其他页后，不再重复弹出原卡', async () => {
    locateInGraph('a');
    await tick();
    resumeLinkedCard('#/settings');
    resumeLinkedCard('#/cards?q=light');
    await tick();
    expect(mock.open).not.toHaveBeenCalled();
  });

  it('原文位置和上次阅读位置各自保留，文档名安全编码', async () => {
    mock.source.mockResolvedValue(['D:/阅读/A&B#1.pdf', 24, 36]);
    expect(await hasSource('km1')).toBe(true);
    await returnToSource('km1');
    await tick();
    expect(mock.source).toHaveBeenCalledWith('km1');
    expect(location.hash.startsWith('#/study/read?')).toBe(true);
    const q = new URLSearchParams(location.hash.split('?')[1]);
    expect(q.get('doc')).toBe('D:/阅读/A&B#1.pdf');
    expect(q.get('hitPage')).toBe('24');
    expect(q.get('preview')).toBe('36');
  });

  it('关联已删除时不跳到其他文档', async () => {
    mock.source.mockResolvedValue(null);
    expect(await hasSource('old')).toBe(false);
    await returnToSource('old');
    expect(location.hash).toBe('#/cards?q=light');
    expect(mock.close).not.toHaveBeenCalled();
  });

  it('从图谱上的另一张卡查阅出处，能按进入顺序退回', async () => {
    const cards = location.hash;
    locateInGraph('first');
    await tick();
    const graph = location.hash;
    resumeLinkedCard(graph);
    mock.source.mockResolvedValue(['file.pdf', 12, 2]);
    await returnToSource('next');
    await tick();
    resumeLinkedCard(location.hash);
    history.replaceState(null, '', graph);
    resumeLinkedCard(graph);
    await tick();
    history.replaceState(null, '', cards);
    resumeLinkedCard(cards);
    await tick();
    expect(mock.open.mock.calls.map(args => args[1])).toEqual(['next', 'first']);
  });

  it('用户切页后忽略旧查询', async () => {
    mock.source.mockResolvedValue(['file', 2, 4]);
    const pending = returnToSource('late');
    history.replaceState(null, '', '#/settings');
    await pending;
    await tick();
    expect(location.hash).toBe('#/settings');
  });

  it('看讲解前不放入答案，重试后再次隐藏，退出清除临时作答', () => {
    if (!HTMLDialogElement.prototype.showModal) {
      HTMLDialogElement.prototype.showModal = function () { this.open = true; };
      HTMLDialogElement.prototype.close = function () { this.dispatchEvent(new Event('close')); };
    }
    practiceRecall('question', '<img src=x> secret');
    practiceRecall('duplicate', 'x');
    const box = document.querySelector('dialog')!;
    expect(document.querySelectorAll('dialog')).toHaveLength(1);
    expect(box.textContent).not.toContain('secret');
    const [exit, retry, reveal] = Array.from(box.querySelectorAll('button'));
    const input = box.querySelector('textarea')!;
    input.value = 'my answer';
    reveal.click();
    expect(box.textContent).toContain('secret');
    expect(box.querySelector('img')).toBeNull();
    retry.click();
    expect(input.value).toBe('');
    expect(box.textContent).not.toContain('secret');
    exit.click();
    expect(document.querySelector('dialog')).toBeNull();
  });

  it('只接受支持的字号，并在修改后立即预览', () => {
    localStorage.setItem('kmp.text-size', '-32');
    expect(initTextSize()).toBe(16);
    const select = textSizeControl().querySelector('select')!;
    select.value = '20';
    select.dispatchEvent(new Event('change'));
    expect(document.documentElement.style.getPropertyValue('--ui-text-size')).toBe('20px');
    expect(initTextSize()).toBe(20);
  });
});
