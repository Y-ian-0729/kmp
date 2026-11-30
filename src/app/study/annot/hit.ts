// KMP 学习区 · 套索**命中测试**（A 系列 9a，唯一实现）
//
// ── 它解决什么 ──────────────────────────────────────────────────────────
// 需求（master，2026-09-30）：「圈选一次要永久固定，下次用户点击圈选过的内容就会有
// **打开**和**删除**两个选项在圈选位置旁边弹出」。
// ⇒ 先得回答"用户点的是哪一个圈"。本文件就是那个判据的**唯一**实现。
//
// ── 坐标一律**页内比例** `[0,1]`（与 `annot-store.ts` / `ink-layer.ts` 同源）──
// 页盒尺寸在打开后仍会被改写（`lazy.ts::paintImage`），像素坐标会失效；
// 比例坐标天然跟随。**容差 `tol` 也在这个空间里**，由调用方按页宽折算 ——
// 与 `annot-store.ts::distanceToStroke` 的 `eraserTol` 是同一条纪律。
//
// ⚠ 本文件只 `import type { Lasso }`（编译后**完全擦除**）⇒ 与 `annot-store.ts`
//   之间**没有运行时循环依赖**。反过来 `annot-store.ts` 会 import 本文件的
//   `distanceToPolyline` —— 折线距离只许有这一份实现。

import type { Lasso } from './annot-store';

/**
 * 坐标对是否**有限**（排除 `NaN` 与 `±Infinity`）。
 *
 * ⚠ 为什么单抽一个函数：下面两个几何入口都要用它，
 *   而"哪些算脏数据"必须只有**一处**定义 —— 各写一份的话，
 *   迟早一边放行、一边拦下（症状是"有的圈能点有的不能"，且看不出关联）。
 */
function isFinitePair(p: readonly [number, number]): boolean {
  return Number.isFinite(p[0]) && Number.isFinite(p[1]);
}

/**
 * 射线法：点是否在**闭合多边形**内。
 *
 * 边界上的点算不算"在内"是**未定义**的（射线法的固有性质），所以调用方必须**同时**
 * 用 `distanceToPolygon` 做安全垫 —— 「点在自己画的圈边缘上弹不出菜单」是本项目
 * 最不愿意看到的那类"点了没反应"。
 *
 * ⚠ `poly.length === 0` ⇒ false（空多边形关不住任何点）。
 * ⚠ 不会除零：`(yi > y) !== (yj > y)` 已经保证 `yi !== yj`。
 * ⚠ 含非有限坐标 ⇒ **false**（见下方「反例 7 的真实病灶」）。
 */
export function pointInPolygon(poly: [number, number][], x: number, y: number): boolean {
  // ⚠ 非有限哨兵 —— 必须在循环之前。
  //   含 NaN 时 `(yi > y) !== (yj > y)` 处处为 false ⇒ 射线法**静默**返回 false，
  //   与"真的不含这个点"**无法区分** ⇒ 用户只会看到"点了没反应"。
  if (!Number.isFinite(x) || !Number.isFinite(y) || poly.some((p) => !isFinitePair(p))) {
    return false;
  }
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    const hit = yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi;
    if (hit) inside = !inside;
  }
  return inside;
}

/**
 * 点到**折线**（不闭合）的最短距离。坐标在页内比例空间。
 *
 * ── 为什么就在比例空间算，而不回到像素 ──────────────────────────────────
 * 比例空间被拉伸了（页一般比宽高），但**阈值也给在同一个空间里** ⇒ 一致即可。
 * 回到像素要多一次页盒测量，而页盒本身还在变（见文件头）。
 *
 * ⚠ **这是折线距离的唯一实现** —— `annot-store.ts::distanceToStroke` 委托到它。
 *   各写一份的话，"橡皮阈值"与"圈选命中阈值"迟早分叉（而两者失效都是静默的）。
 */
export function distanceToPolyline(points: [number, number][], x: number, y: number): number {
  if (points.length === 0) return Number.POSITIVE_INFINITY;
  // ⚠⚠ 非有限哨兵 —— **必须在下面两个分支之前**，否则会静默给出错误答案。
  //   下面两条路径实测（2026-10-01，W2 逐条跑过）：
  //   ① `points.length === 1` ⇒ `Math.hypot(x - p[0][0], …)` **把 NaN 原样返回**；
  //   ② 多点循环 ⇒ `d = NaN` 时 `if (d < best)` 判 false，**含 NaN 的段被静默跳过**，
  //      拿**剩下的段**算出一个**看起来正常的有限距离**
  //      （实测 `[[NaN,0],[1,0],[1,1]]` 对点 (0.5,0.5) 返回 **0.5**）
  //      ⇒ 圈在"本该不可命中的地方"被命中。
  //   ⚠ 这两条都不是 T6 回执里写的那个病因（它写的是 `Math.min(Inf,NaN)=NaN` 污染 `best`，
  //     但本文件第 63 行是 `if (d < best) best = d`，**实测污染不了**）——
  //     方案照用，**诊断不照抄**，见文末「反例 7 的真实病灶」。
  if (!Number.isFinite(x) || !Number.isFinite(y) || points.some((p) => !isFinitePair(p))) {
    return Number.POSITIVE_INFINITY;
  }
  if (points.length === 1) return Math.hypot(x - points[0][0], y - points[0][1]);
  let best = Number.POSITIVE_INFINITY;
  for (let i = 1; i < points.length; i += 1) {
    const [x1, y1] = points[i - 1];
    const [x2, y2] = points[i];
    const dx = x2 - x1;
    const dy = y2 - y1;
    const len2 = dx * dx + dy * dy;
    let t = len2 > 0 ? ((x - x1) * dx + (y - y1) * dy) / len2 : 0;
    t = Math.max(0, Math.min(1, t));
    const d = Math.hypot(x - (x1 + t * dx), y - (y1 + t * dy));
    if (d < best) best = d;
  }
  return best;
}

