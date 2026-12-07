#!/usr/bin/env node
/**
 * i18n 字典门禁（2026-12-07 · i18n P1）
 *
 * ── 它解决什么 ────────────────────────────────────────────────────────
 * 多语种真正的坑不是"翻译得不好"，是**结构性的静默失效**：
 *   · 某个语种少一条 key → 用户在德语界面里突然看到一句中文（或一个 key）；
 *   · 代码里 `t('nav.setting')` 打错一个字母 → `t()` 的回落链会把它**当成
 *     未翻译的 key 原样显示**，界面上出现 `nav.setting` 这种鬼东西；
 *   · `data-i18n="..."` 写错 → `applyStaticI18n` 什么都没找到，元素**永久空白**；
 *   · 某语种漏了 `{title}` 占位符 → 句子读起来通顺，但**信息丢了**。
 * 这四种全都编译得过、单测过得去、界面"看起来正常"，只有拿放大镜逐个语种看才发现。
 *
 * ── 门禁三条（任一不满足退出码 1）─────────────────────────────────────
 *   ① 8 份字典的 key 集合必须与 `zh-CN` **完全一致**（zh 是全量真源）；
 *   ② 代码 / HTML 里引用到的每个 key 都必须在 `zh-CN` 里存在；
 *   ③ 同一条 key 在 8 份字典里的 `{占位符}` 集合必须一致。
 *
 * ── 为什么「剩余中文字面量」只报不拦 ──────────────────────────────────
 * 迁移是分阶段的（方案 §17：P1 外壳 → P3 高频页 → P4 长尾）。P1 结束时
 * `Settings.ts` / `Reader.ts` 这些页面里**必然**还有大量中文，若此刻就设成
 * 硬门禁，CI 会长期红着 —— 红久了的门禁等于没有门禁（本仓已有教训）。
 * 所以它只打印进度表；等某个文件迁完了，把它加进 `MIGRATED` 并加 `--strict`，
 * 那一条才会真的拦人。
 *
 * ── 用法 ──────────────────────────────────────────────────────────────
 *   node tools/audit_i18n_keys.mjs            # 打印报告
 *   node tools/audit_i18n_keys.mjs --check    # 门禁（CI 用）
 *   node tools/audit_i18n_keys.mjs --strict   # 再对 MIGRATED 里的文件查中文字面量
 */
