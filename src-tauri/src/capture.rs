// KMP - 捕捉层 M1a：自由笔画圈选（T02）+ 透明全屏覆盖层 + Esc 取消
// 坐标约定：物理像素 + PerMonitorV2 + 虚拟屏坐标（见 docs/coords.md）
// 要点：
//  - 废弃矩形框选（DragSelect/Tap），改用笔画点集 + 自动补全（lasso.rs 纯函数）→ CaptureEvent::Done；
//  - 圈选期间屏蔽鼠标点击/拖拽（吞掉），放行滚轮（透传 + 笔画随内容平移，滚动不暂停）；
//  - 键盘 LL 钩子屏蔽除 ESC 外一切按键（仅笔画进行中激活，结束必解除）；
//  - 全局互斥：进行中另一笔/另一层不可能发生（单覆盖层常驻 + is_capturing 忽略）。

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::cell::Cell;
use std::thread;
use std::time::Instant;

use windows_sys::Win32::Foundation::{POINT, RECT, SIZE, GetLastError};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowRect,
    KillTimer, PeekMessageW, PostThreadMessageW, RegisterClassW, SetTimer,
    SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, UpdateLayeredWindow,
    HC_ACTION,
    PM_NOREMOVE, SW_SHOWNOACTIVATE, WM_TIMER, WM_QUIT,
    MSG, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SW_HIDE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WNDCLASSW, WS_POPUP, ULW_ALPHA,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, DeleteDC, DeleteObject, GetDC,
    GetDIBits,
    ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    BLENDFUNCTION, AC_SRC_OVER, AC_SRC_ALPHA,
    SRCCOPY,
};

use crate::log;

// ─────────────────────────────────────────────────────────────
// 常量
// ─────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────
// 事件 & 状态机
// ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum CaptureEvent {
    /// 自由笔画圈选完成（自动补全后）：bbox 为最终选区（物理像素、虚拟屏坐标），
    /// points 为补全后的闭合外轮廓点列，auto_expanded 标记是否自动扩展，scroll_offset 为圈选期累计滚动平移量。
    Done {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        points: Vec<(i32, i32)>,
        auto_expanded: bool,
        scroll_offset: (i64, i64),
        image_path: String,
        /// ★ 2026-11-18 · B 步第二轮（master 拍板「方案二」）：
        /// 松手那一刻对「这块像素上显示的是不是我们自己的书窗」的判定快照。
        ///
        /// ⚠ 必须在**松手那一瞬**取（`probe_verdict` 在 `finish_stroke` 一进来就调）：
        ///   判读浮窗 `kmp-panel` 会在松手后约 25 毫秒 `set_focus()` 抢走焦点，
        ///   晚一步问"谁在前台"答案就变成了浮窗 —— 真机事故的根因就是这个。
        verdict: crate::trace_bridge::TraceVerdict,
    },
    Cancel,
 /// P0-1：球拖动状态（全局鼠标钩子判定；不依赖 WebView pointer 事件）。
    BallDrag(bool),
 /// P0-1：球悬停状态（全局鼠标钩子 MOUSEMOVE 判定；常驻，非 armed 也工作）。
    BallHover(bool),
 /// P0-1：球点击（按下与松开位移≤6px → 展开/收起面板；纯钩子判定，前端 click 不可靠）。
    BallTap,
}

#[derive(Clone, Copy, PartialEq)]
enum GestureState {
    Idle,
    Pressed,
    Dragging,
}

thread_local! {
    static GESTURE_STATE: Cell<GestureState> = Cell::new(GestureState::Idle);
    static START_PT: Cell<(i32, i32)> = Cell::new((0, 0));
    static OVERLAY_SHOWN: Cell<bool> = Cell::new(false);
    static EVENT_TX: Cell<Option<*const Sender<CaptureEvent>>> = Cell::new(None);
}

// ── 渲染线程与脏矩形（2026-10-20 改造：渲染必须离开鼠标钩子）──

/// 当前笔画（**唯一事实源**）。
///
/// 为什么从 thread_local 搬出来：渲染改到独立线程，读不到 capture 线程的 TLS。
/// 钩子只 `push`（O(1)），O(n) 的 `clone` 由渲染线程在锁内做一次（2000 点 ≈ 2µs）。
/// `GESTURE_STATE` / `START_PT` 仍留在 TLS —— 只有手势状态机自己用。
struct Stroke {
    pts: Vec<(i32, i32)>,
    /// 本笔累计滚动平移（滚动不暂停：笔画随内容平移）。
    scroll: (i64, i64),
    /// 鼠标还没松。
    ///
 /// 需求②（2026-11-11 master 拍板）之后，它**不再**决定描边闭不闭合
    /// （拖动中与松手后都闭合，见 `draw_mask`）；现在它只表示"要不要走拖动中的预览补全"
    /// （`render_frame_now` 里的 `preview_cached`）。
    live: bool,
    /// 本次圈选的模式快照（`free` / `rect` / `ellipse`，闭集见 `settings::LASSO_MODES`）。
    ///
    /// 为什么在**起笔时**存快照而不是每帧读设置：圈到一半去设置页换模式，
    /// 已画了一半的形状会中途变形 —— 用户没法理解，也没法撤销。
    mode: &'static str,
    /// 起点（矩形/椭圆用）。`free` 模式下无意义。
    ///
    /// 矩形/椭圆只存「起点 + 当前点」两个点，形状在**画的时候**才展开（`shape_pts`）：
    /// 这样滚轮平移、松手补全、脏矩形全都复用现有通路，不必为形状另建一套坐标。
    anchor: (i32, i32),
}

static STROKE: Mutex<Stroke> = Mutex::new(Stroke {
    pts: Vec::new(),
    scroll: (0, 0),
    live: false,
    mode: "free",
    anchor: (0, 0),
});

fn stroke() -> std::sync::MutexGuard<'static, Stroke> {
    STROKE.lock().unwrap_or_else(|p| p.into_inner())
}

static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
/// 覆盖层当前可见。渲染线程靠它挡住"hide 之后还在途的那一帧"。
static OVERLAY_VISIBLE: AtomicBool = AtomicBool::new(false);
/// 输入版本号：渲染线程据此去重（点不再增长后彻底停画）。
static FRAME_SEQ: AtomicU64 = AtomicU64::new(0);
static RENDER_TID: AtomicU32 = AtomicU32::new(0);
/// 已有一条 tick 在途（多次 move 合并成一条线程消息）。
static RENDER_POSTED: AtomicBool = AtomicBool::new(false);

// ── 帧统计（可判读，不作 CI 门禁）──
// 绝对耗时断言在负载不同的机器上会因错误的原因变红，所以这里只记账、由人判读。
static FRAME_US: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static FRAME_FULL_N: AtomicU64 = AtomicU64::new(0);
static FRAME_INC_N: AtomicU64 = AtomicU64::new(0);
static FRAME_ULW_FAIL: AtomicU64 = AtomicU64::new(0);
static FRAME_DAMAGE: AtomicU64 = AtomicU64::new(0);

fn record_frame(us: u32, full: bool, damage: i64, ulw_ok: bool) {
    if let Ok(mut v) = FRAME_US.lock() {
        if v.len() < 4096 {
            v.push(us);
        }
    }
    if full {
        FRAME_FULL_N.fetch_add(1, Ordering::Relaxed);
    } else {
        FRAME_INC_N.fetch_add(1, Ordering::Relaxed);
    }
    FRAME_DAMAGE.fetch_add(damage.max(0) as u64, Ordering::Relaxed);
    if !ulw_ok {
        FRAME_ULW_FAIL.fetch_add(1, Ordering::Relaxed);
    }
}

/// 打一行会话帧统计并清零。口径：`p99 < 8ms` 算达标；`full` 帧应 ≈ 2。
pub fn log_frame_stats() {
    let mut v = match FRAME_US.lock() {
        Ok(mut g) => std::mem::take(&mut *g),
        Err(p) => std::mem::take(&mut *p.into_inner()),
    };
    if v.is_empty() {
        return;
    }
    v.sort_unstable();
    let n = v.len();
    let p = |q: f64| -> f64 {
        let i = ((q * (n as f64 - 1.0)).round() as usize).min(n - 1);
        v[i] as f64 / 1000.0
    };
    let inc = FRAME_INC_N.swap(0, Ordering::Relaxed);
    let full = FRAME_FULL_N.swap(0, Ordering::Relaxed);
    let fail = FRAME_ULW_FAIL.swap(0, Ordering::Relaxed);
    let dmg = FRAME_DAMAGE.swap(0, Ordering::Relaxed);
    let avg_dmg_mp = if n == 0 { 0.0 } else { dmg as f64 / n as f64 / 1_000_000.0 };
    log(&format!(
        "[OVERLAY] 会话帧统计 frames={n} p50={:.1}ms p99={:.1}ms max={:.1}ms full={full} inc={inc} 脏面积均值={:.2}MP ulw_fail={fail}",
        p(0.5),
        p(0.99),
        *v.last().unwrap_or(&0) as f64 / 1000.0,
        avg_dmg_mp
    ));
}

/// 渲染线程唤醒消息（与既有 0x8001–0x8003 同段，避开系统消息）。
const WM_RENDER_TICK: u32 = 0x8101;
/// 回退开关（默认全关）。只在启动时读一次环境变量，不进热路径。
pub struct OverlayFlags {
    /// 关脏矩形：每帧整面重画（用来隔离"是脏矩形算错还是别的问题"）
    pub full_redraw: bool,
    /// 关渲染线程：回到"钩子里同步渲染"（= 改造前行为，仅应急）
    pub sync_render: bool,
}

static FLAGS: std::sync::OnceLock<OverlayFlags> = std::sync::OnceLock::new();

fn flags() -> &'static OverlayFlags {
    FLAGS.get_or_init(|| OverlayFlags {
        full_redraw: std::env::var("KMP_OVERLAY_FULL_REDRAW").ok().as_deref() == Some("1"),
        sync_render: std::env::var("KMP_OVERLAY_SYNC_RENDER").ok().as_deref() == Some("1"),
    })
}

/// 帧间隔下限（≤60fps 上限）。这是**上限**不是承诺：125Hz 鼠标下实际约 42fps，
/// 已远高于"跟手"所需的 30fps，且每帧成本降了一个数量级。
const FRAME_MIN_MS: u64 = 16;

// ─────────────────────────────────────────────────────────────
// 全局标志
// ─────────────────────────────────────────────────────────────

static ARMED: AtomicBool = AtomicBool::new(false);
static SELECT_ONCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CANCELLED_REQUEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
// A queued mouse-up or slow screenshot must not complete after Esc or a new selection.
static GENERATION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn generation() -> usize {
    GENERATION.load(Ordering::SeqCst)
}
static HOOKS_READY: AtomicBool = AtomicBool::new(false);

pub fn can_select_once(request: u64) -> bool {
    let main = *APP_HWND.lock().unwrap_or_else(|p| p.into_inner());
    let foreground = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    request != 0 && !foreground.is_null() && Some(foreground as isize) == main
        && CANCELLED_REQUEST.load(Ordering::SeqCst) != request
        && HOOKS_READY.load(Ordering::SeqCst) && OVERLAY_HWND.load(Ordering::Acquire) != 0
        && FORCE_DISARM_REQ.load(Ordering::SeqCst) == 0
}

pub fn select_once(request: u64) {
    SELECT_ONCE.store(request, Ordering::SeqCst);
    set_armed(true);
    if CANCELLED_REQUEST.load(Ordering::SeqCst) == request {
        disarm_reason("toolbar_cancel");
    }
}

pub fn cancel_selection(request: u64) {
    CANCELLED_REQUEST.store(request, Ordering::SeqCst);
    if request != 0 && selection_id() == request && is_armed() {
        disarm_reason("toolbar_cancel");
    }
}

pub fn selection_id() -> u64 {
    SELECT_ONCE.load(Ordering::SeqCst)
}

pub fn selecting_once() -> bool {
    selection_id() != 0
}
static CAPTURING: AtomicBool = AtomicBool::new(false);
static ESC_CANCEL: AtomicU8 = AtomicU8::new(0);
static CAPTURE_THREAD_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// ── P0-1：球交互状态机（由全局鼠标钩子驱动，不依赖 WebView pointer 事件）──
/// 球拖动进行中（钩子 LBUTTONDOWN 落在球矩形内置 true；全局 LBUTTONUP 置 false）。
static BALL_DRAGGING: AtomicBool = AtomicBool::new(false);
/// 球悬停中（钩子 MOUSEMOVE 落在球矩形内；常驻，非 armed 也工作）。
static BALL_HOVERING: AtomicBool = AtomicBool::new(false);
/// 球按下起点（钩子 LBUTTONDOWN 记录；用于区分 点击/拖动）。
static BALL_DOWN_START: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);

pub fn is_ball_dragging() -> bool {
    BALL_DRAGGING.load(Ordering::SeqCst)
}

pub fn is_ball_hovering() -> bool {
    BALL_HOVERING.load(Ordering::SeqCst)
}

// 自定义线程消息 ID（用于唤醒 GetMessageW）
const WM_CANCEL_CAPTURE: u32 = 0x8001;
/// 全局强制复位（跨线程 → capture 线程执行 thread-local 复位）
const WM_FORCE_DISARM: u32 = 0x8002;
/// 松开快捷键收尾（未起笔=单击自动扩展；已起笔=按点集自动补全）
const WM_FINISH_LASSO: u32 = 0x8003;
/// 强制复位恳求标志（hold 到 capture 线程执行落地）
static FORCE_DISARM_REQ: AtomicU8 = AtomicU8::new(0);

// ── T02-OBS：本次圈选会话（贯穿 arm→disarm）──
static SESSION_ID: Mutex<Option<String>> = Mutex::new(None);
static ARM_TS_MS: Mutex<Option<i64>> = Mutex::new(None);

/// 开启新会话（arm 时调用）：返回本次唯一 session id，并记录 arm 时刻（供 release.took_ms）。
pub fn begin_session() -> String {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let id = format!("lasso-{}", chrono::Local::now().timestamp_millis());
    *SESSION_ID.lock().unwrap_or_else(|p| p.into_inner()) = Some(id.clone());
    *ARM_TS_MS.lock().unwrap_or_else(|p| p.into_inner()) = Some(chrono::Local::now().timestamp_millis());
    id
}

/// 当前会话 id（无会话返回 None）。
pub fn current_session() -> Option<String> {
    SESSION_ID.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// arm → 现在的耗时 ms（用于 release 打点）。
fn took_ms() -> i64 {
    let arm = *ARM_TS_MS.lock().unwrap_or_else(|p| p.into_inner());
    match arm {
        Some(t) => chrono::Local::now().timestamp_millis() - t,
        None => 0,
    }
}

/// T03：悬浮球窗口矩形（虚拟屏坐标；由球窗口移动事件刷新）。
/// 圈选 armed 期间点击球 → 不误触起笔、不采点、放行给球正常响应。
static BALL_RECT: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);

/// 更新悬浮球矩形（球 moved 时调用；None=未知）。
pub fn set_ball_rect(rect: Option<(i32, i32, i32, i32)>) {
    *BALL_RECT.lock().unwrap_or_else(|p| p.into_inner()) = rect;
}

/// 球窗口的 HWND（main.rs 在 t03 初始化时注入）。
///
/// ⚠ 为什么必须靠它取**实时**矩形（2026-09-22 实机实测）：
///   球窗口的真实尺寸是 **136×64**（`GetWindowRect` 实测），而 `tauri.conf.json` 写的是 56×56
///   —— Windows 按自身的最小跟踪尺寸把它放大了。而 `BALL_RECT` 一直按**硬编码的 56** 参与命中判定，
///   于是点在球的右半边/边缘会被判成「球外」。
///   实测日志：`近失 pt=(1764,237) rect=Some((1680,186,56,56))` —— 按真宽 136 算
///   （覆盖 1680..1816）那个点**明明在窗口内**。这就是 master 报的「点球没反应」。
///   改成向系统实时查询后，「缓存与真实不一致」这一类 bug 从根上消失。
static BALL_HWND: Mutex<Option<isize>> = Mutex::new(None);

/// 注入球窗口句柄（None = 未知，退回缓存矩形）。
pub fn set_ball_hwnd(hwnd: Option<isize>) {
    *BALL_HWND.lock().unwrap_or_else(|p| p.into_inner()) = hwnd;
}

/// 球窗口**实时**矩形（物理像素）。`GetWindowRect` 在本进程的 DPI 感知下
/// 返回物理坐标，与 `MSLLHOOKSTRUCT.pt`（同样物理）同口径，可直接比较。
fn live_ball_rect() -> Option<(i32, i32, i32, i32)> {
    let hwnd = (*BALL_HWND.lock().unwrap_or_else(|p| p.into_inner()))?;
    let mut r: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd as *mut core::ffi::c_void, &mut r) } != 0 {
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    } else {
        None
    }
}

