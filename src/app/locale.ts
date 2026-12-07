// KMP · 界面语言（8 语种 + 跟随系统）
//
// ── 为什么与 `appearance.ts` 是两个文件而不是一个「偏好」文件 ──────────────
// 两者共享**同一套生命周期**（读 settings.json → 落到 DOM → 广播 → 写盘），
// 但**落点不同**：外观打的是 `data-theme`（纯样式），语言打的是 `<html lang>`
// 加一份字典（影响**文案内容**）。
// 语言还要多两件事，塞进 appearance 会让那个文件变成杂物间：
//   ① **字典加载**（异步，且必须在外壳渲染之前完成，否则首帧全是 key）；
//   ② **切换后重载整页**（见下）。
// 但纪律照抄 appearance：单例 + 订阅 + 坏值只回落不报错 + 影子副本。
//
// ── 三条硬规则（改变它们之前先读完 `docs/design/i18n-多语种方案.md` §6.3）──
// 1. **缺失即回落 `zh-CN`，绝不显示 key。** 找不到当前语言 → 找中文 →
//    还找不到才返回 key 本身并 `console.warn`。这条让「翻了一半就上线」是安全的。
// 2. **中文是唯一真源（msgid = 中文 key 的语义来源）。** `zh-CN.ts` 的 value
//    逐字抄现有代码里的中文，key 是新的、文案是旧的 —— 这样每个 PR 的 diff
//    只有「抽出来」，没有「改写」。
// 3. **参数化用 `{name}`，不用模板串。** 德语动词后置、法语形容词后置，
//    靠 `${}` 拼接的话译文根本没地方调整语序。
//
// ── 为什么切换语言是 `location.reload()` 而不是局部重绘 ────────────────────
// `initAppShell()` 里 `renderSidebar()` / `renderTopBar()` 只调**一次**，
// `Router` 只 `render()` 内容区。「局部重绘」要额外维护「哪些 DOM 归谁管」，
// 而那是本方案最不该引进来的复杂度。用户一辈子点一两次，重载 200ms 完全可接受；
// 且 Tauri 的 webview 重载**不会重启 Rust 侧**，托盘、热键、会话都还在。
// 首帧由 `public/locale-boot.js` 保证不会先闪一下中文再变英文。
//
// ── 为什么默认值不是跟随系统 ────────────────────────────────────────────
// `DEFAULT_LOCALE` 是 `'system'`（新装用户按系统语言走），但**存量用户迁移
// 必须写死 `'zh-CN'`**（见 `settings.rs` 的 V22 迁移）：
// 他们用的一直是中文界面，升级后 `navigator.language` 若是 `de-DE`，
// 界面会**突然从中文变成德文**。那不是新功能，那是事故。

import { log } from './log';
import { LOCALE_HINT_KEY } from './i18n/hint';
import zhCNRaw from './i18n/zh-CN';

/** settings.json 里的键名（与 Rust `settings.rs` 的 `SETTINGS_WHITELIST` 对应）。 */
const SETTINGS_KEY = 'study_locale';

/** 真正有字典的 8 个语种。**顺序 = 设置页下拉的显示顺序**（zh 在前是故意的）。 */
export type LocaleCode = 'zh-CN' | 'en' | 'ja' | 'ko' | 'th' | 'de' | 'es' | 'fr';

/** 用户能选的档：8 个语种 + 「跟随系统」。 */
export type LocaleChoice = 'system' | LocaleCode;

/** 设置页下拉的档位顺序（`'system'` 永远排第一）。 */
export const LOCALE_CHOICES: readonly LocaleChoice[] = [
  'system',
  'zh-CN',
  'en',
  'ja',
  'ko',
  'th',
  'de',
  'es',
  'fr',
];

/** 只有语种本身（不含 `'system'`），给「跟随系统」的解析结果做白名单校验用。 */
export const LOCALES: readonly LocaleCode[] = [
  'zh-CN',
  'en',
  'ja',
  'ko',
  'th',
  'de',
  'es',
  'fr',
];

/** 字典：扁平 key → 文案。**不嵌套**（grep 得到、门禁好写、报错定位准）。 */
export type Dict = Readonly<Record<string, string>>;

