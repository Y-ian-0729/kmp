// 语言学习模式：会话面板的事件接线（阶段 2，2026-12-07）。
//
// ── 为什么不写在 `src/panel.ts` 里 ────────────────────────────────────
// `panel.ts` 已经 1494 行，是「会话面板」这一个窗口的全部逻辑。语言模式是
// 贴在它上面的一层**独立链路**（事件名、渲染器、动作条都是自己的一套），
// 混进去会让「哪段代码属于哪条链路」彻底看不出。这里只留一个 `bindLangPanel()`，
// panel.ts 那边一行调用，边界清楚、回滚也好回（删掉那一行调用即可）。
//
// ── 依赖为什么用注入而不是 import ────────────────────────────────────
// 需要用到 panel.ts 的内部函数（`clearJudging` / `scrollSoon` / `msgs`），
// 它们**没有也不该导出**（导出就等于把它们变成跨模块契约，以后 panel.ts
// 内部一改就要顾别处）。所以由调用方传进来。
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";

import { t } from "../locale";
import { isLangCard, type LangCard, type LangTier } from "./types";
import {
  renderLangCard,
  renderLangError,
  renderLangLoading,
  setLangSpeaker,
  type LangAction,
  type RenderOptions,
} from "./render";
import { speak, stopSpeaking } from "./speak";
import { showReviewQueue, showSavedDue } from "./review";

/** 面板要给语言链路的东西。全部是 panel.ts 已有的内部能力。 */
export interface LangPanelHost {
  /** `#msgs` 容器。 */
  msgs: HTMLElement;
  /** 撤掉「正在判读」占位条。**必须先撤**，否则骨架态与它并存。 */
  clearJudging: (captureId?: number) => HTMLElement | void;
  /** 贴底滚动（下一帧）。 */
  scrollSoon: () => void;
  setBusy?: (busy: boolean) => void;
  canLookup?: () => boolean;
}

/** 后端事件：链路的各个阶段。字段与 `src-tauri/src/lang/run.rs` 一一对应。 */
interface StartPayload {
  capture_id?: number;
  kind?: LangTier;
  /** 圈选来源（`uia:selection` / `ocr` / …）。存卡时原样写进 frontmatter。 */
  source?: string;
  /** 本轮原文。重查/拆词条要把它递回后端。 */
  text?: string;
}
interface ProgressPayload {
  capture_id?: number;
  secs?: number;
}
interface CardPayload extends StartPayload {
  card?: unknown;
}
interface ErrorPayload {
  capture_id?: number;
  index?: number;
  reason?: string;
}

// 0 留给小窗手动查词，连续圈选各自替换自己的加载条。
const loading = new Map<number, HTMLElement>();

let hostRef: LangPanelHost | null = null;

function labelFor(kind: LangTier): string {
  if (kind === "word") return t("lang.loadingWord");
  if (kind === "sentence") return t("lang.loadingSentence");
  return t("lang.loadingPassage");
}

function complete(host: LangPanelHost, captureId: number | undefined, bubble: HTMLElement): void {
  const key = captureId ?? 0;
  const placeholder = loading.get(key) ?? host.clearJudging(captureId);
  loading.delete(key);
  if (placeholder && host.msgs.contains(placeholder)) placeholder.replaceWith(bubble);
  else host.msgs.appendChild(bubble);
  host.setBusy?.(loading.size > 0);
  host.scrollSoon();
}

/** 往会话里推一条系统提示（不做成气泡，与既有 `.msg-note` 同款）。 */
function note(text: string): void {
  const host = hostRef;
  if (!host) return;
  const row = document.createElement("div");
  row.className = "message-row assistant";
  const d = document.createElement("div");
  d.className = "msg msg-note";
  d.textContent = text;
  row.appendChild(d);
  host.msgs.appendChild(row);
  host.scrollSoon();
}

/** 保存、重查、拆分都使用当前这张卡对应的原文。 */
async function onAction(
  a: LangAction, card: LangCard, original: string, source: string, bubble: HTMLElement,
): Promise<void> {
  if (a === "save") {
    await saveCard(card, original, source, bubble);
    return;
  }
  if (a === "saveWords") {
    const saveWords = bubble.querySelector<HTMLButtonElement>('[data-lang-action="saveWords"]')!;
    if (saveWords.disabled) return;
    saveWords.disabled = true;
    try { await saveGlossary(card, source); }
    finally { saveWords.disabled = false; }
    return;
  }
  if (a === "export") {
    exportPair(card);
    return;
  }
  if (a === "retry") {
    await rerun(undefined, original);
    return;
  }
  // 「拆成词条」：明确要求按词重查，所以强制 `word` 档，不用 classify 再判一次
  // （原文是 `circle back` 时 classify 会给 Word，但 `take it easy` 会给 Sentence，
  //  而用户点「拆成词条」的意思就是「我要词」）。只对句子卡出现。
  await rerun("word", original);
}