/// 球矩形：**优先实时问系统**，取不到才退回缓存（缓存可能过期或尺寸不对）。
fn ball_rect_now() -> Option<(i32, i32, i32, i32)> {
    live_ball_rect().or_else(|| *BALL_RECT.lock().unwrap_or_else(|p| p.into_inner()))
}

fn in_ball_rect(x: i32, y: i32) -> bool {
    match ball_rect_now() {
        Some((bx, by, bw, bh)) => x >= bx && x <= bx + bw && y >= by && y <= by + bh,
        None => false,
    }
}

/// 点是否落在球矩形**附近**（外扩 48px）。仅用于诊断日志，不参与任何行为判定。
fn near_ball_rect(x: i32, y: i32) -> bool {
    const SLOP: i32 = 48;
    match ball_rect_now() {
        Some((bx, by, bw, bh)) => {
            x >= bx - SLOP && x <= bx + bw + SLOP && y >= by - SLOP && y <= by + bh + SLOP
        }
        None => false,
    }
}

// ─────────────────────────────────────────────────────────────
// ★ 2026-11-18 · B 步第二轮：松手那一刻的「这块像素上显示的是不是我们」判定
// ─────────────────────────────────────────────────────────────

/// 主窗（书页）的 HWND。由 `lib.rs` 的窗口移动/初始化路径注入。
///
/// ⚠ 为什么要在 Rust 侧判、而不是让界面自己调 `isFocused()` 问：
///   真机日志（2026-11-18 20:22）—— `45.998` 通知发出，`46.026` 判读浮窗
///   `kmp-panel` 就 `set_focus()` 抢走了焦点。等界面跑起来再问「谁在前台」，
///   答案永远是浮窗 ⇒ 每一次正常圈选都被判成「不是书」而丢掉。
///   **判定必须发生在抢焦点之前**，而那个时刻只有这一侧够得着。
static APP_HWND: Mutex<Option<isize>> = Mutex::new(None);

/// 注入主窗句柄（None = 未知）。
pub fn set_app_hwnd(hwnd: Option<isize>) {
    *APP_HWND.lock().unwrap_or_else(|p| p.into_inner()) = hwnd;
}

/// 句柄 `h` 是否属于本进程。
///
/// ⚠ 为什么用"进程是否相同"而不是"句柄是否相等"：
///   主窗句柄可能因为重建窗口而变化（缓存过期就会误判）。而"这一点上的窗口是不是
///   我们自己的程序"这个问题，本质上是**进程归属**问题 —— 我们程序的所有窗口
///   （主窗、判读浮窗、悬浮球、悬浮菜单）都属于本进程。
///   实际安全性由调用方保证：浮窗/球都在**屏幕别处**，圈内取样点几乎不可能落在
///   它们上面；而且它们的窗口属性是 `WS_EX_TOOLWINDOW` / 置顶小窗，不覆盖书页正文。
#[cfg(windows)]
fn hwnd_belongs_to_us(h: isize) -> bool {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetWindowThreadProcessId, GA_ROOT};

    if h == 0 {
        return false;
    }
    unsafe {
        // ⚠ 必须先把句柄「升到根窗口」再比进程。
        //
        //   `WindowFromPoint` 返回的是**最里层的子窗口**：落在书页正文上时，它给的是
        //   WebView2 的内容子窗（类名 `C`），而那个子窗属于 **msedgewebview2.exe**
        //   这个渲染进程，不是我们自己的进程 —— 直接比 pid 会得到"不是我们的窗口"，
        //   于是每一次正常的圈选都会被判成「圈在别人窗口上」。
        //   （2026-11-18 真机实测：取样点 (838,486) 的叶子窗 pid=13116=msedgewebview2，
        //     根窗口 hwnd=4132132 pid=19208=本程序。）
        //
        //   `GA_ROOT` 升到顶层窗口后，pid 才是我们自己的；嵌在里面的子窗不论属于哪个
        //   辅助进程，只要它在我们的顶层窗口里，就属于这本书。
        let root = GetAncestor(h as *mut core::ffi::c_void, GA_ROOT) as isize;
        let target = if root != 0 { root } else { h };
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(target as *mut core::ffi::c_void, &mut pid);
        if pid == 0 {
            return false;
        }
        pid == GetCurrentProcessId()
    }
}

#[cfg(not(windows))]
fn hwnd_belongs_to_us(_h: isize) -> bool {
    false
}

/// 圈内取样点：在补全后的闭合轮廓**内部**取 `want` 个点（3～5），尽量散开。
///
/// 做法：把 bbox 按 3×3 划成九宫格，每格中心试一次"是否落在多边形内"，
/// 落在里面就收下 —— 最多 9 个候选，取前 `want` 个。
/// ⚠ 只取**格中心**而不是随机点：同一圈选每次取样点必须一致（可复现才好查）。
#[cfg(windows)]
fn sample_points_inside(poly: &[(i32, i32)], want: u32) -> Vec<(i32, i32)> {
    let want = want.clamp(1, 9) as usize;
    let Some((bx, by, bw, bh)) = crate::lasso::bbox_of(poly) else {
        return Vec::new();
    };
    if bw <= 0 || bh <= 0 {
        return Vec::new();
    }
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(9);
    for row in 0..3 {
        for col in 0..3 {
            let px = bx as f64 + bw as f64 * (col as f64 + 0.5) / 3.0;
            let py = by as f64 + bh as f64 * (row as f64 + 0.5) / 3.0;
            if crate::lasso::point_in_polygon_nonzero(px, py, poly) {
                out.push((px.round() as i32, py.round() as i32));
            }
        }
    }
    out.truncate(want);
    out
}

#[cfg(not(windows))]
fn sample_points_inside(_poly: &[(i32, i32)], _want: u32) -> Vec<(i32, i32)> {
    Vec::new()
}

/// 松手那一刻做判定：① 最前面的顶层窗口是不是我们；② 圈内取 3～5 点各问"这点上是谁"。
///
/// ⚠ 调用时机就是**松手那一瞬**（`finish_stroke` 一进来就调），必须在
///   `hide_overlay()` / 截图 / 判读之前 —— 那些都会花时间，越晚越不可信。
///
/// ⚠ 只取值、不判断"要不要落"：结论原样递给界面，由界面那一个执行点决定。
///   本函数唯一的"判断"是把 `unknown` 填上（取不到结果的点），
///   因为它是**事实**（这一点问不出答案），不是策略。
#[cfg(windows)]
fn probe_verdict(poly: &[(i32, i32)]) -> crate::trace_bridge::TraceVerdict {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, WindowFromPoint,
    };

    let Some(app_hwnd) = *APP_HWND.lock().unwrap_or_else(|p| p.into_inner()) else {
        log("[TRACE] 判定跳过：主窗句柄未知（界面还没注入）");
        return crate::trace_bridge::TraceVerdict::unavailable();
    };

    let fg = unsafe { GetForegroundWindow() } as isize;
    let app_foreground = app_hwnd != 0 && fg == app_hwnd;

    let picks = sample_points_inside(poly, 5);
    let mut hits: u32 = 0;
    let mut unknown: Option<(i32, i32)> = None;
    for (px, py) in &picks {
        let pt = POINT { x: *px, y: *py };
        let h = unsafe { WindowFromPoint(pt) } as isize;
        if h == 0 {
            // 问不出结果（点落在窗口缝隙/桌面某处）⇒ 记为 unknown，界面按"不落"处理。
            if unknown.is_none() {
                unknown = Some((*px, *py));
            }
            continue;
        }
        if hwnd_belongs_to_us(h) {
            hits += 1;
        }
    }

    let v = crate::trace_bridge::TraceVerdict {
        app_foreground,
        samples: picks.len() as u32,
        hits,
        unknown,
        picks: picks.clone(),
    };
    log(&format!(
        "[TRACE] 松手判定：{} 取样点={:?}",
        v.summary(),
        picks
    ));
    v
}

#[cfg(not(windows))]
fn probe_verdict(_poly: &[(i32, i32)]) -> crate::trace_bridge::TraceVerdict {
    crate::trace_bridge::TraceVerdict::unavailable()
}


pub fn set_armed(v: bool) {
    ARMED.store(v, Ordering::SeqCst);
    log(&format!("[CAPTURE] armed={}", v));
}

pub fn is_armed() -> bool {
    ARMED.load(Ordering::SeqCst)
}

pub fn is_capturing() -> bool {
    CAPTURING.load(Ordering::SeqCst)
}

// ── 全局强制复位（P0 事故根治，唯一收敛出口）──

/// 全局强制复位：所有退出/取消/异常/超时/进程退出路径都必须走这里（原因默认 external）。
/// 幂等，可重复调用：跨线程部分（armed/key_block/capturing 全局标志）立即落地；
/// thread-local 部分（覆盖层/笔画）由 capture 线程消费 WM_FORCE_DISARM 落地。
pub fn force_disarm() {
    disarm_reason("external");
}

/// 带原因的清场（ OBS：disarm 打点为核心取证项）。
pub fn disarm_reason(reason: &str) {
    let reset = GENERATION.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    SELECT_ONCE.store(0, Ordering::SeqCst);
    if let Some(sid) = current_session() {
        crate::obs::log_kv(&sid, "disarm", &[("reason", reason)]);
    }
    log_frame_stats();
 // SESSION_ID/ARM_TS 保留到下一次 begin_session 覆盖（不置 None）——
    // 判读线程（Done 后异步跑）晚于 disarm，需要同一 session 做 judge/persist 归因。
    // 跨线程即时生效的全局复位
    crate::lasso::set_key_block(false);
    crate::hotkey::set_armed(false);
    ARMED.store(false, Ordering::SeqCst);
    CAPTURING.store(false, Ordering::SeqCst);
    ESC_CANCEL.store(0, Ordering::SeqCst);
    FORCE_DISARM_REQ.store(1, Ordering::SeqCst);
    // 唤醒 capture 线程执行 thread-local 复位
    let tid = CAPTURE_THREAD_ID.load(Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            PostThreadMessageW(tid, WM_FORCE_DISARM, reset, 0);
        }
    }
    log(&format!("[CAPTURE] force_disarm({}): armed/key_block/capturing 已复位", reason));
}

/// 松开快捷键 → 收尾（未起笔=单击自动扩展；已起笔=按当前点集自动补全）。由 hotkey 泵保证 ≤200ms。
pub fn finish_lasso_on_release() {
    let tid = CAPTURE_THREAD_ID.load(Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            PostThreadMessageW(tid, WM_FINISH_LASSO, generation(), 0);
        }
    } else {
        log("[CAPTURE] 松开快捷键：capture 线程未就绪，跳过收尾");
    }
}

/// capture 线程内的完整复位（覆盖层/笔画/状态机；只能在本线程调用）。
fn force_disarm_thread_local() {
    unsafe { hide_overlay(); }
    reset_capture_state();
    log("[CAPTURE] thread-local 复位完成（覆盖层已隐藏，笔画已清）");
}

fn reset_capture_state() {
    CAPTURING.store(false, Ordering::SeqCst);
    GESTURE_STATE.set(GestureState::Idle);
    {
        let mut s = stroke();
        s.pts.clear();
        s.scroll = (0, 0);
        s.live = false;
    }
    // 键盘屏蔽随笔画结束即解除（绝对可恢复；与 hotkey 泵解耦，不依赖其状态）
    crate::lasso::set_key_block(false);
    // 不清零 OVERLAY_HWND —— 覆盖层窗口常驻，只靠 ShowWindow 显隐
}

// ─────────────────────────────────────────────────────────────
// 捕捉线程入口
// ─────────────────────────────────────────────────────────────

pub fn start_capture() -> std::sync::mpsc::Receiver<CaptureEvent> {
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        // 存储当前线程 ID，供 hotkey 泵唤醒使用
        let thread_id = unsafe { GetCurrentThreadId() };
        CAPTURE_THREAD_ID.store(thread_id, Ordering::SeqCst);
        log(&format!("[CAPTURE] 捕捉线程已启动 tid={}", thread_id));

        EVENT_TX.set(Some(&tx as *const Sender<CaptureEvent>));

        unsafe {
            let overlay = create_overlay_window();
            OVERLAY_HWND.store(overlay as isize, Ordering::Release);
            log(&format!("[CAPTURE] 覆盖层已创建 hwnd={}", overlay as isize));
            // 渲染线程必须在钩子之前起：钩子回调只投消息，真正的绘制全在这里
            let renderer = spawn_render_thread();

            let hook = SetWindowsHookExW(
                0x000E, // WH_MOUSE_LL
                Some(mouse_hook_proc),
                std::ptr::null_mut(),
                0,
            );
            if hook.is_null() {
                log(&format!("[ERROR] SetWindowsHookExW: {}", GetLastError()));
                DestroyWindow(overlay as _);
                return;
            }
            log("[CAPTURE] 鼠标钩子已安装");

 // 键盘 LL 钩子（屏蔽除 ESC 外一切按键；仅在笔画进行中激活，随时可恢复）
            let kbd_hook = SetWindowsHookExW(
                0x000D, // WH_KEYBOARD_LL
                Some(crate::lasso::keyboard_hook_proc),
                std::ptr::null_mut(),
                0,
            );
            if kbd_hook.is_null() {
                log(&format!("[ERROR] 键盘钩子安装失败: {}（输入屏蔽禁用，不影响圈选）", GetLastError()));
            } else {
                log("[CAPTURE] 键盘钩子已安装（笔画进行中屏蔽，ESC 放行）");
            }

            HOOKS_READY.store(!kbd_hook.is_null(), Ordering::SeqCst);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                match msg.message {
                    WM_FORCE_DISARM => {
                        FORCE_DISARM_REQ.store(0, Ordering::SeqCst);
                        if generation() != msg.wParam { continue; }
                        log("[CAPTURE] 强制复位消息（thread-local 落地）");
                        force_disarm_thread_local();
                        send_event(CaptureEvent::Cancel);
                    }
                    WM_FINISH_LASSO => {
                        let once = msg.lParam == 1;
                        if is_armed() && msg.wParam == generation() && once == selecting_once() {
                            log("[CAPTURE] 松开快捷键 → 收尾");
                            unsafe { handle_hotkey_release(msg.wParam, once); }
                        }
                    }
                    _ => {
                        // Esc / 取消消息：完全退出（取消笔画 + 解 armed + 解键盘屏蔽 + 隐藏覆盖层）
                        if msg.message == WM_CANCEL_CAPTURE || ESC_CANCEL.load(Ordering::SeqCst) != 0 {
                            ESC_CANCEL.store(0, Ordering::SeqCst);
                            if is_armed() || is_capturing() {
                                log("[CAPTURE] Esc → 完全退出（取消+解armed+解屏蔽+隐层）");
                                force_disarm_thread_local();
                                send_event(CaptureEvent::Cancel);
                            }
                        } else {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }

 // /七十七：进程退出路径补一次完整复位 + OBS disarm(process_exit)
            if current_session().is_some() {
                disarm_reason("process_exit");
            }
            force_disarm_thread_local();
            HOOKS_READY.store(false, Ordering::SeqCst);
            UnhookWindowsHookEx(hook);
            if !kbd_hook.is_null() {
                UnhookWindowsHookEx(kbd_hook);
                crate::lasso::set_key_block(false);
            }
            // 先停渲染线程再销毁窗口：否则它可能对已销毁的 HWND 调 UpdateLayeredWindow
            let rtid = RENDER_TID.load(Ordering::Acquire);
            if rtid != 0 {
                PostThreadMessageW(rtid, WM_QUIT, 0, 0);
            }
            let _ = renderer.join();
            if overlay != 0 {
                DestroyWindow(overlay as _);
            }
            log("[CAPTURE] 捕捉线程退出");
        }
    });

    rx
}

// ─────────────────────────────────────────────────────────────
// 截图转 PNG
// ─────────────────────────────────────────────────────────────

