// KMP 学习区 · 手写批注**状态与持久化**（重构步骤 3）
//
// ── 这一层管什么 ────────────────────────────────────────────────────────
//   · 每页一份内存态 `{ strokes, lassos }`，`load(page)` 懒加载并缓存；
//   · **撤销栈**（笔迹与套索**共用一个栈** —— 步骤 4 的套索会往同一个栈里推）；
//   · **橡皮：按轨迹挖段**（命中测试：点到那一段的距离 < 橡皮半径）。
//     2026-11-14 批 6-④ 之前是"命中就整条删掉"，用户报「不要像现在这样是将一块
//     全部删去，而是用户擦多少去除多少」⇒ 现在把一条笔迹按命中的段切成若干段，
//     只去掉被抹到的那一段（见 `piecesFor`）。
//   · 任何修改后**立即落盘**（不做"稍后批量"—— 崩溃/切页会丢）。
//
// ── 坐标一律页内比例 `[0,1]`（含笔宽）──────────────────────────────────
// 页盒尺寸在打开后仍会被改写（`lazy.ts::paintImage`），像素坐标会失效；
// 比例坐标天然跟随，且**存的是唯一的真相**，缩放只影响渲染。
//
// ── 落盘是**整页覆盖**，不是增量日志 ────────────────────────────────────
// 一页的批注总量很小（几十条折线），整页覆盖最简单、也最不容易出"半个状态"。

import { studyAnnotLoad, studyAnnotSave } from '../ipc';
// A 系列 9a：折线距离只留一份实现（`hit.ts`）。`hit.ts` 对本文件只 `import type`
// ⇒ 编译后擦除 ⇒ 两者之间**没有运行时循环依赖**。
import { distanceToPolyline } from './hit';

/** 笔迹工具。橡皮是**操作**（整条擦除），不是一种落盘的 stroke。 */
export type InkTool = 'pen' | 'eraser';

/**
 * 真正会**落盘**的笔工具（`eraser` 不在其中）。
 *
 * 2026-11-14 批 4 新增 `marker`（荧光笔）：与 `pen` 的唯一区别是**半透明**，
 * 所以它必须落盘进 `Stroke.tool` —— 否则重开文档时荧光笔会被当成普通笔
 * 画成实心，用户的"我在书上划了重点"就变成了"我在书上糊了一片墨"。
 */
export type InkToolSaved = 'pen' | 'marker';

/** 一条笔迹。`points` 是页内比例折线（`x,y ∈ [0,1]`）。 */
export interface Stroke {
  id: string;
  /**
   * 这一笔是**哪种笔**。注意类型是 `InkToolSaved` 而不是 `InkTool` ——
   * 落盘的笔迹里永远不会出现 `eraser`（橡皮是操作，擦掉的是别人）。
   * 用宽类型 `InkTool` 的话，`s.tool === 'marker'` 在类型层面被当成"不可能"，
   * 而它恰恰是荧光笔回显的分支 —— 那种错编译器不拦、画面也不会报错，
   * 只会表现为"荧光笔重开之后变成实心普通笔"。
   */
  tool: InkToolSaved;
  color: string;
  /** 归一化笔宽：相对**页宽**的比例。 */
  width: number;
  points: [number, number][];
  /**
   * 每个采样点的**压力**（0..1，与 `points` **逐点对齐**）。可选。
   *
   * ── 为什么可选、且缺了不等于"没压力感" ─────────────────────────────────
   * 2026-11-14 之前写的笔迹没有这个字段（老存档、以及鼠标画的一切）。
   * 渲染侧的规矩是：**缺了就按"中等力"画**（见 `ink-layer.ts::segmentWidth`），
   * 症状等价于"这一笔没有粗细变化"，而不是"这一笔消失"或"变成最细"。
   *
   * ── 为什么存每点而不是存一个平均值 ──────────────────────────────────────
   * 粗细变化的全部价值就在**逐点**（用力按下变粗、提笔变细）。
   * 存平均值等于把这个功能做成"整条笔迹统一粗细"，白存。
   */
  pressures?: number[];
}

/** 一条套索（步骤 4 才产出；本步只保证模型/往返成立）。 */
export interface Lasso {
  id: string;
  polygon: [number, number][];
  createdAt: number;
  cardAnchor: string | null;
  cardCode: string | null;
}

/**
 * 一个**可编辑文本框**（2026-11-15 批 9 新增）。
 *
 * ── 为什么全是比例坐标（`x/y/w/h ∈ [0,1]`）──────────────────────────────
 * 和 `Stroke.points` 同一条理由：页盒尺寸在打开后还会被改写，用户还会缩放、
 * 进全屏。像素坐标在 130% 或全屏下就跑到别处去了；比例坐标天然跟随。
 * `w/h` 也是比例 ⇒ **框和纸一起放大**，文字跟着变，这才是"贴在纸上的便签"。
 *
 * ── 为什么 `style` 存 id 不存 CSS ────────────────────────────────────────
 * 存 CSS 的话，以后改配色，老框会永远停在旧配色上，而且表现为"只有老框怪"
 * ——最难查的一类差异。存 id 的话改样式表就全体生效。
 *
 * ── 为什么 `text` 是纯文本 ───────────────────────────────────────────────
 * 输入控件是 `textarea`（原生），里面本来就只可能是纯文本。存 HTML 会引入
 * "谁来净化"的问题，而本项目没有任何 HTML 净化设施。
 */
