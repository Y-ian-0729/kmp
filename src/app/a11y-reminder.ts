// KMP · 「无障碍被关掉了」的一键提醒条（2026-11-20 · master m03805）
//
// ── 为什么需要它（起因是 master 亲口问的一句话）──────────────────────────────
// 「无障碍模式是只要打开一次，后面打开软件就能用吗？」
// 实测（小米平板 / HyperOS V816 / Android 13），四种情形：
//   · 只关掉 App 再打开        → 还在（不用重开）
//   · App 被系统回收后台       → 还在（不用重开）
//   · **重启平板**             → **掉了，必须重开一次**
//   · `adb am force-stop` 强杀 → 掉了（开发者用法，日常见不到）
// ⇒ 重启掉开关是**安卓系统的规矩**（无障碍属系统级敏感权限，小米开机时会重置），
//   App 改代码绕不过去。
//
// ── 绕不过去，就必须把话说在前面 ───────────────────────────────────────────
// 不提醒的后果是：用户重启平板 → 点悬浮球 → 球没出现 / 点不出卡 →
// 完全不知道发生了什么，只能来问。这是本项目最忌的「静默失效」。
// 所以这里做一件事：**开机后进界面时查一次**，没开就在顶部挂一条能点的横条。
//
// ── 为什么不自动帮他打开 ────────────────────────────────────────────────────
// 安卓**不允许**普通 App 用代码开启无障碍服务（那等于自授「读取全屏内容」的权限，
// 是系统红线）。唯一合法路径是「跳到设置页、用户亲手点一遍」。
// ⇒ 这个条上的按钮语义就是**带你去那个页面**，不是「帮你打开」。
//   跳不过去时（部分定制 ROM 会拒）必须把路径写全，而不是留个点了没反应的按钮。
//
// ── 什么时候查 ─────────────────────────────────────────────────────────────
// ① 应用启动时（最常见：重启平板后第一次进来）；
// ② 从后台回到前台时（用户可能刚在设置里改过，回来要立刻反映真相）；
// ③ 用户点「重试」时（他刚从设置页回来，想确认生效没有）。
// 不轮询：无障碍状态不会自己变，定时轮询纯属浪费电，而且会让条子忽隐忽现。

import { invoke } from '@tauri-apps/api/core';
import { isAndroidSync } from './platform';
import { log } from './log';

/** Rust 侧 `capture_status` 的返回形状（见 `lib.rs` 同名命令）。 */
interface CaptureStatusReply {
    /** 查询本身成不成功。false = 没查成（不知道），不是「确定没开」。 */
    ok: boolean;
    /** 能不能用（安卓侧 = 开关留着 + 已勾选 + 服务连着）。 */
    enabled: boolean;
    /** 系统设置里那个总开关是否还留着。 */
    switchOn?: boolean;
    /** 服务此刻是否连着。 */
    serviceBound?: boolean;
    /** 给人看的一句话（安卓侧如「开关=开 已勾选=是 服务连着=否」）。 */
    detail?: string;
    /** 查询失败的原因（ok=false 时有值）。 */
    reason?: string;
    /** 状态栏高度（CSS px，原生已按 density 折算）。条子要往下让这么多。 */
    topInsetCss?: number;
}

/** 提醒条的 DOM id（单例，避免重复插）。 */
const BAR_ID = 'kmp-a11y-bar';

/**
 * 记着「这一次会话里，用户已经明确让我别再提醒了」。
 *
 * ⚠ 只在内存里，**不落盘**：重启平板后必须再提醒一次 —— 因为重启恰好是
 *   开关会掉的那个时机，把"不再提醒"存到磁盘上等于把最需要提醒的场景关掉。
 *   （这条和本项目别处的取舍相反，所以特意写在这里。）
 */
let dismissed = false;

/** 当前是否已经有一条提醒在显示（供回前台时避免重复闪）。 */
let barVisible = false;

