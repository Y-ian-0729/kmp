//! KMP 学习区 · **区域裁剪的唯一实现**（Q1 落地）
//!
//! ── 为什么裁剪必须只有一个实现 ──────────────────────────────────────────
//! 区域图的去向有三条：① 落盘当卡片的配图（`materialize_bytes`）；
//! ② 当 `formula_latex_cache` 的键（`sha1(字节)`）；③ 喂多模态通道。
//! 其中 ② 是**跨路径**的：用户在卡片上点「转为 LaTeX」时算的是**点击那一刻**裁出来的字节，
//! 而「制作智能学习文档」的预转要**提前**把同一块转好落缓存。
//! 两条路若各裁一次（前端从屏幕画布裁、后端从原生图裁），字节必然不同
//! ⇒ 键对不上 ⇒ **预转白做，而且不报错**（表现只是"点了还是要联网，慢且花钱"）。
//!
//! ⇒ 裁剪收进 Rust，成为**唯一实现**；点击与预转都走它。
//!   前端只递"**整页**原生分辨率 PNG + 页内比例矩形"。
//!
//! ── 与前端旧实现的差别（有意为之，写清楚免得被当成回归）────────────────
//! 旧前端实现从**屏幕画布**裁（fit 缩放下只有 660px 宽），再缩到 640。
//! 现在从**原生分辨率**（≈2200 长边）裁，再缩到 640 —— **信息量更多**，
//! 卡片配图与视觉通道都受益。缩略尺寸仍是 640（同一常量），所以字节量级相当。

use crate::study::images::materialize_bytes;

/// 裁完之后的最长边上限。
///
/// **唯一出处**：前端原先自己写了个 640，收进这里之后前端不再有第二份。
/// 为什么要有上限：区域通常只占页面一小块，但一整页图区可能很大；
/// 视觉通道本来也会缩到最长边 ≤1024，提前缩掉省一次无谓的编码与 IPC。
pub const CROP_MAX_W: u32 = 640;

/// 页内比例矩形。
pub type Rect = (f32, f32, f32, f32);

/// 解码整页 PNG。
///
/// **一页只解一次**：一页可能有 20+ 个图区，逐个解码会把同一张 2200×2900 的图
/// 重复解 20 次（单次几十毫秒 ⇒ 白花一秒多）⇒ 调用方一律 `decode_page` 一次 +
/// 多次 `crop_from` / `crop_polygon_from`。
///
/// ⚠ `page_png` 必须是**整页**（原生分辨率），不是某一块的裁剪 —— 传错会得到
/// "图里套图"的结果而调用方看不出来。命令层有一道尺寸校验兜底（`ensure_page_dims`
/// 是这道校验的**唯一实现**，见 `study_region_explain` 的注释）。
pub fn decode_page(page_png: &[u8]) -> Result<image::RgbImage, String> {
    Ok(image::load_from_memory(page_png)
        .map_err(|e| format!("页面图解码失败（前端递上来的可能不是整页 PNG？）: {e}"))?
        .to_rgb8())
}

/// 「递上来的必须**像一整页**」——这道校验的**唯一实现**。
///
/// 调用方（点击路径与预转）都必须过它：旧协议递的是"裁好的那一块"，
/// 若哪天有人只改了一边，这里会安静地裁出一张"图里套图"——
/// 卡片配图看着怪，但**不报错**（本项目最怕的那类）。
///
/// * 有冻结记录（扫描件）：与冻结页的原生尺寸**逐位比对**（±1px：
///   前端 `Math.floor` 与后端 `round` 会差一格）；
/// * 没有（原生文字层 PDF）：退化成尺寸下限 + 记一条日志 —— **不假装精确**。
pub fn ensure_page_dims(
    dims: (u32, u32),
    frozen: Option<(u32, u32)>,
    page: u32,
) -> Result<(), String> {
    let (iw, ih) = dims;
    match frozen {
        Some((fw, fh)) => {
            let ok = (iw as i64 - fw as i64).abs() <= 1 && (ih as i64 - fh as i64).abs() <= 1;
            if !ok {
                return Err(format!(
                    "递上来的不是整页图：收到 {iw}×{ih}，该页原生是 {fw}×{fh}。\
                     （区域裁剪已收进 Rust，前端应改传**整页** PNG + 矩形）"
                ));
            }
        }
        None => {
            if iw < 300 || ih < 300 {
                return Err(format!(
                    "递上来的图太小（{iw}×{ih}），不像整页；\
                     区域裁剪已收进 Rust，前端应改传**整页** PNG + 矩形"
                ));
            }
            crate::log(&format!(
                "[study][region] 第 {page} 页没有冻结记录，整页尺寸只做了下限校验（{iw}×{ih}）"
            ));
        }
    }
    Ok(())
}

