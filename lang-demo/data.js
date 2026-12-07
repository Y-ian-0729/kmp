/* 三档卡片的样例数据。
 *
 * 全部按 `docs/design/语言学习模式-提示词模板.md` 的 JSON 契约写，
 * 字段名与真实实现一致 —— 这样这份 demo 同时是「契约的可执行示例」，
 * 真实实现接上模型后，把 JSON 换成模型输出即可，渲染层不用改。
 */

/* ── 词条：inevitable ──────────────────────────────────────────────
 * 选这个词是因为它把词条卡的每个字段都用上了：
 * 英美音标相同（走合并显示）、两个词性、可拆的词根、四个变形、三条不同 tag 的例句。 */
export const WORD = {
  kind: "word",
  headword: "inevitable",
  phonetic: { uk: "/ɪnˈevɪtəbl/", us: "/ɪnˈevɪtəbl/" },
  senses: [
    { pos: "adj.", def: "不可避免的；必然发生的（多指不好的事）", note: null },
    { pos: "n.", def: "必然发生的事", note: "the inevitable，常作单数" },
  ],
  mnemonic: "不可避开的 ⇒ 必然发生的。与 evitable（可避免的）是一对，后者已几乎不用。",
  mnemonicSplit: "in-（不）+ evit（避开）+ -able（可…的）",
  forms: [
    { label: "副词", value: "inevitably" },
    { label: "名词", value: "inevitability" },
    { label: "反义", value: "avoidable" },
  ],
  examples: [
    { en: "Delay was inevitable once the funding fell through.", zh: "资金一落空，延期就成了必然。", tag: "从句" },
    { en: "He accepted the inevitable with surprising calm.", zh: "他出人意料地平静接受了这个不可避免的结局。", tag: "搭配" },
    { en: "It is inevitable that some data will be lost.", zh: "有些数据注定会丢失。", tag: "从句" },
  ],
  collocations: ["inevitable consequence", "almost inevitable", "accept the inevitable"],
  confusables: ["unavoidable — 几乎同义，更口语", "ineluctable — 书面/文雅，带宿命感"],
  level: "CEFR B2",
  source: "uia:selection",
};

/* ── 词条：ambulance（谐音助记）───────────────────────────────────
 * 用户已拍板「谐音允许」（2026-12-07），所以必须有一张卡把它演出来 ——
 * 否则评审只能凭文字想象，看不到「真实词源 + 谐音钩子」并存时长什么样。
 *
 * 关键点：两类助记要**视觉上分开**。混成一句话，用户分不清哪半是真的
 * （`ambulance 谐音'俺不能死'，源自拉丁语 ambulare` 就是典型的坏例子）。 */
export const WORD_HOMOPHONE = {
  kind: "word",
  headword: "ambulance",
  phonetic: { uk: "/ˈæmbjələns/", us: "/ˈæmbjələns/" },
  senses: [{ pos: "n.", def: "救护车", note: null }],
  mnemonic: "能走的医院 ⇒ 救护车。与 amble（漫步）、ambulant（可走动的）同源。",
  mnemonicSplit: "ambul（行走）+ -ance（名词后缀）",
  mnemonicHook: "谐音「俺不能死」（am-bu-lance → 俺-不-能-死）⇒ 救护车",
  forms: [{ label: "形容词", value: "ambulatory" }],
  examples: [
    {
      en: "An ambulance was called but the road was blocked.",
      zh: "叫了救护车，但路被堵住了。",
      tag: "被动",
    },
    {
      en: "The ambulance crew arrived within four minutes.",
      zh: "急救人员四分钟内就到了。",
      tag: "搭配",
    },
    {
      en: "He was still conscious when the ambulance came.",
      zh: "救护车到的时候他还有意识。",
      tag: "时态",
    },
  ],
  collocations: ["call an ambulance", "ambulance crew", "ambulance service"],
  confusables: [],
  level: "CEFR A2",
  source: "uia:selection",
};

/* ── 句子：register 演示 ───────────────────────────────────────────
 * 选一句「看着像书面语但其实不是」的：`Let's circle back` 是**口语**。
 * 这类判断才是用户真正需要模型帮忙的地方 —— 直译成「让我们绕回来」
 * 完全看不出它是职场口语。 */
