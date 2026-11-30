
// KMP 学习区 · 书架设置抽屉（2026-11-11 · B8）
//
// ── 与原型 `#drawer` 的对应关系 ─────────────────────────────────────
// 原型 `D:\AI\Tools\KMP-shelf-demo\index.html` 第 1138-1238 行是这块：
// 右边滑出一个 360px 的抽屉，点遮罩或右上角叉号关闭。里面的 8 组控件
// （分类 / 排序 / 方向 / 卡片大小 / 封面来源 / 两个开关 / 阅读进度）
// 在这里一一对上 —— **只是把 DOM 手写成了 TS**，形态没改。
//
// ── 为什么不复用 `Settings.ts` 的 `FIELD_DEFS` ──────────────────────
// 那一套是"一个字段一行：标签 + 控件 + 保存按钮"的表单，适合
// judge_api_key 这种**需要单独确认**的东西。书架设置是"点了就生效"的
// 即时偏好，套上每行一个「保存」按钮 = 用户要连点八次才调完，
// 而且改完看不到效果（表单还没提交）。
//
// ── 关闭时对键盘的处理 ──────────────────────────────────────────────
// 打开时记下原来聚焦的元素，关闭时还回去 —— 否则焦点留在被移除的节点上，
// 下一次 Tab 会从文档开头重新走一遍（键盘用户最难受的那种体验）。
// Esc 关闭；遮罩点击关闭。不做焦点陷阱（这是一个非模态的偏好面板，
// 不锁手机号/密码，锁住 Tab 反而妨碍用户顺手去点一下书架看效果）。

import { createIcon } from '../../icons';
import { log } from '../../log';
import type { ShelfSettings } from './shelf-view';
import {
  flushShelfSettings,
  setShelfSettings,
  subscribeShelfSettings,
  type ShelfSettingsPatch,
} from '../../study/shelf-prefs';

/** 单选行的描述：`value` 是存储值，`text` 是显示文案。 */
interface Opt<T extends string> {
  value: T;
  text: string;
}

const GROUP_OPTS: Opt<ShelfSettings['group']>[] = [
  { value: 'group', text: '按分组' },
  { value: 'none', text: '不分组' },
];

const SORT_OPTS: Opt<ShelfSettings['sort']>[] = [
  { value: 'added', text: '导入时间' },
  { value: 'read', text: '最后阅读时间' },
  { value: 'name', text: '书名' },
  { value: 'size', text: '文件大小' },
  { value: 'pages', text: '页数' },
];

const DIR_OPTS: Opt<ShelfSettings['dir']>[] = [
  { value: 'desc', text: '倒序' },
  { value: 'asc', text: '正序' },
];

const SIZE_OPTS: Opt<ShelfSettings['size']>[] = [
  { value: 's', text: '小' },
  { value: 'm', text: '中' },
  { value: 'l', text: '大' },
];

const COVER_OPTS: Opt<ShelfSettings['cover']>[] = [
  { value: 'auto', text: '自动生成' },
  { value: 'first', text: '取首页' },
];
// ⚠ 这里**没有**「自定义」档，是故意的（2026-11-17 晚）。
//
// 「自定义」不是一个全局档位，而是**每本书各自**的一件事：在书架上右键封面
// 就能给那一本换图（平板长按）。做成全局下拉的一档，等于给一个"选了之后
// 还得逐本设置"的档位，用户选了它只会看到一屏毫无变化的封面 —— 那正是
// master 这次要修掉的"假功能"。
//
// 老存档里存着 `cover: 'custom'` 的：`shelf-prefs.ts` 的 `fromStored` 会把它
// 静默读成 `auto`；后端 `SHELF_COVERS` 仍然认这个词，所以读取老文件不会报错。

const PROGRESS_OPTS: Opt<ShelfSettings['progress']>[] = [
  { value: 'pages', text: '按页数' },
  { value: 'percent', text: '按百分比' },
  { value: 'off', text: '不显示' },
];

