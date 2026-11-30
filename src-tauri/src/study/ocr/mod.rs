//! KMP 学习区 · 扫描件 OCR（离线，内嵌 ONNX Runtime）
//!
//! ── 这个模块解决什么 ───────────────────────────────────────────────────
//! 扫描件（整页一张位图、**没有文字层**）走不了既有的"字符偏移 → DOM 文本节点"锚点链：
//! DOM 里只有 `<canvas>`，映射目标**不存在**。本模块产出 **文本 + 几何**，
//! 让上层既能建文本层、又能定位字符偏移。
//!
//! ── 为什么内嵌 Rust `ort` 而不是挂 Python（master 拍板 Q1-a）───────────
//! 应用既有口径是"离线优先、用户自己的 Key 才联网"。OCR 要跑几百页，
//! 挂一个 Python 运行时是长期负担。这里用 `ort` 动态加载 `onnxruntime.dll`。
//!
//! ── 资产从哪来（**零网络**）──────────────────────────────────────────
//! `kmp-app/assets/ocr/`，由 `kmp-app/tools/fetch-ocr-assets.py` 从本机已装的
//! `onnxruntime` / `rapidocr_onnxruntime` 两个 Python 包里取出来。
//! 不从 GitHub / HuggingFace 下载：本机到 github 抖动大（实测均值 272ms、最差 1114ms），
//! 构建期下载是整个方案最脆的一环。资产**不入库**（~31 MB，可随时重建）。
//!
//! ── 设计纪律（与项目其它模块一致）─────────────────────────────────────
//! · **进程级单例**：`ort` 的 ORT DLL 只能初始化一次，模型加载 ~250ms ⇒ 用 `OnceLock`。
//! · **失败要显式**：资产缺失/校验不符/DLL 加载失败都返回 `Err` 并**记日志**，
//!   绝不静默降级成"识别出 0 行"（那与"这一页本来就没字"无法区分）。
//! · **引擎与算法分离**：PP-OCR 的具体算法在 `ppocr.rs`，本文件只管资产与生命周期。

pub mod cache;
pub mod commands;
pub mod layout;
pub mod ppocr;
#[cfg(test)]
mod probe;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub use ppocr::{OcrLine, PaddleOcr};

/// 资产文件名（与 `tools/fetch-ocr-assets.py` 的清单一一对应）。
pub const ASSET_DLL: &str = "onnxruntime.dll";
pub const ASSET_DET: &str = "ch_PP-OCRv3_det_infer.onnx";
pub const ASSET_REC: &str = "ch_PP-OCRv3_rec_infer.onnx";
const ASSET_MANIFEST: &str = "assets.json";

/// 解析 OCR 资产目录。
///
/// 查找顺序（**顺序即优先级，且只写一处**）：
///   ① `KMP_OCR_ASSETS` 环境变量（自检与换机时用，也便于测试注入）
///   ② `<exe 所在目录>/ocr/`（打包后资源与 exe 同级）
///   ③ 从 exe 目录**向上最多 5 层**找 `assets/ocr/`（开发态：
///      `src-tauri/target/debug/kmp-app.exe` → 上溯 3 层就是 `src-tauri/assets/ocr`）
///
/// 为什么用"向上找"而不是编译期 `CARGO_MANIFEST_DIR`：
/// 后者会把**构建机路径**烤进二进制（换机/打包后就是死路径），
/// 而且它只在开发态成立 —— 那类"开发能跑、打包就废"的分支属于静默失效。
pub fn assets_dir() -> Result<PathBuf, String> {
    if let Some(v) = std::env::var_os("KMP_OCR_ASSETS") {
        let p = PathBuf::from(v);
        if p.join(ASSET_DLL).is_file() {
            return Ok(p);
        }
        return Err(format!("KMP_OCR_ASSETS 指向的目录里没有 {ASSET_DLL}：{}", p.display()));
    }

    let exe = std::env::current_exe().map_err(|e| format!("取 exe 路径失败: {e}"))?;
    let Some(dir) = exe.parent() else {
        return Err("exe 没有父目录".into());
    };

    let beside = dir.join("ocr");
    if beside.join(ASSET_DLL).is_file() {
        return Ok(beside);
    }

    let mut p = dir.to_path_buf();
    for _ in 0..5 {
        let c = p.join("assets").join("ocr");
        if c.join(ASSET_DLL).is_file() {
            return Ok(c);
        }
        let Some(parent) = p.parent() else { break };
        p = parent.to_path_buf();
    }

    Err(format!(
        "找不到 OCR 资产（{ASSET_DLL} / {ASSET_DET} / {ASSET_REC}）。\
         先跑 `python kmp-app/tools/fetch-ocr-assets.py` 生成 assets/ocr/。\
         查找起点：{}",
        dir.display()
    ))
}

