// KMP Probe Client - Rust 侧命名管道客户端（指令六十八：29% → ≥99% 根治）
// 职责升级：
//  - 原职责：有界超时请求上下文（snake_case 契约，独立线程，绝不阻塞 capture.done）。
//  - 指令六十八新增：
//    ① 连接失败有界重试（3 次，退避 200/400/800ms，总耗时 ≤2s，留痕日志）；
//    ② KMP 自拉起 KmpProbe.exe（子进程天然同 SessionId/同完整性级别 → 消除 Error 5 根因），
//       无窗口启动、后台线程、多实例互斥、看门狗崩溃自愈（频率上限防崩溃循环）；
//    ③ 分级降级标注（0:uia / 1:title-process / 2:ocr / 3:minimal）写回 ContextPacket；
//    ④ 成功率计数器 + KMP_PROBE_SELFTEST=1 批量采样统计落盘。

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
// ⚠ 2026-09-30（Android 移植）：`CommandExt::creation_flags` 是 Windows 专有。
#[cfg(windows)]
use std::os::windows::process::CommandExt;

use serde::{Deserialize, Serialize};

use crate::log;

const PIPE_NAME: &str = "\\\\.\\pipe\\kmp-probe";
/// 连接重试次数：首次 + 3 次重试。
const CONNECT_ATTEMPTS: u32 = 4;
/// 重试间隔（每次尝试之间）：总计 ≤200+400+800 = 1.4s。
const RETRY_DELAYS_MS: [u64; 3] = [200, 400, 800];
/// 看门狗探活周期。
const WATCHDOG_INTERVAL_MS: u64 = 3000;
/// 崩溃重启最小间隔（防崩溃循环打满 CPU）。
const RESTART_MIN_INTERVAL_MS: u64 = 10000;
/// self-test 采样次数。
const SELFTEST_SAMPLES: u32 = 200;
/// CREATE_NO_WINDOW：探针进程无窗口启动（约束 2）。仅 Windows 有这个概念。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 让子进程「无窗口」启动：Windows 传 `CREATE_NO_WINDOW`，其它平台是空操作。
///
/// ⚠ 为什么抽成函数而不在调用点写 `#[cfg]`：原写法是
///   `Command::new(&exe).creation_flags(CREATE_NO_WINDOW).stdin(..)` 的**链式调用**，
///   中间那一环没法单独挂属性；抽出来之后调用点仍是一条链，平台差异只在这两个小函数里。
#[cfg(windows)]
fn no_window(c: &mut Command) {
    c.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
fn no_window(_c: &mut Command) {}

// ── 成功率计数器（进程内统计；KMP_PROBE_SELFTEST 触发批量采样取证）──
static CNT_TOTAL: AtomicU64 = AtomicU64::new(0);
static CNT_CONNECT_FAIL: AtomicU64 = AtomicU64::new(0);
static CNT_DEG0: AtomicU64 = AtomicU64::new(0); // uia 完整
static CNT_DEG2: AtomicU64 = AtomicU64::new(0); // OCR
static CNT_DEG3: AtomicU64 = AtomicU64::new(0); // 最低限度
static CNT_PARSE_ERR: AtomicU64 = AtomicU64::new(0);

/// 子进程句柄（看门狗/退出回收用）。
static PROBE_CHILD: Mutex<Option<Child>> = Mutex::new(None);
/// 上次 spawn 时刻（重启动频率上限）。
static LAST_SPAWN: Mutex<Option<Instant>> = Mutex::new(None);
/// 探针是否已就绪（管道存活探测缓存）。
static PROBE_ALIVE: AtomicU64 = AtomicU64::new(0);
/// 自拉起串行锁：整段「探活-定位-拉进程-预热」互斥执行，
/// 根除看门狗线程与 selftest 线程并发双拉（指令六十八自检发现：双拉产生孤儿探针）。
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize)]
pub struct ProbeRequest {
    pub bbox: Option<BBox>,
    pub image_path: Option<String>,
    /// 本地认字开关（圈选改造 B3）。
    ///
    /// `#[serde(default)]` = 缺省 **false**：老版本 Rust 端不带这个字段时，C# 端不得自行 OCR
    /// —— 宁可少跑一次识别，也不要「用户以为关了、其实还在跑」。
    #[serde(default)]
    pub ocr_enabled: bool,
    #[serde(default)]
    pub test_delay_ms: Option<i64>,
}

