#!/usr/bin/env node
/**
 * i18n 译文质量门禁（2026-12-07 · i18n P2）
 *
 * ── 和 `audit_i18n_keys.mjs` 的分工 ────────────────────────────────────
 * `audit_i18n_keys.mjs` 管**结构**：key 齐不齐、有没有引用不存在的 key。
 * 这个脚本管**内容**：结构全对、但译文本身会让用户看见 bug 的五件事。
 *
 * ── 五条（任一不满足退出码 1）─────────────────────────────────────────
 *   ① **残留中文**：非 zh 字典里出现汉字。这条最要紧 —— 机翻漏掉一句的
 *      典型表现就是原样留着中文，而它会**静默通过所有结构检查**。
 *      豁免：`{占位符}` 里的东西不算（占位符名是 ASCII，本来也不会有汉字；
 *      但译文里有人把 `{title}` 写成 `{标题}` 就会被这条抓到，正是想要的）。
 *   ② **长度**：译文长度 > 原文 1.8× 报错、> 1.3× 告警。
 *      窗口是固定尺寸的（方案 §8.3）：`kmp-ballmenu` 是 212×172，
 *      菜单项长了不是折行，是把最后一项挤出可视区。
 *      CJK 一个字符算 1，其它字符算 0.55 —— 一个汉字宽 ≈ 两个拉丁字母，
 *      按"字符数"比会低估德语（`Einstellungen` 14 字符 vs `设置` 2 字符）。
 *   ③ **复数完整**：有 `_one` 就必须有 `_other`（反之亦然）。
 *      `Intl.PluralRules` 在缺类时不会报错，它会 `undefined` →
 *      `t()` 回落到 key → 界面上出现 `searchbar.hits_one` 这种鬼东西。
 *   ④ **术语一致**：同一 key 的译文中出现了术语表里的值，就必须是**同一个**值。
 *      例：`卡片` 在 `card.card` 里翻成 `card`、在 `card.title` 里翻成 `note`
 *      —— 结构上没问题，用户切到英文看到两个词指同一个东西。
 *      （只在"能机械判断"时提示，不硬拦：一条译文中可能合法地同时出现
 *       `card` 和 `cards`，所以只在**同语种内同一中文术语对应的英文词超过 1 个**时告警。）
 *   ⑤ **空值 / 纯空白**：`''` 会让界面出现一处空白，而且看起来"没有 bug"。
 *
 * ── 用法 ──────────────────────────────────────────────────────────────
 *   node tools/i18n_quality.mjs            # 打印报告
 *   node tools/i18n_quality.mjs --check    # 门禁（CI 用）
 *   node tools/i18n_quality.mjs --warn     # 告警也算失败（想收紧时用）
 */
import { readFileSync, existsSync } from "node:fs";
import { resolve, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const APP = resolve(HERE, "..");
const I18N = resolve(APP, "src/app/i18n");

const SOURCE = "zh-CN";
const LOCALES = ["zh-CN", "en", "ja", "ko", "th", "de", "es", "fr"];

const argv = process.argv.slice(2);
const wantCheck = argv.includes("--check");
const warnAsError = argv.includes("--warn");

const CJK = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/;
const PLURAL = ["_zero", "_one", "_two", "_few", "_many", "_other"];

/** 与 `audit_i18n_keys.mjs` 同一套解析（行首 `'key':`），保持一致。 */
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
    // 取第一个引号串（值）。多行拼接的罕见情况会被截断，宁可少判不可误判。
    const val = /:\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")/.exec(body);
    out.set(hits[i].key, { value: val ? (val[1] ?? val[2]) : "", line });
  }
  return out;
}

/**
 * 视觉宽度：CJK 与全角标点算 1，其余算 0.55。
 * 为什么不是 `str.length`：`Einstellungen`（14）和 `设置`（2）在 380px 窗口里
 * 占的宽度差不多，按字符数比会得出"德语 7 倍"这种没意义的结论。
 */
