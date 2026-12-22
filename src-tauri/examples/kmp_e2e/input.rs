//! 合成输入（SendInput）—— 热键序列 + 鼠标笔画轨迹。
//!
//! ⚠⚠ **会占用真实鼠标键盘** —— 合成输入与真人输入无法共存。
//!     调用前请确认没人在用这台电脑（设计文档 §7.1 的硬约束）。
//!
//! 关键事实（决定本文件的形状）：
//!   · 圈选入口是**热键长按语义**（`hotkey.rs:291-303`）：按下 arm，**松开才收尾**。
//!     ⇒「按住热键 + 画 + 松开」必须在**同一次注入里连续完成**，不能拆成独立命令。
//!   · 套索按 `POINT_MIN_GAP = 3`（`lasso.rs:18`）采点 ⇒ 笔画**必须有中间点与延时**，
//!     一步跳到终点会只采到 2 个点，`auto_complete` 生成不出有效几何。
//!   · `SendInput` 的坐标是 **0..65535 归一化**（`MOUSEEVENTF_ABSOLUTE` +
//!     `MOUSEEVENTF_VIRTUALDESK` ⇒ 相对整个虚拟屏）。

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEINPUT,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_VIRTUALDESK, VIRTUAL_KEY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// 左 Alt 的**具体**虚拟键。`RegisterHotKey` 的 `MOD_ALT` 认的是它 ——
/// 发通用的 `VK_MENU(0x12)` 不一定能让系统进入「Alt 已按下」的状态。
pub const VK_LMENU: VIRTUAL_KEY = 0xA4;
pub const VK_LCONTROL: VIRTUAL_KEY = 0xA2;
pub const VK_LSHIFT: VIRTUAL_KEY = 0xA0;
pub const VK_LWIN: VIRTUAL_KEY = 0x5B;
/// 反引号 `` ` ``（`VK_OEM_3`）—— 默认主热键的按键部分。
pub const VK_OEM_3: VIRTUAL_KEY = 0xC0;

fn virtual_screen() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

/// 屏幕坐标 → `SendInput` 的 0..65535 归一化坐标。
fn normalize(x: i32, y: i32) -> (i32, i32) {
    let (vx, vy, vw, vh) = virtual_screen();
    let nx = ((x - vx) as f64 * 65535.0 / (vw.max(2) - 1) as f64).round() as i32;
    let ny = ((y - vy) as f64 * 65535.0 / (vh.max(2) - 1) as f64).round() as i32;
    (nx.clamp(0, 65535), ny.clamp(0, 65535))
}

fn send(inputs: &[INPUT]) -> u32 {
    if inputs.is_empty() {
        return 0;
    }
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) }
}

fn mouse_input(flags: u32, x: i32, y: i32) -> INPUT {
    let mut i = INPUT::default();
    i.r#type = INPUT_MOUSE;
    i.Anonymous.mi = MOUSEINPUT {
        dx: x,
        dy: y,
        mouseData: 0,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: 0,
    };
    i
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut i = INPUT::default();
    i.r#type = INPUT_KEYBOARD;
    i.Anonymous.ki = KEYBDINPUT {
        wVk: vk,
        wScan: 0,
        dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
        time: 0,
        dwExtraInfo: 0,
    };
    i
}

fn move_flags() -> u32 {
    MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK
}

/// 移动光标到屏幕坐标。
pub fn mouse_move(x: i32, y: i32) {
    let (nx, ny) = normalize(x, y);
    send(&[mouse_input(move_flags(), nx, ny)]);
}

pub fn mouse_left_down() {
    let (nx, ny) = normalize(0, 0);
    send(&[mouse_input(MOUSEEVENTF_LEFTDOWN, nx, ny)]);
}

pub fn mouse_left_up() {
    let (nx, ny) = normalize(0, 0);
    send(&[mouse_input(MOUSEEVENTF_LEFTUP, nx, ny)]);
}

pub fn key_down(vk: VIRTUAL_KEY) {
    send(&[key_input(vk, false)]);
}

pub fn key_up(vk: VIRTUAL_KEY) {
    send(&[key_input(vk, true)]);
}

