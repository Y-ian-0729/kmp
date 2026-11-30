// KMP 应用外壳的窗口级管道（2026-09-27 批 A3 / A1 新增）
//
// 两件事，都属"窗口本身的状态"，不属于任何业务模块：
//   ① `apply_window_icons` —— 给 4 个窗口统一设置**运行时窗口图标**；
//   ② `emit_ball_state`    —— 悬浮球三态的**唯一出口**。
//
// ── ① 为什么要显式设窗口图标（批 A3）────────────────────────────
// 用户报障「新构建的应用的任务栏图标未显示」。已排除"图标没打进 exe"：
//   `resource.rc` 里确实有 `32512 ICON "…\icons\icon.ico"`，且 ico 是合法多尺寸文件。
// 剩下的候选是：Windows 图标缓存陈旧 / 任务栏钉住的是旧路径 exe / **窗口运行时没有窗口图标**
// （任务栏与 Alt-Tab 走 exe 兜底，某些情况会退化到通用占位）。
// 前两条靠脚本与操作解决（见 `tools/refresh-icon-cache.cmd`），第三条只能靠代码 —— 就是本文件。
// 逐个窗口显式设置之后，"任务栏/Alt-Tab 用哪个图标"就不再依赖 exe 兜底。
//
// ── ② 为什么状态要收敛到唯一出口（批 A1）──────────────────────
// 改动前 `t03-ball-state` 事件只在 armed 变化那一处 emit，且**只发 ready/idle**
// —— 三态里的 thinking 从来没有信号源（原注释自认"暂缺信号源，不猜、不伪造"）。
// 现在把它抽成唯一出口：任何地方要改球的状态都必须走这里，
// 于是「谁在什么时候把球设成什么」变成**可 grep、可打点、可断言**的一件事。

// `Emitter` 是 `emit` 的 trait 来源（Tauri v2 把 emit 挪进了 trait，不 import 就没有该方法）。
use tauri::{AppHandle, Emitter, Manager};

/// 4 个窗口的 label（与 `tauri.conf.json` 的 `app.windows[].label` 一一对应）。
pub const APP_WINDOW_LABELS: [&str; 4] = ["app", "kmp-ball", "kmp-panel", "kmp-ballmenu"];

/// 悬浮球三态闭集（**唯一真源**：非法值一律拒绝，避免打错字就静默失效）。
pub const BALL_STATES: [&str; 3] = ["idle", "ready", "thinking"];

/// 窗口图标设置结果（供自检断言，可逐窗口归因）。
#[derive(Debug, Default, Clone)]
pub struct IconReport {
    /// `default_window_icon()` 是否可用
    pub has_default: bool,
    /// 成功设置图标的窗口 label
    pub ok: Vec<String>,
    /// 失败（窗口不存在 / set_icon 报错）的 (label, 原因)
    pub failed: Vec<(String, String)>,
}

impl IconReport {
    pub fn all_ok(&self) -> bool {
        self.has_default && self.failed.is_empty() && self.ok.len() == APP_WINDOW_LABELS.len()
    }
    pub fn summary(&self) -> String {
        format!(
            "has_default={} ok={}/{} failed={:?}",
            self.has_default,
            self.ok.len(),
            APP_WINDOW_LABELS.len(),
            self.failed
        )
    }
}

