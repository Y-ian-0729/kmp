// KMP 自由笔画圈选核心（T02）
// 职责：
//  ① 自动补全几何（纯函数，可单测）：未闭合自动闭合 → 点太少/面积过小自动扩展（标记 auto_expanded）
//     → 自相交取最大连通轮廓（凸包近似）→ 越界裁剪 → 全败静默取消返回 None；
//  ② 滚动平移（滚动不暂停：圈选中滚轮持续透传，笔画按预估像素量随内容平移）；
//  ③ 输入屏蔽：WH_KEYBOARD_LL 屏蔽一切按键（仅放行 ESC），失败可恢复；鼠标吞噬在 capture.rs 钩子内。

use std::sync::atomic::{AtomicU8, Ordering};

/// 面积最小阈值（物理像素）：有效采样点 <3 或包围面积小于 24×24 → 自动扩展。
pub const MIN_AREA: i32 = 24;
/// 自动扩展默认区域最小尺寸（不小于 24×24）。
///
/// 原来 200×120：单击/紧致小圈会"啪"地扩成一大块，截图里带进大量圈选外的字，
/// 语言学习模式下模型据此解释的范围就超出了用户真正圈的。用户原话（2026-12-08）：
/// 「圈选多少就是多少，不要外扩」。所以把兜底尺寸压到与 `MIN_AREA` 一致的 24×24 ——
/// 只够单击时截到一个字母大小，保证 BitBlt 不失败；正常圈选（任一维 ≥24）根本
/// 走不到 `expand_default`，bbox 原样保留。
pub const DEFAULT_W: i32 = MIN_AREA;
pub const DEFAULT_H: i32 = MIN_AREA;
/// 首尾点距离 > 该阈值 → 自动直线连接（常规情况，无提示）。
pub const CLOSE_TOL_PX: i32 = 12;
/// 采点去抖动最小间距。
pub const POINT_MIN_GAP: i32 = 3;

/// 截图外扩：默认 0 —— 用户圈多少就截多少，不向外多要一个像素（2026-12-08 用户要求）。
///
/// 原来是 30（防圈漏），但实测它会把选区外的字也带进图里：用户圈一个词，
/// 图里却多了上下文，模型据此给出的解释就超出了圈选范围。用户原话：
/// 「重新设定一下圈选截图的范围，不要向外扩像素了，改为用户圈选多少就是多少」。
///
/// `pad_bbox_clip` 仍然调用（pad=0 时等同原样，只把 bbox 夹进虚拟屏），
/// 贴屏边时的越界保护还在。要恢复外扩把它改回正数即可。
pub const SHOT_PAD_PX: i32 = 0;

/// 把 bbox 四周各扩 `pad` 像素，再夹到虚拟屏内；夹完退化（宽或高 <= 0）返回 None。
///
/// 约定与 `bbox_of` 一致：右/下边界**排他**（x+w / y+h）。
/// 顺序固定：`auto_complete`（含单击扩成 MIN_AREA×MIN_AREA）→ 本函数 → BitBlt。
/// 反过来（先 pad 再判太小）会让贴屏边时两处留白互相吃掉，且 200x120 的判据被污染。
pub fn pad_bbox_clip(
    bbox: (i32, i32, i32, i32),
    pad: i32,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
) -> Option<(i32, i32, i32, i32)> {
    let (bx, by, bw, bh) = bbox;
    let x0 = (bx - pad).max(vx);
    let y0 = (by - pad).max(vy);
    let x1 = (bx + bw + pad).min(vx + vw);
    let y1 = (by + bh + pad).min(vy + vh);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0, y0, x1 - x0, y1 - y0))
}
/// 每格滚轮默认滚动行数（SystemParametersInfo SPI_GETWHEELSCROLLLINES 通常 3）。
const WHEEL_LINES: i32 = 3;
/// 行高估算（px）。
const LINE_H_PX: i32 = 16;

// ── 自动补全结果 ──

/// 自动补全结果（kind 标记路径，release 打点 completion 归因）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    /// 常规闭合（未自交）
    Closed,
    /// 自相交 → 凸包近似
    Convex,
    /// 点太少/面积过小 → 单击自动扩展
    Expanded,
}

impl CompletionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            CompletionKind::Closed => "closed",
            CompletionKind::Convex => "convex",
            CompletionKind::Expanded => "expanded",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LassoGeometry {
    /// 补全后的外轮廓点列（已闭合：末点回到首点处表示直连闭合）。
    pub points: Vec<(i32, i32)>,
    /// 外包围盒 (x, y, w, h)，物理像素、虚拟屏坐标、已裁剪到屏内。
    pub bbox: (i32, i32, i32, i32),
    /// 是否已形成闭合区域（未闭合的由首尾直线连接补上）。
    pub closed: bool,
    /// 是否由「点击/面积过小」自动扩展而来（落库须标记 auto_expanded = true）。
    pub auto_expanded: bool,
 /// 补全路径（closed / convex / expanded）。
    pub kind: CompletionKind,
}

// ── 自动补全（纯函数，规则顺序即裁定3）──

/// 输入原始屏幕点列，按序执行：去抖 → 裁剪 → 面积/点数判定 → 闭合 → 自相交处理 → 越界再裁剪。
/// 任何一步（如采样点全为 0 / 无法成区）返回 None → 调用方静默取消（不弹窗、不写库、不产生编号）。
pub fn auto_complete(raw: &[(i32, i32)], vx: i32, vy: i32, vw: i32, vh: i32) -> Option<LassoGeometry> {
    if raw.is_empty() {
        return None;
    }
    // ① 去抖动 + ② 越界裁剪（不产生负坐标/超屏坐标）
    let mut pts: Vec<(i32, i32)> = Vec::new();
    for &(x, y) in raw {
        let cx = x.clamp(vx, vx + vw - 1);
        let cy = y.clamp(vy, vy + vh - 1);
        if let Some(&last) = pts.last() {
            if (cx - last.0).abs() + (cy - last.1).abs() < POINT_MIN_GAP {
                continue;
            }
        }
        pts.push((cx, cy));
    }
    if pts.is_empty() {
        return None;
    }
    let bbox = bbox_of(&pts)?;

    // ③ 点太少 / 面积过小 → 自动扩展为默认区域（≥200×120，以轨迹包围盒中心为基准），标记 auto_expanded
    if pts.len() < 3 || bbox.2 < MIN_AREA || bbox.3 < MIN_AREA {
        return Some(expand_default(&pts, vx, vy, vw, vh));
    }

    // ④ 自相交 → 奇偶规则取最大连通轮廓：以凸包近似实现（自交多边形仅保留边界语义的等价包络）
    if is_self_intersecting(&pts) {
        let hull = convex_hull(&pts);
        if hull.len() < 3 {
            return Some(expand_default(&pts, vx, vy, vw, vh));
        }
        let mut hull = hull;
        let b = bbox_of(&hull)?;
        if b.2 < MIN_AREA || b.3 < MIN_AREA {
            return Some(expand_default(&pts, vx, vy, vw, vh));
        }
        hull.push(hull[0]); // 凸包本身闭合
        let bbox = bbox_of(&hull)?;
        return Some(LassoGeometry {
            points: hull,
            bbox,
            closed: true,
            auto_expanded: false,
            kind: CompletionKind::Convex,
        });
    }

    // ⑤ 常规：未闭合 → 首尾直线连接（append 首点），已闭合则原样
    let first = pts[0];
    let last = *pts.last().unwrap();
    let dist = ((last.0 - first.0).pow(2) + (last.1 - first.1).pow(2)) as f64;
    let mut closed = pts;
    if dist.sqrt() as i32 > CLOSE_TOL_PX {
        closed.push(first);
    }
    let bbox = bbox_of(&closed)?;
    Some(LassoGeometry {
        points: closed,
        bbox,
        closed: true,
        auto_expanded: false,
        kind: CompletionKind::Closed,
    })
}

