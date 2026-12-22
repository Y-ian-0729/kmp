//! 语言链路的执行层：拼 prompt → 调模型 → 收流 → 解析 → 发事件（2026-12-07 · 阶段 2/3/5）。
//!
//! ── 为什么单独一个文件，且用「阻塞函数 + mpsc」而不是 async ────────────────
//! 调用方是 `lib.rs` 里那个 `thread::spawn` 出来的**判读线程**，它本来就是同步的，
//! 靠 `mpsc` + `recv_timeout` 做「等结果顺便刷进度」。沿用同一套形状，
//! 就不用把整条圈选链路改成 async（那会把取消、超时、球态收口全部重写一遍）。
//!
//! ── 与原判读链路的三个刻意差异 ─────────────────────────────────────────────
//! ① **不联网检索**：查一个词不该去搜网页，而且检索会占掉 5~10s 预算。
//!    用户原话要的是词典信息（音标/助记/变形/例句），模型自己就知道。
//! ② **不落知识卡**：语言卡走 `lang/store.rs` 的独立目录（阶段 6），
//!    与「讲解卡」是两套东西，混进同一个目录会让回收站/复习/重建全部要加分支。
//! ③ **预算单给**：`LANG_TIME_BUDGET_MS` 比 `JUDGE_TIME_BUDGET_MS` 宽 ——
//!    词典卡输出本来就长（词条约 1200 token、长文按批），沿用 30s 会把
//!    正常的长回答截断，而截断的 JSON 整卡报废，用户什么也拿不到。
//!
//! ── 失败必须可见 ───────────────────────────────────────────────────────────
//! 每一条失败出口都发 `t03-lang-error`（带用户可读原因），**绝不静默返回 None**。
//! 这条纪律来自本项目三次真实事故（见执行规范 §0 红线②）：静默失败在界面上
//! 表现为「界面上什么都没发生」，最难排查，也最伤信任。

use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use tauri::Emitter;

use crate::lang::prompt;
use crate::lang::{parse, LangCard, PassageCard, Tier};

/// 单个请求的等待预算。词条/句子输出约 1000~1600 token，给到 45s。
pub const LANG_TIME_BUDGET_MS: u64 = 45_000;

/// 长文单批的等待预算。批更小（3000 字符），但模型要逐句译，给到 90s。
pub const LANG_BATCH_BUDGET_MS: u64 = 90_000;

/// 语言卡的输出 token 上限。
///
/// 为什么不复用 `JUDGE_OUTPUT_MAX_TOKENS`（4096）：那个值是给「讲解正文」定的，
/// 讲解正文允许被截断（正文本身是连贯散文，截断后仍可读）；语言卡是 JSON，
/// 截断就**整卡报废**。词条卡的实测输出约 1200 token，长文按批各 800~1500，
/// 4096 够用但余量不足；给 6144 是为了「刚好在 4096 附近被截断」这件事不再发生。
/// 上限**不是越大越好**：模型会倾向于把 `examples` 写满写长，给太多反而更慢。
pub const LANG_MAX_TOKENS: u32 = 6144;

/// 一次语言链路的结果。
#[derive(Debug, Clone)]
pub struct LangOutcome {
    /// 是否拿到一张可渲染的卡。
    pub ok: bool,
    pub card: Option<LangCard>,
    /// 用户可读的失败原因（`ok=false` 时必有）。
    pub error: Option<String>,
    pub total_ms: u128,
    pub chars: usize,
    /// 长文用了几批（词条/句子恒为 1）。
    pub batches: usize,
}

impl LangOutcome {
    fn fail(msg: impl Into<String>, total_ms: u128) -> Self {
        Self {
            ok: false,
            card: None,
            error: Some(msg.into()),
            total_ms,
            chars: 0,
            batches: 1,
        }
    }
}

/// 发事件的小包装：**失败也要让用户看见**，所以 emit 的错误只记日志、不改流程。
struct LangEvents {
    app: tauri::AppHandle,
    capture_id: Option<u64>,
}

fn emit(app: &LangEvents, event: &str, mut payload: serde_json::Value) {
    if let Some(id) = app.capture_id {
        payload["capture_id"] = serde_json::json!(id);
    }
    if let Err(e) = app.app.emit_to("kmp-panel", event, payload) {
        crate::log(&format!("[LANG][warn] emit {event} 失败：{e}"));
    }
}