/**
 * 点到**闭合多边形边线**的最短距离。
 *
 * ⚠ 与 `distanceToPolyline` 的**唯一**区别：这里要**闭合**（补上"最后一点→第一点"
 *   那条边）。手绘圈的收笔边正是用户最容易点到的边 —— 漏掉它，菜单在左侧/上侧
 *   边缘弹出不来，而且看不出原因。
 */
export function distanceToPolygon(poly: [number, number][], x: number, y: number): number {
  if (poly.length < 2) return distanceToPolyline(poly, x, y);
  return distanceToPolyline([...poly, poly[0]], x, y);
}

/** 三点叉积的符号值（>0 左转 / <0 右转 / 0 共线）。 */
function cross3(
  ax: number, ay: number,
  bx: number, by: number,
  cx: number, cy: number,
): number {
  return (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
}

/** 点 `r` 是否落在线段 `pq` 上（**含端点**，且已由调用方保证共线）。 */
function onSegment(
  px: number, py: number,
  qx: number, qy: number,
  rx: number, ry: number,
): boolean {
  return (
    Math.min(px, qx) <= rx && rx <= Math.max(px, qx) &&
    Math.min(py, qy) <= ry && ry <= Math.max(py, qy)
  );
}

/** 两条**闭**线段是否相交（穿过 / 端点接触 / 共线重叠都算）。 */
function segmentsIntersect(
  ax: number, ay: number, bx: number, by: number,
  cx: number, cy: number, dx: number, dy: number,
): boolean {
  const d1 = cross3(ax, ay, bx, by, cx, cy);
  const d2 = cross3(ax, ay, bx, by, dx, dy);
  const d3 = cross3(cx, cy, dx, dy, ax, ay);
  const d4 = cross3(cx, cy, dx, dy, bx, by);
  // 严格穿过
  if (((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))) {
    return true;
  }
  // 接触 / 共线重叠
  if (d1 === 0 && onSegment(ax, ay, bx, by, cx, cy)) return true;
  if (d2 === 0 && onSegment(ax, ay, bx, by, dx, dy)) return true;
  if (d3 === 0 && onSegment(cx, cy, dx, dy, ax, ay)) return true;
  if (d4 === 0 && onSegment(cx, cy, dx, dy, bx, by)) return true;
  return false;
}

/**
 * 多边形是否**自交**（非相邻边相交 / 相接 / 共线重叠）。
 *
 * ⚠ 复杂度 O(n²)。`polygonArea` 在每次 `pickLassoAt` 里对每个命中圈各调一次，
 *   而 `pickLassoAt` 只在**指针按下**时跑一次（不是每帧）⇒
 *   手绘圈几十~几百点时，实测量级在毫秒以内，可接受。
 *
 * ⚠ **相邻边必须排除**：它们共享端点，必然"相交" ⇒ 判出来每个多边形都自交。
 * ⚠ 起止边（`i=0` 与 `j=n-1`）同样相邻 —— 手绘圈收笔常回到起点附近，
 *   但那是**同一条闭合边**，不是自交。
 */
function hasSelfIntersection(poly: [number, number][]): boolean {
  const n = poly.length;
  for (let i = 0; i < n; i += 1) {
    const a = poly[i];
    const b = poly[(i + 1) % n];
    for (let j = i + 1; j < n; j += 1) {
      if (j === i + 1 || (i === 0 && j === n - 1)) continue; // 相邻边
      const c = poly[j];
      const d = poly[(j + 1) % n];
      if (segmentsIntersect(a[0], a[1], b[0], b[1], c[0], c[1], d[0], d[1])) return true;
    }
  }
  return false;
}

/**
 * 多边形面积（鞋带公式，绝对值）。退化多边形（< 3 点）返回 0。
 *
 * ## ⚠ 自交多边形：代数面积会相消（反例 1）
 *
 * 鞋带公式算的是**有向**面积。自交时顺时针与逆时针的子环互相抵消 ——
 * 典型是「蝴蝶结」：代数面积**恰为 0**，而它**实际盖住**两块三角形。
 * ⇒ 这个值一旦流进 `pickLassoAt` 的「面积最小者最具体」竞选，
 * 就会**吞掉正常圈**（与反例 4 同一个入口）。
 *
 * ### 修法与它的代价（T10-geo §3.1 要求的"逐位一致"如何满足）
 *
 * T10-geo 的硬约束是「**不自交时必须与原实现逐位一致**」。这排除了
 * "一律改成 Σ|cross|/2" —— 那个算法对**非凸但不自交**的多边形会**高估**。
 *
 * ⇒ 所以**只在自交分支**换算法：
 *   · **不自交** ⇒ 走**原实现，一字不改**（逐位一致 ✅）
 *   · **自交**   ⇒ 用 `Σ|cross| / 2` 作**保守上界**
 *
 * 保守上界为什么方向是安全的：`pickLassoAt` 比的是"谁更小更具体"，
 * **高估 ⇒ 该圈显得更大 ⇒ 更不容易赢得竞选** ⇒ 失败方向是
 * "点不中这个自交圈"（用户还能靠容差/`inside` 命中），
 * 而不是"自交圈吞掉正常圈"（那才是真 bug）。
 *
 * ⚠ **已知的失效情形**（T10-geo §6 要求写明）：
 *   ① 形状**凹且自交**时，上界会**高估真实覆盖面积**，可能让一个本该
 *      "更具体"的自交圈输给一个更大的正常圈；
 *   ② 严格做法是"按交点切分子环、各子环取 |鞋带| 求和"，
 *      本实现**没有做分环**（手绘圈点数少、且高估方向安全，故取近似）；
 *   ③ 自交检测对"非相邻边**恰好共点**"也判为自交 ⇒ 走保守分支 ⇒
 *      面积被高估 ⇒ 该圈竞争力下降。方向仍然安全，但**会记一条日志**（D6）。
 */
export function polygonArea(poly: [number, number][]): number {
  if (poly.length < 3) return 0;
  if (hasSelfIntersection(poly)) {
    // 保守上界：逐边 |叉积| 求和。蝴蝶结实测 = 1.0，与其真实覆盖面积（两个 0.5 三角形）相等。
    let s = 0;
    for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
      s += Math.abs(poly[j][0] * poly[i][1] - poly[i][0] * poly[j][1]);
    }
    console.warn(
      `[ui:hit] 圈选多边形自交（${poly.length} 点）⇒ 面积改用保守上界 ${(s / 2).toFixed(6)}` +
        `，代数值会被相消。这是反例 1 的防护；若日志频繁出现，说明手绘输入质量有问题。`,
    );
    return s / 2;
  }
  let a = 0;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    a += poly[j][0] * poly[i][1] - poly[i][0] * poly[j][1];
  }
  return Math.abs(a) / 2;
}

