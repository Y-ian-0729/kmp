// KMP 学习区 · 字节是不是文本？（2026-11-12 格式扩展批）
//
// 为什么单独一个文件、而不是在渲染器里各写一遍 --------------------------
// "这段字节能不能当文本读"是**同一个判断**，至少三个地方要问它：
//   · `code.ts` / `flow.ts`：拿到源码或 txt 的真身
//   · `office.ts`：`.csv` 要判断编码、`.doc` 抠不出字时要判断"其实是不是伪装的 txt"
//   · 兜底卡片：`unknown` 里有一半其实是改错扩展名的文本文件
// 三处各写一份的后果是：阈值不一致 ⇒ 同一份文件在一个入口能读、另一个入口报"不是文本"。
//
// ⚠ 这个判断只做**廉价**的采样，不解码全文 —— 它要在渲染前同步跑完，
//   不能为了判断"是不是 GBK"把 80MB 的日志全解一遍。

import { t } from '../../locale';

/**
 * 中文环境最常见的两种非 UTF-8 编码。
 *
 * 为什么要认 GBK：KMP 的用户是国内学生，资料里 `.txt` / `.csv` / 老 `.html`
 * 有相当比例是 GBK（Windows 记事本默认就是）。以前一律 `TextDecoder('utf-8')`，
 * GBK 中文会解出一屏 `锟斤拷`——用户会认为"这软件打不开我的文件"。
 * 这是本批修掉的最实际的痛点之一。
 */
export type TextEncoding = "utf-8" | "gb18030";

export interface TextDecodeResult {
  text: string;
  /** 实际用的编码（写进自检/排障证据：解出乱码时第一件事就是看这个） */
  encoding: TextEncoding;
  /** 是否含替换字符 U+FFFD（有值说明编码猜错了，UI 可以提示"可能是别的编码"） */
  lossy: boolean;
}

/** 前 N 字节里"不像文本"的字节占比超过这个就判非文本。 */
const NON_TEXT_RATIO_MAX = 0.05;
/** 采样长度：64KB 足够撞到中文 / 控制字符，又快到可以同步跑。 */
const SAMPLE_BYTES = 64 * 1024;

/**
 * 粗略判断是不是文本。
 *
 * 判据（任何一条命中即否）：
 *   · 开头带 NUL 字节 → 二进制（所有主流二进制格式开头附近都有 0x00）
 *   · 控制字符（0x00-0x08 / 0x0E-0x1F，允许 \t \n \r）占比 > 5%
 *
 * 为什么不用"UTF-8 能否解码"来判：GBK 文件大多也能被 `fatal:false` 解成
 * 乱码但不抛错；而真二进制（比如小图片）往往碰巧也是合法 UTF-8 字节序列。
 * 按控制字符占比判，两条都躲得干净。
 */
export function looksLikeText(bytes: ArrayBuffer): boolean {
  const n = Math.min(bytes.byteLength, SAMPLE_BYTES);
  if (n === 0) return true; // 空文件当文本（渲染为空态，不报错）
  const b = new Uint8Array(bytes, 0, n);
  let ctrl = 0;
  for (let i = 0; i < n; i += 1) {
    const c = b[i];
    if (c === 0) return false; // NUL 直接否决
    // 允许 \t(9) \n(10) \r(13)
    if (c < 0x09 || (c > 0x0d && c < 0x20) || c === 0x7f) ctrl += 1;
  }
  return ctrl / n <= NON_TEXT_RATIO_MAX;
}

/**
 * 挑一种能解出来的编码并解码。
 *
 * 顺序：先 UTF-8（`fatal:true`，严格）→ 失败再 GB18030。
 * 为什么 UTF-8 要 `fatal:true`：宽松模式几乎**不会**失败（坏字节变成 U+FFFD），
 * 那样就永远轮不到 GBK 分支 —— 等于 GBK 支持形同虚设。
 *
 * `fatal:true` 还有第二个用处：解出来的文本里**不会**混入 U+FFFD，
 * 那么"lossy"就真能代表"两种编码都猜错了"，这个信号才有意义。
 */
