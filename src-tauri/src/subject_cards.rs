// 学科卡（指令一百零七 · master m07121「学科点也应该是一张知识卡片」）
//
// ── 这是什么 ───────────────────────────────────────────────────────────
// 29 个学科（ISCED-F 2013）各一张**知识卡片**：标题 = 学科名、关键词 = 学科名、
// 正文 = 随包预置的一段介绍（`resources/subject-cards.json`）。
//
// 它是图谱里唯一允许「没有圈选关键词就存在」的节点 —— 但只在**下面真有卡片**时
// 才出现在图上（见 `graph.rs`）。卡片区 / 搜索 / 复习 / 导出 / 统计里一律不出现，
// 靠 `origin: "subject"` 这个标记排除。
//
// ── 为什么不复用普通卡的路 ─────────────────────────────────────────────
// 普通卡是「一次圈选 → 一次判读 → 一张卡」，本模块是「安装包里固定 29 段文本 →
// 启动时对齐进库」。两条路的幂等语义也不同：普通卡靠 evidence_text 去重，
// 这里靠 `code`（`ffff` 段）去重。所以单独一个模块，不往 card_writer 里掺。
//
// ── 编号为什么用 ffff 开头 ─────────────────────────────────────────────
// 现有编号是 `PATH(4hex)+ANSWER(4hex)+LEVEL(2hex)×n`，path 段由
// `meta.next_path_no` 单调递增分配（当前 0/1/2）。把学科卡固定在 `ffff` 段：
//   · 与任何会递增出来的 path 段都不撞（0xff 万次分配才可能摸到）；
//   · 一眼能看出"这是应用自带的卡"，排查日志时不用查表。
// 格式仍满足 `CodeId::parse`（8 位十六进制），所以任何按 code 工作的现有代码都不用改。

use crate::db::Db;
use rusqlite::params;
use std::path::Path;

/// 学科卡统一用的 `origin` 标记（区别于手写卡、圈选卡 `""`、概念卡 `"term"`、
/// 学习区点读卡 `"study"`）。
///
/// **这个值是"排除"的判据**：卡片区、搜索、复习、导出、统计都按它过滤。
/// 改它等于改排除逻辑，两处必须一起改（见 `vault_io::is_subject_origin`）。
pub const SUBJECT_ORIGIN: &str = "subject";

/// 学科卡专用的 path_key（`path` 表里那一行）。
pub const SUBJECT_PATH_KEY: &str = "subject";

/// 学科卡专用的 path_no（4 位十六进制）。
pub const SUBJECT_PATH_NO: &str = "ffff";

/// 学科卡 code 的前缀：`ffff` + 学科代号（如 `ffff0001` / `ffff0104`）。
pub const SUBJECT_CODE_PREFIX: &str = "ffff";

/// `meta` 表里记录"这次灌的是哪一版正文"的键（值 = 内容哈希前 8 位）。
pub const META_VERSION_KEY: &str = "subject_cards_version";

/// 一张学科卡的随包数据。
#[derive(Debug, Clone)]
pub struct SubjectCard {
    /// 三位 ISCED 代号，如 `053`
    pub code: String,
    /// 官方中文名，如 `物理科学`
    pub name: String,
    /// 正文（纯段落，来自第七版定稿）
    pub text: String,
}

/// 灌库 + 落盘的结果。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadReport {
    /// 随包文件里读到的学科数
    pub total: usize,
    /// 这次新插入的卡片行数
    pub inserted: usize,
    /// 这次更新了正文（文本变了）的行数
    pub updated: usize,
    /// 已存在且内容一致、直接跳过
    pub skipped: usize,
    /// 这次新写出的 `.md` 文件数
    pub wrote_files: usize,
    /// 内容哈希（前 8 位）
    pub version: String,
}

