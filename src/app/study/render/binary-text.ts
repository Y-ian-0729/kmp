// KMP 学习区 · 二进制文档的"尽力抽正文"（2026-11-12 Office 纯前端批）
//
// 服务对象：`.doc` / `.dot` / `.wps` / `.wpt`（OLE2 复合文档）、`.rtf`、`.odt` / `.ott`
// 以及老式 `.ppt` / `.odp`。这些格式**没有纯前端的排版渲染器**可用
// （pptx-preview 只认 OOXML zip，docx-preview 只认 .docx），
// 而用户的要求是「在 KMP 里面打开，不装 Office 也能看」⇒ 只能给正文文本。
//
// ── 这里给的是"正文"，不是"排版" ────────────────────────────────────────
// 表格线、分栏、页眉页脚、图片位置全部丢失。所以**每一个用到这里的地方
// 都必须在页面上写清这一点**（见 `renderExtractedText` 的 `note`）——
// 让用户以为"这就是原文件的样子"，比不给他看更糟。
//
// ── 为什么 .doc 是"采样"而不是"解析" ────────────────────────────────────
// .doc 的正文在 OLE2 的 WordDocument 流里，是 UTF-16LE 的片段序列，
// 长度靠 FIB 里的一堆偏移去推（还要处理 piece table、fast-save 增量）。
// 真解析要引一个 ole 库 + 实现 piece table，为了看一段文字不值。
// 退回"从整个文件里扫出成片的可读 UTF-16 字符"，代价是顺序大体对、偶尔夹几段噪声。
//
// ⚠ 与 Rust 侧 `parse.rs::doc_binary_scrape` **同口径**（那段有更详细的教训记录）：
//   ① 只留 ≥ MIN_RUN 个字符的连续段（太短的几乎都是二进制块里巧合撞上的字）；
//   ② 每个码元前进 2 字节，不可读时也前进 2 —— 前进 1 会让 `字 00` 里的 `00`
//      被当成下一码元的低字节，两段正文粘成一段；
//   ③ 按"段长降序取前 N 段"再"按出现位置排回"，长度才是正文与噪声的分界线。

import { t } from '../../locale';

const MIN_RUN = 4;
const KEEP_RUNS = 800;

/** 可打印 ASCII + 常用全角标点 + 常见符号 ⇒ 算正文。 */
function isReadable(c: number): boolean {
  if (c >= 0x20 && c < 0x7f) return true;
  if (c === 0x09 || c === 0x0a || c === 0x0d) return true;
  // CJK 汉字 / 假名 / 全角标点 / 常用符号
  if (c >= 0x4e00 && c <= 0x9fff) return true;
  if (c >= 0x3000 && c <= 0x303f) return true;
  if (c >= 0xff00 && c <= 0xffef) return true;
  if (c >= 0x2000 && c <= 0x206f) return true;
  // ⚠ 故意**不**放行 0x00A0–0x00FF（Latin-1 补充区）。
  //   中文正文里的 °、±、¥ 一律写全角（0xFF00 区已经覆盖），而那一区恰恰是
  //   `.doc` 二进制里格式表/字体名最常「撞」出来的垃圾（`ÿ`、`´`、`¥`）。
  //   放行它会让乱码段一路连成整段，比切断它更糟。
  if (c === 0x25a1 || c === 0x3013) return true;
  return false;
}

/** 中文标点（判断"短段是不是真话"用，半角括号不算）。 */
const CJK_PUNCT = /[。，、：；！？（）〔〕【】《》〈〉「」『』“”‘’…—·]/;
/** 汉字（含扩展 A 区，够用了）。 */
const CJK_CHAR = /[\u3400-\u4dbf\u4e00-\u9fff]/;

