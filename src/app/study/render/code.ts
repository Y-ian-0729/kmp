// KMP 学习区 · 源码渲染器（2026-11-12 格式扩展批）
//
// 一句话：**等宽 + 行号 + 轻量高亮，零新依赖**。
//
// ── 2026-11-13（master 拍板"所有语言全装，不要降级留"）────────────────────
// 原来这段写着"不引 highlight.js：全量 ~1MB，按语言拆包又要改 chunk 策略，
// 再塞 1MB 进混淆器 release 构建会明显变长"。**那三个理由经实测都不成立**：
//   · "全量 ~1MB" 指的是**193 种语言全部**（实测 minify 1057.6 KB / gzip 305.2 KB），
//     当时把它当成了"日常必需的体积"；
//   · 混淆这 1MB 实测 4996 ms —— 是"多 5 秒"，不是"明显变长到不可接受"；
//   · chunk 策略不用改：它走**动态 import**，本来就不进首屏。
// 所以现在：**highlight.js 提供 193 种语言的精确语法**（`code-highlight.ts`），
// 本文件的 tokenizer 退居**安全网** —— 只有库不认的语言（上游确实没有
// fish / bib）、库抛异常、或行数对不上时才走它。老的能上色的路径一行没删。
//
// 本文件的 tokenizer 覆盖注释 / 字符串 / 数字 / 关键字 / 函数名五类，
// 每一类都是**按行**扫描的，80MB 日志也能在百毫秒量级渲完。
//
// ⚠ 高亮必须是"逐 token 建 DOM"，绝不能用 innerHTML 拼字符串 -------------
// 源码里什么字符都可能有（`<script>`、`</div>`、`&lt;`）。拼字符串再 innerHTML，
// 轻则排版错乱（`<` 被当标签吃掉），重则成为注入面。所以这里全程
// `document.createElement` + `textContent`，一行里的**每个字符**都进得了文本节点。
//
// ⚠ 行数上限 -------------------------------------------------------------
// 单文件 20 万行全量建 DOM 会让主线程卡死好几秒（每行 3-4 个节点 ⇒ 80 万节点）。
// 超过 `MAX_LINES` 只渲前面一部分并明确告诉用户"后面没显示"，而不是假装全显示了。

import { codeLanguageOf, decodeTextSmart, looksLikeText } from "./text-detect";
import { currentLocale, t } from '../../locale';

export interface CodeRenderOutcome {
  text: string;
  /** 识别出的语言名（标题栏显示） */
  language: string;
  /** 总行数 */
  lines: number;
  /** 因超出上限没渲染的行数（0 = 全渲染了） */
  truncated: number;
  /** 实际用的编码（GBK 文件要记下来，否则"为什么乱码"无从查起） */
  encoding: string;
}

/** 单文件最多渲染多少行。见文件头"行数上限"。 */
const MAX_LINES = 20000;

/**
 * 关键字表。按"大杂烩"设计而不是按语言分离：区分语言要写一个扩展名→语法的映射表，
 * 而高亮本身是**锦上添花**——把 Python 的 `def` 在 C 文件里也标蓝，没人会因此读错代码。
 * 反过来，为了"精确"而引入 13 份关键字表，维护成本远高于收益。
 */