/**
 * 读一次状态并同步界面。返回**查询结果**（供调用方决定要不要额外处理）。
 *
 * 失败不抛：网络/IPC 出错时只记日志，条子按「不确定」处理 —— 显示一条
 * 语气更弱的「没能确认，麻烦你看一眼」，而不是斩钉截铁说"你没开"。
 */
export async function refreshA11yReminder(): Promise<void> {
    // 桌面端没有这回事（圈选走全局鼠标钩子，不需要系统授权）。
    if (!isAndroidSync()) return;
    if (dismissed) return;

    let reply: CaptureStatusReply;
    try {
        reply = await invoke<CaptureStatusReply>('capture_status');
    } catch (e) {
        // 命令不存在（旧版本包）或 IPC 挂了 ⇒ 静默跳过。
        // 不能在这里弹提示：那是「提醒器自己出故障也来打扰用户」。
        log('[ui:a11y] capture_status 调用失败，这次不提醒:', e);
        return;
    }

    if (reply.enabled) {
        // 能用 ⇒ 若之前有提醒就撤掉（用户可能刚从设置页回来）。
        hideBar();
        return;
    }

    // ok=false 表示"没查成"，语气要弱于"确定没开"。
    showBar(
        reply.ok
            ? '圈选功能现在是关着的（重启平板后系统会把它关掉）。点右边去打开一次，以后就能用。'
            : '没能确认圈选功能是否可用。如果点悬浮球没反应，请到「设置 → 无障碍」里看一下。',
        reply.topInsetCss ?? 0,
    );
}

/** 从后台回到前台时调用（用户很可能刚从系统设置页回来）。 */
export function installA11yReminder(): void {
    if (!isAndroidSync()) return;

    void refreshA11yReminder();

    // 回前台重查：`visibilitychange` 在 WebView 里比 `focus` 可靠
    //（安卓软键盘、对话框都可能引发 focus/blur 抖动）。
    document.addEventListener('visibilitychange', () => {
        if (document.visibilityState === 'visible') {
            void refreshA11yReminder();
        }
    });
}

/** 造/更新那条横条。幂等：已在显示就只换文案，不重复插 DOM。 */
function showBar(text: string, topInsetCss: number): void {
    const host = document.getElementById('app-root');
    if (!host) return;
    let bar = document.getElementById(BAR_ID);
    if (!bar) {
        bar = document.createElement('div');
        bar.id = BAR_ID;
        bar.className = 'kmp-a11y-bar';
        // 这不是装饰：读屏用户也必须知道圈选现在是关的。`polite` 不打断当前朗读。
        bar.setAttribute('role', 'status');
        bar.setAttribute('aria-live', 'polite');

        const msg = document.createElement('span');
        msg.className = 'kmp-a11y-bar__text';
        bar.appendChild(msg);

        const go = document.createElement('button');
        go.type = 'button';
        go.className = 'kmp-a11y-bar__go';
        go.textContent = '去打开';
        go.addEventListener('click', () => {
            void openSettings();
        });
        bar.appendChild(go);

        // 关闭：给用户一个「我知道、先别烦我」的出口（只在这次会话内有效）。
        const close = document.createElement('button');
        close.type = 'button';
        close.className = 'kmp-a11y-bar__close';
        close.setAttribute('aria-label', '这次先不提醒');
        close.textContent = '×';
        close.addEventListener('click', () => {
            dismissed = true;
            hideBar();
            log('[ui:a11y] 用户选择这次先不提醒（重启 App 后会再提醒一次）');
        });
        bar.appendChild(close);

        host.appendChild(bar);
    }
    const msg = bar.querySelector<HTMLElement>('.kmp-a11y-bar__text');
    if (msg) msg.textContent = text;

    // ── 让出状态栏（实测截图里时钟把「圈选功能现在是关着的」压掉了半截）─────────
    // `MainActivity` 开了 `enableEdgeToEdge()` ⇒ WebView 从物理 y=0 起画，
    // 状态栏是叠在最上面的。高度由原生量好、折算成 CSS px 传进来，
    // **前端不做任何换算**（换算一次就多一个会算错的地方）。
    // 取不到（0）就贴顶 —— 难看但不会凭空多出一条空白（那会被当成界面坏了）。
    const inset = Math.max(0, Math.round(topInsetCss));
    if (inset > 0) {
        bar.style.top = `${inset}px`;
    } else {
        bar.style.removeProperty('top');
    }

    bar.hidden = false;
    barVisible = true;
    syncShellOffset();
}

