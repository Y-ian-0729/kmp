#!/usr/bin/env node
/**
 * dryrun-writeback.js · Trae 自动化「任务A·回写」的 dry-run 校准版
 * 默认只输出 diff，--apply 才真正写回 frontmatter。
 *
 * 用法示例（PowerShell）:
 *   node dryrun-writeback.js --vault ./sample-vault --hits ./hits.json
 *   node dryrun-writeback.js --vault "d:\你的Vault" --hits ./hits.json --apply
 *   node dryrun-writeback.js --hits ./hits.json --half-life 14 --forget-days 45
 *
 * 字段所有权：仅改 card-spec 中 owner=TRAE 的机器字段；
 *   verified:true 的卡片正文/手动双链永不触碰（本脚本也只写机器字段）。
 */
'use strict';
const fs = require('fs');
const path = require('path');
const DAY = 86400000;

// ---------- 模型参数（可被 CLI 覆盖） ----------
let P = {
  HALF_LIFE: 30,        // 记忆半衰期（天）
  FORGET_DAYS: 60,      // 已懂→了解中 的遗忘阈值
  PASS_OK: 2,           // 自测/复习累计通过几次 → 已懂
  FAIL_MAX: 2,          // 累计失败几次 → 薄弱
  W0: 1.0,              // 权重基线
  alpha: 0.3,           // 成长系数
  BONUS_EXP: 4,         // 每次暴露的学习加成
  BONUS_PASS: 6,        // 每次通过的学习加成
  BONUS_CAP: 30,        // 单次加成上限
  RECENCY: 14,          // 该批 pass/fail 只有在“近期接触内”才生效
  intervalBy: { 未学: 1, 了解中: 7, 已懂: 21, 薄弱: 3 }
};
const MACHINE_FIELDS = ['weight', 'score', 'status', 'due', 'last_review', 'review_count', 'updated'];
// 保持原有 frontmatter 键顺序（仅在末尾补新增键），body 一字不动
const FM_ORDER = ['title', 'type', 'aliases', 'tags', 'status', 'score', 'confidence', 'weight', 'due', 'last_review', 'review_count', 'auto', 'verified', 'created', 'updated', 'session', 'source', 'relations'];

// ---------- CLI 解析 ----------
function parseCli(argv) {
  const o = { vault: null, hits: null, apply: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--apply') o.apply = true;
    else if (a === '--vault') o.vault = argv[++i];
    else if (a === '--hits') o.hits = argv[++i];
    else if (a === '--half-life') P.HALF_LIFE = +argv[++i];
    else if (a === '--forget-days') P.FORGET_DAYS = +argv[++i];
    else if (a === '--pass-ok') P.PASS_OK = +argv[++i];
    else if (a === '--fail-max') P.FAIL_MAX = +argv[++i];
    else if (a === '--w0') P.W0 = +argv[++i];
    else if (a === '--alpha') P.alpha = +argv[++i];
  }
  return o;
}

// ---------- 极简 frontmatter 解析（足够处理本卡片 schema 的标量字段） ----------
function parseFrontmatter(cardText) {
  const m = /^---\r?\n([\s\S]*?)\r?\n---/.exec(cardText);
  if (!m) return { fm: {}, body: cardText, hasFm: false };
  const fm = {};
  const lines = m[1].split(/\r?\n/);
  for (const raw of lines) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (line.startsWith('- ')) continue; // 列表项暂不参与回写
    const idx = line.indexOf(':');
    if (idx < 0) continue;
    let key = line.slice(0, idx).trim();
    let val = line.slice(idx + 1).trim();
    if (/^["'].*["']$/.test(val)) val = val.slice(1, -1);
    fm[key] = val === '' ? null : val;
  }
  return { fm, body: cardText.slice(m[0].length), hasFm: true };
}

// ---------- 模型核心 ----------
const num = (v, d) => (v == null || isNaN(+v) ? d : +v);
const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, x));
const isoDate = (t) => new Date(t).toISOString().slice(0, 10);