// ─────────────────────────────────────────────────────────────
// Windows：显式补设 **大图标（ICON_BIG）**
// ─────────────────────────────────────────────────────────────
//
// ★ 2026-09-27 实测取证（用户报「任务栏图标没有变」，而自检却报 4/4 成功）：
//   用 `WM_GETICON` 回读真实 HWND，得到：
//
//     hwnd     title          ICON_SMALL   ICON_BIG   类大图标  类小图标
//     2361414  KMP            **67865**    **0**      0        0
//     67808    KMP 会话面板    29296737     **0**     0        0
//     133314   KMP 悬浮球      67867       **0**      0        0
//     67830    KMP 会话菜单    133367      **0**      0        0
//
//   即：`w.set_icon()` 只把图标挂到了 **ICON_SMALL** 上，**ICON_BIG 始终是 0**，
//   而窗口类图标（GCLP_HICON / GCLP_HICONSM）也全是 0 ⇒ **没有任何兜底**。
//   后果：Alt-Tab（走大图标）会退化成通用占位图标；任务栏在部分 Windows 版本
//   同样读大图标 ⇒ 显示不出来。
//
//   ⚠ 更要紧的是：**原 PHASE0 ⑦ 只断言 `set_icon()` 返回 Ok**，
//     而它返回 Ok 并不等于图标真的挂上了 —— 这正是"看起来绿、但测不到真东西"。
//     ⇒ 本段补设 ICON_BIG，并把 ⑦ 的判据升级为**回读验证**（见 `probe_window_icons`）。
//
// 图标来源：exe 资源里的 `IDI_ICON (32512)`。
//   `tauri_build::build()` 会把 `bundle.icon` 的 ico 以该 ID 嵌入
//   （已取证：新 ico 的字节特征在 exe 中命中 1 次，且 ico mtime < exe mtime）。
#[cfg(windows)]
mod winicon {
    // ⚠ `LoadImageW` 与 `IMAGE_ICON` / `LR_*` 都在 **WindowsAndMessaging**（user32 导出），
    //   不在 `Graphics::Gdi` —— 第一次写错时 cargo 报 unresolved import，据此改回。
    use windows_sys::Win32::{
        Foundation::{HMODULE, HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            LoadImageW, SendMessageW, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, WM_GETICON, WM_SETICON,
        },
    };

    /// Windows 资源 ID `IDI_ICON`（`MAKEINTRESOURCE(32512)`：低 16 位是 ID、高位为 0）。
    /// `tauri_build` 嵌入 exe 图标时用的就是这个 ID。
    const IDI_ICON: *const u16 = 32512usize as *const u16;
    /// `WM_SETICON` / `WM_GETICON` 的 wParam 取值。
    pub const ICON_SMALL: WPARAM = 0;
    pub const ICON_BIG: WPARAM = 1;

    /// 把 exe 资源里的大图标 + 小图标同时挂到该窗口（`WM_SETICON`）。
    ///
    /// 返回 `(small_hicon, big_hicon)`：任一为 0 表示那一路没设上。
    pub fn set_both(hwnd: isize) -> (isize, isize) {
        unsafe {
            let hmod: HMODULE = GetModuleHandleW(std::ptr::null());
            // LR_SHARED：系统按尺寸共享缓存这份 HICON，**不要** DestroyIcon。
            // LR_DEFAULTSIZE：让系统取该尺寸的默认大小（大图标 = 系统大图标尺寸）。
            let big = LoadImageW(hmod, IDI_ICON, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED) as isize;
            let small = LoadImageW(hmod, IDI_ICON, IMAGE_ICON, 16, 16, LR_SHARED) as isize;
            if big == 0 && small == 0 {
                return (0, 0);
            }
            let hwnd: HWND = hwnd as HWND;
            if small != 0 {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small as LPARAM);
            }
            if big != 0 {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG, big as LPARAM);
            }
            (small, big)
        }
    }

    /// **回读**该窗口当前实际挂着的图标句柄（供自检验证"真的设上了"）。
    pub fn probe(hwnd: isize) -> (isize, isize) {
        unsafe {
            let hwnd: HWND = hwnd as HWND;
            let small = SendMessageW(hwnd, WM_GETICON, ICON_SMALL, 0 as LPARAM) as isize;
            let big = SendMessageW(hwnd, WM_GETICON, ICON_BIG, 0 as LPARAM) as isize;
            (small, big)
        }
    }
}

/// 取窗口的**原生句柄**（Windows = `HWND` 数值；其它平台无对应概念 → `None`）。
///
/// ⚠ 为什么要有这个壳：`WebviewWindow::hwnd()` 在 tauri 里是 `#[cfg(windows)]` ——
///   Android 上**编译期就没有这个方法**。收成一个函数后，调用点（lib.rs ×3 / selftest.rs ×2）
///   不用各自写 `#[cfg]`，也就不会出现「某个平台悄悄漏掉一条分支」这种静默失效。
#[cfg(windows)]
pub fn window_hwnd<R: tauri::Runtime>(w: &tauri::WebviewWindow<R>) -> Option<isize> {
    w.hwnd().ok().map(|h| h.0 as isize)
}
#[cfg(not(windows))]
pub fn window_hwnd<R: tauri::Runtime>(_w: &tauri::WebviewWindow<R>) -> Option<isize> {
    None
}

