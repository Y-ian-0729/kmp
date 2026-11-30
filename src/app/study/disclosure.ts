/**
 * 弹出层「点外面就收起来」的唯一实现（批 6-⑥，2026-11-14）。
 *
 * ── master 的原话与它对应的病灶 ─────────────────────────────────────────
 * 「所有点击可选择的按钮，弹出的托盘在点击其他任何非托盘的位置时，托盘要自动缩回去」。
 *
 * 逐个打开看过的现状（这就是为什么要抽一个统一工具，而不是在每处各写一份）：
 *   · 已经有 = `RegionMenu.ts:100`（capture 阶段 pointerdown + window scroll）
 *             `ContextMenu.ts:121`（同上）
 *             `SearchBar.ts:115`（只在 click 阶段，滚轮/触摸拖拽收不了）
 *             `ShelfDrawer.ts:113`（点遮罩）
 *   · 一直没有 = 阅读页的笔盒面板（只切 `hidden`）
 *               目录 / 缩略图 / 书签面板（只认 Esc）
 *               加书签的确认小窗（只认 Esc / 自己的遮罩）
 *
 * ── 三条必须一起做到的事 ────────────────────────────────────────────────
 * ① **capture 阶段**监听：否则面板里的按钮先把自己的 click 处理掉，
 *    外面那层有时根本收不到（而且"点面板内部"会误关）。
 * ② **pointerdown 而不是 click**：用户按住空白处拖去选中文字、或者滚轮一滚，
 *    都该收起。等 click 的话"按在面板里、松在面板外"会被判成外部点击。
 * ③ **滚轮 / 窗口尺寸变化也要收**：托盘是 `position:absolute` 挂在按钮旁边，
 *    外面一滚它就飘到别的地方去了，留着比收掉更让人困惑。
 *
 * ── 为什么返回一个 dispose 函数而不是要求调用方记住 removeEventListener
 * 摘监听最容易漏（`RegionMenu` 那种"close 里摘"的写法，只要有一条 early return
 * 走岔了，监听就一直挂着）。这里把"装了哪几个、怎么摘"封装成一次调用，
 * 调用方只需要在关闭/卸载时调返回值。
 */

export interface DisclosureOptions {
  /** 面板根元素（点它内部**不**收）。 */
  panel: HTMLElement;
  /**
   * 触发按钮（可选）。
   *
   * 有它时点按钮本身**不算外部点击** —— 否则「点按钮打开」和
   * 「点按钮收起」会同时发生，表现为"点了没反应"。
   */
  trigger?: HTMLElement | null;
  /** 要收起时调它（通常是 `close()` / `panel.hidden = true`）。 */
  onClose: () => void;
  /**
   * 额外算作"内部"的元素（可选）。
   *
   * 典型用途：笔盒面板里的色板是**动态重建**的，重建瞬间 `panel.contains()`
   * 可能对某个刚被摘下来的节点返回 false；把它们一起算进来更稳。
   */
  alsoInside?: (target: Node) => boolean;
}

/**
 * 装一套"点外面收起来"的监听，返回摘除函数。
 *
 * 调用方在关闭面板时 **必须** 调一次返回值；同一个面板重复调用会叠加监听
 * （每多一层，`onClose` 就被多调一次 —— 表现是"关一次要按两下才关得掉"）。
 */
export function installOutsideClose(opts: DisclosureOptions): () => void {
  const { panel, trigger, onClose, alsoInside } = opts;
  let closed = false;

  const isInside = (target: Node | null): boolean => {
    if (!target) return false;
    if (panel === target || panel.contains(target)) return true;
    if (trigger && (trigger === target || trigger.contains(target))) return true;
    if (alsoInside && alsoInside(target)) return true;
    return false;
  };

  const fire = (): void => {
    if (closed) return;
    closed = true;
    onClose();
  };

  const onPointerDown = (e: Event): void => {
    const t = e.target instanceof Node ? e.target : null;
    if (isInside(t)) return;
    fire();
  };

  const onScroll = (e: Event): void => {
    // 面板**自己**内部的滚动不算（缩略图列表、书签列表都在面板里滚）。
    const t = e.target instanceof Node ? e.target : null;
    if (t && (panel === t || panel.contains(t))) return;
    fire();
  };

  const onResize = (): void => fire();

  document.addEventListener('pointerdown', onPointerDown, true);
  // capture 阶段挂 window：面板自身的 scroll 事件不冒泡，但外部容器（#app-content）
  // 的滚动会一路冒上来 —— 这就是我们要收的时机。
  window.addEventListener('scroll', onScroll, true);
  window.addEventListener('resize', onResize);

  return () => {
    closed = true;
    document.removeEventListener('pointerdown', onPointerDown, true);
    window.removeEventListener('scroll', onScroll, true);
    window.removeEventListener('resize', onResize);
  };
}
