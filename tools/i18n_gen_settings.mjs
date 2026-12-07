// Settings.ts 的 key 生成器 —— 只做一件小事：把 FIELD_DEFS / GROUPS 里的中文
// **逐字**搬成 `docs/i18n/batch-settings.json` 的 zh 列。
//
// ── 为什么要有这一步（而不是我手抄）────────────────────────────────────
// `test/i18n-settings.test.ts` 会断言「`settings.field.<name>.label` 的 zh-CN
// 翻译 == FIELD_DEFS 里那一句中文」。手抄 60 多条长句必然抄错一两个标点
// （`…` vs `...`、`~` vs `～`、全角括号），而那个测试会把这种错报成
// 「翻译与源文案不一致」—— 排查起来像在查翻译问题，其实是搬运问题。
// 让机器搬，就没有搬运问题。
//
// 用法：`node tools/i18n_gen_settings.mjs`（会**覆盖** batch-settings.json 的
// zh 列，其余语言列原样保留 —— 所以重跑不会丢掉已经翻好的内容）。

import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const SRC = resolve(ROOT, "src/app/pages/Settings.ts");
const OUT = resolve(ROOT, "docs/i18n/batch-settings.json");
const LOCALES = ["en", "ja", "ko", "th", "de", "es", "fr"];

const code = readFileSync(SRC, "utf8");
const lines = code.split("\n");

/** 取一段区域（1-based 行号，含首尾）。 */
const region = (from, to) => lines.slice(from - 1, to).join("\n");

/** 从一段文本里按顺序抓 `label: '…'` 这类单行字面量。 */
function grab(text, field) {
  const out = [];
  const re = new RegExp(`\\b${field}:\\s*'((?:[^'\\\\]|\\\\.)*)'`, "g");
  let m;
  while ((m = re.exec(text)) !== null) out.push(m[1]);
  return out;
}

/** FIELD_DEFS 的每条要么一行写完、要么 `{ name: ..., label: ...` 换行接着写。 */
function parseFieldDefs(text) {
  const defs = [];
  // 按 `{ name: 'x'` 切开，每段到下一个 `{ name:` 为止
  const chunks = text.split(/\n\s*\{\s*name:\s*'/).slice(1);
  for (const raw of chunks) {
    const body = "{ name: '" + raw;
    const name = /^\{ name: '([a-z0-9_]+)'/.exec(body)?.[1];
    if (!name) continue;
    const def = { name, label: null, hint: null, unit: null, labels: {} };

    def.label = grab(body, "label")[0] ?? null;
    def.hint = grab(body, "hint")[0] ?? null;
    def.unit = grab(body, "unit")[0] ?? null;

    // labels 有两种形状：`labels: { a: 'x', b: 'y' }` 单行；
    // 或多行（每个 `k: 'v'` 各占一行，prettier 折行所致）。
    const lm = /labels:\s*\{([\s\S]*?)\n?\s*\},?\n/.exec(body + "\n");
    if (lm) {
      const inner = lm[1];
      const re = /([A-Za-z0-9_]+):\s*'((?:[^'\\]|\\.)*)'/g;
      let m;
      while ((m = re.exec(inner)) !== null) def.labels[m[1]] = m[2];
    }
    defs.push(def);
  }
  return defs;
}

/** GROUPS：`{ id: 'x', title: '…', desc: '…' }`，每条一行。 */
function parseGroups(text) {
  const out = [];
  const re = /\{\s*id:\s*'([a-z]+)',\s*title:\s*'((?:[^'\\]|\\.)*)',\s*desc:\s*'((?:[^'\\]|\\.)*)'\s*\}/g;
  let m;
  while ((m = re.exec(text)) !== null) out.push({ id: m[1], title: m[2], desc: m[3] });
  return out;
}

// FIELD_DEFS 在 200..340；GROUPS 在 134..148。行号变动时这里要跟着改 ——
// 所以不写死行号，改用"从标志行往下找到第一个 `];`"。
function sliceTo(fromMarker, startAt) {
  const start = lines.findIndex((l, i) => i >= startAt && l.includes(fromMarker));
  if (start < 0) throw new Error(`找不到标志行: ${fromMarker}`);
  let end = start;
  while (end < lines.length && !/^\];/.test(lines[end])) end++;
  return region(start + 1, end + 1);
}

const groupsText = sliceTo("const GROUPS:", 0);
const fieldText = sliceTo("const FIELD_DEFS:", 0);

const groups = parseGroups(groupsText);
const fields = parseFieldDefs(fieldText);

// ── 组装 ────────────────────────────────────────────────────────────────
const prev = existsSync(OUT) ? JSON.parse(readFileSync(OUT, "utf8")) : {};
const next = {
  _note:
    "zh 列由 tools/i18n_gen_settings.mjs 从 Settings.ts 逐字生成，不要手改；" +
    "其余语言列用 tools/i18n_apply.mjs 写入。",
};

let n = 0;
const put = (key, zh) => {
  const old = prev[key] ?? {};
  next[key] = { zh, ...Object.fromEntries(LOCALES.map((c) => [c, old[c] ?? ""])) };
  n++;
};

for (const g of groups) {
  put(`settings.group.${g.id}.title`, g.title);
  put(`settings.group.${g.id}.desc`, g.desc);
}
for (const f of fields) {
  if (f.label) put(`settings.field.${f.name}.label`, f.label);
  if (f.hint) put(`settings.field.${f.name}.hint`, f.hint);
  if (f.unit) put(`settings.field.${f.name}.unit`, f.unit);
  for (const [k, v] of Object.entries(f.labels)) put(`settings.field.${f.name}.opt.${k}`, v);
}

writeFileSync(OUT, JSON.stringify(next, null, 2) + "\n", "utf8");

const empty = Object.keys(next).filter((k) => k !== "_note" && LOCALES.some((c) => !next[k][c]));
console.log(`[gen] ${n} 条 key → docs/i18n/batch-settings.json`);
console.log(`[gen] groups=${groups.length} fields=${fields.length}`);
console.log(`[gen] 仍缺译文的：${empty.length ? empty.length + " 条" : "无"}`);
if (empty.length) console.log(`       例：${empty.slice(0, 5).join(" / ")}`);
