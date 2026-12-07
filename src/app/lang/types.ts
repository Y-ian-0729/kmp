/* 语言学习卡的数据契约（2026-12-07 · 阶段 2）。
 *
 * ── 这个文件为什么逐字段对应 Rust 的 `src-tauri/src/lang.rs` ────────────
 * 后端用 `#[serde(tag = "kind", rename_all = "lowercase")]` 序列化，内层结构
 * 各自 `rename_all = "camelCase"`。所以这里的字段名必须与 Rust 完全一致 ——
 * 少一个字母（`mnemonicHook` 写成 `mnemonic_hook`）不会报错，只会让那一块
 * **静默地永远不显示**。这是本项目反复踩过的坑（`data-i18n` 键名写错时同理）。
 *
 * ── 为什么用「可选字段全 `?`，必填字段非空」的口径 ──────────────────────
 * 模型输出不可控。`headword` 缺失说明这张卡根本没法渲染（必须报错），
 * 而 `phonetic` / `mnemonic` 缺失是**正常情况**（模板明确允许给 null）。
 * 所以类型上要区分这两种「没有」：前者不给 `?`，后者一律 `?`。
 */

/** 一个义项。`pos` 是词性缩写（`adj.` / `n.` / `phr.`）。 */
export interface Sense {
  pos: string;
  def: string;
  note?: string;
}

/** 一条变形（时态 / 复数 / 比较级）。 */
export interface Form {
  label: string;
  value: string;
}

/** 一条例句。`tag` 说明这条演示什么（时态 / 搭配 / 语域 / 从句 / 被动 / 否定）。 */
export interface Example {
  en: string;
  zh: string;
  tag?: string;
}

/** 英美音标。任一为空时按「没有」处理（后端已把 `""` 归一成 `null`）。 */
export interface Phonetic {
  uk?: string;
  us?: string;
}

/** 语域闭集六值。与 Rust 的 `REGISTER_LABELS` 一一对应。 */
export type RegisterLabel =
  | "formal"
  | "neutral"
  | "colloquial"
  | "slang"
  | "archaic"
  | "technical";

/** 语域三件套。`evidence` 为空时后端会整块丢掉 —— 没有依据的语域判断没有价值。 */
export interface Register {
  label: RegisterLabel | string;
  evidence: string;
  variant?: string;
}

/** 词条卡。 */
export interface WordCard {
  kind: "word";
  headword: string;
  phonetic?: Phonetic;
  senses: Sense[];
  /** 词源 / 词根词缀拆解。陈述语言事实，必须真。 */
  mnemonic?: string;
  /** 谐音钩子。只是记忆钩子，与 `mnemonic` 分块显示。 */
  mnemonicHook?: string;
  forms: Form[];
  /** 恰好 3 条（后端已截断）。 */
  examples: Example[];
  collocations: string[];
  confusables: string[];
  level?: string;
}

/** 句子卡。 */
export interface SentenceCard {
  kind: "sentence";
  /** 直译：贴着原句语序，让用户看见语法骨架。 */
  literal: string;
  /** 意译：地道中文。两个都给。 */
  idiomatic: string;
  register?: Register;
  /** 什么场合会用到这句话。 */
  scene?: string;
  /** 值得记的句式，格式「结构 = 意思（语域）」。 */
  pattern?: string;
  /** 语法陷阱 / 习语，最多一条。 */
  note?: string;
}

/** 一对原文 / 译文。`dst` 缺失表示这一句没翻出来 —— 必须显形。 */
export interface Pair {
  src: string;
  dst?: string;
}

/** 生词。 */
export interface Gloss {
  term: string;
  zh: string;
}

/** 长文对照卡。 */
export interface PassageCard {
  kind: "passage";
  pairs: Pair[];
  glossary: Gloss[];
  level?: string;
}

export type LangCard = WordCard | SentenceCard | PassageCard;

/** 三档。与后端 `Tier` 的 `as_str()` 同值。 */
export type LangTier = "word" | "sentence" | "passage";

/** 白名单校验：模型可能回 `kind: "Word"` 或别的值，这里收敛掉。 */
export function isLangCard(v: unknown): v is LangCard {
  if (!v || typeof v !== "object") return false;
  const k = (v as { kind?: unknown }).kind;
  return k === "word" || k === "sentence" || k === "passage";
}