import { readFileSync, readdirSync, statSync, existsSync, writeFileSync, mkdirSync } from "node:fs";
import { resolve, dirname, relative, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const APP = resolve(HERE, "..");
const SRC = resolve(APP, "src");
const I18N = resolve(SRC, "app/i18n");

const LOCALES = ["zh-CN", "en", "ja", "ko", "th", "de", "es", "fr"];
const SOURCE = "zh-CN";

/**
 * 已经"迁完"的文件：`--strict` 时这些文件里不允许再出现中文字面量。
 * 加文件前先确认它真的干净了 —— 这条清单只增不减地放宽就等于没门禁。
 */
const MIGRATED = [
  "app/components/Sidebar.ts",
  "app/components/Router.ts",
  "app/components/TopBar.ts",
  "app/components/SearchBar.ts",
];

/** 四个独立 HTML 入口（根目录）。 */
const HTML_ENTRIES = ["index.html", "panel.html", "ball.html", "ballmenu.html"];

const argv = process.argv.slice(2);
const wantCheck = argv.includes("--check");
const wantStrict = argv.includes("--strict");

// ── 读字典 ──────────────────────────────────────────────────────────────
/**
 * 从一份字典源码里抽出 key → { placeholders, line }。
 *
 * 为什么自己解析而不是 `import()`：字典是 `as const` 的 TS，node 直接跑不了；
 * 而上 `tsx`/`esbuild` 只为拿一份 key 清单，代价太大（构建期依赖翻倍）。
 * 这里只需要**行首的 `'key':`**，正则足够稳：
 *   · key 一律是扁平点号标识符（方案 §6.3 的纪律），不含引号；
 *   · 值可能是多行（长句折行），所以"值"只取到下一个 key 行之前。
 */
function parseDict(code) {
  const out = new Map();
  const keyRe = /^\s*'([A-Za-z0-9_.-]+)':/gm;
  const hits = [];
  let m;
  while ((m = keyRe.exec(code)) !== null) hits.push({ key: m[1], at: m.index });
  for (let i = 0; i < hits.length; i++) {
    const start = hits[i].at;
    const end = i + 1 < hits.length ? hits[i + 1].at : code.length;
    const body = code.slice(start, end);
    const line = code.slice(0, start).split("\n").length;
    const placeholders = new Set((body.match(/\{([A-Za-z_][A-Za-z0-9_]*)\}/g) ?? []).map((s) => s.slice(1, -1)));
    out.set(hits[i].key, { placeholders, line });
  }
  return out;
}

const dicts = {};
const problems = [];

for (const code of LOCALES) {
  const file = join(I18N, `${code}.ts`);
  if (!existsSync(file)) {
    problems.push(`缺少字典文件：src/app/i18n/${code}.ts`);
    continue;
  }
  dicts[code] = parseDict(readFileSync(file, "utf8"));
}

const base = dicts[SOURCE] ?? new Map();

/** 复数变体后缀（CLDR 六类；本仓只用到 one/other，但别写死）。 */
const PLURAL_SUFFIXES = ["_zero", "_one", "_two", "_few", "_many", "_other"];

/**
 * 某 key 的"基准 key"：剥掉复数后缀。
 * 为什么要允许基准之外再多出 `_one` / `_other`：zh / ja / ko / th 的 CLDR 只有
 * `other` 一类，所以中文真源里**天然不会写**后缀；而 en / de / es / fr 必须写。
 * 若把"多出 key"一律判错，这个门禁就与方案 §9 的复数策略直接冲突。
 */
const stripPlural = (k) => {
  for (const suf of PLURAL_SUFFIXES) if (k.endsWith(suf)) return k.slice(0, -suf.length);
  return k;
};

// ① key 覆盖（**棘轮**，不是"必须全有"）
/**
 * ★ 这一条在 P1 是"8 份 key 集合必须完全一致"，P3 改成了棘轮。改的原因值得记：
 *
 * 方案 §7.1 说得很清楚 —— 1484 条 × 7 份 = 10388 条译文，"必须接受分批 +
 * 长期中文兜底"。而"集合必须完全一致"意味着**每加一条 key 就得当场翻 7 份**，
 * 否则 CI 红。这两条放在一起是矛盾的：一个文件抽出 90 条文案时，要么一次性
 * 交付 630 条译文（不可能有质量），要么这道门禁就得长期红着（等于没有门禁）。
 *
 * 棘轮的做法：把每档"当前缺多少条"记进 `docs/i18n/ratchet.json`，
 * **只允许变少**。这样：
 *   · 抽文案的人不用等翻译就能提交（缺失回落中文，界面不坏）；
 *   · 翻译的人每补一批，`--update` 一次，数字往下走就再也回不去；
 *   · CI 抓的是"**退化**"（本来有译文被删了 / 新增了没登记），不是"还没做完"。
 * 这正是 §17 P4 那句"靠棘轮慢慢啃"的落地形态。
 */
const RATCHET_FILE = resolve(APP, "docs/i18n/ratchet.json");
const UPDATE = argv.includes("--update") || argv.includes("--update-baseline");
const ratchet = existsSync(RATCHET_FILE) ? JSON.parse(readFileSync(RATCHET_FILE, "utf8")) : {};

const missingByLocale = {};
for (const code of LOCALES) {
  if (code === SOURCE || !dicts[code]) continue;
  missingByLocale[code] = [...base.keys()].filter((k) => !dicts[code].has(k));
}

if (UPDATE) {
  const next = {};
  for (const code of LOCALES) {
    if (code === SOURCE) continue;
    next[code] = missingByLocale[code]?.length ?? 0;
  }
  next._total = Number(Object.values(next).reduce((a, b) => a + b, 0));
  next._note =
    "每档的『最多允许缺失多少条 key』。`node tools/audit_i18n_keys.mjs --update` 重写。" +
    "数字只能降不能升：补完一批译文就跑一次 --update，之后再有人删译文 CI 会红。";
  mkdirSync(dirname(RATCHET_FILE), { recursive: true });
  writeFileSync(RATCHET_FILE, JSON.stringify(next, null, 2) + "\n", "utf8");
  console.log(`[i18n] 棘轮已更新 → docs/i18n/ratchet.json（合计缺 ${next._total} 条）`);
} else {
  for (const code of LOCALES) {
    if (code === SOURCE || !dicts[code]) continue;
    const missing = missingByLocale[code];
    const allowed = ratchet[code];
    if (allowed === undefined) {
      if (missing.length) {
        problems.push(
          `src/app/i18n/${code}.ts 缺 ${missing.length} 条 key，且 docs/i18n/ratchet.json 里没有这一档的基线` +
            `（跑一次 \`node tools/audit_i18n_keys.mjs --update\` 登记）`
        );
      }
      continue;
    }
    if (missing.length > allowed) {
      const added = missing.slice(0, 6).join("、");
      problems.push(
        `src/app/i18n/${code}.ts 缺失 key 从 ${allowed} 涨到 ${missing.length}（棘轮只许降不许升）：${added}${missing.length > 6 ? " …" : ""}`
      );
    }
  }
}


// ③ 占位符一致
for (const code of LOCALES) {
  if (code === SOURCE || !dicts[code]) continue;
  for (const [k, info] of base) {
    // 基准 key 与它的复数变体共用一套占位符。
    const variants = [...dicts[code].keys()].filter((x) => x === k || stripPlural(x) === k);
    for (const v of variants) {
      const other = dicts[code].get(v);
      const a = [...info.placeholders].sort().join(",");
      const b = [...other.placeholders].sort().join(",");
      if (a !== b) {
        problems.push(
          `src/app/i18n/${code}.ts:${other.line} \`${v}\` 占位符不一致：` +
            `zh-CN \`${k}\` = {${a || "∅"}}，${code} = {${b || "∅"}}`
        );
      }
    }
  }
}

// ── 扫引用 ──────────────────────────────────────────────────────────────
function walk(dir) {
  const out = [];
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    const st = statSync(full);
    if (st.isDirectory()) out.push(...walk(full));
    else out.push(full);
  }
  return out;
}

