//! 语言学习模式的提示词拼装（2026-12-07 · 阶段 2/3/5）。
//!
//! ── 为什么单独一个文件、且只做字符串 ───────────────────────────────────────
//! 三套模板的正文逐字来自 `docs/design/语言学习模式-提示词模板.md`。
//! 「文档与代码必须能一行行对照」是这个文件的唯一职责 —— 所以它不碰 IO、
//! 不读设置、不发请求，输入字符串、输出字符串，改一个字就能在 diff 里看见。
//!
//! ── 三个共用纪律（都是踩过的坑，别改）────────────────────────────────────
//! ① **必做态措辞，不用禁止态**。依据 `judge/src/lib.rs:2187` 的实测：
//!    禁止态条款在长 prompt 里会衰减，必做态不会。「不要输出 X」要写成
//!    「按 Y 的格式给出」并配正例。反例集中在最后一段 —— 模型对末位最敏感。
//! ② **不复用 `ANSWER_STYLE_SPEC`**（`judge/src/lib.rs:2155`）。它第 1 条要求
//!    「首句定调，主语就是被圈选的概念」，对翻译是反的；而它是**追加式注入**，
//!    没有「替换某一条」的接缝，改它等于改全部讲解的观感。
//! ③ **T3 用编号行，不用 JSON**。`JUDGE_OUTPUT_MAX_TOKENS = 4096`
//!    （`judge/src/lib.rs:2774`）：长文译文本就几千 token，JSON 被截断就
//!    整块报废；编号行可以流式解析、可以只重试缺的那几句。

use crate::lang::{Tier, WORD_MAX_WORDS};

/// 长文分批的字符预算。
///
/// `PROMPT_MAX_CHARS = 9000` 是**整条 prompt** 的上限，长文按 3000 字符一批：
/// 留出三分之二给「已定术语表 + 输出要求」，而且小批失败重试的代价低得多。
pub const LANG_BATCH_CHARS: usize = 3000;

/// 语言卡输出标记。
///
/// 与 `[KMP_SUGGEST]` 并列存在，不复用它 —— `AiSuggestions` 那 7 个字段
/// （verdict / index / quote / followups / code / ...）与语言卡**零重叠**，
/// 硬塞进去等于让两套语义挤一个结构，将来谁改谁都要先读懂另一半。
pub const KMP_LANG_MARKER: &str = "[KMP_LANG]";

/// 三套模板共用的骨架：角色行 → 输入 → 硬约束 → 输出格式 → 反例。
///
/// 把输入放在最前面而不是最后：模型对**末位**敏感，末位要留给反例
/// （见纪律 ①）。输入太长时（长文），反例段会被截掉的概率更高，
/// 但长文的约束本来就是「恰好 N 行」，不依赖反例。
fn assemble(role: &str, input: &str, rules: &str, format: &str, counter: &str) -> String {
    let mut s = String::new();
    s.push_str(role);
    s.push_str("\n\n【输入】\n");
    s.push_str(input);
    s.push_str("\n\n【硬约束】\n");
    s.push_str(rules);
    s.push_str("\n\n【输出格式】\n");
    s.push_str(format);
    if !counter.is_empty() {
        s.push_str("\n\n【错误示范】\n");
        s.push_str(counter);
    }
    s
}

