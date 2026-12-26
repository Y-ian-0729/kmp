import { readSettings } from '../read-settings';
// 主对话只保存在窗口内存中。切换页面时 Router 暂时移走整页，
// 只有明确保存过的回答才会写入知识库。
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { StreamRenderer } from "../../stream-render";
import { createIcon, type IconName } from "../icons";
import { staggerEnter } from "../stagger";
import { bindImagePreview } from "../image-lightbox";
import { openSavedCard, practiceRecall } from "../learning";
import { getPlatform, isAndroidSync } from "../platform";
import { errText, t } from "../locale";
import "../../mainchat-redesign.css";

interface Attachment {
  original: string;
  request: string;
  filename: string;
}

interface Draft {
  text: string;
  image: Attachment | null;
  analogy: boolean;
}

interface Turn {
  role: "user" | "assistant";
  content: string;
}

interface Pending {
  round: number;
  draft: Draft;
  question: string;
  historyLength: number;
  text: HTMLElement;
  renderer?: StreamRenderer;
  note: HTMLElement;
  status: HTMLElement;
  actions: HTMLElement;
  stopping: boolean;
  dispatched?: Promise<void>;
}

interface ChunkPayload {
  round: number;
  text: string;
  done: boolean;
  error?: boolean;
}

interface DonePayload {
  round: number;
  ok: boolean;
  answer?: string;
  keyPoints?: string[];
  terms?: string[];
  cardDomain?: string;
  followups?: string[];
  reason?: string;
  errCode?: string;
  errField?: string;
}

interface SavedCard {
  code: string;
  reused: boolean;
  image_missing?: boolean;
}

interface KeyStatus {
  ok: boolean;
  judge_needs_key?: boolean;
  judge_configured?: boolean;
  search_needs_key?: boolean;
  search_configured?: boolean;
  search_enabled?: boolean;
}

const CLEAR_EVENT = "kmp-mainchat-clear";
const MAX_SEND_SIDE = 1600;
let nextRound = Date.now();

function element<K extends keyof HTMLElementTagNameMap>(tag: K, className: string, text?: string) {
  const el = document.createElement(tag);
  el.className = className;
  if (text) el.textContent = text;
  return el;
}

function button(className: string, text: string, icon?: IconName): HTMLButtonElement {
  const btn = element("button", className, text);
  btn.type = "button";
  if (icon) btn.prepend(createIcon(icon, "mainchat-icon"));
  return btn;
}

function bindSubmit(input: HTMLTextAreaElement, submit: () => void): void {
  input.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.shiftKey || event.isComposing || event.keyCode === 229) return;
    event.preventDefault();
    if (!event.repeat) submit();
  });
}

function preview(src: string, inDialog = false): HTMLImageElement {
  const img = document.createElement("img");
  img.src = src;
  img.alt = t("mainchat.renderAttach.01");
  if (inDialog) {
    // 原生对话框会遮住挂在 body 上的图片预览，在对话框内直接放大。
    img.tabIndex = 0;
    img.setAttribute("role", "button");
    img.setAttribute("aria-expanded", "false");
    img.addEventListener("click", () => {
      const expanded = img.parentElement?.classList.toggle("is-expanded");
      img.setAttribute("aria-expanded", String(!!expanded));
    });
    img.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        img.click();
      }
    });
  } else bindImagePreview(img);
  return img;
}

function thumbnail(src: string, remove: () => void, inDialog = false): HTMLElement {
  const thumb = element("div", "mainchat-attach-thumb");
  const del = button("mainchat-remove", "×");
  del.setAttribute("aria-label", t("mainchat.renderAttach.02"));
  del.addEventListener("click", remove);
  thumb.append(preview(src, inDialog), del);
  return thumb;
}

export class MainChat {
  private turns: Turn[] = [];
  private pending: Pending | null = null;
  private listeners: Promise<boolean> | null = null;
  private unlisteners: Array<() => void> = [];
  private disposed = false;
  private keyStatus: KeyStatus | null = null;
  private settingsVersion = 0;
  private image: Attachment | null = null;
  private imageRead: FileReader | null = null;
  private imageError = false;
  private follow = true;
  private lastTop = 0;
  private scrollFrame = 0;
  private observer?: ResizeObserver;
  private toastTimer = 0;
  private dialog?: HTMLDialogElement;
  private onClearEvent = () => {
    if (this.root.isConnected) this.openClearDialog();
  };

