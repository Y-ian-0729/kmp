// `src/app/locale.ts` 的纯逻辑单测。
//
// ── 为什么这些值得单测 ────────────────────────────────────────────────
// `locale.ts` 里有三段"看起来显然、错了很难发现"的逻辑：
//   ① `fromNavigator()` 的**回落梯子** —— `de-AT` 要落 `de`、`zh-TW` 要落 `zh-CN`
//      （繁体也先给简体）、`ru` 要落 `en`。写反一个分支，界面上不会报错，
//      只是"某些语言的用户界面变成了英文"，谁都不会觉得奇怪。
//   ② `interpolate()` 的**缺参行为** —— `t('x', {})` 少传一个参数时，
//      正确行为是**留下 `{name}` 原文**（用户看得见"这里缺东西"），
//      而不是把它替换成 `undefined`（那句话会变得通顺但语义错了，更难发现）。
//   ③ `tn()` 的**复数回落** —— `zh/ja/ko/th` 的 CLDR 只有 `other`，
//      所以查不到 `key_other` 时必须退回不带后缀的 `key`。
//      这一步错了，中文界面会显示成 key 本身。
//
// ⚠ 这里**不测** `loadLocale()` / `setLocale()`：它们要 `@tauri-apps/api` 的
// `invoke`。mock 掉 Tauri 会让这个测试变成"测我自己写的 mock"，
// 那部分由 `settings.rs` 的 Rust 侧测试 + 手动验收覆盖。
import { describe, expect, it } from "vitest";

import {
  LOCALES,
  LOCALE_CHOICES,
  LOCALE_NAMES,
  applyLocaleToDom,
  errText,
  formatDayLabel,
  formatMonthYear,
  fromStored,
  joinList,
  resolveLocale,
  t,
  tn,
  toStored,
} from "../src/app/locale";
import type { LocaleCode } from "../src/app/locale";

describe("resolveLocale / fromNavigator 的回落梯子", () => {
  it("显式选择直接生效", () => {
    expect(resolveLocale("de")).toBe("de");
    expect(resolveLocale("zh-CN")).toBe("zh-CN");
  });

  it("8 档全都在 LOCALES 里，且 LOCALE_CHOICES = system + 8 档", () => {
    expect(LOCALES.length).toBe(8);
    expect(LOCALE_CHOICES.length).toBe(9);
    expect(LOCALE_CHOICES[0]).toBe("system");
    // 除 system 外逐档对齐（顺序也一致 —— 设置页下拉就按这个顺序画）
    expect(LOCALE_CHOICES.slice(1)).toEqual([...LOCALES]);
  });

  it("每档都有 endonym（语言自称），且都不是空串", () => {
    for (const code of LOCALES) {
      const name = LOCALE_NAMES[code];
      expect(typeof name).toBe("string");
      expect(name.length).toBeGreaterThan(0);
    }
    // 抽查三条：这三个词在任何语言里都不该被翻译
    expect(LOCALE_NAMES["zh-CN"]).toBe("简体中文");
    expect(LOCALE_NAMES.de).toBe("Deutsch");
    expect(LOCALE_NAMES.fr).toBe("Français");
  });
});

describe("fromStored / toStored 的容忍度", () => {
  it("认得出的值原样返回", () => {
    expect(fromStored({ locale: "ja" })).toEqual({ locale: "ja" });
    expect(fromStored({ locale: "system" })).toEqual({ locale: "system" });
  });

  it("坏值一律回落 system（不是 zh-CN，也不是 en）", () => {
    // ⚠ 这里必须是 `system` 而不是具体语种：坏值意味着"没读到用户的偏好"，
    //   此时应当按系统语言走；落 `zh-CN` 会让德语用户莫名其妙看到中文。
    for (const bad of [undefined, null, {}, { locale: "" }, { locale: 1 }, { locale: "ru" }, { locale: null }]) {
      expect(fromStored(bad)).toEqual({ locale: "system" });
    }
  });

  it("大小写不宽容：`zh-cn` 不算 `zh-CN`（与 Rust 侧同一判据）", () => {
    expect(fromStored({ locale: "zh-cn" })).toEqual({ locale: "system" });
  });

  it("toStored 只吐一格 locale", () => {
    expect(toStored({ locale: "ko" })).toEqual({ locale: "ko" });
  });
});

