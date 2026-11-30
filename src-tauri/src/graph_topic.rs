// KMP 中心节点图谱 —— 用户显式创建「中心节点 = 概念」才生成图谱（2026-09-23）
//
// master 拍板（全按推荐）：
//   Q1=B 主题存**独立表**（graph_topic / graph_topic_member），不混进 knowledge
//   Q2=A AI 契约**复用 [KMP_SUGGEST] 加 topic 字段**，不造第二个标记
//   Q3=A 旧「卡片网络」镜头**移除**，全量浏览交给「层级树」
//   Q4=A **一次成图 + 图上可删**，不走 suggested 逐条确认
//
// 链路：topic_create（用户给概念名）→ candidates（搜寻）→ topic_prompt_block（带编号注入）
//       → 模型 → parse_ai_suggestions → 按 ref 解析成 knowledge_id → 事务落库 → topic_get
//
// 两条**实测硬约束**写死在代码里（不要「顺手优化」掉）：
//   ① 候选搜寻以 LIKE 为主路：`tokenize='trigram'` 的 FTS5 在**查询串少于 3 个字符时恒返回 0**
//      （受控实验：记/记忆/间隔/复习/卡片/FS 全 0 命中；记忆卡/间隔重复/稳定性/KMP 有命中）。
//      中文概念名多为 2 字词 ⇒ 只走 FTS 必然哑火，且表现为「搜不到」而不是报错（静默失效）。
//      LIKE 在 793 行 / 38.3 万字上实测 1.3 ms ⇒ 性能不是不做的理由。
//   ② AI 的锚点是**序号**不是标题：库里 793 行只有 419 个不同标题、111 组重名、
//      最重一组 **37 行完全同名** ⇒ 按标题匹配必然指错卡（`graph::insert_ai_relation` 的教训）。

use crate::db::{global, Db};
use rusqlite::{params, Transaction};
use serde::Serialize;

/// 成员 role 闭集（与 `kmp_judge::topic_prompt_block` 的 prompt 文本同源）。
pub const TOPIC_ROLES: [&str; 4] = ["core", "support", "example", "edge"];

/// 候选池上限（去重排序后最多留这么多）。
pub const CAND_POOL: usize = 60;
/// 注入 prompt 的候选上限（与 `kmp_judge::TOPIC_MAX_NODES` 同源）。
pub const CAND_INJECT: usize = 40;
/// FTS5 trigram 的**硬下限**：查询串少于 3 个字符时它没有任何可匹配的 token。
pub const FTS_MIN_CHARS: usize = 3;
/// 别名最多取几个（防用户塞一长串把候选池冲垮）。
pub const MAX_ALIASES: usize = 6;
/// prompt 里每条候选的摘要截断长度（按**字符**，不是字节）。
const EXCERPT_CHARS: usize = 48;

// ─────────────────────────────────────────────────────────────
// 输出结构（与前端 Graph.ts 对齐）
// ─────────────────────────────────────────────────────────────

/// 一张候选卡。`ref_no` 就是注入 prompt 的序号（1-based），也是 AI 唯一被允许的锚点。
#[derive(Serialize, Clone, Debug)]
pub struct Candidate {
    pub ref_no: i64,
    pub knowledge_id: i64,
    pub code: String,
    pub title: String,
    pub excerpt: String,
    pub score: f64,
    /// 命中的路：`like` / `fts` / `both`（诊断用，UI 不显示）。
    pub via: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct TopicSummary {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub aliases: String,
    pub summary: String,
    /// **本次检索实际用过**的关键词（JSON 文本，结构见 `StoredKeywords`）。
    ///
    /// 前端直接拿去展示（「本次检索用了这些词：…」）—— 失败态下这是用户唯一能拿来自查的信息，
    /// 也让「这轮是 AI 扩词还是本地降级」变成可核对的事实而不是日志里的传闻。
    /// 空串 = 还没生成过。
    pub keywords: String,
    pub status: String,
    pub model: String,
    pub member_count: i64,
    pub ai_count: i64,
    pub manual_count: i64,
    pub gen_at: i64,
    pub created_at: i64,
}

#[derive(Serialize, Clone, Debug)]
pub struct TopicMember {
    pub knowledge_id: i64,
    pub code: String,
    pub title: String,
    pub excerpt: String,
    pub role: String,
    pub rel_type: String,
    pub reason: String,
    pub weight: f64,
    pub origin: String,
}

#[derive(Serialize, serde::Deserialize, Clone, Debug)]
pub struct TopicGroupOut {
    pub name: String,
    pub refs: Vec<i64>,
}

#[derive(Serialize, Debug)]
pub struct TopicGraph {
    pub topic: TopicSummary,
    pub members: Vec<TopicMember>,
    pub groups: Vec<TopicGroupOut>,
    pub missing: Vec<String>,
    pub next: Vec<String>,
}

/// 解析结果：`ref` → `knowledge_id` 之后的确定性产物（纯数据，可单测）。
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedMember {
    pub knowledge_id: i64,
    pub role: String,
    pub rel_type: String,
    pub reason: String,
}

/// 解析账本 —— **越界/重复/非法类型都必须留下可核对的计数**，不许静默。
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ResolveReport {
    pub members: Vec<ResolvedMember>,
    /// `ref` 越界（<1 或 > 候选数）被丢弃的条数。
    pub dropped_out_of_range: usize,
    /// 同一个 `knowledge_id` 被重复引用而丢弃的条数。
    pub dropped_duplicate: usize,
    /// `rel` 不在 `AI_REL_TYPES` 闭集内、被降级为 `related` 的条数。
    pub downgraded_rel: usize,
    /// `role` 不在 `TOPIC_ROLES` 内、被降级为 `related`（role 语义）的条数。
    pub downgraded_role: usize,
}

// ─────────────────────────────────────────────────────────────
// 关键字与候选搜寻
// ─────────────────────────────────────────────────────────────

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// 按字符截断并加省略号（**不要用字节切片** —— 中文会 panic）。
fn clip(s: &str, max: usize) -> String {
    let t = s.trim();
    if char_len(t) <= max {
        return t.to_string();
    }
    let mut out: String = t.chars().take(max).collect();
    out.push('\u{2026}');
    out
}

/// 概念名 + 别名拆成关键词表。分隔符覆盖中英文逗号/分号/顿号/空白。
///
/// 为什么必须支持别名：概念名少于 3 个字符时 FTS 路不可用（见文件头 ①），
/// 而中文概念名大多就是 2 个字 —— 别名是用户能提供的最便宜的补救手段。
pub fn keywords(title: &str, aliases: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        let v = s.trim().trim_matches(|c: char| c == '#' || c == '"' || c == '\'').trim();
        if v.is_empty() || v == title.trim() {
            return;
        }
        if !out.iter().any(|x| x == v) {
            out.push(v.to_string());
        }
    };
    for part in aliases.split([',', '\u{ff0c}', ';', '\u{ff1b}', '\u{3001}', ' ', '\t', '\n']) {
        push(part);
    }
    // 概念名本身永远参与检索，且排在第一位（分数权重最高在排序层给）
    let mut all = vec![title.trim().to_string()];
    all.extend(out);
    all.retain(|s| !s.is_empty());
    all.truncate(1 + MAX_ALIASES);
    all
}

/// 概念名 + 别名 → 带权重的关键词表（**不含任何切分**）。
///
/// 复用既有 `keywords()`：它已经处理了「别名按 8 种分隔符拆开 + 去掉与概念名重复 +
/// 上限 `MAX_ALIASES`」三件事，这套行为有单测锁着，不该在这里重写一遍。
/// 本函数只补一件事：**把「谁是概念名原话、谁是他的解释」带进权重**。
pub fn keywords_weighted(title: &str, aliases: &str) -> Vec<Keyword> {
    let t = title.trim();
    let mut out: Vec<Keyword> = Vec::new();
    if !t.is_empty() {
        out.push(Keyword { text: t.to_string(), weight: W_TITLE, kind: "title" });
    }
    for a in keywords(title, aliases) {
        if a == t {
            continue; // 概念名已按 W_TITLE 加过，不能再来一份低权重的
        }
        out.push(Keyword { text: a, weight: W_ALIAS, kind: "alias" });
    }
    out
}

/// 本地切分：把概念名按**虚词**切成连续实词段。**只作为 AI 扩词不可用时的兜底**。
///
/// 为什么权重最低（`W_SPLIT`）：切出来的是机械子串，其中一半是有名的泛词。
/// 「材料科学与基础」切出「材料科学」（29 张，正是要的）与「基础」（110 张，几乎全无关）
/// —— 两者只能靠权重分开。
///
/// ⚠ 虚词表只放**连接词与顿号**，不放「学」「论」这类实词字：
///   把它们当分隔符会把「材料科学」拆成「材料」「科」，直接毁掉精确段。
pub fn split_keywords(title: &str) -> Vec<String> {
    const STOP: [char; 8] = ['与', '和', '的', '及', '之', '、', '，', '—'];
    let t = title.trim();
    let mut out: Vec<String> = Vec::new();
    for seg in t.split(|c: char| STOP.contains(&c)) {
        let v = seg.trim();
        let l = char_len(v);
        if l >= KW_MIN_CHARS && l <= kmp_judge::TOPIC_MAX_KEYWORD_CHARS && !out.iter().any(|x| x == v) {
            out.push(v.to_string());
        }
    }
    out
}

/// 过滤模型给的关键词：去空白与包裹标点 / 去重 / 去主题名本身 / 卡词长 / 剔整词泛词 / 截断上限。
///
/// 返回 `(保留的词, 丢弃计数)`。**丢弃必须计数** —— 否则「模型给了 8 个、实际只用 3 个」
/// 这种状态在日志里完全看不出来（本项目已多次踩「静默丢弃」）。
pub fn filter_ai_keywords(raw: &[String], title: &str) -> (Vec<String>, usize) {
    let t = title.trim();
    let mut out: Vec<String> = Vec::new();
    let mut dropped = 0usize;
    for r in raw {
        let v = r
            .trim()
            .trim_matches(|c: char| c == '#' || c == '"' || c == '\'')
            .trim_matches(|c: char| c == '、' || c == '，' || c == ',' || c == '.' || c == '。')
            .trim();
        let l = char_len(v);
        let bad = v.is_empty()
            || l < KW_MIN_CHARS
            || l > kmp_judge::TOPIC_MAX_KEYWORD_CHARS
            || v == t
            || GENERIC_STOP.contains(&v)
            || out.iter().any(|x| x == v);
        if bad {
            dropped += 1;
            continue;
        }
        out.push(v.to_string());
        if out.len() >= kmp_judge::TOPIC_MAX_KEYWORDS {
            break;
        }
    }
    (out, dropped)
}

