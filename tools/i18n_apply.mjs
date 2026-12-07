#!/usr/bin/env node
/**
 * i18n 译文回写器（2026-12-07 · i18n P2）
 *
 * 吃 `i18n_mt_prompt.mjs` 那一轮产出的 JSON（`{"key": "译文"}`），写进目标字典。
 *
 * ── 为什么单独一个脚本来做"回写"这么简单的事 ──────────────────────────
 * 因为手工回写会在三个地方出错，而且都**不会报错**：
 *   ① 值里的单引号没转义 → TS 语法错（这个会报，还好）；
 *   ② 值里的 `\n` 写成了真换行 → 字典里多出一行，`parseDict` 和 TS 都
 *      还能跑，但那条译文在界面上会断成两截；
 *   ③ **覆盖了人工复核过的译文** → 完全静默，下次发现是在用户截图里。
 * 所以回写要做成幂等的、可预览的、默认不碰已有译文的。
 *
 * ── 行为 ──────────────────────────────────────────────────────────────
 * · 只改**字典文件**里那条 key 的**值**，不动 key 顺序、不动注释、不动别的行；
 * · 目标字典里没有的 key：追加到文件末尾（带一段 `// ── 追加于 <日期>` 注释）；
 * · **默认跳过已有译文**（`--overwrite` 才覆盖）—— 与 `i18n_mt_prompt.mjs`
 *   的 `--all` 配套：那个敢全量出，这个默认不覆盖，两者不对称是故意的；
 * · 值里的 `{占位符}` 若与中文原文的集合不一致，**直接拒写**（不是警告）。
 *   这是唯一"写进去就一定坏"的情况，必须挡在门口。
 * · 写完跑一遍 `i18n_quality` 的同类检查（这里内联精简版，避免重复 spawn）。
 *
 * ── 用法 ──────────────────────────────────────────────────────────────
 *   node tools/i18n_apply.mjs --chain de --in docs/i18n/batch/de-001.json
 *   node tools/i18n_apply.mjs --chain de --in x.json --dry      # 只看会改什么
 *   node tools/i18n_apply.mjs --chain de --in x.json --overwrite
 */
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { resolve, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const APP = resolve(HERE, "..");
const I18N = resolve(APP, "src/app/i18n");

const SOURCE = "zh-CN";
const TARGETS = ["en", "ja", "ko", "th", "de", "es", "fr"];

const argv = process.argv.slice(2);
const argOf = (name, dflt = null) => {
  const i = argv.indexOf(name);
  return i >= 0 && argv[i + 1] && !argv[i + 1].startsWith("--") ? argv[i + 1] : dflt;
};
const chain = argOf("--chain");
const inFile = argOf("--in");
const dry = argv.includes("--dry");
const overwrite = argv.includes("--overwrite");

if (!chain || !TARGETS.includes(chain)) {
  console.error(`--chain 必须是 ${TARGETS.join(" / ")} 之一`);
  process.exit(2);
}
if (!inFile) {
  console.error("--in <json 文件> 必填（内容形如 {\"nav.mainchat\":\"Chat\"}）");
  process.exit(2);
}

function parseDict(code) {
  const out = new Map();
  const keyRe = /^\s*'([A-Za-z0-9_.-]+)':\s*(.*)$/gm;
  const hits = [];
  let m;
  while ((m = keyRe.exec(code)) !== null) hits.push({ key: m[1], at: m.index });
  for (let i = 0; i < hits.length; i++) {
    const start = hits[i].at;
    const end = i + 1 < hits.length ? hits[i + 1].at : code.length;
    const body = code.slice(start, end);
    const val = /:\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")/.exec(body);
    out.set(hits[i].key, {
      value: val ? (val[1] ?? val[2]) : "",
      line: code.slice(0, start).split("\n").length,
      start,
      end,
    });
  }
  return out;
}

function loadDict(code) {
  const f = join(I18N, `${code}.ts`);
  const src = readFileSync(f, "utf8").replace(/\r\n/g, "\n");
  return { file: f, code: src, map: parseDict(src) };
}

const zh = loadDict(SOURCE);
const target = loadDict(chain);

const raw = JSON.parse(readFileSync(resolve(APP, inFile), "utf8"));
if (typeof raw !== "object" || Array.isArray(raw)) {
  console.error("JSON 顶层必须是对象：{ \"key\": \"译文\", ... }");
  process.exit(2);
}

const placeholders = (s) => [...new Set((s.match(/\{([A-Za-z_][A-Za-z0-9_]*)\}/g) ?? []))].sort().join(",");

/** TS 单引号字符串转义。`\n` 必须写成两个字符，否则字典里多出一行。 */
function toTsSingle(s) {
  return s.replace(/\\/g, "\\\\").replace(/'/g, "\\'").replace(/\n/g, "\\n").replace(/\r/g, "");
}

const plan = [];
const rejected = [];
const skipped = [];

for (const [k, v] of Object.entries(raw)) {
  if (typeof v !== "string") {
    rejected.push(`${k}：值不是字符串`);
    continue;
  }
  const src = zh.map.get(k) ?? zh.map.get(k.replace(/(_zero|_one|_two|_few|_many|_other)$/, ""));
  if (!src) {
    rejected.push(`${k}：中文真源里没有这条 key（拼错了？）`);
    continue;
  }
  // 占位符必须与中文原文一致 —— 这是唯一"写进去就一定坏"的情况。
  const a = placeholders(src.value);
  const b = placeholders(v);
  // zh 的复数变体不存在，基准 key 与变体共用一套，所以这里只比集合
  if (a !== b) {
    rejected.push(`${k}：占位符不一致 zh={${a || "∅"}} → ${chain}={${b || "∅"}}`);
    continue;
  }
  if (/[\u3400-\u4dbf\u4e00-\u9fff]/.test(v) && chain !== "ja") {
    rejected.push(`${k}：译文里含汉字（${chain} 不该有）`);
    continue;
  }
  const had = target.map.get(k);
  if (had && had.value && !overwrite) {
    skipped.push(k);
    continue;
  }
  plan.push({ key: k, text: v });
}

if (!plan.length) {
  console.log(`[i18n:apply] ${chain}：没有需要写入的条目`);
  if (skipped.length) console.log(`  跳过已有译文 ${skipped.length} 条（--overwrite 可覆盖）`);
  for (const r of rejected) console.error(`  ✗ ${r}`);
  if (rejected.length) process.exit(1);
  process.exit(0);
}

// ── 写入 ────────────────────────────────────────────────────────────────
/**
 * 逐行替换而不是整文件重建：整文件重建会丢注释，而本仓字典里的注释
 * （"为什么中文是真源"、"复数只在 en/de/es/fr 需要"）是给**下一个改字典的人**
 * 看的，丢了以后没人知道规则。
 */
let lines = target.code.split("\n");
const lineIndexOf = new Map();
for (const [k, info] of target.map) lineIndexOf.set(k, info.line - 1);

let replaced = 0;
const added = [];
for (const { key, text } of plan) {
  const li = lineIndexOf.get(key);
  if (li === undefined) {
    added.push({ key, text });
    continue;
  }
  const line = lines[li];
  const quoted = (s) => `'${toTsSingle(s)}'`;

  // 情形 A：值与 key 在**同一行**（绝大多数）
  const sameLine = /^(\s*'[A-Za-z0-9_.-]+':\s*)('(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*")(,?\s*)$/.exec(line);
  if (sameLine) {
    lines[li] = `${sameLine[1]}${quoted(text)}${sameLine[3]}`;
    replaced++;
    continue;
  }

  // 情形 B：`'key':` 独占一行，值在下一行（长句被 prettier 折了行）。
  // 这个仓里 `panel.confirmSelfOnly` / `panel.confirmCascade` 就是这种形状 ——
  // 第一版只认情形 A，遇到它就"格式不认识，跳过"，白跑一趟。
  const keyOnly = /^(\s*'[A-Za-z0-9_.-]+':\s*)$/.exec(line);
  if (keyOnly && /^\s*'(?:[^'\\]|\\.)*'\s*,?\s*$/.test(lines[li + 1] ?? "")) {
    const m2 = /^(\s*)('(?:[^'\\]|\\.)*')(,?\s*)$/.exec(lines[li + 1]);
    // 保留子行的缩进与行尾逗号，只换引号串
    lines[li + 1] = `${m2[1]}${quoted(text)}${m2[3]}`;
    replaced++;
    continue;
  }

  rejected.push(`${key}：第 ${li + 1} 行格式不认识，跳过（请手工改）`);
}

