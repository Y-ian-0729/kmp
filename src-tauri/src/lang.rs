//! 语言学习模式：**数据契约 + 分档判据**（2026-12-07 · 阶段 2/3）。
//!
//! ── 这个模块为什么只有契约和纯函数 ─────────────────────────────────────────
//! 语言链路要「判档 → 选提示词 → 调模型 → 解析 → 渲染」五步。其中只有第 1 步
//! （分档）和第 4 步（解析）值得进这里 —— 它们**纯、可单测、出错代价高**。
//! 调模型放 `lang/run.rs`（要 app handle、要线程、没法单测），
//! 拼提示词放 `lang/prompt.rs`（纯字符串，与 IO 分开才能一行行对照文档）。
//!
//! ── 分档判错的代价为什么很小 ───────────────────────────────────────────────
//! 本地只决定**走哪套提示词**。真正决定界面长什么样的是模型回报的 `kind`
//! （见 [`LangCard`]）。所以 `take it easy` 被本地判成句子、模型翻案成短语，
//! 用户看到的就是句子卡 —— 不会出现「判成词却渲染成句型」这种错位。
//! 这条设计让分档可以是个宽松的启发式，不必追求完备。
//!
//! ── 一个字段为什么要拆成两个 ───────────────────────────────────────────────
//! `mnemonic`（词源/词根，陈述语言事实，**必须真**）与 `mnemonic_hook`
//! （谐音，只是记忆钩子，不承担真伪）分字段存。UI 要把它们分两块显示，
//! 混在一条字符串里就分不开了；而且真伪要求不同，混排会让用户误以为
//! 谐音也是词源的一部分（"ambulance 谐音'俺不能死'，源自拉丁语 ambulare"）。

use serde::{Deserialize, Serialize};

// 子模块：提示词（纯字符串）、解析（纯字符串）、运行（要 app handle 与线程）。
// 三者分开是为了「提示词能一行行对照文档」「解析能单测」「运行不必被单测覆盖」。
pub mod parse;
pub mod prompt;
pub mod run;
pub mod tts;

#[cfg(test)]
mod probe_live;

// ─────────────────────────────────────────────────────────────────────────
// 一、分档判据的阈值
// ─────────────────────────────────────────────────────────────────────────

/// 一个「词条」最多几个单词。`in terms of` 是三个词，仍算词条（用户圈的是短语）。
pub const WORD_MAX_WORDS: usize = 3;

/// 一个「词条」最多几个字符。`ununderstandably` 18 字符仍算词条；
/// 超过 24 字符基本只有句子会碰到（英文平均词长 4.7）。
pub const WORD_MAX_CHARS: usize = 24;

/// **达到或超过**几句就算长文。用户原话是「多句或者长文」——
/// 也就是两句起就该走对照界面，而不是给一张句子卡再加一张句子卡。
pub const PASSAGE_MAX_SENTS: usize = 2;

/// 超过几个字符一律按长文处理。200 字符约等于 3~4 个英文长句，
/// 这个量级下「直译 + 意译 + 语域」那张卡已经装不下原文了。
pub const PASSAGE_MAX_CHARS: usize = 200;

/// 拉丁字母占比低于这个值就认为「不是英语」，**回落原讲解链路**。
/// 不报错、不提示 —— 用户圈了一段中文却收到「这不是英语」的弹窗，是纯打扰。
pub const TARGET_LANG_MIN_LATIN: f64 = 0.5;

// ─────────────────────────────────────────────────────────────────────────
// 二、数据契约（与前端 `src/app/lang/types.ts` 逐字段对应）
// ─────────────────────────────────────────────────────────────────────────

/// 一张语言卡。序列化形态带内部标记 `kind`，前端按它选渲染形态。
///
/// `rename_all = "lowercase"` 让变体名变成 `"word"` / `"sentence"` / `"passage"`；
/// 内层结构各自 `rename_all = "camelCase"`，因为前端是 TS。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LangCard {
    Word(WordCard),
    Sentence(SentenceCard),
    Passage(PassageCard),
}

