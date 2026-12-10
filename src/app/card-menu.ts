// 知识卡片的「右键菜单动作」—— 编辑 / 删除。
//
// 为什么单独一个模块：卡片出现在多个页面（卡片列表、仪表盘最近卡片……），
// 菜单与两个对话框若各页各写一份，必然出现"某页能删、某页只能看"的割裂。
// 这里对外只暴露 `attachCardMenu(el, ref, onChanged)`，页面不需要知道后端命令名。
//
// ⚠ 删除走**三段式**（预演 → 报告 → 确认），这不是流程洁癖：
//   `conversation_session.root_knowledge_id` 是 ON DELETE CASCADE，
//   删 1 行 knowledge = 连带删掉整条会话及其全部消息。必须先让用户看见"要删什么"。
//
// ★ 2026-10-22（master 清单第 7 条后半）：删掉「⚠ 这张卡还挂着 N 条会话、M 条消息」
//   那条红字警告与它的勾选框。理由 —— master 的原话是「直接确认删除就行」。那条警告
//   真正的问题不是"提醒"，而是它把一次普通删除变成了**必须先读懂一段红字、再手动勾一个
//   框**才能完成的操作：卡片页每删一张都要走一遍，而卡片本身是可恢复的（.md 会先备份）。
//   现在只有「预演清单 + 确认」两步，与界面上其它删除一致。
//   ⚠ 连带删会话这个事实**仍然存在**，只是不再在每次删除时拦一次；它被写进了下面
//     `openModal` 的 `desc`，作为一句话提示保留。

import { invoke } from "@tauri-apps/api/core";
import { log as log } from "./log";
import { showContextMenu } from "./components/ContextMenu";
import { errText, t } from "./locale";

export interface CardRef {
  path: string;
  title: string;
  /** 卡片编号（文件名 stem），仅用于文案 */
  name?: string;
  /**
   * 这是**语言卡**（`_lang/` 下的卡）。
   *
   * ★ 2026-12-10（语言卡进卡片区）：语言卡不能走「编辑」那条路 ——
   *   `openCardEditor` 用 `get_card` 取正文、用 `card_save` 原样写回，
   *   而语言卡的正文里有一整块 ```` ```json ```` **数据块才是真源**
   *   （`lang::store::read_card` 只认它）。用户改了标题/正文之后：
   *     · 改标题 → frontmatter `title` 变了，但 JSON 里的 `headword` 没变 ⇒ 卡面与数据不一致；
   *     · 误删/误改 JSON → 这张卡在卡片区直接读不出来（`list_rows` 会跳过它）。
   *   而语言卡真正的编辑入口是「重新生成」（在语言面板里重查一遍），
   *   不是手改 Markdown。所以这里**只留删除**，不给一个会毁数据的按钮。
   */
  lang?: boolean;
}

/** `card_delete_preview` 的返回。字段名与后端 json 一一对应（无 rename_all）。 */
interface DeletePreview {
  name: string;
  title: string;
  code: string;
  path: string;
  knowledge_id: number | null;
  has_children: boolean;
  child_count: number;
  sessions: number;
  messages: number;
  bytes: number;
}

interface CardDetailData {
  name: string;
  path: string;
  frontmatter: Record<string, unknown>;
  body: string;
}

// ─────────────────────────────────────────────────────────────
// 轻量 UI：toast + 模态
// ─────────────────────────────────────────────────────────────

/** 会话级提示。不阻塞、自动消失 —— 保存/删除的结果必须**说出来**，否则用户不知道成没成。 */
export function cardToast(msg: string, kind: 'ok' | 'err' = 'ok'): void {
  const el = document.createElement('div');
  el.className = `kmp-toast is-${kind}`;
  el.setAttribute('role', 'status');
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
  const mask = document.createElement('div');
  mask.className = 'kmp-modal-mask';

  const panel = document.createElement('div');
  panel.className = 'kmp-modal';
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
    document.removeEventListener('keydown', onKey, true);
    mask.remove();
    opts.onClose?.();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape' && !busy) {
      e.preventDefault();
      e.stopPropagation();
      close();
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
    if (e.target === mask && !busy) close();
  });
  document.body.appendChild(mask);
  document.addEventListener('keydown', onKey, true);

  // 首焦点：优先输入控件，其次首个按钮
  const first =
    bd.querySelector<HTMLElement>('input, textarea') ?? ft.querySelector<HTMLElement>('button');
  first?.focus();

  return { close };
}

