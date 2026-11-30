// KMP 对话持久化（阶段 H，拍板 #5/#8/#9）
// conversation_session / conversation_msg 两表由 Migration V3 建成。
// 语义：一次「圈选 → 判读 → 追问链」= 一个会话（root_knowledge_id = 判读主卡）。
// 拍板 #8「对话即知识卡」：AI 回答自动落库为 knowledge 子卡（panel_ask 既有链路），
//   conversation_msg.ref_knowledge_id 是展示锚点（内容真相源在 knowledge 表，不复制正文）。
// 拍板 #9「衔接块」：延伸建议存 conversation_msg.suggestions（JSON，阶段 G 填充，此处预留存储与读取）。
// 拍板 #5「本地无限保留」：不裁剪历史。

use crate::db::{global, Db};
use rusqlite::params;
use serde::Serialize;

/// 会话归属窗口：距上次消息 ≤ 24h 复用同一会话，超时开新会话（新会话 = 新的问题链）。
const SESSION_WINDOW_SECS: i64 = 24 * 60 * 60;

/// 单条消息（对话回放骨架；回答内容由前端经 ref_knowledge_id 读 knowledge 卡展示）。
#[derive(Serialize, Clone)]
pub struct MsgRow {
    /// `user`（用户追问）/ `assistant`（AI 回答）/
    /// `selection`（首轮圈选：真读到选中文本）/
    /// `selection_ctx`（首轮圈选：未读到，用的是含前后文的最大可用文本）。
    ///
    /// ⚠ 前置项 #0（A，2026-09-22）：后两个是**判读首轮**的「圈选」标注，
    /// **不是用户说的话** —— 前端不得把它们渲染成 `Q · ` 用户气泡。
    /// 判据来自 `kmp_judge::JudgeInput::used_surrounding`。
    pub role: String,
    pub content: String,
    pub ref_knowledge_id: Option<i64>,
    /// **结构化附件**（拍板 #9 的「衔接块」扩展）。
    ///
    /// 指令九十九批2：由「延伸建议数组」升级为**对象**：
    /// `{"followups":[…],"index":[…],"quote":"…"}` —— 使首轮判读与追问共用同一份数据面。
    /// 三个键都可缺省；无任何附件时为空串。
    /// ⚠ 兼容：历史行是**字符串数组**（只有 followups），前端必须两种形状都吃。
    pub suggestions: String,
    pub created_at: i64,
}

/// 会话摘要（Dashboard 记忆库对话流 / 面板恢复最近会话用）。
#[derive(Serialize)]
pub struct SessionSummary {
    pub session_id: i64,
    pub root_knowledge_id: i64,
    pub root_title: String,
    pub last_msg_at: i64,
    pub msg_count: i64,
    pub last_content: String,
}

fn now() -> i64 {
    chrono::Local::now().timestamp()
}

/// 沿 parent_id 上溯到链根（判读主卡；无父即自身）。
/// 追问链的会话归属与卡片挂载都以链根为准（审查 P1-1：避免多轮追问分裂出多个会话、层级不平坦）。
pub fn root_knowledge_id(db: &Db, id: i64) -> i64 {
    let mut cur = id;
    let conn = db.conn.lock();
    loop {
        let parent: Option<Option<i64>> = conn
            .query_row("SELECT parent_id FROM knowledge WHERE id=?1", params![cur], |r| r.get(0))
            .ok();
        match parent {
            Some(Some(par)) => cur = par,
            _ => return cur,
        }
    }
}

/// 标记知识卡 kind（问题卡 'question' / 回答卡 'answer'，喂问题树镜对称）。
pub fn mark_kind(db: &Db, id: i64, kind: &str) -> Result<(), String> {
    let conn = db.conn.lock();
    conn.execute(
        "UPDATE knowledge SET kind_tags=?1, updated_at=?2 WHERE id=?3",
        params![kind, now() * 1000, id],
    )
    .map_err(|e| format!("kind 标记失败: {e}"))?;
    Ok(())
}

/// 归属会话：root 下存在 24h 窗口内的最近会话则复用，否则新建。
pub fn find_or_create_session(db: &Db, root_knowledge_id: i64) -> Result<i64, String> {
    let conn = db.conn.lock();
    let win_start = now() - SESSION_WINDOW_SECS;
    if let Ok(id) = conn.query_row(
        "SELECT id FROM conversation_session
         WHERE root_knowledge_id=?1 AND last_msg_at >= ?2
         ORDER BY last_msg_at DESC LIMIT 1",
        params![root_knowledge_id, win_start],
        |r| r.get(0),
    ) {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO conversation_session(root_knowledge_id, started_at, last_msg_at) VALUES (?1, ?2, ?2)",
        params![root_knowledge_id, now()],
    )
    .map_err(|e| format!("会话创建失败: {e}"))?;
    Ok(conn.last_insert_rowid())
}