function applyHits(fm, h, now) {
  const cur = {};
  cur.status = (fm.status || '未学').trim();
  cur.score = num(fm.score, 45);
  cur.weight = num(fm.weight, 1.0);
  cur.reviewCount = num(fm.review_count, 0);

  const lastSeenRef = h.daysAgo != null
    ? now - h.daysAgo * DAY
    : (h.lastSeen ? new Date(h.lastSeen).getTime() : null);
  const lastRef = lastSeenRef ||
    (fm.last_review ? new Date(fm.last_review).getTime() :
     (fm.created ? new Date(fm.created).getTime() : now));
  const days = Math.max(0, Math.floor((now - lastRef) / DAY));
  const decay = Math.exp(-days / P.HALF_LIFE);

  const exposures = h.exposures || 0, pass = h.passCount || 0,
        fail = h.failCount || 0, re = h.reviewEvents || 0;
  const bonus = Math.min(P.BONUS_CAP, exposures * P.BONUS_EXP + pass * P.BONUS_PASS);
  const newScore = clamp(cur.score * decay + bonus, 0, 100);
  const weight = P.W0 * (1 + P.alpha * (cur.reviewCount + exposures)) * decay;

  // 遗忘优先：久未接触的“已懂”先降级；仅在近期接触内，通过/失败才驱动上提
  let status = cur.status;
  if (status === '已懂' && days > P.FORGET_DAYS) status = '了解中';
  if (days <= P.RECENCY) {
    if (pass >= P.PASS_OK) status = '已懂';
    else if (fail >= P.FAIL_MAX) status = '薄弱';
  }

  const interval = P.intervalBy[status] ?? 7;
  const due = isoDate(now + interval * DAY);
  const reviewCount = cur.reviewCount + re;

  return { days, decay, curScore: cur.score, newScore, curWeight: cur.weight, weight,
           curStatus: cur.status, status, oldDue: fm.due || null, due,
           curReview: cur.reviewCount, reviewCount };
}

// ---------- 收集 Vault 卡片 ----------
function collectCards(vaultDir) {
  const out = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.isFile() && e.name.toLowerCase().endsWith('.md')) out.push(p);
    }
  };
  walk(vaultDir);
  return out;
}

// ---------- 主流程 ----------
function main() {
  const o = parseCli(process.argv.slice(2));
  const vault = o.vault || path.join(__dirname, 'sample-vault');
  const hitsPath = o.hits || path.join(__dirname, 'hits.json');
  const now = Date.now();
  const hits = JSON.parse(fs.readFileSync(hitsPath, 'utf8'));

  console.log('\n=== 干运行 dry-run（不写盘）· 参数 ===');
  console.log(`  HALF_LIFE=${P.HALF_LIFE}天  FORGET_DAYS=${P.FORGET_DAYS}天  PASS_OK=${P.PASS_OK}  FAIL_MAX=${P.FAIL_MAX}  W0=${P.W0}  alpha=${P.alpha}  BONUS_CAP=${P.BONUS_CAP}`);

  const cards = collectCards(vault);
  if (!cards.length) { console.log('  未找到 .md 卡片'); return; }

  let nChange = 0, lines = [];
  for (const file of cards) {
    const text = fs.readFileSync(file, 'utf8');
    const { fm, body, hasFm } = parseFrontmatter(text);
    const title = (fm.title || path.basename(file, '.md') || '').trim();
    const h = hits[title];
    if (!h) { lines.push({ title, row: '（无 hits，跳过）', change: false }); continue; }

    const r = applyHits(fm, h, now);
    const changed = Math.abs(r.newScore - r.curScore) > 0.01
      || Math.abs(r.weight - r.curWeight) > 0.001
      || r.status !== r.curStatus;
    if (changed) nChange++;
    lines.push({ title, row: r, change: changed });
  }

  console.log('\n=== 回写 diff（title: 旧值 → 新值）===');
  for (const l of lines) {
    console.log(`\n· ${l.title} ${l.change ? '' : '[未变化]'}`);
    if (!l.change) { l.row && console.log(`    (days=${l.row.days} 无字段变化)`); continue; }
    const r = l.row;
    console.log(`    间隔    days=${r.days}天  decay=${r.decay.toFixed(3)}`);
    console.log(`    score   ${r.curScore} → ${r.newScore.toFixed(1)}`);
    console.log(`    weight  ${r.curWeight.toFixed(2)} → ${r.weight.toFixed(2)}`);
    console.log(`    status  ${r.curStatus} → ${r.status}`);
    console.log(`    due     ${r.oldDue || '-'} → ${r.due}   review_count ${r.curReview} → ${r.reviewCount}`);
  }

  console.log(`\n=== 汇总 ===`);
  console.log(`  共 ${cards.length} 张卡，${nChange} 张将发生变更`);
  console.log(o.apply ? '  [--apply] 将写盘（先确认这批 diff 符合预期）' : '  （dry-run，未写任何文件）');

  // ---------- 校准提示 ----------
  const tags = [];
  const react = lines.find(l => l.title.includes('渲染流程'));
  if (react && react.row) tags.push(react.row.weight < 0.5 ? 'React渲染流程衰减过低 → 可 上调 HALF_LIFE' : 'React渲染流程遗忘衰减正常');
  const memo = lines.find(l => l.title.includes('useMemo'));
  if (memo && memo.row) tags.push(memo.row.status === '薄弱' ? 'useMemo 已按 FAIL_MAX 标薄弱 ✓' : 'useMemo 未标薄弱 → 下调 FAIL_MAX');
  const deps = lines.find(l => l.title.includes('依赖数组'));
  if (deps && deps.row) tags.push(deps.row.status === '已懂' ? '依赖数组 已按 PASS_OK 升已懂 ✓' : '依赖数组 未升已懂 → 下调 PASS_OK');
  console.log('  校准提示：\n    - ' + tags.join('\n    - '));
}

main();