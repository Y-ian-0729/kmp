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
 * ⚠ 阶段 2 里这些按钮**还没有后端**。选择「按钮留着、点了说实话」而不是
 * 「先不渲染」：动作条是卡片版式的一部分，缺了它评审看到的就是另一个界面。
 * 但点了必须显形 —— 按执行规范 §5「失败分支不许静默」，这里推一条会话内提示。
 */
function onAction(_a: LangAction): void {
  note(t("lang.notReady"));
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
      opts.onRetrySentence = () => note(t("lang.notReady"));
    }
    host.msgs.appendChild(renderLangCard(card, opts));
    host.scrollSoon();
  });

  listen<ErrorPayload>("t03-lang-error", (ev) => {
    dropLoading();
    const reason = ev.payload?.reason?.trim() || t("lang.unknownError");
    host.msgs.appendChild(renderLangError(reason));
    host.scrollSoon();
  });

  listen("t03-lang-cancelled", () => {
    dropLoading();
    host.msgs.appendChild(renderLangError(t("lang.cancelled")));
    host.scrollSoon();
  });
}