  private empty = element("div", "mainchat-empty");
  private capture = button("mainchat-sub", "");
  private modeLabel = "";
  private keyLabel = "";
  private onKeyChange = (event: Event) => {
    const label = (event as CustomEvent<string>).detail;
    if (typeof label === "string" && label.trim()) {
      this.keyLabel = label.trim();
      this.paintCapture();
    }
  };
  private banner = element("div", "mainchat-keybanner");
  private samples = element("div", "mainchat-samples");
  private thread = element("div", "mainchat-thread");
  private inner = element("div", "mainchat-thread-inner");
  private dock = element("div", "mainchat-dock");
  private composer = element("div", "mainchat-composer");
  private attach = element("div", "mainchat-attach-row");
  private input = element("textarea", "mainchat-input");
  private analogy = button("mainchat-ghost mainchat-analogy", t("chatUI.analogy"), "sparkle");
  private send = button("mainchat-send", "");
  private latest = button("mainchat-latest", t("chatUI.latest"), "chevron");
  private toastEl = element("div", "mainchat-toast");

  constructor(private root: HTMLElement) {
    performance.mark("mainchat-page-load-start");
    this.render();
    window.addEventListener(CLEAR_EVENT, this.onClearEvent);
    window.addEventListener("kmp-hotkey-changed", this.onKeyChange);
    this.resume();
    requestAnimationFrame(() => {
      performance.mark("mainchat-page-load-end");
      const m = performance.measure("mainchat-page-load", "mainchat-page-load-start", "mainchat-page-load-end");
      if (m) document.documentElement.dataset.pageLoadMs = m.duration.toFixed(0);
    });
  }

  private render(): void {
    const page = element("div", "page page-mainchat");
    const wrap = element("div", "mainchat");
    const brand = element("div", "mainchat-illustration");
    brand.setAttribute("aria-hidden", "true");
    this.capture.addEventListener("click", () => window.dispatchEvent(new Event("kmp-capture-guide")));
    this.banner.hidden = this.capture.hidden = true;
    this.renderComposer();
    for (const [text, icon] of [[t("mainchat.SAMPLES.01"), "question"], [t("mainchat.SAMPLES.02"), "network"]] as const) {
      const sample = this.sample(text);
      sample.prepend(createIcon(icon, "mainchat-icon"));
      this.samples.append(sample);
    }
    this.empty.append(brand, element("h2", "mainchat-greet", t("mainchat.renderEmpty.01")),
      this.banner, this.composer, this.samples, this.capture);
    this.thread.hidden = this.dock.hidden = this.latest.hidden = true;
    this.thread.tabIndex = 0;
    this.thread.append(this.inner);
    this.thread.addEventListener("scroll", () => {
      if (!this.thread.isConnected || this.thread.hidden) return;
      // 代码滚到底部后，图片或下一段文字可能比 scroll 事件更早出现。
      // 如果位置还在上次写入的地方，就不能把增长的高度当作用户主动上滚。
      if (this.follow && this.thread.scrollTop === this.lastTop) return;
      this.lastTop = this.thread.scrollTop;
      const gap = this.thread.scrollHeight - this.thread.clientHeight - this.lastTop;
      this.follow = gap <= 20;
      this.latest.hidden = this.follow;
    });
    this.latest.addEventListener("click", () => {
      this.follow = this.latest.hidden = true;
      this.scrollIfFollowing();
    });
    if (typeof ResizeObserver !== "undefined") {
      this.observer = new ResizeObserver(() => this.scrollIfFollowing());
      this.observer.observe(this.inner);
      this.observer.observe(this.thread);
    }
    this.dock.append(this.latest, element("div", "mainchat-dock-hint", t("mainchat.renderDock.01")));
    wrap.append(this.empty, this.thread, this.dock);
    this.toastEl.setAttribute("role", "status");
    page.append(wrap, this.toastEl);
    this.root.replaceChildren(page);
    staggerEnter(Array.from(this.samples.children) as HTMLElement[], 40);
  }

  private sample(text: string): HTMLButtonElement {
    const btn = button("mainchat-sample", text);
    btn.addEventListener("click", () => {
      const apply = () => this.setInput(text);
      if (!this.input.value.trim()) apply();
      else this.confirm(t("chatUI.preview"), text, t("chatUI.replace"), apply);
    });
    return btn;
  }

