//! Android / 非 Windows 下的 `capture` 模块**替身**（名额占位，不是降级实现）。
//!
//! ⚠ 存在的理由与边界（2026-09-30，Android 移植）：
//!   真实 `capture.rs` 通篇是 Win32 —— `WH_MOUSE_LL` 全局钩子、屏幕采集、透明覆盖层、
//!   `GetWindowRect` 实时命中判定 —— 在 Android 上**一行都编不过**，而它被
//!   `lib.rs` / `context.rs` 等处**约 30 处**引用。
//!   与其在 30 个调用点各写一份 `#[cfg]`（漏一处就是编译错误，改着改着还容易把
//!   Windows 侧改坏），不如让非 Windows 侧顶上**同名模块**：调用点一行不动，
//!   而本文件带 `#[cfg(not(windows))]` ⇒ **Windows 编译时根本不参与**，零回归面。
//!
//! ⚠ 这里是**空实现**，不是「尽力而为的降级」：
//!   Android 的圈选/取图是另一套输入模型（没有全局鼠标钩子，走 WebView
//!   `getCoalescedEvents`；取图走 WebView 截图而非 BitBlt），由 Phase 1 另起炉灶。
//!   因此这里宁可返回中性值（`false` / `None` / 全零矩形），也不伪造一个看起来
//!   「像样」的语义 —— 伪造出来的值是**不可证伪**的，比明着没有更难查。
#![allow(dead_code)]

/// 与 `capture::CaptureEvent` **字段逐一对应**的替身。
///
/// ⚠ 字段名/顺序必须与 `capture.rs` 保持一致：`lib.rs` 里有一处
///   `match` 直接按这些字段名解构（`CaptureEvent::Done { x, y, w, h, points, .. }`），
///   名字对不上会在**编译期**报错 —— 这条对应关系是刻意保留的哨兵。
#[derive(Debug, Clone)]
pub enum CaptureEvent {
    Done {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        points: Vec<(i32, i32)>,
        auto_expanded: bool,
        scroll_offset: (i64, i64),
        image_path: String,
        /// 与 `capture::CaptureEvent::Done` 的同名字段逐一对应。
        ///
        /// 非 Windows 恒为「用不了」（`unavailable()`）⇒ 界面按"不落痕迹"处理，
        /// 与"平板上没有全局圈选"这件事一致（不是降级，是事实）。
        verdict: crate::trace_bridge::TraceVerdict,
    },
    Cancel,
    BallDrag(bool),
    BallHover(bool),
    BallTap,
}

/// 非 Windows 恒 `false`：没有全局鼠标钩子，就没有「拖动中」这个事实来源。
pub fn is_ball_dragging() -> bool {
    false
}

pub fn begin_session() -> String {
    String::new()
}

/// 恒 `None`：没有圈选会话 ⇒ 判读链路里的会话打点（`obs::log_kv`）自动跳过。
pub fn current_session() -> Option<String> {
    None
}

pub fn set_ball_rect(_rect: Option<(i32, i32, i32, i32)>) {}

pub fn set_ball_hwnd(_hwnd: Option<isize>) {}

/// 与 `capture::set_app_hwnd` 逐一对应：非 Windows 没有主窗句柄这个概念。
pub fn set_app_hwnd(_hwnd: Option<isize>) {}

pub fn set_armed(_v: bool) {}

pub fn is_armed() -> bool {
    false
}

pub fn is_capturing() -> bool {
    false
}

pub fn force_disarm() {}

pub fn disarm_reason(_reason: &str) {}

pub fn finish_lasso_on_release() {}

/// 恒全零：没有虚拟屏这个概念（Android 由系统合成窗口，无多显示器拼接坐标系）。
/// 调用方（`ball_monitor_bounds` / `current_monitors`）只在**取不到 monitor 信息**时
/// 才回退到这里，正常路径不会经过。
pub fn get_virtual_screen_bounds() -> (i32, i32, i32, i32) {
    (0, 0, 0, 0)
}

/// 返回一条**永不产出事件、但保持打开**的通道。
///
/// ⚠ 为什么要把发送端 `mem::forget` 而不是直接丢掉：
///   `lib.rs` 的消费线程是 `for event in capture_rx { …. }`。发送端一丢，通道立刻
///   close、循环**当场结束**、线程退出 —— 那会让「捕捉线程已启动」这句日志成为假话。
///   留住发送端 = 通道开着、永远没有事件，与 Android 的真实语义一致（捕捉机制尚不存在）。
pub fn start_capture() -> std::sync::mpsc::Receiver<CaptureEvent> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::mem::forget(tx);
    rx
}
