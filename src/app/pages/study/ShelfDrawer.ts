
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
import { errText, t } from "../../locale";

/** 单选行的描述：`value` 是存储值，`text` 是显示文案。 */
interface Opt<T extends string> {
  value: T;
  text: string;
}

// ⚠ 全部是**函数**而不是模块级常量：模块级常量在 import 那一刻求值，
// 那时 loadLocale() 还没跑完，	() 只能拿到中文。抽屉里会出现
// 「标题是 Settings、单选项还是 分组 / 无」的半截状态。理由同
// shelf-view.ts::shelfFilterLabel、Settings.ts::searchPrivacyNotice()。
function groupOpts(): Opt<ShelfSettings['group']>[] {
  return [
    { value: 'group', text: t('shelfd.GROUP_OPTS.01') },
    { value: 'none', text: t('shelfd.GROUP_OPTS.02') },
  ];
}

function sortOpts(): Opt<ShelfSettings['sort']>[] {
  return [
    { value: 'added', text: t('shelfd.SORT_OPTS.01') },
    { value: 'read', text: t('shelfd.SORT_OPTS.02') },
    { value: 'name', text: t('shelfd.SORT_OPTS.03') },
    { value: 'size', text: t('shelfd.SORT_OPTS.04') },
    { value: 'pages', text: t('shelfd.SORT_OPTS.05') },
  ];
}

function dirOpts(): Opt<ShelfSettings['dir']>[] {
  return [
    { value: 'desc', text: t('shelfd.DIR_OPTS.01') },
    { value: 'asc', text: t('shelfd.DIR_OPTS.02') },
  ];
}

function sizeOpts(): Opt<ShelfSettings['size']>[] {
  return [
    { value: 's', text: t('shelfd.SIZE_OPTS.01') },
    { value: 'm', text: t('shelfd.SIZE_OPTS.02') },
    { value: 'l', text: t('shelfd.SIZE_OPTS.03') },
  ];
}

function coverOpts(): Opt<ShelfSettings['cover']>[] {
  return [
    { value: 'auto', text: t('shelfd.COVER_OPTS.01') },
    { value: 'first', text: t('shelfd.COVER_OPTS.02') },
  ];
}
// ⚠ 这里**没有**「自定义」档，是故意的（2026-11-17 晚）。
//
// 「自定义」不是一个全局档位，而是**每本书各自**的一件事：在书架上右键封面
// 就能给那一本换图（平板长按）。做成全局下拉的一档，等于给一个"选了之后
// 还得逐本设置"的档位，用户选了它只会看到一屏毫无变化的封面 —— 那正是
// master 这次要修掉的"假功能"。
//
// 老存档里存着 `cover: 'custom'` 的：`shelf-prefs.ts` 的 `fromStored` 会把它
// 静默读成 `auto`；后端 `SHELF_COVERS` 仍然认这个词，所以读取老文件不会报错。

function progressOpts(): Opt<ShelfSettings['progress']>[] {
  return [
    { value: 'pages', text: t('shelfd.PROGRESS_OPTS.01') },
    { value: 'percent', text: t('shelfd.PROGRESS_OPTS.02') },
    { value: 'off', text: t('shelfd.PROGRESS_OPTS.03') },
  ];
}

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
    this.panel.setAttribute('aria-label', t('shelfd.top.01'));
    this.panel.setAttribute('role', 'dialog');
    this.panel.setAttribute('aria-modal', 'false');
    this.panel.hidden = true;

    this.build();

    this.host.appendChild(this.scrim);
    this.host.appendChild(this.panel);

    // 订阅设置变化：抽屉自己也要跟着回显（比如将来别的入口改了设置）
    this.offPrefs = subscribeShelfSettings((s) => this.paint(s));

    this.onKeydown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape' && this.openFlag && !ev.isComposing && !document.querySelector('dialog[open]')) {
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
      if (!this.openFlag || this.disposed) return;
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
    title.textContent = t('shelfd.build.01');
    head.appendChild(title);
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'icon-btn';
    close.title = t('shelfd.build.02');
    close.setAttribute('aria-label', t('shelfd.build.03'));
    close.appendChild(createIcon('close', 'icon'));
    close.addEventListener('click', () => this.close());
    head.appendChild(close);
    this.panel.appendChild(head);

    const body = document.createElement('div');
    body.className = 'shelf-drawer__body';

    body.appendChild(
      this.radioGroup('group', t('shelfd.build.04'), groupOpts(), [
        t('shelfd.build.05'),
        t('shelfd.build.06'),
      ]),
    );

    body.appendChild(
      this.radioGroup('sort', t('shelfd.build.07'), sortOpts(), [
        t('shelfd.build.08'),
      ]),
    );

    body.appendChild(this.radioGroup('dir', '', dirOpts(), []));
    body.appendChild(this.radioGroup('size', t('shelfd.build.09'), sizeOpts(), []));
    body.appendChild(
      this.radioGroup('cover', t('shelfd.build.10'), coverOpts(), [
        t('shelfd.build.11'),
        t('shelfd.build.12'),
        t('shelfd.build.13'),
      ]),
    );

    body.appendChild(
      this.radioGroup('progress', t('shelfd.build.14'), progressOpts(), [
        t('shelfd.build.15'),
        t('shelfd.build.16'),
      ]),
    );

    const switches = document.createElement('div');
    switches.className = 'shelf-field shelf-field--switches';
    switches.appendChild(
      this.switchRow('showBuiltin', t('shelfd.build.17'), t('shelfd.build.18')),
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
    row.addEventListener('keydown', ev => {
      if (ev.altKey || ev.ctrlKey || ev.metaKey || ev.isComposing) return;
      const index = btns.indexOf(ev.target as HTMLButtonElement);
      const step = ev.key === 'ArrowRight' || ev.key === 'ArrowDown' ? 1
        : ev.key === 'ArrowLeft' || ev.key === 'ArrowUp' ? -1 : 0;
      if (index < 0 || !step) return;
      ev.preventDefault();
      const next = btns[(index + step + btns.length) % btns.length];
      next.focus();
      next.click();
    });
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
    const ti = document.createElement('span');
    ti.className = 'shelf-switch-row__title';
    ti.textContent = title;
    const s = document.createElement('span');
    s.className = 'shelf-switch-row__sub';
    s.textContent = sub;
    texts.appendChild(ti);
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
        b.tabIndex = on ? 0 : -1;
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
  const msg = errText(e);
  log(`[ui:study] 书架设置保存失败 ${msg}`);
  return t('shelfd.drawerSaveError.01', { msg: msg });
}
