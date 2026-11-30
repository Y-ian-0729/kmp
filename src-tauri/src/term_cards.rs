// 派生概念卡（V15 · 知识图谱地基）
//
// 做什么：多关键词圈选时，除了主卡再生成 **≤N 张单关键词卡**，
// 每张只有一句话解释。图谱里这些卡天然是「概念」的载体 —— 同一概念的卡会汇聚到它。
//
// 为什么必须有：master 设计的图谱是「卡片网络」，连线理由是概念。
// 但**只有主卡**的话，两个都提到 CPU 的卡之间没有共同节点可汇聚，
// 只能在两卡之间直接连一条线（N² 条）；有了概念卡，线变成「卡→概念→卡」（线性）。
//
// 三条硬规则（master 拍板）：
//   ① 单关键词圈选 **不派生** —— 主卡本身就是那个词的解释，再生成一张是重复卡
//   ② 多关键词派生 **≤5 张**，且**排除主卡自己的主题词**
//   ③ 已存在同名词卡 **复用**，不重复创建
//
// ⚠ 一句话解释从哪来：判读的 `terms` 现在带 gloss（模型顺带给出的一句话），
//   复用主卡这一次调用的产出 —— **不再为每个词单独发一次请求**（那才是真正的浪费：5 倍往返）。

use crate::db::Db;

/// 一次派生的上限（master：「不超过 5 个」）。
pub const MAX_TERM_CARDS: usize = 5;

/// 概念卡统一用的 `origin`（区别于手写卡与学习区点读卡）。
pub const TERM_CARD_ORIGIN: &str = "term";

/// 词卡落库用的 `path_key`（与 `concept.rs::spawn_term_cards` 同一个）。
///
/// 抽成常量是防"两处各写一遍字符串"—— 一旦有边写错，`write_missing_term_files`
/// 就会扫不到任何词卡，表现成"补写功能静默不干活"，比报错更难查。
pub const TERM_PATH_KEY: &str = "capture:term";

/// 一个概念词 + 它的一句话解释。
#[derive(Debug, Clone)]
pub struct TermSeed {
    pub term: String,
    /// 一句话解释；模型没给时为空串（词卡正文会退化成"待补"）。
    pub gloss: String,
    /// 4 位学科代号（V16 · 2026-10-21）；空串 = 模型没给 / 不在清单内。
    /// 落到 `knowledge.domains`，让词卡在图上有学科归属。
    pub domain: String,
}

/// 挑出要派生的概念词。
///
/// `topic_hint` = 主卡自己的主题词（**必须排除**，否则「什么是六晶相格」会再生成一张同名词卡）。
/// 返回已去重、已排除、已截断到 `MAX_TERM_CARDS` 的列表。
pub fn pick_seeds(
    terms: &[TermSeed],
    topic_hint: &str,
    existing_titles: &[String],
) -> Vec<TermSeed> {
    use crate::concept::normalize;

    let hint = normalize(topic_hint);
    let existing: Vec<String> = existing_titles.iter().map(|t| normalize(t)).collect();

    let mut out: Vec<TermSeed> = Vec::new();
    for t in terms {
        let term = t.term.trim();
        if term.is_empty() {
            continue;
        }
        let n = normalize(term);
        if n.is_empty() {
            continue;
        }
        // ② 排除主卡自己的主题词
        if !hint.is_empty() && n == hint {
            continue;
        }
        // ③ 已有同名概念卡 ⇒ 复用（不重复创建）
        if existing.iter().any(|e| *e == n) {
            continue;
        }
        // 同一次派生里也要去重（模型偶尔给重复项）
        if out.iter().any(|o| normalize(&o.term) == n) {
            continue;
        }
        out.push(TermSeed {
            term: term.to_string(),
            gloss: t.gloss.trim().to_string(),
            domain: t.domain.trim().to_string(),
        });
        if out.len() >= MAX_TERM_CARDS {
            break;
        }
    }
    out
}

