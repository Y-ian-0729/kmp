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
    let d = chrono::Local::now().date_naive() + chrono::Duration::days(days.max(1));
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
        if ch.is_alphanumeric() {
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
            if let Some(text) = c.original.as_deref().filter(|s| !s.trim().is_empty()) {
                out.push_str(&format!("## 原文\n\n{text}\n\n"));
            }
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

/// 相同内容不重写，简版生词不得覆盖已有词条。其他同名内容各自保存。
fn reuse_existing(old: &LangCard, incoming: &LangCard) -> bool {
    if old == incoming { return true; }
    match (old, incoming) {
        (LangCard::Word(a), LangCard::Word(b)) => {
            a.headword.trim().eq_ignore_ascii_case(b.headword.trim())
                && b.senses.len() <= 1
                && b.senses.iter().all(|s| s.pos.is_empty() && s.note.is_none())
                && b.phonetic.is_none() && b.examples.is_empty() && b.mnemonic.is_none()
                && b.mnemonic_hook.is_none() && b.forms.is_empty() && b.level.is_none()
                && b.collocations.is_empty() && b.confusables.is_empty()
        }
        _ => false,
    }
}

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
    let stem = slug(&head);
    let base = dir.join(format!("{stem}.md"));
    crate::vault_io::run_exclusive_on_card(&base, || {
        let mut next = 1usize;
        // 后缀可能有空洞（如删除第一张后重存第二张），先查完已有的同名文件。
        for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            if path.extension().and_then(|e| e.to_str()) != Some("md") { continue; }
            let index = if name == stem { 1 } else {
                let Some(n) = name.strip_prefix(&format!("{stem}-")).and_then(|s| s.parse::<u32>().ok()) else { continue };
                n as usize
            };
            next = next.max(index + 1);
            if path.is_symlink() { continue; }
            let text = std::fs::read_to_string(&path).map_err(|e| format!("读取已有笔记失败: {e}"))?;
            if let Ok(old) = read_card_from_text(&text) {
                if reuse_existing(&old, card) { return Ok(path); }
            }
        }
        let path = if next == 1 { base.clone() } else { dir.join(format!("{stem}-{next}.md")) };
        if path.try_exists().map_err(|e| e.to_string())? || path.is_symlink() {
            return Err("同名笔记已存在，未覆盖".to_string());
        }
        let md = to_markdown(card, source, None);
        crate::vault_io::atomic_write_card(&path, &md)?;
        Ok(path)
    })?
}

