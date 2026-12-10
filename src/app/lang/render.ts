/* 语言学习卡渲染（2026-12-07 · 阶段 2/3/5）。
 *
 * ── 这个文件从 `lang-demo/render.js` 移植而来 ────────────────────────────
 * 那一版是「设计对照页」，用一个 iframe 装的真实面板验证过三档版式。
 * 移植时**结构一字未改**，只做了三件事：
 *   ① 补类型（`render.js` 是 JS，字段全靠记忆；这里全用 `types.ts`）；
 *   ② 换成产品的 `t()` 取文案栈（demo 里是硬编码中文）；
 *   ③ 接真实动作（存为语言卡 / 重试本句 / 朗读），demo 里是 `console.info`。
 *
 * ── 为什么用 DOM 构造而不是 innerHTML ──────────────────────────────────
 * 例句关键词高亮、长文生词下划线都要「按词切分文本」。拼字符串就得自己转义，
 * 漏一处就是 XSS —— 而这些文本**全部来自模型输出**，是最不可信的一类输入。
 * DOM 构造让切分变成一个纯函数（`segment`），还能单独测。
 *
 * ── 样式归属 ─────────────────────────────────────────────────────────────
 * `import "./cards.css"` 写在本文件里，不写进 `styles.css`：`styles.css` 只被
 * 主窗 `index.html` 引用，而语言卡出现在 `panel.html`（只引 `tokens.css`）。
 * 谁 import 了这个模块，谁就拿到这套版式 —— 这是项目里 `CardDetail.ts` 的既有做法。
 */

import "./cards.css";
import { t } from "../locale";
import type {
  Example,
  Form,
  LangCard,
  PassageCard,
  Register,
  Sense,
  SentenceCard,
  WordCard,
} from "./types";

/* ── 极小的 DOM 构造器 ─────────────────────────────────────────────
 * 只支持这个文件用得到的几种写法。**刻意不支持 `html:`** ——
 * 一旦开口子，后面就会有人往里塞字符串，转义问题就又回来了。 */
type Attrs = Record<string, unknown>;

export function h(tag: string, attrs: Attrs = {}, ...children: unknown[]): HTMLElement {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k === "class") node.className = String(v);
    else if (k === "text") node.textContent = String(v);
    else if (k.startsWith("on") && typeof v === "function") {
      node.addEventListener(k.slice(2).toLowerCase(), v as EventListener);
    } else node.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat(Infinity) as unknown[]) {
    if (c == null || c === false) continue;
    if (c instanceof Node) node.append(c);
    else node.append(document.createTextNode(String(c)));
  }
  return node;
}

/* ── 按词切分文本 ──────────────────────────────────────────────────
 * 把 `text` 里出现的每个 `words` 项包进 `wrap()`，其余原样保留。
 *
 * 为什么要处理重叠：`inevitable` 和 `inevitably` 会互相命中同一段文本，
 * 朴素实现会把同一个位置包两层、或把已包过的文本再切碎。
 * 这里按起点排序后跳过任何与前一段重叠的命中，保证输出是「一串不重叠的片段」。
 * 排序的次键用 `b[1] - a[1]`（长的优先），让 `in terms of` 压过 `terms`。 */
export function segment(
  text: string,
  words: readonly string[],
  wrap: (s: string) => Node,
): Node[] {
  const lower = text.toLowerCase();
  const hits: Array<[number, number]> = [];
  for (const w of words) {
    if (!w) continue;
    const needle = w.toLowerCase();
    let from = 0;
    for (;;) {
      const at = lower.indexOf(needle, from);
      if (at < 0) break;
      hits.push([at, at + needle.length]);
      from = at + needle.length;
    }
  }
  hits.sort((a, b) => a[0] - b[0] || b[1] - a[1]);

  const out: Node[] = [];
  let cursor = 0;
  for (const [start, end] of hits) {
    if (start < cursor) continue;
    if (start > cursor) out.push(document.createTextNode(text.slice(cursor, start)));
    out.push(wrap(text.slice(start, end)));
    cursor = end;
  }
  if (cursor < text.length) out.push(document.createTextNode(text.slice(cursor)));
  return out;
}

