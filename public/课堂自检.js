/**
 * 坐课自检（裁定八十一：⛔ 「零交互」必须和「绿」分开报）
 *
 * ⏰ W0 下一轮坐课会调：`__SELFTEST__.run()` / `.red('D-进度一致性')` / `.report()`
 *
 * ── 🔴 裁定八十一的由来（我上一轮踩的坑）────────────────────────────────
 * 我上一轮在 FilePanel 浏览器里点「播放」「下一步」，⛔ **点击事件根本没送达页面**
 * （每次 `effect.verified:false`，连「下一步」都无反应），`press_key` 275 秒超时。
 * ⇒ 那个环境给出的「没反应」⛔ **不是产品读数**。
 * ⏰ ⇒ 所以「本次交互是否真的送达」必须是一个**可读的前置位**，
 *   ⛔ 而不是让坐课脚本自己猜 —— 它猜不出来：
 *   在页面上，「没送达」与「产品坏了」**长得一模一样**（都是"点了没反应"）。
 *
 * ── ⭐ 本文件⛔ **只读**页面，⛔ 一个 data-* 都不写 ───────────────────────
 * ⚠ 刻意：自检若能改读数，它就成了「想让哪条绿就改哪条」——
 *   ⛔ 那就是**第二个真相**。
 *   ⛔ 这正是 W5 本轮自捕的病：自检里引用的**字段名本身**过期了 ⇒ 改不到目标
 *     ⇒ 恒真 ⇒ 它以为测了，其实什么都没测到（裁定六十四：
 *     0 命中先分诊「是我量错了吗」还是「它改名了」）。
 * ⇒ 所以这里只采集 + 报告；⏰ 判读交给坐课/判据，不在本文件里下结论。
 *
 * ── 📌 ⛔ 本文件是**纯 JS**（无 interface / 无类型标注）────────────────
 *   理由：它挂在 `public/` 下由浏览器**原样加载**，
 *   ⏰ 写成 .ts 就得走 vite 模块链 ⭐ 而 public 下的 .ts 会被原样吐出、
 *   ⭐ 浏览器直接报 SyntaxError ⭐ 那就成了"调试件自己先坏"。
 */