export interface TextBox {
  id: string;
  /** 左上角 x，相对**页宽**。 */
  x: number;
  /** 左上角 y，相对**页高**。 */
  y: number;
  /** 宽，相对**页宽**。 */
  w: number;
  /** 高，相对**页高**。 */
  h: number;
  /** 外观预设 id，见 `TEXTBOX_STYLES`。 */
  style: string;
  /** 内容（纯文本，可多行）。 */
  text: string;
  /**
   * 贴在正文的哪句话上（批 11 · 2026-11-15）。
   *
   * ── 为什么光有 `y` 不够（master 报"框位置闪动、和页面对不上"）──
   * `y` 是相对**页高**的比例。PDF 一页就是真的一页，比例稳定；但 md / txt /
   * docx 这类连续滚动文档**整篇只算一页**（`HTML_DOC_PAGE`），页高就是整篇
   * 文章的高度 —— 实测一份 md 是 22495px。于是 `y = 0.149` 表示"从文章顶
   * 往下 3352px"，而用户心里想的是"贴在这一段旁边"。文档高度一变（图片
   * 加载完、缩放、窗口变宽导致折行变化），同一个比例就落到别的段落上。
   *
   * 所以存一句**原文锚点**：定位时先按原文找回那一行，再按 `dy` 微调。
   * 空串 = 没取到锚点（PDF 页不需要，或准星落在空白上），此时退回纯比例 ——
   * 与老存档行为一致。
   */
  anchor: string;
  /**
   * 框顶边相对**锚点那一行**顶边的距离，单位是**页宽的比例**。
   *
   * 为什么用页宽当尺子：本项目所有"跟纸一起缩放的长度"都以页宽为准
   * （见 `overlay.ts` 里框高就是按页宽折算的）。用页高的话，连续滚动文档
   * 的页高有 2 万多像素，0.001 的误差就是 22px。
   */
  dy: number;
}

/**
 * 一张**可拖、可缩、可转的图片**（2026-11-15 批 9 新增）。
 *
 * ── 为什么只存 `file`（路径），不存图片字节 ─────────────────────────────
 * 一张 2MB 的图 base64 之后约 2.7MB，而这一页的 JSON 在拖一下、打一个字时
 * 都要**整份重写**（`save` 是原子写整个文件）。字节塞进来的话，等于每敲一个键
 * 就写几 MB —— 用不了几分钟就把磁盘写满，而且每次都可能卡半秒。
 * 图片走已有的内容寻址媒体目录（`study_root()/media/<sha1>.<ext>`），
 * 这里只记路径；显示时用 `studyMediaDataUrl(file)` 换成 data URL
 * （CSP 只允许 `self` + `data:`，`file://` 和 `blob:` 都用不了）。
 *
 * ── 为什么用**中心点**而不是左上角 ──────────────────────────────────────
 * 旋转是绕中心转的。存左上角的话，转 90° 之后整张图会甩出去一大截
 * （左上角不在旋转中心上）。用中心点 + 宽 + 角度，任何角度下位置都稳定。
 *
 * ── 为什么没有 `h` ──────────────────────────────────────────────────────
 * 高按**原图宽高比**算。存了 h 就等于允许把图拉扁/拉长，而"图片被拉变形"
 * 绝大多数是拖手柄时手滑，不是本意。要改形状应该是"裁切"功能的事。
 */
export interface ImageBox {
  id: string;
  /** 中心点 x，相对**页宽**。 */
  x: number;
  /** 中心点 y，相对**页高**。 */
  y: number;
  /** 宽，相对**页宽**。 */
  w: number;
  /** 旋转角（度，顺时针为正，`[-180, 180)`）。 */
  rot: number;
  /** 媒体文件绝对路径（`study_root()/media/<sha1>.<ext>`）。 */
  file: string;
}

/**
 * 一个标注钉点（2026-11-15 批 10）。与后端 `annot.rs::Pin` 逐字对齐。
 *
 * ── 为什么只有**一个坐标**，没有宽高 ────────────────────────────────────
 * 钉点是"指向某一处的标记"，不是"一块可以拉大缩小的区域"。它在屏幕上
 * 恒定约 24px（不随纸张倍率放大），因为缩小到 50% 时若跟着缩，它就小到
 * 点不中了 —— 标记点不中等于这个功能失效。
 *
 * ── `kind` 存 id 不存 CSS ──────────────────────────────────────────────
 * 与 `TextBox.style` 同一条纪律：以后改配色/换图标，老钉点也跟着新样式走。
 * 前端遇到不认识的 id 一律按 `dot` 画（见 `pin.ts`），不许报错 —— 否则
 * 以后加第四种样式会让老存档的钉点整个消失。
 */
export interface Pin {
  id: string;
  /** 中心点 x，相对**页宽**。 */
  x: number;
  /** 中心点 y，相对**页高**。 */
  y: number;
  /** 图标样式 id（`dot` / `flag` / `star`；未知值按 `dot` 画）。 */
  kind: string;
  /** 点开之后显示/编辑的那段文字（纯文本，可多行）。 */
  text: string;
}

/** 一页批注（与后端 `annot.rs::AnnotPage` 的线上形状逐字一致）。 */
export interface AnnotPage {
  schema: number;
  docKey: string;
  page: number;
  updatedAt: number;
  strokes: Stroke[];
  lassos: Lasso[];
  /**
   * 可编辑文本框（2026-11-15 批 9）。
   *
   * ⚠ 名字与后端 `annot.rs::AnnotPage::textboxes` **逐字对齐** —— 跨端对账
   * 判据 `annot_page_matches_ts_interface` 比的是字面键集，改一边不改另一边
   * 会当场红（这正是我们要的：不然它就是一个恒 `undefined` 的键，不报错、
   * 只是"文本框永远不显示"）。
   *
   * ⚠ 老存档里**没有**这个键。后端 `#[serde(default)]` 保证读出来是空数组，
   * 但前端 `load()` 还要再兜一层（见下方 `load` 里的 `normalizePage`）——
   * 因为自检夹具、手写 JSON、以及以后任何"绕过 Rust"的读法都可能缺这个键。
   */
  textboxes: TextBox[];
  /** 可拖可缩可转的图片（2026-11-15 批 9）。同上：名字与后端正字对齐。 */
  images: ImageBox[];
  /** 标注钉点（2026-11-15 批 10）。同上。 */
  pins: Pin[];
  /**
   * 这一页的坐标是不是**从"整篇算一页"的老布局迁移过来的**（阶段 3 · 2026-11-16）。
   *
   * 值是迁移时用的**页数**；`0` = 原生坐标，没迁移过。
   *
   * ⚠ 名字与后端 `annot.rs::AnnotPage::migrated_from` **逐字对齐**
   * （`#[serde(rename_all = "camelCase")]` ⇒ `migratedFrom`），跨端对账判据
   * `annot_page_matches_ts_interface` 比的是字面键集。
   *
   * ── 为什么需要它 ──────────────────────────────────────────────────────
   * 阶段 1 之前 md / txt / docx 整篇算一页，批注的 `y` 是"占整篇文章高度的比例"；
   * 阶段 1 之后同一份文档变成 N 张固定纸，同一个 `y` 变成"占一页的比例"。
   * 不迁移 ⇒ 文末的笔迹全挤到第 1 页顶部；迁两次 ⇒ 二次缩放，越迁越歪。
   * 而"要不要迁"**没法从坐标本身看出来**（迁移后仍是合法 `[0,1]`），
   * 所以必须留一个显式记号。`0` 是安全默认：老存档读出来就是这个值，
   * 表示"还没迁过"，迁移会跑一次然后写成真实页数。
   */
  migratedFrom: number;
}

