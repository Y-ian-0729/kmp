// KMP 前端共享类型
//
// 为什么集中到这里：`CardRow` 曾在 5 个页面里各写一份**逐字节相同**的定义
// （CardList / Dashboard / Debug / Relations / Review）。后端改一个字段就要改 5 处，
// 漏一处就是**静默的类型漂移** —— TS 只在编译期生效，运行时不会有任何提示。
// 现收敛为唯一来源：增删字段只改这里。

/**
 * 卡片掌握状态 —— **只有两个值**。
 *
 * ★ 2026-09-27（用户拍板：删除薄弱、去掉 score、只留「已掌握」）：
 *   历史上这里出现过 5 个字面值（了解中 / 已懂 / 已掌握 / 薄弱 / 待复习），
 *   而前端判「已掌握」、后端写「已懂」⇒ **用户点过掌握的卡永远不算掌握**。
 *   现在后端在 `list_cards` 出口就归一（`vault_io::normalize_status`），
 *   前端可以直接全等比较，不必再猜历史写法。
 */
export type CardStatus = '了解中' | '已掌握';

/** `list_cards` 返回的一行卡片元信息。 */
export interface CardRow {
  name: string;
  path: string;
  title: string;
  /** 桥接键（frontmatter `code`）：`knowledge.id` → 卡片路径的唯一可靠依据 */
  code: string;
  /** 归一后的掌握状态（了解中 / 已掌握） */
  status: CardStatus | string;
  /** 上次复习日（`YYYY-MM-DD`；缺字段为 `"—"`） */
  last_review: string;
  /** 下次复习日（`YYYY-MM-DD`；缺字段为 `"—"`）。★ 2026-09-27 新增：网格上"下次复习"要的就是它 */
  due: string;
  mtime_ms: number;
  // 学习区批1：三键的另两键 + 来源标记。后端字段名必须逐字一致。
  //   缺字段返回空串（与 `code` 同口径），不是 null/undefined：
  //   前端按空串判空，避免 `?.` 到处都是。
  /** 文档位置键（`sha1(docId|blockPath|range|normalizedText)`）；仅学习区卡有，老卡为空串 */
  anchor: string;
  /** 内容键（`sha1(normalize(内容))`）；所有卡都应有，老卡由迁移补 */
  text_key: string;
  /** 来源：`"study"`（点读）/ `"capture"`（圈选/追问等既有链路）/ 空串（老卡，由批9 归并口径处理） */
  origin: string;
  // ── 卡片区摘要层（2026-11-13，纯增量）────────────────────────────────────
  // 为什么加：卡片列表此前只能显示「标题 + 卡片编号 + 时间」，而卡片**正文**里
  // 的一句话结论 / 关键词 / 要点一直都在文件里（正文已在后端读进内存，只是被丢掉了）。
  // 口径见后端 `card_excerpt.rs`（与 `CardDetail.ts` 的 `splitCardBody` 同一套规则）。
  /**
   * 一句话结论（详情面板里那个青色块的同一句）。
   *
   * 空串 = 这张卡确实取不到结论（老卡 / 手写卡）—— 前端按空处理，**不编内容**。
   */
  lead: string;
  /** 关键词数组（frontmatter 与正文两处合并去重；后端已去重） */
  keywords: string[];
  /** 正文「要点」段的条目数（列表卡只显示「N 要点」，不显示要点内容） */
  points: number;
  /** 正文里有没有内嵌图片（圈选截图） */
  has_image: boolean;
  /**
   * 图谱家族 —— 卡片区按它上色，**与图谱同一套颜色语言**：
   * · `"subject"` 学科卡 → 青绿
   * · `"multi"` 多关键词卡（≥2 个关键词）→ 紫
   * · `"single"` 单关键词卡 → 橙
   * · `"bridge"` 桥卡（图谱里是边不是节点）→ 紫这一族
   * · `"study"` 点读卡（学习区链路，图谱里不出现）→ 蓝
   */
  kind: string;
  /** 卡片创建日（`YYYY-MM-DD`；缺字段为空串）。故事轨道按它挑"今天捕获的卡"。 */
  created: string;
  /** 正文里第一张图的**相对路径**（`_assets/xxx.png`；无图为空串）。
   *  前端需再经 `card_asset_data_url` 转成 data URL 才能显示（相对路径在 WebView 里是裂图）。 */
  image: string;
  // ── 语言卡专有两键（2026-12-10，纯增量）──────────────────────────────────
  // 只有 `origin === 'lang'` 的行才有值，知识卡上恒为空串/undefined。
  // 为什么塞进同一个 `CardRow` 而不是另立一个类型：语言卡在卡片区里要跟知识卡
  // 共用**同一套**筛选、搜索、批量删、右键菜单，多一个类型就得在每个环节分叉一次。
  /**
   * 语言卡的三档形态（后端 frontmatter `kind`）：`"word"` / `"sentence"` / `"passage"`。
   *
   * ⚠ 与 `CardRow.kind` 不是一回事：那个是**图谱家族**（配色用），这个是**语言卡形态**
   *   （决定卡面怎么画、子分类筛哪一格）。语言卡上 `kind` 恒为 `"lang"`。
   */
  lang_kind?: string;
  /**
   * 拼好的音标行（"英 /ˈwɜːd/　美 /ˈwɝːd/"；句子卡与长文卡为空串）。
   *
   * 为什么后端拼好而不是前端拼：`Phonetic` 的英美同音降级（相同只显示一次）
   * 已经在 `lang::store::row_excerpt` 里做过一遍，前端再拼一遍就是第二个真源。
   */
  lang_phonetic?: string;
}

