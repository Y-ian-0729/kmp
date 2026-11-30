/**
 * 阶段 3（2026-11-16）：把「整篇算一页」时期的老批注，迁到「一页一张纸」的新坐标上。
 *
 * ══ 为什么必须迁 ═══════════════════════════════════════════════════════
 * 阶段 1 之前，md / txt / docx 这类连续文档在阅读页里**整篇只算一页**
 * （`HTML_DOC_PAGE = 1`），页高就是整篇文章的高度（实测一份 md 是 22495px）。
 * 那时候批注里的 `y` 是"占**整篇文章高度**的比例"。
 *
 * 阶段 1A~1C 之后，同一份文档变成 N 张固定高度的纸，`y` 变成"占**一页高度**的比例"。
 * 同一个数值在新布局里含义完全变了：
 *
 *   老存档 `y = 0.85`（文章靠后位置）
 *   新布局第 1 页里 `0.85` = 第 1 页靠下的位置
 *
 * 不迁移的后果：用户以前在文末画的圈、贴的便签，全部挤到**第 1 页**里，
 * 而且看起来"位置全乱"——这是最难自证的一类 bug（数据没丢，但没一个在原来地方）。
 *
 * ══ 迁移怎么做 ═══════════════════════════════════════════════════════
 * 等价于把一个"横跨 N 页的长卷"剪成 N 段：
 *
 *   globalY = (t - 1 + localY) / N        （老坐标 → 第 t 页的局部坐标）
 *   t       = floor(globalY * N) + 1
 *   localY  = globalY * N - (t - 1)
 *
 * 笔迹是折线，可能跨页 ⇒ 必须**在页边界处切断**，切成两段分别放进相邻两页；
 * 其余对象（圈、文本框、图片、钉点）按**中心点**落在哪一页决定归属。
 *
 * ══ 为什么只能迁一次、以及怎么认出来 ══════════════════════════════════
 * 迁移后的坐标同样是合法的 `[0,1]`，从数值上**看不出**它迁过没有。再迁一次就是
 * 二次缩放，越迁越歪。所以 `AnnotPage.migratedFrom` 记一个"迁的时候文档有几页"，
 * `0` 表示"原生坐标、没迁过"。
 *
 * 还有一条判据必须同时成立：**这份文档在第 2 页及以后没有任何批注**。
 * 理由：1A~1C 期间用户可能已经在多页布局下写过第 1 页，那份是**页内坐标**，
 * 迁它反而会把它弄坏。而"只有第 1 页有批注"是"整篇一页"时期唯一的可能形状
 * （那时候根本不存在第 2 页）。
 *
 * 这两条加起来覆盖全部情形，代价是：如果用户在多页布局下只写过第 1 页、
 * 而更早的老批注也在第 1 页 —— 两者混在同一份 JSON 里分不开，此时按"老坐标"
 * 处理。这是本次迁移唯一无法自动分辨的角落，如实记在这里。
 */

import { studyAnnotList, studyAnnotLoad, studyAnnotSave } from '../ipc';
import type { AnnotPage, ImageBox, Lasso, Pin, Stroke, TextBox } from './annot-store';

/** 迁移结果（给调用方判断"要不要重挂墨迹层"）。 */
export interface PagedMigrateResult {
  /** 真的动过数据才 `true`。 */
  moved: boolean;
  /** 迁完以后有批注的页码（升序）。 */
  pages: number[];
  /** 被搬了多远的对象总数（笔迹段 + 圈 + 文本框 + 图片 + 钉点）。 */
  objects: number;
}

/** 什么都没迁（绝大多数情况：新文档、已经迁过、只有一页）。 */
const NONE: PagedMigrateResult = { moved: false, pages: [], objects: 0 };

/** 老布局（整篇一页）时期批注只能落在这一页上。 */
const LEGACY_PAGE = 1;

/** 把 0~1 的比值夹进合法区间（浮点乘法偶尔会给出 1.0000000000000002）。 */
function clamp01(v: number): number {
  if (!Number.isFinite(v)) return 0;
  return Math.min(1, Math.max(0, v));
}

