// KMP 侧连会话面板（T03 + T04 元信息操作）：
//  - 点击悬浮球展开/收起（Rust 端 t03-panel-toggle 处理位置/显隐）；
//  - 流式：监听 panel-chunk（面板追问）与 popup-chunk（长按圈选后自动流式）；
//  - 多轮追问：Enter/发送 → emit t03-panel-ask {question, history, parent_id}，保留本会话上下文；
//    其中 parent_id 决定落库时**挂到已有卡的子层还是顶层新建**（Rust 侧读它算 8+2n 子编号），
//    是重要字段 —— 原注释的字段清单漏了它（2026-09-22 补）。
import { invoke } from "@tauri-apps/api/core";
// 2026-09-24 卡片可达性：会话「已存为知识卡」标记可点开卡片
import { openCardDetailByCode } from "./app/components/CardDetail";
// 2026-10-21：圈选截图「点开预览 / 复制」。与卡片详情里的截图**共用同一份弹层**，
// 不产生第二套看图实现（样式内联在组件里，两个窗口都能用）。
import { bindImagePreview } from "./app/image-lightbox";
import { listen, emit } from "@tauri-apps/api/event";
// 2026-09-22 批次2（浮窗化）：窗口控制全部走前端 API（已核类型定义 + capabilities 权限）。
// 不新增 Rust 命令 —— Rust 侧 `start_resize_dragging` 只在 `tauri::window::Window` 上、
// 不在 `WebviewWindow` 上，走前端反而更直接。
import { getCurrentWindow, LogicalSize, LogicalPosition, availableMonitors } from "@tauri-apps/api/window";
// 批2：面板要显示**完整正文**，故需要与弹窗同源的 markdown 渲染器
// （markdown-it 已是项目依赖，随包分发、离线可用）。
import MarkdownIt from "markdown-it";
// 2026-09-22 判读交互改版：流式 markdown 渲染抽成共享单源（原只存在于 popup.ts）。
// 侧栏与任何未来的流式容器都用它，避免两份实现各自漂移。
import { StreamRenderer } from "./stream-render";
// 2026-12-04：面板的滚动**决策**抽成纯函数（`src/panel-scroll.ts`），这里只负责应用。
// 抽出动机：这套判断是流式体验的核心，但全是算术；留在本文件里就只能靠肉眼验证，
// 改一个阈值都没法回归。抽走后 `test/panel-scroll.test.ts` 能把每个分支钉死。
import { decideScroll, type ScrollMode } from "./panel-scroll";
// 2026-10-23（第 3 批 3.4）：平板上面板是系统浮窗，拖动必须自绘（tao 的
// `start_dragging` 在 Android 上是空实现）。判断"是不是平板"走唯一实现，
// 不再自己抄一份平台判定。
import { getPlatform, isAndroidSync, warmPlatform } from "./app/platform";
// 2026-12-07 · i18n P1：本窗是**独立 HTML 入口**，主窗的 `main.ts` 管不到它，
// 所以语言要在这里自己拉一次。`locale-boot.js` 已经在 `<head>` 里同步设好了
// `<html lang>`（避免首帧闪中文），这里补的是「字典装配 + 静态节点换字」。
import { applyStaticI18n, loadLocale, t } from "./app/locale";
import { loadAppearance } from "./app/appearance";
import { bindComposer, notice, type Mode, type Submission } from "./panel-composer";
import { stopSpeaking } from "./app/lang/speak";
import { bindLangPanel, openReviewQueue } from "./app/lang/bind";

void warmPlatform();
void loadAppearance();

// ⚠ 不 await 到阻塞渲染：面板的交互（输入框、清空、Esc 关窗）不该等字典。
//   静态文案在几百毫秒内到位即可，期间显示的是 HTML 里写的中文原文（= 真源），
//   不会出现"空白"或"key 露脸"。
void loadLocale().then(() => {
  applyStaticI18n();
  document.title = t("panelUI.title");
  composer.refresh();
  void syncPin();
});

const msgs = document.getElementById("msgs")!;
const input = document.getElementById("q") as HTMLTextAreaElement;
const langMsgs = document.getElementById("lang-msgs")!;
const cardEl = document.getElementById("card")!;

// ── 滚动策略的**应用层**（决策全在 `src/panel-scroll.ts`，那里有单测）──────────
//
// 需求原文：「该界面的流式输出**不要界面跟随移动**，要最上方就是联网搜索的那条提示，
//   然后下面是回答，方便用户查看，且用户即使不滑到最下，下次回答也不能卡顿。」
//
// 改动前有 9 处**无条件**的 `msgs.scrollTop = msgs.scrollHeight`（其中 `applyChunk`
// 里是**每个 chunk 一次**）。两个后果，正好对上"跟随移动"和"卡顿"：
//   ① 回答越长界面越往下拽 —— 用户想往上读一个字都读不了（一直被拉回底部）；
//   ② 每个 chunk 都读一次 `scrollHeight` = **强制同步布局**，SSE 密集时一帧内被逼着
//      反复 flush layout ⇒ 这才是"卡"的来源（不是 markdown 渲染，它已经按 rAF 合帧了）。
//
// 现在这个文件只负责三件事，其余交给 `panel-scroll.ts`：
//   · 收集状态（scrollTop / max / 锚点相对偏移）；
//   · 应用决策（写 scrollTop、改 mode）；
//   · 节流（同一帧多次调用只跑一次）。
//
// ⚠ 读 `scrollHeight` / `getBoundingClientRect` 一律放在 rAF 里，且一帧最多一次 ——
//   这是"不卡"的关键（原实现是**每个 chunk** 读一次），别为了"立刻到底"改回同步写。

let scrollMode: ScrollMode = "follow";
/** 本轮锚点 = 「回答气泡之前的那一个元素」（联网提示 → 圈选条 → 用户气泡，取最近的）。 */
let scrollAnchor: HTMLElement | null = null;
let scrollFrame = 0;

/// 真正落地一次滚动。⚠ 内部读布局，只允许从 rAF 回调或显式动作（点击/清空）调用。
function scrollNow(): void {
  if (scrollMode === "off") return; // 快速出口：连一次布局读都省掉
  // 一帧内只量一次：`max` 与锚点偏移都从这里派生，避免多次强制布局。
  const max = msgs.scrollHeight - msgs.clientHeight;
  let anchorGap: number | null = null;
  if (scrollMode === "anchor") {
    const a = scrollAnchor;
    anchorGap =
      a && a.isConnected
        ? a.getBoundingClientRect().top - msgs.getBoundingClientRect().top
        : null; // null = 锚点没了，决策层会退回贴底
  }
  const d = decideScroll({ mode: scrollMode, scrollTop: msgs.scrollTop, max, anchorGap });
  scrollMode = d.nextMode;
  // ⚠ 只有决策层明确给了 target 才写 —— 写一个几乎相同的值会白触发一次重排。
  if (d.target !== null) msgs.scrollTop = d.target;
}

/// 排一次滚动（同一帧多次调用只跑一次）。流式路径**只准用这个**。
function scrollSoon(): void {
  if (scrollMode === "off" || scrollFrame) return;
  scrollFrame = requestAnimationFrame(() => {
    scrollFrame = 0;
    scrollNow();
  });
}

/// 新一轮回答开始：重新武装「锚点跟随」。
/// 为什么每轮都要重置：上一轮用户可能自己滚上去了（那轮已 off），
/// 但**新的一轮必须重新从"提示条在最上方"开始**，否则下一问的回答会出现在视野之外。
function beginRound(): void {
  scrollAnchor = null;
  scrollMode = "follow";
}