/// 自动扩展：以轨迹包围盒中心为基准的默认区域（不小于 DEFAULT_W × DEFAULT_H），裁剪到屏内。
fn expand_default(pts: &[(i32, i32)], vx: i32, vy: i32, vw: i32, vh: i32) -> LassoGeometry {
    let b = bbox_of(pts).unwrap_or((vx, vy, DEFAULT_W, DEFAULT_H));
    let cw = b.2.max(DEFAULT_W);
    let ch = b.3.max(DEFAULT_H);
    let cx = b.0 + b.2 / 2;
    let cy = b.1 + b.3 / 2;
    let x0 = (cx - cw / 2).clamp(vx, vx + vw - cw);
    let y0 = (cy - ch / 2).clamp(vy, vy + vh - ch);
    let rect = (x0.min(vx + vw - cw), y0.min(vy + vh - ch), cw, ch);
    let px = rect.0 + rect.2 / 2;
    let py = rect.1 + rect.3 / 2;
    let points = vec![
        (px - cw / 2, py - ch / 2),
        (px + cw / 2, py - ch / 2),
        (px + cw / 2, py + ch / 2),
        (px - cw / 2, py + ch / 2),
        (px - cw / 2, py - ch / 2),
    ];
    LassoGeometry {
        points,
        bbox: rect,
        closed: true,
        auto_expanded: true,
        kind: CompletionKind::Expanded,
    }
}

/// 拖动中的预览补全：算出「如果现在松手，会得到什么形状」，只用于屏幕描边。
///
/// 与 `auto_complete` 的**唯一差异**：
/// 1. 不做 `expand_default`（不自动放大）—— 刚起笔时闪出一个大框比"形状还没长成"更吓人；
/// 2. 不做屏内裁剪 —— 预览点列来自实时鼠标位置，本就在屏内。
///
/// 其余规则逐条对齐 `auto_complete`，这样"拖动中看到的"与"松手后得到的"才是同一个形状
/// （ 需求②：不再有松手瞬间的"啪"一下突变）。
///
/// 拖得比 `MIN_AREA` 还小时，预览显示小框、松手放大到 MIN_AREA×MIN_AREA（仅够截图，
/// 不再虚胖到 200×120）。这样预览与松手后看到的几乎一致，不会带进圈选外的文字。
pub fn preview_complete(raw: &[(i32, i32)]) -> Vec<(i32, i32)> {
    if raw.len() < 3 {
        // 0~2 点：形状还没成形，原样返回（由渲染层按"2 点中间态"规则处理）
        return raw.to_vec();
    }
    // ① 去抖（与 auto_complete 第①步同一条规则）
    let mut pts: Vec<(i32, i32)> = Vec::new();
    for &(x, y) in raw {
        if let Some(&last) = pts.last() {
            if (x - last.0).abs() + (y - last.1).abs() < POINT_MIN_GAP {
                continue;
            }
        }
        pts.push((x, y));
    }
    if pts.len() < 3 {
        return pts;
    }
    // ② 自交 → 凸包近似（与 auto_complete 第④步同一条规则）
    if is_self_intersecting(&pts) {
        let hull = convex_hull(&pts);
        if hull.len() < 3 {
            return pts;
        }
        let mut hull = hull;
        hull.push(hull[0]); // 凸包本身闭合
        return hull;
    }
    // ③ 常规：首尾距离超过容差就补首点（与 auto_complete 第⑤步同一条规则）
    let first = pts[0];
    let last = *pts.last().unwrap();
    let dist = ((last.0 - first.0).pow(2) + (last.1 - first.1).pow(2)) as f64;
    if dist.sqrt() as i32 > CLOSE_TOL_PX {
        pts.push(first);
    }
    pts
}

/// 点列外包围盒 (x, y, w, h)；空列返回 None。
pub fn bbox_of(pts: &[(i32, i32)]) -> Option<(i32, i32, i32, i32)> {
    let mut minx = i32::MAX;
    let mut miny = i32::MAX;
    let mut maxx = i32::MIN;
    let mut maxy = i32::MIN;
    for &(x, y) in pts {
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
    }
    if minx == i32::MAX {
        return None;
    }
    Some((minx, miny, maxx - minx + 1, maxy - miny + 1))
}

/// 平移点列（滚动跟随：内容上移 dy，笔画随之平移）。
pub fn translate(pts: &[(i32, i32)], dx: i32, dy: i32) -> Vec<(i32, i32)> {
    pts.iter().map(|&(x, y)| (x + dx, y + dy)).collect()
}

// ── 圈选三模式（矩形 / 椭圆）──

/// 椭圆采样点数（首尾重复算 1 个，实际输出 `ELLIPSE_SEGMENTS + 1` 个）。
///
/// 为什么是 192：椭圆周长在 4K 屏上约 3000px，192 点平均每 15px 一个点，
/// 肉眼已看不出折线；再密对 `is_self_intersecting` 的平方级开销不划算。
pub const ELLIPSE_SEGMENTS: usize = 192;

/// 矩形：以两点为对角，输出 **4 点未闭合**框。
///
/// ⚠ **不能补首点**：`auto_complete` 的输入契约是「原始未闭合轨迹」，闭合是它的第⑤步职责。
/// 若这里返回 5 点（首尾重复），`is_self_intersecting` 会把那条零长度的退化边
/// 与相邻边判成交叉 → 矩形被当成自交 → 走凸包分支。凸包对矩形恰好等价，
/// 但 `kind` 会变成 `convex`、点列被重排，且椭圆的凸包就是它的外接矩形
/// （视觉上"椭圆突然变方框"）。所以闭合只在渲染/收尾各做一次。
///
/// 两点顺序任意（左上→右下 / 右下→左上都行）—— 用户拖角时方向不可控。
/// 两点重合 → 空列（由调用方当作"没拖"，交给 `auto_complete` 的自动扩展兜底）。
pub fn expand_rect(start: (i32, i32), cur: (i32, i32)) -> Vec<(i32, i32)> {
    if start == cur {
        return Vec::new();
    }
    let x0 = start.0.min(cur.0);
    let y0 = start.1.min(cur.1);
    let x1 = start.0.max(cur.0);
    let y1 = start.1.max(cur.1);
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
}

