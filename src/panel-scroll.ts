// ── 会话浮窗的滚动**决策核心**（2026-12-04 master）────────────────────────────
//
// 需求原文：「该界面的流式输出**不要界面跟随移动**，要最上方就是联网搜索的那条提示，
//   然后下面是回答，方便用户查看，且用户即使不滑到最下，下次回答也不能卡顿。」
//
// 为什么单独成文件：这段判断全是纯算术（三个输入 → 一个目标位置），
// 放在 `panel.ts` 里就只能靠肉眼在真机上看，改一个阈值都没法回归。
// 抽出来以后 `test/panel-scroll.test.ts` 能把每个分支钉死，`panel.ts` 只剩"怎么应用"。
//
// 三种模式：
//   · follow —— 被叫醒就贴底。用于用户**自己发起的显式动作**（发问 / 清空 / 取回会话 / 重开面板）；
//   · anchor —— 本轮「把提示条顶到最上方」的阶段：还没顶到就继续贴底，顶到就转 off；
//   · off    —— 不读也不写滚动。用户自己滚过、或锚点已就位、或本轮回答已结束。
//
// ⚠ 改这个文件前先读 ARCHITECTURE.md 第 12 节：那里记了两种**试过并且坏了**的写法。

export type ScrollMode = "follow" | "anchor" | "off";

/** 锚点顶边留在视口顶部的那一点余量（否则提示条会紧贴窗口上沿，很挤）。 */
export const SCROLL_ANCHOR_GAP = 8;

/** 位置比较的容差：小于它就不写 `scrollTop`（写一个几乎相同的值会让浏览器重排一次）。 */
export const SCROLL_EPSILON = 0.5;

/** 判定「提示条已经越出视口上沿」的余量。1px 之内算"刚好顶到"，不动它。 */
const ANCHOR_PAST_TOP = -1;

export interface ScrollState {
  /** 当前模式。 */
  mode: ScrollMode;
  /** 当前滚动位置（`element.scrollTop`）。 */
  scrollTop: number;
  /** 可滚动余量（`scrollHeight - clientHeight`）。<= 0 表示内容还没撑出滚动条。 */
  max: number;
  /**
   * 锚点（= 联网提示那一条）顶边相对容器顶边的偏移（`rect.top - containerRect.top`）。
   * `null` = 没有锚点或锚点已被移除。
   */
  anchorGap: number | null;
}

export interface ScrollDecision {
  /** 应用后应切换到的模式。 */
  nextMode: ScrollMode;
  /** 要写入的 `scrollTop`；`null` = 不要碰（保持原样）。 */
  target: number | null;
}

const STAY: ScrollDecision = { nextMode: "off", target: null };

/**
 * 纯策略：给定当前状态，算出「该不该动、动到哪、之后处于什么模式」。
 * 不读 DOM、不写 DOM，因此可以在 jsdom / node 里逐分支断言。
 */
export function decideScroll(s: ScrollState): ScrollDecision {
  // ① 本轮已经收手，或用户自己滚过 ⇒ 什么都不做。
  //    ⚠ 这一条必须在最前面：它是「不要界面跟随移动」的最终闸门，
  //      任何写在它后面的分支都不该有机会让 off 状态下的画面再动一下。
  if (s.mode === "off") return STAY;

  // ② 内容还没撑出滚动条 ⇒ 没有滚动可言（新对话 / 短会话 / 窗口被拉得很高）。
  //    直接返回 null target，连 scrollHeight 都不用再看。
  if (s.max <= 0) return { nextMode: s.mode, target: null };

  // ③ follow：贴底，并且**保持 follow**（回放会话时几十条消息要一路贴底）。
  if (s.mode === "follow") {
    return near(s.scrollTop, s.max)
      ? { nextMode: "follow", target: null }
      : { nextMode: "follow", target: s.max };
  }

  // ── 以下都是 anchor ──
  // ④ 锚点没了（被清空、被重开、判读占位被替换）⇒ 退回贴底并恢复 follow，
  //    否则这一轮会一直卡在一个永远算不出来的位置。
  if (s.anchorGap === null) {
    return near(s.scrollTop, s.max)
      ? { nextMode: "follow", target: null }
      : { nextMode: "follow", target: s.max };
  }

  const gap = s.anchorGap;

  // ⑤ 还没顶到：回答撑不满一屏，提示条本来就靠下 ⇒ 朝底部推进，让新字留在视野里。
  //    这段的"动"不是跟随，而是**内容还没长够**：屏幕就那么高，不往下走就看不见新字。
  //    ⚠ 但目标不是 `max`，而是 `min(max, 冻结线)` —— 「冻结线」= 提示条刚好贴顶时该停的位置。
  //      直接写 `max` 有个隐蔽的坑：一次涌入超过「提示条到屏幕底部的距离」时会**冲过头**，
  //      于是掉进 ⑦ 那一支、被往回拉一段，肉眼看到的就是"上窜一下再回落"。
  //      夹到冻结线之后，任何步长都会**正好停在 ⑥ 的位置**，下一步直接转 off，不会回弹。
  if (gap > SCROLL_ANCHOR_GAP) {
    const target = Math.min(s.max, s.scrollTop + gap - SCROLL_ANCHOR_GAP);
    return near(s.scrollTop, target)
      ? { nextMode: "anchor", target: null }
      : { nextMode: "anchor", target };
  }

  // ⑥ 恰好顶到（±1px）⇒ 就地定住，**连 scrollTop 都不碰**。
  //    此时若还按公式 `当前 + gap - GAP` 算，会得到几像素的负数增量 ——
  //    提示条确实在顶上，但眼睛看得到那一下回弹。所以这一支只转 off。
  //    ⚠ 这个 off 就是需求里「不要界面跟随移动」的全部实现：从这一刻起，
  //      后面再输出多少字都长在视野下方，scrollTop 一个像素都不会再变。
  if (gap >= ANCHOR_PAST_TOP) return STAY;

  // ⑦ gap < -1：一次性涌入太长，提示条已被顶出视口上沿。
  //    只有非流式回落会走成这个形状（整段答案与 done 同帧到达，没有中间 chunk 可以逐帧摆位）。
  //    必须拉回来 —— 否则视野停在旧底位，下面那一大段回答整个看不见。
  //    注意方向与"跟随"相反：是把提示条**往下拉回**顶部、让用户从答案开头读起，
  //    而不是把新出现的字拽进视野。所以它不会造成"边读边被推走"。
  const target = clamp(s.scrollTop + gap - SCROLL_ANCHOR_GAP, 0, s.max);
  return { nextMode: "off", target: near(s.scrollTop, target) ? null : target };
}

function near(a: number, b: number): boolean {
  return Math.abs(a - b) < SCROLL_EPSILON;
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(Math.max(v, lo), hi);
}