/// role 归一：闭集外（含空）统一落到 `related`。
///
/// ⚠ 这份判据被 `resolve_plan`（需要计数）与 `topic_member_add_inner`（不需要计数）**共用**。
/// 从前 `resolve_plan` 里内联写了一套 —— 那样"降级规则"就有两份实现，
/// 改一处漏一处是这种代码的固定结局。
fn role_of(raw: &str) -> String {
    let r = raw.trim().to_ascii_lowercase();
    if TOPIC_ROLES.contains(&r.as_str()) {
        r
    } else {
        "related".to_string()
    }
}

/// rel 归一：闭集外（含空）统一落到 `related`。判据同上，与 `role_of` 成对。
fn rel_of(raw: &str) -> String {
    let r = raw.trim().to_ascii_lowercase();
    if kmp_judge::AI_REL_TYPES.contains(&r.as_str()) {
        r
    } else {
        "related".to_string()
    }
}

// ─────────────────────────────────────────────────────────────
// 关键词：分层 + 权重（第 19 轮 · Q1-B）
// ─────────────────────────────────────────────────────────────

/// 权重分层 —— **不是装饰，是这套机制成立的前提**。
///
/// `candidates_weighted` 的 LIKE 打分只有三档（标题 3.0 / 摘要 2.0 / 其余 1.0），
/// **同分时按 id 升序**。实测（§N.17.2）：把「材料科学」（29 张相关）与「基础」
/// （110 张泛词）**同权**混在一起，真正想要的 29 张**只挤进候选池 6 张** ——
/// 因为两者同为「摘要命中」= 同分，排序退化成「谁 id 小谁靠前」，泛词把小 id 占满。
///
/// ⚠ 更隐蔽的是它的失败形态：池子非空 ⇒ **不再报失败** ⇒ 从「搜不到」变成
///   「搜到一堆不相干的」的**静默降质**。所以档位差必须够大（2.0 vs 0.6）。
pub const W_TITLE: f64 = 2.0;
/// 用户自己补的别名：可信度低于概念名原话，但高于模型给的词。
pub const W_ALIAS: f64 = 1.5;
/// AI 扩展出来的词：是「推断」，不是用户的原话。
pub const W_AI: f64 = 1.3;
/// 本地机械切分出来的段：一半会是有名的泛词，只能垫底。
pub const W_SPLIT: f64 = 0.6;

/// 一个检索关键词 + 权重 + 来源。
///
/// `kind` 只用于**日志与界面展示**（让用户看出「这轮是靠什么词搜到的」），不参与排序。
#[derive(Clone, Debug, PartialEq)]
pub struct Keyword {
    pub text: String,
    pub weight: f64,
    /// `title` / `alias` / `ai` / `split` / `stored`（从库里读回时）。
    pub kind: &'static str,
}

/// 只丢弃「**整词完全等于**」这些通用词的关键词 —— 不做子串判断，
/// 否则「材料科学基础」会因为含「基础」被误杀。
///
/// 为什么 prompt 里已经劝过、本地还要再拦一道：**模型不是确定性程序**。
/// prompt 写的是「像『基础』这种通用词，只有当它确实是核心词的一部分时才给」，
/// 而实测它仍可能单独吐出「基础」—— 而「基础」在本机库里命中 110 张、几乎全是无关卡。
/// ⇒ **外部模型给的约束必须再有一道本地勾选框**（禁止态条款会衰减，勾选框不会）。
const GENERIC_STOP: [&str; 14] = [
    "基础", "理论", "方法", "概念", "知识", "学习", "入门", "应用",
    "问题", "内容", "相关", "一般", "基本", "原理",
];

/// 词长下限：1 个字的词在 LIKE 下会命中几乎全库，是纯噪声。
const KW_MIN_CHARS: usize = 2;

struct Acc {
    id: i64,
    code: String,
    title: String,
    excerpt: String,
    score: f64,
    via: &'static str,
}

/// 候选搜寻（第 19 轮起由 `candidates_weighted` 承担）。
///
/// 编号规则：按 score 降序（同分按 id 升序稳定）后取前 `pool` 条，`ref_no` = 1..=N。
/// **这个编号必须与注入 prompt 的顺序完全一致**，否则 AI 回的 ref 会指向别的卡。
///
/// 与改动前的唯一差别：每个词的命中分要**乘上该词的权重**（见 `W_TITLE`）。
/// 生产调用方只有两个，都传「库里存下来的关键词」——
/// 这样预览与生成、生成与解析三处的编号必然一致（`ref_no` 错位是静默指错卡，最难查）。

/// 带权重的候选搜寻（第 19 轮新增的**主路**；`candidates` 只是它的一个薄封装）。
///
/// 编号规则与改动前**逐项相同**（按 score 降序、同分按 id 升序，取前 `pool` 条，
/// `ref_no` = 1..=N）—— 这条极重要：`ref_no` 是 AI 唯一被允许的锚点，
/// 编号一变它回的 ref 就会指到别的卡。
/// 唯一的变化是 **score 现在是「命中档位 × 关键词权重」**，理由见 `W_TITLE` 的注释。
pub fn candidates_weighted(db: &Db, kws: &[Keyword], pool: usize) -> Result<Vec<Candidate>, String> {
    if kws.is_empty() {
        return Ok(Vec::new());
    }
    let pool = pool.clamp(1, CAND_POOL);
    let baseline = {
        let conn = db.conn.lock();
        crate::knowledge::baseline_id(&conn)
    };

    let mut acc: std::collections::HashMap<String, Acc> = std::collections::HashMap::new();

    // ── 路① LIKE（永远可用；1~2 字的词只有它能救）──
    for kw in kws {
        let pattern = format!("%{}%", kw.text);
        let rows: Vec<(i64, String, String, f64, String)> = {
            let conn = db.conn.lock();
            let mut stmt = conn
                .prepare(
                    // 打分：标题命中 > 摘要命中 > 正文命中。`ORDER BY sc DESC, id` 保证稳定。
                    "SELECT id, code, title,
                            CASE WHEN title LIKE ?1 THEN 3.0
                                 WHEN summary LIKE ?1 THEN 2.0
                                 ELSE 1.0 END AS sc,
                            COALESCE(NULLIF(summary, ''), body_md)
                     FROM knowledge
                     WHERE id > ?2
                       AND (title LIKE ?1 OR summary LIKE ?1 OR body_md LIKE ?1)
                     ORDER BY sc DESC, id
                     LIMIT ?3",
                )
                .map_err(|e| format!("候选 LIKE 查询准备失败: {e}"))?;
            let mapped = stmt
                .query_map(params![pattern, baseline, pool as i64], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })
                .map_err(|e| format!("候选 LIKE 查询失败: {e}"))?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| format!("候选 LIKE 遍历失败: {e}"))?;
            mapped
        };
        for (id, code, t, sc, body) in rows {
            // ⚠ 权重在这里乘进去 —— 这是「泛词不许挤掉精确词」的唯一实现点。
            merge(&mut acc, id, code, t, body, sc * kw.weight, "like");
        }
    }

    // ── 路② FTS5（trigram；**仅当关键词 ≥ 3 字符**，否则它恒返回 0）──
    for kw in kws {
        if char_len(&kw.text) < FTS_MIN_CHARS {
            continue;
        }
        // ⚠ search_fts 内部自己会锁 —— 这里必须先放掉 acc 之外的所有锁（上面已出块）。
        match crate::knowledge::search_fts(db, &kw.text, Some(pool)) {
            Ok(hits) => {
                let n = hits.len().max(1) as f64;
                for (i, h) in hits.iter().enumerate() {
                    // rank 升序 ⇒ 位置衰减；FTS 命中的权重 2.5 略低于「标题精确命中」的 3.0
                    let sc = 2.5 * (1.0 - (i as f64 / n)) * kw.weight;
                    merge(&mut acc, h.id, h.code.clone(), h.title.clone(), h.snippet.clone(), sc, "fts");
                }
            }
            Err(e) => crate::log(&format!("[TOPIC] FTS 候选路失败（降级为纯 LIKE）: {e}")),
        }
    }

    let mut v: Vec<Acc> = acc.into_values().collect();
    v.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.cmp(&b.id))
    });
    v.truncate(pool);

    let out: Vec<Candidate> = v
        .into_iter()
        .enumerate()
        .map(|(i, a)| Candidate {
            ref_no: i as i64 + 1,
            knowledge_id: a.id,
            code: a.code,
            title: a.title.clone(),
            // 现实语料里 title 本身就是 summary 的前 40 字（derive_meta 的产物），
            // 直接并列会得到「结论：… —— 结论：…」这种重复行。前缀相同就不重复贴摘要。
            excerpt: excerpt_for(&a.title, &a.excerpt),
            score: a.score,
            via: a.via.to_string(),
        })
        .collect();

    crate::log(&format!(
        "[TOPIC] 候选搜寻 title=\"{}\" 关键词={} 命中={} 词表={}",
        kws.first().map(|k| k.text.as_str()).unwrap_or(""),
        kws.len(),
        out.len(),
        // 词表**必须打印**：本轮故障的排查就卡在「只知道关键词=1、不知道那一个是什么」。
        // 记上 kind 前缀（title/alias/ai/split），一眼能看出这轮靠谁搜到的。
        kws.iter().map(|k| format!("{}/{}", k.kind, k.text)).collect::<Vec<_>>().join("|")
    ));
    Ok(out)
}

fn merge(
    acc: &mut std::collections::HashMap<String, Acc>,
    id: i64,
    code: String,
    title: String,
    body: String,
    sc: f64,
    via: &'static str,
) {
    use std::collections::hash_map::Entry;
    match acc.entry(code.clone()) {
        Entry::Occupied(mut o) => {
            let a = o.get_mut();
            // 多路命中 ⇒ 累加分数（相当于「两路都认为它相关」的加权），并把 via 标成 both
            a.score += sc;
            if a.via != via {
                a.via = "both";
            }
            if a.excerpt.trim().is_empty() {
                a.excerpt = body;
            }
        }
        Entry::Vacant(e) => {
            e.insert(Acc { id, code, title, excerpt: body, score: sc, via });
        }
    }
}

