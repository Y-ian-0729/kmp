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
import { h, phoneticRow } from "./render";
import { stopSpeaking } from "./speak";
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

const savedWords = new WeakMap<HTMLElement, { path: string; word: string }>();

/** 刚复习的旧词若还在查词记录里，原保存提示也要跟着更新。 */
export function showSavedDue(el: HTMLElement, path: string, word: string, date: string): void {
  savedWords.set(el, { path, word });
  el.textContent = t("panelUI.nextDue", { word, date });
}

/** 同一会话只有一个活动复习区。隐藏小窗或切出去都不算评分。 */
export async function showReviewQueue(host: ReviewHost): Promise<void> {
  const existing = host.msgs.querySelector<HTMLElement>(".lang-review");
  if (existing) {
    existing.scrollIntoView?.({ block: "start" });
    return;
  }
  const priorScroll = host.msgs.scrollTop;
  const content = h("div", { class: "lang" });
  const shell = h("section", { class: "message-row assistant lang-review" },
    h("div", { class: "msg assistant lang-msg" }, content));
  host.msgs.appendChild(shell);
  const header = h("div", { class: "lang-sec", role: "status", text: t("panel.reviewChip") });
  const result = h("div", { class: "lang-save-note", role: "status" });
  const cardBody = h("div");
  let locked = false;
  const back = h("button", {
    class: "kbtn", type: "button", text: t("panelUI.back"),
    onclick: () => {
      if (locked) return;
      void stopSpeaking();
      shell.remove();
      host.msgs.scrollTop = priorScroll;
      document.getElementById("review-chip")?.focus({ preventScroll: true });
    },
  }) as HTMLButtonElement;
  content.append(h("div", { class: "lang-review-head" }, header, back), result, cardBody);
  let queue: ReviewItem[] = [];
  host.scrollSoon();

  function showFailure(e: unknown, retry: () => Promise<void>) {
    cardBody.replaceChildren(
      h("div", { class: "lang-save-note error", role: "alert", text: t("lang.reviewFailed", { err: String(e) }) }),
      h("button", { type: "button", class: "kbtn", text: t("panelUI.retry"), onclick: () => void retry() }),
    );
  }

  async function loadQueue() {
    cardBody.replaceChildren();
    try {
      queue = await invoke<ReviewItem[]>("lang_review_queue");
      await openNext();
    } catch (e) {
      showFailure(e, loadQueue);
    }
  }

  async function openNext() {
    if (!host.msgs.contains(shell)) return;
    cardBody.replaceChildren();
    header.textContent = queue.length ? t("panelUI.remaining", { n: queue.length }) : t("panelUI.done");
    const item = queue[0];
    if (!item) {
      back.focus({ preventScroll: true });
      host.scrollSoon();
      return;
    }
    try {
      const card = await invoke<LangCard>("lang_read_card", { path: item.path });
      if (!host.msgs.contains(shell)) return;
      if (card.kind !== "word") throw new Error(t("lang.reviewWordOnly"));
      showCard(item, card);
    } catch (e) {
      showFailure(e, openNext);
    }
    host.scrollSoon();
  }

  function showCard(item: ReviewItem, card: WordCard) {
    const ipa = phoneticRow(card.headword, {
      uk: card.phonetic?.uk ?? item.phUk ?? undefined,
      us: card.phonetic?.us ?? item.phUs ?? undefined,
    });
    const answer = h("div", { class: "lang-rev-back", hidden: true });
    const status = h("div", { class: "lang-save-note error", role: "alert" });
    const rate = h("span", { class: "lang-rev-rate", hidden: true });
    const flip = h("button", {
      class: "kbtn on", type: "button", text: t("panelUI.answer"), "aria-expanded": "false",
      onclick: () => {
        if (!answer.childElementCount) fillBack(answer, card);
        answer.hidden = !answer.hidden;
        rate.hidden = answer.hidden;
        flip.textContent = answer.hidden ? t("panelUI.answer") : t("lang.reviewHide");
        flip.setAttribute("aria-expanded", String(!answer.hidden));
        if (!answer.hidden) rate.scrollIntoView?.({ block: "nearest" });
      },
    }) as HTMLButtonElement;
    const buttons = [false, true].map((remembered) => h("button", {
      type: "button", class: remembered ? "kbtn on" : "kbtn",
      text: t(remembered ? "lang.reviewRemembered" : "lang.reviewForgot"),
      onclick: () => void grade(remembered),
    }) as HTMLButtonElement);

    async function grade(remembered: boolean) {
      if (locked || answer.hidden || queue[0] !== item || !host.msgs.contains(shell)) return;
      locked = true;
      for (const button of [...buttons, flip, back]) button.disabled = true;
      status.textContent = "";
      try {
        const saved = await invoke<ReviewItem>("lang_grade_card", { path: item.path, remembered });
        queue.shift();
        result.textContent = t("panelUI.nextDue", { word: item.headword, date: saved.due });
        for (const el of host.msgs.querySelectorAll<HTMLElement>(".lang-save-note")) {
          const entry = savedWords.get(el);
          if (entry?.path === item.path) showSavedDue(el, item.path, entry.word, saved.due);
        }
        void stopSpeaking();
        await openNext();
      } catch {
        status.textContent = t("panelUI.gradeFailed");
        status.scrollIntoView?.({ block: "nearest" });
      } finally {
        locked = false;
        for (const button of [...buttons, flip, back]) button.disabled = false;
      }
    }
    rate.append(...buttons);
    cardBody.replaceChildren(h("div", { class: "lang-word", text: card.headword }));
    if (ipa) cardBody.append(ipa);
    cardBody.append(answer, h("div", { class: "kbar" }, flip, rate), status);
    flip.focus({ preventScroll: true });
  }
  await loadQueue();
}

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
