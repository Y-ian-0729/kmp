//! 语言卡的落库与复习（阶段 6，2026-12-08）。
//!
//! ── 为什么放 `_lang/` 子目录 ─────────────────────────────────────────────
//! 卡片页、统计、图谱、`converge` 报表全部只读 `cards_dir()` 的**一层**
//! （`vault_io::list_card_paths()` 用 `read_dir` + `is_file()`，其它五处读卡点
//! 同样是顶层）。`_assets/`（截图）已经是一个被全部跳过的子目录，是现成先例。
//! 所以语言卡放子目录**零改动**就天然不进卡片页 —— 用户已确认不需要产品文案。
//!
//! ── 为什么卡片正文里还要塞一份 JSON ──────────────────────────────────────
//! 卡片文件同时是「给人看的笔记」和「给程序读的数据」。只写 markdown 表格，
//! 复习时要反向解析一堆中文小标题，模型改一次版式解析就崩；只写 JSON，用户
//! 用任意 markdown 编辑器打开看到的是一坨括号。所以两样都写：正文是给人看的，
//! 末尾一个 ```json 围栏是机器读的**唯一真源**。
//!
//! ── 为什么必须走 `atomic_write_card` ─────────────────────────────────────
//! `vault_io::scan_card_direct_writes()`（`src-tauri/src/vault_io.rs:1945`）会
//! 全仓扫描裸写 `.md` 的代码并让自检转红。`atomic_write_card` 还强制校验
//! frontmatter 首字符是 `---` —— 少了它，卡片页会读出一张没有元数据的卡。

use std::path::{Path, PathBuf};

use crate::lang::LangCard;

/// 语言卡目录（`<cards>/\_lang`）。
///
/// 不存在时**不主动创建**：只在真要写第一张卡时建（见 [`save`]）。
/// 理由：安装后什么都没做就在用户 vault 里多一个空目录，会让人以为有垃圾。
pub fn lang_dir() -> PathBuf {
    crate::vault_io::cards_dir().join("_lang")
}

/// 今天（`YYYY-MM-DD`，本地时区）。
fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// 记录于（`YYYY-MM-DD HH:MM`，本地时区）。
fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// 复习排程的下一次到期日。
///
/// 公式直接搬 `converge.rs:545`：`间隔 = 2.2^review_count` 天，封顶 240。
/// 不做真正的 FSRS：词条复习的反馈只有「记得 / 忘了」两档，
/// FSRS 的多参数优势发挥不出来，引进来只是多一套参数和一次迁移。
fn next_due(review_count: i64) -> String {
    let days = (1.0_f64 * 2.2_f64.powf(review_count as f64)).round().min(240.0) as i64;
    let d = chrono::Local::now() + chrono::Duration::days(days.max(1));
    d.format("%Y-%m-%d").to_string()
}

/// 文件名 slug：小写、非字母数字转 `-`、压掉连续 `-`、截断 40 字符。
///
/// 为什么不用卡片标题原文：Windows 文件名不能含 `\ / : * ? " < > |`，
/// 而词条里 `?`（`how are you?`）和 `/`（`and/or`）都很常见。
fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
        if out.chars().count() >= 40 {
            break;
        }
    }
    let mut trimmed = out.trim_matches('-').to_string();
    // 长文/长句的标题在 40 字处会被截断，直接切可能落在单词中间
    // （`the-vendor-has-commenced-remediation-wor`）。回退到最后一个词边界，
    // 宁可文件名短一点，也不要半个看不懂的单词。
    if s.chars().count() > 40 {
        if let Some(i) = trimmed.rfind('-') {
            trimmed.truncate(i);
        }
    }
    let trimmed = trimmed.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "card".to_string()
    } else {
        trimmed
    }
}

/// frontmatter 里的一个值要不要加引号。
///
/// 音标 `/ɪnˈevɪtəbl/` 含 `/`，`title: what's this` 含 `'`，都不加引号会让
/// YAML 解析器读出别的东西。统一加双引号并转义内部的双引号最省事。
fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\\\""))
}