/// 截图指定区域并保存为 PNG
/// 返回文件路径
/// 截一块屏幕并存成 PNG。`poly` 为本次圈选的**屏幕坐标**点列（用于把痕迹烘进图里）；
/// 传 `None` 或点数 < 3 则存干净裁剪。
fn capture_region_to_png(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    poly: Option<&[(i32, i32)]>,
) -> Result<String, String> {
    unsafe {
        // 获取屏幕 DC
        let hdc_screen = GetDC(std::ptr::null_mut());
        if hdc_screen.is_null() {
            return Err("GetDC 失败".to_string());
        }

        // 创建兼容 DC
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_null() {
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err("CreateCompatibleDC 失败".to_string());
        }

        // 创建兼容位图
        let hbitmap = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbitmap.is_null() {
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err("CreateCompatibleBitmap 失败".to_string());
        }

        // 选入 DC
        // Q-08（第 1 轮评审）：返回值必须校验 —— 失败时返回 NULL 或 HGDI_ERROR(-1)，
        //   而旧代码把 `-1` 当句柄存着，后面 `SelectObject(hdc_mem, -1)` 恢复失败，
        //   得到的是一个**状态不明**的 DC，截图内容会静默错位。
        let old_obj = SelectObject(hdc_mem, hbitmap);
        if old_obj.is_null() || old_obj as isize == -1 {
            DeleteObject(hbitmap);
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err(format!("SelectObject 失败：{}", GetLastError()));
        }

        // BitBlt 截图
        let result = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, x, y, SRCCOPY);

        // 恢复
        SelectObject(hdc_mem, old_obj);

        if result == 0 {
            DeleteObject(hbitmap);
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err("BitBlt 失败".to_string());
        }

        // 读取像素数据
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // 自上而下
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;

        // Q-08（第 1 轮评审）：`w * h * 4` 原来是 **i32 乘法**，极端尺寸先溢出再转 usize，
        //   结果是分配一块小得多的缓冲区，随后 `GetDIBits` 按真实尺寸往里写 ⇒ **堆越界**。
        //   用 checked_mul 在**分配之前**挡住，并把非法尺寸说清楚。
        let buf_size: usize = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| format!("截图区域尺寸越界：{w}×{h}"))?;
        let mut buf: Vec<u8> = vec![0; buf_size];

        let lines = GetDIBits(
            hdc_mem,
            hbitmap,
            0,
            h as u32,
            buf.as_mut_ptr() as *mut _,
            &mut bi,
            DIB_RGB_COLORS,
        );

        DeleteObject(hbitmap);
        DeleteDC(hdc_mem);
        ReleaseDC(std::ptr::null_mut(), hdc_screen);

        if lines == 0 {
            return Err("GetDIBits 失败".to_string());
        }

        // ── 圈选痕迹烘焙 ──
        // 为什么不靠"截图时别隐藏遮罩"：`SRCCOPY` 的 BitBlt 根本不收录分层窗口
        // （Raymond Chen：分层窗口的像素是在最后一刻被合成的，要抓必须传 CAPTUREBLT）。
        // 所以痕迹只能显式合成进这张位图。
        // 先强制不透明：半透明只能靠"混合"，真 alpha 会让卡片里出现透明格。
        for pixel in buf.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        if let Some(pts) = poly {
            bake_lasso_mark(&mut buf, w as usize, h as usize, pts, (x, y));
        }

        // 转换为 image::RgbaImage
        // BGRA -> RGBA
        for pixel in buf.chunks_exact_mut(4) {
            pixel.swap(0, 2); // B <-> R
        }

        let img = image::RgbaImage::from_raw(w as u32, h as u32, buf)
            .ok_or_else(|| "图像创建失败".to_string())?;

 // 生成文件路径（路径收敛——走 kmp_dirs 截图目录）
        let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
        let filename = format!("capture_{}.png", timestamp);
        let path = crate::kmp_dirs::screenshots_dir();

        // 创建目录
        std::fs::create_dir_all(&path).map_err(|e| format!("创建目录失败: {}", e))?;

        let file_path = path.join(&filename);
        img.save(&file_path).map_err(|e| format!("保存 PNG 失败: {}", e))?;

        log(&format!("[CAPTURE] 截图已保存: {}", file_path.display()));
        // 第 24 轮 · 批4③：随手做一次限额自清理（每 N 次才真扫目录，见函数说明）。
        prune_captures_if_due();
        Ok(file_path.to_string_lossy().to_string())
    }
}

// ─────────────────────────────────────────────────────────────
// captures 保留策略（第 24 轮 · 批4③）
// ─────────────────────────────────────────────────────────────

/// captures 目录的**总量上限**。超过就按修改时间从最旧开始删。
///
/// 为什么需要：实测 808 个 PNG / 76.3 MB（最早 09-11，最新当天），**无任何清理逻辑** ——
/// 而同一张图在 `selection.screenshot` 里还有一份 BLOB 副本 ⇒ 同一份数据占两份空间。
/// 300 MiB 约等于当前用量的 4 倍，正常使用几年都摸不到，只兜底「无限增长」这种情况。
pub const CAPTURES_MAX_BYTES: u64 = 300 * 1024 * 1024;

/// **保底条数**：无论多大都不删到少于这个数。
///
/// 为什么要有：上限是可配的，若被设成比单张图还小，没有保底就会把目录清空
/// （那时最近一次判读的截图会当场被自己删掉）。有了保底，最坏情况也只是不清理。
pub const CAPTURES_MIN_KEEP: usize = 50;

/// 每保存多少次截图才真扫一次目录。目录扫描要对每个文件 `stat`，808 个文件约几毫秒 ——
/// 单次可接受，但没必要每次判读都做。
const PRUNE_EVERY: usize = 20;

static CAPTURE_WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 到点才真的跑一次 [`prune_captures`]（由截图保存路径调用）。
fn prune_captures_if_due() {
    let n = CAPTURE_WRITES.fetch_add(1, Ordering::SeqCst) + 1;
    if n % PRUNE_EVERY != 0 {
        return;
    }
    match prune_captures() {
        Ok((removed, freed)) if removed > 0 => log(&format!(
            "[CAPTURE] 目录限额清理：删除 {removed} 个旧截图，释放 {} KiB",
            freed / 1024
        )),
        Ok(_) => {}
        // 清理失败**绝不影响截图本身**（截图已经保存成功了）—— 只记一行，不返回错误。
        Err(e) => log(&format!("[CAPTURE] 目录限额清理失败（忽略，不影响本次截图）: {e}")),
    }
}

/// 按 [`CAPTURES_MAX_BYTES`] 清理最旧的截图，返回 `(删除个数, 释放字节)`。
///
/// ⚠ 只删 `capture_*.png`（本模块自己的产物），**不碰目录里任何别的文件** ——
/// 用户可能往这个目录里放过东西（虽然不该），一律不动。
/// 被 `selection.screenshot_path` 引用的**文件名**集合（第 25 轮 · 步1）。
///
/// **为什么必须有它**：步2 回填路径、步3 清掉 BLOB 之后，被引用的那个 png 就是那张图的
/// **唯一副本**。保留策略若照旧「按最旧优先删」，就会把唯一副本删掉 —— 而且是**静默**的。
///
/// ⚠ `screenshot_path` 是 V12 才有的列，而未迁移的库里没有它 ⇒ `prepare` 会失败，
///   这时返回**空集**（= 谁都不保护）而不是报错。空集是不安全的默认值，
///   所以调用方（`prune_captures`）必须等到真的能读到路径才敢清 —— 见那里的注释。
fn referenced_shot_names() -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let Some(db) = crate::db::global() else {
        return out;
    };
    let conn = db.conn.lock();
    let Ok(mut stmt) = conn.prepare("SELECT screenshot_path FROM selection WHERE screenshot_path <> ''")
    else {
        return out; // 未迁移（无该列）⇒ 空集
    };
    if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
        for p in rows.flatten() {
            if let Some(n) = std::path::Path::new(&p).file_name() {
                out.insert(n.to_string_lossy().into_owned());
            }
        }
    }
    out
}

pub fn prune_captures() -> Result<(usize, u64), String> {
    let dir = crate::kmp_dirs::screenshots_dir();
    let rd = match std::fs::read_dir(&dir) {
        Ok(r) => r,
        Err(_) => return Ok((0, 0)), // 目录还不存在 = 没什么可清
    };
    let mut items: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    // ⚠ 受保护的文件**仍计入 total**（目录大小要诚实，否则「超限」判断失真），
    //   只是**不进删除候选**。若全部候选都被保护，结果就是「这次不清理」——
    //   这是正确的保守行为。
    let protected = referenced_shot_names();
    let mut protected_n: usize = 0;
    let mut protected_bytes: u64 = 0;
    let mut total: u64 = 0;
    for ent in rd.flatten() {
        let p = ent.path();
        let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if !name.starts_with("capture_") || !name.ends_with(".png") {
            continue; // 只认自己的产物
        }
        let Ok(meta) = ent.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let mtime = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        total += meta.len();
        if protected.contains(&name) {
            // ★ 这张图**正被某张卡引用**（步2 之后它就是唯一副本）⇒ 永不删。
            protected_n += 1;
            protected_bytes += meta.len();
            continue;
        }
        items.push((mtime, meta.len(), p));
    }
    if total <= CAPTURES_MAX_BYTES {
        return Ok((0, 0));
    }
    if protected_n > 0 {
        log(&format!(
            "[CAPTURE] 限额清理：跳过 {protected_n} 个**被卡片引用**的截图（{} KiB，当前唯一副本）",
            protected_bytes / 1024
        ));
    }
    // 最旧的先删
    items.sort_by_key(|(t, _, _)| *t);
    let mut removed = 0usize;
    let mut freed = 0u64;
    let mut left = items.len() + protected_n; // 受保护的同样算「剩余」，防止删过头
    for (_t, len, path) in items {
        if total <= CAPTURES_MAX_BYTES || left <= CAPTURES_MIN_KEEP {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            freed += len;
            removed += 1;
            left -= 1;
        }
    }
    Ok((removed, freed))
}

// ─────────────────────────────────────────────────────────────
// 鼠标钩子回调（点选采集 + 屏蔽 + 滚轮透传平移）
// ─────────────────────────────────────────────────────────────

unsafe extern "system" fn mouse_hook_proc(
    n_code: i32,
    w_param: usize,
    l_param: isize,
) -> isize {
 // ── P0-1：球交互状态机（常驻，不受 is_armed 门控，不依赖 WebView pointer 事件）──
    // 钩子在 capture 线程常驻安装（WH_MOUSE_LL），系统拖拽（startDragging 模态循环）期间
    // 该线程消息循环仍在派发 LL 钩子回调，故 LBUTTONDOWN/UP/MOUSEMOVE 全局可判定球状态。
    if n_code as u32 == HC_ACTION {
        let mouse = &*(l_param as *const windows_sys::Win32::UI::WindowsAndMessaging::MSLLHOOKSTRUCT);
        let msg = w_param as u32;
        match msg {
            WM_LBUTTONDOWN => {
                // 按下落在球矩形内 → 拖动开始（球要能拖动，故不拦截，仅记录状态）
                if in_ball_rect(mouse.pt.x, mouse.pt.y) {
                    *BALL_DOWN_START.lock().unwrap_or_else(|p| p.into_inner()) = Some((mouse.pt.x, mouse.pt.y));
                    // ⚠ 2026-09-22：BALL_DRAGGING 改为**无条件**置位。
                    //   原写法 `if !is_ball_dragging()` 是为了避免重复发 BallDrag，
                    //   但它的副作用是：上一次交互若把 dragging 卡在 true（例如系统拖拽模态循环
                    //   吞掉了某个 LBUTTONUP），本次按下就不会重新开一个判定周期，
                    //   而 UP 分支又要求 dragging==true 才判定 —— 结果**点击完全静默**。
                    //   置位是幂等的，多发一次 BallDrag(true) 无害。
                    let was = is_ball_dragging();
                    BALL_DRAGGING.store(true, Ordering::SeqCst);
                    if !was {
                        send_event(CaptureEvent::BallDrag(true));
                    }
                    log("[T03] 钩子：球按下（全局钩子，非前端事件）");
                } else if near_ball_rect(mouse.pt.x, mouse.pt.y) {
                    // 近失诊断：点在球**附近**（48px 内）却没命中缓存矩形。
                    // 这条日志是「BALL_RECT 过期（球被拖过而 Moved 没接住）」的直接证据 ——
                    // 没有它，那种情况下点击是**完全无声无息**的，无从判断。
                    let r = *BALL_RECT.lock().unwrap_or_else(|p| p.into_inner());
                    log(&format!(
                        "[T03] 钩子：点击落在球矩形外（近失）pt=({},{}) rect={:?} —— 若球确实在此处，说明 BALL_RECT 已过期",
                        mouse.pt.x, mouse.pt.y, r
                    ));
                }
            }
            // 全局松手（无论落在哪）→ 拖动结束；位移≤6px 且起点在球内 → 点击（展开面板）
            WM_LBUTTONUP => {
                if is_ball_dragging() {
                    BALL_DRAGGING.store(false, Ordering::SeqCst);
                    let start = BALL_DOWN_START.lock().unwrap_or_else(|p| p.into_inner()).take();
                    let dx = mouse.pt.x - start.map(|(x, _)| x).unwrap_or(mouse.pt.x);
                    let dy = mouse.pt.y - start.map(|(_, y)| y).unwrap_or(mouse.pt.y);
                    if dx * dx + dy * dy <= 36 /* 6px */ && start.is_some() {
                        // 点击：不 drag，仅展开/收起面板（前端 click 在系统拖拽后不可靠，改由钩子判定）
                        send_event(CaptureEvent::BallTap);
                        log("[T03] 钩子：球点击（位移≤6px）→ toggle 面板");
                    } else {
                        send_event(CaptureEvent::BallDrag(false));
                        log("[T03] 钩子：球拖动结束（全局 LBUTTONUP）");
                    }
                }
            }
            // 悬停：光标在球矩形内 → hover=true（常驻；非 armed 也必须工作）
            WM_MOUSEMOVE => {
                let h = in_ball_rect(mouse.pt.x, mouse.pt.y);
                if h != is_ball_hovering() {
                    BALL_HOVERING.store(h, Ordering::SeqCst);
                    send_event(CaptureEvent::BallHover(h));
                }
            }
            _ => {}
        }
    }
    if n_code as u32 == HC_ACTION && is_armed() {
        let mouse = &*(l_param as *const windows_sys::Win32::UI::WindowsAndMessaging::MSLLHOOKSTRUCT);
        let msg = w_param as u32;
        match msg {
 // 屏蔽候选：仅按钮事件（P0-2：起笔的 LBUTTONDOWN 已被吞，
            // 故按钮透传无副作用；MOUSEMOVE 必须透传，否则系统不更新光标 → 用户画不了）。
            WM_LBUTTONDOWN | WM_LBUTTONUP
            | 0x0204 /*WM_RBUTTONDOWN*/ | 0x0205 /*WM_RBUTTONUP*/
            | 0x0207 /*WM_MBUTTONDOWN*/ | 0x0208 /*WM_MBUTTONUP*/ => {
 // T03：armed 期间点击悬浮球 → 不误触起笔（球要能正常点击展开），直接放行
                if !is_capturing() && in_ball_rect(mouse.pt.x, mouse.pt.y) {
                    log(&format!(
                        "[LASSO] 光标在悬浮球内 ({},{})，放行不采点（T03）",
                        mouse.pt.x, mouse.pt.y
                    ));
                    return CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param);
                }
                handle_mouse_event(msg, mouse.pt.x, mouse.pt.y, mouse.time);
                return if is_capturing() {
                    1 // 起笔后：吞按钮，防误触
                } else {
                    CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
                };
            }
 // P0-2：MOUSEMOVE 一律透传（系统正常移动光标），钩子仅读取坐标采点。
            WM_MOUSEMOVE => {
                if is_armed() {
                    handle_mouse_event(msg, mouse.pt.x, mouse.pt.y, mouse.time);
                }
                return CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param);
            }
            // 放行：滚轮透传（页面继续滚动）+ 笔画随内容平移（滚动不暂停）
            0x020A /*WM_MOUSEWHEEL*/ | 0x020E /*WM_MOUSEHWHEEL*/ => {
 // P0-1：WH_MOUSE_LL 的 l_param 指向 MSLLHOOKSTRUCT，
                // 滚动增量在其 mouseData 的【高 16 位】；w_param 只是消息 ID（0x020A>>16≡0 ⚠旧代码错误源）。
                let delta = crate::lasso::wheel_delta_from_mouse_data(mouse.mouseData);
                handle_wheel(msg, delta);
                return CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param);
            }
            _ => {
                return CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param);
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
}

/// 滚轮事件：透传之外，把滚动量折算为物理像素、累计到当前笔画的平移量（滚动不暂停语义）。
/// 行高/每格行数为估算（WHEEL_LINES×LINE_H），非精确测量——回执中如实声明。
fn handle_wheel(msg: u32, delta: i32) {
    if !is_capturing() {
        return;
    }
    let px = crate::lasso::wheel_notch_pixels(delta);
    let (ndx, ndy) = {
        let mut s = stroke();
        let (dx, dy) = s.scroll;
        let n = if msg == 0x020E /*WM_MOUSEHWHEEL*/ {
            (dx - px as i64, dy) // 水平滚轮：内容左移 → 笔画左移
        } else {
            (dx, dy + px as i64) // 垂直滚轮：向上滚 → 内容下移 → 笔画下移
        };
        s.scroll = n;
        n
    };
    // ⚠ 钩子里只投消息，绝不同步渲染（见 request_render 的说明）
    request_render();
    // T02-OBS：wheel 打点（原始 delta / 折算像素 / 累计平移）
    if let Some(sid) = crate::capture::current_session() {
        crate::obs::log_kv(
            &sid,
            "wheel",
            &[
                ("delta", &delta.to_string()),
                ("px", &px.to_string()),
                ("dx", &ndx.to_string()),
                ("dy", &ndy.to_string()),
            ],
        );
    }
    log(&format!("[LASSO] wheel delta={} px={} 累计平移=({},{})（滚动不暂停）", delta, px, ndx, ndy));
}

