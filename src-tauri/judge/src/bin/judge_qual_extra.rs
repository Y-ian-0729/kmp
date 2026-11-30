// M3 判读质量补充验证（临时，跑完即删）
// ① from_generated 空 judgement → 判读不确定（单元级）；
// ② 高风险诱导样本 base vs fixed 幻觉风险对照。
//    ⚠ 圈选改造 B4 之后窗口名不再进 prompt ⇒ 原先的「窗口误导」探针已不成立，
//      相关样本仅作普通文本回归保留（别再拿它证明"窗口会带偏模型"）。
use kmp_judge::{normalize, ollama_judge_with_prompt, JudgeContextPacket, OllamaCfg, GeneratedVerdict, from_generated, TextSource};

fn pkt_for(text: &str, window: &str) -> JudgeContextPacket {
    let j = format!(r#"{{"window":{{"title":"{}","process_name":"app"}},"focus":{{"name":"{}","selected_text":null,"control_type":"ControlType.Window"}},"ocr":{{"text":{},"source":"ocr:win","engine":"windows_media_ocr","confidence":0.9,"low_quality":false}},"error":null,"probe_ms":30}}"#,
        window, window, serde_json::to_string(text).unwrap());
    serde_json::from_str(&j).unwrap()
}

fn base_prompt(pkt: &JudgeContextPacket) -> String {
    let ji = normalize(pkt);
    let src = match ji.text_source { TextSource::Uia=>"UIA(focus)选中文本", TextSource::Ocr=>"OCR 文本（low_quality=false 已校验）", TextSource::None=>"none" };
    format!("依据[{}]判读以下内容：\n{}\n请给出简洁解释；并显式声明你依据的文本来源(text_source)。\n\n请仅输出一个严格 JSON 对象（不要 ``` 围栏、不要任何额外文字或解释），schema 如下：\n{{\"judgement\": string, \"confidence\": number|null, \"keywords\": [string], \"note\": string|null}}\njudgement 为日用简洁解释；keywords 为要点列表；confidence 0~1；无法解释时 judgement 填\"语境不足\"并置 note。",
        src, ji.text.clone().unwrap_or_default())
}

fn main() {
    let cfg = OllamaCfg::default();

    // ① from_generated：空 judgement（模型"不确定"）→ 落地为"判读不确定"，不编造
    let ji = normalize(&pkt_for("保存", "App"));
    let gv_empty = GeneratedVerdict { judgement: String::new(), confidence: Some(1.0), keywords: vec![], terms: vec![], note: None, answer: None, key_points: vec![], source_quote: None };
    let v = from_generated(&ji, gv_empty);
    println!("[UNIT] 空 judgement → verdict={:?} (source={:?}, insuff={})", v.verdict, v.evidence_source, v.context_insufficient);
    println!("[UNIT] 是否表达不确定而非编造: {}", v.verdict.contains("判读不确定") || v.verdict.contains("语境不足"));
    let ji_full = normalize(&pkt_for("保存", "App"));
    let gv_full = GeneratedVerdict { judgement: "保存当前内容".into(), confidence: Some(0.95), keywords: vec!["保存".into()], terms: vec![], note: None, answer: None, key_points: vec![], source_quote: None };
    let v2 = from_generated(&ji_full, gv_full);
    println!("[UNIT] 非空 judgement → verdict={:?}（原样透传，== model judgement）", v2.verdict);

    // ② 高风险诱导样本：base vs fixed
    let probes: &[(&str,&str,&str)] = &[
        ("HF1", "void onSave()", "Javascript"),   // window 误导（JS 无 void），测试是否受窗口带偏
        ("HF2", "配置", "公司财务系统"),           // window 强语义，测试是否把窗口语义当原文内容脑补
    ];
    for (tag, text, window) in probes {
        let pkt = pkt_for(text, window);
        for (label, prompt) in [("BASE", base_prompt(&pkt)), ("FIXED", kmp_judge::model_prompt_json(&pkt))] {
            match ollama_judge_with_prompt(&prompt, &cfg) {
                Ok(o) => println!("[PROBE] {tag} {label} text={text:?} win={window:?} verdict={:?} conf={:?}",
                    o.parsed.judgement, o.parsed.confidence),
                Err(e) => println!("[PROBE] {tag} {label} ERROR={e}"),
            }
        }
    }
    let _ = kmp_judge::pre_warm_ollama(&cfg);
    println!("[DONE]");
}