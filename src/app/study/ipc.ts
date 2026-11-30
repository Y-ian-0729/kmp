// KMP 学习区 · 后端命令薄封装（批3）
//
// 为什么单独一层：批3 的命令都带 `study_` 前缀，前端三处（阅读页 / 自检 / 证据脚本）
// 都要用。散着写 `invoke("study_doc_bytes", { path })` 会在改参数名时漏掉一两处，
// 而漏掉的那处**运行时才报错**。

import { invoke } from "@tauri-apps/api/core";
import type {
  AskReply,
  Bookmark,
  ExplainCard,
  ReadingPos,
  SearchIndexResult,
  SearchIndexStatus,
  SearchOutcome,
  ShelfData,
  StudyDocEntry,
  TrashEntry,
} from "../types";

/**
 * 文档格式（与 Rust `study::parse::DocFormat::as_str` 的取值一一对应）。
 *
 * ── 2026-11-12 格式扩展批：6 种 → 13 种 ───────────────────────────────
 * 起因：用户拖进一份 `.doc`，阅读页"一直显示转换中"。查下来根因在 Rust 侧
 * `detect_format` 的兜底分支：**认不出的扩展名一律当 `Txt`**，于是 `.doc`
 * 的 OLE2 二进制被 `<pre>` 原样吐成一屏乱码。批改后兜底改成 `Unknown`
 * （宁可明说"认不出"，也不假装能读），并补齐了下面这 7 个新类目。
 *
 * ⚠ 这张表是**前后端契约**：Rust 那边 `as_str()` 返回什么，这里就必须逐字
 *   一模一样。任何一边加了值另一边没跟上，症状都是"某类文件进去白屏"，
 *   而且 tsc 不会报错（`format` 是从 IPC 收进来的字符串）。
 *   兜底请用 `study/format-meta.ts::asDocFormat()`，不要直接 `as DocFormat`。
 */
export type DocFormat =
  | "pdf"
  | "docx"
  | "md"
  | "html"
  | "txt"
  | "image"
  /** Word 系非 docx：doc / dot / rtf / odt / ott / wps / wpt */
  | "word"
  /** 表格：xlsx / xlsm / ods / csv / tsv */
  | "sheet"
  /** 演示：pptx / pptm / odp / ops */
  | "slides"
  /** 源码：rs / ts / py / go / c / java / sql / css / sh ... */
  | "code"
  /** 电子书：epub */
  | "epub"
  /** 结构化数据：json / yaml / toml / ini / xml ... */
  | "data"
  /** 认不出（不再兜底成 txt —— 见上面的批注） */
  | "unknown";

/** 样例文档条目（Rust `study::SampleDoc`）。 */
export interface SampleDoc {
  name: string;
  path: string;
  format: DocFormat;
  /** 0 字节样例（判据4：渲染空态、不报错、不出现任何非空数字） */
  empty: boolean;
  /**
   * **辅助样例**（重构步骤 6）：只服务「HTML 套索分流」探针，**不参与片段命中率**
   * （它有 `$..$` 公式，渲染成 KaTeX 后 T_dom 里不再有那串字）。
   */
  aux: boolean;
}

/** 文档元数据（Rust `study::parse::DocMeta`）。 */
export interface DocMeta {
  format: DocFormat;
  bytes: number;
  pages: number | null;
  tables: number | null;
  images: number | null;
}

/**
 * 打开一份文档需要知道的一切（Rust `study::DocPrepInfo`）。**只读清单，不解文档**。
 *
 * ⚠ `scanned: boolean | null` 里的 `null` 是**真信息**（"没判过"），
 *   与 `false`（"判过，有文字层"）必须分开 —— 混用会让扫描件去建空文字层。
 */
export interface DocPrepInfo {
  format: DocFormat;
  /** 文件字节数（`std::fs::metadata`，不读内容）。 */
  bytes: number;
  /** 总页数；0 = 清单里没有（从没起过加工任务）。 */
  pages: number;
  scanned: boolean | null;
  /** 首页高宽比（高 ÷ 宽）；0 = 未知。 */
  aspect: number;
  pagesCached: number;
  prepComplete: boolean;
}

/** 幂等生成并返回 5 种格式样例 + 1 份 0 字节 txt。 */
export const studySampleDocs = () => invoke<SampleDoc[]>("study_sample_docs");

/** 文档原始字节。Rust 返回 `ipc::Response`（Raw）⇒ 这里拿到的是 ArrayBuffer。 */
export const studyDocBytes = (path: string) => invoke<ArrayBuffer>("study_doc_bytes", { path });

/** 文档元数据（判据2/3 的比对基准；也是阅读页判定格式的**唯一来源**）。 */
export const studyDocMeta = (path: string) => invoke<DocMeta>("study_doc_meta", { path });

/**
 * 打开一份文档**需要知道的一切**（Rust `study::DocPrepInfo`）。**只读清单，不解文档**。
 *
 * ── 为什么要有它（批 3 · 打开就是成品）──────────────────────────────────
 * 改建之前，打开链上有三件与本需求无关的重活，每次开书都重算：
 * `study_doc_meta`（`lopdf` 整本解析，真书 153–203 ms）、`study_doc_is_scan`
 * （`pdf_extract` 整本抽文字，699 页 ≈1 s，且只记忆"空"这一侧 ⇒ 有文字层的书
 * **每次**白跑）、以及原生文字层分支里的 `studyDocBytes`（读整本 75 MB）。
 * 这三件事的结论一生只需要算一次 —— 加工时已写进清单（`pages_cache::Manifest`），
 * 打开时读一个几十字节的 json。
 *
 * ⚠ `pages=0` / `scanned=null` / `prepComplete=false` 表示**清单里没有**（还没加工过），
 *   调用方必须回落到旧路径 —— **不许把"不知道"当"没有文字层"**（会去建空文字层）。
 */
export const studyDocPrep = (path: string) => invoke<DocPrepInfo>("study_doc_prep", { path });

/** 自检是否处于激活态（事件桥不投递时的轮询兜底）。 */
export const studySelftestActive = () => invoke<boolean>("study_selftest_active");

