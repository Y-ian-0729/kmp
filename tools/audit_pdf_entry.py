#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""学习区 PDF 前端「单一入口」审计（批 J2 加的，源自一次真实缺陷）。

── 为什么要有这个脚本 ────────────────────────────────────────────────────
批 J2 实测抓到的缺陷：任务（`openJobDoc`，批 J2 时叫 `openOcrDoc`）自己调 `pdfjsLib.getDocument`，
而 pdf.js 的 `GlobalWorkerOptions.workerSrc` 只在 `resolvePdfWorker()` 里设置，
且它此前唯一的调用点在 `renderPdf()` 内部（= 暗含"必须先渲染过一份 PDF"）。
症状是**从列表页直接点「制作」必崩**：

    Error: No "GlobalWorkerOptions.workerSrc" specified.

这类缺陷的特征：**编译、lint、类型检查、单元测试全部看不见**，
只有"走那条没人走过的入口"才会炸。修法是把初始化收敛到唯一入口；
本脚本守的就是"不许再出现第二条绕过入口的路径"。

── 判据（两条，都是源码级不变量）─────────────────────────────────────────
  P1  `pdfjsLib.getDocument(` 只允许出现在 `openPdfTask` 里
  P2  `GlobalWorkerOptions.workerSrc` 只允许在 `resolvePdfWorker` 里被赋值

退出码：0 = 通过；1 = 违规（打印违规文件:行号）。
"""
import io
import os
import re
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'src')

ALLOW_GETDOC = 'openPdfTask'
ALLOW_WORKERSRC = 'resolvePdfWorker'

RULES = [
    (r'pdfjsLib\.getDocument\s*\(', ALLOW_GETDOC, 'P1 裸调 getDocument（只许走 openPdfTask）'),
    (r'GlobalWorkerOptions\.workerSrc\s*=', ALLOW_WORKERSRC, 'P2 直接写 workerSrc（只许在 resolvePdfWorker 里）'),
]


def enclosing_fn(lines, idx):
    """从 idx 往上找最近的函数声明名（够用的近似：只看 `function name(` / `export function name(`）。"""
    for j in range(idx, -1, -1):
        m = re.search(r'^\s*(?:export\s+)?(?:async\s+)?function\s+([A-Za-z0-9_]+)\s*\(', lines[j])
        if m:
            return m.group(1)
    return ''


def main():
    bad = []
    scanned = 0
    for dirpath, _dirnames, filenames in os.walk(ROOT):
        for fn in filenames:
            if not fn.endswith(('.ts', '.tsx')):
                continue
            p = os.path.join(dirpath, fn)
            text = io.open(p, 'r', encoding='utf-8', errors='replace').read()
            lines = text.replace('\r\n', '\n').split('\n')
            scanned += 1
            for pattern, allow, why in RULES:
                for i, line in enumerate(lines):
                    if re.search(pattern, line):
                        owner = enclosing_fn(lines, i)
                        if owner != allow:
                            rel = os.path.relpath(p, os.path.dirname(ROOT))
                            bad.append((rel, i + 1, why, owner or '<顶层>'))

    print('扫描 %d 个 ts 文件' % scanned)
    if bad:
        print('\n发现 %d 处单一入口被绕过：' % len(bad))
        for rel, ln, why, owner in bad:
            print('  %s:%d  [%s]  所在函数=%s' % (rel, ln, why, owner))
        print('\n修法：把它改成走唯一入口（见 tools/audit_pdf_entry.py 文件头）。')
        return 1
    print('P1/P2 通过：pdf.js 的开文档与 worker 初始化都只有一个入口。')
    return 0


if __name__ == '__main__':
    sys.exit(main())
