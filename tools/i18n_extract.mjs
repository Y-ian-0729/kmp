#!/usr/bin/env node
/**
 * i18n 抽取器（2026-12-07 · i18n P2）
 *
 * ── 它解决什么 ────────────────────────────────────────────────────────
 * 方案 §7.3 立的规矩是「**先抽后翻**，不边抽边翻」。原因不是洁癖：
 *   · 抽取是**纯机械**的（AST 找字面量），可 review、可门禁、可回滚；
 *   · 翻译是**语义**的，错了只能靠人发现；
 *   · 混在一起，一个 PR 里既改代码结构又改文案，review 时**分不清
 *     哪句是原文、哪句是译文** —— 这是多语种项目最常见的返工来源。
 *
 * 所以这个脚本**只读不写**：它不改任何源文件，只产出一份清单，
 * 告诉你「哪些字面量还没抽、它们在哪、同一句出现在几个地方」。
 * 真正的替换由人（或后续的 `i18n_apply`）按清单逐条做。
 *
 * ── 为什么用 TypeScript AST 而不是正则 ────────────────────────────────
 * 这个仓里中文最多的地方是**注释**（`card-kind.ts` 一个文件 100 行里
 * 有 50 行中文注释，写的是"为什么这么分色"这类设计理由 —— 它们恰恰
 * 是最该保留的）。正则分不清 `'名词'` 和 `// 名词`，会把设计注释
 * 也算成待翻译文案，报出来的量虚高 3 倍，人看一眼就不信了。
 * AST 天然只看字面量节点，注释根本不是节点。
 *
 * ── 判据（哪些中文算「待翻译」）───────────────────────────────────────
 * 算：
 *   · 字符串字面量 / 无插值模板串里含汉字，且用在「值」的位置；
 *   · 带插值的模板串（单独标 `hasExpr`，因为它们要改造成 `{name}` 占位符，
 *     比纯字符串难一档，得单独排期）。
 * 不算（每一条都是踩过或想过的坑，别随手删）：
 *   · 注释 / JSDoc —— AST 里不存在；
 *   · `log(...)` / `console.*(...)` 的参数 —— 开发期日志不是界面文案，
 *     `log()` 在非 DEV 构建里还是空实现，翻了只是让排障搜不到原句；
 *   · `import ... from '...'` / `export ... from '...'` 的模块路径；
 *   · 对象字面量的 **key**、枚举成员名、`case` 标签、属性访问名 ——
 *     这些是**标识符**，翻了就编译不过；
 *   · 行内含 `// i18n-keep` —— 显式豁免。有的中文**必须**留在代码里当
 *     "值"用（`NAV_TREE.label` 是 `src/phase0.ts` 做 DOM 文本比对的快照），
 *     翻掉等于把自检改瞎。豁免必须写在**那一行**上，让改的人必然看见。
 *   · `src/app/i18n/**` 自身、`src/lab/**`（实验注入脚本不是产品界面）、
 *     `src/selftest/**`（自检只读 DOM 做断言，不产出界面文案）。
 *
 * ── 用法 ──────────────────────────────────────────────────────────────
 *   node tools/i18n_extract.mjs              # 打印摘要 + 写 docs/i18n/backlog.md
 *   node tools/i18n_extract.mjs --json       # 打 JSON 到 stdout（给别的脚本吃）
 *   node tools/i18n_extract.mjs --file a.ts  # 只看一个文件（迁移时最常用）
 *   node tools/i18n_extract.mjs --no-write   # 只打印，不落盘
 */
import { readFileSync, readdirSync, statSync, writeFileSync, existsSync } from "node:fs";
import { resolve, dirname, relative, join } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const HERE = dirname(fileURLToPath(import.meta.url));
const APP = resolve(HERE, "..");
const SRC = resolve(APP, "src");
const OUT = resolve(APP, "docs/i18n");

const argv = process.argv.slice(2);
const wantJson = argv.includes("--json");
const noWrite = argv.includes("--no-write");
const onlyFile = (() => {
  const i = argv.indexOf("--file");
  return i >= 0 ? argv[i + 1] : null;
})();

const CJK = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/;
const HAS_CJK = new RegExp(CJK);

/** 不扫的目录（相对 `src/`，用 `/` 分隔）。理由见文件头「判据」。 */
const SKIP_DIRS = ["app/i18n", "lab", "selftest"];

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    const st = statSync(full);
    if (st.isDirectory()) walk(full, out);
    else out.push(full);
  }
  return out;
}

const allTs = walk(SRC).filter((f) => f.endsWith(".ts") && !f.endsWith(".d.ts"));

