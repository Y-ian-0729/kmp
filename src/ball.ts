// KMP 悬浮球（T03 + 七十二 P0-2 + 七十四 P0-1/P1 + 七十五 + 2026-09-27 批 A1）
//
// 80px 正圆常驻、位置完全手动（拖动 + 持久化 + 重启恢复；无贴边吸附/半隐藏）。
// 交互状态（dragging）由 Rust 全局鼠标钩子判定并下发（P0-1）；
// 前端仅保留：① 发起系统拖拽（startDragging 必须由前端 API 调用）② 渲染 hover/拖动反馈 ③ DPI 取证。
//
// ── 2026-09-27 批 A1 改动 ─────────────────────────────────────────────
// ① 状态入口**收敛为一份**：`ball.html` 里的 `window.__kmpBallState` 是唯一实现，
//    本文件不再自己写一遍 `setBallState`（改动前两处各有一份，会漂移）。
// ② 新增 **thinking 看门狗**：收到 thinking 后 60s 内没等到收口事件就自行回落。
//    为什么需要：Rust 侧的收口点在"判读结束"，而判读可能因为**进程被杀 / 后端 panic /
//    事件丢失**而永远不结束 —— 那时球会**永久停在思考态**，用户完全无法理解。
//    看门狗把"最坏情况"从"永久卡住"降级为"最多转 60 秒"。
//    阈值取 60s：正常判读在 20s 内（judge_timeout_ms 默认远小于此），
//    60s 只会在真的出问题时触发，不会误伤慢网络。
import { getCurrentWindow } from "@tauri-apps/api/window";
import { emit, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
// 2026-12-07 · i18n P1：悬浮球本身没有文案（80px 正圆、无字）。
// 这里只为 `?labstate=1` 的开发预览条（空闲/就绪/思考中）装配字典，
// 生产环境不会显示任何文字 —— 但底部那三个按钮是同一份 HTML，照样得翻。
import { applyStaticI18n, loadLocale } from "./app/locale";

const ball = document.getElementById("ball")!;

/** 三态闭集（与 Rust `app_shell::BALL_STATES` 一一对应）。 */
type BallState = "idle" | "ready" | "thinking";

/** thinking 看门狗超时（ms）。见文件头 ② 的说明。 */
const THINKING_WATCHDOG_MS = 60_000;

/** 三态闭集（运行时判定用，与类型 `BallState` 同源，别各写一份）。 */
const BALL_STATES: readonly BallState[] = ["idle", "ready", "thinking"];

/**
 * 唯一状态入口：`data-state` 是唯一真源，CSS 全部由它派生。
 *
 * 2026-11-24 · 独立复核 B-2：这段原先写在 `ball.html` 的内联 `<script>` 里，
 * 实测 `setBallState` 与 `applyBallState` **各有一份**（两份会漂移），
 * 所以当时收敛到 html 那份。CSP 收紧成 `script-src 'self'` 后内联脚本被浏览器
 * 直接拦掉（Tauri 只给带 `src` 的脚补 nonce）⇒ `?state=` / lab 驱动口整条失效，
 * 而且**静默**（切换按钮点了不动、没有报错）。搬回模块即可：模块脚本天然过 CSP。
 * `window.__kmpBallState` 仍挂出去，供 lab / 自检脚本复用同一份实现。
 */
function applyBallState(state: string): boolean {
  if (!ball || !BALL_STATES.includes(state as BallState)) return false;
  ball.dataset.state = state;
  document.querySelectorAll<HTMLButtonElement>(".state-toggle button").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.state === state);
  });
  return true;
}

// lab / 自检 / 真机调试的驱动口（**唯一**，别再挂第二个）
(window as unknown as { __kmpBallState: typeof applyBallState }).__kmpBallState = applyBallState;
(window as unknown as { __kmpBallStates: readonly BallState[] }).__kmpBallStates = BALL_STATES;

let watchdog: number | null = null;

/** 切换球态；进入 thinking 时启动看门狗，离开时清除。 */
function setBallState(state: BallState) {
  applyBallState(state);
  if (watchdog !== null) {
    window.clearTimeout(watchdog);
    watchdog = null;
  }
  if (state === "thinking") {
    watchdog = window.setTimeout(() => {
      // 走到这里 = 判读链路没有正常收口（后端挂了 / 事件丢了）。
      // 回落 idle 并**留下日志**，让"卡住"这件事在日志里可见，而不是靠用户描述。
      console.warn(`[ball] thinking 看门狗超时 ${THINKING_WATCHDOG_MS}ms，强制回落 idle`);
      applyBallState("idle");
      watchdog = null;
    }, THINKING_WATCHDOG_MS);
  }
}

(window as unknown as { setBallState: typeof setBallState }).setBallState = setBallState;

void listen<{ state: BallState }>("t03-ball-state", (ev) => {
  const s = ev.payload?.state;
  if (s === "idle" || s === "ready" || s === "thinking") {
    setBallState(s);
  }
});

// P0-1：.dragging class 由 Rust 钩子事件下发（错误场景：系统拖拽期间前端不派发 pointerup）
void listen<{ dragging: boolean }>("t03-ball-drag", (ev) => {
  ball.classList.toggle("dragging", !!ev.payload?.dragging);
});