/**
 * 「最具体」竞选的面积门槛（页内比例空间）。
 *
 * ── 怎么定的（T10-geo §3.2 的校准方法，不是拍的）─────────────────────────
 * 量纲 = 页内比例 `[0,1]`。取一张常见页 528×724（**就是 T6 用过的那张**），
 * 用户能画出的**最小有意义**圈按 6 CSS px 见方算：
 *   x 方向 6/528 = 0.0114，y 方向 6/724 = 0.0083 ⇒ 面积 ≈ **9.4e-5**
 * 取 `1e-6` ≈ 该值的 **1/94** ⇒ 留足一个数量级余量，
 * **绝不会把正常的小圈误判成退化**（T10-geo 警告的「偏大 ⇒ 小圈点不到」）。
 *
 * ⚠ 它拦不住**残值较大的自交圈**（蝴蝶结代数面积恰为 0 才拦得住；
 * 残值落在 `[1e-6, 正常圈)` 之间的仍会误选）—— 那是**反例 1** 的活，
 * 由 `polygonArea` 的健壮化负责。**两道护栏一起上**（T6 §反例1 的建议 A+B）。
 *
 * ⚠ 门槛定错必须是**不静默**的 ⇒ 见 `pickLassoAt` 里的退化计数日志（D6）。
 */
const MIN_AREA = 1e-6;

/**
 * 命中容差：**各向同性**（一个标量）或**各向异性**（x / y 两个阈值）。
 *
 * 传标量 = 两轴同宽；传对象 = 两轴分别给。
 */
export type TolSpec = number | { x: number; y: number };

