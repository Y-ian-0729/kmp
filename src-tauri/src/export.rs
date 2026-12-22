// KMP 知识单向导出（ · 阶段 D）
// knowledge/path 两表（SQLite）→ Obsidian 可解析的 Markdown 文件。
// 单向：只读 SQLite → 写 .md；绝不回写 / 不动 Vault 卡片目录（独立 export 目录，见 kmp_dirs::export_dir）。
// Obsidian 兼容要素：
//   - 每条知识一个 .md，文件名 = 编号 + 标题（重名由编号天然唯一，避免覆盖）；
//   - YAML frontmatter：code / title / summary / got / starred / path（Obsidian 属性面板可读）；
//   - 正文用标题层级 + 列表；父→子关系写成双链 [[code 标题]]（与文件名一致，Obsidian 图谱可连）；
//   - 分类目录 = path_label（label 空回退 kind），贴合 Obsidian 文件夹管理。
// 每次导出新建独立目录，旧批次和手写文件不动。

use crate::db::global;
use rusqlite::params;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

/// 导出目录归属标记，防止误选用户其他资料目录。
const EXPORT_MARKER: &str = ".kmp-export";

/// P0-0：导出目标目录安全校验。
///
/// 兼容已有导出根目录，继续拒绝误选的非空目录。
/// 规则（放宽项已排除真实使用场景）：
/// ① 必须是绝对路径，且至少两级（拒绝盘符根 / 顶层目录）；
/// ② 落在本应用 data 目录内的路径直接放行（本应用自己的沙箱，无用户数据风险）；
/// ③ 其余路径：不存在 → 放行（新建）；空目录 → 放行；含标记 `.kmp-export` → 放行；
/// ④ 非空且无标记 → **拒绝**（防误删用户已有内容）。
fn assert_safe_export_dir(dest: &Path) -> Result<(), String> {
    if !dest.is_absolute() {
        return Err(format!(
            "[EXPORT][SECURITY] 导出目录必须是绝对路径: {}",
            dest.display()
        ));
    }
    if dest.components().count() < 2 {
        return Err(format!(
            "[EXPORT][SECURITY] 拒绝盘符根/顶层目录: {}",
            dest.display()
        ));
    }

    // ② 本应用 data 目录内的路径：自己的沙箱，放行
    let app_data = crate::kmp_dirs::app_data_dir();
    if let (Some(d), Some(a)) = (
        crate::vault_io::canonicalize_lenient(dest),
        crate::vault_io::canonicalize_lenient(&app_data),
    ) {
        if d.starts_with(&a) {
            return Ok(());
        }
    }

    // ③/④ 外部路径
    if !dest.exists() {
        return Ok(());
    }
    if !dest.is_dir() {
        return Err(format!(
            "[EXPORT][SECURITY] 目标已存在且不是目录: {}",
            dest.display()
        ));
    }
    if dest.join(EXPORT_MARKER).is_file() {
        return Ok(());
    }
    let mut it = fs::read_dir(dest).map_err(|e| format!("[EXPORT] 读取目标目录失败: {e}"))?;
    if it.next().is_none() {
        return Ok(());
    }
    Err(format!(
        "[EXPORT][SECURITY] 目标目录非空且不含导出标记 {}，拒绝向该目录导出: {}",
        EXPORT_MARKER,
        dest.display()
    ))
}

#[derive(Serialize)]
pub struct ExportResult {
    pub dir: String,
    pub categories: usize,
    pub files: usize,
    pub errors: Vec<String>,
}

/// 清洗不适合做文件名的字符（Obsidian 兼容：Windows 非法字符 + 保留字符集）。
fn sanitize_filename(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c => c,
        })
        .collect();
    cleaned.trim().trim_end_matches(['.', ' ']).to_string()
}

