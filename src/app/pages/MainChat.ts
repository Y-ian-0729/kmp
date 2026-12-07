// KMP 主对话首页 #/（2026-10-21 取代原仪表盘）
//
// ── 它是什么 ────────────────────────────────────────────────────────────────
// 开屏就能问任何东西的一页，回答口径与「圈选」逐字同源（后端走 `PromptKind::Ask`
// + `ANSWER_STYLE_SPEC`），但**不会**自动存成知识卡片 —— 存不存由用户点一下决定。
//
// ── 为什么「退出应用就清空」不用写清理代码 ──────────────────────────────────
// 本轮对话只活在这份 DOM 和 `this.turns` 数组里，**一个字节都不落盘**：
// 每次提问把历史当参数传上去（后端 `mainchat_ask` 只生成、不落库）。
// 于是关掉应用 ⇒ 进程内存没了 ⇒ 下次打开天然是空的。
// 用户点「记录为知识卡片」才走 `mainchat_save_card` 真正写进 SQLite + Vault。
//
// ⚠ 「切到别页再切回来」也会清空 —— 因为 Router 换页时会 `unmount()` 本页，
//   这是 `#/` 这个页面的生命周期，不是持久化语义。用户感知上等价于「刷新了首屏」。
//
// ── 与仪表盘的两个遗留约定（别改）────────────────────────────────────────────
// · 路由仍是 `#/`，侧栏元素 id 仍是 `nav-dashboard`（自检与 lab 探针按它取元素）；
// · 性能埋点名改成了 `mainchat-page-load`（`phase5` D2 的期望名单同步改了）。

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { StreamRenderer } from "../../stream-render";
import { createIcon } from "../icons";
import { staggerEnter } from "../stagger";
import { log as devLog } from "../log";
import { getPlatform, isAndroidSync } from "../platform";
import { errText, t } from "../locale";

// ── 2026-10-22（平板适配）：贴图提示不能再说「按 Ctrl+V」──────────────────────
// 平板没有物理键盘，「复制一张图后按 Ctrl+V」这句话在那里是一条**永远走不通的
// 操作指引**（而粘贴本身是能用的：系统剪贴板里的图可以在输入框长按 → 粘贴）。
//
// 所以文案按平台分两套，且**判断集中在下面两个小函数里**：标题与点击提示各取一次，
// 不许在调用点再抄一遍平台判断。
//
// ⚠ 2026-12-07 · i18n P3：这六条**不能再是模块级常量**。常量在导入时求值，
//   那一刻 loadLocale() 还没跑完，	() 只能给中文 —— 切到英文后平板提示
//   仍然是中文。改成函数后每次调用才取值，代价是每次调一次 	()（字符串拼接
//   级别，无所谓）。同样的坑见 CardList 的 filterLabel 与本文件的 samplePrompts。

function pasteTitle(): string {
  return isAndroidSync()
    ? t('mainchat.PASTE_TITLE_ANDROID.01')
    : t('mainchat.PASTE_TITLE_DESKTOP.01');
}
function pasteToast(): string {
  return isAndroidSync()
    ? t('mainchat.PASTE_TOAST_ANDROID.01')
    : t('mainchat.PASTE_TOAST_DESKTOP.01');
}
function dropToast(): string {
  return isAndroidSync()
    ? t('mainchat.DROP_TOAST_ANDROID.01')
    : t('mainchat.DROP_TOAST_DESKTOP.01');
}

/** 一轮对话（只活在本页内存里）。 */
interface Turn {
  role: "user" | "assistant";
  content: string;
  /** 用户贴的图（data URL，仅用于回显；真正送给模型的是缩小后的副本）。 */
  image?: string | null;
  /** 已落卡时的卡片 code（用于按钮变「已记录」并防止重复点）。 */
  savedCode?: string;
}

/** 后端流式事件（`mainchat.rs` 里 EV_CHUNK / EV_DONE / EV_NOTE）。 */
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
  /** 模型从这次问答里挑出的关键词（卡片落库后进知识图谱连边）。
   *  ★ master 清单第 2 条：首页问答也要有，否则存下来的卡在图谱里没有关键词边。 */
  terms?: string[];
  /** 模型判的学科代号（ISCED-F 3 位数字，如 "053"）。
   *  空串 = 模型没给（落卡时后端落「未分类」）。 */
  cardDomain?: string;
  reason?: string;
  /** 失败类别（后端给，机器可读）。`"no_key"` = 缺 API Key。
   *  为什么要它：原来这里是靠 `reason.includes("还没填")` 判的 —— 那是一句**中文文案**，
   *  一旦界面翻译成别的语言，判据就永远不成立，"去设置填 Key"按钮会**静默消失**，
   *  而且不报错、不留痕。现在由后端直接说是哪一类。 */
  errCode?: string;
  /** 缺 Key 时该跳到设置页的哪一行（`judge_api_key` / `search_api_key`）。 */
  errField?: string;
}
interface NotePayload {
  round: number;
  kind: string;
  path: string;
  text: string;
}
/** `mainchat_save_card` 的返回。 */
interface SavedCard {
  knowledge_id: number;
  code: string;
  title: string;
  reused: boolean;
}

