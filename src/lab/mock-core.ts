// UI Lab：Tauri IPC 桩（仅供无头渲染与度量使用，**不参与生产构建**）
//
// 为什么需要它：所有页面都直接 `import { invoke } from "@tauri-apps/api/core"`，
// 没有一个统一封装。所以在 lab 的 vite 配置里把这个模块**整体别名**到本文件，
// 一次即可让 12 个页面全部拿到夹具数据、在无头浏览器里真实渲染。
//
// 夹具原则：数值贴近真实 Vault 的规模（41 张卡），好让度量看到"有内容"的布局，
// 而不是空态 —— 空态另有单独的检查项。

export type Cmd = string;

/**
 * ★ 2026-11-14（卡片编辑）：lab 里"保存过的卡片"。
 *
 * 编辑功能要能在 lab 里跑通 ⇒ `card_save` 得真的把内容留下来，
 * 否则保存后重新拉卡又变回原样，看起来像"保存了个寂寞"。
 */
const SAVED: Map<string, { title: string; body: string }> = new Map();

/** 夹具用的"当前时间"固定值，让相对天数的渲染可复现。 */
const NOW_MS = 1789911459965;

/**
 * 夹具里的"创建日"：相对虚拟时钟往前推 `days` 天，返回 `YYYY-MM-DD`。
 *
 * 为什么要有这个helper：日历（按创建日筛选）必须与 lab 的虚拟时钟**同一条时间轴** ——
 * 写死的日期若落在"未来"，日历翻到当月就是一片空白，那条通路永远测不到。
 */
