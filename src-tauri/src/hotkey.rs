// KMP - 热键模块：自建消息泵 + 动态注册 + 冲突探测
// 专用线程自建 message-only 窗口 + 消息循环
// 通过命令通道支持运行时换键；探测函数在调用线程创建临时窗口做 RegisterHotKey 试探

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    PeekMessageW, RegisterClassW, TranslateMessage, UnregisterClassW,
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, HWND_MESSAGE, MSG, PM_REMOVE,
    WM_HOTKEY, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, GetAsyncKeyState,
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, MOD_NOREPEAT,
    VK_0, VK_1, VK_2, VK_3, VK_4, VK_5, VK_6, VK_7, VK_8, VK_9,
    VK_A, VK_B, VK_C, VK_D, VK_E, VK_F, VK_G, VK_H, VK_I, VK_J,
    VK_K, VK_L, VK_M, VK_N, VK_O, VK_P, VK_Q, VK_R, VK_S, VK_T,
    VK_U, VK_V, VK_W, VK_X, VK_Y, VK_Z,
    VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_F11, VK_F12,
    VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7,
    VK_OEM_PLUS, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
    VK_BACK, VK_SPACE, VK_RETURN, VK_ESCAPE, VK_TAB, VK_DELETE,
};

use crate::log;
use crate::capture;

// ─────────────────────────────────────────────────────────────
// 常量
// ─────────────────────────────────────────────────────────────

pub const HOTKEY_ID_MAIN: i32 = 1;
/// 会话浮窗开合热键（`Alt+Space`，2026-09-22 批次3，与豆包一致）的注册 ID。
///
/// 为什么不复用 HOTKEY_ID_MAIN：MAIN 是**长按语义**（按下 arm、松开才收尾，
/// 靠 20ms 轮询的松开边沿判定），而面板开合是**点按切换**语义。
/// 两者混用会互相污染 arm 状态（按 Alt+Space 会莫名进入圈选待命）。
const HOTKEY_ID_PANEL: i32 = 4;
/// 圈选方式切换键（默认 `Alt+2`，2026-11-19 · master m09928 方案 A）的注册 ID。
///
/// 为什么不复用 `HOTKEY_ID_MAIN`：那个是**开始圈**的长按语义（按下 arm、松开收尾，
/// 靠 20ms 轮询的松开边沿判定）；换圈法是**点按一下换一格**。混用会让按 Alt+2 时
/// 莫名进入圈选待命，而且同一个 id 也没法同时挂两个不同的组合。
/// 与 `HOTKEY_ID_PANEL` 分开同样必要：面板开合要 `MOD_NOREPEAT`（长按会疯狂开关），
/// 换圈法虽然也应该只要一次，但语义上是"设置动作"，将来若要加连按快切会更自由。
const HOTKEY_ID_LASSO_MODE: i32 = 5;
const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

// ─────────────────────────────────────────────────────────────
// 类型
// ─────────────────────────────────────────────────────────────

/// 已解析的热键：修饰符 + 主键 VK
#[derive(Clone, Copy)]
pub struct HotkeyDef {
    pub mods: u32,
    pub vk: u32,
}

/// 消息泵命令
pub enum PumpCmd {
    Register { def: HotkeyDef, reply: Sender<bool> },
    Unregister { reply: Sender<bool> },
    /// 用消息泵记住的**当前**键重新注册（= `suspend_hotkey` 的配对恢复）。
    ///
    /// 为什么不复用 `Register`：调用方（前端）并不知道「当前」是哪个键 ——
    /// 本项目没有持久化热键，前端手里只有一个默认值文本。用泵自己记的
    /// `current_vk` / `current_mods` 才能恢复到**真正**的那一个。
    ReRegister { reply: Sender<bool> },
    /// 换「圈选方式切换键」（`HOTKEY_ID_LASSO_MODE`）—— 与上面三条**互不影响**：
    /// 上面三条只动 MAIN 那个槽，这里只动 LASSO_MODE 那个槽。
    ///
    /// 为什么另开三个变体而不是给上面加个 `id` 参数：`ReRegister` 恢复的是泵自己记的
    /// `current_vk/current_mods`（MAIN 那份），加了 id 就得同时记两份并保证不串味。
    /// 直接分开，两条注册路径各自持有自己的 `current_*`，改哪条都不可能碰坏另一条。
    RegisterLassoMode { def: HotkeyDef, reply: Sender<bool> },
    UnregisterLassoMode { reply: Sender<bool> },
    ReRegisterLassoMode { reply: Sender<bool> },
    Shutdown,
}

// ─────────────────────────────────────────────────────────────
// 全局状态
// ─────────────────────────────────────────────────────────────

/// armed（待命态）标志 —— 热键触发时翻转（is_armed / set_armed 读写）
static ARMED: AtomicBool = AtomicBool::new(false);

