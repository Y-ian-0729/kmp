// KMP CLI 无头入口（批次3 P1-B · 对齐 DeepTutor `run <capability>` 的思路）
// 用途：不开 GUI 也能执行常用操作 —— 顺手接 Windows 计划任务即可实现
//   「每日复习提醒 / 每日自动导出 / 每周织网」等自动化（见 P0-P1 执行方案 §自动化编排 A）。
// 每个子命令独立初始化 DB（打开库文件 + 迁移）后复用既有内部实现。
// ⚠ **不调用 `db::set_global`**（2026-09-22 更正）：命令持有 db 句柄直接调用内部实现，
//   本就不依赖全局句柄；原注释写"…+ set_global"与实现不符。：
//   export / batch-suggest / events（无重复业务逻辑）；stats 为轻量直查。

use std::path::PathBuf;

/// 子命令解析与分发。返回进程退出码（0=成功，1=失败）。
pub fn run(args: &[String]) -> i32 {
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("help");
    match cmd {
        "help" | "--help" | "-h" => {
            print_help();
            0
        }
        "version" | "--version" | "-v" => {
            // 构建身份：确认「这个 exe 是哪一版」——直接 `kmp-app.exe version` 即可，不用翻日志。
            println!("kmp-cli 0.1.0（KMP 学习助手无头接口）");
            println!("构建 {}", crate::build_identity());
            println!("可执行文件 {}", std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "?".into()));
            0
        }
        "export" => {
            // kmp-app.exe export --dir <path>
            let dir = arg_value(args, "--dir")
                .map(PathBuf::from)
                .unwrap_or_else(crate::kmp_dirs::export_dir);
            match run_export(&dir) {
                Ok(r) => {
                    println!("导出完成：{} 个分类 / {} 个文件 / {} 个错误", r.categories, r.files, r.errors.len());
                    println!("目录：{}", r.dir);
                    for error in &r.errors {
                        eprintln!("{error}");
                    }
                    i32::from(!r.errors.is_empty())
                }
                Err(e) => {
                    eprintln!("导出失败：{e}");
                    1
                }
            }
        }
        "rebuild" => {
            // 从 Vault 全量重建索引（契约：Vault 为唯一真源，索引可重建）。
            // 默认**预演**，加 --apply 才真正写卡片与索引。
            let dry = !args.iter().any(|a| a == "--apply");
            match init_db() {
                Ok(db) => match crate::rebuild::rebuild_index(&db, dry) {
                    Ok(r) => {
                        print!("{}", r.to_text());
                        if dry {
                            println!();
                            println!("当前为预演模式，未写入任何内容。加 --apply 执行。");
                        }
                        0
                    }
                    Err(e) => {
                        println!("重建失败：{e}");
                        1
                    }
                },
                Err(e) => {
                    println!("数据库不可用：{e}");
                    1
                }
            }
        }
        "db" => {
            // 数据库自检：打开 → 观察迁移前版本 → 迁移 → 清点结构 → 给结论。
            //
            // --fresh：改用**临时库**从零建一次，用于零风险验证「能否重建到最新 schema」。
            // 这样验收不需要删用户的真实数据库，也不需要 sqlite 客户端。
            if args.iter().any(|a| a == "--fresh") {
                let dir = std::env::temp_dir().join(format!("kmp-dbfresh-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&dir);
                let p = dir.join("kmp-v2.db");
                std::env::set_var("KMP_DB_PATH", &p);
                println!("[--fresh] 本次使用临时库：{}", p.display());
                println!("[--fresh] 不会读取、也不会改动你的真实数据库\n");
            }
            run_db()
        }
        "stats" => {
            match run_stats() {
                Ok(s) => {
                    println!("{s}");
                    0
                }
                Err(e) => {
                    eprintln!("统计失败：{e}");
                    1
                }
            }
        }
        "batch-suggest" => {
            match run_batch_suggest() {
                Ok((embed, failed, links)) if failed > 0 => {
                    // ★ N1：降级必须说出来。退出码用 2，与真失败的 1 区分开
                    //   （脚本可以据此区分"跑不动"和"跑了但降级"）。
                    println!(
                        "离线织网**降级**：嵌入回填 {embed} 条、失败 {failed} 条（可能离线）；\
                         语义相似建议 {links} 条（suggested 待确认）。关键词检索不受影响。"
                    );
                    2
                }
                Ok((embed, _, links)) => {
                    println!("离线织网完成：嵌入回填 {embed} 条，语义相似建议 {links} 条（suggested 待确认）");
                    0
                }
                Err(e) => {
                    eprintln!("批跑失败：{e}");
                    1
                }
            }
        }
        "events" => {
            // kmp-app.exe events --last 50
            let n = arg_value(args, "--last").and_then(|v| v.parse::<i64>().ok()).unwrap_or(20);
            match run_events(n) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("事件查询失败：{e}");
                    1
                }
            }
        }
        _ => {
            // 提示串须与白名单同步 —— 原缺 rebuild / db / version，用户无从得知它们存在。
            eprintln!(
                "未知子命令：{cmd}（可用：export / db / rebuild / stats / batch-suggest / events / version / help）"
            );
            print_help();
            1
        }
    }
}