/// 单次请求：把流式文本收成整串。
///
/// 返回 `(全文, 错误)`。**超时也算错误**，但要与「模型报错」分开描述 ——
/// 前者用户可以重试，后者往往是配置问题（Key/模型名）。
fn collect_stream(
    app: &LangEvents,
    prompt_text: String,
    max_tokens: u32,
    budget_ms: u64,
    label: &str,
) -> (String, Option<String>) {
    use futures_util::StreamExt;

    let (tx, rx) = std::sync::mpsc::channel::<(bool, bool, String)>();
    let rt = crate::kmp_runtime();
    rt.spawn(async move {
        let mut stream = kmp_judge::stream_plan(prompt_text, max_tokens, None).await;
        while let Some(chunk) = stream.next().await {
            let is_err = chunk.is_error || chunk.source.as_deref() == Some("interrupted");
            let done = chunk.done;
            if tx.send((is_err, done, chunk.text)).is_err() {
                break;
            }
            if done {
                break;
            }
        }
    });

    let t0 = Instant::now();
    let mut full = String::new();
    let mut last_emit = 0u64;
    let mut err: Option<String> = None;

    loop {
        match rx.recv_timeout(Duration::from_millis(400)) {
            Ok((is_err, done, text)) => {
                if is_err {
                    err = Some(if text.trim().is_empty() {
                        "模型返回错误".to_string()
                    } else {
                        text.trim().to_string()
                    });
                } else if !text.is_empty() {
                    full.push_str(&text);
                }
                if done {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let secs = t0.elapsed().as_secs();
        if secs > last_emit {
            last_emit = secs;
            emit(
                app,
                "t03-lang-progress",
                serde_json::json!({ "secs": secs, "stage": label }),
            );
        }
        // 用户取消（ESC / ×）→ 立刻收手，不重试、不显示半截结果。
        if crate::CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst) {
            crate::log(&format!("[LANG][abort] {label} 用户已中止"));
            return (full, Some("cancelled".to_string()));
        }
        if t0.elapsed().as_millis() as u64 >= budget_ms {
            crate::log(&format!(
                "[LANG][timeout] {label} 超过预算 {budget_ms}ms（已收 {} 字符）",
                full.chars().count()
            ));
            return (full, Some("timeout".to_string()));
        }
    }

    if crate::CANCEL_JUDGE.load(std::sync::atomic::Ordering::SeqCst) {
        return (full, Some("cancelled".to_string()));
    }
    if err.is_none() && full.trim().is_empty() {
        err = Some("empty".to_string());
    }
    (full, err)
}

/// 补译一句：给一句原文，回一句译文。
///
/// 供 `lang_retry_sentence` 用（长文卡第 5 句没翻出来时点「重试本句」）。
/// 复用 `collect_stream` 与 `parse_passage` 而不是另写一条请求路径：
/// 取消、超时、错误归一这三件事只该有一份实现。
///
/// 返回用户的译文或一句能读懂的原因。
pub fn translate_one(app: tauri::AppHandle, src: &str, prompt_text: &str) -> Result<String, String> {
    let app = LangEvents { app, capture_id: None };
    let (full, err) = collect_stream(
        &app,
        prompt_text.to_string(),
        LANG_MAX_TOKENS,
        LANG_BATCH_BUDGET_MS,
        "retry-one",
    );
    if let Some(e) = err {
        return Err(humanize(&e));
    }
    // 单句也用同一套解析：给一个单元素的 `srcs`，它按编号取行，
    // 返回的就是这一句。（传空 slice 的话编号全越界，会一个都填不上。）
    let srcs = [src.to_string()];
    let parsed = parse::parse_passage(&srcs, &full);
    parsed
        .pairs
        .into_iter()
        .find_map(|p| p.dst)
        .ok_or_else(|| "模型没给出这一句的译文".to_string())
}

/// 主入口：在判读线程里同步跑完整个语言链路。
///
/// 事件序列（前端按此渲染）：
/// `t03-lang-start` → (`t03-lang-progress` × N) → `t03-lang-card` 或 `t03-lang-error`。
/// 长文额外有 `t03-lang-passage-part`（每批一次，界面边到边显示）。
///
/// `source` 是圈选来源（`uia:selection` / `ocr:low` / …），只用于**存卡时写进
/// frontmatter**，界面上显示的是它翻译后的中文（见 `userFacingSource()`），
/// 内部字符串本身不出现在用户面前。
pub fn run_lang_chain(
    app: tauri::AppHandle,
    text: String,
    tier: Tier,
    source: &str,
    capture_id: Option<u64>,
) -> LangOutcome {
    let app = LangEvents { app, capture_id };
    let t0 = Instant::now();
    let clean = prompt::clean_selection(&text);
    if clean.is_empty() {
        let msg = "选中内容是空的".to_string();
        emit(
            &app,
            "t03-lang-error",
            serde_json::json!({ "reason": msg }),
        );
        return LangOutcome::fail(msg, t0.elapsed().as_millis());
    }

    crate::log(&format!(
        "[LANG][start] tier={:?} chars={} source={} text={:?}",
        tier,
        clean.chars().count(),
        source,
        truncate(&clean, 40)
    ));
    emit(
        &app,
        "t03-lang-start",
        // 结果事件也携带原文，保证并行翻译时卡片能与各自原文对应。
        serde_json::json!({ "kind": tier.as_str(), "source": source, "text": clean }),
    );

    match tier {
        Tier::Word | Tier::Sentence => {
            let p = prompt::prompt_for(tier, &clean);
            let (full, err) = collect_stream(
                &app,
                p,
                LANG_MAX_TOKENS,
                LANG_TIME_BUDGET_MS,
                tier.as_str(),
            );
            finish_single(&app, tier, &full, err, t0.elapsed().as_millis(), &clean, source)
        }
        Tier::Passage => run_passage(app, &clean, t0, source),
    }
}

fn finish_single(
    app: &LangEvents,
    tier: Tier,
    full: &str,
    err: Option<String>,
    total_ms: u128,
    original: &str,
    source: &str,
) -> LangOutcome {
    let chars = full.chars().count();
    if let Some(e) = err {
        if e == "cancelled" {
            // 取消不是错误，是用户的选择。发一个字面量让前端安静收尾。
            emit(app, "t03-lang-cancelled", serde_json::json!({}));
            return LangOutcome::fail("cancelled", total_ms);
        }
        let msg = humanize(&e);
        crate::log(&format!("[LANG][fail] tier={:?} err={e}", tier));
        emit(app, "t03-lang-error", serde_json::json!({ "reason": msg }));
        return LangOutcome::fail(msg, total_ms);
    }

    match parse::parse_lang_card_with(full, prompt::KMP_LANG_MARKER, Some(tier)) {
        Ok(card) => {
            crate::log(&format!(
                "[LANG][ok] tier={:?} chars={} total_ms={} kind={}",
                tier,
                chars,
                total_ms,
                kind_of(&card)
            ));
            emit(
                app,
                "t03-lang-card",
                serde_json::json!({ "card": card, "chars": chars, "total_ms": total_ms as u64,
                    "text": original, "source": source }),
            );
            LangOutcome {
                ok: true,
                card: Some(card),
                error: None,
                total_ms,
                chars,
                batches: 1,
            }
        }
        Err(e) => {
            // 解析失败是最难排查的一类：模型明明回了东西，界面却什么都没有。
            // 所以把原文长度和「有没有标记」都打进日志。
            crate::log(&format!(
                "[LANG][parse-fail] tier={:?} {} full_chars={} has_marker={}",
                tier,
                e.detail(),
                chars,
                full.contains(prompt::KMP_LANG_MARKER)
            ));
            let msg = e.user_message().to_string();
            emit(
                app,
                "t03-lang-error",
                serde_json::json!({ "reason": msg }),
            );
            LangOutcome::fail(msg, total_ms)
        }
    }
}

/// 长文：分批译 + 边到边显示 + 缺句单独重试。
fn run_passage(app: LangEvents, text: &str, t0: Instant, source: &str) -> LangOutcome {
    let sents = split_sentences(text);
    if sents.is_empty() {
        let msg = "选中内容里没有可切的句子".to_string();
        emit(&app, "t03-lang-error", serde_json::json!({ "reason": msg }));
        return LangOutcome::fail(msg, t0.elapsed().as_millis());
    }

    let batches = prompt::batch_sentences(&sents);
    let total_batches = batches.len();
    crate::log(&format!(
        "[LANG][passage] sents={} batches={} chars={}",
        sents.len(),
        total_batches,
        text.chars().count()
    ));

    // 已定术语（跨批统一译法）。每批译完把 glossary 并进来。
    let mut terms: Vec<(String, String)> = Vec::new();
    // 全局按原句下标的译文槽位。
    let mut dst: Vec<Option<String>> = vec![None; sents.len()];
    // 生词表：由模型在编号行之后给出（`词 = 释义`），跨批累积。
    let mut gloss: Vec<crate::lang::Gloss> = Vec::new();
    let mut any_ok = false;
    let mut last_err: Option<String> = None;

    for (bi, batch) in batches.iter().enumerate() {
        let batch_srcs: Vec<String> = batch.iter().map(|(_, s)| s.clone()).collect();
        let p = prompt::passage_prompt(&batch_srcs, &terms);
        let (full, err) = collect_stream(
            &app,
            p,
            LANG_MAX_TOKENS,
            LANG_BATCH_BUDGET_MS,
            "passage",
        );
        if err.as_deref() == Some("cancelled") {
            emit(&app, "t03-lang-cancelled", serde_json::json!({}));
            return LangOutcome::fail("cancelled", t0.elapsed().as_millis());
        }
        if let Some(e) = err {
            // 这一批失败：**保留已译出的部分**，继续下一批（不能因为第三批超时
            // 就把前两批也扔掉 —— 用户已经等了几十秒）。
            crate::log(&format!(
                "[LANG][passage][warn] 第 {}/{} 批失败：{e}",
                bi + 1,
                total_batches
            ));
            last_err = Some(e);
            continue;
        }

        let parsed = parse::parse_passage(&batch_srcs, &full);
        if let Some((want, got)) = parsed.count_mismatch {
            // 行数不符不阻断（编号匹配到的照样填），但必须记下来。
            crate::log(&format!(
                "[LANG][passage][warn] 第 {}/{} 批行数不符：期望 {want} 实得 {got}",
                bi + 1,
                total_batches
            ));
        }
        // 按批内下标映射回全局下标
        for (k, pair) in parsed.pairs.iter().enumerate() {
            if let Some(global) = batch.get(k).map(|(gi, _)| *gi) {
                if let Some(d) = &pair.dst {
                    dst[global] = Some(d.clone());
                }
            }
        }
        // 术语表：本批模型给出 `词 = 释义` 的生词，累积去重后供下一批统一译法。
        // 上一版这里只用 `build_glossary` 从原文里揪长词，**释义是空的** ——
        // 界面上就是一排只有英文没有中文的胶囊，等于没做。现在释义来自模型。
        for g in parse::parse_glossary(&full) {
            if gloss.iter().any(|x| x.term.eq_ignore_ascii_case(&g.term)) {
                continue;
            }
            if gloss.len() < 12 {
                terms.push((g.term.clone(), g.zh.clone()));
                gloss.push(g);
            }
        }

        any_ok = true;

        // 边到边显示：这一批的结果立刻推给界面，用户不用等全部译完。
        let pairs = build_pairs(&sents, &dst);
        emit(
            &app,
            "t03-lang-passage-part",
            serde_json::json!({
                "pairs": pairs,
                "batch": bi + 1,
                "batches": total_batches,
            }),
        );
    }

    // 缺句单独重试（只重试缺的，不重跑整批）。
    let missed: Vec<usize> = dst.iter().enumerate().filter(|(_, d)| d.is_none()).map(|(i, _)| i).collect();
    if !missed.is_empty() && any_ok {
        crate::log(&format!("[LANG][passage] 缺 {} 句，单独重试", missed.len()));
        retry_missed(&app, &sents, &mut dst);
    }

    let pairs = build_pairs(&sents, &dst);
    let glossary = if gloss.is_empty() {
        // 模型一次生词都没给（短文本很常见，本来就没生词）：**留空，不硬凑**。
        // 上一版在这里用 `build_glossary` 从原文里揪长度 ≥7 的词顶上，
        // 结果「committee / timeline」这类常见词被当成生词列出来，还没有释义。
        Vec::new()
    } else {
        gloss
    };

    if !any_ok {
        let msg = humanize(last_err.as_deref().unwrap_or("empty"));
        emit(&app, "t03-lang-error", serde_json::json!({ "reason": msg }));
        return LangOutcome::fail(msg, t0.elapsed().as_millis());
    }

    let card = LangCard::Passage(PassageCard {
        pairs,
        glossary,
        level: None,
    });
    let chars = text.chars().count();
    let still_missing = dst.iter().filter(|d| d.is_none()).count();
    crate::log(&format!(
        "[LANG][passage][ok] sents={} 未译={} chars={} total_ms={}",
        sents.len(),
        still_missing,
        chars,
        t0.elapsed().as_millis()
    ));
    emit(
        &app,
        "t03-lang-card",
        serde_json::json!({
            "card": card,
            "chars": chars,
            "total_ms": t0.elapsed().as_millis() as u64,
            "missing": still_missing,
            "text": text,
            "source": source,
        }),
    );
    LangOutcome {
        ok: true,
        card: Some(card),
        error: None,
        total_ms: t0.elapsed().as_millis(),
        chars,
        batches: total_batches,
    }
}

fn retry_missed(app: &LangEvents, sents: &[String], dst: &mut [Option<String>]) {
    // 一次最多补 6 句：补全的收益随数量下降，而每次都是一次完整请求。
    let mut targets: Vec<usize> = dst
        .iter()
        .enumerate()
        .filter(|(_, d)| d.is_none())
        .map(|(i, _)| i)
        .take(6)
        .collect();
    if targets.is_empty() {
        return;
    }
    targets.sort_unstable();
    let sub: Vec<String> = targets.iter().map(|i| sents[*i].clone()).collect();
    let p = prompt::passage_prompt(&sub, &[]);
    let (full, err) = collect_stream(app, p, LANG_MAX_TOKENS, LANG_BATCH_BUDGET_MS, "retry");
    if err.is_some() {
        crate::log(&format!("[LANG][retry][warn] 补译失败：{err:?}"));
        return;
    }
    let parsed = parse::parse_passage(&sub, &full);
    for (k, pair) in parsed.pairs.iter().enumerate() {
        if let Some(d) = &pair.dst {
            if let Some(global) = targets.get(k) {
                dst[*global] = Some(d.clone());
            }
        }
    }
}

/// 切句（语言链路专用）。
///
/// ── 为什么不再直接复用 `study::sentence::sentence_ranges` ──────────────
/// 那个切句器是给学习区**锚点定位**用的，规则里有两条对英文散文是灾难：
///   1. 「段长 ≥ 20 才在标点处切」—— `Hello. Bye.` 会并成一句；
///   2. 「段长 ≥ 120 强制切」—— 这一条**不看位置，直接在字数上砍**。
/// 用户 2026-12-08 圈了一段英文长文，第 8 句被砍成
/// `...towards the digital forma`（`formation` 被切成 `forma`），
/// 中文却按整句译好 ⇒ 中英对不上，这就是他说的「奇怪的截断」。
///
/// 语言卡要的是**语义完整的句子**：只在真正的句末标点处切，宁可一句很长，
/// 也绝不从词中间砍断。真的遇到没标点的超长串，就退到最近的空白处切，
/// 保证不切碎单词。
pub(crate) fn split_sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        if is_sentence_end(&chars, i) {
            push_trimmed(&chars, start, i + 1, &mut out);
            start = i + 1;
        } else if i - start + 1 >= SOFT_MAX_CHARS {
            // 超长无标点：退到最近的空白处切，**不切单词**。
            let cut = last_break_before(&chars, start, i).unwrap_or(i + 1);
            push_trimmed(&chars, start, cut, &mut out);
            // 从切点重新扫描：`cut > start` 恒成立，start 严格前进，不会死循环。
            start = cut;
            i = cut;
            continue;
        }
        i += 1;
    }
    if start < chars.len() {
        push_trimmed(&chars, start, chars.len(), &mut out);
    }
    out
}