/// 把一张卡渲染成 markdown 文本（frontmatter + 人读正文 + 机器读 JSON）。
pub fn to_markdown(card: &LangCard, source: &str, prev: Option<PrevMeta>) -> String {
    let title = match card {
        LangCard::Word(c) => c.headword.clone(),
        LangCard::Sentence(c) => {
            let s = if c.idiomatic.trim().is_empty() { &c.literal } else { &c.idiomatic };
            truncate(s, 40)
        }
        LangCard::Passage(c) => {
            let first = c.pairs.first().map(|p| p.src.clone()).unwrap_or_default();
            truncate(&first, 40)
        }
    };
    let kind = match card {
        LangCard::Word(_) => "word",
        LangCard::Sentence(_) => "sentence",
        LangCard::Passage(_) => "passage",
    };

    // 音标只对词条卡有意义；句子卡/长文卡的 frontmatter 里不写这两行，
    // 免得卡片列表按字段筛的时候把句子当成「有音标的词」。
    let (uk_line, us_line, level_line) = match card {
        LangCard::Word(c) => {
            let ph = c.phonetic.clone().unwrap_or_default();
            (
                ph.uk.as_deref().map(|v| format!("phonetic_uk: {}\n", q(v))).unwrap_or_default(),
                ph.us.as_deref().map(|v| format!("phonetic_us: {}\n", q(v))).unwrap_or_default(),
                c.level.as_deref().map(|v| format!("level: {}\n", q(v))).unwrap_or_default(),
            )
        }
        _ => (String::new(), String::new(), String::new()),
    };

    // 重存同一个词时保留原有复习进度 —— 否则「改一下释义」会把背了半个月的
    // 记忆曲线清零，用户完全预料不到。
    let (review_count, last_review, due) = match prev {
        Some(p) => (
            p.review_count,
            if p.last_review.is_empty() { today() } else { p.last_review },
            if p.due.is_empty() { next_due(p.review_count) } else { p.due },
        ),
        None => (0, today(), next_due(0)),
    };

    let json = serde_json::to_string_pretty(card).unwrap_or_else(|_| "{}".into());

    format!(
        "---\n\
title: {title}\n\
type: lang\n\
origin: lang\n\
kind: {kind}\n\
{uk_line}{us_line}{level_line}\
due: \"{due}\"\n\
last_review: \"{last_review}\"\n\
review_count: {review_count}\n\
created: \"{created}\"\n\
source: {source}\n\
---\n\
\n\
# {title}\n\
\n\
{body}\n\
## 数据\n\
\n\
```json\n{json}\n```\n",
        title = q(&title),
        kind = kind,
        uk_line = uk_line,
        us_line = us_line,
        level_line = level_line,
        due = due,
        last_review = last_review,
        review_count = review_count,
        created = today(),
        source = q(source),
        body = human_body(card),
        json = json,
    )
}

