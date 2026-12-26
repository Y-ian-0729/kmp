import { afterEach, describe, expect, it, vi } from 'vitest';
import { Reader } from '../src/app/pages/Reader';
import { Study } from '../src/app/pages/Study';
import { MAX_THUMBS } from '../src/app/study/nav/panel';
import { resetShelfSettings } from '../src/app/study/shelf-prefs';
import { t } from '../src/app/locale';

const api = vi.hoisted(() => ({
  studyDocsList: vi.fn(), studySearch: vi.fn(), studySearchIndexStatus: vi.fn(),
  studySearchIndex: vi.fn(), studyPageBitmap: vi.fn(),
}));
const noteReadPos = vi.hoisted(() => vi.fn());
vi.mock('../src/app/study/ipc', () => api);
vi.mock('../src/app/read-settings', () => ({ readSettings: async () => ({}) }));
vi.mock('../src/app/log', () => ({ log: vi.fn() }));
vi.mock('../src/app/platform', () => ({ warmPlatform: vi.fn(), isAndroidSync: () => false }));
vi.mock('@tauri-apps/api/core', async importOriginal => ({
  ...await importOriginal<typeof import('@tauri-apps/api/core')>(), invoke: vi.fn(),
}));
vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }),
}));
vi.mock('../src/app/study/render/index', async () => ({
  firstPageAt: (await import('../src/app/study/render/lazy')).firstPageAt,
}));
vi.mock('../src/app/study/render/flow', () => ({}));
vi.mock('../src/app/study/shelf-store', () => ({
  shelfOrEmpty: () => ({ groups: [], entries: {} }),
  loadShelf: async () => ({ groups: [], entries: {} }),
  loadAllTags: async () => [],
  flushAll: async () => {},
  noteReadPos,
}));

let page: Study | Reader;
afterEach(() => {
  page?.unmount();
  resetShelfSettings();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.resetAllMocks();
});

function get<T extends HTMLElement = HTMLButtonElement>(selector: string): T {
  const element = document.querySelector<T>(selector);
  if (!element) throw new Error('Missing ' + selector);
  return element;
}

function key(control: HTMLElement, value: string): void {
  control.dispatchEvent(new KeyboardEvent('keydown', { key: value, bubbles: true, cancelable: true }));
}

function input(control: HTMLInputElement, value: string): void {
  control.value = value;
  control.dispatchEvent(new Event('input', { bubbles: true }));
}

async function shelf() {
  const docs = ['Alpha', 'Beta', 'Sample'].map(name => ({
    name, path: name, docKey: name, builtin: name === 'Sample', format: 'md',
    bytes: 20, pagesCached: 0, totalPages: 0, prepComplete: true, createdAt: 1,
    readPages: 0, readPercent: 0, lastReadAt: 0, lastReadPage: 0, coverFile: '',
  }));
  api.studyDocsList.mockResolvedValue(docs);
  api.studySearch.mockResolvedValue({ hits: [], indexedDocs: 3 });
  page = new Study(document.body);
  await vi.waitFor(() => expect(document.querySelectorAll('.book')).toHaveLength(3));
  return get<HTMLInputElement>('.study-bar__search input');
}

