// 把 `docs/i18n/batch-*.json`（按 key 组织、每 key 带 8 语言列）拆成
// `i18n_apply.mjs` 吃的扁平格式（`{ key: 译文 }`）。
//
// 为什么要拆一步：`i18n_apply.mjs` 的输入格式是「一个语种一份、扁平」，
// 因为它是**逐语种**写盘的（写 en.ts、写 ja.ts……），一份文件里混 8 个语种
// 会让它得先知道往哪个字典里写。而人工/模型翻译时按 key 组织更自然
// （同一条文案的 8 个语种挨着看，才知道语序差异该怎么处理）。
// 两种组织方式各有各的用处，转换本身没有信息损失。
//
// 用法：node tools/i18n_split.mjs docs/i18n/batch-settings.json
// 产出：docs/i18n/batch/out-<locale>.json（只含**非空**译文，空的不写 ——
//       空值交给 apply 的"跳过"逻辑处理，别让它把已翻好的覆盖成空）。

import { readFileSync, writeFileSync, mkdirSync, existsSync } from "node:fs";
import { resolve, dirname, basename } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const LOCALES = ["en", "ja", "ko", "th", "de", "es", "fr"];

const arg = process.argv[2];
if (!arg) {
  console.error("用法: node tools/i18n_split.mjs <batch-*.json>");
  process.exit(2);
}

const file = resolve(ROOT, arg);
const data = JSON.parse(readFileSync(file, "utf8"));
const stem = basename(file).replace(/\.json$/, "");
const outDir = resolve(ROOT, "docs/i18n/batch");
mkdirSync(outDir, { recursive: true });

let total = 0;
for (const code of LOCALES) {
  const flat = {};
  for (const [key, row] of Object.entries(data)) {
    if (key === "_note") continue;
    const v = row?.[code];
    if (typeof v === "string" && v.trim() !== "") flat[key] = v;
  }
  const out = resolve(outDir, `out-${code}.json`);
  // ── 与已有文件**合并**，不是覆盖 ─────────────────────────────────────
  // 踩过的坑：原来这里是直接 writeFileSync(flat)，于是每跑一个新批次，
  // 前面几个语种已经翻译好的文件就被清成 {} —— out-en / out-ja 各被清一次，
  // 白等了两轮翻译。批次之间是**增量**关系，合并才对。
  // 同一 key 以新批次为准（当作勘误），其余保留。
  let merged = flat;
  if (existsSync(out)) {
    try {
      const prev = JSON.parse(readFileSync(out, "utf8"));
      if (prev && typeof prev === "object") merged = { ...prev, ...flat };
    } catch {
      // 旧文件坏了就当没有，别让一个坏文件卡住整条流水线
    }
  }
  writeFileSync(out, JSON.stringify(merged, null, 2) + "\n", "utf8");
  total += Object.keys(flat).length;
  console.log(
    `  ${code.padEnd(3)} 本批 ${String(Object.keys(flat).length).padStart(3)} 条（累计 ${String(Object.keys(merged).length).padStart(3)}）→ ${out.replace(ROOT + "\\", "")}`,
  );
}
console.log(`[split] ${stem}: 合计 ${total} 条`);