/// 读取本次实际写入或复用的词条日期，重存时不能假设它是新词。
pub fn saved_due(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let (fm, _) = crate::vault_io::parse_frontmatter(&text);
    let due = fm.get("due")?.as_str()?.trim();
    chrono::NaiveDate::parse_from_str(due, "%Y-%m-%d").ok()?;
    Some(due.to_string())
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
        if s("type") != "lang" || s("kind") != "word"
            || !matches!(read_card_from_text(&txt), Ok(LangCard::Word(_))) {
            continue;
        }
        let due = s("due");
        let due_ms = crate::vault_io::fm_date_ms(&fm, "due").unwrap_or(0);
        let overdue = if due_ms > 0 {
            ((today_ms - due_ms) as f64 / 86_400_000.0).floor() as i64
        } else {
            0
        };
        if due_ms <= 0 || overdue < 0 {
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
    crate::vault_io::assert_in_vault(Path::new(path))?;
    let txt = std::fs::read_to_string(path).map_err(|e| format!("读卡片失败：{e}"))?;
    read_card_from_text(&txt)
}

/// `read_card` 的**无 I/O 版本**：文件内容已经在内存里时用它。
///
/// 卡片区要一次扫完整个 `_lang/`（几十到几百张），每张再 `read_to_string`
/// 一遍就是白白多一倍磁盘 I/O —— 那里本来就要读文件取 frontmatter。
pub fn read_card_from_text(txt: &str) -> Result<LangCard, String> {
    let start = txt
        .rfind("```json")
        .ok_or_else(|| "这张卡里没有数据块".to_string())?;
    let rest = &txt[start + "```json".len()..];
    let end = rest.find("```").ok_or_else(|| "数据块没有闭合".to_string())?;
    serde_json::from_str::<LangCard>(rest[..end].trim())
        .map_err(|e| format!("数据块解析失败：{e}"))
}

/// 语言卡在**卡片区**里的一行。
///
/// 为什么放在这里而不是 `vault_io::list_cards` 里就地拼：
/// `list_cards` 扫的是 `cards_dir()` **一层**，语言卡在 `_lang/` 子目录 ——
/// 两个目录、两套 frontmatter 键（语言卡有 `kind: word|sentence|passage`、
/// 音标、复习三件套，没有 `keywords` / `verdict` / `points`）。
/// 硬塞进同一个循环会让那个函数里一半的分支都在判"这是不是语言卡"。
///
/// ⚠ **返回的字段与 `list_cards` 的行逐字对齐**（前端 `CardRow` 是同一个类型），
///   额外多两个只有语言卡才有的键：`lang_kind` / `lang_phonetic`。
///   这样卡片区的筛选、搜索、批量删、右键菜单全部**不用改**就能用。
pub fn list_rows() -> Vec<serde_json::Value> {
    let dir = lang_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        // 目录不存在 = 用户还没存过任何语言卡。这不是错误，是常态。
        return Vec::new();
    };
    let mut out: Vec<serde_json::Value> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() || p.extension().map(|x| x != "md").unwrap_or(true) {
            continue;
        }
        let Ok(txt) = std::fs::read_to_string(&p) else {
            continue;
        };
        let (fm, _) = crate::vault_io::parse_frontmatter(&txt);
        let s = |k: &str| {
            fm.get(k)
                .and_then(|v| v.as_str().map(|x| x.trim().to_string()))
                .unwrap_or_default()
        };
        // `type: lang` 才收（与 `due_queue` 同一条纪律：目录隔离之外再判一次）。
        if s("type") != "lang" {
            continue;
        }
        // 数据块读不出来 ⇒ 跳过这一张，不让一张坏卡拖垮整个卡片区。
        let Ok(card) = read_card_from_text(&txt) else {
            crate::log(&format!(
                "[LANG][store][warn] 卡片区跳过一张读不出数据块的卡：{}",
                p.display()
            ));
            continue;
        };
        let name = p
            .file_stem()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mtime_ms = std::fs::metadata(&p)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let title = {
            let v = s("title");
            if v.is_empty() {
                match &card {
                    LangCard::Word(c) => c.headword.clone(),
                    _ => name.clone(),
                }
            } else {
                v
            }
        };
        let (lang_kind, lead, keywords, phonetic) = row_excerpt(&card);
        // 这两个"缺字段填 —"的口径与 `list_cards` 逐字一致（前端按 `—` 判空）。
        // ⚠ 不能在 `json!` 里写 `{ let v = …; }` 块 —— 宏会把 `{` 当成**嵌套对象**，
        //   报 "unexpected end of macro invocation"。所以先算好再放进去。
        let last_review = {
            let v = s("last_review");
            if v.is_empty() {
                "—".to_string()
            } else {
                v
            }
        };
        let due = {
            let v = s("due");
            if v.is_empty() {
                "—".to_string()
            } else {
                v
            }
        };
        out.push(serde_json::json!({
            "name": name,
            "path": p.to_string_lossy(),
            "title": title,
            "code": "",
            "anchor": "",
            "text_key": "",
            // ★ 卡片区靠 `origin` 判"这张卡怎么来的"。语言卡用 `lang`
            //   —— 与 `term` / `bridge` / `study` 平级，但**不属于**「全部知识卡」口径。
            "origin": "lang",
            "status": crate::vault_io::normalize_status(&s("status")),
            "last_review": last_review,
            "due": due,
            "mtime_ms": mtime_ms,
            "lead": lead,
            "keywords": keywords,
            "points": 0,
            "has_image": false,
            // 图谱家族里的 `lang`：卡片区按它上色（粉，与其余五族都不撞）。
            "kind": "lang",
            "created": s("created"),
            "image": "",
            // ── 只有语言卡有的两键 ──
            "lang_kind": lang_kind,
            "lang_phonetic": phonetic,
        }));
    }
    // 与 `list_cards` 同一口径：新改的排前面（卡片区的 `visible()` 会再排一次，
    // 这里排是为了"同 mtime"时有确定的初始顺序）。
    out.sort_by(|a, b| {
        let ma = a.get("mtime_ms").and_then(|v| v.as_i64()).unwrap_or(0);
        let mb = b.get("mtime_ms").and_then(|v| v.as_i64()).unwrap_or(0);
        mb.cmp(&ma)
    });
    out
}