// ── 指令七十七 P1：松开/点按时序判定（纯函数，可单测）──

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseKind {
    /// 无动作
    None,
    /// 常规松开边沿（prev 按下 → cur 松开）
    EdgeRelease,
    /// 点按模式：armed 后从未观测到按下（点按快于 20ms 轮询）→ 按单击自动扩展处理
    ClickTap,
}

/// prev_down: 上一轮主键按下态；cur_down: 本轮；armed: 是否仍待命；capturing: 是否已起笔。
pub fn classify_hotkey_release(prev_down: bool, cur_down: bool, armed: bool, capturing: bool) -> ReleaseKind {
    if !armed {
        return ReleaseKind::None;
    }
    if prev_down && !cur_down {
        return ReleaseKind::EdgeRelease;
    }
    if !prev_down && !cur_down && !capturing {
        return ReleaseKind::ClickTap;
    }
    ReleaseKind::None
}

pub fn is_armed() -> bool {
    ARMED.load(Ordering::SeqCst)
}

pub fn set_armed(v: bool) {
    ARMED.store(v, Ordering::SeqCst);
    log(&format!("[HOTKEY] armed set -> {}", v));
}

// ─────────────────────────────────────────────────────────────
// 消息泵
// ─────────────────────────────────────────────────────────────

/// 启动热键消息泵线程，返回命令发送端
pub fn start_hotkey_pump() -> Sender<PumpCmd> {
    let (cmd_tx, cmd_rx) = mpsc::channel::<PumpCmd>();

    thread::spawn(move || {
        log("[HOTKEY] 消息泵线程已启动");
        unsafe { pump_thread(cmd_rx) };
    });

    cmd_tx
}