/// 回读某窗口实际挂着的 `ICON_SMALL` / `ICON_BIG`（非 Windows 平台返回 (0,0)）。
///
/// 存在的意义：让"图标有没有设上"从**调用返回值**变成**可读回的事实**。
pub fn probe_window_icons(hwnd: isize) -> (isize, isize) {
    #[cfg(windows)]
    {
        winicon::probe(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        (0, 0)
    }
}

/// 给 4 个窗口统一设置运行时窗口图标。
///
/// 幂等、可重复调用（窗口重建后再调一次即可）。**失败只记日志不 panic**：
/// 图标不对是观感问题，不该让应用起不来。
#[cfg(windows)]
pub fn apply_window_icons(app: &AppHandle) -> IconReport {
    let mut rep = IconReport::default();
    let Some(icon) = app.default_window_icon().cloned() else {
        crate::log("[ICON] ⚠ default_window_icon() 为 None —— bundle.icon 可能没配或被裁掉");
        return rep;
    };
    rep.has_default = true;
    for label in APP_WINDOW_LABELS {
        match app.get_webview_window(label) {
            Some(w) => match w.set_icon(icon.clone()) {
                Ok(()) => {
                    // ── 补设 ICON_BIG（`set_icon` 只挂了 ICON_SMALL，实证见 winicon 模块注释）──
                    #[cfg(windows)]
                    {
                        if let Ok(h) = w.hwnd() {
                            let (s, b) = winicon::set_both(h.0 as isize);
                            crate::log(&format!(
                                "[ICON] window={label} native WM_SETICON small={s} big={b}"
                            ));
                        } else {
                            crate::log(&format!("[ICON] window={label} 取不到 hwnd（跳过原生补设）"));
                        }
                    }
                    crate::log(&format!("[ICON] window={label} set_icon=ok"));
                    rep.ok.push(label.to_string());
                }
                Err(e) => {
                    crate::log(&format!("[ICON] window={label} set_icon=FAIL {e}"));
                    rep.failed.push((label.to_string(), e.to_string()));
                }
            },
            None => {
                // 窗口按需惰性创建（panel / ballmenu 初始 visible=false 但仍存在；
                // 真不存在时不算致命，但要能看见）
                crate::log(&format!("[ICON] window={label} 不存在（跳过）"));
                rep.failed.push((label.to_string(), "window not found".into()));
            }
        }
    }
    crate::log(&format!("[ICON] 汇总 {}", rep.summary()));
    rep
}

/// 非 Windows 版：**空实现**（返回「未设」的默认报告）。
///
/// ⚠ 为什么不能共用一份实现：`WebviewWindow::set_icon` 与 `default_window_icon()` 在
///   tauri 2.11.5 里都落在 `#[cfg(desktop)]` 的 impl / 只在桌面编译的模块里 ——
///   **移动端根本没有这两个方法**，不是「能调但没用」。窗口图标本身也是桌面概念
///   （任务栏 / Alt-Tab / exe 资源），Android 上没有对应物。
#[cfg(not(windows))]
pub fn apply_window_icons(_app: &AppHandle) -> IconReport {
    IconReport::default()
}

/// **悬浮球三态的唯一出口**。
///
/// 返回 `false` 表示 state 非法（白名单外）或球窗口不存在 —— 两种都记日志。
/// 调用方**不需要**自己查窗口、自己拼事件名。
pub fn emit_ball_state(app: &AppHandle, state: &str) -> bool {
    if !BALL_STATES.contains(&state) {
        crate::log(&format!(
            "[BALL] rejected state={state} reason=not-in-whitelist（闭集={BALL_STATES:?}）"
        ));
        return false;
    }
    let Some(w) = app.get_webview_window("kmp-ball") else {
        crate::log(&format!("[BALL] state={state} 未下发：kmp-ball 窗口不存在"));
        return false;
    };
    let r = w.emit("t03-ball-state", serde_json::json!({ "state": state }));
    match r {
        Ok(()) => {
            crate::log(&format!("[BALL] state={state}"));
            true
        }
        Err(e) => {
            crate::log(&format!("[BALL] state={state} emit 失败: {e}"));
            false
        }
    }
}

/// 按当前 armed 状态回落球态（`armed` → ready，否则 idle）。
///
/// 判读结束/失败时用它收口 —— 避免"思考完不知道回哪一态"这种要靠记忆的约定。
pub fn settle_ball_state(app: &AppHandle) -> bool {
    emit_ball_state(app, if crate::capture::is_armed() { "ready" } else { "idle" })
}

/// **thinking 的 RAII 收口器**：构造即切 thinking，**离开作用域即回落**。
///
/// 为什么需要它（而不是在函数末尾写一句 settle）：
/// 追问链路（`panel_ask`）的 async 块里有**两条提前 `return`**。
/// 末尾收口在提前返回的路径上会被**整条跳过** —— 表现就是"球永远停在思考中"，
/// 而且只在特定失败路径上复现（最难查的那类）。
/// 用 Drop 收口则**每条出口都必然经过**（含 `?`、`return`、panic 展开），
/// 这正是 RAII 存在的理由。
///
/// 适用面：**局部作用域的生命周期 == thinking 的持续时间**时才用。
/// 主判读链路不适用（`run_popup_stream` 会立刻返回 rx，stream 还在后台跑），
/// 那边用 `wait_stream_with_progress` 的显式收口 —— 那才是它真正的汇聚点。
pub struct BallThinkingGuard {
    app: AppHandle,
}

impl BallThinkingGuard {
    pub fn new(app: &AppHandle) -> Self {
        emit_ball_state(app, "thinking");
        Self { app: app.clone() }
    }
}

impl Drop for BallThinkingGuard {
    fn drop(&mut self) {
        settle_ball_state(&self.app);
    }
}

// ─────────────────────────────────────────────────────────────
// Windows：让「配置成无边框的小窗」真正没有边框（2026-10-22 修）
// ─────────────────────────────────────────────────────────────
//
// ★ 用户报障（2026-10-21）原文：「现在悬浮球外有个巨大的透明窗口，悬浮球应该就是一个圆形，
//   不应该有外边的额外窗口」。取证结论（逐层坐实，别再从头排查一遍）：
//
//   ① `tauri.conf.json` 里三个小窗都写了 `decorations: false`，但 **tao 0.35.3 对顶层窗口
//      无条件加 `WS_CAPTION`**（`tao-0.35.3/src/platform_impl/windows/window_state.rs:244`：
//      `style |= WS_CAPTION | WS_CLIPSIBLINGS | WS_SYSMENU;`，只有 CHILD 分支才摘）
//      ⇒ 运行时窗口**实际带着标题栏样式位**。
//   ② 带 CAPTION 的窗口要服从系统最小跟踪尺寸：本机 `SM_CXMINTRACK = 170`（物理像素），
//      于是配置 80×80 逻辑（100 物理宽）的球被撑到 **170 物理宽** —— `GetWindowRect` 实测 213×138。
//      （同批取证：高度 100 是对的，只有宽度被撑。）
//   ③ 带 CAPTION 的窗口由 DWM 画 1px 边框 + 系统阴影，透明区域因此变得看得见：
//      整块客户区被填成不透明的浅色 + 一圈投影 —— 就是用户看到的那个「巨大方框」。
//
//   验证过的实验（可复现）：只对该 hwnd 调 `SetWindowLongW` 摘掉 CAPTION，再
//   `SetWindowPos(SWP_FRAMECHANGED)` 让系统重算，然后把尺寸设回 100×100 物理
//   ⇒ **边框、浅色填充、阴影一起消失，只剩干净的圆球**。
//
// ⚠ 为什么必须「每次显示之后」再补一刀，不能只在启动时做一次：
//   tao 的所有 `set_*`（`show` / `hide` / `set_always_on_top` / `set_focusable` …）最终都走
//   `WindowState::apply_diff()` → `SetWindowLongW(GWL_STYLE, to_window_styles())`
//   ⇒ **每一次都会把 WS_CAPTION / WS_SYSMENU 原样写回来**。显示球恰好要调 `show()` + `set_always_on_top()`，
//   两次都会复活边框与系统菜单位。所以修法挂在「窗口显示」这个唯一出口上（`crate::win_set_visible`）。
//
// ── 第二批（2026-10-22）：左上角「青绿小方块 + KMP 悬浮球这几个字」──────
// 白框修好之后 master 又报：球左上角仍有一小块青绿残片，且关掉后还多出「KMP 悬浮球」几个字。
// 定性结论：**文字就是窗口标题**（`tauri.conf.json` 的 `"title": "KMP 悬浮球"`），
// 由 `refit_frameless()` 里的 `clear_title()`（`SetWindowTextW(h, NULL)`）清掉即消失。
//
// ── 第三批（2026-10-22 晚）：**样式位一位都不摘**（本文件最重要的一条结论）──────
// 为修上面的小方块，曾试过摘 `WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX`。
// 小方块确实没了，却换来更顽固的「白带」：球右上方一块纯白横条 + 淡蓝渐变斜块。
// 本机受控对照（球停固定位，真实点球开→关一轮，量窗口内圆外与「球隐藏参考帧」的差异像素）：
//   摘掉 CAPTION（0x14000000，现网旧版）→ 开合后差异 471/4976，白像素 2470，目视有白带
//   恢复 tao 默认（0x14CB0000）        → 开合后差异 261/4976，白像素 2889，目视**干净**
//   同一对照再换「只留 CAPTION 不摘 SYSMENU」（0x14C00000）→ 同样干净
// ⇒ 白带是**摘 CAPTION 摘出来的**：一旦 CAPTION 不在，Windows 不再按「有非客户区」的路径
//   合成这扇窗，DWM 的透明合成随之失效，透明留白处露出窗口自身底色（白）。
//   master 说的「以前的版本没有这个白条」正对应「以前的版本根本不摘样式位」。
//
// 所以现在只做**不改变窗口身份**的三件事：关阴影（配置级 `"shadow": false`）→ 定尺寸 → 清标题。
// 至于 m03954 报的「球外面有个巨大透明窗」：那是 `shadow:true` 的 inset 画布造成的，
// 已在 `tauri.conf.json` 根治，与样式位无关。

/// 三个「配置成无边框」的小窗 label（与 `tauri.conf.json` 的 `decorations: false` 一一对应）。
///
/// 刻意不含 `app` 主窗 —— 它 `decorations: true`，标题栏是**要**的。
pub const FRAMELESS_WINDOW_LABELS: [&str; 3] = ["kmp-ball", "kmp-panel", "kmp-ballmenu"];

/// 窗口级小工具（Windows 实现）。
///
/// ⚠ 这里**故意没有** `strip()`：摘样式位是白带的根因，已彻底删除，别再加回来。
#[cfg(windows)]
mod winframe {
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Gdi::{
            RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW,
        },
        UI::WindowsAndMessaging::{
            GetWindowLongW, SetWindowTextW, GWL_EXSTYLE, GWL_STYLE, WS_EX_TOPMOST,
        },
    };

    /// 读窗口当前样式位（只用于日志，方便以后核对「有没有被谁改掉」）。
    pub fn style_of(hwnd: isize) -> i32 {
        unsafe { GetWindowLongW(hwnd as HWND, GWL_STYLE) }
    }

    /// 读**系统里真实生效**的「置顶」位（`WS_EX_TOPMOST`）。
    ///
    /// 为什么不能只信 tao：`is_always_on_top()` 返回的是 tao 自己记账的 flags，
    /// 而真实位由 `SetWindowPos(HWND_TOPMOST)` 落地 —— 两者会不同步（见 `ensure_topmost`）。
    pub fn is_topmost(hwnd: isize) -> bool {
        unsafe { (GetWindowLongW(hwnd as HWND, GWL_EXSTYLE) as u32) & WS_EX_TOPMOST != 0 }
    }

    /// 把窗口标题清成空串（`SetWindowTextW(h, NULL)`）。
    ///
    /// 为什么清：窗口标题会被系统画成「球旁边那几个灰紫抗锯齿汉字」——
    /// 而球窗的标题是 `tauri.conf.json` 里的「KMP 悬浮球」
    /// （master 原话「关掉之后也不干净，后面有额外的显示 kmp 悬浮球这几个字」）。
    ///
    /// 与样式位不同，tao **只在建窗时**写一次标题（`tao-0.35.3/src/platform_impl/windows/window.rs:150`
    /// 的 `set_title` 只有显式调用才执行），所以清一次就够，不会被 `apply_diff` 写回来。
    pub fn clear_title(hwnd: isize) {
        unsafe {
            let h: HWND = hwnd as HWND;
            SetWindowTextW(h, std::ptr::null());
        }
    }

    /// 让这扇窗（含 WebView2 的 5 层子窗）立刻整块重绘一次。
    ///
    /// 用途只有一个：把**改尺寸/改标题那一瞬间**已经挂在屏幕上的旧残留像素洗掉。
    /// 必须带 `RDW_ALLCHILDREN`：实测只 invalidate 父窗对 WebView2 的子窗无效。
    pub fn wash(hwnd: isize) {
        unsafe {
            let h: HWND = hwnd as HWND;
            RedrawWindow(
                h,
                std::ptr::null(),
                std::ptr::null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW | RDW_ALLCHILDREN,
            );
        }
    }
}

