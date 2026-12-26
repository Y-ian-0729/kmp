import { studyCardSource } from './study/ipc';
import '../recall.css';
import { t } from './locale';
import { confirmCardLeave } from './card-draft';
import { closeCardDetail, openCardDetailByCode } from './components/card-lookup';

function notice(key: string) {
  window.dispatchEvent(new CustomEvent('kmp-notice', { detail: t(key) }));
}

export async function openSavedCard(code: string): Promise<void> {
  const host = document.getElementById('app-content');
  if (!host || !await confirmCardLeave()) return;
  if (!await openCardDetailByCode(host, code)) notice('learn.missing');
}

// Preserve the return route only in this window. A direct navigation ends the trip.
const trail: { from: string; to: string; code: string }[] = [];

function visit(code: string, to: string): void {
  const host = document.getElementById('app-content');
  if (!host || !code || location.hash === to) return;
  const from = location.hash || '#/';
  void confirmCardLeave().then(ok => {
    if (!ok || (location.hash || '#/') !== from) return;
    closeCardDetail(host);
    if (trail[trail.length - 1]?.to !== from) trail.length = 0;
    trail.push({ from, to, code });
    location.hash = to;
  });
}

export function resumeLinkedCard(route: string): void {
  const origin = trail[trail.length - 1];
  if (!origin || route === origin.to) return;
  const { from, code } = origin;
  if (route !== from) {
    trail.length = 0;
    return;
  }
  trail.pop();
  void openSavedCard(code);
}

export function locateInGraph(code: string): void {
  visit(code, '#/graph?focus=' + encodeURIComponent(code));
}

export function backToLinkedCard(): boolean {
  if (location.hash !== trail[trail.length - 1]?.to) return false;
  history.back();
  return true;
}

export async function hasSource(code: string): Promise<boolean> {
  if (!code) return false;
  try {
    return !!await studyCardSource(code);
  } catch {
    return false;
  }
}

export async function returnToSource(code: string): Promise<void> {
  const start = location.href;
  const hit = await studyCardSource(code).catch(() => null);
  if (location.href !== start) return;
  if (!hit) return notice('learn.noSource');
  const [doc, page, lastPage] = hit;
  const query = new URLSearchParams({ doc, hitPage: String(page), preview: String(lastPage) });
  visit(code, '#/study/read?' + query);
}

/** Local active recall. Never send the draft, score an answer, or reschedule a word. */
export function practiceRecall(question: string, answer: string): void {
  if (document.querySelector('.recall-dialog')) return;
  const dialog = document.createElement('dialog');
  dialog.className = 'recall-dialog';
  dialog.setAttribute('aria-labelledby', 'recall-title');
  const title = document.createElement('h2');
  title.id = 'recall-title';
  title.textContent = t('learn.quiz');
  const prompt = document.createElement('p');
  prompt.textContent = question.trim() || t('learn.question');
  const draft = document.createElement('textarea');
  draft.rows = 4;
  draft.placeholder = t('learn.think');
  draft.setAttribute('aria-label', draft.placeholder);
  const reference = document.createElement('div');
  reference.className = 'recall-answer';
  reference.hidden = true;
  reference.tabIndex = 0;
  const note = document.createElement('small');
  note.textContent = t('learn.local');
  const actions = document.createElement('footer');
  function action(key: string, click: () => void) {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = t(key);
    button.onclick = click;
    actions.append(button);
    return button;
  }
  action('learn.exit', () => dialog.close());
  const retry = action('learn.retry', () => {
    retry.hidden = reference.hidden = true;
    reference.textContent = '';
    draft.value = '';
    reveal.textContent = t('learn.reveal');
    draft.focus();
  });
  retry.hidden = true;
  const reveal = action('learn.reveal', () => {
    if (!reference.hidden) return dialog.close();
    reference.textContent = answer;
    reference.hidden = retry.hidden = false;
    reveal.textContent = t('learn.done');
    reference.focus();
  });
  dialog.append(title, prompt, draft, reference, note, actions);
  dialog.addEventListener('keydown', e => e.stopPropagation());
  dialog.addEventListener('close', () => dialog.remove(), { once: true });
  document.body.append(dialog);
  dialog.showModal();
  draft.focus();
}