// ─────────────────────────────────────────────────────────────
// 编辑
// ─────────────────────────────────────────────────────────────

/**
 * 打开编辑器。
 *
 * 只改两样：frontmatter `title` 与本文件正文。**不重命名文件** ——
 * 文件名是历史锚点，改名会断掉 DB / 图谱 / 锚点里的路径引用。
 */
export async function openCardEditor(ref: CardRef, onChanged?: () => void): Promise<void> {
  let data: CardDetailData;
  try {
    data = await invoke<CardDetailData>('get_card', { cardPath: ref.path });
  } catch (e) {
    log(`[card-menu] 编辑打开失败 ${ref.path}: ${String(e)}`);
    cardToast(t('cardmenu.openCardEditor.01', { e: errText(e) }), 'err');
    return;
  }
  const fmTitle = data.frontmatter['title'];
  const title0 = typeof fmTitle === 'string' ? fmTitle : ref.title || '';

  const wrap = document.createElement('div');
  wrap.className = 'kmp-field-stack';

  const tLabel = document.createElement('label');
  tLabel.className = 'kmp-field__label';
  tLabel.textContent = t('cardmenu.openCardEditor.02');
  tLabel.htmlFor = 'kmp-card-title';
  const tInput = document.createElement('input');
  tInput.id = 'kmp-card-title';
  tInput.className = 'kmp-field__input';
  tInput.type = 'text';
  tInput.value = title0;
  tInput.placeholder = t('cardmenu.openCardEditor.03');

  const bLabel = document.createElement('label');
  bLabel.className = 'kmp-field__label';
  bLabel.textContent = t('cardmenu.openCardEditor.04');
  bLabel.htmlFor = 'kmp-card-body';
  const bArea = document.createElement('textarea');
  bArea.id = 'kmp-card-body';
  bArea.className = 'kmp-field__textarea';
  bArea.rows = 16;
  bArea.spellcheck = false;
  bArea.value = data.body ?? '';

  const hint = document.createElement('div');
  hint.className = 'kmp-field__hint';
  hint.textContent = t('cardmenu.openCardEditor.05', { name: data.name });

  wrap.appendChild(tLabel);
  wrap.appendChild(tInput);
  wrap.appendChild(bLabel);
  wrap.appendChild(bArea);
  wrap.appendChild(hint);

  openModal({
    title: t('cardmenu.openCardEditor.06'),
    desc: t('cardmenu.openCardEditor.07'),
    content: wrap,
    actions: [
      { label: t('cardmenu.openCardEditor.08'), run: () => true },
      {
        label: t('cardmenu.openCardEditor.09'),
        primary: true,
        run: async () => {
          const nextTitle = tInput.value.trim();
          if (!nextTitle) {
            cardToast(t('cardmenu.openCardEditor.10'), 'err');
            tInput.focus();
            return false;
          }
          try {
            await invoke('card_save', {
              cardPath: ref.path,
              title: nextTitle,
              body: bArea.value,
            });
            cardToast(t('cardmenu.openCardEditor.11'));
            log(`[card-menu] saved path=${ref.path}`);
            onChanged?.();
          } catch (e) {
            log(`[card-menu] 保存失败 ${ref.path}: ${String(e)}`);
            cardToast(t('cardmenu.openCardEditor.12', { e: errText(e) }), 'err');
            return false;
          }
        },
      },
    ],
  });
}

// ─────────────────────────────────────────────────────────────
// 删除（三段式）
// ─────────────────────────────────────────────────────────────

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

