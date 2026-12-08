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
import { showReviewQueue } from "./review";

/** 面板要给语言链路的东西。全部是 panel.ts 已有的内部能力。 */
export interface LangPanelHost {
  /** `#msgs` 容器。 */
  msgs: HTMLElement;
  /** 撤掉「正在判读」占位条。**必须先撤**，否则骨架态与它并存。 */
  clearJudging: () => void;
  /** 贴底滚动（下一帧）。 */
  scrollSoon: () => void;
}

/** 后端事件：链路的各个阶段。字段与 `src-tauri/src/lang/run.rs` 一一对应。 */
interface StartPayload {
  kind?: LangTier;
  /** 圈选来源（`uia:selection` / `ocr` / …）。存卡时原样写进 frontmatter。 */
  source?: string;
  /** 本轮原文。重查/拆词条要把它递回后端 —— 卡片里刻意没存。 */
  text?: string;
}
interface ProgressPayload {
  secs?: number;
}
interface CardPayload {
  card?: unknown;
}
interface ErrorPayload {
  reason?: string;
}

/**
 * 当前这张卡的圈选来源。
 *
 * 为什么记在这里而不是渲染时再问：用户可能隔很久才点「存为语言卡」，
 * 那时 `t03-lang-start` 早过去了。存卡时要把「当时是真选区还是 OCR 猜的」
 * 写进 frontmatter —— 用户日后翻回一张卡，有权知道它有多可信。
 */
let sourceRef = "uia:selection";

/**
 * 本轮原文。`t03-lang-start` 带下来，供「重查」「拆成词条」递回后端。
 *
 * 为什么前端也要留一份：卡片刻意不存原文（存了体积翻倍，圈选条就在界面上），
 * 但「重查」需要它。从卡片里反解不行 —— 卡里只有译文和释义。
 */
let textRef = "";

/**
 * 当前这条链路的**加载态气泡**。
 *
 * 只留一个而不是数组：一条链路只有一个加载态。堆起来就说明前面那条没收尾，
 * 这里主动覆盖而不是累积 —— 覆盖会让下一个 bug 表现成「上一个加载态消失」，
 * 比静默堆积更容易被发现。
 */
let loadingEl: HTMLElement | null = null;

let hostRef: LangPanelHost | null = null;

function labelFor(kind: LangTier): string {
  if (kind === "word") return t("lang.loadingWord");
  if (kind === "sentence") return t("lang.loadingSentence");
  return t("lang.loadingPassage");
}

