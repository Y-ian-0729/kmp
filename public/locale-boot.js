/**
 * 首帧定语言 —— 必须在任何模块脚本跑起来之前把 `<html lang>` 定下来。
 *
 * ── 为什么需要它 ──────────────────────────────────────────────────────
 * 真值（用户选的档，`'system'` / `'zh-CN'` / …）存在 `settings.json` 里，
 * 要等 IPC 回来才知道，那已经是几百毫秒之后。没有这一步：
 *   · 切过语言的用户每次启动都会先按**浏览器默认语言**排一次版，
 *     再"啪"地跳回来（字体回退、泰文断行规则、字距全变一遍）；
 *   · 更糟的是 `ball.html` / `panel.html` 这类小窗口，重排一次肉眼很显眼。
 *
 * ── 怎么工作 ─────────────────────────────────────────────────────────
 * `src/app/locale.ts` 每次把语言落到 DOM 时，顺手在 localStorage 写一份
 * **影子副本**（键名见 `src/app/i18n/hint.ts`）—— 它只是「上一轮实际生效过
 * 的值」（一个具体语种，不是 `'system'`），不是配置源。这里读它；
 * 读不到才按 `navigator.languages` 推测。之后 `loadLocale()` 仍会按
 * settings.json 的真值重写一遍。
 *
 * ⚠ **存量用户**：影子副本这一层是空的（他们从没切过语言），所以会走到
 * `navigator` 分支。若不处理，`navigator.language = de-DE` 的老用户第一次
 * 启动新版会**瞬间变德文**再被 settings 纠正回中文 —— 闪一下。所以
 * `locale.ts` 在**首次**运行（`settings.json` 里还没有 `study_locale`）时
 * 会把影子副本写成 `zh-CN`（Rust 的 V22 迁移同样写 `zh-CN`），
 * 两次落点一致，不会闪。这里不需要知道"是不是老用户"。
 *
 * ── 为什么是独立文件而不是内联 <script> ────────────────────────────────
 * CSP 是 `script-src 'self'`，内联脚本会被直接拦掉。放在 `public/` 下由
 * 每个 HTML 入口用普通 `<script>` 同步引入：经典脚本阻塞渲染，正好满足
 * "样式表到之前就定下来"的要求，且不需要任何构建产物依赖。
 *
 * ⚠ **四个入口都要引**（`index.html` / `panel.html` / `ball.html` /
 *   `ballmenu.html`）。历史上只有 `index.html` 引了 `theme-boot.js`，
 *   于是面板与球窗的深色首帧一直是闪的 —— 别把这个坑再踩一次。
 */
(function () {
  var KEY = "kmp.locale.hint";
  var SUPPORTED = ["zh-CN", "en", "ja", "ko", "th", "de", "es", "fr"];
  try {
    var hint = null;
    try {
      hint = window.localStorage.getItem(KEY);
    } catch (e) {
      /* 隐私模式 / 配额满：读不到就当没有记录，按 navigator 走 */
    }
    var loc = hint && SUPPORTED.indexOf(hint) >= 0 ? hint : "";
    if (!loc) {
      var nav = "";
      try {
        var langs = window.navigator && window.navigator.languages;
        nav = (langs && langs.length ? langs[0] : window.navigator.language) || "";
      } catch (e) {
        /* 极老的 webview 没有 navigator.languages，甚至取 .language 会抛 */
      }
      nav = String(nav).toLowerCase();
      // 繁体也先落简体：繁体方案尚未提供，回落到中文比回落到英文好读得多。
      if (nav.indexOf("zh") === 0) {
        loc = "zh-CN";
      } else {
        var two = nav.slice(0, 2);
        // 这里不能用 Array.prototype.find（经典脚本，老 webview 未必有）。
        for (var i = 0; i < SUPPORTED.length; i++) {
          if (SUPPORTED[i] === two) {
            loc = two;
            break;
          }
        }
        if (!loc) loc = "en"; // 认不出 → 国际化默认值
      }
    }
    var root = document.documentElement;
    // `lang` 决定断行与字体回退（泰文尤其：lang="th" 的字典式断行与
    // lang="en" 完全不同），`data-locale` 是给样式表用的钩子。
    root.setAttribute("lang", loc);
    root.setAttribute("data-locale", loc);
  } catch (e) {
    /* 任何意外都不该让应用起不来：什么都不做，退回各 HTML 里写死的 zh-CN */
  }
})();
