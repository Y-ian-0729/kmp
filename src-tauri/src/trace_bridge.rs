//! 全局圈选 → 书页痕迹 · 后端这半边的**唯一职责：把两件事通知给界面**。
//!
//! 背景（2026-11-18 · B 步，master 拍板「先 A 后 B」「只认书」）：
//!   书页里原来那套「Ctrl+Shift+L 自己画一圈」已经在 A 步整条删掉了。现在用户在书页上
//!   按 Alt+1 圈一段话，走的仍然是**屏幕圈选**那条老路（截屏 → 判读 → 写卡），
//!   但界面需要在书页上「补画一圈形状一模一样的痕迹」，让他可以点它开卡、右键删它。
//!
//!   这条链需要两个时刻的通知：
//!     ① 圈选**刚松手**时就告诉界面几何形状（`points` / `bbox` / 滚动量）——
//!        晚一步就可能已经滚动或翻页，形状就对不上了；所以它比判读**早得多**。
//!     ② 卡片**写进库、拿到编号**时告诉界面编号（`code`）—— 这时痕迹才能绑上卡。
//!
//! ⚠ 本模块**不做任何判断、不碰任何数据**：只发事件。要不要落痕迹、落在哪一页、
//!   形状怎么换算，全在界面那一侧（`src/app/study/trace-link.ts`）。
//!   这样"拿不准就不落痕迹"这条纪律只有一个执行点，不会出现两边判断不一致。
//!
//! ⚠ 为什么带 `seq`：用户可能连着圈两下。两次圈选的 ① ② 是**交错**到达的
//!   （第一次还没判读完，第二次已经圈完了），没有序号就没法把"卡片"配对到
//!   "哪一次圈选"。序号由这里发，一次圈选一个，永不复用。
//!
//! ── 2026-11-18 第二轮修复（master 拍板「方案二」）────────────────────────
//!   真机事故：圈完书上什么都没有。根因是「这块像素上显示的是不是这本书」这个判断
//!   被放到**界面收到通知之后**才做，而判读浮窗在松手后 25 毫秒就弹出来抢走焦点
//!   （真机日志：45.998 通知 → 46.026 浮窗 VISIBLE）⇒ 凡是这样的圈选都被判
//!   「不是当前活动窗口」而静默丢掉。
//!
//!   修法：判定搬到**松手那一瞬**、由主程序自己问系统，结论随几何一起递过去
//!   （`TraceVerdict`）。界面那边不再问"现在谁在前台"，只用主程序送来的结论。
//!   同时：每次落/不落都通过 `trace_log` 写一行**档案日志**（生产构建也能看），
//!   这才是真机出问题时唯一看得见的东西。

use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager};

/// 圈选刚松手：几何形状已知，还不知道会出什么卡。
pub const EVT_CAPTURED: &str = "trace-lasso-captured";
/// 卡片已落库并拿到编号：可以绑了。
pub const EVT_CARD: &str = "trace-card-ready";
/// 这一次圈选没有出卡（落库失败/被取消）：界面把待定的那一条丢掉，别留个空痕迹。
pub const EVT_FAILED: &str = "trace-lasso-failed";

/// 松手那一刻对「这块像素上显示的是不是我们自己的书窗」的判定快照。
///
/// ⚠ 为什么这件事必须在 `capture.rs` 里、在**松手那一瞬**做完，而不是留给界面：
///   判读浮窗（`kmp-panel`）在松手后约 25 毫秒就 `set_focus()`。等界面跑起来再问
///   "现在谁在最前面"，答案已经是浮窗 —— 于是每一次正常的圈选都会被判成
///   「不是书」而丢掉。**判定必须发生在抢焦点之前。**
#[derive(Debug, Clone)]
pub struct TraceVerdict {
    /// 松手那一刻，系统说最前面的顶层窗口是不是我们自己的。
    pub app_foreground: bool,
    /// 圈内取样点数（计划里定的是 3～5 个）。
    pub samples: u32,
    /// 其中多少个点上，系统说"这一点的顶层窗口是我们自己的"。
    pub hits: u32,
    /// 第一个取不到结果的点（`None` = 全部取到了）。
    ///
    /// ⚠ 只要有**一个**点问不出结果，界面就必须整体按「不落」处理 ——
    ///   "宁缺勿歪"是 master 拍板的硬规则（歪的痕迹比没有更糟）。
    pub unknown: Option<(i32, i32)>,
    /// 取样点坐标，只为写日志时能说清"取的是哪几个点"。
    pub picks: Vec<(i32, i32)>,
}

impl TraceVerdict {
    /// 判定链用不了（拿不到本书窗口句柄之类）时的中性值：一切按"不落"处理。
    pub fn unavailable() -> Self {
        TraceVerdict {
            app_foreground: false,
            samples: 0,
            hits: 0,
            unknown: Some((-1, -1)),
            picks: Vec::new(),
        }
    }

