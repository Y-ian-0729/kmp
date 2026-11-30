// KMP 追问质量工具（指令八十二 P0-2/P0-3）
// 职责：早轮截断（句边界优先）、答案雷同度（bigram Dice）、拒绝表述检测。
// 独立子模块仅为承载「截断与质量断言」这一独立 commit 的边界（与 dpapi 同构，
// 指令六十三先例）；judge_lib 其余函数体零改动。

/// 指令八十二 P0-2+1：早轮摘要上限（默认 300 字），句边界截断生效后仍可放宽；
/// 依据：8 轮 × 300 ≈ 2400 字，仍远小于 6000 总预算；相比 200 字可以多保留一层语义。
pub const ASK_EARLY_ROUND_SUMMARY_CHARS: usize = 300;

/// 指令八十二 P0-2：按句边界截断（取 [0..max] 内最后一个句末标点，其次逗号类；无则硬截），
/// 避免切断句子丢失语义。max = 0 或字符串本身不超限 → 原样返回。
pub fn truncate_sentence(s: &str, max: usize) -> String {
    if max == 0 || s.chars().count() <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut cut = max;
    // 优先：max 之前最后一个句末标点（含句号/叹号/问号/换行）→ 句子完整保留
    for (i, c) in chars.iter().enumerate().take(max).rev() {
        if matches!(c, '。' | '！' | '？' | '\n') {
            cut = i + 1;
            break;
        }
    }
    // 其次：逗号类
    if cut == max {
        for (i, c) in chars.iter().enumerate().take(max).rev() {
            if matches!(c, '；' | ';' | '，' | ',') {
                cut = i + 1;
                break;
            }
        }
    }
    let mut out: String = chars.iter().take(cut).collect();
    if cut < s.chars().count() {
        out.push('…');
    }
    out
}

/// 指令八十二 P0-3：答案雷同度 —— 去除空白(含 ASCII 标点)后的字符 bigram 集合 Dice 重合率 [0,1]。
/// 返回 0.0~1.0；1.0 = 完全相同（同一文本复述），0.0 = 无任何两字相邻组合相同。
pub fn answer_similarity(a: &str, b: &str) -> f64 {
    fn bigrams(s: &str) -> std::collections::HashSet<(char, char)> {
        let chars: Vec<char> = s
            .chars()
            .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
            .collect();
        chars.windows(2).map(|w| (w[0], w[1])).collect()
    }
    let ga = bigrams(a);
    let gb = bigrams(b);
    if ga.is_empty() || gb.is_empty() {
        return 0.0;
    }
    let inter = ga.intersection(&gb).count();
    2.0 * inter as f64 / (ga.len() + gb.len()) as f64
}

/// 指令八十二 P0-3：拒绝表述（模型「无法提供更多信息」类）检测。
pub const REFUSAL_PHRASES: [&str; 4] = ["无法找到更多信息", "无法提供更多信息", "信息不足", "更多信息"];

/// 指令八十二 P0-3：答案是否含拒绝表述（任一句子命中即 true）。
pub fn answer_contains_refusal(s: &str) -> bool {
    REFUSAL_PHRASES.iter().any(|p| s.contains(p))
}

/// 结论先行的相似度阈值（指令一百〇一 C2）。
///
/// 取值依据：`answer_similarity` 实测「同源复述」> 0.55、「异题」< 0.35（见
/// `answer_similarity_distinguishes_redo_from_different`），0.5 落在两者之间。
pub const CONCLUSION_SIM_THRESHOLD: f64 = 0.5;

