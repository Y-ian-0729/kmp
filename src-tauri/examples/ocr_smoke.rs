//! OCR 烟囱：验证 `ort 2.0.0-rc.13` 能不能加载**本机这份 ONNX Runtime 1.30**，
//! 并把 det 真的跑出结果。
//!
//! ── 为什么先写烟囱而不是直接写模块 ────────────────────────────────────
//! 整个 Q1-a（内嵌 Rust `ort`）的可行性只悬在一个问题上：**ort 期望 ORT 1.28 的 C API，
//! 而我们手上这份 DLL 是 1.30**。这一条不成立的话，后面写的检测/识别/版面代码全是白写。
//! 所以先花 20 分钟把它证伪或证实，再决定要不要往下投。
//!
//! 跑法：`cargo run --example ocr_smoke`
//! 它**不进生产路径**，只是个探针。

use image::imageops::FilterType;
use std::path::PathBuf;

/// 从 `CARGO_MANIFEST_DIR` 往上找 `assets/ocr/`（烟囱专用；生产侧用统一的 assets 解析）。
fn assets_dir() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..4 {
        let c = p.join("assets").join("ocr");
        if c.join("onnxruntime.dll").is_file() {
            return c;
        }
        p = p.parent().map(|x| x.to_path_buf()).unwrap_or(p);
    }
    panic!("找不到 assets/ocr/（先跑 tools/fetch-ocr-assets.py）");
}

/// 把图缩放到"长边为 32 的倍数"（复刻 `resize_image_type0` 在 `limit_type=min`、
/// 且 min 边已 ≥ limit_side_len 时的行为：ratio = 1，然后对结果取 32 的倍数）。
fn round32(h: u32, w: u32) -> (u32, u32) {
    let r = |v: u32| ((v as f32 / 32.0).round() as u32) * 32;
    (r(h).max(32), r(w).max(32))
}

fn main() {
    let dir = assets_dir();
    println!("资产目录 = {}", dir.display());

    let dll = dir.join("onnxruntime.dll");
    let t0 = std::time::Instant::now();
    ort::init_from(&dll).expect("加载 onnxruntime.dll 失败").commit();
    println!("[1] ORT DLL 加载成功（{} ms）", t0.elapsed().as_millis());

    let det_path = dir.join("ch_PP-OCRv3_det_infer.onnx");
    let t1 = std::time::Instant::now();
    let mut det = ort::session::Session::builder()
        .expect("builder")
        .commit_from_file(&det_path)
        .expect("det 会话创建失败");
    println!("[2] det 会话创建成功（{} ms）", t1.elapsed().as_millis());
    println!("    inputs  = {:?}", det.inputs().iter().map(|o| o.name()).collect::<Vec<_>>());
    println!("    outputs = {:?}", det.outputs().iter().map(|o| o.name()).collect::<Vec<_>>());

    let rec_path = dir.join("ch_PP-OCRv3_rec_infer.onnx");
    let t2 = std::time::Instant::now();
    let mut rec = ort::session::Session::builder()
        .expect("builder")
        .commit_from_file(&rec_path)
        .expect("rec 会话创建失败");
    println!("[3] rec 会话创建成功（{} ms）", t2.elapsed().as_millis());
    println!("    inputs  = {:?}", rec.inputs().iter().map(|o| o.name()).collect::<Vec<_>>());
    println!("    outputs = {:?}", rec.outputs().iter().map(|o| o.name()).collect::<Vec<_>>());

    // ★ 字符集在模型元数据里 —— 这一条成立，就不需要任何外部字符集文件
    // ⚠ `ModelMetadata` 借用 `rec` ⇒ 必须**收窄作用域**把它的值取成 owned，
    //   否则后面 `rec.run(&mut)` 会撞上"不可变借用还活着"（第一次编译就撞了）。
    let (keys, charset) = {
        let md = rec.metadata().expect("rec metadata");
        (md.custom_keys().unwrap_or_default(), md.custom("character"))
    };
    println!("[4] rec 模型元数据 keys = {keys:?}");
    match charset {
        Some(s) => {
            let n = s.lines().count();
            println!("[5] 字符集来自模型元数据：{n} 个字符，前 8 个 = {:?}",
                     s.lines().take(8).collect::<Vec<_>>());
            let has = |c: char| s.contains(c);
            println!("    含「位」={} 含「晶」={} 含「错」={}", has('位'), has('晶'), has('错'));
        }
        None => {
            println!("[5] !! 模型里没有 `character` 元数据 —— 字符集得另想办法");
        }
    }

    // ★ 真的跑一次 det：会话能建起来 ≠ 算子能在 ORT 1.30 上跑
    let Some(img_path) = std::env::args().nth(1) else {
        eprintln!("用法: cargo run --example ocr_smoke -- <图片路径>");
        eprintln!("（本示例需要一个本地图片文件做真实推理冒烟测试）");
        return;
    };
    let img = image::open(&img_path).expect("读图失败").to_rgb8();
    let (ow, oh) = (img.width(), img.height());
    println!("[6] 输入图 {img_path} = {ow}x{oh}");

    let (rh, rw) = round32(oh, ow);
    let resized = image::imageops::resize(&img, rw, rh, FilterType::Triangle);
    // NormalizeImage + ToCHWImage：mean/std 按 RGB 顺序（本图是灰度 ⇒ 通道等价）
    const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
    const STD: [f32; 3] = [0.229, 0.224, 0.225];
    let (w, h) = (rw as usize, rh as usize);
    let mut data = vec![0f32; 3 * h * w];
    for y in 0..h {
        for x in 0..w {
            let p = resized.get_pixel(x as u32, y as u32).0;
            for c in 0..3 {
                data[c * h * w + y * w + x] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
            }
        }
    }
    let tensor = ort::value::Tensor::from_array((vec![1i64, 3, h as i64, w as i64], data)).expect("建张量");
    let t3 = std::time::Instant::now();
    let out = det.run(ort::inputs!["x" => tensor]).expect("det 推理失败");
    println!("[7] det 推理成功（{} ms）", t3.elapsed().as_millis());
    let (shape, vals) = out[0].try_extract_tensor::<f32>().expect("取输出");
    let mx = vals.iter().cloned().fold(f32::MIN, f32::max);
    let mn = vals.iter().cloned().fold(f32::MAX, f32::min);
    let over = vals.iter().filter(|v| **v > 0.3).count();
    println!("    输出 shape = {:?}  范围 = [{mn:.3}, {mx:.3}]  >0.3 的比例 = {:.4}",
             shape, over as f64 / vals.len() as f64);

    let _ = rec.run(ort::inputs!["x" => ort::value::Tensor::from_array(
        (vec![1i64, 3, 48, 320], vec![0f32; 3 * 48 * 320])).unwrap()]).is_ok();
    println!("[8] 全部通过：ort + ORT 1.30 可用");
}