/** 撤销栈里的一格：**某页**在某个操作**之前**的数组快照。 */
interface UndoEntry {
  page: number;
  strokes: Stroke[];
  lassos: Lasso[];
  textboxes: TextBox[];
  images: ImageBox[];
  pins: Pin[];
}

/** 深拷贝笔迹数组（撤销栈必须与实时状态**脱钩**，否则撤销时改的是同一个对象）。 */
export function cloneStrokes(src: Stroke[]): Stroke[] {
  return src.map((s) => {
    const out: Stroke = {
      ...s,
      points: s.points.map((p) => [p[0], p[1]] as [number, number]),
    };
    // 压力数组同样要拷 —— 只 `{...s}` 的话撤销栈里那条与实时的共用同一个数组，
    // 下一次落笔 push 进去会**同时改掉撤销快照**（症状：撤销后粗细变成最后一笔的样子）。
    if (s.pressures) out.pressures = s.pressures.slice();
    return out;
  });
}

function cloneLassos(src: Lasso[]): Lasso[] {
  return src.map((l) => ({ ...l, polygon: l.polygon.map((p) => [p[0], p[1]] as [number, number]) }));
}

/**
 * 深拷贝文本框数组（撤销栈必须与实时状态脱钩）。
 *
 * 这里**每个字段都是原始值**（数字 / 字符串），所以 `{ ...t }` 已经足够——
 * 不像 `Stroke` 那样要额外拷 `points` / `pressures` 两个数组。
 * 这条注释是给以后加字段的人看的：若哪天加了数组/对象字段，这里必须跟着改，
 * 否则撤销后改新框会**同时改掉撤销快照**。
 */
function cloneTextboxes(src: TextBox[]): TextBox[] {
  return src.map((t) => ({ ...t }));
}

/**
 * 深拷贝图片数组（撤销栈必须与实时状态脱钩）。
 *
 * 全部字段都是原始值（数字 / 字符串），所以 `{ ...i }` 足够。
 * 与 `cloneTextboxes` 同一条提醒：以后加数组/对象字段必须改这里。
 */
function cloneImages(src: ImageBox[]): ImageBox[] {
  return src.map((i) => ({ ...i }));
}

/** 深拷贝钉点数组（撤销栈必须与实时状态脱钩）。字段全是原始值，`{ ...p }` 足够。 */
function clonePins(src: Pin[]): Pin[] {
  return src.map((p) => ({ ...p }));
}

/**
 * 把后端读回来的页**补全**成完整的 `AnnotPage`。
 *
 * ── 为什么需要这一步 ─────────────────────────────────────────────────────
 * 老存档（2026-11-15 之前）的 JSON 里**没有** `textboxes`。后端虽然给字段加了
 * `#[serde(default)]`，但那只保证"Rust 侧反序列化不报错"；它把原文原样存回去时
 * 未必补键。更关键的是：**自检夹具、手工改的 JSON、以后任何绕过 Rust 的读法**
 * 都可能缺这个键。缺了的话 `page.textboxes.map(...)` 会抛
 * `Cannot read properties of undefined` ⇒ 用户看到"一进阅读页就白屏"，
 * 而根因是一个没被点到的空数组。
 *
 * ⇒ 一律在这里补成空数组，**下游代码可以无条件相信 `textboxes` 存在**。
 */
function normalizePage(p: AnnotPage): AnnotPage {
  if (!Array.isArray(p.textboxes)) p.textboxes = [];
  if (!Array.isArray(p.images)) p.images = [];
  if (!Array.isArray(p.pins)) p.pins = [];
  if (!Array.isArray(p.strokes)) p.strokes = [];
  if (!Array.isArray(p.lassos)) p.lassos = [];
  // ── 阶段 3（2026-11-16）：`migratedFrom` 同理 ─────────────────────────
  // 后端有 `#[serde(default)]`，但前端还可能读到"没经过 Rust 的 JSON"
  // （自检夹具、手改文件）。缺键时补 0 = "还没迁过"，迁移逻辑才会跑。
  if (typeof p.migratedFrom !== 'number' || !Number.isFinite(p.migratedFrom)) {
    p.migratedFrom = 0;
  }
  // ── 批 11（2026-11-15）：`anchor` / `dy` 是后加的字段 ────────────────────
  // 后端有 `#[serde(default)]`，但那**只保证 Rust 反序列化不报错**。前端这条
  // 路径还可能读到"根本没经过 Rust 的 JSON"（自检夹具、手工改的文件），
  // 缺这两个键时 `box.anchor.trim()` 会抛 TypeError —— 表现为"一进阅读页就白屏"。
  // 这里逐框补成空串 / 0，下游可以无条件相信它们存在。
  // 空串的语义是"没有锚点、按纯比例定位"，正是老存档该有的行为。
  for (const t of p.textboxes) {
    if (typeof t.anchor !== 'string') t.anchor = '';
    if (typeof t.dy !== 'number' || !Number.isFinite(t.dy)) t.dy = 0;
  }
  return p;
}

