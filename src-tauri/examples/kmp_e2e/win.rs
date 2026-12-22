//! 窗口查找 / 激活 / 客户区换算 —— 实机测试模块的驱动层基础。
//!
//! ⚠ 本文件里所有 Win32 签名都**取自本地 crate 源码**
//! （`CARGO_HOME/registry/src/*/windows-sys-0.61.2/...`），**不是凭记忆写的**。
//! 项目里此前没有 `EnumWindows` / `SetForegroundWindow` 的既有用法可参考，故逐一核对。
//!
//! 设计要点：
//!   · `EnumWindows` 的回调经 `LPARAM` 收集结果（裸指针，单线程使用）；
//!   · **激活必须校验** —— 失败即报错退出，绝不静默继续（否则会圈到错误的窗口上）。

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, WM_CLOSE,
};

/// 一个可用于测试的目标窗口。
#[derive(Debug, Clone)]
pub struct Target {
    /// ⚠ `HWND = *mut c_void`（windows-sys 0.61）⇒ 裸指针，仅单线程使用。
    pub hwnd: HWND,
    pub title: String,
    pub exe: String,
    /// 客户区在**屏幕坐标**下的 (left, top, width, height)。
    pub client: (i32, i32, i32, i32),
}

impl Target {
    /// 取客户区内的相对比例点 → 屏幕坐标（比例圈选用）。
    pub fn point_at(&self, rx: f64, ry: f64) -> (i32, i32) {
        let (l, t, w, h) = self.client;
        (
            l + (w as f64 * rx).round() as i32,
            t + (h as f64 * ry).round() as i32,
        )
    }

    /// 一行描述（日志/CLI 用）。
    pub fn brief(&self) -> String {
        let (l, t, w, h) = self.client;
        format!(
            "hwnd={:?} exe={} client=({l},{t} {w}x{h}) title={}",
            self.hwnd, self.exe, self.title
        )
    }
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// 取窗口所属进程的可执行文件名（只取文件名，不含目录）。
fn window_exe(hwnd: HWND) -> String {
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return String::new();
    }
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut size) };
    unsafe { CloseHandle(h) };
    if ok == 0 {
        return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..size as usize]);
    full.rsplit(['\\', '/']).next().unwrap_or_default().to_string()
}

/// 客户区 → 屏幕坐标矩形。
fn client_screen_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    let mut rc = windows_sys::Win32::Foundation::RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetClientRect(hwnd, &mut rc) } == 0 {
        return None;
    }
    let mut pt = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    if unsafe { ClientToScreen(hwnd, &mut pt) } == 0 {
        return None;
    }
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    // 兜底：尺寸不合法或坐标是哨兵值（屏外）一律视为不可用
    if w <= 0 || h <= 0 || pt.x < -32000 || pt.y < -32000 {
        return None;
    }
    Some((pt.x, pt.y, w, h))
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> windows_sys::core::BOOL {
    let out = &mut *(lparam as *mut Vec<Target>);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    // ⚠ 最小化窗口必须排除：此时 `ClientToScreen` 返回的是「图标坐标」哨兵
    //    （实测 -25594/-25600 这类值），既非真实位置，也会让比例坐标算到屏幕外。
    //    阶段 1 首次 `--list-windows` 就抓到三个（Notepad / msedge / wps）。
    if IsIconic(hwnd) != 0 {
        return 1;
    }
    let title = window_title(hwnd);
    // 无标题的顶层窗口对测试没有意义（工具窗口、消息窗等）
    if title.trim().is_empty() {
        return 1;
    }
    if let Some(client) = client_screen_rect(hwnd) {
        out.push(Target {
            hwnd,
            title,
            exe: window_exe(hwnd),
            client,
        });
    }
    1
}

/// 枚举全部**可见且有标题**的顶层窗口。
pub fn list_visible() -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    let ptr = &mut out as *mut Vec<Target> as LPARAM;
    unsafe { EnumWindows(Some(enum_cb), ptr) };
    out.sort_by(|a, b| a.exe.cmp(&b.exe).then(a.title.cmp(&b.title)));
    out
}

