// 概念词抽取（老卡回填用）
//
// 为什么需要它：知识图谱的地基是**概念关键词**，但 V15 之前写的卡没有这一列
// （`knowledge.keywords` 为空）⇒ 它们在图上是孤立点。
// 而**重跑判读补关键词是行不通的** —— 交接单里记着实测：同一批词让模型重跑，
// 一致率只有 15%，等于换一套数据。所以只能从**已有标题**里抽。
//
// 为什么抽标题而不是抽全文：项目自己的注释已记着实测（judge/src/lib.rs 上游）——
// 793 行标题里 751 条以「结论/这段/圈选」开头，**只有 5 条像术语**，本地抽名词走不通。
// 但标题本身就是 master 写下的概念名，抽掉尾部修饰后质量高得多。

/// 尾部修饰词表：从长标题回收到概念本身。
///
/// 每条都按长度降序排列（`(&str, len)` 在构造时排好），
/// 这样「的定义与本质」会先于「的定义」命中。
const TAIL_TRIM: &[&str] = &[
    // 长 → 短（先试长的）
    "的定义与本质", "的本质与特征", "的分类与特征", "的六方面比较", "的定义与特征",
    "的定位与来源", "的电子结构", "的结构分析", "的形成原因", "的主要类型",
    "的结构", "的分类", "的定义", "的本质", "的概述", "概述", "的原理", "的机制",
    "的分类与", "的特点", "的含义", "的概念", "的定位", "的来源", "的分析",
    "的特点", "的特征", "的对比", "的差异", "的区别", "是什么", "是什么？", "的定义？",
    "与相近概念的区别", "常见误区", "的基本定义", "的定义与",
];

/// **裸**尾缀：中文标题常写成「XXX特点」「XXX概述」，中间不带「的」。
///
/// ⚠ 与 `TAIL_TRIM` 分开是有意的：裸后缀更容易误伤（"分类"本身可能是概念的一部分），
/// 所以只放在带「的」的后缀**之后**试，且剥完仍要过长度与标点检查。
const BARE_TAIL_TRIM: &[&str] = &[
    "特点", "特征", "概述", "原理", "机制", "定义", "本质", "来源", "定位",
    "含义", "概念", "分析", "对比", "差异", "区别", "类型", "形式", "作用",
    "意义", "方法", "过程", "结果", "原因",
];

/// 标题里出现这些前缀 ⇒ 是指令/提问，不是概念（跳过）。
const NON_CONCEPT_PREFIX: &[&str] = &[
    "帮我", "请帮", "帮忙", "解释一下", "解释", "请问", "出 ", "出3", "生成", "总结",
    "对比一下", "为什么", "什么是", "什么是？", "怎么", "如何",
];

/// 标题里出现这些词 ⇒ 是追问产生的附属卡，不是概念卡（跳过）。
const NON_CONCEPT_MARK: &[&str] = &["类比", "练习题", "习题", "追问", "的例子", "举例"];

/// 标题是否属于**不分词文字**（中日韩泰）—— 决定用哪条抽取路径。
///
/// 判据是"有没有这些文字的字符"，不是"比例"。理由：
///   · 「Rust 所有权」只有 2 个汉字，但它是**中文标题**，必须走中文路径
///     （否则「的/与」剥不掉，`Rust 所有权的定义` 会原样留下「的定义」）；
///   · 反过来，德语标题里偶尔夹一个汉字也不该走中文路径 —— 但那种情况几乎不存在，
///     而前一种（中英混排）非常常见，所以宁可"见到汉字就走中文"。
///
/// ⚠ 假名/谚文/泰文一律算"非中文"：中文后缀表（「的定义」「的特点」）对它们
///   一条都对不上，走了也不会剥错，但会**误用中文的长度上限**（20 字对泰文太短）。
fn has_cjk_ideograph(t: &str) -> bool {
    t.chars()
        .any(|c| matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF))
}

