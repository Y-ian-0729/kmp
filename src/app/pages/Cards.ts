// KMP 卡片模块页（`#/cards`）
//
// 结构：
//   · 「全部卡片」`CardList`：日历（可折叠，按日期筛选）+ 工具栏 + 卡片墙 + 阅读区 + 批量管理
//
// ★ 2026-11-13（卡片区 v3）：**「时间线」整段下线** ——
//   它是"按月分组的卡片流"，与卡片区顶部的**日历**做的是同一件事（而且日历能点、能筛），
//   两个都留着就是同一份数据摆两遍，还把首屏往下推。
//
// ★ 为什么升为独立页：记忆库壳（`#/vault` + 两个 Tab）下线，卡片与图谱各自成模块。
//   「概览页要不要留」master 裁决 **Q1-A：直接删** ——
//   概览独有的只剩分类 chips（总卡数在 `CardList` 的「学习概览」块里已有一份真值），
//   所以本页**不迁移分类筛选**：少一个"看起来能筛、口径却与别处不同"的入口。
//
// ★ 2026-10-22（master 清单第 6 条）：**删掉「随机学习 / 顺序学习 / 星标知识」三块入口**。
//
//   为什么整块删而不是留着：
//     `LearnPage`（`./Learn.ts`）那三块的本体是 `learn_random` / `learn_sequential` /
//     `learn_starred` 三个后端命令，它们的唯一消费者就是这三张卡 —— 也就是"从哪张开始学"
//     的三个入口。但下面 `CardList` 已经把**全部卡片**按时间列出来了，还带搜索与筛选；
//     用户要"随机"随手点一张就行，要"顺序"切列表视图按编号看。
//     三块入口既不比列表多给信息，又占掉首屏一整屏（三张大卡 + 学习概览），
//     所以按 master 拍板删除。
//
//   ⚠ 2026-10-22 后续：`Learn.ts` 与后端 `learn.rs` 已按 master 指示**一并删除**。
//     三块入口的前端本体（`LearnPage`）此前已无人引用、构建时被 tree-shake，磁盘上
//     留着的意义只剩"以后读代码的人以为那三块还在"；三个后端命令（`learn_random` /
//     `learn_sequential` / `learn_starred`）的唯一消费者也正是那三张卡，删了入口之后
//     它们再也没有调用方。检索确认：除 `learn.rs` 自身与 `lib.rs` 的注册行外，
//     `src-tauri/src` 里没有任何地方引用 `LearnItem` 或 `learn::`。
//     `Learn.ts` 里那段「平板没有 Tauri 时降级显示」（`vault-learn--degraded` +
//     `.degraded-box`）也随之消失 —— 它本来就是全项目仅剩的 `!hasTauri()` 降级实现，
//     而它挂在一个早就没人打开的页面上，等于**从未被用户看见过**。

import { CardList } from "./CardList";
import { t } from '../locale';

export class CardsPage {
  private root: HTMLElement;
  /** 子页实例，供 unmount 清理（CardList 会挂 window 级 keydown） */
  private children: unknown[] = [];

  constructor(container: HTMLElement) {
    this.root = container;
    this.render();
  }

  private render() {
    this.root.textContent = '';
    const wrap = document.createElement('div');
    // 与图谱页同一个壳类：`.page-vault` 提供 flex 高度链（见 `Router.render()` 的注释）
    wrap.className = 'page page-vault';
    wrap.dataset.module = 'cards';

    // 第一段：全部卡片（概览柱状图 + 工具栏 + 网格 + 详情）
    const listHost = document.createElement('div');
    listHost.className = 'vault-section vault-section--cards';
    const h = document.createElement('h2');
    h.className = 'vault-section__title';
    h.textContent = t('cardspage.render.01');
    listHost.appendChild(h);
    wrap.appendChild(listHost);
    const cardList = new CardList(listHost);
    this.children.push(cardList);

    // ★ 2026-11-13（卡片区 v3）：**「时间线」整段下线**。
    //   为什么删：它是卡片页的第二块内容（卡片墙 + 时间线），而且**与新的日历重复** ——
    //   时间线是"按月分组的卡片流"，卡片区顶部的日历做的正是同一件事，而且能点、能筛。
    //   两个都留着就是同一份数据摆两遍，还把首屏往下推。
    //   连带：`openByCode`（按 code 找卡）失去唯一调用方，一并删掉。

    this.root.appendChild(wrap);
  }

  unmount() {
    for (const c of this.children) {
      const f = (c as { unmount?: () => void }).unmount;
      if (typeof f === 'function') f.call(c);
    }
    this.children = [];
  }
}