/// 回答气泡创建**之前**调用：把此刻的最后一个兄弟记为锚点，并立刻摆位。
/// 这一步的时机不能挪到之后 —— 气泡一进 DOM，`lastElementChild` 就是它自己了。
function anchorBeforeAnswer(): void {
  const prev = msgs.lastElementChild as HTMLElement | null;
  scrollAnchor = prev;
  // 没有任何锚点（对话刚清空、这是第一条）⇒ 不跟随：气泡从顶部往下长，
  // 用户自己读、自己滚。`off` 比 `follow` 更贴合「不要界面跟随移动」。
  scrollMode = prev ? "anchor" : "off";
  scrollSoon();
}

/// 往**视野上方**插入内容后，把 scrollTop 补上同样的高度差，让用户正在读的那段
/// **视觉位置分毫不动**。
///
/// ★ 2026-12-04（修「回答完成时鼠标图标抖动」的主要原因）：
///   回答结束后 `attachShot()` 会把圈选截图 append 进 `.msg.selection` 圈选条 ——
///   而那条在**回答之上**。图一进 DOM，下面所有内容（包括用户指针底下那段文字）
///   就整体下移。实测一张 600×360 的图 = 205px，正好一整段的高度。
///
///   为什么原来没人发现：插完只调了 `scrollSoon()`，而此刻 `scrollMode` 早已是 `off`
///   （done 分支收尾时写的），`scrollSoon` 于是**直接 return**，补偿根本没发生。
///
///   为什么必须在这里补、而不是让 `scrollSoon` 去管：`off` 的语义是
///   「别再自动跟随」，它是对的 —— 我们这里做的不是"跟随"，而是**抵消自己造成的位移**，
///   语义上和「用户滚过就别动我」不冲突。两者混在一起改，会把 `off` 变成软绵绵的东西，
///   用户手动滚上去之后又会被拽回来。
///
/// ⚠ 顺序：调用方必须**先** append/remove 子节点（DOM 已变），再调本函数 ——
///   它读的 `scrollHeight` 必须已经包含新内容的高度。
/// ⚠ 只在「内容确实长高了」时补。若上方删了东西（差值为负），同样补 —— 方向一致，
///   都是"让视野里的内容不动"。但**补不到负数**：夹到 0（已到顶就停）。
function keepViewportStable(mutate: () => void): void {
  const beforeH = msgs.scrollHeight;
  const beforeTop = msgs.scrollTop;
  mutate();
  const delta = msgs.scrollHeight - beforeH;
  // 差值极小时不写（写一个几乎相同的值只会白触发一次重排）。
  if (Math.abs(delta) < 1) return;
  // 上方**删掉**内容且视野已贴顶时 `beforeTop + delta` 会是负的 —— 夹到 0
  // （"已经到顶、无处可补"），不要写负值。
  msgs.scrollTop = Math.max(0, beforeTop + delta);
}

/// 用户自己动过视野 ⇒ 本轮彻底停手（滚回底部也不自动恢复：
/// 用户要的就是"我读我的，你别动"）。
function stopFollowingByUser(): void {
  if (scrollMode === "off") return;
  scrollMode = "off";
}
msgs.addEventListener("wheel", stopFollowingByUser, { passive: true });
msgs.addEventListener("touchmove", stopFollowingByUser, { passive: true });
msgs.addEventListener("pointerdown", stopFollowingByUser);
msgs.addEventListener("keydown", (e) => {
  if (["PageUp", "PageDown", "ArrowUp", "ArrowDown", "Home", "End", " "].includes(e.key)) {
    stopFollowingByUser();
  }
});

let lastKnowledgeId: number | null = null;
const md = MarkdownIt({ html: false, linkify: true });

// 「已存为知识卡」轻量标记（2026-09-22 判读交互改版）
//
// **原实现是 `upgradeAnswerToCard`**：它用 knowledge_get 读回真相源，把整条 assistant
// 气泡**替换成 `.kb-card` 外壳**（标题 / 徽章 / 摘要 / 正文块）。
//
// master 明确要求：「我只是要内容记录进知识卡片，但是**显示样式要与正常的 ai 对话一样**」
// ⇒ 知识卡片**退居后台，只负责把内容记进 Vault**；界面保持普通对话气泡。
//
// 所以现在只做一件事：在气泡**下方**追加一个轻量标记。
// 回答正文一个字都不动 —— 它已是 markdown 渲染好的对话内容。
async function markAnswerSaved(kid: number, el: HTMLDivElement) {
  if (el.querySelector(".msg-saved")) return;
  try {
    // ★ 2026-09-24 卡片可达性：这里原本只取 title 展示、**打不开卡片**。
    //   原注释自述「项目当前没有『打开卡片』的 invoke 命令，不为一个标记新加命令」——
    //   但现在**已有** `get_card(cardPath)` 与共享 `CardDetail`，无需新命令。
    //   且 `KnowledgeRow` 本来就带 `code`（桥接键）⇒ 一次调用即拿到定位依据。
    const row = await invoke<{ title: string; code: string }>("knowledge_get", { id: kid });
    const note = document.createElement("div");
    note.className = "msg-saved";
    const dot = document.createElement("span");
    dot.textContent = "·";
    const txt = document.createElement("span");
    // 只展示、不跳转：项目当前没有"打开卡片"的 invoke 命令，不为一个标记新加命令。
    txt.textContent = row.title ? t("panel.savedWithTitle", { title: row.title }) : t("panel.saved");
    note.appendChild(dot);
    note.appendChild(txt);
    // ★ 2026-09-24 卡片可达性：标记整条可点 → 打开该卡详情。
    //   `note` 挂在气泡内，点击时 stopPropagation 避免与气泡其它交互冲突。
    note.classList.add("msg-saved--clickable");
    note.title = t("panel.openCardTitle");
    // ★ 2026-10-11（D5）：整条可点，但此前**键盘够不到** ⇒ 补四件套
    //   （tabIndex + role=button + aria-label + keydown(Enter/Space)）。
    //   ⚠ 热区：本标记原只有 11px 字 + 4px 下内边距（约 17px 高）⇒ 加 tabIndex
    //     会把它拉进 lab 的 <32px 热区判据，故同批在 panel.html 里给了
    //     `.msg-saved--clickable` 一个 32px 下限（两处必须同批，否则打红硬门禁）。
    //   ⛔ 不加焦点环样式：本文件的独立窗口已引 tokens.css，但 :focus-visible
    //     全局规则在 styles.css（主窗），故这里显式给一条 —— 见下方 note 规则。
    note.tabIndex = 0;
    note.setAttribute("role", "button");
    note.setAttribute("aria-label", t("panel.openCardAria", { title: row.title || t("panel.saved") }));
    const openNote = () => {
      const host = document.getElementById("app-content") ?? document.body;
      void openCardDetailByCode(host, row.code, row.title);
    };
    note.addEventListener("click", (ev) => {
      ev.stopPropagation();
      openNote();
    });
    note.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); openNote(); }
    });
    el.appendChild(note);
    scrollSoon();
  } catch {
    // 读取失败不打扰用户：回答本身已在气泡里，标记属附加信息（绝不因此隐藏或改写回答）
  }
}

