//! Android / 非 Windows 下的 `hotkey` 模块**替身**（名额占位，不是降级实现）。
//!
//! ⚠ 存在的理由与边界（2026-09-30，Android 移植）：
//!   真实 `hotkey.rs` 是 Win32 `RegisterHotKey` + 消息泵（`GetMessageW` / `PeekMessageW`
//!   + 20ms 松开边沿轮询），在 Android 上编不过；它被 `lib.rs` / `settings.rs` 引用。
//!   本文件带 `#[cfg(not(windows))]` ⇒ **Windows 编译时根本不参与**，零回归面。
//!
//! ⚠ 语义选择：**显式失败**，不伪造成功。
//!   * `parse_hotkey` 一律 `Err` —— 不是「暂时没实现」，是 Android 上**不存在**
//!     `RegisterHotKey` 这个能力。返回一个「解析成功的假值」会让设置页显示一个
//!     永远不会生效的热键，那是静默失效。
//!   * `start_hotkey_pump` 会**应答**每条命令（回 `false` = 注册失败）而不是不应答 ——
//!     调用方是 `send()` 后 `recv()` 的同步等待模式，没有应答方就是**永久挂起**，
//!     比报错难查得多。
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;

/// 与 `hotkey::HotkeyDef` 字段一致（`lib.rs` 直接读 `.mods` / `.vk`）。
#[derive(Clone, Copy)]
pub struct HotkeyDef {
    pub mods: u32,
    pub vk: u32,
}

/// 与 `hotkey::PumpCmd` 变体一致（`lib.rs` 直接构造 `Unregister` / `ReRegister` / `Register`）。
///
/// ⚠ 尤其是 `reply` 的通道类型：三个变体都是 `Sender<bool>`，`lib.rs` 那边
///   `let ok = reply_rx.recv()` 后直接 `if !ok` —— 类型必须是 `bool`，改成 `()` 会在
///   调用点报错（这条对应关系是刻意保留的哨兵）。
pub enum PumpCmd {
    Register { def: HotkeyDef, reply: Sender<bool> },
    Unregister { reply: Sender<bool> },
    ReRegister { reply: Sender<bool> },
    /// 换圈法热键（2026-11-19 · m09928）：与上面三条平行的另一条注册槽。
    RegisterLassoMode { def: HotkeyDef, reply: Sender<bool> },
    UnregisterLassoMode { reply: Sender<bool> },
    ReRegisterLassoMode { reply: Sender<bool> },
    Shutdown,
}

/// armed（待命态）标志：Android 上没有任何路径会把它置真（无热键），
/// 但保留真实的读写语义 —— `capture_stub` 与设置页读的仍是同一个变量。
static ARMED: AtomicBool = AtomicBool::new(false);

pub fn is_armed() -> bool {
    ARMED.load(Ordering::SeqCst)
}

pub fn set_armed(v: bool) {
    ARMED.store(v, Ordering::SeqCst);
    crate::log(&format!("[HOTKEY] armed set -> {}（非 Windows：无全局热键）", v));
}

/// 一律失败：Android 没有 `RegisterHotKey`，没有「解析」这个动作的意义。
pub fn parse_hotkey(_s: &str) -> Result<HotkeyDef, String> {
    Err("当前平台不支持全局热键（Android 无 RegisterHotKey）".into())
}

/// 仅在 Windows 的硬冲突探测路径上被调用；非 Windows 判「不可用」。
pub fn probe_hotkey(_mods: u32, _vk: u32) -> Result<bool, String> {
    Ok(false)
}

pub fn check_soft_conflict(_mods: u32, _vk: u32) -> Option<String> {
    None
}

/// 返回一个**只应答、不注册**的消息泵（见文件头「语义选择」）。
pub fn start_hotkey_pump() -> Sender<PumpCmd> {
    let (tx, rx) = std::sync::mpsc::channel::<PumpCmd>();
    std::thread::spawn(move || {
        crate::log("[HOTKEY] 消息泵（非 Windows 替身）已启动：只会应答 false，不注册任何键");
        while let Ok(cmd) = rx.recv() {
            match cmd {
                PumpCmd::Register { reply, .. }
                | PumpCmd::Unregister { reply }
                | PumpCmd::ReRegister { reply }
                | PumpCmd::RegisterLassoMode { reply, .. }
                | PumpCmd::UnregisterLassoMode { reply }
                | PumpCmd::ReRegisterLassoMode { reply } => {
                    let _ = reply.send(false);
                }
                PumpCmd::Shutdown => break,
            }
        }
    });
    tx
}

/// 把发送端**留住**。
///
/// `lib.rs` 里 `armed_rx` / `panel_rx` 各有一个消费线程，靠「发送端存活」来正常阻塞等待。
/// 若这里直接把发送端丢掉，通道会立刻 close、`recv()` 返回 `Err`、消费线程当场退出，
/// 启动日志里就会多出一条**误导性的**「armed_rx 接收失败」。
/// 留住 = 通道开着、永远不来事件，与 Android 的真实语义一致。
fn keep<T: Send + 'static>(v: T) {
    static KEEP: Mutex<Vec<Box<dyn std::any::Any + Send>>> = Mutex::new(Vec::new());
    if let Ok(mut g) = KEEP.lock() {
        g.push(Box::new(v));
    }
}

pub fn set_armed_event_tx(tx: Sender<bool>) {
    keep(tx);
}

pub fn set_panel_toggle_tx(tx: Sender<()>) {
    keep(tx);
}