/**
 * 中文真源的类型是 `as const`（每个 value 都是字面量类型），正好能当 key 的白名单；
 * 但 `t('some.dynamic')` 又要能按 string 取。所以转换一次成 `Dict`，
 * 之后所有读取都走这个宽类型 —— **不丢 key 校验**：`zh-CN.ts` 自己是 `as const`，
 * 门禁脚本按文本比对，`t()` 的调用点由 `tools/audit_i18n_keys.mjs` 覆盖。
 */
const zhCN: Dict = zhCNRaw;

/**
 * 各语种在**自己语言里**的叫法（endonym）。
 *
 * ⚠ 这一份**永远不翻译**，也不进字典 —— 找语言的人认的是「Deutsch」而不是
 * 当前界面语言里的「德语」。把它放进字典就会出现「界面是日文时，
 * 德语那一条写着 ドイツ語」这种最难用的形态：用户正在找自己的语言，
 * 却要用一门他看不懂的语言去认。
 *
 * `zh-CN` 写「简体中文」而不是「中文」：繁体的 `zh-Hant` 将来是要补的，
 * 到时候两行并排必须能分清。
 */
export const LOCALE_NAMES: Readonly<Record<LocaleCode, string>> = {
  // i18n-keep：语言自称（endonym），永不翻译 —— 见 LOCALE_NAMES 的注释。
  'zh-CN': '简体中文',
  en: 'English',
  ja: '日本語', // i18n-keep：语言自称，永不翻译
  ko: '한국어',
  th: 'ไทย',
  de: 'Deutsch',
  es: 'Español',
  fr: 'Français',
};

export interface LocalePrefs {
  locale: LocaleChoice;
}

export const DEFAULT_LOCALE: LocalePrefs = { locale: 'system' };

// ── 字典装配 ────────────────────────────────────────────────────────
//
// `zh-CN` **静态导入**，其余**动态导入**，两个理由：
//   · 中文是回落源，任何时刻都必须手上有它 —— 它不能失败、不能等；
//   · 另外 7 份是纯增量。`slides-*.js` 3050KB、`code-highlight-*.js` 2399KB
//     已经在那儿了，8 份字典加起来不到它们的零头，所以**不需要懒加载**，
//     但它们同样没理由进首屏强依赖。
//
// ⚠ 「动态导入」不等于「懒加载」：`ensureDict()` 由 `loadLocale()` 在**外壳渲染
//   之前** await 掉，所以 `t()` 永远是同步的（见下）。

const LOADERS: Record<LocaleCode, () => Promise<{ default: Dict }>> = {
  'zh-CN': async () => ({ default: zhCN }),
  en: () => import('./i18n/en'),
  ja: () => import('./i18n/ja'),
  ko: () => import('./i18n/ko'),
  th: () => import('./i18n/th'),
  de: () => import('./i18n/de'),
  es: () => import('./i18n/es'),
  fr: () => import('./i18n/fr'),
};

/** 已装配的字典（`zh-CN` 由模块初始化填入，永远在）。 */
const dicts: Partial<Record<LocaleCode, Dict>> = { 'zh-CN': zhCN };

/** 正在加载的字典（并发合并，同一语种只加载一次）。 */
const inflight = new Map<LocaleCode, Promise<Dict>>();

/**
 * 确保某语种的字典在手。
 *
 * 加载失败**不抛**：回落中文并记日志。理由同 `loadAppearance` ——
 * 一份字典 404 不该让整个应用起不来。
 */
async function ensureDict(code: LocaleCode): Promise<Dict> {
  const ready = dicts[code];
  if (ready) return ready;
  const running = inflight.get(code);
  if (running) return running;

  const p = (async () => {
    try {
      const mod = await LOADERS[code]();
      dicts[code] = mod.default;
      return mod.default;
    } catch (e) {
      log(`[ui:locale] 字典 ${code} 加载失败，回落中文 ${String(e)}`);
      return zhCN;
    } finally {
      inflight.delete(code);
    }
  })();
  inflight.set(code, p);
  return p;
}

// ── 解析：档 → 真正生效的语种 ─────────────────────────────────────────

