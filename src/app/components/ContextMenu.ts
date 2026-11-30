// 通用右键菜单（**全应用唯一实例**）
//
// 为什么要收敛成一份：右键菜单最容易"每个页面各写一遍"，然后各自缺 Esc、
// 各自不夹视口、各自在滚动后留在原地。这里把四件必须做对的事一次做掉：
//   ① 贴光标、超出视口就翻边（不让人点不到）；
//   ② 打开即聚焦首项，ArrowUp/Down 循环、Enter/Space 触发、Esc 关闭；
//   ③ 点外面 / 滚轮 / 滚动 / 窗口失焦 / 尺寸变化 —— 一律关闭（否则会"飘"在别的内容上）；
//   ④ 单实例：再次右键不会叠出第二个菜单。
//
// ⚠ 调用方负责 `event.preventDefault()`（拦掉系统菜单）—— 本模块不碰事件源，
//   因为它不该知道调用方是从 contextmenu 还是从长按来的。

export interface MenuItem {
  label: string;
  /** 危险动作（删除）—— 用危险色，且默认不聚焦，避免误触回车 */
  danger?: boolean;
  disabled?: boolean;
  onSelect: () => void;
}

let menuEl: HTMLElement | null = null;
let detach: (() => void) | null = null;

/** 视口夹紧的边距（px）。留 8px 是为了不贴着屏幕边缘、看起来也不憋。 */
const EDGE_GAP = 8;

export function hideContextMenu(): void {
  if (detach) {
    detach();
    detach = null;
  }
  if (menuEl) {
    menuEl.remove();
    menuEl = null;
  }
}

export function isContextMenuOpen(): boolean {
  return menuEl !== null;
}

/**
 * 在 (x, y) 打开菜单。坐标是**视口坐标**（`clientX/clientY`），
 * 因为菜单用 `position: fixed`（与 `.study-region-menu` 同一套）。
 */
export function showContextMenu(x: number, y: number, items: MenuItem[]): void {
  hideContextMenu();
  if (items.length === 0) return;

  const menu = document.createElement('div');
  menu.className = 'kmp-ctxmenu';
  menu.setAttribute('role', 'menu');
  menu.tabIndex = -1;

  const buttons: HTMLButtonElement[] = [];
  for (const it of items) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'kmp-ctxmenu__item' + (it.danger ? ' is-danger' : '');
    b.setAttribute('role', 'menuitem');
    b.tabIndex = -1;
    b.textContent = it.label;
    if (it.disabled) {
      b.disabled = true;
      b.setAttribute('aria-disabled', 'true');
    } else {
      b.addEventListener('click', (ev) => {
        ev.preventDefault();
        ev.stopPropagation();
        // 先关再执行：回调里可能要开弹窗，菜单留着会盖在弹窗上
        hideContextMenu();
        it.onSelect();
      });
    }
    buttons.push(b);
    menu.appendChild(b);
  }

  // 先挂到 body 量尺寸，再定位（离屏会拿不到 offsetWidth）
  menu.style.left = '0px';
  menu.style.top = '0px';
  document.body.appendChild(menu);
  const w = menu.offsetWidth;
  const h = menu.offsetHeight;
  const left = Math.min(x, Math.max(EDGE_GAP, window.innerWidth - w - EDGE_GAP));
  const top = Math.min(y, Math.max(EDGE_GAP, window.innerHeight - h - EDGE_GAP));
  menu.style.left = `${Math.max(EDGE_GAP, left)}px`;
  menu.style.top = `${Math.max(EDGE_GAP, top)}px`;
  menuEl = menu;

  const focusables = buttons.filter((b) => !b.disabled);
  // 危险项默认不聚焦：打开菜单后误按回车不该删掉卡片
  const firstSafe = focusables.find((b) => !b.classList.contains('is-danger')) ?? focusables[0];
  firstSafe?.focus();

  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      hideContextMenu();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    if (focusables.length === 0) return;
    const cur = focusables.indexOf(document.activeElement as HTMLButtonElement);
    const delta = e.key === 'ArrowDown' ? 1 : -1;
    const next = (cur + delta + focusables.length) % focusables.length;
    focusables[next].focus();
  };

  // 用 capture 阶段：卡片自己的 pointerdown 会把事件吃掉，冒泡阶段就收不到了
  const onOutside = (e: PointerEvent) => {
    if (!menuEl) return;
    if (e.target instanceof Node && menuEl.contains(e.target)) return;
    hideContextMenu();
  };
  const onDismiss = () => hideContextMenu();

  document.addEventListener('keydown', onKey, true);
  document.addEventListener('pointerdown', onOutside, true);
  window.addEventListener('wheel', onDismiss, { passive: true });
  window.addEventListener('scroll', onDismiss, { passive: true, capture: true });
  window.addEventListener('resize', onDismiss);
  window.addEventListener('blur', onDismiss);

  detach = () => {
    document.removeEventListener('keydown', onKey, true);
    document.removeEventListener('pointerdown', onOutside, true);
    window.removeEventListener('wheel', onDismiss);
    window.removeEventListener('scroll', onDismiss, true);
    window.removeEventListener('resize', onDismiss);
    window.removeEventListener('blur', onDismiss);
  };
}
