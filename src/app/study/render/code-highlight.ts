// KMP 学习区 · 源码高亮（highlight.js 11.12.0 · 官方全量 193 种语言）
//
// 为什么要它（2026-11-13 · master 拍板"所有语言全装，不要降级留"）────────────
// `code.ts` 原先自己写了一个 tokenizer，关键字表是**一套管所有语言**的大杂烩
//（原注释自认"Python 的 `def` 在 C 文件里也标蓝，没人会因此读错代码"）。
// 代价是：读完一份 Python 文件，除了注释和字符串，其余几乎一个颜色 ——
// 因为只有 5 类、且只靠透明度区分。要"按语言精确上色"就得有 193 种语言的语法，
// 自己写是不可能的，所以引入 highlight.js（BSD-3-Clause，可商用）。
//
// ★ 本文件只做三件事，其余一概不管 ────────────────────────────────────────
//   ① 把"文件名"翻译成 highlight.js 的语言 id（含 12 个它自己认不出的别名）；
//   ② 调库拿到高亮后的 HTML；
//   ③ 把那段 HTML 用 **DOMParser 解析成游离文档**、再**逐字符重建成我们的 DOM 片段**。
//
// ⚠ 绝不把库输出的 HTML 直接写进真文档（`innerHTML` 是本项目的红线）─────────
// 源码里什么字符都可能有：`<script>alert(1)</script>`、`<img onerror=...>`、
// `&lt; & &amp; &gt;`。库的输出虽然是"已经转义过"的，但只要有一次疏漏，
// `innerHTML` 就把它变成真节点 —— CSP 带 `'unsafe-inline'`，注入的脚本会真执行。
// 所以：库输出的 HTML 只在**游离文档**里被解析（游离文档里的 `<script>` 不会运行），
// 然后我们遍历文本节点，在**真文档**里用 `createElement` + `textContent` 重建。
// 已用带恶意载荷的样本实测：游离文档里 script 元素 0 个、注入标记不触发、
// 原文里的 `<script>` 字样按文字正常显示。
//
// ⚠ 加载方式：本文件由 `code.ts` 用**动态 import** 拉起 ─────────────────────
// 全量 193 种语言打包后 1057.6 KB（gzip 305.2 KB）。它必须在"真的打开了一份
// 源码文件"时才下载，绝不能进首屏 chunk —— 否则每次开 KMP 都要多等这一下。
// 见 `render/index.ts` 文件头的首屏减负纪律。

import hljs from "highlight.js";
import type { SpanKind } from "./code";

/** 一行里的一个片段：`kind` 决定配色，`s` 是原文（一个字符都不许丢、不许改）。 */
export interface HlPart {
  kind: SpanKind;
  s: string;
}

/** 整个文件的片段矩阵：`lines[i]` 是第 i 行（0 基）的片段列表。 */
export type HlLines = HlPart[][];

/**
 * 扩展名 → highlight.js 语言 id。
 *
 * ── 为什么不能直接把扩展名丢给 `hljs.getLanguage()` ──────────────────────
 * 实测（2026-11-13，`tools-tmp/md-layout-demo/probe-hljs-langs.mjs`）：
 * 项目 `parse.rs` 认可的 71 个源码扩展名里，highlight.js **直接认得出 59 个**，
 * 剩下 12 个必须显式映射，否则它们会退回"五类老配色"：
 *   vue svelte pyw jl fish psm1 sass asm s bib gitignore env
 * 其中 `pyw`→python、`psm1`→powershell、`s`→x86asm、`gitignore`→properties
 * 是**同一门语言的不同后缀**；`vue`/`svelte` 是模板语言（用 HTML 语法上色比
 * 不上色强）；`jl`→julia、`sass`→scss 族、`asm`→x86asm 同理。
 *
 * ⚠ 这里只写"库认不出"的那 12 个。库认得出的（py/java/cpp…）不要重复写 ——
 *   重复写会变成第二份真相，库升级改了别名时两边就打架。
 * ⚠ `fish` / `bib` 两门在上游**确实没有语言包**（193 种里没有），
 *   映射到这里也没有目标 ⇒ 它们会走 `code.ts` 的老 tokenizer（五类配色）。
 *   这是上游的缺口，不是我们省事；写在这里是为了让下一个人一眼看到"已知缺口"。
 */
