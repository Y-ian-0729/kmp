// KMP 设置页 #/settings
//
// ═══════════════════════════════════════════════════════════════════════════
// 2026-11-16 重构（master 拍板）—— 这一版和上一版的差别，逐条对得上原问题
// ═══════════════════════════════════════════════════════════════════════════
// 原版的问题（审计结论，不是猜的）：
//   ① 26 个字段一条平铺长列表，没有分组标题，找一项要滚着扫；
//   ② 每一行都有自己的「保存」按钮 —— 26 个按钮、26 次点击、26 次网络往返，
//      改三个值要点三下；忘了点哪一行就等于没改（切走页面改动直接丢，无任何提示）；
//   ③ 简单/完整两档是「按行隐藏」，不是导航 —— 而且简单档文案说「三件事」却摆了 4 项；
//   ④ 运行日志（黑匣子）+ 导出日志摆在配置页里，这是调试入口（项目铁律禁止）；
//   ⑤ 「测试连接」只测判读、不测检索 —— 检索 Key 填错只能等真用的时候才发现；
//   ⑥ 判读预设里 deepseek 写的模型是 `deepseek-chat`，而本机账户的 /v1/models
//      根本没有这一个（只有 deepseek-v4-flash / -pro / -flash-vision-exp）
//      ⇒ 用户只是切了一下「判读提供方」，模型就被改成必然 404 的值；
//   ⑦ 没有「恢复默认值」、没有搜索、没有「哪些是技术参数」的区分。
//
// 这一版的做法（每条都对应上面一条）：
//   ① 6 个分组 + 顶部搜索框 + 「常用 / 全部」两级密度；
//   ② **即时保存**（select/开关立刻存，文本框停手 0.6s 存），右上角「已保存 · 撤销」
//      2.6 秒内可反悔；切页前把未落地的改动立刻冲刷出去。全页 0 个保存按钮；
//   ③ 删掉两档按钮，换成「常用 / 全部」—— 这不是推翻 2026-10-22 那个需求，
//      而是它的替代：那个需求要的是"别被一堆项吓退"，搜索+常用档做得更好，
//      且不再有"两个档位文案与实现不一致"的坑；
//   ④ 运行日志整块删除。真出错时，错误条里才冒出「导出诊断包」一个按钮；
//   ⑤ 新增「测试检索」按钮（后端 test_search_connection，只读、不进缓存）；
//   ⑥ 预设模型改成 `deepseek-v4-flash-vision-exp`，与后端 default_settings 对齐；
//   ⑦ 每行齿轮菜单可「恢复默认 / 复制设置名」；纯技术参数收进「全部」。
//
// 权威依据（本项目自己调研过的四份规范，都在 2026-11-16 的调研报告里）：
//   · WinUI《Guidelines for app settings》：「改了就应该立刻生效，不要确认按钮」
//     「相关的设置放进同一个分组标题下」「设置项总数尽量控制在四五个以内」；
//   · Apple HIG《Settings》：「尽量减少设置数量」「能在别处检测到的就不要问用户」；
//   · VS Code 设置文档：「设置改动即时应用」「改过的项有标记」「齿轮菜单可恢复默认值」
//     「搜索框支持 @modified 之类过滤器」「高级项默认不出现」；
//   · GNOME HIG：破坏性操作优先给「撤销」而不是确认框。
// 这四条正好一一对应上面 ②⑦①④ 的做法。
//
// 纪律（与上一版一致，不许破）：
//   · 界面上不出现日志 / 自检 / 调试入口；
//   · 取不到就显示「—」，绝不编数字（关于块的卡片数就是读不到显示 0 并注明）；
//   · 每一个 catch 都要有 UI 动作（phase5 的 C2 静态扫描会查）。

import { invoke } from "@tauri-apps/api/core";
import { createIcon } from '../icons';
import { textSizeControl } from '../text-size';
import { log as log } from "../log";
import type { TrashEntry } from "../types";
import { resetShelfCache } from "../study/shelf-store";
import {
  TRASH_WARN_BYTES,
  emptyTrash,
  humanBytes,
  humanWhen,
  loadTrash,
  purgeFromTrash,
  restoreFromTrash,
} from "../study/trash-store";
// 2026-10-22（清单第 9 条）：录制/应用逻辑与首页共用同一份实现，见 app/hotkey-record.ts
import {
  applyHotkeyText,
  applyLassoModeHotkeyText,
  beginHotkeyRecord,
} from "../hotkey-record";
// 键位变更广播（顶栏按钮与其它窗口都在听）—— 与 TopBar 里的常量是同一个字符串
import { HOTKEY_CHANGED_EVENT } from "../components/TopBar";
// 2026-11-14 批 5-A：外观（深色 / 浅色 / 跟随系统）。
// 与书架、笔盒同一套路：模块级单例 + 订阅广播，存 settings.json。
import {
  appearancePrefs,
  flushAppearance,
  loadAppearance,
  resolveTheme,
  setAppearance,
  subscribeAppearance,
  type ThemeChoice,
} from "../appearance";
// 2026-12-07 · i18n P1：界面语言（9 档：跟随系统 + 8 语种）。
// 与外观同一套路（模块级单例 + 订阅广播 + 存 settings.json），但切换后要重载整页。
import { clauseSep, errText, loadLocale, LOCALE_CHOICES, LOCALE_NAMES, localePrefs, resolveLocale, setLocale, subscribeLocale, t, type LocaleChoice, zhText } from "../locale";

// ───────────────────────────────────────────────────────────────────────────
// 字段描述
// ───────────────────────────────────────────────────────────────────────────

/**
 * 分组 id。顺序即渲染顺序。
 */
type GroupId = 'keys' | 'vault' | 'judge' | 'search' | 'capture' | 'answer';

/**
 * 分组标题与说明。
 *
 * ★ 2026-12-07 · i18n P3：`title` / `desc` 从字面量改成了 **key + getter**。
 *
 * ── 为什么用 getter，而不是把读取点改成 `t(g.titleKey)` ────────────────
 * `g.title` / `g.desc` 在文件里被读 4 次（渲染、搜索过滤、分组显隐），
 * 逐个改会让 diff 里混进与文案无关的改动。getter 让**读取语法完全不变**，
 * 于是 diff 里只有"字面量换成 key"这一种改动，review 时看得清。
 *
 * ── 为什么不一次性 map 出来 ────────────────────────────────────────────
 * 语言切换走 `location.reload()`，一次性 map 也能工作。但 getter 在测试里
 * 更安全：`setLocale('en')` 之后不用重演启动流程也能读到新语言。
 */
interface GroupDef {
  id: GroupId;
  titleKey: string;
  descKey: string;
  /** 分组标题（按当前语言）。 */
  readonly title: string;
  /** 一句话讲清这一组在管什么（按当前语言）。 */
  readonly desc: string;
}

type FieldDef = {
  name: string;
  /** 文案 key（`settings.field.<name>.label`）。用 `label` 读译文，不要直接读它。 */
  labelKey: string;
  /**
   * 控件形态：
   * - toggle   开关（布尔值）—— 推荐做法就是给二元项用开关，不是下拉 true/false
   * - select   枚举
   * - input    文本 / 数字
   * - password 密钥（不回填明文，只显示「已配置」）
   * - textarea 多行长文本
   * - model    模型名（下拉，选项来自这一家的 /models；取不到就退化成手填）
   */
  type: 'toggle' | 'select' | 'input' | 'password' | 'textarea' | 'model';
  options?: string[];
  /**
   * 选项的显示文案（值 → 文案 key，如 `settings.field.lasso_mode.opt.rect`）。
   * 不填就显示原值 —— 枚举值要给人看时用这个，**不要为了好看去改存储值**
   * （settings.json 里必须是稳定的英文/短标识）。
   */
  optionLabelKeys?: Record<string, string>;
  /** judge_provider / search_provider 切换时自动填充 base_url / model_name 预设 */
  presetKey?: string;
  /** 归属分组 */
  group: GroupId;
  /**
   * 技术参数：只在「全部」密度下显示。
   * 判据是「普通用户不会主动想改它，改了也说不清效果」——不是「高级所以藏起来」。
   */
  advanced?: boolean;
  /** 这一项是干什么的（一行内说清；不清楚就别加，宁可不写） */
  hintKey?: string;
  /** 数字型：整数 or 两位小数（前者用后端 settings_field_bounds 的 min/max） */
  numeric?: 'int' | 'decimal';
  /** 值的单位 key（数字框右侧的小字） */
  unitKey?: string;

  // ── 三个 getter：读取语法与原字面量一致，值随当前语言变 ────────────────
  /** 字段名（按当前语言）。缺译文时 `t()` 回落中文，再回落 key。 */
  readonly label: string;
  /** 一行说明（按当前语言）。没写 `hintKey` 时是空串。 */
  readonly hint: string;
  /** 单位（按当前语言）。没写 `unitKey` 时是 undefined。 */
  readonly unit: string | undefined;
  /** 枚举选项的显示文案（值 → 译文）。没写 `optionLabelKeys` 时是 undefined。 */
  readonly labels: Record<string, string> | undefined;
};

/** 写定义时的形态：只有 key，没有译文 getter（`label: '中文'` 会编译报错）。 */
type FieldInit = Omit<FieldDef, 'label' | 'hint' | 'unit' | 'labels'>;

/**
 * 给一组定义补上「按当前语言读」的 getter。
 *
 * 两种定义共用这一个函数：`titleKey/descKey` 与 `labelKey/hintKey/unitKey/labels`。
 * 不写两份是因为它们要处理的是同一件事 —— **把 key 变成当前语言的字符串**，
 * 而 `unit`/`labels` 的"可能不存在"这一层，两份实现迟早会写出细微差别
 * （一份返回 `''`、一份返回 `undefined`，然后 `if (def.unit)` 在两个页面里
 * 表现不一致）。
 *
 * 为什么入参和出参是两个类型：写定义时**只能**写 key（写 `label: '中文'`
 * 就该编译报错，否则下次有人照着旧写法加字段，那个字段永远不会被翻译，
 * 而它看起来"能用"），读的时候**必须**是 string（否则每个读取点都要
 * `def.label!`）。所以入参是 `*Init`（只有 key），出参是完整类型。
 */
function withI18n<In extends object, Out>(
  defs: In[],
  spec: Record<string, (d: In) => unknown>,
): Out[] {
  for (const d of defs) {
    for (const [prop, resolve] of Object.entries(spec)) {
      Object.defineProperty(d, prop, {
        get: () => resolve(d),
        enumerable: true,
        configurable: true,
      });
    }
  }
  return defs as unknown as Out[];
}

/** 把一个「值 → key」的映射翻成「值 → 译文」。`undefined` 原样透传。 */
function translateMap(
  m: Record<string, string> | undefined,
): Record<string, string> | undefined {
  if (!m) return undefined;
  const out: Record<string, string> = {};
  for (const [k, key] of Object.entries(m)) out[k] = t(key);
  return out;
}

/** 写定义时的形态：只有 key，没有译文 getter。 */
type GroupInit = Omit<GroupDef, 'title' | 'desc'>;

/** 分组标题与说明。`desc` 一句话讲清这一组在管什么。 */
const GROUPS: GroupDef[] = withI18n<GroupInit, GroupDef>(
  [
  // ★ 2026-12-02：「API Key」提到整页最上面（在「外观」之前）。
  //   为什么它该在最前面：没有 Key，这个应用连一句话都问不出来 —— 圈选判读、主对话、
  //   检索全部停摆。其它每一项（用哪个模型、圈选画成什么样、卡片存哪）都是**在能用的
  //   前提下**才谈得上的偏好。以前 Key 埋在「判读模型」「联网检索」两组的第三行，
  //   新用户开屏后要先滚过记忆库和一整组技术参数，才看到"原来还要填这个"。
  //   ⚠ 这一改动把「外观」从第一块挤到了下面，是有意为之：外观是"看着不舒服就会去找"
  //     的偏好，而 Key 是"不填就什么都不能做"的前置条件 —— 前者可以滚一下，后者不行。
  { id: 'keys', titleKey: 'settings.group.keys.title', descKey: 'settings.group.keys.desc' },
  { id: 'vault', titleKey: 'settings.group.vault.title', descKey: 'settings.group.vault.desc' },
  { id: 'judge', titleKey: 'settings.group.judge.title', descKey: 'settings.group.judge.desc' },
  { id: 'search', titleKey: 'settings.group.search.title', descKey: 'settings.group.search.desc' },
  { id: 'capture', titleKey: 'settings.group.capture.title', descKey: 'settings.group.capture.desc' },
  { id: 'answer', titleKey: 'settings.group.answer.title', descKey: 'settings.group.answer.desc' },
  ],
  {
    title: (d) => t(d.titleKey),
    desc: (d) => t(d.descKey),
  },
);

/**
 * provider → base_url + model_name 预设（与 settings.rs 的 JUDGE_PROVIDERS 闭集对齐）。
 *
 * ⚠ 2026-11-16 修正：deepseek 的 model_name 原为 `deepseek-chat`，而本机账户
 *   `/v1/models` 只返回 deepseek-v4-flash / deepseek-v4-pro / deepseek-v4-flash-vision-exp，
 *   **没有 deepseek-chat**。也就是说：用户只是把「判读提供方」切到 deepseek，
 *   模型名就会被改成必然 404 的值，然后判读静默降级 —— 他完全看不出是自己"切坏了"。
 *   现在这里与后端 `default_settings().judge_model_name` 是同一个字符串。
 */
const PROVIDER_PRESETS: Record<string, { base_url: string; model_name: string }> = {
  deepseek: { base_url: 'https://api.deepseek.com/v1', model_name: 'deepseek-v4-flash-vision-exp' },
  openai: { base_url: 'https://api.openai.com/v1', model_name: 'gpt-4o-mini' },
  anthropic: { base_url: 'https://api.anthropic.com/v1', model_name: 'claude-3-5-sonnet' },
  qwen: { base_url: 'https://dashscope.aliyuncs.com/compatible-mode/v1', model_name: 'qwen-turbo' },
  zhipu: { base_url: 'https://open.bigmodel.cn/api/paas/v4', model_name: 'glm-4-flash' },
  ollama: { base_url: 'http://127.0.0.1:11434/v1', model_name: 'qwen2.5:1.5b' },
};

/** 检索 provider → base_url 预设（与 settings.rs 的 SEARCH_PROVIDERS 闭集对齐） */
const SEARCH_PRESETS: Record<string, { base_url: string }> = {
  bocha: { base_url: 'https://api.bochaai.com' },
  qianfan: { base_url: 'https://qianfan.baidubce.com' },
};

/**
 * 检索 provider 的**人话名字**。
 *
 * 为什么需要：Keys 互不通用，填错只会得到 401。选项里的 `bocha` / `qianfan`
 * 是闭合代号，直接摆在提示里读起来像变量名，所以单独映射一遍。
 * ⚠ 新增 provider 时这里必须同步加，且与 `SEARCH_PRESETS` 的键集合保持一致。
 */
// 2026-12-07 · i18n：**这两条不翻**（品牌名）。`博查 Bocha` 里本来就有英文，
// 译成 `Bocha Search` 反而让中文用户认不出这就是他注册过的那一家；
// `百度千帆` 的官方英文名是 `Baidu Qianfan`，但用户在这两个平台上看到的
// 都是中文名 + 英文代号，照抄最省事。术语表 `glossary.md` 的「专有名词」一条。
// i18n-keep
const SEARCH_PROVIDER_NAMES: Record<string, string> = {
  bocha: '博查 Bocha', // i18n-keep
  qianfan: '百度千帆', // i18n-keep
};

/**
 * P0-3.2：首次开启联网的隐私告知文案（用户确认后才允许存为 true）。
 *
 * ⚠ 必须是函数，不能是常量：模块级常量在**导入时**求值，那一刻 `loadLocale()`
 * 还没跑完，`t()` 只能拿到中文 —— 界面已经是英文、弹出来的告知还是中文。
 * 这个坑在 i18n P3 之前一直存在（因为只有中文一份），改成多语种后才暴露。
 */
function searchPrivacyNotice(): string {
  return t('settings-ui.SEARCH_PRIVACY_NOTICE.01');
}

/**
 * 全部设置项的权威定义。
 * 为什么把注释写得这么散：这些 label 是用户唯一能看到的解释。历史上出过的错
 * 全都是「label 说得含糊 → 用户以为它管 A，其实管 B」。写清楚比写短重要。
 */
