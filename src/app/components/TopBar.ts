import { readSettings } from '../read-settings';
// KMP app 主窗顶栏（scheme-b-main / scheme-b-vault demo 结构）
// 主对话/设置：左侧标题 + 状态徽章；右侧会话面板 +（仅在主对话页）清除对话。
// 卡片模块：左侧标题；右侧网格/列表视图切换（2026-10-20 起只在 `#/cards` 显示）。
//
// ★ 2026-10-21：首页从「仪表盘」换成「主对话」后，顶栏新增一个**清除当前对话**按钮
//   （垃圾桶）。它只在 `#/` 显示 —— 别的页面没有「这份对话」可清。

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { setIcon } from "../icons";
import { appearancePrefs, flushAppearance, resolveTheme, setAppearance, subscribeAppearance } from '../appearance';
import { log as log } from "../log";
import { pageName } from "./Router";
import { t } from "../locale";
// 2026-10-17：平台判定走**唯一实现**（`app/platform.ts`），不在本文件里另抄一份。
import { getPlatform } from "../platform";
// 2026-10-22（清单第 9 条）：圈选快捷键的录制/应用与设置页共用同一份实现

export interface ArmedRecord {
  armed: boolean;
  text: string;
}

const armedHistory: ArmedRecord[] = [];
const badges: HTMLElement[] = [];

/**
 * 顶栏「清除对话」→ 主对话页的转达事件。
 *
 * ⚠ 两端必须逐字一致：`MainChat.ts` 里的 `CLEAR_EVENT` 是同一个字符串
 *   （`kmp-mainchat-clear`）。改一处忘另一处 = 按钮点了没任何反应。
 */
export const MAINCHAT_CLEAR_EVENT = 'kmp-mainchat-clear';

function pushHistory(armed: boolean, text: string) {
  const last = armedHistory[armedHistory.length - 1];
  if (!last || last.text !== text) {
    armedHistory.push({ armed, text });
  }
}

// ⚠ 2026-12-07 · i18n P1：下面两个常量改成了 **getter**。
//
// 原来是普通字符串常量，`phase0.ts` 的自检拿它跟 DOM 里的徽章文本做 `includes` 比对
// （`phase0.ts:113/122/123`）—— 那时文案唯一、常量唯一，比对是恒真的。
// 文案进了字典之后，「渲染时取当前语言」与「自检时取当前语言」必须是**同一次取值**，
// 否则切到英文后自检会拿中文常量比英文 DOM，红得莫名其妙。
// 用 getter 就同时满足两件事：读的人写法不变（`BADGE_TEXT.armed`），
// 值永远是**读的那一刻**的语言。
export const BADGE_TEXT = {
  get armed(): string {
    return t('topbar.badge.armed');
  },
  get disarmed(): string {
    return t('topbar.badge.disarmed');
  },
};

/**
 * ★ 2026-10-22（master 清单第 9 条）：**当前生效的圈选快捷键文案**（唯一真源）。
 *
 * ── 为什么要有这个变量，而不是继续把 `Alt+`` 写死在文案里 ──────────────────
 * 徽章的悬停提示此前两行都是**硬编码**的「长按 Alt+` …」。一旦快捷键可以改
 * （设置页能改、首页顶栏也能当场录），这两行就会**说着一个已经不成立的键位** ——
 * 用户照着按没反应，正是本项目最忌的「界面上写着能、实际不生效」。
 * ⇒ 改成由本变量驱动，`setHotkeyLabel()` 是唯一写入口：
 *   · `TopBar` 启动时从 `get_settings` 读一次；
 *   · `app/hotkey-record.ts` 应用成功后发 `kmp-hotkey-changed` 事件，这里收到就刷新；
 *   · 设置页改键后同样走那个事件 ⇒ 两处永远同步，不会各说各话。
 *
 * ⚠ 初值必须是后端的默认值（`settings::default_settings()` 里的 `"hotkey": "Alt+1"`），
 *   与 `settings::hotkey_text()` 的兜底值一字不差。否则「还没读到设置」的那一瞬
 *   徽章又会说错一次。
 */
export const HOTKEY_CHANGED_EVENT = 'kmp-hotkey-changed';
let hotkeyLabel = 'Alt+1';

/** 当前生效的圈选快捷键（如 `Alt+1`）。给徽章文案与顶栏按钮共用。 */
export function currentHotkeyLabel(): string {
  return hotkeyLabel;
}

/** 更新快捷键文案（唯一写入口）。空值视为"读不到"，保持原样而不是显示空串。 */
export function setHotkeyLabel(text: string) {
  const t = text.trim();
  if (!t) return;
  if (t === hotkeyLabel) return;
  hotkeyLabel = t;
  // 徽章已经在页面上的（含其它窗口的副本）要立刻改口，不能等下次 armed 翻转
  for (const badge of badges) {
    badge.title = badgeTitle(badge.dataset.state !== 'disarmed');
  }
  // 顶栏那颗「圈选键提示」按钮的文案也在这里刷新
  refreshHotkeyButtons();
  document.querySelectorAll<HTMLElement>('.capture-guide kbd').forEach(k => { k.textContent = hotkeyLabel; });
  log('[ui:topbar] 圈选快捷键文案更新为 ' + t);
}

