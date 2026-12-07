//! 模型输出 → [`LangCard`] 的解析（2026-12-07 · 阶段 2/3/5）。
//!
//! ── 为什么这里全是纯函数 ───────────────────────────────────────────────────
//! 解析是这个链路里**唯一能离线复现的失败点**：模型每次回的东西都不一样，
//! 但「截断的 JSON」「回抄了提示词标题」「kind 拼错」「音标给了空串」这四类
//! 形态是稳定的。把它们抽成纯函数，才能用单测把行为钉死 —— 否则每次
//! 线上出问题都只能靠「再圈一次看看」。
//!
//! ── 三条不做的事 ───────────────────────────────────────────────────────────
//! ① **不修补内容**：字段缺失就是缺失，不猜、不补、不落默认值。空着是诚实的，
//!    猜错是要用户记一辈子的。
//! ② **不吞整卡**：JSON 解析失败时返回错误（附原文尾巴），由调用方决定
//!    显示什么 —— 静默返回 `None` 会让界面变成空白气泡，最难排查。
//! ③ **不重写 judge 的解析器**：`parse_ai_suggestions` 服务的是讲解卡，
//!    这里服务的是语言卡，两者共用标记格式但字段零重叠。

use crate::lang::{LangCard, PassageCard, Pair, Phonetic, Register, SentenceCard, WordCard};

/// 语言卡解析失败的原因。**要能直接展示给用户**（不能只写 `Err(String::from("bad"))`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// 输出里没有 `[KMP_LANG]` 标记 —— 模型没按格式回。
    NoMarker,
    /// 有标记但后面没有 `{`。
    NoJson,
    /// JSON 不合法（截断、字段类型不对、多了多余字符）。
    BadJson(String),
}

impl ParseError {
    /// 给界面看的一句话。**不出现技术术语**（用户不该看到 `serde_json` 字样）。
    pub fn user_message(&self) -> &'static str {
        match self {
            ParseError::NoMarker | ParseError::NoJson => "模型没有按语言卡的格式回答",
            ParseError::BadJson(_) => "语言卡内容不完整（可能被长度限制截断）",
        }
    }

    /// 给日志看的细节。
    pub fn detail(&self) -> String {
        match self {
            ParseError::NoMarker => "no [KMP_LANG] marker".into(),
            ParseError::NoJson => "marker present but no '{'".into(),
            ParseError::BadJson(e) => format!("bad json: {e}"),
        }
    }
}

/// 从一个字符串的**第一个 `{`** 起做大括号配平截取。
///
/// ⚠ 这是 `judge/src/lib.rs:1762` 同名函数的**本地副本**。为什么复制而不是
/// 改成 `pub`：那个函数在 judge crate 里是 `fn`（私有），提升可见性会把
/// 「judge 的解析细节」变成跨 crate 的公开契约，而语言卡其实只需要
/// 「配平截一个对象」这一件事。20 行代码换掉一个不该有的耦合，划算。
/// 两边的行为必须保持一致，改动时请同步。
fn balance_json_object(from: &str) -> Option<String> {
    let open = from.find('{')?;
    let mut depth = 0i32;
    let mut end = from.len();
    let mut in_str = false;
    let mut iter = from[open..].char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        if in_str {
            if c == '\\' {
                let _ = iter.next();
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = open + i + c.len_utf8();
                    break;
                }
            }
            _ => {}
        }
        // 长文 JSON 可能上万字符，这里的上限只防「模型输出跑飞」，
        // 不用于截断正常内容 —— 语言卡最长见过约 6KB。
        if i > 20000 {
            break;
        }
    }
    Some(from[open..end].to_string())
}

/// 剥掉标记前的正文。正文对语言卡**没有用**（模板要求「正文留空」），
/// 但模型常常还是会写一句「好的，以下是……」—— 直接丢弃。
pub fn strip_marker<'a>(full: &'a str, marker: &str) -> Option<&'a str> {
    let idx = full.find(marker)?;
    Some(&full[idx + marker.len()..])
}

/// 模型有时会把 `[KMP_LANG]` 包在代码围栏里。剥掉围栏再解析。
fn strip_fence(s: &str) -> &str {
    let t = s.trim_start();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).unwrap_or(t);
    let t = t.trim_start_matches(|c: char| c == '\n' || c == '\r');
    // 结尾的 ``` 在配平截取后本来就不会出现，但先兜一手
    let t = t.trim_end();
    t.strip_suffix("```").unwrap_or(t).trim_end()
}