/// 生成给模型看的那一行摘要。title 与 excerpt 前缀重合时不再重复贴（见 `candidates` 注释）。
fn excerpt_for(title: &str, body: &str) -> String {
    let t = title.trim();
    let b = body.trim();
    if b.is_empty() {
        return String::new();
    }
    let probe: String = t.chars().take(12).collect();
    if !probe.is_empty() && b.starts_with(&probe) {
        return String::new();
    }
    clip(b, EXCERPT_CHARS)
}

/// 拼注入 prompt 的候选行：`标题 — 摘要`（摘要与标题重复时只有标题）。
pub fn candidate_lines(cands: &[Candidate]) -> Vec<String> {
    cands
        .iter()
        .map(|c| {
            if c.excerpt.is_empty() {
                c.title.trim().to_string()
            } else {
                format!("{} \u{2014} {}", c.title.trim(), c.excerpt)
            }
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────
// 解析：AI 的 ref → knowledge_id（**纯函数，可单测**）
// ─────────────────────────────────────────────────────────────

/// 把 AI 的 `TopicPlan` 解析成确定的成员表。**这是整套设计的关键一步**。
///
/// 容错原则（Q4=A：一次成图，所以**不许因为一条脏数据毁掉整张图**）：
/// - `ref` 越界 / 非正数 ⇒ 丢弃并计数
/// - 同一卡被引用多次 ⇒ 取第一条，其余丢弃并计数
/// - `rel` 不在闭集 ⇒ 降级为 `related` 并计数（现有的 `insert_ai_relation` 是直接报错，
///   那在批量场景下等于整批失败）
/// - `role` 不在闭集 ⇒ 降级为 `related`
/// - `reason` 为空也保留（只是图上没 tooltip），不丢弃
pub fn resolve_plan(plan: &kmp_judge::TopicPlan, cands: &[Candidate]) -> ResolveReport {
    let mut rep = ResolveReport::default();
    let n = cands.len() as i64;
    for node in &plan.nodes {
        let r = node.ref_no;
        if r < 1 || r > n {
            rep.dropped_out_of_range += 1;
            continue;
        }
        let kid = cands[(r - 1) as usize].knowledge_id;

        // 降级计数只统计「**写了**但不在闭集里」的（空值不算脏数据，只是没填）
        let role_raw = node.role.trim().to_ascii_lowercase();
        let role = role_of(&node.role);
        if role_raw != role && !role_raw.is_empty() {
            rep.downgraded_role += 1;
        }

        let rel_raw = node.rel.trim().to_ascii_lowercase();
        let rel = rel_of(&node.rel);
        if rel_raw != rel && !rel_raw.is_empty() {
            rep.downgraded_rel += 1;
        }

        if rep.members.iter().any(|m| m.knowledge_id == kid) {
            rep.dropped_duplicate += 1;
            continue;
        }
        rep.members.push(ResolvedMember {
            knowledge_id: kid,
            role,
            rel_type: rel,
            reason: clip(&node.reason, 60),
        });
    }
    rep
}

// ─────────────────────────────────────────────────────────────
// 落库
// ─────────────────────────────────────────────────────────────

fn next_topic_code(tx: &Transaction) -> Result<String, String> {
    tx.execute("INSERT OR IGNORE INTO meta(key,value) VALUES ('next_topic_no','1')", [])
        .map_err(|e| format!("next_topic_no 初始化失败: {e}"))?;
    let n: i64 = tx
        .query_row("SELECT CAST(value AS INTEGER) FROM meta WHERE key='next_topic_no'", [], |r| r.get(0))
        .map_err(|e| format!("next_topic_no 读取失败: {e}"))?;
    tx.execute(
        "UPDATE meta SET value=?1 WHERE key='next_topic_no'",
        params![(n + 1).to_string()],
    )
    .map_err(|e| format!("next_topic_no 推进失败: {e}"))?;
    Ok(format!("T{n:04x}"))
}

/// 落库用的关键词（一行一个词）。**JSON 而不是逗号串**：权重与来源都要一起存，
/// 而逗号串装不下这三样（本项目已有「为了省一个字段而把语义压进字符串」的教训）。
#[derive(Serialize, serde::Deserialize, Default, Clone, Debug)]
pub struct StoredKeyword {
    /// 词面。字段名取 `t` 是为了让落库的 JSON 短一点（它会出现在界面上）。
    pub t: String,
    #[serde(default)]
    pub w: f64,
    /// 来源：title / alias / ai / split。界面据此标「这轮是 AI 扩词还是本地降级」。
    #[serde(default)]
    pub k: String,
}

#[derive(Serialize, serde::Deserialize, Default, Clone, Debug)]
pub struct StoredKeywords {
    /// `ai`（扩词成功）或 `local`（降级）。空串 = 还没生成过。
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub words: Vec<StoredKeyword>,
}

/// 落库「本次实际用过的关键词」。
///
/// **生成与失败两条路径都会走它**，而且是在**搜寻之前**写 —— 失败态下用户最需要看到的就是
/// 「你到底拿什么词去找过」，这是失败文案里那句话的唯一数据来源。
///
/// 与 `store_members_inner` 分成两个函数是有意的：后者在失败分支里也会被调用并且会写
/// `status`/`model`，把 keywords 混进去会让「谁负责写 keywords」出现两个入口。
pub fn set_topic_keywords_inner(
    db: &Db,
    topic_id: i64,
    kws: &[Keyword],
    source: &str,
) -> Result<(), String> {
    let sk = StoredKeywords {
        source: source.to_string(),
        words: kws
            .iter()
            .map(|k| StoredKeyword { t: k.text.clone(), w: k.weight, k: k.kind.to_string() })
            .collect(),
    };
    let json = serde_json::to_string(&sk).unwrap_or_else(|_| "{}".into());
    let conn = db.conn.lock();
    conn.execute(
        "UPDATE graph_topic SET keywords=?2 WHERE id=?1",
        params![topic_id, json],
    )
    .map_err(|e| format!("写主题关键词失败 id={topic_id}: {e}"))?;
    Ok(())
}

/// 读回上次用过的关键词。空串 / 坏 JSON / 空词表 ⇒ **回落到「概念名 + 别名」两档**。
///
/// 为什么必须有这条回落：单测直接调 `apply_plan_inner`（不经 `topic_generate_inner`），
/// 那时库里没有关键词 ⇒ 行为必须与改动前**逐项等价**，否则既有单测会集体变红，
/// 而「测试红了就改断言」正是本项目禁止的做法。
fn stored_keywords(db: &Db, topic_id: i64, title: &str, aliases: &str) -> Vec<Keyword> {
    let raw: String = {
        let conn = db.conn.lock();
        conn.query_row(
            "SELECT keywords FROM graph_topic WHERE id=?1",
            params![topic_id],
            |r| r.get(0),
        )
        .unwrap_or_default()
    };
    if let Ok(sk) = serde_json::from_str::<StoredKeywords>(&raw) {
        if !sk.words.is_empty() {
            return sk
                .words
                .into_iter()
                .filter(|w| !w.t.trim().is_empty())
                .map(|w| Keyword {
                    text: w.t,
                    // 权重为 0 说明是老数据或坏数据 ⇒ 给个中档，别让它退化成 0 分（等于没用）
                    weight: if w.w > 0.0 { w.w } else { W_ALIAS },
                    kind: "stored",
                })
                .collect();
        }
    }
    keywords_weighted(title, aliases)
}

/// 调一次模型拿关键词扩展。**任何失败都返回 `None`**（由调用方降级），不向主流程抛错。
fn expand_keywords_via_ai(title: &str, aliases: &str) -> Option<Vec<String>> {
    let prompt = kmp_judge::topic_keywords_prompt_block(title, aliases);
    let t0 = std::time::Instant::now();
    let (model, raw) = match call_model(&prompt) {
        Ok(v) => v,
        Err(e) => {
            crate::log(&format!(
                "[TOPIC] 关键词扩展失败（将降级为本地切分，主流程继续）: {e}"
            ));
            return None;
        }
    };
    let got = match kmp_judge::parse_topic_keywords(&raw) {
        Some(v) => v,
        None => {
            crate::log(&format!(
                "[TOPIC] 关键词扩展：模型响应里没有 keywords 块（将降级）。model={model} raw[..200]={}",
                clip(&raw, 200)
            ));
            return None;
        }
    };
    let raw_n = got.len();
    let (kept, dropped) = filter_ai_keywords(&got, title);
    crate::log(&format!(
        "[TOPIC] 关键词扩展 耗时={}ms model={model} 模型给出={raw_n} 保留={} 丢弃={dropped}（丢弃口径：空/超长/等于主题名/整词泛词/重复）",
        t0.elapsed().as_millis(),
        kept.len()
    ));
    if kept.is_empty() {
        None
    } else {
        Some(kept)
    }
}

/// 关键词计划：**Q1-B —— AI 扩展前置**；AI 不可用时降级为本地切分。
///
/// 返回 `(关键词表, 来源标记)`。来源标记会落库并在界面上显示 ——
/// 「这轮搜不到，到底怪词还是怪库」必须一眼可辨，不能靠翻日志。
///
/// ⚠ **AI 失败绝不允许拖垮整个生成**：扩词是「提高命中率的辅助」，不是必需环节。
///   它失败时退回「概念名 + 别名 + 本地切分」，主流程照走
///   （代价只是命中率回到改动前的水平，而不是功能不可用 —— 离线/本地模型场景必须能用）。
pub fn plan_keywords(title: &str, aliases: &str) -> (Vec<Keyword>, String) {
    let mut kws = keywords_weighted(title, aliases);
    if let Some(ai) = expand_keywords_via_ai(title, aliases) {
        let n = ai.len();
        crate::log(&format!(
            "[TOPIC] 关键词扩展采用 AI 结果：{n} 个（主题「{title}」）"
        ));
        for t in ai {
            kws.push(Keyword { text: t, weight: W_AI, kind: "ai" });
        }
        return (kws, "ai".to_string());
    }
    let split = split_keywords(title);
    let mut added = 0usize;
    for t in split {
        if kws.iter().any(|k| k.text == t) {
            continue;
        }
        kws.push(Keyword { text: t, weight: W_SPLIT, kind: "split" });
        added += 1;
    }
    crate::log(&format!(
        "[TOPIC] 关键词扩展降级为本地切分：新增 {added} 个（原因见上一条日志）。主流程继续。"
    ));
    (kws, "local".to_string())
}

pub fn topic_create_inner(db: &Db, title: &str, aliases: &str) -> Result<i64, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("主题名不能为空".into());
    }
    if char_len(title) > 40 {
        return Err("主题名过长（≤40 字）".into());
    }
    let now_ms = chrono::Local::now().timestamp_millis();
    let mut conn = db.conn.lock();
    let tx = conn.transaction().map_err(|e| format!("建主题事务失败: {e}"))?;
    let code = next_topic_code(&tx)?;
    tx.execute(
        "INSERT INTO graph_topic(code,title,aliases,status,created_at) VALUES (?1,?2,?3,'draft',?4)",
        params![code, title, aliases.trim(), now_ms],
    )
    .map_err(|e| format!("建主题失败: {e}"))?;
    let id = tx.last_insert_rowid();
    tx.commit().map_err(|e| format!("建主题提交失败: {e}"))?;
    crate::log(&format!("[TOPIC] create id={id} code={code} title=\"{title}\""));
    Ok(id)
}

/// 写成员：**重跑只删 `origin='ai'`，保留 `origin='manual'`**（Q4=A 的幂等要求）。
///
/// 用户手工加/删过的卡不能被 AI 重跑冲掉 —— 否则「人工修订」等于不存在
/// （表现是「我加的卡过两天自己没了」）。
pub fn store_members_inner(
    db: &Db,
    topic_id: i64,
    rep: &ResolveReport,
    plan: &kmp_judge::TopicPlan,
    groups: &[TopicGroupOut],
    status: &str,
    model: &str,
) -> Result<(), String> {
    let now_ms = chrono::Local::now().timestamp_millis();
    let groups_json = serde_json::to_string(groups).unwrap_or_else(|_| "[]".into());
    let missing_json = serde_json::to_string(&plan.missing).unwrap_or_else(|_| "[]".into());
    let next_json = serde_json::to_string(&plan.next).unwrap_or_else(|_| "[]".into());
    let definition = clip(&plan.definition, 120);

    let mut conn = db.conn.lock();
    let tx = conn.transaction().map_err(|e| format!("落主题成员事务失败: {e}"))?;
    tx.execute(
        "DELETE FROM graph_topic_member WHERE topic_id=?1 AND origin='ai'",
        params![topic_id],
    )
    .map_err(|e| format!("清理旧 AI 成员失败: {e}"))?;
    for m in &rep.members {
        tx.execute(
            "INSERT OR IGNORE INTO graph_topic_member
                (topic_id, knowledge_id, role, rel_type, reason, weight, origin, created_at)
             VALUES (?1,?2,?3,?4,?5,1.0,'ai',?6)",
            params![topic_id, m.knowledge_id, m.role, m.rel_type, m.reason, now_ms],
        )
        .map_err(|e| format!("写主题成员失败 kid={}: {e}", m.knowledge_id))?;
    }
    tx.execute(
        "UPDATE graph_topic
            SET summary=?2, status=?3, model=?4, gen_at=?5,
                groups_json=?6, missing_json=?7, next_json=?8
          WHERE id=?1",
        params![topic_id, definition, status, model, now_ms, groups_json, missing_json, next_json],
    )
    .map_err(|e| format!("更新主题元信息失败: {e}"))?;
    tx.commit().map_err(|e| format!("落主题成员提交失败: {e}"))?;
    Ok(())
}

/// 把模型原始响应落成图谱。**这是可单测的接缝**：喂进固定文本（含坏 JSON）断言库状态。
///
/// 解析失败 / 缺 `topic` 字段 ⇒ `status='failed'`，**原始响应写日志**（截断），绝不静默。
/// 沿用 `parse_ai_suggestions` 的纪律：大括号不配平就当作坏 JSON，但正文不被吞掉。
pub fn apply_plan_inner(db: &Db, topic_id: i64, raw: &str, model: &str) -> Result<TopicGraph, String> {
    // ⚠ 用 `parse_topic_plan` 而不是 `parse_ai_suggestions`：
    //   后者在「正文为空」时会丢弃建议（为判读场景设计的约束），
    //   而主题场景下「模型只回 JSON」也该成图。详见 judge_lib::parse_topic_plan 的注释。
    let plan = match kmp_judge::parse_topic_plan(raw) {
        Some(p) => p,
        None => {
            crate::log(&format!(
                "[TOPIC] 解析失败 topic_id={topic_id} model={model} raw[..400]={}",
                clip(raw, 400)
            ));
            let empty = kmp_judge::TopicPlan::default();
            let rep = ResolveReport::default();
            store_members_inner(db, topic_id, &rep, &empty, &[], "failed", model)?;
            return Err("模型没有返回规定的结构化块（已记入日志，可重试）".into());
        }
    };

    let topic = topic_row(db, topic_id)?;
    // ⚠ **必须与注入 prompt 时用的是同一套关键词**：`ref_no` 是 AI 唯一被允许的锚点，
    //   两次搜寻的编号一旦不一致，它回的 ref 就会指到别的卡（静默指错，不是报错）。
    //   来源是库里的 `keywords` 列 —— `topic_generate_inner` 在**搜寻之前**写入的。
    let kws = stored_keywords(db, topic_id, &topic.title, &topic.aliases);
    let cands = candidates_weighted(db, &kws, CAND_INJECT)?;
    let rep = resolve_plan(&plan, &cands);

    // groups 的 ref 也要过一遍同样的解析（非法 ref 直接过滤掉，不报错）
    let n = cands.len() as i64;
    let groups: Vec<TopicGroupOut> = plan
        .groups
        .iter()
        .map(|g| TopicGroupOut {
            name: clip(&g.name, 20),
            refs: g.refs.iter().copied().filter(|r| *r >= 1 && *r <= n).collect(),
        })
        .filter(|g| !g.name.is_empty() && !g.refs.is_empty())
        .collect();

    let status = if rep.members.is_empty() { "failed" } else { "ready" };
    store_members_inner(db, topic_id, &rep, &plan, &groups, status, model)?;
    if status == "failed" {
        return Err("模型给出的引用序号全部无效（已记入日志，可重试）".into());
    }

    crate::log(&format!(
        "[TOPIC] generate done topic_id={topic_id} 成员={} 越界丢弃={} 重复丢弃={} rel降级={} role降级={}",
        rep.members.len(),
        rep.dropped_out_of_range,
        rep.dropped_duplicate,
        rep.downgraded_rel,
        rep.downgraded_role
    ));
    topic_get_inner(db, topic_id)
}

// ─────────────────────────────────────────────────────────────
// 查询
// ─────────────────────────────────────────────────────────────

fn topic_row(db: &Db, topic_id: i64) -> Result<TopicSummary, String> {
    let conn = db.conn.lock();
    conn.query_row(
        "SELECT t.id, t.code, t.title, t.aliases, t.summary, t.status, t.model, t.gen_at, t.created_at,
                (SELECT COUNT(*) FROM graph_topic_member m WHERE m.topic_id=t.id),
                (SELECT COUNT(*) FROM graph_topic_member m WHERE m.topic_id=t.id AND m.origin='ai'),
                (SELECT COUNT(*) FROM graph_topic_member m WHERE m.topic_id=t.id AND m.origin='manual'),
                -- ⚠ 追加在**最后**：前三个子查询的列序号（9/10/11）被 mapper 硬编码着，
                --   插在中间会让 ai_count/manual_count 全部读错列（静默错值）。
                t.keywords
           FROM graph_topic t WHERE t.id=?1",
        params![topic_id],
        |r| {
            Ok(TopicSummary {
                id: r.get(0)?,
                code: r.get(1)?,
                title: r.get(2)?,
                aliases: r.get(3)?,
                summary: r.get(4)?,
                status: r.get(5)?,
                model: r.get(6)?,
                member_count: r.get(9)?,
                ai_count: r.get(10)?,
                manual_count: r.get(11)?,
                gen_at: r.get(7)?,
                created_at: r.get(8)?,
                keywords: r.get(12)?,
            })
        },
    )
    .map_err(|e| format!("主题不存在或读取失败 id={topic_id}: {e}"))
}

pub fn topic_get_inner(db: &Db, topic_id: i64) -> Result<TopicGraph, String> {
    let topic = topic_row(db, topic_id)?;
    let (members, groups, missing, next) = {
        let conn = db.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT m.knowledge_id, k.code, k.title,
                        COALESCE(NULLIF(k.summary,''), k.body_md),
                        m.role, m.rel_type, m.reason, m.weight, m.origin
                   FROM graph_topic_member m
                   JOIN knowledge k ON k.id = m.knowledge_id
                  WHERE m.topic_id=?1
                  ORDER BY m.role, m.created_at, m.knowledge_id",
            )
            .map_err(|e| format!("主题成员查询失败: {e}"))?;
        let ms: Vec<TopicMember> = stmt
            .query_map(params![topic_id], |r| {
                let title: String = r.get(2)?;
                let body: String = r.get(3)?;
                Ok(TopicMember {
                    knowledge_id: r.get(0)?,
                    code: r.get(1)?,
                    title: title.clone(),
                    excerpt: excerpt_for(&title, &body),
                    role: r.get(4)?,
                    rel_type: r.get(5)?,
                    reason: r.get(6)?,
                    weight: r.get(7)?,
                    origin: r.get(8)?,
                })
            })
            .map_err(|e| format!("主题成员读取失败: {e}"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| format!("主题成员遍历失败: {e}"))?;

        let meta: (String, String, String) = conn
            .query_row(
                "SELECT groups_json, missing_json, next_json FROM graph_topic WHERE id=?1",
                params![topic_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap_or(("[]".into(), "[]".into(), "[]".into()));
        let gj: Vec<TopicGroupOut> = serde_json::from_str(&meta.0).unwrap_or_default();
        let mj: Vec<String> = serde_json::from_str(&meta.1).unwrap_or_default();
        let nj: Vec<String> = serde_json::from_str(&meta.2).unwrap_or_default();
        (ms, gj, mj, nj)
    };
    Ok(TopicGraph { topic, members, groups, missing, next })
}

pub fn topic_list_inner(db: &Db) -> Result<Vec<TopicSummary>, String> {
    let ids: Vec<i64> = {
        let conn = db.conn.lock();
        let mut stmt = conn
            .prepare("SELECT id FROM graph_topic ORDER BY created_at DESC, id DESC")
            .map_err(|e| format!("主题列表查询失败: {e}"))?;
        // ⚠ 必须先把值落到局部变量再当块值：块尾直接写 `stmt.query_map(...)` 时，
        //   临时值的析构排在 conn/stmt 之后 ⇒ E0597「borrowed value does not live long enough」。
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))
            .map_err(|e| format!("主题列表读取失败: {e}"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| format!("主题列表遍历失败: {e}"))?;
        rows
    };
    ids.into_iter().map(|id| topic_row(db, id)).collect()
}

// ─────────────────────────────────────────────────────────────
// 模型调用
// ─────────────────────────────────────────────────────────────

/// 调模型拿主题骨架。返回 `(模型名, 原始文本)`。
///
/// 走 `openai_complete` / `ollama_complete` 而**不是** `openai_judge_with_prompt`：
/// 后者会把响应再解析成 `GeneratedVerdict`，解析失败会触发重试甚至直接 Err ——
/// 而主题响应本来就不是判读结论，会被它判成「解析失败」。
fn call_model(prompt: &str) -> Result<(String, String), String> {
    if kmp_judge::is_api_mode() {
        let cfg = kmp_judge::OpenAICfg::default();
        let model = cfg.model.clone();
        let raw = kmp_judge::openai_complete(prompt, &cfg, None)?;
        Ok((model, raw))
    } else {
        let cfg = kmp_judge::OllamaCfg::default();
        let model = cfg.model.clone();
        let raw = kmp_judge::ollama_complete(prompt, &cfg)?;
        Ok((model, raw))
    }
}

pub fn topic_generate_inner(db: &Db, topic_id: i64) -> Result<TopicGraph, String> {
    let topic = topic_row(db, topic_id)?;

    // ── 步骤 1：定关键词（Q1-B：AI 扩展前置；AI 不可用则本地降级）──
    let (kws, source) = plan_keywords(&topic.title, &topic.aliases);
    // ⚠ **先落库再搜寻**：失败路径也要留下「我搜过什么」，否则失败态的界面无话可说
    //   （而「界面上写的东西必须有数据支撑」正是本轮要修的 D4）。
    set_topic_keywords_inner(db, topic_id, &kws, &source)?;
    crate::log(&format!(
        "[TOPIC] 关键词计划 topic_id={topic_id} 来源={source} 个数={} 词表={}",
        kws.len(),
        kws.iter().map(|k| format!("{}/{}", k.kind, k.text)).collect::<Vec<_>>().join(" ")
    ));

    // ── 步骤 2：候选搜寻 ──
    let cands = candidates_weighted(db, &kws, CAND_INJECT)?;
    if cands.is_empty() {
        // 文案里的词表**来自真实数据**（刚落库的那份）—— 用户据此才知道下一步该改什么。
        let used = kws.iter().map(|k| k.text.as_str()).collect::<Vec<_>>().join("、");
        let msg = format!(
            "库里没有搜到与「{}」相关的卡片。本次实际检索用的词是：{}。             可以点「编辑概念名 / 别名」补 1-2 个更接近课本写法的关键词后重试，             或先用「＋ 添加成员」手工挑几张卡进来。",
            topic.title, used
        );
        // 状态如实标 failed —— 不静默停住（「点了一下什么都没发生」是禁止的）
        let empty = kmp_judge::TopicPlan::default();
        store_members_inner(db, topic_id, &ResolveReport::default(), &empty, &[], "failed", "")?;
        return Err(msg);
    }
    let lines = candidate_lines(&cands);
    let prompt = kmp_judge::topic_prompt_block(&topic.title, &topic.aliases, &lines);
    crate::log(&format!(
        "[TOPIC] generate start topic_id={topic_id} 候选={} prompt_chars={}",
        cands.len(),
        prompt.chars().count()
    ));
    let (model, raw) = call_model(&prompt)?;
    apply_plan_inner(db, topic_id, &raw, &model)
}

pub fn topic_member_del_inner(db: &Db, topic_id: i64, knowledge_id: i64) -> Result<(), String> {
    let conn = db.conn.lock();
    let n = conn
        .execute(
            "DELETE FROM graph_topic_member WHERE topic_id=?1 AND knowledge_id=?2",
            params![topic_id, knowledge_id],
        )
        .map_err(|e| format!("删成员失败: {e}"))?;
    if n == 0 {
        return Err(format!("成员不存在 topic={topic_id} kid={knowledge_id}"));
    }
    crate::log(&format!("[TOPIC] member_del topic={topic_id} kid={knowledge_id}"));
    Ok(())
}

/// 手工把一张卡加进主题（**这是 `origin='manual'` 唯一的生产来源**）。
///
/// 为什么 `ON CONFLICT` 要**升级**而不是报错：这张卡可能已被 AI 选进主题。
/// 用户既然后来手工又加了一次，说明他认可它 —— 那就该在下次重跑时被保护。
/// 报「已存在」等于把用户的一次确认丢掉，还让他以为操作失败了。
pub fn topic_member_add_inner(
    db: &Db,
    topic_id: i64,
    knowledge_id: i64,
    role: Option<String>,
    rel_type: Option<String>,
    reason: Option<String>,
) -> Result<(), String> {
    let _ = topic_row(db, topic_id)?; // 主题不存在就别往下走（否则会写下孤儿成员行）
    let now_ms = chrono::Local::now().timestamp_millis();
    let role = role_of(role.as_deref().unwrap_or(""));
    let rel = rel_of(rel_type.as_deref().unwrap_or(""));
    let reason = clip(reason.as_deref().unwrap_or(""), 60);

    let conn = db.conn.lock();
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM knowledge WHERE id=?1",
            params![knowledge_id],
            |r| r.get(0),
        )
        .map_err(|e| format!("校验卡片失败: {e}"))?;
    if exists == 0 {
        return Err(format!("卡片不存在 id={knowledge_id}"));
    }
    conn.execute(
        "INSERT INTO graph_topic_member
            (topic_id, knowledge_id, role, rel_type, reason, weight, origin, created_at)
         VALUES (?1,?2,?3,?4,?5,1.0,'manual',?6)
         ON CONFLICT(topic_id, knowledge_id) DO UPDATE SET
            origin='manual',
            role=excluded.role,
            rel_type=excluded.rel_type,
            reason=excluded.reason",
        params![topic_id, knowledge_id, role, rel, reason, now_ms],
    )
    .map_err(|e| format!("添加成员失败: {e}"))?;
    crate::log(&format!(
        "[TOPIC] member_add topic={topic_id} kid={knowledge_id} role={role} rel={rel}"
    ));
    Ok(())
}

/// 改概念名 / 别名。**这是把 §N.17.3 那个死局拆掉的函数**。
///
/// 死局的原貌：失败文案写「可以补充别名后重试」，而后端 8 个主题命令里
/// **没有任何一个能改 `aliases`** ⇒ 界面让用户做一件做不到的事，
/// 他唯一的出路是删掉主题重建，而重建时若还是不知道该填什么，会再踩一次。
///
/// 三条设计决定：
/// - **只传了的字段才改**（`None` = 不动）。前端表单可以只提交用户真正编辑过的那一个。
/// - **不动成员**。改别名只是改「下次去哪里找」，已经把图建好的成员不该被清掉
///   （清掉是不可逆的：AI 成员没了、手工成员也一并消失）。要换成员就点「生成图谱」。
/// - ★ **改完必须清空 `keywords`**。否则预览会拿旧词去搜，用户看到的结果与他刚改的别名
///   对不上 —— 这是「用户以为改了却没生效」的典型静默失效形态。
pub fn topic_update_inner(
    db: &Db,
    topic_id: i64,
    title: Option<String>,
    aliases: Option<String>,
) -> Result<(), String> {
    let cur = topic_row(db, topic_id)?;
    let new_title = match title {
        Some(t) => {
            let v = t.trim().to_string();
            if v.is_empty() {
                return Err("主题名不能为空".into());
            }
            if char_len(&v) > 40 {
                return Err("主题名过长（≤40 字）".into());
            }
            v
        }
        None => cur.title.clone(),
    };
    let new_aliases = match aliases {
        Some(a) => a.trim().to_string(),
        None => cur.aliases.clone(),
    };
    if new_title == cur.title && new_aliases == cur.aliases {
        return Ok(()); // 无变化：不写盘、不清关键词（否则一次空提交会把预览的缓存打掉）
    }
    let conn = db.conn.lock();
    conn.execute(
        "UPDATE graph_topic SET title=?2, aliases=?3, keywords='' WHERE id=?1",
        params![topic_id, new_title, new_aliases],
    )
    .map_err(|e| format!("改主题失败 id={topic_id}: {e}"))?;
    crate::log(&format!(
        "[TOPIC] update id={topic_id} title=\"{new_title}\" aliases=\"{new_aliases}\"（keywords 已清空，待下次生成重算）"
    ));
    Ok(())
}

pub fn topic_delete_inner(db: &Db, topic_id: i64) -> Result<(), String> {
    let conn = db.conn.lock();
    let n = conn
        .execute("DELETE FROM graph_topic WHERE id=?1", params![topic_id])
        .map_err(|e| format!("删主题失败: {e}"))?;
    if n == 0 {
        return Err(format!("主题不存在 id={topic_id}"));
    }
    crate::log(&format!("[TOPIC] delete id={topic_id}"));
    Ok(())
}

// ─────────────────────────────────────────────────────────────
// tauri 命令
// ─────────────────────────────────────────────────────────────

#[tauri::command]
pub fn topic_list() -> Result<Vec<TopicSummary>, String> {
    let db = global().ok_or("数据库未初始化")?;
    topic_list_inner(db)
}

#[tauri::command]
pub fn topic_create(title: String, aliases: Option<String>) -> Result<i64, String> {
    let db = global().ok_or("数据库未初始化")?;
    topic_create_inner(db, &title, aliases.as_deref().unwrap_or(""))
}

#[tauri::command]
pub fn topic_get(topic_id: i64) -> Result<TopicGraph, String> {
    let db = global().ok_or("数据库未初始化")?;
    topic_get_inner(db, topic_id)
}

/// 候选预览（不进模型）：让 UI 能在生成前显示「搜到了什么、编号是什么」。
#[tauri::command]
pub fn topic_candidates(topic_id: i64) -> Result<Vec<Candidate>, String> {
    let db = global().ok_or("数据库未初始化")?;
    let t = topic_row(db, topic_id)?;
    // ⚠ 预览必须与生成**用同一套关键词**。改动前两者都用 title+aliases，天然一致；
    //   现在生成会叠 AI 扩词 ⇒ 若预览仍只看 title+aliases，用户会看到
    //   「预览一张都没有、生成却出来了」这种自相矛盾的界面。
    //   已生成过 ⇒ 读库里那份；还没生成过 ⇒ 回落 title+aliases（预览比生成先跑的常见情形），
    //   此时界面会标注「还没跑过 AI 扩词」。
    let kws = stored_keywords(db, topic_id, &t.title, &t.aliases);
    candidates_weighted(db, &kws, CAND_INJECT)
}

/// 生成图谱。**这是长任务（模型调用最坏 60s）**，必须挪出 UI 线程：
/// 用 `spawn_blocking` 而不是直接在 async 里阻塞 —— `ureq` 是同步阻塞 IO，
/// 直接在 async 上下文里跑会占死 async 运行时的 worker。
#[tauri::command]
pub async fn topic_generate(topic_id: i64) -> Result<TopicGraph, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = global().ok_or("数据库未初始化")?;
        topic_generate_inner(db, topic_id)
    })
    .await
    .map_err(|e| format!("主题生成任务失败: {e}"))?
}