/// 无标点时单段的上限（字符）。英文散文一句很少超过这个数；
/// 真超过了说明原文没有句读（OCR 丢标点之类），只能按空白软切。
const SOFT_MAX_CHARS: usize = 240;

/// 这个下标是不是「句末标点」。
///
/// 判定要点：`.` 不能是缩写点（`Mr.` / `e.g.`）、不能是小数点（`3.5`）、
/// 也不能是省略号的一部分；其余标点没有歧义。
fn is_sentence_end(chars: &[char], i: usize) -> bool {
    let c = chars[i];
    match c {
        '!' | '?' | '。' | '！' | '？' | ';' | '；' => true,
        '.' => {
            // 小数点：前一个是数字、后一个是数字 ⇒ 不是句末
            let prev = i.checked_sub(1).and_then(|p| chars.get(p)).copied();
            let next = chars.get(i + 1).copied();
            if prev.is_some_and(|p| p.is_ascii_digit()) && next.is_some_and(|n| n.is_ascii_digit()) {
                return false;
            }
            // 省略号 `...`：连续的点只把最后一个当句末（前面几个不切）
            if next == Some('.') {
                return false;
            }
            // 缩写：取这个点之前的那一段词
            if let Some(word) = word_before(chars, i) {
                if is_abbreviation(&word) {
                    return false;
                }
            }
            // 点后（跳过空白）紧跟小写字母 ⇒ 是 `p.m. sharp` / `e.g. this`
            // 这类缩写内部的点。正常英文句子点后必是大写或直接结束，
            // 所以这条不会误伤真句末。
            if next_non_space_is_lowercase(chars, i + 1) {
                return false;
            }
            true
        }
        _ => false,
    }
}