/**
 * 系统语言 → 支持的那一档。
 *
 * `'zh-Hant'` / `'zh-TW'` 也落 `zh-CN`：繁体尚未提供，与其回落到英文，
 * 不如给简体 —— 繁体用户的阅读成本远低于读英文（方案 §7.5）。
 * 认不出的（`'pt-BR'` 等）落 `'en'`：那是国际化的默认默认值，
 * 比让一个巴西用户看中文更合理。
 */
function fromNavigator(): LocaleCode {
  try {
    const list = navigator.languages;
    const first = (list && list.length ? list[0] : navigator.language) || '';
    const raw = first.toLowerCase();
    if (raw.startsWith('zh')) return 'zh-CN';
    const two = raw.slice(0, 2);
    const hit = LOCALES.find((l) => l === two);
    return hit ?? 'en';
  } catch {
    return 'zh-CN';
  }
}

/** 当前真正生效的语种（`'system'` 已解析掉）。 */
export function resolveLocale(choice: LocaleChoice): LocaleCode {
  if (choice === 'system') return fromNavigator();
  return choice;
}

// ── 单例与订阅 ──────────────────────────────────────────────────────

let current: LocalePrefs = { ...DEFAULT_LOCALE };
let resolved: LocaleCode = 'zh-CN';
let loaded = false;
let loading: Promise<LocalePrefs> | null = null;
const listeners = new Set<(p: LocalePrefs) => void>();

export function localePrefs(): LocalePrefs {
  return current;
}

/** 当前生效的语种（给 `Intl.*` 与排序用；**不要**直接用 `navigator.language`）。 */
export function currentLocale(): LocaleCode {
  return resolved;
}

/** 订阅变化。返回退订函数。 */
export function subscribeLocale(fn: (p: LocalePrefs) => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

function emit(): void {
  const snap = { ...current };
  for (const fn of listeners) {
    try {
      fn(snap);
    } catch (e) {
      log(`[ui:locale] 语言订阅者抛错 ${String(e)}`);
    }
  }
}

// ── 后端对象 → 前端强类型 ────────────────────────────────────────────

/**
 * 与书架/笔盒/外观同一口径：**任何一格坏了只回落该格**，不整体报错。
 *
 * 认不出的字样回落 `'system'` 而不是 `'zh-CN'`：
 * 那是「我不知道你想要什么，就按系统来」。
 * （**存量用户**的 `zh-CN` 由 Rust 迁移显式写入，不靠这里兜。）
 */
export function fromStored(raw: unknown): LocalePrefs {
  const o = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const rawLocale = typeof o.locale === 'string' ? o.locale : '';
  const hit = LOCALE_CHOICES.find((c) => c === rawLocale);
  return { locale: hit ?? DEFAULT_LOCALE.locale };
}

export function toStored(p: LocalePrefs): { locale: string } {
  return { locale: p.locale };
}

// ── 落到 DOM ────────────────────────────────────────────────────────

/**
 * 把语言落到 DOM 上。**幂等**。
 *
 * 落两处：
 *   · `<html lang>` —— 浏览器/读屏/断行/字体回退全靠它（泰文断行尤其，
 *     `lang="th"` 与 `lang="en"` 的字典式断行规则完全不同）；
 *   · `<html data-locale>` —— 给样式表用（`[data-locale="de"]` 调字号/行高）。
 *
 * 顺手写一份**影子副本**给首帧用（`public/locale-boot.js` 读它）。
 * 它只是「上一轮实际生效过的值」，绝不作为真值来源。
 */
export function applyLocaleToDom(p: LocalePrefs = current): void {
  try {
    const code = resolveLocale(p.locale);
    resolved = code;
    const root = document.documentElement;
    root.setAttribute('lang', code);
    root.setAttribute('data-locale', code);
    try {
      window.localStorage.setItem(LOCALE_HINT_KEY, code);
    } catch {
      /* 影子副本写不进去不影响任何功能 */
    }
  } catch (e) {
    log(`[ui:locale] 语言落到 DOM 失败 ${String(e)}`);
  }
}

// ── 读取 ────────────────────────────────────────────────────────────

/**
 * 从 settings.json 读一次并装配字典（并发合并，重复调用只打一次 IPC）。
 *
 * **必须在 `initAppShell()` 之前 await** —— 否则外壳渲染用的是空字典。
 * 读失败**不抛**：回落跟随系统并记日志。
 */
export function loadLocale(force = false): Promise<LocalePrefs> {
  if (loaded && !force) return Promise.resolve(current);
  if (loading) return loading;

  loading = (async () => {
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const all = await invoke<Record<string, unknown>>('get_settings');
      current = fromStored(all?.[SETTINGS_KEY]);
      loaded = true;
      log(`[ui:locale] 语言已读 ${JSON.stringify(current)}`);
    } catch (e) {
      log(`[ui:locale] 语言读取失败，按跟随系统 ${String(e)}`);
      current = { ...DEFAULT_LOCALE };
    } finally {
      loading = null;
    }
    const code = resolveLocale(current.locale);
    await ensureDict(code);
    applyLocaleToDom(current);
    // 启动时纠正一次 Rust 侧文案。托盘是在 Rust 建窗阶段就建好的，那时
    // 「跟随系统」还没解析出来（见 syncBackendUiText 的注释），只能先按中文建。
    await syncBackendUiText();
    return current;
  })();

  return loading;
}