/// 只留**第一个 JSON 对象**（配平截取），把后面的解释性文字扔掉。
fn extract_object(s: &str) -> Option<String> {
    balance_json_object(strip_fence(s))
}

/// 反序列化后做「结构性规整」：只降级、不捏造。
fn normalize_card(card: LangCard) -> LangCard {
    match card {
        LangCard::Word(mut w) => {
            w.headword = w.headword.trim().to_string();
            w.phonetic = w.phonetic.and_then(Phonetic::normalized);
            w.mnemonic = non_empty(w.mnemonic);
            w.mnemonic_hook = non_empty(w.mnemonic_hook);
            w.level = non_empty(w.level).and_then(|l| normalize_level(&l));
            // 释义里词性为空的条目没法排版（左列 42px 会塌成 0），丢掉。
            w.senses.retain(|s| !s.def.trim().is_empty());
            // examples 模板要求恰好 3 条；多给的不渲染会浪费排版空间，
            // 少给的照实显示（不造假补第 2、3 条）。
            w.examples.retain(|e| !e.en.trim().is_empty());
            w.examples.truncate(3);
            w.collocations.retain(|c| !c.trim().is_empty());
            w.confusables.retain(|c| !c.trim().is_empty());
            LangCard::Word(w)
        }
        LangCard::Sentence(mut s) => {
            s.literal = s.literal.trim().to_string();
            s.idiomatic = s.idiomatic.trim().to_string();
            s.register = s.register.and_then(normalize_register);
            s.scene = non_empty(s.scene);
            s.pattern = non_empty(s.pattern);
            s.note = non_empty(s.note);
            LangCard::Sentence(s)
        }
        LangCard::Passage(mut p) => {
            p.pairs.retain(|x| !x.src.trim().is_empty());
            p.glossary.retain(|g| !g.term.trim().is_empty());
            p.level = non_empty(p.level).and_then(|l| normalize_level(&l));
            LangCard::Passage(p)
        }
    }
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// 难度等级归一。模型实测会写出 `CEEF B2` 这种拼写错误（真值是 `CEFR`）——
/// 界面上那颗徽章是「一眼看到的标签」，错一个字比不显示更糟，所以这里只认
/// `A1..C2` 与 `CEFR Bn` 两种形态，其余一律返回 `None`（不显示，而不是显示错的）。
fn normalize_level(raw: &str) -> Option<String> {
    let up = raw.trim().to_uppercase();
    // 直接是 CEFR 档位（`B2` / `A1`）
    if up.len() == 2 && up.starts_with(['A', 'B', 'C']) && up.ends_with(['1', '2']) {
        return Some(up);
    }
    // `CEFR B2` / `CEEF B2` / `CEFR-B2`：认前缀不规范，但后缀必须是合法档位。
    let tail: String = up
        .chars()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if tail.starts_with(['A', 'B', 'C']) && tail.ends_with(['1', '2']) {
        return Some(tail);
    }
    None
}

/// 语域标签归一到闭集。**闭集外的标签降级为 `neutral`** ——
/// 前端只有六个徽章配色，来了第七个值会渲染成没有背景色的裸文字。
fn normalize_register(mut r: Register) -> Option<Register> {
    r.label = r.label.trim().to_lowercase();
    if !crate::lang::REGISTER_LABELS.contains(&r.label.as_str()) {
        r.label = "neutral".to_string();
    }
    r.evidence = r.evidence.trim().to_string();
    r.variant = non_empty(r.variant);
    if r.evidence.is_empty() {
        // 依据是语域判断的全部价值所在（模板硬约束 2）。没有依据就没有判断。
        return None;
    }
    Some(r)
}

/// 解析词条/句子/长文卡。`expected` 用于「模型没给 kind 时怎么认」。
pub fn parse_lang_card(full: &str) -> Result<LangCard, ParseError> {
    parse_lang_card_with(full, crate::lang::prompt::KMP_LANG_MARKER, None)
}

/// 同 [`parse_lang_card`]，但可指定标记与「模型漏了 kind 时的默认档」。
///
/// 默认档的用处：T1 模板允许模型把 kind 改成 sentence/passage，但反过来
/// T2/T3 的输入若被模型判成词条，界面上就是一张词条卡 —— 这时按**本地档位**
/// 兜底比按 `Word` 兜底更接近用户预期。
pub fn parse_lang_card_with(
    full: &str,
    marker: &str,
    fallback: Option<crate::lang::Tier>,
) -> Result<LangCard, ParseError> {
    let tail = strip_marker(full, marker).ok_or(ParseError::NoMarker)?;
    let json_txt = extract_object(tail).ok_or(ParseError::NoJson)?;

    // 先按带 kind 的形态解析。失败时再看是不是「漏了 kind」——
    // 两种情况要分开报错，不然「模型输出被截断」会被误判成「格式不对」。
    match serde_json::from_str::<LangCard>(&json_txt) {
        Ok(c) => return Ok(normalize_card(c)),
        Err(first_err) => {
            if let Some(tier) = fallback {
                if let Some(c) = parse_without_kind(&json_txt, tier) {
                    return Ok(normalize_card(c));
                }
            }
            return Err(ParseError::BadJson(format!(
                "{first_err}; tail={}",
                tail_of(&json_txt, 160)
            )));
        }
    }
}

fn tail_of(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= n {
        return s.replace('\n', " ");
    }
    let start = c.len() - n;
    format!("…{}", c[start..].iter().collect::<String>().replace('\n', " "))
}

/// 「漏了 kind」的兜底：按目标档位挑一个结构去反序列化。
fn parse_without_kind(json: &str, tier: crate::lang::Tier) -> Option<LangCard> {
    use crate::lang::Tier;
    match tier {
        Tier::Word => serde_json::from_str::<WordCard>(json).ok().map(LangCard::Word),
        Tier::Sentence => serde_json::from_str::<SentenceCard>(json)
            .ok()
            .map(LangCard::Sentence),
        Tier::Passage => serde_json::from_str::<PassageCard>(json)
            .ok()
            .map(LangCard::Passage),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 长文：编号行（T3 专用，不是 JSON）
// ─────────────────────────────────────────────────────────────────────────

/// 长文解析结果。`missed` 是「译文缺失的行号（0 基）」，供调用方重试。
#[derive(Debug, Clone, PartialEq)]
pub struct PassageParse {
    pub pairs: Vec<Pair>,
    /// 缺译的行下标（0 基）。空表示全部译出。
    pub missed: Vec<usize>,
    /// 模型回的行数与期望不符时为 `Some((期望, 实际))`。
    pub count_mismatch: Option<(usize, usize)>,
}

/// 解析编号行。`srcs` 是原始句子（**顺序与编号一一对应**）。
///
/// ── 为什么用编号行而不是 JSON ──────────────────────────────────────────────
/// `JUDGE_OUTPUT_MAX_TOKENS = 4096`：长文译文本就几千 token，JSON 一旦被截断
/// 就是**整块报废**（连前 3 句都拿不回来）。编号行可以边流边解析，
/// 缺第 5 句只影响第 5 句。
///
/// ── 三级容错 ──────────────────────────────────────────────────────────────
/// ① 按编号填（模型乱序也能对）；
/// ② 没有编号的行按出现顺序补空位（模型忘了写编号是常见形态）；
/// ③ 仍然缺的记进 `missed`，交给调用方**单独重试那几句**。
pub fn parse_passage(srcs: &[String], full: &str) -> PassageParse {
    let mut dst: Vec<Option<String>> = vec![None; srcs.len()];

    for line in full.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // 生词表从这里开始 —— **必须在此收口**。
        // 上一版没有这一句：`slippage = 滑期` 这类行会被当成「无编号译文」
        // 填进第一个空槽位，用户看到第 2 句的译文是「commence = 开始（正式）」。
        if is_glossary_head(line) {
            break;
        }
        // 带编号：`3. xxx` / `3、xxx` / `3) xxx` / `3：xxx`
        if let Some((n, body)) = split_numbered(line) {
            if n >= 1 && n <= srcs.len() && dst[n - 1].is_none() {
                dst[n - 1] = Some(clean_dst(body));
            }
            continue;
        }
        // 没有「=」的行才可能是译文。带「=」又不带编号的，是生词表漏了标题的情况。
        if line.contains(" = ") || line.contains('=') {
            continue;
        }
        // 不带编号：补第一个空位。放在这里而不是「按行号对齐」，
        // 是因为模型漏编号时通常是整批都漏，按顺序补才不错位。
        if let Some(slot) = dst.iter_mut().find(|d| d.is_none()) {
            *slot = Some(clean_dst(line));
        }
    }

    let mut missed = Vec::new();
    let pairs: Vec<Pair> = srcs
        .iter()
        .enumerate()
        .map(|(i, src)| {
            let d = dst[i].as_deref().map(str::trim).filter(|s| !s.is_empty());
            // `[未译]` 是模板要求的占位：模型照做了，所以它不是「重试对象」。
            let d = match d {
                Some("[未译]") | Some("[未译]。" ) => None,
                other => other.map(|s| s.to_string()),
            };
            if d.is_none() {
                missed.push(i);
            }
            Pair {
                src: src.trim().to_string(),
                dst: d,
            }
        })
        .collect();

    let actual = pairs.iter().filter(|p| p.dst.is_some()).count();
    let count_mismatch = if actual == srcs.len() {
        None
    } else {
        Some((srcs.len(), actual))
    };

    PassageParse {
        pairs,
        missed,
        count_mismatch,
    }
}

/// `"12. 译文"` → `(12, "译文")`。识别 `1.` / `1、` / `1)` / `1：` 四种分隔。
fn split_numbered(line: &str) -> Option<(usize, &str)> {
    let mut num = String::new();
    let mut rest = "";
    let mut chars = line.char_indices();
    for (i, c) in chars.by_ref() {
        if c.is_ascii_digit() && num.len() < 4 {
            num.push(c);
            continue;
        }
        // 编号后必须紧跟分隔符，否则 `2024. 年` 会被当成编号
        if matches!(c, '.' | '、' | ')' | '：' | ':') && !num.is_empty() {
            rest = &line[i + c.len_utf8()..];
            break;
        }
        return None;
    }
    if num.is_empty() || rest.is_empty() {
        return None;
    }
    num.parse::<usize>().ok().map(|n| (n, rest))
}

/// 去掉译文两侧的引号与 markdown 强调。**不动内容**。
fn clean_dst(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix("**").and_then(|x| x.strip_suffix("**")).unwrap_or(t);
    let t = t.trim();
    let t = t
        .trim_matches(|c: char| c == '"' || c == '\u{201c}' || c == '\u{201d}')
        .trim();
    t.to_string()
}

/// 生词表标题行：`【生词】` / `生词：` / `生词表` / `Glossary`。
///
/// 认四种写法而不是一种，是因为模型会随手换：`【生词】` 是模板给的，
/// 但它也常回 `生词：` 或直接 `Glossary`。**多认几种没有代价**（这几种
/// 都不可能是一句正常译文），漏认一种就多一句译文被生词吃掉。
fn is_glossary_head(line: &str) -> bool {
    let l = line.trim().trim_end_matches(['：', ':']).trim();
    let l = l.trim_start_matches('【').trim_end_matches('】');
    matches!(l, "生词" | "生词表" | "生词列表" | "Glossary" | "glossary")
}

/// 解析生词表：`slippage = 滑期、延误` → `[("slippage", "滑期、延误")]`。
///
/// ── 为什么允许 `=` 之外的三种分隔 ──────────────────────────────────────────
/// 模板写的是 `=`，但模型会回 `slippage：滑期` / `slippage — 滑期`。
/// 这不影响正确性（三种都是「词 → 释义」），硬要求 `=` 只会让整张生词表丢掉。
///
/// ── 为什么没有释义就丢掉 ────────────────────────────────────────────────
/// 只写「原词 =」的行对用户零价值，而一个只有英文没有中文的胶囊
/// 看起来像功能坏了。**宁可不给，也不给半行。**
pub fn parse_glossary(full: &str) -> Vec<crate::lang::Gloss> {
    let mut out: Vec<crate::lang::Gloss> = Vec::new();
    let mut in_block = false;
    for line in full.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if is_glossary_head(line) {
            in_block = true;
            continue;
        }
        // 编号行是译文，**永远不是生词** —— 先排掉它，否则译文里带个冒号
        // （「他说：这事明天再谈」）就会被当生词吃掉。
        if split_numbered(line).is_some() {
            continue;
        }
        if !in_block {
            // 没进生词段时只认强形态：等号分隔，且词目是纯 ASCII 词。
            // 冒号/破折号在正文里太常见，不能用来判标题缺失的情况。
            if !is_strong_entry(line) {
                continue;
            }
        }
        if let Some((term, zh)) = split_entry(line) {
            if out.iter().any(|g| g.term == term) {
                continue;
            }
            out.push(crate::lang::Gloss { term, zh });
            if out.len() >= 12 {
                break;
            }
        }
    }
    out
}

/// 强形态：`term = 释义`，且 term 形如一个英文词/短语。
fn is_strong_entry(line: &str) -> bool {
    match line.split_once('=') {
        Some((a, b)) => {
            let a = a.trim().trim_matches('*').trim();
            !a.is_empty()
                && !b.trim().is_empty()
                && a.chars().any(|c| c.is_ascii_alphabetic())
                && !a.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        }
        None => false,
    }
}


/// 一行生词 → `(词, 释义)`。给不出释义返回 `None`。
fn split_entry(line: &str) -> Option<(String, String)> {
    // 去掉可能的列表符号与加粗
    let t = line
        .trim_start_matches(['-', '*', '•', '·'])
        .trim()
        .trim_matches('*')
        .trim();
    let (term, zh) = if let Some((a, b)) = t.split_once('=') {
        (a, b)
    } else if let Some((a, b)) = t.split_once('：') {
        (a, b)
    } else if let Some((a, b)) = t.split_once(" — ") {
        (a, b)
    } else {
        return None;
    };
    let term = term.trim().trim_matches('*').trim();
    let zh = zh.trim().trim_matches('*').trim();
    if term.is_empty() || zh.is_empty() {
        return None;
    }
    // 词目必须是英文（或英文短语）。含中日韩字符的行不是词目，是模型写歪了。
    if !term.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    if term.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
        return None;
    }
    Some((term.to_string(), zh.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Tier;

    const MARK: &str = "[KMP_LANG]";

    fn word_json(body: &str) -> String {
        format!("{MARK}\n{body}")
    }

    #[test]
    fn parses_minimal_word_card() {
        let s = word_json(
            r#"{"kind":"word","headword":"inevitable","phonetic":{"uk":"/ɪnˈevɪtəbl/","us":"/ɪnˈevɪtəbl/"},"senses":[{"pos":"adj.","def":"不可避免的","note":null}],"mnemonic":"in-+evit+-able","mnemonicHook":null,"forms":[],"examples":[{"en":"War was inevitable.","zh":"战争不可避免。","tag":"搭配"}],"collocations":["an inevitable outcome"],"confusables":["unavoidable — 近义"],"level":"CEFR B2"}"#,
        );
        let c = parse_lang_card(&s).expect("应解析成功");
        match c {
            LangCard::Word(w) => {
                assert_eq!(w.headword, "inevitable");
                assert_eq!(w.phonetic.as_ref().unwrap().uk.as_deref(), Some("/ɪnˈevɪtəbl/"));
                assert_eq!(w.senses.len(), 1);
                assert_eq!(w.examples.len(), 1);
                assert_eq!(w.mnemonic.as_deref(), Some("in-+evit+-able"));
                assert!(w.mnemonic_hook.is_none());
            }
            other => panic!("应该是词条卡：{other:?}"),
        }
    }

    #[test]
    fn strips_fence_and_trailing_explanation() {
        let s = format!(
            "好的，以下是结果：\n{MARK}\n```json\n{{\"kind\":\"word\",\"headword\":\"x\",\"senses\":[],\"forms\":[],\"examples\":[],\"collocations\":[],\"confusables\":[]}}\n```\n希望有帮助！"
        );
        let c = parse_lang_card(&s).expect("应忽略围栏与尾注");
        assert!(matches!(c, LangCard::Word(_)));
    }

    #[test]
    fn empty_phonetic_strings_become_none() {
        let s = word_json(
            r#"{"kind":"word","headword":"x","phonetic":{"uk":"","us":"  "},"senses":[],"forms":[],"examples":[],"collocations":[],"confusables":[]}"#,
        );
        match parse_lang_card(&s).unwrap() {
            LangCard::Word(w) => assert!(w.phonetic.is_none(), "空串音标必须降级为 None"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn truncates_extra_examples_to_three() {
        let ex = r#"{"en":"a","zh":"甲","tag":"时态"},{"en":"b","zh":"乙","tag":"搭配"},{"en":"c","zh":"丙","tag":"语域"},{"en":"d","zh":"丁","tag":"从句"}"#;
        let s = word_json(&format!(
            r#"{{"kind":"word","headword":"x","senses":[],"forms":[],"examples":[{ex}],"collocations":[],"confusables":[]}}"#
        ));
        match parse_lang_card(&s).unwrap() {
            LangCard::Word(w) => assert_eq!(w.examples.len(), 3),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn sentence_register_normalized_to_closed_set() {
        let s = word_json(
            r#"{"kind":"sentence","literal":"会议在九点开始。","idiomatic":"会议九点开的。","register":{"label":"Informal","evidence":"用了 commence","variant":"We kicked off at nine."},"scene":"会议纪要","pattern":null,"note":null}"#,
        );
        match parse_lang_card(&s).unwrap() {
            LangCard::Sentence(c) => {
                assert_eq!(c.register.as_ref().unwrap().label, "neutral", "闭集外必须降级为 neutral");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn sentence_without_evidence_drops_register() {
        let s = word_json(
            r#"{"kind":"sentence","literal":"a","idiomatic":"b","register":{"label":"formal","evidence":"  ","variant":"c"}}"#,
        );
        match parse_lang_card(&s).unwrap() {
            LangCard::Sentence(c) => assert!(c.register.is_none(), "没有依据的语域判断应当整体丢掉"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn missing_kind_falls_back_to_expected_tier() {
        let s = word_json(
            r#"{"headword":"inevitable","senses":[],"forms":[],"examples":[],"collocations":[],"confusables":[]}"#,
        );
        let c = parse_lang_card_with(&s, MARK, Some(Tier::Word)).expect("按词条兜底");
        assert!(matches!(c, LangCard::Word(_)));
        // 不给兜底则报错
        assert!(parse_lang_card_with(&s, MARK, None).is_err());
    }

    #[test]
    fn reports_no_marker_and_no_json() {
        assert_eq!(parse_lang_card("完全不是语言卡").unwrap_err(), ParseError::NoMarker);
        assert_eq!(
            parse_lang_card(&format!("{MARK}\n这里没有花括号")).unwrap_err(),
            ParseError::NoJson
        );
    }

    #[test]
    fn truncated_json_is_reported_with_tail() {
        let s = word_json(r#"{"kind":"word","headword":"x","senses":[{"pos":"adj.""#);
        match parse_lang_card(&s).unwrap_err() {
            ParseError::BadJson(d) => assert!(d.contains("tail="), "要带原文尾巴便于排查：{d}"),
            other => panic!("应当报 BadJson：{other:?}"),
        }
    }

    // ── 长文编号行 ──────────────────────────────────────────────────────

    fn srcs() -> Vec<String> {
        vec![
            "One.".to_string(),
            "Two.".to_string(),
            "Three.".to_string(),
            "Four.".to_string(),
        ]
    }

    #[test]
    fn passage_parses_numbered_lines() {
        let r = parse_passage(&srcs(), "1. 一\n2. 二\n3. 三\n4. 四");
        assert!(r.missed.is_empty());
        assert!(r.count_mismatch.is_none());
        assert_eq!(r.pairs[2].dst.as_deref(), Some("三"));
    }

    #[test]
    fn passage_accepts_other_separators() {
        let r = parse_passage(&srcs(), "1、一\n2) 二\n3：三\n4. 四");
        assert!(r.missed.is_empty(), "四种分隔符都要认：{:?}", r.missed);
    }

    #[test]
    fn passage_fills_missing_numbers_in_order() {
        // 模型忘了写编号：按出现顺序补，不错位
        let r = parse_passage(&srcs(), "一\n二\n三\n四");
        assert!(r.missed.is_empty());
        assert_eq!(r.pairs[0].dst.as_deref(), Some("一"));
        assert_eq!(r.pairs[3].dst.as_deref(), Some("四"));
    }

    #[test]
    fn passage_marks_untranslated_and_missing() {
        let r = parse_passage(&srcs(), "1. 一\n2. [未译]\n4. 四");
        assert_eq!(r.missed, vec![1, 2], "第 2 句是占位、第 3 句整行缺失");
        assert_eq!(r.count_mismatch, Some((4, 2)));
    }

    #[test]
    fn passage_out_of_range_number_is_ignored() {
        let r = parse_passage(&srcs(), "1. 一\n2. 二\n3. 三\n4. 四\n99. 多出来的");
        assert!(r.missed.is_empty());
        assert_eq!(r.pairs.len(), 4, "越界编号不能撑大结果");
    }

    #[test]
    fn passage_strips_quotes_and_bold() {
        let r = parse_passage(&["a".into(), "b".into()], "1. **一**\n2. \u{201c}二\u{201d}");
        assert_eq!(r.pairs[0].dst.as_deref(), Some("一"));
        assert_eq!(r.pairs[1].dst.as_deref(), Some("二"));
    }

    #[test]
    fn passage_empty_output_marks_all_missed() {
        let r = parse_passage(&srcs(), "");
        assert_eq!(r.missed.len(), 4);
        assert_eq!(r.count_mismatch, Some((4, 0)));
    }

    #[test]
    fn passage_does_not_treat_year_as_number() {
        // 没有分隔符的数字开头不能被当编号
        let r = parse_passage(&["a".into()], "2024 年他去了北京。");
        assert_eq!(r.pairs[0].dst.as_deref(), Some("2024 年他去了北京。"));
    }

    /// 实测（2026-12-08）：模型对 `inevitable` 给出 `"level":"CEEF B2"` —— 把 CEFR
    /// 拼错了。徽章是一眼看到的标签，错字比不显示更糟，所以只认合法档位。
    #[test]
    fn level_keeps_only_valid_cefr_bands() {
        assert_eq!(normalize_level("B2").as_deref(), Some("B2"));
        assert_eq!(normalize_level("a1").as_deref(), Some("A1"));
        assert_eq!(normalize_level("CEEF B2").as_deref(), Some("B2"));
        assert_eq!(normalize_level("CEFR-C1").as_deref(), Some("C1"));
        // 后缀不合法 ⇒ 整条丢弃，不猜。
        assert_eq!(normalize_level("托福 100"), None);
        assert_eq!(normalize_level("高级"), None);
        assert_eq!(normalize_level("D3"), None);
    }

    // ── 生词表（2026-12-08 新增）──────────────────────────────────────────

    /// 真实事故：生词表的 `slippage = 滑期` 被当成无编号译文，
    /// 填进第一个空槽位，用户看到第 2 句译文是「commence = 开始」。
    #[test]
    fn glossary_block_is_never_mistaken_for_translation() {
        let srcs = vec!["A.".to_string(), "B.".to_string()];
        let full = "1. 甲。\n【生词】\nslippage = 滑期\ncommence = 开始（正式）";
        let r = parse_passage(&srcs, full);
        assert_eq!(r.pairs[0].dst.as_deref(), Some("甲。"));
        assert!(r.pairs[1].dst.is_none(), "第 2 句没译就是没译，不许被生词占位");
        assert_eq!(r.missed, vec![1]);
    }

    #[test]
    fn glossary_parses_all_three_separators() {
        let g = parse_glossary("【生词】\nslippage = 滑期\ncommence：开始\nadjourn — 休会");
        assert_eq!(g.len(), 3);
        assert_eq!(g[0].term, "slippage");
        assert_eq!(g[0].zh, "滑期");
        assert_eq!(g[1].term, "commence");
        assert_eq!(g[2].term, "adjourn");
        assert!(g.iter().all(|x| !x.zh.is_empty()), "没有释义的一条都不该留");
    }

    #[test]
    fn glossary_skips_entries_without_meaning() {
        let g = parse_glossary("【生词】\nslippage =\n= 滑期\nslippage2 =   ");
        assert!(g.is_empty(), "只有词没有释义的行对用户零价值");
    }

    #[test]
    fn glossary_rejects_chinese_headword() {
        let g = parse_glossary("【生词】\n时间表 = timeline");
        assert!(g.is_empty(), "词目必须是英文");
    }

    #[test]
    fn glossary_caps_at_twelve_and_dedupes() {
        let mut s = String::from("【生词】\n");
        for i in 0..20 {
            s.push_str(&format!("word{i} = 释义{i}\n"));
        }
        s.push_str("word0 = 重复\n");
        let g = parse_glossary(&s);
        assert_eq!(g.len(), 12);
        assert_eq!(g[0].zh, "释义0");
    }

    #[test]
    fn glossary_without_head_still_parses_strong_entries() {
        // 模型有时省掉【生词】直接接在译文后面。
        let g = parse_glossary("1. 甲。\n2. 乙。\nslippage = 滑期");
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].term, "slippage");
    }

    #[test]
    fn glossary_does_not_eat_numbered_translation_with_colon() {
        // 译文里带冒号（「他说：这事明天再谈」）不能被当生词。
        let g = parse_glossary("【生词】\n2. 他说：这事明天再谈");
        assert!(g.is_empty());
    }
}