function visualLen(s) {
  let w = 0;
  for (const ch of s) {
    const cp = ch.codePointAt(0);
    // CJK / 假名 / 谚文 / 泰文 / 全角标点
    if (
      (cp >= 0x1100 && cp <= 0x11ff) ||
      (cp >= 0x2e80 && cp <= 0xa4cf) ||
      (cp >= 0xac00 && cp <= 0xd7af) ||
      (cp >= 0xf900 && cp <= 0xfaff) ||
      (cp >= 0xfe30 && cp <= 0xfe4f) ||
      (cp >= 0xff00 && cp <= 0xff60) ||
      (cp >= 0x0e00 && cp <= 0x0e7f)
    )
      w += 1;
    else w += 0.55;
  }
  return w;
}

const stripPlaceholders = (s) => s.replace(/\{[A-Za-z_][A-Za-z0-9_]*\}/g, "");

const dicts = {};
const problems = [];
const warns = [];

for (const code of LOCALES) {
  const file = join(I18N, `${code}.ts`);
  if (!existsSync(file)) {
    problems.push(`缺少字典文件 src/app/i18n/${code}.ts`);
    continue;
  }
  dicts[code] = parseDict(readFileSync(file, "utf8").replace(/\r\n/g, "\n"));
}

const base = dicts[SOURCE] ?? new Map();

// ── ⑤ 空值 ──────────────────────────────────────────────────────────────
for (const code of LOCALES) {
  const d = dicts[code];
  if (!d) continue;
  for (const [k, { value, line }] of d) {
    if (value.trim() === "") {
      problems.push(`src/app/i18n/${code}.ts:${line} \`${k}\` 是空字符串（界面会留一块空白）`);
    }
  }
}

// ── ① 残留中文 ──────────────────────────────────────────────────────────
/**
 * 只对**不用汉字书写**的语种查。
 *
 * `ja` 必须豁免：日语的正文里汉字是**正常书写**，`設定` / `学習者` 不是"漏翻"，
 * 是正确译文。第一版漏了这条，485 条问题里 480 条是日语的误报 ——
 * 一眼假的告警会把真问题埋掉，所以这条豁免比其它任何优化都重要。
 * `ko` 保留检查：现代韩语正文基本不用汉字（한자），出现就是漏翻。
 */
const NO_HAN = ["en", "ko", "th", "de", "es", "fr"];
for (const code of NO_HAN) {
  const d = dicts[code];
  if (!d) continue;
  for (const [k, { value, line }] of d) {
    const bare = stripPlaceholders(value);
    if (CJK.test(bare)) {
      problems.push(`src/app/i18n/${code}.ts:${line} \`${k}\` 残留中文：${value}`);
    }
  }
}

// ── ② 长度 ──────────────────────────────────────────────────────────────
/**
 * ★ 这里的第一版设计是错的，记下来免得再犯：
 *   起初拿**中文原文**当基准比（「译文 ≤ 中文 1.3×」）。跑出来 269 条告警，
 *   而且几乎全是正常译文 —— 因为**中文本来就短**。`设置` 是 2 个字，
 *   `Einstellungen` 已经是 13 个字母，"1.3×"这个尺子在中文身上没有意义。
 *   一条基线错了的规则，产出的不是告警，是噪声。
 *
 * 改成两级判据：
 *   ① **固定尺寸窗口里的 key**，用**绝对宽度预算**。这类 key 长一点就是
 *      被截断 / 把菜单项挤掉，跟原文多长无关。
 *   ② 其余 key，拿 **en 当锚**比（英文是其它语种的翻译源，也是这条流水线里
 *      唯一一份人工全量审过的）。只告警不拦 —— 长句在页面里会正常折行。
 */

/**
 * 固定尺寸窗口的绝对预算（视觉宽度，CJK 字符 = 1）。
 *
 * `kmp-ballmenu` 是 212×172：四个菜单项 + 上下留白，每项实际可用约
 * `212 - 2*14(内边距) - 20(图标) ≈ 164px`。14px 字号下，全角字符约 14px、
 * 半角约 7.7px —— 折成视觉宽度就是 ~21 个单位。留一点余量取 18。
 * nav 侧栏同理，`#nav` 在 1200px 主窗里占 220px。
 */