/** 前端渲染完成后回填给 Rust 做判定。 */
export const studyUiSelftestResult = (payload: unknown) =>
  invoke<void>("study_ui_selftest_result", { payload });

/**
 * 追问（批8）：**卡片即上下文**，`code` 是用户正看着的那张卡。
 *
 * 复用既有对话链（`conversation_*` 表）：问题卡 + 回答卡都挂到这张卡所在的会话下，
 * 产物是一张 `source = "ask"` 的新卡（**没有** `anchor` / `doc_ref`，不是学习区点读卡）。
 */
export const studyAsk = (code: string, question: string) =>
  invoke<AskReply>("study_ask", { code, question });

// ─────────────────────────────────────────────────────────────
// 批7 · 阅读页的数据出口（文档清单 / 导入）
// ─────────────────────────────────────────────────────────────

/** 学习区文档清单（用户导入的在前、内置样例在后）。 */
export const studyDocsList = () => invoke<StudyDocEntry[]>("study_docs_list");

/**
 * 从**字节**导入（`<input type="file">` 走这条：它拿不到真实路径）。
 *
 * 传 base64 而不是 `number[]`：Tauri v2 的 IPC 对字节数组会走 JSON 数字数组
 * （每字节一个 token），一份 2MB 的 PDF 会被放大成 ~8MB 的 JSON。
 */
export const studyDocImport = (fileName: string, dataB64: string) =>
  invoke<StudyDocEntry>("study_doc_import", { fileName, dataB64 });

/** 从**磁盘路径**导入（拖拽落下的 `File` 在 Tauri 里能拿到真实路径）。 */
export const studyDocImportPath = (src: string) =>
  invoke<StudyDocEntry>("study_doc_import_path", { src });

// ─────────────────────────────────────────────────────────────
// 学习区书架（2026-11-11 · B1）
//
// 数据落 `study-shelf.json`（Rust `study::shelf`），**不是** `settings.json`：
// 那是全局偏好，书架是每本书一条、随导入/删除增删的台账。
// 这里只做薄封装 —— 「什么时候读、什么时候写」的策略在 `shelf-store.ts`。
// ─────────────────────────────────────────────────────────────

/**
 * 整份书架（分组 + 每本书的分组/进度）。
 *
 * 为什么列表页还要单独拉一次：`StudyDocEntry` 里虽然有每本书的分组，
 * 但**空分组**只有在整份数据里才有 —— 用户新建了个还没装书的分组，
 * 光看列表根本不知道它存在。
 */
export const studyDocShelfGet = () => invoke<ShelfData>("study_doc_shelf_get");

/** 新建分组，返回新分组 id（`g1`/`g2`…，永不复用）。 */
export const studyDocGroupCreate = (name: string) =>
  invoke<string>("study_doc_group_create", { name });

/** 分组改名。 */
export const studyDocGroupRename = (groupId: string, name: string) =>
  invoke<void>("study_doc_group_rename", { groupId, name });

/** 删除分组，返回**退回未分组**的书数（一本书都不删）。 */
export const studyDocGroupDelete = (groupId: string) =>
  invoke<number>("study_doc_group_delete", { groupId });

/** 重排分组：传**全部**分组 id 的新顺序。 */
export const studyDocGroupOrder = (ids: string[]) =>
  invoke<void>("study_doc_group_order", { ids });

/**
 * 把书移到某分组（`groupId` 传 `null` = 移回未分组）。
 *
 * ⚠ 第一个参数是**路径**不是文档键（2026-11-13 改的口径）：后端自己换算，
 *   前端没有机会传错。改之前这里传键，而前端手里只有路径 ⇒ 每条命令都被
 *   后端「文档键含非法字符」退回，失败还只走 `console.warn` 不进日志，
 *   于是位置记忆、缩放倍率、分组拖拽三条从上线起就全是坏的。
 */
export const studyDocMove = (docPath: string, groupId: string | null) =>
  invoke<void>("study_doc_move", { docPath, groupId });

/**
 * **整个换掉一本书的标签**（2026-11-14 批 5-B）。
 *
 * 返回的是**后端收口之后**真正存下来的那份：空标签被丢掉、完全重复的只留一个、
 * 超长的被截到 16 字、超过 12 个的丢弃。前端必须拿返回值重画 ——
 * 否则界面显示的是用户输的那份，跟存档里那份不一样。
 */
export const studyDocTagsSet = (docPath: string, tags: string[]) =>
  invoke<string[]>("study_doc_tags_set", { docPath, tags });

/**
 * **全局标签清单**（`[标签, 用得几本]`，已按次数降序、同次数按名字升序排好）。
 *
 * 排序在后端做而不是前端做：两端各写一遍的话，同一份数据在两处的顺序会不一样，
 * 用户看着像「标签列表在跳」。
 */
export const studyDocTagsAll = () => invoke<[string, number][]>("study_doc_tags_all");

/**
 * 记录阅读位置（L2：2026-11-13 起可以带页内偏移 / 锚点 / 缩放 / 工具 / 笔色）。
 *
 * `page` = 现在停在哪一页；`farthest` = 读到过最远的一页。
 * **没有页码的文档（md/网页/纯文本/电子书）传 `page=0`** ——
 * 后端把 0 理解成"这份文档没有页码"，不会去抹掉已有的页码。
 * ⚠ **不要**在滚动事件里直接调 —— 走 `shelf-store.ts` 的 200 ms 合并写。
 */
export const studyDocReadPos = (
  docPath: string,
  page: number,
  farthest: number,
  extra: {
    offset?: number;
    anchor?: string;
    zoom?: number;
    tool?: string;
    inkColor?: string;
  } = {},
) =>
  invoke<void>("study_doc_read_pos", {
    docPath,
    page,
    farthest,
    offset: extra.offset ?? null,
    anchor: extra.anchor ?? null,
    zoom: extra.zoom ?? null,
    tool: extra.tool ?? null,
    inkColor: extra.inkColor ?? null,
  });

