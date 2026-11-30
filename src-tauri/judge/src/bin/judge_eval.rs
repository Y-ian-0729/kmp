// KMP M3 判读质量评测 harness（临时，跑完即删）
// 用法: judge_eval base | fixed    （base=旧 prompt/含 schema 矛盾；fixed=修正后的 model_prompt_json）
use std::time::Instant;
use kmp_judge::{normalize, ollama_judge_with_prompt, JudgeContextPacket, OllamaCfg, TextSource};

struct Sample {
    id: usize,
    cat: &'static str,
    text: &'static str,
    window: &'static str,
}
impl Sample {
    fn pkt(&self) -> JudgeContextPacket {
        let j = format!(r#"{{"window":{{"title":"{}","process_name":"app"}},"focus":{{"name":"{}","selected_text":null,"control_type":"ControlType.Window"}},"ocr":{{"text":{},"source":"ocr:win","engine":"windows_media_ocr","confidence":0.9,"low_quality":false}},"error":null,"probe_ms":30}}"#,
            self.window, self.window, serde_json::to_string(self.text).unwrap());
        serde_json::from_str(&j).unwrap()
    }
}

const SAMPLES: &[Sample] = &[
    Sample { id: 1, cat: "ZH",   text: "保存", window: "App" },
    Sample { id: 2, cat: "ZH",   text: "网络连接失败", window: "App" },
    Sample { id: 3, cat: "ZH",   text: "隐私设置", window: "App" },
    Sample { id: 4, cat: "ZH",   text: "点击确定以继续", window: "App" },
    Sample { id: 5, cat: "EN",   text: "Save Changes", window: "App" },
    Sample { id: 6, cat: "EN",   text: "Connection lost, retrying", window: "App" },
    Sample { id: 7, cat: "EN",   text: "Proceed to checkout", window: "App" },
    Sample { id: 8, cat: "CODE", text: "fn main() -> ()", window: "App" },
    Sample { id: 9, cat: "CODE", text: "let x = 42;", window: "App" },
    Sample { id: 10, cat: "CODE", text: "await fetch('/api/data')", window: "App" },
    Sample { id: 11, cat: "MIXED", text: "Python 3.11 安装向导", window: "App" },
    Sample { id: 12, cat: "MIXED", text: "iOS15 设置勿扰模式", window: "App" },
];

/// 复刻旧版（含 schema 矛盾）prompt，用于基线对比。
fn base_prompt(pkt: &JudgeContextPacket) -> String {
    let ji = normalize(pkt);
    let src = match ji.text_source {
        TextSource::Uia => "UIA(focus)选中文本",
        TextSource::Ocr => "OCR 文本（low_quality=false 已校验）",
        TextSource::None => "none",
    };
    format!(
        "依据[{}]判读以下内容：\n{}\n请给出简洁解释；并显式声明你依据的文本来源(text_source)。\n\n请仅输出一个严格 JSON 对象（不要 ``` 围栏、不要任何额外文字或解释），schema 如下：\n{{\"judgement\": string, \"confidence\": number|null, \"keywords\": [string], \"note\": string|null}}\njudgement 为日用简洁解释；keywords 为要点列表；confidence 0~1；无法解释时 judgement 填\"语境不足\"并置 note。",
        src, ji.text.clone().unwrap_or_default()
    )
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "fixed".into());
    let cfg = OllamaCfg::default();
    println!("[EVAL] mode={mode} samples={}", SAMPLES.len());
    for s in SAMPLES {
        let pkt = s.pkt();
        let prompt = if mode == "base" { base_prompt(&pkt) } else { kmp_judge::model_prompt_json(&pkt) };
        let t = Instant::now();
        match ollama_judge_with_prompt(&prompt, &cfg) {
            Ok(out) => {
                let gv = &out.parsed;
                println!("[RESULT] id={} cat={} text={:?} verdict={:?} confidence={:?} empty_judgement={} ms={}",
                    s.id, s.cat, s.text, gv.judgement, gv.confidence, gv.judgement.trim().is_empty(), t.elapsed().as_millis());
            }
            Err(e) => println!("[RESULT] id={} cat={} text={:?} ERROR={}", s.id, s.cat, s.text, e),
        }
    }
    println!("[DONE]");
    // 预热并常驻，后续再跑 fixed 时模型热
    let _ = kmp_judge::pre_warm_ollama(&cfg);
}