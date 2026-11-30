// KMP 学习区 · docx OMML 公式收口（重构步骤 6 · 计划 D12）
//
// ── 这一层在做什么（以及为什么是"中间 MathML"而不是直接读 OOXML）────────────
// 现状：`docx.ts` 用 `docx-preview` 渲染 docx，而它**已经把** `m:oMath`（OMML）
//   解析成一份**中间 MathML**（`docx-preview.mjs` 的 `mmlTagMap` /
//   `renderMml*`，产出 `math/mrow/ms/mn/mfrac/msup/...` 元素）。
//   ⇒ 我们不必自己去解压 OOXML、也不必重写一遍 OMML 解析；缺的只是最后一步：
//     把这份中间 MathML **收敛成 LaTeX**，再交给**全项目唯一的 KaTeX 管线**
//     （`app/markdown.ts` 的 `renderInlineMarkdown`）。
//   等价说法：OMML →（库）MathML →（本文件）LaTeX →（KaTeX）排版。
//
// ── 为什么必须收敛成 LaTeX（不是"好看一点"）──────────────────────────────
//   ① 中间 MathML 的映射是**有损**的：docx-preview 把公式里的 `m:r`（数学文本串）
//      一律渲染成 `<ms>`（MathML 的"字符串字面量"，浏览器会**带引号**显示），
//      幂次参数渲染成 `<mn>`…… 直接用它在页面上是"能看但不准"的样子；
//   ② KaTeX 的默认输出（`htmlAndMathml`）会在 `<annotation encoding=
//      "application/x-tex">` 里**带上 LaTeX 源码** —— 这是"圈选公式取源码"
//      （`html_lasso_formula_takes_source`）能成立的前提。MathML 没有这个标注。
//
// ── 覆盖范围（如实说明）──────────────────────────────────────────────────
//   覆盖 OMML 常见构造：分式 / 上下标 / 前后缀上下标 / 根式 / 分隔符 / n 元算符 /
//   上划线 / 矩阵（表格）/ 函数名。**没有**做的：`m:box`、`m:eqArr` 的对齐语义、
//   以及 OMML 里罕见的 `m:groupChr` 精细定位 —— 它们会被降级成"把子项顺序拼起来"
//   （结构仍在、细节可能不精确）。这是**有意的**取舍：宁可降级也不猜。

/** 文本串在 LaTeX 里需要转义的字符。 */
function texEscape(s: string): string {
  let out = "";
  for (const ch of s) {
    if ("\\{}_^#$%&~".includes(ch)) out += "\\" + ch;
    else out += ch;
  }
  return out;
}

/** 常见数学符号 → LaTeX 命令（MathML 里以字符形式给出）。 */
const MO_MAP: Record<string, string> = {
  "∑": "\\sum",
  "∏": "\\prod",
  "∫": "\\int",
  "∮": "\\oint",
  "∞": "\\infty",
  "≤": "\\le",
  "≥": "\\ge",
  "≠": "\\ne",
  "≈": "\\approx",
  "×": "\\times",
  "÷": "\\div",
  "±": "\\pm",
  "∓": "\\mp",
  "→": "\\to",
  "←": "\\leftarrow",
  "⇒": "\\Rightarrow",
  "∂": "\\partial",
  "∇": "\\nabla",
  "∈": "\\in",
  "⋅": "\\cdot",
  "⋯": "\\cdots",
  "…": "\\dots",
  "−": "-", // U+2212 减号 → ASCII 减号
  "√": "\\surd",
};

/**
 * MathML 子树的最大下钻深度。
 *
 * ⚠ 为什么必须有：`mmlToLatex` 是**同步递归**，而 MathML 的嵌套深度
 *   **完全由文档决定** —— 一份畸形/构造的 docx 套几千层 `<mrow>`，
 *   就会 `RangeError: Maximum call stack size exceeded`，
 *   而 `Reader` 那条 catch 会显示「这份文档没能渲染出来」
 *   ⇒ **一个公式毁掉整篇文档**。
 *
 * ⚠ 超限**降级**而不是抛：与本文件头「宁可降级也不猜」一致 ——
 *   抛错会让整篇打不开，静默丢弃会让公式凭空消失，
 *   两者都比「显示到这一层 + 留一个可辨识占位」更糟。
 */
const MAX_MML_DEPTH = 64;
/** 算符/符号元素的文本（先查映射表，命不中就走普通转义）。 */
function moText(s: string): string {
  const t = s.trim();
  if (t === "") return "";
  const mapped = MO_MAP[t];
  if (mapped) return mapped;
  return texEscape(s);
}

/** 把一段内容包进 `{}`（LaTeX 的分组）。 */
function group(s: string): string {
  return `{${s}}`;
}

/**
 * 把一棵中间 MathML 子树转成 LaTeX 源码。
 *
 * 未知标签**不丢弃**：按"把子项顺序拼起来"降级（结构保留、细节可能不精确），
 * 这样半覆盖的构造至少不会整块消失。
 */
export function mmlToLatex(el: Element, depth = 0): string {
  // ⚠ 上限检查必须在**任何**下钻之前（静默失效防护 · 判据 `study_mml_depth_tests`）。
  if (depth > MAX_MML_DEPTH) return "{\\text{[MML nesting too deep]}}";
  const tag = el.localName.toLowerCase();
  const kids = Array.from(el.children);
  const c = (i: number): string => (kids[i] ? mmlToLatex(kids[i], depth + 1) : "");
  switch (tag) {
    case "math":
    case "mrow":
    case "mtd":
    case "semantics":
      return kids.map((k) => mmlToLatex(k, depth + 1)).join("");
    case "ms":
    case "mi":
    case "mn":
    case "mtext":
      return texEscape(el.textContent ?? "");
    case "mo":
      return moText(el.textContent ?? "");
    case "mfrac":
      return `\\frac${group(c(0))}${group(c(1))}`;
    case "msup":
      return `${group(c(0))}^{${c(1)}}`;
    case "msub":
      return `${group(c(0))}_{${c(1)}}`;
    case "msubsup":
      return `${group(c(0))}_{${c(1)}}^{${c(2)}}`;
    case "msqrt":
      return `\\sqrt${group(kids.map((k) => mmlToLatex(k, depth + 1)).join(""))}`;
    case "mroot":
      return `\\sqrt[${c(1)}]${group(c(0))}`;
    case "mover":
      return `\\overset${group(c(1))}${group(c(0))}`;
    case "munder":
      return `\\underset${group(c(1))}${group(c(0))}`;
    case "munderover":
      return `\\overset${group(c(2))}{\\underset${group(c(1))}${group(c(0))}}`;
    case "mtable": {
      const rows = kids.map((tr) =>
        Array.from(tr.children).map((td) => mmlToLatex(td, depth + 1)).join(" & "),
      );
      return `\\begin{matrix}${rows.join(" \\\\ ")}\\end{matrix}`;
    }
    default:
      return kids.map((k) => mmlToLatex(k, depth + 1)).join("");
  }
}
