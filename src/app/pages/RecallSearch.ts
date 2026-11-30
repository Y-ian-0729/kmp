// KMP 召回搜索页 #/recall（指令五十一 · Phase 3 · v1.3 §4.6）
// 单输入框 + 防抖 300ms → query_recall；结果 = 标题 + 命中片段高亮 + 来源链路。
// 空结果显式「无匹配卡片」。不实现联想展开/薄弱警示（薄弱体系 2026-09-27 下线）；「建议先补」已并入复习 Tab。

import { invoke } from "@tauri-apps/api/core";
import { setIcon } from "../icons";
import { staggerEnter } from "../stagger";
import { log as log } from "../log";

interface RecallHit {
  file: string;
  title: string;
  score: number;
  basis: string[];
  semantic_sim?: number | null;
  keyword_hits?: string[];
  same_window?: boolean;
  time_gap_min?: number | null;
}

interface RecallResult {
  hits: RecallHit[];
  total_candidates: number;
  semantic_available: boolean;
  degraded: string;
}

export class RecallSearch {
  private root: HTMLElement;
  private inputEl!: HTMLInputElement;
  private clearEl!: HTMLButtonElement;
  private debounceTimer: ReturnType<typeof setTimeout> | null = null;
  private resultEl!: HTMLElement;

  constructor(container: HTMLElement) {
    this.root = container;
    this.renderSkeleton();
    performance.mark('recall-page-load-start');
  }

  private renderSkeleton() {
    this.root.textContent = '';
    const page = document.createElement('div');
    page.className = 'page page-recall';

    // 输入框包一层定位容器：清除按钮绝对定位贴右缘（T41，与 CardList 同一颗按钮类）。
    const wrap = document.createElement('div');
    wrap.className = 'recall-input-wrap';

    const inputEl = document.createElement('input');
    inputEl.type = 'text';
    inputEl.setAttribute('aria-label', '检索关键词');
    inputEl.placeholder = '输入关键词，检索知识卡片（≥1 字触发）';
    inputEl.className = 'recall-input';
    inputEl.id = 'recall-input';
    // 平板键盘适配（T41）：搜索键盘 + 关首字母大写/拼写红线（桌面无感，只动输入形态）。
    inputEl.inputMode = 'search';
    inputEl.setAttribute('enterkeyhint', 'search');
    inputEl.setAttribute('autocapitalize', 'off');
    inputEl.spellcheck = false;
    inputEl.addEventListener('input', () => this.schedule());
    wrap.appendChild(inputEl);

    // 可点的「清除」（T41 · 与 CardList/SearchBar 同一 visual：复用 .card-toolbar__clear）。
    const clear = document.createElement('button');
    clear.type = 'button';
    clear.className = 'card-toolbar__clear';
    clear.setAttribute('aria-label', '清除搜索');
    clear.title = '清除搜索';
    setIcon(clear, 'close');
    clear.hidden = true;
    clear.addEventListener('click', () => {
      this.clearInput();
      inputEl.focus();
    });
    wrap.appendChild(clear);
    this.inputEl = inputEl;
    this.clearEl = clear;

    page.appendChild(wrap);

    const hint = document.createElement('div');
    hint.className = 'recall-hint';
    hint.textContent = '三路召回：语义 · 关键词 · 时间线';
    page.appendChild(hint);

    const result = document.createElement('div');
    result.className = 'recall-results';
    result.id = 'recall-results';
    page.appendChild(result);
    this.resultEl = result;

    this.root.appendChild(page);
  }

  private schedule() {
    this.syncClearVisible();
    if (this.debounceTimer) clearTimeout(this.debounceTimer);
    this.debounceTimer = setTimeout(() => void this.search(), 300);
  }

  /** 清空输入 + 回到初始提示 ——「清除」按钮的**唯一**实现（T41 单一出处）。 */
  private clearInput() {
    this.inputEl.value = '';
    // 程序置空不触发 input 事件 ⇒ 显式回到初始空态（等同"收起结果"）。
    this.renderEmpty('输入关键词后开始检索', true);
    this.syncClearVisible();
  }