/// 追加消息并刷新会话时间。suggestions 为衔接块 JSON 文本（拍板 #9；空串=无）。
pub fn append_msg(
    db: &Db,
    session_id: i64,
    role: &str,
    content: &str,
    ref_knowledge_id: Option<i64>,
    suggestions: &str,
) -> Result<(), String> {
    let conn = db.conn.lock();
    let ts = now();
    conn.execute(
        "INSERT INTO conversation_msg(session_id, role, content, ref_knowledge_id, suggestions, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![session_id, role, content, ref_knowledge_id, suggestions, ts],
    )
    .map_err(|e| format!("消息写入失败: {e}"))?;
    conn.execute(
        "UPDATE conversation_session SET last_msg_at=?1 WHERE id=?2",
        params![ts, session_id],
    )
    .map_err(|e| format!("会话时间更新失败: {e}"))?;
    Ok(())
}

/// 最终方案 A-10（P0-8）：`append_msg` 的**统一调用点** —— 把 `let _ =` 的静默吞掉
/// 换成「失败必留痕」（日志 + 上层 emit 由调用方决定）。
///
/// **为什么不做全或无（否决基线的 `append_pair`）**：
/// ① 两条都失败比写一条更糟；
/// ② `selection` 是**唯一不可重建**的产物（含 bbox / 截图），而 `assistant` 可由
/// `ref_knowledge_id` 指向的卡片正文重建 ⇒ 丢后者可恢复、丢前者不可恢复；
/// ③ 追问路径的两条**不在同一作用域**（`rt.spawn` 前后，中间夹着 `insert_knowledge`）
/// ⇒ 在那引入原子写会逼出一次结构重写，风险远大于收益；
/// ④ 「会话只剩 1 条」（实机 S2）的根因是**按设计没写**（`ev_text` 为空时那条
/// 走 `if let Some(...)` 的 else，根本不发 INSERT），不是「被静默吞掉」
/// ⇒ 全或无解决的是一个**未证实**的问题。
///
/// ⚠ 本函数**不改 `append_msg` 的实现**，也不引入新的锁嵌套
/// （`append_msg` 内部取 `db.conn.lock()`，`parking_lot` **不可重入**：持锁期间
/// 再调它会直接挂死且不报错）。
pub fn append_msg_logged(
    db: &Db,
    session_id: i64,
    role: &str,
    content: &str,
    ref_knowledge_id: Option<i64>,
    suggestions: &str,
) {
    if let Err(e) = append_msg(db, session_id, role, content, ref_knowledge_id, suggestions) {
        crate::log(&format!(
            "[CONV] append_msg 失败（不中断链路）role={role} sid={session_id}: {e}"
        ));
    }
}

/// 创建轻量问题卡（拍板 #8：用户追问问题自动成卡，喂问题树镜）。
/// 挂到链根（parent 上溯）下，kind_tags='question'，正文留空。
pub fn create_question_card(db: &Db, parent: i64, title: &str) -> Result<i64, String> {
    let meta = crate::knowledge::KnowledgeMeta {
        title: title.trim().to_string(),
        summary: String::new(),
        body_md: String::new(),
    };
    let kid = crate::knowledge::insert_knowledge(db, "panel:followup", Some(parent), &meta)?;
    mark_kind(db, kid, "question")?;
    Ok(kid)
}