/// 取下标 `i`（一个 `.`）之前紧邻的那个「词」（连续的字母）。
fn word_before(chars: &[char], i: usize) -> Option<String> {
    let mut j = i;
    while j > 0 && chars[j - 1].is_ascii_alphabetic() {
        j -= 1;
    }
    if j == i {
        return None;
    }
    Some(chars[j..i].iter().collect::<String>().to_ascii_lowercase())
}

/// 常见缩写 / 头衔 / 拉丁缩略，后面跟句点但不是句末。
fn is_abbreviation(w: &str) -> bool {
    matches!(
        w,
        "mr" | "mrs" | "ms" | "dr" | "prof" | "sr" | "jr" | "st" | "vs" | "etc"
            | "e.g" | "i.e" | "eg" | "ie" | "fig" | "al" | "approx" | "dept" | "est"
            | "inc" | "ltd" | "co" | "no" | "vol" | "pp" | "cf" | "ibid"
    )
}

/// 从 `from` 起跳过空白，看第一个非空白字符是不是小写字母。
/// 用于识别 `p.m. sharp` / `e.g. this` 这类缩写内部的点。
fn next_non_space_is_lowercase(chars: &[char], from: usize) -> bool {
    let mut i = from;
    while i < chars.len() && chars[i] == ' ' {
        i += 1;
    }
    chars.get(i).is_some_and(|c| c.is_ascii_lowercase())
}

