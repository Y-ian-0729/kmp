// KMP 学习区 · HTML 渲染路径的**套索内容类型分流**（重构步骤 6 · 计划 §3.1b）
//
// ── 这个文件解决什么问题 ────────────────────────────────────────────────
// PDF 的套索有"整页像素"可裁；而 md/txt/html/docx 走的是 HTML 渲染（连续容器、
// **没有页盒、没有像素**）。master 已拍板：HTML 格式**保留渲染**（不转位图），
// 套索改为**按内容类型分流**，取"能回答的东西"：
//
//   | 圈内是什么 | 取什么                                            |
//   |-----------|--------------------------------------------------|
//   | 文字       | `caretPositionFromPoint` + `Range` 取文本          |
//   | 公式       | KaTeX 的 `<annotation encoding="application/x-tex">` |
//   |           | ⇒ **原始 LaTeX 源码**（比"位图+视觉模型猜"更准）     |
//   | 图片       | `<img src>` 的字节（docx 已是 `data:` URL）         |
//   | SVG        | 前端画到 canvas 再 `toDataURL` 转 PNG              |
//
// ── 为什么"取公式源码"成立（依赖链，已核实）────────────────────────────
// `flow.ts` 用的 `renderMarkdown`（`app/markdown.ts` 唯一实例）走 `@vscode/
// markdown-it-katex`，插件**没传 `output`** ⇒ KaTeX 默认 `htmlAndMathml`
// ⇒ 输出里带 `<annotation encoding="application/x-tex">`，里面就是源码。
//
// ⚠ SVG→PNG 是**格式转换**、不是裁剪，不违反"裁剪只在 Rust 做一次"的不变量。
// ⚠ 本文件产出的是一张**载荷**（文字 / 裸 base64），不做任何裁剪。
// ⚠ 不产生任何文本节点、不使用 `.study-doc__canvas`（两条铁律）——
//    这里唯一建的 canvas 是**离屏**的（从不 append 进文档）。

/** 圈内内容类型（分流结果）。 */
import { t } from '../../locale';

export type HtmlLassoKind = "text" | "formula" | "image" | "svg";

/** 分流取到的**载荷**（恰好一个：`htmlText` 或 `htmlImageB64`）。 */
export interface HtmlLassoPayload {
  kind: HtmlLassoKind;
  /** 文字或公式（公式这里是 **LaTeX 源码**）。 */
  htmlText?: string;
  /** 图片字节（**裸 base64**，不含 `data:...;base64,` 前缀）。 */
  htmlImageB64?: string;
  /** 命中的元素摘要（自检回填用，不参与答案）。 */
  hit: string;
  /** 载荷摘要（自检回填用，不参与答案）。 */
  preview: string;
}

/** 点在多边形内（射线法，顶点为 client 坐标）。 */
export function pointInPolygon(pt: [number, number], poly: [number, number][]): boolean {
  const [x, y] = pt;
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i, i += 1) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    const intersect = yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi;
    if (intersect) inside = !inside;
  }
  return inside;
}

/** 元素摘要（`tag.cls#n`，便于自检输出可读）。 */
function describe(el: Element): string {
  const cls = String((el as HTMLElement).className ?? "").split(/\s+/).filter(Boolean).slice(0, 2).join(".");
  return el.localName + (cls ? `.${cls}` : "");
}

/** 元素外接矩形的中心是否落在多边形内。 */
function centerInside(el: Element, poly: [number, number][]): boolean {
  const r = el.getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return false;
  return pointInPolygon([r.left + r.width / 2, r.top + r.height / 2], poly);
}

/** 把「容器内比例 `[0,1]`」的多边形换算成 viewport(client) 坐标。 */
export function polygonToClient(
  root: HTMLElement,
  polygon: [number, number][],
): [number, number][] {
  const r = root.getBoundingClientRect();
  return polygon.map(([x, y]) => [r.left + x * r.width, r.top + y * r.height]);
}

/**
 * 文字分流：`caretPositionFromPoint` 定位 + `Range` 取文本。
 *
 * 为什么两步都要：
 *   · `caretPositionFromPoint` 回答"套索中心那一处是哪个文字节点"（锚），
 *     —— 它也是"圈到的东西确实是一段文字"的证据；
 *   · 只取那个字符显然不够，于是再用**落在多边形内的全部文字节点**的第一到最后一个
 *     造一个 `Range`，`toString()` 得到连续文本。
 * 两者都不成立时返回空串（调用方据此退化）。
 */