const FIELD_DEFS: FieldDef[] = withI18n<FieldInit, FieldDef>(
  [
  // ── API Key（整页最上面）────────────────────────────────────────────────
  // ★ 2026-12-02：两个 api_key 从「判读模型」「联网检索」组里**移**到这里。
  //
  //   ⚠ 是"移"不是"复制"：同一个字段在两处各渲染一次，就会有两个控件写同一个值，
  //     保存后一个框清空、另一个框还留着旧输入 —— 用户会以为其中一个是假的。
  //     （「圈选快捷键」当年就是因为这个理由没进 FIELD_DEFS，单独手写了一块。）
  //
  //   为什么这两行单独成组：它们是**前置条件**，不是偏好。见 GROUPS 里 keys 的注释。
  //   为什么没有跟着把 provider 下拉也搬上来：那会变成同一个字段的第二份控件
  //   （上面那条），而且"换哪一家"本来就得连着看模型名/检索条数，留在原组更连贯。
  //   这里的补偿是：每行下面明确写出"当前属于哪一家"，并提供一键去那一家取 Key。
  { name: 'judge_api_key', labelKey: 'settings.field.judge_api_key.label', type: 'password', group: 'keys',
    hintKey: 'settings.field.judge_api_key.hint' },
  { name: 'search_api_key', labelKey: 'settings.field.search_api_key.label', type: 'password', group: 'keys',
    hintKey: 'settings.field.search_api_key.hint' },

  // ── 记忆库 ────────────────────────────────────────────────────────────
  // ★ Cycle 41：原来叫「Vault 路径」—— 「Vault」是内部叫法，而全站（侧边栏/记忆库页/联想展开）
  //   一律说「记忆库」。同一个东西两个名字，用户得自己猜它们是一回事。
  { name: 'vault_path', labelKey: 'settings.field.vault_path.label', type: 'input', group: 'vault',
    hintKey: 'settings.field.vault_path.hint' },
  { name: 'auto_recall', labelKey: 'settings.field.auto_recall.label', type: 'toggle', group: 'vault',
    hintKey: 'settings.field.auto_recall.hint' },
  { name: 'recall_top_k', labelKey: 'settings.field.recall_top_k.label', type: 'input', group: 'vault', advanced: true,
    numeric: 'int', unitKey: 'settings.field.recall_top_k.unit',
    hintKey: 'settings.field.recall_top_k.hint' },

  // ── 判读模型 ──────────────────────────────────────────────────────────
  { name: 'judge_provider', labelKey: 'settings.field.judge_provider.label', type: 'select', group: 'judge',
    options: ['deepseek', 'openai', 'anthropic', 'qwen', 'zhipu', 'ollama'],
    presetKey: 'judge_provider',
    hintKey: 'settings.field.judge_provider.hint' },
  { name: 'judge_base_url', labelKey: 'settings.field.judge_base_url.label', type: 'input', group: 'judge',
    hintKey: 'settings.field.judge_base_url.hint' },
  // ★ 2026-12-02：`judge_api_key` 已移到整页最上面的「API Key」组（见 FIELD_DEFS 开头）。
  //   这里不留副本 —— 同字段两个控件会互相覆盖，见那里的注释。
  // ★ 2026-11-16 第二批（master 拍板「甲」）：模型名从"手打"改成"下拉"。
  //   手打的代价：写错一个字母就永远判读失败，而错误信息是远端的 404，用户看不出是拼错。
  //   下拉的选项来自这一家自己的 /models（只能由用户点「取模型清单」触发，见下方按钮）。
  //   ⚠ 仍然允许手填：自建中转站/私有部署的模型名在公开清单里没有。
  { name: 'judge_model_name', labelKey: 'settings.field.judge_model_name.label', type: 'model', group: 'judge',
    hintKey: 'settings.field.judge_model_name.hint' },
  { name: 'judge_vision_enabled', labelKey: 'settings.field.judge_vision_enabled.label', type: 'toggle', group: 'judge',
    hintKey: 'settings.field.judge_vision_enabled.hint' },
 // 关推理（默认开）。实测开推理时思维链打满输出预算 → 正文被截断、
  // 追问 chips 出不来、耗时 21s 越过 15s 超时；关掉后 3.3s 且正文完整。
  // ★ 2026-11-16 第二批（master 拍板「甲」）：不再"只在 deepseek 时下发"——
  //   现在按判读提供方自动换成那一家的官方字段（见 judge crate 的 thinking_off_field），
  //   换家不用用户重新学。型号本身关不掉时（智谱 5.3 系、千问个别型号）由后端
  //   settings_thinking_hint 给出原因，界面置灰并写明，不假装能关。
  { name: 'judge_disable_thinking', labelKey: 'settings.field.judge_disable_thinking.label', type: 'toggle', group: 'judge',
    hintKey: 'settings.field.judge_disable_thinking.hint' },
  { name: 'judge_timeout_ms', labelKey: 'settings.field.judge_timeout_ms.label', type: 'input', group: 'judge', advanced: true,
    numeric: 'int', unitKey: 'settings.field.judge_timeout_ms.unit',
    hintKey: 'settings.field.judge_timeout_ms.hint' },
  { name: 'judge_retries', labelKey: 'settings.field.judge_retries.label', type: 'input', group: 'judge', advanced: true,
    numeric: 'int', unitKey: 'settings.field.judge_retries.unit',
    hintKey: 'settings.field.judge_retries.hint' },
  { name: 'judge_embedded_model_name', labelKey: 'settings.field.judge_embedded_model_name.label', type: 'input', group: 'judge', advanced: true,
    hintKey: 'settings.field.judge_embedded_model_name.hint' },

  // ── 联网检索 ──────────────────────────────────────────────────────────
  { name: 'search_enabled', labelKey: 'settings.field.search_enabled.label', type: 'toggle', group: 'search',
    hintKey: 'settings.field.search_enabled.hint' },
  { name: 'search_provider', labelKey: 'settings.field.search_provider.label', type: 'select', group: 'search',
    options: ['bocha', 'qianfan'], presetKey: 'search_provider',
    hintKey: 'settings.field.search_provider.hint' },
  // ★ 2026-12-02：`search_api_key` 已移到整页最上面的「API Key」组。
  { name: 'search_base_url', labelKey: 'settings.field.search_base_url.label', type: 'input', group: 'search', advanced: true,
    hintKey: 'settings.field.search_base_url.hint' },
  { name: 'search_top_k', labelKey: 'settings.field.search_top_k.label', type: 'input', group: 'search', advanced: true,
    numeric: 'int', unitKey: 'settings.field.search_top_k.unit',
    hintKey: 'settings.field.search_top_k.hint' },
  { name: 'search_timeout_ms', labelKey: 'settings.field.search_timeout_ms.label', type: 'input', group: 'search', advanced: true,
    numeric: 'int', unitKey: 'settings.field.search_timeout_ms.unit',
    hintKey: 'settings.field.search_timeout_ms.hint' },

  // ── 圈选与悬浮球 ──────────────────────────────────────────────────────
 // 圈选方式（master 2026-11-11 拍板）：三选一，默认自定义。
  // 存的是英文标识（与 settings.rs 的 LASSO_MODES、capture.rs 的模式分派同源），
  // 显示走 labels —— 三处必须逐字一致，否则"选了矩形还是手绘"（会静默回落 free）。
  { name: 'lasso_mode', labelKey: 'settings.field.lasso_mode.label', type: 'select', group: 'capture',
    options: ['free', 'rect', 'ellipse'],
    optionLabelKeys: { free: 'settings.field.lasso_mode.opt.free', rect: 'settings.field.lasso_mode.opt.rect', ellipse: 'settings.field.lasso_mode.opt.ellipse' },
    hintKey: 'settings.field.lasso_mode.hint' },
  // 圈选遮罩样式：七种描边在不同底色/内容上各有胜负，所以做成可切换而不是写死一种。
  // 存的是英文标识（与 settings.rs 的 MASK_STYLES、capture.rs 的 MASK_PRESETS 同源）。
  { name: 'mask_style', labelKey: 'settings.field.mask_style.label', type: 'select', group: 'capture',
    options: ['double', 'ants', 'hairline', 'glow', 'marker', 'neon', 'legacy'],
    optionLabelKeys: {
      double: 'settings.field.mask_style.opt.double',
      ants: 'settings.field.mask_style.opt.ants',
      hairline: 'settings.field.mask_style.opt.hairline',
      glow: 'settings.field.mask_style.opt.glow',
      marker: 'settings.field.mask_style.opt.marker',
      neon: 'settings.field.mask_style.opt.neon',
      legacy: 'settings.field.mask_style.opt.legacy',
    },
    hintKey: 'settings.field.mask_style.hint' },
  // 圈选改造 B3：本地认字（选区 OCR），**默认关**。
  // 关掉后探针不读图、不跑 WinRT/Paddle，文字证据只可能来自「选中文本」。
  { name: 'local_ocr_enabled', labelKey: 'settings.field.local_ocr_enabled.label', type: 'toggle', group: 'capture',
    hintKey: 'settings.field.local_ocr_enabled.hint' },
 // · 阶段 D：悬浮球开关（保存时联动 ball_set_visible 命令即时显隐）
  { name: 'ball_enabled', labelKey: 'settings.field.ball_enabled.label', type: 'toggle', group: 'capture',
    hintKey: 'settings.field.ball_enabled.hint' },

  // ── 回答与记忆 ────────────────────────────────────────────────────────
  // B10：判读提示词版本。改这里等于改「模型怎么组织答案」，不是改功能开关。
  { name: 'prompt_variant', labelKey: 'settings.field.prompt_variant.label', type: 'select', group: 'answer',
    options: ['standard', 'concise', 'skeleton', 'minimal', 'custom'],
    optionLabelKeys: { standard: 'settings.field.prompt_variant.opt.standard', concise: 'settings.field.prompt_variant.opt.concise', skeleton: 'settings.field.prompt_variant.opt.skeleton', minimal: 'settings.field.prompt_variant.opt.minimal', custom: 'settings.field.prompt_variant.opt.custom' },
    hintKey: 'settings.field.prompt_variant.hint' },
  // 仅当上面选 custom 时生效：替换 prompt 里「回答规范」那一段（其余证据/参考资料/
  // 结构化块仍由系统拼接，不会被模板改坏）。留空则回落 standard。
  { name: 'prompt_custom', labelKey: 'settings.field.prompt_custom.label', type: 'textarea', group: 'answer', advanced: true,
    hintKey: 'settings.field.prompt_custom.hint' },
  // 批 C2（2026-09-27）：回答与「参考资料 / 相关记忆」的关联强度。
  // 依据：用户报障「回答过于依赖圈选外的背景，关联只能有最后一小段话」。
  { name: 'answer_bg_link', labelKey: 'settings.field.answer_bg_link.label', type: 'select', group: 'answer',
    options: ['off', 'tail', 'strong'],
    optionLabelKeys: { off: 'settings.field.answer_bg_link.opt.off', tail: 'settings.field.answer_bg_link.opt.tail', strong: 'settings.field.answer_bg_link.opt.strong' },
    hintKey: 'settings.field.answer_bg_link.hint' },
  // 阶段 G（拍板 #1）：关系生产模式
  { name: 'relation_mode', labelKey: 'settings.field.relation_mode.label', type: 'select', group: 'answer',
    options: ['manual', 'confirm', 'judge', 'offline'],
    optionLabelKeys: { manual: 'settings.field.relation_mode.opt.manual', confirm: 'settings.field.relation_mode.opt.confirm', judge: 'settings.field.relation_mode.opt.judge', offline: 'settings.field.relation_mode.opt.offline' },
    hintKey: 'settings.field.relation_mode.hint' },
  // 谱系连线：**默认关**（master 拍板）。开 = 同一个 ISCED 谱系下的卡之间也画一条灰点线。
  // 为什么单独一个开关：实测纯按学科连线会让图密一倍多（25 条 vs 11 条），
  // 且"同属材料学"不等于"相关"，所以它必须由用户自己决定要不要看。
  { name: 'domain_link_enabled', labelKey: 'settings.field.domain_link_enabled.label', type: 'toggle', group: 'answer', advanced: true,
    hintKey: 'settings.field.domain_link_enabled.hint' },
 // ★ 2026-11-12 · （原话：「这个相似度的值要可以自定义」）：
  //   图谱上「相似连线」的门槛。分数范围 0.30~0.99，默认 0.70。
  //   填高了线少而精，填低了线多而杂（0.62 时 16 根、0.70 时 9 根，是实测出来的）。
  { name: 'similar_threshold', labelKey: 'settings.field.similar_threshold.label', type: 'input', group: 'answer', advanced: true,
    numeric: 'decimal',
    hintKey: 'settings.field.similar_threshold.hint' },
  ],
  {
    label: (d) => t(d.labelKey),
    hint: (d) => (d.hintKey ? t(d.hintKey) : ''),
    unit: (d) => (d.unitKey ? t(d.unitKey) : undefined),
    labels: (d) => translateMap(d.optionLabelKeys),
  },
);

/**
 * 说明：`type: 'toggle'` 的项就是布尔值。这里不再维护一份独立的「布尔字段名集合」——
 * 上一版分了 BOOL_FIELDS / NUMBER_FIELDS 两个 Set，结果是**控件类型、集合、后端类型
 * 三处各写一遍**，加一个字段忘了同步就会静默存成字符串 "false"（truthy！）。
 * 现在唯一判据是 `def.type`，`def.numeric` 只用来决定输入校验规则。
 */

/**
 * · 阶段 D：设置项与运行时联动的权威映射。
 *
 * 为什么只有 `ball_enabled` 一项：其余设置都是「下一次判读/下一次检索时读一次」，
 * 天然即时生效；只有悬浮球是**已经在屏幕上的东西**，改完必须主动让它显隐，
 * 否则界面说存好了、球还在那儿 —— 静默失效。
 */
const RUNTIME_LINK: Partial<Record<string, (v: boolean) => Promise<unknown>>> = {
  ball_enabled: (v) => invoke('ball_set_visible', { visible: v }),
};

/** 「已保存 · 撤销」的存留时长（毫秒）。2.6s：够看清、又不至于一直挡着。 */
const UNDO_MS = 2600;

/** 文本类控件停手多久才存（毫秒）。选/开关不受这个限制，改完立刻存。 */
const TEXT_DEBOUNCE_MS = 600;

/**
 * 数字字段的合法区间（后端 `settings_field_bounds` 下发，这里只做展示兜底）。
 *
 * ⚠ 这里**没有 `unit`**（2026-12-07 · i18n P4 改）：单位是**界面文案**，
 * 后端不再下发中文单位（原先是 `"条"`/`"毫秒"`/`"次"` 三个中文字面量），
 * 改由字段定义的 `unitKey` 查字典（`def.unit`）。后端只回 min/max 这种纯数字。
 * 这样「毫秒」在英文里是 `ms`、日语 `ミリ秒`，后端不需要知道当前语言。
 */
type Bounds = { min: number; max: number };

// ───────────────────────────────────────────────────────────────────────────
// 小工具
// ───────────────────────────────────────────────────────────────────────────

/** 建元素 + 设类名/文本，一行搞定（本文件高频用）。 */
function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  cls?: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined) n.textContent = text;
  return n;
}

/** 把后端值转成「人能读的样子」（关于块用；取不到就 —）。 */
function showOrDash(v: unknown): string {
  if (v === null || v === undefined) return '—';
  const s = String(v).trim();
  return s === '' ? '—' : s;
}

/**
 * T42 · ③-4：运行平台（**只取一次**，`load()` 里在渲染字段**之前**拉好）。
 *
 * 为什么要它：`ball_enabled`（悬浮球开关）在平板上**恒无效**（master 拍板"平板上不要球"）
 * ⇒ 应当**置灰 + 一句话说明**，而不是让它"点了保存、界面说成功、球毫无变化"
 * （这正是本项目最忌的**静默失效**）。
 *
 * ⚠ 判据来自后端 `platform_info()` 的**编译期 `cfg!`** —— 不用 UA 嗅探（UA 会变、可改），
 *   也不用"试着调一次看报不报错"（**T38 的教训**：`hide()` 在平板上是 no-op 却**不报错**，
 *   "no-op 但不报错"是这类 API 的常态 ⇒ 探测不出东西）。
 */
let platformIsAndroid = false;

/** 拉一次平台信息。失败按**桌面**处理（桌面是默认形态，不会因此多灰掉任何东西）。 */
async function probePlatform(): Promise<void> {
  try {
    const p = await invoke<{ android?: boolean }>('platform_info');
    platformIsAndroid = p?.android === true;
  } catch (e) {
    console.error('[page:settings] platform_info 失败，按桌面处理:', e);
  }
}

/**
 * 平板上无效的设置项 → 一句「为什么无效」。
 *
 * 为什么要写原因：只是置灰而不说原因，用户会以为程序坏了。
 * ⚠ 这里**不是**"平板上不常用所以藏起来"，每一条都是真的用不了。
 */
function androidNoEffect(name: string): string | undefined {
  switch (name) {
    case 'local_ocr_enabled':
      return t('settings-ui.ANDROID_NO_EFFECT.01');
  // ★★ 2026-11-20：这里**删掉了四条**（`lasso_mode` / `mask_style` /
  //   `prompt_variant` / `prompt_custom`）—— 它们原来写着"平板上无效"，
  //   但今天这批改动把接线补上了，**再说无效就是反着谎报**：
  //   · `lasso_mode` / `mask_style`：平板圈选层（`CircleOverlay.kt`）现在
  //     照这两个值画（三种画法 + 七档描边 + 圈外压暗），参数从同一份
  //     `settings.json` 读（`LassoPrefs.kt`），与电脑端逐档对齐；
  //   · `prompt_variant` / `prompt_custom`：学习区那条判读链
  //     （`study/explain.rs`）以前压根不读设置，现在照 `mainchat.rs` 的
  //     口径接上了（连同 `answer_bg_link` / `judge_retries` / 联网检索）。
  //   ⚠ 以后取消某个平台的某项能力时，**必须同步加回这里**；
  //     加了能力却忘了删，比没加更糟 —— 用户会照提示以为"反正没用"而不去设。
  // ★ 2026-11-20：**`ball_enabled` 之前漏了** —— 上面的注释早就写着「平板上
  //   恒无效 ⇒ 应当置灰 + 一句话说明」，但字典里一直没有它，于是平板上这颗开关
  //   可以点、点了真的去调 `ball_set_visible`、界面说保存成功，而球毫无变化。
  //   平板上真正画球的是原生层（`ScreenCircleBall.kt`，由无障碍服务绘制），
  //   跟这里要改的那个 WebView 小球窗口不是同一个东西 ⇒ 无论怎么拨都没反应。
  //   这就是本项目最忌的静默失效，补上它。
    case 'ball_enabled':
      return t('settings-ui.ANDROID_NO_EFFECT.02');
    default:
      return undefined;
  }
}

// ───────────────────────────────────────────────────────────────────────────
// 页面
// ───────────────────────────────────────────────────────────────────────────

export class Settings {
  private root: HTMLElement;
  /** 是否正在录制快捷键（防止重复进入 / 重复注册监听） */
  private recording = false;
  /**
   * 是否正在录制「圈选方式切换键」（2026-11-19 · m09928）。
   *
   * 为什么不复用上面的 `recording`：两块是独立的功能，共用一个标志会导致
   * "录 A 的时候点 B 的录制按钮毫无反应"（而且不报错）—— 典型的静默失效。
   * 后端 `suspend_hotkey` 现在两把都摘、`resume_hotkey` 两把都挂，
   * 所以两边同时录也不会互相踩（谁先结束谁先恢复，另一个结束时再恢复一次，幂等）。
   */
  private recordingMode = false;
  /** 外观订阅的退订句柄（`unmount` 里必须调，否则路由切走后回调仍会跑）。 */
  private appearanceUnsub: (() => void) | null = null;

  /** 语言订阅的退订句柄（同上；2026-12-07 · i18n P1）。 */
  private languageUnsub: (() => void) | null = null;

  /** 后端返回的当前值（掩码视图：api_key 已配置是 `***`）。保存成功后同步更新。 */
  private values: Record<string, unknown> = {};
  /** 数字字段的合法区间（后端下发；拉不到就退化成"不校验上下限但仍校验是数字"）。 */
  private bounds: Record<string, Bounds> = {};

  /** 「常用 / 全部」：默认常用（= 隐藏 advanced 项）。 */
  private density: 'common' | 'all' = 'common';
  /** 搜索框内容（小写、已 trim）。空串 = 不过滤。 */
  private filter = '';
  private disposed = false;
  private navFrame = 0;
  private sections: { button: HTMLButtonElement; selector: string; target?: HTMLElement }[] = [];

