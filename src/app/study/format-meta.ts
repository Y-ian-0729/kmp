// KMP 学习区 · 格式登记表（2026-11-12 格式扩展批）
//
// 为什么要有这个文件 ------------------------------------------------------
// 扩格式时，"支持哪些扩展名"这件事在**四个地方**各被写了一遍：
//   ① Rust `study::parse.rs::detect_format`（判定）
//   ② 阅读页 `FORMAT_LABEL`（右上角标签）
//   ③ 书架上架卡片 `FORMAT_LABEL`（卡片角标）
//   ④ 上传按钮的 `accept`（文件选择框过滤）
// 以前只有 6 个格式，四份表各写各的还能对上；这次一口气加到 13 个，
// 再手工同步下去必然漏一处 —— 而漏了的那处**不报错**，只是"某类文件拖不进来"
// 或"卡片角标显示成 code"。
//
// ⇒ 本文件只干一件事：**用一份表把 ③④ 撑起来**（①②分属前后端，跨进程同步不了，
//   只能在各自文件里留指针批注指向这里）。
//
// ⚠ 本表**不参与判定**。判定的唯一真源是 Rust `detect_format_by_name`。
//   本表只是"界面怎么称呼它 / 文件框放不放它进来"，即使这里写错也不会让
//   文件被误判 —— 最坏结果是显示名不好听。

import type { DocFormat } from "./ipc";
import { t } from '../locale';

/** 全部 13 个格式值（顺序即 `DocFormat` 联合类型的顺序，用于穷尽性断言）。 */
export const ALL_DOC_FORMATS = [
  "pdf",
  "docx",
  "md",
  "html",
  "txt",
  "image",
  "word",
  "sheet",
  "slides",
  "code",
  "epub",
  "data",
  "unknown",
] as const satisfies readonly DocFormat[];

/**
 * 运行期把 IPC 收到的字符串收窄成 `DocFormat`。
 *
 * 为什么不能直接 `as DocFormat`：`meta.format` 是 Rust 序列化过来的字符串，
 * tsc 看不见它。若哪天后端加了一个值而这里没加，`as` 会让它**一路撞进**
 * `render/index.ts` 的 switch，然后那个 switch 既不匹配任何 case、
 * 又因为"最后一句是 switch"而返回 `undefined`（运行期 TypeError）。
 * 收窄成 `unknown` 后前端会走"认不出"的兜底卡片，说得清、不崩。
 */
export function asDocFormat(s: string | null | undefined): DocFormat {
  const v = (s ?? "").trim().toLowerCase();
  return (ALL_DOC_FORMATS as readonly string[]).includes(v) ? (v as DocFormat) : "unknown";
}

/**
 * 书架卡片角标 / 阅读页标签用的**短**名字（一个词，尽量 ≤3 个字）。
 *
 * ⚠ 必须**在调用时**才求值：写成模块级 `const X = { html: t('...') }` 的话，
 *   它在 `import` 那一刻就定型了，而那时 `loadLocale()` 还没跑完 ⇒ `t()`
 *   只能拿到中文。界面已经是英文，这几个角标还挂在中文上。
 */
export function formatShortNameOf(f: DocFormat): string {
  switch (f) {
    case "pdf": return "PDF";
    case "docx": return "Word";
    case "md": return "Markdown";
    case "html": return t('fmtmeta.FORMAT_SHORT_NAME.01');
    case "txt": return t('fmtmeta.FORMAT_SHORT_NAME.02');
    case "image": return t('fmtmeta.FORMAT_SHORT_NAME.03');
    case "word": return "Word";
    case "sheet": return t('fmtmeta.FORMAT_SHORT_NAME.04');
    case "slides": return t('fmtmeta.FORMAT_SHORT_NAME.05');
    case "code": return t('fmtmeta.FORMAT_SHORT_NAME.06');
    case "epub": return t('fmtmeta.FORMAT_SHORT_NAME.07');
    case "data": return t('fmtmeta.FORMAT_SHORT_NAME.08');
    case "unknown": return t('fmtmeta.FORMAT_SHORT_NAME.09');
  }
}

