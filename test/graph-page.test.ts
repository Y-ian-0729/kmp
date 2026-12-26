import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { GraphPage, type GraphNode } from '../src/app/pages/Graph';
import type { NetOptions } from '../src/app/pages/graph/net-render';
import { closeFloatCard } from '../src/app/components/floating-card';
import { openCardDetail } from '../src/app/components/CardDetail';
import { t } from '../src/app/locale';

vi.mock('@tauri-apps/api/core', async load => ({
  ...await load<typeof import('@tauri-apps/api/core')>(),
  invoke: vi.fn().mockResolvedValue({ desktop: true }),
}));
vi.mock('../src/app/log', () => ({ log: vi.fn() }));

// 只替换画布。点击仍走 GraphPage 注册的回调，详情、抽屉、键盘和确认框使用正式组件。
interface CanvasProbe {
  options: NetOptions;
  selected: number | null;
}
let canvas: CanvasProbe;
const centers: number[] = [];
vi.mock('../src/app/pages/graph/net-render', () => ({
  GraphNetwork: class {
    private probe: CanvasProbe;
    private similar = false;
    private labels = false;
    constructor(host: HTMLElement, options: CanvasProbe['options']) {
      const surface = document.createElement('canvas');
      surface.tabIndex = 0;
      host.append(surface);
      this.probe = { options, selected: null };
      canvas = this.probe;
    }
    focus(id: number | null, center = true) {
      this.probe.selected = id;
      if (id !== null && center) centers.push(id);
    }
    setData() {}
    refreshLabels() {}
    unmount() {}
    isSimilarShown() { return this.similar; }
    toggleSimilar() { return this.similar = !this.similar; }
    toggleAllLabels() { return this.labels = !this.labels; }
    setSimilarEdges() { return 0; }
  },
}));

const nodes: GraphNode[] = ['A', 'B', '分类'].map((title, index) => ({
  id: index + 1, title, code: index === 2 ? '' : title,
  node_type: index === 2 ? 'category' : 'knowledge',
  card_kind: 'single', summary: '', parent_id: null, category_id: null,
  depth: 0, got: false, starred: false, path_label: '', created_at: 0,
  kind_tags: '', keywords: [], mastery: 'new',
}));
const rows = nodes.slice(0, 2).map(({ code, title }) => ({ code, title, path: code + '.md' }));
const detail = (path: string) => {
  const row = rows.find(card => card.path === path)!;
  return { name: row.code, path, frontmatter: { title: row.title, code: row.code }, body: '正文 ' + row.title };
};

let page: GraphPage;
let app: HTMLElement;
let root: HTMLElement;
let read: (path: string) => Promise<ReturnType<typeof detail>>;
let bridge: () => Promise<{ id: number; code: string; title: string }>;
const tick = () => new Promise(resolve => setTimeout(resolve, 0));

async function mount(initialCode: string | null = null) {
  history.replaceState(null, '', '#/graph' + (initialCode ? '?focus=' + initialCode : ''));
  page = new GraphPage(root, initialCode);
  await tick();
  expect(root.querySelector('canvas')).toBeTruthy();
}

async function pick(id: number) {
  canvas.options.onPick!(id);
  await tick();
}

async function clear() {
  expect(canvas.options.onClear).toBeTypeOf('function');
  canvas.options.onClear!();
  await tick();
}

async function close(selector: string, method: string) {
  const button = root.querySelector<HTMLButtonElement>(selector)!;
  if (method === 'Esc') {
    button.focus();
    button.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
  } else button.click();
  await tick();
}

function expectCard(path: string, id: number) {
  expect(app.querySelectorAll('.detail-panel')).toHaveLength(1);
  expect(app.querySelector<HTMLElement>('.detail-panel')?.dataset.path).toBe(path);
  expect(canvas.selected).toBe(id);
}

function expectNoError() {
  expect(document.querySelector('.kmp-modal-mask, .kmp-toast.is-err, .cardlist-error, .vault-graph__toast[data-state="error"]')).toBeNull();
}

beforeEach(() => {
  centers.length = 0;
  app = document.createElement('main');
  app.id = 'app-content';
  root = document.createElement('div');
  root.className = 'page page-vault';
  root.dataset.module = 'graph';
  app.append(root);
  document.body.append(app);
  read = async path => detail(path);
  bridge = async () => ({ id: 40, code: 'A', title: 'A' });
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'bridge_card_info') return bridge();
    if (command === 'graph_get') return { nodes: structuredClone(nodes), edges: [] };
    if (command === 'list_card_codes') return rows.map(r => r.code);
    if (command === 'list_cards') return rows;
    if (command === 'get_card') return read((args as { cardPath: string }).cardPath);
    if (command === 'graph_node_body') return '正文';
    if (command === 'study_card_children') return [];
    if (command === 'study_card_source') return null;
    return null;
  });
});

