import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MainChat } from "../src/app/pages/MainChat";
import zh from "../src/app/i18n/zh-CN";
import en from "../src/app/i18n/en";
import ja from "../src/app/i18n/ja";
import ko from "../src/app/i18n/ko";
import th from "../src/app/i18n/th";
import de from "../src/app/i18n/de";
import es from "../src/app/i18n/es";
import fr from "../src/app/i18n/fr";

const bridge = vi.hoisted(() => ({
  invoke: vi.fn(async () => ({ desktop: true })),
  observeDrop: vi.fn(),
  events: new Map<string, (event: { payload: unknown }) => void>(),
  openSavedCard: vi.fn(),
  practiceRecall: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: bridge.invoke }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: bridge.observeDrop }),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (key: string, handler: (event: { payload: unknown }) => void) => {
    bridge.events.set(key, handler);
    return () => bridge.events.delete(key);
  },
}));
vi.mock("../src/app/learning", () => ({
  openSavedCard: bridge.openSavedCard,
  practiceRecall: bridge.practiceRecall,
}));

let root: HTMLDivElement;
let chat: MainChat;
let input: HTMLTextAreaElement;
let send: HTMLButtonElement;
let configured: boolean;
let save: () => Promise<unknown>;
const get = <T extends HTMLElement = HTMLButtonElement>(selector: string) => root.querySelector<T>(selector)!;
const asks = () => bridge.invoke.mock.calls.filter(([cmd]) => cmd === "mainchat_ask").map(([, p]) => p);
const emit = (type: string, payload: object) => bridge.events.get("mainchat-" + type)!({ payload });
const tick = async () => {
  // 首次提问同时注册事件并加载 Markdown，等两者完成再模拟后端推送。
  await vi.dynamicImportSettled();
  await new Promise((resolve) => setTimeout(resolve, 0));
};
function type(text: string) {
  input.value = text;
  input.dispatchEvent(new Event("input"));
}
async function ask(text: string) {
  type(text);
  send.click();
  await tick();
  return asks().at(-1);
}

beforeEach(async () => {
  configured = true;
  save = async () => ({ code: "ABC", reused: true });
  bridge.invoke.mockImplementation(async (cmd) => {
    if (cmd === "key_status") return { ok: true, judge_needs_key: true, judge_configured: configured };
    if (cmd === "get_settings") return { hotkey: "Alt+3", lasso_mode: "rect" };
    if (cmd === "platform_info") return { desktop: true };
    if (cmd === "mainchat_save_card") return save();
  });
  root = document.createElement("div");
  document.body.append(root);
  chat = new MainChat(root);
  input = get(".mainchat-input");
  send = get(".mainchat-send");
  await tick();
});