// 阶段 H 拍板 #9「衔接块」+ 批2「结构化附件」：
// 渲染 要点索引（折叠） / 原文依据（chip） / 延伸建议（可点击 chips）。
//
// ⚠ 改动前这里按 `[{text:"…"}]` 解析，而 Rust 侧存的是 `["…"]`（字符串数组）——
// **类型不匹配**：`it.text` 恒为 `undefined` 被跳过，于是**延伸建议 chips 从来没有渲染出来过**。
// 现在两种形状都吃：字符串数组（历史行）与对象 `{followups,index,quote}`（新）。
function renderAttachments(el: HTMLElement, jsonText: string) {
  if (!jsonText) return;
  let follows: string[] = [];
  let index: string[] = [];
  let quote = "";
  const asText = (x: unknown): string =>
    typeof x === "string" ? x : ((x as { text?: string } | null)?.text ?? "");
  try {
    const v = JSON.parse(jsonText);
    if (Array.isArray(v)) {
      follows = v.map(asText).map((s) => s.trim()).filter(Boolean);
    } else if (v && typeof v === "object") {
      const o = v as { followups?: unknown; index?: unknown; quote?: unknown };
      follows = (Array.isArray(o.followups) ? o.followups : []).map(asText).map((s) => s.trim()).filter(Boolean);
      index = (Array.isArray(o.index) ? o.index : []).map(asText).map((s) => s.trim()).filter(Boolean);
      quote = typeof o.quote === "string" ? o.quote.trim() : "";
    } else {
      return;
    }
  } catch {
    return; // JSON 损坏：无附件，静默（绝不吞回答本身）
  }

  // 要点索引：折叠（它是**扫读导航**，不是正文的替代 —— 正文已完整展开在上面）
  if (index.length) {
    const d = document.createElement("details");
    d.className = "kb-att";
    const s = document.createElement("summary");
    s.textContent = t("panel.indexTitle", { n: index.length });
    d.appendChild(s);
    const rows = document.createElement("div");
    rows.className = "kb-att__idx";
    index.forEach((txt, i) => {
      const row = document.createElement("div");
      row.className = "kb-att__row";
      const n = document.createElement("span");
      n.className = "kb-att__n";
      n.textContent = String(i + 1);
      const sp = document.createElement("span");
      sp.textContent = txt;
      row.appendChild(n);
      row.appendChild(sp);
      rows.appendChild(row);
    });
    d.appendChild(rows);
    el.appendChild(d);
  }

  // 原文依据：轻量 chip 常驻（不把证据全藏起来）
  if (quote) {
    const q = document.createElement("div");
    q.className = "kb-att__quote";
    q.textContent = t("panel.quoteFrom", { quote });
    el.appendChild(q);
  }

  // 延伸建议：可点击，点一下即作为下一轮追问发出
  if (follows.length) {
    const wrap = document.createElement("div");
    wrap.className = "kmp-sugwrap";
    for (const txt of follows) {
      const b = document.createElement("button");
      b.type = "button";
      b.className = "kmp-sugb";
      b.textContent = txt;
      b.addEventListener("click", () => {
        composer.insert(txt);
      });
      wrap.appendChild(b);
    }
    el.appendChild(wrap);
  }
  scrollSoon();
}

let revision = 0;

async function restoreRecentSession() {
  if (busyMode()) return notice(t("panelUI.busy"));
  const pending = ++revision;
  try {
    const [session] = await invoke<SessionSummary[]>("conversation_recent", { limit: 1 });
    if (!session) return notice(t("panelUI.noRecent"));
    const rows = await invoke<MsgRow[]>("conversation_history", { rootId: session.root_knowledge_id });
    if (!rows.length) return notice(t("panelUI.noRecent"));
    if (pending !== revision || busyMode() || !await composer.selectMode("explain")) return;
    if (pending !== revision || busyMode()) return;
    // Read both lists before replacing the current conversation. A failed lookup leaves it intact.
    resetChat();
    lastKnowledgeId = session.root_knowledge_id;
    let seenSelection = false;
    for (const row of rows) {
      if (row.role === "selection" || row.role === "selection_ctx") {
        pushSelectionNote(seenSelection ? null : lastKnowledgeId, row.content);
        seenSelection = true;
        history.push({ role: "user", content: row.content });
      } else if (row.role === "user") {
        pushMsg("user", row.content, row.created_at);
        history.push({ role: "user", content: row.content });
      } else if (row.role === "assistant") {
        const el = pushMsg("assistant", row.content, row.created_at);
        if (row.ref_knowledge_id) void markAnswerSaved(row.ref_knowledge_id, el);
        if (row.suggestions) renderAttachments(el, row.suggestions);
        attachAnswerActions(el, row.content);
        history.push({ role: "assistant", content: row.content });
      }
    }
    composer.refresh();
  } catch {
    notice(t("panelUI.failed"));
  }
}

const quoteDialog = document.getElementById("quote-dialog") as HTMLDialogElement;
const quoteText = document.getElementById("quote-text") as HTMLTextAreaElement;
const quoteConfirm = document.getElementById("quote-confirm") as HTMLButtonElement;
document.getElementById("quote-cancel")!.onclick = () => quoteDialog.close();
quoteText.oninput = () => { quoteConfirm.disabled = !quoteText.value.trim(); };
quoteConfirm.onclick = async () => {
  const text = quoteText.value.trim();
  if (!text) return;
  quoteConfirm.disabled = true;
  try {
    await emit("kmp-quote-to-main", { text });
    quoteDialog.close();
  } catch {
    quoteDialog.close();
    notice(t("panelUI.failed"));
  } finally {
    quoteConfirm.disabled = false;
  }
};

function attachAnswerActions(target: HTMLElement, text: string) {
  if (!text || target.querySelector(".kbar")) return;
  const bar = document.createElement("div");
  bar.className = "kbar";
  const copy = document.createElement("button");
  copy.className = "kbtn";
  copy.textContent = t("mainchat.renderCopyButton.01");
  copy.onclick = () => {
    void invoke("copy_text", { text }).then(
      () => notice(t("mainchat.renderCopyButton.02")),
      () => notice(t("mainchat.renderCopyButton.03")),
    );
  };
  const quote = document.createElement("button");
  quote.className = "kbtn";
  quote.textContent = t("panelUI.quote");
  quote.onmousedown = (event) => event.preventDefault();
  quote.onclick = () => {
    const selected = window.getSelection();
    const body = target.querySelector(".md");
    const inside = selected && body?.contains(selected.anchorNode) && body.contains(selected.focusNode);
    quoteText.value = (inside && selected.toString().trim()) || text;
    quoteConfirm.disabled = false;
    quoteDialog.showModal();
    quoteText.focus();
  };
  bar.append(copy, quote);
  target.appendChild(bar);
}

interface Chunk {
  text: string;
  done: boolean;
  is_error?: boolean;
  request_id?: string;
  capture_id?: number;
  answer?: string;
  attachments?: string;
  knowledge_id?: number;
}

type Msg = { role: "user" | "assistant"; content: string };
/** 阶段 H：会话摘要 / 消息（conversation_recent / conversation_history 返回）。 */
interface SessionSummary {
  session_id: number;
  root_knowledge_id: number;
  root_title: string;
  last_msg_at: number;
  msg_count: number;
  last_content: string;
}
interface MsgRow {
  /** `user`（用户追问）/ `assistant`（AI 回答）/
   *  `selection`（首轮圈选：真读到选中文本）/
   *  `selection_ctx`（首轮圈选：未读到，用的是含前后文的最大可用文本）。
   *  ⚠ 后两者**不是用户说的话**，不得渲染成 `Q · ` 用户气泡（前置项 #0 A）。 */
  role: string;
  content: string;
  ref_knowledge_id: number | null;
  suggestions: string;
  created_at: number;
}
const history: Msg[] = [];
function formatMsgTime(): string {
  // 与 demo 一致：会话内时间戳统一显示「刚刚」，保持视觉简洁。
  return t("panel.justNow");
}