unsafe fn pump_thread(cmd_rx: Receiver<PumpCmd>) {
    let h_instance = GetModuleHandleW(std::ptr::null());
    if h_instance.is_null() {
        log(&format!("[ERROR] GetModuleHandleW: {}", GetLastError()));
        return;
    }

    let class_name = windows_sys::w!("KMP_HotkeyWindow");
    let wnd_class = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(DefWindowProcW),
        hInstance: h_instance,
        lpszClassName: class_name,
        ..std::mem::zeroed()
    };

    if RegisterClassW(&wnd_class) == 0 {
        log(&format!("[ERROR] RegisterClassW: {}", GetLastError()));
        return;
    }

    let hwnd = CreateWindowExW(
        0, class_name,
        windows_sys::w!("KMP Hotkey Window"),
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
        HWND_MESSAGE,
        std::ptr::null_mut(), h_instance, std::ptr::null(),
    );
    if hwnd.is_null() {
        log(&format!("[ERROR] CreateWindowExW: {}", GetLastError()));
        return;
    }

    // 初始注册：读**用户设置**里的热键（指令一百零二 Q1=B 落盘后，不再硬编码 Alt+`）。
    //
    // ⚠ 解析失败一律**退回默认**，绝不让应用起不来 —— 热键只是入口之一，
    //   左键点球 / 右键菜单 / 托盘都还在；配置坏了不该把整个功能拖死。
    // 注意这里是**兜底**：`update_settings` 对 hotkey 也做了解析校验，
    // 所以正常路径下不会出现脏值 —— 这一段是给「手改 settings.json」留的保险。
    let hk_text = crate::settings::hotkey_text();
    let (init_mods, init_vk) = match parse_hotkey(&hk_text) {
        Ok(d) => (d.mods, d.vk),
        Err(e) => {
            log(&format!(
                "[WARN] 设置里的热键 \"{hk_text}\" 解析失败（{e}），退回默认 Alt+1"
            ));
            (MOD_ALT, VK_1 as u32)
        }
    };

    let reg = RegisterHotKey(hwnd, HOTKEY_ID_MAIN, init_mods, init_vk);
    if reg != 0 {
        // ★ master 清单第 9 条：把「当前主键」告诉 lasso 的键盘钩子白名单。
        //   不放行它 → 按住热键时主键 keydown 被吞 → 系统不再发 WM_HOTKEY → 长按要求静默失效。
        crate::lasso::set_main_hotkey_vk(init_vk);
        log(&format!("[OK] 初始热键注册: {hk_text}"));
    } else {
        log(&format!(
            "[ERROR] 初始热键注册失败 {hk_text}（可能被其它程序占用）: {}",
            GetLastError()
        ));
    }

    // ⚠ **刻意不注册 Esc 全局热键**（2026-11-24 第 2 轮代码评审 · 阻断项）。
    //
    //   旧实现是 `RegisterHotKey(hwnd, 3, 0, VK_ESCAPE)` —— **无修饰键**的注册是
    //   系统级独占：注册成功期间整个系统的 Esc 都被本应用吃掉（浏览器停止加载、
    //   视频退不出全屏、对话框取消不掉、Vim/游戏全部失效），只要本应用开着就一直生效。
    //
    //   取消通道本来就不靠它：`lasso::keyboard_hook_proc` 早就在拦 Esc ——
    //   只在 `is_armed() || is_capturing()` 时 `disarm_reason("esc")` 并吞掉本键，
    //   其余时刻原样 `CallNextHookEx` 放行。那条路径还**更可靠**：长按 Alt+1 时按 Esc
    //   会被系统看成 Alt+Esc，无修饰的 Esc 热键根本不会触发（钩子注释里已写明这一点）。
    //
    //   ⇒ 正确做法是「删掉这个冗余注册」，不是「改成按需注册」——
    //     后者会给同一条取消通道造出第二条没人测过的分支。
    //
    //   ⚠ 唯一代价：键盘 LL 钩子安装失败时（`capture.rs` 会打 ERROR）就没有 Esc 取消通道了。
    //     旧实现那时靠这个热键兜住。权衡后仍删——钩子失败是会留日志的异常，
    //     而「全系统 Esc 被吞」是每个用户每一秒都在付的代价。

    // 会话浮窗开合：Alt+Space（id=4）。
    //
    // ⚠ **已知代价，master 2026-09-22 明确选择接受**：Alt+Space 是 Windows 的
    //   「窗口系统菜单」键，`RegisterHotKey` 是**全局抢占** —— 注册成功后，
    //   **所有程序**的 Alt+Space 都会被我们吃掉。换来的是任何地方都能唤出会话浮窗
    //   （豆包就是这么做的，这是「与豆包一致」的代价）。
    //
    // ⚠ 必须加 `MOD_NOREPEAT`：不加会**长按连续触发** WM_HOTKEY，面板疯狂开关闪烁。
    //   （MAIN 是长按语义、恰恰需要重复，所以那边没加 —— 两者语义不同，别照抄。）
    //
    // 注册失败只记 WARN、绝不 panic：被别的软件占用（如 PowerToys）时应用照常可用，
    // 只是少一个入口 —— 左键点球、右键菜单都还在。
    let reg_panel = RegisterHotKey(hwnd, HOTKEY_ID_PANEL, MOD_ALT | MOD_NOREPEAT, VK_SPACE as u32);
    if reg_panel != 0 {
        log("[OK] 面板热键注册: Alt+Space (id=4, MOD_NOREPEAT)");
    } else {
        log(&format!(
            "[WARN] Alt+Space 注册失败（可能已被其它程序占用，如 PowerToys）err={} —— 左键点球/右键菜单仍可用",
            GetLastError()
        ));
    }

    // 圈选方式切换键（id=5，默认 Alt+2，2026-11-19 · master m09928 方案 A）。
    //
    // 与 MAIN 同一套兜底纪律：解析失败退回默认、绝不 panic。
    // ⚠ 必须带 `MOD_NOREPEAT`：这是"按一下换一格"，不带的话按住不放会一秒换几十格，
    //   用户手一抖就从椭圆跳到矩形再跳回来，看起来像键坏了。
    // ⚠ 与 MAIN 是**同一组合**时第二次注册必然失败（`update_settings` 已在前端应用时拦住，
    //   这里是给"手改 settings.json"留的保险）—— 只记 WARN，不动 MAIN。
    let lm_text = crate::settings::lasso_mode_hotkey_text();
    let (lm_mods, lm_vk) = match parse_hotkey(&lm_text) {
        Ok(d) => (d.mods, d.vk),
        Err(e) => {
            log(&format!(
                "[WARN] 设置里的换圈法热键 \"{lm_text}\" 解析失败（{e}），退回默认 {}",
                crate::settings::LASSO_MODE_HOTKEY_DEFAULT
            ));
            (MOD_ALT, VK_2 as u32)
        }
    };
    let reg_mode = RegisterHotKey(
        hwnd,
        HOTKEY_ID_LASSO_MODE,
        lm_mods | MOD_NOREPEAT,
        lm_vk,
    );
    if reg_mode != 0 {
        log(&format!("[OK] 换圈法热键注册: {lm_text} (id=5, MOD_NOREPEAT)"));
    } else {
        log(&format!(
            "[WARN] 换圈法热键注册失败 {lm_text}（可能与圈选键相同或被其它程序占用）err={}",
            GetLastError()
        ));
    }
    let mut lm_current_vk: u32 = lm_vk;
    let mut lm_current_mods: u32 = lm_mods;


    // 指令七十六：长按语义所需状态
    //  - current_vk / current_mods：当前主键（初始 Alt+`；动态注册时更新）；
    // 会把用户设的键恢复成硬编码的旧默认（重启后表现就是「设置看起来没生效」）。
    //  - armed_since：armed 起止时刻，60s 硬超时兜底。
    // 用上面从设置里解析出的值初始化 —— 否则「恢复热键」（ReRegister）
    // 会把用户设的键恢复成硬编码的 Alt+`（重启后表现就是「设置看起来没生效」）。
    let mut current_vk: u32 = init_vk;
    let mut current_mods: u32 = init_mods;
    let mut prev_primary_down = false;
    let mut armed_since: Option<std::time::Instant> = None;

    // 消息循环：PeekMessageW 非阻塞轮询 + 命令通道排空
    loop {
        // 排空命令队列
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                PumpCmd::Register { def, reply } => {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_MAIN);
                    let ok = RegisterHotKey(hwnd, HOTKEY_ID_MAIN, def.mods, def.vk);
                    if ok != 0 {
                        current_vk = def.vk;
                        current_mods = def.mods;
                        // 换键成功 → 同步钩子白名单（见 lasso::set_main_hotkey_vk 注释）
                        crate::lasso::set_main_hotkey_vk(def.vk);
                        log(&format!("[OK] 新热键注册: mods=0x{:X} vk=0x{:X}", def.mods, def.vk));
                    } else {
                        log(&format!("[ERROR] 新热键注册失败: mods=0x{:X} vk=0x{:X} err={}", def.mods, def.vk, GetLastError()));
                    }
                    let _ = reply.send(ok != 0);
                }
                PumpCmd::Unregister { reply } => {
                    let ok = UnregisterHotKey(hwnd, HOTKEY_ID_MAIN);
                    log(&format!("[HOTKEY] 注销热键: ok={}", ok != 0));
                    let _ = reply.send(ok != 0);
                }
                PumpCmd::ReRegister { reply } => {
                    // 恢复的是**当前**键（`current_*`）—— Register 失败时它们不会被覆盖，
                    // 所以这里恢复的仍然是「换键前」那一个。
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_MAIN);
                    let ok = RegisterHotKey(hwnd, HOTKEY_ID_MAIN, current_mods, current_vk);
                    if ok != 0 {
                        log(&format!(
                            "[HOTKEY] 热键已恢复: mods=0x{:X} vk=0x{:X}",
                            current_mods, current_vk
                        ));
                    } else {
                        log(&format!(
                            "[ERROR] 热键恢复失败: mods=0x{:X} vk=0x{:X} err={}",
                            current_mods,
                            current_vk,
                            GetLastError()
                        ));
                    }
                    let _ = reply.send(ok != 0);
                }
                PumpCmd::RegisterLassoMode { def, reply } => {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_LASSO_MODE);
                    let ok =
                        RegisterHotKey(hwnd, HOTKEY_ID_LASSO_MODE, def.mods | MOD_NOREPEAT, def.vk);
                    if ok != 0 {
                        lm_current_vk = def.vk;
                        lm_current_mods = def.mods;
                        log(&format!(
                            "[OK] 新换圈法热键: mods=0x{:X} vk=0x{:X}",
                            def.mods, def.vk
                        ));
                    } else {
                        log(&format!(
                            "[ERROR] 新换圈法热键注册失败: mods=0x{:X} vk=0x{:X} err={}",
                            def.mods,
                            def.vk,
                            GetLastError()
                        ));
                    }
                    let _ = reply.send(ok != 0);
                }
                PumpCmd::UnregisterLassoMode { reply } => {
                    let ok = UnregisterHotKey(hwnd, HOTKEY_ID_LASSO_MODE);
                    log(&format!("[HOTKEY] 注销换圈法热键: ok={}", ok != 0));
                    let _ = reply.send(ok != 0);
                }
                PumpCmd::ReRegisterLassoMode { reply } => {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_LASSO_MODE);
                    let ok = RegisterHotKey(
                        hwnd,
                        HOTKEY_ID_LASSO_MODE,
                        lm_current_mods | MOD_NOREPEAT,
                        lm_current_vk,
                    );
                    if ok != 0 {
                        log(&format!(
                            "[HOTKEY] 换圈法热键已恢复: mods=0x{:X} vk=0x{:X}",
                            lm_current_mods, lm_current_vk
                        ));
                    } else {
                        log(&format!(
                            "[ERROR] 换圈法热键恢复失败: mods=0x{:X} vk=0x{:X} err={}",
                            lm_current_mods,
                            lm_current_vk,
                            GetLastError()
                        ));
                    }
                    let _ = reply.send(ok != 0);
                }
                PumpCmd::Shutdown => {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_MAIN);
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_PANEL);
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_LASSO_MODE);
                    DestroyWindow(hwnd);
                    UnregisterClassW(class_name, h_instance);
                    log("[HOTKEY] 消息泵关闭");
                    return;
                }
            }
        }

        // 非阻塞取 Windows 消息
        let mut msg: MSG = std::mem::zeroed();
        if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_HOTKEY {
                let id = msg.wParam as i32;
                if id == HOTKEY_ID_MAIN {
                    log("[HOTKEY] WM_HOTKEY id=1 (唤起键)");
                    // 指令七十六：长按语义 —— 按下=进入圈选（arm-only，绝不 toggle）；
                    // armed 期间再次按下：忽略（不得开第二个套索层）。
                    if is_armed() {
                        log("[HOTKEY] 已 armed，忽略重复按下（长按语义：松开快捷键才收尾）");
                    } else {
                        set_armed(true);
                        armed_since = Some(std::time::Instant::now());
                        // 指令七十七 P1：WM_HOTKEY 由「按下」触发，此刻物理状态必为按下——
                        // 同步 prev_primary_down=true，否则点按快于 20ms 轮询时松开边沿永不成立
                        // （prev/cur 均为 false），armed 会挂到 60s 超时。
                        prev_primary_down = true;
                        // T02-OBS：arm 打点（触发方式 + 修饰键状态）
                        let sid = capture::begin_session();
                        crate::obs::log_kv(
                            &sid,
                            "arm",
                            &[
                                ("trigger", "hotkey"),
                                ("mods", &format!("0x{:X}", current_mods)),
                                ("vk", &format!("0x{:X}", current_vk)),
                            ],
                        );
                        if let Ok(guard) = ARMED_EVENT_TX.lock() {
                            if let Some(tx) = guard.as_ref() {
                                let _ = tx.send(true);
                            }
                        }
                    }
                } else if id == HOTKEY_ID_LASSO_MODE {
                    // 换圈法：椭圆 → 矩形 → 自定义 → 椭圆 …
                    //
                    // ⚠ master m10010 拍板「什么都不弹」：这里**刻意**不发任何通知事件、
                    //   不弹气泡、不在圈选层写字。反馈就是"下一次起笔的形状变了"。
                    //   想加提示前先问：会不会在用户正在输入时抢走焦点？会，就别加。
                    let now_mode = crate::settings::cycle_lasso_mode();
                    // 只进观测日志（档案），不进界面 —— 见上面的「什么都不弹」。
                    crate::obs::log_kv("hotkey", "lasso_mode_cycle", &[("mode", now_mode.as_str())]);
                } else if id == HOTKEY_ID_PANEL {
                    // 只发信号，真正的显隐由 main.rs 的 panel_toggle 执行：
                    // 热键泵线程拿不到 AppHandle，窗口逻辑也不该被塞进消息循环。
                    log("[HOTKEY] WM_HOTKEY id=4 (Alt+Space) → 会话浮窗开合");
                    if let Ok(guard) = PANEL_TOGGLE_TX.lock() {
                        if let Some(tx) = guard.as_ref() {
                            let _ = tx.send(());
                        }
                    }
                } else {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            } else {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // ── 指令七十六：长按松开检测（方案 b，20ms 轮询 GetAsyncKeyState，物理状态不受 LL 钩子影响）──
        let primary_down = (GetAsyncKeyState(current_vk as i32) as i32 & 0x8000) != 0;
        if is_armed() {
            // 60s 硬超时兜底：任何死锁的最后保险
            let since = *armed_since.get_or_insert(std::time::Instant::now());
            if since.elapsed().as_secs() > 60 {
                log("[HOTKEY] armed 超时 60s → disarm（hard timeout）");
                capture::disarm_reason("timeout");
                armed_since = None;
            } else {
                // 指令七十七 P1：统一走 classify（EdgeRelease 常规松开；ClickTap 点按兜底）
                match classify_hotkey_release(prev_primary_down, primary_down, true, capture::is_capturing()) {
                    ReleaseKind::EdgeRelease => {
                        log("[HOTKEY] 主键已松开 → finish_lasso_on_release（松开即搜）");
                        capture::finish_lasso_on_release();
                    }
                    ReleaseKind::ClickTap => {
                        log("[HOTKEY] 点按（未观测到按下）→ 立即单击自动扩展");
                        capture::finish_lasso_on_release();
                    }
                    ReleaseKind::None => {}
                }
            }
        } else {
            armed_since = None;
        }
        prev_primary_down = primary_down;

        // 无消息时短暂休眠，避免空转
        thread::sleep(std::time::Duration::from_millis(20));
    }

    log("[HOTKEY] 消息泵退出");
}

