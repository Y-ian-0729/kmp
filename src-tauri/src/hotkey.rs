// KMP - 热键模块：自建消息泵 + 动态注册 + 冲突探测
// 专用线程自建 message-only 窗口 + 消息循环
// 通过命令通道支持运行时换键；探测函数在调用线程创建临时窗口做 RegisterHotKey 试探

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    PeekMessageW, RegisterClassW, TranslateMessage, UnregisterClassW,
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, HWND_MESSAGE, MSG, PM_NOREMOVE, PM_REMOVE,
    WM_HOTKEY, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, GetAsyncKeyState,
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, MOD_NOREPEAT,
    VK_0, VK_1, VK_2,
    VK_A, VK_C, VK_S, VK_V, VK_X, VK_Z,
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
/// 圈选方式切换键（默认 `Alt+2`，2026-11-19 · 方案 A）的注册 ID。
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
    SelectOnce { id: u64, requested: std::time::Instant, reply: Sender<bool> },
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

/// 上一次「松开收尾」发出的时刻（`GetTickCount` 毫秒）。0 = 还没收尾过。
/// 只在泵线程读写，放静态量是为了给 `release_cooldown_ok` 留一个可单测的形状。
static LAST_RELEASE_MS: AtomicU64 = AtomicU64::new(0);

// ── P1：松开/点按时序判定（纯函数，可单测）──

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseKind {
    /// 无动作
    None,
    /// 常规松开边沿（prev 按下 → cur 松开）
    EdgeRelease,
    /// 点按模式：armed 后从未观测到按下（点按快于 20ms 轮询）→ 按单击自动扩展处理
    ClickTap,
}

