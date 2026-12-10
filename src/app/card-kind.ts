// card-kind.ts —— 卡片的「类型 / 家族」判定的**唯一实现**
//
// ★ 为什么单独成文件（而不是留在 CardList 里）：
//   卡片区现在有两处要用同一套判定 ——
//     ① `app/pages/CardList.ts`：卡片墙上的类型 pill 与整卡配色；
//     ② `app/components/CardDetail.ts`：分栏阅读区右上角的类型标记。
//   两处各写一遍必然漂移（改了 pill 文案，阅读区没跟着改），而且**不报错**。
//
// ★ 两个维度，别混：
//   · **家族（kind）** = 图谱口径，决定**颜色**。与 `graph.rs` 的 `card_kind_of` 同一套：
//       subject 学科卡 → 青绿 ／ multi 多关键词卡（≥2 个关键词）→ 紫 ／
//       single 单关键词卡 → 橙 ／ bridge 桥卡 → 紫这一族 ／ study 点读卡 → 蓝。
//   · **来源（origin）** = 用户口径，决定**pill 文字**：圈选 / 术语 / 桥接 / 点读 / 学科。
//   同一张卡在图谱和卡片区是同一个颜色；用户又能一眼分出"我圈的还是它自己长的"。

/** `origin` 的归一值（小写、去空白）。 */
import { t } from './locale';

export function normalizeOrigin(origin: string | undefined | null): string {
  return (origin ?? "").trim().toLowerCase();
}

/**
 * 卡片的图谱家族 —— 决定配色。
 *
 * 与后端 `card_excerpt::kind_of` **同一套规则**（那边是权威实现，这里是兜底）：
 * 后端已经回传 `kind` 时直接用它的；没有（旧 mock / 旧数据）才自己推一遍。
 */
export function kindOf(origin: string | undefined | null, kwCount: number, backendKind?: string): string {
  const k = (backendKind ?? "").trim();
  if (k) return k;
  const o = normalizeOrigin(origin);
  // ★ 2026-12-10（语言卡进卡片区）：`lang` 必须是**独立家族**，不能落进 multi/single。
  //   后端 `list_cards` 对语言卡已回传 `kind: "lang"`（走的是上面那条快路径），
  //   这里兜底是为了「后端没给 kind 的旧数据」也不至于把一张长文卡染成紫色多关键词卡。
  if (o === "lang") return "lang";
  if (o === "subject") return "subject";
  if (o === "bridge") return "bridge";
  if (o === "study") return "study";
  return kwCount >= 2 ? "multi" : "single";
}

/**
 * 类型 pill 的文字 —— 这张卡**怎么来的**。
 *
 * ⚠ 圈选卡（`origin` 为空）也包括迁移前的老卡：批9 的口径是
 *   "缺 `origin` 的老卡全部来自圈选截图，本来就属于记忆库口径"。
 *
 * ★ 2026-11-19（「关系卡（这个就是现在的桥卡，改一个名字）」
 *   + m08617「加第五个，名词卡（也就是术语卡）」）：这里给**人看**的两个词改了 ——
 *     · `bridge`："桥接" → **"关系"**（它表达的是"两件事的联系"，"桥"只是个比喻）
 *     · `term`  ："术语" → **"名词"**（master 说"名词卡（也就是术语卡）"，
 *                 所以界面上叫"名词卡"，后端 `origin` 值仍叫 `term`）
 *   ⚠ **只改字，不改数据**：`normalizeOrigin`/`kindOf`/`toneOf`/`CardTone`
 *     一律不动 —— frontmatter 里存的还是 `bridge`/`term`，配色也照旧
 *     （关系卡仍是淡紫、名词卡仍是暖黄纸感）。改的是"叫什么"，不是"是什么"。
 */
export function typeLabel(origin: string | undefined | null): string {
  const o = normalizeOrigin(origin);
  if (o === "term") return t('cardkind.typeLabel.01');
  if (o === "bridge") return t('cardkind.typeLabel.02');
  if (o === "study") return t('cardkind.typeLabel.03');
  if (o === "subject") return t('cardkind.typeLabel.04');
  return t('cardkind.typeLabel.05');
}

/**
 * 类型的**徽标名**（带「卡」字）—— 详情浮层里那一行小字用它。
 *
 * 为什么单独一个函数：`typeLabel` 是给 pill 用的裸词（"圈选"），
 * 单独一行小字读作"圈选卡"更自然，也不用在调用处拼字符串。
 */
export function typeBadge(origin: string | undefined | null): string {
  return t('cardkind.typeBadge.01', { p1: typeLabel(origin) });
}

/**
 * 类型 pill 的悬停说明（点开之前就能知道这张卡是怎么来的）。
 *
 * ⛔ **判据必须是 `normalizeOrigin()`，不能是 `typeLabel()`。**
 *    `typeLabel()` 返回的是**译文**（英文 "Term"、日语「用語」…）。
 *    曾经这里写的是 `switch (typeLabel(origin))` + `case "名词":` ——
 *    在中文界面下恰好对，一旦切到任何其他语种，五条 case 一条都命中不了，
 *    于是**五种卡片的悬停说明全塌成同一条**「圈选卡：你圈选屏幕后自动生成的卡」。
 *    它不报错、不崩、只是安静地说错话 —— 这类「拿译文当判据」的写法
 *    在本项目里已经踩过多次（见 `docs/design/i18n-多语种方案.md` §4）。
 */
export function typeTitle(origin: string | undefined | null): string {
  const o = normalizeOrigin(origin);
  if (o === "term") return t('cardkind.typeTitle.01');
  if (o === "bridge") return t('cardkind.typeTitle.02');
  if (o === "study") return t('cardkind.typeTitle.03');
  if (o === "subject") return t('cardkind.typeTitle.04');
  return t('cardkind.typeTitle.05');
}

/**
 * 卡片墙上的**色调 id** —— 决定整张卡的底色。
 *
 * ★ 这里按**来源**分色（不是按图谱家族），因为卡片墙上"整张卡一个色调"最容易被读懂：
 *   圈选 = 白底 + 品牌青绿元素（你自己圈的，是主角）
 *   术语 = 暖黄纸感（系统自动派生的，一眼认出"这是它自己长的"）
 *   桥接 = 淡紫（图谱上连线生成的）
 *   点读 = 淡蓝（学习区点读生成的）
 *   学科 = 青绿（应用自带）
 *   ⚠ 图谱家族色仍然保留在 `data-kind` 上 —— 紧凑列表视图的左侧色条用它，
 *     保证同一张卡在两处的身份标记不打架。
 */
export type CardTone = "capture" | "term" | "bridge" | "study" | "subject";

/** 来源 → 色调。 */
export function toneOf(origin: string | undefined | null): CardTone {
  const o = normalizeOrigin(origin);
  if (o === "term") return "term";
  if (o === "bridge") return "bridge";
  if (o === "study") return "study";
  if (o === "subject") return "subject";
  return "capture";
}
