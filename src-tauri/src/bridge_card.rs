//! 桥卡（bridge card）—— 指令一百零九 · 2026-11-12 · master m08519 / m08666。
//!
//! ── 它是什么 ────────────────────────────────────────────────────────────
//! 用户在图谱里打开「相似连线」，看到两张单关键词卡之间有一根极细的线。
//! 点那根线会问「是否探寻 A 与 B 之间的联系？」。点确定 ⇒ 让模型写一张新卡片，
//! 内容是这两个关键词之间怎么联系、**并给出一个具体例子**。
//!
//! ⇒ 这张卡和「单关键词卡」「多关键词卡」「学科卡」都不是一回事：
//!   它讲的是**两个概念之间的关系**，不是某一个概念本身。
//!   所以另立 `origin = "bridge"`，并在库里单独占一个 path（`path_key = "bridge"`）。
//!
//! ── 为什么它在图谱上不画点（master m08666 第 3 条原话）───────────────
//! 「桥卡就是图谱上的一种连线，已经有的桥卡点击那条连线就可以显示」
//! ⇒ 图上一旦有了这张桥卡，A 与 B 之间就画一根**实线**（比相似线略粗、默认显示），
//!   点这根线直接打开那张卡。**不再多画一个点。**
//!   极端情况：A 或 B 后来被删了 ⇒ 线画不出来（找不到端点），
//!   那就让桥卡**退化成普通节点**显示，保证卡片不会凭空消失。
//!
//! ── 幂等 ────────────────────────────────────────────────────────────────
//! 同一对关键词在同一学科下只可能有一张桥卡。第二次点同一根线时，
//! `find_existing` 会命中已有那张，直接返回它的 id（前端据此打开卡片），
//! 不会再消耗一次 token、也不会写出第二张。
//!
//! ── 模型 ────────────────────────────────────────────────────────────────
//! 走 `openai_complete` / `ollama_complete`（与 `graph_topic.rs::call_model` 同一套路），
//! **不走** `openai_judge_with_prompt` —— 后者会把响应解析成 `GeneratedVerdict`，
//! 一段说明文字必然解析失败并被判成错误、触发无意义的重试。

/// frontmatter 里的 `origin` 值，也是卡片区「桥卡」筛选片的判据。
pub const BRIDGE_ORIGIN: &str = "bridge";

/// 桥卡在 `path` 表里的键。与 `capture:lasso` / `capture:term` / `subject` 平级，
/// 但**不参与** `capture:` 前缀的统计口径。
pub const BRIDGE_PATH_KEY: &str = "bridge";

/// 桥卡在 `graph_edge` 里那行的 `rel_type`。
///
/// ★ 2026-11-12 第二次修（master m09985）。为什么要落这一行：
///   一张桥卡由**两个词**生成，而同一个词在库里可能有两张卡
///   （实测同词 5 组：离子键 / 共价键 / 金属间化合物 / 提示词 / DeepSeek）。
///   上一版只靠关键词反推端点，于是「一张桥卡」被画成 2~4 根线，
///   用户看到「全都变成实线」「点哪根都打开同一张卡」。
///   ⇒ 生成时就把「这张桥卡连的是**哪两张卡**」记进 `graph_edge`
///     （`weight` 存桥卡 id），读图时以它为准，一张桥卡永远只有一根线。
pub const BRIDGE_REL_TYPE: &str = "bridge";

use crate::db::Db;
use rusqlite::params;

/// 生成桥卡时要求模型写多少字（master m08920 第 1 条拍板：A = 400~700 字）。
const MIN_CHARS: usize = 400;
const MAX_CHARS: usize = 700;

/// 一张桥卡的端点信息（从库里读出来的，不信任前端传进来的标题）。
#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    pub id: i64,
    pub title: String,
    pub keyword: String,
    pub domain: String,
}

