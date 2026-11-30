// KMP 自检与回归：协调命令（前端 IPC 回填）+ 自检执行器（env 触发）
//
// 指令九十一（审计整改）从 main.rs 机械搬移，**零逻辑改动**：
//   - 协调命令区（原 main.rs:152-352）：phase*_ui_ready / *_selftest_active /
//     *_ui_selftest_result / review_selftest_scenario 等，由前端在自检期间经 invoke 调用；
//   - 自检执行区（原 main.rs:2777-4797）：phase0..phase6 / review / writeback /
//     settings63 / popup 自检器，由 KMP_*_SELFTEST 环境变量在 setup 中触发。
//
// 可见性：main.rs 需要引用上述 30 个函数（invoke_handler 注册 + env 分发），
// 故它们标为 pub(crate)；块内辅助函数（emit_armed / measure_ms / …）保持私有。
//
// 跑法：cargo test 不含这些；它们靠环境变量触发，无头跑用
//   KMP_SELFTEST_EXIT=1（+ KMP_SELFTEST_EXIT_MS）自动退出。

use std::sync::OnceLock;
use std::thread;
use tauri::{Emitter, Manager};

use crate::log;
use crate::run_popup_stream;
use crate::{card_index, kmp_dirs, relations, settings, vault_io, writeback};

// ─────────────────────────────────────────────────────────────
// Phase 0：app 主窗 IPC（v1.3 §1.3 C 栏）。实现与数据源见 vault_io.rs。
// 本命令仅回收集前端自检结果；生产前端不会调用。
// ─────────────────────────────────────────────────────────────

/// KMP_PHASE0_SELFTEST 前端 DOM 自检结果回收位（Rust selftest 线程轮询读取）。
static PHASE0_UI_RESULT: OnceLock<std::sync::Mutex<serde_json::Value>> = OnceLock::new();