function dropLoading(): void {
  loadingEl?.remove();
  loadingEl = null;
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

/**
 * 动作条的响应。
 *
 * 阶段 6（2026-12-08）：六条动作全部接上真实后端。
 *
 * `retry`（重查）与 `split`（拆成词条）都要重跑链路，靠 `lang_rerun`
 * 把原文递回去 —— 卡片里刻意没存原文，但 `t03-lang-start` 把它发下来了，
 * 所以这里留着一份 `textRef`。
 */
async function onAction(a: LangAction, card: LangCard): Promise<void> {
  if (a === "save") {
    await saveCard(card);
    return;
  }
  if (a === "saveWords") {
    await saveGlossary(card);
    return;
  }
  if (a === "export") {
    exportPair(card);
    return;
  }
  if (a === "review") {
    await openReviewQueue();
    return;
  }
  if (a === "retry") {
    await rerun(undefined);
    return;
  }
  // 「拆成词条」：明确要求按词重查，所以强制 `word` 档，不用 classify 再判一次
  // （原文是 `circle back` 时 classify 会给 Word，但 `take it easy` 会给 Sentence，
  //  而用户点「拆成词条」的意思就是「我要词」）。只对句子卡出现。
  await rerun("word");
}

/**
 * 重跑链路。
 *
 * `forced` 有值时用它，否则让后端按原文重新 `classify()` —— 后端才是判档的
 * 真源，前端传档位只用于「拆成词条」这种明确意图。
 */
async function rerun(forced?: LangTier): Promise<void> {
  const text = textRef;
  if (!text) {
    // 本次会话没收到原文（例如从历史里回放出来的卡，或事件早于面板加载）。
    // 不许静默：点了一下什么都没发生，用户会以为按钮坏了。
    note(t("lang.notReady"));
    return;
  }
  try {
    await invoke("lang_rerun", { text, tier: forced });
  } catch (e) {
    note(t("lang.rerunFailed").replace("{err}", String(e)));
  }
}

/** 存卡：把卡片交给后端写进 `_lang/`。失败必须说出来。 */
async function saveCard(card: LangCard): Promise<void> {
  try {
    const path = await invoke<string>("lang_save_card", {
      card,
      source: sourceRef,
    });
    note(t("lang.savedTo").replace("{path}", shortPath(path)));
  } catch (e) {
    note(t("lang.saveFailed").replace("{err}", String(e)));
  }
}

/** 长文「只存生词」：每个生词单独成一张词条卡。 */
async function saveGlossary(card: LangCard): Promise<void> {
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
      await invoke<string>("lang_save_card", { card: minimal, source: sourceRef });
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
  const t0 = term.trim();
  if (!t0) return;
  try {
    await invoke("lang_rerun", { text: t0, tier: "word" });
  } catch (e) {
    note(t("lang.rerunFailed").replace("{err}", String(e)));
  }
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

/** 把补译回来的那一句就地替换掉。 */
function patchSentence(index: number, dst: string): void {
  const host = hostRef;
  if (!host) return;
  const row = host.msgs.querySelector<HTMLElement>(
    `.lang-bi__row--failed[data-i="${index}"]`,
  );
  if (!row) return;
  row.classList.remove("lang-bi__row--failed");
  const cell = row.querySelector<HTMLElement>(".lang-bi__dst");
  if (!cell) return;
  // 用 `textContent` 而不是 `innerHTML`：这是模型输出，绝不当 HTML 解释。
  cell.textContent = dst;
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
    // 记下这一轮的圈选来源。存卡时要把它写进 frontmatter ——
    // 「真选区」和「OCR 猜的整页文字」在可信度上不是一回事，
    // 而存卡发生在几秒甚至几分钟之后，那时已经问不出来了。
    sourceRef = ev.payload?.source?.trim() || "uia:selection";
    textRef = ev.payload?.text ?? "";
    host.clearJudging();
    dropLoading();
    const kind = ev.payload?.kind;
    const tier: LangTier = kind === "word" || kind === "passage" ? kind : "sentence";
    loadingEl = renderLangLoading(labelFor(tier));
    host.msgs.appendChild(loadingEl);
    host.scrollSoon();
  });

  listen<ProgressPayload>("t03-lang-progress", (ev) => {
    const el = loadingEl;
    if (!el) return;
    // 进度只改文字，不重绘整块骨架 —— 重绘会让 shimmer 动画每秒归零一次。
    const label = el.querySelector(".lang-sec");
    if (!label) return;
    const base = (label.textContent ?? "").replace(/\s*·\s*\d+s$/, "");
    label.textContent = `${base} · ${ev.payload?.secs ?? 0}s`;
  });

  listen<CardPayload>("t03-lang-card", (ev) => {
    dropLoading();
    const raw = ev.payload?.card;
    if (!isLangCard(raw)) {
      host.msgs.appendChild(renderLangError(t("lang.badPayload")));
      host.scrollSoon();
      return;
    }
    const card: LangCard = raw;
    // ⚠ **不传 `sourceText`**：圈选原文已经由上面那条 `.msg.selection` 显示过一遍了，
    //   卡片里再抄一次就是同一句话在一屏里出现两次（lang-demo 里就是这么重复的，
    //   静态图看不出来，真跑起来很刺眼）。`RenderOptions.sourceText` 留给将来
    //   从历史里回放单张卡片时用 —— 那时没有圈选条。
    const opts: RenderOptions = { onAction };
    if (card.kind === "passage") {
      // 「重试本句」：只补那一句，不重跑整批 —— 用户已经等了几十秒。
      // 回调拿到的是**卡内下标**，`pairs[index].src` 就是那一句原文。
      opts.onRetrySentence = (index) => {
        const src = card.pairs[index]?.src?.trim();
        if (!src) {
          note(t("lang.notReady"));
          return;
        }
        void invoke("lang_retry_sentence", { src, index }).catch((e: unknown) => {
          note(t("lang.rerunFailed").replace("{err}", String(e)));
        });
      };
      // 点原文生词 / 生词胶囊 → 查这个词。
      opts.onLookupTerm = (term) => void lookupTerm(term);
    }
    host.msgs.appendChild(renderLangCard(card, opts));
    host.scrollSoon();
  });

  // 补译成功：只替换那一行，不重建整张卡（重建会让用户已读的位置跳回顶部）。
  listen<{ index?: number; dst?: string }>("t03-lang-sentence-fixed", (ev) => {
    const i = ev.payload?.index;
    const dst = ev.payload?.dst;
    if (typeof i !== "number" || !dst) return;
    patchSentence(i, dst);
  });

  listen<ErrorPayload>("t03-lang-error", (ev) => {
    // 「正在判读」占位是 `t03-panel-judging` 无条件显示的。错误可能在
    // `t03-lang-start` **之前**到达（例如 `run_lang_chain` 空文本早退，
    // 见 run.rs:207-215 先发 error 再 return），那时 start 监听里的
    // clearJudging 根本没机会执行 ⇒ 占位永久残留。终态一律兜底清除。
    host.clearJudging();
    dropLoading();
    const reason = ev.payload?.reason?.trim() || t("lang.unknownError");
    host.msgs.appendChild(renderLangError(reason));
    host.scrollSoon();
  });

  listen("t03-lang-cancelled", () => {
    host.clearJudging();
    dropLoading();
    host.msgs.appendChild(renderLangError(t("lang.cancelled")));
    host.scrollSoon();
  });
}
