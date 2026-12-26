// KMP - M5 联想回流：三路召回(语义/关键词/时间线) → 融合排序 top5
// 触发：判读完成后或主动唤起，从本地 Vault 召回与本次 evidence/verdict 相关的既有卡片。
// **只读召回**：不新建讲解卡，也**不再回写**任何卡片。
// ⚠ 2026-09-22：原先这里还有一步「隐性复习回写」（更新被查看卡的 `review_count` +
//   `last_review`），已按 master 拍板 Q1=A 删除 —— 那条链路从来没有调用方，
//   自检里对应的场景也一并移除。详见本文件下方 `mark_viewed` 处的说明。
// 降级：bge-m3 不可用 → 仅关键词+时间线召回并明确「语义召回降级」提示；
//       召回为空 → 表达「无相关记忆」，不编造关联。
// 异步：召回在独立线程跑，不阻塞判读/浮窗主链路(<4s)。

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::log;

// —— 融合排序权重 / 阈值 ——
const SEM_THRESH: f64 = 0.55; // 语义相似度命中阈值
const TIME_NEAR_MIN: i64 = 30; // 时间邻近窗口（分钟）
const W_SEM: f64 = 0.55;
const W_KW: f64 = 0.30;
const W_TIME: f64 = 0.15;

// —— 查询上下文（来自本次判读/圈选）——
pub struct RecallQuery {
    pub evidence: String,
    pub verdict: String,
    pub ts: i64,
    pub window_label: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct RecallHit {
    pub file: String,
    pub title: String,
    pub score: f64,
    /// 命中依据：语义 / 关键词 / 时间（可为多个）
    pub basis: Vec<String>,
    pub semantic_sim: Option<f64>,
    pub keyword_hits: Vec<String>,
    pub same_window: bool,
    pub time_gap_min: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
pub struct RecallResult {
    pub hits: Vec<RecallHit>,
    pub total_candidates: usize,
    pub semantic_available: bool,
    /// "" 正常；非空=降级说明（如「语义召回降级」）
    pub degraded: String,
}

/// 图谱搜索只读本机笔记，避免每次输入都触发向量服务。
pub fn local_search(query: &str) -> Result<RecallResult, String> {
    let needle = query.trim().to_lowercase();
    let mut result = RecallResult {
        hits: vec![], total_candidates: 0, semantic_available: false, degraded: String::new(),
    };
    if needle.is_empty() { return Ok(result); }
    let dir = crate::vault_io::cards_dir();
    if !dir.exists() { return Ok(result); }
    let files = crate::vault_io::card_files(&dir)?;
    let matches = crate::vault_io::map_cards(&files, |file| -> std::io::Result<_> {
        let text = std::fs::read_to_string(&file.path)?;
        if !text.to_lowercase().contains(&needle) {
            return Ok(None);
        }
        let fm = crate::vault_io::frontmatter(&text);
        let title = fm.get("title").and_then(|t| t.as_str()).filter(|s| !s.is_empty())
            .unwrap_or_else(|| file.path.file_stem().and_then(|s| s.to_str()).unwrap_or_default());
        Ok(Some((title.to_owned(), title.to_lowercase().contains(&needle))))
    });
    // 仅有标题命中和正文命中两档分数。各保留有序的前 30 条，维持原来的稳定排序。
    let mut body_hits = Vec::new();
    for (file, found) in files.iter().zip(matches) {
        let Ok(found) = found else { continue };
        result.total_candidates += 1;
        let Some((title, in_title)) = found else { continue };
        let hits = if in_title { &mut result.hits } else { &mut body_hits };
        if hits.len() < 30 {
            hits.push(RecallHit {
                file: file.path.to_string_lossy().into_owned(),
                title, score: if in_title { 1.0 } else { 0.5 },
                basis: vec![], semantic_sim: None, keyword_hits: vec![needle.clone()],
                same_window: false, time_gap_min: None,
            });
        }
    }
    result.hits.extend(body_hits.into_iter().take(30 - result.hits.len()));
    Ok(result)
}

#[test]
fn graph_search_uses_only_present_cards() {
    let root = std::env::temp_dir().join(format!("kmp-local-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap()));
    let _env = crate::vault_io::TempVaultEnv::new(&root);
    let dir = crate::vault_io::cards_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let file = crate::vault_io::build_test_card(&dir, "demo", "---\ntitle: 标题\n---\nLocalTest\n");
    let result = local_search("localTEST").unwrap();
    assert_eq!(result.hits[0].title, "标题");
    assert!(!result.semantic_available);
    assert!(local_search("   ").unwrap().hits.is_empty());
    std::fs::remove_file(file).unwrap();
    assert!(local_search("localTEST").unwrap().hits.is_empty());
    for i in 0..35 {
        crate::vault_io::build_test_card(&dir, &format!("{i:02}"), format!("---\ntitle: {i:02}\n---\nLocalTest"));
    }
    crate::vault_io::build_test_card(&dir, "z", "---\ntitle: LocalTest\n---\n");
    crate::vault_io::build_test_card(&dir, "invalid", [0xff]);
    let result = local_search("localtest").unwrap();
    assert_eq!((result.total_candidates, result.hits.len()), (36, 30));
    assert_eq!(result.hits[0].title, "LocalTest");
    assert_eq!(result.hits[1].title, "00");
    assert_eq!(result.hits[29].title, "28");
    std::fs::remove_dir_all(root).unwrap();
}

// —— Vault 登记表条目（与 card_writer 写入的 card_dedup.json 兼容，缺字段容忍）——
#[derive(Deserialize, Serialize, Default, Clone)]
pub struct CardEntry {
    pub file: String,
    pub title: String,
    pub verdict: String,
    pub evidence: String,
    pub ts: i64,
    pub source: String,
    pub embed: Option<Vec<f32>>,
    pub window_label: Option<String>,
}

// 路径收敛——唯一实现 vault_io → kmp_dirs；此处仅薄委托
#[allow(dead_code)]
fn cards_dir_default() -> PathBuf {
    crate::vault_io::cards_dir()
}
#[allow(dead_code)]
fn index_dir_default() -> PathBuf {
    crate::vault_io::index_dir()
}

// ── P2-1（M7）：登记表按 mtime 缓存 ──
// 改动前每次调用都 `read_to_string` + 解析整个 `card_dedup.json`（内含全部 bge-m3 向量，
// 768 维 f32 序列化成 JSON 文本）。而召回搜索页是 **300ms 防抖的逐键触发** ——
// 卡片上千后每次按键都要重新解析数 MB JSON。
// 现以「路径 + 文件长度 + mtime」为键缓存；文件未变则**直接复用**（用 `Arc` 避免克隆向量）。
struct RegCache {
    path: PathBuf,
    len: u64,
    mtime_ms: u64,
    cards: std::sync::Arc<Vec<CardEntry>>,
}

static REG_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<RegCache>>> =
    std::sync::OnceLock::new();

/// (文件长度, mtime 毫秒)；文件不存在 → None。
fn file_stamp(p: &std::path::Path) -> Option<(u64, u64)> {
    let m = fs::metadata(p).ok()?;
    let mt = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    Some((m.len(), mt))
}

fn load_registry(index_dir: &PathBuf) -> std::sync::Arc<Vec<CardEntry>> {
    let p = index_dir.join("card_dedup.json");
    let stamp = file_stamp(&p);
    let cache = REG_CACHE.get_or_init(|| std::sync::Mutex::new(None));

    // 命中：路径一致且文件未变 → 直接复用（不重读、不重解析、不克隆向量）
    if let (Some((len, mt)), Ok(g)) = (stamp, cache.lock()) {
        if let Some(c) = g.as_ref() {
            if c.path == p && c.len == len && c.mtime_ms == mt {
                return std::sync::Arc::clone(&c.cards);
            }
        }
    }

    // 未命中：重读 + 解析（失败/缺文件 → 空表，与改动前行为一致）
    let cards = match fs::read_to_string(&p) {
        Ok(txt) => {
            #[derive(Deserialize, Default)]
            struct Wrap {
                cards: Vec<CardEntry>,
            }
            serde_json::from_str::<Wrap>(&txt)
                .map(|w| w.cards)
                .unwrap_or_default()
        }
        Err(_) => Vec::new(),
    };
    let arc = std::sync::Arc::new(cards);
    if let (Some((len, mt)), Ok(mut g)) = (stamp, cache.lock()) {
        *g = Some(RegCache {
            path: p,
            len,
            mtime_ms: mt,
            cards: std::sync::Arc::clone(&arc),
        });
    }
    arc
}

// —— 语义嵌入：统一入口（API 模式走 OpenAI 兼容端点，否则走 Ollama bge-m3）——
pub fn embed_text(text: &str) -> Result<Vec<f32>, String> {
    kmp_judge::api_embed_text(text)
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for i in 0..a.len() {
        dot += (a[i] as f64) * (b[i] as f64);
        na += (a[i] as f64) * (a[i] as f64);
        nb += (b[i] as f64) * (b[i] as f64);
    }
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

// —— 关键词分词：拉丁词(≥2 字母) + CJK 重叠二元组 ——
fn tokenize(s: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let chr: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chr.len() {
        let c = chr[i];
        if c.is_alphanumeric() {
            if c.is_ascii_alphanumeric() {
                let mut j = i;
                let mut w = String::new();
                while j < chr.len() && chr[j].is_ascii_alphanumeric() {
                    w.push(chr[j]);
                    j += 1;
                }
                if w.len() >= 2 {
                    tokens.push(w.to_lowercase());
                }
                i = j;
            } else {
                let mut j = i;
                while j < chr.len() && chr[j].is_alphanumeric() && !chr[j].is_ascii_alphanumeric() {
                    j += 1;
                }
                let run: Vec<char> = chr[i..j].to_vec();
                if run.len() == 1 {
                    tokens.push(run[0].to_string());
                } else {
                    for k in 0..run.len() - 1 {
                        let mut b = String::new();
                        b.push(run[k]);
                        b.push(run[k + 1]);
                        tokens.push(b);
                    }
                }
                i = j;
            }
        } else {
            i += 1;
        }
    }
    tokens
}

fn hay_text(card: &CardEntry) -> String {
    let t = card.title.to_lowercase();
    let v = card.verdict.to_lowercase();
    let e = card.evidence.to_lowercase();
    let w = card
        .window_label
        .as_ref()
        .map(|x| x.to_lowercase())
        .unwrap_or_default();
    format!("{t} {v} {e} {w}")
}

/// 关键词命中。**分词只做一次**（台账 8.3 #19 第 4 项「recall 重复分词」）。
///
/// 原实现把 `format!` + `tokenize(&qtext)` 放在这里 —— 而它在**每张卡**的循环体里被调用，
/// 于是同一个查询串被**重复分词 N 次**（N = 注册表卡片数）。分词结果与卡无关，
/// 提到主循环外算一次即可（行为完全等价：原来也是"按序取前 5 个命中 token"）。
fn keyword_hits(card: &CardEntry, tokens: &[String]) -> Vec<String> {
    let hay = hay_text(card);
    let mut seen = Vec::new();
    for tok in tokens {
        if !seen.contains(tok) && hay.contains(tok.as_str()) {
            seen.push(tok.clone());
            if seen.len() >= 5 {
                break;
            }
        }
    }
    seen
}

// —— 主召回：显式目录（自检用）；顶层 run_recall 走环境/默认目录 ——
fn run_recall_in(query: &RecallQuery, index_dir: &PathBuf, _cards_dir: &PathBuf) -> RecallResult {
    let cards = load_registry(index_dir);
    let total = cards.len();

    // 语义：KMP_RECALL_NO_SEM=1 强制降级（确定性自检语义不可用）
    //
    // B1 stage-1b 门禁：该变量只由 `recall::selftest()`（L627）设置，属自检类。
    // release 非测试构建下恒为 false ⇒ 语义照常尝试，生产行为不变。
    #[cfg(any(kmp_selftest, test))]
    let sem_forced_off = std::env::var("KMP_RECALL_NO_SEM").is_ok();
    #[cfg(not(any(kmp_selftest, test)))]
    let sem_forced_off = false;
    let qtext = format!("{} {}", query.evidence, query.verdict);
    // 空文本不做语义
    let qembed = if sem_forced_off || qtext.trim().is_empty() {
        Err("语义不可用".into())
    } else {
        embed_text(&qtext)
    };
    let semantic_available = qembed.is_ok();

    let mut hits = Vec::new();
    // 查询串分词**只做一次**，循环内复用（台账 #19 第 4 项，见 keyword_hits 的说明）
    let q_tokens = tokenize(&format!("{} {}", query.evidence, query.verdict));
    for card in cards.iter() {
        let sim = match &qembed {
            Ok(qe) => card
                .embed
                .as_ref()
                .map(|c| cosine(qe, c))
                .unwrap_or(0.0),
            Err(_) => 0.0,
        };
        let sem_hit = semantic_available && sim >= SEM_THRESH;

        let kh = keyword_hits(card, &q_tokens);
        let kw_hit = !kh.is_empty();

        let same_win = query
            .window_label
            .as_ref()
            .map(|w| !w.trim().is_empty() && Some(w) == card.window_label.as_ref())
            .unwrap_or(false);
        let gap_min = if card.ts > 0 && query.ts > 0 {
            ((query.ts - card.ts) / 60000).abs()
        } else {
            i64::MAX
        };
        let near_time = gap_min <= TIME_NEAR_MIN;
        let time_hit = same_win || near_time;

        if !sem_hit && !kw_hit && !time_hit {
            continue;
        }

        let mut basis = Vec::new();
        if sem_hit {
            basis.push("语义".into());
        }
        if kw_hit {
            basis.push("关键词".into());
        }
        if time_hit {
            basis.push("时间".into());
        }

        let kw_score = if kw_hit { (kh.len() as f64 * 0.4).min(1.0) } else { 0.0 };
        let time_score = if same_win {
            1.0
        } else if near_time {
            0.7
        } else {
            0.0
        };
        let score = W_SEM * sim + W_KW * kw_score + W_TIME * time_score;

        hits.push(RecallHit {
            file: card.file.clone(),
            title: card.title.clone(),
            score,
            basis,
            semantic_sim: if semantic_available { Some(sim) } else { None },
            keyword_hits: kh,
            same_window: same_win,
            time_gap_min: if card.ts > 0 { Some(gap_min) } else { None },
        });
    }

    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
 // M11：条数改由设置项 `recall_top_k` 决定（改动前硬编码 5，设置页形同虚设）
    hits.truncate(crate::settings::recall_top_k());

    let degraded = if !semantic_available {
        "语义召回降级".to_string()
    } else {
        String::new()
    };
    RecallResult {
        hits,
        total_candidates: total,
        semantic_available,
        degraded,
    }
}

// —— 顶层入口：三路召回 + 融合 top5（独立线程调用，不阻塞主链路）——
pub fn run_recall(query: &RecallQuery) -> RecallResult {
    run_recall_in(query, &index_dir_default(), &cards_dir_default())
}

// ⚠ 2026-09-22：`mark_viewed` / `mark_viewed_inner` 已整段删除（master 拍板 Q1=A）。
//
// 它原本做两件事：把 frontmatter `review_count` +1、把 `last_review` 改成"现在"。
// 但**从来没有任何调用方** —— 唯一入口 `main.rs::mark_card_viewed` 零前端调用，
// 所以它描述的"隐性复习"信号一直是空的。
//
// 删除前已核实的读取方（这两处的注释里已补上说明）：
//   · `converge.rs` 的「低频复习」判定读 `review_count`；
//   · FSRS 排程间隔 `1天 × 2.2^review_count`。
// 两者在删除前后**行为完全一致**（本来就恒为 0）—— 本次删除不改变任何行为，
// 只是把「没有人写这个字段」这个事实写进代码，免得下次有人以为这个信号在生效。
//
// 将来若要复活：应在**卡片详情页打开时**调用（那才是"看过"的语义），
// 并且必须同时把 `recall.rs` 自检里的「复习回写」场景补回来。

// ─────────────────────────────────────────────────────────────
// P0-4：SQLite 召回通道（覆盖判读卡 **与追问回答卡**）
// ─────────────────────────────────────────────────────────────
// 为什么必须另开一条：上面的 `card_dedup.json` 通道只登记**写卡成功**的判读卡，而追问产生的
// 回答卡只落 SQLite（不写 Vault）—— 用户用得最多的追问链路，其产出对召回完全不可见。
// `knowledge` + `knowledge_fts` + `unit_embed` 覆盖全部新体系卡（含追问回答卡与问题卡）。
//
// 两路融合（与旧通道同构，便于对照迁移前后的命中差异）：
//   · 关键词路：`knowledge::search_fts`（trigram 分词，支持中文子串）—— 永远可用；
//   · 语义路：`unit_embed` 向量余弦 —— best-effort。当前只有 offline 批跑回填过的卡有向量，
//     故「语义路 0 候选」是常态而非故障，`degraded` 会**如实说明**（不静默降级）。
// 全程只读；无命中返回空（不编造关联）。

/// 语义命中阈值（与旧通道 `SEM_THRESH` 同值，便于对照）
pub const MEM_DB_SEM_THRESH: f64 = 0.55;
const W_DB_SEM: f64 = 0.6;
const W_DB_KW: f64 = 0.4;

/// 一条 SQLite 召回命中。
#[derive(Debug, Clone, Serialize)]
pub struct MemoryHit {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub snippet: String,
    pub score: f64,
    /// 命中依据：`关键词` / `语义`（可为两者）
    pub basis: Vec<String>,
    pub semantic_sim: Option<f64>,
}

/// SQLite 召回结果。
#[derive(Debug, Clone, Serialize)]
pub struct MemoryRecall {
    pub hits: Vec<MemoryHit>,
    /// 参与语义路的向量条数（0 = 语义路实际未生效）
    pub embedded_candidates: usize,
    /// "" 正常；非空 = 降级说明
    pub degraded: String,
}

/// 载入全部 (id, code, title, summary, vec)。
fn load_unit_vectors(db: &Db) -> Result<Vec<(i64, String, String, String, Vec<f32>)>, String> {
    let conn = db.conn.lock();
    let mut stmt = conn
        .prepare(
            "SELECT k.id, k.code, k.title, k.summary, u.vec, u.dim
             FROM unit_embed u JOIN knowledge k ON k.code = u.code",
        )
        .map_err(|e| format!("unit_embed prepare 失败: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            let dim: i64 = row.get(5)?;
            let blob: Vec<u8> = row.get(4)?;
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                crate::graph::bincode_unpack(&blob, dim.max(0) as usize),
            ))
        })
        .map_err(|e| format!("unit_embed 读取失败: {e}"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| format!("unit_embed 遍历失败: {e}"))?;
    Ok(rows)
}

/// 从 SQLite 召回与 `query` 相关的既有知识卡（只读，线程内自持锁、不跨 await）。
pub fn recall_db(db: &Db, query: &str, limit: usize) -> MemoryRecall {
    let q = query.trim();
    // limit 由调用方传入（main.rs 取设置项 `recall_top_k`）；此处仅做安全 clamp
    let top = limit.clamp(1, 50);
    if q.is_empty() {
        return MemoryRecall { hits: Vec::new(), embedded_candidates: 0, degraded: String::new() };
    }

    struct Acc {
        id: i64,
        title: String,
        snippet: String,
        kw: f64,
        sem: f64,
        sim: Option<f64>,
    }
    let mut acc: std::collections::BTreeMap<String, Acc> = std::collections::BTreeMap::new();

    // ── 路① 关键词（FTS5 trigram；永远可用）──
    match crate::knowledge::search_fts(db, q, Some(top * 2)) {
        Ok(hits) => {
            for (i, h) in hits.iter().enumerate() {
                let s = 1.0 / (1.0 + i as f64); // rank 升序 → 位置衰减
                match acc.get_mut(&h.code) {
                    Some(a) => {
                        a.kw = s;
                        if a.snippet.is_empty() {
                            a.snippet = h.snippet.clone();
                        }
                    }
                    None => {
                        acc.insert(
                            h.code.clone(),
                            Acc {
                                id: h.id,
                                title: h.title.clone(),
                                snippet: h.snippet.clone(),
                                kw: s,
                                sem: 0.0,
                                sim: None,
                            },
                        );
                    }
                }
            }
        }
        Err(e) => log(&format!("[MEM][db] FTS 召回失败（跳过关键词路）: {e}")),
    }

    // ── 路② 语义（unit_embed，best-effort）──
    //
    // 顺序刻意是「先读向量 → **有向量才嵌入**」：`api_embed_text` 在 API 模式下发**网络**请求，
    // 而本函数跑在判读主线程（发送前）。若先嵌入再发现「库里没有向量」，就是每次判读白付一次往返。
    // 先看行数可把「无向量」这一常见情形（当前 unit_embed 仅由 offline 批跑回填过）降到**零网络**。
    //
    // 已知代价（接受并观测）：确有向量时会有一次嵌入往返（本地 ~50ms / 远程 ~200-500ms），
    // 故把 elapsed 打进日志；若后续实测挤压首字延迟预算，改法应是「召回预热」而非砍掉语义路。
    let mut degraded = String::new();
    let vectors = match load_unit_vectors(db) {
        Ok(v) => v,
        Err(e) => {
            degraded = format!("语义召回降级（{e}）");
            Vec::new()
        }
    };
    let embedded_candidates = vectors.len();
    if !vectors.is_empty() {
        let t_emb = std::time::Instant::now();
        match kmp_judge::api_embed_text(q) {
            Ok(qe) => {
                log(&format!(
                    "[MEM][db] 语义路嵌入耗时={}ms 候选={}",
                    t_emb.elapsed().as_millis(),
                    embedded_candidates
                ));
                for (id, code, title, summary, vec) in vectors {
                    let sim = crate::graph::cosine_f32(&qe, &vec);
                    if sim < MEM_DB_SEM_THRESH {
                        continue;
                    }
                    match acc.get_mut(&code) {
                        Some(a) => {
                            a.sem = sim;
                            a.sim = Some(sim);
                        }
                        None => {
                            acc.insert(
                                code,
                                Acc { id, title, snippet: summary, kw: 0.0, sem: sim, sim: Some(sim) },
                            );
                        }
                    }
                }
            }
            Err(e) => {
                let extra = format!("语义召回降级（{e}）");
                degraded = if degraded.is_empty() { extra } else { format!("{degraded}；{extra}") };
            }
        }
    } else if degraded.is_empty() {
        degraded = "语义召回未生效（unit_embed 暂无向量，本次仅关键词路）".to_string();
    }

    let mut hits: Vec<MemoryHit> = acc
        .into_iter()
        .map(|(code, a)| {
            let mut basis = Vec::new();
            if a.kw > 0.0 {
                basis.push("关键词".to_string());
            }
            if a.sem > 0.0 {
                basis.push("语义".to_string());
            }
            let snippet: String = a.snippet.chars().take(80).collect();
            MemoryHit {
                id: a.id,
                code,
                title: a.title,
                snippet: snippet.replace('\n', " ").trim().to_string(),
                score: W_DB_SEM * a.sem + W_DB_KW * a.kw,
                basis,
                semantic_sim: a.sim,
            }
        })
        .collect();
    hits.sort_by(|x, y| y.score.partial_cmp(&x.score).unwrap_or(std::cmp::Ordering::Equal));
    hits.truncate(top);

    MemoryRecall { hits, embedded_candidates, degraded }
}

/// 把召回结果渲染成注入 prompt 的【相关记忆】块；无命中 → `None`（不注入、不编造）。
///
/// 措辞刻意写「不要照搬、不要复述原句」并要求标注编号：记忆是**关联**依据，
/// 不是答案本身 —— 否则模型会把既有卡片的内容当成对本次圈选的解释（张冠李戴）。
pub fn render_memory_block(r: &MemoryRecall) -> Option<String> {
    if r.hits.is_empty() {
        return None;
    }
    let mut s = String::from(
        "【相关记忆】（用户知识库中的既有卡片，仅作关联参考：不要照搬、不要复述原句；\
         若确需引用请标注括号内的编号）\n",
    );
    for h in &r.hits {
        let snip = h.snippet.trim();
        if snip.is_empty() {
            s.push_str(&format!("- {}（{}）\n", h.title, h.code));
        } else {
            s.push_str(&format!("- {}（{}）：{}\n", h.title, h.code, snip));
        }
    }
    Some(s.trim_end().to_string())
}

// ================================================================
// 自检：三路各自命中 / 融合 top5 / 语义降级 / 空召回
// 在临时 Vault 造样例（含真实 bge-m3 向量），走 run_recall_in
// （2026-09-22：原第 6 项「复习回写」随 mark_viewed 链路一起删除）
// 全部经日志输出，可由 KMP_RECALL_SELFTEST=1 触发。
// ================================================================
pub fn rend_test_card(
    dir: &PathBuf,
    name: &str,
    window_label: &str,
    verdict: &str,
    evidence: &str,
    ts: i64,
    embed: Vec<f32>,
    reg_cards: &mut Vec<CardEntry>,
) -> String {
    let _ = fs::create_dir_all(dir);
    let md = format!(
        "---\ntitle: \"{name}\"\ntype: note\nstatus: 了解中\nverdict: \"{}\"\nevidence_text: \"{}\"\nwindow_label: \"{}\"\nts: {}\nsource: \"uia\"\nreview_count: 0\nlast_recall: \"0\"\n---\n\n{verdict}\n{evidence}\n",
        verdict.replace('"', "\\\""),
        evidence.replace('"', "\\\""),
        window_label.replace('"', "\\\""),
        ts
    );
    // 自检造卡统一收敛到 vault_io::build_test_card（通道唯一性扫描只豁免该测试作用域）
    let path = crate::vault_io::build_test_card(dir, name, &md);
    reg_cards.push(CardEntry {
        file: format!("{name}.md"),
        title: name.to_string(),
        verdict: verdict.to_string(),
        evidence: evidence.to_string(),
        ts,
        source: "uia".into(),
        embed: Some(embed),
        window_label: Some(window_label.to_string()),
    });
    path.to_string_lossy().into_owned()
}

pub fn selftest() {
    let tmp = PathBuf::from(std::env::var("TEMP").unwrap_or_else(|_| ".".into()))
        .join("kmp-recall-st");
    let _ = fs::remove_dir_all(&tmp);
    let cards_dir = tmp.join("vault\\认知卡片");
    let idx_dir = tmp.join("vault\\_assets\\_index");
    let _ = fs::create_dir_all(&idx_dir);
 // （L3 自检自包含化）：把 KMP_VAULT_* 临时指向本次的临时 vault。
    // 改动前不设 → 任何对临时 Vault 的写回走 assert_in_vault 时比对的是**环境里的**根，
    // 报「路径超出 Vault 范围，已拒绝」，使写回类断言永远失败（假警报）。
    // （2026-09-22：原「复习回写」场景已随 mark_viewed 删除，本行说明保留 ——
    //   它是 TempVaultEnv 存在的原因，与那个场景是否还在无关。）
    let _vault_env = crate::vault_io::TempVaultEnv::new(&tmp.join("vault"));

    log("[RECALL][selftest] 构造样例卡片（真实 bge-m3 向量）");
    let mut reg_cards: Vec<CardEntry> = Vec::new();
    let now = chrono::Local::now().timestamp_millis();

    // 仅在语义服务可用时嵌入；否则用占位向量（语义路在自检中会降级——这也正是降级自检）
    let embed = |t: &str| -> Vec<f32> {
        embed_text(t).unwrap_or_else(|_| vec![0.5; 4])
    };

    rend_test_card(
        &cards_dir,
        "Rust所有权",
        "无窗口",
        "Rust 所有权机制是安全的内存管理模型，借用与生命周期",
        "Rust ownership borrowing lifetimes",
        now - 5 * 60 * 1000,
        embed("Rust 所有权机制 借用 生命周期 ownership borrowing"),
        &mut reg_cards,
    );
    rend_test_card(
        &cards_dir,
        "Go并发",
        "无窗口",
        "Go 语言 goroutine 与 channel 的并发模型",
        "Go goroutine concurrency channel",
        now - 6 * 60 * 1000,
        embed("Go goroutine channel 并发模型"),
        &mut reg_cards,
    );
    // 同窗口 + 邻近时间样例：用于时间线召回
    rend_test_card(
        &cards_dir,
        "近期窗口笔记",
        "Visual Studio Code",
        "刚才在某窗口记下的相关笔记",
        "recent note same window",
        now - 2 * 60 * 1000,
        embed("recent note same window"),
        &mut reg_cards,
    );

    let wrap = serde_json::json!({ "cards": reg_cards });
    let _ = fs::write(idx_dir.join("card_dedup.json"), serde_json::to_string_pretty(&wrap).unwrap());

    // 场景1：语义近义 → 应命中 Rust所有权
    let q1 = RecallQuery {
        evidence: "ownership borrowing and lifecycle model".into(),
        verdict: "铁锈所有权的生命期机制".into(),
        ts: now,
        window_label: Some("无窗口".into()),
    };
    run_selftest_case(&q1, &idx_dir, &cards_dir, "①语义近义");

    // 场景2：关键词重叠 → 应命中 Go并发
    let q2 = RecallQuery {
        evidence: "goroutine channel".into(),
        verdict: "渠道并发".into(),
        ts: now,
        window_label: Some("无窗口".into()),
    };
    run_selftest_case(&q2, &idx_dir, &cards_dir, "②关键词重叠");

    // 场景3：同窗口 + 邻近时间 → 应命中近期窗口笔记
    let q3 = RecallQuery {
        evidence: "something about current window".into(),
        verdict: "当前窗口内容".into(),
        ts: now,
        window_label: Some("Visual Studio Code".into()),
    };
    run_selftest_case(&q3, &idx_dir, &cards_dir, "③时间线(同窗口近期)");

    // 场景4（降级）：强制语义不可用 → 仅关键词+时间线，degraded 提示
    std::env::set_var("KMP_RECALL_NO_SEM", "1");
    let q4 = RecallQuery {
        evidence: "goroutine channel".into(),
        verdict: "渠道并发".into(),
        ts: now,
        window_label: Some("无窗口".into()),
    };
    run_selftest_case(&q4, &idx_dir, &cards_dir, "④语义降级");
    std::env::remove_var("KMP_RECALL_NO_SEM");

    // 场景5：无相关 → 应空召回（用空登记表，避免时间线自动命中近期卡）
    let idx_empty = tmp.join("vault\\_index_empty");
    let _ = fs::create_dir_all(&idx_empty);
    let _ = fs::write(
        idx_empty.join("card_dedup.json"),
        r#"{"cards": []}"#,
    );
    let q5 = RecallQuery {
        evidence: "quantum tunneling in superconductors".into(),
        verdict: "量子隧穿".into(),
        ts: now,
        window_label: Some("无窗口".into()),
    };
    let r5 = run_recall_in(&q5, &idx_empty, &cards_dir);
    log(&format!(
        "[RECALL][selftest] ⑤空召回: 命中 {} 条 候选={} → {}",
        r5.hits.len(),
        r5.total_candidates,
        if r5.hits.is_empty() {
            "无相关记忆（不编造）"
        } else {
            "异常：不应有命中"
        }
    ));

    // 2026-09-22：**原场景⑥「复习回写」已删除**（master 拍板 Q1=A）。
    // 它断言的正是 `mark_viewed` 写 `review_count` + `last_review` 这件事，
    // 而那条链路没有任何调用方 —— 自检在验证一个生产上永远不会发生的动作。
    // 删除后场景编号保持 ①~⑤ 连续。
    log("[RECALL][selftest] 自检结束");
}

fn run_selftest_case(q: &RecallQuery, idx: &PathBuf, cards: &PathBuf, tag: &str) {
    let r = run_recall_in(q, idx, cards);
    if r.hits.is_empty() {
        log(&format!(
            "[RECALL][selftest] {tag}: 无相关记忆（hits=0） degraded=\"{}\" 候选={}",
            r.degraded,
            r.total_candidates
        ));
        return;
    }
    for (i, h) in r.hits.iter().enumerate() {
        log(&format!(
            "[RECALL][selftest] {tag} top{} file={} title=\"{}\" score={:.3} 依据=[{}] sim={} kw={:?} 同窗={}",
            i + 1,
            h.file,
            h.title,
            h.score,
            h.basis.join("/"),
            h.semantic_sim
                .map(|s| format!("{:.3}", s))
                .unwrap_or_else(|| "n/a".into()),
            h.keyword_hits,
            h.same_window
        ));
    }
    log(&format!(
        "[RECALL][selftest] {tag}: 命中 {} 条 degraded=\"{}\" 候选={}",
        r.hits.len(),
        r.degraded,
        r.total_candidates
    ));
}

#[cfg(test)]
mod db_tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::knowledge::{insert_knowledge, KnowledgeMeta};

    fn seed() -> Db {
        let db = open_in_memory().expect("内存库");
        let meta = |t: &str, b: &str| KnowledgeMeta {
            title: t.into(),
            summary: "一句话摘要".into(),
            body_md: b.into(),
        };
        insert_knowledge(
            &db,
            "web:rust",
            None,
            &meta("Rust 所有权", "每个值同一时刻只有一个所有者，借用检查器在编译期校验借用合法性"),
        )
        .expect("卡1");
        insert_knowledge(
            &db,
            "web:go",
            None,
            &meta("Go 并发", "goroutine 与 channel 构成的并发模型"),
        )
        .expect("卡2");
        db
    }

 /// P0-4 回归守卫：SQLite 召回必须能命中「只落库、未写 Vault」的卡
    /// —— 这正是旧 `card_dedup.json` 通道看不见的那一类（追问回答卡）。
    #[test]
    fn recall_db_hits_sqlite_only_card() {
        let db = seed();
        let res = recall_db(&db, "借用检查器", 5);
        assert!(
            !res.hits.is_empty(),
            "应能召回含『借用检查器』的卡（degraded={}）",
            res.degraded
        );
        assert!(
            res.hits.iter().any(|h| h.title.contains("所有权")),
            "命中应包含 Rust 所有权，实际: {:?}",
            res.hits.iter().map(|h| h.title.clone()).collect::<Vec<_>>()
        );
        // 无向量 → 语义路必须**如实标注未生效**（不静默降级）
        assert_eq!(res.embedded_candidates, 0, "seed 未写 unit_embed，候选应为 0");
        assert!(
            res.degraded.contains("语义"),
            "无向量时应说明语义路未生效: {}",
            res.degraded
        );
    }

    /// 空查询与无命中都必须安全：不编造关联、不渲染记忆块。
    #[test]
    fn recall_db_empty_and_no_match() {
        let db = seed();
        assert!(recall_db(&db, "   ", 5).hits.is_empty(), "空查询应短路返回空");

        let res = recall_db(&db, "量子隧穿与超导能隙", 5);
        assert!(
            render_memory_block(&res).is_none(),
            "无命中时不得渲染记忆块（不编造关联），实际 hits={:?}",
            res.hits
        );
    }

    /// 渲染形状：固定段头 + 「不要照搬」约束 + 编号（供模型引用）。
    #[test]
    fn render_memory_block_shape() {
        let db = seed();
        let res = recall_db(&db, "借用检查器", 5);
        let block = render_memory_block(&res).expect("有命中应渲染");
        assert!(block.starts_with("【相关记忆】"), "应有固定段头: {block}");
        assert!(
            block.contains("不要照搬"),
            "必须声明记忆仅作关联参考、不得照搬: {block}"
        );
        let top = &res.hits[0];
        assert!(top.code.len() >= 8, "编号应形如 8+2n hex: {}", top.code);
        assert!(block.contains(&top.code), "块内应含编号以便模型引用: {block}");
        assert!(block.contains(&top.title), "块内应含标题: {block}");
    }

 /// P2-1（M7）回归守卫：登记表按「路径 + 长度 + mtime」缓存，
    /// **文件一变必须重读**（否则召回会永远用旧的登记表 —— 比慢更糟）。
    #[test]
    fn registry_cache_reuses_and_reloads_on_change() {
        let dir = std::env::temp_dir().join(format!("kmp-regcache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("card_dedup.json");

        let one = r#"{"cards":[{"file":"a.md","title":"甲","verdict":"v","evidence":"e","ts":1,"source":"uia"}]}"#;
        fs::write(&p, one).unwrap();
        let first = load_registry(&dir);
        assert_eq!(first.len(), 1, "首读应拿到 1 条");
        assert_eq!(first[0].title, "甲");

        // 文件未变 → 复用同一份（Arc 指针相同 ⇒ 没重读、没重解析、没克隆向量）
        let again = load_registry(&dir);
        assert!(
            std::sync::Arc::ptr_eq(&first, &again),
            "文件未变时应复用缓存"
        );

        // 内容变化（长度也变，规避 mtime 粒度）→ 必须重读
        let two = r#"{"cards":[{"file":"a.md","title":"甲","verdict":"v","evidence":"e","ts":1,"source":"uia"},{"file":"b.md","title":"乙","verdict":"v","evidence":"e","ts":2,"source":"uia"}]}"#;
        fs::write(&p, two).unwrap();
        let after = load_registry(&dir);
        assert_eq!(after.len(), 2, "文件变化后必须重读，否则召回一直用旧登记表");

        // 文件被删除 → 空表（与改动前行为一致，不 panic）
        let _ = fs::remove_file(&p);
        assert!(load_registry(&dir).is_empty(), "缺文件应返回空表");

        let _ = fs::remove_dir_all(&dir);
    }
}