describe("t() 与插值", () => {
  it("中文真源里有的 key 直接命中", () => {
    expect(t("nav.mainchat")).toBe("主对话");
  });

  it("不存在的 key 返回 key 本身而不是空串", () => {
    // 空串会让界面**静默少一块**，而 key 露脸至少能一眼看出是漏翻。
    expect(t("nav.doesNotExist")).toBe("nav.doesNotExist");
  });

  it("参数按 {name} 替换", () => {
    expect(t("topbar.badgeTitle.hold", { key: "Alt+1" })).toBe("长按 Alt+1 即可圈选屏幕内容");
  });

  it("缺参时保留 {name} 原文，不写 undefined", () => {
    // 见文件头 ②：替换成 undefined 会让句子"读起来通顺但信息是错的"。
    expect(t("topbar.badgeTitle.hold", {})).toBe("长按 {key} 即可圈选屏幕内容");
  });

  it("多余的参数被忽略", () => {
    expect(t("nav.cards", { unused: "x" })).toBe("卡片");
  });
});

describe("tn() 的复数回落", () => {
  it("zh-CN 只有 other 一类，落在不带后缀的 key 上", () => {
    // 中文真源里 `searchbar.hits` 没有 `_one` / `_other`。
    expect(tn("searchbar.hits", 1, { n: 1 })).toBe("找到 1 条 · 点标题打开卡片");
    expect(tn("searchbar.hits", 5, { n: 5 })).toBe("找到 5 条 · 点标题打开卡片");
  });

  it("n 自动注入参数表，不必手传", () => {
    // `tn()` 的签名里 n 是独立参数，但它同时就是 `{n}` 的值来源。
    expect(tn("searchbar.hits", 3)).toBe("找到 3 条 · 点标题打开卡片");
  });
});

// ── 语言敏感的显示格式（i18n §8 / §9）──────────────────────────────────
//
// 这三组都不是"翻成什么词"，而是"**同一个数字在八种语言里的写法**"。
// 它们错了不会有任何编译或运行期信号 —— 德语界面显示 1,234.5 而不是
// 1.234,5 只是"看着有点怪"，没人会报障。只能靠断言点名。

/** 切到某语种跑一段、跑完复位。applyLocaleToDom 是幂等的。 */
function inLocale<T>(code: LocaleCode, fn: () => T): T {
  applyLocaleToDom({ locale: code });
  try {
    return fn();
  } finally {
    applyLocaleToDom({ locale: "zh-CN" }); // 复位，别污染后续用例
  }
}

describe("日期格式化（Intl）", () => {
  it("年月：八种语言各按自己的语序，而不是「2026 年 12 月」硬套", () => {
    // ⚠ 断言里不写死具体分隔符（不同 ICU 版本的空格/NBSP 有差异），
    //   只断「年份与月份都出现」+「语序对不对」。
    const zh = inLocale("zh-CN", () => formatMonthYear(2026, 12));
    expect(zh).toContain("2026");
    expect(zh).toContain("12");
    expect(zh).toContain("月");

    // 英/德/西/法：月份名在前、年在后 —— 这正是「{year} 年 {p1} 月」模板做不到的
    const en = inLocale("en", () => formatMonthYear(2026, 12));
    expect(en).toContain("December");
    expect(en.indexOf("December")).toBeLessThan(en.indexOf("2026"));

    // 日/韩：年在前面，且带各自的语言后缀
    const ja = inLocale("ja", () => formatMonthYear(2026, 12));
    expect(ja.indexOf("2026")).toBeLessThan(ja.indexOf("12"));
    expect(ja).toContain("月");
    const ko = inLocale("ko", () => formatMonthYear(2026, 12));
    expect(ko).toContain("2026");
    expect(ko).toContain("월");
  });

  it("泰语用公历，年份不变成佛历（2569 会和卡片时间对不上）", () => {
    const th = inLocale("th", () => formatMonthYear(2026, 12));
    expect(th).toContain("2026");
    expect(th).toContain("ธันวาคม");
  });

  it("日期标签：非 ISO 输入原样返回，不吞东西", () => {
    for (const bad of ["", "2026/12/07", "12月7日", "2026-12", "abc"]) {
      expect(inLocale("en", () => formatDayLabel(bad))).toBe(bad);
    }
  });

  it("日期标签：ISO 输入按语言格式化", () => {
    const zh = inLocale("zh-CN", () => formatDayLabel("2026-12-07"));
    expect(zh).toContain("12");
    expect(zh).toContain("7");
    expect(zh).toContain("月");
    const en = inLocale("en", () => formatDayLabel("2026-12-07"));
    expect(en).toContain("December");
    expect(en).toContain("7");
  });
});

