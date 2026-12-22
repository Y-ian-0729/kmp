#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""学习区「打开路径」审计（P2 加的，源自一次**度量**而非一次缺陷）。

── 为什么要有这个脚本 ────────────────────────────────────────────────────
P2 开工前实测（`runs/measure-open-cost.mjs`，真书 699 页 / 71.5 MiB）：

    读文件 28.9 ms · getDocument 93.9 ms · getPage×699 103 ms · getTextContent×699 307 ms
    非光栅化合计 ≈0.53 s ；逐页渲染 ≈70 s

⇒ 「打开就等 70 秒」的**全部**成本在光栅化，不在读字节。
于是 P2 把光栅化挪到"滚到才画"，并把"读字节"降级成**只有真要兜底渲染时才发生**。

这一层新代码的失效方式**全部是静默的**（三条都是本批实际考虑过、且都能悄悄写反的）：
  · `studyDocBytes` 若回到打开路径上无条件调用 ⇒ 秒开消失，但**没有任何报错**，
    只表现为"还是慢"（而这正是本项目最容易被误判成"没修"的形态）；
  · `LazyPages.paintImage` 若忘了 `await` ⇒ 调用方在解码完成前量页面几何，
    量到 0×0 ⇒ **热区全部落在原点**，而画面上看着完全正常；
  · 页 canvas 若在 `paintCanvasInto` 之外再建一份 ⇒ 两条渲染路径的
    `--total-scale-factor` / dpr 换算开始分叉，症状只是"懒加载的页看着有点歪"。

── 判据（三条，都是源码级不变量）─────────────────────────────────────────
  P1  `Reader.ts` 里 `studyDocBytes(` 只允许出现在 `ensurePdfDoc` / `renderEager` 里
  P2  `lazy.ts` 里 `this.paintImage(` 必须带 `await`
  P3  `pdf.ts` 里页 canvas 的类名赋值只允许出现在 `paintCanvasInto` 内
  P4  `renderEager(` 的调用点必须在 `openLazyPdf(` 的调用点**之后**
      （顺序反了 = 先读字节再判断能不能懒 ⇒ P1 的收益全部作废，而代码看着仍然"对"）