/// 词条卡（`kind: "word"`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordCard {
    /// 原样照抄的词头。模型常会自作主张加引号或句号，解析时已清洗。
    pub headword: String,
    /// 音标。**没把握必须整项为 None** —— 音标是会被照着念的东西，
    /// 错音标比没有音标伤害大一个量级。UI 在 None 时整行不渲染。
    #[serde(default)]
    pub phonetic: Option<Phonetic>,
    /// 按词性分组的释义。
    #[serde(default)]
    pub senses: Vec<Sense>,
    /// 词源 / 词根词缀拆解。陈述语言事实，**必须是真的**。
    #[serde(default)]
    pub mnemonic: Option<String>,
    /// 谐音钩子。只是记忆钩子，不承担真伪，与 `mnemonic` 分块显示。
    #[serde(default)]
    pub mnemonic_hook: Option<String>,
    /// 变形（时态 / 复数 / 比较级）。用户原话「各种时态」的落地。
    #[serde(default)]
    pub forms: Vec<Form>,
    /// 例句**恰好 3 条**（已拍板 2026-12-07：3 条，不取 5 条）。
    #[serde(default)]
    pub examples: Vec<Example>,
    /// 高频搭配，原样词组、不带解释。
    #[serde(default)]
    pub collocations: Vec<String>,
    /// 易混词，**每条都要注明差在哪**（只给词名是零信息）。
    #[serde(default)]
    pub confusables: Vec<String>,
    /// 难度标签（CEFR 或考试），给一个就够。
    #[serde(default)]
    pub level: Option<String>,
}

/// 英美两个音标。任一为空串时按「没有」处理（模型会给 `""` 而不是 null）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Phonetic {
    #[serde(default)]
    pub uk: Option<String>,
    #[serde(default)]
    pub us: Option<String>,
}

impl Phonetic {
    /// 空串一律降级成 None。为什么要有这一步：模型给「没把握的音标」时
    /// 有时回 `null`、有时回 `""`，而 `""` 会被前端当成「有音标」渲染出一个空括号。
    pub fn normalized(self) -> Option<Self> {
        let clean = |s: Option<String>| -> Option<String> {
            s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
        };
        let uk = clean(self.uk);
        let us = clean(self.us);
        if uk.is_none() && us.is_none() {
            None
        } else {
            Some(Self { uk, us })
        }
    }
}

/// 一个义项。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sense {
    /// 词性缩写：`n.` / `v.` / `adj.` / `adv.` / `prep.` / `phr.` / `abbr.`
    pub pos: String,
    /// 中文释义，要能直接替换进句子。
    #[serde(default)]
    pub def: String,
    /// 补充说明（语域、搭配限制），可空。
    #[serde(default)]
    pub note: Option<String>,
}

/// 一条变形。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Form {
    pub label: String,
    pub value: String,
}

/// 一条例句。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub en: String,
    #[serde(default)]
    pub zh: String,
    /// 这条演示什么：时态 / 搭配 / 语域 / 从句 / 被动 / 否定。
    #[serde(default)]
    pub tag: Option<String>,
}

/// 句子卡（`kind: "sentence"`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentenceCard {
    /// 直译：贴着原句语序走，让用户看见语法骨架。允许不通顺。
    #[serde(default)]
    pub literal: String,
    /// 意译：地道中文。**两个都给** —— 只给一个就丢了一半信息。
    #[serde(default)]
    pub idiomatic: String,
    #[serde(default)]
    pub register: Option<Register>,
    /// 什么场合会用到这句话。
    #[serde(default)]
    pub scene: Option<String>,
    /// 值得记的句式，格式「结构 = 意思（语域）」。
    #[serde(default)]
    pub pattern: Option<String>,
    /// 语法陷阱 / 习语 / 双关，最多一条。
    #[serde(default)]
    pub note: Option<String>,
}

/// 语域三件套。
///
/// 「这是书面用语」本身是**零信息** —— 用户自己也能感觉到，他真正不知道的是
/// **凭什么**。所以 `evidence` 必须引用原句里的具体词或语法结构。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Register {
    /// 闭集六值：formal / neutral / colloquial / slang / archaic / technical
    pub label: String,
    #[serde(default)]
    pub evidence: String,
    /// 同义的另一种语域说法，完整句。
    #[serde(default)]
    pub variant: Option<String>,
}