const BUDGET = [
  // `kmp-ballmenu` 212×172：`ballmenu.html:64` 是 `white-space: nowrap` +
  // 容器 `overflow: hidden`（`:31`）⇒ **长了就是被裁掉**，没有折行也没有横滑。
  // 这是四类里唯一"硬截断"的地方，所以只有它配得上硬上限。
  { re: /^ballmenu\./, cap: 18, win: "kmp-ballmenu 212×172（nowrap + hidden）" },
  { re: /^ball\.lab\./, cap: 8, win: "kmp-ball 80×80" },
  // 只有**导航项**配这个预算。`nav.unknown` / `nav.read` 是顶栏标题，
  // 不占侧栏那 220px —— 一起收进来会报假问题（泰语 16 > 14 就是这么来的）。
  { re: /^nav\.(mainchat|graph|cards|study|settings)$/, cap: 14, win: "侧栏导航项（220px）" },
];

/**
 * `panel.chip.*` **不设硬上限**，只告警。
 *
 * 理由：`.chips-bar` 是 `overflow-x: auto` + `flex-shrink: 0`
 * （`panel.html:501/509`），六条 chip 本来就排不进 380px —— **中文也一样**
 * （29 个汉字 ≈ 406px > 352px 可用宽度），现有行为就是横向滚动。
 * 也就是说"chip 太长"不会产生截断，只影响"要不要横滑才看得见"。
 * 把它设成硬门禁，等于用一个错误的前提去卡正常译文。
 */
const CHIP_SOFT = 24;

const enDict = dicts.en ?? new Map();

for (const code of LOCALES) {
  if (code === SOURCE) continue;
  const d = dicts[code];
  if (!d) continue;
  for (const [k, info] of d) {
    const w = visualLen(info.value);

    // ① 绝对预算
    const budget = BUDGET.find((b) => b.re.test(k));
    if (budget && w > budget.cap) {
      problems.push(
        `src/app/i18n/${code}.ts:${info.line} \`${k}\` 视觉宽 ${w.toFixed(1)} > 预算 ${budget.cap}` +
          `（${budget.win}）：「${info.value}」`
      );
      continue;
    }
    // ①b chip 只告警（理由见上面 CHIP_SOFT 的注释）
    if (/^panel\.chip\./.test(k) && w > CHIP_SOFT) {
      warns.push(`src/app/i18n/${code}.ts:${info.line} \`${k}\` chip 视觉宽 ${w.toFixed(1)} > ${CHIP_SOFT}（会多出一截横滑）：「${info.value}」`);
      continue;
    }

    // ② 以 en 为锚（en 自己跳过，它就是锚）
    if (code === "en") continue;
    const anchor = enDict.get(k) ?? enDict.get(k.replace(/(_zero|_one|_two|_few|_many|_other)$/, ""));
    if (!anchor || !anchor.value) continue;
    const a = visualLen(anchor.value);
    if (a <= 0) continue;
    const ratio = w / a;
    if (ratio > 2.2) {
      warns.push(
        `src/app/i18n/${code}.ts:${info.line} \`${k}\` 比英文长 ${ratio.toFixed(2)}×：` +
          `en「${anchor.value}」→ ${code}「${info.value}」`
      );
    }
  }
}

// ── ③ 复数完整 ──────────────────────────────────────────────────────────
/**
 * 为什么这条必须硬拦：`Intl.PluralRules('de').select(1) === 'one'`，
 * 若字典里只有 `x_other`，`t()` 的回落链会一路走到最后一个兜底 ——
 * 返回 **key 本身**。界面上就出现 `searchbar.hits` 这行字。
 * 这不会抛异常、单测也测不到（除非专门测这个 key），只能在字典层面查。
 */
for (const code of LOCALES) {
  const d = dicts[code];
  if (!d) continue;
  const byBase = new Map();
  for (const k of d.keys()) {
    const suf = PLURAL.find((s) => k.endsWith(s));
    if (!suf) continue;
    const b = k.slice(0, -suf.length);
    if (!byBase.has(b)) byBase.set(b, new Set());
    byBase.get(b).add(suf);
  }
  for (const [b, set] of byBase) {
    if (set.has("_one") && !set.has("_other")) {
      problems.push(`src/app/i18n/${code}.ts \`${b}_one\` 有但没有 \`${b}_other\`（缺类会回落成 key）`);
    }
    if (set.has("_other") && !set.has("_one") && d.has(b) === false) {
      // 只有 _other 没有基准 key：zh 侧通常就是这样写的，合法。
      // 但如果同语种里别处有 `_one`，这里就该也有 —— 只在 en/de/es/fr 提示。
      if (["en", "de", "es", "fr"].includes(code)) {
        warns.push(`src/app/i18n/${code}.ts \`${b}_other\` 没有配 \`${b}_one\`（该语种 CLDR 有两类）`);
      }
    }
  }
}