/**
 * 后端 `key_status` 的返回（2026-12-02，见 settings.rs 同名命令）。
 *
 * ⚠ 键名是**后端的** snake_case 原样：那条命令返回的是手写 `json!({...})`，
 *   不走 serde 的 rename_all，所以前端不能按驼峰取。写成 camelCase 会全部取到
 *   undefined —— 而 undefined 在下面大多数判断里等价于 false，表现为
 *   "横幅永远不出现"，不会报错，最难查。
 */
interface KeyStatus {
  ok: boolean;
  error?: string;
  judge_provider?: string;
  judge_provider_name?: string;
  judge_needs_key?: boolean;
  judge_configured?: boolean;
  search_provider?: string;
  search_provider_name?: string;
  search_needs_key?: boolean;
  search_configured?: boolean;
  search_enabled?: boolean;
}

/**
 * 空态的三个示例问法（只是填词，不预置任何答案）。
 *
 * ⚠ 函数不是常量：理由同上面的 pasteTitle —— 模块级常量会永远停在中文。
 */
function samplePrompts(): string[] {
  return [
    t('mainchat.SAMPLES.01'),
    t('mainchat.SAMPLES.02'),
    t('mainchat.SAMPLES.03'),
  ];
}

/** 前端先把图缩到这个宽度再交给后端（后端还会再缩到 1024/JPEG82）。 */
const MAX_SEND_SIDE = 1600;
/** 小于这个体积的原图不重编码 —— 避免无谓的画质损失。 */
const SHRINK_THRESHOLD_BYTES = 1.2 * 1024 * 1024;

const CLEAR_EVENT = "kmp-mainchat-clear";