  private onSearchKey = (event: KeyboardEvent) => {
    if (this.disposed || event.defaultPrevented || event.isComposing || event.altKey || event.shiftKey ||
        !(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 'f' ||
        document.querySelector('dialog[open], [aria-modal="true"]:not([hidden])')) return;
    const input = this.root.querySelector<HTMLInputElement>('#settings-search');
    if (!input) return;
    event.preventDefault();
    input.focus({ preventScroll: true });
    input.select();
  };

  private syncSections = () => {
    if (this.navFrame || this.disposed) return;
    this.navFrame = requestAnimationFrame(() => {
      this.navFrame = 0;
      const head = this.root.querySelector<HTMLElement>('.settings-head');
      if (!head || this.disposed) return;
      const cut = head.getBoundingClientRect().bottom + 32;
      const end = this.root.scrollTop > 0 && this.root.scrollHeight - this.root.scrollTop - this.root.clientHeight < 2;
      let active: HTMLButtonElement | undefined;
      for (const item of this.sections) {
        const section = item.target ??= this.root.querySelector<HTMLElement>(item.selector) ?? undefined;
        if (!section || section.hidden) continue;
        if (!active || end || section.getBoundingClientRect().top <= cut) active = item.button;
      }
      for (const { button } of this.sections) {
        if (button !== active) {
          button.removeAttribute('aria-current');
        } else if (!button.hasAttribute('aria-current')) {
          button.setAttribute('aria-current', 'location');
          const rail = button.parentElement!;
          const r = rail.getBoundingClientRect(), b = button.getBoundingClientRect();
          rail.scrollLeft += Math.min(0, b.left - r.left) + Math.max(0, b.right - r.right);
          rail.scrollTop += Math.min(0, b.top - r.top) + Math.max(0, b.bottom - r.bottom);
        }
      }
    });
  };

  /** 每个字段的待落地定时器（防抖）。切页时必须冲刷掉。 */
  private pendingTimers = new Map<string, number>();
  /** 控件 → 当前字段名（撤销时要按名字回写）。 */
  private ctrlByName = new Map<string, HTMLElement>();

  /** 最近一次成功的改动（供 2.6s 内撤销）。api_key 不参与撤销。 */
  private undoTarget: { name: string; prev: unknown } | null = null;
  private undoHideTimer: number | null = null;
  /** 状态条自动隐藏定时器。 */
  private errHideTimer: number | null = null;

  /**
   * 「判读模型」这一组里那个模型清单面板的最近一次结果（2026-11-16 第二批）。
   *
   * `null` = 还没取过。取过但是空数组 = 那家真的一个模型都没返回（与"没取过"必须分开显示）。
   */
  private modelList: { id: string; vision: boolean | null }[] | null = null;

  /**
   * 「去取 Key」用的官网清单（2026-12-02），由后端 `key_help_targets` 下发。
   *
   * ⚠ 前端**不自己写一份**服务商名与网址：报错文案里的名字来自后端同一张表，
   *   两边抄成两份之后会出现"提示说去 DeepSeek、按钮打开的是别家"这种最坏的错配。
   *   取不到（老后端 / 命令不存在）就是空数组 —— 那时页面上不会出现跳转按钮，
   *   而不是出现一个点了报错的按钮。
   */
  private keyTargets: { id: string; name: string; url: string }[] = [];

  /**
   * 从首页带过来的 `?focus=`（2026-12-02）。
   *
   * 取值是字段名（`judge_api_key` / `search_api_key`），由首页的「去配置」按钮给出：
   * 用户点的是"配哪一把"，所以落到那一行比落到组标题更准。
   * 认不出的值一律忽略（老链接 / 手改地址栏），不报错 —— 地址栏不是输入框。
   */
  private focusField: string | null = null;

  private hasSession: () => boolean;
  private vaultInfo?: Record<string, unknown>;

  constructor(container: HTMLElement, opts?: { focus?: string; hasSession?: () => boolean }) {
    this.hasSession = opts?.hasSession ?? (() => false);
    this.root = container;
    this.focusField = opts?.focus ? opts.focus.trim() : null;
    this.renderSkeleton();
    this.root.addEventListener('scroll', this.syncSections, { passive: true });
    window.addEventListener('keydown', this.onSearchKey);
    void this.load();
  }

  // ── 骨架 ────────────────────────────────────────────────────────────────

  private renderSkeleton() {
    this.root.textContent = '';
    const page = el('div', 'page page-settings');
    page.dataset.settingsDensity = this.density;

    const head = el('div', 'settings-head');
    head.appendChild(el('h3', undefined, t('settings-ui.renderSkeleton.01')));
    head.appendChild(this.renderToolbar());
    page.appendChild(head);
    const shortcuts = el('nav', 'settings-shortcuts');
    shortcuts.setAttribute('aria-label', t('nav.settings'));
    const sections = [
      ['settings.group.keys.title', '[data-group="keys"]', 'judge'],
      ['settings.group.vault.title', '[data-group="vault"]', 'vault'],
      ['settings.group.judge.title', '[data-group="judge"]', 'sparkle'],
      ['settings.group.search.title', '[data-group="search"]', 'atlas'],
      ['settings.group.capture.title', '[data-group="capture"]', 'region'],
      ['settings.group.answer.title', '[data-group="answer"]', 'message'],
      ['settings.appearance.title', '.settings-appearance', 'display'],
      ['settings.language.title', '.settings-language', 'path'],
      ['shell.keys', '#settings-hotkey-block', 'grip'],
      ['settings-ui.renderMaintenanceBlock.01', '.settings-maint', 'settings'],
    ] as const;
    for (const [key, selector, icon] of sections) {
      const button = document.createElement('button');
      button.type = 'button';
      button.disabled = true;
      button.append(createIcon(icon), t(key));
      button.onclick = () => {
        const section = page.querySelector<HTMLElement>(selector);
        if (!section) return;
        const input = page.querySelector<HTMLInputElement>('#settings-search')!;
        input.value = this.filter = '';
        this.applyVisibility();
        if (section.hidden) this.setDensity('all');
        section.tabIndex = -1;
        section.focus({ preventScroll: true });
        const top = section.getBoundingClientRect().top - head.getBoundingClientRect().bottom - 6;
        this.root.scrollTop += top;
        this.syncSections();
      };
      shortcuts.append(button);
      this.sections.push({ button, selector });
    }
    head.appendChild(shortcuts);
    const errBar = el('div', 'settings-error');
    errBar.id = 'settings-error';
    errBar.setAttribute('role', 'status');
    errBar.hidden = true;
    head.appendChild(errBar);
    const body = el('div', 'settings-body');
    body.id = 'settings-body';
    for (let i = 0; i < 3; i++) {
      const sk = el('div', 'settings-skel skel');
      sk.dataset.skel = String(i);
      body.appendChild(sk);
    }
    page.appendChild(body);

    // ★ 2026-12-02：外观块从「正文之前」挪到「分组之后」。
    //
    //   ⚠ 这次挪动是**有意**推翻下面这条原本的理由，不是漏改：
    //   原注释（2026-11-14 批 5-A）说「外观放在最上面而不是塞进某个分组里：
    //   这是看着不舒服就会去找的开关，藏起来等于没有」。
    //   那条理由仍然成立，但它与更强的理由冲突：没有 API Key，这个应用连一句话
    //   都问不出来 —— 圈选判读、主对话、检索全部停摆。**前置条件必须排在偏好之前**，
    //   否则新用户要先越过一整块与"能不能用"无关的东西，才看到"原来还要填 Key"。
    //   外观仍在同一屏可及（只是需要往下滚一屏），且它是纯视觉选择、不是阻塞项。
    //   位置仍在 `#settings-body` 之外、快捷键之前 —— 与"不塞进分组"的原意一致。
    page.appendChild(this.renderAppearanceBlock());

    // ★ 2026-12-07 · i18n P1：语言块紧贴外观。两者都是「看着/读着舒服」的偏好，
    //   摆在一起用户找的时候只看一处。与外观同一条理由：不进分组、但要能在
    //   同一屏可及（它排在外观之后，因为外观是视觉的、语言是内容的）。
    //   与外观的差别：语言**必须重载整页**才彻底生效（见 locale.ts 文件头），
    //   所以这里不做"点击即重绘"，而是写盘成功 → 立即 reload。
    page.appendChild(this.renderLanguageBlock());

 // · 阶段 D：快捷键设置区块（调用 set_hotkey 即时生效；默认 Alt+1）
    page.appendChild(this.renderHotkeyBlock());
 // 2026-11-19（方案 A）：圈选方式切换键。与上面那块**完全同一套**
    // （输入框 + 录制 + 应用），只换成 set_lasso_mode_hotkey。
    // ⚠ 故意紧挨着放：两块是同一族操作（"开始圈"和"换圈法"），分开摆用户会以为漏了一个。
    page.appendChild(this.renderLassoModeHotkeyBlock());

    // 2026-09-22（master 拍板 Q2=B）：维护区块（导出知识 / 重建索引）+ 回收站 + 关于
    page.appendChild(this.renderMaintenanceBlock());

    // ★ 2026-11-16：运行日志（黑匣子）整块删除。
    //   理由：那是开发者的排障入口，界面铁律不许有。真出错时错误条里才给
    //   「导出诊断包」按钮（见 showError），平时一个字节都不占。

    this.root.appendChild(page);
    this.showVaultLocation();
    // 取消按钮不能真的提交表单（本项目没有全局保存，回车不该刷新页面）
    page.addEventListener('submit', (e) => e.preventDefault());

    // 齿轮菜单：点页面别处收起。
    // 光靠按钮自己 toggle 不够 —— 开着菜单去点别的行，菜单会一直挂在那儿，
    // 而且下一步点"恢复默认值"时用户以为自己点的是新那一行。
    // 齿轮按钮自己 stopPropagation，所以不会走到这里把它立刻关掉。
    page.addEventListener('click', (e) => {
      const hit = e.target as HTMLElement | null;
      if (hit?.closest('.settings-row__gear')) return;
      this.closeAllMenus();
    });
  }

  /** 收起所有齿轮菜单（点别处 / 打开另一个 / Esc 时都走这里）。 */
  private closeAllMenus() {
    this.root.querySelectorAll<HTMLElement>('.settings-row__menu').forEach((m) => { m.hidden = true; });
    this.root.querySelectorAll<HTMLButtonElement>('.settings-row__gearbtn').forEach((b) => {
      b.setAttribute('aria-expanded', 'false');
    });
  }

  /**
   * 顶部工具条：搜索框 + 「常用 / 全部」。
   *
   * 为什么把这两样放在一起：它们回答的是同一个问题 —— 「这么多项，我怎么找到
   * 我要改的那一个」。搜索是"我知道名字"，密度是"我不知道有哪些"。
   *
   * 为什么不做成左侧导航列表（VS Code / macOS 那种）：那一套适合几十上百项、
   * 分成 8~12 个面板的程序。本页只有 28 项、6 个分组，一屏滚两下就看完了；
   * 加一个常驻侧栏会把右边挤窄，反而更难读。等项数真的过百再考虑。
   */
  private renderToolbar(): HTMLElement {
    const bar = el('div', 'settings-toolbar');

    const box = el('div', 'settings-search');
    const icon = createIcon('search', 'settings-search__icon');
    icon.setAttribute('aria-hidden', 'true');
    box.appendChild(icon);
    const input = el('input', 'settings-search__input') as HTMLInputElement;
    input.type = 'search';
    input.id = 'settings-search';
    input.placeholder = t('settings-ui.renderToolbar.01');
    input.setAttribute('aria-label', t('settings-ui.renderToolbar.02'));
    input.value = this.filter;
    input.addEventListener('input', () => {
      this.filter = input.value.trim().toLowerCase();
      this.applyVisibility();
      this.root.scrollTop = 0;
    });
    // Esc 清空：搜索框里按 Esc 是通用预期，别让它什么都不做
    input.addEventListener('keydown', (e) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === 'Enter' && this.filter) {
        e.preventDefault();
        const first = this.root.querySelector<HTMLElement>(
          '.settings-rowwrap:not([hidden]) .settings-row :is(input, select, textarea, button):not([hidden],:disabled), ' +
          '.page-settings > :is(.settings-block,.settings-hotkey,.settings-maint):not([hidden]) :is(input,select,button):not([hidden],:disabled)'
        );
        first?.focus();
      }
      if (e.key === 'Escape' && input.value !== '') {
        e.preventDefault();
        e.stopPropagation();
        input.value = '';
        this.filter = '';
        this.applyVisibility();
      }
    });
    input.setAttribute('aria-keyshortcuts', 'Control+f Meta+f');
    box.append(input, el('kbd', 'settings-find-key', 'Ctrl F'));
    bar.appendChild(box);

