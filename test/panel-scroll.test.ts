// 会话浮窗滚动策略的单测（2026-12-04）。
//
// 为什么值得测：这套判断决定了「流式输出时界面会不会跟着动」，
// 而它全是纯算术 ⇒ 能在 jsdom 里逐分支钉死。真机目视只能看个大概，
// 阈值改错了肉眼很难发现（比如"多 3px 回弹"这种事看十次也看不出）。
//
// 对应需求（master 原话）：「该界面的流式输出**不要界面跟随移动**，
//   要最上方就是联网搜索的那条提示，然后下面是回答，方便用户查看，
//   且用户即使不滑到最下，下次回答也不能卡顿。」
// ⇒ 最后一条落在「一帧最多读一次布局」和「off 模式下绝不写 scrollTop」上。

import { describe, expect, it } from "vitest";
import {
  SCROLL_ANCHOR_GAP,
  decideScroll,
  type ScrollState,
} from "../src/panel-scroll";

/** 造一个状态，省得每处都写全字段。 */
function st(p: Partial<ScrollState> = {}): ScrollState {
  return { mode: "anchor", scrollTop: 0, max: 1000, anchorGap: 500, ...p };
}

describe("decideScroll / off 与无滚动余量的短路", () => {
  it("off 模式下什么都不做（连目标位置都不给）", () => {
    const d = decideScroll(st({ mode: "off", scrollTop: 300, anchorGap: -999 }));
    expect(d).toEqual({ nextMode: "off", target: null });
  });

  it("内容没撑出滚动条（max <= 0）时不碰位置，也不改模式", () => {
    for (const mode of ["follow", "anchor"] as const) {
      expect(decideScroll(st({ mode, max: -20 }))).toEqual({ nextMode: mode, target: null });
      expect(decideScroll(st({ mode, max: 0 }))).toEqual({ nextMode: mode, target: null });
    }
  });
});

describe("decideScroll / follow 模式", () => {
  it("没贴底就贴底", () => {
    expect(decideScroll(st({ mode: "follow", scrollTop: 200, max: 1000 }))).toEqual({
      nextMode: "follow",
      target: 1000,
    });
  });

  it("已经贴底就不写（容忍 0.5px 内的抖动）", () => {
    expect(decideScroll(st({ mode: "follow", scrollTop: 1000, max: 1000 })).target).toBeNull();
    expect(decideScroll(st({ mode: "follow", scrollTop: 999.8, max: 1000 })).target).toBeNull();
    // 0.6px 已经超过容差 ⇒ 该写
    expect(decideScroll(st({ mode: "follow", scrollTop: 999.4, max: 1000 })).target).toBe(1000);
  });

  it("follow 永远不自转到 anchor/off（回放会话要一路贴底）", () => {
    expect(decideScroll(st({ mode: "follow", scrollTop: 0, max: 500 })).nextMode).toBe("follow");
  });
});

describe("decideScroll / anchor 模式：还没顶到", () => {
  it("提示条还在下方 ⇒ 朝冻结线推进并留在 anchor（继续观察）", () => {
    // gap=400 ⇒ 提示条在视口下方 400px。要把它带到离顶部 GAP 处，得往下收 400-8=392
    const d = decideScroll(st({ anchorGap: 400, scrollTop: 100, max: 1000 }));
    expect(d).toEqual({ nextMode: "anchor", target: 492 });
  });

  it("推进量被 max 夹住（内容不够长时只能到底）", () => {
    // gap 很大（提示条远在下方，内容还没长起来）⇒ 想推 400-8，但 max 只允许到 150
    const d = decideScroll(st({ anchorGap: 400, scrollTop: 100, max: 150 }));
    expect(d).toEqual({ nextMode: "anchor", target: 150 });
  });

  it("gap 略大于阈值 ⇒ 推进量不足 1px，视为已到冻结线，不写", () => {
    const d = decideScroll(st({ anchorGap: SCROLL_ANCHOR_GAP + 0.1, scrollTop: 100, max: 1000 }));
    expect(d).toEqual({ nextMode: "anchor", target: null });
  });
});

describe("decideScroll / anchor 模式：顶到即停（需求核心）", () => {
  it("gap 等于阈值 ⇒ 转 off，且**不碰 scrollTop**", () => {
    const d = decideScroll(st({ anchorGap: SCROLL_ANCHOR_GAP, scrollTop: 700, max: 1000 }));
    expect(d).toEqual({ nextMode: "off", target: null });
  });

  it("gap 落在 [阈值, 0] 之间（略顶过头几像素）⇒ 也转 off 且不触碰，避免回弹", () => {
    for (const gap of [6, 3, 0.5, 0, -0.9]) {
      const d = decideScroll(st({ anchorGap: gap, scrollTop: 700, max: 1000 }));
      expect(d, `gap=${gap}`).toEqual({ nextMode: "off", target: null });
    }
  });

  it("一旦转 off，之后同一状态再来也不动（界面冻结）", () => {
    let s = st({ anchorGap: 2, scrollTop: 700, max: 1000 });
    const first = decideScroll(s);
    expect(first).toEqual({ nextMode: "off", target: null });
    // 模拟"又输出了一大段，max 变大、锚点被顶到很上面"
    s = { ...s, mode: first.nextMode, max: 5000, anchorGap: -3000 };
    expect(decideScroll(s)).toEqual({ nextMode: "off", target: null });
  });
});

