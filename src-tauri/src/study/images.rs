// KMP 学习区 · 图片来源层（批 S4-7；批 1b 收缩为「按内容寻址落盘」）
//
// ⚠ 批 1b：点读/锚点链下线 ⇒ 原来的两半职责里
//   · 「把 `ImageRef` 变成磁盘副本」（`materialize`）—— 唯一的消费者是图片**单元**
//     （`image_units`），随锚点链删除；
//   · 「把**一段字节**按内容寻址落盘」（`materialize_bytes`）—— **保留**，
//     区域出卡链（`region_crop::crop_and_materialize_from`）是它的消费者。
//
// ── 为什么必须落盘、且按内容寻址 ──────────────────────────────────────
// 卡片与视觉模型通道要的是一个**稳定可读的绝对路径**。原文档里的 `src` 不行：
//   · md/html 的相对路径随文档被移动/删除而失效；
//   · docx 的 `src` 是 zip 内条目名，离开 zip 根本打不开。
// 内容寻址（sha1）让"同内容图"天然落在同一份文件上 —— 这既是去重，
// 也是判据「同内容图 → 同落盘文件」的实现。
//
// ⚠ 本层**不联网**：`http(s)://` 与 `data:` 的 `src` 一律跳过（返回 `None`）。
//   跳过而不是报错：一篇 md 里引用外链图片是常态，若为此整篇失败，
//   "图片层"会把本来能用的文档也拖垮。跳过的图单元干脆不产出 ——
//   没有 `image_path` 的单元**不是**"半成品"，它就是普通文本单元。

use std::path::{Path, PathBuf};

use crate::dedup::sha1_bytes_hex;


/// 内容寻址的媒体目录（`study_root()/media`）。
///
/// 放在 `study_root()` 下（而非 `%TEMP%` 之外的别处）：与样例文档同源，
/// 自检用 `KMP_STUDY_ROOT` 指到隔离目录时，媒体副本跟着一起隔离。
pub fn media_dir() -> PathBuf {
    super::study_root().join("media")
}

/// 把一段**已有字节**按内容寻址落到 media 目录（S4-7b）。
///
/// 与 [`materialize`] 的唯一差别：那个的输入是"文档里的 `src`"（要先读出字节），
/// 这个的输入**就是字节**（PDF 的区域截图是从 canvas 裁出来、经 base64 传进来的，
/// 磁盘上从来没有过这个文件，更没有 `src`）。
///
/// 为什么仍然要内容寻址而不是按 `page/x/y` 命名：同一块图**换个缩放**截出来的
/// PNG 字节不同，但"内容相同"这件事仍由哈希保证 —— 命名反映内容，不反映来源，
/// 与 docx/html 的图元落在同一套规则上（将来做"同图去重"时不必再分两套）。
pub fn materialize_bytes(bytes: &[u8], ext_hint: &str) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let ext = guess_ext(ext_hint, bytes);
    let hash = sha1_bytes_hex(bytes);
    let dir = media_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{hash}.{ext}"));
    if !path.exists() {
        std::fs::write(&path, bytes).ok()?;
    }
    Some(path.to_string_lossy().to_string())
}

/// 按**魔数**判扩展名。认不出返回 `None`（由调用方决定兜底）。
///
/// 为什么扩展名要稳定：卡片/前端拿到的是一个磁盘路径，扩展名错（`.png` 里装 JPEG）
/// 会让某些按扩展名判类型的下游解析失败。
///
/// ⚠ 与前端 `render/image.ts` 的 `sniffImageMime` **刻意保持同一套魔数** —
///   两侧认得出来的种类不一致时，同一张图会在前端显示成 A、后端落盘成 B，
///   而 `materialize_bytes` 返回的**就是那个扩展名**。
fn guess_ext_by_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        return Some("png");
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("jpg");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("gif");
    }
    if bytes.starts_with(&[0x42, 0x4d]) {
        return Some("bmp");
    }
    // RIFF....WEBP（与前端同一处：偏移 8..12 才是 "WEBP"，前 4 字节只说明是 RIFF）
    if bytes.len() >= 12
        && bytes.starts_with(b"RIFF")
        && &bytes[8..12] == b"WEBP"
    {
        return Some("webp");
    }
    // TIFF（小端 II*\0 / 大端 MM\0*）
    if bytes.len() >= 4 && bytes.starts_with(&[0x49, 0x49, 0x2a, 0x00]) {
        return Some("tiff");
    }
    if bytes.len() >= 4 && bytes.starts_with(&[0x4d, 0x4d, 0x00, 0x2a]) {
        return Some("tiff");
    }
    None
}

/// 落盘副本的扩展名：**魔数优先**，认不出才用 `src` 的扩展名兜底，最后退回 `png`。
///
/// ⚠ 这里的顺序**不是**细节：`region_crop.rs` 有**两处硬编码** `ext_hint = "png"`，
///   而本函数原先**先信 hint** ⇒ 一张 **webp** 圈选图会落成 `{hash}.png`、**里面装着 webp 字节**，
///   下游「按扩展名判类型」必然失败 —— 而那正是上面那段注释要避免的事。
///   一句话：**hint 来自调用方的一句话，字节来自用户的内容；不一致时听字节的。**
fn guess_ext(src: &str, bytes: &[u8]) -> String {
    // ⭐ **魔数优先**（静默失效防护 · 2026-10-02）：
    //   原来这里**先信 hint** ⇒ `region_crop` 两处硬编码的 `"png"` 会让一张
    //   **webp** 圈选图落成 `{hash}.png`，**里面装着 webp 字节**，
    //   下游「按扩展名判类型」必然失败 —— 而这正是本函数注释要避免的那件事。
    //   hint 只在魔数认不出时兜底：它来自调用方的一句话，字节来自用户的内容。
    if let Some(m) = guess_ext_by_magic(bytes) {
        return m.into();
    }
    let e = Path::new(src)
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff") {
        return e;
    }
    "png".into()
}

// ─────────────────────────────────────────────────────────────
// G2 断言（批 S4-7 · 开工指令 §四）
// ─────────────────────────────────────────────────────────────