#[derive(Clone)]
struct ExportRow {
    id: i64,
    code: String,
    title: String,
    summary: String,
    body_md: String,
    got: bool,
    starred: bool,
    /// 阶段 F 的三态掌握度（new/learning/mastered）。
    /// ★ N3（Cycle 53）：**它不能取代 `got`** —— 按拍板 #7，`mastered → got=1`，
    /// 但回退到 new/learning **不清 got**（got 表"曾经掌握过"这个学习记录语义）。
    /// 所以两者都导出：`got` = 曾掌握，`mastery` = 当前状态。原先只导出 got，
    /// 于是 learning 与 new 在 Obsidian 里无法区分 —— 信息在导出这一步被压平了。
    mastery: String,
    path_label: String,
    parent_code: Option<String>,
}

/// 阶段 G：取某卡的 confirmed 显式关系（出向 + 入向，obsidian frontmatter relations 用）。
fn export_relations(
    conn: &rusqlite::Connection,
    kid: i64,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(NULLIF(d.title, ''), d.code), e.rel_type
         FROM graph_edge e JOIN knowledge d ON d.id = e.dst_id
         WHERE e.src_id = ?1 AND e.status = 'confirmed'
         UNION ALL
         SELECT COALESCE(NULLIF(s.title, ''), s.code), e.rel_type
         FROM graph_edge e JOIN knowledge s ON s.id = e.src_id
         WHERE e.dst_id = ?1 AND e.status = 'confirmed'",
    )?;
    let rows = stmt
        .query_map(params![kid], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// 内部实现（接收 db，便于单测直传内存库；tauri 命令经 global 包装）。
pub fn export_knowledge_inner(db: &crate::db::Db, only: Option<String>) -> Result<ExportResult, String> {
    let conn = db.conn.lock();

    // 1) 拉全量（含父编号用于双链；阶段 F：新体系存量过滤 —— 只导出 id > baseline 的新卡）
    let baseline = crate::knowledge::baseline_id(&conn);
    let mut stmt = conn
        .prepare(
            "SELECT k.id, k.code, k.title, k.summary, k.body_md, k.got, k.starred,
                    COALESCE(NULLIF(p.label, ''), p.kind) AS p_label,
                    k.depth, pc.code, COALESCE(k.mastery, '')
             FROM knowledge k
             JOIN path p ON p.id = k.path_id
             LEFT JOIN knowledge pc ON pc.id = k.parent_id
             WHERE k.id > ?1
               -- 学科卡是应用自带的说明，不算用户的记忆库内容，不导出
               AND k.path_id NOT IN (SELECT id FROM path WHERE path_key = 'subject')
             ORDER BY k.code",
        )
        .map_err(|e| format!("导出查询失败: {e}"))?;
    let rows: Vec<(i64, String, String, String, String, bool, bool, String, i64, Option<String>, String)> = stmt
        .query_map(params![baseline], |r| {
            Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?,
            ))
        })
        .map_err(|e| format!("导出读取失败: {e}"))?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("导出遍历失败: {e}"))?;

    let data: Vec<ExportRow> = rows
        .into_iter()
        .map(|(id, code, title, summary, body_md, got, starred, path_label, _depth, parent_code, mastery)| ExportRow {
            id,
            code,
            title,
            summary,
            body_md,
            got,
            starred,
            mastery,
            path_label,
            parent_code,
        })
        .collect();

    // 2) 目标目录（外部 only 参数 > env 兜底）
    let dest: PathBuf = match only {
        Some(d) if !d.trim().is_empty() => PathBuf::from(d.trim()),
        _ => crate::kmp_dirs::export_dir(),
    };

    // 保留旧批次和手工放入的资料。独占创建批次目录，避免同一秒导出互相覆盖。
    assert_safe_export_dir(&dest)?;
    fs::create_dir_all(&dest).map_err(|e| format!("创建导出目录失败: {e}"))?;
    match fs::File::create_new(dest.join(EXPORT_MARKER)) {
        Ok(mut marker) => {
            use std::io::Write;
            marker.write_all("KMP 知识导出目录\n".as_bytes())
                .map_err(|e| format!("写入导出标记失败: {e}"))?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("创建导出标记失败: {e}")),
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let mut batch = 1;
    let dest = loop {
        let dir = dest.join(format!("KMP-{stamp}-{batch}"));
        match fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => batch += 1,
            Err(e) => return Err(format!("创建本次导出目录失败: {e}")),
        }
    };

    // 4) 分类目录 + 文件写入
    let mut categories = std::collections::BTreeSet::new();
    let mut errors: Vec<String> = Vec::new();
    let mut files = 0usize;
    // code → 标题 映射（双链指向父文件用；文件名统一「code 标题.md」保证唯一，Obsidian 链接同格式）
    let code_title: std::collections::HashMap<String, String> = data
        .iter()
        .map(|r| (r.code.clone(), sanitize_filename(&r.title)))
        .collect();

    for row in &data {
        let cat = sanitize_filename(&row.path_label);
        let cat_dir = if cat.is_empty() { dest.clone() } else { dest.join(&cat) };
        if row.code.is_empty() || sanitize_filename(&row.code) != row.code {
            errors.push(format!("{}: 编号不能用于文件名", row.title));
            continue;
        }
        if let Err(e) = fs::create_dir_all(&cat_dir) {
            errors.push(format!("{}: {e}", cat_dir.display()));
            continue;
        }
        categories.insert(cat.clone());

        // 文件名：编号 + 标题（编号唯一，天然避免覆盖/同名双链歧义）
        let base = sanitize_filename(&row.title);
        let name = if base.is_empty() { format!("kmp-{}", row.code) } else { format!("{} {}", row.code, base) };
        let fname = format!("{name}.md");

        let mut md = String::new();
        // YAML frontmatter
        md.push_str("---\n");
        md.push_str(&format!("code: \"{}\"\n", row.code));
        md.push_str(&format!("title: \"{}\"\n", row.title.replace('"', "\\\"")));
        md.push_str(&format!("summary: \"{}\"\n", row.summary.replace('"', "\\\"")));
        md.push_str(&format!("got: {}\n", row.got));
        // ★ N3（Cycle 53）：三态掌握度与 `got` **并存**，不是取代 ——
        //   `got` 表"曾掌握过"（学习记录语义，回退不清），`mastery` 表"当前状态"。
        //   原先只导出 got，会把 learning 与 new 压平成同一种，信息在导出这一步丢失。
        md.push_str(&format!("mastery: \"{}\"\n", row.mastery));
        md.push_str(&format!("starred: {}\n", row.starred));
        md.push_str(&format!("path: \"{}\"\n", row.path_label.replace('"', "\\\"")));
        md.push_str("---\n\n");
        // 阶段 G：显式关系写 frontmatter relations（与旧联想页 get_relations schema 兼容：对象数组 [{to,type}]）
        match export_relations(&conn, row.id) {
            Ok(rels) if !rels.is_empty() => {
                md.push_str("relations:\n");
                for (title, rt) in rels {
                    md.push_str(&format!("  - to: \"{}\"\n    type: {}\n", title.replace('"', "\\\""), rt));
                }
                md.push('\n');
            }
            _ => {}
        }
        // 正文
        md.push_str(&format!("# {}\n\n", row.title));
        if !row.summary.is_empty() {
            md.push_str(&format!("> {}\n\n", row.summary));
        }
        if !row.body_md.trim().is_empty() {
            md.push_str(row.body_md.trim());
            md.push('\n');
        } else {
            md.push_str("（该知识暂无正文）\n");
        }
        // 双链：父 → 子（Obsidian [[code 标题]] 链接，文件名一致 → 图谱可连）
        if let Some(ref pc) = row.parent_code {
            if !pc.is_empty() && pc != &row.code {
                let parent_name = code_title
                    .get(pc)
                    .map(|t| {
                        if t.is_empty() { format!("kmp-{pc}") } else { format!("{pc} {t}") }
                    })
                    .unwrap_or_else(|| format!("kmp-{pc}"));
                md.push_str(&format!("\n- 父级：[[{parent_name}]]\n"));
            }
        }

        // 原子写入（复用 vault_io 原子通道；导出目录非生产写卡清单，仍走通用原子写）
        let path = cat_dir.join(&fname);
        if path.exists() {
            errors.push(format!("{}: 文件名重复", path.display()));
            continue;
        }
        crate::log(&format!("[EXPORT] 写入 {}", path.display()));
        if let Err(e) = crate::vault_io::atomic_write_generic(&path, &md, "---") {
            errors.push(format!("{}: {e}", path.display()));
            continue;
        }
        files += 1;
    }

    let result = ExportResult {
                dir: dest.display().to_string(),
                categories: categories.len(),
                files,
                errors,
            };
            crate::log(&format!(
                "[EXPORT] 完成 dir={} categories={} files={} errors={}",
                result.dir, result.categories, result.files, result.errors.len()
            ));
            Ok(result)
}