// ── 翻译 ────────────────────────────────────────────────────────────

/** `{name}` 插值。认不出的占位符**原样保留** —— 静默吞掉会让译文里缺一块。 */
function interpolate(s: string, params?: Record<string, string | number>): string {
  if (!params) return s;
  return s.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const v = params[name];
    return v === undefined ? whole : String(v);
  });
}

/**
 * 取一条文案。
 *
 * 回落链：当前语种 → `zh-CN` → key 本身（并 warn）。
 * 同步函数，前提是 `loadLocale()` 已经 await 过（外壳启动时保证）。
 */
export function t(key: string, params?: Record<string, string | number>): string {
  const primary = dicts[resolved];
  let s = primary?.[key];
  if (s === undefined) s = zhCN[key];
  if (s === undefined) {
    // 用 warn 而不是 log：缺 key 是**作者的错误**，开发时必须在控制台炸出来，
    // 但生产里也不该抛 —— 少一条文案不该白屏。
    console.warn(`[ui:locale] 缺文案 key: ${key}（语言 ${resolved}）`);
    return key;
  }
  return interpolate(s, params);
}

/**
 * 按 key 取**中文真源**的文案，**与当前界面语言无关**。
 *
 * ── 用途只有一个：设置页搜索（方案 §15.2）──────────────────────────
 * 搜索框原来只匹配当前语言的 label/hint，于是**英文界面下搜「卡片」
 * 一条都搜不到** —— 而用户脑子里那个词往往是中文（他就是在中文界面
 * 里学会这个功能的）。中文是 msgid、永远全量，所以拿它当"第二索引"
 * 是白送的能力。
 *
 * ── 为什么不直接把 `dicts` 暴露出去 ─────────────────────────────────
 * 那会让调用方能拿到任意语种的字典，进而写出"按语种分叉"的界面逻辑，
 * 而整套设计的前提是**界面文案只有 `t()` 一个出口**。只开这一个
 * 只读、只查中文的口子，越界成本最高。
 *
 * 找不到返回空串（**不是 key 本身**）：调用方是往搜索索引里拼 haystack，
 * 拼进一个 `settings.field.x.label` 只会让搜 "label" 命中所有字段。
 */
/**
 * 把后端抛回来的错误**变成当前语言的句子**（方案 §13.2）。
 *
 * ── 输入有三种形状 ──────────────────────────────────────────────
 * ① `{"code":"settings.closedSet","msg":"…中文…","p":{…}}`（Rust
 *    `errs::coded_error` 造的）→ 查 `err.<code>` 用 `p` 填空；
 * ② 裸中文串（Rust 侧另外 200 多处没加 code 的）→ **原样返回**；
 * ③ 非字符串（`Error` 对象、`null`、undefined）→ 用 `String(e)` 再走一遍。
 *
 * ── 为什么 ② 是「原样返回」而不是「查不到就显示 key」──────────────
 * 那 200 多处里绝大多数用户一辈子看不到（只落日志）。给它们硬造 key
 * 是纯投入无产出（方案 §13.2 的结论）；而显示中文**至少是能读的**——
 * 显示 `err.xxx` 才是真把人挡在门外。这也是 §6.3 规则 1 的同一条思路。
 *
 * ── 为什么 `p.labelKey` 要在这里再查一次 ────────────────────────
 * `settings.outOfRange` 的参数里字段名是个 **key**（`settings.field.x.label`）
 * 而不是译文：字段名在哪个语种里怎么写，只有前端字典一处真源。
 * 后端把 key 递过来、这里查表，后端就不必知道 8 种语言。
 */
