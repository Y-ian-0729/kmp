#!/usr/bin/env node
/**
 * README 八语种体检。
 *
 * 为什么值得单独一个脚本：README 是**仓库门口**，它坏掉不会让任何测试变红。
 * 而多语种 README 有四类特有的坏法，全都编译得过、链接点得开，只是内容悄悄错位：
 *
 *   ① 语言切换器缺项 —— 从德语页面永远回不到法语页面（单向门）
 *   ② 内部锚点失效 —— `[许可](#许可)` 指向一个已经改名的标题，点了不跳
 *   ③ 各语种小节数不一致 —— 某个语种少翻一整节，读那份的人永远看不到那段
 *   ④ 简体中文残留 —— 机器翻完漏掉的整句
 *
 * 用法：
 *   node tools/audit_readme_locales.mjs          体检（CI 里跑这一条）
 *   node tools/audit_readme_locales.mjs --strict 把警告也当失败
 */

import fs from "fs";
import path from "path";
import { fileURLToPath } from "url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..");

/** 语种表。`file` 是根目录下的文件名，`label` 是切换器里显示的名字。 */
const LOCALES = [
  { code: "zh-CN", file: "README.md", label: "中文" },
  { code: "en", file: "README.en.md", label: "English" },
  { code: "ja", file: "README.ja.md", label: "日本語" },
  { code: "ko", file: "README.ko.md", label: "한국어" },
  { code: "th", file: "README.th.md", label: "ไทย" },
  { code: "de", file: "README.de.md", label: "Deutsch" },
  { code: "es", file: "README.es.md", label: "Español" },
  { code: "fr", file: "README.fr.md", label: "Français" },
];

const problems = [];
const warnings = [];
const fail = (m) => problems.push(m);
const warn = (m) => warnings.push(m);

// ── 工具 ────────────────────────────────────────────────────────────

