import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { CardList } from '../src/app/pages/CardList';
import { renderCardDetail, openCardDetail, openCardDetailByCode } from '../src/app/components/CardDetail';
import { closeFloatCard } from '../src/app/components/floating-card';
import { confirmCardLeave, hasCardDraft } from '../src/app/card-draft';
import { openCardEditor } from '../src/app/card-menu';
import source from '../src/app/i18n/zh-CN';
import { practiceRecall } from '../src/app/learning';

vi.mock('@tauri-apps/api/core', async load => ({
  ...await load<typeof import('@tauri-apps/api/core')>(),
  invoke: vi.fn().mockResolvedValue({ desktop: true }),
}));
vi.mock('../src/app/learning', () => ({
  hasSource: async () => false,
  locateInGraph: vi.fn(),
  practiceRecall: vi.fn(),
  returnToSource: vi.fn(),
}));
vi.mock('../src/app/log', () => ({ log: vi.fn() }));

const rows = [
  { path: 'one.md', title: 'A', name: 'one', origin: 'term', keywords: ['B'], lead: 'Green light', code: 'A' },
  { path: 'two.md', title: 'B', name: 'two', origin: 'study', keywords: [], lead: 'Red', code: 'B1' },
  { path: 'three.md', title: 'B', name: 'three', origin: 'bridge', keywords: [], lead: 'Blue', code: 'B2' },
  { path: 'word.md', title: 'apple', name: 'word', origin: 'lang', lang_kind: 'word', keywords: [] },
];
const card = () => ({
  name: 'one', path: 'one.md', frontmatter: { title: 'A', keywords: ['B'] },
  body: '# A\n\n> **一句话结论**：Green light\n\nExplanation\n\n<!-- note -->',
});
const host = document.createElement('div');
const get = <T extends HTMLElement = HTMLButtonElement>(selector: string) => document.querySelector<T>(selector)!;
const act = (n: number) => document.querySelectorAll<HTMLButtonElement>('.kmp-modal-mask:last-of-type .kmp-modal__btn')[n].click();
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const escape = () => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
const key = (target: EventTarget, key: string, options: KeyboardEventInit = {}) =>
  target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...options }));
const view = (mode: string) => window.dispatchEvent(new CustomEvent('kmp-cards-view', { detail: mode }));
let list: CardList | undefined;
let save: () => Promise<unknown>;

beforeEach(() => {
  vi.clearAllMocks();
  history.replaceState(null, '', '#/cards?filter=all');
  host.id = 'app-content';
  document.body.append(host);
  sessionStorage.clear();
  save = async () => ({ ok: true });
  vi.mocked(invoke).mockImplementation(async (cmd, params) => {
    const path = (params as { cardPath?: string })?.cardPath;
    const row = rows.find(r => r.path === path);
    if (cmd === 'card_save') return save();
    if (cmd === 'list_cards') return rows;
    if (cmd === 'get_card') return row && path !== 'one.md'
      ? { ...row, frontmatter: { title: row.title }, body: row.lead } : card();
    if (cmd === 'card_delete_preview') return { ...row, sessions: 0, messages: 0, child_count: 0, backup_dir: 'test-backup' };
    if (cmd === 'card_delete') return {};
    return [];
  });
});
afterEach(() => {
  list?.unmount();
  list = undefined;
  closeFloatCard(host);
  host.replaceChildren();
  document.body.replaceChildren();
  vi.useRealTimers();
});