/** 老坐标的 `y` ⇒ 落在第几页（1-based）。 */
function pageOf(globalY: number, totalPages: number): number {
  const t = Math.floor(clamp01(globalY) * totalPages) + 1;
  return Math.min(totalPages, Math.max(1, t));
}

/** 老坐标的 `y` ⇒ 该页内的局部 `y`。 */
function localY(globalY: number, page: number, totalPages: number): number {
  return clamp01(globalY * totalPages - (page - 1));
}

/**
 * 一条折线按页边界切成若干段。
 *
 * 每个顶点单独换算成「第几页 + 页内 y」，然后**按页号分组**：同一页的连续顶点
 * 归成一段。跨页时要**补一个边界点**，否则一段只剩一个端点 —— 实测后果是
 * "画的时候是一条斜线，迁完之后两页上各只有一个圆点"，用户会以为笔迹丢了一半。
 *
 * ⚠ 补点必须插值 x：两个相邻顶点 `(x0,y0)`（在第 `a` 页）与 `(x1,y1)`（在第 `b` 页）
 * 之间那条线穿过页边界的位置，其 x 不是 `x1`，而是按 y 的线性插值：
 *   `t = (boundaryGlobalY - y0) / (y1 - y0)`，`x = x0 + t*(x1-x0)`
 * 直接把 x1 拿来当边界点会让跨页的斜线在页脚拐一个直角。
 */
function splitStroke(s: Stroke, totalPages: number): Array<{ page: number; stroke: Stroke }> {
  const out: Array<{ page: number; stroke: Stroke }> = [];
  let curPage = 0;
  let curPts: [number, number][] = [];
  let curPress: number[] | undefined = s.pressures ? [] : undefined;
  const origId = s.id;

  const flush = () => {
    if (curPts.length === 0) return;
    const piece: Stroke = {
      ...s,
      points: curPts,
      ...(curPress && curPress.length === curPts.length ? { pressures: curPress } : {}),
    };
    // 切出来的段必须是**独立 id**，否则两页出现同 id 笔迹，
    // 橡皮按 id 删的时候会一删删两条。第一段沿用原 id（页 1 上最常见的情形）。
    if (curPage !== pageOf(s.points[0][1], totalPages)) {
      piece.id = `${origId}__p${curPage}`;
    }
    out.push({ page: curPage, stroke: piece });
    curPts = [];
    curPress = s.pressures ? [] : undefined;
  };

  for (let i = 0; i < s.points.length; i += 1) {
    const [x, y] = s.points[i];
    const p = pageOf(y, totalPages);

    if (p !== curPage) {
      // 换页了：先把"上一个点 → 边界"这段画完，再从"边界 → 这个点"开始新段。
      const prev = i > 0 ? s.points[i - 1] : null;
      if (prev && curPts.length > 0) {
        const [, py] = prev;
        const boundary = (p - 1) / totalPages; // 新页的顶边在全局坐标里的位置
        const denom = y - py;
        const t = Math.abs(denom) < 1e-9 ? 0.5 : Math.min(1, Math.max(0, (boundary - py) / denom));
        const bx = clamp01(prev[0] + t * (x - prev[0]));
        // 上一页的页底（局部 1）
        curPts.push([bx, 1]);
        if (curPress && s.pressures) curPress.push(s.pressures[i - 1] ?? 1);
        flush();
        curPage = p;
        // 这一页的页顶（局部 0）
        curPts.push([bx, 0]);
        if (curPress && s.pressures) curPress.push(s.pressures[i] ?? 1);
      } else {
        flush();
        curPage = p;
      }
    }
    if (curPage === 0) curPage = p;
    curPts.push([clamp01(x), localY(y, p, totalPages)]);
    if (curPress && s.pressures) curPress.push(s.pressures[i] ?? 1);
  }
  flush();
  return out;
}

/** 一个多边形（套索）按**重心**归属到某一页，并把每个顶点换算成页内坐标。 */
function moveLasso(l: Lasso, totalPages: number): { page: number; lasso: Lasso } {
  const pts = l.polygon;
  if (pts.length === 0) return { page: 1, lasso: l };
  const cy = pts.reduce((a, p) => a + p[1], 0) / pts.length;
  const page = pageOf(cy, totalPages);
  return {
    page,
    lasso: {
      ...l,
      polygon: pts.map(([x, y]) => [clamp01(x), localY(y, page, totalPages)] as [number, number]),
    },
  };
}