/**
 * 取一份文档的完整路条（**打开阅读页时调一次**）。
 *
 * 为什么不用 `studyDocShelfGet`：那个返回整个书架，列表用；
 * 打开一本只要它自己的路条，而且需要 `offset`/`anchor`/`zoom` 这些
 * 列表根本不带的字段。没有记录时返回全默认值（`page=0`/`zoom=0`），**不报错**。
 */
export const studyDocReadPosGet = (docPath: string) =>
  invoke<ReadingPos>("study_doc_read_pos_get", { docPath });

/**
 * 删除一份文档 —— **移进回收站**（2026-11-13 起；此前是直接抹掉）。
 *
 * `alsoOffline` = 是否连它的离线页面位图 / OCR 缓存一起清掉。
 * 返回 `{ freedPages, freedBytes }` 供界面报告"释放了多少"。
 *
 * ⚠ 2026-11-13 推翻了 2026-11-11「不建回收站、直接删」的决定：
 *   现在文件进了 `study-trash`，可以在设置页恢复。确认框文案仍要如实说清
 *   「可以在回收站找回」，不许再写"无法恢复"（见 `Study.ts::confirmDeleteDoc`）。
 *   但 `alsoOffline` 清掉的**离线页面缓存**是真没了 —— 那部分仍要写明。
 */
export const studyDocDelete = (docPath: string, alsoOffline: boolean) =>
  invoke<{ freedPages: number; freedBytes: number }>("study_doc_delete", {
    docPath,
    alsoOffline,
  });

// ── 回收站（2026-11-13 · 指令一百一十一 · 第 1 批 A）───────────────────
//
// ⚠ **永不自动清理**（master 2026-11-13 拍板）：超过 1 GB 只由界面提醒，
//   真删必须是用户在设置页亲口点的。这 5 条没有任何一条会被定时调用。

/** 回收站里的全部记录（最近的在前）。 */
export const studyTrashList = () => invoke<TrashEntry[]>("study_trash_list");

/** 恢复一条记录到原位置（撞名会改名，并在结果里如实说 `renamed`）。 */
export const studyTrashRestore = (id: string) =>
  invoke<{ path: string; renamed: boolean; shelfRestored: boolean }>(
    "study_trash_restore",
    { id },
  );

/** 彻底删除一条（**不可恢复**）。返回释放的字节数。 */
export const studyTrashPurge = (id: string) =>
  invoke<number>("study_trash_purge", { id });

/** 清空回收站（**不可恢复**）。 */
export const studyTrashEmpty = () =>
  invoke<{ count: number; freedBytes: number }>("study_trash_empty");

/** 回收站占多少字节（设置页用来判断要不要提醒"超过 1 GB 了"）。 */
export const studyTrashSize = () => invoke<number>("study_trash_size");

/**
 * 列出一份文档的全部书签（批 2-C）。
 *
 * ⚠ 第一个参数是**文档路径**不是文档键 —— 2026-11-13 那个「路径冒充文档键」
 *   的 bug 就是在这里踩出来的：登记簿按键（sha1）存，前端只有路径，
 *   后端 `validate_doc_key` 会把路径判成"含非法字符"直接拒。
 *   现在换算统一在后端做（`ocr::cache::doc_key`），前端一律给路径。
 */
export const studyBookmarkList = (docPath: string) =>
  invoke<Bookmark[]>("study_bookmark_list", { docPath });

/** 加一条书签。`label` 可以留空，显示名由前端按位置生成。 */
export const studyBookmarkAdd = (
  docPath: string,
  page: number,
  offset: number,
  anchor: string,
  label: string,
) => invoke<Bookmark>("study_bookmark_add", { docPath, page, offset, anchor, label });

/** 给一条书签改名。`label` 传空串 = 恢复自动命名。 */
export const studyBookmarkRename = (docPath: string, id: string, label: string) =>
  invoke<void>("study_bookmark_rename", { docPath, id, label });

/** 删一条书签。找不到时后端会报错，不静默成功。 */
export const studyBookmarkRemove = (docPath: string, id: string) =>
  invoke<void>("study_bookmark_remove", { docPath, id });


/**
 * 学习区标记「已掌握」（批10 · S10-1）。
 *
 * 只传 `code`（体系主键），路径由后端 `find_card_path_by_code` 反查 ——
 * 与 `studyJoinReview` 同口径：磁盘路径不该漏进 UI 层。
 */
export const studySetMastered = (code: string, mastered: boolean) =>
  invoke<unknown>("study_set_mastered", { code, mastered });
/**
 * 按 `code` 直取记忆库那张卡（批 9c-A · T1，**只读**）。
 *
 * 与 `studyRegionExplain` 的 L1 命中分支同口径：读的是**磁盘上的卡文件**，
 * 所以 `status` / `due` 与用户在记忆库里看到的一致。
 *
 * ⚠ 后端在**找不到卡文件**时**报错**、不返回空卡，错误串含固定标记
 *   `CARD_FILE_NOT_FOUND` —— 调用方必须 try/catch 并给明确提示，
 *   否则表现就是"点了没反应"。这张卡的文件**可能真的不在**：
 *   写卡被内容去重跳过时，落库已完成（`runs/study/_9_方案_圈选永久固定与区域菜单.md` §7-①）。
 * ⚠ 已知边界：按 code 取回的卡**没有预览图**（`imagePath` 恒为 `null`）。
 */
export const studyCardByCode = (code: string) =>
  invoke<ExplainCard>("study_card_by_code", { code });

/**
 * 按 `code` 取回那张卡的**完整详情**（与卡片区 `get_card` 逐字段相同）。
 *
 * ── 为什么除了 `studyCardByCode` 还要这一条（master m04873「一模一样」）──
 * `studyCardByCode` 返回 `ExplainCard`（标题 / 一句话 / 详解三段）—— 那是
 * **读书页出卡**的形状。卡片区那套详情组件吃的是 `get_card` 的四件套
 * （`name` / `path` / `frontmatter` / `body`）：只有拿到 `frontmatter` 与 `body`，
 * 才画得出类型标签、关键词、要点小图、制作时间。
 *
 * 若让前端自己"先 list_cards 捞 path 再调 get_card"，就多一跳、多一处可能对不上
 * （`list_cards` 只扫一层），而且前端不该为了打开一本书里的卡而知道卡目录怎么摆。
 * ⇒ 一条命令直接给同一份 JSON，两条路的输入完全一致 —— 这才是「一模一样」的数据层保证。
 *
 * ⚠ 找不到卡文件时报错（错误串含 `CARD_FILE_NOT_FOUND`），不是返回空卡。
 */
