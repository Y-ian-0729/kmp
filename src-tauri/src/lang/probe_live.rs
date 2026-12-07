// 一次性联调探针（用完即删）：把真实模型接到真实 prompt 与真实解析器上，
// 验证「提示词要的东西」和「解析器期待的东西」在真实输出里对得上，
// 并把解析出的卡导成 JSON —— 那份 JSON 直接喂给前端渲染验证，
// 保证「界面上看到的卡片」就是「模型真的回的卡片」，不是手编的假数据。
//
// 全部 `#[ignore]`：要联网、要花 token，`cargo test --lib` 默认不跑。
// 跑法：`cargo test --lib probe_dump -- --ignored --nocapture`
use super::*;
use crate::lang::run::LANG_MAX_TOKENS;
use crate::lang::{parse, prompt, LangCard, Tier};

fn call(p: String) -> String {
    println!("\n========== PROMPT ({} chars) ==========", p.chars().count());
    let rt = crate::kmp_runtime();
    let full = rt.block_on(async {
        use futures_util::StreamExt;
        let mut s = kmp_judge::stream_plan(p, LANG_MAX_TOKENS, None).await;
        let mut acc = String::new();
        while let Some(c) = s.next().await {
            if c.is_error {
                println!("[STREAM][error] {}", c.text);
            } else {
                acc.push_str(&c.text);
            }
            if c.done {
                break;
            }
        }
        acc
    });
    println!("\n---------- RAW ({} chars) ----------\n{}", full.chars().count(), full);
    full
}

/// 跑三档，把解析结果写成一份 JSON 数组，供前端渲染验证。
#[test]
#[ignore]
fn probe_dump() {
    let mut cards: Vec<serde_json::Value> = Vec::new();

    let raw = call(prompt::word_prompt("inevitable"));
    match parse::parse_lang_card(&raw) {
        Ok(c) => {
            println!("\n---------- PARSED ----------\n{:#?}", c);
            cards.push(serde_json::to_value(&c).unwrap());
        }
        Err(e) => panic!("word 解析失败: {:?} / {}", e, e.user_message()),
    }

    let raw = call(prompt::sentence_prompt("Let's circle back on this tomorrow."));
    match parse::parse_lang_card(&raw) {
        Ok(c) => {
            println!("\n---------- PARSED ----------\n{:#?}", c);
            cards.push(serde_json::to_value(&c).unwrap());
        }
        Err(e) => panic!("sentence 解析失败: {:?} / {}", e, e.user_message()),
    }

    let text = "The committee acknowledged that the timeline had slipped. \
                We should circle back on the budget before it becomes a problem. \
                Nothing has been decided yet.";
    let sents = crate::lang::run::split_sentences(text);
    let raw = call(prompt::passage_prompt(&sents, &[]));
    let r = parse::parse_passage(&sents, &raw);
    let gloss = parse::parse_glossary(&raw);
    println!("\n---------- PASSAGE ----------\n{:#?}", r);
    println!("\n---------- GLOSSARY ----------\n{:#?}", gloss);
    assert!(r.missed.is_empty(), "长文漏译: {:?}", r.missed);
    assert!(!gloss.is_empty(), "生词表是空的 —— 提示词第 6 条没有生效");
    assert!(
        gloss.iter().all(|g| !g.zh.is_empty()),
        "有生词没有释义: {:?}",
        gloss
    );
    let card = LangCard::Passage(crate::lang::PassageCard {
        pairs: r.pairs,
        glossary: gloss,
        level: None,
    });
    cards.push(serde_json::to_value(&card).unwrap());

    let out = std::env::temp_dir().join("kmp-lang-cards.json");
    std::fs::write(&out, serde_json::to_string_pretty(&cards).unwrap()).unwrap();
    println!("\n>>> 已写出 {} 张卡到 {}", cards.len(), out.display());
}

/// 只跑一个词条（改动提示词后快速回归用）。
#[test]
#[ignore]
fn probe_word() {
    let raw = call(prompt::word_prompt("serendipity"));
    match parse::parse_lang_card(&raw) {
        Ok(c) => println!("\n---------- PARSED ----------\n{:#?}", c),
        Err(e) => panic!("解析失败: {:?} / {}", e, e.user_message()),
    }
}