/// T1 · 词条。照 `提示词模板.md` §2.1 逐字搬。
pub fn word_prompt(selection: &str) -> String {
    let role = "你是一部英汉词典。用户在阅读中划出了一个词或短语，请给出词典级信息。";

    let rules = format!(
        "1. headword 只写这个词本身：原样照抄、保留原有大小写、不加引号、不加句号、\n\
         动词不加 to（除非原词就带 to）。\n\
         \n\
         2. phonetic 给英式 uk 与美式 us 两个音标，用 IPA、前后带斜杠。\n\
         **没把握就整项给 null** —— 宁可没有音标，也不要给一个错的：用户会照着念。\n\
         拿不准时给 null 是对的，界面会整行不渲染，不会显示\"暂无\"。\n\
         \n\
         3. senses 按词性分组，每个词性一条：\n\
         先给词性缩写（n. / v. / adj. / adv. / prep. / phr. / abbr.），再给中文释义。\n\
         释义要具体到能直接替换进句子，一条说清一个义项。\n\
         \n\
         4. mnemonic **必须给拆解路径**：词根词缀 / 词源 / 形近对比，任选其一，\n\
         并写清是怎么拆、怎么推出来的。确实没有可靠助记时给 null。\n\
         \n\
         **谐音可以用**，但要写清谐音对应哪几个音，否则用户看不懂钩子挂在哪。\n\
         **谐音单独放进 mnemonicHook 字段，不要塞进 mnemonic。**\n\
         界面把两者分成两块显示（词源青绿、谐音琥珀），混在一条字符串里就分不开了。\n\
         \n\
         **两类助记的真伪要求不一样，不要混成一句：**\n\
         · 词源类（词根词缀 / 同源词 / 形近对比）陈述语言事实，**必须是真的**。\n\
           编一个假词源比不给更糟 —— 用户会记一辈子错的，而且再也没法自己纠正。\n\
         · 谐音类陈述的是记忆钩子，不承担真伪，读音接近能勾住就行。\n\
         · 两者都有时可以都给：先说真实词源，再补谐音钩子。\n\
         \n\
         5. forms 按词性给，**给该词性真实存在的形式**：\n\
         · 动词 → 原形 / 过去式 / 过去分词 / 现在分词 / 第三人称单数（5 项）\n\
         · 名词 → 复数（不规则照实写，child → children）\n\
         · 形容词 → 比较级 / 最高级（本身无比较级时写\"无比较级\"）\n\
         · 其它词性 → 给空数组，不要凑数\n\
         \n\
         6. examples **恰好 3 条**，每条含 en / zh / tag。\n\
         · en 要像真实语料（新闻、小说、技术文档里会出现的句子）。\n\
         · zh 是这句的译文，要通顺，不要逐词硬译。\n\
         · tag 说明这条演示什么，从这六个里挑：时态 / 搭配 / 语域 / 从句 / 被动 / 否定。\n\
         三条要**覆盖不同的 tag**，不要三条都是\"搭配\"。\n\
         \n\
         7. collocations 给 2~4 个高频搭配，原样词组，不带解释。\n\
         \n\
         8. confusables 给易混词，**并注明差在哪**（近义 / 反义 / 形近 / 语域不同）。\n\
         \n\
         9. level 给一个难度标签：CEFR 等级（如 \"CEFR B2\"）或考试标签（\"考研\" / \"雅思\" / \"托福\"）。\n\
         给一个就够，不确定给 null。\n\
         \n\
         10. 如果输入其实**不是词条**（是句子、习语、或一整段），照常按上面的字段给信息，\n\
         但把 kind 如实回报成 \"sentence\" 或 \"passage\"。界面会按 kind 换渲染形态，\n\
         判错了也不影响正确性。"
    );

    let format = format!(
        "正文留空。另起一行输出标记，紧跟着一个 JSON 对象，不要代码围栏、不要注释、不要多余字段：\n\n\
         {KMP_LANG_MARKER}\n\
         {{\"kind\":\"word\",\"headword\":\"…\",\"phonetic\":{{\"uk\":\"/…/\",\"us\":\"/…/\"}},\
         \"senses\":[{{\"pos\":\"adj.\",\"def\":\"…\",\"note\":null}}],\
         \"mnemonic\":\"…\",\"mnemonicHook\":null,\
         \"forms\":[{{\"label\":\"副词\",\"value\":\"…\"}}],\
         \"examples\":[{{\"en\":\"…\",\"zh\":\"…\",\"tag\":\"时态\"}}],\
         \"collocations\":[\"…\"],\"confusables\":[\"… — 差在哪\"],\"level\":\"CEFR B2\"}}"
    );

    let counter = "✗ phonetic 用字母拼读冒充 IPA：\"/in-VIT-uh-bul/\"\n\
                   ✗ 释义靠近义词堆砌：\"不可避免的，必然的，免不了的\"（等于没解释）\n\
                   ✗ 助记说空话：\"可以通过联想来记忆这个词\"\n\
                   ✗ 助记只说来源不给词根：\"源自拉丁语\"\n\
                   ✗ 易混词只给词名不说明差异：\"unavoidable\"\n\
                   ✗ 谐音与词源混成一句：\"ambulance 谐音'俺不能死'，源自拉丁语 ambulare（行走）\"\n\
                   ✓ 拆解路径要长这样：\"in-（不）+ evit（避开，与 evade 的 ev- 同源）+ -able（可…的）\n\
                   → 不可避开的 ⇒ 必然发生的\"\n\
                   ✓ 谐音要标出对应哪几个音：\"谐音'俺不能死'（am-bu-lance → 俺-不-能-死）⇒ 救护车\"";

    assemble(role, selection, &rules, &format, counter)
}