/// 从卡片标题抽概念词。`None` = 这张卡不该抽（指令卡 / 附属卡 / 太不像概念）。
///
/// **中文走原路径（一个字都没改）**，其它语种走 `extract_concept_generic`。
///
/// 为什么要分两条路（2026-12-07 · i18n P0-B3）：
/// 下面整张 `TAIL_TRIM` / `BARE_TAIL_TRIM` / `NON_CONCEPT_PREFIX` 都是**中文语法**词表
/// （「的定义」「的特点」「解释一下」「为什么」）。对德/西/法/日/韩/泰的标题，
/// 这些后缀一条都匹配不上 ⇒ 只能靠 `n > 12` 那条长度限制把长标题全丢掉。
/// 实测后果：非中文卡片几乎抽不出概念 ⇒ 概念图谱建不了边 ⇒ 「8 语种」只剩个壳，
/// 图上是一片孤立点。**抽不出来比抽错好，但比"能抽"差得远。**
///
/// 为什么不给 7 种语言各写一套后缀表：那是 7 × 30 条要让语言专家审的词表，
/// 维护成本远超收益，而且**抽错（把真概念切掉半截）比抽不出更糟** ——
/// 错的边会永久留在图里。所以非中文只做"确定性清洗"，不做语言相关的猜测。
///
/// 中文路径的规则（按顺序，与改动前**逐字相同**）：
/// 1. 太长/太短 ⇒ 放弃（>20 字几乎是从句）
/// 2. 指令前缀 / 附属卡标记 ⇒ 放弃
/// 3. 剥尾部修饰（可剥多次：「金属间化合物的分类与特征」→「金属间化合物」）
/// 4. 剥尾部「并列项」（「硅酸盐晶体与玻璃结构差异」→「硅酸盐晶体」）
/// 5. 结果必须在 2–12 字，且不含句末标点
pub fn extract_concept(title: &str) -> Option<String> {
    let raw = title.trim();
    if !has_cjk_ideograph(raw) {
        return extract_concept_generic(raw);
    }
    extract_concept_zh(raw)
}

/// 非中文（拉丁 / 假名 / 谚文 / 泰文）的轻量提取：**只做确定性清洗，不做语言猜测**。
///
/// 做三件事，顺序固定：
///   ① 判"是不是一句话"（**在剥标点之前判**，见下）
///   ② 去首尾空白与标点（含全角、法德引号 `«»„“`、西语 `¡¿`）
///   ③ 长度合法性：2–40 字符
///
/// ⚠ **句末标点必须在剥之前判**。踩过的坑：先 `trim_matches` 再查句末标点，
///   会把「The derivative is the slope.」剥成「The derivative is the slope」，
///   于是句子被判成了名词短语（实测：这条测试第一次就是这么红的）。
///   现在的顺序是「先查原串、再剥」，与 `clean_card_title` 的"先剥引号再查"不同 ——
///   **刻意不同**：那边是给中文短标题用的，英文句子的句号就是唯一的信号。
///
/// ⚠ 长度上限统一 40，**不按语种分档**：
///   · 拉丁词长（`Quantenmechanische Wellenfunktion` = 34 字符）；
///   · 泰文一个"字位簇"常占 3~4 个码位（辅音 + 元音 + 声调），21 个音节的标题就已 60 字符，
///     但真实概念名远短于此；实测 `ความหมายทางเรขาคณิตของอนุพันธ์`（31 码位 / 约 10 个音节）必须过；
///   · 中文老路径的 20/12 保留不动（它是中文专用的，改成 40 会放进从语）。
fn extract_concept_generic(t: &str) -> Option<String> {
    if t.is_empty() {
        return None;
    }
    // ① 先在**未剥标点**的原串上判句子
    if t.chars()
        .any(|c| matches!(c, '。' | '！' | '？' | '；' | '\n' | '\r' | '.' | '!' | '?'))
    {
        return None;
    }
    // ② 再剥首尾标点
    let s = t
        .trim_matches(|c: char| c.is_whitespace() || is_edge_punct(c))
        .trim();
    if s.is_empty() {
        return None;
    }
    // ③ 长度
    let n = s.chars().count();
    if !(2..=40).contains(&n) {
        return None;
    }
    Some(s.to_string())
}

/// 首尾该剥掉的标点（不只是中文标点）。
///
/// ⚠ 与 `clean_card_title` 的剥引号表**刻意保持同口径**：
///   同一张卡的标题会先过那边、再进这里，两边口径不一致就会出现
///   「那边剥掉了、这边又留着」的怪串。
fn is_edge_punct(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x303F   // 中文标点
        | 0xFF00..=0xFFEF // 全角
        | 0x2010..=0x205E // 一般标点（含 “ ” ‘ ’ „ ‹ › … —）
        | 0x00A1 | 0x00BF // 西语 ¡ ¿
        | 0x00AB | 0x00BB // « »
        | 0x001C..=0x001F
    ) || matches!(
        c,
        '.' | ',' | ':' | ';' | '!' | '?' | '\'' | '"' | '(' | ')' | '[' | ']' | '-'
    )
}