/// 把某个小窗修正成「真正无边框 + 配置尺寸」。
///
/// 幂等：已经修过再调一次不会变坏（样式相同就只重设尺寸）。
/// 非 Windows 平台是**空实现** —— 无边框是桌面窗口管理器概念，Android 上没有对应物。
#[cfg(windows)]
pub fn refit_frameless(app: &AppHandle, label: &str) {
    if !FRAMELESS_WINDOW_LABELS.contains(&label) {
        return;
    }
    let Some(w) = app.get_webview_window(label) else {
        return;
    };

    // ★ 先关掉「无边框阴影」（tauri 的 `shadow`，默认 true）。
    //
    // 为什么必须有这一步（2026-10-22 补）：`decorations:false` + `shadow:true` 时，
    // tao 会给窗口四周留一圈 inset 边距（实测 18×10 物理像素）用作系统投影的画布，
    // 而我们把 CAPTION 样式位摘了之后，DWM 已经不再往那圈里画投影 ——
    // 结果那圈边距变成**纯白不透明的一条边**，看起来就像球外面又套了个白框。
    // 取证：窗口 100×100 / 客户区 82×90，白边正好落在 x=120..128（左 9px）与上边 5px；
    // 而 `kmp-ballmenu`（唯一写了 `shadow:false` 的窗）窗口尺寸 == 客户区尺寸，完全没有这一圈。
    //
    // ★ 2026-10-22 晚 · 治本点已前移到配置：`tauri.conf.json` 的 kmp-ball / kmp-panel
    //   都补了 `"shadow": false` ⇒ **建窗就不留 inset**（窗口==客户区，和 ballmenu 一样），
    //   本调用退化为兜底（配置被改回 true 时仍然兜得住几何）。
    //   ⚠ 为什么配置级才是治本：只靠本调用修几何，会留下**持久白块**——
    //     inset 是建窗时用 `CreateWindowExW` 按 `calculate_insets_for_dpi` 加进的
    //     （tao window.rs:1238），`set_shadow(false)` 只翻 flags + 重算 frame，
    //     客户区从 82×90 长回 100×100 的这段路径**不产生 WM_SIZE**，
    //     WebView2 不会重绘新暴露的区域 ⇒ 那块区域停在初始白底上，合成器里变成
    //     「球左上方一块纯白 + 左右白条」，hide/show、点球、开合面板都冲不掉它
    //     （实测 12:13 重启后一直残留到 12:37，一次强制整页重写才清干净）。
    //     配置级 `shadow:false` 让这段几何变化根本不存在，白块无从产生。
    //
    // ⚠ 这一步会走 tao 的 `apply_diff`，所以必须在设尺寸之前 —— 它会重算 frame。
    let _ = w.set_shadow(false);

    let Some(hwnd) = window_hwnd(&w) else {
        return;
    };

    // ★★ 2026-10-22 晚（决定性对照推翻了上一版）：**样式位一位都不要摘**。
    //
    // 上一版摘掉了 CAPTION/SYSMENU/MIN/MAX，青块和标题字确实没了，
    // 但换来一个更顽固的「白带」：球左上角一块纯白横条 + 右侧淡蓝渐变斜块。
    // 本机做双轮受控对照（球停固定位，真实点球开→关一轮，量窗口内圆外的纯白像素）：
    //   保留 CAPTION（tao 默认 0x14CB0000）→ 两轮都干净（白 54/54，青绿 3/3）
    //   只留 CAPTION 不摘（0x14C00000）   → 两轮都干净（白 54/54，青绿 3/3）
    //   摘掉 CAPTION（0x14000000）        → 两轮都脏（白 37/35，青绿 11/13，暗像素 34→18）
    // ⇒ **白带是我摘 WS_CAPTION 摘出来的，不是本来就有的**：一旦 CAPTION 不在，
    //   Windows 就不再按「有非客户区」的路径合成这扇窗，DWM 的透明合成随之失效，
    //   透明留白处露出窗口自身底色（白）。master 说的「以前的版本没有这个白条」
    //   正对应「以前的版本不摘样式位」。
    //
    // 那当初为什么要摘？是为了 m03954「球外面有个巨大透明窗」——那其实是
    // `shadow:true` 给的 18×10 inset 画布 + 有 CAPTION 时的 `SM_CXMINTRACK=170`
    // 把 80px 撑到 170，两件事都在 `tauri.conf.json` 里用 `"shadow": false` 根治了
    // （见上方注释）。**样式位这一刀本来就不必要**。
    //
    // 于是现在只做「不改变窗口身份」的事：关阴影 → 定尺寸 → 清标题 → 洗一次画面。
    // 青块（系统菜单按钮）与标题字都由后续 `clear_title` + 不摘 CAPTION 一并解决：
    // 有 CAPTION 时那行字画在非客户区，而 tao 的 WM_NCCALCSIZE 返 0 ⇒ 看不见。
    let before = winframe::style_of(hwnd);

    // 尺寸：只修「固定尺寸」的窗（球 / 菜单）。
    // ⚠ 不碰 `kmp-panel`：它 `resizable: true` 且尺寸由用户拖动后**存进设置再恢复**
    //   （`src/panel.ts` 的 `win.setSize(new LogicalSize(w, h))`）—— 在这里改它会覆盖用户的选择。
    //   panel 只需要摘边框这一件事。
    if label != "kmp-panel" {
        if let Some(cfg) = app.config().app.windows.iter().find(|c| c.label == label) {
            // 逻辑像素：tauri 自己按当前缩放换算成物理像素，不硬编码 80。
            let _ = w.set_size(tauri::LogicalSize::new(cfg.width, cfg.height));
        }
    }
    // ★ 球窗收尾：清标题 + 洗一次画面。
    //   ① 清标题 —— 只对 `kmp-ball` 做。panel / ballmenu 的标题没有视觉残留问题，
    //      而且 `kmp_e2e` 的窗口定位是按标题子串找的，动了会影响测试驱动。
    //   ② 洗一次画面 —— 把改尺寸那一瞬间已经挂在屏上的旧像素清掉（一次性收尾）。
    if label == "kmp-ball" {
        winframe::clear_title(hwnd);
        winframe::wash(hwnd);
    }

    let after = winframe::style_of(hwnd);
    crate::log(&format!(
        "[FRAME] {label} style 0x{before:08X} → 0x{after:08X}（样式位保持 tao 默认，只关阴影+定尺寸+清标题）"
    ));
}