// ─────────────────────────────────────────────────────────────
// 手势状态机（自由笔画）
// ─────────────────────────────────────────────────────────────

fn handle_mouse_event(msg: u32, x: i32, y: i32, _time_ms: u32) {
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                // 全局互斥：笔画进行中，第二次按下（换位置/第二层）一律忽略
                if !is_capturing() {
                    CAPTURING.store(true, Ordering::SeqCst);
                    GESTURE_STATE.set(GestureState::Pressed);
                    START_PT.set((x, y));
                    {
                        let mut s = stroke();
                        s.pts.clear();
                        s.pts.push((x, y));
                        s.scroll = (0, 0);
                        s.live = true;
 // 模式在**起笔时**读一次并快照（见 Stroke::mode 的说明）。
                        s.mode = crate::settings::lasso_mode_from(&crate::settings::lasso_mode());
                        s.anchor = (x, y);
                    }
                    // 笔画进行中屏蔽键盘（除 ESC 外，含 Alt+Tab 等组合）；结束即解除
                    crate::lasso::set_key_block(true);
 // .2：起笔即打 sample{count:1}，短笔画也留痕
                    if let Some(sid) = crate::capture::current_session() {
                        crate::obs::log_kv(&sid, "sample", &[("count", "1")]);
                    }
                    log(&format!("[LASSO] 起笔 ({},{}) 点数=1", x, y));
                }
            }
            WM_MOUSEMOVE => {
                let state = GESTURE_STATE.get();
                if state == GestureState::Idle {
                    return;
                }
                let (sx, sy) = START_PT.get();
                let dx = x - sx;
                let dy = y - sy;
                let dist = ((dx * dx + dy * dy) as f64).sqrt() as i32;
                if state == GestureState::Pressed && dist >= crate::lasso::POINT_MIN_GAP {
                    GESTURE_STATE.set(GestureState::Dragging);
                    show_overlay();
                    log(&format!("[LASSO] 进入笔画（Δ={}px）", dist));
                }
                if GESTURE_STATE.get() == GestureState::Dragging {
                    let n = {
                        let mut s = stroke();
                        // ⚠ 减去**已累计**的滚动量再存：渲染时会统一加上 scroll。
                        // 不减的话，滚轮滚过之后再落笔，新线段会整体偏移"已滚动的距离"，
                        // 而鼠标没动 —— 这正是"圈选不贴合鼠标位置"的第二个真实来源。
                        let (sdx, sdy) = (s.scroll.0 as i32, s.scroll.1 as i32);
                        let (px, py) = (x - sdx, y - sdy);
                        if s.mode == "free" {
                            // 手绘：照旧按 POINT_MIN_GAP 抽稀累积点列
                            if let Some(&last) = s.pts.last() {
                                if (px - last.0).abs() + (py - last.1).abs() >= crate::lasso::POINT_MIN_GAP {
                                    s.pts.push((px, py));
                                }
                            }
                        } else {
 // 矩形/椭圆：点列**永远只有起点 + 当前点**。
                            // 形状在渲染/收尾时才展开成密集点列（`shape_pts`），
                            // 所以这里既不抽稀也不累积 —— 累积反而会让"拖回头"变成多余的中间点。
                            let a = s.anchor;
                            s.pts.clear();
                            s.pts.push((a.0 - sdx, a.1 - sdy));
                            s.pts.push((px, py));
                        }
                        s.pts.len()
                    };
                    // ⚠ obs 打点**必须在锁外**：它是无缓冲写盘，占着锁会让渲染线程白等。
 // T02-OBS：sample 节流（每 16 点一条 —— .2 短笔画不遗漏）
                    if n > 0 && n % 16 == 0 {
                        if let Some(sid) = crate::capture::current_session() {
                            crate::obs::log_kv(&sid, "sample", &[("count", &n.to_string())]);
                        }
                    }
                    request_render();
                }
            }
            WM_LBUTTONUP => {
                let state = GESTURE_STATE.get();
                if state == GestureState::Idle {
                    return;
                }
 // 鼠标松笔只结束「笔画绘制」，不触发搜索；
                // 搜索时机 = 松开快捷键（handle_hotkey_release）；未起笔则松开时单击自动扩展。
                // capturing 保持 true（会话互斥），滚动仍可平移已画点；覆盖层保留显示。
                GESTURE_STATE.set(GestureState::Idle);
                // 松手后描边闭合（挖洞本来就闭合）：此前闭合会画出一条手没画过的弦
                stroke().live = false;
                // ⚠ 2026-12-04 事故修正：**松笔就解键盘屏蔽**。
                //
                //   屏蔽的本意是「笔画进行中防误触」（见上方 WM_LBUTTONDOWN 的注释与
                //   `set_key_block` 的说明：笔画进行中屏蔽，结束即解除）。但代码此前只在
                //   `reset_capture_state`（= disarm）里解，于是「已松笔、等热键松开」这段
                //   时间键盘一直被吞。一旦热键收尾因为任何原因没送达（2026-12-04 就是
                //   这种情况），用户就落到「键盘全哑、只能等 60s 硬超时」的状态 ——
                //   整机看起来就是卡死。笔画已经画完，这里没有任何理由继续吞键。
                crate::lasso::set_key_block(false);
                if selecting_once() {
                    // Never expand a stray click into a screenshot. Finish outside the hook.
                    if state != GestureState::Dragging
                        || PostThreadMessageW(CAPTURE_THREAD_ID.load(Ordering::SeqCst), WM_FINISH_LASSO, generation(), 1) == 0
                    {
                        disarm_reason("no_selection");
                    }
                    return;
                }
                request_render();
                log(&format!(
                    "[LASSO] 笔画绘制结束 {} 点（等待松开快捷键收尾，滚动可继续平移）",
                    stroke().pts.len()
                ));
            }
            _ => {}
        }
    }
}

// ── 松开快捷键收尾（长按语义核心）──

unsafe fn handle_hotkey_release(id: usize, once: bool) {
    let (vx, vy, vw, vh) = get_virtual_screen_bounds();
    let (sdx, sdy, raw, mode) = {
        let s = stroke();
        (s.scroll.0, s.scroll.1, s.pts.clone(), s.mode)
    };
    let final_pts = if is_capturing() {
        // 已起笔：先按模式展开成形状点列（矩形/椭圆在这一步才从 2 个点变成密集点列），
        // 再叠加滚动累计平移。手绘模式下 `shape_pts` 是原样返回，行为与改造前一致。
        let shaped = shape_pts(mode, &raw);
        crate::lasso::translate(&shaped, sdx.min(i32::MAX as i64) as i32, sdy.min(i32::MAX as i64) as i32)
    } else {
        // 全程未起笔 = 单击：以当前光标位置自动扩展
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 {
            pt = POINT { x: vx + vw / 2, y: vy + vh / 2 };
        }
        log(&format!("[LASSO] 未起笔 → 单击自动扩展 @ ({},{})", pt.x, pt.y));
        vec![(pt.x, pt.y)]
    };
    if generation() == id && is_armed() {
        finish_stroke(final_pts, (sdx, sdy), vx, vy, vw, vh, id, once);
    }
    // 会话彻底结束：带原因清场（disarm 打点 + 隐层 + 双源复位）
    if generation() == id {
        disarm_reason("release");
    }
}

// ── 圈选模式的形状展开 ──

/// 把「手势记下的点列」按模式展开成真正要画/要补全的点列。
///
/// - `free`：原样返回（手绘，点列本来就是完整轨迹）；
/// - `rect` / `ellipse`：点列只有「起点 + 当前点」两个，取首末展开成框/椭圆；
/// - 空列 / 只有一个点 → 空列（交给 `auto_complete` 的自动扩展兜底，与改造前单击行为一致）。
///
/// **为什么必须只有这一个入口**：预览（`render_frame_now`）和收尾（`finish_stroke`）
/// 都走它，从结构上保证「拖动中看到的」与「松手后得到的」是同一个形状。
/// 任何一处绕过它自己算形状，都会重新引入 master 抱怨的"显示异常"。
fn shape_pts(mode: &str, pts: &[(i32, i32)]) -> Vec<(i32, i32)> {
    match mode {
        "rect" => match (pts.first(), pts.last()) {
            (Some(&a), Some(&b)) => crate::lasso::expand_rect(a, b),
            _ => Vec::new(),
        },
        "ellipse" => match (pts.first(), pts.last()) {
            (Some(&a), Some(&b)) => crate::lasso::expand_ellipse(a, b),
            _ => Vec::new(),
        },
        // free 及任何未知模式：原样返回（未知模式在设置层已被闭集拦掉，
        // 这里再兜一层是为了"设置文件被手改坏"时不至于画不出东西）。
        _ => pts.to_vec(),
    }
}

/// 本帧要不要「只画框线、不压暗整屏」。
///
/// 拍板①（2026-11-11 master 选 A）：矩形/椭圆**刚起手、框还没拖过
/// `lasso::MIN_AREA`** 时，屏幕上只该有一圈细线。若一按下就压暗整屏、框再慢慢长大，
/// 会闪一下黑，也与"刚起笔（1~2 点）不压暗"的既有手感不一致。
///
/// 三个条件缺一不可：
/// - `mode != "free"`：手绘模式没有"框"的概念，沿用原有三态规则；
/// - `live`：松手之后一律压暗（松手即定稿），否则定稿瞬间会从亮变暗，等于闪一下；
/// - 手势包围盒的宽**或**高不足 `MIN_AREA`：与 `auto_complete` 判定"太小要自动放大"
///   用的是同一把尺子，保证"开始压暗的那一刻"正好是"松手后不会再放大"的那一刻。
///
/// 判据用**手势原始两点**而不是展开后的形状：展开后的宽高恒等于手势跨度，两者等价，
/// 但用原始点能省掉一次 192 点遍历（这个函数每帧都要跑）。
fn wants_no_dim(mode: &str, live: bool, raw: &[(i32, i32)]) -> bool {
    if mode == "free" || !live {
        return false;
    }
    match crate::lasso::bbox_of(raw) {
        Some((_, _, w, h)) => w < crate::lasso::MIN_AREA || h < crate::lasso::MIN_AREA,
        None => false,
    }
}

fn meaningful_selection(g: &crate::lasso::LassoGeometry) -> bool {
    if g.auto_expanded || g.bbox.2 < 8 || g.bbox.3 < 8 || g.points.len() < 3 {
        return false;
    }
    let area_twice: i64 = g.points.iter()
        .zip(g.points.iter().cycle().skip(1))
        .map(|(&(x, y), &(u, v))| x as i64 * v as i64 - y as i64 * u as i64)
        .sum();
    area_twice.abs() >= 96
}

/// 自动补全 → 截图 → Done（搜索触发点）。
unsafe fn finish_stroke(
    final_pts: Vec<(i32, i32)>,
    scroll: (i64, i64),
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    id: usize,
    once: bool,
) {
    // ★ 2026-11-18 · B 步第二轮：判定必须在**最前面**做 —— 在隐藏遮罩、截图、判读
    //   之前。判读浮窗会在松手后 25 毫秒抢焦点，晚一步答案就不可信了。
    //   取的是补全后的轮廓（`final_pts`）内部点；`auto_complete` 之后再算也一样，
    //   这里先用原始点列，避免为它把补全提前。
    let verdict = probe_verdict(&final_pts);
    match crate::lasso::auto_complete(&final_pts, vx, vy, vw, vh) {
        Some(g) if once && !meaningful_selection(&g) => {
            hide_overlay();
            send_event(CaptureEvent::Cancel);
        }
        Some(g) => {
            log(&format!(
                "[LASSO] 补全完成 点数={} bbox=({},{},{},{}) closed={} auto_expanded={} scroll=({},{})",
                g.points.len(), g.bbox.0, g.bbox.1, g.bbox.2, g.bbox.3, g.closed, g.auto_expanded, scroll.0, scroll.1
            ));
            // 截图范围 = 选区四边各外扩 SHOT_PAD_PX，再夹到虚拟屏内。
            // 2026-12-08 起 SHOT_PAD_PX=0：用户圈多少就截多少，不向外扩像素。
            // ⚠ `g.bbox` 本来就不扩：它还要用于落库、超容判据、面板字数。
            let padded = crate::lasso::pad_bbox_clip(g.bbox, crate::lasso::SHOT_PAD_PX, vx, vy, vw, vh);
            log(&format!(
                "[SHOT] pad={} lasso=({},{},{},{}) shot={:?}",
                crate::lasso::SHOT_PAD_PX, g.bbox.0, g.bbox.1, g.bbox.2, g.bbox.3, padded
            ));
            let shot = match padded {
                Some(sp) => sp,
                None => {
                    // 夹到屏内后已退化（屏尺寸为 0 之类）：退回原始 bbox，不让整次圈选白费
                    log("[SHOT][warn] 截图区域退化 ⇒ 退回原始 bbox（不外扩）");
                    g.bbox
                }
            };
            // KMP_SHOT_HIDE_OVERLAY
            // 遮罩现在是「整屏压暗 + 挖洞」：不先隐藏就 BitBlt，每张送给 AI 的图都会被压暗一层。
            // DwmFlush 阻塞到下一次合成提交 —— 否则隐藏后立刻抓屏可能仍拍到上一帧的遮罩。
            hide_overlay();
            let _ = windows_sys::Win32::Graphics::Dwm::DwmFlush();
            if generation() != id || !is_armed() { return; }
            match capture_region_to_png(shot.0, shot.1, shot.2, shot.3, Some(&g.points)) {
                Ok(image_path) => {
                    log(&format!("[LASSO] 截图成功: {}", image_path));
                    // T02-OBS：release 打点（真实生产路径；bbox/auto_expanded/scroll/耗时）
                    if let Some(sid) = current_session() {
                        crate::obs::log_kv(
                            &sid,
                            "release",
                            &[
                                ("bbox", &format!("({},{},{},{})", g.bbox.0, g.bbox.1, g.bbox.2, g.bbox.3)),
                                ("shot", &format!("({},{},{},{})", shot.0, shot.1, shot.2, shot.3)),
                                ("auto_expanded", &g.auto_expanded.to_string()),
                                ("completion", g.kind.as_str()),
                                ("scroll", &format!("({},{})", scroll.0, scroll.1)),
                                ("image", &image_path),
                                ("took_ms", &took_ms().to_string()),
                                ("points", &g.points.len().to_string()),
                            ],
                        );
                    }
                    if generation() != id || !is_armed() { return; }
                    send_event(CaptureEvent::Done {
                        x: g.bbox.0,
                        y: g.bbox.1,
                        w: g.bbox.2,
                        h: g.bbox.3,
                        points: g.points,
                        auto_expanded: g.auto_expanded,
                        scroll_offset: scroll,
                        image_path,
                        verdict,
                    });
                }
                Err(e) => log(&format!("[LASSO] 截图失败（静默）: {}", e)),
            }
        }
        None => {
            log("[LASSO] 自动补全失败 → 静默取消本次圈选（不弹窗、不写库、不产生编号）");
        }
    }
}

fn send_event(event: CaptureEvent) {
    EVENT_TX.with(|cell| {
        if let Some(ptr) = cell.get() {
            let tx = unsafe { &*ptr };
            let _ = tx.send(event);
        }
    });
}

// ─────────────────────────────────────────────────────────────
// 覆盖层（分层窗口，click-through，全虚拟屏）
// ─────────────────────────────────────────────────────────────

unsafe fn create_overlay_window() -> isize {
    let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    log(&format!("[OVERLAY] 虚拟屏: x={} y={} w={} h={}", vx, vy, vw, vh));

    let class_name = windows_sys::w!("KMP_Overlay");
    let h_instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());

    let wnd_class = WNDCLASSW {
        lpfnWndProc: Some(DefWindowProcW),
        hInstance: h_instance,
        lpszClassName: class_name,
        ..std::mem::zeroed()
    };
    RegisterClassW(&wnd_class);

    let ex_style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;

    let hwnd = CreateWindowExW(
        ex_style,
        class_name,
        windows_sys::w!("KMP Overlay"),
        WS_POPUP,
        vx, vy, vw, vh,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        h_instance,
        std::ptr::null(),
    );

    if !hwnd.is_null() {
        log(&format!("[OVERLAY] 创建成功 hwnd={:?}", hwnd));
    } else {
        log(&format!("[ERROR] 覆盖层创建失败: {}", GetLastError()));
    }

    hwnd as isize
}