/** `get_stats` 返回结构（与后端 `vault_io::StatsSnapshot` 字段逐字对齐）。 */
export interface Stats {
  /** **不含**点读卡的卡数（批9「防冲垮」口径；与 `vault_io::count_stats` ① 逐字对齐） */
  total: number;
  /**
   * 点读卡（`origin=study`）数 —— 批9 新增。
   *
   * 为什么必须有它：`total` 把点读卡排除在外后，用户会觉得「我的卡怎么少了」。
   * 把它单列出来，界面上就能写清楚「总卡数 528（另有 3 张点读卡）」——
   * 数字没丢，只是分了栏。
   */
  study_count: number;
  cards_dir: string;
  /** `status == 已掌握` 的卡数 = 用户点过「已掌握」的数量 */
  mastered_count: number;
  /** 未掌握卡数（= total - mastered_count）；「复习」Tab 要覆盖到这些卡 */
  learning_count: number;
  due_today_count: number;
  added_7d_count: number;
}

/**
 * `ExplainCard` 返回体（Rust `study::explain::ExplainCard`，camelCase 序列化）。
 *
 * ⚠ 2026-10-11 订正（审计整改 B4-(b)）：原来这句点名 `study_explain`。该命令
 *   已随批1b（`abd0f36`）删除，**现役的返回者是 `study_region_explain`**
 *   （`study/explain.rs:888`，返回类型仍是本类型，见 `explain.rs:45`）。
 *   点名一个不存在的命令会让人去 grep 一个空结果 —— 故改为按**类型**称呼。
 *
 * ★ 批6（2026-09-28）：字段名必须与后端**逐字一致** —— 改这里 = 改契约。
 * 与 `ExplainCard.ts::ExplainCardInput`（前端渲染输入）**不是**同一个类型：
 * 前者是"记忆库里的卡长什么样"，后者是"卡片组件要什么字段"（含 unitKind / 图片路径），
 * 由批7 的阅读页把前者适配成后者。
 */
