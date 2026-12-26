import { readFileSync } from "node:fs";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { showReviewQueue, showSavedDue } from "../src/app/lang/review";

const listeners = vi.hoisted(() => new Map<string, (event: {payload: unknown}) => void>());
vi.mock("@tauri-apps/api/core", async (load) => ({
  ...await load<typeof import("@tauri-apps/api/core")>(),
  invoke: vi.fn(async (cmd: string, args?: { id: number }) => {
    if (cmd === "get_settings") return { capture_task: "explain", study_locale: { locale: "zh-CN" } };
    if (cmd === "knowledge_get") return { code: String(args!.id), title: "card-" + args!.id };
    if (cmd === "selection_screenshot") return null;
    if (cmd === "conversation_recent") return [];
    return true;
  }),
}));
vi.mock("@tauri-apps/api/event", async (load) => ({
  ...await load<typeof import("@tauri-apps/api/event")>(),
  listen: vi.fn(async (event, callback) => { listeners.set(event, callback); return vi.fn(); }),
  emit: vi.fn(async () => undefined),
}));
vi.mock("@tauri-apps/api/window", async (load) => ({
  ...await load<typeof import("@tauri-apps/api/window")>(),
  getCurrentWindow: () => ({
    onResized: vi.fn(), onMoved: vi.fn(), isAlwaysOnTop: async () => true,
    outerPosition: async () => ({ x: 0, y: 0 }), innerSize: async () => ({ width: 380, height: 560 }),
    scaleFactor: async () => 1,
  }),
}));

function fire(key: string, payload: unknown) { listeners.get(key)!({ payload }); }
function click(selector: string) { document.querySelector<HTMLButtonElement>(selector)!.click(); }
function type(text: string) {
  const input = document.querySelector<HTMLTextAreaElement>("#q")!;
  input.value = text;
  input.dispatchEvent(new Event("input"));
  return input;
}
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeAll(async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener: vi.fn() }));
  const html = readFileSync("panel.html", "utf8");
  document.body.innerHTML = html.split("<body>")[1].split("</body>")[0];
  // jsdom implements the dialog element but does not yet open or close it.
  for (const dialog of document.querySelectorAll("dialog")) {
    dialog.showModal = () => { dialog.open = true; };
    dialog.close = (result = "") => {
      dialog.returnValue = result;
      dialog.open = false;
      dialog.dispatchEvent(new Event("close"));
    };
  }
  await import("../src/panel");
  await tick();
});
afterEach(async () => {
  fire("t03-capture-task", { task: "explain" });
  type("");
  click("#newchat");
  await tick();
  vi.clearAllMocks();
});

