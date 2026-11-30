//! KMP 学习区 · OCR 版面层（O3）
//!
//! ── 这一层要解决什么 ───────────────────────────────────────────────────
//! OCR 会把**不该进 T_ref 的东西**当成正文抓进来。实测本教材一页（p300）抓到的：
//!   · 页眉/页脚：`第4章` / `晶体中的缺陷` / `277`（p500 是 `第 8章`/`固体中的扩散`/`477`）
//!   · **图内文字**：`不滑移` `滑移一次` `(无层错)` `(a)` `(b)` `121`
//! 前者会变成"每页都有一模一样的可点单元"，后者会变成"可点但毫无意义"的单元。
//! ⇒ 必须在进 T_ref 之前分类、把非正文的剔掉。
//!
//! ── 图区怎么判：**墨迹减去文本框** ──────────────────────────────────────
//! 这是本项目 `render/pdf.ts::detectInkRegions`（⚠ 该函数已随重构步骤 2′
//! （`9476468`）删除；现役的对应物是**套索**的多边形抠图）的同一手法，
//! 但**输入更好**：
//! 那边只能用 pdf.js 文字层的片段盒（扫描件上没有，只能退回"整页一块"），
//! 这里用的是 **OCR 自己给出的真实文本框** —— 于是"扣掉文字剩下的墨 = 图"这个定义
//! 在扫描件上第一次真正成立。
//!
//! 四步（与 TS 版同构，便于两边对着看）：
//!   ① 降采样到 400 宽（顺手把抗锯齿噪点抹掉，且与 dpr 无关）
//!   ② 4×4 采样格判"有没有墨"（亮度差）
//!   ③ **扣掉文字**：OCR 文本框覆盖到的格子不算
//!   ④ 8 邻域连通域 + 尺寸过滤 ⇒ 每块一个包围盒
//!
//! ⚠ 不做这一步的后果是**静默**的：T_ref 里多出图内字母，界面上表现为
//!   "这一页莫名多出十几个可点的小框"，而所有断言仍然全绿。

#![allow(dead_code)]
// ⚠ 模块级 `allow(dead_code)`（2026-11-24 第 1 轮评审 Q-01）：
//   本模块是**已下线**的 OCR 链路的一部分 —— `study/ocr/commands.rs` 顶部记着
//   「重构步骤 2′ 删除了整条 OCR 命令」，前端的 `buildOcrTextLayer` / `ocr-layer.ts`
//   也一起删了，所以这里的东西当前**没有调用者**。
//
//   **为什么不删**：这些算法是逐条对照 `rapidocr_onnxruntime 1.2.3` 的 Python 实现
//   移植过来的（归一化顺序、resize 取整、CTC 去重都对过），删掉等于丢掉那份对账成果。
//   **什么时候接线**：等学习区重新需要"扫描件自动认字"时（当前走的是外部注入的
//   文字层），接线前请先读本文件头部的对齐说明，不要另写一份。
//
//   ⇒ 评审若看到"实现了却从不调用"，答案是：**它是有意留着的移植件，不是半成品**。

use super::ppocr::OcrLine;
use image::RgbImage;

/// 一行文字所属的版面区域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Band {
    /// 正文 —— **只有这一档进 T_ref**
    Body,
    /// 页眉带（书眉 / 章名 / 页码）
    Header,
    /// 页脚带（页码 / 脚注）
    Footer,
    /// 落在图区里（图内标注、坐标轴标签…）
    Figure,
}