export async function openCardDelete(ref: CardRef, onChanged?: () => void): Promise<void> {
  let pv: DeletePreview;
  try {
    pv = await invoke<DeletePreview>('card_delete_preview', { cardPath: ref.path });
  } catch (e) {
    log(`[card-menu] 删除预演失败 ${ref.path}: ${String(e)}`);
    cardToast(t('cardmenu.openCardDelete.01', { e: errText(e) }), 'err');
    return;
  }

  const wrap = document.createElement('div');
  wrap.className = 'kmp-field-stack';

  const rows: Array<[string, string]> = [
    [t('cardmenu.rows.01'), pv.title || pv.name],
    [t('cardmenu.rows.02'), `${pv.name}.md · ${fmtBytes(pv.bytes)}`],
  ];
  if (pv.knowledge_id != null) {
    rows.push([t('cardmenu.openCardDelete.02'), `#${pv.knowledge_id}${pv.code ? ` · code ${pv.code}` : ''}`]);
  } else {
    rows.push([t('cardmenu.openCardDelete.03'), t('cardmenu.openCardDelete.04')]);
  }
  if (pv.child_count > 0) rows.push([t('cardmenu.openCardDelete.05'), t('cardmenu.openCardDelete.06', { child_count: pv.child_count })]);

  const dl = document.createElement('div');
  dl.className = 'kmp-kv';
  for (const [k, v] of rows) {
    const kk = document.createElement('div');
    kk.className = 'kmp-kv__k';
    kk.textContent = k;
    const vv = document.createElement('div');
    vv.className = 'kmp-kv__v';
    vv.textContent = v;
    dl.appendChild(kk);
    dl.appendChild(vv);
  }
  wrap.appendChild(dl);

  const destructive = pv.sessions > 0 || pv.messages > 0;
  // 2026-10-22（master 清单第 7 条）：红字警告 + 勾选框已删，改为一句**不拦人**的灰字说明。
  // 会话/消息的条数仍然摆出来（它在上面的 `.kmp-kv` 清单里本来就有"会话"这一项），
  // 但不再要求用户先勾一个框才能点确认。
  if (destructive) {
    const hint = document.createElement('div');
    hint.className = 'kmp-field__hint';
    hint.textContent =
      t('cardmenu.openCardDelete.07', { sessions: pv.sessions, messages: pv.messages }) +
      t('cardmenu.openCardDelete.08');
    wrap.appendChild(hint);
  } else {
    const ok = document.createElement('div');
    ok.className = 'kmp-field__hint';
    ok.textContent = t('cardmenu.openCardDelete.09');
    wrap.appendChild(ok);
  }

  openModal({
    title: t('cardmenu.openCardDelete.10'),
    desc: t('cardmenu.openCardDelete.11'),
    content: wrap,
    actions: [
      { label: t('cardmenu.openCardDelete.12'), run: () => true },
      {
        label: t('cardmenu.openCardDelete.13'),
        danger: true,
        run: async () => {
          try {
            // cascade=false：下级卡片上提一层而不是一起删 —— 删一张卡不该顺手带走它下面的一串
            const r = await invoke<{
              db_deleted: boolean;
              db_error: string;
              had_row: boolean;
              backup: string;
            }>('card_delete', { cardPath: ref.path, cascade: false });
            if (r.db_deleted) {
              cardToast(t('cardmenu.openCardDelete.14'));
            } else if (r.db_error) {
              // 文件已删、库记录没删掉 —— 必须说出来，否则用户以为是"删干净了"
              cardToast(t('cardmenu.openCardDelete.15', { db_error: r.db_error }), 'err');
            } else if (r.had_row === false) {
              // 这张卡从来没落过库：正常情况，不是失败
              cardToast(t('cardmenu.openCardDelete.16'));
            } else {
              cardToast(t('cardmenu.openCardDelete.17'));
            }
            log(`[card-menu] deleted path=${ref.path} db=${r.db_deleted} backup=${r.backup}`);
            onChanged?.();
          } catch (e) {
            log(`[card-menu] 删除失败 ${ref.path}: ${String(e)}`);
            cardToast(t('cardmenu.openCardDelete.18', { e: errText(e) }), 'err');
            return false;
          }
        },
      },
    ],
  });
}

// ─────────────────────────────────────────────────────────────
// 批量删除（master 清单第 7 条前半：批量管理）
// ─────────────────────────────────────────────────────────────