describe("decideScroll / anchor 模式：一次性涌入超一屏（gap < -1）", () => {
  it("把提示条拉回顶部：target = 当前 + gap - GAP", () => {
    // 提示条在 300px 处，视口内它已经被顶到上方 300px ⇒ 需要往上收起 308px
    const d = decideScroll(st({ anchorGap: -300, scrollTop: 1000, max: 2000 }));
    expect(d.nextMode).toBe("off");
    expect(d.target).toBe(1000 - 300 - SCROLL_ANCHOR_GAP);
  });

  it("拉回后不越界（下界 0）", () => {
    const d = decideScroll(st({ anchorGap: -500, scrollTop: 100, max: 2000 }));
    expect(d.target).toBe(0);
  });

  it("拉回后不越界（上界 max）", () => {
    const d = decideScroll(st({ anchorGap: -2, scrollTop: 2000, max: 2000 }));
    // 2000 - 2 - 8 = 1990，在范围内 ⇒ 就是它
    expect(d.target).toBe(1990);
    const d2 = decideScroll(st({ anchorGap: -500, scrollTop: 2000, max: 2000 }));
    expect(d2.target).toBe(1492);
  });

  it("拉到冻结线之后下一步就转 off（不会来回抖）", () => {
    // 一次涌入超一屏：先把提示条拉回顶部，再喂一次同样的状态 ⇒ 必须已经处于 off
    const first = decideScroll(st({ anchorGap: -300, scrollTop: 100, max: 2000 }));
    expect(first.nextMode).toBe("off");
    // 拉回后 gap 会恰好落在阈值附近 ⇒ 再算一次只能是"不动"
    const after = decideScroll(
      st({ mode: first.nextMode, anchorGap: SCROLL_ANCHOR_GAP, scrollTop: first.target! })
    );
    expect(after).toEqual({ nextMode: "off", target: null });
  });
});

describe("decideScroll / anchor 模式：锚点消失", () => {
  it("锚点没了 ⇒ 退回贴底并恢复 follow（否则这一轮永远算不出来）", () => {
    const d = decideScroll(st({ anchorGap: null, scrollTop: 100, max: 800 }));
    expect(d).toEqual({ nextMode: "follow", target: 800 });
  });

  it("锚点没了但已经在底部 ⇒ 只切模式，不写位置", () => {
    const d = decideScroll(st({ anchorGap: null, scrollTop: 800, max: 800 }));
    expect(d).toEqual({ nextMode: "follow", target: null });
  });
});

describe("decideScroll / 一轮回答的完整轨迹（回归用）", () => {
  it("短回答：位置单调不回退，顶到那一刻冻结", () => {
    // 场景：视口 600 高，提示条在内容 400 处。回答逐渐变长。
    const viewport = 600;
    const anchorOffset = 400; // 提示条在内容坐标系里的偏移
    let scrollTop = 0;
    const targets: Array<number | null> = [];
    for (const contentHeight of [500, 700, 900, 1200, 1600, 2400]) {
      const max = Math.max(0, contentHeight - viewport);
      const gap = anchorOffset - scrollTop;
      const d = decideScroll({ mode: "anchor", scrollTop, max, anchorGap: gap });
      targets.push(d.target);
      if (d.target !== null) scrollTop = d.target;
      if (d.nextMode === "off") break;
    }
    // ★ 核心断言：位置**从不回退**。改动前这里是"冲到底部再往回拉"，肉眼就是上窜一下回落。
    const applied = targets.filter((v): v is number => v !== null);
    for (let i = 1; i < applied.length; i++) {
      expect(applied[i], `第 ${i} 次写入回退了`).toBeGreaterThanOrEqual(applied[i - 1]);
    }
    // 最后一步必须是"不动"（冻结），否则界面会一直跟着动
    expect(targets[targets.length - 1]).toBeNull();
  });

  it("长回答最终停下，且停下后一个像素都不再动", () => {
    const viewport = 600;
    const anchorOffset = 1000;
    let scrollTop = 0;
    let mode: "anchor" | "off" = "anchor";
    let frozenAt: number | null = null;
    for (let contentHeight = 800; contentHeight <= 8000; contentHeight += 100) {
      if (mode === "off") {
        if (frozenAt === null) frozenAt = scrollTop;
        expect(scrollTop).toBe(frozenAt);
        continue;
      }
      const max = contentHeight - viewport;
      const gap = anchorOffset - scrollTop;
      const d = decideScroll({ mode: "anchor", scrollTop, max, anchorGap: gap });
      mode = d.nextMode === "off" ? "off" : "anchor";
      if (d.target !== null) scrollTop = d.target;
    }
    expect(frozenAt).not.toBeNull();
    // 冻结位置应当落在可滚范围内，且明显小于最终 max（说明没有一路贴到末尾）
    expect(frozenAt!).toBeGreaterThanOrEqual(0);
    expect(frozenAt!).toBeLessThanOrEqual(8000 - viewport);
    expect(frozenAt!).toBe(anchorOffset - SCROLL_ANCHOR_GAP);
  });
});
