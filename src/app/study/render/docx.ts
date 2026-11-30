// KMP 学习区 · DOCX 渲染器（批3 / 阶段 1B 扩成分节产物）
//
// 用 `docx-preview` 把原始 OOXML 画成 DOM：页边距、字体、表格边框、内嵌图片
// 都按原文件来，不做任何"应用自己的排版"。这是"原文即界面"在富文本格式上的落点。
//
// ⚠ 一个必须显式打开的开关：`useBase64URL`
//   docx-preview 默认 `useBase64URL: false`，内嵌图片走 `URL.createObjectURL`
//   ⇒ 产出 **blob: URL**。而本项目 CSP 是 `img-src 'self' data:` ——
//   **blob: 不在其中**，图片会被静默拦掉（不报错，只是空白）。
//   实测：docx-preview.mjs:1225  `if (this._options.useBase64URL) return blobToBase64(blob);`
//   打开后图片变成 data: URL，落在 `img-src` 的 `data:` 里。
//
// ⚠ 样式隔离：docx-preview 会生成一份 `<style>`。它在 `inWrapper: true` 下把
//   `rootSelector` 定为 `.docx-wrapper`（docx-preview.mjs:2931），生成的规则都带这个前缀。
//   但我们**仍然显式给它一个独立的 styleContainer**，理由：它的实现细节不是我们的契约，
//   万一将来某条规则漏了前缀，泄漏范围也被限制在容器内，而不是打进整个应用的 `<head>`。
//
// ── 阶段 1B（2026-11-15）：为什么多出一个 `renderDocxSections` ──────────────
// 原来只有 `renderDocx`：它把整篇塞进一个连续容器，`section.docx` 的宽度
// **由容器宽度撑出来**（实测 813px = 容器 873 − wrapper 左右各 30px 的 padding），
// ⇒ 拉窗口正文就重排、上一批笔迹压到别处，正是 master 说的"渲染器与实际页面对不上"。
//
// `renderDocxSections` 把"渲染"与"怎么摆"拆开：它只负责渲染并把每个
// `section.docx` 原样交给调用方（`products.ts` 会把每个 section 包成一张成品纸、
// 写死宽度、存盘）。这样 docx 与前一批的 md/txt 走同一条口径：
// **页宽恒定 = 排版恒定 = 笔迹恒定**。

import { renderAsync } from "docx-preview";
import { renderInlineMarkdown } from "../../markdown";
import { mmlToLatex } from "./mml-latex";

export interface DocxRenderOutcome {
  /** 渲染后 DOM 里的 `table` 数（判据3 比对原 docx 的 `<w:tbl>` 数） */
  tables: number;
  /** 渲染后 DOM 里的 `img` 数（判据3 比对 `word/media/` 图片数） */
  images: number;
  /** 收口成 KaTeX 的公式数（重构步骤 6；自检 `docx_omml_renders_katex` 用） */
  math: number;
  text: string;
}

export async function renderDocx(
  container: HTMLElement,
  bytes: ArrayBuffer,
): Promise<DocxRenderOutcome> {
  // 两个独立子容器：`renderAsync` 会对两者各做一次 `innerHTML = ""`，
  // 共用一个容器会把刚写进去的正文清掉。
  const styleHost = document.createElement("div");
  styleHost.className = "study-doc__docx-style";
  const body = document.createElement("div");
  body.className = "study-doc__docx-body";
  container.appendChild(styleHost);
  container.appendChild(body);

  await renderAsync(new Blob([bytes]), body, styleHost, DOCX_OPTIONS);

  // ── 重构步骤 6 · OMML 公式收口到 KaTeX（计划 D12）────────────────────────
  // `renderAsync` 已经把 `m:oMath` 解析成**中间 MathML**（`<math>` 子树），
  // 但那份中间产物是**有损**的（数学文本串被画成带引号的 `<ms>` 等）。这里把它
  // 转成 LaTeX，再交给**同一个 KaTeX 管线**（`renderInlineMarkdown`）重新排版。
  const math = renderMathAsKatex(body);

  return {
    tables: container.querySelectorAll("table").length,
    images: container.querySelectorAll("img").length,
    math,
    text: container.textContent ?? "",
  };
}

/** docx-preview 的渲染选项。产物要"按原文"，所以四项 ignore 全关、按原分页断页。 */
const DOCX_OPTIONS = {
  // ★ 见文件头：不开这个，内嵌图片会被 CSP 的 img-src 拦掉
  useBase64URL: true,
  inWrapper: true,
  // 以下四项全部保持"按原文"：不忽略宽高、不忽略字体、按原分页断页
  ignoreWidth: false,
  ignoreHeight: false,
  ignoreFonts: false,
  breakPages: true,
  // 页眉页脚也是原文的一部分
  renderHeaders: true,
  renderFooters: true,
} as const;

