// KMP 会话菜单（右键悬浮球）—— 2026-09-22 批次3 · 方案 Q1=B（自绘 HTML 菜单）
//
// 职责边界（与 Rust 侧严格分工，避免两处各写一半）：
//   · Rust `ball_menu_open`   —— 把窗口摆到光标旁边（含贴边翻转），show + focus。
//   · Rust `ball_menu_action` —— 执行菜单条目对应的动作。
//   · 本文件                  —— 只负责「哪个条目被点了」与「什么时候关掉自己」。
//
// 为什么动作不在前端做：四个动作里有三个（开合浮窗 / 呼出主窗设置页 / 退出进程）
// 都需要 AppHandle。前端拿不到，硬做只能再开一堆命令，反而更散。
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
// 2026-12-07 · i18n P1：本窗是独立 HTML 入口，主窗的 `main.ts` 管不到它。
// 静态文案由 `data-i18n` 挂 key，这里负责把字典装配好并换字。
import { applyStaticI18n, loadLocale, t } from "./app/locale";

const win = getCurrentWindow();

function close(): void {
  void invoke("ball_menu_close").catch(() => {
    // 关不掉也不抛给用户：菜单窗口下次 show 时会被重新定位，不会卡死
  });
}

function run(action: string): void {
  // 先执行再关：Rust 侧 `ball_menu_action` 的第一件事就是 hide 自己，
  // 这里不再重复调 close —— 否则会出现「hide → action → hide」的冗余往返。
  void invoke("ball_menu_action", { action }).catch(() => {
    // 未知动作在 Rust 侧已记日志；前端静默即可，不弹错误框打断操作
  });
}

/// 失焦即关 —— 这就是「点外面关掉」的实现。
///
/// 为什么不监听全局鼠标钩子：菜单窗口只有 184×172 且是可聚焦的，用户点到任何
/// 别处（别的程序、桌面、悬浮球）都会让它失焦。这天然覆盖了「切到另一个程序」
/// 这种钩子读不到的情况，而且零额外代码。
void win.onFocusChanged(({ payload: focused }) => {
  if (!focused) close();
});

// Esc 关菜单（与主流右键菜单一致）
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    close();
  }
});

// 条目点击：动作名由 data-action 单源给出，与 Rust `ball_menu_action` 的 match 一一对应。
// ⚠ 新增条目时必须同时改两边 —— Rust 侧对未知动作会打日志（`[BALLMENU] 未知动作`），
//   就是为了让这种漏改不至于变成"点下去毫无反应"的静默失效。
for (const el of document.querySelectorAll<HTMLButtonElement>(".mi")) {
  el.addEventListener("click", () => run(el.dataset.action ?? ""));
}

// ⚠ 放最后：菜单是「点开就用」的短命窗口，上面的事件必须**先绑好**，
//   不能因为等字典而出现「打开后头几百毫秒点不动」。
void loadLocale().then(() => {
  applyStaticI18n();
  document.title = t("ballmenu.title");
});
