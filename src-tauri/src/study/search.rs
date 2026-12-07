//! KMP 学习区 · **正文全文搜索**（批 3）
//!
//! ── 一句话 ────────────────────────────────────────────────────────────
//! 让「找得回来」成立：用户记得某句话，不记得在哪本书哪一页 —— 搜一个词，
//! 列出它在哪些文档的第几页，点一下就跳过去。
//!
//! ── 为什么放主库而不是侧车文件（本轮唯一的架构分歧）───────────────────
//! 学习区此前**全部**走侧车文件（`annot.rs` / `shelf.rs` / `trash.rs` / `bookmark.rs`），
//! 理由都是"不想动数据库结构"。搜索是第一个例外，因为：
//!   · 全文检索要的就是 **FTS5 索引**，而库已经是 `rusqlite + bundled`，
//!     `libsqlite3-sys` 的 `build.rs` 里带 `-DSQLITE_ENABLE_FTS5`
//!     （实测：`unicode61` / `trigram` / `porter` 三个分词器都能建表）；
//!   · 自己写一套倒排索引（分字表 + 位置表 + 重建逻辑）比用 FTS5 慢、更容易错，
//!     而且体积大概率更大 —— 699 页实测 FTS5 索引 4.24 MB、建索引 189 ms。
//! ⇒ 结论：侧车文件适合"每份文档一小块、按需读"，搜索是"全库一张表、到处查"，
//!   形状本来就不一样，不该硬塞进同一个模子。
//!
//! ── 中文怎么切（这是本轮花时间最多的实验，结论写在这里防后人重走）──────
//! SQLite 的 `unicode61` 会把一整串连续中文当成**一个** token（"每个值同一时刻只有
//! 一个所有者"是一个词），于是搜「所有权」永远命中不了 —— 对中文等于不可用。
//! 换 `trigram`（三字滑窗）能搜三字以上的词，但**短于三个字一律 0 命中**：
//! 实测 `导数`=0 条、`斜率`=0 条、`晶格`=0 条、`导`=0 条，而 `导数应用`=1 条。
//! 而中文里两字词是最常见的一档，用户搜「导数」「斜率」是常态。
//! ⇒ 最终采用**入库时逐字切开 + 查询时按短语匹配**：
//!   入库 `导数` → `导 数`；查询 `导数` → `"导 数"`（短语，要求相邻）。
//!   实测命中：`导`=2 / `导数`=2 / `导数应用`=1 / `几何意义`=1 / `斜率`=1 /
//!   `晶格`=1 / `屈服强度`=1 / `derivative`=1 / `list comprehension`=1；
//!   而 `导热`=0（不会因为库里既有「导」又有「数」就误命中）、`不存在的东西`=0。
//!   多词 AND 也成立：`导数 斜率` ⇒ `"导 数" AND "斜 率"` = 同段里两个词都有。
//!
//! ⚠ `knowledge.rs:1049` 的那条 `FTS_MIN_TRIGRAM = 3` 是**同一个坑的另一种绕法**
//!   （短词退回 `LIKE '%x%'` 全表扫描）。这里没走那条路，因为学习区一份文档动辄
//!   几百页、`LIKE` 全扫在 699 页上会明显卡；逐字切分让 FTS 自己就能处理两字词。
//!
//! ── 每种文档索引成什么样 ────────────────────────────────────────────────
//! · PDF：**按页**索引（`page` 从 1 开始）。先试文字层（`pdf_extract::extract_text_by_pages`），
//!   全书都没有字就退回已有的 OCR 冻结页（`ocr::cache`）—— 扫描件只有 OCR 过的页能搜到，
//!   这点必须如实告诉用户，不许假装全书都能搜。
//! · 其余格式：整篇索引成 **`page = 0`**（它们本来就没有"页"）。跳转靠段落锚点，
//!   锚点算法与位置记忆 / 书签**共用同一份**（`src/app/study/nav/anchor.ts`），
//!   绝不在这里另写一套 —— 那正是「书签能跳回、位置记忆跳不回」那类最难查的分叉。
//!
//! ── 增量策略 ────────────────────────────────────────────────────────────
//! `study_search_doc` 记 `(mtime_ms, bytes)`；两者都没变就跳过重建（问一次盘，
//! 不做任何写入）。变了就整份重建 —— 文档大小级别是几十万字，重建 189 ms，
//! 比"逐页比对差异"简单得多且不会漏。

use std::path::Path;

use rusqlite::{params, Connection};

use crate::db::Db;
use crate::study::parse;
use crate::study::shelf;

/// 索引表的业务表名（守卫测试会钉住它）。
pub const DOC_TABLE: &str = "study_search_doc";
/// 逐页原文表（FTS 的 content 来源；也供"跳过去之前先看看上下文"用）。
pub const TEXT_TABLE: &str = "study_page_text";
/// FTS5 虚表。
pub const FTS_TABLE: &str = "study_page_fts";