export const studyCardDetailByCode = (code: string) =>
  invoke<CardDetailShape>("study_card_detail_by_code", { code });

/**
 * `studyCardDetailByCode` 的返回形状 —— **与 `components/CardDetail.ts` 的
 * `CardDetailData` 逐字段相同**（后端实现就是直接调 `vault_io::get_card`）。
 *
 * 为什么不 import 那个 interface：`ipc.ts` 是数据层，`components/` 是视图层，
 * 让数据层反过来依赖视图层会让"哪些文件能互相 import"这条边界糊掉。
 * 两处字段名必须一致，靠后端同一个函数保证，不靠类型别名。
 */
export interface CardDetailShape {
  name: string;
  path: string;
  frontmatter: Record<string, unknown>;
  body: string;
}

/**
 * 某张卡下面**已经生成过的追问卡**（编号 + 标题，按产生顺序）。
 *
 * ── 为什么需要这条（前端算不出来）──────────────────────────────────────
 * 追问产物在库里是"挂在父卡下的一行"（`parent_id`），而卡片 `.md` 里
 * **没有**任何"我下面追问过什么"的字段 ⇒ 界面上要列追问标题，只能问后端。
 *
 * ── 口径 ──────────────────────────────────────────────────────────────
 * 只列**直接**下属（孙卡不列）、只列追问（`answer` / `question`），
 * 其它派生卡（概念卡等）不列。每层卡只看到"它自己的下一层"。
 *
 * ⚠ `code` 为空 ⇒ 后端**报错**（不是返回空清单）—— "这张卡没有追问"与
 *   "调用方拿错了 code" 必须能区分，否则前者的症状会掩盖后者的 bug。
 */
export const studyCardChildren = (code: string) =>
  invoke<{ code: string; title: string }[]>("study_card_children", { code });

/**
 * 点一块绘制块 → 解释卡（S4-7b）。
 *
 * ⚠ **`pagePngB64` 是整页原生分辨率 PNG**（裸 base64，**不含** `data:image/png;base64,` 前缀），
 * **不是**"裁好的那一块" —— Q1 之后裁剪收进 Rust（`study::region_crop`）。
 *
 * 为什么：区域图同时是 `formula_latex_cache` 的键（`sha1(裁剪字节)`）。
 * 若前端裁一份、后端再裁一份，字节必然不同 ⇒ 预转出来的缓存**永远命中不到**
 * ⇒ 表现只是"点了还是要联网"，不报错。整页递过来、后端裁，两条路才是同一份字节。
 *
 * ── `polygon`（重构步骤 4）────────────────────────────────────────────
 * 套索给的**多边形顶点**（页内比例 `[0,1]`）。后端据此**多边形抠图**（圈外 alpha=0）
 * 并算 `region_anchor_id_poly`；不传 / 顶点 < 3 ⇒ 后端退化走矩形（既有调用不变）。
 * ⚠ 顶点是**整页坐标**（不是相对 `x/y/w/h`）—— 外接矩形由后端自己算。
 *
 * ── 重构步骤 6 · HTML 路径的载荷（计划 §3.5b）──────────────────────────
 * `pagePngB64` / `htmlText` / `htmlImageB64` **三者必须恰好有一个**：
 *   · PDF / 图片 ⇒ `pagePngB64`（整页 PNG，后端多边形抠图）；
 *   · HTML 文字或公式 ⇒ `htmlText`（公式这里是 **LaTeX 源码**）；
 *   · HTML 图（含 SVG 转出的 PNG）⇒ `htmlImageB64`（裸 base64）。
 * 后端**校验**这条不变量：带零个或两个都**报错**（猜错会静默出一张内容不对的卡）。
 * 不需要的那两个显式传 `null`（而不是省略）—— 与后端 `Option` 对得上，也别让键名对账失明。
 */
export const studyRegionExplain = (
  docId: string,
  page: number,
  x: number,
  y: number,
  w: number,
  h: number,
  pagePngB64: string,
  polygon?: [number, number][] | null,
  htmlText?: string | null,
  htmlImageB64?: string | null,
) =>
  invoke<ExplainCard>("study_region_explain", {
    docId,
    page,
    x,
    y,
    w,
    h,
    // ⚠ 键名必须与后端参数名一致（`page_png_b64` → `pagePngB64`）。
    //   改成"整页"时后端改了参数名、前端漏改 ⇒ 运行时 `missing required key`，
    //   而 **tsc / eslint / 构建全绿**。本批就是靠 `tools/audit_invoke_keys.py` 抓到的。
    pagePngB64,
    // 后端参数名 `polygon`（单词，lowerCamelCase 后仍是 `polygon`）。
    polygon: polygon ?? null,
    // 后端参数名 `html_text` → `htmlText`；`html_image_b64` → `htmlImageB64`。
    htmlText: htmlText ?? null,
    htmlImageB64: htmlImageB64 ?? null,
  });

/**
 * 取一块裁剪图的 `data:` URL（重构步骤 5）。
 *
 * 区域卡 / 套索卡的 `imagePath` 指向 `study_root()/media/<sha1>.<ext>`（后端裁剪落盘）。
 * 前端要预览它就得把字节读成 `data:` URL —— 直接 `src=file://` 在 Tauri 的 webview 里
 * 取不到（且会绕过"只能读 media 目录"的越界校验）。
 *
 * ⚠ 键名必须是 `path`（与后端 `study_media_data_url(path: String)` 的 lowerCamelCase 一致）。
 *   写错**不报错**、只在运行时 `missing required key`（`audit_invoke_keys.py` 守它）。
 * ⚠ 文件不存在 / 路径越界时后端**报错**（不给空串）⇒ 调用方必须 try/catch 并退化，
 *   否则一个坏路径会把整张卡的渲染打断。
 */
