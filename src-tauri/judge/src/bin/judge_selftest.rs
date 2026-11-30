// KMP M3 自检：用四类真实 ContextPacket 样本跑 Judge，打印可回溯的四行结果。
// 运行：cargo run --bin judge_selftest（仅编译 kmp_judge + 本 bin，不编译 tauri）

use kmp_judge::{judge, judge_from_json, normalize, JudgeContextPacket, TextSource};

// 已用真实探针载荷 / schema 实测填写的四类样本：
const S1_UIA_HAS_TEXT: &str = r#"{"window":{"title":"Program Manager","process_name":"explorer"},"focus":{"name":"此电脑","selected_text":"此电脑","text_source":"uia:value"},"ocr":null,"error":null,"probe_ms":33}"#;

const S2_UIA_EMPTY_OCR_OK: &str = r#"{"window":{"title":"TraeWork CN","process_name":"TRAE SOLO CN","process_path":"D:\\TRAE SOLO CN\\TRAE SOLO CN.exe"},"focus":{"name":"TraeWork CN","selected_text":null,"control_type":"ControlType.Window","class_name":"Chrome_WidgetWin_1"},"ocr":{"text":"Hello World KMP contract test","source":"ocr:win","engine":"windows_media_ocr","confidence":0.98,"low_quality":false},"error":null,"probe_ms":37}"#;

const S3_OCR_LOW_QUALITY: &str = r#"{"window":{"title":"TraeWork CN","process_name":"TRAE SOLO CN","process_path":"D:\\TRAE SOLO CN\\TRAE SOLO CN.exe"},"focus":{"name":"TraeWork CN","selected_text":null,"control_type":"ControlType.Window","class_name":"Chrome_WidgetWin_1"},"ocr":{"text":"态 后 拖 卩 刊","source":"ocr:win","engine":"windows_media_ocr","confidence":1.0,"low_quality":true,"quality":"agree=5,lenMax=5,scatter=True,maxRun=1,method=upscale3x"},"error":null,"probe_ms":61}"#;

const S4_ALL_MISSING: &str = r#"{"window":{"title":"TraeWork CN","process_name":"TRAE SOLO CN"},"focus":{"name":"TraeWork CN","selected_text":null,"control_type":"ControlType.Window","class_name":"Chrome_WidgetWin_1"},"ocr":null,"error":null,"probe_ms":34}"#;

fn main() {
    println!("[JUDGE-SELFTEST] M3 输入契约 · 四类样本判读（来源可回溯）");
    let cases = [
        ("① UIA 有文本", S1_UIA_HAS_TEXT),
        ("② UIA 无 + OCR 可用(low_quality=false)", S2_UIA_EMPTY_OCR_OK),
        ("③ OCR low_quality=true", S3_OCR_LOW_QUALITY),
        ("④ 三者全缺", S4_ALL_MISSING),
    ];

    let mut exit_fail = false;
    for (label, payload) in cases {
        let pkt: JudgeContextPacket = serde_json::from_str(payload).expect("载荷解析失败");
        let ji = normalize(&pkt);
        let v = judge(&ji);
        println!("----------------------------------------");
        println!("{label}");
        println!("  输入  -> text={:?} source={:?} lowq_excluded={} insufficient={}",
                 ji.text, ji.text_source, ji.ocr_low_quality_excluded, ji.context_insufficient);
        println!("  打包prompt -> {}", kmp_judge::package_model_input(&pkt));
        println!("  判读  -> {:?}", v.verdict);
        println!("  回溯  -> evidence_source={:?} evidence_text={:?}", v.evidence_source, v.evidence_text);
    }

    // ── 契约不变式断言 ──
    let s3: JudgeContextPacket = serde_json::from_str(S3_OCR_LOW_QUALITY).unwrap();
    let ji3 = normalize(&s3);
    let ok3 = ji3.text.is_none() && ji3.ocr_low_quality_excluded && ji3.context_insufficient;
    println!("[断言] ③ low_quality=true 未进入判读依据 (text=None, ocr_low_quality_excluded=true): {}", ok3);
    if !ok3 { exit_fail = true; }

    let s4: JudgeContextPacket = serde_json::from_str(S4_ALL_MISSING).unwrap();
    let ji4 = normalize(&s4);
    let v4 = judge(&ji4);
    let ok4 = ji4.context_insufficient && v4.verdict.contains("语境不足") && v4.evidence_text.is_none();
    println!("[断言] ④ 全缺输出『语境不足』而非编造 (insufficient + verdict含语境不足 + evidence_text=None): {}", ok4);
    if !ok4 { exit_fail = true; }

    let s1: JudgeContextPacket = serde_json::from_str(S1_UIA_HAS_TEXT).unwrap();
    let ji1 = normalize(&s1);
    let ok1 = ji1.text_source == TextSource::Uia && !ji1.context_insufficient
        && ji1.text.as_deref() == Some("此电脑");
    println!("[断言] ① UIA 优先落地 (source=Uia, text=此电脑): {}", ok1);
    if !ok1 { exit_fail = true; }

    let s2: JudgeContextPacket = serde_json::from_str(S2_UIA_EMPTY_OCR_OK).unwrap();
    let ji2 = normalize(&s2);
    let ok2 = ji2.text_source == TextSource::Ocr && ji2.text.is_some() && !ji2.context_insufficient;
    println!("[断言] ② UIA 无文本时采信 OCR(low_quality=false) (source=Ocr): {}", ok2);
    if !ok2 { exit_fail = true; }

    // 可回溯性：三个确定判读结论均带 evidence_source
    let ok_trace = judge_from_json(S1_UIA_HAS_TEXT).unwrap().evidence_source == TextSource::Uia
        && judge_from_json(S2_UIA_EMPTY_OCR_OK).unwrap().evidence_source == TextSource::Ocr
        && judge_from_json(S3_OCR_LOW_QUALITY).unwrap().evidence_source == TextSource::None;
    println!("[断言] 判读结论可回溯文本来源 (uia/ocr/none): {}", ok_trace);
    if !ok_trace { exit_fail = true; }

    println!("----------------------------------------");
    println!("[JUDGE-SELFTEST] RESULT: {}", if exit_fail { "FAIL" } else { "PASS" });
    std::process::exit(if exit_fail { 1 } else { 0 });
}