function labDate(days: number): string {
  const d = new Date(NOW_MS - days * 86400000);
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

/** review 自检场景状态（由 `review_selftest_scenario` 切换，见 FIXTURES.run_forget_check）。 */
const FORGET_OFF = { on: false };

// ★ 夹具变体（Cycle 37）：`?labfixture=<cmd>:<variant>[,<cmd>:<variant>…]`
//
// **为什么需要**：有些**真实存在的 UI 状态**在当前夹具下永远不出现，
// 于是"那一段界面"从来没被采到过、也没被度量过。最典型两类：
//   · **空态** —— `list_cards` 恒有 10 张 → cards 页的「暂无卡片」分支永不渲染；
//   · **语义可用态** —— 夹具恒 `semantic_available:false` → 召回页的 semantic 徽章
//     + 「无降级横幅」这一态永远看不到（C28 时我为了自洽，还把 semantic 变体从截图里去掉了）。
//
// lab 既有的状态推进参数都是"**驱动应用**跑到某状态"：
//   `?labsel=` 点一下 / `?labinput=` 设个值 / `?labevents=` 投事件序列 / `?labscroll=` 滚动。
// 唯独"**改变夹具返回值**"没有入口 —— 这个参数补的就是这一格。
//
// 用法（与 lab 其它参数同族）：`index.html?labfixture=list_cards:empty#/cards`
// ⚠️ 它**只影响 lab 的桩**，不参与生产构建（本文件仅被 `vite.lab.config.ts` 别名进来）。
const LAB_FIXTURE: Record<string, string> = (() => {
  const out: Record<string, string> = {};
  try {
    const raw = new URLSearchParams(location.search).get("labfixture") || "";
    for (const pair of raw.split(",")) {
      const i = pair.indexOf(":");
      if (i > 0) out[pair.slice(0, i).trim()] = pair.slice(i + 1).trim();
    }
  } catch { /* 非浏览器环境：忽略 */ }
  return out;
})();

/** 取某命令的变体名（未指定则空串）。 */
function variantOf(cmd: string): string {
  return LAB_FIXTURE[cmd] || "";
}

// ── 卡片夹具（字段与 src/app/types.ts 的 CardRow 一致）
const NAMES = [
  "Rust 所有权", "借用检查器", "生命周期标注", "智能指针 Box",
  "并发与 Send/Sync", "异步运行时 Tokio", "错误处理 thiserror",
  "泛型与 trait 约束", "迭代器适配器", "闭包捕获语义",
];
// ★ 2026-09-27：状态字面值收敛为两个（了解中 / 已掌握）——
//   删除薄弱、去掉 score 之后，`已懂 / 薄弱 / 待复习` 都不再是合法值。
//   夹具必须与后端 `vault_io::normalize_status` 的输出一致，否则 lab 采到的是
//   "界面能跑但走的不是真实分支"。
const STATUS = ["了解中", "了解中", "已掌握", "了解中", "了解中", "了解中", "已掌握", "了解中", "了解中", "了解中"];

// ★ `name` 与 `title` 是**两个字段**（Cycle 32）：
//   `name` 是去重键 / 定位键（真实注册表里形如 `<slug>-<hash>`，如 `Rust-6ed0`），
//   `title` 是**展示文本**。夹具此前两者都填了「Rust 所有权」这类中文 —— 于是：
//     ① 后端 review 自检跑在**临时 Vault** 上，卡片就叫 alpha/beta/gamma/delta/epsilon.md
//        （selftest.rs:808-826 建库；:189 还会把 epsilon.md 改名来造 D3 空态），
//        自检找 `data-name="delta"` / `"epsilon"` **恒找不到**；
//     ② `?name=alpha` 走 `cards.findIndex(c => c.name === targetName)` **恒 -1**，
//        静默退化成"第 0 张卡" —— **这条导航路径其实从未被验证过**，而断言照样绿。
//   对齐方案：`name` 采用与自检临时 Vault 同一套命名，`title` **保留中文**
//   （中文标题是 CJK 折行/截断/标签布局的覆盖来源，不能为了对齐把它丢掉）。
const NAME_KEYS = [
  "alpha", "beta", "gamma", "delta", "epsilon",
  "zeta", "eta", "theta", "iota", "kappa",
];

const CARDS = NAMES.map((title, i) => ({
  name: NAME_KEYS[i],
  path: `C:\\vault\\认知卡片\\${NAME_KEYS[i]}.md`,
  title,
  // ★ 2026-09-24：卡片 `code` 必须与后端 frontmatter 里的 code **保持同一口径** ——
  //   点卡片靠它经 `list_cards` 解析路径。两处不一致会让 lab 里"点了没反应"且**静默**
  //   （生产走真实 frontmatter 的 code，不受影响；但 lab 就测不到这条通路了）。
  //   2026-10-22：原来这里还要求与已删除的 `LEARN_ITEMS` 对齐，那份夹具随 `learn.rs`
  //   一起下线，现在只剩与 `knowledge_get` / `kmp_search_fts` 桩的对齐关系。
  code: String(10000000 + i * 100).padStart(8, "0"),
  status: STATUS[i],
  // ★ 2026-09-27：score 已下线（卡里不再有该字段）；补上 `due`（卡片网格显示"下次复习"要它）。
  due: ["2026-10-02", "2026-09-28", "2026-10-10", "2026-09-27", "2026-09-30",
    "2026-10-01", "2026-10-08", "2026-09-29", "2026-09-26", "2026-10-03"][i],
  last_review: ["2026-09-18", "2026-09-11", "2026-09-20", "2026-08-30", "2026-07-14",
    "2026-09-05", "2026-09-19", "2026-08-22", "2026-06-30", "2026-09-15"][i],
  mtime_ms: 1789911459965 - i * 86400000,
  // ★ 2026-11-13：卡片区摘要层字段（后端 `list_cards` 现在会回传这五个）。
  //   夹具必须带上 —— 否则 lab 采到的是"卡片区没有内容层"的旧形态，
  //   量不到新的卡面排版（三行截断、类型 pill、关键词行、页脚）。
  // ★ 来源：让 lab 里的卡片墙出现**不同色调**（术语=暖黄 / 桥接=淡紫 / 点读=淡蓝），
  //   否则整墙都是白的，量不到色调对比。
  origin: i % 5 === 3 ? "term" : i % 7 === 4 ? "bridge" : i % 11 === 5 ? "study" : "",
  // ★ 2026-11-14：结论**加长** —— 列表视图把它压成一行，
  //   太短就量不到"被截断 ⇒ 悬停浮层"这条通路。
  lead:
    `${title} —— 这是一条示例结论，用来测量卡片区里结论那段的截断与行高。` +
    `它得足够长，长到在列表视图里被省略号截断，悬停时才能看到全文。`,
  // ★ 2026-11-14：夹具里给几张卡**多个关键词** ——
  //   列表视图只显示 2 个 + 「…」，不给夹具多词就量不到截断与关键词浮层。
  // ★ 2026-11-14：给部分卡加一个**指向别的卡**的关键词（下一张卡的标题）——
  //   `findByTitle` 只在"命中的是**另一张**卡"时才把它做成可点的 button，
  //   否则关键词永远是静态文字 ⇒ lab 里量不到 chip 的悬停提示这条通路。
  keywords:
    i % 3 === 0
      ? [title, '基础概念', '适用范围', '延伸阅读']
      : i % 3 === 1 && i + 1 < NAMES.length
        ? [title, NAMES[i + 1]]
        : [title],
  points: i % 3 === 0 ? 3 : 0,
  has_image: i === 1,
  kind: i % 2 === 0 ? "multi" : "single",
  // ★ 2026-11-13：卡片墙的封面（相对路径）与**日历用的创建日**。
  //   ⚠ 创建日必须与 lab 的**虚拟时钟**（timewarp 固定在 2026-09-20）同一时间轴：
  //   原来写死 2026-11-13 / 2026-10-23 ⇒ 那是"未来"，日历翻到当月（2026 年 9 月）
  //   一片空白、快捷区间也筛不出东西 —— lab 就测不到日期筛选这条通路了。
  //   现在按 NOW_MS 往前推，最近的三张落在"今天"，其余散在过去 45 天里。
  created: labDate(i < 3 ? 0 : (i % 5) * 3 + (i % 9)),
  image: i === 1 ? "_assets/00000000.png" : "",
}));

// ── ★ 召回注册表夹具（Cycle 29）──────────────────────────────────────────────
//
// **为什么必须与 CARDS 分开**：后端的召回读的是**注册表**（`load_registry(index_dir)`
// → `card_dedup.json`），条目形状是 `CardEntry`
// { file, title, verdict, evidence, ts, source, embed, window_label }
// （src-tauri/src/recall.rs:55）。而 `list_cards` 返回的是另一套 `CardRow`。
// 夹具此前**拿 CARDS 当注册表用** —— 形状错了，于是：
//   · 检索面只剩 title（真实是 title + verdict + evidence + window_label，recall.rs:157）；
//   · 任何不在标题里的词恒 0 命中（"数组"/"依赖"在真实库能命中多张）。
// 后果不是"召回页难看"，而是**列表项只剩 1 条** → phase5 的 A1 断言
// 「stagger transition-delay 递增」因样本不足恒报 FAIL[0]
// —— 一条真实存在的 UI 质量项，被夹具的窄检索面**永久掩盖**。
//
// 放在这里而不是塞进 CARDS：注册表是**独立产物**，混进 CARDS 会连带改变
// 卡片列表 / 详情面板等相关页面的渲染 —— 那是"为了让 A1 过而动了无关页面"。
const VERDICTS = [
  "值在同一时刻只归一个所有者",
  "编译期证明不存在数据竞争",
  "标注只描述关系、不改变存活期",
  "堆分配的所有权容器",
  "跨线程安全性的两个标记 trait",
  "依赖 运行时的异步执行器",
  "用派生宏收敛错误枚举",
  "编译期单态化的约束表达",
  "惰性求值的链式变换",
  "按使用方式决定捕获与 trait",
];
const EVIDENCES = [
  "赋值即移动，离开作用域即释放；借用只是临时的只读或可写访问。",
  "同时只能有一个可变借用，或任意多个只读借用；冲突时直接编译失败。",
  "'a 把输入与输出的存活期连起来；多数情况能被省略规则推导出来。",
  "Box<T> 把值放到堆上，适合递归类型与大对象；与 数组 的差别是定长单值。",
  "Send 表示可把所有权转移到别的线程，Sync 表示可被多线程共享引用；Rc 两者都不是。",
  "async fn 返回 Future，需要运行时轮询推进；tokio::spawn 还要求 Future 为 Send。",
  "依赖 thiserror 声明 #[error] 文案，配合 ? 做类型转换；库用前者、应用用 anyhow。",
  "trait bound 在调用点即被检查；单态化把泛型展开成具体类型，代价是二进制体积。",
  "map/filter/take 都是惰性的，collect 才驱动；对 数组 切片与 Vec 同样适用。",
  "只读捕获 → Fn，修改捕获 → FnMut，移动捕获 → FnOnce；捕获粒度依赖 借用检查。",
];
const RECALL_REGISTRY = NAMES.map((title, i) => ({
  file: `C:\\vault\\认知卡片\\${title}.md`,
  title,
  verdict: VERDICTS[i],
  evidence: EVIDENCES[i],
  // ts：一律远离"当前时刻"。后端的 time_hit 判据是 |query.ts − card.ts| ≤ 30min，
  // 若造一张"30 分钟内"的卡，它会**不依赖关键词**就命中，
  // 于是"无匹配"空态被永久堵死（phase1 与 phase5 各有一条断言在等它）。
  ts: Math.floor(NOW_MS / 1000) - (i + 2) * 86400,
  source: "clipboard",
  embed: null,
  window_label: null as string | null,
}));

// ── 召回分词/检索面：与 src-tauri/src/recall.rs 的 tokenize(:114) / hay_text(:157) **逐条对齐** ──
//
// 为什么值得逐条对齐而不是"差不多"：分词口径决定了**命中个数**，
// 而命中个数决定了列表页能渲染出几项、A1 的 stagger 有没有足够样本可断言。
// 口径不一致 ＝ 在 lab 里验证的是一个**和线上不同的检索算法**。
const isAlnumChar = (c: string): boolean => /[\p{L}\p{N}]/u.test(c);
const isAsciiAlnumChar = (c: string): boolean => /^[0-9A-Za-z]$/.test(c);

function recallTokens(s: string): string[] {
  const tok: string[] = [];
  const chr = Array.from(s);
  let i = 0;
  while (i < chr.length) {
    const c = chr[i];
    if (!isAlnumChar(c)) { i++; continue; }
    if (isAsciiAlnumChar(c)) {
      let j = i;
      let w = "";
      while (j < chr.length && isAsciiAlnumChar(chr[j])) { w += chr[j]; j++; }
      if (w.length >= 2) tok.push(w.toLowerCase());
      i = j;
    } else {
      let j = i;
      while (j < chr.length && isAlnumChar(chr[j]) && !isAsciiAlnumChar(chr[j])) j++;
      const run = chr.slice(i, j);
      if (run.length === 1) tok.push(run[0]);
      else for (let k = 0; k + 1 < run.length; k++) tok.push(run[k] + run[k + 1]);
      i = j;
    }
  }
  return tok;
}

/** hay_text = title + verdict + evidence + window_label（小写化，与后端一致） */
function recallHay(c: { title?: string | null; verdict?: string | null; evidence?: string | null; window_label?: string | null }): string {
  return [c.title, c.verdict, c.evidence, c.window_label]
    .map((x) => String(x ?? "").toLowerCase())
    .join(" ");
}


// ── 学习条目夹具：已删除（2026-10-22）。
// 原来这里是一份 `LEARN_ITEMS`，与 `src-tauri/src/learn.rs` 的 `LearnItem` 逐字段对齐，
// 供 `learn_due/learn_got/learn_random/learn_review/learn_sequential/learn_starred`
// 六个桩使用。随着卡片页那三块「随机/顺序/星标」入口下线、`learn.rs` 被删，这份夹具
// 没有了消费者 —— 留着只会让下一个人以为学习入口还在。`CARDS` 仍在（卡片页要用）。

// ── 知识图谱夹具。
// ★ 形状来源：src-tauri/src/graph.rs `GraphNode` / `GraphEdge` / `GraphData`
//   GraphNode { id:i64, code, title, summary, node_type:'category'|'knowledge',
//               parent_id, category_id, depth, got, starred, path_label, created_at,
//               kind_tags, mastery, confidence }
//   GraphEdge { src:i64, dst:i64, rel_type, origin:'hierarchy'|'related'|'explicit', weight }
//   踩坑（第 9 次形状不符）：此前写成 `{from,to,kind,weight}` 且 id 是字符串 → 图谱页
//   一条连线都画不出来，而页面不报错、度量也不变差。
//
// ★ 2026-09-23 修（第 10 次形状不符，这次后果最隐蔽）：
//   **分类节点的 id 在真实库里是负数**（`id = -path.id`），知识节点才是正数、
//   `category_id` 指向那个负的分类 id。旧夹具把分类写成正 id（1/10/19/28/37）且
//   `parent_id: 1`。于是前端的这条保留规则
//       if (n.parent_id != null && n.parent_id > 0) keptIds.add(n.id)   // "parent 是知识节点"
//   对**全部 41 张卡**成立 ⇒ 全部保留 ⇒「分类骨架 + 每类代表卡」（Q1-A）在 lab 里
//   100% 失效（状态行显示 `显示 36 / 36 张`），而截图与度量看着完全正常。
//   这正是"夹具与真库不同形"最贵的一种代价：**被测分支从未被走过，却一直标着绿**。
//
// ★ 规模也对齐真实库：真 Vault 793 张卡 / 17 个分类，夹具 41 张 / 5 个分类。
const GRAPH_TITLES = [
  "Rust 所有权", "借用检查器", "生命周期标注", "智能指针 Box", "并发与 Send/Sync",
  "异步运行时 Tokio", "错误处理 thiserror", "泛型与 trait 约束", "迭代器适配器", "闭包捕获语义",
  "模式匹配", "枚举与代数数据类型", "Trait 对象与动态分发", "零成本抽象", "内存对齐与 repr",
  "字符串与切片", "集合类型选型", "模块与可见性", "Cargo 工作区", "测试与基准",
  "unsafe 边界", "FFI 与 ABI", "宏系统", "编译期求值", "类型状态模式",
  "Builder 模式", "newtype 惯用法", "错误即类型", "RAII 与 Drop", "内部可变性",
  "Send 与 Sync 语义", "Join 与 select", "通道与背压", "无锁与原子序", "缓存友好布局",
  "性能剖析方法", "文档与示例测试", "语义化版本", "特性开关设计", "日志与可观测",
  "复盘与知识沉淀",
];

const GRAPH_CATS = ["Rust 基础", "所有权与借用", "并发与异步", "工程与工具", "性能与剖析"];

const catIdOf = (k: number): number => -(k + 1);

interface MockGraphNode {
  id: number;
  code: string;
  title: string;
  summary: string;
  node_type: "category" | "knowledge";
 /** ★ 2026-11-12 · 图谱上的三种点全是卡片，用这个字段分。
   *  真后端是 `subject` / `single` / `multi` 三值加空串，夹具里也按同样的值造一份，
   *  否则 lab 里永远看不到学科卡的青绿和多关键词卡的紫。 */
  card_kind?: string;
  parent_id: number | null;
  category_id: number | null;
  depth: number;
  got: boolean;
  starred: boolean;
  path_label: string;
  created_at: number;
  kind_tags: string;
  mastery: string;
  confidence: number | null;
}

// ★ `?labgraph=N`：把夹具放大到 N 张卡（默认 41）。真库有 793 张卡 ——
//   力导向成对运算是 O(n²)，"41 张的夹具"验证不了规模本身引发的问题。
const LAB_GRAPH_N = (() => {
  const raw = new URLSearchParams(location.search).get("labgraph");
  const n = Number(raw);
  return Number.isFinite(n) && n > GRAPH_TITLES.length ? Math.floor(n) : 0;
})();

const LAB_TITLES: string[] = LAB_GRAPH_N
  ? Array.from({ length: LAB_GRAPH_N }, (_, j) =>
      GRAPH_TITLES[j % GRAPH_TITLES.length]
      + (j < GRAPH_TITLES.length ? "" : "#" + (Math.floor(j / GRAPH_TITLES.length) + 1)))
  : GRAPH_TITLES;

const GRAPH_NODES: MockGraphNode[] = (() => {
  const out: MockGraphNode[] = [];
  GRAPH_CATS.forEach((title, k) => {
    out.push({
      id: catIdOf(k),
      code: "P" + String(k + 1).padStart(2, "0"),
      title,
      summary: "",
      node_type: "category",
      parent_id: null,
      category_id: null,
      depth: 0,
      got: false,
      starred: false,
      path_label: title,
      created_at: NOW_MS - (GRAPH_CATS.length - k) * 86400000,
      kind_tags: "",
      mastery: "",
      confidence: null,
    });
  });
  LAB_TITLES.forEach((title, j) => {
    const k = j % GRAPH_CATS.length;
    out.push({
      id: j + 1,
      code: String(10000000 + j * 100).padStart(8, "0"),
      title,
      summary: title + "：一条讲清适用边界与一个反例的摘要。",
      node_type: "knowledge",
      // ★ 2026-11-12：每隔 7 张造一张多关键词卡、每隔 11 张造一张学科卡，
      //   其余是单关键词卡 —— 一眼能看到三种颜色与三种大小同时在图上。
      card_kind: j % 11 === 0 ? "subject" : j % 7 === 0 ? "multi" : "single",
      // 第 41 张（j=40）**刻意**挂到另一张知识卡下 —— 专门覆盖
      // 「parent_id > 0 ⇒ 挂知识节点下，必须保留」那条规则（真库里只有 1 张这种卡）。
      parent_id: j === 40 ? 2 : catIdOf(k),
      category_id: catIdOf(k),
      depth: 1,
      got: j % 3 === 0,
      starred: j === 2 || j === 6 || j === 20,
      path_label: GRAPH_CATS[k],
      created_at: NOW_MS - j * 86400000,
      kind_tags: ["concept", "claim", "card", "evidence"][j % 4],
      mastery: ["new", "learning", "mastered"][j % 3],
      confidence: j % 4 === 0 ? 0.7 : null,
    });
  });
  return out;
})();

interface MockGraphEdge {
  src: number;
  dst: number;
  rel_type: string;
  origin: "hierarchy" | "related" | "explicit";
  weight: number | null;
}

/** 边集：分类→成员的层级边 + 同分类相邻成链的「相关」边 + 两条显式关系。
 *
 *  「相关」边**照真实规则派生**（同分类按序号相邻成链），而不是手写几条：
 *  真库里它占 776/780 条 —— 如果夹具只造两三条，"默认隐藏 related 边"（Q3-A）
 *  在 lab 里就看不出任何差别（画布上本来也没几条）。 */
const GRAPH_EDGES: MockGraphEdge[] = (() => {
  const out: MockGraphEdge[] = [];
  for (const n of GRAPH_NODES) {
    if (n.node_type !== "knowledge" || n.parent_id == null) continue;
    out.push({ src: n.parent_id, dst: n.id, rel_type: "parent", origin: "hierarchy", weight: null });
  }
  const byCat = new Map<number, number[]>();
  for (const n of GRAPH_NODES) {
    if (n.node_type !== "knowledge" || n.category_id == null) continue;
    const l = byCat.get(n.category_id);
    if (l) l.push(n.id);
    else byCat.set(n.category_id, [n.id]);
  }
  for (const ids of byCat.values()) {
    for (let i = 1; i < ids.length; i++) {
      out.push({ src: ids[i - 1], dst: ids[i], rel_type: "related", origin: "related", weight: null });
    }
  }
  // 显式关系：`origin='explicit'` 且带权重，覆盖"权重可编辑"那条分支
  out.push({ src: 2, dst: 4, rel_type: "support", origin: "explicit", weight: 0.8 });
  out.push({ src: 3, dst: 5, rel_type: "prerequisite", origin: "explicit", weight: 0.5 });
  return out;
})();
const RELATIONS = { nodes: GRAPH_NODES, edges: GRAPH_EDGES };

const SETTINGS = {
  theme: "light",
  ui_language: "zh-CN",
  vault_path: "C:\\vault",
  model_provider: "api",
  judge_provider: "deepseek",
  judge_base_url: "https://api.deepseek.com/v1",
  judge_model_name: "deepseek-v4-flash-vision-exp",
  judge_api_key: "***",
  // ★ U11 的真相：Settings.ts 的字段名是 recall_top_k / search_top_k 等，
  // 我最初的夹具漏了它们，导致「召回条数」显示为空 —— **是夹具漏洞，不是应用缺陷**。
  recall_top_k: 5,
  auto_recall: "true",
  search_enabled: true,
  search_provider: "bocha",
  search_api_key: "***",
  search_base_url: "https://api.bochaai.com",
  search_top_k: 8,
  search_timeout_ms: 2500,
  ball_enabled: "true",
  judge_timeout_ms: 15000,
  // ★ Cycle 42：补上这 3 个 —— 它们是 `FIELD_DEFS` 里有、而夹具里没有的字段。
  //   缺了会怎样：`String(raw ?? '')` 得到空串 → 输入框显示空白、看着像"没配"；
  //   而 `judge_vision_enabled` 是 `<select>`，**空串没有匹配的 option 时会静默落到第一个选项**
  //   → 界面上显示 `true`，但那个值**根本不在数据里** —— **界面在说谎**。
  //   （又一处"夹具比真库窄"；与 U11 漏 recall_top_k 是同一类。）
  judge_embedded_model_name: "bge-m3",
  judge_retries: 2,
  judge_vision_enabled: "true",
  // 圈选改造 B3：`local_ocr_enabled` 也是 <select>，夹具缺了会静默落到第一个选项，
  // 界面显示「关」而数据里根本没有这个键 —— 又一例「夹具比真库窄」。
  local_ocr_enabled: "false",
  prompt_variant: "standard",
  prompt_custom: "",
};

// ── 命令 → 夹具
// 2026-09-23：签名从 `() => unknown` 放宽为"可接收 invoke 参数" ——
// 原先的注解是**假的**：第 675 行本来就把它 cast 成 `(a?) => unknown` 再传 `_args`。
// `graph_node_body`（按 id 单取正文）这类夹具需要 args，正好把注解改回真话。
// ★ 重负载会话夹具（第 37 轮，`?labfixture=conversation_history:heavy`）
//
// 为什么需要：夹具单条只有 20~44 字，而真实 assistant 回答 **P50=414 / P90=680 字**
//   （2026-09-23 对真实库的**只读**统计，只算形态、不搬内容）。
//   观感缺陷（长段落=文字墙 / 段距 / 加粗密度）**在 30 字上不可能出现** ⇒
//   既有指标必然全绿，而"全绿"被当成了"没问题"。
//
// 本变体**严格按真实分布造**（数值取自那次统计，不凭感觉编）：
//   · 长度 ≈ 540 字（P50 414 ~ P90 680 之间）   · 段落 5 段
//   · 加粗 8 处                                · 列表 1 组 4 项
//   · 最长单行 ≈ 190 字符（真实 P50=102 / P90=188）
//   · **0 个标题**（真实 775/775 条都是 0 —— 这一条最容易搞错）
//   · 形态 = `selection` + `assistant`（真实会话 P50=2 条；786/792 含 selection_ctx）
//
// ⚠ 不要"顺手"给它加 `### 要点` 之类的标题：那会造出一个**真实数据里不存在**的形态，
//   然后"验证"出我预设的结论（skill 里"拿合成夹具证它证不了的机理"那一类）。
const HEAVY_HISTORY = [
  {
    role: "selection",
    content: "正交晶系的晶轴特征",
    ref_knowledge_id: null,
    suggestions: "",
    created_at: 1789911459965,
  },
  {
    role: "assistant",
    content: [
      "**结论**：正交晶系的三个晶轴两两垂直但长度互不相等，这是它与立方、四方、六方三个晶系最根本的区别，也是判断一个晶体是否属于正交晶系的第一性依据。",
      "判断时先看三个轴角是否都为 90°，这一步能立刻排除六方、三方、单斜和三斜四个晶系，因为它们各自至少有一个轴角不等于 90°；剩下**立方**、**四方**、正交三个候选，再比较三个轴长是否相等即可完成区分，其中三者全等是立方，仅两者相等是四方，三者互不相等才是正交，这个排除顺序在实际鉴定中比逐个对照特征表更快也更不容易出错。",
      "三个轴长的相对关系直接决定了晶胞的形状与对称性，进而在很大程度上决定了晶体的解理方向、光学性质与热膨胀各向异性，例如**斜方硫**的三个轴长差别明显，因此在三个方向上的折射率也各不相同，这在偏光显微镜下表现为明显的多色性。",
      "常见的正交晶系矿物包括：",
      // ⚠ 列表必须**紧凑**（项间单换行）—— 真实库 266 条含列表的回答里，
      //   紧凑 235 条、loose（项间空行）**0 条**。若用 `.join("\n\n")` 让项间也空行，
      //   markdown-it 会生成 loose list（`<li><p>…</p></li>`），`.md p` 的 margin
      //   会把每项撑开 ⇒ 看起来"列表间距很大"，而那是**夹具造出来的假象**。
      ["- **橄榄石**：三个轴长差别中等，是地幔主要矿物之一",
       "- **重晶石**：轴长差别较大，密度高，是重要的钡矿石",
       "- **文石**：与方解石成分相同而晶系不同，属同质多象的典型例子",
       "- **黄玉**：硬度较高、解理完全，是常见的宝石与工业原料"].join("\n"),
      "与**单斜晶系**的区别在于单斜有一个轴角不等于 90°，因此它的对称元素更少、独立的晶胞参数更多，两者的对称性差别会直接反映在 X 射线衍射图谱的峰位与消光规律上，据此可以在不依赖化学成分的前提下完成区分。",
    ].join("\n\n"),
    ref_knowledge_id: 1,
    suggestions: "",
    created_at: 1789911465965,
  },
];

// ── 学习区夹具（G4 · 2026-09-29 补）────────────────────────────────────────
//
// 为什么必须补这一整块：`.ui-lab` 此前对学习区**零覆盖** —— `study_*` 一条桩都没有，
// 于是施工图要求的 4 条 G4 目标（`main:study-list` / `-reader` / `-card` / `-empty`）
// **全部无法采集**，S10-2「空数据不出现非空数字」也因此没有 lab 形态的判据
// （只有真机 G3 `study_empty_txt_renders_empty_state`）。
//
// ⚠ 本文件只被 `vite.lab.config.ts` 别名进来，**不参与生产构建**。
const STUDY_SENTENCE = "阅读页渲染的是原文本身，而不是应用重排过的副本。";
const STUDY_MD = "# 学习区样例\n\n" + STUDY_SENTENCE + "\n";
// ⚠ 2026-10-11 删除（审计整改 B4-(b)）：这里原有 `STUDY_SENT_START` 与
//   `STUDY_UNITS` 两个夹具。它们唯一的消费者是 `study_doc_units` 桩
//   （已随批1b `abd0f36` 删除命令），删掉那个桩之后 `tsc` 报 TS6133
//   `'STUDY_UNITS' is declared but its value is never read` ⇒ 一并删除。
//   `STUDY_SENTENCE` / `STUDY_MD` 仍有其他消费者（`study_doc_meta` /
//   `study_doc_bytes` 等），故保留。
const STUDY_MD_DOC = {
  name: "样例-标记文本.md",
  path: "/lab/study/样例-标记文本.md",
  format: "md",
  bytes: STUDY_MD.length,
  builtin: true,
};
const STUDY_EMPTY_DOC = {
  name: "样例-空文件.txt",
  path: "/lab/study/样例-空文件.txt",
  format: "txt",
  bytes: 0,
  builtin: true,
};
/** 变体开关：`study_*:empty` ⇒ 只留那份 0 字节样例（空态）。 */
const studyIsEmpty = (): boolean => variantOf("study_docs_list") === "empty";
const pathIsEmptyDoc = (p: unknown): boolean => String(p ?? "").includes("空文件");

/** `ExplainCard` 的返回体（形状与 Rust `study::explain::ExplainCard` 一致）。
 *
 * ⚠ 2026-10-11 订正（审计整改 B4-(b)）：原写 `study_explain` —— 该命令已随批1b
 *   （`abd0f36`）删除，现役返回者是 `study_region_explain`。这里改按**类型**称呼。 */
const STUDY_CARD = {
  title: "原文即界面",
  short: "阅读页渲染的是原文本身，而不是应用重排过的副本。",
  bodyMd: "排版由**原文件**决定，应用只负责把它忠实地画出来，再在其上叠加可点击的透明层。",
  citations: ["排版由原文件决定"],
  anchorKind: "sentence",
  status: "了解中",
  code: "lab0001",
  source: "l1",
  imagePath: null,
};

const FIXTURES: Record<string, (args?: Record<string, unknown>) => unknown> = {
  // ── 学习区（G4 · 2026-09-29）──
  //
  // ⚠ `study_docs_list:empty` 与 `study_sample_docs:empty` **必须同时传**
  //   （Study 页读前者、自检通道读后者），且启动空态时还要带上 `get_stats:empty`
  //   —— 否则侧边栏/概览会漏出非零数字，`nonZeroNumbers` 期望 0 会当场报红。
  //   这正是 mock-core 上面那条"空库是跨命令的场景"的同一个道理。
  study_docs_list: () => (studyIsEmpty() ? [STUDY_EMPTY_DOC] : [STUDY_MD_DOC, STUDY_EMPTY_DOC]),
  study_sample_docs: () => (studyIsEmpty() ? [STUDY_EMPTY_DOC] : [STUDY_MD_DOC, STUDY_EMPTY_DOC]),
  study_selftest_active: () => false,
  // ⚠ 2026-10-11 删除（审计整改 B4-(b)）：这里原有 `study_reader_probe` /
  //   `study_latex_probe` / `study_doc_text` / `study_doc_units` 四个死桩。
  //   四条命令都已随批1b（`abd0f36`）删除 —— 实测全 `src/` 里除本文件外
  //   零出现，且前端 `invoke` 也不再点名（见 `app/study/ipc.ts`）。
  //   留着不会报错（`FIXTURES[cmd]` 按需查表，见本文件下方），但会让下一个
  //   读 lab 的人以为这四条还活着 ⇒ 删掉，并留此记录。
  study_doc_meta: (a) =>
    pathIsEmptyDoc(a?.path)
      ? { format: "txt", bytes: 0, pages: null, tables: null, images: null }
      : { format: "md", bytes: STUDY_MD.length, pages: null, tables: null, images: null },
  study_doc_bytes: (a) =>
    pathIsEmptyDoc(a?.path)
      ? new ArrayBuffer(0)
      : new TextEncoder().encode(STUDY_MD).buffer,
  // ⚠ 2026-10-11 删除（审计整改 B4-(b)）：`study_doc_text` / `study_doc_units`
  //   两条命令已随批1b（`abd0f36`）删除（T_ref 的出口 `parse::extract_text`
  //   现在只剩自检/单测两个非生产调用方）。见上一条史注。
  // 夹具里没有图片：返回空串（`Reader.hydrateImages` 只对**有 imagePath 的单元**调用它，
  // 而那份样例全是文本单元 ⇒ 根本走不到这里）。
  study_media_data_url: () => "",
  explain: () => STUDY_CARD,
  study_join_review: () => ({ code: "lab0001", due: "2026-09-29" }),
  study_set_mastered: () => ({ ok: true }),
  study_ask: () => ({ code: "lab0002", title: "追问", short: "", bodyMd: "", citations: [], anchorKind: "sentence", status: "了解中", source: "ask", imagePath: null }),
  study_doc_import: () => STUDY_MD_DOC,
  study_doc_import_path: () => STUDY_MD_DOC,
  // ★ 2026-09-27：字段与后端 `vault_io::StatsSnapshot` 逐字对齐
  //   （删 weak_count，加 learning_count）。
  // ★ 2026-09-27 批 B1：**空库开关**。
  //   为什么是"一个开关管全部"：`labfixture` 一次只能传一个 `cmd:variant`，
  //   而"空库"是一个**跨命令的场景**（卡片列表空、统计全 0、趋势空、打卡空）。
  //   分成四个 variant 会逼出四个 URL，且容易只清一半 → 采到的不是"空库"而是"半空库"。
  //   ⇒ `get_stats:empty` 作为唯一入口，其余夹具都读它。
  //
  //   ⚠ 这里**必须真的读 variant**：第一版只写了这段注释、没写分支，
  //     于是 `dashboard-empty-vault` 采到的仍是 41/9/32 —— 而断言当场把它抓了出来
  //     （`nonZeroNumbers` 期望 0、实测 17）。这就是"断言必须能红"的用处：
  //     夹具没生效属于**静默失败**（页面看起来完全正常），只有数值断言能发现。
  get_stats: () =>
    variantOf("get_stats") === "empty"
      ? {
          total: 0,
          cards_dir: "C:\\vault\\认知卡片",
          mastered_count: 0,
          learning_count: 0,
          due_today_count: 0,
          added_7d_count: 0,
        }
      : {
          total: 41,
          cards_dir: "C:\\vault\\认知卡片",
          mastered_count: 9,
          learning_count: 32,
          due_today_count: 4,
          added_7d_count: 6,
        },
  // 变体 `list_cards:empty` → 强制空库，用于**真正验证空态**（否则 cards 页的
  // 「暂无卡片」分支永远不渲染，等于这段界面从没被看过）。
  // 空库开关：`get_stats:empty` 时卡片列表也空（否则"卡片有、统计 0"不是空库）
  list_cards: () =>
    variantOf("list_cards") === "empty" || variantOf("get_stats") === "empty" ? [] : CARDS,
  list_card_codes: () =>
    variantOf("list_cards") === "empty" || variantOf("get_stats") === "empty" ? [] : CARDS.map(card => card.code),
  // ★ 2026-10-22（master 清单第 6 条）：卡片页「学习概览」改成每日新增柱状图，
  //   数据源是这条新命令。桩**必须**在这里，否则 lab 里一走真 invoke 就整块报错。
  //   形状对齐 `vault_io::DailyNewDay`：{ date, label, count }。
  //   空库（`get_stats:empty`）⇒ 全是 0 —— 空库断言 `nonZeroNumbers == 0` 依赖它。
  card_daily_new: (args?: Record<string, unknown>) => {
    const span = Math.max(1, Math.min(90, Number(args?.days ?? 14)));
    const empty = variantOf("get_stats") === "empty" || variantOf("card_daily_new") === "empty";
    // 固定基准日：夹具必须是**确定性**的，用 Date.now() 会让同一张截图每天不一样，
    // 度量与像素对比都会漂。基准日取一个固定的过去日期，窗口往前推。
    const base = new Date(Date.UTC(2026, 9, 22));
    const out: Array<{ date: string; label: string; count: number }> = [];
    for (let i = span - 1; i >= 0; i--) {
      const d = new Date(base.getTime() - i * 86400000);
      const y = d.getUTCFullYear();
      const m = String(d.getUTCMonth() + 1).padStart(2, "0");
      const day = String(d.getUTCDate()).padStart(2, "0");
      // 造一点起伏但不是随机数：0,1,0,2,1,3,0,… 让柱状图看得出形状
      const shape = [0, 1, 0, 2, 1, 3, 0, 2, 4, 1, 0, 2, 3, 1, 2, 0];
      out.push({
        date: `${y}-${m}-${day}`,
        label: `${m}-${day}`,
        count: empty ? 0 : shape[(span - 1 - i) % shape.length],
      });
    }
    return out;
  },
  // ★ 形状来源：src-tauri/src/vault_io.rs:498 `get_card`
  //   返回 { name, path, frontmatter:{...}, body }（正文已是去前言行的纯文本）。
  //   踩坑（第 10 次形状不符）：此前直接返回 CARDS[0]（CardRow）——
  //   没有 frontmatter 也没有 body → `Object.entries(detail.frontmatter)` 抛
  //   TypeError，详情面板整块显示「详情加载失败」。而这条路径**只有点开一张卡才会走到**，
  //   所以 lab 一直没采到它（Cycle 22 才用 `?labsel=.card-cell` 打通）。
  //   frontmatter 的字段名照抄真实卡片（见 knowledge-vault/认知卡片/*.md 的前言）：
  //   title/type/status/score/confidence/weight/auto/verified/created/updated/session/…
  get_card: (args?: Record<string, unknown>) => {
    const p = String(args?.cardPath ?? CARDS[0].path);
    const c = CARDS.find((x) => x.path === p) ?? CARDS[0];
    // ★ 2026-11-14：保存过的卡片优先（lab 里的"真存了"）
    const saved = SAVED.get(p);
    return {
      name: c.name,
      path: c.path,
      frontmatter: {
        title: saved?.title ?? c.title,
        type: "note",
        status: c.status,
        // ★ 2026-09-27：不再有 score（体系已下线）
        confidence: 0.4,
        weight: 1.0,
        auto: true,
        verified: false,
        created: "2026-09-07",
        updated: "2026-09-07",
        session: "kmp-auto",
        source: "ocr",
        verdict: "未知",
        evidence_text: "0Securityandquality60Gotofil",
        evidence_source: "ocr",
        ts: 1788788525958,
        relations: [{ to: "card-2", kind: "link", weight: 0.9 }],
        bbox: "(740,216,285,206)",
        window_label: "GitHub - rust-lang/rust: Empowering everyone to build reliable and efficient software.",
      },
      // ★ 2026-11-14：正文改成**与真实卡片同构**的版式 ——
      //   结构照 `src-tauri/src/card_writer.rs` 写出来的卡片：
      //     # 标题 → > **关键词** → > **一句话结论** → 说明段
      //       → ## 要点 → > 原文引用 → ![圈选截图] → > 记录于 → <details>机器信息</details>
      //   之前这里是一段假正文（`## 适用边界` + 重复段落），详情面板的新版式
      //   （结论块 → 说明 → 要点+图 → 制作时间）在 lab 里根本量不出来。
      body:
        saved?.body ??
        `# ${saved?.title ?? c.title}\n\n` +
        `> **关键词**：${(c.keywords ?? []).join(" · ")}\n\n` +
        `> **一句话结论**：${c.lead}\n\n` +
        "这一条讲清它在哪里成立、在哪里会失效。所谓边界，指的是当数据规模、" +
        "并发程度或所有权关系发生变化时，原来的结论是否还站得住。\n\n" +
        "换句话说，它描述的是**当前这个规模下**的结论，而不是一条无条件的定律。\n\n" +
        "## 要点\n\n" +
        "- 平台是什么\n- 核心用途\n- 与网页版的区别\n\n" +
        `> 原文引用：${c.title}\n\n` +
        (c.image ? `![圈选截图](${c.image})\n\n` : "") +
        "> 记录于 2026-09-07 11:25\n\n" +
        "---\n" +
        "<details>\n<summary>机器信息（溯源 / 判读原词 / 双链）</summary>\n\n" +
        "- 时间戳 ts：`1788788525958`\n\n" +
        "关联双链（best-effort）：（暂无关联）\n\n" +
        "</details>\n\n" +
        "<!-- KMP 自动写卡；请人工复核证据与判读是否相符。 -->",
    };
  },
  // ★ 2026-11-14（卡片编辑）：保存卡片。
  //   形状照抄后端 `vault_io::card_save(card_path, title, body)`。
  //   lab 没有真文件 ⇒ 存进内存表 `SAVED`，让"保存 → 重新拉卡"这条链路能跑通。
  card_save: (args?: Record<string, unknown>) => {
    const p = String(args?.cardPath ?? "");
    const title = String(args?.title ?? "");
    const body = String(args?.body ?? "");
    if (!p) throw new Error("card_save: 缺 cardPath");
    if (!title.trim()) throw new Error("card_save: 标题不能为空");
    SAVED.set(p, { title: title.trim(), body });
    return { ok: true, path: p, title: title.trim(), body_chars: body.length };
  },
  // ★ 2026-11-13（卡片墙）：卡片正文里的图是**相对路径**，WebView 里是裂图，
  //   后端用 `card_asset_data_url` 转成 data URL。lab 里没有真实的 _assets 目录，
  //   所以这里返回一张**占位图**（深色底 + 相对路径文字）——
  //   版式（封面比例、裁切、留白）能量到，但不会假装那是用户的截图。
  card_asset_data_url: (args?: Record<string, unknown>) => {
    const rel = String(args?.rel ?? "");
    const svg =
      `<svg xmlns="http://www.w3.org/2000/svg" width="412" height="205">` +
      `<rect width="412" height="205" fill="#0f172a"/>` +
      `<text x="206" y="98" fill="#7fe3dd" font-size="15" text-anchor="middle" ` +
      `font-family="sans-serif">${rel || "(no image)"}</text>` +
      `<text x="206" y="124" fill="#64748b" font-size="12" text-anchor="middle" ` +
      `font-family="sans-serif">lab 占位图</text></svg>`;
    return "data:image/svg+xml;base64," + btoa(unescape(encodeURIComponent(svg)));
  },
  // ★ 形状来源：src-tauri/src/scheduler.rs:25 `DueCard`
  //   { card_path, name, due_ms, stability, difficulty }
  //   踩坑（第 8 次形状不符）：此前返回 CardRow，缺 due_ms →
  //   页面算 `Math.floor((Date.now() - undefined)/DAY)` = NaN →
  //   复习页直接显示「card-1 — 今天过期 NaN 天」。
  //   scheduler.rs:35 `ForgetCandidate` { card_path, name, last_recall_ms, days_since }
  //   同类：缺 days_since → 「last_recall 距今=undefined天」。
  get_due_today_cmd: () =>
    CARDS.slice(0, 4).map((c, i) => ({
      card_path: c.path,
      name: c.name,
      due_ms: NOW_MS - (i + 1) * 86400000,
      stability: [3.2, 8.5, 1.4, 12.0][i % 4],
      difficulty: [5.1, 3.3, 6.8, 2.9][i % 4],
    })),
  run_forget_check: () =>
    // ★ 场景开关（Cycle 32）：后端 D3 的做法是**把临时 Vault 里的 epsilon.md 改名隐藏**
    //   （selftest.rs:187-200），于是 run_forget_check 自然返回空 —— 不是"伪造一个空数组"。
    //   夹具照此语义：置标志位 → 返回 []。可观察效果与后端一致。
    FORGET_OFF.on
      ? []
      : CARDS.slice(4, 7).map((c, i) => ({
          card_path: c.path,
          name: c.name,
          last_recall_ms: NOW_MS - (46 + i * 9) * 86400000,
          days_since: 46 + i * 9,
        })),
  // 后端同名字段（selftest.rs:187）。夹具只需支持 forget-off / forget-on 两条。
  review_selftest_scenario: (args?: Record<string, unknown>) => {
    const cmd = String(args?.command ?? "");
    if (cmd === "forget-off") FORGET_OFF.on = true;
    else if (cmd === "forget-on") FORGET_OFF.on = false;
    return null;
  },
  // ★ 2026-09-27：**`get_weak_cards` 夹具已删除**。
  //   它对应的后端命令随薄弱体系整体下线（`weak_panel.rs` → `card_index.rs`，
  //   只保留索引能力）。夹具留着会让 lab 采到"一个不存在的命令的界面"——
  //   比没有夹具更糟：图看着正常，测的是空气。
  //
  // ★ 形状来源：src-tauri/src/rec.rs `Recommendation`
  //   { name, path, priority: f32, reasons: Vec<String> }
  //
  //   2026-09-27 变更：删掉 `score`（分数体系下线）；候选集从"薄弱卡"改为
  //   **全部未掌握卡**（与"其他内容全都可以在复习里再次学习"一致）。
  //   reasons 也换成人话（"已 N 天未复习" / "被 N 张卡依赖"），
  //   不再有"严重度:54"这种把打分公式摆给用户看的文案。
  // 变体 `get_recommendations:empty` → 无建议项（`rec-empty` 空态）。
  get_recommendations: () =>
    (variantOf("get_recommendations") === "empty"
      ? []
      : CARDS.filter((c) => c.status !== "已掌握")
    ).map((c, i) => ({
      name: c.name,
      path: c.path,
      priority: [40.0, 23.5, 10.0, 2.0][i % 4],
      reasons: [
        ["从未复习过", "被 3 张卡依赖"],
        ["已 26 天未复习", "被 2 张卡依赖"],
        ["已 6 天未复习"],
        ["今天复习过", "尚未人工复核"],
      ][i % 4],
    })),
  // ★ 形状来源：src-tauri/src/relations.rs:18
  //   `Relation { name: String, #[serde(rename = "type")] type: String }`
  //   → JSON 是 **`[{name, type}]` 数组**（该命令返回 `Vec<Relation>`）。
  //   踩坑（第 14 次形状不符）：此前 `get_relations: () => RELATIONS` 返回的是**图谱结构**
  //   `{nodes, edges}` → 页面 `raw.map` 抛 TypeError → 界面显示「展开失败：raw.map is not a function」。
  //   ⚠️ 这条路径**此前从未被采集过**：`main:relations` 只截到「— 请选择卡 —」，
  //      而 `selftest-p5` 走的是**自检种子分支**（`isPhase5Selftest()` 为真时改用合成邻接，
  //      根本不碰 get_relations）—— 于是"选卡 → 展开 → 类型标签"这段界面**一直没被看过**，
  //      夹具错了两端都不知道。Cycle 38 补了 `main:relations-expanded` 才照出来
  //      （`brokenText` 守卫当场报警，这正是它存在的意义）。
  //   四种类型都列出来，是为了让**标签映射的四个分支都被渲染到**。
  get_relations: () => [
    { name: "借用检查器", type: "related" },
    { name: "生命周期标注", type: "support" },
    { name: "闭包捕获语义", type: "prerequisite" },
    { name: "智能指针 Box", type: "rebut" },
  ],
  graph_get: () => RELATIONS,
  // 2026-09-23：图谱载荷不再含 body_md（实测占载荷 90% 且三镜都不用）——
  // 夹具必须跟着改，否则"夹具与契约不符"会又一次在两端都不知道的情况下发生。
  graph_node_body: (args?: Record<string, unknown>) => {
    const id = Number(args && args.id);
    const hit = GRAPH_NODES.find((x) => x.id === id);
    return hit ? `# ${hit.title}\n\n正文占位。` : "";
  },
  graph_meta_save: () => ({ ok: true }),
  graph_save_body: () => ({ ok: true }),
  graph_rename: () => ({ ok: true }),
 // （2026-11-12）：图谱工具栏第 4 颗「相似连线」与桥卡相关的三条命令。
  // 夹具里全部给"成功但没内容"的形状 —— 目的是让界面**能走到每条分支**，
  // 而不是在 lab 里假装真有一个模型（真模型只在真机上验）。
  // `uncovered`（2026-12-07 · i18n P0-B4 的 C 兜底）：中文词表覆盖不到的关键词数。
  // 夹具里给 0 —— 这不是"假装没缺口"，而是**不让 lab 每次点相似连线都弹一条告警**。
  // 想验那条提示的样式/换行（8 语种都要看），临时改成非 0（如 3）即可。
  keyword_embed_status: () => ({ ready: true, model: "lab", keywords: 0, cards: 0, threshold: 0.7, uncovered: 0 }),
  keyword_embed_ensure: () => ({ total: 0, added: 0, skipped: 0, failed: 0, elapsed_ms: 0 }),
  bridge_create: () => ({ id: 999001, created: true }),
  bridge_card_info: () => ({ id: 999001, code: "0001000c", title: "滑移系统 与 滑移方向 的联系" }),
  graph_suggestions: () => [
    { from: "1", to: "4", kind: "link", status: "suggested", weight: 0.6 },
    { from: "2", to: "5", kind: "support", status: "suggested", weight: 0.5 },
  ],
  edge_add: () => ({ ok: true }),
  edge_update_weight: () => ({ ok: true }),
  edge_confirm: () => ({ ok: true }),
  edge_reject: () => ({ ok: true }),
  edge_remove: () => ({ ok: true }),
  // 变体 `get_settings:missing` → 去掉 `judge_vision_enabled`，用来**真正验证 U35 护栏**：
  //   没有这个变体，"缺值时界面不撒谎"这条分支永远不会被渲染（等于从没被看过）。
  get_settings: () => {
    if (variantOf("get_settings") === "missing") {
      const o: Record<string, unknown> = { ...SETTINGS };
      delete o.judge_vision_enabled;
      return o;
    }
    return SETTINGS;
  },
  update_settings: () => ({ ok: true }),
  test_provider_connection: () => ({ ok: true, detail: "连接正常（夹具）" }),
  // ★ 形状来源：src-tauri/src/recall.rs:45 `RecallResult` / :32 `RecallHit`
  //   RecallResult { hits, total_candidates, semantic_available, degraded }
  //   RecallHit  { file, title, score, basis:Vec<String>, semantic_sim, keyword_hits:Vec<String>,
  //                same_window, time_gap_min }
  //   踩坑（第 11 次形状不符）：此前**根本没有这个夹具** → invoke 返回 null →
  //   页面 `.hits` 抛 TypeError → 召回页显示「检索失败」。而它只在**输入关键词后**才走到，
  //   所以一直没被采到（Cycle 23 用 `?labinput=` 打通）。
  query_recall: (args?: Record<string, unknown>) => {
    // ★ 检索面与分词**逐条对齐后端**（Cycle 29）：
    //   ① 检索面 = hay_text(card) = title + verdict + evidence + window_label
    //      （src-tauri/src/recall.rs:157）。此前夹具只搜 title + name，
    //      比真实库窄 —— 于是"数组/依赖"这类正文词恒 0 命中。
    //   ② 分词 = recall.rs:114 tokenize：ASCII 取**长度 ≥2 的词**（小写），
    //      CJK 取**相邻二字**（bigram），孤立单字单独成词。
    //      简化成"整串 includes"会把多词查询当成一个词，恒搜不到。
    //   踩坑（Cycle 28 修，29 补口径）：上一版对任何 query 都返回 3 条，
    //   把"无匹配"空态整个屏蔽掉；改成"按关键词过滤"后又矫枉过正 ——
    //   只搜 title，把多命中场景也一起屏蔽掉了。
    //
    // ★ **未实现**的两条命中路径（后端有、夹具没有），登记为已知局限：
    //   · 语义命中：需要嵌入模型（页面本身就显示"语义召回降级"，故不影响页面真相）；
    //   · 时间窗命中：near_time = |query.ts − card.ts| ≤ 30min。夹具没有真实采集时间，
    //     硬造一个"30 分钟内"的卡会把"无匹配"空态**永久堵死**（phase1 有一条断言在等它）。
    //     故 all cards 的 ts 都远早于查询时刻，时间窗恒不命中。
    const qtext = `${args?.evidence ?? ""} ${args?.verdict ?? ""}`;
    const toks = Array.from(new Set(recallTokens(qtext))).slice(0, 5);
    const khOf = (c: (typeof RECALL_REGISTRY)[number]) => {
      const h = recallHay(c);
      return toks.filter((t) => h.includes(t));
    };
    const matched = toks.length
      ? RECALL_REGISTRY.map((c) => ({ c, kh: khOf(c) })).filter((x) => x.kh.length > 0)
      : [];
    // basis 三变体是**刻意构造的 UI 分支覆盖**（让「来源链路」这一行把不同组合都渲染出来），
    // 不是后端行为模拟。★ 但它必须与 `semantic_available` **自洽**（Cycle 29）：
    //   降级时后端不可能产出 semantic 命中，而夹具却渲染出
    //   「来源链路：semantic + keyword」徽章 + 同屏「语义召回降级」横幅
    //   —— 一张**自相矛盾**的截图，比少覆盖一个分支更糟（会误导后续判读）。
    //   ⚠️ 已知局限：`semantic_available: true` 那一态（无降级横幅 + semantic 徽章）
    //      在 lab 中**未覆盖** —— 需要"按路由切换夹具状态"的机制，登记待做。
    // 变体 `query_recall:semantic` → **语义可用态**：不降级、basis 里出现 semantic。
    // C28 时我为了让夹具自洽（降级时不该有 semantic 徽章），把 semantic 变体整个去掉了
    // —— 自洽是对的，但代价是这一态**再也没被采到过**。现在用变体参数把它补回来：
    // 「语义可用」与「语义降级」是两个真实状态，两张图都要有。
    const semanticAvailable = variantOf("query_recall") === "semantic";
    const BASIS: string[][] = semanticAvailable
      ? [["keyword"], ["semantic", "keyword"], ["keyword", "time"], ["semantic"]]
      : [["keyword"], ["keyword", "time"], ["time"], ["keyword"]];
    return {
      hits: matched.slice(0, 4).map((x, i) => ({
        file: x.c.file,
        title: x.c.title,
        score: [0.82, 0.64, 0.41, 0.3][i % 4],
        basis: BASIS[i % 4],
        semantic_sim: BASIS[i % 4].includes("semantic") ? 0.71 : null,
        keyword_hits: x.kh,
        same_window: BASIS[i % 4].includes("time") && i === 1,
        time_gap_min: BASIS[i % 4].includes("time") && i === 1 ? 12 : null,
      })),
      total_candidates: RECALL_REGISTRY.length,
      semantic_available: semanticAvailable,
      degraded: semanticAvailable ? "" : "语义召回降级（未配置嵌入模型），已回退关键词 + 时间",
    };
  },
  // ★ 形状来源：src-tauri/src/review_cmd.rs:104 `serde_json::json!({...})`
  //   含 card_path / name / rating / score_before / score_after。
  //   踩坑（第 12 次形状不符）：此前返回 `{ ok: true }` → 页面的 toast 显示
  //   「已记录：card-5 → mastered（score undefined→undefined）」。
  //   这条 toast 只在**点过评分按钮之后**出现，所以也是本轮才采到。
  // ★ 形状来源：src-tauri/src/review_cmd.rs `review_card` / `card_set_mastered`
  //   { name, path, rating, status_before, status_after, mastered, code, updated }
  //
  //   2026-09-27 变更：**不再是 score_before/score_after**（分数体系下线），
  //   改为 status_before/status_after —— 快评按钮现在写的是**掌握状态**。
  //   夹具不改的话，`Review.ts` 读 `r.status_after` 会拿到 undefined，
  //   界面表现为"点了按钮状态没变"，而原因在夹具 —— 又是一次"夹具骗人"。
  review_card: (args?: Record<string, unknown>) => {
    const p = String(args?.cardPath ?? "");
    const c = CARDS.find((x) => x.path === p) ?? CARDS[0];
    const rating = String(args?.rating ?? "mastered");
    const before = c.status === "已掌握" ? "已掌握" : "了解中";
    const after = rating === "mastered" ? "已掌握" : rating === "learning" ? "了解中" : before;
    return {
      card_path: c.path,
      name: c.name,
      rating,
      status_before: before,
      status_after: after,
      mastered: after === "已掌握",
      code: c.code,
      updated: "2026-09-27",
    };
  },
  // ★ 2026-09-27 批 B1：新增两个指标命令的夹具。
  //   不垫的话未知命令走 `null` 兜底 → 前端 `t.total` 抛错 → 趋势图整块显示"未获取"，
  //   于是"有数据时长什么样"这条路径在 lab 里**永远看不到**。
  //   变体 `stats_review_trend:empty` → 空趋势（验证"不画假曲线"的空态）。
  stats_review_trend: () =>
    variantOf("stats_review_trend") === "empty" || variantOf("get_stats") === "empty"
      ? { counts: [0, 0, 0, 0, 0, 0, 0], labels: ["09-21", "09-22", "09-23", "09-24", "09-25", "09-26", "09-27"], total: 0 }
      : {
          counts: [2, 0, 5, 1, 3, 0, 4],
          labels: ["09-21", "09-22", "09-23", "09-24", "09-25", "09-26", "09-27"],
          total: 15,
        },
  stats_streak: () =>
    variantOf("stats_streak") === "empty" || variantOf("get_stats") === "empty"
      ? { days: 0, active_today: false, week: [false, false, false, false, false, false, false] }
      : { days: 4, active_today: true, week: [true, false, true, true, true, false, true] },
  // ★ 2026-09-27 批 A3：`card_set_mastered` 是「已掌握」的**唯一语义化入口**
  //   （仪表盘 / 卡片列表 / 复习页都调它）。lab 不垫这个夹具的话，
  //   未知命令会走 `null` 兜底 —— 界面"看起来成功了"，实际什么都没发生，
  //   于是"点已掌握"这条路径在 lab 里**永远测不出问题**。
  //   形状与 review_card 一致（同一份 apply_rating 出口）。
  card_set_mastered: (args?: Record<string, unknown>) => {
    const p = String(args?.cardPath ?? "");
    const c = CARDS.find((x) => x.path === p) ?? CARDS[0];
    const want = Boolean(args?.mastered);
    const before = c.status === "已掌握" ? "已掌握" : "了解中";
    const after = want ? "已掌握" : "了解中";
    return {
      card_path: c.path,
      name: c.name,
      rating: want ? "mastered" : "learning",
      status_before: before,
      status_after: after,
      mastered: want,
      code: c.code,
      updated: "2026-09-27",
    };
  },
  // ★ 形状来源：src-tauri/src/fsrs.rs:118 `fsrs_rate_card` → `FsrsRating`
  //   { card_path, quality, new_pass_count, new_fail_count, new_stability, new_difficulty, new_due_ms }
  //   踩坑（第 13 次形状不符）：此前返回 `{ ok: true }` → 前端 `undefined.toFixed(...)` 抛错
  //   → FSRS 五档评分整条路径不可用（而页面上只表现为"评分失败"的 toast）。
  //   **这次不是我自己发现的** —— Cycle 27 打通"读回自检结果"后，
  //   应用自己的 review 自检报出 `A2=false`（`A2_detail` 里带出了那句 TypeError）才暴露。
  //   这正是把自检变成可读数据的目的：**它比我写的度量更懂它自己的业务断言**。
  fsrs_rate_card: (args?: Record<string, unknown>) => {
    const p = String(args?.cardPath ?? "");
    const c = CARDS.find((x) => x.path === p) ?? CARDS[0];
    const q = Number(args?.quality ?? 3);
    return {
      card_path: c.path,
      quality: q,
      new_pass_count: q >= 3 ? 3 : 0,
      new_fail_count: q >= 3 ? 0 : 2,
      new_stability: q >= 3 ? 12.5 : 2.5,
      new_difficulty: q >= 3 ? 4.1 : 7.3,
      new_due_ms: NOW_MS + (q >= 3 ? 7 : 1) * 86400000,
    };
  },
  // ★ Cycle 41：`summary`/`body_md` 原来是字面量 `"摘要"` / `"正文"` —— **占位串**。
  //   界面本身没问题，但截图里看着像半成品（我自己就先误判了一次）。
  //   夹具的职责是"给出与真库同形同质的数据"，占位串会让人分不清
  //   "这是产品缺陷"还是"这是夹具偷懒"。
  knowledge_get: () => ({
    id: 1,
    // ★ 2026-10-22：原来是字面量 `"00010000"`，与 `CARDS[0].code`（`"10000000"`）**对不上**。
    //   后果：面板窗点「已存为知识卡」→ `openCardDetailByCode` 拿这个 code 去
    //   `list_cards` 里找 → 一条也匹配不上 → **静默 return null**（日志只有一行
    //   "未在卡片列表中找到"），看起来就是"点了没反应"。
    //   真机不会这样（两处 code 都来自 frontmatter），所以这纯粹是夹具自相矛盾；
    //   但它会让「面板窗能打开卡片」这条通路在 lab 里**永远测不到**。
    code: CARDS[0].code,
    title: CARDS[0].title,
    summary: "把「所有权」压缩成一句可复述的话：值在同一时刻只归一个所有者，离开作用域即释放。",
    body_md: "## 适用边界\n\n- 成立：单线程内的所有权转移与借用。\n- 失效：跨线程共享时还需 Send / Sync。\n\n## 一个反例\n\n`Rc<T>` 可共享但**不是** Send —— 它只解决单线程内的共享。",
  }),
  knowledge_has_children: () => false,
  knowledge_set_flags: () => ({ ok: true }),
  knowledge_delete: () => ({ ok: true }),
  // ★ 2026-10-22：`code` 原为字面量 `"00010000"` —— 与 `CARDS[0].code` 对不上，
  //   同一处自相矛盾：召回命中项点开要按 code 经 `list_cards` 解析路径，
  //   code 不对就**静默打不开**（不报错、不弹任何提示）。
  kmp_search_fts: () => [{ id: 1, code: CARDS[0].code, title: CARDS[0].title, snippet: "…命中片段…" }],
  kmp_rebuild_index: () => "扫描卡片 41 · 新建 0 · 更新 0 · 补写编号 0（夹具）",
  export_knowledge: () => ({ ok: true }),
  // 第 37 轮：桩**必须给出图**。
  //   `panel.ts::attachShot` 在取不到图时走 `catch → note.remove()` —— **把整条移除**。
  //   桩里没有这个命令 ⇒ invoke 抛错 ⇒ selection 条在 lab 里被**整条删掉**
  //   （真机有截图，不会）⇒ 于是"带截图的那一条"永远采不到。
  //   图按**真实量级**（320x140 浅灰底 + 模拟文字行），不是 1x1 ——
  //   否则 `.sel-shot { max-height: 220px }` 的表现与真机完全不同。
  selection_screenshot: () =>
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAUAAAACMCAIAAACCr+eGAAABxElEQVR42u3cMQqAIACGUe9/AMdmD+La3EESZ4cgPICE5oM3xD9K3yaGu1RgUcERgIABAQMCBgEDAgYEDAgYBAwIGBAwCLiTz+vlgEDAgIABAYOAAQEDAgYBCxgEDAgYEDAIGBAwIGBAwCBgYL2A45Ee/bfRuPMoYKNRwAI2GgUsYKNRwEajgAVsNApYwEajgAVsNArYaBSwm1jgJpaAQcCAgAEBg4CdEQgYEDAgYBAwIGBAwCBgAYOAAQEDAgYBAwIGBAwIGAQMCBgQMAjYu9DGzUYB+w+MAhaw0ShgARuNAhawUcACNhoFLGCjUcACNhoFLGCjgN3EAgQMAhYwCBgQMCBgEDAgYEDAgIBBwICAAQGDgAUMAgYEDAgYBAwIGBAwIGAQMCBg4KuAvSRsnGcUsICNAhaw0ShgARuNAhawUcACFrBRwAI2GgUsYKNRwAI2CthNLEDAgIBBwAIGAQMCBgQMAgYEDAgYEDAIGBAwIGAQsIBBwICAgdEBexfCOGoUoYCNAhawgI0CFrDRKGABGwWMgI0CFrCAjQIWsNEoYAEbBYybWPDPgAEBAwIGBAwCBgQMCBgQMAgYEDAgYBAwML0G45uc9yrIzNQAAAAASUVORK5CYII=",
  conversation_recent: () => [
    { session_id: 1, root_knowledge_id: 1, root_title: CARDS[0].title, last_msg_at: 1789911459965, msg_count: 5, last_content: "这条讲得清楚" },
    { session_id: 2, root_knowledge_id: 2, root_title: CARDS[1].title, last_msg_at: 1789825059965, msg_count: 2, last_content: "还是不太懂" },
  ],
  // 前置项 #0（A，2026-09-22）：**三条 role 都要有**。
  // panel.ts 的 `restoreRecentSession()` 按 role 分三路渲染：
  //   user          → 用户气泡（已去掉 `Q · ` 前缀，与实时路径 `ask()` 一致）
  //   selection     → 「已圈选 · N 字」标注条（真读到用户选中文本）
  //   selection_ctx → 「未读到选中文本 · 按上下文 N 字讲解」标注条（①' 回退档）
  // 两条 selection 分支必须各渲染一次，否则 `pushSelectionNote` 在 lab 里永远跑不到
  // —— 这正是执行规范 §0.5 验收第 6 条要的东西。
  // ★ 形状来源：src-tauri/src/conversation.rs 的 `MsgRow`
  //   （role 取值见其 struct 注释；ref_knowledge_id 为 null 时不走卡片链路）。
  conversation_history: () =>
    variantOf("conversation_history") === "heavy" ? HEAVY_HISTORY : [
    { role: "selection", content: "对正交晶系：a≠b≠c，α=β=γ=90°。", ref_knowledge_id: null, suggestions: "", created_at: 1789911459965 },
    { role: "assistant", content: "**结论**：正交晶系的特征是三个晶轴两两垂直、长度互不相等。", ref_knowledge_id: 1, suggestions: "", created_at: 1789911465965 },
    { role: "selection_ctx", content: "对正交晶系：a≠b≠c，α=β=γ=90°。六方晶系则是 a=b≠c、α=β=90°、γ=120°。", ref_knowledge_id: null, suggestions: "", created_at: 1789911470000 },
    { role: "assistant", content: "**结论**：上面那段的后半句讲的是六方晶系。", ref_knowledge_id: 1, suggestions: "", created_at: 1789911480000 },
    { role: "user", content: "那和单斜晶系的区别呢？", ref_knowledge_id: null, suggestions: "", created_at: 1789911490000 },
  ],
  // ★ 2026-10-22 已删除 `learn_due` / `learn_got` / `learn_random` / `learn_review` /
  //   `learn_sequential` / `learn_starred` 六个桩，随 `src-tauri/src/learn.rs` 一起下线。
  //   原注释保留作史料：形状来源是 `learn.rs:16 LearnItem`
  //   { id, code, title, summary, got, starred, path_label, depth }，
  //   踩坑（第 7 次形状不符）：曾返回 CARDS（CardRow），字段名全不对 → 学习页整列渲染成
  //   undefined 而页面不报错、度量也看不出（0 溢出 / 0 小热区）。这也是 `brokenText`
  //   守卫的直接起因 —— 那个守卫仍然保留，它守的是"结构漏到界面上"，与学习页无关。
  //   删除它们是安全的：`mock-core.ts` 的未知命令兜底（`LIST_LIKE`）会把 `learn_*`
  //   归为"返回空数组"，但既然前端已无任何调用方，这条路径根本不会被走到。
  // ── 运行事件（黑匣子）──────────────────────────────────────────────
  // ★ 形状来源：src-tauri/src/evt.rs
  //   events_recent(limit) -> Vec<RuntimeEvt>，RuntimeEvt{id,ts,stage,event_type,ok,ms,detail}
  //   events_group()       -> Vec<(String,i64)>   （JSON 是二元组**数组**，不是对象！）
  //   events_export()      -> Result<String,String>（返回导出文件路径**字符串**，不是 {ok}）
  //   实测踩坑：此前把 events_group 写成 `{ "capture.done": 12 }` 对象，
  //   而页面 `groups.slice(0,8)` 在对象上没有 slice → 设置页日志区直接显示
  //   「加载日志失败：TypeError: groups.slice is not a function」。
  //   这条错在真机不会出现（后端返回数组），属**夹具形状不符**（本项第 5 次）。
  //   纪律：新增/修改夹具前，先读对应 Rust 命令的签名与返回结构，不要凭页面用法反推。
  events_recent: () => [
    { id: 3, ts: 1789911465965, stage: "judge", event_type: "judge_ok", ok: true, ms: 812, detail: "" },
    { id: 2, ts: 1789911460965, stage: "probe", event_type: "probe_ready", ok: true, ms: 240, detail: "" },
    { id: 1, ts: 1789911459965, stage: "capture", event_type: "capture_done", ok: false, ms: 1180, detail: "已取消" },
  ],
  events_group: () => [
    ["capture:capture_fail", 3],
    ["judge:parse_error", 2],
  ],
  events_export: () => "C:\\Users\\me\\AppData\\Local\\kmp\\kmp-events-20260921.txt",
  phase0_log: () => ({ ok: true }),
  judge_abort: () => ({ ok: true }),
  popup_close: () => ({ ok: true }),
};

// 未提供夹具、但名字明显是"取列表"的命令 → 返回空数组，避免页面 .length 崩掉
const LIST_LIKE = /^(list_|get_.*s$|learn_|events_)/;

// ── 调用记录（lab-only，C27）──────────────────────────────────────────────
//
// 为什么需要：前端有 7 套**自检**（`phase0-ui-selftest` 等事件触发），
// 它们的结论是通过 `invoke("xxx_selftest_result", payload)` 回填给 Rust 的。
// 而无头环境里 Rust 不在场，桩把这句 invoke 丢掉了 ——
// 于是"自检到底有没有跑、报了什么"**根本无法读取**，
// 也就无法在重构（如拆分 main.ts 里那 ~970 行自检代码）之后验证它仍然工作。
//
// 这里把每次 invoke 的**命令名与参数**都记下来，并暴露 `window.__labInvokeLog`，
// 由度量台读进 metrics（见 measure.ts 的 ⑫）。这样"自检结果"就成了可断言的数据。
type LabCall = { cmd: string; args: unknown };
const CALLS: LabCall[] = [];
declare global {
  interface Window {
    __labInvokeLog?: () => LabCall[];
  }
}
if (typeof window !== "undefined") {
  window.__labInvokeLog = () => CALLS;
}

export function invoke<T>(cmd: Cmd, _args?: Record<string, unknown>): Promise<T> {
  CALLS.push({ cmd, args: _args });

  // ★ 通用变体 `:throw`（Cycle 39）：让该命令**抛错**，用来渲染各页的错误分支。
  //
  //   为什么做成**通用**而不是逐个夹具加：触发条件就是"这个命令失败了"，与命令本身无关
  //   —— 通用实现只要几行，而且**以后新增的页面自动获得覆盖能力**。
  //
  //   为什么值得做：错误分支此前**从未被渲染过** —— 错误条默认 `hidden`，
  //   不进 `vis`（度量台只统计可见元素），于是"错误文案泄漏实现细节 / 对比度不达标 /
  //   按钮太小"这类问题一律看不见。与 C37/C38 补的空态、语义可用态是同一件事。
  if (variantOf(cmd) === "throw") {
    return new Promise<T>((_res, rej) => {
      window.setTimeout(() => rej(new Error(`lab 注入失败：${cmd}`)), 0);
    });
  }

  const f = FIXTURES[cmd];
  const val: unknown = f
    ? (f as (a?: Record<string, unknown>) => unknown)(_args)
    : (LIST_LIKE.test(cmd) ? [] : null);
  // ★ 用**宏任务**（setTimeout 0）解析，而不是 `async` 函数的微任务（Cycle 32）：
  //   真实 Tauri 的 invoke 走 IPC，**至少跨一个任务**，所以页面在数据到达前
  //   一定会先画出骨架/加载态。用微任务解析的话 `await invoke()` 在**同一个任务**里
  //   就恢复了 → `renderSkeleton()` 刚画上就被 `host.textContent = ""` 清掉，
  //   **骨架这一态在 lab 里根本观察不到**（review 自检 C3 `skel present=false` 就是因此）。
  //   这同时让所有页面的加载态时序更接近真机。
  //   setTimeout 用的是 lab 已垫过的那份（会推进虚拟时钟），确定性不受影响。
  return new Promise<T>((resolve) => {
    window.setTimeout(() => resolve(val as T), 0);
  });
}

export function isTauri(): boolean {
  return true;
}

export function convertFileSrc(p: string): string {
  return p;
}