/**
 * 让外壳给顶部条子让位。
 *
 * ── 为什么要用 JS 算，而不是纯 CSS `:has()` ────────────────────────────────
 * 一开始写的是 `body:has(.kmp-a11y-bar:not([hidden])) .app-shell { padding-top: 52px }`，
 * 实测两个问题：
 *   ① 52px 是拍的 —— 条子实际高 61px（文案两行时更高），**盖住顶栏**；
 *   ② 状态栏要让出的那段也变了，一个固定数字不可能对。
 * ⇒ 改成：量条子的真实高度（`getBoundingClientRect`），把 `.app-shell` 的
 *   `padding-top` 设成那个数。只在条子显隐时算一次，不做逐帧监听。
 */
function syncShellOffset(): void {
    const shell = document.querySelector<HTMLElement>('.app-shell');
    if (!shell) return;
    const bar = document.getElementById(BAR_ID);
    if (!bar || bar.hidden) {
        shell.style.removeProperty('padding-top');
        return;
    }
    const h = Math.round(bar.getBoundingClientRect().height);
    shell.style.paddingTop = `${h + (parseFloat(bar.style.top) || 0)}px`;
}

function hideBar(): void {
    const bar = document.getElementById(BAR_ID);
    if (!bar) {
        barVisible = false;
        return;
    }
    bar.hidden = true;
    barVisible = false;
    syncShellOffset();
}

/**
 * 点「去打开」：请 Rust 跳系统无障碍设置页。
 *
 * 三种结果都要有明确交代（不留"点了没反应"）：
 *   · 成功       → 一句「已打开系统设置，找到 KMP 圈选打开它」；
 *   · 跳不过去   → 把完整路径写进提示（定制 ROM 会拒标准 intent）；
 *   · 报错       → 同上，并记日志。
 */
async function openSettings(): Promise<void> {
    let ok = false;
    let err = '';
    try {
        ok = await invoke<boolean>('open_accessibility_settings');
    } catch (e) {
        err = String(e);
        log('[ui:a11y] open_accessibility_settings 调用失败:', e);
    }
    if (ok) {
        log('[ui:a11y] 已跳转系统无障碍设置页');
        // 这里不能自动重查：用户还没点开，此刻查一定还是关的，
        // 查了只会让条子闪一下又回来。等他回前台时由 visibilitychange 重查。
        return;
    }
    // 跳不过去：必须把路写全。用户此刻正在着急，不能只说"失败了"。
    window.setTimeout(() => {
        const text = err
            ? `没能跳到设置页（${err}）。请手动到：设置 → 无障碍 → 已下载的应用 → KMP 圈选，打开它。`
            : '没能跳到设置页。请手动到：设置 → 无障碍 → 已下载的应用 → KMP 圈选，打开它。';
        if (!barVisible) {
            // 条子已经被用户关掉了，别强行又弹出来 —— 用一次性提示说清就行。
            return;
        }
        // 沿用当前的状态栏让位值（这条提示会换成更长的三行文案，高度变了，
        // 所以 showBar 内部会重新量一次并同步外壳偏移）。
        const bar = document.getElementById(BAR_ID);
        const currentTop = bar ? parseFloat(bar.style.top) || 0 : 0;
        showBar(text, currentTop);
    }, 0);
}

/** 供自检/排障用：现在有没有提醒条在显示。 */
export function a11yBarVisible(): boolean {
    return barVisible;
}