if (added.length) {
  // 追加在最后的 `};` 之前
  let closeAt = -1;
  for (let i = lines.length - 1; i >= 0; i--) {
    if (/^\s*\} as const;?\s*$/.test(lines[i]) || /^\s*\};?\s*$/.test(lines[i])) {
      closeAt = i;
      break;
    }
  }
  if (closeAt < 0) {
    console.error("找不到字典对象的结尾 `};`，放弃写入");
    process.exit(1);
  }
  const today = new Date().toISOString().slice(0, 10);
  const block = ["", `  // ── 追加于 ${today}（i18n P2 流水线）────────────────────────────`];
  for (const { key, text } of added) block.push(`  '${key}': '${toTsSingle(text)}',`);
  lines.splice(closeAt, 0, ...block);
}

const out = lines.join("\n");
if (!dry) writeFileSync(target.file, out, "utf8");

console.log(`[i18n:apply] ${chain}：替换 ${replaced} 条，追加 ${added.length} 条${dry ? "（--dry，未落盘）" : ""}`);
for (const { key } of added) console.log(`  + ${key}`);
if (skipped.length) console.log(`  跳过已有译文 ${skipped.length} 条（--overwrite 可覆盖）`);
for (const r of rejected) console.error(`  ✗ ${r}`);
if (rejected.length) process.exit(1);