/**
 * 重跑链路。
 *
 * `forced` 有值时用它，否则让后端按原文重新 `classify()` —— 后端才是判档的
 * 真源，前端传档位只用于「拆成词条」这种明确意图。
 */
async function rerun(forced: LangTier | undefined, text: string): Promise<void> {
  if (!text) {
    // 本次会话没收到原文（例如从历史里回放出来的卡，或事件早于面板加载）。
    // 不许静默：点了一下什么都没发生，用户会以为按钮坏了。
    note(t("lang.notReady"));
    return;
  }
  if (hostRef?.canLookup?.() === false) return;
  hostRef?.setBusy?.(true);
  try {
    await invoke("lang_rerun", { text, tier: forced });
  } catch (e) {
    hostRef?.setBusy?.(false);
    note(t("lang.rerunFailed").replace("{err}", String(e)));
  }
}

interface SavedCard {
  path: string;
  due?: string | null;
}

/** 结果紧跟本次操作的卡片；复用旧词时展示后端读到的原计划。 */
async function saveCard(card: LangCard, original: string, source: string, bubble: HTMLElement): Promise<void> {
  const save = bubble.querySelector<HTMLButtonElement>('[data-lang-action="save"]')!;
  if (save.disabled) return;
  save.disabled = true;
  const label = save.textContent;
  save.textContent = t("panelUI.saving");
  const feedback = bubble.querySelector<HTMLElement>(".lang-save-note") ?? document.createElement("div");
  feedback.className = "lang-save-note";
  feedback.setAttribute("role", "status");
  feedback.textContent = "";
  save.parentElement!.after(feedback);
  try {
    const result = await invoke<SavedCard>("lang_save_card", {
      card: card.kind === "sentence" ? { ...card, original: original || null } : card,
      source,
    });
    save.textContent = t("panelUI.saved");
    if (card.kind === "word" && result.due) {
      showSavedDue(feedback, result.path, card.headword, result.due);
    } else {
      feedback.textContent = t("lang.savedTo", { path: shortPath(result.path) });
    }
  } catch (e) {
    save.disabled = false;
    save.textContent = label;
    feedback.classList.add("error");
    feedback.textContent = t("lang.saveFailed", { err: String(e) });
  }
  feedback.scrollIntoView?.({ block: "nearest" });
}

/** 长文「只存生词」：每个生词单独成一张词条卡。 */
async function saveGlossary(card: LangCard, source: string): Promise<void> {
  if (card.kind !== "passage") {
    note(t("lang.notReady"));
    return;
  }
  if (card.glossary.length === 0) {
    // 空生词表是正常结果（短文本没生词），不是错误 —— 但用户点了一下
    // 什么都没发生，也得说一句，否则他会以为按钮坏了。
    note(t("lang.noGlossary"));
    return;
  }
  let ok = 0;
  const failed: string[] = [];
  for (const g of card.glossary) {
    // 只存「词 + 释义」的极简词条卡：生词表里本来就只有这两样信息，
    // 硬凑音标/例句只能是模型猜的，而 `phonetic` 猜错比没有更糟。
    const minimal: LangCard = {
      kind: "word",
      headword: g.term,
      senses: [{ pos: "", def: g.zh }],
      forms: [],
      examples: [],
      collocations: [],
      confusables: [],
    };
    try {
      await invoke<SavedCard>("lang_save_card", { card: minimal, source });
      ok += 1;
    } catch {
      failed.push(g.term);
    }
  }
  if (failed.length === 0) {
    note(t("lang.savedWords").replace("{n}", String(ok)));
  } else {
    note(t("lang.savedWordsPartial").replace("{ok}", String(ok)).replace("{bad}", failed.join("、")));
  }
}