/// 读一张卡当端点用。要求：存在、有关键词。
fn load_endpoint(db: &Db, id: i64) -> Result<Endpoint, String> {
    let conn = db.conn.lock();
    let row: Option<(i64, String, String, String)> = conn
        .query_row(
            "SELECT k.id, COALESCE(k.title,''), COALESCE(k.keywords,''), COALESCE(k.domains,'')
             FROM knowledge k WHERE k.id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();
    let (kid, title, kw_raw, dom_raw) = row.ok_or_else(|| format!("找不到这张卡：id={id}"))?;

    let mut kws: Vec<String> = if kw_raw.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str::<Vec<String>>(&kw_raw).unwrap_or_default()
    };
    kws.retain(|k| !k.trim().is_empty());
    // 单关键词卡才是一根线的端点；多关键词卡/学科卡不参与（与相似线的口径一致）。
    let keyword = kws
        .first()
        .map(|k| k.trim().to_string())
        .ok_or_else(|| format!("「{title}」没有关键词，不能作为桥卡的端点"))?;

    let mut doms: Vec<String> = if dom_raw.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str::<Vec<String>>(&dom_raw).unwrap_or_default()
    };
    doms.retain(|d| kmp_judge::domains::is_valid_domain(d));
    doms.sort();
    let domain = doms.first().cloned().unwrap_or_default();

    Ok(Endpoint {
        id: kid,
        title,
        keyword,
        domain,
    })
}

/// `A 与 B 的联系` —— 桥卡的标题公式（全仓只此一处，避免两处写法不一致）。
pub fn bridge_title(kw_a: &str, kw_b: &str) -> String {
    format!("{} 与 {} 的联系", kw_a.trim(), kw_b.trim())
}

/// 把「这张桥卡连的是哪两张卡」记进 `graph_edge`。
///
/// 一张桥卡只有一根线 ⇒ 先删掉这张桥卡名下的旧记录，再写一条新的。
/// 为什么允许"改"：同一对词第二次从**另一张**同词卡点进来时，用户想看的显然
/// 是他刚点的那两张卡 —— 把线挪过去，而不是再多画一根。
///
/// 失败只记日志：线画不出来只是"少一根线"，不该让整张桥卡报废。
fn record_endpoint(db: &Db, bridge_id: i64, a_id: i64, b_id: i64) {
    let conn = db.conn.lock();
    if let Err(e) = conn.execute(
        "DELETE FROM graph_edge WHERE rel_type = ?1 AND weight = ?2",
        params![BRIDGE_REL_TYPE, bridge_id as f64],
    ) {
        crate::log(&format!(
            "[BRIDGE] 旧端点记录清理失败 桥卡={bridge_id} err={e}"
        ));
    }
    if let Err(e) = conn.execute(
        "INSERT OR REPLACE INTO graph_edge
           (src_id, dst_id, rel_type, weight, origin, status)
         VALUES (?1, ?2, ?3, ?4, ?5, 'confirmed')",
        params![a_id, b_id, BRIDGE_REL_TYPE, bridge_id as f64, BRIDGE_ORIGIN],
    ) {
        crate::log(&format!(
            "[BRIDGE] 端点记录写入失败 桥卡={bridge_id} a={a_id} b={b_id} err={e}"
        ));
    }
}

/// 找已经存在的桥卡。
///
/// 判据（三者同时满足才算同一张）：`path_key='bridge'`、关键词恰好是这两个词
/// （顺序无关）、同一学科。**不看标题** —— 标题是人可能改的东西，
/// 用它做幂等判据会在改了标题之后重复生成。
pub fn find_existing(db: &Db, kw_a: &str, kw_b: &str, domain: &str) -> Option<i64> {
    let conn = db.conn.lock();
    let mut st = conn
        .prepare(
            "SELECT k.id, COALESCE(k.keywords,''), COALESCE(k.domains,'')
             FROM knowledge k JOIN path p ON p.id = k.path_id
             WHERE p.path_key = ?1 ORDER BY k.id",
        )
        .ok()?;
    let rows = st
        .query_map(params![BRIDGE_PATH_KEY], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .ok()?;
    let (want_a, want_b) = (kw_a.trim(), kw_b.trim());
    for row in rows.flatten() {
        let (id, kw_raw, dom_raw) = row;
        let mut kws: Vec<String> = if kw_raw.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<String>>(&kw_raw).unwrap_or_default()
        };
        kws.retain(|k| !k.trim().is_empty());
        if kws.len() != 2 {
            continue;
        }
        let (k1, k2) = (kws[0].trim(), kws[1].trim());
        let same_pair =
            (k1 == want_a && k2 == want_b) || (k1 == want_b && k2 == want_a);
        if !same_pair {
            continue;
        }
        if !domain.trim().is_empty() {
            let mut doms: Vec<String> = if dom_raw.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str::<Vec<String>>(&dom_raw).unwrap_or_default()
            };
            doms.retain(|d| kmp_judge::domains::is_valid_domain(d));
            doms.sort();
            if doms.first().map(|d| d.as_str()) != Some(domain.trim()) {
                continue;
            }
        }
        return Some(id);
    }
    None
}

