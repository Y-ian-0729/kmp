// KMP 学习区 · 解释卡片（批5：公式渲染 + 「转为 LaTeX」入口；批8：三段式 + 追问 + 加入复习）
//
// ── 批5 → 批8 的演进 ────────────────────────────────────────────────
//   批5：正文走**全项目唯一的 markdown 入口**（`app/markdown.ts`）⇒ 模型按
//        `ANSWER_STYLE_SPEC` 第 12 条输出的 `$...$` / `$$...$$` 被 KaTeX 排成数学，
//        而不是显示成一行代码；**图片公式**单元给一个「转为 LaTeX」按钮。
//   批8：卡片变成**三段式** —— 首屏 `short`（一句话）→ 展开 `detail`（连续正文）
//        → `citations`（溯源行）；并加「加入复习」与追问入口。
//
// ── 为什么分层必须在**后端**切好、前端只负责显示 ─────────────────────
// `short` / `bodyMd` / `citations` 三个字段由 Rust 侧**一次**切出
// （`study/explain.rs::split_citations` + `first_sentence`）。前端若自己再切一遍，
// 迟早出现"卡片列表写 A、阅读页写 B"的静默分叉 —— 而分叉的症状是
// "展开区里全是分点"（`bullet_rate` 判据不达标）却看不出是谁改坏的。
// 所以本组件**不切正文**：`bodyMd` 原样渲染，`citations` 原样列。
//
// ── 为什么 detail 用 `hidden` 而不是"展开时才渲染" ────────────────────
// 批5 的 `card_math_rendered` 数的是**已渲染进 DOM** 的 `.katex`（须 ≥ 2）。
// 若改成懒渲染，那条判据会在"还没展开"时恒为 0 —— 判据本身没错，是实现的
// 渲染时机把它逼红了。用 `hidden` 保持 DOM 常驻（KaTeX 照常排版）、只是不可见，
// 两条要求同时成立。
//
// ── 为什么按钮必须"仅图片公式显示" ──────────────────────────────────
// 文字单元里的公式本来就是 LaTeX（由模型按规范包裹），再给一个"转为 LaTeX"
// 按钮等于让用户按一个什么都不做的键 —— 而"界面上写了、后端不存在"是本项目
// 反复踩过的死局（§N.17.3）。按钮只在**真的需要一次模型调用**的单元上出现。
//
// ── 为什么这里的 innerHTML 不违反"html:false" ───────────────────────
// 注入的内容来自 `renderMarkdown`，它内部 `html: false` ⇒ 用户/模型给的裸 HTML
// 已被转义成文本。本组件**只**注入这个已转义的字符串；卡片骨架（标题/首屏/
// 按钮/溯源/追问）一律 `createElement` + `textContent`，不自己拼 HTML。
// 换言之：本文件里出现的 `innerHTML` 全都以 `renderMarkdown(...)` 为唯一右值。

import { invoke } from "@tauri-apps/api/core";
import { renderMarkdown } from "../markdown";
import { log } from "../log";
import { studyMediaDataUrl } from "./ipc";
import { errText, t } from "../locale";

/** 单元类型。只有**图片公式**才需要一次模型调用，因此只有它才有转 LaTeX 入口。 */
export type ExplainUnitKind = "text" | "image-formula";

export interface ExplainCardInput {
  title: string;
  /**
   * 首屏**一句话**（批8 分层第一段）。
   *
   * 缺省（老调用方 / 自检夹具）时本组件退化为"没有首屏折叠"：直接展开 detail。
   * 为什么不做"从 bodyMd 抽首句"的兜底：抽句规则（`first_sentence`）在后端**只有一份**，
   * 前端再写一份就是第二份实现 —— 两处漂移时首屏与卡片顶部那句会不一致。
   */
  short?: string;
  /** 解释正文（markdown；公式按 `$...$` / `$$...$$` 包裹）。只放**连续正文**（要点在后端已搬走） */
  bodyMd: string;
  /** 溯源行条目（批8 第三段）。取不到就是空数组 —— 老卡本来就可能没有要点区，**不是错误**。 */
  citations?: string[];
  unitKind: ExplainUnitKind;
  /** 图片公式单元的磁盘路径（`unitKind === "image-formula"` 时必填） */
  imagePath?: string;
  /** 关系标记（如「前置」「对比」），批5 只做展示 */
  relations?: string[];
  /** 标签（kind / mastery 等） */
  tags?: string[];
  /** 体系主键（frontmatter `code`）。 */
  code?: string;
  /**
   * 溯源条目被点 → 交宿主滚动 + 高亮（`Reader` 接线）。
   *
   * 为什么把"跳哪、怎么高亮"留给宿主：`citations` 是**卡片正文里的要点文本**，
   * 它本身不含文档坐标；真正的坐标只有宿主手里那个"这张卡来自哪个 unit"。
   * 组件若自己去找 DOM，等于在组件里复制一份宿主才知道的映射。
   */
  onCitation?: (text: string) => void;
  /** 追问提交 → 交宿主调后端生成一张 `source = "ask"` 的新卡。 */
  onAsk?: (question: string) => void | Promise<void>;
}