/**
 * 点到折线的距离（**页内比例**空间，不是像素）。
 *
 * ⚠ A 系列 9a：实现搬到了 `hit.ts::distanceToPolyline`（折线距离的**唯一**实现）——
 *   套索命中测试要用同一份逻辑，而"橡皮阈值"与"圈选命中阈值"各写一份**迟早分叉**
 *   （两者失效都是静默的：一个表现为"擦不掉"、一个表现为"点了没反应"）。
 *   这里只留一层委托，**语义一字未变**。
 */
export function distanceToStroke(s: Stroke, x: number, y: number): number {
  return distanceToPolyline(s.points, x, y);
}

/** 一整条笔迹被橡皮改完之后还要留下的碎片。 */
export interface StrokePiece {
  points: [number, number][];
  pressures?: number[];
}

/**
 * 把一条笔迹按「命中的**段**」切成若干段，返回**擦完之后还要留着**的那些段。
 *
 * ── 判据是"段"，不是"点"也不是"整条" ──────────────────────────────────
 * 笔迹是折线：`points[i]` 到 `points[i+1]` 之间是一条直线段。橡皮压在某个位置时，
 * 离它 `tol` 以内的**段**被抹掉，其余段原样留着 —— 这就是 master 要的
 * 「用户擦多少去除多少」。以"点"为判据的话，被抹到的那一点两侧会各留一根
 * 到擦除半径边上的悬空短线；以"整条"为判据就是改动之前"整条消失"的老毛病。
 *
 * ── 精度：一段（≈ 抽稀距离 2px），不是亚像素 ──────────────────────────
 * 落笔时 `THIN_PX` 已经把相邻点压到 2 个屏幕像素以内，所以"整段判、整段删"
 * 与"在段中间精确切开"的差别**不超过 2 个屏幕像素**；而精确切开要往折线里
 * 插新顶点、还要插值压力值，出错方式（压力数组与顶点错位一格）比它修掉的问题更糟。
 *
 * ── 含 NaN 的段永远**不会被抹掉** ──────────────────────────────────────
 * `distanceToPolyline` 对非有限输入返回 `+Infinity` ⇒ 比较恒 false ⇒ 这一段被判
 * "没被点到"而保留。方向是对的：**擦不掉的墨迹**比**凭空消失的墨迹**安全。
 */
export function piecesFor(
  points: readonly [number, number][],
  pressures: readonly number[] | undefined,
  x: number,
  y: number,
  tol: number,
): StrokePiece[] {
  if (points.length === 0) return [];
  const copyRange = (from: number, to: number): StrokePiece => {
    const piece: StrokePiece = {
      points: points.slice(from, to + 1).map((p) => [p[0], p[1]] as [number, number]),
    };
    // 压力必须与顶点**等长**才跟过去，否则第 k 个点会拿到第 k±n 个点的压力。
    if (pressures && pressures.length === points.length) {
      piece.pressures = pressures.slice(from, to + 1);
    }
    return piece;
  };
  if (points.length === 1) {
    const d = Math.hypot(x - points[0][0], y - points[0][1]);
    return d <= tol ? [] : [copyRange(0, 0)];
  }

  const segCount = points.length - 1;
  const erased: boolean[] = [];
  let anyErased = false;
  for (let i = 0; i < segCount; i += 1) {
    const hit = distanceToPolyline([points[i], points[i + 1]], x, y) <= tol;
    erased.push(hit);
    if (hit) anyErased = true;
  }
  // 一段都没命中 ⇒ 原样还回一条（调用方据此认出"这条没被碰过"）。
  if (!anyErased) return [copyRange(0, points.length - 1)];

  const out: StrokePiece[] = [];
  let runStart = -1;
  for (let i = 0; i < segCount; i += 1) {
    if (erased[i]) {
      // 连续保留段在 i-1 结束 ⇒ 顶点范围是 runStart..i。
      if (runStart >= 0) {
        out.push(copyRange(runStart, i));
        runStart = -1;
      }
    } else if (runStart < 0) {
      runStart = i;
    }
  }
  if (runStart >= 0) out.push(copyRange(runStart, segCount));
  return out;
}

/** 一次擦除动作的结果（给调用方判断"要不要重画 / 要不要提示"）。 */
export interface EraseResult {
  /** 真的改动了落盘内容才 `true`。 */
  changed: boolean;
  /** 被切开或整条抹掉的笔迹条数（被切开的也算 1 条）。 */
  carved: number;
  /** 一共抹掉了多少个顶点 —— 只有它 > 0 才说明墨迹真的少了。 */
  removedPoints: number;
}

/**
 * 一页批注的**内存态 + 落盘 + 撤销栈**。
 *
 * 生命周期：`new AnnotStore(docId)` →（懒加载）`load(page)` → 修改 → `flush(page)`。
 * 一个阅读页实例持有**一个** store（跨页共享撤销栈）。
 */
export class AnnotStore {
  private readonly cache = new Map<number, AnnotPage>();
  /** 撤销栈：笔迹、套索与文本框共用（栈顶 = 最后一次修改**之前**的快照）。 */
  private readonly undoStack: UndoEntry[] = [];
  /**
   * 每页一个"排队中的合并落盘"定时器（拖动 / 打字时用，见 `scheduleFlush`）。
   *
   * 值用 `number` 而不是 `Timeout` —— 本项目跑在 WebView2 里，`window.setTimeout`
   * 返回的确实是 number；用 DOM 类型名会让 `@types/node` 与 DOM 两套定义打架。
   */
  private readonly flushTimers = new Map<number, number>();
  private seq = 0;
  /**
   * 这份文档当前是几张纸（0 = 还不知道 / 不是分页布局）。
   *
   * ── 用途：给"新写的批注"盖章（阶段 3 · 2026-11-16）───────────────────
   * `AnnotPage.migratedFrom` 的语义是"这些坐标是按几张纸算的"。
   * 用户在**新版面**里画的东西必须当场盖章，否则下次打开时
   * `migrateWholeDocAnnotation` 会把它当成"整篇算一页"时期的老数据再迁一次
   * —— 那是二次缩放，越迁越歪，而且用户完全看不出发生了什么。
   *
   * 谁设置：`Reader.renderProductPages` 在成品页摆好、迁移跑完之后调
   * `setPagedTotal(n)`。只有成品页布局（一页一张纸）才需要盖章；
   * PDF 懒加载路径本来就是页内坐标，不用管。
   */
  private pagedTotal = 0;

