/* 语言学习卡的数据契约 + 渲染。
 *
 * ── 为什么单独一个模块 ─────────────────────────────────────────────
 * 三档卡片（词条 / 句子 / 长文）共用同一套「气泡 → 分区 → 动作条」骨架，
 * 只有中间那一段不同。如果按三份 HTML 各写一遍，改一次气泡内边距要改三处 ——
 * 这正是上一版 1500 行单文件的问题。这里把骨架抽成 `card()`，
 * 三个 `body*()` 只负责产出中间那段，骨架只有一份。
 *
 * ── 渲染方式 ──────────────────────────────────────────────────────
 * 全部用 DOM API 构造，不用 innerHTML 拼字符串：
 *   · 例句里的关键词高亮、长文里的生词下划线都需要「按词切分文本」，
 *     拼字符串就得自己转义，漏一处就是 XSS（真实实现里这些文本来自模型输出）；
 *   · DOM 构造让「切分」这件事变成一个纯函数（`segment`），可以单独测。
 */

/* ── 极小的 DOM 构造器 ─────────────────────────────────────────────
 * 只支持这个文件用得到的几种写法。刻意不支持 `html:` —— 一旦开口子，
 * 后面就会有人往里塞字符串，转义问题就又回来了。 */
export function h(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k === "class") node.className = v;
    else if (k === "text") node.textContent = v;
    else if (k.startsWith("on")) node.addEventListener(k.slice(2).toLowerCase(), v);
    else node.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat(Infinity)) {
    if (c == null || c === false) continue;
    node.append(c.nodeType ? c : document.createTextNode(String(c)));
  }
  return node;
}

/* ── 按词切分文本 ──────────────────────────────────────────────────
 * 把 `text` 里出现的每个 `words` 项包进 `wrap()`，其余原样保留。
 * 用于两处：例句里高亮被查的词、长文原文里给生词加虚线下划线。
 *
 * 为什么要处理重叠：`inevitable` 和 `inevitably` 会互相命中同一段文本，
 * 朴素实现会把同一个位置包两层、或者把已包过的文本再切碎。
 * 这里按起点排序后跳过任何与前一段重叠的命中，保证输出是「一串不重叠的片段」。 */
export function segment(text, words, wrap) {
  const lower = text.toLowerCase();
  const hits = [];
  for (const w of words) {
    if (!w) continue;
    const needle = w.toLowerCase();
    let from = 0;
    for (;;) {
      const at = lower.indexOf(needle, from);
      if (at < 0) break;
      hits.push([at, at + needle.length]);
      from = at + needle.length;
    }
  }
  hits.sort((a, b) => a[0] - b[0] || b[1] - a[1]);

  const out = [];
  let cursor = 0;
  for (const [start, end] of hits) {
    if (start < cursor) continue;
    if (start > cursor) out.push(text.slice(cursor, start));
    out.push(wrap(text.slice(start, end)));
    cursor = end;
  }
  if (cursor < text.length) out.push(text.slice(cursor));
  return out;
}

/* ── 图标 ──────────────────────────────────────────────────────────
 * 路径与 `panel.html` 里的图标同一套画法（24 视框 / 描边 1.8 / 圆头圆角），
 * 保证语言卡上的喇叭和面板上的按钮看起来是一家人。 */
const SVG_NS = "http://www.w3.org/2000/svg";

function icon(paths) {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const d of paths) {
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", d);
    svg.append(p);
  }
  return svg;
}

/* 喇叭：一个锥体 + 两道声波。比「扬声器方块」更接近"朗读"而不是"音量"。 */
const ICON_SPEAKER = [
  "M11 5 6.5 9H3v6h3.5L11 19V5z",
  "M15.5 8.5a5 5 0 0 1 0 7",
  "M18.5 5.5a9 9 0 0 1 0 13",
];

/* ── 音标行 ────────────────────────────────────────────────────────
 * `phonetic` 为 null 时**整行不渲染**。
 * 这是刻意的：音标是会被照着念的东西，宁可空着也不能给一个假的，
 * 也不能写「暂无音标」——那会让用户以为这个词本身没有音标。 */