/** 后端 `study_formula_to_latex` 的返回体（Rust `LatexOutcome`，camelCase 序列化）。 */
interface LatexOutcome {
  latex: string;
  key: string;
  cacheHit: boolean;
}

/** 类名常量：样式（styles.css）与自检都引用这里，避免三处各写一份字符串。 */
export const CARD_CLASS = "study-card";
export const LATEX_BTN_CLASS = "study-card__latex-btn";
/**
 * 「图为公式」入口的按钮文案（**批 S5-6 · 口径2 裁定：必须是诚实的说法**）。
 *
 * ── 为什么不能用「转为 LaTeX」────────────────────────────────────────
 * "转为 LaTeX" 暗示**这一定是个公式**。而本入口的判定是"这个单元有没有落盘的图"
 * （判定点在 `Reader.ts` 构造 `ExplainCardInput` 那一行的
 * `unitKind: hasImg ? 'image-formula' : 'text'`）——
 * 图片单元里**多数并不是公式**（示意图、截图、照片）。
 * ⚠ 2026-10-11 订正（审计整改 B4-(b)）：原来点名 `Reader.ts::unitKindOf`，
 *   那个函数已随批1b（`abd0f36`）删除；判定逻辑现在**内联**在 `Reader.ts:1032`。
 * 于是用户会看到"我以为它是公式、点下去却说不是"的落差。
 * 诚实说法把预期摆在前面：**去识别**，识别不到就明确告诉你没识别到。
 *
 * ⚠ 文案是**契约的一部分**，所以它是导出常量 + 有 getter（`latexButtonText`），
 *   自检断的就是这三个字面量之一 —— 换回「转为 LaTeX」必须让断言变红。
 */
/**
 * **是函数不是常量** —— 模块级常量在 `import` 那一刻求值，那时 `loadLocale()`
 * 还没跑完，`t()` 只能拿到中文；界面已是英文、按钮还是中文。
 */
export function latexBtnText(): string {
  return t('explain.LATEX_BTN_TEXT.01');
}
/** 点下去之后"图里没有公式"时的**明确提示**（口径2 硬要求：不许静默、不许报错） */
export function latexNotFormulaNote(): string {
  return t('explain.LATEX_NOT_FORMULA_NOTE.01');
}
export const SHORT_CLASS = "study-card__short";
export const EXPAND_BTN_CLASS = "study-card__expand-btn";
export const DETAIL_CLASS = "study-card__detail";
export const CITATIONS_CLASS = "study-card__citations";
export const CITE_BTN_CLASS = "study-card__cite-btn";
export const ASK_INPUT_CLASS = "study-card__ask-input";
export const ASK_BTN_CLASS = "study-card__ask-btn";
/**
 * 图片公式单元在卡片内那块**预览图**的类名（重构步骤 5）。
 *
 * 语义是"这张卡圈出来的那张图长什么样" —— 与「识别图中的公式」入口配套：
 * 用户先看见图、再决定要不要点识别。取不到图时本元素被摘掉、换成一行说明。
 */
export const PREVIEW_IMG_CLASS = "study-card__preview-img";

export class ExplainCard {
  readonly el: HTMLElement;
  private readonly input: ExplainCardInput;
  private detailEl: HTMLElement | null = null;
  private expandBtn: HTMLButtonElement | null = null;
  private expanded = true;

  constructor(input: ExplainCardInput) {
    this.input = input;
    this.el = document.createElement("article");
    this.el.className = CARD_CLASS;
    this.render();
  }

  // ── 供自检读取的状态（只读）─────────────────────────────────────

