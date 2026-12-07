// KMP 学习区 · 表格渲染器（2026-11-12 Office 纯前端批）
//
// 用 SheetJS（`xlsx`）把 .xlsx / .xlsm / .xls / .csv / .tsv / .ods 读成**真表格**
// —— 有行有列、有合并单元格、有数字格式，而不是把字节当文本吐出来。
//
// ── 为什么必须自带解析器，而不是调本机的 Excel ─────────────────────────────
// 用户明确要求（2026-11-12）：「要在这个 kmp 里面打开…万一用户没有装怎么办」。
// 所以整条链**不许**碰 COM / LibreOffice / 任何外部转换器。SheetJS 是纯 JS、
// 零原生依赖，打进包里就能用，用户机器上装没装 Office 完全无关。
//
// ── 为什么 .xls（老二进制）也能读 ──────────────────────────────────────
// SheetJS 自己实现了 BIFF5/BIFF8（.xls 的 OLE2 容器 + 记录流）解析，不依赖
// Excel。这一点很容易被想当然地否定（"老二进制只有 Office 能读"），实际不是。
//
// ── 为什么自己建 DOM，而不是 `XLSX.utils.sheet_to_html` ─────────────────
// 那个函数产出**字符串**，调用方只能 `innerHTML = ...`。单元格内容来自用户文件，
// 里面出现 `<img src=x onerror=...>` 这样的字面量完全可能（这是"文本内容"，
// 用户没做错任何事），而本项目 CSP 带 `script-src 'unsafe-inline'`，注入的脚本
// **会真的执行**。自己建节点 + `textContent` 从根上避开这条路。
//
// ⚠ 规模上限：表格可以有几万行，全量建 DOM 会把主线程卡死。超限时**只渲染前面
//   一部分并明说**，而不是假装全显示了（和 code.ts 的处理口径一致）。

import * as XLSX from "xlsx";
import { decodeTextSmart } from "./text-detect";
import { currentLocale, errText, t } from "../../locale";

export interface SheetRenderOutcome {
  /** 渲染后 DOM 的 textContent（判据1 的 T_dom 来源） */
  text: string;
  /** 工作表个数 */
  sheets: number;
  /** 实际渲染出来的行数（所有工作表合计） */
  rows: number;
  /** 有内容被截掉时为 true（界面上会说明） */
  truncated: boolean;
}

/** 单表最多渲染多少行 / 多少列 / 多少个有值单元格。 */
/**
 * 解析前的体积上限（字节）。
 *
 * ⚠ 与下面 `MAX_ROWS` / `MAX_COLS` / `MAX_CELLS` **分工不同，别合并**：
 *   那三档管「显示多少」，管不到 `XLSX.read` 花多久。
 *   而 `xlsx@0.18.5` 的已知问题（CVE-2023-30533 原型污染 / CVE-2024-22363 ReDoS）
 *   **都发生在解析阶段** —— 渲染上限卡在院子门口，解析这一关才是大门。
 *   `renderSheet` 的 `bytes` 来自本地文件/拖拽，用户完全可能拖进一个畸形的大文件；
 *   解析是同步的，没有这道闸的话界面会连同窗口一起卡住。
 */
const MAX_BYTES = 8 * 1024 * 1024;

const MAX_ROWS = 2000;
const MAX_COLS = 80;
const MAX_CELLS = 40000;

/**
 * 纯文本类的表格格式 —— 它们**没有 BOM、没有编码字段**，字节直接喂给
 * SheetJS 会按 cp1252 猜，于是中文全变 `å½ç§°` 这种碎片。
 *
 * 为什么不能统一走 `decodeTextSmart`：xlsx/xls/ods 是 zip 或 OLE2 二进制，
 * 先转成字符串就毁了。所以只对这三个扩展名换解码路径。
 */
const TEXT_SHEET_EXTS = new Set(["csv", "tsv", "txt"]);

/** 文件名的小写扩展名（不含点）。 */
function extOf(name: string): string {
  const i = name.lastIndexOf(".");
  return i < 0 ? "" : name.slice(i + 1).toLowerCase();
}

/**
 * 把字节变成 `XLSX.read` 的第一参。
 *
 * 二进制容器（xlsx/xls/ods）原样给 `Uint8Array`；CSV/TSV 先按"UTF-8 严格 →
 * GB18030 严格 → 宽松 UTF-8"解成字符串再喂 —— 否则 Windows 上导出的中文 CSV
 * （记事本按 ANSI/GBK 存）会整片变成乱码，而用户完全不知道自己哪里做错了。
 */