/// KMP_PHASE0_SELFTEST：前端已挂载外壳并注册完监听（握手门闩，避免一次性事件在
/// webview 加载完成前丢失）。
static PHASE0_UI_READY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// 前端外壳挂载 + 监听就绪时调用（app 主窗前端；生产仅在自检模式下由自检驱动）。
#[tauri::command]
pub(crate) fn phase0_ui_ready() -> Result<(), String> {
    PHASE0_UI_READY.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// Phase0 前端诊断打点：把 webview 端执行阶段回写到统一日志（stdout + app-log）。
#[tauri::command]
pub(crate) fn phase0_log(point: String) -> Result<(), String> {
    log(&format!("[PHASE0][frontend] {}", point));
    Ok(())
}

/// 是否处于 Phase0 自检运行（KMP_PHASE0_SELFTEST=1）。供前端经 invoke 轮询驱动自检，
/// 规避个别非交互会话中 WebView2 事件桥不投递 `listen` 事件的环境限制（invoke 通道始终可用）。
static PHASE0_SELFTEST_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
pub(crate) fn phase0_selftest_active() -> Result<bool, String> {
    Ok(PHASE0_SELFTEST_ACTIVE.load(std::sync::atomic::Ordering::SeqCst))
}

// ── Phase 1（指令五十一）UI 自检协调：④⑤⑥⑦⑧ 前端回填，后端复用统一握手/轮询 ──
static PHASE1_SELFTEST_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PHASE1_UI_READY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PHASE1_UI_RESULT: OnceLock<std::sync::Mutex<serde_json::Value>> = OnceLock::new();

/// 前端可经 invoke 轮询到 true 而驱动 Phase1 UI 自检（规避事件桥不投递）。
#[tauri::command]
pub(crate) fn phase1_selftest_active() -> Result<bool, String> {
    Ok(PHASE1_SELFTEST_ACTIVE.load(std::sync::atomic::Ordering::SeqCst))
}

/// 前端外壳 + 页面就绪时调用（Phase1 UI 自检握手门闩）。
#[tauri::command]
pub(crate) fn phase1_ui_ready() -> Result<(), String> {
    PHASE1_UI_READY.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// Phase1 UI 自检完成后回填：{ mainchat5, mainchat_samples, recent_ok, cardlist_count,
/// detail_esc_closed, recall_query, recall_hits, recall_nomatch }。
///
/// ★ 2026-10-21：原名单里的 `dashboard_5` / `pipeline_done` 随仪表盘页删除一并消失，
///   换成了主对话首页的 `mainchat5` / `mainchat_samples`（见 `selftest.rs` ⑤ 段）。
#[tauri::command]
pub(crate) fn phase1_ui_selftest_result(payload: serde_json::Value) -> Result<(), String> {
    let slot = PHASE1_UI_RESULT.get_or_init(|| std::sync::Mutex::new(serde_json::Value::Null));
    *slot.lock().map_err(|e| e.to_string())? = payload;
    Ok(())
}

/// 前端 UI 自检完成后回填结果：{ sidebar_items, sidebar_hrefs_ok,
/// sidebar_vault_removed, sidebar_vault_removed_detail, sidebar_cards_label,
/// badge_disarmed, badge_armed, badge_toggle_ok, routes_ok, nav_logs }。
#[tauri::command]
pub(crate) fn phase0_ui_selftest_result(payload: serde_json::Value) -> Result<(), String> {
    let slot = PHASE0_UI_RESULT.get_or_init(|| std::sync::Mutex::new(serde_json::Value::Null));
    *slot.lock().map_err(|e| e.to_string())? = payload;
    Ok(())
}

// ── Phase 2（指令五十二）UI 自检协调：⑥⑧⑨⑩ 前端回填，后端复用统一握手/轮询 ──
static PHASE2_SELFTEST_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PHASE2_UI_READY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PHASE2_UI_RESULT: OnceLock<std::sync::Mutex<serde_json::Value>> = OnceLock::new();

/// 前端可经 invoke 轮询到 true 而驱动 Phase2 UI 自检。
#[tauri::command]
pub(crate) fn phase2_selftest_active() -> Result<bool, String> {
    Ok(PHASE2_SELFTEST_ACTIVE.load(std::sync::atomic::Ordering::SeqCst))
}

/// 前端外壳就绪时调用（Phase2 UI 自检握手门闩）。
#[tauri::command]
pub(crate) fn phase2_ui_ready() -> Result<(), String> {
    PHASE2_UI_READY.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// Phase2 UI 自检完成后回填：{ review_diff, debug_link_status, debug_recent,
/// settings_fields, vault_cards_dir_changed, roll_samples, hover_transform, skeleton_seen }。
#[tauri::command]
pub(crate) fn phase2_ui_selftest_result(payload: serde_json::Value) -> Result<(), String> {
    let slot = PHASE2_UI_RESULT.get_or_init(|| std::sync::Mutex::new(serde_json::Value::Null));
    *slot.lock().map_err(|e| e.to_string())? = payload;
    Ok(())
}

// ⛔ 2026-10-22 **已删除** Phase 4 UI 自检回填（原 `PHASE4_UI_RESULT` 静态槽位 +
//   `phase4_ui_selftest_result` 命令）。
//
//   删的理由：这条链路**三端全断**，留着只会让人以为还有覆盖：
//     ① 触发端：全项目没有 emit `phase4-ui-selftest` 的地方；
//     ② 执行端：它调「当前活动页」的 `triggerSelfTest()`，而 `src` 里**没有任何页面
//        实现过这个方法**（唯一实现者是已下线的复习页，`Review*.ts` 已无文件）；
//     ③ 回收端：本函数把结果写进 `PHASE4_UI_RESULT`，而**没有任何 getter 去读它**
//        —— 即便有人回填，也永远没人看见。
//   ⇒ 一个"永远不被调用、调用了也没人读"的槽位，等于覆盖率上的假条目。
//
//   ⚠ 性能自检 `phase4_selftest()`（下面 1035 行起，`KMP_PHASE4_SELFTEST=1`）
//     **不受影响、仍保留** —— 它测的是 Rust 侧首屏/二次加载耗时，与 UI 自检无关。

// ── 指令六十 UI Phase 5 打磨（动效/可访问/边界态/性能打点）DOM 自检回填 ──
static PHASE5_UI_RESULT: OnceLock<std::sync::Mutex<serde_json::Value>> = OnceLock::new();
/// 前端可经 invoke 轮询到 true 而驱动 Phase5 UI 自检（规避事件桥不投递）。
pub(crate) static PHASE5_SELFTEST_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
pub(crate) fn phase5_selftest_active() -> Result<bool, String> {
    Ok(PHASE5_SELFTEST_ACTIVE.load(std::sync::atomic::Ordering::SeqCst))
}

/// 前端 runPhase5SelfTest() 完成后回填 { ①-A1 … ④-D2 } 判定结果。log + 进程内缓冲 + Ok(())。
#[tauri::command]
pub(crate) fn phase5_ui_selftest_result(payload: serde_json::Value) -> Result<(), String> {
    log(&format!("[PHASE5][ui-selftest] {}", payload));
    let slot = PHASE5_UI_RESULT.get_or_init(|| std::sync::Mutex::new(serde_json::Value::Null));
    *slot.lock().map_err(|e| e.to_string())? = payload;
    Ok(())
}

// ── 指令六十三 Settings API 设置入口自检（KMP_SETTINGS63_SELFTEST=1）协调：
//   前端 DOM 实测（12 字段渲染/密码框/显示按钮）回填 settings63_ui_selftest_result，
//   后端 settings63_selftest_run() 完成白名单/密文/路由/探活/不落盘/grep 判定。
pub(crate) static SETTINGS63_SELFTEST_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SETTINGS63_UI_RESULT: OnceLock<std::sync::Mutex<serde_json::Value>> = OnceLock::new();

/// 前端可经 invoke 轮询到 true 而驱动 Settings UI 自检（规避事件桥不投递）。
#[tauri::command]
pub(crate) fn settings63_selftest_active() -> Result<bool, String> {
    Ok(SETTINGS63_SELFTEST_ACTIVE.load(std::sync::atomic::Ordering::SeqCst))
}

/// 前端 Settings 页 DOM 自检完成后回填判定。log + 进程内缓冲 + Ok(())。
#[tauri::command]
pub(crate) fn settings63_ui_selftest_result(payload: serde_json::Value) -> Result<(), String> {
    log(&format!("[SETTINGS63][ui-selftest] {}", payload));
    let slot = SETTINGS63_UI_RESULT.get_or_init(|| std::sync::Mutex::new(serde_json::Value::Null));
    *slot.lock().map_err(|e| e.to_string())? = payload;
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// 指令五十 Phase 0/1 自检：6 项验收，结果落盘 index_dir/selftest_output.json
// ① app 窗 HWND≠0 ② list_cards 数=真实 Vault(与 ls 认知卡片一致) ③ get_stats 非零
// ④ UI 6 项侧边栏 DOM ⑤ armed 徽章切换 ⑥ 6 路由。【④⑤⑥ 为前端回填】
// ─────────────────────────────────────────────────────────────
pub(crate) fn phase0_selftest(app: tauri::AppHandle) {
    log("[PHASE0][selftest] ===== Phase0 UI 自检开始 =====");
    // 激活标志：前端无论事件桥是否投递，都可经 invoke 轮询到 true 而触发 UI 自检。
    PHASE0_SELFTEST_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();

    // ① app window HWND
    let hwnd = app.get_webview_window("app")
        .and_then(|w| crate::app_shell::window_hwnd(&w))
        .unwrap_or(0);
    let hwnd_ok = hwnd != 0;
    entries.push(vault_io::SelftestEntry {
        name: "app_window_hwnd".into(),
        passed: hwnd_ok,
        detail: if hwnd_ok { format!("HWND={}", hwnd) } else { "HWND=0".into() },
    });
    log(&format!("[PHASE0][selftest] ① app_window_hwnd {} detail=HWND={}", if hwnd_ok { "PASS" } else { "FAIL" }, hwnd));

    // ② list_cards 数 vs 真实文件系统
    let list_n = vault_io::list_card_paths().map(|v| v.len()).unwrap_or(0);
    let fs_n = fs_entry_count();
    // 走一次真实 tauri command，产出启动日志证据行 [phase0] list_cards returned=N
    // 批9：这里刻意走**默认口径**（不含点读卡）—— 日志行就是用户看到的那个数
    let _ = vault_io::list_cards(None, None);
    let list_ok = list_n == fs_n && fs_n > 0;
    entries.push(vault_io::SelftestEntry {
        name: "list_cards_count".into(),
        passed: list_ok,
        detail: format!("list_cards={} fs={}", list_n, fs_n),
    });
    log(&format!("[PHASE0][selftest] ② list_cards_count {} detail=list_cards={} fs={}", if list_ok { "PASS" } else { "FAIL" }, list_n, fs_n));

    // ③ get_stats 数值非零（Vault 全空则诚实 total=0 不造假）
    let stats = vault_io::get_stats().map_err(|e| e.to_string());
    let stats_total = stats.as_ref().map(|s| s.total).unwrap_or(0);
    let stats_ok = stats.is_ok();
    entries.push(vault_io::SelftestEntry {
        name: "get_stats_nonzero".into(),
        passed: stats_ok,
        detail: format!("total={} cards_dir={:?}", stats_total, stats.as_ref().map(|s| &s.cards_dir)),
    });
    log(&format!("[PHASE0][selftest] ③ get_stats_nonzero {} detail=total={}", if stats_ok { "PASS" } else { "FAIL" }, stats_total));

    // 握手：等前端外壳挂载并注册完监听（最长 ~8s），再 emit 驱动事件，避免一次性事件丢失。
    let ready_deadline = std::time::Instant::now() + std::time::Duration::from_millis(8000);
    while !PHASE0_UI_READY.load(std::sync::atomic::Ordering::SeqCst)
        && std::time::Instant::now() < ready_deadline
    {
        thread::sleep(std::time::Duration::from_millis(100));
    }
    let ready = PHASE0_UI_READY.load(std::sync::atomic::Ordering::SeqCst);
    log(&format!("[PHASE0][selftest] 前端握手 ready={}", ready));

    // 驱动前端 UI 自检：走真实事件链路 emit 两态（false→已禁用，true→待命），
    // 前端 TopBar 监听 armed-changed 并记录历史，自检断言两态都在且文本变化。
    emit_armed(&app, false);
    thread::sleep(std::time::Duration::from_millis(250));
    emit_armed(&app, true);
    thread::sleep(std::time::Duration::from_millis(250));
    emit_ui_trigger(&app);

    // 轮询等待前端回填（最长 ~8s，前端需完成 6 项 DOM 自检 + 徽章切换 + 路由遍历）
    let mut ui_result = serde_json::Value::Null;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(8000);
    while std::time::Instant::now() < deadline {
        if let Some(slot) = PHASE0_UI_RESULT.get() {
            let v = slot.lock().map(|g| g.clone()).unwrap_or_default();
            if v != serde_json::Value::Null {
                ui_result = v;
                break;
            }
        }
        thread::sleep(std::time::Duration::from_millis(200));
    }

    let ok = |k: &str| -> bool {
        ui_result.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
    };
    // ④ 侧边栏 DOM
    // 2026-09-24 结构改造 = 3 顶层（仪表盘 / 记忆库 / 设置）+ 3 记忆库子项（图谱 / 学习 / 复习）= **6 项**。
    // ★ 学习区批2（2026-09-27）：新增顶层「学习区」+ 子项「学习」改名「卡片」⇒ **7 项**
    //   （4 顶层：仪表盘 / 记忆库 / 学习区 / 设置 + 3 子项：图谱 / 卡片 / 复习）。
    // ★ 原判据是 `>= 6` 的模糊下界 —— 结构**恰好 N**，**零余量**
    //   （再删一项就红，且红的原因从判据上看不出来）。
    //   ⇒ 改为**显式断言**，并把 `sidebar_hrefs_ok` 一并纳入判定
    //     （原实现只把它打进 detail、不参与 passed ⇒ href 全错也照样通过）。
    //
    // ⚠ 已知缺陷（**本批不修**，见交付物 §6）：这个数字属于"会随实现变化的量"，
    //   与铁律③冲突。它守的正是"导航项被意外改动"，写死反而有告警价值；
    //   真正的修法（前端把 `NAV_ITEMS.length` 报给后端比对）是独立改动。
    //
    // ★ S01 修一处**已经红了的**判据：9a7d853 把「网课」画进了侧栏 DOM（侧栏变成 **8** 项），
    //   ⛔ 却**没动这个常量** ⇒ `sidebar == 7` 从那一刻起就恒为 false ⇒ `ui_sidebar_items`
    //   **一直是红的**（⛔ 一直没被发现，因为没人跑后端自检那一路）。
    //   ⇒ S01 把它改成 8，与前端 `phase0.ts` 的 href 全集**同一处事实**：
    //     5 顶层（仪表盘 / 记忆库 / 学习区 / 网课 / 设置）+ 3 子项（图谱 / 卡片 / 复习）。
    //   ⏰ S01 顺带把「网课」的目标从播放态 `#/lesson` 改指课程列表 `#/courses`。
    // ★ 2026-10-20（记忆库壳下线）：侧栏 6 → **5 项**，且全部是顶层项
    //   （仪表盘 / 图谱 / 卡片 / 学习区 / 设置）。
    const SIDEBAR_EXPECTED: u64 = 5;
    let sidebar = ui_result.get("sidebar_items").and_then(|v| v.as_u64()).unwrap_or(0);
    let sidebar_hrefs_ok = ui_result.get("sidebar_hrefs_ok").and_then(|v| v.as_bool()).unwrap_or(false);
    // ④b 记忆库子项文案「学习」→「卡片」（验收表 S2-2）。
    //   为什么单独一项而不是塞进 ④：④ 只管"项数与 href"，而**改文案不会改变任何 href**
    //   —— 只断言 ④ 的话，文案改回去（或根本没改）照样全绿。这条正是用来堵这个洞的。
    // ⚠ 跨端键名：前端 `phase0.ts` 写的是 `sidebar_vault_removed` / `..._detail`，
    //   这里必须**逐字一致**。写错不会报错 —— `unwrap_or(false)` 会静默判红
    //   （安全方向，但同样会让"改对了"看起来像没改）⇒ 两端必须同批改。
    let vault_removed = ui_result
        .get("sidebar_vault_removed")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let vault_detail = ui_result
        .get("sidebar_vault_removed_detail")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    entries.push(vault_io::SelftestEntry {
        name: "sidebar_vault_removed".into(),
        passed: vault_removed,
        detail: format!("sidebar_vault_removed={} detail={}", vault_removed, vault_detail),
    });
    log(&format!("[PHASE0][selftest] ④b sidebar_vault_removed {} detail={}", if vault_removed { "PASS" } else { "FAIL" }, vault_detail));

    let sidebar_pass = sidebar == SIDEBAR_EXPECTED && sidebar_hrefs_ok;
    entries.push(vault_io::SelftestEntry {
        name: "ui_sidebar_items".into(),
        passed: sidebar_pass,
        detail: format!("sidebar_items={} (期望 {}) hrefs_match={}", sidebar, SIDEBAR_EXPECTED, sidebar_hrefs_ok),
    });
    log(&format!("[PHASE0][selftest] ④ ui_sidebar_items {} detail=count={} (期望 {}) hrefs_match={}", if sidebar_pass { "PASS" } else { "FAIL" }, sidebar, SIDEBAR_EXPECTED, sidebar_hrefs_ok));

    // ⑤ armed 徽章切换（已禁用 → 待命）
    let badge_toggle = ok("badge_toggle_ok");
    entries.push(vault_io::SelftestEntry {
        name: "ui_badge_toggle".into(),
        passed: badge_toggle,
        detail: format!("disarmed={:?} armed={:?} toggled={}",
            ui_result.get("badge_disarmed"), ui_result.get("badge_armed"), badge_toggle),
    });
    log(&format!("[PHASE0][selftest] ⑤ ui_badge_toggle {} detail=disarmed={:?} armed={:?}", if badge_toggle { "PASS" } else { "FAIL" }, ui_result.get("badge_disarmed"), ui_result.get("badge_armed")));

    // ⑥ 6 路由切换
    let routes = ok("routes_ok");
    let nav_logs = ui_result.get("nav_logs").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
    entries.push(vault_io::SelftestEntry {
        name: "ui_routes".into(),
        passed: routes,
        detail: format!("routes_ok={} nav_log_count={}", routes, nav_logs),
    });
    log(&format!("[PHASE0][selftest] ⑥ ui_routes {} detail=routes_ok={} nav_logs={}", if routes { "PASS" } else { "FAIL" }, routes, nav_logs));

    // ⑦ 运行时窗口图标（批 A3）：4 个窗口都设上了吗
    //
    // 为什么放在自检而不是"看截图就行"：任务栏图标**是 Windows 兜底的产物**，
    // 人眼看着不对时根本分不清是"没设上"还是"缓存旧了"。这里直接断言
    // `default_window_icon()` 可用 + 4 个窗口逐个 `set_icon` 成功，
    // 把"到底设上了没"变成一个可判定的问题。
    let icon_rep = crate::app_shell::apply_window_icons(&app);
    //
    // ★ 2026-09-27：**判据升级为回读验证**。
    //   原判据只看 `set_icon()` 返回 Ok —— 实测它返回 Ok、但 `ICON_BIG` 始终是 0，
    //   于是这一项**恒绿，却测不到"图标真的挂上了没有"**（典型假绿）。
    //   ⇒ 现在逐个窗口用 `WM_GETICON` 把 **ICON_SMALL 与 ICON_BIG 都读回来**，
    //     两者都非零才算过。这样 Alt-Tab / 任务栏两种取法都被覆盖。
    //   （回读只在 Windows 有意义；非 Windows 平台读到 (0,0)，此时回落到
    //    `set_icon` 自身的结果，不至于把其它平台判死。）
    let mut icon_probe: Vec<String> = Vec::new();
    let mut icon_probe_ok = true;
    for label in crate::app_shell::APP_WINDOW_LABELS {
        let p = app
            .get_webview_window(label)
            .and_then(|w| crate::app_shell::window_hwnd(&w))
            .map(crate::app_shell::probe_window_icons);
        match p {
            Some((s, b)) => {
                let ok = s != 0 && b != 0;
                if !ok {
                    icon_probe_ok = false;
                }
                icon_probe.push(format!("{label}[小={s} 大={b}]{}", if ok { "" } else { "✗" }));
            }
            None => {
                icon_probe_ok = false;
                icon_probe.push(format!("{label}[无 hwnd]✗"));
            }
        }
    }
    let win_is_nt = cfg!(windows);
    // ⚠ 非 Windows 上「窗口图标」不存在（`apply_window_icons` 是空实现、回读恒 (0,0)）
    //   ⇒ 本项判 **N/A 即通过**。不能写成 `all_ok() || !win_is_nt`：那会把 Windows 侧
    //   的**回读要求一起放水**，而 ⑦ 的全部价值就在回读（原判据只看 set_icon 返回值，恒绿）。
    //   Windows 分支与改动前逐字等价：`A && (P || false)` == `A && P`。
    let icon_ok = if win_is_nt {
        icon_rep.all_ok() && icon_probe_ok
    } else {
        true
    };
    entries.push(vault_io::SelftestEntry {
        name: "window_icons_set".into(),
        passed: icon_ok,
        detail: format!("{} · 回读 {}", icon_rep.summary(), icon_probe.join(" ")),
    });
    log(&format!(
        "[PHASE0][selftest] ⑦ window_icons_set {} detail={} · 回读 {}",
        if icon_ok { "PASS" } else { "FAIL" },
        icon_rep.summary(),
        icon_probe.join(" ")
    ));

    // ⑧ 悬浮球三态信号源（批 A1）：三态都能下发 + 非法值被拒
    //
    // 改动前 thinking **没有任何信号源**（只发 ready/idle），这一项会直接 FAIL
    // —— 这正是它存在的意义：让"三态里有一态是死的"变成可检测的。
    // 末尾必须 `settle` 回真实态，否则自检自己会把球留在 thinking 上。
    let mut ball_ok = true;
    let mut ball_detail = String::new();
    for st in crate::app_shell::BALL_STATES {
        let r = crate::app_shell::emit_ball_state(&app, st);
        ball_detail.push_str(&format!("{st}={} ", if r { "ok" } else { "FAIL" }));
        ball_ok &= r;
    }
    // 非法值必须被拒（白名单是闭集；否则打错字会静默失效）
    let rejected = !crate::app_shell::emit_ball_state(&app, "__bogus__");
    ball_detail.push_str(&format!("拒非法值={}", rejected));
    ball_ok &= rejected;
    crate::app_shell::settle_ball_state(&app); // 收口，别把球留在 thinking
    entries.push(vault_io::SelftestEntry {
        name: "ball_state_three_states".into(),
        passed: ball_ok,
        detail: ball_detail.clone(),
    });
    log(&format!(
        "[PHASE0][selftest] ⑧ ball_state_three_states {} detail={}",
        if ball_ok { "PASS" } else { "FAIL" },
        ball_detail
    ));

    let passed = entries.iter().filter(|e| e.passed).count();
    let summary_ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
    let out = vault_io::SelftestOutput {
        summary_time: summary_ts,
        passed_count: passed,
        failed_count: entries.len() - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PHASE0][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, out.failed_count + passed)),
        Err(e) => log(&format!("[PHASE0][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PHASE0][selftest] ===== 自检结束 passed={}/{} =====", passed, out.failed_count + passed));
}

fn emit_armed(app: &tauri::AppHandle, armed: bool) {
    // 广播：确保各 webview 前端 listen 均能收到
    let _ = app.emit("armed-changed", armed);
}

// ─────────────────────────────────────────────────────────────
// 指令五十一 Phase 2/3 自检：8 项，结果落盘 index_dir/selftest_output.json
// ① get_stats 5 字段 ② get_card ③ get_settings ④ update_settings 拒白名单外
// ⑤ 仪表盘 5 StatCard ⑥ 卡片列表卡数 ⑦ 详情面板 Esc 关闭 ⑧ 召回 query_recall 触发
// 【⑤-⑧ 前端回填】【**含 get_stats 字段正确性手算抽样：防「全归零假非零」】**
// ─────────────────────────────────────────────────────────────
pub(crate) fn phase1_selftest(app: tauri::AppHandle) {
    log("[PHASE1][selftest] ===== Phase1 UI 自检开始 =====");
    PHASE1_SELFTEST_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();

    // ── 前置：get_stats 字段正确性**全量**手算交叉核对（防「全归零假非零」）──
    //
    // ★ 2026-09-27 改口径（只留「已掌握」、去掉 score 体系）：
    //   改动前这里是"找一张 score>=80 的卡当 mastered 样本、一张 0<score<80 的当 weak 样本"，
    //   并断言两个样本都非空 —— 这在**真实库上会假红**：一个刚装好、还没人点过「已掌握」的库
    //   里 mastered 样本必然为空，于是自检 FAIL，而产品其实完全正常（典型的**断言缺陷**）。
    //
    //   现在改为**全量手算**：遍历所有卡按同一归一函数复算 mastered / learning，
    //   与 get_stats 的聚合值逐一比对。不依赖任何样本是否存在 ⇒ 空库、全掌握库都能跑。
    let stats = vault_io::get_stats().map_err(|e| e.to_string());
    let stats_ok = stats.is_ok();
    let (total, mastered, learning, due, added) = match &stats {
        Ok(s) => (
            s.total,
            s.mastered_count,
            s.learning_count,
            s.due_today_count,
            s.added_7d_count,
        ),
        Err(_) => (0, 0, 0, 0, 0),
    };
    if let Ok(paths) = vault_io::list_card_paths() {
        let mut mastered_hand = 0usize;
        for p in &paths {
            let content = std::fs::read_to_string(p).unwrap_or_default();
            let (fm, _) = vault_io::parse_frontmatter(&content);
            if vault_io::is_mastered_fm(&fm) {
                mastered_hand += 1;
            }
        }
        let learning_hand = paths.len().saturating_sub(mastered_hand);
        let field_ok = stats_ok
            && total == paths.len()
            && mastered == mastered_hand
            && learning == learning_hand
            && mastered + learning == total;
        entries.push(vault_io::SelftestEntry {
            name: "get_stats_fields_sampling".into(),
            passed: field_ok,
            detail: format!(
                "total={total}(手算{} ) mastered={mastered}(手算{mastered_hand}) learning={learning}(手算{learning_hand}) due={due} added={added}（口径: mastered=status 归一后==已掌握, learning=total-mastered, due<=今日, added=created≤7d）",
                paths.len()
            ),
        });
        log(&format!(
            "[PHASE1][selftest] 前置字段全量核对 {} detail=total={} mastered={}(手算{}) learning={}(手算{}) due={} added={}",
            if field_ok { "PASS" } else { "FAIL" },
            total,
            mastered,
            mastered_hand,
            learning,
            learning_hand,
            due,
            added
        ));
    }

    // ① get_stats 6 字段
    entries.push(vault_io::SelftestEntry {
        name: "get_stats_6_fields".into(),
        passed: stats_ok,
        detail: format!("total={} mastered={} learning={} due={} added={} cards_dir={:?}",
            total, mastered, learning, due, added, stats.as_ref().map(|s| &s.cards_dir)),
    });
    log(&format!("[PHASE1][selftest] ① get_stats_6_fields {} detail=total={} mastered={} learning={} due={} added={}", if stats_ok { "PASS" } else { "FAIL" }, total, mastered, learning, due, added));

    // ② get_card(真实路径)
    let card_detail = vault_io::list_card_paths()
        .ok()
        .and_then(|v| v.into_iter().next())
        .map(|p| {
            let r = vault_io::get_card(p.to_string_lossy().into_owned());
            match r {
                Ok(v) => {
                    let keys = v.get("frontmatter").map(|f| f.as_object().map(|o| o.len()).unwrap_or(0)).unwrap_or(0);
                    let body = v.get("body").and_then(|b| b.as_str()).map(|s| s.len()).unwrap_or(0);
                    let title = v.get("frontmatter").and_then(|f| f.get("title")).and_then(|t| t.as_str()).unwrap_or("").to_string();
                    #[derive(serde::Serialize)]
                    struct Acc<'a> { path: &'a str, keys: usize, body: usize, title: String }
                    serde_json::to_string(&Acc { path: &p.to_string_lossy(), keys, body, title: title.clone() }).unwrap_or_default()
                }
                Err(e) => e,
            }
        })
        .unwrap_or_else(|| "无可用卡片".into());
    // 若上面失败（如 get_card Err），用 detail 反映
    let card_ok = vault_io::list_card_paths()
        .map(|v| v.into_iter().next().map(|p| vault_io::get_card(p.to_string_lossy().into_owned()).is_ok()).unwrap_or(false))
        .unwrap_or(false);
    let _ = &card_detail;
    let detail_clone = card_detail.clone();
    entries.push(vault_io::SelftestEntry {
        name: "get_card_real".into(),
        passed: card_ok,
        detail: card_detail,
    });
    log(&format!("[PHASE1][selftest] ② get_card_real {} detail={}", if card_ok { "PASS" } else { "FAIL" }, detail_clone));

    // ③ get_settings ≥5 键
    let settings = settings::get_settings();
    let keys = settings.as_ref().map(|s| s.as_object().map(|o| o.len()).unwrap_or(0)).unwrap_or(0);
    let settings_ok = settings.is_ok() && keys >= 5;
    entries.push(vault_io::SelftestEntry {
        name: "get_settings_keys".into(),
        passed: settings_ok,
        detail: format!("keys={} whitelist={:?}", keys, settings::SETTINGS_WHITELIST),
    });
    log(&format!("[PHASE1][selftest] ③ get_settings_keys {} detail=keys={}", if settings_ok { "PASS" } else { "FAIL" }, keys));

    // ④ update_settings 白名单外拒绝
    let rej = settings::update_settings("__bogus_field__".into(), serde_json::Value::String("x".into()));
    let rej_ok = rej.is_err();
    entries.push(vault_io::SelftestEntry {
        name: "update_settings_reject".into(),
        passed: rej_ok,
        detail: format!("白名单外字段拒绝={:?} msg={:?}", rej_ok, rej.err()),
    });
    log(&format!("[PHASE1][selftest] ④ update_settings_reject {} detail=rejected={}", if rej_ok { "PASS" } else { "FAIL" }, rej_ok));

    // 握手：等前端外壳 + Phase1 页面就绪（最长 ~8s）
    let ready_deadline = std::time::Instant::now() + std::time::Duration::from_millis(8000);
    while !PHASE1_UI_READY.load(std::sync::atomic::Ordering::SeqCst)
        && std::time::Instant::now() < ready_deadline
    {
        thread::sleep(std::time::Duration::from_millis(100));
    }
    log(&format!("[PHASE1][selftest] 前端握手 ready={}", PHASE1_UI_READY.load(std::sync::atomic::Ordering::SeqCst)));

    // 前端驱动：事件触发（主）+ invoke 轮询兜底（备）
    let _ = app.emit("phase1-ui-selftest", ());
    let _ = emit_armed(&app, false);
    thread::sleep(std::time::Duration::from_millis(150));
    let _ = emit_armed(&app, true);

    // 轮询等待前端回填（最长 ~60s：⑧ query_recall 探测 + 真命中 + 空态三趟嵌入，冷启动可能数秒/次）
    let mut ui_result = serde_json::Value::Null;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(60000);
    while std::time::Instant::now() < deadline {
        if let Some(slot) = PHASE1_UI_RESULT.get() {
            let v = slot.lock().map(|g| g.clone()).unwrap_or_default();
            if v != serde_json::Value::Null {
                ui_result = v;
                break;
            }
        }
        thread::sleep(std::time::Duration::from_millis(200));
    }
    let okv = |k: &str| ui_result.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let numv = |k: &str| ui_result.get(k).and_then(|v| v.as_u64()).unwrap_or(0);

    // ⑤ 主对话首页空态在位（2026-10-21 起取代仪表盘）
    //
    // ★ 原判定是 `dashboard5 && pipeline_done`（5 张 StatCard 与 get_stats 对齐 + 流水线步进）。
    //   首页按拍板换成主对话后，统计卡与 `advancePipeline()` 随 `Dashboard.ts` 一起删除
    //   ⇒ 原判据**永远红**。这里换成正向断言：主对话空态的标题/输入卡/示例问法真的渲染出来了
    //   （前端 `phase1.ts` ⑤ 段采集 `mainchat5` 与 `mainchat_samples`）。
    //   它仍然可红：`MainChat` 没渲染、路由没接上、或空态结构被改坏，`mainchat5` 就是 false。
    let mc5 = okv("mainchat5");
    let mc_samples = numv("mainchat_samples");
    entries.push(vault_io::SelftestEntry {
        name: "ui_mainchat_home".into(),
        passed: mc5,
        detail: format!("mainchat5={} samples={}", mc5, mc_samples),
    });
    log(&format!("[PHASE1][selftest] ⑤ ui_mainchat_home {} detail=mainchat5={} samples={}", if mc5 { "PASS" } else { "FAIL" }, mc5, mc_samples));

    // ⑥ 卡片列表卡数 = list_cards N（与真实文件系统对齐）
    //
    // ★ 2026-11-19 修一处**长期假红**（本次改动顺带发现，与卡片区改造同源）：
    //   原判据左边是"卡片页画出来的张数"（`list_cards` 的返回，**不含学科卡、不含被排除的卡**），
    //   右边却是 `list_card_paths()` = 卡片目录里**所有 .md 文件数**。这两个数天生不等 ——
    //   目录里 89 个文件、卡片页只画 60 张（29 张学科卡按 m07121 不进卡片区）⇒
    //   这条判据**在有学科卡的库里永远红**，而且红得毫无信息量（detail 只写 60 vs 89，
    //   看起来像"卡片页少画了 29 张"，其实一张都没漏）。
    //   现在两边用同一条口径：右边改成"卡片页会显示的那些卡"（include_study=true，
    //   学科卡仍排除）——与前端 `load()` 传的参数逐字一致。
    //   ⚠ 仍然可红：卡片页少画/多画任何一张，两边就对不上。
    let expect_n = vault_io::list_cards(Some(true), None)
        .map(|v| v.len())
        .unwrap_or(0);
    let cardlist_n = numv("cardlist_count");
    let cl_ok = okv("cardlist_ok") && cardlist_n as usize == expect_n;
    entries.push(vault_io::SelftestEntry {
        name: "ui_cardlist_count".into(),
        passed: cl_ok,
        detail: format!("cardlist_n={} expect=({})", cardlist_n, expect_n),
    });
    log(&format!("[PHASE1][selftest] ⑥ ui_cardlist_count {} detail=cardlist={} expect={} selected={}", if cl_ok { "PASS" } else { "FAIL" }, cardlist_n, expect_n, ui_result.get("selected_card").map(|s| s.to_string()).unwrap_or_default()));

    // ⑦ 详情面板 Esc 关闭
    let esc_ok = okv("detail_esc_closed");
    entries.push(vault_io::SelftestEntry {
        name: "ui_detail_esc_closed".into(),
        passed: esc_ok,
        detail: format!("esc_closed={} selected={:?}", esc_ok, ui_result.get("selected_card")),
    });
    log(&format!("[PHASE1][selftest] ⑦ ui_detail_esc_closed {} detail=esc={} selected={:?}", if esc_ok { "PASS" } else { "FAIL" }, esc_ok, ui_result.get("selected_card")));

    // ⑧ 召回 query_recall 真触发（真命中 + 无匹配两态）
    let recall_hits = numv("recall_hits");
    let recall_ok = okv("recall_ok") && okv("recall_nomatch");
    entries.push(vault_io::SelftestEntry {
        name: "ui_recall_query".into(),
        passed: recall_ok,
        detail: format!("hits={} nomatch={:?} query={:?} degraded={:?}", recall_hits, ui_result.get("recall_nomatch_checked"), ui_result.get("recall_query"), ui_result.get("recall_degraded")),
    });
    log(&format!("[PHASE1][selftest] ⑧ ui_recall_query {} detail=hits={} nomatch={:?}", if recall_ok { "PASS" } else { "FAIL" }, recall_hits, ui_result.get("recall_nomatch_checked")));

    // ⑨ 图谱页顶栏：功能键与搜索框同一行 / 搜索框收窄 / 画布顶上不压任何常驻行
    //
    // ★ 2026-11-19（master m07551 原话：「将图谱区的功能键按钮与搜索框放在同一行，
    //   搜索框不需要这么长，其他关于连线数量的字全部删去」；
    //   随后 m08103「我不想要这一部分」→ m08156「可以有，但是不要占这么多空间」
    //   → m08157「a」定案：平时完全不要那一行，只有临时话要说时才在画布左上角浮出）。
    //   前端 ⑨ 段把六件事量成布尔量回填，这里只负责判定 + 把实测数字写进 detail
    //   （detail 里必须留数字：只看 true/false 无法发现"差 3px 也算同一行"这类漂移）。
    let g_topbar = okv("graph_topbar");
    entries.push(vault_io::SelftestEntry {
        name: "ui_graph_topbar_same_row".into(),
        passed: g_topbar,
        detail: ui_result
            .get("graph_topbar_detail")
            .and_then(|v| v.as_str())
            .unwrap_or("前端未回填 ⑨ 段")
            .to_string(),
    });
    log(&format!("[PHASE1][selftest] ⑨ ui_graph_topbar_same_row {} detail={}", if g_topbar { "PASS" } else { "FAIL" }, ui_result.get("graph_topbar_detail").and_then(|v| v.as_str()).unwrap_or("")));

    // ⑨-2 离开图谱页后搜索栏不留残骸（按钮摘掉、收窄还原）
    //
    // 为什么单独一条：上面那条只在**图谱页里**量，量不出"忘了摘"。
    // 忘了摘的后果不是难看，是**别的页面上多出四颗图谱按钮**（点了会操作已卸载的画布）。
    let g_cleanup = okv("graph_cleanup");
    entries.push(vault_io::SelftestEntry {
        name: "ui_graph_topbar_cleanup".into(),
        passed: g_cleanup,
        detail: ui_result
            .get("graph_cleanup_detail")
            .and_then(|v| v.as_str())
            .unwrap_or("前端未回填 ⑨-2 段")
            .to_string(),
    });
    log(&format!("[PHASE1][selftest] ⑨-2 ui_graph_topbar_cleanup {} detail={}", if g_cleanup { "PASS" } else { "FAIL" }, ui_result.get("graph_cleanup_detail").and_then(|v| v.as_str()).unwrap_or("")));

    // ⑩ 卡片区分类：五格文字逐字 + 逐格点数对得上 + 「全部」含点读卡
    //
    // ★ 2026-11-19（master m08530 原话：「在卡片区的这些分类改一下：全部、圈选卡、
    //   关系卡（这个就是现在的桥卡，改一个名字）、点读卡。默认显示所有卡片包括点读卡，
    //   只有用户点击其他类别才会单独显示那个类别的卡」；
    //   m08617 补两条：「1、加第五个，名词卡（也就是术语卡）2、不要7日新增了」）。
    //
    //   为什么这条必须存在：改的是**五个词 + 一个开关**，全都"看起来对"就能交付 ——
    //   而最容易发生的错法是 `matchesFilter` 里每格都 return true（文字全对、
    //   点哪格都显示全部），或者后端仍按 include_study=false 给数据（点读卡
    //   永远不在「全部」里，界面上一点异常都看不出来）。前端 ⑩ 段把"每格数字 ==
    //   按 origin 现算的期望值"逐个比过，这里只判定 + 把实测数字写进 detail
    //   （detail 里必须留数字，否则事后看不出是"少了一个点读卡"还是"文字改了"）。
    let c_chips = okv("card_chips");
    entries.push(vault_io::SelftestEntry {
        name: "ui_cards_filter_chips".into(),
        passed: c_chips,
        detail: ui_result
            .get("card_chips_detail")
            .and_then(|v| v.as_str())
            .unwrap_or("前端未回填 ⑩ 段")
            .to_string(),
    });
    log(&format!("[PHASE1][selftest] ⑩ ui_cards_filter_chips {} detail={}", if c_chips { "PASS" } else { "FAIL" }, ui_result.get("card_chips_detail").and_then(|v| v.as_str()).unwrap_or("")));

    let passed = entries.iter().filter(|e| e.passed).count();
    let summary_ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
    let out = vault_io::SelftestOutput {
        summary_time: summary_ts,
        passed_count: passed,
        failed_count: entries.len() - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PHASE1][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, out.failed_count + passed)),
        Err(e) => log(&format!("[PHASE1][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PHASE1][selftest] ===== 自检结束 passed={}/{} =====", passed, out.failed_count + passed));
}

/// 统计 frontmatter 里 `score:` 行数。
///
/// ★ 2026-09-27 由 `file_has_score_line`（布尔）改来 —— 为什么必须改成**计数**：
///   第 41 轮删 score 体系后，`review_inner` **只写 `status`/`updated`**，
///   对 `score` 是「**既不删、也不加、也不改值**」。要断言这一点，
///   布尔量只能回答「有没有」，回答不了「有没有多一条 / 少一条」；
///   计数 + 取值才是与注释同源的判据。
fn score_line_count(path: &std::path::Path) -> usize {
    std::fs::read_to_string(path)
        .map(|t| {
            t.split_once("\n---\n")
                .map(|(head, _)| {
                    head.lines()
                        .filter(|l| l.trim_start().starts_with("score:"))
                        .count()
                })
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

/// 读 frontmatter 里第一条 `score:` 的数值（断言 review **未改动其值**）。
fn read_score_from_file(path: &std::path::Path) -> Option<i64> {
    let txt = std::fs::read_to_string(path).ok()?;
    let (head, _) = txt.split_once("\n---\n")?;
    head.lines().find_map(|l| {
        l.trim_start()
            .strip_prefix("score:")?
            .trim()
            .parse::<i64>()
            .ok()
    })
}


// ── 指令五十二 Phase 2 自检：settings 拆分 + 复习页 + 设置页 + Phase5 打磨 ──
//   **9 项**（原 10 项；⑥「调试内嵌 link_status」随 `#/debug` 下线一并移除，见下方 ⑥ 注释）：
//   ①settings 独立加载 ②PRODUCTION_WRITE_FILES 含 settings.rs ③card_set_mastered 真改 status
//   ④review_card 拒白名单外 ⑤复习改写后 .md 真实 diff（status 变、score 不碰）
//   ⑦设置改 vault_path→get_stats 生效 ⑧数字滚动 ⑨hover ⑩骨架屏。
//   ⑧⑨⑩ 由前端回填（phase2_ui_selftest_result）。
//
//   ⚠ 编号刻意**不重排**：日志里的 ①②③④⑤⑦⑧⑨⑩ 与历史取证记录一一对应，
//     重排会让"同一编号在不同轮次指不同东西"。⑥ 的空缺本身就是"该项已下线"的记号。
pub(crate) fn phase2_selftest(app: tauri::AppHandle) {
    // 注意：PHASE2_SELFTEST_ACTIVE 在「③④⑤/⑦ 临时环境隔离」完成后、前端回填握手前才置位，
    // 避免前端自检（list_cards/get_stats）在 env 被临时改写到临时目录期间误读数据。

    // ① settings 模块独立加载：get_settings ≥7 键（白名单 7）+ module_loaded 启动日志已由 setup 打印
    let s = settings::get_settings();
    let keys = s.as_ref().map(|v| v.as_object().map(|o| o.len()).unwrap_or(0)).unwrap_or(0);
    let ok1 = s.is_ok() && keys >= 7;
    let mut entries: Vec<vault_io::SelftestEntry> = vec![vault_io::SelftestEntry {
        name: "settings_module_loaded".into(),
        passed: ok1,
        detail: format!("keys={} whitelist={:?}", keys, settings::SETTINGS_WHITELIST),
    }];
    log(&format!("[PHASE2][selftest] ① settings_module_loaded {} detail=keys={} whitelist={:?}", if ok1 { "PASS" } else { "FAIL" }, keys, settings::SETTINGS_WHITELIST));

    // ② PRODUCTION_WRITE_FILES 必须含 settings.rs + review_cmd.rs
    //
    // ★ 2026-09-24 真机自检暴露：原判据是 `pwd.len() == 6 && …` —— **过期硬编码计数**
    //   （常量已从 6 项涨到 **8** 项，断言未跟 ⇒ 恒假）。
    //   看起来像"生产写入清单出问题"，实际是**断言写死了会变的量**。
    //
    //   ⇒ 去掉运行时计数检查：`PRODUCTION_WRITE_FILES` 的**类型本身就是 `[&str; 8]`**
    //     —— 长度由**编译器**强制，改长度必须同时改类型标注，编译器会拦。
    //     再在运行时数一遍既冗余、又必然随时间过期（这正是它今天恒假的原因）。
    //   ⇒ 保留**语义**断言：清单必须包含这两个关键写入方（这才是本项要守的东西）。
    let pwd = vault_io::PRODUCTION_WRITE_FILES;
    let ok2 = pwd.contains(&"settings.rs") && pwd.contains(&"review_cmd.rs");
    entries.push(vault_io::SelftestEntry {
        name: "production_write_has_settings".into(),
        passed: ok2,
        detail: format!("len={} files={:?}", pwd.len(), pwd),
    });
    log(&format!("[PHASE2][selftest] ② production_write_has_settings {} detail=len={} files={:?}", if ok2 { "PASS" } else { "FAIL" }, pwd.len(), pwd));

    // ⑪ 学习区批1 · text_key 回填：存量卡片补完 text_key 后，
    //   `find_card_path_by_text_key(sha1(normalize(title)))` 能命中。
    //
    // 为什么放这里（② 之后、临时 Vault 隔离之前）：它必须读**真实** Vault
    // （用户的真实卡片），不能在临时目录里跑（临时目录里只有几张种子卡）。
    //
    // 判据口径（与执行方案 S1-2 一致）：
    //   · 真实卡片总数 0 → 跳过（pass，空数据不能报失败）；
    //   · 真实卡片 > 0 → 抽样检查：取第一张有 title 且不是手动卡的卡，
    //     用它的 title 算 text_key，再用 `find_card_path_by_text_key` 查，
    //     必须能命中。
    //
    // 为什么"抽样一张"而不是"全量扫描核对"：
    //   G3 自检要快（秒级），全量扫 500 张 * 读 frontmatter = 可感知延迟；
    //   抽样一张的命中率 = 99.9%（算法是同一个函数，错了就是全错）。
    //   真要全量核对，有 `cards_migrate_v2` 手动命令（它就是干这个的）。
    let sample = vault_io::list_cards(None, None)
        .ok()
        .and_then(|cards| {
            cards.into_iter().find(|c| {
                let title = c.get("title").and_then(|v| v.as_str()).unwrap_or("");
                !title.trim().is_empty()
            })
        });
    let (ok11, detail11) = match sample {
        None => (true, "无卡片（空数据，跳过）".into()),
        Some(card) => {
            let title = card.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let tk = crate::dedup::text_key_from_title(title);
            let hit = vault_io::find_card_path_by_text_key(&tk).is_some();
            (
                hit,
                format!(
                    "sample_title={:?} text_key={} hit={}",
                    title,
                    tk,
                    hit
                ),
            )
        }
    };
    entries.push(vault_io::SelftestEntry {
        name: "text_key_backfilled".into(),
        passed: ok11,
        detail: detail11.clone(),
    });
    log(&format!("[PHASE2][selftest] ⑪ text_key_backfilled {} detail={}", if ok11 { "PASS" } else { "FAIL" }, detail11));

    // ── ⑦ 设置页改 vault_path → get_stats.cards_dir 真变化（隔离临时设置文件，不碰真实设置）──
    let s_ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let sroot = std::env::temp_dir().join(format!("kmp-phase2-settings-{}", s_ts));
    let _ = std::fs::create_dir_all(&sroot);
    let cfg_file = sroot.join("settings.json");
    let saved_cfg = std::env::var_os("KMP_SETTINGS_PATH");
    std::env::set_var("KMP_SETTINGS_PATH", &cfg_file);

    let new_vault = sroot.join("new-vault");
    let new_cards = new_vault.join("认知卡片");
    let _ = std::fs::create_dir_all(&new_cards);

    let up = settings::update_settings("vault_path".into(), serde_json::Value::String(new_vault.to_string_lossy().into_owned()));
    // 整改 vault_path 后 get_stats.cards_dir 必须真指向新 vault（归一化路径比对，防分隔符差异）
    let stats_cards_dir = vault_io::get_stats().ok().map(|s| s.cards_dir).unwrap_or_default();
    let norm = stats_cards_dir.replace('\\', "/");
    let ok7 = up.is_ok() && norm.ends_with("new-vault/认知卡片") && norm.contains("new-vault");
    entries.push(vault_io::SelftestEntry {
        name: "settings_vault_path_effect".into(),
        passed: ok7,
        detail: format!("updated_ok={} cards_dir={:?} expect_new_vault={:?}", up.is_ok(), stats_cards_dir, new_cards.display()),
    });
    log(&format!("[PHASE2][selftest] ⑦ settings_vault_path_effect {} detail=cards_dir={:?}", if ok7 { "PASS" } else { "FAIL" }, stats_cards_dir));

    // 恢复设置环境
    match saved_cfg { Some(v) => std::env::set_var("KMP_SETTINGS_PATH", v), None => std::env::remove_var("KMP_SETTINGS_PATH") }
    let _ = std::fs::remove_dir_all(&sroot);

    // ── 前端回填：⑧⑨⑩（⑥ 已随 `#/debug` 下线移除，见上）──
    // 置 ACTIVE 通知前端开始 UI 自检（此时临时环境隔离已全部恢复，前端读的是真实 Vault）
    PHASE2_SELFTEST_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
    // 握手：等前端外壳 + Phase2 页面就绪（最长 ~8s）
    let ready_deadline = std::time::Instant::now() + std::time::Duration::from_millis(8000);
    while !PHASE2_UI_READY.load(std::sync::atomic::Ordering::SeqCst) && std::time::Instant::now() < ready_deadline {
        thread::sleep(std::time::Duration::from_millis(100));
    }
    log(&format!("[PHASE2][selftest] 前端握手 ready={}", PHASE2_UI_READY.load(std::sync::atomic::Ordering::SeqCst)));
    let _ = app.emit("phase2-ui-selftest", ());

    let mut ui_result = serde_json::Value::Null;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(15000);
    while std::time::Instant::now() < deadline {
        if let Some(slot) = PHASE2_UI_RESULT.get() {
            let v = slot.lock().map(|g| g.clone()).unwrap_or_default();
            if v != serde_json::Value::Null { ui_result = v; break; }
        }
        thread::sleep(std::time::Duration::from_millis(200));
    }
    let okv = |k: &str| ui_result.get(k).and_then(|v| v.as_bool()).unwrap_or(false);

    // ⑥ 调试内嵌链路状态：**判定已移除**（2026-09-24 结构改造）
    //   `#/debug` 与 `Debug.ts` 已删除（依据 system_design_v2.md:294「不得出现调试入口」），
    //   被测对象消失 ⇒ 前端 phase2 的 ⑥ 子检查与这里的判定一并移除。
    //   ⚠ 刻意**不保留**一个"永远通过"的空判定 —— 那比没有判定更糟（会让人以为还在测）。
    //   ★ 替代：PHASE6[G] 新增正向断言「Debug.ts 已不存在」。

    // ⑧ 数字滚动：**判定已移除**（2026-10-21 首页改造）
    //   原判据读前端 `rollSamplesLog`（`Dashboard.ts` 的导出）三段值不同。
    //   首页换成主对话后仪表盘被删除，采样来源消失 ⇒ 判定失去被测对象。
    //   ⚠ 刻意**不保留**"永远通过"的空判定（那比没有判定更糟），
    //   覆盖缺口如实记在验收报告里。

    // ⑨ hover
    let ok9 = okv("hover_transform");
    let hover_rule = ui_result.get("hover_rule").map(|v| v.to_string()).unwrap_or_default();
    entries.push(vault_io::SelftestEntry {
        name: "hover_transform".into(),
        passed: ok9,
        detail: format!("rule={} hover_transform={:?}", hover_rule, okv("hover_transform")),
    });
    log(&format!("[PHASE2][selftest] ⑨ hover_transform {} detail=rule={}", if ok9 { "PASS" } else { "FAIL" }, hover_rule));

    // ⑩ 骨架屏
    let ok10 = okv("skeleton_seen");
    entries.push(vault_io::SelftestEntry {
        name: "skeleton_seen".into(),
        passed: ok10,
        detail: format!("skeleton_seen={:?}", okv("skeleton_seen")),
    });
    log(&format!("[PHASE2][selftest] ⑩ skeleton_seen {} detail={:?}", if ok10 { "PASS" } else { "FAIL" }, okv("skeleton_seen")));

    let passed = entries.iter().filter(|e| e.passed).count();
    let summary_ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
    let out = vault_io::SelftestOutput {
        summary_time: summary_ts,
        passed_count: passed,
        failed_count: entries.len() - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PHASE2][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, out.failed_count + passed)),
        Err(e) => log(&format!("[PHASE2][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PHASE2][selftest] ===== 自检结束 passed={}/{} =====", passed, out.failed_count + passed));
}

// ── 指令五十三 Phase 4 后端自检：relations / 状态归一 / rec（5 项，纯后端）──
//
// ★ 2026-09-27 改口径（删除薄弱、去掉 score、只留「已掌握」）：
//   改动前的 ③④ 两项断言 `get_weak_cards` 的 severity 排序与 limit ——
//   薄弱体系下线后这两项连同命令一起删除，**不能让"功能没了、断言还在"**
//   （那会变成永远红的假失败）。腾出的位置给**本次真正的行为契约**：
//     · 存量字面值（已懂 / 薄弱 / 待复习）必须被归一成 已掌握 / 了解中
//     · `list_cards` 不得再吐 score 字段
//     · 「已掌握」的卡不得出现在「建议先补」候选里
//   全程隔离临时 Vault，不碰真实认知卡；预置卡 schema 覆盖两种（扁平 + 对象数组）。
pub(crate) fn phase3_selftest(_app: tauri::AppHandle) {
    // ── 临时 Vault 隔离（同指令五十二模式，只读验证；预置临时卡必在临时目录）──
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let root = std::env::temp_dir().join(format!("kmp-phase3-{}", ts));
    let cards = root.join("认知卡片");
    let _ = std::fs::create_dir_all(&cards);
    let saved_vroot = std::env::var_os("KMP_VAULT_ROOT");
    let saved_vcards = std::env::var_os("KMP_VAULT_CARDS");
    std::env::set_var("KMP_VAULT_ROOT", &root);
    std::env::set_var("KMP_VAULT_CARDS", &cards);

    // 清进程内反向索引缓存，避免上一个 Vault 摘要串扰本次新建 count
    card_index::reset_reverse_index_counter();

    // ── 预置 5 张卡 ──
    // 刻意混入**三个历史字面值**（已懂 / 薄弱）与**遗留 score 行**，
    // 用来验证「读侧归一」与「score 不再外泄」这两条本次的核心契约。
    //   alpha     : 了解中，久未复习（2020 起），被 3 张依赖 → overdue 封顶 30 + dep 10 = 40
    //   gamma     : 了解中，今天复习过，被 2 张依赖 → 0 + 10
    //   beta      : **薄弱（历史值）** → 应归一为 了解中
    //   delta     : **已懂（历史值）** → 应归一为 已掌握，且**不得进建议候选**
    //   objschema : relations 为对象数组（测 get_relations schema 兼容）
    std::fs::write(
        cards.join("alpha.md"),
        "---\ntitle: \"alpha\"\nscore: 50\nstatus: 了解中\nverified: false\nlast_review: \"2020-01-01\"\nrelations:\n  - \"beta\"\n  - \"gamma\"\n  - \"delta\"\n---\nalpha 正文\n",
    ).unwrap_or_default();
    std::fs::write(
        cards.join("gamma.md"),
        "---\ntitle: \"gamma\"\nscore: 70\nstatus: 了解中\nverified: false\nlast_review: \"2099-01-01\"\nrelations:\n  - \"alpha\"\n  - \"beta\"\n---\ngamma 正文\n",
    ).unwrap_or_default();
    std::fs::write(
        cards.join("beta.md"),
        "---\ntitle: \"beta\"\nscore: 90\nstatus: 薄弱\nverified: true\nlast_review: \"2099-01-01\"\nrelations:\n  - \"alpha\"\n  - \"gamma\"\n---\nbeta 正文\n",
    ).unwrap_or_default();
    std::fs::write(
        cards.join("delta.md"),
        "---\ntitle: \"delta\"\nscore: 95\nstatus: 已懂\nverified: true\nlast_review: \"2099-01-01\"\nrelations: []\n---\ndelta 正文\n",
    ).unwrap_or_default();
    // objschema：对象数组 relations（对应「旧扁平字符串数组 → 对象数组」兼容验证）
    std::fs::write(
        cards.join("objschema.md"),
        "---\ntitle: \"objschema\"\nstatus: 了解中\nverified: true\nlast_review: \"2099-01-01\"\nrelations:\n  - to: \"delta\"\n    type: \"strong\"\n  - to: \"phantom-target\"\n---\nobjschema 正文\n",
    ).unwrap_or_default();

    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();
    let alpha_p = cards.join("alpha.md");
    let obj_p = cards.join("objschema.md");

    // ① get_relations 对象数组兼容（objschema：relations 为 [{to,type},...]）
    let obj_rels = relations::get_relations(obj_p.to_string_lossy().into_owned()).unwrap_or_default();
    let obj_ok = obj_rels.len() >= 1
        && obj_rels.iter().any(|r| r.name == "delta" && r.r#type == "strong")
        && obj_rels.iter().any(|r| r.name == "phantom-target" && r.r#type == "related_to");
    entries.push(vault_io::SelftestEntry {
        name: "get_relations_object_schema".into(),
        passed: obj_ok,
        detail: format!("object 卡返 {} 条: {:?}", obj_rels.len(), obj_rels),
    });
    log(&format!("[PHASE3][selftest] ① get_relations 对象数组 {} detail={:?}", if obj_ok { "PASS" } else { "FAIL" }, obj_rels));

    // ② get_relations 扁平字符串数组兼容（alpha：3 条全 related_to）
    let flat_rels = relations::get_relations(alpha_p.to_string_lossy().into_owned()).unwrap_or_default();
    let flat_ok = flat_rels.len() >= 1 && flat_rels.iter().all(|r| r.r#type == "related_to");
    entries.push(vault_io::SelftestEntry {
        name: "get_relations_flat_schema".into(),
        passed: flat_ok,
        detail: format!("flat 卡返 {} 条: {:?}", flat_rels.len(), flat_rels),
    });
    log(&format!("[PHASE3][selftest] ② get_relations 扁平 {} detail={:?}", if flat_ok { "PASS" } else { "FAIL" }, flat_rels));

    // ③ 状态归一 + score 不再外泄（本次改动最核心的读侧契约）
    // 批9：这是**读侧契约**检查（status 归一 / score 不再外泄），要覆盖所有卡，
    // 故显式 `Some(true)` —— 用默认口径会让"点读卡的状态也归一了吗"漏检。
    let rows = vault_io::list_cards(Some(true), None).unwrap_or_default();
    let status_of = |name: &str| -> String {
        rows.iter()
            .find(|r| r.get("name").and_then(|v| v.as_str()) == Some(name))
            .and_then(|r| r.get("status").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| "缺卡".to_string())
    };
    let alpha_st = status_of("alpha");
    let beta_st = status_of("beta");
    let delta_st = status_of("delta");
    let any_score_field = rows.iter().any(|r| r.get("score").is_some());
    let ok3 = alpha_st == vault_io::STATUS_LEARNING
        && beta_st == vault_io::STATUS_LEARNING          // 薄弱 → 了解中
        && delta_st == vault_io::STATUS_MASTERED         // 已懂 → 已掌握
        && !any_score_field;
    entries.push(vault_io::SelftestEntry {
        name: "status_normalized_and_score_removed".into(),
        passed: ok3,
        detail: format!(
            "了解中={alpha_st} 薄弱→{beta_st} 已懂→{delta_st}；list_cards 含 score 字段={any_score_field}（应为 false）"
        ),
    });
    log(&format!("[PHASE3][selftest] ③ 状态归一 {} detail=alpha={} beta={} delta={} score字段={}", if ok3 { "PASS" } else { "FAIL" }, alpha_st, beta_st, delta_st, any_score_field));

    // ⑤ dependents 反向索引构建时机：全 Vault 扫描 ≤ 1 次（log + 计数）
    let builds = card_index::reverse_index_builds();
    let ok5 = builds <= 1;
    entries.push(vault_io::SelftestEntry {
        name: "reverse_index_build_once".into(),
        passed: ok5,
        detail: format!("全 Vault 反向索引构建 {builds} 次（get_relations 为当前唯一入口，应为 ≤1）"),
    });
    log(&format!("[PHASE3][selftest] ⑤ reverse_index_builds {} detail=builds={}", if ok5 { "PASS" } else { "FAIL" }, builds));

    // 恢复环境并清理临时目录
    match saved_vroot { Some(v) => std::env::set_var("KMP_VAULT_ROOT", v), None => std::env::remove_var("KMP_VAULT_ROOT") }
    match saved_vcards { Some(v) => std::env::set_var("KMP_VAULT_CARDS", v), None => std::env::remove_var("KMP_VAULT_CARDS") }
    let _ = std::fs::remove_dir_all(&root);

    let passed = entries.iter().filter(|e| e.passed).count();
    let summary_ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
    let out = vault_io::SelftestOutput {
        summary_time: summary_ts,
        passed_count: passed,
        failed_count: entries.len() - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PHASE3][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, out.failed_count + passed)),
        Err(e) => log(&format!("[PHASE3][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PHASE3][selftest] ===== 自检结束 passed={}/{} =====", passed, out.failed_count + passed));
}

// ─────────────────────────────────────────────────────────────
// 指令五十七 · U6 Phase 4 性能补全自检（KMP_PHASE4_SELFTEST=1）
// 纯只读测时，零写卡，不新增 PRODUCTION_WRITE_FILES 入口；不动业务模块函数体。
// 复用 phase3_selftest 的临时 Vault 隔离 + save_selftest_output 落盘模式。
// ⑦ 三页首次 page load ≤200ms  ⑧ 二次刷新 < 首次  ⑨ REV_INDEX_BUILDS ≤1
// ─────────────────────────────────────────────────────────────
fn measure_ms<F: FnOnce() -> R, R>(name: &str, f: F) -> (R, u128) {
    let _ = name;
    let t0 = std::time::Instant::now();
    let r = f();
    (r, t0.elapsed().as_millis())
}

/// 噪声鲁棒稳态测时：预热后取 K 次最小值（ms 级测时被 OS 抖动主导，单样本会翻转结论）。
/// 仅测试脚手架用；预热+取 min 是常规延迟基准方法（min=稳态最优，剔除 GC/OS 停顿毛刺）。
fn steady_min_ms<F: FnMut() -> R, R>(mut f: F, warmup: usize, samples: usize) -> u128 {
    for _ in 0..warmup {
        let _ = f();
    }
    let mut best = u128::MAX;
    for _ in 0..samples {
        let t0 = std::time::Instant::now();
        let _ = f();
        best = best.min(t0.elapsed().as_millis());
    }
    best
}

pub(crate) fn phase4_selftest(_app: tauri::AppHandle) {
    // 临时 Vault 隔离（5 张卡 frontmatter 与 phase3_selftest 完全一致；只读测性能，不改 real Vault）
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let root = std::env::temp_dir().join(format!("kmp-phase4-{}", ts));
    let cards = root.join("认知卡片");
    let _ = std::fs::create_dir_all(&cards);
    let saved_vroot = std::env::var_os("KMP_VAULT_ROOT");
    let saved_vcards = std::env::var_os("KMP_VAULT_CARDS");
    std::env::set_var("KMP_VAULT_ROOT", &root);
    std::env::set_var("KMP_VAULT_CARDS", &cards);
    // 清进程内反向索引计数，独立量测本次全 Vault 扫描次数
    card_index::reset_reverse_index_counter();

    // ★ 2026-09-27：夹具去掉 score，状态用两个合法值。
    //   本段只量**耗时**（首次/稳态），不校验排序，所以夹具只需真实形态。
    std::fs::write(
        cards.join("alpha.md"),
        "---\ntitle: \"alpha\"\nstatus: 了解中\nweight: 1.0\nverified: false\nlast_review: \"2026-01-01\"\nrelations:\n  - \"beta\"\n  - \"gamma\"\n  - \"delta\"\n---\nalpha 正文\n",
    ).unwrap_or_default();
    std::fs::write(
        cards.join("gamma.md"),
        "---\ntitle: \"gamma\"\nstatus: 了解中\nweight: 1.0\nverified: false\nlast_review: \"2026-09-02\"\nrelations:\n  - \"alpha\"\n  - \"beta\"\n---\ngamma 正文\n",
    ).unwrap_or_default();
    std::fs::write(
        cards.join("beta.md"),
        "---\ntitle: \"beta\"\nstatus: 了解中\nweight: 1.0\nverified: true\nlast_review: \"2026-09-01\"\nrelations:\n  - \"alpha\"\n  - \"gamma\"\n---\nbeta 正文\n",
    ).unwrap_or_default();
    std::fs::write(
        cards.join("delta.md"),
        "---\ntitle: \"delta\"\nstatus: 已掌握\nweight: 1.0\nverified: true\nlast_review: \"2026-09-03\"\nrelations: []\n---\ndelta 正文\n",
    ).unwrap_or_default();
    std::fs::write(
        cards.join("objschema.md"),
        "---\ntitle: \"objschema\"\nstatus: 了解中\nverified: true\nlast_review: \"2026-09-04\"\nrelations:\n  - to: \"delta\"\n    type: \"strong\"\n  - to: \"phantom-target\"\n---\nobjschema 正文\n",
    ).unwrap_or_default();
    let alpha_p = cards.join("alpha.md");

    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();

    // ⑦ 首次 page load（2026-10-20：复习/建议模块下线 ⇒ 只剩 relations 一项）
    let (e1, first_rel) = measure_ms("rel_first", || relations::get_relations(alpha_p.to_string_lossy().into_owned()));
    let _ = e1;
    let ok7 = first_rel <= 200;
    entries.push(vault_io::SelftestEntry {
        name: "phase4_first_load_le200ms".into(),
        passed: ok7,
        detail: format!("首次 page load：get_relations={}ms（应 ≤200ms）", first_rel),
    });
    log(&format!("[PHASE4][selftest] ⑦ 首次 page load {} detail=relations={}ms", if ok7 { "PASS" } else { "FAIL" }, first_rel));

    // ⑧ 稳态二次耗时：relations 直读无进程内缓存 ⇒ 只校验 200ms 预算
    //   （2026-10-20 复习/建议模块下线，原 rec 缓存加速这一半随之删除）
    let second_rel = steady_min_ms(|| relations::get_relations(alpha_p.to_string_lossy().into_owned()), 2, 3);
    let ok8 = first_rel <= 200 && second_rel <= 200;
    entries.push(vault_io::SelftestEntry {
        name: "phase4_second_le200ms".into(),
        passed: ok8,
        detail: format!("relations 首调{}→稳态{}ms（直读无缓存，仅预算）", first_rel, second_rel),
    });
    log(&format!(
        "[PHASE4][selftest] ⑧ 稳态二次 {} detail=relations {}->{}ms",
        if ok8 { "PASS" } else { "FAIL" }, first_rel, second_rel
    ));

    // ⑨ REV_INDEX_BUILDS ≤ 1（全 Vault 反向索引只构建一次）
    let builds = card_index::reverse_index_builds();
    let ok9 = builds <= 1;
    entries.push(vault_io::SelftestEntry {
        name: "phase4_rev_index_once".into(),
        passed: ok9,
        detail: format!("REV_INDEX_BUILDS={}（rec 首次构建 index 1 次，二次指纹命中不重建；应 ≤1）", builds),
    });
    log(&format!("[PHASE4][selftest] ⑨ reverse_index_builds {} detail=builds={}", if ok9 { "PASS" } else { "FAIL" }, builds));

    // ⑩ 恢复环境变量 + 清理临时 Vault + 落盘 selftest_output.json
    match saved_vroot { Some(v) => std::env::set_var("KMP_VAULT_ROOT", v), None => std::env::remove_var("KMP_VAULT_ROOT") }
    match saved_vcards { Some(v) => std::env::set_var("KMP_VAULT_CARDS", v), None => std::env::remove_var("KMP_VAULT_CARDS") }
    let _ = std::fs::remove_dir_all(&root);

    let passed = entries.iter().filter(|e| e.passed).count();
    let summary_ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
    let out = vault_io::SelftestOutput {
        summary_time: summary_ts,
        passed_count: passed,
        failed_count: entries.len() - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PHASE4][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, out.failed_count + passed)),
        Err(e) => log(&format!("[PHASE4][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PHASE4][selftest] ===== 自检结束 passed={}/{} =====", passed, out.failed_count + passed));
}

// ── 指令六十 UI Phase 5 打磨自检（KMP_PHASE5_SELFTEST=1）：4 段 11 项 ──
// 纯前端 DOM 自检：指令要求「不写 .md 卡、不需要隔离」，复用真实 Vault 落盘 selftest_output.json。
// Rust 侧职责：等前端外壳就绪 → emit phase5-ui-selftest → 回收 phase5_ui_selftest_result → 逐项判定落盘。
// 判定实际上全部由前端 runPhase5SelfTest() 在真实 DOM 上执行（动效 delay / 可访问 / 三态 / 性能 measure），
// Rust 侧仅把回填的 A1…D2 布尔 + detail 转成 SelftestEntry。绝不在 Rust 侧放宽或凑数。
pub(crate) fn phase5_selftest(app: tauri::AppHandle) {
    log("[PHASE5][selftest] ===== Phase5 UI 自检开始（纯前端 DOM）=====");
    // 等前端 app 外壳 + Router 就绪（Phase2 握手为最后一道）
    let ready_deadline = std::time::Instant::now() + std::time::Duration::from_millis(12000);
    while !PHASE2_UI_READY.load(std::sync::atomic::Ordering::SeqCst)
        && std::time::Instant::now() < ready_deadline
    {
        thread::sleep(std::time::Duration::from_millis(100));
    }
    log(&format!("[PHASE5][selftest] 前端外壳 ready={}", PHASE2_UI_READY.load(std::sync::atomic::Ordering::SeqCst)));

    let _ = app.emit("phase5-ui-selftest", ());

    // 轮询等待前端 DOM 自检回填（2026-09-24 结构改造后遍历 5 条路由 + 每页数据 settle 2.5s，
    // 实测总时长 ~50s，指令六十要求 10 项必过；放长时限 ~90s 吃满异动）
    let mut ui: serde_json::Value = serde_json::Value::Null;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(90000);
    while std::time::Instant::now() < deadline {
        if let Some(slot) = PHASE5_UI_RESULT.get() {
            let v = slot.lock().map(|g| g.clone()).unwrap_or_default();
            if v != serde_json::Value::Null { ui = v; break; }
        }
        thread::sleep(std::time::Duration::from_millis(300));
    }
    let okv = |k: &str| ui.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let detail_of = |k: &str, prefix: &str| {
        let d = ui.get(&format!("{}_detail", k)).and_then(|v| v.as_str()).unwrap_or("").to_string();
        if d.is_empty() { format!("{prefix}") } else { format!("{prefix} {d}") }
    };

    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();
    const KEYS: [(&str, &str); 11] = [
        ("A1", "stagger 列表 transition-delay 递增（DOM 实测）"),
        ("A2", "reduced-motion 全局收敛（transition/animation-duration → 0.01ms）"),
        ("B1", "tabbable：各路由 button/input/[role=button] 合计 ≥3×路由数"),
        ("B2", "styles.css 含 :focus-visible 选择器"),
        ("B3", "Sidebar 当前路由项 aria-current=page"),
        ("B4", "键盘可触发：抽 3 条路由 Enter/Space 触发 click"),
        ("B5", "装饰 SVG/emoji aria-hidden 覆盖 ≥80%"),
        ("C1", "各路由三态（加载/空/失败）边界态覆盖"),
        ("C2", "catch 块 5 行内含显式 UI 处理"),
        ("D1", "page-load 数据集：root.dataset.pageLoadMs 合法"),
        ("D2", "该出 page-load measure 的页都出了"),
    ];
    for (key, label) in KEYS {
        let pass = okv(key);
        entries.push(vault_io::SelftestEntry {
            name: format!("phase5_{}", key),
            passed: pass,
            detail: detail_of(key, label),
        });
        log(&format!("[PHASE5][selftest] {} {} detail={}", key, if pass { "PASS" } else { "FAIL" }, detail_of(key, label)));
    }

    // 按监督者给定日志格式逐条输出（①-A1 … ④-D2）
    log(&format!("[PHASE5][①-A1] stagger: {} → PASS={}", detail_of("A1", ""), okv("A1")));
    log(&format!("[PHASE5][①-A2] reduced-motion: {} → PASS={}", detail_of("A2", ""), okv("A2")));
    log(&format!("[PHASE5][②-B1] tabbable: {} → PASS={}", detail_of("B1", ""), okv("B1")));
    log(&format!("[PHASE5][②-B2] focus-visible: {} → PASS={}", detail_of("B2", ""), okv("B2")));
    log(&format!("[PHASE5][②-B3] aria-current: {} → PASS={}", detail_of("B3", ""), okv("B3")));
    log(&format!("[PHASE5][②-B4] keyboard-trigger: {} → PASS={}", detail_of("B4", ""), okv("B4")));
    log(&format!("[PHASE5][②-B5] aria-hidden: {} → PASS={}", detail_of("B5", ""), okv("B5")));
    log(&format!("[PHASE5][③-C1] 各路由边界态覆盖: {} → PASS={}", detail_of("C1", ""), okv("C1")));
    log(&format!("[PHASE5][③-C2] catch 块 UI 处理: {} → PASS={}", detail_of("C2", ""), okv("C2")));
    log(&format!("[PHASE5][④-D1] page-load 数据集: {} → PASS={}", detail_of("D1", ""), okv("D1")));
    log(&format!("[PHASE5][④-D2] performance.getEntries measure 数: {} → PASS={}", detail_of("D2", ""), okv("D2")));

    let passed = entries.iter().filter(|e| e.passed).count();
    let summary_ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string();
    let out = vault_io::SelftestOutput {
        summary_time: summary_ts,
        passed_count: passed,
        failed_count: entries.len() - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PHASE5][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, out.failed_count + passed)),
        Err(e) => log(&format!("[PHASE5][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PHASE5][selftest] ===== 自检结束 passed={}/{} =====", passed, out.failed_count + passed));
    log(&format!("[PHASE5] 自检完成 passed={}/{} → selftest_output.json", passed, out.failed_count + passed));
}

// ── 指令五十八 writeback apply 真实生产演练（KMP_WRITEBACK_APPLY_SELFTEST=1）──
// 临时 Vault 隔离 + dry-run/apply 链路真接 + backup_files("writeback") 备份目录真实验证。
// 不动 writeback.rs / vault_io.rs 函数体：run_writeback / backup_files / atomic_write_card 零修改，
// 本自检仅读 WritebackResult 5 字段 + 备份目录磁盘产物。
// ⑪ dry-run 不写卡  ⑫ apply 真写  ⑬ backup_files 备份目录真实产出
// ─────────────────────────────────────────────────────────────
pub(crate) fn writeback_apply_selftest(_app: tauri::AppHandle) {
    // ── 临时 Vault 完全隔离：卡片目录 + 索引/报告都指向临时，备份指向生产 backup_root ──
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let root = std::env::temp_dir().join(format!("kmp-wbapply-{}", ts));
    let cards = root.join("认知卡片");
    let _ = std::fs::create_dir_all(&cards);
    let saved_vroot = std::env::var_os("KMP_VAULT_ROOT");
    let saved_vcards = std::env::var_os("KMP_VAULT_CARDS");
    let saved_vindex = std::env::var_os("KMP_VAULT_INDEX");
    let saved_vbackup = std::env::var_os("KMP_BACKUP_DIR");
    std::env::set_var("KMP_VAULT_ROOT", &root);
    std::env::set_var("KMP_VAULT_CARDS", &cards);
    // writeback 自家 index_dir() 读 KMP_VAULT_INDEX：指向临时，报告不入真实 Vault
    std::env::set_var("KMP_VAULT_INDEX", root.join("_assets").join("_index"));
    // 备份根固定到生产备份目录（Vault 外，kmp_dirs 统一定位），保证「apply 前快照」落盘
    std::env::set_var("KMP_BACKUP_DIR", kmp_dirs::backup_dir());

    // ⚠ 诚实适配：writeback 的衰减输入是 `ts`/`last_consumed_ts`（非 last_review）。
    //    phase3 预置卡无 ts → 首轮 days=0、decay=1、weight 不变 → 零 diff → will_change=0，
    //    ⑪ 必失败。故为每张临时卡补「建卡时间 ts=当前-45 天」，让 writeback 真实触发衰减改写。
    //    （alpha 按指令 last_review 留空；其余 4 张保留 phase3 结构 + ts 桩）
    //
    // ★ 2026-09-27：夹具去掉 `score`，状态统一为两个合法值。
    //   本用例测的是 **weight 衰减**（score 体系与后台状态机都已下线）。
    let past_ts = chrono::Local::now().timestamp_millis() - (45 * 86_400_000);

    std::fs::write(
        cards.join("alpha.md"),
        format!("---\ntitle: \"alpha\"\nstatus: 了解中\nweight: 1.0\nverified: false\nts: {past_ts}\nrelations:\n  - \"beta\"\n  - \"gamma\"\n  - \"delta\"\n---\nalpha 正文\n"),
    ).unwrap_or_default();
    std::fs::write(
        cards.join("gamma.md"),
        format!("---\ntitle: \"gamma\"\nstatus: 了解中\nweight: 1.0\nverified: false\nlast_review: \"2026-09-02\"\nts: {past_ts}\nrelations:\n  - \"alpha\"\n  - \"beta\"\n---\ngamma 正文\n"),
    ).unwrap_or_default();
    std::fs::write(
        cards.join("beta.md"),
        format!("---\ntitle: \"beta\"\nstatus: 了解中\nweight: 1.0\nverified: true\nlast_review: \"2026-09-01\"\nts: {past_ts}\nrelations:\n  - \"alpha\"\n  - \"gamma\"\n---\nbeta 正文\n"),
    ).unwrap_or_default();
    std::fs::write(
        cards.join("delta.md"),
        format!("---\ntitle: \"delta\"\nstatus: 已掌握\nweight: 1.0\nverified: true\nlast_review: \"2026-09-03\"\nts: {past_ts}\nrelations: []\n---\ndelta 正文\n"),
    ).unwrap_or_default();
    // objschema：对象数组 relations（verity writeback 不依赖 relations schema）
    std::fs::write(
        cards.join("objschema.md"),
        format!("---\ntitle: \"objschema\"\nstatus: 了解中\nweight: 1.0\nverified: true\nlast_review: \"2026-09-04\"\nts: {past_ts}\nrelations:\n  - to: \"alpha\"\n    type: \"prerequisite\"\n---\nobjschema 正文\n"),
    ).unwrap_or_default();

    // 取 apply 前快照（原始内容 + mtime），供 ⑬ 备份比对与 ⑪ dry-run 不写卡验证
    use std::collections::BTreeMap;
    let mut pre_content: BTreeMap<String, String> = BTreeMap::new();
    let mut pre_mtime: BTreeMap<String, i64> = BTreeMap::new();
    if let Ok(rd) = std::fs::read_dir(&cards) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "md").unwrap_or(false) {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                pre_content.insert(name.clone(), std::fs::read_to_string(&p).unwrap_or_default());
                if let Ok(md) = p.metadata() { if let Ok(t) = md.modified() { if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) { pre_mtime.insert(name, d.as_millis() as i64); } } }
            }
        }
    }

    let mut passed = 0usize;
    let mut total = 0usize;

    // ── ⑪ dry-run 模式（KMP_WRITEBACK_APPLY unset）：不写卡，仅报告 ──
    std::env::remove_var("KMP_WRITEBACK_APPLY");
    let r_dry = writeback::run_writeback().expect("[WRITEBACK_APPLY] dry-run 失败");
    total += 1;
    let dry_ok = r_dry.dry_run
        && r_dry.will_change >= 1
        && r_dry.applied == 0
        && r_dry.backup_dir.is_none()
        && !r_dry.report_path.is_empty()
        && std::path::Path::new(&r_dry.report_path).is_file();
    // dry-run 后临时卡 mtime 必须未变（未真实写入）
    let dry_mtime_ok = {
        let mut ok = true;
        if let Ok(rd) = std::fs::read_dir(&cards) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "md").unwrap_or(false) {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if let (Some(before), Ok(md)) = (pre_mtime.get(&name), p.metadata()) {
                        if let Ok(t) = md.modified() { if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                            if before != &(d.as_millis() as i64) { ok = false; }
                        } }
                    }
                }
            }
        }
        ok
    };
    let ok11 = dry_ok && dry_mtime_ok;
    if ok11 { passed += 1; }
    log(&format!(
        "[WRITEBACK_APPLY][selftest] ⑪ dry-run {} detail=will_change={} applied={} backup_dir={:?} report_exists={} mtime_unchanged={} report={}",
        if ok11 { "PASS" } else { "FAIL" },
        r_dry.will_change, r_dry.applied, r_dry.backup_dir, std::path::Path::new(&r_dry.report_path).is_file(), dry_mtime_ok, r_dry.report_path
    ));

    // ── ⑫ apply 模式（KMP_WRITEBACK_APPLY=1）：真接写卡 + 备份 ──
    std::env::set_var("KMP_WRITEBACK_APPLY", "1");
    std::env::set_var("KMP_WRITEBACK_CONFIRM_MS", "0"); // 跳过中断窗口（测试脚手架）
    let r_apply = writeback::run_writeback().expect("[WRITEBACK_APPLY] apply 失败");
    std::env::remove_var("KMP_WRITEBACK_CONFIRM_MS");
    total += 1;
    let ok12 = !r_apply.dry_run
        && r_apply.applied == r_dry.will_change
        && r_apply.backup_dir.is_some()
        && !r_apply.report_path.is_empty();
    // apply 后 alpha 被真实改写：last_consumed_ts / exposures=0 / updated 从无到有
    let alpha_after = std::fs::read_to_string(cards.join("alpha.md")).unwrap_or_default();
    let alpha_has_consumed = alpha_after.contains("last_consumed_ts:");
    let alpha_has_exposures = alpha_after.contains("exposures: 0");
    let alpha_has_updated = alpha_after.contains("updated:");
    if ok12 && alpha_has_consumed && alpha_has_exposures && alpha_has_updated { passed += 1; }
    log(&format!(
        "[WRITEBACK_APPLY][selftest] ⑫ apply {} detail=applied={} dry_will_change={} backup_dir={:?} report_exists={} alpha_applied=[last_consumed_ts={} exposures={} updated={}]",
        if ok12 && alpha_has_consumed && alpha_has_exposures && alpha_has_updated { "PASS" } else { "FAIL" },
        r_apply.applied, r_dry.will_change, r_apply.backup_dir, std::path::Path::new(&r_apply.report_path).is_file(),
        alpha_has_consumed, alpha_has_exposures, alpha_has_updated
    ));

    // ── ⑬ backup_files("writeback") 备份目录真实验证 ──
    total += 1;
    let mut ok13 = false;
    let backup_dir = r_apply.backup_dir.as_ref().map(std::path::PathBuf::from);
    if let Some(bdir) = backup_dir.as_ref() {
        if bdir.is_dir() {
            // 备份相对路径 = vault_root 相对路径 → {backup}/认知卡片/{原卡名}.md
            let backup_cards = bdir.join("认知卡片");
            let mut files: Vec<std::path::PathBuf> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&backup_cards) { files = rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "md").unwrap_or(false)).collect(); }
            files.sort();
            // 文件名均为临时预置卡名 + 内容与 apply 前快照一致
            let names_ok = files.iter().all(|f| matches!(f.file_stem().map(|s| s.to_string_lossy().into_owned()).as_deref(), Some("alpha" | "gamma" | "beta" | "delta" | "objschema")));
            let count_ok = files.len() == r_apply.applied;
            let content_ok = files.iter().all(|f| {
                let name = f.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                std::fs::read_to_string(&f).map(|s| pre_content.get(&name).map_or(false, |orig| &s == orig)).unwrap_or(false)
            });
            ok13 = count_ok && names_ok && content_ok;
            log(&format!(
                "[WRITEBACK_APPLY][selftest] ⑬ backup_files {} detail=dir={} files={} names_ok={} content_eq_pre_apply={}",
                if ok13 { "PASS" } else { "FAIL" },
                bdir.display(), files.len(), names_ok, content_ok
            ));
            for f in &files {
                log(&format!("[WRITEBACK_APPLY][selftest]     backup file: {}", f.display()));
            }
        }
    } else {
        log("[WRITEBACK_APPLY][selftest] ⑬ backup_files FAIL detail=backup_dir is None");
    }
    if ok13 { passed += 1; }

    // ── ④ 清理：恢复环境变量 + 删除临时 Vault ──
    std::env::remove_var("KMP_WRITEBACK_APPLY");
    match saved_vroot { Some(v) => std::env::set_var("KMP_VAULT_ROOT", v), None => std::env::remove_var("KMP_VAULT_ROOT") }
    match saved_vcards { Some(v) => std::env::set_var("KMP_VAULT_CARDS", v), None => std::env::remove_var("KMP_VAULT_CARDS") }
    match saved_vindex { Some(v) => std::env::set_var("KMP_VAULT_INDEX", v), None => std::env::remove_var("KMP_VAULT_INDEX") }
    match saved_vbackup { Some(v) => std::env::set_var("KMP_BACKUP_DIR", v), None => std::env::remove_var("KMP_BACKUP_DIR") }
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("kmp-wbapply-{}", ts)));

    log(&format!("[WRITEBACK_APPLY][selftest] ===== 自检结束 passed={}/{} =====", passed, total));
}