/* ── 助记拆解：把模型的一整段 mnemonic 拆成「零件清单 + 结论」───────
 *
 * 提示词模板（prompt.rs:125-126 / 提示词模板.md）要求模型把助记写成
 *   "in-（不）+ evit（避开）+ -able（可…的）→ 不可避开的 ⇒ 必然发生的"
 * 即「拆解 → 结论 ⇒ 补充」的形状。demo 的设计是把箭头前的拆解用等宽字
 * 单独排成一行（`.lang-mn__split`），箭头后才是正文 —— 视觉上像零件清单，
 * 一眼看清词根。这里纯前端按箭头拆开，**不改后端契约**：
 *   ① 已上线的提示词/解析/落库都不用动，避免动模型链路的风险；
 *   ② 模型偶尔不按格式给（没有箭头 / 只给一句话），就整段当结论排，
 *      不硬拆 —— 宁可少一个视觉层次，也不能把句子切碎。
 *
 * 拆法：取**第一个**箭头（"→" 或 "⇒"）为界。
 * 左侧是拆解（等宽），右侧连同剩余箭头是结论（正文）。
 * 只有两侧都非空才拆 —— 否则说明箭头是句内符号，整段保留。 */
export function splitMnemonic(mnemonic: string): { split: string | null; rest: string } {
  const m = mnemonic.trim();
  const at = m.search(/[→⇒]/);
  if (at < 0) return { split: null, rest: m };
  const split = m.slice(0, at).trim();
  const rest = m.slice(at + 1).trim();
  if (!split || !rest) return { split: null, rest: m };
  return { split, rest };
}

/* ── 图标 ──────────────────────────────────────────────────────────
 * 路径与 `panel.html` 里的图标同一套画法（24 视框 / 描边 1.8 / 圆头圆角），
 * 保证语言卡上的喇叭和面板上的按钮看起来是一家人。 */
const SVG_NS = "http://www.w3.org/2000/svg";

function icon(paths: readonly string[]): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const d of paths) {
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", d);
    svg.append(p);
  }
  return svg;
}

const ICON_SPEAKER = [
  "M11 5 6.5 9H3v6h3.5L11 19V5z",
  "M15.5 8.5a5 5 0 0 1 0 7",
  "M18.5 5.5a9 9 0 0 1 0 13",
];

/* ── 朗读 ──────────────────────────────────────────────────────────
 * 阶段 2/3 先用 WebView2 的 `speechSynthesis`（不走网络、不花钱）；
 * 阶段 4 会换成 Rust 侧的 SAPI5（`lang_tts_speak`），届时本函数保留为兜底。
 *
 * ⚠ 两个真实坑（阶段 4 探针已确认，这里是兜底路径仍要处理的）：
 *   1. `getVoices()` 首次调用常返回空数组（引擎未加载完），必须挂
 *      `onvoiceschanged` 再取，否则第一次点喇叭没声音、第二次才有。
 *   2. 系统没有英语音色时 `speak()` 静默什么都不做 —— 这里的兜底只 console.warn，
 *      真实提示由阶段 4 的 Rust 侧给（它能明确说「去装个英语语音包」）。
 */
export function speakWithBrowser(text: string, lang: string, rate = 1): void {
  if (!("speechSynthesis" in window)) return;
  const synth = window.speechSynthesis;
  // 每次朗读前先取消：连点两次喇叭时，不取消会两个音叠着念。
  synth.cancel();
  const u = new SpeechSynthesisUtterance(text);
  u.lang = lang;
  u.rate = rate;
  const pick = (): boolean => {
    const voices = synth.getVoices();
    if (!voices.length) return false;
    const exact = voices.find((v) => v.lang === lang);
    if (exact) u.voice = exact;
    synth.speak(u);
    return true;
  };
  if (pick()) return;
  // 引擎还没就绪：等一次 voiceschanged 再试（只等一次，避免泄漏监听器）。
  const once = (): void => {
    synth.onvoiceschanged = null;
    if (!pick()) {
      console.warn(`[lang] 没有可用的音色（${lang}），本机可能未安装英语语音包`);
    }
  };
  synth.onvoiceschanged = once;
}

/** 朗读回调（阶段 4 会被 Rust 命令替换；保持单点便于替换）。 */
type Speaker = (text: string, lang: string, rate?: number) => void;
let speaker: Speaker = speakWithBrowser;

/** 阶段 4 装配真实 TTS 后调用（面板启动时一次）。 */
export function setLangSpeaker(fn: Speaker): void {
  speaker = fn;
}

