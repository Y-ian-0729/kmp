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
import { openModal, cardToast } from "./card-dialog";
import { confirmCardLeave, hasCardDraft, saveCardFile, watchCardDraft } from "./card-draft";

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
  backup_dir: string;
  bytes: number;
}

interface CardDetailData {
  name: string;
  path: string;
  frontmatter: Record<string, unknown>;
  body: string;
}

export { cardToast, openModal, type ModalAction, type ModalOpts } from './card-dialog';

export async function openCardEditor(ref: CardRef, onChanged?: () => void): Promise<void> {
  if (ref.lang || (hasCardDraft() && !(await confirmCardLeave()))) return;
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
  tInput.placeholder = t('cardmenu.openCardEditor.02');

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

  const error = document.createElement('div');
  error.className = 'detail-panel__err';
  error.setAttribute('role', 'alert');
  error.hidden = true;
  wrap.append(error);
  let saving = false;
  const save = async (): Promise<boolean> => {
    if (saving) return false;
    const title = tInput.value.trim();
    error.hidden = true;
    if (!title) {
      error.textContent = t('cardmenu.openCardEditor.10');
      error.hidden = false;
      tInput.focus();
      return false;
    }
    saving = tInput.readOnly = bArea.readOnly = true;
    try {
      if (!(await saveCardFile(data, title, bArea.value))) return false;
      cardToast(t('cardmenu.openCardEditor.11'));
      modal.close();
      onChanged?.();
      return true;
    } catch (e) {
      error.textContent = t('cardmenu.openCardEditor.12', { e: errText(e) });
      error.hidden = false;
      return false;
    } finally {
      saving = tInput.readOnly = bArea.readOnly = false;
    }
  };
  const dismiss = () => {
    if (saving) return;
    if (!hasCardDraft()) modal.close();
    else void confirmCardLeave();
  };
  const modal = openModal({
    title: t('cardmenu.openCardEditor.06'),
    desc: t('cardsUI.rawHint'),
    content: wrap,
    onDismiss: dismiss,
    onClose: () => unregister(),
    actions: [
      { label: t('cardmenu.openCardEditor.08'), run: () => { dismiss(); return false; } },
      { label: t('cardmenu.openCardEditor.09'), primary: true, run: save },
    ],
  });
  const unregister = watchCardDraft({
    owner: wrap, title: title0, save, discard: modal.close, saving: () => saving,
    dirty: () => saving || tInput.value !== title0 || bArea.value !== data.body,
  });
  wrap.addEventListener('keydown', event => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's' && !event.isComposing) {
      event.preventDefault();
      void save();
    }
  });
}

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

export async function openCardDelete(ref: CardRef, onChanged?: () => void): Promise<void> {
  if (hasCardDraft() && !(await confirmCardLeave())) return;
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
  if (pv.backup_dir) rows.push([t('cardsUI.backup'), pv.backup_dir]);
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
    desc: t('cardsUI.deleteHint'),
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
            window.dispatchEvent(new CustomEvent('kmp-card-changed', { detail: { path: ref.path, deleted: true } }));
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
  onChanged?: () => void,
  current: () => boolean = () => true,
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
  // Preview exactly the files selected. If any preview fails, do not
  // offer to delete a different or smaller set silently.
  const previews: DeletePreview[] = [];
  try {
    for (let i = 0; i < refs.length; i += 8) {
      if (!current()) return;
      previews.push(...await Promise.all(refs.slice(i, i + 8).map(r =>
        invoke<DeletePreview>('card_delete_preview', { cardPath: r.path }),
      )));
    }
  } catch (e) {
    cardToast(t('cardmenu.openCardDelete.01', { e: errText(e) }), 'err');
    return;
  }
  if (!current()) return;
  let sessions = 0;
  let messages = 0;
  let children = 0;
  for (const r of previews) {
    const row = document.createElement('div');
    row.className = 'kmp-batch-list__item';
    row.textContent = [r.title || r.name, r.name + '.md'].join(' · ');
    list.appendChild(row);
    sessions += r.sessions;
    messages += r.messages;
    children += r.child_count;
  }
  wrap.appendChild(list);
  for (const text of [
    children ? t('cardmenu.openCardDelete.06', { child_count: children }) : '',
    sessions || messages ? t('cardmenu.openCardDelete.07', { sessions, messages }) : '',
    t('cardmenu.openCardBatchDelete.03', { length: refs.length }),
    previews[0].backup_dir,
  ]) {
    if (!text) continue;
    const hint = document.createElement('div');
    hint.className = 'kmp-field__hint';
    hint.textContent = text;
    wrap.appendChild(hint);
  }
  openModal({
    title: t('cardmenu.openCardBatchDelete.04', { length: refs.length }),
    desc: t('cardsUI.deleteHint'),
    content: wrap,
    actions: [
      { label: t('cardmenu.openCardBatchDelete.06'), run: () => true },
      {
        label: t('cardmenu.openCardBatchDelete.07', { length: refs.length }),
        danger: true,
        run: async () => {
          if (!current()) return;
          const failed: string[] = [];
          let ok = 0;
          for (const r of refs) {
            try {
              const result = await invoke<{ db_error?: string }>('card_delete', { cardPath: r.path, cascade: false });
              if (result.db_error) {
                failed.push((r.title || r.path) + ' · ' + t('cardmenu.openCardDelete.15', { db_error: result.db_error }));
              } else ok += 1;
            } catch (e) {
              failed.push(t('cardmenu.bulkRemove.07', { name: r.title || r.name || r.path, err: errText(e) }));
            }
          }
          window.dispatchEvent(new CustomEvent('kmp-card-changed', { detail: { deleted: true } }));
          onChanged?.();
          if (!failed.length) {
            cardToast(t('cardmenu.openCardBatchDelete.08', { ok }));
            return;
          }
          const errors = document.createElement('div');
          for (const text of failed) {
            const item = document.createElement('p');
            item.textContent = text;
            errors.append(item);
          }
          openModal({
            title: t('cardmenu.openCardBatchDelete.09', { ok, length: failed.length }),
            content: errors,
            actions: [{ label: t('fcard.openFloatCard.03'), run: () => true }],
          });
        },
      },
    ],
  });
}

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
