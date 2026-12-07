import { describe, expect, it } from "vitest";
import { renderMarkdown, renderInlineMarkdown } from "../src/app/markdown";

/**
 * 公式显示回归（2026-12-08 实测新增）。
 *
 * 背景：判读模型实测稳定输出 `\(...\)` / `\[...\]` 定界符，而 markdown-it
 * 的 escape 规则先于 KaTeX 插件执行，把 `\(` 吃成普通括号 —— 用户看到的是
 * `(a=3)` 而不是排版好的数学式。渲染入口统一归一化后，这里锁住行为。
 */
describe("公式显示：LaTeX 定界符归一化", () => {
  it("行内 \\(...\\) 渲染为 KaTeX", () => {
    const out = renderMarkdown("已知 \\(a=3\\)，\\(b=4\\)，求 \\(c=\\sqrt{a^2+b^2}\\)。");
    expect(out).toContain('class="katex"');
    expect(out.match(/class="katex"/g)!.length).toBe(3);
    expect(out).not.toContain("\\(");
  });

  it("行间 \\[...\\] 渲染为 katex-block", () => {
    const out = renderMarkdown("\\[\n\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}\n\\]");
    expect(out).toContain("katex-block");
    expect(out).toContain("katex-display");
    expect(out).not.toContain("\\[");
  });

  it("原有 $...$ / $$...$$ 定界符不受影响", () => {
    expect(renderMarkdown("公式 $a^2+b^2=c^2$ 应渲染。")).toContain('class="katex"');
    expect(renderMarkdown("$$x^2$$")).toContain("katex-block");
  });

  it("代码块与行内代码里的 \\(...\\) 原样保留，不当作公式", () => {
    const out = renderMarkdown("```\n\\(a=3\\)\n```\n\n行内 `\\(x\\)` 也应原样。");
    expect(out).toContain("\\(a=3\\)");
    expect(out).toContain("\\(x\\)");
    expect(out).not.toContain('class="katex"');
  });

  it("```math 围栏走 KaTeX 而不是等宽代码", () => {
    const out = renderMarkdown("```math\nx^2 + y^2 = z^2\n```");
    expect(out).toContain("katex-block");
    expect(out).not.toContain("<pre>");
  });

  it("renderInlineMarkdown 同样归一化定界符（docx 通道）", () => {
    const out = renderInlineMarkdown("公式 \\(a^2+b^2=c^2\\) 应渲染。");
    expect(out).toContain('class="katex"');
    expect(out).not.toContain("\\(");
    expect(out).not.toContain("<p>");
  });

  it("真实模型答案样例：中文讲解混合公式全部渲染", () => {
    const answer = [
      "勾股定理是直角三角形三边长度关系的核心公式。已知 \\(a=3\\)、\\(b=4\\)，代入 \\(c=\\sqrt{a^2+b^2}\\) 得 \\(c=5\\)。",
      "",
      "求和公式 \\(\\sum_{i=1}^{n} i\\) 表示从 1 加到 \\(n\\)，其结果为 \\(\\dfrac{n(n+1)}{2}\\)。",
    ].join("\n");
    const out = renderMarkdown(answer);
    expect(out.match(/class="katex"/g)!.length).toBeGreaterThanOrEqual(6);
    expect(out).not.toContain("\\(");
    expect(out).not.toContain("katex-error");
  });
});