/// 查询串长度上限（防手滑粘贴一整篇文章）。按**字符**算，不是字节。
pub const MAX_QUERY_CHARS: usize = 120;
/// 默认返回条数。
pub const DEFAULT_LIMIT: usize = 50;
/// 一次最多返回条数。
pub const MAX_LIMIT: usize = 200;
/// 摘要 / 锚点取多少字（与 `nav/anchor.ts::ANCHOR_CHARS = 60` 同量级）。
const SNIPPET_CHARS: usize = 40;

// ── 对外 DTO（线上形状由 `study_search_wire_shape_is_pinned` 钉住）──────────

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    /// 文档键（sha1，与登记簿/批注/回收站同一套）。
    pub doc_key: String,
    /// 文档路径 —— 前端要拿它打开阅读页（**不是**拿 docKey 去打开）。
    pub doc_path: String,
    /// 文件名（不含目录），给列表标题用。
    pub name: String,
    /// 页码：`0` = 这份文档没有页，跳转请看 `anchor`。
    pub page: u32,
    /// 给用户看的摘要（带省略号，可能与原文不完全连续）。
    pub snippet: String,
    /// 给跳转用的**原文连续片段**（不带省略号，能被 `findAnchorInDom` 找到）。
    pub anchor: String,
    /// FTS5 的 bm25 相关度（越小越相关；仅用于排序，不展示）。
    pub score: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOutcome {
    pub hits: Vec<SearchHit>,
    /// 耗时（毫秒）。如实给用户看 —— 它同时也是"索引没建好会慢"的证据。
    pub took_ms: u64,
    /// 命中总数（可能大于 `hits.len()`，因为受 limit 截断）。
    pub total: usize,
    /// 被 limit 截断了没有。
    pub truncated: bool,
    /// 库里有索引的文档数（用来区分「一个都没搜到」和「压根还没建索引」）。
    pub indexed_docs: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatus {
    pub doc_key: String,
    pub indexed_pages: u32,
    pub indexed_at: i64,
    /// 文件改过（或从没建过）⇒ true。
    pub stale: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexResult {
    pub doc_key: String,
    /// 建进去的页数（`0` 页 = 这份文档抽不出文字，例如没做过 OCR 的扫描件）。
    pub pages: u32,
    pub took_ms: u64,
    /// true = 文件没变、跳过了重建。
    pub skipped: bool,
}

// ── 分词：入库侧 ────────────────────────────────────────────────────────────

/// 是不是中日韩统一表意文字（含扩展 A 与兼容区）。
/// 只用来决定"要不要在它前后加空格"，不是语言学意义上的判定。
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF   // 扩展 A
        | 0x4E00..=0x9FFF // 基本区
        | 0xF900..=0xFAFF // 兼容表意
        | 0x20000..=0x2FA1F // 扩展 B~F + 兼容补充
    )
}

/// **不以空格分词的文字**：汉字 + 假名 + 谚文 + 泰文（2026-12-07 · i18n P0-B1）。
///
/// ── 为什么必须扩（否则这些语种搜不了）──────────────────────────────────────
/// 原来只认汉字。实测（复刻同一套算法跑真文本）：
///   · 日 `食べることは大切です` → 索引成 `食 べることは 大 切 です`
///     ⇒ 搜「食べる」**不命中**（假名与汉字被粘成同一个 ascii 段）
///   · 韩 `학교에서 공부한다` → 整串一词 ⇒ 搜「학교」**不命中**
///   · 泰 `ภาษาไทยง่ายนิดเดียว` → 整句一词（泰文不写空格）⇒ 搜「ภาษา」**不命中**
/// 即：8 语种里 ja / ko / th 三个的全文搜索**基本报废**，而且是静默报废
/// （搜索框照常工作，只是永远 0 命中）。
///
/// ── 为什么是"逐字切开"而不是引入分词库 ───────────────────────────────────
/// 中文两字词最常见，靠"逐字切开 + 查询侧短语匹配"（`seg_to_phrase`）已经能
/// 正确命中「导数」而不会因为库里同时有「导」「数」就误粘「导热」。
/// 同一套办法对日/韩/泰同样成立：切碎只会让**命中更宽泛**，而短语匹配
/// （`"吃 べ る"` 要求这几个字**相邻且按序**）把宽泛收回到精确。
/// 换一个语言一套分词器（jieba / kuromoji / mecab / …）会引入 4 个依赖和 4 份
/// 词典，收益只是"能按词而不是按字"，而本项目搜的是**学习材料正文**，
/// 按字已经够用 —— 不值得。
///
/// ⚠ 入库侧与查询侧**必须用同一个判据**。两侧写两套是这类 bug 的经典形态：
///   索引时切了、查询时没切（或反过来），结果就是"永远 0 命中"，
///   而且测试里两边各自都"对"。
fn is_unspaced(c: char) -> bool {
    if is_cjk(c) {
        return true;
    }
    matches!(c as u32,
        0x3040..=0x309F   // 平假名
        | 0x30A0..=0x30FF // 片假名
        | 0x31F0..=0x31FF // 片假名语音扩展
        | 0x1100..=0x11FF // 谚文字母
        | 0x3130..=0x318F // 谚文兼容字母
        | 0xA960..=0xA97F // 谚文字母扩展 A
        | 0xAC00..=0xD7AF // 谚文音节（现代韩语主体）
        | 0xD7B0..=0xD7FF // 谚文字母扩展 B
        | 0x0E00..=0x0E7F // 泰文（不写空格）
    )
}

