// KMP 学习区 · 老 Office 格式的渲染器（2026-11-12 Office 纯前端批）
//
// 覆盖 doc / dot / wps / wpt（OLE2）、rtf、odt / ott，以及老 ppt / odp。
//
// ── 分档，每一档的"能给出什么"都不一样 ──────────────────────────────────
//   ① `.rtf`     纯 ASCII 标记 ⇒ 能给出**可靠正文**（顺序对、字对）
//   ② `.odt`/`.odp` 是 zip + XML（与 epub 同构）⇒ 能给出**可靠正文**
//   ③ `.doc`/`.wps` OLE2 二进制 ⇒ 只能**采样**（见 `binary-text.ts`）
//
// ── 为什么不引第三方解析器 ───────────────────────────────────────────────
// 老 .doc 的完整解析要 OLE2 + piece table + 字体表，社区库要么是 GPL、
// 要么几百 KB 只为了吐一段文字。而这类文件在"学习区读资料"的场景里
// 已经越来越少（新资料基本都是 .docx）。取样足够让用户确认"文件没坏、内容在这"，
// 剩下的事他自己一眼就能判断该不该另存一份。
//
// ⚠ 每一个分支都必须在页面上写明"这不是原件排版"（`renderExtractedText` 的 note）。

import JSZip from "jszip";
import {
  markupToText,
  renderExtractedText,
  rtfToText,
  scrapeDocText,
} from "./binary-text";
import { decodeTextSmart } from "./text-detect";
import { errText, t } from "../../locale";

/** 按扩展名取小写后缀。 */
function extOf(fileName: string): string {
  const i = fileName.lastIndexOf(".");
  return i < 0 ? "" : fileName.slice(i + 1).toLowerCase();
}

/** 从 zip 里按"前缀 + 后缀"取全部成员名并读文本。 */
async function zipMembers(
  bytes: ArrayBuffer,
  match: (name: string) => boolean,
): Promise<string[]> {
  const zip = await JSZip.loadAsync(bytes);
  const names = Object.keys(zip.files).filter(match).sort();
  const out: string[] = [];
  for (const n of names) {
    const f = zip.files[n];
    if (f === undefined) continue;
    out.push(await f.async("string"));
  }
  return out;
}

/** 把长文本按空行切成段落（保留段内换行）。 */
function toParagraphs(text: string): string[] {
  return text
    .split(/\n\s*\n/)
    .map((s) => s.replace(/^\s+|\s+$/g, ""))
    .filter((s) => s !== "");
}

export interface OfficeTextOutcome {
  text: string;
  /** 抽到了多少段（0 = 什么都没抽到，页面会是说明卡） */
  paragraphs: number;
}

/**
 * 渲染 word 类（doc/dot/wps/wpt/rtf/odt/ott）。
 *
 * 一个都没抽到时不抛异常：放一张说明卡告诉用户"另存为 .docx 就能看完整排版"。
 */
export async function renderWordText(
  container: HTMLElement,
  bytes: ArrayBuffer,
  fileName: string,
): Promise<OfficeTextOutcome> {
  const ext = extOf(fileName);
  let paragraphs: string[] = [];
  let note =
    t('officetext.note.01');

  try {
    if (ext === "rtf") {
      const src = decodeTextSmart(bytes).text;
      paragraphs = toParagraphs(rtfToText(src));
      note =
        t('officetext.renderWordText.01');
    } else if (ext === "odt" || ext === "ott") {
      const [content] = await zipMembers(bytes, (n) => n === "content.xml");
      paragraphs = toParagraphs(markupToText(content ?? ""));
      note =
        t('officetext.renderWordText.02');
    } else {
      // doc / dot / wps / wpt：OLE2 二进制，采样
      paragraphs = scrapeDocText(new Uint8Array(bytes));
      note =
        t('officetext.renderWordText.03');
    }
  } catch (e) {
    paragraphs = [];
    note = t('officetext.renderWordText.04', { e: errText(e) });
  }

  if (paragraphs.length === 0) {
    const notice = document.createElement("div");
    notice.className = "study-doc__fallback";
    const ti = document.createElement("div");
    ti.className = "study-doc__fallback-title";
    ti.textContent = t('officetext.renderWordText.05', { fileName: fileName });
    notice.appendChild(ti);
    const why = document.createElement("p");
    why.className = "study-doc__fallback-why";
    why.textContent = note;
    notice.appendChild(why);
    const tip = document.createElement("p");
    tip.className = "study-doc__fallback-tip";
    tip.textContent =
      t('officetext.renderWordText.06');
    notice.appendChild(tip);
    container.appendChild(notice);
    return { text: container.textContent ?? "", paragraphs: 0 };
  }

  const text = renderExtractedText(container, paragraphs, fileName, note);
  return { text, paragraphs: paragraphs.length };
}

/**
 * 渲染老式演示文稿（ppt / odp）。
 *
 * .pptx 不走这里（有 `slides.ts` 真渲染）；只有 ppt/odp 退化成文字。
 */
export async function renderOldSlides(
  container: HTMLElement,
  bytes: ArrayBuffer,
  fileName: string,
): Promise<OfficeTextOutcome> {
  const ext = extOf(fileName);
  let paragraphs: string[] = [];
  let note =
    t('officetext.note.02');

  try {
    if (ext === "odp") {
      const [content] = await zipMembers(bytes, (n) => n === "content.xml");
      paragraphs = toParagraphs(markupToText(content ?? ""));
      note = t('officetext.renderOldSlides.01');
    } else {
      // .ppt：OLE2 二进制，和 .doc 同样只能采样
      paragraphs = scrapeDocText(new Uint8Array(bytes));
      note =
        t('officetext.renderOldSlides.02');
    }
  } catch (e) {
    paragraphs = [];
    note = t('officetext.renderOldSlides.03', { e: errText(e) });
  }

  if (paragraphs.length === 0) {
    const notice = document.createElement("div");
    notice.className = "study-doc__fallback";
    const ti = document.createElement("div");
    ti.className = "study-doc__fallback-title";
    ti.textContent = t('officetext.renderOldSlides.04', { fileName: fileName });
    notice.appendChild(ti);
    const why = document.createElement("p");
    why.className = "study-doc__fallback-why";
    why.textContent = note;
    notice.appendChild(why);
    const tip = document.createElement("p");
    tip.className = "study-doc__fallback-tip";
    tip.textContent = t('officetext.renderOldSlides.05');
    notice.appendChild(tip);
    container.appendChild(notice);
    return { text: container.textContent ?? "", paragraphs: 0 };
  }

  const text = renderExtractedText(container, paragraphs, fileName, note);
  return { text, paragraphs: paragraphs.length };
}
