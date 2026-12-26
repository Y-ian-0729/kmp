import { invoke } from "@tauri-apps/api/core";
import { listen, emit } from "@tauri-apps/api/event";
import { renderSidebar } from "./app/components/Sidebar";
import { renderTopBar } from "./app/components/TopBar";
import { Router } from "./app/components/Router";
import { SearchBar } from "./app/components/SearchBar";
import "./styles.css";
import "./redesign.css";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { initTextSize } from "./app/text-size";
import { phase0Log } from "./selftest/util";
// ★ B2（2026-10-11）：`./selftest` 不再静态引入 —— 见 initAppShell 里
//   `__KMP_SELFTEST__` 那句按需 `await import("./selftest")`。
//   静态 import 会让整个自检前端面（10 处 listen 注册 + 7 个 *_selftest_active
//   轮询命令 + 各阶段 ui-selftest 事件名）**无条件进产物**。
//   ⚠ `./selftest/util` 的 `phase0Log` **仍是静态引入**：它落在 Rust 侧的
//     `phase0_log` 是**生产命令**（lib.rs 里无条件注册），不属于门禁对象。
import { log as log } from "./app/log";
// 平台判定（**唯一实现**）：桌面 / 安卓分流用。
import { getPlatform } from "./app/platform";
// 2026-11-13（学习区 1-B 位置记忆 L2）：阅读页"最后一刻存位置"的接单口。
// 依赖方向同样是单向：main.ts → pos-flush.ts（阅读页自己往这里登记回调），
// 反过来 import 会成环，且 main.ts 不该知道"阅读页"这个路由页的存在。
import { flushReadPosNow } from "./app/study/pos-flush";
// ★ 2026-11-18 · B 步：全局圈选 → 书页痕迹。这里只**转发事件**，
//   "要不要落痕迹"的判断全在 trace-link.ts + 阅读页（唯一执行点）。
import { onTraceCaptured, onTraceCard, onTraceFailed } from "./app/study/trace-link";
// ★ 2026-11-14 批 5-A：外观（深色 / 浅色 / 跟随系统）。
//   静态引入：它只有几百行、不带任何三方库，且**必须先于首屏**跑完
//   （动态 import 会让深色用户先看到一屏浅色）。
import { loadAppearance } from "./app/appearance";
// 2026-12-07 · i18n P1：语言要和外观一样**先于外壳**落地。
// `locale-boot.js` 已经把 `<html lang>` 抢先刷对了（避免首帧闪烁），
// 但字典是动态 import 的、`<html lang>` 也要按 settings 里的**用户选择**再确认一次
// （boot 脚本只能看到影子副本和 navigator），所以这里必须 await 一次。
import { loadLocale, t } from "./app/locale";
// ★ 2026-11-14 批 7：工具栏改成纯图标后，每个按钮靠悬停提示解释「这是什么」。
//   装一次就够（内部有幂等保护），放在外壳启动处，全应用通用。
import { installTooltip } from "./app/tooltip";
/**
 * 全 App 通用提示条（2026-10-17）。
 *
 * ── 为什么需要它 ──────────────────────────────────────────────────────────
 * 「按了笔侧键但当前没有可圈选的目标」必须给一句人话 —— 本项目最忌的就是
 * **静默 no-op**（按了没反应）。而此前的提示出口（`Reader.tip` / `Settings.showError`）
 * 都**绑在各自页面上**：笔侧键是全局的，按下时可能根本不在阅读页。
 *
 * ── 为什么是"挂到 app-root、3 秒自散"而不是新窗口/toast 库 ─────────────────
 * 单页应用里最省的诚实做法：一个 `role="status"` 的条，`aria-live` 让读屏也播报。
 * 不引入任何依赖、不留常驻控件（本项目纪律：界面上不留自检/调试入口）。
 */
