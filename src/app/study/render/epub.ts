// KMP 学习区 · EPUB 渲染器（2026-11-12 格式扩展批；2026-11-13 第三修改为画框渲染）
//
// 用 epubjs 0.3.93 打开 .epub（它本质是个 zip：OPF 清单 + 若干 XHTML 章节），
// 把章节一个个取出来、净化、按顺序拼成一条**长滚动文档**交给阅读页。
//
// ── 为什么是"长滚动文档"而不是"分页翻页器"──────────────────────────────
// KMP 阅读页的整体设计就是滚动（滚到底触发阅读位置记忆 `last_read_page`）。
// 分页模式会自己吃掉滚轮事件，两者混在一起会出现"滚不动 / 页码乱跳"。
// 更重要的是：分页时手写批注层要跟着翻页重建，而现在的批注层是按
// `HTML_DOC_PAGE`（整个文档一页）挂的。拼成一条长文，批注、套索、选词
// **全部零改动**就能用 —— 这是选这条路最实在的理由。
//
// ── 2026-11-13 第三修：从"拼进宿主文档"改成"装进独立画框"───────��───────
// 第一版把章节直接 `container.appendChild` 到阅读页里。问题在 2026-11-13 被
// 查出来：章节要过 `sanitizeHtml` 净化，而它的 DROP_TAGS 里有 `STYLE` 和
// `LINK` —— 电子书自带的样式表被**整块删掉**，剩下的裸 `<p>/<h1>/<li>` 全落到
// `styles.css` 那条 `* { margin: 0; padding: 0 }` 上：标题和正文一样大、段落
// 挤成一坨、列表丢圆点。用户看到的就是"电子书格式全乱"。
//
// 而 `styles.css` 里那条"不给电子书正文设字号颜色"的契约（见 `.study-doc__epub`
// 那段注释）本来是**假设原书样式还在**才成立的 —— 样式被自己删了，契约就落空了。
//
// 所以改成和 `.html` 完全一样的做法：开一个独立画框（iframe），把书里的 CSS
// 从压缩包里读出来、连图片一起内联进去，让书按自己的版式显示。
// 好处：原书排版回来了；坏处：画框里的 `vh/vw` 要按同一套规则改写
// （`html-native.ts` 已经踩过"画框被自己撑爆"那个坑，这里直接复用）。
//
// ── ⚠ 三条硬约束 ────────────────────────────────────────────────────
// ① **不走 epubjs 的 rendition**。rendition 会自己建 iframe 并接管滚动与分页，
//    我们要的是"一整篇长文 + 外面一根大滚动条"，两者目标冲突。
//    所以只把 epubjs 当"zip 解包器 + 目录解析器"用（`book.archive` / `book.spine`
//    / `book.navigation`），内容与版式全部自己做。
// ② **章节标记仍然过 `flow.ts::sanitizeHtml`**（同一份 DROP_TAGS、同一套属性过滤）。
//    电子书是外来文件，里面真可能有 `<script>`。虽然画框的 sandbox 没给
//    `allow-scripts`（脚本跑不起来），净化这一层仍然保留 —— 防线不该只有一道。
// ③ **图片必须转 data:**。章节里的 `<img src="../Images/x.jpg">` 是相对 zip 路径，
//    写进画框后浏览器会按 `about:srcdoc` 去找 —— 必然坏图。
//    CSP 是 `img-src 'self' data:`，所以只能把 zip 里的字节转成 data: URL
//    （这和 `docx.ts` 里 `useBase64URL: true` 是同一类问题）。

import ePub from "epubjs";
import type Book from "epubjs/types/book";
import type { NavItem } from "epubjs/types/navigation";
import type Archive from "epubjs/types/archive";
import { sanitizeHtml } from "./flow";
import { composeFramedDocument, renderFramedHtml } from "./html-native";
import { errText, t } from "../../locale";