/* ── 语域中文名 ────────────────────────────────────────────────────
 * 走 i18n 而不是硬编码：英文界面下显示 `Formal`，中文下显示「书面用语」。
 * 闭集外的值原样返回（后端已把它降级为 `neutral`，这里只是防御）。 */
function labelZh(label: string): string {
  const key = `lang.register.${label}`;
  const s = t(key);
  return s === key ? label : s;
}

/* ── 音标行 ────────────────────────────────────────────────────────
 * `phonetic` 为 null 时**整行不渲染**。
 * 这是刻意的：音标是会被照着念的东西，宁可空着也不能给一个假的，
 * 也不能写「暂无音标」——那会让用户以为这个词本身没有音标。 */
/** 音标行（含喇叭按钮）。
 *
 * `pub` 而不是私有：复习卡（`review.ts`）也要显示同一个词条的音标，
 * 而两处各写一遍意味着「英/美相同时只显示一次」「慢速按钮带文字」
 * 这些规则要维护两套 —— 那正是上一版 demo 被推翻的原因。
 * 导出它，复习卡就没有第二份实现。 */
export function phoneticRow(word: string, p?: { uk?: string; us?: string }): HTMLElement | null {
  const uk = p?.uk || null;
  const us = p?.us || null;
  if (!uk && !us) return null;

  /* 朗读的是**单词本身**，不是音标串。
   *
   * 这里曾经把 `value`（形如 `/ɪnˈevɪtəbl/`）直接交给 TTS —— 于是点喇叭
   * 听到的是引擎在念斜杠、重音符和 ə/ɪ 这些符号，完全不是那个词（用户
   * 2026-12-08 实测反馈「语音朗读的不对，不是读的圈选词汇」）。
   * 音标只是**显示**用的，读的必须是 `word`。 */
  const spoken = word.trim();

  const parts: Array<Node> = [];
  const push = (tag: string, value: string): void => {
    parts.push(h("span", { class: "lang-ipa__tag", text: tag }));
    parts.push(h("span", { class: "lang-ipa__v", text: value }));
    parts.push(
      h(
        "button",
        {
          class: "lang-spk",
          type: "button",
          title: t("lang.speakTitle"),
          onclick: () => speaker(spoken, tag === "英" ? "en-GB" : "en-US"),
        },
        icon(ICON_SPEAKER),
      ),
    );
  };

  /* 英美音标相同时只显示一次：`/ɪnˈevɪtəbl/` 两边一样时并排两遍是纯噪音。
     判断用原串比较而不是「去重后剩一个」——`/təˈmɑːtəʊ/` 与 `/təˈmeɪtoʊ/`
     这类真差异必须两个都留着。 */
  if (uk && us && uk === us) {
    parts.push(h("span", { class: "lang-ipa__tag", text: t("lang.ipaBoth") }));
    parts.push(h("span", { class: "lang-ipa__v", text: uk }));
    parts.push(
      h(
        "button",
        { class: "lang-spk", type: "button", title: t("lang.speakTitle"), onclick: () => speaker(spoken, "en-US") },
        icon(ICON_SPEAKER),
      ),
    );
  } else {
    if (uk) push("英", uk);
    if (us) push("美", us);
  }

  /* 慢速朗读单独一个按钮：学习者需要「听清每个音」的模式，
     但它不该和两个正常语速的喇叭混在同一个形状里 —— 所以它带文字「0.6×」。 */
  parts.push(
    h(
      "button",
      {
        class: "lang-spk lang-spk--slow",
        type: "button",
        title: t("lang.speakSlow"),
        onclick: () => speaker(spoken, "en-US", 0.6),
      },
      "0.6×",
    ),
  );

  return h("div", { class: "lang-ipa" }, parts);
}