/// 合成一条从 `from` 到 `to` 的**直线笔画**（带中间点与延时）。
///
/// `steps` ≥ 8、单步位移建议 ≤ 40px —— 见文件头的采点约束。
pub fn stroke(from: (i32, i32), to: (i32, i32), steps: u32, step_ms: u64) {
    let steps = steps.max(8);
    mouse_move(from.0, from.1);
    std::thread::sleep(std::time::Duration::from_millis(step_ms.max(8)));
    mouse_left_down();
    std::thread::sleep(std::time::Duration::from_millis(step_ms.max(8)));
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let x = from.0 + ((to.0 - from.0) as f64 * t).round() as i32;
        let y = from.1 + ((to.1 - from.1) as f64 * t).round() as i32;
        mouse_move(x, y);
        std::thread::sleep(std::time::Duration::from_millis(step_ms.max(8)));
    }
    mouse_left_up();
}

/// 解析热键文本 → **要按下的虚拟键序列**（修饰键在前，主键在最后）。
///
/// ⚠ 返回键序列而不是 mods 位：`SendInput` 要的就是「按哪些键」。
///
/// ⚠ 为什么必须有这个函数：本机设置里的热键是 `Alt+A`（**不是**默认的 `Alt+\``）。
///   硬编码默认值的后果是「注入了但 app 毫无反应，且不报错」—— 首次真机跑就是这么栽的。
///   键名解析与 `hotkey.rs:key_name_to_vk` 保持同一套拼法（含 `` ` `` 与 Backquote 两式）。
pub fn parse_hotkey(s: &str) -> Result<Vec<VIRTUAL_KEY>, String> {
    let parts: Vec<&str> = s
        .split('+')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("热键为空".into());
    }
    let mut keys = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let is_last = i == parts.len() - 1;
        let vk = match p.to_ascii_lowercase().as_str() {
            "alt" => VK_LMENU,
            "ctrl" | "control" => VK_LCONTROL,
            "shift" => VK_LSHIFT,
            "win" | "super" | "meta" => VK_LWIN,
            _ => {
                if !is_last {
                    return Err(format!("未知修饰键：{p}（只支持 Alt/Ctrl/Shift/Win）"));
                }
                main_key_vk(p)?
            }
        };
        keys.push(vk);
    }
    Ok(keys)
}

/// 主键 → 虚拟键（与 `hotkey.rs` 接受的两套拼法一致）。
fn main_key_vk(k: &str) -> Result<VIRTUAL_KEY, String> {
    let up = k.to_ascii_uppercase();
    let b = up.as_bytes();
    if b.len() == 1 {
        let c = b[0];
        return match c {
            b'A'..=b'Z' | b'0'..=b'9' => Ok(c as VIRTUAL_KEY),
            _ => match c {
                b'`' => Ok(VK_OEM_3),
                b'-' => Ok(0xBD),
                b'=' => Ok(0xBB),
                b'[' => Ok(0xDB),
                b']' => Ok(0xDD),
                b'\\' => Ok(0xDC),
                b';' => Ok(0xBA),
                b'\'' => Ok(0xDE),
                b',' => Ok(0xBC),
                b'.' => Ok(0xBE),
                b'/' => Ok(0xBF),
                b' ' => Ok(0x20),
                _ => Err(format!("不支持的主键字符：{k}")),
            },
        };
    }
    match up.as_str() {
        "SPACE" => Ok(0x20),
        "ESC" | "ESCAPE" => Ok(0x1B),
        "BACKQUOTE" => Ok(VK_OEM_3),
        "SEMICOLON" => Ok(0xBA),
        "TAB" => Ok(0x09),
        "ENTER" => Ok(0x0D),
        _ => {
            if let Some(n) = up.strip_prefix('F').and_then(|x| x.parse::<u16>().ok()) {
                if (1..=12).contains(&n) {
                    return Ok(0x70 + n - 1);
                }
            }
            Err(format!("不支持的主键：{k}"))
        }
    }
}

/// 依次按下（修饰键在前），每键间隔 30ms —— 太快会被某些程序丢掉。
pub fn press_combo(keys: &[VIRTUAL_KEY]) {
    for k in keys {
        key_down(*k);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// 逆序抬起（主键先放）。
pub fn release_combo(keys: &[VIRTUAL_KEY]) {
    for k in keys.iter().rev() {
        key_up(*k);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// 释放可能被卡住的状态（异常路径兜底）。⚠ 热键是长按语义，
/// 中途失败而未松键会让 app 一直停在 armed 态，所以任何错误路径都必须调用。
pub fn release_all() {
    send(&[
        key_input(VK_OEM_3, true),
        key_input(VK_LMENU, true),
        key_input(VK_LCONTROL, true),
        key_input(VK_LSHIFT, true),
    ]);
}