/// 从 JSON 文本解析学科卡数据。
///
/// 结构：`{"001": {"name": "基础课程", "text": "……"}, "002": {...}}`
///
/// 代号必须过 29 类白名单（`is_valid_domain`）—— 文件被谁改坏了也不许进脏数据。
/// 正文为空 / 名字为空的条目直接丢掉（不写半张卡）。
pub fn parse(raw: &str) -> Result<Vec<SubjectCard>, String> {
    let doc: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_str(raw).map_err(|e| format!("学科卡 JSON 解析失败: {e}"))?;
    let mut out = Vec::new();
    for (code, v) in doc.iter() {
        let code = code.trim();
        if !kmp_judge::domains::is_valid_domain(code) {
            continue;
        }
        let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if text.is_empty() {
            continue;
        }
        // 名字以官方名为准；文件里写的不一致就丢掉文件里那份（防止两份数据打架）
        let name = kmp_judge::domains::domain_name(code).unwrap_or(&name).to_string();
        out.push(SubjectCard { code: code.to_string(), name, text });
    }
    out.sort_by(|a, b| a.code.cmp(&b.code));
    Ok(out)
}

/// 内容哈希（FNV-1a 64 位，取前 8 位 hex）—— 与 `domain_tree::content_hash` 同算法，
/// 不引新依赖。用途只有一个：判断"随包正文变了没有"。
pub fn content_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:016x}", h)[..8].to_string()
}

fn stored_version(conn: &rusqlite::Connection) -> String {
    conn.query_row(
        "SELECT value FROM meta WHERE key = ?1",
        params![META_VERSION_KEY],
        |r| r.get::<_, String>(0),
    )
    .unwrap_or_default()
}

fn write_version(conn: &rusqlite::Connection, v: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta(key,value) VALUES (?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![META_VERSION_KEY, v],
    )?;
    Ok(())
}

/// 学科卡的 code：`ffff` + 三位代号补成 4 位十六进制。
///
/// 代号是 3 位十进制风格（`001`…`104`），而项目编号规则是
/// `PATH(4hex)+ANSWER(4hex)+LEVEL(2hex)×n`，**最短 8 位**。直接拼会得到 7 位的
/// `ffff053`，`CodeId::parse` 会拒。所以补齐成 4 位：
/// `053` → `ffff0053`、`104` → `ffff0104`、`001` → `ffff0001`。
pub fn code_of(domain: &str) -> String {
    let d = domain.trim();
    let n: u32 = d.parse().unwrap_or(0);
    format!("{SUBJECT_CODE_PREFIX}{:04}", n)
}

/// 取本学科名词树的根节点 id（`domain_tree` 里 `depth = 1` 那行）。
/// 找不到返回 None —— 树没灌成功时学科卡就不挂树（仍会画成孤点，不消失）。
fn tree_root_id(conn: &rusqlite::Connection, domain: &str) -> Option<i64> {
    conn.query_row(
        "SELECT id FROM domain_tree WHERE domain = ?1 AND depth = 1 LIMIT 1",
        params![domain],
        |r| r.get(0),
    )
    .ok()
}

/// 摘要：正文第一段的前 60 字（卡片列表、搜索摘要用）。
fn summary_of(text: &str) -> String {
    let first = text.split("\n\n").next().unwrap_or(text).trim();
    let n = first.chars().count();
    if n <= 60 {
        first.to_string()
    } else {
        first.chars().take(59).collect::<String>() + "…"
    }
}

/// 一张学科卡的 `.md` 内容（与普通卡同一个版式：`# 标题` → `> **关键词**` → 正文）。
///
/// ⚠ `origin: "subject"` 这一行是**排除判据的落点**，少了它这张卡就会漏进卡片区。
pub fn card_md(card: &SubjectCard) -> String {
    format!(
        "---\ntitle: \"{name}\"\ncode: \"{code}\"\nkeywords: [\"{name}\"]\norigin: \"{origin}\"\n---\n\n\
         > **关键词**：{name}\n\n{text}\n\n\
         > 这张说明由应用自带，不随圈选改变，也不能编辑。\n",
        name = card.name,
        code = code_of(&card.code),
        origin = SUBJECT_ORIGIN,
        text = card.text,
    )
}