  /**
   * 读盘失败、当前**只读降级**的页（R-ANNOT）。
   *
   * 存在的唯一目的：让 `flush()` 跳过它们。别拿它做别的判断 ——
   * 它是"这一页的磁盘内容可能是坏的"，不是"这一页没有批注"。
   */
  private degraded = new Set<number>();

  constructor(private readonly docId: string) {}

  /**
   * 告诉这个 store「这份文档现在是几张纸」。
   *
   * 非 0 之后，任何一页被 `flush` 落盘时都会盖上 `migratedFrom = pagedTotal`，
   * 表示"这页的坐标是按新版面算的，别当成整篇一页的老数据去迁移"。
   * 传 0 或负数等于关掉盖章。
   */
  setPagedTotal(total: number): void {
    this.pagedTotal = Number.isFinite(total) && total > 0 ? Math.round(total) : 0;
  }

  /**
   * 懒加载并缓存一页（不存在时后端给空模板）。
   *
   * ── 坏页只读降级（2026-11-24 第 2 轮评审 · R-ANNOT）───────────────────
   * 原来这里是裸的 `JSON.parse(raw)`：后端"文件不存在"会给空模板，
   * 但"**文件存在而内容坏了**"（断电写坏、外部编辑器改坏）会在这行抛异常，
   * 一路冒到阅读页 ⇒ **整页渲染失败**，而用户看到的只是"这一页打不开"。
   *
   * 现在的处理是**只读降级**，不是"拿空模板覆盖"：
   *   · 读不出来 ⇒ 记入 `degraded`，本次按空页渲染，不抛；
   *   · `flush()` 见到 `degraded` 直接跳过 —— 否则用户随手画一笔就会把
   *     **可能还能人工救回来的坏文件**用空页盖掉，那才是真丢数据。
   *   · 空页的 `docKey` 用已加载页的（同文档必然一致）；一个都没有就留空串，
   *     此时即使误触发落盘也会被后端 `annot.rs::save` 的 doc_key 校验挡下。
   */
  async load(page: number): Promise<AnnotPage> {
    const hit = this.cache.get(page);
    if (hit) return hit;
    let parsed: AnnotPage;
    try {
      const raw = await studyAnnotLoad(this.docId, page);
      parsed = normalizePage(JSON.parse(raw) as AnnotPage);
      this.degraded.delete(page);
    } catch (e) {
      this.degraded.add(page);
      // 留痕：控制台 + 一处可见的 warn，便于用户报障时说清是哪一页
      console.warn(`[annot] 第 ${page} 页批注读不出来，按空页只读显示（本次不写盘）：`, e);
      parsed = {
        schema: 1,
        docKey: this.lastDocKey(),
        page,
        updatedAt: 0,
        strokes: [],
        lassos: [],
        textboxes: [],
        images: [],
        pins: [],
        migratedFrom: 0,
      } as AnnotPage;
    }
    this.cache.set(page, parsed);
    return parsed;
  }

  /** 已加载页里任取一个 `docKey`（同一文档必然一致；一页都没加载过则为空串）。 */
  private lastDocKey(): string {
    for (const p of this.cache.values()) {
      if (typeof p.docKey === "string" && p.docKey !== "") return p.docKey;
    }
    return "";
  }

  /**
   * 丢掉某页的内存副本，**下次 `load` 真的重新读盘**。
   *
   * ── 为什么必须有它（2026-11-18 · 书内套索改全局圈选）────────────────────
   * 书里的痕迹以后由**外部**产生（全局圈选 Alt+1 → 后端写批注 → 界面补一条轨迹），
   * 不再走本 store 的 `addLasso`。而 `load` 是"缓存优先"的 ⇒ 不先丢掉旧副本，
   * 界面重进/重绘时读到的仍是**写之前**那一份（圈子看起来"没保存"）。
   * `reload` = 丢缓存 + 重新 load，调用方拿到的就是盘上最新的。
   *
   * ⚠ 只丢缓存，**不写盘、不入撤销栈** —— 它不是"恢复出厂"，是"以盘为准"。
   */
  async reload(page: number): Promise<AnnotPage> {
    this.cache.delete(page);
    return this.load(page);
  }

  /** 已加载页的**同步**读取（渲染重绘用；未加载返回 null）。 */
  cached(page: number): AnnotPage | null {
    return this.cache.get(page) ?? null;
  }

  /** 当前已加载页的笔迹（未加载 ⇒ 空数组，调用方应先 `load`）。 */
  strokes(page: number): Stroke[] {
    return this.cache.get(page)?.strokes ?? [];
  }

  /** 当前已加载页的套索（未加载 ⇒ 空数组，调用方应先 `load`）。 */
  lassos(page: number): Lasso[] {
    return this.cache.get(page)?.lassos ?? [];
  }

  /** 当前已加载页的文本框（未加载 ⇒ 空数组，调用方应先 `load`）。 */
  textboxes(page: number): TextBox[] {
    return this.cache.get(page)?.textboxes ?? [];
  }

  /** 当前已加载页的图片（未加载 ⇒ 空数组，调用方应先 `load`）。 */
  images(page: number): ImageBox[] {
    return this.cache.get(page)?.images ?? [];
  }

  /** 当前已加载页的钉点（未加载 ⇒ 空数组，调用方应先 `load`）。 */
  pins(page: number): Pin[] {
    return this.cache.get(page)?.pins ?? [];
  }

  canUndo(): boolean {
    return this.undoStack.length > 0;
  }

  /** 撤销一格（弹最后一条操作 + 立即落盘）。返回是否真的撤销了。 */
  async undo(): Promise<boolean> {
    const snap = this.undoStack.pop();
    if (!snap) return false;
    const page = await this.load(snap.page);
    page.strokes = snap.strokes;
    page.lassos = snap.lassos;
    page.textboxes = snap.textboxes;
    page.images = snap.images;
    page.pins = snap.pins;
    await this.flush(snap.page);
    return true;
  }