/// 资产是否齐备（**不校验哈希**，只查存在性；给自检做"快速失败"用）。
///
/// 为什么单独有这个：`engine()` 的加载是**惰性**的，用户第一次点某页时才跑。
/// 若资产缺失，症状是"点了没反应"，排查要跨到 OCR 内部。
/// 这里给自检一个能在**启动期**就把话说清楚的入口。
pub fn assets_present() -> Result<PathBuf, String> {
    let d = assets_dir()?;
    for f in [ASSET_DLL, ASSET_DET, ASSET_REC] {
        if !d.join(f).is_file() {
            return Err(format!("资产缺失：{}", d.join(f).display()));
        }
    }
    Ok(d)
}

/// 进程级单例引擎（`OnceLock<Result<...>>` 语义：失败也缓存，避免每次点击都重试 250ms 的加载）。
///
/// ⚠ 为什么失败也缓存：模型加载失败通常是**确定性**的（文件损坏/版本不兼容），
/// 每次点击都重试只会让"点了没反应"变成"点了卡 250ms 再没反应"。
/// 失败原因记在日志与返回值里。**⚠ 但「重置」是 no-op**（见下方 `reset_engine`）：
/// `OnceLock` 没有 `take()` ⇒ 一次加载失败在本进程内是**终局**的，修好资产要重启应用。
/// 本行原文声称「重新识别」这个动作会重置单例 —— 那条命令（原 `study_ocr_reset`）
/// 已随重构步骤 2′ 删除，这句陈述随之失效（P2-8 · 2026-10-11 订正）。
static ENGINE: OnceLock<Result<Mutex<PaddleOcr>, String>> = OnceLock::new();

fn build_engine() -> Result<Mutex<PaddleOcr>, String> {
    let dir = assets_present()?;
    // ⚠ `ort::init_from(path)`：显式给 DLL 路径，**不改环境变量**
    //   （改 `ORT_DYLIB_PATH` 是进程级副作用，在 Rust 2024 里还是 unsafe）。
    ort::init_from(dir.join(ASSET_DLL))
        .map_err(|e| format!("加载 {} 失败: {e}", ASSET_DLL))?
        .commit();
    let t0 = std::time::Instant::now();
    let eng = PaddleOcr::load(&dir)?;
    crate::log(&format!(
        "[study][ocr] 引擎就绪 dir={} 字符集={} 耗时={}ms",
        dir.display(),
        eng.charset_len(),
        t0.elapsed().as_millis()
    ));
    Ok(Mutex::new(eng))
}

/// 取引擎（首次调用触发加载）。失败时返回**同一条**错误信息。
pub fn engine() -> Result<&'static Mutex<PaddleOcr>, String> {
    ENGINE.get_or_init(build_engine).as_ref().map_err(|e| e.clone())
}

/// 重置引擎单例。**当前实现是显式 no-op**（P2-8 订正）。
///
/// 原注释称它为「重新识别」与自检收尾服务，但「重新识别」（原 `study_ocr_reset`）
/// 已随重构步骤 2′ 删除，全仓**零调用方** —— 见下方函数体的如实说明。
///
/// ⚠ 只能重置**业务侧**的句柄：`ort` 的 DLL 句柄是它自己的全局 `OnceLock`，重置不掉。
/// 这是刻意的（ORT 卸载再加载有已知的析构期崩溃），代价是"热更新模型"需要重启进程 ——
/// 而 Q3-a 是"一次冻结"，本来就不需要热更新。
pub fn reset_engine() {
    // OnceLock 没有 take()；用 `Mutex` 包一层会引入额外的锁。
    // 这里如实说明：**当前实现不支持重置**，`重新识别` 只需清缓存、不必换引擎。
    crate::log("[study][ocr] reset_engine 被调用（当前实现为 no-op：ORT 句柄进程级不可换，Q3-a 也不需要）");
}