/**
 * 短段是不是真话？
 *
 * 采样的固有代价：二进制里的字节也可能拼出成片的汉字（`覘覘覘粘嵬U` 这种）。
 * 但乱码有个稳定的特征 —— **没有标点、没有数字、没有拉丁字母**，而且整段都是汉字。
 * 真正文里几乎总会有其中至少一种（`5、上版操作`、`2022-10-20`、`批准Approved by`）。
 *
 * 所以：长度 ≥16 的段直接留（够长就够可信）；短的必须过这条判据。
 */
function looksLikeRealText(s: string): boolean {
  const hasPunct = CJK_PUNCT.test(s);
  const hasLatinOrDigit = /[0-9A-Za-z]/.test(s);
  if (s.length >= 16) {
    // 长段一般可直接信 —— **除非**它整段都是汉字、一个标点/数字/拉丁字母都没有。
    // 实测 `.doc` 里最顽固的一段噪声就是这种形态：`颧禈袘项禈袘歹禈袘项禈袘项禈袘y`。
    // 真正文写到 16 个字以上几乎不可能不带任何句读（`。`、`，`、`、`、括号、编号）。
    return hasPunct || hasLatinOrDigit;
  }
  if (hasPunct) return true;
  const cjk = (s.match(new RegExp(CJK_CHAR.source, "g")) ?? []).length;
  // 汉字很少 + 有拉丁/数字 ⇒ 像「2022-10-20」「批准Approved by」
  return hasLatinOrDigit && cjk <= 4;
}

/** 从 OLE2 `.doc` 的字节里抠正文（UTF-16LE 采样）。 */
export function scrapeDocText(bytes: Uint8Array): string[] {
  const runs: Array<{ at: number; text: string }> = [];
  let run = "";
  let runStart = 0;
  let i = 0;
  while (i + 1 < bytes.length) {
    const lo = bytes[i] ?? 0;
    const hi = bytes[i + 1] ?? 0;
    const cp = lo | (hi << 8);
    if (isReadable(cp)) {
      if (run === "") runStart = i;
      run += String.fromCharCode(cp);
    } else if (run.length >= MIN_RUN) {
      runs.push({ at: runStart, text: run });
      run = "";
    } else {
      run = "";
    }
    i += 2;
  }
  if (run.length >= MIN_RUN) runs.push({ at: runStart, text: run });

  runs.sort((a, b) => b.text.length - a.text.length);
  const kept = runs.slice(0, KEEP_RUNS);
  kept.sort((a, b) => a.at - b.at);

  // 去噪 + 去重：`.doc` 会把同一段文字在多个流里存好几遍
  // （`袅袈袈脬藡袈袈` 这种重复出现在实测里出现过十几次）。
  const seen = new Set<string>();
  const out: string[] = [];
  for (const r of kept) {
    const t = r.text.trim();
    if (t === "" || !looksLikeRealText(t)) continue;
    if (seen.has(t)) continue;
    seen.add(t);
    out.push(t);
  }
  return out;
}

/**
 * RTF → 纯文本。
 *
 * RTF 是纯 ASCII 的标记语言：`\控制字`、`{\组 ...}`、`\'hh`（单字节）与
 * `\uNNNN?`（Unicode 码位）。去标记就是正文，且**顺序准确** —— 所以 `.rtf`
 * 是三种老格式里唯一能给出"可靠正文"的那个。
 */
