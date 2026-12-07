#!/usr/bin/env node
/**
 * i18n 机翻 prompt 生成器（2026-12-07 · i18n P2）
 *
 * ── 为什么要有这个脚本，而不是"直接让 AI 翻" ──────────────────────────
 * 方案 §7.2 的流水线里，机翻是**可复现的一步**：
 *
 *   ① 抽取（`i18n_extract.mjs`）→ 人工 review「抽对了没」
 *   ② 机翻（本脚本产 prompt）+ 术语表 → 7 份 .ts
 *   ③ 自动检查（`i18n_quality.mjs`）
 *   ④ 人工复核
 *
 * 如果第 ② 步是"某人在聊天框里贴一段中文让 AI 翻"，那么：
 *   · 下次要补三条新 key 时，没人知道上次用的是哪个 prompt、哪版术语表；
 *   · 同一批 key 换个模型/换个问法，译文风格就漂了；
 *   · 无法回答"这句德文是谁、按什么规则翻的"。
 * 把手写的 prompt **变成脚本输出**，这三个问题一起消失。
 *
 * ── 设计要点 ──────────────────────────────────────────────────────────
 * · **以中文为准，但英文先出**（glossary §原则②）：`--chain en` 产中→英的 prompt，
 *   `--chain de` 产英→德的 prompt，源文本取自已有的 `en.ts`。这样德/日/泰的
 *   输入是英文而不是中文，机翻质量高一截，而且术语用英文词根对齐更稳。
 * · **只产"缺的"**：默认跳过已有译文的 key，`--all` 才全量重翻。
 *   重翻已有的译文是流水线里最不该做的事 —— 人工复核过的句子会被机器覆盖。
 * · **把约束写进 prompt**：占位符原样、长度上限、术语表、不要 Markdown、
 *   不要解释性前缀。约束写在 prompt 里比写在文档里有效。
 *
 * ── 用法 ──────────────────────────────────────────────────────────────
 *   node tools/i18n_mt_prompt.mjs --chain en                  # 中 → 英（全量缺的）
 *   node tools/i18n_mt_prompt.mjs --chain de --limit 40       # 英 → 德，只出 40 条
 *   node tools/i18n_mt_prompt.mjs --chain ja --keys nav.mainchat,topbar.badge.armed
 *   node tools/i18n_mt_prompt.mjs --chain en --out docs/i18n/batch/en-001.md
 *   node tools/i18n_mt_prompt.mjs --missing                   # 只报每档缺多少条
 */
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
import { resolve, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const APP = resolve(HERE, "..");
const I18N = resolve(APP, "src/app/i18n");

const SOURCE = "zh-CN";
const TARGETS = ["en", "ja", "ko", "th", "de", "es", "fr"];
/** 与 `docs/i18n/glossary.md` 的 `machine glossary` 段同序（去掉 zh-CN）。 */
const COL_INDEX = { en: 0, ja: 1, ko: 2, th: 3, de: 4, es: 5, fr: 6 };

const LANG_NAME = {
  en: "English",
  ja: "Japanese",
  ko: "Korean",
  th: "Thai",
  de: "German",
  es: "Spanish",
  fr: "French",
  "zh-CN": "Simplified Chinese",
};

const argv = process.argv.slice(2);
const argOf = (name, dflt = null) => {
  const i = argv.indexOf(name);
  return i >= 0 && argv[i + 1] && !argv[i + 1].startsWith("--") ? argv[i + 1] : dflt;
};
const chain = argOf("--chain", "en");
const limit = Number(argOf("--limit", "0")) || 0;
const outFile = argOf("--out", null);
const onlyMissing = !argv.includes("--all");
const onlyKeys = argOf("--keys", null);
const showMissing = argv.includes("--missing");

if (!TARGETS.includes(chain)) {
  console.error(`--chain 必须是 ${TARGETS.join(" / ")} 之一`);
  process.exit(2);
}

/** 与另两个脚本同一套解析（行首 `'key':`），保证三处看到的是同一份事实。 */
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
    const line = code.slice(0, start).split("\n").length;
    const val = /:\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")/.exec(body);
    out.set(hits[i].key, { value: val ? (val[1] ?? val[2]) : "", line });
  }
  return out;
}

