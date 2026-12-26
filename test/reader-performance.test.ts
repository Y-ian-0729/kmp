import { afterEach, describe, expect, it, vi } from 'vitest';
import { AnnotStore, piecesFor } from '../src/app/study/annot/annot-store';
import { InkLayer } from '../src/app/study/annot/ink-layer';
import { OverlayLayer } from '../src/app/study/annot/overlay';
import { firstPageAt, LazyPages } from '../src/app/study/render/lazy';
import { newPage, paginateInto } from '../src/app/study/render/paged';
import { geometryOf, ProductLazy } from '../src/app/study/render/products';

const ipc = vi.hoisted(() => ({
  studyAnnotLoad: vi.fn(), studyAnnotSave: vi.fn(),
  studyProductsImage: vi.fn(), studyProductsPage: vi.fn(),
}));
vi.mock('../src/app/study/ipc', () => ipc);
vi.mock('../src/app/study/render/index', () => ({}));
vi.mock('../src/app/study/render/flow', () => ({}));

afterEach(() => {
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
});

describe('长文档分页', () => {
  it('混合页高和页间距下与逐页查找一致，末页定位最多读 11 个页盒', () => {
    let reads = 0;
    const pages = Array.from({ length: 1024 }, (_, i) => {
      const el = document.createElement('div');
      const rect = new DOMRect(0, i * 1000, 600, 700 + i % 200);
      el.getBoundingClientRect = () => { reads++; return rect; };
      return el;
    });
    for (const y of [-1, 0, 700, 701, 1000, 1701, 499070, 1023100, 1024000]) {
      const index = pages.findIndex(p => p.getBoundingClientRect().bottom >= y);
      reads = 0;
      expect(firstPageAt(pages, y)).toBe(index < 0 ? pages.length : index);
      expect(reads).toBeLessThanOrEqual(11);
    }
    expect(firstPageAt([], 0)).toBe(0);
  });

  it('缩放时仅主动画与视口相交的页，包含边界', async () => {
    vi.stubGlobal('IntersectionObserver', class {
      observe() {} unobserve() {} disconnect() {}
    });
    const bitmapOf = vi.fn().mockResolvedValue(null);
    const lazy = new LazyPages(document.body, {
      pages: 100, availWidth: 600, aspectOf: () => 1, bitmapOf, marginScreens: 0,
    });
    vi.spyOn(document.documentElement, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 600, 620));
    lazy.pages.forEach((p, i) => {
      p.getBoundingClientRect = () => new DOMRect(0, (i - 70) * 620, 600, 600);
    });
    lazy.start(false);
    lazy.relayout(600);
    await lazy.firstPaint;
    expect(bitmapOf.mock.calls).toEqual([[71], [72]]);
    lazy.dispose();
  });

  it('跨页后保留顺序，空文档保留一页', () => {
    const flow = document.createElement('div');
    flow.innerHTML = '<img alt="1"><img alt="2"><img alt="3"><img alt="4"><img alt="5">';
    vi.spyOn(Element.prototype, 'scrollHeight', 'get').mockImplementation(function(this: Element) {
      return this.childElementCount * 100;
    });
    vi.spyOn(Element.prototype, 'clientHeight', 'get').mockReturnValue(200);
    const host = document.body;
    const geo = geometryOf(640);
    const { pageEls } = paginateInto(host, flow, geo, 'test');
    expect(pageEls.map(p => [...p.querySelectorAll('img')].map(i => i.alt))).toEqual([['1','2'], ['3','4'], ['5']]);
    expect(paginateInto(host, document.createElement('div'), geo, 'test').pages).toBe(1);
  });

  it('成品页并发补同一张图只取一次，卸载后停止写 DOM', async () => {
    const geo = geometryOf(640);
    const pages = [1, 2, 3].map(i => newPage(geo, i, 'test').el);
    document.body.append(...pages);
    const lazy = new ProductLazy(document.body, 'test', 3, geo, 'test', pages);
    ipc.studyProductsPage.mockResolvedValue('<img data-kmp-img="bg.png">');
    let finish!: (s: string) => void;
    ipc.studyProductsImage.mockImplementation(() => new Promise<string>(resolve => finish = resolve));
    await Promise.all([lazy.paint(1), lazy.paint(2), lazy.paint(2)]);
    expect(lazy.painted).toBe(2);
    expect(ipc.studyProductsImage).toHaveBeenCalledTimes(1);
    finish('aA==');
    await vi.waitFor(() => expect(pages[1].querySelector('img')?.src).toBe('data:image/png;base64,aA=='));
    expect(pages[0].querySelector('img')?.src).toBe(pages[1].querySelector('img')?.src);
    ipc.studyProductsPage.mockResolvedValue('<img data-kmp-img="other.jpg">');
    await lazy.paint(3);
    lazy.dispose();
    finish('aA==');
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(pages[2].querySelector('img')?.hasAttribute('src')).toBe(false);
  });
});