/// 在 `[start, end)` 里找最后一个可切位置（空白或软标点），返回切点（不含）。
/// 找不到就返回 None，调用方退化为硬切。
fn last_break_before(chars: &[char], start: usize, end: usize) -> Option<usize> {
    let mut i = end;
    while i > start + 1 {
        let c = chars[i - 1];
        if c.is_whitespace() || c == ',' || c == '，' || c == ':' || c == '：' {
            return Some(i);
        }
        i -= 1;
    }
    None
}

/// 把 `[a, b)` 两端空白裁掉后入列（裁完为空则不入列）。
fn push_trimmed(chars: &[char], a: usize, b: usize, out: &mut Vec<String>) {
    let (a, b) = crate::study::sentence::trim_range(chars, a, b);
    if a < b {
        let t: String = chars[a..b].iter().collect();
        if !t.trim().is_empty() {
            out.push(t.trim().to_string());
        }
    }
}

fn build_pairs(srcs: &[String], dst: &[Option<String>]) -> Vec<crate::lang::Pair> {
    srcs.iter()
        .enumerate()
        .map(|(i, s)| crate::lang::Pair {
            src: s.trim().to_string(),
            dst: dst.get(i).cloned().flatten(),
        })
        .collect()
}

/// 纯图圈选的「图 → 英文文本」识别。
///
/// ── 为什么需要这一步（2026-12-08 实测事故）───────────────────────────────
/// 用户开了语言学习模式、圈了一个词，拿到的却是普通判读回答。日志显示那次
/// `focus=false ocr=false 长度=0`：本地认字默认关、UIA 也没拿到选中文本，
/// 于是 `should_handle("")=false`，语言分叉没走，回落到普通判读。
/// 而普通判读能用 vision 图（模型看图识字），语言链路当时却只吃文本。
/// ⇒ 纯图时先把图里的英文读出来，再走原来的三档链路 —— 三档提示词、分档、
/// 渲染、落库全部零改动，只是前面多一次 OCR 调用（查词场景，可接受）。
///
/// 用同步 `openai_complete`（不是 stream）：要拿到完整文本才能分档。
pub fn read_text_from_image(image_data_url: &str) -> Result<String, String> {
    if !kmp_judge::judge_vision_enabled() {
        return Err("视觉判读已关闭，无法从截图识别文字".into());
    }
    let cfg = kmp_judge::OpenAICfg::default();
    let raw = kmp_judge::openai_complete(LANG_OCR_PROMPT, &cfg, Some(image_data_url))?;
    let s = clean_ocr_reply(&raw);
    if s.eq_ignore_ascii_case("NO_ENGLISH_TEXT") {
        return Ok(String::new());
    }
    Ok(s)
}