// armed 事件发送端（main.rs 在 setup 中设置）
use std::sync::Mutex;
static ARMED_EVENT_TX: std::sync::LazyLock<Mutex<Option<Sender<bool>>>> =
    std::sync::LazyLock::new(|| Mutex::new(None));

pub fn set_armed_event_tx(tx: Sender<bool>) {
    if let Ok(mut guard) = ARMED_EVENT_TX.lock() {
        *guard = Some(tx);
    }
}

/// 会话浮窗开合信号发送端（main.rs 在 setup 中设置）。
///
/// 为什么不复用 ARMED_EVENT_TX：那条通道的语义是「arm 状态翻转」（`bool`），
/// 消费方在 main.rs 里驱动套索覆盖层的显隐。面板开合是另一件事，
/// 混用会让消费侧的 match 分支难以判读信号来源。
static PANEL_TOGGLE_TX: std::sync::LazyLock<Mutex<Option<Sender<()>>>> =
    std::sync::LazyLock::new(|| Mutex::new(None));

pub fn set_panel_toggle_tx(tx: Sender<()>) {
    if let Ok(mut guard) = PANEL_TOGGLE_TX.lock() {
        *guard = Some(tx);
    }
}

// ─────────────────────────────────────────────────────────────
// 冲突探测（在调用线程创建临时窗口试探）
// ─────────────────────────────────────────────────────────────