  private renderComposer(): void {
    this.attach.hidden = true;
    this.attach.setAttribute("role", "status");
    this.input.rows = 1;
    this.input.placeholder = t("chatUI.placeholder");
    this.input.setAttribute("aria-label", t("mainchat.renderComposer.03"));
    const bar = element("div", "mainchat-bar");
    const file = document.createElement("input");
    file.type = "file";
    file.accept = "image/png,image/jpeg,image/webp,image/gif,image/bmp";
    file.hidden = true;
    const add = button("mainchat-ghost mainchat-add", t("chatUI.addImage"), "image");
    add.addEventListener("click", () => file.click());
    file.addEventListener("change", () => {
      const image = file.files?.[0];
      file.value = "";
      if (image) this.readImage(image);
    });
    this.analogy.setAttribute("aria-pressed", "false");
    this.analogy.addEventListener("click", () => {
      this.analogy.setAttribute("aria-pressed", String(!this.wantsAnalogy()));
      this.input.focus();
    });
    const hint = element("small", "mainchat-send-hint", t("chatUI.enter"));
    hint.append(element("span", "", " · " + t("shell.newline")));
    void getPlatform().then(() => {
      hint.hidden = isAndroidSync();
      add.title = isAndroidSync() ? t("mainchat.PASTE_TOAST_ANDROID.01") : t("mainchat.PASTE_TOAST_DESKTOP.01");
    });
    bar.append(file, add, this.analogy, hint, this.send);
    this.composer.append(this.attach, this.input, bar);
    let lastClick = -Infinity;
    this.send.addEventListener("click", (event) => {
      // 同一位置的二连击不能既发出问题又立刻停掉它。
      if (event.detail > 1 || (event.detail > 0 && performance.now() - lastClick < 350)) return;
      lastClick = performance.now();
      if (this.pending) void this.stop();
      else this.submit();
    });
    bindSubmit(this.input, () => this.submit());
    // 首次聚焦时预热公式与 Markdown 库，失败时由提问流程重试并给出反馈。
    this.input.addEventListener("focus", () => {
      void import("../../stream-render").catch(err => console.warn("[mainchat] preload", err));
    }, { once: true });
    this.input.addEventListener("input", () => {
      this.grow();
      this.syncButtons();
    });
    this.input.addEventListener("paste", (event) => {
      const item = Array.from(event.clipboardData?.items ?? []).find((it) => it.type.startsWith("image/"));
      const image = item?.getAsFile();
      if (image) {
        event.preventDefault();
        this.readImage(image);
      }
    });
    // 拖放范围覆盖整个聊天页，方便从文件管理器拖入截图。文字拖动仍按浏览器原有方式处理。
    const drop = element("div", "mainchat-drop", t("shell.drop"));
    drop.prepend(createIcon("image", "mainchat-icon"));
    drop.hidden = true;
    this.composer.append(drop);
    if ("__TAURI_INTERNALS__" in window) void this.bindNativeDrop(drop);
    this.root.addEventListener("dragover", event => {
      if (!event.dataTransfer?.types.includes("Files")) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
      drop.hidden = false;
    });
    this.root.addEventListener("dragleave", event => {
      if (!this.root.contains(event.relatedTarget as Node | null)) drop.hidden = true;
    });
    this.root.addEventListener("drop", event => {
      drop.hidden = true;
      const files = event.dataTransfer?.files;
      if (!files?.length) return;
      event.preventDefault();
      const image = Array.from(files).find(f => f.type.startsWith("image/"));
      this.readImage(image ?? files[0]);
      this.input.focus();
    });
    this.syncButtons();
  }

  private wantsAnalogy(): boolean {
    return this.analogy.getAttribute("aria-pressed") === "true";
  }

  private setInput(text: string): void {
    this.input.value = text;
    this.grow();
    this.syncButtons();
    this.input.focus();
    this.input.setSelectionRange(text.length, text.length);
  }

  private grow(): void {
    this.input.style.height = "auto";
    this.input.style.height = Math.max(34, Math.min(this.input.scrollHeight, 136)) + "px";
  }

  appendQuote(text: string): void {
    if (!text.trim()) return;
    this.setInput(this.input.value + (this.input.value ? "\n\n" : "") + text);
  }

  hasSession(): boolean {
    return !!(this.pending || this.inner.childElementCount || this.image || this.imageRead ||
      this.imageError || this.input.value || this.wantsAnalogy());
  }