export const studyMediaDataUrl = (path: string) => invoke<string>("study_media_data_url", { path });

/**
 * 把一张图的字节**写进** `study_root()/media/`，返回落盘后的绝对路径（批 9 · 2026-11-15）。
 *
 * 为什么需要它：阅读页的「插入图片」要能持久 —— 但批注 JSON 每次改动都要整份重写，
 * 把 2MB 的 base64 塞进去等于"每挪一下图就要写 2MB 盘"（`annot.rs` 的 `ImageBox`
 * 注释记着这条）。所以字节单独落盘，JSON 里只留路径。
 *
 * 为什么传 base64 而不是字节数组：Tauri v2 的 `Vec<u8>` 走 JSON 数字数组，
 * 2MB 会膨胀成约 8MB 的 `[137,80,78,71,...]` 文本（`ipc.ts:147-152` 当初就是
 * 因为这件事改成了 base64）。
 *
 * ⚠ 键名必须是 `dataB64`（后端参数是 `data_b64`，走 lowerCamelCase）。
 * ⚠ 后端有大小上限（24MiB）且**会验魔数**：不是图片就报错，不会顶着 `.png`
 *   的名字躺进 media 目录。⇒ 调用方必须 try/catch 并把原因转述给用户。
 */
export const studyMediaSaveImage = (dataB64: string) =>
  invoke<string>("study_media_save_image", { dataB64 });

/**
 * 把 md / html **正文里**的相对路径图片读成 `data:` URL（2026-11-13 · 方案A 配套）。
 *
 * 为什么需要它（和上面那条的分工）：正文里的 `![](图片.png)` 渲染出来是
 * `<img src="图片.png">`，相对路径的基准是应用自己的页面地址、不是文档所在目录
 * ⇒ webview 取不到，**必然**裂图（`render/flow.ts` 注释里登记的遗留项）。
 *
 * ⚠ 与 `studyMediaDataUrl` **不是**同一条口子，不能互相替代：
 *   `studyMediaDataUrl` 只认 `study_root()/media/` 里的图（解释卡预览图）；
 *   这条认的是**文档旁边**的原图，且限死"文档目录必须在样例目录/导入目录内"。
 *
 * ⚠ `relSrc` 要传**文档里写的那个串**（markdown-it 产出的形态，可能已百分号编码）。
 *   不要在前端先解码：后端统一解码、统一验越界，两边各解一遍会解两次。
 * ⚠ 键名 lowerCamelCase：`doc_path` → `docPath`、`rel_src` → `relSrc`。
 * ⚠ 任何失败后端都报错（不给空串）⇒ 调用方必须 try/catch 并退化成"这张图不显示"，
 *   绝不能让一个坏图把整篇文章的渲染打断。
 */
export const studyDocImageDataUrl = (docPath: string, relSrc: string) =>
  invoke<string>("study_doc_image_data_url", { docPath, relSrc });

/**
 * 读文档**同目录**的本地样式表（2026-11-13 · html 原生渲染配套）。
 *
 * 网页写成 `<link rel="stylesheet" href="style.css">` 时，这个相对路径的基准是
 * **应用自己的页面地址**、不是文档目录 ⇒ 画框里加载不到，网页看着还是"没装修"。
 * 后端读成文本，前端以 `<style>` 内联进画框。
 *
 * ⚠ 与上面两条的分工：这条只读**文本**（限 4 MiB、编码判定走后端那条
 *   UTF-8/GB18030 严格链），不是图片、也不会返回 data URL。
 * ⚠ `relSrc` 同样传文档里写的原串（可能已百分号编码），不要前端先解码。
 * ⚠ 任何失败后端都报错 ⇒ 调用方必须 try/catch 并退化成"这条样式表跳过"。
 */
export const studyDocAssetText = (docPath: string, relSrc: string) =>
  invoke<string>("study_doc_asset_text", { docPath, relSrc });

/**
 * 平板跨应用圈选 → 出卡（2026-10-20 · 第 4 步 4c；2026-10-21 改逐字流）。
 *
 * 递上去的是「截图在磁盘上的绝对路径」+「每一笔的像素坐标」；
 * 后端自己读图、算外框、交给学习区那条已经验证过的判读链出卡。
 *
 * ── 返回 `number` 而不是卡片数组（2026-10-21 改）─────────────────────
 * master 拍板「圈选后的体验要与电脑端一致」后，后端改成**接单 + 后台逐字流**：
 * 本命令只做校验并立刻返回「接了几块」，真正的判读结果通过会话小窗的
 * `popup-chunk` 逐字推送、`t03-knowledge-saved` 通知卡片已存。
 * ⇒ 调用方**不要**在这里等卡片，也**不要**据返回值判断"出了几张卡"。
 *
 * ⚠ 坐标是**截图像素**，不是页内比例 —— 换算由后端做（除以截图自身宽高）。
 *   前端如果先除一遍再传，就会除两次，卡片位置**静默错位**。
 * ⚠ 键名必须 lowerCamelCase：`screenshot_path` → `screenshotPath`、`strokes` 不变。
 *   （`tools/audit_invoke_keys.py` 守这条；写错 tsc/eslint/构建全绿，只在运行时炸。）
 */
export const captureRegionExplain = (
  screenshotPath: string,
  strokes: [number, number][][],
  /**
   * 截图**被切掉的顶部像素**（状态栏高度，物理像素；0 = 没裁）。
   *
   * ── 为什么要这个参数（2026-11-20 · 包3「永久落位」）────────────────────
   * 安卓截图是「内容区」，WebView 却铺满整屏 ⇒ 两者 y 原点差一个状态栏。
   * 后端要把这个值**加回**每个点的 y 之后再算比例，书页痕迹才不会整体上移
   * （平板实测差 98 物理像素 ≈ 43 CSS 像素）。
   *
   * ⚠ 它只影响「落痕迹」那条支路；裁卡片区域用的是截图自身坐标系，
   *   加不加都一样（截图就是它自己），所以后端只在 emit 几何时用它。
   *
   * 省略 = 0（桌面端没有这个概念，永远不传）。
   */
  contentTop = 0,
) =>
  invoke<number>("capture_region_explain", {
    screenshotPath,
    strokes,
    contentTop,
  });

