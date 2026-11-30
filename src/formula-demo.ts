// 批5 取证页（**非生产入口**，见 `formula-demo.html` 的注释）。
//
// 只做一件事：用**生产同一条链路**把两张解释卡片画出来 ——
//   `ExplainCard` → `app/markdown.ts::renderMarkdown` → markdown-it + KaTeX 插件。
// 截图里出现的每个 `.katex` 都是这条链路产出的，不是手写的 KaTeX HTML。

import "./styles.css";
import { ExplainCard } from "./app/study/ExplainCard";

const host = document.getElementById("host");
if (!host) throw new Error("formula-demo: 缺少 #host");

/** 章节标题 + 原始 LaTeX（截图里一眼看出"输入是 LaTeX、输出是排版"）。 */
function section(title: string, raw: string): HTMLElement {
  const box = document.createElement("section");
  box.className = "formula-demo__section";

  const h = document.createElement("h2");
  h.className = "formula-demo__title";
  h.textContent = title;
  box.appendChild(h);

  const pre = document.createElement("pre");
  pre.className = "formula-demo__raw";
  pre.textContent = raw;
  box.appendChild(pre);
  return box;
}

const INLINE_BODY = [
  "线性层的输出为 $y = \\sigma(w^T x + b)$，其中激活函数取 Sigmoid，即 $\\sigma(z) = \\frac{1}{1+e^{-z}}$。",
  "",
  "交叉熵损失为 $L = -\\frac{1}{N}\\sum_{i=1}^{N} y_i \\log \\hat{y}_i$，这里的 $N$ 是样本数、$\\hat{y}_i$ 是预测概率。",
].join("\n");

const DISPLAY_BODY = [
  "梯度下降的更新规则如下：",
  "",
  "$$w \\leftarrow w - \\eta \\frac{\\partial L}{\\partial w}$$",
  "",
  "多分类的 Softmax 归一化写成：",
  "",
  "$$\\hat{y}_i = \\frac{e^{z_i}}{\\sum_{j=1}^{K} e^{z_j}}$$",
  "",
  "其中 $\\eta$ 是学习率、$K$ 是类别数。",
].join("\n");

const only = new URLSearchParams(location.search).get("only");

if (only !== "display") {
  host.appendChild(
    section(
      "① 行内公式（`$…$`）",
      "$y = \\sigma(w^T x + b)$  ·  $\\sigma(z) = \\frac{1}{1+e^{-z}}$  ·  $L = -\\frac{1}{N}\\sum_{i=1}^{N} y_i \\log \\hat{y}_i$",
    ),
  );
  host.appendChild(
    new ExplainCard({
      title: "行内公式：Sigmoid 与交叉熵",
      bodyMd: INLINE_BODY,
      unitKind: "text",
      tags: ["公式", "行内"],
    }).el,
  );
}

if (only !== "inline") {
  host.appendChild(
    section(
      "② 独立行公式（`$$…$$`）",
      "$$w \\leftarrow w - \\eta \\frac{\\partial L}{\\partial w}$$   ·   $$\\hat{y}_i = \\frac{e^{z_i}}{\\sum_{j=1}^{K} e^{z_j}}$$",
    ),
  );
  host.appendChild(
    new ExplainCard({
      title: "独立行公式：梯度下降与 Softmax",
      bodyMd: DISPLAY_BODY,
      unitKind: "text",
      tags: ["公式", "独立行"],
    }).el,
  );
}