/** 徽章的悬停说明：按当前真实键位生成。 */
export function badgeTitle(armed: boolean): string {
  return armed
    ? t('topbar.badgeTitle.hold', { key: hotkeyLabel })
    : t('topbar.badgeTitle.press', { key: hotkeyLabel });
}

/**
 * ★ 2026-10-17：Android 的徽章文案（**与桌面分开**）。
 *
 * ── 为什么必须分开（这是"假徽章"那个缺陷的修复）────────────────────────────
 * 平板上**没有 `RegisterHotKey`**（`hotkey_stub.rs` 的存在理由），所以
 * 「圈选就绪 / 长按 Alt+` 即可圈选屏幕内容」在平板上是**一句假话** ——
 * 徽章此前是**写死的**（`badge.dataset.state='armed'` + 硬编码 innerHTML），
 * 而 Android 上 `armed-changed` 事件**永远不会来**，于是它就一直显示"就绪"。
 * 这正是本项目最忌的「界面上写着能，实际不生效」。
 *
 * 现在平板上真实的圈选入口是**点一下悬浮球**（2026-10-21 交换后：单点圈选、
 * 长按开会话小窗；交换前的旧文案「长按悬浮球圈选」已作废）⇒
 * 徽章改为如实说明**这个**入口。
 * ⚠ 文案**必须**跟着实际触发方式改：笔侧键那条路已被 HyperOS 的侧键功能
 *   接管（设备设置 `side_button=1`，按下只会在别的 App 里打开小米自己的东西，
 *   系统压根不往下派发）⇒ 写着「笔侧键圈选」就是**界面上写着能、实际不生效**。
 * ⚠ 同理，2026-10-21 交换单击/长按之后，这里若仍写「长按」，
 *   就成了**又一处「界面上写着能、实际不生效」**（用户长按会打开会话小窗，
 *   而不是开始圈选）。所以两行文案必须与 `ScreenCircleBall` 的分派同步改。
 *
 * ⚠ 为什么 Android 是**固定**文案、不参与 armed/disarmed 切换：
 *   平板上根本没有"待命/空闲"这个状态（那是 Windows 全局钩子的产物）。
 *   给它编一个可切换的状态，就是**再造一个假状态**。
 *
 * ★ 2026-12-07 · i18n：这里原来还有两个中文常量
 *   `ANDROID_BADGE_TEXT = '点悬浮球圈选'` / `ANDROID_BADGE_TITLE = '…'`，
 *   用途只有一处 —— 给 `selftest/phase0.ts` 做 `includes` 比对。
 *   界面做成 8 语种之后，徽章文案走 `t()`、跟着界面语言变，而那两颗常量
 *   是**写死中文**的 ⇒ 英文界面下 `includes` 恒 false，自检假红。
 *   现在自检也改成调 `androidBadgeText()` / `androidBadgeTitle()`（下面两个函数），
 *   期望值与渲染值同源，两颗常量**再没有任何引用** ⇒ 删除。
 *   ⛔ 别再"为了自检"加回一份字面量快照：那份快照一加回来，下次改文案它就悄悄过期，
 *      而自检会红得像是代码坏了。
 */

/** Android 徽章文案（当前语言）。TopBar 渲染与自检断言**共用这一份**。 */
export function androidBadgeText(): string {
  return t('topbar.badge.android');
}
export function androidBadgeTitle(): string {
  return t('topbar.badge.androidDesc');
}

/** 当前平台该显示的徽章（**唯一来源**：TopBar 与自检共用这一份，避免两处各写一份而分叉）。 */
export function badgeLabels(android: boolean): { armed: string; disarmed: string; title: string } {
  if (android) {
    return {
      armed: androidBadgeText(),
      disarmed: androidBadgeText(),
      title: androidBadgeTitle(),
    };
  }
  return { armed: BADGE_TEXT.armed, disarmed: BADGE_TEXT.disarmed, title: '' };
}

/** 平台结论（`TopBar` 内部缓存；`applyArmedState` 是同步的，必须能同步读到）。 */
let badgeIsAndroid = false;

function paintBadge(badge: HTMLElement, text: string, title: string, state: string) {
  badge.innerHTML = `<span class="status-dot"></span>${text}`;
  badge.title = title;
  badge.dataset.state = state;
}

