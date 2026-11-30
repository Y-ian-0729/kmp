//! KMP 学习区 · **页面位图缓存**（P1：把"渲染"变成一次性的事）
//!
//! ── 为什么要有它 ────────────────────────────────────────────────────────
//! 打开一份 699 页的扫描书，阅读页要**从第 1 页渲到第 699 页**（实测约 70 s），
//! 而且**每次打开都要重来**。master 的口径是「打开就能用，可以增加初次制作时间」⇒
//! 把渲染挪进制作，**渲染结果落盘**，打开时直接读。
//!
//! ── 谁在生产位图（批 2 起）───────────────────────────────────────────────
//! 历史：最初它是 `study_ocr_page` 的**副产物**；OCR 链删除后换成阅读页
//! （滚到一页、pdf.js 画出像素后 fire-and-forget 递过来）。
//!
//! **现在是前端 Web Worker**（`src/app/study/render/store-raster.worker.ts`）：
//! 上传后一次性把整本渲成**存储尺度的 JPEG**，经同一条命令
//! `study::study_page_bitmap_put` 递过来。两处关键差别：
//!   · 递进来的是 **JPEG**（不是整页 PNG）⇒ 快路径**原样落盘**，不再转码；
//!   · 阅读页**不再生产位图**（它只读），所以"打开一份没做完的书"不会再产生写入。
//!
//! 仍然"已存在就跳过"（一页只落一次）；慢路径（PNG 等）仍走转码。
//!
//! ── 为什么快路径不能"顺手校验一下尺寸"─────────────────────────────────
//! 尺度契约的唯一权威是生产者（前端 `STORE_MAX_SIDE = 1600`）。后端若也去缩放，
//! 就会出现"两处都自称作者"的局面，而症状只是**体积悄悄涨 1.9 倍**或**看着有点糊**
//! ⇒ 真伪由自检读回落盘文件量长边来钉（`bitmap_job_fills_all_pages`）。
//!
//! ── 键与目录 ────────────────────────────────────────────────────────────
//! `<app_data>/study-pages/<doc_key>/v<SCHEMA>/<page:05>.jpg`
//! `doc_key` **复用 OCR 那一个**（`ocr::cache::doc_key`，内容寻址）——
//! 同一份文档的两类缓存同生命周期，清理时一起走。

use std::path::{Path, PathBuf};

/// 缓存 schema。**改它 = 把所有既有页面位图判为失效**（目录名里带它）。
///
/// 什么时候该改：位图的**尺度或格式**变了（否则旧图会被当新图用，
/// 症状只是"看着有点糊"，查不出来）。
///
/// ── v2（2026-10-22 · 开卷卡顿整改批 4）─────────────────────────────────
/// **为什么必须换版本**：v1 目录里混着两种尺度的图 —— 前 126 页是阅读页
/// 顺手落盘的**屏上尺寸**（实测 `660×903`），后 570 页才是加工任务的
/// `1168×1600`。同一本书里差 2.4 倍像素，而"已存在就跳过"让那 126 页
/// **永久低清**。只把生产者改对没有用：旧文件还在，打开时照样用它们。
///
/// ⇒ 换版本号让 v1 整目录作废（`read_manifest`/`dir_for` 都带版本），
///   新版第一次加工就会按 1600 重做一遍。**旧目录不删**（master 裁决：
///   先留着，新版做完后再单独问是否清理）—— 它只是不再被读到。
pub const SCHEMA: u32 = 2;

/// 存储用的 JPEG 质量。
///
/// q85 是"显示看不出差"与"体积"的常用折中；扫描页的对比度本来就高，
/// 再高只会把文件撑大。
const JPEG_QUALITY: u8 = 85;

/// 存储时的最长边。超过就等比缩小。
///
/// 屏幕上一页显示宽度约 700–900 px（含 2× DPR 也就 1800）⇒ 1600 够用。
/// **OCR 不吃这个尺度**（它用制作当时前端递的原图）⇒ 不会拉低识别率。
const STORE_MAX_SIDE: u32 = 1600;

