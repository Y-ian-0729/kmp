//! 复习界面（阶段 6 · 2026-12-08）。
//
// ── 为什么单独一个文件 ────────────────────────────────────────────────────
// `render.ts` 只管「查到的卡片长什么样」——它是**一次性的**：查完、看完、关掉。
// 复习是**有状态的流程**：先看词（遮住释义）→ 翻面 → 自评 → 下一张。
// 把流程塞进 `render.ts` 会让那个文件同时管「无状态渲染」和「有状态机」，
// 而它已经 600 行。
//
// ── 三条来自用户已拍板的硬要求（`docs/design/语言学习模式方案.md` §8.5）──
// ① **翻面后必须显示至少一条例句。** 用户存例句就是为了复习时看它；
//    只给中英释义的复习卡，与背单词软件里最差的那个档次没有区别。
//    优先选与当前词形相关的那条（复习 `inevitably` 时先给含 `inevitably` 的例句），
//    否则给第一条。
// ② **助记默认折叠、不占首屏。** 助记看一眼就够，天天摆着会把例句挤下去。
// ③ **`mnemonic` 与 `mnemonicHook` 分两块。** 前者是真实词源（青绿），
//    后者是谐音（琥珀）—— 混在一起用户分不清哪半是真的。

import { invoke } from "@tauri-apps/api/core";

import { t } from "../locale";
// 与 `render.ts` 相同的理由：样式跟着模块走，不塞进全局 `styles.css`。
// `review.css` 只补词条卡没有的三样（背面容器 / 自评组 / 助记折叠标题），
// 其余全部复用 `cards.css`。
import "./review.css";
import { h, phoneticRow, renderLangError } from "./render";
import type { LangCard, WordCard } from "./types";

/** 后端 `lang_review_queue` 返回的一项（字段是 camelCase，见 `store.rs`）。 */
export interface ReviewItem {
  path: string;
  headword: string;
  phUk?: string | null;
  phUs?: string | null;
  reviewCount: number;
  due: string;
  overdueDays: number;
}

/** 复习面板要的回调。 */
export interface ReviewHost {
  /** `#msgs` 容器。 */
  msgs: HTMLElement;
  /** 贴底滚动。 */
  scrollSoon: () => void;
}

/**
 * 拉到期队列并渲染成一条气泡。
 *
 * 为什么队列本身也要渲染成气泡：用户在面板里，`#msgs` 是唯一的阅读面。
 * 弹一个独立浮层会遮住他刚查的那张卡（而那张卡往往就是要复习的那个词）。
 */
export async function showReviewQueue(host: ReviewHost): Promise<void> {
  let items: ReviewItem[];
  try {
    items = await invoke<ReviewItem[]>("lang_review_queue");
  } catch (e) {
    host.msgs.appendChild(errorBubble(t("lang.reviewFailed").replace("{err}", String(e))));
    host.scrollSoon();
    return;
  }
  if (items.length === 0) {
    host.msgs.appendChild(noteBubble(t("lang.reviewEmpty")));
    host.scrollSoon();
    return;
  }

  const chips = h("div", { class: "lang-gloss" });
  for (const it of items) {
    chips.append(
      h(
        "button",
        {
          class: "lang-gloss__item lang-rev-open",
          type: "button",
          title: t("lang.reviewMeta")
            .replace("{over}", String(it.overdueDays))
            .replace("{count}", String(it.reviewCount)),
          onclick: () => void openOne(host, it),
        },
        it.headword,
        h("span", {
          class: "lang-gloss__zh",
          // 只显示逾期天数：复习时唯一需要知道的「该不该现在背」的信息。
          // 走 i18n 而不是拼中文，否则英文界面下会冒出「逾期 3 天」。
          text: t("lang.reviewOverdue").replace("{over}", String(it.overdueDays)),
        }),
      ),
    );
  }

  const inner = h(
    "div",
    { class: "lang" },
    h("div", { class: "lang-sec", text: t("lang.reviewQueue").replace("{n}", String(items.length)) }),
    chips,
  );
  host.msgs.appendChild(h("div", { class: "message-row assistant" },
    h("div", { class: "msg assistant lang-msg" }, inner)));
  host.scrollSoon();
}