export const SENTENCE = {
  kind: "sentence",
  src: "We should circle back on this once the numbers are in.",
  mark: ["circle back"],
  literal: "我们应当在这个上面绕回来，一旦数字进来了。",
  idiomatic: "等数据出来以后，我们再回头谈这件事。",
  register: {
    label: "colloquial",
    evidence: "「circle back」是职场口语固定说法，正式文书写 revisit 或 return to。",
    quote: ["circle back"],
    variant: "Let's revisit this once we have the figures.",
  },
  scene: "职场口头沟通 / 会议",
  pattern: "circle back on + 话题 = 稍后再谈（口语）",
  note: "别用在正式邮件里，显得刻意套话。",
};

/* ── 长文：五句，第 5 句故意漏译 ───────────────────────────────────
 * 漏译不是「演示失败」，而是**必须被看见的失败**：
 * 真实链路里模型少回一行是常见故障，静默跳过会让编号全错。 */
export const PASSAGE = {
  kind: "passage",
  level: "CEFR B2",
  pairs: [
    {
      src: "The committee convened at short notice to review the outstanding items.",
      dst: "委员会临时召开会议，审议尚未处理的事项。",
    },
    {
      src: "Several members argued that the slippage was inevitable given the budget cuts.",
      dst: "几位成员认为，考虑到预算削减，这种延误是不可避免的。",
    },
    {
      src: "Others were less sanguine, noting that escalation had already begun.",
      dst: "另一些人则没那么乐观，指出事态已经开始升级。",
    },
    {
      src: "It was agreed that proceedings would adjourn until the following week.",
      dst: "会议一致同意休会至下周。",
    },
    { src: "No firm timeline was committed to.", dst: null },
  ],
  glossary: [
    { term: "convene", zh: "召集" },
    { term: "outstanding", zh: "未处理的" },
    { term: "slippage", zh: "延误" },
    { term: "sanguine", zh: "乐观的" },
    { term: "escalation", zh: "升级" },
    { term: "adjourn", zh: "休会" },
  ],
};

/* ── 边界态 ────────────────────────────────────────────────────────
 * 这三张不是「设计稿的补充说明」，而是**必须实现的分支**：
 * 每一个都对应真实链路里会发生的情况。 */
export const EDGE = {
  /* 音标缺失：phonetic 为 null ⇒ 整行不渲染。 */
  noPhonetic: {
    kind: "word",
    headword: "serendipity",
    phonetic: null,
    senses: [{ pos: "n.", def: "意外发现珍奇事物的运气", note: null }],
    mnemonic: null,
    mnemonicSplit: null,
    forms: [{ label: "形容词", value: "serendipitous" }],
    examples: [
      {
        en: "Meeting her was pure serendipity.",
        zh: "遇见她纯属机缘巧合。",
        tag: "搭配",
      },
    ],
    collocations: ["pure serendipity"],
    confusables: [],
    level: "CEFR C1",
    source: "uia:selection",
  },

  /* OCR 低质：照常翻，但顶部常驻警示，且音标不显示
     —— 识别都不可靠时，音标更不可靠。 */
  lowOcr: {
    kind: "word",
    headword: "quality",
    phonetic: null,
    senses: [{ pos: "n.", def: "质量；品质", note: null }],
    mnemonic: null,
    mnemonicSplit: null,
    forms: [],
    examples: [],
    collocations: [],
    confusables: [],
    level: null,
    source: "ocr:low",
    warn: "这段是识别出来的，个别字可能有误，音标不显示。",
  },
};

export const SEARCHES = {
  word: "inevitable",
  homophone: "ambulance",
  sentence: "We should circle back on this once the numbers are in.",
  passage:
    "The committee convened at short notice to review the outstanding items. Several members argued that the slippage was inevitable given the budget cuts. Others were less sanguine, noting that escalation had already begun. It was agreed that proceedings would adjourn until the following week. No firm timeline was committed to.",
  noPhonetic: "serendipity",
  lowOcr: "The quaiity of the evldence was called into question.",
};