/// 把递来的**整页 PNG** 转成**存储用**的 JPEG（缩到 `STORE_MAX_SIDE` 以内）。
///
/// 为什么要转（实测）：前端 `toDataURL('image/png')` 是 **RGBA** PNG ——
/// 真书一页实测 **3.1 MB** ⇒ 699 页 **2.2 GB**。
/// 而这份图**只为显示服务**（OCR 用的是同一份 PNG 的另一个副本，
/// 识别率不受影响）⇒ JPEG q85 完全够用，体积约为原来的 1/20。
pub fn transcode_for_store(page_png: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(page_png)
        .map_err(|e| format!("页面位图解码失败: {e}"))?
        .to_rgb8();
    let (w, h) = (img.width(), img.height());
    let long = w.max(h);
    let img = if long > STORE_MAX_SIDE {
        let k = STORE_MAX_SIDE as f32 / long as f32;
        let nw = ((w as f32 * k).round().max(1.0)) as u32;
        let nh = ((h as f32 * k).round().max(1.0)) as u32;
        image::DynamicImage::ImageRgb8(img)
            .resize(nw, nh, image::imageops::FilterType::Triangle)
            .to_rgb8()
    } else {
        img
    };
    let mut out: Vec<u8> = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut std::io::Cursor::new(&mut out), JPEG_QUALITY)
        .encode(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("页面位图编码 JPEG 失败: {e}"))?;
    Ok(out)
}

/// 页面位图根目录。自检隔离用 `KMP_STUDY_PAGES_ROOT` 覆盖。
pub fn root() -> PathBuf {
    match std::env::var_os("KMP_STUDY_PAGES_ROOT") {
        Some(v) => PathBuf::from(v),
        None => crate::kmp_dirs::app_data_dir().join("study-pages"),
    }
}

/// 该文档的页面位图目录：`<root>/<doc_key>/v<SCHEMA>/`。
pub fn dir_for(doc_path: &Path) -> Result<PathBuf, String> {
    let key = crate::study::ocr::cache::doc_key(doc_path)?;
    Ok(root().join(key).join(format!("v{SCHEMA}")))
}

fn page_file(doc_path: &Path, page: u32) -> Result<PathBuf, String> {
    // ⚠ 存的是 **jpg**（见 `transcode_for_store` 的注释：RGBA PNG 一页 3.1 MB）
    Ok(dir_for(doc_path)?.join(format!("{page:05}.jpg")))
}

/// 这一页的位图在不在。
pub fn has_page(doc_path: &Path, page: u32) -> bool {
    page_file(doc_path, page).map(|p| p.is_file()).unwrap_or(false)
}

/// 这一页位图的**宽高比**（高 ÷ 宽）。读不到返回 `None`。
///
/// ── 为什么阅读页需要它（重构步骤 2′）────────────────────────────────────
/// 懒路径建页盒骨架时必须**先知道**每页的比例，否则滚动条高度会随渲染变化
/// （用户一拖滚动条就跳）。此前这个比例来自 **OCR 缓存**里那一页的 `width/height`；
/// 重构步骤 2′ 删掉 OCR 之后，比例的唯一同源出处就是**它要显示的那张位图本身**
/// —— 比 OCR 缓存更直接，且 `paintImage` 画完之后锁定的页盒尺寸也用同一份像素算。
///
/// ── 为什么只读头、不解码 ───────────────────────────────────────────────
/// 699 页的位图若逐页解码，只为拿两个整数，代价离谱。
/// `image::image_dimensions` 只读文件头（JPEG 的 SOF 段）⇒ 每页微秒级。
pub fn aspect_of(doc_path: &Path, page: u32) -> Option<f64> {
    let p = page_file(doc_path, page).ok()?;
    let (w, h) = image::image_dimensions(&p).ok()?;
    if w == 0 {
        return None;
    }
    Some(h as f64 / w as f64)
}