/**
 * 批量删除一批卡片。
 *
 * 设计取舍三条：
 *
 * ① **一条一条删，不并发**。`card_delete` 内部要「备份文件 → 删 .md → 删库记录」，
 *    并发跑会让备份目录里出现同名备份（备份名带时间戳，同毫秒撞车），
 *    而且中途失败时"哪几张删掉了"变得说不清。串行慢一点，但每一步都可追踪。
 *
 * ② **中途失败不中断**，把失败的那几张列出来给用户。理由：删到第 7 张时因为文件被别的
 *    程序占用而失败，如果直接抛错退出，前 6 张删了、后 3 张没删，而用户看到的是一个
 *    错误弹窗 —— 他不知道到底删了几张。现在逐张记录，最后一次性汇报。
 *
 * ③ **不做「全选危险」的二次确认**。master 清单第 7 条明确要求"直接确认删除就行"，
 *    单张与批量统一：列出清单 → 点确认 → 删。真正的保护是"文件会先备份"。
 *
 * 返回实际删除成功的张数（调用方据此决定要不要刷新列表）。
 */
export async function openCardBatchDelete(
  refs: CardRef[],
  onChanged?: () => void
): Promise<void> {
  if (refs.length === 0) {
    cardToast(t('cardmenu.openCardBatchDelete.01'), 'err');
    return;
  }

  const wrap = document.createElement('div');
  wrap.className = 'kmp-field-stack';

  const list = document.createElement('div');
  list.className = 'kmp-batch-list';
  // 只列前 12 张：其余用一句"…还有 N 张"带过。
  // 为什么不全列：50 张卡会把对话框撑到屏幕外，而用户在这个框里真正要确认的
  // 只是"是不是这批"，不是逐张读标题。
  const HEAD = 12;
  for (const r of refs.slice(0, HEAD)) {
    const row = document.createElement('div');
    row.className = 'kmp-batch-list__item';
    row.textContent = r.title || r.name || r.path;
    list.appendChild(row);
  }
  if (refs.length > HEAD) {
    const more = document.createElement('div');
    more.className = 'kmp-batch-list__more';
    more.textContent = t('cardmenu.openCardBatchDelete.02', { p1: refs.length - HEAD });
    list.appendChild(more);
  }
  wrap.appendChild(list);

  const hint = document.createElement('div');
  hint.className = 'kmp-field__hint';
  hint.textContent = t('cardmenu.openCardBatchDelete.03', { length: refs.length });
  wrap.appendChild(hint);

  openModal({
    title: t('cardmenu.openCardBatchDelete.04', { length: refs.length }),
    desc: t('cardmenu.openCardBatchDelete.05'),
    content: wrap,
    actions: [
      { label: t('cardmenu.openCardBatchDelete.06'), run: () => true },
      {
        label: t('cardmenu.openCardBatchDelete.07', { length: refs.length }),
        danger: true,
        run: async () => {
          const failed: string[] = [];
          let ok = 0;
          for (const r of refs) {
            try {
              await invoke('card_delete', { cardPath: r.path, cascade: false });
              ok += 1;
            } catch (e) {
              log(`[card-menu] 批量删除失败 ${r.path}: ${String(e)}`);
              failed.push(
                t('cardmenu.bulkRemove.07', { name: r.title || r.name || r.path, err: errText(e) }),
              );
            }
          }
          if (failed.length === 0) {
            cardToast(t('cardmenu.openCardBatchDelete.08', { ok: ok }));
          } else {
            // 部分失败必须说清楚"成了几张、败了几张"，否则用户以为全成了
            cardToast(t('cardmenu.openCardBatchDelete.09', { ok: ok, length: failed.length }), 'err');
            log(`[card-menu] 批量删除失败明细: ${failed.join(' | ')}`);
          }
          onChanged?.();
        },
      },
    ],
  });
}

// ─────────────────────────────────────────────────────────────
// 挂载
// ─────────────────────────────────────────────────────────────