const KEYWORDS = new Set([
  // 通用
  "true", "false", "null", "nil", "None", "True", "False", "undefined", "self", "this",
  // Rust / 系统
  "fn", "let", "mut", "pub", "impl", "trait", "struct", "enum", "match", "mod", "use",
  "crate", "super", "dyn", "async", "await", "move", "ref", "where", "unsafe",
  // C 家族 / Java / C# / Go
  "int", "char", "void", "float", "double", "long", "short", "signed", "unsigned",
  "const", "static", "extern", "volatile", "register", "sizeof", "typedef", "union",
  "class", "interface", "extends", "implements", "public", "private", "protected",
  "final", "abstract", "package", "import", "new", "delete", "try", "catch", "finally",
  "throw", "throws", "synchronized", "var", "val", "func", "defer", "go", "chan", "map",
  "range", "type", "namespace", "using", "override", "virtual", "template", "typename",
  // Python / Ruby / Lua / JS
  "def", "elif", "else", "if", "for", "while", "return", "yield", "lambda", "pass",
  "raise", "with", "as", "from", "global", "nonlocal", "assert", "del", "in", "is",
  "not", "and", "or", "break", "continue", "do", "switch", "case", "default", "goto",
  "end", "then", "begin", "rescue", "ensure", "unless", "until", "function", "export",
  "require", "module", "function*", "of", "instanceof", "typeof", "void", "await",
  "local", "repeat", "string", "boolean", "number", "any", "unknown", "never", "object",
]);

/** 三种注释风格（行注释 + 块注释边界）。块注释跨行，要在行外记住"还在注释里"。 */
interface LangProfile {
  lineComment: string[];
  blockOpen: string;
  blockClose: string;
}

function profileOf(name: string): LangProfile {
  const lower = name.toLowerCase();
  // Python / Ruby / Shell / YAML 用 #；HTML/XML 用 <!-- -->；其余按 C 风格。
  if (
    lower.endsWith(".py") || lower.endsWith(".pyw") || lower.endsWith(".rb") ||
    lower.endsWith(".sh") || lower.endsWith(".bash") || lower.endsWith(".zsh") ||
    lower.endsWith(".ps1") || lower.endsWith(".psm1") || lower.endsWith(".yml") ||
    lower.endsWith(".yaml") || lower.endsWith(".toml") || lower.endsWith(".ini") ||
    lower.endsWith(".conf") || lower.endsWith(".cfg") || lower.endsWith(".r") ||
    lower.endsWith(".pl") || lower.endsWith(".jl") || lower.endsWith(".properties") ||
    lower.endsWith(".env") || lower.endsWith(".gitignore") || lower === "makefile" ||
    lower === "dockerfile" || lower === "cmakelists.txt"
  ) {
    return { lineComment: ["#"], blockOpen: "/*", blockClose: "*/" };
  }
  if (lower.endsWith(".html") || lower.endsWith(".htm") || lower.endsWith(".xml") ||
      lower.endsWith(".vue") || lower.endsWith(".svelte") || lower.endsWith(".xhtml")) {
    return { lineComment: [], blockOpen: "<!--", blockClose: "-->" };
  }
  if (lower.endsWith(".sql")) {
    return { lineComment: ["--"], blockOpen: "/*", blockClose: "*/" };
  }
  if (lower.endsWith(".lua")) {
    return { lineComment: ["--"], blockOpen: "--[[", blockClose: "]]" };
  }
  if (lower.endsWith(".tex") || lower.endsWith(".bib")) {
    return { lineComment: ["%"], blockOpen: "\\begin{comment}", blockClose: "\\end{comment}" };
  }
  return { lineComment: ["//"], blockOpen: "/*", blockClose: "*/" };
}

/**
 * 一个片段的配色类别（`study-doc__code-${kind}` 直接拼在 class 上）。
 *
 * `at`（次要强调：属性 / 参数 / 变量 / 标签）是 2026-11-13 引入 highlight.js 时
 * 新增的 —— 库的 100+ 种 scope 折叠成 8 类，见 `code-highlight.ts::SCOPE_KIND`。
 * 老 tokenizer 不会产出 `at`，它只产出另外六类。
 */
export type SpanKind = "pl" | "cm" | "st" | "kw" | "nu" | "fn" | "at";

function span(kind: SpanKind, s: string): HTMLSpanElement {
  const el = document.createElement("span");
  el.className = `study-doc__code-${kind}`;
  el.textContent = s; // ← 只走 textContent，见文件头
  return el;
}