/**
 * 文本框：按**中心**归属。
 *
 * `y` 是框顶边，`h` 是相对页高的高度 ⇒ 中心 = `y + h/2`。迁到新页后不能只换 `y`：
 * 框可能整体落到页底之外，所以换完还要**夹回来**（保证整个框留在纸里）。
 * `anchor` / `dy` 原样保留 —— 它们是"贴在正文第几行"的语义，锚点查找本身是
 * 按页进行的（`findAnchorInDom(pageEl, ...)`），跨页不会找错。万一新页里找不到
 * 那句话，`resolveY` 会退回按比例定位，行为与老存档一致。
 */
function moveTextBox(b: TextBox, totalPages: number): { page: number; box: TextBox } {
  const center = b.y + b.h / 2;
  const page = pageOf(center, totalPages);
  let y = localY(b.y, page, totalPages);
  y = Math.min(y, Math.max(0, 1 - b.h));
  return { page, box: { ...b, y: clamp01(y) } };
}

/** 图片：按中心归属（`h` 不存，是按原图宽高比算的，所以不夹）。 */
function moveImage(b: ImageBox, totalPages: number): { page: number; box: ImageBox } {
  const page = pageOf(b.y, totalPages);
  return { page, box: { ...b, y: localY(b.y, page, totalPages) } };
}

/** 钉点：点对象，按自身 `y` 归属。 */
function movePin(p: Pin, totalPages: number): { page: number; pin: Pin } {
  const page = pageOf(p.y, totalPages);
  return { page, pin: { ...p, y: localY(p.y, page, totalPages) } };
}

/** 一页的五个数组，迁移时逐页累加。 */
interface Bucket {
  page: number;
  strokes: Stroke[];
  lassos: Lasso[];
  textboxes: TextBox[];
  images: ImageBox[];
  pins: Pin[];
}

function bucketFor(map: Map<number, Bucket>, page: number): Bucket {
  const hit = map.get(page);
  if (hit) return hit;
  const b: Bucket = { page, strokes: [], lassos: [], textboxes: [], images: [], pins: [] };
  map.set(page, b);
  return b;
}

/**
 * 把老布局的批注迁到 `totalPages` 张纸上。**幂等**：迁过就直接返回 `NONE`。
 *
 * 调用时机：成品页摆好、页数已知之后，且**用户还没开始画**之前。
 */