/// 在**已解码**的整页图上裁一块（PNG 字节）。
pub fn crop_from(img: &image::RgbImage, rect: Rect) -> Result<Vec<u8>, String> {
    let (x, y, w, h) = rect;
    if !(w > 0.0 && h > 0.0) || !w.is_finite() || !h.is_finite() || !x.is_finite() || !y.is_finite()
    {
        return Err(format!("区域尺寸非法：x={x} y={y} w={w} h={h}"));
    }
    let (iw, ih) = (img.width(), img.height());

    // 页内比例 → 像素，**夹到页内**（浮点误差会让右/下边界偶尔越界 1px）
    let px = ((x * iw as f32).floor().max(0.0)) as u32;
    let py = ((y * ih as f32).floor().max(0.0)) as u32;
    let pw = ((w * iw as f32).round().max(1.0)) as u32;
    let ph = ((h * ih as f32).round().max(1.0)) as u32;
    let pw = pw.min(iw.saturating_sub(px)).max(1);
    let ph = ph.min(ih.saturating_sub(py)).max(1);
    if px >= iw || py >= ih {
        return Err(format!("区域起点在页外：({px},{py}) 页 {iw}×{ih}"));
    }

    let crop = image::imageops::crop_imm(img, px, py, pw, ph).to_image();

    // 缩到最长边 ≤ `CROP_MAX_W`（保持宽高比，四舍五入到至少 1px）
    let long = pw.max(ph);
    let out = if long > CROP_MAX_W {
        let scale = CROP_MAX_W as f32 / long as f32;
        let nw = ((pw as f32 * scale).round().max(1.0)) as u32;
        let nh = ((ph as f32 * scale).round().max(1.0)) as u32;
        // `Triangle` 与前端 `drawImage` 的默认（低通）质量同档；
        // 这里只在**缩小**时用，代价与图像块大小成正比（区域很小，实测无感）。
        image::imageops::resize(&crop, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        crop
    };

    let mut buf: Vec<u8> = Vec::new();
    image::DynamicImage::ImageRgb8(out)
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .map_err(|e| format!("裁剪图编码 PNG 失败: {e}"))?;
    Ok(buf)
}



/// 在**已解码**的整页图上裁一块 + 落盘（内容寻址），返回（字节, 路径）。
pub fn crop_and_materialize_from(
    img: &image::RgbImage,
    rect: Rect,
) -> Result<(Vec<u8>, String), String> {
    let bytes = crop_from(img, rect)?;
    let path = materialize_bytes(&bytes, "png")
        .ok_or_else(|| "裁剪图落盘失败（media 目录不可写？）".to_string())?;
    Ok((bytes, path))
}



// ─────────────────────────────────────────────────────────────
// 重构步骤 4 · 套索：**多边形**裁剪（圈外透明）
// ─────────────────────────────────────────────────────────────
//
// 与 `crop_from` 的差别只有一个：产物是 **RGBA**，且**多边形外 alpha = 0**
// （圈内保留原像素、alpha 不动）。矩形裁剪返回 RGB PNG —— 两条路刻意分开，
// 免得矩形路径也被迫带上 alpha（那会让既有卡片配图多出一个无用的通道）。
//
// ⚠ 步骤**顺序必须固定**（否则缓存键会飘，见 `crop_is_deterministic_for_the_same_rect`）：
//   ① 自算外接矩形（比例 → 像素，口径同 `crop_from`）
//   ② 扫描线填充生成掩膜（偶奇规则）
//   ③ 裁外接矩形
//   ④ 掩膜外 alpha 置 0
//   ⑤ **掩膜先行、缩放其次**：缩到最长边 ≤ `CROP_MAX_W`
//   ⑥ 编码 PNG（RGBA）
//   注意 ⑤ 的副词：先应用掩膜再缩放，而不是缩完再掩膜 —— 反过来的话边缘像素
//   会被"缩放在透明与不透明之间插值"得到半透明，产物随滤波实现而变。

/// 多边形顶点的**外接矩形**（页内比例，夹到 `[0,1]`）。
///
/// 与 `crop_from` 的像素换算口径**必须一致**（`floor` 起点、`round` 宽高），
/// 否则"同一块区域"在矩形路与多边形路会裁出**尺寸差 1px** 的两张图。
pub fn polygon_bbox(poly: &[(f32, f32)]) -> (f32, f32, f32, f32) {
    let x0 = poly.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).clamp(0.0, 1.0);
    let y0 = poly.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).clamp(0.0, 1.0);
    let x1 = poly
        .iter()
        .map(|p| p.0)
        .fold(f32::NEG_INFINITY, f32::max)
        .clamp(0.0, 1.0);
    let y1 = poly
        .iter()
        .map(|p| p.1)
        .fold(f32::NEG_INFINITY, f32::max)
        .clamp(0.0, 1.0);
    (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

/// 扫描线填充（**偶奇规则**）：外接矩形内每个像素是否落在多边形内。
///
/// `poly` 是**外接矩形局部**的像素坐标（`0..w` × `0..h`）。
///
/// ── 为什么用偶奇而不是非零环绕 ────────────────────────────────────────
/// 套索是用户随手画的，**自交**很常见（画个"8"字）。偶奇规则下自交区被判在**外**，
/// 语义稳定且不会 panic；非零环绕要靠顶点方向，随手画的方向不保证一致。
///
/// ── 为什么不许 panic ─────────────────────────────────────────────────
/// 用户画的多边形形状不可控（退化边、顶点重合都会出现）。这里对每条边只在
/// "跨越扫描线"时算交点，数量必然是偶数 ⇒ 配对填充不会越界。
pub fn polygon_mask(poly: &[(f32, f32)], w: u32, h: u32) -> Vec<bool> {
    let mut mask = vec![false; (w as usize) * (h as usize)];
    let n = poly.len();
    if n == 0 {
        return mask;
    }
    let mut xs: Vec<f32> = Vec::with_capacity(n);
    for y in 0..h {
        let yc = y as f32 + 0.5; // 像素中心
        xs.clear();
        for i in 0..n {
            let (x1, y1) = poly[i];
            let (x2, y2) = poly[(i + 1) % n];
            // 半开判定 `(y1 <= yc) != (y2 <= yc)`：顶点正好落在扫描线上时只算一次，
            // 保证交点数**必为偶数**（否则配对填充会丢掉/多出一段）。
            if (y1 <= yc) != (y2 <= yc) {
                let t = (yc - y1) / (y2 - y1);
                xs.push(x1 + t * (x2 - x1));
            }
        }
        // NaN 不该出现（上层已挡非有限值），但排序要稳：拿不到序就当相等。
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut i = 0;
        while i + 1 < xs.len() {
            let xa = xs[i];
            let xb = xs[i + 1];
            i += 2;
            if !(xa.is_finite() && xb.is_finite()) || xb <= xa {
                continue;
            }
            // 填**像素中心**落在 [xa, xb) 的列：c + 0.5 ∈ [xa, xb)
            let c0 = (xa - 0.5).ceil().max(0.0) as u32;
            let c1 = ((xb - 0.5).ceil().max(0.0) as u32).min(w);
            for c in c0..c1 {
                mask[(y as usize) * (w as usize) + (c as usize)] = true;
            }
        }
    }
    mask
}

/// 在**已解码**的整页图上按多边形裁一块（RGBA PNG，**圈外 alpha=0**）。
///
/// 顶点数 < 3 / 含非有限值 / 外接矩形退化 ⇒ 一律 `Err`（**不静默退化**：
/// 静默退化成矩形会让用户以为"圈外透明"生效了，而画面上是一块方方正正的图）。
pub fn crop_polygon_from(img: &image::RgbImage, poly: &[(f32, f32)]) -> Result<Vec<u8>, String> {
    if poly.len() < 3 {
        return Err(format!("多边形至少要有 3 个顶点（收到 {}）", poly.len()));
    }
    if poly.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return Err("多边形含非法坐标（NaN/Inf）".into());
    }
    let bbox = polygon_bbox(poly);
    if bbox.2 <= 0.0 || bbox.3 <= 0.0 {
        return Err(format!("多边形外接矩形为空：{:?}", bbox));
    }
    let (iw, ih) = (img.width(), img.height());

    // ① 自算外接矩形（比例 → 像素，口径**逐字同** `crop_from`）
    let px = ((bbox.0 * iw as f32).floor().max(0.0)) as u32;
    let py = ((bbox.1 * ih as f32).floor().max(0.0)) as u32;
    let pw = ((bbox.2 * iw as f32).round().max(1.0)) as u32;
    let ph = ((bbox.3 * ih as f32).round().max(1.0)) as u32;
    let pw = pw.min(iw.saturating_sub(px)).max(1);
    let ph = ph.min(ih.saturating_sub(py)).max(1);
    if px >= iw || py >= ih {
        return Err(format!("多边形起点在页外：({px},{py}) 页 {iw}×{ih}"));
    }

    // ② 掩膜（把顶点换算到**外接矩形局部**的像素坐标）
    let rel: Vec<(f32, f32)> = poly
        .iter()
        .map(|(x, y)| (x * iw as f32 - px as f32, y * ih as f32 - py as f32))
        .collect();
    let mask = polygon_mask(&rel, pw, ph);

    // ③ 裁外接矩形
    let crop = image::imageops::crop_imm(img, px, py, pw, ph).to_image();
    // ④ 掩膜外 alpha 置 0（圈内保留原像素、alpha 不动）
    let mut rgba = image::DynamicImage::ImageRgb8(crop).to_rgba8();
    for (i, inside) in mask.iter().enumerate() {
        if !*inside {
            let x = (i % pw as usize) as u32;
            let y = (i / pw as usize) as u32;
            rgba.get_pixel_mut(x, y).0[3] = 0;
        }
    }

    // ⑤ 掩膜**之后**再缩（最长边 ≤ CROP_MAX_W；固定 `Triangle`，别用随机）
    let long = pw.max(ph);
    let out = if long > CROP_MAX_W {
        let scale = CROP_MAX_W as f32 / long as f32;
        let nw = ((pw as f32 * scale).round().max(1.0)) as u32;
        let nh = ((ph as f32 * scale).round().max(1.0)) as u32;
        image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        rgba
    };

    // ⑥ 编码 PNG（RGBA）
    let mut buf: Vec<u8> = Vec::new();
    image::DynamicImage::ImageRgba8(out)
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .map_err(|e| format!("多边形裁剪图编码 PNG 失败: {e}"))?;
    Ok(buf)
}