/// 探测热键是否可用（系统级）
/// 返回 Ok(true) = 可用，Ok(false) = 已被占用（硬冲突）
pub fn probe_hotkey(mods: u32, vk: u32) -> Result<bool, String> {
    unsafe {
        let h_instance = GetModuleHandleW(std::ptr::null());
        if h_instance.is_null() {
            return Err("GetModuleHandleW 失败".into());
        }

        let class_name = windows_sys::w!("KMP_ProbeTemp");
        let wnd_class = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: h_instance,
            lpszClassName: class_name,
            ..std::mem::zeroed()
        };
        if RegisterClassW(&wnd_class) == 0 {
            let err = GetLastError();
            if err != 0 {
                return Err(format!("RegisterClassW: {}", err));
            }
        }

        let hwnd = CreateWindowExW(
            0, class_name,
            windows_sys::w!("KMP Probe"),
            WS_OVERLAPPEDWINDOW,
            0, 0, 0, 0,
            HWND_MESSAGE,
            std::ptr::null_mut(), h_instance, std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(format!("CreateWindowExW: {}", GetLastError()));
        }

        const PROBE_ID: i32 = 9999;
        let result = RegisterHotKey(hwnd, PROBE_ID, mods, vk);
        let available = result != 0;
        let err = if !available { GetLastError() } else { 0 };

        UnregisterHotKey(hwnd, PROBE_ID);
        DestroyWindow(hwnd);
        UnregisterClassW(class_name, h_instance);

        if !available && err == ERROR_HOTKEY_ALREADY_REGISTERED {
            Ok(false)
        } else if !available {
            Err(format!("RegisterHotKey 失败: {}", err))
        } else {
            Ok(true)
        }
    }
}

