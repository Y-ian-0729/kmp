// KMP 双存储一致性：从 Vault 全量重建 SQLite 索引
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

    use rusqlite::OptionalExtension;
    use std::collections::HashSet;
    // 先清点完整目录，避免先补出的编号碰上尚未扫描到的旧卡。
    let mut reserved = HashSet::new();
    let mut duplicates = HashSet::new();
    for p in &paths {
        let txt = std::fs::read_to_string(p)
            .map_err(|e| format!("无法清点编号，已停止重建 {}: {e}", p.display()))?;
        let code = fm_get(&crate::vault_io::parse_frontmatter(&txt).0, "code");
        if !code.is_empty() && !reserved.insert(code.clone()) {
            duplicates.insert(code);
        }
    }
    {
        let conn = db.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT code FROM knowledge WHERE path_id=(SELECT id FROM path WHERE path_key=?1)",
        ).map_err(|e| e.to_string())?;
        let codes = stmt.query_map([REBUILD_PATH_KEY], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for code in codes {
            if !reserved.contains(&code.map_err(|e| e.to_string())?) {
                rep.orphan_rows += 1;
            }
        }
    }
    for p in &paths {
        let result = crate::vault_io::run_exclusive_on_card(p, || -> Result<(), String> {
            let txt = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
            let (map, _) = crate::vault_io::parse_frontmatter(&txt);
            let (header, raw, _) = crate::vault_io::split_frontmatter_raw(&txt);
            if map.is_empty() || header.is_empty() {
                return Err("卡片开头的属性不完整，已跳过".into());
            }
            let title = fm_get(&map, "title");
            let summary = fm_get(&map, "summary");
            let body = if raw.trim().is_empty() {
                fm_get(&map, "answer")
            } else {
                raw.trim().to_owned()
            };
            let mut code = fm_get(&map, "code");
            if duplicates.contains(&code) {
                return Err(format!("编号 {code} 重复，已跳过"));
            }
            if code.is_empty() {
                if dry_run {
                    rep.code_assigned += 1;
                    rep.inserted += 1;
                    return Ok(());
                }
                loop {
                    code = alloc_for_card(db)?;
                    if reserved.insert(code.clone()) { break; }
                }
                write_code_back(p, &txt, &code)?;
                rep.code_assigned += 1;
            }
            let pid = if dry_run { None } else { Some(ensure_rebuild_path(db)?) };
            let conn = db.conn.lock();
            let existing: Option<(String, String, String)> = conn.query_row(
                "SELECT title, COALESCE(summary,''), COALESCE(body_md,'') FROM knowledge WHERE code=?1",
                [&code], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            ).optional().map_err(|e| format!("查询索引失败: {e}"))?;
            let now = chrono::Local::now().timestamp_millis();
            if let Some((old_title, old_summary, old_body)) = existing {
                if !old_body.trim().is_empty() && old_body.trim().replace("\r\n", "\n") != body.replace("\r\n", "\n") {
                    return Err(format!("编号 {code} 的图谱与笔记正文不同，已保留两份，请核对"));
                }
                if old_title == title && old_summary == summary && old_body.trim() == body {
                    return Ok(());
                }
                if !dry_run {
                    conn.execute(
                        "UPDATE knowledge SET title=?1, summary=?2, body_md=?3, updated_at=?4 WHERE code=?5",
                        params![title, summary, body, now, code],
                    ).map_err(|e| format!("更新索引失败: {e}"))?;
                }
                rep.updated += 1;
            } else {
                if let Some(pid) = pid {
                    conn.execute(
                        "INSERT INTO knowledge(code, path_id, parent_id, depth, title, summary, body_md, got, starred, created_at, updated_at)
                         VALUES (?1, ?2, NULL, 0, ?3, ?4, ?5, 0, 0, ?6, ?6)",
                        params![code, pid, title, summary, body, now],
                    ).map_err(|e| format!("插入索引失败: {e}"))?;
                }
                rep.inserted += 1;
            }
            Ok(())
        }).and_then(|r| r);
        if let Err(e) = result {
            rep.warnings.push(format!("{}: {e}", p.display()));
        }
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
    let (mut lines, body, nl) = crate::vault_io::split_frontmatter_raw(txt);
    if lines.is_empty() {
        return Err("卡片没有完整的属性区".into());
    }
    crate::vault_io::set_fm_line(&mut lines, "code", format!("\"{code}\""));
    let bom = if txt.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let out = format!("{bom}---{nl}{}{nl}---{nl}{body}", lines.join(&nl));
    if std::fs::read_to_string(path).map_err(|e| e.to_string())? != txt {
        return Err("笔记刚刚发生变化，已跳过".into());
    }
    crate::vault_io::backup_file(path, "rebuild")?;
    crate::vault_io::atomic_write_card(path, &out)
}

/// tauri 命令：重建索引。`dry_run` 默认 true 更安全，由调用方显式传 false 才真写。
#[tauri::command(async)]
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

 /// 回归守卫：重建后 **knowledge 行数 == Vault 卡片数**（契约的可重建承诺）。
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

    #[test]
    fn windows_and_unix_rebuild_preserves_content_and_reports_conflicts() {
        let dir = std::env::temp_dir().join(format!("kmp-newlines-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap()));
        let cards = dir.join("认知卡片");
        std::fs::create_dir_all(&cards).unwrap();
        let _env = crate::vault_io::TempVaultEnv::with_backup(&dir, &dir.join("backup"));
        let db = crate::db::open_in_memory().unwrap();
        for (i, nl) in ["\r\n", "\n", "\r\n", "\n"].iter().enumerate() {
            let code = if i >= 2 { format!("code: 0000000{}{nl}", i - 2) } else { String::new() };
            let text = format!("\u{feff}---{nl}title: {i}号{nl}{code}extra: keep{nl}---{nl}正文{i}{nl}笔记{i}");
            crate::vault_io::build_test_card(&cards, &i.to_string(), &text);
        }
        let preview = rebuild_index(&db, true).unwrap();
        assert_eq!((preview.inserted, preview.code_assigned), (4, 2));
        let run = rebuild_index(&db, false).unwrap();
        assert!(run.warnings.is_empty(), "{:?}", run.warnings);
        assert_eq!((run.inserted, run.code_assigned), (4, 2));
        for i in 0..4 {
            let text = std::fs::read_to_string(cards.join(format!("{i}.md"))).unwrap();
            let nl = if i % 2 == 0 { "\r\n" } else { "\n" };
            assert!(text.starts_with(&format!("\u{feff}---{nl}")));
            assert!(text.contains("extra: keep"));
            let expected = format!("正文{i}{nl}笔记{i}");
            assert!(text.ends_with(&expected));
            let body: String = db.conn.lock().query_row("SELECT body_md FROM knowledge WHERE title=?1",
                [format!("{i}号")], |r| r.get(0)).unwrap();
            assert_eq!(body, expected);
        }
        let again = rebuild_index(&db, false).unwrap();
        assert_eq!((again.inserted, again.updated, again.code_assigned), (0, 0, 0));
        db.conn.lock().execute("UPDATE knowledge SET body_md='图谱修改' WHERE code='00000000'", []).unwrap();
        crate::vault_io::build_test_card(&cards, "dup", "---\ntitle: 重复\ncode: \"00000001\"\n---\n重复");
        let conflict = rebuild_index(&db, false).unwrap();
        assert_eq!(conflict.warnings.len(), 3);
        assert_eq!(conflict.updated, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
