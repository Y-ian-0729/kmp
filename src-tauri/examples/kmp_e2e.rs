//! KMP 实机测试模块（cargo build --example kmp_e2e）—— 驱动层 + 证据层 + 三源断言。
//!
//! 设计与可行性分析见 `KMP-实机测试模块-设计方案与可行性分析.md`。
//!
//! 三条硬约束（不可违背）：
//!   1. **零侵入 app** —— 只通过「合成输入」与「只读证据」两条通道交互，
//!      绝不 import app 的 bin 私有模块（`capture.rs` / `main.rs` 都是 bin target）；
//!   2. **圈选 = 长按热键 `Alt+\`` + 画笔画 + 松开**（`hotkey.rs:291-303` 长按语义）；
//!   3. ⚠ 合成输入**占用真实鼠标键盘**，跑之前确认没人在用电脑（文档 §7.1）。
//!
//! 用法：
//! ```text
//! kmp_e2e --list-windows                      只列出可见窗口（安全，不碰输入）
//! kmp_e2e --db-probe                          只读打印证据库现状（安全，不碰输入）
//! kmp_e2e --dry-run --title 记事本             打印将要注入的步骤，不真的注入
//! kmp_e2e --run --title 记事本                 真跑 + 三源断言（⚠ 会抢键鼠）
//! ```
//! 可选：`--exe notepad.exe`、`--from 0.2,0.35 --to 0.75,0.55`、`--steps 12 --step-ms 10`、
//! `--wait-ms 20000`、`--db <path>`、`--role selection,selection_ctx`、
//! `--out <file>`（结构化结果）、`--scenario <id>`（标注）、
//! `--opener <exe>`（强制打开方式；缺省走系统关联）。

#[path = "kmp_e2e/evidence.rs"]
mod evidence;
#[path = "kmp_e2e/input.rs"]
mod input;
#[path = "kmp_e2e/win.rs"]
mod win;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};


struct Args {
    list_windows: bool,
    db_probe: bool,
    dry_run: bool,
    run: bool,
    title: Option<String>,
    exe: Option<String>,
    from: (f64, f64),
    to: (f64, f64),
    steps: u32,
    step_ms: u64,
    wait_ms: u64,
    db: Option<PathBuf>,
    roles: Vec<String>,
    /// `--hotkey` 显式指定；缺省时**从设置读**（设置里可能不是默认值）。
    hotkey: Option<String>,
    /// `--open <file>`：自己打开夹具文件当目标（跑完自动关闭）。
    open: Option<String>,
    /// `--open-wait-ms`：等**自建目标窗口**出现的最长时间（默认 8000）。
    /// ⚠ 2026-09-23 实测：**WPS Writer 打开 .docx 冷启动要 15–25 s** 才出窗口，
    ///   写死 8 s 会把「宿主冷启动慢」误判成 rc=3「找不到窗口」⇒ docx 类场景须放宽。
    open_wait_ms: u64,
    /// `--keep`：调试用 —— 跑完**不**关闭自己打开的目标。
    keep: bool,
    /// `--out <file>`：把本轮结果写成结构化 JSON（供批量驱动聚合）。
    /// ⚠ 解析 stdout 是脆弱的（改一句文案就崩），结构化输出才是稳的契约。
    out: Option<PathBuf>,
    /// `--scenario <id>`：仅作标注，原样写进 `--out`，便于把轮次归到场景。
    scenario: Option<String>,
    /// `--opener <exe>`：强制用指定程序打开 `--open` 的目标。
    /// 缺省走**系统默认关联**（`cmd /c start`）—— 这是让 WPS / Koodo / 浏览器场景
    /// 能跑起来的关键：原实现写死 `notepad`，docx/pdf/html 全都打不开。
    opener: Option<String>,
}