describe('卡片列表', () => {
  it('搜索快捷键避开弹窗和输入法，回车立即定位匹配卡，重置后可用方向键移动', async () => {
    list = new CardList(host);
    await tick();
    const search = get<HTMLInputElement>('#card-search');
    const dialog = document.createElement('dialog');
    dialog.open = true;
    document.body.append(dialog);
    expect(key(document, 'f', { ctrlKey: true })).toBe(true);
    dialog.remove();
    expect(key(document, 'f', { ctrlKey: true })).toBe(false);
    expect(document.activeElement).toBe(search);
    search.value = 'green';
    search.dispatchEvent(new InputEvent('input'));
    key(search, 'Enter', { isComposing: true });
    expect(document.activeElement).toBe(search);
    key(search, 'Enter');
    expect(list.currentCardCount()).toBe(1);
    expect(document.activeElement).toBe(get('.knowledge-card'));
    get('.card-toolbar__reset').click();
    expect(document.activeElement).toBe(search);
    key(search, 'ArrowDown');
    const cards = host.querySelectorAll('.knowledge-card');
    expect(cards).toHaveLength(3);
    key(cards[0], 'ArrowRight');
    expect(document.activeElement).toBe(cards[1]);
    key(cards[1], 'End');
    expect(document.activeElement).toBe(cards[2]);
    key(cards[2], 'Home');
    expect(document.activeElement).toBe(cards[0]);
  });

  it('日历日期只占一个制表位，方向键能跨月，单独清除日期保留搜索', async () => {
    history.replaceState(null, '', '#/cards?q=green&date=2026-12-31');
    list = new CardList(host);
    await tick();
    expect(list.currentCardCount()).toBe(0);
    get('[data-cal-toggle]').click();
    const activeDay = '.cal__day[tabindex="0"]';
    expect(host.querySelectorAll(activeDay)).toHaveLength(1);
    expect(get(activeDay).dataset.date).toBe('2026-12-31');
    get(activeDay).focus();
    key(get(activeDay), 'ArrowRight');
    expect(document.activeElement).toBe(get(activeDay));
    expect(get(activeDay).dataset.date).toBe('2027-01-01');
    get(activeDay).click();
    expect(location.hash).toContain('date=2027-01-01');
    get('.cal__clear').click();
    expect(location.hash).not.toContain('date=');
    expect(list.filterState().query).toBe('green');
    expect(list.currentCardCount()).toBe(1);
    expect(document.activeElement).toBe(get('[data-cal-toggle]'));
  });

  it('按当前顺序连续选择，核对后按 Esc 返回，清空和键盘全选不影响搜索框', async () => {
    list = new CardList(host);
    await tick();
    get('.card-toolbar__batch').click();
    const cards = host.querySelectorAll<HTMLElement>('.knowledge-card');
    const checked = () => host.querySelectorAll('.knowledge-card input:checked');
    const [clear, review] = host.querySelectorAll<HTMLButtonElement>('.batch-bar button');
    cards[0].click();
    cards[2].dispatchEvent(new MouseEvent('click', { shiftKey: true }));
    expect(checked()).toHaveLength(3);
    expect(review.hidden).toBe(false);
    review.click();
    expect(get<HTMLInputElement>('#card-search').disabled).toBe(true);
    escape();
    expect(checked()).toHaveLength(3);
    expect(get<HTMLInputElement>('#card-search').disabled).toBe(false);
    clear.click();
    expect(checked()).toHaveLength(0);
    get('#card-search').focus();
    expect(key(get('#card-search'), 'a', { ctrlKey: true })).toBe(true);
    expect(checked()).toHaveLength(0);
    cards[0].focus();
    key(cards[0], 'a', { ctrlKey: true });
    key(cards[0], 'a', { ctrlKey: true });
    expect(checked()).toHaveLength(3);
    key(cards[0], ' ');
    key(cards[2], ' ', { shiftKey: true });
    expect(checked()).toHaveLength(0);
  });

  it('详情只在筛选结果内翻页，编辑保留方向键，关闭回到刚读完的卡', async () => {
    history.replaceState(null, '', '#/cards?q=b');
    vi.mocked(invoke).mockResolvedValueOnce([rows[0], rows[1], { ...rows[2], title: 'C', lead: 'Other' }]);
    list = new CardList(host);
    await tick();
    get('[data-path="one.md"]').focus();
    get('[data-path="one.md"]').click();
    await tick();
    expect(get('.card-pager span').textContent).toBe('1 / 2');
    expect(get('.card-pager button').disabled).toBe(true);
    key(get('.detail-panel__close'), 'ArrowRight');
    await tick();
    expect(get('.detail-panel').dataset.path).toBe('two.md');
    expect(get('.card-pager span').textContent).toBe('2 / 2');
    expect(get('.card-pager button:last-child').disabled).toBe(true);
    get('.detail-panel__edit-btn').click();
    expect(key(get('.detail-panel__title-input'), 'ArrowLeft')).toBe(true);
    escape();
    await tick();
    expect(get('.detail-panel').dataset.path).toBe('two.md');
    escape();
    await tick();
    expect(document.activeElement).toBe(get('[data-path="two.md"]'));
  });

  it('读取失败可原地重试，取消慢请求后可立即打开同一张卡', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {});
    vi.mocked(invoke).mockRejectedValueOnce(new Error('offline'));
    list = new CardList(host);
    expect(get('.card-wall').getAttribute('aria-busy')).toBe('true');
    await tick();
    log.mockRestore();
    expect(get('.card-wall [role=alert]').textContent).toContain('offline');
    get('.card-empty__reset').click();
    await tick();
    expect(get('.card-wall').getAttribute('aria-busy')).toBe('false');
    const first = get('.knowledge-card');
    let finish!: (value: unknown) => void;
    vi.mocked(invoke).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
    first.click();
    expect(first.getAttribute('aria-busy')).toBe('true');
    escape();
    expect(first.hasAttribute('aria-busy')).toBe(false);
    vi.mocked(invoke).mockRejectedValueOnce(new Error('disk'));
    first.click();
    finish(card());
    await tick();
    expect(get('.detail-panel [role=alert]').textContent).toContain('disk');
    get('.card-detail-retry').click();
    await tick();
    expect(get('.detail-panel').dataset.path).toBe('one.md');
    expect(get('.card-pager span').textContent).toBe('1 / 3');
  });

  it('等待详情重试时可以直接关闭，迟到结果不会再次打开卡片', async () => {
    vi.mocked(invoke).mockRejectedValueOnce(new Error('offline'));
    await openCardDetail(host, 'one.md');
    let finish!: (value: unknown) => void;
    vi.mocked(invoke).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
    get('.card-detail-retry').click();
    expect(get('.card-detail-retry').disabled).toBe(true);
    escape();
    finish(card());
    await tick();
    expect(get('.detail-panel')).toBeNull();
  });

  it('筛选复用卡片和关键词，批量全选同步复选框，重新读库后淘汰旧内容', async () => {
    list = new CardList(host);
    await tick();
    const first = get('[data-path="one.md"]');
    get('[data-filter=study]').click();
    expect(first.isConnected).toBe(false);
    get('[data-filter=all]').click();
    expect(get('[data-path="one.md"]')).toBe(first);
    expect(first.querySelector('.card-kw--link')?.textContent).toBe('B');

    get('.card-toolbar__batch').click();
    const box = get<HTMLInputElement>('[data-path="one.md"] input');
    const select = document.querySelectorAll<HTMLButtonElement>('.batch-bar button')[2];
    select.click();
    expect(box.isConnected && box.checked).toBe(true);
    expect(box.closest('article')?.getAttribute('aria-checked')).toBe('true');
    select.click();
    expect(box.checked).toBe(false);
    escape();
    vi.mocked(invoke).mockResolvedValueOnce([{ ...rows[0], title: '修改后' }]);
    window.dispatchEvent(new Event('kmp-card-changed'));
    await tick();
    expect(get('.card-title').textContent).toBe('修改后');
    expect(host.querySelector('.card-kw--link')).toBeNull();
  });

  it('分类计数和日历以同一批记录为准，语言卡不混入知识卡', async () => {
    history.replaceState(null, '', '#/cards?date=2026-12-22');
    vi.mocked(invoke).mockResolvedValueOnce(rows.map(row => ({ ...row, created: '2026-12-22' })));
    list = new CardList(host);
    await tick();
    get('[data-cal-toggle]').click();
    expect(get('.cal__agenda-titles').textContent).toContain('A');
    expect(get('.cal__agenda-titles').textContent).not.toContain('apple');
    get('[data-filter=lang]').click();
    expect(get('.cal__agenda-titles').textContent).toBe('apple');
    expect(list.currentCardCount()).toBe(1);
  });

  it('筛选隐藏的选择必须先核对，删除只包含用户最后保留的可见卡片', async () => {
    list = new CardList(host);
    await tick();
    get('.card-toolbar__batch').click();
    const batch = () => document.querySelectorAll<HTMLButtonElement>('.batch-bar button');
    batch()[2].click();
    get('[data-filter=study]').click();
    expect(list.currentCardCount()).toBe(1);
    expect(get('.batch-bar .is-danger').disabled).toBe(true);
    batch()[1].click();
    expect(list.currentCardCount()).toBe(3);
    expect(get('.batch-bar .is-danger').disabled).toBe(false);
    batch()[1].click();
    batch()[0].click();
    get('.batch-bar .is-danger').click();
    await tick();
    expect(document.querySelectorAll('.kmp-batch-list__item')).toHaveLength(1);
    expect(get('.kmp-batch-list').textContent).toContain('two.md');
    act(1);
    await tick();
    expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'card_delete')).toEqual([
      ['card_delete', { cardPath: 'two.md', cascade: false }],
    ]);
  });

  it('保留搜索、语言子分类与列表视图，搜索不到时带原词切换语言卡', async () => {
    history.replaceState(null, '', '#/cards?q=apple');
    list = new CardList(host);
    await tick();
    get('.card-empty__reset').click();
    get('[data-lang-kind=word]').click();
    view('list');
    expect(list.currentCardCount()).toBe(1);
    list.unmount();
    history.replaceState(null, '', '#/cards');
    list = new CardList(host);
    await tick();
    expect(list.filterState()).toEqual({ query: 'apple', filter: 'lang' });
    expect(get<HTMLInputElement>('#card-search').value).toBe('apple');
    expect(get('[data-lang-kind=word]').getAttribute('aria-pressed')).toBe('true');
    expect(get('.card-wall').classList.contains('list-view')).toBe(true);
  });

  it('批量核对尚未结束就改筛选，不会留下旧的删除确认', async () => {
    list = new CardList(host);
    await tick();
    get('.card-toolbar__batch').click();
    get('.knowledge-card').click();
    let finish!: (value: unknown) => void;
    vi.mocked(invoke).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
    get('.batch-bar .is-danger').click();
    get('[data-filter=lang]').click();
    finish(rows[0]);
    await tick();
    expect(get('.kmp-modal')).toBeNull();
    expect(get('.batch-bar .is-danger').disabled).toBe(true);
  });

  it('切换网格和列表时保留日期、搜索词并查找结论', async () => {
    history.replaceState(null, '', '#/cards?date=2026-12-22&q=green');
    vi.mocked(invoke).mockResolvedValueOnce(rows.map(row => ({ ...row, created: '2026-12-22' })));
    list = new CardList(host);
    await tick();
    view('list');
    view('grid');
    expect(location.hash).toContain('date=2026-12-22');
    expect(list.currentCardCount()).toBe(1);
    expect(get('.card-title').textContent).toBe('A');
  });

  it('同名卡先显示来源，选中第二张后可以回到原卡', async () => {
    renderCardDetail(host, card());
    await tick();
    get('.detail-panel__kw-chip--link').click();
    expect(document.querySelectorAll('.card-matches button')).toHaveLength(2);
    get('.card-matches button:nth-child(2)').click();
    await tick();
    expect(get('.detail-panel').dataset.path).toBe('three.md');
    get('.card-reading-back').click();
    await tick();
    expect(get('.detail-panel').dataset.path).toBe('one.md');
  });
});