function loadDict(code) {
  const f = join(I18N, `${code}.ts`);
  if (!existsSync(f)) return new Map();
  return parseDict(readFileSync(f, "utf8").replace(/\r\n/g, "\n"));
}

const zh = loadDict(SOURCE);
const target = loadDict(chain);
const pivot = chain === "en" ? zh : loadDict("en");

// ── 术语表 ──────────────────────────────────────────────────────────────
function loadGlossary() {
  const f = resolve(APP, "docs/i18n/glossary.md");
  if (!existsSync(f)) return [];
  const md = readFileSync(f, "utf8").replace(/\r\n/g, "\n");
  const seg = /```glossary\n([\s\S]*?)```/.exec(md);
  if (!seg) return [];
  const rows = [];
  for (const line of seg[1].split("\n")) {
    const t = line.trim();
    if (!t || !t.includes("=")) continue;
    const [z, rest] = t.split("=");
    const cols = rest.split("|").map((s) => s.trim());
    if (cols.length === 7) rows.push({ zh: z.trim(), cols });
  }
  return rows;
}
const glossary = loadGlossary();

// ── 待翻清单 ────────────────────────────────────────────────────────────
/**
 * 一条 key 算"缺"，有两种情况，都算缺：
 *   · 目标字典里完全没有这条 key；
 *   · 有 key 但值是**中文原文**（机翻没真翻，常见于批量脚本写入失败）。
 * 第二种最容易混过去 —— 结构检查全过，界面上是中文。
 */
const CJK = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/;
const PLURAL = ["_zero", "_one", "_two", "_few", "_many", "_other"];
const stripPlural = (k) => {
  for (const s of PLURAL) if (k.endsWith(s)) return k.slice(0, -s.length);
  return k;
};

const todo = [];
for (const [k, info] of zh) {
  if (onlyKeys) {
    const want = onlyKeys.split(",").map((s) => s.trim());
    if (!want.some((w) => k === w || k.startsWith(w + "."))) continue;
  }
  const has = target.has(k);
  const entry = { key: k, zh: info.value, en: pivot.get(k)?.value ?? "" };
  if (!has) {
    todo.push(entry);
    continue;
  }
  // 已经有译文：默认跳过（人工复核过的句子不能被机器覆盖）；
  // `--all` 时才全量重出。
  if (!onlyMissing) {
    todo.push(entry);
    continue;
  }
  if (chain === "en") continue;
  const v = target.get(k).value;
  // 与中文原文逐字相同 = 大概率没翻（这些 key 的中文都是完整句子，
  // `OK` / `KMP` 这类天然同形的 key 不含汉字，不会走到这里）
  //
  // 日语例外：短界面词在日语里本来就写成同一个汉字 —— 保存 / 要点 / 原文 /
  // 回答 / 支持 / 小·中·大 / 空 / 日 / 年 都是正确译文，不是漏翻。
  // 第一版没豁免，报出 26 条"疑似未翻"，逐条核对后**全是误报**
  // （`GRAPH.REL_TYPES.05 => 回答` 就是日语该写的样子）。
  // 这和 `i18n_quality.mjs` 里那条 `NO_HAN` 豁免是同一件事，
  // 只是那边比的是"残留中文"，这边比的是"与中文逐字相同"。
  if (chain !== "ja" && CJK.test(v) && v === info.value) todo.push(entry);
}

if (showMissing) {
  console.log(`[i18n:mt] 源 zh-CN ${zh.size} 条`);
  for (const t of TARGETS) {
    const d = loadDict(t);
    const missing = [...zh.keys()].filter((k) => !d.has(k)).length;
    // 同上：日语里"与中文逐字相同"是正常的，报出来只会训练人忽略这条统计。
    const same =
      t === "ja"
        ? 0
        : [...zh.entries()].filter(([k, i]) => d.has(k) && d.get(k).value === i.value && CJK.test(i.value)).length;
    console.log(`  ${t.padEnd(6)} 有 ${String(d.size).padStart(4)} 条 / 缺 ${String(missing).padStart(4)} 条 / 疑似未翻 ${same} 条`);
  }
  process.exit(0);
}

