// KMP 运行事件总线（P1-F，P0/P1 批次 1 · 可观测底座）
// 类比「飞机黑匣子」：每个关键动作写一条带时间戳/阶段/结果/耗时的流水，供设置页日志抽屉与失败分布查询。
// 双通道：SQLite runtime_event 表（Migration V4 建，持久）+ 内存环形缓冲（最近 200 条，UI 秒开不查库）。
// 纪律：detail 不得包含明文 api_key（调用方负责脱敏，本模块只透传）。

use std::collections::VecDeque;
use std::sync::RwLock;

use rusqlite::params;
use serde::Serialize;

use crate::db::global;

#[derive(Serialize, Clone)]
pub struct RuntimeEvt {
    pub id: i64,
    pub ts: i64, // epoch 毫秒
    pub stage: String,
    pub event_type: String,
    pub ok: bool,
    pub ms: i64,
    pub detail: String,
}

/// 内存环形缓冲（最近 RING_CAP 条；UI 打开秒显示，不必每次查库）。
const RING_CAP: usize = 200;
static RING: RwLock<VecDeque<RuntimeEvt>> = RwLock::new(VecDeque::new());

/// 记录一条运行事件。detail 需调用方已脱敏（不含明文 key）。
pub fn push(stage: &str, event_type: &str, ok: bool, ms: i64, detail: &str) {
    let ts = chrono::Local::now().timestamp_millis();
    let evt = RuntimeEvt {
        id: 0,
        ts,
        stage: stage.to_string(),
        event_type: event_type.to_string(),
        ok,
        ms,
        detail: detail.to_string(),
    };
    if let Some(db) = global() {
        let conn = db.conn.lock();
        let _ = conn.execute(
            "INSERT INTO runtime_event(ts, stage, event_type, ok, ms, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![ts, evt.stage, evt.event_type, evt.ok as i64, evt.ms, evt.detail],
        );
    }
    let mut ring = RING.write().unwrap_or_else(|p| p.into_inner());
    if ring.len() >= RING_CAP {
        ring.pop_front();
    }
    ring.push_back(evt);
}

/// 简单封装：失败事件 + 错误文本（detail 已脱敏后才可调用）。
pub fn fail(stage: &str, event_type: &str, ms: i64, err: &str) {
    push(stage, event_type, false, ms, err);
}

/// 计时封装：跑闭包并把结果（Ok/Err）记一条事件，返回原结果。
/// 用法：`evt::timed("ask", "ask_ok", || 重试引擎(...))` 无需手工打点成功/失败。
pub fn timed<T>(
    stage: &str,
    ty: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let t0 = std::time::Instant::now();
    let r = f();
    let ms = t0.elapsed().as_millis() as i64;
    match &r {
        Ok(_) => push(stage, ty, true, ms, ""),
        Err(e) => fail(stage, ty, ms, e),
    }
    r
}

/// 最近事件（设置页日志抽屉用；limit ∈ 1..=200）。
#[tauri::command]
pub fn events_recent(limit: i64) -> Vec<RuntimeEvt> {
    let limit = limit.clamp(1, 200) as usize;
    // 优先内存环形缓冲（启动早期 DB 未就绪时也有数据）
    let ring = RING.read().unwrap_or_else(|p| p.into_inner());
    if !ring.is_empty() {
        return ring.iter().rev().take(limit).cloned().collect();
    }
    let Some(db) = global() else { return vec![] };
    let conn = db.conn.lock();
    let mut stmt = match conn.prepare(
        "SELECT id, ts, stage, event_type, ok, ms, detail FROM runtime_event ORDER BY ts DESC, id DESC LIMIT ?1",
    ) {
        Ok(s) => s,
        Err(_) => return vec![],
    };
    let rows = stmt
        .query_map(params![limit as i64], |r| {
            let ok: bool = r.get::<_, i64>(4)? != 0;
            Ok(RuntimeEvt {
                id: r.get(0)?,
                ts: r.get(1)?,
                stage: r.get(2)?,
                event_type: r.get(3)?,
                ok,
                ms: r.get(5)?,
                detail: r.get(6)?,
            })
        })
        .ok()
        .map(|it| it.filter_map(|x| x.ok()).collect::<Vec<_>>())
        .unwrap_or_default();
    rows
}

/// 失败分布：按 (stage, event_type) 聚合失败次数（设置页日志抽屉配色块用）。
#[tauri::command]
pub fn events_group() -> Vec<(String, i64)> {
    let Some(db) = global() else { return vec![] };
    let conn = db.conn.lock();
    let mut stmt = match conn.prepare(
        "SELECT stage || ':' || event_type AS k, COUNT(*) FROM runtime_event WHERE ok=0 GROUP BY k ORDER BY COUNT(*) DESC LIMIT 20",
    ) {
        Ok(s) => s,
        Err(_) => return vec![],
    };
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok()
        .map(|it| it.filter_map(|x| x.ok()).collect::<Vec<_>>())
        .unwrap_or_default()
}

/// 导出事件（设置页一键导出日志）。
#[tauri::command]
pub fn events_export() -> Result<String, String> {
    let evts = events_recent(200);
    let lines: Vec<String> = evts
        .iter()
        .map(|e| {
            format!(
                "{} | {} | {} | {} | {}ms | {}",
                e.ts,
                e.ok,
                e.stage,
                e.event_type,
                e.ms,
                e.detail
            )
        })
        .collect();
    let p = crate::kmp_dirs::app_data_dir().join("events.log");
    let s = lines.join("\n");
    std::fs::write(&p, s).map_err(|e| format!("日志导出失败: {e}"))?;
    Ok(p.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 打点 → 环形缓冲可取；失败聚合只数 ok=0。
    /// 注意：RING 是进程级全局，并行测试可能混入其他用例事件 → 断言用 any（非下标）。
    #[test]
    fn push_and_read_roundtrip() {
        // 单测注册内存库为 global：push 落库 + events_group 可查（与 graph/conversation 测试同模式）
        let db = crate::db::open_in_memory().expect("内存库");
        crate::db::migrations::migrate(&db.conn.lock()).expect("迁移");
        crate::db::set_global(db);
        push("ask", "ask_start", true, 0, "round=1");
        push("ask", "ask_fail", false, 12, "网络中断");
        let evts = events_recent(10);
        assert!(!evts.is_empty(), "有事件");
        assert!(
            evts.iter().any(|e| e.event_type == "ask_fail" && !e.ok),
            "应能读到 ask_fail 失败事件"
        );
        let grp = events_group();
        assert!(
            grp.iter().any(|(k, n)| k == "ask:ask_fail" && *n >= 1),
            "失败聚合含 ask:ask_fail≥1"
        );
    }

    /// timed：Ok 与 Err 都留痕并把结果透传。
    #[test]
    fn timed_ok_and_err() {
        let ok = timed("t", "ok_ty", || Ok::<_, String>(42));
        assert_eq!(ok, Ok(42));
        let err = timed("t", "err_ty", || Err::<i32, _>("boom".to_string()));
        assert_eq!(err, Err("boom".to_string()));
        let evts = events_recent(10);
        assert!(evts.iter().any(|e| e.event_type == "err_ty" && !e.ok));
    }
}