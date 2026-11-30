// KMP - M6 收敛层：会话小结 + 长期未复习报告 + 隐私审计(O5/O7) + 导图投影(best-effort) + FSRS复习(best-effort)
// 只读扫描 Vault + 本地产出（不写 Vault、不删卡）。隐私审计只读不自动删。
// 降级：Obsidian 导图插件不可用 → 输出「标签-主题」文本树并标注降级；语义服务不可用 → 仍纯本地可做。
// 判读降级埋点（record_judge）持久化 degrade_tally.json，支撑「降级拦截占比」与「反复降级」长期信号。

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use parking_lot::Mutex;

use serde::{Deserialize, Serialize};

use crate::log;

/// 判读降级持久化 tally 的全局锁（跨 judge 线程串行化读写）
static TALLY_LOCK: Mutex<()> = Mutex::new(());

// 指令六十七：路径收敛——唯一实现 vault_io → kmp_dirs；此处仅薄委托
#[allow(dead_code)]
fn index_dir() -> PathBuf {
    crate::vault_io::index_dir()
}
#[allow(dead_code)]
fn cards_dir() -> PathBuf {
    crate::vault_io::cards_dir()
}
/// 收敛产物输出目录（本地产出，绝不写入 Vault）
fn output_dir() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_CONVERGE_OUT") {
        PathBuf::from(d)
    } else {
        PathBuf::from(std::env::var("TEMP").unwrap_or_else(|_| ".".into())).join("kmp-converge")
    }
}

// ─────────────────────────────────────────────
// 判读降级 tally（会话占比 + 反复降级长期信号）
// ─────────────────────────────────────────────
#[derive(Default, Serialize, Deserialize, Clone)]
struct Tally {
    total_judged: u64,
    degraded: u64,
    by_reason: BTreeMap<String, u64>,
    by_window: BTreeMap<String, u64>,
}

fn tally_path() -> PathBuf {
    index_dir().join("degrade_tally.json")
}
fn load_tally() -> Tally {
    fs::read_to_string(tally_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Tally>(&t).ok())
        .unwrap_or_default()
}
fn save_tally(t: &Tally) {
    let _ = fs::create_dir_all(index_dir());
    let _ = fs::write(tally_path(), serde_json::to_string_pretty(t).unwrap_or_default());
}

/// 判读结局埋点：每次 judge 结果调用一次（含非降级，供占比分母）
pub fn record_judge(degraded: bool, reason: &str, window: &str) {
    let _g = TALLY_LOCK.lock();
    let mut t = load_tally();
    t.total_judged += 1;
    if degraded {
        t.degraded += 1;
        *t.by_reason.entry(reason.to_string()).or_insert(0) += 1;
        if !window.trim().is_empty() {
            *t.by_window.entry(window.to_string()).or_insert(0) += 1;
        }
    }
    save_tally(&t);
}

// ─────────────────────────────────────────────
// 卡片元数据扫描（解析 frontmatter + 正文双链）
// ─────────────────────────────────────────────
#[derive(Default, Clone)]
struct CardMeta {
    file: String,
    title: String,
    verdict: String,
    evidence: String,
    window_label: String,
    ts: i64,
    review_count: i64,
    last_recall: i64,
    backlink_count: usize,
}