/// prev_down: 上一轮主键按下态；cur_down: 本轮；armed: 是否仍待命；capturing: 是否已起笔；
/// already_released: **本次 arm 是否已经发过一次收尾**（同一按下的第二次收尾必须掐掉）。
///
/// ⚠ `already_released` 为什么必需（2026-12-04 终端「异常大量圈选」）：
///   收尾由泵线程发信号、真正 disarm 在 capture 线程落地，两者之间隔着十几到几十毫秒。
///   这段窗口里 `is_armed()` 仍是 true，而 `prev_primary_down` 已在上一次 EdgeRelease
///   之后被写成 `false` ⇒ 下一拍 `(false, false, true, false)` 正好命中 ClickTap
///   分支 ⇒ **同一次按下被收尾两次**（实测 51 次 arm 换来 66 次 ClickTap）。
///   一次按下只允许一次收尾，这是语义上的硬约束，不是容差问题。
pub fn classify_hotkey_release(
    prev_down: bool,
    cur_down: bool,
    armed: bool,
    capturing: bool,
    already_released: bool,
) -> ReleaseKind {
    if !armed || already_released {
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

/// 收尾是否应当**本轮先跳过、留待下一拍重试**。
///
/// ⚠ 为什么需要这个（2026-12-04 整机卡死）：
///   `finish_lasso_on_release()` 只 Post 一条 `WM_FINISH_LASSO`，真正干活的是 capture
///   线程，而它开头就 `if is_armed()`。而 `capture::ARMED` 是 lib.rs 转发线程异步写入的，
///   比泵这边晚几步 —— 于是「泵已经判出松开、capture 还没 armed」这个窗口必然存在。
///
///   旧代码在这个窗口里照样 Post，结果收尾被 capture 静默丢弃；更糟的是泵同时把
///   `released_this_press` 置真，之后每一拍 `classify_hotkey_release` 都因
///   `already_released` 返回 `None` ⇒ **再也不会重试**。用户接着起笔圈选，`capturing`
///   卡在 true，键盘屏蔽开到硬超时，整机像死机（实测 38 秒）。
///
///   所以判据是：**capture 侧既没 armed、也没在圈选** ⇒ 这次收尾现在发出去也是白扔，
///   不要上锁（不 latch、不写冷却），下一拍再看一次。
///   一旦 capture 已经 armed（正常路径），或者已经在圈选（那是用户的笔画），
///   就必须照发 —— 前者能收，后者不能替用户取消。
pub fn should_defer_release(kind: ReleaseKind, capture_armed: bool, capturing: bool) -> bool {
    matches!(kind, ReleaseKind::EdgeRelease | ReleaseKind::ClickTap)
        && !capture_armed
        && !capturing
}

/// 两次「松开收尾」之间的最小间隔（毫秒）。
///
/// 为什么要有这道冷却：上面两条修正之后，正常路径已经不会连发收尾；这一层是
/// **最后一道保险** —— 只要系统或钩子给出任何意料之外的重复时序（钩子被临时卸载、
/// 前台程序抢焦点导致 `GetAsyncKeyState` 抖动、用户用宏连发按键），都在这里变成
/// 「一次收尾」，而不会退化成整条截图+判读+搜索+写卡的流水线雪崩。
pub const RELEASE_COOLDOWN_MS: u64 = 400;

/// 收尾冷却判定（纯函数，可单测）。`last_ms == 0` 表示「还没收尾过」。
///
/// 用 `saturating_sub` 而不是直接相减：`GetTickCount` 是 u32 回绕的毫秒计数，
/// 49.7 天回绕一次，回绕瞬间 `now < last` 会让直减溢出 panic（debug 构建）。
pub fn release_cooldown_ok(last_ms: u64, now_ms: u64) -> bool {
    if last_ms == 0 {
        return true;
    }
    now_ms.saturating_sub(last_ms) >= RELEASE_COOLDOWN_MS
}

/// 「等 capture 侧 armed 收敛」最多等多少拍（每拍约 20ms ⇒ 约 1.5 秒）。
///
/// 背景：`finish_lasso_on_release()` 只是 Post 一条消息，真正干活的是 capture 线程，
/// 而它开头就 `if is_armed()`。`capture::ARMED` 由 lib.rs 的转发线程异步写入，通常
/// 几十毫秒内就到，所以「收尾没送达」时**先重试几拍**是对的。但重试必须有上界：
/// 转发线程若卡住/通道断开，无限重试会让泵一直挂着一个「待收尾」的按下，
/// 最终还是要靠 60s 硬超时收场（2026-12-04 整机卡死就是这么来的）。
pub const ARM_UNPROPAGATED_TICKS: u32 = 75;

// ⚠ 这里**曾经**有个 `hotkey_is_fresh(msg_ms, now_ms)` + `HOTKEY_FRESH_MS = 200`，
//   想按「消息的投递时间」判新鲜度 —— 已删除，原因是它不可实现且判据是错的：
//
//   1. `WM_HOTKEY` 的 `lParam` 只装修饰键与 VK，`HOTKEY` 结构里也没有时间字段
//      （带时间戳的是 Raw Input 的 `RAWKEYBOARD`）。所以「这条消息多老」根本取不到，
//      函数只能靠调用方自己传一个时间进来 —— 而那个时间恰恰是最先丢失的信息。
//   2. 它把「快速点按」当成陈旧消息丢掉：点按的按下与松开都快于一次 20ms 轮询，
//      可点按自动扩展是正式功能，不能丢。
//
//   最终采用的是**物理键态**：读到消息时 `GetAsyncKeyState & 0x8000` 为假就不 arm。
//   见 `should_arm_on_message`。

/// 键自动重复的实测相邻间隔上限（本机 `KeyboardDelay=1 KeyboardSpeed=31` 下为 30–62ms）。
///
/// ⚠ 这里**故意不留常量**：第 3 版曾把它当阈值判「消息密度」，那是错的 ——
///   `gap` 量的是「距上次处理完」，泵被 I/O 阻塞时会虚高（实测 431ms vs 真实 30–62ms），
///   阈值再准也拦不住。这几个数字只留在文档和本注释里做参照，**不要再引进代码当判据**。

/// 一条 `WM_HOTKEY(MAIN)` 该不该 arm（纯函数，可单测）。
///
/// ⚠ 历史（四次返工，每条都被真机数据打回过，别退回任何一条）：
///   1. 「上一拍观测到按下 + 这一拍已松开」判 `EdgeRelease` —— 积压消息被当成真的
///      松开边沿，一次按住拆成几十次圈选。
///   2. 「键此刻是否按着 + 是否刚收过尾」—— 修掉了死锁，但 `just_released` 只在收尾
///      后 400ms 内为真，冷却一过期排队的残留就复活 ⇒ 430ms 极限环（72 轮）。
///   3. 只看消息密度（`gap < 120ms` 就丢）—— **`gap` 量的根本不是消息间隔，而是
///      "距上次处理完的时间"**。泵被全局日志锁 / 截图 I/O 阻塞时它虚高，于是残留
///      被当成"新按下"放行 ⇒ 每次虚高都换一张截图 ⇒ 截图又产生日志 ⇒ 再阻塞。
///      这个环与窗口无关、与用户按多快无关，完全是自反馈。
///   4. 当前版：**只有物理键真的按着，才允许 arm**。
///
/// 为什么这条是对的（且与窗口无关）：`WM_HOTKEY` 的语义是"键被按下"，而
/// `GetAsyncKeyState` 的 0x8000 位是"它此刻真的按着"。读到消息时键已经松开，
/// 只可能有两种情况 —— 用户极快点按（按下与抬起都落在两次轮询之间），或这是
/// 陈年残留。**这两种都无法可靠区分，而把残留当成按下的代价是一张凭空截图**，
/// 把极快点按当成残留的代价只是那次点按不生效。两害相权，选后者。
///
/// 取舍（写在文档 §17 里）：按住热键**不拖拽**直接松开、指望"单击自动扩展"出一张
/// 默认框的用法，从此不再生效 —— 那正是 124 次凭空截图的唯一来源（日志里 8 次
/// 真实笔画 vs 124 次自动扩展）。要圈选就老老实实拖一圈。
///
/// - `phys_down`：读到本消息时，主键是否真的按着（`GetAsyncKeyState & 0x8000`）
pub fn should_arm_on_message(phys_down: bool) -> bool {
    phys_down
}


/// 这次收尾该不该被冷却掐掉（纯函数，可单测）。
///
/// ⚠ **只掐 `ClickTap`**（未起笔的自动扩展），永远不掐 `EdgeRelease`（用户真画出来的圈选）。
///
/// 2026-12-04 的雪崩里 45 张截图**全部**是「未起笔 → 单击自动扩展」，`起笔` 0 次 ——
/// 真正拖拽圈选的速度受手速限制，不可能连发，把它纳入冷却只会让手快的人连做两次圈选时
/// 第二次被无声丢掉。
pub fn should_suppress_release(kind: ReleaseKind, cooling: bool) -> bool {
    cooling && matches!(kind, ReleaseKind::ClickTap)
}

/// 把队列里**紧跟着**的同 id `WM_HOTKEY` 一次性取走，返回取走了多少条（不含已取出的那条）。
///
/// 为什么要排空：主键刻意不带 `MOD_NOREPEAT`（长按语义需要重复）。键自动重复约 30ms/条，
/// 而泵每轮只处理一条 + 20ms 休眠，单条处理只要超过 10ms 就开始积压；积压之后每条消息
/// 又都要打日志、发事件，越积越多 —— 实测一次按住积了 70~85 条，松开后还在被逐条消费。
///
/// 排空语义上是**无损**的：所有重复消息表达的都是同一件事「键还按着」，只留最新一条即可。
/// 丢弃的是冗余，不是信息。
///
/// 实现上**只**排空紧跟着的同 id 消息：先用 `PM_NOREMOVE` 探一眼，不是目标就立刻停手、
/// 把它留给主循环按原逻辑处理。为什么不无脑把队列倒空再逐条分发：那等于在这里重写一遍
/// 分发逻辑，而且会把别的热键/窗口消息的处理顺序改掉。
///
/// # Safety
/// 必须在 `pump_thread` 所属线程调用（`PeekMessageW` 作用于线程消息队列）。
unsafe fn drain_repeated_hotkey(id: i32) -> u32 {
    let mut dup = 0u32;
    loop {
        let mut probe: MSG = std::mem::zeroed();
        if PeekMessageW(&mut probe, std::ptr::null_mut(), 0, 0, PM_NOREMOVE) == 0 {
            break;
        }
        if probe.message != WM_HOTKEY || probe.wParam as i32 != id {
            break;
        }
        let mut extra: MSG = std::mem::zeroed();
        if PeekMessageW(&mut extra, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
            break;
        }
        dup += 1;
    }
    dup
}

pub fn is_armed() -> bool {
    ARMED.load(Ordering::SeqCst)
}

pub fn set_armed(v: bool) {
    ARMED.store(v, Ordering::SeqCst);
    log(&format!("[HOTKEY] armed set -> {}", v));
}

/// 前台窗口的一句话描述：`类名 | 标题 | 进程名`。
///
/// 为什么需要它（2026-12-04 第三次排查）：用户报告「只在终端里出现大量无效圈选」，
/// 而所有已找到的机制（自动重复、泵积压、冷却周期）都**与窗口无关** —— 它们解释不了
/// 终端特异性。猜测已经错过两次，这次不再猜：arm 的瞬间把前台窗口记下来，
/// 复现一次就能直接看出来自哪里。
///
/// 取不到的部分写 `?`，绝不 panic —— 这段跑在消息泵上，出错就是热键整体挂掉。
#[cfg(windows)]
fn fg_window_desc() -> String {
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return "无前台窗口".to_string();
        }
        let mut cls = [0u16; 256];
        let n = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
        let class = String::from_utf16_lossy(&cls[..n.max(0) as usize]);

        let mut ttl = [0u16; 256];
        let m = GetWindowTextW(hwnd, ttl.as_mut_ptr(), ttl.len() as i32);
        let title = String::from_utf16_lossy(&ttl[..m.max(0) as usize]);

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);

        let mut exe = String::from("?");
        if pid != 0 {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !h.is_null() {
                let mut buf = [0u16; 512];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0 {
                    let full = String::from_utf16_lossy(&buf[..len as usize]);
                    exe = full.rsplit('\\').next().unwrap_or("?").to_string();
                }
                let _ = windows_sys::Win32::Foundation::CloseHandle(h);
            }
        }
        format!("{class} | {title} | {exe} (pid={pid})")
    }
}

