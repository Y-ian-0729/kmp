import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { SearchBar } from "../src/app/components/SearchBar";

const bridge = vi.hoisted(() => ({ query: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: bridge.query }));
vi.mock("../src/app/components/card-lookup", () => ({ openCardDetail: bridge.open }));
vi.mock("../src/app/log", () => ({ log: vi.fn() }));

const search = new SearchBar();
let input: HTMLInputElement;
let dialog: HTMLDialogElement;
let results: HTMLElement;
function key(name: string, opts?: KeyboardEventInit) {
  const target = name === "k" ? window : input;
  target.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...opts }));
}
function type(text: string) {
  input.value = text;
  input.dispatchEvent(new Event("input"));
}
beforeAll(() => {
  search.mount(document.body);
  input = document.querySelector("input")!;
  results = document.getElementById("quick-options")!;
  dialog = document.querySelector("dialog")!;
  dialog.showModal = () => { dialog.open = true; input.focus(); };
  dialog.close = () => { dialog.open = false; input.blur(); };
});
beforeEach(() => {
  vi.useFakeTimers();
  search.setVisible(false);
  location.hash = "#/";
});
afterEach(() => {
  key("Escape");
  input.value = "";
  vi.clearAllMocks();
  vi.useRealTimers();
});

describe("快速查找", () => {
  it("Ctrl+K 打开，方向键选中页面，输入法确认不会误跳转", () => {
    key("k", { ctrlKey: true });
    expect(dialog.open).toBe(true);
    expect(document.activeElement).toBe(input);
    expect(results.querySelectorAll('[role="option"]')).toHaveLength(5);
    key("ArrowUp");
    expect(input.getAttribute("aria-activedescendant")).toBe("quick-option-4");
    key("Enter", { isComposing: true });
    expect(dialog.open).toBe(true);
    key("Enter");
    expect(location.hash).toBe("#/settings");
    expect(dialog.open).toBe(false);
  });

  it("只展示最新关键词对应的卡片，回车打开正确的文件", async () => {
    let done!: (value: unknown) => void;
    bridge.query.mockImplementationOnce(() => new Promise(resolve => { done = resolve; }));
    bridge.query.mockResolvedValueOnce({ hits: [{ file: "a.md", title: "新结果" }] });
    key("k", { ctrlKey: true });
    type("旧问题");
    await vi.advanceTimersByTimeAsync(250);
    type("新问题");
    await vi.advanceTimersByTimeAsync(250);
    done({ hits: [{ title: "旧结果" }] });
    await Promise.resolve();
    expect(results.textContent).toContain("新结果");
    expect(results.textContent).not.toContain("旧结果");
    key("Enter");
    expect(bridge.open).toHaveBeenCalledWith(document.body, "a.md", "新结果");
    expect(dialog.open).toBe(false);
  });

  it("图谱保留原搜索，跨页查找不覆盖图谱输入，关闭后取消待发请求", async () => {
    search.setVisible(true);
    key("k", { ctrlKey: true });
    expect(dialog.open).toBe(false);
    expect(document.activeElement).toBe(input);
    type("图谱关键词");
    search.setVisible(false);
    key("k", { ctrlKey: true });
    expect(input.value).toBe("");
    type("临时查找");
    key("Escape");
    search.setVisible(true);
    expect(input.value).toBe("图谱关键词");
    expect(results.hidden).toBe(true);
    await vi.advanceTimersByTimeAsync(500);
    expect(bridge.query).not.toHaveBeenCalled();
  });

  it("查询失败可原地重试，其他对话框弹出时不抢焦点", async () => {
    const modal = document.createElement("dialog");
    modal.open = true;
    document.body.append(modal);
    key("k", { ctrlKey: true });
    expect(dialog.open).toBe(false);
    modal.remove();
    key("k", { ctrlKey: true });
    bridge.query.mockRejectedValueOnce(new Error("busy")).mockResolvedValueOnce({ hits: [] });
    type("无匹配");
    await vi.advanceTimersByTimeAsync(250);
    results.querySelector("button")!.click();
    await vi.advanceTimersByTimeAsync(10);
    expect(bridge.query).toHaveBeenCalledTimes(2);
    expect(input.hasAttribute("aria-busy")).toBe(false);
    expect(results.querySelector("button")).toBeNull();
  });
});