/// 把随包学科卡灌进库，并把 `.md` 写到卡片目录。**幂等**。
///
/// 三种情况：
/// 1. 版本一样且 29 行都在 ⇒ 什么都不做（`inserted = 0`），只补写缺失的 `.md`；
/// 2. 版本变了 / 有缺行 ⇒ 逐条 upsert（按 `code` 定位），文本变了的更新正文；
/// 3. 文件读不到 / JSON 坏 ⇒ 返回 Err，调用方记日志后关闭功能（**不动库**）。
///
/// ⚠ 只增改 `path_key = 'subject'` 的卡，**绝不碰任何别的卡片行**。
pub fn load_bundled(db: &Db, path: &Path) -> Result<LoadReport, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("读取学科卡失败（{}）: {e}", path.display()))?;
    let raw = String::from_utf8(bytes.clone())
        .map_err(|e| format!("学科卡文件不是合法 UTF-8: {e}"))?;
    let cards = parse(&raw)?;
    if cards.is_empty() {
        return Err("学科卡文件里没有任何有效条目".to_string());
    }
    let version = content_hash(&bytes);
    let mut rep = LoadReport {
        total: cards.len(),
        version: version.clone(),
        ..Default::default()
    };

    let conn = db.conn.lock();

    // ① path 行必须先在（`knowledge.path_id` 是 NOT NULL 外键）。
    conn.execute(
        "INSERT OR IGNORE INTO path(path_no, path_key, kind, label)
         VALUES (?1, ?2, 'subject', '学科卡')",
        params![SUBJECT_PATH_NO, SUBJECT_PATH_KEY],
    )
    .map_err(|e| format!("登记学科卡 path 失败: {e}"))?;
    let path_id: i64 = conn
        .query_row(
            "SELECT id FROM path WHERE path_key = ?1",
            params![SUBJECT_PATH_KEY],
            |r| r.get(0),
        )
        .map_err(|e| format!("读取学科卡 path 失败: {e}"))?;

    let same_version = stored_version(&conn) == version;
    let now_ms = chrono::Local::now().timestamp_millis();

    for card in cards.iter() {
        let code = code_of(&card.code);
        let summary = summary_of(&card.text);
        let root = tree_root_id(&conn, &card.code);
        // 学科卡住在"本学科树根"上；树没灌成功就留 0（待落位，不影响它作为锚点）
        let tree_node_id = root.unwrap_or(0);

        let existing: Option<(i64, String)> = conn
            .query_row(
                "SELECT id, COALESCE(body_md,'') FROM knowledge WHERE code = ?1",
                params![code],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();

        match existing {
            None => {
                conn.execute(
                    "INSERT INTO knowledge(code, path_id, parent_id, depth, title, summary, body_md,
                                           got, starred, created_at, updated_at, keywords, domains, tree_node_id)
                     VALUES (?1, ?2, NULL, 0, ?3, ?4, ?5, 0, 0, ?6, ?6, ?7, ?8, ?9)",
                    params![
                        code,
                        path_id,
                        card.name,
                        summary,
                        card.text,
                        now_ms,
                        format!("[\"{}\"]", card.name),
                        format!("[\"{}\"]", card.code),
                        tree_node_id
                    ],
                )
                .map_err(|e| format!("学科卡落库失败（{}）: {e}", card.name))?;
                rep.inserted += 1;
            }
            Some((kid, body)) => {
                // 正文变了就更新；没变就跳过（省一次写）。
                // 标题/摘要也一起对齐 —— 学科名以 `domains.rs` 为准，随包文件改了名要跟上。
                if body.trim() != card.text.trim() || !same_version {
                    conn.execute(
                        "UPDATE knowledge SET title=?1, summary=?2, body_md=?3, updated_at=?4,
                                             keywords=?5, domains=?6, tree_node_id=?7
                         WHERE id=?8",
                        params![
                            card.name,
                            summary,
                            card.text,
                            now_ms,
                            format!("[\"{}\"]", card.name),
                            format!("[\"{}\"]", card.code),
                            tree_node_id,
                            kid
                        ],
                    )
                    .map_err(|e| format!("学科卡更新失败（{}）: {e}", card.name))?;
                    rep.updated += 1;
                } else {
                    rep.skipped += 1;
                }
                // 树根可能后来才灌进来 —— 老的没挂上就补一次。
                if tree_node_id > 0 {
                    let cur: i64 = conn
                        .query_row(
                            "SELECT COALESCE(tree_node_id, 0) FROM knowledge WHERE id = ?1",
                            params![kid],
                            |r| r.get(0),
                        )
                        .unwrap_or(0);
                    if cur != tree_node_id {
                        let _ = conn.execute(
                            "UPDATE knowledge SET tree_node_id = ?1 WHERE id = ?2",
                            params![tree_node_id, kid],
                        );
                    }
                }
            }
        }
    }

    write_version(&conn, &version).map_err(|e| format!("写入学科卡版本失败: {e}"))?;
    Ok(rep)
}