/// 语域闭集。与前端 `labelZh()` 的六个键、以及提示词模板的六个取值一一对应。
pub const REGISTER_LABELS: [&str; 6] = [
    "formal",
    "neutral",
    "colloquial",
    "slang",
    "archaic",
    "technical",
];

/// 长文对照卡（`kind: "passage"`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PassageCard {
    /// 逐句对照。`dst` 为 None 表示这一句没翻出来 —— **必须显形**，
    /// 静默留空会让用户以为翻完了，而且后面所有编号都会被他自己猜错。
    #[serde(default)]
    pub pairs: Vec<Pair>,
    /// 生词表。
    #[serde(default)]
    pub glossary: Vec<Gloss>,
    #[serde(default)]
    pub level: Option<String>,
}

/// 一对原文 / 译文。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub dst: Option<String>,
}

/// 一个生词。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Gloss {
    pub term: String,
    #[serde(default)]
    pub zh: String,
}

// ─────────────────────────────────────────────────────────────────────────
// 三、分档
// ─────────────────────────────────────────────────────────────────────────

/// 三档。名字与 [`LangCard`] 的变体对齐，便于日志与前端对照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Word,
    Sentence,
    Passage,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Word => "word",
            Tier::Sentence => "sentence",
            Tier::Passage => "passage",
        }
    }
}

/// 会让「几个词连写」变成「一句话」的标志词。
///
/// 为什么需要它：`I love you` 是三个词、`take it easy` 也是三个词，
/// 光数词数会把它们都当成短语。这里的判据是**出现主语或限定动词**
/// 就不再是词条。代词优先（最可靠），其次 be 系与助动词。
///
/// ⚠ `take it easy` 里的 `it` 会命中代词 ⇒ 本地判成句子。这是**已知失手**，
///   用户圈它时会拿到句子卡而不是词条卡。不清洗这条，只能接受 ——
///   因为把 `it` 从代词表里拿掉，`It is fine` 就会退化成词条。
///   兜底是提示词里那条 `kind` 自纠：模型可以把档翻回来。
const CLAUSE_MARKERS: [&str; 46] = [
    // 人称代词 / 指示代词 / 疑问词
    "i", "you", "he", "she", "it", "we", "they", "me", "him", "her", "us", "them", "this",
    "that", "these", "those", "who", "what", "where", "when", "why", "how", "there",
    // be 系
    "am", "is", "are", "was", "were", "be", "been", "being",
    // 助动词 / 情态动词
    "do", "does", "did", "have", "has", "had", "can", "could", "will", "would", "shall",
    "should", "may", "might", "must",
];

/// 否定词单独列：`not` 出现基本就是句子（`not only` 这种短语很少被单独圈）。
const NEGATIONS: [&str; 3] = ["not", "n't", "never"];

/// 句末标点。末尾带这些的一律不是词条 —— 用户不会给一个词加句号。
const SENT_END: [char; 6] = ['.', '!', '?', ';', '。', '！'];

fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// 这一段像不像「一句话」。
///
/// 三条判据任一命中即算句子：① 含主语/限定动词 ② 含否定词 ③ 以句末标点结尾。
fn looks_like_clause(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if let Some(c) = t.chars().last() {
        if SENT_END.contains(&c) {
            return true;
        }
    }
    for raw in t.split_whitespace() {
        // 去掉两端标点再比：`you,` / `(it` 这类要能命中
        let w: String = raw
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
            .to_lowercase();
        if w.is_empty() {
            continue;
        }
        if CLAUSE_MARKERS.contains(&w.as_str()) || NEGATIONS.contains(&w.as_str()) {
            return true;
        }
    }
    false
}

/// 切句数。复用 `study::sentence` 的唯一实现（`sentence_ranges`），
/// 不自己写一份切分 —— 两套切分器意味着两套边界，长文与学习区会对不上。
///
/// ⚠ `sentence_ranges` 有一条「段长 ≥ 20 才在标点处切」的规则（防误切缩写），
///   所以 `Hello. Bye.` 这种短句连写会返回**一段**。这里补一条兜底：
///   用句末标点直接数，取两者的大值。宁可多判成长文（对照界面仍然能读），
///   也不要把两句塞进一张句子卡。
fn sentence_count(text: &str) -> usize {
    let t = text.trim();
    if t.is_empty() {
        return 0;
    }
    let by_punct = t
        .chars()
        .filter(|c| matches!(c, '.' | '!' | '?' | ';' | '。' | '！' | '？' | '；'))
        .count()
        .max(1);
    let by_ranges = crate::study::sentence::sentence_ranges(t).len();
    by_punct.max(by_ranges)
}