/// 取 root 最近会话的全部消息（ai history 回放；回答展示由前端读 ref 卡）。
#[tauri::command]
pub fn conversation_history(root_id: i64) -> Result<Vec<MsgRow>, String> {
    let db = global().ok_or("数据库未初始化")?;
    let conn = db.conn.lock();
    let sid: Option<i64> = conn
        .query_row(
            "SELECT id FROM conversation_session WHERE root_knowledge_id=?1 ORDER BY last_msg_at DESC LIMIT 1",
            params![root_id],
            |r| r.get(0),
        )
        .ok();
    let Some(sid) = sid else {
        return Ok(vec![]);
    };
    let mut stmt = conn
        .prepare(
            "SELECT role, content, ref_knowledge_id, suggestions, created_at
             FROM conversation_msg WHERE session_id=?1
             ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| format!("历史查询失败: {e}"))?;
    let rows = stmt
        .query_map(params![sid], |r| {
            Ok(MsgRow {
                role: r.get(0)?,
                content: r.get(1)?,
                ref_knowledge_id: r.get(2)?,
                suggestions: r.get(3)?,
                created_at: r.get(4)?,
            })
        })
        .map_err(|e| format!("历史读取失败: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("历史遍历失败: {e}"))?;
    Ok(rows)
}

/// 最近会话列表（Dashboard 记忆库对话流 / 面板重开恢复）。仅新体系卡（baseline 过滤）。
#[tauri::command]
pub fn conversation_recent(limit: i64) -> Result<Vec<SessionSummary>, String> {
    let db = global().ok_or("数据库未初始化")?;
    let conn = db.conn.lock();
    let baseline = crate::knowledge::baseline_id(&conn);
    let limit = limit.clamp(1, 50);
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.root_knowledge_id, COALESCE(NULLIF(k.title, ''), '（未命名）'), s.last_msg_at,
                    (SELECT COUNT(*) FROM conversation_msg m WHERE m.session_id = s.id),
                    (SELECT content FROM conversation_msg m WHERE m.session_id = s.id
                     ORDER BY m.created_at DESC, m.id DESC LIMIT 1)
             FROM conversation_session s
             JOIN knowledge k ON k.id = s.root_knowledge_id
             WHERE k.id > ?1
             ORDER BY s.last_msg_at DESC
             LIMIT ?2",
        )
        .map_err(|e| format!("会话列表查询失败: {e}"))?;
    let rows = stmt
        .query_map(params![baseline, limit], |r| {
            Ok(SessionSummary {
                session_id: r.get(0)?,
                root_knowledge_id: r.get(1)?,
                root_title: r.get(2)?,
                last_msg_at: r.get(3)?,
                msg_count: r.get(4)?,
                last_content: r.get(5).unwrap_or_default(),
            })
        })
        .map_err(|e| format!("会话列表读取失败: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("会话列表遍历失败: {e}"))?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{migrations::migrate, open_in_memory};
    use crate::knowledge::{insert_knowledge, KnowledgeMeta};

    fn seed() -> Db {
        let db = open_in_memory().expect("内存库");
        migrate(&db.conn.lock()).expect("迁移");
        let meta = KnowledgeMeta { title: "根卡".into(), summary: "s".into(), body_md: "b".into() };
        let _root = insert_knowledge(&db, "conv-test", None, &meta).expect("根卡");
        db
    }

    /// 会话归属：24h 内复用同一会话；消息按序回读。
    #[test]
    fn session_reuse_and_history_roundtrip() {
        let db = seed();
        let root: i64 = db
            .conn
            .lock()
            .query_row("SELECT id FROM knowledge LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let s1 = find_or_create_session(&db, root).expect("首次会话");
        let s2 = find_or_create_session(&db, root).expect("复用会话");
        assert_eq!(s1, s2, "24h 窗口内应复用同一会话");
        append_msg(&db, s1, "user", "什么是所有权？", None, "").expect("user 消息");
        // 问题卡（拍板 #8：追问问题自动成卡，kind_tags='question'）
        let qk = create_question_card(&db, root, "什么是所有权？").expect("问题卡");
        let conn = db.conn.lock();
        let tags: String = conn
            .query_row("SELECT kind_tags FROM knowledge WHERE id=?1", params![qk], |r| r.get(0))
            .unwrap();
        assert_eq!(tags, "question", "问题卡应打 question 标签");
        drop(conn);
        append_msg(&db, s1, "assistant", "Rust 中每个值有唯一所有者……", Some(root), r#"["要不要继续了解一下借用？"]"#).expect("回答消息");
        // 直接查库验证消息落库与顺序
        let conn2 = db.conn.lock();
        let n: i64 = conn2
            .query_row("SELECT COUNT(*) FROM conversation_msg", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2, "应 2 条消息（user + assistant）");
        let (role0, role1): (String, String) = (
            conn2.query_row("SELECT role FROM conversation_msg ORDER BY id LIMIT 1", [], |r| r.get(0)).unwrap(),
            conn2.query_row("SELECT role FROM conversation_msg ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap(),
        );
        assert_eq!(role0, "user");
        assert_eq!(role1, "assistant");
        // 前置项 #0（A）追加：判读首轮的「圈选」不走 user 角色（前端据此两路渲染）。
        // ⚠ 必须先放开锁 —— `append_msg` 内部要再取同一把 conn 锁（不可重入）。
        drop(conn2);
        append_msg(&db, s1, "selection", "被圈选的那段原文", None, "").expect("选择消息");
        append_msg(&db, s1, "selection_ctx", "含前后文的一段可用文本", None, "").expect("回退选择消息");
        let conn3 = db.conn.lock();
        let r_sel: String = conn3
            .query_row("SELECT role FROM conversation_msg WHERE content='被圈选的那段原文'", [], |r| r.get(0))
            .unwrap();
        let r_ctx: String = conn3
            .query_row("SELECT role FROM conversation_msg WHERE content='含前后文的一段可用文本'", [], |r| r.get(0))
            .unwrap();
        drop(conn3);
        assert_eq!(r_sel, "selection", "真选中应落 selection");
        assert_eq!(r_ctx, "selection_ctx", "回退档应落 selection_ctx");
    }

    /// 会话归属：超过 24h 窗口开新会话。
    #[test]
    fn session_new_after_window() {
        let db = seed();
        let root: i64 = db
            .conn
            .lock()
            .query_row("SELECT id FROM knowledge LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let s1 = find_or_create_session(&db, root).expect("s1");
        // 把时间拨回 25h 前（直接 UPDATE last_msg_at）
        db.conn
            .lock()
            .execute(
                "UPDATE conversation_session SET last_msg_at = ?1 WHERE id = ?2",
                params![now() - 25 * 3600, s1],
            )
            .unwrap();
        let s2 = find_or_create_session(&db, root).expect("s2 应新开");
        assert_ne!(s1, s2, "超 24h 应新建会话");
    }
}