// KMP 学习区 · 追问客户端（批8）
//
// 追问 = "以用户正看着的那张卡为上下文"的第二次提问。它**复用既有对话链**
// （`conversation_*` 表）：问句与答卡都挂到这张卡所在的会话下，产物是一张
// `source = "ask"` 的新卡（没有 `anchor` / `doc_ref`，不是点读卡）。
//
// ── 为什么单独一个文件，而不是塞进 Reader ──────────────────────────────
// "追问"这件事由两半组成：**问气泡**（用户问的那句要可见，否则答卡无从理解）
// 与 **IPC 包装**（命令名 / 入参口径）。两半都不属于"阅读页" —— 卡片详情页
// （批9/10）也会追问。散在页面里的话，命令名与气泡类名会各写一份，
// 改一处漏一处时症状是"面板里追问能用、详情页里追问没反应"。
//
// ── 为什么入参是 `code` 而不是原文区间 ────────────────────────────────
// 追问的上下文是**用户正看着的那张卡**（它的 `code`），不是某段原文 ——
// 原文区间在追问这一步已经没有意义（用户问的是卡上的内容）。
// 若沿用 `explain(docId, unitId)`，模型会拿到"被圈选的原文"而**不是**卡里的解释，
// 于是答非所问。这是 `study_ask` 与 `explain` 必须分成两条命令的原因。

import { studyAsk } from "./ipc";
import type { ExplainCard as ExplainCardData } from "../types";
import { log } from "../log";

/** 问气泡类名（样式见 styles.css 的 `.study-ask-q`）。 */
export const ASK_Q_CLASS = "study-ask-q";

/**
 * 问句气泡 —— 用户问的那句原样显示。
 *
 * 为什么用 `textContent` 而不是 markdown：用户输入是**纯文本**，不是模型产物，
 * 走 markdown 会把用户打的 `*` / `#` 排成标题与斜体，看起来像"系统改写了我的问题"。
 */
export function questionBubble(question: string): HTMLElement {
  const p = document.createElement("p");
  p.className = ASK_Q_CLASS;
  p.textContent = question;
  return p;
}

/**
 * 调后端生成一张追问卡，返回回答卡（`source = "ask"`）。
 *
 * 失败**不吞**：抛给调用方（阅读页把它显示在卡片位上），否则用户看到的是
 * "点了追问没反应"，与"模型还在生成"长得一模一样。
 */
export async function askCard(code: string, question: string): Promise<ExplainCardData> {
  const reply = await studyAsk(code, question);
  log(`[ui:ask] code=${code} 问=${question.length}字 → 新卡 ${reply.card.code}`);
  return reply.card;
}