/**
 * 扫一行，产出 {kind, text} 片段。
 *
 * `inBlock` 是本行的**入参状态**（上一行结束时是否还在块注释里），
 * 返回的第二个值是**出参状态**，供下一行接着用。
 * 这个"状态跨行"正是块注释必须逐行扫、不能整篇一次性正则的原因。
 */
function tokenizeLine(
  line: string,
  p: LangProfile,
  inBlock: boolean,
): { parts: Array<{ kind: SpanKind; s: string }>; inBlock: boolean } {
  const parts: Array<{ kind: SpanKind; s: string }> = [];
  const push = (kind: SpanKind, s: string) => {
    if (s === "") return;
    const last = parts[parts.length - 1];
    // 同类相邻片合并：能显著减少 DOM 节点数（一行里的空白/标识符常被切成很多片）
    if (last && last.kind === kind) last.s += s;
    else parts.push({ kind, s });
  };

  let i = 0;
  while (i < line.length) {
    // ① 还在块注释里：只找块注释的结束符
    if (inBlock) {
      const end = line.indexOf(p.blockClose, i);
      if (end < 0) {
        push("cm", line.slice(i));
        i = line.length;
      } else {
        const stop = end + p.blockClose.length;
        push("cm", line.slice(i, stop));
        i = stop;
        inBlock = false;
      }
      continue;
    }

    const rest = line.slice(i);

    // ② 行注释：吃到行尾
    const lc = p.lineComment.find((c) => rest.startsWith(c));
    if (lc !== undefined) {
      push("cm", rest);
      break;
    }

    // ③ 块注释开始
    if (rest.startsWith(p.blockOpen)) {
      inBlock = true;
      const after = i + p.blockOpen.length;
      // 同一行里可能马上又结束
      const end = line.indexOf(p.blockClose, after);
      if (end < 0) {
        push("cm", line.slice(i));
        i = line.length;
      } else {
        const stop = end + p.blockClose.length;
        push("cm", line.slice(i, stop));
        i = stop;
        inBlock = false;
      }
      continue;
    }

    // ④ 字符串：单引号 / 双引号 / 反引号（模板串），支持反斜杠转义
    const q = line[i];
    if (q === '"' || q === "'" || q === "`") {
      let j = i + 1;
      while (j < line.length) {
        if (line[j] === "\\") {
          j += 2;
          continue;
        }
        if (line[j] === q) {
          j += 1;
          break;
        }
        j += 1;
      }
      push("st", line.slice(i, j));
      i = j;
      continue;
    }

    // ⑤ 数字：不以标识符字符开头的一串数字（含 0x / 0b / 小数点 / 下划线 / 后缀）
    if (/[0-9]/.test(line[i]) && (i === 0 || !/[\w$]/.test(line[i - 1]))) {
      const m = /^[0-9][0-9a-fA-FxXbBoO_]*(\.[0-9_]+)?([eE][+-]?[0-9]+)?[a-zA-Z]*/.exec(rest);
      if (m && m[0] !== "") {
        push("nu", m[0]);
        i += m[0].length;
        continue;
      }
    }

    // ⑥ 标识符 / 关键字 / 函数名
    if (/[\w$]/.test(line[i])) {
      const m = /^[\w$]+/.exec(rest);
      const word = m ? m[0] : line[i];
      const next = i + word.length;
      if (KEYWORDS.has(word)) {
        push("kw", word);
      } else if (line[next] === "(") {
        push("fn", word); // 后面紧跟左括号 ⇒ 当函数名高亮
      } else {
        push("pl", word);
      }
      i = next;
      continue;
    }

    // ⑦ 其余（空白、运算符、标点）
    push("pl", line[i]);
    i += 1;
  }

  return { parts, inBlock };
}