export interface EpubTocItem {
  label: string;
  /** 目录项在 zip 里的目标路径（`href`） */
  href: string;
  /** 对应章节序号（spine 顺序）；-1 = 对不上（指向锚点/外部链接） */
  chapter: number;
  /** 层级（0 = 顶层） */
  depth: number;
}

export interface EpubRenderOutcome {
  /** 全书纯文字（判据1 的 T_dom 来源；现在是"从画框里读出来的文字"） */
  text: string;
  /** 书名（OPF 的 dc:title） */
  title: string;
  /** 作者（OPF 的 dc:creator） */
  author: string;
  /** 实际渲出来的章节数 */
  chapters: number;
  /** 目录（很多书没写 nav 文档，那时是空数组） */
  toc: EpubTocItem[];
  /** 转成 data: 的图片数（排障：坏图时先看这个是 0 还是没扫到） */
  images: number;
  /** 出错的原始信息（有值说明这本书没打开成功） */
  error?: string;
}

/** 单本最多渲多少章：网络小说动辄上千章，全量导入会吃爆内存和耗时。 */
const MAX_CHAPTERS = 400;
/** 单张图片大于这个字节数就不内联了（base64 会再胖 1/3，一页十来张大图能卡住渲染）。 */
const MAX_INLINE_IMAGE_BYTES = 4 * 1024 * 1024;
/** 一本书最多读多少个外部样式表（正常书 1~5 个；异常数字会被这条兜住）。 */
const MAX_STYLESHEETS = 40;

/**
 * 画框里那层"我们自己的"底样式：只做三件书本身通常不管的事。
 *
 * ① 清掉浏览器给 `body` 的默认 8px 外边距 —— 画框里没有外层容器帮忙兜；
 * ② 给每一章左右留出与阅读页一致的呼吸空间（原来是外层 `.app-content` 的 padding，
 *    现在正文进了画框，那份 padding 就不再生效了）；
 * ③ 章与章之间画一条分隔线（原来是 `.study-doc__epub-chapter + .study-doc__epub-chapter`
 *    这条 CSS，现在那个选择器在外层已经够不到画框里了）。
 *
 * ⚠ 这条 `<style>` 一定排**在书的样式表之前**：同优先级时后者覆盖前者，
 *   书自己写的 `body { margin: ... }` 才能照常生效。
 */
const FRAME_BASE_CSS = `
html, body { margin: 0; padding: 0; }
.study-doc__epub-chapter { padding: 0 24px; }
.study-doc__epub-chapter + .study-doc__epub-chapter {
  margin-top: 32px;
  padding-top: 32px;
  border-top: 1px solid #e2e8f0;
}
.study-doc__epub-more { padding: 24px; font-size: 13px; line-height: 1.7; color: #5f6b80; }
img { max-width: 100%; height: auto; }
`.trim();

/** 目录拍平成一维（保留层级与 href）。 */
function flattenToc(items: NavItem[], depth = 0, out: EpubTocItem[] = []): EpubTocItem[] {
  for (const it of items) {
    const label = (it.label ?? "").trim();
    if (label !== "") {
      out.push({ label, href: it.href ?? "", chapter: -1, depth });
    }
    if (Array.isArray(it.subitems) && it.subitems.length > 0) flattenToc(it.subitems, depth + 1, out);
  }
  return out;
}

/**
 * 把 zip 里的资源转成 data: URL。
 *
 * ⚠ `archive.request(path, "blob")` 里那个路径**必须带前导斜杠**：
 *   `archive.js:130` 的 `getBlob` 第一行就是
 *   `var decodededUrl = window.decodeURIComponent(url.substr(1)); // Remove first slash`
 *   —— 它无条件砍掉第一个字符。传 `"OEBPS/Images/a.png"` 会被砍成
 *   `"EBPS/Images/a.png"`，于是永远取不到（而且**不报错**，只是返回 undefined）。
 *   这是个静默失败点，所以这里统一补斜杠，并在注释里写死原因。
 */