if (!todo.length) {
  console.log(`[i18n:mt] ${chain} 没有待翻的 key（${onlyMissing ? "只查缺失时" : "全量"}）`);
  process.exit(0);
}

const batch = limit > 0 ? todo.slice(0, limit) : todo;

// ── prompt ──────────────────────────────────────────────────────────────
const srcLang = chain === "en" ? "zh-CN" : "en";
const gl = chain === "en" ? "" : "";
const idx = COL_INDEX[chain];
const glossLines = glossary
  .map((r) => {
    const srcWord = chain === "en" ? r.zh : r.cols[0];
    return `- 「${srcWord}」→ **${r.cols[idx]}**`;
  })
  .join("\n");

const rows = batch.map((r, i) => {
  const from = chain === "en" ? r.zh : r.en || r.zh;
  return `${i + 1}. key: \`${r.key}\`\n   源（${LANG_NAME[srcLang]}）：${from}`;
});

const prompt = `你是 ${LANG_NAME[chain]} 的本地化译者。把这个软件（KMP，一个"圈选屏幕 → 自动生成知识卡片 → 卡片带出处"的学习工具）的界面文案从 ${LANG_NAME[srcLang]} 译成 ${LANG_NAME[chain]}。

## 必须遵守

1. **只输出 JSON**，形如 \`{"<key>": "<译文>"}\`，不要 Markdown 代码块、不要解释、不要序号。
   我拿到结果会直接写进 TypeScript 字典文件，多一个字都会导致解析失败。
2. **占位符原样保留**：\`{n}\` \`{title}\` \`{key}\` \`{e}\` \`{real}\` \`{name}\` \`{q}\` \`{quote}\` 一个都不能改、不能删、不能翻。
   它们在运行时会替换成具体值。语序可以调（把 \`{n}\` 放到句尾是**允许且常见**的），
   但**花括号里的标识符本身**必须是 ASCII 原样。
3. **这是界面文案，不是文章**：
   - 按钮 / 菜单 / 标签：短，不要句号，不要加"请"（${LANG_NAME[chain]} 的界面按钮不用敬语堆砌）；
   - \`title\` / \`aria-label\` 类（key 里带 title/Tip/Aria/Desc 的）：可以是完整句子；
   - 不要加感叹号，不要营销腔，不要 emoji。
4. **长度**：\`ballmenu.*\` 是 212×172 的弹出菜单，**必须短**（目标 ≤ 18 个视觉宽，一个汉字或一个假名算 1，一个拉丁字母算 0.55）；
   \`nav.*\` 是侧栏导航项（220px 宽）；其余可以正常写。
   拿不准就写短的那个说法，宁可朴素。
5. **术语必须用下面这张表**，不许自创同义词：

${glossLines || "（本语种无强制术语）"}

6. **专有名词不翻**：\`KMP\`、\`Alt+1\`、\`Ctrl\`、\`Esc\`、文件名、日期格式里的数字。
7. **含义优先于字面**：源文里"圈选"指"框选屏幕区域"，不是"选中文字"；
   "判读"指"模型阅读卡片"，不是"评判"；"点读"指"朗读长文"。
   译完自己回读一遍：一个没装过这软件的人看得懂吗？

## 待译条目（${batch.length} 条）

${rows.join("\n")}
`;

if (outFile) {
  const p = resolve(APP, outFile);
  if (!existsSync(dirname(p))) mkdirSync(dirname(p), { recursive: true });
  writeFileSync(p, prompt, "utf8");
  console.log(`[i18n:mt] ${chain} 待翻 ${todo.length} 条，本批 ${batch.length} 条 → ${outFile}`);
} else {
  console.log(prompt);
}