export interface ExplainCard {
  /** 体系主键（frontmatter `code`）。L1 命中时是**记忆库里那张卡**的 code。 */
  code: string;
  title: string;
  /**
   * 展开后的正文（markdown；公式按 `$...$` / `$$...$$` 包裹，由批5 的 KaTeX 渲染）。
   *
   * ★ 批8（2026-09-28）：它只承载**分层展开的 `detail` 段**（连续段落）；
   *   首屏那一句在 {@link short}。分层由**后端**切好，前端不自己切 ——
   *   两处各切一次迟早出现"卡片列表写 A、阅读页写 B"的静默分叉。
   */
  bodyMd: string;
  /**
   * 首屏**一句话**（批8 分层展开的 `short` 段）。
   *
   * 与记忆库里显示的那句、以及 frontmatter `verdict` 是**同一句**
   * （L3 = 生成时的一句话结论；L1 = frontmatter `verdict`，缺失时取正文首句）。
   */
  short: string;
  /**
   * 依据 / 导航目录（批8 的第三段「溯源行」）。
   *
   * L3 = 模型结构化块给的要点；L1 = 卡片正文 `## 要点` 区的条目。
   * 取不到就是空数组（老卡 / 手改卡本来就可能没有要点区）—— **不是错误**。
   */
  citations: string[];
  /**
   * 卡片种类。⚠ 批 1b：锚点种类（`term` / `formula` / `problem` / `sentence` …）
   * 已随点读链删除 ⇒ 现在只有两个生产者：区域卡 `"figure"`、追问卡 `"ask"`。
   */
  anchorKind: string;
  /**
   * 卡片来源：
   *   · `"l1"` = 复用记忆库既有卡（**没有**花模型调用）；
   *   · `"l3"` = 本次点读新生成；
   *   · `"ask"` = 本次追问新生成（批8）。
   */
  source: "l1" | "l3" | "ask" | string;
  /** 掌握状态（`了解中` / `已掌握`）。 */
  status: string;
  /** 下次复习日（`YYYY-MM-DD`）。**学习区卡默认空串** —— 不写 `due` 行 ⇒ 不进复习队列。 */
  due: string;
  /**
   * 图片来源（批 S4-7）：点中的是**图片区域**时，这里是磁盘上那块图的绝对路径
   * （内容寻址后的副本，`study_root()/media/<sha1>.<ext>`）；无图时为 `null`。
   *
   * ⚠ 批 1b：文本点读链（`StudyUnitDto`）已删 ⇒ 它现在只由**区域卡**
   *   （`study_region_explain` 的裁剪落盘）产出。
   */
  imagePath?: string | null;
  /**
   * 这张卡在去重体系里的**位置键**（重构步骤 4）。
   *
   * 区域/套索卡的 `anchor`（`sha1(doc|page|region:...)` 或 `...|poly:...`），由**后端**算好回传。
   * 前端套索出卡后把它回填进侧车 `lassos[].cardAnchor` ——
   * 前端**绝不自算**这个键（两套哈希实现一旦漂移，"下次点同一处又生成一张卡"，且不报错）。
   */
  anchor?: string | null;
}

/**
 * `study_ask` 返回体（Rust `study::explain::AskReply`，camelCase 序列化）。
 *
 * ★ 批8：追问的上下文是**用户正看着的那张卡**（`code`），不是原文区间 ——
 * 所以入参是 `code`，产物是一张 `source = "ask"` 的新卡。
 */
export interface AskReply {
  /** 用户问的那句（原样回显，前端据此渲染「问」气泡）。 */
  question: string;
  /** 回答卡（本次新生成）。 */
  card: ExplainCard;
}

/**
 * `study_docs_list` / `study_doc_import*` 的条目（Rust `study::StudyDocEntry`）。
 *
 * `builtin` = 内置样例（随应用生成）而非用户导入 —— 列表页据此分组，
 * 避免用户以为"这些是他自己传的"。
 */