/**
 * 长文里点生词 → 查这个词。
 *
 * 走的是与圈选完全相同的后端入口 `lang_rerun`（`classify` 会把单词判成 Word），
 * 而不是新开一条「查词」命令：查词的结果必须和用户自己圈选一遍完全一样，
 * 两条链路各写一份提示词/解析，迟早会出现「同一个词两种解释」。
 */
async function lookupTerm(term: string): Promise<void> {
  if (term.trim()) await rerun("word", term.trim());
}

/**
 * 「导出对照」：把中英对照写成纯文本拷进剪贴板。
 *
 * 走 Rust 的 `copy_text` 而不是 `navigator.clipboard.writeText`：后者依赖
 * **文档焦点**，而悬浮面板是可失焦的常驻窗口 —— 实测点了按钮、提示
 * 「复制失败，系统没让写剪贴板」，内容根本没进剪贴板。这与图片复制
 * （`clipboard_img.rs` 文件头）是同一个坑，已经有一次现成的解法。
 */
function exportPair(card: LangCard): void {
  if (card.kind !== "passage") {
    note(t("lang.notReady"));
    return;
  }
  const lines = card.pairs.map((p, i) => `${i + 1}. ${p.src}\n   ${p.dst ?? t("lang.untranslated")}`);
  const text = lines.join("\n\n");
  void invoke("copy_text", { text }).then(
    () => note(t("lang.exported")),
    (e: unknown) => note(t("lang.exportFailed").replace("{err}", String(e))),
  );
}

/**
 * 复习队列：交给 `review.ts` 渲染成卡片（不是一串纯文本提示）。
 *
 * 之前这里是把每条塞进 `note()` 拼成一列灰字 —— 那只能「看」，不能复习：
 * 没有翻面、没有自评、没有例句。复习流程有状态，所以单独一个模块。
 *
 * 为什么 `export`：它不只服务词条卡的动作条，chips 栏的「今日复习」也走这里
 * （`panel.ts` 的 `syncTaskBadge()` 负责显隐那个 chip）。两条入口共用同一段
 * 实现，队列版式才不会各写一份。
 */
export async function openReviewQueue(): Promise<void> {
  const host = hostRef;
  if (!host) return;
  await showReviewQueue({ msgs: host.msgs, scrollSoon: host.scrollSoon });
}

// 同一个下标可能同时出现在几篇长文里。按发起补译的原卡回写内容和界面。
const pendingSentences = new Map<number, {
  pair: { src: string; dst?: string };
  row: HTMLElement;
  retry: HTMLButtonElement;
}>();

function patchSentence(index: number, dst: string): void {
  const pending = pendingSentences.get(index);
  if (!pending) return;
  pendingSentences.delete(index);
  pending.pair.dst = dst;
  pending.row.classList.remove("lang-bi__row--failed");
  pending.row.querySelector<HTMLElement>(".lang-bi__dst")!.textContent = dst;
  const bubble = pending.row.closest(".lang-msg")!;
  const save = bubble.querySelector<HTMLButtonElement>('[data-lang-action="save"]')!;
  save.disabled = false;
  save.textContent = t("lang.actSaveAll");
  bubble.querySelector(".lang-save-note")?.remove();
}

/** 路径太长会把提示条撑爆；只留 `_lang/xxx.md` 这一段。 */
function shortPath(p: string): string {
  const i = p.lastIndexOf("_lang");
  return i >= 0 ? p.slice(i) : p;
}

