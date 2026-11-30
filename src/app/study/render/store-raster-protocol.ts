// KMP 学习区 · 「后台光栅化」的消息协议（界面线程 ⇄ `store-raster.worker.ts`）
//
// 单独一个文件只放类型，是为了两条线程**共用同一份契约**：
//   · `store-raster.ts`（界面线程侧驱动）import 它；
//   · `store-raster.worker.ts`（后台线程侧实现）也 import 它。
// `export type` / `export interface` 编译期就被擦掉，不会被真的打包进 Worker，
// 所以不存在"Worker 里引了 DOM 模块就跑不起来"的问题。
//
// ⚠ 消息里的字段名一旦改，两侧必须一起改 —— tsc 能抓到（两边都用这里的类型），
//   所以**不许**在任一侧另抄一份接口。

/** 存储用位图的长边（像素）。与 `pdf.ts` 的 `STORE_TARGET_LONG_SIDE`、
 *  后端 `pages_cache::STORE_MAX_SIDE` 是**同一个数**，自检用字面量 1600 钉着。 */
export const STORE_LONG_SIDE = 1600;

/** 界面线程 → 后台线程：跑一趟。 */
export interface RasterRun {
  kind: "run";
  docId: string;
  /** 整份文档字节（被 transfer 过去，界面线程侧会立刻变成 detached）。 */
  bytes: ArrayBuffer;
  /** wasm 兜底资源的绝对前缀 URL（Worker 里没有 document，只能靠外面传进来）。 */
  wasmUrl: string;
  /** 页区间（1-based 闭区间）。 */
  from: number;
  to: number;
  /** 长边目标。 */
  longSide: number;
  /** 盘上已有的页：跳过渲染，只报进度。 */
  hasPages: number[];
}

/** 界面线程 → 后台线程：取消（在页边界生效）。 */
export interface RasterCancel {
  kind: "cancel";
}

export type RasterInput = RasterRun | RasterCancel;

/** 后台线程 → 界面线程：一页做好了。`b64` 是**裸 base64**（不带 `data:` 前缀），
 *  与 `study_page_bitmap_put` 的口径一致。 */
export interface RasterPage {
  kind: "page";
  page: number;
  b64: string;
  /** 渲染出来的画布尺寸（像素）。 */
  width: number;
  height: number;
  /** JPEG 字节数（base64 之前），只用于统计。 */
  bytes: number;
}

/** 后台线程 → 界面线程：这一页坏了（不中断整本）。 */
export interface RasterPageFail {
  kind: "pageFail";
  page: number;
  message: string;
}

/** 后台线程 → 界面线程：这一页走完了（`skipped=true` 表示盘上已有、没渲染）。 */
export interface RasterProgress {
  kind: "progress";
  page: number;
  total: number;
  skipped: boolean;
}

/** 后台线程 → 界面线程：整趟跑完。 */
export interface RasterDone {
  kind: "done";
  cancelled: boolean;
}

/** 后台线程 → 界面线程：整趟失败（打不开文档等）。 */
export interface RasterError {
  kind: "error";
  message: string;
}

export type RasterOutput =
  | RasterPage
  | RasterPageFail
  | RasterProgress
  | RasterDone
  | RasterError;
