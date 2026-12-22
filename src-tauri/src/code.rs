// KMP V2 编号生成器（T01 · T01 补丁）
// 格式：PATH(4hex) + ANSWER(4hex) + LEVEL(2hex)×n，长度 8+2n，级数不限。
// PATH 全局从 0000 递增（meta.next_path_no）；ANSWER 每个 path 独立从 0000 递增（path.answer_seq）；
// LEVEL 同层从 01 递增。
// 🔴 编号分配必须「单事务内 UPDATE path SET answer_seq=answer_seq+1 再读回」，禁止先读后写。
// 🔴 P0 修复：同层序号取回必须用【定长 2 位 hex 字符串比较】（字典序=数值序），
//    禁止在 SQL 里做 CAST(x AS INTEGER) 十六进制→数值（SQLite 只做十进制前缀解析，'0a'→0）。
// 解析：由长度反推层级 n = (len - 8) / 2。

use crate::db::{with_tx, Db};
use rusqlite::{params, OptionalExtension, Transaction};

/// 编号错误。
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CodeError {
    #[error("编号长度非法: {0}（须为 8+2n 偶数长度）")]
    BadLength(String),
    #[error("非十六进制字符: {0}")]
    BadHex(String),
    #[error("序号溢出：该层追问/该 path 顶层回答数已达上限")]
    Overflow,
    #[error("存储错误: {0}")]
    Db(String),
}

impl From<rusqlite::Error> for CodeError {
    fn from(e: rusqlite::Error) -> Self {
        CodeError::Db(e.to_string())
    }
}

/// 序号上限（ANSWER 4hex 上限 0xFFFF）。
const ANSWER_MAX: i64 = 0xFFFF;

/// 编号结构：path / answer / 层级序列（levels[0] 为一级追问序号…）/
/// path_id（P1：顶层=登记/复用的 path 行 id；追问=继承父节点的 path_id，T04 落库必需）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeId {
    pub path: u16,
    pub answer: u16,
    pub levels: Vec<u8>,
    pub path_id: i64,
}

impl CodeId {
    /// 构造（path_id 由分配路径填充；parse 时置 0——纯解析不关心归属）。
    pub fn new(path: u16, answer: u16, levels: Vec<u8>, path_id: i64) -> Self {
        Self { path, answer, levels, path_id }
    }

    pub fn to_code(&self) -> String {
        let mut s = format!("{:04x}{:04x}", self.path, self.answer);
        for l in &self.levels {
            s.push_str(&format!("{:02x}", l));
        }
        s
    }

    /// 解析：由长度反推层级 n=(len-8)/2。path_id 置 0（解析不携带归属信息）。
    pub fn parse(code: &str) -> Result<CodeId, CodeError> {
        let c = code.trim().to_lowercase();
        if c.len() < 8 || c.len() % 2 != 0 {
            return Err(CodeError::BadLength(code.to_string()));
        }
        if !c.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(CodeError::BadHex(code.to_string()));
        }
        let path = u16::from_str_radix(&c[0..4], 16).map_err(|_| CodeError::Overflow)?;
        let answer = u16::from_str_radix(&c[4..8], 16).map_err(|_| CodeError::Overflow)?;
        let mut levels = Vec::new();
        let mut i = 8;
        while i < c.len() {
            levels.push(u8::from_str_radix(&c[i..i + 2], 16).map_err(|_| CodeError::Overflow)?);
            i += 2;
        }
        Ok(CodeId::new(path, answer, levels, 0))
    }
}

/// 分配编号（含 path_id）：
/// - parent=None：登记 path（首次分配 path_no + 独立 answer_seq），path_id=新登记/复用的 path 行 id；
/// - parent=Some(pid)：子 code = 父 code + 同层序号（01 起），path_id=继承父节点的 path_id。
/// 全程单事务：path 登记/answer_seq+1/父层 seq 计算均在同一事务内。
pub fn alloc_code(db: &Db, path_key: &str, parent: Option<i64>) -> Result<CodeId, CodeError> {
    with_tx(db, |tx| match parent {
        None => alloc_top(tx, path_key),
        Some(pid) => alloc_child(tx, pid),
    })
}

