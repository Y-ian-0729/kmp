// KMP 双存储一致性：从 Vault 全量重建 SQLite 索引（指令九十三）
//
// 契约（card-spec.yaml）声明「Vault 为唯一真源，索引可全量重建」。改动前这一点**未落地**：
//   ① 卡片 frontmatter 里**没有 code**，无法与 SQLite 的编号体系 join；
//   ② 没有任何重建入口 —— 索引一旦损坏/删除，只能靠重圈选逐条补齐。
//
// 本模块提供 `rebuild_index`：扫描 Vault → 为每张卡建立/校正索引行 →
// 缺失 code 的卡**分配编号并写回卡片**，于是卡片与索引之间有了稳定的关联主键。
//
// ── 诚实声明（能力边界，勿高估）──────────────────────────────────────────
// 重建的字段仅限 **title / summary / body_md / code**（这些在卡片里）。
// `path_id`（原始来源：web:https://… / uia:窗口名…）**无法从卡片还原** ——
// 卡片模板未保存 path_key，故重建时统一挂到一个专用的 `vault:rebuild` 来源行下。
// 也就是说：重建能恢复「知识本体与编号」，但不能恢复「当初从哪里圈到的」。
// 后者若将来需要，应在写卡时把 path_key 一并写进 frontmatter（另开指令）。

use crate::db::Db;
use rusqlite::params;

/// 重建用的专用来源 path_key。重建无法还原原始来源，故不伪装成 web/uia。
pub const REBUILD_PATH_KEY: &str = "vault:rebuild";

#[derive(Debug, Default)]
pub struct RebuildReport {
    /// 扫描到的卡片数
    pub scanned: usize,
    /// 新建的索引行数
    pub inserted: usize,
    /// 更新（标题/摘要/正文有变化）的索引行数
    pub updated: usize,
    /// 原本缺 code、本次分配并写回卡片的数量
    pub code_assigned: usize,
    /// 索引里存在、但 Vault 里已无对应卡片的行数（孤儿）
    pub orphan_rows: usize,
    /// 未能处理的项（不静默吞）
    pub warnings: Vec<String>,
    /// 是否为预演（未写任何文件/索引）
    pub dry_run: bool,
}

impl RebuildReport {
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "扫描卡片 {} · 新建 {} · 更新 {} · 补写编号 {} · 索引孤儿 {}\n",
            self.scanned, self.inserted, self.updated, self.code_assigned, self.orphan_rows
        ));
        if self.dry_run {
            s.push_str("（预演模式：未写入任何卡片，也未改动索引）\n");
        }
        if !self.warnings.is_empty() {
            s.push_str(&format!("告警 {} 条：\n", self.warnings.len()));
            for w in self.warnings.iter().take(20) {
                s.push_str(&format!("  - {w}\n"));
            }
            if self.warnings.len() > 20 {
                s.push_str(&format!("  …（另有 {} 条）\n", self.warnings.len() - 20));
            }
        }
        s
    }
}

/// 从卡片文本里取一个 frontmatter 字符串字段。
fn fm_get(map: &serde_json::Map<String, serde_json::Value>, key: &str) -> String {
    map.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string()
}

/// 确保 `vault:rebuild` 来源行存在，返回其 path_id。
///
/// 不存在时**不自己手搓 path 行**（path_no 非空、还要递增 meta 序列，手搓必然出错），
/// 而是借一次 `alloc_code` 走正规登记路径 —— 它会 INSERT OR IGNORE + 分配 path_no。
/// 代价：消耗一个编号槽，但不产生 knowledge 行，换取「登记逻辑只有一份」。
///
/// ⚠ 与 `alloc_for_card` 同理：调用方不得持有 db 连接锁（alloc_code 内部自行取锁）。
fn ensure_rebuild_path(db: &Db) -> Result<i64, String> {
    let read = |db: &Db| -> Option<i64> {
        db.conn
            .lock()
            .query_row(
                "SELECT id FROM path WHERE path_key = ?1",
                params![REBUILD_PATH_KEY],
                |r| r.get::<_, i64>(0),
            )
            .ok()
    };
    if let Some(id) = read(db) {
        return Ok(id);
    }
    crate::code::alloc_code(db, REBUILD_PATH_KEY, None)
        .map_err(|e| format!("登记重建来源失败: {e}"))?;
    read(db).ok_or_else(|| "登记重建来源后仍读不到 path 行".to_string())
}

