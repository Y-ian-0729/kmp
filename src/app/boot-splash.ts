// KMP 启动画面（Splash）—— 2026-11-24 · splash-screen 技能生成
//
// ── 为什么做成「主窗内的覆盖层」，而不是独立的启动窗口 ─────────────────────
// 主窗 `#app-root` 在 `initAppShell()` 之前一直是 `hidden` 的（见 index.html），
// 启动页只要覆盖在它上面，就天然满足"先于业务界面出现"；
// 而独立 splash 窗口要新增一个 Tauri 窗口 + Rust 侧 show/close 时序，
// 收益不抵复杂度（主窗本身已 visible 且居中）。
//
// ── 为什么偏好记忆走 localStorage，而不是 settings.json ─────────────────────
// 与侧栏折叠（`Sidebar.ts::SIDEBAR_COLLAPSED_KEY`）同一口径：这是**本机界面偏好**，
// 且必须在**首帧同步**决定要不要显示 —— settings.json 是异步 IPC，
// 等它读回来之前画面已经闪了一下，"关掉启动页"就名不副实。
//
// ── 配色 / 风格 ─────────────────────────────────────────────────────────
// 用户选定「温暖 / 亲和」：柔和青绿渐变 + 琥珀暖点 + 缓慢呼吸，色值全部取自
// tokens.css（不硬编码）。NewtouchCode 图标为**必选元素**，与项目图标一同展示。
//
// ── 时序 ───────────────────────────────────────────────────────────────
// 在 main.ts 模块求值阶段就挂载（早于 DOMContentLoaded 里的外壳初始化），
// 因此它一出现就盖在空白的 app-root 之上；外壳在它下面照常并行初始化，
// 3 秒到点（或点「跳过」/按 Esc）后淡出，不阻塞任何主流程。
import { APPEARANCE_HINT_KEY } from "./theme-hint";
import ntcLogoUrl from "../assets/imgs/newtouchcode-logo.png";
import kmpIconUrl from "../../src-tauri/icons/icon.svg?url";
import "./boot-splash.css";

/** 偏好键：与设置页「启动画面」开关共用同一份（`off` = 不再显示）。 */
export const BOOT_SPLASH_KEY = "kmp.boot.splash";
/** 自动进入时长（常量，方便调整）。 */
const DURATION_MS = 3000;
/** 倒计时刷新步长。 */
const STEP_MS = 100;
/** 淡出时长，与 boot-splash.css 的 opacity 过渡保持一致。 */
const FADE_MS = 500;

let installed = false;

function storage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

/** 是否开启启动画面（默认开启；只有明确存了 `off` 才关）。 */
export function isBootSplashEnabled(): boolean {
  const s = storage();
  if (!s) return true;
  try {
    return s.getItem(BOOT_SPLASH_KEY) !== "off";
  } catch {
    return true;
  }
}

/** 写偏好：开启时清掉键（回到默认），关闭时存 `off`。 */
export function setBootSplashEnabled(on: boolean): void {
  const s = storage();
  if (!s) return;
  try {
    if (on) s.removeItem(BOOT_SPLASH_KEY);
    else s.setItem(BOOT_SPLASH_KEY, "off");
  } catch {
    // 存储不可用（隐私模式 / 配额）：本次选择不落地，下次按默认（开启）走。
    // 启动早期没有可更新的界面，静默是正确行为（catch-no-ui: 无 UI 可更新）。
  }
}

/**
 * 在挂载启动页之前先给根节点定色。
 *
 * 两级来源，先准后糙：
 *   ① `APPEARANCE_HINT_KEY` —— 上一轮**实际生效过**的主题（影子副本）。
 *      这是唯一能同步拿到「用户显式选过浅/深」的途径：真值在 settings.json，
 *      而它是异步 IPC，等它回来画面已经闪过了。
 *   ② 影子副本没有（首装 / 清过存储）⇒ 退回系统 `prefers-color-scheme`。
 *      深色系统用户至少不会先看一屏亮色。
 * 之后 `loadAppearance()` 会以存储值为准重写，这里只是「别闪」。
 */
function applyThemeEarly(): void {
  const root = document.documentElement;
  if (root.hasAttribute("data-theme")) return; // 已有别的入口定过色，让位

  let hint = "";
  try {
    hint = window.localStorage.getItem(APPEARANCE_HINT_KEY) ?? "";
  } catch {
    hint = ""; // 存储不可用：当作没有影子副本
  }
  if (hint === "dark") {
    root.setAttribute("data-theme", "dark");
    return;
  }
  if (hint === "light") return; // 浅色 = 摘掉属性，`:root` 默认即浅色

  try {
    if (window.matchMedia?.("(prefers-color-scheme: dark)")?.matches) {
      root.setAttribute("data-theme", "dark");
    }
  } catch {
    return; // 读不到系统主题：保持默认浅色即可。
  }
}