/* ── 词条卡 ──────────────────────────────────────────────────────── */
function bodyWord(c: WordCard, skipHeadword = false): Node[] {
  const out: Node[] = [];

  // `skipHeadword`：浮层头部已经写着这个词了，内容层不再重复一遍
  // （详见 `RenderOptions.skipHeadword`）。音标行照旧。
  if (!skipHeadword) {
    out.push(h("div", { class: "lang-hd" }, h("span", { class: "lang-word", text: c.headword })));
  }

  const ipa = phoneticRow(c.headword, c.phonetic);
  if (ipa) out.push(ipa);

  if (c.level) {
    out.push(
      h("div", { class: "lang-meta" }, h("span", { class: "lang-tag lang-tag--accent", text: c.level })),
    );
  }

  if (c.senses?.length) {
    out.push(
      h(
        "div",
        { class: "lang-senses" },
        c.senses.map((s: Sense) =>
          h(
            "div",
            { class: "lang-sense" },
            h("span", { class: "lang-sense__pos", text: s.pos }),
            h(
              "span",
              { class: "lang-sense__def" },
              s.def,
              s.note ? h("span", { class: "lang-sense__note", text: s.note }) : null,
            ),
          ),
        ),
      ),
    );
  }

  out.push(h("div", { class: "lang-sec", text: t("lang.secMnemonic") }));
  if (c.mnemonic || c.mnemonicHook) {
    if (c.mnemonic) {
      // 复刻 demo：模型给的 "拆解 → 结论" 按箭头拆成等宽零件行 + 正文，
      // 一眼看清词根。模型没按格式给（无箭头）就整段当正文，不硬拆。
      const { split, rest } = splitMnemonic(c.mnemonic);
      out.push(
        h(
          "div",
          { class: "lang-mn" },
          split ? h("span", { class: "lang-mn__split", text: split }) : null,
          split ? h("span", { class: "lang-mn__arrow", text: "→" }) : null,
          rest,
        ),
      );
    }
    /* 谐音钩子单独一块，**不并进上面那段**。
     * 词源陈述语言事实、谐音只是记忆钩子，两者真伪要求不同；
     * 混排在一句话里，用户会误以为谐音也是词源的一部分
     * （"ambulance 谐音'俺不能死'，源自拉丁语 ambulare" 就是这种坏例子）。 */
    if (c.mnemonicHook) {
      out.push(
        h(
          "div",
          { class: "lang-mn lang-mn--hook" },
          h("span", { class: "lang-mn__tag", text: t("lang.mnemonicHookTag") }),
          c.mnemonicHook,
        ),
      );
    }
  } else {
    out.push(h("div", { class: "lang-mn lang-mn--absent", text: t("lang.mnemonicAbsent") }));
  }

  if (c.forms?.length) {
    out.push(h("div", { class: "lang-sec", text: t("lang.secForms") }));
    out.push(
      h(
        "div",
        { class: "lang-forms" },
        c.forms.map((f: Form) =>
          h(
            "div",
            { class: "lang-form" },
            h("span", { class: "lang-form__k", text: f.label }),
            h("span", { class: "lang-form__v", text: f.value }),
          ),
        ),
      ),
    );
  }

  if (c.examples?.length) {
    out.push(h("div", { class: "lang-sec", text: t("lang.secExamples") }));
    out.push(
      h(
        "div",
        { class: "lang-ex" },
        c.examples.map((ex: Example, i) =>
          h(
            "div",
            { class: "lang-ex__item" },
            h("span", { class: "lang-ex__n", text: String(i + 1) }),
            h(
              "div",
              {},
              h(
                "div",
                { class: "lang-ex__en" },
                segment(ex.en, [c.headword], (s) => h("b", {}, s)),
              ),
              h("div", { class: "lang-ex__zh", text: ex.zh }),
              ex.tag ? h("span", { class: "lang-ex__tag", text: ex.tag }) : null,
            ),
          ),
        ),
      ),
    );
  }

  if (c.collocations?.length) {
    out.push(h("div", { class: "lang-sec", text: t("lang.secCollocations") }));
    out.push(
      h(
        "div",
        { class: "lang-chips" },
        c.collocations.map((x) => h("span", { class: "lang-chip", text: x })),
      ),
    );
  }

  if (c.confusables?.length) {
    /* 易混词用琥珀色：它是「会记错」的提示，语义上接近警告。
       每条都必须带「差在哪」的解释 —— 只有词名是零信息。 */
    out.push(h("div", { class: "lang-sec", text: t("lang.secConfusables") }));
    out.push(
      h(
        "div",
        { class: "lang-chips" },
        c.confusables.map((x) => h("span", { class: "lang-chip lang-chip--confuse", text: x })),
      ),
    );
  }

  return out;
}