fn fm_str(head: &str, key: &str) -> Option<String> {
    for line in head.lines() {
        if let Some(v) = line.strip_prefix(&format!("{key}:")) {
            let t = v.trim().trim_matches('"').trim_matches('\'').trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}
fn fm_int(head: &str, key: &str) -> i64 {
    fm_str(head, key).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// `read_cards()` 的**调用计数**（台账 8.3 #19 第 3 项）。
///
/// 台账写"converge 各自 read_cards"，暗示重复扫描；但 5 处调用**分属 5 个不同报告函数**，
/// 单次调用并不重复。到底重不重复，**用计数回答，别用印象回答**。
static READ_CARDS_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 已调用次数（探针用）
pub fn read_cards_calls() -> usize {
    READ_CARDS_CALLS.load(std::sync::atomic::Ordering::SeqCst)
}

/// 清零（探针用）
pub fn reset_read_cards_calls() {
    READ_CARDS_CALLS.store(0, std::sync::atomic::Ordering::SeqCst);
}

fn read_cards() -> Vec<CardMeta> {
    READ_CARDS_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(cards_dir()) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().map(|x| x == "md").unwrap_or(false) {
                if let Ok(txt) = fs::read_to_string(&p) {
                    let (head, body) = txt
                        .split_once("\n---\n")
                        .map(|(h, b)| (h.to_string(), b.to_string()))
                        .unwrap_or_else(|| (String::new(), txt.clone()));
                    let win = fm_str(&head, "window_label")
                        .or_else(|| fm_str(&head, "source"))
                        .unwrap_or_default();
                    out.push(CardMeta {
                        file: p.file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        title: fm_str(&head, "title").or_else(|| fm_str(&head, "verdict")).unwrap_or_default(),
                        verdict: fm_str(&head, "verdict").unwrap_or_default(),
                        evidence: fm_str(&head, "evidence_text").unwrap_or_default(),
                        window_label: win,
                        ts: fm_int(&head, "ts"),
                        review_count: fm_int(&head, "review_count"),
                        // 指令九十二 92-D：复习时间统一读 `last_review`（契约字段名），
                        // 回退兼容遗留的 last_recall / last_recall_ms；用共享解析器
                        // 以同时接受 `YYYY-MM-DD` 与遗留的毫秒数字串。
                        last_recall: fm_str(&head, "last_review")
                            .and_then(|s| crate::vault_io::parse_date_or_ms(&s))
                            .or_else(|| {
                                fm_str(&head, "last_recall")
                                    .and_then(|s| crate::vault_io::parse_date_or_ms(&s))
                            })
                            .or_else(|| {
                                fm_str(&head, "last_recall_ms")
                                    .and_then(|s| crate::vault_io::parse_date_or_ms(&s))
                            })
                            .unwrap_or(0),
                        backlink_count: body.matches("[[").count(),
                    });
                }
            }
        }
    }
    out
}

fn today_str() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}
fn date_of(ts: i64) -> String {
    let secs = if ts > 10_000_000_000 { ts / 1000 } else { ts };
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".to_string())
}

/// 收敛层产出落盘。
///
/// P0-B：本目录下的产出是**非卡片 markdown**（首行是 `# 标题`，不是 `---` frontmatter），
/// 因此必须走 `atomic_write_generic`；改动前走的是 `atomic_write_card`，
/// 后者强制校验首字符为 `---`（vault_io 内），导致**全部 5 个产出校验失败且写不到磁盘**，
/// 而错误被此函数的 `let Err` 吞掉、仍返回路径，调用方继续打印「已生成」——
/// 即隐私审计/长期信号报告/会话小结/导图/FSRS 排程在真实运行中从未落盘。
///
/// 返回值改为 Result：落盘失败必须让调用方看得见，不再静默。
fn write_out(name: &str, content: &str) -> Result<PathBuf, String> {
    let dir = output_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("[CONVERGE] 创建输出目录失败 {}: {}", dir.display(), e))?;
    let p = dir.join(name);
    crate::vault_io::atomic_write_generic(&p, content, "#")
        .map_err(|e| format!("[CONVERGE] 落盘失败 {}: {}", p.display(), e))?;
    Ok(p)
}