/// 给模型的要求（**照着 master 的话写，不许自己加要求**）：
/// m08519「内容是将两个关键词联系起来（里面要举实例）」+ m08920「A = 400~700 字三段式」。
fn prompt_for(a: &Endpoint, b: &Endpoint) -> String {
    format!(
        "写一篇说明，讲清楚「{ka}」和「{kb}」这两个概念之间是什么关系。\n\
         要求：\n\
         1. 分三段，段与段之间空一行。\n\
         2. 第一段：分别用一句话说清这两个概念各自是什么。\n\
         3. 第二段：说明它们之间怎么联系起来（谁影响谁、谁以谁为前提、或者它们描述的是同一件事的两个侧面）。\n\
         4. 第三段：举一个具体例子。例子要能落到真实场景，不要只说「例如某个过程」这种空话。\n\
         5. 全部是连续叙述的文字，不要标题、编号、分点、表格、加粗。\n\
         6. 一共 {MIN_CHARS} 到 {MAX_CHARS} 字。\n\
         7. 不要提「这两个概念」「本文」「综上所述」这类话，直接讲内容。",
        ka = a.keyword,
        kb = b.keyword,
    )
}

/// 调模型。返回原始文本。
fn call_model(prompt: &str) -> Result<String, String> {
    if kmp_judge::is_api_mode() {
        let cfg = kmp_judge::OpenAICfg::default();
        kmp_judge::openai_complete(prompt, &cfg, None)
    } else {
        let cfg = kmp_judge::OllamaCfg::default();
        kmp_judge::ollama_complete(prompt, &cfg)
    }
}

/// 把模型输出收拾成人能看的正文。
///
/// 只做三件事：去掉 Markdown 标题行（`#` 开头）、去掉 `**` 粗体记号、
/// 把连续空行压成一个空行。**不改写内容、不删句子** —— 少一个字都是编造。
fn clean_body(raw: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut blank = false;
    for line in raw.replace('\r', "").lines() {
        let t = line.trim();
        // 标题行（`# 标题` / `## 标题`）整行丢弃：卡片自己已经有标题了
        if t.starts_with('#') {
            continue;
        }
        let t = t.replace("**", "").replace("__", "");
        let t = t.trim();
        if t.is_empty() {
            if !blank && !out.is_empty() {
                out.push(String::new());
            }
            blank = true;
            continue;
        }
        blank = false;
        out.push(t.to_string());
    }
    while out.last().map(|s| s.is_empty()).unwrap_or(false) {
        out.pop();
    }
    out.join("\n")
}

/// 摘要（卡片列表里那行小字）：取第一段前 60 字。
fn summary_of(body: &str) -> String {
    let first = body
        .split('\n')
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or("");
    let n = first.chars().count();
    if n <= 60 {
        return first.to_string();
    }
    let mut s: String = first.chars().take(59).collect();
    s.push('…');
    s
}