afterEach(() => {
  // 失败用例也要关掉全局监听，避免残留的确认框吞掉下一个用例的 Esc。
  document.querySelectorAll<HTMLElement>('.kmp-modal-mask').forEach(mask =>
    mask.dispatchEvent(new Event('pointerdown', { bubbles: true })));
  closeFloatCard(app);
  page.unmount();
  document.body.replaceChildren();
  vi.clearAllMocks();
});

describe('图谱选中与卡片详情', () => {
  it('图谱加载失败可直接重试，重试中按钮防重复，成功后清除错误', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      vi.mocked(invoke).mockRejectedValueOnce(new Error('IO'));
      page = new GraphPage(root);
      await tick();
      const [labels, , refresh] = root.querySelectorAll<HTMLButtonElement>('.vault-graph__refresh');
      expect(labels.disabled).toBe(true);
      expect(root.querySelector('.vault-graph__toast')?.getAttribute('data-state')).toBe('error');
      root.querySelector<HTMLButtonElement>('.vault-graph__retry')!.click();
      expect(refresh.getAttribute('aria-busy')).toBe('true');
      refresh.click();
      await tick();
      expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'graph_get')).toHaveLength(2);
      expect(labels.disabled).toBe(false);
      expect(root.querySelector<HTMLDivElement>('.vault-graph__toast')?.hidden).toBe(true);
      expect(root.querySelector('canvas')).toBeTruthy();
    } finally {
      log.mockRestore();
    }
  });

  it('快速开关相似线时，过期的模型状态不覆盖新选择，刷新保留两个开关', async () => {
    await mount();
    const [labels, similar, refresh] = root.querySelectorAll<HTMLButtonElement>('.vault-graph__refresh');
    let finish!: () => void;
    vi.mocked(invoke)
      .mockImplementationOnce(async () => new Promise(done => { finish = () => done({ ready: false }); }))
      .mockResolvedValueOnce({ ready: true, uncovered: 0 })
      .mockResolvedValueOnce({ total: 0, added: 0, elapsed_ms: 1 });
    labels.click();
    similar.click();
    expect(similar.getAttribute('aria-busy')).toBe('true');
    similar.click();
    expect(similar.getAttribute('aria-pressed')).toBe('false');
    similar.click();
    await tick();
    finish();
    await tick();
    expect(similar.getAttribute('aria-pressed')).toBe('true');
    expect(similar.hasAttribute('aria-busy')).toBe(false);
    expect(root.querySelector('.vault-graph__toast[data-state="error"]')).toBeNull();
    refresh.click();
    await tick();
    expect(labels.getAttribute('aria-pressed')).toBe('true');
    expect(similar.getAttribute('aria-pressed')).toBe('true');
  });

  it('正文加载失败后重试保留标题草稿，Ctrl+S 只提交完整内容', async () => {
    await mount();
    await pick(1);
    vi.mocked(invoke).mockRejectedValueOnce(new Error('IO'));
    root.querySelector<HTMLButtonElement>('.vault-graph__card-tool:last-child')!.click();
    await tick();
    const title = root.querySelector<HTMLInputElement>('#graph-drawer-title')!;
    const save = root.querySelector<HTMLButtonElement>('.vault-graph__save')!;
    const body = root.querySelector<HTMLTextAreaElement>('#graph-drawer-body')!;
    title.value = '保留修改';
    expect(save.disabled).toBe(true);
    expect(body.disabled).toBe(true);
    root.querySelector<HTMLButtonElement>('.vault-graph__retry')!.click();
    await tick();
    expect(body.value).toBe('正文');
    expect(title.value).toBe('保留修改');
    body.dispatchEvent(new KeyboardEvent('keydown', { key: 's', ctrlKey: true, bubbles: true }));
    await tick();
    expect(invoke).toHaveBeenCalledWith('graph_save_body', { id: 1, title: '保留修改', bodyMd: '正文' });
    expect(root.querySelector('.vault-graph__drawer')).toBeNull();
    expect(document.activeElement).toBe(root.querySelector('canvas'));
  });

  it('修改过关系权重后，可以重新提交旧值', async () => {
    const edge = { src: 1, dst: 2, origin: 'explicit', rel_type: 'related', weight: 1 };
    vi.mocked(invoke).mockResolvedValueOnce({ nodes: structuredClone(nodes), edges: [edge] });
    await mount();
    await pick(1);
    root.querySelector<HTMLButtonElement>('.vault-graph__card-tool:last-child')!.click();
    await tick();
    const weight = root.querySelector<HTMLInputElement>('.kmp-rel__weight')!;
    for (const value of ['2', '1', '1']) {
      weight.focus();
      weight.value = value;
      weight.blur();
      await tick();
    }
    expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'edge_update_weight')).toEqual([
      ['edge_update_weight', { src: 1, dst: 2, relType: 'related', weight: 2 }],
      ['edge_update_weight', { src: 1, dst: 2, relType: 'related', weight: 1 }],
    ]);
  });

  it('重复点重新绘制只问一次，切页后不弹出过期确认', async () => {
    await mount();
    let finish!: () => void;
    vi.mocked(invoke).mockImplementationOnce(async () =>
      new Promise(done => { finish = () => done({ placed: 2, pending: 0 }); }));
    const redraw = root.querySelector<HTMLButtonElement>('.vault-graph__refresh[aria-haspopup="dialog"]')!;
    redraw.click();
    redraw.click();
    expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'domain_tree_status')).toHaveLength(1);
    page.unmount();
    finish();
    await tick();
    expect(document.querySelector('.kmp-modal-mask')).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith('domain_tree_rebuild');
  });

  it('核对磁盘仅取编号，缺失的卡片会隐藏，分类保留', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({ nodes, edges: [] }).mockResolvedValueOnce(['A', 'A']);
    await mount('B');
    expect(invoke).toHaveBeenCalledWith('list_card_codes');
    expect(invoke).not.toHaveBeenCalledWith('list_cards', expect.anything());
    expect(canvas.selected).toBeNull();
    expect(root.querySelector<HTMLElement>('.vault-graph__ghost')?.hidden).toBe(false);
    await pick(3);
    expect(canvas.selected).toBe(3);
  });

  it('磁盘核对失败时保留原图', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({ nodes, edges: [] }).mockRejectedValueOnce(new Error('IO'));
    await mount('B');
    expect(canvas.selected).toBe(2);
    expect(root.querySelector<HTMLElement>('.vault-graph__ghost')?.hidden).toBe(true);
  });

  it.each(['关闭按钮', 'Esc'])('%s 关闭详情后取消高亮，同一节点可再次打开', async method => {
    await mount();
    await pick(1);
    expectCard('A.md', 1);
    await close('.detail-panel__close', method);
    expect(app.querySelector('.detail-panel')).toBeNull();
    expect(canvas.selected).toBeNull();
    await pick(1);
    expectCard('A.md', 1);
  });

  it.each(['关闭按钮', 'Esc'])('%s 关闭分类抽屉后取消高亮', async method => {
    await mount();
    await pick(3);
    expect(canvas.selected).toBe(3);
    expect(root.querySelector('.vault-graph__drawer')).toBeTruthy();
    await close('.vault-graph__drawer-close', method);
    expect(root.querySelector('.vault-graph__drawer')).toBeNull();
    expect(canvas.selected).toBeNull();
  });

  it('详情切到关系抽屉保留当前高亮，关抽屉才清除', async () => {
    await mount();
    await pick(1);
    const meta = Array.from(root.querySelectorAll('button')).find(button =>
      button.textContent === t('graph.openCardPanel.11'));
    expect(meta).toBeTruthy();
    meta!.click();
    await tick();
    expect(root.querySelector('.detail-panel')).toBeNull();
    expect(root.querySelector('.vault-graph__drawer')).toBeTruthy();
    expect(canvas.selected).toBe(1);
    await close('.vault-graph__drawer-close', 'Esc');
    expect(canvas.selected).toBeNull();
  });

  it('已经打开 A 再点 B，关闭旧详情不会清掉 B 的高亮', async () => {
    await mount();
    await pick(1);
    expectCard('A.md', 1);
    await pick(2);
    expectCard('B.md', 2);
    expectNoError();
  });

  it('从全局搜索打开 A，再点图谱节点 B，页面只留一张详情', async () => {
    await mount();
    await openCardDetail(app, 'A.md', 'A');
    expectCard('A.md', 1);
    await pick(2);
    expectCard('B.md', 2);
    expectNoError();
  });

  it('点空白取消选中', async () => {
    await mount();
    await pick(1);
    expectCard('A.md', 1);
    await clear();
    expect(canvas.selected).toBeNull();
    expect(root.querySelector('.detail-panel')).toBeNull();
  });

  it('在图谱中定位保留原画布，Esc 取消高亮', async () => {
    await mount();
    const original = canvas;
    await pick(1);
    const locate = Array.from(root.querySelectorAll('button')).find(button =>
      button.textContent === t('cardsUI.graph'));
    expect(locate).toBeTruthy();
    locate!.click();
    await tick();
    expect(canvas).toBe(original);
    expect(root.querySelector('.detail-panel')).toBeNull();
    expect(centers).toEqual([1]);
    expect(canvas.selected).toBe(1);
    expect(location.hash).toBe('#/graph');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await tick();
    expect(canvas.selected).toBeNull();
  });

  it('从关系面板点空白或切卡，先确认修改，继续编辑保留高亮，保存时不重排', async () => {
    await mount();
    const original = canvas;
    await pick(1);
    root.querySelector<HTMLButtonElement>('.vault-graph__card-tool:last-child')!.click();
    await tick();
    const input = root.querySelector<HTMLInputElement>('#graph-drawer-title')!;
    input.value = '已修改';
    await clear();
    document.querySelector<HTMLButtonElement>('.card-confirm .is-primary')!.click();
    await tick();
    expect(canvas.selected).toBe(1);
    expect(input.isConnected).toBe(true);
    expect(input.value).toBe('已修改');
    await pick(2);
    const save = Array.from(document.querySelectorAll<HTMLButtonElement>('.card-confirm button'))
      .find(button => button.textContent === t('cardsUI.saveLeave'));
    save!.click();
    await tick();
    expect(vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'graph_save_body')).toEqual([
      ['graph_save_body', { id: 1, title: '已修改', bodyMd: '正文' }],
    ]);
    expect(canvas).toBe(original);
    expect(input.isConnected).toBe(false);
    expectCard('B.md', 2);
    expectNoError();
  });

  it.each(['节点', '搜索'])('点桥卡线后改从%s打开 B，迟来的连线详情不能替换 B', async from => {
    await mount();
    let finish!: () => void;
    bridge = () => new Promise(resolve => {
      finish = () => resolve({ id: 40, code: 'A', title: 'A' });
    });
    canvas.options.onPickEdge!(40);
    await tick();
    if (from === '搜索') await openCardDetail(app, 'B.md', 'B');
    else await pick(2);
    finish();
    await tick();
    expectCard('B.md', 2);
    expectNoError();
  });

  it('点 A 后从搜索打开 B，取消中的 A 不提示丢失', async () => {
    await mount();
    const resolve: (() => void)[] = [];
    read = path => new Promise(done => resolve.push(() => done(detail(path))));
    await pick(1);
    const search = openCardDetail(app, 'B.md', 'B');
    await tick();
    resolve[0]();
    await tick();
    expectNoError();
    resolve[1]();
    await search;
    expectCard('B.md', 2);
    expectNoError();
  });

  it('从卡片定位到图谱后，点空白再刷新不会重新定位或高亮', async () => {
    await mount('A');
    expect(canvas.selected).toBe(1);
    expect(centers).toContain(1);
    await clear();
    expect(canvas.selected).toBeNull();
    centers.length = 0;
    const refresh = Array.from(document.querySelectorAll<HTMLButtonElement>('.vault-graph__refresh'))
      .find(button => button.title === t('graph.render.03'));
    expect(refresh).toBeTruthy();
    refresh!.click();
    await tick();
    expect(vi.mocked(invoke).mock.calls.filter(([command]) => command === 'graph_get')).toHaveLength(2);
    expect(root.querySelector('canvas')).toBeTruthy();
    expect(canvas.selected).toBeNull();
    expect(centers).toEqual([]);
  });

  it.each(['改点 B', '点空白'])('请求 A 后%s，迟到的 A 不夺回焦点，也不提示丢卡', async action => {
    await mount();
    let finish!: () => void;
    read = async path => path !== 'A.md' ? detail(path) :
      new Promise(resolve => { finish = () => resolve(detail(path)); });
    await pick(1);
    expect(finish).toBeTypeOf('function');
    if (action === '改点 B') await pick(2);
    else await clear();
    finish();
    await tick();
    if (action === '改点 B') expectCard('B.md', 2);
    else {
      expect(app.querySelector('.detail-panel')).toBeNull();
      expect(canvas.selected).toBeNull();
    }
    expectNoError();
  });
});