export function errText(e: unknown): string {
  const raw = typeof e === 'string' ? e : String(e);
  // 快速排除：只有以 `{"code":` 开头的才可能是 ① 那种形状。
  // 先做这个前缀判断再去 JSON.parse —— 200 多处裸中文串不该白跑一次解析。
  if (!raw.startsWith('{"code":')) return raw;
  let obj: { code?: unknown; msg?: unknown; p?: unknown };
  try {
    obj = JSON.parse(raw) as typeof obj;
  } catch {
    return raw; // 形状像但不是合法 JSON：当普通文本处理，绝不吞掉原文
  }
  const code = typeof obj.code === 'string' ? obj.code : '';
  const fallback = typeof obj.msg === 'string' ? obj.msg : raw;
  if (!code) return fallback;
  const key = `err.${code}`;
  // 当前语种没这条译文（新加的 code 还没翻）→ 退回中文原文。
  if (dicts[resolved]?.[key] === undefined && zhCN[key] === undefined) return fallback;
  const p: Record<string, string | number> = {};
  const src = (obj.p ?? {}) as Record<string, unknown>;
  for (const [k, v] of Object.entries(src)) {
    if (v === null || v === undefined) continue;
    if (typeof v === 'string' || typeof v === 'number') p[k] = v;
  }
  // 字段名参数是个 key，就地翻成当前语言的字段名。
  if (typeof p.labelKey === 'string') {
    const label = t(p.labelKey);
    delete p.labelKey;
    p.label = label;
  }
  return t(key, p);
}
export function zhText(key: string): string {
  return zhCN[key] ?? '';
}

/**
 * 语言敏感的**并列连接词**。
 *
 * ── 为什么不能写死 `'、'` ────────────────────────────────────────────
 * 中文并列用顿号（`A、B、C`），英文用 `", "`，而西语/法语的**最后一项**要用
 * `" y "` / `" et "`（`a, b y c`）—— 这不是标点偏好，是语法错误：
 * `a, b, c` 在法语里读起来像"列举未完成"。日语、韩语、泰语则都用各自的顿号形。
 *
 * 所以把所有 `join('、')` 换成 `join(listSep())`，一处改、八语种同时对。
 *
 * ── 为什么用 `Intl.ListFormat` 而不是自己写八个分支 ────────────────────
 * WebView2 / Chromium 都自带 CLDR 数据，`ListFormat(locale, {type:'conjunction'})`
 * 直接给出各语种正确的并列式（含西语的 `y`、法语的 `et`、日语的 `、`）。
 * 自己写会漏掉"两项时不用逗号""最后一项的连接词随语种变"这些细节。
 *
 * `type: 'conjunction'` 是"和"的并列；`'unit'` 在中文里是不带顿号的短并列
 * （`3 页 2 图`），所以统计串那类**短度量**用 `unitSep`。
 *
 * 环境不支持 `Intl.ListFormat` 时回落中文顿号（`zh` 也是绝大多数场景的默认）。
 */
function listFormat(type: 'conjunction' | 'unit'): Intl.ListFormat | null {
  try {
    // `conjunction` 用 **long**（`a, b, and c`）：这些串进的是句子和 tooltip，
    // `short` 会给英文 `a, b, & c` —— `&` 在句子里读起来是"和"的缩写，
    // 界面文案里不专业。`unit` 用 short（度量并列不需要连接词）。
    return new Intl.ListFormat(resolved, { style: type === 'unit' ? 'short' : 'long', type });
  } catch {
    /* 极旧 WebView：没有 Intl.ListFormat */
    return null;
  }
}

/** 并列连接词：`a、b、c` / `a, b and c` / `a, b y c`。用于**句子/名词**的并列。 */
export function listSep(): string {
  // 两项时 CLDR 会给出 "、" / ", " / " y " 等；这里返回的是**分隔符本身**，
  // 所以取 formatted 的中间那段 —— 更稳的做法是让调用方用 `joinList`。
  return resolveLocaleSep();
}