/** `renderDocxSections` 的产物。 */
export interface DocxSectionsOutcome extends DocxRenderOutcome {
  /** 每一节就是一个 `section.docx`（docx-preview 在 `breakPages` 下天然一页一节）。 */
  sections: HTMLElement[];
  /**
   * docx-preview 自生成的那份 `<style>` 的内容。
   *
   * ⚠ 必须跟着每一页一起存：成品页只存 `section.docx` 的 HTML，
   *   而这张纸的排版全靠这些规则（`p{margin:0pt}`、表格边框、`span{pre-wrap}`…）。
   *   不带上它，秒开时整页会退回浏览器默认样式（字全挤成一行、表格没有边框）。
   */
  styleCss: string;
}

/**
 * 渲染 docx 并把每一节**原样**交出去（阶段 1B）。
 *
 * @param container 只为接收渲染产物；调用方可以传一个游离的 div（不必挂进文档）
 * @param widthHint 渲染时的容器宽度。只为让 docx-preview 的初始布局有个合理宽度；
 *                  **最终页宽由调用方写到每个 `section` 的内联样式上**，
 *                  所以这里取多少都不会影响成品（宽度不再是"撑出来的"）。
 */
export async function renderDocxSections(
  container: HTMLElement,
  bytes: ArrayBuffer,
  widthHint: number,
): Promise<DocxSectionsOutcome> {
  const styleHost = document.createElement("div");
  styleHost.className = "study-doc__docx-style";
  const body = document.createElement("div");
  body.className = "study-doc__docx-body";
  // wrapper 自己有左右各 30px 的 padding（docx-preview 的 CSS 写死），
  // 先把它补进容器宽度，section 的初始宽度才接近 widthHint。
  body.style.width = `${Math.max(200, Math.round(widthHint)) + 60}px`;
  container.appendChild(styleHost);
  container.appendChild(body);

  await renderAsync(new Blob([bytes]), body, styleHost, DOCX_OPTIONS);
  const math = renderMathAsKatex(body);

  const sections = Array.from(body.querySelectorAll<HTMLElement>("section.docx"));
  const styleCss = styleHost.querySelector("style")?.textContent ?? "";

  return {
    tables: container.querySelectorAll("table").length,
    images: container.querySelectorAll("img").length,
    math,
    text: container.textContent ?? "",
    sections,
    styleCss,
  };
}

/**
 * 把 `docx-preview` 产出的中间 MathML 全部替换成 KaTeX 排版结果。
 *
 * ── 为什么用 `renderInlineMarkdown` 而不是直接调 `katex` ──────────────────
 * 行内公式若走 `renderMarkdown`（`md.render`）会多包一层 `<p>`，
 * 嵌进 `<w:p>` 段落里会被 HTML 解析器拆段。用行内版既避免这个问题，
 * 又**复用同一个 md 实例/同一套选项**（见 `mml-latex.ts` 文件头）。
 *
 * ── 返回值就是"DOM 里出现了几个 `.katex`"（不是"转了几次"）────────────────
 * 判据 `docx_omml_renders_katex` 要断的是"**DOM 里出现 `.katex`**"。若把"调用过
 * `renderInlineMarkdown` 的次数"当返回值，那么"LaTeX 转出来了但 KaTeX 拒排"
 * （产出 `.katex-error` 而不是 `.katex`）会**假绿**。所以只数真的生成了 `.katex` 的那些，
 * 没排出来的**保留原 MathML**（宁可退回"能看但不完全准"，也不让它整块消失）。
 */
function renderMathAsKatex(root: HTMLElement): number {
  const maths = Array.from(root.querySelectorAll("math"));
  let n = 0;
  for (const m of maths) {
    let latex = "";
    try {
      latex = mmlToLatex(m).trim();
    } catch (e) {
      console.warn(`[ui:docx] OMML→LaTeX 转换失败（保留原 MathML）：${String(e)}`);
      continue;
    }
    if (latex === "") continue;
    const span = document.createElement("span");
    span.innerHTML = renderInlineMarkdown(`$${latex}$`);
    if (!span.querySelector(".katex")) {
      console.warn(`[ui:docx] OMML→LaTeX 产物未排成 KaTeX（保留原 MathML）：${latex}`);
      continue;
    }
    m.replaceWith(span);
    n += 1;
  }
  return n;
}