/// 顶层分配：UPSERT path → 事务内 UPDATE answer_seq=answer_seq+1 再读回。
fn alloc_top(tx: &Transaction, path_key: &str) -> Result<CodeId, CodeError> {
    // ① path 登记（INSERT OR IGNORE）+ path_no 分配
    tx.execute(
        "INSERT OR IGNORE INTO path(path_no, path_key) VALUES ('', ?1)",
        params![path_key],
    )?;
 // 附带修正①：登记后读取失败返回 Err，不再 expect panic
    let row: Option<(i64, String)> = tx
        .query_row(
            "SELECT id, path_no FROM path WHERE path_key=?1",
            params![path_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (path_id, path_no) =
        row.ok_or_else(|| CodeError::Db("path 登记后读取失败".to_string()))?;
    // 新 path：path_no 为空占位 → 分配 next_path_no 并递增 meta
    let path_no = if path_no.is_empty() {
        let next: i64 = tx.query_row(
            "SELECT CAST(value AS INTEGER) FROM meta WHERE key='next_path_no'",
            [],
            |r| r.get(0),
        )?;
        if next > 0xFFFF {
            return Err(CodeError::Overflow); // path 序号耗尽
        }
        let no = format!("{:04x}", next);
        tx.execute(
            "UPDATE path SET path_no=?1 WHERE id=?2",
            params![no, path_id],
        )?;
        tx.execute(
            "UPDATE meta SET value=?1 WHERE key='next_path_no'",
            params![(next + 1).to_string()],
        )?;
        no
    } else {
        path_no
    };
    loop {
        // ② 🔴 单事务内先 UPDATE answer_seq+1 再读回（禁止先读后写）
        tx.execute(
            "UPDATE path SET answer_seq = answer_seq + 1 WHERE id=?1",
            params![path_id],
        )?;
        let answer_after: i64 = tx.query_row(
            "SELECT answer_seq FROM path WHERE id=?1",
            params![path_id],
            |r| r.get(0),
        )?;
     // 缺陷三：answer 溢出返回明确错误（>0xFFFF），不静默截断
        if answer_after - 1 > ANSWER_MAX {
            return Err(CodeError::Overflow);
        }
        let answer = (answer_after - 1).max(0) as u16;
        let path = u16::from_str_radix(&path_no, 16).map_err(|_| CodeError::Overflow)?;
        let code = CodeId::new(path, answer, Vec::new(), path_id);
        // 重建可能导入原有编号，而本机计数器仍从零开始。
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM knowledge WHERE code=?1)",
            [code.to_code()], |r| r.get::<_, bool>(0))? {
            return Ok(code);
        }
    }
}