/// 人读正文：每个卡片形态各自的版式。
fn human_body(card: &LangCard) -> String {
    match card {
        LangCard::Word(c) => {
            let mut out = String::new();
            if let Some(ph) = &c.phonetic {
                let parts: Vec<String> = [(ph.uk.as_deref(), "英"), (ph.us.as_deref(), "美")]
                    .iter()
                    .filter_map(|(v, tag)| v.map(|x| format!("{tag} {x}")))
                    .collect();
                if !parts.is_empty() {
                    out.push_str(&format!("{}\n\n", parts.join("　")));
                }
            }
            if !c.senses.is_empty() {
                out.push_str("## 释义\n\n");
                for s in &c.senses {
                    out.push_str(&format!("- **{}** {}", s.pos, s.def));
                    if let Some(n) = &s.note {
                        out.push_str(&format!("（{n}）"));
                    }
                    out.push('\n');
                }
                out.push('\n');
            }
            if c.mnemonic.is_some() || c.mnemonic_hook.is_some() {
                out.push_str("## 助记\n\n");
                if let Some(m) = &c.mnemonic {
                    out.push_str(&format!("- {m}\n"));
                }
                if let Some(h) = &c.mnemonic_hook {
                    out.push_str(&format!("- 谐音：{h}\n"));
                }
                out.push('\n');
            }
            if !c.forms.is_empty() {
                out.push_str("## 变形\n\n");
                for f in &c.forms {
                    out.push_str(&format!("- {}：{}\n", f.label, f.value));
                }
                out.push('\n');
            }
            if !c.examples.is_empty() {
                out.push_str("## 例句\n\n");
                for (i, e) in c.examples.iter().enumerate() {
                    out.push_str(&format!("{}. {}\n", i + 1, e.en));
                    if !e.zh.trim().is_empty() {
                        out.push_str(&format!("   {}\n", e.zh));
                    }
                    if let Some(t) = &e.tag {
                        out.push_str(&format!("   `{t}`\n"));
                    }
                }
                out.push('\n');
            }
            if !c.collocations.is_empty() {
                out.push_str(&format!("## 搭配\n\n{}\n\n", c.collocations.join("　")));
            }
            if !c.confusables.is_empty() {
                out.push_str("## 易混\n\n");
                for x in &c.confusables {
                    out.push_str(&format!("- {x}\n"));
                }
                out.push('\n');
            }
            out
        }
        LangCard::Sentence(c) => {
            let mut out = String::new();
            out.push_str("## 译文\n\n");
            if !c.literal.trim().is_empty() {
                out.push_str(&format!("- 直译：{}\n", c.literal));
            }
            if !c.idiomatic.trim().is_empty() {
                out.push_str(&format!("- 意译：{}\n", c.idiomatic));
            }
            out.push('\n');
            if let Some(r) = &c.register {
                out.push_str("## 语域\n\n");
                out.push_str(&format!("- 标记：{}\n", r.label));
                if !r.evidence.trim().is_empty() {
                    out.push_str(&format!("- 依据：{}\n", r.evidence));
                }
                if let Some(v) = &r.variant {
                    out.push_str(&format!("- 口语说法：{}\n", v));
                }
                out.push('\n');
            }
            if let Some(s) = &c.scene {
                out.push_str(&format!("## 场景\n\n{s}\n\n"));
            }
            if let Some(p) = &c.pattern {
                out.push_str(&format!("## 句式\n\n{p}\n\n"));
            }
            if let Some(n) = &c.note {
                out.push_str(&format!("## 注意\n\n{n}\n\n"));
            }
            out
        }
        LangCard::Passage(c) => {
            let mut out = String::new();
            out.push_str("## 对照\n\n");
            for (i, p) in c.pairs.iter().enumerate() {
                out.push_str(&format!("{}. {}\n", i + 1, p.src));
                match &p.dst {
                    Some(d) => out.push_str(&format!("   {d}\n")),
                    // `[未译]` 与界面口径一致：漏译必须显形，不能悄悄留空。
                    None => out.push_str("   [未译]\n"),
                }
                out.push('\n');
            }
            if !c.glossary.is_empty() {
                out.push_str("## 生词\n\n");
                for g in &c.glossary {
                    out.push_str(&format!("- {} = {}\n", g.term, g.zh));
                }
                out.push('\n');
            }
            out
        }
    }
}

fn truncate(s: &str, n: usize) -> String {
    let t: String = s.chars().take(n).collect();
    if s.chars().count() > n {
        format!("{t}…")
    } else {
        t
    }
}

/// 已有卡片的复习进度（重存时保留）。
#[derive(Debug, Clone, Default)]
pub struct PrevMeta {
    pub review_count: i64,
    pub last_review: String,
    pub due: String,
}

/// 从已有文件里取复习进度。读不出来就返回 `None`（当作新卡）。
fn prev_meta(text: &str) -> Option<PrevMeta> {
    let (fm, _) = crate::vault_io::parse_frontmatter(text);
    let rc = fm
        .get("review_count")
        .and_then(|v| match v {
            serde_json::Value::Number(n) => n.as_i64(),
            serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        })
        .unwrap_or(0);
    let s = |k: &str| {
        fm.get(k)
            .and_then(|v| v.as_str().map(|x| x.trim().to_string()))
            .unwrap_or_default()
    };
    Some(PrevMeta {
        review_count: rc,
        last_review: s("last_review"),
        due: s("due"),
    })
}

/// 保存一张语言卡。返回落盘路径。
///
/// 同名卡（同一个词头）**覆盖同一条**而不是生成第二份 —— 见 [`slug`]。
pub fn save(card: &LangCard, source: &str) -> Result<PathBuf, String> {
    let dir = lang_dir();
    if !dir.exists() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("建目录失败 {}：{e}", dir.display()))?;
    }
    let head = match card {
        LangCard::Word(c) => c.headword.clone(),
        LangCard::Sentence(c) => {
            if c.idiomatic.trim().is_empty() { c.literal.clone() } else { c.idiomatic.clone() }
        }
        LangCard::Passage(c) => c.pairs.first().map(|p| p.src.clone()).unwrap_or_default(),
    };
    let name = format!("{}.md", slug(&head));
    let path = dir.join(&name);

    let prev = std::fs::read_to_string(&path).ok().and_then(|t| prev_meta(&t));
    let md = to_markdown(card, source, prev);
    crate::vault_io::atomic_write_card(&path, &md)?;
    crate::log(&format!("[LANG][store] 已存 {}（{} 字）", path.display(), md.chars().count()));
    Ok(path)
}