/// 判档。**空输入返回 `Sentence`**（不许 panic，也不许返回一个「都没有」的第四档 ——
/// 调用方本来就该在更早的地方拦掉空输入，这里只保证不会炸）。
pub fn classify(text: &str) -> Tier {
    let t = text.trim();
    if t.is_empty() {
        return Tier::Sentence;
    }

    // 长文优先判：一段 20 个词的文字里当然也有「词」，但它显然不是词条。
    if t.chars().count() > PASSAGE_MAX_CHARS || sentence_count(t) >= PASSAGE_MAX_SENTS {
        return Tier::Passage;
    }

    if word_count(t) <= WORD_MAX_WORDS
        && t.chars().count() <= WORD_MAX_CHARS
        && !looks_like_clause(t)
    {
        return Tier::Word;
    }

    Tier::Sentence
}

// ─────────────────────────────────────────────────────────────────────────
// 四、文本来源
// ─────────────────────────────────────────────────────────────────────────

/// 本次语言判读实际采用的文本来源。
///
/// 为什么要区分：`selected_text` 的三个取值**不是一回事**（`KmpProbe/Program.cs`）：
///   · `uia:selection` —— 用户真的选中了一段，✅ 可信；
///   · `uia:value`     —— 控件的值，可能是输入框里的历史内容，⚠ 未必是他圈的；
///   · `uia:text`      —— `DocumentRange.GetText(-1)`，**整个文档**，❌ 绝不是圈选。
/// 现有判读链路只透传字符串、从不区分，语言模式必须区分：
/// 拿整篇文档去查「这是个什么词」既花钱又答非所问。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// 真选区。
    Selection,
    /// 控件值（次优，但仍比整页文字接近用户意图）。
    Value,
    /// OCR 识别出来的。
    Ocr,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::Selection => "selection",
            SourceKind::Value => "value",
            SourceKind::Ocr => "ocr",
        }
    }
}

/// 挑输入。`None` 表示「这个模式下没有可用输入」⇒ 调用方回落原讲解链路。
///
/// 顺序：真选区 → OCR → 控件值。**整页文字（`uia:text`）一律不用**：
/// 错的区域比对的全文更接近用户意图，退回 OCR 是更诚实的选择。
pub fn pick_source(
    focus: Option<&kmp_judge::FocusInfo>,
    ocr: Option<&kmp_judge::OcrInfo>,
) -> Option<(String, SourceKind)> {
    let sel = focus
        .and_then(|f| f.selected_text.as_deref())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let src = focus
        .and_then(|f| f.text_source.as_deref())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_selection = src.contains("selection");
    let is_value = src.contains("value");

    // ① 真选区：直接用。这是唯一「所见即所得」的来源。
    if is_selection {
        if let Some(t) = sel.as_ref() {
            return Some((t.clone(), SourceKind::Selection));
        }
    }

    // ② OCR：次优。低质 OCR 不用 —— 拿错字去查词典，模型会照着错字编释义。
    if let Some(o) = ocr {
        let low = o.low_quality.unwrap_or(false);
        if !low {
            if let Some(t) = o.text.as_deref().map(|s| s.trim().to_string()) {
                if !t.is_empty() {
                    return Some((t, SourceKind::Ocr));
                }
            }
        }
    }

    // ③ 控件值：再次。有可能是输入框里的旧内容，但范围至少是「一个控件」。
    if is_value {
        if let Some(t) = sel {
            return Some((t, SourceKind::Value));
        }
    }

    // ④ `uia:text`（整篇文档）与「什么都没有」都返回 None。
    None
}

// ─────────────────────────────────────────────────────────────────────────
// 五、语言判定
// ─────────────────────────────────────────────────────────────────────────