/**
 * 按格式值取短名，**不抛错**。
 *
 * 为什么需要这个包装：`FORMAT_SHORT_NAME` 是 `Record<DocFormat, string>`，
 * 而书架卡片上的 `d.format` 是**从 IPC 收来的 string**（可能带进后端新增、
 * 前端还没跟上的值）。直接 `FORMAT_SHORT_NAME[d.format]` 在 `noUncheckedIndexedAccess`
 * 与严格索引检查下都会报 TS7053。收口到这里，调用点就不用各自 `as`。
 */
export function formatShortName(fmt: string): string {
  return formatShortNameOf(asDocFormat(fmt));
}

/**
 * 上传/拖入时 `accept` 用的扩展名清单。
 *
 * 为什么**不**用 `accept=".exe"` 这种白名单死卡：学习区是"把自己的资料丢进来读"，
 * 用户手里可能有这个表没想到的格式（`.mobi`、`.chm`、`.xmind`…）。
 * 卡死会让"拖不进来"变成一个无法解释的死路。所以：
 *   · `accept` 只做**文件框的默认过滤**，方便挑文件；
 *   · 拖拽**完全不受** `accept` 限制（HTML 的 drop 从来不看 accept）；
 *   · 真进来了但认不出 → 走 `unknown` 兜底卡片，明说"认不出，支持这些…"。
 * 用户想选全覆盖，在文件框里切到"所有文件"即可。
 */
export const ACCEPT_EXTENSIONS = [
  // 文档
  ".pdf", ".docx", ".doc", ".dot", ".dotx", ".rtf", ".odt", ".ott", ".wps", ".wpt",
  // 表格
  ".xlsx", ".xls", ".xlsm", ".csv", ".tsv", ".ods",
  // 演示
  ".pptx", ".ppt", ".potx", ".odp",
  // 电子书 / 网页 / 标记
  ".epub", ".html", ".htm", ".xhtml", ".mht", ".mhtml", ".md", ".markdown",
  // 纯文本 / 数据
  ".txt", ".text", ".log", ".json", ".yaml", ".yml", ".toml", ".ini", ".xml",
  // 源码
  ".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".py", ".java", ".kt", ".go",
  ".c", ".h", ".cc", ".cpp", ".hpp", ".cs", ".php", ".rb", ".lua", ".swift",
  ".dart", ".sh", ".ps1", ".bat", ".cmd", ".sql", ".css", ".scss", ".vue",
  // 图片
  ".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".svg",
].join(",");

/**
 * 兜底卡片上那句"支持哪些格式"。
 *
 * 写给人看的，所以分组用中文名而不是罗列 100 个扩展名 —— 用户扫一眼要能判断
 * "我的文件在不在里面"。真正认不出时它和文件的扩展名一起显示，指向很明确。
 */
export function supportedHint(): string {
  return t('fmtmeta.SUPPORTED_HINT.01');
}

/**
 * 真读不出内容时给用户的**下一步**（不是"失败了"，而是"你可以这样"）。
 *
 * 2026-11-12 之后这张表**只剩两种情况**还会被用到：
 *   · 老二进制完全抽样不出正文（.doc / .ppt 结构怪异、或文件损坏）
 *   · 加密 / 只下载了一半的 OOXML（解压或解析失败）
 *
 * 老 .xls 已由 SheetJS 真渲染、.pptx 已由 pptx-preview 真渲染、
 * .rtf/.odt 已能抽正文 ⇒ 不再需要"另存为"这种建议，已从表里删掉。
 */
export function fallbackTip(key: string): string | undefined {
  switch (key) {
    case 'doc':
      return t('fmtmeta.FALLBACK_TIPS.01');
    case 'wps':
      return t('fmtmeta.FALLBACK_TIPS.02');
    case 'ppt':
      return t('fmtmeta.FALLBACK_TIPS.03');
    default:
      return undefined;
  }
}