/// **分点率** = 列表项数 / 总段数（批 C1 新增）。
///
/// 为什么需要它：用户报障「回答模板出错…不要全部用分点回答」。改动前的规范
/// 第 2 条写着「结论 → **分点解释** → 依据」，加上 `index` 要 3-4 条 ——
/// **规范与结构化块两处都在奖励分点**，所以"全是分点"是设计使然。
/// 规范改掉之后，必须有一个**可计算的门禁**盯着它，否则过几轮又会漂回去。
///
/// 口径：
///   · 列表项 = 行首匹配 `1.` / `1、` / `- ` / `* ` / `• ` 的行；
///   · 段 = 按空行切出的非空块；
///   · 两者相除。默认回答应当 ≈ 0（规范要求"默认不分点"）。
pub fn bullet_rate(answer: &str) -> f64 {
    let blocks: Vec<&str> = answer
        .split("\n\n")
        .map(|b| b.trim())
        .filter(|b| !b.is_empty())
        .collect();
    if blocks.is_empty() {
        return 0.0;
    }
    let mut bullets = 0usize;
    for line in answer.lines() {
        let l = line.trim_start();
        let is_bullet = l.starts_with("- ")
            || l.starts_with("* ")
            || l.starts_with("• ")
            || l.starts_with("· ")
            || l.chars()
                .take_while(|c| c.is_ascii_digit())
                .count()
                .gt(&0)
                && (l.contains(". ") || l.contains("、"))
                && l.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false);
        if is_bullet {
            bullets += 1;
        }
    }
    bullets as f64 / blocks.len() as f64
}

/// 是否**以一句可独立读懂的话开头**（首句定调的判据，批 C1 新增）。
///
/// 判据（刻意保守，避免误报）：
///   · 去掉首部空白后，第一行**不是**列表项（`1.` / `- ` …）；
///   · **不是** markdown 标题（`#`）；
///   · 首句长度 ≥ 8 字（"短"这种不算一句能读懂的话）。
pub fn has_lead_sentence(answer: &str) -> bool {
    let first_line = answer.trim_start().lines().next().unwrap_or("").trim();
    if first_line.is_empty() {
        return false;
    }
    if first_line.starts_with('#') {
        return false;
    }
    let l = first_line;
    let looks_like_bullet = l.starts_with("- ")
        || l.starts_with("* ")
        || l.starts_with("• ")
        || (l.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            && (l.contains(". ") || l.contains("、")));
    if looks_like_bullet {
        return false;
    }
    first_sentence(answer).chars().count() >= 8
}

/// 取**首段首句**（结论先行的判定位）。
///
/// 到第一个句末标点（。！？换行）为止；**无句末标点时按 60 字兜底** ——
/// 否则整段参与 bigram 计算会把相似度稀释掉，判定失去区分度。
pub fn first_sentence(text: &str) -> &str {
    const HEAD_MAX: usize = 60;
    let t = text.trim_start();
    let mut end = None;
    for (i, c) in t.char_indices() {
        if matches!(c, '。' | '！' | '？' | '\n') {
            end = Some(i);
            break;
        }
    }
    let head = match end {
        Some(i) => &t[..i],
        None => t,
    };
    match head.char_indices().nth(HEAD_MAX) {
        Some((i, _)) => &head[..i],
        None => head,
    }
}

/// **结论先行判定**（指令一百〇一 C2）：首段首句与 `key_points[0]` 的
/// bigram Dice 相似度 ≥ `threshold` 即为「结论先行」。
///
/// ⚠ 这条判定的方向曾写反过（v3 要求"首句应当出现在定位之后"）——
/// 根因是**结构选错**：定位在先时，首句当然不可能等于核心结论。
/// 结构改回「结论 → 分点解释 → 依据」后，方向自然正确。
pub fn conclusion_leads(text: &str, key_points: &[String], threshold: f64) -> bool {
    let Some(kp0) = key_points.first() else {
        return false;
    };
    if kp0.trim().is_empty() {
        return false;
    }
    let head = first_sentence(text);
    !head.is_empty() && answer_similarity(head, kp0) >= threshold
}

/// **元话语开头判定**（指令一百〇一 C3）。
///
/// 这四个词表达的是**语境/归属**（"这段属于…""出自…"），规范要求它们只出现在
/// **末段**（或直接淡出为延伸问题）。出现在首句即视为「定位先行」残留 ——
/// 它挤占的正是"第一句给结论"的位置。
pub const META_FRAME_WORDS: [&str; 4] = ["属于", "来自于", "出自", "这是关于"];