/** 打开一张待复习的卡：先渲染「遮住释义」的正面。 */
async function openOne(host: ReviewHost, item: ReviewItem): Promise<void> {
  let card: LangCard;
  try {
    card = await invoke<LangCard>("lang_read_card", { path: item.path });
  } catch (e) {
    host.msgs.appendChild(errorBubble(t("lang.reviewFailed").replace("{err}", String(e))));
    host.scrollSoon();
    return;
  }
  // 队列里只收词条卡（生词才有复习的意义），但接口层面是 `LangCard`，
  // 句子/长文卡直接按「这张不复习」处理，不硬渲染出半个界面。
  if (card.kind !== "word") {
    host.msgs.appendChild(noteBubble(t("lang.reviewWordOnly")));
    host.scrollSoon();
    return;
  }
  host.msgs.appendChild(reviewCard(host, item, card));
  host.scrollSoon();
}

/**
 * 一张复习卡：正面（词 + 音标 + 喇叭）→ 点「看释义」翻面。
 *
 * 自评只有两档（忘了 / 记得）。不做四档（again/hard/good/easy）：
 * 间隔算法沿用 `converge.rs` 的 `2.2^count`，它只需要一个「这次记住没有」的
 * 布尔量；给四档会让人以为在算 FSRS，而实际上多余的两档被丢掉。
 */
function reviewCard(host: ReviewHost, item: ReviewItem, card: WordCard): HTMLElement {
  const inner = h("div", { class: "lang" });

  // ── 正面 ──
  inner.append(h("div", { class: "lang-word", text: card.headword }));

  // 音标行直接复用词条卡的实现（英/美相同只显示一次、慢速按钮带「0.6×」文字
  // 这些规则都在里面）。队列里带回来的 phUk/phUs 只是兜底 —— 那是存卡时截的
  // 快照，而卡片本身才是真源。
  const ipa = phoneticRow(card.headword, {
    uk: card.phonetic?.uk ?? item.phUk ?? undefined,
    us: card.phonetic?.us ?? item.phUs ?? undefined,
  });
  if (ipa) inner.append(ipa);

  // ── 背面（默认不渲染，翻面时才建）──
  const back = h("div", { class: "lang-rev-back" });
  back.style.display = "none";
  inner.append(back);

  // ── 翻面 / 自评 ──
  const bar = h("div", { class: "kbar" });
  const flip = h("button", {
    class: "kbtn on",
    type: "button",
    text: t("lang.reviewFlip"),
    onclick: () => {
      if (back.childElementCount === 0) fillBack(back, card);
      const opened = back.style.display !== "none";
      back.style.display = opened ? "none" : "";
      flip.textContent = opened ? t("lang.reviewFlip") : t("lang.reviewHide");
      rate.style.display = opened ? "none" : "";
    },
  });
  const rate = h("span", { class: "lang-rev-rate" });
  rate.style.display = "none";
  rate.append(
    gradeBtn(host, item, false),
    gradeBtn(host, item, true),
  );
  bar.append(flip, rate);
  inner.append(bar);

  return h("div", { class: "message-row assistant" },
    h("div", { class: "msg assistant lang-msg" }, inner));
}