function phoneticRow(p) {
  const uk = p?.uk || null;
  const us = p?.us || null;
  if (!uk && !us) return null;

  const parts = [];
  const push = (tag, value, extra) => {
    parts.push(h("span", { class: "lang-ipa__tag", text: tag }));
    parts.push(h("span", { class: "lang-ipa__v", text: value }));
    parts.push(
      h(
        "button",
        {
          class: "lang-spk",
          type: "button",
          title: `朗读（${tag === "英" ? "英式" : "美式"}）`,
          onclick: () => speak(value, tag === "英" ? "en-GB" : "en-US"),
        },
        icon(ICON_SPEAKER),
      ),
    );
    if (extra) parts.push(extra);
  };

  /* 英美音标相同时只显示一次：`/ɪnˈevɪtəbl/` 两边一样时并排两遍是纯噪音。
     判断用原串比较而不是「去重后剩一个」——`/təˈmɑːtəʊ/` 与 `/təˈmeɪtoʊ/`
     这类真差异必须两个都留着。 */
  if (uk && us && uk === us) {
    parts.length = 0;
    parts.push(h("span", { class: "lang-ipa__tag", text: "英/美" }));
    parts.push(h("span", { class: "lang-ipa__v", text: uk }));
    parts.push(
      h(
        "button",
        { class: "lang-spk", type: "button", title: "朗读", onclick: () => speak(uk, "en-US") },
        icon(ICON_SPEAKER),
      ),
    );
  } else {
    if (uk) push("英", uk);
    if (us) push("美", us);
  }

  /* 慢速朗读单独一个按钮：学习者需要「听清每个音」的模式，
     但它不该和两个正常语速的喇叭混在同一个形状里 —— 所以它带文字「0.6×」。 */
  parts.push(
    h(
      "button",
      {
        class: "lang-spk lang-spk--slow",
        type: "button",
        title: "慢速朗读",
        onclick: () => speak(uk || us, "en-US", 0.6),
      },
      "0.6×",
    ),
  );

  return h("div", { class: "lang-ipa" }, parts);
}

/* ── 朗读 ──────────────────────────────────────────────────────────
 * 用 WebView2 的 `speechSynthesis`，不走网络、不花钱。
 *
 * ⚠ 两个真实坑，这里先按正确方式写，真实实现照抄即可：
 *   1. `getVoices()` 首次调用常常返回空数组（引擎还没加载完），
 *      必须挂 `onvoiceschanged` 再取，否则第一次点喇叭没声音、第二次才有。
 *   2. 系统没有英语音色时 `speak()` 会静默什么都不做。这里检测不到音色就
 *      在控制台留一行，真实实现应改成气泡内提示 + 一键跳系统设置。 */
function speak(text, lang, rate = 1) {
  if (!("speechSynthesis" in window)) return;
  const synth = window.speechSynthesis;
  /* 每次朗读前先取消：连点两次喇叭时，不取消会两个音叠着念。 */
  synth.cancel();
  const u = new SpeechSynthesisUtterance(text);
  u.lang = lang;
  u.rate = rate;
  const voices = synth.getVoices();
  const exact = voices.find((v) => v.lang === lang);
  if (exact) u.voice = exact;
  else if (!voices.length) {
    console.warn("[lang-demo] 音色列表为空（引擎未就绪），真实实现需等 voiceschanged");
  }
  synth.speak(u);
}