let noticeTimer: number | null = null;
function showAppNotice(text: string): void {
    const host = document.getElementById('app-root');
    if (!host) return;
    let bar = document.getElementById('app-notice');
    if (!bar) {
        bar = document.createElement('div');
        bar.id = 'app-notice';
        bar.className = 'app-notice';
        // 读屏可播报（不是装饰性文案）。
        bar.setAttribute('role', 'status');
        bar.setAttribute('aria-live', 'polite');
        host.appendChild(bar);
    }
    bar.textContent = text;
    bar.hidden = false;
    if (noticeTimer !== null) window.clearTimeout(noticeTimer);
    noticeTimer = window.setTimeout(() => {
        noticeTimer = null;
        bar!.hidden = true;
    }, 3000);
}


/**
 * 供安卓侧调用：请主窗打开会话面板（2026-10-17 · P4-A · master 拍板「丁」）
 *
 * ── 为什么需要这个口 ──────────────────────────────────────────────────────
 * 我们自己那个悬浮球（`ScreenCircleBall.kt`）点一下时，要做的事是
 * 「把 KMP 拉到前台 + 拉出会话面板」。但会话面板是**另一个 Tauri 窗口**，
 * 安卓那边没有"打开面板"这个能力，只能请主窗里的前端去开 ——
 * 也就是安卓用 `WebBridge.eval` 执行 `window.__kmpOpenPanel()`（安卓侧那个文件头有说明）。
 *
 * ⚠ 2026-10-23（第 3 批 3.2）：这里原来是 `t03_panel_toggle`（开/合一下），
 *   master 明确要求改成**单向打开**：「长按出现悬浮会话弹窗（单向，不要关闭，
 *   只要打开，关闭是用户自己点悬浮会话弹窗上的关闭按钮就行）」。
 *   toggle 的后果是第二次长按会把面板收起来，看起来像"长按时灵时不灵"。
 *   ⇒ 改调 `panel_open`（幂等只开；桌面端行为不变）。
 *
 * ⚠ 返回值给安卓看：安卓拿到 "ok" 才算成功，拿不到会如实打日志说面板没开。
 *   不能静默失败 —— master 明确要求"做不到的事不许装作做到了"。
 */
(window as unknown as { __kmpOpenPanel?: () => string }).__kmpOpenPanel = (): string => {
    void invoke('panel_open').catch((e) => {
        console.warn('[main] 打开会话面板失败：', e);
    });
    return 'ok';
};

window.addEventListener('DOMContentLoaded', async () => {
    // 外观、语言共用一次设置读取。等字典和主题都就绪再显示主窗。
    await Promise.all([phase0Log('boot'), loadAppearance(), loadLocale()]);
    await initAppShell();
});