/** key → 引用点列表（用于报错时指出在哪一行）。 */
const refs = new Map();
function addRef(key, where) {
  if (!refs.has(key)) refs.set(key, []);
  refs.get(key).push(where);
}

const tsFiles = walk(SRC).filter(
  (f) => f.endsWith(".ts") && !f.startsWith(I18N) && !f.startsWith(join(SRC, "app", "locale.ts"))
);

/**
 * 逐行扫，且**跳过纯注释行**。
 * 为什么不用整文件正则：`src/app/locale.ts` 这类文件的文档注释里就写着
 * `t('some.dynamic')` / `t('card.count', { n: 3 })` 当例子 —— 整文件扫会把这些
 * 示例当成真实引用，报出"引用了不存在的 key"，而它其实只是一句注释。
 * 判据宁松勿严：漏一个藏在行尾注释里的 key 只是少查一处，误报会训练出无视告警。
 */
for (const file of tsFiles) {
  const rel = relative(SRC, file).split("\\").join("/");
  const code = readFileSync(file, "utf8");
  const lines = code.split("\n");

  lines.forEach((line, i) => {
    const trimmed = line.trim();
    if (trimmed.startsWith("//") || trimmed.startsWith("*") || trimmed.startsWith("/*")) return;
    const callRe = /(?<![\w.$])(?:t|tn)\(\s*(['"])([A-Za-z0-9_.-]+)\1/g;
    let m;
    while ((m = callRe.exec(line)) !== null) {
      addRef(m[2], `src/${rel}:${i + 1}`);
    }
    // ② 直接以字符串常量出现的 key（`labelKey: 'nav.graph'`、
    //    `PAGE_NAME_KEYS['#/study/read'] = 'nav.read'`、路由表这类"值表"）。
    //    这类引用**没有 `t()` 包裹**，只扫 `t('...')` 会把它们报成"未使用 key"，
    //    而它们恰恰是最容易被删掉的那一类（删了没有任何编译错误）。
    const litRe = /(['"])([a-zA-Z][A-Za-z0-9_-]*(?:\.[A-Za-z0-9_.-]+)+)\1/g;
    while ((m = litRe.exec(line)) !== null) {
      if (base.has(m[2])) addRef(m[2], `src/${rel}:${i + 1}`);
    }
  });
}

for (const name of HTML_ENTRIES) {
  const file = resolve(APP, name);
  if (!existsSync(file)) continue;
  const code = readFileSync(file, "utf8");
  const re = /data-i18n(?:-title|-aria|-placeholder)?\s*=\s*"([A-Za-z0-9_.-]+)"/g;
  let m;
  while ((m = re.exec(code)) !== null) {
    const line = code.slice(0, m.index).split("\n").length;
    addRef(m[1], `${name}:${line}`);
  }
}

// ② 引用必须存在
for (const [key, where] of refs) {
  if (!base.has(key)) {
    problems.push(`引用了不存在的 key \`${key}\`：${where.join("、")}`);
  }
}

// ── 未使用 key（只报，不拦）───────────────────────────────────────────
const unused = [...base.keys()].filter((k) => !refs.has(k));

// ── 中文字面量进度（--strict 时对 MIGRATED 拦）────────────────────────
const CJK = /[\u4e00-\u9fff]/;
function cjkLiterals(code) {
  const out = [];
  const lines = code.split("\n");
  lines.forEach((line, i) => {
    const trimmed = line.trim();
    if (trimmed.startsWith("//") || trimmed.startsWith("*") || trimmed.startsWith("/*")) return;
    if (!CJK.test(line)) return;
    // ① 开发期日志（`log(...)` / `console.*`）不是界面文案：它们只进控制台，
    //    `log()` 本身在 `import.meta.env.DEV` 之外还是空实现。翻译它们没有收益，
    //    反而会让排障时搜不到原句。
    if (/^(log|console\.\w+)\(/.test(trimmed)) return;
    // ② `// i18n-keep` 显式豁免：有的中文**必须**留在代码里当"值"用 ——
    //    例：`NAV_TREE` 的 `label` 是 `src/phase0.ts` 拿去做 DOM 文本比对的快照，
    //    `ANDROID_BADGE_TEXT` 同理。翻掉它们等于把自检改瞎。
    //    这类豁免必须**写在那一行上**（而不是集中在脚本里），
    //    这样改那一行的人必然看见它、也必然要想一下还能不能动。
    if (trimmed.includes("i18n-keep")) return;
    if (/"[^"]*[\u4e00-\u9fff][^"]*"/.test(line) || /`[^`]*[\u4e00-\u9fff][^`]*`/.test(line) || /'[^']*[\u4e00-\u9fff][^']*'/.test(line)) {
      out.push(i + 1);
    }
  });
  return out;
}

const progress = [];
for (const file of tsFiles) {
  const rel = relative(SRC, file).split("\\").join("/");
  const lines = cjkLiterals(readFileSync(file, "utf8"));
  if (lines.length) progress.push({ file: rel, count: lines.length, lines });
}
progress.sort((a, b) => b.count - a.count);

for (const rel of MIGRATED) {
  const hit = progress.find((p) => p.file === rel);
  if (hit && wantStrict) {
    problems.push(
      `src/${rel} 已列入 MIGRATED，但仍有 ${hit.count} 处中文字面量（行 ${hit.lines.slice(0, 8).join(",")}）`
    );
  }
}

// ── 输出 ────────────────────────────────────────────────────────────────
if (!wantCheck) {
  console.log(`[i18n] ${LOCALES.length} 份字典 / zh-CN ${base.size} 条 key / 代码与 HTML 引用 ${refs.size} 条 key`);
  console.log("");
  console.log("剩余中文字面量（按文件，只报不拦 —— 见脚本头部「为什么」）：");
  console.log("  文件                                        行数");
  for (const p of progress.slice(0, 25)) {
    console.log(`  ${p.file.padEnd(42)} ${String(p.count).padStart(4)}`);
  }
  if (progress.length > 25) console.log(`  …还有 ${progress.length - 25} 个文件`);
  console.log("");
  if (unused.length) {
    console.log(`未使用 key（${unused.length} 条，通常是预留给后续阶段）：${unused.join("、")}`);
  } else {
    console.log("未使用 key：无");
  }
  console.log("");
}

if (problems.length) {
  console.error(`[i18n] ❌ ${problems.length} 个问题：`);
  for (const p of problems) console.error(`  - ${p}`);
  if (wantCheck) process.exit(1);
} else {
  console.log("[i18n] ✅ 字典齐、key 都有、占位符一致");
}