async function archiveBlobToDataUrl(archive: Archive, path: string): Promise<string | null> {
  try {
    const url = path.startsWith("/") ? path : `/${path}`;
    const blob = (await archive.request(url, "blob")) as Blob | undefined;
    if (!(blob instanceof Blob)) return null;
    if (blob.size > MAX_INLINE_IMAGE_BYTES) return null;
    return await new Promise<string | null>((resolve) => {
      const fr = new FileReader();
      fr.onload = () => resolve(String(fr.result ?? ""));
      fr.onerror = () => resolve(null);
      fr.readAsDataURL(blob);
    });
  } catch {
    return null;
  }
}

/**
 * 相对路径归一化成 zip 内的绝对路径。
 *
 * 例：章节在 `OEBPS/Text/ch01.xhtml`，`src="../Images/a.png"` → `OEBPS/Images/a.png`。
 * 为什么不自己写一套路径拼接：epubjs 已经实现了（`book.path.resolve`），
 * 它处理了 `./` `../` 和绝对路径三种情形，再用一份等于赌细节。
 */
function resolveZipPath(baseDir: string, rel: string): string {
  const parts = baseDir.split("/").filter((p) => p !== "");
  for (const seg of rel.split("/")) {
    if (seg === "" || seg === ".") continue;
    if (seg === "..") parts.pop();
    else parts.push(seg);
  }
  return parts.join("/");
}

/**
 * 从 zip 里读一个文本文件（章节 XHTML、样式表 `.css` 都走这条）。
 *
 * `archive.request(url)` 不给 `type` 时按扩展名判：`.xhtml` 会被**解析成 XMLDocument**、
 * `.html/.htm` 解析成 Document、其余（含 `.css`）原样返回字符串。三种形态都收。
 */
async function archiveText(archive: Archive, path: string): Promise<string | null> {
  try {
    const url = path.startsWith("/") ? path : `/${path}`;
    const loaded = await archive.request(url);
    if (typeof loaded === "string") return loaded;
    if (loaded && typeof loaded === "object") {
      const doc = loaded as Document;
      const root = (doc.documentElement ?? loaded) as Element;
      return typeof root.outerHTML === "string" ? root.outerHTML : null;
    }
    return null;
  } catch (e) {
    console.warn(`[ui:epub] 读不到 ${path}：${String(e)}`);
    return null;
  }
}

/**
 * 把章节里的 `<img>` 全部内联成 data: URL。
 *
 * ⚠ 必须在章节标记**拼进画框之前**做：拼进去之后再改 `src`，
 *   浏览器会先发一次失败的请求（`about:srcdoc` 下必然 404），
 *   控制台里一片报错，用户看到一瞬坏图。
 */
async function inlineChapterImages(
  root: HTMLElement,
  archive: Archive,
  baseDir: string,
): Promise<number> {
  const imgs = Array.from(root.querySelectorAll("img"));
  let n = 0;
  await Promise.all(
    imgs.map(async (img) => {
      const src = (img.getAttribute("src") ?? "").trim();
      if (src === "" || src.startsWith("data:")) return;
      const zipPath = resolveZipPath(baseDir, src);
      const dataUrl = await archiveBlobToDataUrl(archive, zipPath);
      if (dataUrl === null) {
        // 取不到就留 alt —— 用户至少知道这里本该有张图，而不是一片空白
        img.removeAttribute("src");
        if (!img.getAttribute("alt")) img.setAttribute("alt", t('epubr.inlineChapterImages.01'));
        return;
      }
      img.setAttribute("src", dataUrl);
      n += 1;
    }),
  );
  return n;
}

/**
 * 收走这一章引用的样式表（外链 `.css` 读成文本、内联 `<style>` 直接留），
 * 并把 `<link>` 从章节里摘掉 —— 它已经没用了，留着只会在画框里产生失败请求。
 *
 * 去重靠 `css` 这个 Map：一本正常书只有一两份样式表，但每一章都会 `link` 一次，
 * 不按 zip 路径去重就会把同一份 CSS 抄几十遍。
 */
