// KMP 全 Vault 卡片索引（2026-09-27 由 weak_panel.rs 重构而来）。
//
// ── 为什么改名 ────────────────────────────────────────────────
// 原文件叫 `weak_panel.rs`，因为它的第一职责是"弱项面板"。用户 2026-09-27 拍板
// **删除薄弱体系、去掉 score 体系、只留「已掌握」**，弱项判定（`is_weak_card` /
// `compute_severity` / `SEV_*` / `get_weak_cards`）全部下线。
//
// 但文件里还有一件**与薄弱无关**的能力：全 Vault 一次性扫描 + **反向索引**
// （卡名 → 被多少张卡引用）。这个能力被 `rec.rs`（建议先补）复用，
// 且"全 Vault 扫描 ≤ 1 次"是硬要求（不能每个消费方各扫一遍）。
//
// 所以本文件保留的是**索引**，不是**弱项判定** —— 名字随之改为 `card_index`。
// 判定类的东西一律不留：需要排序时，消费方读 `CardMeta` 自己算（见 rec.rs）。
//
// 只读，不改 Vault，不扩张 PRODUCTION_WRITE_FILES。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use crate::log;
use crate::vault_io;

/// 一张卡的最小元数据（干净结构，供排序 / 反向索引；dependents 由反向索引在构建时回填）。
///
/// ★ 已删除 `score`：score 体系下线，卡里不再有该字段，索引也不该再读它。
#[derive(Debug, Clone)]
pub struct CardMeta {
    pub name: String,
    pub path: PathBuf,
    /// **归一后**的掌握状态（`了解中` / `已掌握`，见 `vault_io::normalize_status`）
    pub status: String,
    pub verified: bool,
    /// `None` = 缺字段（对排序而言等价于「从未复习」）。
    ///
    /// ⚠ 存**毫秒**而不是字符串：读的是 `vault_io::fm_date_ms`（项目唯一日期口径，
    /// 同时吃 `YYYY-MM-DD` 与遗留毫秒整数）。改动前这里用 `as_str()` + 手写
    /// `%Y-%m-%d` 解析 —— 遇到遗留的毫秒值会**静默变成「从未复习」**，
    /// 于是那张卡在「建议先补」里被排到最前，原因却是读不出来。
    pub last_review_ms: Option<i64>,
    /// 自身 relations 指向的卡名
    pub relations: Vec<String>,
    /// 全 Vault 反向索引：被多少卡引用
    pub dependents: usize,
}

impl CardMeta {
    /// 是否已掌握（读侧统一入口，禁止各处自己写字符串比较）
    pub fn is_mastered(&self) -> bool {
        self.status == vault_io::STATUS_MASTERED
    }
}

/// 全 Vault 索引（一次性构建 + 指纹缓存）
#[derive(Debug, Clone)]
pub struct VaultIndex {
    pub cards: Vec<CardMeta>,
    pub sig: String,
}


// 反向索引构建计数 + 指纹缓存（进程内；指纹变化自动失效）
static REV_INDEX_BUILDS: AtomicUsize = AtomicUsize::new(0);
static CACHE: OnceLock<Mutex<Option<VaultIndex>>> = OnceLock::new();

/// 反向索引已构建次数（自检断言：全 Vault 扫描 ≤ 1）
pub fn reverse_index_builds() -> usize {
    REV_INDEX_BUILDS.load(Ordering::SeqCst)
}

/// 自检专用：清零反向索引计数（仅测试作用域）
pub fn reset_reverse_index_counter() {
    REV_INDEX_BUILDS.store(0, Ordering::SeqCst);
}

/// 启动日志
pub fn module_loaded_log() {
    log("[phase3] card_index module loaded");
}

/// 当前 Vault 指纹：cards_dir + 卡数 + 最新 mtime
/// （轻量目录 listing，不 parse 卡内容；用于缓存失效判断）
fn current_sig() -> String {
    let dir = vault_io::cards_dir();
    let mut n = 0usize;
    let mut maxm = 0i64;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file()
                && p.extension().map(|x| x.eq_ignore_ascii_case("md")).unwrap_or(false)
            {
                n += 1;
                if let Ok(md) = p.metadata() {
                    if let Ok(t) = md.modified() {
                        if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                            let ms = d.as_millis() as i64;
                            if ms > maxm {
                                maxm = ms;
                            }
                        }
                    }
                }
            }
        }
    }
    format!("{}|{}|{}", dir.display(), n, maxm)
}

/// 全 Vault 索引：指纹命中则复用缓存（不重建、不计次数），否则全量扫描 + 建反向索引。
/// `get_recommendations` 等消费方都走这个入口 → 全 Vault 扫描 ≤ 1 次。
pub fn index() -> Result<VaultIndex, String> {
    let cell = CACHE.get_or_init(|| Mutex::new(None));
    let sig = current_sig();
    let mut guard = cell.lock().map_err(|_| "[CARD_INDEX] 索引锁中毒".to_string())?;
    if let Some(idx) = guard.as_ref() {
        if idx.sig == sig {
            return Ok(idx.clone());
        }
    }
    REV_INDEX_BUILDS.fetch_add(1, Ordering::SeqCst);
    log(&format!(
        "[phase3] card_index 构建全 Vault 索引（scan #{} sig={}）",
        reverse_index_builds(),
        sig
    ));
    let mut cards = scan_all_cards()?;
    // 反向索引：卡名 → 被引用次数（构建期一次性算出，回填进每张 CardMeta.dependents）。
    //
    // ⚠ 这份映射**不长期持有**：回填完就丢。改动前它是 `VaultIndex.dependents` 字段，
    //   服务的是「本卡 relations 指向的卡里有几张是薄弱卡」——薄弱体系下线后没有消费方了。
    //   留着只会多一份可能与 cards 不同步的副本。
    let mut dependents: HashMap<String, usize> = HashMap::new();
    for c in &cards {
        for r in &c.relations {
            *dependents.entry(r.clone()).or_insert(0) += 1;
        }
    }
    for c in &mut cards {
        c.dependents = dependents.get(&c.name).copied().unwrap_or(0);
    }
    let idx = VaultIndex { cards, sig };
    *guard = Some(idx.clone());
    Ok(idx)
}