  /**
   * 本卡片是否带「转为 LaTeX」入口。
   *
   * 为什么暴露成属性而不是让自检去查 DOM：判定条件（`unitKind === "image-formula"`）
   * 只应有一处实现；自检若自己写一遍 `querySelector`，两处漂移时自检会"绿着报错"。
   */
  get hasLatexButton(): boolean {
    return this.el.querySelector(`.${LATEX_BTN_CLASS}`) !== null;
  }

  /**
   * 入口按钮的**可见文案**（自检 S5-6 断的就是它 == `latexBtnText()`）。
   *
   * 为什么文案也要可断言：口径2 把它定为硬要求，而"文案写错"是**最容易在改动中悄悄回退**的
   * 一类缺陷（改个按钮顺手写回旧词），且它不影响任何功能断言 ⇒ 不加这条就永远没人发现。
   */
  get latexButtonText(): string {
    const btn = this.el.querySelector(`.${LATEX_BTN_CLASS}`);
    return btn?.textContent ?? "";
  }

  /** 「识别图中的公式」入口的转换结果文本（自检据此判"转了/没识别到"）。 */
  get latexOutcomeText(): string {
    const out = this.el.querySelector(".study-card__latex-out");
    if (out) return out.textContent ?? "";
    return this.el.querySelector(".study-card__latex-note")?.textContent ?? "";
  }

  /** 「转为 LaTeX」按钮当前是否可点（自检 S5-3 的"可点"就是这一条）。 */
  get latexButtonEnabled(): boolean {
    const btn = this.el.querySelector(`.${LATEX_BTN_CLASS}`) as HTMLButtonElement | null;
    return btn !== null && !btn.disabled;
  }

  /** 首屏那一句话的文本（空串 = 这张卡没有首屏段）。 */
  get shortText(): string {
    return this.el.querySelector(`.${SHORT_CLASS}`)?.textContent ?? "";
  }

  /** detail 段当前是否可见（S8-1 的"首屏只有一句话"就是它须为 false）。 */
  get detailExpanded(): boolean {
    return this.expanded;
  }

  /** 溯源行条目数（S8-1 的"有依据可点"）。 */
  get citationCount(): number {
    return this.el.querySelectorAll(`.${CITE_BTN_CLASS}`).length;
  }

  /** 是否有追问输入框。 */
  get hasAskInput(): boolean {
    return this.el.querySelector(`.${ASK_INPUT_CLASS}`) !== null;
  }

  /** 程序化展开 / 收起（自检用；用户路径是点 `EXPAND_BTN_CLASS`）。 */
  setExpanded(on: boolean): void {
    this.expanded = on;
    if (this.detailEl) this.detailEl.hidden = !on;
    if (this.expandBtn) {
      this.expandBtn.textContent = on ? t('explain.setExpanded.01') : t('explain.setExpanded.02');
      this.expandBtn.setAttribute("aria-expanded", on ? "true" : "false");
    }
  }

  // ── 渲染 ────────────────────────────────────────────────────────

  private render(): void {
    // 把种类记在卡片根上：自检据此读**组件真正拿到的** kind（而不是从"有没有按钮"
    // 反推 —— 那会与要断的东西互为因果）。
    this.el.dataset.unitKind = this.input.unitKind;

    const title = document.createElement("h3");
    title.className = "study-card__title";
    title.textContent = this.input.title;
    this.el.appendChild(title);

    const short = this.input.short?.trim() ?? "";
    if (short) {
      const p = document.createElement("p");
      p.className = SHORT_CLASS;
      p.textContent = short;
      this.el.appendChild(p);
    }

    const actions = document.createElement("div");
    actions.className = "study-card__actions";
    if (short) actions.appendChild(this.expandButton());
    if (actions.childElementCount > 0) this.el.appendChild(actions);

    this.appendDetail(short !== "");

    if (this.input.citations?.length) this.appendCitations();
    if (this.input.relations?.length) {
      this.el.appendChild(chipRow("study-card__relations", this.input.relations));
    }
    if (this.input.tags?.length) {
      this.el.appendChild(chipRow("study-card__tags", this.input.tags));
    }

    // 有图才预览（`imagePath` 非空）——与 `unitKind` 一起构成"这张卡圈出的那块图"。
    if (this.input.unitKind === "image-formula" && this.input.imagePath) {
      this.appendImagePreview(this.input.imagePath);
    }
    if (this.input.unitKind === "image-formula") {
      this.appendLatexRow();
    }
    if (this.input.onAsk) this.appendAskRow();
  }