async function collectChapterCss(
  doc: Document,
  archive: Archive,
  baseDir: string,
  css: Map<string, string>,
): Promise<void> {
  const links = Array.from(doc.querySelectorAll("link[rel]"));
  for (const link of links) {
    const rel = (link.getAttribute("rel") ?? "").toLowerCase().split(/\s+/);
    const href = (link.getAttribute("href") ?? "").trim();
    if (!rel.includes("stylesheet") || href === "") {
      link.remove();
      continue;
    }
    // 外链（http/https）在 CSP `style-src 'self'` 下取不到，留着无益。
    const lower = href.toLowerCase();
    if (lower.startsWith("http:") || lower.startsWith("https:") || lower.startsWith("//")) {
      link.remove();
      continue;
    }
    const zipPath = resolveZipPath(baseDir, href);
    if (!css.has(zipPath)) {
      if (css.size >= MAX_STYLESHEETS) {
        console.warn(`[ui:epub] 样式表数量超过上限 ${MAX_STYLESHEETS}，这条跳过：${zipPath}`);
        link.remove();
        continue;
      }
      const text = await archiveText(archive, zipPath);
      if (text === null) {
        console.warn(`[ui:epub] 样式表读不到，这条跳过：${zipPath}`);
      } else {
        css.set(zipPath, text);
      }
    }
    link.remove();
  }

  // 章节自己带的 `<style>`：直接搬过去（顺序上它会排在外部样式表之后，
  // 与浏览器里的层叠顺序一致）。
  doc.querySelectorAll("style").forEach((style, i) => {
    const text = style.textContent ?? "";
    if (text.trim() !== "") css.set(`inline:${i}:${css.size}`, text);
    style.remove();
  });
}

/** 一章备好之后的产物：可以拼进画框的标记 + 内联成功的图片数。 */
interface ChapterSlice {
  html: string;
  images: number;
}

/**
 * 把一章的 XHTML 原文变成"可以拼进画框的片段"。
 *
 * 顺序：收样式表 → 内联图片 → 净化标记。
 * 净化放最后，是因为前两步会往 DOM 里写 `src`；净化只删危险东西，不会碰 `src`
 * 的 `data:` 值（`javascript:` 才会被摘）。
 */
async function prepareChapter(
  raw: string,
  archive: Archive,
  baseDir: string,
  css: Map<string, string>,
): Promise<ChapterSlice | null> {
  // 用 text/html 解析（不是 application/xhtml+xml）：电子书里不合规的 XHTML 很多，
  // 严格 XML 解析会在第一个未闭合标签处整章失败，而浏览器式解析能容错继续。
  const doc = new DOMParser().parseFromString(raw, "text/html");
  const body = doc.body;
  if (!body) return null;

  await collectChapterCss(doc, archive, baseDir, css);
  const images = await inlineChapterImages(body, archive, baseDir);

  // ★ 见文件头 ②：外来 XHTML 一律过同一份净化白名单。
  //   此刻 `style` / `link` / `script` 都已经不在 body 里了，净化不会误删样式。
  const clean = sanitizeHtml(body.innerHTML);
  if (clean.trim() === "") return null;
  return { html: clean, images };
}