/// T2 · 句子。照 `提示词模板.md` §3.1 逐字搬。
pub fn sentence_prompt(selection: &str) -> String {
    let role = "用户划出了一句或一小段英语。请给出翻译与语域判断。";

    let rules = "1. literal 是**直译**：贴着原句的语序和结构走，让用户看见语法骨架。\n\
                 允许不通顺——它的用途是让用户对照原文看清\"哪块对哪块\"。\n\
                 idiomatic 是**意译**：地道的中文说法，像中文母语者本来就会这么说。\n\
                 两者都必须给，不许只给一个。\n\
                 \n\
                 2. register 三件套，**一条都不能少**：\n\
                 \n\
                 · label —— 只许取这六个之一，原样写英文小写：\n\
                 formal / neutral / colloquial / slang / archaic / technical\n\
                 \n\
                 · evidence —— **必须引用原句里的具体词或语法结构**：\n\
                 用了哪个词（而不是哪个同义词）、什么语态、有没有缩写、有没有俚语、有没有古旧用法。\n\
                 \n\
                 · variant —— 给**同一意思的另一种语域说法**，要能直接拿去用（完整句子，不是片段）。\n\
                 \n\
                 3. scene 用一句话说**什么场合会用到这句话**：\n\
                 合同 / 会议纪要 / 邮件 / 日常聊天 / 学术论文 / 客服话术 / 新闻通稿 …\n\
                 \n\
                 4. pattern 只在有值得记的句式或固定搭配时给，格式为：\n\
                 \"结构 = 意思（语域）\"，如 \"as per + 名词 = 按照（公文）\"。\n\
                 没有就给 null。\n\
                 \n\
                 5. note 只在有**习语、双关、语法陷阱**时给，最多一条。\n\
                 要说清\"错在哪、正确的说法是什么\"，给一个反例。\n\
                 不要写成语法课——罗列三条以上规则的 note 一律删成一条。\n\
                 \n\
                 6. 中文译文不要出现\"这句话的意思是\"\"本句表达了\"\"作者在这里\"这类解释性开头，\n\
                 直接给译文本身。";

    let format = format!(
        "正文留空。另起一行输出标记，紧跟着一个 JSON 对象：\n\n\
         {KMP_LANG_MARKER}\n\
         {{\"kind\":\"sentence\",\"literal\":\"…\",\"idiomatic\":\"…\",\
         \"register\":{{\"label\":\"formal\",\"evidence\":\"…\",\"variant\":\"…\"}},\
         \"scene\":\"…\",\"pattern\":\"…或 null\",\"note\":\"…或 null\"}}"
    );

    let counter = "✗ evidence 说空话：\"这是书面表达\"（零信息，用户自己看也知道）\n\
                   ✗ evidence 说空话：\"用词比较正式，句式完整\"（同上）\n\
                   ✗ 只给意译不给直译\n\
                   ✗ 译文写成解释：\"这句话的意思是会议将在九点开始\"\n\
                   ✗ note 写成语法课，罗列四五条规则\n\
                   ✓ evidence 要能落到具体词：\"用了 commence 而非 start；as per 是公文固定搭配；\n\
                   且为被动语态 it was commenced，不点明谁开的会\"";

    assemble(role, selection, rules, &format, counter)
}

/// 拼长文输入：把切好的句子编号。
///
/// 编号从 1 起、用 `N. ` 前缀。为什么不用「原文 + 译文」混排喂进去：
/// 模型会把译文当成原文的一部分接着翻。给编号它才知道「第几句」是边界。
pub fn numbered_source(sents: &[String]) -> String {
    let mut s = String::new();
    for (i, one) in sents.iter().enumerate() {
        if i > 0 {
            s.push('\n');
        }
        s.push_str(&format!("{}. {}", i + 1, one.trim()));
    }
    s
}

/// 前批已定的术语表。第一批传空切片，返回空串（不留一个空的【已定术语】标题 ——
/// 空标题会让模型以为「这一批本来有术语但没给」，进而自己编）。
pub fn glossary_block(terms: &[(String, String)]) -> String {
    if terms.is_empty() {
        return String::new();
    }
    let mut s = String::from("【已定术语】（前几批已经译过的词，本批必须沿用）\n");
    for (i, (k, v)) in terms.iter().enumerate() {
        if i > 0 {
            s.push_str("    ");
        }
        s.push_str(k);
        s.push_str(" = ");
        s.push_str(v);
    }
    s
}