/// 复习队列里的一条。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    /// 文件路径（复习评分时用）。
    pub path: String,
    pub headword: String,
    pub ph_uk: Option<String>,
    pub ph_us: Option<String>,
    pub review_count: i64,
    pub due: String,
    /// 到期已过多少天（负数 = 还没到期）。
    pub overdue_days: i64,
}

/// 扫 `_lang/`，返回**到期**（`due <= 今天`）的卡，按 due 升序。
///
/// 不建索引 JSON：几十到几百张卡，`read_dir` + 解析 frontmatter 是毫秒级。
/// 等上千再上缓存（`recall.rs` 的 `RegCache` 是现成思路）。
pub fn due_queue() -> Result<Vec<ReviewItem>, String> {
    let dir = lang_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let today_ms = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|d| d.and_utc().timestamp_millis())
        .unwrap_or(0);
    let mut out: Vec<ReviewItem> = Vec::new();
    let rd = std::fs::read_dir(&dir).map_err(|e| format!("读目录失败 {}：{e}", dir.display()))?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() || p.extension().map(|x| x != "md").unwrap_or(true) {
            continue;
        }
        let Ok(txt) = std::fs::read_to_string(&p) else { continue };
        let (fm, _) = crate::vault_io::parse_frontmatter(&txt);
        let s = |k: &str| {
            fm.get(k)
                .and_then(|v| v.as_str().map(|x| x.trim().to_string()))
                .unwrap_or_default()
        };
        // `type: lang` 才收。目录隔离已经够用，这条是防手滑把别的笔记丢进来。
        if s("type") != "lang" {
            continue;
        }
        let due = s("due");
        let due_ms = crate::vault_io::fm_date_ms(&fm, "due").unwrap_or(0);
        let overdue = if due_ms > 0 {
            ((today_ms - due_ms) as f64 / 86_400_000.0).floor() as i64
        } else {
            0
        };
        if due_ms > 0 && overdue < 0 {
            continue; // 还没到期
        }
        let rc = fm
            .get("review_count")
            .and_then(|v| match v {
                serde_json::Value::Number(n) => n.as_i64(),
                serde_json::Value::String(x) => x.trim().parse::<i64>().ok(),
                _ => None,
            })
            .unwrap_or(0);
        let ph = |k: &str| {
            let v = s(k);
            if v.is_empty() { None } else { Some(v) }
        };
        out.push(ReviewItem {
            path: p.to_string_lossy().to_string(),
            headword: s("title").trim_matches('"').to_string(),
            ph_uk: ph("phonetic_uk"),
            ph_us: ph("phonetic_us"),
            review_count: rc,
            due,
            overdue_days: overdue,
        });
    }
    out.sort_by(|a, b| a.overdue_days.cmp(&b.overdue_days).reverse());
    Ok(out)
}

/// 从卡片文件里取回卡片本身（复习翻面要看释义、例句、助记）。
///
/// 只认末尾那个 ```json 围栏 —— 那是写入时放的唯一真源。
pub fn read_card(path: &str) -> Result<LangCard, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| format!("读卡片失败：{e}"))?;
    let start = txt
        .rfind("```json")
        .ok_or_else(|| "这张卡里没有数据块".to_string())?;
    let rest = &txt[start + "```json".len()..];
    let end = rest.find("```").ok_or_else(|| "数据块没有闭合".to_string())?;
    serde_json::from_str::<LangCard>(rest[..end].trim())
        .map_err(|e| format!("数据块解析失败：{e}"))
}