/**
 * 给一张卡片元素挂右键菜单。
 *
 * `onChanged` 在编辑/删除成功后调用 —— 页面自己决定怎么刷新（重拉列表、关详情……）。
 * 不在这里直接刷新：卡片可能出现在多个页面，刷新逻辑属于页面。
 *
 * ── 2026-10-22（平板适配）：补一条**长按 0.5 秒**的通路 ─────────────────────
 * 原来只挂 `contextmenu`（= 桌面右键）。平板上没有右键：长按在 WebView 里可能
 * 什么都不派发，也可能触发文字选择 —— 结果就是"单卡编辑 / 删除在平板上没有入口"
 * （批量删除还有工具栏按钮，单卡没有）。master 拍板：长按 0.5 秒弹同一个菜单。
 *
 * 实现要点（每条都对应一个真踩过的坑）：
 *   · 只认 `pointerType === 'touch'`：鼠标长按不该弹菜单（鼠标有自己的右键），
 *     否则桌面按住不放也会冒菜单。
 *   · 手指移动超过 `LONG_PRESS_MOVE_PX` 就取消 —— 那是在滚动列表，不是长按。
 *   · `pointerup` / `pointercancel` / `pointerleave` 都要清定时器，否则手指抬起后
 *     半秒还冒出一个菜单（"幽灵菜单"）。
 *   · 弹出后 `preventDefault()` 并 `stopPropagation()`，同时置 `suppressCtxUntil`：
 *     部分 WebView 长按也会派发 `contextmenu`，不去重会**同时弹两个菜单**。
 *   · 长按成功还要**吃掉紧接着的那次 click**：手指抬起后浏览器照样派发 click，
 *     而卡片自己的 click 是"打开详情" ⇒ 不去重就会「菜单和详情面板同时冒出来」。
 *     用捕获阶段的监听把这一次 click 拦在前面的点击处理器之前。
 */
const LONG_PRESS_MS = 500;
const LONG_PRESS_MOVE_PX = 12;

export function attachCardMenu(el: HTMLElement, ref: CardRef, onChanged?: () => void): void {
  // 长按弹出后的一小段时间里，忽略随后到来的 contextmenu / click（同一个手势的派生事件）。
  let suppressCtxUntil = 0;
  let suppressClickUntil = 0;

  const openMenuAt = (x: number, y: number) => {
    // ★ 2026-12-10：语言卡只给「删除」——「编辑」会把 JSON 数据块当普通正文回写
    //   （详见 `CardRef.lang` 那段）。菜单里少一项，用户顶多觉得"编辑在别处"；
    //   多一项则可能把卡改成读不出来。
    if (ref.lang) {
      showContextMenu(x, y, [
        { label: t('cardmenu.openMenuAt.02'), danger: true, onSelect: () => void openCardDelete(ref, onChanged) },
      ]);
      return;
    }
    showContextMenu(x, y, [
      { label: t('cardmenu.openMenuAt.01'), onSelect: () => void openCardEditor(ref, onChanged) },
      { label: t('cardmenu.openMenuAt.02'), danger: true, onSelect: () => void openCardDelete(ref, onChanged) },
    ]);
  };

  // 捕获阶段：长按后的那一次 click 不许传到卡片自己的"打开详情"。
  el.addEventListener(
    'click',
    (e) => {
      if (Date.now() < suppressClickUntil) {
        e.preventDefault();
        e.stopPropagation();
      }
    },
    true
  );

  el.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    e.stopPropagation();
    if (Date.now() < suppressCtxUntil) return;
    openMenuAt(e.clientX, e.clientY);
  });

  let timer: number | null = null;
  let startX = 0;
  let startY = 0;

  const cancel = () => {
    if (timer !== null) {
      window.clearTimeout(timer);
      timer = null;
    }
  };

  el.addEventListener('pointerdown', (e) => {
    if (e.pointerType !== 'touch') return;
    cancel();
    startX = e.clientX;
    startY = e.clientY;
    timer = window.setTimeout(() => {
      timer = null;
      // 长按成功：先把随后可能到来的 contextmenu / click 静音，再弹菜单。
      suppressCtxUntil = Date.now() + 800;
      suppressClickUntil = Date.now() + 800;
      openMenuAt(startX, startY);
    }, LONG_PRESS_MS);
  });
  el.addEventListener('pointermove', (e) => {
    if (timer === null) return;
    if (Math.abs(e.clientX - startX) > LONG_PRESS_MOVE_PX || Math.abs(e.clientY - startY) > LONG_PRESS_MOVE_PX) {
      cancel();
    }
  });
  el.addEventListener('pointerup', cancel);
  el.addEventListener('pointercancel', cancel);
  el.addEventListener('pointerleave', cancel);
}