  resume(): void {
    this.grow();
    const drop = this.composer.querySelector<HTMLElement>(".mainchat-drop");
    if (drop) drop.hidden = true;
    if (this.follow) this.scrollIfFollowing();
    else this.thread.scrollTop = this.lastTop;
    const version = ++this.settingsVersion;
    void invoke<KeyStatus>("key_status").then((status) => {
      if (version !== this.settingsVersion || !status?.ok) return;
      this.keyStatus = status;
      this.showConfig();
    }).catch((err) => console.warn("[mainchat] key_status", err));
    void readSettings().then((settings) => {
      if (version !== this.settingsVersion) return;
      const { hotkey, lasso_mode: mode } = settings;
      if (mode !== "free" && mode !== "rect" && mode !== "ellipse") return;
      const choices = {
        free: t("settings.field.lasso_mode.opt.free"),
        rect: t("settings.field.lasso_mode.opt.rect"),
        ellipse: t("settings.field.lasso_mode.opt.ellipse"),
      };
      this.modeLabel = choices[mode];
      this.keyLabel = typeof hotkey === "string" ? hotkey : "";
      this.paintCapture();
    }).catch((err) => console.warn("[mainchat] get_settings", err));
  }

  private paintCapture(): void {
    if (!this.modeLabel) return;
    const key = isAndroidSync() ? "" : this.keyLabel;
    this.capture.replaceChildren(createIcon("region", "mainchat-icon"),
      key ? t("shell.hotkey", { key }) : t("learn.capture"));
    this.capture.title = t("chatUI.capture", { key, mode: this.modeLabel }).trim();
    this.capture.hidden = false;
  }

  private needsConfig(): boolean {
    return !!this.keyStatus?.judge_needs_key && !this.keyStatus.judge_configured;
  }

  private showConfig(): void {
    this.banner.replaceChildren();
    const judge = this.needsConfig();
    const search = this.keyStatus?.search_enabled && this.keyStatus.search_needs_key && !this.keyStatus.search_configured;
    this.banner.hidden = !judge && !search;
    if (this.banner.hidden) return;
    const links = element("div", "mainchat-keybanner__actions");
    if (judge) {
      this.banner.append(element("div", "mainchat-keybanner__head", t("chatUI.setupHint")));
      links.append(this.configLink("judge_api_key"));
    }
    if (search) {
      this.banner.append(element("div", "mainchat-keybanner__why", t("mainchat.renderKeyBanner.06")));
      links.append(this.configLink("search_api_key"));
    }
    if (judge) {
      const study = button("mainchat-ghost", t("chatUI.read"), "book");
      study.addEventListener("click", () => { window.location.hash = "#/study"; });
      links.append(study);
    }
    this.banner.append(links);
  }

  private configLink(field: string): HTMLButtonElement {
    const btn = button("mainchat-keybanner__go", field === "search_api_key" ? t("chatUI.search") : t("chatUI.setup"));
    btn.dataset.keyGo = field;
    btn.addEventListener("click", () => { window.location.hash = "#/settings?focus=" + field; });
    return btn;
  }

  // 先订阅再发起请求。初始化失败时不发送，下一次手动重试会重新订阅。
  private async wireEvents(): Promise<boolean> {
    const result = await Promise.allSettled([
      listen<ChunkPayload>("mainchat-chunk", ({ payload }) => {
        const p = this.current(payload.round);
        if (!p || payload.done || payload.error || !payload.text) return;
        p.status.hidden = true;
        p.renderer?.append(payload.text);
        this.scrollIfFollowing();
      }),
      listen<DonePayload>("mainchat-done", ({ payload }) => {
        const p = this.current(payload.round);
        if (p) this.finish(p, payload);
      }),
      listen<{ round: number; text: string }>("mainchat-note", ({ payload }) => {
        const p = this.current(payload.round);
        if (p) p.note.textContent = payload.text;
      }),
    ]);
    const ok = !this.disposed && result.every((r) => r.status === "fulfilled");
    for (const r of result) {
      if (r.status === "rejected") console.warn("[mainchat] listen", r.reason);
      else if (ok) this.unlisteners.push(r.value);
      else r.value();
    }
    return ok;
  }

  private current(round: number): Pending | null {
    return this.pending?.round === round && !this.pending.stopping ? this.pending : null;
  }

  private submit(): void {
    const text = this.input.value.trim();
    if (this.pending || this.imageRead || this.imageError || (!text && !this.image)) return;
    void this.ask({ text, image: this.image, analogy: this.wantsAnalogy() });
  }