export function decodeTextSmart(bytes: ArrayBuffer): TextDecodeResult {
  // BOM 优先：带 BOM 就是明确声明了编码，不要去猜。
  const head = new Uint8Array(bytes, 0, Math.min(3, bytes.byteLength));
  if (head.length >= 3 && head[0] === 0xef && head[1] === 0xbb && head[2] === 0xbf) {
    return { text: new TextDecoder("utf-8").decode(bytes), encoding: "utf-8", lossy: false };
  }

  try {
    // `fatal:true` ⇒ 严格；BOM 已在上分支处理，这里让 TextDecoder 自己吃掉残留 BOM
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    return { text, encoding: "utf-8", lossy: false };
  } catch {
    // UTF-8 不成立，退 GB18030（GBK 的超集，且浏览器内置）
    try {
      const text = new TextDecoder("gb18030", { fatal: true }).decode(bytes);
      return { text, encoding: "gb18030", lossy: false };
    } catch {
      // 两种都严格失败 ⇒ 很可能不是文本。仍给出一个能显示的结果（宽松 UTF-8），
      // 由调用方根据 `looksLikeText` 决定要不要显示"这不是文本"。
      return {
        text: new TextDecoder("utf-8").decode(bytes),
        encoding: "utf-8",
        lossy: true,
      };
    }
  }
}

/** 常用语言的扩展名 → 显示名（`code.ts` 标题栏用）。 */
export function codeLanguageOf(fileName: string): string {
  const dot = fileName.lastIndexOf(".");
  const base = fileName.slice(Math.max(dot, 0) + 1).toLowerCase();
  const whole = fileName.toLowerCase();
  const map: Record<string, string> = {
    rs: "Rust", ts: "TypeScript", tsx: "TypeScript (TSX)", js: "JavaScript",
    jsx: "JavaScript (JSX)", mjs: "JavaScript", cjs: "JavaScript", vue: "Vue",
    svelte: "Svelte", py: "Python", pyw: "Python", java: "Java", kt: "Kotlin",
    kts: "Kotlin", scala: "Scala", groovy: "Groovy", go: "Go", c: "C", h: t('textdetect.map.01'),
    cc: "C++", cpp: "C++", cxx: "C++", hpp: t('textdetect.map.02'), cs: "C#", fs: "F#",
    vb: "Visual Basic", php: "PHP", rb: "Ruby", pl: "Perl", lua: "Lua", r: "R",
    jl: "Julia", dart: "Dart", swift: "Swift", m: "Objective-C", sh: "Shell",
    bash: "Bash", zsh: "Zsh", ps1: "PowerShell", bat: t('textdetect.map.03'), cmd: t('textdetect.map.04'),
    sql: "SQL", css: "CSS", scss: "SCSS", sass: "Sass", less: "Less",
    asm: t('textdetect.map.05'), s: t('textdetect.map.06'), proto: "Protocol Buffers", graphql: "GraphQL",
    cmake: "CMake", gradle: "Gradle", tex: "LaTeX", bib: "BibTeX", diff: "Diff",
    patch: "Patch", gitignore: "Git ignore", env: t('textdetect.map.07'), json: "JSON",
    jsonc: "JSONC", json5: "JSON5", yaml: "YAML", yml: "YAML", toml: "TOML",
    ini: "INI", cfg: t('textdetect.map.08'), conf: t('textdetect.map.09'), properties: "Properties", xml: "XML",
    html: "HTML", htm: "HTML",
  };
  if (whole === "dockerfile") return "Dockerfile";
  if (whole === "makefile") return "Makefile";
  if (whole === "cmakelists.txt") return "CMake";
  return map[base] ?? (base === "" ? t('textdetect.codeLanguageOf.01') : base.toUpperCase());
}