describe('批注同步', () => {
  it('四个图层共享同页一次读取，显式重载后旧结果无法覆盖新批注', async () => {
    const store = new AnnotStore('doc');
    let finish!: (raw: string) => void;
    ipc.studyAnnotLoad.mockImplementationOnce(() => new Promise<string>(resolve => finish = resolve));
    const layers = Array.from({ length: 4 }, () => store.load(1));
    expect(ipc.studyAnnotLoad).toHaveBeenCalledTimes(1);
    ipc.studyAnnotLoad.mockResolvedValue('{"page":1,"pins":[{"id":"new"}]}');
    const fresh = await store.reload(1);
    finish('{"page":1}');
    for (const layer of await Promise.all(layers)) expect(layer).toBe(fresh);
    expect(store.pins(1)).toEqual([{ id: 'new' }]);
    expect(ipc.studyAnnotLoad).toHaveBeenCalledTimes(2);
  });

  it('损坏页只读，重载成功后恢复写入和撤销', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    const store = new AnnotStore('doc');
    ipc.studyAnnotLoad.mockResolvedValueOnce('invalid').mockResolvedValue('{"page":3}');
    await store.load(3);
    await store.flush(3);
    expect(ipc.studyAnnotSave).not.toHaveBeenCalled();
    await store.reload(3);
    await store.addPin(3, { x: 0, y: 0, kind: 'dot', text: 'test' });
    expect(store.pins(3)).toHaveLength(1);
    expect(await store.undo()).toBe(true);
    expect(store.pins(3)).toEqual([]);
    expect(ipc.studyAnnotSave).toHaveBeenCalledTimes(2);
  });

  it('编辑只更新指定字段，拖动合并写入，删除和撤销保留其他图层', async () => {
    const store = new AnnotStore('doc');
    ipc.studyAnnotLoad.mockResolvedValue(JSON.stringify({
      page: 1, pins: [{ id: 'p', text: 'pin' }], images: [{ id: 'i', rot: 0, file: 'image' }],
      textboxes: [{ id: 't', text: 'old', w: .5 }],
    }));
    await store.updateTextbox(1, 't', { text: 'new', w: undefined }, { flush: false });
    await store.updateImage(1, 'i', { rot: 20 }, { flush: false });
    await store.updatePin(1, 'p', { text: 'note' }, { flush: false });
    expect(ipc.studyAnnotSave).not.toHaveBeenCalled();
    await store.flushNow(1);
    expect(ipc.studyAnnotSave).toHaveBeenCalledTimes(1);
    expect(await store.removePin(1, 'missing')).toBe(false);
    expect(store.canUndo()).toBe(false);
    expect(await store.removeImage(1, 'i')).toBe(true);
    expect(store.images(1)).toEqual([]);
    await store.undo();
    expect(store.images(1)[0]).toMatchObject({ file: 'image', rot: 20 });
    expect(store.textboxes(1)[0]).toMatchObject({ w: .5, text: 'new' });
    expect(store.pins(1)[0].text).toBe('note');
  });

  it('按段擦除保留两侧笔迹，压感与顶点对齐，完整保留时也不共享坐标', () => {
    const points: [number, number][] = [[0,0], [.25,0], [.5,0], [.75,0], [1,0]];
    const pressure = [.1,.2,.3,.4,.5];
    expect(piecesFor(points, pressure, .5, 0, .01)).toEqual([
      { points: points.slice(0, 2), pressures: [.1,.2] },
      { points: points.slice(3), pressures: [.4,.5] },
    ]);
    const [full] = piecesFor(points, pressure, 0, 1, .01);
    expect(full.points).toEqual(points);
    expect(full.points[0]).not.toBe(points[0]);
    expect(piecesFor(points, pressure, .5, 0, 2)).toEqual([]);
  });

  it('每帧只测量同一页一次，缩放后重新定位文本和固定尺寸钉点', () => {
    const layer = new OverlayLayer(document.body, document.body);
    const page = document.createElement('div');
    const r = vi.spyOn(page, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 20, 200, 400));
    const text = document.createElement('div');
    const pin = document.createElement('div');
    layer.attach(text, page, { x: .1, y: .2, w: .2, h: .1, yPx: rect => rect.width / 4 });
    layer.attach(pin, page, { x: .5, y: .5, w: 0, h: 0, anchor: 'center', fixedPx: 22 });
    r.mockClear().mockReturnValue(new DOMRect(10, -90, 400, 800));
    layer.syncNow();
    expect(r).toHaveBeenCalledTimes(1);
    expect(text.style.top).toBe('10px');
    expect(text.style.height).toBe('40px');
    expect(pin.style.top).toBe('299px');
    expect(pin.style.width).toBe('22px');
    r.mockReturnValue(new DOMRect());
    layer.syncNow();
    expect(pin.style.visibility).toBe('hidden');
    layer.destroy();
  });

  it('空白画布跳过清屏，采样只测量一次且提笔保留压力，撤销清除旧墨迹', async () => {
    const ctx = {
      clearRect: vi.fn(), setTransform: vi.fn(), save: vi.fn(), restore: vi.fn(), beginPath: vi.fn(),
      moveTo: vi.fn(), lineTo: vi.fn(), arc: vi.fn(), fill: vi.fn(), stroke: vi.fn(),
    };
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
    ipc.studyAnnotLoad.mockResolvedValue('{"page":1}');
    const store = new AnnotStore('doc');
    const page = document.createElement('div');
    const r = vi.spyOn(page, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 100, 100));
    const ink = new InkLayer(page, 1, store, { mode: 'pen' });
    await store.load(1);
    ink.resize();
    expect(ctx.clearRect).not.toHaveBeenCalled();
    const point = (x: number, pressure: number) => ({ clientX: x, clientY: 50, pressure });
    const fire = (type: string, x: number, pressure: number, samples: ReturnType<typeof point>[] = []) =>
      ink.canvasEl.dispatchEvent(Object.assign(new Event(type), {
        ...point(x, pressure), pointerId: 1, pointerType: 'pen', isPrimary: true, getCoalescedEvents: () => samples,
      }));
    fire('pointerdown', 10, .5);
    r.mockClear();
    fire('pointermove', 30, .6, [point(20, .4), point(30, .6)]);
    expect(r).toHaveBeenCalledTimes(1);
    fire('pointerup', 40, 0);
    await vi.waitFor(() => expect(store.strokes(1)).toHaveLength(1));
    expect(store.strokes(1)[0].pressures).toEqual([.5, .4, .6, .6]);
    await store.undo();
    ctx.clearRect.mockClear();
    ink.redraw();
    ink.redraw();
    expect(ctx.clearRect).toHaveBeenCalledTimes(1);
    ink.dispose();
  });
});
