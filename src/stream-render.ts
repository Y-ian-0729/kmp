import { renderMarkdown } from "./app/markdown";
import { t } from './app/locale';

export const STRUCT_MARKER = "[KMP_SUGGEST]";

// 只有完整的空行才能封口。未闭合的代码围栏中，即使连续空行也属于同一块。
function scanBlocks(text: string) {
  const blocks: string[] = [];
  let fence = false;
  let start = 0;
  for (let pos = 0; pos <= text.length;) {
    const nl = text.indexOf("\n", pos);
    const line = text.slice(pos, nl < 0 ? text.length : nl);
    if (/^\s*```/.test(line)) fence = !fence;
    if (!fence && !line.trim()) {
      if (pos > start) blocks.push(text.slice(start, pos - 1));
      if (nl < 0) break;
      start = nl + 1;
    } else if (nl < 0) {
      blocks.push(text.slice(start));
      break;
    }
    pos = nl + 1;
  }
  return { blocks, sealed: start };
}

export function splitBlocks(text: string): string[] {
  return scanBlocks(text).blocks;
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

/** 主对话和圈选窗口共用。帧间只需重新解析尚未封口的 Markdown。 */
export class StreamRenderer {
  private fullText = "";
  private tail = "";
  private lastSealed: ChildNode | null = null;
  private frame: number | null = null;
  private hidden = false;

  constructor(private target: HTMLElement) {}

  get text(): string { return this.fullText; }
  get visibleText(): string { return stripStruct(this.fullText); }

  // 最终全文可能包含跨段引用和列表，统一按完整 Markdown 解析一次。
  finish(text: string): string {
    const answer = stripStruct(text).trim();
    this.setFull(answer || this.visibleText.trim());
    return answer;
  }

  private cancelPendingFrame(): void {
    if (this.frame !== null) cancelAnimationFrame(this.frame);
    this.frame = null;
  }

  reset(): void {
    this.setFull("");
  }

  setFull(text: string): void {
    this.cancelPendingFrame();
    this.fullText = text;
    this.tail = this.visibleText;
    this.hidden = this.tail.length !== text.length;
    this.lastSealed = null;
    this.target.innerHTML = this.tail ? renderMarkdown(this.tail) : "";
  }

  append(text: string): void {
    if (!text) return;
    this.fullText += text;
    if (this.hidden) return;
    this.tail += text;
    this.frame ??= requestAnimationFrame(() => {
      this.frame = null;
      this.renderIncremental();
    });
  }

  flush(): void {
    if (this.frame === null) return;
    this.cancelPendingFrame();
    this.renderIncremental();
  }

  private renderIncremental(): void {
    const text = stripStruct(this.tail);
    this.hidden = text.length !== this.tail.length;
    const { blocks, sealed } = scanBlocks(text);
    this.tail = text.slice(sealed);

    // 直接在原容器内替换尾部，保留前面段落的图片、选择区和事件监听。
    while (this.target.lastChild && this.target.lastChild !== this.lastSealed) {
      this.target.lastChild.remove();
    }
    const tail = this.tail.trim() ? blocks.pop() : undefined;
    if (blocks.length) {
      this.target.insertAdjacentHTML("beforeend", blocks.map(renderMarkdown).join(""));
      this.lastSealed = this.target.lastChild;
    }
    if (tail) this.target.insertAdjacentHTML("beforeend", renderMarkdown(tail));
  }
}
