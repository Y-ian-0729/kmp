// KMP 记忆库 Demo — 方案 B 清新学习风
// 独立 TS，无外部依赖，仅处理筛选、视图切换与搜索交互。

function bootVault() {
  const grid = document.getElementById("card-grid");
  const filterBar = document.getElementById("filter-bar");
  const searchInput = document.getElementById("search-input") as HTMLInputElement | null;
  const viewGridBtn = document.getElementById("view-grid");
  const viewListBtn = document.getElementById("view-list");
  const addCardBtn = document.getElementById("add-card");

  if (!grid) return;

  const cards = Array.from(grid.querySelectorAll<HTMLElement>(".knowledge-card"));

  // 根据当前筛选条件与搜索关键字更新卡片显示
  function applyFilters() {
    const activeChip = filterBar?.querySelector<HTMLElement>(".filter-chip.active");
    const filter = activeChip?.dataset.filter ?? "all";
    const query = searchInput?.value.trim().toLowerCase() ?? "";

    cards.forEach((card) => {
      const category = card.dataset.category ?? "";
      const status = card.dataset.status ?? "";
      const text = card.textContent?.toLowerCase() ?? "";

      let matchesFilter = false;
      if (filter === "all") {
        matchesFilter = true;
      } else if (filter === "mastered") {
        // ★ 2026-09-27：原为 `filter === "weak"`（薄弱）。
        //   薄弱体系下线后筛选 chip 换成「已掌握」；判定也改为看 `data-status`。
        //   不改的话这个 chip 点了会**永远筛不出任何卡**（旧值已经没人产出）。
        matchesFilter = status === "mastered";
      } else if (filter === "due") {
        matchesFilter = status === "learning";
      } else {
        matchesFilter = category === filter;
      }

      const matchesSearch = query === "" || text.includes(query);
      card.style.display = matchesFilter && matchesSearch ? "" : "none";
    });
  }

  // 筛选 chip 交互
  filterBar?.querySelectorAll<HTMLElement>(".filter-chip").forEach((chip) => {
    chip.addEventListener("click", () => {
      filterBar.querySelectorAll<HTMLElement>(".filter-chip").forEach((c) => c.classList.remove("active"));
      chip.classList.add("active");
      applyFilters();
    });
  });

  // 搜索框交互
  searchInput?.addEventListener("input", applyFilters);

  // 视图切换交互
  function setView(mode: "grid" | "list") {
    if (!grid) return;
    if (mode === "grid") {
      grid.classList.remove("list-view");
      viewGridBtn?.classList.add("active");
      viewListBtn?.classList.remove("active");
    } else {
      grid.classList.add("list-view");
      viewListBtn?.classList.add("active");
      viewGridBtn?.classList.remove("active");
    }
  }

  viewGridBtn?.addEventListener("click", () => setView("grid"));
  viewListBtn?.addEventListener("click", () => setView("list"));

  // 新建卡片按钮占位交互
  addCardBtn?.addEventListener("click", () => {
    // eslint-disable-next-line no-console
    console.log("新建卡片");
  });

  // 阻止卡片内操作按钮触发卡片点击（如有后续卡片点击事件）
  grid.querySelectorAll<HTMLElement>(".action-btn").forEach((btn) => {
    btn.addEventListener("click", (e) => e.stopPropagation());
  });
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", bootVault);
} else {
  bootVault();
}
