// KMP 侧连会话面板（T03 + T04 元信息操作）：
//  - 点击悬浮球展开/收起（Rust 端 t03-panel-toggle 处理位置/显隐）；
//  - 流式：监听 panel-chunk（面板追问）与 popup-chunk（长按圈选后自动流式）；
//  - 多轮追问：Enter/发送 → emit t03-panel-ask {question, history, parent_id}，保留本会话上下文；
//    其中 parent_id 决定落库时**挂到已有卡的子层还是顶层新建**（Rust 侧读它算 8+2n 子编号），
//    是重要字段 —— 原注释的字段清单漏了它（2026-09-22 补）。
//  - T04：判读落库后收到 t03-knowledge-saved → 在回答下方挂 get/星标；删除走 knowledge_delete。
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
import { bindLangPanel, openReviewQueue } from "./app/lang/bind";

void warmPlatform();

// ⚠ 不 await 到阻塞渲染：面板的交互（输入框、清空、Esc 关窗）不该等字典。
//   静态文案在几百毫秒内到位即可，期间显示的是 HTML 里写的中文原文（= 真源），
//   不会出现"空白"或"key 露脸"。
void loadLocale().then(() => {
  applyStaticI18n();
  document.title = t("panel.title");
});

const msgs = document.getElementById("msgs")!;
const input = document.getElementById("q") as HTMLInputElement;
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

// ★ 2026-12-04：流式途中被「清空」时置真 —— 这一轮残余的 chunk 全部丢弃。
// 不这样做的话，清空后下一个 chunk 会立刻把气泡重建出来，用户会觉得「清空没生效」。
// ⚠ 这个标记**每轮开始都要复位**（见 `beginRound`）：万一这一轮流式因网络错误
//   永远等不到 `done`，留着它会把**下一轮**的回答也一并吞掉 —— 那才是真的坏。
let dropStream = false;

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
  dropStream = false; // 新一轮 ⟹ 上一轮可能残留的「丢弃」标记作废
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
  log("[panel] 用户手动滚动 ⇒ 本轮不再自动跟随");
}
msgs.addEventListener("wheel", stopFollowingByUser, { passive: true });
msgs.addEventListener("touchmove", stopFollowingByUser, { passive: true });
msgs.addEventListener("pointerdown", stopFollowingByUser);
msgs.addEventListener("keydown", (e) => {
  if (["PageUp", "PageDown", "ArrowUp", "ArrowDown", "Home", "End", " "].includes(e.key)) {
    stopFollowingByUser();
  }
});

// T04：pending 回答与知识 id 关联（落库事件到达时挂到最近一条 assistant 消息下）
let pendingMsg: HTMLDivElement | null = null;
// P0-2：当前会话最近一次成功落库的知识 id（追问子链挂它下面；无则 None → Rust 侧按顶层新建）
let lastKnowledgeId: number | null = null;

// ★ 2026-10-21（圈选截图错位修复的**归属令牌**）
//
// 病根（master 报的「只有第一次对 / 之后要么不出现、要么下一轮才出现在下面」）：
// 旧 `attachShot()` 读的是模块级 `lastKnowledgeId`，而这个值**只在落库后**
// （`t03-knowledge-saved`）才更新 ⇒ `pushSelectionNote()` 建条那一刻读到的是
// **上一轮**的编号，于是把上一张图贴进新条；等本轮事件到达时，
// `querySelector(".sel-shot")` 又判断「已经有图」直接跳过 ⇒ 每一轮的图都晚一轮出现。
// 若上一轮根本没图，`attachShot` 还会把这**新建的条整条删掉**，
// 随后的图只能回落到「最近一条回答气泡」下面 —— 就是「位置错乱」。
//
// 现在：建条只登记容器，编号**由本轮落库事件自己带着来填**，不再向全局状态猜。
let pendingSelection: HTMLDivElement | null = null;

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
async function markAnswerSaved(kid: number) {
  const el = pendingMsg;
  if (!el) return;
  // 第 22 轮 · 批5②：同一个气泡只许挂一次。
  // 本函数被两条路径调用（t03-knowledge-saved 事件、以及 restoreRecentSession 回放），
  // 改动前各自无脑 append ⇒ 截图里「· 已存为知识卡：…」连着出现两次，纯噪声。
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
        input.value = txt;
        ask();
      });
      wrap.appendChild(b);
    }
    el.appendChild(wrap);
  }
  scrollSoon();
}

