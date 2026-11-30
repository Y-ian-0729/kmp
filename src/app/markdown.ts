// KMP markdown 渲染 —— **全项目唯一入口**（2026-09-27 批 D2 新增）
//
// ── 为什么必须收口 ────────────────────────────────────────────────────
// 改动前 `markdown-it` 实例只存在于 `stream-render.ts`（模块级私有），
// 而卡片详情抽屉（`CardDetail.ts`）**根本没渲染 markdown** —— 它把 `detail.body`
// 直接塞进 `textContent`，于是用户看到的是：
//
//     ## 溯源
//     - 时间戳 ts：`1790096525460`
//     **一句话结论**：……
//
// 一堆原始标记。这是"卡片排版不利于观看"最直接的一条。
//
// 现在两处（会话流式渲染 / 卡片详情）共用本模块的**同一个实例与同一套选项** ——
// 否则同一个 markdown 在两个地方渲染出不同结果，又是一类"同一语义两套实现"。
//
// ── 选项为什么是这几个 ────────────────────────────────────────────────
//   · `html: false`：**安全底线**。卡片正文是用户可编辑内容，允许裸 HTML
//     就等于允许 `onerror` 类载荷（CSP 的 unsafe-inline 拦不住）。
//   · `linkify: true`：正文里的 URL 自动成链，符合阅读直觉。
//
// ── 批5：公式渲染（KaTeX）─────────────────────────────────────────────
// 解释卡片里的公式由 AI 输出 LaTeX，必须**排版成数学**而不是一行代码。
// 接在这里（而不是卡片组件里）的理由与上面"为什么必须收口"同源：
// 会话流式渲染 / 卡片详情 / 学习区解释卡三处共用同一个实例，公式行为天然一致。
//
// ⚠ **不改 `html: false`**（开工指令 §二 硬约束1）。选 `@vscode/markdown-it-katex`
//   正是因为它的行内/行间规则走 markdown-it 的 ruler 与 renderer，
//   与 `html` 选项正交 —— 不需要打开裸 HTML 就能解析 `$…$` / `$$…$$`。
//   曾经考虑过的替代（在渲染后用正则扫 DOM 替换）会漏掉代码块里的 `$`，
//   且要在两处各写一份，正是本模块要消灭的那类分叉。
import MarkdownIt from "markdown-it";
// 该包是 CJS（`exports.default = plugin`）。不同打包器给的形状不同
// （有的给命名空间对象、有的直接给函数），取一次 `.default` 兜底，
// 否则症状是 `plugin.apply is not a function` —— 整个 markdown 渲染全挂。
import katexPluginImport from "@vscode/markdown-it-katex";

const katexPlugin = ((katexPluginImport as unknown as { default?: unknown }).default ??
  katexPluginImport) as typeof katexPluginImport;

/** 唯一实例（markdown-it 无状态，无需每处一个）。 */
const md = new MarkdownIt({ html: false, linkify: true });

// `throwOnError: false`：模型给出的 LaTeX 有语法错时**不抛异常**，
// 由 KaTeX 就地渲染成红色错误串。抛异常会让整张卡片的正文渲染中断
// （一次小错 = 整段消失），而模型输出 LaTeX 出错是常态，不是异常情况。
md.use(katexPlugin, { throwOnError: false });

/** 渲染 markdown 为 HTML 字符串。 */
export function renderMarkdown(text: string): string {
  return md.render(text ?? "");
}

/**
 * 渲染**行内** markdown（不包 `<p>`）—— 重构步骤 6 的 docx 公式通道用。
 *
 * ── 为什么需要它（不是"顺手加个 API"）────────────────────────────────────
 * docx 的 OMML 公式被 `docx-preview` 转成了中间 MathML；我们把它收口到
 * **同一个 KaTeX 管线**（`md.use(katexPlugin)` 那一份实例）再写回 DOM。
 * 公式位于 `<w:p>`（段落）**行内**，若用 `renderMarkdown`（`md.render`）
 * 会多出一层 `<p>`，嵌进段落里就是非法结构（浏览器的 HTML 解析器会
 * 自动闭合外层 `<p>` ⇒ 段落被拆散、排版错乱）。
 * `md.renderInline` 走的是**同一个 md 实例与同一套选项**（含 KaTeX 插件），
 * 不新造第二条渲染路径 —— 与文件头"全项目唯一入口"的口径一致。
 */
export function renderInlineMarkdown(text: string): string {
  return md.renderInline(text ?? "");
}

/**
 * 检查元素里是否**漏出了原始 markdown 标记**（`##` / `**` / `- [ ]`）。
 *
 * 用途：自检与 lab 断言"详情面板确实渲染了 markdown"。
 * 为什么需要它：把 markdown 当纯文本渲染**看起来完全正常**（就是一坨字），
 * 所有既有度量（溢出/对比度/坏文本/空盒子）都不报 —— 只能靠这条专门断言。
 */
export function hasRawMarkdownMarkers(el: Element | null): boolean {
  if (!el) return false;
  const text = el.textContent ?? "";
  return (
    /(^|\n)\s*#{2,6}\s/.test(text) || // ## 标题
    /\*\*[^*\n]+\*\*/.test(text) ||   // **加粗**
    /(^|\n)\s*[-*]\s+\[[ x]\]/.test(text) // - [ ] 任务项
  );
}