function extractTextInPolygon(root: HTMLElement, poly: [number, number][]): string {
  const nodes: Text[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let n: Node | null = walker.nextNode();
  while (n) {
    const t = n as Text;
    if (t.data.trim() !== "") {
      const range = document.createRange();
      range.selectNodeContents(t);
      const rects = Array.from(range.getClientRects());
      const hit = rects.some((rc) => {
        if (rc.width <= 0 || rc.height <= 0) return false;
        if (pointInPolygon([rc.left + rc.width / 2, rc.top + rc.height / 2], poly)) return true;
        for (const c of [
          [rc.left, rc.top],
          [rc.right, rc.top],
          [rc.left, rc.bottom],
          [rc.right, rc.bottom],
        ] as [number, number][]) {
          if (pointInPolygon(c, poly)) return true;
        }
        return false;
      });
      if (hit) nodes.push(t);
    }
    n = walker.nextNode();
  }
  if (nodes.length === 0) return "";
  const range = document.createRange();
  range.setStart(nodes[0], 0);
  range.setEnd(nodes[nodes.length - 1], nodes[nodes.length - 1].length);
  return (range.toString() ?? "").replace(/\s+/g, " ").trim();
}

/** SVG → PNG（前端格式转换），返回裸 base64；失败返回空串（调用方退化）。 */
async function svgToPngB64(svg: Element): Promise<string> {
  const r = svg.getBoundingClientRect();
  const w = Math.max(1, Math.round(r.width));
  const h = Math.max(1, Math.round(r.height));
  const xml = new XMLSerializer().serializeToString(svg);
  const url = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(xml);
  const img = new Image();
  await new Promise<void>((resolve, reject) => {
    img.onload = () => resolve();
    img.onerror = () => reject(new Error(t('htmllasso.svgToPngB64.01')));
    img.src = url;
  });
  const cvs = document.createElement("canvas");
  cvs.width = w;
  cvs.height = h;
  const ctx = cvs.getContext("2d");
  if (!ctx) return "";
  ctx.drawImage(img, 0, 0, w, h);
  return cvs.toDataURL("image/png").replace(/^data:image\/png;base64,/, "");
}

/**
 * 套索分流主入口：给定**文档容器**与**容器内比例多边形**，返回内容载荷。
 *
 * 优先级：图片 → SVG → 公式 → 文字。
 *   图片优先于公式：圈到一张图时，图是更完整的载荷，不该被图里/旁边的一小段公式抢走。
 *   公式优先于文字：公式的文字内容（KaTeX 的 `textContent`）只是拆散字符，
 *   而 LaTeX 源码才是"能回答的"那一份。
 */
export async function resolveHtmlLassoPayload(
  root: HTMLElement,
  polygon: [number, number][],
): Promise<HtmlLassoPayload> {
  const poly = polygonToClient(root, polygon);

  // ① 图片：`<img src>` 的字节。docx 的图已是 `data:` URL（mammoth/docx-preview
  //    为过 CSP `img-src 'self' data:` 已转）。相对路径 / 外链的图取不到字节 ⇒ 跳过。
  for (const im of Array.from(root.querySelectorAll("img"))) {
    if (!centerInside(im, poly)) continue;
    const src = im.getAttribute("src") ?? "";
    const m = /^data:([^;,]+);base64,([\s\S]+)$/i.exec(src);
    if (!m) continue;
    return { kind: "image", htmlImageB64: m[2], hit: describe(im), preview: m[1] };
  }

  // ② SVG：转成 PNG 字节。
  for (const sv of Array.from(root.querySelectorAll("svg"))) {
    if (!centerInside(sv, poly)) continue;
    try {
      const b64 = await svgToPngB64(sv);
      if (b64) return { kind: "svg", htmlImageB64: b64, hit: describe(sv), preview: "image/png" };
    } catch (e) {
      console.warn(`[ui:lasso] SVG 转 PNG 失败（改看文字）：${String(e)}`);
    }
  }

  // ③ 公式：KaTeX 的 `<annotation encoding="application/x-tex">` = 原始 LaTeX 源码。
  for (const k of Array.from(root.querySelectorAll(".katex"))) {
    if (!centerInside(k, poly)) continue;
    const src =
      k.querySelector('annotation[encoding="application/x-tex"]')?.textContent?.trim() ?? "";
    if (src !== "") return { kind: "formula", htmlText: src, hit: describe(k), preview: src };
  }

  // ④ 文字。
  const text = extractTextInPolygon(root, poly);
  return { kind: "text", htmlText: text, hit: describe(root), preview: text.slice(0, 80) };
}
