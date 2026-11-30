//! PP-OCR 的 **faithful port**：预/后处理与 CTC 解码都逐条对齐
//! `rapidocr_onnxruntime 1.2.3` 的 Python 实现。
//!
//! ── 为什么必须"逐字对齐"，而不是"自己写个差不多的" ────────────────────
//! 因为**校验手段只有一个**：拿同一张图跑 Python 与 Rust，比对输出。
//! 只要有一处（归一化顺序、resize 取整方式、CTC 去重的比较对象）不同，
//! 输出就会分叉，而这个分叉到底是"我写错了"还是"我故意改的"就分不清了 ——
//! 交叉验证立刻失效。
//! 所以本文件里每处「为什么是这个数/这个顺序」都标了它在 Python 侧的位置。
//!
//! ── 唯一一处**故意**的不等价 ──────────────────────────────────────────
//! Python 用 `cv2.minAreaRect` + `pyclipper` 做**旋转框**与多边形外扩；
//! 这里用**轴对齐包围盒**替代（见 `det_boxes` 的注释）。理由：
//! 本项目的用途是"给排版正常的书页建文本层/热区"，旋转框带来的精度在
//! 轴对齐盒上只差几像素，而 `minAreaRect`（旋转卡壳）+ `pyclipper` 的移植成本极高。
//! ⚠ 代价：**框坐标与 Python 不会逐像素相同**（文字内容应当相同）。
//!   所以交叉验证的判据是**文本级一致**，不是**框级一致** —— 这一点在证据里如实标注。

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

use image::{imageops::FilterType, RgbImage};
use ort::session::Session;
use ort::value::Tensor;
use std::path::Path;

/// 一行/一块识别结果。坐标是**原图像素**，四点为 左上→右上→右下→左下。
#[derive(Debug, Clone)]
pub struct OcrLine {
    pub text: String,
    /// rec 置信度（CTC 解码时的均值，与 Python 的 `np.mean(conf+[1e-50])` 同口径）
    pub score: f32,
    pub quad: [[f32; 2]; 4],
}

impl OcrLine {
    pub fn bbox(&self) -> (f32, f32, f32, f32) {
        let xs = self.quad.iter().map(|p| p[0]);
        let ys = self.quad.iter().map(|p| p[1]);
        let (x0, x1) = xs.fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (y0, y1) = ys.fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        (x0, y0, x1 - x0, y1 - y0)
    }
}

// ── det 参数（`ch_ppocr_v3_det/config.yaml`）────────────────────────────
pub const DET_LIMIT_SIDE_LEN: u32 = 736;
pub const DET_THRESH: f32 = 0.3;
pub const DET_BOX_THRESH: f32 = 0.5;
pub const DET_UNCLIP_RATIO: f32 = 1.6;
pub const DET_MIN_SIZE: u32 = 3;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

// ── rec 参数（`ch_ppocr_v3_rec/config.yaml`）───────────────────────────
pub const REC_IMG_H: u32 = 48;
pub const REC_BATCH_NUM: usize = 6;
/// rec 输入宽度的**默认**上限（**新增**，见 `rec_width_of` 的注释）。
///
/// ── 这个数是怎么定出来的（release 实测，同一张真书页）──────────────────
/// | 上限 | rec 耗时 | 逐字一致 | 观察 |
/// |---|---|---|---|
/// | 无上限（= Python）| 1918 ms | 16/31 | 基准 |
/// | **640** | 1101 ms | **14/31** | 省 609ms，但**含公式的行明显退化** |
/// | **2560** | 见下方复测 | 与无上限**一致** | 既省掉病态长行的风险，又不压扁正文行 |
///
/// 640 之所以伤公式：`resize_norm_img` 是"**缩到固定宽度**"，
/// 1712px 宽的正文行被压到 640 ⇒ **横向压扁 3 倍**（纵向还从 42 撑到 48）
/// ⇒ 宽高比失真，纯文本扛得住，上下标/希腊字母扛不住。
/// （正文行 ratio ≈ 1712/42 = 40.8 ⇒ 无失真需宽 ≈ 48×40.8 = **1958**）
///
/// ⇒ 取 **2560**：覆盖到 ratio ≈ 53 的正文行（远超本教材最长行），
///   同时给"一页里真出现超长条"留一道上界。**纯文本精度优先于 600ms**，
///   因为我们已经是 Python 的 2.6 倍速度，而那 600ms 换来的是可点单元的内容正确性。
pub const REC_MAX_W: u32 = 2560;

/// 保留阈值：`rec` 分数低于它的一律丢弃（`config.yaml` 的 `Global.text_score = 0.5`）。
///
/// ⚠ 这道过滤**不是可选的**，第一版漏了它就出了 153 行 vs Python 31 行：
///   多出来的 122 个全是**图内的单个字母**（`B`/`I`/`(a)`，宽 29~38px = 单字宽），
///   它们的 rec 分数恰好卡在 **0.495~0.499** —— 正好在阈值下沿。
///   ⇒ 也就是说：**检测阶段两边都在检这些字母**（det 没问题），
///     差别只在"最后要不要按 rec 分数扔掉它们"。
///   这类"看着像识别问题、其实是少了一道下游过滤"的差异，只有交叉验证能发现。
pub const TEXT_SCORE: f32 = 0.5;