describe("小窗输入与回复", () => {
  it("方向键切换模式保留草稿及选区，快捷菜单可键盘浏览并在焦点离开后关闭", async () => {
    const key = (name: string) => document.activeElement!.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }),
    );
    const input = type("改一下这几个字");
    input.setSelectionRange(1, 4);
    document.querySelector<HTMLButtonElement>("[data-mode=explain]")!.focus();
    key("ArrowRight");
    await tick();
    expect(document.activeElement?.getAttribute("data-mode")).toBe("lang");
    key("ArrowLeft");
    await tick();
    expect(input.value).toBe("改一下这几个字");
    expect([input.selectionStart, input.selectionEnd]).toEqual([1, 4]);
    click("#more-prompts");
    key("ArrowDown");
    expect(document.activeElement?.getAttribute("data-require")).toBe("memorize");
    input.focus();
    expect(document.querySelector<HTMLElement>("#prompt-options")!.hidden).toBe(true);
  });

  it("快捷要求互斥、再次点击取消，切换后保留两份草稿，并实际发送查词", async () => {
    const input = type("普通问题");
    click("[data-require=explain]");
    click("[data-require=summary]");
    expect(document.querySelectorAll("[data-require][aria-pressed=true]")).toHaveLength(1);
    click("[data-require=summary]");
    expect(document.querySelectorAll("[data-require][aria-pressed=true]")).toHaveLength(0);
    click("[data-mode=lang]");
    await tick();
    expect(invoke).toHaveBeenCalledWith("update_settings", { settingName: "capture_task", value: "lang" });
    expect(input.value).toBe("");
    type("chlorophyll");
    fire("t03-capture-task", { task: "explain" });
    expect(input.value).toBe("普通问题");
    fire("t03-capture-task", { task: "lang" });
    expect(input.value).toBe("chlorophyll");
    click("#send");
    expect(invoke).toHaveBeenCalledWith("lang_rerun", { text: "chlorophyll" });
    fire("t03-lang-start", { kind: "word" });
    fire("t03-lang-cancelled", {});
  });

  it("选字和换行不发送，连按不重发，停下后旧回答不会串进下一轮", async () => {
    const input = type("怎样吸收绿光？");
    click("[data-require=analogy]");
    click("#bg-link-toggle");
    const enter = (key: KeyboardEventInit) => input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ...key }));
    enter({ isComposing: true });
    enter({ keyCode: 229 });
    enter({ shiftKey: true });
    expect(emit).not.toHaveBeenCalled();
    enter({});
    const first = vi.mocked(emit).mock.calls[0][1] as { request_id: string; question: string; force_bg: boolean };
    expect(first.question).toContain("怎样吸收绿光？");
    expect(first.force_bg).toBe(true);
    expect(document.querySelector("#bg-link-toggle")!.getAttribute("aria-pressed")).toBe("false");
    type("下一条");
    enter({});
    document.querySelector("#send")!.dispatchEvent(new MouseEvent("click", { detail: 2 }));
    expect(emit).toHaveBeenCalledTimes(1);
    expect(invoke).not.toHaveBeenCalledWith("panel_stop_ask", expect.anything());
    fire("panel-chunk", { request_id: first.request_id, text: "已读部分", done: false });
    click("#send");
    await tick();
    expect(invoke).toHaveBeenCalledWith("panel_stop_ask", { requestId: first.request_id });
    expect(input.value).toBe("下一条");
    enter({});
    const second = vi.mocked(emit).mock.calls[1][1] as { request_id: string; history: unknown[] };
    expect(second.history).toEqual([]);
    fire("panel-chunk", { request_id: first.request_id, answer: "迟到", done: true });
    fire("panel-chunk", { request_id: second.request_id, answer: "新答案", knowledge_id: 12, done: true });
    await tick();
    const text = document.getElementById("msgs")!.textContent;
    expect(text).not.toContain("迟到");
    expect(text).toContain("已读部分");
    expect(text).toContain("新答案");
    expect(text).toContain("card-12");
  });

  it("圈选结果乱序返回时，选区、回答和卡片入口仍各自在一起", async () => {
    fire("t03-panel-judging", { capture_id: 24, text: "第24页" });
    fire("t03-panel-judging", { capture_id: 25, text: "第25页" });
    fire("popup-chunk", { capture_id: 25, text: "answer-25", done: true });
    fire("popup-chunk", { capture_id: 24, text: "answer-24", done: true });
    fire("t03-knowledge-saved", { capture_id: 25, knowledge_id: 25 });
    fire("t03-knowledge-saved", { capture_id: 24, knowledge_id: 24 });
    await tick();
    const messages = document.getElementById("msgs")!;
    expect(messages.textContent).toMatch(/第24页.*answer-24.*card-24.*第25页.*answer-25.*card-25/s);
    click("#history");
    await tick();
    expect(messages.textContent).toContain("answer-25");
    type("继续");
    click("#send");
    expect(emit).toHaveBeenCalledWith("t03-panel-ask", expect.objectContaining({ parent_id: 25 }));
    click("#send");
    await tick();
  });

  it("只引用选中的一段，确认前允许编辑，隐藏与新对话都保留草稿", async () => {
    fire("t03-panel-judging", { capture_id: 26, text: "圈选示例" });
    fire("popup-chunk", { capture_id: 26, text: "第一段\n\n第二段", done: true });
    const input = type("还要问的内容");
    const range = document.createRange();
    range.selectNodeContents(document.querySelector("#msgs .md p:last-child")!);
    window.getSelection()!.removeAllRanges();
    window.getSelection()!.addRange(range);
    click("#msgs .kbar button:last-child");
    const quote = document.querySelector<HTMLTextAreaElement>("#quote-text")!;
    expect(quote.value).toBe("第二段");
    expect(emit).not.toHaveBeenCalled();
    quote.value += "（摘录）";
    click("#quote-confirm");
    await tick();
    expect(emit).toHaveBeenCalledWith("kmp-quote-to-main", { text: "第二段（摘录）" });
    click("#close");
    expect(invoke).toHaveBeenCalledWith("panel_hide");
    expect(input.value).toBe("还要问的内容");
    click("#newchat");
    const dialog = document.querySelector<HTMLDialogElement>("#fresh-dialog")!;
    expect(dialog.open).toBe(true);
    dialog.close("new");
    await tick();
    expect(input.value).toBe("还要问的内容");
    expect(document.getElementById("msgs")!.textContent).toBe("");
  });

  it("语言模式同时查两词，晚到结果不会取代另一词", async () => {
    const word = { kind: "word", senses: [], examples: [], forms: [], collocations: [], confusables: [] };
    for (const id of [32, 33]) {
      fire("t03-panel-judging", { capture_id: id, language: true, text: "原文" + id });
      fire("t03-lang-start", { capture_id: id, kind: "word" });
    }
    for (const id of [33, 32]) {
      fire("t03-lang-card", { capture_id: id, card: { ...word, headword: "word" + id } });
    }
    expect(document.getElementById("lang-msgs")!.textContent).toMatch(/原文32.*word32.*原文33.*word33/s);
  });
});

