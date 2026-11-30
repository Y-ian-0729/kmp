//! KMP 学习区 · 「制作智能学习文档」的任务状态（批 J1）
//!
//! ── 这个模块存在的理由：任务的寿命比页面长 ──────────────────────────────
//! 需求原话：加工要「在应用运行期间一直进行，即使用户使用其他功能或切换后台」。
//! 而进度要显示在**学习区列表页的卡片**上 —— 用户此刻可能已经离开阅读页、
//! 甚至离开学习区。
//! ⇒ 进度状态**不能存在前端组件里**（组件一卸载就没了），必须存在后端：
//!   前端任何页面都能通过 `study_job_status` 读到同一份。
//!
//! ── 为什么状态放内存而不是落库 ──────────────────────────────────────────
//! 「应用运行期间」是需求给的边界（master 已拍 Q2：关应用则停、靠逐页缓存续跑）。
//! 落库会引入"上一次运行留下的 running 状态"这种需要额外清理的中间态。
//! ⇒ 内存 + 进程启动即为空 ⇒ 每次启动任务状态自洽。
//! ⚠ 但**完成的页是落盘的**（`ocr::cache`），所以"关掉重开再点一次"会**跳过已完成的页** ——
//!   这就是"靠缓存续跑"的实现，不是靠任务状态续跑。
//!
//! ── 单分量进度：文字（页数）（批 1b）────────────────────────────────────
//! 批4~批 J 时代这里有三个分量（文字 / 公式 / 图片），分母是三者之和。
//! **批 1a** 删掉预转、**批 1b** 删掉锚点/点读链之后，公式与图片两个视觉分量
//! 都没有生产者了 ⇒ 只剩「已做完的页数 / 总页数」一个分量。
//! ⚠ 因此本模块**不再**需要"未接线的分量必须 total=0（不进分母）"那套约束 ——
//!   那个约束是为多分量准备的，分量只剩一个时它自然消失。
//!   保留这条注释是为了让下一个改这里的人知道：**分母为什么变简单了**。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// 「转换程度」。三档的差异原先由 `coverage::Policy` 承担（O6-1/O6-2）。
///
/// ⚠ 批 1b：`coverage`（锚点/切分链）已删 ⇒ 三档在**后端**暂时不再有行为差异。
///   档位本身仍在（`study_job_start` 收它、前端制作面板仍给三档），
///   面板的整体收缩是**步骤 2** 的事（见重构计划），本步只把死掉的那条映射删掉。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Degree {
    /// 只做文字：OCR + 文本层
    Fast,
    /// 文字 + （原）精抽层 —— 默认
    Standard,
    /// （原）再加公式/图的视觉通道
    Thorough,
}