/// 复习评分：`remembered` 为真 → 次数 +1（间隔变长），否则清零（明天再来）。
///
/// 只改三行 frontmatter（`review_count` / `last_review` / `due`），正文一概不动 ——
/// 用户可能在卡片里手写过批注，重写整份内容会把它抹掉。
pub fn grade(path: &str, remembered: bool) -> Result<ReviewItem, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| format!("读卡片失败：{e}"))?;
    let (fm, _) = crate::vault_io::parse_frontmatter(&txt);
    let old_rc = fm
        .get("review_count")
        .and_then(|v| match v {
            serde_json::Value::Number(n) => n.as_i64(),
            serde_json::Value::String(x) => x.trim().parse::<i64>().ok(),
            _ => None,
        })
        .unwrap_or(0);
    let rc = if remembered { old_rc + 1 } else { 0 };
    let due = next_due(rc);
    let now = today();

    let mut replaced = 0usize;
    let mut out: Vec<String> = Vec::new();
    for line in txt.lines() {
        let t = line.trim_start();
        if t.starts_with("review_count:") {
            out.push(format!("review_count: {rc}"));
            replaced += 1;
        } else if t.starts_with("last_review:") {
            out.push(format!("last_review: \"{now}\""));
            replaced += 1;
        } else if t.starts_with("due:") {
            out.push(format!("due: \"{due}\""));
            replaced += 1;
        } else {
            out.push(line.to_string());
        }
    }
    if replaced < 3 {
        return Err(format!("这张卡缺复习字段（改到 {replaced}/3 行）"));
    }
    let next = out.join("\n") + "\n";
    crate::vault_io::atomic_write_card(Path::new(path), &next)?;

    let (fm2, _) = crate::vault_io::parse_frontmatter(&next);
    let s = |k: &str| {
        fm2.get(k)
            .and_then(|v| v.as_str().map(|x| x.trim().to_string()))
            .unwrap_or_default()
    };
    Ok(ReviewItem {
        path: path.to_string(),
        headword: s("title").trim_matches('"').to_string(),
        ph_uk: None,
        ph_us: None,
        review_count: rc,
        due,
        overdue_days: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{Example, Sense, WordCard};

    fn word() -> LangCard {
        LangCard::Word(WordCard {
            headword: "inevitable".into(),
            phonetic: None,
            senses: vec![Sense {
                pos: "adj.".into(),
                def: "不可避免的".into(),
                note: None,
            }],
            mnemonic: Some("in-（不）+ evit（避开）+ -able（可…的）".into()),
            mnemonic_hook: None,
            forms: vec![],
            examples: vec![Example {
                en: "It was inevitable.".into(),
                zh: "这是不可避免的。".into(),
                tag: None,
            }],
            collocations: vec![],
            confusables: vec![],
            level: None,
        })
    }

    #[test]
    fn markdown_starts_with_frontmatter_and_has_json_block() {
        let md = to_markdown(&word(), "uia:selection", None);
        assert!(md.starts_with("---\n"), "atomic_write_card 要求首字符是 frontmatter");
        assert!(md.contains("type: lang"));
        assert!(md.contains("origin: lang"));
        assert!(md.contains("kind: word"));
        assert!(md.contains("```json"), "机器读的数据块不能少");
        // 人读正文也要有，否则用户在编辑器里只看到 JSON
        assert!(md.contains("## 释义"));
        assert!(md.contains("不可避免的"));
        assert!(md.contains("## 例句"));
    }

    #[test]
    fn slug_handles_windows_illegal_chars() {
        assert_eq!(slug("inevitable"), "inevitable");
        assert_eq!(slug("How are you?"), "how-are-you");
        assert_eq!(slug("and/or"), "and-or");
        assert_eq!(slug("  "), "card");
        assert_eq!(slug("take it easy"), "take-it-easy");
        // 连续非字母数字不能压成多个 `-`
        assert_eq!(slug("a  --  b"), "a-b");
        // 超过 40 字回退到词边界，不切出半个单词
        let long = "The vendor has commenced remediation work, although the slippage remains outstanding.";
        let got = slug(long);
        assert!(!got.ends_with('-'));
        assert_eq!(got, "the-vendor-has-commenced-remediation");
    }

    #[test]
    fn roundtrip_read_card_returns_same_contract() {
        let md = to_markdown(&word(), "uia:selection", None);
        let start = md.rfind("```json").expect("有 json 块");
        let rest = &md[start + 7..];
        let end = rest.find("```").expect("闭合");
        let back: LangCard = serde_json::from_str(rest[..end].trim()).expect("能解析回来");
        assert_eq!(back, word());
    }

    #[test]
    fn re_save_keeps_review_progress() {
        let prev = Some(PrevMeta {
            review_count: 5,
            last_review: "2026-11-01".into(),
            due: "2026-12-01".into(),
        });
        let md = to_markdown(&word(), "uia:selection", prev);
        // 改一次释义不能把背了半个月的曲线清零
        assert!(md.contains("review_count: 5"));
        assert!(md.contains("last_review: \"2026-11-01\""));
    }

    #[test]
    fn next_due_grows_and_caps() {
        // 2.2^0 = 1 天，2.2^5 ≈ 51 天，封顶 240 天。
        let d0 = next_due(0);
        let d5 = next_due(5);
        assert!(d0 < d5);
        assert_eq!(next_due(20), next_due(30), "超过封顶后应当一样");
    }
}
