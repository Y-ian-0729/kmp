// test/writeback.test.js · 任务A 回写 dry-run 的回归断言
'use strict';
const { test } = require('node:test');
const assert = require('node:assert');
const { spawnSync } = require('node:child_process');
const path = require('node:path');

const ROOT = path.join(__dirname, '..');
const run = () => spawnSync(process.execPath, ['dryrun-writeback.js'], { cwd: ROOT, encoding: 'utf8' });

test('回写 dry-run：依赖数组 近期通过2次 → 升级已懂', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.match(r.stdout, /依赖数组[\s\S]*→ 已懂/);
});
test('回写 dry-run：useMemo 近期连败3次 → 标薄弱', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.match(r.stdout, /useMemo[\s\S]*→ 薄弱/);
});
test('回写 dry-run：React渲染流程 90天未碰 → 遗忘降级为了解中', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.match(r.stdout, /React渲染流程[\s\S]*→ 了解中/);
});
test('回写 dry-run：默认不会写盘（dry-run 声明存在）', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  assert.match(r.stdout, /dry-run，未写任何文件/);
});
test('回写 dry-run：四张样例卡都被遍历到', () => {
  const r = run();
  assert.strictEqual(r.status, 0, r.stderr);
  for (const t of ['依赖数组', 'useMemo', 'React渲染流程', '空数组机制']) {
    assert.match(r.stdout, new RegExp(t));
  }
});