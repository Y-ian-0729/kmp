#!/usr/bin/env node
/**
 * dryrun-dedup.js · Trae 自动化「任务B·去重归一」的 dry-run 版
 * 只出合并报告与建议，不写任何文件。--apply 刻意不实现（合并要改写全 Vault
 * 引用，风险高，先在 dry-run 层面验证判定正确性）。
 *
 * 用法（PowerShell）:
 *   node dryrun-dedup.js --vault ./sample-dup
 *   node dryrun-dedup.js --vault "d:\你的Vault" --l3-threshold 0.82
 *
 * 三层判定: L1 别名精确命中 · L2 normalize(title) 相同 · L3 相似度过阈值
 * 安全: L3 合并默认标记「待人工确认」。
 */
'use strict';
const fs = require('fs');
const path = require('path');

let L3_THRESHOLD = 0.8;      // 编辑距离相似度阈值（宁缺毋滥，取较高值）

// ---------- CLI ----------
function parseCli(argv) {
  const o = { vault: null };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--vault') o.vault = argv[++i];
    else if (a === '--l3-threshold') L3_THRESHOLD = +argv[++i];
  }
  return o;
}

// ---------- 工具 ----------
function normalize(s) {
  return (s || '').toLowerCase()
    .replace(/[\s\u00a0\u3000]+/g, '')
    .replace(/[`~!@#$%^&*()_+\-=[\]{};:'"\\|,.<>/?，。！？、；：""''（）【】《》★]/g, '');
}
function levenshtein(a, b) {
  const m = a.length, n = b.length;
  if (!m) return n; if (!n) return m;
  let prev = Array.from({ length: n + 1 }, (_, i) => i);
  for (let i = 1; i <= m; i++) {
    const cur = [i];
    for (let j = 1; j <= n; j++) {
      cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    }
    prev = cur;
  }
  return prev[n];
}
const sim = (a, b) => { const d = levenshtein(a, b); return 1 - d / Math.max(a.length, b.length, 1); };

function parseFrontmatter(text) {
  const m = /^---\r?\n([\s\S]*?)\r?\n---/.exec(text);
  if (!m) return { fm: {}, title: null };
  const fm = {};
  for (const raw of m[1].split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#') || line.startsWith('- ')) continue;
    const i = line.indexOf(':');
    if (i < 0) continue;
    let key = line.slice(0, i).trim(), val = line.slice(i + 1).trim();
    if (/^["'].*["']$/.test(val)) val = val.slice(1, -1);
    if (val.startsWith('[') && val.endsWith(']')) {
      const inner = val.slice(1, -1);
      fm[key] = inner ? inner.split(',').map(s => s.trim().replace(/^["']|["']$/g, '')).filter(Boolean) : [];
    } else { fm[key] = val; }
  }
  return { fm, title: (fm.title || '').trim() };
}

function collectCards(dir) {
  const out = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p); else if (e.isFile() && e.name.toLowerCase().endsWith('.md')) out.push(p);
    }
  };
  walk(dir); return out;
}
const num = (v, d) => v == null || isNaN(+v) ? d : +v;
function rank(c) { return (c.verified ? 1 : 0) * 1e9 + c.score * 1e3 + c.reviewCount; }

// ---------- 主流程 ----------
function main() {
  const o = parseCli(process.argv.slice(2));
  const vault = o.vault || path.join(__dirname, 'sample-dup');
  const files = collectCards(vault);
  if (!files.length) { console.log('未找到 .md 卡片'); return; }

  const cards = files.map(f => {
    const { fm, title } = parseFrontmatter(fs.readFileSync(f, 'utf8'));
    return {
      file: f, title: title || path.basename(f, '.md'), aliases: Array.isArray(fm.aliases) ? fm.aliases : [],
      verified: fm.verified === 'true', score: num(fm.score, 0), reviewCount: num(fm.review_count, 0), norm: normalize(title)
    };
  });

  // union-find
  const parent = cards.map((_, i) => i);
  const find = x => parent[x] === x ? x : (parent[x] = find(parent[x]));
  const union = (a, b) => { parent[find(a)] = find(b); };
  const edges = []; // {a, b, layer, detail}

  // L1 别名冲突
  const aliasOwner = new Map();
  cards.forEach((c, i) => c.aliases && c.aliases.forEach(al => {
    const k = al.trim();
    if (!k) return;
    if (aliasOwner.has(k)) { if (find(aliasOwner.get(k)) !== find(i)) { edges.push({ a: aliasOwner.get(k), b: i, layer: 'L1', detail: `共享别名「${k}」` }); union(aliasOwner.get(k), i); } }
    else aliasOwner.set(k, i);
  }));

  // L2 归一化标题冲突
  const normOwner = new Map();
  cards.forEach((c, i) => { if (!c.norm) return;
    if (normOwner.has(c.norm)) { if (find(normOwner.get(c.norm)) !== find(i)) { edges.push({ a: normOwner.get(c.norm), b: i, layer: 'L2', detail: `归一化标题相同` }); union(normOwner.get(c.norm), i); } }
    else normOwner.set(c.norm, i);
  });

  // L3 相似度（仅跨已有簇，避免 O(n²) 爆炸，限量比较）
  const groups = new Map();
  cards.forEach((_, i) => { const r = find(i); if (!groups.has(r)) groups.set(r, []); groups.get(r).push(i); });
  const reps = [...groups.values()].map(g => g[0]);
  const already = new Set(cards.map((_, i) => find(i)));
  cards.forEach((c, i) => {
    reps.forEach(ri => {
      if (ri === i || find(ri) === find(i)) return;
      const s = sim(c.title, cards[ri].title);
      if (s >= L3_THRESHOLD) { edges.push({ a: who(ri), b: i, layer: 'L3', detail: `标题相似度 ${s.toFixed(2)}` }); union(ri, i); already.add(find(ri)); already.add(find(i)); }
    });
  });

  // 汇总簇
  const clusters = new Map();
  cards.forEach((_, i) => { const r = find(i); if (!clusters.has(r)) clusters.set(r, []); clusters.get(r).push(i); });
  const dup = [...clusters.values()].filter(g => g.length > 1);

  console.log('\n=== 干运行 dry-run（只出报告 · 不写文件）===');
  console.log(`  L3_THRESHOLD=${L3_THRESHOLD} · 共 ${cards.length} 张卡 · ${edges.length} 条候选边`);
  console.log('\n=== 去重合并报告 ===');
  if (!dup.length) { console.log('  未发现重复，图谱健康 ✓'); return; }

  dup.forEach((g, idx) => {
    const members = g.map(i => cards[i]).sort((x, y) => rank(y) - rank(x));
    const target = members[0];
    const rel = g.map(i => cards[i]);
    const gEdges = edges.filter(e => (g.includes(e.a) && g.includes(e.b)));
    const hasL3 = gEdges.some(e => e.layer === 'L3');
    console.log(`\n[簇 ${idx + 1}] ${hasL3 ? '⚠ 含 L3 相似（待人工确认）' : ''}  ${members.length} 张`);
    for (const c of rel) {
      const tag = c.file === target.file ? ' → 保留(合并目标)' : ' → 并入目标';
      console.log(`   · ${c.title}  [verify=${c.verified ? '✓' : '—'} score=${c.score} rev=${c.reviewCount}]${tag}`);
      console.log(`      别名: ${c.aliases.length ? c.aliases.join(', ') : '（无）'}`);
    }
    console.log(`   判定依据:`);
    for (const e of gEdges) {
      const ea = cards[e.a].title, eb = cards[e.b].title;
      console.log(`     ${e.layer}  «${ea}» ↔ «${eb}»  — ${e.detail}`);
    }
    console.log(`   建议: 保留「${target.title}」，其余并入；合并策略见方案文档`);
  });

  // 判定版权衡提示
  const l3count = edges.filter(e => e.layer === 'L3').length;
  console.log(`\n=== 汇总 ===`);
  console.log(`  ${dup.length} 组重复 · 涉及 ${dup.reduce((a, g) => a + g.length, 0)} 张卡`);
  console.log(`  L1/L2 为强判定(可自动) · L3 共 ${l3count} 条需人工确认`);
  console.log('  （本脚本 dry-run 不写盘；--apply 暂未实现，合并已验证后另行实现）');
}

function who(i) { return i; }
main();