/**
 * 到多边形边线的**各向异性**距离（归一化，**≤ 1 即命中**）。
 *
 * ── 为什么需要它（反例 3 · 2026-10-02）─────────────────────────────────
 * 比例空间里 x 与 y 的**物理尺度不同**：1 个单位 x = 页宽 px，1 个单位 y = 页高 px。
 * A4 页（比例 1.414）上"4 CSS px"的正确折算是
 * `x: 4/页宽` 而 `y: 4/页高`，**两者相差 41%**。
 * 旧实现在 `ink-layer.ts` 里只按**页宽**折算一个标量、x/y 共用
 * ⇒ **纵向容差被放大了 41%** ⇒ 竖着贴着圈外沿点一下也会误命中。
 *
 * ── 判定式 ─────────────────────────────────────────────────────────────
 * 每条边取**各向同性**投影得到的最近点 `(cx, cy)`，再按两轴阈值归一：
 * ```text
 * d = hypot((x - cx) / tolX, (y - cy) / tolY)      逐边取 min
 * 命中 ⇔ d ≤ 1
 * ```
 * ## ⚠⚠ 「与旧实现等价」这句话**曾经是假的**（2026-10-02 W2 实测后改写）
 *
 * ⚠ **先认错**：这三条原来写的是「`tolX = tolY = t` 时它与旧的 `距离 ≤ t`
 *   **逐位等价**：`hypot(dx/t, dy/t) = hypot(dx,dy)/t`」，
 *   并把它当成「选各向同性投影」的理由。
 *   那条**恒等式在 IEEE754 下不成立**：`dx/t`、`dy/t` 各自舍入一次，
 *   而 `Math.hypot`（V8）还要先取 `m = max(|a|,|b|)` 再算 `m·sqrt((a/m)²+(b/m)²)`
 *   ⇒ 左边是「先除后 hypot」、右边是「先 hypot 后除」，两条不同的舍入路径。
 *   **实测（真 Chrome 154，vite 打包**生产 `hit.ts` 本体**跑的）**：
 *   400000 组 `(dx, dy, t)`（幅度跨 1e-12…1e12，`t` 取 `tapTolerance` 的真实取值）
 *   里 **145490 组（36.4%）逐位不等**，最大差 **3 ulp**。
 *   ⇒ 「逐位等价」四个字是**错的**；拿一句没验证的话当证明，正是 D4 要挡的那种注释。
 *
 * ### 实测后**真正成立**的那条（别再把它扩大）
 *
 * 「等价」只在**判定**层面近似成立，且带一个**可测量的窄窗口**：
 * 记真实距离 `d = hypot(dx, dy)`，窗口 = **`d` 与 `t` 相差 ≲ 3 ulp**（相对 ~6.7e-16）。
 * 端到端对拍（`anisoDistanceToPolygon(…,t,t) ≤ 1` 对 `distanceToPolygon(…) ≤ t`，72 万组）：
 * ```text
 *   t == d           ⇒ 约  5.0%  该命中却漏（`hypot(dx/t,dy/t)` 舍成 1.0000000000000002）
 *   d 比 t 大 1 ulp  ⇒ 约 26.1%  该不命中却中
 *   d 比 t 大 2 ulp  ⇒ 约  0.8%  同上
 *   d 比 t 大 3 ulp  ⇒ 约 0.01%  同上
 *   |d - t| ≥ 4 ulp  ⇒     0%   完全一致
 * ```
 * ⇒ **窗口之外逐位一致**。产品量级（`tapTolerance` 折算的容差 vs 连续实数距离）
 *   实测 164640 组**零**不一致；落进 3 ulp 窗口的概率 ~3×2⁻⁵² ⇒ **无可观测影响**。
 *   **这是「实测钉住的窄窗口」，不是「证明出来的等价」—— 两者不是一回事。**
 *
 * ### 差集**不止**「容差为 0」这一处（穷举，不是抽样）
 *
 * 当年那句「等价」覆盖的是**全体** `poly.length ∈ {0,1,2,…}`，而不只是「离边线多远」。
 * 逐档穷举（12 种形状：0 点 / 1 点 / 2 点 / 2 点重合 / 2 点相距远 / 3 点共线 /
 * 3 点正三角 / 3 点重合 / 4 点正方 / 5 点自交 / 4 点全同 x / 6 点密集
 * × 7 个探针点 × 4 个容差（0.05 / 0.005 / **0** / **−0.05**）× 4 组场景）= **1344 格**
 * ⇒ 两条分支共在 **130 格**上不同。**先分开说「生产形态」与「对抗档」** ——
 * 混在一起报一个 130 会让人以为差集都是产品能遇到的：
 * ```text
 *   ── 生产形态（`{x:t, y:t}`，即 `tapTolerance` 给的那种）──
 *   ① tol = 0                → 18 格  —— 下面那道哨兵 / 除零（`hit.ts` 早就写明）
 *   ② poly.length === 1      →  2 格  —— ⚠⚠ **当年没写**（tol > 0 上，与 ① 不重叠）
 *   小计 20 格
 *   ── 对抗档（`{x:t, y:−t}` 与 `{x:−t, y:t}`，**生产不可达**）──
 *   ③ 两轴异号              → 110 格 —— 唯一作用：让下面那道 `tol > 0` 哨兵**可被观测**
 *   ── 自然格里看不到的一族 ──
 *   ④ |d - t| ≲ 3 ulp        →   0 格 —— 上面那个窗口；要看得见必须把 t 钉在 d 的 ±ulp 上
 * ```
 * ⚠ **异号档为什么必须有**：哨兵写的是 `!(tolX > 0) || !(tolY > 0)`，
 *   而**同号容差下它完全不可观测** ——
 *     · `tolX = tolY = 0` ⇒ 就算删掉哨兵，`(y − cy) / 0` 也是 `NaN` 或 `Infinity`，
 *       而 `if (d < best)` 对 `NaN` 判 false ⇒ 该段被跳过 ⇒ 结果照样是 `Infinity`；
 *     · `tolX = tolY < 0` ⇒ 哨兵两半**都**触发 ⇒ 删掉哪一半都还是 `Infinity`。
 *   ⇒ 只跑同号容差，**这道哨兵一次都没被验到**；而「容差为 0 ⇒ 不命中」那一族
 *     其实是**除零**造成的、**不是**哨兵造成的（别记错账）。
 *   哨兵真正吃劲的场景只有一个：**两轴异号**（除法商是有限值 ⇒ 没有哨兵就会误命中）。
 *   ⇒ 补 `{x:t, y:−t}` 与 `{x:−t, y:t}` 两档（纯对抗，生产给不出）。
 *   **生产给不出非正容差**：`tapTolerance` 返回 `Math.max(halfPen, tapTolCss / w)`。
 *
 * ⭐ 这张表**被 G3 判据 `lasso_branch_diff_pinned` 逐格钉住**
 *   （1344 格穷举；两列命中数 490 / 360；差集 **130** 格**逐格列形状·场景·探针点·容差·两侧结果**）
 *   ⇒ 改了一侧而没同步这张表 ⇒ 当场红；这张表过期 ⇒ 判据先红。
 * ⚠ **② 为什么严重**：`poly.length === 1` 时 `pts = poly`（不补闭合边），
 *   循环是 `for (i = 1; i < pts.length; i += 1)` 即 `i < 1` ⇒ **一次都不跑**
 *   ⇒ 恒返回 `Infinity`；而旧的 `distanceToPolygon` 会落到 `distanceToPolyline`
 *   的「单点」分支、给出**有限**距离。
 *   ⇒ **1 点圈在标量分支下点得中、在各向异性分支下永远点不中。**
 *   而退化兜底（`pickLassoAt` 的 `fallback`）存在的理由恰恰是
 *   「丢弃会让用户自己画的残影**永远点不到、连删都删不了**（比误选更糟）」——
 *   各向异性分支把最极端的退化圈变成**永远选不中**。
 * ⭐ **2026-10-02 已修其中一半（P1，总监指派）**：这一族原先**连
 *   `degenerateCount` 那条日志都不会记**（`continue` 发生在计数之前）⇒ **静默失效**。
 *   现在 `pickLassoAt` 在「未命中」那条路上也把退化圈计入 `degenerateMiss`，
 *   并**单独**打一条日志 ⇒ **这一族至少留痕了**。
 *   ⛔ **命中语义一个字未改**（`best` / `fallback` 的选择与改前**逐字等价**）——
 *   「1 点圈该不该**可命中**」是**另一件事**，属产品决定，**P2 显式挂起**。
 *   **今天仍不可达**：`InkLayer` 只在 `poly.length >= 3` 时派发 `onLasso`
 *   （`ink-layer.ts`），`addLasso` 自己不校验。
 *   ⇒ 这是**一道还没被踩到的坑**，不是当前的用户可见 bug。
 *   P2 的补法是一行（`poly.length === 1` 时改算 `hypot((x-p₀x)/tolX, (y-p₀y)/tolY)`），
 *   但它**改变命中语义** ⇒ **本轮未改**，登记在此。
 *
 * ### 仍然**刻意**保留的：各向同性投影
 *
 * 最近点 `(cx, cy)` 是用**各向同性**投影取的，不是各向异性度量下的真极小点；
 * 两者仅在 `tolX / tolY` 差得很多时才有可见差别。
 * 选各向同性投影，是为了让 `tolX = tolY` 时**退化**成旧行为 ——
 * 而这个理由**现在有实测撑着**（上面那个窗口 + 504 格差集），不再是「以为等价」。
 * ⚠ 若哪天换成真各向异性投影：**② ③ 两条差集会一起变**（② 消失、③ 换算法），
 *   「退化」这条性质**不会白捡**（D4）。
 *
 * ⚠ `tolX` 或 `tolY` 为 0 **或负数** ⇒ 哨兵直接返回 `Infinity` ⇒ **不会命中**。
 *   ⚠ 容差 = 0 时**就算没有这道哨兵**也是 `Infinity`（`(y−cy)/0` ⇒ `NaN`/`Infinity`
 *     ⇒ `d < best` 判 false ⇒ 该段跳过）；**真正靠这道哨兵兜住的是负数容差**
 *     （`(y−cy)/负数` 是有限值 ⇒ 否则会误命中）。上面那张差集表里
 *     `tol = −0.05` 那一列就是为它准备的。
 *   调用方要"必须精确落在边线上"请传标量 `0`（走旧分支，语义不变）。
 */