/* ── 句子卡 ──────────────────────────────────────────────────────── */
function bodySentence(c: SentenceCard, src?: string, skipKindTag = false): Node[] {
  const out: Node[] = [];

  /* `skipKindTag`：卡片区浮层的头部已经把「句子」这个类型标签画出来了
     （`openFloatCard` 的 tags），正文再画一次就是同一个词上下两行 ——
     2026-12-10 在卡片区实测到的重复。聊天流里没有那个头部，所以默认照旧。 */
  if (!skipKindTag) {
    out.push(
      h(
        "div",
        { class: "lang-meta" },
        h("span", { class: "lang-tag lang-tag--info", text: t("lang.kindSentence") }),
      ),
    );
  }

  /* 原句放最前面并带左侧竖线：用户是「圈选了这句」才看到这张卡的，
     先给他确认「你圈的是这句」，再给译文。 */
  const original = (src || "").trim();
  if (original) {
    out.push(h("div", { class: "lang-src lang-src--quoted", text: original }));
  }

  out.push(h("div", { class: "lang-sec", text: t("lang.secTranslate") }));
  out.push(
    h(
      "div",
      { class: "lang-tr" },
      h(
        "div",
        { class: "lang-tr__row" },
        h("span", { class: "lang-tr__lab", text: t("lang.literal") }),
        h("span", { class: "lang-tr__val lang-tr__val--lit", text: c.literal }),
      ),
      h(
        "div",
        { class: "lang-tr__row" },
        h("span", { class: "lang-tr__lab", text: t("lang.idiomatic") }),
        h("span", { class: "lang-tr__val lang-tr__val--idi", text: c.idiomatic }),
      ),
    ),
  );

  /* 语域块：标签 + 依据 + 另一种说法，三件缺一不可。
     「这是书面用语」本身零信息 —— 用户真正不知道的是「凭什么」。
     场景只在这里出现一次，因为场景与语域是同一件事的两面。 */
  const reg: Register | undefined = c.register;
  if (reg) {
    out.push(
      h(
        "div",
        { class: "lang-reg" },
        h(
          "div",
          { class: "lang-reg__top" },
          h("span", {
            class: `lang-reg__badge lang-reg__badge--${reg.label}`,
            text: labelZh(reg.label),
          }),
          c.scene ? h("span", { class: "lang-tag", text: c.scene }) : null,
        ),
        h(
          "div",
          { class: "lang-reg__line" },
          h("span", { class: "lang-reg__k", text: t("lang.evidence") }),
          " ",
          reg.evidence,
        ),
        reg.variant
          ? h(
              "div",
              { class: "lang-reg__line" },
              h("span", { class: "lang-reg__k", text: t("lang.variant") }),
              reg.variant,
            )
          : null,
      ),
    );
  }

  if (c.pattern) {
    out.push(h("div", { class: "lang-sec", text: t("lang.secPattern") }));
    out.push(h("div", { class: "lang-chips" }, h("span", { class: "lang-chip", text: c.pattern })));
  }

  if (c.note) {
    out.push(
      h("div", { class: "lang-warn" }, h("span", { text: "⚠" }), h("span", { text: c.note })),
    );
  }

  return out;
}