/// 入库前把文本切成"一字一 token"，英文/数字保持成整词。
///
/// 例：`导数应用` → `导 数 应 用`；`Python 列表` → `Python 列 表`。
/// 为什么英文不切：英文按词搜才有意义（切成一字母会命中一切），
/// 而且 `unicode61` 本来就按空白+标点切英文，不需要帮忙。
///
/// ⚠ 日/韩/泰也走"逐字切开"这一支（见 `is_unspaced` 的说明）。
///   ⚠ 泰文的组合符号（上下标元音、声调符号，`0x0E31`/`0x0E34..=0x0E3A`/
///     `0x0E47..=0x0E4E`）切开后仍然"相邻且按序"，短语匹配照样命中；
///     反过来若不切，整句就是一个词，什么都搜不到。
pub fn index_text(src: &str) -> String {
    let mut out = String::with_capacity(src.len() * 2);
    for c in src.chars() {
        if is_unspaced(c) {
            out.push(' ');
            out.push(c);
            out.push(' ');
        } else if c.is_whitespace() {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ── 分词：查询侧 ────────────────────────────────────────────────────────────

/// 把一段用户输入变成 FTS5 的**短语**。
///
/// `导数` → `"导 数"`；`Python` → `"Python"`；`list comprehension` 会被上层拆成两段，
/// 这里只处理单段。内部的双引号按 FTS5 规矩写成两个。
fn seg_to_phrase(seg: &str) -> Option<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut ascii = String::new();
    for c in seg.chars() {
        if is_unspaced(c) {
            if !ascii.is_empty() {
                tokens.push(std::mem::take(&mut ascii));
            }
            tokens.push(c.to_string());
        } else if c.is_alphanumeric() || c == '_' || c == '+' || c == '#' || c == '-' {
            ascii.push(c);
        } else if !ascii.is_empty() {
            tokens.push(std::mem::take(&mut ascii));
        }
    }
    if !ascii.is_empty() {
        tokens.push(ascii);
    }
    if tokens.is_empty() {
        return None;
    }
    let joined = tokens
        .iter()
        .map(|t| t.replace('"', "\"\""))
        .collect::<Vec<_>>()
        .join(" ");
    Some(format!("\"{joined}\""))
}

/// 把整条用户输入变成 FTS5 的 MATCH 表达式：分段之后用 `AND` 连接。
///
/// 为什么是 AND 而不是 OR：搜「导数 斜率」的用户想找**两个词都出现**的地方，
/// OR 会把只有「导数」的几百页全倒出来，等于没筛。
pub fn query_to_fts(query: &str) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for seg in query.split_whitespace() {
        if let Some(p) = seg_to_phrase(seg) {
            parts.push(p);
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join(" AND "))
}

/// 按字符截断并保证不切开代理对（`char_indices` 天然安全）。
fn take_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// 从一页原文里截出 `[anchor, snippet]`。
///
/// * `anchor`：命中的那一小段**原文连续片段**（不带任何装饰），供前端 `findAnchorInDom` 用。
/// * `snippet`：给人看的版本，两边加省略号。
///
/// 找不到查询词时（例如命中的其实是分词后的别的 token）退回页首 —— 宁可比对的
/// 位置粗一点，也不能给一个空摘要。
fn cut_around(text: &str, needle: &str) -> (String, String) {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let at = if needle.is_empty() {
        None
    } else {
        flat.find(needle)
    };
    let start = match at {
        Some(i) => {
            // 命中点往前留一点上下文；按字符回退，别把多字节切坏。
            let before: String = flat[..i].chars().rev().take(SNIPPET_CHARS / 2).collect();
            i - before.len()
        }
        None => 0,
    };
    let anchor = take_chars(&flat[start..], SNIPPET_CHARS * 2);
    let anchor_trim = anchor.trim().to_string();
    let mut snippet = String::new();
    if start > 0 {
        snippet.push('…');
    }
    snippet.push_str(&anchor_trim);
    if start + anchor.len() < flat.len() {
        snippet.push('…');
    }
    (anchor_trim, snippet)
}

// ── 抽文字 ──────────────────────────────────────────────────────────────────

fn mtime_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn file_bytes(path: &Path) -> i64 {
    std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0)
}

/// 把一份文档抽成 `[(页号, 原文)]`。
///
/// 页号 `0` = 没有页（Markdown / 网页 / 纯文本 / 源码 / 电子书……）。
///
/// ⚠ PDF 的两条路必须**都**试：
///   1. 文字层 —— 电子版 PDF 走这条，逐页精确；
///   2. OCR 冻结页 —— 扫描件走这条（文字层为空）。没做过 OCR 的扫描件两条都空，
///      此时返回空表，界面如实说"这份文档抽不出文字"，而不是假装搜过了。
pub fn pages_of(doc_path: &Path) -> Result<Vec<(u32, String)>, String> {
    let fmt = parse::detect_format(doc_path);
    if fmt == parse::DocFormat::Pdf {
        // ① 文字层（按页）
        let mut by_page: Vec<(u32, String)> = Vec::new();
        if let Ok(pages) = pdf_extract::extract_text_by_pages(doc_path) {
            for (i, t) in pages.iter().enumerate() {
                let flat = t.trim();
                if !flat.is_empty() {
                    by_page.push(((i + 1) as u32, flat.to_string()));
                }
            }
        }
        if !by_page.is_empty() {
            return Ok(by_page);
        }
        // ② OCR 冻结页
        let cached = crate::study::ocr::cache::pages(doc_path);
        for cp in cached {
            let body = crate::study::ocr::cache::body_text_of(&cp);
            let flat = body.trim();
            if !flat.is_empty() {
                by_page.push((cp.page, flat.to_string()));
            }
        }
        return Ok(by_page);
    }

    // 其余格式：整篇当一"页"，页号 0。
    let text = parse::extract_text(doc_path)?;
    let flat = text.trim();
    if flat.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![(0, flat.to_string())])
}

