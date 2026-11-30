// KMP · 「用户正在某个输入框里打字」的唯一判据
//
// ── 为什么必须抽成一个函数 ────────────────────────────────────────────────
// 阅读页有一批 document 级快捷键：`Ctrl+Z` 撤销笔迹、`Ctrl+= / - / 0` 缩放、
// `Esc` 关目录面板、笔侧键 `PageUp/PageDown` 圈选。它们全都挂在 `document` 上，
// 而阅读页里**本来就有输入框**（加书签改名、目录搜索），马上还要加
// 「可编辑文本框 / 图片说明 / 钉点内容」——那时候用户在框里按 `Ctrl+Z` 想撤文字，
// 若被 `undoInk()` 抢走，症状是「文字没撤，笔迹反而被撤了」，
// 而且画面上不会有任何报错，只能靠用户投诉才发现。
//
// 在 2026-11-14 之前，这个判断在项目里被**各写了一份**：`zoomKeyHandler` 那份是对的
// （`Reader.ts:2519-2523`），`inkKeyHandler` / `navEscHandler` 那两份漏了，
// `pen-lasso.ts:89-92` 只认 `INPUT/TEXTAREA` 漏了 `contenteditable`。
// 一处一个写法，迟早还会漏 —— 所以收敛到这里，以后新加快捷键只准调它。
//
// ── 判据为什么是这三样 ────────────────────────────────────────────────────
// `INPUT` / `TEXTAREA` / `isContentEditable`。第三样不能省：将来若别人用
// `contenteditable`（富文本、钉点内容）而这里只判前两样，按键照样被抢。
//
// ── 一个刻意不做的判断 ────────────────────────────────────────────────────
// **不排除 `readOnly` / `disabled` 的输入框**。理由：只读输入框里按 `Ctrl+Z`
// 用户想的是"撤销"，不是"撤销笔迹"；把只读也算作"在输入框里"更安全。
//
// ⚠ 这条对 `pen-lasso.ts` 是一处**行为变更**：它原来的写法是
//   `if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
//      if (!el.readOnly) return; }`
//   —— 只读输入框**放行**笔侧键（还能翻页/圈选）。改用本判据后只读输入框也
//   被当成"在输入框里"，笔侧键不再响应。判断：只读框里按翻页键，用户更可能
//   想"翻这一页文字"，而不是"跳过它去圈选"，所以这个改向是往安全那边靠的。
//   如果 master 觉得该保留原行为，改这一处即可（`isTypingTarget` 加
//   `readOnly` 例外，或 pen-lasso 自己先判一次）。

/**
 * 当前焦点是否在文本输入控件里。
 *
 * 取 `document.activeElement` 而不是事件 `target`：快捷键事件在
 * `contenteditable` 里冒泡时 `target` 可能是内部的 `<span>`，
 * 而 `activeElement` 才是用户以为"光标在的那个框"。
 *
 * 若调用方已拿到事件对象且想更贴近原生语义，可以传 `e.target`；
 * 两者都有就从 target 开始沿 `closest` 往上找。
 */
export function isTypingTarget(target?: EventTarget | null): boolean {
  const el =
    target instanceof HTMLElement
      ? target
      : document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
  if (!el) return false;
  const tag = el.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  // `isContentEditable` 在子元素上也为 true（浏览器会把可编辑状态继承下去），
  // 但保险起见再沿祖先找一次：某些 WebView 对游离节点的 `isContentEditable`
  // 返回 false。
  if (el.isContentEditable) return true;
  return el.closest('[contenteditable="true"], [contenteditable=""]') !== null;
}

/**
 * 同上，但看的是**整个文档里当前真正的焦点**。
 *
 * 用在「按键处理器里拿不到可靠 `e.target`」的场合（例如 `document` 上的
 * capture 级监听，或浮层自己 `stopPropagation` 之后）。
 */
export function isTypingFocused(): boolean {
  return isTypingTarget(document.activeElement);
}
