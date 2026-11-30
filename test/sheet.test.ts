/**
 * 表格渲染链路的回归（`src/app/study/render/sheet.ts`）。
 *
 * 为什么要有（2026-11-24 第 2 轮评审 · S-XLSX / S4）：
 *   ① 上轮给解析加了 8MB 护栏，但**没有任何用例证明这道闸真的会拦** ——
 *      护栏写在 `XLSX.read` 之前，一旦有人把它挪到后面，体积照样进解析，而门禁全绿。
 *   ② `xlsx` 从 0.18.5 升到 0.20.3（官方 CDN tarball）后，
 *      `read` / `utils.decode_range` / `encode_cell` / `cell.w|v` 这套契约必须仍然成立，
 *      否则阅读页打开表格会静默变成空白 —— tsc 查不出这种事。
 *
 * 用例刻意**自己造 xlsx**（写出去再读回来），不依赖仓库里的样本文件：
 * 样本会随版本漂，而"造 → 读 → 渲染"这条回路本身就是被测契约。
 *
 * ⚠ 断言口径来自实测，不是想当然：
 *   · `renderSheet().rows` 数的是**数据行**，不含表头；
 *   · 日期格子有 `.w`（SheetJS 按文件里的数字格式给），`cellText` 优先用它，
 *     所以界面显示的是文件自带的格式（如 `1/2/26`），不会被我方改写成 ISO。
 *     想验 `cellDates`，只能读 `cell.v instanceof Date`。
 */
import { describe, expect, it } from "vitest";
import * as XLSX from "xlsx";
import { renderSheet } from "../src/app/study/render/sheet";

/** 造一份最小 xlsx：表头 + 两行数据（含日期与小数）。 */
function makeXlsx(): ArrayBuffer {
  const rows: unknown[][] = [
    ["名称", "数量", "更新日"],
    ["甲", 1234, new Date(2026, 0, 2)],
    ["乙", 0.25, new Date(2026, 5, 30)],
  ];
  const ws = XLSX.utils.aoa_to_sheet(rows);
  const wb = XLSX.utils.book_new();
  XLSX.utils.book_append_sheet(wb, ws, "样例");
  const out = XLSX.write(wb, { type: "array", bookType: "xlsx" }) as ArrayBuffer;
  expect(out.byteLength).toBeGreaterThan(0);
  return out;
}

describe("renderSheet", () => {
  it("xlsx 0.20.3 的读写契约仍成立：能解析、能出表、值在位", () => {
    const host = document.createElement("div");
    const out = renderSheet(host, makeXlsx(), "样表.xlsx");
    expect(out.sheets).toBe(1);
    expect(out.rows).toBeGreaterThanOrEqual(2); // 数据行，不含表头
    expect(out.truncated).toBe(false);
    // 表名、表头、数值都要真的落到 DOM —— 只看 outcome 数字会漏掉"渲染成空白"
    expect(host.textContent).toContain("样例");
    expect(host.textContent).toContain("名称");
    expect(host.textContent).toContain("甲");
    expect(host.textContent).toContain("1234");
  });

  it("`cellDates` 生效：日期读回来是 Date，不是 46000 这种序列号", () => {
    // 直接按 renderSheet 内部的读法读一遍 —— 这是它依赖的库契约本身
    const wb = XLSX.read(makeXlsx(), { type: "array", cellDates: true, dense: false });
    const ws = wb.Sheets["样例"];
    expect(ws).toBeTruthy();
    const cell = ws![XLSX.utils.encode_cell({ r: 1, c: 2 })] as XLSX.CellObject;
    expect(cell).toBeTruthy();
    expect(cell.v instanceof Date).toBe(true);
    expect(String(cell.w ?? "")).not.toBe("46024");
  });

  it("超过 8MB 直接停下、不进 SheetJS（护栏必须在解析**之前**）", () => {
    const host = document.createElement("div");
    const big = new ArrayBuffer(9 * 1024 * 1024);
    const out = renderSheet(host, big, "大表.xlsx");
    expect(out.sheets).toBe(0);
    expect(out.rows).toBe(0);
    expect(host.textContent).toContain("太大");
    // 反向对照：走的是体积上限那条文案，不是"文件坏了"那条
    expect(host.textContent).toContain("8 MB");
  });

  it("坏输入不抛异常（阅读页不该被一个坏表格炸掉）", () => {
    const host = document.createElement("div");
    // ⚠ 纯文本会被 SheetJS 当 CSV 读成一张表（实测：sheets=1），所以这里**不断** sheets，
    //   只断"不抛"这条真正要保的性质：坏文件最多是显示得难看，不能把阅读页带走。
    const junk = new Uint8Array([0x00, 0x01, 0xff, 0xfe, 0x50, 0x4b, 0x03, 0x04]).buffer as ArrayBuffer;
    expect(() => renderSheet(host, junk, "坏.xlsx")).not.toThrow();
    const out = renderSheet(host, junk, "坏.xlsx");
    expect(typeof out.text).toBe("string");
    expect(host.childNodes.length).toBeGreaterThan(0); // 一定有东西渲染出来
  });
});