/// 首段首句是否以元话语（语境/归属）起头。
pub fn starts_with_meta_frame(text: &str) -> bool {
    let head = first_sentence(text);
    META_FRAME_WORDS.iter().any(|m| head.contains(m))
}


/// 指令九十八 T2：从自然语言回答里抽取卡片「要点」（≤`max` 条，每条 ≤`per_max` 字）。
///
/// 为什么可以纯本地抽：流式模板已强制「正文用自然语言，**分点解释**」
/// （见 `judge_lib::ANSWER_STYLE_SPEC`）—— 段的划分本身就是模型给出的要点划分，
/// 因此**按段抽首句即等于取要点**：无二次模型往返、无额外延迟、结果确定可测。
///
/// 改动前后果：`derive_meta(answer, verdict, key_points)` 的两处主调用都传 `&[]`
/// （main.rs 的 `&[]` 与 `key_points: vec![]`），而 `card_writer` 的「### 要点」段
/// **仅在 key_points 非空时才写** —— 于是该段在主链路上从不生成，
/// 与 `knowledge-card-spec/认知卡片模板.md` 声明的「## 要点」长期不符。
pub fn derive_key_points(answer: &str, max: usize, per_max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if max == 0 || per_max == 0 {
        return out;
    }
    for para in answer.split('\n') {
        // 去掉列表符号 / 标题符号 / 加粗标记，避免把「- **要点**」原样当要点
        let p = para
            .trim()
            .trim_start_matches(|c: char| matches!(c, '-' | '*' | '#' | ' ' | '\t' | '•'))
            .trim();
        let p = p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')' || c == '、');
        let p = p.trim().trim_matches('*').trim();
        if p.is_empty() {
            continue;
        }
        // 段落即要点：取到第一个句末/分隔标点为止
        let head: String = p
            .chars()
            .take_while(|c| !matches!(c, '。' | '！' | '？' | '；' | '，' | ',' | ';' | ':' | '：'))
            .collect();
        let point = if head.trim().is_empty() {
            p.to_string()
        } else {
            head.trim().to_string()
        };
        // 指令一百〇一 E1：**行内**星号必须剥净。
        // 改动前只做整段 `trim_matches('*')`（只看得见两端），而规范要求
        // 「分点用加粗短句起头」⇒ `**释放点**：…` 走到这里会留下 `释放点**`
        // （星号在中间，两端剥不到），再随 key_points 进卡片正文与侧栏。
        let point: String = point.chars().filter(|c| *c != '*').collect();
        // truncate_sentence 超限会加省略号；要点本身是短句，不保留省略号
        let point = truncate_sentence(&point, per_max);
        let point = point.trim_end_matches('…').trim().to_string();
        if point.chars().count() < 2 {
            continue; // 空壳（如单个符号）不当作要点
        }
        if out.iter().any(|x| x == &point) {
            continue; // 去重：模型偶尔会重复同一要点
        }
        out.push(point);
        if out.len() >= max {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 指令八十二 P0-2：早轮截断按句边界（句号优先），不切断句子。
    #[test]
    fn truncate_sentence_keeps_sentence_boundary() {
        let c = "第一句话结束。第二句话开始。";
        let t = truncate_sentence(c, 10);
        assert!(t.contains("。"), "截断点应收在句号");
        assert!(!t.contains("第二"), "不应切断进入第二句: {t}");
        assert!(t.ends_with('…'), "截断应带省略号: {t}");
        // 无标点长句 → 硬截但带省略号
        let b = "这句话没有任何标点持续很长很长很长";
        let t2 = truncate_sentence(b, 8);
        assert!(t2.ends_with('…'), "硬截也带省略号: {t2}");
        assert!(t2.chars().count() <= 9, "硬截长度 ≤ max+1: {}", t2.chars().count());
        // 短句不截断
        assert_eq!(truncate_sentence("短句。", 10), "短句。");
    }

    /// 指令八十二 P0-3 校准：同源(复述)高分、异题低分 —— 证明 Dice-bigram 阈值可区分「雷同」与「真不同」。
    #[test]
    fn answer_similarity_distinguishes_redo_from_different() {
        let a1 = "所有权系统保证内存安全，通过移动语义与借用检查器。";
        let a1_redo = "所有权系统保证内存安全，通过移动语义与借用检查器；这是一个关键设计。";
        let b = "生命周期标注让引用在指定作用域内保持有效。";
        let sim_redo = answer_similarity(a1, a1_redo);
        let sim_diff = answer_similarity(a1, b);
        println!("[SIM] 同源复述={sim_redo:.3} 异题={sim_diff:.3}");
        assert!(sim_redo > 0.55, "复述应高分(雷同): {sim_redo}");
        assert!(sim_diff < 0.35, "不同问题应低分: {sim_diff}");
        // 全同 = 1.0
        assert_eq!(answer_similarity(a1, a1), 1.0);
    }

    /// 指令一百〇一 C2/C3：结论先行的两个判定位。
    ///
    /// 这一对是 §4.2 采样用的判据 —— 单测只验证**判定函数本身**的逻辑，
    /// 真实回答是否「结论先行」只能由采样回答。
    #[test]
    fn conclusion_leads_and_meta_frame_detect_leading_positioning() {
        let kps = vec![
            "所有权保证内存安全".to_string(),
            "借用检查器在编译期校验".to_string(),
        ];

        // 结论先行：首句就是核心结论 ⇒ 相似度 1.0
        let good = "所有权保证内存安全。它靠三条规则实现：移动、借用、生命周期。";
        assert!(
            conclusion_leads(good, &kps, CONCLUSION_SIM_THRESHOLD),
            "首句即结论时必须判定为结论先行"
        );
        assert!(!starts_with_meta_frame(good), "结论句里没有元话语");

        // 定位先行（master 明确否掉的写法）：首句在交代出处，与结论毫不相干
        let bad = "这段话出自一本讲 Rust 的书。它说的是所有权机制。";
        assert!(
            !conclusion_leads(bad, &kps, CONCLUSION_SIM_THRESHOLD),
            "首句在交代出处时必须判负：{:.3}",
            answer_similarity(first_sentence(bad), &kps[0])
        );
        assert!(starts_with_meta_frame(bad), "「出自」出现在首句即判负");

        // 同样的元话语出现在**末段**是允许的（规范：语境/归属放末尾）
        let tail_meta = "所有权保证内存安全。这套机制属于 Rust 的核心设计。";
        assert!(
            !starts_with_meta_frame(tail_meta),
            "元话语只在末段出现时不得判负（首句判定位）"
        );

        // 无句末标点的超长首段：按 60 字兜底，不得把整段拿去算 bigram
        let long_no_stop = "甲".repeat(300);
        assert_eq!(first_sentence(&long_no_stop).chars().count(), 60);

        // key_points 为空 → 无从判定，一律 false（不得 panic）
        assert!(!conclusion_leads(good, &[], CONCLUSION_SIM_THRESHOLD));
    }


    /// 指令九十八 T2：按段抽要点 —— 每段一个要点、超长截到 per_max、条数封顶、自动去重。
    #[test]
    fn derive_key_points_takes_one_per_paragraph() {
        let answer = "所有权让每个值只有一个所有者，离开作用域即释放。\n"
            .to_string()
            + "借用检查器在编译期验证借用是否合法，同时只能有一个可变借用。\n"
            + "- **生命周期**用来保证引用不会比其指向的数据活得还久。\n"
            + "第四段不该出现，因为条数已封顶。";
        let kps = derive_key_points(&answer, 3, 15);
        assert_eq!(kps.len(), 3, "应封顶 3 条: {kps:?}");
        assert!(
            kps.iter().all(|k| k.chars().count() <= 15),
            "每条不得超过 15 字: {kps:?}"
        );
        // 列表符号与加粗标记必须被剥掉
        assert!(
            kps.iter().all(|k| !k.starts_with('-') && !k.starts_with('*')),
            "不得残留列表/加粗标记: {kps:?}"
        );
        assert!(
            kps[0].starts_with("所有权"),
            "第一条应取首段首句: {kps:?}"
        );

        // 空输入 / 上限为 0 → 空
        assert!(derive_key_points("", 3, 15).is_empty());
        assert!(derive_key_points(answer.as_str(), 0, 15).is_empty());

        // 去重：同一句重复出现只保留一次
        let dup = "同一句话。\n同一句话。\n另起一句。";
        let k = derive_key_points(dup, 3, 15);
        assert_eq!(k.len(), 2, "重复要点应去重: {k:?}");
    }

    /// 指令一百〇一 E1/E4：**行内**星号必须剥净（含 A/C 引入的
    /// 「分点用加粗短句起头」后，段落会以 `**释放点**：…` 开头）。
    #[test]
    fn key_points_strip_inline_markdown() {
        let answer = "**释放点**：离开作用域即释放。\n**借用检查**：编译期校验借用合法性。";
        let kps = derive_key_points(answer, 3, 20);
        assert!(!kps.is_empty(), "应能抽出要点: {kps:?}");
        assert!(
            kps.iter().all(|k| !k.contains('*')),
            "要点不得残留星号（行内也不行）: {kps:?}"
        );
        assert_eq!(kps[0], "释放点", "加粗短句应剥成纯文本: {kps:?}");
    }

    /// 指令八十二 P0-3：拒绝表述检测正例与负例。
    #[test]
    fn refusal_phrase_detection() {
        assert!(answer_contains_refusal("我无法找到更多信息来回答你。"));
        assert!(answer_contains_refusal("这些信息不足，无法继续。"));
        assert!(!answer_contains_refusal("基于现有资料，可以给出这样的分析……"));
    }

    // ── 批 C1（2026-09-27）：分点率与首句定调 ────────────────────────────

    /// 分点率：列表项数 / 总段数。**规范要求默认不分点**，所以它是这次改动的
    /// 主门禁指标（默认回答的分点率应接近 0；只有并列/对比场景才允许 ≤3 点）。
    #[test]
    fn bullet_rate_counts_list_items_over_paragraphs() {
        // 纯连续段落 → 0
        let prose = "pnpm build 是执行构建脚本的命令。\n\n它会先读 package.json 里的 scripts，\
                     然后按依赖顺序跑一遍；如果中间某一步失败，整个构建就会停下来。";
        assert_eq!(bullet_rate(prose), 0.0, "连续段落的分点率必须是 0");

        // 三条分点 + 一段 → 3/2
        let bulleted = "这段讲了三点。\n\n1. 第一点\n2. 第二点\n3. 第三点";
        assert!((bullet_rate(bulleted) - 1.5).abs() < 1e-9, "{}", bullet_rate(bulleted));

        // 无内容 → 0（不得除零）
        assert_eq!(bullet_rate(""), 0.0);
    }

    /// 首句定调：回答必须**以一句完整的话开头**（不是标题、不是列表、不是空）。
    #[test]
    fn lead_sentence_requires_a_real_first_sentence() {
        assert!(has_lead_sentence("pnpm build 是执行构建脚本的命令。后面继续解释……"));
        assert!(
            !has_lead_sentence("1. 第一点\n2. 第二点"),
            "以列表开头 = 没有首句定调（这正是本次要消灭的形态）"
        );
        assert!(!has_lead_sentence("# 标题\n正文"), "以标题开头不算定调句");
        assert!(!has_lead_sentence(""), "空回答不算");
        assert!(!has_lead_sentence("短"), "太短（<8 字）不算一句可独立读懂的话");
    }
}