/// 盘点并补建"多词卡里有、但库里没有对应词卡"的那些词（指令一百零五 · 阶段 5）。
///
/// 为什么需要它：实测库里 1694「滑移系统与Schmid定律」带 4 个关键词，
/// 其中 `多滑移` **没有对应的单关键词卡**；1699「参考面的变化」带 4 个，
/// 其中 `塑性变形` 也没有。缺了这两张词卡，这两条关系在图上是断的 ——
/// 多词卡只连它的词卡，可词卡根本不存在。
///
/// 幂等：已经有的（标题等于该词，归一后比较）直接跳过，重复跑不会多造。
pub fn ensure_missing_terms(db: &Db) -> Vec<String> {
    use crate::concept::normalize;

    let (cards, existing): (Vec<(i64, String, String, String)>, Vec<String>) = {
        let conn = db.conn.lock();
        // 标题 → 归一化后的集合，用来判"这张词卡已经有了"
        let mut existing: Vec<String> = Vec::new();
        if let Ok(mut st) = conn.prepare("SELECT title FROM knowledge") {
            if let Ok(it) = st.query_map([], |r| r.get::<_, String>(0)) {
                existing = it.filter_map(|x| x.ok()).map(|t| normalize(&t)).collect();
            }
        }
        // 多关键词卡：keywords 是 JSON 数组文本，长度 > 1 的才关心
        let mut rows: Vec<(i64, String, String, String)> = Vec::new();
        if let Ok(mut st) = conn.prepare(
            "SELECT id, COALESCE(title,''), COALESCE(keywords,''), COALESCE(domains,'')
             FROM knowledge WHERE COALESCE(keywords,'') <> '' ORDER BY id",
        ) {
            if let Ok(it) = st.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            }) {
                rows = it.filter_map(|x| x.ok()).collect();
            }
        }
        (rows, existing)
    };

    let mut created: Vec<String> = Vec::new();
    let mut known = existing;

    for (kid, _title, kw_raw, dom_raw) in cards {
        let kws: Vec<String> = serde_json::from_str::<Vec<String>>(&kw_raw).unwrap_or_default();
        if kws.len() < 2 {
            continue;
        }
        let domain = serde_json::from_str::<Vec<String>>(&dom_raw)
            .unwrap_or_default()
            .into_iter()
            .find(|d| kmp_judge::domains::is_valid_domain(d))
            .unwrap_or_default();

        for kw in kws {
            let term = kw.trim().to_string();
            if term.is_empty() {
                continue;
            }
            let n = normalize(&term);
            if n.is_empty() || known.iter().any(|k| *k == n) {
                continue;
            }
            // 造一张最小可用的词卡：标题=词，正文一句"待补"。
            // 不能留空正文，卡片详情页会是一片空白；也不能编造解释（不许编造）。
            let gloss = format!("{}：由多关键词卡片自动补建，解释待补充。", term);
            let mut meta = crate::knowledge::derive_meta(&gloss, "", &[]);
            meta.title = term.clone();
            meta.summary = gloss.chars().take(60).collect();
            meta.body_md = format!("{}\n", gloss);
            match crate::knowledge::insert_knowledge(db, TERM_PATH_KEY, None, &meta) {
                Ok(new_kid) => {
                    let _ = crate::knowledge::set_keywords(db, new_kid, &[term.clone()]);
                    if !domain.is_empty() {
                        let _ = crate::knowledge::set_domains(db, new_kid, &[domain.clone()]);
                    }
                    crate::log(&format!(
                        "[TERM_CARD] 盘点补建 词={} 来源母卡={} 新卡={}",
                        term, kid, new_kid
                    ));
                    created.push(term.clone());
                    known.push(n);
                }
                Err(e) => {
                    crate::log(&format!("[TERM_CARD] 补建失败 词={} 母卡={} err={}", term, kid, e));
                }
            }
        }
    }

    if !created.is_empty() {
        crate::log(&format!(
            "[TERM_CARD] 盘点补建完成 共 {} 张：{}",
            created.len(),
            created.join("、")
        ));
    }
    created
}

/// 一张「只落了库、可能还没落盘」的词卡。
#[derive(Debug, Clone)]
pub(crate) struct TermFileRow {
    pub kid: i64,
    pub code: String,
    pub title: String,
    /// 写进卡片文件的正文（`knowledge.body_md`；为空时退回一句"待补充"）。
    pub body: String,
}