/// 把学科卡写成 `.md`。`only_missing = true` 时只补写缺的文件（启动时的快路径）。
///
/// 返回实际写出的文件数。单个文件失败只记日志、不影响其它文件 ——
/// 29 张里坏 1 张不该让整个功能塌掉。
pub fn write_md_files(cards: &[SubjectCard], only_missing: bool) -> usize {
    let dir = crate::vault_io::cards_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        crate::log(&format!("[SUBJECT] 卡片目录创建失败 {}: {e}", dir.display()));
        return 0;
    }
    let mut wrote = 0usize;
    for card in cards.iter() {
        // 文件名就用学科名（与普通卡一致：文件名 = 标题）
        let path = dir.join(format!("{}.md", sanitize_stem(&card.name)));
        if only_missing && path.is_file() {
            continue;
        }
        // 已存在且内容一致 ⇒ 不重写（避免每次启动都动 mtime，卡片区的"更新于"会乱跳）
        if path.is_file() {
            if let Ok(old) = std::fs::read_to_string(&path) {
                if old == card_md(card) {
                    continue;
                }
            }
        }
        match crate::vault_io::atomic_write_card(&path, &card_md(card)) {
            Ok(()) => wrote += 1,
            Err(e) => crate::log(&format!(
                "[SUBJECT] 写入学卡片文件失败 {}: {e}",
                path.display()
            )),
        }
    }
    wrote
}

/// 文件名用的标题清理（与 `card_writer::sanitize_stem` 同口径，但不跨模块引私有函数）。
/// 去掉 Windows 文件名非法字符，压缩空白。
fn sanitize_stem(title: &str) -> String {
    let mut s = String::with_capacity(title.len());
    for ch in title.chars() {
        if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            s.push('_');
        } else if ch == '\n' || ch == '\r' || ch == '\t' {
            s.push(' ');
        } else {
            s.push(ch);
        }
    }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim().to_string();
    if s.is_empty() {
        "学科卡".to_string()
    } else {
        s
    }
}