export function rtfToText(src: string): string {
  let out = "";
  let i = 0;
  // 跳过 `{\fonttbl ...}` / `{\colortbl ...}` / `{\stylesheet ...}` 这类
  // 只描述格式、没有正文的组（否则首行会出现 "Arial;" 这种字体名）。
  const skipGroup = (start: number): number => {
    let depth = 0;
    for (let j = start; j < src.length; j++) {
      const ch = src[j];
      if (ch === "{") depth++;
      else if (ch === "}") {
        depth--;
        if (depth === 0) return j;
      }
    }
    return src.length;
  };

  while (i < src.length) {
    const ch = src[i];
    if (ch === "{") {
      // 只对"纯格式组"整块跳过，正文组照常递归展开
      const rest = src.slice(i + 1, i + 12);
      if (/^\\(fonttbl|colortbl|stylesheet|info|pict|header|footer|listtable|listoverridetable)\b/.test(rest)) {
        i = skipGroup(i) + 1;
        continue;
      }
      i++;
      continue;
    }
    if (ch === "}") {
      i++;
      continue;
    }
    if (ch === "\\") {
      const next = src[i + 1] ?? "";
      if (next === "'") {
        // \'hh：单字节，按 cp1252 近似（中文 RTF 里多由 \uNNNN 承载）
        const hex = src.slice(i + 2, i + 4);
        const code = parseInt(hex, 16);
        if (!Number.isNaN(code)) out += String.fromCharCode(code);
        i += 4;
        continue;
      }
      if (next === "u") {
        // \uNNNN?：带符号 16 位 Unicode 码位，后面那个 ? 是给老阅读器的占位
        const m = /^\\u(-?\d{1,6})\s?\??/.exec(src.slice(i));
        if (m !== null) {
          let cp = parseInt(m[1] ?? "0", 10);
          if (cp < 0) cp += 65536;
          out += String.fromCharCode(cp);
          i += m[0].length;
          continue;
        }
      }
      if (next === "\\" || next === "{" || next === "}") {
        out += next;
        i += 2;
        continue;
      }
      if (next === "*") {
        i += 2;
        continue;
      }
      // 普通控制字：\word[-]?NNN[空格]
      const m = /^\\([a-zA-Z]+)(-?\d+)?[ ]?/.exec(src.slice(i));
      if (m !== null) {
        const word = m[1] ?? "";
        if (word === "par" || word === "line") out += "\n";
        else if (word === "tab") out += "\t";
        else if (word === "cell" || word === "row") out += " ";
        i += m[0].length;
        continue;
      }
      i += 2;
      continue;
    }
    if (ch === "\r") {
      i++;
      continue;
    }
    if (ch === "\n") {
      out += "\n";
      i++;
      continue;
    }
    out += ch;
    i++;
  }
  return out;
}

/** 把一段 XML/HTML 标记剥成纯文本（按块级标签断行）。 */
export function markupToText(xml: string): string {
  return xml
    .replace(/<\/(?:w:p|text:p|text:h|a:p|p|div|br|tr)\s*>/gi, "\n")
    .replace(/<w:tab\s*\/>/gi, "\t")
    .replace(/<[^>]*>/g, "")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&#(\d+);/g, (_, d: string) => String.fromCharCode(Number(d)))
    .replace(/&amp;/g, "&")
    .replace(/\n{3,}/g, "\n\n");
}

/**
 * 把抽出来的正文渲染进容器，并在**最上面**写明"这是抽出来的文字，不是原件排版"。
 *
 * @param note 一句人话，说明这份文件为什么会退化成文本、能怎么补救
 * @returns 容器的 textContent（判据1 的 T_dom）
 */
export function renderExtractedText(
  container: HTMLElement,
  paragraphs: string[],
  fileName: string,
  note: string,
): string {
  const box = document.createElement("div");
  box.className = "study-doc__extract";

  const head = document.createElement("div");
  head.className = "study-doc__extract-head";
  const title = document.createElement("span");
  title.className = "study-doc__extract-title";
  title.textContent = t('bintext.renderExtractedText.01', { fileName: fileName });
  const why = document.createElement("span");
  why.className = "study-doc__extract-note";
  why.textContent = note;
  head.appendChild(title);
  head.appendChild(why);
  box.appendChild(head);

  const body = document.createElement("div");
  body.className = "study-doc__extract-body";
  // 段内换行用 textContent 的 \n + CSS `white-space: pre-wrap` 保住；
  // 绝不 innerHTML —— 正文里出现 `<` 是正常内容，不是标记。
  for (const p of paragraphs) {
    const el = document.createElement("p");
    el.className = "study-doc__extract-p";
    el.textContent = p;
    body.appendChild(el);
  }
  box.appendChild(body);
  container.appendChild(box);
  return container.textContent ?? "";
}
