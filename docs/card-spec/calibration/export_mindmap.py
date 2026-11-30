#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""export_mindmap.py · 思维导图投影（外包决策的常备自研件）
把「下钻树 / 图谱投影」JSON → Mermaid flowchart，可在任意 Markdown 预览里看。
对应第 13 章投影规则："下钻树=导图骨架 + 挂靠前置/延伸 + 掌握度色标 + 薄弱虚线圈"。

输入 JSON schema:
{
  "root": "<子图根节点 label>",
  "nodes": [{ "id": "<safe-id>", "label": "<显示名>", "mastery": "已懂|了解中|未学|薄弱", "weak": false }],
  "edges": [{ "from": "<id>", "to": "<id>", "rel": "前置|延伸|相似|依赖|实例|因果" }]
}
用法:
  python export_mindmap.py                          # 用默认 sample-projection.json
  python export_mindmap.py --in my.json --out map.mmd --direction LR
"""
import argparse, json, re, sys, os

MASTERY_CLASS = {
    '已懂': 'known',
    '了解中': 'learning',
    '薄弱': 'weak',
    '未学': 'todo',
    '未知': 'todo',
}
ALLOWED_REL = {'前置': '前置', '延伸': '延伸', '相似': '相似', '依赖': '依赖', '实例': '实例', '因果': '因果'}

def safe_id(label, used):
    """生成 Mermaid 安全 id（字母/数字/下划线）；冲突则加序号。"""
    base = re.sub(r'\W+', '_', label.strip()) or 'n'
    base = re.sub(r'^(\d)', r'n\1', base)
    sid, i = base, 1
    while sid in used:
        sid = f'{base}_{i}'; i += 1
    used.add(sid)
    return sid

def build(data, direction):
    used = set()
    lines = [f'flowchart {direction}']
    classdefs = {
        'known':  'fill:#e8f1ff,stroke:#3b7cff,color:#1c2b4d',
        'learning':'fill:#fff4d6,stroke:#ffa63d,color:#5c4300',
        'weak':   'fill:#ffe9e9,stroke:#ff5b5b,color:#6b1a1a',
        'todo':   'fill:#f2f2f5,stroke:#9aa0ac,color:#4a4f58',
    }
    # 节点（含挂靠知识用虚线框：weak=True）
    lines.append('  %% 节点')
    node_stat = {}
    for n in data.get('nodes', []):
        cls = MASTERY_CLASS.get(n.get('mastery', '未知'), 'todo')
        lbl = n.get('label', n.get('id', '?'))
        sid = safe_id(n['_key'], used)
        node_stat[sid] = {'label': lbl, 'cls': cls, 'weak': n.get('weak', False)}
        shape = '"' + lbl + '"'
        lines.append(f'  {sid}[{shape}]:::{cls}')
        if n.get('weak'):
            lines[-1] = f'  {sid}([ "{lbl}" ]):::{cls}'
    had_edge = False
    for e in data.get('edges', []):
        frm, to = e.get('from'), e.get('to')
        # edges 里的 id 是输入侧 id，需映射回生成的 safe-id
        if frm not in node_stat or to not in node_stat:
            continue
        rel = ALLOWED_REL.get(e.get('rel'), '')
        arrow = f' -- "{rel}" --> ' if rel else ' --> '
        lines.append(f'  {frm}{arrow}{to}')
        had_edge = True
    if not had_edge:
        lines.append('  %%（无关系边，仅展示节点）')
    # 图例与 class 定义
    lines.append('  subgraph legend[掌握度]')
    lines.append('    lk["● 已懂"]:::known')
    lines.append('    ll["● 了解中"]:::learning')
    lines.append('    lw["● 薄弱·建议补"]:::weak')
    lines.append('    lt["○ 未学"]:::todo')
    lines.append('  end')
    for k, v in classdefs.items():
        lines.append(f'  classDef {k} {v}')
    return '\n'.join(lines)

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--in', dest='src', default=os.path.join(os.path.dirname(__file__), 'sample-projection.json'))
    p.add_argument('--out', dest='out', default=None)
    p.add_argument('--direction', default='TD', choices=['TD', 'LR'])
    a = p.parse_args()
    with open(a.src, 'r', encoding='utf-8') as f:
        data = json.load(f)
    data.setdefault('nodes', [])
    # 输入 id 优先作为 Mermaid id（保证 edges 引用一致），label 专用于显示
    for i, n in enumerate(data['nodes']):
        default_key = n.get('id') or n.get('label', f'node{i}')
        n['_key'] = default_key
    mmd = build(data, a.direction)
    # 根节点标注为子图标题
    root = data.get('root')
    head = f'%% 思维导图投影 · 根：「{root}」' if root else '%% 思维导图投影'
    mmd = head + '\n' + mmd
    print(mmd)
    if a.out:
        with open(a.out, 'w', encoding='utf-8') as f:
            f.write(mmd + '\n')
        print(f'[{os.path.basename(a.out)}] 已写入', file=sys.stderr)
    sys.exit(0)

if __name__ == '__main__':
    main()