// P1：DPI 取证 —— 上报视口尺寸 × DPR（Rust 侧写入 ball-dock 诊断日志）
window.setTimeout(() => {
  void emit("t03-ball-dims", {
    innerWidth: window.innerWidth,
    innerHeight: window.innerHeight,
    dpr: window.devicePixelRatio,
  });
}, 800);

// T31：上报球的矩形 —— Android 端把它作为球窗 view 的尺寸/位置（其余区域触摸穿透到主窗）。
// 平板上球不会移动（拖动走系统拖拽 API、平板不可用）⇒ 一次性上报即可；桌面忽略此事件。
window.setTimeout(() => {
  const r = ball.getBoundingClientRect();
  void emit("t03-ball-rect", {
    x: Math.round(r.left),
    y: Math.round(r.top),
    w: Math.round(r.width),
    h: Math.round(r.height),
    dpr: window.devicePixelRatio,
  });
}, 900);

// ⚠ 2026-10-17（P4-A）：这里**曾经**加过「长按这个球 ⇒ 进圈选」，
//   现在**已整段移除**，原因写在 `src-tauri/src/lib.rs` 同一处注释里：
//   平板上 Tauri 的四个窗口共用一个 Activity，切到别的 App 球就被压住、摸不到
//   ⇒ 这个球当不了"在别的 App 里圈选"的入口。平板上的圈选入口改成了
//   **系统悬浮球**（`src-tauri/android-app/ScreenCircleBall.kt`），
//   它不依赖本文件、也不依赖这几个 Tauri 窗口。
//   （留着这段只会让桌面端多一个"按了没反应"的手势，所以删掉而不是留坏。）

// P0-1：发起系统拖拽（钩子在 Rust 侧判定 dragging 并按全局 LBUTTONUP 收口）。
// 位置完全手动 —— 松手落在哪就是哪，无任何吸附/回弹修正。
ball.addEventListener("pointerdown", (e) => {
  if (e.button === 0) {
    void getCurrentWindow().startDragging();
  }
});

// 批次3（2026-09-22）：右键球 → 弹出会话菜单（自绘 HTML 菜单窗口，方案 Q1=B）。
//
// 为什么用前端 contextmenu 而不复用 capture.rs 的全局鼠标钩子：
//   钩子那边已经在做「左键 + 位移≤6px = BallTap」的判定，再塞一个右键分支会把
//   "点击 vs 拖动"的判定摊到两处；而球窗口本来就收得到鼠标事件（左键拖动已证明），
//   右键交回前端是最近的一条路。
//
// preventDefault 必须加：否则 WebView2 会先弹出它自己的系统右键菜单，两个菜单打架。
// 左键点击 → 开合会话浮窗（2026-09-22，与钩子 BallTap 构成双路径）。
//
// 为什么要有这条：钩子那条路径依赖 capture.rs 里的 `BALL_RECT` **缓存**，
// 一旦缓存过期（球被拖过而 Moved 事件没接住），点击会**完全静默** ——
// 实测表现就是 master 报的「关闭对话弹窗后点击悬浮球没有反应」。
// 本路径走 WebView 自己的 click 事件，不依赖任何缓存。
//
// 去重在 Rust 的 panel_toggle 里统一做（300ms 窗口），所以两条路都触发时
// 只会有一次效果 —— 它们是互为备份，不是互相打架。
// 拖动结束时浏览器不会派发 click，所以「拖动球」不会误触发开合。
ball.addEventListener("click", (e) => {
  if (e.button !== 0) return;
  void invoke("t03_panel_toggle").catch(() => {
    // 打不开不阻塞球本身（拖动/右键菜单照常）
  });
});

ball.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  void invoke("ball_menu_open").catch(() => {
    // 菜单打不开不阻塞球本身（左键拖动 / 左键点开合照常）
  });
});


// ── 启动期参数（2026-11-24 · 复核 B-2：原在 ball.html 内联脚本里）──────────────
// 顺序有意如此：先按 `?labstate` 决定要不要留开发预览件，再绑按钮，最后按
// `?state=` 定初始态（与内联版逐条对应；模块脚本在 DOM 解析后执行，`#ball` 已就绪）。
const bootQs = new URLSearchParams(location.search);

// 开发预览件默认移除：`?labstate=1` 才保留（见 ball.html 里 CSS 的说明）。
if (bootQs.get("labstate") !== "1") {
  document.querySelector(".state-toggle")?.remove();
}

document.querySelectorAll<HTMLButtonElement>(".state-toggle button").forEach((btn) => {
  btn.addEventListener("click", () => applyBallState(btn.dataset.state ?? ""));
});

// 供 lab 直接指定初始态：`ball.html?state=thinking`
// 为什么需要：三态各自的截图是"这一态到底画成什么样"的唯一证据；
// 靠点按钮在无头环境里时序不稳，显式参数才是确定性的。
const forcedState = bootQs.get("state");
if (forcedState) applyBallState(forcedState);

// lab 专用：冻结动画（`?labanim=freeze`）—— 见 ball.html CSS 的说明：
// 本页故意有动画 ⇒ 双拍校验必报"截图不确定"，冻结后几何仍完整可见。
if (bootQs.get("labanim") === "freeze") {
  document.documentElement.classList.add("lab-freeze");
}

// 语言：只影响 lab 预览条的三个按钮文案，晚到不影响球的任何交互。
void loadLocale().then(() => applyStaticI18n());