export async function renderEpub(container: HTMLElement, bytes: ArrayBuffer): Promise<EpubRenderOutcome> {
  const book: Book = (ePub as unknown as (b: ArrayBuffer) => Book)(bytes);

  try {
    await (book as unknown as { ready: Promise<void> }).ready;

    const meta = book.packaging?.metadata;
    const title = String(meta?.title ?? "").trim();
    const author = String(meta?.creator ?? "").trim();

    // spine 是"阅读顺序"，manifest 是"文件清单" —— 正文要按 spine 走，
    // 按 manifest 走会把封面、版权页、css 一起当章节渲出来。
    const spine = book.spine as unknown as { spineItems: unknown[] };
    const items = Array.isArray(spine.spineItems) ? spine.spineItems : [];
    const total = Math.min(items.length, MAX_CHAPTERS);

    const css = new Map<string, string>();
    const sections: string[] = [];
    let images = 0;
    let chapters = 0;

    for (let i = 0; i < total; i += 1) {
      // ⚠ 章节在 zip 里的真实位置是 `url`，不是 `href`！
      //   `href` 是相对 OPF 的路径（`Text/ch1.xhtml`），
      //   `url` 才是 zip 内绝对路径（`/OEBPS/Text/ch1.xhtml`）。
      //   早先版本拿 `href` 前面补一个 `/` 去 `archive.request`，每次都在
      //   找 `/Text/ch1.xhtml` 这个不存在的位置 —— 一章都读不出来、`chapters` 恒为 0。
      const sec = items[i] as unknown as { href?: string; url?: string };
      const url = (sec?.url ?? "").trim();
      const href = (sec?.href ?? "").trim();
      const zipPath = url !== "" ? url : href !== "" ? `/${href}` : "";
      if (zipPath === "") continue;

      const raw = await archiveText(book.archive, zipPath);
      if (raw === null || raw.trim() === "") continue;

      // 章节内相对资源（图片、本章样式表）都以这一章的目录为基准，
      // 所以基准目录也要从 zip 内绝对路径切。
      const slash = zipPath.lastIndexOf("/");
      const baseDir = slash >= 0 ? zipPath.slice(0, slash) : "";
      const slice = await prepareChapter(raw, book.archive, baseDir, css);
      if (!slice) continue;

      sections.push(
        `<section class="study-doc__epub-chapter" data-chapter="${i}">${slice.html}</section>`,
      );
      images += slice.images;
      chapters += 1;
    }

    // 超过上限时如实说出来（旧版本是静默丢掉剩下的章节，用户会以为书缺半本）。
    if (items.length > total) {
      sections.push(
        t('epubr.renderEpub.01', { length: items.length, total: total }),
      );
    }

    // ── 目录 ────────────────────────────────────────────────────────
    // `book.navigation` 在 `ready` 之后才有值；没 nav 文档的书这里是空的。
    // 目录项到章节序号的映射靠 spine：`book.spine.get(href)` 内部就是拿 href
    // 比对 spine 里每一项的 href，正好是我们要的。
    const toc: EpubTocItem[] = [];
    const nav = book.navigation as unknown as { toc?: NavItem[] } | undefined;
    if (nav && Array.isArray(nav.toc) && nav.toc.length > 0) {
      for (const it of flattenToc(nav.toc)) {
        let chapter = -1;
        try {
          const sec = book.spine.get(it.href) as unknown as { index?: number } | null;
          if (typeof sec?.index === "number" && sec.index < chapters) chapter = sec.index;
        } catch {
          chapter = -1;
        }
        toc.push({ ...it, chapter });
      }
    }

    // ★ 画框装配：正文与版式全部塞进 iframe，`vh/vw` 由 `composeFramedDocument` 改写。
    //   `build` 里拿到的 `vp` 是"1% 屏幕"的基准，必须在生成 HTML 时就用上 ——
    //   顺序反了就会踩"画框按内容定量、内容按画框定高"的循环（见 html-native.ts 头部说明）。
    const framed = await renderFramedHtml(
      container,
      (vp) => composeFramedDocument(sections.join("\n"), [...css.values()], vp, FRAME_BASE_CSS),
      "study-doc__flow study-doc__html-native study-doc__epub-native",
      t('epubr.framed.01'),
    );

    return {
      text: framed.text,
      title,
      author,
      chapters,
      toc,
      images,
      error: chapters === 0 ? t('epubr.renderEpub.02') : undefined,
    };
  } catch (e) {
    return {
      text: "",
      title: "",
      author: "",
      chapters: 0,
      toc: [],
      images: 0,
      error: errText(e),
    };
  } finally {
    // ⚠ 必须销毁：epubjs 打开书时会建 JSZip 实例与一堆 blob 句柄，
    //   连开几本不销毁，内存会一路涨上去（而且 zip 不解释放会泄漏）。
    try {
      book.destroy();
    } catch {
      /* 销毁失败不影响已经拼好的 DOM */
    }
  }
}
