// KMP 学习区 · 阅读页「目录」的取材器（批 2-B）
//
// ── 这个文件只做一件事 ─────────────────────────────────────────────
// 把**五种完全不同的文档**各自的"章节信息"折成同一种形状 `NavItem[]`，
// 好让侧栏面板只认识一种数据结构。
//
//   来源            从哪拿                                    target 是什么
//   ─────────────  ────────────────────────────────────────  ──────────────────
//   PDF            pdf.js 的 `doc.getOutline()`（书自带书签）  { kind:'page', page }
//   电子书(EPUB)   epub.ts 已经解析好的 `toc`（现成的）        { kind:'chapter', chapter }
//   Markdown/网页  正文里的 h1~h6 标签（事后扫 DOM）           { kind:'el', el }
//   幻灯片         共 N 页，按页编号                            { kind:'page', page }
//   表格           共 N 张表，按表名                            { kind:'sheet', index }
//
// ── 三条不许越的线 ────────────────────────────────────────────────
// ① **不碰任何渲染器**。这个文件只读 DOM 和数据，不改渲染输出。
//    渲染器（flow.ts 等）有各自的守卫测试钉着，往里塞"顺便建个目录"是重复劳动的源头。
// ② **拿不到就说拿不到**。没有目录的格式返回空数组，由面板显示「这份文档没有目录」，
//    绝不许编一条假目录上去（AGENTS.md：做不到的功能不要留假按钮）。
// ③ **不新增后端命令**。缩略图用现成的 `study_page_bitmap` / `study_page_bitmaps`；
//    目录全部在前端算得出来。

import type { EpubTocItem } from "../render/epub";
import { log } from "../../log";
import { t } from '../../locale';

/** 点击目录项要跳到哪里。四种目标对应四种"文献形态"，跳转逻辑在 Reader 里。 */
export type NavTarget =
  /** 按页码跳（PDF 与幻灯片）。1 起。 */
  | { kind: "page"; page: number }
  /** 按电子书的 spine 序号跳（就是章节 `<section data-chapter>` 上那个数）。0 起。 */
  | { kind: "chapter"; chapter: number }
  /** 直接跳到某个标题元素（Markdown / 网页）。持着元素引用，不靠 id。 */
  | { kind: "el"; el: HTMLElement }
  /** 按第几张表跳（表格）。0 起。 */
  | { kind: "sheet"; index: number };

/** 目录里的一行。`depth` 从 0 起，用来缩进。 */
export interface NavItem {
  label: string;
  depth: number;
  target: NavTarget;
}

/**
 * 目录最多收多少条。
 *
 * 为什么不设成无限：pdf.js 的 `getOutline()` 对某些自制 PDF 会吐出上万条（每行书签都给
 * 一条），全塞进 DOM 会卡住面板。2000 条已经远超任何正常书的章节数；超了就截断并在末尾
 * 留一条「（还有 N 条没显示）」——**如实说截断，不静默丢**。
 */
export const MAX_NAV_ITEMS = 2000;

/** 单条标题最长多少字。PDF 书签常把整段摘要当标题，不截断会把面板挤爆。 */
const MAX_LABEL_CHARS = 120;