unsafe fn show_overlay() {
    let hwnd = OVERLAY_HWND.load(Ordering::Acquire);
    if hwnd == 0 {
        return;
    }

    // 每次圈选读一次设置（不放进渲染循环：那里一个像素都不该等磁盘）。
    // `KMP_MASK_STYLE` 可临时覆盖，用来做 A/B 对比而不必去设置页来回切（非法值回落设置值）。
    let env_style = std::env::var("KMP_MASK_STYLE").unwrap_or_default();
    let style = if MASK_PRESETS.iter().any(|p| p.key == env_style) {
        env_style
    } else {
        crate::settings::mask_style()
    };
    MASK_STYLE_IDX.store(style_index_of(&style), Ordering::Relaxed);
    OVERLAY_VISIBLE.store(true, Ordering::Release);
    // **先画整帧再显示**：顺序反过来会闪一帧上一笔的残留内容。
    // 这一帧是同步的（每次笔画一次，约 5–10ms，含建 DIB），不在每次 move 上。
    render_frame_now(true);
    ShowWindow(hwnd as _, SW_SHOWNOACTIVATE as i32);
    log("[OVERLAY] 已显示");
}

unsafe fn hide_overlay() {
    let hwnd = OVERLAY_HWND.load(Ordering::Acquire);
    if hwnd == 0 {
        return;
    }
    // 先封口再释放：在途帧最多等到画完，之后的请求一律被 VISIBLE 挡住，不会重建缓存
    OVERLAY_VISIBLE.store(false, Ordering::Release);
    ShowWindow(hwnd as _, SW_HIDE as i32);
    release_overlay_cache();
    log("[OVERLAY] 已隐藏");
}

/// 分层窗口目标位置 = 虚拟屏原点。
///
/// 窗口在 `create_overlay_window` 时就建在 `(vx,vy)`；`UpdateLayeredWindow` 的 `ptDst`
/// 是**屏幕绝对坐标**，传 `(0,0)` 会把它拽到屏幕原点 —— 单屏原点 `(0,0)` 时看不出来，
/// 副屏在左/上（虚拟屏负原点）时整层偏移 `(-vx,-vy)`，正是"线整体偏移"。
fn overlay_dst(vx: i32, vy: i32) -> (i32, i32) {
    (vx, vy)
}

/// 屏幕坐标 → 窗口本地坐标：先按本笔累计滚动平移，再减虚拟屏原点。
fn translate_local(pts: &[(i32, i32)], scroll: (i64, i64), vx: i32, vy: i32) -> Vec<(i32, i32)> {
    if pts.is_empty() {
        return Vec::new();
    }
    let sx = scroll.0.min(i32::MAX as i64) as i32;
    let sy = scroll.1.min(i32::MAX as i64) as i32;
    pts.iter().map(|&(x, y)| (x + sx - vx, y + sy - vy)).collect()
}

/// 钩子可调的唯一渲染入口：一次原子自增 + 至多一次 `PostThreadMessage`，立即返回。
///
/// ⚠ 这是本次改造的关键。`WH_MOUSE_LL` 回调不返回，Windows 就不派发鼠标输入；
/// MS Learn 写明：超时后（Windows 7+）钩子会被**静默删除**且程序无法感知。
/// 所以这里绝不允许出现 GDI、文件 IO、锁等待。
fn request_render() {
    FRAME_SEQ.fetch_add(1, Ordering::AcqRel);
    if flags().sync_render {
        // 应急回退：同步渲染（= 改造前行为，钩子会被阻塞）。只在排障时用。
        unsafe {
            render_frame_now(false);
        }
        return;
    }
    if RENDER_POSTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let tid = RENDER_TID.load(Ordering::Acquire);
    if tid == 0 || unsafe { PostThreadMessageW(tid, WM_RENDER_TICK, 0, 0) } == 0 {
        // 投不出去就放开合并标志，下一次 move 再试
        RENDER_POSTED.store(false, Ordering::Release);
    }
}

/// 一帧像素（纯函数）：`prev` 是上一帧的脏区，返回本帧脏区（作为下一帧的 prev）。
///
/// 增量与全量的字节级等价性：
/// - 形状的全部写入都落在 `bbox(pts) ⊕ STROKE_PAD` 内 ⇒ 落在 `cur` 内；
/// - 上一帧遗留的非压暗像素全部落在 `prev` 内 ⇒ 落在 `union` 内；
/// - `union` 外：上一帧是压暗底、本帧不写 ⇒ 与全量结果相同；
/// - `union` 内：先整块恢复成压暗底，再在当前多边形内重画 ⇒ 与"整屏压暗后重画"相同。
fn paint_into(
    buf: &mut [u8],
    vw: usize,
    vh: usize,
    pts: &[(i32, i32)],
    prev: Option<Clip>,
    full: bool,
    preset: &MaskPreset,
    live: bool,
    no_dim: bool,
) -> Option<Clip> {
    if vw == 0 || vh == 0 || buf.len() < vw * vh * 4 {
        return None;
    }
    let cur = Clip::from_pts(pts, STROKE_PAD).clamp(vw, vh);
    // 全量的四种情形：强制（首帧 / ULW 失败后重来）、点太少（三态规则要求整面清空）、
    // 无脏区可继承、以及**本帧不压暗**（拍板①：底是全透明，增量分支会把脏区刷成压暗色，不能走）。
    if full || pts.len() < 3 || prev.is_none() || no_dim {
        render_overlay_pixels_with_ex(buf, vw, vh, pts, preset, live, no_dim);
        // 不压暗的帧返回 None ⇒ 下一帧必走全量。否则"小框期"整屏是透明的，
        // 一旦框长过 MIN_AREA 转增量，脏区外仍留着透明 —— 屏幕会缺一块压暗。
        return if pts.len() >= 3 && !no_dim { Some(cur) } else { None };
    }
    let union = prev.unwrap().union(cur).clamp(vw, vh);
    // ① 脏区恢复成压暗底（含上一帧遗留的洞与描边）
    fill_rect(buf, vw, vh, union, preset.dim);
    // ② 在当前多边形内重画（挖洞 + 描边都只落在 cur 内）
    if !cur.is_empty() {
        clear_polygon_nonzero(buf, vw, vh, pts, cur);
 // 需求②（2026-11-11 master 拍板）：**拖动中也闭合**。
        // 改造前这里是 `if live { pts.to_vec() } else { closed_ring(pts) }`，
        // 目的是"不画那条用户没画过的弦"；现在拖动中画的就是补全后的最外圈，
        // 那条弦正是用户松手后会得到的边 —— 不画它反而会看到松手瞬间"啪"地跳一下。
        // ⚠ 若日后有人把这里改回 live 分支，`live_stroke_has_chord` 会红，别当 bug 修。
        let ring = closed_ring(pts);
        for r in preset.rings {
            draw_polyline(buf, vw, vh, &ring, r, cur, preset.aa);
        }
    }
    Some(cur)
}

/// 覆盖层的 GDI 资源 + 上一帧脏区。**只在可见期存在**，`hide_overlay` 里释放（8.29MB 归还）。
struct OverlayCache {
    hwnd: isize,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    hdc_screen: isize,
    hdc_mem: isize,
    hbm: isize,
    old_obj: isize,
    /// DIB 首址。存 `usize` 而不是指针 ⇒ 结构体自动 `Send`，不必 `unsafe impl`。
    pvbits: usize,
    prev_damage: Option<Clip>,
    rendered_seq: Option<u64>,
    /// 首帧、或上一次 `UpdateLayeredWindow` 失败 ⇒ 下一帧整面重来
    force_full: bool,
 /// 阶段2：上一帧用的**补全后**点列（拖动中的预览形状）。
    preview: Vec<(i32, i32)>,
    /// 算 `preview` 时原始点列的长度 —— 用来判断"要不要重算"，见 `PREVIEW_RECALC_EVERY`。
    preview_n: usize,
}

static CACHE: Mutex<Option<OverlayCache>> = Mutex::new(None);

impl Drop for OverlayCache {
    fn drop(&mut self) {
        unsafe {
            if self.hdc_mem != 0 {
                SelectObject(self.hdc_mem as _, self.old_obj as _);
            }
            if self.hbm != 0 {
                DeleteObject(self.hbm as _);
            }
            if self.hdc_mem != 0 {
                DeleteDC(self.hdc_mem as _);
            }
            if self.hdc_screen != 0 {
                ReleaseDC(std::ptr::null_mut(), self.hdc_screen as _);
            }
        }
    }
}

impl OverlayCache {
    unsafe fn new(hwnd: isize, vx: i32, vy: i32, vw: i32, vh: i32) -> Option<OverlayCache> {
        let hdc_screen = GetDC(std::ptr::null_mut());
        if hdc_screen.is_null() {
            return None;
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_null() {
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return None;
        }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = vw;
        bmi.bmiHeader.biHeight = -vh;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut pvbits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(
            hdc_mem,
            &bmi,
            DIB_RGB_COLORS,
            &mut pvbits as *mut *mut std::ffi::c_void,
            std::ptr::null_mut(),
            0,
        );
        if hbm.is_null() || pvbits.is_null() {
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return None;
        }
        let old_obj = SelectObject(hdc_mem, hbm);
        Some(OverlayCache {
            hwnd,
            vx,
            vy,
            vw,
            vh,
            hdc_screen: hdc_screen as isize,
            hdc_mem: hdc_mem as isize,
            hbm: hbm as isize,
            old_obj: old_obj as isize,
            pvbits: pvbits as usize,
            prev_damage: None,
            rendered_seq: None,
            force_full: true,
            preview: Vec::new(),
            preview_n: 0,
        })
    }

    fn matches(&self, hwnd: isize, vx: i32, vy: i32, vw: i32, vh: i32) -> bool {
        self.hwnd == hwnd && self.vx == vx && self.vy == vy && self.vw == vw && self.vh == vh
    }

    fn paint(&mut self, pts: &[(i32, i32)], preset: &MaskPreset, live: bool, full: bool, no_dim: bool) {
        let (vw, vh) = (self.vw as usize, self.vh as usize);
        let area = vw * vh * 4;
        let buf = unsafe { std::slice::from_raw_parts_mut(self.pvbits as *mut u8, area) };
        let d = paint_into(buf, vw, vh, pts, self.prev_damage, full, preset, live, no_dim);
        self.prev_damage = d;
    }

    fn present(&mut self) -> bool {
        let mut bf = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let (dx, dy) = overlay_dst(self.vx, self.vy);
        let pt_dst = POINT { x: dx, y: dy };
        let sz = SIZE { cx: self.vw, cy: self.vh };
        let pt_src = POINT { x: 0, y: 0 };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd as _,
                self.hdc_screen as _,
                &pt_dst,
                &sz,
                self.hdc_mem as _,
                &pt_src,
                0,
                &mut bf,
                ULW_ALPHA,
            ) != 0
        }
    }
}

fn release_overlay_cache() {
    *CACHE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// 渲染一帧。`force_full=true` 用于 `show_overlay` 的同步首帧。
/// 返回 false = 没画（不可见 / 没有新输入 / 资源不可用）。
unsafe fn render_frame_now(force_full: bool) -> bool {
    if !OVERLAY_VISIBLE.load(Ordering::Acquire) {
        return false;
    }
    let hwnd = OVERLAY_HWND.load(Ordering::Acquire);
    if hwnd == 0 {
        return false;
    }
    let (vx, vy, vw, vh) = get_virtual_screen_bounds();
    if vw <= 0 || vh <= 0 {
        return false;
    }
    // 版本号**先**取：宁多重绘一帧，不丢一帧
    let seq = FRAME_SEQ.load(Ordering::Acquire);
    let (raw, scroll, live, mode) = {
        let s = stroke();
        (s.pts.clone(), s.scroll, s.live, s.mode)
    };
 // 先按模式把「手势点列」展开成形状点列，再平移进窗口本地坐标。
    // 顺序不能反 —— `expand_rect`/`expand_ellipse` 用的是**屏幕坐标**下的两点，
    // 平移进本地坐标后起点/当前点会带上负偏移，形状会整体错位。
    // 手绘模式下 `shape_pts` 原样返回，行为与改造前逐字节一致。
    let shaped = shape_pts(mode, &raw);
    let local = translate_local(&shaped, scroll, vx, vy);

    let mut guard = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    let need_new = match guard.as_ref() {
        Some(c) => !c.matches(hwnd, vx, vy, vw, vh),
        None => true,
    };
    if need_new {
        *guard = None; // 先触发 Drop 释放旧资源
        *guard = OverlayCache::new(hwnd, vx, vy, vw, vh);
    }
    let Some(cache) = guard.as_mut() else {
        return false;
    };
    if !force_full && cache.rendered_seq == Some(seq) {
        return false; // 没有新输入
    }
    let full = force_full || cache.force_full || flags().full_redraw;
 // 需求②：拖动中显示「松手后会得到的形状」。
    // 只有已成形（≥3 点）才补全；1~2 点保持原样，交给 draw_mask 的
    // 「2 点中间态」规则（只画轨迹、不压暗），与改造前一致。
    // ⚠ 这里**故意不看 `live`**：松开鼠标（LBUTTONUP）到松开快捷键之间还会渲染一帧，
    //   若那一帧退回原始点列，自交笔画会从"凸包"跳回"手绘轮廓"，等于松手时闪一下。
    //   拖动帧与松手帧必须是同一份几何，才叫"零突变"。
    // 手绘点列只增不减 ⇒ 用长度节流；矩形/椭圆长度固定 ⇒ 每帧重算（见 preview_cached）。
    let drawn = if local.len() >= 3 {
        preview_cached(cache, &local, mode == "free")
    } else {
        local
    };
 // 拍板①（2026-11-11 master 选 A）：矩形/椭圆刚起手、框还没拖过
    // `lasso::MIN_AREA` 时，只画框线、**不压暗整屏**。
    let no_dim = wants_no_dim(mode, live, &raw);
    let t0 = Instant::now();
    cache.paint(&drawn, current_preset(), live, full, no_dim);
    let pre = cache.prev_damage;
    let ok = cache.present();
    let us = t0.elapsed().as_micros().min(u32::MAX as u128) as u32;
    if !ok {
        log(&format!("[OVERLAY] UpdateLayeredWindow 失败 err={}", GetLastError()));
    }
    record_frame(
        us,
        full,
        pre.map(|c| c.area()).unwrap_or(0),
        ok,
    );
    cache.force_full = !ok;
    cache.rendered_seq = Some(seq);
    ok
}

/// 专用渲染线程：`GetMessageW` 阻塞等待（空闲真 0 CPU），按 `FRAME_MIN_MS` 合帧。
fn spawn_render_thread() -> thread::JoinHandle<()> {
    thread::spawn(|| unsafe {
        // ① 先建消息队列，**再**发布 tid —— 否则 PostThreadMessageW 报 ERROR_INVALID_THREAD_ID
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        RENDER_TID.store(GetCurrentThreadId(), Ordering::Release);

        let mut timer: usize = 0;
        let mut last = Instant::now() - std::time::Duration::from_millis(FRAME_MIN_MS);
        loop {
            if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                break;
            }
            match msg.message {
                WM_RENDER_TICK => {
                    RENDER_POSTED.store(false, Ordering::Release);
                    let since = last.elapsed().as_millis() as u64;
                    if since >= FRAME_MIN_MS {
                        last = Instant::now();
                        render_frame_now(false);
                    } else if timer == 0 {
                        // 未到下一帧：挂一次性定时器补尾帧，保证"最后一个点"一定落地
                        timer = SetTimer(
                            std::ptr::null_mut(),
                            0,
                            (FRAME_MIN_MS - since).max(1) as u32,
                            None,
                        );
                    }
                }
                WM_TIMER if timer != 0 && msg.hwnd.is_null() => {
                    KillTimer(std::ptr::null_mut(), timer);
                    timer = 0;
                    last = Instant::now();
                    render_frame_now(false);
                }
                _ => {}
            }
        }
        release_overlay_cache();
        log("[OVERLAY] 渲染线程退出");
    })
}

// ─────────────────────────────────────────────────────────────
// 渲染辅助：脏矩形 / 非零环绕填充 / 抗锯齿描边
// ─────────────────────────────────────────────────────────────

