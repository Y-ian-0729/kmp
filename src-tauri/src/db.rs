// KMP V2 SQLite 存储底座（指令六十七 T01 · 对应设计文档 Part A §3.1）
// db.rs：连接（Mutex<Connection> + WAL）+ 事务封装 + 表清单查询。
// migrations.rs：user_version 版本化建表。⚠ 表数量随迁移增长，**不要写死数字**：
// 两个口径别混（上次就是这样写错的）：
//   · **业务表 12 张**（V8 的 10 张 + V9 的 graph_topic / graph_topic_member）；
//   · `table_names()` 实测 **17** 个（12 业务 + knowledge_fts 与它的 4 张影子表）。
//   V9 新增 graph_topic / graph_topic_member（中心节点图谱，2026-09-23）。
// 判据见 kmp_cli.rs 的 `tables.len() >= 11` 与 migrations.rs 的断言（2026-09-22 更正）。（含 FTS5 虚表留口）。

#[path = "migrations.rs"]
pub mod migrations;

use std::path::Path;

use parking_lot::Mutex;
use rusqlite::Connection;

pub type Result<T> = std::result::Result<T, rusqlite::Error>;

/// V2 数据库句柄（进程内单连接，parking_lot 互斥；WAL 模式读写并发）。
pub struct Db {
    pub conn: Mutex<Connection>,
}

/// 打开（必要时创建）数据库并迁移到最新 schema。
pub fn open(path: &Path) -> Result<Db> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    migrations::migrate(&conn)?;
    Ok(Db { conn: Mutex::new(conn) })
}

/// 内存库（单测用）：同样走迁移，返回句柄。
pub fn open_in_memory() -> Result<Db> {
    let conn = Connection::open_in_memory()?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrations::migrate(&conn)?;
    Ok(Db { conn: Mutex::new(conn) })
}

// ── 进程内全局句柄（T02 落库用：init_v2_storage 写入，判读/写卡后持句柄落 selection/context_block）──
static GLOBAL_DB: std::sync::OnceLock<Db> = std::sync::OnceLock::new();

/// 设置全局句柄（启动期调用一次；重复调用忽略）。
pub fn set_global(db: Db) {
    let _ = GLOBAL_DB.set(db);
}

/// 取全局句柄（未初始化返回 None → 调用方跳过落库并留日志，绝不 panic）。
pub fn global() -> Option<&'static Db> {
    GLOBAL_DB.get()
}

/// 当前库中全部表名（sqlite_master 非虚表；含 FTS 虚表靠 type 区分展示）。
/// 供启动日志 / KMP_STORAGE_SELFTEST 断言 7 张表。
pub fn table_names(db: &Db) -> Vec<String> {
    let conn = db.conn.lock();
    let mut stmt = match conn.prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    ) {
        Ok(s) => s,
        // 库文件损坏 / schema 异常时**不 panic** —— 与 `global()` 的「绝不 panic」同一条约定：
        // 调用方要的只是「表清单」，拿不到就当空表，由它自己留日志。
        Err(e) => {
            crate::log(&format!("[STORAGE] table_names prepare 失败（当空表处理）: {e}"));
            return Vec::new();
        }
    };
    stmt.query_map([], |row| row.get::<_, String>(0))
        .map(|it| it.filter_map(|r| r.ok()).collect::<Vec<String>>())
        .unwrap_or_default()
}

/// 事务封装：闭包内做多语句操作，出错回滚。E 需可从 rusqlite::Error 转换（如 CodeError）。
pub fn with_tx<T, E, F>(db: &Db, f: F) -> std::result::Result<T, E>
where
    F: FnOnce(&rusqlite::Transaction) -> std::result::Result<T, E>,
    E: From<rusqlite::Error>,
{
    let mut conn = db.conn.lock();
    let tx = conn.transaction()?;
    let out = f(&tx)?;
    tx.commit()?;
    Ok(out)
}