function pushMsg(role: string, text: string, createdAt?: number): HTMLDivElement {
  const row = document.createElement("div");
  row.className = "message-row " + role;

  const wrapper = document.createElement("div");
  const d = document.createElement("div");
  d.className = "msg " + role;
  if (role === "assistant") {
    // 2026-09-22 判读交互改版：回答用 **markdown 正文容器**（与普通 AI 对话一致）。
    // 原实现是 `d.textContent = text` —— 纯文本，多段回答挤成一坨、列表/代码块都不成形。
    const body = document.createElement("div");
    body.className = "md";
    body.innerHTML = md.render(text || "");
    d.appendChild(body);
  } else {
    d.textContent = text;
  }
  wrapper.appendChild(d);

  const time = document.createElement("div");
  time.className = "message-time";
  time.textContent = createdAt
    ? new Date(createdAt < 1e12 ? createdAt * 1000 : createdAt).toLocaleString(document.documentElement.lang)
    : formatMsgTime();
  wrapper.appendChild(time);

  row.appendChild(wrapper);
  msgs.appendChild(row);
  scrollSoon();
  return d;
}

/**
 * 前置项 #0（A）：首轮「圈选」标注条。
 *
 * 它不是用户提的问题 ⇒ **不用 user 气泡**（`Q · ` 前缀会骗人）。
 * - `selection`     = 真读到用户选中文本
 * - `selection_ctx` = 未读到选中文本，用的是含前后文的最大可用文本；
 *   这种情况必须**明说长度**，否则用户会以为自己圈错了
 *   （2026-09-22 实测：圈到 6 字，会话里却出现 82 字）。
 *
 * 字符数用码点口径（`Array.from`），与 Rust 侧 `chars().count()` 对齐 ——
 * 直接用 `text.length` 是 UTF-16 码元，emoji / 生僻字会被算成 2。
 */
// 第 24 轮 · 批4②：把**圈选截图**显示出来。
//
// 数据其实一直都在：`selection.screenshot`（BLOB）与 `captures/*.png` 两处都存了，
// 判读时也早就送给模型（`[JUDGE][vision]` 实测 380 次）—— **只是从来没给界面用过**
// （前端 grep `<img` / `screenshot` 0 命中）。所以这里不需要新的采集，只要取回来渲染。
//
/**
 * 把一张圈选图（data URL）贴进圈选条。两条来源共用这一段，避免贴图逻辑分叉：
 *   ① 普通判读：`t03-knowledge-saved` 带 kid → `selection_screenshot(kid)` 查库取图；
 *   ② 语言学习链路：判读开始事件 `t03-panel-judging` 直接带 `shot`（它不写库、没有 kid）。
 */
function renderShotInto(note: HTMLElement, url: string): void {
  if (note.querySelector(".sel-shot")) return;
  const img = document.createElement("img");
  img.className = "sel-shot";
  img.src = url;
  img.alt = t("panel.shotAlt");
  img.title = t("panel.shotPreview");
  // ★ 2026-10-21（master）：点图打开**预览弹层**（可放大看、可复制），
  //   替换原先「原地换一个 CSS 类」的做法 —— 那只是在消息流里把图撑高，
  //   既看不清细节，也拿不走图。
  //   `bindImagePreview` 同时补了键盘可达（Enter/空格打开），热区是整个缩略图。
  bindImagePreview(img, t("panel.shotAlt"));
  // ★ 2026-12-04：图插在**回答之上** ⇒ 必须补 scrollTop，否则用户正在读的那段
  //   会被整体推下去（实测 205px）。原来这里只有 `scrollSoon()`，而它此刻是空转的
  //   （本轮已 off），等于什么都没做 —— 这就是"回答完成时鼠标图标抖动"的主因。
  keepViewportStable(() => {
    note.appendChild(img);
    note.classList.remove("sel-empty");
  });
  scrollSoon();
}

// ⚠ 取图是**附加信息**：失败一律静默（不显示），绝不让会话面板报错、也绝不阻塞消息流。
async function attachShot(note: HTMLElement, kid: number | null): Promise<void> {
  // ★ 2026-10-21：编号**必须由调用方传入**（本轮落库事件自带），不再读 `lastKnowledgeId`。
  //   旧实现传空即返回、有条即跳过，两个判断叠加起来造成了「晚一轮」。
  if (!kid) return;
  if (note.querySelector(".sel-shot")) return;
  // 同一容器只认一个编号：防止上一轮在飞的请求回来贴到这一轮身上。
  if (note.dataset.kid && note.dataset.kid !== String(kid)) return;
  note.dataset.kid = String(kid);
  try {
    const url = await invoke<string | null>("selection_screenshot", { knowledgeId: kid });
    if (!url) {
      // ★ 2026-10-21：取不到图**收起，不删**。
      //   旧实现 `note.remove()` 会把这个「已经在回答上方占好位」的条删掉，
      //   随后来的图只能回落到最近一条回答气泡下面 ⇒ 位置错乱。
      //   收起后容器与轮次对应关系还在，本轮若再有事件还能补图。
      if (!note.textContent) note.classList.add("sel-empty");
      return;
    }
    renderShotInto(note, url);
  } catch {
    // 第 35 轮原意：取不到图就不显示这条（界面不再靠文字兜底，那文字不是用户圈的）。
    // ★ 2026-10-21：改为**收起**而非删除 —— 删掉会让随后到的图无处可落（位置错乱源头之二）。
    if (!note.textContent) note.classList.add("sel-empty");
  }
}

// 第 35 轮（master：「不要有『已圈选 · 31 字』这个显示」「像用户发的截图」）：
// **不再渲染任何文字** —— 不显示字数、不显示「已圈选」、也不显示系统提取的原文。
//
// 为什么连原文也不显示：那段原文**不是用户圈的** —— UIA 在 webview 上返回的是
// 「整个文本节点」（实测 31 / 143 字，而用户只圈了一个词，见 §N.29）。
// 把那行字摆在界面上，只会让人以为「我圈了这么多」。**像用户发的图片那样，只有图。**
//
// 可观测性没有丢：日志里有第 33 轮加的「超容」提示；卡片里仍有「## 依据（原文，可回看）」。
function pushSelectionNote(kid: number | null = null, text?: string, target = msgs) {
  const d = document.createElement("div");
  d.className = "msg selection";
  if (text?.trim()) {
    const excerpt = document.createElement("div");
    excerpt.className = "sel-body";
    excerpt.textContent = text.trim().slice(0, 320);
    d.append(excerpt);
  }
  target.append(d);
  scrollSoon();
  if (kid) void attachShot(d, kid);
  return d;
}

/** 取回答气泡里的 markdown 容器（流式渲染的目标节点）。 */
function mdBodyOf(el: HTMLElement): HTMLElement {
  let body = el.querySelector<HTMLElement>(".md");
  if (!body) {
    body = document.createElement("div");
    body.className = "md";
    el.appendChild(body);
  }
  return body;
}

/** 面板内展示可读提示（判读失败/降级原因；非堆栈、非调试日志）。 */
function pushNote(text: string) {
  const d = document.createElement("div");
  d.className = "msg msg-note";
  d.textContent = text;
  msgs.appendChild(d);
  scrollSoon();
  return d;
}

// A capture can start while a typed follow-up is still arriving. Each stream owns its
// placeholder, answer, selection and saved-card link, independent of the tab on screen.
interface Round {
  question?: string;
  id?: string;
  waiting: HTMLElement;
  answer?: HTMLDivElement;
  renderer?: StreamRenderer;
  selection?: HTMLDivElement;
  captureId?: number;
  finished: boolean;
}

let followup: Round | undefined;
const captures = new Map<number, Round>();
let latestCapture = 0;
let contextRound: Round | undefined;

function activeCapture() {
  let active: Round | undefined;
  for (const round of captures.values()) if (!round.finished) active = round;
  return active;
}
let languageBusy = false;
let ignoreCapture = false;
let lastAnswerId: string | undefined;
let requestNumber = 0;