// ── 索引 ────────────────────────────────────────────────────────────────────

fn doc_key_of(doc_path: &Path) -> Result<String, String> {
    let key = shelf::key_of(doc_path);
    if key.is_empty() {
        return Err(format!(
            "算不出这份文档的标识（文件可能已经不在了）：{}",
            doc_path.display()
        ));
    }
    Ok(key)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 建 / 刷新一份文档的索引。文件没变且 `force = false` 时直接跳过。
pub fn ensure_index(db: &Db, doc_path: &Path, force: bool) -> Result<IndexResult, String> {
    let started = std::time::Instant::now();
    let doc_key = doc_key_of(doc_path)?;
    let mt = mtime_ms(doc_path);
    let bytes = file_bytes(doc_path);

    let conn = db.conn.lock();

    if !force {
        let same: Option<(i64, i64, i64)> = conn
            .query_row(
                &format!("SELECT mtime_ms, bytes, pages FROM {DOC_TABLE} WHERE doc_key = ?1"),
                params![doc_key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        if let Some((m0, b0, p0)) = same {
            if m0 == mt && b0 == bytes {
                return Ok(IndexResult {
                    doc_key,
                    pages: p0 as u32,
                    took_ms: started.elapsed().as_millis() as u64,
                    skipped: true,
                });
            }
        }
    }

    let pages = pages_of(doc_path)?;
    // 先摘掉旧索引再写新的：整份重建比"逐页对差异"简单，且不会留下已删页的残影。
    let mut removed_pages = 0u32;
    drop_old_index(&conn, &doc_key, &mut removed_pages)?;

    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    {
        let mut ins_text = tx
            .prepare(&format!(
                "INSERT OR REPLACE INTO {TEXT_TABLE}(doc_key, page, text) VALUES (?1, ?2, ?3)"
            ))
            .map_err(|e| e.to_string())?;
        let mut ins_fts = tx
            .prepare(&format!(
                "INSERT INTO {FTS_TABLE}(body, doc_key, page) VALUES (?1, ?2, ?3)"
            ))
            .map_err(|e| e.to_string())?;
        for (page, text) in &pages {
            ins_text
                .execute(params![doc_key, *page as i64, text])
                .map_err(|e| e.to_string())?;
            ins_fts
                .execute(params![index_text(text), doc_key, *page as i64])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.execute(
        &format!(
            "INSERT OR REPLACE INTO {DOC_TABLE}(doc_key, doc_path, mtime_ms, bytes, pages, indexed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)"
        ),
        params![
            doc_key,
            doc_path.to_string_lossy().to_string(),
            mt,
            bytes,
            pages.len() as i64,
            now_ms()
        ],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;

    Ok(IndexResult {
        doc_key,
        pages: pages.len() as u32,
        took_ms: started.elapsed().as_millis() as u64,
        skipped: false,
    })
}

/// 摘掉一份文档的旧索引（页文本 + FTS 行）。
fn drop_old_index(conn: &Connection, doc_key: &str, removed_pages: &mut u32) -> Result<(), String> {
    // ⚠ 这里**不用** FTS5 的 `'delete'` 命令写法（`INSERT INTO fts(fts, rowid, …) VALUES('delete', …)`）。
    //   那套写法是给 **external content** 表（`content='xxx'`）用的：它要你把原 body
    //   再喂一遍，好让 FTS5 反查倒排表。我们的 `study_page_fts` 是**自存内容**的常规
    //   FTS5 表（不挂 content），写那条命令的实测结果是一句没头没尾的
    //   `SQL logic error`（2026-11-13 由 `reindex_does_not_duplicate_rows` 抓出）。
    //   常规 FTS5 表支持标准 `DELETE`，按 rowid 删即可，倒排表会一起维护。
    let mut ids: Vec<i64> = Vec::new();
    {
        let mut stmt = conn
            .prepare(&format!("SELECT rowid FROM {FTS_TABLE} WHERE doc_key = ?1"))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![doc_key], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        for row in rows {
            if let Ok(id) = row {
                ids.push(id);
            }
        }
    }
    if !ids.is_empty() {
        let mut del = conn
            .prepare(&format!("DELETE FROM {FTS_TABLE} WHERE rowid = ?1"))
            .map_err(|e| e.to_string())?;
        for id in ids {
            del.execute(params![id]).map_err(|e| e.to_string())?;
        }
    }
    let n = conn
        .execute(
            &format!("DELETE FROM {TEXT_TABLE} WHERE doc_key = ?1"),
            params![doc_key],
        )
        .map_err(|e| e.to_string())?;
    *removed_pages = n as u32;
    conn.execute(
        &format!("DELETE FROM {DOC_TABLE} WHERE doc_key = ?1"),
        params![doc_key],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 文档删除时顺手把索引也摘掉（避免"搜得到、点开说文档不存在"）。
pub fn forget(db: &Db, doc_path: &Path) -> Result<u32, String> {
    let key = shelf::key_of(doc_path);
    if key.is_empty() {
        return Ok(0);
    }
    let conn = db.conn.lock();
    let mut n = 0u32;
    drop_old_index(&conn, &key, &mut n)?;
    Ok(n)
}

fn status_of(conn: &Connection, doc_key: &str, mt: i64, bytes: i64) -> IndexStatus {
    let row: Option<(i64, i64)> = conn
        .query_row(
            &format!("SELECT pages, indexed_at FROM {DOC_TABLE} WHERE doc_key = ?1"),
            params![doc_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let stale_row: Option<(i64, i64)> = conn
        .query_row(
            &format!("SELECT mtime_ms, bytes FROM {DOC_TABLE} WHERE doc_key = ?1"),
            params![doc_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    match row {
        Some((pages, at)) => {
            let stale = match stale_row {
                Some((m0, b0)) => m0 != mt || b0 != bytes,
                None => true,
            };
            IndexStatus {
                doc_key: doc_key.to_string(),
                indexed_pages: pages as u32,
                indexed_at: at,
                stale,
            }
        }
        None => IndexStatus {
            doc_key: doc_key.to_string(),
            indexed_pages: 0,
            indexed_at: 0,
            stale: true,
        },
    }
}

/// 问一份文档的索引状态（不写盘）。
pub fn status(db: &Db, doc_path: &Path) -> Result<IndexStatus, String> {
    let key = doc_key_of(doc_path)?;
    let conn = db.conn.lock();
    Ok(status_of(
        &conn,
        &key,
        mtime_ms(doc_path),
        file_bytes(doc_path),
    ))
}

/// 搜索。
///
/// `doc_path = Some(p)` 时只搜这一份（阅读页里的"在本文里搜"）；
/// `None` 时搜全库（书架搜索框）。
///
/// ⚠ 这里**不**顺手建索引：搜索路径要快且可预期。没索引时返回
///   `indexed_docs = 0`，界面据此说"还没建索引，点右边那个按钮"，
///   而不是让用户对着一个永远 0 条的结果页猜。
pub fn search(
    db: &Db,
    query: &str,
    doc_path: Option<&Path>,
    limit: usize,
) -> Result<SearchOutcome, String> {
    let started = std::time::Instant::now();
    let q = query.trim();
    if q.is_empty() {
        return Err("搜索词为空".to_string());
    }
    if q.chars().count() > MAX_QUERY_CHARS {
        return Err(format!("搜索词太长了（最多 {MAX_QUERY_CHARS} 个字）"));
    }
    let Some(match_expr) = query_to_fts(q) else {
        return Err("搜索词里没有可检索的字".to_string());
    };
    let lim = limit.clamp(1, MAX_LIMIT);

    let conn = db.conn.lock();

    let indexed_docs: usize = conn
        .query_row(&format!("SELECT COUNT(*) FROM {DOC_TABLE}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .map(|n| n as usize)
        .unwrap_or(0);

    // 只在指定文档时加 `doc_key = ?`；全库搜索不加任何条件。
    let only_key = doc_path.map(|p| shelf::key_of(p)).filter(|k| !k.is_empty());

    // 先数总数（用来判断有没有被 limit 截断），再取本页。
    let where_extra = if only_key.is_some() {
        " AND f.doc_key = ?2"
    } else {
        ""
    };
    let count_sql = format!(
        "SELECT COUNT(*) FROM {FTS_TABLE} f WHERE {FTS_TABLE} MATCH ?1{where_extra}"
    );
    let mut count_stmt = conn.prepare(&count_sql).map_err(|e| e.to_string())?;
    let total: i64 = if let Some(k) = &only_key {
        count_stmt
            .query_row(params![match_expr, k], |r| r.get(0))
            .unwrap_or(0)
    } else {
        count_stmt
            .query_row(params![match_expr], |r| r.get(0))
            .unwrap_or(0)
    };
    drop(count_stmt);

    let sql = format!(
        "SELECT f.doc_key, f.page, t.text, bm25({FTS_TABLE}) AS sib, d.doc_path
           FROM {FTS_TABLE} f
           JOIN {TEXT_TABLE} t ON t.doc_key = f.doc_key AND t.page = f.page
           LEFT JOIN {DOC_TABLE} d ON d.doc_key = f.doc_key
          WHERE {FTS_TABLE} MATCH ?1{where_extra}
          ORDER BY sib
          LIMIT {lim}"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    // 命中的第一段（用来截摘要）：优先整段，找不到就用第一段
    let needle = q.split_whitespace().next().unwrap_or(q).to_string();
    let mut rows_out: Vec<SearchHit> = Vec::new();
    {
        let mut push = |doc_key: String, page: i64, text: String, score: f64, path: String| {
            let (anchor, snippet) = cut_around(&text, &needle);
            let name = Path::new(&path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            rows_out.push(SearchHit {
                doc_key,
                doc_path: path,
                name,
                page: page as u32,
                snippet,
                anchor,
                score,
            });
        };
        if let Some(k) = &only_key {
            let mut q2 = stmt.query(params![match_expr, k]).map_err(|e| e.to_string())?;
            while let Some(r) = q2.next().map_err(|e| e.to_string())? {
                push(
                    r.get(0).map_err(|e| e.to_string())?,
                    r.get(1).map_err(|e| e.to_string())?,
                    r.get(2).map_err(|e| e.to_string())?,
                    r.get(3).map_err(|e| e.to_string())?,
                    r.get::<_, Option<String>>(4)
                        .map_err(|e| e.to_string())?
                        .unwrap_or_default(),
                );
            }
        } else {
            let mut q2 = stmt.query(params![match_expr]).map_err(|e| e.to_string())?;
            while let Some(r) = q2.next().map_err(|e| e.to_string())? {
                push(
                    r.get(0).map_err(|e| e.to_string())?,
                    r.get(1).map_err(|e| e.to_string())?,
                    r.get(2).map_err(|e| e.to_string())?,
                    r.get(3).map_err(|e| e.to_string())?,
                    r.get::<_, Option<String>>(4)
                        .map_err(|e| e.to_string())?
                        .unwrap_or_default(),
                );
            }
        }
    }

    let total_us = total.max(0) as usize;
    Ok(SearchOutcome {
        truncated: total_us > rows_out.len(),
        hits: rows_out,
        took_ms: started.elapsed().as_millis() as u64,
        total: total_us,
        indexed_docs,
    })
}

// ── Tauri 命令 ──────────────────────────────────────────────────────────────
//
// ⚠ 参数一律是**文档路径**，换算成 doc_key 在后端做。
//   2026-11-13 那个「路径冒充文档键」的 bug 就是这样重新长出来的：
//   前端手里只有路径，一旦后端开始要键，前端只能猜。

fn db_handle() -> Result<&'static Db, String> {
    crate::db::global().ok_or_else(|| "数据库还没打开，搜索暂时不可用".to_string())
}

#[tauri::command(async)]
pub fn study_search_index_status(doc_path: String) -> Result<IndexStatus, String> {
    let db = db_handle()?;
    status(db, Path::new(&doc_path))
}

#[tauri::command(async)]
pub fn study_search_index(doc_path: String, force: Option<bool>) -> Result<IndexResult, String> {
    let db = db_handle()?;
    ensure_index(db, Path::new(&doc_path), force.unwrap_or(false))
}

#[tauri::command(async)]
pub fn study_search(
    query: String,
    doc_path: Option<String>,
    limit: Option<u32>,
) -> Result<SearchOutcome, String> {
    let db = db_handle()?;
    let p = doc_path.as_deref().map(Path::new);
    search(
        db,
        &query,
        p,
        limit.unwrap_or(DEFAULT_LIMIT as u32) as usize,
    )
}

// ── 测试 ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn db() -> Db {
        open_in_memory().expect("内存库")
    }

    fn seed(db: &Db, doc_key: &str, pages: &[(u32, &str)]) {
        let conn = db.conn.lock();
        let tx = conn.unchecked_transaction().unwrap();
        {
            let mut it = tx
                .prepare(&format!(
                    "INSERT OR REPLACE INTO {TEXT_TABLE}(doc_key, page, text) VALUES (?1, ?2, ?3)"
                ))
                .unwrap();
            let mut iff = tx
                .prepare(&format!(
                    "INSERT INTO {FTS_TABLE}(body, doc_key, page) VALUES (?1, ?2, ?3)"
                ))
                .unwrap();
            for (p, t) in pages {
                it.execute(params![doc_key, *p as i64, t]).unwrap();
                iff.execute(params![index_text(t), doc_key, *p as i64])
                    .unwrap();
            }
        }
        tx.execute(
            &format!(
                "INSERT OR REPLACE INTO {DOC_TABLE}(doc_key, doc_path, mtime_ms, bytes, pages, indexed_at)
                 VALUES (?1, ?2, 0, 0, ?3, 0)"
            ),
            params![doc_key, format!("C:/x/{doc_key}.md"), pages.len() as i64],
        )
        .unwrap();
        tx.commit().unwrap();
    }

    /// 逐字切分之后，**两字词必须能搜到** —— 这正是 trigram 做不到的事。
    #[test]
    fn two_char_chinese_queries_hit() {
        let db = db();
        seed(
            &db,
            "aa11",
            &[(1, "第三章 导数的应用与几何意义"), (2, "斜率就是切线")],
        );
        let r = search(&db, "导数", None, 50).unwrap();
        assert_eq!(r.total, 1, "两字词必须命中: {:?}", r.hits);
        let r = search(&db, "斜率", None, 50).unwrap();
        assert_eq!(r.total, 1);
        let r = search(&db, "导", None, 50).unwrap();
        assert_eq!(r.total, 1, "单字也要能搜（边打边搜）");
    }

    /// 短语匹配不能串味：库里既有「导」又有「数」，搜「导热」必须 0 条。
    #[test]
    fn phrase_matching_does_not_glue_unrelated_chars() {
        let db = db();
        seed(
            &db,
            "aa11",
            &[(1, "第三章 导数的应用"), (2, "热传导与比热")],
        );
        assert_eq!(search(&db, "导数", None, 50).unwrap().total, 1);
        assert_eq!(
            search(&db, "导热", None, 50).unwrap().total,
            0,
            "「导」在 1 页、「热」在 2 页，短语不能跨页粘起来"
        );
    }

    /// 英文整词 + 多词 AND。
    #[test]
    fn english_words_and_multi_word_and() {
        let db = db();
        seed(
            &db,
            "bb22",
            &[
                (0, "Python list comprehension is fast"),
                (0, "Derivative and slope"),
            ],
        );
        // 同一个 doc_key 下 page 0 只能有一行（主键约束），所以这里只用最后一条
        let r = search(&db, "Derivative", None, 50).unwrap();
        assert_eq!(r.total, 1);
        let r = search(&db, "Derivative slope", None, 50).unwrap();
        assert_eq!(r.total, 1, "两个词都在同一页才算命中");
        let r = search(&db, "Derivative Python", None, 50).unwrap();
        assert_eq!(r.total, 0, "AND 语义：两个词不在同一页就不算");
    }

    /// 摘要与锚点：锚点必须是原文里**连续**的一段（前端要靠它找回落点）。
    #[test]
    fn anchor_is_a_contiguous_slice_of_the_original() {
        let db = db();
        let body = "前面一大段话。导数表示瞬时变化率。后面还有别的。";
        seed(&db, "cc33", &[(7, body)]);
        let r = search(&db, "导数", None, 50).unwrap();
        let hit = &r.hits[0];
        assert_eq!(hit.page, 7);
        assert!(
            body.contains(&hit.anchor),
            "锚点必须是原文连续片段，实际 {:?}",
            hit.anchor
        );
        assert!(hit.anchor.chars().count() >= 4, "太短的锚点找不到落点");
        assert!(hit.name.ends_with(".md"));
    }

    /// 索引状态：没建过 ⇒ stale；建过且文件没变 ⇒ 不 stale。
    #[test]
    fn status_reports_stale_and_fresh() {
        let db = db();
        seed(&db, "dd44", &[(1, "内容")]);
        let conn = db.conn.lock();
        let st = status_of(&conn, "dd44", 0, 0);
        assert!(!st.stale, "时间戳与大小都吻合，不该是 stale");
        assert_eq!(st.indexed_pages, 1);
        let st2 = status_of(&conn, "dd44", 12345, 0);
        assert!(st2.stale, "文件改过就是 stale");
    }

    /// 重建同一份文档不许留下重复行（否则搜出来一页两条）。
    #[test]
    fn reindex_does_not_duplicate_rows() {
        let db = db();
        seed(&db, "ee55", &[(1, "导数一"), (2, "导数二")]);
        assert_eq!(search(&db, "导数", None, 50).unwrap().total, 2);
        {
            let conn = db.conn.lock();
            let mut n = 0u32;
            drop_old_index(&conn, "ee55", &mut n).unwrap();
            assert_eq!(n, 2, "应摘掉 2 页原文");
        }
        seed(&db, "ee55", &[(1, "导数一")]);
        let r = search(&db, "导数", None, 50).unwrap();
        assert_eq!(r.total, 1, "重建之后只剩 1 条，不许有残影");
    }

    /// 空查询 / 超长查询 / 只有标点的查询都要报错，而不是静默返回 0 条。
    #[test]
    fn bad_queries_are_errors_not_empty_results() {
        let db = db();
        seed(&db, "ff66", &[(0, "内容")]);
        assert!(search(&db, "", None, 10).is_err());
        assert!(search(&db, "   ", None, 10).is_err());
        assert!(search(&db, "!!!", None, 10).is_err(), "没有可检索的字");
        let long: String = std::iter::repeat('字').take(MAX_QUERY_CHARS + 1).collect();
        assert!(search(&db, &long, None, 10).is_err());
    }

    /// 线上形状钉住（前端 `types.ts` 逐字对应）。
    #[test]
    fn study_search_wire_shape_is_pinned() {
        let db = db();
        seed(&db, "aa77", &[(3, "导数的应用")]);
        let r = search(&db, "导数", None, 50).unwrap();
        let v = serde_json::to_value(&r).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(|s| s.as_str()).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec!["hits", "indexedDocs", "tookMs", "total", "truncated"]
        );
        let h = v["hits"][0].as_object().unwrap();
        let mut hk: Vec<&str> = h.keys().map(|s| s.as_str()).collect();
        hk.sort_unstable();
        assert_eq!(
            hk,
            vec!["anchor", "docKey", "docPath", "name", "page", "score", "snippet"]
        );
    }

    /// 分词器本身的口径：入库逐字、查询成短语。
    #[test]
    fn tokenizer_shapes_are_pinned() {
        assert_eq!(index_text("导数应用"), "导 数 应 用");
        assert_eq!(index_text("Python 列表"), "Python 列 表");
        assert_eq!(index_text("  a  b  "), "a b");
        assert_eq!(query_to_fts("导数").unwrap(), "\"导 数\"");
        assert_eq!(query_to_fts("导数 斜率").unwrap(), "\"导 数\" AND \"斜 率\"");
        assert_eq!(query_to_fts("list comprehension").unwrap(), "\"list\" AND \"comprehension\"");
        assert!(query_to_fts("   ").is_none());
        assert!(query_to_fts("！？。").is_none());
    }

    /// 日/韩/泰也必须被**逐字切开**（2026-12-07 · i18n P0-B1）。
    ///
    /// 改动前 `index_text` 只认汉字 ⇒ 假名、谚文、泰文被当成 ascii 段整串保留。
    /// 实测症状：`食べることは大切です` 被索引成 `食 べることは 大 切 です`，
    /// 搜「食べる」**0 命中**；韩语整串一词、泰语整句一词，搜什么都 0 命中。
    /// 而搜索框本身照常工作、不报错 —— 纯静默失效。
    ///
    /// ⚠ 这条测试同时钉住**入库侧与查询侧用同一个判据**（`is_unspaced`）：
    ///   两侧写两套是这类 bug 的经典形态 —— 各自看着都对，合起来永远 0 命中。
    #[test]
    fn unspaced_scripts_are_split_on_both_sides() {
        // ── 入库侧：每个「不以空格分词」的字都单独成 token ──
        assert_eq!(index_text("食べる"), "食 べ る", "日文假名与汉字都要切开");
        assert_eq!(index_text("학교에서"), "학 교 에 서", "谚文要逐个音节切开");
        assert_eq!(
            index_text("ภาษาไทย"),
            "ภ า ษ า ไ ท ย",
            "泰文不写空格，必须切"
        );
        assert_eq!(
            index_text("Python 食べる"),
            "Python 食 べ る",
            "拉丁词仍保持整词，只有无空格文字被切开"
        );

        // ── 查询侧：切开后用短语，保证"相邻且按序" ──
        assert_eq!(query_to_fts("食べる").unwrap(), "\"食 べ る\"");
        assert_eq!(query_to_fts("학교").unwrap(), "\"학 교\"");
        assert_eq!(query_to_fts("ภาษา").unwrap(), "\"ภ า ษ า\"");
}

    /// 日/韩/泰的**端到端**检索（建索引 → MATCH）必须命中，
    /// 且短语匹配不能把不相邻的字粘起来（与中文那条同一个道理）。
    #[test]
    fn unspaced_scripts_are_searchable_end_to_end() {
        let db = db();
        seed(
            &db,
            "ja44",
            &[
                (1, "食べることは大切です"),
                (2, "학교에서 공부한다"),
                (3, "ภาษาไทยง่ายนิดเดียว"),
            ],
        );
        assert_eq!(
            search(&db, "食べる", None, 50).unwrap().total,
            1,
            "日文两字以上要能搜"
        );
        assert_eq!(
            search(&db, "学校", None, 50).unwrap().total,
            0,
            "汉字「学校」不该命中韩文页"
        );
        assert_eq!(
            search(&db, "학교", None, 50).unwrap().total,
            1,
            "韩文要能搜"
        );
        assert_eq!(
            search(&db, "ภาษา", None, 50).unwrap().total,
            1,
            "泰文要能搜"
        );
    }
}