export interface StudyDocEntry {
  name: string;
  path: string;
  /**
   * 这份文档的**标识**（40 位十六进制串）。书架分组、手写批注、OCR 缓存、
   * 回收站全都按它索引 —— **不是** `path`。
   *
   * ⚠ 为什么必须有它（2026-11-13 修 bug 时加的）：阅读页地址是
   *   `#/study/read?doc=<路径>`，前端手里只有路径。以前书架视图拿 `path`
   *   去查按这个键存的登记簿 —— 永远查不到 ⇒ 书永远显示在「未分组」，
   *   拖进分组也当没拖（从书架 v4 起就是坏的）。线上形状是 `docKey`。
   */
  docKey: string;
  format: string;
  bytes: number;
  builtin: boolean;
  /**
   * 已缓存的页面位图页数（= 这本"打开就能用"的页数）。Rust 侧同名字段 `pages_cached`。
   *
   * ⚠ **线上是 `pagesCached`**：Rust 那边 `StudyDocEntry` 带
   *   `#[serde(rename_all = "camelCase")]`。写成 `pages_cached` **tsc 不报错**，
   *   运行时只是 `undefined` ⇒ 卡片**永远**显示"尚未制作"（实测踩过）。
   *   Rust 侧有 serde 断言钉住这串。
   *
   * ⚠ 刻意**不**带"原生有没有文字层"：那个判据要跑 `pdf_extract`（699 页约 1 s），
   *   而清单每次进学习区都会拉 ⇒ 会把列表拖慢。扫描件属性改由加工时写进
   *   清单文件（`pages_cache::Manifest::scanned`），那一次开销在后台线程里。
   */
  pagesCached: number;
  /**
   * 这份文档**一共多少页**（0 = 还没起过加工任务，页数未知）。线上 `totalPages`。
   *
   * 为什么需要它：盘上的 jpg 张数推不出总页数 ——「699 页做了 300 页」与
   * 「300 页做完了」在文件系统里长得一模一样，不看这个只能打开 PDF 解析整本。
   */
  totalPages: number;
  /**
   * 整本加工**做完**了没有（清单文件里的结论，重启后仍然有效）。线上 `prepComplete`。
   *
   * master 的裁决是「加工未完成不许打开」⇒ 那个闸门必须跨进程存活。
   * **看不到清单时 Rust 一律返回 `false`** ⇒ 前端不许把未知当完成。
   */
  prepComplete: boolean;
  /**
   * 首次上架时间（unix 毫秒，`0` = 书架还没记过这本书）。
   *
   * 书架「按导入时间排序」用。导入时后端会顺手补一条记录，
   * 所以新导入的书立刻就有值，不用等用户打开一次。
   */
  createdAt: number;
  /**
   * 读到过**最远**的那一页（1 基，`0` = 没读过）。进度条画的就是它。
   *
   * 与 `lastReadPage` 是两个问题：读了 300 页、翻回第 5 页退出，
   * 进度条不该退回 0.6%，但下次应该从第 5 页接着看。
   */
  readPages: number;
  /**
   * 阅读百分比（0~100 的**整数**，后端算好给前端）。
   *
   * 为什么由后端算：`totalPages` 可能为 0（没清单），前端各自处理除零
   * 迟早出现「书架写 0%、阅读页写 NaN」。后端在 total 为 0 时一律给 0。
   */
  readPercent: number;
  /** 最后阅读时间（unix 毫秒，`0` = 从未读过）。书架「按最后阅读时间排序」用。 */
  lastReadAt: number;
  /** **最后停在哪一页**（1 基，`0` = 没读过）。下次打开跳这里。 */
  lastReadPage: number;
  /**
   * **自定义封面**那张图在 `media` 目录里的绝对路径，空串 = 没设过（2026-11-17）。
   *
   * ⚠ 它只是**线索**：真正显示前必须走 `studyMediaDataUrl(path)` ——
   *   那个命令会校验路径确实在 `media` 目录内（挡住手改 json 指到系统目录）。
   *   为什么不在这里直接给 data URL：清单是每次刷新书架都全量重发的，
   *   28 本书各带一张 30KB 的 base64 就是 840KB 要在 IPC 里搬一遍，
   *   而绝大多数书用的是「自动生成」。
   */
  coverFile: string;
}

/**
 * 书架数据（Rust `study::shelf::ShelfData`，落盘 `study-shelf.json`）。
 *
 * 与 `StudyDocEntry` 的关系：`StudyDocEntry` 是**一次列表**（每本书摊开 5 个字段，
 * 方便排序/筛选），这里是**整份台账**（含空分组）。两者读的是同一份数据，
 * 只是面向的问题不同 —— 列表页两样都要。
 *
 * ⚠ 字段名是线上契约（Rust 侧 `rename_all = "camelCase"`），
 *   改这里要同步改 `study/shelf.rs` 和它的 `shelf_wire_shape_is_pinned`。
 */
export interface ShelfData {
  /** schema 版本号（后端据此迁移，前端不解释）。 */
  schema: number;
  /** 用户自建分组，**数组顺序即展示顺序**（拖动排序就是重排它）。 */
  groups: ShelfGroup[];
  /** 每本书的动态数据，键是 `docKey`（内容哈希，不是文件名）。 */
  entries: Record<string, ShelfEntry>;
}

/** 一个用户自建分组。 */
export interface ShelfGroup {
  /** `g` + 序号，创建时分配，**永不复用**。 */
  id: string;
  name: string;
}