export interface ShelfDrawerHooks {
  /** 任何一次改动后回调（调用方用它重画书架）。不必自己再调 `setShelfSettings`。 */
  onChange?: (s: ShelfSettings) => void;
  /** 保存失败（写盘没好）时给用户的一句话。调用方负责显示。 */
  onError?: (msg: string) => void;
}

/**
 * 书架设置抽屉。一次创建，反复开合（`open()` / `close()`）。
 *
 * 生命周期：由 `Study` 在 `render()` 里 `new` 一次，`unmount()` 时 `dispose()`。
 * 抽屉本体虽然是 `position: fixed` 的，但**挂在页面的 `this.el` 里** ——
 * 路由切走时 `Router.cleanupPage` 调 `unmount()`，它会跟着一起拆，
 * 不会像"挂到 document.body 上的浮层"那样变成孤儿节点。
 */
export class ShelfDrawer {
  private host: HTMLElement;
  private hooks: ShelfDrawerHooks;
  /** 遮罩与抽屉本体。`open()` 之前都在 DOM 里但 `hidden`。 */
  private scrim: HTMLElement;
  private panel: HTMLElement;
  private openFlag = false;
  /** 打开前聚焦的元素（关闭时还焦点）。 */
  private restoreFocus: HTMLElement | null = null;
  private offPrefs: (() => void) | null = null;
  /** 所有单选组：key → 该组的按钮列表（用来切 `aria-checked` / `.is-on`）。 */
  private groups = new Map<keyof ShelfSettings, HTMLButtonElement[]>();
  /** 两个开关按钮。 */
  private toggles = new Map<keyof ShelfSettings, HTMLButtonElement>();
  private disposed = false;
  private onKeydown: (ev: KeyboardEvent) => void;