  private async ask(draft: Draft, retryHistoryLength?: number): Promise<void> {
    if (this.pending || this.disposed) return;
    if (this.needsConfig()) {
      this.showConfig();
      this.banner.querySelector("button")?.focus();
      this.toast(t("chatUI.setupHint"));
      return;
    }
    if (this.thread.hidden) {
      this.empty.hidden = true;
      this.thread.hidden = this.dock.hidden = false;
      this.dock.insertBefore(this.composer, this.dock.lastElementChild);
      this.dock.insertBefore(this.banner, this.composer);
      this.input.placeholder = t("chatUI.follow");
    }
    // 重试和修改问题用原问题的副本，不能动用户在底部写好的下一条。
    if (retryHistoryLength === undefined) {
      this.image = null;
      this.renderAttachment();
      this.analogy.setAttribute("aria-pressed", "false");
      this.setInput("");
    }
    const question = [draft.text, draft.analogy ? t("chatUI.analogyRequest") : ""].filter(Boolean).join("\n");
    const historyLength = retryHistoryLength ?? this.turns.length;
    const p = this.begin(draft, question, historyLength);
    this.pending = p;
    this.syncButtons();
    this.follow = this.latest.hidden = true;
    // 草稿清空时输入框会缩短，先对齐本题，再跟随后续的异步渲染。
    this.scrollToEnd();
    this.scrollIfFollowing();
    try {
      this.listeners ??= this.wireEvents();
      const [listening, { StreamRenderer }] = await Promise.all([this.listeners, import("../../stream-render")]);
      if (!listening) {
        this.listeners = null;
        throw new Error(t("chatUI.unavailable"));
      }
      if (!this.current(p.round)) return;
      p.renderer = new StreamRenderer(p.text);
      p.dispatched = invoke<void>("mainchat_ask", {
        round: p.round, question, imageDataUrl: draft.image?.request ?? null,
        history: this.turns.slice(0, historyLength),
      });
      await p.dispatched;
    } catch (err) {
      if (this.current(p.round)) this.finish(p, { round: p.round, ok: false, reason: errText(err) });
    }
  }

  private begin(draft: Draft, question: string, historyLength: number): Pending {
    const row = element("div", "mainchat-msg-user");
    const bubble = element("div", "mainchat-bubble");
    if (draft.image) bubble.append(preview(draft.image.original));
    if (draft.text) bubble.append(draft.text);
    if (draft.analogy) bubble.append(element("small", "mainchat-request", t("chatUI.analogy")));
    const edit = button("mainchat-question-edit mainchat-ghost", "", "edit");
    edit.setAttribute("aria-label", t("chatUI.edit"));
    edit.title = t("chatUI.edit");
    edit.disabled = true;
    edit.onclick = () => this.editQuestion(draft, historyLength);
    row.append(edit, bubble);
    const body = element("article", "mainchat-msg-ai");
    const author = element("div", "mainchat-avatar", t("chatUI.author"));
    author.prepend(createIcon("sparkle", "mainchat-icon"));
    const text = element("div", "mainchat-text");
    const status = element("div", "mainchat-status", t("chatUI.wait"));
    status.setAttribute("role", "status");
    status.toggleAttribute("data-pending", true);
    const note = element("div", "mainchat-note");
    const actions = element("div", "mainchat-actions");
    actions.setAttribute("aria-live", "polite");
    actions.hidden = true;
    body.append(author, text, status, note, actions);
    this.inner.append(row, body);
    return { round: ++nextRound, draft, question, historyLength, text, status, note, actions, stopping: false };
  }

  private async cancel(p: Pending): Promise<void> {
    if (!p.dispatched) return;
    // 让后台先登记这轮编号，再发出停止。停止前已在路上的内容由 current() 过滤。
    await p.dispatched;
    await invoke("mainchat_cancel", { round: p.round });
  }

  private async stop(): Promise<void> {
    const p = this.pending;
    if (!p || p.stopping) return;
    p.stopping = true;
    p.status.hidden = false;
    p.status.textContent = t("chatUI.stopping");
    this.syncButtons();
    let reason = t("chatUI.stopped");
    try {
      await this.cancel(p);
    } catch {
      reason = t("chatUI.stopUncertain");
    }
    if (this.pending === p) this.finish(p, { round: p.round, ok: false, reason });
  }

