#!/usr/bin/env node
/**
 * 按 `docs/i18n/batch-<name>.json` 把源码里的中文字面量就地替换成 `t('key')`。
 *
 * ── 为什么用 AST + 位置倒序替换，而不是逐条字符串 replace ────────────────
 * 逐条 `src.replace(raw, wrapped)` 有两个必踩的坑：
 *   ① 同一句中文出现多次（「开」/「关」在文件的 4 个地方），会被全部替换成
 *      同一个 key —— 看起来没问题，实际上把「哪个 key 对应哪一处」这个信息
 *      永久丢掉了，以后改一处文案会同时改掉另外三处；
 *   ② 反过来，raw 里含转义（`\'`、`\\n`）时，源码文本和 AST 的 `.text`
 *      不是同一串字节，匹配不上。
 * AST 给的是**字节偏移**，替换按偏移从后往前做，互不影响。
 *
 * ── 为什么跳过 selfTest ────────────────────────────────────────────────
 * `res['xxx_detail'] = \`rows=… missing=…\`` 是**开发者自检**的输出字段，
 * 由 `runSettings63SelfTest` 读走做断言，不经过界面。翻它等于让自检
 * 在英文环境下比不过（它比的是 `无` 这个字）。
 *
 * ── 为什么跳过模块级常量 ────────────────────────────────────────────────
 * `SEARCH_PROVIDER_NAMES` / `ANDROID_NO_EFFECT` / `SEARCH_PRIVACY_NOTICE`
 * 是**导入时求值**的：那一刻 `loadLocale()` 还没跑，`t()` 只能拿到中文。
 * 它们必须改成函数（调用时才取译文），这部分人工改，见 SHIM。
 *
 * 用法：node tools/i18n_refactor.mjs app/pages/Settings.ts settings-ui [--dry]
 */
import { readFileSync, writeFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const rel = process.argv[2];
const name = process.argv[3];
const dry = process.argv.includes("--dry");
if (!rel || !name) {
  console.error("用法: node tools/i18n_refactor.mjs <相对 src/ 的路径> <批次名> [--dry]");
  process.exit(2);
}

/** 不自动替换的 scope：模块级常量（导入时求值）+ 开发者自检。 */
const SKIP_SCOPES = new Set([
  "SEARCH_PROVIDER_NAMES",
  "SEARCH_PRIVACY_NOTICE",
  "ANDROID_NO_EFFECT",
  "selfTest",
]);

const file = resolve(ROOT, "src", rel);
const code = readFileSync(file, "utf8").replace(/\r\n/g, "\n");
const batch = JSON.parse(readFileSync(resolve(ROOT, "docs/i18n", `batch-${name}.json`), "utf8"));
const sf = ts.createSourceFile(file, code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
const lines = code.split("\n");
const HAS_CJK = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/;

function isValuePosition(node) {
  const p = node.parent;
  if (!p) return false;
  if (ts.isImportDeclaration(p) || ts.isExportDeclaration(p)) return false;
  if (ts.isExternalModuleReference(p)) return false;
  if (ts.isPropertyAssignment(p) && p.name === node) return false;
  if ((ts.isMethodDeclaration(p) || ts.isPropertyDeclaration(p) || ts.isGetAccessor(p) || ts.isSetAccessor(p)) && p.name === node) return false;
  if (ts.isEnumMember(p) && p.name === node) return false;
  if (ts.isCaseClause(p) && p.expression === node) return false;
  if (ts.isElementAccessExpression(p) && p.argumentExpression === node) return false;
  if (ts.isLiteralTypeNode(p)) return false;
  return true;
}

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

function hasKeepMark(node) {
  const { line } = sf.getLineAndCharacterOfPosition(node.getStart(sf));
  for (const i of [line, line - 1]) {
    if (i < 0 || i >= lines.length) continue;
    if (lines[i].includes("i18n-keep")) return true;
  }
  return false;
}

function enclosing(node) {
  let cur = node.parent;
  while (cur) {
    if ((ts.isMethodDeclaration(cur) || ts.isFunctionDeclaration(cur) || ts.isGetAccessor(cur)) && cur.name) {
      const n = cur.name.getText(sf);
      if (/^[A-Za-z_$][\w$]*$/.test(n)) return n;
    }
    if (ts.isPropertyDeclaration(cur) && cur.name) {
      const n = cur.name.getText(sf);
      if (/^[A-Za-z_$][\w$]*$/.test(n)) return `prop_${n}`;
    }
    if (ts.isVariableDeclaration(cur) && cur.name) {
      const n = cur.name.getText(sf);
      if (/^[A-Za-z_$][\w$]*$/.test(n)) return n;
    }
    cur = cur.parent;
  }
  return "top";
}

function paramName(expr, used) {
  const t = expr.getText(sf).trim();
  let base = null;
  let m;
  if ((m = /^String\(\s*([A-Za-z_$][\w$]*)\s*\)$/.exec(t))) base = m[1];
  else if ((m = /^([A-Za-z_$][\w$]*)$/.exec(t))) base = m[1];
  else if ((m = /^[A-Za-z_$][\w$]*\.([A-Za-z_$][\w$]*)$/.exec(t))) base = m[1];
  if (!base) {
    let i = 1;
    while (used.has(`p${i}`)) i++;
    base = `p${i}`;
  }
  let final = base;
  let i = 2;
  while (used.has(final)) final = `${base}${i++}`;
  used.add(final);
  return final;
}

const counters = new Map();
function keyFor(scope) {
  const n = (counters.get(scope) ?? 0) + 1;
  counters.set(scope, n);
  return `${name}.${scope}.${String(n).padStart(2, "0")}`;
}

function topOfConcat(node) {
  let cur = node;
  while (cur.parent && ts.isBinaryExpression(cur.parent) && cur.parent.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    cur = cur.parent;
  }
  return cur;
}
function allLiterals(expr) {
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) return true;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    return allLiterals(expr.left) && allLiterals(expr.right);
  }
  return false;
}
function leaves(expr, acc = []) {
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) acc.push(expr);
  else if (ts.isBinaryExpression(expr)) {
    leaves(expr.left, acc);
    leaves(expr.right, acc);
  }
  return acc;
}