/* ── 长文对照卡 ──────────────────────────────────────────────────── */
function bodyPassage(
  c: PassageCard,
  onRetry: (index: number) => void,
  onLookup: (term: string) => void,
  skipKindTag = false,
): Node[] {
  const out: Node[] = [];

  /* 与 `bodySentence` 同一个理由：浮层头部已有「长文」这个 tag，
     正文只保留「N 句」和难度等级 —— 那两个头部没有，是有效信息。 */
  const meta: Array<Node | null> = [];
  if (!skipKindTag) meta.push(h("span", { class: "lang-tag lang-tag--info", text: t("lang.kindPassage") }));
  meta.push(h("span", { class: "lang-tag", text: t("lang.sentenceCount", { n: c.pairs.length }) }));
  if (c.level) meta.push(h("span", { class: "lang-tag lang-tag--accent", text: c.level }));
  out.push(h("div", { class: "lang-meta" }, meta));

  const terms = (c.glossary || []).map((g) => g.term);
  out.push(
    h(
      "div",
      { class: "lang-bi" },
      c.pairs.map((p, i) =>
        h(
          "div",
          {
            class: p.dst == null ? "lang-bi__row lang-bi__row--failed" : "lang-bi__row",
            // 补译回来后靠这个属性找到那一行原地替换（见 `bind.ts` 的
            // `patchSentence`）。用 `data-` 而不是数组下标遍历 DOM：
            // 卡片重渲染过几次之后，DOM 顺序与数组下标可能已经对不上。
            "data-i": String(i),
          },
          h("span", { class: "lang-bi__n", text: String(i + 1) }),
          h(
            "div",
            {},
            h(
              "div",
              { class: "lang-bi__src" },
              segment(p.src, terms, (s) =>
                h(
                  "button",
                  {
                    class: "lang-bi__term",
                    type: "button",
                    title: t("lang.lookupTerm"),
                    // 原文里的生词可点，点了查这个词 —— 这是长文卡的核心价值：
                    // 对照读的时候碰到不认识的词，不该再去外面圈选一次。
                    onclick: () => onLookup(s),
                  },
                  s,
                ),
              ),
            ),
            /* 漏译的句子**必须显形**：静默留空的话用户永远不知道少了一句，
               而且后面所有编号的对应关系都会被他自己的猜测补错。 */
            p.dst == null
              ? h(
                  "div",
                  { class: "lang-bi__dst" },
                  t("lang.untranslated"),
                  h(
                    "button",
                    { class: "lang-bi__retry", type: "button", onclick: () => onRetry(i) },
                    t("lang.retrySentence"),
                  ),
                )
              : h("div", { class: "lang-bi__dst", text: p.dst }),
          ),
        ),
      ),
    ),
  );

  if (c.glossary?.length) {
    out.push(h("div", { class: "lang-sec", text: t("lang.secGlossary") }));
    out.push(
      h(
        "div",
        { class: "lang-gloss" },
        c.glossary.map((g) =>
          h(
            "button",
            {
              class: "lang-gloss__item",
              type: "button",
              title: t("lang.glossHint"),
              // 生词胶囊也点得动：用户在生词表里看到的词，比原文里的更好点。
              // 复用同一个 `onLookup`，两条路径查出来的卡必须一模一样。
              onclick: () => onLookup(g.term),
            },
            g.term,
            g.zh ? h("span", { class: "lang-gloss__zh", text: g.zh }) : null,
          ),
        ),
      ),
    );
  }

  return out;
}

/* ── 动作条 ────────────────────────────────────────────────────────
 * 直接复用 `panel.html` 的 `.kbar` / `.kbtn`，不重定义 ——
 * 这样按钮的 hover、focus-visible、字号全部和面板里其余按钮一致。 */
export type LangAction = "save" | "review" | "retry" | "split" | "export" | "saveWords";

interface ActionSpec {
  id: LangAction;
  labelKey: string;
  primary?: boolean;
}

const ACTIONS: Record<LangCard["kind"], ActionSpec[]> = {
  word: [
    { id: "save", labelKey: "lang.actSave", primary: true },
    { id: "review", labelKey: "lang.actReview" },
    { id: "retry", labelKey: "lang.actRetry" },
  ],
  sentence: [
    { id: "save", labelKey: "lang.actSave", primary: true },
    { id: "split", labelKey: "lang.actSplit" },
    { id: "retry", labelKey: "lang.actRetry" },
  ],
  passage: [
    { id: "save", labelKey: "lang.actSaveAll", primary: true },
    { id: "saveWords", labelKey: "lang.actSaveWords" },
    { id: "export", labelKey: "lang.actExport" },
  ],
};

function actionBar(kind: LangCard["kind"], onAction: (a: LangAction) => void): HTMLElement {
  return h(
    "div",
    { class: "kbar" },
    ACTIONS[kind].map((a) =>
      h(
        "button",
        {
          class: a.primary ? "kbtn on" : "kbtn",
          type: "button",
          onclick: () => onAction(a.id),
        },
        t(a.labelKey),
      ),
    ),
  );
}

/* ── 骨架 ──────────────────────────────────────────────────────────
 * 三种卡片共用：气泡 → 中间段 → 动作条。骨架只有一份 ——
 * 这正是上一版 1500 行单文件没做的事（三份 HTML 各写一遍，
 * 改一次内边距要改三处）。 */
