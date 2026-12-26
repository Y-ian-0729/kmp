// KMP - 哪里不会点哪里 - Tauri v2 最小常驻壳
// M1c：动态热键 + 冲突探测 + armed 翻转

// 控制台子系统：**无条件**用 windows 子系统。
// 原写法 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` 只在 release 生效，
// debug 构建仍是 console 子系统 ⇒ 每次启动都额外弹一个黑窗（2026-09-22 用户要求：
// 「这个框在实际使用中不要弹出来，后台静默进行就可以了」）。
//
// 日志不受影响：`log()` 恒定写 %LOCALAPPDATA%\kmp\kmp-YYYYMMDD.log（与是否 debug 无关），
// 控制台只是"顺带打印"的那一份。判断「跑的是哪一版」仍可看日志里的 [BUILD] 行，
// 或 `kmp-app.exe version`。
//
// ⚠ 注意只影响 **kmp-app** 这个 bin；judge_selftest / judge_eval / judge_qual_extra
// 是各自独立的 bin 目标，仍是 console 子系统，命令行输出照常。
// ⚠ 2026-09-30（Q1-B）：`#![windows_subsystem = "windows"]` 已随入口一起搬到
//   `src/main.rs`（它是 **bin 专有** attribute，留在 lib 里编译不过）。

// ⚠ 2026-09-30（Android 移植）：以下两个是**桌面外壳**模块，通篇依赖 Win32
//   （全局热键 / 截屏）。按 master 拍板 Q4-A「平板只做学习区」⇒ 非 Windows 上
//   **真实实现不编译**，改由同目录的 `*_stub.rs` 顶上**同名模块**。
//
//   ⚠ 为什么是「同名 stub」而不是在每个调用点写 `#[cfg]`：
//     ① 调用点约 60 处（lib.rs / selftest.rs / settings.rs / context.rs），逐个 cfg
//        必然漏；漏了是编译错误（还算好查），但改着改着很容易顺手把 Windows 侧改坏；
//     ② stub 方带 `#[cfg(not(windows))]` ⇒ **Windows 编译时根本不参与**，零回归面。
#[cfg(windows)]
mod capture;
#[cfg(not(windows))]
#[path = "capture_stub.rs"]
mod capture;
#[cfg(windows)]
mod hotkey;
#[cfg(not(windows))]
#[path = "hotkey_stub.rs"]
mod hotkey;
// ⚠ probe **不能**整块 cfg：它既含「拉起 KmpProbe.exe」（桌面），
//   又含 `ContextPacket`（**判读核心**，context.rs 在用）⇒ 只按行 cfg 它内部的 Win32 调用。
mod lasso;
mod probe;
// ★ 2026-11-18 · B 步：全局圈选 → 书页痕迹的**通知**（只发事件，不做判断）。
//   界面那半边是 `src/app/study/trace-link.ts`。分开两半的理由见该模块头注释。
mod card_writer;
mod context;
mod obs;
mod trace_bridge;
// 2026-10-21：把图片放进系统剪贴板（悬浮窗/卡片里的截图「复制」）。
// 为什么放 Rust 侧而不是前端 `navigator.clipboard`：悬浮窗是可失焦的常驻置顶窗口，
// 前端剪贴板 API 依赖焦点与权限，切走就失败且**静默**；系统能力放 Rust 最稳。
mod clipboard_img;
// 批 B · P0-1a：去重键的唯一实现 + 落库前判据（写卡线程与落库共用同一份）
mod card_index;
mod card_migrate;
mod converge;
mod dedup;
mod recall;
mod relations;
mod settings;
// ★ P4 · 多语种 §13.2：后端错误串的「带 code」包装。
//   只给真正会显示给用户的那批加 code，其余中文原样兜底 —— 理由见该文件头。
mod errs;
// ★ P4 · 多语种：Rust 侧**唯一**的界面文案出口（托盘菜单 / 托盘 tooltip / 三个窗口标题）。
//   为什么必须有一份：这三处由 Rust 建成（原生菜单项、Shell 画的 tooltip、tauri.conf.json 的标题），
//   前端既改不了也收不到事件。只放这 19 条，其余文案一律走 src/app/i18n/。
mod ui_text;
mod vault_io;
// ★ 2026-11-13 · 卡片区优化：卡片的「摘要层」抽取（结论 / 关键词 / 要点数 / 图谱家族）。
//   与前端 `CardDetail.ts` 的 `splitCardBody` 是**同一套口径**的两端 ——
//   一端在后端给列表卡用，一端在前端给详情面板用，规则必须逐字相同（见模块头注释）。
mod card_excerpt;
// 批 A3/A1（2026-09-27）：窗口图标 + 悬浮球三态唯一出口
// ⚠ 2026-09-30（Android 移植）：`app_shell` **不再整块 cfg**。它里面真正桌面专有的
//   只有「窗口图标」那一段（`apply_window_icons`，已单独 `#[cfg(windows)]`）；
//   悬浮球三态（`emit_ball_state` / `BALL_STATES` / `BallThinkingGuard`）是**产品行为**，
//   Android 上照样要跑 —— 整块 cfg 会把它一并砍掉（那是功能缺失，不是平台差异）。
mod app_shell;
// 学习区批3（2026-09-27）：保真渲染层 —— 原文纯文本（T_ref）+ 元数据 + 样例 + 判据自检
mod study;
mod writeback;
// T01：V2 存储底座与路径收敛
mod code;
mod db;
mod kmp_dirs;
// T04：知识行 DAO（编号落库 / get·星标 / 级联删除）
mod concept;
mod knowledge;
mod term_cards;
// · 阶段 B：知识图谱（图查询 / 改名 / 保存正文）
mod graph;
// **学科名词树**（2026-11-11，master 拍板"树应该是应用自带的"）。
// 骨架 = `resources/domain-tree.json`（29 学科 / 4661 个专业名词，随安装包出货），
// 卡片 → 落位到某个名词格（`knowledge.tree_node_id`）→ 图上长出多层级。
// ⚠ 与 `graph_topic.rs` 完全是两回事：那个是"用户给概念名 → AI 找相关卡 → 一张中心图"，
//   这里是"产品自带全学科骨架 → 卡片自动住进去"。同名不同义，别混。
mod domain_tree;
// · 图谱 C：中心节点图谱（用户建概念 → AI 从候选挑 → 成图）
// ⚠ 与 graph.rs 的 graph_edge **不是一回事**：一卡可属多主题，
//   graph_edge 的 UNIQUE(src_id,dst_id,rel_type) 表达不了多重归属。
// （2026-11-12，）：学科卡 —— 29 个学科各一张知识卡片，
// 正文随安装包预置（`resources/subject-cards.json`），只在图谱里出现。
// 与 `graph_topic.rs` 不是一回事：那套是"用户自己起一个主题名去搜相关卡"，这套是"学科自带的说明卡"。
mod subject_cards;
// （2026-11-12，/ m08666 / m08856）：关键词向量。
// 本机跑一个 34.26MB 的小模型（bge-small-zh-v1.5 微调+量化），把每张卡的关键词
// 变成 512 维向量存进 `keyword_embed` 表，供「同学科相似连线」用。**全程不联网。**
mod keyword_embed;
// （2026-11-12）：桥卡 —— 两个关键词之间关系的那张卡。
// 它在图谱上不画点，画成 A 与 B 之间一根实线；点那根线就打开它。
mod bridge_card;
mod graph_topic;
// · 阶段 C：知识学习（随机 / 顺序 / 已 get / 星标）
// ⛔ 2026-10-22 已删除：`mod learn` / `learn.rs`。
//   三个命令的唯一消费者是卡片页三块「随机学习 / 顺序学习 / 星标知识」入口，
//   入口按 master 清单第 6 条下线后，这三个命令再无调用方（全项目 grep `learn::`
//   只剩注册行本身）。它们是纯只读查询、删掉不影响任何数据 —— 但留着会让下一个人
//   以为"从哪张开始学"这套入口还在。
// · 阶段 D：知识导出（SQLite → Obsidian 兼容 Markdown）
mod conversation;
mod evt;
mod export;
#[cfg(target_os = "android")]
mod keystore_jni;
mod kmp_cli;
// 语言学习模式（2026-12-07）：悬浮球右键切到「语言学习」后，圈选的英文走翻译链路。
// 契约与分档在 `lang.rs`，提示词与解析在 `lang/` 下 —— 名字是 `lang` 而不是
// `study` 的子模块，因为它与学习区（读文档）没有依赖关系，只是都产出知识卡。
mod lang;
mod mainchat;
mod rebuild;
#[cfg(test)]
mod repair_tests;
mod websearch;
// ⚠ 2026-10-17（P4-A · master 拍板）：原先这里有 `mod screen_circle_jni;`
//   —— 那是「甲」路线（长按 Tauri 那个网页球）的触发通道。
//   真机实测证伪了那条路线（平板上 Tauri 四个窗口共用一个 Activity，
//   切到别的 App 球就被压住、也摸不到），master 改拍「丁」：
//   圈选入口换成 `android-app/ScreenCircleBall.kt` 画的**系统悬浮球**，
//   那个球本身就是 Kotlin，长按直接调 `CaptureService.dispatchTrigger(...)`，
//   **不需要**"网页 → Rust → JNI"这一段。
//   ⇒ 连同 `screen_circle_jni.rs` 与 `ScreenCircleEntry.kt` 一并删除（master 点头同意），
//     `invoke_handler` 里那条 `screen_circle_request` 命令也一并去掉了。
// ⚠ 2026-10-23（第 3 批 · master 拍板走「真系统浮窗」）：**又需要一段 JNI 了，但方向相反**。
//   上面删掉的那条是「网页 → Rust → JNI」——确实不需要（Kotlin 自己的球就够了）。
//   现在需要的是「Rust → JNI」：会话面板那个 WebView 原本和主窗一起叠在
//   MainActivity 的同一个 FrameLayout 里（wry 的 container），所以显示面板必然把
//   主界面拽到前台。要把它搬进独立的 `TYPE_APPLICATION_OVERLAY` 窗口，只有
//   Rust 侧（`win_set_visible` 是唯一显隐出口）**主动去改窗口归属**才能做到。
//   ⇒ 新增 `panel_overlay_jni.rs`（照 `keystore_jni.rs` 的铁律写），
//     Kotlin 宿主在 `android-app/PanelOverlay.kt`。桌面端零影响（整段 cfg(android)）。
#[cfg(target_os = "android")]
mod panel_overlay_jni;
// ★ 2026-11-20（「添加一键提醒功能」）── 「圈选开没开」查询 + 一键跳去开。
//   起因：实测确认**重启平板后无障碍开关会被系统置 0**（关 App、被杀后台都还在），
//   这是小米 HyperOS 的规矩、App 改不了。既然绕不开就不能装作没这回事 ——
//   用户重启后会看到悬浮球不见了，也不知道去哪找。
//   ⇒ Kotlin 宿主 `android-app/CaptureStatus.kt`（判据 + 跳转），
//     本模块只做 Web→Rust→Kotlin 那一跳（照 `panel_overlay_jni.rs` 的铁律写）。
#[cfg(target_os = "android")]
mod capture_status_jni;
//// 自检定义文件。**不能整体 cfg 掉**：其中 phase0_log / phase0_ui_ready /
// phase1_ui_ready / phase2_ui_ready 四项是**生产命令**（kmp-app/src/main.ts
// 启动时无条件 invoke，见那里的 try/catch）。若把整模块门禁掉，正常启动会
// 少四个命令 —— 虽然被 catch 吞掉，但那是"静默失效"，不能接受。
// 非自检构建里，本文件除这四项外全部无人引用 ⇒ 用 allow(dead_code) 保持
// 告警基线（否则 release 会新增几十条 dead_code，把基线 123 条淹掉）。
// 为什么不做成"同名 stub"（hotkey_stub 模式）来彻底不编译：那要把 2818 行的
//   文件劈成两半，并引入 4 个命令 + 3 个握手 static 的**签名同步风险**。
//   而本阶段已把 invoke_handler 注册与 ENV 分发门禁掉 ⇒ 自检的**可达面**
//   （IPC 命令 + 触发口）已经关闭，残留的只是被 LTO 丢弃的死代码。
#[cfg_attr(not(kmp_selftest), allow(dead_code))]
mod selftest;
#[cfg(kmp_selftest)]
mod selftest_trigger;

// 参赛交付版首启动预置（预置试用密钥 + 示范文档）。
// ⚠ 只在 `--features competition` 下编译：日常构建产物里连这条路径都不存在，
//   密钥明文也就不会被编进开发版 exe。
#[cfg(feature = "competition")]
mod demo_bootstrap;

use tauri::{Emitter, Listener, Manager};
// ⚠ 2026-09-30（Android 移植）：`tauri::menu` / `tauri::tray` 在移动端**整个模块不存在**
//   （不是 feature 开关的问题 —— 这两个模块本身就没为 mobile 编译）。
//   托盘是纯桌面概念，故导入与下面的托盘构建整块按平台裁掉。
use chrono::Local;
use futures_util::StreamExt;
use std::fs::{create_dir_all, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread;
use std::time::Instant;
#[cfg(windows)]
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};

// 自检相关项已搬入 selftest.rs，此处显式引入（invoke_handler + env 分发需要）
//
// ★ B1（2026-10-11）：这份 use 拆成两段 —— 上面 4 项是**生产命令**（前端启动即
//   invoke，见 kmp-app/src/main.ts 的 phase0_log/phase0_ui_ready/phase1_ui_ready/
//   phase2_ui_ready），任何档位都必须引入；下面 29 项只在自检构建里存在。
use selftest::{phase0_log, phase0_ui_ready, phase1_ui_ready, phase2_ui_ready};
#[cfg(kmp_selftest)]
use selftest::{
    phase0_selftest, phase0_selftest_active, phase0_ui_selftest_result, phase1_selftest,
    phase1_selftest_active, phase1_ui_selftest_result, phase2_selftest, phase2_selftest_active,
    phase2_ui_selftest_result, phase3_selftest, phase4_selftest, phase5_selftest,
    phase5_selftest_active, phase5_ui_selftest_result, phase6_selftest, popup_selftest,
    settings63_selftest_active, settings63_selftest_run, settings63_ui_selftest_result,
    writeback_apply_selftest, PHASE5_SELFTEST_ACTIVE, SETTINGS63_SELFTEST_ACTIVE,
};

// ─────────────────────────────────────────────────────────────
// 日志模块（按天分文件 + 转发到前端「KMP 调试窗」实时日志区）
// 加可观测打点定位「讲解浮窗完全不出现」断点。不改链路逻辑，
// 仅把 crate::log() 的每一行同时转发为 Tauri 事件 app-log，供用户在既有
// 调试窗内按时间序读到六点打点（①capture.done…⑥float.show）。
// ─────────────────────────────────────────────────────────────

/// 用于把日志行转发到前端实时日志区的应用句柄（setup 时写入）。
static APP_HANDLE: OnceLock<tauri::AppHandle> = OnceLock::new();

/// P0-2：判读取消标记 —— popup ESC/× → judge_abort 置位；
/// 判读线程在安全检查点消费该标记（等待流式期间的轮询 + 回落前 / 落库前守卫）。
static CANCEL_JUDGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// 日志总线发送端；setup 时初始化，log() 每行非阻塞投递，由转发线程 emit。
static LOG_BUS_TX: OnceLock<mpsc::Sender<String>> = OnceLock::new();

/// 构建身份（编译期由 `build.rs` 注入）：`commit@branch (clean|dirty)`。
///
/// 存在理由：曾长期误跑一个 3.5 小时前的旧构建而不自知 —— 多个仓库/工作树下的
/// `target/debug/kmp-app.exe` 文件名完全相同，无法分辨。现在任何一版都能自证身份。
pub fn build_identity() -> String {
    format!(
        "{}@{} ({})",
        env!("KMP_BUILD_COMMIT"),
        env!("KMP_BUILD_BRANCH"),
        env!("KMP_BUILD_DIRTY")
    )
}

/// 当前可执行文件的绝对路径与其**修改时间**（≈ 构建时间）。
/// 与 commit 配合即可唯一确定「正在跑的是哪一次构建」。
fn exe_provenance() -> String {
    let Ok(p) = std::env::current_exe() else {
        return "<无法获取可执行文件路径>".to_string();
    };
    let built = std::fs::metadata(&p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| chrono::DateTime::from_timestamp(d.as_secs() as i64, 0))
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "?".to_string());
    format!("{}  [构建于 {}]", p.display(), built)
}

fn get_log_path() -> PathBuf {
 // 改走 kmp_dirs::app_data_dir（唯一路径来源）。
    // 改动前此处硬编码 LOCALAPPDATA，导致 KMP_APP_DATA 无法重定向日志 ——
    // 跑无头自检时日志仍写进真实用户目录。
    let log_dir = crate::kmp_dirs::app_data_dir();
    let _ = create_dir_all(&log_dir);
    let date = Local::now().format("%Y%m%d");
    log_dir.join(format!("kmp-{}.log", date))
}

/// 日志文件句柄缓存（台账 8.3 #19 第 6 项「log 每次开关文件」）。
///
/// **实测**(Cycle 44，探针 `perf_probe_log`)：原来每次 `log()` 都做
/// `create_dir_all` + `open` + `write` + `close`，**200.7 µs/次**（2000 次 401 ms）。
/// 一次「圈选 → 判读」链路有几十条日志 ⇒ 光日志就几毫秒，**全是重复的系统调用**。
///
/// 改为按 `(目录|日期)` 缓存句柄，稳态只剩一次 `write_all`。
/// **键里必须含目录**：自检会把 `KMP_APP_DATA` 切到临时目录，
/// 只按日期缓存会把日志写回上一个目录 —— 那正是本项目吃过的
/// 「检查与使用之间必然有窗口」同一类错（见 settings TOCTOU）。
/// 跨天时键里的日期变化 → 自动重新打开，仍然按天分文件。
///
/// 句柄**不加缓冲**：`write_all` 直接落到 OS，进程异常退出时已写内容不丢。
static LOG_SINK: OnceLock<Mutex<Option<(String, std::fs::File)>>> = OnceLock::new();

/// 单个日志文件的上限；超过就轮转成 `.1.log`（只留一份）。
/// 8 MB ≈ 本应用正常一天的量级上限，再大只会拖慢高频路径的同步写。
const LOG_MAX_BYTES: u64 = 8 * 1024 * 1024;

pub fn log(msg: &str) {
    let now = Local::now();
    let timestamp = now.format("%Y-%m-%d %H:%M:%S%.3f");
    let line = format!("[{}] {}\n", timestamp, msg);

    let dir = crate::kmp_dirs::app_data_dir();
    let date = now.format("%Y%m%d").to_string();
    let key = format!("{}|{}", dir.display(), date);

    if let Ok(mut guard) = LOG_SINK.get_or_init(|| Mutex::new(None)).lock() {
        let stale = !matches!(guard.as_ref(), Some((k, _)) if k == &key);
        // Q-04（第 1 轮评审）：按天分文件**没有单文件上限**，实测单日日志到过 12.7 MB。
        //   `log()` 在全局 Mutex 下同步 `write_all`，文件越大、高频路径（capture/probe/judge）
        //   的磁盘延迟越明显。这里到 8 MB 就轮转：当前文件改名为 `kmp-<date>.1.log`
        //   （只留一份，覆盖上一轮），再重开一个空文件继续写。
        let too_big = matches!(guard.as_ref(), Some((_, f))
            if f.metadata().map(|m| m.len()).unwrap_or(0) >= LOG_MAX_BYTES);
        if too_big && !stale {
            let p = dir.join(format!("kmp-{}.log", date));
            // 先关句柄（Windows 上文件被打开时 rename 会失败），再改名
            let _ = guard.take();
            let _ = std::fs::rename(&p, dir.join(format!("kmp-{}.1.log", date)));
        }
        if stale || too_big {
            let _ = create_dir_all(&dir);
            let p = dir.join(format!("kmp-{}.log", date));
            *guard = match OpenOptions::new().create(true).append(true).open(&p) {
                Ok(f) => Some((key, f)),
                Err(_) => None, // 打不开就静默（与改动前一致：原先也是 `if let Ok(...)`）
            };
        }
        if let Some((_, f)) = guard.as_mut() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    // 顺带往 stdout 写一份（重定向到终端/管道时有用）。
    // 用 `let _ = writeln!` 而不是 `print!`：后者写失败会 **panic**，而隐藏控制台后
    // stdout 句柄可能是无效的 —— 正好会踩这个坑。日志绝不能反噬主链路。
    let _ = writeln!(std::io::stdout(), "{}", line.trim_end_matches('\n'));

    // 可观测转发：非阻塞，绝不阻塞调用者（capture/probe/judge/present 均走此门）。
    if let Some(tx) = LOG_BUS_TX.get() {
        let _ = tx.send(format!("[{}] {}", timestamp, msg));
    }
}

// ─────────────────────────────────────────────────────────────
// 预留 API
// ─────────────────────────────────────────────────────────────

// ── M0 阶段 4 个空壳命令已删除（2026-09-22）──────────────────────────
// `show_at_position` / `hide_window` / `draw_highlight` / `clear_highlight`
// 函数体只有 `log("[预留] ...")` + `Ok(())`，四个都没有任何调用方。
//
// 删除依据（不是我的判断，是既有文档的决策）：`docs/ui-execution-plan-v1.2.md`
// 「B 栏 · 已注册但为空壳（4 个）」逐条写了 V2 处置 = **删除** 及理由：
//   · show_at_position / hide_window —— 调试窗位置与显隐由 hotkey.rs 的
//     RegisterHotKey 回调直接控制，前端无此需求；
//   · draw_highlight / clear_highlight —— 高亮由 present 模块内部的 PresentCmd
//     mpsc 通道驱动，完全不经过 Tauri invoke。
// 该文档同时注明"后端是否清理这 4 个空壳函数属于 Rust 侧代码卫生" ⇒
// 也就是说这件事被明确留给了 Rust 侧，只是一直没人做（本次补上）。

/// 悬浮球开关命令（ · 阶段 D）：visible=true 显示并置顶，false 隐藏。
/// 与设置字段 ball_enabled 联动（设置页调用；启动期按已存设置收敛一次，见 setup）。
#[tauri::command]
fn ball_set_visible(visible: bool) -> Result<(), String> {
    let app = APP_HANDLE.get().ok_or("APP_HANDLE 未初始化")?;
    if app.get_webview_window("kmp-ball").is_none() {
        return Err("kmp-ball 窗口未创建".into());
    }
    if visible {
        win_set_visible(app, "kmp-ball", true);
        // ⚠ `set_always_on_top` 在 tauri 2.11.5 里落在 `#[cfg(desktop)]` 的 impl 块：
        //   移动端**编译期就没有这个方法**（置顶是桌面窗口管理概念）。
        #[cfg(windows)]
        if let Some(ball) = app.get_webview_window("kmp-ball") {
            let _ = ball.set_always_on_top(true);
            // ★ 2026-10-22：`set_always_on_top` 同样走 tao 的 apply_diff ⇒ 会把 WS_CAPTION
            //   写回来（那就又有了边框 + 最小宽度限制）。所以置顶之后再补一刀。
            app_shell::refit_frameless(app, "kmp-ball");
        }
        log("[CMD] ball_set_visible: 显示悬浮球");
    } else {
        win_set_visible(app, "kmp-ball", false);
        log("[CMD] ball_set_visible: 隐藏悬浮球");
    }
    Ok(())
}

/// 运行平台（给前端做"**仅平板**"的 UI 降级用）。
///
/// ── 为什么需要它 ────────────────────────────────────────────────────────
/// 前端**没有**平台判定（全库 grep 无 `isAndroid` 之类）⇒ 桌面与平板跑**同一套 UI**。
/// 而有些控件在平板上**恒无效**：典型是 `ball_enabled`（设置页的"悬浮球"开关）——
/// master 已拍板"平板上不要球" ⇒ 那个开关点了也不会有任何效果。
/// 与其让它"点了没反应"（本项目最忌的静默失效），不如**置灰 + 一句话说明**。
///
/// ── 为什么不用另外两种判法 ──────────────────────────────────────────────
/// · **UA 嗅探**（`navigator.userAgent.includes('Android')`）：UA 会变、可被改，项目无先例；
/// · **运行时探测**（试着调一次看报不报错）：**T38 的教训** —— `hide()` 在平板上是 no-op
///   却**不报错**。"no-op 但不报错"是这类 API 的常态 ⇒ **探测不出东西**。
/// ⇒ 只有编译期 `cfg!` 说的是真话。
#[tauri::command]
fn platform_info() -> serde_json::Value {
    serde_json::json!({
        // 编译期常量（`android` / `windows` / `linux` / `macos`），不是运行时嗅探
        "os": std::env::consts::OS,
        "android": cfg!(target_os = "android"),
        "desktop": cfg!(not(target_os = "android")),
    })
}

/// 查询「圈选功能现在能不能用」（仅安卓有真实答案）。
///
/// ── 起因（亲口问的那一句）────────────────────────────────
/// 「无障碍模式是只要打开一次，后面打开软件就能用吗？」
/// 实测（小米平板 / HyperOS V816 / Android 13）四组结果：
///   · 关掉 App 再开      → 还在（不用重开）
///   · 被系统回收后台     → 还在（不用重开）
///   · **重启平板**       → **掉了**（必须重开一次）
///   · `am force-stop`    → 掉了（开发者用法）
/// ⇒ 重启掉开关是**系统规矩**，App 绕不过。既然绕不过，就必须**主动告诉用户**
///   （否则用户重启后点悬浮球发现球没了、也不知道去哪找）。
///
/// ── 为什么桌面对应恒 `enabled: true` ────────────────────────────────────
/// 桌面端的圈选入口是全局鼠标钩子（`capture.rs`），与安卓无障碍是两套东西，
/// 没有"要不要去系统设置里开一次"这回事。若这里也返回 false，桌面上会**天天**
/// 弹一条无关的提醒 —— 那才是真正的不诚实。
///
/// ── 失败怎么办 ──────────────────────────────────────────────────────────
/// JNI 失败时**不抛给前端**（前端拿到 Err 只能"什么都不显示"，等于退回静默），
/// 而是返回 `ok:false` + `reason`，让前端能说"这次没查成，请你手动确认一下"。
#[tauri::command]
fn capture_status() -> serde_json::Value {
    #[cfg(target_os = "android")]
    {
        match capture_status_jni::read() {
            Ok(s) => {
                crate::log(&format!(
                    "[CAPTURE_STATUS] 查询成功：能用={} {}",
                    s.enabled, s.detail
                ));
                serde_json::json!({
                    "ok": true,
                    "enabled": s.enabled,
                    "switchOn": s.switch_on,
                    "serviceBound": s.service_bound,
                    "detail": s.detail,
                    "topInsetCss": s.top_inset_css,
                    "reason": "",
                })
            }
            Err(e) => {
                crate::log(&format!("[CAPTURE_STATUS] 查询失败：{e}"));
                serde_json::json!({
                    "ok": false,
                    "enabled": false,
                    // 查不出来时**不谎报**"开启"也不谎报"关闭"：ok=false 表示"不知道"，
                    // 前端据此说"没能确认，请手动看一眼"，而不是斩钉截铁说"你没开"。
                    "switchOn": false,
                    "serviceBound": false,
                    "detail": "",
                    "topInsetCss": 0,
                    "reason": e,
                })
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        serde_json::json!({
            "ok": true,
            "enabled": true,
            "switchOn": true,
            "serviceBound": true,
            "detail": "桌面端：圈选走全局鼠标钩子，不涉及系统无障碍开关",
            "topInsetCss": 0,
            "reason": "",
        })
    }
}

/// 一键跳到系统的「无障碍」设置页（仅安卓有意义）。
///
/// 返回 `true` = 已经发起跳转（用户会看到系统设置页）；`false` = 没能跳过去。
///
/// ── 为什么不叫「打开圈选」──────────────────────────────────────────────
/// 安卓**不允许**普通 App 用代码打开无障碍服务（那等于自授读全屏内容的权限，
/// 是系统红线）。唯一合法路径是"跳到设置页、用户亲手点"。
/// 按本项目纪律「做不到的事不留假按钮」，这个命令的语义就只能是"带你去那个页面"。
///
/// ── 跳不过去时前端必须把话说全 ────────────────────────────────────────
/// `false` 不是"回头再试"，而是"你得自己走过去"⇒ 前端提示里必须给出路径
/// （设置 → 无障碍 → 已下载的应用 → KMP 圈选），否则用户会卡在一个没反应的按钮上。
#[tauri::command]
fn open_accessibility_settings() -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        let r = capture_status_jni::open_settings();
        match &r {
            Ok(true) => crate::log("[CAPTURE_STATUS] 已发起跳转到系统无障碍设置页"),
            Ok(false) => crate::log("[CAPTURE_STATUS] 跳转系统设置页失败（两个 intent 都被拒）"),
            Err(e) => crate::log(&format!("[CAPTURE_STATUS] 跳转系统设置页 JNI 失败：{e}")),
        }
        r
    }
    #[cfg(not(target_os = "android"))]
    {
        Err("桌面端没有这个页面（圈选走全局鼠标钩子，不需要系统授权）".to_string())
    }
}


// ── 一键跳转：把用户送到官方「取 API Key」页面 ──────────────────────────────
//
// ── 为什么参数是**闭集 id** 而不是 URL ──────────────────────────────────
// 如果这个命令收一个任意 url 字符串，它就等于在本应用里开了一个"点一下就把系统
// 浏览器派去任意地址"的出口。前端一旦被注入（XSS / 恶意卡片正文 / 一个导入的
// markdown 链接），攻击者就能借**本应用的信任**去打开一个伪装成官方的钓鱼页 ——
// 而用户刚被引导来这里是**要填 API Key** 的，这正是最坏的时机。
//
// 所以这里只收 key：`deepseek` / `openai` / `anthropic` / `qwen` / `zhipu` /
// `bocha` / `qianfan`，地址由 `kmp_judge::key_help_url` 那张常量表给。
// 前端拿不到"填任意 URL"的能力，就不存在这个面。
//
// ── 为什么不用 `cmd /C start` ─────────────────────────────────────────
// 项目里 `bin/kmp_e2e.rs` 用它打开**本地文件**是合适的（路径是自己生成的、可控）。
// 但 URL 会经过 cmd.exe 的解析：`&` 在 cmd 里是命令分隔符，
// `https://a.example/?x=1&calc.exe` 会变成"打开一个 URL **并且**运行 calc"。
// 这不是理论问题，是 cmd 的既定语法。`ShellExecuteW` 直接把 URL 交给 shell
// 的 URL 处理链，不经过命令行解析，没有这个面。
//
// ── 失败时要说全 ─────────────────────────────────────────────────────
// 打不开就把**网址本身**带回去。用户手抄一下就能自己走过去 ——
// 比"打开失败"四个字有用得多（这也是 `open_accessibility_settings` 的既定纪律：
// 做不到的事，要把路指清楚）。
/// 当前认识的「取 Key 页面」清单（id + 中文名 + 网址），供设置页画按钮用。
///
/// ── 为什么让前端来问，而不是前端自己抄一份表 ──────────────────────────────
/// 服务商的中文名与官网地址在 `kmp_judge` 里已经有一份（`provider_display_name`
/// / `key_help_url`），**报错文案用的就是那一份**。前端若再抄一份，两边一旦
/// 走岔就是最难受的那种错：提示里说「去 DeepSeek 开放平台取 Key」，而旁边那颗
/// 按钮打开的却是别家的页面 —— 用户照着做，拿到一把别的平台的 Key。
///
/// 所以清单只从后端出，前端负责画。顺序也是这里定的（判读的四家在前、
/// 检索两家在后），前端不再排序，免得两处顺序不一致。
#[tauri::command]
fn key_help_targets() -> Vec<serde_json::Value> {
    // 闭集，与 `key_help_url` 的 match 分支逐项对应；新增一家只改这两处。
    const IDS: [&str; 7] = [
        "deepseek",
        "openai",
        "anthropic",
        "qwen",
        "zhipu",
        "bocha",
        "qianfan",
    ];
    IDS.iter()
        .filter_map(|id| {
            // 没有官方页的（ollama 本地 / 自建中转）自然被这条 filter 挡掉：
            // 前端拿不到它，也就不会为它画一个点了报错的按钮。
            let url = kmp_judge::key_help_url(id)?;
            Some(serde_json::json!({
                "id": id,
                "name": kmp_judge::provider_display_name(id),
                "url": url,
            }))
        })
        .collect()
}

/// 把系统浏览器派到某个服务商的官方「取 API Key」页面。
///
/// 参数是**闭集 id**（见上方「一键跳转」块注释里的三条理由），不是 URL。
/// 返回成功时回的是实际打开的网址，失败时回的是带网址的中文说明 ——
/// 两种情况下用户都能拿到那个地址，区别只是浏览器有没有替他打开。
#[tauri::command]
fn open_external_url(target: String) -> Result<String, String> {
    let key = target.trim();
    let url = kmp_judge::key_help_url(key).ok_or_else(|| {
        // 两种情形共用一句，但都要说清"没有可跳转的官方页面"这件事：
        // ollama 是本地模型（本来就不要 Key），未知代号是自建中转站（没有官方页）。
        match kmp_judge::provider_display_name(key).as_str() {
            "Ollama（本地）" => {
                "Ollama 跑在本机，不需要 API Key，所以没有要打开的页面。".to_string()
            }
            other => format!(
                "{other} 没有内置的取 Key 页面（自建服务请用它自己的控制台）。"
            ),
        }
    })?;
    #[cfg(windows)]
    {
        // ShellExecuteW 需要 UTF-16 且以 NUL 结尾；operation="open"、file=URL、
        // 其余参数全 NULL（不要窗口、不要参数、不要工作目录）。
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        // 返回值 >32 表示成功（Win32 的约定：ShellExecute 的"成功"是 >32，
        // 0..=32 都是错误码 —— 这是它的历史包袱，不是我们的选择）。
        let rc = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            )
        } as isize;
        if rc > 32 {
            log(&format!("[CMD] 已打开外部页面: {key} → {url}"));
            Ok(url.to_string())
        } else {
            log(&format!("[CMD] ⚠ 打开外部页面失败 rc={rc} url={url}"));
            Err(format!("没能打开浏览器，请手动访问：{url}"))
        }
    }
    #[cfg(not(windows))]
    {
        // 安卓 / macOS 上还没接这条链路。不给假成功：把网址交回去让用户自己打开。
        let _ = url;
        Err(format!("当前平台还不支持一键打开网页，请手动访问：{url}"))
    }
}


// 背景：Android 上 tao 的 Window::set_visible 是空实现、is_visible() 恒 false
//（T24 归因）⇒ app 里所有 show/hide/is_visible 在平板上都是 no-op。
// 修法：desktop 原样走窗口系统；Android 额外走 wry 新原语 set_webview_visible
//（GONE/VISIBLE；T26 实测隐藏态 IPC 仍 3ms 级、boot 链完整）。
// 读侧在 Android 用**本进程自持状态**（窗口系统恒报 false，不可用）。
static WIN_VISIBLE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, bool>>> =
    std::sync::OnceLock::new();

fn win_visible_state() -> &'static std::sync::Mutex<std::collections::HashMap<String, bool>> {
    WIN_VISIBLE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

// ── T34/T42 · 非主窗 view 几何：**屏幕右下角** + 设计尺寸（tauri.conf.json）─────
// 面板/菜单在**每次打开时**按 tauri.conf.json 的设计尺寸（CSS）换算物理像素并落帧：
//   · **面板** = 屏幕右下角（四周留 `OVERLAY_MARGIN_CSS`）
//   · **菜单** = 面板左侧 `OVERLAY_GAP_CSS`、顶部与面板对齐
// ⚠ T42 · ③-2：锚点原为 T34 的"贴球右侧 8px、垂直球心对齐"—— 球被移除后该锚不存在，
//   且"看不见的球"本来也不是有意义的锚 ⇒ 换成屏幕锚（详见 `apply_android_overlay_frame`）。
// ⚠ 这两页是 100% 尺寸根元素（左上锚定；CDP 模拟重排实测）⇒ 缩视口后自贴 (0,0)，无需平移。
//
// ── T42 · ③-1：**屏幕视口**的生产者从「球页」换成「主窗」───────────────────
// 原来 `SCREEN_VIEWPORT` 只由 `ball.ts` 的 `t03-ball-dims` 写。master 拍板"平板上不要球"
// ⇒ 球页可能不再运行 ⇒ 那份数据**永远为空** ⇒ `apply_android_overlay_frame` 提前 return
// ⇒ 面板/菜单保持旧帧（大概率全屏）⇒ **吃满屏触摸**（T34 修掉的缺陷回归）。
// ⇒ 改由**主窗**（`main.ts` 的 `t03-screen-dims`）上报：主窗在 Android 上全屏且一定存在。
// ⚠ 面板自己的页面**报不了**屏幕尺寸（它的 viewport 就是它自己那个 380×560 的视图）。
// ⚠ 球页那条**保留**（桌面/未移除球时仍会写）—— 两个生产者写同一个值，幂等。
//
// ⚠ T42 · ③-2：原来的 `BALL_FRAME`（球矩形缓存）**已删除** ——
//   它唯一的读取者就是 `apply_android_overlay_frame` 的"放到球旁"，而那条策略已按
//   master 拍板（平板上不要球）换成"屏幕右下角"⇒ 它变成**只写不读**。
//   留一个只写不读的静态正是本项目最忌的"看着像有用途"的死代码，故整条移除。
//   球窗自己的 view 帧仍由 `t03-ball-rect` 监听里的 `set_webview_frame("kmp-ball", …)` 设置（未变）。
/// 屏幕视口 `(dpr, innerWidth, innerHeight)`（**CSS px**）。
///
/// ⚠ 名字里的 SCREEN 是准确的：它是**屏幕**尺寸，不是某个窗口的尺寸。
///   桌面也会被写入（主窗 = 1200×760）—— 但**消费方 `apply_android_overlay_frame`
///   是 `#[cfg(target_os = "android")]`** ⇒ 桌面这份值没有任何读取者。
static SCREEN_VIEWPORT: std::sync::OnceLock<std::sync::Mutex<Option<(f64, f64, f64)>>> =
    std::sync::OnceLock::new();

/// 非主窗（面板 / 菜单）在 Android 上的**设计尺寸**（CSS px，`tauri.conf.json` 是单源）。
#[cfg(target_os = "android")]
fn overlay_design_size(app: &tauri::AppHandle, label: &str) -> Option<(f64, f64)> {
    app.config()
        .app
        .windows
        .iter()
        .find(|w| w.label == label)
        .map(|w| (w.width, w.height))
}

/// 非主窗距**屏幕边缘**的留白（CSS px）。
#[cfg(target_os = "android")]
const OVERLAY_MARGIN_CSS: f64 = 16.0;
/// 面板与菜单之间的间距（CSS px）。
#[cfg(target_os = "android")]
const OVERLAY_GAP_CSS: f64 = 8.0;

/// 算非主窗（`kmp-panel` / `kmp-ballmenu`）在 Android 上的 view 帧并落下去。
///
/// ── T42 · ③-2：锚点从「**球旁**」换成「**屏幕右下角**」──────────────────────
/// T34 的原策略是"贴球右侧 8px、垂直以球心对齐"—— 它的**前提是球在**。
/// master 已拍板"平板上不要球" ⇒ 那个锚**不存在了**（而且即便球窗还在，
/// 把面板摆在"一个看不见的球"旁边也毫无意义）。
///
/// 新策略：
///   · **面板** = 屏幕**右下角**，四周留 `OVERLAY_MARGIN_CSS`（右下 = 单手拇指可达区）
///   · **菜单** = 锚在**面板左侧** `OVERLAY_GAP_CSS`、**顶部与面板对齐**
///     （菜单总是"从面板派生"的东西，放它旁边最自然；面板不可见时这个位置仍**确定**）
///
/// ⚠ 位置**不记忆**（T40 §4.1 的降级版，指挥已认可）：平板上固定在右下角可预期，
///   且少一处跨端状态。将来要"记住上次位置"时再加存储（`kmp_dirs` 有 `ball_pos` 先例）。
/// ⚠ clamp 沿用 T34 的写法（`max(0)` 保证"屏幕比窗口还小"时左上不越界）。
/// ⚠ 数据源已与球**解耦**（T42 ③-1：屏幕视口改由主窗上报）⇒ 球窗删不删都不影响这里。
#[cfg(target_os = "android")]
fn apply_android_overlay_frame(app: &tauri::AppHandle, label: &str) {
    // ★ 2026-10-23（第 3 批 3.1）：**面板不再走这里**。
    //   它整个 view 已经被搬进独立的系统浮窗（`PanelOverlay.kt`），LayoutParams
    //   是 `WindowManager.LayoutParams` —— 再拿 `FrameLayout.LayoutParams` 去套
    //   既无效又可能把浮窗布局弄乱。面板的几何统一由
    //   `android_show_panel_overlay` / `panel_overlay_move` 负责。
    //   ⚠ 菜单（kmp-ballmenu）仍然留在这套「Activity 容器内小窗」的老路上。
    if label == "kmp-panel" {
        log("[WIN] kmp-panel 已改系统浮窗，跳过容器内落帧");
        return;
    }
    let Some((cw, ch)) = overlay_design_size(app, label) else {
        log(&format!("[WIN] {label} 配置里没有尺寸，几何跳过"));
        return;
    };
    let Some((dpr, vw, vh)) = SCREEN_VIEWPORT.get().and_then(|m| m.lock().ok().and_then(|g| *g))
    else {
        log(&format!("[WIN] {label} 屏幕视口未上报，几何跳过"));
        return;
    };
    let (pw, ph) = ((cw * dpr).round() as i32, (ch * dpr).round() as i32);
    let (sw, sh) = ((vw * dpr) as i32, (vh * dpr) as i32);
    let pad = (OVERLAY_MARGIN_CSS * dpr) as i32;
    let gap = (OVERLAY_GAP_CSS * dpr) as i32;

    // 面板锚点 = 右下角；菜单锚点 = 面板左侧 + 顶部对齐面板。
    let (panel_w, panel_h) = overlay_design_size(app, "kmp-panel")
        .map(|(w, h)| (((w * dpr).round() as i32), ((h * dpr).round() as i32)))
        .unwrap_or((0, 0));
    let (panel_x, panel_y) = (sw - pad - panel_w, sh - pad - panel_h);
    let (mut x, mut y) = if label == "kmp-ballmenu" {
        (panel_x - gap - pw, panel_y)
    } else {
        (panel_x, panel_y)
    };
    x = x.clamp(0, (sw - pw).max(0));
    y = y.clamp(0, (sh - ph).max(0));
    let ok = wry::set_webview_frame(label, x, y, pw, ph);
    log(&format!(
        "[WIN] {label} 帧 css={cw:.0}x{ch:.0} phys=({x},{y},{pw}x{ph}) wry_ok={ok}"
    ));
}

// ── 2026-10-23（第 3 批 3.1/3.4）：面板改「真系统浮窗」的几何与拖动 ──────────
// 背景：面板原先是 Activity 那个 FrameLayout 里的一层 view（见
// `panel_overlay_jni.rs` 文件头）⇒ 显示面板必然把主界面拽到前台。
// 现在它被搬进独立 `TYPE_APPLICATION_OVERLAY` 窗口（Kotlin: `android-app/PanelOverlay.kt`），
// 位置尺寸由**这里**算、由 `panel_overlay_jni::show(...)` 落下去。
//
// ⚠ 这就是对 `apply_android_overlay_frame` 里那句「位置**不记忆**（T40 §4.1 的降级版）」
//   的正式推翻：master 2026-10-23 明确要求「面板必须能随意拖动，不能固定在右下角」。
//   拖动期间的当前位置记在 `ANDROID_PANEL_RECT`（内存），松手时写进
//   `kmp_dirs::save_panel_pos`（跨启动记住）。
/// 面板浮窗在 Android 上的当前矩形 `(x, y, w, h)`，**物理像素**。
///
/// 语义：`None` = 还没摆过（第一次打开，按默认右下角算）；
/// 拖动期间由 `panel_overlay_move` 更新；显隐与重启都不清它。
#[cfg(target_os = "android")]
static ANDROID_PANEL_RECT: std::sync::OnceLock<std::sync::Mutex<Option<(i32, i32, i32, i32)>>> =
    std::sync::OnceLock::new();

/// 面板浮窗当前矩形（进程内缓存）。
#[cfg(target_os = "android")]
fn android_panel_rect() -> Option<(i32, i32, i32, i32)> {
    ANDROID_PANEL_RECT
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| *g))
}

#[cfg(target_os = "android")]
fn set_android_panel_rect(r: (i32, i32, i32, i32)) {
    if let Ok(mut g) = ANDROID_PANEL_RECT.get_or_init(Default::default).lock() {
        *g = Some(r);
    }
}

/// 算面板浮窗**首次**该摆在哪：优先用户上次拖到的地方，否则右下角。
///
/// 返回 `(x, y, w, h)` 物理像素；屏幕视口还没上报时返 `None`（调用方重试）。
///
/// ⚠ 位置记忆带**屏幕尺寸校验**：存的位置若跟当前屏幕对不上（换屏 / 转方向 /
///   分屏改变了可用区域），丢弃旧位置回右下角 —— 否则面板会被放到屏外，
///   用户看到的是「面板打不开」，而且自己无法恢复。
#[cfg(target_os = "android")]
fn android_panel_default_rect(app: &tauri::AppHandle) -> Option<(i32, i32, i32, i32)> {
    let (cw, ch) = overlay_design_size(app, "kmp-panel")?;
    let (dpr, vw, vh) =
        SCREEN_VIEWPORT.get().and_then(|m| m.lock().ok().and_then(|g| *g))?;
    let (pw, ph) = ((cw * dpr).round() as i32, (ch * dpr).round() as i32);
    let (sw, sh) = ((vw * dpr) as i32, (vh * dpr) as i32);
    let pad = (OVERLAY_MARGIN_CSS * dpr) as i32;
    let (def_x, def_y) = (sw - pad - pw, sh - pad - ph);
    let (x, y) = match kmp_dirs::load_panel_pos() {
        Some((sx, sy, ssw, ssh)) if ssw == sw && ssh == sh => {
            log(&format!("[PANEL] 恢复上次位置 ({sx},{sy})"));
            (sx, sy)
        }
        Some((sx, sy, ssw, ssh)) => {
            log(&format!(
                "[PANEL] 上次位置 ({sx},{sy}) 存于 {ssw}x{ssh}，当前屏幕 {sw}x{sh} ⇒ 丢弃，回右下角"
            ));
            (def_x, def_y)
        }
        None => (def_x, def_y),
    };
    Some((
        x.clamp(0, (sw - pw).max(0)),
        y.clamp(0, (sh - ph).max(0)),
        pw,
        ph,
    ))
}

/// 把面板浮窗摆到「当前位置」（无则算默认位置）并让它可见。
///
/// ⚠ 必须容忍「面板 WebView 还没挂上」：窗口是在启动时由 Tauri 依次创建的，
///   而 `PanelOverlay.attach` 只能从 `onWebViewCreate` 那条钩子拿到 view。
///   冷启动后马上长按悬浮球就可能撞上这个窗口期 ⇒ 这里**重试**而不是放弃
///   （放弃就是 master 最恨的「点了没反应」）。约 4 秒后仍不行才报错。
#[cfg(target_os = "android")]
fn android_show_panel_overlay(app: &tauri::AppHandle) {
    let rect = android_panel_rect()
        .or_else(|| android_panel_default_rect(app))
        .or_else(|| {
            // 屏幕视口没上报：用上次记的位置（不等屏幕校验）兜底，至少别什么都不做。
            kmp_dirs::load_panel_pos().map(|(x, y, _w, _h)| (x, y, 0, 0)).filter(|r| r.2 > 0)
        });
    let Some((x, y, w, h)) = rect else {
        log("[PANEL] ⚠ 屏幕视口未上报且无历史位置 ⇒ 面板浮窗本次摆不出来");
        return;
    };
    if w <= 0 || h <= 0 {
        log("[PANEL] ⚠ 面板尺寸算不出来 ⇒ 浮窗本次摆不出来");
        return;
    }
    set_android_panel_rect((x, y, w, h));
    std::thread::spawn(move || {
        for attempt in 0..20 {
            match panel_overlay_jni::show(x, y, w, h) {
                Ok(true) => {
                    log(&format!(
                        "[PANEL] 浮窗已显示 ({x},{y}) {w}x{h}（第 {} 次）",
                        attempt + 1
                    ));
                    return;
                }
                Ok(false) => {
                    // 面板 WebView 还没交给 PanelOverlay（窗口刚建）⇒ 200ms 后再试。
                    if attempt == 0 {
                        log(&format!(
                            "[PANEL] 面板 WebView 尚未挂上，等它（重试 {attempt}/20）"
                        ));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                Err(e) => {
                    log(&format!("[PANEL] ❌ 浮窗显示失败：{e}"));
                    return;
                }
            }
        }
        log("[PANEL] ❌ 重试 20 次（约 4 秒）面板 WebView 仍未挂上 ⇒ 这次打不开");
    });
}

/// 写入**屏幕视口**缓存 `(dpr, innerWidth, innerHeight)`（CSS px）。
///
/// T42 · ③-1：**两个上报源共用**这一份写入口 ——
///   · `t03-ball-dims`（球页，T34 原有）
///   · `t03-screen-dims`（**主窗**，T42 新增；球被移除后靠它）
/// 幂等：谁后到谁覆盖（两者报的是同一个屏幕，值应当一致）。
///
/// ⚠ 校验 `> 0`：`innerWidth/innerHeight` 在窗口还没布局时可能是 0 —— 写进去会让
///   `apply_android_overlay_frame` 用 0 去算 clamp（`sw - pw` 变负数）⇒ 面板被夹到屏外。
///   ⇒ **宁可保留旧值，也不要用一个 0 覆盖它**。
fn write_screen_viewport(src: &str, dims: &serde_json::Value) {
    let w = dims.get("innerWidth").and_then(|v| v.as_f64());
    let h = dims.get("innerHeight").and_then(|v| v.as_f64());
    let d = dims.get("dpr").and_then(|v| v.as_f64());
    match (w, h, d) {
        (Some(w), Some(h), Some(d)) if w > 0.0 && h > 0.0 && d > 0.0 => {
            if let Ok(mut g) = SCREEN_VIEWPORT.get_or_init(Default::default).lock() {
                *g = Some((d, w, h));
            }
            log(&format!(
                "[WIN] 屏幕视口 ← {src}: {w:.0}×{h:.0} @dpr{d}"
            ));
        }
        _ => log(&format!(
            "[WIN] ⚠ 屏幕视口 ← {src}: 字段缺失或非正数（w={w:?} h={h:?} dpr={d:?}），已忽略"
        )),
    }
}

/// 取主窗口；**不存在就按配置重建**（2026-10-21）。
///
/// 为什么必须重建而不是只 `if let Some(...)`：
///   主窗口一旦被真销毁，`get_webview_window("app")` 永远返回 `None`
///   ⇒ 托盘、悬浮球、热键三条唤醒路径会**全部**退化成静默空操作
///   （master 实测：关掉主页面后图标与快捷键全都打不开）。
///   本函数把「取窗口」变成**有兜底的唯一出口**，三处调用点因此一并得救。
///
/// 重建后默认是可见的（`build()` 会 show）；这里再补一次 `show()+set_focus()`
/// 是为了覆盖「隐藏状态下重建」的路径。
/// 托盘图标的固定 id —— `set_locale` 靠它把托盘找回来重设 tooltip。
pub const TRAY_ID: &str = "kmp-tray";

/// 托盘三项菜单项的句柄（只为了**改文字**而存在）。
///
/// 为什么必须留着：`MenuItem::set_text` 是唯一能改已建菜单项文字的入口，
/// 而 `MenuItem` 只能从建它的地方拿到。tray 一旦 `.build()`，菜单内部是
/// muda 的原生对象，没法按 id 反查回来（`Menu::items()` 能列，但要再匹配
/// `MenuId`、且拿到的是 `MenuItemKind` 枚举 —— 比留三个句柄啰嗦得多）。
///
/// `MenuItem` 内部是 `Arc<MenuItemInner>`，且 tauri 显式实现了
/// `unsafe impl Send/Sync`（`tauri-2.11.5/src/menu/mod.rs:90-91`），
/// 所以能安全地放进 `app.manage()`。
#[cfg(windows)]
pub struct TrayItems {
    pub menu: Menu<tauri::Wry>,
    pub open_cards: MenuItem<tauri::Wry>,
    pub settings: MenuItem<tauri::Wry>,
    pub quit: MenuItem<tauri::Wry>,
}

/// 建出托盘菜单（三项 + 各自的文字）。**建菜单和改文字共用这一个函数** ——
/// 两处各写一遍是"启动时中文、换语言后一半英文"的来源。
#[cfg(windows)]
fn build_tray_menu(
    app: &tauri::AppHandle,
    lang: crate::ui_text::Lang,
) -> Result<TrayItems, Box<dyn std::error::Error>> {
    // 菜单项 id（`cards`/`settings`/`quit`）是**内部路由标识**，不随语言变 ——
    // 改了它就要同步改 `.on_menu_event` 的 match 臂，漏改就是"点了没反应"。
    let open_cards = MenuItem::with_id(app, "cards", lang.tray_open_cards(), true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", lang.tray_settings(), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", lang.tray_quit(), true, None::<&str>)?;
    let menu = Menu::new(app)?;
    menu.append(&open_cards)?;
    menu.append(&settings)?;
    menu.append(&quit)?;
    Ok(TrayItems {
        menu,
        open_cards,
        settings,
        quit,
    })
}

/// 当前生效的界面语种（`settings.json` 里 `study_locale.locale` 那一格）。
///
/// ⚠ 存的是 `system` 时**认不出用户系统语言** —— 那套解析在前端
/// （`navigator.language` → 8 档闭集，见 `src/app/locale.ts::resolveLocale`）。
/// 在这里再实现一遍要新增 `windows-sys` 的 `Win32_Globalization` feature，
/// 还得让两套规则永远一致 —— 那是第二个真源。所以 `system` 一律先按中文建，
/// 前端启动完立刻调 `ui_retranslate` 纠正（`src/main.ts` 里 await 之后那一句）。
fn stored_ui_lang() -> crate::ui_text::Lang {
    let code = crate::settings::load_settings()
        .ok()
        .and_then(|m| m.get("study_locale").cloned())
        .and_then(|v| v.get("locale").and_then(|x| x.as_str()).map(str::to_string))
        .unwrap_or_default();
    crate::ui_text::Lang::parse(&code)
}

/// 语言变了之后，把 Rust 侧画的东西全部重设一遍（托盘三项文字 / 托盘 tooltip /
/// 三个小窗标题）。
///
/// 由前端在 `setLocale()` **成功之后、重载之前**调用（`src/app/locale.ts`）。
/// 靠的是前端算好的 `LocaleCode` —— `system` 在前端就已解析成具体语种。
///
/// 各步单独 `log` 失败原因、**不提前 return**：三处互不依赖，一处失败不该
/// 让另外两处保持旧语言（那正是"半中半英"的来源）。
#[tauri::command]
fn ui_retranslate(app: tauri::AppHandle, locale: String) {
    let lang = crate::ui_text::Lang::parse(&locale);
    crate::log(&format!("[i18n] 重设 Rust 侧界面文案 → {locale}"));

    #[cfg(windows)]
    {
        // ① 托盘三项文字
        if let Some(items) = app.try_state::<TrayItems>() {
            for (item, text, what) in [
                (&items.open_cards, lang.tray_open_cards(), "打开卡片"),
                (&items.settings, lang.tray_settings(), "设置"),
                (&items.quit, lang.tray_quit(), "退出"),
            ] {
                if let Err(e) = item.set_text(text) {
                    crate::log(&format!("[i18n] 托盘「{what}」改文字失败: {e}"));
                }
            }
        } else {
            crate::log("[i18n] 没有托盘句柄（非 Windows 或托盘未建），跳过托盘菜单");
        }

        // ② 托盘 tooltip
        if let Some(tray) = app.tray_by_id(TRAY_ID) {
            let tip = lang.tray_tooltip(&crate::settings::hotkey_text(), env!("KMP_BUILD_COMMIT"));
            if let Err(e) = tray.set_tooltip(Some(tip)) {
                crate::log(&format!("[i18n] 托盘 tooltip 改文字失败: {e}"));
            }
        } else {
            crate::log("[i18n] 按 id 找不到托盘图标，跳过 tooltip");
        }
    }

    // ③ 三个小窗标题。
    //    ⚠ `app` 主窗标题**保持 KMP 不翻**：它是产品名，翻了就变成另一个应用。
    //    ⚠ `kmp-ball` 的标题在 `app_shell::refit_frameless` 里已被 `clear_title`
    //      清空（那颗球旁边不许出现汉字，见那里的注释）。这里仍然设一次 ——
    //      清空是"视觉收尾"，而标题本身是 Alt+Tab / 无障碍读到的字符串，
    //      两者不是一回事，不该靠"反正看不见"来省这一步。
    for (label, title) in [
        ("kmp-ball", lang.win_title_ball()),
        ("kmp-panel", lang.win_title_panel()),
        ("kmp-ballmenu", lang.win_title_ballmenu()),
    ] {
        match app.get_webview_window(label) {
            Some(w) => {
                if let Err(e) = w.set_title(title) {
                    crate::log(&format!("[i18n] 窗口 {label} 改标题失败: {e}"));
                }
            }
            None => crate::log(&format!("[i18n] 窗口 {label} 不存在，跳过标题")),
        }
    }
}

fn ensure_main_window(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window("app") {
        return Some(w);
    }
    log("[WIN] 主窗口已不存在 ⇒ 按配置重建");
    let cfg = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "app")
        .cloned();
    let cfg = cfg?;
    let builder = match tauri::WebviewWindowBuilder::from_config(app, &cfg) {
        Ok(b) => b,
        Err(e) => {
            log(&format!("[WIN] 主窗口重建：配置无效 {e}"));
            return None;
        }
    };
    match builder.build() {
        Ok(w) => {
            let _ = w.show();
            let _ = w.set_focus();
            log("[WIN] 主窗口重建完成");
            Some(w)
        }
        Err(e) => {
            log(&format!("[WIN] 主窗口重建失败: {e}"));
            None
        }
    }
}

/// 设置窗口显隐（**唯一出口** —— 别再直接调 `window.show()/hide()`）。
pub fn win_set_visible(app: &tauri::AppHandle, label: &str, visible: bool) {
    // ★ 2026-10-21：主窗被销毁后，热键/托盘唤不回来。
    //   原实现走到下面 else 分支只记一行日志就 `return` ⇒ 静默失效。
    //   现在「取窗口」带兜底：没了就按配置重建。
    //   ⚠ 只对主窗兜底 —— 球/面板/菜单是**常驻窗口**，重建它们反而是副作用。
    let found = if label == "app" {
        ensure_main_window(app)
    } else {
        app.get_webview_window(label)
    };
    if let Some(w) = found {
        // desktop：与原行为逐字一致（这两个调用在 Android 上是 no-op）
        if visible {
            let _ = w.show();
            // ★ 2026-10-22：show() 会经 tao 的 apply_diff 把 WS_CAPTION 写回来，
            //   带标题栏样式的窗口要服从系统最小跟踪尺寸（本机 SM_CXMINTRACK=170 物理），
            //   还会被 DWM 画边框 + 投影 ⇒ 悬浮球外面多出一圈“巨大的透明方框”。
            //   所以「显示之后」立刻再摘一次边框（为什么不能只做一次，见 app_shell 里的长注释）。
            #[cfg(desktop)]
            app_shell::refit_frameless(app, label);
            // ★ 2026-10-23：show() 之后还要核一次**真实置顶位**。
            //   原因见 app_shell::ensure_topmost 的长注释 —— tao 记账说"已置顶"就一条
            //   Win32 都不发，而真实位会因圈选覆盖层/全屏应用等原因丢掉，之后
            //   再怎么置顶都是空操作（master 报的「悬浮窗卡住，显示不到最上层」）。
            //   相符时此调用无副作用，所以挂在这个唯一出口上最省心。
            #[cfg(desktop)]
            app_shell::ensure_topmost(app, label, &w);
        } else {
            let _ = w.hide();
        }
    } else {
        log(&format!("[WIN] {label} 窗口不存在，显隐({visible})丢弃"));
        return;
    }
    if let Ok(mut g) = win_visible_state().lock() {
        g.insert(label.to_string(), visible);
    }
    #[cfg(target_os = "android")]
    {
        // ★ 2026-10-23（第 3 批 3.1）：面板走自己的浮窗通道，不再用 wry 的容器内显隐。
        //   原因：它的 view 已经搬进 `TYPE_APPLICATION_OVERLAY` 窗口
        //   （`PanelOverlay.kt`），`wry::set_webview_visible` 调的是
        //   `webview.setVisibility(...)` ——对已摘下来的 view 仍有效，但显隐时机
        //   必须与「浮窗是否已加入」对齐，否则会出现"状态说可见、屏幕上没有"。
        if label == "kmp-panel" {
            if visible {
                android_show_panel_overlay(app);
            } else if let Err(e) = panel_overlay_jni::hide() {
                log(&format!("[PANEL] ❌ 浮窗收起失败：{e}"));
            }
        } else {
            if !wry::set_webview_visible(label, visible) {
                log(&format!(
                    "[WIN] {label} wry 通道未就绪（无 activity），显隐未生效"
                ));
            }
            // T34：非主窗打开时同步几何（设计尺寸 + 右下角定位，不是全屏）
            if visible && label == "kmp-ballmenu" {
                apply_android_overlay_frame(app, label);
            }
        }
    }
    log(&format!(
        "[WIN] {label} → {}",
        if visible { "VISIBLE" } else { "GONE" }
    ));
}

/// 读窗口显隐：desktop 同原行为；Android 用自持状态（缺省 true = WebView 默认可见）。
pub fn win_is_visible(app: &tauri::AppHandle, label: &str) -> bool {
    #[cfg(not(target_os = "android"))]
    {
        app.get_webview_window(label)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(false)
    }
    #[cfg(target_os = "android")]
    {
        let _ = app;
        win_visible_state()
            .lock()
            .ok()
            .and_then(|g| g.get(label).copied())
            .unwrap_or(true)
    }
}


// ── 全局 tokio runtime（流式判读 async 任务调度）+ 豆包悬浮窗 ──
/// T01：初始化 V2 存储底座（SQLite 打开 + 迁移建 7 表）。
/// 失败仅记日志不阻塞启动（判读/捕捉/浮窗链路不受影响）。
fn init_v2_storage() {
    match kmp_dirs::bind_database().and_then(|p| db::open(&p).map_err(|e| e.to_string())) {
        Ok(d) => {
 // T02：全局句柄提供给落库（selection/context_block）
            db::set_global(d);
            let tables = db::global().map(db::table_names).unwrap_or_default();
            log(&format!(
                "[STORAGE][v2] SQLite 已就绪 db={}",
                kmp_dirs::db_path().display()
            ));
            log(&format!(
                "[STORAGE][v2] 表清单({})={:?}",
                tables.len(),
                tables
            ));
        }
        Err(e) => log(&format!(
            "[STORAGE][v2] 初始化失败（跳过，不阻塞启动）: {}",
            e
        )),
    }
}

static KMP_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
/// 全进程**唯一**的 tokio runtime。
///
/// ⚠ `pub(crate)` 而不是私有（2026-10-21）：`study::explain::StreamingRegionVision`
///   需要 `block_on` 驱动流式判读。另起一个 runtime 会得到两条独立的 IO 线程池，
///   既浪费又让"取消判读"这类跨线程标记的语义变模糊 —— 所以统一走这一个。
pub(crate) fn kmp_runtime() -> &'static tokio::runtime::Runtime {
    KMP_RUNTIME
        .get_or_init(|| tokio::runtime::Runtime::new().expect("[KMP] tokio runtime 创建失败"))
}

// ─────────────────────────────────────────────
// 检索前置规划（圈选改造 B7）：让判读模型先出检索词，再交给 websearch 编排
// ─────────────────────────────────────────────

/// 兜底开关①：置 false ⇒ 规划恒 None ⇒ 编排退化为 1 轮 `extract_query`，**逐字回到改造前**。
/// 什么时候该关：日志里 `[SEARCH][plan] ok=false` 占比 >20%，或出现「规划…panic」。
const PLAN_ENABLED: bool = true;
/// 规划硬上限（从 30s 总预算里扣，见调用点）。
const PLAN_BUDGET_MS: u64 = 5000;
/// 规划输出上限。**不用 256**：推理模型的思维链与正文共享这份预算，256 在非 deepseek
/// 供应商上会被思维链吃空 ⇒ 规划恒失败 ⇒ 每次白付一次超时再回落。
const PLAN_MAX_TOKENS: u32 = 512;

/// 让模型出检索词。返回 None = 规划失败/被禁用 ⇒ 编排回落 `extract_query`（不比改造前差）。
///
/// 为什么必须**流式**收流：`openai_complete` 不检查取消标记、单次最坏阻塞到 timeout(≥15s)，
/// 用户按 ESC 后还要等满；而 `stream_openai_async` 的循环每 200ms 查一次 `is_judge_cancel()`。
///
/// 为什么必须 `kmp_runtime().block_on`：该 future 里有 `tokio::spawn` 与 `tokio::time::sleep`，
/// 换 `futures::executor::block_on` 会 panic（no reactor running）。
fn plan_search_queries(
    evidence: &str,
    image: Option<&str>,
) -> Option<crate::websearch::PlannedQueries> {
    if !PLAN_ENABLED {
        return None;
    }
    // 纯图圈选（无文字）**照样要规划**，但**必须把图带上**：那时截图是唯一信息来源。
    // 不按 evidence 为空早退；也不因"图太大"省掉它 —— 省掉的代价是每次白付一次超时。
    if tokio::runtime::Handle::try_current().is_ok() {
        // block_on 在 runtime 上下文里会 panic("cannot start a runtime from within a runtime")。
        // 判读线程是裸 std::thread，正常走不到这里；万一将来被搬进 async，宁可降级也不炸。
        log("[SEARCH][plan] 跳过：调用点位于 async 上下文（block_on 不安全）⇒ 回落 extract_query");
        return None;
    }
    let has_image = image.is_some();
    let prompt = kmp_judge::search_plan_prompt_block(evidence, has_image);
    let img = image.map(|s| s.to_string());
    let t0 = Instant::now();
    let fut = async move {
        let mut s = kmp_judge::stream_plan(prompt, PLAN_MAX_TOKENS, img).await;
        let mut full = String::new();
        let mut err: Option<String> = None;
        loop {
            let next = s.next();
            tokio::pin!(next);
            let tick = async {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                kmp_judge::is_judge_cancel()
            };
            tokio::pin!(tick);
            tokio::select! {
                biased;
                cancelled = &mut tick => {
                    if cancelled {
                        return Err("cancelled".to_string());
                    }
                }
                item = &mut next => match item {
                    None => break,
                    Some(ch) => {
                        if ch.is_error {
                            err = Some(ch.text.clone());
                        } else if !ch.text.is_empty() {
                            full.push_str(&ch.text);
                        }
                        if ch.done {
                            break;
                        }
                    }
                },
            }
        }
        if full.trim().is_empty() {
            Err(err.unwrap_or_else(|| "empty".into()))
        } else {
            Ok(full)
        }
    };
    // catch_unwind 不是洁癖：block_on 的 panic 会**直接终结判读线程**，用户看到侧栏永远停在
    // 「正在判读」。而"规划失败"按口径必须不比改造前差 ⇒ 这里必须把它吞掉并降级。
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        kmp_runtime().block_on(async {
            match tokio::time::timeout(std::time::Duration::from_millis(PLAN_BUDGET_MS), fut).await {
                Ok(Ok(raw)) => Ok(raw),
                Ok(Err(e)) => Err(e),
                Err(_) => Err("timeout".to_string()),
            }
        })
    }));
    let ms = t0.elapsed().as_millis();
    match res {
        Ok(Ok(raw)) => match kmp_judge::parse_search_plan(&raw) {
            Some(plan) => {
                let primary = plan.search_queries.first().cloned().unwrap_or_default();
                log(&format!(
                    "[SEARCH][plan] ok=true elapsed_ms={ms} primary=\"{primary}\" alts={} intent=\"{}\"",
                    plan.search_alternates.len(),
                    plan.search_intent.clone().unwrap_or_default()
                ));
                Some(crate::websearch::PlannedQueries {
                    primary,
                    alternates: plan.search_alternates,
                    intent: plan.search_intent,
                })
            }
            None => {
                log(&format!(
                    "[SEARCH][plan] ok=false err=parse elapsed_ms={ms} raw_chars={} ⇒ 回落 extract_query",
                    raw.chars().count()
                ));
                None
            }
        },
        Ok(Err(e)) => {
            log(&format!("[SEARCH][plan] ok=false err={e} elapsed_ms={ms} ⇒ 回落 extract_query"));
            None
        }
        Err(_) => {
            log("[SEARCH][plan] ok=false err=panic（已吞）⇒ 回落 extract_query");
            None
        }
    }
}

// 2026-09-22 判读交互改版（Q1=B）：**判读弹窗已彻底移除**。
// 原 `show_popup` / `popup_close` / `hide_popup_window` 三个函数随窗口一并删除 ——
// master：「我不想要这个判读的弹窗，毫无意义，应该在 kmp 会话弹窗里提示正在判读中」。
// 判读反馈现在全部走侧栏（`kmp-panel`）。

/// 流式驱动的结果（判读线程据此决定写卡/落库，或回落非流式；P0-1 单请求主路径）。
struct StreamRunOutcome {
    /// 流式是否完整结束（收到 done 且全文非空）
    ok: bool,
 /// 请求发起 → 第一个可见字符（P0-5 核心验收指标）
    first_token_ms: Option<u64>,
    chunks: usize,
    chars: usize,
    total_ms: u128,
    /// 完整流式正文（落库素材）
    full: String,
    /// 失败原因 / 摘要（单行日志）
    detail: String,
}

/// P0-3·3：判读失败的用户可读归因（面板展示；按错误特征分类，禁止只写"服务不可用"）。
/// 输入为 unified_judge 返回的原始错误串（含 attempt 汇总），按特征提取首要原因。
fn user_readable_judge_error(e: &str) -> String {
    let low = e.to_ascii_lowercase();
    // 【先于一切分类】「缺 Key」是**配置缺失**，不是故障。它本身已经是完整的三段式人话
    // （缺哪一家 / 为什么没动静 / 去点哪里），再套一层「判读失败：」会把那段话压成一句，
    // 读者反而看不出该去做什么。
    //
    // ⚠ 必须放在最前面：下面的特征表里有 "api http 401"，而真实错误串会把原始原因
    //   连同 attempt 汇总一起带上；先匹配表就可能漏掉这一支。
    // ⚠ 也不能整串返回：上游把它包成了 `API 判读失败: attempt0[15000ms,0msel]: <那句话>`，
    //   连 attempt 计数一起摆给用户看是把内部结构漏出去了。
    //
    // ── 判据为什么从「中文首尾」换成了 ASCII 标记（2026-12-07 · i18n P0-A5）──────
    // 改动前这里写的是 `e.find("判读模型用的是")` + `tail.find("就能正常判读了。")`，
    // 即**按中文串切句子**。文案一旦翻译，两个 find 全都 None ⇒ 走兜底 ⇒
    // 用户看到 `判读失败：API 判读失败: attempt0[15000ms,0msel]: <英文那句话>`，
    // 内部字段直接漏出去。而且这个失效**完全静默**：不 panic、不报错、只是变丑。
    // 现在判据是判读层打的 `[KMP_NO_KEY:judge]` / `[KMP_NO_KEY:search]`：
    // 它出现在错误串开头，切点位置明确，与文案语言无关。
    if kmp_judge::is_no_key_error(e) {
        return kmp_judge::strip_no_key_mark(e).to_string();
    }
    for (pat, msg) in [
        (
            "api http 401",
            "判读失败：API 返回 401（Key 无效或未通过鉴权），请在设置页检查判读 API Key",
        ),
        (
            "api http 403",
            "判读失败：API 返回 403（无权限/余额不足），请在服务商控制台确认额度",
        ),
        ("api http 429", "判读失败：API 限流（429），请稍后再试"),
        (
            "api http 400",
            "判读失败：API 返回 400（请求参数被拒），请检查模型名/Base URL 配置",
        ),
        (
            "api http 404",
            "判读失败：API 返回 404（模型或端点不存在），请检查判读模型名",
        ),
        ("api http 5", "判读失败：模型服务端错误（5xx），请稍后再试"),
        (
            "未找到 json 对象",
            "判读失败：模型未产出有效 JSON 回答（推理/输出预算问题），请稍后重试或更换模型",
        ),
        ("content 空", "判读失败：模型返回空内容"),
        ("响应非法", "判读失败：模型 API 响应格式异常"),
        ("超时", "判读失败：模型响应超时，请稍后重试"),
    ] {
        if low.contains(pat) {
            return msg.to_string();
        }
    }
    format!("判读失败：{e}") // 未命中分类时的兜底（仍带原因，不吞信息）
}

/// /八十七：用户中止本次判读（popup ESC/× 在「正在判读/正在输出」态调用）。
/// P0-1：不再立即隐藏弹窗 —— 前端先展示「正在取消…」反馈（约 600ms 后自行淡出），
/// 避免「按下无反馈」；此处只打点 + 置两层取消标记：
///   CANCEL_JUDGE   → 驱动等待/回落/写卡/落库守卫（main.rs）；
///   JUDGE_CANCEL   → 驱动流式 ≤200ms 断开、非流式 attempt 间跳过后继重试（judge_lib.rs）。
/// 【P0-3 ESC 后弹窗真正关闭最大等待（可预期）】
///   · 等待期 / 流式输出中：≤1s（≤200ms 断流 + 前端 600ms 淡出）；
///   · 视觉判读中（非流式当前 attempt）：≤20s（视觉预算 20000ms）；
///   · 回落纯文本重试中（当前 attempt）：≤10s（回落预算 10000ms），后继 attempt 全跳过。
#[tauri::command]
fn judge_abort() -> Result<(), String> {
    CANCEL_JUDGE.store(true, std::sync::atomic::Ordering::SeqCst);
    kmp_judge::set_judge_cancel(true);
    log(
        "[JUDGE][abort] 用户按下 ESC/×（请求层取消标记已置位：流式 ≤200ms、非流式 attempt 间生效）",
    );
    Ok(())
}

/// 语言学习模式：朗读一段英文（系统 SAPI5）。
///
/// 阶段 4（2026-12-08）。返回 `Err` 时前端**必须让用户看见** ——
/// 执行规范 §5：任何失败都要有界面痕迹，不许静默。
/// `slow = true` 走 0.6 倍速（SSML `<rate absspeed="-4">`，不改引擎全局语速）。
///
/// 返回 `Ok(Some(msg))` 表示「读了但降级了」（例如系统没有 en-US 音色，
/// 用默认音色念）。前端会把这个 `msg` 显示成一条会话内提示 —— 用户有权知道
/// 自己听到的口音不是词典音标对应的那个。
#[tauri::command]
fn lang_tts_speak(text: String, slow: Option<bool>) -> Result<Option<String>, String> {
    crate::lang::tts::speak(&text, slow.unwrap_or(false)).map_err(|e| {
        log(&format!("[LANG][tts][warn] 朗读失败：{e}"));
        e
    })
}

/// 语言学习模式：立刻停止朗读。切卡、关面板、连点第二次喇叭都调它。
///
/// 停止**永不返回错误**（`lang::tts::stop` 的注释解释了原因）。
#[tauri::command]
fn lang_tts_stop() {
    crate::lang::tts::stop();
}

/// 语言学习模式：重跑一次语言链路（「重查」「重试本句」「查这个候选词」）。
///
/// 为什么要有它：卡片本身刻意**不存原文**（存了体积翻倍，而圈选条就在
/// 界面上）。所以任何「再来一次」都需要前端把原文递回来。`tier` 缺省时
/// 由 `classify()` 重新判定 —— 前端传的是它自己看到的档位，但原文才是真源。
///
/// 立刻返回：链路本身要几秒到几十秒，命令里同步跑会把 IPC 通道占住，
/// 而它的事件本来就走 `emit`，前端无需等待返回值。
#[tauri::command]
fn lang_rerun(app: tauri::AppHandle, text: String, tier: Option<String>) -> Result<(), String> {
    let t = text.trim().to_string();
    if t.is_empty() {
        return Err("原文是空的，没法重跑".to_string());
    }
    let chosen = match tier.as_deref() {
        Some("word") => crate::lang::Tier::Word,
        Some("sentence") => crate::lang::Tier::Sentence,
        Some("passage") => crate::lang::Tier::Passage,
        _ => crate::lang::classify(&t),
    };
    log(&format!(
        "[LANG][rerun] tier={:?} chars={}",
        chosen,
        t.chars().count()
    ));
    // 在启动线程之前重置，避免抢在首条进度之前点停时被线程反向清掉。
    CANCEL_JUDGE.store(false, std::sync::atomic::Ordering::SeqCst);
    kmp_judge::set_judge_cancel(false);
    std::thread::spawn(move || {
        let o = crate::lang::run::run_lang_chain(app.clone(), t, chosen, "panel:lookup", None);
        log(&format!(
            "[LANG][rerun][done] ok={} chars={} err={:?}",
            o.ok, o.chars, o.error
        ));
        app_shell::settle_ball_state(&app);
    });
    Ok(())
}

/// 语言学习模式：补译长文里漏掉的那一句。
///
/// 为什么单独一条命令而不是重跑整批：用户已经等了几十秒才拿到其余句子，
/// 为了第 5 句再等一遍全部是不合理的。这里只发一次单句请求。
///
/// 成功后发 `t03-lang-sentence-fixed {index, dst}`，前端只替换那一行 ——
/// 不重建整张卡，用户已经读过的地方不会跳回顶部。
#[tauri::command]
fn lang_retry_sentence(
    app: tauri::AppHandle,
    src: String,
    index: usize,
) -> Result<(), String> {
    let s = src.trim().to_string();
    if s.is_empty() {
        return Err("这一句是空的，没法补译".to_string());
    }
    log(&format!(
        "[LANG][retry-sentence] index={} chars={}",
        index,
        s.chars().count()
    ));
    std::thread::spawn(move || {
        let p = crate::lang::prompt::passage_prompt(std::slice::from_ref(&s), &[]);
        // 复用长文那条链路（含取消、超时、错误归一），只是句子只有一行。
        match crate::lang::run::translate_one(app.clone(), &s, &p) {
            Ok(dst) => {
                let _ = app.emit_to(
                    "kmp-panel",
                    "t03-lang-sentence-fixed",
                    serde_json::json!({ "index": index, "dst": dst }),
                );
                log(&format!("[LANG][retry-sentence][ok] index={index}"));
            }
            Err(e) => {
                // 补译还是失败：**必须显形**，否则用户看到「重试」按钮点完没反应。
                log(&format!("[LANG][retry-sentence][warn] index={index} err={e}"));
                let _ = app.emit_to(
                    "kmp-panel",
                    "t03-lang-error",
                    serde_json::json!({ "index": index, "reason": format!("第 {} 句补译失败：{e}", index + 1) }),
                );
            }
        }
    });
    Ok(())
}

/// 语言学习模式：把一张卡存进 `_lang/`（阶段 6，2026-12-08）。
///
/// `source` 是圈选来源（`uia:selection` / `ocr:low` 之类），写进 frontmatter
/// 备查 —— 用户日后翻回一张卡时能知道当时是「真的选中了」还是「OCR 猜的」。
///
/// 复用已有词条时也返回实际到期日，避免把旧词一律显示成明天复习。
#[tauri::command]
fn lang_save_card(card: serde_json::Value, source: Option<String>) -> Result<serde_json::Value, String> {
    let parsed: crate::lang::LangCard = serde_json::from_value(card)
        .map_err(|e| format!("[LANG] 卡片数据不完整：{e}"))?;
    let src = source.unwrap_or_else(|| "uia:selection".to_string());
    match crate::lang::store::save(&parsed, &src) {
        Ok(p) => {
            let due = match parsed {
                crate::lang::LangCard::Word(_) => crate::lang::store::saved_due(&p),
                _ => None,
            };
            Ok(serde_json::json!({ "path": p.to_string_lossy(), "due": due }))
        }
        Err(e) => {
            log(&format!("[LANG][store][warn] 存卡失败：{e}"));
            Err(e)
        }
    }
}

/// 语言学习模式：到期的复习队列（`due <= 今天`，按逾期天数降序）。
#[tauri::command]
fn lang_review_queue() -> Result<Vec<crate::lang::store::ReviewItem>, String> {
    crate::lang::store::due_queue().map_err(|e| {
        log(&format!("[LANG][review][warn] 取队列失败：{e}"));
        e
    })
}

/// 语言学习模式：取回一张卡（复习翻面用）。
#[tauri::command]
fn lang_read_card(path: String) -> Result<crate::lang::LangCard, String> {
    crate::lang::store::read_card(&path)
}

/// 语言学习模式：复习评分。`remembered` 为真 → 间隔变长；否则明天再来。
#[tauri::command]
fn lang_grade_card(
    path: String,
    remembered: bool,
) -> Result<crate::lang::store::ReviewItem, String> {
    crate::lang::store::grade(&path, remembered).map_err(|e| {
        log(&format!("[LANG][review][warn] 评分失败：{e}"));
        e
    })
}

/// P0-2：等待流式结果期间输出进度反馈与处理取消。
/// - 每 500ms 轮询一次结果通道，同时每秒 emit popup-progress（「正在判读…已等待 N 秒」）并打点；
/// - 用户取消（popup ESC/× → judge_abort）→ 立即返回 None（调用方据此不回落、不写卡、不落库）；
/// - 预算耗尽（model_budget_ms）→ 返回 None（走回落非流式）；
/// - 结果到达后仍复查取消标记（防「done 瞬间用户取消」竞态）。
/// 【P0-3 ESC 后弹窗真正关闭最大等待（与 judge_abort / judge_lib 注释同源）】
///   · 本函数覆盖的等待期 / 流式输出中：≤1s（流式侧 ≤200ms 断 + 前端 600ms「正在取消…」淡出）；
///   · 视觉判读中（回落非流式当前 attempt）：≤15s；
///   · 回落重试中（当前 attempt）：≤10s，后继 attempt（3s×N）取消后全跳过。
/// 等流式结果，**并负责把悬浮球从 thinking 收口**（批 A1）。
///
/// 为什么收口放在这一层：本函数是"判读结束"的**唯一汇聚点** ——
/// 成功、用户取消、超预算、通道断开四条出口全在这里。放在这里，
/// 就**不可能**出现"某条出口忘了把球切回去"（那是靠记忆维持的约定，迟早漏）。
/// 内层逻辑原样保留在 `wait_stream_inner`，本函数只做"包一层 + 收口"。
fn wait_stream_with_progress(
    rx: std::sync::mpsc::Receiver<StreamRunOutcome>,
    budget_ms: u64,
    app: &tauri::AppHandle,
    judge_start: std::time::Instant,
) -> Option<StreamRunOutcome> {
    let out = wait_stream_inner(rx, budget_ms, app, judge_start);
    app_shell::settle_ball_state(app);
    out
}

fn wait_stream_inner(
    rx: std::sync::mpsc::Receiver<StreamRunOutcome>,
    budget_ms: u64,
    app: &tauri::AppHandle,
    judge_start: std::time::Instant,
) -> Option<StreamRunOutcome> {
    let wait_t0 = std::time::Instant::now();
    let mut last_emit_secs: u64 = 0;
    loop {
        if CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst) {
            log("[JUDGE][progress] 用户已中止：放弃本次流式结果（不回落、不写卡、不落库）");
            return None;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(500)) {
            Ok(o) => {
                if CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst) {
                    log("[JUDGE][progress] 结果到达时用户已中止：放弃本次判读");
                    return None;
                }
                return Some(o);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // 每秒发出一次用户可见的进度（secs 从判读开始计，覆盖联网检索 + 流式等待全程）
                let secs = judge_start.elapsed().as_secs();
                if secs > last_emit_secs {
                    last_emit_secs = secs;
                    // 前端组装「正在判读… 已等待 N 秒」；日志记录与用户可见内容一致的完整表述
                    let _ = app.emit_to(
                        "kmp-panel",
                        "t03-panel-progress",
                        &serde_json::json!({ "secs": secs }),
                    );
                    log(&format!("[JUDGE][progress] t={secs}s 用户可见=\"正在判读… 已等待 {secs} 秒\""));
                }
                if wait_t0.elapsed().as_millis() as u64 >= budget_ms {
                    log(&format!(
                        "[JUDGE][progress] t={}ms 流式等待超预算（预算 {budget_ms}ms），转回落",
                        wait_t0.elapsed().as_millis()
                    ));
                    return None;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                log("[JUDGE][progress] 流式通道断开，转回落");
                return None;
            }
        }
    }
}

/// 流式判读驱动：show popup → emit("popup-chunk") 逐 chunk → done。
/// P0-1：真流式使用自然语言 prompt（model_stream_prompt）并携带截图
/// （pkt.image_data_url 非空且视觉开启 → 多模态），一次请求边展示边收集。
/// P0-2：show_popup 成功即 emit popup-progress(secs=0，「正在判读…」) + 打点，
/// 保证「发起判读后 1 秒内用户可见反馈」。返回结果 channel：判读线程 recv_timeout 决定
/// 回落非流式（唯一入口，不产生双请求）。mock: true 时用内置假流（KMP_POPUP_SELFTEST）。
/// P0-4：把「相关记忆」召回进判读包（注入 prompt 的第 ② 段）。
///
/// 改动前：`recall::run_recall` 在判读/追后各跑一遍，`rr.hits` **只写日志就丢掉**，
/// 既有知识卡片从不进入 prompt —— KMP 的「长期记忆体系」只是写入体系。
/// 现在改为**发送前**召回并注入，判读与追问都能看见用户已有的相关卡片。
///
/// 纪律：查询串为空、DB 未就绪、无命中 → 一律不注入（不编造关联）；
/// 任何失败只记日志，绝不影响判读主链路。
///
/// ★ 主对话（`mainchat::run_ask`）也调这个函数 —— 它与圈选判读、面板追问共用
///   同一个召回口径，所以「主对话会不会想起我的旧卡片」的答案与圈选完全一致。
///   为此把可见性从私有放宽到 `pub(crate)`（不导出到 crate 外）。
pub(crate) fn attach_memory(pkt: &mut kmp_judge::JudgeContextPacket, query: &str) {
 // M11：接上设置项 `auto_recall`（默认 true）。
    // 改动前该开关只存在于设置页，Rust 侧从不读取 —— 关掉它照样注入相关记忆。
    if !crate::settings::auto_recall_enabled() {
        log("[MEM] 自动召回已关闭（设置 auto_recall=false）→ 不注入相关记忆");
        return;
    }
    let q = query.trim();
    if q.is_empty() {
        // 圈选改造 B4/B6：文字证据为空是**正常态**（本地认字关闭 + 没有选中文本）。
        // 必须留痕 —— 否则用户看到「这次没带记忆」会以为记忆功能坏了。
        log("[MEM] 无文字证据 ⇒ 不召回相关记忆（本次只有截图）");
        return;
    }
    let Some(db) = crate::db::global() else {
        return;
    };
 // M11：条数取设置项 `recall_top_k`（不再硬编码 MEMORY_TOP_N）
    let top_k = crate::settings::recall_top_k();
    let r = recall::recall_db(db, q, top_k);
    if !r.degraded.is_empty() {
        log(&format!("[MEM] {}", r.degraded));
    }
    match recall::render_memory_block(&r) {
        Some(block) => {
            log(&format!(
                "[MEM] 注入相关记忆 hits={} 向量候选={} query_chars={}",
                r.hits.len(),
                r.embedded_candidates,
                q.chars().count()
            ));
            crate::evt::push(
                "mem",
                "recall",
                true,
                0,
                &format!("hits={} emb={}", r.hits.len(), r.embedded_candidates),
            );
            pkt.memory_block = Some(block);
        }
        None => log(&format!(
            "[MEM] 无相关记忆（不注入、不编造）向量候选={}",
            r.embedded_candidates
        )),
    }
}

fn run_popup_stream(
    app: tauri::AppHandle,
    pkt: kmp_judge::JudgeContextPacket,
    mock: bool,
) -> std::sync::mpsc::Receiver<StreamRunOutcome> {
    run_capture_stream(app, pkt, mock, 0)
}

#[derive(serde::Serialize, Clone)]
struct CaptureChunk<'a> {
    capture_id: u64,
    #[serde(flatten)]
    chunk: &'a kmp_judge::StringChunk,
}

fn run_capture_stream(
    app: tauri::AppHandle,
    pkt: kmp_judge::JudgeContextPacket,
    mock: bool,
    capture_id: u64,
) -> std::sync::mpsc::Receiver<StreamRunOutcome> {
    let (tx, rx) = std::sync::mpsc::channel::<StreamRunOutcome>();
    // 2026-09-22 判读交互改版：原来这里会 `show_popup` 并在失败时直接返回错误结果。
    // 现在没有独立弹窗了（反馈面是侧栏，由调用方在判读开始时就打开），故该分支整体删除。
 // P0-2：给出首批进展反馈（secs=0），并打点（可观测证据）。
    let _ = app.emit_to(
        "kmp-panel",
        "t03-panel-progress",
        &serde_json::json!({ "secs": 0, "msg": "正在判读…" }),
    );
    log("[JUDGE][progress] t=0s 用户可见=\"正在判读…\"（弹窗已显示，发起判读后立即可见）");
    // ── 批 A1：thinking 起点 ──────────────────────────────────────────────
    // 这是判读的**唯一入口**（主链路与追问链路都经此），所以球态在这里切 thinking
    // 就覆盖了全部发起路径；收口统一在 `wait_stream_with_progress`。
    // 放在这里而不是调用方：调用方有两处，放两处就会漂移。
    app_shell::emit_ball_state(&app, "thinking");
    let source_label = {
        let ji = kmp_judge::normalize(&pkt);
        match kmp_judge::TextSource::None {
            _ => match ji.text_source {
                kmp_judge::TextSource::Uia => "uia",
                kmp_judge::TextSource::Ocr => "ocr",
                kmp_judge::TextSource::None => "none",
            }
            .to_string(),
        }
    };
    // 仅 mock 分支用 t0 计时（真流式从请求发起 t_req 起计，见下方 async）
    let t0 = Instant::now();
 // P0-1：流式主路径用自然语言 prompt（不要求 JSON），截图由 image_data_url 随流携带
 // P1-5：输入侧预算门控 —— 超软上限按阶梯降级（丢检索材料 → 压历史）；
    // 超硬上限则不发送请求并给出可读原因（避免必然失败的空往返 + 让原因可归因）。
 // P0-4：先把「相关记忆」召回进包，再构造 prompt（记忆块是模板第 ② 段）。
    // 查询串 = 本次圈选的证据文本（首轮无 verdict 可用）。
    let mut pkt = pkt;
    let mem_query = kmp_judge::normalize(&pkt).text.clone().unwrap_or_default();
    attach_memory(&mut pkt, &mem_query);

    let budgeted = kmp_judge::model_stream_prompt_budgeted(&pkt, &[], kmp_judge::PROMPT_MAX_CHARS);
    if !budgeted.degraded.is_empty() {
        log(&format!(
            "[PROMPT][budget] source=judge_stream chars={} {}",
            budgeted.chars,
            budgeted.degraded_text()
        ));
        crate::evt::push(
            "prompt",
            "budget_degraded",
            false,
            0,
            &budgeted.degraded_text(),
        );
    }
    if budgeted.over_hard {
        let msg = format!(
            "本次圈选内容过大，超出上下文预算（{} 字 > {}），已跳过本次判读",
            budgeted.chars,
            kmp_judge::PROMPT_HARD_MAX_CHARS
        );
        log(&format!("[PROMPT][budget] source=judge_stream over_hard {msg}（未发送请求）"));
        crate::evt::push("prompt", "too_long", false, 0, &msg);
        // 用户可见：popup 以错误分片显示原因（不静默；错误分片由 P0-A 保证不进 full）
        let _ = app.emit_to(
            "kmp-panel",
            "popup-chunk",
            &serde_json::json!({ "capture_id": capture_id, "text": msg, "done": true, "is_error": true }),
        );
        let _ = tx.send(StreamRunOutcome {
            ok: false,
            first_token_ms: None,
            chunks: 0,
            chars: 0,
            total_ms: 0,
            full: String::new(),
            detail: format!("prompt-over-budget: {} chars", budgeted.chars),
        });
        return rx;
    }
    let prompt = budgeted.prompt;
 // P0-3：视觉开关开启且带图 → 多模态流式；否则纯文本（stream_judge 内按 1536/1024 分档）
    let stream_img = pkt.image_data_url.clone();
    let rt = kmp_runtime();
    let app2 = app.clone();
    if mock {
        let mut first_chunk_ms: Option<u64> = None;
        let mut chunk_count = 0usize;
        let mut full = String::new();
        let tx_s = tx.clone();
        // mock 流：200 字假回答分 6 段，段间 60ms
        log("[STREAM][phase=mock] 注入 mock 流（200 字，非网络）");
        let mocks = [
            "这是一个用于验收流式判读的模拟回答。",
            "第一段讲要点：豆包悬浮窗三态为 loading、streaming 与 done。",
            "第二段讲要点：流式采用 SSE 按 data: 解包，逐 chunk 推送。",
            "第三段讲要点：写卡时 answer 落正文、judgement 等仍落 frontmatter。",
            "第四段总结：首字延迟依赖真模型，本 mock 仅验证链路与 DOM 三态。",
            "（mock 结束，真实回答由 DeepSeek/Ollama 流式生成。）",
        ];
        rt.spawn(async move {
            for (i, seg) in mocks.iter().enumerate() {
                if i == 0 && first_chunk_ms.is_none() {
                    first_chunk_ms = Some(t0.elapsed().as_millis() as u64);
                    log(&format!(
                        "[STREAM][phase=first-chunk] cold_ms={}",
                        first_chunk_ms.unwrap()
                    ));
                }
                chunk_count += 1;
                full.push_str(seg);
                if let Err(e) = app2.emit(
                    "popup-chunk",
                    &kmp_judge::StringChunk {
                        text: seg.to_string(),
                        done: false,
                        source: None,
                        is_error: false,
                    },
                ) {
                    log(&format!("[STREAM][emit] 失败: {e}"));
                }
                tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            }
            if let Err(e) = app2.emit("popup-chunk",
                &kmp_judge::StringChunk {
                    text: String::new(),
                    done: true,
                    source: Some(source_label.clone()),
                    is_error: false,
                },
            ) {
                log(&format!("[STREAM][emit] done 失败: {e}"));
            }
            log(&format!(
                "[STREAM][phase=complete] total_ms={} chunks={} chars={}",
                t0.elapsed().as_millis(),
                chunk_count,
                full.chars().count()
            ));
            log(&format!(
                "[STREAM][phase=mock] 完成（first_chunk={:?}ms）",
                first_chunk_ms
            ));
            // mock 结果回传（自检链路：判读线程据此不回落）
            let _ = tx_s.send(StreamRunOutcome {
                ok: true,
                first_token_ms: first_chunk_ms,
                chunks: chunk_count,
                chars: full.chars().count(),
                total_ms: t0.elapsed().as_millis(),
                full: full.clone(),
                detail: "mock".into(),
            });
        });
    } else {
 // 真流式（DeepSeek / Ollama 按 provider 路由；P0-1 单请求主路径）
        log(&format!(
            "[STREAM][phase=start] 发起真流式判读 prompt_ver={}",
            kmp_judge::PROMPT_VERSION
        ));
        rt.spawn(async move {
            let t_req = Instant::now();
            let mut first_token_ms: Option<u64> = None;
            let mut chunk_count = 0usize;
            let mut full = String::new();
            let tx_s = tx.clone();
            let mut stream = kmp_judge::stream_judge(prompt, stream_img).await;
            let mut got_done = false;
            // P0-A：错误分片单独归档，绝不进 full。
            // 改动前 `if !chunk.text.is_empty() { full.push_str(...) }` 对错误串一视同仁，
            // 而生产者对「连接失败 / HTTP 非 200」发的正是 `done=true + 错误文本`，
            // 于是 ok 判真 → 错误串被当作模型答案写卡落库。
            let mut error_text: Option<String> = None;
            while let Some(chunk) = stream.next().await {
                if first_token_ms.is_none() && !chunk.done && !chunk.text.is_empty() {
                    first_token_ms = Some(t_req.elapsed().as_millis() as u64);
                    log(&format!(
                        "[STREAM][phase=first-token] first_token_ms={} (目标 ≤1500ms)",
                        first_token_ms.unwrap()
                    ));
                }
                if chunk.is_error {
                    error_text = Some(chunk.text.clone());
                } else if chunk_counts_as_answer(&chunk) {
                    chunk_count += 1;
                    full.push_str(&chunk.text);
                }
                if chunk.done {
                    got_done = true;
                    // 错误文本照常 emit：用户需要看到失败原因（不写卡 ≠ 不提示）
                    if let Err(e) = app2.emit("popup-chunk",
                        &serde_json::json!({
                            "capture_id": capture_id, "text": chunk.text, "done": true,
                            "source": source_label, "is_error": chunk.is_error,
                        }),
                    ) {
                        log(&format!("[STREAM][emit] done 失败: {e}"));
                    }
                    break;
                }
                if let Err(e) = app2.emit("popup-chunk", CaptureChunk { capture_id, chunk: &chunk }) {
                    log(&format!("[STREAM][emit] 失败: {e}"));
                }
            }
            let total_ms = t_req.elapsed().as_millis();
            // 把流末尾的结构化块（要点索引 + 原文依据 + **追问建议**）单独 emit 给侧栏。
            // 为什么单独发而不是让前端自己解析：解析口径只有一处（`parse_ai_suggestions`），
            // 避免 Rust 与 TS 两份实现漂移。前端在流式期间会自行抑制标记之后的文本。
            //
            // ⚠ 2026-09-22 两处修复（追问 chips 从未显示的完整根因）：
            //   ① 事件名 `popup-structured` → `panel-structured`：
            //      原名唯一的监听者是随判读弹窗一起删掉的 `popup.ts`，
            //      删完后**没有任何前端在听**；
            //   ② payload 补上 **`followups`** —— 原实现只发 index/quote，
            //      而 chips 渲染的正是 followups ⇒ **数据面也是断的**。
            //      （落库侧的 `attachments_json` 一直含 followups，所以 DB 里有、界面没有。）
            let (_clean, parsed) = kmp_judge::parse_ai_suggestions(&full);
            if let Some(s) = &parsed {
                if !s.index.is_empty() || s.quote.is_some() || !s.followups.is_empty() {
                    log(&format!(
                        "[STREAM][structured] index={} quote_chars={} followups={}",
                        s.index.len(),
                        s.quote.as_deref().map(|q| q.chars().count()).unwrap_or(0),
                        s.followups.len()
                    ));
                    let _ = app2.emit(
                        "panel-structured",
                        &serde_json::json!({
                            "capture_id": capture_id,
                            "index": &s.index,
                            "quote": s.quote,
                            "followups": &s.followups,
                        }),
                    );
                }
            }
            // P0-A：error_text 非空 → ok 必为 false（错误串不再冒充答案）
            let ok = stream_outcome_ok(got_done, error_text.is_some(), &full);
            log(&format!(
                "[STREAM][phase=complete] total_ms={} first_token_ms={:?} chunks={} chars={} error={}",
                total_ms,
                first_token_ms,
                chunk_count,
                full.chars().count(),
                error_text.as_deref().map(|s| s.chars().take(120).collect::<String>()).unwrap_or_else(|| "none".into())
            ));
            // 单请求主路径结果回传（判读线程据此写卡/落库，或回落非流式）
            let _ = tx_s.send(StreamRunOutcome {
                ok,
                first_token_ms,
                chunks: chunk_count,
                chars: full.chars().count(),
                total_ms,
                full: full.clone(),
                detail: if ok {
                    "stream-ok".into()
                } else if let Some(e) = &error_text {
                    format!(
                        "stream-error: {}",
                        e.chars().take(120).collect::<String>()
                    )
                } else if got_done {
                    "stream-empty".into()
                } else {
                    "stream-no-done".into()
                },
            });
            log(&format!(
                "[STREAM][phase=done] 判读反馈展示完成 ok={ok}（写卡/落库由判读线程按结果执行）"
            ));
        });
    }
    rx
}

// ── M5：主动唤起联想回流 + 复习回写 ──
#[tauri::command(async)]
fn query_recall(
    evidence: String,
    verdict: String,
    ts: i64,
    window_label: Option<String>,
) -> Result<recall::RecallResult, String> {
    // 保留旧版调用参数。键入的搜索词只能在当前记忆库中查找。
    let _ = (ts, window_label);
    recall::local_search(&if evidence.trim().is_empty() { verdict } else { evidence })
}

// ⚠ 2026-09-22（master 拍板 Q1=A）：`mark_card_viewed` 命令与 `recall::mark_viewed`
//   整条链路已删除 —— 它**从未被前端调用过**，是一次没有消费者的设计。
//   连带影响已同步到文档：frontmatter `review_count` 现在**没有写入者**，
//   于是 `converge` 的「低频复习」判定与 FSRS 排程间隔实际恒按 0 处理。
//   详见 `fsrs.rs` 的字段职责表与 `converge.rs` 读取处的说明。

// ─────────────────────────────────────────────────────────────
// M1c：热键冲突检测 + 动态换键
// ─────────────────────────────────────────────────────────────

#[derive(serde::Serialize)]
struct ConflictResult {
    hard: bool,
    soft: Option<String>,
}

/// 在「当前热键已注销」的前提下做硬冲突探测，探测完**无论如何都把原热键注册回去**。
///
/// 为什么必须这样：`probe_hotkey` 是在临时窗口上试注册。当前热键仍被**我们自己**
/// 持有时，探测必然失败 ⇒「重新应用同一个热键」（默认值就是 Alt+1）会被误报成
/// 「已被其他程序占用」。`suspend_hotkey` 这个命令存在的唯一理由就是它。
///
/// **两个命令共用本函数**：`check_hotkey_conflict`（只探测）与 `set_hotkey`（探测后换键）。
/// 改动前只有 `set_hotkey` 做了注销 —— 而前端是"预检 → 应用"两步走的，
/// 于是**第一步就吃到假硬冲突**，根本走不到第二步。
///
/// 恢复用 `PumpCmd::ReRegister` 而不是让前端把热键文本传回来：本项目**没有持久化
/// 热键**（`SETTINGS_WHITELIST` 里没有 hotkey 项），前端根本不知道"当前"是什么键。
/// 消息泵自己记着 `current_vk` / `current_mods`，由它恢复才是唯一可靠的来源。
fn probe_conflict_suspended(
    cmd_tx: &HotkeyCmdTx,
    def: hotkey::HotkeyDef,
) -> Result<ConflictResult, String> {
    // 1) 注销当前热键
    //
    // ⚠ 2026-11-19（m09928）：**两把都注销**。原来只注销 MAIN；加了「换圈法键」之后，
    //   若不一起注销，用户把新键设成「当前的换圈法键」时探测会吃到自己造成的假硬冲突
    //   （与当年只注销 MAIN 导致"重新应用同一个键被报占用"是同一个坑）。
    {
        let (ty, ry) = mpsc::channel();
        cmd_tx
            .0
            .lock()
            .unwrap()
            .send(hotkey::PumpCmd::Unregister { reply: ty })
            .map_err(|e| format!("发送命令失败: {e}"))?;
        let _ = ry.recv();

        let (ty2, ry2) = mpsc::channel();
        cmd_tx
            .0
            .lock()
            .unwrap()
            .send(hotkey::PumpCmd::UnregisterLassoMode { reply: ty2 })
            .map_err(|e| format!("发送命令失败: {e}"))?;
        let _ = ry2.recv();
    }

    // 2) 探测（此刻结果才准）
    let probe = hotkey::probe_hotkey(def.mods, def.vk);

    // 3) **先恢复再处理结果** —— 「暂停窗口」必须最短。
    //    若探测失败时用 `?` 直接返回，热键就会**永久停用**，而界面上看不出异常。
    {
        let (ty, ry) = mpsc::channel();
        let _ = cmd_tx
            .0
            .lock()
            .unwrap()
            .send(hotkey::PumpCmd::ReRegister { reply: ty });
        let _ = ry.recv();

        let (ty2, ry2) = mpsc::channel();
        let _ = cmd_tx
            .0
            .lock()
            .unwrap()
            .send(hotkey::PumpCmd::ReRegisterLassoMode { reply: ty2 });
        let _ = ry2.recv();
    }

    let available = probe?;
    if !available {
        log(&format!(
            "[CMD] 硬冲突: mods=0x{:X} vk=0x{:X}",
            def.mods, def.vk
        ));
        return Ok(ConflictResult {
            hard: true,
            soft: None,
        });
    }

    // 软冲突（常用组合警告）不阻断，只提示
    let soft = hotkey::check_soft_conflict(def.mods, def.vk);
    if let Some(ref msg) = soft {
        log(&format!("[CMD] 软冲突: mods=0x{:X} vk=0x{:X} -> {}", def.mods, def.vk, msg));
    }
    Ok(ConflictResult { hard: false, soft })
}

/// 检测热键冲突（硬冲突 = 已被注册；软冲突 = 常用组合警告）。
/// 内部会先临时注销当前热键再探测，探测完自动恢复（见 `probe_conflict_suspended`）。
#[tauri::command]
fn check_hotkey_conflict(
    hotkey: String,
    cmd_tx: tauri::State<'_, HotkeyCmdTx>,
) -> Result<ConflictResult, String> {
    log(&format!("[CMD] check_hotkey_conflict: {}", hotkey));
    let def = hotkey::parse_hotkey(&hotkey)?;

    // ⚠ 2026-11-19（m09928）：**这里刻意不做「与其他按键撞车」的判定**。
    //
    // 理由：本命令不知道调用方要改的是哪一格设置（圈选键 / 换圈法键）。
    // 若在这里比对"是不是等于自己那把"，用户**重新应用当前值**（值没改就点应用）
    // 会被判成硬冲突 —— 那是错的，值没变就该是"已生效"。
    // 真正该拦的"把这个键设成另一把键"由 `set_hotkey` / `set_lasso_mode_hotkey`
    // 各自判定（它们知道自己设的是哪一格），报的也是带键名的准话。
    //
    // 而探测本身不会被"我们自己占着的槽"干扰：`probe_conflict_suspended`
    // 会把两把都先摘掉再探。
    probe_conflict_suspended(&cmd_tx, def)
}

/// 录制前临时注销当前热键 —— 让前端能捕获**被全局热键拦截**的按键。
///
/// 为什么必须要它：`RegisterHotKey` 是全局抢占，用户按下当前热键时按键根本
/// 到不了页面，前端浏览器事件里收不到 —— 不先注销就永远录不到
/// 「Alt+1」这类**恰好是当前热键**的组合。
///
/// ⚠ 与 `resume_hotkey` 成对：**录制结束（成功或取消）必须立刻 resume**，
///   否则暂停窗口会一直开着，用户的圈选热键静默失效。
#[tauri::command]
fn suspend_hotkey(cmd_tx: tauri::State<'_, HotkeyCmdTx>) -> Result<(), String> {
    log("[CMD] suspend_hotkey");
    // ⚠ 2026-11-19（m09928）：**两把都摘**。
    //   录制「换圈法键」时，用户很可能就想录当前那个换圈法键本身（或录 Alt+1）。
    //   只摘 MAIN 的话，被全局抢占的那个组合永远到不了页面 ⇒ 录制卡住不动。
    //   摘两把的开销是一次寄存器调用，代价可忽略；漏摘的代价是"录不到、还不知道为什么"。
    let (reply_tx, reply_rx) = mpsc::channel();
    cmd_tx
        .0
        .lock()
        .unwrap()
        .send(hotkey::PumpCmd::Unregister { reply: reply_tx })
        .map_err(|e| format!("发送命令失败: {}", e))?;
    reply_rx.recv().map_err(|e| format!("等待回复失败: {}", e))?;

    let (reply_tx2, reply_rx2) = mpsc::channel();
    cmd_tx
        .0
        .lock()
        .unwrap()
        .send(hotkey::PumpCmd::UnregisterLassoMode { reply: reply_tx2 })
        .map_err(|e| format!("发送命令失败: {}", e))?;
    reply_rx2.recv().map_err(|e| format!("等待回复失败: {}", e))?;
    Ok(())
}

/// 结束录制：把**消息泵记住的那两个**热键重新注册回去。
///
/// 前端在录制结束时（成功或取消都算）**必须**调用它。
#[tauri::command]
fn resume_hotkey(cmd_tx: tauri::State<'_, HotkeyCmdTx>) -> Result<(), String> {
    log("[CMD] resume_hotkey");
    let (reply_tx, reply_rx) = mpsc::channel();
    cmd_tx
        .0
        .lock()
        .unwrap()
        .send(hotkey::PumpCmd::ReRegister { reply: reply_tx })
        .map_err(|e| format!("发送命令失败: {}", e))?;
    let ok = reply_rx
        .recv()
        .map_err(|e| format!("等待回复失败: {}", e))?;

    let (reply_tx2, reply_rx2) = mpsc::channel();
    cmd_tx
        .0
        .lock()
        .unwrap()
        .send(hotkey::PumpCmd::ReRegisterLassoMode { reply: reply_tx2 })
        .map_err(|e| format!("发送命令失败: {}", e))?;
    let ok_mode = reply_rx2
        .recv()
        .map_err(|e| format!("等待回复失败: {}", e))?;

    if !ok {
        return Err("恢复热键失败（原组合可能已被其它程序占用）".into());
    }
    if !ok_mode {
        return Err("恢复「圈选方式切换键」失败（原组合可能已被其它程序占用）".into());
    }
    Ok(())
}

/// 设置新热键（含硬冲突检测 → 注册）。
#[tauri::command]
fn set_hotkey(
    hotkey: String,
    cmd_tx: tauri::State<'_, HotkeyCmdTx>,
) -> Result<ConflictResult, String> {
    log(&format!("[CMD] set_hotkey: {}", hotkey));

    let def = hotkey::parse_hotkey(&hotkey)?;

    // ⚠ 2026-11-19（m09928 反向拦截）：不能把「圈选快捷键」设成当前的「换圈法键」。
    //
    // 为什么必须在这里拦、而不是只靠 `update_settings`：
    //   本函数的顺序是「探测 → 注册 → 注册成功才落盘」。两个键撞了之后，
    //   `probe_conflict_suspended` 会把两把都摘掉去探测 ⇒ **探得通**，
    //   接着 `PumpCmd::Register` 往 MAIN 槽注册一个换圈法槽正占着的组合 ⇒
    //   `RegisterHotKey` 必然失败，用户看到的是裸的 `RegisterHotKey 失败: 6`。
    //   而 `update_settings` 里那条拦截在落盘那一步，**根本走不到**。
    //   ⇒ 在这里提前给准话（与 `set_lasso_mode_hotkey` 里那条对称）。
    let mode_text = crate::settings::lasso_mode_hotkey_text();
    if let Ok(other) = hotkey::parse_hotkey(&mode_text) {
        if other.mods == def.mods && other.vk == def.vk {
            log(&format!(
                "[CMD] set_hotkey 被拒：与换圈法键相同（{}）",
                mode_text
            ));
            return Ok(ConflictResult {
                hard: true,
                soft: Some(format!(
                    "这个组合已经是「圈选方式切换键」（{mode_text}），换一个组合，两者必须是不同的键"
                )),
            });
        }
    }

    // 探测（内部会先注销当前热键、探完自动恢复；详见 probe_conflict_suspended）。
    // 探测到硬冲突时原热键已被恢复，直接上报即可 —— 改动前这里要自己拼一段
    // 「用 `current_hotkey_text()` 猜原键再注册回去」的代码，而那个猜测
    // 在热键未持久化的前提下根本不可靠，现已由 ReRegister 取代。
    let probe = probe_conflict_suspended(&cmd_tx, def)?;
    if probe.hard {
        return Ok(probe);
    }

    // 注册新热键
    let (reply_tx, reply_rx) = mpsc::channel();
    cmd_tx
        .0
        .lock()
        .unwrap()
        .send(hotkey::PumpCmd::Register {
            def,
            reply: reply_tx,
        })
        .map_err(|e| format!("发送命令失败: {}", e))?;

    let ok = reply_rx
        .recv()
        .map_err(|e| format!("等待回复失败: {}", e))?;
    if !ok {
        // 换键失败 → 恢复原热键。
        // 注意必须在**这里**再恢复一次：pump 的 Register 分支会先 Unregister 再
        // Register，失败时旧键已经被注销掉了（`current_*` 未被覆盖，所以恢复的是旧键）。
        let (rt, rr) = mpsc::channel();
        let _ = cmd_tx
            .0
            .lock()
            .unwrap()
            .send(hotkey::PumpCmd::ReRegister { reply: rt });
        let _ = rr.recv();
        // ⚠ 2026-09-30（Android 移植）：`GetLastError` 是 Win32 专有，而 windows-sys
        //   在**非 Windows** 目标上只留 `extern` 声明、不留实现 ⇒**编得过**（动态库
        //   允许未定义符号），但 `.so` 加载时直接
        //   `dlopen failed: cannot locate symbol "GetLastError"` —— 实测这就是
        //   启动失败的最后一块（`JNI_OnLoad success` 已打印，紧接着就崩）。
        //   非 Windows 上本分支实际不可达（`parse_hotkey` 先返回 Err），故只按平台取文本。
        #[cfg(windows)]
        let last_err = unsafe { windows_sys::Win32::Foundation::GetLastError() }.to_string();
        #[cfg(not(windows))]
        let last_err = "非 Windows 平台无 GetLastError".to_string();
        return Err(format!("RegisterHotKey 失败: {}", last_err));
    }

 // 落盘（Q1=B）：在**注册成功之后**才写 —— 先写盘再注册的话，
    // 注册失败会留下一个「重启后会尝试注册一个坏键」的配置。
    // 写失败只告警不报错：热键此刻**已经生效**，把它当失败回滚反而会让用户困惑。
    if let Err(e) =
        crate::settings::update_settings("hotkey".into(), serde_json::json!(hotkey.as_str()))
    {
        log(&format!(
            "[CMD] ⚠ 热键已生效但落盘失败（重启会回到旧值）: {e}"
        ));
    }
    log(&format!("[CMD] 热键已切换: {}", hotkey));
    Ok(ConflictResult {
        hard: false,
        soft: probe.soft,
    })
}

/// 设置「圈选方式切换」键（2026-11-19 · 方案 A）。
///
/// 与 `set_hotkey` 是**同一套流程**（探测 → 注册 → 注册成功才落盘），差别只有三处：
/// ①注册槽是 `HOTKEY_ID_LASSO_MODE`（不与"开始圈"抢同一个 id）；
/// ②落盘的字段是 `lasso_mode_hotkey`；
/// ③额外拦一条「不能和圈选快捷键相同」—— 同一组合注册两次，第二个必然静默失败。
#[tauri::command]
fn set_lasso_mode_hotkey(
    hotkey: String,
    cmd_tx: tauri::State<'_, HotkeyCmdTx>,
) -> Result<ConflictResult, String> {
    log(&format!("[CMD] set_lasso_mode_hotkey: {}", hotkey));
    let def = hotkey::parse_hotkey(&hotkey)?;

    // 同一组合不能既"开始圈"又"换圈法"（`update_settings` 也会拦，这里提前给准话）。
    let main_text = crate::settings::hotkey_text();
    if let Ok(other) = hotkey::parse_hotkey(&main_text) {
        if other.mods == def.mods && other.vk == def.vk {
            return Ok(ConflictResult {
                hard: true,
                soft: Some(format!(
                    "这个组合已经是「圈选快捷键」（{main_text}），换一个组合，两者必须是不同的键"
                )),
            });
        }
    }

    let probe = probe_conflict_suspended(&cmd_tx, def)?;
    if probe.hard {
        return Ok(probe);
    }

    let (reply_tx, reply_rx) = mpsc::channel();
    cmd_tx
        .0
        .lock()
        .unwrap()
        .send(hotkey::PumpCmd::RegisterLassoMode {
            def,
            reply: reply_tx,
        })
        .map_err(|e| format!("发送命令失败: {}", e))?;

    let ok = reply_rx
        .recv()
        .map_err(|e| format!("等待回复失败: {}", e))?;
    if !ok {
        // 换键失败 → 恢复原键（Register 分支会先 Unregister，失败时旧键已被注销）。
        let (rt, rr) = mpsc::channel();
        let _ = cmd_tx
            .0
            .lock()
            .unwrap()
            .send(hotkey::PumpCmd::ReRegisterLassoMode { reply: rt });
        let _ = rr.recv();
        #[cfg(windows)]
        let last_err = unsafe { windows_sys::Win32::Foundation::GetLastError() }.to_string();
        #[cfg(not(windows))]
        let last_err = "非 Windows 平台无 GetLastError".to_string();
        return Err(format!("RegisterHotKey 失败: {}", last_err));
    }

    // 落盘：注册成功之后才写（同 `set_hotkey` 的理由）。
    if let Err(e) = crate::settings::update_settings(
        "lasso_mode_hotkey".into(),
        serde_json::json!(hotkey.as_str()),
    ) {
        log(&format!(
            "[CMD] ⚠ 换圈法热键已生效但落盘失败（重启会回到旧值）: {e}"
        ));
    }
    log(&format!("[CMD] 换圈法热键已切换: {}", hotkey));
    Ok(ConflictResult {
        hard: false,
        soft: probe.soft,
    })
}

/// 命令通道包装器（用于 Tauri State）
struct HotkeyCmdTx(std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Sender<hotkey::PumpCmd>>>);

/// Only a user gesture in the foreground main window can request the one-shot mode.
#[tauri::command(async)]
fn select_once(window: tauri::WebviewWindow, id: u64, state: tauri::State<'_, HotkeyCmdTx>) -> bool {
    #[cfg(windows)]
    {
        if window.label() != "app" || !window.is_focused().unwrap_or(false) {
            return false;
        }
        let (reply, result) = std::sync::mpsc::channel();
        capture::set_app_hwnd(app_shell::window_hwnd(&window));
        let Ok(tx) = state.0.lock() else { return false };
        let cmd = hotkey::PumpCmd::SelectOnce { id, requested: std::time::Instant::now(), reply };
        if tx.send(cmd).is_err() { return false; }
        drop(tx);
        if !result.recv_timeout(std::time::Duration::from_secs(1)).unwrap_or(false) {
            return false;
        }
        tauri::async_runtime::spawn(async move {
            while capture::selection_id() == id {
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
            }
            let _ = window.emit("kmp-selection-ended", id);
        });
        true
    }
    #[cfg(not(windows))]
    {
        let _ = (window, state, id);
        false
    }
}

#[tauri::command]
fn cancel_select_once(window: tauri::WebviewWindow, id: u64) {
    #[cfg(windows)]
    if window.label() == "app" { capture::cancel_selection(id); }
    #[cfg(not(windows))]
    let _ = (window, id);
}

// ─────────────────────────────────────────────────────────────
// 主函数
// ─────────────────────────────────────────────────────────────

// ⚠ 2026-09-30（Q1-B）：这是 **Tauri 的入口函数**，从 bin 搬进 lib。
// `mobile_entry_point` 宏负责生成 Android 侧的 `Java_com_kmp_app_Rust_create` 等
// JNI 符号 —— 缺了它，`.so` 能加载但一调 `Rust.create()` 就 `UnsatisfiedLinkError`。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // ⚠ 2026-10-23（参赛版）：数据根隔离，**必须是第一句**。
    // 参赛包若沿用默认数据目录 `%LOCALAPPDATA%\kmp`，装在有历史数据的机器上会直接
    // 继承老库里的卡片与老设置里的 vault_path —— 真机表现是「圈选新内容，回答却是旧卡片」
    // （日志 `[RECALL][phase=recall] 命中 5 条 ... top1=固体材料的结构`）。
    // 早于下面所有 `log()` / settings 迁移，因为两者都会在第一时刻读写这个目录。
    #[cfg(feature = "competition")]
    demo_bootstrap::bind_demo_data_root();

    // 判读诊断下沉：judge_lib 的 `crate_log` 汇入同一个日志文件。
    // 为什么必须显式注入：judge_lib 是**独立 lib**（不依赖 tauri/app 的 crate::log），
    // 它原实现只在 debug 下 `println!` ⇒ 所有 `[JUDGE][diag]`（HTTP 状态码、传输层
    // error kind、鉴权形态）只存在于控制台。2026-09-22 隐藏控制台黑窗后若不注入下沉，
    // 这些诊断会**全部丢失** —— 实测当日文件日志里 grep `[JUDGE][diag]` = 0 条。
    kmp_judge::set_log_sink(Box::new(|m: &str| log(m)));
    log("=== KMP 启动 ===");
    // 构建身份放最前面：任何一次启动，日志第一屏就能确认「跑的是哪一版」。
    log(&format!("[BUILD] 版本 {}", build_identity()));
    log(&format!("[BUILD] 可执行文件 {}", exe_provenance()));
    // 批次3 P1-B：CLI 无头入口（export/db/stats/batch-suggest/events/help/version）
    // ——命令行模式不启动 GUI/Tauri。
    //
    // ⚠ 这里是**白名单**：新增子命令必须同时加进下面这个 matches!，否则会静默落到
    // GUI 分支（命令行敲 `kmp-app.exe <新子命令>` 会意外弹窗且不退出）。
    // 加 `db` 时正是踩了这个坑（实测：敲 db 弹出了 GUI）。
    let argv: Vec<String> = std::env::args().collect();
    if argv.len() > 1 {
        let first = argv[1].as_str();
        if matches!(
            first,
            "export" | "db" | "rebuild" | "stats" | "batch-suggest" | "events" | "help" | "--help"
                | "-h" | "version" | "--version" | "-v"
        ) {
            std::process::exit(kmp_cli::run(&argv));
        }
    }
 // P0-4 + 补充：存量 judge_timeout_ms 迁移（<15000 → 写回 15000 + 日志），在 tauri 初始化前完成
    if let Ok(migrated) = settings::migrate_judge_timeout_if_legacy() {
        if migrated {
            log("[SETTINGS][migrate] 已迁移存量判读超时（详见 settings.rs 日志）");
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                if window.label() == "app" {
                    mainchat::remember_drop(paths);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            judge_abort, // 判读中止（popup ESC/×，置取消标记），单行注册
            panel_stop_ask,
            // 批次3（2026-09-22）：右键悬浮球的会话菜单
            t03_panel_toggle,
            ball_menu_open,
            ball_menu_close,
            // ⚠ 2026-10-17（P4-A）：原先这里有 `screen_circle_request`
            //   （长按 Tauri 网页球 ⇒ 圈选）。该路线已被真机证伪并由 master 改拍「丁」，
            //   通道整体删除 ⇒ 这条命令**不存在**了。
            //   新的圈选入口是安卓侧自己画的系统悬浮球，不经过 Rust。
            panel_hide, // T38：面板「✕/─/Esc」归口到 win_set_visible（前端窗口 API 在平板是 no-op）
            panel_open, // 3.2：长按悬浮球「只打开不 toggle」
            panel_overlay_move,    // 3.4：平板上自绘拖动 → 落帧
            panel_overlay_geometry, // 3.4：拖动起点（当前矩形）
            panel_overlay_save_pos, // 3.4：松手记住位置
            ball_menu_action,
            ball_set_visible, // 阶段 D：悬浮球开关（设置页联动）
            platform_info, // T42 · ③-4：运行平台（前端做"仅平板"的 UI 降级用）
            capture_status, // 2026-11-20 · m03805：圈选开没开（决定要不要提醒）
            open_accessibility_settings, // 2026-11-20 · m03805：一键跳系统无障碍设置页
            check_hotkey_conflict,
            suspend_hotkey,
            select_once,
            cancel_select_once,
            resume_hotkey,
            set_hotkey,
            set_lasso_mode_hotkey, // 2026-11-19 · m09928：换圈法键（与 set_hotkey 同一套流程）
            query_recall,
            vault_io::list_cards,
            vault_io::list_card_codes,
            vault_io::get_stats,
            // 2026-10-22（master 清单第 6 条）：卡片页「学习概览」改成每日新增柱状图的数据源。
            // 为什么必须新增后端命令：`list_cards` 的行里**没有创建日期**（只有 mtime），
            // 而 `created` 只有后端解析 frontmatter 才拿得到。
            vault_io::card_daily_new,
            vault_io::get_card,
            vault_io::card_save,
            vault_io::card_delete_preview,
            vault_io::card_delete,
            settings::get_settings,
            settings::update_settings,
            // ★ P4 · 多语种：语言变更后重设 Rust 侧画的文案（托盘 / tooltip / 小窗标题）。
            //   为什么不在 Rust 侧监听设置变化：语言只在设置页改一次、改完前端就 reload，
            //   监听器要多一条常驻回调还得去重，收益为零。
            ui_retranslate,
            // 一键跳转官方取 Key 页（只收闭集 id，不收任意 URL —— 理由见该命令的注释）
            open_external_url,
            // 取 Key 页清单（中文名 + 网址，唯一来源在 kmp_judge）
            key_help_targets,
            // 首页 / 设置页用：两家 Key 配没配（含"本机服务免 Key"的判断）
            settings::key_status,
            settings::test_provider_connection,
            // 2026-11-16 批1：数字型字段的合法区间（前端输入框 min/max 与就地校验用，
            // 与后端写入闸门同一组常量，避免"界面能填、保存被拒"）。
            settings::settings_field_bounds,
            // 2026-11-16 批5：检索服务探活（只读、不写设置、不进缓存、不污染路径计数）。
            websearch::test_search_connection,
            // 2026-11-16 批2/批4：单字段恢复默认值、关于本机（版本/数据目录/设置文件位置）。
            settings::settings_field_default,
            settings::app_about,
            // 2026-11-16 第二批：模型清单 / 认 Key 归属 / 验看图。
            // 三条都只能由用户点按钮触发（认 Key 会把 Key 逐家发出去）。
            settings::settings_list_models,
            settings::settings_detect_key_owner,
            settings::settings_test_vision,
            settings::settings_thinking_hint,
            #[cfg(kmp_selftest)]
            settings63_selftest_active,
            #[cfg(kmp_selftest)]
            settings63_ui_selftest_result,
            card_migrate::cards_migrate_v2,
            relations::get_relations,
            #[cfg(kmp_selftest)]
            phase0_ui_selftest_result,
            phase0_ui_ready,
            phase0_log,
            // ★ 2026-11-18：界面侧的"落/不落痕迹"决定写进档案日志
            //   （前端 `log()` 只在开发构建里输出，用户那份程序里一个字都没有）。
            trace_bridge::trace_log,
            #[cfg(kmp_selftest)]
            phase0_selftest_active,
            #[cfg(kmp_selftest)]
            phase1_ui_selftest_result,
            phase1_ui_ready,
            #[cfg(kmp_selftest)]
            phase1_selftest_active,
            #[cfg(kmp_selftest)]
            phase2_ui_selftest_result,
            phase2_ui_ready,
            #[cfg(kmp_selftest)]
            phase2_selftest_active,
            // 2026-10-22：`phase4_ui_selftest_result` 已删除（三端全断，详见
            // `selftest.rs` 里那处原位注释）。这里同步去掉注册，否则编译期报
            // "cannot find function"。
            #[cfg(kmp_selftest)]
            phase5_ui_selftest_result,
            #[cfg(kmp_selftest)]
            phase5_selftest_active,
 // T04：知识行 DAO 命令（get·星标 / 级联删除 / 读取取证）
            knowledge::knowledge_set_flags,
            knowledge::knowledge_has_children,
            knowledge::knowledge_delete,
            knowledge::knowledge_get,
            knowledge::kmp_search_fts,
            rebuild::kmp_rebuild_index,
 // · 阶段 B：知识图谱命令
            graph::graph_get,
            graph::graph_node_body,
            graph::graph_rename,
            graph::graph_save_body,
            // 阶段 F：记忆体系元数据 + 显式关系库（graph_edge 正式化 + AI 建议确认）
            graph::graph_meta_save,
            graph::edge_add,
            graph::edge_remove,
            graph::edge_update_weight,
            graph::edge_confirm,
            graph::edge_reject,
            graph::graph_suggestions,
 // · 学科名词树：状态查询 + 手动重建落位
            domain_tree::domain_tree_status,
            domain_tree::domain_tree_rebuild,
 // · 关键词向量与桥卡
            bridge_card::bridge_create,
            bridge_card::bridge_card_info,
            keyword_embed::keyword_embed_status,
            keyword_embed::keyword_embed_ensure,
 // · 图谱 C（主题图谱）：命令面。
            // topic_generate 是 async + spawn_blocking —— ureq 是同步阻塞 IO，
            // 直接在 async 上下文里跑会占死 async worker（模型调用最坏 60s）。
            graph_topic::topic_list,
            graph_topic::topic_create,
            graph_topic::topic_get,
            graph_topic::topic_candidates,
            graph_topic::topic_generate,
            graph_topic::topic_member_add,
            graph_topic::topic_member_del,
            graph_topic::topic_delete,
            // 第 19 轮 · Q2-A：改概念名/别名。
            // 补齐它之前，失败文案里那句「可以补充别名后重试」**没有对应的命令** ——
            // 界面上写的功能必须在 `invoke_handler` 里查得到（§N.17.3）。
            graph_topic::topic_update,
            context::selection_screenshot,
            // 2026-10-21：卡片正文里的 `![…](_assets/x.png)` → data URL。
            // 相对路径在 WebView 里解析到应用资源根 ⇒ 卡片里的圈选截图一直是裂图；
            // CSP 只放行 `'self' data:`，走 data URL 零安全面改动。
            vault_io::card_asset_data_url,
            // 2026-10-21：截图「复制」写系统剪贴板（CF_DIB，零新依赖）。
            clipboard_img::copy_image_to_clipboard,
    // 2026-12-08：语言卡「导出对照」。前端 `navigator.clipboard.writeText` 在
    // 可失焦的悬浮面板上会因为丢焦点而抛 `NotAllowedError`（与图片那条同一原因，
    // 见 `clipboard_img.rs` 文件头），所以文本也走系统剪贴板。
    clipboard_img::copy_text,
 // · 阶段 C：知识学习命令（随机 / 顺序 / 已 get / 星标）
            // 2026-10-22：`learn::learn_random/learn_sequential/learn_starred` 已删除。
            // 它们的唯一消费者是卡片页那三块「随机/顺序/星标」入口，入口已按 master
            // 清单第 6 条下线，且删除后 `mod learn` 不再存在（见下方 `mod` 声明处）。
 // · 阶段 D：知识导出命令
            export::export_knowledge,
            // 阶段 H：对话持久化（拍板 #5/#8/#9）
            conversation::conversation_history,
            conversation::conversation_recent,
            // 主对话首页（2026-10-21）：只回答不落库 / 显式落卡
            mainchat::mainchat_drop_image,
            mainchat::mainchat_ask,
            mainchat::mainchat_cancel,
            mainchat::mainchat_save_card,
            // P0/P1 批次 1（P1-F）：运行事件日志（设置页抽屉数据源）
            evt::events_recent,
            evt::events_group,
            evt::events_export,
            // S4-7c（2026-09-29）：把落盘的图片副本读成 data URL（阅读页画内嵌图用）
            study::study_media_data_url,
            // 2026-11-15（批 9 · 插入图片）：把前端选的一张图**写进**媒体目录，
            // 返回磁盘路径。上面那条只负责读（媒体 → data URL），写入一直没入口 ——
            // 用户在 `<input type="file">` 里选的图在 webview 里只是一个 `File`，
            // 磁盘上没有对应文件，前端也没有 `plugin-fs` 能自己写。
            study::study_media_save_image,
            // 2026-11-13（方案A 配套）：md / html **正文里**的相对路径图片 → data URL。
            // 与上面那条的分工：上面只读 `study_root()/media/`（解释卡的预览图），
            // 这条读文档旁边的原图（正文插图）。两条守卫不同，不能合并 ——
            // 合并就等于把"读 media"和"读文档目录"放宽成同一条口子。
            study::study_doc_image_data_url,
            // 2026-11-13（html 原生渲染配套）：读网页**同目录**的本地 `.css` 文本，
            // 前端以 `<style>` 内联进 iframe 画框。守卫与上面那条取图逐字同一套
            // （`resolve_doc_relative_path`），只是额外限 4 MiB 且必须是文本。
            study::study_doc_asset_text,
            // S4-7b（2026-09-29）：点一块绘制块（PDF 上"画"出来的图）→ 解释卡
            study::explain::study_region_explain,
            // 平板跨应用圈选 → 出卡（2026-10-20 · 第 4 步 4d）。
            // 界面上写「点「出卡」→ 十几秒后卡片已生成」这条承诺，靠的就是它；
            // 按 §N.17.3「界面上写的功能必须在这里查得到」的纪律，必须登记在这里。
            study::explain::capture_region_explain,
            // 批 9c-A（T1 · 2026-09-30）：按 code 直取记忆库那张卡（只读；不重新光栅化/裁剪）
            study::explain::study_card_by_code,
 // ★ 2026-11-18「一模一样」批次：按 code 取回**与卡片区同一结构**
            //   的完整详情（`name/path/frontmatter/body`，内部直接调 `vault_io::get_card`）。
            //   为什么不复用上一条：`study_card_by_code` 给的是 `ExplainCard` 三段式，
            //   卡片区那套详情组件要的是 frontmatter + 正文 —— 形状不同就必然画出两张不同的卡。
            study::explain::study_card_detail_by_code,
 // ★ 2026-11-18「一模一样」批次：按卡列**追问子卡**（编号 + 标题）。
            //   为什么必须新增：追问产物在库里是 `parent_id` 子行，而全仓没有一条命令
            //   能按父卡列子卡（`knowledge_has_children` 只回 bool）⇒ 界面上"追问过的
            //   卡片标题列表"没有数据来源。
            study::explain::study_card_children,
            // 学习区批3（2026-09-27）：保真渲染层
            study::study_sample_docs,
            study::study_doc_bytes,
            study::study_doc_meta,
            // 批 3（打开就是成品）：只读清单，不解文档、不读字节
            study::study_doc_prep,
            // 批 J1：「制作智能学习文档」的任务状态
            study::study_job_start,
            study::study_job_status,
            study::study_job_update,
            study::study_job_finish,
            #[cfg(kmp_selftest)]
            study::study_selftest_active,
            #[cfg(kmp_selftest)]
            study::study_ui_selftest_result,
            // 批5（2026-09-28）：图片公式 → LaTeX（卡片「转为 LaTeX」按钮的接线端点）
            study::formula::study_formula_to_latex,
            // 批8（2026-09-28）：追问（卡片即上下文，复用 conversation_* 表）
            study::explain::study_ask,
            study::study_docs_list,
            // 2026-09-29：卡片上的"已缓存 N 页"要在任务完成后刷新
            study::study_doc_pages_cached,
            // P2（2026-09-29）：阅读页的位图快路径 —— 有页面位图就不打开 pdf.js
            study::study_page_bitmaps,
            study::study_page_bitmap,
            // 重构步骤 2′（2026-09-30）：位图的**新生产者**（阅读页滚到即落盘）
            // + 扫描件判定（`study_ocr_needed` 的改名：它答的是 PDF 的固有属性）
            study::study_page_bitmap_put,
            study::study_doc_is_scan,
            // 2026-11-17（master「取首页」）：书架封面用小缩略图。
            // 只读派生图，不落盘、不进 `pages_cache`（理由见该函数的文档注释）。
            study::study_cover_thumb,
            // 2026-11-17（master「自定义封面要切实实现」）：设 / 清自定义封面。
            // 存副本进 `study_root()/media/`，台账里记路径；显示时走 `study_media_data_url`。
            study::study_doc_cover_set,
            study::study_doc_cover_clear,
            // 阶段 1A（2026-11-15）：**成品页**——连续文档排好版的每一页 HTML 落盘，
            // 打开时只读不重排。与上面的页面位图是同一件事的两个半边。
            study::study_products_manifest,
            study::study_products_page,
        study::study_products_image,
            study::study_products_put_page,
            study::study_products_manifest_put,
            study::study_products_clear,
            // 重构步骤 3：手写批注侧车文件（写 / 读 / 页码清单）
            study::annot::study_annot_load,
            study::annot::study_annot_save,
            study::annot::study_annot_list,
            study::annot::study_card_source,
            // Q3-a（2026-09-29）：离线数据的体积与清理（先给影响面再执行）
            study::ocr::commands::study_offline_stats,
            study::ocr::commands::study_offline_clear,
            study::study_doc_import,
            study::study_doc_import_path,
            // 2026-11-12 学习区书架 v4：删除用户导入的文档（页面右上 ✕ / 详情面板）
            // ── 学习区书架（2026-11-11 · B1）──────────────────────────
            study::study_doc_shelf_get,
            study::study_doc_group_create,
            study::study_doc_group_rename,
            study::study_doc_group_delete,
            study::study_doc_group_order,
            study::study_doc_move,
            study::study_doc_read_pos,
            study::study_doc_read_pos_get,
            // 2026-11-14 学习区标签（批 5-B）：整个换掉 + 全局清单
            study::study_doc_tags_set,
            study::study_doc_tags_all,
            study::study_doc_delete,
 // 2026-11-13 学习区回收站（ · 第 1 批 A）：
            // 删除改为「移进回收站」，这 5 条是设置页「维护 → 回收站」的全部入口。
            // 永不自动清理 —— 超过 1 GB 只由界面提醒，真删必须用户自己点。
            study::trash::study_trash_list,
            study::trash::study_trash_restore,
            study::trash::study_trash_purge,
            study::trash::study_trash_empty,
            study::trash::study_trash_size,
 // 2026-11-13 学习区书签（ · 第 2 批 C）：
            // 落 `study-bookmark/<doc_key>/v1/bookmarks.json`，参数一律是文档路径。
            study::bookmark::study_bookmark_list,
            study::bookmark::study_bookmark_add,
            study::bookmark::study_bookmark_rename,
            study::bookmark::study_bookmark_remove,
 // 2026-11-13 学习区正文全文搜索（ · 第 3 批）：
            // 三张表随 V20 迁移建好；参数一律是文档路径。
            // ⚠ 这三条在没有全局库句柄时会返回「数据库还没打开」而不是 panic。
            study::search::study_search,
            study::search::study_search_index,
            study::search::study_search_index_status,
            // 2026-12-08 语言学习模式：单词读音走系统 SAPI5（常驻线程持 ISpVoice）。
            // 前端 `src/app/lang/speak.ts` 在失败时切 `speechSynthesis` 兜底。
            lang_tts_speak,
            lang_tts_stop,
            // 2026-12-08 语言学习模式：落库（`_lang/`）与复习队列。
            // 只写 `_lang/` 子目录 —— `list_card_paths()` 只读一层，
            // 语言卡天然不进卡片页、不进统计、不进图谱、不进 converge 报表。
            lang_save_card,
            lang_review_queue,
            lang_read_card,
            lang_grade_card,
            // 2026-12-08 语言学习模式：「重查」「重试本句」「拆成词条」重跑链路。
            lang_rerun,
            lang_retry_sentence,
        ])
        .setup(|app| {
            // ─────────────────────────────────────────────────────────────
            // ★ 移动端第一步：先把「应用数据根」定死，再让任何东西去读路径。
            //
            // 为什么是这里：`AppHandle` 要到 `.setup()` 才存在（它要等 `.build()`），
            //   而 `app.path().app_data_dir()` 在 Android 上由 `PathPlugin.getDataDir()`
            //   返回 `Context.getDataDir()` —— **本 App 的私有目录**
            //   （`/data/user/0/<包名>`：私有、可写、无需任何权限、卸载即删）。
            //
            // ⚠ 已知代价（**结构性，不是没做好**）：`run()` 开头那 3 行启动横幅
            //   （`=== KMP 启动 ===` / `[BUILD] ×2`）以及 `settings` 的超时迁移检查
            //   都在 AppHandle 出现**之前**执行 ⇒ 移动端上它们解析路径时拿不到数据根，
            //   落到 `./kmp`（cwd=/ 不可写）**根本没进文件**。
            //   实测那 3 行只丢进 stdout（logcat 的 RustStdoutStderr tag 仍看得到），
            //   settings 迁移则是**无损 no-op**（读不到文件 → 值取默认 → 不触发写回）。
            //   故这里绑定成功之后**补记**一次启动身份：
            //   「日志第一屏能确认跑的是哪一版」这条规则不该因为平台而失效。
            //
            // ⚠ 桌面端**完全不走这段**：`LOCALAPPDATA` 存在，行为与改动前逐字相同。
            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                let bound = match app.path().app_data_dir() {
                    Ok(dir) => match kmp_dirs::bind_app_data_root(&dir) {
                        Ok(()) => {
                            log(&format!("[BUILD] 版本 {}（移动端补记）", build_identity()));
                            log(&format!(
                                "[DIRS] 数据根（App 私有目录）= {}｜settings={}",
                                dir.display(),
                                dir.join("settings.json").display()
                            ));
                            true
                        }
                        Err(e) => {
                            log(&format!(
                                "[DIRS] ⚠ 绑定数据根失败 ⇒ 数据将落到相对路径 ./kmp（App 的 cwd=/ 不可写，重启即丢）: {e}"
                            ));
                            false
                        }
                    },
                    Err(e) => {
                        log(&format!(
                            "[DIRS] ⚠ 取不到应用数据目录 ⇒ 数据将落到相对路径 ./kmp（App 的 cwd=/ 不可写，重启即丢）: {e}"
                        ));
                        false
                    }
                };
                // ── API Key 加密器登记（T12 · 9d-B）───────────────────────────
                // 非 Windows 的 `dpapi` 在 judge 侧**只留登记表**（judge 不依赖 tauri
                // ⇒ 拿不到 Android Context）；真正会 JNI 的实现由主 crate 提供，
                // 在这里登记一次。
                //
                // ⚠ 这里**只登记函数指针**、不碰 Context：Context 每次调用时现取
                //   （`main_android_context()`）⇒ 此刻取不到 Context 也不会把登记搞坏。
                // ⚠ 登记失败不是致命错误，但**必须留痕**：此后保存 api_key 会如实报错
                //   （`settings.rs:548` 不写盘），而不是静默降级成明文 ——
                //   那正是本卡要消灭的东西。所以这条 log 是「能不能看出没接上」的唯一线索。
                #[cfg(target_os = "android")]
                match keystore_jni::register() {
                    Ok(()) => log("[KEYSTORE] Android Keystore 加密器已登记（AES-256-GCM）"),
                    Err(e) => log(&format!(
                        "[KEYSTORE] ⚠ 加密器登记失败 ⇒ 保存 api_key 会报错（不降级）: {e}"
                    )),
                }
                // ── 移动端首次启动：把私有 vault 建出来 ──────────────────────
                //
                // 为什么桌面端从来不需要这一步：Windows 上用户总是**先有一个 Obsidian 库**
                //   再把它指给 KMP（设置页 vault_path）。Android 上没有这个前提 ——
                //   私有目录是从零开始的空目录。
                //
                // ⚠ 不建会怎样（实测）：`atomic_write_card`（vault_io.rs:878）**不创建父目录**，
                //   所以不只是「A4 启动门禁 + 迁移各报一条警告」那么轻 ——
                //   **第一张卡就写不进去**（写 .tmp 直接 ENOENT）。
                //
                // `.obsidian` 是**正经建库**而不是为了把门禁刷绿：
                //   本项目导出功能的目标格式就是「Obsidian 兼容 Markdown」，
                //   一个没有 `.obsidian` 的目录压根不是一个 Obsidian 库。
                //   门禁 `validate_backup_safety` 检查它，问的正是「这像不像一个真库」。
                if bound {
                    let vr = vault_io::vault_root();
                    let cd = vault_io::cards_dir();
                    kmp_dirs::ensure_dir(&vr);
                    kmp_dirs::ensure_dir(&cd);
                    kmp_dirs::ensure_dir(&vr.join(".obsidian"));
                    log(&format!(
                        "[DIRS] 私有 vault 已就绪 vault={} cards={}",
                        vr.display(),
                        cd.display()
                    ));
                }
            }

 // 全局 AppHandle（popup_close / 流式 emit 用）
            let _ = APP_HANDLE.set(app.handle().clone());
            // 阶段 G：offline 关系批跑（relation_mode=offline 时定时嵌入回填 + 语义相似，45s 首跑 + 30min 周期）
            {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(45));
                    loop {
                        run_offline_relation_batch();
                        std::thread::sleep(std::time::Duration::from_secs(30 * 60));
                    }
                });
            }
            // ── 自检的「非 env」触发口（T17）：**必须**在 init_v2_storage() 之前 ──────
            // 为什么非早不可：触发文件里带 KMP_DB_PATH / KMP_VAULT_ROOT 等**隔离根**，
            //   而下面那个函数一开库就把 DB 路径定死了 ⇒ 晚一步，自检就写进
            //   **用户真实 DB / vault**（T17 卡的红线）。
            // ⚠ 未命中 ⇒ 什么都不做，桌面/移动端行为与改动前逐字相同。
            // ⚠ 命中但**隔离根不齐** ⇒ 只记日志并**拒跑**（不碰任何数据）。
            // env 通道（KMP_*_SELFTEST=1）**完全不受影响**：本触发口只做"提前把 env 设好"，
            //   所有既有判据入口仍然只认 env ⇒ 判据语义一字未改。
            #[cfg(kmp_selftest)]
            if let Some(note) = selftest_trigger::apply_if_requested() {
                log(&format!("[SELFTEST-TRIGGER] {note}"));
            }
            // ── 参赛交付版：首启动预置试用密钥 + 示范文档 ──────────────
            // 为什么必须在 init_v2_storage() 之前：预置完设置后，紧接着的存储
            // 初始化就可能按设置里的 vault_path 等字段解析路径；放到后面
            // 会出现「这一轮用的是旧默认值、下一轮才对」的错位。
            // ⚠ 同步执行而不是丢线程：前端在窗口出现后立刻读设置，异步会赛跑。
            //   实测这条路径只在**第一次**运行走一次（标记文件），后续启动是
            //   一次 `is_file()` 判断，开销可忽略。
            #[cfg(feature = "competition")]
            demo_bootstrap::bootstrap_once();
 // T01：V2 SQLite 存储底座初始化（建 7 表；失败仅日志，不阻塞启动）
            init_v2_storage();
 // ── 学科名词树（2026-11-11 · ）──────────────────
            // 三步，全部幂等、全部失败只记日志：
            //   ① 盘点补建：多词卡里有、但库里没有对应词卡的那些词（毫秒级）
            //   ② 灌树：把随包 `resources/domain-tree.json` 灌进 `domain_tree` 表
            //      （4661 行，实测 37ms；树没变就一个字节都不写）
            //   ③ 落位：把还没落位的卡交给 AI 找位置（每张约 1.5 秒 ⇒ 放后台线程）
 // ⚠ 树是**随包固定内容**，这里绝不联网造树（
            //   "打开应用就应该有"，不许出现"正在准备学科树，约 5 分钟"）。
            // ⚠ 落位线程与界面无关：图先按"待归类"画出来，落完一张刷新一张。
            if let Some(db) = db::global() {
                term_cards::ensure_missing_terms(db);
                domain_tree::bootstrap(db);
 // ④ 学科卡：把随包 `resources/subject-cards.json` 的
                //    29 段学科说明灌进库并写成 `.md`。**必须排在灌树之后** ——
                //    学科卡要挂到 `domain_tree` 里 `depth = 1` 的学科根上，
                //    树还没进库时它只能挂 0（待落位），下次启动才补得上。
                //    这一步同样幂等：正文没变就一个字节都不写。
                subject_cards::bootstrap(db);
                let db_ref: &'static db::Db = db;
                thread::spawn(move || {
 // 先把关键词向量补算一遍（本机跑模型，几毫秒一张卡）。
                    // **排在这里是因为它不联网、不依赖落位结果**，早算早好；
                    // 算不出来只记一条日志，图照样画（相似连线没有而已）。
                    keyword_embed::bootstrap(db_ref);
                    // 给界面 3 秒把第一帧画完，再开始发网络请求
                    thread::sleep(std::time::Duration::from_secs(3));
                    domain_tree::place_pending(db_ref, 0);
                });
            }
 // 探针可用率根治——自拉起 + 看门狗自愈（后台线程，不阻塞主线程）
            probe::start_watchdog();
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PROBE_SELFTEST").is_ok() {
                let app_signal = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(500));
                    probe::run_probe_selftest();
 // 自检完成即优雅退出 → 触发 RunEvent::Exit → terminate_probe
                    // （否则 200 次采样后应用常驻，探针成孤儿，无法取证「无残留」自检项）
                    app_signal.exit(0);
                });
            }
            // ── 系统托盘（**Windows 专属**：移动端没有托盘，`tauri::tray` 模块整个不存在）──
            #[cfg(windows)]
            {
 // 托盘菜单重组为产品项（打开卡片 / 设置 / 退出）。
            // 理由① 原「唤起主窗」语义并入该产品项（同为收回主窗+聚焦，名随产品）；
            //   2026-10-20 记忆库壳下线 ⇒ 产品项名改为「打开卡片」。
            // 理由② 移除「热键自检」测试项——design_v2 292 行「任何页面不得出现日志/自检/调试入口」，
            //       自检仍由 KMP_*_SELFTEST 环境变量经 ENV 调度块触发，不依赖托盘菜单。
            // ★ 2026-10-20：记忆库壳下线 ⇒ 菜单项「打开记忆库」没有对应模块了。
            //   改为「打开卡片」并落到 `#/cards`（原来那条 `#/vault` 只是靠归一化
            //   才不至于 404，菜单上却写着用户找不到的名字）。
            // ★ P4 · 多语种：三项文字来自 `ui_text`（Rust 侧唯一的文案出口），
            //   句柄存进 state —— 用户改语言时要能回来改这三行字（见 `ui_retranslate`）。
            let ui_lang = stored_ui_lang();
            let tray_items = build_tray_menu(&app.handle(), ui_lang)?;
            let menu = tray_items.menu.clone();
            app.manage(tray_items);

            // 托盘图标显式使用方案 D 绿色图标（iconcache 之外的主因：不指定则用默认窗口图标，
            // 经 tauri 的 DefaultWindowIcon 解析，个别环境退回系统默认导致「隐藏图标」不刷新）
            let tray_png = image::load_from_memory(include_bytes!("../icons/32x32.png"))
                .map_err(|e| format!("托盘图标 PNG 解码失败: {e}"))?
                .to_rgba8();
            let tray_icon = tauri::image::Image::new_owned(
                tray_png.to_vec(),
                tray_png.width(),
                tray_png.height(),
            );

            let tray = TrayIconBuilder::with_id(TRAY_ID)
                .icon(tray_icon)
                // 托盘提示里带上构建 commit：鼠标悬停即可确认版本，无需翻日志。
 // 热键从设置读—— 原先硬编码 Alt+`，
                // 用户换过键之后托盘提示会一直显示错的值。
                .tooltip(ui_lang.tray_tooltip(
                    &crate::settings::hotkey_text(),
                    env!("KMP_BUILD_COMMIT"),
                ))
                .menu(&menu)
                .menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    log(&format!("[MENU] event id={}", event.id().as_ref()));
                    match event.id().as_ref() {
                        // ⚠ 2026-09-22 修复（master 报「除退出外另两个键功能没真正实现」）：
                        //   · 原「记忆库」项原来只 show+focus、**不导航** ⇒ 改为导航到它的模块页。
                        //   · 「设置」原来靠 `window.eval` 注入 hash。改用**事件**驱动（见 navigate_app）。
                        // ★ 2026-10-20：记忆库壳下线 ⇒ 该项改名「打开卡片」、落到 `#/cards`
                        //   （id 与 match 臂同步改名，漏改就变成"点了没反应"）。
                        "cards" => navigate_app(app, "#/cards"),
                        "settings" => navigate_app(app, "#/settings"),
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    match event {
                        tauri::tray::TrayIconEvent::Click { button_state, button, .. } => {
                            // ⚠ 2026-09-22 修复（master 报「右键点托盘，任务栏里的 KMP 直接消失」）：
                            //   原实现只 match 了 button_state，**完全没看是哪个键** ——
                            //   而右键的 button_state 同样是 Up，于是右键也被当成左键，
                            //   走了一遍「主窗显隐」，表现为"右键点一下，任务栏的 KMP 没了"。
                            //   右键的语义是**弹菜单**（menu_on_left_click(false) 已负责），不该兼做显隐。
                            if button != tauri::tray::MouseButton::Left {
                                if button_state == tauri::tray::MouseButtonState::Up {
                                    log("[TRAY] 非左键（右键/中键）抬起，交给菜单处理，不做显隐");
                                }
                                return;
                            }
                            match button_state {
                                tauri::tray::MouseButtonState::Up => {
                                    log("[TRAY] Click(Left)");
                                    let app = tray.app_handle();
                                    if let Some(window) = ensure_main_window(app) {
                                        // ⚠ 2026-09-22：必须把「最小化」当成「不在前台」。
                                        //   最小化窗口 `is_visible()` 仍为 true ⇒ 原实现会执行 `hide()`
                                        //   （用户看不到任何变化），下次点击再 `show()+set_focus()`
                                        //   也**恢复不出来** ⇒ 托盘左键看起来「点了没反应」。
                                        let minimized = window.is_minimized().unwrap_or(false);
                                        let was_visible = win_is_visible(app, "app");
                                        if was_visible && !minimized {
                                            win_set_visible(app, "app", false);
                                        } else {
                                            let _ = window.unminimize();
                                            win_set_visible(app, "app", true);
                                            let _ = window.set_focus();
                                        }
                                    }
                                }
                                tauri::tray::MouseButtonState::Down => {
                                    log("[TRAY] Click(Down) 忽略");
                                }
                            }
                        }
                        tauri::tray::TrayIconEvent::DoubleClick { .. } => {
                            log("[TRAY] DoubleClick");
                            let app = tray.app_handle();
                            if let Some(window) = ensure_main_window(app) {
                                win_set_visible(app, "app", true);
                                let _ = window.set_focus();
                            }
                        }
                        _ => {}
                    }
                })
                .build(app)?;
            }

            // ── A4 启动门禁：备份目录安全性校验（无回滚不动工）──
 // W3-②：validate_backup_safety 必须被调用，不能只写函数不调用
            match vault_io::validate_backup_safety() {
                Ok(()) => log("[VAULT_IO] A4 启动门禁通过: backup 目录安全"),
                Err(e) => log(&format!("[VAULT_IO] A4 启动门禁失败(继续运行但记录警告): {}", e)),
            }

            // ── 启动残留 .tmp 清理 ──
            vault_io::cleanup_stale_tmp();

            // ── 启动热键消息泵 ──
            let cmd_tx = hotkey::start_hotkey_pump();
            let cmd_tx_arc = std::sync::Arc::new(std::sync::Mutex::new(cmd_tx));

            // 注册 armed 事件发送端
            let (armed_tx, armed_rx) = mpsc::channel::<bool>();
            hotkey::set_armed_event_tx(armed_tx);

            // 注册会话浮窗开合信号（Alt+Space → panel_toggle）。
            // 消费线程在下面与 `t03-panel-toggle` 事件**共用同一个 panel_toggle**，
            // 不另写一套显隐逻辑（两套实现必然漂移）。
            let (panel_tx, panel_rx) = mpsc::channel::<()>();
            hotkey::set_panel_toggle_tx(panel_tx);

            // Alt+Space 消费线程：与下面 `t03-panel-toggle` 事件走**同一条** panel_toggle
            // 路径（两套显隐实现必然漂移）。
            //
            // ⚠ 必须与 channel 处于**同一作用域**：本块在 `.setup()` 闭包内，
            //   而 tauri_t03_init 是另一个函数 —— 放过去会 `cannot find value panel_rx`。
            let app_panel_hk = app.handle().clone();
            thread::spawn(move || {
                while panel_rx.recv().is_ok() {
                    panel_toggle(&app_panel_hk);
                }
            });

            // 管理命令通道状态
            app.manage(HotkeyCmdTx(cmd_tx_arc));

            // ── 启动捕捉线程（鼠标钩子 + 覆盖层）──
            let capture_rx = capture::start_capture();
            log("[KMP] 捕捉线程已启动（含覆盖层 + Esc 取消）");

 // ── 启动写卡线程（M4/去重→模板写卡→双链→校验→热索引）──
            let card_tx = card_writer::start_card_writer();
            log("[KMP] 写卡线程已启动（仅非降级写卡）");
 // ── 丁：补建词卡只入库不落盘，这里补文件 ──────────
            // 为什么必须在这里（而不是紧挨着 `ensure_missing_terms` 那行）：
            //   上面 L1987 跑 `ensure_missing_terms` 时，写卡通道还没建起来，
            //   `card_writer::global_tx()` 是 `None`，发指令会全部丢掉。
            // 为什么可以同步跑：只扫一遍卡片目录 + 判 frontmatter，没有就 0 次写；
            //   实测 30 来张卡的量级是毫秒级。
            // 幂等：文件已存在的直接跳过 ⇒ 每次启动都跑也不会重复写。
            if let Some(db) = db::global() {
                term_cards::write_missing_term_files(db);
            }

            // ── M4 写卡自检（KMP_CARD_SELFTEST=1）：去重/校验/计数，走真实 card 线程 ──
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_CARD_SELFTEST").is_ok() {
                let card_st_tx = card_tx.clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(600));
                    log("[CARD][selftest] 注入场景：正常→L1重复→L2变体→空verdict(schema校验)");
                    let mk = |verdict: &str, evidence: &str, src: &str| card_writer::CardCmd {
                        verdict: verdict.to_string(),
                        evidence_text: evidence.to_string(),
                        evidence_source: src.to_string(),
                        ts: chrono::Local::now().timestamp_millis(),
                        window_label: Some("自检窗口-title-元数据".to_string()),
                        bbox: Some((100, 120, 200, 60)),
                        answer: None,
                        key_points: Vec::new(),
                        source_quote: None,
                    code: None,
                    title: None,
                    relations: vec![],
                    evidence_quality: None,
                    anchor: None,
                    text_key: None,
                    origin: None,
                    doc_ref: None,
                    // 第 24 轮 · 批4①：旧/降级/追问路径无截图
                    screenshot_path: None,                    };
                    // 1) 正常写卡
                    let _ = card_st_tx.send(mk("Rust 所有权机制是安全的内存管理模型", "Rust ownership borrowing", "uia"));
                    thread::sleep(std::time::Duration::from_millis(250));
                    // 2) L1 精确重复（同原文+同 verdict）
                    let _ = card_st_tx.send(mk("Rust 所有权机制是安全的内存管理模型", "Rust ownership borrowing", "uia"));
                    thread::sleep(std::time::Duration::from_millis(250));
                    // 3) L2 归一化变体（去空白/标点后相同）
                    let _ = card_st_tx.send(mk(" Rust   所有权  机制是安全的内存管理模型 ", "Rust - ownership , borrowing ..", "uia"));
                    thread::sleep(std::time::Duration::from_millis(250));
                    // 4) 空 verdict → schema 校验失败，不入图谱
                    let _ = card_st_tx.send(card_writer::CardCmd {
                        verdict: String::new(),
                        evidence_text: "anything".to_string(),
                        evidence_source: "uia".to_string(),
                        ts: chrono::Local::now().timestamp_millis(),
                        window_label: None,
                        bbox: None,
                        answer: None,
                        key_points: Vec::new(),
                        source_quote: None,
                    code: None,
                    title: None,
                    relations: vec![],
                    evidence_quality: None,
                    anchor: None,
                    text_key: None,
                    origin: None,
                    doc_ref: None,
                    // 第 24 轮 · 批4①：旧/降级/追问路径无截图
                    screenshot_path: None,                    });
                    // 轮询等待 card 线程异步处理完（含 L3 语义调用时长），保证计数准确
                    use std::sync::atomic::Ordering as Ord;
                    let deadline = std::time::Instant::now()
                        + std::time::Duration::from_millis(15000);
                    loop {
                        let total = card_writer::CARD_WRITTEN.load(Ord::SeqCst)
                            + card_writer::CARD_DEDUP.load(Ord::SeqCst)
                            + card_writer::CARD_FAILED.load(Ord::SeqCst);
                        if total >= 4 || std::time::Instant::now() > deadline {
                            break;
                        }
                        thread::sleep(std::time::Duration::from_millis(200));
                    }
                    log(&format!(
                        "[CARD][selftest] 计数 写入={} 去重={} 失败={} L3跳过={} L3观察档={}",
                        card_writer::CARD_WRITTEN.load(Ord::SeqCst),
                        card_writer::CARD_DEDUP.load(Ord::SeqCst),
                        card_writer::CARD_FAILED.load(Ord::SeqCst),
                        card_writer::CARD_L3_SKIP.load(Ord::SeqCst),
                        card_writer::CARD_L3_DRY_HIT.load(Ord::SeqCst),
                    ));
                });
            }

            // ── M5 联想回流自检（KMP_RECALL_SELFTEST=1）：三路召回 / top5 / 降级 / 空召回 / 复习回写 ──
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_RECALL_SELFTEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(700));
                    recall::selftest();
                });
            }

            // ── M6 收敛层自检（KMP_CONVERGE_SELFTEST=1）：小结/弱项/审计/导图/FSRS ──
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_CONVERGE_SELFTEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(800));
                    converge::selftest();
                });
            }

            // ── VAULT_IO 自检（KMP_VAULT_IO_SELFTEST=1）：原子写/备份/diff/启动校验 ──
 // W3-③/④：接入 selftest 入口 + 输出落盘 selftest_output.json
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_VAULT_IO_SELFTEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(600));
                    vault_io::selftest();
                });
            }

 // ── P0-1 实证：崩溃恢复 / 占用探测（KMP_VAULT_IO_CRASH_TEST=1）──
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_VAULT_IO_CRASH_TEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(700));
                    // ⚠ 该实证整体依赖 Win32 独占句柄（share=0）⇒ 仅 Windows 可跑。
                    #[cfg(windows)]
                    vault_io::cleanup_occupancy_demo(); // P1-D 占用探测双向实证
                    vault_io::crash_recovery_demo();
                });
            }

 // ── P0-A 实证：真实覆盖建卡→真实 backup_file("card-write") + 保留策略
            //    （KMP_CARD_OVERWRITE_TEST=1；走真实 do_write，产出非自检 label 备份证据）
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_CARD_OVERWRITE_TEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(800));
                    card_writer::selftest_overwrite_and_retention();
                });
            }

 // ── N6 实证：按卡锁并发自检（实验组/对照组双跑，KMP_LOCK_SELFTEST=1）──
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_LOCK_SELFTEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(700));
                    vault_io::lock_concurrency_selftest();
                });
            }

 // ── P0 实证：backup_files all-or-nothing（KMP_BACKUP_FAIL_TEST=1）──
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_BACKUP_FAIL_TEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(700));
                    #[cfg(windows)]
                    vault_io::backup_files_failure_demo();
                });
            }

 // ── 遗忘衰减回写引擎自检（KMP_WRITEBACK_SELFTEST=1）
            //      §16 数值链 + N2 三层 diff + N3 dry-run/apply + N4 幂等三连 + N5 backup_files("writeback")
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_WRITEBACK_SELFTEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(700));
                    writeback::selftest();
                });
            }

 // ── writeback apply 真实生产演练（KMP_WRITEBACK_APPLY_SELFTEST=1）
            //      临时 Vault 隔离 + dry-run/apply 链路真接 + backup_files("writeback") 备份目录真实验证
            //      ⑪ dry-run 不写卡  ⑫ apply 真写  ⑬ backup_files 真实产出  ④清理+环境变量恢复
            //      不动 writeback.rs / vault_io.rs 函数体，仅读返回值与备份目录。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_WRITEBACK_APPLY_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(700));
                    writeback_apply_selftest(app_h);
                });
            }

 // ── Phase 0/1 自检（KMP_PHASE0_SELFTEST=1）：
            //      ① app 窗 HWND≠0 ② list_cards 数=真实 Vault ③ get_stats 非零
            //      ④ UI 6 项侧边栏 DOM ⑤ armed 徽章切换 ⑥ 6 路由；⑥ 段为前端回填，
            //      自检线程轮询 phase0_ui_selftest_result 回收。结果落盘 selftest_output.json。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PHASE0_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1000));
                    phase0_selftest(app_h);
                });
            }

 // ── Phase 2/3 自检（KMP_PHASE1_SELFTEST=1）：8 项。
            //      ① get_stats 5 字段 ② get_card ③ get_settings ④ update_settings 拒白名单外
            //      ⑤ 仪表盘 5 StatCard ⑥ 卡片列表卡数 ⑦ 详情面板 Esc 关闭 ⑧ 召回 query_recall 触发。
            //      ⑤-⑧ 为前端回填，自检线程轮询 phase1_ui_selftest_result 回收。②-④ 含手算抽样对齐。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PHASE1_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1000));
                    phase1_selftest(app_h);
                });
            }

 // ── Phase 2 自检（KMP_PHASE2_SELFTEST=1）：**9 项**。
            //      ① settings 独立加载 ② PRODUCTION_WRITE_FILES 含 settings.rs
            //      ③ card_set_mastered 真改 status ④ review_card 拒白名单外
            //      ⑤ 复习改写后 .md diff（status 变、score 不碰）⑦ 设置改 vault_path
            //      ⑧ 数字滚动 ⑨ hover ⑩ 骨架屏。⑧⑨⑩ 前端回填。
            //      （⑥「调试内嵌 link_status」已随 `#/debug` 下线移除；编号刻意不重排。）
            settings::module_loaded_log(); // 启动日志：settings 模块独立加载

            // ── 学习区批3 保真渲染自检（KMP_STUDY_SELFTEST=1）：判据1~4。
            //      渲染在前端（pdf.js / docx-preview / markdown-it），后端出 T_ref 与元数据并判定 ——
            //      两条独立实现互相对账，才能测出"渲染有没有丢原文"（见 study/parse.rs 文件头）。
            study::module_loaded_log();
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_STUDY_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1000));
                    study::run_study_selftest(app_h);
                });
            }

            // ── 学习区批3 截图取证钩子（KMP_STUDY_SHOT=<样例文件名>）：把主窗导航到
            //      `#/study/read?doc=…`，供截图脚本采集"渲染后的原文"。
            //      为什么需要它：阅读页在本批**还没有 UI 入口**（布局属批7），
            //      没有入口就无法人工走到该路由，而批3 的证据要求 5 张渲染截图。
            //      这里复用既有的 `navigate_app`（托盘菜单同一条路径），
            //      **不新增导航项、不动 CSP、不改任何全局配置**。
            #[cfg(kmp_selftest)]
            if let Ok(name) = std::env::var("KMP_STUDY_SHOT") {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    // 等前端外壳与路由监听就绪（与其它自检同样的 1s + 余量）
                    thread::sleep(std::time::Duration::from_millis(2500));
                    match study::shot_route(&name) {
                        Ok(hash) => {
                            navigate_app(&app_h, &hash);
                            log(&format!("[STUDY][shot] 取证导航 → {hash}"));
                        }
                        Err(e) => log(&format!("[STUDY][shot] 取证导航失败: {e}")),
                    }
                });
            }
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PHASE2_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1000));
                    phase2_selftest(app_h);
                });
            }

 // ── Phase 4 后端自检（KMP_PHASE3_SELFTEST=1）：6 项（纯后端，无前端回填）。
            //      ① get_relations 对象数组兼容 ② 扁平字符串兼容 ③ card_set_mastered 真改 status
            //      ④ get_recommendations 手算 priority ⑤ 反向索引构建 ≤1 次 ⑥ 已掌握卡不进候选
            relations::module_loaded_log(); // 启动日志：relations 模块独立加载
            card_index::module_loaded_log(); // 启动日志：card_index 模块独立加载（全 Vault 索引 + 反向索引）

            // ── 存量卡片迁移（2026-09-27：删 score 体系 + 归一掌握状态）──
            //   为什么要**自动**跑而不是留个手动脚本：用户不该为了"删掉一个已下线的字段"
            //   去执行命令；而且不迁移的话，卡片文件里会长期挂着 `score:`，与"去掉 score 体系"矛盾。
            //   安全性由三件事保证（详见 card_migrate.rs）：**幂等**（只改需要改的卡）、
            //   **逐卡先备份**、**只动 frontmatter 指定行**（正文与用户手写内容逐字保留）。
            //   放独立线程：全库扫描 + 逐卡原子写在冷启动时不阻塞窗口出现。
            card_migrate::module_loaded_log();
            thread::spawn(|| match card_migrate::migrate_cards() {
                Ok(rep) => log(&format!(
                    "[MIGRATE] 启动迁移完成 {}（备份任务={}）",
                    rep.summary(),
                    card_migrate::MIGRATE_TASK
                )),
                Err(e) => log(&format!("[MIGRATE] 启动迁移失败（不阻塞启动）: {e}")),
            });

            // ── 概念关键词回填（V15 · 知识图谱地基）────────────────────────────
            //   为什么放冷启动：V15 之前的卡 `knowledge.keywords` 全空 ⇒ 它们在图谱
            //   上是孤立点，而这些卡**永远不会**再被新判读覆盖（内容去重会命中复用）。
            //   与 card_migrate 同款三件套：**幂等**（只填空卡，已有关键词的不碰）、
            //   **独立线程**（不阻塞窗口出现）、**失败不阻塞启动**。
            //   抽词规则与质量判据见 concept.rs（14 条真实标题的判据在它的测试里）。
            thread::spawn(|| {
                let Some(db) = crate::db::global() else { return };
                match concept::backfill_keywords_from_titles(&db) {
                    Ok((ok, skipped)) => {
                        log(&format!("[backfill] 启动回填完成 回填={ok} 跳过={skipped}"))
                    }
                    Err(e) => log(&format!("[backfill] 启动回填失败（不阻塞启动）: {e}")),
                }
            });

            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PHASE3_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1000));
                    phase3_selftest(app_h);
                });
            }

 // ── U6 Phase 4 性能自检（KMP_PHASE4_SELFTEST=1）：3 段判定 ⑦⑧⑨ + ⑩收尾。
            //      ⑦ 三页首次 page load ≤200ms  ⑧ 二次刷新 < 首次  ⑨ REV_INDEX_BUILDS ≤1
            //      纯只读测时，零写卡；复用 phase3_selftest 临时 Vault 隔离 + measure_ms + save_selftest_output。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PHASE4_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1000));
                    phase4_selftest(app_h);
                });
            }

 // ── UI Phase 5 打磨自检（KMP_PHASE5_SELFTEST=1）：4 段 10 项。
            //      纯前端 DOM 自检，不写 .md 卡、不需要隔离（真实 Vault _assets/_index/selftest_output.json）。
            //      流程：置 ACTIVE → emit phase5-ui-selftest → 前端 runPhase5SelfTest() 回填 phase5_ui_selftest_result → 回收判定落盘。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PHASE5_SELFTEST").is_ok() {
                PHASE5_SELFTEST_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1200));
                    phase5_selftest(app_h);
                });
            }

 // ── 调试窗移除自检（KMP_PHASE6_SELFTEST=1）：A-J 10 项静态判定。
            //      纯 Rust 侧文件 grep + webview_windows 计数，不开 thread::spawn，立即落盘 selftest_output.json。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_PHASE6_SELFTEST").is_ok() {
                phase6_selftest(app.handle());
            }

 // ── Settings API 设置入口自检（KMP_SETTINGS63_SELFTEST=1）：8 条行为型判定。
            //      ①=前端 DOM 回填；②③④⑤⑦⑧=后端；⑥=真实 DeepSeek 探活（api key 从项目外注入文件
            //      %LOCALAPPDATA%\kmp\judge-api.local.json 读取，绝不落盘/进日志）。临时 settings.json
            //      全程隔离（KMP_SETTINGS_PATH → temp），跑完 save_selftest_output → 清理 → 恢复环境。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_SETTINGS63_SELFTEST").is_ok() {
                SETTINGS63_SELFTEST_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1200));
                    settings63_selftest_run(app_h);
                });
            }

 // ── 豆包悬浮窗 + 流式自检（KMP_POPUP_SELFTEST=1）：mock 流 6 段。
            //      断言：① popup 窗句柄/size ② first-chunk<500ms ③ complete<5000ms & chunks>=3
            //      ④ popup webview DOM 三态（popup.ts 回填 popup:state=* 日志）⑤ dom-append>=3。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_POPUP_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1500));
                    popup_selftest(app_h);
                });
            }

 // ── 联网检索自检（KMP_SEARCH_SELFTEST=1）：8 条判定，纯后端。
            //      ① search_* 白名单字段 ②③ query 抽取规则实例 ④ 注入防护清洗 ⑤ 各路径计数；
            //      KMP_SEARCH_MOCK=1 时附带 mock 检索链路验证（无凭据、零网络、不伪造真实结果）。
            crate::websearch::module_loaded_log();
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_SEARCH_SELFTEST").is_ok() {
                let app_h = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1000));
                    let entries = websearch::websearch_selftest();
                    let passed = entries.iter().filter(|e| e.passed).count();
                    let failed = entries.len() - passed;
                    let out = vault_io::SelftestOutput {
                        summary_time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                        passed_count: passed,
                        failed_count: failed,
                        entries,
                    };
                    match vault_io::save_selftest_output(&out) {
                        Ok(p) => log(&format!(
                            "[SEARCH][selftest] 落盘 {}（passed={passed} failed={failed}，自检路径计数见 entries）",
                            p.display()
                        )),
                        Err(e) => log(&format!("[SEARCH][selftest] 落盘失败: {e}")),
                    }
                });
            }

            // ── 自检自动退出（KMP_SELFTEST_EXIT=1）：实证类自检不挂 GUI，跑完自动退出。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_SELFTEST_EXIT").is_ok() {
                let exit_ms: u64 = std::env::var("KMP_SELFTEST_EXIT_MS")
                    .ok().and_then(|s| s.trim().parse().ok())
                    .unwrap_or(12000);
                let app_exit = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(exit_ms));
                    app_exit.exit(0);
                });
            }

 // ── P1-G：真实 kill 测试──────────────
            // (a) KMP_CRASH_LOOP_TEST=1：持续重写固定卡（供外部 taskkill 中断）
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_CRASH_LOOP_TEST").is_ok() {
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(900));
                    vault_io::crash_loop_writer();
                });
            }
            // (b) KMP_VERIFY_CARDS=1：扫描全库，校验可解析 + 无 .tmp 残留，跑完自动退出。
            #[cfg(kmp_selftest)]
            if std::env::var("KMP_VERIFY_CARDS").is_ok() {
                let app_exit = app.handle().clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(1500)); // 让启动时 cleanup_stale_tmp 先完成
                    vault_io::verify_cards_selftest();
                    thread::sleep(std::time::Duration::from_millis(600));
                    app_exit.exit(0);
                });
            }

            // ── 模型预热（后台，不阻塞启动）：API 模式验证连通性，Ollama 模式让模型常驻 ──
            {
                let is_api = kmp_judge::is_api_mode();
                thread::spawn(move || {
                    let t0 = Instant::now();
                    if is_api {
                        let cfg = kmp_judge::OpenAICfg::default();
                        let r = kmp_judge::pre_warm_openai(&cfg);
                        match r {
                            Ok(_) => log(&format!(
                                "[JUDGE][phase=prewarm] API 连通性验证通过 cold_ms={}ms model={} base_url={}",
                                t0.elapsed().as_millis(), cfg.model, cfg.base_url
                            )),
                            Err(e) => log(&format!(
                                "[JUDGE][phase=prewarm] ⚠ API 校验失败（判读将降级为形态三）。请检查 KMP_JUDGE_BASE_URL/KMP_JUDGE_API_KEY 配置: {} cold_ms={}ms",
                                e, t0.elapsed().as_millis()
                            )),
                        }
                    } else {
                        let pw_cfg = kmp_judge::OllamaCfg::default();
                        let r = kmp_judge::pre_warm_ollama(&pw_cfg);
                        match r {
                            Ok(_) => log(&format!("[JUDGE][phase=prewarm] 预热完成 cold_ms={}ms 模型已常驻", t0.elapsed().as_millis())),
                            Err(e) => log(&format!(
                                "[JUDGE][phase=prewarm] ⚠ 启动期 Ollama 校验失败（判读将降级为形态三，不影响捕捉/浮窗）。请确认已启动 Ollama（`ollama serve`）且模型可用: {} cold_ms={}ms",
                                e, t0.elapsed().as_millis()
                            )),
                        }
                    }
                });
            }


            // capture 事件转发线程 → 前端
            let app_handle_capture = app.handle().clone();
            thread::spawn(move || {
                for event in capture_rx {
                    match event {
                        capture::CaptureEvent::Done { x, y, w, h, points, auto_expanded, scroll_offset, image_path, verdict } => {
                            log(&format!(
                                "[EVENT] LassoDone bbox=({},{},{},{}) 点数={} auto_expanded={} scroll=({},{}) img={}",
                                x, y, w, h, points.len(), auto_expanded, scroll_offset.0, scroll_offset.1, image_path
                            ));

 // 圈选几何（点列/自动扩展标记/滚动平移/截图）随链路走
                            let lasso_pts = points;
                            let lasso_expanded = auto_expanded;
                            let lasso_scroll = scroll_offset;
                            let lasso_img = image_path.clone();

                            // ── ★ 2026-11-18 · B 步：把「松手这一刻的形状」立刻告诉界面 ──
                            //
                            // 为什么必须**这么早**（在探针/判读之前）：用户松手之后很可能
                            // 立刻接着滚动甚至翻页。若等卡片出来（几秒后）才去量"这块内容
                            // 在屏幕哪儿"，量到的已经是另一个位置 ⇒ 痕迹会歪。
                            // 所以几何在**这里**就锁定并递出去，界面自己换算成页内比例坐标；
                            // 之后卡片出来时再补一个编号，把痕迹和卡绑上。
                            //
                            // ⚠ 这一步只是**通知**，不影响下面任何一条既有链路：
                            //   发不出去（界面没在听/窗口没开）就什么也不发生。
                            let trace_seq = trace_bridge::next_seq();
                            trace_bridge::emit_captured(
                                &app_handle_capture,
                                trace_seq,
                                &lasso_pts,
                                (x, y, w, h),
                                lasso_scroll,
                                &lasso_img,
                                &verdict,
                            );
                            log(&format!(
                                "[TRACE] 已通知界面：seq={} 点数={} scroll=({},{}) 判定={}（此后判读期间的滚动不影响形状）",
                                trace_seq,
                                lasso_pts.len(),
                                lasso_scroll.0,
                                lasso_scroll.1,
                                verdict.summary()
                            ));

 // ①capture.done：选区 bbox 有效性 + 是否为空 + 图像是否产出
                            let sel_valid = w >= 8 && h >= 8;
                            let img_ok = !image_path.is_empty();
                            log(&format!(
                                "[①capture.done] bbox=({},{},{},{}) 坐标尺寸有效(w>=8&&h>=8)={} 空选区={} 图像产出={}",
                                x, y, w, h, sel_valid, w == 0 && h == 0, img_ok
                            ));

                            // 记录捕获起始时间戳（整链路时延基准）
                            let start_ms = chrono::Local::now().timestamp_millis();
                            let card_tx_inner = card_tx.clone();

                            // ① capture.done（调试窗已移除，主窗走 advancePipeline 兜底推进）
                            log("[EVENT] capture.done 已触发（先于探针）");

                            // ② 探针异步请求（独立线程 + 有界超时，绝不阻塞 capture 链路）
                            let app_probe = app_handle_capture.clone();
                            // 探针与模型可能乱序返回。此处固定本次圈选的编号和模式。
                            static CAPTURE_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                            let capture_id = CAPTURE_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            let language_capture = crate::settings::capture_task_is_lang();
                            // 圈选改造 B3：本地认字开关**每次圈选读一次**（不缓存 —— 用户在设置页
                            // 关掉后，下一笔圈选就该生效，不需要重启）。
                            let ocr_on = crate::settings::local_ocr_enabled();
                            log(&format!(
                                "[PROBE] 本地认字开关 local_ocr_enabled={}（关 = 探针不读图，文字证据只可能来自选中文本）",
                                ocr_on
                            ));
                            probe::request_context_async(
                                Some((x, y, w, h)),
                                if image_path.is_empty() { None } else { Some(image_path.clone()) },
                                ocr_on,
                                move |packet| {
                                    match packet {
                                        Some(p) => {
                                            log("[EVENT] 探针完成，emit probe.ready");

 // ②probe.ready：回读文本长度/是否为空/来源（uia/ocr）
                                            let focus_len = p.focus.as_ref()
                                                .and_then(|f| f.name.as_ref().or(f.selected_text.as_ref()))
                                                .map(|s| s.chars().count()).unwrap_or(0);
                                            let ocr_len = p.ocr.as_ref()
                                                .and_then(|o| o.text.as_ref())
                                                .map(|s| s.chars().count()).unwrap_or(0);
                                            let ocr_lq = p.ocr.as_ref()
                                                .and_then(|o| o.low_quality).unwrap_or(false);
                                            log(&format!(
                                                "[②probe.ready] probe_ms={}ms 文本->uia(focus)长度={} ocr长度={} ocr低质={} 是否空文本={} deg={} ocr_enabled={}",
                                                p.probe_ms.unwrap_or(0),
                                                focus_len, ocr_len, ocr_lq,
                                                focus_len + ocr_len == 0,
                                                p.degradation.clone().unwrap_or_default(),
                                                ocr_on
                                            ));
                                            // probe.ready（调试窗已移除，主窗走 advancePipeline 兜底推进）

                                            // ③ judge 链：独立线程跑 Ollama/API 判读，有界超时 + 降级，
                                            //    绝不阻塞 capture.done / probe.ready。
                                            let app_judge = app_probe.clone();
                                            let card_tx_judge = card_tx_inner.clone();
 // popup 流式展示（并行，不参与写卡；写卡由同步判定链保证结构化字段）
                                            let app_popup = app_probe.clone();
                                            // 2026-09-22 判读交互改版：判读反馈改到侧栏，
                                            // 此处需要一份 panel 句柄（原来只有 popup）。
                                            let app_panel = app_probe.clone();
                                            // 圈选改造 B4：背景采集整体下线，只剩落库骨架（来源/时间/自动扩展/档位）。
                                            // 这里**不再有 prompt_block** —— 网址/窗口/项目/上下文一行都不进 prompt。
                                            let meta = context::CaptureMeta::from_probe(&p, lasso_expanded);
                                            log(&format!(
                                                "[T02] 元信息 source_type={} deg={} auto_expanded={}（背景采集已下线）",
                                                meta.source_type, meta.degradation, meta.auto_expanded
                                            ));
                                            let jpkt: Result<kmp_judge::JudgeContextPacket, String> = {
 // P0-1：把圈选截图（bbox 裁剪 + 缩放≤1024 + JPEG base64）注入判读包
                                                let vision_url = if kmp_judge::judge_vision_enabled() && !lasso_img.is_empty() {
                                                    match kmp_judge::png_path_to_vision_data_url(&lasso_img) {
                                                        Ok((url, bytes)) => {
                                                            log(&format!("[JUDGE][vision] image_bytes={bytes} source={lasso_img}"));
                                                            Some(url)
                                                        }
                                                        Err(e) => {
                                                            log(&format!("[JUDGE][vision] 截图不可用（走纯文本）: {e}"));
                                                            None
                                                        }
                                                    }
                                                } else {
                                                    // 第 29 轮：**这条 else 原来完全静默**。
                                                    //
                                                    // 实测事故（2026-09-23 22:11）：master 圈了一块**有内容**的区域，
                                                    // 判读结果却是「KMP 会话面板无文本区域」。查日志发现
                                                    // `[JUDGE][vision]` 0 条 —— 而这条 else 不留任何痕迹，
                                                    // 所以「图没送上去」这件事在日志里根本看不出来。
                                                    // 根因：`settings.judge_vision_enabled = false`（代码默认 true）。
                                                    //
                                                    // ⇒ 分三种情形各记一行。「视觉判读被关掉」这种情况**必须响亮**：
                                                    //   它会让模型在近乎空的文本上硬给结论，而用户以为图被看了。
                                                    if lasso_img.is_empty() {
                                                        log("[JUDGE][vision] 无截图路径 ⇒ 纯文本判读");
                                                    } else if !kmp_judge::judge_vision_enabled() {
                                                        log("[JUDGE][vision][warn] ★ 视觉判读已关闭（settings.judge_vision_enabled=false）⇒ 本次**未把截图送给模型**；若圈选区没有可读文本，模型只能凭空判断");
                                                    } else {
                                                        log("[JUDGE][vision] 未附带截图的未知原因 ⇒ 纯文本判读");
                                                    }
                                                    None
                                                };
                                                serde_json::to_value(&p)
                                                    .map_err(|e| e.to_string())
                                                    .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
                                                    .map(|mut jp: kmp_judge::JudgeContextPacket| {
                                                        // 圈选改造 B4：不再注入背景块。
                                                        // `jp.background` 保留作「参考资料」载体 —— 下面只放联网检索材料。
                                                        jp.image_data_url = vision_url;
                                                        // 批 C2：背景关联强度（设置值只能在这里读）
                                                        jp.bg_link = crate::settings::answer_bg_link();
                                                        // B10：提示词版本 + 自定义模板（同样只能在这里读）
                                                        jp.prompt_variant = kmp_judge::PromptVariant::from_setting(
                                                            &crate::settings::prompt_variant(),
                                                        );
                                                        jp.prompt_custom = Some(crate::settings::prompt_custom());
                                                        log(&format!(
                                                            "[JUDGE][prompt] variant={:?} custom_chars={}",
                                                            jp.prompt_variant,
                                                            jp.prompt_custom.as_deref().unwrap_or("").chars().count()
                                                        ));
                                                        jp
                                                    })
                                            };
 // P0-2 调研：判读 prompt 实际字节数（对照短/长请求耗时特征）
                                            let prompt_bytes = jpkt
                                                .as_ref()
                                                .map(|pkt| kmp_judge::model_prompt_json(pkt).len())
                                                .unwrap_or(0);
                                            thread::spawn(move || {
                                                let t0 = Instant::now();
 // P0-2：判读开始 → 复位取消标记 + 立即弹窗给出可见反馈（不等联网检索）。
                                                // 「正在判读…」此时即对用户可见，随后检索/流式等待期间进度计数逐秒刷新。
                                                CANCEL_JUDGE.store(false, std::sync::atomic::Ordering::SeqCst);
                                                kmp_judge::set_judge_cancel(false); // 新一轮判读复位请求层取消标记
                                                // 2026-09-22 判读交互改版：**不再弹独立判读窗**（master：
                                                // 「我不想要这个判读的弹窗，毫无意义，应该在 kmp 会话弹窗里提示正在判读中」）。
                                                // 改为判读一开始就**打开侧栏**并在其中显示「正在判读」占位。
                                                //
                                                // ⚠ 顺序很重要：侧栏必须在**判读开始**时打开，
                                                // 而不是等判读完（原来 2172 行才 open）—— 否则等待期侧栏是空的，
                                                // "正在判读中"没有任何地方可显示。
                                                open_panel_near_ball(&app_panel);
                                                // 第 29 轮 · ①：payload 原来是个**空对象**，
                                                // 前端拿不到圈选文本 ⇒ 建不出「用户侧圈选条」。
                                                // 现在带上 `text` + `role`，前端就能在**回答之前**
                                                // 先插一条（master：「圈选截图应该在回答之前，类似于用户发的截图」）。
                                                // ⚠ 位置必须在这里定：回答一开始流式，就再也插不到它前面了。
                                                let panel_sel_text: String = jpkt
                                                    .as_ref()
                                                    .ok()
                                                    .map(kmp_judge::normalize)
                                                    .and_then(|ji| ji.text.clone())
                                                    .unwrap_or_default();
                                                // 圈选来源：优先取判读包里的 `text_source`，
                                                // 拿不到就按「真选区」记 —— 这条路径能走到
                                                // 语言学习，前提就是 `lang::pick_source()`
                                                // 已经从选区/OCR 里挑出了可用文本。
                                                let panel_sel_source: String = jpkt
                                                    .as_ref()
                                                    .ok()
                                                    .map(kmp_judge::normalize)
                                                    .map(|ji| match ji.text_source {
                                                        kmp_judge::TextSource::Uia => "uia:selection",
                                                        kmp_judge::TextSource::Ocr => "ocr",
                                                        kmp_judge::TextSource::None => "uia:selection",
                                                    })
                                                    .unwrap_or("uia:selection")
                                                    .to_string();
                                                let panel_sel_role: &str =
                                                    if meta.auto_expanded { "selection_ctx" } else { "selection" };
                                                // 圈选截图随「判读开始」一起发给前端：
                                                // 原有贴图路径靠 `t03-knowledge-saved`(kid) →
                                                // `selection_screenshot(kid)` 查库取图，而**语言学习链路
                                                // 刻意不写知识库**（没有 kid、不发那个事件）⇒ 圈选条
                                                // 会一直空着。截图是附加信息：读不到就留空，不报错。
                                                let shot_url = if lasso_img.is_empty() {
                                                    None
                                                } else {
                                                    match std::fs::read(&lasso_img) {
                                                        Ok(bytes) if !bytes.is_empty() => Some(format!(
                                                            "data:image/png;base64,{}",
                                                            kmp_judge::dpapi::b64_encode(&bytes)
                                                        )),
                                                        _ => None,
                                                    }
                                                };
                                                let _ = app_panel.emit_to(
                                                    "kmp-panel",
                                                    "t03-panel-judging",
                                                    &serde_json::json!({
                                                        "capture_id": capture_id,
                                                        "language": language_capture,
                                                        "text": panel_sel_text,
                                                        "role": panel_sel_role,
                                                        // 第 32 轮：UIA 常把「整个文本节点」当选中文本返回
                                                        // （实测 bbox 145×47 给了 143 字）⇒ 让界面**如实说明**，
                                                        // 而不是把它当成「你圈了这么多」。只用于展示，不改判定。
                                                        "over_capacity": kmp_judge::selected_text_overflows_bbox(
                                                            &panel_sel_text,
                                                            Some((x, y, w, h)),
                                                        ),
                                                        "shot": shot_url,
                                                    }),
                                                );
                                                log("[JUDGE][progress] t=0s 侧栏已展开并提示「正在判读」");
  // ── 语言学习模式分叉（2026-12-07 · 阶段 2）──────────────────────────────
                                                // 为什么放在这里、且**不改 `run_popup_stream` 本身**：
                                                // 它是原判读链路的唯一入口，被单请求主路径、回落路径、
                                                // 主题图谱三处共用。在它前面 if 分叉，原链路**零改动**，
                                                // 回滚就是删掉这个 if —— 把语言模式插进它内部则相反，
                                                // 一旦要退，改过的每一行都得重新验证。
                                                //
                                                // 时机选在「侧栏已展开」之后：用户此时已经看到
                                                // 「正在判读」和圈选条，语言卡接在同一位置，视觉上是同一件事。
                                                //
                                                // 判据三条，缺一不可：
                                                //   ① 设置里切到了语言学习（悬浮球右键）；
                                                //   ② 有可用的英文文本（非英语回落，见 lang::should_handle）；
                                                //   ③ 用户没在这一瞬间取消。
                                                //
                                                // 2026-12-08 实测补漏：②的「文本」不一定来自 UIA/OCR。
                                                // 本地认字默认关（`local_ocr_enabled=false`），圈 PDF/图片
                                                // 里的词时 UIA 拿不到选中文本 ⇒ `panel_sel_text` 是空串，
                                                // 原来这里直接判 false、回落普通讲解（用户看到的是普通回答）。
                                                // 而同一时刻判读包里**有截图**（`image_data_url`），普通链路
                                                // 正是靠它让多模态看图识字的。⇒ 文本为空时先用同一张图
                                                // 让模型抄出英文，再走下面原来的三档链路 —— 分档/提示词/
                                                // 渲染/落库全部零改动，只在前面补一次图→字。
                                                if language_capture
                                                    && !CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst)
                                                {
                                                    let mut lang_text = panel_sel_text.clone();
                                                    let mut lang_source = panel_sel_source.clone();
                                                    // 只在**完全没有文本**时补一次视觉识别：
                                                    // 有文本但非英文（用户圈了中文）应直接回落，不该白花一次图→字调用。
                                                    if lang_text.trim().is_empty() {
                                                        let vision = jpkt
                                                            .as_ref()
                                                            .ok()
                                                            .and_then(|p| p.image_data_url.clone());
                                                        if let Some(img) = vision {
                                                            match crate::lang::run::read_text_from_image(&img) {
                                                                Ok(t) if crate::lang::should_handle(&t) => {
                                                                    log(&format!(
                                                                        "[LANG][vision] 从截图读出英文 {:?}（{} 字）",
                                                                        &t.chars().take(40).collect::<String>(),
                                                                        t.chars().count()
                                                                    ));
                                                                    lang_text = t;
                                                                    // 来源改成 OCR（界面显示「屏幕文字识别」），
                                                                    // 存卡 frontmatter 也如实记它是从图读出来的。
                                                                    lang_source = "ocr".to_string();
                                                                }
                                                                Ok(t) => log(&format!(
                                                                    "[LANG][vision] 图中文字非英文/不可用（{} 字）⇒ 回落讲解",
                                                                    t.chars().count()
                                                                )),
                                                                Err(e) => log(&format!(
                                                                    "[LANG][vision][warn] 图中文字识别失败：{e} ⇒ 回落讲解"
                                                                )),
                                                            }
                                                        } else {
                                                            log("[LANG][vision] 无截图可用（视觉关闭或纯文本圈选）⇒ 回落讲解");
                                                        }
                                                    }
                                                    if crate::lang::should_handle(&lang_text) {
                                                        let tier = crate::lang::classify(&lang_text);
                                                        log(&format!(
                                                            "[LANG][dispatch] 语言学习模式接管（tier={:?} chars={} source={}）",
                                                            tier,
                                                            lang_text.chars().count(),
                                                            lang_source
                                                        ));
                                                        let outcome = crate::lang::run::run_lang_chain(
                                                            app_panel.clone(),
                                                            lang_text.clone(),
                                                            tier,
                                                            &lang_source,
                                                            Some(capture_id),
                                                        );
                                                        log(&format!(
                                                            "[LANG][done] ok={} chars={} batches={} total_ms={} err={:?}",
                                                            outcome.ok,
                                                            outcome.chars,
                                                            outcome.batches,
                                                            outcome.total_ms,
                                                            outcome.error
                                                        ));
                                                        // 语言链路跑完就结束本轮判读线程：
                                                        // 不联网检索、不写讲解卡、不落知识库。
                                                        // 收口悬浮球在 wait_stream_with_progress 里做，
                                                        // 这条路径没走那个函数，所以这里自己收口。
                                                        app_shell::settle_ball_state(&app_panel);
                                                        return;
                                                    }
                                                }
 // ③judge.start：按 provider 路由（API 或 Ollama）
                                                let provider_label = if kmp_judge::is_api_mode() { "api" } else { "ollama" };
                                                log(&format!(
                                                    "[③judge.start] 判读开始（provider={} 独立线程，>timeout={}ms retries={} prompt_bytes={}）",
                                                    provider_label,
                                                    if kmp_judge::is_api_mode() { kmp_judge::openai_timeout_ms() } else { 10000 },
                                                    if kmp_judge::is_api_mode() { kmp_judge::openai_retries() } else { 1 },
                                                    prompt_bytes
                                                ));
 // ── P0-1：单请求主路径 ──
                                                // 一次圈选只发 1 次 API 请求：run_popup_stream 内部弹窗 + 流式（打字机）+ 收集全文。
                                                // 流式产出完整正文 → 主成功（直接写卡 + 落库 + recall）；
                                                // 流式失败/空/超时 → 回落 unified_judge（非流式，异常路径才发第 2 次请求）。
 // ── 联网检索（每次必搜；失败/超时/零结果各路径回落）──
                                                // 圈选改造 B7：**先让模型出检索词**再搜（master 拍板"一律先规划"）。
                                                // 规划失败/被禁用/联网未配置 ⇒ 编排内部回落 `extract_query`，不比改造前差。
                                                let po = {
                                                    let ji = jpkt.as_ref().ok().map(kmp_judge::normalize);
                                                    let evidence = ji.as_ref().and_then(|j| j.text.clone()).unwrap_or_default();
                                                    // 复用判读包里已经编好的视觉 data URL：纯图圈选时它是规划的唯一信息源
                                                    let plan_img = jpkt
                                                        .as_ref()
                                                        .ok()
                                                        .and_then(|p| p.image_data_url.clone());
                                                    crate::log(&format!(
                                                        "[SEARCH][query] evidence_chars={}（B7：先规划，规则抽取仅作回落）",
                                                        evidence.chars().count()
                                                    ));
                                                    crate::websearch::plan_and_search(&evidence, |ev| {
                                                        plan_search_queries(ev, plan_img.as_deref())
                                                    })
                                                };
                                                for (i, r) in po.rounds.iter().enumerate() {
                                                    crate::log(&format!(
                                                        "[SEARCH][round] r={}/{} src={} q=\"{}\" path={} payload={} elapsed_ms={}",
                                                        i + 1,
                                                        po.rounds.len(),
                                                        r.source,
                                                        r.query,
                                                        r.outcome.path,
                                                        r.outcome
                                                            .block
                                                            .as_deref()
                                                            .map(crate::websearch::block_has_payload)
                                                            .unwrap_or(false),
                                                        r.outcome.elapsed_ms
                                                    ));
                                                }
                                                crate::log(&format!(
                                                    "[SEARCH][final] rounds={} path={} snippets={} stage_ms={} plan_ok={}",
                                                    po.rounds.len(),
                                                    po.path,
                                                    po.snippets.len(),
                                                    po.elapsed_ms,
                                                    po.plan.ok
                                                ));
                                                // Deref 到最终采用那一轮的 SearchOutcome ⇒ 下游字段访问一行不用改
                                                let search_out = &po;
                                                // 面板标注：本次是否联网（仅开启后才有意义；disabled 时零行为变化、不打扰）
                                                if search_out.path != "disabled" {
                                                    let used = matches!(search_out.path, "success" | "success_mock");
                                                    let rounds = po.rounds.len();
                                                    let detail = if used {
                                                        let base = format!("本次已联网检索 · {} 条来源", search_out.snippets.len());
                                                        if rounds > 1 {
                                                            format!("{base}（第 {rounds} 次命中备选词）")
                                                        } else {
                                                            base
                                                        }
                                                    } else {
                                                        let base = format!(
                                                            "本次未联网（{}）",
                                                            kmp_judge::strip_no_key_mark(&search_out.reason)
                                                        );
                                                        if rounds > 1 {
                                                            format!("{base}（已检索 {rounds} 次）")
                                                        } else {
                                                            base
                                                        }
                                                    };
                                                    // 新增 three 个只增不改的字段：panel.ts 只读 used/path/detail，
                                                    // 多出来的键被忽略 ⇒ 前端零改动。
                                                    let _ = app_popup.emit_to(
                                                        "kmp-panel",
                                                        "t03-search-note",
                                                        &serde_json::json!({
                                                            "capture_id": capture_id,
                                                            "used": used,
                                                            "path": search_out.path,
                                                            "detail": detail,
                                                            "rounds": rounds,
                                                            "plan_ok": po.plan.ok,
                                                            "queries": po.used_queries,
                                                        }),
                                                    );
                                                }
                                                let search_elapsed_ms = search_out.elapsed_ms;
                                                // 检索+规划占用的预算从模型 30s 总预算中扣除
                                                // （端到端仍 ≤30s；JUDGE_TIME_BUDGET_MS，2026-09-22 起由 25s 提到 30s）
                                                // ⚠ `elapsed_ms` 已是「规划 + 全部轮次」的合计（见 PlanOutcome），减法不用改。
                                                let model_budget_ms = kmp_judge::JUDGE_TIME_BUDGET_MS
                                                    .saturating_sub(search_elapsed_ms)
                                                    .max(1000);
                                                let stream_ok: Option<StreamRunOutcome> = match &jpkt {
                                                    Ok(p) => {
                                                        let mut p2 = p.clone();
                                                        // 批 C2：流式包同样带上关联强度
                                                        p2.bg_link = crate::settings::answer_bg_link();
                                                        if let Some(block) = &search_out.block {
                                                            p2.background = Some(match p2.background.take() {
                                                                Some(b) => format!("{b}\n\n{block}"),
                                                                None => block.clone(),
                                                            });
                                                        }
                                                        let rx = run_capture_stream(app_popup.clone(), p2, false, capture_id);
 // P0-2：等待流式结果期间反复给用户可见的进度反馈（每秒），
                                                        // 并轮询取消标记（popup ESC/× → judge_abort），取消即终止、不回落不写库。
                                                        match wait_stream_with_progress(rx, model_budget_ms, &app_popup, t0) {
                                                            Some(o) if o.ok && !o.full.trim().is_empty() => Some(o),
                                                            Some(o) => {
                                                                log(&format!(
                                                                    "[STREAM][phase=single-fallback] 流式空输出（{}），回落非流式",
                                                                    o.detail
                                                                ));
                                                                None
                                                            }
                                                            None => {
                                                                if CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst)
                                                                {
                                                                    log("[JUDGE][progress] 用户已中止判读：不回落、不写卡、不落库");
                                                                } else {
                                                                    log("[STREAM][phase=single-fallback] 流式结果等待超时/中断，回落非流式");
                                                                }
                                                                None
                                                            }
                                                        }
                                                    }
                                                    Err(e) => {
                                                        log(&format!(
                                                            "[STREAM][phase=single-fallback] 判读包构造失败（{e}），回落非流式"
                                                        ));
                                                        None
                                                    }
                                                };
                                                if let Some(o) = stream_ok {
                                                    // ✅ 主路径成功（1 次请求）：流式正文 → 写卡 + 落库 + recall
                                                    if let Some(pkt) = jpkt.as_ref().ok() {
                                                        let verdict_short = "已懂";
                                                        let ji = kmp_judge::normalize(pkt);
                                                        let src_label = match ji.text_source {
                                                            kmp_judge::TextSource::Uia => "uia".to_string(),
                                                            kmp_judge::TextSource::Ocr => "ocr".to_string(),
                                                            kmp_judge::TextSource::None => "none".to_string(),
                                                        };
                                                        let ev_text = ji.text.clone();
                                                        log(&format!(
                                                            "[JUDGE][phase=judge] 单流式主路径成功 first_token_ms={:?} chunks={} chars={} total_ms={}ms",
                                                            o.first_token_ms, o.chunks, o.chars, o.total_ms
                                                        ));
                                                        // T04 落库（persist：知识行 + 背景 + 圈选；title/summary/body_md 取自流式全文）
 // P0-2：落库前最后守卫 —— 用户已中止（ESC/×）则跳过（不写半截数据）
 // P0-2：**落库提到写卡之前** —— 先取得 SQLite 的 code，
                                                        // 写卡时写进 frontmatter，两侧才有稳定的关联主键。
                                                        // （改动前是「先投递写卡、后落库」，卡片拿不到 code，
                                                        //   rebuild 每次都要「补写编号」，双写无从 join。）
 // T2：要点纯本地抽取（模板已强制「每段一个要点」，
                                                        // 按段抽首句即等于取要点），补上卡片「### 要点」段的素材。
                                                        // 改动前此处传 `&[]` → 该段在主链路上从不生成。
 // Q2：剥离流末尾的结构化块 —— 它只服务 UI 渲染，
                                                        // **绝不能进卡片正文**（否则 JSON 会被写进知识卡）。
                                                        let (answer_clean, answer_struct) =
                                                            kmp_judge::parse_ai_suggestions(&o.full);
                                                        let answer_clean = if answer_clean.trim().is_empty() {
                                                            o.full.clone()
                                                        } else {
                                                            answer_clean
                                                        };
                                                        // 要点优先用**模型自己给的索引**（质量高于本地启发式），缺失时回落。
                                                        let key_points = match &answer_struct {
                                                            Some(s) if !s.index.is_empty() => s
                                                                .index
                                                                .iter()
                                                                .take(kmp_judge::KEY_POINTS_MAX)
 // E2：**主路径**同样剥净行内星号。
                                                                // `derive_key_points` 只是 index 缺失时的兜底 ——
                                                                // 这条才是主路径，而模型按规范
                                                                // 「分点用加粗短句起头」产出时 index 条目常带 `**`。
                                                                .map(|t| {
                                                                    t.chars()
                                                                        .filter(|c| *c != '*')
                                                                        .collect::<String>()
                                                                        .trim()
                                                                        .to_string()
                                                                })
                                                                .filter(|t| !t.is_empty())
                                                                .collect::<Vec<_>>(),
                                                            _ => kmp_judge::ask_quality::derive_key_points(
                                                                &answer_clean,
                                                                kmp_judge::KEY_POINTS_MAX,
                                                                kmp_judge::KEY_POINT_MAX_CHARS,
                                                            ),
                                                        };
                                                        let mut persisted_code: Option<String> = None;
                                                        // 最终方案 A-1：与 SQLite 同源的标题，随写卡命令投递（DB 与 Vault 标题必须同源同值）。
// 最终方案批 B · P0-1a：本次是否新建了 knowledge 行（false = 复用既有卡 ⇒ 不投递写卡）。
                                                        let mut persisted_title: Option<String> = None;
                                                        let mut persisted_is_new = false;
 // ── 2026-11-23 · / m00378 ③ ──────────
                                                        // 标题必须**与关键词同源**：模型给的 card_title 里若一个
                                                        // 关键词都没出现，就说明它在替用户做概括（实测圈选
                                                        // 「新致杯」却给出「冠名杯赛的命名方式」）⇒ 作废这条
                                                        // 标题，改用它抄自圈选原文的关键词本身。
                                                        // ⚠ 关键词必须在 persist **之前**算好：标题在落库时定死，
                                                        //   而原先 terms 是落库后才算的（顺序颠倒 ⇒ 校验无从下手）。
                                                        let terms_pre: Vec<String> = {
                                                            let mut v: Vec<String> = Vec::new();
                                                            if let Some(s) = answer_struct.as_ref() {
                                                                for t in s.terms.iter() {
                                                                    let term = t.term.trim();
                                                                    if term.is_empty() {
                                                                        continue;
                                                                    }
                                                                    v.push(term.to_string());
                                                                }
                                                            }
                                                            // 跨概念去重（归一后），保序 —— 模型两个概念可能给同一个词
                                                            let mut seen =
                                                                std::collections::HashSet::new();
                                                            v.retain(|k| {
                                                                let n = crate::concept::normalize(k);
                                                                !n.is_empty() && seen.insert(n)
                                                            });
                                                            v
                                                        };
                                                        let card_title_for_persist: Option<String> =
                                                            crate::knowledge::resolve_card_title_hint(
                                                                answer_struct
                                                                    .as_ref()
                                                                    .and_then(|s| s.card_title.as_deref()),
                                                                &terms_pre,
                                                            );
                                                        if !CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst) {
                                                        if let Some(db) = crate::db::global() {
                                                            match context::persist_card_and_selection(
                                                                db,
                                                                &meta,
                                                                verdict_short,
                                                                // 批 B · P0-1a：与 CardCmd::evidence_text 同一个串（去重指纹的输入）
                                                                ev_text.as_deref().unwrap_or(""),
                                                                &answer_clean,
                                                                &key_points,
                                                                start_ms,
                                                                &lasso_pts,
                                                                (x, y, w, h),
                                                                lasso_scroll,
                                                                Some(&lasso_img),
                                                                // 第 28 轮 · Q1-B 接线：模型在同一个 `[KMP_SUGGEST]` 块里给的
                                                                // **卡片标题**。这是流式主路径（覆盖绝大多数场景）——
                                                                // 只有它才能从 UIA 那种「整块文本」里认出用户真正圈的那个词。
                                                                card_title_for_persist.as_deref(),
                                                            ) {
                                                                Ok(pc) => {
                                                                    // 2026-10-21 知识图谱：关键词落库（V15）+ 学科落库（V16/V17）。
                                                                    // 为什么放这里而不是改 `insert_knowledge` 的签名：
                                                                    //   那函数有 40+ 调用点（大半是测试），改签名会连锁爆掉；
                                                                    //   而这里已经拿到 `pc.knowledge_id`，补一条 UPDATE 即可。
                                                                    // 为什么空数组也要写：去重命中**复用**既有行时，
                                                                    //   若不清空，上一轮的关键词会残留在这一行上（图文不符）。
                                                                    // 只存「词」，不存 gloss —— gloss 是解释，只给概念卡正文用。
                                                                    //
 // ★ 口径（2026-10-21 · / m02969 / m03015 拍板）：
                                                                    //   关键词**只收模型从圈选内容里看到的原词**。
                                                                    //   上一版这里跑过 `wordnet::expand_concept`，会给每个词补
                                                                    //   同义/上位邻居 —— 圈「参考面的变化」时卡片关键词从 1 个
                                                                    //   变成 5 个（`基准面` 是同义派生、`塑性变形` 是上位派生），
                                                                    //   master 的原话是「我根本就没有其他关键词」。
                                                                    //   ⇒ 派生逻辑已整块删除（连 `expand_concept` 函数一起），
                                                                    //     这里只做**归一化去重**，一个词都不加。
                                                                    // 2026-11-23：这份去重**提前到 persist 之前**算好了（`terms_pre`），
                                                                    //   因为标题要拿它做校验 —— 标题在落库那一刻就定死。
                                                                    //   这里直接复用，不再重算一遍（两处算错就会出现「标题校验用
                                                                    //   一份词、落库又用另一份词」的诡异不一致）。
                                                                    let terms_now: Vec<String> = terms_pre.clone();
                                                                    if let Err(e) = crate::knowledge::set_keywords(
                                                                        db,
                                                                        pc.knowledge_id,
                                                                        &terms_now,
                                                                    ) {
                                                                        log(&format!(
                                                                            "[TERMS] 关键词写入失败 kid={} err={}",
                                                                            pc.knowledge_id, e
                                                                        ));
                                                                    } else {
                                                                        log(&format!(
                                                                            "[TERMS] 关键词落库 kid={} terms={:?}",
                                                                            pc.knowledge_id, terms_now
                                                                        ));
                                                                    }
                                                                    // 学科落库（V16 建列 / V17 换体系）：**一张卡只挂一个谱系**。
                                                                    // 学科只认模型给的 `card_domain`：给了且在 29 类白名单里就用，
                                                                    // 否则（模型没给 / 给了越界代号）⇒ 未分类（空数组），
                                                                    // **绝不猜一个最近的顶上**。
                                                                    // 空也要写：同 `set_keywords`，防重复圈选复用行时残留旧类别。
                                                                    // （词库兜底已随 wordnet 模块移除；此前词库文件本就不随源码分发，
                                                                    //   实际运行时 global() 恒为 None，行为与现在完全一致。）
                                                                    let card_domain = answer_struct
                                                                        .as_ref()
                                                                        .map(|s| s.card_domain.trim().to_string())
                                                                        .unwrap_or_default();
                                                                    let from_model =
                                                                        kmp_judge::domains::is_valid_domain(&card_domain);
                                                                    let domains_now: Vec<String> = if from_model {
                                                                        vec![card_domain.clone()]
                                                                    } else {
                                                                        if !card_domain.is_empty() {
                                                                            log(&format!(
                                                                                "[TERMS] card_domain 不在 29 类白名单 kid={} 值={:?} ⇒ 落未分类",
                                                                                pc.knowledge_id, card_domain
                                                                            ));
                                                                        }
                                                                        Vec::new()
                                                                    };
                                                                    if let Err(e) = crate::knowledge::set_domains(
                                                                        db,
                                                                        pc.knowledge_id,
                                                                        &domains_now,
                                                                    ) {
                                                                        log(&format!(
                                                                            "[TERMS] 学科写入失败 kid={} err={}",
                                                                            pc.knowledge_id, e
                                                                        ));
                                                                    } else {
                                                                        log(&format!(
                                                                            "[TERMS] 学科落库 kid={} domains={:?} 来源={}",
                                                                            pc.knowledge_id,
                                                                            domains_now,
                                                                            if from_model {
                                                                                "模型"
                                                                            } else if card_domain.is_empty() {
                                                                                "未分类(模型没给)"
                                                                            } else {
                                                                                "未分类(模型判错)"
                                                                            }
                                                                        ));
                                                                    }

                                                                    // ② 派生概念卡（master 规则：多关键词 → ≤5 张单关键词卡，每张一句话）。
                                                                    // 放在关键词落库**之后**：词卡自身也要落自己的 keywords，
                                                                    // 否则它在图上连不到任何东西（它只有归属、没有语义边）。
                                                                    if let Some(tx) = card_writer::global_tx() {
                                                                        if let Err(e) =
                                                                            concept::spawn_term_cards(
                                                                                db,
                                                                                &tx,
                                                                                answer_struct.as_ref(),
                                                                                &pc.title,
                                                                            )
                                                                        {
                                                                            log(&format!(
                                                                                "[TERM_CARD] 派生失败（不影响主卡）: {e}"
                                                                            ));
                                                                        }
                                                                    }
                                                                    let code_now = pc.code.clone();
 // P0-5（B 方向地基）：**把判读写成一条会话** ——
                                                                    // 「用户圈选内容」+「KMP 讲解」，于是点球继续追问就能拿到刚读的内容。
                                                                    // 改动前 conversation_session 只由 panel_ask 创建，判读产出不在会话里，
                                                                    // 面板打开时显示的是上一次无关会话（分析稿里的「结构错位 2」）。
                                                                    // 判读轮同样带结构化附件（首轮与追问同规格，共用同一形状定义）
                                                                    let struct_attach: String = answer_struct
                                                                        .as_ref()
                                                                        .map(kmp_judge::attachments_json)
                                                                        .unwrap_or_default();
                                                                    let conv_note = match crate::conversation::find_or_create_session(db, pc.knowledge_id) {
                                                                        Ok(sid) => {
                                                                            // 前置项 #0（A，2026-09-22）：首轮这条**不是用户说的话**，
                                                                            // 是「系统这次圈了什么」。原实现一律按 role="user" 落库，
                                                                            // 前端再渲染成 `Q · <文本>` ⇒ 既冒充用户提问，又让
                                                                            // 不同依据档位在数据上不可区分。
                                                                            // 现在按档位落 role（前端两路渲染）：
                                                                            //   selection     = 真读到用户选中文本
                                                                            //   selection_ctx = 未读到选中文本，用的是更大的兜底范围
                                                                            // ⚠ 圈选改造 B4：surrounding_text 回退档已下线 ⇒ used_surrounding
                                                                            //   恒 false，新数据 role 实际恒为 selection；selection_ctx 只留给旧数据。
                                                                            // 语境不足（ev_text 为空）时**不落这条** —— 没有依据就没有「圈选」可言。
                                                                            if let Some(sel_txt) = ev_text
                                                                                .as_deref()
                                                                                .filter(|t| !t.trim().is_empty())
                                                                            {
                                                                                let sel_role = if ji.used_surrounding {
                                                                                    "selection_ctx"
                                                                                } else {
                                                                                    "selection"
                                                                                };
                                                                                crate::conversation::append_msg_logged(
                                                                                    db, sid, sel_role, sel_txt, None, "",
                                                                                );
                                                                            } else {
                                                                                // 最终方案 A-10（P0-8）：**不允许静默**。改动前这里没有 else ——
                                                                                // 证据为空时那条 `append_msg` 根本不发 INSERT，于是会话只剩 1 条消息、
                                                                                // 且日志毫无痕迹（实机 S2 的现象）。判据从「必须 2 条」改为「不允许静默」。
                                                                                log(&format!("[CONV] 圈选消息跳过：evidence 为空（sid={sid}，判读仍落卡）"));
                                                                                let _ = app_judge.emit_to(
                                                                                    "kmp-panel",
                                                                                    "t03-sel-missing",
                                                                                    &serde_json::json!({ "reason": "本次没读到圈选文字，会话里只有讲解" }),
                                                                                );
                                                                            }
                                                                            crate::conversation::append_msg_logged(
                                                                                db,
                                                                                sid,
                                                                                "assistant",
                                                                                &answer_clean,
                                                                                Some(pc.knowledge_id),
                                                                                &struct_attach,
                                                                            );
                                                                            format!("判读已写入会话 sid={sid}")
                                                                        }
                                                                        Err(e) => format!("判读会话归属失败: {e}"),
                                                                    };
                                                                    log(&format!(
                                                                        "[CONV] {conv_note} kid={}",
                                                                        pc.knowledge_id
                                                                    ));
                                                                    log(&format!(
                                                                        "[T04] 落库成功 kid={} code={}（流式正文 body_chars={}）",
                                                                        pc.knowledge_id,
                                                                        code_now,
                                                                        answer_clean.chars().count()
                                                                    ));
                                                                    let _ = app_judge.emit_to(
                                                                        "kmp-panel",
                                                                        "t03-knowledge-saved",
                                                                        &serde_json::json!({
                                                                            "capture_id": capture_id,
                                                                            "knowledge_id": pc.knowledge_id,
                                                                            "code": code_now.clone(),
                                                                            "kind": "selection",
                                                                        }),
                                                                    );
                                                                    persisted_code = Some(code_now);
                                                                    persisted_title = Some(pc.title.clone());
                                                                    persisted_is_new = pc.is_new;
                                                                    // ★ B 步：编号有了 ⇒ 让界面把痕迹绑到这张卡上。
                                                                    //   放在这里（成功分支内）而不是外层：失败路径不该
                                                                    //   留下一条"点了没反应"的空痕迹。
                                                                    trace_bridge::emit_card(
                                                                        &app_judge,
                                                                        trace_seq,
                                                                        persisted_code.as_deref().unwrap_or(""),
                                                                        pc.title.as_str(),
                                                                        persisted_is_new,
                                                                    );
                                                                }
                                                                Err(e) => {
                                                                    log(&format!("[T02] 落库失败（跳过，不中断搜索）: {e}"));
                                                                    // ★ B 步：没卡就没痕迹 —— 告诉界面把待定的那条丢掉。
                                                                    trace_bridge::emit_failed(
                                                                        &app_judge,
                                                                        trace_seq,
                                                                        "落库失败",
                                                                    );
                                                                }
                                                            }
                                                        } else {
                                                            log("[T02] 全局 DB 未就绪，跳过落库");
                                                            trace_bridge::emit_failed(
                                                                &app_judge,
                                                                trace_seq,
                                                                "数据库未就绪",
                                                            );
                                                        }
                                                        } else {
                                                            log("[JUDGE][progress] 用户中止：已跳过落库（不写半截数据）");
                                                            trace_bridge::emit_failed(
                                                                &app_judge,
                                                                trace_seq,
                                                                "用户中止",
                                                            );
                                                        }
                                                        // ⑤ 写卡（answer=流式全文，正文完整不截断）
 // P0-2：写卡前守卫 —— 已中止则跳过（不写半截数据）
                                                        if !CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst) {
                                                        // 圈选改造 B4：窗口名不再采集 ⇒ 卡片 frontmatter 不再写 window_label
                                                        // （字段保留以兼容旧卡模板；新卡恒空）。
                                                        let window_label: Option<String> = None;
                                                        // 批 B · P0-1a：内容去重命中（persisted_is_new=false）⇒ **不投递**写卡命令。
                                                        // 投了也不会写出第二个 .md（卡线程 L1 会拦），但那条「已投递写卡」日志会谎报。
                                                        if persisted_is_new {
                                                                                                                    // 批 B · P0-1a：内容去重命中（persisted_is_new=false）⇒ **不投递**写卡命令。
                                                                                                                    // 投了也不会写出第二个 .md（卡线程 L1 会拦），但那条「已投递写卡」日志会谎报。
                                                                                                                    if persisted_is_new {
                                                                                                                                                                                                                                            let _ = card_tx_judge.send(card_writer::CardCmd {
                                                                                                                                                                                                                                                verdict: verdict_short.to_string(),
                                                                                                                                                                                                                                                evidence_text: ev_text.clone().unwrap_or_default(),
                                                                                                                                                                                                                                                evidence_source: src_label.clone(),
                                                                                                                                                                                                                                                ts: start_ms,
                                                                                                                                                                                                                                                window_label,
                                                                                                                                                                                                                                                bbox: Some((x, y, w, h)),
                                                                                                                                                                                                                                                answer: Some(answer_clean.clone()),
                                                                                                                                                                                                                                                key_points: key_points.clone(),
 // Q2：原文引用改用模型给出的 quote（已是原文子串）
                                                                                                                                                                                                                                                source_quote: answer_struct.as_ref().and_then(|s| s.quote.clone()),
                                                                                                                                                                                                                                                code: persisted_code.clone(),
                                                                                                                                                                                                                                                title: persisted_title.clone(),
                                                                                                                                                                                                                                                relations: vec![],
                                                                                                                                                                                                                                                 evidence_quality: None,
                                                                                                                                anchor: None,
                                                                                                                                text_key: None,
                                                                                                                                origin: None,
                                                                                                                                doc_ref: None,
                                                                // 第 24 轮 · 批4①：圈选截图路径（写卡线程负责复制进 Vault）
                                                                screenshot_path: if lasso_img.is_empty() {
                                                                    None
                                                                } else {
                                                                    Some(lasso_img.clone())
                                                                },
                                                                                                                                                                                                                                                 });
                                                                                                                                                                                                                                            log(&format!(
                                                                                                                                                                                                                                                "[JUDGE][phase=card] 已投递写卡（流式主路径；card 线程异步处理；code={:?}）",
                                                                                                                                                                                                                                                persisted_code
                                                                                                                                                                                                                                            ));
                                                                                                                    } else {
                                                                                                                        log("[JUDGE][phase=card] 内容去重命中，不重复写卡（复用既有卡）");
                                                                                                                    }
                                                        } else {
                                                            log("[JUDGE][phase=card] 内容去重命中，不重复写卡（复用既有卡）");
                                                        }
                                                        }
                                                        // M5：判读完成后异步联想回流（独立线程，不阻塞本链路）
                                                        let _app_recall = app_judge.clone();
                                                        let re_evidence = ev_text.clone().unwrap_or_default();
                                                        let re_verdict = verdict_short.to_string();
                                                        let re_win: Option<String> = None; // 圈选改造 B4：窗口名不再采集 ⇒ 同窗口加权自然失效（只影响排序）
                                                        let re_ts = start_ms;
                                                        thread::spawn(move || {
                                                            let q = recall::RecallQuery {
                                                                evidence: re_evidence,
                                                                verdict: re_verdict,
                                                                ts: re_ts,
                                                                window_label: re_win,
                                                            };
                                                            let rr = recall::run_recall(&q);
                                                            if rr.hits.is_empty() {
                                                                log(&format!(
                                                                    "[RECALL][phase=recall] 无相关记忆（候选={}，不编造） degraded=\"{}\"",
                                                                    rr.total_candidates, rr.degraded
                                                                ));
                                                            } else {
                                                                log(&format!(
                                                                    "[RECALL][phase=recall] 命中 {} 条 degraded=\"{}\" top1={}",
                                                                    rr.hits.len(),
                                                                    rr.degraded,
                                                                    rr.hits[0].title
                                                                ));
                                                            }
                                                        });
 // 判读归因打点（非降级）
                                                        if let Some(sid) = crate::capture::current_session() {
                                                            crate::obs::log(
                                                                &sid,
                                                                "judge",
                                                                &format!(
                                                                    "{{\"degraded\":false,\"reason\":\"stream-ok\",\"ms\":{}}}",
                                                                    t0.elapsed().as_millis()
                                                                ),
                                                            );
                                                        }
                                                        converge::record_judge(false, "none", &ev_text.clone().unwrap_or_default());
                                                    }
                                                } else if !CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst) {
                                                    // ⚠ 回落非流式（异常路径；stream_ok 时绝不触发 → 一次圈选 1 次请求的保证）
 // P0-2：用户已中止（ESC/×）时跳过回落（不再发第 2 次请求、不写任何数据）。
                                                    match jpkt.map(|pkt| {
                                                        let jr = kmp_judge::unified_judge(&pkt);
                                                        (pkt, jr)
                                                    }) {
                                                    Ok((pkt, Ok(out))) => {
                                                        let ji = kmp_judge::normalize(&pkt);
                                                        // 退修③：frontmatter 短、正文长——同步判定链 verdict 取短 judgement（from_generated），
                                                        // answer/key_points/source_quote 仍从 gv 直接 clone 进 CardCmd（正文「## 回答」段展示长回答）
                                                        let gv_ans = out.parsed.answer.clone();
                                                        let gv_kps = out.parsed.key_points.clone();
                                                        let gv_quote = out.parsed.source_quote.clone();
                                                        let verdict = kmp_judge::from_generated(&ji, out.parsed);
                                                        log(&format!(
                                                            "[JUDGE][phase=judge] judge_ms={}ms verdict_json={}",
                                                            t0.elapsed().as_millis(),
                                                            serde_json::to_string(&verdict).unwrap_or_default()
                                                        ));

                                                        // ④ 呈现层：判定降级原因，送 PresentCmd（独立创建浮窗，不阻塞本线程）
                                                        let verdict_empty = verdict.verdict.trim().is_empty();
                                                        let degraded =
                                                            verdict_empty || ji.context_insufficient || ji.ocr_low_quality_excluded;
                                                        let reason = if verdict_empty {
                                                            "verdict_empty".to_string()
                                                        } else if ji.ocr_low_quality_excluded {
                                                            "ocr_low_quality".to_string()
                                                        } else if ji.context_insufficient {
                                                            "context_insufficient".to_string()
                                                        } else {
                                                            "none".to_string()
                                                        };
 // 判读归因打点（无论落库与否；与 persist 并列）
                                                        if let Some(sid) = crate::capture::current_session() {
                                                            crate::obs::log(
                                                                &sid,
                                                                "judge",
                                                                &format!(
                                                                    "{{\"degraded\":{},\"reason\":{},\"ms\":{}}}",
                                                                    if degraded { "true" } else { "false" },
                                                                    serde_json::to_string(if degraded { reason.as_str() } else { "ok" })
                                                                        .unwrap_or_else(|_| "\"unknown\"".into()),
                                                                    t0.elapsed().as_millis(),
                                                                ),
                                                            );
                                                        }
                                                        // M6：判读降级埋点（供会话占比 + 弱项反复降级信号）
                                                        // 圈选改造 B4：窗口名不再采集 ⇒ 埋点的窗口字段恒空
                                                        let judge_win = String::new();
                                                        converge::record_judge(degraded, &reason, &judge_win);
                                                        let src_label = match ji.text_source {
                                                            kmp_judge::TextSource::Uia => "uia".to_string(),
                                                            kmp_judge::TextSource::Ocr => "ocr".to_string(),
                                                            kmp_judge::TextSource::None => "none".to_string(),
                                                        };
                                                        let ev_text = ji.text.clone();
 // （2026-09-22 实测缺陷修复）：
                                                        // **非流式回落成功后必须把正文推给弹窗**。
                                                        // 前端在"流式空输出"时刻意保持 loading、等回落
                                                        // （见 popup.ts 的 `done-empty-keep-loading`），
                                                        // 而本分支此前只 emit `t03-panel-verdict` 给**侧栏**——
                                                        // 弹窗收不到任何东西，于是即使判读已成功
                                                        // （日志：verdict=已懂 + 写卡成功 kid=10），
                                                        // 界面上也只是永远停在"正在判读…"。
                                                        // 复用既有 `popup-chunk` 契约（前端零改动）：
                                                        // `done:true` + 非空 text → renderStream + setState(done)。
                                                        // 2026-09-22 判读交互改版：判读反馈面已从独立弹窗改为侧栏，
                                                        // 故这里的目标是 `kmp-panel` + `panel-chunk`
                                                        // （panel.ts 已监听该事件，前端无需改动）。
                                                        let _ = app_popup.emit_to(
                                                            "kmp-panel",
                                                            "panel-chunk",
                                                            &serde_json::json!({
                                                                "capture_id": capture_id,
                                                                "text": gv_ans.clone().unwrap_or_default(),
                                                                "done": true,
                                                                "source": src_label.clone(),
                                                            }),
                                                        );

 // ④verdict.ok：verdict 类型/是否非空/来源/置信
                                                        let verdict_kind = if verdict_empty {
                                                            "verdict_empty(降级)"
                                                        } else if ji.ocr_low_quality_excluded {
                                                            "ocr_low_quality(降级)"
                                                        } else if ji.context_insufficient {
                                                            "context_insufficient(降级)"
                                                        } else {
                                                            "依据/判读(非降级)"
                                                        };
                                                        log(&format!(
                                                            "[④verdict.ok] verdict非空={} 类型={} evidence_source={} evidence_len={} judge_ms={}ms",
                                                            !verdict_empty, verdict_kind, src_label,
                                                            ev_text.as_ref().map(|s| s.chars().count()).unwrap_or(0),
                                                            t0.elapsed().as_millis()
                                                        ));
                                                        // 退修②：present 浮窗作废，不再发送 PresentCmd（豆包 popup 为唯一圈选反馈）。
                                                        // present.rs 模块原样保留为 popup 不可用时的兜底载体。
                                                        log(&format!(
                                                            "[JUDGE][phase=present-skip] present 浮窗已废，圈选后只显示豆包 popup（degraded={} reason={}）",
                                                            degraded,
                                                            reason
                                                        ));

                                                        // ⑤ 写卡：仅非降级 → 异步投递 CardCmd（card 线程做去重/写卡/双链/热索引，不阻塞本线程）
                                                        if !degraded {
                                                            // 圈选改造 B4：窗口名不再采集 ⇒ 卡片 frontmatter 不再写 window_label
                                                        // （字段保留以兼容旧卡模板；新卡恒空）。
                                                        let window_label: Option<String> = None;
                                                            // T04：落库素材（answer 有正文则用正文，否则空串由 derive_meta 走 verdict 兜底）
                                                            let t04_ans = gv_ans.clone().unwrap_or_default();
                                                            let t04_kps = gv_kps.clone();
 // T02：背景 + 圈选几何落库（知识行/context_block/selection；失败仅日志，不中断搜索）
 // P0-2：**落库提到写卡之前** —— 先取得 code 再写卡，
                                                            // 让卡片 frontmatter 带上与 SQLite 同源的编号（双写关联主键）。
                                                            let mut persisted_code: Option<String> = None;
                                                            // 最终方案 A-1：与 SQLite 同源的标题，随写卡命令投递（DB 与 Vault 标题必须同源同值）。
// 最终方案批 B · P0-1a：本次是否新建了 knowledge 行（false = 复用既有卡 ⇒ 不投递写卡）。
                                                            let mut persisted_title: Option<String> = None;
                                                            let mut persisted_is_new = false;
                                                            if let Some(db) = crate::db::global() {
                                                                match context::persist_card_and_selection(
                                                                    db,
                                                                    &meta,
                                                                    &verdict.verdict,
                                                                    // 批 B · P0-1a：与 CardCmd::evidence_text 同一个串
                                                                    ev_text.as_deref().unwrap_or(""),
                                                                    &t04_ans,
                                                                    &t04_kps,
                                                                    start_ms,
                                                                    &lasso_pts,
                                                                    (x, y, w, h),
                                                                    lasso_scroll,
                                                                    Some(&lasso_img),
                                                                    // 第 28 轮：回落块走的是另一套 JSON 协议
                                                                    // （`unified_judge` → `GeneratedVerdict`），模型在那条路上
                                                                    // 不输出 `[KMP_SUGGEST]` 块 ⇒ 就地取不到 card_title。
                                                                    // 这是**异常路径**（仅流式失败时触发），`derive_meta_ex`
                                                                    // 的四级优先仍然生效，行为不退化。**如实标注，不假装两条路等价。**
                                                                    None,
                                                                ) {
                                                                    Ok(pc) => {
                                                                        let code_now = pc.code.clone();
                                                                        log(&format!(
                                                                            "[T04] 落库成功 kid={} code={}",
                                                                            pc.knowledge_id, code_now
                                                                        ));
 // P0-2·3：把知识 id/code 发给会话面板，
                                                                        // 供其刚显示的回答下方挂 get/星标（前端本地即时反馈 + 落库命令）。
                                                                        let _ = app_judge.emit_to(
                                                                            "kmp-panel",
                                                                            "t03-knowledge-saved",
                                                                            &serde_json::json!({
                                                                                "capture_id": capture_id,
                                                                                "knowledge_id": pc.knowledge_id,
                                                                                "code": code_now.clone(),
                                                                                "kind": "selection",
                                                                            }),
                                                                        );
                                                                        persisted_code = Some(code_now);
                                                                        persisted_title = Some(pc.title.clone());
                                                                        persisted_is_new = pc.is_new;
                                                                        // ★ B 步：回落路径同样要绑痕迹 —— 否则"流式失败时圈选
                                                                        //   出了卡、书页上却没留下圈"，用户会觉得时灵时不灵。
                                                                        trace_bridge::emit_card(
                                                                            &app_judge,
                                                                            trace_seq,
                                                                            persisted_code.as_deref().unwrap_or(""),
                                                                            pc.title.as_str(),
                                                                            persisted_is_new,
                                                                        );
                                                                        // 前置项 #0 边界②（A，2026-09-22）：**回落路径此前完全不写会话** ——
                                                                        // 只有流式主路径写（见上方那段 `append_msg(..., sel_role, ...)`）。
                                                                        // 于是回落成功时会话缺一轮：点球追问拿不到刚读过的内容。
                                                                        // 此处补上与主路径同规格的两条消息（圈选 + 回答）。
                                                                        // ⚠ 已知妥协：`out.parsed` 里没有 followups 字段，故 assistant
                                                                        //   这条的 suggestions 传空串（追问 chips 不渲染）—— 回落本就是
                                                                        //   异常路径，这里只保证「会话有内容、能续问」。
                                                                        if let Ok(sid) =
                                                                            crate::conversation::find_or_create_session(db, pc.knowledge_id)
                                                                        {
                                                                            if let Some(sel_txt) = ev_text
                                                                                .as_deref()
                                                                                .filter(|t| !t.trim().is_empty())
                                                                            {
                                                                                let sel_role = if ji.used_surrounding {
                                                                                    "selection_ctx"
                                                                                } else {
                                                                                    "selection"
                                                                                };
                                                                                crate::conversation::append_msg_logged(
                                                                                    db, sid, sel_role, sel_txt, None, "",
                                                                                );
                                                                            } else {
                                                                                // 最终方案 A-10（P0-8）：**不允许静默**。改动前这里没有 else ——
                                                                                // 证据为空时那条 `append_msg` 根本不发 INSERT，于是会话只剩 1 条消息、
                                                                                // 且日志毫无痕迹（实机 S2 的现象）。判据从「必须 2 条」改为「不允许静默」。
                                                                                log(&format!("[CONV] 圈选消息跳过：evidence 为空（sid={sid}，判读仍落卡）"));
                                                                                let _ = app_judge.emit_to(
                                                                                    "kmp-panel",
                                                                                    "t03-sel-missing",
                                                                                    &serde_json::json!({ "reason": "本次没读到圈选文字，会话里只有讲解" }),
                                                                                );
                                                                            }
                                                                            crate::conversation::append_msg_logged(
                                                                                db,
                                                                                sid,
                                                                                "assistant",
                                                                                gv_ans.as_deref().unwrap_or_default(),
                                                                                Some(pc.knowledge_id),
                                                                                "",
                                                                            );
                                                                            log(&format!(
                                                                                "[CONV] 回落路径已补写会话 sid={sid} kid={}",
                                                                                pc.knowledge_id
                                                                            ));
                                                                        }
                                                                    }
                                                                    Err(e) => {
                                                                        log(&format!("[T02] 落库失败（跳过，不中断搜索）: {e}"));
                                                                        trace_bridge::emit_failed(
                                                                            &app_judge,
                                                                            trace_seq,
                                                                            "落库失败（回落路径）",
                                                                        );
                                                                    }
                                                                }
                                                            } else {
                                                                log("[T02] 全局 DB 未就绪，跳过落库");
                                                                trace_bridge::emit_failed(
                                                                    &app_judge,
                                                                    trace_seq,
                                                                    "数据库未就绪（回落路径）",
                                                                );
                                                            }
                                                            // T04：answer/key_points 复用上方已 clone 的 gv_ans/gv_kps（落库与写卡两路，避免 move 冲突）
                                                            let _ = card_tx_judge.send(card_writer::CardCmd {
                                                                verdict: verdict.verdict.clone(),
                                                                evidence_text: ev_text.clone().unwrap_or_default(),
                                                                evidence_source: src_label,
                                                                ts: start_ms,
                                                                window_label,
                                                                bbox: Some((x, y, w, h)),
 // 真回答正文（落卡片正文，不入 frontmatter）
                                                                answer: gv_ans,
                                                                key_points: gv_kps,
                                                                source_quote: gv_quote,
                                                                code: persisted_code.clone(),
                                                                title: persisted_title.clone(),
                                                                relations: vec![],
                                                                evidence_quality: None,
                                                                anchor: None,
                                                                text_key: None,
                                                                origin: None,
                                                                doc_ref: None,
                                                                // 第 24 轮 · 批4①：圈选截图路径（写卡线程负责复制进 Vault）
                                                                screenshot_path: if lasso_img.is_empty() {
                                                                    None
                                                                } else {
                                                                    Some(lasso_img.clone())
                                                                },
                                                            });
                                                            log(&format!(
                                                                "[JUDGE][phase=card] 已投递写卡（card 线程异步处理；code={:?}）",
                                                                persisted_code
                                                            ));

                                                            // M5：判读完成后异步联想回流（独立线程，不阻塞本链路；仅在非降级有实质判读内容时召回）
                                                            let _app_recall = app_judge.clone();
                                                            let re_evidence = ev_text.clone().unwrap_or_default();
                                                            let re_verdict = verdict.verdict.clone();
                                                            let re_win: Option<String> = None; // 圈选改造 B4：窗口名不再采集 ⇒ 同窗口加权自然失效（只影响排序）
                                                            let re_ts = start_ms;
                                                            thread::spawn(move || {
                                                                let q = recall::RecallQuery {
                                                                    evidence: re_evidence,
                                                                    verdict: re_verdict,
                                                                    ts: re_ts,
                                                                    window_label: re_win,
                                                                };
                                                                let rr = recall::run_recall(&q);
                                                                if rr.hits.is_empty() {
                                                                    log(&format!(
                                                                        "[RECALL][phase=recall] 无相关记忆（候选={}，不编造） degraded=\"{}\"",
                                                                        rr.total_candidates, rr.degraded
                                                                    ));
                                                                } else {
                                                                    log(&format!(
                                                                        "[RECALL][phase=recall] 命中 {} 条 degraded=\"{}\" top1={}",
                                                                        rr.hits.len(),
                                                                        rr.degraded,
                                                                        rr.hits[0].title
                                                                    ));
                                                                }
                                                                // recall.ready（调试窗已移除，主窗走 advancePipeline 兜底推进）
                                                            });
                                                        } else {
                                                            log("[JUDGE][phase=card] 降级态，按契约不写卡");
 // P0-1③：降级也要展开面板并显示可读原因（非堆栈、非调试日志）
                                                            let readable = match reason.as_str() {
                                                                "verdict_empty" => "本次未提取到有效回答，建议换个选区重试",
                                                                "ocr_low_quality" => "屏幕文字识别质量偏低，判读仅供参考",
                                                                "context_insufficient" => "上下文不足，未能充分判读",
                                                                _ => "本次判读未完成",
                                                            };
                                                            let _ = app_judge.emit_to(
                                                                "kmp-panel",
                                                                "t03-panel-verdict",
                                                                &serde_json::json!({ "capture_id": capture_id, "ok": false, "reason": readable }),
                                                            );
                                                        }

                                                        // judge.ready（调试窗已移除，主窗走 advancePipeline 兜底推进）
                                                    }
                                                    // 圈选改造 B4：窗口已不采集 ⇒ 这里的 pkt 不再被读（留 _pkt 以免警告）
                                                    Ok((_pkt, Err(e))) => {
                                                        // 圈选改造 B4：窗口名不再采集 ⇒ 埋点的窗口字段恒空
                                                        let ew = String::new();
                                                        converge::record_judge(true, "model_error", &ew);
 // P0-1③ + P0-3：model_error 可读原因 → 面板（非堆栈），并注明未存档
 // P0-3·3：错误原因必须可归类（HTTP 401 检查 Key / 429 限流 / parse 空等），不能只写"服务不可用"
                                                        let readable = user_readable_judge_error(&e);
                                                        let _ = app_judge.emit_to(
                                                            "kmp-panel",
                                                            "t03-panel-verdict",
                                                            &serde_json::json!({ "capture_id": capture_id, "ok": false, "reason": format!("{readable}（本次未生成知识卡片，未存档）") }),
                                                        );
 // model_error 归因
                                                        if let Some(sid) = crate::capture::current_session() {
                                                            crate::obs::log(
                                                                &sid,
                                                                "judge",
                                                                &format!(
                                                                    "{{\"degraded\":true,\"reason\":\"model_error\",\"ms\":{},\"err\":{}}}",
                                                                    t0.elapsed().as_millis(),
                                                                    serde_json::to_string(&e).unwrap_or_else(|_| "\"\"".into()),
                                                                ),
                                                            );
                                                        }
                                                        log(&format!(
                                                        "[JUDGE][phase=judge] 降级 judge_ms={}ms err={}",
                                                        t0.elapsed().as_millis(), e
                                                    ));
                                                    }
                                                    Err(e) => {
                                                        converge::record_judge(true, "parse_error", "");
 // P0-1③：parse_error 可读原因 → 面板（非堆栈）
                                                        let _ = app_judge.emit_to(
                                                            "kmp-panel",
                                                            "t03-panel-verdict",
                                                            &serde_json::json!({ "capture_id": capture_id, "ok": false, "reason": "选区上下文解析失败，本次未能判读" }),
                                                        );
 // parse_error 归因
                                                        if let Some(sid) = crate::capture::current_session() {
                                                            crate::obs::log(
                                                                &sid,
                                                                "judge",
                                                                &format!(
                                                                    "{{\"degraded\":true,\"reason\":\"parse_error\",\"ms\":{},\"err\":{}}}",
                                                                    t0.elapsed().as_millis(),
                                                                    serde_json::to_string(&e).unwrap_or_else(|_| "\"\"".into()),
                                                                ),
                                                            );
                                                        }
                                                        log(&format!(
                                                        "[JUDGE][phase=parse] ContextPacket 转换失败: {}", e
                                                    ));
                                                    }
                                                }
                                                } else {
 // P0-2：用户已中止（ESC/×），回落已被跳过；不写卡、不落库（弹窗已在 judge_abort 隐藏）。
                                                    log("[JUDGE][progress] 用户中止：回落已跳过（不写卡、不落库）");
                                                }
                                            });
                                        }
                                        None => {
                                            // 最终方案 A-9（P0-7）：降级必须**可见**。
                                            // 改动前这里只有一行 log，而判读链整个写在 `Some(p)` 分支内
                                            // ⇒ 探针失败时**根本不会启动判读**，面板会停在「正在判读中」。
                                            // 更糟的是下面那条注释声称「可读原因由 judge 线程补齐」——
                                            // 这条路径上**没有** judge 线程（注释与代码不一致）。
                                            // ⚠ 不在此加重试/回落判读：会把「偶发 6s 不回包」
                                            //    放大成「每次都等 6s + 跑一次判读」。
                                            log("[EVENT] 探针超时/失败，跳过 probe.ready（降级）");
                                            let _ = app_probe.emit_to(
                                                "kmp-panel",
                                                "t03-panel-verdict",
                                                &serde_json::json!({
                                                    "capture_id": capture_id,
                                                    "ok": false,
                                                    "reason": "没拿到屏幕文字（探针未响应），本次未判读；请再圈选一次"
                                                }),
                                            );
                                        }
                                    }
                                },
                            );

 // ── P0-1：判读结束 → 自动展开会话面板 ──
                            // 时机：此线程收到 Done 时，capture 侧已完成 release 收尾并进入 disarm（disarm 打点之后），
                            // 仅当 armed/capturing 已复位才展开（面板 focusable=true，圈选进行中绝不抢焦点）。
                            // 降级/失败也会展开：**可读原因由上面探针失败分支（`None =>`）自己 emit**；
// 判读链只在 `Some(p)` 内启动 —— 这条路径上**没有** judge 线程（原注释说反了）。
                            let app_panel = app_handle_capture.clone();
                            thread::spawn(move || {
                                // 边界防御：极短暂等待 disarm 落地（正常 release 后毫秒级完成，此处兜底防竞态）
                                for _ in 0..20 {
                                    if panel_open_allowed(capture::is_armed(), capture::is_capturing()) {
                                        break;
                                    }
                                    thread::sleep(std::time::Duration::from_millis(25));
                                }
                                if panel_open_allowed(capture::is_armed(), capture::is_capturing()) {
                                    open_panel_near_ball(&app_panel);
                                } else {
                                    log("[T03] 判读结束但圈选仍未复位，放弃自动展开（不抢焦点，防打断）");
                                }
                            });
                        }
                        capture::CaptureEvent::Cancel => {
                            log("[EVENT] Cancel");
                            // capture.cancel（调试窗已移除）
                        }
 // ── P0-1：球交互状态改由全局钩子驱动（不依赖 WebView pointer 事件）──
 // 拖动/悬停不再触发任何位置修正 —— 位置完全手动。
                        capture::CaptureEvent::BallDrag(true) => {
                            ball_pos_diag("drag start");
                            if let Some(w) = app_handle_capture.get_webview_window("kmp-ball") {
                                let _ = w.emit("t03-ball-drag", &serde_json::json!({ "dragging": true }));
                            }
                        }
                        capture::CaptureEvent::BallDrag(false) => {
                            // 松手：仅移除前端 .dragging 并记录拖动结束（不吸附、不修正位置）
                            ball_pos_diag("drag end");
                            if let Some(w) = app_handle_capture.get_webview_window("kmp-ball") {
                                let _ = w.emit("t03-ball-drag", &serde_json::json!({ "dragging": false }));
                            }
                        }
                        // 悬停状态变化：不再有任何自动行为（保留事件以兼容钩子连续处理）
                        capture::CaptureEvent::BallHover(_h) => {}
                        capture::CaptureEvent::BallTap => {
                            // 球点击（位移≤6px，钩子判定）：展开/收起面板
                            log("[T03] 钩子 BallTap → panel_toggle");
                            panel_toggle(&app_handle_capture);
                        }
                    }
                }
            });

            // armed 事件转发线程 → 前端 + capture 模块
            let app_handle = app.handle().clone();
            thread::spawn(move || {
                loop {
                    match armed_rx.recv() {
                        Ok(new_armed) => {
 // 圈选会话全局互斥——进行中再次按下快捷键一律忽略
                            // （不得开启第二个套索层、不得叠加第二个笔画）
                            if new_armed && capture::is_capturing() {
                                log("[EVENT] armed 忽略：圈选进行中（全局互斥，只允许 ESC/松手判定结束）");
                                continue;
                            }
                            log(&format!("[EVENT] armed_changed: {}", new_armed));
                            capture::set_armed(new_armed);
                            let app = app_handle.clone();
                            let app_inner = app.clone();
                            let _ = app.run_on_main_thread(move || {
                                for label in ["app"] {
                                    if let Some(window) = app_inner.get_webview_window(label) {
                                        let _ = window.emit("armed-changed", new_armed);
                                    }
                                }
                                // ★ 2026-09-24 Q5-①：球三态（idle / ready / thinking）。
                                //   armed=true → ready（圈选就绪）；armed=false → idle（空闲）。
                                //
                                // ★ 2026-09-27 批 A1：thinking 的**信号源已补上**
                                //   （判读/追问链路的起止，见 `app_shell::emit_ball_state` 的调用点）。
                                //   这里只负责 armed 翻转这一条路径；出口统一走 `app_shell`
                                //   —— 于是"谁在什么时候把球设成什么"变成可 grep、可断言的一件事。
                                app_shell::emit_ball_state(&app_inner, if new_armed { "ready" } else { "idle" });
                            });
                        }
                        Err(e) => {
                            log(&format!("[ERROR] armed_rx 接收失败: {}", e));
                            break;
                        }
                    }
                }
            });

            // ── 可观测日志总线（app-log 消费者已随调试窗移除，log() 仍写文件 + stdout）──

            log("[KMP] 调试窗已移除，仅 app 主窗");
            // ── Phase 0：app 主窗（v1.3 §1.1 配置自动创建）──
            if let Some(phase0_win) = app.get_webview_window("app") {
                let hwnd = app_shell::window_hwnd(&phase0_win).unwrap_or(0);
                log(&format!("[phase0] app window created handle={}", hwnd));
                win_set_visible(app.handle(), "app", true);
            } else {
                log("[phase0] ⚠ app window 未创建（请检查 tauri.conf.json app 段）");
            }
            // ── 批 A3：运行时窗口图标（任务栏 / Alt-Tab 不再依赖 exe 兜底）──
            //   放在所有窗口创建之后、启动完成之前：此时 4 个窗口都已存在。
            //   失败只记日志不 panic（图标不对是观感问题，不该让应用起不来）。
            app_shell::module_loaded_log();
            let icon_rep = app_shell::apply_window_icons(app.handle());
            if !icon_rep.all_ok() {
                log(&format!("[ICON] ⚠ 有窗口没设上图标：{}", icon_rep.summary()));
            }
            // ── 2026-10-22：三个「配置成无边框」的小窗真正去边框 ──
            //   球 / 会话面板 / 会话菜单都写着 decorations:false，但 tao 对顶层窗口
            //   无条件加 WS_CAPTION ⇒ 实际带标题栏样式位（详见 app_shell.rs 里的长注释）。
            //   这里做兜底的一次；真正的保证在 win_set_visible() —— 每次 show() 之后都补一刀，
            //   因为 tao 的 apply_diff 会把 CAPTION 写回去。
            app_shell::refit_all_frameless(app.handle());

            log("[KMP] 启动完成 - 透明/置顶/无边框/无任务栏");
            // ⚠ 2026-09-30（Android 移植）：托盘已按平台裁掉，非 Windows 上这句是**谎话**
            //   —— 「会撒谎的日志」比没有日志更糟，找问题时会把方向带跑。
            #[cfg(windows)]
            log("[KMP] 系统托盘已就绪");
            log(&format!("[KMP] 日志文件: {}", get_log_path().display()));

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
 // T03：首次事件时惰性初始化悬浮球/会话面板（事件总线 + 位置恢复）
            use std::sync::Once;
            static T03_INIT: Once = Once::new();
            T03_INIT.call_once(|| tauri_t03_init(app_handle));
            match event {
 // 应用退出时回收探针子进程（不留孤儿，约束 4/自检 5）
                tauri::RunEvent::Exit => probe::terminate_probe(),
 // T03：悬浮球移动 → 贴边吸附 + 位置持久化 + 勾子矩形更新
                tauri::RunEvent::WindowEvent { label, event: wev, .. } => {
                    if label == "kmp-ball" {
                        if let tauri::WindowEvent::Moved(pos) = wev {
                            ball_on_moved(app_handle, pos);
                        }
                    }
                    // ★ 2026-10-21：主窗口「关掉就打不回来」的根因修复。
                    //
                    // 现象（master 实测）：主页面关掉后，托盘 / 悬浮球 / 快捷键**全部失效**。
                    // 证据：`/json` 里主窗口 target 已消失，日志有 `[TRAY] Click(Left)` 但无后续。
                    // 根因：窗口被真销毁 ⇒ `get_webview_window("app")` 返回 `None`
                    //       ⇒ 托盘与热键的 `if let Some(window)` 全落空 ⇒ 静默空操作。
                    //
                    // 修法：CloseRequested 一律 `prevent_close()` + `hide()`。
                    // 主窗口因此**永不被销毁**，三条唤醒路径自动恢复；
                    // 真正的退出仍然只走托盘菜单「退出」（`app.exit(0)`），语义不变。
                    if label == "app" {
                        if let tauri::WindowEvent::CloseRequested { api, .. } = wev {
                            log("[WIN] app 收到关闭请求 ⇒ 改为隐藏（不销毁，保住托盘/热键唤醒）");
                            if let Some(w) = app_handle.get_webview_window("app") {
                                // ★ 2026-11-13（学习区 1-B 位置记忆）：
                                //   `hide()` 一执行，前端就**再也算不出**自己滚到哪了
                                //   （元素已不可见，`getBoundingClientRect` 全 0），
                                //   所以必须在藏起来**之前**通知前端存一次位置。
                                //
                                //   为什么发事件而不是让前端自己监听 `visibilitychange`：
                                //   主窗口被 hide 时，Tauri（Windows/WebView2）**不一定**
                                //   触发 `visibilitychange` —— 窗口是"隐藏"不是"最小化"，
                                //   实测那条路不可靠。而 `CloseRequested` 是**确定会来**的。
                                //   前端会在收到事件后立刻 `flush` 待写的位置。
                                //
                                //   ⚠ 这里**不等待**前端写完（事件是异步投递的），
                                //   所以时间窗口要够 —— `hide()` 在事件发出后才执行，
                                //   而前端收到事件到真正 invoke 只要几毫秒。
                                let _ = w.emit("kmp://app-hiding", ());
                                let _ = w.hide();
                            }
                            api.prevent_close();
                        }
                    }
                }
                _ => {}
            }
        });
}

// ─────────────────────────────────────────────────────────────
// T03：悬浮球 + 侧连会话面板（事件总线，冻结区外接线）
// 移除贴边吸附/半隐藏 —— 悬浮球位置完全手动（拖动 + 持久化 + 重启恢复），
// 唯一的自动位置行为是"可见性兜底"（ball_visibility_correction，仅启动/拓扑变化时校正）。
// ─────────────────────────────────────────────────────────────

/// 所有当前显示器的物理边界列表（ 三 可见性兜底用）。
/// 无显示器信息时退化为虚拟屏整体（单屏语义等价）。
fn current_monitors(app: &tauri::AppHandle) -> Vec<(i32, i32, i32, i32)> {
    match app.available_monitors() {
        Ok(list) => {
            let mut v: Vec<(i32, i32, i32, i32)> = list
                .iter()
                .map(|m| {
                    let p = m.position();
                    let s = m.size();
                    (p.x, p.y, s.width as i32, s.height as i32)
                })
                .collect();
            v.sort_by_key(|m| (m.0, m.1)); // 主显示器优先（位置最靠左上）
            if v.is_empty() {
                let (x, y, w, h) = capture::get_virtual_screen_bounds();
                v.push((x, y, w, h));
            }
            v
        }
        Err(_) => {
            let (x, y, w, h) = capture::get_virtual_screen_bounds();
            vec![(x, y, w, h)]
        }
    }
}

/// 悬浮球/面板初始化：恢复球位置（启动时可见性兜底校正）+ 订阅事件。
fn tauri_t03_init(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("kmp-ball") {
        // 恢复位置（虚拟屏坐标，多显示器安全；kmp_dirs 存储）
 // 三：仅启动时做一次可见性兜底 —— 坐标不在任何当前显示器可见区时
        // 拉回主显示器右下角留 24px；可见则完全不改（位置保持手动）。
        //
        // ★ 2026-11-27 修复：原来这段被包在 `if let Some(..) = load_ball_pos()` 里 ——
        //   **存过位置才校正**。新机器 / 删过 ball_pos.json / 换过显示器布局时，
        //   球落在屏幕外也没有任何校正，表现就是「悬浮球没出现」，而且日志一声不响。
        //   现在无论有没有存过位置，都拿窗口当前实际位置再校正一次（可见则不动作）。
        let saved = crate::kmp_dirs::load_ball_pos();
        let (px, py) = saved
            .or_else(|| w.outer_position().ok().map(|p| (p.x, p.y)))
            .unwrap_or((24, 24));
        let corrected = ball_visibility_correction(px, py, 56, 24, &current_monitors(app));
        if let Some((cx, cy)) = corrected {
            ball_pos_diag(&format!(
                "visibility-correct saved={saved:?} cur=({px},{py}) → target=({cx},{cy})"
            ));
            let _ = w.set_position(tauri::PhysicalPosition::new(cx, cy));
        }
        let p = w.outer_position().unwrap_or(tauri::PhysicalPosition::new(0, 0));
        // ⚠ 尺寸不能再硬编码 56：实测球窗口真实是 **136×64**（Windows 按最小跟踪尺寸放大了
        //   56×56 的配置），硬编码会让命中判定漏掉球的右半边。缓存只作兜底，
        //   真正参与判定的是 capture.rs 里对 HWND 的实时 GetWindowRect。
        let sz = w.outer_size().unwrap_or(tauri::PhysicalSize::new(56, 56));
        capture::set_ball_rect(Some((p.x, p.y, sz.width as i32, sz.height as i32)));
        // 句柄注入：命中判定从此走系统实时矩形（免疫缓存过期/尺寸不符）
        // ⚠ `hwnd()` 是 `#[cfg(windows)]` ⇒ 统一走 `app_shell::window_hwnd`
        //   （非 Windows 返回 None，与旧行为一致：这两处本来就是 `.ok()` 后丢掉错误）。
        capture::set_ball_hwnd(app_shell::window_hwnd(&w));
        // ★ 2026-11-18 · B 步第二轮：把**主窗句柄**也注入进捕捉层。
        //   松手那一刻要判「最前面的顶层窗口是不是我们这本书的窗口」，
        //   而这个时刻只有 Rust 侧够得着（判读浮窗 25ms 后就抢走焦点）。
        //   窗口重建会走到这里，句柄跟着刷新，不会拿着过期值去比。
        if let Some(app_win) = app.get_webview_window("app") {
            let h = app_shell::window_hwnd(&app_win);
            capture::set_app_hwnd(h);
            // 这一行必须留：真机出问题时，"松手判定"有没有主窗句柄可比，
            // 全靠日志里这行有没有 `Some(...)`（`None` = 拿不到句柄 ⇒ 判定一律跳过）。
            ball_pos_diag(&format!("app hwnd={:?}（松手判定用）", h));
        } else {
            ball_pos_diag("app 窗口不存在 ⇒ 松手判定拿不到主窗句柄");
        }
        ball_pos_diag(&format!(
            "ball hwnd={:?} rect=({},{}) size={}x{}",
            app_shell::window_hwnd(&w),
            p.x,
            p.y,
            sz.width,
            sz.height
        ));
 // · 阶段 D：按设置 ball_enabled 收敛悬浮球可见性（默认开启）
        // ⚠ T42 · ③-4：**只管桌面**。Android 上球恒不显示（master 拍板"平板上不要球"），
        //   由下面那段"Android 初始收敛"统一置 GONE。
        //   若不加这个 cfg，"ball_enabled 默认 true" 会在平板上把球显示出来。
        #[cfg(not(target_os = "android"))]
        {
            let ball_on = crate::settings::load_settings()
                .ok()
                .and_then(|m| m.get("ball_enabled").cloned())
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            if !ball_on {
                win_set_visible(app, "kmp-ball", false);
                log("[BALL] ball_enabled=false → 悬浮球已隐藏");
            } else {
                win_set_visible(app, "kmp-ball", true);
            }
        }
    }
    // T30 · Android 初始收敛：把 tauri.conf.json 的初始显隐意图落到 WebView 层
    //（桌面上由窗口系统在创建时实现；Android 上创建期的 visible 同样是 no-op）。
    // T42 · ③-4：**球也一起收敛** —— master 拍板"平板上不要球"。
    //   做法选「**创建但常驻 GONE**」而不是「不创建」，理由三条：
    //     ① `tauri.conf.json` 里 `kmp-ball` 是**无条件声明**的（改 conf 是本卡禁止项）
    //        ⇒ "不创建"没有现成手段；
    //     ② GONE 的窗口**页面照常运行**（T26 实测：GONE 下 IPC 往返 3ms、boot 链完整）
    //        ⇒ master 说的"相关功能后续再添加"不需要再动创建逻辑；
    //     ③ T42 ③-1 已把面板几何的数据源与球**解耦** ⇒ 球在不在都不影响面板。
    //
    // ⚠ 2026-10-17（P4-A）：这一条**仍然有效、已按 master 拍板恢复原状**。
    //   中间曾被临时改成 `true`（想拿它当"长按球 ⇒ 圈选"的触发器），实测证伪了：
    //   Tauri 的四个窗口在这台平板上**共用同一个 Activity**，切到别的 App
    //   球就被压在下面、也摸不到（`dumpsys window` 里只有两个窗口）⇒ 当不了跨应用触发器。
    //   现在平板上的圈选入口是**另一个东西**：`ScreenCircleBall.kt` 画的系统悬浮球
    //   （TYPE_APPLICATION_OVERLAY），和这个 Tauri 球**不是同一个**，别再混。
    #[cfg(target_os = "android")]
    {
        win_set_visible(app, "kmp-panel", false);
        win_set_visible(app, "kmp-ballmenu", false);
        win_set_visible(app, "kmp-ball", false);
        log("[BALL] 平板：悬浮球常驻隐藏（T42 · master 拍板「平板上不要球」；P4-A 的圈选球是系统悬浮球，不是这个）");
    }
    {
        let app2 = app.clone();
        let _ = app.listen("t03-panel-toggle", move |_: tauri::Event| {
            panel_toggle(&app2)
        });
    }
    {
        let app2 = app.clone();
        let _ = app.listen("t03-panel-ask", move |ev: tauri::Event| {
            // tauri 2.11 的 Event.payload() 返回原始 JSON 字符串
            let payload: serde_json::Value =
                serde_json::from_str(ev.payload()).unwrap_or(serde_json::Value::Null);
            let q = payload
                .get("question")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let history = payload.get("history").cloned().unwrap_or(serde_json::Value::Array(vec![]));
 // P0-2：追问携带父知识 id（None → 顶层新建）
            let parent_id = payload.get("parent_id").and_then(|v| v.as_i64());
            // 批 C2：本次追问是否**临时要求强关联背景**（面板上的「结合背景」开关）
            let force_bg = payload.get("force_bg").and_then(|v| v.as_bool()).unwrap_or(false);
            let request_id = payload.get("request_id").and_then(|v| v.as_str()).unwrap_or_default();
            panel_ask(app2.clone(), q, history, parent_id, force_bg, request_id.to_owned());
        });
    }
 // P0-1：hover/拖动状态改由 capture 全局鼠标钩子维护（CaptureEvent::BallDrag/BallHover），
    // 不再需要前端 emit t03-ball-hover / t03-ball-down / t03-ball-up。
 // P1：前端上报视口尺寸/DPR（椭圆取证；写诊断日志，不影响主链路）
    // T42 · ③-1：视口缓存现在有**两个生产者** —— 球页（这里）与主窗（下面那条）。
    //   球页那条**保留**（桌面 / 尚未移除球时仍会写）；球被移除后由主窗兜住。
    {
        let _ = app.listen("t03-ball-dims", move |ev: tauri::Event| {
            let dims: serde_json::Value =
                serde_json::from_str(ev.payload()).unwrap_or(serde_json::Value::Null);
            ball_pos_diag(&format!(
                "dims innerWidth={:?} innerHeight={:?} dpr={:?}",
                dims.get("innerWidth").and_then(|v| v.as_f64()),
                dims.get("innerHeight").and_then(|v| v.as_f64()),
                dims.get("dpr").and_then(|v| v.as_f64())
            ));
            // T34：缓存视口（CSS px）与 dpr —— 非主窗几何换算要用
            write_screen_viewport("ball", &dims);
        });
    }
    // ── T42 · ③-1：**主窗**上报屏幕视口（把面板几何从"球页"断开的这一步）──────────
    // 主窗在 Android 上全屏且一定存在 ⇒ 球页不跑时靠它。见 `SCREEN_VIEWPORT` 的注释。
    {
        let _ = app.listen("t03-screen-dims", move |ev: tauri::Event| {
            let dims: serde_json::Value =
                serde_json::from_str(ev.payload()).unwrap_or(serde_json::Value::Null);
            write_screen_viewport("app", &dims);
        });
    }
    // ── T31 · Android：把球窗 view 缩到球的实际矩形（其余区域触摸穿透到主窗）──────
    // 球页在 900ms 上报 `#ball` 的 CSS 矩形；这里换算成物理像素、把球窗 view 的
    // LayoutParams 改成该矩形即完成 —— 球是 **CSS 居中锚定**，视口缩到球尺寸后
    // 它会自己落到 (0,0)，无需再对页面做任何平移（实测：加平移反而把球推出视图）。
    // ⚠ 只做一次：平板上球不会移动（拖动走系统 API、T31 实测不可用）；桌面不动（真窗口）。
    #[cfg(target_os = "android")]
    {
        let _ = app.listen("t03-ball-rect", move |ev: tauri::Event| {
            let p: serde_json::Value =
                serde_json::from_str(ev.payload()).unwrap_or(serde_json::Value::Null);
            let d = p.get("dpr").and_then(|v| v.as_f64()).unwrap_or(1.0);
            let nums = (
                p.get("x").and_then(|v| v.as_f64()),
                p.get("y").and_then(|v| v.as_f64()),
                p.get("w").and_then(|v| v.as_f64()),
                p.get("h").and_then(|v| v.as_f64()),
            );
            if let (Some(x), Some(y), Some(w), Some(h)) = nums {
                let (px, py, pw, ph) = (
                    (x * d).round() as i32,
                    (y * d).round() as i32,
                    (w * d).round() as i32,
                    (h * d).round() as i32,
                );
                // T42 · ③-2：原此处还缓存 `BALL_FRAME`（给"面板放到球旁"用）——
                //   锚点改成"屏幕右下角"后它没有读取者，已随该策略一起删除。
                let ok = wry::set_webview_frame("kmp-ball", px, py, pw, ph);
                log(&format!(
                    "[BALL] rect→view 同步 css=({x:.0},{y:.0},{w:.0}x{h:.0}) phys=({px},{py},{pw}x{ph}) wry_ok={ok}"
                ));
            } else {
                log("[BALL] ⚠ t03-ball-rect 缺字段，忽略");
            }
        });
    }
 // P1：Rust 侧窗口外/内尺寸（取证：outer=56×56，inner 是否受 DPI 缩放），写诊断日志
    {
        if let Some(w) = app.get_webview_window("kmp-ball") {
            let outer = w.outer_size().map(|s| format!("{}x{}", s.width, s.height)).unwrap_or_default();
            let inner = w.inner_size().map(|s| format!("{}x{}", s.width, s.height)).unwrap_or_default();
            let scale = w.scale_factor().unwrap_or(1.0);
            ball_pos_diag(&format!("size outer={} inner={} scale_factor={}", outer, inner, scale));
        }
    }
    log("[T03] 悬浮球/会话面板初始化完成（事件总线已注册）");
}

/// 诊断日志基路径（ 五，保留）：%LOCALAPPDATA%\kmp\logs\ball-dock-<日期>.log。
fn ball_dock_log_path() -> PathBuf {
    // ⚠ 2026-11-23：与 `obs.rs` 同一处修正 —— 原先硬编码 `%LOCALAPPDATA%\kmp\logs`，
    //   参赛版数据根挪到安装目录后这里会把日志漏在安装目录外，还会凭空造出
    //   `AppData\Local\kmp`。改走 `kmp_dirs::app_data_dir()`：开发版取值不变。
    let log_dir = crate::kmp_dirs::app_data_dir().join("logs");
    let _ = create_dir_all(&log_dir);
    let date = Local::now().format("%Y%m%d");
    log_dir.join(format!("ball-dock-{}.log", date))
}

/// 位置诊断日志（ 四）：只记录 位置变更 / 拖动起止 / 可见性校正。
/// 沿用既有 ball-dock-<日期>.log 文件（内容不再含 side/docked/gap 字段）；写失败静默。
fn ball_pos_diag(line: &str) {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(ball_dock_log_path())
    {
        let _ = file.write_all(format!("[{}] {}\n", timestamp, line).as_bytes());
    }
}

/// 可见性兜底（ 三，纯函数）：返回校正后的位置；原位置可见则 None。
/// 判定"完整窗口是否落在任一显示器可见区内"；不可见时拉回主显示器（monitors[0]）右下角留 margin。
/// 仅在启动 / 显示器拓扑变化时调用，严禁在拖动过程中或拖动结束后修正位置。
fn ball_visibility_correction(
    x: i32,
    y: i32,
    ball_size: i32,
    margin: i32,
    monitors: &[(i32, i32, i32, i32)],
) -> Option<(i32, i32)> {
    let visible = monitors.iter().any(|&(mx, my, mw, mh)| {
        x >= mx && y >= my && x + ball_size <= mx + mw && y + ball_size <= my + mh
    });
    if visible {
        return None; // 可见，不做任何修正（位置保持手动）
    }
    // 主显示器（monitors[0]）右下角，留 margin 边距；坐标从虚拟屏原点受 clamp 保护
    let &(mx, my, mw, mh) = match monitors.first() {
        Some(m) => m,
        None => return Some((margin, margin)),
    };
    let tx = (mx + mw - ball_size - margin).max(mx);
    let ty = (my + mh - ball_size - margin).max(my);
    Some((tx, ty))
}

/// 球移动：位置完全手动 —— 拖动中只记录、拖动结束也不修正位置。
/// 仅启动/拓扑变化时由 tauri_t03_init / 拓扑事件触发 ball_visibility_correction 校正。
fn ball_on_moved(app: &tauri::AppHandle, pos: tauri::PhysicalPosition<i32>) {
    crate::kmp_dirs::save_ball_pos(pos.x, pos.y);
    // 尺寸取窗口真实值（不再硬编码 56）。这里的缓存只是兜底 ——
    // 真正参与命中判定的是 capture.rs 对 HWND 的实时 GetWindowRect。
    let sz = app
        .get_webview_window("kmp-ball")
        .and_then(|w| w.outer_size().ok())
        .unwrap_or(tauri::PhysicalSize::new(56, 56));
    capture::set_ball_rect(Some((pos.x, pos.y, sz.width as i32, sz.height as i32)));
    // 拖动结束后（非拖动分支）也不做任何 set_position —— 用户松手在哪就是哪
    if capture::is_ball_dragging() {
        ball_pos_diag(&format!("drag pos=({},{})", pos.x, pos.y));
    }
}

/// 依据球所在屏幕半侧计算面板位置（不越屏；返回面板左上角 + 球相对面板所在侧）。
// （2026-09-22 批次2 已删除 SIDEBAR_* 常量 / sidebar_geometry / panel_place：
//   浮窗形态下位置与尺寸由前端记忆，Rust 不再参与定位。
//   原先那套「贴右缘 + 纵向居中 + 工作区高度 clamp」的逻辑随之作废。）

/// 判读结束后是否允许展开面板（P0-1 纯函数，单测用）。
/// 硬性约束：圈选进行中（armed / capturing）绝不展开 —— 面板 focusable=true，抢焦点会打断圈选。
fn panel_open_allowed(armed: bool, capturing: bool) -> bool {
    !armed && !capturing
}

/// 展开面板（判读完成 / 点击球 共用的唯一展开入口，P0-1）。
/// 已可见时仅刷新内容（流式 chunk 已全局广播进面板），**不再由 Rust 定位**，
/// 不重复 show / set_position / set_focus，避免闪烁与抢焦点。
/// 展开会话浮窗（判读完成 / 点击球 共用的唯一入口）。
///
/// 2026-09-22 批次2（浮窗化）：**Rust 不再决定尺寸与位置**。
///
/// 原因：浮窗几何由**前端记忆**（`localStorage`，存逻辑像素，见 `panel.ts` 的
/// `saveGeo` / `restoreGeo`）。若这里仍按「贴右缘」调 `set_size` / `set_position`，
/// 就会把前端刚恢复的位置覆盖掉 —— 这正是本次必须删掉 `panel_place` 的原因。
///
/// 首次打开（前端无记忆）用 `tauri.conf.json` 的初始尺寸，位置交给系统默认。
fn open_panel_near_ball(app: &tauri::AppHandle) {
    let Some(panel) = app.get_webview_window("kmp-panel") else {
        return;
    };
    if win_is_visible(app, "kmp-panel") {
        log("[T03] 会话浮窗已可见：仅刷新内容，不重复定位/聚焦（不闪烁）");
        return;
    }
    win_set_visible(app, "kmp-panel", true);
    let _ = panel.set_focus();
    // 通知前端（前端只做「滚到底」，几何由它自己恢复）
    let _ = app.emit_to("kmp-panel", "t03-panel-open", &serde_json::json!({}));
    log("[T03] 会话浮窗已展开（位置/尺寸由前端记忆恢复）");
}

/// 主窗「呼出 + 导航到指定路由」。
///
/// 为什么改成**事件**而不是原来的 `window.eval("window.location.hash=...")`：
///   · 注入是**盲发**：没有回执、不打日志，失败了完全看不出来 ——
///     这正是 master 报「点了没反应」时**无从查证**的原因；
///   · 前端 `Router` 本来就听 `hashchange`，由它经手导航语义更单一。
/// 仍**保留** eval 作为兜底（两者幂等：同一 hash 设两次是 no-op），
/// 覆盖「窗口刚 show 出来、前端监听尚未注册」的窗口期。
fn navigate_app(app: &tauri::AppHandle, hash: &str) {
    // ★ 2026-10-21：主窗被销毁后，托盘菜单与热键导航会走到这里。
    //   原来只打一行日志就放弃 ⇒「点了完全没反应」。
    //   现在走兜底取窗：没了就按配置重建，再导航。
    let Some(window) = ensure_main_window(app) else {
        log(&format!("[NAV] 主窗口不可用（重建失败），导航 {hash} 放弃"));
        return;
    };
    // ⚠ 必须先 `unminimize()`（2026-09-22 实机实测 master 报的「主窗未呼出，但调到了页面」）：
    //   主窗处于**最小化**状态时实测停在 (-25600,-25600)，而
    //     · `is_visible()` 对最小化窗口仍返回 **true**；
    //     · `show()` 不会把最小化窗口恢复；
    //     · `set_focus()` 对最小化窗口无效。
    //   于是路由切了、窗口却没上来。unminimize 补齐这一环。
    // ⚠ `unminimize` 同属 `#[cfg(desktop)]` impl ⇒ Android 上不存在「最小化」这个概念。
    #[cfg(windows)]
    let _ = window.unminimize();
    win_set_visible(app, "app", true);
    let _ = window.set_focus();
    let _ = app.emit_to("app", "t03-navigate", &serde_json::json!({ "hash": hash }));
    let _ = window.eval(&format!("window.location.hash = {};", serde_json::to_string(hash).unwrap_or_default()));
    log(&format!("[NAV] 主窗呼出 + 导航 → {hash}"));
}

/// 悬浮球左键点击的前端入口（2026-09-22）。
///
/// 与 capture.rs 的钩子 BallTap 构成**双路径**：钩子那条依赖 `BALL_RECT` 缓存，
/// 一旦缓存过期（球被拖过而 Moved 事件没接住）点击就会**完全静默**；
/// 这条走 WebView 自己的 click 事件，不依赖任何缓存。去重在 panel_toggle 里统一做。
#[tauri::command]
fn t03_panel_toggle(app: tauri::AppHandle) {
    log("[T03] 前端 click → panel_toggle");
    panel_toggle(&app);
}

/// 菜单窗口内边距（**物理像素**）—— 与 `ballmenu.html` 里 `#menu { inset: 8px }` 对应。
///
/// 为什么要有这个内边距：窗口尺寸 = 菜单盒子尺寸时，投影会被窗口**裁掉**
/// （悬浮球就踩过同一个坑：56×56 窗口装 56×56 球，shadow 与 hover 放大全被裁）。
/// 这里留 8px 给投影。定位时把它减掉，让**可见的**菜单盒子而不是窗口贴住光标。
const BALLMENU_PAD: f64 = 8.0;

/// 右键悬浮球 → 弹出会话菜单（自绘 HTML 菜单窗口，方案 Q1=B）。
///
/// 为什么是独立小窗口而不是 Tauri 原生菜单：master 选 B —— 原生菜单是系统样式，
/// 与自绘浮窗观感冲突。代价是多一个窗口、定位与失焦关闭要自己做（见 `ballmenu.ts`）。
///
/// 定位：菜单左上角贴在**光标右下**（Windows 右键菜单的手感），并按光标所在显示器的
/// 工作区做**贴边翻转** —— 右下放不下就翻到左/上。
/// 不翻转的话，鼠标靠近屏幕右下角时菜单会有一半在屏外（用户点了也看不见）。
#[tauri::command]
fn ball_menu_open(app: tauri::AppHandle) -> Result<(), String> {
    let Some(menu) = app.get_webview_window("kmp-ballmenu") else {
        return Err("菜单窗口不存在".into());
    };
    // 全链**物理像素**：cursor_position / Monitor::position|size / set_position 三者同口径，
    // 不需要 scale_factor 换算（混入逻辑像素才会在 125% 缩放下错位）。
    let cursor = app.cursor_position().map_err(|e| e.to_string())?;
    let size = menu.outer_size().map_err(|e| e.to_string())?;
    let (mw, mh) = (size.width as f64, size.height as f64);

    // 光标所在显示器的边界；一块都没命中就退回「不翻转」（宁可贴边也别算错）
    let (mut bx, mut by, mut bwd, mut bht) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    if let Ok(mons) = app.available_monitors() {
        for m in mons {
            let p = m.position();
            let s = m.size();
            let (mx, my) = (p.x as f64, p.y as f64);
            let (mw2, mh2) = (s.width as f64, s.height as f64);
            if cursor.x >= mx && cursor.x < mx + mw2 && cursor.y >= my && cursor.y < my + mh2 {
                bx = mx;
                by = my;
                bwd = mw2;
                bht = mh2;
                break;
            }
        }
    }

    let gap = 6.0;
    let mut x = cursor.x + gap - BALLMENU_PAD;
    let mut y = cursor.y + gap - BALLMENU_PAD;
    if bwd > 0.0 && (x + BALLMENU_PAD) + (mw - BALLMENU_PAD * 2.0) > bx + bwd {
        x = cursor.x - gap - mw + BALLMENU_PAD;
    }
    if bht > 0.0 && (y + BALLMENU_PAD) + (mh - BALLMENU_PAD * 2.0) > by + bht {
        y = cursor.y - gap - mh + BALLMENU_PAD;
    }
    if bwd > 0.0 {
        x = x.max(bx);
        y = y.max(by);
    }

    let _ = menu.set_position(tauri::PhysicalPosition::new(x, y));
    win_set_visible(&app, "kmp-ballmenu", true);
    let _ = menu.set_focus();
    log(&format!("[BALLMENU] 已弹出 at ({:.0},{:.0})", x, y));
    Ok(())
}

/// 关闭会话菜单（前端失焦 / Esc / 选中条目后调用）。
#[tauri::command]
fn ball_menu_close(app: tauri::AppHandle) -> Result<(), String> {
    win_set_visible(&app, "kmp-ballmenu", false);
    Ok(())
}

/// 关闭会话面板 —— 面板自己的「✕ / ─ / Esc」三个入口调用（T38）。
///
/// ── 为什么必须走 Rust，而不是前端 `getCurrentWindow().hide()` ──────────────
/// 前端窗口 API 命中的是 **tao 的 Android Window**（`set_visible` 空实现、
/// `is_visible()` 恒 false —— T24 归因，T34 实测复核）⇒ 在平板上是 **no-op**：
/// 三个按钮"**点得响、关不了**"。而 `win_set_visible` 是 T30 建的**唯一出口**
/// （desktop 走窗口系统；Android 额外走 wry `set_webview_visible`）⇒ 归口到这里，
/// 两端行为才一致。
///
/// ⚠ 与 `ball_menu_close` 同一条纪律：**窗口显隐不在前端做**（前端拿不到 AppHandle，
///   硬做只能再开一堆命令，反而更散 —— 见 `ballmenu.ts` 文件头）。
/// ⚠ 语义是**幂等**的"隐藏"，不是 toggle —— 不能用 `t03_panel_toggle` 顶替：
///   状态一旦不同步，toggle 会把面板**打开**（用户点「✕」反而弹出面板）。
#[tauri::command]
fn panel_hide(app: tauri::AppHandle) -> Result<(), String> {
    win_set_visible(&app, "kmp-panel", false);
    Ok(())
}

/// **只打开**会话面板（幂等；已开就什么都不做，绝不关）。
///
/// ── 为什么要有它（2026-10-23 第 3 批 3.2）────────────────────────────────
/// 原来平板上「长按悬浮球」走的路径是 `main.ts` 的 `window.__kmpOpenPanel()`
/// → `t03_panel_toggle` → **toggle**。master 明确要求：
/// 「长按出现悬浮会话弹窗，**单向，不要关闭**，关闭是用户自己点面板上的关闭按钮」。
/// 长按却被 toggle 掉，第二次长按就会把面板**收起来** —— 看上去像"长按失灵"。
/// ⇒ 新增这条只开不关的命令，长按路径改调它。桌面端行为逐字不变（同样只开）。
#[tauri::command]
fn panel_open(app: tauri::AppHandle) -> Result<(), String> {
    log("[T03] panel_open（只打开，不 toggle）");
    open_panel_near_ball(&app);
    Ok(())
}

/// 平板上面板浮窗被用户拖动到新位置（前端 pointermove 节流上报，**物理像素**）。
///
/// ⚠ 只有 Android 有这条路径：桌面的拖动是系统窗口拖动（`startDragging`），
///   位置由窗口系统自己改，前端只需 `saveGeo` 记进 localStorage。
///   平板上 tao 的窗口 API 是空实现 ⇒ 必须由前端算位移、由这里落帧。
///
/// 返回落帧后的实际矩形（可能被 clamp 到屏幕内）。
#[tauri::command]
fn panel_overlay_move(app: tauri::AppHandle, x: f64, y: f64) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    {
        let Some((_, _, w, h)) = android_panel_rect() else {
            return Err("面板浮窗还没摆出来过，不能拖动".into());
        };
        let (dpr, vw, vh) = SCREEN_VIEWPORT
            .get()
            .and_then(|m| m.lock().ok().and_then(|g| *g))
            .ok_or_else(|| "屏幕视口还没上报，无法把面板夹在屏内".to_string())?;
        let (sw, sh) = ((vw * dpr) as i32, (vh * dpr) as i32);
        let nx = (x.round() as i32).clamp(0, (sw - w).max(0));
        let ny = (y.round() as i32).clamp(0, (sh - h).max(0));
        panel_overlay_jni::show(nx, ny, w, h).map_err(|e| format!("拖动落帧失败：{e}"))?;
        set_android_panel_rect((nx, ny, w, h));
        Ok(serde_json::json!({ "x": nx, "y": ny, "w": w, "h": h }))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, x, y);
        Err("当前平台不支持自绘拖动（桌面用系统窗口拖动）".into())
    }
}

/// 读面板浮窗当前矩形 `(x, y, w, h)` **物理像素** + `dpr`（前端自绘拖动要用）。
///
/// 为什么必须由 Rust 给：首次打开时位置是 Rust 算的（上次记忆 / 右下角），
/// 前端完全不知道那个坐标。前端只知道自己被拖动了多少 ⇒ 必须有一个起点。
#[tauri::command]
fn panel_overlay_geometry() -> Result<serde_json::Value, String> {
    #[cfg(target_os = "android")]
    {
        let Some((x, y, w, h)) = android_panel_rect() else {
            return Err("面板浮窗还没摆出来过".into());
        };
        let dpr = SCREEN_VIEWPORT
            .get()
            .and_then(|m| m.lock().ok().and_then(|g| g.map(|t| t.0)))
            .unwrap_or(1.0);
        Ok(serde_json::json!({ "x": x, "y": y, "w": w, "h": h, "dpr": dpr }))
    }
    #[cfg(not(target_os = "android"))]
    {
        Err("当前平台没有「面板浮窗矩形」这个概念（桌面走系统窗口）".into())
    }
}

/// 拖动结束：把面板当前位置**记进磁盘**，下次打开沿用（第 3 批 3.4）。
///
/// 为什么松手才写盘、而不是每次 pointermove 都写：拖动时每秒几十次写文件
/// 既伤存储又会把主线程卡住（真正的「拖起来一卡一卡」）。位置先存内存，松手落盘。
#[tauri::command]
fn panel_overlay_save_pos() -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let Some((x, y, _w, _h)) = android_panel_rect() else {
            return Ok(()); // 从没摆过 ⇒ 没有可记的位置，不算失败
        };
        let Some((dpr, vw, vh)) =
            SCREEN_VIEWPORT.get().and_then(|m| m.lock().ok().and_then(|g| *g))
        else {
            return Ok(());
        };
        let (sw, sh) = ((vw * dpr) as i32, (vh * dpr) as i32);
        kmp_dirs::save_panel_pos(x, y, sw, sh);
        log(&format!("[PANEL] 位置已记住 ({x},{y}) @{sw}x{sh}"));
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        Ok(())
    }
}

/// 会话菜单条目动作。
///
/// 做成**单一入口 + action 字符串**而不是四条命令：动作集合与前端菜单是一份清单，
/// 拆成四个命令时「菜单加了条目但忘了注册命令」会变成静默失效（点下去毫无反应、无日志）。
#[tauri::command]
fn ball_menu_action(app: tauri::AppHandle, action: String) -> Result<(), String> {
    win_set_visible(&app, "kmp-ballmenu", false);
    log(&format!("[BALLMENU] action={action}"));
    match action.as_str() {
        // 打开/收起会话：走与左键点球**完全同一条**路径（panel_toggle）
        "panel" => panel_toggle(&app),
        // 新对话：先确保浮窗打开（否则用户看不到「已清空」的结果），再让前端清空
        "newchat" => {
            open_panel_near_ball(&app);
            let _ = app.emit_to("kmp-panel", "t03-panel-newchat", &serde_json::json!({}));
        }
        // 设置：与托盘菜单同一行为（呼出主窗 + 哈希路由直达设置页）
        "settings" => {
            // ★ 同上：主窗被销毁后，悬浮球右键菜单的「设置」也是静默失效。
            if let Some(window) = ensure_main_window(&app) {
                win_set_visible(&app, "app", true);
                let _ = window.set_focus();
                let _ = window.eval("window.location.hash = '#/settings';");
            }
        }
        // 语言学习模式：**翻转**而不是「打开」—— 它是个开关，再点一次就关掉。
        //
        // 为什么状态存 settings 不存内存：菜单窗口是短命的（每次右键重建），
        // 状态放内存会随窗口销毁而丢，用户每次开机都得重新切一遍。
        //
        // ⚠ 翻转失败必须让用户看见：这里 `?` 会把错误抛回前端，前端 `.catch`
        //   吞掉不弹框 —— 所以额外记一行日志，否则「点了没反应」无从排查。
        "lang" => {
            let now = crate::settings::capture_task();
            let next = if now == "lang" { "explain" } else { "lang" };
            match crate::settings::update_settings(
                "capture_task".into(),
                serde_json::json!(next),
            ) {
                Ok(_) => {
                    log(&format!("[BALLMENU] capture_task {now} → {next}"));
                    // 让已打开的面板立刻刷新模式徽章。不推这条事件的话，
                    // 面板上的徽章要等下次圈选才变，用户会以为没生效。
                    let _ = app.emit_to(
                        "kmp-panel",
                        "t03-capture-task",
                        serde_json::json!({ "task": next }),
                    );
                }
                Err(e) => {
                    // ★ 这里**不能**静默：写设置失败意味着模式没切成功，
                    //   而菜单已经关了，用户看不到任何反馈。
                    log(&format!(
                        "[BALLMENU][warn] capture_task 切换失败 {now} → {next}：{e}"
                    ));
                    return Err(e);
                }
            }
        }
        "quit" => app.exit(0),
        other => log(&format!("[BALLMENU] 未知动作: {other}（已忽略）")),
    }
    Ok(())
}

/// 面板展开/收起：可见→隐藏；不可见→走唯一展开入口 open_panel_near_ball。
fn panel_toggle(app: &tauri::AppHandle) {
    // 300ms 去重（2026-09-22）：同一个物理点击现在有**两条**检测路径 ——
    //   ① capture.rs 的全局鼠标钩子（BallTap，位移≤6px）
    //   ② ball.ts 的 `click`（左键、未拖动）
    // 两条都发起来会**双击**（开了又关）。去重让它们互为备份而不是互相打架：
    // 任一路径失效，另一条仍能把浮窗打开。
    // 300ms 足够短，不会妨碍「点两下」这种真实意图（人类连点间隔通常 >300ms）。
    {
        static LAST: std::sync::OnceLock<std::sync::Mutex<Option<std::time::Instant>>> =
            std::sync::OnceLock::new();
        let m = LAST.get_or_init(|| std::sync::Mutex::new(None));
        if let Ok(mut g) = m.lock() {
            if let Some(t) = *g {
                if t.elapsed() < std::time::Duration::from_millis(300) {
                    log("[T03] panel_toggle 去重命中（300ms 内的重复信号，忽略）");
                    return;
                }
            }
            *g = Some(std::time::Instant::now());
        }
    }
    if app.get_webview_window("kmp-panel").is_none() {
        // ⚠ 原来这里是静默 return —— 「点球没反应且日志一片空白」正是它造成的：
        //   看得见图/看不见窗都无从判断。现在每条分支都必须留痕。
        log("[T03] panel_toggle 失败：kmp-panel 窗口不存在");
        return;
    }
    if win_is_visible(app, "kmp-panel") {
        log("[T03] panel_toggle → 浮窗当前可见，执行收起");
        // ⚠ 2026-09-22 修正：这里原本「先 emit t03-panel-close 播滑出动画，170ms 后再 hide」。
        // 但那套 `#card { translateX }` 滑出动画**已随侧栏形态一起删除**
        // （见 `panel.ts` 里的同名说明：`t03-panel-open/close` 不再驱动 transform，
        //   且已**没有任何前端监听 close**）。所以这 170ms 现在是**纯延迟**：
        // 点球收起浮窗会先卡 170ms 才消失，动画却根本不存在。
        // 浮窗形态下「点一下就收」才是预期手感（豆包也是立即收）。
        win_set_visible(app, "kmp-panel", false);
        return;
    }
    open_panel_near_ball(app);
}

/// P0-4：进程内追问轮次计数（会话近似；每追问 +1，用于定位「问到第几轮开始不稳定」）。
static ASK_ROUND: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// 面板多轮追问：历史 + 新问题拼 prompt → 流式 → panel-chunk 事件；
/// P0-2：流式完成后落库（parent_id 非空 → 生成 8+2n 子编号；空 → 顶层新建），
/// 落库后 emit t03-knowledge-saved 让面板挂 get/星标/删除条。失败仅日志（不打断流式展示）。
///
///  P0-1：Rust 侧对历史做裁剪（轮数≤8/字符≤6000，最近一轮必保留）。
/// ⚠ 2026-09-22 更正：原文写"前端已裁"，但前端自P1-6 起**不再自行裁剪**
///        （`panel.ts` 注明"裁剪单源"，只 `slice(0, len-1)` 去掉末条）——裁剪就发生在下面这处。
///  P0-2：parent 关联 selection 截图 → 多模态带图（取不到 → 纯文本并日志注明，不报错）；
///  P0-3：prompt 复用主链路 model_stream_prompt（同一套模板 + 结构化历史，不再裸 {role}: {content}）；
///  P0-4：ask_round / prompt_bytes 打点；失败分类（网络中断 / 输出为空 / 上下文超限 / 落库失败）。
/// 阶段 G：关系生产模式（拍板 #1；manual/confirm/judge/offline，默认 confirm，读设置文件失败回落默认）。
fn relation_mode() -> String {
    crate::settings::load_settings()
        .ok()
        .and_then(|m| m.get("relation_mode").cloned())
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "confirm".to_string())
}

/// 阶段 G：offline 批跑（嵌入回填 + 语义相似 link 建议；仅 relation_mode=offline 时动作）。
fn run_offline_relation_batch() {
 // P2-2（M8 向量单源）：**先搬家，再补算**。
    // 进程内只做一次：把 registry 里已经算好的向量搬进 unit_embed（本地零网络）。
    // 不放在 relation_mode() 判定之后 —— 无论关系生产用哪种模式，
    // 语义召回都依赖 unit_embed 有数据。
    {
        use std::sync::Once;
        static M8_BACKFILL: Once = Once::new();
        M8_BACKFILL.call_once(|| {
            let Some(db) = crate::db::global() else {
                return;
            };
            match crate::graph::backfill_unit_embed_from_registry(db) {
                Ok((ok, skipped, total)) => {
                    crate::log(&format!(
                        "[M8] unit_embed 回填完成 成功={ok} 跳过={skipped} registry={total}"
                    ));
                    crate::evt::push(
                        "offline",
                        "unit_embed_backfill",
                        true,
                        0,
                        &format!("ok={ok} skipped={skipped} total={total}"),
                    );
                }
                Err(e) => crate::log(&format!("[M8] unit_embed 回填失败（仅日志）: {e}")),
            }
        });
    }
    if relation_mode() != "offline" {
        return;
    }
    let t0 = std::time::Instant::now();
    let Some(db) = crate::db::global() else {
        return;
    };
    let r1 = crate::graph::backfill_embeddings(db, 24 * 3600);
    let r2 = crate::graph::embed_similar_links(db, 24 * 3600, 0.5);
    let ms = t0.elapsed().as_millis() as i64;
    match (&r1, &r2) {
        (Ok((done, failed)), Ok(created)) => {
            // ★ N1（Q1：显式降级 + 可见提示）：原先这里**无论成败都发 ok=true +
            //   "embed=0 links=0"** —— 而离线时嵌入**全部失败**同样产出 0 条，
            //   与"没有新卡要处理"完全同形（这就是台账说的"向量库静默为空"）。
            //   现在只要 failed>0 就发一条**可见的降级事件**（事件表里显示为失败色），
            //   并写明"关键词检索仍可用"，免得把降级误读成崩溃。
            if *failed > 0 {
                crate::log(&format!(
                    "[OFFLINE] 嵌入回填降级 done={done} failed={failed} created={created}"
                ));
                crate::evt::fail(
                    "offline",
                    "batch_offline_degraded",
                    ms,
                    &format!(
                        "语义相似降级：嵌入回填 {done} 成功 / {failed} 失败（可能离线）；\
                         本次未产出语义连线，关键词检索仍可用"
                    ),
                );
            } else {
                crate::log(&format!("[OFFLINE] 嵌入回填 done={done} 相似建议 created={created}"));
                crate::evt::push(
                    "offline",
                    "batch_offline",
                    true,
                    ms,
                    &format!("embed={done} links={created}"),
                );
            }
        }
        (Err(e), _) | (_, Err(e)) => crate::evt::fail("offline", "batch_offline", ms, e),
    }
}

// 追问使用独立的取消句柄。关闭流会同时关闭请求，不改动主对话或圈选的全局标记。
type PendingPanelAsk = Option<(String, futures_util::future::AbortHandle)>;
static PANEL_ASK: std::sync::Mutex<PendingPanelAsk> = std::sync::Mutex::new(None);

fn take_panel_ask(active: &mut PendingPanelAsk, request_id: &str) -> Option<futures_util::future::AbortHandle> {
    if active.as_ref().is_some_and(|(id, _)| id == request_id) {
        active.take().map(|(_, handle)| handle)
    } else {
        None
    }
}

#[tauri::command]
fn panel_stop_ask(request_id: String) -> bool {
    let mut active = PANEL_ASK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(handle) = take_panel_ask(&mut active, &request_id) {
        handle.abort();
        return true;
    }
    false
}

#[test]
fn stopped_panel_ask_cannot_commit_or_cancel_next_round() {
    let (handle, _registration) = futures_util::future::AbortHandle::new_pair();
    let mut active = Some(("current".into(), handle.clone()));
    assert!(take_panel_ask(&mut active, "old").is_none());
    assert!(!handle.is_aborted());
    take_panel_ask(&mut active, "current").unwrap().abort();
    assert!(handle.is_aborted());
    assert!(take_panel_ask(&mut active, "current").is_none());
}

/// 追问。
///
/// `force_bg`（批 C2）：面板上的「结合背景」开关。true → 本次追问用 `Strong`
/// （允许正文展开关联）；false → 按设置 `answer_bg_link`。
/// 为什么做成**单次**开关而不是改设置：需要强关联的场景是具体某一次追问，
/// 不是长期偏好 —— 让用户去设置页改再改回来，成本远高于点一下。
fn panel_ask(
    app: tauri::AppHandle,
    question: String,
    history: serde_json::Value,
    parent_id: Option<i64>,
    force_bg: bool,
    request_id: String,
) {
    let (handle, registration) = futures_util::future::AbortHandle::new_pair();
    let mut active = PANEL_ASK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, previous)) = active.replace((request_id.clone(), handle.clone())) {
        previous.abort();
    }
    drop(active);
    thread::spawn(move || {
        // P0-4：第几轮追问
        let ask_round = ASK_ROUND.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        // 解析历史并裁剪：**这是裁剪的唯一发生点**（前端不再自行裁，见 panel.ts 的
        // "裁剪单源"说明）—— 2026-09-22 更正了"前端已裁剪"这一与实现相反的表述。
        let mut msgs: Vec<(String, String)> = Vec::new();
        if let Some(arr) = history.as_array() {
            for h in arr.iter().skip(arr.len().saturating_sub(200)) {
                let role = h.get("role").and_then(|v| v.as_str()).unwrap_or("user").to_string();
                let content = h.get("content").and_then(|v| v.as_str()).unwrap_or("").to_string();
                msgs.push((role, content));
            }
        }
        msgs.push(("user".into(), question.clone()));
        // P0-1：约束上下文（轮数 ≤8 / 字符 ≤6000；最近一轮必保留）
        let trimmed = kmp_judge::trim_history_default(&msgs);
        let hist_chars: usize = trimmed.iter().map(|(_, c)| c.chars().count()).sum();
        if hist_chars > kmp_judge::ASK_MAX_CHARS {
            log(&format!(
                "[ASK][warn] round={ask_round} 上下文超限 hist_chars={hist_chars}（保留最近轮兜底）"
            ));
        }
        // P0-2：带原图（父 knowledge 的 selection 截图 BLOB → PNG data URL）
        let mut image_url: Option<String> = None;
        if let Some(pid) = parent_id {
            match crate::db::global() {
                Some(db) => {
                    let conn = db.conn.lock();
                    // 第 24 轮 · 批4④：**路径优先、BLOB 回落**。
                    // 新行只写路径（省掉一份重复存储），存量 790 行只有 BLOB
                    // ⇒ 两条路都留着就不需要一次性回填大表。
                    let shot: Option<Vec<u8>> = conn
                        .query_row(
                            "SELECT COALESCE(screenshot_path,''), screenshot FROM selection \
                             WHERE knowledge_id=?1 ORDER BY id DESC LIMIT 1",
                            [pid],
                            |r| {
                                let p: String = r.get(0).unwrap_or_default();
                                let b: Option<Vec<u8>> = r.get(1).ok();
                                Ok((p, b))
                            },
                        )
                        .ok()
                        .and_then(|(p, b)| {
                            if p.is_empty() {
                                b
                            } else {
                                std::fs::read(&p).ok().or(b)
                            }
                        });
                    match shot {
                        Some(bytes) if !bytes.is_empty() => {
                            let b64 = kmp_judge::dpapi::b64_encode(&bytes);
                            image_url = Some(format!("data:image/png;base64,{b64}"));
                            log(&format!("[ASK][vision] round={ask_round} 追问携带原图 bytes={}", bytes.len()));
                        }
                        Some(_) => log(&format!("[ASK][vision] round={ask_round} 父 selection 截图为空 → 纯文本回落")),
                        None => log(&format!("[ASK][vision] round={ask_round} 取不到父 selection 截图 → 纯文本回落")),
                    }
                }
                None => log(&format!("[ASK][vision] round={ask_round} DB 未就绪 → 纯文本回落")),
            }
        } else {
            log(&format!("[ASK][vision] round={ask_round} 无父 knowledge（顶层追问）→ 纯文本"));
        }
        // P0-3：父素材（父 knowledge 正文前部作为文字依据）+ 主链路模板（结构化历史）
        let mut parent_excerpt = String::new();
        if let Some(pid) = parent_id {
            if let Some(db) = crate::db::global() {
                if let Ok(row) = crate::knowledge::get_knowledge(db, pid) {
                    parent_excerpt = row.body_md.chars().take(600).collect();
                }
            }
        }
 // 追问检索用父素材前缀（在 evidence 移动 parent_excerpt 前克隆，避免二次移动）
        let parent_excerpt_head: String = parent_excerpt.chars().take(20).collect();
        let evidence = if parent_excerpt.is_empty() { question.clone() } else { parent_excerpt };
        let follow_pkt = kmp_judge::JudgeContextPacket {
            focus: Some(kmp_judge::FocusInfo {
                selected_text: Some(evidence),
                ..Default::default()
            }),
            image_data_url: image_url.clone(),
            // i18n §10.4：判读 prompt 第 9 条按界面语言注入（见 settings::ui_locale）
            locale: crate::settings::ui_locale(),
            ..Default::default()
        };
 // 追问也走联网检索（同一 search_enabled 控制；每次必搜）──
        // query 构造：优先抽取当前问题；问题过短时用父素材前缀补齐（仍走纯规则，不加模型往返）；
        // 前缀取自上面已克隆的 parent_excerpt_head。
        let mut q = crate::websearch::extract_query(&question, None);
        if q.chars().count() < 8 && !parent_excerpt_head.is_empty() {
            q = crate::websearch::extract_query(&format!("{parent_excerpt_head} {question}"), None);
        }
        crate::log(&format!(
            "[SEARCH][query] source=panel_ask round={ask_round} query=\"{q}\""
        ));
        if handle.is_aborted() { return; }
        let search_out = crate::websearch::run_search(&q);
        if handle.is_aborted() { return; }
        if search_out.path != "disabled" {
            let used = matches!(search_out.path, "success" | "success_mock");
            let detail = if used {
                format!("本次已联网检索 · {} 条来源", search_out.snippets.len())
            } else {
                format!(
                    "本次未联网（{}）",
                    kmp_judge::strip_no_key_mark(&search_out.reason)
                )
            };
            let _ = app.emit_to(
                "kmp-panel",
                "t03-search-note",
                &serde_json::json!({ "request_id": request_id, "used": used, "path": search_out.path, "detail": detail }),
            );
        }
        let follow_pkt = if let Some(block) = &search_out.block {
            kmp_judge::JudgeContextPacket {
                background: Some(match follow_pkt.background.as_ref() {
                    Some(b) => format!("{b}\n\n{block}"),
                    None => block.clone(),
                }),
                ..follow_pkt
            }
        } else {
            follow_pkt
        };
 // P0-4：相关记忆注入（查询串 = 本次问题 —— 追问时问题比原选区更能表达意图）
        let mut follow_pkt = follow_pkt;
        // 批 C2：本次追问的关联强度 —— 面板开关优先，否则按设置
        follow_pkt.bg_link = if force_bg {
            kmp_judge::BgLink::Strong
        } else {
            crate::settings::answer_bg_link()
        };
        attach_memory(&mut follow_pkt, &question);
        if handle.is_aborted() { return; }
        if force_bg && follow_pkt.memory_block.is_none() {
            let _ = app.emit_to("kmp-panel", "t03-prompt-note", &serde_json::json!({
                "request_id": request_id, "no_background": true,
            }));
        }

        // 阶段 G（拍板 #1/#9）：结构化建议块（关系 ≤5 + 延伸 ≤3 + 澄清 ≤3）已并入
 // model_ask_prompt 模板第 ⑥ 段（T1）。改动前在此处 format! 拼接，
        // 与模板内 answer_style_rules（旧文案「不要输出 JSON、不要任何标记符号」）同请求冲突，
        // 属模板层不自洽靠调用方容错掩盖；现由模板自己保证风格规则与建议格式一致。
 // P1-5：输入侧预算门控（追问链路自带 parent_excerpt + 检索块，
        // 是最容易触顶的一条；超硬上限直接给可读原因并中止，不发必然失败的请求）
        let budgeted = kmp_judge::model_stream_prompt_budgeted(
            &follow_pkt,
            &trimmed,
            kmp_judge::PROMPT_MAX_CHARS,
        );
        if !budgeted.degraded.is_empty() {
            log(&format!(
                "[PROMPT][budget] source=panel_ask round={ask_round} chars={} {}",
                budgeted.chars,
                budgeted.degraded_text()
            ));
            crate::evt::push(
                "prompt",
                "budget_degraded",
                false,
                0,
                &budgeted.degraded_text(),
            );
            let _ = app.emit_to(
                "kmp-panel",
                "t03-prompt-note",
                &serde_json::json!({ "request_id": request_id, "detail": format!("已按上下文预算降级：{}", budgeted.degraded_text()) }),
            );
        }
        if budgeted.over_hard {
            let msg = format!(
                "本次追问上下文过大（{} 字 > {}），已跳过本次追问。请缩短提问或缩小原选区后重试",
                budgeted.chars,
                kmp_judge::PROMPT_HARD_MAX_CHARS
            );
            log(&format!("[PROMPT][budget] source=panel_ask round={ask_round} over_hard（未发送请求）"));
            crate::evt::push("prompt", "too_long", false, 0, &msg);
            let _ = app.emit_to(
                "kmp-panel",
                "t03-panel-verdict",
                &serde_json::json!({ "request_id": request_id, "ok": false, "reason": msg }),
            );
            return;
        }
        let prompt = budgeted.prompt;
        let prompt_bytes = prompt.len();
        log(&format!(
            "[ASK][start] round={ask_round} prompt_bytes={prompt_bytes} prompt_ver={} parent={parent_id:?} 图={} 历史条数={}",
            kmp_judge::PROMPT_VERSION,
            if image_url.is_some() { "带图" } else { "无图" },
            trimmed.len()
        ));
        // P1-F 打点：判读发起
        crate::evt::push(
            "ask",
            "ask_start",
            true,
            0,
            &format!("round={ask_round} parent={parent_id:?}"),
        );
        // ── 阶段 H：对话持久化（拍板 #5/#8/#9）——归属会话 + user 消息 + 问题卡 ──
        // 无父卡的首次提问等回答保存后创建会话，以该回答卡为根。
        // 审查 P1-1：会话与卡片一律挂链根（沿 parent 上溯），避免多轮追问分裂会话/层级不平坦。
        let mut session_id: Option<i64> = None;
        let mut chain_root: Option<i64> = None;
        if let Some(pid) = parent_id {
            if let Some(db) = crate::db::global() {
                let root = crate::conversation::root_knowledge_id(db, pid);
                chain_root = Some(root);
                match crate::conversation::find_or_create_session(db, root) {
                    Ok(sid) => {
                        session_id = Some(sid);
                        crate::conversation::append_msg_logged(
                            db, sid, "user", &question, None, "",
                        );
                        match crate::conversation::create_question_card(db, root, &question) {
                            Ok(qk) => log(&format!("[CONV] 问题卡 kid={qk} root={root} round={ask_round}")),
                            Err(e) => log(&format!("[CONV] 问题卡失败 round={ask_round}: {e}")),
                        }
                    }
                    Err(e) => log(&format!("[CONV] 会话归属失败 round={ask_round}: {e}")),
                }
            }
        }
        let rt = kmp_runtime();
        let q_clone = question.clone();
        let app_save = app.clone();
        // 批 B · P0-1c：追问回答卡写 Vault 时用**父素材摘录**当 evidence_text。
        // 它在原作用域里只被检索 query 用过一次（上面 3187 行），async 块拿不到 ⇒ 先 clone 进来。
        let p_excerpt_head = parent_excerpt_head.clone();
        let generate = async move {
            // ── 批 A1：追问链路的球态（thinking → 结束回落）──────────────────────
            // 用 RAII 守卫而不是"末尾写一句"：本块内有两条提前 `return`
            // （见 `[T04]` 的失败分支），末尾收口在那两条路径上会被跳过
            // —— 表现是"球永远停在思考中"，且只在特定失败路径复现。
            // Drop 收口则每条出口都必经（含 return / ? / panic 展开）。
            let _ball_guard = crate::app_shell::BallThinkingGuard::new(&app_save);
            use futures_util::StreamExt;
            let t_req = Instant::now();
            let mut first_token_ms: Option<u64> = None;
            let mut full = String::new();
            // 批次2 P0-1：退避重试（judge_retries 上限；仅「尚未产出任何 token」的瞬时失败重试，避免重复输出）
            let max_tries = crate::settings::load_settings()
                .ok()
                .and_then(|m| m.get("judge_retries").cloned())
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 5))
                .unwrap_or(3);
            let mut got_done = false;
            let mut err_hint = String::new();
            let mut last_hint = String::from("网络中断或输出为空");
            'retry: for attempt in 1..=max_tries {
                full.clear();
                first_token_ms = None;
                got_done = false;
                err_hint.clear();
                let mut stream = kmp_judge::stream_chat(prompt.clone(), image_url.clone()).await;
                while let Some(chunk) = stream.next().await {
                    if !chunk.done && !chunk.is_error {
                        if first_token_ms.is_none() && !chunk.text.is_empty() {
                            first_token_ms = Some(t_req.elapsed().as_millis() as u64);
                        }
                        full.push_str(&chunk.text);
                        let _ = app.emit_to("kmp-panel", "panel-chunk",
                            &serde_json::json!({ "request_id": request_id, "text": chunk.text, "done": false }));
                    } else {
                        if chunk.is_error {
                            err_hint = chunk.text.clone();
                        }
                        got_done = !chunk.is_error && chunk.source.as_deref() != Some("interrupted");
                        break;
                    }
                }
                if got_done && !full.trim().is_empty() {
                    break 'retry; // 成功
                }
                if !err_hint.is_empty() {
                    last_hint = err_hint.clone();
                }
                // 永久错误（鉴权/参数/上下文超限）重试无意义 → 立即放弃
                if !err_hint.is_empty()
                    && kmp_judge::classify_err(&err_hint) == kmp_judge::ErrClass::Permanent
                {
                    break 'retry;
                }
                if attempt >= max_tries {
                    break 'retry;
                }
                if first_token_ms.is_none() {
                    let wait = kmp_judge::backoff_ms(attempt);
                    log(&format!(
                        "[ASK][retry] round={ask_round} attempt={attempt} wait={wait}ms hint={last_hint} prompt_bytes={prompt_bytes}"
                    ));
                    crate::evt::push("ask", "ask_retry", false, 0, &format!("attempt={attempt} wait={wait} hint={last_hint}"));
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                    continue 'retry;
                }
                break 'retry;
            }
            // 与停止操作竞争同一个句柄。被停止的这一轮不能进入保存分支。
            if take_panel_ask(&mut PANEL_ASK.lock().unwrap_or_else(|e| e.into_inner()), &request_id).is_none() {
                return;
            }
            let total_ms = t_req.elapsed().as_millis();
            // ── P0-4：失败分类 + 面板提示（保留「未生成知识卡片，未存档」语义）──
            if !got_done {
                log(&format!("[ASK][err] round={ask_round} 流未收到 done（网络/中断）"));
                let _ = app_save.emit_to(
                    "kmp-panel",
                    "t03-panel-verdict",
                    &serde_json::json!({ "request_id": request_id, "ok": false, "reason": format!("请求中断或网络超时（本次未生成知识卡片，未存档），第{ask_round}轮追问") }),
                );
                return;
            }
            if full.trim().is_empty() {
                log(&format!("[ASK][err] round={ask_round} 输出为空 total_ms={total_ms}"));
                let _ = app_save.emit_to(
                    "kmp-panel",
                    "t03-panel-verdict",
                    &serde_json::json!({ "request_id": request_id, "ok": false, "reason": "本轮没有生成有效回答（未生成知识卡片，未存档），请换个问法重试" }),
                );
                return;
            }
            log(&format!(
                "[ASK][ok] round={ask_round} first_token_ms={:?} chars={} total_ms={total_ms} prompt_bytes={prompt_bytes}",
                first_token_ms,
                full.chars().count()
            ));
            crate::evt::push("ask", "ask_ok", true, total_ms as i64, &format!("chars={}", full.chars().count()));
 // ── P0-2：流式完成 → 落库（子链/顶层）──
            // 阶段 G：剥离结构化建议块 → 干净正文落库（正文不携带 JSON 污染）
            let (clean_full, ai_sugg) = kmp_judge::parse_ai_suggestions(&full);
            let persist = if clean_full.trim().is_empty() { full.trim().to_string() } else { clean_full };
            let finish_answer = |knowledge_id: Option<i64>| {
                let _ = app_save.emit_to("kmp-panel", "panel-chunk", &serde_json::json!({
                    "request_id": request_id, "text": "", "done": true,
                    "answer": persist, "knowledge_id": knowledge_id,
                    "attachments": ai_sugg.as_ref().map(kmp_judge::attachments_json)
                }));
            };
            if let Some(db) = crate::db::global() {
                let meta = crate::knowledge::derive_meta(&persist, &q_clone, &[]);
                // 审查 P1-1：回答卡挂链根（与问题卡同级，层级平坦）；顶层追问保持原行为
                let card_parent = chain_root.or(parent_id);
                match crate::knowledge::insert_knowledge(db, "panel:followup", card_parent, &meta) {
                    Ok(kid) => {
                        let code = crate::knowledge::get_code(db, kid).unwrap_or_default();
                        log(&format!(
                            "[T04] 追问落库 kid={kid} code={code} parent={card_parent:?} round={ask_round}"
                        ));
                        // 回答卡标记 answer（与 question 卡对称，喂问题树镜）
                        let _ = crate::conversation::mark_kind(db, kid, "answer");
                        // 阶段 G（拍板 #1/#9）：关系建议 + 延伸建议落库
 // 批2：附件由「字符串数组」升级为**对象**
                        // `{"followups":[…],"index":[…],"quote":"…"}` —— 与首轮判读共用同一份数据面，
                        // 让面板/侧栏能把「要点索引 + 原文依据」也渲染出来（追问与首轮同规格）。
                        // 批 B · P0-1c：同一份 relations **两处都写**（不是二选一）——
                        // `graph_edge` 给图用（已 id 化），frontmatter 给 Obsidian 用（概念名）。
                        let mut rel_pairs: Vec<(String, String)> = Vec::new();
                        let followups_json: String = if let Some(s) = &ai_sugg {
                            let mode = relation_mode();
                            if mode != "manual" && mode != "offline" {
                                let confirmed = mode == "judge";
 // P2-4：上限引用 judge_lib 常量（与 prompt 文本同源）
                                for r in s.relations.iter().take(kmp_judge::SUGG_MAX_RELATIONS) {
                                    let _ = crate::graph::insert_ai_relation(db, kid, &r.target, &r.rel_type, &r.reason, confirmed);
                                    rel_pairs.push((r.target.clone(), r.rel_type.clone()));
                                }
                            }
                            // 形状定义收敛到 judge_lib::attachments_json（唯一定义处，带契约测试）
                            kmp_judge::attachments_json(s)
                        } else {
                            String::new()
                        };
                        // 阶段 H：AI 回答即知识卡 —— assistant 消息写好，ref 指向落库子卡（展示锚点单真相源）
                        // 在空白小窗直接提问时，第一张回答卡就是新会话的根。
                        if parent_id.is_none() {
                            if let Ok(sid) = crate::conversation::find_or_create_session(db, kid) {
                                session_id = Some(sid);
                                crate::conversation::append_msg_logged(db, sid, "user", &q_clone, None, "");
                            }
                        }
                        if let Some(sid) = session_id {
                            crate::conversation::append_msg_logged(db, sid, "assistant", &persist, Some(kid), &followups_json);
                        }
                        // ── 批 B · P0-1c：追问的**回答卡**必须落 Vault ───────────────────
                        // 口径 A（已拍 Q1）的不变量 = `count(knowledge WHERE kind_tags<>'question')
                        // == Vault 卡片数` ⇒ 追问产生的 `answer` 卡（有 title/body/code）必须写 .md。
                        // ⚠ **该等式只是「写入侧不变量」，不是「存量校验式」**：2026-09-23 实测存量
                        //   差 **279**（277 条 `kind_tags=''` 老残留 + 2 条 answer），且 P0-1b 已决定
                        //   **不清算**那 277 条 ⇒ 补写这 2 条后仍差 277。**不要**拿这个等式去断言全库。
                        // ⚠ `question` **锚点不写**（Q1 明写它「不是卡片」，正文为空）—— 已有行为正确，
                        //   不要顺手给它也补一个 .md，那会凭空造出一批空卡。
                        // ⚠ **不调 `dedup::decide`**（有意）：每轮追问的回答是独立内容，
                        //   「内容相同就复用既有 kid」会让面板把新旧答案指到同一张卡上。这里逐轮新建。
                        //   （这也意味着 P0-1a 的落库前移**不覆盖追问路径**，理由即此。）
                        let card_ev = if p_excerpt_head.trim().is_empty() {
                            q_clone.clone()
                        } else {
                            p_excerpt_head.clone()
                        };
                        if let Err(e) = crate::dedup::mark(db, kid, &card_ev, &q_clone) {
                            log(&format!("[T04] 追问卡指纹登记失败（仅告警）kid={kid}: {e}"));
                        }
                        // 先取长度：rel_pairs 会随 send 一起 move 进 CardCmd（E0382）
                        let n_rel = rel_pairs.len();
                        match crate::card_writer::global_tx() {
                            Some(tx) => {
                                let _ = tx.send(crate::card_writer::CardCmd {
                                    // 追问没有 verdict 语义 → 用**问题原词**（真实、不含糊），
                                    // 比主路径硬编码的 "已懂" 更诚实（`main.rs` 的 verdict_short 是常量）
                                    verdict: q_clone.clone(),
                                    evidence_text: card_ev.clone(),
                                    // `validate()` 的白名单只有 uia/ocr/none；追问无采集来源 ⇒ none
                                    evidence_source: "none".into(),
                                    ts: chrono::Local::now().timestamp_millis(),
                                    window_label: None,
                                    bbox: None,
                                    answer: Some(persist.clone()),
                                    key_points: Vec::new(),
                                    source_quote: None,
                                    code: Some(code.clone()),
                                    title: Some(meta.title.clone()),
                                    relations: rel_pairs,
                                    // 第 24 轮 · 批4①：追问卡没有圈选截图
                                    screenshot_path: None,
                                    // 批 D1：追问的"原文"是父素材摘录，不是 OCR 结果 ⇒ 不判低质
                                    evidence_quality: None,
                                    anchor: None,
                                    text_key: None,
                                    origin: None,
                                    doc_ref: None,
                                });
                                log(&format!(
                                    "[T04] 追问回答卡已投递写卡 kid={kid} code={code} round={ask_round} rels={}",
                                    n_rel
                                ));
                            }
                            // 启动顺序敏感：写卡线程未就绪时**只告警不阻断**（落库已成功）
                            None => log(&format!(
                                "[T04] 写卡通道未就绪，追问 kid={kid} 只落库不写卡（round={ask_round}）"
                            )),
                        }
                        finish_answer(Some(kid));
                        let _ = app_save.emit_to(
                            "kmp-panel",
                            "t03-knowledge-saved",
                            &serde_json::json!({ "knowledge_id": kid, "code": code, "kind": "ask", "request_id": request_id }),
                        );
                        // ★ 批 C3（2026-09-27）：`t03-clarify-asked` 的发送**已整体删除**。
                        //   改动前这里会发一条"AI 觉得有歧义、要用户点按钮澄清"的事件，
                        //   面板据此渲染「为把卡建准，请先澄清：…」的咨询条。
                        //   用户判定该交互让使用变复杂 ⇒ 连事件、UI、prompt 字段一起下线。
                        //   替代方案在回答规范里：信息不足时按最可能的解读作答，
                        //   并在末段用一句话说明按哪种解读（零额外操作）。
                        let _ = &ai_sugg; // 该变量仍用于下面的关系/追问块，不要删
                    }
                    Err(e) => {
                        log(&format!("[T04] 追问落库失败 round={ask_round}: {e}"));
                        crate::evt::fail("ask", "ask_save_fail", total_ms as i64, &e);
                        finish_answer(None);
                        let _ = app_save.emit_to(
                            "kmp-panel",
                            "t03-panel-verdict",
                            &serde_json::json!({ "request_id": request_id, "ok": false, "reason": "回答已生成但保存失败（未生成知识卡片，未存档）" }),
                        );
                    }
                }
            } else {
                log("[T04] 全局 DB 未就绪，追问跳过落库");
                finish_answer(None);
            }
        };
        rt.spawn(futures_util::future::Abortable::new(generate, registration));
    });
}


// ─────────────────────────────────────────────────────────────
// 单测：P0-1 面板展开门控（纯函数，无需真窗口）
// 单测：可见性兜底（位置完全手动后唯一的自动位置行为）
// ─────────────────────────────────────────────────────────────
/// P0-A 可测化①：该分片是否应计入「模型答案正文」。
///
/// 改动前的等价逻辑是 `!chunk.text.is_empty()` —— 对传输层错误串一视同仁，
/// 于是「连接失败：{e}」这种 `done=true` 的错误分片被写进 full，进而被当作答案写卡落库。
/// 现在错误分片与未结束分片都不计入。
fn chunk_counts_as_answer(chunk: &kmp_judge::StringChunk) -> bool {
    !chunk.is_error && !chunk.done && !chunk.text.is_empty()
}

/// P0-A 可测化②：流式结果是否算「成功拿到答案」。
///
/// 三个条件缺一不可：收到 done、**没有出现过错误分片**、正文非空。
/// 中间那条是本次修复的核心——改动前 `ok = got_done && !full.trim().is_empty()`，
/// 错误分片自身就满足后两个条件。
fn stream_outcome_ok(got_done: bool, had_error: bool, full: &str) -> bool {
    got_done && !had_error && !full.trim().is_empty()
}

#[cfg(test)]
mod t72_tests {
    use super::*;

    // （2026-09-22 批次2 已删除 3 条 sidebar 几何单测：
    //   `sidebar_docks_to_ball_monitor_right_edge` / sidebar_never_overflows_small_screens /
    //   sidebar_falls_back_without_monitors —— 它们锚定的是「贴右缘侧栏」的定位规则，
    //   浮窗形态下该规则已作废（几何改由前端记忆）。
    //   ⚠ 下一步要为浮窗几何补对应测试（边界校验 / 尺寸下限），不能只有删除。）

    /// P0-1·5：判读结束 → 面板可见 的可测断言。门控纯函数：
    /// 圈选进行中（armed/capturing）绝不展开；disarm 后允许。
    #[test]
    fn panel_open_allowed_gates_on_disarm() {
        // armed 或 capturing 期间绝不允许展开
        assert!(!panel_open_allowed(true, false), "armed→禁止展开");
        assert!(!panel_open_allowed(false, true), "capturing→禁止展开");
        assert!(!panel_open_allowed(true, true), "armed+capturing→禁止展开");
        // disarm 之后允许展开（判读结束 → 面板可见）
        assert!(panel_open_allowed(false, false), "disarm 后→允许展开");
    }

 /// 三：可见性兜底纯函数 —— 保存坐标在屏幕外 → 校正到主显示器可见区；
    /// 坐标可见 → 不修正（位置保持手动，不误动）。
    #[test]
    fn visibility_correction_pulls_offscreen_ball_into_view() {
        const BALL: i32 = 56;
        const MARGIN: i32 = 24;
        // 单显示器 1920×1080 @ (0,0)
        let monitors: &[(i32, i32, i32, i32)] = &[(0, 0, 1920, 1080)];
        // 场景①：保存坐标在外接屏（已被拔掉）→ 屏幕外（10000, 10000）→ 校正回主屏右下角
        let r = ball_visibility_correction(10000, 10000, BALL, MARGIN, monitors);
        assert!(r.is_some(), "屏幕外坐标必须校正");
        let (cx, cy) = r.unwrap();
        assert!(cx >= 0 && cx + BALL <= 1920, "校正后 x 在可见区内");
        assert!(cy >= 0 && cy + BALL <= 1080, "校正后 y 在可见区内");
        assert_eq!((cx, cy), (1920 - BALL - MARGIN, 1080 - BALL - MARGIN), "拉回右下角留 24px");
        // 场景②：正常屏内坐标 → 完全不修正（位置手动）
        assert_eq!(
            ball_visibility_correction(800, 400, BALL, MARGIN, monitors),
            None,
            "可见坐标不得被挪动"
        );
        // 场景③：负坐标（左上越界）→ 校正
        assert!(ball_visibility_correction(-50, 100, BALL, MARGIN, monitors).is_some(), "负坐标越界需校正");
        // 场景④：双屏 —— 球在右屏可见区（右屏 1920@(1920,0)）→ 不修正（不被误认为屏幕外）
        let dual: &[(i32, i32, i32, i32)] = &[(0, 0, 1920, 1080), (1920, 0, 1920, 1080)];
        assert_eq!(
            ball_visibility_correction(2000, 300, BALL, MARGIN, dual),
            None,
            "右屏可见坐标不得被误校正"
        );
        // 场景⑤：双屏 —— 两屏之间的空洞区域（虚拟屏内部但不在任何显示器内）→ 校正
        // 构造：左屏 (0,0,100,100)，右屏 (300,0,100,100)，球在 (150,50) 的间隙 → 校正
        let gap: &[(i32, i32, i32, i32)] = &[(0, 0, 100, 100), (300, 0, 100, 100)];
        assert!(
            ball_visibility_correction(150, 50, BALL, MARGIN, gap).is_some(),
            "位于显示器间隙的坐标需校正"
        );
    }

    /// P0-A 回归守卫：传输层错误分片**绝不能被当作模型答案**。
    ///
    /// 复现改动前的缺陷路径：生产者对「连接失败 / HTTP 非 200」发
    /// `StringChunk { text: "连接失败：…", done: true, is_error: true }`；
    /// 旧消费逻辑 `if !chunk.text.is_empty() { full.push_str(text) }` 会把错误串收进 full，
    /// 随后 `ok = got_done && !full.trim().is_empty()` 判真 →
    /// 错误串被写成 `verdict_short="已懂"` 的答案并落库。
    #[test]
    fn stream_error_chunk_never_becomes_answer() {
        // ① 错误分片：不得计入正文
        let err = kmp_judge::StringChunk {
            text: "连接失败：error sending request for url (https://api.deepseek.com/...)".into(),
            done: true,
            source: None,
            is_error: true,
        };
        assert!(!chunk_counts_as_answer(&err), "错误分片不得计入答案正文");

        // ② 并排跑「旧逻辑」与「新逻辑」，证明修复确实翻转了判定
        let mut full_old = String::new();
        let mut full_new = String::new();
        if !err.text.is_empty() {
            full_old.push_str(&err.text); // 旧逻辑（等价复刻，仅用于对照）
        }
        if chunk_counts_as_answer(&err) {
            full_new.push_str(&err.text);
        }
        let ok_old = !full_old.trim().is_empty(); // 旧式：got_done 恒为 true
        let ok_new = stream_outcome_ok(true, true, &full_new);
        assert!(ok_old, "旧逻辑把错误串判成成功——这正是被修的缺陷（对照必须成立）");
        assert!(!ok_new, "新逻辑必须判失败：不写卡、不落库");
        assert!(full_new.is_empty(), "新逻辑的答案正文必须为空");

        // ③ 正常 token + done：仍须判成功（修复不得误杀正常路径）
        let tok = kmp_judge::StringChunk {
            text: "答案是 42。".into(),
            done: false,
            source: None,
            is_error: false,
        };
        let end = kmp_judge::StringChunk {
            text: String::new(),
            done: true,
            source: None,
            is_error: false,
        };
        let mut full = String::new();
        for c in [&tok, &end] {
            if chunk_counts_as_answer(c) {
                full.push_str(&c.text);
            }
        }
        assert_eq!(full, "答案是 42。");
        assert!(
            stream_outcome_ok(true, false, &full),
            "正常流式仍须判成功"
        );

        // ④ done 分片自身永不计入正文（防空 done 分片污染）
        assert!(!chunk_counts_as_answer(&end), "done 分片不得计入正文");

        // ⑤ 未收到 done → 失败（原有语义不得回归）
        assert!(
            !stream_outcome_ok(false, false, "半截答案"),
            "未收到 done 不得判成功"
        );

        // ⑥ 错误分片 + 同时有正常 token（部分输出后断流）→ 仍须判失败
        assert!(
            !stream_outcome_ok(true, true, "已经输出了半截"),
            "出现过错误分片即整体判失败"
        );
    }
}

// ─────────────────────────────────────────────────────────────
// 性能探针（台账 8.3 #19："需实测定位，不该凭读代码改"）
//
// 用一个**显式开关**的测试来量，而不是靠读代码估：
//   KMP_PERF_PROBE=1 KMP_APP_DATA=<临时目录> cargo test perf_probe_log -- --nocapture
// 默认不设该变量时**直接 SKIP** —— 免得探针污染 `cargo test` 的计数与耗时。
// ─────────────────────────────────────────────────────────────
#[cfg(test)]
mod perf_probes {
    use super::*;

    /// 被测对象：`log()` —— 台账 #19 第 6 项「log 每次开关文件」。
    /// 量的是"一行日志的真实代价"（含 `create_dir_all` + open/write/close）。
    #[test]
    fn perf_probe_log() {
        if std::env::var("KMP_PERF_PROBE").is_err() {
            println!("SKIP perf_probe_log（设 KMP_PERF_PROBE=1 才跑）");
            return;
        }
        const N: usize = 2000;
        let t0 = std::time::Instant::now();
        for i in 0..N {
            log(&format!("[perf-probe] line {}", i));
        }
        let dt = t0.elapsed();
        let us = dt.as_secs_f64() * 1e6 / N as f64;
        println!(
            "PERF  log(): {} 次 {:?} → 每次 {:.1} µs（写盘到 {}）",
            N, dt, us,
            get_log_path().display()
        );
    }
    /// 被测对象：`converge` / `writeback` 的**扫描次数**（台账 #19 第 ②③ 项）。
    ///
    /// 为什么用"计数"而不是"计时"：这两个的疑点是"**是不是扫了多遍**"，
    /// 而多遍目录 listing 的绝对耗时很小（几十 µs），计时噪音会盖过信号；
    /// **次数是确定量**，一量就定性。
    ///
    /// ⚠️ 必须**单独跑**（两个 selftest 都会 `set_var` 进程级环境变量）：
    ///   KMP_PERF_PROBE=1 cargo test perf_probe_scan -- --nocapture
    #[test]
    fn perf_probe_scan() {
        if std::env::var("KMP_PERF_PROBE").is_err() {
            println!("SKIP perf_probe_scan（设 KMP_PERF_PROBE=1 才跑）");
            return;
        }
        crate::converge::reset_read_cards_calls();
        let t0 = std::time::Instant::now();
        crate::converge::selftest();
        println!(
            "PERF  converge::selftest 用时 {:?}，其中 read_cards() 调用 **{}** 次",
            t0.elapsed(),
            crate::converge::read_cards_calls()
        );

        crate::writeback::reset_dir_scan_calls();
        let t1 = std::time::Instant::now();
        crate::writeback::selftest();
        println!(
            "PERF  writeback::selftest 用时 {:?}，其中目录 listing **{}** 次",
            t1.elapsed(),
            crate::writeback::dir_scan_calls()
        );
    }

    /// ★ 单次操作的扫描代价 —— 上面那条量的是"整个自检"（含多组场景），**不能代表一次操作**。
    /// 判读"要不要优化"必须看**一次操作**：一份报告扫几次、一次 writeback 扫几次。
    #[test]
    fn perf_probe_scan_single() {
        if std::env::var("KMP_PERF_PROBE").is_err() {
            println!("SKIP perf_probe_scan_single（设 KMP_PERF_PROBE=1 才跑）");
            return;
        }
        // ★ B11（2026-10-11）：本用例改写 5 个**进程级** vault 变量
        //   （`KMP_VAULT_ROOT`/`CARDS`/`INDEX`/`BACKUP_DIR`/`CONVERGE_OUT`），
        //   其中 `KMP_VAULT_ROOT` 是**跨文件共享**变量 —— `rebuild.rs` 与
        //   `study/explain.rs` 的用例也改它且都取全局租约，本用例原先无锁，
        //   是普查中**唯一**的真竞态点。取同一把租约后三者互斥。
        //   ⚠ 下方调用的 `converge::session_summary` / `writeback::run_writeback`
        //     体内均不取租约，故不会自锁（已核）。
        //   锁放在早返回**之后**：未设 `KMP_PERF_PROBE` 时本用例只打印 SKIP，
        //   不该去争锁。
        let _env = crate::vault_io::lease_test_env();
        // 临时 Vault（3 张卡）—— 只为量次数，不追求内容真实
        let tmp = std::env::temp_dir().join("kmp-perf-single");
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        let cards = vault.join("认知卡片");
        let idx = vault.join("_assets/_index");
        let bak = tmp.join("backup");
        for d in [&cards, &idx, &bak] {
            let _ = std::fs::create_dir_all(d);
        }
        for i in 0..3 {
            let _ = std::fs::write(
                cards.join(format!("card{i}.md")),
                "---
title: card
status: 了解中
last_review: \"2026-01-01\"
---
正文
",
            );
        }
        std::env::set_var("KMP_VAULT_ROOT", &vault);
        std::env::set_var("KMP_VAULT_CARDS", &cards);
        std::env::set_var("KMP_VAULT_INDEX", &idx);
        std::env::set_var("KMP_BACKUP_DIR", &bak);
        std::env::set_var("KMP_CONVERGE_OUT", tmp.join("out"));

        crate::converge::reset_read_cards_calls();
        let t0 = std::time::Instant::now();
        let _ = crate::converge::session_summary();
        println!(
            "PERF  单份报告 session_summary()：read_cards **{}** 次，用时 {:?}",
            crate::converge::read_cards_calls(),
            t0.elapsed()
        );

        crate::writeback::reset_dir_scan_calls();
        let t1 = std::time::Instant::now();
        let r = crate::writeback::run_writeback();
        println!(
            "PERF  单次 run_writeback()：目录 listing **{}** 次，用时 {:?}（结果 ok={}）",
            crate::writeback::dir_scan_calls(),
            t1.elapsed(),
            r.is_ok()
        );

        // ★ 分子/分母：把"合并 3 次 listing 能省多少"量成绝对时间。
        // 做法：对同一个 cards_dir 连做 3 次**纯 listing**（不解析、不写盘），
        // 它的耗时就是"最多能省掉 2/3"的上界 —— 若它相对 run_writeback 总耗时
        // 可忽略，则合并扫描是**低收益改动**（收益 < 风险）。
        let dir = std::path::PathBuf::from(std::env::var("KMP_VAULT_CARDS").unwrap());
        let t2 = std::time::Instant::now();
        let mut n = 0usize;
        for _ in 0..3 {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                n += entries.flatten().count();
            }
        }
        let listing3 = t2.elapsed();
        println!(
            "PERF  纯 listing ×3（同一目录、共 {} 个条目）：{:?} —— 这是「合并扫描」收益的上界",
            n, listing3
        );
        println!(
            "PERF  即全链路 {:?} 里，可被「合并 3→1」省掉的绝对量 ≤ {:?}（约 {:.1}%）",
            t1.elapsed(),
            listing3,
            listing3.as_secs_f64() / t1.elapsed().as_secs_f64() * 100.0
        );
    }

}