it("今日复习先遮答案，评分出错保留原词，重复点击只写一次，成功后才切下一个", async () => {
  const msgs = document.createElement("div");
  const host = { msgs, scrollSoon: vi.fn() };
  const due = document.createElement("div");
  due.className = "lang-save-note";
  msgs.append(due);
  showSavedDue(due, "a", "green", "2026-01-17");
  const word = { kind: "word", headword: "green", senses: [{ def: "绿色" }], examples: [] };
  const ipc = vi.mocked(invoke);
  ipc.mockResolvedValueOnce([{ path: "a", headword: "green" }, { path: "b", headword: "leaf" }])
    .mockResolvedValueOnce(word);
  await showReviewQueue(host);
  await showReviewQueue(host);
  expect(msgs.querySelectorAll(".lang-review")).toHaveLength(1);
  expect(msgs.textContent).not.toContain("绿色");
  msgs.querySelector<HTMLButtonElement>(".kbar button")!.click();
  expect(msgs.textContent).toContain("绿色");
  const [forgot, remembered] = msgs.querySelectorAll<HTMLButtonElement>(".lang-rev-rate button");
  ipc.mockRejectedValueOnce(new Error("failed"));
  remembered.click();
  forgot.click();
  expect(remembered.disabled && forgot.disabled).toBe(true);
  await tick();
  expect(remembered.disabled || forgot.disabled).toBe(false);
  expect(msgs.textContent).toContain("green");
  ipc.mockResolvedValueOnce({ due: "2027-02-03" });
  // Switching to the next word stops playback first.
  ipc.mockResolvedValueOnce(undefined).mockResolvedValueOnce({ ...word, headword: "leaf" });
  remembered.click();
  remembered.click();
  await tick();
  expect(ipc.mock.calls.filter(([cmd]) => cmd === "lang_grade_card")).toHaveLength(2);
  expect(msgs.querySelector(".lang-word")!.textContent).toBe("leaf");
  expect(msgs.textContent).toContain("2027-02-03");
  expect(due.textContent).toContain("2027-02-03");
});