describe("列表与并列连接词（Intl.ListFormat）", () => {
  it("中文用「、」，英文用 , + 最后一个 and", () => {
    const zh = inLocale("zh-CN", () => joinList(["甲", "乙", "丙"], "conjunction"));
    expect(zh).toBe("甲、乙、丙");
    const en = inLocale("en", () => joinList(["a", "b", "c"], "conjunction"));
    expect(en).toBe("a, b, and c");
  });

  it("空数组给空串、单项原样（不要多出连接词）", () => {
    for (const code of LOCALES) {
      expect(inLocale(code, () => joinList([], "conjunction"))).toBe("");
      expect(inLocale(code, () => joinList(["x"], "conjunction"))).toBe("x");
    }
  });

  it("空串与纯空白项被过滤（调用方常拼出「标题 + 可能为空的后缀」）", () => {
    const zh = inLocale("zh-CN", () => joinList(["甲", "", "  ", "乙"], "conjunction"));
    expect(zh).toBe("甲、乙");
  });

  it("八种语言都产出非空且含全部成员的串", () => {
    for (const code of LOCALES) {
      const out = inLocale(code, () => joinList(["A", "B", "C"], "conjunction"));
      expect(out.length).toBeGreaterThan(2);
      for (const token of ["A", "B", "C"]) expect(out).toContain(token);
    }
  });
});
/**
 * 后端错误串（方案 §13.2）：errText() 认带 code 的 JSON 形状，其余原样透传。
 *
 * ── 为什么这组值得单测 ──────────────────────────────────────────────
 * 它是一条**静默失效**的通道：形状认错（比如 JSON 里多了空格）不会报错，
 * 只会让界面永远显示中文 —— 而「界面该显示外文」这件事没有任何其他测试覆盖。
 * 反过来，把裸中文串误判成 JSON 会 parse 抛错或无谓地丢掉原文，
 * 那才是真的把用户的错误提示弄没了。两个方向都要钉。
 */
describe("errText()：后端错误串转为当前语言", () => {
  // ⚠ 这里一律用 zh-CN 断言。中文是**静态导入**的，其余 7 份字典走
  //   `await import()`，单测里没人 await 过它们 ⇒ `t()` 会回落到中文。
  //   所以这些用例断的是**代码路径**（有没有走翻译、参数有没有填对、
  //   原文有没有被吞），不是「德语翻得对不对」——后者归 i18n 门禁管。
  const coded = JSON.stringify({
    code: "settings.closedSet",
    msg: '[SETTINGS] mask_style "fancy" 不在可选集合 {double}，已拒绝',
    p: { name: "mask_style", value: "fancy", allowed: "double, glow" },
  });

  it("认出 code 形状 → 走字典模板，而不是原样返回 msg", () => {
    const out = inLocale("zh-CN", () => errText(coded));
    // msg 里有 `[SETTINGS]` 前缀和 ASCII 引号；字典模板里没有。
    // 这一对差异就是「翻译路径真的被走到了」的证据。
    expect(out).not.toContain("[SETTINGS]");
    expect(out).toContain("mask_style");
    expect(out).toContain("fancy");
    expect(out).toContain("double, glow");
  });

  it("裸中文串原样返回（另外 200 多处没加 code）", () => {
    const raw = "[VAULT] 目录不可写";
    expect(errText(raw)).toBe(raw);
  });

  it("不是合法 JSON 但仍以 code 前缀开头 → 原样返回，不吞原文", () => {
    const raw = '{"code": 这不是 JSON';
    expect(errText(raw)).toBe(raw);
  });

  it("Error 对象 / undefined 都走 String()，不抛", () => {
    expect(errText(new Error("boom"))).toBe("Error: boom");
    expect(errText(undefined)).toBe("undefined");
  });

  it("code 在字典里查不到 → 退回 msg 的中文原文，而不是 key", () => {
    const unknown = JSON.stringify({ code: "settings.notACode", msg: "原始中文", p: {} });
    expect(errText(unknown)).toBe("原始中文");
  });

  it("p.labelKey 被就地翻成当前语言的字段名（字段名真源在前端字典）", () => {
    const v = JSON.stringify({
      code: "settings.outOfRange",
      msg: "[SETTINGS] 召回条数 必须是 1 ~ 50 之间的整数，收到 99，已拒绝",
      p: { name: "recall_top_k", labelKey: "settings.field.recall_top_k.label", min: 1, max: 50, value: 99 },
    });
    const zh = inLocale("zh-CN", () => errText(v));
    expect(zh).toContain("50");
    expect(zh).toContain("99");
    // labelKey 本身不能漏进界面（否则用户看到 settings.field.x.label）
    expect(zh).not.toContain("settings.field");
    // 端点：确认 labelKey 真的被查成了字段名
    const label = inLocale("zh-CN", () => t("settings.field.recall_top_k.label"));
    expect(zh).toContain(label);
  });

  it("参数里的 null 被跳过，不会留下 undefined 字样", () => {
    const v = JSON.stringify({ code: "settings.noDefault", msg: "x", p: { name: "n", hint: null } });
    const out = inLocale("zh-CN", () => errText(v));
    expect(out).not.toContain("undefined");
    expect(out).toContain("n");
  });
});