/**
 * 一个节点是不是「值位置」的中文字面量。
 *
 * 逐个 parent 判断，而不是靠黑名单正则 —— 白名单式判断漏一个只是少报一处，
 * 黑名单漏一个就是误报，误报会训练出「无视告警」。
 */
function isValuePosition(node) {
  const p = node.parent;
  if (!p) return false;

  // `import x from '...'` / `export * from '...'` / `require('...')`
  if (ts.isImportDeclaration(p) || ts.isExportDeclaration(p)) return false;
  if (ts.isExternalModuleReference(p)) return false;

  // 对象字面量的 key：`{ '名词': 1 }`
  if (ts.isPropertyAssignment(p) && p.name === node) return false;
  // 方法名 / 属性名
  if ((ts.isMethodDeclaration(p) || ts.isPropertyDeclaration(p) || ts.isGetAccessor(p) || ts.isSetAccessor(p)) && p.name === node)
    return false;

  // 枚举成员名 `enum E { 中文 = 1 }`
  if (ts.isEnumMember(p) && p.name === node) return false;

  // `case '中文':`
  if (ts.isCaseClause(p) && p.expression === node) return false;

  // 属性访问 `x['中文']` —— 是取属性，不是文案
  if (ts.isElementAccessExpression(p) && p.argumentExpression === node) return false;

  // 类型位置：`type T = '中文'` / `'中文' extends ...`
  if (ts.isLiteralTypeNode(p)) return false;

  return true;
}

/** 向上找最近的、能当 key 前缀用的声明名（函数名 / 类名 / 变量名）。 */
function enclosingName(node) {
  let cur = node.parent;
  while (cur) {
    if (
      (ts.isFunctionDeclaration(cur) ||
        ts.isMethodDeclaration(cur) ||
        ts.isArrowFunction(cur) ||
        ts.isFunctionExpression(cur) ||
        ts.isClassDeclaration(cur) ||
        ts.isVariableDeclaration(cur) ||
        ts.isPropertyDeclaration(cur)) &&
      cur.name
    ) {
      const n = cur.name.getText();
      // 只取标识符，别把 `a.b[c]` 这种表达式塞进 key
      if (/^[A-Za-z_$][\w$]*$/.test(n)) return n;
    }
    cur = cur.parent;
  }
  return null;
}

/** 调用表达式是否是日志调用（`log(x)` / `console.warn(x)` / `window.console.log`）。 */
function isLogCall(node) {
  let cur = node.parent;
  while (cur && !ts.isStatement(cur)) {
    if (ts.isCallExpression(cur)) {
      const callee = cur.expression.getText();
      if (callee === "log" || /(^|\.)console\.\w+$/.test(callee)) return true;
    }
    cur = cur.parent;
  }
  return false;
}

/** 该位置上面那一行（或同行）有没有 `// i18n-keep`。 */
function hasKeepMark(sf, node) {
  const { line } = sf.getLineAndCharacterOfPosition(node.getStart(sf));
  const lines = sf.getFullText().split("\n");
  // 同行 + 上一行都算（长调用折行时豁免往往写在上方）
  for (const i of [line, line - 1]) {
    if (i < 0 || i >= lines.length) continue;
    if (lines[i].includes("i18n-keep")) return true;
  }
  return false;
}