/** GitHub 的锚点规则：小写、去标点、空格变连字符。 */
function slugify(heading) {
  return heading
    .trim()
    .toLowerCase()
    // 去掉行内代码/链接的标记，但保留其中的文字
    .replace(/`([^`]*)`/g, "$1")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    // 保留字母、数字、组合符号（\p{M} —— 泰语的元音与声调符号是 Mn 类，
    // 不是 L 类，漏掉它们会把 «สัญญาอนุญาต» 削成 «สญญาอนุญาต»，
    // 于是「标题存在但锚点对不上」这种假红就出来了）、空格、连字符、下划线
    .replace(/[^\p{L}\p{N}\p{M}\s_-]/gu, "")
    .replace(/\s+/g, "-");
}

/** 提取 markdown 里所有二级及更深的标题。 */
function headings(text) {
  const out = [];
  for (const line of text.split("\n")) {
    const m = /^(#{2,6})\s+(.*)$/.exec(line);
    if (m) out.push({ level: m[1].length, text: m[2].replace(/\s+#+\s*$/, "").trim() });
  }
  return out;
}

/** 提取所有站内锚点链接 `[文字](#锚点)`。 */
function anchorLinks(text) {
  const out = [];
  const re = /\[([^\]]*)\]\(#([^)]+)\)/g;
  let m;
  while ((m = re.exec(text))) out.push({ text: m[1], anchor: m[2] });
  return out;
}

/**
 * 数各种 Markdown 构件的个数。
 *
 * 为什么要数「有序列表」「代码围栏」这些而不只数标题：一个语种漏翻「已知限制」
 * 里的三条，标题数完全一样、锚点也对得上，只有这几条列表会少。反过来，行数
 * 差 4 行也可能是正常的（泰语一个段落会被拆成两句），所以按构件数比、不按行数比。
 */
function shape(text) {
  const ls = text.split("\n");
  return {
    h2: ls.filter((l) => /^##\s/.test(l)).length,
    h3: ls.filter((l) => /^###\s/.test(l)).length,
    ord: ls.filter((l) => /^\d+\.\s/.test(l)).length,
    unord: ls.filter((l) => /^\s*[-*]\s/.test(l)).length,
    fence: ls.filter((l) => l.trim().startsWith("```")).length,
    row: ls.filter((l) => l.trim().startsWith("|")).length,
    quote: ls.filter((l) => l.trim().startsWith(">")).length,
    hr: ls.filter((l) => l.trim() === "---").length,
  };
}

// ── 逐文件检查 ──────────────────────────────────────────────────────

const stats = [];

for (const loc of LOCALES) {
  const abs = path.join(ROOT, loc.file);
  if (!fs.existsSync(abs)) {
    fail(`缺文件：${loc.file}`);
    continue;
  }
  const raw = fs.readFileSync(abs, "utf8");

  // ① BOM / CRLF —— 与 .gitattributes 的 `* text=auto eol=lf` 对齐
  if (raw.charCodeAt(0) === 0xfeff) fail(`${loc.file}：有 BOM`);
  if (raw.includes("\r\n")) fail(`${loc.file}：含 CRLF（仓库统一 LF）`);

  const text = raw.replace(/^\ufeff/, "");

  // ② 语言切换器：第一行必须有一条完整、无缺项的切换栏
  const firstLine = text.split("\n").find((l) => l.trim() !== "") ?? "";
  if (!/\]\(README(\.\w{2})?\.md\)/.test(firstLine)) {
    fail(`${loc.file}：首行不是语言切换器（实际是「${firstLine.slice(0, 50)}」）`);
  } else {
    // 本语种自己不设链接（设了就是自指），但**必须加粗**，否则用户不知道
    // 自己在哪一页。其余 7 个语种必须都能点到 —— 少一个就是单向门。
    for (const other of LOCALES) {
      if (other.code === loc.code) continue;
      if (!firstLine.includes(`](${other.file})`)) {
        fail(`${loc.file}：切换器缺 ${other.file}（${other.label} 从这一页进不去）`);
      }
    }
    if (!firstLine.includes(`**${loc.label}**`)) {
      warn(`${loc.file}：切换器里本语种「${loc.label}」没加粗`);
    }
    // 自指链接也算错：`[中文](README.md)` 在 README.md 里点了只会重载
    const selfRe = new RegExp(`\\[[^\\]]*\\]\\(${loc.file.replace(/\./g, "\\.")}\\)`);
    if (selfRe.test(firstLine)) {
      warn(`${loc.file}：切换器里有指向自己的链接（应为加粗纯文本）`);
    }
  }

  // ③ 内部锚点必须落在真实标题上
  const hs = headings(text);
  const slugs = new Set(hs.map((h) => slugify(h.text)));
  for (const { text: label, anchor } of anchorLinks(text)) {
    if (!slugs.has(anchor.toLowerCase())) {
      fail(`${loc.file}：锚点 [${label}](#${anchor}) 找不到对应标题`);
    }
  }

  // ④ 简体中文残留（中文本体除外；日文里的汉字是正确译文，不能一律按「有汉字」判）
  if (loc.code !== "zh-CN") {
    // 只在拉丁/谚文/泰文语境里查：出现成串的简体专用字就算残留
    const SIMPLIFIED_ONLY = /[这个没为对说时过来还进发现问关系应学习让样么样]/g;
    const lines = text.split("\n");
    lines.forEach((line, i) => {
      // 代码块、链接路径、切换器行跳过
      if (/^\s*(```|\||>|!\[)/.test(line)) return;
      if (/\]\(README\./.test(line)) return;
      if (loc.code === "ja" && /[\u3040-\u30ff]/.test(line)) return; // 日语行不查
      const hits = line.match(SIMPLIFIED_ONLY);
      if (hits && hits.length >= 3) {
        warn(`${loc.file}:${i + 1} 疑似中文残留：${line.trim().slice(0, 60)}`);
      }
    });
  }

  stats.push({
    file: loc.file,
    code: loc.code,
    lines: text.split("\n").length,
    shape: shape(text),
  });
}

// ── 跨语种结构对齐 ──────────────────────────────────────────────────

const zhStat = stats.find((s) => s.code === "zh-CN");
if (zhStat) {
  const base = zhStat.shape;
  const NAMES = {
    h2: "二级标题",
    h3: "三级标题",
    ord: "有序列表项",
    unord: "无序列表项",
    fence: "代码围栏",
    row: "表格行",
    quote: "引用块",
    hr: "分隔线",
  };
  for (const s of stats) {
    if (s.code === "zh-CN") continue;
    for (const k of Object.keys(base)) {
      if (s.shape[k] !== base[k]) {
        fail(`${s.file}：${NAMES[k]} ${s.shape[k]} 个，中文是 ${base[k]} 个`);
      }
    }
  }
}

// ── 报告 ────────────────────────────────────────────────────────────

console.log("\nREADME 多语种体检\n");
console.log("  文件              语种    行数   H2  列表  表格  代码块");
for (const s of stats) {
  console.log(
    `  ${s.file.padEnd(17)} ${s.code.padEnd(6)} ${String(s.lines).padStart(4)} ` +
      `${String(s.shape.h2).padStart(4)} ${String(s.shape.ord + s.shape.unord).padStart(5)} ` +
      `${String(s.shape.row).padStart(5)} ${String(s.shape.fence).padStart(6)}`,
  );
}

if (warnings.length) {
  console.log(`\n  警告 ${warnings.length} 条：`);
  for (const w of warnings) console.log(`    · ${w}`);
}
if (problems.length) {
  console.log(`\n  ❌ 问题 ${problems.length} 条：`);
  for (const p of problems) console.log(`    · ${p}`);
  process.exit(1);
}

const strict = process.argv.includes("--strict");
if (strict && warnings.length) {
  console.log("\n  ❌ --strict：警告也算失败");
  process.exit(1);
}

console.log(`\n  ✅ ${stats.length} 个语种 README 齐、切换器完整、锚点全部有效、结构一致\n`);