export function anisoDistanceToPolygon(
  poly: [number, number][],
  x: number,
  y: number,
  tolX: number,
  tolY: number,
): number {
  if (poly.length === 0) return Number.POSITIVE_INFINITY;
  if (!Number.isFinite(x) || !Number.isFinite(y)) return Number.POSITIVE_INFINITY;
  if (!(tolX > 0) || !(tolY > 0)) return Number.POSITIVE_INFINITY;
  const pts = poly.length < 2 ? poly : [...poly, poly[0]];
  if (pts.some((p) => !isFinitePair(p))) return Number.POSITIVE_INFINITY;
  let best = Number.POSITIVE_INFINITY;
  for (let i = 1; i < pts.length; i += 1) {
    const [x1, y1] = pts[i - 1];
    const [x2, y2] = pts[i];
    const dx = x2 - x1;
    const dy = y2 - y1;
    const len2 = dx * dx + dy * dy;
    let t = len2 > 0 ? ((x - x1) * dx + (y - y1) * dy) / len2 : 0;
    t = Math.max(0, Math.min(1, t));
    const cx = x1 + t * dx;
    const cy = y1 + t * dy;
    const d = Math.hypot((x - cx) / tolX, (y - cy) / tolY);
    if (d < best) best = d;
  }
  return best;
}

