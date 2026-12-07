// 流式 markdown 渲染器（共享单源）
//
// 来由（2026-09-22 判读交互改版）：原实现只存在于 `popup.ts` 里，服务于那个独立判读弹窗。
// 现在判读反馈改到侧栏（KMP 会话）里显示，若把这段逻辑**拷一份**进 `panel.ts`，
// 就有了两份会各自漂移的实现 —— 而"单源"是本项目的既有纪律（见 `attachments_json`、
// `set_fm_line` 等处的收口说明）。故抽成本模块，任何流式容器（侧栏、未来的其它面）都复用它。
//
// 它解决的三个具体问题（都曾有真实缺陷）：
//   ① **O(n²) 重渲染**：每来一个 chunk 就 `renderMarkdown(全文)`，长回答下明显卡顿
//      → 改为「已封口块只渲染一次，每帧只重渲染最后那块还在增长的部分」。
//   ② **代码围栏被切碎**：按空行切块时若不感知 ``` 围栏，代码块会被从中间断开
//      → `splitBlocks` 在围栏内不切。
//   ③ **结构化块滚进正文**：`[KMP_SUGGEST]` 之后的 JSON 是给 UI 的，正文不得包含它；
//      流式期间也要抑制，否则 JSON 会逐字滚出来 → `stripStruct` 在渲染前截断。

// ★ 批 D2（2026-09-27）：markdown 实例与选项**收口到 `app/markdown.ts`**。
//
// 改动前这里自己 `MarkdownIt({...})`，而卡片详情抽屉**根本没渲染 markdown**；
// 两处各自持实例，迟早会出现"同一个 markdown 在两个地方渲染结果不同"。
// 现在统一从 `renderMarkdown` 走 —— 选项只有一处定义（`html:false` 是安全底线）。
import { renderMarkdown } from "./app/markdown";
import { t } from './app/locale';

/// 结构化块标记（与追问的建议块**共用同一个标记** —— 刻意不新造：
/// 模型对见过的格式命中率更高，且解析器只有一处）。
export const STRUCT_MARKER = "[KMP_SUGGEST]";

/** 把累积文本按空行切块，**但不在未闭合的 ``` 围栏内切**（否则代码块会被拆开）。 */
export function splitBlocks(text: string): string[] {
  const out: string[] = [];
  let cur: string[] = [];
  let fence = false;
  for (const line of text.split("\n")) {
    if (/^\s*```/.test(line)) fence = !fence;
    if (!fence && line.trim() === "") {
      if (cur.length) {
        out.push(cur.join("\n"));
        cur = [];
      }
      continue;
    }
    cur.push(line);
  }
  if (cur.length) out.push(cur.join("\n"));
  return out;
}

/** 结构化块只服务 UI，正文不得包含它（流式期间也要抑制，否则 JSON 会逐字滚出来）。 */
export function stripStruct(text: string): string {
  const i = text.indexOf(STRUCT_MARKER);
  return i < 0 ? text : text.slice(0, i);
}

/** 把内部通道术语翻译成用户语言（`uia/ocr/none` 对用户零信息量）。 */
export function userFacingSource(raw: string): string {
  const v = raw.trim().toLowerCase();
  if (v.startsWith("uia")) return t('streamrender.userFacingSource.01');
  if (v.startsWith("ocr")) return t('streamrender.userFacingSource.02');
  if (v === "none" || v === "") return "";
  return t('streamrender.userFacingSource.03', { raw: raw });
}

/**
 * 增量 markdown 渲染器：把持续增长的文本高效渲染进一个容器。
 *
 * 用法：
 * ```ts
 * const r = new StreamRenderer(el);
 * r.append(chunk);        // 流式：每来一段就调一次（内部按 rAF 合帧）
 * r.setFull(whole);       // 非流式：一次性给全文
 * r.reset();              // 新一轮判读前清空
 * ```
 */
export class StreamRenderer {
  private sealedBlocks = 0;
  private mdHtml = "";
  private fullText = "";
  /** 已排进下一帧的句柄（null = 没有待渲染帧）。
   *
   * ★ 必须留着句柄才能 `cancelAnimationFrame`，只留一个 `rafScheduled` 布尔是**不够**的：
   *   已经排进队列的那一帧没法靠改布尔值撤回。曾经的缺陷：`append()` 排了一帧 →
   *   同一帧内 `done` 到达且是失败态 → `reset()` 清空 + 写入错误文案 → 但队列里那帧
   *   照样跑，按 `fullText=""` 把容器 `innerHTML` 抹成空 ⇒ 用户看到的红框里**一个字都没有**。
   *   `cancelAnimationFrame` 才能真正把那一帧撤掉。 */
  private frame: number | null = null;

  constructor(private target: HTMLElement) {}

  /** 当前累积的完整文本（已含结构化标记，调用方一般不需要） */
  get text(): string {
    return this.fullText;
  }

  /** 已剥离结构化标记、可直接展示的正文 */
  get visibleText(): string {
    return stripStruct(this.fullText);
  }

  /** 撤回还没跑的那一帧（若有）。 */
  private cancelPendingFrame(): void {
    if (this.frame !== null) {
      cancelAnimationFrame(this.frame);
      this.frame = null;
    }
  }

  reset(): void {
    this.cancelPendingFrame();
    this.fullText = "";
    this.sealedBlocks = 0;
    this.mdHtml = "";
    this.target.innerHTML = "";
  }

  /** 一次性设置全文（非流式回落结果 / lab 开屏态） */
  setFull(text: string): void {
    this.cancelPendingFrame();
    this.fullText = text;
    this.sealedBlocks = 0;
    this.mdHtml = "";
    this.target.innerHTML = renderMarkdown(stripStruct(text));
  }

  /** 追加一段（流式 chunk） */
  append(text: string): void {
    if (!text) return;
    this.fullText += text;
    if (this.frame === null) {
      this.frame = requestAnimationFrame(() => {
        this.frame = null;
        this.renderIncremental();
      });
    }
  }

  /** 立即结束待渲染帧（done 时调用，保证尾部不丢） */
  flush(): void {
    this.cancelPendingFrame();
    this.renderIncremental();
  }

  private renderIncremental(): void {
    const text = stripStruct(this.fullText);
    const blocks = splitBlocks(text);
    // 「已封口」= 不是最后一块，或文本以空行收尾（说明最后一块也写完了）
    const sealed = /\n{2,}\s*$/.test(text) ? blocks.length : Math.max(0, blocks.length - 1);
    if (sealed < this.sealedBlocks) {
      // 文本被重置（新一轮判读）→ 缓存作废
      this.sealedBlocks = 0;
      this.mdHtml = "";
    }
    for (let i = this.sealedBlocks; i < sealed; i++) {
      this.mdHtml += renderMarkdown(blocks[i]);
    }
    this.sealedBlocks = Math.max(this.sealedBlocks, sealed);
    const tail = sealed < blocks.length ? renderMarkdown(blocks[blocks.length - 1]) : "";
    this.target.innerHTML = this.mdHtml + tail;
  }
}