  private snapshot(page: number): void {
    const p = this.cache.get(page);
    if (!p) return;
    this.undoStack.push({
      page,
      strokes: cloneStrokes(p.strokes),
      lassos: cloneLassos(p.lassos),
      textboxes: cloneTextboxes(p.textboxes),
      images: cloneImages(p.images),
      pins: clonePins(p.pins),
    });
  }

  private newId(prefix: string): string {
    this.seq += 1;
    return `${prefix}_${Date.now().toString(36)}_${this.seq.toString(36)}`;
  }

  /** 追加一条笔迹（推入撤销栈 + 立即落盘）。返回新笔迹的 id。 */
  async addStroke(
    page: number,
    points: [number, number][],
    opts: { color?: string; width?: number; tool?: InkToolSaved; pressures?: number[] } = {},
  ): Promise<string> {
    const p = await this.load(page);
    this.snapshot(page);
    const s: Stroke = {
      id: this.newId('s'),
      tool: opts.tool ?? 'pen',
      color: opts.color ?? '#111827',
      width: opts.width ?? 0.004,
      points: points.map((q) => [q[0], q[1]] as [number, number]),
    };
    // 压力数组必须与 `points` **等长**才收 —— 长度对不上的唯一后果是"粗细和位置错位"
    // （第 5 个点用第 3 个点的压力），而画面看起来只是"这一笔怪怪的"，查不出来。
    if (opts.pressures && opts.pressures.length === s.points.length) {
      s.pressures = opts.pressures.slice();
    }
    p.strokes = [...p.strokes, s];
    await this.flush(page);
    return s.id;
  }

  /** 追加一条套索（步骤 4 用；本步先接好链路与撤销）。 */
  async addLasso(page: number, polygon: [number, number][]): Promise<string> {
    const p = await this.load(page);
    this.snapshot(page);
    const l: Lasso = {
      id: this.newId('l'),
      polygon: polygon.map((q) => [q[0], q[1]] as [number, number]),
      createdAt: Date.now(),
      cardAnchor: null,
      cardCode: null,
    };
    p.lassos = [...p.lassos, l];
    await this.flush(page);
    return l.id;
  }

  /**
   * 出卡后把卡片身份**回填**到该套索（重构步骤 4）。
   *
   * ── 为什么不入撤销栈 ──────────────────────────────────────────────────
   * 回填的是"这条圈选产生了哪张卡"的元数据，不是用户的一次编辑动作 ——
   * 撤销该退掉的是**圈选本身**（那一步已在 `addLasso` 里快照过）。
   * 若这里也压栈，撤销一次会先弹掉"回填"这次快照，用户看到的却是"圈没消失"
   * （第一次撤销没反应），第二次才真的撤销。
   *
   * `cardAnchor` 必须是**后端回传**的那个键（见 `annot-store.ts` 顶部与 `ExplainCard.anchor`）。
   */
  async setLassoCard(
    page: number,
    id: string,
    cardAnchor: string | null,
    cardCode: string | null,
  ): Promise<void> {
    const p = await this.load(page);
    const l = p.lassos.find((x) => x.id === id);
    if (!l) return;
    l.cardAnchor = cardAnchor;
    l.cardCode = cardCode;
    await this.flush(page);
  }

  /**
   * 删掉一条套索（区域菜单的「删除圈选」，A 系列 9d 接线）。
   *
   * ── 为什么**入撤销栈**（与 `setLassoCard` 正相反）─────────────────────
   * 这是一次**用户编辑动作** —— 删笔迹与删圈本该对称。不入栈的话用户误删一个圈
   * `Ctrl+Z` 救不回来。`setLassoCard` 入不了栈是因为它是"卡片身份"的元数据回填，
   * 不是编辑动作（见它的注释）。
   *
   * ── 为什么只删**圈**，绝不碰**卡片** ────────────────────────────────
   * 卡片是 **LLM 产物、不可再生**；圈是 **UI 标记、随手可再生**。
   * 用可再生的东西去销毁不可再生的东西，方向反了。
   * 而且后端 L1 位置键按 `region_anchor_id_poly(doc, page, poly)` 命中
   * ⇒ **重圈同一区域会直接拿回同一张卡、不产生新卡** ⇒ 删圈是**完全可逆**的。
   * （方案 `_9_方案_圈选永久固定与区域菜单.md` §3-Q1 推荐 A。）
   *
   * @returns 真的删掉了才 `true`（id 不在本页时 `false`，调用方据此提示"圈已不在"）
   */
  async removeLasso(page: number, id: string): Promise<boolean> {
    const p = await this.load(page);
    if (!p.lassos.some((x) => x.id === id)) return false;
    this.snapshot(page);
    p.lassos = p.lassos.filter((x) => x.id !== id);
    await this.flush(page);
    return true;
  }