describe('卡片编辑', () => {
  function edit() {
    renderCardDetail(host, card());
    get('.detail-panel__edit-btn').click();
    const input = get<HTMLInputElement>('.detail-panel__title-input');
    input.value = '修改后';
    expect(hasCardDraft()).toBe(true);
    return input;
  }

  it('按 Esc、取消、切卡和切页都能继续编辑，按一次 Esc 只关闭最上层', async () => {
    const input = edit();
    escape();
    expect(get('.kmp-modal')).toBeTruthy();
    escape();
    expect(get('.kmp-modal')).toBeNull();
    expect(document.activeElement).toBe(input);
    get('.detail-panel__edit-btn:not([hidden])').click();
    act(0);
    await tick();
    const switching = openCardDetail(host, 'two.md');
    act(0);
    await switching;
    expect(get('.detail-panel').dataset.path).toBe('one.md');
    expect(input.value).toBe('修改后');
    const leaving = confirmCardLeave();
    act(2);
    expect(await leaving).toBe(true);
    expect(hasCardDraft()).toBe(false);
    expect(input.value).toBe('A');
  });

  it('保存并离开只写入一次，带上原版本并保留手写备注', async () => {
    edit();
    get('.detail-panel__close').click();
    act(1);
    await tick();
    expect(get('.detail-panel')).toBeNull();
    const writes = vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'card_save');
    expect(writes).toHaveLength(1);
    expect(writes[0][1]).toMatchObject({
      expectedTitle: 'A', expectedBody: card().body, title: '修改后', body: expect.stringContaining('<!-- note -->'),
    });
  });

  it('同一文件在别处改过，展示两个版本并保留输入', async () => {
    const title = edit();
    save = async () => { throw new Error('[CARD_CONFLICT]'); };
    get('.detail-panel__save-btn').click();
    await tick();
    expect(document.querySelectorAll('.card-compare textarea')).toHaveLength(2);
    expect(title.value).toBe('修改后');
    expect(hasCardDraft()).toBe(true);
    escape();
    expect(title.readOnly).toBe(false);
  });

  it('空标题和写入失败保持编辑状态，重试成功才更新标题和自测题目', async () => {
    const title = edit();
    title.value = '  ';
    get('.detail-panel__save-btn').click();
    await tick();
    expect(title.getAttribute('aria-invalid')).toBe('true');
    title.value = '重试';
    save = async () => { throw new Error('disk'); };
    get('.detail-panel__save-btn').click();
    await tick();
    expect(hasCardDraft()).toBe(true);
    expect(get('.detail-panel__err').hidden).toBe(false);
    save = async () => ({ ok: true });
    get('.detail-panel__save-btn').click();
    await tick();
    expect(get('.detail-panel__title').textContent).toBe('重试');
    expect(hasCardDraft()).toBe(false);
    get('.card-reading-actions button').click();
    expect(practiceRecall).toHaveBeenCalledWith('重试', expect.stringContaining('Explanation'));
  });

  it('完整文件编辑器也保护修改', async () => {
    await openCardEditor(rows[0]);
    get<HTMLTextAreaElement>('#kmp-card-body').value = '草稿';
    escape();
    expect(document.querySelectorAll('.kmp-modal')).toHaveLength(2);
    act(2);
    await tick();
    expect(document.querySelectorAll('.kmp-modal')).toHaveLength(0);
    expect(hasCardDraft()).toBe(false);
  });

  it('通过编号打开指定卡片，不按同名猜测', async () => {
    await openCardDetailByCode(host, 'B2');
    expect(get('.detail-panel').dataset.path).toBe('three.md');
  });

  it('旧请求返回较晚，不会替换后打开的卡片', async () => {
    let finish!: (value: unknown) => void;
    vi.mocked(invoke).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
    const first = openCardDetail(host, 'one.md');
    await openCardDetail(host, 'two.md');
    finish(card());
    await first;
    expect(get('.detail-panel').dataset.path).toBe('two.md');
  });

  it('输入法选字不关闭编辑，编辑未改动时 Esc 分两步退出', () => {
    renderCardDetail(host, card());
    get('.detail-panel__edit-btn').click();
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, isComposing: true }));
    expect(get('.detail-panel__title-input').hidden).toBe(false);
    escape();
    expect(get('.detail-panel__title-input').hidden).toBe(true);
    escape();
    expect(get('.detail-panel')).toBeNull();
  });

  it('保存期间拦截重复点击、离开和放弃，等待原写入结束', async () => {
    const input = edit();
    let finish!: (value: unknown) => void;
    save = async () => new Promise(resolve => { finish = resolve; });
    get('.detail-panel__save-btn').click();
    get('.detail-panel__save-btn').click();
    expect(await confirmCardLeave()).toBe(false);
    expect(input.readOnly).toBe(true);
    expect(get('.kmp-modal')).toBeNull();
    finish({ ok: true });
    await tick();
    expect(hasCardDraft()).toBe(false);
    expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'card_save')).toHaveLength(1);
  });

  it('追问失败保留原问题，重试后原卡留在原处，新卡可以单独打开', async () => {
    const data = card();
    renderCardDetail(host, { ...data, frontmatter: { ...data.frontmatter, code: 'A' } });
    await tick();
    const input = get<HTMLInputElement>('.detail-panel__ask-input');
    input.value = '为什么是绿色？';
    vi.mocked(invoke).mockRejectedValueOnce(new Error('offline'));
    get('.detail-panel__ask-btn').click();
    await tick();
    expect(input.value).toBe('为什么是绿色？');
    expect(get('.detail-panel__ask-err').hidden).toBe(false);
    vi.mocked(invoke).mockResolvedValueOnce({ card: { code: 'B2', title: '追问答案' } });
    get('.detail-panel__ask-btn').click();
    await tick();
    expect(get('.detail-panel').dataset.path).toBe('one.md');
    expect(input.value).toBe('');
    expect(get('.detail-panel__ask-open').dataset.code).toBe('B2');
    get('.detail-panel__ask-open').click();
    await tick();
    expect(get('.detail-panel').dataset.path).toBe('three.md');
  });
});

it('卡片文案八种语言均有对应字段和相同的变量', async () => {
  const keys = Object.keys(source).filter(key => key.startsWith('cardsUI.')) as (keyof typeof source)[];
  expect(keys.length).toBeGreaterThan(0);
  for (const lang of ['en', 'ja', 'ko', 'th', 'de', 'es', 'fr']) {
    const { default: copy } = await import(`../src/app/i18n/${lang}.ts`);
    for (const key of keys) {
      expect(copy[key].match(/\{\w+\}/g)?.sort()).toEqual(source[key].match(/\{\w+\}/g)?.sort());
    }
  }
});