/// 生成（或取回）一张桥卡。返回 `(卡片 id, 是否本次新生成)`。
///
/// 这是给 `bridge_create` 命令用的实现体，单测可直接传内存库。
pub fn ensure_bridge(db: &Db, a_id: i64, b_id: i64) -> Result<(i64, bool), String> {
    if a_id == b_id {
        return Err("两个端点不能是同一张卡".to_string());
    }
    let a = load_endpoint(db, a_id)?;
    let b = load_endpoint(db, b_id)?;
    // 端点顺序固定（关键词字典序），保证「先点 A 后点 B」与「先点 B 后点 A」
    // 得到的是同一张桥卡，而不是两张互为镜像的卡。
    let (a, b) = if a.keyword <= b.keyword {
        (a, b)
    } else {
        (b, a)
    };
    if a.keyword.trim() == b.keyword.trim() {
        return Err("两个词完全相同，没有可探寻的联系".to_string());
    }

    // ① 已经生成过 ⇒ 直接返回，不消耗 token
    if let Some(id) = find_existing(db, &a.keyword, &b.keyword, &a.domain) {
        crate::log(&format!(
            "[BRIDGE] 已存在 kw_a={} kw_b={} 桥卡={} 不重复生成",
            a.keyword, b.keyword, id
        ));
        // ★ master m09985：把线挪到「这次点的那两张卡」上（一张桥卡只一根线）。
        //   上面已经按关键词字典序把 a/b 排好，这里的 a.id / b.id 就是这次点的两端。
        record_endpoint(db, id, a.id, b.id);
        return Ok((id, false));
    }

    // ② 让模型写
    let t0 = std::time::Instant::now();
    let raw = call_model(&prompt_for(&a, &b))?;
    let body = clean_body(&raw);
    if body.chars().count() < 80 {
        // 太短说明模型跑偏了（可能只回了一句"我不知道"）。宁可报错让用户重试，
        // 也不把半成品写进库 —— 卡片一旦落库就要跟着用户走。
        return Err(format!(
            "模型这次只写了 {} 个字，太短了，请再点一次那条线重试",
            body.chars().count()
        ));
    }
    let elapsed = t0.elapsed().as_millis();

    // ③ 落库（先入库，图谱据库实时算线；再投写卡通道落 .md）
    let title = bridge_title(&a.keyword, &b.keyword);
    let mut meta = crate::knowledge::derive_meta(&body, "", &[]);
    meta.title = title.clone();
    meta.summary = summary_of(&body);
    meta.body_md = format!("{}\n", body);
    let kid = crate::knowledge::insert_knowledge(db, BRIDGE_PATH_KEY, None, &meta)
        .map_err(|e| format!("桥卡落库失败: {e}"))?;
    let code = crate::knowledge::get_code(db, kid).unwrap_or_default();
    crate::knowledge::set_keywords(db, kid, &[a.keyword.clone(), b.keyword.clone()])?;
    // ★ master m09985：这张桥卡连的就是刚点的那两张卡，记进 graph_edge。
    record_endpoint(db, kid, a.id, b.id);
    if !a.domain.trim().is_empty() {
        // 学科写失败不该让整张卡报废（关键词与正文已经进去了）
        if let Err(e) = crate::knowledge::set_domains(db, kid, &[a.domain.clone()]) {
            crate::log(&format!("[BRIDGE] 学科写入失败 桥卡={kid} err={e}"));
        }
    }

    // ④ 投递写卡通道 ⇒ 落成 .md，卡片区才看得见（与概念卡同一套口径）
    if let Some(tx) = crate::card_writer::global_tx() {
        let cmd = crate::card_writer::CardCmd {
            verdict: body.clone(),
            evidence_text: title.clone(), // 去重指纹 = 标题（A 与 B 唯一确定一张卡）
            evidence_source: "none".into(),
            ts: chrono::Local::now().timestamp_millis(),
            window_label: None,
            bbox: None,
            answer: Some(body.clone()),
            key_points: Vec::new(),
            source_quote: None,
            code: if code.is_empty() { None } else { Some(code) },
            title: Some(title.clone()),
            relations: Vec::new(),
            screenshot_path: None,
            evidence_quality: None,
            anchor: None,
            text_key: None,
            origin: Some(BRIDGE_ORIGIN.to_string()),
            doc_ref: None,
        };
        if tx.send(cmd).is_err() {
            crate::log(&format!("[BRIDGE] 写卡通道已关闭，桥卡 {kid} 只在库里"));
        }
    } else {
        crate::log(&format!("[BRIDGE] 写卡通道未就绪，桥卡 {kid} 只在库里"));
    }

    crate::log(&format!(
        "[BRIDGE] 已生成 kw_a={} kw_b={} 学科={} 桥卡={} 字数={} 耗时={}ms",
        a.keyword,
        b.keyword,
        a.domain,
        kid,
        body.chars().count(),
        elapsed
    ));
    Ok((kid, true))
}

/// 前端命令：点相似线 → 确认 → 生成桥卡。
///
/// 返回 `{ id, created }`：`created=false` 表示这次是取回了已有的那张。
/// 前端命令：给一个卡片 id，返回它的编号与标题。
///
/// **为什么要专门开一个**：桥卡在图谱上是"一根线"、不是"一个点"，所以前端手里
/// 只有线的 `weight` 里藏的卡片 id，没有 `code`；而打开卡片浮层
/// （`openCardDetailByCode`）必须靠 `code` 才能定位到 .md 文件。
/// 不查这一下，就只能"点了线却没反应"—— 那是假按钮。
///
/// 只读、不改任何东西；找不到卡片时返回 Err（前端把原因写在日志里，不静默吞掉）。
#[tauri::command]
pub fn bridge_card_info(id: i64) -> Result<serde_json::Value, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    let (title, path_key) = {
        let conn = db.conn.lock();
        conn.query_row(
            "SELECT COALESCE(k.title,''), COALESCE(p.path_key,'')
               FROM knowledge k LEFT JOIN path p ON p.id = k.path_id
              WHERE k.id = ?1",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map_err(|e| format!("找不到卡片 #{id}: {e}"))?
    };
    if !path_key.eq_ignore_ascii_case(BRIDGE_PATH_KEY) {
        return Err(format!("卡片 #{id} 不是桥卡（path_key={path_key}）"));
    }
    let code = crate::knowledge::get_code(&db, id)?;
    Ok(serde_json::json!({ "id": id, "code": code, "title": title }))
}