/**
 * 渲染一份源码。
 *
 * ── 两条路径（2026-11-13 起）─────────────────────────────────────────────
 * ① **精确路径**：调用方先 `await` 拿到 `highlightLines()` 的结果（highlight.js
 *    193 种语言），传进 `hl`。每个字符的着色来自该语言自己的语法。
 * ② **安全网**：`hl` 为 `null`（库不认这门语言 / 库抛异常 / 行数对不上）
 *    时，回落到本文件的老 tokenizer（五类配色）。
 *
 * 两条路径产出的 DOM 结构**完全一致**（`code-line` > `code-no` + `code-src` > span），
 * 所以行号、选中复制、超限提示、CSS 全都共用一套，不会出现"换个语言换种排版"。
 */
export function renderCode(
  container: HTMLElement,
  source: string,
  fileName: string,
  /** 实际用的编码，只为写进返回结果（渲染本身不关心编码） */
  encoding = "utf-8",
  /** highlight.js 的逐行片段（`null` = 走老 tokenizer），见 `code-highlight.ts` */
  hl: Array<Array<{ kind: SpanKind; s: string }>> | null = null,
): CodeRenderOutcome {
  const language = codeLanguageOf(fileName);
  const profile = profileOf(fileName);

  // 统一行尾：Windows 文件多是 CRLF，`split("\n")` 后每行尾部会留一个 \r，
  // 它进 DOM 后被 `white-space: pre` 当零宽字符吃掉、看不见，但会让 `textContent`
  // 里混进 \r ⇒ 片段命中率比对时对不上。这里一次抹掉。
  const allLines = source.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  const lines = allLines.slice(0, MAX_LINES);
  const truncated = Math.max(0, allLines.length - lines.length);

  const pre = document.createElement("pre");
  pre.className = "study-doc__flow study-doc__code";
  pre.dataset.language = language;
  // 自检与排障要靠它分辨"这次到底走了哪条路"：精确语法 / 老兜底。
  pre.dataset.highlight = hl === null ? "fallback" : "hljs";

  // 语言角标：放一行小字说明"这是什么语言"，源码阅读时第一眼就知道。
  const badge = document.createElement("span");
  badge.className = "study-doc__code-lang";
  badge.textContent = language;
  pre.appendChild(badge);

  // 老 tokenizer 要跨行记住"还在块注释里"，所以状态提到循环外。
  // 走精确路径时它不被使用（每行的片段已经现成）。
  let inBlock = false;
  for (let n = 0; n < lines.length; n += 1) {
    const row = document.createElement("span");
    row.className = "study-doc__code-line";
    // 行号用 CSS 伪元素画不出来（要内容可变），所以放一个真实节点，
    // 且**不可选中**（`user-select:none`）—— 用户复制代码时不该带上行号。
    const no = document.createElement("span");
    no.className = "study-doc__code-no";
    no.textContent = String(n + 1);
    row.appendChild(no);

    const code = document.createElement("span");
    code.className = "study-doc__code-src";

    // `hl` 的行数已在 `highlightLines` 里校验过等于原文行数，
    // 这里再取一次兜底：万一传进来的矩阵比预期短，缺的行按原文补。
    const parts = hl === null ? null : (hl[n] ?? null);
    if (parts === null) {
      const r = tokenizeLine(lines[n], profile, inBlock);
      inBlock = r.inBlock;
      for (const part of r.parts) code.appendChild(span(part.kind, part.s));
    } else {
      for (const part of parts) code.appendChild(span(part.kind, part.s));
    }
    // 空行：给一个零宽空格，否则行盒高度塌成 0，整份文件的空行都消失了
    if (code.childNodes.length === 0) code.appendChild(span("pl", " "));
    row.appendChild(code);
    pre.appendChild(row);
  }

  if (truncated > 0) {
    const more = document.createElement("span");
    more.className = "study-doc__code-more";
    // 千分位跟着界面语言：德语是 1.234，法语是 1 234（不传 locale 会跟系统走，与界面不一致）
    more.textContent = t('coder.renderCode.01', {
      p1: truncated.toLocaleString(currentLocale()),
      p2: MAX_LINES.toLocaleString(currentLocale()),
    });
    pre.appendChild(more);
  }

  container.appendChild(pre);
  return {
    text: container.textContent ?? "",
    language,
    lines: allLines.length,
    truncated,
    encoding,
  };
}