function busyMode(): Mode | null {
  if (languageBusy) return "lang";
  const capture = activeCapture();
  if (capture) return capture.selection?.parentElement === langMsgs ? "lang" : "explain";
  return followup ? "explain" : null;
}

function waitingFor(label: string, host = msgs): Round {
  const waiting = document.createElement("div");
  waiting.className = "msg judging";
  waiting.setAttribute("role", "status");
  waiting.textContent = label;
  const dots = document.createElement("span");
  dots.className = "dots";
  waiting.appendChild(dots);
  host.appendChild(waiting);
  return { waiting, finished: false };
}

function clearJudging(id?: number) {
  if (!id) return;
  const capture = captures.get(id);
  if (!capture) return;
  capture.finished = true;
  captures.delete(id);
  return capture.waiting;
}

function finish(round: Round) {
  round.waiting.remove();
  round.renderer?.flush();
  round.renderer = undefined;
  round.finished = true;
  if (round === followup) followup = undefined;
  composer.refresh();
}

function showIssue(round: Round, reason: string) {
  finish(round);
  const note = pushNote(reason);
  const place = round.answer?.closest(".message-row") ?? round.selection;
  if (place?.parentElement) place.after(note);
  if (!round.question) return;
  const question = round.question;
  const edit = document.createElement("button");
  edit.className = "kbtn";
  edit.textContent = t("panelUI.edit");
  edit.onclick = () => {
    void composer.selectMode("explain").then((ok) => { if (ok) composer.insert(question); });
  };
  note.append(" ", edit);
}

function applyChunk(chunk: Chunk) {
  const typed = !!chunk.request_id;
  if (typed && chunk.request_id !== followup?.id) return;
  let round = typed ? followup : captures.get(chunk.capture_id || 0);
  if (!typed) {
    if (!round && (ignoreCapture || chunk.capture_id)) return;
    if (!round || round.finished) {
      // Unnumbered events come from tablet selection and the bundled self-test.
      if (chunk.done && !chunk.text) return;
      const placeholder = waitingFor(t("panel.judging"), round?.selection?.parentElement ?? msgs);
      if (round?.selection) round.selection.after(placeholder.waiting);
      round = { ...placeholder, captureId: chunk.capture_id, selection: round?.selection };
      captures.set(chunk.capture_id || 0, round);
      if (!chunk.capture_id || latestCapture === chunk.capture_id) contextRound = round;
    }
  }
  if (!round) return;
  if (chunk.is_error) {
    showIssue(round, chunk.text || t("panel.verdictFailed"));
    return;
  }
  if (chunk.text || chunk.answer) {
    if (!round.answer) {
      const placeholder = round.waiting;
      if (placeholder.parentElement === msgs) {
        scrollAnchor = placeholder.previousElementSibling as HTMLElement | null;
        scrollMode = scrollAnchor ? "anchor" : "follow";
      } else anchorBeforeAnswer();
      const answer = pushMsg("assistant", "");
      if (placeholder.parentElement) placeholder.replaceWith(answer.closest(".message-row")!);
      round.answer = answer;
      round.renderer = new StreamRenderer(mdBodyOf(answer));
    }
    if (chunk.text) round.renderer!.append(chunk.text);
    if (chunk.answer) round.renderer!.setFull(chunk.answer);
    scrollSoon();
  }
  if (!chunk.done) return;
  const text = round.renderer?.visibleText.trim();
  if (round.answer && text) {
    if (round === contextRound && msgs.contains(round.answer)) {
      if (round.question) history.push({ role: "user", content: round.question });
      history.push({ role: "assistant", content: text });
    }
    attachAnswerActions(round.answer, text);
    if (chunk.attachments) renderAttachments(round.answer, chunk.attachments);
    if (chunk.request_id) {
      lastAnswerId = chunk.request_id;
      if (chunk.knowledge_id) {
        if (round === contextRound) lastKnowledgeId = chunk.knowledge_id;
        void markAnswerSaved(chunk.knowledge_id, round.answer);
      } else {
        pushNote(t("panelUI.failed"));
      }
    }
  }
  finish(round);
  scrollNow();
  scrollMode = "off";
}

interface CaptureStart {
  capture_id?: number;
  language?: boolean;
  text?: string;
  shot?: string | null;
}

void listen<CaptureStart>("t03-panel-judging", ({ payload }) => {
  ++revision;
  beginRound();
  const id = payload?.capture_id || 0;
  if (captures.has(id)) finish(captures.get(id)!);
  ignoreCapture = false;
  const box = payload.language ? langMsgs : msgs;
  if (box === langMsgs) box.querySelector<HTMLButtonElement>(".lang-review-head button")?.click();
  const selection = pushSelectionNote(null, payload?.text, box);
  if (payload?.shot) renderShotInto(selection, payload.shot);
  const round = { ...waitingFor(t("panel.judging"), box), captureId: id, selection };
  captures.set(id, round);
  if (id >= latestCapture || !id) {
    latestCapture = Math.max(latestCapture, id);
    if (box === msgs) {
      contextRound = round;
      lastKnowledgeId = null;
    }
  }
  // Slow screen readers may return a previous selection after its successor.
  const later = Array.from(captures.values()).find((other) =>
    id && (other.captureId ?? 0) > id && other.selection?.parentElement === box);
  later?.selection?.before(selection, round.waiting);
  if (box === langMsgs) scrollLanguage();
  composer.refresh();
});

void listen<{ capture_id?: number }>("panel-structured", ({payload}) => {
  const capture = captures.get(payload?.capture_id || 0);
  if (capture?.answer) renderAttachments(capture.answer, JSON.stringify(payload ?? {}));
});
void listen<Chunk>("popup-chunk", ({payload}) => applyChunk(payload));
void listen<Chunk>("panel-chunk", ({payload}) => applyChunk(payload));

void listen<{ knowledge_id: number; kind?: string; capture_id?: number }>("t03-knowledge-saved", ({ payload }) => {
  if (payload?.kind === "ask" || !payload?.knowledge_id) return;
  const capture = captures.get(payload.capture_id || 0);
  if (!capture) return;
  if (capture === contextRound) lastKnowledgeId = payload.knowledge_id;
  if (capture.selection) void attachShot(capture.selection, payload.knowledge_id);
  if (capture.answer) void markAnswerSaved(payload.knowledge_id, capture.answer);
});

void listen<{ side: string }>("t03-panel-side", (ev) => {
  cardEl.dataset.side = ev.payload?.side === "right" ? "right" : "left";
});
void listen<{ request_id?: string; capture_id?: number; ok: boolean; reason?: string }>("t03-panel-verdict", ({payload}) => {
  if (!payload || payload.ok) return;
  const round = payload.request_id ? followup : captures.get(payload.capture_id || 0);
  if (payload.request_id && payload.request_id !== round?.id) {
    // A failed save follows an otherwise complete answer. Do not unlock another question.
    if (payload.request_id === lastAnswerId && payload.reason) notice(payload.reason);
    return;
  }
  if (!payload.request_id && ignoreCapture) return;
  const reason = payload.reason || t("panel.verdictFailed");
  if (round && !round.finished) showIssue(round, reason);
  else notice(reason);
});
void listen<{ request_id?: string; capture_id?: number; used: boolean; detail?: string }>("t03-search-note", ({payload}) => {
  if (!payload || (payload.request_id && payload.request_id !== followup?.id)) return;
  const round = payload.request_id ? followup : captures.get(payload.capture_id || 0);
  if (!round || round.finished) return;
  const note = pushNote(payload.detail || (payload.used ? t("panel.onlineTag") : t("panel.offlineTag")));
  round.waiting.before(note);
});
void listen<{ request_id?: string; detail?: string; no_background?: boolean }>("t03-prompt-note", ({payload}) => {
  if (!payload || (payload.request_id && payload.request_id !== followup?.id)) return;
  const text = payload.no_background ? t("cardlist.renderGrid.02") : payload.detail;
  if (!text) return;
  const note = pushNote(text);
  if (payload.request_id) followup?.waiting.before(note);
});