/// 图→文本指令：只抄原文、不翻译（翻译是下一档提示词的事，混在这里会重复）。
const LANG_OCR_PROMPT: &str = "\
图片里是用户用鼠标圈选的一段英文内容（可能是一个单词、短语、句子，或几句话）。\
请把图片里的英文原样抄写下来，作为纯文本输出。\n\
要求：\n\
1. 只输出图中的英文文字本身，不要翻译、不要解释、不要加引号、不要 markdown 围栏；\n\
2. 保留原有的单词、大小写和标点，拼写照抄；\n\
3. 图中若没有英文，只回复：NO_ENGLISH_TEXT";

/// 洗 OCR 回复：去围栏 / 引号 / 解释性前缀。
/// 与 `formula::parse_latex_reply` 同思路，但这里产出的是自然语言，不做 LaTeX 校验。
fn clean_ocr_reply(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.starts_with("```") {
        if let Some(nl) = s.find('\n') {
            s = s[nl + 1..].to_string();
        }
        if s.ends_with("```") {
            s.truncate(s.len() - 3);
        }
        s = s.trim().to_string();
    }
    s = s
        .trim_matches(|c: char| c == '"' || c == '\'' || c == '\u{201c}' || c == '\u{201d}')
        .to_string();
    for prefix in [
        "图中文字：",
        "图中文字:",
        "图中的英文：",
        "英文内容：",
        "The text in the image:",
        "Here is the text:",
    ] {
        if s.starts_with(prefix) {
            s = s[prefix.len()..].trim().to_string();
        }
    }
    s
}