function hasTauri(): boolean {
  return typeof (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ !== "undefined";
}

export class MainChat {
  private root: HTMLElement;
  private turns: Turn[] = [];
  private unlisteners: Array<() => void> = [];
  private onClearEvent = () => this.openClearDialog();

  /** 当前正在流式输出的那一轮（null = 空闲）。 */
  private pending: {
    node: HTMLElement;
    textEl: HTMLElement;
    renderer: StreamRenderer;
    question: string;
    image: string | null;
    actions: HTMLElement;
  } | null = null;

  private busy = false;
  private pendingImg: string | null = null;

  /**
   * 最近一次取到的 Key 状态（2026-12-02）。`null` = 还没取到。
   *
   * 为什么首页要管这件事：这一页是**开屏第一屏**，用户第一件想做的事就是提问。
   * 以前没配 Key 时，页面看起来完全正常 —— 输入框能打字、发送键能按，
   * 按下去才在回答气泡里报一句错。等于让人先白等一轮才发现"得先去配个东西"。
   *
   * `null` 与"取到且都配好了"必须分开：取不到时不该画横幅（画错了就是冤枉用户），
   * 但也不能当成"配好了"一路放行 —— 那是两件事，见 renderKeyBanner 的注释。
   */
  private keyStatus: KeyStatus | null = null;
  /** 横幅元素（取到状态后按需插入/移除）。 */
  private keyBannerEl: HTMLElement | null = null;

  // 元素引用（render 后填充）
  private emptyEl!: HTMLElement;
  private threadEl!: HTMLElement;
  private threadInner!: HTMLElement;
  private dockEl!: HTMLElement;
  private toastEl!: HTMLElement;
  private emptyInput!: HTMLTextAreaElement;
  private dockInput!: HTMLTextAreaElement;
  private emptyAttach!: HTMLElement;
  private dockAttach!: HTMLElement;
  private emptySend!: HTMLButtonElement;
  private dockSend!: HTMLButtonElement;

  constructor(container: HTMLElement) {
    this.root = container;
    performance.mark("mainchat-page-load-start");
    this.render();
    void this.wireEvents();
    // Key 状态异步取：**先画页面再问**。反过来做成 await 再渲染，
    // 每一次进首页都要等一次 IPC 返回才看得到输入框 —— 而这条 IPC 的结果
    // 只是决定"要不要多显示一张卡"，不值得挡在路上。
    void this.refreshKeyStatus();
    requestAnimationFrame(() => this.markPageLoad());
  }

  // ── 渲染 ──────────────────────────────────────────────────────────────────

  private render(): void {
    this.root.textContent = "";
    const page = document.createElement("div");
    page.className = "page page-mainchat";

    const wrap = document.createElement("div");
    wrap.className = "mainchat";

    this.emptyEl = this.renderEmpty();
    this.threadEl = document.createElement("div");
    this.threadEl.className = "mainchat-thread";
    this.threadEl.hidden = true;
    this.threadInner = document.createElement("div");
    this.threadInner.className = "mainchat-thread-inner";
    this.threadEl.appendChild(this.threadInner);

    this.dockEl = this.renderDock();
    this.dockEl.hidden = true;

    wrap.appendChild(this.emptyEl);
    wrap.appendChild(this.threadEl);
    wrap.appendChild(this.dockEl);
    page.appendChild(wrap);

    this.toastEl = document.createElement("div");
    this.toastEl.className = "mainchat-toast";
    this.toastEl.setAttribute("role", "status");
    page.appendChild(this.toastEl);

    this.root.appendChild(page);

    // 三个示例 chip 错峰入场（phase5 A1 从这里读递增的 transition-delay）
    const chips = Array.from(this.emptyEl.querySelectorAll<HTMLElement>(".mainchat-sample"));
    staggerEnter(chips, 40);
  }

  private renderEmpty(): HTMLElement {
    const box = document.createElement("div");
    box.className = "mainchat-empty";

    const greet = document.createElement("h2");
    greet.className = "mainchat-greet";
    greet.textContent = t('mainchat.renderEmpty.01');
    box.appendChild(greet);

    const sub = document.createElement("p");
    sub.className = "mainchat-sub";
    sub.textContent = t('mainchat.renderEmpty.02');
    box.appendChild(sub);

    // Key 提示卡插在「副标题」与输入框之间（2026-12-02）：
    // 这是用户视线从说明移到输入框的必经之处。放到输入框下面 —— 他是先看到
    // 输入框、打完字、按了发送才会往下看一眼，那就失去意义了。
    // 位置占位（keyBannerEl 初始为 null），内容由 refreshKeyStatus 异步灌进去。
    this.keyBannerEl = document.createElement("div");
    this.keyBannerEl.className = "mainchat-keybanner";
    this.keyBannerEl.hidden = true;
    box.appendChild(this.keyBannerEl);

    const composer = this.renderComposer("empty");
    box.appendChild(composer);

    const samples = document.createElement("div");
    samples.className = "mainchat-samples";
    for (const s of samplePrompts()) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "mainchat-sample";
      b.textContent = s;
      b.addEventListener("click", () => {
        this.emptyInput.value = s;
        this.autoGrow(this.emptyInput);
        this.syncSendState();
        this.emptyInput.focus();
      });
      samples.appendChild(b);
    }
    box.appendChild(samples);
    return box;
  }

  /** 输入卡：空态与对话态共用同一套结构（只是挂在不同位置）。 */
  private renderComposer(where: "empty" | "dock"): HTMLElement {
    const box = document.createElement("div");
    box.className = "mainchat-composer";

    const attach = document.createElement("div");
    attach.className = "mainchat-attach-row";
    attach.hidden = true;
    box.appendChild(attach);

    const ta = document.createElement("textarea");
    ta.className = "mainchat-input";
    ta.rows = 1;
    ta.placeholder =
      where === "empty" ? t('mainchat.renderComposer.01') : t('mainchat.renderComposer.02');
    ta.setAttribute("aria-label", t('mainchat.renderComposer.03'));
    box.appendChild(ta);

    const bar = document.createElement("div");
    bar.className = "mainchat-bar";

    // 2026-10-22（master 清单第 1 条）：删掉「✨ 回答风格：圈选」标签。
    // 为什么删得掉：它从来不是一个设置项 —— 这段文字是**写死的装饰**，点了没反应，
    // 用户却能读懂成"这里可以切换回答风格"，属于长在界面上的假控件。
    // 删掉后 `.mainchat-bar` 里只剩「贴图」与发送键，`margin-left:auto` 的贴图键
    // 会把它们推到右侧（原本就是靠 tag + auto 一起撑的版面，见 styles.css `.mainchat-ghost`）。
    const pasteBtn = document.createElement("button");
    pasteBtn.type = "button";
    pasteBtn.className = "mainchat-ghost";
    pasteBtn.appendChild(createIcon("image", "mainchat-ghost__icon"));
    pasteBtn.appendChild(document.createTextNode(t('mainchat.renderComposer.04')));
    pasteBtn.title = pasteTitle();
    pasteBtn.addEventListener("click", () => {
      this.toast(pasteToast());
      ta.focus();
    });
    // 平台结论晚到时补一次文案：`isAndroidSync()` 在上面那次同步渲染时可能还是
    // false（探针是异步的），那就先画了桌面文案。探到 Android 后纠成平板文案，
    // 避免平板上留着一条走不通的「按 Ctrl+V」。
    void getPlatform().then(() => {
      pasteBtn.title = pasteTitle();
    });
    bar.appendChild(pasteBtn);

    const send = document.createElement("button");
    send.type = "button";
    send.className = "mainchat-send";
    send.setAttribute("aria-label", t('mainchat.renderComposer.05'));
    send.appendChild(createIcon("send", "mainchat-send__icon"));
    send.disabled = true;
    bar.appendChild(send);

    box.appendChild(bar);

    if (where === "empty") {
      this.emptyInput = ta;
      this.emptyAttach = attach;
      this.emptySend = send;
    } else {
      this.dockInput = ta;
      this.dockAttach = attach;
      this.dockSend = send;
    }

    const doSend = () => this.send(ta, where);
    send.addEventListener("click", doSend);
    ta.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
        e.preventDefault();
        doSend();
      }
    });
    ta.addEventListener("input", () => {
      this.autoGrow(ta);
      this.syncSendState();
    });
    this.bindPaste(ta, attach);

    // 拖文件进来：按拍板「暂不支持」，但仍要拦掉默认行为，
    // 否则 WebView 会尝试导航到那个文件（整页变成一张图）。
    box.addEventListener("dragover", (e) => e.preventDefault());
    box.addEventListener("drop", (e) => {
      e.preventDefault();
      this.toast(dropToast());
    });

    return box;
  }

  private renderDock(): HTMLElement {
    const dock = document.createElement("div");
    dock.className = "mainchat-dock";
    dock.appendChild(this.renderComposer("dock"));
    const hint = document.createElement("div");
    hint.className = "mainchat-dock-hint";
    hint.textContent = t('mainchat.renderDock.01');
    dock.appendChild(hint);
    return dock;
  }

  // ── 事件接线 ──────────────────────────────────────────────────────────────

  private async wireEvents(): Promise<void> {
    // 顶栏的清除按钮在 TopBar 里，通过 window 事件转达（与 `kmp-cards-view` 同构）
    window.addEventListener(CLEAR_EVENT, this.onClearEvent);

    try {
      const un1 = await listen<ChunkPayload>("mainchat-chunk", (e) => this.onChunk(e.payload));
      const un2 = await listen<DonePayload>("mainchat-done", (e) => this.onDone(e.payload));
      const un3 = await listen<NotePayload>("mainchat-note", (e) => this.onNote(e.payload));
      this.unlisteners.push(un1, un2, un3);
    } catch (e) {
      // catch-no-ui: 监听注册失败时页面照样能用（只是收不到流式分片），
      // 而且此刻页面刚渲染、任何 toast 都会随下一次路由切换消失；
      // 真正需要留痕的是控制台与后端日志，故此处只记日志。
      console.error("[ui:mainchat] 流式事件监听注册失败:", e);
    }
  }

  /** D1/D2 依赖：把首屏耗时写进 `document.documentElement.dataset.pageLoadMs`。 */
  private markPageLoad(): void {
    performance.mark("mainchat-page-load-end");
    performance.measure("mainchat-page-load", "mainchat-page-load-start", "mainchat-page-load-end");
    const m = performance.getEntriesByName("mainchat-page-load").pop() as
      | PerformanceMeasure
      | undefined;
    if (m) document.documentElement.dataset.pageLoadMs = m.duration.toFixed(0);
  }

  // ── Key 状态（2026-12-02）──────────────────────────────────────────────────

  /**
   * 问后端「两把 Key 配齐了没」，据此更新横幅。
   *
   * ── 失败时为什么保持"不知道"，也不把横幅改成报错 ────────────────────────
   * `key_status` 读的是本机配置文件。它失败（老后端没有这条命令 / 文件读不出来）
   * 说明不了用户到底配没配，此时：
   *   · 画"没配"横幅 → 可能是冤枉（他明明配了，只是配置读不出来）；
   *   · 画"报错"横幅 → 把内部故障摆到开屏第一屏，而他能做的事只有"去设置看看"。
   * 所以静默不画，发送时由后端兜底报错（真正拦住他的是后端那道闸，不是这张卡）。
   */
  private async refreshKeyStatus(): Promise<void> {
    if (!hasTauri()) return;
    try {
      const st = await invoke<KeyStatus>("key_status");
      if (!st || st.ok !== true) {
        // i18n-keep：开发者日志，不进界面，值也不该翻
        devLog(t('mainchat.refreshKeyStatus.01', { p1: st?.error ?? "no error field" }));
        return;
      }
      this.keyStatus = st;
      this.renderKeyBanner(st);
    } catch (e) {
      // catch-no-ui: 见上面注释 —— 取不到就保持"不知道"，不画卡也不打扰用户；
      //   真没配 Key 时发送会被后端拦下并给出中文原因，那条路径一定看得见。
      console.error("[ui:mainchat] key_status 读取失败（不画横幅）:", e);
    }
  }

  /**
   * 按状态画（或撤掉）横幅。
   *
   * ── 这张卡为什么是常驻的 ────────────────────────────────────────────────
   * 用户明确要求"首页一直显示未配置"。曾经想过"进入对话后缩成一行细条"，
   * 但那会让用户在提问成功后仍看不到"联网检索还缺一把 Key"——
   * 缺检索 Key 不会让提问失败，只会让答案少了联网那部分，是最容易被忽略的一种缺配。
   *
   * ── 只报"客观上需要且确实没有"的 ────────────────────────────────────────
   * `*_needs_key` 由后端算（Ollama / 本机自建服务本来就不用 Key）。
   * 前端不再自己判断一次：多一处判断就多一处会走岔的口径。
   *
   * ── 检索那一把只在"开着联网"时才提 ──────────────────────────────────────
   * 没开联网的人不需要检索 Key，提醒他"还缺检索 Key"等于催他去配一个用不上的东西。
   */
  private renderKeyBanner(st: KeyStatus): void {
    const box = this.keyBannerEl;
    if (!box) return;
    box.textContent = "";

    const missing: Array<{ field: string; label: string; detail: string }> = [];
    if (st.judge_needs_key && !st.judge_configured) {
      missing.push({
        field: "judge_api_key",
        label: t('mainchat.renderKeyBanner.01', { p1: st.judge_provider_name ?? t('mainchat.renderKeyBanner.02') }),
        detail: t('mainchat.renderKeyBanner.03'),
      });
    }
    if (st.search_enabled && st.search_needs_key && !st.search_configured) {
      missing.push({
        field: "search_api_key",
        label: t('mainchat.renderKeyBanner.04', { p1: st.search_provider_name ?? t('mainchat.renderKeyBanner.05') }),
        detail: t('mainchat.renderKeyBanner.06'),
      });
    }
    if (missing.length === 0) {
      box.hidden = true;
      return;
    }

    const head = document.createElement("div");
    head.className = "mainchat-keybanner__head";
    head.textContent =
      missing.length === 1
        ? t('mainchat.renderKeyBanner.07')
        : t('mainchat.renderKeyBanner.08', { length: missing.length });
    box.appendChild(head);

    const ul = document.createElement("ul");
    ul.className = "mainchat-keybanner__list";
    for (const m of missing) {
      const li = document.createElement("li");
      li.className = "mainchat-keybanner__item";
      const name = document.createElement("span");
      name.className = "mainchat-keybanner__name";
      name.textContent = m.label;
      const why = document.createElement("span");
      why.className = "mainchat-keybanner__why";
      why.textContent = m.detail;
      li.appendChild(name);
      li.appendChild(why);
      ul.appendChild(li);
    }
    box.appendChild(ul);

    const actions = document.createElement("div");
    actions.className = "mainchat-keybanner__actions";
    for (const m of missing) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "mainchat-keybanner__go";
      b.dataset.keyGo = m.field;
      b.textContent = t('mainchat.renderKeyBanner.09', { label: m.label });
      // 跳到设置页并定位到那一行（?focus= 由 Settings 消费，见 Router/Settings）。
      // 用 location.hash 而不是 Router 实例：首页拿不到 Router，
      // 而 hashchange 本来就会触发重渲染 —— 这条路径与点侧栏「设置」完全同构。
      b.addEventListener("click", () => {
        window.location.hash = `#/settings?focus=${encodeURIComponent(m.field)}`;
      });
      actions.appendChild(b);
    }
    box.appendChild(actions);
    box.hidden = false;
  }

  // ── 发送 ──────────────────────────────────────────────────────────────────

  private async send(ta: HTMLTextAreaElement, where: "empty" | "dock"): Promise<void> {
    if (this.busy) return;
    const text = ta.value.trim();
    const img = this.pendingImg;
    if (!text && !img) return;

    // 没配判读 Key 就别发（2026-12-02）：后端也会拦（judge 的发请求出口有空 Key 判断），
    // 但后端拦下时用户已经看到"思考中"转了一会儿、还先丢了一轮提问进对话记录 ——
    // 那一轮其实什么都没发生过，留在历史上只是脏数据。所以在这里先挡一层。
    //
    // ⚠ 只挡"明确知道没配"（keyStatus 取到了、且 needs_key 且未配置）。
    //   取不到状态（null）时照发：宁可让后端用中文解释一次，也不要在家门
    //   里凭一个坏掉的状态判断把人挡在外面。
    if (this.keyStatus && this.keyStatus.ok === true) {
      const st = this.keyStatus;
      const judgeMissing = st.judge_needs_key === true && st.judge_configured !== true;
      if (judgeMissing) {
        const who = st.judge_provider_name ?? t('mainchat.who.01');
        this.toast(t('mainchat.send.01', { who: who }));
        this.renderKeyBanner(st); // 确保横幅在（它可能被上一次成功状态撤掉了）
        return;
      }
    }

    // 进入对话态（首次发送时）
    if (this.threadEl.hidden) {
      this.emptyEl.hidden = true;
      this.threadEl.hidden = false;
      this.dockEl.hidden = false;
    }

    const turn: Turn = { role: "user", content: text, image: img };
    this.turns.push(turn);
    this.threadInner.appendChild(this.renderUserTurn(turn));

    // 清输入
    ta.value = "";
    this.autoGrow(ta);
    this.clearAttach(where === "empty" ? this.emptyAttach : this.dockAttach);
    this.pendingImg = null;
    this.syncSendState();

    // 送后端：历史 = 本轮之前的所有轮次（本题由后端补进 history 末条）
    const history = this.turns.map((t) => ({ role: t.role, content: t.content }));
    history.pop(); // 去掉刚 push 的本题，避免重复
    this.busy = true;
    this.beginAssistantBubble(text, img, where);

    try {
      await invoke("mainchat_ask", {
        question: text,
        history,
        imageDataUrl: img,
      });
    } catch (e) {
      this.busy = false;
      this.failAssistantBubble(errText(e));
    }
    this.syncSendState();
  }

  private beginAssistantBubble(question: string, image: string | null, where: "empty" | "dock"): void {
    void where;
    const node = document.createElement("div");
    node.className = "mainchat-msg-ai";

    const avatar = document.createElement("div");
    avatar.className = "mainchat-avatar";
    avatar.appendChild(createIcon("sparkle", "mainchat-avatar__icon"));
    node.appendChild(avatar);

    const body = document.createElement("div");
    body.className = "mainchat-body";

    const textEl = document.createElement("div");
    textEl.className = "mainchat-text";
    textEl.textContent = "";

    // ⚠ 顺序有讲究：`StreamRenderer.reset()` 会 `target.innerHTML = ""` 清空容器。
    //   先 reset 再放"思考中"，否则三个点刚插进去就被自己清掉 —— 表现为"回答前
    //   一片空白"，模型慢的时候用户会以为没发出去。
    const renderer = new StreamRenderer(textEl);
    renderer.reset();

    const thinking = document.createElement("div");
    thinking.className = "mainchat-thinking";
    thinking.innerHTML = "<span></span><span></span><span></span>";
    textEl.appendChild(thinking);

    const actions = document.createElement("div");
    actions.className = "mainchat-actions";
    actions.hidden = true;

    body.appendChild(textEl);
    body.appendChild(actions);
    node.appendChild(body);
    this.threadInner.appendChild(node);

    this.pending = { node, textEl, renderer, question, image, actions };
    this.scrollToBottom();
  }

  private onChunk(p: ChunkPayload): void {
    if (!this.pending || !this.busy) return;
    if (!p.text) return;
    // 首个分片到达时摘掉「思考中」占位
    const thinking = this.pending.textEl.querySelector(".mainchat-thinking");
    if (thinking) thinking.remove();
    this.pending.renderer.append(p.text);
    this.scrollToBottom();
  }

  private onNote(p: NotePayload): void {
    if (!this.pending || !this.busy) return;
    if (!p.text) return;
    let note = this.pending.node.querySelector<HTMLElement>(".mainchat-note");
    if (!note) {
      note = document.createElement("div");
      note.className = "mainchat-note";
      this.pending.node.querySelector(".mainchat-body")?.appendChild(note);
    }
    note.textContent = p.text;
  }

  private onDone(p: DonePayload): void {
    if (!this.pending || !this.busy) return;
    const { renderer, textEl, actions, question, image } = this.pending;
    this.busy = false;

    const thinking = textEl.querySelector(".mainchat-thinking");
    if (thinking) thinking.remove();

    if (!p.ok) {
      renderer.reset();
      textEl.classList.add("mainchat-text--error");
      textEl.textContent = p.reason ?? t('mainchat.onDone.01');
      // 如果这次失败的原因是"没填 Key"，就在这句下面直接给按钮（2026-12-02）。
      // 为什么还要加：横幅只在空态那一屏，一旦用户已经开始对话（比如先配好了
      // 判读 Key、但后来换了一家），横幅不在视野里；而这句话正好是用户唯一
      // 会认真读的地方 —— 提示里说"去设置里填上"，就得让"去设置"伸手可及。
      this.appendKeyJumpIfNeeded(textEl, p);
      this.pending = null;
      this.syncSendState();
      this.scrollToBottom();
      return;
    }

    const answer = (p.answer ?? renderer.visibleText ?? "").trim();
    // 流式期间已渲染过；这里用后端交回的「干净正文」纠一次（剥掉结构化块的终稿）
    renderer.setFull(answer);
    this.turns.push({
      role: "assistant",
      content: answer,
      image: null,
    });

    textEl.classList.remove("mainchat-text--error");
    actions.hidden = false;
    actions.textContent = "";
    actions.appendChild(
      this.renderSaveButton(
        question,
        answer,
        p.keyPoints ?? [],
        image,
        textEl.parentElement!,
        p.terms ?? [],
        p.cardDomain ?? ""
      )
    );
    actions.appendChild(this.renderCopyButton(answer));

    this.pending = null;
    this.syncSendState();
    this.scrollToBottom();
  }

  /**
   * 失败原因若是"某把 Key 没配"，就在气泡里补一颗「去配置」按钮（2026-12-02）。
   *
   * ── 判据为什么**不是**"文案里有没有'还没填'"（2026-12-07 改）─────────────────
   * 原来这里写的是 `if (!reason.includes("还没填")) return;`。那是一句**中文文案**：
   * 后端把它翻译成别的语言之后，这个判据永远不成立 —— 按钮静默消失，不报错、
   * 不留痕，而它是用户在这条链路上唯一的"下一步"入口。
   * 现在改看后端给的 `errCode`（`"no_key"`），文案怎么翻都不影响判定。
   *
   * ── 跳到哪一行 ────────────────────────────────────────────────────────────
   * 也不再靠 `reason.includes("检索")` 猜（猜错就把用户送到错误的那一行），
   * 而是用后端给的 `errField`。两个字段都没有时**不画按钮** ——
   * 宁可只留文字，也不要给一个跳到错误行的按钮。
   */
  private appendKeyJumpIfNeeded(
    textEl: HTMLElement,
    p: { errCode?: string; errField?: string },
  ): void {
    if (p.errCode !== "no_key") return;
    const field = p.errField === "search_api_key" ? "search_api_key" : "judge_api_key";
    const b = document.createElement("button");
    b.type = "button";
    b.className = "mainchat-keyjump";
    b.dataset.keyGo = field;
    b.textContent = t('mainchat.appendKeyJumpIfNeeded.01');
    b.addEventListener("click", () => {
      window.location.hash = `#/settings?focus=${encodeURIComponent(field)}`;
    });
    textEl.appendChild(b);
  }

  private failAssistantBubble(reason: string): void {
    if (!this.pending) return;
    const { renderer, textEl } = this.pending;
    const thinking = textEl.querySelector(".mainchat-thinking");
    if (thinking) thinking.remove();
    renderer.reset();
    textEl.classList.add("mainchat-text--error");
    textEl.textContent = t('mainchat.failAssistantBubble.01', { reason: reason });
    this.pending = null;
    this.scrollToBottom();
  }

  // ── 单个回答下面的两个动作 ────────────────────────────────────────────────

  private renderSaveButton(
    question: string,
    answer: string,
    keyPoints: string[],
    image: string | null,
    holder: HTMLElement,
    terms: string[],
    cardDomain: string
  ): HTMLButtonElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "mainchat-save";
    btn.appendChild(createIcon("plus", "mainchat-save__icon"));
    btn.appendChild(document.createTextNode(t('mainchat.renderSaveButton.01')));

    // 从「记录」按钮往上找本轮的用户提问（这是卡片标题的来源）
    btn.addEventListener("click", () => {
      if (btn.disabled) return;
      btn.disabled = true;
      void (async () => {
        try {
          // ★ master 清单第 2 条：把模型给的 `terms` / `cardDomain` 原样回传。
          //   后端拿它们写 `knowledge.keywords` 与 `knowledge.domains`，
          //   卡片进了知识图谱才有关键词边、才落在正确谱系下。
          //   之前这两个参数根本不传 ⇒ 首页存出来的卡在图谱里是孤立点 + 未分类。
          const saved = await invoke<SavedCard>("mainchat_save_card", {
            question,
            answer,
            keyPoints,
            imageDataUrl: image,
            terms,
            cardDomain,
          });
          btn.classList.add("is-saved");
          btn.textContent = "";
          btn.appendChild(createIcon("check", "mainchat-save__icon"));
          btn.appendChild(document.createTextNode(t('mainchat.renderSaveButton.02')));
          this.toast(
            saved.reused
              ? t('mainchat.renderSaveButton.03', { title: saved.title })
              : t('mainchat.renderSaveButton.04', { title: saved.title })
          );
          devLog(t('mainchat.renderSaveButton.05', { knowledge_id: saved.knowledge_id, code: saved.code }));
        } catch (e) {
          btn.disabled = false;
          this.toast(t('mainchat.renderSaveButton.06', { e: errText(e) }));
          console.error("[ui:mainchat] 落卡失败:", e);
        }
        void holder;
      })();
    });
    return btn;
  }

  private renderCopyButton(answer: string): HTMLButtonElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "mainchat-ghost";
    btn.appendChild(createIcon("copy", "mainchat-ghost__icon"));
    btn.appendChild(document.createTextNode(t('mainchat.renderCopyButton.01')));
    btn.addEventListener("click", () => {
      void (async () => {
        try {
          await navigator.clipboard.writeText(answer);
          this.toast(t('mainchat.renderCopyButton.02'));
        } catch (e) {
          // 剪贴板被拒（权限/非安全上下文）时给一条可操作的话，不静默
          this.toast(t('mainchat.renderCopyButton.03'));
          console.error("[ui:mainchat] 复制失败:", e);
        }
      })();
    });
    return btn;
  }

  private renderUserTurn(turn: Turn): HTMLElement {
    const row = document.createElement("div");
    row.className = "mainchat-msg-user";
    const bubble = document.createElement("div");
    bubble.className = "mainchat-bubble";
    if (turn.image) {
      const img = document.createElement("img");
      img.src = turn.image;
      img.alt = t('mainchat.renderUserTurn.01');
      bubble.appendChild(img);
    }
    if (turn.content) bubble.appendChild(document.createTextNode(turn.content));
    row.appendChild(bubble);
    return row;
  }

  // ── 贴图 ──────────────────────────────────────────────────────────────────

  private bindPaste(ta: HTMLTextAreaElement, attach: HTMLElement): void {
    ta.addEventListener("paste", (e) => {
      const items = e.clipboardData?.items;
      if (!items) return;
      for (let i = 0; i < items.length; i++) {
        const it = items[i];
        if (it.type && it.type.indexOf("image/") === 0) {
          const f = it.getAsFile();
          if (!f) continue;
          e.preventDefault();
          void this.loadImage(f, attach);
          return;
        }
      }
    });
    // 粘贴按钮只是提示；这里不再绑 click（上面 composer 已绑）
    void ta;
  }

  private async loadImage(file: File, attach: HTMLElement): Promise<void> {
    try {
      const raw = await this.fileToDataUrl(file);
      const finalUrl =
        file.size > SHRINK_THRESHOLD_BYTES ? await this.shrink(raw).catch(() => raw) : raw;
      this.pendingImg = finalUrl;
      this.renderAttach(attach, finalUrl);
      this.syncSendState();
    } catch (e) {
      this.toast(t('mainchat.loadImage.01'));
      console.error("[ui:mainchat] 读取粘贴图片失败:", e);
    }
  }

  private fileToDataUrl(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const fr = new FileReader();
      fr.onload = () => resolve(String(fr.result ?? ""));
      fr.onerror = () => reject(new Error(t('mainchat.fileToDataUrl.01')));
      fr.readAsDataURL(file);
    });
  }

  /** 只缩不裁：最长边超 `MAX_SEND_SIDE` 才等比缩小并转 JPEG。 */
  private async shrink(dataUrl: string): Promise<string> {
    const img = new Image();
    img.src = dataUrl;
    await img.decode();
    const maxSide = Math.max(img.naturalWidth, img.naturalHeight);
    if (maxSide <= MAX_SEND_SIDE) return dataUrl;
    const scale = MAX_SEND_SIDE / maxSide;
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
    const ctx = canvas.getContext("2d");
    if (!ctx) return dataUrl;
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL("image/jpeg", 0.92);
  }

  private renderAttach(attach: HTMLElement, dataUrl: string): void {
    attach.textContent = "";
    const thumb = document.createElement("div");
    thumb.className = "mainchat-attach-thumb";
    const img = document.createElement("img");
    img.src = dataUrl;
    img.alt = t('mainchat.renderAttach.01');
    const del = document.createElement("button");
    del.type = "button";
    del.setAttribute("aria-label", t('mainchat.renderAttach.02'));
    del.textContent = "×";
    del.addEventListener("click", () => {
      this.pendingImg = null;
      this.clearAttach(attach);
      this.syncSendState();
    });
    thumb.appendChild(img);
    thumb.appendChild(del);
    attach.appendChild(thumb);
    attach.hidden = false;
  }

  private clearAttach(attach: HTMLElement): void {
    attach.textContent = "";
    attach.hidden = true;
  }

  // ── 清除对话 ──────────────────────────────────────────────────────────────

  private openClearDialog(): void {
    if (this.turns.length === 0 && !this.pendingImg) {
      this.toast(t('mainchat.openClearDialog.01'));
      return;
    }
    const mask = document.createElement("div");
    mask.className = "kmp-modal-mask";

    const panel = document.createElement("div");
    panel.className = "kmp-modal";
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-modal", "true");
    panel.setAttribute("aria-labelledby", "mainchat-clear-title");

    const hd = document.createElement("div");
    hd.className = "kmp-modal__hd";
    const title = document.createElement("div");
    title.className = "kmp-modal__title";
    title.id = "mainchat-clear-title";
    title.textContent = t('mainchat.openClearDialog.02');
    const desc = document.createElement("div");
    desc.className = "kmp-modal__desc";
    desc.textContent = t('mainchat.openClearDialog.03');
    hd.appendChild(title);
    hd.appendChild(desc);

    const bd = document.createElement("div");
    bd.className = "kmp-modal__bd";
    const ul = document.createElement("ul");
    for (const line of [t('mainchat.openClearDialog.04'), t('mainchat.openClearDialog.05')]) {
      const li = document.createElement("li");
      li.textContent = line;
      ul.appendChild(li);
    }
    bd.appendChild(ul);

    const ft = document.createElement("div");
    ft.className = "kmp-modal__ft";
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "kmp-modal__btn";
    cancel.textContent = t('mainchat.openClearDialog.06');
    const ok = document.createElement("button");
    ok.type = "button";
    ok.className = "kmp-modal__btn is-danger";
    ok.textContent = t('mainchat.openClearDialog.07');
    ft.appendChild(cancel);
    ft.appendChild(ok);

    panel.appendChild(hd);
    panel.appendChild(bd);
    panel.appendChild(ft);
    mask.appendChild(panel);

    const close = () => {
      document.removeEventListener("keydown", onKey, true);
      mask.remove();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        close();
      }
    };
    cancel.addEventListener("click", close);
    mask.addEventListener("click", (e) => {
      if (e.target === mask) close();
    });
    ok.addEventListener("click", () => {
      close();
      this.clearAll();
    });
    document.addEventListener("keydown", onKey, true);
    document.body.appendChild(mask);
    cancel.focus();
  }

  private clearAll(): void {
    this.turns = [];
    this.pending = null;
    this.busy = false;
    this.pendingImg = null;
    this.threadInner.textContent = "";
    this.threadEl.hidden = true;
    this.dockEl.hidden = true;
    this.emptyEl.hidden = false;
    this.emptyInput.value = "";
    this.dockInput.value = "";
    this.clearAttach(this.emptyAttach);
    this.clearAttach(this.dockAttach);
    this.autoGrow(this.emptyInput);
    this.autoGrow(this.dockInput);
    this.syncSendState();
    this.toast(t('mainchat.clearAll.01'));
  }

  // ── 小工具 ────────────────────────────────────────────────────────────────

  private autoGrow(ta: HTMLTextAreaElement): void {
    ta.style.height = "auto";
    ta.style.height = `${Math.min(ta.scrollHeight, 160)}px`;
  }

  private syncSendState(): void {
    const canSend = !this.busy && (this.pendingImg !== null || this.activeInputValue() !== "");
    this.emptySend.disabled = !canSend;
    this.dockSend.disabled = !canSend;
  }

  private activeInputValue(): string {
    const ta = this.threadEl.hidden ? this.emptyInput : this.dockInput;
    return ta.value.trim();
  }

  private scrollToBottom(): void {
    this.threadEl.scrollTop = this.threadEl.scrollHeight;
  }

  private toast(text: string): void {
    this.toastEl.textContent = text;
    this.toastEl.classList.add("is-on");
    window.clearTimeout(this.toastTimer);
    this.toastTimer = window.setTimeout(() => this.toastEl.classList.remove("is-on"), 2600);
  }
  private toastTimer = 0;

  // ── 卸载 ──────────────────────────────────────────────────────────────────

  unmount(): void {
    // 注销 window 事件
    window.removeEventListener(CLEAR_EVENT, this.onClearEvent);
    // 注销 Tauri 监听（失败无 UI 可更新：页面正在销毁）
    for (const u of this.unlisteners) {
      try {
        u();
      } catch (e) {
        // catch-no-ui: 页面正在销毁，没有 UI 可以更新；只留控制台痕迹。
        console.error("[ui:mainchat] 注销监听失败（页面卸载中）:", e);
      }
    }
    this.unlisteners = [];
    this.pending = null;
    this.turns = [];
    this.pendingImg = null;
    window.clearTimeout(this.toastTimer);
    if (!hasTauri()) devLog(t('mainchat.unmount.01'));
  }
}