fn print_help() {
    println!(
        "kmp-cli —— KMP 学习助手无头接口\n\
         用法：kmp-app.exe <子命令> [选项]\n\n\
         子命令：\n\
            export --dir <路径>        导出知识为 Obsidian 兼容 Markdown（缺省导出默认目录）\n\
            db                         数据库自检（打开/迁移/表结构；零风险验重建）\n\
            rebuild [--apply]          按 Vault 卡片重建索引（缺省 dry-run，--apply 才落盘）\n\
            stats                      掌握度/新增/到期统计（恒为 JSON 输出，无格式开关）\n\
            batch-suggest              触发离线语义织网（offline 模式专用建议批跑，降级退出码 2）\n\
            events --last <N>          最近 N 条运行事件\n\
            version / help             版本（含构建 commit） / 帮助\n"
    );
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find_map(|w| {
        if w[0] == name {
            Some(w[1].clone())
        } else {
            None
        }
    })
}

/// 初始化 CLI 侧数据库（打开库文件 + 迁移；命令持有 db 直接调用内部实现，不依赖 global）。
fn init_db() -> Result<crate::db::Db, String> {
    crate::db::open(&crate::kmp_dirs::bind_database()?).map_err(|e| format!("打开数据库失败: {e}"))
}

fn run_export(dir: &std::path::Path) -> Result<crate::export::ExportResult, String> {
    let db = init_db()?;
    crate::export::export_knowledge_inner(&db, Some(dir.to_string_lossy().into_owned()))
}

/// 数据库自检（`kmp-app.exe db`）。
///
/// 存在理由：审计验收项 A3 要验「数据库从零重建能否到达最新 schema」，
/// 但用户手边没有 sqlite 客户端，也不该为了验收去装工具。
/// 这里把整件事收成一条命令 —— 打开、观察迁移前版本、迁移、清点表结构、给出结论。
///
/// 零风险用法：`set KMP_DB_PATH=%TEMP%\kmp-a3\test.db` 后再跑，
/// 会在临时路径上从零建库，**完全不碰真实数据库**。
fn run_db() -> i32 {
    use rusqlite::Connection;
    use crate::db::migrations::{migrate, SCHEMA_VERSION};

    let path = match crate::kmp_dirs::bind_database() {
        Ok(path) => path,
        Err(e) => { eprintln!("{e}"); return 1; }
    };
    println!("=== KMP 数据库自检 ===");
    println!("  路径       : {}", path.display());
    match std::fs::metadata(&path) {
        Ok(m) => println!("  文件       : 已存在（{} 字节）", m.len()),
        Err(_) => println!("  文件       : 尚不存在（本次将新建）"),
    }

    // 与 db::open 行为一致：父目录不存在就先建出来。
    // （否则把 KMP_DB_PATH 指到一个新目录时会误报「无法打开」，那是路径问题不是数据库问题。）
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            println!("  ★ 建目录失败: {} —— {e}", parent.display());
            println!();
            println!("  结论       : 不通过 —— 无法创建数据库所在目录");
            return 1;
        }
    }

    let conn = match Connection::open(&path) {
        Ok(c) => c,
        Err(e) => {
            println!("  ★ 打开失败 : {e}");
            println!();
            println!("  结论       : 不通过 —— 数据库无法打开");
            return 1;
        }
    };

    let before: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(-1);
    println!("  迁移前版本 : {before}");

    let mig = migrate(&conn);
    let after: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(-1);
    match &mig {
        Ok(()) => println!(
            "  迁移       : 成功{}",
            if before == after { "（无需迁移，本来已是最新）" } else { "（已升级）" }
        ),
        Err(e) => println!("  迁移       : ★ 失败 —— {e}"),
    }
    println!("  迁移后版本 : {after}（期望 {SCHEMA_VERSION}）");

    let mut tables: Vec<String> = Vec::new();
    if let Ok(mut st) = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    ) {
        if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) {
            tables = rows.flatten().collect();
        }
    }
    println!("  表数量     : {} 张", tables.len());
    println!("  表清单     : {}", tables.join(", "));

    let fts_ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name='knowledge_fts'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    println!(
        "  全文索引   : {}",
        if fts_ok > 0 { "knowledge_fts 存在" } else { "★ 缺失" }
    );

    let ok = mig.is_ok() && after == SCHEMA_VERSION && tables.len() >= 11 && fts_ok > 0;
    println!();
    println!(
        "  结论       : {}",
        if ok {
            "通过 —— 可正常打开、迁移到最新、结构完整"
        } else {
            "不通过 —— 见上方 ★ 标注项"
        }
    );
    if ok { 0 } else { 1 }
}