/// 中文路径：**逐字保持改动前的逻辑**。
fn extract_concept_zh(t: &str) -> Option<String> {
    if t.is_empty() || t.chars().count() > 20 {
        return None;
    }
    if NON_CONCEPT_PREFIX.iter().any(|p| t.starts_with(p)) {
        return None;
    }
    if NON_CONCEPT_MARK.iter().any(|m| t.contains(m)) {
        return None;
    }

    let mut s = t.to_string();

    // ③ 剥尾部修饰，可剥多次
    loop {
        let before = s.clone();
        for suf in TAIL_TRIM {
            if s.len() > suf.len() && s.ends_with(suf) {
                s.truncate(s.len() - suf.len());
                break;
            }
        }
        // 剥完可能带尾字（「的分类与」→「的分类」），顺手清一下悬空的「与/的」
        for junk in ["的与", "与", "的"] {
            if s.len() > 2 && s.ends_with(junk) && TAIL_TRIM.iter().any(|x| junk == *x) {
                s.truncate(s.len() - junk.len());
            }
        }
        if s == before {
            break;
        }
    }

    // ③' 剥裸尾缀（「特点」「概述」这类不带「的」的）
    loop {
        let before = s.clone();
        for suf in BARE_TAIL_TRIM {
            if s.chars().count() > suf.chars().count() + 2 && s.ends_with(suf) {
                s.truncate(s.len() - suf.len());
                break;
            }
        }
        if s == before {
            break;
        }
    }

    // ④ 剥并列后段：「A与B差异」只取 A
    if let Some(i) = s.find('与') {
        if i >= 2 && s.len() - i >= 3 {
            s.truncate(i);
        }
    }

    let s = s.trim().to_string();
    let n = s.chars().count();
    if n < 2 || n > 12 {
        return None;
    }
    // 结尾标点一律不要
    if s.ends_with(['：', '，', '。', '？', '!', '！', '、', '的', '与']) {
        return None;
    }
    Some(s)
}