function scrollLanguage() {
  requestAnimationFrame(() => {
    if (langMsgs.querySelector(".lang-review")) {
      langMsgs.scrollTop = 0;
      return;
    }
    const last = langMsgs.lastElementChild as HTMLElement | null;
    if (last) langMsgs.scrollTop = last.offsetTop - langMsgs.offsetTop;
    composer.updateLatest();
  });
}

function ask({ mode, text, background }: Submission) {
  ++revision;
  if (mode === "lang") {
    languageBusy = true;
    const row = document.createElement("div");
    row.className = "message-row user";
    const user = document.createElement("div");
    user.className = "msg user";
    user.textContent = text;
    row.append(user);
    langMsgs.append(row);
    scrollLanguage();
    void invoke("lang_rerun", { text }).catch(() => {
      languageBusy = false;
      composer.refresh();
      notice(t("panelUI.failed"));
      if (composer.mode() === "lang") composer.insert(text);
    });
    return;
  }
  beginRound();
  pushMsg("user", text);
  const id = Date.now() + "-" + (++requestNumber);
  const round = { ...waitingFor(t("panelUI.working")), question: text, id };
  followup = contextRound = round;
  void emit("t03-panel-ask", {
    request_id: id, question: text, history: history.slice(-200), parent_id: lastKnowledgeId,
    force_bg: background,
  }).catch(() => {
    if (round === followup) showIssue(round, t("panelUI.failed"));
  });
}

async function stop() {
  const round = activeCapture() ?? (languageBusy ? undefined : followup);
  if (!round && languageBusy) await invoke("judge_abort");
  if (!round) return;
  if (round.id) {
    const stopped = await invoke<boolean>("panel_stop_ask", { requestId: round.id });
    if (!stopped || round !== followup) return;
  } else {
    await invoke("judge_abort");
    // judge_abort cancels all in-flight screen captures, never a typed follow-up.
    for (const [id, item] of captures) {
      if (item.finished) continue;
      captures.delete(id);
      if (!id) ignoreCapture = true;
      showIssue(item, t("panelUI.stopped"));
    }
  }
  if (!round.finished) showIssue(round, t("panelUI.stopped"));
}

const composer = bindComposer({
  ask, stop, busy: busyMode, review: openReviewQueue,
  hasAnswer: () => history.some((entry) => entry.role === "assistant"),
  aboveLatest: () => { scrollMode = "follow"; },
});
bindLangPanel({
  msgs: langMsgs,
  clearJudging,
  scrollSoon: scrollLanguage,
  setBusy: (busy) => { languageBusy = busy; composer.refresh(); },
  canLookup: () => {
    if (!busyMode()) return true;
    notice(t("panelUI.busy"));
    return false;
  },
});

// ★ lab 专用开屏态（批3）：`?labpanel=card`
//
// 存在理由：面板要「有真实会话」才看得到回答卡，而无头截图既等不到事件、
// 也造不出会话 —— 于是「完整正文 + 要点索引 + 依据」这几个**本轮新增的渲染**没法被目视验证。
// 这里让页面开屏即渲染一张样例回答卡，把该状态变成可采集的。
// ⚠ 只读 URL 参数、不改任何默认行为：生产环境 URL 不会带 `labpanel`。
{
  const want = new URLSearchParams(location.search).get("labpanel");
  // `card` 为向后兼容保留（旧采集脚本可能还在用），`chat` 是改版后的正名。
  if (want === "chat" || want === "card") {
    const qRow = document.createElement("div");
    qRow.className = "message-row user";
    const qWrap = document.createElement("div");
    const q = document.createElement("div");
    q.className = "msg user";
    q.textContent = t('panelraw.top.01');
    qWrap.appendChild(q);
    const qTime = document.createElement("div");
    qTime.className = "message-time";
    qTime.textContent = formatMsgTime();
    qWrap.appendChild(qTime);
    qRow.appendChild(qWrap);
    msgs.appendChild(qRow);

    // 2026-09-22 判读交互改版：lab 开屏态也要造**与生产一致**的结构 ——
    // 原来是造知识卡片（`.msg--card` + `.kb-card*`），那正是本次要废掉的形态，
    // 拿它做验证会验错东西。现在造普通对话气泡 + `.md` 正文。
    const aRow = document.createElement("div");
    aRow.className = "message-row assistant";
    const aWrap = document.createElement("div");
    const a = document.createElement("div");
    a.className = "msg assistant";
    const body = document.createElement("div");
    body.className = "md";
    body.innerHTML = md.render(
      t('panelraw.top.02')
    );
    a.appendChild(body);
    // 「已存为知识卡」轻量标记（卡片退居后台，但保留可确认的痕迹）
    const saved = document.createElement("div");
    saved.className = "msg-saved";
    const dot = document.createElement("span");
    dot.textContent = "·";
    const stxt = document.createElement("span");
    stxt.textContent = t('panelraw.top.03');
    saved.appendChild(dot);
    saved.appendChild(stxt);
    a.appendChild(saved);
    aWrap.appendChild(a);
    const aTime = document.createElement("div");
    aTime.className = "message-time";
    aTime.textContent = formatMsgTime();
    aWrap.appendChild(aTime);
    aRow.appendChild(aWrap);
    msgs.appendChild(aRow);

    renderAttachments(
      a as HTMLElement,
      JSON.stringify({
        index: [t('panelraw.top.04'), t('panelraw.top.05'), t('panelraw.top.06')],
        quote: t('panelraw.top.07'),
        followups: [t('panelraw.top.08'), t('panelraw.top.09')],
      })
    );
    scrollSoon();
  }
}

// ── 批3：侧栏滑入/滑出 ──
// 窗口的尺寸与位置由 Rust 定量（贴球所在显示器右缘），动画只作用在卡片上：
// ── 窗口控制（2026-09-22 批次2：从「贴边侧栏」改为「豆包式对话浮窗」）──────
//
// master：「KMP 的会话弹窗不要采用侧边栏形式，改为与豆包会话弹窗一致的模式」+「完全往豆包靠拢」
// 拍板：Q1=A（无边框 + 自绘缩放手柄）、Q2=A（最小化=收起）、Q3=A（关闭保留会话）。
//
// ⚠ 旧实现（已删）：`t03-panel-open/close` 驱动 `#card` 的 `translateX` 滑入滑出 ——
// 那是"从屏幕边缘推进来"的语义，浮窗是"出现在某处"，两者不兼容，故整段移除。
// `t03-panel-open` 仍保留监听，但只做「滚到底」（不再动 transform）。
void listen("t03-panel-open", () => {
  composer.refresh();
  void loadAppearance(true);
  void syncPin();
});

const win = getCurrentWindow();

/// 窗口几何（位置 + 尺寸）记忆。**存逻辑像素** ——
/// `outerPosition()`/`innerSize()` 返回的是**物理**像素，除以 `scaleFactor()` 才是逻辑；
/// 物理值在不同缩放的显示器间不等价（今天刚在 DPI 上踩过这个坑）。
const GEO_KEY = "kmp.panel.geo";
let geoRestored = false;