/// 为一张卡分配编号（走 code::alloc_code，与生产路径同一实现）。
///
/// ⚠ 调用方**不得持有** db 连接锁：`alloc_code` 内部自行取锁，
/// 若外面先锁再调它，parking_lot 的 Mutex 不可重入 → **死锁**。
fn alloc_for_card(db: &Db) -> Result<String, String> {
    crate::code::alloc_code(db, REBUILD_PATH_KEY, None)
        .map(|c| c.to_code())
        .map_err(|e| format!("分配编号失败: {e}"))
}

/// 从 Vault 全量重建索引。`dry_run = true` 时只统计、不写卡片也不写索引。
pub fn rebuild_index(db: &Db, dry_run: bool) -> Result<RebuildReport, String> {
    let mut rep = RebuildReport {
        dry_run,
        ..Default::default()
    };

    let paths = crate::vault_io::list_card_paths()
        .map_err(|e| format!("列举卡片失败: {e}"))?;
    rep.scanned = paths.len();

    for p in &paths {
        let txt = match std::fs::read_to_string(p) {
            Ok(t) => t,
            Err(e) => {
                rep.warnings.push(format!("读取失败 {}: {e}", p.display()));
                continue;
            }
        };
        let (map, _body) = crate::vault_io::parse_frontmatter(&txt);
        if map.is_empty() {
            rep.warnings
                .push(format!("无 frontmatter，跳过 {}", p.display()));
            continue;
        }

        let title = fm_get(&map, "title");
        let summary = fm_get(&map, "summary");
        // 正文：优先 answer 字段，退回整段非 frontmatter 文本
        let body = {
            let a = fm_get(&map, "answer");
            if !a.is_empty() {
                a
            } else {
                txt.split_once("\n---\n")
                    .map(|(_, b)| b.trim().to_string())
                    .unwrap_or_default()
            }
        };

        // ① 编号：卡片已有则用卡片的；没有则分配（非预演时写回卡片）
        let mut code = fm_get(&map, "code");
        if code.is_empty() {
            if dry_run {
                rep.code_assigned += 1;
            } else {
                match alloc_for_card(db) {
                    Ok(c) => {
                        if let Err(e) = write_code_back(p, &txt, &c) {
                            rep.warnings
                                .push(format!("写回编号失败 {}: {e}", p.display()));
                            continue;
                        }
                        code = c;
                        rep.code_assigned += 1;
                    }
                    Err(e) => {
                        rep.warnings.push(format!("{}: {e}", p.display()));
                        continue;
                    }
                }
            }
        }

        if dry_run || code.is_empty() {
            continue;
        }

        // ② 索引：按 code upsert
        let pid = match ensure_rebuild_path(db) {
            Ok(v) => v,
            Err(e) => {
                rep.warnings.push(e);
                continue;
            }
        };
        let conn = db.conn.lock();
        let existed: Option<i64> = conn
            .query_row("SELECT id FROM knowledge WHERE code = ?1", params![code], |r| {
                r.get(0)
            })
            .ok();
        if let Some(id) = existed {
            let changed = conn
                .execute(
                    "UPDATE knowledge SET title=?1, summary=?2, body_md=?3, updated_at=?4 WHERE id=?5",
                    params![
                        title,
                        summary,
                        body,
                        chrono::Local::now().timestamp_millis(),
                        id
                    ],
                )
                .map_err(|e| format!("更新索引失败: {e}"))?;
            if changed > 0 {
                rep.updated += 1;
            }
        } else {
            conn.execute(
                "INSERT INTO knowledge(code, path_id, parent_id, depth, title, summary, body_md, got, starred, created_at, updated_at)
                 VALUES (?1, ?2, NULL, 0, ?3, ?4, ?5, 0, 0, ?6, ?6)",
                params![code, pid, title, summary, body, chrono::Local::now().timestamp_millis()],
            )
            .map_err(|e| format!("插入索引失败: {e}"))?;
            rep.inserted += 1;
        }
    }

    // ③ 孤儿：索引里有、Vault 里没有的卡（只统计，不删 —— 删数据必须由人决定）
    if !dry_run {
        let conn = db.conn.lock();
        // 先把语句作用域收干净再释放（PrepareStatement 借用 conn，须与 guard 同生命周期）
        let codes: Vec<String> = {
            let mut st = conn
                .prepare("SELECT code FROM knowledge WHERE path_id = (SELECT id FROM path WHERE path_key=?1)")
                .map_err(|e| format!("准备孤儿查询失败: {e}"))?;
            let rows = st
                .query_map(params![REBUILD_PATH_KEY], |r| r.get::<_, String>(0))
                .map_err(|e| format!("孤儿查询失败: {e}"))?;
            rows.flatten().collect::<Vec<String>>()
        };
        drop(conn);
        let vault_codes: std::collections::HashSet<String> = paths
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .filter_map(|t| {
                let (m, _) = crate::vault_io::parse_frontmatter(&t);
                let c = fm_get(&m, "code");
                if c.is_empty() { None } else { Some(c) }
            })
            .collect();
        rep.orphan_rows = codes.iter().filter(|c| !vault_codes.contains(*c)).count();
    }

    crate::log(&format!(
        "[REBUILD] dry_run={} 扫描={} 新建={} 更新={} 补编号={} 孤儿={} 告警={}",
        dry_run,
        rep.scanned,
        rep.inserted,
        rep.updated,
        rep.code_assigned,
        rep.orphan_rows,
        rep.warnings.len()
    ));
    Ok(rep)
}

