// KMP 学习区 · 正文搜索的数据层（批 3）
//
// ── 这一层存在的理由 ────────────────────────────────────────────────────
// 搜索框在**书架页**，结果要能点着跳进**阅读页**；中间还有"索引建没建好"
// 这件事要如实告诉用户。三件事都不该塞进 `Study.ts`（那个文件已经 1200 行，
// 而且它只该关心"书架怎么画"）。
//
// ── 三条硬规矩（都是踩过的坑）──────────────────────────────────────────
// ① **不许把失败说成"没找到"**：
//    搜不出来只有三种可能 —— 真没有、索引没建、后端报错。
//    前两种用户要做的事完全不同（换个词 vs 点"建索引"），第三种必须显示错误原文。
//    `indexedDocs === 0` 是"索引没建"的唯一依据，别拿 `hits.length === 0` 猜。
// ② **参数一律传文档路径**，doc_key 由后端换算。
//    2026-11-13 那个「路径冒充文档键」的 bug 就是这么来的。
// ③ **建索引可以慢，搜索不能慢**：
//    建索引是后台的事（一次几十到几百毫秒），搜索必须立刻返回。
//    所以 `ensureIndexed` 与 `searchBody` 分开，绝不把建索引塞进搜索路径。

import { errText } from "../locale";
import { log } from "../log";
import { studyDocsList, studySearch, studySearchIndex, studySearchIndexStatus } from "./ipc";
import type { SearchHit, SearchOutcome } from "../types";

/** 搜索防抖：与书架按名字筛的 180ms 对齐（同一个输入框，两套节奏会打架）。 */
const DEBOUNCE_MS = 180;

/**
 * 索引状态缓存：`docPath -> 建索引时的 (mtime 无关，只看有没有) `。
 *
 * 只做"这份文档索引过没有"这一件事的记忆 —— 真正的"过期没有"由后端按
 * mtime + 字节数判断（前端算不了，也不该算）。
 */
let indexedPaths = new Set<string>();
let indexingJob: Promise<number> | null = null;

/** 上次搜索用的关键词（给"重新搜一次"用，避免调用方自己记）。 */
let lastQuery = "";
let lastDocPath: string | null = null;

let timer: number | null = null;
let seq = 0;

/**
 * 给所有还没索引的文档建索引。
 *
 * 返回建了几份。**串行**跑：并发建索引只会让 SQLite 抢锁，而这件事本来就不急。
 * 单个文档失败不影响其余（扫件抽不出文字是正常情况，不是错误）。
 */
export async function ensureIndexed(): Promise<number> {
  if (indexingJob) return indexingJob;
  indexingJob = (async () => {
    let built = 0;
    try {
      const docs = await studyDocsList();
      for (const d of docs) {
        if (indexedPaths.has(d.path)) continue;
        try {
          // 先问一句"过期没有"：`study_search_index` 自己也会比 mtime，
          // 但**抽不出文字的文档**（没做过 OCR 的扫描件）每次都会白跑一遍
          // `pdf_extract`（真书实测 173 ms），问状态只要读一行表、几微秒。
          // 建过且没过期就直接记进缓存，不再遍历它。
          const st = await studySearchIndexStatus(d.path).catch(() => null);
          if (st && !st.stale) {
            indexedPaths.add(d.path);
            continue;
          }
          const r = await studySearchIndex(d.path, false);
          indexedPaths.add(d.path);
          if (!r.skipped) built += 1;
        } catch (e) {
          // 建不了索引**不打断**整批：抽不出文字的文档（比如没做过 OCR 的扫描件）
          // 本来就索引 0 页，它不该让别的文档也建不成。
          log(`[ui:search] 建索引失败（跳过这一份）${d.name} ${String(e)}`);
        }
      }
    } catch (e) {
      log(`[ui:search] 取文档清单失败 ${String(e)}`);
    } finally {
      indexingJob = null;
    }
    return built;
  })();
  return indexingJob;
}

/** 清掉"记得索引过"的记忆（文档增删后调一次，让下次搜索重新问一遍后端）。 */
export function resetSearchCache(): void {
  indexedPaths = new Set<string>();
  lastQuery = "";
  lastDocPath = null;
}

/**
 * 搜正文。`docPath` 为 `null` 时搜全库。
 *
 * 去抖在这里做而不是调用方做：调用方是输入框的 `input` 事件，
 * 每敲一个字都发一次会让后端一直忙着解析分词表达式。
 */
export function searchBody(
  query: string,
  docPath: string | null,
  onDone: (out: SearchOutcome | null, err: string | null) => void,
): void {
  if (timer) clearTimeout(timer);
  const q = query.trim();
  lastQuery = q;
  lastDocPath = docPath;
  if (q === "") {
    // 空查询：不搜、也不报错。调用方据此清掉结果区。
    onDone(null, null);
    return;
  }
  const mine = ++seq;
  timer = setTimeout(() => {
    timer = null;
    void (async () => {
      try {
        const out = await studySearch(q, docPath, 50);
        // 迟到的结果不许覆盖新的：用户可能已经又敲了两个字。
        if (mine !== seq) return;
        onDone(out, null);
      } catch (e) {
        if (mine !== seq) return;
        // 失败**必须**原样交给界面，不许在这里折成"0 条结果"。
        log(`[ui:search] 搜索失败 ${q} ${String(e)}`);
        onDone(null, errText(e));
      }
    })();
  }, DEBOUNCE_MS);
}

/** 立刻搜一次（不经去抖）—— 建完索引之后要马上刷新结果。 */
export function searchNow(
  query: string,
  docPath: string | null,
  onDone: (out: SearchOutcome | null, err: string | null) => void,
): void {
  const q = query.trim();
  lastQuery = q;
  lastDocPath = docPath;
  if (q === "") {
    onDone(null, null);
    return;
  }
  const mine = ++seq;
  void (async () => {
    try {
      const out = await studySearch(q, docPath, 50);
      if (mine !== seq) return;
      onDone(out, null);
    } catch (e) {
      if (mine !== seq) return;
      log(`[ui:search] 搜索失败 ${q} ${String(e)}`);
      onDone(null, errText(e));
    }
  })();
}

/** 按上次的关键词重搜（"建完索引"按钮点完用）。 */
export function researchLast(
  onDone: (out: SearchOutcome | null, err: string | null) => void,
): void {
  if (lastQuery === "") {
    onDone(null, null);
    return;
  }
  searchNow(lastQuery, lastDocPath, onDone);
}

/**
 * 点一条结果时要去阅读页的地址。
 *
 * 为什么要带 `anchor` 而不只带页码：PDF 有页码，但 md / 网页 / 纯文本 / 电子书
 * **没有**（它们 `page = 0`）。只带页码的话那几类文档点进去只会停在开头，
 * 看起来像"搜索坏了"。锚点走的是与位置记忆、书签同一套算法
 * （`nav/anchor.ts::findAnchorInDom`），三种功能因此不会各自跑偏。
 */
export function hashForHit(hit: SearchHit): string {
  const params = new URLSearchParams();
  params.set("doc", hit.docPath);
  if (hit.page > 0) params.set("hitPage", String(hit.page));
  if (hit.anchor) params.set("hitAnchor", hit.anchor);
  if (lastQuery) params.set("hitQuery", lastQuery);
  return `#/study/read?${params.toString()}`;
}
