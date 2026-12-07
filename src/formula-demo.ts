// 批5 取证页（**非生产入口**，见 `formula-demo.html` 的注释）。
//
// 只做一件事：用**生产同一条链路**把两张解释卡片画出来 ——
//   `ExplainCard` → `app/markdown.ts::renderMarkdown` → markdown-it + KaTeX 插件。
// 截图里出现的每个 `.katex` 都是这条链路产出的，不是手写的 KaTeX HTML。

import "./styles.css";
import { ExplainCard } from "./app/study/ExplainCard";
import { t } from './app/locale';

const host = document.getElementById("host");
if (!host) throw new Error(t('formulademo.top.01'));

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

function inlineBody(): string {
  return [
  t('formulademo.INLINE_BODY.01'),
  "",
  t('formulademo.INLINE_BODY.02'),
  ].join("\n");
}

function displayBody(): string {
  return [
  t('formulademo.DISPLAY_BODY.01'),
  "",
  "$$w \\leftarrow w - \\eta \\frac{\\partial L}{\\partial w}$$",
  "",
  t('formulademo.DISPLAY_BODY.02'),
  "",
  "$$\\hat{y}_i = \\frac{e^{z_i}}{\\sum_{j=1}^{K} e^{z_j}}$$",
  "",
  t('formulademo.DISPLAY_BODY.03'),
    ].join("\n");
}

const only = new URLSearchParams(location.search).get("only");

if (only !== "display") {
  host.appendChild(
    section(
      t('formulademo.top.02'),
      "$y = \\sigma(w^T x + b)$  ·  $\\sigma(z) = \\frac{1}{1+e^{-z}}$  ·  $L = -\\frac{1}{N}\\sum_{i=1}^{N} y_i \\log \\hat{y}_i$",
    ),
  );
  host.appendChild(
    new ExplainCard({
      title: t('formulademo.top.03'),
      bodyMd: inlineBody(),
      unitKind: "text",
      tags: [t('formulademo.top.04'), t('formulademo.top.05')],
    }).el,
  );
}

if (only !== "inline") {
  host.appendChild(
    section(
      t('formulademo.top.06'),
      "$$w \\leftarrow w - \\eta \\frac{\\partial L}{\\partial w}$$   ·   $$\\hat{y}_i = \\frac{e^{z_i}}{\\sum_{j=1}^{K} e^{z_j}}$$",
    ),
  );
  host.appendChild(
    new ExplainCard({
      title: t('formulademo.top.07'),
      bodyMd: displayBody(),
      unitKind: "text",
      tags: [t('formulademo.top.08'), t('formulademo.top.09')],
    }).el,
  );
}