  private finish(p: Pending, result: DonePayload): void {
    this.pending = null;
    const partial = p.renderer?.visibleText.trim() ?? "";
    const answer = p.renderer?.finish(result.ok ? result.answer ?? partial : "") ?? "";
    p.status.removeAttribute("data-pending");
    p.actions.hidden = false;
    if (answer) {
      p.status.hidden = true;
      for (const code of p.text.querySelectorAll("pre > code")) {
        const pre = code.parentElement!;
        const group = element("div", "mainchat-code");
        pre.before(group);
        group.append(pre, this.copyButton(code.textContent ?? ""));
      }
      this.turns.push(
        { role: "user", content: p.question || t("chatUI.imageQuestion") },
        { role: "assistant", content: answer },
      );
      const quiz = button("mainchat-ghost mainchat-quiz", t("chatUI.quiz"), "question");
      quiz.addEventListener("click", () => practiceRecall(p.question || t("chatUI.imageQuestion"), answer));
      p.actions.append(this.saveButton(p, answer, result), quiz, this.copyButton(answer));
      const suggestions = (result.followups ?? []).filter((s) => s.trim()).slice(0, 2);
      if (suggestions.length) {
        const follow = element("div", "mainchat-samples mainchat-followups");
        for (const text of suggestions) follow.append(this.sample(text));
        this.inner.append(follow);
      }
    } else {
      // 失败或停止都保留已读部分，但不把半截回答加入上下文或提供保存。
      p.status.hidden = false;
      p.status.textContent = result.reason || t("mainchat.onDone.01");
      if (!p.stopping) p.status.classList.add("mainchat-text--error");
      if (result.errCode === "no_key") {
        p.actions.append(this.configLink(result.errField === "search_api_key" ? "search_api_key" : "judge_api_key"));
      }
      const retry = button("mainchat-retry", t("chatUI.retry"), "refresh");
      const edit = button("mainchat-edit mainchat-ghost", t("chatUI.edit"), "edit");
      retry.addEventListener("click", () => void this.ask(p.draft, p.historyLength));
      edit.addEventListener("click", () => this.editQuestion(p.draft, p.historyLength));
      p.actions.append(retry, edit);
      if (partial) p.actions.append(this.copyButton(partial));
    }
    this.syncButtons();
    this.scrollIfFollowing();
  }

  private saveButton(p: Pending, answer: string, meta: DonePayload): HTMLButtonElement {
    const btn = button("mainchat-save", t("chatUI.save"), "bookmark");
    const feedback = element("div", "mainchat-save-feedback");
    feedback.setAttribute("role", "status");
    p.actions.after(feedback);
    let saved: SavedCard | undefined;
    btn.addEventListener("click", async () => {
      if (btn.disabled) return;
      btn.disabled = true;
      try {
        if (saved) {
          await openSavedCard(saved.code);
          return;
        }
        btn.replaceChildren(createIcon("clock", "mainchat-icon"), t("chatUI.saving"));
        feedback.replaceChildren();
        const result = await invoke<SavedCard>("mainchat_save_card", {
          question: p.question, answer, imageDataUrl: p.draft.image?.original ?? null,
          keyPoints: meta.keyPoints ?? [], terms: meta.terms ?? [], cardDomain: meta.cardDomain ?? "",
        });
        if (!result?.code) throw new Error(t("chatUI.unknownSave"));
        saved = result;
        btn.classList.add("is-saved");
        btn.replaceChildren(createIcon("check", "mainchat-icon"), saved.reused ? t("chatUI.existing") : t("chatUI.saved"));
        if (saved.image_missing && p.draft.image) {
          const download = element("a", "mainchat-download", t("chatUI.download"));
          download.href = p.draft.image.original;
          download.download = p.draft.image.filename;
          feedback.append(t("chatUI.missingImage"), " ", download);
        }
      } catch (err) {
        if (saved) this.toast(errText(err));
        else {
          btn.replaceChildren(createIcon("refresh", "mainchat-icon"), t("chatUI.retrySave"));
          feedback.textContent = t("mainchat.renderSaveButton.06", { e: errText(err) });
        }
      } finally {
        btn.disabled = false;
      }
    });
    return btn;
  }

  private copyButton(text: string): HTMLButtonElement {
    const btn = button("mainchat-ghost mainchat-copy", "", "copy");
    btn.title = t("mainchat.renderCopyButton.01");
    btn.setAttribute("aria-label", btn.title);
    btn.addEventListener("click", async () => {
      try {
        if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(text);
        else await invoke("copy_text", { text });
        btn.replaceChildren(createIcon("check", "mainchat-icon"));
        btn.title = t("shell.copyDone");
        this.toast(t("mainchat.renderCopyButton.02"));
        window.setTimeout(() => {
          btn.replaceChildren(createIcon("copy", "mainchat-icon"));
          btn.title = t("mainchat.renderCopyButton.01");
        }, 1800);
      } catch {
        this.toast(t("mainchat.renderCopyButton.03"));
      }
    });
    return btn;
  }