/// 找目标窗口：`title_contains` 必中；`exe_contains` 可选（用于区分同名窗口）。
pub fn find(title_contains: &str, exe_contains: Option<&str>) -> Option<Target> {
    list_visible().into_iter().find(|t| {
        t.title.contains(title_contains)
            && exe_contains
                .map(|e| t.exe.to_ascii_lowercase().contains(&e.to_ascii_lowercase()))
                .unwrap_or(true)
    })
}

/// 激活窗口并**校验成功**。失败返回 `Err` —— 调用方必须中止，不得继续注入输入。
///
/// 三级兜底：`SetForegroundWindow` → `AttachThreadInput` 后再试 → 校验失败即报错。
/// （Windows 的前台锁定会拒绝非前台进程抢焦点，单靠一次调用不可靠。）
pub fn activate(t: &Target) -> Result<(), String> {
    unsafe {
        if SetForegroundWindow(t.hwnd) != 0 && GetForegroundWindow() == t.hwnd {
            return Ok(());
        }
        // 兜底：把自己的输入队列挂到当前前台线程上，绕过前台锁定
        let fg = GetForegroundWindow();
        let fg_tid = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        };
        let my_tid = GetCurrentThreadId();
        if fg_tid != 0 && fg_tid != my_tid {
            AttachThreadInput(my_tid, fg_tid, 1);
            let ok = SetForegroundWindow(t.hwnd);
            AttachThreadInput(my_tid, fg_tid, 0);
            if ok != 0 && GetForegroundWindow() == t.hwnd {
                return Ok(());
            }
        }
    }
    Err(format!(
        "激活失败：目标未被置为前台（{}）。⚠ 不得继续注入输入 —— 否则会圈到错误的窗口上。",
        t.brief()
    ))
}

/// 当前前台窗口是否就是目标（注入前/中的校验点）。
pub fn is_foreground(t: &Target) -> bool {
    unsafe { GetForegroundWindow() == t.hwnd }
}

/// 请窗口自行关闭（`WM_CLOSE`）—— 测试收尾时清理自己开的目标。
///
/// ⚠ **不要用 `Child::kill()`**：Windows 11 的记事本 `spawn()` 出来的往往只是
///   一个**代理进程**，杀它不会关掉真正的窗口。
///   实测：`kill()` 返回成功、我们还打印了「已关闭」，而 `tasklist` 里 notepad 仍在。
///   发 `WM_CLOSE` 才是「用户关窗口」的语义，不依赖是否持有那个进程句柄。
pub fn close(t: &Target) {
    unsafe {
        PostMessageW(t.hwnd, WM_CLOSE, 0, 0);
    }
}

/// 关闭并**确认真的关掉**：优雅关闭 → 等 → 仍活着则按窗口所属 PID 强杀。
///
/// ⚠ 三层缺一不可（实测每一层都单独失败过）：
///   ① `PostMessage(WM_CLOSE)` 是**异步**的 —— 只投递、不等待；我们的进程若紧接着退出，
///      目标根本来不及处理那条消息。
///   ② 所以要**轮询等窗口消失**。
///   ③ `Child::kill()` 杀的是我们 spawn 出的那个句柄，而 Windows 11 的记事本
///      那是**代理进程** —— 杀它不影响真正的窗口。必须按**窗口所属 PID** 来杀。
pub fn close_and_wait(t: &Target, timeout: std::time::Duration) -> bool {
    close(t);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < timeout {
        if !is_window(t.hwnd) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
    kill_window_process(t)
}

/// 该句柄是否还是有效窗口。
fn is_window(hwnd: HWND) -> bool {
    unsafe { IsWindow(hwnd) != 0 }
}

/// 按**窗口所属 PID** 强制结束进程（不按名字，避免误伤操作者自己的同类窗口）。
fn kill_window_process(t: &Target) -> bool {
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(t.hwnd, &mut pid) };
    if pid == 0 {
        return false;
    }
    let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if h.is_null() {
        return false;
    }
    let ok = unsafe { TerminateProcess(h, 0) } != 0;
    unsafe { CloseHandle(h) };
    ok
}