退出码：0 = 通过；1 = 违规（打印文件:行号）。
"""
import io
import os
import re
import sys

SRC = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'src')


def load(rel):
    p = os.path.join(SRC, *rel.split('/'))
    text = io.open(p, 'r', encoding='utf-8', errors='replace').read()
    return text.replace('\r\n', '\n').split('\n')


def decl_line(lines, name):
    """找 `name(` 的**声明行**（排除注释行与调用行）。找不到就抛 —— 断言前置。

    为什么用「行首 + 修饰符」而不是「往上找最近的 function」：后者对 **class 方法**
    完全失效（本仓库里 `Reader.ts` 的方法既没有 `function` 关键字，
    缩进层级也不固定）。判据错了会变成"永远返回空 owner" ⇒ 永远报违规或永远不报。
    """
    pat = re.compile(
        r'^\s*(?:export\s+)?(?:private\s+|public\s+|protected\s+)?(?:static\s+)?'
        r'(?:async\s+)?(?:function\s+)?' + name + r'\s*\('
    )
    for i, ln in enumerate(lines):
        st = ln.strip()
        if st.startswith('//') or st.startswith('*') or st.startswith('/*'):
            continue
        if pat.search(ln):
            return i
    raise AssertionError('找不到声明：%s' % name)


def body_span(lines, name):
    """方法体的行区间 [start, end]（用花括号配平 —— 比"往上找最近的函数"靠谱，
    因为它同样适用于 class 方法）。"""
    start = decl_line(lines, name)
    depth = 0
    opened = False
    for j in range(start, len(lines)):
        for ch in lines[j]:
            if ch == '{':
                depth += 1
                opened = True
            elif ch == '}':
                depth -= 1
        if opened and depth == 0:
            return start, j
    raise AssertionError('%s 的花括号没配平' % name)


def check_inside(rel, needle, owners, why):
    """`needle` 只许出现在 `owners` 里任意一个方法体内。

    ⚠ 允许集合必须**可枚举**。第一版把 owner 写死成单个方法，结果当场把
      `renderEager`（既有路径，本来就要读字节）报成违规 —— 判据有效，但过严。
      修法不是放宽成"任意位置"，而是**把既有路径也抽成一个具名方法**，
      让"哪些地方可以读字节"变成一张两行的、能一眼看完的清单。
    """
    if isinstance(owners, str):
        owners = [owners]
    lines = load(rel)
    spans = [body_span(lines, o) for o in owners]
    bad = []
    hits = 0
    for i, ln in enumerate(lines):
        st = ln.strip()
        if st.startswith('//') or st.startswith('*') or st.startswith('/*'):
            continue
        if needle in ln:
            hits += 1
            if not any(a <= i <= b for a, b in spans):
                bad.append((i + 1, ln.strip()))
    assert hits > 0, '%s 里一次都没出现 %r —— 判据已失效（改代码时请同步本脚本）' % (rel, needle)
    return hits, bad, why


def main():
    bad = []

    # P1 · 读文档字节只许在懒兜底里
    hits, offenders, why = check_inside(
        'app/pages/Reader.ts', 'studyDocBytes(', ['ensurePdfDoc', 'renderEager'],
        'P1 打开路径上读了文档字节（只许在 ensurePdfDoc / renderEager 里）')
    print('P1 Reader.ts: studyDocBytes 调用点 %d 处，全部在 ensurePdfDoc / renderEager 内 = %s'
          % (hits, '否' if offenders else '是'))
    for ln, txt in offenders:
        bad.append(('src/app/pages/Reader.ts', ln, why, txt))

    # P2 · 位图必须 await 解码
    lines = load('app/study/render/lazy.ts')
    n = 0
    for i, ln in enumerate(lines):
        if 'this.paintImage(' not in ln:
            continue
        n += 1
        if 'await' not in ln:
            bad.append(('src/app/study/render/lazy.ts', i + 1,
                        'P2 paintImage 没有 await（会在解码完成前量几何 ⇒ 热区全落原点）', ln.strip()))
    assert n > 0, 'lazy.ts 里找不到 this.paintImage( —— 判据已失效'
    print('P2 lazy.ts: paintImage 调用点 %d 处，带 await = 全部' % n)

    # P3 · 页 canvas 只许有一个建法
    hits, offenders, why = check_inside(
        'app/study/render/pdf.ts', 'study-doc__canvas', 'paintCanvasInto',
        'P3 页 canvas 在 paintCanvasInto 之外被创建/赋值')
    print('P3 pdf.ts: 页 canvas 类名赋值 %d 处，全部在 paintCanvasInto 内 = %s'
          % (hits, '否' if offenders else '是'))
    for ln, txt in offenders:
        bad.append(('src/app/study/render/pdf.ts', ln, why, txt))

    # P4 · 判断必须在读字节之前
    lines = load('app/pages/Reader.ts')
    call_lazy = [i for i, ln in enumerate(lines) if 'await this.openLazyPdf(' in ln.split('//', 1)[0]]
    call_eager = [i for i, ln in enumerate(lines) if 'await this.renderEager(' in ln.split('//', 1)[0]]
    assert len(call_lazy) == 1, 'openLazyPdf 调用点 %d 处（须 1）' % len(call_lazy)
    assert len(call_eager) == 1, 'renderEager 调用点 %d 处（须 1）' % len(call_eager)
    ok4 = call_lazy[0] < call_eager[0]
    print('P4 Reader.ts: 先判懒路径、再回落后备 = %s（第 %d 行 < 第 %d 行）'
          % ('是' if ok4 else '否', call_lazy[0] + 1, call_eager[0] + 1))
    if not ok4:
        bad.append(('src/app/pages/Reader.ts', call_eager[0] + 1,
                    'P4 先读了字节才判断能不能走懒路径（顺序反了）', lines[call_eager[0]].strip()))

    if bad:
        print('\n发现 %d 处不变量被破坏：' % len(bad))
        for rel, ln, why, txt in bad:
            print('  %s:%d  [%s]\n      %s' % (rel, ln, why, txt))
        print('\n修法：见 tools/audit_reader_open.py 文件头。')
        return 1
    print('\n[通过] 打开路径的四条不变量都在。')
    return 0


if __name__ == '__main__':
    sys.exit(main())