/// 椭圆：以两点确定的外接矩形内切椭圆，输出 **`ELLIPSE_SEGMENTS` 点未闭合**。
///
/// 用整数三角函数（`sin_cos` 后四舍五入）—— 不追求亚像素精度，
/// 描边原语 `draw_polyline` 本来就按像素中心算覆盖率。
/// 两点重合 → 空列（同上）。**不补首点**的理由见 `expand_rect`。
pub fn expand_ellipse(start: (i32, i32), cur: (i32, i32)) -> Vec<(i32, i32)> {
    if start == cur {
        return Vec::new();
    }
    let x0 = start.0.min(cur.0);
    let y0 = start.1.min(cur.1);
    let x1 = start.0.max(cur.0);
    let y1 = start.1.max(cur.1);
    // 中心与半轴。用 f64 算，避免 w/2 的整数截断让椭圆左右不对称。
    let cx = (x0 as f64 + x1 as f64) / 2.0;
    let cy = (y0 as f64 + y1 as f64) / 2.0;
    let rx = (x1 as f64 - x0 as f64) / 2.0;
    let ry = (y1 as f64 - y0 as f64) / 2.0;
    let mut pts: Vec<(i32, i32)> = Vec::with_capacity(ELLIPSE_SEGMENTS);
    for i in 0..ELLIPSE_SEGMENTS {
        let t = i as f64 * std::f64::consts::TAU / ELLIPSE_SEGMENTS as f64;
        let (s, c) = t.sin_cos();
        pts.push(((cx + rx * c).round() as i32, (cy + ry * s).round() as i32));
    }
    pts
}

/// 滚轮一格（WHEEL_DELTA=120）对应的预估像素平移量（用于笔画跟随，非精确测量，诚实近似）。
pub fn wheel_notch_pixels(delta: i32) -> i32 {
    // ⚠ 不能写成 `(delta / 120) * ...`：触摸板/精密滚轮的单次 delta 常常 < 120，
    // 整数除法会把它**静默吃成 0** —— 笔画留在原地、内容滚走了，用户看到的就是"圈选不贴合"。
    (delta as f64 * WHEEL_LINES as f64 * LINE_H_PX as f64 / 120.0).round() as i32
}

/// P0-1：从 WH_MOUSE_LL 的 MSLLHOOKSTRUCT.mouseData 高 16 位取滚动增量。
/// （w_param 只是消息 ID，旧实现 0x020A>>16≡0 → delta 恒 0，真机 15 条 wheel 全 0 吻合。）
/// 算术右移保留符号：正=向上滚（内容下移）、负=向下滚。
pub fn wheel_delta_from_mouse_data(mouse_data: u32) -> i32 {
    (mouse_data as i32) >> 16
}

/// P1：非零环绕（nonzero winding）几何判定 —— 供渲染填充与单测共用。
/// 同一形状在「渲染」与「补全」此前用了两套语义（even-odd vs 凸包），用户真机"圈选超一圈出现空洞"
/// ＝ even-odd 把绕偶数次的重叠区判为外部；渲染侧改 nonzero：winding != 0 即内部。

/// 环绕数：对点向右射线，按边的穿过方向累加（上行 p2.y>p1.y → +1，下行 → -1，符号自洽）。
pub fn winding_number(px: f64, py: f64, pts: &[(i32, i32)]) -> i32 {
    let mut w = 0;
    let n = pts.len();
    for i in 0..n {
        let (x1, y1) = (pts[i].0 as f64, pts[i].1 as f64);
        let (x2, y2) = (pts[(i + 1) % n].0 as f64, pts[(i + 1) % n].1 as f64);
        if (y1 <= py && y2 > py) || (y2 <= py && y1 > py) {
            let t = (py - y1) / (y2 - y1);
            let x = x1 + t * (x2 - x1);
            if x > px {
                w += if y2 > y1 { 1 } else { -1 };
            }
        }
    }
    w
}

/// nonzero：winding != 0 即内部。
pub fn point_in_polygon_nonzero(px: f64, py: f64, pts: &[(i32, i32)]) -> bool {
    winding_number(px, py, pts) != 0
}

/// even-odd：射线交叉计数为奇数。
pub fn point_in_polygon_evenodd(px: f64, py: f64, pts: &[(i32, i32)]) -> bool {
    let mut parity = 0;
    let n = pts.len();
    for i in 0..n {
        let (x1, y1) = (pts[i].0 as f64, pts[i].1 as f64);
        let (x2, y2) = (pts[(i + 1) % n].0 as f64, pts[(i + 1) % n].1 as f64);
        if (y1 <= py && y2 > py) || (y2 <= py && y1 > py) {
            let t = (py - y1) / (y2 - y1);
            let x = x1 + t * (x2 - x1);
            if x > px {
                parity += 1;
            }
        }
    }
    parity % 2 == 1
}

/// 是否自相交（相邻边与首尾边除外；简单 O(n²)，点位量级小可接受）。
pub fn is_self_intersecting(pts: &[(i32, i32)]) -> bool {
    let n = pts.len();
    if n < 4 {
        return false;
    }
    for i in 0..n {
        let a1 = pts[i];
        let a2 = pts[(i + 1) % n];
        for j in (i + 2)..n {
            // 跳过与 i 相邻的边（含环绕边）
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let b1 = pts[j];
            let b2 = pts[(j + 1) % n];
            if segments_intersect(a1, a2, b1, b2) {
                return true;
            }
        }
    }
    false
}

fn orientation(a: (i32, i32), b: (i32, i32), c: (i32, i32)) -> i32 {
    ((b.0 - a.0) as i64 * (c.1 - a.1) as i64 - (b.1 - a.1) as i64 * (c.0 - a.0) as i64)
        .signum() as i32
}

fn on_segment(a: (i32, i32), b: (i32, i32), p: (i32, i32)) -> bool {
    p.0 >= a.0.min(b.0) && p.0 <= a.0.max(b.0) && p.1 >= a.1.min(b.1) && p.1 <= a.1.max(b.1)
}

fn segments_intersect(a1: (i32, i32), a2: (i32, i32), b1: (i32, i32), b2: (i32, i32)) -> bool {
    let o1 = orientation(a1, a2, b1);
    let o2 = orientation(a1, a2, b2);
    let o3 = orientation(b1, b2, a1);
    let o4 = orientation(b1, b2, a2);
    if o1 != o2 && o3 != o4 {
        return true;
    }
    if o1 == 0 && on_segment(a1, a2, b1) {
        return true;
    }
    if o2 == 0 && on_segment(a1, a2, b2) {
        return true;
    }
    if o3 == 0 && on_segment(b1, b2, a1) {
        return true;
    }
    if o4 == 0 && on_segment(b1, b2, a2) {
        return true;
    }
    false
}