describe('书架交互', () => {
  it('读取失败可重试，成功后空架提供上传入口', async () => {
    api.studyDocsList.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce([]);
    page = new Study(document.body);
    await vi.waitFor(() => get('.shelf-retry'));
    get('.shelf-retry').click();
    await vi.waitFor(() => get('.shelf-empty [data-action="upload"]'));
    expect(api.studyDocsList).toHaveBeenCalledTimes(2);
    expect(document.querySelector('.shelf-retry')).toBeNull();
  });

  it('设置组方向键切换只重绘一次，关闭时回到入口', async () => {
    await shelf();
    const trigger = get('[data-action="shelf-settings"]');
    trigger.focus();
    trigger.click();
    const current = get('.shelf-radio[aria-checked="true"]');
    const redraw = vi.spyOn(get<HTMLElement>('.shelf'), 'appendChild');
    current.focus();
    key(current, 'ArrowRight');
    expect(current.tabIndex).toBe(-1);
    expect(document.activeElement?.getAttribute('aria-checked')).toBe('true');
    expect(redraw).toHaveBeenCalledTimes(1);
    key(document.activeElement as HTMLElement, 'Escape');
    expect(document.activeElement).toBe(trigger);
  });

  it('输入仅等待一次，清除筛选后未触发的输入和迟到结果都不会复现', async () => {
    const field = await shelf();
    vi.useFakeTimers();
    let finish!: (out: unknown) => void;
    api.studySearch.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
    input(field, 'Alpha');
    vi.advanceTimersByTime(179);
    expect(api.studySearch).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(api.studySearch).toHaveBeenCalledOnce();
    expect(get('.shelf-filebar__info').textContent).toBe(t('study.matches', { count: 1, total: 3 }));
    input(field, 'Beta');
    get('.shelf-filebar__crumb').click();
    finish({ hits: [], indexedDocs: 3 });
    await vi.advanceTimersByTimeAsync(500);
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe('');
    expect(get('.shelf-search').hidden).toBe(true);
    expect(document.querySelectorAll('.book')).toHaveLength(3);
    expect(api.studySearch).toHaveBeenCalledOnce();
  });

  it('回车立即查询，建索引后复用输入词，空结果可以直接清除', async () => {
    const field = await shelf();
    api.studySearch.mockResolvedValueOnce({ hits: [], indexedDocs: 0 });
    api.studySearchIndexStatus.mockResolvedValue({ stale: true });
    api.studySearchIndex.mockResolvedValue({ skipped: false });
    input(field, 'Needle');
    key(field, 'Enter');
    expect(api.studySearch).toHaveBeenCalledTimes(1);
    await vi.waitFor(() => get('.shelf-search button'));
    get('.shelf-search button').click();
    await vi.waitFor(() => expect(api.studySearch).toHaveBeenCalledTimes(2));
    expect(api.studySearch).toHaveBeenLastCalledWith('Needle', null, 50);
    get('[data-action="clear-filters"]').click();
    expect(document.activeElement).toBe(field);
    expect(document.querySelectorAll('.book')).toHaveLength(3);
    input(field, 'Alpha');
    key(field, 'Enter');
    key(field, 'Escape');
    expect(field.value).toBe('');
    expect(document.querySelectorAll('.book')).toHaveLength(3);
  });

  it('多选与折叠保留原卡片和焦点，区分半选、全选并移除隐藏选择', async () => {
    await shelf();
    const bulk = get('[data-action="bulk"]');
    bulk.click();
    const hit = get('[data-doc-path="Alpha"] .book__hit');
    const box = get<HTMLInputElement>('.shelf-group__check');
    const del = get('.shelf-bulk .btn-danger');
    hit.focus();
    hit.click();
    expect(document.activeElement).toBe(hit);
    expect(hit.getAttribute('aria-pressed')).toBe('true');
    expect(del.disabled).toBe(false);
    expect(box.indeterminate).toBe(true);
    box.click();
    expect(box.checked).toBe(true);
    expect(document.querySelectorAll('.book--selected')).toHaveLength(2);
    expect(get('[data-doc-path="Sample"]').classList.contains('book--selected')).toBe(false);
    const toggle = get('.shelf-group__toggle');
    toggle.focus();
    toggle.click();
    expect(document.activeElement).toBe(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(box.disabled).toBe(true);
    expect(get('.shelf-bulk .btn-danger').disabled).toBe(true);
    toggle.click();
    expect(get('[data-doc-path="Alpha"] .book__hit')).toBe(hit);
    expect(document.querySelectorAll('.book--selected')).toHaveLength(0);
    expect(box.checked).toBe(false);
    get('.shelf-bulk button:last-child').click();
    expect(document.activeElement).toBe(bulk);
    expect(bulk.getAttribute('aria-pressed')).toBe('false');
  });
});

function readerWithPages(total: number) {
  const root = document.createElement('div');
  document.body.append(root);
  root.getBoundingClientRect = () => new DOMRect(0, 0, 500, 300);
  const reader = new Reader(root, '');
  page = reader;
  const host = document.createElement('div');
  const state = reader as unknown as {
    docPath: string; docHost: HTMLElement;
    buildNavButton(): HTMLButtonElement;
    watchReadPosition(path: string): void;
  };
  state.docPath = 'fixture';
  state.docHost = host;
  const nav = state.buildNavButton();
  root.append(nav, host);
  for (let i = 0; i < total; i++) {
    const el = document.createElement('div');
    el.className = 'study-doc__page';
    el.dataset.page = String(i + 1);
    el.getBoundingClientRect = () => new DOMRect(0, i * 500 - root.scrollTop, 500, 480);
    host.append(el);
  }
  state.watchReadPosition('fixture');
  return { root, reader, nav };
}

describe('阅读器导航', () => {
  it('页码输入支持跳转、校验、取消，并在切后台后继续记忆阅读位置', () => {
    vi.useFakeTimers();
    const { root, reader } = readerWithPages(4);
    const field = get<HTMLInputElement>('.reader__page-jump input');
    expect(field.value).toBe('1');
    field.focus();
    input(field, '5');
    key(field, 'Enter');
    expect(field.getAttribute('aria-invalid')).toBe('true');
    expect(field.validationMessage).toBe(t('reader.pageRange', { total: 4 }));
    expect(root.scrollTop).toBe(0);
    input(field, '3');
    key(field, 'Enter');
    expect(root.scrollTop).toBe(900);
    expect(field.validity.valid).toBe(true);
    expect(field.value).toBe('3');
    reader.persistForBackground();
    field.focus();
    input(field, '2');
    root.scrollTop = 1440;
    root.dispatchEvent(new Event('scroll'));
    vi.advanceTimersByTime(80);
    expect(field.value).toBe('2');
    expect(noteReadPos).toHaveBeenLastCalledWith('fixture', 4, 4, expect.any(Object));
    key(field, 'Escape');
    expect(field.value).toBe('4');
    expect(root.scrollTop).toBe(1440);
  });

  it('页签随键盘切换，超长文档仅建立有限缩略图，关闭时归还焦点并同步状态', () => {
    vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} });
    const { nav } = readerWithPages(MAX_THUMBS + 1);
    nav.click();
    const first = get('[data-tab="outline"]');
    expect(document.activeElement).toBe(first);
    key(first, 'ArrowRight');
    expect(document.activeElement).toBe(get('[data-tab="thumbs"]'));
    expect(get('[data-tab="thumbs"]').getAttribute('aria-selected')).toBe('true');
    expect(document.querySelectorAll('.reader__nav-thumb')).toHaveLength(MAX_THUMBS);
    expect(get('.reader__nav-thumb[aria-current="page"]').dataset.page).toBe('1');
    expect(api.studyPageBitmap).not.toHaveBeenCalled();
    get('.reader__nav-close').click();
    expect(document.activeElement).toBe(nav);
    expect(nav.getAttribute('aria-expanded')).toBe('false');
    nav.click();
    const dialog = document.createElement('dialog');
    dialog.open = true;
    document.body.append(dialog);
    key(dialog, 'Escape');
    expect(nav.getAttribute('aria-expanded')).toBe('true');
    dialog.remove();
    key(get('[data-tab="thumbs"]'), 'Escape');
    expect(nav.getAttribute('aria-pressed')).toBe('false');
    expect(document.activeElement).toBe(nav);
  });
});