// 阶段 H：面板重开恢复最近会话（父卡历史回放，上下文不丢 —— 验收点）。
//
// P2-3（对话真相源收敛）：
//   ① **恢复前必须清空内存历史** —— 改动前直接 `history.push(...)`，
//      若本会话已有内存消息（面板复开、或后续接入「切换卡片」），
//      就会与从 DB 重建的历史**叠加**，prompt 里出现重复轮次
//      （Rust 侧 trim_history 能防溢出，但语义已经错了）。
//   ② 真相源约定：**DB（conversation_msg）是持久真相源**，内存 history 只是
//      喂给 prompt 的投影。恢复即「按 DB 重建投影」，不得增量叠加。
//   ③ `limit: 1` 取「最近一个会话」在面板加载时是正确默认值（此刻尚无当前卡）；
//      将来若加入「切换卡片」，必须改为按该卡 root 清空并重载，而不是取全局最近会话。
async function restoreRecentSession() {
  try {
    const recents = await invoke<SessionSummary[]>("conversation_recent", { limit: 1 });
    if (!recents.length) return;
    const s = recents[0];
    history.length = 0;
    lastKnowledgeId = s.root_knowledge_id;
    const rows = await invoke<MsgRow[]>("conversation_history", { rootId: s.root_knowledge_id });
    let seenSelection = false;
    for (const m of rows) {
      if (m.role === "user") {
        // ⚠ 顺带对齐实时路径：`ask()` 里也是 `pushMsg("user", q)`（无 `Q · ` 前缀），
        //   原实现恢复时多套了前缀 ⇒ 同一条消息实时/恢复两种样子。
        pushMsg("user", m.content);
        history.push({ role: "user", content: m.content });
      } else if (m.role === "selection" || m.role === "selection_ctx") {
        // 前置项 #0（A，2026-09-22）：首轮那条**不是用户提的问题**，是「这次圈了什么」。
        // 原实现一律渲染成 `Q · <content>` —— 既冒充用户提问，又掩盖了
        // 「这段其实是含前后文的最大可用文本，不是真圈选」（实测：圈到 6 字，显示 82 字）。
        // 第 35 轮：不再传文本（界面不显示系统提取的原文，见 pushSelectionNote 的说明）。
        // 回放：本轮（会话起点）的 kid 已知 ⇒ 直接交给 attachShot 贴图。
        // ★ 2026-10-21：只给**第一条**圈选行配图（同一次会话的圈选图就是那张），
        //   否则一轮多行会重复贴同一张图。
        const shotKid = seenSelection ? null : s.root_knowledge_id;
        pushSelectionNote(shotKid);
        seenSelection = true;
        // ⚠ 仍要进内存 history：追问的 prompt 需要知道「这次在讲什么」。
        //   对模型而言它确实是 user 侧输入，故角色仍是 user。
        history.push({ role: "user", content: m.content });
      } else {
        const el = pushMsg("assistant", "");
        pendingMsg = el;
        // ★ 第 38 轮 **P0 修复**：**先渲染正文，再挂标记**（两个独立 if）。
        //
        // 改动前是 `if (ref) { 挂标记 } else if (content) { el.textContent = … }` ——
        // 而真实数据 **796/796 条 assistant 都有 ref**（792 个会话全中）⇒
        // **正文那一支永不执行** ⇒ 合计 **353,184 字**在「取回上一次会话」时
        // 一个字都不显示，用户只看到「已存为知识卡：xxx」。
        // 判据：`markAnswerSaved` 自己的 catch 注释写着「回答本身已在气泡里」——
        //   那个前提只在**实时路径**成立（先流式渲染、后挂标记），回放这条路从来没渲染过。
        //
        // ⚠ **不能只把 if 拆开**：原写法是 `el.textContent`（纯文本），拆开会把 `**…**`
        //   与 `- ` 原样露出来 ⇒ 比修之前更丑。要与**实时路径**一致用 markdown 渲染
        //   （2026-09-22 已给实时路径补过这个，注释原文：「观感差距就在这」——
        //   回放这条被漏掉了）。`md` 是模块级 markdown-it 实例（`html: false` ⇒ 不开 HTML）。
        //
        // 顺序：先写正文（进 `.md` 容器，由 `mdBodyOf` 建/取），再挂标记。
        if (m.content) {
          mdBodyOf(el).innerHTML = md.render(m.content);
        }
        if (m.ref_knowledge_id) {
          await markAnswerSaved(m.ref_knowledge_id);
        }
        if (m.suggestions) renderAttachments(el, m.suggestions);
        history.push({ role: "assistant", content: m.content });
        pendingMsg = null;
      }
    }
  } catch {
    /* 后端未就绪/无会话：静默，从空白对话开始 */
  }
}
// 第 22 轮 · Q2-A（master 拍板）：**默认新对话**。
//
// 改动前这里是无条件的 `void restoreRecentSession();` —— 面板每次加载（含 app 重启）
// 都把「全局最近一个会话」整段回放，于是打开就是上次的残留，下面一大片空白。
//
// 而 master 自己在《会话弹窗改造-豆包式浮窗-方案.md》里对齐豆包时写的是
// 「**关闭后多久再开是新对话**的策略开关」—— **实现与设计相反**。
//
// 现在：打开即新对话；上一次会话由标题栏的「取回上一次会话」按钮**显式**取回
// （取回前先 newChat()，保证是干净的一次按 DB 重建，不叠加）。
document.getElementById("history")!.addEventListener("click", () => {
  newChat();
  void restoreRecentSession();
});

// T04：判读落库成功 → 关联最近回答（阶段 H：先卡片化再挂 get/星标/删除）
void listen<{ knowledge_id: number; code: string; kind?: string }>("t03-knowledge-saved", (ev) => {
  if (!ev.payload?.knowledge_id) return;
  const kid = ev.payload.knowledge_id;
  lastKnowledgeId = kid;
  // ★ 2026-10-21：只有「圈选」才准往圈选条贴图。
  //
  // 这条通知有**四个**发出点：主判读、判读流式失败回落、面板追问、学习区解释卡。
  // 旧实现不分来源，一律去找「最近的圈选条」贴图 ⇒ 追问/学习区也会来改圈选条
  // （追问卡本身没有圈选截图，取不到就按旧逻辑把条删掉 ⇒ 圈选图消失）。
  // 现在后端在载荷里带上 `kind`，非圈选一律不碰圈选条。
  //
  // 兼容：旧后端不发 `kind` 时按 "selection" 处理（宁可贴，不要整片不显示）。
  const kind = ev.payload.kind ?? "selection";
  if (kind === "selection") {
    let note = pendingSelection;
    if (!note) {
      // 兜底：判读开始的通知没收到（页面刚重载、或那一轮判断事件丢失）时，
      // 圈选条还没建。此时**补建一条**再贴图 —— 位置会落在对话框末尾（不是回答上方），
      // 但「图看得到」比「位置完美但整轮没图」更重要；正常路径不会走到这里。
      pushSelectionNote();
      note = pendingSelection;
    }
    if (note) void attachShot(note, kid);
  }
  void markAnswerSaved(kid).finally(() => {
    attachKnowledgeBar(kid, ev.payload.code ?? "");
  });
});

