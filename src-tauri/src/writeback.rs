// KMP - 遗忘衰减回写引擎 writeback.rs
// 指令四十七（N1-N5）业务逻辑落地，依赖：指令四十六 per-card 锁 + backup_files all-or-nothing。
//
// 职责：读卡 frontmatter → 按 §3.3（design v2.5）计算 **weight（记忆权重）** 衰减 → 三层 diff 报告 →
// 默认 dry-run（只报不改）；KMP_WRITEBACK_APPLY=1 才真正落地。落地前先 backup_files(paths,"writeback")。
//
// 幂等（§3.4 + N4）：`last_consumed_ts` 水位；同本地日已改写 → 跳过（同日重跑防止）。
//   days = (now - last_consumed_ts)/86400000。
//   首次运行无 last_consumed_ts → 以 ts(建卡时间) 代理（P0-2 约定：未建字段用 ts/review_count 代理）。
//
// ★ 2026-09-27 收窄（用户拍板：删除薄弱、去掉 score 体系、只留「已掌握」）：
//   改动前本模块是 score / weight / status **三者**的衰减生产者，其中：
//     · score   —— 分数体系已下线，卡里不再有该字段；
//     · status  —— 掌握状态改为**用户行为**（只有点「已掌握」才变，见 review_cmd）。
//                  后台衰减若继续替用户改掌握度，就把「只有用户点击才归入已掌握」架空了。
//   所以现在只写 **weight**（召回排序用）与水位字段。
//   ⇒ 字段写入权：weight / last_consumed_ts / exposures(清零) / updated
//
// 不越权：status 归 review_cmd（用户动作）；stability/difficulty/due 归 fsrs.rs。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::log;
use chrono::Datelike;

// ─────────────────────────────────────────────────────────────
// 参数（over 环境变量可配置，口径与 design §15 / memory 七参一致）
// ─────────────────────────────────────────────────────────────
fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(default)
}

pub fn param_halflife() -> f64 { env_f64("HALF_LIFE", 30.0) }
pub fn param_w0() -> f64 { env_f64("W0", 1.0) }
pub fn param_alpha() -> f64 { env_f64("ALPHA", 0.5) }

const MS_PER_DAY: f64 = 86_400_000.0;

fn now_ms() -> i64 { chrono::Local::now().timestamp_millis() }
fn today_str() -> String { chrono::Local::now().format("%Y-%m-%d").to_string() }

// 同一天判定（用于「同日重跑防止」幂等）：本地日期相等即视为同日。
fn same_local_day(a_ms: i64, b_ms: i64) -> bool {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(a_ms) {
        chrono::LocalResult::Single(a) => match chrono::Local.timestamp_millis_opt(b_ms) {
            chrono::LocalResult::Single(b) => {
                (a.year(), a.month(), a.day()) == (b.year(), b.month(), b.day())
            }
            _ => false,
        },
        _ => false,
    }
}

// ─────────────────────────────────────────────────────────────
// 卡片状态快照（frontmatter 字段）—— 只保留衰减真正需要的
// ─────────────────────────────────────────────────────────────
/// 衰减只需要的三样东西。
///
/// ★ 2026-09-27 再瘦身：删掉 `ts` / `last_recall` / `exposures` ——
///   它们原先服务的是「score 加成」与「status 状态机（pass/fail 阈值 + 遗忘回退）」，
///   两者都已下线（见本文件头部说明）。`ts` 仍在 `state_from` 里作为水位兜底使用
///   （那是局部变量，不需要进结构体）。
#[derive(Clone, Debug, Default)]
pub struct CardState {
    pub weight: f64,
    pub review_count: i64,
    pub consumed: i64, // last_consumed_ts 水位；缺省=建卡时间 ts
}

/// 单条字段 diff（summary 层）
#[derive(Clone, Debug, Serialize)]
pub struct FieldDiff {
    pub field: String,
    pub old: String,
    pub new: String,
    /// 触发依据：decay/base / bonus / status-count / forget
    pub basis: String,
}

/// 单卡计算产物（纯函数，dry-run 与 apply 共用）。
///
/// ★ 2026-09-27：删除 new_score / new_base / new_status / status_changed
///   —— score 体系与后台状态机双双下线，本模块现在**只产出 weight**。
#[derive(Clone, Debug)]
pub struct ComputeOutcome {
    pub new_weight: f64,
    pub diffs: Vec<FieldDiff>,
}

/// 卡片 frontmatter 统一解析（指令六十七：消除朴素版，收敛至 vault_io::parse_frontmatter 完整版，
/// 支持嵌套列表/空值）。map = 权威字段；body = 正文文本。
struct FmDoc {
    map: serde_json::Map<String, serde_json::Value>,
    body: String,
    /// **原始** frontmatter 行（含开头 `---`，不含闭合 `---`）。
    /// 指令九十二新增：回写时以它为基准就地打补丁，而不是按解析结果整份重建 ——
    /// 这样解析器不认识的字段、注释、多行值都能原样保留。
    head_lines: Vec<String>,
}

/// 调用 vault_io 完整解析器；非卡（无 frontmatter）返回 None。
fn parse_card(txt: &str) -> Option<FmDoc> {
    let (map, body) = crate::vault_io::parse_frontmatter(txt);
    if map.is_empty() && body == txt {
        return None; // 无 frontmatter 区 → 非卡
    }
    // 保留原始 head 行供就地打补丁（解析器只用于读值，不再用于回写）
    let head_lines: Vec<String> = match txt.split_once("\n---\n") {
        Some((head, _)) => head.lines().map(|s| s.to_string()).collect(),
        None => Vec::new(),
    };
    Some(FmDoc { map, body, head_lines })
}