/** 一本书在书架上的动态数据。 */
export interface ShelfEntry {
  /** 所属分组 id；`null` = 未分组（删分组时退回这里，**不删书**）。 */
  groupId: string | null;
  /** 首次上架时间（unix 毫秒）。 */
  createdAt: number;
  /** 读到过最远的那一页（1 基），单调不减。 */
  readPages: number;
  /** 最后停在哪一页（1 基）。 */
  lastReadPage: number;
  /** 最后阅读时间（unix 毫秒，`0` = 从未读过）。 */
  lastReadAt: number;
  /**
   * 页内偏移（0~1 比例）。2026-11-13 起（L2 位置记忆）。
   *
   * 分页文档 = 相对当前页高度；连续滚动文档（md/网页/纯文本/电子书）
   * = 相对整篇高度。用**比例**不用像素：换窗口大小、换缩放倍率后仍然有效。
   */
  readOffset?: number;
  /** 段落锚点（纯文本片段，≤160 字符）。找不到页码时靠它在正文里定位。 */
  readAnchor?: string;
  /** 上次的缩放倍率；`0` = 没记过。 */
  readZoom?: number;
  /** 上次用的工具：`view` / `pen` / `eraser` / `lasso`；空串 = 没记过。 */
  readTool?: string;
  /** 上次的笔色（`#rrggbb`）；空串 = 没记过。 */
  readInkColor?: string;
  /**
   * 标签（2026-11-14 起，批 5-B）。老存档没有这个键 ⇒ 可能是 `undefined`，
   * 读的时候一律 `?? []`，不要假设它一定是数组。
   *
   * 与 `groupId` 不是一回事：分组是**唯一归属**（一本书只在一个组里，书架按组分段），
   * 标签是**多维标记**（同一本可以既是「期末」又是「错题」）。
   */
  tags?: string[];
  /**
   * **自定义封面**那张图在 `media` 目录里的绝对路径，空串 = 没设过（2026-11-17）。
   *
   * 老存档没有这个键 ⇒ `undefined`，读的时候一律 `?? ''`。
   * 显示前必须走 `studyMediaDataUrl(path)`（那个命令会校验路径在 `media` 内）。
   */
  coverFile?: string;
}

/**
 * 一份文档的完整路条（Rust `study::shelf::ReadingPos`）。
 *
 * 与 `ShelfEntry` 的分工：`ShelfEntry` 是**整份书架台账**里的一行（列表要用的），
 * 这个只给**打开阅读页**时用，多带了 `offset`/`anchor`/`zoom` 这些列表不需要的字段。
 * 后端分成两条命令，就是为了让书架列表的线上形状保持不变。
 */
export interface ReadingPos {
  /** 最后停在哪一页（1 基，`0` = 没页码或没读过）。 */
  page: number;
  /** 读到过最远的那一页（1 基）。 */
  farthest: number;
  /** 页内偏移（0~1 比例）。 */
  offset: number;
  /** 段落锚点（≤160 字符，空串 = 没有）。 */
  anchor: string;
  /** 缩放倍率（`0` = 没记过）。 */
  zoom: number;
  /** 上次的工具（`view`/`pen`/`eraser`/`lasso`；空串 = 没记过）。 */
  tool: string;
  /** 上次的笔色（`#rrggbb`；空串 = 没记过）。 */
  inkColor: string;
  /** 最后阅读时间（unix 毫秒，`0` = 从未读过）。 */
  lastReadAt: number;
}

/**
 * 回收站里的一条记录（Rust `study::trash::TrashEntry`）。
 *
 * 删除 = 移进回收站，恢复时把 `groupId` / 阅读位置**一并还回去** ——
 * 只把文件搬回来而丢掉分组与进度，那叫"恢复了一半"。
 *
 * ⚠ 字段名是线上契约（Rust 侧 `rename_all = "camelCase"`），
 *   改这里要同步改 `study/trash.rs` 和它的 `trash_entry_wire_shape_is_pinned`。
 */
export interface TrashEntry {
  /** 记录 id（`t<毫秒>-<序号>`）。 */
  id: string;
  /** 原文件名（不含目录）。 */
  name: string;
  /** 原完整路径。恢复时优先放回原目录。 */
  originalPath: string;
  /** 文件字节数（删除那一刻量到的）。 */
  bytes: number;
  /** 删除时间（unix 毫秒）。 */
  deletedAt: number;
  /** 文件体在回收站目录下的名字（前端不用它，排障时看日志用）。 */
  fileName: string;
  /** 删除前的书架键。 */
  docKey: string;
  /** 删除前的导入时间（unix 毫秒）。恢复时原样还回去，否则按导入时间排序会乱。 */
  createdAt: number;
  /** 删除前所在分组；`null` = 未分组。 */
  groupId: string | null;
  /** 删除前读到过的页码（进度条）。 */
  readPages: number;
  /** 删除前停在的页码（续读位置）。 */
  lastReadPage: number;
  /** 删除前的最后阅读时间（unix 毫秒，`0` = 从未读过）。 */
  lastReadAt: number;
}