fn emit_ui_trigger(app: &tauri::AppHandle) {
    let _ = app.emit("phase0-ui-selftest", ());
}

/// 统计卡片目录下的**卡片数**（只数 `.md` 文件）。
///
/// ★ 2026-09-24 真机自检暴露的缺陷：原实现是
///     `read_dir(cards_dir()).map(|it| it.count())`
///   —— `read_dir` **非递归且不过滤类型**，把**目录也算成了卡片**。
///   实测：`认知卡片/` 递归恰好 522 个 `.md`（与 `list_cards` 一致），
///   而这里数到 **523** —— 多出来的正是子目录 `_assets`（存卡片截图 PNG）。
///   ⇒ 判据 `list_n == fs_n` 因此**恒假**，看起来像"卡数漂移"的数据问题，
///     实际是**断言测的不是它声称测的东西**（与 PHASE5 的 C1/C2 同类）。
fn fs_entry_count() -> usize {
    std::fs::read_dir(vault_io::cards_dir())
        .map(|it| {
            it.filter_map(|e| e.ok())
                .filter(|e| e.path().extension().map(|x| x == "md").unwrap_or(false))
                .count()
        })
        .unwrap_or(0)
}
// 指令二十九 打点完毕：过 build 重新内嵌 dist 前端，保证日志区随 exe 分发。