  private async bindNativeDrop(drop: HTMLElement) {
    try {
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      const off = await getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (this.disposed || !this.root.isConnected || document.querySelector('dialog[open], [aria-modal="true"]:not([hidden])')) {
          drop.hidden = true;
          return;
        }
        const show = payload.type === "enter" || payload.type === "over";
        if (drop.hidden === show) drop.hidden = !show;
        if (payload.type !== "drop") return;
        const path = payload.paths.find(p => /\.(png|jpe?g|webp|gif|bmp)$/i.test(p));
        this.readImage(path ?? "");
        this.input.focus();
      });
      if (this.disposed) off();
      else this.unlisteners.push(off);
    } catch (err) {
      console.warn("[mainchat] drag/drop", err);
    }
  }

  private readImage(source: File | string): void {
    this.imageRead?.abort();
    this.imageError = false;
    const reader = new FileReader();
    this.imageRead = reader;
    this.renderAttachment();
    const fail = () => {
      if (this.imageRead !== reader) return;
      this.imageRead = null;
      this.imageError = true;
      this.renderAttachment();
    };
    reader.onerror = fail;
    const filename = typeof source === "string" ? source.split(/[\\/]/).pop()! : source.name || "KMP." + source.type.slice(6);
    const load = (file: File) => {
      if (this.imageRead !== reader) return;
      if (file.size === 0 || !/^image\/(jpeg|png|webp|gif|bmp)$/.test(file.type)) return fail();
      reader.readAsDataURL(file);
    };
    reader.onload = async () => {
      try {
        const original = String(reader.result);
        const request = await this.decodeImage(original);
        if (this.imageRead !== reader) return;
        this.image = { original, request, filename };
        this.imageRead = null;
        this.renderAttachment();
      } catch {
        fail();
      }
    };
    try {
      if (typeof source !== "string") return load(source);
      if (!source) return fail();
      const extension = filename.split(".").pop()!.toLowerCase();
      const type = "image/" + (extension === "jpg" ? "jpeg" : extension);
      void invoke<ArrayBuffer>("mainchat_drop_image", { path: source })
        .then(bytes => load(new File([bytes], filename, { type }))).catch(fail);
    } catch {
      fail();
    }
  }

  private async decodeImage(raw: string): Promise<string> {
    const img = new Image();
    img.src = raw;
    await img.decode();
    const max = Math.max(img.naturalWidth, img.naturalHeight);
    if (!max) throw new Error(t("mainchat.loadImage.01"));
    if (max <= MAX_SEND_SIDE && /^data:image\/(png|jpeg);/.test(raw)) return raw;
    const scale = Math.min(1, MAX_SEND_SIDE / max);
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error(t("mainchat.loadImage.01"));
    ctx.fillStyle = "#fff";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    const result = canvas.toDataURL("image/jpeg", 0.92);
    if (!result.startsWith("data:image/")) throw new Error(t("mainchat.loadImage.01"));
    return result;
  }

  private renderAttachment(): void {
    this.attach.replaceChildren();
    if (this.image) {
      this.attach.append(thumbnail(this.image.original, () => {
        this.image = null;
        this.renderAttachment();
      }));
    }
    if (this.imageRead || this.imageError) {
      const cancel = button("mainchat-ghost mainchat-cancel-read", t("mainchat.openClearDialog.06"));
      cancel.addEventListener("click", () => {
        this.imageRead?.abort();
        this.imageRead = null;
        this.imageError = false;
        this.renderAttachment();
        this.input.focus();
      });
      this.attach.append(this.imageRead ? t("chatUI.reading") : t("mainchat.loadImage.01"), cancel);
    }
    this.attach.hidden = !this.attach.childNodes.length;
    this.syncButtons();
  }

  private syncButtons(): void {
    const busy = !!this.pending;
    const stopping = !!this.pending?.stopping;
    this.composer.classList.toggle("is-answering", busy);
    const label = busy ? (stopping ? t("chatUI.stopping") : t("chatUI.stop"))
      : this.imageRead ? t("chatUI.reading") : t("mainchat.renderComposer.05");
    if (this.send.title !== label) {
      this.send.title = label;
      this.send.setAttribute("aria-label", label);
      this.send.classList.toggle("is-stop", busy);
      this.send.replaceChildren(busy ? element("span", "mainchat-stop") : createIcon("send", "mainchat-icon"));
      for (const btn of this.inner.querySelectorAll<HTMLButtonElement>(".mainchat-edit, .mainchat-retry, .mainchat-question-edit")) {
        btn.disabled = busy;
      }
    }
    this.send.disabled = busy ? stopping : !!this.imageRead || this.imageError || !(this.input.value.trim() || this.image);
  }

  private scrollIfFollowing(): void {
    if (this.scrollFrame || !this.follow || this.disposed) return;
    this.scrollFrame = requestAnimationFrame(() => {
      this.scrollFrame = 0;
      this.scrollToEnd();
    });
  }

  private scrollToEnd(): void {
    if (!this.follow || !this.thread.isConnected || this.thread.hidden) return;
    this.thread.scrollTop = this.thread.scrollHeight;
    this.lastTop = this.thread.scrollTop;
  }

  private confirm(title: string, description: string, label: string, apply: () => void, danger = false) {
    this.dialog?.remove();
    const trigger = document.activeElement;
    const dialog = element("dialog", "mainchat-dialog");
    this.dialog = dialog;
    dialog.setAttribute("aria-label", title);
    const body = element("div", "mainchat-dialog-body", description);
    const actions = element("div", "mainchat-dialog-actions");
    const cancel = button("mainchat-ghost", t("mainchat.openClearDialog.06"));
    const ok = button(danger ? "mainchat-danger" : "mainchat-save", label);
    const close = () => {
      if (dialog.open && typeof dialog.close === "function") dialog.close();
      dialog.remove();
      if (this.dialog === dialog) this.dialog = undefined;
      if (trigger instanceof HTMLElement && trigger.isConnected) trigger.focus({ preventScroll: true });
    };
    cancel.addEventListener("click", close);
    dialog.addEventListener("cancel", close);
    dialog.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && !event.isComposing) {
        event.preventDefault();
        event.stopPropagation();
        close();
      }
    });
    ok.addEventListener("click", () => { close(); apply(); });
    actions.append(cancel, ok);
    dialog.append(element("h3", "", title), body, actions);
    this.root.append(dialog);
    if (typeof dialog.showModal === "function") dialog.showModal();
    else dialog.open = true;
    cancel.focus();
    return { body, ok };
  }

  private editQuestion(draft: Draft, historyLength: number): void {
    const edited = { ...draft };
    const input = element("textarea", "mainchat-edit-text");
    input.value = draft.text;
    input.setAttribute("aria-label", t("mainchat.renderComposer.03"));
    const { body, ok } = this.confirm(t("chatUI.edit"), "", t("mainchat.renderComposer.05"), () => {
      edited.text = input.value.trim();
      void this.ask(edited, historyLength);
    });
    const validate = () => { ok.disabled = !(input.value.trim() || edited.image); };
    if (edited.image) {
      const img = thumbnail(edited.image.original, () => {
        edited.image = null;
        img.remove();
        validate();
      }, true);
      body.append(img);
    }
    input.addEventListener("input", validate);
    bindSubmit(input, () => ok.click());
    body.append(input);
    if (edited.analogy) {
      const mode = button("mainchat-ghost", t("chatUI.analogy"), "close");
      mode.addEventListener("click", () => { edited.analogy = false; mode.remove(); });
      body.append(mode);
    }
    input.focus();
  }

  private openClearDialog(): void {
    if (!this.hasSession()) {
      this.toast(t("mainchat.openClearDialog.01"));
      return;
    }
    this.confirm(t("mainchat.openClearDialog.02"), t("chatUI.clearHint"), t("mainchat.openClearDialog.07"), () => {
      this.reset();
      this.inner.replaceChildren();
      this.thread.hidden = this.dock.hidden = this.latest.hidden = true;
      this.follow = true;
      this.empty.hidden = false;
      this.empty.insertBefore(this.banner, this.samples);
      this.empty.insertBefore(this.composer, this.samples);
      this.analogy.setAttribute("aria-pressed", "false");
      this.renderAttachment();
      this.input.placeholder = t("chatUI.placeholder");
      this.setInput("");
      this.toast(t("mainchat.clearAll.01"));
    }, true);
  }

  private reset(): void {
    const p = this.pending;
    this.pending = null;
    if (p) {
      p.renderer?.reset();
      if (!p.stopping) void this.cancel(p).catch((err) => console.warn("[mainchat] cancel", err));
    }
    this.turns = [];
    this.imageRead?.abort();
    this.imageRead = null;
    this.imageError = false;
    this.image = null;
    this.lastTop = 0;
  }

  private toast(text: string): void {
    this.toastEl.textContent = text;
    this.toastEl.classList.add("is-on");
    window.clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => this.toastEl.classList.remove("is-on"), 2600);
  }

  unmount(): void {
    this.disposed = true;
    this.settingsVersion++;
    this.reset();
    this.observer?.disconnect();
    this.dialog?.remove();
    cancelAnimationFrame(this.scrollFrame);
    window.clearTimeout(this.toastTimer);
    window.removeEventListener(CLEAR_EVENT, this.onClearEvent);
    window.removeEventListener("kmp-hotkey-changed", this.onKeyChange);
    for (const off of this.unlisteners) off();
    this.unlisteners = [];
  }
}