// ★ 批 C3（2026-09-27）：`t03-clarify-asked` 的监听与整块渲染**已删除**。
//
// 改动前这里渲染「为把卡建准，请先澄清：…」+ 选项按钮，点选后把
// 「（用户澄清：…）请基于此判断」塞进输入框再问一轮。
// 用户判定该交互**让使用变复杂** ⇒ 连事件、UI、prompt 字段一起下线（Rust 侧同步删）。
// 替代方案在回答规范里：信息不足时按最可能的解读作答，末段一句说明按哪种解读。
//
// 保留这段注释是刻意的：让后来者知道这里**曾经有什么、为什么没了**，
// 而不是看到空白又把它加回来。

function attachKnowledgeBar(knowledgeId: number, code: string) {
  // 挂到最近一条 assistant 消息下方（正在流式则等 done 之后由 applyChunk 调用用户反馈），
  // 使用可复用的尾部容器：每条回答一个元信息条。
  const target = pendingMsg;
  if (!target) return;
  pendingMsg = null;
  // 若已挂过元信息条则不重复
  if (target.querySelector(".kbar")) return;

  const bar = document.createElement("div");
  bar.className = "kbar";
  bar.dataset.kid = String(knowledgeId);
  bar.dataset.code = code;
  // 2026-10-22（master 清单第 3 条）：删掉「✓ 已掌握 / ★ 星标」两个键。
  //
  // 为什么删得掉、且不留死代码：
  //   · 它们是「已掌握体系」在会话面板里的最后两个入口 —— 卡片页已于 2026-10-20
  //     下线该体系（见 CardList.ts:40、Learn.ts:24 的注释），图谱详情页的三态同时在
  //     本批一并删除（Graph.ts 的 MASTERY_DEFS）。三者都删掉之后，「已掌握」在界面上
  //     再无任何入口，也就不存在"一处能点、一处点不到"的分叉。
  //   · `knowledge_set_flags` 后端命令**保留不动**（数据库 `got`/`starred` 两列也保留）：
  //     删列要改库结构、有数据丢失风险，而且它现在只是"没人再写"，不影响任何读路径。
  //   · 原来的 `chip()` 闭包也在本批删除 —— 它唯一的作用就是给这两个键做「点一下翻转、
  //     兄弟键状态互推」的换算（`got`/`starred` 两个布尔要一起传给后端），没有第三个
  //     键在用它，留着就是一段永远不会被执行的代码。
  // 保留下来的只有「删除」这一个动作，两级确认逻辑原样不动。
  // 删除：T04 P0-3 —— 先询是否有下级，有则显式二选一（只删本级 / 连带全删），禁止擅自删
  const del = document.createElement("button");
  del.className = "kbtn del";
  del.textContent = t("panel.delete");
  del.addEventListener("click", async () => {
    const kid = Number(bar.dataset.kid);
    let hasKids = false;
    try {
      hasKids = await invoke<boolean>("knowledge_has_children", { id: kid });
    } catch {
      return; // 查询失败不动作
    }
    if (hasKids) {
      // T04 P0-3：两个选项必须显式呈现。window.confirm 只有两态，用两级确认达成三选：
      // ① 「只删本级？确定=是/取消=否」；② 若否再问「连带下级全删？确定=级联/取消=放弃」。
      const selfOnly = window.confirm(t("panel.confirmSelfOnly"));
      if (selfOnly) {
        void invoke("knowledge_delete", { id: kid, cascade: false }).then(
          () => { bar.style.display = "none"; },
          () => { /* 删除失败：保持显示，静默 */ }
        );
        return;
      }
      const cascadeOk = window.confirm(t("panel.confirmCascade"));
      if (!cascadeOk) return;
      void invoke("knowledge_delete", { id: kid, cascade: true }).then(
        () => { bar.style.display = "none"; },
        () => { /* 删除失败：保持显示，静默 */ }
      );
    } else {
      void invoke("knowledge_delete", { id: kid, cascade: true }).then(
        () => { bar.style.display = "none"; },
        () => { /* 静默 */ }
      );
    }
  });
  bar.appendChild(del);
  target.appendChild(bar);
}