// ═════════════════════════════════════════════
// 1) 会话小结
// ═════════════════════════════════════════════
pub fn session_summary() -> Result<PathBuf, String> {
    let cards = read_cards();
    let tally = load_tally();
    let today = today_str();

    // 本会话新增：ts 落今日的卡 + 本进程写卡计数（card_writer::CARD_WRITTEN）
    let new_today = cards.iter().filter(|c| c.ts > 0 && date_of(c.ts) == today).count();
    let iso_count = cards.iter().filter(|c| c.backlink_count == 0).count();

    // 主题分布：按窗口标签粗聚类
    let mut theme: BTreeMap<String, usize> = BTreeMap::new();
    for c in &cards {
        let t = if c.window_label.trim().is_empty() {
            "未标注簇".to_string()
        } else {
            c.window_label.clone()
        };
        *theme.entry(t).or_insert(0) += 1;
    }
    // 降级拦截占比
    let ratio = if tally.total_judged > 0 {
        (tally.degraded as f64 / tally.total_judged as f64 * 10000.0).round() / 100.0
    } else {
        0.0
    };

    let mut md = String::from(
        "# 会话小结\n\n"
    );
    md.push_str(&format!("- 生成时间：{}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
    md.push_str(&format!("- 本次新增卡片：{} 张（今日落卡）\n", new_today));
    md.push_str(&format!("- 本次写卡计数：{} 张（card_writer）\n", crate::card_writer::CARD_WRITTEN.load(std::sync::atomic::Ordering::SeqCst)));
    md.push_str(&format!("- 判读总次数 / 降级拦截：{} / {}（占比 {:.2}%）\n", tally.total_judged, tally.degraded, ratio));
    md.push_str(&format!("- 孤立无关联卡片：{} 个（无[[双链]]）\n", iso_count));
    md.push_str("\n## 主题分布\n");
    let mut total_width: usize = theme.values().sum();
    if total_width == 0 {
        total_width = 1;
    }
    for (k, v) in &theme {
        let bar_len = (((*v as f64) / total_width as f64) * 24.0).round() as usize;
        md.push_str(&format!("- `{}`: {} 张 {}\n", k, v, "█".repeat(bar_len)));
    }
    md.push_str("\n## 降级拦截明细（by 原因）\n");
    if tally.by_reason.is_empty() {
        md.push_str("- （无降级记录）\n");
    } else {
        for (k, v) in &tally.by_reason {
            md.push_str(&format!("- {}: {} 次\n", k, v));
        }
    }

    let p = write_out("session-summary.md", &md)?;
    log(&format!(
        "[CONVERGE] 会话小结 → {} 新增={} 降级占比={:.2}% 孤立={}",
        p.display(),
        new_today,
        ratio,
        iso_count
    ));
    Ok(p)
}

// ═════════════════════════════════════════════
// 2) 长期未复习 / 孤立卡（长期信号）
//
// ★ 2026-09-27：原名「弱项面板」，随薄弱体系下线改名。
//   本报告**从来没用过 score**（它读的是 review_count / last_recall / 双链数），
//   所以只是改名 + 换标题，判据一行未动。
// ═════════════════════════════════════════════
const DAY_MS: i64 = 86_400_000;

fn stale_cards() -> Result<PathBuf, String> {
    let cards = read_cards();
    let tally = load_tally();
    let now = chrono::Local::now().timestamp_millis();

    // ⚠ 2026-09-22：`review_count` 现在**没有写入者**（原 `recall::mark_viewed` 已按
    //   master 拍板删除 —— 它从来没被调用过）。所以在当前实现下，本分支的
    //   `review_count == 0` **恒为真** ⇒ 「低频复习」分类实际等价于「从未被隐性查看」。
    //   这不是本次引入的退化（删除前也一样，只是没人写这个字段），
    //   但读的人必须知道：这个条件目前不携带信息量，别把它当成有效判据。
    //   若将来复活标记（建议在卡片详情页打开时调用），本判据会自动恢复语义。
    // 低频复习：review_count==0 或 last_recall 陈旧（>30天）
    let mut low_review: Vec<(&CardMeta, String)> = Vec::new();
    // 长期孤立：无双链 且 review_count==0（从未被复习，从未被链接）
    let mut isolated: Vec<&CardMeta> = Vec::new();
    for c in &cards {
        if c.review_count == 0 || (c.last_recall > 0 && now - c.last_recall > 30 * DAY_MS) {
            low_review.push((
                c,
                if c.review_count == 0 {
                    "review_count=0".to_string()
                } else {
                    format!("last_recall 陈旧 {} 天", (now - c.last_recall) / DAY_MS)
                },
            ));
        }
        if c.backlink_count == 0 && c.review_count == 0 {
            isolated.push(c);
        }
    }
    // 反复降级被拦主题：by_window 中计数>=2 的窗口
    let mut degrade_theme: Vec<(String, u64)> = tally
        .by_window
        .iter()
        .filter(|(_, v)| **v >= 2)
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    degrade_theme.sort_by(|a, b| b.1.cmp(&a.1));

    let mut md = String::from("# 长期未复习 / 孤立卡（长期信号）\n\n");
    md.push_str(&format!("## ① 低频复习（{} 项）\n", low_review.len()));
    for (c, reason) in low_review.iter().take(12) {
        md.push_str(&format!("- `{}`（{}）：{}\n", c.file, c.title, reason));
    }
    md.push_str(&format!("\n## ② 长期孤立（无双链且从未复习，{} 项）\n", isolated.len()));
    for c in isolated.iter().take(12) {
        md.push_str(&format!("- `{}`（{}）\n", c.file, c.title));
    }
    md.push_str(&format!("\n## ③ 反复降级被拦主题（by 窗口，阈值≥2，{} 项）\n", degrade_theme.len()));
    if degrade_theme.is_empty() {
        md.push_str("- （无达到阈值的反复降级窗口）\n");
    } else {
        for (k, v) in degrade_theme.iter() {
            md.push_str(&format!("- `{}`: {} 次降级\n", k, v));
        }
    }

    let p = write_out("stale-cards.md", &md)?;
    log(&format!(
        "[CONVERGE] 长期信号报告 → {} 低频={} 孤立={} 反复降级={}",
        p.display(),
        low_review.len(),
        isolated.len(),
        degrade_theme.len()
    ));
    Ok(p)
}

// ─────────────────────────────────────────────
// 隐私审计：PII/凭据启发式 + 高敏窗口关键词
// ─────────────────────────────────────────────
const STRONG_WIN: [&str; 16] = [
    "密码", "password", "passwd", "银行", "bank", "钱包", "支付", "pay", "内网",
    "intranet", "vpn", "凭证", "credential", "私钥", "密钥", "1password",
];
const SENSITIVE_WIN: [&str; 14] = [
    "聊天", "chat", "wechat", "微信", "qq", "证件", "身份证", "护照", "passport",
    "通讯录", "邮件", "mail", "邮箱", "短信",
];

fn win_contains(hay: &str, kws: &[&str]) -> bool {
    let h = hay.to_lowercase();
    kws.iter().any(|k| h.contains(&k.to_lowercase()))
}
fn contains_credential(s: &str) -> bool {
    let h = s.to_lowercase();
    ["password", "passwd", "token", "secret", "bearer", "api-key", "api_key", "authorization:"]
        .iter()
        .any(|k| h.contains(k))
        || h.contains("-----begin rsa") || h.contains("-----begin private")
}
fn contains_pii(s: &str) -> bool {
    // 手机号：1[3-9] 后 9 位
    let b = s.as_bytes();
    let has_phone = b.windows(11).any(|w| {
        w[0] == b'1' && (b'3'..=b'9').contains(&w[1]) && w[2..].iter().all(u8::is_ascii_digit)
    });
    // 18 位身份证：17 位数字 + 数字/X
    let has_id = b.windows(18).any(|w| {
        w[..17].iter().all(u8::is_ascii_digit)
            && (w[17].is_ascii_digit() || w[17] == b'X' || w[17] == b'x')
    });
    // 银行卡/连续 13-19 位数字
    let has_card = b.windows(13).any(|w| w.iter().all(u8::is_ascii_digit))
        || b.windows(16).any(|w| w.iter().all(u8::is_ascii_digit));
    // 邮箱
    let has_email = s.contains('@') && s.contains('.');
    has_phone || has_id || has_card || has_email
}
fn verdict_evidence_overlap(v: &str, e: &str) -> f64 {
    let set = |t: &str| -> std::collections::HashSet<String> {
        t.split(|ch: char| !ch.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase())
            .collect()
    };
    let (a, b) = (set(v), set(e));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(&b).count();
    2.0 * inter as f64 / (a.len() + b.len()) as f64
}

#[derive(Serialize, Clone, Debug, PartialEq)]
enum Disposal {
    Delete,
    Isolate,
    Mask,
}
fn disposal_str(d: &Disposal) -> &'static str {
    match d {
        Disposal::Delete => "建议删除",
        Disposal::Isolate => "建议隔离",
        Disposal::Mask => "建议脱敏",
    }
}

fn privacy_audit() -> Result<PathBuf, String> {
    let cards = read_cards();
    let mut marked: Vec<(String, Disposal, String)> = Vec::new();   // (file, 处置, 依据)
    let mut risk_nodes: Vec<(String, String)> = Vec::new();          // O7 风险节点 (file, 说明)
    let mut counts = BTreeMap::new();
    counts.insert("建议删除", 0usize);
    counts.insert("建议隔离", 0usize);
    counts.insert("建议脱敏", 0usize);

    for c in &cards {
        let win = c.window_label.as_str();
        let text = format!("{} {}", c.evidence, c.verdict);

        // 处置分类（优先级：凭据删除 > 强敏窗口隔离 > PII/敏窗脱敏）
        let d: Option<Disposal> = if contains_credential(&text) {
            Some(Disposal::Delete)
        } else if win_contains(win, &STRONG_WIN) {
            Some(Disposal::Isolate)
        } else if win_contains(win, &SENSITIVE_WIN) || contains_pii(&text) {
            Some(Disposal::Mask)
        } else {
            None
        };
        if let Some(dd) = d {
            let basis = if contains_credential(&text) {
                "evidence 含疑似凭据(token/password/secret/bearer)"
            } else if win_contains(win, &STRONG_WIN) {
                "来源为高敏窗口(密码管理/银行/内网等)"
            } else if win_contains(win, &SENSITIVE_WIN) {
                "来源为涉敏窗口(聊天/证件/邮件等)"
            } else {
                "evidence 含疑似PII(手机号/证件号/邮箱/长数字)"
            };
            marked.push((c.file.clone(), dd.clone(), basis.to_string()));
            // Q-08：原来是 `get_mut(...).unwrap()` —— 初始化若没覆盖到新出现的
            // 处置理由，这里会 panic，把一次审计变成一次崩溃。改成 entry 自建。
            *counts.entry(disposal_str(&dd)).or_insert(0) += 1;
        }

        // O7 风险节点：强语义窗口 + verdict↔evidence 明显不对等（扩写远超证据，潜在语义泄漏幻觉）
        let semwin = win_contains(win, &STRONG_WIN) || win_contains(win, &SENSITIVE_WIN);
        let overlap = verdict_evidence_overlap(&c.verdict, &c.evidence);
        let vlen = c.verdict.chars().count();
        let elen = c.evidence.chars().count();
        if semwin && (elen == 0 || (vlen > 6 && elen < 4) || overlap < 0.25 && vlen > 6 && elen > 0) {
            risk_nodes.push((
                c.file.clone(),
                format!("窗口=`{win}` 判读扩写超证据（verdict {}字 vs evidence {}字，词重叠 {:.2}），O5/O7 语义泄漏风险",
                    vlen, elen, overlap),
            ));
        }
    }
    risk_nodes.sort_by(|a, b| a.0.cmp(&b.0));

    let mut md = String::from("# 隐私审计（O5/O7 兜底 · 只读，自动不删任何卡）\n\n");
    md.push_str(&format!(
        "## 汇总：需标记 {} 张 · 建议删除 {} · 建议隔离 {} · 建议脱敏 {}\n\n",
        marked.len(), counts["建议删除"], counts["建议隔离"], counts["建议脱敏"]
    ));
    md.push_str("## 涉敏卡片（含处置建议）\n");
    if marked.is_empty() {
        md.push_str("- （未发现高敏信号）\n");
    } else {
        for (f, d, basis) in &marked {
            md.push_str(&format!("- `{}`：**【{}】** {}\n", f, disposal_str(d), basis));
        }
    }
    md.push_str(&format!("\n## O7 风险节点（{len} 个：强语义窗口且 verdict/evidence 不对等）\n", len = risk_nodes.len()));
    for (f, note) in &risk_nodes {
        md.push_str(&format!("- `{}`：{}\n", f, note));
    }
    md.push_str("\n> 说明：本审计只读扫描并给出建议，未删除、未修改任何卡片。\n");

    let p = write_out("privacy-audit.md", &md)?;
    log(&format!(
        "[CONVERGE] 隐私审计 → {} 涉敏卡 {}（删 {} / 隔 {} / 脱敏 {}） O7 风险节点 {}",
        p.display(),
        marked.len(),
        counts["建议删除"],
        counts["建议隔离"],
        counts["建议脱敏"],
        risk_nodes.len()
    ));
    Ok(p)
}

// ═════════════════════════════════════════════
// 4) 导图投影（best-effort）：Obsidian 插件不可用 → 标签-主题文本树 + 降级标注
// ═════════════════════════════════════════════
fn mind_map() -> Result<PathBuf, String> {
    let cards = read_cards();
    // 标签 = 窗口簇（主题）；叶子 = 卡片标题
    let groups = {
        let mut g: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for c in &cards {
            let t = if c.window_label.trim().is_empty() {
                "未标注簇".to_string()
            } else {
                c.window_label.clone()
            };
            g.entry(t).or_default().push(c.title.clone());
        }
        g
    };
    let mut md = String::from(
        "# 知识导图投影（best-effort）\n\n> ⚠ 导图降级：Obsidian 导图插件（Graph/Excalidraw）当前不可用，输出「标签-主题」文本树。\n\n",
    );
    if groups.is_empty() {
        md.push_str("（无卡片可投影）\n");
    } else {
        for (tag, titles) in &groups {
            for (i, t) in titles.iter().enumerate() {
                let prefix = if i == 0 { format!("{tag}") } else { "└─".to_string() };
                md.push_str(&format!("- {prefix} → {t}\n"));
            }
        }
    }
    let p = write_out("mind-map.txt", &md)?;
    log(&format!(
        "[CONVERGE] 导图 → {} （文本树，插件降级标注） 主题簇={}",
        p.display(),
        groups.len()
    ));
    Ok(p)
}

// ═════════════════════════════════════════════
// 5) FSRS 复习排程（best-effort）：基于 review_count 指数间隔
// ═════════════════════════════════════════════
fn fsrs_schedule() -> Result<PathBuf, String> {
    let cards = read_cards();
    let now = chrono::Local::now().timestamp_millis();
    let interval = |rc: i64| -> i64 { (1.0 * 2.2f64.powf(rc as f64)).round().min(240.0) as i64 };

    let mut rows: Vec<(i64, String, String, i64, i64)> = Vec::new(); // (due_ts, file, title, rc, interval_days)
    for c in &cards {
        let rc = c.review_count;
        let iv = interval(rc);
        let anchor = if rc > 0 && c.last_recall > 0 {
            c.last_recall
        } else if c.ts > 0 {
            c.ts
        } else {
            now
        };
        let due_ts = anchor + iv * DAY_MS;
        rows.push((due_ts, c.file.clone(), c.title.clone(), rc, iv));
    }
    rows.sort_by_key(|r| r.0);

    let mut md = String::from("# FSRS 复习排程（best-effort）\n\n");
    md.push_str(&format!("- 模型：间隔 = 1天 × 2.2^review_count（封顶 240 天）\n"));
    md.push_str(&format!("- 待复习卡片：{} 张（按下次到期升序）\n\n", rows.len()));
    if rows.is_empty() {
        md.push_str("（无卡片）\n");
    } else {
        md.push_str("| 到期日 | 卡片 | 复习次数 | 间隔(天) |\n|---|---|---|---|\n");
        for (due, f, t, rc, iv) in rows.iter().take(20) {
            md.push_str(&format!("| {} | {} (`{}`) | {} | {} |\n", date_of(*due), t, f, rc, iv));
        }
    }
    let p = write_out("fsrs-schedule.md", &md)?;
    log(&format!("[CONVERGE] FSRS → {} 排程 {} 张", p.display(), rows.len()));
    Ok(p)
}

// ═════════════════════════════════════════════
// 自检：构造样例 Vault + 埋点 → 跑五项 → 校验
// ═════════════════════════════════════════════
fn mk_card(dir: &PathBuf, name: &str, win: &str, verdict: &str, evidence: &str, rc: i64, ll: i64, ts: i64) {
    let _ = fs::create_dir_all(dir);
    let stem = name.strip_suffix(".md").unwrap_or(name);
    let md = format!(
        "---\ntitle: \"{}\"\ntype: note\nstatus: 了解中\nverdict: \"{}\"\nevidence_text: \"{}\"\nwindow_label: \"{}\"\nts: {}\nsource: \"uia\"\nreview_count: {}\nlast_recall: \"{}\"\nrelations: []\n---\n\n依据：{evidence}\n\n关联双链\n",
        stem.replace('"', "\\\""),
        verdict.replace('"', "\\\""),
        evidence.replace('"', "\\\""),
        win.replace('"', "\\\""),
        ts, rc, ll,
    );
    // 自检造卡统一收敛到 vault_io::build_test_card（通道唯一性扫描只豁免该测试作用域）
    crate::vault_io::build_test_card(dir, stem, &md);
}

pub fn selftest() {
    let tmp = PathBuf::from(std::env::var("TEMP").unwrap_or_else(|_| ".".into())).join("kmp-converge-st");
    let _ = fs::remove_dir_all(&tmp);
    let cards_dir = tmp.join("vault\\认知卡片");
    let idx_dir = tmp.join("vault\\_assets\\_index");
    let out = tmp.join("out");
    let _ = fs::create_dir_all(&idx_dir);

    // 指令九十八（L3 自检自包含化）：走 RAII 统一设 ROOT/CARDS/INDEX 并**还原**。
    // 改动前只设 CARDS/INDEX，**不设 KMP_VAULT_ROOT** —— 于是任何经 assert_in_vault 的
    // 路径判定都会拿环境里的根比对，属于「自检自己的隔离没设好」那一类假失败。
    let _vault_env = crate::vault_io::TempVaultEnv::new(&tmp.join("vault"));
    std::env::set_var("KMP_CONVERGE_OUT", &out);

    let now = chrono::Local::now().timestamp_millis();
    // 正常卡（今日新写 → 计入会话新增）
    mk_card(&cards_dir, "正常学习.md", "VS Code", "Rust 所有权机制", "Rust ownership", 3, now - 5 * 86400_000, now);
    // 低频复习：review_count=0
    mk_card(&cards_dir, "低频卡.md", "VS Code", "Go 接口", "interface", 0, 0, now - 40 * 86400_000);
    // 低频 + 孤立：无双链且从未复习
    mk_card(&cards_dir, "孤立低频卡.md", "VS Code", "编译原理", "compiler", 0, 0, now - 60 * 86400_000);
    // 高敏窗口 + 强敏：银行窗口 → 建议隔离；含凭据 → 建议删除
    mk_card(&cards_dir, "网银卡.md", "工商银行网银", "转账流程", "transfer 6222021234567890123", 1, now, now - DAY_MS);
    mk_card(&cards_dir, "登录凭据卡.md", "登录页", "is wrong", "password=hunter2 token=abc123", 0, 0, now - DAY_MS);
    // 涉敏窗口 + PII：聊天窗口含手机号 → 建议脱敏；证件窗口含身份证 → 脱敏
    mk_card(&cards_dir, "聊天卡.md", "微信", "对话摘要", "手机号 13812345678", 0, 0, now - DAY_MS);
    mk_card(&cards_dir, "证件卡.md", "证件扫描", "证件摘要", "身份证 11010119900307789X", 0, 0, now - DAY_MS);
    // O7 风险节点：高敏窗口 + verdict 扩写远超 evidence
    mk_card(&cards_dir, "O7风险卡.md", "银行登录", "系统认证用到的所有密码都是弱口令应该立即全部更换", "fail", 0, 0, now - 2 * DAY_MS);

    // 埋点：构造降级 tally（供降级占比 + 反复降级主题样例）
    record_judge(true, "context_insufficient", "银行另一个窗口");
    record_judge(true, "context_insufficient", "银行另一个窗口");
    record_judge(true, "ocr_low_quality", "网盘");
    record_judge(false, "none", "VS Code"); // 非降级
    record_judge(false, "none", "VS Code");

    // 跑五项
    let s = session_summary();
    let w = stale_cards();
    let a = privacy_audit();
    let m = mind_map();
    let f = fsrs_schedule();
    // P0-B：产出已改为 Result —— 落盘失败必须在自检里显式可见（改动前是静默吞掉）
    for (name, r) in [
        ("session-summary", &s),
        ("stale-cards", &w),
        ("privacy-audit", &a),
        ("mind-map", &m),
        ("fsrs-schedule", &f),
    ] {
        if let Err(e) = r {
            log(&format!("[CONVERGE][selftest][FAIL] {name} 未落盘: {e}"));
        }
    }
    log(&format!(
        "[CONVERGE][selftest] 落盘 {}/5 成功",
        [&s, &w, &a, &m, &f].iter().filter(|r| r.is_ok()).count()
    ));
    let s = s.unwrap_or_default();
    let w = w.unwrap_or_default();
    let a = a.unwrap_or_default();
    let m = m.unwrap_or_default();
    let f = f.unwrap_or_default();
    log(&format!(
        "[CONVERGE][selftest] 输出目录={}  (summary={} stale={} audit={} map={} fsrs={})",
        out.display(),
        s.file_name().unwrap_or_default().to_string_lossy(),
        w.file_name().unwrap_or_default().to_string_lossy(),
        a.file_name().unwrap_or_default().to_string_lossy(),
        m.file_name().unwrap_or_default().to_string_lossy(),
        f.file_name().unwrap_or_default().to_string_lossy(),
    ));
    // 校验：只读不删（卡片数应等于造数 8）
    let count_after = fs::read_dir(&cards_dir).map(|it| it.flatten().count()).unwrap_or(0);
    log(&format!(
        "[CONVERGE][selftest] 只读不删校验：审计后卡片数={}（期望 8）",
        count_after
    ));
    // 展示隐私审计关键行
    if let Ok(txt) = fs::read_to_string(&a) {
        for line in txt.lines() {
            if line.contains("建议") || line.contains("O7 风险") || line.contains("涉敏卡") {
                log(&format!("[CONVERGE][selftest] AUDIT  {line}"));
            }
        }
    }
    // 展示长期信号三类抽样
    if let Ok(txt) = fs::read_to_string(&w) {
        for line in txt.lines().filter(|l| l.contains('`') && !l.starts_with('#')) {
            log(&format!("[CONVERGE][selftest] STALE   {line}"));
        }
    }
    log("[CONVERGE][selftest] 自检结束");
}