// ── 参数（唯一处；每个都写清为什么是这个量级）──────────────────────────
/// 页眉带高度占比。实测 p300 的页眉在 y/H = 0.049，正文从 0.53 起 ⇒ 0.09 有足够余量。
pub const HEADER_FRAC: f32 = 0.09;
/// 页脚带起始占比。
pub const FOOTER_FRAC: f32 = 0.94;
/// 降采样目标宽度（像素）。越小越快越糊；400 与 TS 版一致。
const TARGET_W: u32 = 400;
/// 亮度低于它算"墨"（0–255）。
const INK_LUM: u32 = 200;
/// 一个采样格里至少这么大比例的像素是墨才算数。
const INK_MIN: f32 = 0.06;
/// 采样格边长（降采样图的像素）。
const BLOCK: u32 = 4;
/// 一个区域每边至少占几格。
const MIN_SIDE: u32 = 2;
/// 文本框外扩（采样格数）—— 字形会略微超出 OCR 给的框。
const TEXT_PAD_CELLS: i64 = 1;

/// 图区（页内比例 0..1）。
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct FigureRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// 一页的分类结果。
pub struct PageLayout {
    pub bands: Vec<Band>,
    pub figures: Vec<FigureRect>,
}

/// 把一页的文字行分类。
///
/// `lines` 必须是**原图像素坐标**（与 `img` 同一张图），否则几何判据全错。
pub fn classify(img: &RgbImage, lines: &[OcrLine]) -> PageLayout {
    let (iw, ih) = (img.width().max(1), img.height().max(1));
    let figures = figure_regions(img, lines);

    let bands = lines
        .iter()
        .map(|l| {
            let (x, y, w, h) = l.bbox();
            let cy = (y + h / 2.0) / ih as f32;
            // ① 页眉/页脚带：先判 —— 它们在几何上最确定（位置就是定义）
            if cy < HEADER_FRAC {
                return Band::Header;
            }
            if cy > FOOTER_FRAC {
                return Band::Footer;
            }
            // ② 图区：行**中心**落在图区矩形内
            let cx = (x + w / 2.0) / iw as f32;
            for f in &figures {
                if cx >= f.x && cx <= f.x + f.w && cy >= f.y && cy <= f.y + f.h {
                    return Band::Figure;
                }
            }
            Band::Body
        })
        .collect();

    PageLayout { bands, figures }
}