/// 扫描全部 .md 卡，解析 frontmatter 成 CardMeta（复用 vault_io::parse_frontmatter / list_card_paths）
fn scan_all_cards() -> Result<Vec<CardMeta>, String> {
    let paths = vault_io::list_card_paths()?;
    let mut out = Vec::with_capacity(paths.len());
    for p in &paths {
        let name = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let content = std::fs::read_to_string(p).unwrap_or_default();
        let (fm, _) = vault_io::parse_frontmatter(&content);
        let raw_status = fm.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let verified = fm.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
        // 唯一日期口径：`fm_date_ms` 同时吃 `YYYY-MM-DD` 与遗留毫秒整数。
        let last_review_ms = vault_io::fm_date_ms(&fm, "last_review");
        let relations = extract_relation_names(fm.get("relations"));
        out.push(CardMeta {
            name,
            path: p.clone(),
            status: vault_io::normalize_status(raw_status).to_string(),
            verified,
            last_review_ms,
            relations,
            dependents: 0,
        });
    }
    Ok(out)
}

/// 从 relations 值提取卡名字符串列表（String 或对象 to/name，供反向索引使用）
fn extract_relation_names(v: Option<&Value>) -> Vec<String> {
    let Some(v) = v else { return vec![] };
    let Value::Array(arr) = v else {
        return vec![];
    };
    arr.iter()
        .filter_map(|el| match el {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => o
                .get("to")
                .or_else(|| o.get("name"))
                .and_then(|x| x.as_str())
                .map(|s| s.to_string()),
            _ => None,
        })
        .collect()
}

/// 上次复习距今**天数**；缺失 / 无法解析 → `None`（调用方自行决定语义：
/// 「从未复习」是 `None`，不是 0）。
pub fn days_since_last_review(last_review_ms: &Option<i64>) -> Option<i64> {
    use chrono::TimeZone;
    let ms = (*last_review_ms)?;
    let then = chrono::Local.timestamp_millis_opt(ms).single()?.date_naive();
    let today = chrono::Local::now().date_naive();
    Some((today - then).num_days())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn relation_names_accept_both_schemas() {
        let v: Value = serde_json::json!(["A", { "to": "B" }, { "name": "C" }, 42]);
        assert_eq!(extract_relation_names(Some(&v)), vec!["A", "B", "C"]);
    }

    /// 日期口径必须同时吃「日期串」与「遗留毫秒整数」。
    ///
    /// 改动前这里用 `as_str()` + 手写 `%Y-%m-%d` 解析：遗留毫秒值会被判成「没有 last_review」
    /// ⇒ 卡片在「建议先补」里被排到最前，而真正原因读不出来。这条测试把它钉死。
    #[test]
    fn last_review_accepts_date_string_and_legacy_millis() {
        let today = chrono::Local::now().date_naive();
        let d = today - chrono::Duration::days(10);

        let as_date = format!("---\ntitle: x\nlast_review: \"{}\"\n---\n", d.format("%Y-%m-%d"));
        let fm = vault_io::parse_frontmatter(&as_date).0;
        let ms = vault_io::fm_date_ms(&fm, "last_review");
        assert!(ms.is_some(), "日期串必须可读");
        assert_eq!(days_since_last_review(&ms), Some(10), "日期串 → 10 天");

        let d_ms = chrono::Local
            .from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
            .single()
            .unwrap()
            .timestamp_millis();
        let as_ms = format!("---\ntitle: x\nlast_review: {d_ms}\n---\n");
        let fm2 = vault_io::parse_frontmatter(&as_ms).0;
        let ms2 = vault_io::fm_date_ms(&fm2, "last_review");
        assert!(ms2.is_some(), "遗留毫秒整数必须可读（不得静默变成「从未复习」）");
        assert_eq!(days_since_last_review(&ms2), Some(10), "毫秒整数 → 10 天");

        assert_eq!(days_since_last_review(&None), None, "缺字段 → None");
    }

    /// score 体系下线后，索引不得再暴露 score（编译期即保证：CardMeta 无该字段）。
    /// 这条测试用「按名字取字段」的方式把契约钉死，防止有人又加回来。
    #[test]
    fn card_meta_has_no_score_field() {
        let m = CardMeta {
            name: "x".into(),
            path: PathBuf::from("/x.md"),
            status: vault_io::STATUS_LEARNING.into(),
            verified: false,
            last_review_ms: None,
            relations: vec![],
            dependents: 0,
        };
        assert!(!m.is_mastered());
        let debug = format!("{m:?}");
        assert!(
            !debug.contains("score"),
            "CardMeta 不得再带 score（已下线）：{debug}"
        );
    }
}
