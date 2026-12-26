import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GraphEdge, GraphNode } from "../src/app/pages/Graph";
import { GraphNetwork } from "../src/app/pages/graph/net-render";
import { collide, separate, type EdgeLayout } from "../src/app/pages/graph/edge-layout";

type Point = { x: number; y: number };
type Dot = Point & { radius: number; alpha: number };
const bounds = new DOMRect(70, 45, 820, 580);
const blank = { x: 20, y: 20 };

// jsdom 不负责绘图。记录真实渲染器画出的圆与气泡，按画布变换还原屏幕位置。
// 所有交互都通过 DOM 事件触发，不访问 GraphNetwork 的私有字段。
function recordCanvas() {
  const dots: Dot[] = [];
  const labels: string[] = [];
  let frames = 0;
  let transform = { x: 0, y: 0, scale: 1 };
  const stack: (typeof transform)[] = [];
  const ctx = {
    globalAlpha: 1,
    clearRect() { frames++; dots.length = 0; labels.length = 0; },
    save() { stack.push({ ...transform }); },
    restore() { transform = stack.pop()!; },
    setTransform(a: number, _b: number, _c: number, _d: number, x: number, y: number) {
      transform = { scale: a, x, y };
    },
    translate(x: number, y: number) {
      transform.x += x * transform.scale;
      transform.y += y * transform.scale;
    },
    scale(scale: number) { transform.scale *= scale; },
    arc(x: number, y: number, radius: number) {
      dots.push({
        x: transform.x + x * transform.scale,
        y: transform.y + y * transform.scale,
        radius: radius * transform.scale,
        alpha: this.globalAlpha,
      });
    },
    fillText(label: string) { labels.push(label); },
    measureText(text: string) { return { width: text.length * 10 }; },
    beginPath: vi.fn(), moveTo: vi.fn(), lineTo: vi.fn(), stroke: vi.fn(),
    setLineDash: vi.fn(), roundRect: vi.fn(), fill: vi.fn(), strokeText: vi.fn(),
  };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as unknown as CanvasRenderingContext2D);
  return { dots, labels, frames: () => frames };
}

function card(id: number): GraphNode {
  return {
    id, code: String(id), title: "节点" + id, summary: "", node_type: "knowledge", card_kind: "single",
    parent_id: null, category_id: null, depth: 0, got: false, starred: false, path_label: "",
    created_at: 0, kind_tags: "", keywords: [], mastery: "new",
  };
}

let host: HTMLDivElement;
let graph: GraphNetwork;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame"] });
  vi.stubGlobal("devicePixelRatio", 1);
  vi.stubGlobal("ResizeObserver", class {
    observe = vi.fn();
    disconnect = vi.fn();
  });
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(bounds);
  host = document.createElement("div");
  document.body.append(host);
});

