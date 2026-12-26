// 仅处理几何数据。Worker 与主线程回退路径共用同一套计算和遍历顺序。
export type Point = { x: number; y: number };

export interface EdgeLayout {
  nodes: (Point & { r: number })[];
  edges: [number, number][];
  width: number;
  height: number;
  jig: number;
}

// 避让与最终适配必须使用同一比例，不能读用户当前的手动缩放值。
export function fittedView(nodes: Point[], width: number, height: number) {
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  for (const n of nodes) {
    if (n.x < minX) minX = n.x;
    if (n.x > maxX) maxX = n.x;
    if (n.y < minY) minY = n.y;
    if (n.y > maxY) maxY = n.y;
  }
  const w = Math.max(1, maxX - minX);
  const h = Math.max(1, maxY - minY);
  const pad = Math.min(240, Math.max(40, Math.max(w, h) * 0.08));
  const scale = Math.max(0.08, Math.min(width / (w + pad * 2), height / (h + pad * 2), 2.1));
  return { scale, panX: -((minX + maxX) / 2) * scale, panY: -((minY + maxY) / 2) * scale };
}

export function project(p: Point, a: Point, b: Point) {
  const x = b.x - a.x;
  const y = b.y - a.y;
  const along = ((p.x - a.x) * x + (p.y - a.y) * y) / (x * x + y * y || 1e-6);
  const k = Math.max(0, Math.min(1, along));
  const dx = p.x - (a.x + x * k);
  const dy = p.y - (a.y + y * k);
  return { dx, dy, distance: Math.sqrt(dx * dx + dy * dy) };
}

// 力导向按世界距离分开圆，线段避让按屏幕像素分开圆。两者都必须按原顺序更新位置。
export function collide(nodes: EdgeLayout["nodes"], gap: number, jiggle: () => number, scale = 1, weight = 1) {
  const invSqrt = 1 / Math.sqrt(scale);
  let moved = false;
  const pair = (a: typeof nodes[number], b: typeof nodes[number]) => {
    const need = scale === 1 ? a.r + b.r + gap : ((a.r + b.r) * invSqrt + gap) / scale;
    let dx = b.x - a.x, dy = b.y - a.y;
    let d2 = dx * dx + dy * dy;
    if (d2 <= 0) {
      dx = jiggle();
      dy = jiggle();
      d2 = dx * dx + dy * dy;
    }
    if (d2 >= need * need) return false;
    const d = Math.sqrt(d2);
    const half = ((need - d) / d) * 0.5 * weight;
    a.x -= dx * half;
    a.y -= dy * half;
    b.x += dx * half;
    b.y += dy * half;
    moved = true;
    return true;
  };

  // 小图直接枚举更快。大图用横纵网格筛掉不可能相撞的点对。
  if (nodes.length < 512) {
    for (let i = 0; i < nodes.length; i++) {
      for (let j = i + 1; j < nodes.length; j++) pair(nodes[i], nodes[j]);
    }
    return moved;
  }
  const radius = nodes.reduce((max, n) => Math.max(max, n.r), 0);
  const span = (2 * radius * invSqrt + gap) / scale + 1;
  const cell = (v: number) => Math.floor(v / span);
  const columns = new Map<number, Int32Array>();
  const rows = new Map<number, Int32Array>();
  // 每个点在本格及相邻两格各占一位，按下标顺序提取候选，不受入格次序影响。
  const toggle = (axis: Map<number, Int32Array>, pos: number, j: number) => {
    for (let c = pos - 1; c <= pos + 1; c++) {
      let bits = axis.get(c);
      if (!bits) axis.set(c, bits = new Int32Array(Math.ceil(nodes.length / 32)));
      bits[j >>> 5] ^= 1 << (j & 31);
    }
  };
  for (let j = 0; j < nodes.length; j++) {
    toggle(columns, cell(nodes[j].x), j);
    toggle(rows, cell(nodes[j].y), j);
  }
  for (let i = 0; i < nodes.length; i++) {
    const a = nodes[i];
    let col = columns.get(cell(a.x)), row = rows.get(cell(a.y));
    let j = i + 1;
    while (col && row && j < nodes.length) {
      const word = j >>> 5;
      const mask = col[word] & row[word] & (-1 << (j & 31));
      if (!mask) {
        j = (word + 1) * 32;
        continue;
      }
      j = word * 32 + 31 - Math.clz32(mask & -mask);
      const b = nodes[j];
      const x = b.x, y = b.y;
      if (pair(a, b)) {
        // 后面只查询下标更大的点。更新 b 的登记，a 移动后重新查询邻格。
        if (cell(x) !== cell(b.x)) {
          toggle(columns, cell(x), j);
          toggle(columns, cell(b.x), j);
        }
        if (cell(y) !== cell(b.y)) {
          toggle(rows, cell(y), j);
          toggle(rows, cell(b.y), j);
        }
        col = columns.get(cell(a.x));
        row = rows.get(cell(a.y));
      }
      j++;
    }
  }
  return moved;
}

// 直接在独立快照上算到终态。只在力导向结束后调用，此时没有被拖动的节点。
export function separate({ nodes, edges, width, height, jig }: EdgeLayout) {
  const visible = edges.map(([s, t]) => ({ a: nodes[s], b: nodes[t] }));
  const jiggle = () => {
    jig = (jig * 16807) % 2147483647;
    return (jig / 2147483647 - 0.5) * 1e-6;
  };
  // 撑大包围盒会改变适配比例，每一轮重新计算屏幕像素对应的世界距离。
  for (let outer = 0; outer < 4; outer++) {
    for (const pad of [8, 10, 12, 14, 16]) {
      const { scale } = fittedView(nodes, width, height);
      const invSqrt = 1 / Math.sqrt(scale);
      let weight = 0.9;
      let movedOffEdge = false;
      for (let round = 0; round < 40; round++) {
        let moved = false;
        for (const p of nodes) {
          const need = (p.r * invSqrt + pad) / scale;
          for (const { a, b } of visible) {
            if (a === p || b === p) continue;
            // 包围盒外的点不必投影。p 在循环内移动，不能沿用上一次的边界。
            if ((a.x < p.x - need && b.x < p.x - need) || (a.x > p.x + need && b.x > p.x + need) ||
                (a.y < p.y - need && b.y < p.y - need) || (a.y > p.y + need && b.y > p.y + need)) continue;
            const { dx, dy, distance: d } = project(p, a, b);
            if (d >= need) continue;
            const push = (need - d) * weight;
            p.x += (d >= 1e-6 ? dx / d : 0) * push;
            p.y += (d >= 1e-6 ? dy / d : 1) * push;
            movedOffEdge = moved = true;
          }
        }
        // 线段避让会带来新的节点碰撞，保持 8px 间隔。
        if (!collide(nodes, 8, jiggle, scale, weight) && !moved) break;
        weight = Math.max(0.05, weight * 0.88);
      }
      if (!movedOffEdge) break;
    }
    const { scale } = fittedView(nodes, width, height);
    const invSqrt = 1 / Math.sqrt(scale);
    const crossing = nodes.some(p => visible.some(({ a, b }) =>
      p !== a && p !== b && project(p, a, b).distance * scale < p.r * invSqrt));
    if (!crossing) break;
  }
  return { nodes, jig };
}
