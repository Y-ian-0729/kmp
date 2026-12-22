import { log } from './log';
import { errText, t } from './locale';
import './card-dialog.css';

export function cardToast(msg: string, kind: 'ok' | 'err' = 'ok'): void {
  const el = document.createElement('div');
  el.className = `kmp-toast is-${kind}`;
  el.setAttribute('role', kind === 'err' ? 'alert' : 'status');
  el.textContent = msg;
  document.body.appendChild(el);
  window.setTimeout(() => el.classList.add('is-out'), 2200);
  window.setTimeout(() => el.remove(), 2600);
}

export interface ModalAction {
  label: string;
  primary?: boolean;
  danger?: boolean;
  /** 返回 false 表示"别关"（例如校验失败） */
  run: () => void | boolean | Promise<void | boolean>;
}

export interface ModalOpts {
  title: string;
  desc?: string;
  content: HTMLElement;
  actions: ModalAction[];
  /** 无论怎么关掉（按钮 / 遮罩 / Esc）都会调一次。调用方靠它收尾，避免 Promise 永远不落地。 */
  onClose?: () => void;
  onDismiss?: () => void;
  compact?: boolean;
}

/**
 * 打开一个居中的站内弹窗（2026-11-12 起对外导出）。
 *
 * 为什么导出：图谱页原来用 `window.confirm` / `window.alert` 问
 * 「是否探寻 A 与 B 之间的联系」，那是系统弹窗 —— 白底、方块、跟应用长得完全不像，
 * 原话要求「要是在界面中间的符合 ui 主体的提示 modal」。
 * 站内这套 `.kmp-modal*` 样式本来就是全站在用的，直接复用它，别再造第二套。
 */
export function openModal(opts: ModalOpts): { close: () => void } {
  const previous = document.activeElement as HTMLElement | null;
  const mask = document.createElement('div');
  mask.className = 'kmp-modal-mask';

  const panel = document.createElement('div');
  panel.className = opts.compact ? 'kmp-modal card-confirm' : 'kmp-modal';
  panel.setAttribute('aria-label', opts.title);
  panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-modal', 'true');

  const hd = document.createElement('div');
  hd.className = 'kmp-modal__hd';
  const h = document.createElement('div');
  h.className = 'kmp-modal__title';
  h.textContent = opts.title;
  hd.appendChild(h);
  if (opts.desc) {
    const d = document.createElement('div');
    d.className = 'kmp-modal__desc';
    d.textContent = opts.desc;
    hd.appendChild(d);
  }

  const bd = document.createElement('div');
  bd.className = 'kmp-modal__bd';
  bd.appendChild(opts.content);

  const ft = document.createElement('div');
  ft.className = 'kmp-modal__ft';

  let busy = false;
  const close = () => {
    if (!mask.isConnected) return;
    window.removeEventListener('keydown', onKey, true);
    mask.remove();
    if (previous?.isConnected) previous.focus({ preventScroll: true });
    opts.onClose?.();
  };
  const onKey = (e: KeyboardEvent) => {
    const stack = document.querySelectorAll('.kmp-modal-mask');
    if (stack[stack.length - 1] !== mask || e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!busy) (opts.onDismiss ?? close)();
    } else if (e.key === 'Tab') {
      const controls = Array.from(panel.querySelectorAll<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), textarea:not(:disabled), select:not(:disabled), a[href], [tabindex="0"]',
      )).filter(el => !el.closest('[hidden]'));
      const first = controls[0];
      const last = controls[controls.length - 1];
      if (!panel.contains(document.activeElement) || document.activeElement === (e.shiftKey ? first : last)) {
        e.preventDefault();
        (e.shiftKey ? last : first)?.focus();
      }
    }
  };

  for (const a of opts.actions) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className =
      'kmp-modal__btn' + (a.primary ? ' is-primary' : '') + (a.danger ? ' is-danger' : '');
    b.textContent = a.label;
    b.addEventListener('click', () => {
      if (busy) return;
      void (async () => {
        busy = true;
        b.disabled = true;
        try {
          const keep = await a.run();
          if (keep !== false) close();
        } catch (e) {
 // ★ 2026-11-12（拍板的 F 项）：以前只有 finally 没有 catch
          //   ⇒ 按钮里的操作一旦抛错，异常从这段 async 里逃出去，变成
          //   "控制台里一条未处理错误 + 弹窗还开着 + 按钮又能点了"。
          //   用户看到的是「我点了，什么也没发生」，连失败都没被告知。
          //   现在：记日志 + 弹一条站内提示，弹窗**留着**（方便用户重试或改输入）。
          log(`[ui:modal] 操作「${a.label}」失败：${String(e)}`);
          cardToast(t('cardmenu.openModal.01', { e: errText(e) }), 'err');
        } finally {
          busy = false;
          b.disabled = false;
        }
      })();
    });
    ft.appendChild(b);
  }

  panel.appendChild(hd);
  panel.appendChild(bd);
  panel.appendChild(ft);
  mask.appendChild(panel);
  mask.addEventListener('pointerdown', (e) => {
    // 只有点遮罩本身才关（点面板内部不该关）
    if (e.target === mask && !busy) (opts.onDismiss ?? close)();
  });
  document.body.appendChild(mask);
  window.addEventListener('keydown', onKey, true);

  // 首焦点：优先输入控件，其次首个按钮
  const first =
    bd.querySelector<HTMLElement>('input, textarea') ?? ft.querySelector<HTMLElement>('button');
  first?.focus();

  return { close };
}
