import { readSettings } from './app/read-settings';
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { t } from "./app/locale";
import { stopSpeaking } from "./app/lang/speak";

export type Mode = "explain" | "lang";
export interface Submission {
  mode: Mode;
  text: string;
  background: boolean;
}

interface ComposerHost {
  hasAnswer: () => boolean;
  busy: () => Mode | null;
  ask: (submission: Submission) => void;
  stop: () => Promise<void>;
  review: () => Promise<void>;
  aboveLatest: () => void;
}

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

let noticeTimeout = 0;
export function notice(message: string): void {
  const banner = byId("panel-notice");
  banner.textContent = message;
  banner.hidden = false;
  window.clearTimeout(noticeTimeout);
  noticeTimeout = window.setTimeout(() => { banner.hidden = true; }, 4200);
}

export function bindComposer(host: ComposerHost) {
  const input = byId<HTMLTextAreaElement>("q");
  const send = byId<HTMLButtonElement>("send");
  const review = byId<HTMLButtonElement>("review-chip");
  const menu = byId("prompt-options");
  const toggle = byId("more-prompts");
  const badge = byId("requirement");
  const bg = byId("bg-link-toggle");
  const related = byId("related");
  const latest = byId("latest");
  const modes = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-mode]"));
  const prompts = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-require]"));
  const streams = { explain: byId("msgs"), lang: byId("lang-msgs") };
  const draft = () => ({ text: "", start: 0, end: 0, scroll: 0 });
  const drafts = { explain: draft(), lang: draft() };
  let mode: Mode = "explain";
  let requirement: HTMLButtonElement | null = null;
  let background = false;
  let composing = false;
  let changing = false;
  let stopping = false;
  let taskRevision = 0;

  let layoutFrame = 0;
  let measured: string | undefined;
  let restoreScroll: number | undefined;

  function scheduleLayout() {
    if (layoutFrame) return;
    layoutFrame = requestAnimationFrame(() => {
      layoutFrame = 0;
      if (measured !== input.value && input.clientWidth) {
        measured = input.value;
        const scroll = restoreScroll ?? input.scrollTop;
        restoreScroll = undefined;
        input.style.height = "auto";
        input.style.height = (input.scrollHeight + 1) + "px";
        input.scrollTop = scroll;
      }
      updateLatest();
    });
  }
  window.addEventListener("resize", () => { measured = undefined; scheduleLayout(); });

  function updateLatest() {
    const area = streams[mode];
    latest.hidden = area.scrollHeight - area.scrollTop - area.clientHeight < 48;
  }
  for (const stream of Object.values(streams)) {
    stream.addEventListener("scroll", updateLatest, { passive: true });
  }
  latest.onclick = () => {
    const area = streams[mode];
    area.scrollTop = area.scrollHeight;
    if (mode === "explain") host.aboveLatest();
    updateLatest();
  };

  function closeOptions() {
    menu.hidden = true;
    toggle.setAttribute("aria-expanded", "false");
  }

  function canSubmit() {
    return !!input.value.trim() || (mode === "explain" && !!requirement && host.hasAnswer());
  }

  function refresh() {
    const lang = mode === "lang";
    const busy = host.busy();
    for (const button of modes) {
      button.setAttribute("aria-pressed", String(mode === button.dataset.mode));
      button.toggleAttribute("data-busy", button.dataset.mode === busy);
      button.disabled = changing;
    }
    streams.explain.hidden = lang;
    streams.lang.hidden = !lang;
    byId("welcome").hidden = lang;
    byId("lang-welcome").hidden = !lang;
    byId("chips").hidden = lang;
    review.hidden = !lang;
    review.disabled = !!busy;
    for (const button of prompts) button.setAttribute("aria-pressed", String(requirement === button));
    bg.setAttribute("aria-pressed", String(background));
    badge.hidden = !requirement;
    related.hidden = !background;
    if (requirement) {
      const target = !input.value.trim() && host.hasAnswer() ? " · " + t("panelUI.target") : "";
      badge.textContent = requirement.textContent + target + " ×";
    }
    related.textContent = t("panelUI.background") + " ×";
    byId("requirements").hidden = lang || (!background && !requirement);
    input.placeholder = lang ? t("panelUI.lookup") : t("panel.askPlaceholder");
    input.setAttribute("aria-label", lang ? t("panelUI.lookup") : t("panel.askAria"));
    send.classList.toggle("stopping", !!busy);
    send.disabled = stopping || changing || (!busy && !canSubmit());
    send.title = stopping ? t("panel.cancelling") : busy ? t("panelUI.stop") : t("panel.sendAria");
    send.setAttribute("aria-label", send.title);
    scheduleLayout();
  }

  function applyMode(next: Mode) {
    if (mode !== next) {
      drafts[mode] = {
        text: input.value, start: input.selectionStart, end: input.selectionEnd, scroll: input.scrollTop,
      };
      if (mode === "lang") void stopSpeaking();
      mode = next;
      const saved = drafts[next];
      input.value = saved.text;
      input.setSelectionRange(saved.start, saved.end);
      restoreScroll = saved.scroll;
      measured = undefined;
      closeOptions();
    }
    refresh();
  }

  async function selectMode(next: Mode) {
    if (mode === next || changing) return mode === next;
    changing = true;
    const revision = ++taskRevision;
    refresh();
    try {
      await invoke("update_settings", { settingName: "capture_task", value: next });
      if (revision === taskRevision) applyMode(next);
      return revision === taskRevision;
    } catch {
      notice(t("panelUI.failed"));
      return false;
    } finally {
      changing = false;
      refresh();
    }
  }
  function navigate(e: KeyboardEvent, buttons: HTMLButtonElement[]) {
    if (e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
    const index = buttons.indexOf(e.target as HTMLButtonElement);
    if (index < 0) return;
    const horizontal = buttons === modes;
    const prev = horizontal ? "ArrowLeft" : "ArrowUp";
    const next = horizontal ? "ArrowRight" : "ArrowDown";
    if (![prev, next, "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    const n = buttons.length;
    const target = buttons[e.key === "Home" ? 0 : e.key === "End" ? n - 1 :
      (index + (e.key === prev ? -1 : 1) + n) % n];
    target.focus();
    if (horizontal) target.click();
  }
  byId("panel-modes").onkeydown = (e) => navigate(e, modes);
  for (const button of modes) button.onclick = async () => {
    await selectMode(button.dataset.mode as Mode);
    if (document.activeElement === document.body) modes.find(b => b.dataset.mode === mode)?.focus();
  };
  void listen<{ task: string }>("t03-capture-task", ({ payload }) => {
    taskRevision++;
    applyMode(payload.task === "lang" ? "lang" : "explain");
  });
  void readSettings().then((settings) => {
    if (!taskRevision) applyMode(settings.capture_task === "lang" ? "lang" : "explain");
  }).catch(() => notice(t("panelUI.failed")));

  function resetOptions() {
    requirement = null;
    background = false;
    closeOptions();
    refresh();
  }

  const options = Array.from(menu.querySelectorAll("button"));
  menu.onkeydown = (e) => navigate(e, options);
  toggle.onkeydown = (e) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    if (menu.hidden) toggle.click();
    options[e.key === "ArrowUp" ? options.length - 1 : 0]?.focus();
  };
  document.addEventListener("focusin", (e) => {
    if (!menu.hidden && e.target !== toggle && !menu.contains(e.target as Node)) closeOptions();
  });
  toggle.onclick = () => {
    menu.hidden = !menu.hidden;
    toggle.setAttribute("aria-expanded", String(!menu.hidden));
    if (!menu.hidden) menu.querySelector("button")?.focus();
  };
  document.addEventListener("click", (ev) => {
    if (!(ev.target as Element).closest("#more-prompts, #prompt-options")) closeOptions();
  });
  for (const button of prompts) button.onclick = () => {
    requirement = requirement === button ? null : button;
    closeOptions();
    input.focus();
    refresh();
  };
  badge.onclick = () => { requirement = null; refresh(); input.focus(); };
  bg.onclick = related.onclick = () => {
    background = !background;
    closeOptions();
    refresh();
    input.focus();
  };

  review.onclick = async () => {
    review.disabled = true;
    try { await host.review(); }
    finally { review.disabled = !!host.busy(); }
  };

  function submit() {
    if (composing || changing || stopping || host.busy() || !canSubmit()) return;
    const instructions: Record<string, string> = {
      explain: t("panel.chip.explain"), analogy: t("panel.chip.analogy"),
      summary: t("panel.chip.summary"), quiz: t("panel.chip.quiz"),
      memorize: t("panel.chip.memorize"), resources: t("panel.chip.resources"),
    };
    const prompt = mode === "explain" && requirement ? instructions[requirement.dataset.require!] : "";
    const text = [prompt, input.value.trim()].filter(Boolean).join("\n");
    const submission = { mode, text, background: mode === "explain" && background };
    input.value = "";
    drafts[mode] = draft();
    if (mode === "explain") resetOptions();
    host.ask(submission);
    refresh();
  }

  input.oninput = refresh;
  input.addEventListener("compositionstart", () => { composing = true; });
  input.addEventListener("compositionend", () => { composing = false; refresh(); });
  input.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || e.isComposing || e.keyCode === 229 || composing || e.shiftKey) return;
    e.preventDefault();
    if (!e.repeat) submit();
  });
  send.onclick = async (event) => {
    // The second click of a double-click on Send must never stop the new answer.
    if (event.detail > 1 || composing) return;
    if (!host.busy()) { submit(); return; }
    stopping = true;
    refresh();
    try { await host.stop(); }
    catch { notice(t("panelUI.failed")); }
    finally { stopping = false; refresh(); }
  };
  refresh();
  return {
    mode: () => mode,
    selectMode,
    resetOptions,
    refresh,
    updateLatest,
    hasDraft: () => !!input.value.trim() || !!drafts[mode === "lang" ? "explain" : "lang"].text.trim(),
    dismiss: () => {
      if (menu.hidden) return false;
      closeOptions();
      toggle.focus();
      return true;
    },
    insert: (text: string) => {
      input.value = input.value.trim() ? input.value + "\n" + text : text;
      refresh();
      input.focus();
      input.setSelectionRange(input.value.length, input.value.length);
    },
  };
}