/// T3 · 长文对照。照 `提示词模板.md` §4.1 逐字搬。
pub fn passage_prompt(sents: &[String], terms: &[(String, String)]) -> String {
    let n = sents.len();
    let role = format!("用户在阅读长文，需要逐句对照。原文已由系统切好句，共 {n} 句。");

    let rules = format!(
        "1. **恰好 {n} 行**。不许合并句子、不许拆分句子、不许增删编号、不许跳号。\n\
         某一句实在译不出来，该行写 [未译] 占住编号 —— **跳过一行会让后面全部错位**。\n\
         \n\
         2. 每行只写译文本身。不要原文、不要译注、不要\"这句的意思是\"、\n\
         不要括号补充说明、不要加粗、不要 markdown。\n\
         \n\
         3. 术语全文统一：同一个词在全文用同一个译法。\n\
         如果【已定术语】里给了词，必须照它译，不许换说法。\n\
         \n\
         4. 人名地名按通行译法（Trump → 特朗普）；无通行译法的保留原文，不自行音译。\n\
         \n\
         5. 译文要像中文原文，不要英文语序的中文。\n\
         长定语拆成短句，被动转主动，多余的代词省掉。\n\
         \n\
         6. 编号行之后另起一段【生词】，列出原文里**非母语读者可能不认识的词**，\n\
         每行写「原词 = 中文释义」，最多 12 行。选词标准：专业术语、书面/正式用词、\n\
         短语动词、固定搭配。不要列 the/make/take 这类高频词，不要列人名地名。\n\
         生词给不出释义就整行不写 —— 只写「原词 =」不写释义，等于没给。"
    );

    let format = "先输出编号行，编号与原文一一对应；然后另起一段输出生词表。\n\
                  正文之外不要任何文字：\n\n\
                  1. 第一句的译文\n\
                  2. 第二句的译文\n\
                  …\n\
                  \n\
                  【生词】\n\
                  slippage = 滑期、延误\n\
                  commence = 开始（正式）";

    let counter = "✗ 合并两句成一行（后面全部错位）\n\
                   ✗ 跳过译不出的句子（编号会断）\n\
                   ✗ 每行带上原文\n\
                   ✗ 生词只写「slippage =」不给释义\n\
                   ✓ 译不出就写：3. [未译]";

    let mut input = numbered_source(sents);
    let gl = glossary_block(terms);
    if !gl.is_empty() {
        input.push_str("\n\n");
        input.push_str(&gl);
    }

    assemble(&role, &input, &rules, format, counter)
}

/// 按档位选提示词。**T3 需要句子切分，所以走单独入口**（[`passage_prompt`]）。
pub fn prompt_for(tier: Tier, selection: &str) -> String {
    match tier {
        Tier::Word => word_prompt(selection),
        // 本地判成长文但阶段 5 之前不该走到这里；真走到了就按句子处理 ——
        // 一张句子卡总比「什么都不给」好，而且 kind 自纠会让模型回报 passage。
        Tier::Sentence | Tier::Passage => sentence_prompt(selection),
    }
}