    /// 一句人能读的摘要（写档案日志用）。
    pub fn summary(&self) -> String {
        format!(
            "书窗在前台={} 圈内取样={} 命中={} 取不到={:?}",
            yn(self.app_foreground),
            self.samples,
            self.hits,
            self.unknown
        )
    }
}

fn yn(b: bool) -> &'static str {
    if b {
        "是"
    } else {
        "否"
    }
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// 领一个新序号。从 `1` 开始（`0` 留给"没有序号"）。
pub fn next_seq() -> u64 {
    SEQ.fetch_add(1, Ordering::SeqCst) + 1
}

fn emit_to_app(app: &AppHandle, event: &str, payload: serde_json::Value) {
    // 只发给主窗（书页在那里）。发不到就算了：痕迹是锦上添花，
    // 绝不能因为它让圈选出卡这条主链失败（所以下面全是 `let _ =`）。
    if let Some(win) = app.get_webview_window("app") {
        let _ = win.emit(event, payload);
    }
}

/// ① 圈选松手：把几何原样递过去，**连同松手那一刻的判定结论**。
///
/// `points` / `bbox` 都是**物理像素 + 虚拟屏坐标**，而且 `points` 里已经减掉了
/// 圈选过程中的滚动量（见 `capture.rs` 的 `WM_MOUSEMOVE`）⇒ 它描述的是
/// **起笔那一刻**屏幕上那块内容的形状。界面拿它换算成页内比例坐标即可。
///
/// `scroll` 也一起递过去：非零就说明用户圈选中途滚过，
/// 界面据此**放弃**落痕迹（偏移的痕迹比没有更糟，见施工计划的硬规则）。
pub fn emit_captured(
    app: &AppHandle,
    seq: u64,
    points: &[(i32, i32)],
    bbox: (i32, i32, i32, i32),
    scroll: (i64, i64),
    image_path: &str,
    verdict: &TraceVerdict,
) {
    let pts: Vec<[i32; 2]> = points.iter().map(|(x, y)| [*x, *y]).collect();
    let picks: Vec<[i32; 2]> = verdict.picks.iter().map(|(x, y)| [*x, *y]).collect();
    emit_to_app(
        app,
        EVT_CAPTURED,
        json!({
            "seq": seq,
            "points": pts,
            "x": bbox.0,
            "y": bbox.1,
            "w": bbox.2,
            "h": bbox.3,
            "scrollX": scroll.0,
            "scrollY": scroll.1,
            "imagePath": image_path,
            "verdict": {
                "appForeground": verdict.app_foreground,
                "samples": verdict.samples,
                "hits": verdict.hits,
                "unknown": verdict.unknown.map(|(x, y)| json!([x, y])),
                "picks": picks,
            },
        }),
    );
}

/// ② 卡已落库：把编号递给界面。
///
/// `is_new = false` 表示这次圈中了一块**以前圈过的区域**，后端直接复用了旧卡
/// （见 `context::PersistedCard` 的注释）⇒ 界面照样可以把痕迹绑上去，
/// 因为"这条痕迹点开就是那张卡"这件事依然成立。
pub fn emit_card(app: &AppHandle, seq: u64, code: &str, title: &str, is_new: bool) {
    // 这一行日志是**必需的**：2026-11-18 那次真机事故里，正是因为没有它，
    // 无法判断"② 到底发没发"，只能围着前端猜。
    crate::log(&format!(
        "[TRACE] 已通知绑卡：seq={} code={} isNew={} title={}",
        seq,
        if code.is_empty() { "（空）" } else { code },
        is_new,
        title
    ));
    emit_to_app(
        app,
        EVT_CARD,
        json!({
            "seq": seq,
            "code": code,
            "title": title,
            "isNew": is_new,
        }),
    );
}

/// ③ 这一次没出卡：界面把待定的痕迹丢掉。
pub fn emit_failed(app: &AppHandle, seq: u64, why: &str) {
    crate::log(&format!("[TRACE] 已通知失败：seq={} 原因={}", seq, why));
    emit_to_app(app, EVT_FAILED, json!({ "seq": seq, "why": why }));
}

/// 界面往**档案日志**里写一行。
///
/// ⚠ 为什么需要这条命令：前端自己的 `log()` 只在开发构建里输出
///   （`src/app/log.ts`：`if (import.meta.env.DEV)`）⇒ 用户那份程序里
///   "为什么没落痕迹"一个字都留不下，真机出问题只能靠猜。
///   这条命令把界面侧的决定写进同一个 `kmp-<日期>.log`，事后可查。
///
/// ⚠ 不复用 `phase0_log`：那条通道带 `[PHASE0][frontend]` 前缀、语义是自检打点，
///   混进去会让自检日志失真。
#[tauri::command]
pub fn trace_log(line: String) -> Result<(), String> {
    crate::log(&format!("[TRACE][ui] {}", line));
    Ok(())
}