function readWorkbookInput(bytes: ArrayBuffer, fileName: string): Uint8Array | string {
  if (TEXT_SHEET_EXTS.has(extOf(fileName))) {
    return decodeTextSmart(bytes).text;
  }
  return new Uint8Array(bytes);
}

/** CellObject 里取"给人看的字"：优先 `.w`（带格式，如日期/百分比），退回 `.v`。 */
function cellText(cell: XLSX.CellObject | undefined): string {
  if (cell === undefined) return "";
  if (typeof cell.w === "string" && cell.w !== "") return cell.w;
  const v: unknown = cell.v;
  if (v === undefined || v === null) return "";
  if (v instanceof Date) {
    return `${v.getFullYear()}-${String(v.getMonth() + 1).padStart(2, "0")}-${String(v.getDate()).padStart(2, "0")}`;
  }
  return String(v);
}

/**
 * 把一份表格文件渲染进 `container`（调用前须为空）。
 *
 * 失败（文件损坏 / 加密 / 真是认不出的二进制）时**不抛异常**：在容器里放一张
 * 说明卡，并把 `truncated=false`、`sheets=0` 返回。抛异常会让阅读页走通用的
 * "打开失败"红条，而用户更需要的是"这份文件到底怎么了"。
 */
export function renderSheet(
  container: HTMLElement,
  bytes: ArrayBuffer,
  fileName: string,
): SheetRenderOutcome {
  // 解析前先量体积：超限直接给「说明卡」，不进 SheetJS —— 见 `MAX_BYTES` 的注释。
  if (bytes.byteLength > MAX_BYTES) {
    const notice = document.createElement("div");
    notice.className = "study-doc__fallback";
    const ti = document.createElement("div");
    ti.className = "study-doc__fallback-title";
    ti.textContent = t('sheetr.renderSheet.01', { fileName: fileName });
    notice.appendChild(ti);
    const why = document.createElement("p");
    why.className = "study-doc__fallback-why";
    why.textContent =
      t('sheetr.renderSheet.02', { p1: (bytes.byteLength / 1024 / 1024).toFixed(1), p2: MAX_BYTES / 1024 / 1024 }) +
      t('sheetr.renderSheet.03');
    notice.appendChild(why);
    const tip = document.createElement("p");
    tip.className = "study-doc__fallback-tip";
    tip.textContent = t('sheetr.renderSheet.04');
    notice.appendChild(tip);
    container.appendChild(notice);
    return { text: container.textContent ?? "", sheets: 0, rows: 0, truncated: false };
  }

  let wb: XLSX.WorkBook;
  try {
    wb = XLSX.read(readWorkbookInput(bytes, fileName), {
      // `string` 只对 CSV/TSV 出现 —— 那些路径已经过 `decodeTextSmart` 解过码；
      // 二进制容器（xlsx/xls/ods）仍走 `array`，交给 SheetJS 自己拆 zip/OLE2。
      type: TEXT_SHEET_EXTS.has(extOf(fileName)) ? "string" : "array",
      // 日期存成 Date 而不是序列号 —— 否则 `45000` 这种数字没人认得出是几月几号
      cellDates: true,
      // 加密的 xlsx 会在这里抛（SheetJS 不支持密码）
      dense: false,
    });
  } catch (e) {
    const notice = document.createElement("div");
    notice.className = "study-doc__fallback";
    const ti = document.createElement("div");
    ti.className = "study-doc__fallback-title";
    ti.textContent = t('sheetr.renderSheet.05', { fileName: fileName });
    notice.appendChild(ti);
    const why = document.createElement("p");
    why.className = "study-doc__fallback-why";
    why.textContent =
      t('sheetr.renderSheet.06', { e: errText(e) });
    notice.appendChild(why);
    const tip = document.createElement("p");
    tip.className = "study-doc__fallback-tip";
    tip.textContent = t('sheetr.renderSheet.07');
    notice.appendChild(tip);
    container.appendChild(notice);
    return { text: container.textContent ?? "", sheets: 0, rows: 0, truncated: false };
  }

  let renderedRows = 0;
  let truncated = false;

  for (const sheetName of wb.SheetNames) {
    const ws = wb.Sheets[sheetName];
    if (ws === undefined) continue;

    const section = document.createElement("section");
    section.className = "study-doc__sheet";

    // 多表时每张表都带名字；只有一张表时也带 —— 用户需要知道"我现在看的是哪张"。
    const h = document.createElement("h3");
    h.className = "study-doc__sheet-name";
    h.textContent = sheetName;
    section.appendChild(h);

    const rangeRef = ws["!ref"];
    if (rangeRef === undefined || rangeRef === "") {
      const empty = document.createElement("p");
      empty.className = "study-doc__sheet-empty";
      empty.textContent = t('sheetr.renderSheet.08');
      section.appendChild(empty);
      container.appendChild(section);
      continue;
    }

    const range = XLSX.utils.decode_range(rangeRef);
    const rowEnd = Math.min(range.e.r, range.s.r + MAX_ROWS - 1);
    const colEnd = Math.min(range.e.c, range.s.c + MAX_COLS - 1);
    if (rowEnd < range.e.r || colEnd < range.e.c) truncated = true;

    // 合并单元格：{s:{r,c}, e:{r,c}}。锚点格子设 rowspan/colspan，被盖住的格子跳过。
    const anchor = new Map<string, { rs: number; cs: number }>();
    const covered = new Set<string>();
    const merges = ws["!merges"] ?? [];
    for (const m of merges) {
      anchor.set(`${m.s.r},${m.s.c}`, { rs: m.e.r - m.s.r + 1, cs: m.e.c - m.s.c + 1 });
      for (let r = m.s.r; r <= m.e.r; r++) {
        for (let c = m.s.c; c <= m.e.c; c++) {
          if (r !== m.s.r || c !== m.s.c) covered.add(`${r},${c}`);
        }
      }
    }

    const scroll = document.createElement("div");
    scroll.className = "study-doc__sheet-scroll";
    const table = document.createElement("table");
    table.className = "study-doc__sheet-table";
    const thead = document.createElement("thead");
    const tbody = document.createElement("tbody");

    /**
     * 建一行。`header` 为真时格子用 `<th>`（表头），否则 `<td>`。
     *
     * 2026-11-13 起第一行会成为**真表头**（`<thead><tr><th>`）：
     * 表头冻结那条样式（`.study-doc__sheet-table thead th { position: sticky; top: 0 }`）
     * 之前一直写着却从没生效过 —— 因为本文件从来没建过 `<thead>`，全塞在 `<tbody>` 里。
     * 长表滚到第 500 行时，"这一列是什么"就完全看不见了。
     */
    const buildRow = (r: number, header: boolean): HTMLTableRowElement => {
      const tr = document.createElement("tr");
      for (let c = range.s.c; c <= colEnd; c++) {
        const key = `${r},${c}`;
        if (covered.has(key)) continue;
        const cell = ws[XLSX.utils.encode_cell({ r, c })] as XLSX.CellObject | undefined;
        const cellEl = document.createElement(header ? "th" : "td");
        const text = cellText(cell);
        cellEl.textContent = text;
        if (text !== "") cells++;
        const a = anchor.get(key);
        if (a !== undefined) {
          if (a.rs > 1) cellEl.rowSpan = a.rs;
          if (a.cs > 1) cellEl.colSpan = a.cs;
        }
        tr.appendChild(cellEl);
        if (cells >= MAX_CELLS) {
          truncated = true;
          return tr;
        }
      }
      return tr;
    };

    let cells = 0;
    // 第一行做表头。表头不参与"渲染行数"计数（renderedRows 只数正文行），
    // 否则 2000 行的上限会少算一行、而且用户会以为表头也是一行数据。
    let firstBodyRow = range.s.r;
    if (range.s.r <= rowEnd) {
      const headRow = buildRow(range.s.r, true);
      if (headRow.childElementCount > 0) {
        thead.appendChild(headRow);
        firstBodyRow = range.s.r + 1;
      }
    }

    outer: for (let r = firstBodyRow; r <= rowEnd; r++) {
      if (cells >= MAX_CELLS) {
        truncated = true;
        break outer;
      }
      const tr = buildRow(r, false);
      if (tr.childElementCount === 0) continue;
      tbody.appendChild(tr);
      renderedRows++;
      if (cells >= MAX_CELLS) {
        truncated = true;
        break outer;
      }
    }

    if (thead.childElementCount > 0) table.appendChild(thead);
    table.appendChild(tbody);
    scroll.appendChild(table);
    section.appendChild(scroll);
    container.appendChild(section);
  }

  if (truncated) {
    const more = document.createElement("p");
    more.className = "study-doc__sheet-more";
    more.textContent =
      // 千分位跟着界面语言（理由见 code.ts 同款注释）
      t('sheetr.renderSheet.09', {
        p1: MAX_ROWS.toLocaleString(currentLocale()),
        MAX_COLS: MAX_COLS,
      }) +
      t('sheetr.renderSheet.10', { p1: MAX_CELLS.toLocaleString(currentLocale()) }) +
      t('sheetr.renderSheet.11');
    container.appendChild(more);
  }

  return {
    text: container.textContent ?? "",
    sheets: wb.SheetNames.length,
    rows: renderedRows,
    truncated,
  };
}
