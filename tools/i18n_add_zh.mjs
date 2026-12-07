// 把 `docs/i18n/batch-*.json` 的 zh 列追加进 `src/app/i18n/zh-CN.ts`。
//
// ── 为什么 zh-CN.ts 是"先生成再翻译"而不是"先翻译再生成"────────────
// `zh-CN.ts` 是唯一真源，`i18n_apply.mjs` 的第一道拒写就是「中文真源里没有
// 这条 key（拼错了？）」—— 它拒绝为一个不存在的 key 写译文。所以顺序只能是：
//   ① 往 zh-CN.ts 里加 key（本脚本）；
//   ② 跑 `i18n:missing` 确认 8 个语种都缺这几条；
//   ③ 翻译 → `i18n_apply.mjs` 写回。
// 反过来做的话，第 ③ 步会全部被拒，而且报错信息会让人以为是 key 拼错了。
//
// ── 幂等 ───────────────────────────────────────────────────────────────
// 已经存在的 key **不覆盖**（`--force` 才覆盖）。因为中文是手工改过的真源时
// 重跑一次生成器把译文糊回去，是一种很难发现的数据损坏。
//
// 用法：node tools/i18n_add_zh.mjs docs/i18n/batch-settings.json

import { readFileSync, writeFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const DICT = resolve(ROOT, "src/app/i18n/zh-CN.ts");

const arg = process.argv[2];
const force = process.argv.includes("--force");
if (!arg) {
  console.error("用法: node tools/i18n_add_zh.mjs <batch-*.json> [--force]");
  process.exit(2);
}

const data = JSON.parse(readFileSync(resolve(ROOT, arg), "utf8"));
let src = readFileSync(DICT, "utf8");

/** 转义成 TS 单引号字符串。 */
const esc = (s) => s.replace(/\\/g, "\\\\").replace(/'/g, "\\'").replace(/\n/g, "\\n");

/** 现有 key 集合（按行扫，够用：本文件是一条一行）。 */
const existing = new Set();
for (const line of src.split("\n")) {
  const m = /^\s*'([A-Za-z0-9_.-]+)':/.exec(line);
  if (m) existing.add(m[1]);
}

const added = [];
const skipped = [];
const lines = [];
let group = "";
for (const [key, row] of Object.entries(data)) {
  if (key === "_note") continue;
  const zh = row?.zh;
  if (typeof zh !== "string" || zh === "") continue;
  // 一条注释分隔：`settings.group.*` / `settings.field.*` 各自成段
  const g = key.split(".").slice(0, 2).join(".");
  if (g !== group) {
    group = g;
    lines.push("");
    if (g === "settings.group") lines.push("  // ── 设置页 · 分组标题与说明 ──────────────────────────────────────");
    else if (g === "settings.field") lines.push("  // ── 设置页 · 字段名 / 说明 / 单位 / 枚举选项 ───────────────────────");
    else lines.push(`  // ── ${g} ────────────────────────────────────────────────────`);
  }
  if (existing.has(key) && !force) {
    skipped.push(key);
    continue;
  }
  lines.push(`  '${key}': '${esc(zh)}',`);
  added.push(key);
}

if (added.length === 0) {
  console.log(`[zh] 没有新 key（${skipped.length} 条已存在，未覆盖）`);
  process.exit(0);
}

// 插在 `} as const;` 之前
const marker = "\n} as const;";
const at = src.indexOf(marker);
if (at < 0) {
  console.error("找不到 `} as const;`，zh-CN.ts 结构变了，脚本要跟着改");
  process.exit(1);
}
src = src.slice(0, at) + "\n" + lines.join("\n") + src.slice(at);
writeFileSync(DICT, src, "utf8");

console.log(`[zh] 新增 ${added.length} 条 → src/app/i18n/zh-CN.ts`);
if (skipped.length) console.log(`[zh] 跳过已存在 ${skipped.length} 条（--force 可覆盖）`);