/**
 * 把「屏幕 CSS px 的安全垫」折算成**比例空间里两轴各自的容差**（反例 3）。
 *
 * ⚠ **为什么必须两轴分别折算**：比例空间里 1 单位 x = 页宽 px、1 单位 y = 页高 px。
 *   "4 CSS px" 在 A4 页（比例 1.414）上应当是 `4/页宽` 与 `4/页高`，
 *   **两者相差 41%**。只按页宽折一个标量、x/y 共用 ⇒ **纵向容差被放大 41%**。
 *
 * ⚠ **为什么是这个函数、而不是让调用方自己算**：
 *   折算公式一旦在 `ink-layer.ts` 与自检探针里各写一份，
 *   两边迟早分叉 —— 而分叉的症状是"点得中/点不中"这种**看不出原因**的差异。
 *   （这与 `distanceToPolyline` 必须唯一实现是同一条纪律。）
 *
 * ⚠ `cssW` / `cssH` 为 0 时**各自**回落到 1（防除零）——
 *   与旧代码对 `cssW` 的处理同一条纪律，现在两轴都有。
 */
export function tapTolerance(
  cssW: number,
  cssH: number,
  penWidth: number,
  tapTolCss: number,
): { x: number; y: number } {
  const w = cssW > 0 ? cssW : 1;
  const h = cssH > 0 ? cssH : 1;
  const halfPen = penWidth / 2;
  return {
    x: Math.max(halfPen, tapTolCss / w),
    y: Math.max(halfPen, tapTolCss / h),
  };
}

/**
 * 命中判定：落在圈内 **或** 离边线足够近（`≤ tol`）⇒ 命中。
 * 多个圈重叠时取**面积最小**的那个（最具体的圈优先）。
 *
 * ── 为什么必须带容差 ────────────────────────────────────────────────────
 * 手绘圈的边线本身就是几个像素宽的笔迹，而射线法对"恰好在边界上"是未定义的
 * ⇒ 不带容差会让**圈自己的边缘成为死区**：用户点在自己圈上也弹不出菜单。
 * 代价是"贴着圈外沿点一下"也会弹 —— 比"点了没反应"好得多（方案 §3-Q2）。
 *
 * ## ⚠ 退化圈不得吞掉正常圈（反例 4 · 2026-10-01 实测确认）
 *
 * 旧逻辑是「谁面积最小谁赢」，**不看这个面积本身是否退化**。实测
 * （退化圈 `[0.48,0.48]→[0.52,0.52]` 与正方形 `[0.2,0.2]→[0.8,0.8]` 重叠、
 * 点击正方形内部、`tol=0`）：
 * ```
 * [退化在前] => degen      [正常在前] => degen      ← 两种顺序都返回 degen
 * ```
 * ⇒ 一个面积 0 的残点把 `bestArea` 压到 0，**正常圈此后永远选不中**，
 * 而且**与数组顺序无关**（它总能反向覆盖正常圈）。
 * 同一条路径也让**自交蝴蝶结**（代数面积恰为 0）吞掉正常圈 —— 那就是**反例 1**。
 *
 * ⇒ 修法：**退化圈不参与竞选**，但**保留为兜底** ——
 * 丢弃会让用户自己画的残影**永远点不到、连删都删不了**（比误选更糟）。
 *
 * `tol` 由调用方折算：各向同性传标量（两轴同宽），
 * 各向异性传 `{ x, y }`（见 `TolSpec` 与 `anisoDistanceToPolygon`）。
 *
 * ⚠⚠ **反例 3 的实现纪律（2026-10-02，务必保留）**：
 *   标量分支那一行是**旧代码的原文，一个字符都没改**。
 *   所以 G3 既有判据 `lasso_hit_rules` 的期望串
 *   （`overlapTakesSmall=small,missIsNone=none,tolHits=big`）
 *   **逐字不变是构造保证，不是论证出来的**。
 *   ⚠⚠ **本行原写「统一两条分支 ⇒ `missIsNone`/`overlapTakesSmall` 当场红」——
 *   那是一句**假保证**，2026-10-02 W4 真去统一、`out.pick` 逐字不变（要三条件同时成立：
 *   点恰在 `pointInPolygon` 判外部的边界 ＋ `tol=0` ＋ 标量分支，既有键一个都不满足）。
 *
 * ⚠ **挡住"统一"的不止 `tol=0` 这一条**（2026-10-02 W2 穷举后补）：
 *   `anisoDistanceToPolygon` 与本函数标量分支的**完整差集是四族** ——
 *   `tol = 0`（18 格）/ `poly.length === 1`（2 格）/ **两轴异号容差**（110 格，
 *   生产不可达、纯对抗）/ `|d - t| ≲ 3 ulp`（自然格 0 格），
 *   1344 格穷举的实测数字、以及把它逐格钉住的 G3 判据 `lasso_branch_diff_pinned`，
 *   见 `anisoDistanceToPolygon` 自己的注释。
 *   ⚠ 其中 `poly.length === 1` 那族**统一后反而会变好**（标量分支能给有限距离、
 *     各向异性分支恒给 `Infinity`）⇒ 别把"差集存在"当成"不许动"的理由，
 *     也别在没想清楚 `1 点圈该不该可点` 之前顺手改。
 *
 * ⚠ 命中测试本身对**非有限坐标**的语义由 `pointInPolygon` /
 *   `distanceToPolyline` 的哨兵给出（见文末「反例 7 的真实病灶」）；
 *   本函数负责把"有脏圈"这件事**显性化** ——
 *   静默失效若连痕迹都不留，门槛定错 / 数据源出问题时就永远查不出来（`02-纪律.md` D6）。
 */