#[cfg(not(windows))]
fn fg_window_desc() -> String {
    "非 Windows".to_string()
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

 // 初始注册：读**用户设置**里的热键（Q1=B 落盘后，不再硬编码 Alt+`）。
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

 // 圈选方式切换键（id=5，默认 Alt+2，2026-11-19 · 方案 A）。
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


 // 长按语义所需状态
    //  - current_vk / current_mods：当前主键（初始 Alt+`；动态注册时更新）；
    // 会把用户设的键恢复成硬编码的旧默认（重启后表现就是「设置看起来没生效」）。
    //  - armed_since：armed 起止时刻，60s 硬超时兜底。
    // 用上面从设置里解析出的值初始化 —— 否则「恢复热键」（ReRegister）
    // 会把用户设的键恢复成硬编码的 Alt+`（重启后表现就是「设置看起来没生效」）。
    let mut current_vk: u32 = init_vk;
    let mut current_mods: u32 = init_mods;
    let mut prev_primary_down = false;
    let mut armed_since: Option<std::time::Instant> = None;
    let mut stalled_since: Option<std::time::Instant> = None;
    // 本次 arm（= 本次物理按下）是否**已经发过收尾**。
    //
    // 为什么必须按「每次按下」记而不是全局记：一次按下只收一次尾是语义约束，
    // 而「上一次按下的收尾」不能拦住「这一次按下的收尾」。arm 时复位、disarm 时复位。
    let mut released_this_press = false;
    // 本次长按累计排空掉多少条重复 WM_HOTKEY。
    //
    // 只累计、不当场记录：按住期间每 20ms 就会排空一次，逐次打日志等于每秒
    // 几十行，而 `log()` 要拿全局文件锁 + `write_all` —— 恰恰是拖慢泵、造成
    // 积压的那件事本身。攒到本次按下收尾/空闲时再汇报一行。
    let mut drained_this_burst: u64 = 0;
    // 已经「跳过收尾、等待 capture 收敛」了多少拍（每拍约 20ms）。
    // 用于给上面那个重试加一个上限：ARM_UNPROPAGATED_TICKS 拍还没等到就作废。
    let mut waited: u32 = 0;
    // 上一条 `WM_HOTKEY(MAIN)` **被读到的**时刻。只用于诊断日志，**不作判据**。
    //
    // ⚠ 它不是消息投递间隔：泵被日志锁 / 截图 I/O 阻塞时它会虚高（实测出现过 431ms，
    //   而键的真实自动重复间隔是 30–62ms）。第 3 版判据把它当"消息多久来一条"用，
    //   于是把残留放行成了新按下 —— 别再拿它做任何决定。
    let mut last_main_msg_ms: Option<u64> = None;
    // 因「读到时键已松开」而丢弃的条数（只累加，空闲时汇总一行，避免自己拖慢自己）。
    let mut stale_dropped_this_burst: u64 = 0;

    // 消息循环：PeekMessageW 非阻塞轮询 + 命令通道排空
    loop {
        // 排空命令队列
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                PumpCmd::SelectOnce { id, requested, reply } => {
                    // Serialize button and keyboard activation. Drop delayed requests.
                    let ready = requested.elapsed().as_millis() < 750
                        && !is_armed() && !capture::is_armed()
                        && !capture::is_capturing() && capture::can_select_once(id);
                    if ready {
                        armed_since = Some(std::time::Instant::now());
                        released_this_press = true; // This time mouse-up completes the gesture.
                        set_armed(true);
                        capture::begin_session();
                        capture::select_once(id);
                    }
                    if reply.send(ready).is_err() && ready {
                        capture::disarm_reason("toolbar_closed");
                    }
                }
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
                    // ── 同 id 的重复消息**一次性排空**（2026-12-04 终端事故 · 改动 1）──
                    //
                    // 为什么要排空：主键刻意不带 `MOD_NOREPEAT`（长按语义需要重复）。
                    // 键自动重复约 30ms/条，而泵每轮只处理一条 + 20ms 休眠，单条处理
                    // 只要超过 10ms 就开始积压；积压之后每条消息又都要打日志、发事件，
                    // 越积越多 —— 实测一次按住积了 70~85 条，松开后还在被逐条消费。
                    //
                    // 排空语义上是**无损**的：所有重复消息表达的是同一件事「键还按着」，
                    // 只留最新一条即可。丢弃的是冗余，不是信息。
                    //
                    // 实现上**只**排空紧跟着的同 id 消息：先用 `PM_NOREMOVE` 探一眼，
                    // 不是 `WM_HOTKEY id=1` 就立刻停手、把它留给主循环按原逻辑处理。
                    // 为什么不无脑把队列倒空再逐条分发：那等于在这里重写一遍分发逻辑，
                    // 而且会把别的热键/窗口消息的处理顺序改掉。
                    let drained = drain_repeated_hotkey(HOTKEY_ID_MAIN);
                    // ⚠ 累计到本段结束再一次性记录，**不在这里逐轮打日志**。
                    //   按住期间每 20ms 就会跑到这里，逐轮打就是每秒 50 行 ——
                    //   而写日志（全局 Mutex + write_all）正是拖慢泵、造成积压的
                    //   东西本身。这里只做加法，汇报放到按键松开/空闲那一刻。
                    drained_this_burst += drained as u64;

                    // ── 诊断计时（**不是判据**）──
                    //
                    // `gap` 记的是「距上一条同 id 消息**被读到**的毫秒数」。它**不等于**
                    // 消息投递间隔：泵被全局日志锁 / 截图 I/O 阻塞时会虚高（实测出现过
                    // 431ms，而键的真实自动重复间隔只有 30–62ms）。
                    //
                    // ⚠ 第 3 版判据（2026-12-04 第二次返工）把它当"消息密度"用，于是
                    //   凡是阻塞造成的虚高都会把残留放行成"新按下"⇒ 凭空一张截图 ⇒
                    //   写截图日志 ⇒ 再阻塞，形成与窗口无关的自反馈环（实测 72 轮）。
                    //   这个数现在只进日志，用来观察泵积压得有多严重。
                    let now_ms = unsafe { GetTickCount() } as u64;
                    let gap = last_main_msg_ms.map(|prev| now_ms.saturating_sub(prev));
                    last_main_msg_ms = Some(now_ms);

                    // 长按语义 —— 按下=进入圈选（arm-only，绝不 toggle）；
                    // armed 期间再次按下：忽略（不得开第二个套索层）。
                    //
                    // ⚠ `is_armed()` 为真这条分支**刻意什么都不做、也不打日志**。
                    //   长按期间系统每 30ms 投递一条，20ms 一轮就是每秒约 33 条；
                    //   而 `log()` 要拿全局文件锁 + `write_all`，恰恰是拖慢泵、造成
                    //   积压的东西本身 —— 一边被它拖慢、一边为每条重复写一行日志，
                    //   是正反馈。排空的累计行已足够说明「积压了多少」。
                    if !is_armed() {
                        // 物理键态是**唯一**判据（见 `should_arm_on_message`）：读到消息时
                        // 键没按着，就绝不 arm —— 那要么是陈年残留，要么是极快点按。
                        // 前者 arm 会凭空多出一张截图，后者漏掉只是少一次自动扩展。
                        let phys_down =
                            unsafe { GetAsyncKeyState(current_vk as i32) as i32 & 0x8000 != 0 };
                        if !should_arm_on_message(phys_down) {
                            // 只计数不写日志 —— 写日志正是拖慢泵的那件事（见上方说明）。
                            stale_dropped_this_burst += 1;
                        } else {
                            set_armed(true);
                            armed_since = Some(std::time::Instant::now());
                            // 同一按下的「已收尾」标记随 arm 复位 —— 见 already_released。
                            released_this_press = false;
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
                            // ── 诊断（2026-12-04 第三次排查）：arm 瞬间的现场 ──
                            //
                            // 用户明确否定「与按住时长有关」：自动重复在任何窗口都发生，
                            // 解释不了终端特异性。所以不再靠猜 —— 把前台窗口原样记下来，
                            // 复现一次就能看出「只有终端」是真相关还是错觉。
                            //
                            // 只在 arm 时记一行（不是每条 WM_HOTKEY），不会拖慢泵。
                            //
                            // 顺带在这里结算「上一轮按下的残留丢弃条数」：
                            // 这是全泵唯一一个**频率由用户按键次数决定**的日志点，
                            // 拿它当汇总点，空闲时既不写日志、也不丢信息。
                            // （别再放回未 armed 的 else 分支 —— 那条路每 20ms 跑一次，
                            //   2026-12-07 实测一按刷出 35 行。）
                            if stale_dropped_this_burst > 0 {
                                log(&format!(
                                    "[HOTKEY] 上一轮按下共丢弃 {stale_dropped_this_burst} 条「读到时键已松开」的消息（不再 arm）"
                                ));
                                stale_dropped_this_burst = 0;
                            }
                            //
                            // 一并记 `gap`（距上一条同 id 消息被读到的毫秒数）：
                            // ⚠ 它**不是**消息投递间隔，泵被阻塞时会虚高 —— 这正是第 3 版
                            //   "密度判据"出错的地方。留着只是为看清阻塞有多严重，不作判据。
                            log(&format!(
                                "[HOTKEY] arm 现场 前台={} gap={} phys_down={}",
                                fg_window_desc(),
                                match gap {
                                    Some(g) => format!("{g}ms"),
                                    None => "首条".to_string(),
                                },
                                phys_down
                            ));
                            if let Ok(guard) = ARMED_EVENT_TX.lock() {
                                if let Some(tx) = guard.as_ref() {
                                    let _ = tx.send(true);
                                }
                            }
                        }
                    }
                } else if id == HOTKEY_ID_LASSO_MODE {
                    // 换圈法：椭圆 → 矩形 → 自定义 → 椭圆 …
                    //
 // ⚠ 拍板「什么都不弹」：这里**刻意**不发任何通知事件、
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
                    unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
                }
            } else {
                unsafe { TranslateMessage(&msg); DispatchMessageW(&msg); }
            }
        }

 // ── 长按松开检测（方案 b，20ms 轮询 GetAsyncKeyState，物理状态不受 LL 钩子影响）──
        let primary_down = (GetAsyncKeyState(current_vk as i32) as i32 & 0x8000) != 0;
        if is_armed() {
            // 硬超时兜底：任何死锁的最后保险。
            //
            // ⚠ 2026-12-04 事故修正：原来一律 60s，代价太大 —— 一旦收尾丢失，
            //   用户就要挨满一分钟的异常状态。现在分两档：
            //   - **笔画已画完、只在等热键松开**（capturing=true 但键盘屏蔽已解除，
            //     见 capture.rs 的 WM_LBUTTONUP 改动）⇒ 3s。这种状态没有任何正常理由
            //     停留，收尾肯定丢了，赶紧收摊，别让 capture 卡着占住整个会话。
            //   - 其余（用户可能正在慢慢画）⇒ 保持 60s，不打断真的长笔画。
            let stalled = capture::is_capturing() && !crate::lasso::key_blocking();
            let now = std::time::Instant::now();
            let (since, limit_secs) = if stalled {
                // Start recovery time at mouse-up, not at the beginning of a long stroke.
                (*stalled_since.get_or_insert(now), 3)
            } else {
                stalled_since = None;
                let idle = capture::selecting_once() && !capture::is_capturing();
                (*armed_since.get_or_insert(now), if idle { 10 } else { 60 })
            };
            if since.elapsed().as_secs() >= limit_secs {
                if stalled {
                    log(&format!(
                        "[HOTKEY] armed 超时 {}s（笔画已结束、热键收尾丢失）→ disarm 自救",
                        limit_secs
                    ));
                } else {
                    log(&format!(
                        "[HOTKEY] armed 超时 {}s → disarm（hard timeout）",
                        limit_secs
                    ));
                }
                capture::disarm_reason("timeout");
                armed_since = None;
                released_this_press = false;
                waited = 0;
            } else {
                // P1：统一走 classify（EdgeRelease 常规松开；ClickTap 点按兜底）
                //
                // ⚠ 改动 3：`armed` 传 **`is_armed()` 的真实值**，不再硬编码 true。
                //   旧代码传 true 时，capture 线程刚 disarm、泵的 `is_armed()` 还没更新的
                //   那几十毫秒里仍会继续判定，配合 `released_this_press` 才能彻底掐掉
                //   同一次按下的第二次收尾（实测 51 次 arm 换来 66 次 ClickTap）。
                let kind = classify_hotkey_release(
                    prev_primary_down,
                    primary_down,
                    is_armed(),
                    capture::is_capturing(),
                    released_this_press,
                );
                // 改动 4：收尾冷却 —— **只掐 ClickTap（未起笔的自动扩展）**。
                //
                // 为什么只掐 ClickTap：2026-12-04 的雪崩里，45 张截图**全部**是
                // 「未起笔 → 单击自动扩展」，`起笔` 0 次。真正的拖拽圈选（EdgeRelease）
                // 从来没有参与过雪崩 —— 它是用户手画的，速度受手速限制，不可能连发。
                // 把 EdgeRelease 也纳入冷却只会有一个后果：手快的人连做两次圈选时
                // 第二次被无声丢掉（而且 armed 会挂到 60s 超时）。所以不碰它。
                let now_ms = unsafe { GetTickCount() } as u64;
                let last_ms = LAST_RELEASE_MS.load(Ordering::SeqCst);
                let cooling = !release_cooldown_ok(last_ms, now_ms);
                if should_suppress_release(kind, cooling) {
                    // ⚠ 这里**必须顺手 disarm**，不能只是「跳过收尾」：
                    //   跳过之后 armed 仍是 true，而本拍的 kind 下一拍会变成 None
                    //   （already_released），于是 armed 一直挂到 60s 超时 ——
                    //   期间用户再按热键全被「已 armed」吞掉。
                    //   冷却期间被丢的是这一次自动扩展，armed 必须一并清掉。
                    log(&format!(
                        "[HOTKEY] 自动扩展冷却中（距上次 {}ms < {}ms）→ 丢弃并 disarm",
                        now_ms.saturating_sub(last_ms),
                        RELEASE_COOLDOWN_MS
                    ));
                    capture::disarm_reason("cooldown");
                    armed_since = None;
                    released_this_press = false;
                } else {
                    // ⚠ 2026-12-04 死锁修正：**只有 capture 侧确实 armed 了，才发收尾并上锁**。
                    //
                    //   为什么必须过这道闸：`finish_lasso_on_release()` 只是 Post 一条消息，
                    //   真正的动作在 capture 线程里，且它开头就 `if is_armed()` —— 没 armed
                    //   就直接把消息丢掉。而 `capture::ARMED` 由 lib.rs 的转发线程异步写入，
                    //   比泵这边晚几步。
                    //
                    //   事故原样：点按 → arm → 同一拍判 EdgeRelease → Post 收尾，但此刻
                    //   capture 还没 armed ⇒ 收尾被丢弃；而泵已经把 `released_this_press`
                    //   置真，之后每一拍 classify 都返回 None ⇒ **永远不再重试**。用户随后
                    //   起笔圈选，`capturing` 卡在 true、键盘屏蔽一直开到 60s 硬超时 ——
                    //   这 38 秒里除 Esc 外所有按键被吞，整机看起来就是卡死。
                    //
                    //   所以：capture 没 armed 就**什么锁都不上**（不置 released_this_press、
                    //   不写冷却），留待下一拍重试。转发线程通常几十毫秒内就把 armed 送到，
                    //   下一拍（20ms 后）即可真正收尾。若迟迟送不到，下面的
                    //   `ARM_UNPROPAGATED_TICKS` 兜底会在 1.5s 后作废本次按下 —— 既不会
                    //   无限重试，也不会像原来那样挂满 60s。
                    if should_defer_release(kind, capture::is_armed(), capture::is_capturing()) {
                        // 不 latch、不写冷却、不 disarm —— 只跳过本拍，等状态收敛。
                        waited = waited.saturating_add(1);
                        if waited == 1 {
                            log("[HOTKEY] 收尾下发时 capture 尚未 armed → 本拍跳过，下一拍重试");
                        } else if waited >= ARM_UNPROPAGATED_TICKS {
                            // 等了 ~1.5s 还没收敛（转发线程卡住/事件通道断了）：放弃本次按下。
                            //
                            // 这里**必须两边一起 disarm**，不能只清局部变量：
                            //   `armed_since = None` 只是让下一拍重新计时，hotkey 侧 ARMED
                            //   仍是 true ⇒ 泵继续停在 armed 分支、60s 后再超时一次，
                            //   等于把事故重演一遍，只是慢一点。
                            //   由于此分支的前置条件是 `!capturing`，此刻没有任何用户的笔画
                            //   在进行，disarm 不会误伤（`disarm_reason` 会一并解键盘屏蔽）。
                            log(&format!(
                                "[HOTKEY] 等了 {} 拍 capture 仍未 armed → 放弃本次按下并两边 disarm",
                                waited
                            ));
                            capture::disarm_reason("unpropagated");
                            armed_since = None;
                            released_this_press = false;
                            waited = 0;
                        }
                    } else {
                        waited = 0;
                        match kind {
                            ReleaseKind::EdgeRelease => {
                                log("[HOTKEY] 主键已松开 → finish_lasso_on_release（松开即搜）");
                                released_this_press = true;
                                LAST_RELEASE_MS.store(now_ms, Ordering::SeqCst);
                                capture::finish_lasso_on_release();
                            }
                            ReleaseKind::ClickTap => {
                                log("[HOTKEY] 点按（未观测到按下）→ 立即单击自动扩展");
                                released_this_press = true;
                                LAST_RELEASE_MS.store(now_ms, Ordering::SeqCst);
                                capture::finish_lasso_on_release();
                            }
                            ReleaseKind::None => {}
                        }
                    }
                }
            }
        } else {
            armed_since = None;
            stalled_since = None;
            // 已 armed 结束：下一次 arm 是新的一次按下，收尾标记随之复位。
            released_this_press = false;
            // 重试计数同样要复位 —— 否则它会把上一轮按下的等待次数带到下一次。
            waited = 0;
            // 本次长按的排空统计在这里结算一次（按住期间只做加法，见上方变量注释）。
            if drained_this_burst > 0 {
                log(&format!(
                    "[HOTKEY] 本次长按共排空 {drained_this_burst} 条重复 WM_HOTKEY（长按自动重复，只保留最新一条）"
                ));
                drained_this_burst = 0;
            }
            // ⚠ 「丢弃条数」**不在这里**汇总（2026-12-07 真机日志打脸）。
            //
            //   本 `else` 分支是「未 armed」的空转路径：每 20ms 一轮都会跑到这里。
            //   2026-12-04 我把它当成「空闲时的收尾」写在这，结果每条残留消息在下一拍
            //   就被单独汇报一次 —— 实测一次按下一口气刷出 35 行 `共丢弃 1 条`。
            //   那正是本节反复禁止的「在泵里写日志」：写日志要拿全局文件锁 + write_all，
            //   而泵被谁拖慢、谁就制造更多残留，纯自反馈。
            //   汇报点移到下一次 arm 的成功路径（见上方 `arm 现场` 之前），
            //   频率被真实按键次数天然限流，空闲时一行都不写。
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

 /// P1：arm 时 prev 已同步 true → 常规松开即 EdgeRelease（含已起笔）。
    #[test]
    fn release_edge_after_arm() {
        assert_eq!(classify_hotkey_release(true, false, true, false, false), ReleaseKind::EdgeRelease);
        assert_eq!(classify_hotkey_release(true, false, true, true, false), ReleaseKind::EdgeRelease);
    }

 /// P1：点按快于 20ms 轮询（arm 后首拍 prev/cur 均 false、未起笔）→ ClickTap。
    #[test]
    fn click_tap_fast() {
        assert_eq!(classify_hotkey_release(false, false, true, false, false), ReleaseKind::ClickTap);
    }

    /// 已起笔且两拍均 false（异常时序）→ 不误判点按；armed=false / 仍按住 → None。
    #[test]
    fn tap_guard_capturing_and_disarmed() {
        assert_eq!(classify_hotkey_release(false, false, true, true, false), ReleaseKind::None);
        assert_eq!(classify_hotkey_release(false, false, false, false, false), ReleaseKind::None);
        assert_eq!(classify_hotkey_release(true, true, true, false, false), ReleaseKind::None);
    }

    /// 2026-12-04 终端雪崩：**同一次按下只允许收尾一次**。
    ///
    /// 锁的是「泵发信号」与「capture 真正 disarm」之间那几十毫秒的窗口 ——
    /// 那时 `is_armed()` 还是 true、`prev_primary_down` 已被写成 false，
    /// 旧代码会再命中一次 ClickTap。实测 51 次 arm 换来 66 次 ClickTap。
    #[test]
    fn already_released_blocks_second_finish_per_press() {
        // 首拍 EdgeRelease 之后（已收尾），下一拍哪怕条件完全吻合也必须 None。
        assert_eq!(classify_hotkey_release(false, false, true, false, true), ReleaseKind::None);
        assert_eq!(classify_hotkey_release(true, false, true, false, true), ReleaseKind::None);
        // 已收尾的判定必须压过 armed —— 两者同时为真时以「已收尾」为准。
        assert_eq!(classify_hotkey_release(false, false, true, true, true), ReleaseKind::None);
        // armed=false 同样短路（判断顺序无关，结果一致）。
        assert_eq!(classify_hotkey_release(false, false, false, false, true), ReleaseKind::None);
    }

    /// 收尾冷却：0 是「还没收尾过」的哨兵，不能因为 now_ms 小而卡住第一次收尾。
    #[test]
    fn release_cooldown_ok_cases() {
        assert!(release_cooldown_ok(0, 0), "哨兵 0 = 从未收尾，必须放行");
        assert!(release_cooldown_ok(0, 123_456), "哨兵 0 与 now 无关，必须放行");
        assert!(!release_cooldown_ok(1_000, 1_000), "同毫秒必须挡住");
        assert!(!release_cooldown_ok(1_000, 1_399), "差 399ms < 400ms 必须挡住");
        assert!(release_cooldown_ok(1_000, 1_400), "正好 400ms 放行");
        assert!(release_cooldown_ok(1_000, 9_999), "远超冷却放行");
        // GetTickCount 是 u32，约 49.7 天回绕；回绕后 now < last，saturating_sub 归零 ⇒ 挡住。
        assert!(!release_cooldown_ok(u64::from(u32::MAX) - 10, 5), "回绕后不得误放行");
    }

    /// arm 判定：**读到时键没按着，就绝不 arm**。
    ///
    /// 这是四次返工后的最终判据。前三版（松开边沿 / 收尾冷却 / 消息密度）都被真机
    /// 数据打回过 —— 详见 `should_arm_on_message` 的文档注释里的四条历史。
    #[test]
    fn arm_requires_a_real_key_down() {
        // 键真的按着：真实按下，必须 arm。
        assert!(
            should_arm_on_message(true),
            "读到消息时键按着，就是一次真实按下，必须 arm"
        );

        // 键已松开：不管间隔多少，一律不 arm。
        //
        // 这条锁的是 72 轮 / 124 次凭空截图：那些 arm 全部来自「键早就松了、消息还在
        // 队列里排队」，密度判据因为 gap 被 I/O 阻塞推高而放行了它们。
        assert!(
            !should_arm_on_message(false),
            "读到时键已松开，说明这次按下已经结束（或消息是陈年残留），绝不能 arm —— \
             放行它就会凭空多一张截图"
        );
    }

    /// 冷却只掐「未起笔的自动扩展」，绝不掐用户真正画出来的圈选。
    ///
    /// 锁的是 2026-12-04 雪崩的实际形态：45 张截图**全部**是 `未起笔→单击自动扩展`，
    /// `起笔` 0 次。若把 EdgeRelease 也纳入冷却，手快的人连做两次圈选时第二次会被
    /// 无声丢掉，而且 armed 会挂到 60s 超时。
    #[test]
    fn cooldown_never_drops_a_real_lasso() {
        let cooling = !release_cooldown_ok(1_000, 1_100); // 差 100ms < 400ms
        assert!(cooling, "前提：此刻确实处于冷却窗口内");
        // 冷却中：ClickTap 被掐，EdgeRelease 照常放行。
        assert_eq!(
            should_suppress_release(ReleaseKind::ClickTap, cooling),
            true,
            "冷却中的自动扩展必须掐掉（雪崩正是这条路）"
        );
        assert_eq!(
            should_suppress_release(ReleaseKind::EdgeRelease, cooling),
            false,
            "冷却中用户真画出来的圈选绝不能被掐"
        );
        // 不在冷却：两种都放行。
        assert!(!should_suppress_release(ReleaseKind::ClickTap, false));
        assert!(!should_suppress_release(ReleaseKind::EdgeRelease, false));
        // None 永远不「抑制」（它本来就不收尾）。
        assert!(!should_suppress_release(ReleaseKind::None, true));
    }
    /// 收尾必须等到 capture 侧 armed 才发；否则只是跳过本拍，不上任何锁。
    ///
    /// 锁的是 2026-12-04 整机卡死：泵判出松开时 capture 还没 armed（转发线程异步），
    /// 收尾被 `if is_armed()` 静默丢弃，而泵已 latch 成 `released_this_press=true`
    /// ⇒ 此后永不重试 ⇒ capturing 卡住 + 键盘屏蔽硬撑到超时。
    #[test]
    fn defer_release_until_capture_armed() {
        // 正中事故窗口：判出松开，但 capture 既没 armed 也没在圈选 → 必须延后重试。
        assert!(
            should_defer_release(ReleaseKind::EdgeRelease, false, false),
            "capture 未 armed 时收尾发出去也是白扔，必须延后重试"
        );
        assert!(
            should_defer_release(ReleaseKind::ClickTap, false, false),
            "点按同理：capture 未 armed 也不能当场 latch"
        );
        // 正常路径：capture 已 armed → 立刻收尾，不许延后。
        assert!(!should_defer_release(ReleaseKind::EdgeRelease, true, false));
        assert!(!should_defer_release(ReleaseKind::ClickTap, true, false));
        // 用户正在圈选 → 不能替他取消，照发（capture 自己会在收尾时处理）。
        assert!(!should_defer_release(ReleaseKind::EdgeRelease, false, true));
        assert!(!should_defer_release(ReleaseKind::ClickTap, false, true));
        // None 本来就不收尾，谈不上延后。
        assert!(!should_defer_release(ReleaseKind::None, false, false));
        assert!(!should_defer_release(ReleaseKind::None, true, true));
    }

    /// 重试必须有上界：拍数上限是个正数，且长假永不无限等。
    #[test]
    fn defer_retry_is_bounded() {
        assert!(
            ARM_UNPROPAGATED_TICKS > 0,
            "上限为 0 等于不重试，回到事故当天"
        );
        // 每拍 ~20ms，上限应在「够转发线程跑完」与「用户察觉不到卡住」之间。
        let ms = u64::from(ARM_UNPROPAGATED_TICKS) * 20;
        assert!(
            (500..=3000).contains(&ms),
            "重试总时长 {ms}ms 应在 0.5~3s 之间（转发线程通常几十毫秒内到）"
        );
    }

    /// 键名**两种拼法都要认** —— 人写的单字符，与 `KeyboardEvent.code` 的名字。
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

    /// 真队列验证：`drain_repeated_hotkey` 必须**只**取走紧跟着的同 id 消息。
    ///
    /// 为什么这条必须动真队列而不是纯函数：本次事故（2026-12-04 终端 45 张截图）整个
    /// 出在「队列里堆了多少条、取的时候按什么顺序」上，纯算术测不出「取多了/取少了」。
    #[test]
    fn drain_takes_only_adjacent_same_id_messages() {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW;

        let h = thread::spawn(|| unsafe {
            // 建线程消息队列（PeekMessage 首次调用即创建），并拿到本线程 id。
            let tid = GetCurrentThreadId();
            let mut warm: MSG = std::mem::zeroed();
            let _ = PeekMessageW(&mut warm, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);

            // 队列布局（从先到后）：[1,1,1,1] [id=4] [1,1,1]
            for _ in 0..4 {
                PostThreadMessageW(tid, WM_HOTKEY, HOTKEY_ID_MAIN as usize, 0);
            }
            PostThreadMessageW(tid, WM_HOTKEY, HOTKEY_ID_PANEL as usize, 0);
            for _ in 0..3 {
                PostThreadMessageW(tid, WM_HOTKEY, HOTKEY_ID_MAIN as usize, 0);
            }

            // 主循环先取走第一条（真实路径就是这样：先 PM_REMOVE 拿到一条，再排空）。
            let mut first: MSG = std::mem::zeroed();
            assert_ne!(
                PeekMessageW(&mut first, std::ptr::null_mut(), 0, 0, PM_REMOVE),
                0,
                "队列里应该至少有一条消息"
            );
            assert_eq!(first.wParam as i32, HOTKEY_ID_MAIN);

            // 排空：应当只吃掉后面紧跟的 3 条同 id，遇到 id=4 立刻停手。
            let drained = drain_repeated_hotkey(HOTKEY_ID_MAIN);
            assert_eq!(drained, 3, "排空条数不对：取多了会丢别的热键，取少了会留积压");

            // 停手的位置必须正好是 id=4 —— 它和它后面的 3 条都还在队列里。
            let mut next: MSG = std::mem::zeroed();
            assert_ne!(
                PeekMessageW(&mut next, std::ptr::null_mut(), 0, 0, PM_REMOVE),
                0,
                "排水后队列不该是空的"
            );
            assert_eq!(
                next.wParam as i32, HOTKEY_ID_PANEL,
                "排空越界了：把别的热键也吃掉了"
            );

            let mut left = 0;
            loop {
                let mut m: MSG = std::mem::zeroed();
                if PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                left += 1;
            }
            assert_eq!(left, 3, "id=4 之后那 3 条同 id 消息不该被动过");
        });
        h.join().expect("消息队列测试线程 panic");
    }
}