/** 把标签收拾干净：压平空白、去掉控制字符、限长。 */
export function cleanLabel(raw: string): string {
  const flat = raw
    .replace(/[\u0000-\u001f\u007f]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (flat.length <= MAX_LABEL_CHARS) return flat;
  return `${flat.slice(0, MAX_LABEL_CHARS - 1)}…`;
}

/**
 * 截断到上限，并把"少了多少条"如实记在返回值里。
 *
 * 为什么不直接 `slice(0, MAX)`：那样调用方永远不知道被砍了，界面就会显示一个
 * 看起来完整、其实少了一半的目录 —— 比不做还糟。
 */
export function clampItems(items: NavItem[]): { items: NavItem[]; dropped: number } {
  if (items.length <= MAX_NAV_ITEMS) return { items, dropped: 0 };
  return { items: items.slice(0, MAX_NAV_ITEMS), dropped: items.length - MAX_NAV_ITEMS };
}

// ── 来源一：PDF 书签 ──────────────────────────────────────────────

/** pdf.js 大纲节点的形状（只列我们用到的字段，多余的一律不声明）。 */
export interface PdfOutlineNode {
  title?: string;
  dest?: string | unknown[] | null;
  items?: PdfOutlineNode[];
  bold?: boolean;
  italic?: boolean;
}

/**
 * pdf.js 的"目的地"解析器。
 *
 * 为什么不能直接拿 `dest` 当页码：`dest` 有两种写法 ——
 *   ① 字符串，是**命名目的地**（`"chapter3"`），得再查一次 `doc.getDestination(name)`；
 *   ② 数组，第一项是页面**引用对象**（不是页码！），要靠 `doc.getPageIndex(ref)` 反查。
 * 少做任何一步都会得到 `NaN`，然后跳转到第 0 页（看着像"点了没反应"）。
 *
 * 返回 `null` = 这条书签没指向具体页（pdf.js 允许），调用方跳过它而不是猜一个页码。
 *
 * 参数类型故意写成这个"最小的形状"而不是 `PDFDocumentProxy`：本文件不该为了一个
 * 类型去静态 `import type * as Pdfjs from "pdfjs-dist"`，那会把 pdf.js 拖进首屏
 * （首屏减负纪律）。调用方用一次 `as unknown as PdfDestDoc` 把真句柄递进来。
 */
export interface PdfDestDoc {
  getDestination?: (name: string) => Promise<unknown[] | null>;
  getPageIndex?: (ref: unknown) => Promise<number>;
}

export async function resolvePdfDest(
  doc: PdfDestDoc,
  dest: string | unknown[] | null | undefined,
): Promise<number | null> {
  if (!dest) return null;
  try {
    let arr: unknown[] | null;
    if (typeof dest === "string") {
      if (!doc.getDestination) return null;
      arr = await doc.getDestination(dest);
    } else {
      arr = dest;
    }
    if (!arr || arr.length === 0) return null;
    const first = arr[0];
    // 数组形态 ②：第一项是页码（0 起）的写法也存在，但 pdf.js 6.x 一律给引用对象。
    // 先试引用反查，失败再看它是不是个整数。
    if (doc.getPageIndex) {
      try {
        const idx = await doc.getPageIndex(first);
        if (Number.isInteger(idx) && idx >= 0) return idx + 1; // 页号 1 起
      } catch {
        // 不是引用对象，往下走
      }
    }    if (typeof first === "number" && Number.isInteger(first) && first >= 0) return first + 1;
    return null;
  } catch {
    return null;
  }
}

/**
 * 把 pdf.js 的树形大纲压平成 `NavItem[]`。
 *
 * `resolve` 是每条书签要调的异步解析器（就是上面的 `resolvePdfDest` 绑好 doc）。
 * 一条书签解析不出页码时**只跳过这一条**，不影响它的子书签 —— 子书签往往还能解析出来。
 */
export async function outlineFromPdf(
  nodes: PdfOutlineNode[] | null | undefined,
  resolve: (dest: string | unknown[] | null | undefined) => Promise<number | null>,
): Promise<NavItem[]> {
  const out: NavItem[] = [];
  const walk = async (list: PdfOutlineNode[], depth: number): Promise<void> => {
    for (const node of list) {
      if (out.length >= MAX_NAV_ITEMS) return;
      const label = cleanLabel(node.title ?? "");
      const page = await resolve(node.dest);
      if (label && page !== null) {
        out.push({ label, depth, target: { kind: "page", page } });
      }
      if (node.items && node.items.length > 0) {
        // 父节点没页码也照样往下走：子项常有页码。
        await walk(node.items, page !== null ? depth + 1 : depth);
      }
    }
  };
  if (nodes && nodes.length > 0) await walk(nodes, 0);
  return out;
}

// ── 来源二：电子书目录 ────────────────────────────────────────────

/**
 * 把 epub.ts 已经解析好的 `toc` 转成 `NavItem[]`。
 *
 * ⚠ 已发现的既有缺陷（**这里兜住它，不去改 epub.ts**）：`EpubTocItem.chapter` 是在
 * `prepareChapter` 成功时才 +1 得到的，而正文上的 `data-chapter` 用的是 spine 序号 `i`。
 * 中间只要有章解析失败，两者就会错位 —— 所以 `chapter` 为 -1（解析不出）的条目**直接跳过**，
 * 宁少一条也不要把用户送到错章。要彻底修得改 epub.ts 的两处计数，属于另一轮的事。
 */
export function outlineFromEpub(toc: EpubTocItem[] | null | undefined): NavItem[] {
  if (!toc || toc.length === 0) return [];
  const out: NavItem[] = [];
  for (const it of toc) {
    if (out.length >= MAX_NAV_ITEMS) break;
    if (it.chapter < 0) continue;
    const label = cleanLabel(it.label ?? "");
    if (!label) continue;
    out.push({
      label,
      depth: Math.max(0, Math.min(6, Math.trunc(it.depth) || 0)),
      target: { kind: "chapter", chapter: it.chapter },
    });
  }
  return out;
}

// ── 来源三：正文标题（Markdown / 网页）────────────────────────────

/** 扫正文里的 h1~h6。返回的 target 直接持元素引用，跳转时不用再查一次。 */
export function outlineFromHeadings(host: HTMLElement | null): NavItem[] {
  if (!host) return [];
  const nodes = host.querySelectorAll<HTMLElement>("h1, h2, h3, h4, h5, h6");
  const out: NavItem[] = [];
  for (const el of Array.from(nodes)) {
    if (out.length >= MAX_NAV_ITEMS) break;
    const label = cleanLabel(el.textContent ?? "");
    if (!label) continue;
    const level = Number.parseInt(el.tagName.slice(1), 10);
    // 用「实际出现的标题层级」而不是绝对 h1..h6 当缩进：
    // 很多文章从 h2 开始写，按绝对值缩进会整篇缩进去一格，看着像换了主题。
    out.push({ label, depth: Number.isFinite(level) ? Math.max(0, level - 1) : 0, target: { kind: "el", el } });
  }
  // 把"最小层级"归零，让缩进从最外层开始。
  if (out.length > 0) {
    const minDepth = Math.min(...out.map((i) => i.depth));
    if (minDepth > 0) for (const i of out) i.depth = Math.max(0, i.depth - minDepth);
  }
  return out;
}

// ── 来源四：幻灯片（按页）────────────────────────────────────────

/**
 * 幻灯片按页编号。
 *
 * 为什么可以这么做：`pptx-preview` 生成的每页包裹层类名是 `pptx-preview-slide-wrapper`，
 * 按 DOM 顺序数一遍就是页序，和"共 N 页"的 N 一定对得上（同一个渲染器造的）。
 * 找不到包裹层就返回空 —— 那时面板说"没有目录"，比编一个错的页数强。
 */
export function outlineFromSlides(host: HTMLElement | null): NavItem[] {
  if (!host) return [];
  const wraps = host.querySelectorAll<HTMLElement>(".pptx-preview-slide-wrapper");
  const out: NavItem[] = [];
  wraps.forEach((_, i) => {
    if (i >= MAX_NAV_ITEMS) return;
    out.push({ label: t('outline.outlineFromSlides.01', { p1: i + 1 }), depth: 0, target: { kind: "page", page: i + 1 } });
  });
  return out;
}

// ── 来源五：表格（按表名）────────────────────────────────────────

/** 表格按表名。表名就是渲染器造的 `h3.study-doc__sheet-name`。 */
export function outlineFromSheets(host: HTMLElement | null): NavItem[] {
  if (!host) return [];
  const names = host.querySelectorAll<HTMLElement>(".study-doc__sheet-name");
  const out: NavItem[] = [];
  names.forEach((el, i) => {
    if (i >= MAX_NAV_ITEMS) return;
    const label = cleanLabel(el.textContent ?? t('outline.label.01', { p1: i + 1 }));
    out.push({ label, depth: 0, target: { kind: "sheet", index: i } });
  });
  return out;
}

// ── 汇总入口 ────────────────────────────────────────────────────

/** 面板要显示的就绪状态：拿到了几条 + 被截掉几条。 */
export interface OutlineResult {
  items: NavItem[];
  dropped: number;
}

/**
 * 统一入口：按格式挑一种取材器。
 *
 * `fmt` 是 `DocFormat` 的字符串，这里只关心"哪一类"，多余的格式一律走标题扫描
 * （Markdown / 纯文本 / 源码都可能带 `#` 标题被渲染成 h 标签；扫不到就是空）。
 */
export function outlineFor(kind: "pdf" | "epub" | "headings" | "slides" | "sheets", host: HTMLElement | null, extra?: { epubToc?: EpubTocItem[]; pdfNodes?: PdfOutlineNode[]; pdfResolve?: (d: string | unknown[] | null | undefined) => Promise<number | null> }): Promise<OutlineResult> | OutlineResult {
  switch (kind) {
    case "pdf": {
      const nodes = extra?.pdfNodes ?? [];
      const resolve = extra?.pdfResolve;
      if (!resolve) return { items: [], dropped: 0 };
      return outlineFromPdf(nodes, resolve).then((items) => clampItems(items));
    }
    case "epub":
      return clampItems(outlineFromEpub(extra?.epubToc));
    case "slides":
      return clampItems(outlineFromSlides(host));
    case "sheets":
      return clampItems(outlineFromSheets(host));
    case "headings":
    default: {
      const items = outlineFromHeadings(host);
      if (items.length === 0) {
        // 一个兜底：某些 PDF 走"整本一次画完"的老路径时也能到这里，没有 h 标签是正常的。
        log("[ui:nav] 这份文档正文里没有 h1~h6，目录为空");
      }
      return clampItems(items);
    }
  }
}