  /** 第二段：展开详解。`collapsed` = 有首屏那句话 ⇒ 默认收起（"首屏只有一句话"）。 */
  private appendDetail(collapsed: boolean): void {
    const detail = document.createElement("div");
    detail.className = DETAIL_CLASS;

    const body = document.createElement("div");
    body.className = "study-card__body";
    body.innerHTML = renderMarkdown(this.input.bodyMd);
    detail.appendChild(body);

    this.detailEl = detail;
    this.el.appendChild(detail);
    // 无首屏段（老调用方 / 夹具）时没有"可收起的首屏"，直接展开 —— 否则卡片是空的。
    this.setExpanded(!collapsed);
  }

  private expandButton(): HTMLButtonElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = EXPAND_BTN_CLASS;
    btn.textContent = t('explain.expandButton.01');
    btn.setAttribute("aria-expanded", "false");
    btn.addEventListener("click", () => this.setExpanded(!this.expanded));
    this.expandBtn = btn;
    return btn;
  }

  /** 第三段：溯源行。条目点击交宿主跳回原文并高亮（`onCitation`）。 */
  private appendCitations(): void {
    const row = document.createElement("div");
    row.className = CITATIONS_CLASS;

    const label = document.createElement("span");
    label.className = "study-card__citations-label";
    label.textContent = t('explain.appendCitations.01');
    row.appendChild(label);

    for (const c of this.input.citations ?? []) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = CITE_BTN_CLASS;
      btn.textContent = c;
      btn.title = t('explain.appendCitations.02');
      btn.addEventListener("click", () => this.input.onCitation?.(c));
      row.appendChild(btn);
    }
    this.el.appendChild(row);
  }

  /**
   * 图片公式单元：在卡片内预览那块裁剪图（重构步骤 5）。
   *
   * ── 为什么 `<img>` 只能放**卡片里**，绝不能进正文容器 ────────────────
   * 铁律①：`.study-doc__page` 子树里的任何元素都会被文本索引 / 页盒测量碰到
   * （页盒几何由 `.study-doc__page` 的盒子锁定 —— 任何塞进页元素的展示物都会
   *   碰到它）。预览纯属展示，
   * 与页盒几何无关 —— 放进卡片面板，它连"会不会挤动排版"这个问题都不成立。
   *
   * ── 为什么必须 `max-width:100%`（不是"顺手加个样式"）────────────────
   * 卡片右栏是 `flex: 0 0 360px` 的**固定宽**。裁剪图是整页尺度切下来的，
   * 不约束时按原始像素展开（可能远超 360px）⇒ 撑宽右栏、挤出横向滚动。
   * `max-width:100%` + `height:auto` 让图**永远不宽于卡片**（步骤 3 的
   * `<canvas>` 就是因为漏了宽度约束把 `.reader__main` 撑出溢出）。
   *
   * ── 为什么取图失败只退回一行说明 ────────────────────────────────────
   * `studyMediaDataUrl` 在"文件被清 / 路径越界"时会**报错**（不给空串）。
   * 预览失败不该打断整张卡的渲染（解释文字才是主体）⇒ 摘掉 `<img>`、补一行说明即可。
   */
  private appendImagePreview(path: string): void {
    const row = document.createElement("div");
    row.className = "study-card__preview";

    const img = document.createElement("img");
    img.className = PREVIEW_IMG_CLASS;
    img.alt = t('explain.appendImagePreview.01');
    // ⚠ 宽度约束见本方法头：右栏固定 360px，图不许把它撑宽。
    img.style.maxWidth = "100%";
    img.style.height = "auto";
    img.style.display = "block";
    row.appendChild(img);
    this.el.appendChild(row);

    // 数据 URL 要一次 IPC：**先挂 `<img>`、再异步填 `src`**（布局稳定，不必等网络）。
    void studyMediaDataUrl(path)
      .then((url) => {
        img.src = url;
      })
      .catch((e) => {
        img.remove();
        const note = document.createElement("p");
        note.className = "study-card__preview-note";
        note.textContent = t('explain.appendImagePreview.02');
        row.appendChild(note);
        log(`[ui:card] 预览图取失败 ${String(e)}`);
      });
  }

  private appendLatexRow(): void {
    const row = document.createElement("div");
    row.className = "study-card__latex";

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = LATEX_BTN_CLASS;
    btn.textContent = latexBtnText();
    btn.title = t('explain.appendLatexRow.01');
    btn.addEventListener("click", () => void this.convert(btn, row));
    row.appendChild(btn);

    this.el.appendChild(row);
  }

  private appendAskRow(): void {
    const row = document.createElement("div");
    row.className = "study-card__ask";

    const input = document.createElement("input");
    input.type = "text";
    input.className = ASK_INPUT_CLASS;
    input.placeholder = t('explain.appendAskRow.01');
    input.setAttribute("aria-label", t('explain.appendAskRow.02'));

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = ASK_BTN_CLASS;
    btn.textContent = t('explain.appendAskRow.03');

    const submit = () => void this.submitAsk(input, btn);
    btn.addEventListener("click", submit);
    // 回车即提交：追问是"想到就问"的动作，让用户去够鼠标是多余的一步。
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        submit();
      }
    });

    row.appendChild(input);
    row.appendChild(btn);
    this.el.appendChild(row);
  }

  private async submitAsk(input: HTMLInputElement, btn: HTMLButtonElement): Promise<void> {
    const q = input.value.trim();
    const ask = this.input.onAsk;
    if (!q || !ask) return;
    btn.disabled = true;
    btn.textContent = t('explain.submitAsk.01');
    try {
      await ask(q);
      input.value = "";
    } catch (e) {
      log(`[ui:card] 追问失败 ${String(e)}`);
    } finally {
      btn.disabled = false;
      btn.textContent = t('explain.submitAsk.02');
    }
  }

  private async convert(btn: HTMLButtonElement, row: HTMLElement): Promise<void> {
    const path = this.input.imagePath;
    if (!path) {
      this.appendNote(row, t('explain.convert.01'));
      return;
    }
    // 转换期间禁用按钮：双击会并发两次调用，而"点两下花了两次钱"是最不该有的体验。
    btn.disabled = true;
    btn.textContent = t('explain.convert.02');
    try {
      const out = await invoke<LatexOutcome>("study_formula_to_latex", { imagePath: path });
      this.appendLatex(row, out);
      log(`[ui:card] 转为 LaTeX key=${out.key} cacheHit=${out.cacheHit}`);
    } catch (e) {
      const msg = errText(e);
      // 口径2 硬要求：**不是公式时给明确提示**，不许静默、不许只抛一个错、不许"点了没反应"。
      //
      // ── 判据为什么换成了标记（2026-12-07 · i18n P0-A3）──────────────────────
      // 原来写的是 `msg.includes("没有可识别的公式")` —— 一句**中文文案**。
      // 界面翻译成别的语言之后判据永远不成立 ⇒ 一句正常结论（图里没公式）
      // 会被当成故障渲染成「转换失败：…」，而且不报错、不留痕。
      // 现在后端在"不是公式"时给错误串挂 `[KMP_NOT_FORMULA]` 前缀，这里只认它。
      const notFormula = msg.includes("[KMP_NOT_FORMULA]");
      const note = notFormula ? latexNotFormulaNote() : t('explain.note.01', { msg: msg });
      this.appendNote(row, note);
      log(`[ui:card] 识别图中的公式失败 ${msg}`);
    } finally {
      btn.disabled = false;
      btn.textContent = latexBtnText();
    }
  }

  /** 渲染转换结果。`out.latex` 是**裸** LaTeX（不含定界符），这里补 `$$` 走行间公式。 */
  private appendLatex(row: HTMLElement, out: LatexOutcome): void {
    const box = document.createElement("div");
    box.className = "study-card__latex-out";
    box.innerHTML = renderMarkdown("$$" + out.latex + "$$");
    row.appendChild(box);
    this.appendNote(
      row,
      out.cacheHit
        ? t('explain.appendLatex.01')
        : t('explain.appendLatex.02'),
    );
  }

  private appendNote(row: HTMLElement, text: string): void {
    const p = document.createElement("p");
    p.className = "study-card__latex-note";
    p.textContent = text;
    row.appendChild(p);
  }
}

/** 一行 chip（关系 / 标签共用）。 */
function chipRow(cls: string, items: string[]): HTMLElement {
  const row = document.createElement("div");
  row.className = `study-card__meta ${cls}`;
  for (const it of items) {
    const chip = document.createElement("span");
    chip.className = "study-card__chip";
    chip.textContent = it;
    row.appendChild(chip);
  }
  return row;
}