export interface RenderOptions {
  /** 句子卡要显示原句。后端不把它放进卡里（避免与圈选条重复），由调用方补。 */
  sourceText?: string;
  /** 长文「重试本句」。**必须接入真实重试**，不许只 `console.info`。 */
  onRetrySentence?: (index: number) => void;
  /** 长文点生词查词（原文下划线词与生词胶囊两条路径共用）。 */
  onLookupTerm?: (term: string) => void;
  /** 底部动作条。返回 `false` 表示该动作暂未实现（界面提示，不静默）。 */
  onAction?: (a: LangAction, card: LangCard) => void;
  /**
   * **不要画卡片自己那行「这是什么」的头部**。
   *
   * 面板里的气泡没有外壳标题，`lang-hd` 就是唯一的"这是什么词"；
   * 但卡片区点开的那张浮层**头部已经写着 `offloading`**（`openFloatCard` 的 title），
   * 内容层再画一遍就成了同一个词上下紧挨着出现两次。
   * 句子卡同理：浮层头部有「句子」这个 tag，正文的 `lang-meta` 就不该再来一个。
   * 音标行**保留** —— 它不属于标题，且浮层头部没有它。
   */
  skipHeadword?: boolean;
}

/** 渲染成 `#msgs` 里的一条气泡（返回可直接 append 的 `div.message-row`）。 */
export function renderLangCard(card: LangCard, opts: RenderOptions = {}): HTMLElement {
  const inner = renderLangBody(card, opts);
  const bubble = h("div", { class: "msg assistant lang-msg" }, inner);
  // 把 card 一起传出去：动作条里「存为语言卡」「只存生词」都要整张卡的数据，
  // 而卡片对象只有这里拿得到（DOM 里只有渲染后的文字，反解回来就是第二个真源）。
  bubble.append(actionBar(card.kind, (a) => opts.onAction?.(a, card)));
  return h("div", { class: "message-row assistant" }, bubble);
}

/**
 * **只有内容层**的那一块（`.lang`），不带气泡外壳、不带动作条。
 *
 * ★ 2026-12-10（语言卡进卡片区）：卡片区点开一张语言卡时要的是"内容"，
 *   不是"面板里的一条对话气泡"。原来只有 `renderLangCard` 一个出口，
 *   它固定返回 `div.message-row > div.msg.assistant > div.lang` ——
 *   在面板里对，在卡片区就多出一层气泡边框、还顶着一个空的动作条
 *   （`.kbar` 在主窗 `src/styles.css` 里**一条样式都没有**，那三条只在
 *   `panel.html` 定义 ⇒ 会渲染成三个裸按钮）。
 *
 *   所以把内容层单独拆出来：卡片区只 append 这个，样式由 `cards.css`
 *   的 `.lang-*` 原样接管（那些类都是内容层样式，与外壳无关）。
 */
export function renderLangBody(card: LangCard, opts: RenderOptions = {}): HTMLElement {
  const inner = h("div", { class: "lang" });

  const body =
    card.kind === "word"
      ? bodyWord(card, opts.skipHeadword === true)
      : card.kind === "sentence"
        ? bodySentence(card, opts.sourceText, opts.skipHeadword === true)
        : bodyPassage(
            card,
            opts.onRetrySentence ?? (() => undefined),
            opts.onLookupTerm ?? (() => undefined),
            opts.skipHeadword === true,
          );
  inner.append(...body);
  return inner;
}

/** 加载态气泡：查词典 / 逐句翻译。 */
export function renderLangLoading(label: string): HTMLElement {
  const inner = h(
    "div",
    { class: "lang" },
    h(
      "div",
      { class: "lang-skel" },
      h("div", { class: "lang-skel__bar lang-skel__bar--w40" }),
      h("div", { class: "lang-skel__bar lang-skel__bar--w85" }),
      h("div", { class: "lang-skel__bar lang-skel__bar--w60" }),
    ),
    h("div", { class: "lang-sec", text: label }),
  );
  return h("div", { class: "message-row assistant" }, h("div", { class: "msg assistant lang-msg" }, inner));
}

/** 失败态气泡：**必须显形**（不许静默留白），带一句用户能懂的原因。 */
export function renderLangError(reason: string): HTMLElement {
  const inner = h(
    "div",
    { class: "lang" },
    h("div", { class: "lang-warn" }, h("span", { text: "⚠" }), h("span", { text: reason })),
  );
  return h("div", { class: "message-row assistant" }, h("div", { class: "msg assistant lang-msg" }, inner));
}