function resolveLocaleSep(): string {
  switch (resolved) {
    case 'ja':
    case 'zh-CN':
      return '、';
    case 'ko':
      return ', ';
    case 'th':
      return ' · ';
    default:
      return ', ';
  }
}

/**
 * **分句**之间的分隔（中文全角分号 `；`，其余半角 `; `）。
 *
 * 用途：几个独立的短句/从句拼成一行说明（如设置页测试输出的几段结果）。
 * 与 `listSep` 的区别是语义粒度 —— 顿号连词，分号连句。
 */
export function clauseSep(): string {
  switch (resolved) {
    case 'zh-CN':
      return '；';
    default:
      return '; ';
  }
}

/**
 * **统计串**之间的分隔（中文全角逗号 `，`，其余 `, `）。
 *
 * 用途：`3 页，1.2 MB，用时 4 秒` 这种"若干指标并列"的一行摘要。
 * 中文这里用逗号而不是顿号：顿号读作"和"，逗号读作"接着还有一条"。
 */
export function statSep(): string {
  switch (resolved) {
    case 'zh-CN':
      return '，';
    default:
      return ', ';
  }
}

/** 统计串这类**短度量**的并列（中文不带顿号：`3 页 2 图`；其余语种带逗号）。 */
export function unitSep(): string {
  switch (resolved) {
    case 'zh-CN':
    case 'ja':
      return ' ';
    default:
      return ', ';
  }
}

/**
 * 按当前语言把若干片段并列成一串。
 *
 * 与 `join(listSep())` 的区别：这里走 `Intl.ListFormat`，能正确产出
 * `A, B y C`（西语）/ `A, B et C`（法语）—— `join` 拼不出来，
 * 因为它只会插分隔符、不知道"最后一项前要换连接词"。
 *
 * `type`：`'conjunction'` 用于名词/句子并列；`'unit'` 用于短度量
 * （`3 页 2 图`、`1.2 MB · 3 秒`）。
 */
export function joinList(parts: readonly string[], type: 'conjunction' | 'unit' = 'unit'): string {
  const items = parts.filter((p) => p && p.trim() !== '');
  if (items.length === 0) return '';
  if (items.length === 1) return items[0];
  // ⚠ 中日**不走 ListFormat**：CLDR 给的是 `A、B和C` / `A、B、C`，
  //   而中文界面原来的写法是 `A、B、C`（顿号列到底）。
  //   两点原因：① 顿号列到底在中文里完全成立，加「和」只是另一种写法，
  //   改了没有收益却要重排所有手写文案的语感；② 图谱节点标签、卡片标题行
  //   都在争宽度，「和」白白多一个字。日语的「と」同理。
  if (resolved === 'zh-CN' || resolved === 'ja') {
    return items.join(type === 'unit' ? unitSep() : listSep());
  }
  const lf = listFormat(type);
  if (!lf) return items.join(type === 'unit' ? unitSep() : listSep());
  try {
    return lf.format(items);
  } catch {
    return items.join(type === 'unit' ? unitSep() : listSep());
  }
}

// ── 日期显示（i18n §9.3）────────────────────────────────────────────────
//
// 为什么不用字典 key 拼「{year} 年 {p1} 月」：
// 八种语言的年月写法根本不只两种形状 —— 中文「2026 年 12 月」、英文 "December 2026"、
// 日文「2026年12月」、韩文「2026년 12월」、泰文「ธันวาคม 2026」、德文「Dezember 2026」、
// 西文「diciembre de 2026」、法文「décembre 2026」。用 `{year} 年 {p1} 月` 这种
// 模板，日韩还能对，英德西法只能翻成 "2026 December"（错序）。
// Intl 里这些规则是 ICU 数据自带的，比自己维护 8 套模板可靠。
//
// ⚠ 泰语**不用**佛历（`buddhist: true`）：界面其它地方（卡片时间、日志、文件名）
//   都是公历，只有日历标题用佛历会变成两套年份对不上。宗教历法是显示偏好，不是语言。

let monthYearFmt: Intl.DateTimeFormat | null = null;
let dayFmt: Intl.DateTimeFormat | null = null;
let monthYearFmtFor: LocaleCode | null = null;
let dayFmtFor: LocaleCode | null = null;