/// 从候选里挑出**磁盘上还没有文件**的那些。
///
/// 抽成纯函数是为了能单测：真跑时"有没有文件"靠
/// `vault_io::find_card_path_by_code`（会扫目录 + 解析 frontmatter），
/// 测试里换成闭包即可，不必真建 vault。
pub(crate) fn filter_missing_files<F>(rows: Vec<TermFileRow>, exists: F) -> Vec<TermFileRow>
where
    F: Fn(&str) -> bool,
{
    rows.into_iter()
        .filter(|r| {
            if r.code.trim().is_empty() {
                return false; // 没 code 就定位不到文件，硬写只会造重名卡
            }
            !exists(&r.code)
        })
        .collect()
}

/// 把「库里已经有这张词卡、磁盘上却没有文件」的补写出来。
///
/// ── 为什么必须单独一个函数（2026-11-11 · 指令一百零六 丁）──────────────
/// `ensure_missing_terms` 在 `lib.rs` 的 L1987 就跑，而写卡通道
/// `card_writer::start_card_writer()` 要到 L2165 才启动 —— 那一刻
/// `card_writer::global_tx()` 还是 `None`，在那边发指令会全部丢掉。
/// 所以：那边只入库，这边在写卡线程起来之后再补文件。
///
/// 幂等：文件已存在的直接跳过；一张都不缺就只扫一遍目录、0 次写卡。
/// 范围：只处理 `path_key='capture:term'` 的词卡，**用户自己的卡一张不碰**。
/// 不编造：正文没有就用"解释待补充"的现有口径，绝不让模型现编。
pub fn write_missing_term_files(db: &Db) -> usize {
    let tx = match crate::card_writer::global_tx() {
        Some(t) => t,
        None => {
            crate::log("[TERM_CARD] 写卡通道未就绪，跳过补写卡片文件");
            return 0;
        }
    };

    // 一次性把词卡读出来（锁内只做 SQL，不碰磁盘、不发请求）
    let rows: Vec<TermFileRow> = {
        let conn = db.conn.lock();
        let mut out: Vec<TermFileRow> = Vec::new();
        if let Ok(mut st) = conn.prepare(
            "SELECT k.id, COALESCE(k.code,''), COALESCE(k.title,''), COALESCE(k.body_md,'')
             FROM knowledge k JOIN path p ON p.id = k.path_id
             WHERE p.path_key = ?1
             ORDER BY k.id",
        ) {
            if let Ok(it) = st.query_map([TERM_PATH_KEY], |r| {
                Ok(TermFileRow {
                    kid: r.get(0)?,
                    code: r.get(1)?,
                    title: r.get(2)?,
                    body: r.get(3)?,
                })
            }) {
                out = it.filter_map(|x| x.ok()).collect();
            }
        }
        out
    };
    if rows.is_empty() {
        return 0;
    }

    let missing = filter_missing_files(rows, |code| {
        crate::vault_io::find_card_path_by_code(code).is_some()
    });
    if missing.is_empty() {
        return 0;
    }

    let now_ms = chrono::Local::now().timestamp_millis();
    let mut written = 0usize;
    let mut names: Vec<String> = Vec::new();
    for row in missing {
        // 正文：库里那段；为空就退化成和 `ensure_missing_terms` 一样的一句话。
        // **不编造** —— 没有解释就老实写"待补充"。
        let body = if row.body.trim().is_empty() {
            format!("{}：由多关键词卡片自动补建，解释待补充。", row.title)
        } else {
            row.body.trim().to_string()
        };
        let cmd = crate::card_writer::CardCmd {
            verdict: body.clone(),
            // 去重指纹 = 词本身 ⇒ 与 `concept.rs::spawn_term_cards` 同一口径，
            // 天然幂等（L1 精确去重会挡住重复落盘）。
            evidence_text: row.title.clone(),
            evidence_source: "none".into(),
            ts: now_ms,
            window_label: None,
            bbox: None,
            // ★ 2026-11-27 修复：这里原来写死「{词}：解释待补充。」，即使库里
            //   有真解释（body 那句 gloss）也照样降级 ⇒ 卡片区一句话结论全成了
            //   「解释待补充」。与 `concept.rs::spawn_term_cards` 对齐：answer 用真解释。
            answer: Some(body.clone()),
            key_points: Vec::new(),
            source_quote: None,
            code: Some(row.code.clone()),
            title: Some(row.title.clone()),
            relations: Vec::new(),
            screenshot_path: None,
            evidence_quality: None,
            anchor: None,
            text_key: None,
            origin: Some(TERM_CARD_ORIGIN.to_string()),
            doc_ref: None,
        };
        if tx.send(cmd).is_err() {
            crate::log(&format!(
                "[TERM_CARD] 写卡通道已关闭，停止补写 词={}",
                row.title
            ));
            break;
        }
        crate::log(&format!(
            "[TERM_CARD] 补写卡片文件 词={} code={}",
            row.title, row.code
        ));
        names.push(row.title.clone());
        written += 1;
    }

    if written > 0 {
        crate::log(&format!(
            "[TERM_CARD] 补写卡片文件完成 共 {} 张：{}",
            written,
            names.join("、")
        ));
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: &str, g: &str) -> TermSeed {
        TermSeed { term: t.into(), gloss: g.into(), domain: String::new() }
    }

    /// 规则①②③ 各一条，外加上限截断。
    #[test]
    fn pick_seeds_obeys_the_three_rules() {
        let existing = vec!["内存".to_string()];
        let terms = vec![
            s("CPU", "中央处理器"),
            s("六晶相格", ""),     // 主卡自己的主题词 ⇒ 排除
            s("内存", ""),          // 已有概念卡 ⇒ 复用不重建
            s("cpu", ""),          // 与 CPU 同一条（大小写不同）
            s("GPU", ""),
            s("计算机", ""),
            s("缓存", ""),
            s("寄存器", ""),        // 超上限，被截断
        ];
        let got = pick_seeds(&terms, "六晶相格", &existing);

        let names: Vec<&str> = got.iter().map(|x| x.term.as_str()).collect();
        assert!(!names.contains(&"六晶相格"), "主卡主题词必须排除");
        assert!(!names.contains(&"内存"), "已有概念卡必须复用而非重建");
        assert!(!names.contains(&"cpu"), "大小写不同的同词要去重");
        assert_eq!(got.len(), MAX_TERM_CARDS, "超出上限要截断到 {}", MAX_TERM_CARDS);
        assert_eq!(got[0].gloss, "中央处理器", "一句话解释要带过来");
    }

    /// 单关键词圈选不派生（master 规则①）。
    #[test]
    fn single_term_yields_nothing() {
        let got = pick_seeds(&[s("六晶相格", "")], "六晶相格", &[]);
        assert!(got.is_empty(), "只有主卡自己的主题词 ⇒ 一张都不派生");
    }

    fn row(kid: i64, code: &str, title: &str) -> TermFileRow {
        TermFileRow {
            kid,
            code: code.into(),
            title: title.into(),
            body: format!("{title}：待补充。"),
        }
    }

    /// 指令一百零六 丁：只挑「磁盘上没有文件」的补写，已有的不重复写。
    #[test]
    fn filter_missing_files_picks_only_the_ones_without_a_file() {
        let rows = vec![
            row(1729, "0002000b", "多滑移"),
            row(1730, "0002000c", "塑性变形"),
            row(1695, "0001000f", "滑移系统"),
        ];
        // 假装「滑移系统」磁盘上已经有文件了
        let got = filter_missing_files(rows, |code| code == "0001000f");
        let titles: Vec<&str> = got.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, vec!["多滑移", "塑性变形"], "已经有文件的不该再补");
    }

    /// 没有 code 的词卡定位不到文件，硬写只会造出重名卡 ⇒ 必须跳过。
    #[test]
    fn filter_missing_files_skips_rows_without_code() {
        let rows = vec![row(1, "", "没编号的词"), row(2, "0002000d", "有编号的词")];
        let got = filter_missing_files(rows, |_| false);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "有编号的词");
    }

    /// 全部都有文件时 ⇒ 一个都不写（幂等的核心：第二次启动必须 0 次写卡）。
    #[test]
    fn filter_missing_files_is_empty_when_everything_exists() {
        let rows = vec![row(1729, "0002000b", "多滑移"), row(1730, "0002000c", "塑性变形")];
        let got = filter_missing_files(rows, |_| true);
        assert!(got.is_empty(), "一张都不缺 ⇒ 不该发任何写卡指令");
    }

    /// 词卡的 `path_key` 必须与 `concept.rs` 落库时用的那一个完全一致 ——
    /// 一旦不一致，`write_missing_term_files` 会扫到 0 行、补写功能静默失效。
    #[test]
    fn term_path_key_matches_the_one_used_when_inserting() {
        assert_eq!(TERM_PATH_KEY, "capture:term");
        assert_eq!(TERM_CARD_ORIGIN, "term");
    }
}