/// 「测试时打开的东西」的清理守卫。
///
/// ⚠ 用 `Drop` 而不是在流程末尾手写 `kill()` —— 这样**任何** return / panic /
///   早退路径都会执行清理。master 的要求是「每次测试结束后关闭」，
///   而"测试中途失败"恰恰是最容易忘记清理的分支。
struct Cleanup {
    procs: Vec<std::process::Child>,
    /// (title 子串, exe 子串)：用于**重新定位窗口**再发 `WM_CLOSE`。
    windows: Vec<(String, Option<String>)>,
}

impl Cleanup {
    fn new() -> Self {
        Cleanup {
            procs: Vec::new(),
            windows: Vec::new(),
        }
    }
    fn adopt(&mut self, c: std::process::Child, title: String, exe: Option<String>) {
        self.procs.push(c);
        self.windows.push((title, exe));
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let mut closed = 0;
        // ① 按窗口关闭并**确认**（WM_CLOSE 异步 + 代理进程问题，必须验证）
        for (title, exe) in &self.windows {
            if let Some(t) = win::find(title, exe.as_deref()) {
                if win::close_and_wait(&t, std::time::Duration::from_millis(1500)) {
                    closed += 1;
                }
            }
        }
        // ② 兜底：再 kill 一次我们持有的进程句柄
        for c in self.procs.iter_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if closed > 0 || !self.procs.is_empty() {
            println!("已清理本次测试打开的东西（窗口 {closed} 个 / 进程 {} 个）", self.procs.len());
        }
    }
}

fn parse_pair(s: &str) -> Result<(f64, f64), String> {
    let mut it = s.split(',');
    let a = it.next().ok_or("缺少第一个分量")?.trim().parse::<f64>().map_err(|e| e.to_string())?;
    let b = it.next().ok_or("缺少第二个分量")?.trim().parse::<f64>().map_err(|e| e.to_string())?;
    Ok((a, b))
}