export function pickLassoAt(
  lassos: Lasso[],
  x: number,
  y: number,
  tol: TolSpec,
): Lasso | null {
  let best: Lasso | null = null;
  let bestArea = Number.POSITIVE_INFINITY;
  let fallback: Lasso | null = null; // 退化圈兜底：正常圈一个都没命中时才用它
  // 可观测量：门槛定错时不能是静默的（D6）。**两类分开记**，因为它们对用户的含义相反：
  //  · `degenerateHit`  —— 命中了、做了兜底（用户还能点中它）
  //  · `degenerateMiss` —— **压根没被点到**（`continue` 发生在计数之前 ⇒ 原来漏在这里）
  // ⚠ 合成一个数会**说错话**：文案「它们只做兜底」对 `degenerateMiss` 那些圈是假的
  //   （它们从来没被兜底过），照抄就会把「静默失效」讲成「已妥善处理」。
  let degenerateHit = 0;
  let degenerateMiss = 0;
  for (const l of lassos) {
    // ⚠ 显性化而非静默：脏圈**不丢弃**（丢掉了用户就再也点不到、连删都删不了），
    //   低层哨兵已经让它不可命中；这里只留一条痕迹。
    if (!l.polygon.every((p) => isFinitePair(p))) {
      console.warn(
      `[ui:hit] 圈 ${l.id} 含非有限坐标，已判为不可命中（静默失效防护）`,
    );
      continue;
    }
    const inside = pointInPolygon(l.polygon, x, y);
    // ⚠⚠ 标量分支是**旧代码原文**（反例 3 的实现纪律，见上方函数注释）——
    //   既有 G3 判据的期望串逐字不变，是**构造保证**。
    const near =
      !inside &&
      (typeof tol === "number"
        ? distanceToPolygon(l.polygon, x, y) <= tol
        : anisoDistanceToPolygon(l.polygon, x, y, tol.x, tol.y) <= 1);
    if (!inside && !near) {
      // ⚠⚠ P1（2026-10-02，总监指派的静默失效）：**这里原来是一个裸 `continue`**，
      //   位置在退化计数**之前** ⇒ 最极端的退化圈（`poly.length === 1`）在各向异性
      //   分支下恒 `near === false`（`anisoDistanceToPolygon` 恒给 `Infinity`）
      //   ⇒ 它**每次都走到这一行被丢掉**，而 `degenerateCount` **一次都没被加过**
      //   ⇒ 日志不响、现象全无。而 D6 要求「静默失效若连痕迹都不留，
      //   门槛定错 / 数据源出问题时就永远查不出来」——
      //   退化兜底存在的理由恰恰是「丢弃会让用户自己画的残影**永远点不到、连删都删不了**」，
      //   最该被看见的就是这一族。
      //
      //   ⛔ **只补痕迹，不改命中语义**：下面只动 `degenerateMiss`，
      //   `best` / `fallback` 的选择逻辑与本分支 `continue` 之前的版本**逐字等价**
      //   （1 点圈该不该「可命中」是**另一件事**，属产品决定，见上方注释 ⓘ 与 P2 挂起项）。
      const aMiss = polygonArea(l.polygon);
      if (!Number.isFinite(aMiss) || aMiss < MIN_AREA) degenerateMiss += 1;
      continue;
    }
    const a = polygonArea(l.polygon);
    // 反例 4：退化圈**不竞选**，只做兜底。
    const degenerate = !Number.isFinite(a) || a < MIN_AREA;
    if (degenerate) {
      degenerateHit += 1;
      if (!fallback) fallback = l;
      continue;
    }
    if (a < bestArea) {
      best = l;
      bestArea = a;
    }
  }
  // ⚠⚠⚠ **下面这两条文案不是给人看的，是被 G3 判据 `lasso_degenerate_miss_log_pinned`
  //   按「子串」认领的** —— 改文案等于改判据。**（D12 实测，2026-10-02 08:2x，W2）
  //
  //   判据侧（`selftest/study.ts::probeLassoDegenerateMissLog`）的分类是：
  //     `l.includes("只做兜底")`     → 记成 `h`（兜底日志数）
  //     `l.includes("根本没被点到")` → 记成 `m`（漏档日志数）
  //     两者都不是                   → 记成 `o`（未归类数，判据**也会红**）
  //   ⇒ **必须原样保留这两个词组**。11 个单点变异方向实测的结论：
  //     · **在词组后面追加**措辞 ⇒ 0 格翻转（子串仍在）⇒ 对追加免疫；
  //     · **把词组换掉**（如「只做兜底」→「仅作保底」）⇒ 4 格翻转
  //       （`h` 掉下去、`o` 涨上来）⇒ **判据会红**。
  //   ⇒ 所以「改个文案判据就红了」是**预期行为**，不是代码改坏了。
  //     它**只会假红、不会假绿**（`o` 列会把文案漂移抓住）⇒ 门禁方向上可接受。
  //
  // ⚠⚠ **别把「整页 grep 文案」当判据**：实测该词组在 dump 出来的整页里出现 **2 次**
  //   （内联的 `hit.ts` 源码里就有一份），而 `#out` 里 **0 次** ⇒
  //   唯一可用的口径是**锚 `#out`、读计数**。详见回执 `R-桌面端-01-25`。
  if (degenerateHit > 0) {
    console.warn(
      `[ui:hit] 本次判定有 ${degenerateHit} 个退化圈（面积 < ${MIN_AREA}）` +
        `⇒ 它们只做兜底、不参与「最具体」竞选。门槛若定得不对，这里会一直有量。`,
    );
  }
  if (degenerateMiss > 0) {
    console.warn(
      `[ui:hit] 本次判定有 ${degenerateMiss} 个退化圈**根本没被点到**` +
        `（面积 < ${MIN_AREA} 或几何退化）—— 它们连兜底都没进，` +
        `而退化兜底本就是为了「别让用户画的残影永远点不到、连删都删不了」。` +
        `若这是常用画法，度量或门槛要重定（单点圈在各向异性分支恒不命中）。`,
    );
  }
  return best ?? fallback;
}