/* ── 词条卡 ──────────────────────────────────────────────────────── */
function bodyWord(c) {
  const out = [];

  /* 警示条排最前：OCR 低质时，用户必须先知道「这段是识别出来的」，
     再去看释义。放到卡片底部等于让他先信了再被告知。 */
  if (c.warn) {
    out.push(
      h(
        "div",
        { class: "lang-warn", style: "margin-bottom:8px" },
        h("span", { text: "⚠" }),
        h("span", { text: c.warn }),
      ),
    );
  }

  out.push(
    h(
      "div",
      { class: "lang-hd" },
      h("span", { class: "lang-word", text: c.headword }),
    ),
  );

  const ipa = phoneticRow(c.phonetic);
  if (ipa) out.push(ipa);

  const meta = [];
  if (c.level) meta.push(h("span", { class: "lang-tag lang-tag--accent", text: c.level }));
  if (meta.length) out.push(h("div", { class: "lang-meta" }, meta));

  if (c.senses?.length) {
    out.push(
      h(
        "div",
        { class: "lang-senses" },
        c.senses.map((s) =>
          h(
            "div",
            { class: "lang-sense" },
            h("span", { class: "lang-sense__pos", text: s.pos }),
            h(
              "span",
              { class: "lang-sense__def" },
              s.def,
              s.note ? h("span", { class: "lang-sense__note", text: s.note }) : null,
            ),
          ),
        ),
      ),
    );
  }

  out.push(h("div", { class: "lang-sec", text: "助记" }));
  if (c.mnemonic || c.mnemonicHook) {
    /* 助记的「拆解路径」用等宽字排：它是零件清单，不是句子。
       若模型没给 `split`，就整段当普通文字排，不硬拆。 */
    const mn = h("div", { class: "lang-mn" });
    if (c.mnemonicSplit) {
      mn.append(h("span", { class: "lang-mn__split", text: c.mnemonicSplit }));
      mn.append(h("span", { class: "lang-mn__arrow", text: "→" }));
    }
    if (c.mnemonic) mn.append(c.mnemonic);
    out.push(mn);

    /* 谐音钩子单独一块，**不并进上面那段**。
     * 词源陈述语言事实、谐音只是记忆钩子，两者真伪要求不同；
     * 混排在一句话里，用户会误以为谐音也是词源的一部分
     * （"ambulance 谐音'俺不能死'，源自拉丁语 ambulare" 就是这种坏例子）。
     * 视觉上分开，语义上才分得清。 */
    if (c.mnemonicHook) {
      out.push(h("div", { class: "lang-mn lang-mn--hook" }, h("span", { class: "lang-mn__tag", text: "谐音" }), c.mnemonicHook));
    }
  } else {
    out.push(
      h("div", {
        class: "lang-mn lang-mn--absent",
        text: "这个词没有可靠的词源可拆，不给编造的助记。",
      }),
    );
  }

  if (c.forms?.length) {
    out.push(h("div", { class: "lang-sec", text: "变形" }));
    out.push(
      h(
        "div",
        { class: "lang-forms" },
        c.forms.map((f) =>
          h(
            "div",
            { class: "lang-form" },
            h("span", { class: "lang-form__k", text: f.label }),
            h("span", { class: "lang-form__v", text: f.value }),
          ),
        ),
      ),
    );
  }

  if (c.examples?.length) {
    out.push(h("div", { class: "lang-sec", text: "例句" }));
    out.push(
      h(
        "div",
        { class: "lang-ex" },
        c.examples.map((ex, i) =>
          h(
            "div",
            { class: "lang-ex__item" },
            h("span", { class: "lang-ex__n", text: String(i + 1) }),
            h(
              "div",
              {},
              h(
                "div",
                { class: "lang-ex__en" },
                segment(ex.en, [c.headword], (t) => h("b", {}, t)),
              ),
              h("div", { class: "lang-ex__zh", text: ex.zh }),
              ex.tag ? h("span", { class: "lang-ex__tag", text: ex.tag }) : null,
            ),
          ),
        ),
      ),
    );
  }

  if (c.collocations?.length) {
    out.push(h("div", { class: "lang-sec", text: "搭配" }));
    out.push(
      h(
        "div",
        { class: "lang-chips" },
        c.collocations.map((x) => h("span", { class: "lang-chip", text: x })),
      ),
    );
  }

  if (c.confusables?.length) {
    /* 易混词用琥珀色：它是「会记错」的提示，语义上接近警告。
       每条都必须带「差在哪」的解释 —— 只有词名是零信息。 */
    out.push(h("div", { class: "lang-sec", text: "易混" }));
    out.push(
      h(
        "div",
        { class: "lang-chips" },
        c.confusables.map((x) => h("span", { class: "lang-chip lang-chip--confuse", text: x })),
      ),
    );
  }

  return out;
}