async function saveGeo(): Promise<void> {
  try {
    const [pos, size, sf, pinned] = await Promise.all([
      win.outerPosition(),
      win.innerSize(),
      win.scaleFactor(),
      win.isAlwaysOnTop().catch(() => null),
    ]);
    const s = sf > 0 ? sf : 1;
    localStorage.setItem(
      GEO_KEY,
      JSON.stringify({
        x: pos.x / s,
        y: pos.y / s,
        w: size.width / s,
        h: size.height / s,
        // 置顶状态一并记忆（方案 §4.2 明确要求「下次打开保持」）。
        // 跟几何放**同一条记录**：它们都是"窗口状态"，分成两处只会多一个会不同步的地方。
        // 读不到（null）时**不写这个键**，而不是写 null —— 免得把上次记住的值清掉。
        ...(pinned === null ? {} : { pin: pinned }),
      })
    );
  } catch {
    // 几何保存失败不打扰用户（下次打开回到默认位置即可，不影响任何功能）
  }
}

/// 记忆的位置是否仍落在**某块显示器的工作区内**。
///
/// 为什么必须校验：窗口记忆在 A 屏右下角 → 用户拔掉 A 屏 / 改分辨率 →
/// 下次打开若照原样 `setPosition`，窗口会落在**已不存在的坐标**上
/// ⇒ 用户看不见窗口，会以为"坏了"。
async function positionStillVisible(x: number, y: number, w: number, h: number): Promise<boolean> {
  try {
    const mons = await availableMonitors();
    if (!mons.length) return true; // 取不到显示器列表 → 不阻断（宁可显示也不误判）
    // 记忆坐标使用逻辑像素。至少留出一段可拖拽的标题栏。
    return mons.some((m) => {
      const area = m.workArea ?? m;
      const scale = m.scaleFactor || 1;
      const mx = area.position.x / scale;
      const my = area.position.y / scale;
      const right = mx + area.size.width / scale;
      const bottom = my + area.size.height / scale;
      return x + w - 120 > mx + 36 && x < right - 60 && y >= my - 8 && y + Math.min(h, 48) <= bottom;
    });
  } catch {
    return true; // 查询失败不阻断恢复
  }
}

/// 恢复上次几何。窗口尺寸/位置的单位是**逻辑**像素（与 tauri.conf.json 同口径）。
///
/// ⚠ 位置恢复前做**越界校验**：记忆位置若已不在任何显示器上（换屏/改分辨率），
/// 则**只恢复尺寸、放弃位置**（交给系统默认居中）——
/// 「窗口跑到看不见的地方」比"位置不准"严重得多。
async function restoreGeo(): Promise<void> {
  if (geoRestored) return;
  geoRestored = true;
  try {
    const raw = localStorage.getItem(GEO_KEY);
    if (!raw) return;
    const g = JSON.parse(raw) as { x: number; y: number; w: number; h: number; pin?: boolean };
    // 尺寸下限与 tauri.conf.json 的 minWidth/minHeight 对齐，避免恢复出不可用的窗口
    // ★ 2026-10-21：原先这里写 360 / 420，与配置里的 340 / 400 **不一致** ——
    //   用户拖到最小时存的尺寸，下次打开会被"撑"大一点。现统一为配置值。
    const w = Math.max(340, Math.round(g.w));
    const h = Math.max(400, Math.round(g.h));
    await win.setSize(new LogicalSize(w, h));
    const x = Math.round(g.x);
    const y = Math.round(g.y);
    if (await positionStillVisible(x, y, w, h)) {
      await win.setPosition(new LogicalPosition(x, y));
    } else {
      // 位置已越界：不恢复位置（保留系统默认），并清掉记忆避免每次都被判越界
      localStorage.removeItem(GEO_KEY);
    }
    // 置顶状态恢复（方案 §4.2「下次打开保持」）。
    // 必要性：tauri.conf.json 里写死 alwaysOnTop:true，用户一旦关掉置顶，
    // 不恢复的话下次打开又会被系统配置"顶"回去，开关形同虚设。
    if (typeof g.pin === "boolean") {
      await win.setAlwaysOnTop(g.pin);
    }
  } catch {
    // 恢复失败（数据损坏等）→ 用配置默认值，不影响功能
  }
}

// ── 拖动窗口：桌面走系统拖动，平板自绘（2026-10-23 第 3 批 3.4）──────────────
//
// 桌面：`win.startDragging()` —— 系统接管，跟手、有惯性、松手自己落位。
// 平板：**必须**自己算。原因（结构性，不是参数没调好）：
//   面板已经被搬进独立的 `TYPE_APPLICATION_OVERLAY` 系统浮窗（见
//   `android-app/PanelOverlay.kt`），而 tao 的 Android Window 里
//   `start_dragging` 是**空实现** ⇒ 按下去什么都不发生。
//   于是这里改成：pointerdown 记起点 → pointermove 把累计位移交给 Rust
//   （`panel_overlay_move`，它负责 clamp 在屏内并 `updateViewLayout`）
//   → pointerup 让 Rust 落盘记住（`panel_overlay_save_pos`）。
//
// ⚠ 为什么位置起点要问 Rust（`panel_overlay_geometry`）：
//   首次打开的位置是 Rust 算的（上次记忆 / 右下角），前端不知道那个坐标。
//   只算"拖了多少"而没有起点，第一次拖动就会把面板瞬移到屏幕左上角。
// ⚠ 拖动期间**不写 localStorage 的 GEO_KEY**：那是桌面几何（逻辑像素、
//   给 `restoreGeo` 用的）。平板的位置记在 Rust 侧（`kmp_dirs::panel_pos`），
//   两套坐标系不能混（桌面是逻辑像素、平板是物理像素）。
// ⚠ 拖动必须用「手指在整块屏幕上的坐标」（screenX/screenY），**不能**用
//   clientX/clientY（手指在窗口内的坐标）。原因：面板自己在跟着手指移动，
//   若以窗口为参照系，窗口每往左移一格，手指在窗口里的坐标就往右退一格，
//   两者互相抵消 ⇒ 实测拖 800px 面板只走了 19px，跟手性丢掉一大半。
//   screenX/screenY 的参照系是屏幕，不受窗口自身移动影响，位移才是真实位移。
//   （实测同一次滑动：屏幕坐标位移 -32，窗口内坐标位移只有 -15。）
let dragOrigin: { sx: number; sy: number; ox: number; oy: number } | null = null;
// 手指按下的位置先同步记一份：等 geometry 回来的那几毫秒里手指可能已经在动了，
// 用按下瞬间的屏幕坐标当基准，不丢开头那一段位移。
let dragStart: { sx: number; sy: number } | null = null;

document.getElementById("drag")!.addEventListener("pointerdown", (e) => {
  if (e.pointerType !== "touch") return; // 桌面交给下面的 mousedown
  e.preventDefault();
  dragStart = { sx: e.screenX, sy: e.screenY };
  void (async () => {
    try {
      const g = await invoke<{ x: number; y: number; w: number; h: number; dpr: number }>(
        "panel_overlay_geometry",
        {}
      );
      const base = dragStart ?? { sx: e.screenX, sy: e.screenY };
      // 屏幕坐标是 CSS 像素，Rust 那边要物理像素 ⇒ 乘 dpr。
      dragOrigin = { sx: base.sx, sy: base.sy, ox: g.x, oy: g.y };
      (e.target as HTMLElement).setPointerCapture?.(e.pointerId);
    } catch (err) {
      dragStart = null;
      console.warn("[panel] 取面板浮窗位置失败，这次拖动不生效：", err);
    }
  })();
});