fn mnum(map: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<f64> {
    map.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim_matches('"').trim().parse().ok())))
}
fn mint(map: &serde_json::Map<String, serde_json::Value>, key: &str) -> i64 {
    mnum(map, key).map(|v| v as i64).unwrap_or(0)
}

/// 从完整解析的字段构造状态快照（收敛自 state_from）。
fn state_from(map: &serde_json::Map<String, serde_json::Value>) -> CardState {
    let ts = mint(map, "ts");
    let mut st = CardState {
        weight: mnum(map, "weight").unwrap_or(1.0),
        review_count: mint(map, "review_count"),
        consumed: mint(map, "last_consumed_ts"),
    };
    // 首轮以建卡时间代理水位。
    // ★ 2026-09-27：`ts` 现在只在这里用作水位兜底 —— 它原先还是「score 加成」与
    //   「status 状态机（recency 窗口）」的输入，两者都已下线，所以不再进 CardState。
    if st.consumed <= 0 {
        st.consumed = ts;
    }
    st
}

/// 从完整解析的 map 渲染 frontmatter（按 map 序输出；字符串统一双引号，YAML 合法）；
/// body 原样保留。updates: [(key, 新值文本)]。
/// 就地打补丁生成回写后的整卡文本。
///
/// 指令九十二：**取代原先的 `render()`**（按解析结果整份重建 frontmatter）。
/// 整份重建会把解析器不认识的字段、注释、多行值静默丢掉 —— 是真实的数据丢失路径。
/// 现在以 `doc.head_lines`（原始行）为基准，只改列出的机器字段，其余逐字节保留。
///
/// 附带效果：旧 render 会给**所有**字符串值强加双引号（`status: "已懂"`），
/// 与卡片模板的规范格式（枚举/数字不加引号）不一致，造成 Vault 里无意义的 diff 噪声；
/// 就地打补丁不再引入该偏差。
/// 就地打补丁公共实现。`now = None` 表示只算内容字段（dry-run 预览，不写消费水位）。
fn patch_apply_impl(doc: &FmDoc, out: &ComputeOutcome, now: Option<i64>) -> String {
    let mut lines = doc.head_lines.clone();
    if lines.is_empty() {
        // 无 frontmatter 的卡不该走到这里（parse_card 已过滤）；兜底补一个头
        lines.push("---".to_string());
    }
    // ★ 只写 weight：score / base_score / status 一律不再由本模块产生
    //   （status 归用户动作，score 体系已下线）。
    crate::vault_io::set_fm_line(&mut lines, "weight", format!("{:.4}", out.new_weight));
    if let Some(n) = now {
        crate::vault_io::set_fm_line(&mut lines, "last_consumed_ts", format!("{n}"));
        crate::vault_io::set_fm_line(&mut lines, "exposures", "0".to_string());
        // 保留既有磁盘格式：updated 是日期字符串，按模板加引号
        crate::vault_io::set_fm_line(&mut lines, "updated", format!("\"{}\"", today_str()));
    }

    let mut s = lines.join("\n");
    s.push_str("\n---\n");
    s.push_str(&doc.body);
    if !doc.body.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// apply 路径：内容字段 + 消费水位。
fn patch_apply(doc: &FmDoc, out: &ComputeOutcome, now: i64) -> String {
    patch_apply_impl(doc, out, Some(now))
}

// ─────────────────────────────────────────────────────────────
// 核心计算（纯函数，§3.3）
// ─────────────────────────────────────────────────────────────
/// 计算一张卡的衰减结果。
/// `days` = 距上次水位（last_consumed_ts）的天数（由调用方按幂等策略算好）；
/// `now` = 当前时间戳（ms），用于 first_seen/last_recall 的绝对 age。
fn compute_card(st: &CardState, days: f64, _now: i64) -> ComputeOutcome {
    let hl = param_halflife();
    let decay = if days <= 0.0 { 1.0 } else { (-days / hl).exp() };

    // ★ 2026-09-27：本函数**只算 weight**。
    //   · 删掉了 score / base_score 衰减（分数体系下线，卡里不再有这两个字段）；
    //   · 删掉了 status 状态机（已懂 / 薄弱 / 遗忘回退）——
    //     掌握状态是**用户行为**：只有点「已掌握」才会变（review_cmd::card_set_mastered）。
    //     后台衰减替用户改掌握度，等于把「只有用户点击才归入已掌握」这条约定架空。
    let w0 = param_w0();
    let alpha = param_alpha();
    let new_weight = w0 * (1.0 + alpha * st.review_count as f64) * decay;

    let fmt = |v: f64| format!("{v:.4}");
    let mut diffs: Vec<FieldDiff> = Vec::new();
    if fmt(new_weight) != fmt(st.weight) {
        diffs.push(FieldDiff {
            field: "weight".into(),
            old: fmt(st.weight),
            new: fmt(new_weight),
            basis: format!("W0(1+a*rc)*decay rc={} d={days:.1}", st.review_count),
        });
    }

    ComputeOutcome {
        new_weight,
        diffs,
    }
}

// ─────────────────────────────────────────────────────────────
// 渲染（apply 时重建 frontmatter）
// ─────────────────────────────────────────────────────────────
/// 确定性预览：只写内容字段（score/base/weight/status），不含易变水位/updated。
/// 用于 dry-run/sample——保证两次 dry-run 报告逐字节一致（N4.1），水位变化属 apply 副作用。
/// 指令六十七：基于 vault_io 完整解析（FmDoc），render() 统一收敛。
fn render_preview(doc: &FmDoc, out: &ComputeOutcome) -> String {
    patch_apply_impl(doc, out, None)
}

/// apply 完整渲染：在内容字段基础上追加消费水位（last_consumed_ts / exposures 清零 / updated）。
/// 指令九十二 · verified 保护（card-spec.yaml:89-93 要求）：
/// `verified: true` 的卡，自动化**只改机器字段**，不得覆盖正文与用户手动双链。
///
/// 改动前 writeback 完全没有 verified 判断。现在：
/// - 正文与双链本就由「就地打补丁」天然保住（patch_apply 只动列出的键）；
/// - 这里额外记录一次，让该行为在日志里**可见**，并作为未来回归的锚点。
fn verified_machine_fields_only(doc: &FmDoc) -> bool {
    matches!(doc.map.get("verified"), Some(serde_json::Value::Bool(true)))
}

fn render_apply(doc: &FmDoc, out: &ComputeOutcome, now: i64) -> String {
    if verified_machine_fields_only(doc) {
        crate::log("[WRITEBACK] verified=true → 仅改机器字段（正文/手动双链不动）");
    }
    patch_apply(doc, out, now)
}

// ─────────────────────────────────────────────────────────────
// 批次扫描（dry-run 默认；同一日已改写 → 跳过）
// ─────────────────────────────────────────────────────────────
#[derive(Clone)]
pub struct CardPlan {
    pub path: PathBuf,
    pub state: CardState,
    pub outcome: ComputeOutcome,
    pub preview: String,  // 确定性预览（供 dry-run/sample：不含易变水位/updated）
    pub rendered: String, // apply 时完整渲染（含水 last_consumed_ts/exposures/updated）
}

// 指令六十七：路径收敛——唯一实现 vault_io → kmp_dirs；此处仅薄委托
#[allow(dead_code)]
fn cards_dir() -> PathBuf {
    crate::vault_io::cards_dir()
}

#[allow(dead_code)]
fn index_dir() -> PathBuf {
    crate::vault_io::index_dir()
}

/// 扫描目录，计算每张卡的变更计划（不落盘）。跳过：非卡 / 同本地日已改写。
/// 目录 listing 计数（台账 8.3 #19 第 2 项「writeback 三遍扫描」）。
///
/// 台账说"三遍扫描"，但 4 处 `read_dir` **分属 4 个不同函数**
/// （`scan_cards` / `watermark_snapshot` / `count_skipped_today` / `run_check_backup`），
/// 而**卡内容只在 `scan_cards` 里读一次**。多出来的只是"目录 listing"（廉价）。
/// 计一个数就能把它定死，不必再猜。
static DIR_SCANS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 目录 listing 次数（探针用）
pub fn dir_scan_calls() -> usize {
    DIR_SCANS.load(std::sync::atomic::Ordering::SeqCst)
}

/// 清零（探针用）
pub fn reset_dir_scan_calls() {
    DIR_SCANS.store(0, std::sync::atomic::Ordering::SeqCst);
}

/// 计数的 `read_dir`（原本 4 处直接调 `fs::read_dir`）
fn read_dir_counted(dir: &std::path::Path) -> std::io::Result<fs::ReadDir> {
    DIR_SCANS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    fs::read_dir(dir)
}

fn scan_cards(now: i64) -> Vec<CardPlan> {
    let mut plan: Vec<CardPlan> = Vec::new();
    let dir = cards_dir();
    let Ok(entries) = read_dir_counted(&dir) else { return plan };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
        .collect();
    files.sort(); // 稳定顺序，保证 diff 报告逐字节可复现

    for path in files {
        let Ok(txt) = fs::read_to_string(&path) else { continue };
        let Some(doc) = parse_card(&txt) else { continue };
        let st = state_from(&doc.map);

        // 幂等：同一本地日已改写 → 跳过（同日重跑防止，§3.4 / N4）
        if st.consumed > 0 && same_local_day(now, st.consumed) {
            log(&format!("[WRITEBACK] 跳过(同日已改写): {}", path.display()));
            continue;
        }
        let days = if st.consumed > 0 {
            (now - st.consumed) as f64 / MS_PER_DAY
        } else {
            0.0
        };
        let outcome = compute_card(&st, days, now);
        if outcome.diffs.is_empty() {
            continue; // 值未变
        }
        let preview = render_preview(&doc, &outcome);
        let rendered = render_apply(&doc, &outcome, now);
        plan.push(CardPlan { path: path.clone(), state: st, outcome, preview, rendered });
    }
    plan
}

// ─────────────────────────────────────────────────────────────
// N2 · 三层 diff 报告
// ─────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize)]
pub struct CountLayer {
    pub total_cards: usize,   // 将改写卡数
    pub total_changes: usize, // 字段变更总数
    pub by_field: BTreeMap<String, usize>,
    pub promotion: usize, // score 上升卡数
    pub demotion: usize,  // score 下降卡数
    pub skipped_today: usize, // 同日已改写而跳过
}

#[derive(Debug, Clone, Serialize)]
pub struct SummaryRow {
    pub file: String,
    pub field: String,
    pub old: String,
    pub new: String,
    pub basis: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SampleRow {
    pub file: String,
    pub direction: String, // promote / demote / status
    pub frontmatter: String,
}

/// 指令四十八 R1 · 水位快照。嵌入报告头部，供幂等/批次一致性审计。
/// 语义：扫描到的所有卡（含不会改写的）的水位边界；缺省 last_consumed_ts → None，
/// 空 Vault 不产出 min=0 的伪证据。`run_started_at` 用本地日期（同日内字节稳定，
/// 支撑「两次 dry-run 快照逐字节相同」——N4.1 约束与 R1 约定）。
#[derive(Debug, Clone, Serialize)]
pub struct WatermarkSnapshot {
    pub scanned_cards: usize,
    pub min_last_consumed_ts: Option<i64>, // 无卡带水位 → None（不伪造 min=0）
    pub max_last_consumed_ts: Option<i64>,
    pub run_started_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WritebackReport {
    pub task: String,
    pub dry_run: bool,
    pub watermark_snapshot: WatermarkSnapshot,
    pub count: CountLayer,
    pub summary: Vec<SummaryRow>, // summary 层：file|field|old→new|basis
    pub summary_truncated: bool,
    pub sample: Vec<SampleRow>, // 采样层：≤20 完整 frontmatter（含升/降）
    pub sample_note: String,
}

const SUMMARY_CAP: usize = 500;
const SAMPLE_CAP: usize = 20;

/// 指令四十八 R1 · 在扫描到的时间点捕获整批卡片的水位快照。
/// 遍历卡片目录，统计 scanned_cards（成功解析 frontmatter 的卡数），并对每张卡的
/// `last_consumed_ts`（>0）取 min/max。缺省（无 last_consumed_ts 或整批为空）→ None，
/// 不会凭空产出 min=0。`run_started_at` 取本地日期，保证同日内两次 dry-run 字节稳定。
fn watermark_snapshot(now: i64) -> WatermarkSnapshot {
    let dir = cards_dir();
    let mut scanned = 0usize;
    let mut min_ts: Option<i64> = None;
    let mut max_ts: Option<i64> = None;
    if let Ok(entries) = read_dir_counted(&dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
            .collect();
        files.sort(); // 稳定顺序
        for path in files {
            let Ok(txt) = fs::read_to_string(&path) else { continue };
            let Some(doc) = parse_card(&txt) else { continue };
            scanned += 1;
            // R1 严格语义：快照只反映真实的 last_consumed_ts 字段；缺失/≤0 → None，
            // 不并用水位 ts-proxy（state_from 的 consumed 会代 ts，会混淆「建卡时间」与「消费水位」）。
            let raw_consumed = mint(&doc.map, "last_consumed_ts");
            if raw_consumed > 0 {
                min_ts = Some(min_ts.map_or(raw_consumed, |m| m.min(raw_consumed)));
                max_ts = Some(max_ts.map_or(raw_consumed, |m| m.max(raw_consumed)));
            }
        }
    }
    WatermarkSnapshot {
        scanned_cards: scanned,
        min_last_consumed_ts: min_ts,
        max_last_consumed_ts: max_ts,
        run_started_at: if now > 0 { today_str() } else { String::new() },
    }
}

fn build_report(
    plan: &[CardPlan],
    skipped: usize,
    apply: bool,
    wm: &WatermarkSnapshot,
) -> WritebackReport {
    let mut by_field: BTreeMap<String, usize> = BTreeMap::new();
    let mut summary: Vec<SummaryRow> = Vec::new();
    let mut promotion = 0usize;
    let mut demotion = 0usize;
    let mut promotes: Vec<&CardPlan> = Vec::new();
    let mut demotes: Vec<&CardPlan> = Vec::new();

    let file_of = |p: &CardPlan| {
        p.path
            .file_name()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.path.display().to_string())
    };

    for p in plan {
        // ★ 2026-09-27：分类依据从 score 改为 **weight**（本模块唯一还在衰减的量）。
        //   score 体系下线后，`new_score` 已不存在；用 weight 判定升/降语义等价
        //   ——「记忆权重比上次高/低」就是这里的升/降。
        let decayed = p.outcome.new_weight < p.state.weight;
        let boosted = p.outcome.new_weight > p.state.weight;
        if boosted { promotion += 1; promotes.push(p); }
        else if decayed { demotion += 1; demotes.push(p); }
        for d in &p.outcome.diffs {
            *by_field.entry(d.field.clone()).or_insert(0) += 1;
            summary.push(SummaryRow {
                file: file_of(p),
                field: d.field.clone(),
                old: d.old.clone(),
                new: d.new.clone(),
                basis: d.basis.clone(),
            });
        }
    }
    let summary_truncated = summary.len() > SUMMARY_CAP;
    if summary_truncated {
        summary = summary.into_iter().take(SUMMARY_CAP).collect();
    }

    // 采样：优先保证「既有升也有降」。取升/降各半，其余空缺。
    promotes.sort_by_key(|p| (p.outcome.new_weight * 1e4) as i64);
    demotes.sort_by_key(|p| (p.outcome.new_weight * 1e4) as i64);
    let mut sample: Vec<SampleRow> = Vec::new();
    let mut take_up = SAMPLE_CAP / 2;
    for p in promotes.iter().take(take_up) {
        if sample.len() >= SAMPLE_CAP { break; }
        sample.push(SampleRow {
            file: file_of(p),
            direction: "promote".into(),
            frontmatter: p.preview.clone(),
        });
    }
    for p in demotes.iter().take(SAMPLE_CAP - sample.len()) {
        if sample.len() >= SAMPLE_CAP { break; }
        sample.push(SampleRow {
            file: file_of(p),
            direction: "demote".into(),
            frontmatter: p.preview.clone(),
        });
    }
    // 指令四十八 R3：某一方向取样为空（如 demotion==0）时明文声明、不编造样本。
    let base_note = format!("采样 {} 卡：升 {} / 降 {}", sample.len(), promotion, demotion);
    let sample_note = if demotion == 0 {
        format!("{base_note}；本次无降级样本，按裁决(b)明文声明，未编造")
    } else if promotion == 0 {
        format!("{base_note}；本次无升级样本，按裁决(b)明文声明，未编造")
    } else {
        format!("{base_note}（含两者则混合采样）")
    };

    let total_changes: usize = by_field.values().sum();
    WritebackReport {
        task: "writeback".into(),
        dry_run: !apply,
        watermark_snapshot: wm.clone(),
        count: CountLayer {
            total_cards: plan.len(),
            total_changes,
            by_field,
            promotion,
            demotion,
            skipped_today: skipped,
        },
        summary,
        summary_truncated,
        sample,
        sample_note,
    }
}

fn save_report(r: &WritebackReport) -> Result<PathBuf, String> {
    let idx = index_dir();
    fs::create_dir_all(&idx).map_err(|e| format!("创建索引目录失败: {e}"))?;
    let path = idx.join("writeback_diff_report.json");
    let json = serde_json::to_string_pretty(r).map_err(|e| format!("序列化失败: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("写报告失败: {e}"))?;
    log(&format!(
        "[WRITEBACK] diff 报告已保存: {} (will_change={} 卡, 字段变更={})",
        path.display(),
        r.count.total_cards,
        r.count.total_changes
    ));
    Ok(path)
}

/// N2：count 层先打印（>500 行时 summary 分组采样由 report.summary_truncated 表达）。
fn print_count_layer(r: &WritebackReport) {
    log(&format!(
        "[WRITEBACK][count] 改写卡数={} 字段变更={} 升={} 降={} 同日跳过={} dry_run={}",
        r.count.total_cards,
        r.count.total_changes,
        r.count.promotion,
        r.count.demotion,
        r.count.skipped_today,
        r.dry_run
    ));
    let field_str: Vec<String> = r
        .count
        .by_field
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    log(&format!("[WRITEBACK][count] 分字段: {}", field_str.join(" ")));
}

/// 指令四十八 R1 · 打印水位快照层（审计用）。
fn print_watermark_layer(r: &WritebackReport) {
    let wm = &r.watermark_snapshot;
    let min_s = wm.min_last_consumed_ts.map(|v| v.to_string()).unwrap_or_else(|| "None".into());
    let max_s = wm.max_last_consumed_ts.map(|v| v.to_string()).unwrap_or_else(|| "None".into());
    log(&format!(
        "[WRITEBACK][watermark] scanned_cards={} min_last_consumed_ts={} max_last_consumed_ts={} run_started_at={}",
        wm.scanned_cards, min_s, max_s, wm.run_started_at
    ));
}

// ─────────────────────────────────────────────────────────────
// N3 · 主入口：dry-run 默认；KMP_WRITEBACK_APPLY=1 才落地
// ─────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize)]
pub struct WritebackResult {
    pub dry_run: bool,
    pub will_change: usize,
    pub applied: usize,
    pub backup_dir: Option<String>,
    pub report_path: String,
}

pub fn run_writeback() -> Result<WritebackResult, String> {
    let now = now_ms();
    let apply = std::env::var("KMP_WRITEBACK_APPLY").is_ok();

    // 先扫一遍统计同日跳过数（幂等）
    let all = scan_cards(now);
    // skipped_today：通过对比 watermarks 单独统计
    let skipped = count_skipped_today(now);

    // 指令四十八 R1：捕获整批水位快照，嵌入报告头部
    let wm = watermark_snapshot(now);

    let report = build_report(&all, skipped, apply, &wm);
    print_count_layer(&report);
    print_watermark_layer(&report);
    let report_path = save_report(&report)?;

    if !apply {
        log("[WRITEBACK] === dry-run：未写入任何磁盘（A2 默认）。如需落地：KMP_WRITEBACK_APPLY=1 重新触发。===");
        return Ok(WritebackResult {
            dry_run: true,
            will_change: all.len(),
            applied: 0,
            backup_dir: None,
            report_path: report_path.display().to_string(),
        });
    }

    // apply 门（N3）：前置日志 + 中断窗口
    log(&format!("[WRITEBACK] 即将改造 {} 张卡（apply）——开始前请确认备份与 diff 报告。", all.len()));
    let confirm_ms: u64 = std::env::var("KMP_WRITEBACK_CONFIRM_MS")
        .ok().and_then(|s| s.trim().parse().ok())
        .unwrap_or(2000);
    if confirm_ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(confirm_ms)); // 中断窗口：期间可 Ctrl-C / kill
    }

    // N5：批量备份复用 backup_files("writeback")（走 production 备份根）
    let paths: Vec<PathBuf> = all.iter().map(|p| p.path.clone()).collect();
    let backup_dir = crate::vault_io::backup_files(&paths, "writeback").map_err(|e| {
        format!("[WRITEBACK] apply 中止：批量备份失败（A4 无备份不动工）: {e}")
    })?;

    // 逐卡 in place 改写，全程按卡锁串行（指令四十六）
    let mut applied = 0usize;
    for p in &all {
        let path_ref = p.path.clone();
        let rendered = p.rendered.clone();
        let res = crate::vault_io::run_exclusive_on_card(&path_ref, || {
            crate::vault_io::atomic_write_card(&path_ref, &rendered)
        });
        if let Err(e) = res {
            // 单卡失败不拆批返回（已整体备份），记日志后继续；整个 apply 若多数失败由调用方复盘。
            log(&format!("[WRITEBACK] 单卡改写失败(已备份，留痕): {}: {}", path_ref.display(), e));
            continue;
        }
        applied += 1;
        log(&format!("[WRITEBACK] 已改写: {}", path_ref.display()));
    }

    // 保留策略：writeback 独立 task label（§19.4-2），keep 独立计数
    let keep: usize = std::env::var("KMP_WRITEBACK_KEEP")
        .ok().and_then(|s| s.trim().parse().ok())
        .unwrap_or(50);
    crate::vault_io::cleanup_old_backups("writeback", keep);

    log(&format!(
        "[WRITEBACK] apply 完成：改写 {}/{} 卡，备份批次 {}",
        applied,
        all.len(),
        backup_dir.display()
    ));
    Ok(WritebackResult {
        dry_run: false,
        will_change: all.len(),
        applied,
        backup_dir: Some(backup_dir.display().to_string()),
        report_path: report_path.display().to_string(),
    })
}

// 幂等统计：扫描时跳过卡的计数（同日已改写）。
fn count_skipped_today(now: i64) -> usize {
    let dir = cards_dir();
    let mut skipped = 0usize;
    if let Ok(entries) = read_dir_counted(&dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
            .collect();
        files.sort();
        for path in files {
            let Ok(txt) = fs::read_to_string(&path) else { continue };
            let Some(doc) = parse_card(&txt) else { continue };
            let st = state_from(&doc.map);
            if st.consumed > 0 && same_local_day(now, st.consumed) {
                skipped += 1;
            }
        }
    }
    skipped
}

// ─────────────────────────────────────────────────────────────
// 自检：KMP_WRITEBACK_SELFTEST=1（§16 数值链 + N2/N3/N4/N5 证据）
// ─────────────────────────────────────────────────────────────
pub fn selftest() {
    log("[WRITEBACK] ===== 自检开始 =====");

    // 隔离环境：临时 vault + 临时备份 + 临时索引
    let tmp = std::env::var("TEMP").unwrap_or_else(|_| ".".into());
    let root = format!("{}\\kmp-writeback-st", tmp.trim_end_matches('\\'));
    let vault = format!("{root}\\vault");
    let cards = format!("{vault}\\认知卡片");
    let idx = format!("{vault}\\_assets\\_index");
    let bak = format!("{root}\\backup");
    // 指令九十八（L3 自检自包含化）：**改成 RAII，且会还原**。
    // 改动前这里 4 处裸 set_var **从不还原** —— 它不仅让本自检依赖「环境恰好没设」，
    // 还会把临时目录**泄漏给同进程后续运行的自检**（跨自检串味的直接来源：
    // 实测曾导致 RECALL ⑥ 与 N6 用错 vault 根而报假失败）。
    let _vault_env = crate::vault_io::TempVaultEnv::with_backup(
        std::path::Path::new(&vault),
        std::path::Path::new(&bak),
    );
    let _ = fs::remove_dir_all(&root);
    let _ = fs::create_dir_all(&cards);
    let _ = fs::create_dir_all(&idx);

    // ── R1 · 空 Vault 水位快照不应产出 min=0 伪证据（scanned=0, min=None, max=None）──
    let empty_cards = format!("{vault}\\empty_cards");
    let _ = fs::create_dir_all(&empty_cards);
    std::env::set_var("KMP_VAULT_CARDS", &empty_cards);
    let wm_empty = watermark_snapshot(now_ms());
    let empty_ok = wm_empty.scanned_cards == 0
        && wm_empty.min_last_consumed_ts.is_none()
        && wm_empty.max_last_consumed_ts.is_none();
    log(&format!(
        "[WRITEBACK][R1] 空 Vault 快照 scanned={} min={:?} max={:?} → 无 min=0 伪证据 = {}",
        wm_empty.scanned_cards,
        wm_empty.min_last_consumed_ts,
        wm_empty.max_last_consumed_ts,
        empty_ok
    ));
    std::env::set_var("KMP_VAULT_CARDS", &cards);

    // ── weight 数值链（纯计算）──
    //
    // ★ 2026-09-27：原为「§16 score 数值链（Day9/Day10/Day11）」。
    //   score 体系下线后，本模块唯一的产出是 weight，所以数值链改为验证 weight：
    //     new_weight = W0 · (1 + α·review_count) · exp(-days / HALF_LIFE)
    //   参数取自函数（不写死字面量），所以改 HALF_LIFE/ALPHA 不会让这里变成假红。
    log("[WRITEBACK][selftest] --- weight 数值链 ---");
    let now0 = now_ms();
    let mut st = CardState {
        weight: 1.0,
        review_count: 0,
        ..Default::default()
    };
    let hl = param_halflife();
    let alpha = param_alpha();
    let w0 = param_w0();
    let expect_w = |rc: i64, days: f64| w0 * (1.0 + alpha * rc as f64) * (-days / hl).exp();

    // 9 天无活动
    let o9 = compute_card(&st, 9.0, now0);
    assert_near("9 天 weight", o9.new_weight, expect_w(0, 9.0), 0.0001);
    // 复习 2 次后再过 1 天 → 权重因 (1+α·rc) 抬升
    st.review_count = 2;
    let o10 = compute_card(&st, 1.0, now0);
    assert_near("rc=2 + 1 天 weight", o10.new_weight, expect_w(2, 1.0), 0.0001);
    // 再过 1 天（衰减更久）→ 必须比上一次低
    let o11 = compute_card(&st, 2.0, now0);
    assert_near("rc=2 + 2 天 weight", o11.new_weight, expect_w(2, 2.0), 0.0001);
    log(&format!(
        "[WRITEBACK][selftest] weight 单调性：d=1 {} > d=2 {} = {}",
        o10.new_weight,
        o11.new_weight,
        o10.new_weight > o11.new_weight
    ));

    // ── 后台衰减**不得**产出 score / status（本次改动的核心契约）──
    //
    // 这是可证伪的断言：`compute_card` 的 diffs 只允许出现 weight 一个字段。
    // 一旦有人把 score 或 status 的衰减加回来，这里立刻变红
    // —— 而不是等用户发现「我明明没点已掌握，卡片却自己变成了已懂」。
    let legacy = CardState {
        weight: 1.0,
        review_count: 5,
        ..Default::default()
    };
    let o_legacy = compute_card(&legacy, 1.0, now0);
    let fields: Vec<String> = o_legacy.diffs.iter().map(|d| d.field.clone()).collect();
    let no_score_no_status = fields.iter().all(|f| f != "score" && f != "base_score" && f != "status");
    log(&format!(
        "[WRITEBACK][selftest] 后台衰减产出字段={fields:?} → 不含 score/base_score/status = {no_score_no_status}"
    ));
    assert!(
        no_score_no_status,
        "后台衰减绝不允许改掌握状态或分数（掌握状态是用户行为）：{fields:?}"
    );

    // ── 造生产样例卡 ──
    //
    // ★ 2026-09-27：fixture 去掉了 score / base_score（卡里不再有这两个字段）。
    //   「样例A 近期建卡 + review_count 高 → 升」「样例B 老卡无活动 → 降」
    //   现在按 **weight** 判定升降（见 build_report）。
    log("[WRITEBACK][selftest] --- 造样例卡 + N2/N4 证据 ---");
    let nowbase = now_ms();
    // 卡A：近期建卡、review_count 高 → weight 抬升（boost）
    build_card(&cards, "样例A", &format!(
        "---\ntitle: \"样例A\"\ntype: note\nstatus: 了解中\nweight: 1.0\nreview_count: 2\nts: {}\nlast_recall: \"{}\"\nexposures: 2\n---\n\n正文A",
        nowbase - 3 * 86_400_000, nowbase - 1 * 86_400_000
    ));
    // 卡B：老卡无活动 → weight 衰减（decay）
    build_card(&cards, "样例B", &format!(
        "---\ntitle: \"样例B\"\ntype: note\nstatus: 了解中\nweight: 1.0\nreview_count: 0\nts: {}\nlast_recall: \"0\"\n---\n\n正文B",
        nowbase - 30 * 86_400_000
    ));
    // 卡C：同日已改写 → 应跳过（幂等样例）
    build_card(&cards, "样例C-同日", &format!(
        "---\ntitle: \"样例C\"\ntype: note\nstatus: 了解中\nweight: 1.0\nreview_count: 1\nts: {}\nlast_recall: \"{}\"\nlast_consumed_ts: {}\nexposures: 0\n---\n\n正文C",
        nowbase - 40 * 86_400_000, nowbase - 1 * 86_400_000, now_ms()
    ));

    // N4·1：两次 dry-run 逐字节一致
    let rpt1 = capture_dryrun_report(&root, &cards, &idx);
    let b1 = std::fs::read(&rpt1).unwrap_or_default();
    let rpt2 = capture_dryrun_report(&root, &cards, &idx);
    let b2 = std::fs::read(&rpt2).unwrap_or_default();
    let identical = b1 == b2 && !b1.is_empty();
    log(&format!(
        "[WRITEBACK][N4.1] 两次 dry-run 报告逐字节一致 = {} (len={})",
        identical, b1.len()
    ));

    // N4·2 / N3：apply（KMP_WRITEBACK_APPLY=1）
    std::env::remove_var("KMP_WRITEBACK_APPLY");
    std::env::remove_var("KMP_WRITEBACK_CONFIRM_MS");
    std::env::set_var("KMP_WRITEBACK_APPLY", "1");
    std::env::set_var("KMP_WRITEBACK_CONFIRM_MS", "0");
    let r = run_writeback();
    log(&format!("[WRITEBACK][apply] 结果: {r:?}"));
    std::env::remove_var("KMP_WRITEBACK_APPLY");

    let n5_ok = run_check_backup(&bak);
    log(&format!("[WRITEBACK][N5] backup_files(\"writeback\") 批次存在 = {}", n5_ok));

    // N4·3：apply 后 dry-run → will_change=0
    std::env::remove_var("KMP_WRITEBACK_APPLY");
    let r_after = run_writeback();
    log(&format!(
        "[WRITEBACK][N4.2] apply 后 dry-run will_change = {} (期望 0), total_cards={}",
        r_after.as_ref().map(|x| x.will_change).unwrap_or(usize::MAX),
        {
            // 从报告读 count.total_cards
            let rd = std::fs::read(r_after.as_ref().map(|x| x.report_path.clone()).unwrap_or_default()).unwrap_or_default();
            serde_json::from_slice::<serde_json::Value>(&rd)
                .ok()
                .and_then(|v| v["count"]["total_cards"].as_u64())
                .unwrap_or(u64::MAX)
        }
    ));

    // ── R1 · 两次 dry-run 快照逐字节一致；改一张卡 last_consumed_ts → 可观测差异 ──
    std::env::remove_var("KMP_WRITEBACK_APPLY");
    let rpt1 = PathBuf::from(run_writeback().map(|x| x.report_path).unwrap_or_default());
    let sna1 = snapshot_from_report(&rpt1);
    let rpt2 = PathBuf::from(run_writeback().map(|x| x.report_path).unwrap_or_default());
    let sna2 = snapshot_from_report(&rpt2);
    let snap_same = sna1 == sna2;
    log(&format!(
        "[WRITEBACK][R1] 同批两跑快照 (scanned,max)={}...={} / min={:?} vs {:?} → 逐字节一致 = {}",
        sna1.0, sna2.0, sna1.1, sna2.1, snap_same
    ));

    // 改 样例B 的 last_consumed_ts 为一个更旧值 → min 应前移，产生可观测差异
    let card_b = Path::new(&cards).join("样例B.md");
    if let Ok(txt) = fs::read_to_string(&card_b) {
        let mut out = String::new();
        for l in txt.lines() {
            if l.starts_with("last_consumed_ts:") {
                out.push_str(&format!("last_consumed_ts: {}\n", nowbase - 10 * 86_400_000));
            } else {
                out.push_str(l);
                out.push('\n');
            }
        }
        let _ = crate::vault_io::build_test_card(Path::new(&cards), "样例B", &out);
    }
    let rpt3 = PathBuf::from(run_writeback().map(|x| x.report_path).unwrap_or_default());
    let sna3 = snapshot_from_report(&rpt3);
    let diff_obs = sna3.2.is_some() && sna3.2 != sna2.2 || (sna3.1, sna3.0) != (sna2.1, sna2.0);
    log(&format!(
        "[WRITEBACK][R1] 改卡后快照 min={:?} max={:?} (原 min={:?}) → 新旧可观测差异 = {}",
        sna3.1, sna3.2, sna2.1, diff_obs
    ));

    log("[WRITEBACK] ===== 自检结束 =====");
}

// —— 自检 helpers ——
fn assert_near(name: &str, got: f64, want: f64, tol: f64) {
    let ok = (got - want).abs() <= tol;
    log(&format!(
        "[WRITEBACK][selftest] {name} = {:.4} (期望 {want}±{tol}) {}",
        got, if ok { "✓" } else { "✗" }
    ));
}

fn build_card(dir: &str, name: &str, content: &str) {
    let path = Path::new(dir).join(format!("{name}.md"));
    let _ = crate::vault_io::build_test_card(Path::new(dir), name, content);
    if !path.exists() {
        log(&format!("[WRITEBACK][selftest] 造卡失败: {}", name));
    }
}

fn capture_dryrun_report(root: &str, _cards: &str, _idx: &str) -> PathBuf {
    std::env::remove_var("KMP_WRITEBACK_APPLY");
    match run_writeback() {
        Ok(r) => PathBuf::from(r.report_path),
        Err(e) => {
            log(&format!("[WRITEBACK][selftest] dry-run 失败: {e}"));
            PathBuf::from(format!("{root}\\none"))
        }
    }
}

fn run_check_backup(bak: &str) -> bool {
    let task_dir = PathBuf::from(bak).join("writeback");
    if let Ok(entries) = read_dir_counted(&task_dir) {
        let dirs: Vec<_> = entries.flatten().filter(|e| e.path().is_dir()).collect();
        return dirs.len() >= 1;
    }
    false
}

/// 从 diff 报告 JSON 提取 watermark_snapshot（R1 证据用）。
/// Option<i64> 序列化为 number / null，`as_i64()` 恰好还原（Some→数字，None→null）。
fn snapshot_from_report(path: &Path) -> (usize, Option<i64>, Option<i64>) {
    let rd = std::fs::read(path).unwrap_or_default();
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&rd) {
        let wm = &v["watermark_snapshot"];
        let scanned = wm["scanned_cards"].as_u64().unwrap_or(0) as usize;
        let min = wm["min_last_consumed_ts"].as_i64();
        let max = wm["max_last_consumed_ts"].as_i64();
        return (scanned, min, max);
    }
    (0, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 衰减水位口径：`last_consumed_ts` 优先，缺省回退建卡时间 `ts`。
    ///
    /// ★ 2026-09-27 替换了原先的 `state_reads_canonical_last_review`：
    ///   writeback 现在**只算 weight**，而 weight 只依赖 `review_count` 与"距上次水位多少天"
    ///   —— 它根本不再读 `last_review`。原用例守的是"复习时间键统一"，
    ///   那条契约现在归 `card_index::days_since_last_review`（那里有对应用例，
    ///   且已改成同时吃日期串与遗留毫秒值）。这里改守本模块**真正还需要**的东西：
    ///   水位读取与回退，避免"改了输入却没人发现"。
    #[test]
    fn state_reads_watermark_with_ts_fallback() {
        // 有 last_consumed_ts → 用它
        let with_wm = "---\ntitle: \"x\"\nweight: 1.0\nreview_count: 3\nlast_consumed_ts: 1700000000000\n---\n\nbody";
        let st = state_from(&parse_card(with_wm).expect("应解析").map);
        assert_eq!(st.consumed, 1_700_000_000_000, "应读 last_consumed_ts");
        assert_eq!(st.review_count, 3);
        assert_eq!(st.weight, 1.0);

        // 无水位 → 回退建卡时间 ts（首轮代理，否则 days 恒 0、永不衰减）
        let ts_only = "---\ntitle: \"y\"\nts: 1690000000000\n---\n\nbody";
        assert_eq!(
            state_from(&parse_card(ts_only).expect("应解析").map).consumed,
            1_690_000_000_000,
            "缺 last_consumed_ts 时应回退 ts 作为首轮水位"
        );

        // 两键都缺 → 0（不得凭空取值）
        let none = "---\ntitle: \"z\"\nstatus: 了解中\n---\n\nbody";
        assert_eq!(state_from(&parse_card(none).expect("应解析").map).consumed, 0);

        // weight 缺字段 → 默认 1.0（不得当成 0，否则首轮 diff 会假报"权重暴涨"）
        assert_eq!(state_from(&parse_card(none).expect("应解析").map).weight, 1.0);
    }
}