// ─────────────────────────────────────────────────────────────
// 软冲突检测
// ─────────────────────────────────────────────────────────────

/// 检查是否与常用组合/系统保留键软冲突
/// 返回 Some(警告文本) 或 None
pub fn check_soft_conflict(mods: u32, vk: u32) -> Option<String> {
    // Win 键组合 → 系统保留
    if mods & MOD_WIN != 0 {
        return Some("Win 组合键可能被系统占用".into());
    }
    // Ctrl+C / Ctrl+V / Ctrl+X / Ctrl+Z / Ctrl+A / Ctrl+S
    if mods == MOD_CONTROL {
        let vk16 = vk as u16;
        match vk16 {
            k if k == VK_C as u16 => return Some("Ctrl+C（复制）可能被常用软件占用".into()),
            k if k == VK_V as u16 => return Some("Ctrl+V（粘贴）可能被常用软件占用".into()),
            k if k == VK_X as u16 => return Some("Ctrl+X（剪切）可能被常用软件占用".into()),
            k if k == VK_Z as u16 => return Some("Ctrl+Z（撤销）可能被常用软件占用".into()),
            k if k == VK_A as u16 => return Some("Ctrl+A（全选）可能被常用软件占用".into()),
            k if k == VK_S as u16 => return Some("Ctrl+S（保存）可能被常用软件占用".into()),
            _ => {}
        }
    }
    // Alt+Tab / Alt+F4 / Alt+Esc
    if mods == MOD_ALT {
        let vk16 = vk as u16;
        match vk16 {
            k if k == VK_TAB as u16 => return Some("Alt+Tab 为系统窗口切换".into()),
            k if k == VK_F4 as u16 => return Some("Alt+F4 为系统关闭快捷键".into()),
            k if k == VK_ESCAPE as u16 => return Some("Alt+Esc 为系统窗口切换".into()),
            _ => {}
        }
    }
    None
}

// ─────────────────────────────────────────────────────────────
// 字符串 → HotkeyDef 解析
// ─────────────────────────────────────────────────────────────

/// 解析前端传来的热键字符串（如 "Alt+`"、"Ctrl+Shift+A"）
pub fn parse_hotkey(s: &str) -> Result<HotkeyDef, String> {
    let parts: Vec<&str> = s.split('+').collect();
    if parts.len() < 2 {
        return Err("至少需要修饰键 + 主键".into());
    }

    let mut mods: u32 = 0;
    let mut main_key = "";

    for p in &parts {
        match *p {
            "Ctrl" => mods |= MOD_CONTROL,
            "Alt" => mods |= MOD_ALT,
            "Shift" => mods |= MOD_SHIFT,
            "Win" => mods |= MOD_WIN,
            _ => main_key = p,
        }
    }

    if mods == 0 {
        return Err("缺少修饰键".into());
    }
    if main_key.is_empty() {
        return Err("缺少主键".into());
    }

    let vk = key_name_to_vk(main_key)?;
    Ok(HotkeyDef { mods, vk })
}