document.getElementById("drag")!.addEventListener("pointermove", (e) => {
  if (!dragOrigin || e.pointerType !== "touch") return;
  const dpr = window.devicePixelRatio || 1;
  const dx = (e.screenX - dragOrigin.sx) * dpr;
  const dy = (e.screenY - dragOrigin.sy) * dpr;
  void invoke("panel_overlay_move", {
    x: dragOrigin.ox + dx,
    y: dragOrigin.oy + dy,
  }).catch(() => {
    // 单帧落帧失败（比如瞬间切后台）不值得弹提示，下一帧会自己纠正
  });
});

function endDrag(): void {
  if (!dragOrigin) {
    dragStart = null;
    return;
  }
  dragOrigin = null;
  dragStart = null;
  void invoke("panel_overlay_save_pos", {}).catch(() => {
    // 记不住位置不影响使用（下次回默认位），不打搅用户
  });
}

document.getElementById("drag")!.addEventListener("pointerup", (e) => {
  if (e.pointerType !== "touch") return;
  endDrag();
});

// 手势被系统打断（来电、切后台、被别的浮窗抢走）也要落盘，否则这次拖动的位置白拖
document.getElementById("drag")!.addEventListener("pointercancel", (e) => {
  if (e.pointerType !== "touch") return;
  endDrag();
});

// 桌面拖动窗口：按住标题栏拖拽区
document.getElementById("drag")!.addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  // 平板已经由上面的 pointerdown 接管；这里再拦一次是防止两套逻辑同时跑
  if (isAndroidSync()) return;
  void win.startDragging();
});
// 缩放窗口：右下角自绘手柄（Q1=A）
document.getElementById("resize")!.addEventListener("mousedown", (e) => {
  e.preventDefault();
  void win.startResizeDragging("SouthEast");
});

// 平板上把两个「桌面上才有意义」的控件藏掉，理由都是同一条：背后调的是 Tauri
// 的窗口 API，而 Android 上那些是空实现（或者直接报错）—— 留着就是假按钮。
//   ① 右下角「拉大缩小」手柄 —— startResizeDragging 在平板上没反应。
//      （master 2026-10-22 拍板：平板面板先只做拖动，大小固定。）
//   ② 标题栏右键菜单里的「置顶窗口」—— isAlwaysOnTop/setAlwaysOnTop 在平板上
//      直接抛错（实测），点了只会静默失败，文字还一直卡在「置顶窗口」。
//      平板面板本身就是系统浮窗，永远在最上层，不需要也不能手动关掉置顶。
// 桌面完全不受影响：这一段只在 android 为真时执行。
void getPlatform().then((p) => {
  if (!p.android) return;
  const handle = document.getElementById("resize");
  if (handle) handle.style.display = "none";
  const pinItem = document.getElementById("pin");
  if (pinItem) pinItem.hidden = true;
  pinOption.hidden = true;
});

function resetChat() {
  revision++;
  beginRound();
  msgs.replaceChildren();
  history.length = 0;
  lastKnowledgeId = null;
  lastAnswerId = undefined;
  captures.clear();
  contextRound = undefined;
  ignoreCapture = true;
  composer.resetOptions();
  input.focus();
}

const freshDialog = document.getElementById("fresh-dialog") as HTMLDialogElement;
async function newChat() {
  if (busyMode()) return notice(t("panelUI.busy"));
  const current = revision;
  if (composer.hasDraft()) {
    if (freshDialog.open) return;
    freshDialog.returnValue = "cancel";
    freshDialog.showModal();
    await new Promise<void>((resolve) => freshDialog.addEventListener("close", () => resolve(), { once: true }));
    if (freshDialog.returnValue !== "new" || current !== revision) return;
  }
  if (!await composer.selectMode("explain") || busyMode() || current !== revision) return;
  resetChat();
}
document.getElementById("newchat")!.onclick = () => void newChat();
document.getElementById("history")!.onclick = () => void restoreRecentSession();
void listen("t03-panel-newchat", () => void newChat());

const pinBtn = document.getElementById("pin") as HTMLButtonElement;
const pinOption = document.getElementById("pin-option") as HTMLButtonElement;
async function syncPin() {
  try {
    const on = await win.isAlwaysOnTop();
    const label = on ? t("panel.unpin") : t("panel.pin");
    pinBtn.classList.toggle("on", on);
    pinBtn.setAttribute("aria-pressed", String(on));
    pinBtn.setAttribute("aria-label", label);
    pinBtn.title = label;
    pinOption.classList.toggle("on", on);
    pinOption.setAttribute("aria-checked", String(on));
    pinOption.querySelector("span")!.textContent = label;
  } catch {
    pinBtn.hidden = pinOption.hidden = true;
  }
}
pinBtn.onclick = pinOption.onclick = async () => {
  pinBtn.disabled = pinOption.disabled = true;
  try {
    await win.setAlwaysOnTop(!(await win.isAlwaysOnTop()));
    await syncPin();
    await saveGeo();
  } catch {
    notice(t("panelUI.failed"));
  } finally {
    pinBtn.disabled = pinOption.disabled = false;
  }
};

const headCtx = document.getElementById("head-ctx")!;
const more = document.getElementById("more")!;
function closeHeadCtx() {
  headCtx.classList.remove("open");
  more.setAttribute("aria-expanded", "false");
}
function openHeadCtx(x: number, y: number) {
  headCtx.classList.add("open");
  more.setAttribute("aria-expanded", "true");
  headCtx.style.left = Math.max(6, Math.min(x, cardEl.clientWidth - headCtx.offsetWidth - 6)) + "px";
  headCtx.style.top = Math.max(6, Math.min(y, cardEl.clientHeight - headCtx.offsetHeight - 6)) + "px";
  headCtx.querySelector("button")?.focus();
}
more.onclick = () => {
  if (headCtx.classList.contains("open")) closeHeadCtx();
  else openHeadCtx(cardEl.clientWidth, more.getBoundingClientRect().bottom);
};
document.getElementById("head")!.oncontextmenu = (ev) => {
  if ((ev.target as Element).closest(".wbtn")) return;
  ev.preventDefault();
  openHeadCtx(ev.clientX, ev.clientY);
};
headCtx.onkeydown = (ev) => {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(ev.key)) return;
  ev.preventDefault();
  const buttons = Array.from(headCtx.querySelectorAll<HTMLButtonElement>("button:not([hidden]):not(:disabled)"));
  const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
  const step = ev.key === "ArrowUp" ? -1 : 1;
  const next = ev.key === "Home" ? 0 : ev.key === "End" ? buttons.length - 1 : (index + step + buttons.length) % buttons.length;
  buttons[next]?.focus();
};
window.addEventListener("click", (ev) => {
  if (!more.contains(ev.target as Node)) closeHeadCtx();
});
window.addEventListener("focusin", (ev) => {
  if (!headCtx.contains(ev.target as Node) && !more.contains(ev.target as Node)) closeHeadCtx();
});

function hidePanel() {
  void stopSpeaking();
  void saveGeo();
  void invoke("panel_hide").catch(() => notice(t("panelUI.failed")));
}
document.getElementById("close")!.onclick = hidePanel;
window.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || e.isComposing || e.keyCode === 229 || e.defaultPrevented) return;
  if (document.querySelector('dialog[open], [role="dialog"], .kmp-modal-mask, .img-lb')) return;
  if (headCtx.classList.contains("open")) {
    closeHeadCtx();
    more.focus();
    return;
  }
  if (!composer.dismiss()) hidePanel();
});

void win.onResized(() => {
  void saveGeo();
});
void win.onMoved(() => {
  void saveGeo();
});

// 打开时恢复几何 + 置顶状态；两者都改完后再同步一次 📌 高亮。
// ⚠ 顺序有语义：先 syncPin 再 restore 会读到**恢复前**的状态，
//   于是按钮高亮与实际置顶相反（看起来像"开关坏了"）。
void restoreGeo().then(() => syncPin());