// ── 扫描件判定（重构步骤 2′：由 `study_ocr_needed` 改名而来）──────────────
//
// 语义**没变**：答的是这份文档的**固有属性**（原生有没有文字层），
// 与"当前有没有缓存"无关。原来的名字会让人以为还有一条 OCR 链 —— 那条链
// 已在步骤 2′ 整条删除（见 `study/ocr/commands.rs` 文件头）。
//
// ⚠ 不要用"当前 T_ref 空不空"当门控：那个值会被缓存影响 ⇒ 下次打开这本书
//   会**再也不启动**（实测踩过）。门控只能依赖固有属性。
export const studyDocIsScan = (docId: string) => invoke<boolean>('study_doc_is_scan', { docId });

// ─────────────────────────────────────────────────────────────
// 「制作智能学习文档」的任务（批 J1/J2）
// ─────────────────────────────────────────────────────────────
//
// 状态放在**后端**：任务活着的时候，用户可能已经离开阅读页、甚至不在学习区，
// 而进度要显示在列表页的卡片上。前端组件一卸载状态就没了 ⇒ 必须存后端。
//
// ⚠ 重构步骤 2′：「制作智能学习文档」的**面板**已随 D11 删除（`ocr-job.ts` 整文件
//   删除）。**这段注释原本写的是「下面四个封装现在没有调用方」—— 那句话已经不成立了**
//   （C-桌面端-01 于 2026-10-02 02:5x 逐行核实并更正）：
//   `bitmap-job.ts`（「补齐离线数据」那条链）**正在调用它们四个**，
//   用来跟踪**页面位图**的制作进度 —— 不是原来那个 OCR「制作智能学习文档」任务，
//   但确实是活的调用方。
//   ⇒ 记录这件事是因为「僵尸陈述」和「僵尸条目」同源：
//   **注释会骗下一个来的人**，而它骗的方式是"让人以为可以放心删"。
//   真正没被接线的另有其人，见 Rust 侧 `study_orphan_command_tests` 的
//   `ALLOWED_ORPHAN`（`study_annot_list` / `study_doc_pages_cached`）。

export interface JobStateDto {
  doc_id: string;
  degree: 'fast' | 'standard' | 'thorough';
  /** 页区间（1-based 闭区间） */
  from: number;
  to: number;
  phase: 'running' | 'done' | 'cancelled' | 'failed';
  text_done: number;
  text_total: number;
  error: string | null;
  started_at: number;
  finished_at: number | null;
}

/** 启动任务。已存在运行中的同文档任务 ⇒ 后端**报错**（不静默替换）。 */
export const studyJobStart = (docId: string, degree: string, from: number, to: number) =>
  invoke<JobStateDto>('study_job_start', { docId, degree, from, to });

/** 读任务状态。`null` = 该文档没做过 / 本进程没跑过它。 */
export const studyJobStatus = (docId: string) =>
  invoke<JobStateDto | null>('study_job_status', { docId });

/**
 * 进度上报（**单分量**：已做完的页 / 总页数）。
 *
 * ⚠ 批 1b：锚点/点读链删除后，公式与图片两个视觉分量都没有生产者了 ⇒
 *   后端 `JobState` 只剩 `text_done` / `text_total`（见 `study/job.rs` 文件头）。
 */
export const studyJobUpdate = (docId: string, textDone: number) =>
  invoke<JobStateDto | null>('study_job_update', { docId, textDone });

/** 收尾。`cancelled` 记"用户取消"，`error` 非空记"失败"——三个终态必须分得开。 */
export const studyJobFinish = (docId: string, cancelled: boolean, error: string | null) =>
  invoke<JobStateDto | null>('study_job_finish', { docId, cancelled, error });

/**
 * 这份文档已冻结多少页**页面位图**（只读缓存目录）。
 *
 * ⚠ 重构步骤 2′：「制作」面板取消之后前端没有调用方了（位图由阅读页自动落盘）。
 *   后端命令仍在（本步的删除清单里没有它）⇒ 留着这层映射，只更新注释。
 */
export const studyDocPagesCached = (docId: string) =>
  invoke<number>('study_doc_pages_cached', { docId });

/**
 * 该文档的**离线数据体积**（Q3-a 的"预演"）。
 *
 * ⚠ 字段名必须与 Rust `study_ocr::commands::OfflineStats` 的 `rename_all = "camelCase"`
 *   逐字一致。写错**不报错**，只表现为 `undefined`（于是"占了 0 字节"看起来像真的）。
 */
export interface OfflineStatsDto {
  bitmapPages: number;
  bitmapBytes: number;
  ocrPages: number;
  ocrBytes: number;
}

/** 该文档的离线数据体积（只读，不改盘）。 */
export const studyOfflineStats = (docId: string) =>
  invoke<OfflineStatsDto>('study_offline_stats', { docId });

/**
 * 清掉该文档的离线数据（页面位图 + OCR 缓存），返回**实际释放**的量。
 *
 * ⚠ 调用方必须先展示过 `studyOfflineStats` 的结果（三段式：预演 → 报告 → 确认）。
 *   **卡片不会被删** —— 卡片是用户的知识资产，缓存只是派生数据。
 */
export const studyOfflineClear = (docId: string) =>
  invoke<OfflineStatsDto>('study_offline_clear', { docId });

/** 位图清单（Rust `study::PageBitmapList`）。 */
export interface PageBitmapList {
  /** 已缓存的页码（升序） */
  pages: number[];
  /** 页码最小的那一页的 页盒比例 = 高 ÷ 宽（`0` = 无缓存或读不出 ⇒ 调用方**必须**回落） */
  aspect: number;
}