/// 把内部错误码翻成用户能懂的一句话。
fn humanize(e: &str) -> String {
    match e {
        "timeout" => "等了太久，模型没有回完（可以重试）".to_string(),
        "empty" => "模型没给出内容".to_string(),
        "cancelled" => "已取消".to_string(),
        other => {
            // 上游 API 错误串可能很长（含 attempt 汇总），截断到 120 字符并去掉内部标记。
            let t = kmp_judge::strip_no_key_mark(other);
            format!("模型调用失败：{}", truncate(&t, 120))
        }
    }
}

fn truncate(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= n {
        return s.to_string();
    }
    format!("{}…", c[..n].iter().collect::<String>())
}

fn kind_of(card: &LangCard) -> &'static str {
    match card {
        LangCard::Word(_) => "word",
        LangCard::Sentence(_) => "sentence",
        LangCard::Passage(_) => "passage",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_english_paragraph_into_sentences() {
        let src = "This is the first sentence of the paragraph. And here is a second one, \
                   which is fairly long so that the splitter agrees to cut it. Third one!";
        let s = split_sentences(src);
        assert!(s.len() >= 2, "至少切成两句，实际：{s:?}");
        for one in &s {
            assert!(!one.trim().is_empty(), "不能产出空句");
        }
    }

    #[test]
    fn split_keeps_text_without_punctuation_whole() {
        let s = split_sentences("short text");
        assert_eq!(s, vec!["short text".to_string()]);
    }

    /// 回归（2026-12-08 用户实测）：长英文句子**不许在词中间被砍断**。
    ///
    /// 旧实现复用了学习区切句器的「段长 ≥120 强制切」，把
    /// `...towards the digital formation` 砍成了 `...digital forma`，
    /// 中文却按整句译好 ⇒ 中英对不上（用户截图里第 8 句就是这个）。
    #[test]
    fn long_sentence_is_not_cut_mid_word() {
        let src = "Only recently have we witnessed the conversion of telecommunications and \
                   consumer electronics towards the digital formation of networks.";
        assert!(src.chars().count() > 120, "前提：这句必须超过旧实现的 120 字硬切阈值");
        let s = split_sentences(src);
        assert_eq!(s.len(), 1, "一句话必须还是一位一句，实际：{s:?}");
        assert!(s[0].ends_with("networks."), "句末必须完整：{:?}", s[0]);
        assert!(s[0].contains("formation"), "不得把 formation 切成 forma：{:?}", s[0]);
    }

    /// 缩写点 / 小数点 / 省略号都不算句末。
    #[test]
    fn abbreviations_decimals_and_ellipsis_do_not_split() {
        assert_eq!(split_sentences("Mr. Smith arrived at 3.5 p.m. sharp.").len(), 1);
        assert_eq!(split_sentences("He paused... then continued.").len(), 1);
        // 真句末仍然要切
        let two = split_sentences("First one is here. Second one follows.");
        assert_eq!(two.len(), 2, "真句末必须切：{two:?}");
    }

    /// 没有标点的超长串按空白软切，且**不切碎单词**。
    #[test]
    fn unpunctuated_long_text_breaks_on_whitespace() {
        let src = vec!["word"; 80].join(" "); // 约 400 字符，无标点
        let s = split_sentences(&src);
        assert!(s.len() >= 2, "超长无标点必须软切，实际 {} 段", s.len());
        for one in &s {
            assert!(!one.starts_with(' ') && !one.ends_with(' '), "软切后不该留空白：{one:?}");
            // 每个片段必须由完整单词组成
            for w in one.split(' ') {
                assert_eq!(w, "word", "软切切碎了单词：{one:?}");
            }
        }
        // 不丢字：拼回去与原文一致
        assert_eq!(s.join(" "), src);
    }

    #[test]
    fn pairs_keep_missing_as_none() {
        let srcs = vec!["a".to_string(), "b".to_string()];
        let dst = vec![Some("甲".to_string()), None];
        let p = build_pairs(&srcs, &dst);
        assert_eq!(p[0].dst.as_deref(), Some("甲"));
        assert!(p[1].dst.is_none(), "缺译必须是 None，界面才能显形");
    }

    #[test]
    fn humanize_covers_all_internal_codes() {
        assert!(humanize("timeout").contains("重试"));
        assert!(humanize("empty").contains("没给出"));
        assert!(humanize("cancelled").contains("取消"));
        assert!(humanize("api http 500 boom").contains("模型调用失败"));
    }

    #[test]
    fn truncate_is_char_safe() {
        assert_eq!(truncate("中文中文", 2), "中文…");
        assert_eq!(truncate("ab", 5), "ab");
    }

    #[test]
    fn clean_ocr_reply_strips_fences_quotes_and_prefixes() {
        assert_eq!(clean_ocr_reply("  inevitable  "), "inevitable");
        assert_eq!(clean_ocr_reply("\"circle back\""), "circle back");
        assert_eq!(clean_ocr_reply("```\ninevitable\n```"), "inevitable");
        assert_eq!(clean_ocr_reply("图中文字：inevitable"), "inevitable");
        assert_eq!(clean_ocr_reply("The text in the image: give up"), "give up");
        // NO_ENGLISH_TEXT 由调用方判空，这里只做原样保留
        assert_eq!(clean_ocr_reply("NO_ENGLISH_TEXT"), "NO_ENGLISH_TEXT");
    }

    /// 手动验收：真实调一次图→英文识别（要真实 API Key，默认 ignore）。
    /// 用法：`KMP_LANG_OCR_IMAGE=<png路径> cargo test --lib lang::run::tests::vision_ocr_manual -- --ignored --nocapture`
    #[test]
    #[ignore = "需要真实 API Key 与测试图，手动跑"]
    fn vision_ocr_manual() {
        let path = std::env::var("KMP_LANG_OCR_IMAGE").expect("设 KMP_LANG_OCR_IMAGE 指向一张英文截图");
        let (url, _bytes) = kmp_judge::png_path_to_vision_data_url(&path).expect("图片编码失败");
        let text = read_text_from_image(&url).expect("图→文字失败");
        eprintln!("[vision_ocr_manual] 识别结果 = {:?}", text);
        assert!(!text.trim().is_empty(), "必须读出文字");
    }
}