/// 落一页（原子写：临时文件 + rename）。**已存在就跳过**（不重写，省一次磁盘写）。
///
/// 返回本次真正写入的字节数（跳过时为 0）。
///
/// ── 批 2：为什么这里要分两条路 ──────────────────────────────────────────
/// 生产者换成了前端 Web Worker（`store-raster.worker.ts`）：它**已经**按存储尺度
/// （长边 1600）渲好并编码成 JPEG 才递过来。此时若还走 `transcode_for_store`，
/// 等于把一张正确的 JPEG 解码成 RGB、再缩放、再编码一遍 —— 实测**每页 ≈49 ms**
/// 纯浪费（699 页 ≈ 34 秒），而且这段活还占着后端线程。
/// 所以：**JPEG 直写**；只有递过来的不是 JPEG（自检夹具的 PNG、历史调用方）才走转码。
/// 判据是文件头 `FF D8 FF`（JPEG 的 SOI + 首个标记），比嗅探扩展名可靠。
pub fn save_page(doc_path: &Path, page: u32, page_png: &[u8]) -> Result<u32, String> {
    if page_png.is_empty() {
        return Err("页面位图为空".into());
    }
    let p = page_file(doc_path, page)?;
    if p.is_file() {
        return Ok(0);
    }
    let jpg: Vec<u8> = if is_jpeg(page_png) {
        // 快路径：照抄字节。⚠ 不再校验尺寸 —— 尺度契约由前端 Worker 负责，
        //   后端若擅自"顺手缩一下"，反而会把两侧的尺度定义分叉（谁说了算就说不清了）。
        //   真伪由自检钉住：`bitmap_job_fills_all_pages` 会读回落盘文件量长边。
        page_png.to_vec()
    } else {
        // 慢路径（兜底）：PNG 等其它格式仍按老规矩转码，失败就**明确报错**，
        // 不落一个"看起来像成功"的坏文件。
        transcode_for_store(page_png)?
    };
    let dir = p.parent().ok_or("页面位图路径无父目录")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("建页面位图目录失败: {e}"))?;
    let tmp = p.with_extension("jpg.tmp");
    std::fs::write(&tmp, &jpg).map_err(|e| format!("写页面位图失败: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("页面位图改名失败: {e}"))?;
    Ok(jpg.len() as u32)
}

/// 字节开头是不是 JPEG（`FF D8 FF`）。
fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF
}

/// 已缓存的**页码**（升序）。
///
/// ── 为什么阅读页要一份**页码清单**，而不只是一个总数 ────────────────────
/// 阅读页据此决定"**这一页能不能不打开 pdf.js 就画出来**"。逐页问一遍
/// 「有没有」是 N 次 IPC；一次给全清单是 1 次。
pub fn list(doc_path: &Path) -> Vec<u32> {
    let Ok(dir) = dir_for(doc_path) else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<u32> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "jpg").unwrap_or(false))
        .filter_map(|e| {
            e.path()
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u32>().ok())
        })
        .collect();
    out.sort_unstable();
    out
}

/// 读一页位图的**原始字节**（阅读页显示用）。
///
/// ⚠ 读不到就**报错**，不返回空 —— 空的 `data:` URL 会让 `<img>` 静默变成
///   一张坏图（`naturalWidth === 0`），看起来像"这一页本来就是空的"。
pub fn read_page(doc_path: &Path, page: u32) -> Result<Vec<u8>, String> {
    let p = page_file(doc_path, page)?;
    std::fs::read(&p).map_err(|e| format!("读页面位图失败（第 {page} 页）: {e}"))
}

/// 已缓存的页数。
pub fn pages(doc_path: &Path) -> u32 {
    let Ok(dir) = dir_for(doc_path) else { return 0 };
    let Ok(rd) = std::fs::read_dir(&dir) else { return 0 };
    rd.filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "jpg").unwrap_or(false))
        .count() as u32
}