/** `2026 年 12 月` / `December 2026` / `2026년 12월` …（`month` 传 **1-12**）。 */
export function formatMonthYear(year: number, month: number): string {
  const loc = currentLocale();
  try {
    if (!monthYearFmt || monthYearFmtFor !== loc) {
      monthYearFmt = new Intl.DateTimeFormat(loc, { year: "numeric", month: "long", calendar: "gregory" });
      monthYearFmtFor = loc;
    }
    // 用「当月 15 日」而不是 1 日：西语/葡语等有「el 1 de enero」这类序数特例，
    // 取月中能避开所有区域规则的月初特判。
    return monthYearFmt.format(new Date(year, month - 1, 15));
  } catch {
    // 老引擎没有 Intl 或者 locale 不被接受：退回 ISO，至少不会显示成乱码
    return `${year}-${String(month).padStart(2, "0")}`;
  }
}

/** `2026-12-07` → `12月7日` / `December 7` / `12월 7일` …（输入必须是 `YYYY-MM-DD`）。 */
export function formatDayLabel(iso: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return iso; // 不是 ISO 就原样返回，别把别的东西吃掉
  const loc = currentLocale();
  try {
    if (!dayFmt || dayFmtFor !== loc) {
      dayFmt = new Intl.DateTimeFormat(loc, { month: "long", day: "numeric", calendar: "gregory" });
      dayFmtFor = loc;
    }
    return dayFmt.format(new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  } catch {
    return iso;
  }
}

/**
 * 复数形（en / de / es / fr 需要；zh / ja / ko / th 只有一类）。
 *
 * 字典里写 `key_one` / `key_other`；zh/ja/ko/th 只写不带后缀的 `key`，
 * 走最后的 `dict[key]` 兜底（CLDR 对它们只产出 `'other'`，也会命中 `key_other`
 * —— 若作者写了的话）。
 *
 * `n` 会自动注入参数表，所以 `t('card.count', { n: 3 })` 与
 * `tn('card.count', 3)` 对同一个 key 是等价的。
 */
export function tn(key: string, n: number, params?: Record<string, string | number>): string {
  let cat = 'other';
  try {
    cat = new Intl.PluralRules(resolved).select(n);
  } catch {
    /* 环境没有 Intl.PluralRules（极旧 webview）：按 other 走 */
  }
  const primary = dicts[resolved];
  const raw = primary?.[`${key}_${cat}`] ?? primary?.[`${key}_other`] ?? primary?.[key];
  if (raw === undefined) return t(key, { ...params, n });
  return interpolate(raw, { ...params, n });
}

// ── 写入 ────────────────────────────────────────────────────────────

/**
 * 改语言：**先写盘，写成功了才重载。**
 *
 * 与 `setAppearance` 的「先落 DOM 再写盘」相反，理由不同：
 * 外观是连续可调的（拖一下就该变色），语言是**离散且要求全量一致**的 ——
 * 界面上出现「半边德文半边中文」比慢 200ms 难受得多。所以这里宁可等一次
 * IPC 往返，也不要「DOM 已经是德文、磁盘还是中文」那种重载后弹回去的状态。
 *
 * 写盘失败：**不重载**，把内存与 DOM 都退回原档并抛给调用方（设置页据此提示）。
 */
export async function setLocale(choice: LocaleChoice): Promise<LocalePrefs> {
  const prev = current;
  current = { locale: choice };
  try {
    await ensureDict(resolveLocale(choice));
    await persist(current);
  } catch (e) {
    current = prev;
    applyLocaleToDom(prev);
    emit();
    log(`[ui:locale] 语言保存失败，保持原语言 ${String(e)}`);
    throw e;
  }
  applyLocaleToDom(current);
  // 切换语言走 `location.reload()`，重载**不会**重建托盘和窗口标题 ——
  // 它们是 Rust 侧的 OS 对象，重载 WebView 碰不到。所以必须在重载前改掉。
  await syncBackendUiText();
  emit();
  reloadPage();
  return current;
}

/**
 * 重载当前页。单独抽出来是为了让测试能替换掉它 ——
 * jsdom 里 `location.reload()` 会抛 "Not implemented"。
 */
function reloadPage(): void {
  try {
    window.location.reload();
  } catch (e) {
    log(`[ui:locale] 重载失败，新语言将在下次启动生效 ${String(e)}`);
  }
}

/**
 * 把**已解析的语种**告诉 Rust，让它把托盘三项、托盘 tooltip、三个小窗标题
 * 一起改掉。
 *
 * 哪些地方需要它：这三处由 Rust 建成（原生菜单项 / Shell 画的 tooltip /
 * `tauri.conf.json` 的窗口标题），前端既改不了也收不到事件 —— 见
 * `src-tauri/src/ui_text.rs` 的文件头注释。
 *
 * **必须传 `resolveLocale()` 的结果，不能传用户选的那一档**：用户选 `system`
 * 时后端认不出系统语言（那套解析在前端），传 `system` 过去只会落回中文。
 *
 * 失败只记日志**不抛**：这是给"界面已经是新语言"补的收尾，它失败最坏的
 * 结果是托盘还留着旧语言，不该因此让整个切换流程报错、更不该阻止重载。
 */
async function syncBackendUiText(): Promise<void> {
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    await invoke('ui_retranslate', { locale: resolveLocale(current.locale) });
  } catch (e) {
    log(`[ui:locale] 通知后端语言失败（托盘/标题会停在旧语言）${String(e)}`);
  }
}