/** 挂载启动画面。幂等；用户关掉偏好时不挂载。 */
export function installBootSplash(): void {
  if (installed) return;
  installed = true;
  if (typeof document === "undefined" || !document.body) return;

  // 定色与「要不要显示启动页」无关：关掉启动页的人同样不该先看到一屏白。
  // 所以两件事分开判，定色放在显示判断**之前**。
  applyThemeEarly();
  if (!isBootSplashEnabled()) return;

  const root = document.createElement("div");
  root.className = "kmp-splash";
  root.setAttribute("role", "dialog");
  root.setAttribute("aria-modal", "true");
  root.setAttribute("aria-label", "KMP 启动画面");
  root.innerHTML = `
    <div class="kmp-splash__bg" aria-hidden="true">
      <span class="kmp-splash__blob kmp-splash__blob--teal"></span>
      <span class="kmp-splash__blob kmp-splash__blob--warm"></span>
    </div>
    <main class="kmp-splash__stage">
      <div class="kmp-splash__hero">
        <span class="kmp-splash__halo" aria-hidden="true"></span>
        <img class="kmp-splash__logo" src="${kmpIconUrl}" alt="KMP 应用图标" draggable="false" />
      </div>
      <h1 class="kmp-splash__title">KMP</h1>
      <p class="kmp-splash__subtitle">知识记忆伙伴</p>
      <p class="kmp-splash__slogan">哪里不会点哪里 · 个人学习助手</p>
      <div class="kmp-splash__progress" role="progressbar" aria-label="正在加载" aria-valuemin="0" aria-valuemax="100" aria-valuenow="0">
        <span class="kmp-splash__progress-fill"></span>
      </div>
      <p class="kmp-splash__status" aria-live="polite">正在准备你的学习空间</p>
    </main>
    <footer class="kmp-splash__bar">
      <div class="kmp-splash__brand" aria-label="技术支持 NewtouchCode">
        <img class="kmp-splash__brand-logo" src="${ntcLogoUrl}" alt="NewtouchCode" draggable="false" />
        <span class="kmp-splash__brand-text">技术支持 <strong>NewtouchCode</strong></span>
      </div>
      <div class="kmp-splash__controls">
        <label class="kmp-splash__remember">
          <input type="checkbox" class="kmp-splash__check" />
          <span>下次不再显示</span>
        </label>
        <button type="button" class="kmp-splash__skip">跳过 3s</button>
      </div>
    </footer>
  `;
  document.body.appendChild(root);

  const fill = root.querySelector<HTMLElement>(".kmp-splash__progress-fill");
  const progress = root.querySelector<HTMLElement>(".kmp-splash__progress");
  const skip = root.querySelector<HTMLButtonElement>(".kmp-splash__skip");
  const remember = root.querySelector<HTMLInputElement>(".kmp-splash__check");
  const status = root.querySelector<HTMLElement>(".kmp-splash__status");
  if (!fill || !progress || !skip || !remember || !status) {
    root.remove();
    return;
  }

  // 入场：下一帧加 is-ready，交给 CSS 的 opacity 过渡淡入
  //（不用 animation-fill 收尾，否则关闭时同一个 opacity 过渡无法原路淡出）。
  requestAnimationFrame(() => root.classList.add("is-ready"));

  let finished = false;
  const close = (): void => {
    if (finished) return;
    finished = true;
    window.clearInterval(timer);
    root.removeEventListener("keydown", onKey);
    root.classList.remove("is-ready");
    root.classList.add("is-leaving");
    window.setTimeout(() => root.remove(), FADE_MS + 60);
  };

  // ★ Esc 只听**启动页自己**的键盘事件（不挂 window 捕获阶段）：
  //   挂 window capture 会连别处元素派发的合成事件一起吃掉（自检/端到端会按 Esc），
  //   而这层是全屏模态，焦点本来就在它内部（下面 `skip.focus()`），足够收键。
  const onKey = (e: KeyboardEvent): void => {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
  };

  const started = performance.now();
  const timer = window.setInterval(() => {
    const left = Math.max(0, DURATION_MS - (performance.now() - started));
    const ratio = 1 - left / DURATION_MS;
    fill.style.transform = `scaleX(${ratio.toFixed(4)})`;
    progress.setAttribute("aria-valuenow", String(Math.round(ratio * 100)));
    skip.textContent = left > 0 ? `跳过 ${Math.ceil(left / 1000)}s` : "进入";
    if (left <= 0) {
      status.textContent = "即将进入";
      close();
    }
  }, STEP_MS);

  remember.addEventListener("change", () => setBootSplashEnabled(!remember.checked));
  skip.addEventListener("click", close);
  root.addEventListener("keydown", onKey);
  skip.focus({ preventScroll: true });
}