/// 拉丁字母占比（分母是「非空白字符」）。
///
/// 纯英文 → 1.0；纯中文 → 0.0；中英混排 → 字母占比。
/// 用它判「要不要走语言模式」比「有没有中文」稳：`GPT-4 是什么` 这种
/// 中英混排的问题，字母占比只有 ~0.3，会正确地走原讲解链路。
pub fn latin_ratio(text: &str) -> f64 {
    let mut latin = 0usize;
    let mut total = 0usize;
    for c in text.chars() {
        if c.is_whitespace() {
            continue;
        }
        total += 1;
        if c.is_ascii_alphabetic() {
            latin += 1;
        }
    }
    if total == 0 {
        return 0.0;
    }
    latin as f64 / total as f64
}

/// 该不该走语言链路。
///
/// 三条同时满足才走：① 拉丁占比够 ② 判得出档 ③ 有可用文本。
/// 任一不满足 ⇒ `None`，调用方**静默回落**原讲解链路（不报错、不提示）。
pub fn should_handle(text: &str) -> bool {
    // ⚠ 用**严格大于**而不是 `>=`：`GPT 是什么` 的拉丁字母占比正好是 0.5
    // （3 个字母 / 6 个非空白字符），用 `>=` 会把这种中英混排的提问判成英文、
    // 抢走讲解链路。只有「拉丁字母占多数」才该接手。
    !text.trim().is_empty() && latin_ratio(text) > TARGET_LANG_MIN_LATIN
}