afterEach(() => {
  graph?.unmount();
  host.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(origin: "keyword" | "bridge" | "similar" | "single" = "keyword") {
  const { dots, labels, frames } = recordCanvas();
  const actions = { onPick: vi.fn(), onPickEdge: vi.fn(), onPickSimilar: vi.fn(), onClear: vi.fn() };
  graph = new GraphNetwork(host, actions);
  const canvas = host.querySelector("canvas")!;
  const overlay = document.createElement("div");
  host.append(overlay);
  const edge: GraphEdge = {
    src: 1, dst: 2, rel_type: "related", origin, shared_words: ["共享词"],
    weight: origin === "bridge" ? 37 : origin === "similar" ? 0.8 : 1,
  };
  if (origin === "single") graph.setData([card(1)], []);
  else graph.setData([card(1), card(2)], [edge]);
  if (origin === "bridge" || origin === "similar") graph.toggleSimilar();
  const flush = () => vi.advanceTimersByTime(48);
  flush();
  const a = dots[0];
  const b = dots[1] ?? a;
  const mid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
  const coords = (p: Point) => ({
    clientX: Math.round(p.x + bounds.left),
    clientY: Math.round(p.y + bounds.top),
  });
  const pressed = new Set<number>();
  function pointer(type: string, p: Point, id = 1, target: Element = canvas) {
    if (type === "pointerdown") pressed.add(id);
    if (type === "pointerup" || type === "pointercancel") pressed.delete(id);
    target.dispatchEvent(new PointerEvent(type, {
      ...coords(p), pointerId: id, pointerType: id === 1 ? "mouse" : "touch",
      button: 0, buttons: pressed.has(id) ? 1 : 0, bubbles: type !== "pointerleave", cancelable: true,
    }));
  }
  function click(p: Point) {
    pointer("pointerdown", p);
    pointer("pointerup", p);
    flush();
  }
  function wheel(p: Point, deltaY: number) {
    canvas.dispatchEvent(new WheelEvent("wheel", { ...coords(p), deltaY, bubbles: true, cancelable: true }));
    flush();
  }
  function expectNoAction() {
    for (const handler of Object.values(actions)) expect(handler).not.toHaveBeenCalled();
  }
  return { dots, labels, frames, ...actions, a, b, mid, pointer, click, wheel, flush, overlay, expectNoAction };
}

describe("图谱避让", () => {
  it("网格筛选与直接枚举在跨格移动、同坐标及负坐标下产生相同的布局", () => {
    const small = Array.from({ length: 511 }, (_, i) => ({
      x: (i * 367) % 817 - 460, y: (i * 223) % 769 - 373, r: 8 + i % 17,
    }));
    small[70] = { ...small[31] };
    const large = [...structuredClone(small), { x: 1e6, y: 1e6, r: 8 }];
    const jiggle = () => 1e-7;
    for (const scale of [1, 0.32, 1.8]) {
      collide(small, 46, jiggle, scale);
      collide(large, 46, jiggle, scale);
      expect(large.slice(0, small.length)).toEqual(small);
    }
  });

  function largeGraph() {
    const jobs: TestWorker[] = [];
    class TestWorker {
      task!: EdgeLayout;
      onmessage!: Worker["onmessage"];
      terminate = vi.fn();
      postMessage(task: EdgeLayout) {
        this.task = structuredClone(task);
        jobs.push(this);
      }
      finish() {
        this.onmessage!.call(this as unknown as Worker, new MessageEvent("message", { data: separate(this.task) }));
      }
    }
    vi.stubGlobal("Worker", TestWorker);
    // 排除测试机负载对力导向同步预算的影响。
    vi.spyOn(performance, "now").mockReturnValue(0);
    const { dots, frames } = recordCanvas();
    graph = new GraphNetwork(host);
    const nodes = Array.from({ length: 54 }, (_, i) => card(i + 1));
    const edges = nodes.slice(1).map(({ id }) => ({
      src: Math.floor(id / 2), dst: id, rel_type: "related", origin: "keyword", weight: 1,
    }));
    const similar = { src: 2, dst: 4, rel_type: "related", origin: "similar", weight: 0.8 };
    graph.setData(nodes, [...edges, similar]);
    return { dots, jobs, frames, similar };
  }

  it("反复开关相似线复用位置，更新相似度不重算，替换端点使缓存失效", () => {
    const { dots, jobs, similar } = largeGraph();
    jobs[0].finish();
    const before = dots.slice();
    graph.toggleSimilar();
    jobs[1].finish();
    const shown = dots.slice();
    graph.setSimilarEdges([{ ...similar, weight: 0.7 }]);
    graph.toggleSimilar();
    expect(dots).toEqual(before);
    graph.toggleSimilar();
    expect(dots).toEqual(shown);
    expect(jobs).toHaveLength(2);
    graph.setSimilarEdges([{ ...similar, dst: 7 }]);
    graph.toggleSimilar();
    graph.toggleSimilar();
    expect(jobs).toHaveLength(3);
  });

  it("更新数据和切页后丢弃迟来的避让结果", () => {
    const { jobs, frames } = largeGraph();
    graph.toggleSimilar();
    expect(jobs[0].terminate).toHaveBeenCalled();
    graph.setData([card(99)], []);
    expect(jobs[1].terminate).toHaveBeenCalled();
    const current = frames();
    jobs[0].finish();
    expect(frames()).toBe(current);
    graph.unmount();
    jobs[1].finish();
    expect(frames()).toBe(current);
  });

  it("刷新相似线时排除反向桥卡、已删除节点及自环", () => {
    setup("bridge");
    const edge = { src: 2, dst: 1, origin: "similar", rel_type: "related", weight: 0.8 };
    expect(graph.setSimilarEdges([edge, { ...edge, dst: 2 }, { ...edge, dst: 3 }])).toBe(0);
    expect(graph.edgeMidpoints().map(e => e.cardId)).toEqual([37]);
  });
});

describe("图谱悬停与选中", () => {
  it("关键词线端点按节点处理，线中段仍可显示解释", () => {
    const { a, mid, dots, labels, pointer, click, flush, onPick } = setup();
    pointer("pointermove", mid);
    flush();
    expect(labels.join("")).toContain("共享词");
    pointer("pointermove", a);
    flush();
    expect(labels.join("")).not.toContain("共享词");
    expect(dots[0].radius).toBeGreaterThan(a.radius);
    click(a);
    expect(onPick.mock.calls).toEqual([[1]]);
  });

  it("移出画布后清掉连线提示", () => {
    const { mid, pointer, labels, flush } = setup();
    pointer("pointermove", mid);
    flush();
    expect(labels.join("")).toContain("共享词");
    pointer("pointerleave", { x: -1, y: 10 });
    flush();
    expect(labels.join("")).not.toContain("共享词");
  });

  it("移到盖在图上的详情窗时，鼠标不会再点亮下方的节点", () => {
    const { a, pointer, flush, dots, overlay } = setup("single");
    pointer("pointermove", a);
    flush();
    expect(dots[0].radius).toBeGreaterThan(a.radius);
    pointer("pointermove", a, 1, overlay);
    flush();
    expect(dots[0].radius).toBeCloseTo(a.radius);
  });

  it("临时悬停结束后恢复已经选中的节点", () => {
    const { a, b, dots, pointer, flush } = setup();
    graph.focus(2, false);
    const selected = dots[1].radius;
    expect(selected).toBeGreaterThan(b.radius);
    pointer("pointermove", a);
    flush();
    expect(dots[0].radius).toBeGreaterThan(a.radius);
    expect(dots[1].radius).toBeCloseTo(b.radius);
    pointer("pointermove", blank);
    flush();
    expect(dots[0].radius).toBeCloseTo(a.radius);
    expect(dots[1].radius).toBeCloseTo(selected);
  });

  it("选中节点后仍可查看连线提示，查看提示不改变节点位置或选中状态", () => {
    const { mid, dots, pointer, flush, labels } = setup();
    graph.focus(1, false);
    const before = dots.slice();
    pointer("pointermove", mid);
    flush();
    expect(labels.join("")).toContain("共享词");
    expect(dots).toEqual(before);
  });

  it("关闭相似连线时气泡立即消失，原处不再触发连线操作", () => {
    const { mid, pointer, labels, click, onPickSimilar } = setup("similar");
    pointer("pointermove", mid);
    expect(labels.join("")).toContain("0.80");
    expect(graph.toggleSimilar()).toBe(false);
    expect(labels.join("")).not.toContain("0.80");
    click(mid);
    expect(onPickSimilar).not.toHaveBeenCalled();
  });

  it("更新标题时保留缩放和节点位置", () => {
    const { a, wheel, dots, labels } = setup();
    wheel(a, 290);
    graph.toggleAllLabels();
    const before = dots.slice();
    graph.refreshLabels(1, "新标题");
    expect(labels).toContain("新标题");
    expect(labels).not.toContain("节点1");
    expect(dots).toEqual(before);
  });

  it("已消失的节点不能把整张图变暗", () => {
    const { dots } = setup();
    graph.focus(777, false);
    expect(dots.map((d) => d.alpha)).toEqual([1, 1]);
  });

  it("点空白处只通知清除选中状态", () => {
    const { a, dots, click, onClear, onPick, onPickEdge } = setup();
    graph.focus(1, false);
    click(blank);
    expect(dots[0].radius).toBeCloseTo(a.radius);
    expect(onClear).toHaveBeenCalledTimes(1);
    expect(onPick).not.toHaveBeenCalled();
    expect(onPickEdge).not.toHaveBeenCalled();
  });
});

describe("图谱缩放和手势", () => {
  it("方向键预览相邻节点，Enter 只打开一次，Tab 离开后恢复原来的选中态", () => {
    const { a, b, dots, onPick } = setup();
    const canvas = host.querySelector("canvas")!;
    expect(canvas.tabIndex).toBe(0);
    canvas.focus();
    graph.focus(1, false);
    canvas.dispatchEvent(new KeyboardEvent("keydown", { key: a.x < b.x ? "ArrowRight" : "ArrowLeft" }));
    expect(dots[1].radius).toBeGreaterThan(b.radius);
    expect(host.querySelector('[role="status"]')?.textContent).toBe("节点2");
    expect(onPick).not.toHaveBeenCalled();
    canvas.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    canvas.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", repeat: true }));
    expect(onPick.mock.calls).toEqual([[2]]);
    canvas.blur();
    expect(dots[0].radius).toBeGreaterThan(a.radius);
    expect(dots[1].radius).toBeCloseTo(b.radius);
  });

  it("键盘缩放以高亮节点为中心，按 0 恢复全景，不抢浏览器快捷键", () => {
    const { dots, flush } = setup();
    const canvas = host.querySelector("canvas")!;
    graph.focus(1, false);
    const before = dots.slice();
    const key = (key: string, ctrlKey = false) => canvas.dispatchEvent(new KeyboardEvent("keydown", {
      key, ctrlKey, cancelable: true,
    }));
    expect(key("+", true)).toBe(true);
    expect(key("+")).toBe(false);
    flush();
    expect(dots[0].x).toBeCloseTo(before[0].x);
    expect(dots[0].y).toBeCloseTo(before[0].y);
    expect(dots[1].radius).toBeGreaterThan(before[1].radius);
    expect(host.querySelector<HTMLElement>(".kmp-net__zoom")?.hidden).toBe(false);
    key("0");
    expect(dots).toEqual(before);
    graph.clear();
    expect(canvas.tabIndex).toBe(-1);
    expect(host.querySelector<HTMLElement>(".kmp-net__zoom")?.hidden).toBe(true);
  });

  it("同一帧内多次平移只绘制一次，累计完整位移，静止后不空转", () => {
    const { a, dots, pointer, frames, flush } = setup("single");
    const count = frames();
    pointer("pointerdown", blank);
    for (let step = 1; step <= 10; step++) pointer("pointermove", { x: blank.x + step * 6, y: blank.y });
    pointer("pointerup", { x: blank.x + 60, y: blank.y });
    flush();
    expect(frames() - count).toBe(1);
    expect(dots[0].x).toBeCloseTo(a.x + 60);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("缩到最小时，距小圆点 30 像素的空白不能选中节点", () => {
    const { a, dots, wheel, click, onPick } = setup("single");
    wheel(a, 5000);
    expect(dots[0].radius).toBeLessThan(5);
    click({ x: dots[0].x + 30, y: dots[0].y });
    expect(onPick).not.toHaveBeenCalled();
  });

  it("放到最大时，点在可见圆内的边缘仍能选中", () => {
    const { a, dots, wheel, click, onPick } = setup("single");
    wheel(a, -5000);
    const node = dots[0];
    expect(node.radius).toBeGreaterThan(15);
    click({ x: node.x + node.radius - 1, y: node.y });
    expect(onPick.mock.calls).toEqual([[1]]);
  });

  it("滚轮缩放不留下原位置的连线气泡", () => {
    const { pointer, mid, labels, flush, wheel } = setup();
    pointer("pointermove", mid);
    flush();
    expect(labels.join("")).toContain("共享词");
    wheel(blank, -900);
    expect(labels.join("")).not.toContain("共享词");
  });

  it("按下后滚轮缩放，松手不再触发点击", () => {
    const { a, pointer, wheel, expectNoAction } = setup();
    pointer("pointerdown", a);
    wheel(a, -300);
    pointer("pointerup", a);
    expectNoAction();
  });

  it("轻点节点打开一次，不重新启动布局计算", () => {
    const { a, dots, pointer, flush, onPick } = setup();
    const centers = () => dots.map(({ x, y }) => [x, y]);
    const before = centers();
    pointer("pointerdown", a);
    pointer("pointermove", { x: a.x + 1, y: a.y });
    pointer("pointerup", a);
    flush();
    expect(onPick.mock.calls).toEqual([[1]]);
    expect(centers()).toEqual(before);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("拖动节点能改变它的位置，松开不打开卡片", () => {
    const { a, dots, pointer, flush, expectNoAction } = setup();
    const end = { x: a.x + 50, y: a.y + 30 };
    pointer("pointerdown", a);
    pointer("pointermove", end);
    flush();
    expect(Math.hypot(dots[0].x - a.x, dots[0].y - a.y)).toBeGreaterThan(20);
    pointer("pointerup", end);
    expectNoAction();
  });

  it("平移空白区域不会取消选中或打开卡片", () => {
    const { pointer, expectNoAction } = setup();
    graph.focus(1, false);
    const end = { x: blank.x + 60, y: blank.y };
    pointer("pointerdown", blank);
    pointer("pointermove", end);
    pointer("pointerup", end);
    expectNoAction();
  });

  it("没有收到中间移动事件时也按松手距离区分拖动和点击", () => {
    const { pointer, a, expectNoAction } = setup();
    pointer("pointerdown", a);
    pointer("pointerup", { x: a.x + 40, y: a.y });
    expectNoAction();
  });

  it("轻触时手指移动几个像素仍能正常打开", () => {
    const { a, pointer, onPick } = setup();
    const near = { x: a.x + 5, y: a.y };
    pointer("pointerdown", a, 2);
    pointer("pointermove", near, 2);
    pointer("pointerup", near, 2);
    expect(onPick.mock.calls).toEqual([[1]]);
  });

  it.each(["pointercancel", "lostpointercapture"])("收到 %s 后不再打开刚按下的节点", (event) => {
    const { a, pointer, expectNoAction } = setup();
    pointer("pointerdown", a, 2);
    pointer(event, a, 2);
    pointer("pointerup", a, 2);
    expectNoAction();
  });

  it("双指张开可以放大图谱，松开两指不会打开节点", () => {
    const { a, dots, pointer, flush, expectNoAction } = setup("single");
    const end = { x: a.x + 180, y: a.y };
    pointer("pointerdown", a, 2);
    pointer("pointerdown", { x: a.x + 80, y: a.y }, 3);
    pointer("pointermove", end, 3);
    pointer("pointerup", a, 2);
    pointer("pointerup", end, 3);
    flush();
    expect(dots[0].radius).toBeGreaterThan(a.radius);
    expectNoAction();
  });

  it.each(["bridge", "similar"] as const)("双指按在 %s 连线上再松开，不误判为点线", (kind) => {
    const { mid, pointer, expectNoAction, click, onPickEdge, onPickSimilar } = setup(kind);
    pointer("pointerdown", mid, 2);
    pointer("pointerdown", blank, 3);
    pointer("pointerup", blank, 3);
    pointer("pointerup", mid, 2);
    expectNoAction();
    // 松指后应恢复可点。确保测试选中的确实是那条线。
    click(mid);
    if (kind === "bridge") expect(onPickEdge.mock.calls).toEqual([[37]]);
    else expect(onPickSimilar.mock.calls).toEqual([[1, 2, 0.8]]);
  });

  it("正常点桥卡线能打开原卡，陌生指针松开不触发第二次操作", () => {
    const { mid, click, pointer, onPickEdge, onClear } = setup("bridge");
    click(mid);
    pointer("pointerup", blank, 8);
    expect(onPickEdge.mock.calls).toEqual([[37]]);
    expect(onClear).not.toHaveBeenCalled();
  });

  it("窗口失焦会取消按下状态，回来后可再次正常点击", () => {
    const { a, pointer, click, onPick, expectNoAction } = setup();
    pointer("pointerdown", a);
    window.dispatchEvent(new Event("blur"));
    pointer("pointerup", a);
    expectNoAction();
    click(a);
    expect(onPick.mock.calls).toEqual([[1]]);
  });

  it("按住节点时更新数据，迟到的松手事件不能打开已移除的卡片", () => {
    const { a, dots, pointer, expectNoAction } = setup();
    graph.focus(1, false);
    pointer("pointerdown", a);
    graph.setData([card(7)], []);
    pointer("pointerup", a);
    expect(dots.map((d) => d.alpha)).toEqual([1]);
    expectNoAction();
  });
});