/// **启动入口**：找随包文件 → 灌库 → 补写缺失的 `.md`。
///
/// 永不返回 Err —— 失败只是让学科卡功能关掉，图谱照常（找不到就还是老样子）。
pub fn bootstrap(db: &Db) -> Option<LoadReport> {
    let path = match crate::kmp_dirs::subject_cards_path() {
        Some(p) => p,
        None => {
            crate::log("[SUBJECT] 未找到随包学科卡（resources/subject-cards.json），学科卡功能关闭");
            return None;
        }
    };
    let t0 = std::time::Instant::now();
    match load_bundled(db, &path) {
        Ok(mut rep) => {
            // ② 写 `.md`（卡片详情走 `get_card` 读文件，没有文件就点不开）。
            // ⚠ 单独一步、**不在 `load_bundled` 里** —— 单测要跑 `load_bundled`，
            //   绝不能顺手往用户的真实卡片目录里写文件（曾经因此在 `cargo test`
            //   里互相抢锁报 `os error 32`，还会污染用户数据）。
            rep.wrote_files = match std::fs::read_to_string(&path) {
                Ok(raw) => match parse(&raw) {
                    Ok(cards) => write_md_files(&cards, false),
                    Err(_) => 0,
                },
                Err(_) => 0,
            };
            crate::log(&format!(
                "[SUBJECT] 随包学科卡已载入 学科={} 新增={} 更新={} 跳过={} 写文件={} 耗时={}ms version={} path={}",
                rep.total,
                rep.inserted,
                rep.updated,
                rep.skipped,
                rep.wrote_files,
                t0.elapsed().as_millis(),
                rep.version,
                path.display()
            ));
            Some(rep)
        }
        Err(e) => {
            crate::log(&format!("[SUBJECT] 学科卡载入失败，功能关闭: {e}"));
            None
        }
    }
}