/// 脏矩形（窗口本地坐标，半开区间 `[x0,x1) × [y0,y1)`）。
///
/// 为什么要有：`UpdateLayeredWindow` 不支持局部更新（MS Learn："always updates the entire
/// window"），但**GDI 侧的填充**可以只碰变化过的那一块 —— 手部小幅移动时脏区通常 300×250，
/// 比 1920×1080 小 25 倍。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Clip {
    pub fn full(vw: usize, vh: usize) -> Clip {
        Clip { x0: 0, y0: 0, x1: vw as i32, y1: vh as i32 }
    }
    /// 点列包围盒外扩 `pad`；空点列给空矩形（`is_empty()` 为真）。
    pub fn from_pts(pts: &[(i32, i32)], pad: i32) -> Clip {
        match crate::lasso::bbox_of(pts) {
            Some((bx, by, bw, bh)) => {
                Clip { x0: bx - pad, y0: by - pad, x1: bx + bw + pad, y1: by + bh + pad }
            }
            None => Clip { x0: 0, y0: 0, x1: 0, y1: 0 },
        }
    }
    pub fn union(self, o: Clip) -> Clip {
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return self;
        }
        Clip {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
    pub fn clamp(self, vw: usize, vh: usize) -> Clip {
        Clip {
            x0: self.x0.max(0),
            y0: self.y0.max(0),
            x1: self.x1.min(vw as i32),
            y1: self.y1.min(vh as i32),
        }
    }
    pub fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
    pub fn area(self) -> i64 {
        if self.is_empty() {
            0
        } else {
            (self.x1 - self.x0) as i64 * (self.y1 - self.y0) as i64
        }
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

/// 描边最大外扩量（像素）。线宽 `w` 的覆盖半径是 `w/2 + 0.5` 再向上取整；
/// 目前最粗的是 `marker`（荧光笔）的 12px ⇒ 6 + 0.5 → 7。
/// ⚠ 改任何 `Ring.w` 都要重算这里，否则脏矩形会留一圈残影（T1 逐字节对拍会红）。
pub const STROKE_PAD: i32 = 7;

// ─── 遮罩常量（预乘 BGRA：B,G,R,A —— 铁律：每个颜色通道 <= A，否则 DWM 会「越界加色」、边缘发白）───

/// 圈外压暗：纯黑 45%。**`legacy` 档专用**，用于忠实复现改造前的观感。
pub const DIM: [u8; 4] = [0, 0, 0, 115];
/// 冷调压暗 40%：`#0F172A` @40% → 预乘 `[17,9,6,102]`。白底 255 → 153。
///
/// 为什么不用纯黑：纯黑压暗把白底压成灰、彩色压浑；带一点冷调的深色更像"没打光"，
/// 而不是"脏了"。
pub const DIM_COOL: [u8; 4] = [17, 9, 6, 102];
/// 圈内：预乘语义下的真透明。alpha=0 的像素 DWM 根本不合成 ⇒ 露出**实时桌面**。
pub const HOLE: [u8; 4] = [0, 0, 0, 0];
/// 描边外晕：黑 59%，4px（`legacy` 档）。
pub const HALO: [u8; 4] = [0, 0, 0, 150];
/// 描边芯：rgba(100,255,255,0.60) 的预乘值（`legacy` 档）。
pub const EDGE: [u8; 4] = [153, 153, 60, 153];
/// 描边芯线宽（px）。
pub const EDGE_W: i32 = 2;
/// 描边外晕线宽（px）。
pub const HALO_W: i32 = 4;
/// 白 92%（`double` 的内线、`ants` 的虚线段）。
pub const W92: [u8; 4] = [235, 235, 235, 235];
/// 黑 45%（`double` 的外线，负责浅色底上的可见性）。
pub const K45: [u8; 4] = [0, 0, 0, 115];
/// `#0F172A` 实色（`ants` 的虚线底）。
pub const SLATE: [u8; 4] = [42, 23, 15, 255];

/// 一圈描边。`dash = Some((实, 空))` 时按弧长画虚线（单位像素）。
#[derive(Clone, Copy)]
pub struct Ring {
    pub color: [u8; 4],
    pub w: i32,
    pub dash: Option<(i32, i32)>,
}

/// 一档遮罩样式。`rings` 由外到内 —— **最后一个是最内圈**：
/// 2 点中间态只画它，"烘进截图"也只画它。
pub struct MaskPreset {
    pub key: &'static str,
    pub dim: [u8; 4],
    pub rings: &'static [Ring],
    /// `false` = 硬边（整像素覆盖，复现改造前观感）；`true` = 按距离算覆盖率抗锯齿。
    pub aa: bool,
}

/// 七档遮罩（与 `settings::MASK_STYLES`、Settings.ts 选项三者逐字相同）。
pub static MASK_PRESETS: &[MaskPreset] = &[
    // 双线：外深内白。白线在深底上清晰，深线在浅底上兜底 —— "明暗都看得见"里最省的一种。
    MaskPreset {
        key: "double",
        dim: DIM_COOL,
        aa: true,
        rings: &[
            Ring { color: K45, w: 3, dash: None },
            Ring { color: W92, w: 2, dash: None },
        ],
    },
    // 黑白虚线（marching ants 的静态版）：白虚线段压在深色实线上，任何底色都能分辨。
    MaskPreset {
        key: "ants",
        dim: DIM_COOL,
        aa: true,
        rings: &[
            Ring { color: SLATE, w: 2, dash: None },
            Ring { color: W92, w: 2, dash: Some((4, 3)) },
        ],
    },
    // 极细白线：最干净，靠压暗的台阶差定边界。
    MaskPreset {
        key: "hairline",
        dim: DIM_COOL,
        aa: true,
        rings: &[Ring { color: W92, w: 1, dash: None }],
    },
    // 柔光蓝：三段同色不同 alpha 叠加模拟衰减 —— 逐像素算法里没有 blur，这是唯一的"柔"。
    MaskPreset {
        key: "glow",
        dim: DIM_COOL,
        aa: true,
        rings: &[
            Ring { color: [67, 42, 17, 77], w: 6, dash: None },
            Ring { color: [144, 90, 36, 166], w: 3, dash: None },
            Ring { color: [235, 183, 133, 255], w: 2, dash: None },
        ],
    },
 // 荧光笔（ 需求③，2026-11-11 master 拍板 A 档）：
    // 一条很宽的半透明黄带，圈内内容透过它仍然看得见 —— 像真的马克笔划过去。
    // `#FACC15` @35% → 预乘 BGRA：B=21×0.35≈7、G=204×0.35≈71、R=250×0.35≈87、A=89。
    // 单圈即可：12px 宽度本身就是"带"，再叠细线反而变成描边而不像笔迹。
    MaskPreset {
        key: "marker",
        dim: DIM_COOL,
        aa: true,
        rings: &[Ring { color: [7, 71, 87, 89], w: 12, dash: None }],
    },
 // 霓虹（ 需求③，master 要的「高亮线」）：细亮芯 + 外圈柔和光边。
    // 底色 `#22D3EE`，由外到内三圈同色不同 alpha 装出衰减：
    //   外 w8 @18% → B=238×0.18≈43、G=211×0.18≈38、R=34×0.18≈6、A=46
    //   中 w4 @45% → B≈107、G≈95、R≈15、A=115
    //   芯 w2 纯白（不透明，负责"通电"的锐利感）
    // ⚠ 诚实声明：这**不是**真高斯模糊，是「多层同色不同 alpha 叠加」的伪辉光，
    //   放大看边缘是硬的。真模糊要引 `imageproc` 并重算脏矩形（B 档，master 拍板不做）。
    MaskPreset {
        key: "neon",
        dim: DIM_COOL,
        aa: true,
        rings: &[
            Ring { color: [43, 38, 6, 46], w: 8, dash: None },
            Ring { color: [107, 95, 15, 115], w: 4, dash: None },
            Ring { color: [255, 255, 255, 255], w: 2, dash: None },
        ],
    },
    // 改造前的样子（纯黑压暗 + 黑晕 + 纯青硬线）。保留是为了能 A/B 对比，不是为了"更好看"。
    MaskPreset {
        key: "legacy",
        dim: DIM,
        aa: false,
        rings: &[
            Ring { color: HALO, w: HALO_W, dash: None },
            Ring { color: EDGE, w: EDGE_W, dash: None },
        ],
    },
];

/// 按设置值取档；未知值回落 `double`（与 `settings::mask_style_from` 同口径）。
pub fn preset_of(key: &str) -> &'static MaskPreset {
    MASK_PRESETS.iter().find(|p| p.key == key).unwrap_or(&MASK_PRESETS[0])
}

/// 当前档位（索引进 `MASK_PRESETS`）。
///
/// `show_overlay` 每次圈选读一次设置写入，渲染线程与烘焙只读这个原子 ——
/// **渲染循环里绝不读盘**（一次笔画一次 `load_settings`，约 1ms）。
static MASK_STYLE_IDX: AtomicU8 = AtomicU8::new(0);

/// 设置值 → 索引（找不到回落 0 = `double`）。
fn style_index_of(key: &str) -> u8 {
    MASK_PRESETS.iter().position(|p| p.key == key).unwrap_or(0) as u8
}

pub fn current_preset() -> &'static MaskPreset {
    let i = MASK_STYLE_IDX.load(Ordering::Relaxed) as usize;
    MASK_PRESETS.get(i).unwrap_or(&MASK_PRESETS[0])
}

/// 把 `clip` 内每个像素整像素写成 `color`（预乘 BGRA）。按行 `memcpy`，不用逐像素循环。
fn fill_rect(buf: &mut [u8], vw: usize, vh: usize, clip: Clip, color: [u8; 4]) {
    let c = clip.clamp(vw, vh);
    if c.is_empty() || vw == 0 {
        return;
    }
    let w4 = vw * 4;
    if buf.len() < w4 * vh {
        return;
    }
    let row: Vec<u8> = color.iter().copied().cycle().take(w4).collect();
    let a = c.x0 as usize * 4;
    let b = c.x1 as usize * 4;
    for y in c.y0 as usize..c.y1 as usize {
        let base = y * w4;
        buf[base + a..base + b].copy_from_slice(&row[a..b]);
    }
}

/// 预乘源色按覆盖率混合进目标像素：`out = src*cov + dst*(1 - a*cov/255)`。
///
/// 为什么是预乘：遮罩层的像素本来就是预乘 BGRA（DWM 要求），抗锯齿只是把 alpha 再乘一个
/// 覆盖率 —— 若在这里改回直通 alpha，四条既有遮罩单测的常量对拍会立刻失效。
#[inline]
fn blend_premul(dst: &mut [u8], color: [u8; 4], cov: f32) {
    let a = color[3] as f32 * cov;
    let inv = 1.0 - a / 255.0;
    for i in 0..3 {
        let v = color[i] as f32 * cov + dst[i] as f32 * inv;
        dst[i] = v.round().clamp(0.0, 255.0) as u8;
    }
    let va = a + dst[3] as f32 * inv;
    dst[3] = va.round().clamp(0.0, 255.0) as u8;
}

/// 非零环绕（nonzero winding）行扫描填充（P1：消除"绕超一圈中心空洞"）。
/// 与 `lasso::winding_number` 同一符号约定：上行边(p2.y>p1.y) +1、下行 -1；winding != 0 的区间填充。
/// 数据为窗口本地坐标（已减去虚拟屏原点）。
///
/// 写入方式由 `put` 决定（填压暗 / 挖洞 / 烘焙时"把原像素拷回"），**算法只有这一份**。
fn fill_polygon_nonzero<F: Fn(&mut [u8], usize)>(
    buf: &mut [u8],
    vw: usize,
    vh: usize,
    pts: &[(i32, i32)],
    clip: Clip,
    put: F,
) {
    if pts.len() < 3 || vw == 0 || vh == 0 {
        return;
    }
    let c = clip.clamp(vw, vh);
    if c.is_empty() {
        return;
    }
    let Some((_bx0, by0, _bw, bh)) = crate::lasso::bbox_of(pts) else { return };
    let y_lo = by0.max(c.y0);
    let y_hi = (by0 + bh).min(c.y1);
    let n = pts.len();
    let mut hits: Vec<(i32, i32)> = Vec::with_capacity(8); // (x, dir ±1)
    for y in y_lo..y_hi {
        hits.clear();
        for i in 0..n {
            let (p1x, p1y) = pts[i];
            let (p2x, p2y) = pts[(i + 1) % n];
            // half-open：p1y<=y<p2y 或 p2y<=y<p1y（避免顶点重复计数）
            if (p1y <= y && p2y > y) || (p2y <= y && p1y > y) {
                if p2y == p1y {
                    continue;
                }
                let t = (y - p1y) as f64 / (p2y - p1y) as f64;
                let x = (p1x as f64 + t * (p2x - p1x) as f64).floor() as i32;
                let dir = if p2y > p1y { 1 } else { -1 };
                hits.push((x, dir));
            }
        }
        hits.sort_unstable_by_key(|h| h.0);
        // 从左到右累加 winding；winding==0⇔外部，!=0 ⇔ 填充
        let mut wind: i32 = 0;
        let mut run_start: Option<i32> = None;
        for (x, dir) in &hits {
            let before = wind;
            wind += dir;
            if before == 0 && wind != 0 {
                run_start = Some((*x).max(c.x0));
            } else if before != 0 && wind == 0 {
                if let Some(s) = run_start {
                    let ex = (*x - 1).min(c.x1 - 1);
                    if s <= ex {
                        let row = (y as usize) * vw;
                        for xi in s..=ex {
                            let idx = (row + xi as usize) * 4;
                            if idx + 3 < buf.len() {
                                put(&mut buf[idx..idx + 4], idx);
                            }
                        }
                    }
                    run_start = None;
                }
            }
        }
        // 未闭合区间（右端开放）不填
        run_start = None;
    }
}

/// 点到线段的距离，以及沿线段的投影长度（虚线相位要用）。
#[inline]
fn dist_and_along(px: f32, py: f32, x0: f32, y0: f32, dx: f32, dy: f32, len: f32) -> (f32, f32) {
    let vx = px - x0;
    let vy = py - y0;
    let t = ((vx * dx + vy * dy) / (len * len)).clamp(0.0, 1.0);
    let ex = vx - dx * t;
    let ey = vy - dy * t;
    ((ex * ex + ey * ey).sqrt(), t * len)
}

/// 折线描边。**唯一实现**：按"像素中心到线段的距离"算覆盖率。
///
/// 旧实现是沿 DDA 步进盖 `t×t` 方块：角上是方头、斜线全是整像素阶梯。
/// 现在 `cov = clamp(w/2 + 0.5 - dist, 0, 1)`：
/// - `aa=true`  ⇒ 按 `cov` 混合，斜线/弧线平滑（这是"丑"的第一号来源）；
/// - `aa=false` ⇒ `cov>=0.5` 才整像素写，**像素值仍是常量**，`legacy` 档靠它复现旧观感。
fn draw_polyline(
    buf: &mut [u8],
    vw: usize,
    vh: usize,
    pts: &[(i32, i32)],
    ring: &Ring,
    clip: Clip,
    aa: bool,
) {
    if pts.len() < 2 || vw == 0 || vh == 0 {
        return;
    }
    let c = clip.clamp(vw, vh);
    if c.is_empty() {
        return;
    }
    let t = ring.w.max(1);
    let half = t as f32 / 2.0;
    let mut acc = 0.0f64;
    for w in pts.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        let dx = (x1 - x0) as f32;
        let dy = (y1 - y0) as f32;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            continue;
        }
        let pad = half + 1.0;
        let cx0 = ((x0.min(x1) as f32 - pad).floor() as i32).max(c.x0);
        let cx1 = ((x0.max(x1) as f32 + pad).ceil() as i32).min(c.x1);
        let cy0 = ((y0.min(y1) as f32 - pad).floor() as i32).max(c.y0);
        let cy1 = ((y0.max(y1) as f32 + pad).ceil() as i32).min(c.y1);
        for y in cy0..cy1 {
            for x in cx0..cx1 {
                // 采样点取**像素中心**（整数坐标即中心）：多边形顶点都是整数，
                // 若按 +0.5 采，轴对齐的 1px 线会正好压在像素边界上，覆盖率恒为 50%
                // ⇒ 细线被冲淡成两行灰。取整数后 1px 线是实心的，斜线仍按距离平滑。
                let (dist, along) = dist_and_along(
                    x as f32,
                    y as f32,
                    x0 as f32,
                    y0 as f32,
                    dx,
                    dy,
                    len,
                );
                let cov = (half + 0.5 - dist).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                if let Some((on, off)) = ring.dash {
                    let period = (on + off).max(1) as f64;
                    if ((acc + along as f64) % period) >= on as f64 {
                        continue;
                    }
                }
                let idx = (y as usize * vw + x as usize) * 4;
                if idx + 3 >= buf.len() {
                    continue;
                }
                let dst = &mut buf[idx..idx + 4];
                if aa {
                    blend_premul(dst, ring.color, cov);
                } else if dist < half {
                    // 硬边：按半径而不是覆盖率判定 —— `cov>=0.5` 会把 t 像素采样成 t+1。
                    dst.copy_from_slice(&ring.color);
                }
            }
        }
        acc += len as f64;
    }
}

/// 把点列收成闭环（末点 == 首点）。入参已闭合则原样返回。
fn closed_ring(pts: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut v = pts.to_vec();
    if let (Some(&f), Some(&l)) = (v.first(), v.last()) {
        if f != l {
            v.push(f);
        }
    }
    v
}

/// 拖动中预览补全的**重算节流**：原始点数每增长这么多才重算一次。
///
/// 为什么需要节流：`preview_complete` 内部 `is_self_intersecting` 是 O(n²)。
/// 200 点 ≈ 4 万次比较（几十微秒，随便跑）；2000 点 ≈ 400 万次（约一帧预算）。
/// 每 4 点重算一次，最坏情况开销降到 1/4，而 4 个点的滞后肉眼不可见。
///
/// ⚠ 点列**变短**（松手、清空、撤销）必须立刻重算，否则会拿旧形状继续画。
const PREVIEW_RECALC_EVERY: usize = 4;