afterEach(() => {
  chat.unmount();
  root.remove();
  vi.clearAllMocks();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("主对话", () => {
  it("支持八种语言，文案键与参数一致", () => {
    const keys = (dict: object) => Object.keys(dict).filter((key) => key.startsWith("chatUI.")).sort();
    for (const dict of [zh, en, ja, ko, th, de, es, fr]) {
      expect(keys(dict)).toEqual(keys(zh));
      expect(dict["chatUI.capture"]).toContain("{key}");
      expect(dict["chatUI.capture"]).toContain("{mode}");
    }
  });

  it("空格不发送，例题不覆盖草稿，输入法回车不发送", async () => {
    expect(chat.hasSession()).toBe(false);
    expect(get(".mainchat-sub").textContent).toContain("Alt+3");
    type("   ");
    expect(send.disabled).toBe(true);
    const sample = get(".mainchat-sample");
    sample.click();
    expect(input.value).toBe(sample.textContent);
    type("手写草稿");
    sample.click();
    expect(input.value).toBe("手写草稿");
    get("dialog .mainchat-ghost").click();
    expect(input.value).toBe("手写草稿");
    sample.click();
    get("dialog .mainchat-save").click();
    expect(input.value).toBe(sample.textContent);
    for (const event of [{ isComposing: true }, { shiftKey: true }, { keyCode: 229 }]) {
      input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ...event }));
    }
    await tick();
    expect(asks()).toHaveLength(0);
    expect(chat.hasSession()).toBe(true);
  });

  it("配置页返回仅恢复输入，追加引用也不主动发送", async () => {
    configured = false;
    chat.resume();
    await tick();
    await ask("原问题");
    expect(get(".mainchat-keybanner").hidden).toBe(false);
    expect(input.value).toBe("原问题");
    configured = true;
    root.remove();
    document.body.append(root);
    chat.resume();
    chat.appendQuote("引用段落");
    await tick();
    expect(get(".mainchat-keybanner").hidden).toBe(true);
    expect(input.value).toBe("原问题\n\n引用段落");
    expect(asks()).toHaveLength(0);
  });

  it("首次发送后立即停止，不等待渲染库，不会在加载完成后偷偷发出", async () => {
    type("拦截首问");
    send.click();
    send.click();
    await tick();
    expect(asks()).toHaveLength(0);
    expect(get(".mainchat-retry")).not.toBeNull();
    get(".mainchat-retry").click();
    await tick();
    expect(asks()).toHaveLength(1);
    expect(asks()[0].question).toBe("拦截首问");
  });

  it("切到别页时继续生成，回到原页面有完整回答及未发草稿", async () => {
    const { round } = await ask("前一题");
    type("写了一半");
    root.remove();
    emit("chunk", { round, text: "第一句" });
    emit("done", { round, ok: true, answer: "第一句，第二句" });
    document.body.append(root);
    chat.resume();
    await tick();
    expect(get(".mainchat-text").textContent).toContain("第一句，第二句");
    expect(input.value).toBe("写了一半");
    expect(send.disabled).toBe(false);
    expect(asks()).toHaveLength(1);
  });

  it("双击只发送一次，停止保留已读部分，重试不会串入下一条草稿或旧事件", async () => {
    type("第一题");
    send.dispatchEvent(new MouseEvent("click", { detail: 1 }));
    send.dispatchEvent(new MouseEvent("click", { detail: 2 }));
    await tick();
    expect(asks()).toHaveLength(1);
    const { round } = asks()[0];
    emit("chunk", { round, text: "开头" });
    type("第二题草稿");
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    send.click();
    await tick();
    expect(bridge.invoke).toHaveBeenCalledWith("mainchat_cancel", { round });
    expect(get(".mainchat-text").textContent).toContain("开头");
    expect(get(".mainchat-quiz")).toBeNull();
    get(".mainchat-retry").click();
    await tick();
    expect(input.value).toBe("第二题草稿");
    const retry = asks()[1];
    expect(retry).toMatchObject({ question: "第一题", history: [] });
    expect(retry.round).not.toBe(round);
    emit("chunk", { round, text: "旧段落" });
    emit("note", { round, text: "旧备注" });
    emit("done", { round, ok: true, answer: "旧答案" });
    expect(root.textContent).not.toContain("旧");
    emit("done", { round: retry.round, ok: true, answer: "正确答案" });
    send.click();
    await tick();
    expect(asks()[2]).toMatchObject({
      question: "第二题草稿",
      history: [{ role: "user", content: "第一题" }, { role: "assistant", content: "正确答案" }],
    });
  });

  it("成功回答可单独复制代码，修改旧问题不会覆盖下一题草稿", async () => {
    const { round } = await ask("原问题");
    type("下一题");
    emit("done", { round, ok: true, answer: "这是示例\n\n```js\nhello()\n"+String.fromCharCode(96).repeat(3) });
    const copy = get(".mainchat-code .mainchat-copy");
    copy.click();
    await tick();
    expect(bridge.invoke).toHaveBeenCalledWith("copy_text", { text: expect.stringMatching(/^hello\(\)\s*$/) });
    get(".mainchat-question-edit").click();
    const edit = get<HTMLTextAreaElement>(".mainchat-edit-text");
    expect(edit.value).toBe("原问题");
    edit.value = "修订版";
    edit.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await tick();
    expect(asks()[1]).toMatchObject({ question: "修订版", history: [] });
    expect(input.value).toBe("下一题");
  });

  it("仅拖文件时显示放置区，不拦截拖选文字，移出后隐藏", async () => {
    const drag = (types: string[]) => {
      const e = new Event("dragover", { cancelable: true });
      Object.assign(e, { dataTransfer: { types } });
      root.dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect(drag(["text/plain"])).toBe(false);
    expect(get(".mainchat-drop").hidden).toBe(true);
    expect(drag(["Files"])).toBe(true);
    expect(get(".mainchat-drop").hidden).toBe(false);
    root.dispatchEvent(new MouseEvent("dragleave"));
    expect(get(".mainchat-drop").hidden).toBe(true);
    expect(asks()).toHaveLength(0);
  });

  it("失败后能独立修改原题，保留部分正文和当前输入", async () => {
    const { round } = await ask("原题");
    type("另一个问题");
    emit("chunk", { round, text: "只写了一半" });
    emit("done", { round, ok: false, reason: "中断" });
    expect(get(".mainchat-text").textContent).toContain("只写了一半");
    get(".mainchat-edit").click();
    const edit = get<HTMLTextAreaElement>(".mainchat-edit-text");
    expect(edit.value).toBe("原题");
    edit.value = "改过的问题";
    edit.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", isComposing: true }));
    expect(get("dialog")).not.toBeNull();
    edit.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await tick();
    expect(asks()[1].question).toBe("改过的问题");
    expect(input.value).toBe("另一个问题");
  });

  it("保存失败可单独重试，成功后打开准确的原卡，考考我使用该条答案", async () => {
    const { round } = await ask("问题");
    emit("done", { round, ok: true, answer: "解答", terms: ["词条"], cardDomain: "052" });
    const card = get(".mainchat-save");
    save = async () => { throw new Error("写入失败"); };
    card.click();
    card.click();
    expect(card.disabled).toBe(true);
    await tick();
    expect(get(".mainchat-save-feedback").textContent).toContain("写入失败");
    expect(card.disabled).toBe(false);
    save = async () => ({ code: "原编号", reused: true });
    card.click();
    await tick();
    card.click();
    get(".mainchat-quiz").click();
    await tick();
    expect(bridge.openSavedCard).toHaveBeenCalledWith("原编号");
    expect(bridge.practiceRecall).toHaveBeenCalledWith("问题", "解答");
    expect(bridge.invoke.mock.calls.filter(([cmd]) => cmd === "mainchat_save_card")).toHaveLength(2);
    expect(asks()).toHaveLength(1);
  });

  it("上滚阅读时不跟随流，主动回到最新后恢复跟随", async () => {
    const { round } = await ask("长问题");
    const thread = get<HTMLElement>(".mainchat-thread");
    Object.defineProperties(thread, { scrollHeight: { value: 1000 }, clientHeight: { value: 300 } });
    thread.scrollTop = 110;
    thread.dispatchEvent(new Event("scroll"));
    emit("chunk", { round, text: "新内容" });
    await new Promise(requestAnimationFrame);
    expect(thread.scrollTop).toBe(110);
    const latest = get(".mainchat-latest");
    expect(latest.hidden).toBe(false);
    latest.click();
    await new Promise(requestAnimationFrame);
    expect(thread.scrollTop).toBe(1000);
    expect(latest.hidden).toBe(true);
  });

  it("清空后隔离迟到的内容，也能清掉纯草稿", async () => {
    const { round } = await ask("第一题");
    function clear() {
      window.dispatchEvent(new Event("kmp-mainchat-clear"));
      get(".mainchat-danger").click();
    }
    clear();
    expect(chat.hasSession()).toBe(false);
    type("草稿");
    clear();
    expect(input.value).toBe("");
    await ask("第二题");
    emit("done", { round, ok: true, answer: "过期内容" });
    expect(root.textContent).not.toContain("过期内容");
    expect(asks()[1].history).toEqual([]);
  });

  it("原生拖放只接收图片，预览后才允许发送，切到别页不接收文件", async () => {
    vi.stubGlobal("__TAURI_INTERNALS__", {});
    vi.stubGlobal("Image", class {
      naturalWidth = 3;
      naturalHeight = 2;
      async decode() {}
    });
    const off = vi.fn();
    bridge.observeDrop.mockResolvedValue(off);
    const host = document.createElement("div");
    document.body.append(host);
    const other = new MainChat(host);
    try {
      await tick();
      const drop = bridge.observeDrop.mock.calls[0][0];
      const path = "D:\\example.PNG";
      drop({ payload: { type: "enter" } });
      expect(host.querySelector<HTMLElement>(".mainchat-drop")!.hidden).toBe(false);
      bridge.invoke.mockResolvedValueOnce(new Uint8Array([1,2,3]).buffer);
      drop({ payload: { type: "drop", paths: ["notes.txt", path] } });
      expect(bridge.invoke).toHaveBeenCalledWith("mainchat_drop_image", { path });
      await vi.waitFor(() => expect(host.querySelector(".mainchat img")).toBeTruthy());
      expect(asks()).toHaveLength(0);
      const send = host.querySelector<HTMLButtonElement>(".mainchat-send")!;
      expect(send.disabled).toBe(false);
      host.remove();
      bridge.invoke.mockClear();
      drop({ payload: { type: "drop", paths: [path] } });
      expect(bridge.invoke).not.toHaveBeenCalled();
    } finally {
      other.unmount();
      host.remove();
    }
    expect(off).toHaveBeenCalledTimes(1);
  });

  it("取消读取与解码失败不会把带图问题悄悄改成纯文字发送", async () => {
    type("请看图");
    const picker = get<HTMLInputElement>("input[type=file]");
    const pick = (file: File) => {
      Object.defineProperty(picker, "files", { configurable: true, value: [file] });
      picker.dispatchEvent(new Event("change"));
    };
    pick(new File(["png"], "pic.png", { type: "image/png" }));
    expect(send.disabled).toBe(true);
    get(".mainchat-cancel-read").click();
    expect(send.disabled).toBe(false);
    pick(new File(["bad"], "not-an-image.txt", { type: "text/plain" }));
    expect(send.disabled).toBe(true);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await tick();
    expect(asks()).toHaveLength(0);
    expect(input.value).toBe("请看图");
  });

  it("换图取消保留原图，编辑失败问题和另存图片都使用同一附件", async () => {
    vi.stubGlobal("Image", class {
      naturalWidth = 3;
      naturalHeight = 2;
      async decode() {}
    });
    const picker = get<HTMLInputElement>("input[type=file]");
    const pick = (file: File) => {
      Object.defineProperty(picker, "files", { configurable: true, value: [file] });
      picker.dispatchEvent(new Event("change"));
    };
    pick(new File(["original"], "notes.png", { type: "image/png" }));
    await vi.waitFor(() => expect(get(".mainchat-attach-thumb img")).not.toBeNull());
    const original = get<HTMLImageElement>(".mainchat-attach-thumb img").src;
    pick(new File(["replacement"], "replacement.png", { type: "image/png" }));
    get(".mainchat-cancel-read").click();
    expect(input.value).toBe("");
    expect(send.disabled).toBe(false);
    send.click();
    await tick();
    const first = asks()[0];
    expect(first.imageDataUrl).toBe(original);
    emit("done", { round: first.round, ok: false });
    type("下一条");
    get(".mainchat-edit").click();
    expect(get<HTMLImageElement>("dialog img").src).toBe(original);
    get("dialog .mainchat-save").click();
    await tick();
    const second = asks()[1];
    expect(second.imageDataUrl).toBe(original);
    expect(input.value).toBe("下一条");
    emit("done", { round: second.round, ok: true, answer: "图中内容" });
    save = async () => ({ code: "A", image_missing: true, reused: false });
    get(".mainchat-save").click();
    await tick();
    expect(get<HTMLAnchorElement>(".mainchat-download").href).toBe(original);
    expect(get<HTMLAnchorElement>(".mainchat-download").download).toBe("notes.png");
  });
});