/// 语言卡在卡片区的摘要三件套：`(lang_kind, lead, keywords, phonetic)`。
///
/// 三种形态各取**一句最有用的话**，不硬凑统一模板：
///   · 单词 → 第一个义项的释义（"n. 词汇；单词"）；关键词行给搭配；
///   · 句子 → 意译（没有就直译）；关键词行留空（句子没有"关键词"这回事）；
///   · 长文 → 第一句译文（预览"这篇讲什么"）；关键词行给生词表。
/// 把音标包成 `/…/`，**已经带斜杠的不再重复包**。
///
/// ★ 2026-12-10：模型的音标本身通常就带斜杠（提示词 `prompt.rs:63` 明确要求
///   "用 IPA、前后带斜杠"），而 `row_excerpt` 原来无条件 `format!("/{u}/")`
///   ⇒ 卡片区里显示成 `//ˌɒfˈləʊdɪŋ//`，两个斜杠叠在一起。
///   这里按"缺才补"处理：带斜杠的原样返回，不带的补一对。
fn wrap_ipa(raw: &str) -> String {
    let v = raw.trim();
    if v.starts_with('/') && v.ends_with('/') && v.len() > 2 {
        v.to_string()
    } else {
        format!("/{v}/")
    }
}

fn row_excerpt(card: &LangCard) -> (&'static str, String, Vec<String>, String) {
    match card {
        LangCard::Word(c) => {
            let lead = match c.senses.first() {
                Some(s) if s.pos.trim().is_empty() => s.def.clone(),
                Some(s) => format!("{}. {}", s.pos.trim(), s.def),
                None => String::new(),
            };
            let lead = if c.senses.len() > 1 {
                format!("{lead}（共 {} 义）", c.senses.len())
            } else {
                lead
            };
            let ph = c.phonetic.clone().unwrap_or_default();
            // ★ 2026-12-10：卡片区**只给一个音标**（英音优先，没有才用美音），
            //   且不带「英 / 美」前缀。
            //   原来给的是 `英 /ˌɒfˈləʊdɪŋ/　美 /ˌɔːfˈloʊdɪŋ/`（30+ 字符），
            //   而卡片标题行下面那一行是**单行 + 省略号**（`.card-phonetic`）：
            //   网格视图里实测被截成 `英 /ˌɒfˈləʊdɪŋ/　美 /ˌɔː...` ——
            //   第二个音标只剩一个开头，比不给还糟（用户以为音标坏了）。
            //   两个音标的完整对照在详情浮层里（`render.ts` 的 `phoneticRow`），
            //   卡片区这一行只承担"有没有音标、大概怎么读"。
            let phonetic = match (ph.uk.as_deref(), ph.us.as_deref()) {
                (Some(u), _) if !u.trim().is_empty() => wrap_ipa(u),
                (None, Some(a)) if !a.trim().is_empty() => wrap_ipa(a),
                _ => String::new(),
            };
            // ★ 2026-12-10：**词卡的 `keywords` 留空**。
            //   这里原来塞的是 `collocations`（offload onto / offload risk / offload work）。
            //   卡片区把它们画成关键词 chip，但在语言卡上它们是**纯装饰**：
            //   关键词 chip 只有在 `findByTitle()` 能配到一张同名卡时才可点，
            //   而搭配词根本不是卡片 ⇒ 三个不可点的 chip，还都被窄卡截成 `offload...`，
            //   一眼看过去像坏了。搭配属于详情面板（浮层里 `## 搭配` 完整可读）。
            //   长文卡的生词**保留**：那些是真词汇、真有对应词卡的可能。
            (
                "word",
                lead,
                Vec::new(),
                phonetic,
            )
        }
        LangCard::Sentence(c) => {
            let lead = if !c.idiomatic.trim().is_empty() {
                c.idiomatic.clone()
            } else {
                c.literal.clone()
            };
            ("sentence", lead, Vec::new(), String::new())
        }
        LangCard::Passage(c) => {
            let lead = c
                .pairs
                .first()
                .and_then(|p| p.dst.clone())
                .unwrap_or_default();
            let lead: String = if lead.chars().count() > 80 {
                let mut x: String = lead.chars().take(80).collect();
                x.push('…');
                x
            } else {
                lead
            };
            (
                "passage",
                lead,
                c.glossary.iter().take(3).map(|g| g.term.clone()).collect(),
                String::new(),
            )
        }
    }
}

/// 复习评分：`remembered` 为真 → 次数 +1（间隔变长），否则清零（明天再来）。
///
/// 只改三行 frontmatter（`review_count` / `last_review` / `due`），正文一概不动 ——
/// 用户可能在卡片里手写过批注，重写整份内容会把它抹掉。
pub fn grade(path: &str, remembered: bool) -> Result<ReviewItem, String> {
    crate::vault_io::assert_in_vault(Path::new(path))?;
    crate::vault_io::run_exclusive_on_card(path, || grade_locked(path, remembered))?
}