#[tauri::command]
pub fn bridge_create(a_id: i64, b_id: i64) -> Result<serde_json::Value, String> {
    let db = crate::db::global().ok_or("数据库未初始化")?;
    let (id, created) = ensure_bridge(db, a_id, b_id)?;
    Ok(serde_json::json!({ "id": id, "created": created }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::knowledge::{derive_meta, insert_knowledge, set_domains, set_keywords};

    fn seed() -> Db {
        open_in_memory().unwrap()
    }

    fn add_card(db: &Db, keyword: &str, domain: &str) -> i64 {
        let mut meta = derive_meta("这是一张测试卡。", "", &[]);
        meta.title = keyword.to_string();
        meta.summary = "测试".into();
        meta.body_md = "这是一张测试卡。\n".into();
        let kid = insert_knowledge(db, "capture:lasso", None, &meta).unwrap();
        set_keywords(db, kid, &[keyword.to_string()]).unwrap();
        if !domain.is_empty() {
            set_domains(db, kid, &[domain.to_string()]).unwrap();
        }
        kid
    }

    fn add_bridge(db: &Db, kw_a: &str, kw_b: &str, domain: &str) -> i64 {
        let title = bridge_title(kw_a, kw_b);
        let mut meta = derive_meta("第一段。\n\n第二段。\n\n第三段。", "", &[]);
        meta.title = title;
        meta.summary = "测试".into();
        meta.body_md = "第一段。\n\n第二段。\n\n第三段。\n".into();
        let kid = insert_knowledge(db, BRIDGE_PATH_KEY, None, &meta).unwrap();
        set_keywords(db, kid, &[kw_a.to_string(), kw_b.to_string()]).unwrap();
        if !domain.is_empty() {
            set_domains(db, kid, &[domain.to_string()]).unwrap();
        }
        kid
    }

    #[test]
    fn title_uses_both_keywords_verbatim() {
        assert_eq!(bridge_title("滑移系统", "滑移方向"), "滑移系统 与 滑移方向 的联系");
        assert_eq!(bridge_title("  A  ", "B "), "A 与 B 的联系");
    }

    #[test]
    fn find_existing_matches_either_order_in_same_domain() {
        let db = seed();
        let id = add_bridge(&db, "滑移系统", "滑移方向", "053");
        // 正序、倒序都命中同一张
        assert_eq!(find_existing(&db, "滑移系统", "滑移方向", "053"), Some(id));
        assert_eq!(find_existing(&db, "滑移方向", "滑移系统", "053"), Some(id));
        // 别的学科不算同一张
        assert_eq!(find_existing(&db, "滑移系统", "滑移方向", "061"), None);
        // 换一个词就不是
        assert_eq!(find_existing(&db, "滑移系统", "多滑移", "053"), None);
        // 空学科 = 不按学科判 ⇒ 命中
        assert_eq!(find_existing(&db, "滑移系统", "滑移方向", ""), Some(id));
    }

    #[test]
    fn find_existing_ignores_non_bridge_cards() {
        let db = seed();
        let a = add_card(&db, "滑移系统", "053");
        // 普通卡即便正好有两个词，也不是桥卡
        set_keywords(&db, a, &["滑移系统".into(), "滑移方向".into()]).unwrap();
        assert_eq!(find_existing(&db, "滑移系统", "滑移方向", "053"), None);
    }

    #[test]
    fn load_endpoint_rejects_cards_without_keywords() {
        let db = seed();
        let mut meta = derive_meta("没有关键词的卡。", "", &[]);
        meta.title = "无词卡".into();
        meta.summary = "x".into();
        meta.body_md = "没有关键词的卡。\n".into();
        let kid = insert_knowledge(&db, "capture:lasso", None, &meta).unwrap();
        let err = load_endpoint(&db, kid).unwrap_err();
        assert!(err.contains("没有关键词"), "实际 {err}");
    }

    #[test]
    fn load_endpoint_takes_first_keyword_and_first_domain() {
        let db = seed();
        let kid = add_card(&db, "滑移系统", "053");
        let e = load_endpoint(&db, kid).unwrap();
        assert_eq!(e.keyword, "滑移系统");
        assert_eq!(e.domain, "053");
        assert_eq!(e.title, "滑移系统");
    }

    #[test]
    fn clean_body_drops_headings_and_bold_but_keeps_text() {
        let raw = "## 小标题\n\n**滑移系统**是第一段。\n\n\n\n第二段。\n";
        let got = clean_body(raw);
        assert_eq!(got, "滑移系统是第一段。\n\n第二段。");
    }

    #[test]
    fn summary_takes_first_paragraph_and_truncates() {
        let long = "一".repeat(80);
        let body = format!("{long}\n\n第二段。");
        let s = summary_of(&body);
        assert_eq!(s.chars().count(), 60);
        assert!(s.ends_with('…'));
        assert_eq!(summary_of("短。\n"), "短。");
    }

    #[test]
    fn prompt_asks_for_example_and_length() {
        let a = Endpoint {
            id: 1,
            title: "滑移系统".into(),
            keyword: "滑移系统".into(),
            domain: "053".into(),
        };
        let b = Endpoint {
            id: 2,
            title: "滑移方向".into(),
            keyword: "滑移方向".into(),
            domain: "053".into(),
        };
        let p = prompt_for(&a, &b);
        assert!(p.contains("滑移系统") && p.contains("滑移方向"));
        assert!(p.contains("举一个具体例子"), "master 要求必须举实例");
        assert!(p.contains("400") && p.contains("700"), "长度要求要写进提示词");
        assert!(p.contains("不要标题"), "不许 Markdown");
    }

    #[test]
    fn ensure_bridge_returns_existing_without_calling_model() {
        let db = seed();
        let a = add_card(&db, "滑移系统", "053");
        let b = add_card(&db, "滑移方向", "053");
        let first = add_bridge(&db, "滑移系统", "滑移方向", "053");
        // 这里没有可用模型，若实现去调模型必报错 ⇒ 能返回就证明走的是"已存在"这条路
        let (id, created) = ensure_bridge(&db, a, b).unwrap();
        assert_eq!(id, first);
        assert!(!created);
        // 反着传也命中同一张
        let (id2, created2) = ensure_bridge(&db, b, a).unwrap();
        assert_eq!(id2, first);
        assert!(!created2);
    }

    #[test]
    fn ensure_bridge_rejects_same_card_and_same_word() {
        let db = seed();
        let a = add_card(&db, "滑移系统", "053");
        assert!(ensure_bridge(&db, a, a).is_err());
        let b = add_card(&db, "滑移系统", "053");
        let err = ensure_bridge(&db, a, b).unwrap_err();
        assert!(err.contains("完全相同"), "实际 {err}");
    }

    /// 桥卡的编号必须能被 `CodeId::parse` 认出来，且和学科卡的 `ffff` 段不撞。
    ///
    /// 这条守的是"点线能打开卡片"这条路：编号只要不是合法 8 位十六进制，
    /// `openCardDetailByCode` 就永远找不到那张卡。
    #[test]
    fn bridge_card_code_is_parsable_and_distinct_from_subject_segment() {
        let db = crate::db::open_in_memory().expect("内存库");
        crate::db::migrations::migrate(&db.conn.lock()).expect("迁移");
        let kid = add_bridge(&db, "滑移系统", "滑移方向", "053");
        let code = crate::knowledge::get_code(&db, kid).expect("取编号");
        let parsed = crate::code::CodeId::parse(&code).expect("合法编号");
        assert_ne!(parsed.path, 0xffff, "桥卡不能和学科卡共用 ffff 段");
        assert!(code.len() >= 8, "编号至少 8 位：{code}");
    }

    #[test]
    fn bridge_cards_live_in_their_own_path_not_capture() {
        let db = seed();
        add_bridge(&db, "甲", "乙", "053");
        let conn = db.conn.lock();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM knowledge k JOIN path p ON p.id = k.path_id
                 WHERE p.path_key = ?1",
                params![BRIDGE_PATH_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
        let n2: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM knowledge k JOIN path p ON p.id = k.path_id
                 WHERE p.path_key = 'capture:lasso'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n2, 0, "桥卡绝不能落进圈选卡的 path");
    }
}