const EXT_ALIAS: Record<string, string> = {
  pyw: "python",
  psm1: "powershell",
  s: "x86asm",
  asm: "x86asm",
  gitignore: "properties",
  env: "properties",
  jl: "julia",
  sass: "scss",
  vue: "xml",
  svelte: "xml",
  // fish / bib：上游无语言包，故意留空注释，不做假映射
};

/** 整文件名（无扩展名的那种）→ 语言 id。 */
const FILE_ALIAS: Record<string, string> = {
  dockerfile: "dockerfile",
  makefile: "makefile",
  cmakelists: "cmake",
  // 上游没有专门的 Procfile / Gemfile / Rakefile 包，分别用 shell / ruby 上色，
  // 比"完全不上色"近得多（它们本来就基本是 Ruby 语法 / shell 片段）。
  procfile: "bash",
  gemfile: "ruby",
  rakefile: "ruby",
};

/** 库不认、但我们知道它是什么的扩展名（用于 `getLanguage` 前的翻译）。 */
function aliasOf(base: string, whole: string): string | null {
  const byFile = FILE_ALIAS[whole];
  if (byFile !== undefined) return byFile;
  const byExt = EXT_ALIAS[base];
  if (byExt !== undefined) return byExt;
  return null;
}

/**
 * 文件名的扩展名部分（小写、不含点）。与 `text-detect.ts::codeLanguageOf` 保持
 * 同一套切法（那个函数管"显示名"，这个管"给库的语言 id"，两条路径不能分叉）。
 */
function extOf(fileName: string): { base: string; whole: string } {
  const whole = fileName.toLowerCase();
  const dot = whole.lastIndexOf(".");
  const base = dot >= 0 ? whole.slice(dot + 1) : whole;
  return { base, whole };
}

/**
 * 这份文件该用哪种语言上色；返回 `null` 表示"库管不了，请走老路径"。
 *
 * 判定顺序：整文件名别名 → 扩展名别名 → 库自己的别名表。
 * 最后一步用 `hljs.getLanguage` 而不是自己维护一张扩展名大表：库内部本来就有
 * 别名（`py`/`python`/`gyp` 都指向 python），我们再抄一份只会抄漏。
 */
export function hljsLanguageOf(fileName: string): string | null {
  const { base, whole } = extOf(fileName);
  const aliased = aliasOf(base, whole);
  if (aliased !== null) {
    return hljs.getLanguage(aliased) ? aliased : null;
  }
  if (base === "" || base === whole) return null; // 没有扩展名，别猜
  return hljs.getLanguage(base) ? base : null;
}

/**
 * highlight.js 的 scope 名（`hljs-keyword` 里的 `keyword`）→ 我们的 7 种配色。
 *
 * ── 为什么要把 100+ 种 scope 折叠成 7 类 ─────────────────────────────────
 * 库的 scope 是"语义"（`title.class.inherited`、`string.special.url`…），
 * 而界面只有一套青绿配色。**逐 scope 配一种颜色**会得到彩虹代码，本项目的
 * 排版契约明确反对（见 `styles.css` 里"不用高饱和彩虹色"那条注释）。
 * 所以按"读者关心的差别"归并：该看得出的五件事（关键字/字符串/数字/注释/函数名），
 * 外加一类"次要强调"（属性、参数、变量），其余归正文色。
 *
 * ⚠ 未列出的 scope 一律返回 `null`（= 继承外层，最终落到正文色）。
 *   这不是"漏了"，是**故意的**：宁可少一种颜色，也不要为了"全用上"而把
 *   每一个 scope 都染上色 —— 那样高亮反而变成噪声。
 */
const SCOPE_KIND: Record<string, SpanKind> = {
  // 关键字 / 类型 / 内建
  keyword: "kw",
  type: "kw",
  built_in: "kw",
  literal: "kw",
  meta: "kw",
  // 字符串 / 字符 / 正则
  string: "st",
  attr: "st",
  regexp: "st",
  char: "st",
  subst: "st",
  // 数字
  number: "nu",
  // 注释
  comment: "cm",
  quote: "cm",
  doctag: "cm",
  // 函数名 / 类名 / 标题
  title: "fn",
  function: "fn",
  class: "fn",
  section: "fn",
  name: "fn",
  "selector-tag": "fn",
  // 次要强调：属性、参数、变量、符号
  property: "at",
  attribute: "at",
  params: "at",
  variable: "at",
  symbol: "at",
  bullet: "at",
  tag: "at",
  link: "at",
  addition: "at",
  deletion: "at",
};