// ─────────────────────────────────────────────────────────────────────────
// 六、单测
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_words() {
        assert_eq!(classify("inevitable"), Tier::Word);
        assert_eq!(classify("give up"), Tier::Word);
        assert_eq!(classify("in terms of"), Tier::Word);
        assert_eq!(classify("circle back"), Tier::Word);
        // 带引号/空白的脏输入也要能判
        assert_eq!(classify("  inevitable \n"), Tier::Word);
    }

    #[test]
    fn classify_sentences() {
        assert_eq!(classify("I love you"), Tier::Sentence, "代词 ⇒ 句子");
        assert_eq!(classify("Hello."), Tier::Sentence, "句末标点 ⇒ 句子");
        // 已知启发式失手：`it` 命中代词表。锁住行为，改判据时必须先改这条断言。
        assert_eq!(classify("take it easy"), Tier::Sentence);
        // 短句（<20 字符）靠标点数兜底
        assert_eq!(classify("Hello. Bye."), Tier::Passage, "两句 ⇒ 长文");
    }

    #[test]
    fn classify_passage() {
        let long = "word ".repeat(60);
        assert_eq!(classify(&long), Tier::Passage, "超 200 字符 ⇒ 长文");
        let three = "This is one. This is two. This is three.".to_string();
        assert_eq!(classify(&three), Tier::Passage, "三句 ⇒ 长文");
    }

    #[test]
    fn classify_empty_never_panics() {
        assert_eq!(classify(""), Tier::Sentence);
        assert_eq!(classify("   \n\t "), Tier::Sentence);
        assert_eq!(sentence_count(""), 0);
        assert_eq!(word_count(""), 0);
    }

    #[test]
    fn latin_ratio_extremes() {
        assert_eq!(latin_ratio("这是纯中文"), 0.0);
        assert_eq!(latin_ratio("hello"), 1.0);
        assert_eq!(latin_ratio(""), 0.0);
        let mixed = latin_ratio("GPT 是什么");
        // `GPT 是什么` 的拉丁字母占比正好 0.5 —— 这是个**边界值**，也正好是
        // `should_handle` 用严格大于的原因：混排的提问必须留在讲解链路。
        assert!(mixed > 0.0 && mixed <= TARGET_LANG_MIN_LATIN, "混排应落在 (0, 0.5]，实际 {mixed}");
        // 空白不计入分母
        assert_eq!(latin_ratio("  hi  "), 1.0);
    }

    #[test]
    fn only_latin_dominant_goes_to_lang_mode() {
        assert!(should_handle("inevitable"));
        assert!(should_handle("The meeting commenced at nine."));
        assert!(!should_handle("这是纯中文"));
        assert!(!should_handle("GPT-4 是什么"), "中英混排的问题不该进语言模式");
        assert!(!should_handle(""));
    }

    fn focus(text: Option<&str>, source: Option<&str>) -> kmp_judge::FocusInfo {
        kmp_judge::FocusInfo {
            name: None,
            automation_id: None,
            control_type: None,
            class_name: None,
            selected_text: text.map(|s| s.to_string()),
            text_source: source.map(|s| s.to_string()),
        }
    }

    fn ocr(text: &str, low: bool) -> kmp_judge::OcrInfo {
        kmp_judge::OcrInfo {
            text: Some(text.to_string()),
            low_quality: Some(low),
            ..Default::default()
        }
    }

    #[test]
    fn pick_source_prefers_real_selection() {
        let f = focus(Some("inevitable"), Some("uia:selection"));
        let o = ocr("别的东西", false);
        let (t, k) = pick_source(Some(&f), Some(&o)).unwrap();
        assert_eq!(t, "inevitable");
        assert_eq!(k, SourceKind::Selection);
    }

    #[test]
    fn pick_source_falls_back_to_ocr_for_value_and_text() {
        // `uia:value` 是控件值 ⇒ 优先退 OCR
        let f = focus(Some("输入框里的旧内容"), Some("uia:value"));
        let o = ocr("圈选区域识别结果", false);
        let (t, k) = pick_source(Some(&f), Some(&o)).unwrap();
        assert_eq!(t, "圈选区域识别结果");
        assert_eq!(k, SourceKind::Ocr);

        // `uia:text` 是整篇文档 ⇒ 绝不能当输入
        let f2 = focus(Some("整篇文档正文……"), Some("uia:text"));
        let o2 = ocr("圈选区域识别结果", false);
        let (t2, k2) = pick_source(Some(&f2), Some(&o2)).unwrap();
        assert_eq!(t2, "圈选区域识别结果");
        assert_eq!(k2, SourceKind::Ocr);
    }

    #[test]
    fn pick_source_value_without_ocr_is_still_better_than_nothing() {
        let f = focus(Some("某个控件的值"), Some("uia:value"));
        let (t, k) = pick_source(Some(&f), None).unwrap();
        assert_eq!(t, "某个控件的值");
        assert_eq!(k, SourceKind::Value);
    }

    #[test]
    fn pick_source_rejects_whole_document_and_empty() {
        // 只有整篇文档 + 没有 OCR ⇒ 宁可不做，也不拿全文去查词
        let f = focus(Some("整篇文档正文……"), Some("uia:text"));
        assert!(pick_source(Some(&f), None).is_none());

        // 低质 OCR 不算有输入（拿错字查词典会得到照着错字编的释义）
        let f2 = focus(None, None);
        assert!(pick_source(Some(&f2), Some(&ocr("错字一堆", true))).is_none());

        assert!(pick_source(None, None).is_none());
    }

    #[test]
    fn phonetic_empty_strings_collapse_to_none() {
        let p = Phonetic {
            uk: Some("".into()),
            us: Some("  ".into()),
        };
        assert!(p.normalized().is_none(), "空串必须降级成 None，否则会渲染出空括号");

        let p2 = Phonetic {
            uk: Some("/ɪnˈevɪtəbl/".into()),
            us: Some("".into()),
        };
        let n = p2.normalized().unwrap();
        assert_eq!(n.uk.as_deref(), Some("/ɪnˈevɪtəbl/"));
        assert!(n.us.is_none());
    }

    #[test]
    fn register_labels_match_frontend() {
        // 与 `src/app/lang/render.ts` 的 labelZh 六个键一一对应：少一个，界面上就会露出英文原值。
        assert_eq!(REGISTER_LABELS.len(), 6);
        for l in REGISTER_LABELS {
            assert!(
                ["formal", "neutral", "colloquial", "slang", "archaic", "technical"].contains(&l),
                "{l} 不是闭集里的值"
            );
        }
    }

    #[test]
    fn lang_card_serializes_with_kind_tag() {
        let c = LangCard::Word(WordCard {
            headword: "inevitable".into(),
            ..Default::default()
        });
        let j = serde_json::to_string(&c).unwrap();
        assert!(j.contains("\"kind\":\"word\""), "缺少 kind 标记：{j}");
        assert!(j.contains("\"headword\":\"inevitable\""), "字段名必须是 camelCase：{j}");
        // 空字段也要在（前端按「有没有」决定渲染哪块，缺键会让 TS 端 undefined）
        assert!(j.contains("\"mnemonicHook\":null"), "camelCase 转换漏了 snake_case 字段：{j}");
    }
}