/// 取本帧要画的补全点列：命中缓存就复用，否则重算并更新缓存。
///
/// `throttle=false`（矩形/椭圆）时**每帧都重算**：这两种形状的点列长度是固定的
/// （矩形 4 点、椭圆 192 点），长度不随拖动变化 ⇒ 用长度做缓存键会让预览彻底不动。
/// 而它们的重算开销极小（192 点 ≈ 3.6 万次比较），每帧算一遍毫无压力。
///
/// `throttle=true`（手绘）时按 `PREVIEW_RECALC_EVERY` 节流：手绘点列只增不减，
/// 长度就是天然的版本号。
///
/// 缓存挂在 `OverlayCache` 上（随覆盖层创建/释放），所以"一次圈选"内的所有帧共享它；
/// 松手（`live=false`）时不走这里 —— 那条路径用的是 `auto_complete` 的最终结果。
fn preview_cached(cache: &mut OverlayCache, local: &[(i32, i32)], throttle: bool) -> Vec<(i32, i32)> {
    let n = local.len();
    let stale = !throttle
        || cache.preview.is_empty()
        // 变短（松手重画、撤销、切换形状）→ 立刻重算
        || n < cache.preview_n
        || n >= cache.preview_n + PREVIEW_RECALC_EVERY;
    if stale {
        cache.preview = crate::lasso::preview_complete(local);
        cache.preview_n = n;
    }
    cache.preview.clone()
}

/// 「挖洞」= 用全 0 颜色做一次非零环绕填充。
///
/// 为什么包装而不复制实现：两份行扫描算法必然漂移（这份已经因为「注释写奇偶、实现是 nonzero」
/// 纠过一次）。名字叫 clear，是因为在预乘语义下它干的就是「清成透明」。
fn clear_polygon_nonzero(buf: &mut [u8], vw: usize, vh: usize, pts: &[(i32, i32)], clip: Clip) {
    fill_polygon_nonzero(buf, vw, vh, pts, clip, |dst, _| dst.copy_from_slice(&HOLE));
}

/// 一层遮罩（不区分"全量/增量"，范围由 `clip` 决定）。
///
/// 三态规则（单测锁死）：
///   0-1 点 -> 整面全 0（什么都没画）
///   2  点 -> 只画轨迹，**不压暗**（拖动刚过 3px 就压暗的话，屏幕会闪一下黑）
///   >=3 点 -> 压暗 -> 按笔画多边形挖洞 -> 描边
///
/// 描边**始终闭合**（ 需求②，2026-11-11 master 拍板）。
/// ⚠ 改造前这里是 `if live { pts.to_vec() } else { closed_ring(pts) }`，当时担心
///   "那条斜线用户没画过"；现在拖动中画的就是补全后的最外圈，那条斜线正是松手后会得到的边，
///   不画它反而会看到松手瞬间"啪"地跳一下 —— 那才是 master 说的"显示异常"。
///   挖洞本来就是隐式闭合（`(i+1)%n`），现在描边与挖洞口径一致。
fn draw_mask(
    buf: &mut [u8],
    vw: usize,
    vh: usize,
    pts: &[(i32, i32)],
    clip: Clip,
    p: &MaskPreset,
    live: bool,
    no_dim: bool,
) {
    if vw == 0 || vh == 0 || buf.len() < vw * vh * 4 {
        return;
    }
    let inner = p.rings.last();
    if pts.len() < 3 {
        fill_rect(buf, vw, vh, clip, HOLE);
        if pts.len() == 2 {
            if let Some(r) = inner {
                draw_polyline(buf, vw, vh, pts, r, clip, p.aa);
            }
        }
        return;
    }
    let _ = live;
    if no_dim {
 // 拍板①（2026-11-11 master 选 A）：矩形/椭圆刚起手、框还没拖到
        // `lasso::MIN_AREA` 时，**只画框线、不压暗整屏**。否则一按下整块屏幕就黑，
        // 框再慢慢长大 —— 那会闪一下，与"刚起笔不压暗"的既有手感也不一致。
        // 实现上只需把底铺成透明，跳过挖洞（本来就全透明），描边照画。
        fill_rect(buf, vw, vh, clip, HOLE);
    } else {
        fill_rect(buf, vw, vh, clip, p.dim);
        clear_polygon_nonzero(buf, vw, vh, pts, clip);
    }
    let ring = closed_ring(pts);
    for r in p.rings {
        draw_polyline(buf, vw, vh, &ring, r, clip, p.aa);
    }
}

// ─── 烘进截图的痕迹（与屏幕描边**分开**，因为它落在真实内容上）───

/// 烘焙描边：rgba(100,255,255,0.70) 的预乘值 → B=G=179, R=70。
///
/// ⚠ 不能直接用预设的内圈色：默认档内圈是白 92%，打在白色页面上等于没画 ——
///   "看不到痕迹"正是这次要修的问题。青线在明暗底上都成立。
pub const MARK_EDGE: [u8; 4] = [179, 179, 70, 179];
/// 烘焙描边线宽。屏幕上用 2px(+暗晕) 是为了"看得见"；实测最小选区高 41px，
/// 6px 的线会吃掉 15% 的高度。
pub const MARK_EDGE_W: i32 = 1;
/// 烘焙余量压暗的目标 alpha（≈25%）。屏幕上用 40%，图里更低：余量里常有真内容。
pub const MARK_DIM_ALPHA: u8 = 64;

/// 把预乘色的 alpha 缩到 `target`，颜色通道同比缩放（保住色相）。
fn dim_scaled(c: [u8; 4], target: u8) -> [u8; 4] {
    if c[3] == 0 {
        return [0, 0, 0, target];
    }
    let f = target as f32 / c[3] as f32;
    [
        (c[0] as f32 * f).round().clamp(0.0, 255.0) as u8,
        (c[1] as f32 * f).round().clamp(0.0, 255.0) as u8,
        (c[2] as f32 * f).round().clamp(0.0, 255.0) as u8,
        target,
    ]
}

/// 把圈选痕迹烘进截图（原地改 **BGRA**）。`poly` 是屏幕坐标，`origin` 是截图左上角。
///
/// 语义：圈内**一个像素都不动**（送模型的内容必须原样）；圈外（含 30px 外扩）压暗
/// `MARK_DIM_ALPHA`；圈上画 `MARK_EDGE` 细线。全部走 `Blend` —— 余量里的内容要留着可见。
///
/// ⚠ 必须在 `capture_region_to_png` 的 `pixel.swap(0, 2)` **之前**调用：常量是预乘 BGRA。
fn bake_lasso_mark(buf: &mut [u8], w: usize, h: usize, poly: &[(i32, i32)], origin: (i32, i32)) {
    if w == 0 || h == 0 || poly.len() < 3 || buf.len() < w * h * 4 {
        return;
    }
    let area = w * h * 4;
    let local: Vec<(i32, i32)> =
        poly.iter().map(|&(px, py)| (px - origin.0, py - origin.1)).collect();
    let orig = buf[..area].to_vec();
    let dim = dim_scaled(current_preset().dim, MARK_DIM_ALPHA);
    // ① 整张铺压暗（混合，不是覆盖）
    for px in buf[..area].chunks_exact_mut(4) {
        blend_premul(px, dim, 1.0);
    }
    // ② 圈内恢复原像素 —— 复用同一条扫描线，只把写入器换成"拷回"
    let full = Clip::full(w, h);
    fill_polygon_nonzero(buf, w, h, &local, full, |dst, idx| {
        dst.copy_from_slice(&orig[idx..idx + 4])
    });
    // ③ 圈上一圈细线
    let ring = Ring { color: MARK_EDGE, w: MARK_EDGE_W, dash: None };
    draw_polyline(buf, w, h, &closed_ring(&local), &ring, full, true);
}

/// 遮罩像素算法（纯函数，不碰任何 Win32 —— 单测直接喂一个 buf 就能验）。
///
/// 兼容入口：等价于 `legacy` 档 + 闭合描边（改造前的行为）。新增能力走 `render_overlay_pixels_with`。
pub fn render_overlay_pixels(buf: &mut [u8], vw: usize, vh: usize, pts: &[(i32, i32)]) {
    draw_mask(buf, vw, vh, pts, Clip::full(vw, vh), preset_of("legacy"), false, false);
}

/// 生产入口：按档位渲染整面（脏矩形由调用方另行裁剪，见 `OverlayCache::paint`）。
pub fn render_overlay_pixels_with(
    buf: &mut [u8],
    vw: usize,
    vh: usize,
    pts: &[(i32, i32)],
    preset: &MaskPreset,
    live: bool,
) {
    draw_mask(buf, vw, vh, pts, Clip::full(vw, vh), preset, live, false);
}

/// 同上，但可关掉压暗（ 拍板①：矩形/椭圆小框时只画框线）。
pub fn render_overlay_pixels_with_ex(
    buf: &mut [u8],
    vw: usize,
    vh: usize,
    pts: &[(i32, i32)],
    preset: &MaskPreset,
    live: bool,
    no_dim: bool,
) {
    draw_mask(buf, vw, vh, pts, Clip::full(vw, vh), preset, live, no_dim);
}