const edits = []; // { start, end, text }
const seenConcat = new Set();
const missing = [];
let skipped = 0;

const visit = (node) => {
  const isStr = ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node);
  const isTpl = ts.isTemplateExpression(node);
  if ((isStr || isTpl) && HAS_CJK.test(node.getText(sf)) && isValuePosition(node) && !isLogCall(node) && !hasKeepMark(node)) {
    const scope = enclosing(node);

    if (isStr && node.parent && ts.isBinaryExpression(node.parent) && node.parent.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      const top = topOfConcat(node);
      const start = top.getStart(sf);
      if (seenConcat.has(start)) {
        ts.forEachChild(node, visit);
        return;
      }
      if (allLiterals(top) && leaves(top).length > 1) {
        seenConcat.add(start);
        const key = keyFor(scope);
        if (SKIP_SCOPES.has(scope)) {
          skipped++;
        } else if (!batch[key]) {
          missing.push(key);
        } else {
          edits.push({ start, end: top.getEnd(), text: `t('${key}')` });
        }
        ts.forEachChild(node, visit);
        return;
      }
    }

    const key = keyFor(scope);
    if (SKIP_SCOPES.has(scope) || !batch[key]) {
      if (!SKIP_SCOPES.has(scope)) missing.push(key);
      else skipped++;
      ts.forEachChild(node, visit);
      return;
    }
    if (isTpl) {
      const used = new Set();
      const args = [];
      for (const span of node.templateSpans) {
        const p = paramName(span.expression, used);
        args.push(`${p}: ${span.expression.getText(sf)}`);
      }
      edits.push({
        start: node.getStart(sf),
        end: node.getEnd(),
        text: `t('${key}', { ${args.join(", ")} })`,
      });
    } else {
      edits.push({ start: node.getStart(sf), end: node.getEnd(), text: `t('${key}')` });
    }
  }
  ts.forEachChild(node, visit);
};
visit(sf);

if (missing.length) {
  console.error(`[refactor] batch 里缺 ${missing.length} 条 key（先跑 i18n_gen_batch）：`);
  for (const k of missing.slice(0, 20)) console.error("  " + k);
  process.exit(1);
}

// ── 丢掉被外层编辑完全包住的编辑 ──────────────────────────────────────────
// 踩过的坑：`` `连上了（${list ? ' · 可用模型：' + list : ''}）` `` 里那个
// **内层**字符串字面量也含中文，于是外层模板串和内层字面量各生成了一个编辑，
// 两个区间重叠 ⇒ 拼出来的源码成了 `...p1: ... })dge.03') + list : ''}`，
// 文件直接语法错误。外层已经整段替换成 `t(...)`，内层再改一次毫无意义，
// 所以按区间包含关系丢弃内层。
edits.sort((a, b) => a.start - b.start || b.end - a.end);
const kept = [];
for (const e of edits) {
  const last = kept[kept.length - 1];
  if (last && e.start >= last.start && e.end <= last.end) continue;
  kept.push(e);
}
const dropped = edits.length - kept.length;
edits.length = 0;
edits.push(...kept);

// 从后往前替换
edits.sort((a, b) => b.start - a.start);
let out = code;
for (const e of edits) out = out.slice(0, e.start) + e.text + out.slice(e.end);

if (dry) {
  console.log(`[refactor] --dry：将替换 ${edits.length} 处，跳过 ${skipped} 处`);
  process.exit(0);
}
writeFileSync(file, out, "utf8");
console.log(`[refactor] ${rel}：替换 ${edits.length} 处，丢弃嵌套 ${dropped} 处，跳过 ${skipped} 处（模块级常量 / 自检）`);