/// 规范化：与 `graph::normalize_kw` 同口径，用于判断两张卡抽出的**是不是同一个**概念。
///
/// ⚠ 必须与建边侧一致，否则会出现「抽出来看着一样、却连不上」。
pub fn normalize(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in title.chars() {
        if c.is_whitespace() {
            continue;
        }
        let n = c as u32;
        let c = if (0xFF01..=0xFF5E).contains(&n) {
            char::from_u32(n - 0xFEE0).unwrap_or(c)
        } else {
            c
        };
        for lc in c.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

/// 老卡回填（V15 · 知识图谱地基）。
///
/// 范围：**只处理 `keywords` 为空的卡** ⇒ 天然幂等，重复跑安全；
/// 已经有关键词的新卡**绝不覆盖**（那是被判读认真产出过的）。
///
/// 跳过两类卡（它们的关键词由派生机制负责，不该从标题硬抽）：
///   · `parent_id` 非空 = 追问生成的子卡（「帮我生成一个生活类比」「出 3 道练习题」）
///   · `kind_tags` 含 `answer` = 回答卡
///
/// 返回 `(回填成功数, 跳过数)`。
pub fn backfill_keywords_from_titles(db: &crate::db::Db) -> Result<(usize, usize), String> {
    let rows: Vec<(i64, String, Option<i64>, String)> = {
        let conn = db.conn.lock();
        let mut stmt = conn
            .prepare(
                "SELECT id, title, parent_id, COALESCE(kind_tags,'') FROM knowledge \
                 WHERE COALESCE(keywords,'') = '' AND COALESCE(title,'') <> ''",
            )
            .map_err(|e| format!("回填查询失败: {e}"))?;
        let out = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| format!("回填查询失败: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("回填遍历失败: {e}"))?;
        out
    };

    let mut ok = 0usize;
    let mut skipped = 0usize;
    let mut detail: Vec<String> = Vec::new();
    for (id, title, parent, tags) in rows {
        if parent.is_some() || tags.split(',').any(|t| t.trim() == "answer") {
            skipped += 1;
            continue;
        }
        match extract_concept(&title) {
            Some(kw) => {
                crate::knowledge::set_keywords(db, id, &[kw.clone()])?;
                ok += 1;
                detail.push(format!("{}→{}", title, kw));
            }
            None => skipped += 1,
        }
    }
    crate::log(&format!(
        "[backfill] 概念关键词回填 ok={ok} skipped={skipped} 明细={:?}",
        detail
    ));
    Ok((ok, skipped))
}

/// 派生概念卡（V15 · 知识图谱地基）：落库 + 投递写卡命令。
///
/// 为什么要**落库**而不只是写卡：图谱从 `knowledge` 表取数，
/// 词卡若不进库，它在图上就是"看不见的节点"。
///
/// 为什么要**投递而不是直接写文件**：走 `card_writer` 的既有通道，
/// code 分配 / 内容去重 / 备份 / 迁移全部自动正确（与手写卡同一套口径）。
///
/// 幂等：概念卡的 `evidence_text` 就是词本身 ⇒ 第二次圈选同一内容时，
/// 写卡线程的 L1 指纹去重会直接命中并**跳过**，天然不会产生第二张。
pub fn spawn_term_cards(
    db: &crate::db::Db,
    tx: &std::sync::mpsc::Sender<crate::card_writer::CardCmd>,
    sugg: Option<&kmp_judge::AiSuggestions>,
    topic_hint: &str,
) -> Result<usize, String> {
    let Some(s) = sugg else { return Ok(0) };
    if s.terms.is_empty() {
        return Ok(0);
    }

 // ── 单关键词闸门（2026-11-23 · /m00378 ①③）─────────────────────
    // 规则：**圈选内容里只有 1 个关键词 ⇒ 不延伸任何词卡** —— 圈选卡本身就是那张
    //       单关键词卡；**≥2 个关键词**才是多关键词卡，才延伸出各自的单关键词卡。
    //
    // 为什么必须在这里数：旧代码全仓**没有一处**统计关键词个数，派生与否只靠
    // `term_cards::pick_seeds` 拿「模型给的卡标题」跟每个词逐字比对 —— 圈选
    // 「新致杯」三个字时，标题被模型写成「冠名杯赛的命名方式」，比对必然不相等，
    // 于是白派生出一张「新致杯」词卡（实测 kid=30/31 相隔 13ms）。
    //
 // 口径：按 `terms` **数组实际项数**算（③「以列表为准」），
    //       模型报的 `term_count` 只做交叉校验日志，**不参与判断**。
    //       归一化去重后再数，防止模型把同一个词写两遍凑成「多关键词」。
    let mut uniq: Vec<(String, crate::term_cards::TermSeed)> = Vec::new();
    for t in &s.terms {
        let n = normalize(&t.term);
        if n.is_empty() {
            continue;
        }
        if uniq.iter().any(|(k, _)| *k == n) {
            continue;
        }
        uniq.push((
            n,
            crate::term_cards::TermSeed {
                term: t.term.trim().to_string(),
                gloss: t.gloss.clone(),
                // 概念卡的学科 = **母卡的那一个学科**（2026-10-21 · ISCED-29 改造）。
                // 一张卡只有一个 `card_domain`，概念卡共用它 —— 这样「母卡挂 053，
                // 派生出来的概念小卡也全在 053」，符合「一张卡一个谱系」。
                domain: s.card_domain.trim().to_string(),
            },
        ));
    }
    if uniq.len() != s.term_count {
        crate::log(&format!(
            "[TERM_CARD] term_count 交叉校验：模型报={} 列表实际={}（以列表为准）",
            s.term_count,
            uniq.len()
        ));
    }
    if uniq.len() <= 1 {
        let one = uniq.first().map(|(_, s)| s.term.clone()).unwrap_or_default();
        crate::log(&format!(
            "[TERM_CARD] 单关键词 ⇒ 不延伸（圈选卡本身就是那张词卡）词={} 列表项={}",
            one,
            s.terms.len()
        ));
        return Ok(0);
    }
    let seeds: Vec<crate::term_cards::TermSeed> = uniq.into_iter().map(|(_, s)| s).collect();

    // ③ 复用：已存在的词卡标题（走 vault 列表 ⇒ 与"卡片页看到的"同一口径）
    let existing: Vec<String> = crate::vault_io::list_cards(Some(true), None, None)
        .unwrap_or_default()
        .iter()
        .filter_map(|v| {
            v.get("title")
                .and_then(|t| t.as_str())
                .map(|s| s.to_string())
        })
        .collect();

    let picked = crate::term_cards::pick_seeds(&seeds, topic_hint, &existing);
    if picked.is_empty() {
        return Ok(0);
    }

    let now_ms = chrono::Local::now().timestamp_millis();
    let mut sent = 0usize;

    for seed in picked {
        let gloss = if seed.gloss.is_empty() {
            format!("{}：待补充解释。", seed.term)
        } else {
            seed.gloss.clone()
        };

        // 先落库（graph_get 从这里取数），拿到 id 才有 code
        let mut meta = crate::knowledge::derive_meta(&gloss, "", &[]);
        meta.title = seed.term.clone();
        meta.summary = truncate_for_summary(&gloss);
        meta.body_md = format!("{}\n", gloss);
        let kid = crate::knowledge::insert_knowledge(db, "capture:term", None, &meta)
            .map_err(|e| format!("概念卡落库失败({}): {}", seed.term, e))?;
        let code = crate::knowledge::get_code(db, kid).unwrap_or_default();

        // 概念卡自己的 keywords = 它就是那个词
        crate::knowledge::set_keywords(db, kid, &[seed.term.clone()])?;
        // 学科：空串 ⇒ 不写（母卡未分类时，概念卡也不该硬挂一个类别）。
        // `set_domains` 内部还会按 29 类白名单再筛一遍，非 3 位合法代号会被丢掉。
        if !seed.domain.trim().is_empty() {
            if let Err(e) =
                crate::knowledge::set_domains(db, kid, &[seed.domain.clone()])
            {
                // 记日志继续：学科写失败不该让整批词卡停工（关键词已经写进去了）
                crate::log(&format!(
                    "[TERM_CARD] 学科写入失败 kid={} 词={} err={}",
                    kid, seed.term, e
                ));
            }
        }

        let cmd = crate::card_writer::CardCmd {
            verdict: gloss.clone(),
            evidence_text: seed.term.clone(),   // 去重指纹 = 词本身 ⇒ 天然幂等
            evidence_source: "none".into(),
            ts: now_ms,
            window_label: None,
            bbox: None,
            answer: Some(gloss.clone()),
            key_points: Vec::new(),
            source_quote: None,
            code: if code.is_empty() { None } else { Some(code) },
            title: Some(seed.term.clone()),
            relations: Vec::new(),
            screenshot_path: None,
            evidence_quality: None,
            anchor: None,
            text_key: None,
            origin: Some(crate::term_cards::TERM_CARD_ORIGIN.to_string()),
            doc_ref: None,
        };
        // 投递失败（写卡线程已停）不该让整批失败：记日志继续
        if tx.send(cmd).is_err() {
            crate::log(&format!("[TERM_CARD] 写卡通道已关闭，跳过 {}", seed.term));
        } else {
            sent += 1;
        }
        crate::log(&format!(
            "[TERM_CARD] 派生概念卡 kid={} 词={} 有解释={}",
            kid,
            seed.term,
            !seed.gloss.is_empty()
        ));
    }
    Ok(sent)
}

/// 摘要取解释的前 100 字（与 `knowledge::truncate_chars` 同口径，这里独立实现避免耦合）。
///
/// 2026-11-23（「单关键词卡的一句话解释要更加详细一点」）：
/// 原口径 40 字 —— 而提示词已把 `gloss` 上限放宽到「少于 100 字」，40 字会把
/// 解释拦腰砍断（词卡上只剩半句话，等于没解释）。这里跟进到 100，刚好装下整句。
fn truncate_for_summary(s: &str) -> String {
    const MAX: usize = 100;
    let t: String = s.chars().take(MAX).collect();
    if s.chars().count() > MAX {
        format!("{t}…")
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_real_concepts_from_real_titles() {
        // 这 14 条就是 2026-10-21 库里那批材料学卡的真实标题。
        let cases: &[(&str, Option<&str>)] = &[
            ("固体材料的结构", Some("固体材料")),
            ("原子结构", Some("原子结构")),
            ("玻尔角动量量子化条件", Some("玻尔角动量量子化条件")),
            ("结合键", Some("结合键")),
            ("离子键的定义与本质", Some("离子键")),
            ("共价键的本质与特征", Some("共价键")),
            ("金属键", Some("金属键")),
            ("多原子体系电子状态特点", Some("多原子体系电子状态")),
            ("合金相结构概述", Some("合金相结构")),
            ("金属间化合物的六方面比较", Some("金属间化合物")),
            ("金属间化合物的分类与特征", Some("金属间化合物")), // ← 与上条同概念
            ("硅酸盐晶体与玻璃结构差异", Some("硅酸盐晶体")),
            ("MiniMax 订阅套餐", Some("MiniMax 订阅套餐")),
        ];
        for (title, want) in cases {
            assert_eq!(
                extract_concept(title).as_deref(),
                *want,
                "标题「{title}」抽词不对"
            );
        }
    }

    #[test]
    fn rejects_instructions_and_byproducts() {
        for t in [
            "帮我生成一个生活类比",
            "出 3 道练习题",
            "解释一下这个概念",
            "rea-agents 是什么项目？",
            "",
            "这是一段特别特别长的、明显是从句而不是概念的标题用来测试上限判断",
        ] {
            assert!(extract_concept(t).is_none(), "「{t}」不该抽出概念");
        }
    }

    /// 非中文标题也要能抽出概念（2026-12-07 · i18n P0-B3）。
    ///
    /// 改动前：`TAIL_TRIM`/`NON_CONCEPT_PREFIX` 全是中文，「`n > 12` 放弃」那条长度限制
    /// 会把拉丁标题（普遍 15~35 字符）**整批丢掉** ⇒ 非中文卡片在图上一个点都没有。
    /// 本测试对 7 个语种各给 3 条真实形状的标题，缺哪条红在哪条。
    ///
    /// ⚠ 德语 `Quantenmechanische Wellenfunktion` 是 34 字符 —— 特意留着，
    ///   它钉住"拉丁上限必须是 40 而不是 20"。
    #[test]
    fn extracts_concepts_from_all_shipped_languages() {
        let cases: &[(&str, &str)] = &[
            // 德语
            (
                "Quantenmechanische Wellenfunktion",
                "Quantenmechanische Wellenfunktion",
            ),
            (
                "Die Photosynthese der Chloroplasten",
                "Die Photosynthese der Chloroplasten",
            ),
            ("Größe der Elementarzelle", "Größe der Elementarzelle"),
            // 西语
            (
                "La fotosíntesis de las plantas",
                "La fotosíntesis de las plantas",
            ),
            (
                "Estructura cristalina del silicio",
                "Estructura cristalina del silicio",
            ),
            ("Energía de activación", "Energía de activación"),
            // 法语
            (
                "L'énergie d'activation enzymatique",
                "L'énergie d'activation enzymatique",
            ),
            (
                "Structure cristalline du silicium",
                "Structure cristalline du silicium",
            ),
            ("Théorème de Pythagore", "Théorème de Pythagore"),
            // 英语（中国用户也可能把 UI 切到英文后学到英文概念）
            ("Covalent bond", "Covalent bond"),
            (
                "The derivative as tangent slope",
                "The derivative as tangent slope",
            ),
            // 日语
            ("光合成の仕組み", "光合成の仕組み"),
            ("微分の幾何学的意味", "微分の幾何学的意味"),
            // 韩语
            ("광합성의 원리", "광합성의 원리"),
            ("미분의 기하학적 의미", "미분의 기하학적 의미"),
            // 泰语
            ("การสังเคราะห์ด้วยแสง", "การสังเคราะห์ด้วยแสง"),
            ("ความหมายทางเรขาคณิตของอนุพันธ์", "ความหมายทางเรขาคณิตของอนุพันธ์"),
        ];
        for (title, want) in cases {
            assert_eq!(
                extract_concept(title).as_deref(),
                Some(*want),
                "标题「{title}」抽词不对"
            );
        }
    }

    /// 通用路径的首尾标点清洗（含法德引号 `«»„“`、西语 `¡¿`）。
    ///
    /// 这几对符号是**中文标点表里没有的**，`clean_card_title` 原来也不剥 ——
    /// 不剥就会让标题带着 `«` 进概念词，图上一个叫「«Photosynthese»」的节点。
    #[test]
    fn generic_path_strips_non_chinese_quotes_and_punct() {
        let cases: &[(&str, &str)] = &[
            ("«Photosynthèse»", "Photosynthèse"),
            ("„Photosynthese“", "Photosynthese"),
            ("«Energía de activación»", "Energía de activación"),
            ("(Covalent bond)", "Covalent bond"),
            ("[Fotosíntesis]", "Fotosíntesis"),
            ("  Covalent bond  ", "Covalent bond"),
            ("--Covalent bond--", "Covalent bond"),
        ];
        for (title, want) in cases {
            assert_eq!(
                extract_concept(title).as_deref(),
                Some(*want),
                "标题「{title}」清洗不对"
            );
        }
    }

    /// 通用路径仍要拒绝"一句话"和过短的串（不能被放宽的上限顺手放进来）。
    ///
    /// ⚠ 特意包含 `¿Fotosíntesis?` —— 它**带问号就是问句**，宁可抽不出概念，
    ///   也不要把它当名词短语连进图谱（错边比没边更糟，方案 §4.7 已定）。
    ///   这与 `clean_card_title` 允许它不冲突：那边是"标题能不能用"，
    ///   这边是"能不能当概念词连边"，两个问题。
    #[test]
    fn generic_path_still_rejects_sentences_and_debris() {
        for t in [
            "The derivative is the slope.", // 含英文句号 → 一句话
            "Ceci est une phrase.",         // 法语句号
            "これは文です。",               // 日语句号
            "¿Fotosíntesis?",               // 西语问句
            "¡Energía!",                    // 西语感叹句
            "A",                            // 太短
            "",
            "   ",
            "1234567890123456789012345678901234567890123", // 43 字符，超上限
        ] {
            assert!(extract_concept(t).is_none(), "「{t}」不该抽出概念");
        }
    }

    /// 中文路径**一个字都没改**：混排标题里有汉字仍走中文路径。
    ///
    /// 这条是防回退的核心：如果哪天有人把 `has_cjk_ideograph` 放宽成"看字符比例"，
    /// 「Rust 所有权的定义」会掉进通用路径，「的定义」就剥不掉了。
    #[test]
    fn mixed_titles_with_hanzi_still_use_the_chinese_path() {
        assert_eq!(
            extract_concept("Rust 所有权的定义").as_deref(),
            Some("Rust 所有权")
        );
        assert_eq!(
            extract_concept("MiniMax 订阅套餐").as_deref(),
            Some("MiniMax 订阅套餐")
        );
        // 纯拉丁的不能走中文路径（否则 34 字符的德语标题会被 20 字上限砍掉）
        assert!(extract_concept("Quantenmechanische Wellenfunktion").is_some());
    }

    /// 回填判据：只填空卡、跳过追问子卡/回答卡、且能跑第二遍不重复写。
    #[test]
    fn backfill_fills_only_blank_cards_and_is_idempotent() {
        let db = crate::db::open_in_memory().expect("内存库");
        {
            let conn = db.conn.lock();
            conn.execute(
                "INSERT OR IGNORE INTO path(path_no,path_key,kind,label,answer_seq,created_at)
                 VALUES ('P9','test:bf','unknown','回填',0,1)",
                [],
            )
            .expect("path");
            let mut ins = |code: &str, title: &str, parent: Option<i64>, tags: &str| {
                conn.execute(
                    "INSERT INTO knowledge(code, path_id, title, summary, body_md, parent_id, kind_tags, created_at, updated_at)
                     VALUES (?1,(SELECT id FROM path WHERE path_key='test:bf'),?2,'s','b',?3,?4,1,1)",
                    rusqlite::params![code, title, parent, tags],
                )
                .expect("插卡");
            };
            ins("bf1", "金属间化合物的分类与特征", None, "");
            ins("bf2", "金属间化合物的六方面比较", None, "");
            ins("bf3", "帮我生成一个生活类比", Some(1), "");
            ins("bf4", "这是一张回答卡", None, "answer");
        }

        let (ok, skipped) = backfill_keywords_from_titles(&db).expect("回填");
        assert_eq!(ok, 2, "只有两张材料学卡该被回填");
        assert_eq!(skipped, 2, "追问子卡 + 回答卡应跳过");

        let conn = db.conn.lock();
        let kw = |id: i64| -> String {
            conn.query_row(
                "SELECT COALESCE(keywords,'') FROM knowledge WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(kw(1), r#"["金属间化合物"]"#);
        assert_eq!(kw(2), r#"["金属间化合物"]"#, "同概念两张卡应抽出同一个词");
        assert_eq!(kw(3), "", "追问子卡不该被回填");
        assert_eq!(kw(4), "", "回答卡不该被回填");
        drop(conn);

        // 幂等：第二遍没有任何卡可填
        let (ok2, _) = backfill_keywords_from_titles(&db).expect("二次回填");
        assert_eq!(ok2, 0, "已有关键词的卡不该被二次覆盖");
    }

    #[test]
    fn same_concept_normalizes_equal() {
        assert_eq!(normalize("CPU"), normalize("cpu"));
        assert_eq!(normalize("ＣＰＵ"), normalize("cpu"));
        assert_eq!(normalize("晶 面"), normalize("晶面"));
    }

 /// 2026-11-23 · 事故回归：**单关键词圈选绝不延伸词卡**。
    ///
    /// 事故现场：圈选「新致杯」三个字，模型给了
    /// `card_title="冠名杯赛的命名方式"` + `terms=[{"term":"新致杯"}]`
    /// ⇒ 旧代码拿标题跟词比对不上，白派生出一张「新致杯」词卡（kid=30/31，相隔 13ms）。
    /// 新口径：只要 `terms` 去重后只剩 1 个就返回 0 —— 圈选卡本身就是那张单关键词卡。
    #[test]
    fn single_term_selection_never_spawns_term_cards() {
        let db = crate::db::open_in_memory().expect("内存库");
        let (tx, rx) = std::sync::mpsc::channel();
        let sugg = kmp_judge::AiSuggestions {
            // 标题故意跟关键词不一样（复刻事故现场）
            card_title: Some("冠名杯赛的命名方式".into()),
            card_domain: "041".into(),
            term_count: 1,
            terms: vec![kmp_judge::TermItem {
                term: "新致杯".into(),
                gloss: "由新致方面冠名的一项赛事名称".into(),
            }],
            ..Default::default()
        };
        let n = spawn_term_cards(&db, &tx, Some(&sugg), "冠名杯赛的命名方式").expect("派生");
        assert_eq!(n, 0, "单关键词圈选不得派生任何词卡");
        assert!(rx.try_recv().is_err(), "不得投递任何写卡命令");
    }

    /// 同一个词被模型写两遍（归一后重复）仍算「一个关键词」—— 不许靠重复凑成多关键词。
    #[test]
    fn duplicate_terms_do_not_make_it_multi_keyword() {
        let db = crate::db::open_in_memory().expect("内存库");
        let (tx, rx) = std::sync::mpsc::channel();
        let sugg = kmp_judge::AiSuggestions {
            card_title: Some("新致杯".into()),
            card_domain: "041".into(),
            term_count: 2,
            terms: vec![
                kmp_judge::TermItem {
                    term: "新致杯".into(),
                    gloss: "".into(),
                },
                kmp_judge::TermItem {
                    term: " 新致 杯 ".into(),
                    gloss: "".into(),
                },
            ],
            ..Default::default()
        };
        let n = spawn_term_cards(&db, &tx, Some(&sugg), "新致杯").expect("派生");
        assert_eq!(n, 0, "归一后只剩一个词 ⇒ 仍属单关键词，不得派生");
        assert!(rx.try_recv().is_err());
    }

 /// `sugg` 缺失（模型没回结构化块）或 terms 为空 ⇒ 不派生（④ A）。
    #[test]
    fn no_suggestions_or_no_terms_spawns_nothing() {
        let db = crate::db::open_in_memory().expect("内存库");
        let (tx, _rx) = std::sync::mpsc::channel();
        assert_eq!(spawn_term_cards(&db, &tx, None, "新致杯").expect("派生"), 0);
        let empty = kmp_judge::AiSuggestions::default();
        assert_eq!(spawn_term_cards(&db, &tx, Some(&empty), "新致杯").expect("派生"), 0);
    }
}