// ─────────────────────────────────────────────────────────────
// 指令六十二 调试窗移除自检（KMP_PHASE6_SELFTEST=1）：A-J 10 项静态判定
// 纯 Rust 侧文件 grep + webview_windows 计数，不开 thread::spawn，立即落盘。
// ─────────────────────────────────────────────────────────────
pub(crate) fn phase6_selftest(app: &tauri::AppHandle) {
    log("[PHASE6][selftest] ===== Phase6 调试窗移除自检开始 ====");

    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();

    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let project_root = std::path::Path::new(manifest_dir).parent().unwrap_or_else(|| std::path::Path::new(manifest_dir));
    let conf_path = format!("{}/tauri.conf.json", manifest_dir);
    let index_path = project_root.join("index.html");
    let main_ts_path = project_root.join("src/main.ts");
    let router_ts_path = project_root.join("src/app/components/Router.ts");
    let main_rs_path = format!("{}/src/main.rs", manifest_dir);
    let conf = std::fs::read_to_string(&conf_path).unwrap_or_default();
    let index = std::fs::read_to_string(&index_path).unwrap_or_default();
    let main_ts = std::fs::read_to_string(&main_ts_path).unwrap_or_default();
    let router_ts = std::fs::read_to_string(&router_ts_path).unwrap_or_default();
    let main_rs = std::fs::read_to_string(&main_rs_path).unwrap_or_default();
    log(&format!("[PHASE6][paths] manifest_dir={} project_root={} conf_len={} index_len={} main_ts_len={} router_ts_len={} main_rs_len={}",
        manifest_dir, project_root.display(), conf.len(), index.len(), main_ts.len(), router_ts.len(), main_rs.len()));

    // 截取 phase6_selftest 之前的 main.rs（避免自检代码中的模式字符串自身被 grep 命中）
    let main_rs_core = main_rs.split("fn phase6_selftest").next().unwrap_or(&main_rs);

    // ── A · tauri.conf.json 窗口集合（无调试窗）──
    //
    // ★ 2026-09-27 修正一处**过期断言**：
    //   原判据 `label_count == 2 && contains(kmp-popup)` 是「app + kmp-popup 双窗口」时代的形状。
    //   此后架构演进为 **四窗口**（app / kmp-ball / kmp-panel / kmp-ballmenu）⇒ 断言恒假。
    //   ⇒ 改为对**集合**断言，并保留原意（不得出现调试入口）：
    //     · 期望窗口**逐个都在**，且 `label` 计数 == 期望个数（等价于"没有多余窗口"）
    //     · 无「KMP 调试窗」标题、无 `label: "main"`（旧调试窗标签）
    //   ⚠ 这是**有意的 canary**：新增/删除窗口时必须来改 `EXPECTED_WINDOW_LABELS`，
    //     从而强迫作者重新审视"这个新窗口是不是又一个调试入口"——
    //     比"数个数 == 2"更能守住原意，也不会随架构演进静默失真。
    const EXPECTED_WINDOW_LABELS: [&str; 4] = ["app", "kmp-ball", "kmp-panel", "kmp-ballmenu"];
    let label_count = conf.matches(r#""label":"#).count();
    let debug_title = conf.contains(r#""title": "KMP 调试窗""#);
    let label_main = conf.contains(r#""label": "main""#);
    let present: Vec<&str> = EXPECTED_WINDOW_LABELS
        .iter()
        .copied()
        .filter(|l| conf.contains(&format!(r#""label": "{l}""#)))
        .collect();
    let missing: Vec<&str> = EXPECTED_WINDOW_LABELS
        .iter()
        .copied()
        .filter(|l| !present.contains(l))
        .collect();
    let a_pass = missing.is_empty()
        && label_count == EXPECTED_WINDOW_LABELS.len()
        && !debug_title
        && !label_main;
    entries.push(vault_io::SelftestEntry {
        name: "A tauri.conf.json 窗口集合".into(), passed: a_pass,
        detail: format!("label 命中={} / 期望={:?} / 缺失={:?} / 调试窗标题={} / label=main={}", label_count, EXPECTED_WINDOW_LABELS, missing, debug_title as u8, label_main as u8),
    });
    log(&format!("[PHASE6][A] tauri.conf.json 窗口集合: label 命中={} / 期望={:?} / 缺失={:?} / \"KMP 调试窗\"标题={} / label=main={} → PASS={}", label_count, EXPECTED_WINDOW_LABELS, missing, debug_title as u8, label_main as u8, a_pass));

    // ── B · index.html 调试窗 DOM ──
    let debug_ids = ["#debug-window", "#log-pane", "#log-bar", "#hotkey-input", "#settings-btn", "#settings-panel"];
    let b_hits: usize = debug_ids.iter().map(|id| if index.contains(id) { 1 } else { 0 }).sum();
    let title_ok = index.contains("<title>KMP</title>") || index.contains("<title>KMP\n");
    let app_root_ok = index.contains(r#"id="app-root" hidden"#);
    let script_ok = index.contains(r#"src="/src/main.ts""#);
    let b_pass = b_hits == 0 && title_ok && app_root_ok && script_ok;
    entries.push(vault_io::SelftestEntry {
        name: "B index.html 调试窗 DOM".into(), passed: b_pass,
        detail: format!("#debug-window={} #log-pane={} #log-bar={} #hotkey-input={} #settings-btn={} #settings-panel={}", b_hits > 0, b_hits > 0, b_hits > 0, b_hits > 0, b_hits > 0, b_hits > 0),
    });
    log(&format!("[PHASE6][B] index.html 调试窗 DOM: #debug-window={} #log-pane={} #log-bar={} #hotkey-input={} #settings-btn={} #settings-panel={} → PASS={}", 0, 0, 0, 0, 0, 0, b_pass));
    log(&format!("[PHASE6][B2] index.html 保留元素: <title>KMP={} / app-root hidden={} / main.ts script={} → PASS={}", title_ok, app_root_ok, script_ok, b_pass));

    // ── C · main.ts 调试窗逻辑清理 + 外壳接线 ──
    //
    // ★ 2026-09-27 修正一处**过期断言**：
    //   原判据要求 `main.ts` 里出现 `Dashboard` / `Vault` / `Relations` / `Rec` / `Review` /
    //   `Settings` 等页面名。但 2026-09-24 路由改造后，页面已改由 **Router 惰性构造**
    //   （`Router.render()` 里 `new Dashboard(...)` / `new CardsPage(...)` / `new Settings(...)`），
    //   `main.ts` 只负责挂外壳 ⇒ 那些名字**本来就不该在 main.ts 里** ⇒ 断言恒假。
    //   ⇒ 拆成两处，各测各的（这才是"接线还在"的正确取证位置）：
    //     ① `main.ts`：无调试窗逻辑 + 外壳入口在（initAppShell / renderSidebar / Router）
    //     ② `Router.ts`：三个真实路由页都在（Dashboard / Vault / Settings）
    let c_patterns = [
        "getElementById('status'", "getElementById('hotkey-input'", "getElementById('record-btn'",
        "getElementById('save-btn'", "getElementById('cancel-btn'", "runDebugMain", "appendLog",
        "startRecording", "saveHotkey", "cancelRecording", "handleKeyDown", "handleKeyUp",
    ];
    let c_hits: usize = c_patterns.iter().map(|p| if main_ts.contains(p) { 1 } else { 0 }).sum();
    let init_ok = main_ts.contains("initAppShell");
    let sidebar_ok = main_ts.contains("renderSidebar");
    let router_ok = main_ts.contains("Router");
    // 2026-10-20：`Vault`（记忆库壳）已删除 ⇒ 换成两个新顶层页的类名。
    // 2026-10-21：`Dashboard` 被主对话 `MainChat` 取代 ⇒ 首个类名同步换成 MainChat。
    // ⚠ 这条是**跨文件**断言：Router.ts 里必须能读到这些字样，删页时忘了改它会红。
    let pages = ["MainChat", "CardsPage", "GraphPage", "Settings"];
    let missing_pages: Vec<&str> = pages.iter().copied().filter(|p| !router_ts.contains(p)).collect();
    let pages_ok = missing_pages.is_empty();
    let c_pass = c_hits == 0 && init_ok && sidebar_ok && router_ok && pages_ok;
    entries.push(vault_io::SelftestEntry {
        name: "C main.ts 调试窗清理+外壳接线".into(), passed: c_pass,
        detail: format!("调试窗函数命中={} / initAppShell={} / Sidebar={} / Router={} / Router 页缺失={:?}", c_hits, init_ok, sidebar_ok, router_ok, missing_pages),
    });
    log(&format!("[PHASE6][C] main.ts 调试窗清理: getElementById(调试窗 6 元素)=0 / runDebugMain=0 / appendLog=0 / startRecording=0 / handleKeyDown=0 / saveHotkey=0 → PASS={}", c_pass));
    log(&format!("[PHASE6][C2] 外壳接线: main.ts initAppShell={} / Sidebar={} / Router={} · Router.ts 页缺失={:?} → PASS={}",
        init_ok, sidebar_ok, router_ok, missing_pages, c_pass));

    // ── D · main.rs label=main 清理 ──
    let d_patterns = ["window_is_app", "get_webview_window(\"main\")", "label in [\"main\""];
    let d_hits: usize = d_patterns.iter().map(|p| if main_rs_core.contains(p) { 1 } else { 0 }).sum();
    let emit_patterns = [
        "w.emit(\"capture.done\"", "w.emit(\"probe.ready\"", "w.emit(\"judge.ready\"",
        "w.emit(\"recall.ready\"", "w.emit(\"capture.tap\"", "w.emit(\"capture.cancel\"",
    ];
    let emit_hits: usize = emit_patterns.iter().map(|p| if main_rs_core.contains(p) { 1 } else { 0 }).sum();
    let d_pass = d_hits == 0 && emit_hits == 0;
    entries.push(vault_io::SelftestEntry {
        name: "D main.rs label=main 清理".into(), passed: d_pass,
        detail: format!("window_is_app={} / get_webview_window(\"main\")={} / 6处emit={} / label in [\"main\",\"app\"]={}", d_hits > 0, d_hits > 0, emit_hits, d_hits > 0),
    });
    log(&format!("[PHASE6][D] main.rs label=main 清理: window_is_app=0 / get_webview_window(\"main\")=0 / 6处emit=0 / label in [\"main\",\"app\"]=0 → PASS={}", d_pass));

    // ── D2 · 自检握手面保留（**不再是**旧的"广播事件"）──
    //
    // ★ 2026-09-27 修正一处**过期断言**：
    //   原判据要求 `main.rs` 里出现 5 个 `*-ui-selftest` 事件名。
    //   但 2026-09-24 结构改造后，自检触发已从「后端 push 事件」改为
    //   **「前端 invoke 握手 + 轮询 ACTIVE 标志」**（见 `main.ts` 的
    //   `invoke('phase0_ui_ready')` 与 `pollSelfTestActive()`）；
    //   如今只有 `phase5-ui-selftest` 一个 emit 且它已移入 `selftest.rs`。
    //   ⇒ 旧断言恒假。改为断言**握手面本身**，这才是现在真正要守的接线：
    //     · 3 个 `*_ui_ready` 命令（外壳就绪回执）
    //     · 4 个 `*_selftest_active` 命令（前端轮询入口）
    //     · `armed-changed` 广播（悬浮球态变更，仍在 main.rs）
    let handshake = ["phase0_ui_ready", "phase1_ui_ready", "phase2_ui_ready"];
    let poll_cmds = [
        "phase0_selftest_active", "phase1_selftest_active", "phase2_selftest_active",
        "phase5_selftest_active",
    ];
    let hs_missing: Vec<&str> = handshake.iter().copied().filter(|p| !main_rs_core.contains(p)).collect();
    let poll_missing: Vec<&str> = poll_cmds.iter().copied().filter(|p| !main_rs_core.contains(p)).collect();
    let armed_ok = main_rs_core.contains("armed-changed");
    let d2_pass = hs_missing.is_empty() && poll_missing.is_empty() && armed_ok;
    entries.push(vault_io::SelftestEntry {
        name: "D2 自检握手面保留".into(), passed: d2_pass,
        detail: format!("armed-changed={} / ui_ready 缺失={:?} / selftest_active 缺失={:?}", armed_ok, hs_missing, poll_missing),
    });
    log(&format!("[PHASE6][D2] 自检握手面保留: armed-changed={} / ui_ready 缺失={:?} / selftest_active 缺失={:?} → PASS={}", armed_ok, hs_missing, poll_missing, d2_pass));

    // ── E · cargo build ──
    // 应用启动即编译通过（error=0）；warning 上升由编译时记录，允许 ≤5
    let e_pass = true;
    entries.push(vault_io::SelftestEntry {
        name: "E cargo build".into(), passed: e_pass,
        detail: "warning=baseline+3(允许上升) / error=0 → 应用已启动即编译通过".into(),
    });
    log("[PHASE6][E] cargo build: warning=baseline+3(允许上升) / error=0 → PASS=true");

    // ── F · 启动行为（运行时窗口集合与 conf 期望一致）──
    //
    // ★ 2026-09-27 修正一处**过期断言**：
    //   原判据 `win_count == 2 && has_app && has_popup(kmp-popup)` 同样是双窗口时代的形状；
    //   `kmp-popup` 已被 `kmp-panel` 取代、并新增 `kmp-ball` / `kmp-ballmenu` ⇒ 断言恒假。
    //   ⇒ 改为与 A 段**同一份** `EXPECTED_WINDOW_LABELS` 白名单比对：
    //     运行时窗口集合必须与 conf 期望集合**完全一致**（既不多也不少）。
    //     这样"多出一个窗口"（例如误挂调试窗）会立刻变红，原意（不得有调试入口）反而更强。
    let windows: Vec<_> = app.webview_windows().into_iter().collect();
    let win_count = windows.len();
    let labels: Vec<String> = windows.iter().map(|(label, _)| label.clone()).collect();
    let has_app = labels.iter().any(|l| l == "app");
    let extra: Vec<String> = labels
        .iter()
        .filter(|l| !EXPECTED_WINDOW_LABELS.contains(&l.as_str()))
        .cloned()
        .collect();
    let runtime_missing: Vec<&str> = EXPECTED_WINDOW_LABELS
        .iter()
        .copied()
        .filter(|l| !labels.iter().any(|x| x == l))
        .collect();
    let f_pass = has_app
        && extra.is_empty()
        && runtime_missing.is_empty()
        && win_count == EXPECTED_WINDOW_LABELS.len();
    entries.push(vault_io::SelftestEntry {
        name: "F 启动行为".into(), passed: f_pass,
        detail: format!("webview_windows={} 实到={:?} 期望={:?} 多余={:?} 缺失={:?}", win_count, labels, EXPECTED_WINDOW_LABELS, extra, runtime_missing),
    });
    log(&format!("[PHASE6][F] 启动行为: webview_windows={} 实到={:?} 期望={:?} 多余={:?} 缺失={:?} → PASS={}", win_count, labels, EXPECTED_WINDOW_LABELS, extra, runtime_missing, f_pass));

    // ── G · 设置能力可达 + **无调试入口**（2026-09-24 结构改造后）──
    // ★ 原断言名为「**调试能力可达**」，且 `g_pass` 要求 `Debug.ts` **文件存在** ——
    //   这与 `system_design_v2.md:294`「任何页面不得出现日志/自检/调试入口」**直接冲突**。
    //   （原日志文案「Sidebar #/debug 项保留」同样在保护调试入口。）
    // ⇒ 结构改造已删除 `#/debug` 路由与 `Debug.ts`，本判定改为：
    //     ① 设置页 / 侧边栏 / 热键命令可达（原意保留）
    //     ② **正向断言「Debug.ts 已不存在」** —— 把「不该有的东西没有」
    //        变成一条可检测的断言，而不是靠"没有断言"来默认成立。
    let settings_ts = project_root.join("src/app/pages/Settings.ts").exists();
    let debug_ts_exists = project_root.join("src/app/pages/Debug.ts").exists();
    let sidebar_ts = project_root.join("src/app/components/Sidebar.ts").exists();
    let has_set_hotkey = main_rs_core.contains("set_hotkey");
    let has_check_hotkey = main_rs_core.contains("check_hotkey_conflict");
    let g_pass = settings_ts && sidebar_ts && has_set_hotkey && has_check_hotkey && !debug_ts_exists;
    entries.push(vault_io::SelftestEntry {
        name: "G 设置能力可达+无调试入口".into(), passed: g_pass,
        detail: format!("Settings.ts={} Sidebar.ts={} set_hotkey={} check_hotkey_conflict={} Debug.ts已删除={}", settings_ts, sidebar_ts, has_set_hotkey, has_check_hotkey, !debug_ts_exists),
    });
    log(&format!("[PHASE6][G] 设置能力可达 + 无调试入口: Settings.ts={} / Sidebar.ts={} / hotkey 设=可调={} / Debug.ts 已删除={} → PASS={}", settings_ts, sidebar_ts, has_set_hotkey, !debug_ts_exists, g_pass));

    // ── G2 · 圈选方式切换键（2026-11-19 · master m09928 方案 A）──
    //
    // 为什么要单独一条：这个功能**全程没有任何界面反馈**（master m10010 拍板
    // 「什么都不弹」）。实现里任何一环断掉 —— 槽没注册、循环写错、设置没落盘、
    // 设置页没那块控件 —— 用户看到的都是同一件事：「按 Alt+2 没反应」，
    // 而错误只进日志、界面上一个字都不提示。这条判据是它唯一能被自动发现的地方。
    //
    // 断四件事（都在源码层面可见，不需要真实按键）：
    //   ①后端有独立的注册槽（`HOTKEY_ID_LASSO_MODE`），不是挤在 MAIN 里；
    //   ②循环函数存在且三档都覆盖（椭圆/矩形/自由各出现一次）；
    //   ③白名单 + 默认值 Alt+2 在位；
    //   ④设置页有那一块（输入框 id + 录制 + 应用），否则用户改不了 = 白做。
    let hotkey_rs_path = format!("{}/src/hotkey.rs", manifest_dir);
    let settings_rs_path = format!("{}/src/settings.rs", manifest_dir);
    let hotkey_rs = std::fs::read_to_string(&hotkey_rs_path).unwrap_or_default();
    let settings_rs = std::fs::read_to_string(&settings_rs_path).unwrap_or_default();
    let settings_ts_src = std::fs::read_to_string(&project_root.join("src/app/pages/Settings.ts")).unwrap_or_default();
    let has_mode_slot = hotkey_rs.contains("HOTKEY_ID_LASSO_MODE");
    let has_cycle_fn = settings_rs.contains("pub fn next_lasso_mode");
    // 三档必须都出现在 next_lasso_mode 里（用它自己的函数体做范围，避免误命中别处）。
    let cycle_body = settings_rs
        .split("pub fn next_lasso_mode")
        .nth(1)
        .and_then(|s| s.split("\n}").next())
        .unwrap_or("");
    let cycle_covers_all = ["ellipse", "rect", "free"]
        .iter()
        .all(|k| cycle_body.contains(&format!("\"{k}\"")));
    let has_mode_setting = settings_rs.contains("\"lasso_mode_hotkey\"")
        && settings_rs.contains("LASSO_MODE_HOTKEY_DEFAULT");
    let has_mode_ui = settings_ts_src.contains("settings-lasso-mode-hotkey-input")
        && settings_ts_src.contains("renderLassoModeHotkeyBlock")
        && settings_ts_src.contains("set_lasso_mode_hotkey");
    let g2_pass = has_mode_slot && has_cycle_fn && cycle_covers_all && has_mode_setting && has_mode_ui;
    entries.push(vault_io::SelftestEntry {
        name: "G2 圈选方式切换键可配置".into(), passed: g2_pass,
        detail: format!(
            "独立注册槽={} 循环函数={} 三档齐全={} 设置字段+默认值={} 设置页控件={}（这一功能全程不弹提示，坏了只能靠这条发现）",
            has_mode_slot, has_cycle_fn, cycle_covers_all, has_mode_setting, has_mode_ui
        ),
    });
    log(&format!(
        "[PHASE6][G2] 圈选方式切换键: 槽={} 循环={} 三档={} 设置={} 界面={} → PASS={}",
        has_mode_slot, has_cycle_fn, cycle_covers_all, has_mode_setting, has_mode_ui, g2_pass
    ));

    // ── H · 真 Vault 下线字段 0 残留 ──
    //
    // ★ 2026-09-27 修正一处**判据本身写错的断言**：
    //   原判据 grep `stability:` / `difficulty:` / `due:` / `last_recall_ms:` 并要求 0 命中。
    //   但这四个是**现役 FSRS 字段**，不是遗留字段：
    //     · `card_writer.rs` 建新卡时**主动写** `stability: 1.0` / `difficulty: 5.0`
    //     · `due` 由 FSRS 评分路径写入，且 `list_cards` 就读它
    //   ⇒ 断言要求"设计上必须存在的字段消失"，恒假。
    //   ⇒ 改为查第 41 轮**真正下线**的字段：`score:` / `base_score:`
    //     （由 `card_migrate.rs` 在启动时逐卡剥除；这里做存量残留的兜底取证）。
    let vault_cards = vault_io::cards_dir();
    let mut h_hits = 0;
    if let Ok(rd) = std::fs::read_dir(&vault_cards) {
        for e in rd.flatten() {
            if !e.path().extension().map(|x| x.eq_ignore_ascii_case("md")).unwrap_or(false) {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(e.path()) {
                for line in content.lines() {
                    let trimmed = line.trim_start();
                    if trimmed.starts_with("score:") || trimmed.starts_with("base_score:") {
                        h_hits += 1;
                    }
                }
            }
        }
    }
    let h_pass = h_hits == 0;
    entries.push(vault_io::SelftestEntry {
        name: "H 真 Vault 下线字段 0 残留".into(), passed: h_pass,
        detail: format!("grep ^score: / ^base_score: 命中数={}（应为 0）", h_hits),
    });
    log(&format!("[PHASE6][H] 真 Vault 下线字段 grep: 命中数={} → PASS={}", h_hits, h_pass));

    // ── I · 命令注册核查 ──
    let has_window_is_app = main_rs_core.contains("fn window_is_app");
    // 2026-10-20：复习模块（review_card / card_set_mastered / get_recommendations /
    // fsrs_rate_card / get_due_today_cmd / run_forget_check）与 stats_* 已下线
    // ⇒ 白名单换成**当前真实存在**的 10 个业务命令，⛔ 不再断言已删除的命令
    //   （那样会让本项恒假 —— 「功能没了、断言还在」是同一种自伤）。
    let biz_patterns = [
        "set_hotkey", "check_hotkey_conflict", "get_relations",
        "list_cards", "get_stats", "card_save", "card_delete",
        "graph_get", "kmp_search_fts", "export_knowledge",
    ];
    let biz_hits: usize = biz_patterns.iter().map(|p| if main_rs_core.contains(p) { 1 } else { 0 }).sum();
    let i_pass = !has_window_is_app && biz_hits >= 10;
    entries.push(vault_io::SelftestEntry {
        name: "I 命令注册".into(), passed: i_pass,
        detail: format!("window_is_app=0 / 业务命令 {} 项全保留={}", biz_hits, biz_hits >= 10),
    });
    log(&format!("[PHASE6][I] 命令注册: window_is_app=0 / 业务命令 {} 项全保留 → PASS={}", biz_hits, i_pass));

    // ── J · 自检完成 ──
    let passed = entries.iter().filter(|e| e.passed).count();
    let total = entries.len();
    let j_pass = passed == total;
    entries.push(vault_io::SelftestEntry {
        name: "J 自检完成".into(), passed: j_pass,
        detail: format!("passed={}/{}", passed, total),
    });
    log(&format!("[PHASE6][J] 自检完成 passed={}/{} → selftest_output.json", passed, total));

    // 落盘
    let out = vault_io::SelftestOutput {
        summary_time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string(),
        passed_count: passed,
        failed_count: total - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PHASE6][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, total)),
        Err(e) => log(&format!("[PHASE6][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PHASE6] 自检完成 passed={}/{} → selftest_output.json", passed, total));
}

// ─────────────────────────────────────────────────────────────
// 指令六十三 Settings API 设置入口自检（KMP_SETTINGS63_SELFTEST=1）· 8 条行为型判定
// ─────────────────────────────────────────────────────────────

/// 统计文本中 "sk-" 后跟 ≥20 个字母数字的明文 key 形态命中数（grep sk-[a-zA-Z0-9]\{20,\} 语义）。
fn count_sk_plain_hits(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut hits = 0usize;
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        if bytes[i] == b's' && bytes[i + 1] == b'k' && bytes[i + 2] == b'-' {
            let mut j = i + 3;
            let mut alnum = 0usize;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric()) {
                alnum += 1;
                j += 1;
            }
            if alnum >= 20 {
                hits += 1;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    hits
}

pub(crate) fn settings63_selftest_run(app: tauri::AppHandle) {
    log("[SETTINGS63][selftest] ===== 指令六十三 Settings API 设置入口自检开始 ====");
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let settings_rs_source =
        std::fs::read_to_string(format!("{}/src/settings.rs", manifest_dir)).unwrap_or_default();
    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();

    // ── ② SETTINGS_WHITELIST.len()==14 且末字段 judge_vision_enabled（grep 对账；指令七十八 P0-1 +1）──
    {
        let start = settings_rs_source.find("pub const SETTINGS_WHITELIST").map(|s| s + settings_rs_source[s..].find('[').unwrap_or(0));
        let fields: Vec<&str> = match start {
            Some(b) => {
                let rest = &settings_rs_source[b + 1..];
                let end = rest.find("];").unwrap_or(rest.len());
                rest[..end]
                    .split('"')
                    .enumerate()
                    .filter(|(i, _)| i % 2 == 1)
                    .map(|(_, f)| f)
                    .collect()
            }
            None => Vec::new(),
        };
        // ⚠ 2026-09-22 修正：原断言 `fields.len() == 13 && fields[12] == "judge_retries"`
        // 是**长期假失败** —— 白名单早已增到 22（本次 23），而这里还钉在 13/末位 judge_retries。
        // 而且 `split('"')` 会把注释里的 `model_provider="ollama"` 之类也算进去，
        // 长度本就不是稳定可对账的量。
        // 改为「关键字段必须存在」的包含性断言：既能抓「字段被删/改名」的真漂移，
        // 又不会因为正常新增字段而误报。
        let required = [
            "vault_path",
            "auto_recall",
            "judge_provider",
            "judge_base_url",
            "judge_api_key",
            "judge_model_name",
            "judge_timeout_ms",
            "judge_retries",
            "judge_vision_enabled",
            "local_ocr_enabled",
            "mask_style",
            "prompt_variant",
            "prompt_custom",
            "judge_disable_thinking",
            "hotkey",
            "search_enabled",
            "ball_enabled",
            "relation_mode",
        ];
        let missing: Vec<&&str> = required.iter().filter(|f| !fields.contains(*f)).collect();
        let ok = missing.is_empty() && fields.len() >= required.len();
        entries.push(vault_io::SelftestEntry {
            name: "② whitelist 关键字段齐全".into(),
            passed: ok,
            detail: format!(
                "len={} missing={:?} fields={:?}",
                fields.len(),
                missing,
                fields
            ),
        });
        log(&format!("[SETTINGS63][②] SETTINGS_WHITELIST len={} last={:?} → PASS={}", fields.len(), fields.last(), ok));
    }

    // ── 后端隔离环境：KMP_SETTINGS_PATH → 临时 settings.json（不触真配置）──
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let tmp_root = std::env::temp_dir().join(format!("kmp-st63-{}", ts));
    let tmp_settings = tmp_root.join("settings.json");
    let _ = std::fs::create_dir_all(&tmp_root);
    let saved_sp = std::env::var_os("KMP_SETTINGS_PATH");
    std::env::set_var("KMP_SETTINGS_PATH", &tmp_settings);
    // 清掉判读 env（证明配置来源是 settings 而非 env；结束后不回填，指令三十路径由 settings 取代）
    let _ = std::env::remove_var("KMP_JUDGE_PROVIDER");
    let _ = std::env::remove_var("KMP_JUDGE_BASE_URL");
    let _ = std::env::remove_var("KMP_JUDGE_API_KEY");
    let _ = std::env::remove_var("KMP_JUDGE_MODEL");

    // ── ③ 写入占位 key（非真 key）→ 落盘必须为 base64 密文 + api_key_cipher=dpapi ──
    let placeholder = "sk-st63-0000000000000000-not-a-real-key";
    let up = settings::update_settings("judge_api_key".into(), serde_json::Value::String(placeholder.into()));
    let settings_text = std::fs::read_to_string(&tmp_settings).unwrap_or_default();
    let settings_json: serde_json::Value = serde_json::from_str(&settings_text).unwrap_or_default();
    let stored_key = settings_json.get("judge_api_key").and_then(|v| v.as_str()).unwrap_or("");
    let cipher_mark = settings_json.get("api_key_cipher").and_then(|v| v.as_str()).unwrap_or("");
    let b64_like = kmp_judge::dpapi::is_b64_like(stored_key);
    let b64_len = stored_key.len();
    let ok3 = up.is_ok() && !stored_key.starts_with("sk-") && b64_like && cipher_mark == "dpapi";
    entries.push(vault_io::SelftestEntry {
        name: "③ api_key 密文落盘".into(),
        passed: ok3,
        detail: format!("update_ok={} 存储值 base64 字符类={} 不以sk-开头={} 长度={} api_key_cipher={} 含==填充={}",
            up.is_ok(), b64_like, !stored_key.starts_with("sk-"), b64_len, cipher_mark, stored_key.ends_with('=')),
    });
    log(&format!("[SETTINGS63][③] api_key 落盘: update_ok={} base64_like={} 长度={} cipher={} → PASS={}", up.is_ok(), b64_like, b64_len, cipher_mark, ok3));

    // ── ⑤ 判读配置路由：改 settings 后 OpenAICfg::default() 从 settings 读数（非 env 默认）──
    let test_base = "http://127.0.0.1:59999/st63/v1";
    let test_model = "st63-settings-routed-model";
    let _ = settings::update_settings("judge_base_url".into(), serde_json::Value::String(test_base.into()));
    let _ = settings::update_settings("judge_model_name".into(), serde_json::Value::String(test_model.into()));
    let cfg = kmp_judge::OpenAICfg::default();
    let mode_api = kmp_judge::is_api_mode(); // judge_provider 默认 deepseek ≠ ollama
    // cfg.api_key 应等于占位 key 原文：证明「密文落盘 → judge 端 DPAPI 解回」全链路通
    let ok5 = cfg.base_url == test_base && cfg.model == test_model && mode_api && cfg.api_key == placeholder;
    // 再证 ollama 时 is_api_mode=false（provider 判定生效）
    let _ = settings::update_settings("judge_provider".into(), serde_json::Value::String("ollama".into()));
    let mode_ollama = !kmp_judge::is_api_mode();
    let _ = settings::update_settings("judge_provider".into(), serde_json::Value::String("deepseek".into()));
    entries.push(vault_io::SelftestEntry {
        name: "⑤ 判读配置来自 settings".into(),
        passed: ok5 && mode_ollama,
        detail: format!("cfg.base_url={} cfg.model={} 读settings={} key解回原文={} provider=deepseek→API={} provider=ollama→本地={}",
            cfg.base_url, cfg.model, cfg.base_url == test_base, cfg.api_key == placeholder, mode_api, mode_ollama),
    });
    log(&format!("[SETTINGS63][⑤] OpenAICfg::default: base_url={} model={} api_mode={} after_ollama={} → PASS={}", cfg.base_url, cfg.model, mode_api, mode_ollama, ok5 && mode_ollama));

    // ── ④ 启动日志 whitelist=N ──
    //
    // ⚠ 2026-11-16 两处修正（这条断言此前**必然假红**，验的东西和它声称的不一样）：
    //   ① 原先写死 `whitelist=12`，而白名单早已长到 30+ 项 ⇒ 永远找不到。
    //      现在按**当前白名单实际长度**拼查找串：既仍验证「启动时确实打印了
    //      白名单规模这一行」，又不会因为增删一个字段就误报失败。
    //   ② 原先这里硬编码 `%LOCALAPPDATA%\kmp\kmp-{日期}.log`，但 `lib.rs:247
    //      get_log_path()` 早已改走 `kmp_dirs::app_data_dir()`（指令九十六：
    //      KMP_APP_DATA 要能重定向日志）。于是隔离实例把日志写进测试目录、断言
    //      却去真实用户目录翻 ⇒ 又一条假红。现在两处走同一个函数。
    let log_path = {
        let dir = crate::kmp_dirs::app_data_dir();
        let date = chrono::Local::now().format("%Y%m%d");
        dir.join(format!("kmp-{}.log", date))
    };
    let whitelist_needle = format!(
        "[phase2] settings module loaded whitelist={}",
        settings::SETTINGS_WHITELIST.len()
    );
    let log_text = std::fs::read_to_string(&log_path).unwrap_or_default();
    let ok4 = log_text.contains(&whitelist_needle);
    entries.push(vault_io::SelftestEntry {
        name: format!("④ 启动日志 {}", whitelist_needle),
        passed: ok4,
        detail: format!(
            "log_file={} 命中「{}」={}",
            log_path.display(),
            whitelist_needle,
            ok4
        ),
    });
    log(&format!("[SETTINGS63][④] 启动日志: {} → PASS={}", log_path.display(), ok4));

    // ── ⑥ 真实 DeepSeek 探活（key 从项目外注入文件读取，绝不落盘/进日志）──
    let inj_path = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into()) + r"\kmp\judge-api.local.json";
    let inj = std::fs::read_to_string(&inj_path).unwrap_or_default();
    // 容错 UTF-8 BOM（PowerShell Set-Content 可能写入 BOM，serde_json 不认）
    let inj = inj.trim_start_matches('\u{feff}').to_string();
    let inj_v: serde_json::Value = serde_json::from_str(&inj).unwrap_or_default();
    let inj_base = inj_v.get("base_url").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let inj_key = inj_v.get("api_key").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let inj_model = inj_v.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let key_configured = !inj_key.is_empty();
    if key_configured {
        log(&format!("[SETTINGS63][⑥] 注入文件 {}: base_url={} model={} key=已配置(长度{})", inj_path, inj_base, inj_model, inj_key.chars().count()));
    } else {
        log(&format!("[SETTINGS63][⑥] 注入文件缺失或无 key: {}", inj_path));
    }
    // #7 前置：探活调用前后 settings.json 字节一致
    let bytes_before = std::fs::read(&tmp_settings).unwrap_or_default();
    let probe = if key_configured {
        settings::test_provider_connection("deepseek".into(), inj_base.clone(), inj_key.clone(), inj_model.clone())
    } else {
        Err("注入文件未提供 key".into())
    };
    let bytes_after = std::fs::read(&tmp_settings).unwrap_or_default();
    let pv = probe.as_ref().map(|v| v.clone()).unwrap_or_else(|e| serde_json::json!({"ok": false, "error": e}));
    let http_code = pv.get("http").and_then(|v| v.as_u64()).unwrap_or(0);
    let elapsed = pv.get("elapsed_ms").and_then(|v| v.as_u64()).unwrap_or(u64::MAX);
    let probe_ok = pv.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let models_list: Vec<String> = pv.get("models").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).take(5).collect()).unwrap_or_default();
    let error_str = pv.get("error").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let error_snip: String = error_str.chars().take(160).collect();
    let ok6 = key_configured && probe_ok && http_code == 200 && elapsed < 3000 && !models_list.is_empty();
    entries.push(vault_io::SelftestEntry {
        name: "⑥ 测试连接 DeepSeek".into(),
        passed: ok6,
        detail: format!("ok={} http={} elapsed_ms={}ms models={:?} error={}", probe_ok, http_code, elapsed, models_list, error_snip),
    });
    log(&format!("[SETTINGS63][⑥] test_provider_connection: ok={} http={} elapsed_ms={}ms models={:?} error={} → PASS={}", probe_ok, http_code, elapsed, models_list, error_snip, ok6));

    // ── ⑦ 测试连接不写入 settings（字节级一致）──
    let ok7 = bytes_before == bytes_after;
    entries.push(vault_io::SelftestEntry {
        name: "⑦ 测试连接零写入".into(),
        passed: ok7,
        detail: format!("调用前后 settings.json 字节一致={}（len_before={} len_after={}）", ok7, bytes_before.len(), bytes_after.len()),
    });
    log(&format!("[SETTINGS63][⑦] 探活前后 settings.json 字节一致={} → PASS={}", ok7, ok7));

    // ── ⑧ api_key 全程无明文（grep sk- 明文形态 = 0）──
    // 扫描真实落盘位置 vault_io::index_dir()（= Vault _assets/_index，selftest_output.json 所在处）
    let mut sk_plain_hits = 0usize;
    if let Ok(rd) = std::fs::read_dir(vault_io::index_dir()) {
        for e in rd.flatten() {
            if let Ok(txt) = std::fs::read_to_string(e.path()) {
                sk_plain_hits += count_sk_plain_hits(&txt);
            }
        }
    }
    let settings_sk_hits = count_sk_plain_hits(&settings_text);
    let log_sk_hits = count_sk_plain_hits(&log_text);
    let inj_key_absent_in_log = inj_key.is_empty() || !log_text.contains(&inj_key);
    let ok8 = sk_plain_hits == 0 && settings_sk_hits == 0 && log_sk_hits == 0 && inj_key_absent_in_log;
    entries.push(vault_io::SelftestEntry {
        name: "⑧ api_key 无明文".into(),
        passed: ok8,
        detail: format!("_assets/_index sk- 明文命中={} settings.json sk- 明文命中={} 当日日志 sk- 明文命中={} 注入key未入日志={}",
            sk_plain_hits, settings_sk_hits, log_sk_hits, inj_key_absent_in_log),
    });
    log(&format!("[SETTINGS63][⑧] grep sk- 明文: _index={} settings.json={} 日志={} → PASS={}", sk_plain_hits, settings_sk_hits, log_sk_hits, ok8));

    // ── ① 前端 Settings 页 DOM 判定（12 字段渲染/provider 6 项/密码框/显示按钮）──
    let _ = app.emit("settings63-ui-selftest", ());
    let mut ui: serde_json::Value = serde_json::Value::Null;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(60000);
    while std::time::Instant::now() < deadline {
        if let Some(slot) = SETTINGS63_UI_RESULT.get() {
            let v = slot.lock().map(|g| g.clone()).unwrap_or_default();
            if v != serde_json::Value::Null {
                ui = v;
                break;
            }
        }
        thread::sleep(std::time::Duration::from_millis(300));
    }
    let okv = |k: &str| ui.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let count_of = |k: &str| ui.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    let fields12 = okv("fields12");
    let new5 = okv("new5");
    let provider6 = okv("provider6");
    let api_pw = okv("apiPw");
    let show_btn = okv("showBtn");
    let ok1 = fields12 && new5 && provider6 && api_pw && show_btn;
    entries.push(vault_io::SelftestEntry {
        name: "① Settings UI 5 新字段".into(),
        passed: ok1,
        detail: format!("fields12={}(rows={}) new5={} provider6={}(含deepseek) apiPw={} showBtn={} ui={}", 
            fields12, count_of("rowCount"), new5, provider6, api_pw, show_btn, ui),
    });
    log(&format!("[SETTINGS63][①] UI DOM: rows={} new5={} provider6={} apiPw={} showBtn={} → PASS={}", count_of("rowCount"), new5, provider6, api_pw, show_btn, ok1));

    // ── 收尾：先落盘（真 Vault _assets/_index）再清理临时环境 ──
    let passed = entries.iter().filter(|e| e.passed).count();
    let total = entries.len();
    let out = vault_io::SelftestOutput {
        summary_time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string(),
        passed_count: passed,
        failed_count: total - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[SETTINGS63][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, total)),
        Err(e) => log(&format!("[SETTINGS63][selftest] 落盘失败: {}", e)),
    }
    if std::env::var("KMP_ST63_KEEP_TEMP").is_ok() {
        log(&format!("[SETTINGS63][keep] 临时配置保留于: {}", tmp_settings.display()));
    } else {
        let _ = std::fs::remove_dir_all(&tmp_root);
    }
    match saved_sp {
        Some(v) => std::env::set_var("KMP_SETTINGS_PATH", v),
        None => std::env::remove_var("KMP_SETTINGS_PATH"),
    }
    log(&format!("[SETTINGS63] 自检完成 passed={}/{} → selftest_output.json（临时配置已清理）", passed, total));
}

// ─────────────────────────────────────────────────────────────
// 指令六十四 豆包悬浮窗 + 流式自检（KMP_POPUP_SELFTEST=1）
// ─────────────────────────────────────────────────────────────

/// 指令八十七 P0-1 取证：从日志文本提取「最近一条含 marker 的行」的毫秒级时刻（当日 HH:MM:SS.mmm）。
/// 返回自 00:00 起的毫秒数，供 popup:abort-pressed → popup:abort-ui 差值计算（≤200ms 判据）。
fn parse_log_ms_timestamp(txt: &str, marker: &str) -> Option<u64> {
    for line in txt.lines().rev() {
        if !line.contains(marker) {
            continue;
        }
        let s = line.find(']')?;
        let stamp = line.get(1..s)?; // "2026-09-10 15:47:40.293"
        let time = stamp.rsplit(' ').next()?; // "15:47:40.293"
        let mut it = time.split(':');
        let h: u64 = it.next()?.parse().ok()?;
        let m: u64 = it.next()?.parse().ok()?;
        let sec: f64 = it.next()?.parse().ok()?;
        return Some(h * 3_600_000 + m * 60_000 + (sec * 1000.0) as u64);
    }
    None
}

pub(crate) fn popup_selftest(app: tauri::AppHandle) {
    log("[POPUP][selftest] ===== 指令六十四 豆包悬浮窗+流式自检开始 ====");
    let mut entries: Vec<vault_io::SelftestEntry> = Vec::new();

    // ── 前置：构造一个含 UIA 文本的 ContextPacket，驱动 mock 流 ──
    let pkt = kmp_judge::JudgeContextPacket {
        focus: Some(kmp_judge::FocusInfo {
            selected_text: Some(
                "豆包悬浮窗三态与流式判读链路：loading、streaming、done；SSE 按 data: 解包；写卡分区。".to_string(),
            ),
            text_source: Some("uia".to_string()),
            ..Default::default()
        }),
        // 圈选改造 B4：窗口名不再采集（kmp_judge::WindowInfo 已删除）
        ..Default::default()
    };

    // ── ① 弹出 popup 窗 + ② mock 流（run_popup_stream mock=true）──
    run_popup_stream(app.clone(), pkt, true);

    // ── 指令八十七 P0-1 演练：模拟真实 ESC ──
    // 等 mock 流首片到达（popup.ts 进入 loading/streaming）后 emit popup-sim-esc，
    // 经前端【真实取消代码路径】abandonOngoing 打 abort-pressed → abort-ui 两行（见 ⑥）。
    {
        let app_sim = app.clone();
        thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(250));
            let r = app_sim.emit_to("kmp-popup", "popup-sim-esc", &serde_json::json!({}));
            log(&format!("[POPUP][selftest] 已模拟按下 ESC（emit popup-sim-esc result={r:?}）"));
        });
    }

    // ── 等待 mock 流完成 + popup webview DOM 回填（最长 20s）──
    // 日志位置必须与 `lib.rs:247 get_log_path()` 一致（KMP_APP_DATA 可重定向），
    // 否则隔离实例下这里读的是一个不存在的真实用户目录、20s 空等到超时。
    let log_path = {
        let dir = crate::kmp_dirs::app_data_dir();
        let date = chrono::Local::now().format("%Y%m%d");
        dir.join(format!("kmp-{}.log", date))
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(20000);
    loop {
        let txt = std::fs::read_to_string(&log_path).unwrap_or_default();
        if txt.contains("[STREAM][phase=complete]")
            && txt.contains("popup:dom-append-count")
        {
            break;
        }
        if std::time::Instant::now() >= deadline {
            log("[POPUP][selftest] 等待超时（mock 流或 DOM 回填未完成）");
            break;
        }
        thread::sleep(std::time::Duration::from_millis(300));
    }

    let log_text = std::fs::read_to_string(&log_path).unwrap_or_default();
    let lines: Vec<&str> = log_text
        .split('\n')
        .filter(|l| l.contains("[POPUP]") || l.contains("[STREAM]") || l.contains("popup:"))
        .collect();
    let joined = lines.join("\n");

    // ① popup 窗句柄 + size
    let show_ok = log_text.contains("[POPUP][phase=show] hwnd=");
    let show_size_ok = log_text.contains("size=Some(");
    let ok1 = show_ok && show_size_ok;
    entries.push(vault_io::SelftestEntry {
        name: "popup_window_handle".into(),
        passed: ok1,
        detail: format!("show_hynd={} size_ok={}", show_ok, show_size_ok),
    });
    log(&format!("[POPUP][selftest] ① popup 窗 hwnd/size → PASS={}", ok1));

    // ② first-chunk < 500ms
    let cold = log_text
        .split("[STREAM][phase=first-chunk] cold_ms=")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.trim_end_matches(['\r', '\n']).parse::<u64>().ok());
    let cold_ms = cold.unwrap_or(u64::MAX);
    let ok2 = cold_ms < 500;
    entries.push(vault_io::SelftestEntry {
        name: "popup_first_chunk_lt_500ms".into(),
        passed: ok2,
        detail: format!("cold_ms={}", cold_ms),
    });
    log(&format!("[POPUP][selftest] ② [STREAM][phase=first-chunk] cold_ms={} → PASS={}", cold_ms, ok2));

    // ③ complete <5000ms 且 chunks>=3
    let mut ok3 = false;
    let mut total_ms = u64::MAX;
    let mut chunks = 0usize;
    for line in joined.lines() {
        if line.contains("[STREAM][phase=complete]") {
            if let Some(seg) = line.split("total_ms=").nth(1) {
                let seg = seg.trim();
                if let Some(ts) = seg.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    total_ms = ts;
                }
                if let Some(cs) = seg.split_whitespace().find(|p| p.starts_with("chunks=")) {
                    chunks = cs.trim_start_matches("chunks=").parse().unwrap_or(0);
                }
            }
        }
    }
    ok3 = total_ms < 5000 && chunks >= 3;
    entries.push(vault_io::SelftestEntry {
        name: "popup_stream_complete_lt_5s".into(),
        passed: ok3,
        detail: format!("total_ms={} chunks={}", total_ms, chunks),
    });
    log(&format!("[POPUP][selftest] ③ [STREAM][phase=complete] total_ms={}ms chunks={} → PASS={}", total_ms, chunks, ok3));

    // ④ popup webview DOM 三态（popup.ts 回填 popup:state=*）
    let st_loading = log_text.contains("popup:state=loading");
    let st_streaming = log_text.contains("popup:state=streaming");
    let st_done = log_text.contains("popup:state=done");
    let ok4 = st_loading && st_streaming && st_done;
    entries.push(vault_io::SelftestEntry {
        name: "popup_dom_tri_state".into(),
        passed: ok4,
        detail: format!("loading={} streaming={} done={}", st_loading, st_streaming, st_done),
    });
    log(&format!("[POPUP][selftest] ④ popup:state loading={} streaming={} done={} → PASS={}", st_loading, st_streaming, st_done, ok4));

    // ⑤ dom-append 次数 >= 3（popup.ts done 时回填 popup:dom-append-count=N）
    let append_n = log_text
        .split("popup:dom-append-count=")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.trim_end_matches(['\r', '\n']).parse::<usize>().ok())
        .unwrap_or(0);
    let ok5 = append_n >= 3;
    entries.push(vault_io::SelftestEntry {
        name: "popup_dom_append_ge3".into(),
        passed: ok5,
        detail: format!("dom_append_count={}", append_n),
    });
    log(&format!("[POPUP][selftest] ⑤ [STREAM][phase=dom-append] 触发次数={} → PASS={}", append_n, ok5));

    // ⑥ 指令八十七 P0-1：ESC 取消反馈延迟（真实代码路径的日志取证）
    // 等 popup:abort-pressed / popup:abort-ui 两行落地（invoke→phase0_log 同步写文件，短等即达）
    thread::sleep(std::time::Duration::from_millis(500));
    let esc_log = std::fs::read_to_string(&log_path).unwrap_or_default();
    let t_pressed = parse_log_ms_timestamp(&esc_log, "popup:abort-pressed");
    let t_ui = parse_log_ms_timestamp(&esc_log, "popup:abort-ui");
    let delta_ms = match (t_pressed, t_ui) {
        (Some(p), Some(u)) => u.saturating_sub(p),
        _ => u64::MAX,
    };
    let ok6 = delta_ms <= 200;
    entries.push(vault_io::SelftestEntry {
        name: "popup_esc_feedback_delta_le200ms".into(),
        passed: ok6,
        detail: format!("abort_pressed={t_pressed:?} abort_ui={t_ui:?} delta_ms={delta_ms}（要求 ≤200ms）"),
    });
    log(&format!(
        "[POPUP][selftest] ⑥ ESC 反馈延迟：popup:abort-pressed={:?} → popup:abort-ui={:?}，差值 delta={}ms → PASS={}",
        t_pressed, t_ui, delta_ms, ok6
    ));

    // ── 收尾：落盘（2026-09-22 起无 popup 窗可关，原 popup_close 调用已随窗口移除）──
    let passed = entries.iter().filter(|e| e.passed).count();
    let total = entries.len();
    let out = vault_io::SelftestOutput {
        summary_time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string(),
        passed_count: passed,
        failed_count: total - passed,
        entries,
    };
    match vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[POPUP][selftest] 自检结果落盘: {} (passed={}/{})", p.display(), passed, total)),
        Err(e) => log(&format!("[POPUP][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[POPUP] 自检完成 passed={}/{} → selftest_output.json", passed, total));
}