/** 填背面：释义 → 例句（至少一条）→ 助记（折叠）。顺序就是重要程度顺序。 */
function fillBack(back: HTMLElement, card: WordCard): void {
  // ① 释义
  if (card.senses.length > 0) {
    const list = h("div", { class: "lang-senses" });
    for (const s of card.senses) {
      list.append(
        h("div", { class: "lang-sense" },
          s.pos ? h("span", { class: "lang-sense__pos", text: s.pos }) : null,
          h("span", { class: "lang-sense__def", text: s.def }),
        ),
      );
    }
    back.append(list);
  }

  // ② 例句 —— 用户拍板的硬要求，翻面必须有一条。
  //    「优先选与当前词形相关的那条」：`inevitable` 的变形是 `inevitably`，
  //    复习 inevitably 时看到含 inevitably 的句子，比看到含 inevitable 的更有用。
  const ex = pickExample(card);
  if (ex) {
    back.append(
      h("div", { class: "lang-sec", text: t("lang.secExamples") }),
      h("div", { class: "lang-ex" },
        h("div", { class: "lang-ex__en", text: ex.en }),
        h("div", { class: "lang-ex__zh", text: ex.zh }),
      ),
    );
  }

  // ③ 助记 —— 折叠。`<details>` 而不是自造展开状态：键盘可达性和
  //    「点标题展开」的语义浏览器已经做对了，自己写一遍只会漏掉一半。
  if (card.mnemonic || card.mnemonicHook) {
    const det = h("details", { class: "lang-rev-mn" });
    det.append(h("summary", { class: "lang-rev-mn__sum", text: t("lang.reviewMnemonic") }));
    if (card.mnemonic) {
      det.append(h("div", { class: "lang-mn", text: card.mnemonic }));
    }
    if (card.mnemonicHook) {
      det.append(
        h("div", { class: "lang-mn lang-mn--hook" },
          h("span", { class: "lang-mn__tag", text: t("lang.mnemonicHookTag") }),
          card.mnemonicHook,
        ),
      );
    }
    back.append(det);
  }
}

/** 挑一条例句：词形相关的优先，否则第一条。 */
function pickExample(card: WordCard): { en: string; zh: string } | null {
  if (card.examples.length === 0) return null;
  const head = card.headword.toLowerCase();
  const stem = head.replace(/(e|y)$/, "");
  const hit = card.examples.find((e) => {
    const s = e.en.toLowerCase();
    return s.includes(head) === false && stem.length >= 4 && s.includes(stem);
  });
  return hit ?? card.examples[0];
}

function gradeBtn(host: ReviewHost, item: ReviewItem, remembered: boolean): HTMLElement {
  return h("button", {
    class: `kbtn${remembered ? " on" : ""}`,
    type: "button",
    text: remembered ? t("lang.reviewRemembered") : t("lang.reviewForgot"),
    onclick: () => {
      void invoke("lang_grade_card", { path: item.path, remembered })
        .then(() => {
          host.msgs.appendChild(noteBubble(
            remembered
              ? t("lang.reviewNextLater").replace("{word}", item.headword)
              : t("lang.reviewNextTomorrow").replace("{word}", item.headword),
          ));
          host.scrollSoon();
        })
        .catch((e: unknown) => {
          host.msgs.appendChild(errorBubble(t("lang.reviewFailed").replace("{err}", String(e))));
          host.scrollSoon();
        });
    },
  });
}

/* 朗读不需要在这里再接一遍：复习卡的音标行是 `phoneticRow()` 的实例，
 * 它内部调的正是 `setLangSpeaker()` 注入的那个实现。所以在 `bind.ts` 里
 * 注入一次，词条卡和复习卡同时生效 —— 这正是复用它而不是另写一份的目的。 */

/** 一句普通提示。复用 `.lang-sec` 而不是另立样式 —— 它是「卡片里的一行说明」，
 *  与「例句」小标题同级，视觉上就该长一样。 */
function noteBubble(text: string): HTMLElement {
  return h(
    "div",
    { class: "message-row assistant" },
    h("div", { class: "msg assistant lang-msg" },
      h("div", { class: "lang" }, h("div", { class: "lang-sec", text })),
    ),
  );
}

/** 失败提示：走 `renderLangError`，保证「失败长什么样」全产品只有一种画法。 */
function errorBubble(reason: string): HTMLElement {
  return renderLangError(reason);
}