  /**
   * 橡皮：把落在擦除半径里的**那一段**挖掉，其余原样留着（master 2026-11-14 第 4 条）。
   *
   * ── 为什么一次擦**所有**被压到的笔迹，而不是只擦最上面一条 ──────────────
   * 老实现只处理最靠上的一条（`splice` 掉就 `return`），那是"整条删除"时代的
   * 副产品：反正点到一条就够了。改成挖段之后，一次按压抹掉的墨迹量很小，
   * 若还只擦一条，用户在两条笔迹交叉处来回擦会看到"只掉上面那根"——
   * 而真实橡皮压在纸上时两根都少一块。
   *
   * ── 为什么按「整段」切，而不是在段中间精确断开 ────────────────────────
   * 见 `piecesFor` 的注释：精度差 ≤ 2 个屏幕像素（落笔抽稀就是 2px），
   * 而精确断开要插新顶点、插值压力，出错方式是"压力数组与顶点错位一格"
   * ——比它修掉的问题更糟。
   *
   * ── 返回 `EraseResult` 而不是被删的那条 ────────────────────────────────
   * 挖段之后"被删的那一条"这个概念就不存在了：可能只剩半条、可能被切成两段、
   * 也可能刚好整条消失。调用方真正要知道的是**有没有变化**（要不要重画）
   * 和**抹掉了多少**（要不要给用户提示）。
   */
  async eraseAt(page: number, x: number, y: number, tol: number): Promise<EraseResult> {
    const p = await this.load(page);
    const next: Stroke[] = [];
    let carved = 0;
    let removedPoints = 0;

    for (const s of p.strokes) {
      const pieces = piecesFor(s.points, s.pressures, x, y, tol);
      const keptPoints = pieces.reduce((a, one) => a + one.points.length, 0);
      // 没碰到的那些段拼回来正好是原顶点数 ⇒ 这条笔迹一像素都没少，原样还回。
      if (pieces.length === 1 && keptPoints === s.points.length) {
        next.push(s);
        continue;
      }
      carved += 1;
      removedPoints += s.points.length - keptPoints;
      // 第一段沿用原 id（撤销栈、卡片回填、外部引用都按 id 认这条线）；
      // 之后各段是新出现的线，必须拿新 id，否则同一页里两条笔迹同 id，
      // 后续任何"按 id 找一条"的逻辑（包括本文件的 `removeLasso` 同款写法）会认错。
      pieces.forEach((one, idx) => {
        next.push({
          id: idx === 0 ? s.id : this.newId('s'),
          tool: s.tool,
          color: s.color,
          width: s.width,
          points: one.points,
          ...(one.pressures ? { pressures: one.pressures } : {}),
        });
      });
    }

    if (carved === 0) return { changed: false, carved: 0, removedPoints: 0 };
    this.snapshot(page);
    p.strokes = next;
    await this.flush(page);
    return { changed: true, carved, removedPoints };
  }

  /**
   * 清空一页（自检夹具重置用；**不入撤销栈**）。
   */
  async resetPage(page: number): Promise<void> {
    const p = await this.load(page);
    p.strokes = [];
    p.lassos = [];
    p.textboxes = [];
    p.images = [];
    p.pins = [];
    await this.flush(page);
  }

  // ────────────── 可编辑文本框（2026-11-15 批 9）──────────────────────────

  /**
   * 显式打一个撤销点（把某页现在的样子压进撤销栈）。
   *
   * ── 为什么文本框的"改"不自动压栈 ────────────────────────────────────────
   * 笔迹是"一次落笔 = 一次操作"，天然有边界；文本框不是：拖动时每帧都在改
   * `x/y`，打字时每敲一个字都在改 `text`。若每次改动都压栈，用户按一次
   * `Ctrl+Z` 只会把框挪回去 1 像素，或只撤回一个字 —— 看起来像"撤销坏了"。
   * ⇒ 撤销点的边界由**交互层**决定（开始拖动 / 进入编辑各打一个），
   *   拖动中的每一帧、打字中的每个字符都只改数据、不压栈。
   */
  markUndoPoint(page: number): void {
    this.snapshot(page);
  }

  /**
   * 放一个新文本框。返回它的 id。
   *
   * 空文本是合法状态（刚放下的空框），调用方负责随后让用户开始输入。
   */
  async addTextbox(page: number, box: Omit<TextBox, 'id'>): Promise<string> {
    const p = await this.load(page);
    this.snapshot(page);
    const t: TextBox = {
      id: this.newId('t'),
      x: box.x,
      y: box.y,
      w: box.w,
      h: box.h,
      style: box.style,
      text: box.text,
      anchor: box.anchor,
      dy: box.dy,
    };
    p.textboxes = [...p.textboxes, t];
    await this.flush(page);
    return t.id;
  }

  /**
   * 改一个文本框（位置 / 尺寸 / 外观 / 内容都用这一个入口）。
   *
   * @param patch 只给要改的字段。
   * @param opts `snapshot` 为真时先压一个撤销点（默认**否** —— 见 `markUndoPoint`）；
   *             `flush` 为假时只改内存、由调用方在动作结束时 `flush`（拖动/打字用，
   *             避免每帧都写一次盘）。
   * @returns 找到并改了就 `true`（id 不在本页 ⇒ `false`，不静默造一个）。
   */
  async updateTextbox(
    page: number,
    id: string,
    patch: Partial<Omit<TextBox, 'id'>>,
    opts: { snapshot?: boolean; flush?: boolean } = {},
  ): Promise<boolean> {
    const p = await this.load(page);
    const t = p.textboxes.find((x) => x.id === id);
    if (!t) return false;
    if (opts.snapshot) this.snapshot(page);
    if (patch.x !== undefined) t.x = patch.x;
    if (patch.y !== undefined) t.y = patch.y;
    if (patch.w !== undefined) t.w = patch.w;
    if (patch.h !== undefined) t.h = patch.h;
    if (patch.style !== undefined) t.style = patch.style;
    if (patch.text !== undefined) t.text = patch.text;
    if (patch.anchor !== undefined) t.anchor = patch.anchor;
    if (patch.dy !== undefined) t.dy = patch.dy;
    if (opts.flush === false) this.scheduleFlush(page);
    else await this.flush(page);
    return true;
  }

  /** 删一个文本框（**入撤销栈** —— 与删笔迹、删圈对称，误删能救回来）。 */
  async removeTextbox(page: number, id: string): Promise<boolean> {
    const p = await this.load(page);
    if (!p.textboxes.some((x) => x.id === id)) return false;
    this.snapshot(page);
    p.textboxes = p.textboxes.filter((x) => x.id !== id);
    await this.flush(page);
    return true;
  }

  /**
   * 放一张图片。返回它的 id。
   *
   * 与 `addTextbox` 同一套纪律（先 `snapshot` 再改，改动即入撤销栈）。
   * 这里**不**校验 `file` 是否存在：文件可能被用户从磁盘上删掉，
   * 那张图就显示成"加载失败"，但记录本身不该因此消失
   * （静默删除记录 = 用户按撤销时连记录都回来了、图却永远没了）。
   */
  async addImage(page: number, box: Omit<ImageBox, 'id'>): Promise<string> {
    const p = await this.load(page);
    this.snapshot(page);
    const i: ImageBox = {
      id: this.newId('i'),
      x: box.x,
      y: box.y,
      w: box.w,
      rot: box.rot,
      file: box.file,
    };
    p.images.push(i);
    await this.flush(page);
    return i.id;
  }

