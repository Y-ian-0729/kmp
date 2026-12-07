// 把 `src/app/pages/Settings.ts` 的 GROUPS / FIELD_DEFS 从「中文直接量」
// 改成「key + 惰性 getter」。
//
// ── 为什么用 getter 而不是把 27 个读取点改成 `t(def.labelKey)` ──────────
// `def.label` 在全文件被读 27 次，其中十几次是拼进模板串里的
// （`「${def.label}」要在 … 之间`）。逐个改成 `t(def.labelKey)` 会让
// diff 里混进 27 处与文案无关的改动，review 时看不出哪句是翻译、哪句是重构。
// 而 getter 让**读取语法完全不变**，只是返回值从字面量变成了查表 ——
// 于是 `git diff` 里就只有"字面量换成 key"这一种改动。
//
// ── 为什么按行扫描而不是正则整段替换 ───────────────────────────────────
// `FIELD_DEFS` 里同一个属性有四种排版：单行 `label: 'x', hint: 'y' }`、
// 折行 `label: 'x',\n    hint: 'y' }`、`labels` 单行、`labels` 多行。
// 整段正则的惰性量词会在 `labels: {` 的多行形态上跨段匹配，把下一个字段
// 的 `hint` 也吞进来。逐行扫 + 一个"当前字段名"状态，四形态都能自然处理。

import { readFileSync, writeFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const SRC = resolve(ROOT, "src/app/pages/Settings.ts");

const lines = readFileSync(SRC, "utf8").split("\n");
const out = [];
const before = lines.join("\n");

let cur = null;      // 当前字段名
let inLabels = false; // 正在一个多行的 labels 块里
const stats = { label: 0, hint: 0, unit: 0, labels: 0, groups: 0 };

for (const line of lines) {
  // ── GROUPS：`{ id: 'x', title: '…', desc: '…' }` ──────────────────────
  const g = /^(\s*)\{\s*id:\s*'([a-z]+)',\s*title:\s*'(?:[^'\\]|\\.)*',\s*desc:\s*'(?:[^'\\]|\\.)*'\s*\},?\s*$/.exec(line);
  if (g) {
    stats.groups++;
    out.push(
      `${g[1]}{ id: '${g[2]}', titleKey: 'settings.group.${g[2]}.title', descKey: 'settings.group.${g[2]}.desc' },`
    );
    continue;
  }

  // ── 多行 labels 块：收键名，逐行换成 optionLabelKeys ──────────────────
  if (inLabels) {
    const close = /^(\s*)\}\s*,?\s*$/.exec(line);
    if (close) {
      inLabels = false;
      out.push(`${close[1]}},`);
      continue;
    }
    const ent = /^(\s*)([A-Za-z0-9_]+):\s*'(?:[^'\\]|\\.)*',?\s*$/.exec(line);
    if (ent) {
      out.push(`${ent[1]}${ent[2]}: 'settings.field.${cur}.opt.${ent[2]}',`);
      continue;
    }
    out.push(line); // 空行 / 注释原样
    continue;
  }

  // ── 记录当前字段名 ────────────────────────────────────────────────────
  const nm = /\{\s*name:\s*'([a-z0-9_]+)'/.exec(line);
  if (nm) cur = nm[1];

  let L = line;

  // ★ 多行形态必须先判：单行形态的正则 `\{([^{}]*)\}` 对 `labels: {` 这一行
  //   匹配不上（行里没有 `}`），但它**是** `\blabels:\s*\{`，先判单行就会
  //   把这一行吃掉又不改，于是多行块永远进不了 inLabels 分支 —— 第一次跑
  //   就是这么漏掉 mask_style 那一块的。
  if (cur && /^\s*labels:\s*\{\s*$/.test(L)) {
    // 多行 labels 的开头
    stats.labels++;
    inLabels = true;
    L = L.replace(/^(\s*)labels:\s*\{\s*$/, `$1optionLabelKeys: {`);
  } else if (cur && /\blabels:\s*\{[^{}]*\}/.test(L)) {
    // 单行 labels：`labels: { a: 'x', b: 'y' },`
    stats.labels++;
    L = L.replace(/\blabels:\s*\{([^{}]*)\}/, (_m, inner) => {
      const opts = [...inner.matchAll(/([A-Za-z0-9_]+):\s*'(?:[^'\\]|\\.)*'/g)].map((m) => m[1]);
      return `optionLabelKeys: { ${opts.map((o) => `${o}: 'settings.field.${cur}.opt.${o}'`).join(", ")} }`;
    });
  }

  if (cur) {
    if (/\blabel:\s*'/.test(L)) {
      stats.label++;
      L = L.replace(/\blabel:\s*'(?:[^'\\]|\\.)*'/, `labelKey: 'settings.field.${cur}.label'`);
    }
    if (/\bhint:\s*'/.test(L)) {
      stats.hint++;
      L = L.replace(/\bhint:\s*'(?:[^'\\]|\\.)*'/, `hintKey: 'settings.field.${cur}.hint'`);
    }
    if (/\bunit:\s*'/.test(L)) {
      stats.unit++;
      L = L.replace(/\bunit:\s*'(?:[^'\\]|\\.)*'/, `unitKey: 'settings.field.${cur}.unit'`);
    }
  }

  out.push(L);
}

const after = out.join("\n");
if (after === before) {
  console.log("[refactor] 没有变化（可能已经跑过了）");
  process.exit(0);
}
writeFileSync(SRC, after, "utf8");

console.log("[refactor] 完成：");
console.log(`  GROUPS   ${stats.groups} 条`);
console.log(`  label    ${stats.label} 处 → labelKey`);
console.log(`  hint     ${stats.hint} 处 → hintKey`);
console.log(`  unit     ${stats.unit} 处 → unitKey`);
console.log(`  labels   ${stats.labels} 处 → optionLabelKeys`);
