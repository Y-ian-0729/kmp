// 语言卡助记拆解的单测（2026-12-08）。
// 复刻 demo 的等宽拆解行时，把模型的一整段 mnemonic 按箭头拆成
// 「零件清单 + 结论」。这里锁住拆法：格式对就拆、格式不对就整段保留。
import { describe, it, expect } from "vitest";
import { splitMnemonic } from "../src/app/lang/render";

describe("splitMnemonic —— 复刻 demo 的等宽词根拆解行", () => {
  it("标准拆解路径：in-（不）+ evit（避开）+ -able（可…的）→ 不可避开的", () => {
    const r = splitMnemonic("in-（不）+ evit（避开）+ -able（可…的）→ 不可避开的 ⇒ 必然发生的");
    expect(r.split).toBe("in-（不）+ evit（避开）+ -able（可…的）");
    expect(r.rest).toBe("不可避开的 ⇒ 必然发生的");
  });

  it("箭头后还有 ⇒ 补充时，只在第一个箭头拆，后面的留给正文", () => {
    const r = splitMnemonic("ambul（行走）+ -ance（名词后缀）⇒ 能走的医院 ⇒ 救护车");
    expect(r.split).toBe("ambul（行走）+ -ance（名词后缀）");
    expect(r.rest).toBe("能走的医院 ⇒ 救护车");
  });

  it("模型没按格式给（无箭头）→ 整段当结论，不硬拆", () => {
    const r = splitMnemonic("与 evade 的 ev- 同源，可通过联想记忆");
    expect(r.split).toBeNull();
    expect(r.rest).toBe("与 evade 的 ev- 同源，可通过联想记忆");
  });

  it("箭头在开头或结尾（一侧为空）→ 整段保留，不切出空零件", () => {
    expect(splitMnemonic("→ 结论").split).toBeNull();
    expect(splitMnemonic("拆解 →").split).toBeNull();
  });

  it("首尾空白被清理", () => {
    const r = splitMnemonic("  in-（不） → 不  ");
    expect(r.split).toBe("in-（不）");
    expect(r.rest).toBe("不");
  });
});