/// 知识导出（tauri 命令）。外部可指定目标目录（KMP_EXPORT_DIR 兜底）；默认 %LOCALAPPDATA%\kmp\export。
#[tauri::command]
pub fn export_knowledge(only: Option<String>) -> Result<ExportResult, String> {
    let db = global().ok_or("数据库未初始化")?;
    export_knowledge_inner(db, only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{migrations::migrate, open_in_memory};
    use crate::knowledge::{insert_knowledge, KnowledgeMeta};

    fn seed() -> crate::db::Db {
        let db = open_in_memory().expect("内存库");
        migrate(&db.conn.lock()).expect("迁移");
        let m = |t: &str, body: &str| KnowledgeMeta {
            title: t.into(),
            summary: "一句话简介".into(),
            body_md: body.into(),
        };
        let top = insert_knowledge(&db, "export-t", None, &m("Rust 所有权", "每个值同一时刻只有一个所有者。")).unwrap();
        let _sub = insert_knowledge(&db, "export-t", Some(top), &m("借用检查器", "编译期校验借用是否合法。")).unwrap();
        db
    }

    #[test]
    fn sanitize_rejects_illegal_chars() {
        assert_eq!(sanitize_filename("a/b:c*d"), "a_b_c_d");
        assert_eq!(sanitize_filename("正常标题"), "正常标题");
        assert_eq!(sanitize_filename("  x.  "), "x");
    }

    #[test]
    fn export_writes_obsidian_compatible_md() {
        let db = seed();
        let dir = std::env::temp_dir().join(format!("kmp-export-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let r = export_knowledge_inner(&db, Some(dir.to_string_lossy().into_owned())).expect("导出");
        assert_eq!(r.files, 2, "应导出 2 条知识");
        assert_eq!(r.categories, 1, "1 个分类目录");
        assert!(fs::metadata(&dir).is_ok(), "导出目录存在");
        // frontmatter + 标题可被 Obsidian 解析
        let mut md_files: Vec<PathBuf> = Vec::new();
        collect_md(&dir, &mut md_files);
        assert_eq!(md_files.len(), 2, "2 个 .md 文件");
        let content = fs::read_to_string(&md_files[0]).unwrap();
        assert!(content.starts_with("---\n"), "YAML frontmatter 开头");
        assert!(content.contains("code:"), "含编号字段");
        assert!(content.contains("# "), "含一级标题");
        assert!(content.contains("每个值同一时刻只有一个所有者"), "正文写入");
        // ★ N3（Cycle 53）：三态掌握度必须出现在 frontmatter 里，且与 got **并存**。
        //   这两条断言是**可证伪**的 —— 把 export.rs 里的 mastery 行删掉即失败。
        assert!(content.contains("mastery:"), "frontmatter 应含 mastery（当前状态）");
        assert!(content.contains("got:"), "frontmatter 仍保留 got（曾掌握过）");
        fs::write(dir.join("我的备注.txt"), "保留").unwrap();
        let next = export_knowledge_inner(&db, Some(dir.display().to_string())).unwrap();
        assert_ne!(r.dir, next.dir);
        assert_eq!(next.files, 2);
        assert_eq!(fs::read_to_string(dir.join("我的备注.txt")).unwrap(), "保留");
        assert_eq!(fs::read_to_string(&md_files[0]).unwrap(), content);
        db.conn.lock().execute("UPDATE knowledge SET code='bad/code' WHERE id=(SELECT MIN(id) FROM knowledge)", []).unwrap();
        let partial = export_knowledge_inner(&db, Some(dir.display().to_string())).unwrap();
        assert_eq!((partial.files, partial.errors.len()), (1, 1));
        assert_eq!(fs::read_to_string(&md_files[0]).unwrap(), content);
        let _ = fs::remove_dir_all(&dir);
    }

    fn collect_md(dir: &PathBuf, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    collect_md(&p, out);
                } else if p.extension().map(|x| x == "md").unwrap_or(false) {
                    out.push(p);
                }
            }
        }
    }

    /// P0-0 回归守卫：导出会 `remove_dir_all` 目标目录，而该路径来自 Tauri 命令
    /// `export_knowledge(only)` 与 CLI `kmp-cli export --dir`（**不可信**）。
    /// 改动前是 `PathBuf::from(d.trim())` 直接用，零校验 →
    /// `kmp-cli export --dir "C:\Users\<u>\Documents"` 会递归删除用户的 Documents。
    #[test]
    fn export_dir_guard_rejects_unsafe_targets() {
        let base = std::env::temp_dir().join(format!("kmp-p0zero-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("建临时目录");

        // ① 相对路径 → 拒绝
        assert!(
            assert_safe_export_dir(Path::new("relative/dir")).is_err(),
            "相对路径必须拒绝"
        );

        // ② 盘符根 / 盘符顶层 → 拒绝（最危险的输入：remove_dir_all("C:\\")）
        #[cfg(windows)]
        {
            assert!(
                assert_safe_export_dir(Path::new(r"C:\")).is_err(),
                "盘符根必须拒绝"
            );
            assert!(
                assert_safe_export_dir(Path::new(r"C:\Users")).is_err(),
                "盘符顶层必须拒绝"
            );
        }

        // ③ 不存在 → 放行（新建场景，无数据可删）
        assert!(
            assert_safe_export_dir(&base.join("fresh-export")).is_ok(),
            "不存在的目录应放行"
        );

        // ④ 空目录 → 放行（无内容可丢）
        let empty = base.join("empty-export");
        fs::create_dir_all(&empty).expect("建空目录");
        assert!(assert_safe_export_dir(&empty).is_ok(), "空目录应放行");

        // ⑤ 含归属标记 → 放行（本应用上次导出的目录，可安全重建）
        let marked = base.join("marked-export");
        fs::create_dir_all(&marked).expect("建标记目录");
        fs::write(marked.join(EXPORT_MARKER), "x").expect("写标记");
        assert!(
            assert_safe_export_dir(&marked).is_ok(),
            "含导出标记的目录应放行"
        );

        // ⑥ ★核心回归：非空且无标记 → 拒绝。这正是「用户目录被递归删除」的那条路径。
        let user_data = base.join("fake-Documents");
        fs::create_dir_all(&user_data).expect("造用户目录");
        fs::write(user_data.join("重要论文.docx"), "不可再生内容").expect("造用户文件");
        let e = assert_safe_export_dir(&user_data).expect_err("非空且无标记的目录必须拒绝");
        assert!(
            e.contains("拒绝向该目录导出"),
            "错误信息应说明拒绝原因，实际: {e}"
        );
        assert!(
            user_data.join("重要论文.docx").exists(),
            "被拒绝后用户文件必须完好无损"
        );

        let _ = fs::remove_dir_all(&base);
    }
}