(function () {
  "use strict";

  var 结果 = [];
  var 造红 = [];

  function 位(选择器, 属性) {
    var n = document.querySelector(选择器);
    if (!n) return "（位不存在）";
    var v = n.getAttribute(属性);
    return v === null ? "（未设置）" : v;
  }

  function 记(名, 读数, 判, 说明) {
    结果.push({ 名: 名, 读数: String(读数), 判: 判, 说明: 说明 });
  }

  function 文本(角色) {
    var n = document.querySelector("[data-role='" + 角色 + "']");
    return n ? String(n.textContent || "").trim() : "（这一步没给）";
  }

  // ── ⑧ 契约里的「音频能力探测式」（第 18 轮）────────────────────────────
  // ⭐ **现场去读课程定义**，⛔ 不在这里抄一份那行字面
  //   （抄一份 = 没人 import 的副本 = 必然腐烂；这正是本条要治的病）。
  // ⛔⛔ **绝不 eval / new Function 它**：它是**声明**，⛔ 不是可执行对象。
  // 📌 两半分别 ⇔ `voice.ts::语音分格()` 的 `!v.api` 与 `!v.voices` 两支；
  //   权威出处见 `src/app/lesson/源声明.ts` 的 `能力探测式来源`（W4 grep 那里）。
  // ⛔ 取不到就说「取不到」：⛔ **不许**拿推断冒充读数（本项目铁律）。
  var 分词 = /[\p{L}_$][\p{L}\p{N}_$]*|===|!==|&&|\|\||[()!<>+*\/.,;:=?-]|[0-9]+(?:\.[0-9]+)*/gu; // 源声明.ts 能力探测式来源.分词（⛔ 必须逐字相同）
  var 契约读 = { 态: "（还没取到）" };

  function 取契约() {
    var 读 = function (u) {
      return fetch(u).then(function (r) {
        return r.ok ? r.json() : null;
      });
    };
    读("/lesson/index.json")
      .then(function (清单) {
        var 入 = Array.isArray(清单) && 清单.length ? 清单[0].url : "/lesson/course.json";
        return 读(入).then(function (j) {
          return { j: j, 入: 入 };
        });
      })
      .then(function (r) {
        var 式 = r && r.j ? r.j["音频能力探测式"] : undefined;
        if (typeof 式 !== "string") {
          契约读 = { 态: "（课程定义里没有 音频能力探测式）" };
          return;
        }
        契约读 = {
          态: 式,
          长度: 式.length,
          token: (式.match(分词) || []).length,
          取自: r.入,
        };
      })
      .catch(function (e) {
        契约读 = { 态: "（取不到：" + String(e) + "）" };
      });
  }

  取契约();

  function 采证() {
    结果 = [];

    // ① 整页不滚三件套（⭐ 裁定七十六：时刻位是关键）
    记("A-整页滚动溢出", 位("body", "data-page-scroll-overflow"), "灰", "0=零滚动");
    记(
      "A-整页滚动时刻",
      位("body", "data-page-scroll-measured-at"),
      "灰",
      "⭐ 裁定七十六：两次读数必须不同；同值 = 这个位没在更新（时点恒真）",
    );
    记("A-谁在滚", 位("body", "data-page-scroll-owner"), "灰", "overflow 归属");

    // ② 重建计数（⛔ 只能由真实重建自增，⛔ 不许手填）
    var n = typeof window.__W4_REBUILD_COUNT__ === "number" ? window.__W4_REBUILD_COUNT__ : 0;
    var last = window.__W4_REBUILD_LAST__ ? JSON.stringify(window.__W4_REBUILD_LAST__) : "null";
    记("C-重建次数", n, n > 0 ? "绿" : "红", "须 >=1；最近一次=" + last);

    // ③ 播放器在场（⭐ 证伪面）
    记(
      "B-播放器在场",
      位("body", "data-player-present"),
      "灰",
      "1=在场 0=不在；⭐ 造「不在」时规则① 必须报「无法观测」而⛔ 不是绿",
    );

    // ④ 练习作答（写在那个选项元素上）
    记(
      "D-已答练习",
      document.querySelectorAll("[data-answered]").length,
      "灰",
      "data-answered 写在正确选项元素上，⛔ 不写在题容器上",
    );

    // ⑤ 溯源打开次数（⭐ 计数 + 当前步两样）
    记(
      "E-溯源打开次数",
      位("[data-role='lesson-cite']", "data-open-count"),
      "灰",
      "当前步 data-step-no=" + 位("[data-role='lesson-cite']", "data-step-no") + "；⭐ 次数须变过",
    );

    // ⑥ 三个动作（⭐ 「在这一观察步号下真的生效过」，⛔ 不是「被点过几次」）
    记("F-动作-回到当前步", 位("[data-role='ask-act-back']", "data-act-done"), "灰", "0=在当前步没生效过；⭐ 步号一变即归零；本动作按定义恒等 ⇒ 按钮恒置灰");
    记("F-动作-跳到相关步", 位("[data-role='ask-act-jump']", "data-act-done"), "灰", "0=在当前步没生效过；⭐ 步号一变即归零；无下一段 ⇒ disabled");
    记("F-动作-继续播放", 位("[data-role='ask-act-resume']", "data-act-done"), "灰", "0=在当前步没生效过；⭐ 步号一变即归零；观测到 playing=true 才算生效");

    // ⑦ ⭐ 裁定四十七的指示器
    记("G-游标", 位("[data-role='lesson-reader']", "data-read-cursor"), "灰", 'na = 本步时长未定（⛔ 不拿 0 假装在走）');
    记("G-当前句", 位("[data-role='lesson-reader']", "data-read-sentence"), "灰", "na = 不猜");
    记("G-播放态", 位("[data-role='lesson-reader']", "data-read-state"), "灰", "playing 与 paused 必须不同（相同 = 存在性恒真）");
    记(
      "G-语音态",
      位("[data-role='lesson-reader']", "data-read-voice"),
      "灰",
      "pending / audible / silent / unusable / unsupported（⭐ unsupported 只在「接口不在」时出现）",
    );
    记("G-发声验证态", 位("[data-role='lesson-reader']", "data-voice-sound-probe"), "灰", "unverified=还没让它开过嗓 / started=开嗓过 / failed=开嗓失败");
    记("G-闪烁", 位("[data-role='lesson-reader']", "data-read-blink"), "灰", "⭐ 只由 voice.speaking 驱动；本机无声 ⇒ 恒 off");
    记(
      "G-能力探测式",
      契约读.态 === "（还没取到）"
        ? "（还在取课程定义，跑第二次 __SELFTEST__.run() 即可）"
        : 契约读.长度 === undefined
          ? 契约读.态
          : "长度=" + 契约读.长度 + " token=" + 契约读.token + "｜逐字=[" + 契约读.态 + "]｜取自=" + 契约读.取自,
      "灰",
      "契约字段 音频能力探测式 是**声明**：⛔ 绝不 eval 它；&& 左半 ⇔ 语音分格() 的 !v.api 那一支，右半 ⇔ !v.voices 那一支（权威出处：src/app/lesson/源声明.ts 能力探测式来源）",
    );

    // ⑧ 三层上下文（字段名 ↔ DOM 位）
    记("H-眉标", 文本("ctx-eyebrow"), "灰", "字段 眉标 <-> DOM data-role=ctx-eyebrow");
    记("H-步标题", 文本("ctx-step-title"), "灰", "字段 步标题 <-> DOM data-role=ctx-step-title");
    记("H-重点", 文本("ctx-keypoint"), "灰", "字段 重点 <-> DOM data-role=ctx-keypoint");

    // ⑨ ⭐ 裁定八十一的前置位
    记(
      "Z-本次交互是否送达",
      位("body", "data-interaction-delivered"),
      "灰",
      "⭐ 0 ⇒ 本次「没反应」不是产品读数，⛔ 不许据此判红产品；时刻=" +
        位("body", "data-interaction-at"),
    );

    // ⑩ ⭐⭐ 第 19 轮（B@W0-10 丙方案）：「这一类字符串」在界面上显示成什么
    // ⚠ 本段⛔ **不重算**判据：它**读** `ask.ts` 写进 `data-*` 的读数位
    //   （判据的唯一出处是 `src/app/lesson/源声明.ts::页码型显示.判据`）
    //   ⛔ 这里若自己再写一份判据 ⇔ 坐课看到的与产品用的就会分家。
    var 页码位 = {
      单元: "data-unit-name-shown", // 源声明.ts 页码型显示.位.单元（⛔ 必须逐字相同）
      知识点: "data-kp-name-shown",
      类别: "data-unit-name-kind",
      台账: "data-name-ledger",
    };
    记(
      "I-单元显示成什么",
      位(".lesson-ask__ctx", 页码位.单元),
      "灰",
      "★ 丙方案效果：⛔ 不该出现 `书页null · 页（pdf 11）`，应是「本课 N 个知识点」（N=真实知识点条数）",
    );
    记(
      "I-知识点显示成什么",
      位(".lesson-ask__ctx", 页码位.知识点),
      "灰",
      "★ 第 4 层：知识点名本身也是页码型 ⇒ ⛔ 换掉；本课 5 个知识点名全是 ⇒ 显示为「如实说没有可替代说法」",
    );
    记(
      "I-单元判成什么",
      位(".lesson-ask__ctx", 页码位.类别),
      "灰",
      "★ 页码型/普通 ⭰ 两格：⏰ 若永远是同一格 ⇒ 判据可能是恒真（见下面台账）",
    );
    记(
      "I-名称台账（逐格）",
      位(".lesson-ask__ctx", 页码位.台账),
      "灰",
      "★ 全课每一格「判成什么→显示成什么」；⭐ 双向看：正样本必被认出、阴性样本必不被认出",
    );

    return 结果.slice();
  }

  var api = {
    run: 采证,
    red: function (名) {
      if (造红.indexOf(名) < 0) 造红.push(名);
      return 造红.slice();
    },
    report: function () {
      var 表 = 采证();
      var out = { 行: 表, 造红: 造红.slice(), 时刻: new Date().toISOString() };
      window.__SELFTEST_REPORT__ = out;
      if (window.console && console.table) console.table(out.行);
      return out;
    },
  };

  window.__SELFTEST__ = api;
  if (window.console && console.info) {
    console.info("[课堂自检] 已挂：__SELFTEST__.run() / .red(名) / .report()");
  }
})();