  /**
   * 改一张图片的几何（拖动每帧、缩放每帧都会调）。
   *
   * `opts.snapshot` 只在**一次手势开始时**传 `true`，之后传 `false` ——
   * 否则拖一次会往撤销栈里压 60 格，用户按一次撤销只挪回 1 像素。
   */
  async updateImage(
    page: number,
    id: string,
    patch: Partial<Omit<ImageBox, 'id'>>,
    opts: { snapshot?: boolean; flush?: boolean } = {},
  ): Promise<boolean> {
    const p = await this.load(page);
    const i = p.images.find((x) => x.id === id);
    if (!i) return false;
    if (opts.snapshot) this.snapshot(page);
    if (patch.x !== undefined) i.x = patch.x;
    if (patch.y !== undefined) i.y = patch.y;
    if (patch.w !== undefined) i.w = patch.w;
    if (patch.rot !== undefined) i.rot = patch.rot;
    if (patch.file !== undefined) i.file = patch.file;
    if (opts.flush === false) this.scheduleFlush(page);
    else await this.flush(page);
    return true;
  }

  /** 删一张图片（**入撤销栈**；不删磁盘上的媒体文件，别的页可能还在用）。 */
  async removeImage(page: number, id: string): Promise<boolean> {
    const p = await this.load(page);
    if (!p.images.some((x) => x.id === id)) return false;
    this.snapshot(page);
    p.images = p.images.filter((x) => x.id !== id);
    await this.flush(page);
    return true;
  }

  // ────────────── 标注钉点（2026-11-15 批 10）────────────────────────────

  /**
   * 新增一个钉点（**入撤销栈** + 立即落盘）。返回新钉点的 id。
   *
   * 与文本框一样接受空 `text` —— 用户常常先放个记号，回头再写。
   */
  async addPin(page: number, pin: Omit<Pin, 'id'>): Promise<string> {
    const p = await this.load(page);
    this.snapshot(page);
    const id = this.newId('p');
    p.pins.push({ ...pin, id });
    await this.flush(page);
    return id;
  }

  /**
   * 改一个钉点（坐标 / 样式 / 内容）。
   *
   * `opts.snapshot` 才压栈：拖动时每帧改 `x/y`，不能每帧都压栈
   * （否则一次 Ctrl+Z 只挪回 1 像素，看起来像撤销坏了）。
   * `opts.flush === false` 时走 250ms 合并落盘（拖动中用）。
   *
   * 找不到 id ⇒ 返回 `false`，**不静默造一个** —— 静默补建会让拖动中的
   * 一次误命中"复活"一个已被删掉的钉点。
   */
  async updatePin(
    page: number,
    id: string,
    patch: Partial<Omit<Pin, 'id'>>,
    opts: { snapshot?: boolean; flush?: boolean } = {}
  ): Promise<boolean> {
    const p = await this.load(page);
    const pin = p.pins.find((x) => x.id === id);
    if (!pin) return false;
    if (opts.snapshot) this.snapshot(page);
    if (patch.x !== undefined) pin.x = patch.x;
    if (patch.y !== undefined) pin.y = patch.y;
    if (patch.kind !== undefined) pin.kind = patch.kind;
    if (patch.text !== undefined) pin.text = patch.text;
    if (opts.flush === false) this.scheduleFlush(page);
    else await this.flush(page);
    return true;
  }

  /** 删一个钉点（**入撤销栈**）。不存在 ⇒ `false`（不压栈，免得撤销栈里多一格空操作）。 */
  async removePin(page: number, id: string): Promise<boolean> {
    const p = await this.load(page);
    if (!p.pins.some((x) => x.id === id)) return false;
    this.snapshot(page);
    p.pins = p.pins.filter((x) => x.id !== id);
    await this.flush(page);
    return true;
  }

  /**
   * 合并 250ms 内的高频落盘（拖动 / 打字用）。
   *
   * ── 为什么需要它 ────────────────────────────────────────────────────────
   * 拖动时 `pointermove` 每帧都改 `x/y`（约 60 次/秒），打字时每个字符改一次
   * `text`。每次都 `flush` 意味着每秒写 60 次盘、每次都要 `JSON.stringify`
   * 整页 —— 在 699 页的大文档里这不是"稍慢"，是**明显卡**。
   * 合并后最多每 250ms 写一次，而用户松手/退出编辑时调用方还会再显式
   * `flush` 一次，所以**不会丢**（最坏情况是崩溃时丢最近 250ms 的挪动）。
   */
  private scheduleFlush(page: number): void {
    const old = this.flushTimers.get(page);
    if (old !== undefined) window.clearTimeout(old);
    const timer = window.setTimeout(() => {
      this.flushTimers.delete(page);
      void this.flush(page);
    }, 250);
    this.flushTimers.set(page, timer);
  }

  /** 立即把某页排队中的合并落盘写掉（退出编辑 / 松手 / 卸载时用）。 */
  async flushNow(page: number): Promise<void> {
    const old = this.flushTimers.get(page);
    if (old !== undefined) {
      window.clearTimeout(old);
      this.flushTimers.delete(page);
    }
    await this.flush(page);
  }

  /** 整页覆盖落盘。 */
  async flush(page: number): Promise<void> {
    const p = this.cache.get(page);
    if (!p) return;
    // 坏页只读降级（R-ANNOT）：读不出来的那一页不许被空页覆盖 —— 见 `load` 的注释。
    if (this.degraded.has(page)) return;
    // ── 阶段 3（2026-11-16）：给新写的批注盖章 ──────────────────────────
    // 只补"还没盖过"的（值为 0）。已经盖过的（老数据迁移时写的真实页数）
    // **绝不能覆盖** —— 那份记录说明"这页是从整篇一页迁过来的"，
    // 覆盖成当前页数会让下一次迁移判据失效。
    if (p.migratedFrom === 0 && this.pagedTotal > 0) {
      p.migratedFrom = this.pagedTotal;
    }
    p.updatedAt = Date.now();
    await studyAnnotSave(this.docId, page, JSON.stringify(p));
  }
}