// ─────────────────────────────────────────────────────────────
// Phase 1：app 主窗外壳（侧边栏 + 顶栏 + 路由 + 占位内容）
// ─────────────────────────────────────────────────────────────
async function initAppShell() {
    log('[UI] app 主窗外壳初始化');
    await phase0Log('shell:start');
    // ★ 2026-11-14 批 7：悬停提示的全局委托。要早于外壳建 DOM —— 里面只挂监听、不碰节点，
    //   早装晚装都一样，但装在"外壳初始化"这一句的头上，读代码时一眼能看到它已就绪。
    installTooltip();
    const appRoot = document.getElementById('app-root');
    if (!appRoot) {
        console.error('[UI] #app-root 缺失，无法挂载外壳');
        await phase0Log('shell:no-app-root');
        return;
    }
    appRoot.hidden = false;

    const shell = document.createElement('div');
    shell.className = 'app-shell';

    const sidebar = renderSidebar();

    const right = document.createElement('div');
    right.className = 'app-main';
    const topBar = renderTopBar();
    const content = document.createElement('main');
    content.className = 'app-content';
    content.id = 'app-content';
    right.appendChild(topBar);
    // ★ 常驻搜索栏（2026-09-24 结构改造）：顶栏之下、内容之上。
    //   仪表盘与记忆库各 Tab 都可见；设置页隐藏。
    const searchBar = new SearchBar();
    searchBar.mount(right);
    right.appendChild(content);

    shell.appendChild(sidebar);
    shell.appendChild(right);
    appRoot.appendChild(shell);
    const built = phase0Log('shell:built');

    initTextSize();
    const router = new Router(content);
    window.addEventListener('kmp-notice', e => showAppNotice((e as CustomEvent<string>).detail));
    void listen<{text: string}>('kmp-quote-to-main', async ({ payload }) => {
        if (typeof payload?.text !== 'string' || !payload.text.trim()) return;
        const win = getCurrentWindow();
        await win.show().catch(() => showAppNotice(t('learn.showFailed')));
        await win.setFocus().catch(() => showAppNotice(t('learn.showFailed')));
        await router.quote(payload.text);
    }).catch(() => showAppNotice(t('learn.quoteFailed')));
    await built;
    await phase0Log('shell:router');

    // 发布构建通过静态开关移除自检子树，保留 Rust 就绪握手。
    let selfTest: typeof import("./selftest") | null = null;
    if (__KMP_SELFTEST__) {
        selfTest = await import("./selftest");
    }

    // 页面自带搜索或输入框时隐藏全局检索；阅读页按不含参数的路由匹配。
    const HIDE_SEARCH_BAR_AT = ['#/settings', '#/', '#/study', '#/study/read', '#/cards'];
    const syncSearchBarVisibility = () => {
        const base = (window.location.hash.split('?')[0] || '#/');
        const hidden = HIDE_SEARCH_BAR_AT.includes(base);
        searchBar.setVisible(!hidden);
    };
    syncSearchBarVisibility();
    // 同侧栏/顶栏：听 `Router` 的渲染完成信号（归一化用 replaceState，不发 hashchange）
    window.addEventListener('kmp-route', syncSearchBarVisibility);

    // 外部导航（托盘菜单「记忆库 / 设置」、悬浮球菜单「设置」）—— 2026-09-22。
    //
    // 为什么走事件而不是让 Rust 注入 hash：注入是**盲发**，没有回执也不打日志，
    // 失败了完全看不出来（master 报「点了没反应」时正是无从查证）。
    // 事件路径可打点，也天然覆盖「窗口刚 show 出来」的时序。
    try {
        await listen<{ hash: string }>('t03-navigate', (ev) => {
            const hash = ev.payload?.hash;
            if (!hash) return;
            log(`[UI] 外部导航 → ${hash}`);
            void router.navigate(hash);
        });
        await phase0Log('shell:nav-listener-registered');
    } catch (e) {
        console.error('[UI] t03-navigate 监听注册失败:', e);
    }

    // ── 阅读位置 · 窗口要被藏起来时补存一次（2026-11-13 · 1-B）───────────────
    //
    // 背景（`lib.rs:3920-3938`）：主窗点 × 是 `hide()` + `prevent_close()` ——
    // 窗口不销毁、只是藏起来。于是前端**收不到** `beforeunload`，
    // `visibilitychange` 在 hide 时也不一定触发，只有 Rust 在 hide 前主动发的事件
    // 是确定会来的。这里接住它，让阅读页把当前位置补一次盘。
    //
    // ⚠ 顺带听 `visibilitychange`：切到别的程序（不关窗）时浏览器会给它，
    //   而那条路同样不会触发 `unmount`。两条路都接上才是"真的不会丢"。
    //   节流 500 ms：切窗口可能连发好几次，不必每次都写盘。
    let lastBgFlush = 0;
    const flushOnBackground = (why: string): void => {
        const now = Date.now();
        if (now - lastBgFlush < 500) return;
        lastBgFlush = now;
        flushReadPosNow();
        log(`[UI] 切后台（${why}）⇒ 已请求补存阅读位置`);
    };
    try {
        await listen('kmp://app-hiding', () => flushOnBackground(t('mainraw.initAppShell.01')));
    } catch (e) {
        // 监听注册失败不该影响应用启动：位置记忆是锦上添花，不是命门。
        // 但必须留下痕迹，否则"为什么位置记不住"会变成无从查证的问题。
        console.warn('[UI] kmp://app-hiding 监听注册失败:', e);
    }
    document.addEventListener('visibilitychange', () => {
        if (document.visibilityState === 'hidden') {
            flushOnBackground(t('mainraw.initAppShell.02'));
        }
    });

    // ── ★ 2026-11-18 · B 步：全局圈选 → 书页痕迹（两段握手）──────────────────
    //
    // 后端起两个名字（`src-tauri/src/trace_bridge.rs`，只发事件、不做判断）：
    //   ① `trace-lasso-captured` 松手那刻的几何 ② `trace-card-ready` 落库后的编号
    //   ③ `trace-lasso-failed`   这一次没出卡
    //
    // 为什么监听注册在这里而不是阅读页里：① 阅读页随时会被路由换掉，
    // 事件却可能在"刚离开阅读页"那一瞬间到达 —— 挂在外壳上不会漏；
    // ② 要不要落痕迹的判断全在 `trace-link.ts` + 阅读页（唯一执行点），
    //   外壳这边**只转发**，不掺任何逻辑。
    //
    // ⚠ 这三条监听**不能影响启动**：任何一条注册失败都只留一行日志。
    //   痕迹是锦上添花，出卡才是命门（见 trace_bridge 头注释）。
    try {
        await Promise.all([
            listen<Parameters<typeof onTraceCaptured>[0]>('trace-lasso-captured', e => void onTraceCaptured(e.payload)),
            listen<Parameters<typeof onTraceCard>[0]>('trace-card-ready', e => void onTraceCard(e.payload)),
            listen<Parameters<typeof onTraceFailed>[0]>('trace-lasso-failed', e => onTraceFailed(e.payload)),
        ]);
    } catch (e) {
        console.warn('[UI] trace 监听注册失败（不影响出卡）:', e);
    }

    // 自检接线全部收在 selftest/ 内：触发路径有三条
    //   ① 事件监听（主） ② invoke 轮询兜底（规避非交互会话事件桥不投递） ③ 启动时同步读 active 标志
    selfTest?.installSelfTestListeners(router);
    await phase0Log('shell:listener-registered');

    // ── T42 · ③-1：主窗上报**屏幕视口**（把面板几何的数据源从"球页"断开来）────────
    //
    // 为什么必须搬到这里：Android 上非主窗（面板 / 菜单）的帧由 Rust 的
    // `apply_android_overlay_frame` 算，它需要「**屏幕尺寸 + dpr**」。
    // 原先这两样由**球页**（`ball.ts` 的 `t03-ball-dims`）上报 —— 而 master 已拍板
    // 「平板上不要球」⇒ **球页可能不再运行 ⇒ 数据源断** ⇒ 面板拿不到帧 ⇒
    // **保持旧帧（大概率全屏）⇒ 吃满屏触摸**（T34 刚修掉的缺陷回归）。
    //
    // 主窗在 Android 上**全屏且一定存在** ⇒ 由它上报最稳。
    // ⚠ **面板自己的页面报不了**：它的 viewport 就是面板自己那个 380×560 的视图，
    //   报出来的是面板尺寸而不是屏幕尺寸（这正是必须换数据源的原因）。
    // ⚠ 桌面也会发（消费方是 android-only ⇒ 无害；见 `lib.rs` 的 `SCREEN_VIEWPORT` 注释）。
    const reportScreenDims = (): void => {
        void emit('t03-screen-dims', {
            innerWidth: window.innerWidth,
            innerHeight: window.innerHeight,
            dpr: window.devicePixelRatio,
        });
    };
    // 与 `ball.ts` 同口径：等窗口尺寸稳定后再报一次（800ms），此后尺寸变化时跟随。
    window.setTimeout(reportScreenDims, 800);
    window.addEventListener('resize', reportScreenDims);

    // ── 2026-11-18：笔侧键 → 套索**已删除**（master 拍板「彻底删」）──────────
    //
    // 原来这里 `installPenLasso()` 把 `PageUp`/`PageDown` 吞掉、切进书内套索。
    // 书内"自己拖多边形出卡"整条路线删掉之后，这个监听就没有目标可切了 ——
    // 留着它只会把桌面/平板的翻页键白白吞掉（用户按翻页键却什么都不发生）。
    //
    // ⚠ 两个安卓钩子（`__kmpHasLassoTarget` / `__kmpEnterLasso`）**必须留下**：
    //   `CaptureService.kt` 还在 `eval` 它们。删掉的话安卓侧拿到 `undefined`
    //   ⇒ 行为不可预期。现在它们如实回答「书里没有套索了」：
    //     · `__kmpHasLassoTarget()` 恒 `false` ⇒ 长按悬浮球**一律走全屏圈选**
    //       （这正是 master 要的新口径：圈选只有全局那一条）；
    //     · `__kmpEnterLasso()` 恒 `false` + 一句人话，不再假装进了套索。
    const plat = await getPlatform();
    if (plat.android) {
        const [{ handleCaptureSubmit }, { installA11yReminder }] = await Promise.all([
            import('./app/capture-bridge'), import('./app/a11y-reminder'),
        ]);
        // ── 2026-10-20：把三个「安卓能喊到界面」的钩子挂上去（第 4 步 4a + 4c）──
        //
        // 为什么要挂全局：安卓侧（`CaptureService.kt`）没有别的办法问界面问题，
        // 它只能 `WebBridge.eval("window.__kmpXxx(...)")`。这套机制本身没问题 ——
        // 悬浮球短按打开面板就是同一个套路（`__kmpOpenPanel`，平板实测可用）。
        //
        // ⚠ 2026-11-18 改口径：前两个钩子原来用于「学习区走书内套索 / 别的 App 走
        //   全屏圈选」的分流。书内套索已删 ⇒ 分流只剩一条路，这里如实回答：
        const w = window as unknown as {
            __kmpHasLassoTarget?: () => boolean;
            __kmpEnterLasso?: () => boolean;
            __kmpCaptureSubmit?: (json: string) => string;
        };
        w.__kmpHasLassoTarget = (): boolean => {
            // 恒 false：书里没有"可进入的套索"了 ⇒ 安卓长按悬浮球一律走全屏圈选。
            log('[ui:capture] 安卓问「有没有书内套索」→ false（书内套索已于 2026-11-18 删除）');
            return false;
        };
        w.__kmpEnterLasso = (): boolean => {
            // 恒 false：不再假装"进了套索"。给一句人话，避免安卓侧以为界面失败了。
            log('[ui:capture] 安卓喊「进书内套索」→ false（改用全局圈选）');
            showAppNotice(t('notice.globalLasso'));
            return false;
        };
        w.__kmpCaptureSubmit = (json: string): string => {
            // 只接单、不等待：判读要十几秒，`eval` 的回调不该被挂着。
            handleCaptureSubmit(json, showAppNotice);
            return 'accepted';
        };
        await phase0Log('shell:capture-hooks-installed');
 // ★ 2026-11-20（「添加一键提醒功能」）──
        // 重启平板后系统会把无障碍开关置 0（实测，详见 a11y-reminder.ts 文件头）。
        // 那意味着"点悬浮球没反应"，而用户完全不知道去哪修。这里进界面就查一次，
        // 没开就挂一条能点的横条（跳系统设置页）。桌面端内部直接 return。
        installA11yReminder();
    }

    // 握手：通知 Rust 已挂载外壳且监听就绪。
    try {
        await invoke('phase0_ui_ready');
        await invoke('phase1_ui_ready');
        await invoke('phase2_ui_ready');
        await phase0Log('shell:ready-sent');
    } catch (e) {
        console.error('[UI] phase0_ui_ready 调用失败:', e);
        await phase0Log('shell:ready-error ' + e);
    }
    // 兜底轮询：Rust selftest 启动时置 *_ACTIVE=true，前端据此驱动自检。
    if (selfTest) {
        void selfTest.pollSelfTestActive(router);
        await selfTest.syncSelfTestFlags(router);
    }
    log('[UI] app 外壳就绪');
}