/// 把分配到的编号写回卡片 frontmatter（走原子写 + 备份，与全仓同一通道）。
fn write_code_back(path: &std::path::Path, txt: &str, code: &str) -> Result<(), String> {
    let (head, body) = txt
        .split_once("\n---\n")
        .ok_or_else(|| "卡无 frontmatter 分隔符".to_string())?;
    let mut lines: Vec<String> = head.lines().map(|s| s.to_string()).collect();
    crate::vault_io::set_fm_line(&mut lines, "code", format!("\"{code}\""));
    let mut out = lines.join("\n");
    out.push_str("\n---\n");
    out.push_str(body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    crate::vault_io::backup_file(path, "rebuild")?;
    crate::vault_io::atomic_write_card(path, &out)
}

/// tauri 命令：重建索引。`dry_run` 默认 true 更安全，由调用方显式传 false 才真写。
#[tauri::command]
pub fn kmp_rebuild_index(dry_run: Option<bool>) -> Result<String, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    let dry = dry_run.unwrap_or(true);
    let rep = rebuild_index(db, dry)?;
    Ok(rep.to_text())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 本模块的测试都改写**进程级** KMP_VAULT_ROOT，必须串行执行 ——
    /// 否则并行跑时两个测试互相看到对方的临时 Vault（实测：预演测试扫到了 2 张卡）。
    ///
    /// ⚠ 曾经用本模块**私有**的 `static L` 做互斥，那是**错的**：它只挡住本模块内
    /// 两个用例，挡不住**别的模块**里 `vault_io::TempVaultEnv` 的持有者（批6 实测：
    /// 学习区用例把本用例的 `KMP_VAULT_ROOT` 改成了 `kmp-study-explain-*`，
    /// 于是本用例去扫一个不存在的卡片目录 ⇒ `重建: 列举卡片失败`）。
    /// 改取**全局** vault 租约（`TempVaultEnv` 用的同一把锁）后，跨模块也互斥。
    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        crate::vault_io::lease_vault_env()
    }

    /// 指令九十三回归守卫：重建后 **knowledge 行数 == Vault 卡片数**（契约的可重建承诺）。
    #[test]
    fn rebuild_makes_knowledge_row_count_match_vault_card_count() {
        let _g = lock_env();
        let dir = std::env::temp_dir().join(format!("kmp-rebuild-{}", std::process::id()));
        let cards = dir.join("认知卡片");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&cards).unwrap();

        // 3 张卡：一张带 code、两张不带（验证补编号）。
        // 造卡统一走 vault_io::build_test_card —— 「通道唯一性」自检是逐行文本扫描，
        // 只豁免该 helper 内的裸写（不识别 #[cfg(test)]）。原先这三处直接 fs::write，
        // 使该门禁自引入起就是红的（实测「真实裸写=3」）。
        crate::vault_io::build_test_card(
            &cards,
            "a",
            "---\ntitle: \"甲\"\ncode: \"00aa0000\"\nsummary: \"s1\"\n---\n正文甲\n",
        );
        crate::vault_io::build_test_card(
            &cards,
            "b",
            "---\ntitle: \"乙\"\nsummary: \"s2\"\n---\n正文乙\n",
        );
        crate::vault_io::build_test_card(&cards, "c", "---\ntitle: \"丙\"\n---\n正文丙\n");

        let saved_root = std::env::var_os("KMP_VAULT_ROOT");
        std::env::set_var("KMP_VAULT_ROOT", &dir);

        let db = crate::db::open_in_memory().expect("内存库");
        let rep = rebuild_index(&db, false).expect("重建");

        match saved_root {
            Some(v) => std::env::set_var("KMP_VAULT_ROOT", v),
            None => std::env::remove_var("KMP_VAULT_ROOT"),
        }

        assert_eq!(rep.scanned, 3, "应扫描到 3 张卡");
        assert_eq!(rep.code_assigned, 2, "两张无 code 的卡应被补编号");
        assert!(rep.warnings.is_empty(), "不应有告警: {:?}", rep.warnings);

        // ★ 核心断言：索引行数 == Vault 卡片数
        let rows: i64 = {
            let conn = db.conn.lock();
            conn.query_row(
                "SELECT COUNT(*) FROM knowledge WHERE path_id = (SELECT id FROM path WHERE path_key=?1)",
                params![REBUILD_PATH_KEY],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(rows, 3, "重建后索引行数应等于 Vault 卡片数");

        // 幂等：再跑一次不新增
        std::env::set_var("KMP_VAULT_ROOT", &dir);
        let rep2 = rebuild_index(&db, false).expect("重建2");
        std::env::remove_var("KMP_VAULT_ROOT");
        assert_eq!(rep2.inserted, 0, "重复重建不应新增行");
        assert_eq!(rep2.code_assigned, 0, "重复重建不应再补编号");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// dry_run 必须**不写任何东西**：卡片不加 code、索引不增行。
    #[test]
    fn dry_run_writes_nothing() {
        let _g = lock_env();
        let dir = std::env::temp_dir().join(format!("kmp-rebuild-dry-{}", std::process::id()));
        let cards = dir.join("认知卡片");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&cards).unwrap();
        let card = cards.join("x.md");
        crate::vault_io::build_test_card(&cards, "x", "---\ntitle: \"丁\"\n---\n正文丁\n");

        let saved = std::env::var_os("KMP_VAULT_ROOT");
        std::env::set_var("KMP_VAULT_ROOT", &dir);
        let db = crate::db::open_in_memory().expect("内存库");
        let rep = rebuild_index(&db, true).expect("预演");
        match saved {
            Some(v) => std::env::set_var("KMP_VAULT_ROOT", v),
            None => std::env::remove_var("KMP_VAULT_ROOT"),
        }

        assert!(rep.dry_run);
        assert_eq!(rep.code_assigned, 1, "预演应报告「将补编号」");
        let after = std::fs::read_to_string(&card).unwrap();
        assert!(!after.contains("code:"), "预演不得写回 code，实际内容:\n{after}");
        let n: i64 = {
            let conn = db.conn.lock();
            conn.query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(n, 0, "预演不得写索引");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