export function applyArmedState(armed: boolean) {
  const labels = badgeLabels(badgeIsAndroid);
  // ⚠ Android：**忽略** armed 翻转（那里没有这个状态），一律画平台真相文案。
  //   不忽略的话，phase0 自检里那次 `applyArmedState(false/true)` 会把徽章
  //   刷回桌面的「圈选就绪 / 长按 …」—— 假话又回来了。
  const text = badgeIsAndroid ? labels.armed : (armed ? labels.armed : labels.disarmed);
  // ★ 2026-10-22（清单第 9 条）：桌面文案改由 `badgeTitle()` 按**当前真实键位**生成，
  //   不再引用写死 Alt+` 的常量。
  const title = badgeIsAndroid ? labels.title : badgeTitle(armed);
  for (const badge of badges) {
    paintBadge(badge, text, title, armed ? 'armed' : 'disarmed');
  }
  pushHistory(armed, text);
  log(`[ui:badge] armed=${armed} android=${badgeIsAndroid} → 徽章=${text}`);
}

export function getArmedHistory(): ArmedRecord[] {
  return armedHistory.slice();
}

function createIconBtn(name: 'bell' | 'more' | 'grid' | 'list' | 'message' | 'trash', ariaLabel: string, active = false): HTMLButtonElement {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'icon-btn' + (active ? ' active' : '');
  btn.setAttribute('aria-label', ariaLabel);
  if (active) btn.setAttribute('aria-pressed', 'true');
  const icon = document.createElement('span');
  icon.className = 'icon';
  icon.setAttribute('aria-hidden', 'true');
  setIcon(icon, name);
  btn.appendChild(icon);
  return btn;
}

// ── ★ 2026-10-22（master 清单第 9 条）：顶栏的「圈选键提示 + 当场录制」─────────
//
// master 的原话：「在首页主对话右上角的功能按钮旁边添加圈选键提示，点击可以直接
// 在这里录制快捷键，且将默认快捷键设置为 alt+1」。
//
// 为什么做成**文字按钮**而不是又一个 36×36 图标：这个控件的价值就在于**把键位
// 直接显示出来**（用户不必去设置页翻）。纯图标按钮只能靠悬停提示传达键位，
// 而悬停提示是"要主动去发现"的 —— 那等于没提示。
//
// ⚠ 只在主对话首页显示（与「清除对话」同一档）：别的页面没有主对话，圈选提示
//   放在那里会变成"一直站着但和当前页无关"的装饰。设置页有自己的录制入口。
const hotkeyButtons: HTMLButtonElement[] = [];

/** 正在录制的那个按钮（全局最多一个；进入录制时其它按钮不响应）。 */
let recordingBtn: HTMLButtonElement | null = null;

function paintHotkeyBtn(btn: HTMLButtonElement, recording: boolean) {
  btn.classList.toggle('is-recording', recording);
  btn.textContent = recording ? t('topbar.recording') : currentHotkeyLabel();
  btn.title = recording
    ? t('topbar.recordingTip')
    : t('topbar.hotkeyTip', { key: hotkeyLabel });
  btn.setAttribute(
    'aria-label',
    recording ? t('topbar.recordingAria') : t('topbar.hotkeyAria', { key: hotkeyLabel }),
  );
}

/** 键位变化时刷新所有按钮文案（由 `setHotkeyLabel` 调用）。 */
function refreshHotkeyButtons() {
  for (const btn of hotkeyButtons) {
    // 正在录制的那个显示「按下组合键…」（`topbar.recording`），别覆盖
    if (btn === recordingBtn) continue;
    paintHotkeyBtn(btn, false);
  }
}

// 录制器与设置页共用，打开菜单时预载即可，首页不会用到键名表。
const loadRecorder = () => import("../hotkey-record");

async function startTopBarRecord(btn: HTMLButtonElement) {
  if (recordingBtn) return; // 已经有一个在录，避免叠两个 suspend
  recordingBtn = btn;
  paintHotkeyBtn(btn, true);
  const recorder = await loadRecorder().catch(err => {
    recordingBtn = null;
    paintHotkeyBtn(btn, false);
    showTopBarToast(t('hotkey.beginHotkeyRecord.03') + String(err));
    return null;
  });
  if (!recorder) return;
  const { applyHotkeyText, beginHotkeyRecord } = recorder;
  const session = await beginHotkeyRecord({
    onStatus: (text, kind) => {
      // 顶栏没有状态行，用按钮自身 + 日志传达；颜色只在失败时短暂标红
      btn.classList.toggle('is-error', kind === 'err');
      log('[ui:topbar] 录制圈选快捷键：' + text);
    },
    onCombo: (combo) => {
      // 录到就**直接生效**（master 要求"点击可以直接在这里录制"，多一步确认反而绕）
      void applyHotkeyText(combo).then((r) => {
        log('[ui:topbar] 应用圈选快捷键 ' + combo + '：' + r.msg);
        if (r.ok) {
          setHotkeyLabel(combo);
          // 广播给别处（设置页输入框、其它窗口）—— 键位是全局状态，不能只有本组件知道
          window.dispatchEvent(new CustomEvent(HOTKEY_CHANGED_EVENT, { detail: combo }));
        } else {
          btn.classList.add('is-error');
          btn.title = r.msg;
          window.setTimeout(() => btn.classList.remove('is-error'), 2200);
          // 应用失败要让用户看见原因（顶栏没地方放状态行 ⇒ 用内联 toast）
          showTopBarToast(r.msg);
        }
      });
    },
    onEnd: () => {
      recordingBtn = null;
      paintHotkeyBtn(btn, false);
      // 错误色留一小会儿再消，免得一闪而过看不见
      window.setTimeout(() => btn.classList.remove('is-error'), 2200);
    },
  });
  if (!session) {
    recordingBtn = null;
    paintHotkeyBtn(btn, false);
  }
}