/// 图区检测（墨迹 − 文本框）。返回页内比例。
pub fn figure_regions(img: &RgbImage, lines: &[OcrLine]) -> Vec<FigureRect> {
    let (iw, ih) = (img.width().max(1), img.height().max(1));
    let sw = TARGET_W.min(iw).max(1);
    let sh = ((sw as f32 * ih as f32) / iw as f32).round().max(1.0) as u32;

    let cols = sw.div_ceil(BLOCK) as i64;
    let rows = sh.div_ceil(BLOCK) as i64;
    let (cn, rn) = (cols as usize, rows as usize);

    // ③ 先把文本框映射成采样格集合（外扩 TEXT_PAD_CELLS）
    let sx = sw as f32 / iw as f32;
    let sy = sh as f32 / ih as f32;
    let mut text_cell = vec![false; cn * rn];
    for l in lines {
        let (x, y, w, h) = l.bbox();
        let c0 = ((x * sx) as i64 / BLOCK as i64 - TEXT_PAD_CELLS).max(0);
        let c1 = (((x + w) * sx) as i64 / BLOCK as i64 + TEXT_PAD_CELLS).min(cols - 1);
        let r0 = ((y * sy) as i64 / BLOCK as i64 - TEXT_PAD_CELLS).max(0);
        let r1 = (((y + h) * sy) as i64 / BLOCK as i64 + TEXT_PAD_CELLS).min(rows - 1);
        for r in r0..=r1 {
            for c in c0..=c1 {
                if r >= 0 && c >= 0 {
                    text_cell[r as usize * cn + c as usize] = true;
                }
            }
        }
    }

    // ①② 降采样 + 判墨（最近邻采样：这一层只用来划区域，不需要插值质量）
    let raw = img.as_raw();
    let mut grid = vec![false; cn * rn];
    for r in 0..rn {
        for c in 0..cn {
            if text_cell[r * cn + c] {
                continue;
            }
            let x0 = (c as u32) * BLOCK;
            let y0 = (r as u32) * BLOCK;
            let x1 = (x0 + BLOCK).min(sw);
            let y1 = (y0 + BLOCK).min(sh);
            let mut ink = 0u32;
            let mut n = 0u32;
            for yy in y0..y1 {
                let syy = (yy as f32 / sy) as u32;
                for xx in x0..x1 {
                    let sxx = (xx as f32 / sx) as u32;
                    if sxx >= iw || syy >= ih {
                        continue;
                    }
                    let o = ((syy * iw + sxx) * 3) as usize;
                    let lum = (299 * raw[o] as u32 + 587 * raw[o + 1] as u32 + 114 * raw[o + 2] as u32) / 1000;
                    if lum < INK_LUM {
                        ink += 1;
                    }
                    n += 1;
                }
            }
            if n > 0 && (ink as f32 / n as f32) >= INK_MIN {
                grid[r as usize * cn + c as usize] = true;
            }
        }
    }

    // ④ 8 邻域连通域
    let mut seen = vec![false; cn * rn];
    let mut out = Vec::new();
    for r0 in 0..rn {
        for c0 in 0..cn {
            let i0 = r0 * cn + c0;
            if !grid[i0] || seen[i0] {
                continue;
            }
            // 栈里放 (行, 列) 而不是展平下标：邻域算术天然是二维的，
            // 展平再拆回去要反复做 `/` `%`，而且正是这里最容易把 i64/usize 写混。
            let mut stack: Vec<(i64, i64)> = vec![(r0 as i64, c0 as i64)];
            seen[i0] = true;
            let (mut mnc, mut mxc, mut mnr, mut mxr) = (c0, c0, r0, r0);
            while let Some((cr, cc)) = stack.pop() {
                let (cu, ru) = (cc as usize, cr as usize);
                mnc = mnc.min(cu);
                mxc = mxc.max(cu);
                mnr = mnr.min(ru);
                mxr = mxr.max(ru);
                for dr in -1i64..=1 {
                    for dc in -1i64..=1 {
                        let (nr, nc) = (cr + dr, cc + dc);
                        if nr < 0 || nc < 0 || nr >= rows || nc >= cols {
                            continue;
                        }
                        let ni = nr as usize * cn + nc as usize;
                        if grid[ni] && !seen[ni] {
                            seen[ni] = true;
                            stack.push((nr, nc));
                        }
                    }
                }
            }
            let span_c = (mxc - mnc + 1) as u32;
            let span_r = (mxr - mnr + 1) as u32;
            if span_c < MIN_SIDE || span_r < MIN_SIDE {
                continue;
            }
            out.push(FigureRect {
                x: (mnc as u32 * BLOCK) as f32 / sw as f32,
                y: (mnr as u32 * BLOCK) as f32 / sh as f32,
                w: (span_c * BLOCK) as f32 / sw as f32,
                h: (span_r * BLOCK) as f32 / sh as f32,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x: f32, y: f32, w: f32, h: f32, text: &str) -> OcrLine {
        OcrLine {
            text: text.to_string(),
            score: 0.9,
            quad: [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
        }
    }

    /// **版面带普查**（读真书 OCR 缓存，量"哪些行被判成图内文字"）。
    ///
    /// 复跑：`KMP_REAL_BOOK=<pdf> cargo test --offline real_book_band_census -- --ignored --nocapture`
    /// 页区间用 `KMP_BAND_PAGES=300-304` 指定（默认 300-304）。
    ///
    /// 为什么要在**改版面判据之前**先跑一次：改完要升 `cache::SCHEMA`
    /// （版面判据变了 ⇒ 旧缓存 fail-closed 失效），那时就读不到旧口径的数了。
    /// 没有旧数，就只剩"改完看起来更好了"这种不可证伪的说法。
    #[test]
    #[ignore = "读真书 OCR 缓存；只有本机（缓存/真书在场）才有意义"]
    fn real_book_band_census() {
        let Ok(path) = std::env::var("KMP_REAL_BOOK") else {
            println!("未设 KMP_REAL_BOOK，跳过");
            return;
        };
        let spec = std::env::var("KMP_BAND_PAGES").unwrap_or_else(|_| "300-304".into());
        let (a, b) = match spec.split_once('-') {
            Some((x, y)) => (x.parse::<u32>().unwrap_or(300), y.parse::<u32>().unwrap_or(304)),
            None => (300, 304),
        };
        let doc = std::path::Path::new(&path);
        println!("\n===== 版面带普查（页 {a}-{b}）=====");
        let mut fig_lines: Vec<String> = Vec::new();
        let mut hist: std::collections::HashMap<&'static str, (usize, usize)> =
            std::collections::HashMap::new();
        let mut pages_seen = 0usize;
        for pg in a..=b {
            let Some(cp) = crate::study::ocr::cache::load_page(doc, pg) else {
                continue;
            };
            pages_seen += 1;
            let named = |bd: Band| match bd {
                Band::Body => "正文",
                Band::Header => "页眉",
                Band::Footer => "页脚",
                Band::Figure => "图内",
            };
            for l in &cp.lines {
                let e = hist.entry(named(l.band)).or_insert((0, 0));
                e.0 += 1;
                e.1 += l.text.chars().count();
                if l.band == Band::Figure {
                    fig_lines.push(format!("p{pg}: {}", l.text));
                }
            }
            println!(
                "  第 {pg} 页：行 {}｜图区 {} 个",
                cp.lines.len(),
                cp.figures.len()
            );
        }
        let mut rows: Vec<(&str, (usize, usize))> = hist.into_iter().collect();
        rows.sort_by(|x, y| y.1 .0.cmp(&x.1 .0));
        println!("\n| 带 | 行数 | 字数 |");
        println!("|---|---|---|");
        for (k, (n, ch)) in &rows {
            println!("| {k} | {n} | {ch} |");
        }
        println!("\n判成「图内文字」的行（共 {} 行）：", fig_lines.len());
        for t in &fig_lines {
            println!("  {t}");
        }
        println!("（读到的页数 {pages_seen}）");

        // ── 关键：**漏判**了多少（只列"判成图内"的看不出漏判）─────────────
        // 判据显式写在这里，便于复核：子图标签 / 图题 / 表题。三者都是
        // "原文里的图内或图旁文字"，正常不该进 T_ref。
        let looks_like_fig_label = |t: &str| -> bool {
            let has_sub = ["(a)", "(b)", "(c)", "（a）", "（b）", "（c）"].iter().any(|k| t.contains(k));
            let has_cap = t.starts_with("图 ") || t.starts_with("图1") || t.starts_with("表 ")
                || t.starts_with("表1");
            has_sub || has_cap
        };
        let mut leaked: Vec<String> = Vec::new();
        for pg in a..=b {
            let Some(cp) = crate::study::ocr::cache::load_page(doc, pg) else {
                continue;
            };
            for l in &cp.lines {
                if l.band == Band::Body && looks_like_fig_label(&l.text) {
                    leaked.push(format!("p{pg}: {}", l.text));
                }
            }
        }
        println!("\n疑似图内标签却被判成正文的（共 {} 行）：", leaked.len());
        for t in leaked.iter().take(40) {
            println!("  {t}");
        }
    }

    /// 页眉/页脚按 y 带判 —— 这是本教材实际会命中的那一类。
    #[test]
    fn header_and_footer_by_band() {
        // ⚠ `RgbImage::new(w,h)` 的初值是**全黑**（`Rgb([0,0,0])`），不是白！
        //   第一版这里写成 `RgbImage::new(1000,1000)`，于是"整页都是墨"⇒ 处处是图区，
        //   正文行被误判成 `Figure`，测试红了 —— 而**红的是夹具、不是实现**。
        //   这类"夹具自己错了却伪装成实现缺陷"的假红，代价是让人去改本来正确的代码。
        let img = RgbImage::from_pixel(1000, 1000, image::Rgb([255, 255, 255]));
        let lines = vec![
            line(300.0, 40.0, 400.0, 40.0, "第4章"),   // y/H = 0.06 ⇒ 页眉
            line(700.0, 40.0, 100.0, 40.0, "277"),     // 同带
            line(100.0, 500.0, 800.0, 40.0, "正文一行"), // y/H ≈ 0.52 ⇒ 正文
            line(400.0, 960.0, 200.0, 30.0, "960"),    // y/H = 0.975 ⇒ 页脚
        ];
        let lay = classify(&img, &lines);
        assert_eq!(lay.bands[0], Band::Header);
        assert_eq!(lay.bands[1], Band::Header);
        assert_eq!(lay.bands[2], Band::Body);
        assert_eq!(lay.bands[3], Band::Footer);
    }

    /// 图内文字必须落进 `Figure` —— 这是本批要防的最隐蔽的一类噪声。
    #[test]
    fn figure_text_is_not_body() {
        // 造一张"上半页有一块实心墨、下半页是白底"的图
        let mut img = RgbImage::from_pixel(800, 1000, image::Rgb([255, 255, 255]));
        for y in 150..600 {
            for x in 60..740 {
                img.put_pixel(x, y, image::Rgb([20, 20, 20]));
            }
        }
        let lines = vec![
            // 落在墨块里的"图内标注"
            line(300.0, 300.0, 120.0, 40.0, "(a)"),
            // 白底上的正文（在图区外）
            line(60.0, 800.0, 680.0, 40.0, "这是一行正文"),
        ];
        let lay = classify(&img, &lines);
        assert!(!lay.figures.is_empty(), "实心墨块必须被检成图区");
        assert_eq!(lay.bands[0], Band::Figure, "墨块内的文字应判为图内文字");
        assert_eq!(lay.bands[1], Band::Body, "白底上的正文仍应是正文");
    }

    /// **反面对照**：没有墨的地方不许凭空造出图区。
    /// 只有这一半在场的断言挡不住"阈值过松 ⇒ 到处是图区"。
    #[test]
    fn blank_page_has_no_figure() {
        let img = RgbImage::from_pixel(800, 1000, image::Rgb([255, 255, 255]));
        let lines = vec![line(60.0, 800.0, 680.0, 40.0, "只有正文")];
        let lay = classify(&img, &lines);
        assert!(lay.figures.is_empty(), "全白页不该检出任一图区：{:?}", lay.figures.len());
        assert_eq!(lay.bands[0], Band::Body);
    }

    /// 文本框覆盖到的墨**不得**再被算成图区（这就是"扣掉文字"那一步）。
    /// 能红验证：把 `text_cell` 的判定去掉 ⇒ 整页文字都会被当成一块巨大的图区。
    #[test]
    fn text_boxes_subtract_ink() {
        // 一张"整页都是墨"的图，但文本行已经覆盖了它 ⇒ 不应剩图区
        let mut img = RgbImage::from_pixel(800, 1000, image::Rgb([255, 255, 255]));
        for y in 0..1000 {
            for x in 0..800 {
                img.put_pixel(x, y, image::Rgb([10, 10, 10]));
            }
        }
        let lines: Vec<OcrLine> = (0..10)
            .map(|i| line(0.0, i as f32 * 100.0, 800.0, 100.0, "整行"))
            .collect();
        let lay = classify(&img, &lines);
        assert!(
            lay.figures.is_empty(),
            "整页墨都被文本行覆盖时不该剩图区（扣文字那一步失效了），实得 {} 块",
            lay.figures.len()
        );
        assert!(lay.bands.iter().all(|b| *b == Band::Body || *b == Band::Header || *b == Band::Footer));
    }
}