  constructor(host: HTMLElement, hooks: ShelfDrawerHooks = {}) {
    this.host = host;
    this.hooks = hooks;

    this.scrim = document.createElement('div');
    this.scrim.className = 'shelf-scrim';
    this.scrim.hidden = true;
    this.scrim.addEventListener('click', () => this.close());

    this.panel = document.createElement('aside');
    this.panel.className = 'shelf-drawer';
    this.panel.setAttribute('aria-label', '书架设置');
    this.panel.setAttribute('role', 'dialog');
    this.panel.setAttribute('aria-modal', 'false');
    this.panel.hidden = true;

    this.build();

    this.host.appendChild(this.scrim);
    this.host.appendChild(this.panel);

    // 订阅设置变化：抽屉自己也要跟着回显（比如将来别的入口改了设置）
    this.offPrefs = subscribeShelfSettings((s) => this.paint(s));

    this.onKeydown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape' && this.openFlag) {
        ev.stopPropagation();
        this.close();
      }
    };
    document.addEventListener('keydown', this.onKeydown);
  }

  get isOpen(): boolean {
    return this.openFlag;
  }

  open(): void {
    if (this.openFlag || this.disposed) return;
    this.openFlag = true;
    this.restoreFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.scrim.hidden = false;
    this.panel.hidden = false;
    // 下一帧加 class，让 CSS transition 真的跑起来（一次 display 变化 + 一次 transform
    // 在同一个帧里会被浏览器合并成"直接到位"，动画就没了）。
    requestAnimationFrame(() => {
      this.scrim.classList.add('shelf-scrim--on');
      this.panel.classList.add('shelf-drawer--on');
    });
    // 焦点移进抽屉：屏幕阅读器与键盘用户都要知道"现在在设置里"。
    this.panel.focus({ preventScroll: true });
  }

  close(): void {
    if (!this.openFlag || this.disposed) return;
    this.openFlag = false;
    this.scrim.classList.remove('shelf-scrim--on');
    this.panel.classList.remove('shelf-drawer--on');
    // 等过渡结束再 hidden（慢一点没关系，hidden 之后就不再吃鼠标事件）
    window.setTimeout(() => {
      if (this.disposed || this.openFlag) return;
      this.scrim.hidden = true;
      this.panel.hidden = true;
    }, 200);
    const back = this.restoreFocus;
    this.restoreFocus = null;
    if (back && document.contains(back)) back.focus({ preventScroll: true });
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.offPrefs?.();
    this.offPrefs = null;
    document.removeEventListener('keydown', this.onKeydown);
    this.scrim.remove();
    this.panel.remove();
    this.groups.clear();
    this.toggles.clear();
  }

  // ── 构建 DOM ──────────────────────────────────────────────────────

  private build(): void {
    this.panel.tabIndex = -1;

    const head = document.createElement('div');
    head.className = 'shelf-drawer__head';
    const title = document.createElement('h2');
    title.className = 'shelf-drawer__title';
    title.textContent = '书架设置';
    head.appendChild(title);
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'icon-btn';
    close.title = '关闭';
    close.setAttribute('aria-label', '关闭书架设置');
    close.appendChild(createIcon('close', 'icon'));
    close.addEventListener('click', () => this.close());
    head.appendChild(close);
    this.panel.appendChild(head);

    const body = document.createElement('div');
    body.className = 'shelf-drawer__body';

    body.appendChild(
      this.radioGroup('group', '分类', GROUP_OPTS, [
        '分组由你自己建：点顶栏「新建分组」，把书拖到分组上就归过去了。',
        '分组名随便起，删分组不会删书（书会回到「未分组」）。',
      ]),
    );

    body.appendChild(
      this.radioGroup('sort', '排序', SORT_OPTS, [
        '选「最后阅读时间」时：读过的按最近一次排开，从没读过的**恒在最后**，不会插到中间。',
      ]),
    );

    body.appendChild(this.radioGroup('dir', '', DIR_OPTS, []));
    body.appendChild(this.radioGroup('size', '卡片大小', SIZE_OPTS, []));
    body.appendChild(
      this.radioGroup('cover', '封面来源', COVER_OPTS, [
        '「自动生成」按文件名稳定选一组浅色纸感底纹，导入瞬间就有封面，不读文档内容。',
        '「取首页」要等 PDF 第一页渲染出来，取不到就用「自动生成」那张顶上。',
        '想给某一本单独换一张图：在书架上**右键它的封面**（平板长按），不用在这里改。',
      ]),
    );

    body.appendChild(
      this.radioGroup('progress', '阅读进度', PROGRESS_OPTS, [
        '封面底部一条细进度条。按页数显示「126 / 328 页」，按百分比显示「38%」。',
        '没读过的文档不画进度条。',
      ]),
    );

    const switches = document.createElement('div');
    switches.className = 'shelf-field shelf-field--switches';
    switches.appendChild(
      this.switchRow('showBuiltin', '显示「内置样例」', 'KMP 自带的示例文档，只读，清理它没有意义。'),
    );
    // 2026-11-19：「显示页数」这个开关**已删除**。
    // 它控制的只有卡片下方那行小字里的「699 页」，而那一整行已被方案 B 去掉
    // （master「我想要简单一点，现在过于繁琐了」）。开关留在界面上就是个空开关 ——
    // 拨来拨去屏幕没有任何变化，那是比"没有这个开关"更坏的事。
    // 设置项本身（`ShelfSettings.showPages`）保留在类型与读写里，
    // 只为兼容已经写进用户 settings.json 的旧值（多一个陌生键会让后端归一化时丢掉整组）。
    body.appendChild(switches);

    this.panel.appendChild(body);
  }

  /**
   * 一组单选（胶囊按钮，不用原生 radio）——
   *
   * 为什么不用 `<input type=radio>`：原生 radio 在深色/浅色与我们的令牌体系下
   * 需要重写一大堆伪元素，而且一组 5 个选项竖着排会占掉抽屉一半高度。
   * 胶囊按钮横排能一行放下「导入时间 / 最后阅读时间 / 书名 / 文件大小 / 页数」。
   * 无障碍由 `role="radiogroup"` + `role="radio"` + `aria-checked` 补齐。
   */
  private radioGroup<K extends keyof ShelfSettings>(
    key: K,
    label: string,
    opts: Opt<ShelfSettings[K] & string>[],
    hints: string[],
  ): HTMLElement {
    const field = document.createElement('div');
    field.className = 'shelf-field';

    if (label) {
      const lab = document.createElement('span');
      lab.className = 'shelf-field__label';
      lab.textContent = label;
      field.appendChild(lab);
    }

    const row = document.createElement('div');
    row.className = 'shelf-radios';
    row.setAttribute('role', 'radiogroup');
    if (label) row.setAttribute('aria-label', label);

    const btns: HTMLButtonElement[] = [];
    for (const o of opts) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'shelf-radio';
      b.dataset.value = o.value;
      b.textContent = o.text;
      b.setAttribute('role', 'radio');
      b.setAttribute('aria-checked', 'false');
      b.addEventListener('click', () => {
        this.apply({ [key]: o.value } as ShelfSettingsPatch);
      });
      row.appendChild(b);
      btns.push(b);
    }
    this.groups.set(key, btns);
    field.appendChild(row);

    for (const h of hints) {
      const p = document.createElement('span');
      p.className = 'shelf-field__hint';
      p.textContent = h;
      field.appendChild(p);
    }
    return field;
  }

  private switchRow(key: 'showBuiltin' | 'showPages', title: string, sub: string): HTMLElement {
    const row = document.createElement('div');
    row.className = 'shelf-switch-row';
    const texts = document.createElement('div');
    texts.className = 'shelf-switch-row__text';
    const t = document.createElement('span');
    t.className = 'shelf-switch-row__title';
    t.textContent = title;
    const s = document.createElement('span');
    s.className = 'shelf-switch-row__sub';
    s.textContent = sub;
    texts.appendChild(t);
    texts.appendChild(s);

    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'shelf-switch';
    btn.setAttribute('role', 'switch');
    btn.setAttribute('aria-checked', 'false');
    btn.setAttribute('aria-label', title);
    btn.addEventListener('click', () => {
      const on = btn.getAttribute('aria-checked') === 'true';
      this.apply({ [key]: !on } as ShelfSettingsPatch);
    });
    this.toggles.set(key, btn);

    row.appendChild(texts);
    row.appendChild(btn);
    return row;
  }

  // ── 应用与回显 ────────────────────────────────────────────────────

  /**
   * 一次改动：本地立即生效（`setShelfSettings` 内部会广播），
   * 保存失败时把错误交给调用方显示 —— 抽屉本身**不自己吞错**。
   */
  private apply(patch: ShelfSettingsPatch): void {
    const next = setShelfSettings(patch);
    this.paint(next);
    this.hooks.onChange?.(next);
    // 写盘是后台合并的（见 shelf-prefs.ts）：失败要在这里捞出来告诉用户，
    // 否则就是'我改了设置，看着生效了，下次开机全变回去了'。
    void flushShelfSettings().catch((e: unknown) => {
      this.hooks.onError?.(drawerSaveError(e));
    });
  }

  /** 把设置回显到控件上（首次打开、或别处改了设置时）。 */
  private paint(s: ShelfSettings): void {
    for (const [key, btns] of this.groups) {
      const cur = String(s[key]);
      for (const b of btns) {
        const on = b.dataset.value === cur;
        b.classList.toggle('is-on', on);
        b.setAttribute('aria-checked', on ? 'true' : 'false');
      }
    }
    for (const [key, btn] of this.toggles) {
      const on = s[key] === true;
      btn.classList.toggle('shelf-switch--on', on);
      btn.setAttribute('aria-checked', on ? 'true' : 'false');
    }
  }

  /** 首次打开前把当前设置回显一遍（构造时 `current` 可能还没从盘里读回来）。 */
  syncFrom(s: ShelfSettings): void {
    this.paint(s);
  }
}

/** 写盘失败时给用户看的一句话（`Study.setStatus` 用它）。 */
export function drawerSaveError(e: unknown): string {
  const msg = String(e);
  log(`[ui:study] 书架设置保存失败 ${msg}`);
  return `书架设置没能保存（本次调整只在当前窗口生效）：${msg}`;
}