async function persist(p: LocalePrefs): Promise<void> {
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('update_settings', { settingName: SETTINGS_KEY, value: toStored(p) });
  log(`[ui:locale] 语言已保存 ${JSON.stringify(toStored(p))}`);
}

/** 测试 / 换用户时清空单例。 */
export function resetLocale(): void {
  current = { ...DEFAULT_LOCALE };
  resolved = 'zh-CN';
  loaded = false;
  loading = null;
  listeners.clear();
  inflight.clear();
  for (const k of Object.keys(dicts) as LocaleCode[]) {
    if (k !== 'zh-CN') delete dicts[k];
  }
}

/** 字典是否已装配（自检 / 门禁用；避免它们去猜内部状态）。 */
export function localeDictReady(code: LocaleCode): boolean {
  return dicts[code] !== undefined;
}

// ── 静态 HTML 的扫描替换 ────────────────────────────────────────────

/**
 * 把 `<body>` 里带 `data-i18n*` 的静态节点刷成当前语言。**幂等**，可反复调。
 *
 * 四个属性对应四个不同的落点，**必须分开**：
 *   · `data-i18n="key"`           → `textContent`
 *   · `data-i18n-title="key"`     → `title`（悬停提示）
 *   · `data-i18n-aria="key"`      → `aria-label`（读屏）
 *   · `data-i18n-placeholder="key"` → `placeholder`（输入框）
 * 混用会写出「按钮文字被改成 aria-label」这种一眼看不出的错。
 *
 * ⚠ `data-i18n` 用 `textContent` 而**不是** `innerHTML`：这些节点里有些是
 *   `<button class="chip" data-text="…">解释这个概念</button>` —— `data-text`
 *   是**发给模型的中文原句，绝对不能动**，而 `textContent` 只替换可见文字，
 *   天然不会碰属性。反过来若用 `innerHTML`，翻译里一个 `&` 就能把 DOM 弄坏。
 *
 * ⚠ 缺 key 时 `t()` 会回落中文并在控制台 `warn`（见 `t` 的注释），
 *   这里**不吞掉**那个 warn —— 它就是门禁之外的运行时兜底。
 */
export function applyStaticI18n(root: ParentNode = document): number {
  let hits = 0;
  const scan = (attr: string, apply: (el: Element, text: string) => void) => {
    for (const el of root.querySelectorAll(`[${attr}]`)) {
      const key = el.getAttribute(attr);
      if (!key) continue;
      apply(el, t(key));
      hits++;
    }
  };
  scan('data-i18n', (el, text) => {
    el.textContent = text;
  });
  scan('data-i18n-title', (el, text) => {
    el.setAttribute('title', text);
  });
  scan('data-i18n-aria', (el, text) => {
    el.setAttribute('aria-label', text);
  });
  scan('data-i18n-placeholder', (el, text) => {
    el.setAttribute('placeholder', text);
  });
  return hits;
}