/* ── 句子卡 ──────────────────────────────────────────────────────── */
function bodySentence(c) {
  const out = [];

  out.push(
    h(
      "div",
      { class: "lang-meta", style: "margin-top:0" },
      h("span", { class: "lang-tag lang-tag--info", text: "句子" }),
    ),
  );

  /* 原句放最前面并带左侧竖线：用户是「圈选了这句」才看到这张卡的，
     先给他确认「你圈的是这句」，再给译文。 */
  out.push(
    h(
      "div",
      {
        class: "lang-src",
        style:
          "margin-top:8px;padding-left:10px;border-left:2px solid var(--color-accent-border);color:var(--color-text-muted)",
      },
      segment(c.src, c.mark || [], (t) => h("b", { style: "color:var(--color-accent-ink)" }, t)),
    ),
  );

  out.push(h("div", { class: "lang-sec", text: "译文" }));
  out.push(
    h(
      "div",
      { class: "lang-tr" },
      h(
        "div",
        { class: "lang-tr__row" },
        h("span", { class: "lang-tr__lab", text: "直译" }),
        h("span", { class: "lang-tr__val lang-tr__val--lit", text: c.literal }),
      ),
      h(
        "div",
        { class: "lang-tr__row" },
        h("span", { class: "lang-tr__lab", text: "意译" }),
        h("span", { class: "lang-tr__val lang-tr__val--idi", text: c.idiomatic }),
      ),
    ),
  );

  /* 语域块：标签 + 依据 + 另一种说法，三件缺一不可。
     「这是书面用语」本身零信息 —— 用户真正不知道的是「凭什么」。
     场景只在这里出现一次（头部不再重复），因为场景与语域是同一件事的两面：
     判成「口头用语」的依据往往就是「它出现在会议口语里」。 */
  const reg = c.register;
  if (reg) {
    out.push(
      h(
        "div",
        { class: "lang-reg" },
        h(
          "div",
          { class: "lang-reg__top" },
          h("span", { class: `lang-reg__badge lang-reg__badge--${reg.label}`, text: labelZh(reg.label) }),
          c.scene ? h("span", { class: "lang-tag", text: c.scene }) : null,
        ),
        h(
          "div",
          { class: "lang-reg__line" },
          h("span", { class: "lang-reg__k", text: "依据　" }),
          segment(reg.evidence, reg.quote || [], (t) => h("span", { class: "lang-reg__q" }, t)),
        ),
        reg.variant
          ? h(
              "div",
              { class: "lang-reg__line" },
              h("span", { class: "lang-reg__k", text: "口语说法　" }),
              reg.variant,
            )
          : null,
      ),
    );
  }

  if (c.pattern) {
    out.push(h("div", { class: "lang-sec", text: "句式" }));
    out.push(h("div", { class: "lang-chips" }, h("span", { class: "lang-chip", text: c.pattern })));
  }

  if (c.note) {
    out.push(
      h(
        "div",
        {
          class: "lang-warn",
          style: "margin-top:10px;margin-bottom:0",
        },
        h("span", { text: "⚠" }),
        h("span", { text: c.note }),
      ),
    );
  }

  return out;
}

/* 语域标签的中文名。闭集六值，与提示词模板的 `register.label` 一一对应。 */
function labelZh(label) {
  return (
    {
      formal: "书面用语",
      neutral: "中性",
      colloquial: "口头用语",
      slang: "俚语",
      archaic: "古旧说法",
      technical: "专业术语",
    }[label] || label
  );
}

/* ── 长文对照卡 ──────────────────────────────────────────────────── */
function bodyPassage(c) {
  const out = [];

  out.push(
    h(
      "div",
      { class: "lang-meta", style: "margin-top:0" },
      h("span", { class: "lang-tag lang-tag--info", text: "长文对照" }),
      h("span", { class: "lang-tag", text: `${c.pairs.length} 句` }),
      c.level ? h("span", { class: "lang-tag lang-tag--accent", text: c.level }) : null,
    ),
  );

  if (c.warn) {
    out.push(
      h(
        "div",
        { class: "lang-warn", style: "margin-top:8px" },
        h("span", { text: "⚠" }),
        h("span", { text: c.warn }),
      ),
    );
  }

  const terms = (c.glossary || []).map((g) => g.term);
  out.push(
    h(
      "div",
      { class: "lang-bi", style: "margin-top:8px" },
      c.pairs.map((p, i) =>
        h(
          "div",
          { class: p.dst == null ? "lang-bi__row lang-bi__row--failed" : "lang-bi__row" },
          h("span", { class: "lang-bi__n", text: String(i + 1) }),
          h(
            "div",
            {},
            h(
              "div",
              { class: "lang-bi__src" },
              segment(p.src, terms, (t) =>
                h("span", { class: "lang-bi__term", title: "点开看释义" }, t),
              ),
            ),
            /* 漏译的句子**必须显形**：静默留空的话用户永远不知道少了一句，
               而且后面所有编号的对应关系都会被他自己的猜测补错。 */
            p.dst == null
              ? h(
                  "div",
                  { class: "lang-bi__dst" },
                  "这一句没翻出来",
                  h(
                    "button",
                    {
                      class: "lang-bi__retry",
                      type: "button",
                      onclick: () => console.info("[lang-demo] 重试第", i + 1, "句"),
                    },
                    "重试本句",
                  ),
                )
              : h("div", { class: "lang-bi__dst", text: p.dst }),
          ),
        ),
      ),
    ),
  );

  if (c.glossary?.length) {
    out.push(h("div", { class: "lang-sec", text: "生词" }));
    out.push(
      h(
        "div",
        { class: "lang-gloss" },
        c.glossary.map((g) =>
          h(
            "span",
            { class: "lang-gloss__item", title: "存为词条" },
            g.term,
            h("span", { class: "lang-gloss__zh", text: g.zh }),
          ),
        ),
      ),
    );
  }

  return out;
}