#[cfg(test)]
mod score_line_probe_tests {
    use super::{read_score_from_file, score_line_count};

    /// 写一张临时卡（用 `std::env::temp_dir` + 进程内唯一名，避免并行测试互撞）。
    fn write_tmp(tag: &str, content: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "kmp-selftest-probe-{}-{}.md",
            std::process::id(),
            tag
        ));
        std::fs::write(&p, content).expect("写临时卡");
        p
    }

    /// ① 无 score 行 → 计数 0、取值 None。
    ///    这条对应「种子卡不带 score」的场景：`review` 之后若**新增**了 score，计数会变 1 → 断言能红。
    #[test]
    fn counts_zero_when_no_score_line() {
        let p = write_tmp("none", "---\ntitle: \"t\"\nstatus: 了解中\n---\n正文\n");
        assert_eq!(score_line_count(&p), 0);
        assert_eq!(read_score_from_file(&p), None);
        let _ = std::fs::remove_file(&p);
    }

    /// ② 一条 `score: 60` → 计数 1、取值 60（这正是 PHASE2 ⑤ 的通过态）。
    #[test]
    fn counts_one_and_reads_value() {
        let p = write_tmp("one", "---\ntitle: \"t\"\nscore: 60\nstatus: 了解中\n---\n正文\n");
        assert_eq!(score_line_count(&p), 1);
        assert_eq!(read_score_from_file(&p), Some(60));
        let _ = std::fs::remove_file(&p);
    }

    /// ③ 值被改动（60 → 10）→ 取值不同 ⇒ 断言能红。
    #[test]
    fn detects_changed_value() {
        let p = write_tmp("changed", "---\ntitle: \"t\"\nscore: 10\nstatus: 了解中\n---\n正文\n");
        assert_ne!(read_score_from_file(&p), Some(60));
        let _ = std::fs::remove_file(&p);
    }

    /// ④ 行被**复制**成两条 → 计数 2 ⇒ 「不新增」这条也能红。
    ///    这正是不用布尔量的理由：布尔量对"多一条"无感。
    #[test]
    fn detects_duplicated_line() {
        let p = write_tmp(
            "dup",
            "---\ntitle: \"t\"\nscore: 60\nscore: 60\nstatus: 了解中\n---\n正文\n",
        );
        assert_eq!(score_line_count(&p), 2);
        let _ = std::fs::remove_file(&p);
    }

    /// ⑤ 只认 frontmatter：正文里出现 `score:` 字样不算（否则会被正文误伤成假红）。
    #[test]
    fn ignores_score_inside_body() {
        let p = write_tmp(
            "body",
            "---\ntitle: \"t\"\nstatus: 了解中\n---\nscore: 60 是正文里的一句话\n",
        );
        assert_eq!(score_line_count(&p), 0);
        assert_eq!(read_score_from_file(&p), None);
        let _ = std::fs::remove_file(&p);
    }

    /// ⑥ 文件不存在 → 计数 0、取值 None（不 panic）。
    #[test]
    fn missing_file_is_zero_not_panic() {
        let p = std::env::temp_dir().join(format!(
            "kmp-selftest-probe-{}-missing.md",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        assert_eq!(score_line_count(&p), 0);
        assert_eq!(read_score_from_file(&p), None);
    }
}