/**
 * 一条书签（批 2-C）。
 *
 * 线上契约在 Rust 侧 `study/bookmark.rs::Bookmark`（`rename_all = "camelCase"`），
 * 改这里要同步改那边，并跑 `study::bookmark::tests::wire_shape_is_pinned`。
 *
 * 坐标口径与 `ShelfEntry` 的 `readOffset` / `readAnchor` **完全一致**：
 *   · 分页文档（PDF / Word / 幻灯片）：`page` 是第几页，`offset` 是页内比例；
 *   · 连续滚动文档（md / 网页 / 纯文本 / 电子书）：`page` 恒为 `0`，
 *     靠整篇 `offset` + 段落 `anchor` 找回。
 * 刻意共用一套坐标，因为"跳回书签"和"跳回上次读到哪"本质是同一件事。
 */
export interface Bookmark {
  /** 记录 id（`b<毫秒>`，同毫秒撞两次时加 `_2`）。 */
  id: string;
  /**
   * 用户起的名字。空串 = 还没起名，**显示名由前端按位置生成**
   * （"第 12 页" / "读到 63% 附近"）——不落盘，这样位置一变它就跟着变。
   */
  label: string;
  /** 第几页；`0` = 这份文档没有"页"这个概念。 */
  page: number;
  /** 页内比例（分页文档）或整篇比例（连续滚动文档），`0 ~ 1`。 */
  offset: number;
  /** 段落锚点（连续滚动文档用；分页文档为空串）。 */
  anchor: string;
  /** 加书签的时间（unix 毫秒）。 */
  createdAt: number;
}

/**
 * 一条正文搜索命中（批 3）。
 *
 * 线上契约在 Rust 侧 `study/search.rs::SearchHit`（`rename_all = "camelCase"`），
 * 改这里要同步改那边，并跑 `study::search::tests::study_search_wire_shape_is_pinned`。
 *
 * ⚠ `docPath` 与 `docKey` **两个都在**，不是冗余：
 *   · 打开阅读页要的是**路径**（`#/study/read?doc=<路径>`）；
 *   · `docKey` 是登记簿/书签/批注那套内容寻址键，用它能对回书架里的那一条。
 *   2026-11-13 那个「路径冒充文档键」的 bug 就是两者混用造成的。
 */
export interface SearchHit {
  /** 内容寻址键（sha1）。 */
  docKey: string;
  /** 文档路径（打开阅读页用）。 */
  docPath: string;
  /** 文件名（列表标题）。 */
  name: string;
  /** 第几页；`0` = 这份文档没有"页"，跳转请看 `anchor`。 */
  page: number;
  /** 给人看的摘要（两边可能带省略号）。 */
  snippet: string;
  /**
   * 给跳转用的**原文连续片段**（不带省略号）。
   * 前端拿它走 `nav/anchor.ts::findAnchorInDom` 找落点 —— 与位置记忆、书签同一套算法。
   */
  anchor: string;
  /** bm25 相关度（越小越相关；只用于排序，不展示）。 */
  score: number;
}

/** 一次搜索的结果信封。 */
export interface SearchOutcome {
  hits: SearchHit[];
  /** 耗时（毫秒）。如实展示 —— 它同时是"索引没建好会慢"的证据。 */
  tookMs: number;
  /** 命中总数（可能大于 `hits.length`，受 limit 截断）。 */
  total: number;
  /** 是否被 limit 截断。 */
  truncated: boolean;
  /**
   * 库里已建索引的文档数。
   * ⚠ 它是区分「一个都没搜到」与「压根还没建索引」的唯一依据 ——
   *   为 0 时界面必须说"还没建索引"，不许显示"没有找到"。
   */
  indexedDocs: number;
}

/** 一份文档的索引状态。 */
export interface SearchIndexStatus {
  docKey: string;
  /** 已索引的页数（`0` = 抽不出文字，例如没做过 OCR 的扫描件）。 */
  indexedPages: number;
  /** 建索引时间（unix 毫秒；`0` = 从没建过）。 */
  indexedAt: number;
  /** 文件改过（或从没建过）⇒ true。 */
  stale: boolean;
}

/** 一次建索引的结果。 */
export interface SearchIndexResult {
  docKey: string;
  /** 建进去的页数。 */
  pages: number;
  tookMs: number;
  /** true = 文件没变、跳过了重建。 */
  skipped: boolean;
}