/* ── 骨架 ──────────────────────────────────────────────────────────
 * 三种卡片共用：气泡 → 头部徽章 → 中间段（由上面的 body* 产出）→ 动作条。
 * 动作条直接用 `panel.html` 的 `.kbar` / `.kbtn`，不重定义 ——
 * 这样按钮的 hover、focus-visible、字号全部和面板里其余按钮一致。 */
const ACTIONS = {
  word: [
    { label: "存为语言卡", primary: true },
    { label: "加入复习" },
    { label: "重查" },
  ],
  sentence: [
    { label: "存为语言卡", primary: true },
    { label: "拆成词条" },
    { label: "重查" },
  ],
  passage: [
    { label: "全部存为语言卡", primary: true },
    { label: "只存生词" },
    { label: "导出对照" },
  ],
};

function actionBar(kind, onAction) {
  return h(
    "div",
    { class: "kbar" },
    (ACTIONS[kind] || []).map((a) =>
      h(
        "button",
        {
          class: a.primary ? "kbtn on" : "kbtn",
          type: "button",
          onclick: () => onAction?.(a.label),
        },
        a.label,
      ),
    ),
  );
}

/**
 * 把一张语言卡渲染成 `#msgs` 里的一条 `.msg.assistant` 气泡。
 * 返回值就是要 append 到 `#msgs` 的节点。
 */
export function card(c, { onAction } = {}) {
  const kind = c.kind || "word";
  const body =
    kind === "passage" ? bodyPassage(c) : kind === "sentence" ? bodySentence(c) : bodyWord(c);

  const bubble = h(
    "div",
    { class: "msg assistant lang-msg" },
    h("div", { class: "lang" }, body),
    actionBar(kind, onAction),
  );

  return h("div", { class: "message-row assistant" }, bubble);
}

/* ── 加载态 ────────────────────────────────────────────────────────
 * 骨架条 + 一行「查词典中」。骨架的宽度是固定的三种，不随机 ——
 * 随机宽度每次渲染都不一样，看起来像画面在抖。 */
export function loading(label = "查词典中") {
  return h(
    "div",
    { class: "message-row assistant" },
    h(
      "div",
      { class: "msg assistant lang-msg" },
      h(
        "div",
        { class: "lang" },
        h(
          "div",
          { class: "lang-skel" },
          h("div", { class: "lang-skel__bar lang-skel__bar--w40" }),
          h("div", { class: "lang-skel__bar lang-skel__bar--w85" }),
          h("div", { class: "lang-skel__bar lang-skel__bar--w60" }),
        ),
        h(
          "div",
          {
            class: "lang-sec",
            style: "margin-bottom:0;font-weight:400;letter-spacing:0",
            text: label,
          },
        ),
      ),
    ),
  );
}

/* ── 用户圈选条 ────────────────────────────────────────────────────
 * 语言模式下第一条不是用户气泡，而是「你圈了什么」的标注条。
 * 结构照抄 `panel.html` 的 `.msg.selection`（左侧竖线 + 灰小字），
 * 只把标签文案换成语言模式的。 */
export function selection(text, source) {
  return h(
    "div",
    { class: "message-row assistant" },
    h(
      "div",
      { class: "msg selection" },
      h("div", { class: "sel-tag", text: source ? `圈选 · ${source}` : "圈选" }),
      h("div", { class: "sel-body", text }),
    ),
  );
}