/// 数库里有多少张学科卡（状态查询 / 单测用）。
pub fn count_cards(db: &Db) -> i64 {
    let conn = db.conn.lock();
    conn.query_row(
        "SELECT COUNT(*) FROM knowledge WHERE path_id = (SELECT id FROM path WHERE path_key = ?1)",
        params![SUBJECT_PATH_KEY],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn write_tree(db: &Db) {
        // 只造两个学科的树根，够验证"学科卡挂到树根"。
        let conn = db.conn.lock();
        conn.execute(
            "INSERT INTO domain_tree(domain, parent_id, name, depth, path, source)
             VALUES ('053', NULL, '物理科学', 1, '053/物理科学', 'bundle')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO domain_tree(domain, parent_id, name, depth, path, source)
             VALUES ('061', NULL, '信息与通信技术', 1, '061/信息与通信技术', 'bundle')",
            [],
        )
        .unwrap();
    }

    fn sample_json() -> String {
        r#"{"053":{"name":"物理科学","text":"第一段讲它研究什么。\n\n第二段讲内部怎么组织。"},
            "061":{"name":"信息与通信技术","text":"信息学科的第一段。\n\n第二段。"},
            "999":{"name":"不存在的学科","text":"应该被丢掉。"}}"#
            .to_string()
    }

    fn temp_json(name: &str, body: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(name);
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn parse_keeps_only_whitelisted_codes() {
        let cards = parse(&sample_json()).unwrap();
        assert_eq!(cards.len(), 2, "999 不在 29 类白名单里，必须被丢掉");
        assert_eq!(cards[0].code, "053");
        assert_eq!(cards[1].code, "061");
        // 名字以官方名为准
        assert_eq!(cards[0].name, "物理科学");
    }

    #[test]
    fn code_is_ffff_prefixed_and_parsable() {
        assert_eq!(code_of("053"), "ffff0053");
        assert_eq!(code_of("104"), "ffff0104");
        assert!(code_of("053").starts_with(SUBJECT_CODE_PREFIX));
        // 必须满足项目统一的编号解析（8 位十六进制）
        assert!(crate::code::CodeId::parse(&code_of("053")).is_ok());
        // 学科卡段远高于任何会递增出来的 path 段（0/1/2 …）
        assert_eq!(crate::code::CodeId::parse(&code_of("053")).unwrap().path, 0xffff);
    }

    #[test]
    fn card_md_carries_origin_and_keywords() {
        let card = SubjectCard {
            code: "053".into(),
            name: "物理科学".into(),
            text: "第一段。\n\n第二段。".into(),
        };
        let md = card_md(&card);
        assert!(md.contains("origin: \"subject\""), "缺 origin 会漏进卡片区");
        assert!(md.contains("> **关键词**：物理科学"), "缺这一行卡头显示不出关键词");
        assert!(md.contains("code: \"ffff0053\""));
        // 正文里的两段必须原样在（不许被吃掉）
        assert!(md.contains("第一段。"));
        assert!(md.contains("第二段。"));
    }

    #[test]
    fn load_bundled_inserts_then_is_idempotent() {
        let db = open_in_memory().unwrap();
        write_tree(&db);
        let p = temp_json("_kmp_subject_t1.json", &sample_json());
        let r1 = load_bundled(&db, &p).unwrap();
        assert_eq!(r1.total, 2);
        assert_eq!(r1.inserted, 2, "首次应插入 2 张");
        assert_eq!(count_cards(&db), 2);
        let r2 = load_bundled(&db, &p).unwrap();
        assert_eq!(r2.inserted, 0, "第二次不该再插");
        assert_eq!(r2.skipped, 2, "内容没变应全部跳过");
        assert_eq!(count_cards(&db), 2);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn load_bundled_updates_text_when_content_changes() {
        let db = open_in_memory().unwrap();
        write_tree(&db);
        let p = temp_json(
            "_kmp_subject_t2.json",
            r#"{"053":{"name":"物理科学","text":"旧正文。"}}"#,
        );
        let r1 = load_bundled(&db, &p).unwrap();
        assert_eq!(r1.inserted, 1);
        std::fs::write(
            &p,
            r#"{"053":{"name":"物理科学","text":"新正文，讲得不一样。"}}"#,
        )
        .unwrap();
        let r2 = load_bundled(&db, &p).unwrap();
        assert_eq!(r2.updated, 1, "正文变了必须更新");
        assert_eq!(r2.inserted, 0, "不新增行");
        assert_eq!(count_cards(&db), 1, "仍是一张");
        let conn = db.conn.lock();
        let body: String = conn
            .query_row(
                "SELECT body_md FROM knowledge WHERE code = 'ffff0053'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(body.contains("新正文"));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn subject_card_hangs_on_tree_root_when_available() {
        let db = open_in_memory().unwrap();
        write_tree(&db);
        let root: i64 = {
            let conn = db.conn.lock();
            conn.query_row(
                "SELECT id FROM domain_tree WHERE domain='053' AND depth=1",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        let p = temp_json(
            "_kmp_subject_t3.json",
            r#"{"053":{"name":"物理科学","text":"正文。"}}"#,
        );
        load_bundled(&db, &p).unwrap();
        let conn = db.conn.lock();
        let tid: i64 = conn
            .query_row(
                "SELECT tree_node_id FROM knowledge WHERE code='ffff0053'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tid, root, "学科卡必须住在自己的树根上");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn bad_json_does_not_touch_the_table() {
        let db = open_in_memory().unwrap();
        write_tree(&db);
        let p = temp_json("_kmp_subject_t4.json", "{ 这不是合法 JSON ");
        assert!(load_bundled(&db, &p).is_err());
        assert_eq!(count_cards(&db), 0, "解析失败不许动库");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn sanitize_stem_strips_illegal_chars() {
        assert_eq!(sanitize_stem("物理科学"), "物理科学");
        assert_eq!(sanitize_stem("a/b:c*d?e"), "a_b_c_d_e");
        assert_eq!(sanitize_stem("  多   空格  "), "多 空格");
        assert_eq!(sanitize_stem(""), "学科卡");
    }

    #[test]
    fn summary_takes_first_paragraph_and_truncates() {
        let s = summary_of("第一段。\n\n第二段。");
        assert_eq!(s, "第一段。");
        let long = "很".repeat(100);
        let s2 = summary_of(&long);
        assert!(s2.chars().count() <= 60);
        assert!(s2.ends_with('…'));
    }
}