/**
 * 给 `data` 格式（json / yaml / toml …）用的：能格式化就格式化，不能就原样。
 *
 * 为什么只格式化 JSON：YAML/TOML 没有标准的"只改排版不改语义"重排器
 * （手写一个会丢注释、改锚点）。JSON 是唯一能安全重排的 —— 而它恰好也是
 * 压缩成一行丢进学习区最常见的那种（`package.json`、接口返回体）。
 * 格式化失败说明这份 JSON 本身是坏的，那时原样显示比报错更有用。
 */
export function prettifyJson(source: string): { text: string; pretty: boolean } {
  try {
    const obj: unknown = JSON.parse(source);
    return { text: JSON.stringify(obj, null, 2), pretty: true };
  } catch {
    return { text: source, pretty: false };
  }
}

/**
 * 把 ArrayBuffer 解成文本并渲染成源码块（`code` / `data` 两个格式共用）。
 *
 * ── 为什么它变成了 `async`（2026-11-13）──────────────────────────────────
 * 精确高亮要 highlight.js（全量 193 种语言，minify 1057.6 KB）。它**绝不能**
 * 跟着首屏下载，所以只能在这里 `await import()`：打开第一份源码文件时多一次
 * 本地文件加载（估 100 ms 内），之后模块被缓存、再开就没有这一下。
 * 首屏减负纪律见 `render/index.ts` 文件头。
 *
 * ── 加载失败怎么办 ──────────────────────────────────────────────────────
 * 打包后的路径是本地的（CSP `'self'`），理论上不会失联；但**一旦失联不许
 * 变成"打不开文件"** —— 退回老 tokenizer，用户看到的是"颜色朴素但内容完整"，
 * 而不是一张错误卡。这条是整个改动里最该守住的退路。
 */
export async function renderCodeBytes(
  container: HTMLElement,
  bytes: ArrayBuffer,
  fileName: string,
  opts: { prettyJson?: boolean } = {},
): Promise<CodeRenderOutcome> {
  // 非文本直接在这里挡住 —— 别把二进制喂进 tokenizer（会生成一屏控制字符）。
  if (!looksLikeText(bytes)) {
    const notice = document.createElement("div");
    notice.className = "study-doc__fallback";
    notice.textContent = t('coder.renderCodeBytes.01', { fileName: fileName });
    container.appendChild(notice);
    return {
      text: container.textContent ?? "",
      language: codeLanguageOf(fileName),
      lines: 0,
      truncated: 0,
      encoding: "unknown",
    };
  }

  const dec = decodeTextSmart(bytes);
  let src = dec.text;
  if (opts.prettyJson === true) src = prettifyJson(src).text;

  // 只对**前 MAX_LINES 行**做精确高亮：库对 2 万行实测 200 ms，
  // 但那是"把整份丢进去"。这里先截断再高亮，省掉"亮点在第 8 万行"的白算；
  // 同时保证 `renderCode` 收到的行数与它自己算出的行数一致（否则行数校验会打架）。
  const head = src.split("\n").slice(0, MAX_LINES).join("\n");
  let hl: Array<Array<{ kind: SpanKind; s: string }>> | null = null;
  try {
    const mod = (await import("./code-highlight")) as typeof import("./code-highlight");
    hl = mod.highlightLines(head, fileName);
    if (hl === null) {
      console.warn(`[ui:code] 精确高亮不可用，已退回五类配色：${fileName}`);
    }
  } catch (e) {
    // 模块本身都拉不起来（打包缺失 / 磁盘读失败）—— 只记一笔，绝不抛给上层。
    console.warn("[ui:code] 精确高亮模块加载失败，已退回五类配色：", e);
    hl = null;
  }

  return renderCode(container, src, fileName, dec.encoding, hl);
}