export async function migrateWholeDocAnnotation(
  docPath: string,
  totalPages: number,
): Promise<PagedMigrateResult> {
  if (totalPages <= 1) return NONE;

  // ① 只有第 1 页有批注，才可能是"整篇一页"时期的产物（那时候没有第 2 页）。
  //    ⚠ 判据是"第 2 页及以后**有内容**"，不是"文件存在"。
  //    实测踩过：迁移器自己写入过空白的第 2 页（`studyAnnotSave` 会建文件），
  //    若按"列表里出现第 2 页"判，第二次进来就永远拒绝迁移。
  const annotated = await studyAnnotList(docPath).catch(() => [] as number[]);
  const laterPages = annotated.filter((p) => p > LEGACY_PAGE);
  for (const p of laterPages) {
    let probe: AnnotPage | null = null;
    try {
      probe = JSON.parse(await studyAnnotLoad(docPath, p)) as AnnotPage;
    } catch {
      // 读坏的页不构成证据，跳过。
      probe = null;
    }
    if (!probe) continue;
    const busy =
      (probe.strokes?.length ?? 0) +
      (probe.lassos?.length ?? 0) +
      (probe.textboxes?.length ?? 0) +
      (probe.images?.length ?? 0) +
      (probe.pins?.length ?? 0);
    // 后面某一页真的有东西 ⇒ 这份文档在多页布局下被写过，坐标本来就是页内语义。
    if (busy > 0) return NONE;
  }
  if (!annotated.includes(LEGACY_PAGE)) {
    // 没有任何批注：什么都不用做（新文档 99% 走这条）。
    return NONE;
  }

  // ② 读第 1 页。`migratedFrom !== 0` ⇒ 已经迁过（或本来就是多页布局下写的）。
  let legacy: AnnotPage;
  try {
    legacy = JSON.parse(await studyAnnotLoad(docPath, LEGACY_PAGE)) as AnnotPage;
  } catch {
    // 读失败（文件坏了）就别动它 —— 宁可留着看得见的老数据，也不要写一半。
    return NONE;
  }
  if (typeof legacy.migratedFrom === 'number' && legacy.migratedFrom !== 0) return NONE;

  const total =
    legacy.strokes.length +
    legacy.lassos.length +
    legacy.textboxes.length +
    legacy.images.length +
    legacy.pins.length;
  if (total === 0) {
    // 空白页也盖个章：以后再打开就不用重复判断了。
    legacy.migratedFrom = totalPages;
    await studyAnnotSave(docPath, LEGACY_PAGE, JSON.stringify(legacy)).catch(() => 0);
    return NONE;
  }

  // ③ 分发。
  const buckets = new Map<number, Bucket>();
  let objects = 0;
  let movedAway = 0;

  for (const s of legacy.strokes) {
    for (const piece of splitStroke(s, totalPages)) {
      bucketFor(buckets, piece.page).strokes.push(piece.stroke);
      objects += 1;
      if (piece.page !== LEGACY_PAGE) movedAway += 1;
    }
  }
  for (const l of legacy.lassos) {
    const m = moveLasso(l, totalPages);
    bucketFor(buckets, m.page).lassos.push(m.lasso);
    objects += 1;
    if (m.page !== LEGACY_PAGE) movedAway += 1;
  }
  for (const b of legacy.textboxes) {
    const m = moveTextBox(b, totalPages);
    bucketFor(buckets, m.page).textboxes.push(m.box);
    objects += 1;
    if (m.page !== LEGACY_PAGE) movedAway += 1;
  }
  for (const b of legacy.images) {
    const m = moveImage(b, totalPages);
    bucketFor(buckets, m.page).images.push(m.box);
    objects += 1;
    if (m.page !== LEGACY_PAGE) movedAway += 1;
  }
  for (const p of legacy.pins) {
    const m = movePin(p, totalPages);
    bucketFor(buckets, m.page).pins.push(m.pin);
    objects += 1;
    if (m.page !== LEGACY_PAGE) movedAway += 1;
  }

  // ④ 落盘。第 1 页那份老存档必须**清空后覆盖**，否则老的整篇坐标还留着一份。
  legacy.strokes = [];
  legacy.lassos = [];
  legacy.textboxes = [];
  legacy.images = [];
  legacy.pins = [];
  legacy.migratedFrom = totalPages;

  const target = buckets.get(LEGACY_PAGE);
  if (target) {
    legacy.strokes = target.strokes;
    legacy.lassos = target.lassos;
    legacy.textboxes = target.textboxes;
    legacy.images = target.images;
    legacy.pins = target.pins;
  }
  await studyAnnotSave(docPath, LEGACY_PAGE, JSON.stringify(legacy));
  buckets.delete(LEGACY_PAGE);

  for (const b of buckets.values()) {
    let page: AnnotPage;
    try {
      page = JSON.parse(await studyAnnotLoad(docPath, b.page)) as AnnotPage;
    } catch {
      page = {
        schema: legacy.schema,
        docKey: legacy.docKey,
        page: b.page,
        updatedAt: 0,
        strokes: [],
        lassos: [],
        textboxes: [],
        images: [],
        pins: [],
        migratedFrom: 0,
      };
    }
    page.strokes = page.strokes.concat(b.strokes);
    page.lassos = page.lassos.concat(b.lassos);
    page.textboxes = page.textboxes.concat(b.textboxes);
    page.images = page.images.concat(b.images);
    page.pins = page.pins.concat(b.pins);
    page.migratedFrom = totalPages;
    await studyAnnotSave(docPath, b.page, JSON.stringify(page));
  }

  const pages = await studyAnnotList(docPath).catch(() => [LEGACY_PAGE]);
  return { moved: movedAway > 0 || objects > 0, pages, objects };
}