interface Chunk {
  text: string;
  done: boolean;
  source?: string | null;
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
let streaming = false;
let acc = "";
let streamEl: HTMLDivElement | null = null;

function formatMsgTime(): string {
  // 与 demo 一致：会话内时间戳统一显示「刚刚」，保持视觉简洁。
  return t("panel.justNow");
}

function pushMsg(role: string, text: string): HTMLDivElement {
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
  time.textContent = formatMsgTime();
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
      note.classList.add("sel-empty");
      return;
    }
    renderShotInto(note, url);
  } catch {
    // 第 35 轮原意：取不到图就不显示这条（界面不再靠文字兜底，那文字不是用户圈的）。
    // ★ 2026-10-21：改为**收起**而非删除 —— 删掉会让随后到的图无处可落（位置错乱源头之二）。
    note.classList.add("sel-empty");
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
function pushSelectionNote(kid: number | null = null) {
  const d = document.createElement("div");
  d.className = "msg selection";
  // ★ 2026-10-21：建条**不再立刻取图**（那一刻拿不到本轮编号，旧实现就是因此读到了上一轮的）。
  //   实时路径：先占位，等 `t03-knowledge-saved` 带着本轮 kid 来填。
  //   回放路径：调用方已知 root kid，直接传入即可立刻贴图。
  msgs.appendChild(d);
  scrollSoon();
  pendingSelection = d;
  if (kid) void attachShot(d, kid);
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
}

// P0-2⑥：面板与球相连 —— Rust 端告知箭头方向（side=left|right）
void listen<{ side: string }>("t03-panel-side", (ev) => {
  // 侧栏形态固定贴右，`data-side` 已无视觉作用；保留写入以兼容既有 CSS/采集口径。
  cardEl.dataset.side = ev.payload?.side === "right" ? "right" : "left";
});

// P0-1③：判读降级/失败 → 面板显示可读原因（驱动展开后才能看到）
void listen<{ ok: boolean; reason?: string }>("t03-panel-verdict", (ev) => {
  if (!ev.payload || ev.payload.ok) return;
  pushNote("⚠ " + (ev.payload.reason ?? t("panel.verdictFailed")));
});

// P0-3/P0-4：联网检索标注（每次回答是否联网；仅开启后 Rust 才会 emit）
void listen<{ used: boolean; path?: string; detail?: string }>("t03-search-note", (ev) => {
  if (!ev.payload) return;
  const tag = ev.payload.used ? t("panel.onlineTag") : t("panel.offlineTag");
  pushNote(`[${tag}] ${ev.payload.detail ?? ""}`);
});

/** P1-5：输入侧预算降级提示（Rust 侧仅在实际降级时 emit，未降级零打扰）。 */
void listen<{ detail?: string }>("t03-prompt-note", (ev) => {
  if (!ev.payload?.detail) return;
  pushNote("⚠ " + ev.payload.detail);
});

// ── 语言学习模式徽章（2026-12-07）────────────────────────────────────
//
// 模式由**悬浮球右键菜单**切换，而那个菜单点完就关。用户回到面板时若没有任何
// 痕迹，圈一段英文却收到中文讲解时会完全找不到原因。所以头部状态行挂一个徽章。
//
// 两条更新路径，缺一不可：
//   ① `t03-capture-task` 事件 —— 用户在菜单里刚切换，面板可能正开着；
//   ② 启动时读一次 `capture_task` —— 面板重开/应用重启后事件早就发过了。
const taskBadge = document.getElementById("task-badge");

/** 今日复习入口（chips 栏）。只在语言学习模式下出现。 */
const reviewChip = document.getElementById("review-chip") as HTMLButtonElement | null;

function syncTaskBadge(task: string | undefined): void {
  const on = task === "lang";
  if (taskBadge) {
    taskBadge.classList.toggle("on", on);
    // 只改可见性、不改文案：文案由 `data-i18n="panel.taskLang"` 单源给出，
    // 切语言时 `applyStaticI18n` 会自动换字，这里再写一次反而会覆盖成旧语种。
  }
  // 复习入口跟着模式走，而不是跟着「有没有卡」走：
  // 判断有没有到期词要读磁盘，面板每敲一个字都去读一遍不划算；
  // 没到期时点开显示「今天没有要复习的词」，也是一个正确回答。
  if (reviewChip) {
    reviewChip.hidden = !on;
  }
}

void listen<{ task?: string }>("t03-capture-task", (ev) => {
  syncTaskBadge(ev.payload?.task);
});

void invoke<Record<string, unknown>>("get_settings")
  .then((s) => syncTaskBadge(s.capture_task as string | undefined))
  .catch(() => {
    // 读不到就保持隐藏（= 讲解模式）。这里**不**弹提示：面板启动时
    // 后端还没就绪是正常现象，为它加一条错误条只会制造噪音。
    // 真正要担心的是「显示成开、实际是关」，而那种情况不会发生在这里。
  });

// ── 语言学习模式（2026-12-07 · 阶段 2）────────────────────────────────
//
// 整条链路（事件、渲染器、动作条）都在 `src/app/lang/`，这里只做接线。
// 为什么不在这个文件里直接写：panel.ts 已 1477 行，语言模式是贴在会话面板上
// 的一层**独立链路**，混进来会让「哪段代码属于哪条链路」看不出。
// 这里传进去的三个函数都是本文件的内部实现（有意**不导出**：导出就等于
// 把它们变成跨模块契约，以后改内部就要顾别处）。
bindLangPanel({
  msgs,
  clearJudging,
  scrollSoon,
});

// 当前流式回答的渲染器（增量 markdown）。一轮结束即置空。
let streamRv: StreamRenderer | null = null;

function applyChunk(c: Chunk) {
  // 流式途中被「清空」⇒ 这一轮残余的 chunk 全部丢弃（`dropStream` 的说明见文件顶部）。
  if (dropStream) {
    if (c.done) dropStream = false; // 本轮结束，收摊：后面的 `panel-structured` 也不会再有气泡可挂
    return;
  }
  if (c.done) {
    // ⚠ 非流式回落的关键分支（2026-09-22 修）：它的 payload 是
    // `{ text: <完整正文>, done: true }` —— **正文与 done 同帧到达，没有中间 chunk**。
    // 原实现只做收尾、从不消费 `c.text`，于是 `acc` 恒为空 ⇒ 不建气泡也不渲染
    // ⇒ **判读明明成功，界面却一片空白**（master 报的"怎么还是没有回答"）。
    // 契约是两端的：改 Rust 侧 emit 时必须同时看前端的消费分支。
    //
    // ★ 2026-12-04：`clearJudging()` 提到最前 —— 它必须在 `anchorBeforeAnswer()` **之前**
    //   跑完。否则"回答之前那一个元素"会是即将被删掉的判读占位，锚点当场失效
    //   （`isConnected` 为假 ⇒ 退回贴底），这条回落路径的定位就与流式路径不一致了。
    clearJudging(); // 判读结束（成功或失败），撤掉「正在判读」占位
    if (c.text) {
      if (!streaming) {
        // ★ 2026-12-04：建气泡**之前**记锚点（见 anchorBeforeAnswer 的时机说明）
        anchorBeforeAnswer();
        streamEl = pushMsg("assistant", "");
        const body = streamEl ? mdBodyOf(streamEl) : null;
        streamRv = body ? new StreamRenderer(body) : null;
        streaming = true;
        acc = "";
      }
      acc += c.text;
      streamRv?.append(c.text);
    }
    streaming = false;
    // 增量渲染按 rAF 合帧 —— done 时必须 flush，否则最后不足一帧的尾巴可能不显示。
    streamRv?.flush();
    if (acc.trim().length > 0) {
      history.push({ role: "assistant", content: acc });
 // T04：流式结束时，把该回答设为 get/星标条的挂接目标
      if (streamEl) pendingMsg = streamEl;
    }
    acc = "";
    streamEl = null;
    streamRv = null;
    // ★ 2026-12-04：收尾摆位 —— 一轮**最后一次**（也是唯一一次同步的）布局读取。
    //   流式路径到这里时位置早已定好（anchor 模式在提示条贴顶的那一刻就转 off 了），
    //   这一次 `scrollNow()` 基本是空转；真正起作用的是**非流式回落**那条路
    //   （整段答案与 done 同帧到达，中间没有任何 chunk 可以摆位）。
    // ⚠ 非流式回落时 `gap` 已经是很负的值（内容一步长了整屏），按 anchor 的规则
    //   **不会**去对齐，于是视野停在「提问 + 提示条 + 答案开头」—— 这是刻意的：
    //   宁可让用户从答案开头读起，也不要为了把提示条顶上去而把开头几句切出屏幕。
    //   之后到达的 `panel-structured`（延伸建议）、`t03-knowledge-saved`（已存为知识卡标记）
    //   还会往气泡里加内容 —— 那些**一律不再动视野**，否则回答刚看完就被推下去一截。
    scrollNow();
    scrollMode = "off";
  } else {
    // ⚠ 这一句**必须**在 `anchorBeforeAnswer()` 之前：占位不先撤掉，
    //   锚点就会落在那个马上要被删掉的 div 上（随后 `isConnected` 为假 ⇒ 定位失效）。
    clearJudging(); // 已经有内容进来了，占位使命完成
    if (!streaming) {
      // ★ 2026-12-04：同上，锚点必须在气泡入 DOM 之前取
      anchorBeforeAnswer();
      streamEl = pushMsg("assistant", "");
      // 2026-09-22：改用 markdown 渲染（原 `streamEl.textContent = acc` 是纯文本，
      // 多段回答挤成一坨、列表与代码块都不成形 —— 与"正常 AI 对话"的观感差距就在这）。
      const body = streamEl ? mdBodyOf(streamEl) : null;
      streamRv = body ? new StreamRenderer(body) : null;
      streaming = true;
      acc = "";
    }
    acc += c.text;
    streamRv?.append(c.text);
    // ⚠ 这里**不再**每个 chunk 都滚：滚动由 anchor 模式一帧一次接管，
    //   贴顶后即为 off（用户往上读时一个字都不会被拽回去）。
    scrollSoon();
  }
}

// ── 「正在判读中」占位（2026-09-22 判读交互改版）──────────────────────
//
// 来由：master「我不想要这个判读的弹窗，毫无意义，**应该在 kmp 会话弹窗里提示正在判读中**」。
// 原先等待期只在那个独立判读窗里显示，侧栏一片空白；现在侧栏自己给反馈。
//
// 只在"当前没有正在流式的回答"时插入，避免与流式气泡打架。
let judgingEl: HTMLDivElement | null = null;

/// 取消当前判读（2026-09-22 批次3 补回的能力）。
///
/// 背景：`judge_abort` 命令与 Rust 侧「请求层可中断」机制（/八十七）一直完好，
/// 但唯一调用方是**已随判读弹窗一起删除的 popup.ts** ⇒ 浮窗化之后判读一旦发起就
/// 没法取消，只能干等它超时（最坏 45s：视觉首试 + 回落）。这是纯回归，不是新需求。
///
/// 取消后 UI 立刻给反馈（「正在取消…」+ 按钮置灰），真正的收尾由 Rust 完成
/// （流式 ≤200ms 断流；非流式在 attempt 之间跳过；残余 attempt 全部不再发起）。
function cancelJudge(): void {
  void invoke("judge_abort").catch(() => {
    // 取消失败不阻塞 UI：判读仍会在预算耗尽后自行收尾
  });
  if (!judgingEl) return;
  const label = judgingEl.querySelector("span");
  if (label) label.textContent = t("panel.cancelling");
  const b = judgingEl.querySelector("button");
  if (b) (b as HTMLButtonElement).disabled = true;
}

function showJudging() {
  if (judgingEl) return;
  judgingEl = document.createElement("div");
  judgingEl.className = "msg judging";
  const label = document.createElement("span");
  label.textContent = t("panel.judging");
  const dots = document.createElement("span");
  dots.className = "dots";
  // 取消入口：与「正在判读」同一行，靠右（CSS 用 margin-left:auto 推过去）
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "judging-cancel";
  cancel.textContent = t("panel.cancel");
  cancel.addEventListener("click", cancelJudge);
  judgingEl.appendChild(label);
  judgingEl.appendChild(dots);
  judgingEl.appendChild(cancel);
  msgs.appendChild(judgingEl);
  scrollSoon();
}

function clearJudging() {
  if (!judgingEl) return;
  judgingEl.remove();
  judgingEl = null;
}

// 第 29 轮 · ①：判读一开始就插**用户侧圈选条**（带截图）—— 「像用户发的图片，在回答之前」。
//
// 改动前这里只是 `() => showJudging()`：实时路径**从来不建圈选条**
// （`pushSelectionNote` 只服务回放路径），所以截图只能挂在回答气泡下 —— 位置是错的。
//
// ⚠ 位置必须在这里定：回答一旦开始流式，就再也插不到它前面了。
//   图本身由 `t03-knowledge-saved` 到达后补挂（kid 那时才有），
//   但**条的位置已经在回答之前** —— 图是填进那个位置，不是另开一个位置。
// payload 里的 `text` / `role` / `over_capacity` 字段**保留**（后端仍在算，供日志与将来用），
// 只是界面不再用它们渲染文字了。
void listen<{ text?: string; role?: string; over_capacity?: boolean; shot?: string | null }>(
  "t03-panel-judging",
  (ev) => {
    // 第 32 轮：`over_capacity` = 后端按「字数 vs 圈选面积」判出
    // 「这段远大于你所选」（UIA 把整个文本节点当选中文本返回）。
    // ⇒ 界面**如实说明**，不再写成「已圈选 · 143 字」那种读起来像「你选了 143 字」的话。
    // 第 35 轮：先清掉上一次失败留下的空条（它们没有图，留着只是噪音）。
    // ★ 2026-10-21：改为**收起**（`sel-empty`）而不是 `remove()`。
    //   删除会掐断「容器 ↔ 轮次」的对应关系：上一轮取图请求还在飞时把条删了，
    //   回来的图就贴进一个已经不在文档里的节点（看不见），或回落到别处（位置错乱）。
    Array.from(msgs.querySelectorAll<HTMLElement>(".msg.selection"))
      .filter((el) => !el.querySelector(".sel-shot"))
      .forEach((el) => el.classList.add("sel-empty"));
    // ★ 2026-12-04：圈选 → 判读也是一轮新回答的起点（这条路径不经过 ask()）。
    //   必须在这里重新武装锚点，否则上一轮用户手动滚动留下的 off 会一直生效，
    //   导致这一轮的回答直接出现在视野之外。
    beginRound();
    pushSelectionNote();
    // 语言学习链路不写知识库、拿不到 kid ⇒ 普通路径的 attachShot(kid) 不会发生。
    // 后端在判读开始事件里直接带了 shot，这里立刻贴上；没有就保持收起。
    const shot = ev.payload?.shot;
    const note = pendingSelection;
    if (shot && note) renderShotInto(note, shot);
    showJudging();
  },
);

// 结构化附件（要点索引 / 原文依据 / **追问 chips**）—— 2026-09-22 补接。
//
// **为什么此前从未显示**（完整根因，两处同时断）：
//   ① Rust 侧的事件名是 `popup-structured`，唯一监听者是随判读弹窗删除的 `popup.ts`
//      ⇒ 删完后没有任何前端在听；
//   ② 即便监听了也拿不到 chips —— 那边 payload 只发了 `{index, quote}`，**没发 followups**。
// 现两侧都已修（Rust 改发 `panel-structured` 且带上 followups）。
// 挂到最近一条回答气泡下（与澄清条同一套定位口径）。
void listen<{ index?: unknown; quote?: unknown; followups?: unknown }>("panel-structured", (ev) => {
  const bubbles = Array.from(msgs.querySelectorAll<HTMLElement>(".msg.assistant"));
  const target = bubbles.pop() ?? pendingMsg;
  if (!target) return;
  renderAttachments(target, JSON.stringify(ev.payload ?? {}));
});

// 触发一/二：长按快捷键搜索完成后自动流式显示（复用 run_popup_stream 广播的事件）
void listen<Chunk>("popup-chunk", (ev) => applyChunk(ev.payload));
// 面板自行追问的流式
void listen<Chunk>("panel-chunk", (ev) => applyChunk(ev.payload));

// P1-6：**裁剪单源** —— 前端不再自行裁剪。
//
// 改动前此处复刻了 Rust 的 trim_history（常量 8 / 6000 各写一份），且字符口径不同：
// 前端用 `content.length`（UTF-16 码元，emoji/生僻字计 2），Rust 用 `chars().count()`
// （Unicode 标量）—— 同一段历史两端算出不同长度，可能一边裁一边不裁。
// 现在发送全量历史，由 Rust 侧唯一实现裁剪（Rust 本就是兜底侧，也是落库/持久化的真相侧）。

/**
 * 批 C2：「结合背景」临时开关是否开启。
 *
 * 语义：**只作用于本次追问**（发出后不自动复位 —— 用户开着就一直是开着的，
 * 直到他自己关掉；"用一次就自动关"会让人以为开关坏了）。
 * 它只是把本次追问的关联强度置为 `strong`，不改任何持久设置。
 */
function bgLinkOn(): boolean {
  const el = document.getElementById("bg-link-toggle");
  return el?.getAttribute("aria-pressed") === "true";
}

function ask() {
  const q = input.value.trim();
  if (!q || streaming) return;
  // ★ 2026-12-04：新一轮开始 ⇒ 重新武装滚动锚点（详见滚动策略模块）。
  //   放在最前面：`pushMsg("user", q)` 一进来就会排一次滚动，若那时还是上一轮的 off，
  //   用户会觉得自己发的问题"没被带到底部"。
  beginRound();
  input.value = "";
  history.push({ role: "user", content: q });
  pushMsg("user", q);
 // P0-2：追问携带父知识 id（Rust 侧落库生成子编号；无父 → 顶层新建）
  // 批 C2：带上本次的「结合背景」意图
  void emit("t03-panel-ask", {
    question: q,
    history: history.slice(0, history.length - 1),
    parent_id: lastKnowledgeId,
    force_bg: bgLinkOn(),
  });
}

// 批 C2：「结合背景」开关的点击处理（切换 aria-pressed 并留日志便于归因）
{
  const tgl = document.getElementById("bg-link-toggle");
  tgl?.addEventListener("click", () => {
    const on = tgl.getAttribute("aria-pressed") !== "true";
    tgl.setAttribute("aria-pressed", on ? "true" : "false");
    log(`[panel] 结合背景=${on ? "开" : "关"}（只影响本次之后的追问）`);
  });
}

// ── 快捷 chip / 语音按钮（2026-11-24 · 独立复核 B-2：从 panel.html 内联脚本搬来）──
//
// 为什么必须搬：CSP 收紧为 `script-src 'self'` 后，浏览器直接拒掉不带 src/nonce 的
// 内联脚本（Tauri 2 只给 `script[src^='http']` 和自己注入的脚本补 nonce），
// 结果就是**芯片点了没反应，而且控制台之外没有任何提示**。
//
// ⚠ 搬运时修掉内联版的一个真 bug：内联版是 `#chips .chip` **全绑**，
//   于是「结合背景」这个纯开关也会被塞进输入框（它的 textContent 是"结合背景"）。
//   这里按 `data-text` 过滤 —— 只有带文本的 chip 才填词，开关归它自己的处理器。
{
  const q = document.getElementById("q") as HTMLInputElement | null;
  document.querySelectorAll<HTMLButtonElement>("#chips .chip").forEach((btn) => {
    const text = btn.dataset.text;
    if (!text) return; // 纯开关型 chip（如 #bg-link-toggle）不填词
    btn.addEventListener("click", () => {
      if (!q) return;
      q.value = text;
      q.focus();
    });
  });
  // 语音按钮占位（视觉对齐 demo，功能待接入）
  document.getElementById("mic-btn")?.addEventListener("click", () => q?.focus());
  // 今日复习（语言学习模式）：`syncTaskBadge()` 只在 lang 模式下让这个 chip 可见，
  // 所以这里不用再判模式 —— 不可见就点不到。
  reviewChip?.addEventListener("click", () => {
    void openReviewQueue();
  });
}

/** panel.ts 没有 app/log 模块的依赖，这里用 console 打点（与文件内其它告警一致）。 */
function log(msg: string) {
  // ⚠ 这里是**刻意的**例外，不是漏改：本窗口是独立弹窗入口，不引 `app/log`，
  // 引了会把整个应用的依赖链拖进来。等级用 info 是为了在 DevTools 里与
  // warn/error 分开看。行为与改动前**逐字节一致**（2026-09-29 补，此前
  // `npx eslint src` 在 HEAD 上就是红的 —— 门禁红着没人看，比不设门禁更坏）。
  // eslint-disable-next-line no-console -- 见上一段：独立入口，刻意不引 app/log
  console.info(msg);
}

document.getElementById("send")!.addEventListener("click", ask);
input.addEventListener("keydown", (e) => {
  if (e.key === "Enter") ask();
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
  // ★ 2026-12-04：面板重新出现属于「用户显式要看内容」⇒ 复位滚动状态并贴底。
  beginRound();
  scrollSoon();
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
    // 只要与任一显示器工作区**有交集**就算可见（不要求完全包含，允许贴边/部分出屏）
    return mons.some((m) => {
      const mx = m.position.x;
      const my = m.position.y;
      const mw = m.size.width;
      const mh = m.size.height;
      return x + w > mx && x < mx + mw && y + h > my && y < my + mh;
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
  if (pinItem) pinItem.style.display = "none";
});

// 新对话（＋）：清空当前会话。
//
// Q3=A 要求「关闭后**保留**会话，用户手动点新对话才清空」——
// 所以这个入口是 Q3=A 成立的前提，不是可选增强：没有它，用户会被困在旧会话里。
// 清空内容：DOM 消息、本地 history（追问上下文）、待挂接的知识 id 与流式状态。
//
// ⚠ 2026-09-22 修正：原实现把这个 handler **一模一样地注册了两遍**
//   （panel.html 的标题栏里也重复放了两个 ＋ 按钮），一次点击会跑两遍清空。
//   现在提成具名函数 —— 标题栏按钮与右键球菜单的「新对话」共用同一份实现，
//   避免第二个入口出现时再复制一遍（这次的重复就是这么来的）。
//
// ★ 2026-12-04（master）：标题栏的 ✕ 旁边新增「清空」按钮，复用**这一个**函数。
//   语义与「新对话」完全一致 —— 清的是**这个对话的界面与追问上下文**：
//     · 对话区 DOM、内存 history（喂 prompt 的投影）、待挂接的知识 id、流式状态；
//     · **知识卡与数据库里的 conversation_msg 一概不动** ⇒ 右键「取回上次会话」
//       仍能把整段找回来。正因为它不销毁任何东西，这个按钮**不带二次确认**
//       （确认框留给真正会丢数据的操作，随手一点的清屏不该拦人）。
function newChat(): void {
  // ★ 2026-12-04：清空是「用户显式要求看最新内容」⇒ 滚动状态同时归零（贴底）。
  //   放在最前面还有第二个作用：它会把 `dropStream` 复位 —— 所以下面置位时**必须在它之后**，
  //   顺序颠倒的话「流式中途清空」当场就失效了（复位会把刚设的丢弃标记擦掉）。
  beginRound();
  // ★ 回答还在流的时候清空 ⇒ 后续 chunk 会立刻把气泡重建出来，用户会觉得「清空没生效」。
  //   用丢弃开关把这一轮残余的 chunk 吃掉（复位点在下一轮 beginRound，见其注释）。
  if (streaming) dropStream = true;
  msgs.innerHTML = "";
  history.length = 0;
  lastKnowledgeId = null;
  pendingMsg = null;
  pendingSelection = null; // ★ 2026-10-21：清空后旧的圈选条已随之移除，归属令牌一并置空
  acc = "";
  streamEl = null;
  streamRv = null;
  streaming = false;
  judgingEl = null; // 占位随 innerHTML 一起清掉了，指针同步置空
  // 第 26 轮 · 批5：澄清条现在挂在 `#msgs` **之外**，清 msgs 清不掉它，必须显式收起来。
  // ★ 批 C3：`#clarify` 容器已删除，不再需要清理（留注释避免后来者以为漏了）
  input.value = "";
  input.focus();
}

document.getElementById("newchat")!.addEventListener("click", newChat);
// 右键悬浮球 → 会话菜单「新对话」→ Rust ball_menu_action("newchat") 发来同一件事
void listen("t03-panel-newchat", () => newChat());

// 清空（🗑，标题栏，紧邻 ✕）：与「新对话」同义，只清这个对话的界面与追问上下文。
// 为什么放在标题栏而不是右键菜单：master 的原话是「放在关闭旁边」——
// 清屏是高频动作，右键要先想到它存在，等于没有。
document.getElementById("clear")!.addEventListener("click", () => {
  newChat();
  log("[panel] 已清空当前对话（知识卡与数据库记录保留）");
});

// 置顶切换（📌）：按钮高亮反映当前状态
const pinBtn = document.getElementById("pin") as HTMLButtonElement;
const pinLabel = pinBtn?.querySelector("span");
async function syncPin(): Promise<void> {
  try {
    const on = await win.isAlwaysOnTop();
    pinBtn.classList.toggle("on", on);
    if (pinLabel) pinLabel.textContent = on ? t("panel.unpin") : t("panel.pin");
  } catch {
    // 读不到状态就不显示高亮（不猜）
  }
}
pinBtn.addEventListener("click", async () => {
  try {
    await win.setAlwaysOnTop(!(await win.isAlwaysOnTop()));
  } catch {
    // 切换失败保持原状
  }
  void syncPin();
  // 点完菜单项后收起上下文菜单
  closeHeadCtx();
});
void syncPin();

// 标题栏右键上下文菜单（视觉与 demo 对齐：头部只保留 clear/close）
const headCtx = document.getElementById("head-ctx");
const headEl = document.getElementById("head");
function closeHeadCtx() {
  headCtx?.classList.remove("open");
}
function openHeadCtx(x: number, y: number) {
  if (!headCtx) return;
  headCtx.style.left = `${x}px`;
  headCtx.style.top = `${y}px`;
  headCtx.classList.add("open");
}
headEl?.addEventListener("contextmenu", (e) => {
  // 只响应标题栏背景/拖拽区，不覆盖按钮（按钮自有功能）
  const target = e.target as HTMLElement;
  if (target.closest(".wbtn")) return;
  e.preventDefault();
  openHeadCtx(e.clientX, e.clientY);
});
// 点击面板其它区域收起菜单
window.addEventListener("click", closeHeadCtx);
// 菜单项点击后自动收起
function autoCloseHeadCtx() {
  pinBtn?.addEventListener("click", closeHeadCtx);
  document.getElementById("newchat")?.addEventListener("click", closeHeadCtx);
  document.getElementById("history")?.addEventListener("click", closeHeadCtx);
}
autoCloseHeadCtx();

// ── T38 · 面板的「✕ / ─ / Esc」三个入口：归口到 Rust 的 `panel_hide` ──────────
// 原来这三处走**前端窗口 API** `getCurrentWindow().hide()` —— 它命中 tao 的 Android
// Window（`set_visible` 空实现）⇒ **在平板上是 no-op**：三个按钮"点得响、关不了"
// （T34 实测登记）。Rust 侧 T30 已建好唯一出口 `win_set_visible`（Android 额外走 wry
// `set_webview_visible`），`panel_hide` 就是它的前端入口 —— 与 `ball_menu_close` 同一条纪律。
// ⚠ 桌面行为不变：`win_set_visible` 在 desktop 分支**逐字**还是 `w.hide()`。
// ⚠ 不能用 `t03_panel_toggle` 顶替：那是 toggle，状态不同步时会把面板**打开**。
// ⚠ 第二参数 `{}` **不是多余的**：`audit_invoke_keys.py` 的前端正则只认
//   「命令名 + 逗号 + 对象字面量」这一种形式 ⇒ **不带第二参数的调用会被整条漏掉**
//   （实测：省掉 `{}` 时这个调用点不出现在对账输出里，补上后计数 +1）。
//   带上 `{}` 才能让调用点**被对账看见**。别"顺手简化"掉。
// ⚠ 这段注释本身也**故意不写出那种字面形式** —— 那道门禁**不剥前端注释**，
//   写出来会被当成一个假调用点（实测会多报一条 `后端无此命令`）。

// 关闭（✕）：Q3=A —— 隐藏但**保留会话**，用户手动点「新对话」/「清空」才清空
//
// ★ 2026-12-04（master）：这里原本还有一颗「收起（─）」，handler 与下面**逐字相同**
//   （`saveGeo()` + `panel_hide`）⇒ 两个按钮做同一件事，删掉重复的那个，
//   位置让给「清空」（见 newChat 上方的 `#clear` 绑定）。
//   Q2=A 的结论没有变：**想收起浮窗，点 ✕ 或按 Esc 即可**，不存在第三种收起语义。
document.getElementById("close")!.addEventListener("click", () => {
  void saveGeo();
  void invoke("panel_hide", {});
});

// Esc = 收起浮窗，与 ✕ 同效（方案 §4.1；2026-09-22 master 拍板 Q4=B「纯关窗」）。
//
// ⚠ 这里**不再**承担「取消判读」。历史上 Esc 是取消判读（P0-2），
//   方案又要求 Esc 关窗 —— 一个键被两件事抢，用户按下去无法预期会发生哪个。
//   拆开后各自语义单一：Esc 只关窗，取消判读改由判读占位里的「取消」按钮显式触发。
window.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  // 输入法组字中：Esc 是「取消候选」，此时关窗会让用户丢掉正在打的字
  if (e.isComposing) return;
  void saveGeo();
  void invoke("panel_hide", {});
});

// 用户拖手柄缩放 / 移动窗口后，落一次几何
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