/**
 * 从 class 里取出 scope 并折叠。`title.function` 这种复合 class 取第一段就够 ——
 * 库的复合 scope 是"更具体的分类"，回落到粗分类不会错色，只是少了细分。
 */
function kindOfElement(el: Element): SpanKind | null {
  const cls = el.getAttribute("class");
  if (cls === null) return null;
  const m = /hljs-([a-z0-9-]+)/i.exec(cls);
  if (m === null) return null;
  const scope = m[1].toLowerCase();
  const direct = SCOPE_KIND[scope];
  if (direct !== undefined) return direct;
  // `string.special` / `title.class` 这类复合 scope：取点号前那一段。
  const dot = scope.indexOf(".");
  if (dot > 0) {
    const head = SCOPE_KIND[scope.slice(0, dot)];
    if (head !== undefined) return head;
  }
  return null;
}

/**
 * 把游离文档里的高亮结果摊平成"片段流"。
 *
 * 递归而不是 TreeWalker：需要"最近的有 class 的祖先"决定类型，
 * 递归天然带着这个参数往下传，TreeWalker 还得自己维护一个栈。
 */
function collect(node: Node, inherited: SpanKind, out: HlPart[]): void {
  if (node.nodeType === Node.TEXT_NODE) {
    const s = node.nodeValue ?? "";
    // 空白也保留 —— 缩进是高亮结果的一部分，丢了缩进源码就没法读了。
    if (s !== "") out.push({ kind: inherited, s });
    return;
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return;
  const el = node as Element;
  const own = kindOfElement(el) ?? inherited;
  // `childNodes` 要转数组：遍历过程中不修改树，但 NodeList 是活的，
  // 用 for..of 更安全（不会受下方递归影响）。
  for (const child of Array.from(el.childNodes)) collect(child, own, out);
}

/**
 * 高亮整份源码，输出"每行每片段"。
 *
 * 返回 `null` 的三种情况（调用方必须能接住 ⇒ 退回老 tokenizer）：
 *   ① 这门语言库不认（fish / bib / 没有扩展名）；
 *   ② 库抛异常（语法定义有 bug，或输入里有它处理不了的字节）；
 *   ③ **行数对不上** —— 这个最容易看不见：hljs 理论上不改换行数，但万一
 *      某条语言的正则把 `\n` 吃掉/多吐，按行拼出来的源码就和原文错位了。
 *      与其显示一份"行号对得上、内容对不上"的源码，不如整份退回老路径。
 */
export function highlightLines(source: string, fileName: string): HlLines | null {
  const langId = hljsLanguageOf(fileName);
  if (langId === null) return null;

  // 与 `code.ts` 同一套归一化：CRLF → LF，否则 `\r` 会混进文本节点
  //（`white-space: pre` 下看不见，但 `textContent` 里有，片段命中率会对不上）。
  const normalized = source.replace(/\r\n/g, "\n").replace(/\r/g, "\n");

  let html: string;
  try {
    html = hljs.highlight(normalized, { language: langId, ignoreIllegals: true }).value;
  } catch {
    // 不在这里打日志：这个函数会被每个源码文件调一次，
    // 日志噪音会盖掉真正重要的告警。调用方退回老路径时自己记一笔。
    return null;
  }

  // ★ 关键一步：只在**游离文档**里解析，游离文档里的 `<script>` 不会执行。
  //   解析完立刻按文本节点摊平，库输出的标签一个都不进真文档。
  const parsed = new DOMParser().parseFromString(html, "text/html");
  const flat: HlPart[] = [];
  collect(parsed.body, "pl", flat);

  // 摊平后按 `\n` 切行。跨行的文本节点（块注释就是这种）会被切开，
  // 每段各归各自的行 —— 这正是"块注释能跨行"在 DOM 层要处理的地方。
  const lines: HlLines = [[]];
  for (const part of flat) {
    const segs = part.s.split("\n");
    for (let i = 0; i < segs.length; i += 1) {
      if (i > 0) lines.push([]);
      if (segs[i] !== "") lines[lines.length - 1].push({ kind: part.kind, s: segs[i] });
    }
  }

  const expect = normalized.split("\n").length;
  if (lines.length !== expect) return null;

  return lines;
}