  /** 「清除」按钮显隐：有内容才显示（与 CardList/SearchBar 同一口径，取 trim）。 */
  private syncClearVisible() {
    this.clearEl.hidden = this.inputEl.value.trim() === '';
  }

  private async search() {
    const input = this.root.querySelector<HTMLInputElement>('#recall-input');
    const text = (input?.value ?? '').trim();
    if (text.length === 0) {
      this.renderEmpty('输入关键词后开始检索', true);
      return;
    }
    this.renderLoading();
    try {
      const r = await invoke<RecallResult>('query_recall', {
        evidence: text,
        verdict: '',
        ts: Math.floor(Date.now() / 1000),
        windowLabel: null,
      });
      log(`[page:recall] query=${text} hits=${r.hits.length} degraded=${r.degraded}`);
      if (r.hits.length === 0) {
        this.renderEmpty('无匹配卡片', true);
        return;
      }
      this.renderResults(r);
    } catch (e) {
      console.error('[page:recall] query_recall 失败:', e);
      this.resultEl.textContent = '';
      const d = document.createElement('div');
      d.className = 'recall-empty recall-empty--err';
      d.textContent = '检索失败：' + String(e);
      this.resultEl.appendChild(d);
    }
  }

  private renderEmpty(msg: string, isNoMatch: boolean) {
    this.resultEl.textContent = '';
    const div = document.createElement('div');
    div.className = isNoMatch ? 'recall-empty' : 'recall-empty recall-empty--err';
    div.dataset.nomatch = isNoMatch ? 'true' : 'false';
    div.textContent = msg;
    this.resultEl.appendChild(div);
  }

  /** 骨架屏：query_recall 加载期间脉冲占位（不给旋转 spike）。同步应用 stagger→台阶入场。 */
  private renderLoading() {
    this.resultEl.textContent = '';
    const skels: HTMLElement[] = [];
    for (let i = 0; i < 3; i++) {
      const sk = document.createElement('div');
      sk.className = 'recall-item skel';
      sk.textContent = '…';
      this.resultEl.appendChild(sk);
      skels.push(sk);
    }
    staggerEnter(skels);
  }

  private renderResults(r: RecallResult) {
    this.resultEl.textContent = '';
    const degraded = r.degraded ? `<div class="recall-degraded">${r.degraded}</div>` : '';
    if (degraded) {
      const d = document.createElement('div');
      d.className = 'recall-degraded';
      d.textContent = r.degraded;
      this.resultEl.appendChild(d);
    }
    for (const h of r.hits) {
      const item = document.createElement('div');
      item.className = 'recall-item';
      item.dataset.file = h.file;

      const title = document.createElement('div');
      title.className = 'recall-item__title';
      title.textContent = h.title;
      item.appendChild(title);

      // 命中片段：来源链路（M3/M5/M6 由 backend basis 判断，不重写命中逻辑）
      const basis = h.basis ?? [];
      const basisStr = basis.length ? basis.join(' + ') : '关键词';
      const chain = document.createElement('div');
      chain.className = 'recall-item__chain';
      chain.textContent = `来源链路：${basisStr} · 相似度 ${h.semantic_sim != null ? h.semantic_sim.toFixed(3) : '—'} · 命中关键词 ${(h.keyword_hits ?? []).join('、') || '—'}`;
      item.appendChild(chain);

      const file = document.createElement('div');
      file.className = 'recall-item__file';
      file.textContent = h.file;
      item.appendChild(file);

      this.resultEl.appendChild(item);
    }
    staggerEnter(Array.from(this.resultEl.querySelectorAll<HTMLElement>('.recall-item')));
    this.markPageLoad();
  }

  /** 指令六十 · D1：首次结果 render 完成后打 measure */
  private markPageLoad() {
    performance.mark('recall-page-load-end');
    performance.measure('recall-page-load', 'recall-page-load-start', 'recall-page-load-end');
    const m = performance.getEntriesByName('recall-page-load').pop() as PerformanceMeasure | undefined;
    if (m) document.documentElement.dataset.pageLoadMs = m.duration.toFixed(0);
  }
}