/// 把句子按字符预算聚合成批，**不切断任何一句**。
///
/// 为什么宁可留白也不切断：切断的一句会被译成两半，而编号是「一句一行」，
/// 两半会挤在一行里，语义直接崩。句子数量极少时（< 2 句）也照常返回一批。
pub fn batch_sentences(sents: &[String]) -> Vec<Vec<(usize, String)>> {
    let mut out: Vec<Vec<(usize, String)>> = Vec::new();
    let mut cur: Vec<(usize, String)> = Vec::new();
    let mut cur_chars = 0usize;
    for (i, s) in sents.iter().enumerate() {
        let n = s.chars().count();
        if !cur.is_empty() && cur_chars + n > LANG_BATCH_CHARS {
            out.push(std::mem::take(&mut cur));
            cur_chars = 0;
        }
        cur.push((i, s.clone()));
        cur_chars += n;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 词条卡的「提示输入」清洗：只去掉外围空白与包裹引号。
///
/// 不去掉内部换行：有词条是带空格的短语（`in terms of`），
/// 把 `\n` 变成空格是对的，把整串折成一行也一样 —— 这里统一折行。
pub fn clean_selection(text: &str) -> String {
    let t = text.trim();
    let t = t.trim_matches(|c: char| c == '"' || c == '\u{201c}' || c == '\u{201d}' || c == '\'');
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 一个词条最多几个单词（供提示词自检与日志用，值来自 [`crate::lang`]）。
pub fn word_limit() -> usize {
    WORD_MAX_WORDS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_prompt_has_all_ten_rules() {
        let p = word_prompt("inevitable");
        for n in 1..=10 {
            assert!(p.contains(&format!("\n{n}. ")), "缺第 {n} 条硬约束");
        }
        assert!(p.contains(KMP_LANG_MARKER), "缺输出标记");
        assert!(p.contains("inevitable"), "输入没被贴进去");
        // 必做态纪律：不能出现「不要输出」这类禁止态开头
        assert!(!p.contains("不要输出"), "出现了禁止态措辞，会衰减");
    }

    #[test]
    fn word_prompt_orders_counter_examples_last() {
        let p = word_prompt("inevitable");
        let rules_at = p.find("【硬约束】").unwrap();
        let format_at = p.find("【输出格式】").unwrap();
        let counter_at = p.find("【错误示范】").unwrap();
        assert!(rules_at < format_at && format_at < counter_at, "反例必须在最后（末位权重最高）");
    }

    #[test]
    fn word_prompt_keeps_homophone_separate() {
        let p = word_prompt("ambulance");
        assert!(p.contains("mnemonicHook"), "谐音字段名必须出现在格式里");
        assert!(
            p.contains("谐音单独放进 mnemonicHook 字段"),
            "必须明确要求谐音与词源分字段，否则两件事会被混成一句"
        );
    }

    #[test]
    fn sentence_prompt_requires_both_translations() {
        let p = sentence_prompt("The meeting was commenced at nine.");
        assert!(p.contains("两者都必须给，不许只给一个"));
        for label in ["formal", "neutral", "colloquial", "slang", "archaic", "technical"] {
            assert!(p.contains(label), "语域闭集缺 {label}");
        }
        assert!(p.contains("evidence"), "缺依据字段");
        assert!(p.contains("【错误示范】"));
    }

    #[test]
    fn passage_prompt_counts_sentences_exactly() {
        let sents: Vec<String> = vec!["One.".into(), "Two.".into(), "Three.".into()];
        let p = passage_prompt(&sents, &[]);
        assert!(p.contains("共 3 句"));
        assert!(p.contains("**恰好 3 行**"));
        assert!(p.contains("1. One."), "编号从 1 起");
        assert!(p.contains("3. Three."));
        assert!(p.contains("[未译]"), "必须给占位写法");
        // 第一批没有术语时不能留空标题
        assert!(!p.contains("【已定术语】（"), "空术语表不该出现标题");
    }

    #[test]
    fn passage_prompt_injects_glossary_from_second_batch() {
        let sents = vec!["One.".to_string()];
        let terms = vec![("commence".to_string(), "开始".to_string())];
        let p = passage_prompt(&sents, &terms);
        assert!(p.contains("【已定术语】"));
        assert!(p.contains("commence = 开始"));
    }

    #[test]
    fn batching_never_splits_a_sentence() {
        // 每句 1000 字符、共 7 句 ⇒ 每批最多 3 句（3000 预算）
        let sents: Vec<String> = (0..7).map(|i| format!("{}x", i).repeat(500)).collect();
        let batches = batch_sentences(&sents);
        let total: usize = batches.iter().map(|b| b.len()).sum();
        assert_eq!(total, 7, "所有句子都必须出现在某一批里");
        for b in &batches {
            let chars: usize = b.iter().map(|(_, s)| s.chars().count()).sum();
            assert!(chars <= LANG_BATCH_CHARS, "单批超预算：{chars}");
        }
        // 顺序不能乱：批内下标必须递增且与原文一致
        let mut seen: Vec<usize> = Vec::new();
        for b in &batches {
            for (i, _) in b {
                seen.push(*i);
            }
        }
        assert_eq!(seen, (0..7).collect::<Vec<usize>>());
    }

    #[test]
    fn batching_handles_single_oversize_sentence() {
        // 单句超预算也必须自成一批（不能死循环、不能丢）
        let big = "a".repeat(LANG_BATCH_CHARS + 500);
        let batches = batch_sentences(&[big.clone(), "small".to_string()]);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].len(), 1);
        assert_eq!(batches[1].len(), 1);
    }

    #[test]
    fn batching_empty_is_empty() {
        assert!(batch_sentences(&[]).is_empty());
    }

    #[test]
    fn clean_selection_strips_wrapping_noise() {
        assert_eq!(clean_selection("  inevitable \n"), "inevitable");
        assert_eq!(clean_selection("\"inevitable\""), "inevitable");
        assert_eq!(clean_selection("\u{201c}give up\u{201d}"), "give up");
        assert_eq!(clean_selection("in  terms\n of"), "in terms of");
    }

    #[test]
    fn prompt_for_routes_by_tier() {
        assert!(prompt_for(Tier::Word, "inevitable").contains("词典"));
        assert!(prompt_for(Tier::Sentence, "I love you").contains("语域判断"));
        // 阶段 5 之前 Passage 走句子模板；这条锁住「不会 panic / 不会返回空串」
        let p = prompt_for(Tier::Passage, "some text");
        assert!(!p.is_empty());
    }
}
