/**
 * 首帧定色 —— 必须在任何样式表到达之前跑完。
 *
 * ── 为什么需要它 ──────────────────────────────────────────────────────
 * `true 值`（用户选的主题）存在 settings.json 里，要等 IPC 回来才知道，
 * 那已经是几百毫秒之后了。没有这一步，选了深色的用户每次启动都会先看到
 * 一屏白，然后"啪"地变黑。
 *
 * ── 怎么工作 ─────────────────────────────────────────────────────────
 * `src/app/appearance.ts` 每次把主题落到 DOM 时，顺手在 localStorage 里存
 * 一份**影子副本**（键名见 `src/app/theme-hint.ts`）—— 它只是「上一轮实际
 * 生效过的值」，不是配置源。这里读它，读不到就按系统主题兜底。之后外壳
 * 初始化时仍会按 settings.json 的真值重写一遍。
 *
 * ── 为什么是独立文件而不是内联 <script> ────────────────────────────────
 * CSP 是 `script-src 'self'`，内联脚本会被直接拦掉。放在 `public/` 下由
 * index.html 用普通 <script> 同步引入：经典脚本会阻塞渲染，正好满足
 * "样式表到之前就定下来"的要求，且不需要任何构建产物依赖。
 */
(function () {
  var DARK_BG = "#101617";
  var LIGHT_BG = "#f3f7f7";
  try {
    var hint = null;
    try {
      hint = window.localStorage.getItem("kmp.appearance.hint");
    } catch (e) {
      /* 隐私模式 / 配额满：读不到就当没有记录，按系统主题走 */
    }
    var prefersDark =
      window.matchMedia &&
      window.matchMedia("(prefers-color-scheme: dark)").matches;
    var dark = hint === "dark" || (hint !== "light" && prefersDark);
    var root = document.documentElement;
    if (dark) root.setAttribute("data-theme", "dark");
    // 样式表还没到，先把底色刷上，避免默认白。
    root.style.background = dark ? DARK_BG : LIGHT_BG;
  } catch (e) {
    /* 任何意外都不该让应用起不来：什么都不做，退回默认浅色 */
  }
})();