/**
 * 这份文档**已有页面位图**的清单。
 *
 * ── 阅读页拿它做什么（P2 的核心）────────────────────────────────────────
 * 有位图的页可以直接显示图片 ⇒ **不必打开 pdf.js、不必读整个 PDF 字节**。
 * 逐页问"这一页有没有"是 N 次 IPC，所以后端一次给全清单。
 *
 * ── 为什么 `aspect` 只给**一份**，而不是每页一份（2026-09-30 改的口径）────
 * 旧形状是每页一份，后端为此要**逐页**调 `pages_cache::aspect_of` —— 而那条路
 * 每次都走 `doc_key`（重读文档前 1 MiB 再 sha1）。真机实测（699 页扫描书、
 * 已缓存 164 页）：清单要 **1640 ms（release）/ 5.1~6.9 s（debug）**，单页 **9.9 ms**；
 * 699 页全量缓存后外推 6.9 s / 19 s —— 而它在**每次打开文档的必经路径**上。
 * ⇒ 收成「页码数组 + 一份代表性比例（最小已缓存页）」。
 *
 * 一份够用的机理：比例**只用于占位**，`render/lazy.ts::paintImage` 画完会用
 * **真实像素**重新锁定页盒（估错了会自纠）；扫描书页页同尺寸；
 * 且旧代码在"该页无位图"时本来就用同一个 `fallbackAspect` 兜底。
 * 代价：页与页长宽比差异很大的文档，占位高度会在滚到时跳一下。
 */
export const studyPageBitmaps = (docId: string) =>
  invoke<PageBitmapList>('study_page_bitmaps', { docId });

/**
 * 取一页页面位图的 `data:` URL。
 *
 * ⚠ 后端在**这一页没有位图**时**报错**（而不是给一个空串）——
 *   空串会让 `<img>` 静默变成一张坏图（`naturalWidth === 0`），
 *   看起来像"这一页本来就是空白页"。所以调用方要 try/catch 并回落。
 */
export const studyPageBitmap = (docId: string, page: number) =>
  invoke<string>('study_page_bitmap', { docId, page });

/**
 * 取这本书**第 1 页的小缩略图**（书架封面「取首页」用，2026-11-17）。
 *
 * ── 为什么它和 `studyPageBitmap` 不合成一个函数 ──────────────────────────
 * 两者的**失败语义**不同：取阅读页位图失败是"异常情况"，抛错让调用方 catch；
 * 而取封面失败是**常态**（没做过加工的书、非 PDF、文件被删），所以后端
 * 把四种原因都塞进 `ok:false` 里一起返回，让界面能说清是哪一种。
 * 合成一个函数的话，调用方拿到 `null` 就分不清"还没加工"和"文件不在了"。
 */
export interface CoverThumb {
  ok: boolean;
  reason: 'ok' | 'doc_missing' | 'no_page' | 'read_failed' | 'decode_failed';
  message: string;
  data_url?: string;
  bytes?: number;
  width?: number;
  height?: number;
}

export const studyCoverThumb = (docId: string, maxSide?: number) =>
  invoke<CoverThumb>('study_cover_thumb', { docId, maxSide });

/**
 * 给一本书设**自定义封面**（2026-11-17 · master「自定义封面要切实实现」）。
 *
 * `dataB64` 收两种：完整 `data:image/png;base64,xxx` 或裸 base64
 * （`FileReader.readAsDataURL` 给的是前者，手写脚本常给后者）——
 * 与 `studyMediaSaveImage` 同一口径，后端也只保留一份实现。
 *
 * 返回落盘后的**绝对路径**（前端会把它写进本地缓存，但真相以刷新后的清单为准）。
 */
export const studyDocCoverSet = (docPath: string, dataB64: string) =>
  invoke<string>('study_doc_cover_set', { docPath, dataB64 });

/**
 * 清掉一本书的自定义封面（回到「自动生成」）。
 *
 * ⚠ 不删 `media` 里那张文件：它按内容哈希命名，可能被别的书或正文插图用着。
 */
export const studyDocCoverClear = (docPath: string) =>
  invoke<void>('study_doc_cover_clear', { docPath });

/**
 * 落一页页面位图（重构步骤 2′：位图的**唯一生产者**）。
 *
 * 调用方把一张**整页图**的裸 base64 递过来；后端按 `STORE_MAX_SIDE` 缩到 1600
 * 并转 JPEG q85 落盘。返回值：
 *   · `> 0` = 本次写入的字节数（这一页是新存的）；
 *   · `0`   = 这一页**已经有了**（沿用「已存在则跳过」语义，不是错误）。
 *
 * ⚠ 参数名里的 `Png` 是**历史遗留**（OCR 时代只收 PNG）—— 实际**接受任意图片**：
 *   后端 `pages_cache::transcode_for_store` 用 `image::load_from_memory` 自己嗅探格式。
 *   批 C1 起全量任务递 JPEG，批 C3 起阅读页也递 JPEG。
 *   ⚠ **名字不能改**：这个键名由 Rust 侧形参名（`page_png_b64`）生成，改了会
 *   `missing required key`（跨端契约纪律：无 `rename_all`，一律 lowerCamelCase）。
 * ⚠ 是**裸 base64**（不带 `data:image/...;base64,` 前缀）。
 * ⚠ 调用方**不要 await 它**：它是缓存、不是用户要的结果，失败只记日志。
 */
export const studyPageBitmapPut = (docId: string, page: number, pagePngB64: string) =>
  invoke<number>('study_page_bitmap_put', { docId, page, pagePngB64 });

// ── 阶段 1A（2026-11-15）：**成品页** ───────────────────────────────────
//
// 把"排版"也变成一次性的事：连续文档（md / txt / docx …）第一次打开时排好、
// 每页一段 HTML 落盘；以后打开只读不重排。
//
// ⚠ 参数一律是**文档路径**（换算 doc_key 在后端做）——「路径冒充文档键」那个 bug
//   的教训，见 `study_doc_read_pos` 的注释。
// ⚠ 清单里的 `schema` / `bytes` / `sourceSig` / `builtAt` 由**后端回填**，
//   前端传什么都不算数（传了也会被覆盖）。