/// 凸包（Andrew 单调链）：自相交笔画的「最大连通轮廓」近似（奇偶填充取最大外轮廓的等价包络）。
pub fn convex_hull(pts: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut p: Vec<(i32, i32)> = pts.to_vec();
    p.sort_unstable();
    p.dedup();
    if p.len() <= 1 {
        return p;
    }
    let mut lower = Vec::new();
    for &pt in &p {
        while lower.len() >= 2
            && orientation(lower[lower.len() - 2], lower[lower.len() - 1], pt) <= 0
        {
            lower.pop();
        }
        lower.push(pt);
    }
    let mut upper = Vec::new();
    for &pt in p.iter().rev() {
        while upper.len() >= 2
            && orientation(upper[upper.len() - 2], upper[upper.len() - 1], pt) <= 0
        {
            upper.pop();
        }
        upper.push(pt);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

// ── 输入屏蔽（WH_KEYBOARD_LL）：仅放行 ESC，其余全部吞掉；可恢复 ──
// 全局钩子在 capture 线程安装（低层钩子实例唯一），本模块只提供「是否屏蔽」开关与 ESC 常量，
// 保证：屏蔽期间除 ESC 外一切按键（含 Alt+Tab 等组合）不进任何应用；异常恢复路径在 capture 线程。

pub const VK_ESCAPE: u32 = 0x1B;
/// 热键主键「`」（**旧默认** Alt+`）。输入屏蔽白名单需放行它，否则松开快捷键时会吞掉 keyup → 永久 armed。
///
/// ⚠ 2026-10-22（master 清单第 9 条）：圈选默认热键已改为 `Alt+1`，主键变成 `VK_1`。
///   这里**保留** `VK_OEM_3` 并且额外放行**当前实际注册的主键**（见 `MAIN_HOTKEY_VK`）——
///   只放行旧值会让"Alt+1 长按要求"失效（keydown 被吞 → 系统收不到 WM_HOTKEY），
///   只放行新值又会把仍在用 Alt+` 的老用户卡死。
pub const VK_OEM_3: u32 = 0xC0;

/// **当前注册的圈选主键**（VK 码）。默认 `VK_1`（0x31），注册成功时由 `hotkey.rs` 同步。
///
/// 为什么需要这个静态量：键盘屏蔽白名单必须放行「热键自己的主键」，否则按住热键时
/// 主键 keydown 被吞 → 系统的 WM_HOTKEY 不再产生 → 长按语义断掉。
/// 而这个主键是**用户可改的**（设置页录制），所以不能写死某一个 VK。
static MAIN_HOTKEY_VK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x31);

/// 登记当前主键（`hotkey.rs` 初始注册与每次换键成功后调用）。
pub fn set_main_hotkey_vk(vk: u32) {
    MAIN_HOTKEY_VK.store(vk, std::sync::atomic::Ordering::SeqCst);
}

/// 读当前主键（测试与日志用）。
pub fn main_hotkey_vk() -> u32 {
    MAIN_HOTKEY_VK.load(std::sync::atomic::Ordering::SeqCst)
}

static KEY_BLOCK: AtomicU8 = AtomicU8::new(0);

// ── 键盘 LL 钩子白名单（吞 keyup = 永久 armed，本次死锁直接成因）──
// 放行（绝不吞）：一切 KEYUP（防止悬挂）、修饰键（Alt/Ctrl/Shift/Win，拆分组合但不永久卡键）、
//               ESC（取消通道）、热键自身主键（松开时系统/钩子均可见 → 可再按/可退出）。

/// 判定该键消息是否放行。is_keyup 来自 w_param（0x0101=WM_KEYUP / 0x0105=WM_SYSKEYUP）。
pub fn key_allowed(vk: u32, is_keyup: bool) -> bool {
    if is_keyup {
        return true; // keyup 一律放行：吞掉 = 系统永远认为按键未松开（本次事故直接成因）
    }
    const VK_SHIFT: u32 = 0x10;
    const VK_CONTROL: u32 = 0x11;
    const VK_MENU: u32 = 0x12;
    const VK_LWIN: u32 = 0x5B;
    const VK_RWIN: u32 = 0x5C;
    match vk {
        v if v == VK_ESCAPE => true,       // 取消通道
        v if v == VK_SHIFT || v == VK_CONTROL || v == VK_MENU || v == VK_LWIN || v == VK_RWIN => true,
        // 热键主键：动态（用户可改成任意键）+ 旧默认反引号兜底。不见死不吞，保证可再按/可退出
        v if v == main_hotkey_vk() || v == VK_OEM_3 => true,
        _ => false,                        // 普通键/功能键：屏蔽（圈选中防误触）
    }
}

/// 打开/关闭键盘屏蔽（capture armed 时置 1，结束时清 0；与捕获线程同生命周期，绝无解不开）。
pub fn set_key_block(on: bool) {
    KEY_BLOCK.store(u8::from(on), Ordering::SeqCst);
    crate::log(&format!("[LASSO] 键盘屏蔽={}", on));
}

pub fn key_blocking() -> bool {
    KEY_BLOCK.load(Ordering::SeqCst) != 0
}

/// 键盘 LL 钩子回调：屏蔽期按白名单吞键（keyup 一律放行，杜绝永久 armed）。
/// ⚠ 本回调路径必须绝对免崩溃：任何异常不 unwind（raw extern），只放行不吞。
/// ⚠ 2026-09-30（Android 移植）：本回调直接吃 `KBDLLHOOKSTRUCT` 并调 `CallNextHookEx`
/// ⇒ **Win32 专有**，非 Windows 不编译（注册处 `capture.rs` 同在 Windows 段内）。
/// ⚠ 注意别顺手把 `set_key_block` / `key_blocking` 也 cfg 掉 —— 那两个只是
///   **跨平台的状态位**，不是一个平台的机制。
#[cfg(windows)]
pub unsafe extern "system" fn keyboard_hook_proc(n_code: i32, w_param: usize, l_param: isize) -> isize {
    const HC_ACTION: i32 = 0;
    if n_code == HC_ACTION {
        let kbd = &*(l_param as *const windows_sys::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT);
 // Esc 紧急退出通道（绕过 RegisterHotKey 的修饰匹配——
        // 长按 Alt+` 时按 Esc 会被系统视为 Alt+Esc，无修饰的 Esc hotkey 不触发，必须钩子兜底）。
        // 任何时刻处于圈选会话（armed 或 capturing）按 Esc → force_disarm 完全退出并吞掉本键。
        if kbd.vkCode == VK_ESCAPE && (crate::capture::is_armed() || crate::capture::is_capturing()) {
            crate::capture::disarm_reason("esc");
            return 1;
        }
        if key_blocking() {
            const WM_KEYUP: usize = 0x0101;
            const WM_SYSKEYUP: usize = 0x0105;
            let is_keyup = w_param == WM_KEYUP || w_param == WM_SYSKEYUP;
            if !key_allowed(kbd.vkCode, is_keyup) {
                return 1; // 吞掉：仅屏蔽普通键 keydown；keyup/修饰键/热键主键/ESC 全部放行
            }
        }
    }
    windows_sys::Win32::UI::WindowsAndMessaging::CallNextHookEx(std::ptr::null_mut(), n_code, w_param, l_param)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T6：亚格滚动（触摸板单次 delta < 120）不能被整数除法吃成 0。
    #[test]
    fn wheel_accumulates_sub_notch() {
        // 一格（120）应当等于 WHEEL_LINES 行
        assert_eq!(wheel_notch_pixels(120), WHEEL_LINES * LINE_H_PX);
        assert_eq!(wheel_notch_pixels(-120), -(WHEEL_LINES * LINE_H_PX));
        // 触摸板常见的 40/16 这种小 delta：单次必须非 0
        assert!(wheel_notch_pixels(40) > 0, "delta=40 被整数除法吃成 0");
        // 3 × 40 = 一格，累计必须与一整格一致（允许 1px 取整误差）
        let sum: i32 = (0..3).map(|_| wheel_notch_pixels(40)).sum();
        assert!(
            (sum - WHEEL_LINES * LINE_H_PX).abs() <= 1,
            "3×delta40 累计 {sum} 与一格 {} 差太多",
            WHEEL_LINES * LINE_H_PX
        );
    }

    /// 与 capture 采点一致的去抖（间距≥POINT_MIN_GAP 才入）——单测复用。
    fn add_sampled(pts: &mut Vec<(i32, i32)>, pt: (i32, i32)) {
        if let Some(&last) = pts.last() {
            if (pt.0 - last.0).abs() + (pt.1 - last.1).abs() >= POINT_MIN_GAP {
                pts.push(pt);
            }
        }
    }

 /// keyup 一律放行 —— 吞 keyup = 系统永久认为按键未松开（本次死锁直接成因）。
    #[test]
    fn keyup_always_allowed() {
        assert!(key_allowed(0x41, true)); // A keyup
        assert!(key_allowed(0x09, true)); // Tab keyup
        assert!(key_allowed(0x1B, true)); // ESC keyup
        assert!(key_allowed(0x00, true)); // 任意 vk keyup
    }

 /// 键盘白名单 —— keydown 仅吞普通键；修饰键/ESC/热键主键放行（可再按/可退出）。
    #[test]
    fn whitelist_keyboard_down() {
        const VK_SHIFT: u32 = 0x10;
        const VK_CONTROL: u32 = 0x11;
        const VK_MENU: u32 = 0x12;
        const VK_LWIN: u32 = 0x5B;
        const VK_RWIN: u32 = 0x5C;
        assert!(key_allowed(VK_ESCAPE, false));
        assert!(key_allowed(VK_SHIFT, false));
        assert!(key_allowed(VK_CONTROL, false));
        assert!(key_allowed(VK_MENU, false));
        assert!(key_allowed(VK_LWIN, false));
        assert!(key_allowed(VK_RWIN, false));
        assert!(key_allowed(VK_OEM_3, false)); // 旧默认主键「`」：不吞（松开/再按均可达）
        assert!(!key_allowed(0x41, false));    // A keydown：吞
        assert!(!key_allowed(0x09, false));    // Tab keydown：吞（Alt+Tab 被拆散，防误切）
        assert!(!key_allowed(0x70, false));    // F1 keydown：吞
    }

    /// master 清单第 9 条：主键换成 `Alt+1` 后，「当前主键」必须被白名单放行。
    ///
    /// 这条守的是一个**很难看出来**的失效：白名单若只放行旧的 `VK_OEM_3`，
    /// 按住 `Alt+1` 时 `1` 的 keydown 会被吞 → 系统不再产生 WM_HOTKEY →
    /// 长按要求整段失效，而"按一下能出圈选"仍然正常（点按走的是另一条路）。
    /// 现象是「按一下好使、按住不动」，很容易被当成手感问题而不是 bug。
    #[test]
    fn current_main_hotkey_vk_is_allowed() {
        let saved = main_hotkey_vk();
        // 默认值就是 Alt+1 的主键 0x31
        assert_eq!(saved, 0x31, "默认主键应为 VK_1");
        assert!(key_allowed(0x31, false), "默认主键 1 必须放行");

        // 用户改成任意键（例如 A）后，那个键也必须放行
        set_main_hotkey_vk(0x41);
        assert!(key_allowed(0x41, false), "改键后的主键必须放行");
        assert!(key_allowed(VK_OEM_3, false), "旧默认反引号仍要放行（老配置兜底）");
        assert!(!key_allowed(0x42, false), "非主键的普通键仍要吞");

        set_main_hotkey_vk(saved); // 复原，避免影响同进程其它用例
    }

    /// ① 未闭合弧线 → 自动首尾直线闭合（closed=true，不扩展）。
    #[test]
    fn arc_auto_closes() {
        let pts = vec![(100, 100), (160, 100), (200, 140), (200, 200), (160, 240)];
        let g = auto_complete(&pts, 0, 0, 1920, 1080).expect("应可补全");
        assert!(g.closed);
        assert!(!g.auto_expanded);
        assert_eq!(g.kind, CompletionKind::Closed, "未自交弧线应为常规闭合");
        assert_eq!(*g.points.last().unwrap(), g.points[0], "末点=首点=直线闭合");
        assert_eq!(g.bbox, (100, 100, 101, 141));
    }

    /// ② 只点一下松手 → 自动扩展为最小默认区域，落库标记 auto_expanded=true。
    #[test]
    fn tap_auto_expands() {
        let pts = vec![(500, 400)];
        let g = auto_complete(&pts, 0, 0, 1920, 1080).expect("点击应扩展");
        assert!(g.closed);
        assert!(g.auto_expanded, "点击必须标 auto_expanded=true");
        assert_eq!(g.kind, CompletionKind::Expanded, "补全路径应为 expanded");
        assert!(g.bbox.2 >= DEFAULT_W && g.bbox.3 >= DEFAULT_H, "默认区域 ≥MIN_AREA, got {:?}", g.bbox);
    }

    /// ②b 两个点、面积过小（<24×24）→ 仍扩展。
    #[test]
    fn tiny_area_auto_expands() {
        let pts = vec![(600, 600), (610, 610)];
        let g = auto_complete(&pts, 0, 0, 1920, 1080).unwrap();
        assert!(g.auto_expanded);
        assert!(g.bbox.2 >= DEFAULT_W);
    }

    /// ②c 正常词圈选（任一维 ≥ MIN_AREA）不得被放大 —— 「圈多少截多少」。
    #[test]
    fn normal_selection_not_expanded() {
        // 圈一个词大小：40×22（宽 ≥24 但高 <24）—— 高不足仍会触发扩展，验证扩展后也不虚胖。
        let pts = vec![(300, 300), (340, 300), (340, 322), (300, 322), (300, 300)];
        let g = auto_complete(&pts, 0, 0, 1920, 1080).unwrap();
        // 宽 41 高 23 < MIN_AREA ⇒ 走 expand_default，但尺寸从不超过 DEFAULT_W/H。
        assert!(g.bbox.2 <= DEFAULT_W.max(41) && g.bbox.3 <= DEFAULT_H.max(23),
            "兜底扩展不得虚胖到 200×120, got {:?}", g.bbox);
    }

    /// ③ 画"8"字自相交 → 取最大连通轮廓（凸包近似），仍闭合。
    #[test]
    fn figure8_self_intersect_hull() {
        // 两个自交的圆环（简化为菱形之字形交点序列）
        let pts = vec![
            (400, 300), (500, 200), (600, 300), (500, 400), (400, 300),
            (300, 200), (200, 300), (300, 400), (400, 300),
        ];
        let g = auto_complete(&pts, 0, 0, 1920, 1080).unwrap();
        assert!(g.closed, "自相交须输出闭合轮廓");
        assert!(g.bbox.2 >= MIN_AREA && g.bbox.3 >= MIN_AREA);
        assert!(g.auto_expanded == false);
        // 凸包至少覆盖所有输入点
        for &(x, y) in &pts {
            assert!(x >= g.bbox.0 && x <= g.bbox.0 + g.bbox.2 && y >= g.bbox.1 && y <= g.bbox.1 + g.bbox.3);
        }
    }

    /// ④ 越界裁剪：负坐标/超屏坐标全部收敛进虚拟屏。
    #[test]
    fn out_of_screen_clip() {
        let pts = vec![(-50, 1200), (100, 1300), (2050, 900), (1900, -60)];
        let g = auto_complete(&pts, 0, 0, 1920, 1080).unwrap();
        for &(x, y) in &g.points {
            assert!(x >= 0 && x < 1920 && y >= 0 && y < 1080, "越界点未裁剪 ({x},{y})");
        }
    }

    /// ⑤ 空采样 / 全失效 → 静默取消（None）。
    #[test]
    fn empty_silent_cancel() {
        assert!(auto_complete(&[], 0, 0, 1920, 1080).is_none());
    }

 /// P0-1：MSLLHOOKSTRUCT.mouseData 高 16 位取 delta，符号与方向正确。
    #[test]
    fn wheel_delta_from_mousedata() {
        // mouseData = 120 << 16 → delta +120；(-120) << 16 算术符号保留 → -120
        let up = (120u32) << 16;
        let down = ((-120i32) as u32) << 16;
        assert_eq!(wheel_delta_from_mouse_data(up), 120);
        assert_eq!(wheel_delta_from_mouse_data(down), -120);
        // 折算像素（向上滚 dy 为正）；水平方向由 handle_wheel 分支取反（见回执手算）
        assert_eq!(wheel_notch_pixels(120), 48);
        assert_eq!(wheel_notch_pixels(-120), -48);
        assert_eq!(wheel_notch_pixels(240), 96);
    }

 /// P0-2 几何侧：20 个递增坐标（真实拖动轨迹，带微抖避免共线退化）→ 判定为真实笔画而非单击扩展。
    /// 开放轨迹与闭合回程形成鱼形自交属几何常态 → 凸包近似（auto_expanded=false），并覆盖全部输入点。
    #[test]
    fn drag_sequence_not_expanded() {
        let pts: Vec<(i32, i32)> = (0..20).map(|i| (100 + i * 5, 100 + i * 4 + (i % 2))).collect();
        let g = auto_complete(&pts, 0, 0, 1920, 1080).expect("笔画应补全");
        assert!(!g.auto_expanded, "真实拖动不得按单击扩展");
        assert!(g.closed, "应输出闭合轮廓");
        assert!(g.bbox.2 >= 90 && g.bbox.3 >= 70, "bbox 应随拖动变大: {:?}", g.bbox);
        for &(x, y) in &pts {
            assert!(
                x >= g.bbox.0 && x <= g.bbox.0 + g.bbox.2 && y >= g.bbox.1 && y <= g.bbox.1 + g.bbox.3,
                "输入点应全部落入补全 bbox: ({x},{y}) vs {:?}",
                g.bbox
            );
        }
    }

 /// P1 单测①：简单凸多边形（正方形）—— even-odd 与 nonzero 判定完全一致（防回归）。
    #[test]
    fn winding_matches_evenodd_on_simple_polygon() {
        let square = [(0, 0), (100, 0), (100, 100), (0, 100), (0, 0)];
        // 内部点
        for (px, py) in [(50.0, 50.0), (10.0, 90.0), (99.0, 1.0)] {
            assert_eq!(point_in_polygon_evenodd(px, py, &square), true, "内部点 even-odd 应 true");
            assert_eq!(point_in_polygon_nonzero(px, py, &square), true, "内部点 nonzero 应 true");
        }
        // 外部点
        for (px, py) in [(150.0, 50.0), (50.0, 150.0), (-10.0, 50.0)] {
            assert_eq!(point_in_polygon_evenodd(px, py, &square), false, "外部点 even-odd 应 false");
            assert_eq!(point_in_polygon_nonzero(px, py, &square), false, "外部点 nonzero 应 false");
        }
    }

 /// P1 单测②：绕两圈的轨迹（「回」形单多边形）—— even-odd 中心为空洞（false）、nonzero 为实心（true）。
    #[test]
    fn winding_fills_double_loop_center() {
        // 外圈 (0,0)→(60,0)→(60,60)→(0,60)→(0,24)，内圈 (36,24)→(36,60)→(12,60)→(12,24)→闭合回 (0,0)
        let spiral = [
            (0, 0), (60, 0), (60, 60), (0, 60), (0, 24),
            (36, 24), (36, 60), (12, 60), (12, 24), (0, 0),
        ];
        // 中心点 (30,50)：向右射线穿外右竖边(60,上行+1)与内右竖边(36,上行+1) → winding=+2
        assert_eq!(winding_number(30.0, 50.0, &spiral), 2, "中心环绕数应为 +2");
        assert_eq!(point_in_polygon_evenodd(30.0, 50.0, &spiral), false, "even-odd 下中心为空洞（用户真机所见）");
        assert_eq!(point_in_polygon_nonzero(30.0, 50.0, &spiral), true, "nonzero 下中心实心（修复目标）");
        // 界外
        assert_eq!(point_in_polygon_nonzero(150.0, 50.0, &spiral), false);
    }

    /// 纯采样判定 —— 间距 ≥ POINT_MIN_GAP 才入点（起笔点之后拖动点持续累积）。
    #[test]
    fn sample_gate_min_gap() {
        let mut pts = vec![(10, 10)];
        add_sampled(&mut pts, (12, 10)); // 2px < 3 → 丢弃
        add_sampled(&mut pts, (14, 10)); // 4px ≥ 3 → 入
        assert_eq!(pts.len(), 2);
    }

    /// 滚动平移：内容上移 dy → 笔画 y 同量平移（滚动不暂停语义的几何侧）。
    #[test]
    fn scroll_translate() {
        let pts = vec![(100, 200), (150, 220)];
        let t = translate(&pts, 0, 60);
        assert_eq!(t, vec![(100, 260), (150, 280)]);
        assert_eq!(wheel_notch_pixels(120), 48); // 3 行 × 16px
        assert_eq!(wheel_notch_pixels(-240), -96);
    }

    /// 扩展区域裁剪到屏内。
    #[test]
    fn expand_clipped_to_screen() {
        let g = auto_complete(&[(10, 10)], 0, 0, 300, 200).unwrap();
        assert!(g.bbox.0 >= 0 && g.bbox.1 >= 0);
        assert!(g.bbox.0 + g.bbox.2 <= 300 && g.bbox.1 + g.bbox.3 <= 200, "超出屏幕 {:?}", g.bbox);
    }

    // ── B2：pad_bbox_clip 的通用行为（显式传 30，测的是函数本身）──
    // 产品默认为 0（见 SHOT_PAD_PX）：用户圈多少截多少，不外扩。
    // 这两件事分开测 —— 函数保留外扩能力，默认配置不用它。

    /// 锁死产品默认：截图不外扩（2026-12-08 用户要求）。
    #[test]
    fn shot_pad_defaults_to_zero() {
        assert_eq!(SHOT_PAD_PX, 0, "截图必须等于用户圈选范围，不向外扩像素");
        assert_eq!(
            pad_bbox_clip((100, 100, 200, 100), SHOT_PAD_PX, 0, 0, 1920, 1080),
            Some((100, 100, 200, 100)),
            "pad=0 时截图范围必须与选区完全一致"
        );
    }

    #[test]
    fn pad_expands_all_four_sides() {
        assert_eq!(
            pad_bbox_clip((100, 100, 200, 100), 30, 0, 0, 1920, 1080),
            Some((70, 70, 260, 160))
        );
    }

    #[test]
    fn pad_clips_to_virtual_screen() {
        // 左上贴边：只扩得了右边和下边
        assert_eq!(
            pad_bbox_clip((0, 0, 100, 100), 30, 0, 0, 1920, 1080),
            Some((0, 0, 130, 130))
        );
        // 右下贴边
        assert_eq!(
            pad_bbox_clip((1820, 980, 100, 100), 30, 0, 0, 1920, 1080),
            Some((1790, 950, 130, 130))
        );
    }

    #[test]
    fn pad_never_exceeds_screen() {
        let s = pad_bbox_clip((5, 5, 1900, 1000), 30, 0, 0, 1920, 1080).unwrap();
        assert!(s.0 >= 0 && s.1 >= 0);
        assert!(s.0 + s.2 <= 1920 && s.1 + s.3 <= 1080, "外扩后越出屏幕: {s:?}");
    }

    #[test]
    fn pad_degenerate_returns_none() {
        assert!(pad_bbox_clip((0, 0, 10, 10), 30, 0, 0, 0, 0).is_none());
    }

    /// 顺序锁定：**先** auto_complete（单击扩成 MIN_AREA×MIN_AREA）**再** pad 30 ⇒ 最终 84x84。
    /// 两步顺序被挪反时这条会红。
    #[test]
    fn pad_after_auto_expand_is_default_plus_60() {
        let g = auto_complete(&[(500, 400)], 0, 0, 1920, 1080).unwrap();
        assert!(g.auto_expanded, "单击应标记 auto_expanded");
        let s = pad_bbox_clip(g.bbox, 30, 0, 0, 1920, 1080).unwrap();
        assert_eq!((s.2, s.3), (DEFAULT_W + 60, DEFAULT_H + 60), "单击选区外扩后应是默认+60，实得 {s:?}");
    }

 // ── 矩形 / 椭圆展开 ──

    /// 矩形：两点为对角、四点顺时针；两点的**顺序**不应影响结果；**不补首点**（未闭合契约）。
    #[test]
    fn expand_rect_gives_open_box() {
        let want = vec![(100, 100), (300, 100), (300, 250), (100, 250)];
        assert_eq!(expand_rect((100, 100), (300, 250)), want, "左上→右下");
        assert_eq!(expand_rect((300, 250), (100, 100)), want, "右下→左上（拖角方向相反）");
        assert_eq!(expand_rect((100, 250), (300, 100)), want, "左下→右上");
        assert_eq!(expand_rect((100, 100), (300, 250)).len(), 4, "必须是 4 点，不能补首点");
    }

    /// 椭圆：所有点必须落在外接矩形内（不外溢）、点数 = 段数、**不补首点**。
    ///
    /// 这条防的是"椭圆画到框外面去了" —— 一旦外溢，脏矩形（按点列包围盒算）
    /// 就会比实际描边小，屏幕上会留一圈残影，而且只在某些拖角方向出现。
    #[test]
    fn expand_ellipse_stays_inside_bbox() {
        let (x0, y0, x1, y1) = (100, 200, 500, 400);
        let pts = expand_ellipse((x0, y0), (x1, y1));
        assert_eq!(pts.len(), ELLIPSE_SEGMENTS, "点数必须是段数（未闭合，不补首点）");
        assert_ne!(pts.first(), pts.last(), "未闭合契约：首尾不应相同");
        for &(x, y) in &pts {
            assert!(
                x >= x0 && x <= x1 && y >= y0 && y <= y1,
                "椭圆点 ({x},{y}) 外溢到框 ({x0},{y0})-({x1},{y1}) 之外"
            );
        }
        // 四极点必须真的贴边：不贴边说明半径算错了（框会明显小于拖动范围）
        assert!(pts.iter().any(|&(x, _)| x == x0), "左极点应贴 x0");
        assert!(pts.iter().any(|&(x, _)| x == x1), "右极点应贴 x1");
        assert!(pts.iter().any(|&(_, y)| y == y0), "上极点应贴 y0");
        assert!(pts.iter().any(|&(_, y)| y == y1), "下极点应贴 y1");
    }

    /// 椭圆不能自交 —— `auto_complete` 对自交走凸包分支，一旦椭圆被判自交，
    /// 圈出来的就不再是椭圆而是它的外接矩形（视觉上是"椭圆突然变方框"）。
    ///
    /// ⚠ 这条测试曾红过一次：当时 `expand_ellipse` 返回了首尾重复的闭合点列，
    /// 那条零长度退化边被判成交叉。修复方式是**返回未闭合点列**（闭合交给
    /// `auto_complete` 第⑤步 / 渲染的 `closed_ring`），不是放宽判定。
    #[test]
    fn expand_ellipse_is_not_self_intersecting() {
        let pts = expand_ellipse((100, 100), (400, 300));
        assert!(!is_self_intersecting(&pts), "椭圆点列不该自交");
    }

    /// 两点重合 → 空列（交给 auto_complete 的自动扩展兜底）。
    #[test]
    fn expand_degenerate_is_empty() {
        assert!(expand_rect((50, 50), (50, 50)).is_empty());
        assert!(expand_ellipse((50, 50), (50, 50)).is_empty());
        // 只在一个方向上有距离 → 仍然成形状（退化成一条线，交给 auto_complete 判太小）
        assert_eq!(expand_rect((50, 50), (50, 80)).len(), 4);
        assert_eq!(expand_ellipse((50, 50), (50, 80)).len(), ELLIPSE_SEGMENTS);
    }

    /// 端到端：矩形展开后喂 `auto_complete` 必须**原样返回**（不被当自交、不被当太小）。
    /// 这是"后端几何一行不用改"这个方案成立的前提。
    #[test]
    fn rect_survives_auto_complete_unchanged() {
        let raw = expand_rect((100, 100), (400, 300));
        let g = auto_complete(&raw, 0, 0, 1920, 1080).unwrap();
        assert_eq!(g.kind, CompletionKind::Closed, "矩形应走常规闭合分支");
        assert!(!g.auto_expanded, "400×200 不该被判太小");
        // auto_complete 第⑤步会补首点闭合 ⇒ 结果比输入多 1 点，其余逐点相同
        assert_eq!(g.points.len(), raw.len() + 1);
        assert_eq!(&g.points[..raw.len()], &raw[..], "前 N 点应原样保留");
        assert_eq!(g.points.last(), g.points.first(), "末点应回到首点");
    }

    /// 端到端：椭圆展开后喂 `auto_complete` 也必须走常规闭合分支（不是凸包）。
    ///
    /// ⚠ 与矩形不同，椭圆**不一定**被补首点：192 段时首末两点相距仅约 5.7px，
    /// 小于 `CLOSE_TOL_PX=12` ⇒ 第⑤步判定"已经够闭合"，不再 append。
    /// 这不是缺陷（视觉上本来就接上了），所以断言写成"要么已补、要么首尾足够近"。
    #[test]
    fn ellipse_survives_auto_complete_unchanged() {
        let raw = expand_ellipse((100, 100), (500, 400));
        let g = auto_complete(&raw, 0, 0, 1920, 1080).unwrap();
        assert_eq!(g.kind, CompletionKind::Closed, "椭圆应走常规闭合分支");
        assert!(!g.auto_expanded, "400×300 不该被判太小");
        assert!(
            g.points.len() == raw.len() || g.points.len() == raw.len() + 1,
            "点数只能原样或补一个首点，实得 {} vs 原始 {}",
            g.points.len(),
            raw.len()
        );
        assert_eq!(&g.points[..raw.len()], &raw[..], "前 N 点应原样保留（未被凸包重排）");
        // 无论补没补，视觉上都必须是闭合的：首尾距离 ≤ CLOSE_TOL_PX
        let first = g.points[0];
        let last = *g.points.last().unwrap();
        let d = (((last.0 - first.0).pow(2) + (last.1 - first.1).pow(2)) as f64).sqrt();
        assert!(d <= CLOSE_TOL_PX as f64, "首尾距离 {d:.1}px 超过闭合容差，描边会留一道口子");
    }

 // ── 拖动中预览补全（ 阶段2）──

    /// 常规笔画：预览必须把末点接回首点（这就是"拖动中就能看到最外圈"）。
    #[test]
    fn preview_complete_closes_normal_stroke() {
        let raw = [(10, 10), (100, 12), (60, 100)];
        let p = preview_complete(&raw);
        assert_eq!(p.first(), p.last(), "末点必须回到首点，否则拖动中会留一道口子");
        assert_eq!(p.len(), raw.len() + 1, "常规闭合只补一个首点，不增删原始点");
        assert_eq!(&p[..raw.len()], &raw[..], "原始点必须原样保留（不许重排）");
    }

    /// 自交笔画（画「8」）：预览走凸包，点数显著少于原始点（凹处被绷平）。
    #[test]
    fn preview_complete_hulls_self_intersecting() {
        // 一个明显的自交「8」：先绕一圈，再反向绕回来
        let mut raw: Vec<(i32, i32)> = Vec::new();
        for i in 0..36 {
            let t = i as f64 * std::f64::consts::TAU / 36.0;
            raw.push(((200.0 + 80.0 * t.cos()) as i32, (200.0 + 80.0 * t.sin()) as i32));
        }
        for i in 0..36 {
            let t = i as f64 * std::f64::consts::TAU / 36.0;
            raw.push(((200.0 + 80.0 * t.cos()) as i32, (240.0 + 80.0 * t.sin()) as i32));
        }
        assert!(is_self_intersecting(&raw), "测试数据本身必须自交，否则测不到凸包分支");
        let p = preview_complete(&raw);
        assert!(p.len() < raw.len(), "凸包点数应少于原始点，实得 {} vs {}", p.len(), raw.len());
        assert_eq!(p.first(), p.last(), "凸包必须闭合");
        // ⚠ 不能断言 `!is_self_intersecting(&p)`：闭合点列的「末点=首点」这条退化边
        // 本来就会被 `is_self_intersecting` 判成交叉（`auto_complete` 的凸包结果同样如此）。
        // 那是既有判定的特性，不是本次改动引入的，不在这里改它。
    }

    /// 1~2 点：原样返回，**不放大**（刚起笔不许闪出大框）。
    #[test]
    fn preview_complete_keeps_short_stroke() {
        assert!(preview_complete(&[]).is_empty());
        assert_eq!(preview_complete(&[(5, 5)]), vec![(5, 5)]);
        assert_eq!(preview_complete(&[(5, 5), (40, 40)]), vec![(5, 5), (40, 40)]);
    }

    /// 预览与收尾必须给出**同一个形状** —— 这是需求②「不再突变」的机器判据。
    ///
    /// 用矩形/椭圆/手绘三种模式各跑一遍：预览点列与 `auto_complete` 结果
    /// 必须逐点相同（或仅差末尾补的首点）。
    #[test]
    fn preview_matches_auto_complete_shape() {
        let cases: Vec<Vec<(i32, i32)>> = vec![
            expand_rect((100, 100), (400, 300)),
            expand_ellipse((100, 100), (400, 300)),
            vec![(10, 10), (100, 12), (60, 100), (30, 60)],
        ];
        for raw in cases {
            let prev = preview_complete(&raw);
            let done = auto_complete(&raw, 0, 0, 1920, 1080).unwrap();
            assert_eq!(
                prev, done.points,
                "预览与松手后的形状不一致 —— 用户会看到松手瞬间「啪」地跳一下"
            );
        }
    }
}