/// 裸 base64 → 字节。接受带不带 `data:` 前缀两种写法。
///
/// 为什么要容错这两种：前端 `canvas.toDataURL()` 产出**带前缀**，
/// 而本项目的既有约定（`study_region_explain` 的入参）是**裸 base64**。
/// 只认一种的话，另一处调用就会静默失败（症状是"解出来 0 字节"）。
pub fn decode_b64(s: &str) -> Result<Vec<u8>, String> {
    let bare = match s.find(",") {
        Some(i) if s.starts_with("data:") => &s[i + 1..],
        _ => s,
    };
    base64_decode(bare)
}

/// 极简 base64 解码（标准字母表 + `=` 补齐）。
///
/// 为什么不引 `base64` crate：这里只有一个调用点、只吃标准字母表，
/// 而本批已经为 OCR 加了 6 个依赖 —— 能不加重就不加重。
fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut lut = [255u8; 256];
    for (i, c) in T.iter().enumerate() {
        lut[*c as usize] = i as u8;
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for ch in s.bytes() {
        if ch == b'=' || ch == b'\n' || ch == b'\r' {
            continue;
        }
        let v = lut[ch as usize];
        if v == 255 {
            return Err(format!("base64 里出现非法字符 0x{ch:02x}"));
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    if out.is_empty() {
        return Err("base64 解出来是空的（前端没传图？）".into());
    }
    Ok(out)
}

/// 一张图 → 若干行。`img` 必须是 **RGB8、原始像素分辨率**（不要喂屏幕上的缩略 canvas）。
pub fn recognize(img: &image::RgbImage) -> Result<Vec<OcrLine>, String> {
    let m = engine()?;
    let mut g = m.lock().map_err(|_| "OCR 引擎锁中毒".to_string())?;
    g.recognize(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚠ `assets_dir()` 会读**进程级**环境变量 `KMP_OCR_ASSETS`，而 `cargo test` 默认
    /// 多线程并行跑同一进程里的用例 —— 下面这条要改它，必须独占。
    /// （同一纪律与理由见 `cache.rs` 的 `ENV_LOCK`。）
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// ⚠ P2-7 订正（B4 · 2026-10-11）：本用例**曾经是恒真的** ——
    ///   原文是 `let e = "找不到 OCR 资产".to_string(); assert!(e.contains("OCR"));`：
    ///   自己造一个字面量、再断言它含某个子串，**全程没调用过任何被测函数**。
    ///   它永远绿，也永远证明不了任何事（假绿的标准形态）。
    ///
    /// 现在走**真实调用路径**：把 `KMP_OCR_ASSETS` 指向一个确实缺 `onnxruntime.dll`
    /// 的空目录 ⇒ `assets_dir()` 必须走①号分支，并在报错里**点名这个环境变量**。
    /// 为什么用环境变量而不是把 `assets/ocr/` 改名（原文那条顾虑成立）：改名会污染
    /// 开发环境，而 `KMP_OCR_ASSETS` 本就是 `assets_dir()` 文档化的①号入口。
    ///
    /// 能红验证：把 `assets_dir()` 里「KMP_OCR_ASSETS 指向的目录里没有」那句改掉措辞，
    /// 或让它在这条分支返回 `Ok` ⇒ 本用例立刻红。
    #[test]
    fn assets_dir_is_reported_clearly_when_missing() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let empty = std::env::temp_dir().join("kmp-ocr-assets-missing-test");
        let _ = std::fs::remove_dir_all(&empty);
        std::fs::create_dir_all(&empty).unwrap();
        std::env::set_var("KMP_OCR_ASSETS", &empty);
        let got = assets_dir();
        std::env::remove_var("KMP_OCR_ASSETS");
        let e = got.expect_err("空目录里没有 onnxruntime.dll ⇒ assets_dir() 必须报错");
        assert!(
            e.contains("KMP_OCR_ASSETS"),
            "报错没点名 KMP_OCR_ASSETS ⇒ 用户照提示改不对地方：{e}"
        );
        assert!(
            e.contains(ASSET_DLL),
            "报错没点出缺的是哪个文件（{ASSET_DLL}）：{e}"
        );
    }

    #[test]
    fn asset_names_stay_in_sync_with_fetch_script() {
        // 单向断言：常量名必须出现在 fetch 脚本里 —— 改一处漏一处时立刻红
        let script = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tools/fetch-ocr-assets.py"
        ));
        for f in [ASSET_DLL, ASSET_DET, ASSET_REC] {
            assert!(
                script.contains(f),
                "资产名 {f} 没出现在 tools/fetch-ocr-assets.py 里 —— 两处已漂移"
            );
        }
    }
}