/** 顶栏的一次性提示条（挂在 `.topbar` 下方，2.6s 自动消失）。 */
function showTopBarToast(text: string) {
  const bar = document.querySelector('.topbar');
  if (!bar) return;
  // 同时只留一条：连点时先清掉上一条，否则会叠成一摞
  document.querySelectorAll('.topbar-toast').forEach((el) => el.remove());
  const tip = document.createElement('div');
  tip.className = 'topbar-toast';
  tip.setAttribute('role', 'status');
  tip.textContent = text;
  (bar as HTMLElement).appendChild(tip);
  window.setTimeout(() => tip.remove(), 2600);
}

function createHotkeyBtn(): HTMLButtonElement {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'hotkey-hint';
  btn.addEventListener('click', () => void startTopBarRecord(btn));
  hotkeyButtons.push(btn);
  paintHotkeyBtn(btn, false);
  return btn;
}

// ★ 学习区批2（2026-09-27）：**删掉这份手写的 3 条标题表**，改为复用 `Router.PAGE_NAMES`。
//
// 为什么：原来这里是**第三份**路由→文案映射（另两份是 `Sidebar.NAV_TREE` 与
// `Router.PAGE_NAMES`）。批2 新增 `#/study` 后，本表没有对应项，`?? '仪表盘'` 兜底
// 把学习区页的顶栏标题显示成了「仪表盘」—— 侧边栏写「学习区」、顶栏写「仪表盘」，
// 同屏自相矛盾（截图 `runs/study/shot/批2-点学习区.png` 可见）。
// 补一条只能治这一次；只要以后再加路由，同一个洞就会再出现一次。
// ⇒ 直接改用 `PAGE_NAMES`（`#/study` 由 `NAV_ITEMS` 自动登记，无需手写）。
//
// 兜底值同步改成「未知页面」（与 `Router.render()` 的兜底同词）：
// 原来的 `'仪表盘'` 会让**任何**未知路由都伪装成仪表盘，把错误藏起来。
//
// ⚠ 2026-12-07 · i18n P1：`PAGE_NAMES` 是**中文快照**，渲染一律走 `pageName()`
//   （它按当前语言取，查不到回落 `nav.unknown`）。原来那句
//   `PAGE_NAMES[base] ?? '未知页面'` 已删除 —— 它就是"渲染路径上写死中文"的那一处。
//   自检若要比对标题，请用 `pageName()` 的返回值。

/** ⚠ 自检可用：当前语言的未知页兜底。 */
export function unknownPageTitle(): string {
  return t('nav.unknown');
}

function syncTitle(el: HTMLElement) {
  const raw = window.location.hash || '#/';
  const base = raw.split('?')[0] || '#/';
  el.textContent = pageName(raw, base);
}

/**
 * `#/cards` 是**唯一**需要顶栏动作的页面（网格/列表视图切换）。
 *
 * 2026-10-20 前判断的是 `#/vault` —— 记忆库的两条 Tab 共用同一组动作。
 * 记忆库壳下线后拆成两条：动作只归卡片页；图谱页不给（图谱没有网格/列表这个概念）。
 */
function isCardsRoute(): boolean {
  const base = (window.location.hash || '#/').split('?')[0] || '#/';
  return base === '#/cards';
}

function isGraphRoute(): boolean {
  const base = (window.location.hash || '#/').split('?')[0] || '#/';
  return base === '#/graph';
}

/** 首页 = 主对话（2026-10-21 起取代仪表盘，路由仍是 `#/`）。 */
function isMainChatRoute(): boolean {
  const base = (window.location.hash || '#/').split('?')[0] || '#/';
  return base === '#/';
}