/** 建议的 key：`<文件基名>.<外围声明>.<序号>`，只作参考，最终由人定。 */
function suggestKey(rel, node) {
  const base = rel.replace(/^.*\//, "").replace(/\.ts$/, "");
  const filePart = base.replace(/[^A-Za-z0-9]+(.)/g, (_, c) => c.toUpperCase()).replace(/^./, (c) => c.toLowerCase());
  const scope = enclosingName(node);
  return scope ? `${filePart}.${scope}` : filePart;
}

const results = [];
/** 同一句中文 → 出现点，用来找"这句在 12 个地方出现过"的复用机会。 */
const byText = new Map();

for (const file of allTs) {
  const rel = relative(SRC, file).split("\\").join("/");
  if (SKIP_DIRS.some((d) => rel === d || rel.startsWith(d + "/"))) continue;
  if (onlyFile && !rel.endsWith(onlyFile) && rel !== onlyFile) continue;

  const code = readFileSync(file, "utf8").replace(/\r\n/g, "\n");
  if (!HAS_CJK.test(code)) continue;

  const sf = ts.createSourceFile(file, code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const lines = code.split("\n");

  const visit = (node) => {
    const isStr = ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node);
    const isTpl = ts.isTemplateExpression(node);
    if (isStr || isTpl) {
      const raw = node.getText(sf);
      if (HAS_CJK.test(raw) && isValuePosition(node) && !isLogCall(node) && !hasKeepMark(sf, node)) {
        const { line } = sf.getLineAndCharacterOfPosition(node.getStart(sf));
        const text = isTpl ? node.head.text + "…" : node.text;
        const entry = {
          file: rel,
          line: line + 1,
          text: isTpl ? text : node.text,
          hasExpr: isTpl,
          exprCount: isTpl ? node.templateSpans.length : 0,
          suggest: suggestKey(rel, node),
          source: lines[line]?.trim() ?? "",
        };
        results.push(entry);
        if (!isTpl) {
          if (!byText.has(entry.text)) byText.set(entry.text, []);
          byText.get(entry.text).push(`${rel}:${line + 1}`);
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
}

// ── 汇总 ────────────────────────────────────────────────────────────────
const byFileArr = [];
const fileMap = new Map();
for (const r of results) {
  fileMap.set(r.file, (fileMap.get(r.file) ?? 0) + 1);
}
for (const [file, count] of fileMap) byFileArr.push({ file, count });
byFileArr.sort((a, b) => b.count - a.count);

const dupes = [...byText.entries()]
  .filter(([, where]) => where.length > 1)
  .sort((a, b) => b[1].length - a[1].length);

const withExpr = results.filter((r) => r.hasExpr);

if (wantJson) {
  console.log(JSON.stringify({ total: results.length, byFile: byFileArr, entries: results, dupes, withExpr }, null, 2));
  process.exit(0);
}

console.log(`[i18n:extract] 待翻译字面量 ${results.length} 条 / ${byFileArr.length} 个文件`);
console.log(`  其中带插值的模板串 ${withExpr.length} 条（要改造成 {name} 占位符，单独排期）`);
console.log(`  重复出现的句子 ${dupes.length} 组（抽成一条 key 能一次省 ${dupes.reduce((s, [, w]) => s + w.length - 1, 0)} 处）`);
console.log("");
console.log("按文件（前 25）：");
for (const p of byFileArr.slice(0, 25)) {
  console.log(`  ${p.file.padEnd(44)} ${String(p.count).padStart(4)}`);
}
if (byFileArr.length > 25) console.log(`  …还有 ${byFileArr.length - 25} 个文件`);

if (onlyFile) {
  console.log("");
  console.log(`── ${onlyFile} 明细 ──`);
  for (const r of results) {
    const tag = r.hasExpr ? ` [插值×${r.exprCount}]` : "";
    console.log(`  ${String(r.line).padStart(4)}  ${r.text}${tag}`);
    console.log(`        ${r.source}`);
    console.log(`        → 建议 key: ${r.suggest}`);
  }
}

// ── 落盘 ────────────────────────────────────────────────────────────────
if (!noWrite) {
  if (!existsSync(OUT)) {
    console.log("");
    console.log(`（${relative(APP, OUT)} 不存在，跳过写 backlog.md）`);
  } else {
    const md = [];
    md.push("# i18n 待翻译清单（生成物，勿手改）");
    md.push("");
    md.push(`> \`node tools/i18n_extract.mjs\` 生成于 ${new Date().toISOString().slice(0, 10)}。`);
    md.push("> 这张表只列**还没抽成 key 的中文字面量**，不是「译文 review 表」。");
    md.push("");
    md.push(`- 合计 **${results.length}** 条 / **${byFileArr.length}** 个文件`);
    md.push(`- 带插值的模板串 **${withExpr.length}** 条（必须先改造成 \`{name}\` 占位符，否则德语/法语无法调语序）`);
    md.push(`- 重复句 **${dupes.length}** 组`);
    md.push("");
    md.push("## 按文件");
    md.push("");
    md.push("| 文件 | 条数 |");
    md.push("|---|---:|");
    for (const p of byFileArr) md.push(`| \`src/${p.file}\` | ${p.count} |`);
    md.push("");
    md.push("## 重复出现的句子（抽一条 key 多处置用）");
    md.push("");
    md.push("| 文本 | 次数 | 出现点 |");
    md.push("|---|---:|---|");
    for (const [text, where] of dupes.slice(0, 80)) {
      md.push(`| ${text.replace(/\|/g, "\\|")} | ${where.length} | ${where.slice(0, 6).join("<br>")}${where.length > 6 ? " …" : ""} |`);
    }
    if (dupes.length > 80) md.push(`| …还有 ${dupes.length - 80} 组 | | |`);
    writeFileSync(resolve(OUT, "backlog.md"), md.join("\n") + "\n", "utf8");
    console.log("");
    console.log(`[i18n:extract] 已写 ${relative(APP, resolve(OUT, "backlog.md"))}`);
  }
}
