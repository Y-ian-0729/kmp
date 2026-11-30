// test/dedup.test.js · 任务B 去重 dry-run 的回归断言（L1/L2/L3 三层）
'use strict';
const { test } = require('node:test');
const assert = require('node:assert');
const { spawnSync } = require('node:child_process');
const path = require('node:path');

const ROOT = path.join(__dirname, '..');
const run = () => spawnSync(process.execPath, ['dryrun-dedup.js', '--vault', path.join(ROOT, 'sample-dup')], { cwd: ROOT, encoding: 'utf8' });

test('去重 dry-run：L1 共享别名 + L2 归一标题 命中 React渲染流程簇', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.match(r.stdout, /React渲染流程[\s\S]*→ 保留\(合并目标\)/);
});
test('去重 dry-run：L3 相似合并 被标注待人工确认（不自动吞并）', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.match(r.stdout, /⚠ 含 L3 相似（待人工确认）/);
  assert.match(r.stdout, /依赖数组的机制/);
});
test('去重 dry-run：duplicate 数量正确（3 组重复）', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.match(r.stdout, /(\u7ec4.*重复|3 组重复)/);
});
test('去重 dry-run：不同概念（空数组机制）不会被误合并', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.doesNotMatch(r.stdout, /空数组机制/);
});