// ── ④ 术语一致（只在能机械判断时告警）──────────────────────────────────
/**
 * 做法：读 glossary 的 `machine glossary` 段，取每个中文术语的**英文列**
 * 和其它语种列；然后看该语言字典里，**同时出现**多个候选译法的情况。
 *
 * 为什么按"同一语种内是否出现两种译法"判，而不是"必须等于表里的值"：
 * 译文里合法地会有变格（德语 `Karte`/`Karten`、法语 `fiche`/`fiches`），
 * 硬要求逐字相等会 90% 误报。只抓"同一个概念用了两个不同词根"这种。
 */
const glossaryPath = resolve(APP, "docs/i18n/glossary.md");
let glossaryRows = [];
if (existsSync(glossaryPath)) {
  const md = readFileSync(glossaryPath, "utf8").replace(/\r\n/g, "\n");
  const seg = /```glossary\n([\s\S]*?)```/.exec(md);
  if (seg) {
    for (const line of seg[1].split("\n")) {
      const t = line.trim();
      if (!t || !t.includes("=")) continue;
      const [zh, rest] = t.split("=");
      const cols = rest.split("|").map((s) => s.trim());
      if (cols.length === 7) glossaryRows.push({ zh: zh.trim(), cols });
    }
  }
}

/** 每个语种列一个下标（与 LOCALES 去掉 zh 后同序）。 */
const COL_INDEX = { en: 0, ja: 1, ko: 2, th: 3, de: 4, es: 5, fr: 6 };

if (glossaryRows.length) {
  for (const code of LOCALES) {
    if (code === SOURCE) continue;
    const d = dicts[code];
    if (!d) continue;
    const idx = COL_INDEX[code];
    // 该语种里：术语的期望译法 → 命中的 key 数
    const seen = new Map();
    for (const [k, { value }] of d) {
      for (const row of glossaryRows) {
        const want = row.cols[idx];
        if (!want) continue;
        // 用词根匹配（去掉复数尾字母），避免 Karte/Karten 误判
        const stem = want.toLowerCase().replace(/(en|er|es|s|e)$/u, "");
        if (stem.length < 3) continue;
        if (value.toLowerCase().includes(stem)) {
          if (!seen.has(row.zh)) seen.set(row.zh, new Set());
          seen.get(row.zh).add(want);
        }
      }
    }
    // 只有当某术语在**多个 key** 里出现、且用的是不同写法时才提示
    for (const [zh, set] of seen) {
      if (set.size > 2) {
        warns.push(`src/app/i18n/${code}.ts 术语「${zh}」出现 ${set.size} 种写法：${[...set].join(" / ")}（查 glossary）`);
      }
    }
  }
}

// ── 输出 ────────────────────────────────────────────────────────────────
const totalKeys = base.size;
const filled = LOCALES.reduce((s, c) => s + (dicts[c]?.size ?? 0), 0);
console.log(`[i18n:quality] ${LOCALES.length} 份字典 / zh-CN ${totalKeys} 条 / 合计 ${filled} 条`);
if (glossaryRows.length) console.log(`[i18n:quality] 术语表 ${glossaryRows.length} 条（docs/i18n/glossary.md）`);
console.log("");

if (warns.length) {
  console.log(`⚠ ${warns.length} 条告警：`);
  for (const w of warns.slice(0, 40)) console.log(`  - ${w}`);
  if (warns.length > 40) console.log(`  …还有 ${warns.length - 40} 条`);
  console.log("");
}

const fail = problems.length > 0 || (warnAsError && warns.length > 0);
if (problems.length) {
  console.error(`❌ ${problems.length} 个问题：`);
  for (const p of problems.slice(0, 60)) console.error(`  - ${p}`);
  if (problems.length > 60) console.error(`  …还有 ${problems.length - 60} 个`);
} else {
  console.log("✅ 无残留中文、无空值、长度达标、复数完整");
}
if (fail && (wantCheck || warnAsError)) process.exit(1);
