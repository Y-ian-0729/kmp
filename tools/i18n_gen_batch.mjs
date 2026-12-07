#!/usr/bin/env node
/**
 * 把一个页面/组件里的中文字面量抽成 key，产出 `docs/i18n/batch-<name>.json`。
 *
 * ── 产出的形状（与 `batch-settings.json` 略有不同）─────────────────────
 * 每个 key 一行：
 *   { "key": { "zh": "中文原文", "params": ["err"], "n": 3 } }
 * `params` 是模板串里的插值变量名（已从 `${String(e)}` 归一成 `err`）。
 * 稍后 `i18n_refactor_pages.mjs` 照这份表去改源码：
 *   `settings.ui.renderToolbar.01`
 *
 * ── 为什么 key 用「方法名 + 序号」而不是语义名 ──────────────────────────
 * 语义名要靠人逐条读 206 条中文再起名，而起名的收益只在 review 时体现一次；
 * 代价是每条都可能起错（起错了比自动名更糟：后来的改的人会以为那个名字
 * 说明了用途，而它其实只是当年随手起的）。`renderToolbar.01` 至少**永远是真的**：
 * 去那个方法数第 1 条中文字面量，就是它。
 *
 * ── 参数名归一（关键，别改坏）──────────────────────────────────────────
 *   `${e}`            → `{e}`
 *   `${String(e)}`    → `{err}`  + 调用参数 `{ err: String(e) }`
 *   `${def.label}`    → `{label}` + `{ label: def.label }`
 *   `${a ? 'x' : 'y'}`→ `{p1}`   + `{ p1: a ? 'x' : 'y' }`
 * 归一的意义：译文里只出现 `{err}` 这种词，译者不需要看懂 `String(...)`。
 *
 * 用法：node tools/i18n_gen_batch.mjs app/pages/Settings.ts settings-ui
 */
import { readFileSync, writeFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const rel = process.argv[2];
const name = process.argv[3];
if (!rel || !name) {
  console.error("用法: node tools/i18n_gen_batch.mjs <相对 src/ 的路径> <批次名>");
  process.exit(2);
}

const file = resolve(ROOT, "src", rel);
const code = readFileSync(file, "utf8").replace(/\r\n/g, "\n");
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

/** 最近的具名声明（方法名优先，函数名次之）。 */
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

/** 表达式 → 参数名（见文件头「参数名归一」）。 */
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

const out = {};
const seenConcat = new Set();
const counters = new Map();

function keyFor(scope) {
  const n = (counters.get(scope) ?? 0) + 1;
  counters.set(scope, n);
  return `${name}.${scope}.${String(n).padStart(2, "0")}`;
}

/** `+` 拼接整段 → 单条（保留字面量的 `\n`）。 */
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

const visit = (node) => {
  const isStr = ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node);
  const isTpl = ts.isTemplateExpression(node);
  if ((isStr || isTpl) && HAS_CJK.test(node.getText(sf)) && isValuePosition(node) && !isLogCall(node) && !hasKeepMark(node)) {
    const scope = enclosing(node);
    const { line } = sf.getLineAndCharacterOfPosition(node.getStart(sf));

    // 相拼接的整段只处理一次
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
        out[key] = { zh: leaves(top).map((l) => l.text).join(""), params: [] };
        out[key].raw = top.getText(sf);
        out[key].line = line + 1;
        ts.forEachChild(node, visit);
        return;
      }
    }

    const key = keyFor(scope);
    if (isTpl) {
      const used = new Set();
      let zh = node.head.text;
      const args = [];
      for (const span of node.templateSpans) {
        const p = paramName(span.expression, used);
        args.push({ name: p, expr: span.expression.getText(sf) });
        zh += `{${p}}` + span.literal.text;
      }
      out[key] = { zh, params: args.map((a) => a.name), args, raw: node.getText(sf), line: line + 1, kind: "template" };
    } else {
      out[key] = { zh: node.text, params: [], raw: node.getText(sf), line: line + 1, kind: "plain" };
    }
  }
  ts.forEachChild(node, visit);
};
visit(sf);

const dst = resolve(ROOT, "docs/i18n", `batch-${name}.json`);
// 保留已有译文列（重跑时不许把翻好的冲掉）
let prev = {};
try {
  prev = JSON.parse(readFileSync(dst, "utf8"));
} catch {
  /* 首次生成 */
}
for (const [k, row] of Object.entries(out)) {
  if (prev[k]) for (const lang of ["en", "ja", "ko", "th", "de", "es", "fr"]) {
    if (typeof prev[k][lang] === "string" && prev[k][lang] !== "") row[lang] = prev[k][lang];
  }
}
// 丢弃源码里已经不存在的 key
for (const k of Object.keys(prev)) {
  if (!out[k] && k !== "_note") continue;
}
writeFileSync(dst, JSON.stringify(out, null, 2) + "\n", "utf8");
console.log(`[batch] ${Object.keys(out).length} 条 → docs/i18n/batch-${name}.json`);
for (const [k, v] of Object.entries(out)) {
  console.log(`${k}  L${v.line}  ${v.zh.replace(/\n/g, "\\n").slice(0, 50)}${v.params.length ? "  [" + v.params.join(",") + "]" : ""}`);
}
