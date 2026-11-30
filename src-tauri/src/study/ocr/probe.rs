//! OCR **交叉验证探针**：把 Rust 的实现与 Python（rapidocr）在同图上的输出比对。
//!
//! ── 为什么必须有这个探针 ──────────────────────────────────────────────
//! `ppocr.rs` 是"逐条对齐 Python"的移植，但"对齐"这件事**只能靠比对来证明**，
//! 不能靠"我照着抄了"。而比对的唯一可信基准就是 Python 侧的原实现。
//!
//! ── 一个关键的公平性问题 ──────────────────────────────────────────────
//! Python 的 rec 输入宽度是 `int(48 * max_wh_ratio)` —— **没有上界**，
//! 一整行会被放大到 48×2400 送进模型。而我在生产口径里加了上界（提速）：`ppocr::REC_MAX_W`。
//! ⛔ **真值以那份源码为准，不要在注释里另抄一个数** —— 本行此前写的是 640，
//!    而生产值早已改成 2560（640 恰恰是「会把公式行压扁」那个**被否掉的**实验值）。
//!    「读注释的人拿一个错的数去定阈值」与「跑错构建目标拿到假绿」是同一族病。
//! ⇒ 直接拿"我加上限的版本"去比 Python 会得到一堆"差几个字"，
//!   而那些差异**不是实现错误，是口径差异** —— 这种假阳性会把真正的 bug 淹掉。
//! 所以探针跑**两遍**：
//!   · `unbounded`（`rec_max_w = u32::MAX`）→ 与 Python 苹果对苹果，用来判**对错**
//!   · `capped`（生产值 `ppocr::REC_MAX_W`）→ 用来量**提速多少、代价是什么**
//!
//! 跑法（需要资产 + 一张真书页图）：
//! ```text
//! set KMP_OCR_IMG=...\native_p300.png
//! set KMP_OCR_OUT=...\_rust_ocr.json
//! cargo test --lib study::ocr::probe -- --ignored --nocapture
//! ```
//!
//! ⚠ **`--lib` 不是 `--bin`**：本探针住在**库**里（`src/study/ocr/probe.rs`），
//!   写成 `--bin kmp-app` 时 cargo 会**跑 0 个测试却 exit 0** ——
//!   看上去「跑过了」，其实一条都没跑。这是本项目「假绿」里最便宜的一种：
//!   它不需要任何人改错代码，只要照抄一行过时的文档就会中招。

use super::ppocr::PaddleOcr;
use serde_json::json;
use std::path::PathBuf;

/// 探针本体：**复用生产同一条 `engine()` 初始化路径**。
///
/// ⚠ 第一版这里直接 `PaddleOcr::load(assets)`，绕过了 `ort::init_from` ——
///   那会撞 "attempted to use ort APIs before initializing"，而且**测的也不是生产路径**。
///   走单例还有个好处：模型只加载一次，计时是**纯推理**，不含 250ms 加载。
fn run_once(
    eng: &mut PaddleOcr,
    img: &image::RgbImage,
    cap: u32,
) -> Result<(u128, Vec<serde_json::Value>), String> {
    eng.set_rec_max_w(cap);
    let (lines, det_ms, rec_ms) = eng.recognize_timed(img)?;
    let ms = det_ms + rec_ms;
    println!("    det={det_ms}ms rec={rec_ms}ms（{} 行）", lines.len());
    let detail = lines
        .iter()
        .map(|l| {
            let (x, y, w, h) = l.bbox();
            json!({
                "text": l.text,
                "score": (l.score * 1000.0).round() / 1000.0,
                "x": x.round(), "y": y.round(),
                "w": w.round(), "h": h.round(),
            })
        })
        .collect();
    Ok((ms, detail))
}

#[test]
#[ignore = "需要 OCR 资产 + 真书页图（用 KMP_OCR_IMG 指定）；不属于常规回归"]
fn cross_validate_against_python() {
    let Ok(img_path) = std::env::var("KMP_OCR_IMG") else {
        println!("跳过：未设 KMP_OCR_IMG");
        return;
    };
    let assets = super::assets_present().expect("OCR 资产缺失");
    let img = image::open(&img_path).expect("读图失败").to_rgb8();
    println!("图 = {img_path} = {}x{}", img.width(), img.height());
    println!("资产 = {}", assets.display());

    let handle = super::engine().expect("引擎加载失败");
    let mut eng = handle.lock().map_err(|_| "引擎锁中毒").expect("拿引擎锁");

    // ① 无上限（与 Python 同口径）—— 用来判对错
    let (ms_free, lines_free) = run_once(&mut eng, &img, u32::MAX).expect("unbounded 跑失败");
    println!("[unbounded] {ms_free} ms / {} 行", lines_free.len());

    // ② 生产上限 —— 用来量代价
    let (ms_cap, lines_cap) =
        run_once(&mut eng, &img, super::ppocr::REC_MAX_W).expect("capped 跑失败");
    println!("[capped={}] {ms_cap} ms / {} 行", super::ppocr::REC_MAX_W, lines_cap.len());

    if let Ok(out) = std::env::var("KMP_OCR_OUT") {
        let payload = json!({
            "img": img_path,
            "width": img.width(), "height": img.height(),
            "rec_max_w_prod": super::ppocr::REC_MAX_W,
            "unbounded": { "ms": ms_free, "count": lines_free.len(), "lines": lines_free },
            "capped":    { "ms": ms_cap,  "count": lines_cap.len(),  "lines": lines_cap  },
        });
        let p = PathBuf::from(&out);
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::write(&p, serde_json::to_string_pretty(&payload).unwrap())
            .expect("写探针结果失败");
        println!("结果 -> {out}");
    } else {
        for l in &lines_free {
            println!("  {l}");
        }
    }
}