/// 构造探针请求（**唯一真源**）：开关关闭时强制丢掉 `image_path`。
///
/// 为什么把这条规则收进函数、而不是留在调用点：调用点不止一处（生产 / 自检），
/// 任何一处忘了丢图，都会让「关了认字却还在跑 OCR」变成静默失效。
pub fn build_request(
    bbox: Option<(i32, i32, i32, i32)>,
    image_path: Option<String>,
    ocr_enabled: bool,
) -> ProbeRequest {
    ProbeRequest {
        bbox: bbox.map(|(x, y, w, h)| BBox { x, y, w, h }),
        image_path: if ocr_enabled { image_path } else { None },
        ocr_enabled,
        test_delay_ms: None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextPacket {
    pub bbox: Option<BBox>,
    pub focus: Option<FocusInfo>,
    pub ocr: Option<OcrInfo>,
    pub ts: Option<i64>,
    pub probe_ms: Option<i64>,
    pub error: Option<String>,
    /// 降级级别标注（0:uia / 2:ocr / 3:minimal）。
    ///
    /// ⚠ 圈选改造 B4 删掉了 `1:title-process` 档（窗口/进程已不采集）。
    /// ⚠ 本地认字关闭且没有选中文本时，`3:minimal` 是**正常态**，不是探针故障 ——
    ///   日志里必须同时打 `ocr_enabled`，否则排查会去查探针。
    #[serde(default)]
    pub degradation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusInfo {
    pub name: Option<String>,
    pub automation_id: Option<String>,
    pub control_type: Option<String>,
    pub class_name: Option<String>,
    pub selected_text: Option<String>,
    #[serde(default)]
    pub text_source: Option<String>,
}

// Default 派生只为测试/夹具方便（全部字段是 Option，语义安全）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OcrInfo {
    pub text: Option<String>,
    pub source: Option<String>,
    pub engine: Option<String>,
    pub confidence: Option<f64>,
    #[serde(default)]
    pub upscaled: Option<bool>,
    #[serde(default)]
    pub low_quality: Option<bool>,
    #[serde(default)]
    pub quality: Option<String>,
    #[serde(default)]
    pub before_upscale: Option<String>,
    #[serde(default)]
    pub after_upscale: Option<String>,
}

/// 降级级别标注（0:uia / 2:ocr / 3:minimal）。
///
/// 圈选改造 B4：窗口/进程不再采集 ⇒ `1:title-process` 档整体删除。
/// 现在只有两种情况：拿到选中文本（0）、只拿到本地认字（2）、什么都没有（3）。
pub fn degrade_of(p: &ContextPacket) -> String {
    let has_focus_text = p
        .focus
        .as_ref()
        .and_then(|f| f.selected_text.as_deref())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if has_focus_text {
        return "0:uia".to_string();
    }
    let has_ocr = match &p.ocr {
        Some(o) => {
            let has_text = o.text.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
            has_text && !o.low_quality.unwrap_or(false)
        }
        None => false,
    };
    if has_ocr {
        return "2:ocr".to_string();
    }
    "3:minimal".to_string()
}

fn bump_degrade(deg: &str) {
    match deg {
        "0:uia" => { CNT_DEG0.fetch_add(1, Ordering::Relaxed); }
        "2:ocr" => { CNT_DEG2.fetch_add(1, Ordering::Relaxed); }
        _ => { CNT_DEG3.fetch_add(1, Ordering::Relaxed); }
    }
}

/// 管道存活探测（只测连通性，立即断开；C# 端按 EOF 正常收尾）。
fn pipe_alive() -> bool {
    match std::fs::File::options().read(true).write(true).open(PIPE_NAME) {
        Ok(_) => true,
        Err(_) => false,
    }
}

/// 按 mtime 最新定位探针（环境变量可覆盖），并尝试无窗口拉起。
/// 多实例互斥：先探测管道存活；已有实例则不拉起。
/// 串行锁保护：整段互斥，杜绝看门狗/selftest 并发双拉；拉起后轮询管道就绪（≤3s）再返回。
pub fn spawn_probe_if_needed() -> bool {
    if pipe_alive() {
        PROBE_ALIVE.store(1, Ordering::Relaxed);
        return true;
    }
    // 串行化全段（含定位与 spawn），并发调用者在此排队；
    // 拿到锁后先复查管道（等待期间可能已被别的线程拉起）。
    let _guard = SPAWN_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if pipe_alive() {
        PROBE_ALIVE.store(1, Ordering::Relaxed);
        return true;
    }
    // 频率上限：距上次 spawn 不足 10s 则跳过（防崩溃循环）
    {
        let last = LAST_SPAWN.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(t) = *last {
            if t.elapsed() < Duration::from_millis(RESTART_MIN_INTERVAL_MS) {
                log("[PROBE][spawn] 跳过：距上次拉起不足 10s（频率上限）");
                return false;
            }
        }
    }
    // 子进程若还活着（但管道暂未建）也不重复拉
    {
        let mut guard = PROBE_CHILD.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(child) = guard.as_mut() {
            match child.try_wait() {
                Ok(None) => {
                    log("[PROBE][spawn] 跳过：已有存活子进程且管道未就绪");
                    return false;
                }
                _ => { *guard = None; } // 已退出 → 允许重启
            }
        }
    }
    // ★ 方案一（2026-11-10）：定位耗时单独记一条 —— 本次故障的根因就是"定位"这一环
    //   在安装版里退化成了全盘递归（实测 22.7 万目录 / 111 秒），而它曾经**完全不留痕**：
    //   日志里 4 分钟一条 [PROBE] 都没有，只能靠事后倒推。以后一眼能看出来。
    let t_locate = Instant::now();
    let exe = match crate::kmp_dirs::probe_exe() {
        Some(e) => e,
        None => {
            log(&format!(
                "[PROBE][spawn] 未找到 KmpProbe.exe（定位耗时={}ms，可设 KMP_PROBE_EXE 指定）",
                t_locate.elapsed().as_millis()
            ));
            return false;
        }
    };
    let locate_ms = t_locate.elapsed().as_millis();
    // 无窗口启动（CREATE_NO_WINDOW）+ 不继承 stdio + 独立控制台为零
    let mut cmd = Command::new(&exe);
    no_window(&mut cmd);
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match child {
        Ok(c) => {
            {
                let mut guard = PROBE_CHILD.lock().unwrap_or_else(|p| p.into_inner());
                *guard = Some(c);
            }
            let mut last = LAST_SPAWN.lock().unwrap_or_else(|p| p.into_inner());
            *last = Some(Instant::now());
            log(&format!(
                "[PROBE][spawn] 已拉起探针 exe={} 定位耗时={}ms",
                exe.display(),
                locate_ms
            ));
            // 探针 .NET 冷启动约 1~2s：轮询管道就绪（100ms 步进，上限 3s）。
            // 不在本线程内等满则返回 false，由调用方（看门狗 3s / 请求 4 次重试）兜底。
            let mut waited = 0u32;
            while waited <= 3000 {
                if pipe_alive() {
                    PROBE_ALIVE.store(1, Ordering::Relaxed);
                    log(&format!("[PROBE][spawn] 探针管道就绪 waited={}ms", waited));
                    return true;
                }
                thread::sleep(Duration::from_millis(100));
                waited += 100;
            }
            log("[PROBE][spawn] 探针 3s 内管道未就绪（由重试/看门狗兜底）");
            false
        }
        Err(e) => {
            log(&format!("[PROBE][spawn] 拉起失败: {}", e));
            false
        }
    }
}

/// 看门狗：启动即尝试自拉起（后台线程，不阻塞主线程），随后定期探活；
/// 管道死且子进程退出 → 自动重启（带频率上限）。
/// 由 setup 区调用，常驻后台，绝不影响主线程。
///
/// ⚠ 2026-09-30（Android 移植）：整段是**桌面专有** —— 探针是 Windows 上
///   自拉起的 `KmpProbe.exe`，通道是命名管道 `\\.\pipe\kmp-probe`。
///   非 Windows 上它只会做两件坏事：① 每 3 秒打一条「未找到 KmpProbe.exe」；
///   ② 白唤醒一个后台线程。故非 Windows **不启线程**（签名不变，调用点无需改）。
pub fn start_watchdog() {
    #[cfg(not(windows))]
    {
        log("[PROBE][watchdog] 非 Windows：不启动探针看门狗（无 KmpProbe.exe / 命名管道）");
        return;
    }
    #[cfg(windows)]
    thread::spawn(move || {
        // 首拉：冷启动后尽快建立管道（5s 内首次圈选必须成功）
        spawn_probe_if_needed();
        loop {
            thread::sleep(Duration::from_millis(WATCHDOG_INTERVAL_MS));
            if pipe_alive() {
                continue; // 管道在 → 无需干预（含用户手工实例）
            }
            // 管道不在：若记录的 child 已退出或不存在 → 重启（频率上限内自愈函数判断）
            spawn_probe_if_needed();
        }
    });
}

/// 退出回收：杀子进程、不留孤儿（约束：退出 KMP 后 Get-Process KmpProbe 无残留）。
pub fn terminate_probe() {
    let mut guard = PROBE_CHILD.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(mut child) = guard.take() {
        let _ = child.kill();
        let _ = child.wait();
        log("[PROBE][shutdown] 已回收探针子进程");
    }
}

/// 向 C# 探针异步请求 ContextPacket（独立线程 + 有界，绝不阻塞 capture.done）。
pub fn request_context_async<F>(
    bbox: Option<(i32, i32, i32, i32)>,
    image_path: Option<String>,
    ocr_enabled: bool,
    on_done: F,
)
where
    F: FnOnce(Option<ContextPacket>) + Send + 'static,
{
    thread::spawn(move || {
        let result = request_context(bbox, image_path, ocr_enabled);
        on_done(result);
    });
}

/// 阻塞式请求（仅从专用线程调用）。连接阶段带重试；统计计数器。
fn request_context(
    bbox: Option<(i32, i32, i32, i32)>,
    image_path: Option<String>,
    ocr_enabled: bool,
) -> Option<ContextPacket> {
    CNT_TOTAL.fetch_add(1, Ordering::Relaxed);
    let start = Instant::now();

    let request = build_request(bbox, image_path, ocr_enabled);
    log(&format!(
        "[PROBE][phase=request] bbox={:?} imagePath={:?} ocrEnabled={} testDelayMs={:?}",
        request.bbox, request.image_path, request.ocr_enabled, request.test_delay_ms
    ));

    use std::fs::File;
    use std::io::{BufRead, BufReader, Write};

    // ── 连接（有界重试：首次 + 3 次退避，总 ≤ 2s；每次留痕）──
    let mut file = None;
    for attempt in 0..CONNECT_ATTEMPTS {
        match File::options().read(true).write(true).open(PIPE_NAME) {
            Ok(f) => {
                log(&format!(
                    "[PROBE][phase=connect] 已连接 attempt={} elapsed={}ms",
                    attempt,
                    start.elapsed().as_millis()
                ));
                file = Some(f);
                break;
            }
            Err(e) => {
                log(&format!(
                    "[PROBE][phase=connect] attempt={} 失败/未启动 {:?} elapsed={}ms retry_in={}ms",
                    attempt,
                    e,
                    start.elapsed().as_millis(),
                    if attempt + 1 < CONNECT_ATTEMPTS { RETRY_DELAYS_MS[attempt as usize] } else { 0 }
                ));
                if attempt + 1 < CONNECT_ATTEMPTS {
                    thread::sleep(Duration::from_millis(RETRY_DELAYS_MS[attempt as usize]));
                }
            }
        }
    }
    let Some(mut w) = file else {
        CNT_CONNECT_FAIL.fetch_add(1, Ordering::Relaxed);
        log("[PROBE][phase=connect] 重试耗尽，放弃（静默降级，不弹窗/不阻塞）");
        return None;
    };

    // ── 写请求 ──
    let json = serde_json::to_string(&request).unwrap_or_default();
    let msg = format!("{}\n", json);
    if let Err(e) = w.write_all(msg.as_bytes()) {
        log(&format!("[PROBE][phase=write] 失败 {:?} elapsed={}ms", e, start.elapsed().as_millis()));
        CNT_CONNECT_FAIL.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    if let Err(e) = w.flush() {
        log(&format!("[PROBE][phase=write] flush 失败 {:?} elapsed={}ms", e, start.elapsed().as_millis()));
    }
    log(&format!("[PROBE][phase=write] 已写 {} 字节 elapsed={}ms", msg.len(), start.elapsed().as_millis()));

    // ── 读响应 ──
    // C# 侧有看门狗，设计上 ≤3s 内回包 —— 但**不能依赖对端**。
    // 指令九十四 D1：加 Rust 侧读超时。改动前这里是裸 `read_line`：
    // 若探针进程卡死 / 不回包 / 句柄挂着不关，整条判读链会**永久阻塞**在这一次读上，
    // 用户看到的现象就是「圈选后毫无反应、也没有任何报错」。
    //
    // 命名管道在 std 里没有可用的读超时 API（`File::set_read_timeout` 对管道无效），
    // 故用「读线程 + recv_timeout」：超时后调用方立即返回并走降级。
    // 被放弃的读线程会一直阻塞在 read_line 上，但它随管道句柄关闭/进程退出回收，
    // 且每次圈选最多产生 0~1 个，不构成实质泄漏 —— 用这点代价换掉「永久卡死」是值得的。
    const PROBE_READ_TIMEOUT_MS: u64 = 6000;
    let mut line = String::new();
    let (tx, rx) = std::sync::mpsc::channel::<std::io::Result<(usize, String)>>();
    thread::spawn(move || {
        let mut reader = BufReader::new(w);
        let mut s = String::new();
        let r = reader.read_line(&mut s).map(|n| (n, s));
        let _ = tx.send(r);
    });
    let n = match rx.recv_timeout(Duration::from_millis(PROBE_READ_TIMEOUT_MS)) {
        Ok(Ok((n, s))) => {
            line = s;
            n
        }
        Ok(Err(e)) => {
            log(&format!("[PROBE][phase=read] 读失败 {:?}", e));
            0
        }
        Err(_) => {
            CNT_CONNECT_FAIL.fetch_add(1, Ordering::Relaxed);
            log(&format!(
                "[PROBE][phase=read] ★ 超时 {}ms 未回包 → 判为探针失败并降级（改动前会永久阻塞在此）",
                PROBE_READ_TIMEOUT_MS
            ));
            0
        }
    };

    if n > 0 && !line.trim().is_empty() {
        match serde_json::from_str::<ContextPacket>(&line) {
            Ok(mut packet) => {
                // 指令六十八：降级级别标注
                let deg = degrade_of(&packet);
                packet.degradation = Some(deg.clone());
                bump_degrade(&deg);
                log(&format!(
                    "[PROBE][phase=parse] ok focus={} ocr={} degradation={} bbox={:?} error={:?} elapsed={}ms",
                    packet.focus.is_some(),
                    packet.ocr.is_some(),
                    deg,
                    packet.bbox,
                    packet.error,
                    start.elapsed().as_millis()
                ));
                log(&format!("[PROBE][phase=parse] 载荷: {}", line.trim_end()));
                Some(packet)
            }
            Err(e) => {
                CNT_PARSE_ERR.fetch_add(1, Ordering::Relaxed);
                CNT_CONNECT_FAIL.fetch_add(1, Ordering::Relaxed);
                log(&format!("[PROBE][phase=parse] 解析失败: {} line={}", e, line.trim_end()));
                None
            }
        }
    } else {
        CNT_CONNECT_FAIL.fetch_add(1, Ordering::Relaxed);
        log(&format!(
            "[PROBE][phase=read] 无响应/超时放弃 elapsed={}ms (C# 看门狗应 ≤3s 回复)",
            start.elapsed().as_millis()
        ));
        None
    }
}

/// 统计快照（供自检/日志）。
pub fn stats_snapshot() -> String {
    format!(
        "total={} connect_fail={} parse_err={} deg0(uia)={} deg2(ocr)={} deg3(minimal)={}",
        CNT_TOTAL.load(Ordering::Relaxed),
        CNT_CONNECT_FAIL.load(Ordering::Relaxed),
        CNT_PARSE_ERR.load(Ordering::Relaxed),
        CNT_DEG0.load(Ordering::Relaxed),
        CNT_DEG2.load(Ordering::Relaxed),
        CNT_DEG3.load(Ordering::Relaxed),
    )
}

/// KMP_PROBE_SELFTEST=1：批量采样 200 次并统计（不弹窗、不进 UI；结果落 selftest_output.json）。
pub fn run_probe_selftest() {
    log("[PROBE][selftest] ===== 探针可用率批量采样开始（目标 ≥99%） =====");
    // 先确保探针就绪（自拉起或连已有实例）
    spawn_probe_if_needed();
    let mut entries: Vec<crate::vault_io::SelftestEntry> = Vec::new();
    for i in 0..SELFTEST_SAMPLES {
        // 固定采样选区（左上角小方框），探针做真实 UIA/OCR 采集
        // 自检采样**不带图**：这里验的是探针连通率与 UIA 采集，不是 OCR。
        // ocr_enabled 传 true 只为保持语义不变（没有 image_path 时本来也不会跑 OCR）。
        let r = request_context(Some((20, 20, 120, 40)), None, true);
        if r.is_none() {
            log(&format!("[PROBE][selftest] sample#{} 失败", i));
        }
        thread::sleep(Duration::from_millis(10));
    }
    let total = CNT_TOTAL.load(Ordering::Relaxed);
    let fail = CNT_CONNECT_FAIL.load(Ordering::Relaxed);
    let ok = total.saturating_sub(fail);
    let rate = if total > 0 { ok as f64 * 100.0 / total as f64 } else { 0.0 };
    log(&format!(
        "[PROBE][selftest] 采样完成: 总数={} 成功={} 失败={} 成功率={:.2}% ({})",
        total, ok, fail, rate, stats_snapshot()
    ));
    entries.push(crate::vault_io::SelftestEntry {
        name: "probe_success_rate_200".into(),
        passed: rate >= 99.0,
        detail: format!("total={} ok={} fail={} rate={:.2}% ({})", total, ok, fail, rate, stats_snapshot()),
    });
    let out = crate::vault_io::SelftestOutput {
        summary_time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f").to_string(),
        passed_count: if rate >= 99.0 { 1 } else { 0 },
        failed_count: if rate >= 99.0 { 0 } else { 1 },
        entries,
    };
    match crate::vault_io::save_selftest_output(&out) {
        Ok(p) => log(&format!("[PROBE][selftest] 落盘: {} (rate={:.2}%)", p.display(), rate)),
        Err(e) => log(&format!("[PROBE][selftest] 落盘失败: {}", e)),
    }
    log(&format!("[PROBE][selftest] ===== 完成 rate={:.2}% =====", rate));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B3：开关关闭时必须**连图都不传给探针**（单一真源在 build_request）。
    #[test]
    fn ocr_off_drops_image_from_probe_request() {
        let r = build_request(Some((10, 10, 100, 100)), Some("C:/x.png".into()), false);
        assert!(r.image_path.is_none(), "开关关闭时不得把图传给探针（否则等于还在跑 OCR）");
        assert!(!r.ocr_enabled);
        let js = serde_json::to_string(&r).unwrap();
        assert!(
            js.contains("\"ocr_enabled\":false"),
            "管道契约必须显式带 ocr_enabled=false：{js}"
        );
    }

    /// B3 反向判据：开了就必须保留图 —— 防「开关成了死键」（永远被丢掉也看不出来）。
    #[test]
    fn ocr_on_keeps_image_in_probe_request() {
        let r = build_request(Some((10, 10, 100, 100)), Some("C:/x.png".into()), true);
        assert_eq!(r.image_path.as_deref(), Some("C:/x.png"));
        assert!(r.ocr_enabled);
    }

    fn ocr(text: &str, low_quality: bool) -> OcrInfo {
        OcrInfo {
            text: Some(text.into()),
            source: Some("ocr:win".into()),
            engine: Some("windows_media_ocr".into()),
            confidence: Some(0.9),
            upscaled: None,
            low_quality: Some(low_quality),
            quality: None,
            before_upscale: None,
            after_upscale: None,
        }
    }

    fn focus_wo_text() -> FocusInfo {
        FocusInfo {
            name: Some("网页内容".into()),
            automation_id: None,
            control_type: Some("ControlType.Document".into()),
            class_name: None,
            selected_text: None,
            text_source: None,
        }
    }

    fn pkt(focus: Option<FocusInfo>, ocr: Option<OcrInfo>) -> ContextPacket {
        ContextPacket {
            bbox: None,
            focus,
            ocr,
            ts: None,
            probe_ms: None,
            error: None,
            degradation: None,
        }
    }

    /// UIA 选中文本仍最优先。
    #[test]
    fn degrade_uia_first() {
        let mut f = focus_wo_text();
        f.selected_text = Some("选中的一句话".into());
        f.text_source = Some("uia:selection".into());
        assert_eq!(degrade_of(&pkt(Some(f), Some(ocr("任意 OCR 文本", false)))), "0:uia");
    }

    /// 无 UIA 文本、有 OCR 文本 ⇒ 2:ocr。
    #[test]
    fn degrade_ocr_when_no_uia() {
        assert_eq!(
            degrade_of(&pkt(Some(focus_wo_text()), Some(ocr("注意力机制原理", false)))),
            "2:ocr"
        );
    }

    /// OCR 低质判不可用 ⇒ 直接 3:minimal（**不再有 1:title-process**：窗口已不采集）。
    #[test]
    fn degrade_low_quality_ocr_is_minimal() {
        assert_eq!(
            degrade_of(&pkt(Some(focus_wo_text()), Some(ocr("态 后 残 研", true)))),
            "3:minimal"
        );
    }

    /// 全空 ⇒ 3:minimal。这正是「本地认字关闭且没有选中文本」的正常态。
    #[test]
    fn degrade_minimal_when_nothing() {
        let mut p = pkt(None, None);
        p.error = Some("probe_timeout".into());
        assert_eq!(degrade_of(&p), "3:minimal");
    }

    /// A4：探针契约里不能再出现背景字段（谁把 window / search_context 加回来立刻红）。
    #[test]
    fn probe_contract_has_no_background_fields() {
        let p = pkt(None, None);
        let v = serde_json::to_value(&p).unwrap();
        for bad in ["window", "search_context"] {
            assert!(v.get(bad).is_none(), "探针契约仍暴露背景字段：{bad}");
        }
        // 正向对照：该在的字段得在（防"整份契约被删空"也算绿）
        for must in ["focus", "ocr", "degradation"] {
            assert!(v.get(must).is_some(), "探针契约缺少必需字段：{must}");
        }
    }

    /// A1：探针不得再自己截屏（谁把偷截加回来立刻红）。
    #[test]
    fn probe_never_screenshots() {
        let src = include_str!("../../KmpProbe/Program.cs");
        assert!(
            !src.contains("CopyFromScreen"),
            "探针不得再截屏（框内 / 外扩 120px / 页顶简介三处偷截已下线）"
        );
    }

    /// A5：C# 的认字门控必须排在 OCR 调用**之前**（顺序被挪走时这条会红）。
    #[test]
    fn cs_gate_precedes_ocr_call() {
        let src = include_str!("../../KmpProbe/Program.cs");
        let gate = src.find("if (!ocrEnabled) return \"off\";").expect("C# OcrGate 不见了");
        let call = src
            .find("CaptureOcrBounded(request.ImagePath!, ct)")
            .expect("OCR 调用点不见了");
        assert!(gate < call, "OcrGate 必须排在 CaptureOcrBounded 之前");
    }
}