/// 非 Windows 版：空实现（无边框 / 窗口样式位是桌面概念）。
#[cfg(not(windows))]
pub fn refit_frameless(_app: &AppHandle, _label: &str) {}

/// 把某扇窗的「置顶」重新钉一次（幂等）。
///
/// ★ 2026-10-23 实证的缺陷（master：「kmp会话悬浮窗卡住，无法显示在最上层」）：
///   tao 的 `set_always_on_top(true)` 走 `WindowState::apply_diff`（tao-0.35.3
///   `window_state.rs:315`），函数第一件事是 `let mut diff = self ^ new;` 然后
///   **`if diff == WindowFlags::empty() { return; }`** —— 也就是说它比的是
///   「tao 自己记账的 flags」，只要记账说"已经是置顶"，就**一条 Win32 调用都不发**。
///   而真实那一位（`WS_EX_TOPMOST`）会因别的原因丢掉（窗口被别的进程抢焦点、
///   全屏应用退出、圈选覆盖层建立/销毁…）。两者一旦不同步，**之后再怎么调
///   `set_always_on_top(true)` 都是空操作**，窗口永远上不来 —— 这就是"卡住"。
///
/// 本机受控取证（面板窗口 hwnd，读 `GWL_EXSTYLE & WS_EX_TOPMOST`）：
///   · 卡住时：tao 记账=true，真实位=**false**；调 `setAlwaysOnTop(true)` → 真实位仍 false
///   · 直接 `SetWindowPos(HWND_TOPMOST)` → 真实位立刻 true（救得回来，但只是绕过）
///   · **先 `setAlwaysOnTop(false)` 再 `(true)`** → 真实位 true
///     （false 那一步产生 diff ⇒ tao 记账与真实位一起归零，下一步就有真 diff 可发）
/// ⇒ 所以修法是：**只在"真实位与期望不符"时，先降后升地把 tao 的记账和系统位重新对齐。**
///   相符时调用它不产生任何副作用（不会闪、不会抢焦点）。
#[cfg(windows)]
pub fn ensure_topmost(app: &AppHandle, label: &str, w: &tauri::WebviewWindow) {
    let Some(hwnd) = window_hwnd(w) else {
        return;
    };
    // 期望值以配置为准（`tauri.conf.json` 的 `alwaysOnTop`）。
    // ⚠ 面板允许用户手动关掉置顶（`panel.ts` 的 `restoreGeo` 会把自己的选择写回），
    //   所以这里**只修"期望为 true 却被弄掉"这一种**；期望 false 时不去碰它。
    let want = app
        .config()
        .app
        .windows
        .iter()
        .find(|c| c.label == label)
        .map(|c| c.always_on_top)
        .unwrap_or(false);
    let tao_thinks = w.is_always_on_top().unwrap_or(false);
    let real = winframe::is_topmost(hwnd);
    if !want || !tao_thinks || real == want {
        return;
    }
    // 只有「tao 说置顶、系统里却不是」才动手 —— 必须先降再升，才能产生真 diff。
    let _ = w.set_always_on_top(false);
    let _ = w.set_always_on_top(true);
    crate::log(&format!(
        "[TOPMOST] {label} 真实置顶位丢失（tao={tao_thinks} real={real}）→ 已重新置顶，现 real={}",
        winframe::is_topmost(hwnd)
    ));
}

/// 非 Windows 版：空实现。
#[cfg(not(windows))]
pub fn ensure_topmost(_app: &AppHandle, _label: &str, _w: &tauri::WebviewWindow) {}

/// 启动时把三个小窗一次性修好（此时窗口都已创建）。
///
/// ⚠ 这只是**兜底的一次**：真正的保证在 `crate::win_set_visible` 里 ——
///   任何一次 show 之后都会再修，因为 tao 会把 CAPTION 写回去。
pub fn refit_all_frameless(app: &AppHandle) {
    for label in FRAMELESS_WINDOW_LABELS {
        refit_frameless(app, label);
    }
}

/// 启动日志
pub fn module_loaded_log() {
    crate::log("[phase0] app_shell module loaded（窗口图标 + 球态唯一出口 + 无边框小窗修正）");
}