/// 追问分配：子 code = 父 code + 同层序号。
/// 🔴 P0：MAX 取【字符串】比较（定长 2 位 hex 字典序=数值序），Rust 侧 from_str_radix 解析；
/// 禁止在 SQL 内做任何 hex→数值转换（SQLite CAST 只认十进制，'0a'→0 导致 09→0a 进位后重复）。
fn alloc_child(tx: &Transaction, parent_id: i64) -> Result<CodeId, CodeError> {
 // 父 code + 父 path_id（P1：追问继承父 path_id）
    let (parent_code, parent_path_id): (String, i64) = tx.query_row(
        "SELECT code, path_id FROM knowledge WHERE id=?1",
        params![parent_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let max_seq: String = tx
        .query_row(
            "SELECT COALESCE(MAX(substr(code, length(code)-1, 2)), '00') \
             FROM knowledge WHERE parent_id=?1",
            params![parent_id],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "00".to_string());
    let max = u8::from_str_radix(max_seq.trim(), 16).unwrap_or(0) as u16;
 // 缺陷三：同层序号耗尽返回明确错误，不静默 .min(255) 重复
    if max >= 0xFF {
        return Err(CodeError::Overflow);
    }
    let seq = (max + 1) as u8;
    let mut pid = CodeId::parse(&parent_code)?;
    pid.levels.push(seq);
    pid.path_id = parent_path_id;
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn setup() -> Db {
        open_in_memory().expect("内存库")
    }

    fn insert_knowledge(db: &Db, code: &str, path_id: i64, parent_id: Option<i64>) -> i64 {
        let conn = db.conn.lock();
        conn.execute(
            "INSERT INTO knowledge(code, path_id, parent_id, depth) VALUES (?1, ?2, ?3, 0)",
            params![code, path_id, parent_id],
        )
        .expect("插入 knowledge 失败");
        conn.last_insert_rowid()
    }

 /// 编号推演 6 条断言（保持）。
    #[test]
    fn code_deduction_six_cases() {
        let db = setup();
        // ① GitHub foo/bar 首次圈选 = 00000000
        let c1 = alloc_code(&db, "github:foo/bar", None).unwrap();
        assert_eq!(c1.to_code(), "00000000");
        let k1 = insert_knowledge(&db, &c1.to_code(), c1.path_id, None);
        // ② 同项目第二次圈选 = 00000001
        let c2 = alloc_code(&db, "github:foo/bar", None).unwrap();
        assert_eq!(c2.to_code(), "00000001");
        let _k2 = insert_knowledge(&db, &c2.to_code(), c2.path_id, None);
        // ③ 换一个来源 = 00010000
        let c3 = alloc_code(&db, "web:https://example.com/foo", None).unwrap();
        assert_eq!(c3.to_code(), "00010000");
        let _k3 = insert_knowledge(&db, &c3.to_code(), c3.path_id, None);
        // ④ 对首次结果追问 = 0000000001
        let c4 = alloc_code(&db, "github:foo/bar", Some(k1)).unwrap();
        assert_eq!(c4.to_code(), "0000000001");
        let k4 = insert_knowledge(&db, &c4.to_code(), c4.path_id, Some(k1));
        // ⑤ 同层第二个追问 = 0000000002
        let c5 = alloc_code(&db, "github:foo/bar", Some(k1)).unwrap();
        assert_eq!(c5.to_code(), "0000000002");
        let k5 = insert_knowledge(&db, &c5.to_code(), c5.path_id, Some(k1));
        // ⑥ 二级追问（追问 k4 的子）= 000000000101
        let c6 = alloc_code(&db, "github:foo/bar", Some(k4)).unwrap();
        assert_eq!(c6.to_code(), "000000000101");
        let k6 = insert_knowledge(&db, &c6.to_code(), c6.path_id, Some(k4));
        assert!(k6 > k5);
    }

 /// P0 验收：同父连续追问 12 次 → 尾部 01…09, 0a, 0b, 0c，全部插入成功（无 UNIQUE 冲突）。
    #[test]
    fn code_child_hex_rollover_12() {
        let db = setup();
        let top = alloc_code(&db, "github:foo/bar", None).unwrap();
        let parent = insert_knowledge(&db, &top.to_code(), top.path_id, None);
        let expected = [
            "0000000001", "0000000002", "0000000003", "0000000004", "0000000005", "0000000006",
            "0000000007", "0000000008", "0000000009", "000000000a", "000000000b", "000000000c",
        ];
        for (i, exp) in expected.iter().enumerate() {
            let c = alloc_code(&db, "github:foo/bar", Some(parent)).unwrap();
            assert_eq!(c.to_code(), *exp, "第 {} 个追问编号错误", i + 1);
            // 插入必须成功（缺陷一修复前第 10 个起会 UNIQUE 冲突）
            let kid = insert_knowledge(&db, &c.to_code(), c.path_id, Some(parent));
            assert!(kid > 0, "第 {} 个追问插入失败", i + 1);
        }
    }

 /// P1 验收：顶层 path_id 指向正确的 path 行；追问 path_id 与父节点一致。
    #[test]
    fn code_path_id_fields() {
        let db = setup();
        // 顶层：path_id 指向 path 表中 path_key 对应的行
        let c1 = alloc_code(&db, "github:owner/repo-a", None).unwrap();
        let c2 = alloc_code(&db, "github:owner/repo-b", None).unwrap();
        assert_ne!(c1.path_id, c2.path_id, "不同 path 应有不同 path_id");
        let conn = db.conn.lock();
        let (id_a, key_a): (i64, String) = conn
            .query_row("SELECT id, path_key FROM path WHERE path_key=?1", params!["github:owner/repo-a"], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(c1.path_id, id_a);
        assert_eq!(key_a, "github:owner/repo-a");
        drop(conn);
        // 追问：path_id 继承父节点
        let parent = insert_knowledge(&db, &c1.to_code(), c1.path_id, None);
        let kid = alloc_code(&db, "github:owner/repo-a", Some(parent)).unwrap();
        assert_eq!(kid.path_id, c1.path_id, "追问应继承父 path_id");
        // 同 path 二次顶层分配复用同一 path_id
        let c3 = alloc_code(&db, "github:owner/repo-a", None).unwrap();
        assert_eq!(c3.path_id, c1.path_id, "同 path 复用 path_id");
    }

 /// 缺陷三验收：同层序号耗尽返回 Overflow 而非静默重复。
    #[test]
    fn code_seq_overflow_returns_err() {
        let db = setup();
        let top = alloc_code(&db, "github:foo/bar", None).unwrap();
        let parent = insert_knowledge(&db, &top.to_code(), top.path_id, None);
        // 预置一个尾部 ff 的同层子卡，模拟已到 255
        let ff_kid = insert_knowledge(&db, "00000000ff", top.path_id, Some(parent));
        assert!(ff_kid > 0);
        let r = alloc_code(&db, "github:foo/bar", Some(parent));
        assert_eq!(r, Err(CodeError::Overflow), "同层 255 之后应明确报溢出");
    }

    /// 解析：由长度反推层级。
    #[test]
    fn code_parse_levels() {
        let c = CodeId::parse("000000000101").unwrap();
        assert_eq!(c.levels, vec![1, 1]);
        assert_eq!(CodeId::parse("00000000").unwrap().levels, Vec::<u8>::new());
        assert!(CodeId::parse("000").is_err(), "奇数长度应拒绝");
        assert!(CodeId::parse("0000000g").is_err(), "非 hex 应拒绝");
    }

    /// 回执取证：PRAGMA table_info 实测 7 张表字段数（不按记忆填）。
    #[test]
    fn db_table_columns_report() {
        let db = setup();
        let conn = db.conn.lock();
        let tables = ["path", "knowledge", "context_block", "selection", "graph_edge", "meta", "knowledge_fts",
                      "unit_embed", "conversation_session", "conversation_msg"];
        for t in tables {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM pragma_table_info('{t}')"), [], |r| r.get(0))
                .unwrap();
            println!("[PRAGMA] {t} columns = {n}");
        }
    }
}