impl Degree {
    pub fn parse(s: &str) -> Degree {
        match s.trim() {
            "fast" => Degree::Fast,
            "thorough" => Degree::Thorough,
            _ => Degree::Standard,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Degree::Fast => "fast",
            Degree::Standard => "standard",
            Degree::Thorough => "thorough",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobPhase {
    Running,
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct JobState {
    pub doc_id: String,
    pub degree: Degree,
    /// 页区间（1-based，闭区间）
    pub from: u32,
    pub to: u32,
    pub phase: JobPhase,
    /// 单分量进度（批 1b）：已做完的页 / 总页数。
    pub text_done: u32,
    pub text_total: u32,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

impl JobState {
    /// 总进度（0..=1）。
    ///
    /// 返回 `None` = 还没有总量（任务刚起）—— **不返回 0.0**：
    /// `0.0` 会让进度条显示"卡在 0%"，而 `None` 才能让前端显示"准备中"。
    pub fn overall(&self) -> Option<f32> {
        if self.text_total == 0 {
            return None;
        }
        Some((self.text_done as f32 / self.text_total as f32).clamp(0.0, 1.0))
    }

    /// 是否"占用文档"（此期间不许打开）。只有 `Running` 占用。
    pub fn blocks_open(&self) -> bool {
        self.phase == JobPhase::Running
    }

    /// 是否已完成（含取消/失败）—— 用于卡片上区分"没做过"与"做过"。
    pub fn is_finished(&self) -> bool {
        self.phase != JobPhase::Running
    }
}

fn jobs() -> &'static Mutex<HashMap<String, JobState>> {
    static J: OnceLock<Mutex<HashMap<String, JobState>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 是否已有**正在运行**的同文档任务（防重复启动）。
pub fn running_for(doc_id: &str) -> Option<JobState> {
    jobs()
        .lock()
        .ok()
        .and_then(|g| g.get(doc_id).filter(|j| j.phase == JobPhase::Running).cloned())
}

pub fn get(doc_id: &str) -> Option<JobState> {
    jobs().lock().ok().and_then(|g| g.get(doc_id).cloned())
}

/// 启动一个任务。**已存在运行中的同文档任务 ⇒ 返回 Err**（不静默替换）。
pub fn start(doc_id: &str, degree: Degree, from: u32, to: u32) -> Result<JobState, String> {
    if from == 0 || to < from {
        return Err(format!("页区间非法：from={from} to={to}（须 1 ≤ from ≤ to）"));
    }
    if let Some(j) = running_for(doc_id) {
        return Err(format!(
            "该文档已有任务在跑（{}–{} 页，{}），先取消再启动",
            j.from, j.to, j.degree.as_str()
        ));
    }
    let st = JobState {
        doc_id: doc_id.to_string(),
        degree,
        from,
        to,
        phase: JobPhase::Running,
        text_done: 0,
        // 文字分量的总量 = 页区间大小（**已知**，所以进度条一开始就是确定态）
        text_total: to - from + 1,
        error: None,
        started_at: now_ms(),
        finished_at: None,
    };
    jobs().lock().map_err(|_| "任务表锁中毒")?.insert(doc_id.to_string(), st.clone());
    Ok(st)
}

/// 更新进度。**已结束的任务拒绝更新**（否则"完成后进度还在涨"，没人看得出状态坏了）。
pub fn update(doc_id: &str, text_done: u32) -> Result<Option<JobState>, String> {
    let mut g = jobs().lock().map_err(|_| "任务表锁中毒")?;
    let Some(j) = g.get_mut(doc_id) else {
        return Ok(None);
    };
    if j.phase != JobPhase::Running {
        return Ok(Some(j.clone()));
    }
    j.text_done = text_done.min(j.text_total);
    Ok(Some(j.clone()))
}

/// 收尾（成功 / 取消 / 失败）。`error` 非空 ⇒ `Failed`；否则按当前阶段收成 `Done`。
pub fn finish(doc_id: &str, cancelled: bool, error: Option<String>) -> Result<Option<JobState>, String> {
    let mut g = jobs().lock().map_err(|_| "任务表锁中毒")?;
    let Some(j) = g.get_mut(doc_id) else {
        return Ok(None);
    };
    if j.phase != JobPhase::Running {
        return Ok(Some(j.clone()));
    }
    j.phase = if cancelled {
        JobPhase::Cancelled
    } else if error.is_some() {
        JobPhase::Failed
    } else {
        JobPhase::Done
    };
    j.error = error;
    j.finished_at = Some(now_ms());
    if j.phase == JobPhase::Done {
        // 完成时把文字分量拉满：**进度条不许停在 98%** 然后消失
        j.text_done = j.text_total;
    }
    Ok(Some(j.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(doc: &str) -> String {
        format!("{doc}#{}", now_ms())
    }

    /// 总进度**不许倒退**：单调递增是"总进度"这个词的最低要求。
    #[test]
    fn overall_is_monotonic() {
        let d = fresh("mono");
        start(&d, Degree::Standard, 1, 10).unwrap();
        let mut last = 0f32;
        for k in 0..=10 {
            let st = update(&d, k).unwrap().unwrap();
            let o = st.overall().unwrap();
            assert!(o >= last, "进度倒退了：{last} → {o}（第 {k} 页）");
            last = o;
        }
        assert!((last - 1.0).abs() < 1e-6);
    }

    /// 没有总量时返回 `None`（"准备中"），**不是** 0.0（"卡在 0%"）。
    #[test]
    fn no_total_means_unknown_not_zero() {
        let mut st = JobState {
            doc_id: "x".into(),
            degree: Degree::Fast,
            from: 1,
            to: 1,
            phase: JobPhase::Running,
            text_done: 0,
            text_total: 0,
            error: None,
            started_at: 0,
            finished_at: None,
        };
        assert!(st.overall().is_none());
        st.text_total = 1;
        assert!(st.overall().is_some());
    }

    /// 运行中占用文档；结束后立刻放行。
    #[test]
    fn blocks_open_only_while_running() {
        let d = fresh("block");
        let st = start(&d, Degree::Fast, 1, 3).unwrap();
        assert!(st.blocks_open() && !st.is_finished());
        let st = finish(&d, false, None).unwrap().unwrap();
        assert!(!st.blocks_open() && st.is_finished());
        assert_eq!(st.text_done, st.text_total, "完成时文字分量必须拉满");
    }

    /// 重复启动必须**报错**而不是静默替换（否则前一个任务的进度会凭空消失）。
    #[test]
    fn second_start_is_rejected_while_running() {
        let d = fresh("restart");
        start(&d, Degree::Fast, 1, 3).unwrap();
        let e = start(&d, Degree::Fast, 1, 3).unwrap_err();
        assert!(e.contains("已有任务在跑"), "报错信息要能说清原因：{e}");
        finish(&d, true, None).unwrap();
        // 取消后可以再启动
        assert!(start(&d, Degree::Fast, 1, 3).is_ok());
    }

    /// 已结束的任务**拒绝再涨**（否则"完成后进度还在动"说明状态机坏了）。
    #[test]
    fn finished_job_ignores_updates() {
        let d = fresh("frozen");
        start(&d, Degree::Fast, 1, 5).unwrap();
        finish(&d, false, None).unwrap();
        let st = update(&d, 1).unwrap().unwrap();
        assert_eq!(st.text_done, 5, "结束后 text_done 不该被改回 1");
    }
}