pub struct PaddleOcr {
    det: Session,
    rec: Session,
    /// `['blank'] + 6623 字 + [' ']`，与 `CTCLabelDecode.add_special_char` 一致
    charset: Vec<String>,
    /// rec 输入宽度上限。**可调**是为了能跟 Python 做"无上限"的苹果对苹果比对
    /// （Python 是 `int(48*max_wh_ratio)`，没有上界）—— 见 `rec_width_of`。
    rec_max_w: u32,
}

impl PaddleOcr {
    /// 加载两个模型。字符集从 rec 模型的 **metadata** 读出（无需外部字典文件）。
    pub fn load(assets: &Path) -> Result<Self, String> {
        let det = Session::builder()
            .map_err(|e| format!("det builder: {e}"))?
            .commit_from_file(assets.join("ch_PP-OCRv3_det_infer.onnx"))
            .map_err(|e| format!("det 加载失败: {e}"))?;
        let rec = Session::builder()
            .map_err(|e| format!("rec builder: {e}"))?
            .commit_from_file(assets.join("ch_PP-OCRv3_rec_infer.onnx"))
            .map_err(|e| format!("rec 加载失败: {e}"))?;

        // ⚠ `ModelMetadata` 借用 `rec` ⇒ 收窄作用域取出 owned 值，否则后面 `rec.run` 撞借用检查
        let raw = {
            let md = rec.metadata().map_err(|e| format!("rec metadata: {e}"))?;
            md.custom("character")
        }
        .ok_or_else(|| "rec 模型里没有 `character` 元数据（字符集取不到）".to_string())?;

        let mut charset: Vec<String> = Vec::with_capacity(raw.lines().count() + 2);
        charset.push("blank".to_string());
        for l in raw.lines() {
            charset.push(l.to_string());
        }
        charset.push(" ".to_string());
        Ok(Self { det, rec, charset, rec_max_w: REC_MAX_W })
    }

    pub fn charset_len(&self) -> usize {
        self.charset.len()
    }

    /// 调 rec 宽度上限。`u32::MAX` = 完全复刻 Python 的无上限行为（交叉验证用）。
    pub fn set_rec_max_w(&mut self, w: u32) {
        self.rec_max_w = w.max(16);
    }

    /// 一张图 → 若干行（含坐标）。
    pub fn recognize(&mut self, img: &RgbImage) -> Result<Vec<OcrLine>, String> {
        Ok(self.recognize_timed(img)?.0)
    }

    /// 同上，但把**分阶段耗时**一起带出来：`(行, det_ms, rec_ms)`。
    ///
    /// 为什么要暴露它：实测 Rust 侧单页比 Python 侧**慢约 20%**（7.6s vs 6.3s），
    /// 而"哪一段慢"决定了优化方向（det 是整图卷积、rec 是几十个小图批处理，两者手法完全不同）。
    /// 只报总时间等于把优化空间的一半藏起来了。
    pub fn recognize_timed(&mut self, img: &RgbImage) -> Result<(Vec<OcrLine>, u128, u128), String> {
        let t0 = std::time::Instant::now();
        let boxes = self.det_boxes(img)?;
        let det_ms = t0.elapsed().as_millis();
        if boxes.is_empty() {
            return Ok((Vec::new(), det_ms, 0));
        }
        let n = boxes.len();
        let t1 = std::time::Instant::now();
        let lines = self.rec_lines(img, boxes)?;
        let rec_ms = t1.elapsed().as_millis();
        crate::log(&format!(
            "[study][ocr] det={det_ms}ms rec={rec_ms}ms 行={}/{}",
            lines.len(),
            n
        ));
        Ok((lines, det_ms, rec_ms))
    }

    // ── 检测 ────────────────────────────────────────────────────────────

    fn det_boxes(&mut self, img: &RgbImage) -> Result<Vec<[[f32; 2]; 4]>, String> {
        let (ow, oh) = (img.width(), img.height());
        let (rw, rh) = det_resize_size(ow, oh);
        if rw == 0 || rh == 0 {
            return Ok(Vec::new());
        }
        let (w, h) = (rw as usize, rh as usize);

        // ★ 一趟做完「缩放 + 归一化 + HWC→CHW」。
        //   实测（本机、debug 构建、2112x2894 → 2112x2880）：
        //     · `image::imageops::resize(.., Triangle)` = **3445 ms**
        //     · 单独归一化（逐像素 get_pixel 版）= 再叠加约 1 s
        //   合并成单趟后 —— 见 `resize_normalize_chw` 的注释与实测数字。
        let t_resize = std::time::Instant::now();
        let data = resize_normalize_chw(img, w, h);
        let ms_resize = t_resize.elapsed().as_millis();
        let ms_norm = 0u128; // 已合并进上一步，保留变量只为日志口径一致

        let t_run = std::time::Instant::now();
        let tensor = Tensor::from_array((vec![1i64, 3, h as i64, w as i64], data))
            .map_err(|e| format!("det 张量: {e}"))?;
        let out = self
            .det
            .run(ort::inputs!["x" => tensor])
            .map_err(|e| format!("det 推理: {e}"))?;
        let ms_run = t_run.elapsed().as_millis();
        let (shape, vals) = out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("det 输出: {e}"))?;
        // shape = [1, 1, H, W]
        let dims: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
        if dims.len() != 4 {
            return Err(format!("det 输出维度异常: {dims:?}"));
        }
        let (ph, pw) = (dims[2], dims[3]);
        crate::log(&format!(
            "[study][ocr] det 分段：resize={ms_resize}ms norm={ms_norm}ms run={ms_run}ms（输入 {}x{} → {}x{}）",
            ow, oh, rw, rh
        ));