fn run_stats() -> Result<String, String> {    let db = init_db()?;
    let conn = db.conn.lock();
    let baseline = crate::knowledge::baseline_id(&conn);
    let now = chrono::Local::now().timestamp();
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM knowledge WHERE id > ?1", params![baseline], |r| r.get(0))
        .unwrap_or(0);
    // ★ 2026-09-27：口径与 vault_io::get_stats 对齐 —— mastered = got=1（用户点过「已掌握」）；
    //   learning = 其余。原来的 `weak`（mastery='learning'）随薄弱体系下线改名/改义：
    //   它不是"薄弱"，而是"还没掌握"，所以叫 learning。
    let mastered: i64 = conn
        .query_row("SELECT COUNT(*) FROM knowledge WHERE id > ?1 AND got=1", params![baseline], |r| r.get(0))
        .unwrap_or(0);
    let learning: i64 = total.saturating_sub(mastered);
    let due: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM knowledge WHERE id > ?1 AND due > 0 AND due <= ?2",
            params![baseline, now],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let new7: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM knowledge WHERE id > ?1 AND created_at >= ?2",
            params![baseline, now - 7 * 86400],
            |r| r.get(0),
        )
        .unwrap_or(0);
    Ok(format!(
        "{{\"total\":{total},\"mastered\":{mastered},\"learning\":{learning},\"due\":{due},\"new7\":{new7}}}"
    ))
}

/// 返回 `(embed_done, embed_failed, links)`。
/// ★ N1（Cycle 55）：带上失败数 —— 否则 CLI 同样会把"离线导致全部失败"
/// 打印成"嵌入回填 0 条"，与"没有新卡要处理"同形。
fn run_batch_suggest() -> Result<(usize, usize, usize), String> {
    let db = init_db()?;
    let (embed, failed) = crate::graph::backfill_embeddings(&db, 24 * 3600)?;
    let links = crate::graph::embed_similar_links(&db, 24 * 3600, 0.5)?;
    Ok((embed, failed, links))
}

fn run_events(limit: i64) -> Result<(), String> {
    let db = init_db()?;
    let conn = db.conn.lock();
    let mut stmt = conn
        .prepare("SELECT ts, ok, stage, event_type, ms, detail FROM runtime_event ORDER BY ts DESC, id DESC LIMIT ?1")
        .map_err(|e| format!("事件查询准备失败: {e}"))?;
    let rows = stmt
        .query_map(params![limit], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })
        .map_err(|e| format!("事件查询失败: {e}"))?;
    for row in rows {
        let (ts, ok, stage, ty, ms, detail) = row.map_err(|e| format!("事件读取失败: {e}"))?;
        println!("{} {} {} | {} | {}ms | {}", ts, if ok != 0 { "OK " } else { "FAIL" }, stage, ty, ms, detail);
    }
    Ok(())
}

use rusqlite::params;