fn key_name_to_vk(name: &str) -> Result<u32, String> {
    // 单字母
    if name.len() == 1 {
        let c = name.chars().next().unwrap().to_ascii_uppercase();
        if c.is_ascii_uppercase() {
            return Ok((VK_A as u32) + (c as u32) - ('A' as u32));
        }
        if c.is_ascii_digit() {
            return Ok((VK_0 as u32) + (c as u32) - ('0' as u32));
        }
    }

    // ⚠ 2026-09-22：**同时接受「人写的单字符」与「code 名」两种拼法**。
    //   背景：设置页的默认值与提示文案都是 Alt+`，而本函数原先只认 `Backquote`，
    //   于是 `parse_hotkey` 对 Alt+` 报「未知键: `」⇒ 用户点「应用」
    //   （输入框里预填的就是它）**必然失败**；而录制产出的又是 `Backquote`
    //   （来自 `KeyboardEvent.code`）。同一颗键必须两种说法都能解析，
    //   否则「能存进去的写法」只有一个，另一种写进去就成了废值。
    //   （`+` 不加别名 —— `parse_hotkey` 按 `+` 切分，`Alt++` 本身有歧义。）
    match name {
        "Backquote" | "`" => Ok(VK_OEM_3 as u32),
        "Semicolon" | ";" => Ok(VK_OEM_1 as u32),
        "Equal" | "Plus" | "=" => Ok(VK_OEM_PLUS as u32),
        "Comma" | "," => Ok(VK_OEM_COMMA as u32),
        "Minus" | "-" => Ok(VK_OEM_MINUS as u32),
        "Period" | "." => Ok(VK_OEM_PERIOD as u32),
        "BracketLeft" | "[" => Ok(VK_OEM_4 as u32),
        "BracketRight" | "]" => Ok(VK_OEM_6 as u32),
        "Backslash" | "\\" => Ok(VK_OEM_5 as u32),
        "Quote" | "'" => Ok(VK_OEM_7 as u32),
        "Slash" | "/" => Ok(VK_OEM_2 as u32),
        "Space" => Ok(VK_SPACE as u32),
        "Enter" | "Return" => Ok(VK_RETURN as u32),
        "Escape" => Ok(VK_ESCAPE as u32),
        "Tab" => Ok(VK_TAB as u32),
        "Backspace" => Ok(VK_BACK as u32),
        "Delete" => Ok(VK_DELETE as u32),
        "F1" => Ok(VK_F1 as u32),
        "F2" => Ok(VK_F2 as u32),
        "F3" => Ok(VK_F3 as u32),
        "F4" => Ok(VK_F4 as u32),
        "F5" => Ok(VK_F5 as u32),
        "F6" => Ok(VK_F6 as u32),
        "F7" => Ok(VK_F7 as u32),
        "F8" => Ok(VK_F8 as u32),
        "F9" => Ok(VK_F9 as u32),
        "F10" => Ok(VK_F10 as u32),
        "F11" => Ok(VK_F11 as u32),
        "F12" => Ok(VK_F12 as u32),
        _ => Err(format!("未知键: {}", name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 指令七十七 P1：arm 时 prev 已同步 true → 常规松开即 EdgeRelease（含已起笔）。
    #[test]
    fn release_edge_after_arm() {
        assert_eq!(classify_hotkey_release(true, false, true, false), ReleaseKind::EdgeRelease);
        assert_eq!(classify_hotkey_release(true, false, true, true), ReleaseKind::EdgeRelease);
    }

    /// 指令七十七 P1：点按快于 20ms 轮询（arm 后首拍 prev/cur 均 false、未起笔）→ ClickTap。
    #[test]
    fn click_tap_fast() {
        assert_eq!(classify_hotkey_release(false, false, true, false), ReleaseKind::ClickTap);
    }

    /// 已起笔且两拍均 false（异常时序）→ 不误判点按；armed=false / 仍按住 → None。
    #[test]
    fn tap_guard_capturing_and_disarmed() {
        assert_eq!(classify_hotkey_release(false, false, true, true), ReleaseKind::None);
        assert_eq!(classify_hotkey_release(false, false, false, false), ReleaseKind::None);
        assert_eq!(classify_hotkey_release(true, true, true, false), ReleaseKind::None);
    }

    /// 指令一百零二：键名**两种拼法都要认** —— 人写的单字符，与 `KeyboardEvent.code` 的名字。
    ///
    /// 锁的是一个真实踩到的坑：`settings.hotkey` 的默认值、设置页输入框的预填值、
    /// 提示文案**全都是 `Alt+`+反引号**（人写的形态），而 `key_name_to_vk` 原先只认
    /// `Backquote` ⇒ 用户点「应用」直接失败「未知键: `」；
    /// 而「录制」产出的又是 `Backquote`（来自 `code`）。
    /// 同一颗键必须两种说法都能解析，否则"能存进去的写法"只有一个。
    #[test]
    fn key_name_accepts_both_human_char_and_code_name() {
        let pairs = [
            ("`", "Backquote"),
            (";", "Semicolon"),
            ("=", "Equal"),
            (",", "Comma"),
            ("-", "Minus"),
            (".", "Period"),
            ("[", "BracketLeft"),
            ("]", "BracketRight"),
            ("\\", "Backslash"),
            ("'", "Quote"),
            ("/", "Slash"),
        ];
        for (human, code) in pairs {
            let a = key_name_to_vk(human).expect("人写形态应能解析");
            let b = key_name_to_vk(code).expect("code 名应能解析");
            assert_eq!(a, b, "{human} 与 {code} 应映射到同一个 VK");
        }
        // 默认值本身必须可解析 —— 它就是设置页输入框的预填值
        // ★ 2026-10-22 清单第 9 条：默认已改为 Alt+1，两种默认值都必须可解析（老配置还在用反引号）
        assert!(parse_hotkey("Alt+1").is_ok(), "新默认热键 Alt+1 必须可解析");
        assert!(parse_hotkey("Alt+`").is_ok(), "旧默认热键 Alt+` 仍必须可解析（老配置兜底）");
        assert!(parse_hotkey("Ctrl+Shift+F9").is_ok());
    }

    /// ⭐ **Esc 不许再做成全局热键**（2026-11-24 第 2 轮评审 · 阻断项 S-ESC）。
    ///
    /// 事故面：`RegisterHotKey(hwnd, 3, 0, VK_ESCAPE)` 是**无修饰键**的系统级注册，
    /// 注册成功期间**整个系统**的 Esc 都被本应用吃掉 —— 浏览器停止加载、视频退不出
    /// 全屏、对话框取消不了、Vim/游戏全失效，而只要本应用开着就一直生效。
    ///
    /// 取消通道本来就在 `lasso::keyboard_hook_proc` 里（也是更可靠的那条：
    /// 长按 Alt+1 时按 Esc 会被系统看成 Alt+Esc，无修饰热键根本不触发）。
    ///
    /// ⇒ 这条判据守两件事，任一条不成立就红：
    ///   ① `hotkey.rs` 的**代码行**里不许再出现「同一行既有 `RegisterHotKey` 又有 `VK_ESCAPE`」；
    ///   ② `lasso.rs` 的 Esc 取消分支必须还在（只删热键不补钩子 = 取消通道彻底没了）。
    ///
    /// ⚠ 只扫**代码行**：本文件上方那段说明注释里就写着这行反例，
    ///   整文件搜必然假红（同 `study_orphan_command_tests::is_code` 的纪律）。
    #[test]
    fn esc_is_not_a_modifier_less_global_hotkey() {
        let hotkey_src: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/hotkey.rs"));
        // 待查字面量用 concat! 拆成两段拼：否则**判据自己这一行**就含完整串，
        // 它会把自己判红（判据自伤的经典形态，见 cn-path-batch-patch 的经验）。
        const CALL: &str = concat!("Register", "HotKey(hwnd");
        const ESC_KEY: &str = concat!("VK_", "ESCAPE");
        for (i, line) in hotkey_src.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                continue;
            }
            if line.contains(CALL) && line.contains(ESC_KEY) {
                panic!(
                    "hotkey.rs 第 {} 行又把 Esc 注册成全局热键了：\n  {}\n\
                     ⚠ 无修饰键的 RegisterHotKey 会独占**全系统**的 Esc（详见 S-ESC 的说明）。\n\
                     取消通道请留在 `lasso::keyboard_hook_proc` 里，不要靠热键。",
                    i + 1,
                    t
                );
            }
        }

        let lasso_src: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lasso.rs"));
        assert!(
            lasso_src.contains("kbd.vkCode == VK_ESCAPE"),
            "lasso.rs 里找不到 Esc 的取消分支（`kbd.vkCode == VK_ESCAPE`）——\n\
             ⚠ 它现在是**唯一**的 Esc 取消通道（全局热键已按 S-ESC 删除）。\n\
             删掉它 = 圈选过程中按 Esc 再也退不出来。"
        );
        assert!(
            lasso_src.contains("disarm_reason(\"esc\")"),
            "lasso.rs 的 Esc 分支没有调 `disarm_reason(\"esc\")` —— 收到键但没真的退出。"
        );
    }
}