// ─────────────────────────────────────────────────────────────
// 反例 7 的真实病灶（T6 方案已实施，但**诊断与 T6 回执写的不同**）
// ─────────────────────────────────────────────────────────────
//
// T6 回执 §反例 7 写：「`distanceToPolyline` 用 `Math.min(Inf, NaN) = NaN` 把 `best`
// 污染为 NaN，`NaN <= tol` 恒 false ⇒ 该圈永远点不中」。
//
// ⚠ **2026-10-01 实测（W2）：本文件从来没写过 `Math.min`**，第 63 行是
//   `if (d < best) best = d;` ⇒ `d = NaN` 时该判断为 false ⇒ **`best` 不会被污染**。
//   实测 `[[NaN,0],[1,0]]`、`[[NaN,NaN],[NaN,NaN]]` 一律返回 `Infinity`（**安全**）。
//
// ⇒ **真实的病灶是另外两条，而且更隐蔽**：
//   ① `points.length === 1` ⇒ `Math.hypot(x - p[0][0], …)` **把 NaN 原样返回**
//      （这是全文件唯一能吐出 NaN 的路径）；
//   ② 多点循环 ⇒ 含 NaN 的**段被静默跳过**，拿剩下的段算出**有限**距离：
//      实测 `[[NaN,0],[1,0],[1,1]]` 对点 (0.5,0.5) 返回 **0.5**
//      ⇒ **圈会在"本该不可命中的地方"被命中**（比"永远点不中"更坏：它是错命中，不是漏命中）。
//
// ⇒ 所以 T6 的**修法**（入口加非有限哨兵）是对的、照用；
//   但 T6 的**判据 7-A「回归旧实现 ⇒ 返回 null ⇒ 断言 ===B 变红」是恒真的**——
//   旧实现在这个用例里本就返回 B。**若照抄那条判据，钉子钉不住任何东西**（D4）。
//   能红的判据应当钉**上面 ①② 两条真实行为**。
//
// ⚠ 另：`polygonArea` 对含 NaN 的多边形返回 NaN，而 `NaN < bestArea` 恒 false
//   ⇒ 脏圈不会赢得"最具体"竞选。**这是巧合而非设计**，靠上面两条哨兵兜住。