#[tauri::command]
pub fn topic_member_del(topic_id: i64, knowledge_id: i64) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    topic_member_del_inner(db, topic_id, knowledge_id)
}

/// 手工添加成员。三件可选参数都走闭集归一（非法值降级为 related，不整批失败）。
#[tauri::command]
pub fn topic_member_add(
    topic_id: i64,
    knowledge_id: i64,
    role: Option<String>,
    rel_type: Option<String>,
    reason: Option<String>,
) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    topic_member_add_inner(db, topic_id, knowledge_id, role, rel_type, reason)
}

/// 改概念名 / 别名（第 19 轮 · Q2-A）。
///
/// ⚠ 契约：两个可选参数在前端必须写成 `{ topicId, title, aliases }`
///   （tauri-macros 默认 lowerCamelCase），漏了会被 `tools/audit_invoke_keys.py` 抓到。
#[tauri::command]
pub fn topic_update(
    topic_id: i64,
    title: Option<String>,
    aliases: Option<String>,
) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    topic_update_inner(db, topic_id, title, aliases)
}

#[tauri::command]
pub fn topic_delete(topic_id: i64) -> Result<(), String> {
    let db = global().ok_or("数据库未初始化")?;
    topic_delete_inner(db, topic_id)
}

// ─────────────────────────────────────────────────────────────
// 单测：重点覆盖「脏数据不许毁掉整张图」与「重跑幂等」
// ─────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_card(db: &Db, title: &str, summary: &str) -> i64 {
        let conn = db.conn.lock();
        let code = format!("T{:04x}", conn.query_row("SELECT COUNT(*) FROM knowledge", [], |r| r.get::<_, i64>(0)).unwrap() + 1);
        conn.execute(
            "INSERT INTO path(path_no, path_key) VALUES (?1, ?2)",
            params![format!("{:04x}", conn.query_row("SELECT COUNT(*) FROM path", [], |r| r.get::<_, i64>(0)).unwrap() + 1), code],
        )
        .unwrap();
        let pid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO knowledge(code, path_id, title, summary, body_md, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4, 1700000000000, 1700000000000)",
            params![code, pid, title, summary],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn cands_of(ids: &[i64]) -> Vec<Candidate> {
        ids.iter()
            .enumerate()
            .map(|(i, id)| Candidate {
                ref_no: i as i64 + 1,
                knowledge_id: *id,
                code: format!("c{id}"),
                title: format!("卡{id}"),
                excerpt: String::new(),
                score: 1.0,
                via: "like".into(),
            })
            .collect()
    }

    /// LIKE 主路：**2 个字的中文关键词必须能搜到**（FTS trigram 在这是恒 0 的）。
    #[test]
    fn candidates_find_two_char_chinese_keyword() {
        let db = crate::db::open_in_memory().expect("内存库");
        let a = seed_card(&db, "记忆卡片需要定期复习", "间隔重复是记忆巩固的核心机制");
        let _b = seed_card(&db, "完全不相关的主题", "晶体学对称性约束");
        let kws = keywords_weighted("记忆", "");
        let cs = candidates_weighted(&db, &kws, CAND_POOL).expect("搜寻");
        assert_eq!(cs.len(), 1, "2 字关键词应命中 1 张，实际 {cs:?}");
        assert_eq!(cs[0].knowledge_id, a);
        assert_eq!(cs[0].ref_no, 1, "首条必须是 1 号（prompt 锚点）");
    }

    /// 编号连续性：ref_no 必须恰好是 1..=N，否则 AI 回的 ref 会错位。
    #[test]
    fn candidates_ref_numbering_is_dense_and_ordered() {
        let db = crate::db::open_in_memory().expect("内存库");
        for i in 0..5 {
            seed_card(&db, &format!("记忆主题 {i}"), "记忆");
        }
        let kws = keywords_weighted("记忆", "");
        let cs = candidates_weighted(&db, &kws, CAND_POOL).expect("搜寻");
        assert_eq!(cs.len(), 5);
        for (i, c) in cs.iter().enumerate() {
            assert_eq!(c.ref_no, i as i64 + 1, "编号必须连续: {cs:?}");
        }
    }

    /// 脏数据容错：越界/重复/非法 rel/非法 role 都必须**计数**而不是整批失败。
    #[test]
    fn resolve_plan_counts_bad_entries_instead_of_failing() {
        let cs = cands_of(&[10, 20, 30]);
        let plan = kmp_judge::TopicPlan {
            nodes: vec![
                // 正常
                kmp_judge::TopicNode { ref_no: 1, role: "core".into(), rel: "prerequisite".into(), reason: "r".into() },
                // 越界
                kmp_judge::TopicNode { ref_no: 9, role: "core".into(), rel: "related".into(), reason: "".into() },
                // 非法 rel / 非法 role ⇒ 双降级
                kmp_judge::TopicNode { ref_no: 2, role: "bogus".into(), rel: "sudo".into(), reason: "".into() },
                // 与第 1 条重复
                kmp_judge::TopicNode { ref_no: 1, role: "support".into(), rel: "link".into(), reason: "".into() },
                // 越界（0）
                kmp_judge::TopicNode { ref_no: 0, role: "core".into(), rel: "related".into(), reason: "".into() },
            ],
            ..Default::default()
        };
        let rep = resolve_plan(&plan, &cs);
        assert_eq!(rep.members.len(), 2, "只应留 2 条有效成员");
        assert_eq!(rep.members[0].knowledge_id, 10);
        assert_eq!(rep.members[0].rel_type, "prerequisite");
        assert_eq!(rep.members[1].knowledge_id, 20);
        assert_eq!(rep.members[1].rel_type, "related", "非法 rel 应降级");
        assert_eq!(rep.dropped_out_of_range, 2);
        assert_eq!(rep.dropped_duplicate, 1);
        assert_eq!(rep.downgraded_rel, 1);
        assert_eq!(rep.downgraded_role, 1);
    }

    /// 坏 JSON / 缺 topic 字段 ⇒ status='failed' 且**返回 Err**（不静默）。
    #[test]
    fn apply_plan_marks_failed_on_missing_topic_block() {
        let db = crate::db::open_in_memory().expect("内存库");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");
        let e = apply_plan_inner(&db, id, "这里完全没有结构化块，只有一段普通文本。", "fake-model")
            .expect_err("应返回 Err");
        assert!(e.contains("没有返回规定的结构化块"), "实际: {e}");
        let g = topic_get_inner(&db, id).expect("取主题");
        assert_eq!(g.topic.status, "failed");
        assert!(g.members.is_empty());
    }

    /// 端到端（假模型响应）：ref → 真实 knowledge_id → 落库 → 可读出。
    #[test]
    fn apply_plan_resolves_ref_to_real_card() {
        let db = crate::db::open_in_memory().expect("内存库");
        let a = seed_card(&db, "记忆卡片需要定期复习", "间隔重复");
        let b = seed_card(&db, "记忆的遗忘曲线", "艾宾浩斯");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");
        let raw = format!(
            "讲解正文…\n{} {{\"topic\":{{\"title\":\"记忆\",\"definition\":\"关于记忆\",\
             \"nodes\":[{{\"ref\":2,\"role\":\"core\",\"rel\":\"prerequisite\",\"reason\":\"它是前提\"}},\
             {{\"ref\":1,\"role\":\"support\",\"rel\":\"related\",\"reason\":\"支撑\"}}],\
             \"missing\":[\"缺少遗忘机制\"],\"next\":[\"先读 2 号\"]}}}}",
            kmp_judge::KMP_SUGGEST_MARKER
        );
        let g = apply_plan_inner(&db, id, &raw, "fake-model").expect("应成功");
        assert_eq!(g.topic.status, "ready");
        assert_eq!(g.members.len(), 2);
        let ids: Vec<i64> = g.members.iter().map(|m| m.knowledge_id).collect();
        assert!(ids.contains(&a) && ids.contains(&b), "应解析到真实卡 id: {ids:?}");
        // ref=2 → 候选第 2 条；候选按 score/id 排序，这里断言「第一条被引用的是 ref=2 对应的卡」
        assert_eq!(g.topic.member_count, 2);
        assert_eq!(g.missing, vec!["缺少遗忘机制".to_string()]);
        assert_eq!(g.next, vec!["先读 2 号".to_string()]);
    }

    /// **只有 JSON、没有正文也必须成图**（2026-09-23 实测事故的回归锚点）。
    ///
    /// 事故经过：本测试原来的写法就是纯 JSON，被 `parse_ai_suggestions` 的
    /// `clean.is_empty()` 判成「异常形态」⇒ 报「模型没有返回规定的结构化块」。
    /// 修法是换解析口径（`kmp_judge::parse_topic_plan`），**不是**改断言迁就。
    #[test]
    fn apply_plan_accepts_marker_only_without_prose() {
        let db = crate::db::open_in_memory().expect("内存库");
        let a = seed_card(&db, "记忆卡片需要定期复习", "间隔重复");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");
        let raw = format!(
            "{} {{\"topic\":{{\"nodes\":[{{\"ref\":1,\"role\":\"core\",\"rel\":\"link\",\"reason\":\"\"}}]}}}}",
            kmp_judge::KMP_SUGGEST_MARKER
        );
        let g = apply_plan_inner(&db, id, &raw, "fake-model").expect("无正文也必须成图");
        assert_eq!(g.topic.status, "ready");
        assert_eq!(g.members.len(), 1);
        assert_eq!(g.members[0].knowledge_id, a);
        assert_eq!(g.members[0].rel_type, "link");
    }

    /// 完全无法解析时：status='failed' + 返回 Err，**且原始响应写进日志**（不静默）。
    #[test]
    fn apply_plan_logs_raw_when_unparseable() {
        let db = crate::db::open_in_memory().expect("内存库");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");
        // 没有 topic 字段的合法 JSON：不能当成主题
        let raw = format!("{} {{\"index\":[1],\"quote\":\"x\"}}", kmp_judge::KMP_SUGGEST_MARKER);
        let e = apply_plan_inner(&db, id, &raw, "fake-model").expect_err("应 Err");
        assert!(e.contains("没有返回规定的结构化块"), "实际: {e}");
        assert_eq!(topic_get_inner(&db, id).expect("取").topic.status, "failed");
    }

    /// 重跑幂等：**只删 origin='ai'，保留 origin='manual'**。
    #[test]
    fn rerun_keeps_manual_members() {
        let db = crate::db::open_in_memory().expect("内存库");
        let _a = seed_card(&db, "记忆卡片需要定期复习", "间隔重复");
        let manual = seed_card(&db, "我手工加的卡", "手工");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");
        // 手工加一张
        {
            let conn = db.conn.lock();
            conn.execute(
                "INSERT INTO graph_topic_member(topic_id,knowledge_id,role,rel_type,reason,weight,origin,created_at)
                 VALUES (?1,?2,'edge','related','人工','1.0','manual',1)",
                params![id, manual],
            )
            .unwrap();
        }
        let raw = format!(
            "{} {{\"topic\":{{\"nodes\":[{{\"ref\":1,\"role\":\"core\",\"rel\":\"related\",\"reason\":\"ai\"}}]}}}}",
            kmp_judge::KMP_SUGGEST_MARKER
        );
        let _ = apply_plan_inner(&db, id, &raw, "fake-model").expect("首轮");
        let _ = apply_plan_inner(&db, id, &raw, "fake-model").expect("重跑");
        let g = topic_get_inner(&db, id).expect("取主题");
        assert_eq!(g.topic.manual_count, 1, "手工成员必须被保留");
        assert_eq!(g.topic.ai_count, 1, "AI 成员重跑后仍应是 1 条（不累积）");
        assert_eq!(g.topic.member_count, 2);
    }

    /// **手工添加的成员必须在重跑后存活** —— 这是 `origin='manual'` 存在的全部意义。
    ///
    /// 注意这条测试此前**没法写**（没有 add 入口，只能直接 SQL 插行）。
    /// 现在它同时覆盖两件事：命令可用 + 保留语义生效。
    #[test]
    fn manual_member_added_via_command_survives_rerun() {
        let db = crate::db::open_in_memory().expect("内存库");
        let _ai = seed_card(&db, "记忆卡片需要定期复习", "间隔重复");
        let manual = seed_card(&db, "我自己想加的卡", "人工挑的");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");

        topic_member_add_inner(&db, id, manual, None, None, Some("我觉得该放进来".into()))
            .expect("手工添加");
        let g = topic_get_inner(&db, id).expect("取主题");
        assert_eq!(g.topic.member_count, 1);
        assert_eq!(g.topic.manual_count, 1, "应记为 manual");
        assert_eq!(g.members[0].knowledge_id, manual);
        assert_eq!(g.members[0].rel_type, "related", "未指定 rel 应归一为 related");
        assert_eq!(g.members[0].reason, "我觉得该放进来");

        // 重跑：AI 会挑走 seed 的那张（它含「记忆」），手工那张必须留着
        let raw = format!(
            "{} {{\"topic\":{{\"nodes\":[{{\"ref\":1,\"role\":\"core\",\"rel\":\"related\",\"reason\":\"\"}}]}}}}",
            kmp_judge::KMP_SUGGEST_MARKER
        );
        let _ = apply_plan_inner(&db, id, &raw, "fake-model").expect("重跑");
        let g2 = topic_get_inner(&db, id).expect("取主题");
        assert_eq!(g2.topic.manual_count, 1, "手工成员必须存活");
        assert!(
            g2.members.iter().any(|m| m.knowledge_id == manual),
            "手工添加的那张卡应仍在成员里: {g2:?}"
        );
    }

    /// `ON CONFLICT` 要把 AI 成员**升级**为 manual，而不是报错。
    #[test]
    fn manual_add_upgrades_existing_ai_member() {
        let db = crate::db::open_in_memory().expect("内存库");
        let a = seed_card(&db, "记忆卡片需要定期复习", "间隔重复");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");
        let raw = format!(
            "{} {{\"topic\":{{\"nodes\":[{{\"ref\":1,\"role\":\"core\",\"rel\":\"link\",\"reason\":\"\"}}]}}}}",
            kmp_judge::KMP_SUGGEST_MARKER
        );
        let _ = apply_plan_inner(&db, id, &raw, "fake-model").expect("首轮");
        let g = topic_get_inner(&db, id).expect("取");
        assert_eq!(g.topic.member_count, 1);
        assert_eq!(g.topic.manual_count, 0);

        // 同一张卡手工再加一次 ⇒ 升级为 manual，成员数不变（不能变成 2 条）
        topic_member_add_inner(&db, id, a, Some("support".into()), Some("support".into()), None)
            .expect("手工添加");
        let g2 = topic_get_inner(&db, id).expect("取");
        assert_eq!(g2.topic.member_count, 1, "同一卡不能变成两条成员");
        assert_eq!(g2.topic.manual_count, 1, "应升级为 manual");
        assert_eq!(g2.members[0].role, "support");

        // 重跑后仍在（manual 受保护）
        let _ = apply_plan_inner(&db, id, &raw, "fake-model").expect("重跑");
        let g3 = topic_get_inner(&db, id).expect("取");
        assert_eq!(g3.topic.manual_count, 1);
        assert_eq!(g3.topic.member_count, 1);
    }

    /// 非法参数不许炸：主题不存在 / 卡片不存在 / role 与 rel 非法。
    #[test]
    fn manual_add_rejects_bad_targets_and_normalizes_closed_sets() {
        let db = crate::db::open_in_memory().expect("内存库");
        let a = seed_card(&db, "记忆卡片需要定期复习", "间隔重复");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");

        assert!(topic_member_add_inner(&db, 999, a, None, None, None).is_err(), "主题不存在应 Err");
        assert!(topic_member_add_inner(&db, id, 999999, None, None, None).is_err(), "卡片不存在应 Err");

        topic_member_add_inner(&db, id, a, Some("bogus".into()), Some("sudo".into()), None)
            .expect("非法值应降级而不是失败");
        let g = topic_get_inner(&db, id).expect("取");
        assert_eq!(g.members[0].role, "related");
        assert_eq!(g.members[0].rel_type, "related");
    }

    /// topic_create 的参数校验与 code 前缀。
    #[test]
    fn topic_create_rejects_empty_and_uses_T_prefix() {
        let db = crate::db::open_in_memory().expect("内存库");
        assert!(topic_create_inner(&db, "   ", "").is_err());
        assert!(topic_create_inner(&db, &"长".repeat(41), "").is_err());
        let id = topic_create_inner(&db, "记忆", "记忆库,间隔重复").expect("建主题");
        let t = topic_row(&db, id).expect("读主题");
        assert!(t.code.starts_with('T'), "code 应以 T 前缀: {}", t.code);
        assert_eq!(t.status, "draft");
        assert_eq!(keywords("记忆", "记忆库,间隔重复"), vec!["记忆", "记忆库", "间隔重复"]);
    }

    /// 分层权重与本地切分：概念名必须权重最高，虚词必须被切掉。
    #[test]
    fn keyword_layers_carry_weights_and_split_drops_stopwords() {
        let kws = keywords_weighted("材料科学与基础", "材料,晶体学");
        assert_eq!(kws[0].text, "材料科学与基础", "概念名必须排第一");
        assert_eq!(kws[0].weight, W_TITLE, "概念名权重必须是最高档");
        assert_eq!(kws[0].kind, "title");
        assert!(kws.iter().any(|k| k.text == "材料" && k.kind == "alias"), "别名应带 alias 标记: {kws:?}");
        assert!(kws.iter().filter(|k| k.text == "材料科学与基础").count() == 1, "概念名不许再来一份低权重的");

        let sp = split_keywords("材料科学与基础");
        assert!(sp.contains(&"材料科学".to_string()), "应切出「材料科学」: {sp:?}");
        assert!(sp.contains(&"基础".to_string()), "应切出「基础」: {sp:?}");
        assert!(!sp.iter().any(|s| s.contains('与')), "虚词必须被切掉: {sp:?}");
        assert_eq!(split_keywords("知识的边界"), vec!["知识".to_string(), "边界".to_string()]);
        // 极端输入：全虚词 / 空串 ⇒ 空表，不 panic、不产出空串
        assert!(split_keywords("与和的").is_empty());
        assert!(split_keywords("   ").is_empty());
        // ⚠ 「学」「论」是实词不是分隔符 —— 当成分隔符会把「材料科学」拆碎
        assert!(split_keywords("材料科学").contains(&"材料科学".to_string()));
    }

    /// 模型给的关键词要过本地勾选框，且**丢弃必须计数**。
    #[test]
    fn filter_ai_keywords_drops_generic_oversized_and_dupes() {
        let raw: Vec<String> = vec![
            "材料科学".into(),
            "基础".into(),              // 整词泛词 ⇒ 丢
            "理论".into(),              // 整词泛词 ⇒ 丢
            "材料科学与基础".into(),     // 等于主题名 ⇒ 丢
            "材料科学".into(),           // 重复 ⇒ 丢
            "  ".into(),                 // 空 ⇒ 丢
            "x".into(),                  // 1 字 ⇒ 丢
            "超长".repeat(20),           // 40 字 ⇒ 丢
            "晶体结构".into(),
        ];
        let (kept, dropped) = filter_ai_keywords(&raw, "材料科学与基础");
        assert_eq!(kept, vec!["材料科学".to_string(), "晶体结构".to_string()]);
        assert_eq!(dropped, 7, "丢弃数不对（丢弃必须可核对）");
        // 含泛词的**长词**不许被误杀（只丢整词相等）
        let (k2, _) = filter_ai_keywords(&["材料科学基础".to_string()], "");
        assert_eq!(k2, vec!["材料科学基础".to_string()], "含「基础」的长词不该被误杀");
    }

    /// ★ **本轮故障的回归锚点**（§N.17.2）：同权混合会让精确卡被泛词挤出候选池；
    ///   乘上分层权重后必须全部回来。
    ///
    /// 夹具刻意选 **2 个字的词**（「记忆」「复习」）—— 这样 **FTS 那条路不参与**
    /// （`char_len < FTS_MIN_CHARS(3)` 直接 continue），判据只剩 LIKE 的档位分，
    /// 结果**完全确定**，不依赖 bm25 的排名细节。
    ///
    /// ⚠ 第一版夹具用的是「材料科学」（4 字）+「基础」（2 字），跑出来是 **FAILED**：
    ///   4 字的精确词会额外吃到 FTS 的 2.5 加成（`merge` 是**分数相加**：
    ///   2.0 + 2.5 = 4.5），而 2 字的泛词连 FTS 的门口都进不去 ——
    ///   于是「同权时精确卡被挤掉」这个**前提在夹具里根本不复现**，断言必然误报。
    ///   教训：**合成夹具里证不出的机理，不要写成断言**；要么把夹具收干净（本条），
    ///   要么把证据放到真实库上（`_sim_rank_check.py`：朴素 6/29 vs 加权 29/29）。
    #[test]
    fn weighted_candidates_keep_precise_cards_ahead_of_generic_ones() {
        let db = crate::db::open_in_memory().expect("内存库");
        // 泛卡：只含「复习」，**id 更小**（先入库 —— 这是真实库里的分布）
        let mut generic = Vec::new();
        for i in 0..20 {
            generic.push(seed_card(&db, &format!("泛卡{i}"), "复习的方法"));
        }
        // 精确卡：只含「记忆」，id 更大
        let mut precise = Vec::new();
        for i in 0..3 {
            precise.push(seed_card(&db, &format!("精卡{i}"), "记忆的机制"));
        }
        assert!(generic.iter().max() < precise.iter().min(), "前提：泛卡 id 必须更小");

        // 同权：两词都只到「摘要命中」档 = 2.0 ⇒ 同分 ⇒ 排序退化成 id 升序
        // ⇒ 只有 5 个位子的小池子被 20 张泛卡占满。
        let same = vec![
            Keyword { text: "记忆".into(), weight: 1.0, kind: "title" },
            Keyword { text: "复习".into(), weight: 1.0, kind: "ai" },
        ];
        let c_same = candidates_weighted(&db, &same, 5).expect("搜寻");
        let n_same = c_same
            .iter()
            .filter(|c| precise.contains(&c.knowledge_id))
            .count();
        assert!(
            n_same < 3,
            "同权时精确卡应被泛词挤掉（这正是要修的 bug 的机理），实际进了 {n_same} 张"
        );

        // 分层权重：精确词按「标题/别名」档，切分出来的泛词按最低档。
        let layered = vec![
            Keyword { text: "记忆".into(), weight: W_TITLE, kind: "title" },
            Keyword { text: "复习".into(), weight: W_SPLIT, kind: "split" },
        ];
        let c_lay = candidates_weighted(&db, &layered, 5).expect("搜寻");
        let n_lay = c_lay
            .iter()
            .filter(|c| precise.contains(&c.knowledge_id))
            .count();
        assert_eq!(n_lay, 3, "分层权重后 3 张精确卡必须全部进池: {c_lay:?}");
        assert!(
            precise.contains(&c_lay[0].knowledge_id),
            "第 1 名必须是精确卡（ref_no=1 是 AI 的主锚点）"
        );
        assert!(n_lay > n_same, "加权必须严格改善精确召回（{n_same} -> {n_lay}）");
        // 编号仍须连续（AI 只许回序号）
        for (i, c) in c_lay.iter().enumerate() {
            assert_eq!(c.ref_no, i as i64 + 1);
        }
    }

    /// 权重必须**真的乘进分数**，不是装饰性字段。
    ///
    /// 与上一条互补：上一条测**排序结果**（依赖同分与夹具分布），
    /// 这一条只测**分数本身** —— 同一个词、同一个库、同一路（LIKE），只改权重，
    /// 分数必须严格按比例走。不依赖任何同分/bm25/夹具细节，因此最不容易假绿。
    #[test]
    fn keyword_weight_directly_scales_the_score() {
        let db = crate::db::open_in_memory().expect("内存库");
        seed_card(&db, "精卡", "记忆的机制");
        let one = |w: f64| {
            let kws = vec![Keyword { text: "记忆".into(), weight: w, kind: "title" }];
            candidates_weighted(&db, &kws, 5).expect("搜寻")
        };
        let a = one(1.0);
        let b = one(3.0);
        assert_eq!(a.len(), 1, "只种了 1 张卡");
        assert_eq!(b.len(), 1);
        assert!(a[0].score > 0.0, "基准分必须是正的，否则比例断言没有意义");
        assert!(
            (b[0].score - a[0].score * 3.0).abs() < 1e-9,
            "权重没乘进分数：w=1.0 得 {}，w=3.0 得 {}",
            a[0].score,
            b[0].score
        );
    }

    /// Q2-A：改别名/概念名**不清成员**，且**清空 keywords** 让下次生成重算。
    #[test]
    fn topic_update_changes_names_without_touching_members() {
        let db = crate::db::open_in_memory().expect("内存库");
        let a = seed_card(&db, "记忆卡片需要定期复习", "间隔重复");
        let id = topic_create_inner(&db, "记忆", "").expect("建主题");
        topic_member_add_inner(&db, id, a, None, None, None).expect("加成员");
        // 造出「已有关键词」的状态
        let kws = vec![Keyword { text: "记忆".into(), weight: W_TITLE, kind: "title" }];
        set_topic_keywords_inner(&db, id, &kws, "ai").expect("写关键词");
        assert!(!topic_row(&db, id).expect("读").keywords.is_empty());

        topic_update_inner(&db, id, None, Some("间隔重复,遗忘曲线".into())).expect("改别名");
        let t = topic_row(&db, id).expect("读");
        assert_eq!(t.title, "记忆", "没传 title 就不该改 title");
        assert_eq!(t.aliases, "间隔重复,遗忘曲线");
        assert_eq!(t.member_count, 1, "改别名不得清成员");
        assert_eq!(t.ai_count + t.manual_count, 1, "成员的 origin 也不该被动");
        assert!(t.keywords.is_empty(), "改完后必须清空 keywords（否则预览会用旧词）");

        topic_update_inner(&db, id, Some("  记忆机制  ".into()), None).expect("改概念名");
        let t2 = topic_row(&db, id).expect("读");
        assert_eq!(t2.title, "记忆机制", "title 应被 trim");
        assert_eq!(t2.aliases, "间隔重复,遗忘曲线", "没传 aliases 就不该改 aliases");

        // 非法输入与不存在
        assert!(topic_update_inner(&db, id, Some("   ".into()), None).is_err(), "空名应 Err");
        assert!(topic_update_inner(&db, id, Some("长".repeat(41)), None).is_err(), "超长应 Err");
        assert!(topic_update_inner(&db, 999, Some("x".into()), None).is_err(), "主题不存在应 Err");
        // 无变化 ⇒ Ok 且不清关键词（空提交不该把预览缓存打掉）
        set_topic_keywords_inner(&db, id, &kws, "ai").expect("写关键词");
        topic_update_inner(&db, id, None, Some("间隔重复,遗忘曲线".into())).expect("无变化");
        assert!(!topic_row(&db, id).expect("读").keywords.is_empty(), "无变化时不该清关键词");
    }

    /// 关键词的落库/读回/回落：**单测直接调 `apply_plan_inner` 时必须与改动前等价**。
    #[test]
    fn stored_keywords_roundtrip_then_fall_back_to_title_and_aliases() {
        let db = crate::db::open_in_memory().expect("内存库");
        let id = topic_create_inner(&db, "记忆", "记忆库").expect("建主题");

        // 没写过 ⇒ 回落到概念名 + 别名
        let fb = stored_keywords(&db, id, "记忆", "记忆库");
        assert_eq!(fb[0].text, "记忆");
        assert_eq!(fb[0].weight, W_TITLE);
        assert!(fb.iter().any(|k| k.text == "记忆库"));

        // 写入后能读回，权重原样往返
        let kws = vec![
            Keyword { text: "记忆".into(), weight: W_TITLE, kind: "title" },
            Keyword { text: "间隔重复".into(), weight: W_AI, kind: "ai" },
        ];
        set_topic_keywords_inner(&db, id, &kws, "ai").expect("写关键词");
        let back = stored_keywords(&db, id, "记忆", "记忆库");
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].text, "间隔重复");
        assert!((back[1].weight - W_AI).abs() < 1e-9, "权重必须原样往返: {back:?}");
        // 落库的是 JSON，UI 要能看出「这轮是 AI 扩词」
        let raw = topic_row(&db, id).expect("读").keywords;
        assert!(raw.contains("\"source\":\"ai\""), "keywords JSON 必须带 source: {raw}");

        // 坏 JSON ⇒ 回落而不是 panic
        {
            let conn = db.conn.lock();
            conn.execute("UPDATE graph_topic SET keywords='{坏' WHERE id=?1", params![id]).unwrap();
        }
        assert_eq!(stored_keywords(&db, id, "记忆", "").len(), 1);
    }
}