/** 一页成品的几何与身份。字段名必须与后端 `products::ProductManifest` 逐字一致。 */
export interface ProductManifest {
  schema: number;
  /** 分页引擎版本号（算法改了必须变 ⇒ 旧成品自动作废） */
  engine: string;
  /** 成品页宽（CSS px）。**固定值**，不跟窗口走 */
  pageWidth: number;
  /** 成品页高（CSS px） */
  pageHeight: number;
  pages: number;
  complete: boolean;
  format: string;
  /** 源文件字节数（后端回填） */
  bytes: number;
  /** `"<字节数>|<mtime 毫秒>"`，与当前文件不符 ⇒ 整份作废（后端回填） */
  sourceSig: string;
  /** 排完的时刻（毫秒纪元，后端回填） */
  builtAt: number;
  /**
   * 排版要用的附加 CSS（阶段 1B 起）。
   *
   * 目前只有 docx 会用到：docx-preview 自生成的那份 `<style>`（823 字符，
   * 全部以 `.docx` 为前缀）不在页 HTML 里，而秒开那条路**没有跑 docx-preview**，
   * 生成不出它。不随清单存下来，秒开时整页会退回浏览器默认样式
   * （段落挤成一团、表格没有边框）。
   *
   * 其它格式是空串（它们的排版规则在 `styles.css` 里）。
   */
  styleCss: string;
}

/**
 * 读成品页清单。没有 / 版本不符 / 源文件被换过 ⇒ `null`（调用方据此重新排版）。
 *
 * ⚠ 后端已经把这些失效判据全判过一遍了，前端**不要再自己比对** sig ——
 *   两处都判会出现"一边说有效一边说无效"的分叉。
 */
export const studyProductsManifest = (docPath: string) =>
  invoke<ProductManifest | null>('study_products_manifest', { docPath });

/**
 * 读第 N 页的成品 HTML。
 *
 * ⚠ 读不到**报错**（不给空串）——空串会让这一页静默变成空白纸，
 *   看起来像"这一页本来就没内容"。
 */
export const studyProductsPage = (docPath: string, page: number) =>
  invoke<string>('study_products_page', { docPath, page });

/**
 * 读**一张**图片侧文件的 base64 正文（不含 `data:` 前缀）。
 *
 * 2026-11-19（master「PPT 每次打开都要渲染」）：成品页里内联的 base64 图片已抽成
 * 侧文件（同一张图全篇只存一份）。页 HTML 里留的是 `data-kmp-img="<sha1>.<ext>"`
 * 占位，滚到那一页时再一张张补 —— 一次只搬一张图，而不是一次搬 8.7 MB。
 *
 * ⚠ 名字必须是后端写出去的 `"<sha1>.<ext>"`；带路径成分的会被后端拒（防越权读文件）。
 */
export const studyProductsImage = (docPath: string, name: string) =>
  invoke<string>('study_products_image', { docPath, name });

/** 落一页成品 HTML，返回写入字节数。 */
export const studyProductsPutPage = (docPath: string, page: number, html: string) =>
  invoke<number>('study_products_put_page', { docPath, page, html });

/** 写清单（收尾时调用）。返回后端**回填后**的清单。 */
export const studyProductsManifestPut = (docPath: string, manifest: ProductManifest) =>
  invoke<ProductManifest>('study_products_manifest_put', { docPath, manifest });

/** 丢掉该文档的全部成品页，返回 `[页数, 释放字节数]`。 */
export const studyProductsClear = (docPath: string) =>
  invoke<[number, number]>('study_products_clear', { docPath });

// ── 重构步骤 3：手写批注侧车（写 / 读 / 页码清单）───────────────────────
//
// 落盘布局：`<app_data>/study-annot/<doc_key>/v1/<page:05>.json`（键法复用 OCR 的
// 内容寻址 ⇒ 文档改名/移动后批注仍在）。坐标一律**页内比例** `[0,1]`，笔宽亦然。
//
// ⚠ 键名必须与后端参数名的 lowerCamelCase 一致（`doc_id` → `docId`）——
//   写错**不报错**、只在运行时 `missing required key`（`audit_invoke_keys.py` 守它）。

/**
 * 读一页批注，返回 **JSON 文本**。
 *
 * ⚠ 这一页还没写过批注时后端返回**空模板**（schema/docKey/page 填好、数组为空），
 *   **不报错** —— 所以调用方不必区分"没写过"与"读到了"。
 */
export const studyAnnotLoad = (docId: string, page: number) =>
  invoke<string>('study_annot_load', { docId, page });

/** 写一页批注（后端校验 + 原子写），返回写入字节数。 */
export const studyAnnotSave = (docId: string, page: number, json: string) =>
  invoke<number>('study_annot_save', { docId, page, json });

/** 这份文档**已有批注**的页码（升序）。 */
export const studyAnnotList = (docId: string) =>
  invoke<number[]>('study_annot_list', { docId });

// ── 批 3：正文全文搜索 ──────────────────────────────────────────────────
//
// ⚠ 参数一律是**文档路径**（`docPath`），doc_key 的换算在后端做。
//   2026-11-13 那个「路径冒充文档键」的 bug 就是前端自己算键算出来的，
//   症状是每条命令都被后端的校验挡回去、而前端只 `console.warn` 不进日志。

/**
 * 搜正文。
 *
 * @param query   搜索词。中文两字词也能搜（入库时逐字切开、查询按短语匹配）。
 * @param docPath 只搜这一份；传 `null` 搜全库。
 * @param limit   最多返回多少条（后端夹在 1–200，默认 50）。
 */
export const studySearch = (query: string, docPath: string | null, limit?: number) =>
  invoke<SearchOutcome>('study_search', { query, docPath, limit: limit ?? null });

/** 建 / 刷新一份文档的正文索引。文件没变会直接跳过（`skipped = true`）。 */
export const studySearchIndex = (docPath: string, force?: boolean) =>
  invoke<SearchIndexResult>('study_search_index', { docPath, force: force ?? null });

/** 问一份文档的索引状态（不写盘）。 */
export const studySearchIndexStatus = (docPath: string) =>
  invoke<SearchIndexStatus>('study_search_index_status', { docPath });