fn parse_num<T: std::str::FromStr<Err = std::num::ParseIntError>>(s: String) -> Result<T, String> {
    s.parse().map_err(|e: std::num::ParseIntError| e.to_string())
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        list_windows: false,
        db_probe: false,
        dry_run: false,
        run: false,
        title: None,
        exe: None,
        from: (0.20, 0.35),
        to: (0.75, 0.55),
        steps: 12,
        step_ms: 10,
        wait_ms: 20_000,
        db: None,
        roles: vec!["selection".into(), "selection_ctx".into()],
        hotkey: None,
        open: None,
        open_wait_ms: 8_000,
        keep: false,
        out: None,
        scenario: None,
        opener: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        let mut need = |name: &str| -> Result<String, String> {
            it.next().ok_or_else(|| format!("{name} 需要取值"))
        };
        match x.as_str() {
            "--list-windows" => a.list_windows = true,
            "--db-probe" => a.db_probe = true,
            "--dry-run" => a.dry_run = true,
            "--run" => a.run = true,
            "--title" => a.title = Some(need("--title")?),
            "--exe" => a.exe = Some(need("--exe")?),
            "--from" => a.from = parse_pair(&need("--from")?)?,
            "--to" => a.to = parse_pair(&need("--to")?)?,
            "--steps" => a.steps = parse_num(need("--steps")?)?,
            "--step-ms" => a.step_ms = parse_num(need("--step-ms")?)?,
            "--wait-ms" => a.wait_ms = parse_num(need("--wait-ms")?)?,
            "--db" => a.db = Some(PathBuf::from(need("--db")?)),
            "--hotkey" => a.hotkey = Some(need("--hotkey")?),
            "--open" => a.open = Some(need("--open")?),
            "--open-wait-ms" => a.open_wait_ms = parse_num(need("--open-wait-ms")?)?,
            "--keep" => a.keep = true,
            "--out" => a.out = Some(PathBuf::from(need("--out")?)),
            "--scenario" => a.scenario = Some(need("--scenario")?),
            "--opener" => a.opener = Some(need("--opener")?),
            "--role" => {
                a.roles = need("--role")?
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "-h" | "--help" => return Err("见文件头的用法说明".into()),
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(a)
}

fn describe(a: &Args, hotkey: &str, from: (i32, i32), to: (i32, i32)) -> Vec<String> {
    vec![
        format!("① 光标移到 {}×{} 处 ({}, {})", a.from.0, a.from.1, from.0, from.1),
        format!("② 按下热键「{hotkey}」（**从设置读**，不是硬编码的默认值）—— app 进入圈选待命"),
        format!(
            "④ 按住不放，从 ({}, {}) 画到 ({}, {})，{} 步 × {}ms（中间点不可省：套索按 3px 采点）",
            from.0, from.1, to.0, to.1, a.steps, a.step_ms
        ),
        "⑤ 逆序抬起热键 —— 松开收尾（app 的热键是**长按语义**）".into(),
        format!("⑥ 轮询证据（最多 {}ms）→ 读 DB 做三源断言", a.wait_ms),
    ]
}

/// 打印断言结果，返回是否全部通过。
fn report(checks: &[evidence::Check]) -> bool {
    println!("\n=== 断言结果 ===");
    let mut all_ok = true;
    for c in checks {
        if !c.ok {
            all_ok = false;
        }
        println!("  [{}] {}", if c.ok { "PASS" } else { "FAIL" }, c.name);
        println!("         {}", c.detail);
    }
    let pass = checks.iter().filter(|c| c.ok).count();
    println!("\n  {pass}/{} 项通过", checks.len());
    all_ok
}

fn main() -> ExitCode {
    let a = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("参数错误：{e}");
            return ExitCode::from(2);
        }
    };

    if a.list_windows {
        let list = win::list_visible();
        println!("可见且有标题的顶层窗口 {} 个（最小化的已排除）：", list.len());
        for t in &list {
            println!("  {}", t.brief());
        }
        return ExitCode::SUCCESS;
    }

    if a.db_probe {
        let db = a.db.clone().unwrap_or_else(evidence::db_path);
        println!("证据库：{}", db.display());
        match evidence::probe(&db) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(7);
            }
        }
        return ExitCode::SUCCESS;
    }

    // 自建目标（可选）：供「一条命令跑完整个测试」用。
    // ⚠ 清理守卫在这里创建 —— 它活到 main 结束，任何返回路径都会关闭目标。
    let mut cleanup = Cleanup::new();
    let mut owned_title: Option<String> = None;
    if let Some(f) = a.open.clone() {
        // 打开方式：`--opener` 强制指定 > **系统默认关联**
        // ⚠ 原实现写死 notepad ⇒ docx/pdf/html 全都打不开（WPS/Koodo/浏览器场景全废）。
        let spawned = match &a.opener {
            Some(exe) => std::process::Command::new(exe).arg(&f).spawn(),
            // `cmd /c start "" <file>` 才会走 shell 关联；直接 spawn 文件路径不行
            None => std::process::Command::new("cmd")
                .args(["/c", "start", "", &f])
                .spawn(),
        };
        if !a.keep {
            match spawned {
                Ok(c) => {
                    let base = f.rsplit(['\\', '/']).next().unwrap_or(&f).to_string();
                    cleanup.adopt(c, base, a.exe.clone());
                }
                Err(e) => {
                    eprintln!("打开夹具失败（{f}）：{e}");
                    return ExitCode::from(8);
                }
            }
        } else {
            let _ = spawned;
        }
        // 标题默认取文件名（记事本窗口标题形如 "<文件名> - Notepad"）
        let base = f.rsplit(['\\', '/']).next().unwrap_or(&f).to_string();
        if a.title.is_none() {
            owned_title = Some(base.clone());
        }
        // 等窗口出现（默认 8s，可用 `--open-wait-ms` 放宽）—— 不等的话紧随其后的 find 会扑空
        // ⚠ 2026-09-23 实测：WPS Writer 打开 .docx **冷启动 15–25 s 才出窗口**，
        //   8 s 会把「宿主冷启动慢」误判成 rc=3「找不到窗口」⇒ docx 场景请传 open_wait_ms=40000。
        let t0 = Instant::now();
        let probe = a.title.clone().unwrap_or(base);
        loop {
            if win::find(&probe, a.exe.as_deref()).is_some() {
                break;
            }
            if t0.elapsed() > Duration::from_millis(a.open_wait_ms) {
                eprintln!("等待目标窗口超时（title 含「{probe}」，已等 {} ms）", a.open_wait_ms);
                return ExitCode::from(3);
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    let title_owned = a.title.clone().or(owned_title);
    let Some(title) = title_owned.as_deref() else {
        eprintln!("需要 --title（或用 --list-windows 先看有哪些窗口）");
        return ExitCode::from(2);
    };

    let Some(target) = win::find(title, a.exe.as_deref()) else {
        eprintln!("找不到窗口：title 含「{title}」");
        eprintln!("提示：先跑 `kmp_e2e --list-windows` 看可选项（最小化的窗口不在列表里）。");
        return ExitCode::from(3);
    };
    println!("目标窗口：{}", target.brief());

    let hotkey = a
        .hotkey
        .clone()
        .unwrap_or_else(evidence::hotkey_text);
    let keys = match input::parse_hotkey(&hotkey) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("热键「{hotkey}」无法解析：{e}");
            eprintln!("提示：用 --hotkey 显式指定，形如 Alt+A / Ctrl+Shift+S。");
            return ExitCode::from(2);
        }
    };
    println!("热键：{hotkey}（来自设置；可用 --hotkey 覆盖）");

    let from = target.point_at(a.from.0, a.from.1);
    let to = target.point_at(a.to.0, a.to.1);
    for line in describe(&a, &hotkey, from, to) {
        println!("  {line}");
    }

    if a.dry_run || !a.run {
        println!("\n[dry-run] 未注入任何输入。要真正执行请加 --run（⚠ 会抢鼠标键盘）。");
        return ExitCode::SUCCESS;
    }

    // ── 证据水位：必须在注入**之前**拍 ──────────────────────────
    let db = a.db.clone().unwrap_or_else(evidence::db_path);
    println!("\n证据库：{}", db.display());
    let base = match evidence::snapshot(&db) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            eprintln!("⚠ 证据层不可用 —— 确认 app 曾经运行过（DB 存在）。已中止，未注入输入。");
            return ExitCode::from(7);
        }
    };
    println!(
        "  水位：runtime_event>{} knowledge>{} conversation_msg>{}",
        base.runtime_event, base.knowledge, base.conversation_msg
    );

    // 日志水位：**只取注入之后的增量** —— 否则历史失败会被算成本次失败
    // （首次真机跑就误报过 5 行历史 10060）。两套日志都要。
    let obs_log = evidence::log_path_today();
    let main_log = evidence::main_log_path_today();
    let obs_len = evidence::file_len(&obs_log);
    let main_len = evidence::file_len(&main_log);
    println!(
        "  日志：{} ({main_len}B) ＋ {} ({obs_len}B)",
        main_log.display(),
        obs_log.display()
    );

    // ── 注入 ──────────────────────────────────────────────
    println!("\n⚠ 开始注入合成输入 —— 请不要碰鼠标键盘。");
    // 尽力激活（能成最好：焦点对了，圈选期间目标不会被切走）。
    // ⚠ 失败**不中止** —— 圈选不依赖前台：
    //   · app 的覆盖层是全屏透明置顶窗口（capture.rs 的 OVERLAY）
    //   · 套索走全局低级鼠标钩子 WH_MOUSE_LL
    //   · 热键 Alt+A 是 RegisterHotKey，全局生效
    //   只要目标窗口可见且未被遮挡即可。而 `SetForegroundWindow` 受前台锁定限制，
    //   从 bash 子进程调用几乎必失败 —— 这条不是缺陷，是 Windows 的设计。
    match win::activate(&target) {
        Ok(()) => println!("  已激活并校验前台 ✓"),
        Err(e) => println!("  ⚠ 激活未成功，继续注入（圈选不依赖前台焦点）：{e}"),
    }
    if !win::is_foreground(&target) {
        println!("  · 当前前台不是目标 —— 若目标被其它窗口遮挡，圈选会圈到遮挡物上");
    }

    // 任何错误路径都必须松键：热键是长按语义，中途失败会让 app 卡在 armed 态。
    let keys_for_task = keys.clone();
    let steps = a.steps;
    let step_ms = a.step_ms;
    let injected = std::panic::catch_unwind(move || {
        input::press_combo(&keys_for_task);
        std::thread::sleep(Duration::from_millis(200));
        input::stroke(from, to, steps, step_ms);
        input::release_combo(&keys_for_task);
    });
    match injected {
        Ok(()) => {
            println!("  热键已按下 → 笔画已注入 → 热键已松开 ✓");
        }
        Err(_) => {
            input::release_all();
            eprintln!("注入过程 panic，已兜底松开按键");
            return ExitCode::from(5);
        }
    }

    // ── 轮询证据 ───────────────────────────────────────────
    let deadline = Instant::now() + Duration::from_millis(a.wait_ms);
    let mut delta = evidence::Delta::default();
    let mut last_err: Option<String> = None;
    loop {
        std::thread::sleep(Duration::from_millis(700));
        match evidence::collect(&db, &base) {
            Ok(d) => {
                let done =
                    d.runtime_events.iter().any(|e| e.stage == "judge") || !d.knowledge.is_empty();
                delta = d;
                if done {
                    break;
                }
            }
            Err(e) => last_err = Some(e),
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    if let Some(e) = last_err {
        eprintln!("⚠ 轮询期间读取证据失败：{e}");
    }
    println!(
        "\n  证据增量：runtime_event {} 条 / knowledge {} 行 / conversation_msg {} 条",
        delta.runtime_events.len(),
        delta.knowledge.len(),
        delta.messages.len()
    );
    if delta.is_empty() {
        println!("  ⚠ 增量全为空 —— 圈选很可能没被 app 接住（app 没在跑？焦点被抢？热键被改过？）");
    }

    let roles: Vec<&str> = a.roles.iter().map(|s| s.as_str()).collect();
    let mut checks = evidence::check(&delta, &roles);

    // 逻辑判据：**两套日志的本次增量**。
    let main_lines = evidence::read_log_since(&main_log, main_len).unwrap_or_default();
    let obs_lines = evidence::read_log_since(&obs_log, obs_len).unwrap_or_default();
    println!(
        "  日志增量：主日志 {} 行 / obs {} 行",
        main_lines.len(),
        obs_lines.len()
    );
    checks.extend(evidence::check_logs(&main_lines, &obs_lines));
    let all_ok = report(&checks);

    // `--out`：结构化结果落盘（批量驱动的稳定契约）
    if let Some(p) = &a.out {
        let obj = serde_json::json!({
            "scenario": a.scenario.clone(),
            "target": target.brief(),
            "hotkey": hotkey,
            "evidence": {
                "runtime_events": delta.runtime_events.len(),
                "knowledge": delta.knowledge.len(),
                "messages": delta.messages.len(),
            },
            "checks": checks
                .iter()
                .map(|c| serde_json::json!({
                    "name": c.name.clone(),
                    "ok": c.ok,
                    "detail": c.detail.clone(),
                }))
                .collect::<Vec<_>>(),
            "pass": checks.iter().filter(|c| c.ok).count(),
            "total": checks.len(),
            "verdict": if all_ok { "PASS" } else { "FAIL" },
        });
        match serde_json::to_string_pretty(&obj) {
            Ok(t) => {
                if let Err(e) = std::fs::write(p, t) {
                    eprintln!("写 --out 失败（{}）：{e}", p.display());
                }
            }
            Err(e) => eprintln!("序列化 --out 失败：{e}"),
        }
    }

    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