fn grade_locked(path: &str, remembered: bool) -> Result<ReviewItem, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| format!("读卡片失败：{e}"))?;
    let (fm, _) = crate::vault_io::parse_frontmatter(&txt);
    // 与写入共用同一把卡片锁。双击或旧窗口迟到的评分不能再次推进复习计划。
    let prior_due = fm.get("due").and_then(|v| v.as_str())
        .and_then(|s| chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
    if !matches!(prior_due, Some(day) if day <= chrono::Local::now().date_naive()) {
        return Err("词条还没有到期，请刷新今日复习".into());
    }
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

    let (mut lines, body, nl) = crate::vault_io::split_frontmatter_raw(&txt);
    if lines.is_empty() || !matches!(read_card_from_text(&txt)?, LangCard::Word(_)) {
        return Err("只有完整的词条卡可以评分".into());
    }
    crate::vault_io::set_fm_line(&mut lines, "review_count", rc.to_string());
    crate::vault_io::set_fm_line(&mut lines, "last_review", q(&now));
    crate::vault_io::set_fm_line(&mut lines, "due", q(&due));
    let bom = if txt.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let next = format!("{bom}---{nl}{}{nl}---{nl}{body}", lines.join(&nl));
    crate::vault_io::backup_file(Path::new(path), "lang_review")?;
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

    /// 卡片区那一行音标不能出现双斜杠：模型的音标自带 `/…/`（提示词
    /// `prompt.rs:63` 要求"前后带斜杠"），`row_excerpt` 若再包一层就成
    /// `//ˌɒfˈləʊdɪŋ//` —— 用户 2026-12-10 在卡片区实测到的样子。
    #[test]
    fn wrap_ipa_never_doubles_slashes() {
        // 模型正常输出：已带斜杠，原样保留
        assert_eq!(wrap_ipa("/ˌɒfˈləʊdɪŋ/"), "/ˌɒfˈləʊdɪŋ/");
        // 模型漏了斜杠：补一对
        assert_eq!(wrap_ipa("ˌɒfˈləʊdɪŋ"), "/ˌɒfˈləʊdɪŋ/");
        // 前后有空白：先 trim 再判断
        assert_eq!(wrap_ipa("  /ɪnˈevɪtəbl/  "), "/ɪnˈevɪtəbl/");
        // 英美同形时也只有一个，不会被重复包
        assert_eq!(wrap_ipa("/təˈmɑːtəʊ/"), "/təˈmɑːtəʊ/");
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

    #[test]
    fn saves_preserve_originals_notes_and_word_only_reviews() {
        use crate::lang::{SentenceCard, PassageCard, Pair};
        let dir = std::env::temp_dir().join(format!("kmp-lang-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap()));
        let _env = crate::vault_io::TempVaultEnv::with_backup(&dir, &dir.join("backup"));
        let sentence = |original: &str, zh: &str| LangCard::Sentence(SentenceCard {
            original: Some(original.into()), idiomatic: zh.into(), ..Default::default()
        });
        let one = save(&sentence("Hello", "你好"), "test").unwrap();
        let two = save(&sentence("Hi", "你好"), "test").unwrap();
        let three = save(&sentence("Bye", "再见"), "test").unwrap();
        assert_ne!(one, two);
        assert_ne!(one, three);
        assert!(std::fs::read_to_string(&one).unwrap().contains("## 原文\n\nHello"));
        let passage = |text: &str| LangCard::Passage(PassageCard {
            pairs: vec![Pair { src: format!("The first forty characters of this sentence are the same {text}"), dst: None }],
            ..Default::default()
        });
        assert_ne!(save(&passage("A"), "test").unwrap(), save(&passage("B"), "test").unwrap());
        let path = save(&word(), "test").unwrap();
        for p in [&path, &one] {
            let txt = std::fs::read_to_string(p).unwrap().replace(&next_due(0), "2000-01-01");
            crate::vault_io::atomic_write_card(p, &format!("{txt}\ndue: 我的手写批注")).unwrap();
        }
        assert_eq!(due_queue().unwrap().len(), 1);
        assert!(grade(one.to_str().unwrap(), true).is_err());
        let rated = grade(path.to_str().unwrap(), true).unwrap();
        assert_eq!(rated.review_count, 1);
        assert_eq!(saved_due(&path), Some(rated.due.clone()));
        assert!(grade(path.to_str().unwrap(), false).is_err());
        assert_eq!(saved_due(&path), Some(rated.due));
        let before = std::fs::read_to_string(&path).unwrap();
        assert!(before.ends_with("due: 我的手写批注"));
        let minimal = LangCard::Word(WordCard { headword: "inevitable".into(), ..Default::default() });
        assert_eq!(save(&minimal, "test").unwrap(), path);
        assert_eq!(save(&word(), "test").unwrap(), path);
        assert_eq!(std::fs::read_to_string(path).unwrap(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