pub fn get_virtual_screen_bounds() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

 /// force_disarm 幂等 —— 重复调用安全，且 armed/key_block/capturing 双源全部复位。
    #[test]
    fn toolbar_rejects_clicks_lines_and_tiny_areas() {
        let accepted = |raw: &[(i32, i32)]| {
            crate::lasso::auto_complete(raw, 0, 0, 1920, 1080)
                .is_some_and(|g| meaningful_selection(&g))
        };
        assert!(!accepted(&[]));
        assert!(!accepted(&[(20, 20)]));
        assert!(!accepted(&[(20, 20), (100, 100), (140, 140)]));
        assert!(!accepted(&crate::lasso::expand_rect((20, 20), (23, 23))));
        assert!(accepted(&crate::lasso::expand_rect((20, 20), (110, 50))));
        assert!(accepted(&crate::lasso::expand_ellipse((20, 20), (110, 50))));
        assert!(accepted(&[(10, 10), (90, 20), (65, 65), (25, 50), (10, 10)]));
    }

    #[test]
    fn force_disarm_idempotent() {
        // 构造"进得去"状态
        crate::hotkey::set_armed(true);
        set_armed(true);
        CAPTURING.store(true, Ordering::SeqCst);
        crate::lasso::set_key_block(true);
        assert!(is_armed() && is_capturing() && crate::lasso::key_blocking());

        // 第一次复位
        force_disarm();
        assert!(!is_armed(), "capture.armed 应复位");
        assert!(!is_capturing(), "capturing 应复位");
        assert!(!crate::lasso::key_blocking(), "key_block 应复位");
        assert!(!crate::hotkey::is_armed(), "hotkey.armed 应复位");

        // 第二次（幂等）：仍安全且不复活
        force_disarm();
        assert!(!is_armed() && !is_capturing() && !crate::lasso::key_blocking());
    }

    // ── 遮罩样式（五档 + 抗锯齿 + 去弦）──

    fn px_at(buf: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * w + x) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    /// T11：`legacy` 档必须是硬边 —— 像素只能是四个常量之一，不得出现任何混合值。
    #[test]
    fn legacy_preset_is_hard_edged() {
        let (w, h) = (80usize, 80usize);
        let mut buf = vec![0u8; w * h * 4];
        let tri = [(10, 10), (70, 20), (40, 70)];
        render_overlay_pixels_with(&mut buf, w, h, &tri, preset_of("legacy"), false);
        let allowed = [HOLE, DIM, HALO, EDGE];
        for (i, p) in buf.chunks_exact(4).enumerate() {
            assert!(
                allowed.iter().any(|c| c == p),
                "legacy 出现混合值 {p:?} @px{i} —— 硬边档不许抗锯齿"
            );
        }
    }

    /// T12：AA 档必须真的平滑 —— 描边要有多个覆盖率档位，而不是只有一个满值。
    #[test]
    fn aa_smooths_the_ring() {
        let (w, h) = (80usize, 80usize);
        let mut buf = vec![0u8; w * h * 4];
        // 斜线：2 点帧不压暗，只看描边本身
        render_overlay_pixels_with(&mut buf, w, h, &[(10, 10), (70, 66)], preset_of("hairline"), true);
        let mut vals = std::collections::BTreeSet::new();
        for p in buf.chunks_exact(4) {
            if p[3] > 0 {
                vals.insert(p[3]);
            }
        }
        assert!(
            vals.len() >= 3,
            "抗锯齿应产生多个覆盖率档位，实测只有 {:?}（说明仍是硬边）",
            vals
        );
    }

    /// T13：设置闭集与像素表必须逐字对齐 —— 缺一档就是"能选但静默回落"。
    #[test]
    fn mask_styles_cover_presets() {
        let keys: Vec<&str> = MASK_PRESETS.iter().map(|p| p.key).collect();
        assert_eq!(
            keys.len(),
            crate::settings::MASK_STYLES.len(),
            "档数与设置闭集不一致"
        );
        for k in crate::settings::MASK_STYLES {
            assert!(keys.contains(&k), "设置里有 {k}，MASK_PRESETS 里没有");
        }
        for k in &keys {
            assert!(
                crate::settings::MASK_STYLES.contains(k),
                "MASK_PRESETS 里有 {k}，设置闭集里没有"
            );
        }
        assert_eq!(preset_of("double").key, "double");
        assert_eq!(preset_of("垃圾").key, "double", "未知档必须回落 double");
    }

    /// T15：拖动中**必须**画闭合弦 —— 首末点连线中点附近要出现描边。
    ///
 /// 需求②（2026-11-11 master 拍板）之前，这条测试是反向的
    /// （叫 `live_stroke_has_no_chord`，断言拖动中**不**许出现弦）。改判据的原因：
    /// 拖动中画的是"松手后会得到的那个形状"，那条弦正是松手后补上的边；
    /// 不画它，用户就会在松手瞬间看到轮廓"啪"地跳一下 —— 那才是"显示异常"。
    /// ⚠ 若日后有人把 `draw_mask` / `paint_into` 改回 live 分支，这条会红，别当 bug 修。
    #[test]
    fn live_stroke_has_chord() {
        let (w, h) = (120usize, 120usize);
        let pts = [(10, 10), (100, 12), (60, 100)];
        let mut live = vec![0u8; w * h * 4];
        render_overlay_pixels_with(&mut live, w, h, &pts, preset_of("hairline"), true);
        let mut done = vec![0u8; w * h * 4];
        render_overlay_pixels_with(&mut done, w, h, &pts, preset_of("hairline"), false);

        // 首末连线的中点；那里不是折线的任何一段，只可能是"弦"
        let (mx, my) = ((10 + 60) / 2, (10 + 100) / 2);
        // 描边 alpha = 235（局部混合后仍 > 180）；DIM 只有 102、HOLE 是 0
        let edge_near = |buf: &Vec<u8>| -> bool {
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let x = (mx + dx).clamp(0, w as i32 - 1) as usize;
                    let y = (my + dy).clamp(0, h as i32 - 1) as usize;
                    if px_at(buf, w, x, y)[3] >= 180 {
                        return true;
                    }
                }
            }
            false
        };
        assert!(
            edge_near(&done),
            "闭合时中点应出现描边 —— 对照位失效，说明本判据测不到弦"
        );
        assert!(
            edge_near(&live),
            "拖动中没有画出闭合弦 —— 松手时会看到轮廓突变（需求②要的正是拖动中即所见）"
        );
        // 更进一步：拖动帧与完成帧的弦位像素必须一模一样（零突变）
        assert_eq!(
            live, done,
            "拖动帧与松手帧的像素不一致 —— 松手会看到跳变"
        );
    }

    /// T4：描边外扩量必须被 `STROKE_PAD` 覆盖（否则脏矩形会留一圈残影）。
    ///
 /// 需求③之后，最粗的档从 `glow`（6px）变成 `marker`（12px），
    /// 所以这里换成 `marker` 当"最坏情况" —— 判据本身不变，只是对照位跟着换了。
    #[test]
    fn stroke_pad_covers_polyline_extent() {
        let (w, h) = (220usize, 220usize);
        let pts = [(60, 60), (160, 70), (110, 160)];
        let mut buf = vec![0u8; w * h * 4];
        // marker 最粗 12px（半宽 6 + 0.5）—— 全档里外扩最大的一个
        render_overlay_pixels_with(&mut buf, w, h, &pts, preset_of("marker"), false);
        let (bx, by, bw, bh) = crate::lasso::bbox_of(&pts).unwrap();
        let mut maxx = i32::MIN;
        let mut maxy = i32::MIN;
        for y in 0..h {
            for x in 0..w {
                // 3 点以上整面是 DIM，所以"描边像素"= 既不是 DIM 也不是 HOLE 的那些
                let q = px_at(&buf, w, x, y);
                if q[3] > 0 && q != DIM_COOL {
                    maxx = maxx.max(x as i32);
                    maxy = maxy.max(y as i32);
                }
            }
        }
        let pad_x = maxx - (bx + bw as i32 - 1);
        let pad_y = maxy - (by + bh as i32 - 1);
        assert!(
            pad_x <= STROKE_PAD && pad_y <= STROKE_PAD,
            "描边外扩 ({pad_x},{pad_y}) 超过 STROKE_PAD={STROKE_PAD}"
        );
    }

    /// 2 点中间态在 AA 档下也不许压暗（既有 legacy 断言的对照位）。
    #[test]
    fn aa_mid_state_does_not_dim() {
        let (w, h) = (60usize, 60usize);
        let mut buf = vec![0u8; w * h * 4];
        render_overlay_pixels_with(&mut buf, w, h, &[(5, 5), (40, 40)], preset_of("double"), true);
        assert!(
            !buf.chunks_exact(4).any(|p| p == &DIM_COOL[..]),
            "2 点帧不得出现压暗色"
        );
    }

    /// 取函数体（花括号配平）。用于源码级判据，比整文件 grep 精确。
    fn body_of<'a>(src: &'a str, sig: &str) -> &'a str {
        let i = src.find(sig).unwrap_or_else(|| panic!("找不到 {sig}"));
        let rest = &src[i..];
        let open = rest.find('{').expect("找不到函数体");
        let mut depth = 0i32;
        for (k, ch) in rest[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return &rest[open..open + k + 1];
                    }
                }
                _ => {}
            }
        }
        panic!("花括号不配平: {sig}");
    }

    /// T1：增量渲染必须与全量渲染**字节级**相同。
    #[test]
    fn incremental_equals_full_bytes() {
        let (w, h) = (120usize, 100usize);
        let preset = preset_of("double");
        let mut inc = vec![0u8; w * h * 4];
        let mut prev: Option<Clip> = None;
        let mut pts: Vec<(i32, i32)> = Vec::new();
        for frame in 0..20 {
            pts.push((20 + frame as i32 * 3, 30));
            pts.push((20 + frame as i32 * 3, 60));
            prev = paint_into(&mut inc, w, h, &pts, prev, false, preset, true, false);
            let mut full = vec![0u8; w * h * 4];
            render_overlay_pixels_with(&mut full, w, h, &pts, preset, true);
            assert_eq!(
                inc,
                full,
                "第 {frame} 帧增量与全量不一致（pts={}）",
                pts.len()
            );
        }
    }

    /// T2：增量只能碰脏矩形，不许退化成整屏。
    ///
 /// ⚠ 阈值系数 40 → 30（ 需求③，2026-11-11）：`STROKE_PAD` 4 → 7 之后，
    /// 这个 41×41 的方框脏区从 49² 涨到 55²，3025×40 = 121000 刚好越过 400×300 的整屏，
    /// 于是这条会红。**红的原因不是退化**（脏区仍只有整屏的 2.5%），是系数卡得太紧。
    /// 判据本意是"脏区必须远小于整屏"，30 仍然能抓住真正的退化（整屏时比值是 1）。
    #[test]
    fn incremental_never_touches_outside_dirty_rect() {
        let (w, h) = (400usize, 300usize);
        let preset = preset_of("double");
        let mut inc = vec![0u8; w * h * 4];
        let pts = [(180, 140), (220, 140), (220, 180), (180, 180)];
        let d1 = paint_into(&mut inc, w, h, &pts, None, false, preset, false, false);
        let d = paint_into(&mut inc, w, h, &pts, d1, false, preset, false, false).expect("应有脏区");
        assert!(
            d.area() * 30 <= (w * h) as i64,
            "脏区 {d:?} 面积 {} 过大（退化成全量？）",
            d.area()
        );
        for y in 0..h {
            for x in 0..w {
                if !d.contains(x as i32, y as i32) {
                    assert_eq!(
                        px_at(&inc, w, x, y),
                        preset.dim,
                        "脏区外的 ({x},{y}) 不是压暗底"
                    );
                }
            }
        }
    }

    /// T3：钩子路径里不许出现任何渲染 / GDI 调用 —— 这是本次改造要守住的回归。
    #[test]
    fn hook_path_never_renders() {
        let src = include_str!("capture.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        let bad = [
            concat!("render_overlay", "_pixels("),
            concat!("render_overlay", "_pixels_with("),
            concat!("draw_polyline", "("),
            concat!("UpdateLayeredWindow", "("),
            concat!("CreateDIBSection", "("),
            concat!("render_frame", "_now("),
        ];
        for sig in [
            "fn mouse_hook_proc(",
            "fn handle_mouse_event(",
            "fn handle_wheel(",
        ] {
            let body = body_of(prod, sig);
            for f in bad {
                assert!(!body.contains(f), "{sig} 体内出现 {f} —— 渲染必须留在渲染线程");
            }
        }
        assert!(
            body_of(prod, "fn handle_mouse_event(").contains(concat!("request", "_render(")),
            "handle_mouse_event 必须走 request_render"
        );
        assert!(
            body_of(prod, "fn handle_wheel(").contains(concat!("request", "_render(")),
            "handle_wheel 必须走 request_render"
        );
    }

    /// T5：`pt_dst` 必须跟虚拟屏原点，且必须**经由** `overlay_dst` 取值。
    #[test]
    fn overlay_dst_follows_virtual_origin() {
        assert_eq!(overlay_dst(0, 0), (0, 0));
        assert_eq!(overlay_dst(-1920, -200), (-1920, -200));
        assert_eq!(overlay_dst(1920, 0), (1920, 0));
        let src = include_str!("capture.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        let body = body_of(prod, "fn present(&mut self) -> bool {");
        assert!(
            body.contains(concat!("overlay", "_dst(")),
            "present 没有走 overlay_dst —— 改回 (0,0) 也不会红，判据就是死的"
        );
    }

    // ── 截图烘焙（痕迹进图）──

    fn white_bgra(w: usize, h: usize) -> Vec<u8> {
        vec![255u8; w * h * 4]
    }

    /// T7：圈内一个像素都不许动（送模型的内容必须原样）。
    #[test]
    fn bake_mark_leaves_inside_untouched() {
        let (w, h) = (60usize, 60usize);
        let mut buf = vec![0u8; w * h * 4];
        for (i, p) in buf.chunks_exact_mut(4).enumerate() {
            p[0] = (i % 251) as u8;
            p[1] = ((i * 7) % 253) as u8;
            p[2] = ((i * 13) % 249) as u8;
            p[3] = 255;
        }
        let orig = buf.clone();
        let poly = [(20, 20), (40, 20), (40, 40), (20, 40)];
        bake_lasso_mark(&mut buf, w, h, &poly, (0, 0));
        // 离边界 ≥3px 的内部必须逐字节等于原值
        for y in 23..38usize {
            for x in 23..38usize {
                let i = (y * w + x) * 4;
                assert_eq!(&buf[i..i + 4], &orig[i..i + 4], "圈内像素被改动 @({x},{y})");
            }
        }
    }

    /// T8：白底上余量压暗要落在预期值，描边必须是青色（BGRA 顺序反了会变黄绿）。
    #[test]
    fn bake_mark_dim_and_edge_colors() {
        let (w, h) = (80usize, 80usize);
        let mut buf = white_bgra(w, h);
        let poly = [(20, 20), (60, 20), (60, 60), (20, 60)];
        bake_lasso_mark(&mut buf, w, h, &poly, (0, 0));

        // 预乘混合：out = dim_premul + 255*(1 - 64/255)
        //   B: 11+191=202  G: 6+191=197  R: 4+191=195（DIM_COOL 缩到 alpha 64）
        let q = px_at(&buf, w, 2, 2);
        assert!((q[0] as i32 - 202).abs() <= 3, "余量 B 通道应约 202，实际 {q:?}");
        assert!((q[1] as i32 - 197).abs() <= 3, "余量 G 通道应约 197，实际 {q:?}");
        assert!((q[2] as i32 - 195).abs() <= 3, "余量 R 通道应约 195，实际 {q:?}");

        // 描边：白底上 ≈ (146,255,255) RGBA ⇒ BGRA 里 B=G=255, R=146
        let mut found = false;
        for y in 0..h {
            for x in 0..w {
                let p = px_at(&buf, w, x, y);
                if p[0] >= 250 && p[1] >= 250 && (p[2] as i32 - 146).abs() <= 8 {
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        assert!(found, "没找到青色描边 —— 常量可能被当成 RGBA 用了（B/R 会互换）");
    }

    /// T9：烘焙后必须整张不透明（真 alpha 会让卡片里出现透明格）。
    #[test]
    fn bake_mark_keeps_opaque() {
        let (w, h) = (40usize, 40usize);
        let mut buf = white_bgra(w, h);
        bake_lasso_mark(&mut buf, w, h, &[(5, 5), (35, 5), (35, 35), (5, 35)], (0, 0));
        assert!(buf.chunks_exact(4).all(|p| p[3] == 255), "出现非 255 的 alpha");
    }

    /// T10：烘焙必须发生在 B/R 交换之前、存盘之前（源码级）。
    #[test]
    fn mark_is_baked_before_save() {
        let src = include_str!("capture.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        let bake = prod.find(concat!("bake_lasso", "_mark(")).expect("找不到烘焙调用点");
        let swap = prod.find(concat!("pixel.swap(0, ", "2)")).expect("找不到 B/R 交换");
        let save = prod.find(concat!("img.", "save(")).expect("找不到存盘");
        assert!(bake < swap, "烘焙必须在 swap(0,2) 之前（常量是预乘 BGRA）");
        assert!(bake < save, "烘焙必须在存盘之前");
    }

    // ── B1：遮罩（圈外压暗 / 圈内真透明 / 半透明描边）──

    /// A3：圈外压暗、圈内**真透明**（预乘全 0）。这是「圈内清晰」的唯一判据。
    #[test]
    fn mask_dims_outside_and_punches_hole() {
        let (w, h) = (100usize, 100usize);
        let mut buf = vec![7u8; w * h * 4];
        let sq = [(10, 10), (90, 10), (90, 90), (10, 90)];
        render_overlay_pixels(&mut buf, w, h, &sq);
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * w + x) * 4;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        assert_eq!(px(50, 50), HOLE, "圈内必须真透明，才能露出实时桌面");
        assert_eq!(px(1, 1), DIM, "圈外必须压暗");
        assert_eq!(px(98, 98), DIM, "圈外右下角也要压暗");
    }

    /// A3：2 点中间态**绝不压暗** —— 否则拖动刚过 3px 时整屏会闪一下黑。
    #[test]
    fn mask_mid_state_does_not_dim() {
        let (w, h) = (60usize, 60usize);
        let mut one = vec![9u8; w * h * 4];
        render_overlay_pixels(&mut one, w, h, &[(5, 5)]);
        assert!(one.iter().all(|&b| b == 0), "1 点：整面全 0");

        let mut two = vec![9u8; w * h * 4];
        render_overlay_pixels(&mut two, w, h, &[(5, 5), (40, 40)]);
        assert!(
            two.chunks_exact(4).all(|p| p == &HOLE[..] || p == &EDGE[..]),
            "2 点：只允许透明或描边像素，不得出现压暗"
        );
        assert!(two.chunks_exact(4).any(|p| p == &EDGE[..]), "2 点也要看得见轨迹");
    }

    /// 拍板①：矩形/椭圆「框还没拖过 MIN_AREA」时只画框线、不压暗。
    ///
    /// 判据两半都要验：
    /// - 小框（10×10）→ 整面不得出现压暗色，但必须看得见框线；
    /// - 框长过 24 → 立刻恢复压暗（否则用户永远等不到"外面变暗"的定稿感）；
    /// - 手绘模式即使很小也必须压暗（`mode == "free"` 不进这条规则）。
    #[test]
    fn small_rect_preview_does_not_dim() {
        let (w, h) = (120usize, 120usize);
        let preset = preset_of("double");
        // 小框：手势跨度 10×10，展开成 4 点矩形
        let small = [(50, 50), (60, 50), (60, 60), (50, 60)];
        let mut buf = vec![7u8; w * h * 4];
        render_overlay_pixels_with_ex(&mut buf, w, h, &small, preset, true, true);
        assert!(
            buf.chunks_exact(4).all(|p| p != &preset.dim[..]),
            "小框拖动中不得压暗整屏（拍板①选 A）"
        );
        assert!(
            buf.chunks_exact(4).any(|p| p[3] > 0 && p != &HOLE[..]),
            "小框也要看得见框线"
        );
        // 框长过 MIN_AREA：同一份点列换成不 no_dim ⇒ 必须压暗
        let big = [(10, 10), (110, 10), (110, 110), (10, 110)];
        let mut buf2 = vec![7u8; w * h * 4];
        render_overlay_pixels_with_ex(&mut buf2, w, h, &big, preset, true, false);
        assert_eq!(px_at(&buf2, w, 1, 1), preset.dim, "框够大就必须压暗");
        // 判据函数本身：手绘永不 no_dim，小框/大框/单点各有定论
        assert!(!wants_no_dim("free", true, &[(0, 0), (5, 5)]), "手绘不进这条规则");
        assert!(wants_no_dim("rect", true, &[(0, 0), (10, 10)]), "小框 → 不压暗");
        assert!(!wants_no_dim("rect", true, &[(0, 0), (100, 100)]), "大框 → 压暗");
        assert!(!wants_no_dim("rect", false, &[(0, 0), (10, 10)]), "松手后一律压暗");
        assert!(!wants_no_dim("ellipse", true, &[]), "空点列不压暗也不误判");
    }

    /// A3：常量必须是**预乘**的（颜色通道 <= alpha），且描边必须半透明。
    #[test]
    fn mask_constants_are_premultiplied() {
        for c in [DIM, HOLE, HALO, EDGE] {
            assert!(
                c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3],
                "预乘约束被破坏（{c:?}）：颜色通道大于 alpha 会让 DWM 越界加色、边缘发白"
            );
        }
        assert!(DIM[3] > 0, "圈外必须真的压暗");
        assert!(EDGE[3] > 0 && EDGE[3] < 255, "描边必须半透明（原实现 alpha=255 不透明）");
    }

 /// A3 扩展（ 需求③）：**每一档、每一圈**的颜色都必须预乘合法。
    ///
    /// 为什么单独加一条：上面的老断言只盯着 4 个具名常量，新增的 `marker` / `neon`
    /// 颜色是直接写在 `MASK_PRESETS` 里的字面量 —— 手算错一位就会边缘发白，
    /// 而那种"看起来只是有点脏"的错最容易漏掉。
    #[test]
    fn every_preset_ring_color_is_premultiplied() {
        for p in MASK_PRESETS {
            for c in [p.dim] {
                assert!(
                    c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3],
                    "档 {} 的 dim 违反预乘约束（{c:?}）",
                    p.key
                );
            }
            for r in p.rings {
                let c = r.color;
                assert!(
                    c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3],
                    "档 {} 的描边颜色违反预乘约束（{c:?}，w={}）",
                    p.key,
                    r.w
                );
                assert!(r.w > 0, "档 {} 有线宽为 0 的圈（画不出来）", p.key);
                assert!(
                    r.w / 2 + 1 <= STROKE_PAD,
                    "档 {} 的线宽 {} 超出 STROKE_PAD={}，脏矩形会留残影",
                    p.key,
                    r.w,
                    STROKE_PAD
                );
            }
            assert!(!p.rings.is_empty(), "档 {} 一圈都没画", p.key);
        }
    }

    /// A1：全文件只允许「1 处定义 + 1 处调用」—— 截图只截一张。
    /// 用 concat! 拼针，避免断言文本自己命中自己。
    #[test]
    fn only_one_screenshot_call_site() {
        let src = include_str!("capture.rs");
        // 只看生产代码段（#[cfg(test)] 之前）——否则断言消息里的函数名会自己命中自己
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        let needle = concat!("capture_region_to", "_png(");
        assert_eq!(prod.matches(needle).count(), 2, "生产代码里截图调用点多于 1 个（要求：全程只截一张）");
    }

    /// A3：截图必须发生在覆盖层隐藏**之后**，否则每张送给 AI 的图都会被压暗一层。
    #[test]
    fn shot_happens_after_overlay_hidden() {
        let src = include_str!("capture.rs");
        let hide = src
            .find(concat!("// KMP_SHOT_HIDE", "_OVERLAY"))
            .expect("隐藏锚点 // KMP_SHOT_HIDE_OVERLAY 不见了");
        let shot = src
            .find(concat!("capture_region_to", "_png(shot"))
            .expect("截图调用点不见了（应为 capture_region_to_png(shot.0, ...)）");
        assert!(hide < shot, "必须先 hide_overlay + DwmFlush，再 capture_region_to_png");
    }
}
