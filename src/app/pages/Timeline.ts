// 卡片模块 · 时间线
//
// 2026-10-20 从图谱页迁来。理由：时间线表达的是「卡片按时间怎么积累」，
// 它是卡片的一种浏览方式，不是图谱 —— 六镜下线后留在图谱里才奇怪。
//
// 数据用 `graph_get` 而不是 `list_cards`：时间线要的是 `created_at`（毫秒），
// 而 `list_cards` 只有文件 mtime（会被编辑刷新，不是"什么时候加的"）。
// 点击回调只上报 `code`，由卡片页用 code 找到 path 再开详情（桥接键是 code）。

import { invoke } from "@tauri-apps/api/core";
import { log } from "../log";
import type { GraphNode } from "./Graph";

interface GraphPayload {
  nodes: GraphNode[];
}

export interface TimelineOptions {
  /** 用户点了某一项；`code` 是桥接键（frontmatter code），可能为空串（老卡）。 */
  onPick: (code: string, title: string) => void;
}

export class Timeline {
  private host: HTMLElement;
  private opts: TimelineOptions;

  constructor(host: HTMLElement, opts: TimelineOptions) {
    this.host = host;
    this.opts = opts;
    void this.load();
  }

  private async load(): Promise<void> {
    this.host.textContent = "";
    const skel = document.createElement("div");
    skel.className = "vault-timeline__empty";
    skel.textContent = "加载时间线…";
    this.host.appendChild(skel);

    try {
      const data = await invoke<GraphPayload>("graph_get");
      this.render(data.nodes);
    } catch (e) {
      log(`[timeline] load failed: ${String(e)}`);
      this.host.textContent = "";
      const err = document.createElement("div");
      err.className = "vault-timeline__empty";
      err.textContent = "时间线加载失败：" + String(e);
      this.host.appendChild(err);
    }
  }

  private render(nodes: GraphNode[]): void {
    this.host.textContent = "";
    const root = document.createElement("div");
    root.className = "vault-timeline";
    this.host.appendChild(root);

    // 新的在前（与月份分组方向一致 —— 两段方向相反是历史缺陷，别再改回去）
    const items = nodes
      .filter((n) => n.node_type === "knowledge" && n.created_at > 0)
      .sort((a, b) => b.created_at - a.created_at);

    if (items.length === 0) {
      const empty = document.createElement("div");
      empty.className = "vault-timeline__empty";
      empty.textContent = "还没有卡片。去「学习区」圈选一段内容，这里就会按月长出来。";
      root.appendChild(empty);
      return;
    }

    // `knowledge.created_at` 是**毫秒** epoch。这里绝不能再 ×1000（曾把年份显示成 58687）。
    const groups = new Map<string, GraphNode[]>();
    for (const n of items) {
      const d = new Date(n.created_at);
      const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)?.push(n);
    }

    for (const mkey of [...groups.keys()].sort().reverse()) {
      const sec = document.createElement("section");
      sec.className = "vault-timeline__month";
      const h = document.createElement("header");
      h.className = "vault-timeline__month-title";
      h.textContent = mkey;
      sec.appendChild(h);

      const ul = document.createElement("ul");
      ul.className = "vault-timeline__items";
      for (const n of groups.get(mkey) ?? []) {
        const li = document.createElement("li");
        li.className = "vault-timeline__item";
        li.dataset.nodeId = String(n.id);

        const d = new Date(n.created_at);
        const date = document.createElement("span");
        date.className = "vault-timeline__date";
        date.textContent = `${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
        li.appendChild(date);

        const dot = document.createElement("span");
        dot.className = "vault-timeline__dot" + (n.got ? " vault-timeline__dot--got" : "");
        li.appendChild(dot);

        const title = document.createElement("span");
        title.className = "vault-timeline__title";
        title.textContent = n.title;
        li.appendChild(title);

        const by = document.createElement("span");
        by.className = "vault-timeline__path";
        by.textContent = n.path_label;
        li.appendChild(by);

        // 整行可点，键盘也能到（四件套）
        li.tabIndex = 0;
        li.setAttribute("role", "button");
        li.setAttribute("aria-label", `打开卡片：${n.title}`);
        const pick = () => this.opts.onPick(n.code, n.title);
        li.addEventListener("click", pick);
        li.addEventListener("keydown", (e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            pick();
          }
        });

        ul.appendChild(li);
      }
      sec.appendChild(ul);
      root.appendChild(sec);
    }
  }

  unmount(): void {
    this.host.textContent = "";
  }
}