/** 绑定语言链路的事件。**幂等**：重复调用只绑一次。 */
export function bindLangPanel(host: LangPanelHost): void {
  if (hostRef) return;
  hostRef = host;

  // 阶段 4（2026-12-08）：把朗读换成 Rust 侧的 SAPI5。
  //
  // `render.ts` 自己那条 `speakWithBrowser` 仍留着 —— 它是**真兜底**：
  // `speak()` 在后端失败时会自己切过去（见 `speak.ts` 的两层设计）。
  // 这里只负责把按钮接到 `speak()` 这个统一入口上，否则按钮仍会走
  // 「直接用 WebView2 合成器」的老路，后端能力等于没接。
  //
  // 丢弃 `lang` 参数：SAPI5 链路的音标标注固定 en-US，`en-GB` 那条分支
  // 在前端没有实际收益（系统里未必装英式音色），传下去只会让提示文案
  // 说「英式音色缺失」而用户听不出区别。
  setLangSpeaker((text, _lang, rate) => {
    void speak(text, rate === 0.6 ? 0.6 : 1).then((r) => {
      if (!r.ok) {
        note(t("lang.speakFailed"));
        return;
      }
      // 读了但降级（例如没有 en-US 音色）：提示一次，不当作错误。
      if (r.warning) note(r.warning);
    });
  });

  listen<StartPayload>("t03-lang-start", (ev) => {
    // 用户又圈了一段 ⇒ 上一张卡的朗读必须停。不停的话，上一句会在新卡
    // 加载过程中继续念，用户以为新卡念错了。
    void stopSpeaking();
    const key = ev.payload?.capture_id ?? 0;
    const prior = loading.get(key) ?? host.clearJudging(key);
    host.setBusy?.(true);
    const kind = ev.payload?.kind;
    const tier: LangTier = kind === "word" || kind === "passage" ? kind : "sentence";
    const loadingEl = renderLangLoading(labelFor(tier));
    loading.set(key, loadingEl);
    if (prior && host.msgs.contains(prior)) prior.replaceWith(loadingEl);
    else host.msgs.appendChild(loadingEl);
    host.scrollSoon();
  });

  listen<ProgressPayload>("t03-lang-progress", (ev) => {
    const el = loading.get(ev.payload?.capture_id ?? 0);
    if (!el) return;
    // 进度只改文字，不重绘整块骨架 —— 重绘会让 shimmer 动画每秒归零一次。
    const label = el.querySelector(".lang-sec");
    if (!label) return;
    const base = (label.textContent ?? "").replace(/\s*·\s*\d+s$/, "");
    label.textContent = `${base} · ${ev.payload?.secs ?? 0}s`;
  });

  listen<CardPayload>("t03-lang-card", (ev) => {
    const raw = ev.payload?.card;
    if (!isLangCard(raw)) {
      complete(host, ev.payload?.capture_id, renderLangError(t("lang.badPayload")));
      return;
    }
    const card: LangCard = raw;
    const original = ev.payload.text ?? "";
    const source = ev.payload.source?.trim() || "unknown";
    const opts: RenderOptions = {
      onAction: (action, item) => void onAction(action, item, original, source, bubble),
    };
    if (card.kind === "passage") {
      // 「重试本句」：只补那一句，不重跑整批 —— 用户已经等了几十秒。
      // 回调拿到的是**卡内下标**，`pairs[index].src` 就是那一句原文。
      opts.onRetrySentence = (index) => {
        const src = card.pairs[index]?.src?.trim();
        if (!src) {
          note(t("lang.notReady"));
          return;
        }
        if (pendingSentences.has(index)) {
          note(t("panelUI.busy"));
          return;
        }
        const row = bubble.querySelector<HTMLElement>(`.lang-bi__row--failed[data-i="${index}"]`)!;
        const retry = row.querySelector<HTMLButtonElement>(".lang-bi__retry")!;
        retry.disabled = true;
        pendingSentences.set(index, { row, pair: card.pairs[index], retry });
        void invoke("lang_retry_sentence", { src, index }).catch((e: unknown) => {
          pendingSentences.delete(index);
          retry.disabled = false;
          note(t("lang.rerunFailed").replace("{err}", String(e)));
        });
      };
      // 点原文生词 / 生词胶囊 → 查这个词。
      opts.onLookupTerm = (term) => void lookupTerm(term);
    }
    const bubble = renderLangCard(card, opts);
    complete(host, ev.payload?.capture_id, bubble);
  });

  // 补译成功：只替换那一行，不重建整张卡（重建会让用户已读的位置跳回顶部）。
  listen<{ index?: number; dst?: string }>("t03-lang-sentence-fixed", (ev) => {
    const i = ev.payload?.index;
    const dst = ev.payload?.dst;
    if (typeof i !== "number" || !dst) return;
    patchSentence(i, dst);
  });

  listen<ErrorPayload>("t03-lang-error", (ev) => {
    if (typeof ev.payload?.index === "number") {
      const index = ev.payload.index;
      const pending = pendingSentences.get(index);
      if (pending) pending.retry.disabled = false;
      pendingSentences.delete(index);
      note(ev.payload.reason || t("lang.unknownError"));
      return;
    }
    const reason = ev.payload?.reason?.trim() || t("lang.unknownError");
    complete(host, ev.payload?.capture_id, renderLangError(reason));
  });

  listen<ErrorPayload>("t03-lang-cancelled", (ev) => {
    complete(host, ev.payload?.capture_id, renderLangError(t("lang.cancelled")));
  });
}