    const seg = el('div', 'settings-density');
    seg.setAttribute('role', 'group');
    seg.setAttribute('aria-label', t('settings-ui.renderToolbar.03'));
    const mk = (id: 'common' | 'all', text: string, tip: string) => {
      const b = el('button', 'settings-density__btn', text) as HTMLButtonElement;
      b.type = 'button';
      b.title = tip;
      b.dataset.density = id;
      b.setAttribute('aria-pressed', String(this.density === id));
      b.addEventListener('click', () => this.setDensity(id));
      return b;
    };
    seg.appendChild(mk('common', t('settings-ui.renderToolbar.04'), t('settings-ui.renderToolbar.05')));
    seg.appendChild(mk('all', t('settings-ui.renderToolbar.06'), t('settings-ui.renderToolbar.07')));
    bar.appendChild(seg);
    return bar;
  }

  private setDensity(d: 'common' | 'all') {
    if (d === this.density) return;
    this.density = d;
    const page = this.root.querySelector<HTMLElement>('.page-settings');
    if (page) page.dataset.settingsDensity = d;
    this.root.querySelectorAll<HTMLButtonElement>('.settings-density__btn').forEach((b) => {
      const on = b.dataset.density === d;
      b.setAttribute('aria-pressed', String(on));
      b.classList.toggle('is-active', on);
    });
    this.applyVisibility();
  }

  /**
   * 把「搜索词 + 密度」应用到 DOM：逐行、逐分组决定显不显示。
   *
   * ⚠ 只切 `hidden`，**从不**碰 `.value` / 勾选态 / `disabled` ——
   *   被过滤掉的行值原样保留，搜一下就清空用户的输入是不能接受的。
   *
   * ⚠ 搜索时**忽略密度**：这是实测踩到的坑 —— 在「常用」档下搜「超时」，
   *   而「判读超时 / 检索超时」都是高级项，于是搜出**一片空白**，
   *   用户只会认为"这软件没有这个设置"。搜索的本意就是"我知道我要什么，
   *   直接给我"，这时还按常用/高级藏东西，等于搜索框是坏的。
   *   （VS Code 的搜索也是跨全部分组，`@tag:advanced` 只在你想筛时才用。）
   */
  private applyVisibility() {
    const form = this.root.querySelector<HTMLElement>('#settings-form');
    if (!form) return;
    const f = this.filter;
    const searching = f !== '';
    this.syncSections();
    let hits = 0;

    for (const def of FIELD_DEFS) {
      const row = form.querySelector<HTMLElement>(`.settings-row[data-field="${def.name}"]`);
      if (!row) continue;
      // 搜索中：密度让位，只按关键词过滤
      const hiddenByDensity = !searching && this.density === 'common' && def.advanced === true;
      let hiddenBySearch = false;
      if (searching) {
        // 中文真源也进 haystack（方案 §15.2）：英文界面下搜「卡片」照样能命中。
        // 只在搜索时算，不预先缓存 —— 145 个字段 × 2 次查表，比维护失效缓存省心。
        const zhLabel = zhText(`settings.field.${def.name}.label`);
        const zhHint = zhText(`settings.field.${def.name}.hint`);
        const hay = (
          def.label + ' ' + (def.hint ?? '') + ' ' + def.name + ' ' + def.group +
          ' ' + zhLabel + ' ' + zhHint
        ).toLowerCase();
        const group = GROUPS.find(g => g.id === def.group);
        hiddenBySearch = !hay.includes(f) && !group?.title.toLowerCase().includes(f);
      }
      const hide = hiddenByDensity || hiddenBySearch;
      row.hidden = hide;
      // 说明跟着它上面那一行一起藏（说明是 .settings-form 的直接子元素、不在 .settings-row 里）
      form
        .querySelectorAll<HTMLElement>(`.settings-row__hint[data-for="${def.name}"]`)
        .forEach((h) => { h.hidden = hide; });
      // 外层包装也要藏：包着隐藏的行会变成一个空 div，flex 的 gap 会多出一段空白
      const wrap = form.querySelector<HTMLElement>(`.settings-rowwrap[data-wrap="${def.name}"]`);
      if (wrap) wrap.hidden = hide;
      if (!hide) hits++;
    }

    // 分组：组内一个可见行都没有 → 整组连同标题一起藏
    for (const g of GROUPS) {
      const block = form.querySelector<HTMLElement>(`.settings-group[data-group="${g.id}"]`);
      if (!block) continue;
      const anyVisible = Array.from(
        block.querySelectorAll<HTMLElement>('.settings-row[data-field]'),
      ).some((r) => !r.hidden);
      block.hidden = !anyVisible;
    }

    // 空结果：必须说话，不能留一片空白（本项目最忌静默）
    for (const block of this.root.querySelectorAll<HTMLElement>(
      '.page-settings > :is(.settings-block,.settings-hotkey,.settings-maint)',
    )) {
      // Search captions only, never a user's paths, keys, test output or input values.
      if (platformIsAndroid && block.classList.contains('settings-hotkey')) {
        block.hidden = true;
        continue;
      }
      const labels = Array.from(block.querySelectorAll('h3,h4,label,button,option'), n => n.textContent).join(' ');
      block.hidden = searching && !labels.toLowerCase().includes(f);
      if (!block.hidden) hits++;
    }
    const empty = form.querySelector<HTMLElement>('.settings-noresult');
    if (empty) {
      empty.hidden = hits > 0 || !searching;
      if (searching) empty.textContent = t('settings-ui.applyVisibility.01', { f: f });
    }
  }

  // ── 数据加载 ────────────────────────────────────────────────────────────

  private async load() {
    try {
      const s = await invoke<Record<string, unknown>>('get_settings');
      this.values = s;
    } catch (e) {
      // 取不到就明说，不要拿默认值假装加载成功（那会让用户以为配置是空的）
      this.renderLoadFailed(e);
      return;
    }
    // 数字区间：拉不到不影响大局（只是不做前后端一致性提示），所以单独 try
    try {
      this.bounds = await invoke<Record<string, Bounds>>('settings_field_bounds');
    } catch (e) {
      log(`[page:settings] settings_field_bounds 读取失败，数字框不做区间提示 ${String(e)}`);
      this.bounds = {};
    }
    // 去取 Key 的官网清单：拉不到就不画跳转按钮（不撒谎、不画死按钮）
    try {
      this.keyTargets = await invoke<{ id: string; name: string; url: string }[]>('key_help_targets');
    } catch (e) {
      log(`[page:settings] key_help_targets 读取失败，暂不提供「去取 Key」按钮 ${String(e)}`);
      this.keyTargets = [];
    }
    await probePlatform();
    if (this.disposed) return;
    this.renderFields();
    for (const { button, selector } of this.sections) {
      button.disabled = !this.root.querySelector(selector);
      button.hidden = platformIsAndroid && selector === '#settings-hotkey-block';
    }
    this.applyHotkeyVisibility();
    this.syncHotkeyInput();
    this.syncLassoModeHotkeyInput();
    this.applyVisibility();
    // 「关掉思考」在换家/换型号后可能变得不可关（智谱 5.3、千问个别型号）——
    // 打开页面就按当前配置算一次，避免"开关看起来能拨、其实后端没发字段"
    void this.refreshThinkingHint();
    // 从首页「去配置」跳过来时，把用户送到那一行并高亮一下。
    // 放在 renderFields 之后：目标元素那一刻才存在。
    this.applyFocus();
  }

  /**
   * 处理 `?focus=`：滚到目标行、把焦点给输入框、并让那一行亮一下（2026-12-02）。
   *
   * ── 为什么"高亮"不是装饰 ──────────────────────────────────────────────
   * 页面有一百多行，滚到中间停下时用户看不到任何"就是这里"的信号；
   * 而光标在密码框里时，浏览器不会给框任何额外样式（密文框本来就只有一个边框）。
   * 所以给目标行加一个只活 2.4 秒的描边 —— 它不改变任何状态，只是让眼睛有落点。
   *
   * ── 为什么认不出就静默 ────────────────────────────────────────────────
   * `?focus=` 来自地址栏，可以是任何字。为它弹一句"未知的定位目标"等于把
   * 内部字段名摆给用户看，而且他本来也只是想看设置页。
   */
  private applyFocus() {
    const want = this.focusField;
    if (!want) return;
    if (!FIELD_DEFS.some((d) => d.name === want)) return;
    const wrap = this.root.querySelector<HTMLElement>(`.settings-rowwrap[data-wrap="${want}"]`);
    if (!wrap) return;
    // 万一这一行被"常用/全部"密度或搜索藏了，先让它可见 ——
    // 否则滚过去是一片空白，用户会以为按钮坏了。
    if (wrap.hidden) {
      wrap.hidden = false;
      const row = wrap.querySelector<HTMLElement>('.settings-row');
      if (row) row.hidden = false;
      wrap.querySelectorAll<HTMLElement>('.settings-row__hint').forEach((h) => { h.hidden = false; });
      const block = wrap.closest<HTMLElement>('.settings-group');
      if (block) block.hidden = false;
    }
    wrap.scrollIntoView({ block: 'center', behavior: 'smooth' });
    wrap.classList.add('is-focused');
    window.setTimeout(() => wrap.classList.remove('is-focused'), 2400);
    const input = wrap.querySelector<HTMLInputElement>('input');
    if (input) {
      // preventScroll：刚 smooth 滚过去，再让 focus 抢一次滚动会变成"跳一下"
      try {
        input.focus({ preventScroll: true });
      } catch (e) {
        // catch-no-ui: 老 WebView 没有 focus(options)。焦点没落上不影响
        //   任何功能（滚到了、高亮了，人已经能看见要填哪一格），故只记日志。
        log(`[page:settings] focus({preventScroll}) 不被支持，退回无参 focus：${String(e)}`);
        input.focus();
      }
    }
  }

  private renderLoadFailed(e: unknown) {
    if (this.disposed) return;
    const body = this.root.querySelector<HTMLElement>('#settings-body');
    if (body) {
      body.textContent = '';
      const box = el('div', 'settings-error');
      box.textContent = t('settings-ui.renderLoadFailed.01', { e: errText(e) });
      const retry = el('button', 'settings-error__diag', t('cardsUI.retry')) as HTMLButtonElement;
      retry.type = 'button';
      retry.onclick = () => {
        if (retry.disabled) return;
        retry.disabled = true;
        void this.load();
      };
      box.setAttribute('role', 'alert');
      box.append(retry);
      body.appendChild(box);
    }
  }

  // ── 字段渲染 ────────────────────────────────────────────────────────────

  private renderFields() {
    const page = this.root.querySelector<HTMLElement>('.page-settings');
    const body = this.root.querySelector<HTMLElement>('#settings-body');
    if (!page || !body) return;
    body.textContent = '';

    const form = el('form', 'settings-form');
    form.id = 'settings-form';

    for (const g of GROUPS) {
      const block = el('section', 'settings-group');
      block.dataset.group = g.id;

      // ★ 2026-11-17（布局优化 batch 3）：组说明并到标题右侧，不再单独占一行。
      //   五组省掉 5×21px；标题靠字重、说明靠浅色，仍然一眼分得开。
      const head = el('div', 'settings-group__head');
      head.appendChild(el('h4', 'settings-group__title', g.title));
      head.appendChild(el('p', 'settings-group__desc', g.desc));
      block.appendChild(head);

      for (const def of FIELD_DEFS) {
        if (def.group !== g.id) continue;
        // renderRow 返回的是「行 + 它下面那几句说明」的包装，说明带 data-for 供 applyVisibility 一起藏
        block.appendChild(this.renderRow(def));
      }
      this.appendGroupExtras(block, g.id);
      form.appendChild(block);
    }

    // 搜索无结果时的说明（隐藏，由 applyVisibility 决定显不显示）
    const nores = el('p', 'settings-noresult');
    nores.hidden = true;
    form.appendChild(nores);

    body.appendChild(form);
    this.showVaultLocation();
  }

  private showVaultLocation() {
    const info = this.vaultInfo;
    const group = this.root.querySelector<HTMLElement>('.settings-group[data-group="vault"]');
    if (!group || !info?.vault_path) return;
    const active = String(info.vault_path);
    const pending = String(this.values.vault_path ?? '').trim() || String(info.default_vault_path ?? '');
    const status = group.querySelector<HTMLElement>('.vault-location') ?? el('div', 'vault-location');
    status.replaceChildren(el('span', '', t('learn.activeVault', { path: active })));
    if (info.vault_override) {
      status.append(el('strong', '', t('learn.forced')));
    } else if (pending && pending !== active) {
      status.append(el('strong', '', t('learn.pendingVault', { path: pending })));
    }
    group.querySelector('.settings-group__head')?.after(status);
  }

  /**
   * 组尾附加内容：判读组的「模型清单 / 认 Key / 验证看图 / 测试连接」、检索组的「测试检索」。
   *
   * 为什么这些按钮跟着它那一组走，而不是全页堆在底部：它们用的就是上面那几个值，
   * 摆在旁边才看得出"我按下它到底在测什么"。
   */
  private appendGroupExtras(block: HTMLElement, groupId: GroupId) {
    if (groupId === 'judge') {
      block.appendChild(this.renderModelTools());
      block.appendChild(this.renderTestBlock('judge'));
    } else if (groupId === 'search') {
      block.appendChild(this.renderTestBlock('search'));
    }
  }

  /**
   * 判读组尾的「模型 / Key 助手」面板（2026-11-16 第二批）。
   *
   * 三个按钮都**必须手点**才发请求 —— 它们会把这把 Key（以及一张测试图）发给远端。
   * 所以面板上先写一句"点了才会发"，而不是点了之后才告知。
   */
  private renderModelTools(): HTMLElement {
    const box = el('div', 'settings-test');
    box.dataset.testKind = 'model';
    box.appendChild(el('p', 'settings-test__title', t('settings-ui.renderModelTools.01')));
    box.appendChild(el('p', 'settings-test__hint',
      t('settings-ui.renderModelTools.02')));

    const row = el('div', 'settings-test__row');

    const listBtn = el('button', 'settings-test__btn', t('settings-ui.listBtn.01')) as HTMLButtonElement;
    listBtn.type = 'button';
    listBtn.dataset.modelTool = 'list';
    listBtn.title = t('settings-ui.renderModelTools.03');
    listBtn.addEventListener('click', () => {
      this.flushNow();
      void this.runListModels(listBtn);
    });
    row.appendChild(listBtn);

    const keyBtn = el('button', 'settings-test__btn', t('settings-ui.keyBtn.01')) as HTMLButtonElement;
    keyBtn.type = 'button';
    keyBtn.dataset.modelTool = 'detect';
    keyBtn.title = t('settings-ui.renderModelTools.04');
    keyBtn.addEventListener('click', () => {
      this.flushNow();
      void this.runDetectKey(keyBtn);
    });
    row.appendChild(keyBtn);

    const visBtn = el('button', 'settings-test__btn', t('settings-ui.visBtn.01')) as HTMLButtonElement;
    visBtn.type = 'button';
    visBtn.dataset.modelTool = 'vision';
    visBtn.title = t('settings-ui.renderModelTools.05');
    visBtn.addEventListener('click', () => {
      this.flushNow();
      void this.runTestVision(visBtn);
    });
    row.appendChild(visBtn);

    box.appendChild(row);
    const out = el('div', 'settings-test__out');
    out.dataset.modelOut = '1';
    out.hidden = true;
    box.appendChild(out);
    return box;
  }

  /** 渲染一行：标签 + 控件 + 齿轮菜单 + 若干说明。 */
  private renderRow(def: FieldDef): HTMLElement {
    const row = el('div', 'settings-row');
    row.dataset.field = def.name;

    const ctrlId = 'settings-field-' + def.name;
    const label = el('label', 'settings-row__label', def.label) as HTMLLabelElement;
    label.htmlFor = ctrlId;
    row.appendChild(label);

    const ctrl = this.buildControl(def, ctrlId);
    this.ctrlByName.set(def.name, ctrl);
    row.appendChild(ctrl);

    // 说明文字：主 hint 一条；平板无效再加一条；检索两行额外一句归属提示。
    // ⚠ 它们是 `.settings-form` 纵向 flex 的子元素、**不是** `.settings-row` 的 ——
    //   `.settings-row` 是 display:flex，塞进去会跑到那一行的右侧而不是下方。
    //   所以这里返回一个包装 fragment：行 + 它的若干说明。
    const wrap = el('div', 'settings-rowwrap');
    wrap.dataset.wrap = def.name;
    wrap.appendChild(row);
    const hints: HTMLElement[] = [];
    if (def.hint) {
      const p = el('p', 'settings-row__hint', def.hint);
      p.dataset.for = def.name;
      hints.push(p);
    }
    const noEffect = platformIsAndroid ? androidNoEffect(def.name) : undefined;
    if (noEffect) {
      const p = el('p', 'settings-row__hint settings-row__hint--warn', noEffect);
      p.dataset.for = def.name;
      hints.push(p);
      ctrl.setAttribute('disabled', 'disabled');
    }
    if (def.name === 'search_api_key') {
      const who = SEARCH_PROVIDER_NAMES[String(this.values['search_provider'] ?? '')] ?? t('settings-ui.who.01');
      const p = el('p', 'settings-row__hint settings-row__hint--simple',
        t('settings-ui.p.01', { who: who }));
      p.dataset.for = def.name;
      hints.push(p);
    }
    for (const h of hints) wrap.appendChild(h);
    // ⚠ 齿轮必须在说明挂进 wrap **之后**再创建：它要判断"这一行有没有可收起的说明"
    //   来决定给不给「显示说明」那一项（见 renderGear 的 secHint）。
    row.appendChild(this.renderGear(def, wrap));
    // applyVisibility 只会去找直接的 .settings-row 兄弟，所以把说明也一起挂进来后，
    // 需要让外层的分组遍历仍能找到 —— 用 querySelectorAll 深查即可（已如此实现）。
    return wrap;
  }

  /**
   * 读一个设置项的字符串值（读不到给空串）。
   *
   * 存在的目的只是把 `String(this.values[x] ?? '')` 这句在几处重复的写法收拢一处：
   * `values` 的值类型是 `unknown`，直接 `String(raw)` 会把 undefined 变成 `"undefined"`，
   * 而 `"undefined"` 是**真值** —— 拿它去查表必然查不到，但排查时看着像查到了。
   * 这个 bug 型写法在 applyPreset 一带出现过，所以这里显式收口。
   */
  private strValue(name: string): string {
    const raw = this.values[name];
    return raw === undefined || raw === null ? '' : String(raw);
  }

  /**
   * 某个 Key 字段此刻该跳去哪一家（2026-12-02）。
   *
   * 判读那把跟 `judge_provider` 走、检索那把跟 `search_provider` 走 ——
   * 这个映射只写在这里一处，`paintKeyHelp` 与点击 handler 都调它，
   * 于是"按钮写的名字"与"真打开的那一家"不可能不一致。
   */
  private resolveKeyTarget(fieldName: string): { id: string; name: string; url: string } | undefined {
    const providerField = fieldName === 'judge_api_key'
      ? 'judge_provider'
      : fieldName === 'search_api_key'
        ? 'search_provider'
        : '';
    if (!providerField) return undefined;
    const id = this.strValue(providerField);
    if (!id) return undefined;
    return this.keyTargets.find((k) => k.id === id);
  }

  /**
   * 按当前提供方刷新一颗「去取 Key」按钮的文案与可见性（2026-12-02）。
   *
   * 没清单（老后端 / ollama 这类没有官方页的）就整颗藏起来 ——
   * 一个点了只说"没有这个页面"的按钮，比没有按钮更让人烦躁。
   */
  private paintKeyHelp(btn: HTMLButtonElement, fieldName: string) {
    const target = this.resolveKeyTarget(fieldName);
    if (!target) {
      btn.hidden = true;
      btn.dataset.keyHelp = fieldName;
      return;
    }
    btn.hidden = false;
    btn.dataset.keyHelp = target.id;
    btn.title = t('settings-ui.paintKeyHelp.01', { name: target.name });
    btn.textContent = t('settings-ui.paintKeyHelp.02', { name: target.name });
  }

  /**
   * 换了提供方之后，把页面上两颗「去取 Key」按钮都重画一遍（2026-12-02）。
   *
   * 只改按钮，不重画整页：`renderFields()` 会重建所有控件，而那一刻
   * 用户可能正在旁边的输入框里打字（Key 是一长串、打得慢），
   * 重建 = 他刚敲进去的半截 Key 没了。这也是这个页面一直坚持"就地更新"的原因。
   */
  private refreshKeyHelp() {
    const hint = this.root.querySelector<HTMLElement>('.settings-row__hint--simple[data-for="search_api_key"]');
    if (hint) {
      const who = SEARCH_PROVIDER_NAMES[this.strValue('search_provider')] ?? t('settings-ui.who.01');
      hint.textContent = t('settings-ui.p.01', { who });
    }
    this.root.querySelectorAll<HTMLButtonElement>('[data-key-help]').forEach((b) => {
      const name = b.closest<HTMLElement>('.settings-row')?.dataset.field;
      if (name) this.paintKeyHelp(b, name);
    });
  }

  /** 按 type 造控件（统一在这里挂 input/change 监听 → queueSave）。 */
  private buildControl(def: FieldDef, ctrlId: string): HTMLElement {
    const raw = this.values[def.name];
    const val = raw === undefined || raw === null ? '' : String(raw);

    if (def.type === 'toggle') {
      // 开关：二元项就该是开关，不是下拉「true / false」（那是把存储格式漏给用户看）
      const on = raw === true || raw === 'true';
      const btn = el('button', 'settings-switch') as HTMLButtonElement;
      btn.type = 'button';
      btn.id = ctrlId;
      btn.setAttribute('role', 'switch');
      btn.setAttribute('aria-checked', String(on));
      btn.classList.toggle('is-on', on);
      btn.dataset.field = def.name;
      const knob = el('span', 'settings-switch__knob');
      knob.setAttribute('aria-hidden', 'true');
      btn.appendChild(knob);
      btn.appendChild(el('span', 'settings-switch__text', on ? t('settings-ui.buildControl.01') : t('settings-ui.buildControl.02')));
      btn.addEventListener('click', () => {
        if (btn.hasAttribute('disabled')) return;
        const now = btn.getAttribute('aria-checked') === 'true';
        // 联网检索开启要过隐私告知（拒绝就维持原状，不能静默按用户的意思开）
        if (def.name === 'search_enabled' && !now && !window.confirm(searchPrivacyNotice())) {
          this.showError(t('settings-ui.buildControl.03'), 'warn');
          return;
        }
        this.paintSwitch(btn, !now);
        this.queueSave(def.name, btn, 0);
      });
      return btn;
    }

    if (def.type === 'select') {
      const sel = el('select', 'settings-row__ctrl') as HTMLSelectElement;
      sel.id = ctrlId;
      sel.dataset.field = def.name;
      const options = def.options ?? [];
      // U35：值不在选项里（老配置/后端新增档位）→ 插一条「（未知选项）」，
      // 不要静默把用户原来的值显示成别的档，更不能让一次误点就把它冲掉。
      const known = options.includes(val);
      if (raw === undefined || val === '') {
        const ph = el('option') as HTMLOptionElement;
        ph.value = '';
        ph.textContent = t('settings-ui.buildControl.04');
        ph.dataset.placeholder = '1';
        ph.selected = true;
        sel.appendChild(ph);
      } else if (!known) {
        const ph = el('option') as HTMLOptionElement;
        ph.value = val;
        ph.textContent = t('settings-ui.buildControl.05', { val: val });
        ph.dataset.placeholder = '1';
        ph.selected = true;
        sel.appendChild(ph);
      }
      for (const o of options) {
        const opt = el('option') as HTMLOptionElement;
        opt.value = o;
        opt.textContent = def.labels?.[o] ?? o;
        opt.selected = known && val === o;
        sel.appendChild(opt);
      }
      if (def.presetKey) {
        sel.addEventListener('change', () => this.applyPreset(def.presetKey!, sel.value));
      }
      sel.addEventListener('change', () => {
        this.queueSave(def.name, sel, 0);
        // 换提供方 → 「关掉思考」能不能关会变；不刷新就会出现"开关亮着、后端不发字段"
        if (def.name === 'judge_provider') void this.refreshThinkingHint();
        // 换提供方 / 换检索服务商 → 上面「API Key」组那颗「去取 Key」要跟着换
        // （2026-12-02）。不刷新的话按钮还指着上一家的官网：用户切到千问、
        // 点了「去取 Key」打开 DeepSeek 的平台，照着做拿到一把用不上的 Key。
        if (def.name === 'judge_provider' || def.name === 'search_provider') this.refreshKeyHelp();
      });
      return sel;
    }

    if (def.type === 'model') {
      // 模型名：下拉 + 可手填（自建中转站的模型名不在任何公开清单里，堵死手填等于堵死那批用户）。
      // 选项来源 = 用户点「取模型清单」后缓存到 this.modelList；没取过就是空的，只显示当前值。
      const box = el('div', 'settings-row__modelbox');
      const sel = el('select', 'settings-row__ctrl settings-row__model') as HTMLSelectElement;
      sel.id = ctrlId;
      sel.dataset.field = def.name;
      sel.dataset.modelSelect = '1';
      sel.appendChild(this.buildModelPlaceholderOption(val));
      this.fillModelOptions(sel, val);
      sel.addEventListener('change', () => {
        // 选了「手动填写…」不立刻存，等用户在旁边的框里打完
        if (sel.value === '__manual__') {
          const man = box.querySelector<HTMLInputElement>('[data-model-manual]');
          if (man) { man.hidden = false; man.focus(); }
          return;
        }
        this.queueSave(def.name, sel, 0);
        // 换了型号 → "这个型号能不能关思考"可能变
        void this.refreshThinkingHint();
      });
      box.appendChild(sel);
      // 手填输入框：默认藏着，选了「手动填写…」才出来；当前值不在清单里时也直接显示它
      const manual = el('input', 'settings-row__ctrl settings-row__model-manual') as HTMLInputElement;
      manual.type = 'text';
      manual.id = ctrlId + '-manual';
      manual.dataset.modelManual = '1';
      manual.dataset.field = def.name;
      manual.value = val;
      manual.placeholder = t('settings-ui.buildControl.06');
      // 什么时候显示手填框：①用户主动选了「手动填写…」（上面的 change 里打开）
      // ②清单已经取过、但当前值不在清单里（可疑：可能拼错了）。
      // 清单还没取过时必须藏起来 —— 否则下拉和手填框同时写着同一个值，
      // 用户根本不知道该看哪一个，两个框还会互相覆盖对方的保存结果。
      const knownNow = this.modelList !== null && this.modelList.some((m) => m.id === val);
      manual.hidden = this.modelList === null || knownNow;
      manual.addEventListener('input', () => this.queueSave(def.name, manual, TEXT_DEBOUNCE_MS));
      manual.addEventListener('blur', () => {
        this.flushNow(def.name);
        // 模型名一换，"这个型号能不能关思考"就可能变 —— 刷新一下
        void this.refreshThinkingHint();
      });
      box.appendChild(manual);
      return box;
    }

    if (def.type === 'password') {
      // 密码框：已配置 → 空值 + 「已配置（密文存储）」；不回填明文
      const box = el('div', 'settings-row__keybox');
      const input = el('input', 'settings-row__ctrl settings-row__key') as HTMLInputElement;
      input.type = 'password';
      input.id = ctrlId;
      input.autocomplete = 'new-password';
      input.value = '';
      input.dataset.field = def.name;
      const configured = val === '***';
      input.placeholder = configured ? t('settings-ui.buildControl.07') : t('settings-ui.buildControl.08');
      box.appendChild(input);
      const show = el('button', 'settings-row__show', t('settings-ui.show.01')) as HTMLButtonElement;
      show.type = 'button';
      show.dataset.keyShow = def.name;
      show.addEventListener('click', () => {
        const hidden = input.type === 'password';
        input.type = hidden ? 'text' : 'password';
        show.textContent = hidden ? t('settings-ui.buildControl.09') : t('settings-ui.buildControl.10');
      });
      box.appendChild(show);
      // 「去取 Key」：跳到这家服务商自己的官网（2026-12-02）
      //
      // 为什么按钮要在这里、而不是写在提示文案里给个链接：
      // 这个界面上没有任何 <a>，而 WebView 里的 <a target=_blank> 是被吞掉的
      // （点了没反应，用户会以为按钮坏了）。真正能开出浏览器的只有后端那个
      // open_external_url（ShellExecuteW），所以这里必须是个调到后端的按钮。
      //
      // 为什么按「当前选中的服务商」而不是数据集里写死：
      // judge_api_key 配的是谁，取决于上面 judge_provider 选的是哪家 ——
      // 用户在 DeepSeek 那一行点「去取 Key」被送到 OpenAI 的页面，
      // 比不给按钮更糟。
      //
      // ⚠ 目标在**点击那一刻**才解析（见 handler 里的 resolveKeyTarget），
      //   不在建按钮时算出 target 再闭包住：用户在上面换了提供方之后，
      //   旧闭包里的 target 还是上一家，按钮会把人送去错的官网。
      //   换家时 `refreshKeyHelp` 只改 dataset 与文案，不重画整页
      //   （重画会把用户正在输入的 Key 清掉）。
      const getKey = el('button', 'settings-row__getkey', t('settings-ui.getKey.01')) as HTMLButtonElement;
      getKey.type = 'button';
      getKey.dataset.keyHelp = def.name;
      getKey.addEventListener('click', () => {
        const target = this.resolveKeyTarget(def.name);
        if (!target) {
          // 理论到不了（没清单时按钮是藏着的）。真到了也要给一句人话，
          // 不能沉默 —— 沉默的按钮与坏掉的按钮在用户看来没有区别。
          this.showError(t('settings-ui.buildControl.11', { label: def.label }), 'warn');
          return;
        }
        // 先把按钮按下去（防连点开两个浏览器窗口），结果回来再放开
        getKey.disabled = true;
        void invoke<string>('open_external_url', { target: target.id })
          .then((url) => {
            // 回执带上网址：浏览器要是被拦了、或者开在了别的屏上，用户能手动去
            this.showError(t('settings-ui.buildControl.12', { name: target.name, url: url }), 'ok', false, 4000);
          })
          .catch((e: unknown) => {
            this.showError(errText(e), 'err');
          })
          .finally(() => {
            getKey.disabled = false;
          });
      });
      box.appendChild(getKey);
      this.paintKeyHelp(getKey, def.name);
      // 密钥只写非空：空输入 = 用户没动它，绝不能拿空串把已存的密文冲掉
      input.addEventListener('input', () => {
        if (input.value.trim() === '') return;
        this.queueSave(def.name, input, TEXT_DEBOUNCE_MS);
      });
      input.addEventListener('blur', () => {
        if (input.value.trim() === '') return;
        this.flushNow(def.name);
      });
      return box;
    }

    if (def.type === 'textarea') {
      const ta = el('textarea', 'settings-row__ctrl settings-row__textarea') as HTMLTextAreaElement;
      ta.id = ctrlId;
      ta.rows = 6;
      ta.spellcheck = false;
      ta.value = val;
      ta.dataset.field = def.name;
      ta.placeholder = t('settings-ui.buildControl.13');
      ta.addEventListener('input', () => this.queueSave(def.name, ta, TEXT_DEBOUNCE_MS));
      ta.addEventListener('blur', () => this.flushNow(def.name));
      return ta;
    }

    // input：数字 or 文本
    const input = el('input', 'settings-row__ctrl') as HTMLInputElement;
    input.id = ctrlId;
    input.dataset.field = def.name;
    if (def.numeric) {
      input.type = 'text'; // 用 text + inputmode：number 类型在部分环境会吞掉正在输入的小数点/前导零
      input.inputMode = def.numeric === 'int' ? 'numeric' : 'decimal';
      const b = this.bounds[def.name];
      if (b) {
        input.dataset.hintRange = t('settings-ui.buildControl.14', { min: b.min, max: b.max });
      } else if (def.numeric === 'decimal') {
        input.dataset.hintRange = t('settings-ui.buildControl.15');
      }
      input.value = val;
      const unit = def.unit ? el('span', 'settings-row__unit', def.unit) : null;
      if (unit) unit.setAttribute('aria-hidden', 'true');
      const wrap = el('div', 'settings-row__numwrap');
      wrap.appendChild(input);
      if (unit) wrap.appendChild(unit);
      input.addEventListener('input', () => this.queueSave(def.name, input, TEXT_DEBOUNCE_MS));
      input.addEventListener('blur', () => this.flushNow(def.name));
      return wrap;
    }
    input.type = 'text';
    input.value = val;
    input.addEventListener('input', () => this.queueSave(def.name, input, TEXT_DEBOUNCE_MS));
    input.addEventListener('blur', () => this.flushNow(def.name));
    return input;
  }

  /**
   * 模型下拉的「当前值」占位项。
   *
   * 三种情况必须分开画（混在一起就是撒谎）：
   *   · 空值 → 「（未设置）」；占位项带 placeholder 标记，readControl 会拒存；
   *   · 现在有值、但没取过清单 → 直接显示这个值（不是"未知"，只是没取清单，无从判断）；
   *   · 有值、取过清单、但清单里没有它 → 「xxx（清单里没有）」—— 这是真的可疑（多半拼错了）。
   */
  private buildModelPlaceholderOption(val: string): HTMLOptionElement {
    const ph = el('option') as HTMLOptionElement;
    if (val === '') {
      ph.value = '';
      ph.textContent = t('settings-ui.buildModelPlaceholderOption.01');
      ph.dataset.placeholder = '1';
      ph.selected = true;
      return ph;
    }
    ph.value = val;
    if (this.modelList === null) {
      ph.textContent = val;
    } else if (this.modelList.some((m) => m.id === val)) {
      ph.textContent = val;
    } else {
      ph.textContent = t('settings-ui.buildModelPlaceholderOption.02', { val: val });
    }
    ph.selected = true;
    return ph;
  }

  /** 把 this.modelList 填进下拉（跳过着色文字，能看图的标「看图」）。 */
  private fillModelOptions(sel: HTMLSelectElement, cur: string) {
    // 先清掉上一轮填的（保留第一个占位项）
    while (sel.options.length > 1) sel.remove(sel.options.length - 1);
    if (this.modelList) {
      for (const m of this.modelList) {
        const opt = el('option') as HTMLOptionElement;
        opt.value = m.id;
        // vision === null = 这家没提供能力字段（不是"不能看图"，不能那么写）
        opt.textContent = m.vision === true ? t('settings-ui.fillModelOptions.01', { id: m.id }) : m.id;
        opt.title = m.vision === true
          ? t('settings-ui.fillModelOptions.02')
          : m.vision === false
            ? t('settings-ui.fillModelOptions.03')
            : t('settings-ui.fillModelOptions.04');
        sel.appendChild(opt);
      }
      if (cur !== '' && this.modelList.some((m) => m.id === cur)) sel.value = cur;
    }
    const man = el('option') as HTMLOptionElement;
    man.value = '__manual__';
    man.textContent = t('settings-ui.fillModelOptions.05');
    sel.appendChild(man);
  }

  /** 取模型清单后，把所有模型下拉重新画一遍（当前值保持不变）。 */
  private refreshModelControls() {
    this.root.querySelectorAll<HTMLSelectElement>('[data-model-select]').forEach((sel) => {
      const name = sel.dataset.field || '';
      const cur = String(this.values[name] ?? '');
      sel.textContent = '';
      sel.appendChild(this.buildModelPlaceholderOption(cur));
      this.fillModelOptions(sel, cur);
      sel.value = cur !== '' ? cur : '';
    });
  }

  /**
   * 每行右侧的小齿轮：「恢复默认值」「复制设置名」。
   *
   * 为什么要有它（而不是直接摆两个小按钮）：一行里已经有标签、控件，
   * 再塞两个常驻小按钮会让整页看起来像仪表盘。折叠进菜单里，需要时点一下。
   * 这也是 VS Code 设置的做法（每项右侧齿轮菜单里有「Reset Setting」）。
   *
   * 为什么「复制设置名」有用：用户报障时贴一句「我改了 judge_timeout_ms」，
   * 比说「那个超时的框」能省两轮来回。这也是 VS Code 的做法（Copy Setting ID）。
   */
  private renderGear(def: FieldDef, wrap?: HTMLElement): HTMLElement {
    const box = el('div', 'settings-row__gear');
    const btn = el('button', 'settings-row__gearbtn', '⋯') as HTMLButtonElement;
    btn.type = 'button';
    btn.title = t('settings-ui.renderGear.01');
    btn.setAttribute('aria-label', t('settings-ui.renderGear.02', { label: def.label }));
    btn.setAttribute('aria-expanded', 'false');
    const menu = el('div', 'settings-row__menu');
    menu.hidden = true;

    // 密钥没有「默认值」—— 清空 Key 属于抹掉凭据，不是恢复默认，所以不给这一项
    if (def.type !== 'password') {
      const reset = el('button', 'settings-row__menuitem', t('settings-ui.reset.01')) as HTMLButtonElement;
      reset.type = 'button';
      reset.addEventListener('click', () => { void this.resetField(def); });
      menu.appendChild(reset);
    }
    // ★ 2026-11-17（布局优化 batch 3）：说明默认收起，从齿轮里展开。
    //   实测 28 行说明合计 856 字、每行 15px，把整页撑到 3089px（滚 4 屏），
    //   而它们多是"一般不用改"这种见过一次就不需要的信息。
    //   ⚠ 只有**存在可收起的说明**时才给这一项 —— 没有说明的行点了没反应，
    //     那就是假按钮（master 反复强调不许留的东西）。
    //   ⚠ `--warn`（禁用原因）与 `--simple`（安全提示）永远显示，不收。
    const secHint = wrap?.querySelector<HTMLElement>(
      `.settings-row__hint[data-for="${def.name}"]:not(.settings-row__hint--warn):not(.settings-row__hint--simple)`,
    );
    if (secHint) {
      const toggle = el('button', 'settings-row__menuitem', t('settings-ui.toggle.01')) as HTMLButtonElement;
      toggle.type = 'button';
      toggle.dataset.hintToggle = def.name;
      const paint = () => {
        const shown = secHint.classList.contains('is-shown');
        toggle.textContent = shown ? t('settings-ui.paint.01') : t('settings-ui.paint.02');
        toggle.setAttribute('aria-expanded', String(shown));
      };
      paint();
      toggle.addEventListener('click', () => {
        secHint.classList.toggle('is-shown');
        paint();
        menu.hidden = true;
        btn.setAttribute('aria-expanded', 'false');
      });
      menu.appendChild(toggle);
    }
    const copy = el('button', 'settings-row__menuitem', t('settings-ui.copy.01')) as HTMLButtonElement;
    copy.type = 'button';
    copy.addEventListener('click', () => {
      void this.copyText(def.name);
      menu.hidden = true;
      btn.setAttribute('aria-expanded', 'false');
    });
    menu.appendChild(copy);

    btn.addEventListener('click', (e) => {
      e.stopPropagation();
      const open = menu.hidden;
      // 先关掉别的齿轮菜单（同时开两个会叠在一起）
      this.closeAllMenus();
      menu.hidden = !open;
      btn.setAttribute('aria-expanded', String(open));
    });
    box.appendChild(btn);
    box.appendChild(menu);
    return box;
  }

  private async copyText(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      this.showError(t('settings-ui.copyText.01', { text: text }), 'ok');
    } catch (e) {
      // 剪贴板可能被系统策略禁掉（不是错误用法）—— 退化成"把名字显示出来让用户自己抄"
      this.showError(t('settings-ui.copyText.02', { text: text, e: errText(e) }), 'warn');
    }
  }

  /** 恢复某一项的出厂默认值（默认值由后端 `settings_field_default` 给，不在前端抄一份）。 */
  private async resetField(def: FieldDef) {
    const menu = this.root.querySelector<HTMLElement>(`.settings-row[data-field="${def.name}"] .settings-row__menu`);
    if (menu) menu.hidden = true;
    let defVal: unknown;
    try {
      defVal = await invoke<unknown>('settings_field_default', { settingName: def.name });
    } catch (e) {
      this.showError(t('settings-ui.resetField.01', { label: def.label, e: errText(e) }));
      return;
    }
    if (def.type === 'toggle') {
      const prev = this.values[def.name];
      const want = defVal === true || defVal === 'true';
      this.values[def.name] = want;
      this.refreshControl(def.name);
      void this.writeValue(def.name, want, prev, true);
      return;
    }
    if (def.type === 'password') return; // 已在齿轮里排除，这里是双保险
    const prev = this.values[def.name];
    const asBackend = this.toBackendValue(def, String(defVal ?? ''));
    if (asBackend === null) {
      this.showError(t('settings-ui.resetField.02', { label: def.label, defVal: String(defVal) }));
      return;
    }
    this.values[def.name] = defVal;
    this.refreshControl(def.name);
    void this.writeValue(def.name, asBackend, prev, true);
    this.showError(t('settings-ui.resetField.03', { label: def.label }), 'ok', false, 4000);
  }

  /** 把后端值重新画到控件上（撤销 / 恢复默认后用）。不触发保存。 */
  private refreshControl(name: string) {    const ctrl = this.ctrlByName.get(name);
    const def = FIELD_DEFS.find((d) => d.name === name);
    if (!ctrl || !def) return;
    const raw = this.values[name];
    const val = raw === undefined || raw === null ? '' : String(raw);
    if (def.type === 'toggle') {
      const btn = ctrl as HTMLButtonElement;
      const on = raw === true || raw === 'true';
      this.paintSwitch(btn, on);
      return;
    }
    if (def.type === 'select') {
      const sel = ctrl as HTMLSelectElement;
      if (Array.from(sel.options).some((o) => o.value === val)) sel.value = val;
      return;
    }
    if (def.type === 'password') {
      // 密钥不回填：只更新 placeholder 表示"现在有没有配置"
      const input = ctrl.querySelector<HTMLInputElement>('input');
      if (input) {
        input.value = '';
        input.placeholder = val === '***' ? t('settings-ui.refreshControl.01') : t('settings-ui.refreshControl.02');
      }
      return;
    }
    if (def.type === 'model') {
      const sel = ctrl.querySelector<HTMLSelectElement>('[data-model-select]');
      const man = ctrl.querySelector<HTMLInputElement>('[data-model-manual]');
      const known = this.modelList !== null && this.modelList.some((m) => m.id === val);
      if (sel) {
        sel.textContent = '';
        sel.appendChild(this.buildModelPlaceholderOption(val));
        this.fillModelOptions(sel, val);
        sel.value = val;
      }
      if (man) {
        man.value = val;
        man.hidden = known;
      }
      return;
    }
    const input = ctrl.matches('input, textarea')
      ? (ctrl as HTMLInputElement | HTMLTextAreaElement)
      : ctrl.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea');
    if (input) input.value = val;
  }

  private paintSwitch(btn: HTMLButtonElement, on: boolean) {
    btn.setAttribute('aria-checked', String(on));
    btn.classList.toggle('is-on', on);
    const lbl = btn.querySelector<HTMLElement>('.settings-switch__text');
    if (lbl) lbl.textContent = on ? t('settings-ui.paintSwitch.01') : t('settings-ui.paintSwitch.02');
  }

  // ── 即时保存 ────────────────────────────────────────────────────────────

  /**
   * 排一次保存。
   *
   * `delay = 0` 用于选/开关：改完立刻存（用户点一下就期待它生效）。
   * `delay > 0` 用于文本框：**停手**才存。每敲一个字就发一次请求既慢又吵，
   * 而且输入中途的值大多是不合法的（例如把 15000 删成 15）。
   */
  private queueSave(name: string, ctrl: HTMLElement, delay: number) {
    const old = this.pendingTimers.get(name);
    if (old !== undefined) window.clearTimeout(old);
    if (delay <= 0) {
      this.pendingTimers.delete(name);
      void this.commit(name, ctrl);
      return;
    }
    const tid = window.setTimeout(() => {
      this.pendingTimers.delete(name);
      void this.commit(name, ctrl);
    }, delay);
    this.pendingTimers.set(name, tid);
  }

  /** 立刻把某个字段的待落地改动冲刷出去（失焦 / 切页 / 点测试按钮前）。 */
  private flushNow(name?: string) {
    const names = name ? [name] : Array.from(this.pendingTimers.keys());
    for (const n of names) {
      const tid = this.pendingTimers.get(n);
      if (tid === undefined) continue;
      window.clearTimeout(tid);
      this.pendingTimers.delete(n);
      const ctrl = this.ctrlByName.get(n);
      if (ctrl) void this.commit(n, ctrl);
    }
  }

  /** 读控件当前值 → 校验 → 转后端类型。返回 null 表示「不该存」（空密钥 / 占位 select / 值不合法）。 */
  private readControl(def: FieldDef, ctrl: HTMLElement): { ok: true; value: unknown } | { ok: false; why?: string } {
    if (def.type === 'toggle') {
      const on = ctrl.getAttribute('aria-checked') === 'true';
      return { ok: true, value: on };
    }
    if (def.type === 'select') {
      const sel = ctrl as HTMLSelectElement;
      if (sel.selectedOptions[0]?.dataset.placeholder === '1') {
        return { ok: false, why: t('settings-ui.readControl.01') };
      }
      return { ok: true, value: sel.value };
    }
    if (def.type === 'password') {
      // 同 model：ctrl 可能是 keybox，也可能就是那个 input 本身（queueSave 传的是
      // 触发事件的元素）。在 input 上 querySelector('input') 永远是 null，
      // 于是密钥被当成"空"静默跳过 —— 用户填了 Key、界面没报错、其实没存进库。
      const input = ctrl.matches('input')
        ? (ctrl as HTMLInputElement)
        : ctrl.querySelector<HTMLInputElement>('input');
      const v = input?.value.trim() ?? '';
      if (v === '') return { ok: false }; // 空 = 没动它，静默跳过（不是错误）
      return { ok: true, value: v };
    }
    if (def.type === 'model') {
      // ⚠ `ctrl` 可能是整个 modelbox，也可能是下拉本身或手填框（queueSave 传的是触发
      // 事件的那个元素）。所以先回到公共容器再找，否则在 input 上 querySelector
      // 永远找不到兄弟节点，读出来是空 → 保存被静默跳过（实测踩过）。
      const box = (ctrl.closest('.settings-row__modelbox') ?? ctrl) as HTMLElement;
      // 手填框可见且非空时以手填为准（选了「手动填写…」那一刻下拉是 __manual__）
      const man = box.querySelector<HTMLInputElement>('[data-model-manual]');
      if (man && !man.hidden) {
        const v = man.value.trim();
        if (v === '') return { ok: false, why: t('settings-ui.readControl.02') };
        return { ok: true, value: v };
      }
      const sel = box.querySelector<HTMLSelectElement>('[data-model-select]');
      const v = sel?.value ?? '';
      if (v === '' || v === '__manual__') {
        return { ok: false, why: t('settings-ui.readControl.03') };
      }
      return { ok: true, value: v };
    }
    const field = ctrl.matches('input, textarea')
      ? (ctrl as HTMLInputElement | HTMLTextAreaElement)
      : ctrl.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea');
    const v = (field?.value ?? '').trim();
    if (def.numeric === 'int') {
      if (!/^\d+$/.test(v)) {
        return { ok: false, why: t('settings-ui.readControl.04', { label: def.label, v: v }) };
      }
      const n = Number(v);
      const b = this.bounds[def.name];
      if (b && (n < b.min || n > b.max)) {
        // 单位取 `def.unit`（字典）而不是 `b.unit`（后端已不下发，见 `type Bounds` 的注释）
        return { ok: false, why: t('settings-ui.readControl.05', { label: def.label, min: b.min, max: b.max, unit: def.unit ?? '', n: n }) };
      }
      return { ok: true, value: n };
    }
    if (def.numeric === 'decimal') {
      if (!/^\d+(\.\d+)?$/.test(v)) {
        return { ok: false, why: t('settings-ui.readControl.06', { label: def.label, v: v }) };
      }
      const n = Number(v);
      if (n < 0.3 || n > 0.99) {
        return { ok: false, why: t('settings-ui.readControl.07', { label: def.label, n: n }) };
      }
      // 后端这个字段存的是字符串（settings.rs 的 similar_threshold 用 as_str 解析）
      return { ok: true, value: v };
    }
    return { ok: true, value: v };
  }

  /** 把「人类输入」转成后端认的类型（恢复默认值时用同一套规则）。 */
  private toBackendValue(def: FieldDef, v: string): unknown {
    if (def.numeric === 'int') {
      if (!/^\d+$/.test(v)) return null;
      return Number(v);
    }
    if (def.numeric === 'decimal') {
      if (!/^\d+(\.\d+)?$/.test(v)) return null;
      return v; // 后端这一项存的是字符串（settings.rs 用 as_str 解析）
    }
    return v;
  }

  private async commit(name: string, ctrl: HTMLElement) {
    const def = FIELD_DEFS.find((d) => d.name === name);
    if (!def) return;
    const r = this.readControl(def, ctrl);
    if (!r.ok) {
      if (r.why) this.showError(r.why, 'warn');
      return;
    }
    const prev = this.values[name];
    // 值没变就不写（避免"点了但没改"也刷一次盘、也弹一次"已保存"）
    const same = this.sameValue(def, prev, r.value);
    if (same) return;
    this.values[name] = r.value;
    await this.writeValue(name, r.value, prev, false);
  }

  private sameValue(def: FieldDef, a: unknown, b: unknown): boolean {
    if (def.type === 'toggle') {
      const x = a === true || a === 'true';
      return x === b;
    }
    if (a === null || a === undefined) return false;
    if (typeof b === 'number') return Number(a) === b;
    return String(a) === String(b);
  }

  /**
   * 真正落盘。
   *
   * 失败时的处理原则：**把界面改回去**，而不是"界面显示新值、库里还是旧值"——
   * 后者是最坏的静默失效（用户以为改了，下次启动发现没改）。
   */
  private async writeValue(name: string, value: unknown, prev: unknown, silent: boolean) {
    const def = FIELD_DEFS.find((d) => d.name === name);
    try {
      await invoke('update_settings', { settingName: name, value });
      if (name === 'vault_path' && !this.disposed) this.showVaultLocation();
      log(`[page:settings] updated=${name}`);
      // 密钥：清空输入框 + 改占位文案（不回填明文）
      if (def?.type === 'password') {
        const ctrl = this.ctrlByName.get(name);
        const input = ctrl?.querySelector<HTMLInputElement>('input');
        if (input) {
          input.value = '';
          input.type = 'password';
          input.placeholder = t('settings-ui.writeValue.01');
          const show = ctrl?.querySelector<HTMLButtonElement>('.settings-row__show');
          if (show) show.textContent = t('settings-ui.writeValue.02');
        }
        this.values[name] = '***';
        // 密钥不做撤销：撤销写回 `***` 在后端语义里是「保持旧密文」，等于撤销无效
        this.showError(t('settings-ui.writeValue.03'), 'ok');
        return;
      }
      // 运行时联动（只有悬浮球一项）：失败要说"存了但没生效"，不能假装全好了
      const link = RUNTIME_LINK[name];
      if (link) {
        try {
          await link(value as boolean);
        } catch (linkErr) {
          this.showError(t('settings-ui.writeValue.04', { name: name, linkErr: String(linkErr) }), 'warn');
          return;
        }
      }
      if (this.disposed) return;
      // 判读提供方 / 模型名一变，"这个型号能不能关思考"就可能变 —— 存完立刻重算。
      // 只在 blur 里重算是不够的：手写型号的人打完字不一定会离开输入框，
      // 那期间开关还亮着可点，等于界面在说"能关"，而实际关不掉。
      if (name === 'judge_provider' || name === 'judge_model_name') {
        void this.refreshThinkingHint();
      }
      if (!silent) {
        this.rememberUndo(name, prev);
        this.showUndoToast();
      }
      this.showError('');
    } catch (e) {
      if (this.disposed) return;
      // 落盘失败：控件退回旧值，并明说原因
      this.values[name] = prev;
      if (name === 'search_provider' || name === 'judge_provider') this.refreshKeyHelp();
      this.refreshControl(name);
      this.showError(t('settings-ui.writeValue.05', { p1: def?.label ?? name, e: errText(e) }));
    }
  }

  private rememberUndo(name: string, prev: unknown) {
    this.undoTarget = { name, prev };
  }

  /** 「已保存 · 撤销」小提示（2.6 秒后自己消失，不挡操作、不弹窗）。 */
  private showUndoToast() {
    const page = this.root.querySelector<HTMLElement>('.page-settings');
    if (!page) return;
    let toast = page.querySelector<HTMLElement>('.settings-toast');
    if (!toast) {
      toast = el('div', 'settings-toast');
      toast.setAttribute('role', 'status');
      toast.setAttribute('aria-live', 'polite');
      page.appendChild(toast);
    }
    toast.textContent = '';
    toast.appendChild(el('span', 'settings-toast__text', t('settings-ui.showUndoToast.01')));
    const undo = el('button', 'settings-toast__undo', t('settings-ui.undo.01')) as HTMLButtonElement;
    undo.type = 'button';
    undo.addEventListener('click', () => { void this.undo(); });
    toast.appendChild(undo);
    toast.hidden = false;
    toast.classList.add('is-shown');
    if (this.undoHideTimer !== null) window.clearTimeout(this.undoHideTimer);
    this.undoHideTimer = window.setTimeout(() => {
      this.undoHideTimer = null;
      this.dismissToast();
    }, UNDO_MS);
  }

  private dismissToast() {
    const page = this.root.querySelector<HTMLElement>('.page-settings');
    const toast = page?.querySelector<HTMLElement>('.settings-toast');
    if (toast) {
      toast.classList.remove('is-shown');
      toast.hidden = true;
    }
    this.undoTarget = null;
  }

  /**
   * 撤销：把上一项改回旧值。
   *
   * 为什么只留 2.6 秒、只留一步：这是「手滑了改错了」的逃生口，不是版本历史。
   * 真正的历史版本需要另一套存储与对比界面，不在这一版的范围内（master 已确认）。
   */
  private async undo() {
    const tg = this.undoTarget;
    if (!tg) return;
    const def = FIELD_DEFS.find((d) => d.name === tg.name);
    this.dismissToast();
    if (!def) return;
    if (def.type === 'toggle') {
      const want = tg.prev === true || tg.prev === 'true';
      this.values[def.name] = want;
      this.refreshControl(def.name);
      await this.writeValue(def.name, want, !want, true);
      this.showError(t('settings-ui.undo.02', { label: def.label }), 'ok', false, 3000);
      return;
    }
    const prevStr = tg.prev === undefined || tg.prev === null ? '' : String(tg.prev);
    const asBackend = def.numeric ? this.toBackendValue(def, prevStr) : prevStr;
    if (asBackend === null) {
      this.showError(t('settings-ui.undo.03', { label: def.label, prevStr: prevStr }), 'warn');
      return;
    }
    // 恢复默认值时用过 toBackendValue，这里同一个函数，所以两者口径一致
    this.values[def.name] = tg.prev;
    this.refreshControl(def.name);
    await this.writeValue(def.name, asBackend, tg.prev, true);
    this.showError(t('settings-ui.undo.04', { label: def.label }), 'ok', false, 3000);
    // 只留一层撤销：撤销本身不再产生新的撤销点（再给一层就成了"撤销的撤销"）
    this.undoTarget = null;
  }

  // ── 预设 ────────────────────────────────────────────────────────────────

  /**
   * provider 切换 → 自动填 base_url + model_name（用户可再微调）。
   *
   * ⚠ 只填空值/已知预设值，**不覆盖用户手填的自定义值**：
   *   用户可能把 base_url 指向自己搭的代理，切一下提供方就被冲掉是不可接受的。
   *   判据：当前值等于任何一家的预设值（说明是自动填的）或为空 → 才覆盖。
   */
  private applyPreset(presetKey: string, chosen: string) {
    // 两家预设表的形状不一样（判读有 model_name，检索只有 base_url），所以分开取，
    // 不要 union 到一起再 `'model_name' in preset` 去探类型 —— 那会让每个取值都变成 unknown。
    const isJudge = presetKey === 'judge_provider';
    const judgePreset = isJudge ? PROVIDER_PRESETS[chosen] : undefined;
    const searchPreset = isJudge ? undefined : SEARCH_PRESETS[chosen];
    if (!judgePreset && !searchPreset) return;

    // 「曾经自动填过」的候选值集合：只要当前值是其中某个（或为空），就认为它是自动填的
    const autoBaseUrls = [
      ...Object.values(PROVIDER_PRESETS).map((p) => p.base_url),
      ...Object.values(SEARCH_PRESETS).map((p) => p.base_url),
    ];
    const autoModelNames = Object.values(PROVIDER_PRESETS).map((p) => p.model_name);

    const touch = (field: string, want: string, autoValues: string[]) => {
      const ctrl = this.ctrlByName.get(field);
      const def = FIELD_DEFS.find((d) => d.name === field);
      if (!ctrl || !def) return;
      const input = ctrl.matches('input')
        ? (ctrl as HTMLInputElement)
        : ctrl.querySelector<HTMLInputElement>('input');
      if (!input) return;
      const cur = input.value.trim();
      // 只在「空」或「还是自动填的那个值」时才覆盖：用户手填的代理地址绝不能被冲掉
      if (cur !== '' && !autoValues.includes(cur)) {
        this.showError(t('settings-ui.touch.01', { label: def.label }), 'warn', false, 3000);
        return;
      }
      if (cur === want) return;
      input.value = want;
      void this.commit(field, ctrl);
    };

    if (judgePreset) {
      touch('judge_base_url', judgePreset.base_url, autoBaseUrls);
      touch('judge_model_name', judgePreset.model_name, autoModelNames);
      return;
    }
    // 检索：只换地址，不动 Key
    touch('search_base_url', searchPreset!.base_url, autoBaseUrls);
    const who = SEARCH_PROVIDER_NAMES[chosen] ?? chosen;
    this.showError(
      t('settings-ui.applyPreset.01', { who: who }),
      'warn', false, 5000,
    );
  }

  // ── 状态条 ──────────────────────────────────────────────────────────────

  /**
   * 页面状态条。`msg` 为空 = 隐藏。
   *
   * `kind`：'err' 失败（红）/ 'ok' 成功（绿）/ 'warn' 存了但没完全生效（黄）。
   * 第三态很关键：把「存失败」和「存了但运行时没接上」混成一色，
   * 用户就分不清该重试还是该改配置。
   *
   * ★ 2026-11-16：错误态额外给一个「导出诊断包」按钮 —— 运行日志块删掉之后，
   *   用户真碰到问题时唯一的自助出口就是它（平时完全不出现）。
   */
  private showError(msg: string, kind: 'err' | 'ok' | 'warn' = 'err', attachDiag = false, autoHideMs = 0) {
    if (this.disposed) return;
    const bar = this.root.querySelector<HTMLElement>('#settings-error');
    if (!bar) return;
    if (this.errHideTimer !== null) {
      window.clearTimeout(this.errHideTimer);
      this.errHideTimer = null;
    }
    if (msg === '') {
      bar.hidden = true;
      bar.textContent = '';
      return;
    }
    bar.hidden = false;
    bar.className =
      'settings-error' +
      (kind === 'ok' ? ' settings-error--ok' : kind === 'warn' ? ' settings-error--warn' : '');
    bar.textContent = msg;
    if (kind === 'err' || attachDiag) {
      const diag = el('button', 'settings-error__diag', t('settings-ui.diag.01')) as HTMLButtonElement;
      diag.type = 'button';
      diag.title = t('settings-ui.showError.01');
      diag.addEventListener('click', () => { void this.exportDiag(diag); });
      bar.appendChild(diag);
    }
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'settings-error__dismiss';
    close.setAttribute('aria-label', t('panel.cancel'));
    close.append(createIcon('close'));
    close.onclick = () => this.showError('');
    bar.append(close);
    if (autoHideMs > 0) {
      this.errHideTimer = window.setTimeout(() => {
        this.errHideTimer = null;
        const b = this.root.querySelector<HTMLElement>('#settings-error');
        if (b) { b.hidden = true; b.textContent = ''; }
      }, autoHideMs);
    }
  }

  /**
   * 导出诊断包（替代原来常驻的「运行日志」表格）。
   *
   * 为什么可以导出、但不许常驻展示：用户遇到问题需要一个能交给开发者的东西，
   * 这是**功能**；而一页 100 行事件表摆在设置里，那是**调试入口**（铁律禁止）。
   * 两者用的是同一个后端命令 `events_export`，区别只在于平时看不看得见。
   */
  private async exportDiag(btn: HTMLButtonElement) {
    btn.disabled = true;
    btn.textContent = t('settings-ui.exportDiag.01');
    try {
      const p = await invoke<string>('events_export');
      btn.textContent = t('settings-ui.exportDiag.02');
      this.showError(t('settings-ui.exportDiag.03', { p: p }), 'ok');
    } catch (e) {
      btn.disabled = false;
      btn.textContent = t('settings-ui.exportDiag.04');
      this.showError(t('settings-ui.exportDiag.05', { e: errText(e) }));
    }
  }

  // ── 外观 ────────────────────────────────────────────────────────────────

  /**
   * 「外观」区块（2026-11-14 批 5-A）：深色 / 浅色 / 跟随系统。
   *
   * ── 为什么三档而不是一个"深色模式"开关 ──────────────────────────────
   * 只要有开关，就必须回答"关掉之后是浅色还是系统色"。做成两档（开/关）时，
   * 默认关 = 忽略系统深色，夜间用户一进来被闪一屏白；默认开 = 白天也硬套深色。
   * 三档把这个问题交给用户自己说清，且 `system` 可以当"我不知道，跟着走"。
   *
   * ── 为什么每次点都直接生效、不等"保存" ────────────────────────────
   * 外观与别的设置不同：**看不见效果就没法判断要不要它**。
   * 所以点击 → 立刻落到 DOM（`setAppearance` 内部先 applyThemeToDom）→ 后台写盘。
   * 写盘失败也不回滚（见 `appearance.ts` 文件头的理由）。
   */
  private renderAppearanceBlock(): HTMLElement {
    const block = el('div', 'settings-block settings-appearance');
    block.dataset.appearance = 'root';
    block.appendChild(el('h3', undefined, t('settings.appearance.title')));
    const hint = el('p', 'settings-theme__hint');
    block.appendChild(hint);

    const row = el('div', 'settings-theme');
    row.setAttribute('role', 'group');
    row.setAttribute('aria-label', t('settings.appearance.groupAria'));
    block.appendChild(row);

    const mk = (choice: ThemeChoice, label: string, desc: string): HTMLButtonElement => {
      const b = el('button', 'settings-theme__btn', label) as HTMLButtonElement;
      b.type = 'button';
      b.dataset.theme = choice;
      b.title = desc;
      b.setAttribute('aria-pressed', 'false');
      b.addEventListener('click', () => {
        setAppearance({ theme: choice });
        void flushAppearance().catch((e) => {
          // 写盘失败也不回滚：界面已经变了，回滚反而像"点了没反应"
          this.showError(t('settings.appearance.saveWarn', { e: errText(e) }), 'warn');
        });
        this.paintAppearance();
      });
      return b;
    };
    row.appendChild(
      mk('system', t('settings.theme.system'), t('settings.theme.systemDesc'))
    );
    row.appendChild(mk('light', t('settings.theme.light'), t('settings.theme.lightDesc')));
    row.appendChild(mk('dark', t('settings.theme.dark'), t('settings.theme.darkDesc')));
    block.append(textSizeControl());

    void loadAppearance().then(() => this.paintAppearance());
    this.appearanceUnsub = subscribeAppearance(() => this.paintAppearance());
    return block;
  }

  private paintAppearance() {
    const block = this.root.querySelector<HTMLElement>('[data-appearance="root"]');
    if (!block) return;
    const Row = block.querySelector<HTMLElement>('.settings-theme');
    const hint = block.querySelector<HTMLElement>('.settings-theme__hint');
    if (!Row || !hint) return;
    this.paintAppearanceElements(Row, hint);
  }

  private paintAppearanceElements(row: HTMLElement, hint: HTMLElement) {
    const cur = appearancePrefs().theme;
    row.querySelectorAll<HTMLButtonElement>('[data-theme]').forEach((b) => {
      const on = b.dataset.theme === cur;
      b.setAttribute('aria-pressed', String(on));
      b.classList.toggle('is-active', on);
    });
    // `real` 是**当前实际生效的主题**（跟随系统时它才是真正生效的那个），
    // 所以提示里要说「你现在用的是它」，而不是复述用户选的那一档。
    const real =
      resolveTheme(cur) === 'dark' ? t('settings.appearance.dark') : t('settings.appearance.light');
    hint.textContent =
      cur === 'system'
        ? t('settings.appearance.hintSystem', { real })
        : t('settings.appearance.hintFixed', { real });
  }

  // ── 快捷键 ──────────────────────────────────────────────────────────────

  /**
   * 语言块（2026-12-07 · i18n P1）。
   *
   * ── 为什么是 `<select>` 而不是外观那种分段按钮 ────────────────────────
   * 外观只有 3 档，且"浅色/深色"两个词在任何语言里都短；语言有 9 档，
   * 其中「简体中文 / English / 日本語 / 한국어 / ไทย / Deutsch / Español /
   * Français」并排会占满两行，而且**每个名字长度差一倍**（泰文短、法文长），
   * 分段按钮的等宽假设在别的语言里直接崩掉。下拉天然自适应该语言的字宽。
   *
   * ── 为什么选项文字永远用自己的语言写 ──────────────────────────────────
   * 见 `locale.ts::LOCALE_NAMES` 的注释：找语言的人认的是「Deutsch」，
   * 不是当前界面语言里那个词。
   *
   * ── 为什么切了就重载 ────────────────────────────────────────────────
   * 与外观相反：外观是连续可调的，语言是离散且要求全量一致的 ——
   * 「半边德文半边中文」比慢 200ms 难受得多。所以这里等写盘成功再 reload，
   * 失败则把下拉选回原档并提示（不 reload，界面保持原语言）。
   */
  private renderLanguageBlock(): HTMLElement {
    const block = el('div', 'settings-block settings-language');
    block.dataset.language = 'root';
    block.appendChild(el('h3', undefined, t('settings.language.title')));

    const sel = el('select', 'settings-language__select') as HTMLSelectElement;
    sel.id = 'settings-language-select';
    sel.setAttribute('aria-label', t('settings.language.label'));
    for (const c of LOCALE_CHOICES) {
      const name = c === 'system' ? t('settings.language.system') : LOCALE_NAMES[c];
      const o = document.createElement('option');
      o.value = c;
      o.textContent = name;
      sel.appendChild(o);
    }

    const hint = el('p', 'settings-language__hint');

    sel.addEventListener('change', () => {
      const choice = sel.value as LocaleChoice;
      if (this.hasSession() && !window.confirm(t('learn.reload'))) {
        this.paintLanguageElements(sel, hint);
        return;
      }
      sel.disabled = true;
      void setLocale(choice)
        .then(() => {
          // setLocale 成功时会 reload，走不到这里；只有 reload 被环境挡掉时
          // （见 locale.ts::reloadPage 的 catch）才落到这里刷新提示。
          this.paintLanguageElements(sel, hint);
        })
        .catch((e: unknown) => {
          // 写盘失败：locale.ts 已把内存与 DOM 退回原档，这里把下拉也退回去，
          // 否则界面显示德文、实际生效中文 —— 那是最难查的一种不一致。
          sel.value = localePrefs().locale;
          this.showError(t('settings.language.saveFail', { e: errText(e) }), 'warn');
        })
        .finally(() => {
          sel.disabled = false;
        });
    });

    block.appendChild(sel);
    block.appendChild(el('p', 'settings-language__desc', t('settings.language.desc')));
    block.appendChild(hint);

    void loadLocale().then(() => {
      sel.value = localePrefs().locale;
      this.paintLanguageElements(sel, hint);
    });
    this.languageUnsub = subscribeLocale(() => this.paintLanguageElements(sel, hint));
    return block;
  }

  private paintLanguageElements(sel: HTMLSelectElement, hint: HTMLElement) {
    const choice = localePrefs().locale;
    sel.value = choice;
    const code = resolveLocale(choice);
    const name = LOCALE_NAMES[code];
    hint.textContent =
      choice === 'system'
        ? t('settings.language.hintSystem', { name })
        : t('settings.language.hintFixed', { name });
  }

  // ── 快捷键 ──────────────────────────────────────────────────────────────

  private applyHotkeyVisibility() {
    const block = this.root.querySelector<HTMLElement>('#settings-hotkey-block');
    if (block) block.hidden = platformIsAndroid;
    // 换圈法键同样只在桌面端有意义（Android 没有全局热键，圈法由系统层手绘决定）。
    const modeBlock = this.root.querySelector<HTMLElement>('#settings-lasso-mode-hotkey-block');
    if (modeBlock) modeBlock.hidden = platformIsAndroid;
  }

  private syncHotkeyInput() {
    const input = this.root.querySelector<HTMLInputElement>('#settings-hotkey-input');
    const v = this.values['hotkey'];
    if (input && typeof v === 'string' && v.trim() !== '') input.value = v.trim();
  }

  /**
   * 回填「圈选方式切换键」输入框（2026-11-19 · m09928）。
   *
   * 兜底值与后端 `settings::LASSO_MODE_HOTKEY_DEFAULT`、`default_settings()`、
   * `hotkey.rs` 启动注册的兜底值四处必须一字不差（跨语言没法共用一个常量，只能手工对齐）。
   */
  private syncLassoModeHotkeyInput() {
    const input = this.root.querySelector<HTMLInputElement>('#settings-lasso-mode-hotkey-input');
    const v = this.values['lasso_mode_hotkey'];
    if (input && typeof v === 'string' && v.trim() !== '') input.value = v.trim();
  }

  private renderHotkeyBlock(): HTMLElement {
    const block = el('div', 'settings-hotkey');
    block.id = 'settings-hotkey-block';
    block.appendChild(el('h3', undefined, t('settings-ui.renderHotkeyBlock.01')));
    block.appendChild(el('p', 'settings-hotkey__hint',
      t('settings-ui.renderHotkeyBlock.02')));

    const row = el('div', 'settings-hotkey__row');
    const input = el('input', 'settings-hotkey__input') as HTMLInputElement;
    input.type = 'text';
    input.id = 'settings-hotkey-input';
    input.value = 'Alt+1';
    input.placeholder = 'Alt+1';
    input.setAttribute('aria-label', t('settings-ui.renderHotkeyBlock.03'));
    row.appendChild(input);

    const out = el('div', 'settings-hotkey__out');
    out.hidden = true;

    const rec = el('button', 'settings-hotkey__rec', t('settings-ui.rec.01')) as HTMLButtonElement;
    rec.type = 'button';
    rec.dataset.hotkey = 'rec';
    rec.addEventListener('click', () => { void this.recordHotkey(input, out, rec); });
    row.appendChild(rec);

    const apply = el('button', 'settings-hotkey__apply', t('settings-ui.apply.01')) as HTMLButtonElement;
    apply.type = 'button';
    apply.addEventListener('click', () => { void this.applyHotkey(input, out); });
    row.appendChild(apply);

    block.appendChild(row);
    block.appendChild(out);
    return block;
  }

  /**
 * 「圈选方式切换键」区块（2026-11-19 · 方案 A）。
   *
   * 与 `renderHotkeyBlock` 长得**一模一样**（master 原话「自定义方式和圈选快捷键的
   * 自定义方式一样」），差别只在：DOM id 前缀、默认值 Alt+2、应用时调的那条命令。
   *
   * ⚠ 不复用同一个函数再传参：两块要能各自录制、各自显示状态，
   *   共用一个 `recording` 标志会让「录 Alt+1 时顺手点 Alt+2 那块」互相打断。
   */
  private renderLassoModeHotkeyBlock(): HTMLElement {
    const block = el('div', 'settings-hotkey');
    block.id = 'settings-lasso-mode-hotkey-block';
    block.appendChild(el('h3', undefined, t('settings-ui.renderLassoModeHotkeyBlock.01')));
    block.appendChild(el('p', 'settings-hotkey__hint',
      t('settings-ui.renderLassoModeHotkeyBlock.02')));

    const row = el('div', 'settings-hotkey__row');
    const input = el('input', 'settings-hotkey__input') as HTMLInputElement;
    input.type = 'text';
    input.id = 'settings-lasso-mode-hotkey-input';
    input.value = 'Alt+2';
    input.placeholder = 'Alt+2';
    input.setAttribute('aria-label', t('settings-ui.renderLassoModeHotkeyBlock.03'));
    row.appendChild(input);

    const out = el('div', 'settings-hotkey__out');
    out.hidden = true;

    const rec = el('button', 'settings-hotkey__rec', t('settings-ui.rec.02')) as HTMLButtonElement;
    rec.type = 'button';
    rec.dataset.hotkey = 'rec-mode';
    rec.addEventListener('click', () => { void this.recordLassoModeHotkey(input, out, rec); });
    row.appendChild(rec);

    const apply = el('button', 'settings-hotkey__apply', t('settings-ui.apply.02')) as HTMLButtonElement;
    apply.type = 'button';
    apply.addEventListener('click', () => { void this.applyLassoModeHotkey(input, out); });
    row.appendChild(apply);

    block.appendChild(row);
    block.appendChild(out);
    return block;
  }

  /** 热键区块的状态行：统一管理 hidden 与语义色类，避免四处各写一遍（此前就是四处各写）。 */
  private showHotkeyOut(out: HTMLElement, text: string, kind: 'ok' | 'err' | 'pending') {
    out.hidden = false;
    out.textContent = text;
    out.className =
      'settings-hotkey__out ' +
      (kind === 'ok'
        ? 'settings-hotkey__out--ok'
        : kind === 'err'
          ? 'settings-hotkey__out--err'
          : 'settings-hotkey__out--pending');
  }

  /**
   * 「录制」：点一下 → 临时注销当前全局热键 → 捕获组合键 → **立刻**恢复热键 → 填进输入框。
   *
   * 刻意**不自动应用**：录到组合就立刻换键，容易让用户在没有确认的情况下改掉快捷键；
   * 这里只填进输入框，由用户点「应用」决定。
   */
  private async recordHotkey(input: HTMLInputElement, out: HTMLElement, btn: HTMLButtonElement) {
    // ⚠ 2026-11-19（m09928）：`recordingMode` 也要挡 —— 两块共用同一条 `suspend_hotkey`，
    //   同时录会让后录的那块把先录的那块的键又摘一次，谁都没法正常结束。
    if (this.recording || this.recordingMode) return;
    this.recording = true;
    btn.disabled = true;
    btn.textContent = t('settings-ui.recordHotkey.01');

    const session = await beginHotkeyRecord({
      onStatus: (text, kind) => this.showHotkeyOut(out, text, kind),
      onCombo: (combo) => {
        input.value = combo;
        this.showHotkeyOut(out, t('settings-ui.session.01') + combo + t('settings-ui.session.02'), 'ok');
      },
      // 收尾统一在这里：成功 / Esc 取消 / 超时 / 失败都会走到，按钮不会卡在「按组合键…」
      onEnd: () => {
        this.recording = false;
        btn.disabled = false;
        btn.textContent = t('settings-ui.session.03');
      },
    });

    if (!session) {
      // suspend_hotkey 失败：onStatus 已报过；onEnd 在 beginHotkeyRecord 里不会触发
      // （它是在 suspend 成功之后才挂上的），所以这条分支要自己复原按钮。
      this.recording = false;
      btn.disabled = false;
      btn.textContent = t('settings-ui.recordHotkey.02');
    }
  }

  /** 应用「圈选方式切换键」：预检冲突 → 无硬冲突则 set_lasso_mode_hotkey 生效。 */
  private async applyLassoModeHotkey(input: HTMLInputElement, out: HTMLElement) {
    this.showHotkeyOut(out, t('settings-ui.applyLassoModeHotkey.01'), 'pending');
    // ⚠ 先比对自己另一把键：换成与「圈选快捷键」相同的组合必然注册不上，
    //   而 `check_hotkey_conflict` 的预检只回答"这个组合现在能不能注册"
    //   （它会先把两把都摘掉再探，探得通），报出来的是泛化的「已被其他程序占用」——
    //   用户会去关别的软件，其实是自己跟自己撞了。这里提前给准话。
    const clash = this.hotkeyClashWith('lasso_mode_hotkey', input.value);
    if (clash) {
      this.showHotkeyOut(out, clash, 'err');
      return;
    }
    const r = await applyLassoModeHotkeyText(input.value);
    this.showHotkeyOut(out, r.msg, r.ok ? 'ok' : 'err');
    if (r.ok) {
      this.values['lasso_mode_hotkey'] = input.value.trim();
    }
    // ⚠ 刻意**不**广播 HOTKEY_CHANGED_EVENT：那个事件是给顶栏那颗按钮显示"按什么键开始圈"用的，
    //   换圈法的键与它不是同一件事，广播出去会让顶栏显示成 Alt+2（更糟）。
  }

  /**
   * 判断"要设的键"是否与另一格设置里那把键撞车（2026-11-19 · m09928）。
   *
   * `selfKey` 是被改的那一格（`'hotkey'` / `'lasso_mode_hotkey'`），
   * `raw` 是用户输入的新值。撞车时返回一句能直接显示的准话，否则 null。
   *
   * 为什么在前端也要判一次（后端两处都已判）：后端那两次判定发生在**预检之后**，
   * 而预检会把两把键都摘掉再探，撞车的组合探得通 ⇒ 用户先看到泛化的"被占用"，
   * 根本走不到后端的准话。这里先判，才有准话可分。
   *
   * 比较前必须先归一：`Alt+1` / `alt+1` / `Alt + 1` 是同一个人打的同一个键，
   * 后端 `parse_hotkey` 也是按大小写不敏感 + 去空格解析的。
   */
  private hotkeyClashWith(selfKey: 'hotkey' | 'lasso_mode_hotkey', raw: string): string | null {
    const otherKey = selfKey === 'hotkey' ? 'lasso_mode_hotkey' : 'hotkey';
    const norm = (v: unknown): string =>
      String(v ?? '')
        .trim()
        .toLowerCase()
        .replace(/\s+/g, '');
    const want = norm(raw);
    if (!want) return null;
    const other = norm(this.values[otherKey]);
    if (!other || other !== want) return null;
    const otherLabel = otherKey === 'hotkey' ? t('settings-ui.otherLabel.01') : t('settings-ui.otherLabel.02');
    const otherShown = String(this.values[otherKey] ?? '').trim();
    return t('settings-ui.hotkeyClashWith.01', { otherLabel: otherLabel, otherShown: otherShown });
  }

  /**
   * 「录制」圈选方式切换键（2026-11-19 · m09928）。
   *
   * 与 `recordHotkey` 是同一套流程（`beginHotkeyRecord` 内部会先 suspend、结束时必 resume），
   * 差别只在 `recordingMode` 这个独立标志与按钮文案。
   * ⚠ 同一时刻只允许一块在录制：`beginHotkeyRecord` 会**再摘一次**两把热键，
   *   另一块若正在录，它的键就再也到不了页面了 —— 所以这里要挡住 `this.recording`。
   */
  private async recordLassoModeHotkey(
    input: HTMLInputElement,
    out: HTMLElement,
    btn: HTMLButtonElement,
  ) {
    if (this.recordingMode || this.recording) return;
    this.recordingMode = true;
    btn.disabled = true;
    btn.textContent = t('settings-ui.recordLassoModeHotkey.01');

    const session = await beginHotkeyRecord({
      onStatus: (text, kind) => this.showHotkeyOut(out, text, kind),
      onCombo: (combo) => {
        input.value = combo;
        this.showHotkeyOut(out, t('settings-ui.session.04') + combo + t('settings-ui.session.05'), 'ok');
      },
      onEnd: () => {
        this.recordingMode = false;
        btn.disabled = false;
        btn.textContent = t('settings-ui.session.06');
      },
    });

    if (!session) {
      this.recordingMode = false;
      btn.disabled = false;
      btn.textContent = t('settings-ui.recordLassoModeHotkey.02');
    }
  }

  /** 应用快捷键：预检冲突 → 无硬冲突则 set_hotkey 生效（实现见 app/hotkey-record.ts）。 */
  private async applyHotkey(input: HTMLInputElement, out: HTMLElement) {
    this.showHotkeyOut(out, t('settings-ui.applyHotkey.01'), 'pending');
    // ⚠ 反向拦截同理（m09928）：把「圈选快捷键」设成当前的「换圈法键」时，
    //   预检探得通（两把都被临时摘了），真正注册会撞 ⇒ 报裸的 RegisterHotKey 失败码。
    //   这里先给准话。
    const clash = this.hotkeyClashWith('hotkey', input.value);
    if (clash) {
      this.showHotkeyOut(out, clash, 'err');
      return;
    }
    const r = await applyHotkeyText(input.value);
    this.showHotkeyOut(out, r.msg, r.ok ? 'ok' : 'err');
    if (r.ok) {
      this.values['hotkey'] = input.value.trim();
      // ★ 2026-10-22（清单第 9 条）：键位是全局状态，改完必须广播出去 ——
      //   否则首页顶栏那颗按钮会一直显示旧键名，用户照着按没反应。
      window.dispatchEvent(new CustomEvent(HOTKEY_CHANGED_EVENT, { detail: input.value.trim() }));
    }
  }

  // ── 测试连接（判读 / 检索） ──────────────────────────────────────────────

  /**
   * 探活卡片。`kind === 'judge'` 测判读四字段，`'search'` 测检索四字段。
   *
   * ★ 2026-11-16 新增检索探活：此前只测判读，检索 Key 填错只能等真用的时候
   *   才发现（"检索没生效"和"检索没配"在界面上长得一模一样）。
   *
   * ⚠ 两处保持同一纪律：**只读**，不写设置；密钥绝不回显；
   *   必须由用户**手点**触发 —— 这是真的会外发请求、真的会产生调用费用。
   */
  private renderTestBlock(kind: 'judge' | 'search'): HTMLElement {
    const box = el('div', 'settings-test');
    box.dataset.testKind = kind;
    const title = el('p', 'settings-test__title', kind === 'judge' ? t('settings-ui.title.01') : t('settings-ui.title.02'));
    box.appendChild(title);
    box.appendChild(el('p', 'settings-test__hint',
      kind === 'judge'
        ? t('settings-ui.renderTestBlock.01')
        : t('settings-ui.renderTestBlock.02')));

    const btn = el('button', 'settings-test__btn', t('settings-ui.btn.01')) as HTMLButtonElement;
    btn.type = 'button';
    btn.dataset.testConn = kind;
    btn.addEventListener('click', () => {
      // 点之前先把正在编辑、还没落地的值冲刷出去 —— 否则测的是"上一次保存的值"，
      // 用户会以为"刚填的 Key 居然连不上"
      this.flushNow();
      void (kind === 'judge' ? this.runTestJudge(btn) : this.runTestSearch(btn));
    });
    box.appendChild(btn);
    const out = el('div', 'settings-test__out');
    out.dataset.testOut = kind;
    out.hidden = true;
    box.appendChild(out);
    return box;
  }

  /** 取某字段**当前界面上**的值（用户可能刚改还没保存）。 */
  private currentValue(name: string): string {
    const ctrl = this.ctrlByName.get(name);
    if (!ctrl) return '';
    const def = FIELD_DEFS.find((d) => d.name === name);
    if (def?.type === 'model') {
      // 手填框可见 → 以手填为准；否则看下拉（下拉停在 __manual__ 时退回手填框的旧值）
      const man = ctrl.querySelector<HTMLInputElement>('[data-model-manual]');
      if (man && !man.hidden) return man.value.trim();
      const sel = ctrl.querySelector<HTMLSelectElement>('[data-model-select]');
      const v = sel?.value ?? '';
      return v === '__manual__' ? (man?.value.trim() ?? '') : v;
    }
    if (ctrl.matches('input, textarea, select')) {
      return (ctrl as HTMLInputElement).value;
    }
    const inner = ctrl.querySelector<HTMLInputElement | HTMLSelectElement>('input, select');
    if (inner) return inner.value;
    return '';
  }

  private async runTestJudge(btn: HTMLButtonElement) {
    const out = btn.parentElement?.querySelector<HTMLElement>('.settings-test__out');
    if (!out) return;
    const provider = this.currentValue('judge_provider');
    const baseUrl = this.currentValue('judge_base_url');
    const apiKey = this.currentValue('judge_api_key');
    const model = this.currentValue('judge_model_name');
    this.showTestOut(out, t('settings-ui.runTestJudge.01'), 'pending');
    btn.disabled = true;
    try {
      const r = await invoke<{ ok: boolean; http: number; elapsed_ms: number; models: string[]; error?: string | null }>(
        'test_provider_connection', { provider, baseUrl, apiKey, model },
      );
      const ms = r.elapsed_ms ?? 0;
      if (r.ok) {
        const list = (r.models ?? []).slice(0, 3).join(', ');
        this.showTestOut(out, t('settings-ui.runTestJudge.02', { http: r.http, ms: ms, p1: list ? t('settings-ui.runTestJudge.03') + list : '' }), 'ok');
      } else {
        this.showTestOut(out, t('settings-ui.runTestJudge.04', { http: r.http, p1: r.error ?? '' }).slice(0, 240), 'err');
      }
    } catch (e) {
      this.showTestOut(out, t('settings-ui.runTestJudge.05', { e: errText(e) }).slice(0, 240), 'err');
    } finally {
      btn.disabled = false;
    }
  }

  private async runTestSearch(btn: HTMLButtonElement) {
    const out = btn.parentElement?.querySelector<HTMLElement>('.settings-test__out');
    if (!out) return;
    const provider = this.currentValue('search_provider');
    const baseUrl = this.currentValue('search_base_url');
    const apiKey = this.currentValue('search_api_key');
    const topK = Number(this.currentValue('search_top_k')) || 3;
    const timeoutMs = Number(this.currentValue('search_timeout_ms')) || 2500;
    this.showTestOut(out, t('settings-ui.runTestSearch.01'), 'pending');
    btn.disabled = true;
    try {
      const r = await invoke<{
        ok: boolean; path: string; elapsed_ms: number; results: number; titles?: string[]; error?: string;
      }>('test_search_connection', { provider, baseUrl, apiKey, topK, timeoutMs });
      const ms = r.elapsed_ms ?? 0;
      if (r.ok) {
        const ttl = (r.titles ?? []).slice(0, 2).join(' / ');
        this.showTestOut(out, t('settings-ui.runTestSearch.02', { results: r.results, ms: ms, p1: ttl ? t('settings-ui.bits.02', { ttl: ttl }) : '' }), 'ok');
      } else {
        this.showTestOut(out, t('settings-ui.runTestSearch.03', { p1: r.error || r.path, ms: ms }).slice(0, 240), 'err');
      }
    } catch (e) {
      this.showTestOut(out, t('settings-ui.runTestSearch.04', { e: errText(e) }).slice(0, 240), 'err');
    } finally {
      btn.disabled = false;
    }
  }

  private showTestOut(out: HTMLElement, text: string, kind: 'ok' | 'err' | 'pending') {
    out.hidden = false;
    out.textContent = text;
    out.className =
      'settings-test__out settings-test__out--' + (kind === 'ok' ? 'ok' : kind === 'err' ? 'err' : 'pending');
  }

  // ── 模型与 Key 助手（2026-11-16 第二批）────────────────────────────────

  /**
   * 「取模型清单」：问这一家的 /models，把真实可用的模型名填进「模型名」下拉。
   *
   * 为什么必须手点：这个请求会把这把 Key 发给远端。界面上写明了才点，
   * 不是"打开设置页就偷偷发一次"。
   *
   * 为什么不用第三方目录（models.dev / LiteLLM）：它们是**会过期的快照**，
   * 实测 models.dev 已经把 deepseek-v4-pro 标成不支持图片，与官方文档不符；
   * 而这个软件的痛点正是"界面说能、实际不能"。宁可现场问，问不到就说问不到。
   */
  private async runListModels(btn: HTMLButtonElement) {
    const out = btn.parentElement?.parentElement?.querySelector<HTMLElement>('[data-model-out]');
    if (!out) return;
    const provider = this.currentValue('judge_provider');
    const baseUrl = this.currentValue('judge_base_url');
    const apiKey = this.currentValue('judge_api_key');
    this.showTestOut(out, t('settings-ui.runListModels.01'), 'pending');
    btn.disabled = true;
    try {
      const r = await invoke<{
        ok: boolean; http: number; elapsed_ms: number;
        models: { id: string; vision: boolean | null; context_window: number | null }[];
        error?: string | null;
      }>('settings_list_models', { provider, baseUrl, apiKey });
      const ms = r.elapsed_ms ?? 0;
      if (!r.ok) {
        // 连不上 / 被拒是两件事，文案必须分开（把"连不上"说成"Key 无效"就是冤枉用户）
        // 「还没填 Key」又是第三种：后端在发请求前就拦住了，不能报成 HTTP 错误。
        const why = r.error ?? '';
        const msg = r.http
          ? t('settings-ui.msg.01', { http: r.http, why: why, ms: ms })
          : t('settings-ui.msg.02', { why: why, ms: ms });
        this.showTestOut(out, msg.slice(0, 260), 'err');
        return;
      }
      const list = (r.models ?? []).map((m) => ({ id: m.id, vision: m.vision }));
      this.modelList = list;
      this.refreshModelControls();
      if (list.length === 0) {
        this.showTestOut(out, t('settings-ui.runListModels.02', { ms: ms }), 'err');
        return;
      }
      const canSee = list.filter((m) => m.vision === true).length;
      const noSay = list.filter((m) => m.vision === null).length;
      // 三种能力状态分开说：能看图 / 明说不能 / 这家没提供能力字段（后者不许编成"能"或"不能"）
      const bits = [t('settings-ui.bits.01', { length: list.length, ms: ms })];
      if (canSee > 0) bits.push(t('settings-ui.runListModels.03', { canSee: canSee }));
      if (noSay > 0) bits.push(t('settings-ui.runListModels.04', { noSay: noSay }));
      this.showTestOut(out, t('settings-ui.runListModels.05', { p1: bits.join(clauseSep()) }), 'ok');
    } catch (e) {
      this.showTestOut(out, t('settings-ui.runListModels.06', { e: errText(e) }).slice(0, 260), 'err');
    } finally {
      btn.disabled = false;
    }
  }

  /**
   * 「认出这把 Key 是哪家」：拿 Key 依次问几家常见服务商，谁认它就把
   * 「判读提供方 / 接口地址」填好（**模型名只列出来，等你选** —— master 拍板「甲」）。
   *
   * 填了但不落盘的理由：认出归属是机器的推断，落盘是用户的决定。中间那一步
   * 必须留给人看 —— 推断错了（例如自建中转站转发了两家）也只在界面上错，
   * 不会悄悄写进配置。
   */
  private async runDetectKey(btn: HTMLButtonElement) {
    const out = btn.parentElement?.parentElement?.querySelector<HTMLElement>('[data-model-out]');
    if (!out) return;
    // 界面上没填新 Key 也不要紧：可能上次已经存过（密码框不回填明文）。
    // 真正有没有 Key 由后端判断（它会去解已存的密文），前端别自己下结论 ——
    // 否则「已存过一把 Key」的用户一点就说"你还没填"，等于把他刚存的东西否掉。
    const apiKey = this.currentValue('judge_api_key');
    this.showTestOut(out, t('settings-ui.runDetectKey.01'), 'pending');
    btn.disabled = true;
    try {
      const r = await invoke<{
        found: boolean; reason?: string; provider?: string; base_url?: string;
        models?: string[]; model_hint?: string | null;
        tried?: { provider: string; base_url: string; http: number; reachable: boolean; accepted: boolean; error: string }[];
        message: string;
      }>('settings_detect_key_owner', { apiKey });
      if (!r.found) {
        this.showTestOut(out, r.message, 'err');
        return;
      }
      // 只填不存：直接改控件值，然后让用户自己确认（点下拉框才会 queueSave）
      const provSel = this.ctrlByName.get('judge_provider') as HTMLSelectElement | undefined;
      const urlCtrl = this.ctrlByName.get('judge_base_url');
      if (provSel && r.provider) {
        const hit = Array.from(provSel.options).find((o) => o.value === r.provider);
        if (hit) provSel.value = r.provider;
      }
      if (urlCtrl && r.base_url) {
        const input = urlCtrl.matches('input') ? (urlCtrl as HTMLInputElement) : urlCtrl.querySelector('input');
        if (input) input.value = r.base_url;
      }
      // 模型名只画进清单，不替用户选（master「甲」）
      if (r.models && r.models.length > 0) {
        this.modelList = r.models.map((id) => ({ id, vision: null }));
        this.refreshModelControls();
      }
      this.showTestOut(out, t('settings-ui.runDetectKey.02', { message: r.message }), 'ok');
      // 顺便刷新「关掉思考」的可关性（换家/换型号后结论会变）
      this.refreshThinkingHint();
    } catch (e) {
      this.showTestOut(out, t('settings-ui.runDetectKey.03', { e: errText(e) }).slice(0, 260), 'err');
    } finally {
      btn.disabled = false;
    }
  }

  /**
   * 「验证能不能看图」：发一张左红右蓝的小图，问模型左右分别是什么颜色。
   *
   * 为什么用"真发一张图"而不是查清单：清单只有部分家给（DeepSeek 给 input_modalities，
   * OpenAI 的 /models 只有 id/created/owned_by），而"查不到"不等于"不能用"。
   * 真正能回答这个问题的方式只有一种 —— 发一张图，看它认不认得出来。
   */
  private async runTestVision(btn: HTMLButtonElement) {
    const out = btn.parentElement?.parentElement?.querySelector<HTMLElement>('[data-model-out]');
    if (!out) return;
    const provider = this.currentValue('judge_provider');
    const baseUrl = this.currentValue('judge_base_url');
    const apiKey = this.currentValue('judge_api_key');
    const model = this.currentValue('judge_model_name');
    this.showTestOut(out, t('settings-ui.runTestVision.01'), 'pending');
    btn.disabled = true;
    try {
      const r = await invoke<{
        ok: boolean; path: string; elapsed_ms: number; answer?: string; error?: string;
      }>('settings_test_vision', { provider, baseUrl, apiKey, model });
      const ms = r.elapsed_ms ?? 0;
      const ans = r.answer ? t('settings-ui.ans.01', { answer: r.answer }) : '';
      if (r.path === 'vision_ok') {
        this.showTestOut(out, t('settings-ui.runTestVision.02', { ans: ans, ms: ms }), 'ok');
      } else if (r.path === 'vision_fail') {
        this.showTestOut(out, t('settings-ui.runTestVision.03', { ans: ans, ms: ms }), 'err');
      } else if (r.path === 'unsupported') {
        this.showTestOut(out, t('settings-ui.runTestVision.04', { p1: r.error ?? '', ans: ans, ms: ms }).slice(0, 260), 'err');
      } else if (r.path === 'not_configured') {
        this.showTestOut(out, r.error ?? t('settings-ui.runTestVision.05'), 'err');
      } else {
        this.showTestOut(out, t('settings-ui.runTestVision.06', { p1: r.error ?? r.path, ans: ans, ms: ms }).slice(0, 260), 'err');
      }
    } catch (e) {
      this.showTestOut(out, t('settings-ui.runTestVision.07', { e: errText(e) }).slice(0, 260), 'err');
    } finally {
      btn.disabled = false;
    }
  }

  /**
   * 刷新「关掉模型的思考过程」这一项的可关性。
   *
   * 换判读提供方 / 换模型名之后都要调 —— 型号一变，"能不能关"就可能变
   * （智谱 GLM-5.3 系、千问个别型号强制思考）。判据全部来自后端
   * `settings_thinking_hint`，前端不存第二份表。
   */
  private async refreshThinkingHint() {
    const provider = this.currentValue('judge_provider');
    const model = this.currentValue('judge_model_name');
    let h: { field: string | null; blocked: string | null; applies: boolean };
    try {
      h = await invoke('settings_thinking_hint', { provider, model });
    } catch (e) {
      // 拿不到就维持原样（不因为一次读取失败就把开关变灰 —— 那会让功能凭空消失）
      log(`[page:settings] settings_thinking_hint 读取失败，保持原状 ${String(e)}`);
      return;
    }
    const ctrl = this.ctrlByName.get('judge_disable_thinking');
    if (!ctrl) return;
    const btn = ctrl as HTMLButtonElement;
    const row = btn.closest<HTMLElement>('.settings-rowwrap');
    // 先清掉上一轮的说明（换家后旧原因就不成立了，不能留着）
    row?.querySelectorAll<HTMLElement>('.settings-row__hint--warn').forEach((n) => {
      if (n.dataset.for === 'judge_disable_thinking') n.remove();
    });
    if (h.applies) {
      btn.removeAttribute('disabled');
      return;
    }
    btn.setAttribute('disabled', 'disabled');
    const why = h.blocked
      ?? (h.field === null ? t('settings-ui.why.01') : t('settings-ui.why.02'));
    if (row) {
      const p = el('p', 'settings-row__hint settings-row__hint--warn', why);
      p.dataset.for = 'judge_disable_thinking';
      row.appendChild(p);
    }
  }

  // ── 维护 / 回收站 / 关于 ────────────────────────────────────────────────

  private renderMaintenanceBlock(): HTMLElement {
    const block = el('div', 'settings-maint');
    block.appendChild(el('h3', undefined, t('settings-ui.renderMaintenanceBlock.01')));
    block.appendChild(el('p', 'settings-maint__hint',
      t('settings-ui.renderMaintenanceBlock.02')));

    const row = el('div', 'settings-maint__row');
    const out = el('pre', 'settings-maint__out');
    out.dataset.maint = 'out';
    out.hidden = true;

    const exportBtn = el('button', 'settings-maint__btn', t('settings-ui.exportBtn.01')) as HTMLButtonElement;
    exportBtn.type = 'button';
    exportBtn.dataset.maint = 'export';
    exportBtn.addEventListener('click', () => { void this.runExport(exportBtn, out); });
    row.appendChild(exportBtn);

    const rebuildBtn = el('button', 'settings-maint__btn', t('settings-ui.rebuildBtn.01')) as HTMLButtonElement;
    rebuildBtn.type = 'button';
    rebuildBtn.dataset.maint = 'rebuild-dry';
    rebuildBtn.addEventListener('click', () => { void this.runRebuild(true, out); });
    row.appendChild(rebuildBtn);

    block.appendChild(row);
    block.appendChild(out);
    block.appendChild(this.renderTrashBlock());
    block.appendChild(this.renderAboutBlock());
    return block;
  }

  private showMaint(out: HTMLElement, text: string, isErr = false) {
    out.hidden = false;
    out.textContent = text;
    out.className = 'settings-maint__out' + (isErr ? ' settings-maint__out--err' : ' settings-maint__out--ok');
  }

  private maintenanceBusy = false;

  private setMaintenanceBusy(busy: boolean) {
    this.maintenanceBusy = busy;
    this.root.querySelectorAll<HTMLButtonElement>('.settings-maint__row button[data-maint]')
      .forEach((button) => { button.disabled = busy; });
  }

  private async runExport(btn: HTMLButtonElement, out: HTMLElement) {
    if (this.maintenanceBusy) return;
    this.removeRebuildApply();
    this.setMaintenanceBusy(true);
    btn.textContent = t('settings-ui.runExport.01');
    try {
      const r = await invoke<{ dir: string; files: number; categories: number; errors: string[] }>('export_knowledge', { only: null });
      if (r.errors.length) {
        this.showMaint(out, t('settings-ui.runExport.03', { e: [r.dir, ...r.errors].join('\n') }), true);
      } else {
        this.showMaint(out, t('settings-ui.runExport.02', { categories: r.categories, files: r.files, dir: r.dir }));
      }
    } catch (e) {
      this.showMaint(out, t('settings-ui.runExport.03', { e: errText(e) }), true);
    } finally {
      this.setMaintenanceBusy(false);
      btn.textContent = t('settings-ui.runExport.04');
    }
  }

  private async runRebuild(dry: boolean, out: HTMLElement) {
    if (this.maintenanceBusy) return;
    const vault = this.values?.['vault_path'];
    this.removeRebuildApply();
    this.setMaintenanceBusy(true);
    try {
      const report = await invoke<string>('kmp_rebuild_index', { dryRun: dry });
      this.showMaint(out, report);
      if (dry && vault === this.values?.['vault_path'] && this.root.contains(out)) {
        this.showRebuildApply(out);
      }
    } catch (e) {
      this.showMaint(out, t('settings-ui.runRebuild.02', { e: errText(e) }), true);
    } finally {
      this.setMaintenanceBusy(false);
    }
  }

  private removeRebuildApply() {
    this.root.querySelectorAll<HTMLElement>('[data-maint="rebuild-apply"]').forEach((n) => n.remove());
  }

  private showRebuildApply(out: HTMLElement) {
    this.removeRebuildApply();
    const btn = el('button', 'settings-maint__btn settings-maint__btn--danger', t('settings-ui.btn.02')) as HTMLButtonElement;
    btn.type = 'button';
    btn.dataset.maint = 'rebuild-apply';
    const vault = this.values?.['vault_path'];
    btn.addEventListener('click', () => {
      if (!this.root.contains(btn) || vault !== this.values?.['vault_path']) {
        this.removeRebuildApply();
        return;
      }
      if (!window.confirm(t('settings-ui.showRebuildApply.01'))) return;
      this.removeRebuildApply();
      void this.runRebuild(false, out);
    });
    out.insertAdjacentElement('afterend', btn);
  }

  private renderTrashBlock(): HTMLElement {
    const box = el('div', 'settings-trash');
    box.dataset.trash = 'root';
    box.appendChild(el('h3', undefined, t('settings-ui.renderTrashBlock.01')));
    box.appendChild(el('p', 'settings-maint__hint',
      t('settings-ui.renderTrashBlock.02')));

    const stat = el('p', 'settings-trash__stat', t('settings-ui.stat.01'));
    stat.dataset.trash = 'stat';
    box.appendChild(stat);
    const list = el('div', 'settings-trash__list');
    list.dataset.trash = 'list';
    box.appendChild(list);

    const row = el('div', 'settings-maint__row');
    const refresh = el('button', 'settings-maint__btn', t('settings-ui.refresh.01')) as HTMLButtonElement;
    refresh.type = 'button';
    refresh.dataset.trash = 'refresh';
    refresh.addEventListener('click', () => { void this.paintTrash(stat, list, true); });
    row.appendChild(refresh);

    const empty = el('button', 'settings-maint__btn settings-maint__btn--danger', t('settings-ui.empty.01')) as HTMLButtonElement;
    empty.type = 'button';
    empty.dataset.trash = 'empty';
    empty.addEventListener('click', () => { void this.emptyTrash(stat, list); });
    row.appendChild(empty);
    box.appendChild(row);

    const note = el('p', 'settings-trash__note');
    note.dataset.trash = 'note';
    note.hidden = true;
    box.appendChild(note);

    const out = el('pre', 'settings-maint__out');
    out.dataset.trash = 'out';
    out.hidden = true;
    box.appendChild(out);

    void this.paintTrash(stat, list, true);
    return box;
  }

  private showTrashNote(note: HTMLElement | null, text: string, isErr = false) {
    if (!note) return;
    note.hidden = false;
    note.textContent = text;
    note.className = 'settings-trash__note' + (isErr ? ' settings-trash__note--err' : '');
  }

  private async paintTrash(stat: HTMLElement, list: HTMLElement, force = false) {
    if (!force && list.childElementCount > 0) return;
    stat.textContent = t('settings-ui.paintTrash.01');
    let items: TrashEntry[] = [];
    try {
      items = await loadTrash();
    } catch (e) {
      // 取不到就明说：空清单和读失败长得一样，是最容易骗人的地方
      stat.textContent = t('settings-ui.paintTrash.02', { e: errText(e) });
      list.textContent = t('settings-ui.paintTrash.03');
      log(`[ui:settings] 回收站清单读取失败 ${String(e)}`);
      return;
    }
    const bytes = items.reduce((n, it) => n + (it.bytes ?? 0), 0);
    stat.textContent =
      items.length === 0
        ? t('settings-ui.paintTrash.04')
        : t('settings-ui.paintTrash.05', { length: items.length, p1: humanBytes(bytes) }) +
          (bytes > TRASH_WARN_BYTES ? t('settings-ui.paintTrash.06') : '');
    list.textContent = '';
    if (items.length === 0) return;
    const note = this.root.querySelector<HTMLElement>('[data-trash="note"]');
    for (const it of items) {
      list.appendChild(this.trashRow(it, stat, list, note));
    }
  }

  private trashRow(it: TrashEntry, stat: HTMLElement, list: HTMLElement, note: HTMLElement | null): HTMLElement {
    const row = el('div', 'settings-trash__row');
    const name = el('span', 'settings-trash__name', it.name || it.originalPath || t('settings-ui.name.01'));
    name.title = it.originalPath || '';
    row.appendChild(name);
    row.appendChild(el('span', 'settings-trash__meta',
      `${humanBytes(it.bytes ?? 0)} · ${humanWhen(it.deletedAt ?? 0)}`));

    const restore = el('button', 'settings-maint__btn', t('settings-ui.restore.01')) as HTMLButtonElement;
    restore.type = 'button';
    restore.dataset.trashAct = 'restore';
    restore.addEventListener('click', () => { void this.restoreTrashOne(it, stat, list, note); });
    row.appendChild(restore);

    const purge = el('button', 'settings-maint__btn settings-maint__btn--danger', t('settings-ui.purge.01')) as HTMLButtonElement;
    purge.type = 'button';
    purge.dataset.trashAct = 'purge';
    purge.addEventListener('click', () => { void this.purgeTrashOne(it, stat, list, note); });
    row.appendChild(purge);
    return row;
  }

  private async restoreTrashOne(it: TrashEntry, stat: HTMLElement, list: HTMLElement, note: HTMLElement | null) {
    if (!window.confirm(t('settings-ui.restoreTrashOne.01', { name: it.name }))) return;
    try {
      await restoreFromTrash(it.id);
      resetShelfCache();
      this.showTrashNote(note, t('settings-ui.restoreTrashOne.02', { name: it.name }), false);
      await this.paintTrash(stat, list, true);
    } catch (e) {
      this.showTrashNote(note, t('settings-ui.restoreTrashOne.03', { e: errText(e) }), true);
      log(`[ui:settings] 回收站恢复失败 ${String(e)}`);
    }
  }

  private async purgeTrashOne(it: TrashEntry, stat: HTMLElement, list: HTMLElement, note: HTMLElement | null) {
    if (!window.confirm(t('settings-ui.purgeTrashOne.01', { name: it.name }))) return;
    try {
      await purgeFromTrash(it.id);
      this.showTrashNote(note, t('settings-ui.purgeTrashOne.02', { name: it.name }), false);
      await this.paintTrash(stat, list, true);
    } catch (e) {
      this.showTrashNote(note, t('settings-ui.purgeTrashOne.03', { e: errText(e) }), true);
      log(`[ui:settings] 回收站彻底删除失败 ${String(e)}`);
    }
  }

  private async emptyTrash(stat: HTMLElement, list: HTMLElement) {
    if (!window.confirm(t('settings-ui.emptyTrash.01'))) return;
    try {
      const n = await emptyTrash();
      const note = this.root.querySelector<HTMLElement>('[data-trash="note"]');
      this.showTrashNote(note, t('settings-ui.emptyTrash.02', { n: n.count }), false);
      await this.paintTrash(stat, list, true);
    } catch (e) {
      const note = this.root.querySelector<HTMLElement>('[data-trash="note"]');
      this.showTrashNote(note, t('settings-ui.emptyTrash.03', { e: errText(e) }), true);
      log(`[ui:settings] 清空回收站失败 ${String(e)}`);
    }
  }

  /**
   * 「关于」：版本 / 数据在哪 / 卡片数。
   *
   * 为什么放在设置页最底部：用户排障时第一句总是「我装的是哪个版本、我的数据在哪」——
   * 以前这两个答案要去翻启动日志，等于要用户自己去挖。这里只读，一个按钮都不放。
   */
  private renderAboutBlock(): HTMLElement {
    const box = el('div', 'settings-about');
    box.dataset.about = 'root';
    box.appendChild(el('h3', undefined, t('settings-ui.renderAboutBlock.01')));
    const dl = el('dl', 'settings-about__list');
    box.appendChild(dl);
    void this.paintAbout(dl);
    return box;
  }

  private async paintAbout(dl: HTMLElement) {
    let info: Record<string, unknown>;
    try {
      info = await invoke<Record<string, unknown>>('app_about');
      this.vaultInfo = info;
      this.showVaultLocation();
    } catch (e) {
      dl.textContent = t('settings-ui.paintAbout.01', { e: errText(e) });
      return;
    }
    const rows: [string, string][] = [
      [t('settings-ui.rows.01'), showOrDash(info['version'])],
      [t('settings-ui.rows.02'), showOrDash(info['build'])],
      [t('settings-ui.rows.03'), showOrDash(info['platform'])],
      [t('settings-ui.rows.04'), showOrDash(info['vault_path'])],
      [t('settings-ui.rows.05'), t('settings-ui.rows.06', { p1: showOrDash(info['card_count']) })],
      [t('settings-ui.rows.07'), showOrDash(info['settings_path'])],
      [t('settings-ui.rows.08'), showOrDash(info['app_data_dir'])],
      [t('settings-ui.rows.09'), showOrDash(info['db_path'])],
    ];
    dl.textContent = '';
    for (const [k, v] of rows) {
      const dt = el('dt', 'settings-about__key', k);
      const dd = el('dd', 'settings-about__val', v);
      dd.title = v; // 长路径被截断时能悬停看全
      dl.appendChild(dt);
      dl.appendChild(dd);
    }
  }

  // ── 生命周期 ────────────────────────────────────────────────────────────

  /**
   * 路由切走时调用。
   *
   * ★ 2026-11-16：这里多了一件事 —— **把还有 0.6s 才到点的文本改动立刻冲刷掉**。
   *   上一版是"每行一个保存按钮"，用户点了才存；现在是"停手就存"，
   *   那么"打完字立刻点侧栏切走"就成了一个真实的丢数据窗口。0.6 秒很短但不是零。
   */
  unmount() {
    this.disposed = true;
    window.removeEventListener('keydown', this.onSearchKey);
    this.root.removeEventListener('scroll', this.syncSections);
    if (this.navFrame) cancelAnimationFrame(this.navFrame);
    this.flushNow();
    if (this.undoHideTimer !== null) {
      window.clearTimeout(this.undoHideTimer);
      this.undoHideTimer = null;
    }
    if (this.errHideTimer !== null) {
      window.clearTimeout(this.errHideTimer);
      this.errHideTimer = null;
    }
    for (const tid of this.pendingTimers.values()) window.clearTimeout(tid);
    this.pendingTimers.clear();
    if (this.appearanceUnsub) {
      this.appearanceUnsub();
      this.appearanceUnsub = null;
    }
    if (this.languageUnsub) {
      this.languageUnsub();
      this.languageUnsub = null;
    }
  }

  /**
   * 前端 DOM 自检（供 runSettings63SelfTest）。
   *
   * 判据口径与上一版保持一致（字段齐全 / provider 六项 / 密码框 + 显示按钮），
   * 并补上这一版新增的几件事：分组数、开关控件、齿轮菜单、搜索框、
   * 「旧版每行一个保存按钮」必须已经消失。
   */
  async selfTest(): Promise<Record<string, unknown>> {
    const res: Record<string, unknown> = {};
    const rows = Array.from(this.root.querySelectorAll<HTMLElement>('.settings-row[data-field]'));
    const names = new Set(rows.map((r) => r.dataset.field || ''));
    const ROW_KEYS = new Set(FIELD_DEFS.map((d) => d.name));
    const missing = [...ROW_KEYS].filter((n) => !names.has(n));
    res['fields12'] = names.size >= 12 && missing.length === 0;
    res['rowCount'] = rows.length;
    // i18n-keep：开发者自检字段（runSettings63SelfTest 按字面比 ''无''），不进界面
    res['fields12_detail'] = `rows=${rows.length} missing=${missing.join(',') || '无'}`;

    const NEW5 = ['judge_provider', 'judge_base_url', 'judge_api_key', 'judge_model_name', 'judge_embedded_model_name'];
    res['new5'] = NEW5.every((n) => names.has(n));

    const provSel = this.root.querySelector<HTMLSelectElement>('.settings-row[data-field="judge_provider"] select');
    const opts = provSel ? Array.from(provSel.options).map((o) => o.value) : [];
    res['provider6'] = opts.length >= 6 && opts.includes('deepseek') && opts.includes('ollama');
    res['provider6_detail'] = `options=${opts.length} list=${opts.join(',')}`;

    const keyRow = this.root.querySelector<HTMLElement>('.settings-row[data-field="judge_api_key"]');
    const pw = keyRow?.querySelector<HTMLInputElement>('input[type="password"]');
    const show = keyRow?.querySelector<HTMLButtonElement>('.settings-row__show');
    res['apiPw'] = !!pw;
    res['showBtn'] = !!show;
    res['apiPwDetail'] = `type=${pw?.type ?? 'none'} value_len=${pw?.value.length ?? -1} placeholder=${pw?.placeholder ?? ''} showBtn=${!!show}`;
    res['testBtn'] = !!this.root.querySelector('.settings-test__btn');

    const SEARCH6 = ['search_enabled', 'search_provider', 'search_api_key', 'search_base_url', 'search_top_k', 'search_timeout_ms'];
    res['search6'] = SEARCH6.every((n) => names.has(n));
    const searchKeyRow = this.root.querySelector<HTMLElement>('.settings-row[data-field="search_api_key"]');
    const spw = searchKeyRow?.querySelector<HTMLInputElement>('input[type="password"]');
    const searchSel = this.root.querySelector<HTMLSelectElement>('.settings-row[data-field="search_provider"] select');
    const searchOpts = searchSel ? Array.from(searchSel.options).map((o) => o.value) : [];
    res['searchPrivPw'] = !!spw && searchOpts.includes('bocha');
    res['searchSel'] = `provider=${searchOpts.join(',')} keyPw=${!!spw}`;

    // ── 2026-11-16 新增判据 ──
    const groups = Array.from(this.root.querySelectorAll<HTMLElement>('.settings-group[data-group]'));
    res['group6'] = groups.length >= 5;
    res['group6_detail'] = `groups=${groups.length} ids=${groups.map((g) => g.dataset.group).join(',')}`;
    // 开关控件：所有布尔项都必须是 role=switch，而不是 value=true/false 的下拉
    const switches = this.root.querySelectorAll<HTMLElement>('.settings-switch[role="switch"]');
    res['switch7'] = switches.length >= 7;
    res['switch7_detail'] = `switches=${switches.length}`;
    // 齿轮菜单：每行一个（能恢复默认值 / 复制设置名）
    const gears = this.root.querySelectorAll('.settings-row__gear .settings-row__gearbtn');
    res['gear'] = gears.length >= FIELD_DEFS.length - 2;
    res['gear_detail'] = `gears=${gears.length} fields=${FIELD_DEFS.length}`;
    // 搜索框 + 密度切换
    res['toolbar'] = !!this.root.querySelector('#settings-search') && !!this.root.querySelector('.settings-density__btn');
    // 旧版遗留必须清零：每行一个「保存」按钮曾在全页造成 26 个热区 + 26 次往返
    res['noSaveBtn'] = this.root.querySelectorAll('.settings-row__save').length === 0;
    // 运行日志块必须已经不在页面上（铁律：界面不许有日志/调试入口）
    res['noEvents'] = !this.root.querySelector('.settings-events');
    // 关于块必须有内容（版本 / 数据目录），且不能是「加载中」
    const aboutDl = this.root.querySelector<HTMLElement>('.settings-about__list');
    const aboutDts = aboutDl ? aboutDl.querySelectorAll('dt').length : 0;
    res['about'] = aboutDts >= 6;
    res['about_detail'] = `dl_rows=${aboutDts}`;
    // 判读与检索各有一个探活按钮（2026-11-16 第二批后页面上按钮变多，所以按 data 属性数，不按总数）
    const connBtns = this.root.querySelectorAll('[data-test-conn]');
    res['twoTest'] = connBtns.length === 2;
    res['twoTest_detail'] = `connBtns=${connBtns.length}`;
    // 模型与 Key 助手：三个按钮都在（取清单 / 认 Key / 验看图）
    const modelTools = Array.from(this.root.querySelectorAll<HTMLElement>('[data-model-tool]'))
      .map((b) => b.dataset.modelTool || '');
    res['modelTools'] = ['list', 'detect', 'vision'].every((k) => modelTools.includes(k));
    res['modelTools_detail'] = `tools=${modelTools.join(',')}`;
    // 模型名必须是「下拉 + 手填」两件套，不能退化成裸输入框
    const modelRow = this.root.querySelector<HTMLElement>('.settings-row[data-field="judge_model_name"]');
    res['modelSelect'] = !!modelRow?.querySelector('[data-model-select]') && !!modelRow?.querySelector('[data-model-manual]');

    // ── 2026-12-02：两个 Key 提到整页最上方 + 一键去官网取 Key ──
    // 为什么要断言"第一组就是 keys"：这次改动的核心就是把 Key 挪到最顶。
    // 只断言"keys 组存在"挡不住回归 —— 它完全可以存在而排在最后，
    // 那种回归在页面上看起来一切正常，只有新用户会先撞上"没配 Key"才去找。
    const firstGroup = this.root.querySelector<HTMLElement>('.settings-group[data-group]');
    res['keysFirst'] = firstGroup?.dataset.group === 'keys';
    res['keysFirst_detail'] = `first=${firstGroup?.dataset.group ?? 'none'}`;
    // 两把 Key 都必须在同一组里（拆到两处就又变成"知道有这回事才找得到"）
    const keysGroup = this.root.querySelector<HTMLElement>('.settings-group[data-group="keys"]');
    const keysGroupFields = Array.from(keysGroup?.querySelectorAll<HTMLElement>('.settings-row[data-field]') ?? [])
      .map((r) => r.dataset.field || '');
    res['keysGroupBoth'] =
      keysGroupFields.includes('judge_api_key') && keysGroupFields.includes('search_api_key');
    // i18n-keep：开发者自检字段（runSettings63SelfTest 按字面比 ''无''），不进界面
    res['keysGroupBoth_detail'] = `fields=${keysGroupFields.join(',') || '无'}`;
    // 「去取 Key」按钮：两把 Key 各一个（清单拉不到时是 0，那时这条会是 false ——
    // 这是对的：没有清单就说明后端那条命令没通，本来就该红）
    const getKeyBtns = Array.from(this.root.querySelectorAll<HTMLElement>('[data-key-help]'))
      .map((b) => b.dataset.keyHelp || '');
    res['keyHelp2'] = getKeyBtns.length === 2 && getKeyBtns.includes('deepseek') && getKeyBtns.includes('bocha');
    // i18n-keep：开发者自检字段（runSettings63SelfTest 按字面比 ''无''），不进界面
    res['keyHelp2_detail'] = `btns=${getKeyBtns.join(',') || '无'}`;
    return res;
  }
}
