//! KMP 学习区 · **离线数据的体积与清理**（Q3-a 的桥）
//!
//! ── 这个文件现在还剩什么（重构步骤 2′）──────────────────────────────────
//! 重构步骤 2′ 删掉了整套 OCR 命令（`study_ocr_page` / `_needed` / `_cached_layers` /
//! `_impact` / `_reset`）：阅读页改成「套索圈选 + 手写批注」之后，
//! "机器切文字 → 锚点 → 可点单元"那条链整条下线，它的文字层也随之删除。
//!
//! 留下来的只有 **Q3-a 的两条离线数据命令**（体积 / 清理）。为什么留：
//!   · 页面位图是"打开就能用"的代价，也是**真实的磁盘占用**
//!     （真书实测 ≈253 KB/页，699 页约 176 MB）⇒ 用户有权知道占了多少、有权一键清掉；
//!   · `study-ocr/` 目录的数据**不主动删**（留在磁盘上不读即可）
//!     —— 但清理动作仍把它一并算上，否则用户点过"清理"之后目录里还躺着一堆文件。
//!
//! ⚠ 位图的**生产者**现在是 `study::study_page_bitmap_put`（阅读页滚到哪存到哪），
//!   与 OCR 无关；本文件只负责**统计与清理**。
//!
//! ── 两条纪律（与项目里所有"改写磁盘"的 UI 一致）──────────────────────────
//!  ① **先给影响面，再执行**：`stats` 是"点了会删掉什么"的唯一凭据；
//!  ② 卡片不是缓存 —— 清理派生数据**绝不**删卡片（它们靠 `text_key` 内容键仍命中）。

use std::path::Path;

use super::cache;

/// 该文档的离线数据体积。
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineStats {
    /// 页面位图页数
    pub bitmap_pages: u32,
    pub bitmap_bytes: u64,
    /// `study-ocr/` 目录里遗留的冻结页数（重构步骤 2′ 之后不再增长，只清理）
    pub ocr_pages: u32,
    pub ocr_bytes: u64,
}

#[tauri::command]
pub fn study_offline_stats(doc_id: String) -> Result<OfflineStats, String> {
    let path = Path::new(&doc_id);
    let (bitmap_pages, bitmap_bytes) = crate::study::pages_cache::stats(path);
    Ok(OfflineStats {
        bitmap_pages,
        bitmap_bytes,
        ocr_pages: cache::pages(path).len() as u32,
        ocr_bytes: cache::bytes_on_disk(path),
    })
}

/// 清掉该文档的离线数据（页面位图 + `study-ocr/` 遗留）。
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineCleared {
    pub bitmap_pages: u32,
    pub bitmap_bytes: u64,
    pub ocr_pages: u32,
    pub ocr_bytes: u64,
}

/// ⚠ 调用方**必须**先展示过 `study_offline_stats` 的结果（Q3-a）。
///
/// 为什么把 `study-ocr/` 遗留也一起清：两者是同一份文档的两类派生数据，
/// "清一半"只会让用户以为清干净了。清完那一页的**卡片不会删**
/// （卡片是用户的知识资产，不是缓存）—— 它们靠 `text_key`（内容键）仍然命中，
/// 位置键失配是已知代价（见 §P.3）。
#[tauri::command]
pub fn study_offline_clear(doc_id: String) -> Result<OfflineCleared, String> {
    let path = Path::new(&doc_id);
    let (bp, bb) = crate::study::pages_cache::clear(path)?;
    let (op, ob) = {
        let n = cache::pages(path).len() as u32;
        let b = cache::bytes_on_disk(path);
        cache::clear(path)?;
        (n, b)
    };
    crate::log(&format!(
        "[study][offline] 已清文档={doc_id} 位图 {bp} 页/{bb}B、遗留 ocr {op} 页/{ob}B"
    ));
    Ok(OfflineCleared {
        bitmap_pages: bp,
        bitmap_bytes: bb,
        ocr_pages: op,
        ocr_bytes: ob,
    })
}
