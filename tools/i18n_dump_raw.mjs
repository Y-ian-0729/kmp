#!/usr/bin/env node
/**
 * 把某个文件里的「待翻译字面量」连**它在源码里的原始文本**一起打出来。
 *
 * ── 为什么需要它（`i18n_extract.mjs` 的 `text` 不够用）─────────────────
 * `i18n_extract.mjs` 的 `text` 对模板串只给 `head + "…"`，是为了读数好看。
 * 但 `i18n_refactor.mjs` 是**按原始文本精确匹配**去替换的 —— 它必须拿到
 * `node.getText(sf)`（含反引号、含 `${...}` 的完整写法），否则匹配不上。
 *
 * 顺带把「相邻字面量用 `+` 拼起来的整段」识别出来（`SELECT` 那种长告知文案）。
 * 这类如果逐条替换，`+` 之间的 `\n` 会丢，所以必须**整段当一个 key**。
 *
 * 用法：node tools/i18n_dump_raw.mjs app/pages/Settings.ts [--json]
 */
import { readFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const arg = process.argv[2];
if (!arg) {
  console.error("用法: node tools/i18n_dump_raw.mjs <相对 src/ 的路径> [--json]");
  process.exit(2);
}
const wantJson = process.argv.includes("--json");
const file = resolve(ROOT, "src", arg);
const code = readFileSync(file, "utf8").replace(/\r\n/g, "\n");
const sf = ts.createSourceFile(file, code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);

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
  const lines = code.split("\n");
  for (const i of [line, line - 1]) {
    if (i < 0 || i >= lines.length) continue;
    if (lines[i].includes("i18n-keep")) return true;
  }
  return false;
}

/** 这个 `+` 链条的最外层（顶层才是整段）。 */
function topOfConcat(node) {
  let cur = node;
  while (cur.parent && ts.isBinaryExpression(cur.parent) && cur.parent.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    cur = cur.parent;
  }
  return cur;
}

/** 整段里是否全是字符串字面量（含 `+` 两侧）。 */
function allLiterals(expr) {
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) return true;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    return allLiterals(expr.left) && allLiterals(expr.right);
  }
  return false;
}

/** 按 `+` 展开成叶子字面量列表（左到右）。 */
function leaves(expr, out = []) {
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) out.push(expr);
  else if (ts.isBinaryExpression(expr)) {
    leaves(expr.left, out);
    leaves(expr.right, out);
  }
  return out;
}

const out = [];
const seenConcat = new Set();

const visit = (node) => {
  const isStr = ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node);
  const isTpl = ts.isTemplateExpression(node);
  if ((isStr || isTpl) && HAS_CJK.test(node.getText(sf)) && isValuePosition(node) && !isLogCall(node) && !hasKeepMark(node)) {
    const { line } = sf.getLineAndCharacterOfPosition(node.getStart(sf));
    // 相拼接的整段只报一次
    if (isStr && node.parent && ts.isBinaryExpression(node.parent) && node.parent.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      const top = topOfConcat(node);
      const start = top.getStart(sf);
      if (seenConcat.has(start)) {
        ts.forEachChild(node, visit);
        return;
      }
      if (allLiterals(top) && leaves(top).length > 1) {
        seenConcat.add(start);
        out.push({
          line: line + 1,
          kind: "concat",
          raw: top.getText(sf),
          leaves: leaves(top).map((l) => l.text),
        });
        ts.forEachChild(node, visit);
        return;
      }
    }
    out.push({
      line: line + 1,
      kind: isTpl ? "template" : "plain",
      raw: node.getText(sf),
      text: isTpl ? null : node.text,
      spans: isTpl ? node.templateSpans.map((s) => s.expression.getText(sf)) : null,
    });
  }
  ts.forEachChild(node, visit);
};

visit(sf);

if (wantJson) {
  console.log(JSON.stringify(out, null, 2));
} else {
  for (const e of out) {
    console.log(`${String(e.line).padStart(4)} [${e.kind}] ${e.raw.replace(/\n/g, "\\n")}`);
    if (e.spans) console.log(`       params: ${e.spans.join(", ")}`);
    if (e.leaves) console.log(`       leaves: ${e.leaves.length}`);
  }
  console.log(`\n合计 ${out.length}`);
}