/// 体积与页数。
pub fn stats(doc_path: &Path) -> (u32, u64) {
    let Ok(dir) = dir_for(doc_path) else { return (0, 0) };
    let Ok(rd) = std::fs::read_dir(&dir) else { return (0, 0) };
    let mut n = 0u32;
    let mut bytes = 0u64;
    for e in rd.filter_map(|e| e.ok()) {
        if e.path().extension().map(|x| x == "jpg").unwrap_or(false) {
            n += 1;
            bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    (n, bytes)
}

/// 丢掉该文档的全部页面位图，返回（页数, 释放字节数）。
///
/// ⚠ 调用方必须**先展示过影响面**（Q3-a：清除前要说清要删多少、多大）。
pub fn clear(doc_path: &Path) -> Result<(u32, u64), String> {
    let (n, bytes) = stats(doc_path);
    let Ok(dir) = dir_for(doc_path) else { return Ok((0, 0)) };
    if !dir.exists() {
        return Ok((0, 0));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("清页面位图失败: {e}"))?;
    Ok((n, bytes))
}

// ── 清单文件（批 2）─────────────────────────────────────────────────────
//
// 为什么必须有这个文件，而不是"数一下目录里有几张 jpg"就够了：
//   ① **总页数**在外，盘上永远推不出来。「699 页的书做了 300 页」与「300 页的书
//      做完了」在文件系统里长得**一模一样** ⇒ 不开 pdf.js 就分不清。
//   ② **"做完了"是一个结论，不是一个可以事后重算的量**。进程一重启，"任务还在不在跑"
//      这种内存态就没了；而 master 的裁决是「加工未完成不许打开」——
//      重启之后这个闸门若失效，用户就能打开一本半成品。
//   ③ 它是打开路径摆脱"读 75 MB 字节 + 两遍整本解析"的前提（批 3）。
// ⇒ 三个字段各自不可替代：`pages` 解决 ①，`complete` 解决 ②，`schema` 让版本换新时
//   旧结论**自动作废**（而不是被当新结论用）。

/// 清单文件的结构。字段名刻意短：它每做一页之外只在收尾时写。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// 写这份清单时的缓存 schema。**与目录名里的版本号对不上就整份作废**
    /// （旧版本目录里剩下的清单不能拿来判"这一版做完了"）。
    pub schema: u32,
    /// 文档总页数（0 = 还不知道，例如还没起过任务）。
    pub pages: u32,
    /// **整本做完**了没有。只有任务以"完成"收尾才置 true。
    pub complete: bool,
    /// 是不是扫描件（无文字层）。`None` = 还没判过 —— **不许把 None 当 false 用**
    /// （当 false 会去建文字层，而扫描件建出来是空的）。
    pub scanned: Option<bool>,
    /// 第一页的高宽比（0 = 未知）。建页盒骨架要用，省得打开时逐页解码。
    pub aspect: f64,
}

fn manifest_file(doc_path: &Path) -> Result<PathBuf, String> {
    Ok(dir_for(doc_path)?.join("manifest.json"))
}

/// 读清单。**版本不符一律当没有**（宁可从零再做一遍，也不拿旧结论充数）。
pub fn read_manifest(doc_path: &Path) -> Option<Manifest> {
    let p = manifest_file(doc_path).ok()?;
    let raw = std::fs::read(&p).ok()?;
    let m: Manifest = serde_json::from_slice(&raw).ok()?;
    if m.schema != SCHEMA {
        return None;
    }
    Some(m)
}

/// 写清单（原子写：临时文件 + rename）。
///
/// ⚠ 写失败**不许静默吞掉**：清单错了的直接后果是"闸门失效/打开时判错"，
///   这两种都是看不见的。调用方自己决定是记日志还是报错。
pub fn write_manifest(doc_path: &Path, m: &Manifest) -> Result<(), String> {
    let p = manifest_file(doc_path)?;
    let dir = p.parent().ok_or("清单文件无父目录")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("建页面位图目录失败: {e}"))?;
    let mut out = m.clone();
    out.schema = SCHEMA;
    let raw = serde_json::to_vec(&out).map_err(|e| format!("清单序列化失败: {e}"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, &raw).map_err(|e| format!("写清单失败: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("清单改名失败: {e}"))?;
    Ok(())
}

/// 记下"这份文档总共有多少页"（任务启动时调）。已有清单则只更新这一项。
pub fn set_total_pages(doc_path: &Path, pages: u32) -> Result<(), String> {
    let mut m = read_manifest(doc_path).unwrap_or_default();
    // 总页数变了 ⇒ 之前那句"做完了"不再可信（目录内容没变，但结论的范围变了）
    if m.pages != pages {
        m.complete = false;
    }
    m.pages = pages;
    write_manifest(doc_path, &m)
}

/// 收尾：把"整本做完"这个结论落盘。`complete=false` 用于取消/失败。
///
/// ⚠ 只有任务的**正常完成**才该传 true —— 取消与失败都要留 false，
///   否则用户取消到一半，下次打开会被放进一本缺页的书。
pub fn mark_complete(doc_path: &Path, complete: bool) -> Result<(), String> {
    let mut m = read_manifest(doc_path).unwrap_or_default();
    m.complete = complete;
    write_manifest(doc_path, &m)
}

/// 记下"是不是扫描件"（加工启动时判一次，判据要跑整本 `pdf_extract`，
/// 只许在后台线程里做一次，**不许**放进打开路径）。
///
/// ⚠ `None` 与 `false` 是两件事：`None` = 没判过，`false` = 判过且有文字层。
///   两者混用会让扫描件去建空文字层（页面上什么都点不动）。
pub fn set_scanned(doc_path: &Path, scanned: Option<bool>) -> Result<(), String> {
    let mut m = read_manifest(doc_path).unwrap_or_default();
    m.scanned = scanned;
    write_manifest(doc_path, &m)
}

/// 记下第一页的高宽比（加工时顺手取，打开路径就不必逐页解码）。
pub fn set_aspect(doc_path: &Path, aspect: f64) -> Result<(), String> {
    let mut m = read_manifest(doc_path).unwrap_or_default();
    m.aspect = aspect;
    write_manifest(doc_path, &m)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// ⚠ 这些用例都要改**进程级环境变量** `KMP_STUDY_PAGES_ROOT`，而 `cargo test`
    /// 默认**多线程并行**跑同一个进程里的测试 —— 不加锁就会互相踩。
    ///
    /// 实测（本批）：`list_is_sorted_by_page_number` 拿到的是 `empty_bitmap_is_rejected`
    /// 设的那个根目录，于是断言里"少了第 12 页" ——**看起来像 `list()` 有 bug**，
    /// 实际是并发串台。这类 flaky 比不写测试更坏：它会训练人忽略红灯。
    /// 约定与 `study/ocr/cache.rs::tests` 一致（同一把锁的纪律，各自模块一把）。
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_env() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 造一张**真 PNG**（转码要能解码；假字节要在 `transcode_for_store` 里报错）。
    ///
    /// ⚠ `RgbImage::new` 初值是**全黑**，这里显式铺白 —— 本仓库在 `layout.rs`
    /// 与 `region_crop.rs` 的测试里都因此误判过一次。
    fn tiny_png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_pixel(w, h, image::Rgb([255, 255, 255]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kmp-pages-test-{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 落盘 / 跳过 / 统计 / 清理 —— 一条线走通。
    /// 为什么用一个用例串起来：这几件事的**顺序耦合**（先有页才有统计、清了才算释放）
    /// 分开写会各自建夹具，反而看不出耦合。
    #[test]
    fn save_skip_stats_clear() {
        // ⚠ 这行原来是 `let _g = std::sync::Mutex::new(());` —— 它建了一把**没人共享**
        //   的锁，等于没锁（注释里写的是"靠串行语义"，那个假设不成立）。
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PAGES_ROOT", tmp("basic"));
        let doc = std::env::temp_dir().join("kmp-pages-test-doc.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake pages").unwrap();

        assert_eq!(pages(&doc), 0);
        let png = tiny_png(40, 60);
        let wrote = save_page(&doc, 3, &png).unwrap();
        assert!(wrote > 0, "首次应真写");
        assert!(has_page(&doc, 3));
        // 存的是 **JPEG**（不是递来的 PNG）
        let p3 = page_file(&doc, 3).unwrap();
        assert_eq!(p3.extension().unwrap(), "jpg");
        let head = std::fs::read(&p3).unwrap();
        assert_eq!(&head[..3], &[0xFF, 0xD8, 0xFF], "JPEG 魔数（SOI）");
        // 二次落同一页：**跳过**（不重写磁盘）
        assert_eq!(save_page(&doc, 3, &png).unwrap(), 0, "已存在应跳过");
        save_page(&doc, 4, &tiny_png(30, 30)).unwrap();
        let (n, bytes) = stats(&doc);
        assert_eq!(n, 2);
        assert!(bytes > 0);

        let (rn, rb) = clear(&doc).unwrap();
        assert_eq!(rn, 2);
        assert_eq!(rb, bytes, "清掉的字节数应与统计一致");
        assert_eq!(pages(&doc), 0);
        let _ = std::fs::remove_dir_all(root());
    }

    /// 页码清单必须**按页码升序**，且不认识的命名不许污染它。
    ///
    /// 为什么要按升序断言而不是"集合相等"：阅读页拿它去判"位图是否覆盖全部页"
    /// （`len == pages`），以及逐页顺序加载。顺序错了不会报错，只会让
    /// "已制作到第几页"的判断歪掉。
    #[test]
    fn list_is_sorted_by_page_number() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PAGES_ROOT", tmp("list"));
        let doc = std::env::temp_dir().join("kmp-pages-test-doc3.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake pages3").unwrap();
        assert!(list(&doc).is_empty());

        // **故意乱序落盘**：顺序必须由 list() 自己整理出来，而不是靠写入顺序
        for p in [12u32, 3, 40, 7] {
            save_page(&doc, p, &tiny_png(20, 30)).unwrap();
        }
        assert_eq!(list(&doc), vec![3, 7, 12, 40]);

        // 目录里混进一个不是页码命名的文件 ⇒ 不许进清单（它会变成"第 0 页"之类的假页）
        let dir = dir_for(&doc).unwrap();
        std::fs::write(dir.join("cover.jpg"), b"junk").unwrap();
        assert_eq!(list(&doc), vec![3, 7, 12, 40], "非数字文件名不得进清单");

        // read_page 读得到，且读不到时**必须报错**（不返回空字节 —— 空的 data: URL
        // 会让 <img> 静默变成坏图，看起来像"这一页本来就是空的"）
        let head = read_page(&doc, 3).unwrap();
        assert_eq!(&head[..3], &[0xFF, 0xD8, 0xFF], "JPEG 魔数");
        assert!(read_page(&doc, 4).is_err());
        let _ = std::fs::remove_dir_all(root());
    }

    /// 空位图必须**报错**，不许写一个 0 字节的文件进去
    /// （0 字节的 PNG 会让阅读页显示成"这张图坏了"，而原因看不出来）。
    #[test]
    fn empty_bitmap_is_rejected() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PAGES_ROOT", tmp("empty"));
        let doc = std::env::temp_dir().join("kmp-pages-test-doc2.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake pages2").unwrap();
        assert!(save_page(&doc, 1, b"").is_err());
        assert!(!has_page(&doc, 1));
        // 递来的**不是图**（解码失败）也必须报错，不落半成品
        assert!(save_page(&doc, 1, b"not an image at all").is_err());
        assert!(!has_page(&doc, 1));
        let _ = std::fs::remove_dir_all(root());
    }

    /// 递来的**已经是 JPEG** ⇒ 字节原样落盘，**不许**再解码/缩放/重压一遍。
    ///
    /// ── 为什么这条判据必须有 ──────────────────────────────────────────────
    /// 批 2 把生产者换成前端 Web Worker（已经按存储尺度渲好 JPEG）。若 `save_page`
    /// 又走一遍 `transcode_for_store`，会白烧 ≈49 ms/页 × 699 页 ≈ 34 秒，
    /// 而**产物看起来完全正常**（还是 JPEG、还是那个尺寸）⇒ 只能靠"字节是否被改过"抓。
    /// 这里递一张**故意大于 1600 的 JPEG**：老路径会把它缩到 1600，快路径必须原样保留。
    #[test]
    fn jpeg_is_written_verbatim_without_transcode() {
        let _g = lock_env();
        std::env::set_var("KMP_STUDY_PAGES_ROOT", tmp("jpeg-passthrough"));
        let doc = std::env::temp_dir().join("kmp-pages-test-doc4.pdf");
        std::fs::write(&doc, b"%PDF-1.4 fake pages4").unwrap();

        // 造一张 2000×2000 的真 JPEG（长边 2000 > STORE_MAX_SIDE 1600）
        let img = image::RgbImage::from_pixel(2000, 2000, image::Rgb([255, 255, 255]));
        let mut jpg: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg)
            .unwrap();
        assert_eq!(&jpg[..3], &[0xFF, 0xD8, 0xFF], "夹具本身必须是 JPEG");

        let wrote = save_page(&doc, 2, &jpg).unwrap();
        assert_eq!(wrote as usize, jpg.len(), "字节数应等于原样长度");
        let on_disk = read_page(&doc, 2).unwrap();
        assert_eq!(on_disk, jpg, "JPEG 必须原样落盘（被重压过就不再相等）");
        let (w, h) = image::image_dimensions(page_file(&doc, 2).unwrap()).unwrap();
        assert_eq!((w, h), (2000, 2000), "快路径不做缩放（尺度由生产者负责）");
        let _ = std::fs::remove_dir_all(root());
    }
}