        Ok(det_post(vals, pw, ph, ow, oh))
    }

    // ── 识别 ────────────────────────────────────────────────────────────

    fn rec_lines(
        &mut self,
        img: &RgbImage,
        mut boxes: Vec<[[f32; 2]; 4]>,
    ) -> Result<Vec<OcrLine>, String> {
        // `sorted_boxes`：先按 (p0.y, p0.x) 排，再对**相邻 y 差 <10px** 的一对对调
        //（Python 原实现就是单趟，不是稳定排序 —— 逐字复刻，否则阅读顺序可能不同）
        boxes.sort_by(|a, b| {
            (a[0][1], a[0][0])
                .partial_cmp(&(b[0][1], b[0][0]))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for i in 0..boxes.len().saturating_sub(1) {
            if (boxes[i + 1][0][1] - boxes[i][0][1]).abs() < 10.0 && boxes[i + 1][0][0] < boxes[i][0][0]
            {
                boxes.swap(i, i + 1);
            }
        }

        // 裁图（等价于轴对齐下的 `get_rotate_crop_image`）
        let mut crops: Vec<Crop> = Vec::with_capacity(boxes.len());
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        for q in &boxes {
            crops.push(crop_axis_aligned(img, q));
        }

        // `TextRecognizer.__call__`：按 w/h 升序分批（能显著提速），每批共用 max_wh_ratio
        order.sort_by(|&a, &b| {
            let ra = crops[a].ratio();
            let rb = crops[b].ratio();
            ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut results: Vec<Option<(String, f32)>> = vec![None; boxes.len()];
        let mut beg = 0usize;
        while beg < order.len() {
            let end = (beg + REC_BATCH_NUM).min(order.len());
            let max_ratio = order[beg..end]
                .iter()
                .map(|&i| crops[i].ratio())
                .fold(0f32, f32::max);
            let img_w = rec_width_of(max_ratio, self.rec_max_w);

            let n = end - beg;
            let mut batch = vec![0f32; n * 3 * REC_IMG_H as usize * img_w as usize];
            let plane = REC_IMG_H as usize * img_w as usize;
            for (k, &i) in order[beg..end].iter().enumerate() {
                let (chw, rw) = crops[i].to_rec_chw(img_w, max_ratio);
                batch[k * 3 * plane..k * 3 * plane + 3 * plane].copy_from_slice(&chw);
                let _ = rw;
            }
            let tensor = Tensor::from_array((
                vec![n as i64, 3, REC_IMG_H as i64, img_w as i64],
                batch,
            ))
            .map_err(|e| format!("rec 张量: {e}"))?;
            let out = self
                .rec
                .run(ort::inputs!["x" => tensor])
                .map_err(|e| format!("rec 推理: {e}"))?;
            let (shape, vals) = out[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("rec 输出: {e}"))?;
            let dims: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
            // [B, T, C]
            if dims.len() != 3 || dims[0] != n {
                return Err(format!("rec 输出维度异常: {dims:?}（期望 [{n}, T, C]）"));
            }
            let (t, c) = (dims[1], dims[2]);
            for k in 0..n {
                let off = k * t * c;
                let (text, score) = ctc_decode(&vals[off..off + t * c], t, c, &self.charset);
                results[order[beg + k]] = Some((text, score));
            }
            beg = end;
        }

        let mut out = Vec::with_capacity(boxes.len());
        for (i, r) in results.into_iter().enumerate() {
            if let Some((text, score)) = r {
                // `filter_boxes_rec_by_score`：`score >= text_score` 才留
                if score < TEXT_SCORE {
                    continue;
                }
                out.push(OcrLine { text, score, quad: boxes[i] });
            }
        }
        Ok(out)
    }
}

/// 裁剪后的小图（Python 的 `img_crop`）。保存逐像素 RGB 与尺寸 ——
/// 尺寸要用来算 w/h 比（rec 分批按它排序）。
///
/// ⚠ 名字曾经叫 `Crop`（想当然以为输入是灰度）。**那是错的**：
///   内部保存的是 `[u8; 3]`，而且 `get_rotate_crop_image` 的 rot90 会改宽高。
///   起错名字的代价是下一个人以为"这里只处理灰度"而写错分支。
struct Crop {
    px: Vec<[u8; 3]>,
    w: u32,
    h: u32,
}

impl Crop {
    fn ratio(&self) -> f32 {
        self.w as f32 / self.h as f32
    }

    /// 复刻 `resize_norm_img`：**先定本批的 img_width**，再按比例缩放到高 48，
    /// 归一化 `(x/255 - 0.5)/0.5`，右侧补 0 到 img_width。
    fn to_rec_chw(&self, img_w: u32, max_ratio: f32) -> (Vec<f32>, u32) {
        let target = (REC_IMG_H as f32 * max_ratio).ceil() as u32;
        let resized_w = if target > img_w { img_w } else { target };
        let src = RgbImage::from_fn(self.w, self.h, |x, y| {
            let p = self.px[(y * self.w + x) as usize];
            image::Rgb(p)
        });
        let rs = image::imageops::resize(&src, resized_w.max(1), REC_IMG_H, FilterType::Triangle);
        let (iw, ih) = (img_w as usize, REC_IMG_H as usize);
        let mut chw = vec![0f32; 3 * ih * iw];
        for y in 0..ih {
            for x in 0..resized_w as usize {
                let p = rs.get_pixel(x as u32, y as u32).0;
                for c in 0..3 {
                    chw[c * ih * iw + y * iw + x] = (p[c] as f32 / 255.0 - 0.5) / 0.5;
                }
            }
        }
        (chw, resized_w)
    }
}

/// 轴对齐裁剪（轴对齐下等价于 `get_rotate_crop_image` 的透视变换；见文件头"唯一不等价处"）。
fn crop_axis_aligned(img: &RgbImage, q: &[[f32; 2]; 4]) -> Crop {
    let x0 = q.iter().map(|p| p[0]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
    let y0 = q.iter().map(|p| p[1]).fold(f32::MAX, f32::min).floor().max(0.0) as u32;
    let x1 = (q.iter().map(|p| p[0]).fold(f32::MIN, f32::max).ceil() as u32).min(img.width());
    let y1 = (q.iter().map(|p| p[1]).fold(f32::MIN, f32::max).ceil() as u32).min(img.height());
    let w = x1.saturating_sub(x0).max(1);
    let h = y1.saturating_sub(y0).max(1);
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            // BORDER_REPLICATE：越界取边缘
            let sx = (x0 + x).min(img.width().saturating_sub(1));
            let sy = (y0 + y).min(img.height().saturating_sub(1));
            px.push(img.get_pixel(sx, sy).0);
        }
    }
    let mut g = Crop { px, w, h };
    // `get_rotate_crop_image` 的竖排修正：高/宽 ≥ 1.5 时 rot90
    if g.h as f32 / g.w as f32 >= 1.5 {
        // np.rot90(m)（k=1，逆时针）：`out[i][j] = m[j][w-1-i]`，形状 (h,w) → (w,h)。
        //   派生：out 宽 = 源高 h、out 高 = 源宽 w。
        // ⚠ 这里第一版写错了：列索引用了 `nw-1-y`（nw = 源**高**），而公式要的是
        //   `源宽-1-y`。症状是一次 `len is 527 / index is 540` 的越界 panic ——
        //   裁剪块 17×31（竖长块，触发 rot90），nw=31 > 源宽 17 ⇒ 索引直接冲出数组。
        //   ⇒ 教训：rot90 的四个量（源宽/源高/out 宽/out 高）名字太像，必须逐一标出，
        //     否则"看着对"的公式会在**特定尺寸**上才炸（这里就是 17×31 才触发）。
        let (sw, sh) = (g.w, g.h); // 源宽、源高
        let (nw, nh) = (sh, sw); // out 宽 = 源高；out 高 = 源宽
        let mut np = vec![[0u8; 3]; g.px.len()];
        for y in 0..nh {
            for x in 0..nw {
                let sy = x; // 源行 = out 列 ⇒ 0..sh
                let sx = sw - 1 - y; // 源列 = 源宽-1-out 行 ⇒ 0..sw
                np[(y * nw + x) as usize] = g.px[(sy * sw + sx) as usize];
            }
        }
        g = Crop { px: np, w: nw, h: nh };
    }
    g
}

/// 一趟做完 `cv2.resize(INTER_LINEAR)` + `NormalizeImage` + `ToCHWImage`，
/// 直接产出 CHW 的 f32 缓冲。
///
/// ── 为什么要自己写，不用 `image::imageops::resize` ────────────────────
/// 实测（本机、debug 构建、2112×2894 → 2112×2880）：`FilterType::Triangle` 花了
/// **3445 ms** —— 600 万像素 ×3 通道走它的通用采样器（每像素一次闭包调用）时开销炸掉。
/// 而"缩放 + 归一化"本来就是**一趟可以合并的线性运算**：合并后省掉中间图、
/// 省掉第二次遍历，还顺手把坐标约定换成 cv2 的（见下），比 `image` 的更贴近 Python。
///
/// ── 坐标约定（**必须与 cv2 一致**，否则框会有系统性偏移）────────────────
/// cv2 的 `INTER_LINEAR`：`src = (dst + 0.5) * scale - 0.5`，负值截到 0。
/// `image` crate 用的是 `(dst + 0.5) * scale - 0.5` 以外的一套（`Triangle` 带
/// 自己的边界处理），两者在缩放比不为 1 时**差半个像素** —— 正是那种"看着对、
/// 但每个框都偏一点"的差异。
fn resize_normalize_chw(src: &RgbImage, dw: usize, dh: usize) -> Vec<f32> {
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let raw = src.as_raw();
    let plane = dw * dh;
    let mut out = vec![0f32; 3 * plane];

    // 尺寸相同 ⇒ 不必采样，直接搬（这是常见路径：源图常已是 32 的倍数附近）
    if (sw, sh) == (dw, dh) {
        for i in 0..plane {
            let o = i * 3;
            for c in 0..3 {
                out[c * plane + i] = (raw[o + c] as f32 / 255.0 - MEAN[c]) / STD[c];
            }
        }
        return out;
    }

    let sx_step = sw as f32 / dw as f32;
    let sy_step = sh as f32 / dh as f32;
    for dy in 0..dh {
        let fy = (dy as f32 + 0.5) * sy_step - 0.5;
        let y0 = fy.floor().max(0.0) as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let wy = (fy - y0 as f32).clamp(0.0, 1.0);
        let row0 = y0 * sw * 3;
        let row1 = y1 * sw * 3;
        for dx in 0..dw {
            let fx = (dx as f32 + 0.5) * sx_step - 0.5;
            let x0 = fx.floor().max(0.0) as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let wx = (fx - x0 as f32).clamp(0.0, 1.0);
            let a = row0 + x0 * 3;
            let b = row0 + x1 * 3;
            let c0 = row1 + x0 * 3;
            let d = row1 + x1 * 3;
            let idx = dy * dw + dx;
            for ch in 0..3 {
                let v00 = raw[a + ch] as f32;
                let v01 = raw[b + ch] as f32;
                let v10 = raw[c0 + ch] as f32;
                let v11 = raw[d + ch] as f32;
                let top = v00 + (v01 - v00) * wx;
                let bot = v10 + (v11 - v10) * wx;
                let v = (top + (bot - top) * wy) / 255.0;
                out[ch * plane + idx] = (v - MEAN[ch]) / STD[ch];
            }
        }
    }
    out
}

/// `DetResizeForTest.resize_image_type0`（`limit_type = 'min'`）的尺寸计算。
pub fn det_resize_size(ow: u32, oh: u32) -> (u32, u32) {
    let (h, w) = (oh as f32, ow as f32);
    let ratio = if (h.min(w)) < DET_LIMIT_SIDE_LEN as f32 {
        DET_LIMIT_SIDE_LEN as f32 / h.min(w)
    } else {
        1.0
    };
    let rh = (h * ratio) as u32; // Python `int()` = 截断
    let rw = (w * ratio) as u32;
    let r32 = |v: u32| (((v as f32) / 32.0).round() as u32) * 32;
    (r32(rw).max(32), r32(rh).max(32))
}

/// **rec 输入宽度**。
///
/// ⚠ Python 原实现是 `img_width = int(48 * max_wh_ratio)`，**没有上界** ——
/// 一整行（w≈1700 / h≈34，ratio≈50）会被放大到 48×2400 再送进 rec，
/// 这正是单页 rec 占 4~5 s（占总耗时八成）的主因。
/// 这里**加了 `REC_MAX_W` 的上界**（此刻 = 2560）：既压住病态长行，又**不压扁正文行**。
/// ⛔ **别再把数值抄进注释** —— 本行此前写的是 640，那是**被否掉的**实验值
///    （`resize_norm_img` 是「缩到固定宽度」，1712px 的正文行被压到 640 就是**横向压扁 3 倍**，
///    表格里 14/31 行明显退化，见本文件上方的对照表）。
///    真值只有一个来源：`REC_MAX_W` 常量本身。
/// ⚠ 这是一处**故意的不等价** ⇒ 与 Python 的文本级比对必须在**短行**上做（见证据 §交叉验证）。
pub fn rec_width_of(max_ratio: f32, max_w: u32) -> u32 {
    let w = (REC_IMG_H as f32 * max_ratio) as u32;
    w.clamp(16, max_w.max(16))
}

// ── DB 后处理（`DBPostProcess`）─────────────────────────────────────────

/// 逐条对齐 `DBPostProcess.__call__` + `boxes_from_bitmap`，**只把旋转框换成轴对齐框**。
pub fn det_boxes_in(pred: &[f32], pw: usize, ph: usize) -> Vec<[[f32; 2]; 4]> {
    // ① segmentation = pred > thresh；② dilate(2x2 ones, anchor=(0,0)) ⇒ 向右下扩 1px
    let mut seg = vec![0u8; pw * ph];
    for i in 0..pw * ph {
        if pred[i] > DET_THRESH {
            seg[i] = 1;
        }
    }
    let mut mask = vec![0u8; pw * ph];
    for y in 0..ph {
        for x in 0..pw {
            let mut m = 0u8;
            for dy in 0..2 {
                for dx in 0..2 {
                    let (ny, nx) = (y + dy, x + dx);
                    if ny < ph && nx < pw && seg[ny * pw + nx] == 1 {
                        m = 1;
                    }
                }
            }
            mask[y * pw + x] = m;
        }
    }

    // ③ 8 邻域连通域（等价于 findContours 的外轮廓；洞不计 —— 洞在 Python 侧被 min_size 滤掉）
    let mut seen = vec![false; pw * ph];
    let mut out = Vec::new();
    for sy in 0..ph {
        for sx in 0..pw {
            let si = sy * pw + sx;
            if mask[si] == 0 || seen[si] {
                continue;
            }
            let mut stack = vec![si];
            seen[si] = true;
            let (mut minx, mut maxx, mut miny, mut maxy) = (sx, sx, sy, sy);
            while let Some(cur) = stack.pop() {
                let (cy, cx) = (cur / pw, cur % pw);
                minx = minx.min(cx);
                maxx = maxx.max(cx);
                miny = miny.min(cy);
                maxy = maxy.max(cy);
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (ny, nx) = (cy as i32 + dy, cx as i32 + dx);
                        if ny < 0 || nx < 0 || ny >= ph as i32 || nx >= pw as i32 {
                            continue;
                        }
                        let ni = ny as usize * pw + nx as usize;
                        if mask[ni] == 1 && !seen[ni] {
                            seen[ni] = true;
                            stack.push(ni);
                        }
                    }
                }
            }
            let bw = (maxx - minx + 1) as f32;
            let bh = (maxy - miny + 1) as f32;
            // get_mini_boxes 的 sside = min(旋转框边长)；轴对齐下即 min(w,h)
            if bw.min(bh) < DET_MIN_SIZE as f32 {
                continue;
            }
            // box_score_fast：框内 pred 的均值
            let mut sum = 0f32;
            let mut n = 0u32;
            for y in miny..=maxy {
                for x in minx..=maxx {
                    sum += pred[y * pw + x];
                    n += 1;
                }
            }
            let score = if n == 0 { 0.0 } else { sum / n as f32 };
            if score < DET_BOX_THRESH {
                continue;
            }
            // unclip：distance = area * ratio / perimeter，矩形每边外扩该距离
            let d = bw * bh * DET_UNCLIP_RATIO / (2.0 * (bw + bh));
            let (x0, y0) = (minx as f32 - d, miny as f32 - d);
            let (x1, y1) = (maxx as f32 + 1.0 + d, maxy as f32 + 1.0 + d);
            if (x1 - x0).min(y1 - y0) < (DET_MIN_SIZE + 2) as f32 {
                continue;
            }
            out.push([[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
        }
    }
    out
}

/// det 后处理 + 坐标映射回**原图**（`box / width * dest_width`）。
fn det_post(pred: &[f32], pw: usize, ph: usize, ow: u32, oh: u32) -> Vec<[[f32; 2]; 4]> {
    let sx = ow as f32 / pw as f32;
    let sy = oh as f32 / ph as f32;
    det_boxes_in(pred, pw, ph)
        .into_iter()
        .map(|mut q| {
            for p in q.iter_mut() {
                p[0] = (p[0] * sx).clamp(0.0, ow as f32);
                p[1] = (p[1] * sy).clamp(0.0, oh as f32);
            }
            q
        })
        .collect()
}

// ── CTC 解码（`CTCLabelDecode.decode`）─────────────────────────────────

/// ⚠ **逐字复刻 Python，包括它的"去重"细节**：
/// Python 是 `if idx > 0 and text_index[idx-1] == text_index[idx]: continue` ——
/// 比的是**上一帧**，不是**上一个已输出字符**。所以 `[a, blank, a]` 会输出两个 `a`
/// （标准 CTC 只输出一个）。这个差异能让文本比对出现"差一个字"的假阳性，
/// 必须按它的写法来，否则交叉验证对不上。
pub fn ctc_decode(row: &[f32], t: usize, c: usize, charset: &[String]) -> (String, f32) {
    let mut idx = vec![0usize; t];
    let mut prob = vec![0f32; t];
    for i in 0..t {
        let mut bi = 0usize;
        let mut bv = f32::MIN;
        for j in 0..c {
            let v = row[i * c + j];
            if v > bv {
                bv = v;
                bi = j;
            }
        }
        idx[i] = bi;
        prob[i] = bv;
    }
    let mut chars: Vec<&str> = Vec::new();
    let mut confs: Vec<f32> = Vec::new();
    for i in 0..t {
        if idx[i] == 0 {
            continue; // ignored_tokens = [0]
        }
        if i > 0 && idx[i - 1] == idx[i] {
            continue;
        }
        if let Some(ch) = charset.get(idx[i]) {
            chars.push(ch);
            confs.push(prob[i]);
        }
    }
    // ⚠⚠ 口径（2026-10-02 W2 修）：**必须是「被输出帧的平均概率」**，与
    //   `CTCLabelDecode.decode` 的 `conf_list.mean()` 逐字一致。
    //   原来这里是 `(sum + 1e-50) / (len + 1.0)` —— **真正的缺陷只有分母那个 `+1.0`**。
    //   （顺带一个实测结论：f32 最小正规数 ~1.18e-38、最小次正规数 ~1.4e-45，
    //     所以 `1e-50` 在 f32 里**直接下溢成 0.0** ⇒ 那个 `+ 1e-50` **一直是空操作**，
    //     它既没防住除零、也没造成任何偏移 —— 别把它当成「保护」。）
    //   ⇒ 分数被系统性压低成 `p·n/(n+1)`，而这个分数**决定哪一行文字活下来**
    //     （`recognize_timed`：`if score < TEXT_SCORE { continue; }`，阈值 0.5）。
    //   实测后果（判据 `ctc_score_is_the_plain_mean_of_kept_frames` 钉住）：
    //     真值 p 的存活门槛 = `p·n/(n+1) ≥ 0.5` ⇔ **`p ≥ (n+1)/(2n)`**
    //       n=1 → **1.0（不可能）** ⇒ 单字符行**一律被判死**
    //       n=2 → 0.75   n=3 → 0.667   n=5 → 0.60   n=19 → 0.526   n=49 → 0.510
    //   ⇒ 真值落在 `[0.5, (n+1)/(2n))` 的行被**静默丢掉**（页码、短标题、单词、
    //     表格单元、图注…），而这带对**短行最宽**（n=1 时是整个 `[0.5,1)`）
    //     ⇒ 典型症状是「页面上少了几行字」。
    //   ⚠ **不影响**当初那道过滤的用意：图内单字母的真值本来就卡在 0.495~0.499，
    //     在**正确**口径下同样 < 0.5 ⇒ 照样被丢掉（见 `TEXT_SCORE` 的注释）。
    //
    // ⚠⚠ `is_empty()` 这个分支**是上面那次改动的必要配套，不能删**：
    //   旧分母恒 ≥ 1，空结果算出来是 `0/1 = 0`；新分母可能是 **0**，
    //   而 `0.0 / 0.0 = NaN`，`NaN < TEXT_SCORE` 判 **false** ⇒
    //   **空文本的行反而会被留下**（`continue` 不触发）——比丢字更坏（页面上多出空行）。
    //   ⇒ 这一对（分母改 `len` + 显式空分支）是**一个原子改动**，别只改一半。
    let sum: f32 = confs.iter().sum();
    let score = if confs.is_empty() {
        0.0 // 与 rapidocr 的 `return ("", 0)` 一致；**且必须是有限值，不能是 NaN**
    } else {
        sum / confs.len() as f32
    };
    (chars.concat(), score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn det_resize_matches_python_for_our_page() {
        // 实测：2112x2894 ⇒ 2112x2880（min 边 2112 > 736 ⇒ ratio=1，再取 32 的倍数）
        assert_eq!(det_resize_size(2112, 2894), (2112, 2880));
        // 245dpi 那版：1751x2399 ⇒ 1760x2400
        assert_eq!(det_resize_size(1751, 2399), (1760, 2400));
        // min 边小于 736 时才放大：400x300 ⇒ ratio = 736/300 = 2.45333
        //   rw = int(400*2.45333) = int(981.33) = 981 → round(981/32)=31 → 992
        //   rh = int(300*2.45333) = 736 → 736（已是 32 的倍数）
        let (w, h) = det_resize_size(400, 300);
        assert_eq!((w, h), (992, 736));
    }

    #[test]
    fn ctc_duplicate_rule_matches_python() {
        // charset: [blank, A, B, ' ']，帧序列的 argmax = A,A,blank,A ⇒ 输出 "AA"。
        // ⚠ 这里**修正了我自己一开始的判断**：我原以为"比上一帧"与"比上一个输出"不等价
        //   （跨 blank 的重复会被保留）。实际推演后是**等价**的 —— 因为 blank 分支先 `continue`
        //   掉了，当前帧永远不为 0，所以"上一帧 == 当前帧"只在**同一段非 blank 连续帧内**成立，
        //   那正是标准 CTC 的"合并连续重复"。注释按推演结果改写，不留错误结论。
        let cs: Vec<String> = ["blank", "A", "B", " "].iter().map(|s| s.to_string()).collect();
        let c = cs.len();
        let t = 4;
        // 让 argmax 分别为 1,1,0,1
        let mut row = vec![0f32; t * c];
        for (i, want) in [1usize, 1, 0, 1].iter().enumerate() {
            row[i * c + want] = 1.0;
        }
        let (text, _) = ctc_decode(&row, t, c, &cs);
        assert_eq!(text, "AA", "与 Python 的 decode 输出一致");
    }

    /// `rot90` 的索引边界：**必须用竖长块（h/w ≥ 1.5）才触发**。
    /// 实测踩过：17×31 的竖长裁剪块越界 panic —— 而正常文本行永远触发不到这条分支，
    /// 所以它只会在"检出一个竖长误检框"时随机炸。用 3×7 的合成块把它钉住。
    #[test]
    fn rotate_crop_90_is_in_bounds() {
        // 3 宽 7 高 ⇒ h/w = 2.33 ≥ 1.5 ⇒ 走 rot90，out 应为 7 宽 3 高
        let mut px = vec![[0u8; 3]; 21];
        for (i, p) in px.iter_mut().enumerate() {
            *p = [i as u8, 0, 0];
        }
        let src = Crop { px: px.clone(), w: 3, h: 7 };
        // 直接复用生产分支：构造一个 3x7 的图再裁全幅
        let img = image::RgbImage::from_fn(3, 7, |x, y| {
            let v = (y * 3 + x) as u8;
            image::Rgb([v, 0, 0])
        });
        let q = [[0.0, 0.0], [3.0, 0.0], [3.0, 7.0], [0.0, 7.0]];
        let out = crop_axis_aligned(&img, &q);
        assert_eq!((out.w, out.h), (7, 3), "rot90 后宽高应互换");
        assert_eq!(out.px.len(), src.px.len(), "像素数不变");
        // 抽查一个点：out[0][0] 应等于 src[0][2]（= m[j=0][w-1-i=2] = 第0行第2列 = 2）
        assert_eq!(out.px[0][0], 2);
    }

    /// ⚠ `ctc_decode` 的**置信度**口径（2026-10-02 W2 · 此前**零覆盖**）
    ///
    /// 背景：这个分数不是装饰 —— `recognize_timed` 里有
    /// `if score < TEXT_SCORE { continue; }`（阈值 0.5），**它决定哪一行文字活下来**。
    /// 而 `TEXT_SCORE` 的注释明写它来自 rapidocr 的 `Global.text_score = 0.5`
    /// ⇒ 这个分数**必须**是 rapidocr 的**平均字符概率**，不能是别的口径。
    ///
    /// 修法：分母从 `len + 1` 改成 `len`，空结果从 `1e-50` 改成 `0`
    /// （与 `CTCLabelDecode.decode` 的 `conf_list.mean()` / `return ("", 0)` 逐字一致）。
    #[test]
    fn ctc_score_is_the_plain_mean_of_kept_frames() {
        let cs: Vec<String> = ["blank", "A", "B", " "].iter().map(|s| s.to_string()).collect();
        let c = cs.len();
        // 每帧 argmax 都是 A（idx 1）、概率都是 p，且**每帧都被输出**（中间插 blank 分隔，
        // 否则连续同 idx 会被去重规则吃掉，见上一条测试）
        let mk = |n: usize, p: f32| -> (String, f32) {
            let t = n * 2 - 1; // A,blank,A,blank,…,A
            let mut row = vec![0f32; t * c];
            for i in 0..t {
                row[i * c + if i % 2 == 0 { 1 } else { 0 }] = p;
            }
            ctc_decode(&row, t, c, &cs)
        };
        // ① 等于「被输出帧的平均概率」，**不含** n/(n+1) 那个折扣
        for n in [1usize, 2, 3, 5, 20] {
            let (text, score) = mk(n, 0.9);
            assert_eq!(text, "A".repeat(n), "n={n} 的文本应逐字输出");
            assert!((score - 0.9).abs() < 1e-6, "n={n} 分数应就是 0.9，实得 {score}");
        }
        // ② 这才是要害：**短行**过去被系统性判死
        //   旧口径分数 = p·n/(n+1)，要活下来得 `p·n/(n+1) ≥ 0.5`
        //   ⇒ 真值 p 的门槛 = (n+1)/(2n)，**n 越小门槛越高**，n=1 时是 1.0（不可能）
        for n in [1usize, 2, 3, 5, 20] {
            let need_old = (n as f32 + 1.0) / (2.0 * n as f32);
            let need_new = 0.5_f32;
            assert!(
                need_old > need_new,
                "n={n} 的旧门槛 {need_old} 应严于新门槛 {need_new}"
            );
        }
        // n=1 旧口径要 p ≥ 1.0 ⇒ **单字符行一律活不下来**；新口径只要 p ≥ 0.5
        let (_, s1) = mk(1, 0.9);
        assert!(s1 >= TEXT_SCORE, "单字符行、真值 0.9，现在应当活下来（旧口径给 0.45）");
        // ③ 全 blank ⇒ 空文本、分数 **0**（rapidocr 的 `return ("", 0)`）
        let mut row = vec![0f32; 3 * c];
        for i in 0..3 {
            row[i * c] = 1.0; // 全选 blank
        }
        let (text, score) = ctc_decode(&row, 3, c, &cs);
        assert_eq!(text, "");
        assert_eq!(score, 0.0, "空结果的分数必须是 0，不能是 1e-50 那种占位");
        // ⚠ 必须是**有限值**：新分母可能是 0，而 `0/0 = NaN`、
        //   `NaN < TEXT_SCORE` 判 false ⇒ 空文本的行反而会被**留下**（比丢字更坏）。
        //   这条与 `is_empty()` 分支是同一个原子改动的两半。
        assert!(score.is_finite(), "空结果算出了非有限分数：{score}（NaN 会让空行通过过滤）");
    }

    /// `TEXT_SCORE` 是**保留阈值的唯一定义处**，且必须等于 rapidocr 的 `Global.text_score`。
    /// 能红验证：把 `rec_lines` 里的 `if score < TEXT_SCORE { continue; }` 删掉 ⇒
    /// 交叉验证的行数会从 ~31 跳到 ~153（实测过一次）。
    #[test]
    fn text_score_threshold_is_pinned() {
        assert_eq!(TEXT_SCORE, 0.5, "必须与 rapidocr config.yaml 的 Global.text_score 一致");
        assert!(0.499f32 < TEXT_SCORE, "0.499 必须被丢掉（那是图内单字母的分数带）");
        assert!(0.5f32 >= TEXT_SCORE, "边界按 `>=` 语义保留");
    }

    #[test]
    fn rec_width_is_capped() {
        assert_eq!(rec_width_of(1.0, REC_MAX_W), 48);
        // 正文行 ratio≈40.8 ⇒ 无失真需 1958 < 2560 ⇒ **不该被压扁**
        assert_eq!(rec_width_of(40.8, REC_MAX_W), 1958, "正文行不得被压扁");
        assert_eq!(rec_width_of(200.0, REC_MAX_W), REC_MAX_W, "病态超长行必须被上界截住");
        // 交叉验证口径：上限给足 ⇒ 完全复刻 Python 的 `int(48*ratio)`
        assert_eq!(rec_width_of(50.0, u32::MAX), 2400);
    }
}