export function renderTopBar(): HTMLElement {
  const bar = document.createElement('header');
  bar.className = 'topbar';

  const left = document.createElement('div');
  left.className = 'topbar-left';

  const title = document.createElement('h1');
  title.className = 'page-title';
  title.id = 'topbar-page-title';
  syncTitle(title);
  left.appendChild(title);

  const badge = document.createElement('span');
  badge.className = 'status-badge';
  badge.id = 'topbar-status-badge';
  // ⚠ 2026-10-17：**先按桌面画**（同步函数拿不到平台结论），探到 Android 再纠正。
  //   这与 `Settings.ts` "先定平台再渲染字段"是同一条纪律：平台未知时**不许**
  //   断言任何平板专属结论。桌面是默认形态 ⇒ 这一帧的内容对桌面本来就是对的。
  badge.dataset.state = 'armed';
  badge.innerHTML = `<span class="status-dot"></span>${t('topbar.badge.armed')}`;
  badge.title = badgeTitle(true);
  badges.push(badge);
  left.appendChild(badge);

  // 平台探到之后按真相重画（Android：固定文案；桌面：保持 armed/disarmed 语义）。
  void getPlatform().then((p) => {
    badgeIsAndroid = p.android;
    // 桌面保持原样（armed 是它的初始态，由 `armed-changed` 驱动后续翻转）；
    // Android 一律画平台真相文案，不参与 armed 翻转。
    applyArmedState(true);
    // ★ 2026-10-22（平板适配）：平台结论到手后要**重排一次布局** ——
    //   「圈选快捷键提示」这颗按钮在平板上是假按钮（那里没有全局热键），
    //   它的显隐由 `updateLayout()` 按 `badgeIsAndroid` 决定，而 `updateLayout()`
    //   在本函数下方才定义、上面那次同步调用时平台还没探到（按桌面画了）。
    //   ⇒ 探到之后必须补一次，否则平板上这颗按钮会一直留在顶栏。
    updateLayout();
  });

  // ★ 2026-09-27 批 B3：**删掉「通知」「更多」两个图标按钮**。
  //
  // 它们是被 `tools/audit-icons.mjs` 扫出来的**真死控件**：建了、append 了、
  // 但**没有任何 click handler**。点击不会冒泡成别的行为（顶栏不在卡片里），
  // 所以表现就是"点了完全没反应"—— 比"点了跳错地方"更让人困惑。
  //
  // 按纪律「做不到就删掉，不留假控件」处理：
  //   · 通知：没有通知中心，也没有任何可跳的目标 ⇒ 删；
  //   · 更多：没有菜单实现 ⇒ 删。
  // 将来若真的做通知中心，再加回来并**同时**补 handler 与台账。
  const defaultActions = document.createElement('div');
  defaultActions.className = 'topbar-actions';
  defaultActions.id = 'topbar-actions-default';
  defaultActions.hidden = true; // 该组当前没有任何按钮，显式隐藏（不留空容器占位）

  // 卡片页操作：网格 / 列表视图切换（2026-10-20 起只在 `#/cards` 显示）
  //
  // ★ 这两个按钮此前是**半死的**：它们 dispatch 的 `kmp-vault-view` 只被
  //   `VaultOverview`（记忆库概览页）监听，而卡片 Tab / 图谱 Tab 上没人接
  //   ⇒ 点了只有按钮自己变 active，列表纹丝不动。
  //   概览页随记忆库壳一起删除后若不接线，它们就变成**全死控件**
  //   ⇒ 现在改发 `kmp-cards-view`，由 `CardList` 接（`.card-grid.list-view` 样式早就存在）。
  const cardsActions = document.createElement('div');
  cardsActions.className = 'topbar-actions';
  cardsActions.id = 'topbar-actions-cards';
  cardsActions.hidden = true;

  const gridBtn = createIconBtn('grid', t('topbar.gridView'), true);
  const listBtn = createIconBtn('list', t('topbar.listView'));
  gridBtn.addEventListener('click', () => {
    gridBtn.classList.add('active');
    gridBtn.setAttribute('aria-pressed', 'true');
    listBtn.classList.remove('active');
    listBtn.setAttribute('aria-pressed', 'false');
    window.dispatchEvent(new CustomEvent('kmp-cards-view', { detail: 'grid' }));
  });
  listBtn.addEventListener('click', () => {
    listBtn.classList.add('active');
    listBtn.setAttribute('aria-pressed', 'true');
    gridBtn.classList.remove('active');
    gridBtn.setAttribute('aria-pressed', 'false');
    window.dispatchEvent(new CustomEvent('kmp-cards-view', { detail: 'list' }));
  });
  cardsActions.appendChild(gridBtn);
  cardsActions.appendChild(listBtn);

  // ★ 2026-10-20：**删掉「新建卡片」按钮**。
  //   它 dispatch 的 `kmp-new-card` 全项目**零监听**，后端也没有创建卡片的命令
  //   ⇒ 点了完全没反应（项目纪律：做不到的控件就删掉，不留假按钮）。
  //   卡片的生产入口是学习区（圈选/讲解自动写卡），不需要一个空按钮站在这里。

  // ── T42 · ③-3：主窗里的「**会话面板**」入口（master 拍板：平板上保留面板）──────
  //
  // 为什么需要它：面板原来的唯一入口是**点球**（`capture.rs` 全局鼠标钩子 + `ball.ts`
  // 的 click）—— 那两条在平板上都不存在（`capture` 非 Windows 走空 stub；球已决定移除）。
  // ⇒ 不从主窗给一个入口，**平板上就打不开面板**。
  //
  // ⚠ 调的是 **`t03_panel_toggle` 命令**（已存在、已注册），而不是"前端自己算显隐"：
  //   显隐真源在 Rust（`win_is_visible` + `win_set_visible`），前端拿不到 AppHandle；
  //   且这条命令与"点球"走的是**同一条** `panel_toggle`（含 300ms 去重），语义单一。
  //
  // ⚠ **桌面也显示**（`ball_enabled=false` 时桌面同样没有球 ⇒ 也需要这个入口；
  //   且两端一致比"按平台藏按钮"更好维护）。
  // ⚠ **不随路由隐藏**：面板是全局会话面，任何页面都可能要用（与顶栏的
  //   `defaultActions` / `cardsActions` 那两组"按路由切换"的性质不同）。
  const panelActions = document.createElement('div');
  panelActions.className = 'topbar-actions';
  panelActions.id = 'topbar-actions-panel';
  const panelBtn = createIconBtn('message', t('topbar.panel'));
  panelBtn.id = 'topbar-panel-btn';
  panelBtn.addEventListener('click', async () => {
    if (panelBtn.disabled) return;
    panelBtn.disabled = true;
    log('[ui:topbar] 会话面板按钮被点击');
    await invoke('t03_panel_toggle').catch((e) => {
      // 不静默：命令失败要留痕（否则又是"点了没反应且无从查证"）
      console.error('[ui:topbar] 切换会话面板失败:', e);
      window.dispatchEvent(new CustomEvent('kmp-notice', { detail: t('shell.panelFailed') }));
    }).finally(() => { panelBtn.disabled = false; });
  });
  panelActions.appendChild(panelBtn);

  // ── 2026-10-21：「清除当前对话」——**只在主对话首页显示** ──────────────────
  //
  // 为什么放在顶栏而不是页面里：master 的要求是「该界面右上角要有一个清除按钮」，
  // 而页面内右上角就是顶栏这一排图标；放进内容区会和滚动内容一起被推走。
  //
  // ⚠ 为什么走 window 事件而不是直接调命令：清空的是**前端内存里的对话**
  //   （`MainChat.turns`），后端没有任何状态可清 —— 后端本来就没存。
  //   所以这不是「命令」而是「让页面自己清屏」，用与 `kmp-cards-view` 同构的
  //   一次性事件转达，`MainChat` 收到后弹确认框（确认才真清）。
  const clearActions = document.createElement('div');
  clearActions.className = 'topbar-actions';
  clearActions.id = 'topbar-actions-clear';
  const clearBtn = createIconBtn('trash', t('topbar.clearChat'));
  clearBtn.id = 'topbar-mainchat-clear';
  clearBtn.classList.add('icon-btn--danger');
  clearBtn.addEventListener('click', () => {
    log('[ui:topbar] 清除对话按钮被点击');
    window.dispatchEvent(new CustomEvent(MAINCHAT_CLEAR_EVENT));
  });
  clearActions.appendChild(clearBtn);
  const clearLabel = document.createElement('span');
  clearLabel.textContent = t('topbar.clearChat');
  clearBtn.append(clearLabel);

  // ── ★ 2026-10-22（清单第 9 条）：圈选快捷键提示 + 当场录制 ──────────────────
  //
  // master 的原文：「在首页主对话右上角的功能按钮旁边添加圈选键提示，点击可以
  // 直接在这里录制快捷键」。放在「清除对话」左边（同一排），只在 `#/` 显示。
  //
  // ⚠ 为什么按钮上直接写键位：这个控件的全部意义就是让用户**一眼看到现在按哪个键**。
  //   收成一个图标的话，键位就只存在于悬停提示里 —— 而悬停提示要主动去发现。
  const hotkeyActions = document.createElement('div');
  hotkeyActions.className = 'topbar-actions';
  hotkeyActions.id = 'topbar-actions-hotkey';
  const hotkeyBtn = createHotkeyBtn();
  hotkeyBtn.id = 'topbar-hotkey-btn';
  hotkeyActions.appendChild(hotkeyBtn);
  const changeKey = document.createElement('label');
  changeKey.htmlFor = hotkeyBtn.id;
  changeKey.textContent = t('learn.changeKey');
  hotkeyActions.prepend(changeKey);
  const more = createIconBtn('more', t('panel.moreOps'));
  const menu = document.createElement('div');
  menu.className = 'topbar-menu';
  menu.id = 'topbar-menu';
  menu.hidden = true;
  more.setAttribute('aria-controls', menu.id);
  const guide = document.createElement('button');
  guide.type = 'button';
  guide.className = 'capture-guide';
  guide.setAttribute('aria-label', t('learn.capture'));
  const caption = document.createElement('span');
  caption.textContent = t('learn.capture');
  const shortcut = document.createElement('kbd');
  shortcut.textContent = currentHotkeyLabel();
  setIcon(guide, 'region');
  guide.append(caption, shortcut);
  const instructions = document.createElement('div');
  instructions.className = 'capture-instructions';
  instructions.hidden = true;
  instructions.id = 'capture-steps';
  guide.setAttribute('aria-controls', instructions.id);
  guide.setAttribute('aria-expanded', 'false');
  instructions.setAttribute('role', 'group');
  instructions.setAttribute('aria-label', t('learn.capture'));
  const begin = document.createElement('button');
  begin.type = 'button';
  begin.textContent = t('learn.startSelect');
  const cancel = document.createElement('button');
  cancel.type = 'button';
  cancel.textContent = t('graph.confirmModal.01');
  const closeGuide = () => {
    instructions.hidden = true;
    guide.setAttribute('aria-expanded', 'false');
  };
  cancel.onclick = () => { closeGuide(); guide.focus(); };
  let pendingSelection: number | undefined;
  const resetSelection = () => {
    pendingSelection = undefined;
    guide.classList.remove('selecting');
    caption.textContent = t('learn.capture');
    guide.disabled = false;
  };
  let endTimer: number | undefined;
  void listen<number>('kmp-selection-ended', ({ payload }) => {
    if (pendingSelection !== payload) return;
    window.clearTimeout(endTimer);
    resetSelection();
  }).catch(() => log('[topbar] selection events unavailable'));
  begin.onclick = async () => {
    if (guide.disabled) return;
    closeGuide();
    guide.disabled = true;
    const id = Date.now();
    pendingSelection = id;
    const ok = await invoke<boolean>('select_once', { id }).catch(() => false);
    if (pendingSelection !== id) return;
    if (!ok) {
      resetSelection();
      window.dispatchEvent(new CustomEvent('kmp-notice', { detail: t('learn.notReady', { key: hotkeyLabel }) }));
    } else if (guide.disabled) {
      guide.classList.add('selecting');
      caption.textContent = t('learn.selecting');
      endTimer = window.setTimeout(resetSelection, 61000);
    }
  };
  const toggleMenu = (open: boolean) => {
    menu.hidden = !open;
    more.setAttribute('aria-expanded', String(open));
    if (open) {
      closeGuide();
      if (!badgeIsAndroid && isMainChatRoute()) void loadRecorder().catch(err => log('[ui:hotkey] ' + err));
    }
  };
  guide.onclick = () => {
    if (!instructions.hidden) return closeGuide();
    toggleMenu(false);
    const title = document.createElement('strong');
    title.textContent = t('learn.capture');
    const detail = document.createElement('p');
    detail.textContent = badgeIsAndroid ? androidBadgeTitle() : t('learn.draw');
    instructions.replaceChildren(title, detail);
    if (!badgeIsAndroid) {
      const hint = document.createElement('p');
      hint.textContent = t('learn.hold', { key: hotkeyLabel });
      hint.className = 'capture-shortcut';
      instructions.append(hint, cancel, begin);
    }
    instructions.hidden = false;
    guide.setAttribute('aria-expanded', 'true');
    if (!badgeIsAndroid) cancel.focus();
  };
  window.addEventListener('kmp-capture-guide', () => {
    if (guide.isConnected && !guide.disabled) guide.click();
  });
  more.onclick = e => {
    toggleMenu(menu.hidden);
    if (!menu.hidden && !e.detail) (badgeIsAndroid ? clearBtn : hotkeyBtn).focus();
  };
  const closeOutside = (e: FocusEvent) => {
    const next = e.relatedTarget as Node | null;
    if (!next) return;
    if (!menu.contains(next) && !more.contains(next) && !recordingBtn) toggleMenu(false);
    if (!instructions.contains(next) && !guide.contains(next)) closeGuide();
  };
  bar.addEventListener('focusout', closeOutside);
  clearBtn.addEventListener('click', () => toggleMenu(false));
  document.addEventListener('pointerdown', (e) => {
    const target = e.target as Node;
    if (!menu.contains(target) && !more.contains(target) && !recordingBtn) toggleMenu(false);
    if (!guide.contains(target) && !instructions.contains(target)) {
      instructions.hidden = true;
      guide.setAttribute('aria-expanded', 'false');
    }
  });
  document.addEventListener('keydown', e => {
    if (e.isComposing || recordingBtn) return;
    if (e.key === 'Escape' && pendingSelection !== undefined) {
      void invoke('cancel_select_once', { id: pendingSelection }).catch(() => log('[topbar] cancel failed'));
      e.preventDefault();
      return;
    }
    if (!instructions.hidden && (e.key === 'Escape' || e.altKey || e.ctrlKey || e.metaKey)) {
      closeGuide();
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); guide.focus(); }
    }
    if (e.key === 'Escape' && !menu.hidden) {
      e.preventDefault();
      e.stopPropagation();
      toggleMenu(false);
      more.focus();
    }
  });

  bar.appendChild(left);
  // ⚠ 右侧的几组必须收在**一个容器**里：`.topbar` 是 `justify-content: space-between`
  //   ⇒ 直接把几组平铺会让卡片页的网格/列表被挤到**中间**。
  const rightActions = document.createElement('div');
  rightActions.className = 'topbar-right';
  const theme = document.createElement('button');
  theme.type = 'button';
  theme.className = 'icon-btn theme-switch';
  const paintTheme = () => {
    const dark = resolveTheme(appearancePrefs().theme) === 'dark';
    theme.title = t(dark ? 'settings.theme.light' : 'settings.theme.dark');
    theme.setAttribute('aria-label', theme.title);
    theme.innerHTML = '<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">' +
      (dark ? '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5"/>' :
        '<path d="M20.7 14A9 9 0 0 1 10 3.3 9 9 0 1 0 20.7 14Z"/>') + '</svg>';
  };
  subscribeAppearance(paintTheme);
  theme.onclick = () => {
    setAppearance({ theme: resolveTheme(appearancePrefs().theme) === 'dark' ? 'light' : 'dark' });
    void flushAppearance().catch(e => window.dispatchEvent(new CustomEvent('kmp-notice', {
      detail: t('settings.appearance.saveWarn', { e: String(e) }),
    })));
  };
  rightActions.appendChild(panelActions);
  menu.append(hotkeyActions, clearActions);
  rightActions.appendChild(defaultActions); // 路由相关（默认组）
  rightActions.appendChild(cardsActions);   // 路由相关（卡片组）
  bar.appendChild(rightActions);

  const updateLayout = () => {
    const cards = isCardsRoute();
    toggleMenu(false);
    instructions.hidden = true;
    guide.setAttribute('aria-expanded', 'false');
    paintTheme();
    shortcut.hidden = badgeIsAndroid;
    rightActions.prepend(guide);
    rightActions.append(theme, instructions);
    if (isMainChatRoute()) rightActions.append(more, menu);
    else {
      more.remove();
      menu.remove();
    }
    if (cards) {
      const useList = sessionStorage.getItem('kmp-cards-view') === 'list';
      for (const btn of [gridBtn, listBtn]) {
        const on = (btn === listBtn) === useList;
        btn.classList.toggle('active', on);
        btn.setAttribute('aria-pressed', String(on));
      }
    }
    // 徽章：图谱/卡片都不显示 —— 与改造前「记忆库两条 Tab 都不显示」保持一致
    const modulePage = cards || isGraphRoute();
    defaultActions.hidden = true;
    cardsActions.hidden = !cards;
    cardsActions.style.display = cards ? 'flex' : 'none';
    // 清除对话只属于主对话首页：别的页面上没有「这份对话」可清，
    // 留着就是一个点了只会弹「当前还没有对话内容」的假按钮。
    clearActions.style.display = isMainChatRoute() ? 'flex' : 'none';
    // 圈选键提示同理：只在首页出现（master 的原话是"首页主对话右上角"）
    // ★ 2026-10-22（平板适配）：平板上**整个不显示** —— 那里没有全局热键
    //   （`hotkey_stub.rs` 的 `parse_hotkey` 一律 Err），点「录制」只会弹一句
    //   「当前平台不支持全局热键」。留一颗只会报错的按钮就是假按钮。
    //   平台未探到时 `badgeIsAndroid` 仍是 false ⇒ 先按桌面画；探到之后
    //   `getPlatform()` 的回调会再调一次本函数把它收掉。
    hotkeyActions.style.display = (isMainChatRoute() && !badgeIsAndroid) ? 'flex' : 'none';
    badge.style.display = modulePage ? 'none' : 'inline-flex';
    syncTitle(title);
  };
  updateLayout();
  // 同 Sidebar：听「渲染完成」而不是 `hashchange`（归一化路径不发 hashchange）。
  window.addEventListener('kmp-route', updateLayout);

  listen<boolean>('armed-changed', (event) => {
    applyArmedState(event.payload);
  });

  // ★ 2026-10-22（清单第 9 条）：启动时读一次真实键位。
  //   ⚠ 必须容忍失败：读不到就保持初值（后端默认 Alt+1），**不许**因为一次失败就
  //   把提示清空 —— 空文案比"可能过时的文案"更糟（用户会以为键位没设置）。
  void readSettings()
    .then((s) => {
      const hk = s && typeof s.hotkey === 'string' ? s.hotkey : '';
      if (hk) setHotkeyLabel(hk);
    })
    .catch((e) => log('[ui:topbar] hotkey read failed, using default label: ' + String(e)));

  // 设置页改完键位后广播过来 → 顶栏立刻改口（不用等下次启动）
  window.addEventListener(HOTKEY_CHANGED_EVENT, (e) => {
    const detail = (e as CustomEvent<string>).detail;
    if (typeof detail === 'string') setHotkeyLabel(detail);
  });

  return bar;
}

/** 顶栏按钮是否可见/可用（自检用；避免自检去猜 DOM 结构）。 */
export function getHotkeyButton(): HTMLButtonElement | null {
  return (document.getElementById('topbar-hotkey-btn') as HTMLButtonElement | null) ?? null;
}

export function getBadgeElements(): HTMLElement[] {
  return badges.slice();
}

export function updateTopBarTitle(label: string) {
  const el = document.getElementById('topbar-page-title');
  if (el) el.textContent = label;
}