/// 多边形裁 + 落盘（内容寻址），返回（字节, 路径）。
pub fn crop_polygon_and_materialize_from(
    img: &image::RgbImage,
    poly: &[(f32, f32)],
) -> Result<(Vec<u8>, String), String> {
    let bytes = crop_polygon_from(img, poly)?;
    let path = materialize_bytes(&bytes, "png")
        .ok_or_else(|| "多边形裁剪图落盘失败（media 目录不可写？）".to_string())?;
    Ok((bytes, path))
}




#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// 测试用的「一次到位」包装（**只给测试**：生产路径必须 `decode_page` 一次 +
    /// 多次 `crop_from` / `crop_polygon_from`，见 `decode_page` 的注释）。
    fn crop_page_png(page_png: &[u8], rect: Rect) -> Result<Vec<u8>, String> {
        crop_from(&decode_page(page_png)?, rect)
    }

    /// 同上，多边形版。
    fn crop_polygon_page_png(page_png: &[u8], poly: &[(f32, f32)]) -> Result<Vec<u8>, String> {
        crop_polygon_from(&decode_page(page_png)?, poly)
    }

    /// 造一张"页"：白底 + 左上 1/4 一块红 + 右下 1/4 一块蓝。
    ///
    /// ⚠ `RgbImage::new` 的初值是**全黑**，不是白 —— 本仓库在 `layout.rs` 的测试里
    /// 已经因此误判过一次（"整页都是墨"）。这里显式铺白。
    fn page(w: u32, h: u32) -> Vec<u8> {
        let mut img = RgbImage::from_pixel(w, h, Rgb([255, 255, 255]));
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                img.put_pixel(x, y, Rgb([255, 0, 0]));
            }
        }
        for y in h / 2..h {
            for x in w / 2..w {
                img.put_pixel(x, y, Rgb([0, 0, 255]));
            }
        }
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    }

    /// ★ 唯一真正要守的性质：**同一页 + 同一矩形 ⇒ 逐字节相同**。
    ///
    /// 为什么它是全部意义所在：`formula_latex_cache` 的键 = `sha1(裁剪字节)`。
    /// 字节一飘（比如引入了随机/时间/线程相关的缩放路径），
    /// 预转与点击算出来的键就对不上 —— 而症状只是"点了还是要联网"，**不报错**。
    /// 能红验证：在 `crop_page_png` 里加一处会改变输出的东西（例如按系统时间选滤波核）。
    #[test]
    fn crop_is_deterministic_for_the_same_rect() {
        let pg = page(400, 600);
        let r = (0.1f32, 0.1f32, 0.3f32, 0.2f32);
        let a = crop_page_png(&pg, r).expect("首次裁剪");
        let b = crop_page_png(&pg, r).expect("二次裁剪");
        assert_eq!(a, b, "同一页 + 同一矩形必须逐字节相同（否则缓存键对不上）");
        assert_eq!(
            crate::study::formula::image_cache_key(&a),
            crate::study::formula::image_cache_key(&b),
            "缓存键必须相同"
        );
        assert!(a.starts_with(&[0x89, b'P', b'N', b'G']), "产物必须是 PNG");
    }

    /// 裁出来的是**那个矩形**，不是别的地方。
    #[test]
    fn crop_takes_the_requested_rectangle() {
        let pg = page(400, 400);
        // 左上半块（红）
        let red = crop_page_png(&pg, (0.0, 0.0, 0.25, 0.25)).unwrap();
        let red_img = image::load_from_memory(&red).unwrap().to_rgb8();
        assert_eq!(red_img.get_pixel(1, 1), &Rgb([255u8, 0, 0]));
        // 右下半块（蓝）
        let blue = crop_page_png(&pg, (0.75, 0.75, 0.25, 0.25)).unwrap();
        let blue_img = image::load_from_memory(&blue).unwrap().to_rgb8();
        assert_eq!(blue_img.get_pixel(1, 1), &Rgb([0u8, 0, 255]));
    }

    /// 超过 `CROP_MAX_W` 的块会被缩到上限以内，且宽高比不反。
    #[test]
    fn crop_caps_the_long_side() {
        let pg = page(3000, 2000);
        let out = crop_page_png(&pg, (0.0, 0.0, 1.0, 1.0)).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert!(
            img.width().max(img.height()) <= CROP_MAX_W,
            "最长边应 ≤ {CROP_MAX_W}，实得 {}×{}",
            img.width(),
            img.height()
        );
        assert!(img.width() >= img.height(), "宽高比不该反");
    }

    /// 非法矩形要**明确报错**，不许静默裁出一张 1×1。
    #[test]
    fn illegal_rect_is_an_error() {
        let pg = page(100, 100);
        assert!(crop_page_png(&pg, (0.0, 0.0, 0.0, 0.2)).is_err(), "w=0");
        assert!(crop_page_png(&pg, (0.0, 0.0, 0.2, -1.0)).is_err(), "h<0");
        assert!(crop_page_png(&pg, (1.5, 0.0, 0.2, 0.2)).is_err(), "起点在页外");
        assert!(crop_page_png(b"not a png", (0.0, 0.0, 0.5, 0.5)).is_err(), "不是图");
    }

    // ── 重构步骤 4 · 套索：多边形裁剪（圈外透明）────────────────────────

    /// 白底 + **正中央**一块红（150..250 见方）。用它验证"圈内保留、圈外透明"。
    fn page_center_red(w: u32, h: u32) -> Vec<u8> {
        let mut img = RgbImage::from_pixel(w, h, Rgb([255, 255, 255]));
        for y in h / 2 - 50..h / 2 + 50 {
            for x in w / 2 - 50..w / 2 + 50 {
                img.put_pixel(x, y, Rgb([255, 0, 0]));
            }
        }
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .unwrap();
        buf
    }

    /// ★ 多边形裁剪的正确性：**顶点围出的区域保留原像素，区域外 alpha = 0**。
    ///
    /// 判据 `lasso_crop_polygon_transparent_outside` 的用户级检验就是这个性质。
    /// 能红验证：把 `crop_polygon_from` 里"掩膜外 alpha 置 0"那一步去掉 ⇒
    /// 角外像素 alpha 变成 255，本测试当场红。
    #[test]
    fn polygon_crop_makes_outside_transparent() {
        let pg = page_center_red(400, 400);
        // 一个大三角 (0.15,0.15)(0.85,0.15)(0.5,0.85)：外接矩形 = (0.15,0.15,0.7,0.7)
        let poly = [(0.15f32, 0.15f32), (0.85, 0.15), (0.5, 0.85)];
        let out = crop_polygon_page_png(&pg, &poly).expect("多边形裁剪");
        let img = image::load_from_memory(&out).unwrap().to_rgba8();
        let (w, h) = (img.width(), img.height());
        assert_eq!((w, h), (280, 280), "外接矩形应为 0.7×0.7 页 ⇒ 280×280（不缩放的尺寸）");

        // 外接矩形的**上边两角**是两个顶点 ⇒ 圈内（保留像素，alpha 不透明）。
        assert_eq!(img.get_pixel(0, 0).0[3], 255, "左上顶点在圈内，alpha 必须不透明");
        assert_eq!(img.get_pixel(w - 1, 0).0[3], 255, "右上顶点在圈内，alpha 必须不透明");

        // 外接矩形的**下边两角**远离三角形 ⇒ 圈外（alpha = 0）。
        assert_eq!(img.get_pixel(1, h - 2).0[3], 0, "左下角在圈外，alpha 必须为 0");
        assert_eq!(img.get_pixel(w - 2, h - 2).0[3], 0, "右下角在圈外，alpha 必须为 0");

        // 矩形**中心**在圈内、且落在页中央那块红上 ⇒ 保留成原色、不透明。
        let c = img.get_pixel(w / 2, h / 2).0;
        assert_eq!(c[3], 255, "中心在圈内，alpha 必须不透明");
        assert_eq!([c[0], c[1], c[2]], [255, 0, 0], "中心应保留原像素（红）");

        // 两面都要有：产物确实含透明区（否则"圈外透明"没做）。
        assert!(img.pixels().any(|p| p.0[3] == 0), "必须存在圈外透明像素");
        assert!(img.pixels().any(|p| p.0[3] != 0), "必须存在圈内不透明像素");
    }

    /// ★ 多边形裁剪也必须**逐字节确定**（同页同多边形两次裁剪相同）。
    ///
    /// 判据 `lasso_crop_deterministic_for_the_same_polygon`。理由与矩形同：
    /// `formula_latex_cache` 的键 = `sha1(裁剪字节)`，"同一圈选点第二次不花钱"
    /// 全靠这一条。能红验证：在裁剪里引入任何随调用变化的量（时间/随机）即红。
    #[test]
    fn polygon_crop_is_deterministic_for_the_same_polygon() {
        let pg = page_center_red(400, 400);
        let poly = [(0.2f32, 0.2f32), (0.8, 0.25), (0.6, 0.8), (0.25, 0.7)];
        let a = crop_polygon_page_png(&pg, &poly).expect("首次裁剪");
        let b = crop_polygon_page_png(&pg, &poly).expect("二次裁剪");
        assert_eq!(a, b, "同一页 + 同一多边形必须逐字节相同（否则缓存键对不上）");
        assert_eq!(
            crate::study::formula::image_cache_key(&a),
            crate::study::formula::image_cache_key(&b),
            "缓存键必须相同"
        );
        assert!(a.starts_with(&[0x89, b'P', b'N', b'G']), "产物必须是 PNG");
    }

    /// 顶点 < 3 / 非有限值 ⇒ **明确报错**（不静默退化成矩形）。
    #[test]
    fn polygon_needs_at_least_three_finite_vertices() {
        let pg = page_center_red(200, 200);
        assert!(crop_polygon_page_png(&pg, &[]).is_err(), "0 个顶点");
        assert!(crop_polygon_page_png(&pg, &[(0.1, 0.1)]).is_err(), "1 个顶点");
        assert!(
            crop_polygon_page_png(&pg, &[(0.1, 0.1), (0.9, 0.1)]).is_err(),
            "2 个顶点"
        );
        let nan_poly = [(0.1f32, 0.1f32), (f32::NAN, 0.5), (0.5, 0.9)];
        assert!(crop_polygon_page_png(&pg, &nan_poly).is_err(), "含 NaN");
    }

    /// **自交**多边形（画个"8"字）必须能跑通、不 panic（偶奇规则：自交区算圈外）。
    #[test]
    fn self_intersecting_polygon_does_not_panic() {
        let pg = page_center_red(300, 300);
        // 一个"蝴蝶结"：A→C→B→D，两条对角线相交。
        let bow = [(0.2f32, 0.2f32), (0.8, 0.8), (0.8, 0.2), (0.2, 0.8)];
        let out = crop_polygon_page_png(&pg, &bow).expect("自交多边形也应裁得出来");
        let img = image::load_from_memory(&out).unwrap().to_rgba8();
        assert!(img.width() > 0 && img.height() > 0);
    }
}

