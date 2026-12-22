// KMP 阅读页 #/study/read?doc=<路径>
//
// ── 本页的职责（批3 → 批8 → 批 1b → 重构步骤 2′ 的演进）────────────────
//   批3：把字节渲染成一份**原文**（能看）。
//   批4~批8：原文之上挂一层默认无痕的「点读锚点」—— 点一处原文，右栏出一张解释卡。
//   批 1b（2026-09-30）：**点读锚点 / 文字切分链整条已删**。master 已拍板阅读页改成
//        「套索圈选 + 手写批注」—— 可点内容由**用户自己圈**，不再由机器切。
//   重构步骤 2′（2026-09-30）：过渡期那条「自动检出的绘制块热区」也**整条删除**
//        （`detectInkRegions` / `buildRegionLayer*` / `openRegionCard` / OCR 文字层）。
//        本页现在只剩**一条**出卡交互：`openLassoCard`（用户圈一块 → 后端多边形抠图 → 出卡）。
//        ⚠ 走懒路径时页面位图由本页**自动落盘**（滚到哪存到哪，fire-and-forget）——
//          「制作」这个概念连同它的面板一起取消了（计划 D11）。
//
// ── 溯源为什么是"跳回这张卡来源的那一处"而不是"搜要点文本" ───────────────
// 卡片的 `citations` 是**模型生成 / 人工写的要点**，原文里并没有那串字 ——
// 拿它去搜文本必然搜不到（症状是"点依据毫无反应"）。真正的"依据"是
// **这张卡来自哪一处**，而那个坐标只有本页知道（它是点击时手上就有的 key）。
// 重构步骤 2′ 之后"那一处"= **套索圈住的那一页**（见 `jumpToRegion`）。
//
// ── 布局契约（2026-10-22 按 master 8 条拍板重写）───────────────────────────
//   · **没有右栏、没有底部抽屉**：正文占满可用宽，左右各留一点边；
//   · 解释卡改成**页面正中的悬浮卡**（一次只显示一张，关掉再点下一张）；
//   · 只有**工具栏**吸顶（钉在原来搜索框那一行），文件名/进度随正文滚走。
//
// ── 为什么把"右栏 → 抽屉"那套判据整条删掉（拍板原文「直接删掉」）─────────
// 旧契约是：可用宽 ≥ 900 出 360px 常驻右栏，< 900 降级成底部抽屉。
// 主窗最小宽 1000 − 侧栏 240 = 760 ⇒ **主窗一拉到最小就必然进抽屉**，而抽屉
// 只会把正文压到 45vh 高。现在卡片根本不占正文宽度（它是浮层）⇒
// 「窄了就降级」这个取舍的前提不存在了，留着它只会在窄屏上白白挤掉正文。
// 同理 `DRAWER_BREAKPOINT` / `isDrawerLayout` / `applyLayout` 三个符号一并删除 ——
// 不删的话它们会变成"没人调用但看着像在用"的死契约，下一个人还会照着它写 CSS。
//
// ── 卡片为什么不再是一整条时间线（与旧口径不同，这里如实记）──────────────
// 旧版右栏是时间线：点过的每一处都留着，可回看。拍板「一次只显示一张，
// 关掉再点下一张」之后**时间线这条语义没有了** —— 换成了"一次一张"。
// 「同一处再点一次不新增」这条性质仍然成立（幂等键仍在 `openLassoCard` 里），
// 只是现在表现为"不会重复弹/不会重复花钱"，而不是"时间线上不多一张"。
//
// ── 已知口径（不猜，如实记录）────────────────────────────────────────────
// `ExplainCard` 组件（批5）要 `unitKind: "text" | "image-formula"`。
// 重构步骤 2′ 之后唯一的出卡者是**套索卡**：它带后端裁出来的那块图 ⇒ `imagePath` 非空
// ⇒ 按「图片公式」渲染（卡内出预览 + 「识别图中的公式」入口）。追问卡无图，仍是文本卡。

import { parseHash } from '../components/Router';
import { errText, t } from "../locale";
import {
  studyCardByCode,
  studyCardDetailByCode,
  studyDocBytes,
  studyDocIsScan,
  studyDocMeta,
  studyDocPrep,
  studyPageBitmap,
  studyPageBitmaps,
  // 批 2-C 书签：四条命令的唯一调用点就在本文件（面板不碰 IPC）。
  studyBookmarkAdd,
  studyBookmarkList,
  studyBookmarkRemove,
  studyBookmarkRename,
  type DocFormat,
  type DocMeta,
  type DocPrepInfo,
  type PageBitmapList,
} from '../study/ipc';
import {
  buildPdfTextLayerInto,
  fitScale,
  LazyPages,
  pdfPageGeometries,
  openReaderDoc,
  paintPdfPageInto,
  refitFramedHeight,
  renderDoc,
} from '../study/render';
// ── 阶段 1A（2026-11-15）：**成品页**（md / txt 一次性排好、落盘、秒开）──
// `products.ts` 负责"读清单 / 摆出来 / 排一次并落盘"，`paged.ts` 负责切页本体。
// 为什么单独放一层而不塞进 `renderDoc`：`renderDoc` 是**纯渲染**（给字节画图），
// 而成品页还牵着磁盘与失效判据 —— 混在一起会让"渲染"这个名词失去边界。
import {
  PRODUCT_FORMATS,
  buildProduct,
  disposeProductLazy,
  loadProduct,
  productFirstPaint,
  type ProductFormat,
} from '../study/render/products';
// 2026-11-13（批 2-A 缩放）：倍率的"唯一口径"都在这里 —— 上下限、档位、
// 归一化、按格式走哪条放大路。阅读页只管**怎么施加上去**，不自己算数字。
import {
  applyFlowZoom,
  applyFramedZoom,
  captureZoomAnchor,
  clampZoom,
  maxZoomForRaster,
  normalizeStoredZoom,
  restoreZoomAnchor,
  stepZoom,
  ZOOM_MAX,
  ZOOM_MIN,
  zoomPercent,
  zoomRoadOf,
} from '../study/render/zoom';
// ── 2026-11-20（master 拍板乙案）：平板上「两根手指捏合 = 放大/缩小正文」──
// 只做手势识别与"捏合期间的视觉预览"，真正的倍率仍然交给 `setZoom()` 一个出口，
// 理由写在 `pinch.ts` 文件头（三条：不许逐帧重排、预览要以手指为原点、不许和笔打架）。
import { PinchZoom } from '../study/render/pinch';
// 重构步骤 3：手写批注（内存态 + 落盘 + 撤销栈 / 渲染 + 指针层）。
// ⚠ 2026-10-22（开卷卡顿整改批 1）：**阅读页不再产生位图** ⇒ 位图任务相关导入全部摘掉。
//   原因见 `openLazyPdf` 里被删掉的「打开时自动补做」段与 `bitmap-job.ts` 文件头。
import { AnnotStore, type Lasso } from '../study/annot/annot-store';
import { migrateWholeDocAnnotation } from '../study/annot/paged-migrate';
import { installOutsideClose } from '../study/disclosure';
import { InkLayer, INK_CANVAS_CLASS, type InkMode } from '../study/annot/ink-layer';
// ── 批 9（2026-11-15）：可编辑文本框 ────────────────────────────────────
// 两个模块分工：`overlay.ts` 负责"把元素钉在纸上"（滚动/缩放/进全屏都要
// 重算屏幕坐标），`textbox.ts` 负责"框本身"（8 种外观、textarea 编辑、拖动）。
// 为什么要拆：它们失败的样子完全不同 —— 前者坏了是"位置跑偏"，
// 后者坏了是"字打不进去"，合在一个文件里排查会互相干扰。
//
// ⚠ 铁律：这两样东西**绝不能**挂进 `.reader__doc` 子树。自检
// `annot_layer_has_no_text_node` 量的是 `.reader__doc` 的 `textContent`，
// 框里几百个字进去之后那条会当场变红，而**画面毫无异常**。
// 详见 `overlay.ts` 的头注释（含 `RegionMenu.ts:6-13` 那次占位文案
// 把 PDF 锚点从 21 打到 20 的实证）。
import { OverlayLayer } from '../study/annot/overlay';
import { TextBoxLayer } from '../study/annot/textbox';
// 批 9 · 阶段 3：插图层。与文本框层并列、共用同一个浮层基座。
// 图片存的是**路径**不是字节（字节落 `study_root()/media/<sha1>.<ext>`），
// 因为批注 JSON 每次改动都要整份重写 —— 见 `annot.rs` 的 `ImageBox` 注释。
import { ImageBoxLayer } from '../study/annot/imagebox';
// 批 10 · 阶段 4：标注钉点层。同样与上面两层并列、共用同一个浮层基座。
// 它和文本框/图片最大的不同：钉点在屏幕上**恒定 22px**（不随纸张倍率缩放），
// 因为它是指向而不是内容 —— 缩到 50% 若跟着缩成 11px 就点不中了。见 `pin.ts` 头注释。
import { PinLayer } from '../study/annot/pin';
// 批 4（2026-11-14）：笔盒偏好（颜色 / 粗细 / 荧光笔）+ 订阅。
// 偏好按**人**记而不是按文档记 —— 笔是习惯，换本书不该变成另一支笔。
import {
  MARKER_COLORS,
  PEN_COLORS,
  sizeLabelOf,
  colorOf,
  eraserTolOf,
  inkPrefs,
  loadInkPrefs,
  setInkPrefs,
  subscribeInkPrefs,
  widthOf,
  type InkPrefSize,
  type InkPrefTool,
} from '../study/annot/ink-prefs';
// ── 2026-11-18「圈选永久保留」修复 ──────────────────────────────────────
// 「显示圈选」从**内存私有字段**改成**按人持久化的偏好**（settings.json 的 study_annot）。
// 修复前它默认 false 且不落盘 ⇒ 每次打开文档都回到"隐藏"，
// 用户画过的圈看起来像没保存（磁盘上一条没丢）。拍板：
// 「1 开」默认显示、「2 按人」跨文档跨重启、「4 新开一格」不塞进 study_ink。
import {
  annotPrefs,
  flushAnnotPrefs,
  loadAnnotPrefs,
  setAnnotPrefs,
  subscribeAnnotPrefs,
} from '../study/annot/annot-prefs';
// ⚠ 名字冲突（开工指令 §八.2）：`types.ts::ExplainCard` 是**数据 interface**，
// ★ 2026-11-18「一模一样」批次：`study/ExplainCard.ts`（`.study-card` 那套简化卡）
//   在读书页**已不再使用** —— 书里的卡现在就是卡片区那张卡（见下面的 `renderCardDetail`）。
//   组件本身仍保留：它还给"卡片墙以外的其他展示位"用（如自检夹具），不在这里删。
//   ⚠ 别再把它引回本文件：那样书里点开就会出现两张不一样的卡。
import {
  FLOAT_LAYER_CLASS,
  closeFloatCard,
  type FloatCardHandle,
} from '../components/floating-card';
// ★ 2026-11-18「一模一样」批次：书里的卡就是卡片区那张卡。
//   卡片区的装配入口是 `renderCardDetail`，这里直接调它 —— **不造第二套卡**。
//   这也是本批次的核心：只要有一处自己拼卡，就会出现"书里能看、卡片区能编辑"这种两副面孔。
import { renderCardDetail, type CardDetailData } from '../components/CardDetail';
// 2026-11-18：右键痕迹 → 「删除圈选」。复用全应用**唯一**的右键菜单实例
// （书架封面也在用它）—— 自己再造一个的话，两套菜单会同时开着、且 z-index 打架。
import { showContextMenu } from '../components/ContextMenu';
// ── B6（2026-11-11 书架改造）：阅读位置记忆 ──────────────────────────────
// 只借 `noteReadPos` / `flushAll` 两个出口，不直接碰 IPC —— 节流、合并、
// 失败静默都在 `shelf-store` 里统一管（阅读页一秒滚十几次，不能每次都发 IPC）。
import { flushAll as flushShelfPos, noteReadPos, readPosFull } from '../study/shelf-store';
import { registerPosFlusher, unregisterPosFlusher } from '../study/pos-flush';
import { confirmCardLeave } from '../card-draft';
import { backToLinkedCard } from '../learning';
// ★ 2026-11-18 · B 步：全局圈选 → 书页痕迹。这里登记「当下正在读的这本书」，
//   由 `trace-link.ts` 在收到后端两段通知后调回来。依赖方向单向（Reader → trace-link）。
import {
  registerTraceTarget,
  unregisterTraceTarget,
  dropAllPending,
  coverageInRect,
  type TraceTarget,
  type TraceCommit,
  type TraceCapturedEvent,
} from '../study/trace-link';
import { NavPanel, type NavPanelData } from '../study/nav/panel';
import {
  outlineFor,
  resolvePdfDest,
  type NavTarget,
  type OutlineResult,
  type PdfDestDoc,
  type PdfOutlineNode,
} from '../study/nav/outline';
// 批 2-C：找锚点的唯一实现在这里（位置记忆与书签共用）。
// 批 12 追加 `usableHits`：三个调用方（位置记忆/书签/搜索命中）必须共用同一个
// "这个命中能不能用"的过滤器，否则又会分叉成"书签跳得对、位置记忆跳回文首"。
import {
  ANCHOR_CHARS,
  findAnchorInDom,
  pickNearest,
  usableHits,
} from '../study/nav/anchor';
// ⚠ 只取**类型**：epub.ts 是动态 `import()` 的（首屏减负），值一旦静态引入，
//   打个 EPUB 的那 20 KB 就会被拖进首屏 chunk。`import type` 编译期擦除，不产生依赖。
import type { EpubTocItem } from '../study/render/epub';
import type { Bookmark, ExplainCard as ExplainCardData } from '../types';
import { log } from '../log';
// ── 批 7（2026-11-14 · master 拍板 A 案）：工具栏从「文字胶囊」改成「图标带」──
// 图标本身早就有（`icons.ts` 里几十个），缺的只是"工具栏上用图标而不是文字"。
// 批 7 新补 9 个：`pen` / `marker` / `eraser` / `undo` / `minus` / `fit` /
// `shrink` / `bookmark` / `region`（见 `icons.ts` 那段注释）。
// `setIcon` 用于"同一个按钮换图案"（比如全屏按钮在进/出沉浸时换 `expand`/`shrink`），
// 没有它的话要么重建按钮（会丢焦点与事件），要么手写 innerHTML（散落在三处）。
import { iconSvg, setIcon, type IconName } from '../icons';
// 全屏 / 沉浸阅读（批 7 第三步）。这个模块只管三件事：真的把窗口设成全屏、
// 给 `<html>` 打一个 `data-immersive="on"` 让 CSS 收起侧栏与顶栏、退出时对账。
// 它刻意**不记**状态（master：「不记」）—— 每次进文档都是普通窗口。
import {
  isImmersive,
  onImmersiveChange,
  toggle as toggleImmersive,
  dispose as disposeImmersive,
} from '../immersive';
// ── 批 8（2026-11-14）：把「用户是不是正在某个框里打字」收敛成唯一判据 ──
// 起因是马上要加「可编辑文本框 / 图片 / 钉点」，而阅读页的 document 级快捷键
// （`Ctrl+Z` 撤销笔迹、`Esc` 关目录）当时**不判断焦点**，用户在文本框里按
// `Ctrl+Z` 会被它 `preventDefault` 掉并撤销笔迹 —— 文字没撤、笔迹反被撤。
// 判据此前在项目里各写了一份（`zoomKeyHandler` 那份对，另两份漏），
// 所以抽成 `dom-guard.ts`，以后新加快捷键只准调它。
import { isTypingTarget, isTypingFocused } from '../dom-guard';

/**
 * 段落锚点取多少个字。与后端 `shelf::MAX_ANCHOR_CHARS`（160）对齐。
 *
 * 2026-11-13（批 2-C）：找锚点的两个函数搬去了 `study/nav/anchor.ts`
 * —— 书签也要用同一套算法，**复制一份是明令禁止的**（两份"找锚点"迟早分叉，
 * 症状是"书签能跳回、位置记忆跳不回"）。这里只留常量名，免得正文里
 * 到处改 `POS_ANCHOR_CHARS`。
 */
const POS_ANCHOR_CHARS = ANCHOR_CHARS;

/**
 * 「恢复上次读到哪」最多等多久（毫秒）。
 *
 * ── 为什么需要"等"（批 11 · 2026-11-15）──────────────────────────────────
 * PDF 是懒渲染：699 页的页盒滚到才造，实测第 21 页出现要 2.1 秒、整本铺完
 * 要 9 秒以上。而恢复逻辑原来只重试"一帧 + 60 毫秒"两次，那时候文档里
 * 只有 1 页 —— 找不到第 21 页就退化成"按比例估算"，用当时 1434px 的假高度
 * 算出 ≈0，于是重开文档永远停在首页。
 *
 * 8000 的来历：实测 74 页/9 秒，等到覆盖一本 700 页文档的常见阅读深度
 * （前 100 页）约需 5~6 秒；给到 8 秒既够用，又不至于让用户觉得"卡住了"。
 * 超时会如实提示、并降级到锚点/比例 —— 不许静默把人丢在首页。
 */
const RESTORE_POS_WAIT_MS = 8000;

/**
 * ★ 批 12：**渲染还没完时**"早鸟"跳转最多等多久。
 *
 * 为什么要单独一个数（而不复用 `RESTORE_POS_WAIT_MS`）：
 * 它跑在 `renderEager` **同时**，目标是"第 21 页一出现就跳过去" ——
 * 实测第 21 页约在第 2~3 秒出现（0.5s=0 页、1.5s=6 页、2s=12 页、3s=24 页）。
 * 等太久没有意义：真出现不了（页数少、页码越界）也该让主流程去如实提示，
 * 这里只是提前量，不该占着资源陪跑一整分钟。
 */
const RESTORE_POS_EARLY_WAIT_MS = 15000;

/**
 * 格式显示名。**是函数不是常量** —— 模块级 Record 在 `import` 那一刻求值，
 * 那时 `loadLocale()` 还没跑完，`t()` 只能拿到中文；界面已是英文、这里还是中文。
 */
function formatLabelOf(f: DocFormat): string {
  const m: Record<DocFormat, string> = {
  pdf: t('reader.FORMAT_LABEL.01'),
  docx: t('reader.FORMAT_LABEL.02'),
  md: t('reader.FORMAT_LABEL.03'),
  html: t('reader.FORMAT_LABEL.04'),
  txt: t('reader.FORMAT_LABEL.05'),
  image: t('reader.FORMAT_LABEL.06'),
  // 2026-11-12 格式扩展批（13 个值见 `study/ipc.ts::DocFormat`）
  word: t('reader.FORMAT_LABEL.07'),
  sheet: t('reader.FORMAT_LABEL.08'),
  slides: t('reader.FORMAT_LABEL.09'),
  code: t('reader.FORMAT_LABEL.10'),
  epub: t('reader.FORMAT_LABEL.11'),
  data: t('reader.FORMAT_LABEL.12'),
  unknown: t('reader.FORMAT_LABEL.13'),
  };
  return m[f] ?? f;
}

/**
 * 笔色的中文名（批 7：常驻三色要带悬停提示，否则一排深色圆点只能靠猜）。
 *
 * 值必须与 `study/annot/ink-prefs.ts` 里的 `PEN_COLORS` / `MARKER_COLORS` 逐一对上；
 * 查不到的颜色直接退回显示色号（`COLOR_NAME[c] ?? c`）—— 将来调色板加色时，
 * 提示会显示 `#xxxxxx` 而不是空白，不会出现"点上去什么都没写"。
 */
function colorNameOf(c: string): string {
  const m: Record<string, string> = {
  '#111827': t('reader.COLOR_NAME.01'),
  '#dc2626': t('reader.COLOR_NAME.02'),
  '#2563eb': t('reader.COLOR_NAME.03'),
  '#16a34a': t('reader.COLOR_NAME.04'),
  '#9333ea': t('reader.COLOR_NAME.05'),
  '#ea580c': t('reader.COLOR_NAME.06'),
  '#fbbf24': t('reader.COLOR_NAME.07'),
  '#34d399': t('reader.COLOR_NAME.08'),
  '#60a5fa': t('reader.COLOR_NAME.09'),
  '#f472b6': t('reader.COLOR_NAME.10'),
  '#fb923c': t('reader.COLOR_NAME.11'),
  '#a78bfa': t('reader.COLOR_NAME.12'),
  '#1e3a8a': t('reader.COLOR_NAME.13'),
  };
  return m[c] ?? c;
}

/** 右栏宽度（**已随抽屉布局一并下线**，见文件头的布局契约）。 */
// CARD_PANEL_WIDTH 已删：用户拍板「卡片重做成页面中间的悬浮卡」，
// 右栏宽度不再存在于本页。保留这个常量只会让后来者以为还有 360px 那回事。
/**
 * 溯源高亮的类名（重构步骤 2′：打在**套索圈住的那一页**上，样式见 `styles.css` 的
 * `.study-doc__page.hit` —— 套索没有可描边的多边形 DOM，高亮的语义退到「这一页」）。
 */
export const HIT_CLASS = 'hit';
/** 溯源高亮时长（契约值：3 秒；到点由本页摘掉）。 */
export const HIT_MS = 3000;

/**
 * HTML 格式（md/txt/html/docx）的「页码」—— 重构步骤 6。
 *
 * 它们没有页盒，定位根是**整个文档容器**（`Reader.docHost`），归一化坐标
 * `[0,1]` 相对这个容器。批注侧车的键法仍是 `docPath + page` ⇒ PDF 用真实页码、
 * HTML 恒用 1（一份 HTML 文档 = 一"页"批注）。这不是"假装分页"：
 * 侧车 schema 里 `page` 只是键的一部分，语义由定位根决定。
 */
export const HTML_DOC_PAGE = 1;

/**
 * 套索多边形的**外接矩形**（页内比例，夹到 `[0,1]`）—— 重构步骤 4。
 *
 * 后端多边形路会**自己再算一次** bbox（`region_crop::polygon_bbox`）；这里算的是
 * 递给 `study_region_explain` 的 `x/y/w/h`（矩形兜底 + 日志），两处口径一致。
 */
export function lassoBBox(polygon: [number, number][]): {
  x: number;
  y: number;
  w: number;
  h: number;
} {
  const xs = polygon.map((p) => p[0]);
  const ys = polygon.map((p) => p[1]);
  const x0 = Math.min(1, Math.max(0, Math.min(...xs)));
  const y0 = Math.min(1, Math.max(0, Math.min(...ys)));
  const x1 = Math.min(1, Math.max(0, Math.max(...xs)));
  const y1 = Math.min(1, Math.max(0, Math.max(...ys)));
  return { x: x0, y: y0, w: Math.max(0, x1 - x0), h: Math.max(0, y1 - y0) };
}

/**
 * 套索幂等键的**量化段**（顶点量化到 0.001）—— 与后端 `region_anchor_id_poly` 同口径。
 *
 * 为什么要量化：用户手画的套索两次不可能逐位相同，不量化则"同一圈选再点"永远短路不了
 * （前端每次按键都不同 ⇒ 每次都调后端）。0.001 在 600px 宽页面上约 0.6px，肉眼分不出来。
 */
export function quantPolyKey(polygon: [number, number][]): string {
  return polygon.map((p) => `${p[0].toFixed(3)},${p[1].toFixed(3)}`).join(';');
}

/**
 * 「种类图例」的**唯一规格源**（缺陷2：用户报"没有名词/概念/问题的区分"）。
 *
 * ── 为什么图例只在「显示可点区域」时才出现 ────────────────────────────────
 * 本页的第一承诺是"原文即界面"（批3 文件头）。常驻图例会在用户只想读原文时
 * 一直占着一行，那是把"解释能力"硬塞进"阅读"。所以图例跟热区显形**同一个开关**。
 *
 * ⚠ 颜色**不写在这里**：色值由 `styles.css` 的「种类可见化」一节按
 *   `data-kind` 统一给出，在这里再写一份色值就是"默认值两处"，改一处漏一处必然漂移。
 *
 * ⚠ 批 1b 现状（如实记录）：这些 `data-kind` 原本对应**点读锚点的种类**
 *   （锚点上的 `data-unit-kind`），锚点链已删 ⇒ 现在**没有元素会带那些种类**，
 *   图例暂时是"列着对照表但没有可对照的对象"。本步按作业单 §2.2「styles.css 只删
 *   `.study-anchor*` 一族」的口径**不删它**（删它属于为删而删的 churn），
 *   留待步骤 4 的套索定下新的可点分类之后再重做。
 */
function makeKindLegend(): HTMLElement {
  const box = document.createElement('div');
  box.className = 'reader__legend';
  box.dataset.role = 'kind-legend';
  // 它只是颜色对照表，不含可交互内容 ⇒ 对读屏器隐藏，避免读成一串孤立词
  box.setAttribute('aria-hidden', 'true');
  const KINDS: ReadonlyArray<readonly [string, string]> = [
    ['term', t('reader.KINDS.01')],
    ['formula', t('reader.KINDS.02')],
    ['figure', t('reader.KINDS.03')],
    ['problem', t('reader.KINDS.04')],
    ['sentence', t('reader.KINDS.05')],
  ];
  for (const [kind, label] of KINDS) {
    const item = document.createElement('span');
    item.className = 'reader__legend-item';
    item.dataset.kind = kind;
    const dot = document.createElement('i');
    // ★ 2026-10-22：这个色点必须**带名字**。lab 的「空盒子」守卫会找
    //   「有可见外观却没有内容」的容器（有底色 + 无文字 + 无子元素），而
    //   `<i>` 什么类名都没有时正好命中 —— 一点「显示可点区域」就虚报 5 个空盒子。
    //   类名里带 `dot` 会被守卫的豁免表（`[\s_-]dot($|[\s_-])`）认出是装饰。
    //   改的是**可测量性**，视觉不变（`styles.css` 用 `.reader__legend-item i` 上色）。
    dot.className = 'reader__legend-dot';
    item.appendChild(dot);
    item.appendChild(document.createTextNode(label));
    box.appendChild(item);
  }
  return box;
}

export class Reader {
  /** 阅读页外壳（`.page-reader`）；自检据此查 DOM。 */
  readonly el: HTMLElement;
  /** 挂载容器（`#app-content`）；可用宽由它的 `clientWidth` 得到。 */
  private root: HTMLElement;
  private docPath: string | null;
  // ── 渲染进度指示 ────────────────────────────────────────────────
  private progressEl: HTMLElement | null = null;
  private progressFill: HTMLElement | null = null;
  private progressText: HTMLElement | null = null;
  /** 进度快照（自检据此断言"进度真的在动"，而不是只有一个装饰元素） */
  private progressState: { phase: string; done: number; total: number } = {
    phase: 'idle',
    done: 0,
    total: 0,
  };

  private docHost: HTMLElement | null = null;
  /**
   * ── B6：阅读位置记忆（2026-11-11 书架改造）─────────────────────────────
   *
   * 目标：今天读到第 231 页退出，明天点开同一本，落回第 231 页。
   *
   * ⚠ 三个坑，都踩过：
   *  ① **真正的滚动容器是 `#app-content`**，不是 `.reader__doc-scroll`
   *     （后者 `overflow-y: clip`，见 `styles.css` 那段注释）。所以监听挂在
   *     `this.root` 上 —— 它就是那个容器，`Router` 传进来的。
   *  ② 页码**不能**靠 IntersectionObserver 算：滚动条停在两页中间时它不回调，
   *     而"停在两页中间"恰恰是最常见的退出时刻。这里改用
   *     `getBoundingClientRect` 逐页比对，以容器顶边 + 1/3 屏高为准星。
   *  ③ 恢复位置**必须在首屏画完之后**：`#app-content` 的 `scrollHeight`
   *     在页面骨架摆好前是 0，提前设 `scrollTop` 会被立刻夹回 0。
   */
  private scrollHandler: (() => void) | null = null;
  /** 记录「最远读到过哪页」：用户往回翻之后，书架上的进度条不该倒退。 */
  private farthestPage = 0;
  /**
   * 上一次落盘的"位置指纹"（如 `p231@0.412` / `s@0.638#导数`）。
   *
   * 为什么要指纹而不是只比页码：连续滚动文档的页码恒为 0，只比页码等于
   * 永远认为"没变化"，一路滚到底一次都不写；而比整条指纹既能发现
   * "翻页了"，也能发现"没翻页但在页内挪了半屏"。
   */
  private lastPosSig = '';
  /**
   * 是否正处在"打开文档、要把上次读到哪恢复回来"的窗口期（批 11 · 2026-11-15）。
   *
   * ── 为什么必须有这个开关（master 报的"重开文档变成首页"的真因）──────────
   * 恢复是**两步异步**的：先 `restoreZoom()`（写倍率），再 `restoreReadPosition()`
   * （滚到上次那一页）。而写倍率会动 `scrollTop`（它要把屏幕中心那一点按住不动），
   * 于是触发一次 `scroll` ⇒ 80 ms 后 `watchReadPosition` 里的 `flush()` 跑
   * `capturePos()`。此刻页面还没滚过去、`scrollTop` 仍是 0 ⇒ 拍出来的是
   * **「第 1 页、页内偏移 0」**，并被 `noteReadPos` 老老实实写回后端 ——
   * **把刚刚存着的"第 21 页"覆盖成了"第 1 页"**，紧接着
   * `restoreReadPosition()` 去读，读到的当然是 1/0，于是在
   * `wantPage <= 1 && wantOffset <= 0` 那一行直接 return，什么都不做。
   *
   * 真机证据（699 页 PDF，播种成 21 页 / 0.3 偏移 / 90%）：
   *   0~45 s 后端一直是 21/0.3、倍率仍 100%、`scrollTop` 恒 0；
   *   50 s 倍率落到 90% 的**同一瞬间**，后端被写成 1/0；
   *   之后 120 s 里 `scrollTop` 一次都没变过（一直是 0）。
   * ⇒ 不是"恢复逻辑放弃太早"，是**恢复过程自己把自己的存档擦掉了**。
   *
   * 所以：这段窗口期里，滚动监听的自动落盘一律跳过。恢复完成（或放弃）后
   * 立刻放开，之后正常记录。**不跳过的后果就是上面那条时间线**。
   */
  private posRestoring = false;
  /**
   * ★ 批 12（2026-11-15）：用户**自己动过页面**之后，主恢复流程必须彻底放手。
   *
   * ── 为什么光有 `posRestoring` 还不够 ────────────────────────────────────
   * 699 页的书只能一次性渲完（约 55~60 秒），恢复排在渲染之后 ⇒ 那近一分钟里
   * 用户完全可能自己翻两页先看着。实测（打开后第 10 秒手工滚到 6000）：
   *   `distinctPositions = [6000, 22507]` —— 到第 51 秒末页出现时，仍然被拽回 22507。
   *
   * 为什么原来那条守卫没拦住：三拍重试与等待循环里的 `userMoved()` 都是拿
   * **`restoreReadPosition()` 自己开始时**的 `scrollTop` 当基准。而这段恢复是
   * 在渲染**结束之后**才启动的 —— 那时用户早已滚到 6000，基准就变成了 6000，
   * 于是"用户动没过"永远判成"没动过"（他相对这个新基准确实没再动）。
   * 守卫自己把基准挪到了用户已经移动之后 ⇒ 形同虚设。
   *
   * 所以基准必须从**打开文档那一刻**就开始盯，由一组手势监听在用户动手时
   * 置位 `userScrolled`，全程有效、不会被"恢复开始得太晚"抹掉。
   *
   * ★ 同一批内的第二次修正：**只认真实手势**，不认 `scrollTop` 的变化。
   * 第一版写成"`scrollTop` 与打开时相差 >8px 就算用户动过"，真机一试就把自己
   * 绊倒了：**早鸟跳转本身**（我们主动设 `scrollTop`）也触发 scroll ⇒ 立刻置真
   * ⇒ 主恢复流程提前洗手，落点停在按 100% 算出的 `24966`（正确值是 90% 下的
   * `22507`，差 2459px），而且**看起来完全正常**，极难发现。
   *
   * 现在只认能证明用户意图的事件：`wheel`（滚轮/触控板）、`touchmove`（触摸拖拽）、
   * 翻页类 `keydown`、按在滚动条那一竖条上的 `pointerdown`。
   * 布局变化（倍率落地、页盒追加）与我们自己写的 `scrollTop` 都不产生这些事件。
   */
  private userScrolled = false;
  /**
   * 上面那个"用户动过页面"的全部监听器摘除器（卸载/换文档时逐个调用）。
   *
   * 用一个数组而不是几个字段：这批监听是"一组"（滚轮 / 触摸 / 按键 / 拖滚动条），
   * 漏摘任何一个都会让下一次进文档被上一份的残留误判成"用户动过"。数组天然不会漏。
   */
  private userGestureOff: Array<() => void> = [];
  /**
   * 键盘手势的判定表：只有这些键算"用户要自己翻"，其它键（比如 Ctrl+C、
   * 输入法打字）不能算 —— 用户可能在标注输入框里写字，那不是翻页。
   */
  private static readonly PAGE_KEYS = new Set([
    'PageUp',
    'PageDown',
    'ArrowUp',
    'ArrowDown',
    'Home',
    'End',
    ' ',
    'Spacebar',
  ]);
  /**
   * 登记给 `pos-flush.ts` 的"立刻存一次位置"回调（`null` = 还没挂）。
   *
   * 存一份引用是为了卸载时能**精确撤销自己那一条**：
   * `unregisterPosFlusher` 只在"登记的还是这个函数"时才清 ——
   * 否则快速来回切两本书时，先卸的那本会把后挂的那本的登记清掉。
   */
  private backgroundFlusher: (() => void) | null = null;
  /**
   * 按需加载器（**只在 PDF 的懒路径下存在**，其余路径恒为 null）。
   *
   * 为什么留一份引用：`unmount` 必须 `dispose()`。观察器的回调在页面卸载后
   * 仍会触发 —— 那时往已拆掉的 DOM 里插 `<img>` **不报错**，只是静静漏内存。
   */
  private lazy: LazyPages | null = null;
  /**
   * pdf.js 句柄（懒路径专用；**只有真要渲某一页时才打开**）。
   *
   * ⚠ 存的是 **Promise** 而不是结果：同一帧里可能有多页同时请求兜底渲染，
   *   存结果会让它们各开一份句柄（71 MB × N，而且每份都是一个 worker）。
   */
  private pdfDocPromise: Promise<Awaited<ReturnType<typeof openReaderDoc>>> | null = null;
  /**
   * 当前挂着的悬浮卡（`null` = 现在没开卡）。
   *
   * ── 2026-10-22 为什么把 `panel` / `panelBody` 两个字段换成这一个 ──────────
   * 右栏那个常驻 `<aside>` 已经删了（拍板：卡片改成页面正中的浮层，一次一张）。
   * 于是"卡片位"不再是一个**页面里固定的 DOM**，而是"某一张卡的外壳"——
   * 它的生命周期由 `openFloatCard` / `close()` 管，跟页面无关。
   * 留着 `panelBody` 那种"页面一建好就有一个可以往里写字的容器"的模型，
   * 会诱使人继续在页面里建一个看不见的空盒子（正是要删的东西）。
   */
  private float: FloatCardHandle | null = null;
  /**
   * 提示条（「正在识别圈选的内容…」「圈选没存住…」这类**还没有卡**时要说的话）。
   *
   * 为什么不是"往卡片里写"：那些提示出现的时刻恰恰是**卡还没出**，而卡片槽
   * 现在是浮层 —— 没卡就没有容器。所以提示落在工具栏那一行下面的一个小条上
   * （`.reader__notice`，平时为空、不占高度）。
   */
  private notice: HTMLElement | null = null;
  /** 吸顶工具栏容器（`.reader__toolrail`，在正文滚动容器里的第一行）。 */
  private toolrail: HTMLElement | null = null;
  /**
   * 工具栏那一行（`.reader__rail-row`，批 7）。里面左段可滑、右段钉死。
   *
   * 为什么要把整行留一个引用：左右两段是**一起**决定要不要画那道阴影的
   * （`is-scrollable` 打在行上、`is-end` 也在行上），只留左段就没有落脚点。
   */
  private railRow: HTMLElement | null = null;
  /** 工具栏左段（`.reader__rail-scroll`）：唯一可横向滑动的那一截。 */
  private railScroll: HTMLElement | null = null;
  /**
   * 盯着左段宽度的观察器（批 7）。
   *
   * 为什么要它：左段会不会溢出，取决于"里面有多少按钮"和"右边钉死区有多宽"，
   * 这两件事都会在**不触发 window.resize** 的情况下变（比如以后加个新工具）。
   * 断开时要 `disconnect()`，否则离开阅读页后它还在盯一个已经不在文档里的节点。
   */
  private railObserver: ResizeObserver | null = null;
  /**
   * 常驻的三色块（批 7）。
   *
   * 为什么要留引用：换笔（普通笔 ↔ 荧光笔）时两种笔的调色板完全不同
   * （深色 vs 高亮色），必须**重画**这一组，不能只改选中圈的颜色。
   */
  private colorGroup: HTMLElement | null = null;
  /** 常驻的三档粗细（批 7）：同样要在换笔时重画（三种档位共用，但选中项不同）。 */
  private sizeGroup: HTMLElement | null = null;
  /** 右段那颗全屏按钮（批 7）：进出沉浸时换图标（`expand` ↔ `shrink`）。 */
  private immersiveBtn: HTMLButtonElement | null = null;
  /**
   * 横向滚动时把工具栏拉回原位的那个同步函数（批 6 第三次修正）。
   *
   * 为什么需要它：放大之后横向滚动交给了 `#app-content`（见 `styles.css` 里
   * `.reader__doc-scroll` 那段长注释），而工具栏是正文滚动容器里的第一个子元素
   * ⇒ 横向滚动时它跟着左移，工具按钮会跑出屏幕左边。
   *
   * ── 为什么不是「双轴 sticky」（试过，不行）────────────────────────────
   * `.reader__toolrail { position: sticky; top: 0; left: 0 }` 在 headless 里实测
   * `scrollLeft = 400` 时 `left` 从 36 变成 **-364** —— 横向 sticky **完全没生效**。
   * 它的粘滞参照是"最近的滚动容器"，而这一层（`.reader__doc-scroll`）两轴都不是
   * 滚动容器，真正在滚的是两代之外的 `#app-content` ⇒ sticky 找不到横向滚动口。
   * 再试了 `width: max-content` 与"宽度写成视口内容宽"两种写法，`left` 仍然跟着
   * 滚（-214 / -384）。三种都失败 ⇒ 只能用 JS 把位移抵消掉（实测 0/400/末端
   * 三个位置 `left` 恒为 36）。
   */
  private railShiftHandler: (() => void) | null = null;
  /** 「显示可点区域」开关（2026-10-22 起放进吸顶工具栏，不再挂页头）。 */
  private regionToggle: HTMLButtonElement | null = null;
  /**
   * 圈选痕迹现在是显示还是隐藏。
   *
   * 为什么状态放在 Reader 而**不是**读 DOM class：新建的手写层（滚动到新页时挂上的）
   * 要按这个值决定开层时画不画圈。读 class 也能读，但那是"从界面反推状态"，
   * 一旦 class 名改了就会静默失效（画面没圈、点也点不到，且不报错）。
   *
   * ── 2026-11-18「圈选永久保留」修复 ────────────────────────────────────
   * 这里以前是 `private showRegions = false` —— **默认关 + 不落盘**。
   * 后果：每次打开文档都回到"隐藏"，用户画过的圈看不见、点不到，
   * 主观上就是"圈选没有永久保留"（而磁盘上一条都没丢）。
   * 现在它只是**偏好内存态的镜像**：真源是 `annot-prefs.ts`（settings.json 的
   * `study_annot`，默认 `true`，按人跨文档跨重启记住）。
   * 改它的唯一入口是 `applyRegionsPref()` / `toggleRegions()`。
   */
  private showRegions = false;
  /** 已投递进卡片位的卡片数（"点一次 +1、同一处再点不增"这条断言数它）。 */
  private cardsAdded = 0;
  /**
   * 本次打开走的是哪条路径（**自检与排障的判据**）。
   *
   * ── 为什么必须能读出来 ──────────────────────────────────────────────────
   * 两条路径的 DOM 长得**几乎一样**（都是 `.study-doc__page` + 文字层），
   * 差别只在"像素从哪来"。而两者的失败形态也长得一样（都是"点不动"）。
   * 本批就是这么栽的：PDF 判据全红，而"到底走了哪条路"只能靠猜 ——
   * 最后靠**手工把懒路径关掉再跑一遍**才二分出来。那种排查方式不可持续。
   */
  private pathTaken: 'lazy' | 'eager' | 'products' = 'eager';

  /** 本次打开走的是哪条路径（只读，供自检）。 */
  get readerPath(): 'lazy' | 'eager' | 'products' {
    return this.pathTaken;
  }

  /** 最近一次成功取到的卡（自检据此读 `source` —— 它只存在于数据里，不在 DOM 上） */
  private last: ExplainCardData | null = null;
  /** 溯源高亮的摘除计时器（`unmount` 必须清 —— 否则回调打到已卸载的 DOM 上）。 */
  private hitTimers: ReturnType<typeof setTimeout>[] = [];
  /**
   * 从书架搜索结果点进来时要跳去的位置（批 3）。
   *
   * `null` = 不是搜过来的（正常打开），走位置记忆那套。
   * 非 null 时**优先**按它定位，并且完事之后把它清回 `null`
   * —— 否则以后每次刷新都会把用户拽回那条命中，他就再也翻不到别处了。
   */
  private hitWanted: { page: number; anchor: string } | null = null;
  private sourcePreview: { page: number; previous: number } | null = null;
  /** 搜索词（只用于提示"正在找「xxx」"这类文案，不参与定位）。 */
  private hitQuery = '';

  // ── 重构步骤 3 · 手写批注 ──────────────────────────────────────────
  /** 本页的批注内存态 + 落盘（**所有格式**都建：HTML 的定位根是文档容器，重构步骤 6）。 */
  private inkStore: AnnotStore | null = null;
  /** 已挂载的手写层（`unmount` 必须逐个 `dispose()` —— 观察器不会随 DOM 移除自动断）。 */
  private inkLayers: InkLayer[] = [];
  /**
   * ★ 2026-11-18 · B 步：全局圈选（Alt+1）落回本书的接单口。
   *
   * 真正"要不要落"的判断在这里（唯一执行点之一），事件配对在 `study/trace-link.ts`。
   * 这类痕迹与"工具栏画的手写笔迹"共用同一份批注数据、同一条撤销栈 ——
   * 用户眼里它就该和手画的一模一样，所以**不另存一份**。
   */
  private traceTarget: TraceTarget | null = null;
  // ── 批 9（2026-11-15）· 可编辑文本框的两层 ──────────────────────────
  /**
   * 浮层基座：把元素钉在纸上（`position: fixed` + 自己算屏幕坐标）。
   *
   * ⚠ 它挂 `this.el`（`.page.page-reader`），**不是** `.reader__doc`。
   *   理由见 `overlay.ts` 头注释与自检 `annot_layer_has_no_text_node`。
   */
  private overlay: OverlayLayer | null = null;
  /** 文本框层（外观 / 编辑 / 拖动 / 删除）。 */
  private textboxes: TextBoxLayer | null = null;
  /** 插图层（拖动 / 缩放 / 旋转 / 删除）。批 9 · 阶段 3。 */
  private images: ImageBoxLayer | null = null;
  /** 标注钉点层（单击开卡片写内容、长按拖动）。批 10 · 阶段 4。 */
  private pins: PinLayer | null = null;
  /** 「文本框」按钮（切工具态时要用它显示/隐藏）。 */
  private textboxBtn: HTMLButtonElement | null = null;
  /** 「插入图片」按钮。 */
  private imageBtn: HTMLButtonElement | null = null;
  /** 「标注钉点」按钮。 */
  private pinBtn: HTMLButtonElement | null = null;
  /** 删除提示条的定时器（`unmount` 必须清，否则回调打到已拆的 DOM 上）。 */
  private tipTimer: number | null = null;
  /** 当前工具栏模式（查看 / 笔 / 橡皮）。 */
  private inkMode: InkMode = 'view';
  private undoBtn: HTMLButtonElement | null = null;
  /**
   * 笔盒展开态（批 4）。
   *
   * 收起来的时候工具栏只占一个「笔盒」按钮的位置 —— 颜色 × 6 + 粗细 × 3
   * 一共 9 个按钮常驻会把吸顶条撑成两行，而吸顶条一高就吃掉正文可视面积。
   */
  private inkBoxOpen = false;
  /** 笔盒面板本体（`null` = 还没建过 / 当前文档没有笔）。 */
  private inkBoxEl: HTMLElement | null = null;
  /** 笔盒触发按钮（收起/展开都点它，`aria-expanded` 跟着变）。 */
  private inkBoxBtn: HTMLButtonElement | null = null;
  /** 偏好订阅的退订函数（`unmount` 必须调，否则图标在已卸载的 DOM 上乱闪）。 */
  private inkUnsub: (() => void) | null = null;
  /**
   * 「显示圈选」偏好的退订函数（2026-11-18）。
   *
   * 为什么不复用 `inkUnsub` 那条：两者订阅的是**不同的设置格**
   * （`study_ink` 记笔、`study_annot` 记圈显示）。合成一条的后果是
   * 任何一边加字段都会牵动另一边的生命周期 —— 而它们的失败后果完全不同
   * （笔坏了写不出字；显示坏了圈看不见，正是这次要根治的病）。
   */
  private annotUnsub: (() => void) | null = null;
  /**
   * 笔盒「点外面收起来」的摘除函数（批 6-⑥）。
   *
   * 为什么单独存着而不是让工具自己管：面板是**反复展开收起**的，
   * 每次展开装一套、每次收起摘一套。存不住就会出现"叠了两套监听"，
   * 症状是关一次要点两下才关得掉。
   */
  private inkBoxOutsideOff: (() => void) | null = null;
  /**
   * 当前页面的显示倍率（1 = 原来大小；`0.5`~`3`，见 `render/zoom.ts`）。
   *
   * 为什么放实例字段而不是每处现算：`−`/`+`、`Ctrl+滚轮`、恢复上次倍率三条路
   * 都要读写同一个值。各算一份的后果是"点两下 + 只涨一下"（两条路互相覆盖）。
   */
  private zoom = 1;
  /** 工具栏上显示百分比的按钮（点它 = 回到"适合宽度"）。 */
  private zoomLabel: HTMLButtonElement | null = null;
  /**
   * `Ctrl+滚轮` 的监听。同 `inkKeyHandler`：挂在 `this.el` 上会随路由清掉，
   * 但仍是显式登记 → 显式摘除，别指望 GC。
   */
  private zoomWheelHandler: ((e: WheelEvent) => void) | null = null;
  /**
   * `Ctrl+=` / `Ctrl+-` / `Ctrl+0` 的监听（批 7）。
   *
   * 挂 `document` 而不是阅读页子树：用户的手可能停在工具栏、也可能是刚离开搜索框，
   * 只在阅读页里听的话焦点在别处就按不出来。同样必须显式摘除（`detachZoom`）。
   */
  private zoomKeyHandler: ((e: KeyboardEvent) => void) | null = null;
  /** 缩放防抖定时器（150 ms：连续滚轮只落一次盘，也只重排一次）。 */
  private zoomTimer: number | null = null;
  /**
   * 双指捏合（2026-11-20，平板上唯一的"顺手"放大方式：工具栏那两颗 `+`/`−`
   * 在 10 寸屏上按一次只走 10%，捏合能一步到位）。
   *
   * 它**不是**第二条放大路：捏合松手后仍然调 `this.setZoom()`，
   * 也就是与本字段之外的所有入口共用同一个出口（`zoom.ts` 顶部那条纪律）。
   */
  private pinch: PinchZoom | null = null;
  /**
   * 上一次挂到捏合上的「画框 document」。
   *
   * ── 为什么要记着它（2026-11-24 代码评审发现的泄漏）──────────────────
   * 画框是每次渲染（`openLazyPdf` / `renderEager`）**新建**的，`attachFrameWheel`
   * 会把新的 `contentDocument` 挂到 `PinchZoom` 上。改动前只挂不摘 ⇒ 每翻一页
   * 就在 `pinch.targets` 里多留一个旧 Document：监听越积越多，而且旧 Document
   * 被数组强引用着，整份画框回收不掉（连续翻页后内存持续上涨、捏合变慢）。
   * 有了这个字段，挂新的之前先把上一次的摘掉。
   */
  private pinchDoc: Document | null = null;
  /**
   * PDF 页盒宽度的算法（`ptW × fitScale(ptW, avail, 倍率)`）。
   *
   * 只有"量得到每页 pt 尺寸"的分支才有值 —— 扫描件分支量不出（OCR 缓存里只有像素），
   * 那时保持 `null`，缩放走"按可用宽 + 画完按源像素锁定"那条老路。
   */
  private pdfWidthOf: ((page: number, availWidth: number) => number) | null = null;
  /**
   * 是否处在「适合整页」模式（批 8 · 2026-11-14 新增）。
   *
   * 为什么需要一个"模式"而不是一次性算完就算完：全屏前后可用宽从 873 变 1521，
   * 而倍率是个**固定的百分数**。用户在普通窗口里点了「适合整页」得到 53%，
   * 一进全屏窗口大了一倍，53% 的页就只剩屏幕中间一小块 —— 这正是 master 报的
   * 「全屏下缩放异常」的一半。有了这个标记，窗口一变就自动重算同一条算式。
   *
   * 什么时候退出这个模式：用户**手动**改了倍率（点 `+`/`−`、`Ctrl+滚轮`、
   * 点百分比回 100%、`Ctrl+0`）。理由是"手动"表达了明确意图，
   * 自动重算再去覆盖它就成了"我调好了它自己又变回去"。
   */
  private fitMode = false;
  /**
   * 阅读栏尺寸变化的重排（批 8）。
   *
   * 为什么用 `ResizeObserver` 盯 `#app-content` 而不是只听 `window.resize`：
   * 进/出全屏**同时**会改两件事 —— 窗口尺寸变（`window.resize` 能听到），
   * 以及侧栏 / 顶栏被 CSS 收起（这一步**不触发** `window.resize`，
   * 但可用宽确实变了 240+px）。只听 window 的话，全屏那一下内容不会重排。
   * 两个都装，互相兜住。
   */
  private hostObserver: ResizeObserver | null = null;
  /** 全屏/窗口变化后重排的防抖定时器（120 ms）。 */
  private relayoutTimer: number | null = null;
  /** `window.resize` 那条监听（与 `hostObserver` 成对装、成对摘）。 */
  private hostResizeHandler: (() => void) | null = null;
  /**
   * 上一次重排时用的可用宽。用来**跳过"宽度没变"的重排**。
   *
   * 为什么必须跳过：`relayout` 会把每页已画的 canvas 删掉重画，
   * 699 页的 PDF 一次要 3 秒以上。而 `ResizeObserver` 的典型触发场景
   * （滚动条出现/消失、页面高度微调）宽度其实没变 —— 不判这一下，
   * 用户每滚一下就卡一次。初值 `-1` 保证第一次一定放行。
   */
  private lastRelayoutAvail = -1;
  // ── 批 2-B：目录 / 缩略图面板 ─────────────────────────────────────────
  /**
   * 左侧导航面板（懒建：第一次点「目录」才造）。
   *
   * 为什么懒建：Markdown / 源码这类没有目录的文档占大多数，为它们各造一个
   * 带 12 个 DOM 节点的 aside 是纯浪费；更要紧的是 `loadOutline` 会去扫 DOM。
   */
  private nav: NavPanel | null = null;
  /** 工具栏上那个「目录」按钮（懒建后要能改它的 `aria-pressed`）。 */
  private navBtn: HTMLButtonElement | null = null;
  /**
   * 本次打开拿到的电子书目录（`renderEager` 收下的 `renderDoc` 返回值）。
   *
   * ⚠ 为什么存在实例字段：面板是**懒建**的，用户可能读半小时才点「目录」，
   *   那时 `renderEager` 早就跑完了，`outcome` 是个已经出栈的局部量。
   *   存起来，点开面板时才有东西可给。
   */
  private epubToc: EpubTocItem[] | null = null;
  /** PDF 大纲的缓存（`getOutline()` 一次解析上百条，不该每次开面板都重算）。 */
  private pdfOutlineCache: PdfOutlineNode[] | null = null;
  /**
   * 面板开着时挂的 Esc 监听（关掉就摘）。
   *
   * 为什么不常驻：常驻一个"平时什么都不做"的 document 监听，正是本项目反复踩过的
   * 漏法 —— 面板关了它还在，按 Esc 会去碰一个已经收起的面板。
   */
  private navEscHandler: ((e: KeyboardEvent) => void) | null = null;
  /**
   * 导航面板「点外面收起来」的摘除函数（批 6-⑥）。
   *
   * 与 `navEscHandler` 同一套纪律：开面板时装、关面板时摘。
   * 面板是 `position:fixed` 盖在正文上的一大块，收起后如果监听还留着，
   * 用户在正文里点一下就触发一次"关一个已经关着的面板"。
   */
  private navOutsideOff: (() => void) | null = null;
  /**
   * `Ctrl+Z` 的**窗口级**监听。
   *
   * ⚠ `Router` 切页时会清空 `#app-content`，DOM 监听随元素一起消失，但**挂在
   *   window/document 上的监听不会被清** ⇒ 必须自己登记并在 `unmount` 里移除，
   *   否则它会在下一个阅读页上重复撤销（而症状只是"撤销偶尔多退一步"）。
   */
  private inkKeyHandler: ((e: KeyboardEvent) => void) | null = null;
  /**
   * 查看态点圈弹菜单的**document 级** `click` 监听（批 6-③）。
   *
   * 同 `inkKeyHandler` 的道理：挂在 document 上，Router 切页清不掉，必须自己摘。
   */
  private regionClickHandler: ((e: MouseEvent) => void) | null = null;
  /**
   * 点空白处取消文本框选中的**document 级** `click` 监听（批 9 · 2026-11-15）。
   *
   * 同 `inkKeyHandler` / `regionClickHandler` 的道理：挂在 document 上，
   * `Router` 切页清不掉 DOM 里的它，必须自己摘。
   */
  private textboxClickHandler: ((e: MouseEvent) => void) | null = null;
  /**
   * 右键痕迹 → 「删除圈选」的**document 级** `contextmenu` 监听（2026-11-18）。
   *
   * 和 `regionClickHandler` 一样必须自己摘：`Router` 换页只清 DOM，不清监听。
   */
  private regionContextHandler: ((e: MouseEvent) => void) | null = null;
  /**
   * 鼠标在痕迹上时变手形用的**document 级** `pointermove` 监听（2026-11-19 master）。
   *
   * 三个监听一起拼成"悬停提示"这一件事，缺一条就有漏：
   *   `pointermove` ⇒ 跟着鼠标算；`scroll` ⇒ 痕迹被滚走时复原；`pointerleave` ⇒ 离开窗口复原。
   * 都挂在 document 上 ⇒ 换页必须自己摘（同 `regionClickHandler` 的道理）。
   */
  private regionHoverHandler: ((e: PointerEvent) => void) | null = null;
  private regionHoverScrollHandler: (() => void) | null = null;
  private regionHoverLeaveHandler: (() => void) | null = null;
  /** 上一帧那次 move 的坐标（rAF 合并用：一帧只算一次）。 */
  private traceHoverX = 0;
  private traceHoverY = 0;
  /** 待执行的那一帧（0 = 没有挂起的计算）。 */
  private traceHoverRaf = 0;
  /** 当前光标是不是已经处于"手形"态（只在真变的时候写 DOM）。 */
  private traceHoverOn = false;
  /**
   * 文档格式（`studyDocMeta` 的产物）。
   *
   * 为什么留一份：手写层**挂在哪**、文字层建不建、要不要走懒加载都由它决定。
   * （2026-11-18 起不再影响"圈怎么出卡" —— 那条路线已删。）
   */
  private docFormat: DocFormat = 'pdf';
  /**
   * 打开前从**清单**读到的东西（批 3）。`null` = 清单缺席，走了"解析整本"的老路。
   *
   * 为什么留一份：文字层要不要建（`scanned`）、页数（`pages`）、首页比例（`aspect`）
   * 都在里面 —— 收尾阶段判"这份文档该不该有文字层"时不必再问后端一次
   * （那一次对 PDF 是整本 `pdf_extract`，699 页 ≈1 s）。
   */
  private prep: DocPrepInfo | null = null;
  /**
   * 本次打开**预期**会有文字层（原生文字层 PDF 的懒路径）。
   *
   * 为什么需要这个标记：文字层改成"翻到哪建哪"之后，打开动作结束的那一刻
   * DOM 里**必然**还没有文字（首屏几页的文字层是异步补上的）。若照旧拿
   * `doc.textContent === ''` 判"这份文档没有文字"，每一本正常书都会弹
   * 「这份文档没有可提取的文字」—— 把正确功能报成故障（静默失效的反向版本：
   * 一个响亮的假警报，同样有害）。
   */
  private lazyExpectsText = false;

  /** 渲染（含叠加层）完成时兑现；失败时也兑现（错误已画在页面上）。 */
  readonly ready: Promise<void>;

  constructor(container: HTMLElement, docPathOverride?: string) {
    this.root = container;
    // `docPathOverride` 只给自检用：自检要在**离屏宿主**里实例化同一个组件
    // （这样测的是生产组件本身，不是一份平行实现），而离屏宿主不在路由上，
    // 拿不到 `location.hash` 里的 `doc`。
    this.docPath = docPathOverride ?? parseHash().params.get('doc');
    // ── 批 3：从书架搜索结果点进来的定位信息 ──────────────────────────
    // 只认 hash 里的三个参数，且**只在真的来自搜索时**才带走（`hitPage`/`hitAnchor` 至少有一个）。
    // 为什么不用 `startup` 之类的全局变量传：阅读页会被刷新（Ctrl+R 也行）、
    // 也会被"后退/前进"重新进入，走地址栏是唯一不会丢的做法。
    //
    // ⚠ 它**优先于**位置记忆：用户明确点的是"这一处命中"，
    //   再把他送回上次读到的地方就是答非所问。见 `restoreReadPosition` 的早退。
    const q = parseHash().params;
    if (!docPathOverride) {
      const hp = Number.parseInt(q.get('hitPage') ?? '', 10);
      const ha = (q.get('hitAnchor') ?? '').trim();
      if (Number.isFinite(hp) && hp > 0) this.hitWanted = { page: hp, anchor: ha };
      else if (ha !== '') this.hitWanted = { page: 0, anchor: ha };
      this.hitQuery = (q.get('hitQuery') ?? '').trim();
      if (q.has('preview') && hp > 0 && Number.isSafeInteger(hp)) {
        this.sourcePreview = { page: hp, previous: Number(q.get('preview')) || 0 };
      }
    }
    this.el = document.createElement('div');
    this.el.className = 'page page-reader';
    this.root.appendChild(this.el);
    this.ready = this.docPath ? this.renderDoc(this.docPath) : this.renderEmpty();
  }

  // ── 供自检读取的内部状态（只读） ───────────────────────────────────
  get docEl(): HTMLElement | null {
    return this.docHost;
  }
  /**
   * 当前悬浮卡的浮层根（自检用）；没开卡时 `null`。
   *
   * 旧名 `panelEl` 指的是右栏那个常驻 `<aside>` —— 右栏已删（2026-10-22 拍板），
   * **改名而不是留着旧名**：还叫 panel 会让人以为那栏还在，照着它写断言的人
   * 会去等一个永远为 null 的东西。
   */
  get floatEl(): HTMLElement | null {
    return this.el.querySelector<HTMLElement>(`.${FLOAT_LAYER_CLASS}`);
  }
  /**
   * 提示条的根（自检用）；页面没建好时 `null`。
   *
   * 为什么自检需要它：一批失败/加载态的文案（"正在识别圈选的内容…"、
   * "这张卡已不在记忆库中…+重新圈选"）现在落在提示条上而**不在卡片里**
   * —— 它们出现的时刻恰恰是卡还没出或压根出不了。自检若还去卡片位找
   * 「重新圈选」按钮，会永远找不到（而功能其实是好的）。
   */
  get noticeEl(): HTMLElement | null {
    return this.notice;
  }
  get cards(): number {
    return this.cardsAdded;
  }
  /** 最近一次取到的卡（自检用；`null` = 还没成功取过）。 */
  get lastCard(): ExplainCardData | null {
    return this.last;
  }
  /** 当前带 `.hit` 的元素数（S8-2 的"高亮出现"就是它 ≥ 1）。 */
  hitCount(): number {
    return this.el.querySelectorAll(`.${HIT_CLASS}`).length;
  }

  private async renderEmpty(): Promise<void> {
    this.el.innerHTML = t('reader.renderEmpty.01');
  }

  private async renderDoc(path: string): Promise<void> {
    this.el.textContent = '';
    // 换文档时把上一本的目录/缩略图缓存清掉（2026-11-13 批 2-B）：
    // 不清的话，打开新的书会先闪一下上一本的章节名，然后才被替换。
    this.resetNavState();

    // ── 阅读页专属：去掉 `.app-content` 的上内距（2026-11-19）──────────────
    // 工具栏要贴住顶栏底（见下面 `rail` 那段注释）。24px 上内距属于滚动内容的
    // 第一寸，sticky 的 `top: 0` 贴的是内边距盒子 ⇒ 不摘掉它，那 24px 的缝永远在。
    // 只在阅读页加、`unmount()` 摘，别的页面（卡片区/设置/书架）保持原样。
    this.root.classList.add('app-content--reader');

    const head = document.createElement('div');
    head.className = 'page-reader__head';
    const name = document.createElement('h1');
    name.className = 'page-title';
    name.textContent = baseName(path);
    head.appendChild(name);
    this.el.appendChild(head);

    // 顶栏开关：把默认无痕的锚点**临时显形**（契约 §二.2）。
    // 放在顶栏而不是卡片位：它是"看原文"的辅助，不属于"看解释"。
    // ── 可见进度（master 明确要求）──────────────────────────────────────
    // 「上传快但没渲染」是最差的形态：用户不知道是该等、还是坏了。
    // 699 页要 ~70 s ⇒ **必须**把"还要多久"显式化。
    // 分两段：① 渲染（总页数已知 ⇒ 确定进度）② OCR（只做可见页 ⇒ 报已识别页数）。
    const prog = document.createElement('div');
    prog.className = 'reader__progress';
    prog.setAttribute('role', 'status');
    prog.setAttribute('aria-live', 'polite');
    const pbar = document.createElement('div');
    pbar.className = 'reader__progress-bar';
    const pfill = document.createElement('i');
    pbar.appendChild(pfill);
    const ptext = document.createElement('span');
    ptext.className = 'reader__progress-text';
    prog.appendChild(pbar);
    prog.appendChild(ptext);
    head.appendChild(prog);
    this.progressEl = prog;
    this.progressFill = pfill;
    this.progressText = ptext;
    this.setProgress('render', 0, 0);

    const toggle = document.createElement('button');
    toggle.type = 'button';
    toggle.className = 'reader__tool reader__toggle';
    // ── 批 7（2026-11-14）：从文字「显示圈选」改成图标 ─────────────────────
    // 吸顶条上一排十来个按钮，全是文字的话一排放不下 6 个就折行。字进 `data-tip`
    // （悬停浮出来），图形留在按钮上。图标含义：虚线圈 = 圈出来的那一块。
    // ⚠ 类名 `reader__toggle` **必须保留**：`selftest/study.ts` 靠它取这颗按钮
    //   来验"圈选痕迹能不能摊出来/收起来"，改名就整条自检变红。
    toggle.innerHTML = iconSvg('region');
    toggle.dataset.tip = t('reader.renderDoc.01');
    toggle.setAttribute('aria-label', t('reader.renderDoc.02'));
    // 初值写 false 只是占位：真正的状态由 `applyRegionsPref()` 在 `renderDoc` 里
    // 按 `study_annot` 偏好盖上（2026-11-18 起默认是**开**）。不留占位的话，
    // 偏好读回来之前那一小段里 `aria-pressed` 会与真实状态不一致。
    toggle.setAttribute('aria-pressed', 'false');
    toggle.addEventListener('click', () => this.toggleRegions());
    // ⚠ 2026-10-22：`toggle` 不再挂到 `head` 上 —— 它要进**吸顶工具栏**
    //   （见下面 `buildAnnotToolbar` 的 `rail`）。这里只是先造出来交给它。
    // 批 6-③：它现在叫「显示圈选 / 隐藏圈选」，管的是**整页圈选痕迹的显隐**
    //   （master：「查看和显示可点区域合并为一个显示圈选键，点击会显示圈选过的
    //   内容或隐藏圈选痕迹」）。
    // ★ 2026-11-18 ·「圈选永久保留」修复：默认从**隐藏**改成**显示**，并且**按人记住**
    //   （`study_annot.showRegions` 走 settings.json）。改的理由是实测证据：
    //   以前默认关 ⇒ 用户画完圈松手当刻屏幕上就变空白（实测 1200 → 0 像素），
    //   不按这颗按钮永远看不见、也点不到 ⇒ 主观上就是「圈根本没保留」。
    //   现在是「一打开就看得见」，按一下才是"平时读原文要干净"的选项。
    this.regionToggle = toggle;

    const reader = document.createElement('div');
    reader.className = 'reader';
    this.el.appendChild(reader);

    const main = document.createElement('div');
    main.className = 'reader__main';
    const scroll = document.createElement('div');
    scroll.className = 'reader__doc-scroll';
    // ── 吸顶工具栏：2026-11-19 起挪到**页面第一行**（`.page-reader` 的直接子元素）──
    // master 原话：「把学习区的工具栏移动到紧贴上框，不要留空隙」。
    // 挪之前的实测（隔离实例 1200×760 @dpr1.25）：`.app-content` 有 24px 上内距，
    // 工具栏又在 `.page-reader__head`（文件名行，58px）之后进了滚动容器 ⇒ 吸顶后停在
    // y=76，而顶栏底是 52，中间那 24px 的空隙正是用户看到的那道缝。
    // 两条一起改才贴得上：① DOM 上把它提到 `head` 之前；② 阅读页这一支去掉
    // `.app-content` 的上内距（`.app-content--reader`，见 `styles.css`）。
    // 只改 `top: -24px` 不行 —— 父容器 `overflow-y: clip` 会把 sticky 的负偏移裁掉一半。
    const rail = document.createElement('div');
    rail.className = 'reader__toolrail';
    rail.dataset.role = 'reader-toolrail';
    this.el.insertBefore(rail, head);
    this.toolrail = rail;
    if (this.sourcePreview) {
      const preview = document.createElement('div');
      preview.className = 'source-preview';
      preview.append(t('learn.previewPage', { n: this.sourcePreview.page }));
      const back = document.createElement('button');
      back.type = 'button';
      back.textContent = this.sourcePreview.previous > 0
        ? t('learn.backPage', { n: this.sourcePreview.previous }) : t('reader.buildBackButton.02');
      back.onclick = () => {
        location.hash = this.sourcePreview?.previous
          ? '#/study/read?doc=' + encodeURIComponent(path) : '#/study';
      };
      const keep = document.createElement('button');
      keep.type = 'button';
      keep.textContent = t('learn.keepReading');
      keep.onclick = () => this.endPreview();
      const card = document.createElement('button');
      card.type = 'button';
      card.textContent = t('learn.backCard');
      card.onclick = () => {
        if (!backToLinkedCard()) location.hash = '#/cards';
      };
      preview.append(card, back, keep);
      rail.append(preview);
    }

    // 提示条（"正在识别…""没存住"这类还没有卡时要说的话），默认空、不占高度。
    const notice = document.createElement('div');
    notice.className = 'reader__notice';
    notice.dataset.role = 'reader-notice';
    notice.hidden = true;
    rail.appendChild(notice);
    this.notice = notice;

    const doc = document.createElement('div');
    doc.className = 'page-reader__doc reader__doc';
    scroll.appendChild(doc);
    main.appendChild(scroll);
    reader.appendChild(main);
    this.docHost = doc;



    // ── 卡片位已删除（2026-10-22 拍板）──────────────────────────────────
    // 旧版这里建 `aside.reader__card` 当右栏。现在卡片是**页面中央的浮层**，
    // 由 `openFloatCard(this.el, ...)` 按需创建 ⇒ 页面初始化时**不存在**任何卡片容器。
    // 这也是"一次只显示一张"能成立的前提：没有常驻容器，就不可能有残留第二张。


    try {
      // ── 批 3（打开就是成品）：先读**清单**，读不到才回落"解析整本" ──────────
      // 改建前这里第一句就是 `await studyDocMeta(path)`，对 PDF 走 `lopdf` 整本解析
      // （真书实测 153–203 ms，**每次开书都跑一遍**，而它只需要一个数字：页数）。
      // 现在：加工时已把「页数 / 是不是扫描件 / 首页比例 / 做完了没有」冻在盘上，
      // 打开只读一个几十字节的 json。清单缺席（老文档、从没加工过）才走老路。
      const prep = await studyDocPrep(path).catch((e) => {
        console.warn(`[ui:reader] 读清单失败，回落到解析文档：${String(e)}`);
        return null;
      });
      const meta: DocMeta =
        prep && prep.pages > 0
          ? {
              format: prep.format,
              bytes: prep.bytes,
              pages: prep.pages,
              tables: null,
              images: null,
            }
          : await studyDocMeta(path);
      const tag = document.createElement('span');
      tag.className = 'page-reader__meta';
      tag.textContent = `${formatLabelOf(meta.format)} · ${meta.format}`;
      // 2026-10-22：`toggle` 已搬进吸顶工具栏 ⇒ 这里不再有"插在开关前面"这回事，
      // 直接接在页头末尾。页头现在只剩「文件名 / 进度 / 格式标签 / 种类图例」，
      // 而且**整体随正文滚走**（拍板「只钉工具栏，文件名让位给正文」）。
      head.appendChild(tag);
      head.appendChild(makeKindLegend());

      this.docFormat = meta.format;
      this.prep = prep;

      // ── 重构步骤 3 · 手写批注的入口（**必须早于渲染**）──────────────────
      // 手写层是在渲染过程中**逐页**挂上去的（eager 的 onPage / lazy 的 onPainted，
      // 与区域层完全对称）⇒ store 必须在渲染开始之前就绪，否则那些回调里是 null。
      // ── 重构步骤 6：**所有格式**都建 store + 工具栏（不再是"仅 PDF"）────
      // md/txt/html/docx 没有页盒，但排版宽度已在步骤 6 锁死（见 `styles.css` 的
      // `--reader-doc-width`）⇒ 定位根换成**整个文档容器**，归一化坐标同样稳定。
      // 手写层只是"矢量叠加层"，不需要像素（见计划 §3.1b），所以 HTML 上一并开通。
      // ⚠ 出卡路径按格式分流：PDF 递整页 PNG（多边形抠图），HTML 递内容载荷。
      this.inkStore = new AnnotStore(path);
      // ── 批 9（2026-11-15）：批注浮层的两个"层"（文本框 / 以后的图片与钉点）──
      // 建在 store 之后、渲染开始之前。理由：
      //   ① `mountInkForPage` 是渲染过程中**逐页**回调的，"这一页有哪些框"
      //      也必须跟着逐页跑 —— 与手写层完全对称；统一在渲染前就绪就不用到处判空。
      //   ② `TextBoxLayer` 要拿着 `AnnotStore`，store 必须先存在。
      //
      // ⚠ 挂 `this.el`（`.page.page-reader`），**不是** `this.docHost`（`.reader__doc`）。
      //   理由见 `overlay.ts` 头注释：框里是几百个字，塞进 `.reader__doc` 子树会让
      //   自检 `annot_layer_has_no_text_node` 当场变红，而画面毫无异常。
      // ⚠ 滚动容器传 `this.root`（`#app-content`）：真正在滚的是它，
      //   `.reader__doc-scroll` 的 `overflow-y` 是 `clip`，自己不发 scroll 事件。
      this.overlay = new OverlayLayer(this.el, this.root);
      this.textboxes = new TextBoxLayer(
        this.overlay,
        this.inkStore,
        () => this.refreshUndo(),
        (text) => this.tip(text),
      );
      // 批 9 · 阶段 3：插图层与文本框层**并列**，共用同一个浮层基座。
      // 分开成两个类而不是合成一个：它们失败的样子完全不同
      // （文本框坏了是"字打不进去"，图片坏了是"拖不动/转反了"），
      // 而且 `imagebox.ts` 比 `textbox.ts` 多两套手柄，混在一个类里会越写越难读。
      this.images = new ImageBoxLayer(
        this.overlay,
        this.inkStore,
        () => this.refreshUndo(),
        (text) => this.tip(text),
      );
      // 批 10 · 阶段 4：钉点层，第三个并列的浮层使用者。
      // 它自己不管尺寸（屏幕恒定 22px 由 `overlay.fixedPx` 兜），只负责
      // "点开写内容 / 长按拖动 / 换图标样式"这三件事。
      this.pins = new PinLayer(
        this.overlay,
        this.inkStore,
        () => this.refreshUndo(),
        (text) => this.tip(text),
      );
      this.buildAnnotToolbar(head);
      // 批 6 第三次修正：横向滚动时把工具栏拉回原位（放大后才会用到）。
      // 建在这里而不是 `buildZoomControls` 里，因为 `this.root` 的 scroll 监听
      // 与缩放无关 —— 任何文档放大之后横滚都要用到它。
      this.watchToolrailShift();
      // 批 8：盯「可用宽」的变化（窗口拉大、进出全屏）并在之后重排。
      // 建在这里的理由与上面那条一样 —— 与文档内容无关，只与"这一页活着"有关。
      this.watchHostSize();

      // ── ★ 批 12：把「用户自己动过页面」这条线从这一刻就盯上 ──────────────
      // 为什么要从这么早就盯：699 页的书只能一次性渲完（55~60 秒），主恢复流程
      // 排在渲染**之后**才启动。若等它启动时再记基准，用户早已滚动过，基准就
      // 变成"他滚完之后的位置" ⇒ 守卫永远判"没动过"。实测（第 10 秒滚到 6000）：
      //   distinctPositions = [6000, 22507]  ← 第 51 秒末页出现时仍被拽回。
      //
      // ★ 认**手势**而不是认位置变化（第一版就是栽在这里，必须记住）：
      // 早鸟跳转是我们自己写 `scrollTop` 的，第一版按"位置变了 >8px"判断，
      // 于是自己的跳转立刻把 `userScrolled` 置真 ⇒ 主恢复流程提前洗手，
      // 落点停在按 100% 算出的 24966（正确应是 90% 下的 22507，差 2459px），
      // 而且**看起来完全正常**，极难发现。
      // 现在只认能证明用户意图的事件：滚轮 / 触摸拖拽 / 翻页键 / 拖滚动条。
      // 布局变化（倍率落地、页盒追加）与我们自己写 scrollTop 都不产生这些事件。
      this.userScrolled = false;
      this.detachUserGestureWatch();
      const gesture = () => {
        this.userScrolled = true;
      };
      const onKey = (e: KeyboardEvent) => {
        // 只有翻页类按键算；输入法/输入框里的键不算（用户在标注框里打字不是翻页）。
        if (Reader.PAGE_KEYS.has(e.key)) this.userScrolled = true;
      };
      const onPointer = (e: PointerEvent) => {
        // 只有按在**滚动条那一竖条**上才算拖滚动条；按正文是标注/选词，不算翻页。
        const box = this.root.getBoundingClientRect();
        if (e.clientX >= box.right - 20) this.userScrolled = true;
      };
      const bind = (
        type: string,
        fn: EventListener,
      ): void => {
        this.root.addEventListener(type, fn, { passive: true });
        this.userGestureOff.push(() =>
          this.root.removeEventListener(type, fn, {
            passive: true,
          } as AddEventListenerOptions),
        );
      };
      bind('wheel', gesture);
      bind('touchmove', gesture);
      bind('keydown', onKey as EventListener);
      bind('pointerdown', onPointer as EventListener);

      const tOpen = performance.now();
      // ── ★ 2026-11-18「圈选永久保留」修复：**建层之前**先把「显示圈选」偏好读出来 ──
      // 为什么必须排在这里（而不是在 `mountInkForPage` 里各读一次）：
      //   手写层是在渲染过程中**逐页挂上去**的（成品页、懒路径、急路径都会挂）。
      //   如果让每一层自己去 await 偏好，页就绪的先后会决定"哪几层先按默认画、
      //   再被改成偏好值"——屏幕上表现为圈**闪一下**，甚至画完圈之后才闪完。
      //   在第一次 `await` 之前把它读好，后面所有层拿到的都是最终值，一次都不闪。
      // 代价：多一次 `get_settings` IPC（与 `loadInkPrefs` 同源，已带 if(loaded) 短路）。
      // 失败也不会拖垮打开流程 —— `loadAnnotPrefs` 内部把失败收敛成"显示圈"。
      await loadAnnotPrefs();
      this.applyRegionsPref();
      // ── ★ 阶段 1A（2026-11-15）：连续文档走「成品页」这条链 ────────────────
      // md / txt 不再"每次打开现排一遍"，而是：
      //   ① 有成品 ⇒ 直接把排好的页摆出来（不读正文、不重排 ⇒ 拉窗口正文不动）；
      //   ② 没成品 ⇒ 排一次、边排边落盘，下次就秒开。
      // 这条链取代原来的 eager 渲染，所以放在 `openLazyPdf` 之前 ——
      // 它只接管 md/txt，其余格式（含 PDF）原样往下走。
      if (PRODUCT_FORMATS.has(meta.format)) {
        this.pathTaken = 'products';
        const at = Date.now();
        // 页宽：**第一次**排版才量当前可用宽，之后一律用清单里那个固定值。
        // 这正是"拉到多宽都不重排"的实现方式（见 `render/products.ts` 文件头）。
        const avail = this.measureAvailWidth();
        const took = await this.renderProductPages(
          doc,
          path,
          meta.format as ProductFormat,
          avail,
        );
        log(
          `[ui:reader] 成品页就绪 ${Math.round(performance.now() - tOpen)} ms` +
            `（${took.pages} 页、${took.mode === 'hit' ? '直接摆出来' : `排版用时 ${Date.now() - at} ms`}）`,
        );
      } else if (await this.openLazyPdf(doc, meta, path)) {
        this.pathTaken = 'lazy';
        // 懒路径：骨架已就绪，**没有读文档字节、也没有渲任何一页的成品**
        log(
          `[ui:reader] 懒路径就绪 ${Math.round(performance.now() - tOpen)} ms` +
            `（${meta.pages ?? 0} 页、位图 ${this.lazy ? '有' : '无'}）`,
        );
      } else {
        this.pathTaken = 'eager';
        // ── ★ 批 12（2026-11-15）：先把"跳回上次那页"这条支线拉起来 ─────────
        // 一次性渲完那条路，699 页实测要 **55~60 秒**。原来恢复位置排在
        // `await this.renderEager(...)` **之后** ⇒ 这近一分钟里用户一直停在
        // **第 1 页**，看着像"位置根本没记住"。真机取样（rAF 逐帧）：
        //   [{ms:6, st:0}, {ms:57921, st:38}] —— 前 57.9 秒 `scrollTop` 恒为 0。
        //
        // 现在让它在渲染**同时**就开始等："第 N 页的页盒一出现就跳过去"。
        // 页盒是**按顺序逐页 append** 的（实测已存在页不会位移：`p3top` 全程
        // 恒 2722），所以第 21 页出现时它的位置就已经是最终位置，早跳不会错。
        // 主恢复流程（下面那段 `restoreZoom → restoreReadPosition`）**原样保留**，
        // 到那时再跑一次是幂等的：同一页、同一偏移，落点相同。
        void this.restorePositionEarly(path);
        await this.renderEager(doc, meta.format, path);
      }


      // ── 原生文字层 PDF：文字层改成**翻到哪建哪**（批 3 · master 拍板）────────
      // 改建前这里是**一次建全**：`for (i in pages) await buildPdfTextLayerInto(...)`，
      // 699 次串行 await（每次 `getPage` + `getTextContent` + `new TextLayer().render()`
      // + 往 DOM 里塞成百上千个绝对定位 span）⇒ 打开后界面要顿挫**几十秒**。
      // 那正是 master 报的「打开文档后极为卡顿，整个应用都开始卡顿」的一半。
      //
      // master 的取舍（2026-10-22）：「翻到哪建哪」可以接受，代价是新翻到的页
      // 选字会晚几十毫秒。⇒ 现在文字层由 `onPainted`（那一页画出来之后）按页建，
      // 见 `openLazyPdf` 里的钩子。**打开动作不再触碰任何一页的文字层**。
      //
      // ⚠ 已知代价（如实记在这里，不隐瞒）：打开瞬间"正文全文"不是完整可选的 ——
      //   首屏那几页要先画出来、再建文字层。判据 `text_layer_is_built_lazily`
      //   钉住「这里不许再出现一次建全的循环」。

      // 重构步骤 3：手写层（含步骤 4 的套索）的**补漏遍历** ——
      //   eager 路径的逐页回调已挂过；这里兜住"没走回调"的调用方（幂等）。
      // ⚠ 重构步骤 2′：原来它前面还要 `buildRegionLayer(doc)`（热区补漏），随自动检出一并删除。
      this.mountInkLayer(doc);
      // ── 懒路径：文字层就位之后**才开始**观察可见性 ─────────────────────────
      // 顺序不能反：位图的自动落盘与手写层的挂载都发生在"这一页画出来之后"，
      // 而观察器一启动第一屏那几页就会立刻画 ⇒ 先建文字层，页面一出现就是完整的。
      this.lazy?.start();
      // 「打开完成」= **首屏可见**，不是"骨架摆好了"。
      // 不等的话，调用方（尤其是自检）会在还没有任何像素的时刻去量几何、挂热区 ——
      // 量到的是 0×0，而画面上看着正常（实测让 G3 的 PDF 判据时红时绿）。
      if (this.lazy) await this.lazy.firstPaint;
      // ── 批 6-①：网页 / 电子书的画框内部也接上 Ctrl+滚轮 ──────────────────
      // 必须等到这里：`attachFrameWheel` 要取 `frame.contentWindow`，画框的
      // `srcdoc` 没 load 完时它还是 null，挂上去等于没挂。
      // 非画框类文档（PDF / md / Word…）里这行什么都不做，只是找不到 `.study-doc__html-frame`。
      this.attachFrameWheel();
      // ── 阅读页**不做加工**（2026-09-29 交付口径调整；步骤 2′ 之后连「制作」都没了）──
      // 需求原话：「不要打开文档就渲染加工了」。⇒ 这里**不做任何加工**：
      //   识别已删、公式预转 / 图区落盘随「制作」一起取消；阅读页只负责"看"，
      //   顺手把滚过的页位图存下来（那是**显示**的缓存，不是加工）。
      //
      // ── 判据用**渲染结果**，而不是某个后端字段 ───────────────────────────
      // 「静默的空页面是本项目最忌讳的形态」⇒ 一个字都没有时必须说清"为什么、
      // 那还能怎么用"（结论：套索仍可用，因为它完全不依赖文字层）。
      this.setProgress('done', 0, 0);
      try {
        // ⚠ 批 3 的连带修正：文字层改成"翻到哪建哪"之后，**打开动作结束的那一刻
        //   DOM 里还没有文字**（首屏几页的文字层是异步补上的）。若照旧用
        //   `doc.textContent === ''` 判"这份文档没有文字"，会在**每一本正常书**
        //   上都弹「这份文档没有可提取的文字」—— 把一个正确功能报成故障。
        //   ⇒ 判据收窄到"这份文档本来就该没有文字层"（扫描件 / 没走懒路径）。
        //   原生文字层 PDF 的结论来自 `scanned === false`（文件里确实抽得出字），
        //   比"此刻 DOM 里有没有 span"更准。
        //
        // ── ★★ 2026-11-15 批 12：这个提示一直在**说假话** ──────────────────
        // 实测两条误报：
        //   ① `样例-空文件.txt`（0 字节）显示「这是一份扫描件 —— 没有可提取的
        //      文字层……用工具栏的「套索」圈住……」—— 一个 0 字节的 txt 既不是
        //      扫描件、也没什么可圈的；
        //   ② `样例-网页.html` 显示「这份文档没有可提取的文字，暂时点不动。」
        //      —— 网页明明**好好地画出来了**，只是正文在 iframe 里、父文档
        //      `textContent` 天然是空的。
        //
        // 根因：这个判断把三件**完全不同**的事混成了一件 ——
        //   · 文件本身是空的（0 字节）；
        //   · 内容在画框里，父文档取不到文字（网页 / 电子书）；
        //   · 真的没有文字层（扫描件）。
        // 现在分开判，各说各的真话。顺序也有讲究：**先判格式与空文件**，
        // 再去问后端"是不是扫描件"（那一问对 PDF 是整本 pdf_extract，别白付）。
        const expectsTextLayer = this.lazyExpectsText;
        const renderedText = (doc.textContent ?? '').trim();
        // 「文字天然不在父文档里」的三类：网页（iframe）、电子书（iframe）、
        // 演示文稿与表格（渲染成独立容器，虽然同在父文档里也不该按"没字"论处）。
        const textLivesElsewhere =
          meta.format === 'html' ||
          meta.format === 'epub' ||
          meta.format === 'slides' ||
          meta.format === 'sheet';
        const fileIsBlank = meta.bytes === 0;
        if (fileIsBlank) {
          // 空文件：如实说"这个文件是空的"，并且**不给套索指引**
          // （对着空气圈选只会让人更困惑）。
          this.showNotPrepared(false, undefined, true);
        } else if (!expectsTextLayer && !textLivesElsewhere && renderedText === '') {
          // ⚠ 这里必须保持两处 `showNotPrepared(` 调用（后端判据
          //   `the_notice_survives_a_failing_scan_check` 数的是 ≥2 处）——
          //   这一处是"判断成功"的正常出口，`catch` 里那一处是失败兜底。
          // `studyDocIsScan` 答的是**固有属性**（原生有没有文字层），
          // 用来区分"扫描件"（可以套索圈选）与"真·无文字"（如实说清）。
          //
          // ⚠ 批 3：清单里已判过就直接用（`scanned !== null`）—— 这一问对 PDF
          //   是整本 `pdf_extract`（699 页 ≈1 s），不该在打开链的收尾再付一次。
          const scan =
            this.prep && this.prep.scanned !== null
              ? this.prep.scanned
              : await studyDocIsScan(path);
          this.showNotPrepared(scan);
        }
      } catch (e) {
        console.warn(`[ui:reader] 判断"是否扫描件"失败：${String(e)}`);
        // ⚠ 静默失效防护（C-桌面端-01 · P1 批 · 2026-10-02）：原来这里**只有**上面那行
        //   `console.warn` ⇒ `studyDocIsScan` 一失败，提示**整块不出现**，
        //   用户看到的是**一片空白、零解释** —— 而上面 6 行自己写着
        //   「静默的空页面是本项目最忌讳的形态」⇒ **这条 catch 恰好造出了它警告的形态。**
        //
        //   为什么失败也能如实显示：「**有没有可提取的文字**」此时**已经确定**
        //   （`doc.textContent` 为空，进到这里才抛的错），失败的只是
        //   「扫描件 / 真·无文字」这个**区分** ⇒ 所以按「无文字」显示是**如实的**，
        //   再把失败原因一并带上去（不隐瞒、也不假装知道）。
        this.showNotPrepared(false, errText(e));
      }
      log(
        `[ui:reader] 渲染完成 format=${meta.format} bytes=${meta.bytes} ` +
          `path=${this.pathTaken}`,
      );
      // ── B6：先把滚动监听挂上，再恢复上次位置 ────────────────────────────
      // 顺序不能反：恢复位置本身会触发一次 scroll，监听先就位才能把它记成
      // "当前页"，否则 `lastPosSig` 会一直停在空串，第一次真滚动才算数。
      this.watchReadPosition(path);
      // 2026-11-13（1-B）：把"立刻存一次"登记出去，让切后台/窗口被藏时也能存上。
      // 必须挂在这之后：`watchReadPosition` 只挂监听、不产生回调，先登记没有副作用，
      // 但放在后面读起来是"监听就位了、才有东西可存"的顺序。
      this.backgroundFlusher = () => this.persistForBackground();
      registerPosFlusher(this.backgroundFlusher);

      // ── ★ 2026-11-18 · B 步：登记「当下正在读的这本书」──────────────────
      //
      // 全局圈选（Alt+1）松手那一刻，`trace-link.ts` 会带着**已经换算成 CSS 像素**
      // 的外轮廓找到这里，由这里回答两件事：
      //   ① 这块区域算不算"圈的就是这一页"（覆盖率 ≥ 80%，且只压一页）
      //   ② 算的话，怎么把它变成一条正常的书页痕迹
      //
      // 为什么换算（屏幕物理像素 → 页内比例）必须在这里做：只有这里知道每一页
      // 现在在屏幕上的矩形、以及缩放后的实际宽高。放到后端做就要跨语言来回对，
      // 出错时还查不出来（见 B 步调研报告的做法对比）。
      //
      // ⚠ 纪律（master 拍板「拿不准就不落」）：下面每一条 return null 都是
      //   "照常出卡、但不留线"，并且**不弹提示** —— 只写一行后台日志。
      this.traceTarget = {
        prepare: (ev: TraceCapturedEvent, cssPoints: [number, number][]): TraceCommit | null => {
          const store = this.inkStore;
          if (!store) {
            log(`[TRACE] seq=${ev.seq} 不落痕迹：批注存储还没就绪`);
            return null;
          }
          if (this.inkLayers.length === 0) {
            log(`[TRACE] seq=${ev.seq} 不落痕迹：这本书还没有可落痕迹的纸面`);
            return null;
          }
          // 找出"被圈中的那一页"：覆盖率最高、且 ≥ 80% 的那一页。
          // 跨两页 ⇒ 没有任何一页能到 80% ⇒ 自动不落（master 拍板的第 2 条）。
          let best: { layer: InkLayer; pageEl: HTMLElement; ratio: number } | null = null;
          for (const layer of this.inkLayers) {
            const pageEl = layer.canvasEl.closest<HTMLElement>('.study-doc__page') ?? this.docHost;
            if (!pageEl) continue;
            const r = pageEl.getBoundingClientRect();
            if (r.width <= 0 || r.height <= 0) continue;
            const ratio = coverageInRect(cssPoints, {
              left: r.left,
              top: r.top,
              right: r.left + r.width,
              bottom: r.top + r.height,
            });
            if (!best || ratio > best.ratio) best = { layer, pageEl, ratio };
          }
          if (!best || best.ratio < 0.8) {
            log(
              `[TRACE] seq=${ev.seq} 不落痕迹：圈的区域没有主要落在某一页里（最高覆盖率 ${(
                (best?.ratio ?? 0) * 100
              ).toFixed(0)}%，须 ≥ 80%）`,
            );
            return null;
          }
          const rect = best.pageEl.getBoundingClientRect();
          // 屏幕 CSS 坐标 → 页内比例坐标（与手画痕迹**同一套**归一化口径）。
          const poly: [number, number][] = cssPoints.map(([x, y]) => [
            Math.min(1, Math.max(0, (x - rect.left) / rect.width)),
            Math.min(1, Math.max(0, (y - rect.top) / rect.height)),
          ]);
          let minX = Infinity;
          let minY = Infinity;
          let maxX = -Infinity;
          let maxY = -Infinity;
          for (const [x, y] of poly) {
            if (x < minX) minX = x;
            if (y < minY) minY = y;
            if (x > maxX) maxX = x;
            if (y > maxY) maxY = y;
          }
          const wCss = (maxX - minX) * rect.width;
          const hCss = (maxY - minY) * rect.height;
          if (wCss < 16 || hCss < 10) {
            log(
              `[TRACE] seq=${ev.seq} 不落痕迹：圈太小（${wCss.toFixed(0)}×${hCss.toFixed(
                0,
              )} 像素，须 ≥ 16×10）`,
            );
            return null;
          }
          const page = best.layer.pageNo;
          return {
            reason: t('reader.renderDoc.03', { page: page, p1: (best.ratio * 100).toFixed(0), length: poly.length }),
            commit: async (code: string, title: string): Promise<void> => {
              try {
                // ⚠ 顺序：先 `addLasso`（它在撤销栈里留一格"加圈之前"的快照），
                //   再 `setLassoCard` 回填编号（回填**不入**撤销栈，见该方法的注释）。
                //   顺序反了的话，Ctrl+Z 一次会把编号擦掉而不是把圈撤掉。
                const id = await store.addLasso(page, poly);
                await store.setLassoCard(page, id, null, code);
                for (const l of this.inkLayers) {
                  if (l.pageNo === page) l.redraw();
                }
                this.refreshUndo();
                log(`[TRACE] 已在第 ${page} 页落下痕迹（code=${code}，标题「${title}」）`);
              } catch (e) {
                // 落痕迹失败**绝不能**影响已经出好的卡：只留日志。
                log(`[TRACE] 落痕迹失败（卡不受影响）：${String(e)}`);
              }
            },
          };
        },
      };
      registerTraceTarget(this.traceTarget);
      // ── 批 2-A：先复原倍率，再复原读到哪 ─────────────────────────────────
      // 顺序不能反：页盒的宽高是**按倍率算出来的**，倍率没落下去时
      // `scrollHeight` 还是 100% 的那份 ⇒ 按比例算出的落点在 200% 下会差一倍。
      // 两步都是异步的（要读存档），所以串起来跑，而不是各自 `void` 出去。
      void (async () => {
        // ── 批 11：恢复窗口期里不许落盘（master 报的"重开变首页"的真因）────
        // 写倍率会动 `scrollTop` ⇒ 触发 scroll ⇒ 80 ms 后自动存一次"当前页"。
        // 那一刻页面还没滚过去（`scrollTop` 仍是 0），存下去的就是「第 1 页 / 偏移 0」，
        // 把刚读出来的「第 21 页」当场擦掉，紧接着 `restoreReadPosition()`
        // 读到的就是 1/0，于是在 `wantPage <= 1 && wantOffset <= 0` 那一行直接返回。
        // 真机时间线见字段 `posRestoring` 的注释。
        this.posRestoring = true;
        try {
          await this.restoreZoom();
          await this.restoreReadPosition();
        } finally {
          // 无论成功、超时、还是中途抛错，都必须放开 ——
          // 卡在 `true` 会让此后整本书都不再记录位置（比原来的 bug 更糟）。
          this.posRestoring = false;
        }
      })();
    } catch (e) {
      // 失败必须可见（见批3 文件头）
      doc.textContent = '';
      const err = document.createElement('p');
      err.className = 'page-reader__error';
      err.textContent = t('reader.renderDoc.04', { e: errText(e) });
      doc.appendChild(err);
      log(`[ui:reader] 渲染失败 ${String(e)}`);
    }
  }

  // ── B6：阅读位置记忆 ──────────────────────────────────────────────

  /**
   * 取"当前视野顶部那一页"的页码（1 起）。量不到返回 0。
   *
   * 准星 = 容器顶边往下 1/3 屏。为什么不是顶边：一页的高度往往接近整屏，
   * 用顶边的话"刚滚进一页"和"这一页只露了一条"会算成同一页；往下让 1/3
   * 屏更接近"用户此刻在读哪页"的直觉。
   */
  private currentPage(): number {
    const host = this.docHost;
    if (!host) return 0;
    const pages = host.querySelectorAll<HTMLElement>('.study-doc__page[data-page]');
    if (pages.length === 0) return 0;
    const box = this.root.getBoundingClientRect();
    const eye = box.top + box.height / 3;
    let best = 0;
    for (const p of Array.from(pages)) {
      const r = p.getBoundingClientRect();
      if (r.bottom >= eye) {
        best = Number(p.dataset.page) || 0;
        break;
      }
    }
    // 全部页都在准星之上（滚到底了）⇒ 算最后一页，否则会永远停在倒数第二页。
    if (best === 0) {
      const last = pages[pages.length - 1].dataset.page;
      best = Number(last) || 0;
    }
    return best;
  }

  /**
   * 这份文档有没有"页"这个概念（只有 PDF / Word 转页 / 幻灯片才有）。
   *
   * 判断依据是 DOM 里真有 `.study-doc__page[data-page]`，不是看格式字符串 ——
   * 同一种格式也可能走不同渲染路径（PDF 有懒/急两条）。
   */
  private hasPagedLayout(): boolean {
    const host = this.docHost;
    if (!host) return false;
    return host.querySelector('.study-doc__page[data-page]') !== null;
  }

  /** 视野准星（容器顶边往下 1/3 屏）的屏幕坐标 y。 */
  private eyeY(): number {
    const box = this.root.getBoundingClientRect();
    return box.top + box.height / 3;
  }

  /**
   * 拍一张"现在读到哪"的快照。
   *
   * 三类文档各有各的定位方式，统一成 `page` + `offset` + `anchor`：
   *  ① **分页文档**（PDF/Word/幻灯片）：`page` = 第几页，`offset` = 页内相对高度；
   *  ② **连续滚动文档**（md/网页/纯文本）：`page=0`，`offset` = 整篇相对高度，
   *     外加从**光标位置取一小段原文**当锚点；
   *  ③ **电子书**（画框内是 iframe）：同样 `page=0` + `offset`，但**不取锚点**
   *     —— 锚点要从 iframe 内部的文字里取，跨文档取字符位置很容易取错，
   *     而这一类的 offset 已经足够准（内容是静态的）。
   *
   * 返回 `null` = 现在量不出来（比如分页文档还没摆好），这一拍**跳过**，
   * 宁可不写也不写错。
   */
  private capturePos(): {
    page: number;
    offset: number;
    anchor: string;
    sig: string;
    extra: { offset: number; anchor?: string };
  } | null {
    const host = this.docHost;
    if (!host) return null;

    if (this.hasPagedLayout()) {
      const page = this.currentPage();
      // 分页文档量不到页 ⇒ 说明还没摆好。此时**不许**退回"整篇比例"，
      // 那与页内比例是两套口径，混着写会让下次恢复到错误的地方。
      if (page <= 0) return null;
      const el = host.querySelector<HTMLElement>(
        `.study-doc__page[data-page="${page}"]`,
      );
      if (!el) return null;
      const r = el.getBoundingClientRect();
      const offset = r.height > 0
        ? Math.min(1, Math.max(0, (this.eyeY() - r.top) / r.height))
        : 0;
      return {
        page,
        offset,
        anchor: '',
        sig: `p${page}@${offset.toFixed(3)}`,
        extra: { offset },
      };
    }

    // 连续滚动文档：用"还能滚多少"当分母，滚到底 = 1、滚到顶 = 0。
    const box = this.root.getBoundingClientRect();
    const span = this.root.scrollHeight - this.root.clientHeight;
    const offset = span > 0
      ? Math.min(1, Math.max(0, this.root.scrollTop / span))
      : 0;
    const anchor = this.captureAnchor(box);
    return {
      page: 0,
      offset,
      anchor,
      sig: `s@${offset.toFixed(3)}#${anchor.slice(0, 12)}`,
      extra: { offset, anchor },
    };
  }

  /**
   * 从**准星那一行**取一小段原文当锚点（连续滚动文档用）。
   *
   * 为什么用 `caretRangeFromPoint` 而不是"取整个元素的文字"：一个段落可能几百字，
   * 恢复时拿它去正文里找，找到的是段落开头 —— 用户明明读到段落中间，
   * 却会被送回段落开头。取光标所在的那个字符位置，才是"读到哪"的真相。
   *
   * 取不到（点在空白上、点在 iframe 上）就返回空串：**空锚点等于"这次没锚点"**，
   * 后端不会拿它去覆盖上一次存的好锚点（见 `study_doc_read_pos`）。
   */
  private captureAnchor(box: DOMRect): string {
    const doc = document as Document & {
      caretRangeFromPoint?(x: number, y: number): Range | null;
    };
    if (typeof doc.caretRangeFromPoint !== 'function') return '';
    const x = box.left + Math.min(box.width / 2, 240);
    let range: Range | null = null;
    try {
      range = doc.caretRangeFromPoint(x, this.eyeY());
    } catch {
      return '';
    }
    if (!range) return '';
    const node = range.startContainer;
    // 只有"文字节点"才能取到原文；命中元素节点说明准星落在空白/画框上。
    if (node.nodeType !== Node.TEXT_NODE) return '';
    // 画框（iframe）里的文字属于另一个文档，这一轮不取锚点（见 capturePos ③）。
    if (node.ownerDocument !== document) return '';
    const text = node.textContent ?? '';
    const start = range.startOffset;
    let slice = text.slice(start, start + POS_ANCHOR_CHARS);
    // 准星常落在**行尾**（一行读到头、或那一行本来就很短），这时从光标往后
    // 只剩一两个字，甚至一个句号。`findAnchorInDom` 认 <4 字的锚点会直接返回空，
    // 等于白存一条 —— 于是往前多取一段，凑够能定位的长度（2026-11-13 探针实测：
    // startOffset=72 / 全文 73 字，锚点只剩一个「。」）。
    if (slice.replace(/\s+/g, '').length < 4) {
      const back = Math.max(0, start - (POS_ANCHOR_CHARS - slice.length));
      slice = text.slice(back, start + slice.length);
    }
    // 压平空白：原文里的换行/多空格在恢复时对不上，压平后命中率高得多。
    const flat = slice.replace(/\s+/g, ' ').trim();
    // 还是太短（比如整段只有几个字）⇒ 如实返回空串：空锚点等于"这次没锚点"，
    // 后端不会拿它覆盖上一次存的好锚点。存一个永远匹配不上的短串才是骗人。
    return flat.length >= 4 ? flat : '';
  }

  /**
   * 挂滚动监听（节流 80 ms）+ 卸载时落盘。
   *
   * ── 2026-11-13（L2）改了什么 ────────────────────────────────────────────
   * 这里原来第一句是「没有 `.study-doc__page` 就直接 return」，于是**除 PDF 以外
   * 全部不记位置**。现在改成：分页文档记页码 + 页内偏移，连续滚动文档记
   * 整篇偏移 + 段落锚点 —— 两类都能接着上次读。
   */
  private endPreview(): void {
    this.sourcePreview = null;
    this.el.querySelector('.source-preview')?.remove();
    history.replaceState(history.state, '', '#/study/read?doc=' + encodeURIComponent(this.docPath ?? ''));
  }

  private watchReadPosition(path: string): void {
    const host = this.docHost;
    if (!host) return;

    let timer: number | null = null;
    const flush = () => {
      timer = null;
      // ── 批 11：恢复窗口期里不落盘 ────────────────────────────────────
      // 这段时间 `scrollTop` 可能刚被"写倍率"动过、但页面还没滚到该去的地方，
      // 此刻拍下来的位置是假的（详见 `posRestoring` 字段的注释与真机时间线）。
      // 只是**跳过这一次写盘**，监听本身不摘 —— 恢复一结束（`finally` 里放开）
      // 下一次真滚动就照常记录。
      if (this.posRestoring) return;
      const snap = this.capturePos();
      if (!snap) return;
      if (this.sourcePreview) {
        if (!this.userScrolled || snap.page === this.sourcePreview.page) return;
        this.endPreview();
      }
      // 位置没变就不写：滚动事件一秒几十次，每次都写盘纯属浪费。
      if (snap.sig === this.lastPosSig) return;
      this.lastPosSig = snap.sig;
      this.farthestPage = Math.max(this.farthestPage, snap.page);
      noteReadPos(path, snap.page, this.farthestPage, snap.extra);
    };
    this.scrollHandler = () => {
      if (timer !== null) return;
      timer = window.setTimeout(flush, 80);
    };
    this.root.addEventListener('scroll', this.scrollHandler, { passive: true });
  }

  /**
   * 恢复上次读到的地方（**三级降级**：页码 → 锚点 → 整篇比例）。
   *
   * 为什么不能只靠页码：md / 网页 / 纯文本根本没有页码，页码这条路对它们恒为 0；
   * 为什么不能只靠比例：同一份文档改了内容之后比例会漂，"读到 63%" 可能落到
   * 完全不同的段落。所以先试最精确的，逐级退到最粗的。
   *
   * 用 `scrollIntoView` 会连外层一起滚（本项目踩过），所以一律自己算
   * `scrollTop`；并**延后一帧 + 60 ms 兜底** —— 无头/后台环境下
   * `requestAnimationFrame` 会被冻结（原型阶段实测过）。
   */
  /**
   * ★ 批 12（2026-11-15）：**渲染还没完就先跳回上次那页**。
   *
   * ── 为什么需要它 ───────────────────────────────────────────────────────
   * 699 页的扫描件只能走"一次性渲完"那条路，实测 **55~60 秒**。
   * 原来恢复位置排在它之后 ⇒ 这近一分钟里用户一直停在第 1 页，
   * 看起来就是"上次读到哪根本没记住"。rAF 逐帧取样：
   *   `[{ms:6, st:0}, {ms:57921, st:38}]` —— 前 57.9 秒 `scrollTop` 恒 0。
   *
   * ── 为什么"提前跳"不会跳错 ─────────────────────────────────────────────
   * 页盒是**按顺序逐页 append** 的，已 append 的页在后续追加中**不位移**
   * （真机实测：第 3 页的 top 全程恒为 2722，高度恒 1216）。所以第 N 页
   * 一出现，它的位置就已经是最终位置，此刻跳过去与渲染完再跳落点相同。
   *
   * ── 与主恢复流程的关系 ─────────────────────────────────────────────────
   * 完全**幂等**：主流程（`restoreZoom → restoreReadPosition`）原样保留，
   * 到那时再跳一次，同一页同一偏移，落点不变。它只是个"早鸟"。
   * 失败（超时 / 文档被换掉 / 用户自己滚了）就安静收手，主流程照旧兜底。
   */
  private async restorePositionEarly(path: string): Promise<void> {
    if (this.hitWanted) return;
    const host = this.docHost;
    if (!host || !path) return;
    const pos = await readPosFull(path).catch(() => null);
    if (!pos) return;
    const wantPage = pos.page > 0 ? pos.page : 0;
    if (wantPage <= 1) return; // 第 1 页 / 没记过 ⇒ 本来就在该在的地方
    const wantOffset = pos.offset > 0 ? Math.min(1, pos.offset) : 0;

    const scroller = this.root;
    const startedAt = scroller.scrollTop;
    const t0 = Date.now();

    while (Date.now() - t0 < RESTORE_POS_EARLY_WAIT_MS) {
      // 文档被换掉 / 已卸载 ⇒ 收手（否则会对着新文档设旧位置）
      if (this.docHost !== host) return;
      // 用户自己动了 ⇒ 他不想接着上次看，绝不抢
      if (this.userScrolled || Math.abs(scroller.scrollTop - startedAt) > 8) return;
      const el = host.querySelector<HTMLElement>(
        `.study-doc__page[data-page="${wantPage}"]`,
      );
      if (el) {
        const r = el.getBoundingClientRect();
        // 与 `applyByPage` 同一口径：准星 = 容器顶边往下 1/3 屏
        const target =
          scroller.scrollTop + (r.top - this.eyeY()) + r.height * wantOffset;
        scroller.scrollTop = target > 0 ? target : 0;
        this.farthestPage = Math.max(this.farthestPage, wantPage);
        log(
          `[ui:reader] 提前跳回第 ${wantPage} 页（等到第 ${Date.now() - t0} ms）`,
        );
        return;
      }
      await new Promise<void>((r) => window.setTimeout(r, 150));
    }
    log(`[ui:reader] 提前跳转放弃：${RESTORE_POS_EARLY_WAIT_MS}ms 内第 ${wantPage} 页没出现`);
  }

  private async restoreReadPosition(): Promise<void> {
    const path = this.docPath;
    const host = this.docHost;
    if (!path || !host) return;

    // ── 批 3：从搜索结果点进来的，优先跳去那一处命中 ──────────────────
    // 用户明确点的是"这一条结果"，这时再把他送回上次读到的地方就是答非所问。
    // 先把 `hitWanted` 取下来清空：只跳这一次，之后滚动/刷新都归位置记忆管
    // （否则每次重进阅读页都会被拽回那条命中，等于再也翻不到别处）。
    const hit = this.hitWanted;
    if (hit) {
      this.hitWanted = null;
      if (this.applySearchHit(hit)) return;
      if (this.sourcePreview) {
        this.sourcePreview = null;
        this.el.querySelector('.source-preview')?.remove();
        this.tip(t('learn.noSource'));
      }
    }

    const pos = await readPosFull(path);
    if (!pos) return;

    const wantPage = pos.page > 0 ? pos.page : 0;
    const wantOffset = pos.offset > 0 ? Math.min(1, pos.offset) : 0;
    const wantAnchor = (pos.anchor || '').trim();
    // 什么都没记过 ⇒ 从头看，不折腾。
    if (wantPage <= 1 && wantOffset <= 0 && !wantAnchor) return;

    const applyByPage = (): boolean => {
      if (wantPage <= 0) return false;
      const el = host.querySelector<HTMLElement>(
        `.study-doc__page[data-page="${wantPage}"]`,
      );
      if (!el) return false;
      const r = el.getBoundingClientRect();
      // ★ 必须减掉准星（容器顶边往下 1/3 屏）：`capturePos` 量 offset 时用的
      // 是准星那一行，不是容器顶边。两边口径不一致的后果是**每次恢复都偏**
      // 整整 1/3 屏（实测 500px 高的页上偏 200px ≈ 40% 页高），而且症状很隐蔽：
      // 页面对了、读到的位置不对，看着像"记性差一点"而不像 bug。
      // 2026-11-13 由真机探针（tools-tmp/pos-e2e）抓出，之前没人量过。
      const target =
        this.root.scrollTop + (r.top - this.eyeY()) + r.height * wantOffset;
      this.root.scrollTop = target > 0 ? target : 0;
      this.farthestPage = Math.max(this.farthestPage, wantPage);
      return true;
    };

    /**
     * 靠"当时读的那段原文"找回位置。
     *
     * ★ 2026-11-13 真机探针抓出的第二个 bug：同一段话在文档里出现多次时
     * （页眉页脚、模板句、目录里的同名条目都很常见），只认**第一个**命中会把
     * 用户送回全文开头。实测 60 段同款文字、本该停在第 28 段附近、
     * 结果 `scrollTop` 落回 0。
     *
     * 修法：把全部命中都收下来，用"整篇比例"（`wantOffset`）当裁判，挑
     * 落点最接近的那个。比例本来就知道大概位置，锚点只负责在那个大概位置
     * 附近精确定到段落 —— 两者配合才不会南辕北辙。
     * 没有比例可依时（`wantOffset` 为 0）退回第一个命中，聊胜于无。
     *
     * ── ★★ 2026-11-15 批 12：锚点从"精定位"退化成"一票否决"的真因 ────────
     * 上面那套在 11-13 就写对了，但仍然"重开文档回到文首"。实测：
     *   · `样例-纯文本.txt` 存 `offset=0.351` + 一段锚点 ⇒ 重开 `scrollTop=0`；
     *   · `样例-标记文本.md` 存 `offset=0.6` ⇒ 重开落到 3.3%（应为 60%）。
     *
     * 原因不是挑选逻辑，而是**命中的是什么元素**：
     *   · txt 的全文由 `flow.ts` 放进**一个** `<pre class="study-doc__flow
     *     study-doc__txt">` 里 ⇒ 任何锚点都命中这个 pre ⇒
     *     `landingOf(pre)` = "文档顶部对准星" = -99 ⇒ 被 `Math.max(0,…)` 钳成 0；
     *   · md 的命中也可能落在最外层 `.study-doc__flow.study-doc__md` 上。
     * 而这里是 `if (hits.length > 0) return true` —— **只要捞到一个就说成功**，
     * `apply()` 里的 `applyByOffset()` 永远轮不到。锚点于是成了比例的否决票。
     *
     * 修法（`nav/anchor.ts::usableHits`，三个调用方共用）：
     *   ① 命中等于整篇容器 ⇒ 丢弃（它只会把人送到顶部）；
     *   ② 落点与按比例算出的 `wantTop` 相差超过**半屏**的 ⇒ 丢弃
     *      （锚点应在大致位置附近微调，而不是把比例否掉）。
     * 两条都过不了 ⇒ 返回 false，交给 `applyByOffset` 按比例落。
     */
    const applyByAnchor = (): boolean => {
      if (!wantAnchor) return false;
      const raw = findAnchorInDom(host, wantAnchor);
      if (raw.length === 0) return false;
      // ★ 2026-11-13 第二处坑：两把尺子必须一致 —— 用它恢复后**滚动条会停在哪**
      // （`landing`）来比"按整篇比例算出的落点"（`wantTop`）。先前这里拿
      // "段落离文档顶部多远"去比滚动条位置，两者相差整整一个准星高度（≈1/3 屏），
      // 后果是选中了隔壁那段 —— 实测本该 690、却落到 493，差的正好是 207。
      //
      // 挑哪个命中的逻辑搬去了 `nav/anchor.ts::pickNearest`：书签也要用同一套，
      // 复制一份就会出现"书签跳得对、位置记忆跳错"这种最难查的分叉。
      const span = this.root.scrollHeight - this.root.clientHeight;
      const wantTop = span * Math.max(0, wantOffset);
      const landingOf = (el: HTMLElement): number =>
        this.root.scrollTop + (el.getBoundingClientRect().top - this.eyeY());
      // 半屏容差：`wantOffset=0`（没记比例）时容差退化为"不设上限"，
      // 因为那时没有裁判可比 —— 锚点是唯一线索。
      const tol = wantOffset > 0 ? Math.max(200, this.root.clientHeight * 0.5) : undefined;
      const hits = usableHits(raw, host, landingOf, wantTop, tol);
      if (hits.length === 0) return false;
      const best = pickNearest(hits, landingOf, wantTop) ?? hits[0];
      const r = best.getBoundingClientRect();
      const target = this.root.scrollTop + (r.top - this.eyeY());
      this.root.scrollTop = target > 0 ? target : 0;
      return true;
    };

    const applyByOffset = (): boolean => {
      if (wantOffset <= 0) return false;
      const span = this.root.scrollHeight - this.root.clientHeight;
      if (span <= 0) return false;
      this.root.scrollTop = span * wantOffset;
      return true;
    };

    const apply = (): boolean =>
      applyByPage() || applyByAnchor() || applyByOffset();

    // ── 批 11（2026-11-15 master 报"重开文档回到首页"）────────────────────
    // 原来这里只重试两次（退一帧、退 60 ms），而 PDF 是**懒渲染**：页盒滚到
    // 才造，699 页的量实测长到能覆盖第 21 页要 2.1 秒（0.2s=0 页、1.3s=1 页、
    // 2.1s=3 页……9s 才 74 页）。退役那两次发生在"文档只有 1 页"的时刻 ⇒
    // `applyByPage` 找不到目标页、`applyByOffset` 拿当时那点高度算出 ≈0，
    // 于是 scrollTop 停在 0，用户看到的就是"什么都没记住"。
    //
    // 现在的口径：
    //   ① **页码优先、而且肯等**：只要记了页码，就一直等到那一页出现（最多
    //      `RESTORE_POS_WAIT_MS`），期间**不**退到按比例估算 —— 那会把人送到
    //      错的地方，比不恢复更糟。
    //   ② **不抢用户的滚动**：等待期间一旦发现 `scrollTop` 被别人动过（用户
    //      自己开始翻），立刻放手。恢复位置绝不能变成"手一停就被拽回去"。
    //   ③ 等到超时（例如文档真有问题、页永远不出现）才降级到锚点/比例，
    //      并且**如实说一句**，不许静默把人丢在首页。
    const scroller = this.root;
    const waitStart = Date.now();
    const startedAt = scroller.scrollTop;
    /**
     * ★ 批 12（2026-11-15）：**用户自己动过页面**就彻底放手。
     *
     * 判据有两层，缺一不可：
     *   ① `this.userScrolled` —— 从**打开文档那一刻**开始盯的全局标记
     *      （真因见字段注释：恢复排在 55~60 秒的渲染之后，若拿"恢复开始时"
     *      的 `scrollTop` 当基准，用户早就滚走的那一次位移会被算进基准里，
     *      于是 `Math.abs(now - startedAt)` 永远很小，守卫形同虚设）。
     *   ② `Math.abs(now - startedAt) > 8` —— 本次恢复开始之后又动过。
     *
     * 用户的口径很朴素：他手一动，就说明他不打算从上次的地方接着看了。
     * 恢复位置绝不能变成"手一停就被拽回去"。
     */
    const userMoved = (): boolean =>
      this.userScrolled || Math.abs(scroller.scrollTop - startedAt) > 8;

    if (wantPage > 0) {
      // 只要目标页还没出现就一直等；`applyByPage` 成功即返回。
      while (Date.now() - waitStart < RESTORE_POS_WAIT_MS) {
        // 文档已换 / 已卸载 ⇒ 立刻收手（否则会对着新文档设旧位置）。
        if (this.docHost !== host) return;
        if (userMoved()) return;
        if (applyByPage()) return;
        await new Promise<void>((r) => window.setTimeout(r, 120));
      }
      log(
        `[ui:reader] 恢复位置超时：等了 ${RESTORE_POS_WAIT_MS}ms 仍没有第 ${wantPage} 页`,
      );
      // 超时也要给用户一个交代（`tip` 是底部那条 3 秒自动消失的提示）。
      this.tip(t('reader.restoreReadPosition.01', { wantPage: wantPage }));
    }

    // ★ 批 12：三拍重试同样守"用户已自己滚动"这条线（真因见 `userMoved`）。
    if (this.docHost !== host || userMoved()) return;
    if (apply()) return;
    await new Promise<void>((r) => requestAnimationFrame(() => r()));
    if (this.docHost !== host || userMoved()) return;
    if (apply()) return;
    await new Promise<void>((r) => window.setTimeout(r, 60));
    if (this.docHost !== host || userMoved()) return;
    apply();
  }

  /**
   * 跳到搜索命中的那一处，并把命中的文本/页标出来（批 3）。
   *
   * 返回是否找到了（找不到时**不静默**：退回去走位置记忆，并且给一条提示，
   * 否则用户看到的是"点了搜索结果、页面停在开头"，与"搜索坏了"同形）。
   *
   * 定位口径与位置记忆、书签**完全一致**，都走 `nav/anchor.ts`：
   *  · 有页码（PDF/Word/幻灯片）⇒ 页盒 + 页内比例；
   *  · 没页码（md/网页/纯文本/电子书）⇒ 段落锚点。
   * 三种功能各写一份的后果是"书签跳得对、搜索跳错"这种最难查的分叉。
   */
  private applySearchHit(hit: { page: number; anchor: string }): boolean {
    const host = this.docHost;
    if (!host) return false;
    const alignTo = (viewportTop: number): void => {
      const next = this.root.scrollTop + (viewportTop - this.eyeY());
      this.root.scrollTop = Math.max(0, Math.round(next));
    };

    // ① 有页码：落到那一页的中上部（页内没有精确偏移，命中可能在整页任何位置，
    //    所以给 1/3 页高的余量，让命中段大致落在视线里）。
    if (hit.page > 0) {
      const el = host.querySelector<HTMLElement>(`.study-doc__page[data-page="${hit.page}"]`);
      if (!el) {
        this.tip(t('reader.applySearchHit.01', { page: hit.page }) +
          (this.hitQuery ? t('reader.applySearchHit.02', { hitQuery: this.hitQuery }) : ''));
        return false;
      }
      alignTo(el.getBoundingClientRect().top);
      this.flashHit(el);
      return true;
    }

    // ② 没页码：靠锚点。找不到就如实说找不到，不假装成功。
    const anchor = (hit.anchor || '').trim();
    if (anchor) {
      // ★ 批 12：这里**只过滤整篇容器**，不加"偏差容差"。
      // 理由：搜索是用户明确点的一条结果，锚点就是唯一线索，没有"比例"可当裁判
      // （`hit` 不带 offset）。但"命中整篇容器"必须排除 —— txt 的全文装在一个
      // `<pre>` 里，不过滤的话每条结果都会"成功"跳到文首，用户以为搜索坏了。
      const raw = findAnchorInDom(host, anchor);
      const hits = usableHits(raw, host, () => 0, 0);
      if (hits.length > 0) {
        // `hits` 可能不止一个（同一段话重复出现）。挑**离现在这个位置最近**的那个：
        // 用户刚在书架点了一条结果，想要的显然是"近的一处"，
        // 而不是每次都把人送到全文第一次出现的地方。
        // 判据 `landingOf` 与位置记忆/书签一致 —— 都用"选它之后滚动条会停在哪"。
        const landingOf = (el: HTMLElement): number =>
          this.root.scrollTop + (el.getBoundingClientRect().top - this.eyeY());
        const el =
          hits.length === 1
            ? hits[0]
            : pickNearest(hits, landingOf, this.root.scrollTop) ?? hits[0];
        alignTo(el.getBoundingClientRect().top);
        this.flashHit(el);
        return true;
      }
    }
    this.tip(t('reader.applySearchHit.03') +
      (this.hitQuery ? t('reader.applySearchHit.04', { hitQuery: this.hitQuery }) : ''));
    return false;
  }

  /** 给一个元素闪一下高亮（与溯源高亮同一套 `.hit` 类，生产与自检走同一条路）。 */
  private flashHit(el: HTMLElement): void {
    el.classList.add(HIT_CLASS);
    const tid = setTimeout(() => {
      el.classList.remove(HIT_CLASS);
      this.hitTimers = this.hitTimers.filter((x) => x !== tid);
    }, HIT_MS);
    this.hitTimers.push(tid);
  }

  /**
   * 卸载 / 切后台 / 窗口被藏起来时，把当前位置落盘。
   *
   * `flushAll` 会把节流里还没发的那条立刻补发，所以这个函数**返回 Promise**，
   * 调用方 `await` 它才能保证"走的时候真的存住了"。
   */
  /**
   * 摘掉"用户动过页面"那一组监听器（滚轮 / 触摸 / 翻页键 / 拖滚动条）。
   *
   * 为什么必须有这个方法而不能各摘各的：它们是**一组**，漏摘任何一个都会让
   * 下一次进文档被上一份的残留置位 `userScrolled` ⇒ 恢复永不执行。
   * 数组逐个调用天然不会漏，也不用担心"哪个摘了哪个没摘"。
   */
  private detachUserGestureWatch(): void {
    for (const off of this.userGestureOff) {
      try {
        off();
      } catch {
        // 摘 listener 不该因为任何原因中断卸载流程 —— 抛出去会让
        // `persistReadPosition()` 剩下的活（落盘）全跳过，那才是真损失。
      }
    }
    this.userGestureOff = [];
  }

  private persistReadPosition(): Promise<void> {
    if (this.scrollHandler) {
      this.root.removeEventListener('scroll', this.scrollHandler);
      this.scrollHandler = null;
    }
    // ★ 批 12：那组"用户动过没有"的监听器也在这里摘 —— 它跟"记录位置"的
    // 监听器同生同灭（都在本页存活期间），但**不能合成一个**（语义不同，
    // 见 `userGestureOff` 的注释）。漏摘的后果是下一次进文档时，
    // 上一份的监听还在往 `this.userScrolled` 上写（那是同一个 Reader 对象，
    // 由 Router 复用它），于是新文档一进来就判"用户动过"⇒ 恢复永不执行。
    this.detachUserGestureWatch();
    // ── 批 11：恢复窗口期里不写盘 ──────────────────────────────────────
    // 用户可能刚进文档、恢复还在跑就切走了。这时 `scrollTop` 还是恢复前的值
    // （通常就是 0），写下去等于把上一次读到哪擦成"首页"。
    // 仍然 `return flushShelfPos()`：把**之前已经排队**的那条立刻送出去，
    // 不能因为跳过这一次就把它一起丢掉。
    if (this.posRestoring || this.sourcePreview) {
      return flushShelfPos();
    }
    const path = this.docPath;
    if (path) {
      const snap = this.capturePos();
      if (snap && snap.sig !== this.lastPosSig) {
        this.lastPosSig = snap.sig;
        this.farthestPage = Math.max(this.farthestPage, snap.page);
        noteReadPos(path, snap.page, this.farthestPage, snap.extra);
      } else if (snap && snap.page > 1) {
        this.farthestPage = Math.max(this.farthestPage, snap.page);
        noteReadPos(path, snap.page, this.farthestPage, snap.extra);
      }
    }
    return flushShelfPos();
  }

  /**
   * 切后台时的兜底存档（监听由 `main.ts` 统一挂，见那里的注释）。
   *
   * 为什么还要这一份：`unmount` 只在**切路由**时调用，而用户更常见的走法是
   * 「直接关窗口 / 切到别的程序」—— 那条路上路由不会动，`unmount` 也不会响。
   */
  persistForBackground(): void {
    if (!this.docPath) return;
    // 这里**不 await**：`visibilitychange` 的回调不允许阻塞，
    // 而 IPC 已经发出去了（浏览器会在文档还活着时把它送走）。
    void this.persistReadPosition();
  }

  // ── 懒路径（P2）──────────────────────────────────────────────────

  /**
   * **既有路径**：一次性读字节 + 渲染全部页。
   *
   * ── 哪些文档走这里（两条，每一类都有它的理由）──────────────────────────
   *  ① 非 PDF（md / docx / html / txt / image）：本来就 40–60 ms 打开，
   *     把它们"位图化"是**倒退**（文本会变成死图，选中、复制全丢）；
   *  ② 懒路径接管不了的 PDF：`openLazyPdf` 返回 false（典型是"扫描件但
   *     一页位图都没有" —— 那类文档连像素都没有，只能当场全渲一遍）。
   *
   * ⚠ **`studyDocBytes` 只允许出现在这个方法与 `ensurePdfDoc` 里**
   *   （`tools/audit_reader_open.py` P1 守的就是它）。理由见那个脚本的文件头：
   *   它一旦回到打开路径上无条件执行，"秒开"会消失而**没有任何报错**，
   *   只表现为"还是慢" —— 恰好是本项目最容易被误判成"没改"的形态。
   */
  /**
   * 阶段 1A：**成品页**这条链（md / txt）。
   *
   * @returns `mode='hit'` = 直接摆出来（秒开）；`mode='built'` = 这次新排的
   */
  private async renderProductPages(
    doc: HTMLElement,
    path: string,
    format: ProductFormat,
    availWidth: number,
  ): Promise<{ pages: number; mode: 'hit' | 'built' }> {
    // ── 阶段 3（2026-11-16）：手写层的挂载要**等迁移跑完** ────────────────
    // 原来这里是"每摆好一页就当场挂它的墨迹层"。但老存档的坐标是
    // "整篇算一页"时期的（`migratedFrom === 0`），要先搬进新页才有意义；
    // 先挂上去再搬，等于画完了才发现坐标错了，还得逐页重画。
    // 所以这里只**登记**页盒，等 `migrateWholeDocAnnotation` 落完盘再统一挂。
    const mounted: Array<{ pageNo: number; pageEl: HTMLElement }> = [];
    // ── 2026-11-19（master「PPT 每次打开都要渲染」）进度文案必须说实话 ──────
    // 同一个 `onPage` 会被**两条路**调用：读上次排好的成品、或者真的重排一次。
    // 以前两条路都推 `'render'`（文案"正在渲染原文"），于是用户看到"正在渲染"
    // 就以为程序每次都在重排。这里按实际走的路分开推。
    let phase: 'hit' | 'render' = 'hit';
    const onPage = (pageNo: number, total: number, pageEl: HTMLElement) => {
      mounted.push({ pageNo, pageEl });
      this.setProgress(phase, pageNo, total);
    };
    const hit = await loadProduct(
      doc,
      path,
      format,
      onPage,
      // 读成品这条路只摆空纸（正文随后异步读进来）。每读进一页就报一次
      // "已经几页有字"—— 别提"几张纸都在了"，那件事一上来就成立了。
      (painted, total) => this.setProgress('lazy', painted, total),
    );
    let built: { pages: number };
    let firstOk = true;
    if (hit) {
      built = hit;
      // **等第一页上屏再往下走**：否则"打开了"在用户眼里就是"打开了一张白纸"，
      // 下面那些迁移/挂层也全都跑在一页空白上。
      firstOk = await productFirstPaint(path);
    } else {
      // 走到这里才真的在排版 —— 这时候说「正在渲染原文」才是实话。
      phase = 'render';
      built = await buildProduct(doc, path, format, availWidth, onPage);
    }

    // ── 成品塌了：拆掉空骨架、真重排一次 ──────────────────────────────────
    // 清单说"做完了"、可第 1 页读不出来（成品目录被清掉 / 侧文件坏了 / 盘上被删了一半）
    // 时，上面摆出来的是一本「页数全对、内容全空」的书。旧实现是逐页读、读到失败就
    // 整体 `return null` 交给重排；改成懒读后这条回退丢了 —— 必须先自己补回来，
    // 否则用户看到满屏空白，而进度条还在说「正在打开成品」。
    if (hit && !firstOk) {
      console.warn('[ui:reader] 成品首屏读不出来，改成重排一次');
      disposeProductLazy(path);
      doc.textContent = '';
      mounted.length = 0;
      phase = 'render';
      built = await buildProduct(doc, path, format, availWidth, onPage);
    }

    // 迁移：只有"整篇一页"时期的老批注才会真的搬东西。
    // 失败不该挡住阅读 —— 批注是附加物，正文才是主体。
    let migratedPages: number[] | null = null;
    try {
      const res = await migrateWholeDocAnnotation(path, built.pages);
      if (res.moved) migratedPages = res.pages;
    } catch (e) {
      console.warn(`[ui:reader] 老批注迁移失败（这批批注先按原样显示）：${String(e)}`);
    }

    // 统一挂墨迹层：**按最终页码**挂，且只挂真的在 DOM 里的页盒。
    //
    // ── 阶段 3（2026-11-16）：先登记"这份文档有几张纸" ──────────────────
    // `AnnotStore` 靠这个数给**新写的**批注盖章（`migratedFrom = 页数`），
    // 否则下次打开会把用户刚画的东西当成"整篇算一页时期"的老数据再迁一次。
    // 必须排在挂层之前：挂层会触发 `migrateLegacy`（老文本框换锚点）并落盘。
    this.inkStore?.setPagedTotal(built.pages);
    for (const m of mounted) {
      if (!m.pageEl.isConnected) continue;
      this.mountInkForPage(m.pageEl, m.pageNo);
    }
    if (migratedPages && migratedPages.length > 0) {
      this.setPanelNote(
        t('reader.renderProductPages.01', { length: migratedPages.length }),
        'ok',
      );
    }
    return { pages: built.pages, mode: hit ? 'hit' : 'built' };
  }

  private async renderEager(doc: HTMLElement, fmt: DocFormat, path: string): Promise<void> {
    // 传 `path` 作为文档键：pdf 渲染会把句柄留下来，供套索取原生分辨率像素。
    // 第 5 个参数是**逐页回调**：那一页渲完就当场挂它的手写层、把它的位图落盘，
    // 而不是等 699 页全部渲完（实测那样要等 ~70 s，期间一页都圈不了）。
    const bytes = await studyDocBytes(path);
    // 第 6 参数是倍率（批 2-A）：PDF 的"打开时全画完"这条老路径也要认它，
    // 否则同一份文档换条路径打开，页大小和刚才设的不一样。
    // 返回值从批 2-B 起**必须收住**：电子书目录就在 `outcome.epub.toc` 里，
    // 扔掉它等于把已经解析好的目录（epub.ts 花了近百毫秒算出来的）又丢回垃圾桶。
    const outcome = await renderDoc(
      doc,
      bytes,
      fmt,
      path,
      (pageNo, total, pageEl) => {
        // 重构步骤 3：手写层（含步骤 4 的套索）随"这一页画出来了"一起挂。
        this.mountInkForPage(pageEl, pageNo);
        // 每渲完一页推一次进度：**看得见**比"渲得快"更重要（master 的取舍）
        this.setProgress('render', pageNo, total);
      },
      this.zoom,
    );
    // 只认电子书的目录；其它格式的 `epub` 是 undefined，`?.` 落到 null 即可。
    this.epubToc = outcome.epub?.toc ?? null;
  }

  /**
   * P2 的懒路径：**有页面位图就优先用位图，滚到哪画到哪**。
   *
   * ══ 入口条件 ═══════════════════════════════════════════════════════════
   *  ① 是 PDF 且页数已知；
   *  ② 若它是**扫描件**（原生没有文字层）⇒ **必须**有页面位图，否则一页都画不出来；
   *  ③ 原生文字层 PDF ⇒ 位图可有可无（没有就逐页 pdf.js 兜底渲染）。
   *
   * ⚠ 重构步骤 2′：位图不再由「制作」产生 —— 它是**阅读页自己滚到哪存到哪**的
   *   显示缓存（`study_page_bitmap_put`）。所以"有位图"**不再等于**"这是扫描件"，
   *   两件事必须分开问（位图清单 + `studyDocIsScan`）。P3 交付时原入口把两者
   *   混为一谈，G3 第一次跑就把 5 条 PDF 判据全打红 —— 根因就是这里。
   *
   * ══ 为什么"没有位图的扫描件"不能走懒路径 ═══════════════════════════════
   * 扫描页的像素只能来自位图（OCR 链在步骤 2′ 已整条删除）⇒ 没有位图
   * = 页面上什么都没有。那类文档必须走既有路径（一次性渲完）。
   *
   * ══ 实测依据 ═══════════════════════════════════════════════════════════
   * 699 页扫描书：读字节 29 ms、解析 94 ms、getPage ×699 103 ms、
   * getTextContent ×699 307 ms ——**非光栅化合计 ≈0.53 s**；
   * 而逐页渲染约 70 s。⇒ 慢的**只是光栅化**，把它挪到"滚到时"即可。
   *
   * @returns `true` = 懒路径已接管（调用方跳过既有渲染）
   */
  private async openLazyPdf(
    container: HTMLElement,
    meta: DocMeta,
    path: string,
  ): Promise<boolean> {
    if (meta.format !== 'pdf') return false;
    const total = meta.pages ?? 0;
    if (total <= 0) return false;

    const bits = await studyPageBitmaps(path).catch((e) => {
      // 读不到清单**不静默**：它决定走哪条路，而两条路的耗时差两个数量级
      console.warn(`[ui:reader] 取页面位图清单失败（改走既有渲染）：${String(e)}`);
      // 空清单：没有可用的位图、也没有比例参考（`aspect: 0` ⇒ 走默认比例）
      return { pages: [], aspect: 0 } as PageBitmapList;
    });

    // ── 正确性条件：**必须是扫描件**（原生没有文字层）才要求位图 ──────────────
    // 「有位图」**不能**代替它：重构步骤 2′ 之后位图由阅读页自己顺手落盘
    // （滚到哪存到哪）⇒ **任何**被翻过的 PDF 都会有位图，包括原生文字层的那种。
    // 而原生文字层 PDF 的 DOM 文字层必须由 pdf.js 建 ⇒ 位图替代不了它。
    // 两者混为一谈的后果正是"判错方向"：懒路径下扫描页一个字都点不到。
    //
    // ⚠ 这不是假想：P3 交付时判据是"看到位图就懒"，而那个判断**同时**覆盖了
    //   原生文字层 PDF ⇒ G3 自检第一次跑就把 5 条 PDF 判据全打红。
    //
    // ⚠ `studyDocIsScan` 对 PDF 要跑一遍 `pdf_extract`（71 MB 书 ≈1 s）。
    //   这是"判断能不能走懒路径"**必须付**的代价（判错方向的代价是"整本空白"）。
    //   结论会记进 `parse::native_is_empty` 的记忆里 ⇒ 本进程内同文档的同类询问
    //   直接短路，一本书只付一次。
    //
    // ── 批 3：这条代价现在只在**清单还没判过**时才付 ──────────────────────
    // master 的核心要求是「打开文档就是成品」。而"是不是扫描件"是文件的**固有属性**，
    // 一生只需要判一次：加工时（`study_job_start`）已经判过并写进清单
    // （`pages_cache::Manifest.scanned`）⇒ 打开时直接读，不再跑整本 pdf_extract。
    // ⚠ `scanned === null` 是"没判过"，**不许**当 false 用（扫描件会被当成有文字层，
    //   于是去建一个空的文字层 —— 页面上什么都点不动，而且不报错）。
    const isScan =
      this.prep && this.prep.scanned !== null
        ? this.prep.scanned
        : await studyDocIsScan(path).catch((e) => {
            // 问不出来就**走既有路径**（保守）：懒路径一旦判错，代价是"整本空白"，
            // 而既有路径判错的代价只是"慢"。
            console.warn(`[ui:reader] 判断"是否扫描件"失败，改走既有渲染：${String(e)}`);
            return false;
          });
    // ══ 两条分支的差别只有一处：**文字层从哪来** ══════════════════════════
    //   扫描件     → ⚠ **此处的因果链在重构步骤 2′ 之后变了**（陈旧陈述已更正，
    //                判据 `the_stale_ocr_claim_does_not_come_back` 钉住）：
    //                整套 OCR 命令已下线（见 `study/ocr/commands.rs` 文件头），
    //                所以扫描件**永远不会有文字层** —— 它的显示**只能**来自位图。
    //                ⇒ 没有位图就必须退回既有渲染，否则是"整本空白"。
    //   原生文字层 → 文字层由 pdf.js 建   ⇒ 与位图无关 ⇒ **不需要位图**，
    //                视觉可以整页懒渲染（有位图就用位图，没有就 pdf.js 单页渲）。
    // 把这一条想清楚是本批的关键：旧实现把"有位图"当成了唯一入口条件，
    // 于是"原生文字层 PDF"永远走不进来（哪怕它的慢法和扫描件一模一样）。
    // ── 2026-10-22 · 开卷卡顿整改批 1：**打开时绝不再启动加工** ────────────────
    // 这里原本有一段「位图没做全 ⇒ requestBitmapJob(path) 静默补起」（批 C2 · Q1-B）。
    // 实测后果（日志 `kmp-20261022.log`）：打开后 1.3 s 就开工，连跑 **8 分 14 秒**，
    // 期间每页一次主线程光栅化（60–100 ms）+ 一次后端同步转码（≈49 ms）
    // ⇒ 用户读多久，界面就顿多久。而它**本来不需要**发生在打开路径上。
    //
    // master 的裁决（2026-10-22）：加工**只在上传后做一次**，做完永久生效；
    // 打开文档时盘上有什么就用什么。⇒ 这一段整段删除，不在打开链上做任何补救。
    // 后端判据 `the_reader_never_starts_a_bitmap_job`（`src-tauri/src/study/mod.rs`
    // 的 `reader_does_not_start_jobs_tests`）钉住"这里不许再出现"。

    if (isScan && bits.pages.length === 0) return false;

    // 原生文字层分支才算"预期有文字"；扫描件本来就没有文字层（它的提示由
    // `showNotPrepared` 负责，判据不变）。
    this.lazyExpectsText = !isScan;

    const bitSet = new Set(bits.pages);
    const avail = container.clientWidth || 720;

    // 页盒比例（`高度 ÷ 宽度`）：
    //   扫描件     → 用后端给的**一份代表性比例**（取自最小已缓存页；
    //                后端只读那张 JPEG 的 SOF 头，不解码 —— `pages_cache::aspect_of`）
    //   原生文字层 → 从 pdf.js 的 `getViewport({scale:1})` 来（整本一次 ≈103 ms，
    //                换来"骨架一建好尺寸就对"，画上去不会引起回流位移）
    // ⚠ 重构步骤 2′：位图的比例**必须**用它自己的像素尺寸 —— 不能沿用 OCR 记录的
    //   1605×2200（那是 OCR 尺度的整页图）。位图存的是 1167×1600（`STORE_MAX_SIDE`
    //   缩过）⇒ 用错会让页盒从 528×724 **静默**变成 745×1022，而画面上"看着也还行"。
    //
    // ⚠ 2026-09-30：后端**不再逐页给比例**（逐页算 = 每页重读文档前 1 MiB，
    //   真书实测 9.9 ms/页 ⇒ 699 页 6.9 s，且在打开文档的必经路径上）。
    //   现在只给一份 ⇒ 扫描件分支的 `aspectMap` 留空，`aspectOf` 里
    //   `aspectMap.get(p) ?? fallbackAspect` 天然全部落到它。
    //   这不是"少给了一份"：比例只用于**占位**，`paintImage` 画完会用真实像素
    //   重新锁定页盒（`lazy.ts:303-310`）⇒ 估错了会自纠。机理见后端 `PageBitmapList`。
    const aspectMap = new Map<number, number>();
    let fallbackAspect = 1.414;
    /** 原生文字层分支的页盒宽度（下面拿到 pdf.js 几何后赋值）；扫描件分支用不到。 */
    let geomW: ((page: number, availWidth: number) => number) | null = null;
    if (isScan) {
      if (bits.aspect > 0) fallbackAspect = bits.aspect;
    } else if (this.prep && this.prep.aspect > 0) {
      // ── 批 3：比例已知 ⇒ **不打开 pdf.js 句柄、不量整本几何** ────────────
      // 改建前这条路每次开书都要 `studyDocBytes`（读整本 75 MB）+ `openReaderDoc`
      // （解析整本）+ `pdfPageGeometries`（699 次 getPage）——全都只为拿页盒尺寸。
      // 而"首页比例"是文件的固有属性，加工时已记进清单（`Manifest.aspect`）。
      // 页盒宽度退回可用宽（`paintImage` 画完会用真实像素重新锁定，见 lazy.ts）。
      //
      // ⚠ 这样做的代价如实写在这里：**逐页比例差异大的书**（横竖页混排）在首屏
      //   之外可能出现"先按首页比例占位、画出来时轻微再对齐"。位图分支本来就如此
      //   （`PageBitmapList` 只给一份比例，注释已在 mod.rs 里写明理由）。
      fallbackAspect = this.prep.aspect;
      geomW = null;
    } else {
      const d = await this.ensurePdfDoc(path);
      const geoms = await pdfPageGeometries(d);
      for (let i = 0; i < geoms.length && i < total; i++) {
        const g = geoms[i];
        if (g.width > 0) aspectMap.set(i + 1, g.height / g.width);
      }
      // 页盒宽度 = `ptW × fitScale(ptW, avail)` —— 与既有路径**同一个纯函数**。
      // ⚠ 第三参数是倍率（批 2-A 加的）：缩放时用它、文本层用它、画面用它，
      //   三处同一个函数才可能逐像素对齐。
      geomW = (p, availWidth): number => {
        const g = geoms[p - 1];
        return g && g.width > 0 ? g.width * fitScale(g.width, availWidth, this.zoom) : availWidth;
      };
      if (geoms.length > 0 && geoms[0].width > 0) fallbackAspect = geoms[0].height / geoms[0].width;
    }
    // 记一份给缩放重排用：`applyZoom` 改完倍率要按**新倍率**重算每页多宽。
    this.pdfWidthOf = geomW;

    // ── 容器类名与格式标记：既有路径由 `renderDoc` 加，懒路径不走它 ⇒ 在这里补 ──
    // 漏了的话容器不是 flex（页与页之间没有间距），`data-format` 也缺席
    // ⇒ 按格式分派的样式全部落空。两处都只是"看着有点怪"，不会报错。
    container.classList.add('study-doc');
    container.dataset.format = 'pdf';

    this.lazy = new LazyPages(container, {
      pages: total,
      availWidth: avail,
      // ~ 原生文字层分支：宽度与既有路径**同源**（同一个 `fitScale`）。
      // 扫描件分支量不出 pt 尺寸（OCR 缓存里只有像素）⇒ 用可用宽，画完再按源像素锁定。
      // ⚠ 倍率在这里是"现值"：`relayout` 会把这个闭包整个换成按新倍率的版本。
      // ⚠ 2026-11-20 修：**`geomW` 为 null 时不能传这个闭包**。上面"比例已知"
      //   那条捷径（`prep.aspect > 0`）会把 `geomW` 置 null，此时这里若还传
      //   `(p) => geomW!(p, avail)`，第一次排版就抛 `TypeError: null is not a
      //   function`，整本书一片空白。传 `undefined` 才是那句话的本意 ——
      //   `lazy` 侧（`lazy.ts:167`）不传就退回"宽度一律用 availWidth"。
      //   这个 bug 之前一直藏着，因为**从来没有一本书真的加工完过**（`aspect`
      //   恒 0.0 ⇒ 永远走下面 else 那条量几何的路）；今天 PDF 能加工了才炸出来。
      widthOf: isScan || !geomW ? undefined : (p) => geomW(p, avail),
      aspectOf: (p) => aspectMap.get(p) ?? fallbackAspect,
      bitmapOf: async (p) => {
        if (!bitSet.has(p)) return null;
        try {
          return await studyPageBitmap(path, p);
        } catch (e) {
          // 位图读不出来 ⇒ 回落 pdf.js 单页渲染。**不静默**：这一条是
          // "位图缓存与磁盘不一致"的唯一可见出口。
          console.warn(`[ui:reader] 第 ${p} 页位图读取失败，回落渲染：${String(e)}`);
          return null;
        }
      },
      fallback: async (p, pageEl) => {
        const d = await this.ensurePdfDoc(path);
        // 倍率取**调用时**的值：懒加载是滚到才画，那时用户可能已经改过大小。
        await paintPdfPageInto(pageEl, d, p, avail, this.zoom);
      },
      onPainted: (p, pageEl) => {
        // 重构步骤 3：手写层（含步骤 4 的套索）随"这一页画出来了"一起挂。
        this.mountInkForPage(pageEl, p);
        // ⚠ 2026-10-22（批 1）：这里原本有 `this.savePageBitmap(p, pageEl)` ——
        //   阅读页顺手把**屏上尺寸**的位图落盘。它有两个坏处：
        //   ① 每翻一页都付一次 `toBlob` 编码（17–20 ms）+ base64 IPC + 后端同步转码；
        //   ② 屏上尺寸（720×1018）比加工尺度（长边 1600）小 ⇒「已存在即跳过」让
        //      先读过的页**永久低清**（实测真书前 126 页 660×903、后 570 页 1168×1600）。
        //   位图现在**只由加工任务产生**（上传后一次性做完），阅读页不再写盘。
        //
        // ── 批 3：文字层也在这里建（**翻到哪建哪**）───────────────────────────
        // 扫描件没有文字层，直接跳过。原生文字层 PDF 才建，且**只建这一页**。
        // 为什么放在"画出来之后"而不是"画之前"：先出像素、后出可选文字，
        // 用户看到的第一眼就是完整的图；反过来会让首屏白等一轮文字层。
        if (!isScan) void this.buildTextLayerForPage(p, pageEl, avail);
        this.setProgressLazy(total);
      },
      onLoading: (p) => {
        log(`[ui:reader] 按需加载第 ${p} 页`);
      },
      onFailed: (p, e) => {
        console.warn(`[ui:reader] 第 ${p} 页没能显示：${String(e)}`);
        this.setProgressLazy(total);
      },
    });

    this.setProgressLazy(total);
    log(
      `[ui:reader] 懒路径：共 ${total} 页｜${isScan ? '扫描件' : '原生文字层'}` +
        `｜页面位图 ${bits.pages.length} 页` +
        `（${isScan ? '**未读文档字节**' : '文字层来自 pdf.js'}、未批量渲染）`,
    );
    return true;
  }

  /**
   * 懒开 pdf.js 句柄（兜底渲染用）。
   *
   * 只有**滚到一页没有位图的页**时才会走到这里 ⇒ 用户滚到"位图已存下的部分"之后
   * 才付那一次"读 71 MB + 解析"的代价（实测 ≈0.13 s，但 IPC 传输另算）。
   */
  private async ensurePdfDoc(
    path: string,
  ): Promise<Awaited<ReturnType<typeof openReaderDoc>>> {
    if (!this.pdfDocPromise) {
      const t0 = performance.now();
      this.pdfDocPromise = (async () => {
        const bytes = await studyDocBytes(path);
        const d = await openReaderDoc(path, bytes);
        log(
          `[ui:reader] 懒开 pdf.js 句柄 ${Math.round(performance.now() - t0)} ms` +
            `（第一次需要兜底渲染时才付）`,
        );
        return d;
      })();
      // ⚠ 失败必须把 promise 清掉：留着它的话一次网络/解码失败之后**永远**不再重试，
      //   而症状只是"某些页永远画不出来"（页数一多就没人注意）。
      this.pdfDocPromise.catch(() => {
        this.pdfDocPromise = null;
      });
    }
    return this.pdfDocPromise;
  }

  /**
   * 为**某一页**建原生文字层（翻到哪建哪，批 3）。
   *
   * ── 为什么是"一页一次"而不是"打开时全建" ────────────────────────────────
   * 全建的做法（699 次串行 await：`getPage` + `getTextContent` + `TextLayer.render`
   * + 往 DOM 塞成百上千个绝对定位 span）在打开动作里要走几十秒，期间界面持续顿挫。
   * master 的取舍是「翻到哪建哪」——代价只是新翻到的页选字晚几十毫秒。
   *
   * ── 三条纪律 ───────────────────────────────────────────────────────────
   * ① **幂等**：同一页重复调用（滚动来回）不许叠两层 span ⇒ `dataset.textLayer` 标记。
   * ② **失败不弹**：这里逐页触发，699 页里若整本失败会刷满右栏。只 `console.warn`，
   *    右栏留给"这份文档完全没文字"那个总出口（`showNotPrepared`）。
   * ③ **卸载后不许再动 DOM**：`this.lazy` 被 `unmount` 清空即视为已拆 ⇒ 直接返回。
   */
  private async buildTextLayerForPage(
    pageNo: number,
    pageEl: HTMLElement,
    avail: number,
  ): Promise<void> {
    if (pageEl.dataset.textLayer === 'done') return;
    // 正在建（同一页被 onPainted 与兜底渲染各触发一次）⇒ 不重复
    if (pageEl.dataset.textLayer === 'busy') return;
    pageEl.dataset.textLayer = 'busy';
    try {
      const doc = await this.ensurePdfDoc(this.docPath ?? '');
      // ⚠ 倍率必须与画面**同一个值**（批 2-A）：`buildPdfTextLayerInto` 与
      // `paintCanvasInto` 共用 `fitScale` 这一个纯函数算 viewport，只是各自调一次。
      // 两边倍率不一致 ⇒ 文字层的 span 与画面对不上，症状是"看着没问题、
      // 圈选圈到隔壁的字"。所以这里读**当下**的 `this.zoom`（懒加载是滚到才建）。
      await buildPdfTextLayerInto(pageEl, doc, pageNo, avail, this.zoom);
      pageEl.dataset.textLayer = 'done';
    } catch (e) {
      // 回退成空标记：下次滚回来还能再试一次（一次失败不该让那页永久不可选）
      delete pageEl.dataset.textLayer;
      console.warn(`[ui:reader] 第 ${pageNo} 页文字层建失败（不可选中，整本仍可读）：${String(e)}`);
    }
  }

  private setProgressLazy(total: number): void {
    this.setProgress('lazy', this.lazy?.painted ?? 0, total);
  }

  // ── 布局 ────────────────────────────────────────────────────────
  //
  // 2026-10-22：`applyLayout()` 整块删除。
  //
  // 它当年存在只有一个目的 —— 按可用宽在「右栏 / 抽屉」之间二选一。
  // 右栏和抽屉都删了（卡片改成页面中央的浮层，正文占满宽度），
  // 于是这个函数**没有可判的东西了**：留着它、连同 `resize` 监听一起，
  // 会变成"每次改窗口都跑一遍什么也不做的代码"，后来的人还得先读它才敢删。
  //
  // ⚠ 自检 `study.ts` 里 `applyLayout()` 的调用点也一并删（见该文件的 layout 段）。

  // ── 交互 ────────────────────────────────────────────────────────

  /**
   * 「这份文档没有可提取的文字」的明确提示（阅读页不再自动加工之后的必需件）。
   *
   * ── 为什么必须显式 ──────────────────────────────────────────────────────
   * 没有文字层的页面在 DOM 里**一个字都没有**；若不说明，用户看到的正是他早先
   * 报过的那句「现在没有任何可点区域」—— 而真相是"没有文字可点，但套索能用"，
   * 两件事长得一模一样。
   *
   * ⚠ 重构步骤 2′：原文案是"还没制作 → 回学习区点「制作智能学习文档」"。
   *   「制作」连同它的面板一起取消了（计划 D11）⇒ 提示改成说清**还能怎么用**：
   *   套索不依赖文字层，圈住一块就能出卡。
   */
  /**
   * 显示"这份文档没有可点的文字"的提示。
   *
   * ── 三种情形，三句不同的话（2026-11-15 批 12 拆开）────────────────────────
   * 原来只有两种（`scan` / `empty`），实测**两条都在说假话**：
   *   · 0 字节的 `样例-空文件.txt` 被说成「这是一份扫描件……用套索圈住」；
   *   · `样例-网页.html` 明明画出来了，却被说「没有可提取的文字，暂时点不动」。
   * 现在加第三种 `blank`（文件本身就是空的）—— 它既不该说"扫描件"，
   * 也不该给套索指引（对着空气圈选只会让人更困惑）。
   *
   * @param isScan   是不是扫描件（原生没有文字层，但页面上有像素可圈）
   * @param degraded 判断失败时的原因（如实带上，不隐瞒）
   * @param blank    文件本身是空的（0 字节）。此时忽略 `isScan`。
   */
  private showNotPrepared(
    isScan: boolean,
    degraded?: string,
    blank?: boolean,
  ): void {
    const box = document.createElement('div');
    box.className = 'reader__notprepared';
    // ⚠ 判据 `the_notice_is_marked_and_splits_the_two_cases` 钉的是
    //   `isScan ? 'scan' : 'empty'` 这个字面量 —— 保持它原样不动，
    //   `blank` 作为**第三种**状态单独标记（自检按 `data-not-prepared` 查）。
    box.dataset.notPrepared = blank ? 'blank' : isScan ? 'scan' : 'empty';
    const p = document.createElement('p');
    p.className = 'reader__notprepared-text';
    p.textContent = blank
      ? t('reader.showNotPrepared.01')
      : isScan
        ? t('reader.showNotPrepared.02')
        : t('reader.showNotPrepared.03');
    box.appendChild(p);
    // ⚠ `degraded` = 「没判断出是不是扫描件」。此时**照样给套索指引**：
    //   套索对**任何**格式都不依赖文字层，所以这句话在两种情形下都成立 ——
    //   不给才是隐瞒（用户会以为整份文档都用不了）。
    // 空文件例外：页面上一片空白，圈选没有意义，给了反而是误导。
    if (!blank && (isScan || degraded)) {
      const hint = document.createElement('p');
      hint.className = 'reader__notprepared-hint';
      hint.textContent =
        t('reader.showNotPrepared.04');
      box.appendChild(hint);
    }
    if (degraded) {
      // 如实说明"这条判断没做成"，而不是让它悄悄消失。
      const why = document.createElement('p');
      why.className = 'reader__notprepared-degraded';
      why.textContent = t('reader.showNotPrepared.05', { degraded: degraded });
      box.appendChild(why);
    }
    // 放在正文滚动区**之外**（顶部）：滚动时它不该跟着跑掉，
    // 也不该挤在原文的第一页前面（那会让人以为"原文长这样"）。
    const host = this.el.querySelector<HTMLElement>('.page-reader__head');
    (host ?? this.el).appendChild(box);
  }

  /**
   * 把后端返回的卡适配成批8 组件的输入（**只做适配，不拼正文**）。
   *
   * `unitId` = **产出这张卡的原文单元**。它是本页唯一掌握的坐标，溯源跳回要用它；
   * 追问卡沿用它父卡的 `unitId`（追问卡自己没有原文位置）。
   *
   * ── 2026-10-22 改成"开一张浮层卡" ────────────────────────────────────────
   * 旧版往右栏那个常驻容器里**追加**，形成一条卡片时间线。改版后（拍板 3：
   * "一次只显示一张，关掉再点下一张"）这里变成**开**一张卡：
   *   · `openFloatCard(this.el, …)` 内部**先关掉上一条**，所以天然只有一张；
   *   · 卡身里仍然套一层 `.reader__thread` —— 追问要在这张卡下面挂
   *     "问气泡 + 答卡"形成子链，子链必须与主卡同层，否则答卡会掉到
   *     "来源说明"下面，看起来像另一张独立的卡（这条理由旧版同样成立，保留）。
   *
   * ⚠ `cardsAdded` 仍只在**真的开出一张卡**时 +1（自检靠它数"点一次 +1"）。
   */
  /**
   * 把一张卡显示成**与卡片区完全同一张卡**（★ 2026-11-18「一模一样」批次）。
   *
 * ── 为什么改成走 `renderCardDetail`（/ m04984）──────────
   * 改动前这里是**第二套卡片**：`.study-card`（展开详解 / 依据 / 追问输入框），
   * 而卡片区用的是 `.detail-panel`（类型标签 / 关键词 / 要点小图 / 制作时间 /
   * 编辑 / 追问 + 追问标题列表）。两套长得不一样、能做的事也不一样 ——
   * 用户在书里点开卡看到的是一个"简化版"，还找不到「编辑」。
   *
   * 现在的做法：**取回磁盘上那张卡的完整详情**（`study_card_detail_by_code`，
   * 与卡片区 `get_card` 逐字段相同），再用卡片区同一个 `renderCardDetail` 装配
   * ⇒ 书里的卡不是仿制品，而是同一张卡。
   *
   * ── `unitId` 怎么保住 ───────────────────────────────────────────────
   * 它是"这张卡是从书上哪一处来的"。卡片区的详情卡没有这个概念
   * ⇒ 记在浮层根节点的 `dataset.unitRef` 上（自检与溯源靠它找人）。
   * ⚠ 不能丢掉它：丢了以后"从卡里点回原文"就只能靠猜。
   *
   * ── 失败怎么办 ──────────────────────────────────────────────────────
   * 卡文件不在了时命令报错（带 `CARD_FILE_NOT_FOUND` 标记）⇒ 走
   * `handleOpenCardError` 说真话。**绝不**退回旧简化卡 —— 那等于悄悄退回第二套实现。
   *
   * ⚠ `cardsAdded` 仍只在**真的开出一张卡**时 +1（自检靠它数"点一次 +1"）。
   */
  private async appendCard(data: ExplainCardData, unitId: string): Promise<void> {
    // 开卡前先收掉提示条（"正在从记忆库取回这张卡…"这类）：卡出来了，那句话就没意义了。
    this.clearNotice();

    if (!data.code) {
      this.setPanelMessage(
        t('reader.appendCard.01'),
        'error',
      );
      return;
    }

    // 取回与卡片区**同一个结构**的详情（后端内部就是 `get_card`，一行都没重写）。
    let detail: CardDetailData;
    try {
      detail = (await studyCardDetailByCode(data.code)) as CardDetailData;
    } catch (e) {
      // 卡文件不在（`CARD_FILE_NOT_FOUND`）或读盘失败 —— 统一由 handleOpenCardError 说人话。
      this.handleOpenCardError(e);
      return;
    }

    // 用**卡片区同一个组件**装配。`this.el` 是阅读页根，浮层挂在它下面
    // （与卡片区把浮层挂在卡片区根下是同一手法）。
    //
    // ★ 2026-11-19：`mine` 是"这一次开出来的那一层"的占位。
    //   浮层什么时候被关（× / Esc / 点空白 / 被下一张顶替）只有它自己知道，
    //   所以必须让它关的时候喊一声，我们据此把 `this.float` 这个记牌擦掉。
    //   擦的时候要**认人**：只擦自己那一层 —— 否则连圈两下 / 点追问换卡时，
    //   后一张刚挂上就被前一张的关闭通知擦掉，又变成"点不开"。
    if (!this.el.isConnected || !await confirmCardLeave()) return;
    let mine: HTMLElement | null = null;
    const card = renderCardDetail(this.el, detail, {
      onSaved: () => {
        // 在书里改完标题/正文：卡片区那边自己会重载列表，这里只留一行日志。
        // 不用重画 —— `renderCardDetail` 的 `rerender` 已经在保存后自己重开了。
        log(`[ui:reader] 卡片已保存（在书里编辑） code=${data.code}`);
      },
      // 点「追问过的卡片标题」⇒ 换掉当前这张（全项目所有开卡都是这个行为）。
      // ⚠ 必须交回阅读页自己开：`Reader.float` 要跟着换，否则快路径会指着
      //   一张已经被移除的旧浮层（`this.float.body` 变成脱离文档的节点）。
      onOpen: (code) => void this.openCardByCode(code),
      onClose: () => {
        if (mine && this.float && this.float.layer === mine) {
          this.float = null;
        }
      },
    });

    // 溯源标记：`.reader__card-item` 是**读书页专属的外壳**（卡片区没有它）。
    // 它必须包住卡盒，而不是挂在层上做兄弟 —— 自检与 `openCardByCode` 的快路径
    // 都是"在条目里找 `.detail-panel` / 找 `data-unit-id`"，做成兄弟就全都找不到。
    // ⚠ 包一层不改卡片区那套 DOM：卡盒自己的类、结构、子节点一个字节没动。
    const hostLayer = card.closest<HTMLElement>(`.${FLOAT_LAYER_CLASS}`);
    const item = document.createElement('div');
    item.className = 'reader__card-item';
    item.dataset.unitId = data.code;
    item.dataset.unitRef = unitId;
    if (hostLayer) {
      hostLayer.appendChild(item);
      // 把卡盒搬进外壳（appendChild 会自动从原父节点解绑）。
      item.appendChild(card);
      hostLayer.dataset.unitRef = unitId;
    }
    // `float.body/head/foot` 一律指到**整层**：这几处的用法都是
    // "在这一层里找某个东西"（`body.querySelector('[data-unit-id=…]')`、
    // `panelState` 判空），指到卡盒上会找不到外壳上的 `data-unit-id`。
    this.float = hostLayer
      ? {
          layer: hostLayer,
          card,
          body: hostLayer,
          head: hostLayer,
          foot: hostLayer,
          close: () => closeFloatCard(this.el),
        }
      : null;
    // 记牌就位后再填 `mine`：上面 `onClose` 里靠它认人（此时才可能有"关掉的是我这一层"）。
    mine = hostLayer;

    this.cardsAdded += 1;
    log(`[ui:reader] 开卡 code=${data.code} 来源=${data.source} unitId=${unitId}`);
  }

  // ★ 2026-11-18「一模一样」批次：`makeCard` / `askFollowUp` **整条删除**。
  //
  //   它们造的是**第二套卡片**（`.study-card`：展开详解 / 依据 / 自己的追问输入框），
  //   而卡片区用的是 `.detail-panel`。两套并存的结果是：同样的卡，在书里点开
  //   长得不一样、也不能编辑 —— 这正是 master 说的「要和卡片区一模一样」。
  //
  //   追问也不再在读书页自己攒子链：`CardDetail.ts` 的追问区会调**同一份**
  //   `ask.ts`，问出来的卡以 `parent_id` 挂在父卡下，重新打开时列表还在。
  //   这里原来那套「问气泡 + 答卡」的 DOM 子链（`.reader__thread`）随之作废 ——
  //   它的产物只活在当前这一屏，关掉卡就再也找不回来了。
  //
  //   ⚠ 如果以后有人想在读书页做"卡内追问"，**别再把 DOM 子链写回来**：
  //     追问的持久化形式在库里（`study_card_children` 能列出来），
  //     屏幕上再攒一份就成了第三处需要同步的真相。

  // ── 重构步骤 3 · 手写批注 ──────────────────────────────────────────

  /**
   * 给**一页**挂手写层（幂等）。
   *
   * ── 为什么挂在"这一页画出来了"这个钩子上（onPage / onPainted）────────────
   * 手写层要按页盒尺寸定 backing store，而页盒尺寸是画完才被 `paintImage` 锁定的。
   * ⚠ 2026-10-22（批 1）：这个钩子**只挂手写层**了。以前它还顺手把页面位图落盘，
   *   那件事已整条删除（阅读页不再产生位图，见 `openLazyPdf` 里的说明）。
   *
   * ── 为什么追加在最后 ────────────────────────────────────────────────────
   * 手写层要在**最上层**（用户写字是覆盖在原文之上的）。查看态下它
   * `pointer-events:none` ⇒ 不会挡住下面的区域热区与文字层。
   */
  private mountInkForPage(pageEl: HTMLElement, pageNo: number): void {
    if (!this.inkStore) return;
    // ── 批 9（2026-11-15）：文本框与手写层**同页同命运** ────────────────────
    // 挂在这里而不是另开一个遍历，理由是两者要的时机完全一样：
    // "这一页真的画出来了"。懒加载 PDF 只有 `onPainted` 才会走到这里，
    // 几百页的书不会一次性造几千个框。
    // ⚠ 必须放在下面的幂等 `return` **之前** —— 手写层已挂过（canvas 在）时
    //   这一页的文本框依然要挂（两条路都会走到这里，文本框自己是幂等的）。
    void this.textboxes?.mountPage(pageNo, pageEl);
    // 批 9 · 阶段 3：插图层同理 —— 同一页同命运，理由逐字相同。
    void this.images?.mountPage(pageNo, pageEl);
    // 批 10 · 阶段 4：钉点层同理。
    void this.pins?.mountPage(pageNo, pageEl);
    // 幂等：同一页重复调用时先跳过（"逐页回调"与"补漏遍历"两条路都可能走到）。
    if (pageEl.querySelector(`.${INK_CANVAS_CLASS}`)) return;
    try {
      const p = inkPrefs();
      const layer = new InkLayer(pageEl, pageNo, this.inkStore, {
        mode: this.inkMode,
        // 批 4：笔色与笔宽**不再写死** `#111827`，按笔盒当前偏好开层。
        // 之后用户改笔盒时走 `applyInkStyleToLayers()` 热更新，不用重建这层 canvas。
        color: colorOf(p),
        width: widthOf(p),
        // 批 6-④：橡皮命中半径也来自笔盒（三档粗细），不再是写死的 0.02。
        eraserTol: eraserTolOf(p),
        onChanged: () => this.refreshUndo(),
      });
      // 批 6-③：新挂的层要跟着当前显隐状态走（否则"打开文档时藏着的圈"在看第 30 页时
      // 突然冒出来 —— 因为那一层是用默认值建的）。
      layer.setShowRegions(this.showRegions);
      this.inkLayers.push(layer);
    } catch (e) {
      // 建层失败必须可见：静默的话用户只会看到"写不上字"，而原因查不到。
      // ⚠ 用 `setPanelNote`（**追加**）而不是 `setPanelMessage`（清空后重写）：
      //   本 catch 在**滚动过程中**也会走到（`onPainted` → `mountInkForPage`），
      //   此刻右栏很可能正挂着用户已经拿到的卡 ⇒ `setPanelMessage` 的
      //   `this.panelBody.textContent = ''` 会把那张卡**连同整条时间线抹掉**，
      //   等于「为了报一个错，把用户已经拿到的东西弄丢」。
      console.warn(`[ui:reader] 第 ${pageNo} 页手写层挂载失败：${String(e)}`);
      this.setPanelNote(t('reader.mountInkForPage.01', { pageNo: pageNo, e: errText(e) }), 'error');
    }
  }

  /**
   * 补漏：给**还没挂手写层**、但**已画出像素**的页补上（幂等）。
   *
   * 只给"已画出像素"的页挂 —— 699 页的书若一次建 699 张 canvas（各带一个
   * ResizeObserver），纯属浪费；没像素的页用户也写不了字。滚到那一页时
   * `onPainted` 会把它挂上。
   *
   * ── 重构步骤 6：HTML 格式（md/txt/html/docx）────────────────────────────
   * 它们**没有** `.study-doc__page` ⇒ 定位根退到**整个文档容器**（`doc` 本身），
   * 只挂**一张** canvas（`HTML_DOC_PAGE`）。之所以能这么做，前提是排版宽度已锁死
   * （`--reader-doc-width`）—— 否则容器宽度一变，比例坐标就对不上文字。
   */
  private mountInkLayer(doc: HTMLElement): void {
    if (!this.inkStore) return;
    const pages = Array.from(doc.querySelectorAll<HTMLElement>('.study-doc__page'));
    if (pages.length === 0) {
      if (this.docFormat !== 'pdf') this.mountInkForPage(doc, HTML_DOC_PAGE);
      return;
    }
    let n = 0;
    for (let i = 0; i < pages.length; i += 1) {
      const pe = pages[i];
      if (pe.querySelector(`.${INK_CANVAS_CLASS}`)) continue;
      // ── 判"这一页能不能写字"的口径（阶段 1A 放宽）─────────────────────────
      // 原来要求页里必须有 `.study-doc__page-img, .study-doc__canvas` ——
      // 那是「PDF 页盒」的特征。成品页（md / txt 分页）里**没有位图也没有 canvas**，
      // 它的内容是文字 ⇒ 旧判据会把每一页都跳过 ⇒ 一页都写不上字，
      // 而画面看起来完全正常（工具栏的笔是亮着的）。
      // 现在认三种落点：位图 / canvas / **页内正文容器**。
      const writable =
        pe.querySelector('.study-doc__page-img, .study-doc__canvas') !== null ||
        pe.querySelector('.study-pg__body') !== null;
      if (!writable) continue;
      this.mountInkForPage(pe, i + 1);
      n += 1;
    }
    if (n > 0) log(`[ui:reader] 补挂手写层 ${n} 页（${pages.length} 页里）`);
  }

  /**
   * 建工具栏（查看 / 笔 / 橡皮 / 套索 + 撤销 + 「显示可点区域」+ `Ctrl+Z`）。
   *
   * ── 2026-10-22 为什么改插进 `.reader__toolrail` 而不是页头 ─────────────────
   * 拍板「工具按键固定在搜索框位置、不随文本滑动消失」⇒ 必须吸顶。
   * 而 `position: sticky` 的参照系是**最近的滚动祖先**，工具栏只有成为
   * `.reader__doc-scroll` 的直接子元素才真的钉得住（它现在就在那个容器的第一行，
   * 由 `renderDoc` 建好）。挂在页头（滚动容器之外）只是"本来就不会滚"，
   * 换个结构就静默失效 —— 那是最难归因的一类退化。
   */
  private buildAnnotToolbar(_head: HTMLElement): void {
    void _head; // 参数保留：调用点按"页头"的语义传进来，但工具栏已不挂在页头上。
    const rail = this.toolrail;
    if (!rail) {
      // 没有吸顶条就没有落点。这不是"优雅降级"的场景：说明 `renderDoc` 的建法被改坏了。
      log('[ui:reader] 没有吸顶工具栏容器，工具栏未挂载');
      return;
    }
    // ── 批 7（2026-11-14 · master 拍板 A 案）：一整行图标带，分左右两段 ────────
    //
    //   ┌───────────────────────────────────────────────┬──────────────────────────┐
    //   │ 目录 书签 │ 笔 荧光笔 橡皮 笔盒 撤销 │ 显示圈选 │ ●●●  ▁▄█ │ −100%+ 整页 ⛶ │
    //   └───────────────────────────────────────────────┴──────────────────────────┘
    //     └── 左段：会越加越多的"操作"（可横向滑动）       └── 右段：钉死不动 ───┘
    //
    // ── 为什么分两段（而不是像旧版那样一整排按钮 + 允许换行）──────────────────
    // master 明确「菜单都不收，后续还会添加其他功能」。工具只增不减，而窗口最窄
    // 可以到 1000px（`tauri.conf.json` 的 `minWidth`）。一整排必然溢出，溢出的
    // 处理只有两条路：收进 `⋯` 菜单（被否了），或折成两排（旧版的做法 ——
    // 而吸顶条占的高度是滚不掉的，等于永久压扁正文，1024 宽实测就折了）。
    // ⇒ 唯一剩下的做法：左段自己滑，右段用 `flex:none` 钉住。像墙上贴的长纸条，
    //   纸条能左右拉，右边的图钉不动。
    //
    // ⚠ 右段钉死**不能**用 `position: sticky`：这个容器的两轴都不是滚动容器
    //   （真正在滚的是 `#app-content`，隔了两代），sticky 找不到可粘的参照系 ——
    //   实测在 `scrollLeft = 400` 时 `left` 从 36 变成 -364。`railShiftHandler`
    //   那段注释记着这次失败。
    const row = document.createElement('div');
    row.className = 'reader__rail-row';

    const left = document.createElement('div');
    left.className = 'reader__rail-scroll';
    left.dataset.role = 'rail-scroll';

    // 分组之间的竖线：一条上会有十几个图标，纯靠间距分不出"哪些是一类"。
    const mkSep = (): HTMLElement => {
      const sep = document.createElement('span');
      sep.className = 'reader__rail-sep';
      sep.setAttribute('aria-hidden', 'true');
      return sep;
    };

    // ── 第一组：文档（目录 + 加书签）────────────────────────────────────────
    // 放最左边（2026-11-13 批 2-B）：它们是"读之前先扫一眼"的东西，与最右边
    // "读的时候调大小"的缩放控件一左一右，互不打架。
    const docGroup = document.createElement('div');
    docGroup.className = 'reader__rail-group';
    docGroup.dataset.role = 'rail-doc';
    docGroup.appendChild(this.buildNavButton());
    // 「加书签」紧跟「目录」（批 2-C）：加完顺手就能开面板核一眼。
    docGroup.appendChild(this.buildBookmarkButton());
    left.appendChild(docGroup);
    left.appendChild(mkSep());

    // ── 第二组：笔（笔 / 荧光笔 / 橡皮 / 笔盒 / 撤销）─────────────────────
    const tools = document.createElement('div');
    tools.className = 'reader__rail-group';
    tools.dataset.role = 'ink-tools';
    // 批 7：签名从 `mk(文字, 模式)` 改成 `mk(图标, 悬停提示, 模式)`。
    // 顺序「笔 → 荧光笔 → 橡皮」是手写笔记的共同习惯：由细到粗再到擦。
    const mk = (icon: IconName, tip: string, mode: InkMode): void => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'reader__tool';
      b.dataset.inkMode = mode;
      b.innerHTML = iconSvg(icon);
      // ⚠ `data-tip` 不能空：自检会逐个查（漏一颗就变红）；而且这一条上全是图标，
      //   没有悬停提示的话，用户根本猜不出哪颗是荧光笔、哪颗是橡皮。
      b.dataset.tip = tip;
      b.setAttribute('aria-label', tip);
      b.setAttribute('aria-pressed', String(this.inkMode === mode));
      // 批 6-③：**再点一次当前工具 = 回到查看态**。
      // 去掉「查看」按钮之后必须留一条退路，否则进了笔就出不来（那比按钮多更糟）。
      // 选它而不是另加一个"退出"按钮：同一个键管进和出，是画图软件里最不需要解释的手势。
      b.addEventListener('click', () => {
        const next: InkMode = this.inkMode === mode ? 'view' : mode;
        this.setInkMode(next);
        if (next === 'view') this.tip(t('reader.mk.01'));
      });
      tools.appendChild(b);
    };
    // ── ★ 2026-11-14 批 6-③：**去掉「查看」按钮** ──────────────────────────
    // master 原话：「查看、显示可点区域、套索这三个按钮功能混乱…查看和显示可点区域
    // 合并为一个显示圈选键」。
    // ⇒ 那个位置现在由「显示圈选」（`this.regionToggle`）占着，它既管
    //   "把圈过的内容摊出来 / 藏起来"，也就顺带承担了"我只是想看看"这层意思。
    // 退出画字不靠它：再点一下当前的笔就是查看态（见上面 `mk` 里的说明）。
    mk('pen', t('reader.buildAnnotToolbar.01'), 'pen');
    // 批 4：荧光笔（半透明、宽、高压感会透出底下的字）。
    mk('marker', t('reader.buildAnnotToolbar.02'), 'marker');
    mk('eraser', t('reader.buildAnnotToolbar.03'), 'eraser');
    // ── ★ 2026-11-18：书内「套索」整条路线已删 ──────────────────────────────
    // 历史上这里有过一颗常驻「套索」按钮（批 6-③ 删掉按钮、只留快捷键与笔侧键），
    // 现在连"画圈"这个动作本身都不在书里做了 —— 圈由**全局圈选**（Alt+1）画，
    // 画完自动落成本页痕迹；痕迹只做两件事：**点一下开卡**、**右键删除**。
    // ⇒ 工具栏上没有任何"进圈选态"的入口，`InkMode` 里也没有 `'lasso'` 了。
    //
    // 批 4：颜色 + 粗细收进「笔盒」抽屉（见 `buildInkBox`）。挂在这里是因为
    // 它属于"怎么写字"，跟查看/橡皮不是同一类，但又要挨着它们才顺手。
    // 批 7 补充：抽屉**保留**（master 拍板「颜色粗细常驻但保留抽屉」）——
    // 常驻只放三个颜色当快捷键，完整六色仍在抽屉里挑。
    const box = this.buildInkBox();
    tools.appendChild(box);
    const undo = document.createElement('button');
    undo.type = 'button';
    undo.className = 'reader__tool';
    undo.dataset.role = 'ink-undo';
    undo.innerHTML = iconSvg('undo');
    undo.dataset.tip = t('reader.buildAnnotToolbar.04');
    undo.setAttribute('aria-label', t('reader.buildAnnotToolbar.05'));
    undo.disabled = true;
    undo.addEventListener('click', () => void this.undoInk());
    // 可撤时才亮的那颗小点：这一条上没有文字能写"没东西可撤"，
    // 灰掉的按钮 + 亮着的小点是最省地方的表达。
    const undoDot = document.createElement('span');
    undoDot.className = 'reader__tool-dot';
    undoDot.dataset.role = 'ink-undo-dot';
    undoDot.hidden = true;
    undo.appendChild(undoDot);
    tools.appendChild(undo);
    this.undoBtn = undo;
    left.appendChild(tools);
    left.appendChild(mkSep());

    // ── 第三组：显示圈选 ───────────────────────────────────────────────────
    // 「显示可点区域」也是"工具"，一并钉住（原来它在页头，会随正文滚走）。
    // 它是 `renderDoc` 里就造好的那颗 `.reader__tool`，这里只套一层组容器，
    // 好让分隔线的左右间距与别组一致。
    // ⚠ 以后加新工具就接在这里（master：「后续还会添加其他功能」）。
    if (this.regionToggle) {
      const regionGroup = document.createElement('div');
      regionGroup.className = 'reader__rail-group';
      regionGroup.dataset.role = 'rail-region';
      regionGroup.appendChild(this.regionToggle);
      left.appendChild(regionGroup);
    }
    left.appendChild(mkSep());

    // ── 第四组：往纸上"放东西"（批 9 · 2026-11-15）──────────────────────
    // 文本框 / 图片 / 标注钉点三样都属于"插一个东西上去"，与上面"在纸上写字"
    // （笔/荧光笔/橡皮）是两类操作，所以单独一组、再隔一条线。
    // 阶段 3（图片）与阶段 4（钉点）以后就接在这一组里，**不要再开新组**。
    const insertGroup = document.createElement('div');
    insertGroup.className = 'reader__rail-group';
    insertGroup.dataset.role = 'rail-insert';
    this.textboxBtn = this.buildTextboxButton();
    insertGroup.appendChild(this.textboxBtn);
    this.imageBtn = this.buildImageButton();
    insertGroup.appendChild(this.imageBtn);
    // 批 10 · 阶段 4：钉点。
    this.pinBtn = this.buildPinButton();
    insertGroup.appendChild(this.pinBtn);
    left.appendChild(insertGroup);

    // ── 右段：钉死不动 ─────────────────────────────────────────────────────
    // 配色 + 粗细 + 缩放 + 整页 + 全屏。为什么这些放右边：它们是**读的时候随时要改**
    // 的东西（换色、调粗、放大、看不完就全屏），而那时手上正拿着笔在写 ——
    // 如果它们跟着左段一起滑，每次换颜色都要先滑一下找它，那还不如不放。
    const extras = document.createElement('div');
    extras.className = 'reader__rail-extras';
    extras.dataset.role = 'rail-extras';
    // 常驻三色 + 三档粗细（批 7 新增）。master 拍板「颜色粗细常驻但保留抽屉」。
    this.colorGroup = this.buildColorGroup();
    this.sizeGroup = this.buildSizeGroup();
    extras.appendChild(this.colorGroup);
    extras.appendChild(this.sizeGroup);
    extras.appendChild(mkSep());
    // 缩放控件放最右边（2026-11-13 批 2-A）：先扫一眼工具，再调大小。
    extras.appendChild(this.buildZoomControls());
    // 「适合整页」+「全屏」（批 7 丙 + 甲）
    extras.appendChild(this.buildFitButton());
    extras.appendChild(this.buildImmersiveButton());

    // ── ★ 2026-11-19「返回学习区」：钉在**最左**，且**不跟着左段横向滑动** ──
    // 为什么放在 `left` 外面（而不是作为 `left` 里的第一组）：
    //   `left` 是唯一可横向滚动的那一截（`.reader__rail-scroll`）。放进去的话，
    //   用户把工具带往右滑一段之后，"返回"就被滑到看不见的左边去了 ——
    //   而它正是那种"急着用的时候必须立刻找到"的按钮。
    //   放在 `left` 前面 = 像图钉一样钉在纸条最左端，纸条怎么拉它都不动。
    // 为什么它是"离开这本书"所以必须与右边那串读写工具分开：
    //   挨着笔/橡皮放，在一个要频繁点笔的手势流里，误触一次就直接跳出书了。
    const backGroup = document.createElement('div');
    backGroup.className = 'reader__rail-group reader__rail-pinned';
    backGroup.dataset.role = 'rail-back';
    backGroup.appendChild(this.buildBackButton());

    row.appendChild(backGroup);
    row.appendChild(left);
    row.appendChild(extras);
    // 插在提示条**之前**：提示条是 `flex-basis:100%` 独占一行的，
    // 放在它后面按钮会被挤到下一行去。
    rail.insertBefore(row, this.notice);

    // 左段溢出时更新右边缘的淡出与阴影（窗口改大小、按钮增减都要重算）。
    this.railRow = row;
    this.railScroll = left;
    // 用 `ResizeObserver` 而不是只听 `window.resize`：以后加个新工具不会触发
    // window resize，但会改变左段可用宽度 —— 那时那个淡出提示就漏更新了。
    if (typeof ResizeObserver !== 'undefined') {
      this.railObserver = new ResizeObserver(() => this.syncRailOverflow());
      this.railObserver.observe(left);
    }
    left.addEventListener('scroll', () => this.syncRailOverflow(), { passive: true });
    // 等这一帧布局完再算：刚插进 DOM 时 `scrollWidth` 还是 0。
    requestAnimationFrame(() => this.syncRailOverflow());

    this.inkKeyHandler = (e: KeyboardEvent) => {
      // ── 批 8：先让位给输入框 ──────────────────────────────────────────
      // 这条判断在批 8 之前是**没有的**，症状：用户在可编辑文本框 / 加书签
      // 改名框里按 `Ctrl+Z` 想撤文字，这里会 `preventDefault` 掉并去撤销**笔迹**
      // —— 文字没撤、笔迹反被撤，而画面上没有任何报错。
      // 判据抽在 `dom-guard.ts`（与 `zoomKeyHandler` 同一份，不再各写一份）。
      if (isTypingTarget(e.target)) return;
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && (e.key === 'z' || e.key === 'Z')) {
        e.preventDefault();
        void this.undoInk();
        return;
      }
      // ── 2026-11-18：`Ctrl+Shift+L` **已取消**（master 拍板「彻底删」）──────
      // 它原来是"进/出书内套索态"的快捷键。书内套索整条路线删掉之后，
      // 这个键不再做任何事 —— 也**不**去 `preventDefault`（免得白占一个组合键）。
      // 现在圈选只有一条路：全局快捷键（默认 Alt+1）。
      // ── 批 9（2026-11-15）：`Delete` 删掉选中的文本框 ────────────────────
      // 为什么放在这里而不给框自己挂 keydown：框只有被选中时才该响应，
      // 而"谁被选中"这件事只有 `TextBoxLayer` 知道（它管选中态）。
      // 上面那条 `isTypingTarget` 已经挡掉了"正在框里打字时按 Delete"
      // —— 那种时候删的是字，不是框。
      // ⚠ **只认 `Delete`，不认 `Backspace`**：阅读页里 `Backspace` 在很多人手上
      //   是"后退"，让它删掉一个框属于误伤（而且删完只能靠撤销救）。
      if (e.key === 'Delete') {
        // 文本框 / 图片 / 钉点各管各的选中态；哪个先认领就由哪个处理。
        // 三颗都有选中时**不会同时为真**（点击空白处会各自取消选中），
        // 所以这里用 `||` 的短路语义是安全的。
        // ⚠ 钉点`handleDeleteKey` 在"卡片开着"时返回 false —— 那种时候
        //   用户想删的是卡片里的字，不是钉点本身。
        if (
          this.textboxes?.handleDeleteKey() ||
          this.images?.handleDeleteKey() ||
          this.pins?.handleDeleteKey()
        ) {
          e.preventDefault();
        }
      }
    };
    document.addEventListener('keydown', this.inkKeyHandler);

    // ── 2026-11-18：**点痕迹 = 直接开卡**（master 拍板「右键删除」）─────────
    // 手写层在查看态是 `pointer-events: none`（故意的：不挡文字选择与滚动）
    // ⇒ 画布自己收不到点击，所以在文档级听 click，再按页盒矩形反查落在哪一页。
    // 两件本来互斥的事同时成立：画布不吃事件，但能回答"这一点是不是点中了某条痕迹"。
    //
    // ⚠ 与旧版的差别（旧版是"点出来一个「打开 / 删除圈选」菜单再点一次」）：
    //   现在是**一下就在浮层里打开那张卡**。少一次点击，也就少一个"点了没反应"的机会。
    //   「删除圈选」搬到右键（见 `regionContextHandler`）。
    this.regionClickHandler = (e: MouseEvent) => {
      // 只在"痕迹可见 + 不在画字状态"时接管；其余情况让事件照常走。
      if (!this.showRegions) return;
      if (this.inkMode !== 'view') return;
      if (this.inkLayers.length === 0) return;
      const target = e.target as Element | null;
      // 点在工具栏 / 提示条 / 面板上不算（那些地方有自己的交互）。
      if (!target || !target.closest('.reader__doc')) return;
      const hit = this.regionAtPoint(e.clientX, e.clientY);
      if (!hit) return;
      void this.openCardByCode(hit.lasso.cardCode, hit.page, hit.lasso);
    };
    document.addEventListener('click', this.regionClickHandler);

    // ── 2026-11-18：**右键痕迹 = 「删除圈选」**（master 拍板「只放一项」）────
    // 为什么用 `contextmenu` 而不是 `mousedown` + 右键判断：`contextmenu` 是浏览器
    // 对右键的**语义事件**（触控板双指、触摸长按也会发它），比自己拼鼠标键更全。
    // 为什么必须先 `preventDefault()`：不拦的话系统菜单会盖在我们菜单上面。
    this.regionContextHandler = (e: MouseEvent) => {
      if (!this.showRegions) return;
      if (this.inkMode !== 'view') return;
      if (this.inkLayers.length === 0) return;
      const target = e.target as Element | null;
      if (!target || !target.closest('.reader__doc')) return;
      const hit = this.regionAtPoint(e.clientX, e.clientY);
      if (!hit) return;
      // 命中痕迹才拦系统菜单 —— 在正文其它地方右键仍应该是系统的"复制/翻译"。
      e.preventDefault();
      const lasso = hit.lasso;
      const page = hit.page;
      showContextMenu(e.clientX, e.clientY, [
        {
          label: t('reader.buildAnnotToolbar.06'),
          // ⚠ `danger: true` 只是**红色**，不是"危险操作"意义上的不可逆：
          //   删的只是圈，卡片留在记忆库里（重圈同区域可再取回）。
          danger: true,
          onSelect: () => void this.removeRegionMarker(page, lasso),
        },
      ]);
    };
    document.addEventListener('contextmenu', this.regionContextHandler);

    // ── 2026-11-19（master）：「鼠标悬停在痕迹上要变成可点击的手形」─────
    // 为什么不能把 `cursor: pointer` 写在画布上：手写层在查看态是
    //   `pointer-events: none`（故意的，不然会挡住选字与滚动），它**根本收不到**
    //   鼠标移动 ⇒ 画布上的任何 `:hover` / cursor 都不会生效。
    // 所以挂在 document 上，用**和点击完全同一套判定**（`regionAtPoint`）来看
    //   鼠标现在是不是落在某条痕迹上 —— 这样"变手形"和"点得开"永远是同一个答案，
    //   不会出现"手形了但点不开"。
    //
    // 两处性能约束（move 每秒几十次，且 `regionAtPoint` 每次要量页盒）：
    //   ① 用 `requestAnimationFrame` 合并：一帧最多算一次；
    //   ② 只在**状态要变**时才写 DOM（`.classList.toggle` 同一个值不会触发样式重算）。
    this.traceHoverRaf = 0;
    this.traceHoverOn = false;
    this.regionHoverHandler = (e: PointerEvent) => {
      this.traceHoverX = e.clientX;
      this.traceHoverY = e.clientY;
      if (this.traceHoverRaf) return;
      this.traceHoverRaf = window.requestAnimationFrame(() => {
        this.traceHoverRaf = 0;
        this.applyTraceHover();
      });
    };
    document.addEventListener('pointermove', this.regionHoverHandler, { passive: true });

    // 滚动会把痕迹挪走，而鼠标没动 ⇒ 不重算的话光标会停在"痕迹已经不在了"的地方。
    // 用 capture 是必须的：真正在滚的是 `#app-content`，scroll 事件不冒泡。
    this.regionHoverScrollHandler = () => {
      this.setTraceHover(false);
    };
    document.addEventListener('scroll', this.regionHoverScrollHandler, { capture: true, passive: true });

    // 鼠标离开窗口（去点别的程序）也要复原，否则回来时手形还挂着。
    this.regionHoverLeaveHandler = () => {
      this.setTraceHover(false);
    };
    document.addEventListener('pointerleave', this.regionHoverLeaveHandler, { passive: true });

    // ── 批 9（2026-11-15）：点空白处取消文本框选中 ─────────────────────────
    // 为什么这里能直接用 document 的 `click`：框自己只在被点时接管，
    // "点哪儿都没点中框"这件事只有 document 知道。
    // 与上面 `regionClickHandler` 分开两listen：那个只管"点圈弹菜单"，
    // 且开头就 `return`（不在圈选可见态时立刻返回），混在一起会互相挡。
    this.textboxClickHandler = (e: MouseEvent) => {
      const hit = e.target as Element | null;
      this.textboxes?.clearSelectionUnlessInside(hit);
      // 批 9 · 阶段 3：图片的取消选中同理。两处都调而不是合成一处，
      // 因为"点中的是哪一个"由各自的类判断（它们各管各的选中态）。
      this.images?.clearSelectionUnlessInside(hit);
      // 批 10 · 阶段 4：钉点同理。它自己会排除 `.kmp-pin` 与 `.kmp-pin__card`
      // （卡片挂在 body 上，不在 `.kmp-ovl` 子树里，所以必须让它自己判）。
      this.pins?.clearSelectionUnlessInside(hit);
    };
    document.addEventListener('click', this.textboxClickHandler);

    // 批 4：订阅笔盒偏好 —— 改颜色/粗细后，已挂的手写层要跟着换笔。
    // 先按需读一次设置（读到之前用默认值，界面不会空着）。
    void loadInkPrefs().then(() => {
      if (!this.inkUnsub) this.inkUnsub = subscribeInkPrefs(() => this.applyInkStyleToLayers());
      this.applyInkStyleToLayers();
      this.paintInkBox();
    });

    // ── 2026-11-18「圈选永久保留」修复：订阅「显示圈选」偏好 ─────────────
    // 为什么在文档根 click 监听之后再订阅：订阅回调只是把状态推到已挂的层上，
    // 不依赖 DOM 就绪顺序；而 `applyRegionsPref()` 会在回调里调 `setShowRegions`，
    // 那个方法本身对"层还没建好"是安全的（`inkLayers` 为空时循环不执行）。
    // ⚠ **必须退订**（见 `unmount` 的 `annotUnsub`）—— 不退订的话关掉的阅读页
    //   仍会去改已卸载的 canvas。
    if (!this.annotUnsub) {
      this.annotUnsub = subscribeAnnotPrefs(() => this.applyRegionsPref());
    }
  }

  // ── 批 4：笔盒（颜色 / 粗细 / 荧光笔）──────────────────────────────────
  // 用户只看到两个东西：工具栏上一个「笔盒」按钮，和点开后的一排色块 + 三档粗细。
  // 背后是 `study_ink` 一格 setting（按人记，不按文档记）+ 手写层的热更新入口。

  /**
   * 造「笔盒」按钮 + 抽屉面板。
   *
   * ── 为什么是抽屉不是常驻色板 ────────────────────────────────────────────
   * 6 个颜色 + 3 档粗细 = 9 个按钮。常驻会把吸顶工具栏撑成两行，
   * 而吸顶条一高就永久吃掉正文可视面积（吸顶条是 `position:sticky`，
   * 它占的高度是滚不掉的）。所以收起时只留一个按钮。
   */
  private buildInkBox(): HTMLElement {
    const wrap = document.createElement('div');
    wrap.className = 'reader__inkbox';

    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'reader__tool reader__inkbox-toggle';
    btn.dataset.role = 'inkbox-toggle';
    btn.setAttribute('aria-expanded', 'false');
    // 批 7：文字进 `data-tip`，按钮上只留图案（笔 + 右下角色点，见 `paintInkBox`）。
    btn.dataset.tip = t('reader.buildInkBox.01');
    btn.setAttribute('aria-label', t('reader.buildInkBox.02'));
    btn.title = t('reader.buildInkBox.03');
    btn.addEventListener('click', () => {
      this.inkBoxOpen = !this.inkBoxOpen;
      this.paintInkBox();
      // 批 6-⑥：展开就装"点外面收起来"，收起就摘（master：「所有点击可选择的
      // 按钮，弹出的托盘在点击其他任何非托盘的位置时，托盘要自动缩回去」）。
      // 装/摘必须成对，否则监听会越叠越多 —— 表现是"关一次要点两下才关得掉"。
      this.syncInkBoxOutside();
    });
    this.inkBoxBtn = btn;
    wrap.appendChild(btn);

    const panel = document.createElement('div');
    panel.className = 'reader__inkbox-panel';
    panel.dataset.role = 'inkbox-panel';
    panel.hidden = true;
    wrap.appendChild(panel);
    this.inkBoxEl = panel;

    this.paintInkBox();
    return wrap;
  }

  /**
   * 按当前展开态装/摘笔盒的「点外面收起来」（批 6-⑥）。
   *
   * 三件事必须一起做到，缺一条这个功能就是坏的：
   * ① 展开时装、收起时摘 —— 否则监听越叠越多，"关一次要点两下"；
   * ② trigger 传按钮本身 —— 否则点按钮收起时，`pointerdown` 先把它当外部点击
   *    关掉，紧接着 `click` 又把它开回来，表现为"点了没反应"；
   * ③ 面板是动态重画的（换笔/换档都会清空重建子节点），所以关闭时不能只
   *    看着 DOM 判断，得直接读 `this.inkBoxOpen`。
   */
  private syncInkBoxOutside(): void {
    if (this.inkBoxOutsideOff) {
      this.inkBoxOutsideOff();
      this.inkBoxOutsideOff = null;
    }
    if (!this.inkBoxOpen) return;
    const panel = this.inkBoxEl;
    if (!panel) return;
    this.inkBoxOutsideOff = installOutsideClose({
      panel,
      trigger: this.inkBoxBtn,
      onClose: () => {
        // 再点一次按钮是"自己关自己"，那条路已经由 click 处理过了；
        // 这里只处理"点到别处" —— 所以直接把状态置 false 再重画。
        if (!this.inkBoxOpen) return;
        this.inkBoxOpen = false;
        this.paintInkBox();
        this.syncInkBoxOutside();
      },
    });
  }

  /**
   * 重画笔盒的按钮态与色块（偏好变了 / 展开态变了 / 文档内切换工具都调它）。
   *
   * 「记住当前用哪支笔」用的是 `study_ink.tool`：用户点「笔」或者「荧光笔」时
   * 顺手写进去，下次打开文档还停在同一支笔上。**不**在打开文档时自动切工具
   * —— 那会让"我只想看看"变成"一进来就能误写"。
   */
  private paintInkBox(): void {
    const p = inkPrefs();
    const btn = this.inkBoxBtn;
    const panel = this.inkBoxEl;
    if (!btn || !panel) return;

    // 按钮上画出当前笔的图案 + 色点 + 粗细，用户不用点开就知道现在用的是什么。
    // 批 7：从"一个色点"改成"一支小笔 + 右下角一个色点"——这一条上全是图标，
    // 一颗孤零零的圆点混在里面会被当成"图层"或"主题"之类的按钮。
    btn.textContent = '';
    // 笔的图案随手上的工具换：橡皮时画橡皮，否则画当前那支笔。
    // 为什么跟着换而不是固定画笔：这一条上一个字的提示都没有，图案是唯一线索。
    const penIcon = document.createElement('span');
    penIcon.className = 'reader__inkbox-pen';
    penIcon.innerHTML = iconSvg(
      this.inkMode === 'eraser' ? 'eraser' : p.tool === 'marker' ? 'marker' : 'pen',
    );
    btn.appendChild(penIcon);
    const dot = document.createElement('span');
    dot.className = 'reader__inkbox-dot';
    const erasing = this.inkMode === 'eraser';
    // 批 6-④：橡皮模式下色点换成"空心圈 + 当前粗档"，与笔的实心点区分开 ——
    // 否则同一颗点，用户分不清现在拿的是笔还是橡皮。
    dot.style.background = erasing ? 'transparent' : colorOf(p);
    dot.dataset.size = erasing
      ? p.eraserSize
      : p.tool === 'marker'
        ? p.markerSize
        : p.penSize;
    btn.appendChild(dot);
    btn.dataset.tool = erasing ? 'eraser' : p.tool;
    btn.setAttribute('aria-expanded', String(this.inkBoxOpen));

    panel.hidden = !this.inkBoxOpen;
    if (!this.inkBoxOpen) return;

    panel.textContent = '';

    // ── 批 6-④：橡皮也进笔盒（master：「橡皮也要显示粗细」）─────────────────
    // 橡皮只有粗细，没有颜色 —— 所以它那一路只画三个档位，不画色板、不画换笔。
    // 判据用 `this.inkMode` 而不是 `p.tool`：橡皮不是一个"记住的笔具"，
    // 它是此刻的操作模式（`InkPrefs.tool` 只存 pen/marker 两种）。
    if (this.inkMode === 'eraser') {
      const note = document.createElement('div');
      note.className = 'reader__inkbox-note';
      note.textContent = t('reader.paintInkBox.01');
      panel.appendChild(note);
      const esizes = document.createElement('div');
      esizes.className = 'reader__inkbox-sizes';
      const eorder: InkPrefSize[] = ['thin', 'mid', 'thick'];
      for (const s of eorder) {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'reader__inkbox-size';
        b.dataset.size = s;
        b.dataset.role = 'eraser-size';
        b.textContent = sizeLabelOf(s);
        b.title = t('reader.paintInkBox.02', { p1: sizeLabelOf(s) });
        b.setAttribute('aria-pressed', String(s === p.eraserSize));
        b.addEventListener('click', () => {
          setInkPrefs({ eraserSize: s });
        });
        esizes.appendChild(b);
      }
      panel.appendChild(esizes);
      return;
    }

    const isMarker = p.tool === 'marker';
    const palette = isMarker ? MARKER_COLORS : PEN_COLORS;
    const currentColor = isMarker ? p.markerColor : p.penColor;
    const currentSize = isMarker ? p.markerSize : p.penSize;

    const colors = document.createElement('div');
    colors.className = 'reader__inkbox-colors';
    for (const c of palette) {
      const sw = document.createElement('button');
      sw.type = 'button';
      sw.className = 'reader__inkbox-swatch';
      sw.dataset.color = c;
      sw.style.background = c;
      sw.title = c;
      sw.setAttribute('aria-label', t('reader.paintInkBox.03', { c: c }));
      sw.setAttribute('aria-pressed', String(c === currentColor));
      sw.addEventListener('click', () => {
        if (isMarker) setInkPrefs({ markerColor: c });
        else setInkPrefs({ penColor: c });
      });
      colors.appendChild(sw);
    }
    panel.appendChild(colors);

    const sizes = document.createElement('div');
    sizes.className = 'reader__inkbox-sizes';
    const order: InkPrefSize[] = ['thin', 'mid', 'thick'];
    for (const s of order) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'reader__inkbox-size';
      b.dataset.size = s;
      b.textContent = sizeLabelOf(s);
      b.title = t('reader.paintInkBox.04', { p1: isMarker ? t('reader.paintInkBox.05') : t('reader.paintInkBox.06'), p2: sizeLabelOf(s) });
      b.setAttribute('aria-pressed', String(s === currentSize));
      b.addEventListener('click', () => {
        if (isMarker) setInkPrefs({ markerSize: s });
        else setInkPrefs({ penSize: s });
      });
      sizes.appendChild(b);
    }
    panel.appendChild(sizes);

    // 当前这支笔本身也放一个切换键：从笔盒里直接换笔，不用回头去点工具栏。
    const swap = document.createElement('button');
    swap.type = 'button';
    swap.className = 'reader__inkbox-swap';
    swap.dataset.role = 'inkbox-swap';
    swap.textContent = isMarker ? t('reader.paintInkBox.07') : t('reader.paintInkBox.08');
    swap.addEventListener('click', () => {
      this.setInkMode(isMarker ? 'pen' : 'marker');
    });
    panel.appendChild(swap);
  }

  /**
   * 把当前偏好的颜色/宽度塞进**已挂的每一层**。
   *
   * 为什么不是重建图层：重建会丢正在写的这一笔，也要把整页重绘一遍；
   * 而落笔时是**现读** `opts.color/width` 的，改这两个值立刻对下一笔生效。
   */
  private applyInkStyleToLayers(): void {
    const p = inkPrefs();
    for (const l of this.inkLayers) {
      l.setInkStyle(colorOf(p), widthOf(p));
      // 批 6-④：橡皮粗细也在这里刷新 —— 它同时影响命中半径与屏幕上那个圆圈。
      l.setEraserTol(eraserTolOf(p));
    }
    this.paintInkBox();
    // 批 7：常驻的颜色 / 粗细也要跟着变。它们和笔盒抽屉读的是**同一份**
    // `inkPrefs()`，但画的是两处 DOM —— 只刷抽屉的话，抽屉里选中红色、
    // 工具栏那一排却还圈着黑色。
    this.paintRailInkGroups();
  }

  // ── 批 2-A：缩放 ────────────────────────────────────────────────────────
  // 用户只看到三个东西：`−`、`100%`、`+`。背后是四条放大路 + 一个"记住每本书
  // 多大"的存档字段（复用位置记忆的 `readZoom`，不新开命令）。

  /**
   * 造工具栏最右边的缩放控件。
   *
   * 位置选择：放在「工具」（查看/笔/橡皮/套索/撤销/显示可点区域）**右边**。
   * 理由：左到右的阅读顺序是"先选怎么操作，再调看多大"，而且缩放是常驻控件，
   * 不该夹在会随模式变化的那一排中间。
   */
  private buildZoomControls(): HTMLElement {
    const box = document.createElement('div');
    box.className = 'reader__zoom';
    box.dataset.role = 'zoom';

    // 批 7：`mkBtn` 的第一个参数从"文字"改成"图标名"，文字进 `data-tip`。
    // 缩放这三颗是没有文字可读的（`−` `+` 是符号），但仍然补上悬停提示 ——
    // 这一条上全是图标，用户需要确认"这一颗是不是缩小"。
    const mkBtn = (icon: IconName, title: string, onClick: () => void): HTMLButtonElement => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'reader__tool reader__zoom-btn';
      b.innerHTML = iconSvg(icon);
      b.dataset.tip = title;
      b.title = title;
      b.setAttribute('aria-label', title);
      b.addEventListener('click', onClick);
      return b;
    };

    const out = mkBtn('minus', t('reader.out.01'), () => this.nudgeZoom(-1));
    out.dataset.role = 'zoom-out';
    const label = document.createElement('button');
    label.type = 'button';
    label.className = 'reader__tool reader__zoom-label';
    label.dataset.role = 'zoom-label';
    // 「点百分比 = 回到适合宽度」比再加一个"重置"按钮更省地方，也更像常见阅读器。
    label.dataset.tip = t('reader.buildZoomControls.01');
    label.title = t('reader.buildZoomControls.02');
    label.setAttribute('aria-label', t('reader.buildZoomControls.03'));
    label.addEventListener('click', () => this.resetZoom());
    const inBtn = mkBtn('plus', t('reader.inBtn.01'), () => this.nudgeZoom(1));
    inBtn.dataset.role = 'zoom-in';

    // ── 丙：两档预设（2026-11-14 批 7，master 拍板「先做甲乙丙」）─────────────
    // 对齐 pdf.js 的 `page-width` / `page-actual` 两种预设。原来只有一个"适合宽度"
    // （点百分比），缺「一眼看完整页」和「按原尺寸看」—— 前者是拿去对照排版时最
    // 常用的，后者是判断"这份文档到底多大"的唯一办法。
    //
    // 为什么是"点一下算出倍率"而不是固定 1.0 / 0.5：适合整页要按**当前窗口**算
    // （窗口大小不同，"整页"的倍率就不同），而"实际大小"在本项目里就是
    // 100%（适合宽度）—— 所以后者其实是**回到 100% 并说明**，不是另一个数值。
    //
    // 批 7：这两颗从胶囊里**搬出去**了。原因：胶囊是"加减一档"，塞进"一步到位"
    // 之后语义就乱了；而且「整页」本来就在右段（跟全屏一样属于"怎么看"），
    // 「实际大小」则并进了"点百分比 = 回到 100%"，省掉一颗按钮。

    box.appendChild(out);
    box.appendChild(label);
    box.appendChild(inBtn);
    this.zoomLabel = label;

    // Ctrl+滚轮：挂在 **window** 上，不在阅读页元素上。
    //
    // ── 为什么原来那条根本不生效（2026-11-14 批 6-①，master 报「Ctrl+滚轮无法使用」）──
    // 旧实现是 `this.el.addEventListener('wheel', ...)`，两个洞：
    //   ① 网页 / 电子书的正文在 `iframe` 里，滚轮事件派发给画框**内部**的文档，
    //      `iframe` 内部的事件**不会**冒泡到父文档 ⇒ 这类文档上滚轮永远收不到；
    //   ② `wheel` 的默认动作是滚动，`preventDefault` 必须挂在**真正收到事件**的
    //      那一层；挂在父级上，即使冒泡到了，滚动也早已被内层容器处理完。
    // 改成 window + capture 之后，主文档里任何位置的 Ctrl+滚轮都能拦下来；
    // 画框内部由 `attachFrameWheel()` 单独挂一份（见它的注释）。
    //
    // 只在按着 Ctrl（或 Mac 的 Cmd）时拦，其余滚轮行为一个字都不动。
    this.zoomWheelHandler = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      this.nudgeZoom(e.deltaY < 0 ? 1 : -1);
    };
    window.addEventListener('wheel', this.zoomWheelHandler, { passive: false, capture: true });

    // ── 乙：键盘快捷键（2026-11-14 批 7，master 拍板「先做甲乙丙」）─────────────
    // `Ctrl+=` / `Ctrl+-` / `Ctrl+0`，与浏览器、Edge 读 PDF 的习惯一致。
    //
    // 为什么要连 `e.key === '='` 和 `'+'` 一起认：不同键盘布局下"加号"这个键
    // 报出来的 `key` 不一样（美式键盘按住 Shift 才出 `+`，数字小键盘报 `+`，
    // 而多数人按的是等号键不按 Shift）—— 只认一个的话，一半人在自己键盘上
    // 按不出来，还以为功能没做。
    //
    // 为什么用 `keydown` 挂在 `document` 而不是阅读页：用户的手可能在工具栏、
    // 可能在正文、也可能刚从搜索框移开；只在阅读页子树里听，焦点在别处时就没反应。
    //
    // 为什么要 `preventDefault`：`Ctrl+=` 在 WebView2 里默认是"页面级放大"，
    // 不拦的话它会连工具栏一起放大，与我们的"只放大正文"打架。
    this.zoomKeyHandler = (e: KeyboardEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      if (e.altKey) return;
      // 焦点在输入框里就不管：书签改名、标签输入、搜索框都在阅读页里，
      // 在那些地方按 Ctrl+0 用户想的是"输入框"，不是"页面倍率"。
      // ── 批 8：判据收敛到 `dom-guard.ts`（三样 INPUT/TEXTAREA/contenteditable
      // 加上从祖先找 `[contenteditable]`，比原来只看 `tagName` 更严一点）。
      if (isTypingTarget(e.target)) return;
      const k = e.key;
      let dir: 1 | -1 | 0 = 0;
      if (k === '=' || k === '+' || k === 'Add') dir = 1;
      else if (k === '-' || k === '_' || k === 'Subtract') dir = -1;
      else if (k === '0' || k === ')') {
        e.preventDefault();
        this.resetZoom();
        return;
      } else return;
      e.preventDefault();
      this.nudgeZoom(dir);
    };
    document.addEventListener('keydown', this.zoomKeyHandler);

    // ── 平板上「两根手指捏合」放大/缩小（2026-11-20，master 拍板乙案）──────────
    // 为什么挂在这里而不是构造函数里：捏合是"缩放的入口"这一族，与上面两份监听
    // 同生同灭；而且预览目标（`.reader__doc-scroll`）要到正文建好才存在。
    this.attachPinch();

    this.paintZoomLabel();
    return box;
  }

  /**
   * 挂上双指捏合（`study/render/pinch.ts`）。重复调用无副作用。
   *
   * ── 它和工具栏 `+`/`−`、Ctrl+滚轮、Ctrl+= 的关系 ──────────────────────
   * 四条入口，**一个出口**：松手后都走 `setZoom()`。所以这里不需要（也不许）
   * 自己算 `applyFlowZoom` / `relayout` —— 那会让"捏合放大"和"按钮放大"
   * 出现两套行为，症状是"捏完文字发虚、按一下 + 才清晰"。
   *
   * ── `onLimit` 为什么提示得那么克制 ──────────────────────────────────
   * 捏合到顶时手指还在动，每一帧都会触发 ⇒ 必然弹出一串提示。所以只在
   * 真正"又往前顶了一下"时说话，且复用 `nudgeZoom` 那两句现成文案。
   */
  private attachPinch(): void {
    if (this.pinch) return;
    const surface = this.root;
    if (!surface) return;
    this.pinch = new PinchZoom({
      surface,
      getZoom: () => this.zoom,
      // 预览目标必须是 `.reader__doc-scroll`（`:1059` 建的那一层），**不是**
      // `.reader__doc`：后者在 PDF/文本那几条路上已经被 `applyFlowZoom` 加了
      // CSS `zoom`，再叠一层预览会变成"看起来像按平方放大"。
      getPreviewTarget: () => this.el.querySelector<HTMLElement>('.reader__doc-scroll'),
      // 松手提交：先退出「适合整页」模式（`:774` 那条规矩：手动改倍率即退出），
      // 再交给唯一的缩放出口。顺序不能反 —— `setZoom` 里会读 `fitMode`。
      commit: (z: number) => {
        this.leaveFitMode();
        this.setZoom(z);
      },
      onBegin: () => {
        // 捏合**确认**（不是刚按下）时也退一次：用户两根手指开始张开了，
        // 意图就是"我要自己定倍率"，此后窗口大小变化不该再抢回去。
        this.leaveFitMode();
      },
      onLimit: (dir: 1 | -1) => {
        this.tip(dir > 0 ? t('reader.attachPinch.01') : t('reader.attachPinch.02'));
      },
    });
    this.pinch.attach(surface);
  }

  // ── 批 7（2026-11-14）：常驻的颜色 / 粗细 / 整页 / 全屏 ──────────────────
  //
  // master 拍板：「颜色粗细常驻但保留抽屉」。所以这里只放**最常用的**三个颜色
  // 和三档粗细当快捷键，完整六色仍在笔盒抽屉里挑（`buildInkBox`）。
  //
  // ── 为什么只放三个颜色而不是六个 ────────────────────────────────────────
  // 六色常驻 = 6 × 22px + 间距 ≈ 160px，加上三档粗细与缩放全屏，右段会吃掉
  // 半个工具栏，左段就没什么地方放工具了。三色是"写字时最常换的那三个"
  // （墨黑 / 深蓝 / 红，对应 `PEN_COLORS` 的前三个），要别的再去抽屉里挑。

  /**
   * 常驻的三个颜色块。
   *
   * 换笔（普通笔 ↔ 荧光笔）时**必须整组重画**：两种笔的调色板完全不同
   * （深色系 vs 高亮系），只改选中圈的话，界面上会留着一排荧光色却写着"普通笔"。
   * 所以造好之后要把引用存下来（`this.colorGroup`），由 `paintInkBox` 顺带重画。
   */
  private buildColorGroup(): HTMLElement {
    const group = document.createElement('div');
    group.className = 'reader__rail-group';
    group.dataset.role = 'rail-colors';
    this.paintColorGroup(group);
    return group;
  }

  /** 按当前用哪支笔重画常驻三色（换笔 / 改色后调）。 */
  private paintColorGroup(group: HTMLElement): void {
    group.textContent = '';
    const p = inkPrefs();
    const isMarker = p.tool === 'marker';
    const palette = (isMarker ? MARKER_COLORS : PEN_COLORS).slice(0, 3);
    const current = isMarker ? p.markerColor : p.penColor;
    // ⚠ 当前色可能不在前三个里（笔盒抽屉里有 6 色，用户可能在抽屉里选了第 5 个：
    //   实测「荧光笔 + 粉」时三颗圆点全是灰的 —— 一颗都没选中，看起来像坏了）。
    //   ⇒ 当前色不在前三个时，用当前色顶掉最后一个，保证"永远有一颗是亮的"。
    if (!palette.includes(current)) palette[palette.length - 1] = current;
    for (const c of palette) {
      const sw = document.createElement('button');
      sw.type = 'button';
      sw.className = 'reader__swatch';
      sw.dataset.color = c;
      sw.style.background = c;
      // 提示里带上颜色名，否则用户对着一排圆点只能靠猜（尤其三种都是深色时）。
      const name = colorNameOf(c);
      sw.dataset.tip = t('reader.paintColorGroup.01', { p1: isMarker ? t('reader.paintColorGroup.02') : t('reader.paintColorGroup.03'), name: name });
      sw.setAttribute('aria-label', t('reader.paintColorGroup.04', { p1: isMarker ? t('reader.paintColorGroup.02') : t('reader.paintColorGroup.03'), name: name }));
      sw.setAttribute('aria-pressed', String(c === current));
      sw.addEventListener('click', () => {
        if (isMarker) setInkPrefs({ markerColor: c });
        else setInkPrefs({ penColor: c });
      });
      group.appendChild(sw);
    }
  }

  /**
   * 常驻的三档粗细。
   *
   * 三档宽度用**粗细不同的横条**表达（不是圆点）：这一条上已经有一排圆形的
   * 色块了，再用圆点画粗细，两者在 36px 的按钮里根本分不出来。
   * 横条长度固定 14px、高度 2/4/7px —— 一眼就能看出"从细到粗"。
   */
  private buildSizeGroup(): HTMLElement {
    const group = document.createElement('div');
    group.className = 'reader__rail-group';
    group.dataset.role = 'rail-sizes';
    this.paintSizeGroup(group);
    return group;
  }

  /** 按当前笔重画三档粗细的选中态（换笔 / 改档后调）。 */
  private paintSizeGroup(group: HTMLElement): void {
    group.textContent = '';
    const p = inkPrefs();
    const erasing = this.inkMode === 'eraser';
    const isMarker = p.tool === 'marker';
    const current: InkPrefSize = erasing
      ? p.eraserSize
      : isMarker
        ? p.markerSize
        : p.penSize;
    const order: InkPrefSize[] = ['thin', 'mid', 'thick'];
    for (const s of order) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'reader__size';
      b.dataset.size = s;
      b.dataset.tip = t('reader.paintSizeGroup.01', { p1: erasing ? t('reader.paintSizeGroup.02') : isMarker ? t('reader.paintSizeGroup.03') : t('reader.paintSizeGroup.04'), p2: sizeLabelOf(s) });
      b.setAttribute('aria-label', t('reader.paintSizeGroup.05', { p1: sizeLabelOf(s) }));
      b.setAttribute('aria-pressed', String(s === current));
      const bar = document.createElement('i');
      b.appendChild(bar);
      b.addEventListener('click', () => {
        if (erasing) setInkPrefs({ eraserSize: s });
        else if (isMarker) setInkPrefs({ markerSize: s });
        else setInkPrefs({ penSize: s });
      });
      group.appendChild(b);
    }
  }

  /** 把常驻的颜色 / 粗细两组对齐到当前偏好（换笔、改色、改粗细都走它）。 */
  private paintRailInkGroups(): void {
    if (this.colorGroup) this.paintColorGroup(this.colorGroup);
    if (this.sizeGroup) this.paintSizeGroup(this.sizeGroup);
  }

  /**
   * 「文本框」按钮（批 9 · 2026-11-15）。
   *
   * 点一下 = 在**当前视口中心**那一页放一个空框并直接进编辑（见 `createTextboxHere`）。
   *
   * ── 为什么不做成"切一个文本框工具态" ─────────────────────────────────
   * 笔 / 荧光笔 / 橡皮是**持续动作**（切过去之后每一拖都是一笔），所以需要工具态；
   * 文本框是**一次性动作**（放一个就完事），做成工具态等于让用户"点两次才能开始写"，
   * 而且要额外维护一个"点击页面的意思是放框"的分支 —— 那个分支会跟套索、
   * 圈选菜单抢 pointer 事件。一次性动作更省事，也和"加书签"那颗一致。
   */
  private buildTextboxButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool';
    b.dataset.role = 'textbox-add';
    b.innerHTML = iconSvg('textbox');
    b.dataset.tip = t('reader.buildTextboxButton.01');
    b.setAttribute('aria-label', t('reader.buildTextboxButton.02'));
    b.addEventListener('click', () => void this.createTextboxHere());
    return b;
  }

  /**
   * 在当前视口中心那一页放一个文本框。
   *
   * ── 找"哪一页"的规则 ────────────────────────────────────────────────────
   * 取视口中线那条横线，从上往下找第一个**跨过这条线**的页元素。
   * 找不到（视口中线正好落在页与页之间的缝隙里）就退回第一页。
   *
   * 为什么不直接用"当前滚动位置 / 页高"算：非 PDF 文档没有页元素
   * （整篇一页，页号是 `HTML_DOC_PAGE`），PDF 又有懒加载 —— 页元素在不在
   * DOM 里取决于画没画出来。直接量 DOM 比算数少一层假设。
   */
  private async createTextboxHere(): Promise<void> {
    if (!this.overlay || !this.textboxes || !this.docHost) return;
    const pages = Array.from(this.docHost.querySelectorAll<HTMLElement>('.study-doc__page'));
    let targetPage = HTML_DOC_PAGE;
    let targetEl: HTMLElement = this.docHost;
    if (pages.length > 0) {
      const mid = window.innerHeight * 0.5;
      const hit = pages.find((pe) => {
        const r = pe.getBoundingClientRect();
        return r.top <= mid && r.bottom >= mid;
      });
      const chosen = hit ?? pages[0];
      targetEl = chosen;
      targetPage = pages.indexOf(chosen) + 1;
    }
    try {
      await this.textboxes.createAt(targetPage, targetEl);
    } catch (e) {
      // 放不上去要说清，不能"点了没反应"。
      this.tip(t('reader.createTextboxHere.01', { e: errText(e) }));
      return;
    }
    // 放上去之后框已经进编辑态，提示一下怎么改外观（那条小条只在选中时出现）。
    this.tip(t('reader.createTextboxHere.02'));
  }

  /**
   * 「插入图片」按钮（批 9 · 阶段 3）。
   *
   * 与「文本框」同一组、同样是一次性动作：点一下弹文件框，选完就插在
   * 当前视口中心那一页。图插上去之后可以拖、拖角缩放、拖圆点旋转。
   *
   * ── 为什么不做成工具态 ──────────────────────────────────────────────────
   * 理由与文本框逐字相同（见 `buildTextboxButton`）：一次性动作做成工具态
   * 等于"点两次才能开始"，还要和套索 / 圈选菜单抢 pointer 事件。
   */
  private buildImageButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool';
    b.dataset.role = 'image-add';
    b.innerHTML = iconSvg('image');
    b.dataset.tip = t('reader.buildImageButton.01');
    b.setAttribute('aria-label', t('reader.buildImageButton.02'));
    b.addEventListener('click', () => void this.insertImageHere());
    return b;
  }

  /**
   * 在当前视口中心那一页插一张图。
   *
   * 找"哪一页"的规则与 `createTextboxHere` 完全一样（取视口中线跨过的那一页，
   * 找不到退回第一页 / 整个文档容器）—— 两处刻意保持一致，不然用户会看到
   * "文本框放这页、图片放那页"。
   */
  private async insertImageHere(): Promise<void> {
    if (!this.overlay || !this.images || !this.docHost) return;
    const pages = Array.from(this.docHost.querySelectorAll<HTMLElement>('.study-doc__page'));
    let targetPage = HTML_DOC_PAGE;
    let targetEl: HTMLElement = this.docHost;
    if (pages.length > 0) {
      const mid = window.innerHeight * 0.5;
      const hit = pages.find((pe) => {
        const r = pe.getBoundingClientRect();
        return r.top <= mid && r.bottom >= mid;
      });
      const chosen = hit ?? pages[0];
      targetEl = chosen;
      targetPage = pages.indexOf(chosen) + 1;
    }
    try {
      await this.images.createFromFile(targetPage, targetEl);
    } catch (e) {
      // 插不上去要说清，不能"点了没反应"。
      this.tip(t('reader.insertImageHere.01', { e: errText(e) }));
    }
  }

  /**
   * 「标注钉点」按钮（批 10 · 阶段 4）。
   *
   * 与「文本框」「插入图片」同一组、同样是一次性动作：点一下在**当前视口中心**
   * 那一页放一颗钉点，并立刻把卡片弹出来让用户写内容。
   *
   * ── 为什么不学笔那样做成工具态 ────────────────────────────────────────────
   * 理由与文本框逐字相同（见 `buildTextboxButton` 的长注释）：笔是持续动作，
   * 钉点是一次性动作；做成工具态要额外维护"点击页面=放钉点"这条分支，
   * 而那条分支会和套索、圈选菜单抢 pointer 事件。
   */
  private buildPinButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool';
    b.dataset.role = 'pin-add';
    b.innerHTML = iconSvg('pin');
    b.dataset.tip = t('reader.buildPinButton.01');
    b.setAttribute('aria-label', t('reader.buildPinButton.02'));
    b.addEventListener('click', () => void this.addPinHere());
    return b;
  }

  /**
   * 在当前视口中心那一页放一颗钉点。
   *
   * 找"哪一页"的规则与 `createTextboxHere` / `insertImageHere` 完全一样
   * （取视口中线跨过的那一页，找不到退回第一页 / 整个文档容器）——
   * 三处刻意保持一致，不然用户会看到"文本框放这页、钉点放那页"。
   */
  private async addPinHere(): Promise<void> {
    if (!this.overlay || !this.pins || !this.docHost) return;
    const pages = Array.from(this.docHost.querySelectorAll<HTMLElement>('.study-doc__page'));
    let targetPage = HTML_DOC_PAGE;
    let targetEl: HTMLElement = this.docHost;
    if (pages.length > 0) {
      const mid = window.innerHeight * 0.5;
      const hit = pages.find((pe) => {
        const r = pe.getBoundingClientRect();
        return r.top <= mid && r.bottom >= mid;
      });
      const chosen = hit ?? pages[0];
      targetEl = chosen;
      targetPage = pages.indexOf(chosen) + 1;
    }
    try {
      await this.pins.createAt(targetPage, targetEl);
    } catch (e) {
      // 放不上去要说清，不能"点了没反应"。
      this.tip(t('reader.addPinHere.01', { e: errText(e) }));
    }
  }

  /**
   * 「适合整页」（批 7 丙）。
   *
   * 为什么从缩放胶囊里搬出来：胶囊表达的是"加减一档"，而这一颗是"一步到位"，
   * 语义不同；而且它和全屏一样属于"怎么看这一页"，放在右段末尾更顺。
   */
  private buildFitButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool';
    b.dataset.role = 'zoom-fit-page';
    b.innerHTML = iconSvg('fit');
    b.dataset.tip = t('reader.buildFitButton.01');
    b.setAttribute('aria-label', t('reader.buildFitButton.02'));
    b.addEventListener('click', () => this.zoomToFitPage());
    return b;
  }

  /**
   * 「全屏 / 沉浸」按钮（批 7 甲，master 拍板「真全屏」）。
   *
   * 三件事：真的把窗口设成全屏、让 CSS 收起侧栏顶栏、顶部浮一条"怎么退出"的提示。
   * 全部交给 `immersive.ts` —— 它管窗口那半，这里只管按钮长什么样。
   *
   * ── 为什么图标要换 ─────────────────────────────────────────────────────
   * 同一颗按钮管进和出，不换图案的话用户没法判断"再点一下是进去还是出来"。
   * 进去后变成 `shrink`（四个箭头朝内 = 缩小回普通窗口），与常见的全屏图标一致。
   */
  private buildImmersiveButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool';
    b.dataset.role = 'immersive-toggle';
    this.immersiveBtn = b;
    this.paintImmersiveButton();
    b.addEventListener('click', () => {
      void toggleImmersive().catch((e) => {
        // 失败要说人话：最常见的原因是窗口权限没开（见 capabilities/default.json），
        // 而"点了没反应"是最难自己排查的一种表现。
        log(`[ui:reader] 切换全屏失败：${String(e)}`);
        this.tip(t('reader.buildImmersiveButton.01'));
      });
    });
    // 全局状态回调：用户从系统那边退出全屏时（Alt+Tab、任务栏还原），
    // 按钮的图案也必须跟着变回来，否则会显示"已经是全屏"而其实早退出了。
    onImmersiveChange((on) => {
      if (!this.immersiveBtn) return;
      this.immersiveBtn.setAttribute('aria-pressed', String(on));
      setIcon(this.immersiveBtn, on ? 'shrink' : 'expand');
      this.immersiveBtn.dataset.tip = on ? t('reader.buildImmersiveButton.02') : t('reader.buildImmersiveButton.03');
      this.immersiveBtn.setAttribute('aria-label', on ? t('reader.buildImmersiveButton.04') : t('reader.buildImmersiveButton.05'));
    });
    return b;
  }

  /** 把全屏按钮的图案/提示对齐到当前状态（建按钮时、进出沉浸时调）。 */
  private paintImmersiveButton(): void {
    const b = this.immersiveBtn;
    if (!b) return;
    const on = isImmersive();
    b.innerHTML = iconSvg(on ? 'shrink' : 'expand');
    b.dataset.tip = on ? t('reader.paintImmersiveButton.01') : t('reader.paintImmersiveButton.02');
    b.setAttribute('aria-label', on ? t('reader.paintImmersiveButton.03') : t('reader.paintImmersiveButton.04'));
    b.setAttribute('aria-pressed', String(on));
  }

  /**
   * 算一次「左段还能不能继续滑」，据此决定要不要画边缘淡出与那道阴影（批 7）。
   *
   * ── 为什么必须算，而不是干脆一直画着淡出 ──────────────────────────────────
   * 一直画着的话，在宽窗口里左段根本没溢出，右边缘却糊着一片渐变 —— 看起来像
   * "按钮被截断了"，是很典型的"界面在说谎"。所以只在真的溢出时才画。
   *
   * ── 那两个阈值（2px）是干什么的 ──────────────────────────────────────────
   * 浏览器算 `scrollWidth - clientWidth` 会有亚像素误差（0.5、1 之类），
   * 而在没溢出时也不一定正好是 0。取 2px 当容差，避免"明明到头了却还在闪"。
   */
  private syncRailOverflow(): void {
    const row = this.railRow;
    const sc = this.railScroll;
    if (!row || !sc) return;
    const max = sc.scrollWidth - sc.clientWidth;
    const hasMore = max > 2;
    const atEnd = !hasMore || sc.scrollLeft >= max - 2;
    sc.classList.toggle('has-more', hasMore);
    // `is-moved`：已经滑离起点 ⇒ 左侧也要淡出（左边还有东西被藏住了）。
    sc.classList.toggle('is-moved', hasMore && sc.scrollLeft > 2);
    row.classList.toggle('is-scrollable', hasMore);
    row.classList.toggle('is-end', atEnd);
  }

  /**
   * 挂"横向滚动时把工具栏拉回原位"的监听（批 6 第三次修正）。
   *
   * 为什么挂在 `this.root`（`#app-content`）而不是这一层：放大后真正横滚的是它
   * （见 `styles.css` 里 `.reader__doc-scroll` 那段长注释与 `railShiftHandler` 的注释）。
   *
   * 为什么用 `transform` 而不是改 `left`：`transform` 只重绘不重排，滚动事件一秒
   * 几十次时差别明显；而且它不参与布局，不会把工具栏的宽度算进滚动区
   * （改 `left`/`margin` 会让横向滚动宽度越滚越大，形成滚动条抖动）。
   *
   * 为什么**同步**写而不等 `requestAnimationFrame`：实测 rAF 版本在 headless 里
   * 一次都没生效（`left` 仍是 -364/-534），同步写在 0/400/末端三个位置都稳在 36。
   * 代价是每次 scroll 事件写一次样式 —— 与"工具栏跟着跑掉"相比这个代价可以接受。
   */
  private watchToolrailShift(): void {
    if (this.railShiftHandler) return;
    const rail = this.toolrail;
    if (!rail) return;
    const shift = () => {
      rail.style.transform = `translateX(${this.root.scrollLeft}px)`;
    };
    this.railShiftHandler = shift;
    this.root.addEventListener('scroll', shift, { passive: true });
    shift();
  }

  /**
   * 盯住"可用宽"的变化并在之后重排（批 8 · 2026-11-14 新增）。
   *
   * ── 为什么必须有这个（这是「全屏下缩放异常」的第三个根因）──────────────
   * 批 7 加全屏时只做了"把窗口设成全屏 + 收起侧栏顶栏"，**没有**做重排。
   * 实测：普通窗口 `host.clientWidth = 873`、`root.clientHeight = 696`；
   * 一进全屏变成 `1521` / `864`，但倍率数字、页盒宽、屏幕上的页宽**三样都没变**
   * ⇒ 用户看到的是一张没变大的纸坐在大屏幕中间，右边还空着一大块。
   *
   * ── 为什么两个监听都要装 ────────────────────────────────────────────────
   * 进全屏同时改两件事：
   *   ① 窗口尺寸变 ⇒ `window.resize` 能听到；
   *   ② 侧栏 / 顶栏被 `[data-immersive]` 的 CSS 收起 ⇒ 可用宽又多了 240+px，
   *      但这一步**不触发** `window.resize`。
   * 只装 ① 的话，全屏那一下内容仍旧不重排（`resize` 在 CSS 生效前后都可能先到）。
   * 所以 ① + ②（`ResizeObserver` 盯 `#app-content` 本体）互相兜住。
   *
   * ── 为什么防抖 120ms ────────────────────────────────────────────────────
   * 拖窗口边缘时 `resize` 会连发几十次，每次都 `relayout` 全部页盒太重
   * （699 页的 PDF 实测会卡）。120ms 是"手停下来就立刻跟上"的量级。
   */
  private watchHostSize(): void {
    if (this.hostObserver) return;
    const bump = () => this.scheduleRelayout();
    window.addEventListener('resize', bump);
    this.hostResizeHandler = bump;
    // `#app-content` 就是 `this.root`：它宽高变化 = 可用区域变化。
    this.hostObserver = new ResizeObserver(() => this.scheduleRelayout());
    this.hostObserver.observe(this.root);
  }

  private scheduleRelayout(): void {
    if (this.relayoutTimer !== null) window.clearTimeout(this.relayoutTimer);
    this.relayoutTimer = window.setTimeout(() => {
      this.relayoutTimer = null;
      this.relayoutForHost();
    }, 120);
  }

  /**
   * 按**当前**可用宽重排：更新页盒宽，再（若在整页模式）重算倍率。
   *
   * 顺序不能颠倒：
   *   先 `relayout` 让页盒按新可用宽重画 → 页盒有了新尺寸 → 整页算式才量得准。
   *   反过来先算倍率的话，量到的是"旧可用宽下的页盒"，算出来的数还是旧的。
   *
   * 倍率没变时**什么都不做**：`relayout` 会删掉所有已画的 canvas，
   * 每拖一下窗口都重画一遍 699 页是不能接受的（实测会卡死 3 秒以上）。
   */
  private relayoutForHost(): void {
    const host = this.docHost;
    if (!host) return;
    const road = zoomRoadOf(this.docFormat);

    // ── ① 整页模式：可用宽一变，倍率要跟着变 ─────────────────────────────
    if (this.fitMode && road === 'pages') {
      const pageEl = host.querySelector<HTMLElement>('.study-doc__page');
      if (pageEl) {
        const before = this.zoom;
        // `applyFitPage` 内部会自己调 `applyZoom`（含 `relayout`），
        // 所以这里算完就返回，不要再走下面那段。
        if (this.applyFitPage(pageEl)) {
          if (Math.abs(this.zoom - before) > 0.001) {
            log(`[ui:reader] 窗口变化，整页模式重算 ${zoomPercent(before)} → ${zoomPercent(this.zoom)}`);
          }
          return;
        }
      }
    }

    // ── ② 非整页模式：页盒宽仍要按新可用宽重画 ───────────────────────────
    // 为什么这件事不能省：PDF 页盒宽度 = `ptW × fitScale(ptW, 可用宽, 倍率)`，
    // 可用宽从 873 变 1521 后如果不重排，页盒还停在旧宽上 —— 缩到 50% 也还是
    // 旧宽度，看起来"放大缩小没反应"。
    if (road === 'pages' && this.lazy) {
      // ⚠ 这里与 `applyZoom` 用**同一个**测量函数，别各写一份（否则又是一处口径分叉）。
      const avail = this.measureAvailWidth();
      // 只有在**可用宽真的变了**时才重排。
      //
      // 为什么阈值是 24px 而不是 1px（这里踩过一次坑）：`#app-content` 是
      // `overflow-y:auto`，横向滚动条出现/消失会让它的 `clientWidth` 跳 17px 左右。
      // 若按 1px 判，就会出现"重排 → 页变宽 → 滚动条消失 → clientWidth 变大
      // → 再重排"的来回振荡，而且每一轮都要把已画的 canvas 全部删掉重画。
      // 24px 是"明显比一条滚动条宽、又比拉一下窗口窄"的量级，
      // 拉窗口时手一停就被防抖收成一次，正好落在阈值之上。
      if (Math.abs(avail - this.lastRelayoutAvail) > 24) {
        this.lastRelayoutAvail = avail;
        const widthOf = this.pdfWidthOf;
        const want = this.zoom;
        this.lazy.relayout(avail, widthOf ? (p) => widthOf(p, avail) : () => avail * want);
        log(`[ui:reader] 窗口变化，按新可用宽 ${Math.round(avail)} 重排页盒`);
      }
    }
  }

  /** 只刷工具栏上的百分比文字，不触发重排。 */
  private paintZoomLabel(): void {
    if (!this.zoomLabel) return;
    this.zoomLabel.textContent = zoomPercent(this.zoom);
  }

  /** 点 `−` / `+` 或滚一下滚轮：走一档（10%）。 */
  private nudgeZoom(dir: 1 | -1): void {
    const next = stepZoom(this.zoom, dir);
    if (next === this.zoom) {
      // 到顶/到底了要说话，否则用户以为按钮坏了。
      this.tip(dir > 0 ? t('reader.nudgeZoom.01') : t('reader.nudgeZoom.02'));
      return;
    }
    // 手动改倍率 ⇒ 退出「适合整页」模式（批 8）。手是明确的，不该被自动重算覆盖。
    this.leaveFitMode();
    this.setZoom(next);
  }

  /** 点百分比：回到「适合宽度」（100%）。 */
  private resetZoom(): void {
    // 点百分比也是手动表达"我要 100%"⇒ 同样退出整页模式。
    this.leaveFitMode();
    if (this.zoom === 1) {
      this.tip(t('reader.resetZoom.01'));
      return;
    }
    this.setZoom(1);
  }

  /**
   * 退出「适合整页」模式（批 8）。
   *
   * 抽成方法而不是在三处各写一句 `this.fitMode = false`：
   * 以后若这个模式要带 UI（比如按钮的 `aria-pressed`），
   * 漏改一处就会变成"按钮亮着但其实早就不是整页了"。
   */
  private leaveFitMode(): void {
    this.fitMode = false;
  }

  /**
   * 「适合整页」：算出"一眼看完整页"需要的倍率并套上去（批 7 丙）。
   *
   * 为什么要算而不是写死一个数：整页的倍率 = 阅读栏可用宽 ÷ 页宽，而页宽随窗口
   * 变、阅读栏宽也随窗口变 ⇒ 同一个文档在不同窗口下"整页"的倍率不同。
   *
   * 怎么拿到页的真实宽高：
   *   · PDF（pages 路）—— 页盒是 `.study-doc__page`，它有内联的 `width/height`（像素），
   *     还带一个 data 属性里的比例；用「页宽 × 页高」两个值同时约束，取**更小的**
   *     那个倍率，才是"整页都放得下"。
   *   · 其余格式没有"页"的概念（文字是连续流），退化成"适合宽度"= 100%，
   *     并如实说一句，而不是假装算出一个数。
   */
  private zoomToFitPage(): void {
    const host = this.docHost;
    if (!host) return;
    if (zoomRoadOf(this.docFormat) !== 'pages') {
      this.setZoom(1);
      this.tip(t('reader.zoomToFitPage.01'));
      return;
    }
    const pageEl = host.querySelector<HTMLElement>('.study-doc__page');
    if (!pageEl) {
      this.tip(t('reader.zoomToFitPage.02'));
      return;
    }
    this.applyFitPage(pageEl);
    // 进入「整页模式」：之后窗口一变、进出全屏时会自动重算。
    // 手动调倍率（`nudgeZoom` / `resetZoom`）会把它关掉 —— 见那两处的注释。
    this.fitMode = true;
  }

  /**
   * 「适合整页」的**算式本体**，与触发它的按钮分开。
   *
   * 分开的原因：`fitMode` 为真时，窗口尺寸一变就要重跑同一条算式，
   * 但那时**不该**再弹"重算完成"的提示、也不该把 `fitMode` 再设一遍。
   *
   * ── 用量尺寸的教训（批 8 · 2026-11-14 修）─────────────────────────────
   * 原来这里写的是 `pageEl.offsetWidth / cur`，它是**错的**，而且是"每点一次
   * 就小一档、最后卡在 50% 下限"的直接原因：
   *
   *   · 阅读页给外层 `.reader__doc` 加了 CSS `zoom`（`applyFlowZoom`）；
   *   · **CSS `zoom` 不影响 `offsetWidth`** —— 它永远返回未缩放的布局宽
   *     （实测：100% / 90% / 110% / 120% 四档，`offsetWidth` 恒为 888，
   *      而 `getBoundingClientRect().width` 依次是 888 / 799 / 977 / 1066）；
   *   · 于是 `offsetWidth / cur` 把"1 倍宽"又放大了 1/cur 倍 ⇒ 算出的
   *     "1 倍时该多大"偏大 ⇒ 需要的倍率偏小 ⇒ 再点一次更小。
   *
   * 改成 `getBoundingClientRect()` 后，量到的是**屏幕上真实的宽高**，
   * 再除以当前倍率就正好还原成 1 倍。实测对账：
   *   · 全屏（可用宽 1521、可用高 864）：正确结果 **65%**（修前是 70%→50%）；
   *   · 普通窗口（可用宽 873、可用高 696）：正确结果 **53%**（修前直接 50%）。
   */
  /**
   * 量「这一栏现在还能放多宽」（屏幕像素）。
   *
   * 为什么不直接用 `this.docHost.clientWidth`：PDF 的 eager 路会给
   * `.reader__doc` 加 CSS `zoom`，而 **`clientWidth` 不受 `zoom` 影响**
   * （和 `offsetWidth` 一样报未缩放的布局宽）。全屏后可用宽从 873 变 1521，
   * `clientWidth` 却还报 873 ⇒ 页盒永远按旧宽铺，看起来"放大缩小没反应"。
   *
   * 为什么量 `.reader__doc-scroll` 而不是 `#app-content`：
   *   · `#app-content` 带 24/28px 内边距，且它的宽 = 侧栏之外的整块，
   *     不是"正文这一栏"；
   *   · `.reader__doc-scroll` 是正文的直接容器、从来没被加过 `zoom`，
   *     它的实际屏幕宽就是正文能用的宽（减掉左右各 12px 内边距）。
   * 退回顺序：`.reader__doc-scroll` → `.reader__main` → `#app-content` → 720。
   * 每一步都要减掉自己的左右内边距，口径才对得上。
   */
  private measureAvailWidth(): number {
    const pick =
      this.el.querySelector<HTMLElement>('.reader__doc-scroll') ??
      this.el.querySelector<HTMLElement>('.reader__main') ??
      this.root;
    if (!pick) return 720;
    const cs = getComputedStyle(pick);
    const padX = (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.paddingRight) || 0);
    const w = pick.getBoundingClientRect().width - padX - Reader.scrollbarWidth();
    return w > 0 ? w : 720;
  }

  /**
   * 竖向滚动条的宽度（量一次，全程复用）。
   *
   * ⚠ 为什么**必须**减掉它（阶段 1A 真机踩到的坑）：
   *   成品页是在"文档还是空的"那一刻量可用宽、算页宽的 —— 那时滚动条还没出现，
   *   `clientWidth` 是满的；等页盒摆上去、文档比窗口高，竖向滚动条一出现，
   *   可用宽立刻少 15~17px ⇒ **页盒比可用宽还宽** ⇒ 出现横向滚动条，
   *   而且那条横条会一直留着（页宽是按满宽写的，不会自己缩）。
   *   用户看到的是「正文右边被切掉一点，底下一根横条」。
   *   减掉这一条之后，页宽从第一次就是对的，横条永不出现。
   */
  private static scrollbarWidth(): number {
    if (Reader.sbWidth >= 0) return Reader.sbWidth;
    const probe = document.createElement('div');
    probe.style.cssText =
      'position:absolute;top:-9999px;left:-9999px;width:100px;height:100px;overflow:scroll;';
    document.body.appendChild(probe);
    const w = probe.offsetWidth - probe.clientWidth;
    probe.remove();
    // 量不到（理论上不该发生）就按 Windows 经典滚动条的常见宽度兜底，
    // 宁可按 15px 保守一点，也不要让页盒超出可用宽。
    Reader.sbWidth = w > 0 ? w : 15;
    return Reader.sbWidth;
  }

  private static sbWidth = -1;

  private applyFitPage(pageEl: HTMLElement): boolean {
    // 页盒现在是按**当前倍率**画的，所以两个方向都要还原成"1 倍时多大"再算。
    const cur = this.zoom > 0 ? this.zoom : 1;
    // ⚠ 必须是 `getBoundingClientRect()`，不能是 `offsetWidth/offsetHeight`
    //   —— 理由见上面那段注释（这是本 bug 的总开关）。
    const rect = pageEl.getBoundingClientRect();
    const pw = rect.width / cur;
    const ph = rect.height / cur;
    // ── 可用区域也必须在**屏幕坐标**里量（批 8 第二个修正）─────────────────
    // 原来写的是 `host.clientWidth` / `this.root.clientHeight`，有两个坑：
    //   ① `host`（`.reader__doc`）在 eager 路的 PDF 上被 `applyFlowZoom` 加了
    //      CSS `zoom`，它的 `clientWidth` 是**未缩放**的布局宽 —— 继续沿用会
    //      把"还有多少地方"算大，算出来的倍率偏小；
    //   ② `clientWidth` 含内边距（`#app-content` 有 24/28px），而页盒不含，
    //      两头口径不一致。
    // 宽度交给 `measureAvailWidth()`（量真正的那一栏），高度量 `#app-content`
    // 的实际屏幕高再减内边距 —— 两者都是用户真实看到的那么大。
    const cs = getComputedStyle(this.root);
    const padY = (parseFloat(cs.paddingTop) || 0) + (parseFloat(cs.paddingBottom) || 0);
    const rootRect = this.root.getBoundingClientRect();
    const availW = this.measureAvailWidth();
    const availH = Math.max(0, rootRect.height - padY) || 720;
    if (!(pw > 0) || !(ph > 0)) {
      this.tip(t('reader.applyFitPage.01'));
      this.setZoom(1);
      return false;
    }
    // 竖版文档通常宽度先到顶；横版 / 宽屏窗口可能高度先到顶，两个都要算。
    // 高度留一点余量（页与页之间有间距，贴太满反而看不到页脚）。
    const byW = availW / pw;
    const byH = (availH * 0.92) / ph;
    const raw = Math.min(byW, byH);
    // ── 为什么是「向下取整」而不是 `clampZoom(raw)`（批 8 · 第二轮修）────
    // `clampZoom` 是**四舍五入**到 10% 的格子。用在「适合整页」上会出事：
    // 实测全屏（可用宽 1521、可用高 864、页 888×1216）算出 `raw = 0.653`，
    // 四舍五入成 **70%** ⇒ 页高 851 > 可用高 795，**整页反而放不下**，
    // 用户点「适合整页」看到的还是缺一块 —— 这正是 master 说的"缩放异常"。
    // 取整方向在这里是有语义的：宁可小一格，也要保证整页真的看得见。
    // 下限仍走 `ZOOM_MIN`（0.5），到不了就照实说。
    const floored = Math.floor(raw * 10) / 10;
    const want = raw <= ZOOM_MIN ? ZOOM_MIN : clampZoom(floored);
    this.applyZoom(want);
    // 只在**真的被上下限截住**时才说话。`clampZoom` 还会把倍率归整到 0.1，
    // 拿归整后的值和原始值比会次次差一点点 ⇒ 每点一下都弹提示，比不提示更烦。
    if (raw < ZOOM_MIN - 1e-9 || raw > ZOOM_MAX + 1e-9) {
      this.tip(
        t('reader.applyFitPage.02', { p1: zoomPercent(raw), p2: zoomPercent(want) }) +
          t('reader.applyFitPage.03', { p1: zoomPercent(ZOOM_MIN), p2: zoomPercent(ZOOM_MAX) }),
      );
    }
    return true;
  }

  // ── 「实际大小」那颗按钮已并入"点百分比"（批 7）──────────────────────────
  // 原来的 `zoomToActual()` 与 `resetZoom()` 做的是**同一件事**（都 `setZoom(1)`），
  // 区别只是提示语不同。批 7 把工具栏改成图标带之后，「100%」那颗按钮的文字没了，
  // 留一颗只能靠悬停才认得出的按钮不如并进"点百分比"（`resetZoom`）——
  // 那里的提示语已经说清"现在就是适合宽度 100%"，两种说法本来就该是一句。
  // ⇒ 方法本身删掉，只保留上面 `resetZoom` 那一条路。

  /**
   * 施加一个新倍率（**唯一的出口**：按钮、滚轮、恢复上次倍率都走这里）。
   *
   * 为什么收成一个出口：四条放大路的施加方式完全不同（PDF 要重画、网页要写
   * 画框内部、其余写 `zoom`），散在各处写必然分叉。而分叉的症状很隐蔽 ——
   * 画面放大了但文字层没放大，圈选就圈到隔壁的字。
   */
  private setZoom(raw: number): void {
    const want = clampZoom(raw);
    const cap = this.rasterCap();
    if (cap !== null && want > cap) {
      // 到清晰度上限了。这里**必须先分清两种情形**（2026-11-14 第六轮修）：
      //   · 还能再清楚一点（`cap > 当前倍率`）⇒ 先放到上限，再说实话；
      //   · 当前倍率**已经超过**上限（`cap <= 当前倍率`）⇒ **一格都不许动**。
      // 第二种情形原来会 `applyZoom(cap)`，而 `cap` 比当前小 ⇒ 用户点「+」时
      // 画面**反而缩小**（例如一张 400px 宽的图放进 1000px 的阅读栏，
      // `cap = 0.4`：100% 按下加号直接掉到 40%）。这正是 master 报的
      // 「明明是放大、数值也变大，画面反而缩小了」的第二种来源。
      if (cap > this.zoom + 0.001) {
        this.applyZoom(cap);
        this.tip(t('reader.setZoom.01', { p1: zoomPercent(cap) }));
      } else {
        this.tip(t('reader.setZoom.02', { p1: zoomPercent(this.zoom) }));
      }
      return;
    }
    this.applyZoom(want);
  }

  /** 图片/扫描件的清晰度上限（非 raster 路一律 `null` = 不设限）。 */
  private rasterCap(): number | null {
    if (zoomRoadOf(this.docFormat) !== 'raster') return null;
    const host = this.docHost;
    if (!host) return null;
    return maxZoomForRaster(host, this.zoom);
  }

  /** 真正把倍率落到 DOM 上（按格式分四路）。 */
  private applyZoom(want: number): void {
    const host0 = this.docHost;
    // ① 缩放前：记住「屏幕正中间是哪块内容、它在哪」（批 7，master 要求以中心为原点）。
    // 一进一出夹住下面的 DOM 改动，四条路就自动都以中心对齐了 —— 不用给每条路各写
    // 一份「缩放后该滚到哪」的公式（本项目已因同一个量算两遍栽过一次）。
    const anchor = captureZoomAnchor(host0, this.root);

    this.zoom = want;
    const host = this.docHost;
    if (!host) return;
    const road = zoomRoadOf(this.docFormat);

    if (road === 'pages') {
      // PDF：改页盒尺寸 + 重新光栅化。**不能**给容器加 `zoom`（位图会发虚）。
      //
      // 口径（与 `openLazyPdf` 完全一致，多一个倍率）：
      //   页盒宽 = `ptW × fitScale(ptW, avail, 倍率)`
      // `avail` 仍然是容器宽 —— 页比容器宽是**预期**的（放大本来就该横滚）。
      //
      // ⚠ `avail` 也必须是**屏幕上的真实宽**（批 8 修）：`host` 是 `.reader__doc`，
      //   在 eager 路上它被 `applyFlowZoom` 加了 CSS `zoom`，`clientWidth` 报的是
      //   未缩放的布局宽。用错会让"可用宽"永远是打开那一刻的数，
      //   全屏后放大还是按旧宽铺页盒 —— 也正是"全屏下缩放异常"的一部分。
      //   量 `.reader__doc-scroll`（它从来没被加过 `zoom`，且不含 `#app-content`
      //   的内边距）才是这一栏真正还能放多宽。
      const avail = this.measureAvailWidth();
      const widthOf = this.pdfWidthOf;
      if (this.lazy) {
        // 两种分支都要把倍率算进**页盒宽度**：
        //   ① 量得到 pt 尺寸 → `geomW` 里已经乘过倍率（与首屏渲染同一个 `fitScale`）；
        //   ② 扫描件 / 只有一份比例 → 没有 `geomW`，就按「可用宽 × 倍率」铺页盒。
        // 只给 `widthOf` 不额外加 CSS `zoom`，否则等于乘两遍。
        this.lazy.relayout(avail, widthOf ? (p) => widthOf(p, avail) : () => avail * want);
      } else {
        // 老路径（打开时全画完）：页盒与画面都是打开那一刻定的，只能整体缩放。
        // 这条路只在很小的 PDF 上门时出现，代价可接受；重开一次就是懒路径。
        applyFlowZoom(host, want);
      }
    } else if (road === 'framed') {
      // 网页 / 电子书：倍率写进画框**内部**，并让画框按新内容重新定高。
      const frame = host.querySelector<HTMLIFrameElement>('.study-doc__html-frame');
      if (applyFramedZoom(frame, want)) refitFramedHeight(frame);
      else applyFlowZoom(host, want);
    } else {
      // Word / Markdown / 纯文本 / 源码 / 表格 / 幻灯片 / 图片：直接 `zoom`。
      applyFlowZoom(host, want);
    }

    this.paintZoomLabel();
    // ② 缩放后：把刚才那块内容推回屏幕上的原位置。
    // 为什么要补三次、而不是补一次：
    //   · 同步那一次：文字类 / 图片类是同步改 DOM，量到的就是最终位置，它最准；
    //   · 下一帧（rAF）：PDF 的页盒重排后要重画、网页画框的 `refitFramedHeight`
    //     内部就有一次 rAF，高度会再变一次；
    //   · 160 ms：网页画框还有一次 120 ms 的兜底定高（内容重排完才知道真实高度），
    //     那一次改完位置又变 —— 只补前两次的话，网页/电子书会残留一点偏移。
    // 三个都是幂等的（差值 < 半像素就不动），所以多补几次没有副作用。
    const mirror = anchor;
    const scroller = this.root;
    // ── 批 11：打开文档的恢复窗口期里**不许**做"把中心按住不动"这件事 ────────
    // 真机血证（2026-11-15 19:09 探针，`__posNotes`）：
    //   ① `restoreZoom()` 先把倍率落到 90%；
    //   ② `restoreReadPosition()` 紧接着把 `scrollTop` 推到第 21 页（22507）——
    //      探针里那条 `page:21 / offset:0.2997` 就是它成功之后被 `capturePos`
    //      拍下来的，说明**恢复其实是成功的**；
    //   ③ 但 `applyZoom` 排的那次 **160 ms** `restoreZoomAnchor` 此时才响，
    //      它拿的是"缩放前屏幕中心"的锚点，而那一刻中心还在文档顶部 ⇒
    //      把 `scrollTop` 又拽回 0；
    //   ④ 这一拽触发 scroll → 80 ms 后 `flush()` 拍出 `page:1 / offset:0` 写盘。
    // 现象因此是"倍率记住了、位置回到首页"，而两段代码各自看都没错。
    // 窗口期里本来就要跳到存档位置，不存在"保持屏幕中心不动"这回事，
    // 所以直接跳过；恢复结束（`finally` 放开 `posRestoring`）后一切照旧。
    if (!this.posRestoring) {
      restoreZoomAnchor(mirror, scroller);
      window.requestAnimationFrame(() => {
        restoreZoomAnchor(mirror, scroller);
        window.setTimeout(() => restoreZoomAnchor(mirror, scroller), 160);
      });
    }
    // ── 批 9（2026-11-15）：浮层跟着缩放走 ──────────────────────────────────
    // 必须显式喊一声：缩放改的是 DOM 尺寸，**不产生 scroll / resize 事件**，
    // 那些监听一条都不会响 ⇒ 不喊的话框会停在缩放前的位置，滚一下才回来。
    // 补三次的理由与上面 `restoreZoomAnchor` 完全一样（文字类同步到位、
    // PDF 要等重画、网页画框 120ms 后还会再定一次高）。
    this.overlay?.syncNow();
    window.requestAnimationFrame(() => this.overlay?.syncNow());
    window.setTimeout(() => this.overlay?.syncNow(), 160);
    // 落盘走防抖：连续滚轮不该每次都写盘（一次滚轮能连发十几条事件）。
    if (this.zoomTimer !== null) window.clearTimeout(this.zoomTimer);
    this.zoomTimer = window.setTimeout(() => {
      this.zoomTimer = null;
      const path = this.docPath;
      if (!path) return;
      // 复用位置记忆的合并写：`zoom` 与页码/偏移/锚点是**互不覆盖**的字段，
      // 各写各的（`noteReadPos` 里逐字段 `??` 兜底）。
      if (this.sourcePreview) return;
      noteReadPos(path, 0, this.farthestPage, { zoom: this.zoom });
      void flushShelfPos();
    }, 150);
  }

  /**
   * 恢复上次的倍率（打开文档时调一次，在首屏画完**之后**）。
   *
   * 为什么必须在首屏之后：PDF 的页盒尺寸是渲染时按倍率算出来的，先设倍率
   * 再画页等于白算一次；而网页画框的 `srcdoc` 还没 load 完时
   * `contentDocument` 可能拿不到，写进去也会被覆盖。
   */
  private async restoreZoom(): Promise<void> {
    const path = this.docPath;
    if (!path) return;
    const pos = await readPosFull(path);
    const want = normalizeStoredZoom(pos?.zoom ?? 0);
    if (want === 1) {
      this.paintZoomLabel();
      return;
    }
    this.applyZoom(want);
  }

  /** 拆掉缩放监听（`unmount` 必须调，否则回调打到已拆的 DOM 上）。 */
  private detachZoom(): void {
    if (this.zoomTimer !== null) {
      window.clearTimeout(this.zoomTimer);
      this.zoomTimer = null;
    }
    // 批 8：把「盯可用宽」的两条监听一起摘掉。
    // 不摘的后果：离开阅读页后 `ResizeObserver` 还在盯着 `#app-content`，
    // 每次侧栏折叠都会跑一遍 `relayoutForHost` —— 那时 `docHost` 已指向
    // 被卸载的节点，轻则白跑，重则对着已 dispose 的 `lazy` 调 `relayout` 抛错。
    if (this.hostResizeHandler) {
      window.removeEventListener('resize', this.hostResizeHandler);
      this.hostResizeHandler = null;
    }
    this.hostObserver?.disconnect();
    this.hostObserver = null;
    if (this.relayoutTimer !== null) {
      window.clearTimeout(this.relayoutTimer);
      this.relayoutTimer = null;
    }
    if (this.zoomWheelHandler) {
      window.removeEventListener('wheel', this.zoomWheelHandler, { capture: true } as EventListenerOptions);
      this.zoomWheelHandler = null;
    }
    if (this.zoomKeyHandler) {
      document.removeEventListener('keydown', this.zoomKeyHandler);
      this.zoomKeyHandler = null;
    }
    // 双指捏合也要摘：不摘的话离开阅读页后，手指按在新页面上仍会进入旧的手势
    // 状态机，轻则没反应，重则对着已拆的 `.reader__doc-scroll` 写 `zoom`。
    this.pinch?.dispose();
    this.pinch = null;
    // dispose 已经把 targets 全清空了，这里只是把这个引用一起放掉，
    // 让上一次的画框 document 立刻可回收（否则要等 Reader 实例本身被GC）。
    this.pinchDoc = null;
  }

  /**
   * 给网页 / 电子书的画框**内部**再挂一份 Ctrl+滚轮。
   *
   * ── 为什么必须单独挂（2026-11-14 批 6-①）────────────────────────────
   * `iframe` 里有独立的事件流，内部滚轮**不会**冒泡到父文档。窗口级那份监听
   * 收不到它，用户在网页 / 电子书上按 Ctrl+滚轮就"毫无反应"——正是 master 报的现象。
   * 这里在 `frame.contentWindow` 上挂同一套逻辑。
   *
   * ⚠ 画框是每次渲染新建的，所以必须在 `openLazyPdf` / `renderEager` 之后调，
   *   不能放在构造函数里。读不到 `contentWindow` 就静默返回（跨域/CSP/还没 load）——
   *   挂不上最多是这一份文档滚轮不灵，不该让整篇打不开。
   */
  private attachFrameWheel(): void {
    const host = this.docHost;
    if (!host) return;
    const frame = host.querySelector<HTMLIFrameElement>('.study-doc__html-frame');
    if (!frame) return;
    let win: Window | null = null;
    try {
      win = frame.contentWindow;
    } catch {
      return;
    }
    if (!win) return;
    const handler = (e: WheelEvent): void => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      this.nudgeZoom(e.deltaY < 0 ? 1 : -1);
    };
    try {
      win.addEventListener('wheel', handler, { passive: false });
    } catch {
      /* 跨域窗口挂不上，就这一份文档不支持 Ctrl+滚轮 —— 工具栏按钮仍然可用 */
    }
    // ── 画框内部也挂一份双指捏合（2026-11-20）────────────────────────────
    // 理由与上面那段逐字相同：`iframe` 里有独立的事件流。网页 / 电子书的正文
    // 全在画框里，指头按在正文上时，父文档那份监听收不到任何 pointer 事件。
    // 挂 `contentDocument` 而不是 `contentWindow`：`pointerdown` 派发在文档节点上，
    // 用 document 能连带收到画框内任何位置的指头。
    //
    // ── 先摘旧的再挂新的（2026-11-24 代码评审修复）────────────────────────
    // 画框每次渲染都是新建的 Document，旧的那份必须显式摘掉：
    // 不摘则 `pinch.targets` 只增不减，旧 Document 被强引用 ⇒ 回收不掉。
    if (this.pinch) {
      const prev = this.pinchDoc;
      if (prev) {
        try {
          this.pinch.detach(prev);
        } catch {
          /* 旧文档已经销毁时 removeEventListener 也可能抛，忽略 */
        }
        this.pinchDoc = null;
      }
      try {
        const doc = frame.contentDocument;
        if (doc) {
          this.pinch.attach(doc);
          this.pinchDoc = doc;
        }
      } catch {
        /* 跨域画框挂不上 ⇒ 这份文档不能捏合，其余的缩放入口都还在 */
      }
    }
  }

  // ── 批 2-B：目录 / 缩略图 ───────────────────────────────────────────────
  // 用户只看到一个「目录」按钮和一块滑出的面板，背后是五种来源的目录取材器
  // （`study/nav/outline.ts`）与一个只画"看得见那几张"的缩略图网格
  // （`study/nav/panel.ts`）。

  /**
   * 造工具栏上的「目录」按钮。
   *
   * 放**最左边**：目录是"开始读之前先扫一眼"的东西，与右边「先选工具、再调大小」
   * 的缩放控件正好一头一尾。
   */
  /**
   * 工具栏上的「加书签」按钮（批 2-C）。
   *
   * 为什么和「目录」并排：加完书签用户多半想"看看列表对不对"，
   * 两个按钮挨着，点完加书签顺手就能开面板核一眼。
   */
  private buildBookmarkButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool';
    b.dataset.role = 'bookmark-add';
    // 批 7：文字 → 图标。这个词在悬停提示里说全，按钮上只留图形。
    b.innerHTML = iconSvg('bookmark');
    b.dataset.tip = t('reader.buildBookmarkButton.01');
    b.setAttribute('aria-label', t('reader.buildBookmarkButton.02'));
    b.addEventListener('click', () => void this.addBookmark());
    return b;
  }

  private buildNavButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool';
    b.dataset.role = 'nav-toggle';
    // 批 7：文字 → 图标（三条横线 = 目录，与左侧导航栏同一个图案）。
    b.innerHTML = iconSvg('menu');
    b.dataset.tip = t('reader.buildNavButton.01');
    b.setAttribute('aria-label', t('reader.buildNavButton.02'));
    b.setAttribute('aria-pressed', 'false');
    b.addEventListener('click', () => this.toggleNav());
    this.navBtn = b;
    return b;
  }

  /**
   * 造工具栏上的「返回学习区」按钮（2026-11-19 · master 要求）。
   *
   * ── 为什么需要它 ──────────────────────────────────────────────────────
   * 进文档之后，离开这本书的唯一出口是**左侧全局导航栏**。而沉浸态
   * （`data-immersive='on'`）会把侧栏整个藏起来，全屏读的时候想回书架
   * 只能先退出沉浸 —— 用户得先想起"还有个全屏按钮"再点它，这是绕路。
   *
   * ── 为什么放最左边、目录按钮的前面 ────────────────────────────────────
   * 它是"离开这本书"的行为，与"拿笔写字 / 调缩放"不是一类操作。
   * 放最左等于站在入口处，最不容易和书写类按钮误触（那几个挨在一起）。
   *
   * ── 为什么是 `#/study` 而不是 `history.back()` ─────────────────────────
   * `history.back()` 回的是"上一个地址"，而进阅读页的来路不止一条
   * （书架点书、书架搜索命中、卡片里溯源跳进来），还可能是深链直接打开
   * —— 那些情况下 back 会把人送到别处甚至送不出本程序。
   * 用户点这颗按钮想说的话只有一句：**回学习区**。所以直接指定那个地址。
   */
  private buildBackButton(): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'reader__tool reader__back';
    b.dataset.role = 'reader-back';
    b.innerHTML = iconSvg('back');
    b.dataset.tip = t('reader.buildBackButton.01');
    b.setAttribute('aria-label', t('reader.buildBackButton.02'));
    b.addEventListener('click', () => void this.backToStudy());
    return b;
  }

  /**
   * 回学习区书架。
   *
   * ⚠ 顺序不能反：**先落盘阅读位置，再跳走**。
   *  `unmount()` 里确实也会 `persistReadPosition()`，但那是在路由已经换过之后
   *  才发生的 —— 而它内部会读 `this.root.scrollTop` 之类"现在屏幕在哪"的量。
   *  路由换页后那些量已经不可信（DOM 已被替换）。在还站在这儿的时候先存一次，
   *  才是"我离开时看到的那一页"。`noteReadPos` + `flushShelfPos` 两个都排队/落盘，
   *  所以这里 `await` 一下拿到的就是真的写下去了。
   *
   * ⚠ 手里拿着笔（笔 / 荧光笔 / 橡皮）时先切回查看态：
   *  下次进同一本书时 `Reader` 会被路由复用，`inkMode` 是实例字段 ——
   *  不归位的话用户下次一进来就是"拿着笔"的状态，点正文会画出一笔。
   */
  private async backToStudy(): Promise<void> {
    if (!await confirmCardLeave()) return;
    if (this.inkMode !== 'view') this.setInkMode('view');
    try {
      await this.persistReadPosition();
    } catch (e) {
      // 存位置失败不能挡住"回书架"——那是用户已经按下去了的动作。
      log(`[ui:reader] 返回学习区时存阅读位置失败（不影响返回）：${String(e)}`);
    }
    window.location.hash = '#/study';
  }

  /**
   * 开 / 关导航面板（懒建）。
   *
   * 顺手把 Esc 挂上：面板开着时按 Esc 收起，关着时那个监听器**立刻摘掉** ——
   * 常驻一个"平时什么都不做"的 document 监听，正是本项目反复踩过的漏法。
   */
  private toggleNav(): void {
    if (!this.docPath) return;
    if (!this.nav) {
      this.nav = new NavPanel({
        host: this.el,
        loadOutline: () => this.loadNavOutline(),
        pageCount: () => this.navPageCount(),
        loadThumb: (page) => this.navThumb(page),
        onJump: (tg) => this.jumpTo(tg),
        // 书签（批 2-C）：面板只负责画，取数据 / 跳转 / 改名 / 删除全在这里注入。
        bookmarks: {
          load: () => this.loadBookmarks(),
          onJump: (b) => this.jumpToBookmark(b),
          onRename: (b, label) => this.renameBookmark(b, label),
          onRemove: (b) => this.removeBookmark(b),
        },
        bookmarkLabel: (b) => this.bookmarkLabel(b),
      });
    }
    this.nav.toggle();
    const open = this.nav.isOpen;
    this.navBtn?.setAttribute('aria-pressed', String(open));
    if (open) {
      // 先在闭包外取一份非空引用：`this.nav` 是 `NavPanel | null`，
      // 在 keydown 闭包里直接写 `this.nav.element` 会让 `strictNullChecks` 报错
      // （而且真跑起来也可能在面板已被拆掉后才收到 Esc）。
      const navEl = this.nav?.element ?? null;
      this.navEscHandler = (e: KeyboardEvent) => {
        if (e.key !== 'Escape') return;
        // ── 批 8：让位给"正在编辑的浮层" ────────────────────────────────
        // 用户在同一次打开里可能同时有：目录面板开着 + 一个可编辑文本框在编辑。
        // 这时按 Esc 的意思是「退出编辑」，不是「关目录」。
        // 例外：焦点就在目录面板**自己**的搜索框里时，Esc 仍然是关面板 ——
        // 那是这个面板的既有语义，改成"先清空搜索"会跟用户的习惯打架。
        const focused = document.activeElement;
        const insideNav = focused instanceof HTMLElement && !!navEl?.contains(focused);
        if (isTypingFocused() && !insideNav) return;
        this.closeNav();
      };
      document.addEventListener('keydown', this.navEscHandler);
      // 批 6-⑥：面板开着一律"点外面收起来"（master：「所有点击可选择的按钮，
      // 弹出的托盘在点击其他任何非托盘的位置时，托盘要自动缩回去」）。
      // trigger 传目录按钮：否则点它收起时 pointerdown 先当外部点击关掉、
      // click 又开回来，表现是"点了没反应"。
      this.navOutsideOff = installOutsideClose({
        panel: this.nav.element,
        trigger: this.navBtn,
        onClose: () => this.closeNav(),
      });
    } else {
      this.detachNavEsc();
    }
  }

  /** 收起面板（关按钮 / Esc / 点外面 共用的唯一出口）。 */
  private closeNav(): void {
    this.nav?.close();
    this.navBtn?.setAttribute('aria-pressed', 'false');
    this.detachNavEsc();
    if (this.navOutsideOff) {
      this.navOutsideOff();
      this.navOutsideOff = null;
    }
  }

  private detachNavEsc(): void {
    if (this.navEscHandler) {
      document.removeEventListener('keydown', this.navEscHandler);
      this.navEscHandler = null;
    }
  }

  /**
   * 取目录（面板每次打开都会问一次）。
   *
   * 分四类走：PDF 问 pdf.js 要书签、电子书用已经解析好的 `toc`、幻灯片按页、
   * 其余扫正文的 h1~h6。**表格排在里面**（按表名），因为它是"按块跳"的另一种形态。
   */
  private async loadNavOutline(): Promise<NavPanelData> {
    const host = this.docHost;
    if (!host) return { outline: [], dropped: 0 };
    const fmt = this.docFormat;
    // `outlineFor` 给的是 `{ items, dropped }`，面板要的是 `{ outline, dropped }`。
    // 两个名字不同是故意的：`items` 是"取材器的产物"，`outline` 是"面板要显示的东西"，
    // 中途还有截断与排序，混用一个名字会让人以为可以直传。
    // PDF 那条路是异步的（要逐条书签反查页码），其余三条是同步的 ⇒ 这里 await 兜住两种。
    const toPanel = (r: OutlineResult): NavPanelData => ({
      outline: r.items,
      dropped: r.dropped,
    });

    if (fmt === 'pdf') {
      const nodes = await this.pdfOutlineNodes();
      const doc = await this.ensurePdfDoc(this.docPath ?? '');
      return toPanel(await outlineFor('pdf', host, {
        pdfNodes: nodes,
        // 真句柄 `PDFDocumentProxy` 与 `PdfDestDoc` 的差别只在 `getPageIndex` 的入参
        // 是具名类型 `RefProxy` 而不是 `unknown`；运行时一模一样，所以这里是一次
        // 安全的形状适配。为什么不让 `outline.ts` 直接用 `PDFDocumentProxy`：
        // 那需要静态 `import type * as Pdfjs from "pdfjs-dist"`，会把 pdf.js 拖进首屏。
        pdfResolve: (dest) => resolvePdfDest(doc as unknown as PdfDestDoc, dest),
      }));
    }
    if (fmt === 'epub') return toPanel(await outlineFor('epub', host, { epubToc: this.epubToc ?? [] }));
    if (fmt === 'slides') return toPanel(await outlineFor('slides', host));
    if (fmt === 'sheet') return toPanel(await outlineFor('sheets', host));
    return toPanel(await outlineFor('headings', host));
  }

  /**
   * 取 PDF 自带书签（`doc.getOutline()`），带一次缓存。
   *
   * ⚠ 已知代价（如实说）：走懒路径的书要拿到句柄就得读整份 PDF（`ensurePdfDoc`）。
   *   这份代价只在**用户主动点「目录」**时付一次，与"滚到没有位图的那一页"同价；
   *   打开文档本身仍然一秒都不多付（`audit_reader_open.py` 的 P1 守这条）。
   */
  private async pdfOutlineNodes(): Promise<PdfOutlineNode[]> {
    if (this.pdfOutlineCache) return this.pdfOutlineCache;
    try {
      const doc = await this.ensurePdfDoc(this.docPath ?? '');
      const raw = (await (doc as unknown as { getOutline?: () => Promise<PdfOutlineNode[] | null> }).getOutline?.()) ?? null;
      this.pdfOutlineCache = raw ?? [];
      return this.pdfOutlineCache;
    } catch (e) {
      // 取不到就返回空数组：面板会说"这份文档没有目录"，而不是弹一个红框。
      log('[ui:reader] PDF 书签读取失败，目录按空处理', e);
      this.pdfOutlineCache = [];
      return [];
    }
  }

  /** 面板问"这份文档有多少页"。没有"页"这个概念的格式返回 `null`。 */
  private navPageCount(): number | null {
    const host = this.docHost;
    if (!host) return null;
    // 按 DOM 实际情况数，而不是按格式猜：Word 转页、扫描件、幻灯片都长着不一样。
    const pages = host.querySelectorAll('.study-doc__page[data-page]').length;
    if (pages > 0) return pages;
    const slides = host.querySelectorAll('.pptx-preview-slide-wrapper').length;
    if (slides > 0) return slides;
    return null;
  }

  /**
   * 取一页的缩略图。
   *
   * 后端在"这一页没有位图"时是**报错**而不是给空串（空串会让 `<img>` 静默变坏图），
   * 所以这里必须 try/catch 并把失败折成 `null` —— 面板对 `null` 的处理是
   * "格子留着页码"，绝不会拿一张假图冒充。
   */
  private async navThumb(page: number): Promise<string | null> {
    const path = this.docPath;
    if (!path) return null;
    try {
      return await studyPageBitmap(path, page);
    } catch {
      return null;
    }
  }

  /**
   * 点目录 / 缩略图之后跳过去。
   *
   * 四种目标共用一套"把某个东西的顶边对齐到准星"的算法（与位置记忆的
   * `applyByAnchor` 同一个口径），区别只在于**怎么找到那个东西**。
   *
   * ⚠ 电子书的章节在**画框内部**：`frame.getBoundingClientRect()` 是画框在页面上的
   *   位置，而章节元素自己的 rect 是相对画框视口的 ⇒ 两者相加才是页面坐标。
   *   直接把内层 rect 当页面坐标用，症状是"跳到离目标差整整一个画框高度的位置"。
   */
  private jumpTo(target: NavTarget): void {
    const host = this.docHost;
    if (!host) return;
    const eye = this.eyeY();
    /** 把"页面坐标里的某个 y"对齐到准星。 */
    const alignTo = (viewportTop: number): void => {
      const next = this.root.scrollTop + (viewportTop - eye);
      this.root.scrollTop = Math.max(0, Math.round(next));
    };

    if (target.kind === 'page') {
      const el = host.querySelector<HTMLElement>(`.study-doc__page[data-page="${target.page}"]`)
        ?? host.querySelectorAll<HTMLElement>('.pptx-preview-slide-wrapper')[target.page - 1]
        ?? null;
      if (!el) {
        this.tip(t('reader.jumpTo.01', { page: target.page }));
        return;
      }
      // 页盒不强制滚到页顶：用户要的是"看到这一页的内容开头"，
      // 而页盒顶部往往已经在屏幕上方（大页）。对齐页顶更符合"目录跳转"的预期。
      alignTo(el.getBoundingClientRect().top);
      return;
    }

    if (target.kind === 'el') {
      alignTo(target.el.getBoundingClientRect().top);
      return;
    }

    if (target.kind === 'sheet') {
      const el = host.querySelectorAll<HTMLElement>('.study-doc__sheet')[target.index];
      if (!el) return;
      alignTo(el.getBoundingClientRect().top);
      return;
    }

    // kind === 'chapter'：章节在画框内部
    const frame = host.querySelector<HTMLIFrameElement>('.study-doc__html-frame');
    const fdoc = frame?.contentDocument ?? null;
    const section = fdoc?.querySelector<HTMLElement>(`[data-chapter="${target.chapter}"]`) ?? null;
    if (!frame || !section) {
      this.tip(t('reader.jumpTo.02', { p1: target.chapter + 1 }));
      return;
    }
    const frameTop = frame.getBoundingClientRect().top;
    alignTo(frameTop + section.getBoundingClientRect().top);
  }

  /** 换文档时把面板相关的缓存清掉（防止把上一本的目录显示在新书上）。 */
  private resetNavState(): void {
    this.epubToc = null;
    this.pdfOutlineCache = null;
    this.detachNavEsc();
    // 面板元素挂在 `this.el` 上，而 `renderDoc` 第一句就把 `this.el` 清空了 ⇒
    // 面板的 DOM 已经不在页面上。此时只 `close()` 是不够的：`this.nav` 还指着
    // 那个已经被摘下来的旧元素，下次点「目录」会往一个不在页面上的盒子里画。
    // 所以这里**整个丢掉**，下次打开时按新文档重建。
    this.nav?.dispose();
    this.nav = null;
    this.navBtn = null;
  }

  /** 卸载时拆面板（观察器与 Esc 监听都不会随 DOM 移除自动断）。 */
  private disposeNav(): void {
    this.detachNavEsc();
    // 批 6-⑥ 那套"点外面收起来"同样不会随 DOM 移除自动断，要显式摘。
    if (this.navOutsideOff) {
      this.navOutsideOff();
      this.navOutsideOff = null;
    }
    this.nav?.dispose();
    this.nav = null;
    this.navBtn = null;
    this.epubToc = null;
    this.pdfOutlineCache = null;
  }

  // ── 批 2-C：书签 ──────────────────────────────────────────────────────

  /**
   * 取这份文档的全部书签。
   *
   * 失败**抛出去**，不折成空数组 —— 面板拿到空数组会显示"还没有书签"，
   * 而真相是"读不出来"。这两个结论对用户完全不同（后者该重试/该报障）。
   */
  private async loadBookmarks(): Promise<Bookmark[]> {
    const path = this.docPath;
    if (!path) return [];
    return studyBookmarkList(path);
  }

  /**
   * 一条书签的**显示名**。
   *
   * 用户没起名时按位置生成 —— "第 12 页" / "读到 63% 附近"。
   * 这份名字**不落盘**：位置一变它就跟着变，而且不占存档。
   * 分页文档优先报页码；连续滚动文档只报大致比例（没有更细的东西可报）。
   */
  private bookmarkLabel(b: Bookmark): string {
    if (b.label) return b.label;
    if (b.page > 0) {
      return b.offset > 0.02 ? t('reader.bookmarkLabel.01', { page: b.page, p1: Math.round(b.offset * 100) }) : t('reader.bookmarkLabel.02', { page: b.page });
    }
    return t('reader.bookmarkLabel.03', { p1: Math.round(b.offset * 100) });
  }

  /**
   * 把"现在读到哪"拍成一条书签。
   *
   * 复用 `capturePos()` —— 它已经在做"三类文档统一成 page + offset + anchor"，
   * 书签与位置记忆记的本来就是同一个东西。**另写一份采集**是这轮的禁区：
   * 两份坐标采集迟早出现"书签点回去偏一点、位置记忆准"这种极难查的分歧。
   */
  private async addBookmark(): Promise<void> {
    const path = this.docPath;
    if (!path) return;
    const snap = this.capturePos();
    if (!snap) {
      // 量不出来时**什么都不写**，并如实说一句 —— 静默失败会让用户以为加上了。
      this.tip(t('reader.addBookmark.01'));
      return;
    }
    // ── 批 6-⑤（master：「加书签要有一个确认的过程，且可以在这里重命名」）──
    // 先弹一个小窗：默认名已经填好，**直接回车就等于接受默认名**，
    // 想改名就当场改。原来的实现是"点一下立刻加一条叫第 N 页的书签"，
    // 用户既来不及看清加在哪，也没机会给它起个能认出来的名字。
    const fallback = this.suggestBookmarkLabel(snap.page, snap.offset);
    const label = await this.askBookmarkLabel(fallback);
    if (label === null) {
      // 用户点了取消 —— 什么也不改，但要说一句，否则他会以为按钮坏了。
      this.tip(t('reader.addBookmark.02'));
      return;
    }
    try {
      const b = await studyBookmarkAdd(path, snap.page, snap.offset, snap.anchor, label);
      this.tip(t('reader.addBookmark.03', { p1: this.bookmarkLabel(b) }));
      // 面板开着的话立刻把新加的那条画出来（用户眼神就在面板上）。
      this.nav?.refreshMarksIfOpen();
    } catch (e) {
      log('[ui:reader] 加书签失败', e);
      this.tip(t('reader.addBookmark.04', { e: errText(e) }));
    }
  }

  /**
   * 默认书签名（与 `bookmarkLabel` 的兜底文案同一套说法，但这里不带"已加"）。
   *
   * 为什么默认名要带页码/百分比：书签列表里一排"第 3 页""第 3 页"根本分不清，
   * 带比例之后至少能看出"这两条在同一页的不同位置"。
   */
  private suggestBookmarkLabel(page: number, offset: number): string {
    if (page > 0) {
      return offset > 0.02
        ? t('reader.suggestBookmarkLabel.01', { page: page, p1: Math.round(offset * 100) })
        : t('reader.suggestBookmarkLabel.02', { page: page });
    }
    return t('reader.suggestBookmarkLabel.03', { p1: Math.round(offset * 100) });
  }

  /**
   * 弹出「加书签」小窗，返回**用户确认后的名字**；点取消返回 `null`。
   *
   * ── 为什么自己画一个而不 `window.prompt` ────────────────────────────────
   * `window.prompt` 在 Tauri 的 WebView2 里会被当成"页面对话框"处理，
   * 而本项目的主窗是用 `prevent_close` + `hide()` 管的 —— 系统级 prompt
   * 一旦被拦或返回 undefined，加书签就变成"点了没反应"。
   * 自绘的小窗还多两件事：能显示"加在哪一页"、能直接回车确认。
   */
  private askBookmarkLabel(defaultLabel: string): Promise<string | null> {
    return new Promise((resolve) => {
      const wrap = document.createElement('div');
      wrap.className = 'bookmark-dialog';
      wrap.dataset.role = 'bookmark-dialog';

      const box = document.createElement('div');
      box.className = 'bookmark-dialog__box';

      const title = document.createElement('div');
      title.className = 'bookmark-dialog__title';
      title.textContent = t('reader.askBookmarkLabel.01');
      box.appendChild(title);

      const hint = document.createElement('div');
      hint.className = 'bookmark-dialog__hint';
      hint.textContent = t('reader.askBookmarkLabel.02');
      box.appendChild(hint);

      const input = document.createElement('input');
      input.type = 'text';
      input.className = 'bookmark-dialog__input';
      input.value = '';
      input.placeholder = defaultLabel;
      input.maxLength = 60; // 与后端 `bookmark.rs::MAX_LABEL_CHARS` 一致
      input.setAttribute('aria-label', t('reader.askBookmarkLabel.03'));
      box.appendChild(input);

      const actions = document.createElement('div');
      actions.className = 'bookmark-dialog__actions';
      const cancel = document.createElement('button');
      cancel.type = 'button';
      cancel.className = 'bookmark-dialog__btn';
      cancel.textContent = t('reader.askBookmarkLabel.04');
      const ok = document.createElement('button');
      ok.type = 'button';
      ok.className = 'bookmark-dialog__btn bookmark-dialog__btn--primary';
      ok.textContent = t('reader.askBookmarkLabel.05');
      actions.appendChild(cancel);
      actions.appendChild(ok);
      box.appendChild(actions);

      let done = false;
      const close = (value: string | null): void => {
        if (done) return;
        done = true;
        document.removeEventListener('keydown', onKey, true);
        wrap.remove();
        resolve(value);
      };
      const onKey = (e: KeyboardEvent): void => {
        if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          close(null);
        } else if (e.key === 'Enter') {
          e.preventDefault();
          close(input.value.trim());
        }
      };
      // capture 阶段拦：阅读页自己也有 Ctrl+Z / Ctrl+Shift+L 那些全局监听，
      // 不拦的话在这个小窗里按 Esc 会同时被别处吃到。
      document.addEventListener('keydown', onKey, true);
      cancel.addEventListener('click', () => close(null));
      ok.addEventListener('click', () => close(input.value.trim()));
      // 点小窗外面 = 取消（与批 6-⑥「托盘点外面要收回去」同一条纪律）。
      wrap.addEventListener('pointerdown', (e) => {
        if (e.target === wrap) close(null);
      });

      wrap.appendChild(box);
      this.el.appendChild(wrap);
      input.focus();
    });
  }

  /** 从这里跳回某条书签。 */
  private jumpToBookmark(b: Bookmark): void {
    const host = this.docHost;
    if (!host) return;
    const alignTo = (viewportTop: number): void => {
      const next = this.root.scrollTop + (viewportTop - this.eyeY());
      this.root.scrollTop = Math.max(0, Math.round(next));
    };

    // ① 有页码：按页 + 页内比例定位（与位置记忆的 `applyByPage` 同一口径）。
    if (b.page > 0) {
      const el = host.querySelector<HTMLElement>(`.study-doc__page[data-page="${b.page}"]`);
      if (el) {
        const r = el.getBoundingClientRect();
        alignTo(r.top + r.height * Math.min(1, Math.max(0, b.offset)));
        return;
      }
      this.tip(t('reader.jumpToBookmark.01', { page: b.page }));
      return;
    }

    // ② 连续滚动文档：先试锚点（精确到段落），锚点找不到退整篇比例。
    // ★ 批 12：与位置记忆走**同一个**过滤器（`usableHits`）。书签与位置记忆
    // 共用"找回位置"这件事，任何一边自己写一套过滤，都会长出
    // "书签跳得对、位置记忆跳回文首"这种最难查的分叉。
    const anchor = (b.anchor || '').trim();
    if (anchor) {
      const span0 = this.root.scrollHeight - this.root.clientHeight;
      const wantTop0 = span0 * Math.min(1, Math.max(0, b.offset));
      const landingOf0 = (el: HTMLElement): number =>
        this.root.scrollTop + (el.getBoundingClientRect().top - this.eyeY());
      const tol0 =
        b.offset > 0 ? Math.max(200, this.root.clientHeight * 0.5) : undefined;
      const hits = usableHits(
        findAnchorInDom(host, anchor),
        host,
        landingOf0,
        wantTop0,
        tol0,
      );
      if (hits.length > 0) {
        const best = pickNearest(hits, landingOf0, wantTop0) ?? hits[0];
        alignTo(best.getBoundingClientRect().top);
        return;
      }
    }
    const span = this.root.scrollHeight - this.root.clientHeight;
    this.root.scrollTop = Math.max(0, Math.round(span * Math.min(1, Math.max(0, b.offset))));
  }

  /** 给一条书签改名（`label` 传空串 = 恢复自动命名）。 */
  private async renameBookmark(b: Bookmark, label: string): Promise<void> {
    const path = this.docPath;
    if (!path) return;
    await studyBookmarkRename(path, b.id, label);
  }

  /** 删一条书签。 */
  private async removeBookmark(b: Bookmark): Promise<void> {
    const path = this.docPath;
    if (!path) return;
    await studyBookmarkRemove(path, b.id);
    this.tip(t('reader.removeBookmark.01', { p1: this.bookmarkLabel(b) }));
  }

  /** 切模式（工具栏按钮 → 所有已挂的手写层）。 */
  setInkMode(mode: InkMode): void {
    this.inkMode = mode;
    for (const l of this.inkLayers) l.setMode(mode);
    const btns = this.el.querySelectorAll<HTMLButtonElement>('.reader__tool[data-ink-mode]');
    btns.forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.inkMode === mode)));
    // 批 4：进笔/荧光笔时顺手记住"我现在用哪支笔"，下次打开还停在这支上。
    // ⚠ 只在**用户主动切到笔类工具**时记；切到查看/橡皮/套索不记 ——
    //   那几个不是"笔"，记进去会导致下次进来一按就写，而用户其实只想看。
    if (mode === 'pen' || mode === 'marker') {
      setInkPrefs({ tool: mode as InkPrefTool });
    }
    // 批 6-④：切进/切出橡皮时笔盒按钮的外观与面板内容都要跟着换
    // （橡皮那一路只有三档粗细，没有色板）。
    this.paintInkBox();
    // 批 7：常驻三色 / 三档粗细同理 —— 切到荧光笔时那一排要换成荧光色，
    // 切到橡皮时粗细档位代表的是"橡皮擦多粗"，读的是另一个字段。
    this.paintRailInkGroups();
  }

  /**
   * 这一点落中了哪条痕迹？返回所在的页号与痕迹本身（批 6-③）。
   *
   * ── 为什么要先在层里反查、而不是直接 `elementFromPoint` ─────────────────
   * 画布在查看态 `pointer-events: none` ⇒ `elementFromPoint` **永远拿不到画布**
   * （它拿到的总是画布底下的文字/图片）。所以定位只能靠**几何**：把坐标与每一页的
   * 页盒矩形比一遍，落在哪一页就交给那一页的层去判命中（判定算法在 `hit.ts`，唯一实现）。
   */
  private regionAtPoint(x: number, y: number): { page: number; lasso: Lasso } | null {
    for (const l of this.inkLayers) {
      const box = l.canvasEl.getBoundingClientRect();
      if (box.width <= 0 || box.height <= 0) continue;
      if (x < box.left || x > box.right || y < box.top || y > box.bottom) continue;
      const hit = l.hitRegionAt(x, y);
      if (hit) return { page: l.pageNo, lasso: hit };
    }
    return null;
  }

  /**
   * 把"鼠标现在是不是停在某条痕迹上"算一遍，并据此改光标（2026-11-19 master）。
   *
   * 判定用的是 `regionAtPoint` —— **和点击完全同一套**。这一点是刻意的：
   * 只要光标变成手形，就一定点得开；反过来也不会有"点得开却不变手形"。
   *
   * 四个"不该变手形"的情形，与点击的四条前置一一对应：
   *   ① 痕迹开关关着（看不见就不该提示可点）；
   *   ② 不在查看态（正在画字/擦除，痕迹点不动）；
   *   ③ 点在工具栏 / 提示条 / 浮层卡上（那些地方有自己的交互，不该显示痕迹手形）；
   *   ④ 点在正文之外（页边留白、右侧空白）。
   */
  private applyTraceHover(): void {
    if (!this.showRegions || this.inkMode !== 'view' || this.inkLayers.length === 0) {
      this.setTraceHover(false);
      return;
    }
    // ⚠ 这里**不许**用 `elementFromPoint` 去认"鼠标底下是什么"：
    //   查看态画布是 `pointer-events: none`，它永远拿到的是画布底下的文字/图片
    //   （那条禁令写在 `mod.rs::view_mode_region_click_uses_geometry_not_element_from_point`
    //   里，同一条纪律不只在点击时成立）。所以下面一律用**几何**判断：
    //   ① 浮层卡盖住的地方不显示痕迹手形（鼠标其实在卡上）；
    //   ② 点在痕迹上 ⇒ 用手形。
    if (this.float) {
      const cardBox = this.float.card.getBoundingClientRect();
      const insideCard =
        cardBox.width > 0 &&
        this.traceHoverX >= cardBox.left &&
        this.traceHoverX <= cardBox.right &&
        this.traceHoverY >= cardBox.top &&
        this.traceHoverY <= cardBox.bottom;
      if (insideCard) {
        this.setTraceHover(false);
        return;
      }
    }
    const hit = this.regionAtPoint(this.traceHoverX, this.traceHoverY);
    this.setTraceHover(hit !== null);
  }

  /**
   * 真正落光标。写在 `<html>` 上而不是 `body` 或画布上：
   *   · 画布在查看态 `pointer-events: none`，写它没用；
   *   · 写在根元素上能压过沿途所有 `cursor: text` / `cursor: default`
   *     （元素自己的 cursor 会覆盖祖先，所以这里用 `!important` 由样式表保证，见 `styles.css`）。
   */
  private setTraceHover(on: boolean): void {
    if (this.traceHoverOn === on) return;
    this.traceHoverOn = on;
    document.documentElement.classList.toggle('reader--trace-hot', on);
  }

  /** 撤销一格（工具栏按钮 / `Ctrl+Z` 共用）。 */
  private async undoInk(): Promise<void> {
    if (!this.inkStore) return;
    try {
      const ok = await this.inkStore.undo();
      if (ok) {
        for (const l of this.inkLayers) l.redraw();
        // ── 批 9：撤销栈是按页快照的，文本框也在同一份快照里 ──────────────
        // 只重画笔迹、不管文本框的话，症状是"按 Ctrl+Z，笔迹回来了、
        // 刚拖走的框却在原地"—— 两半数据回到了不同时刻。
        void this.textboxes?.refreshAll();
        // 批 9 · 阶段 3：图片也在同一份快照里，同样要重建。
        void this.images?.refreshAll();
        // 批 10 · 阶段 4：钉点同理（撤销会把位置和文字一起回到上一格）。
        void this.pins?.refreshAll();
      }
    } catch (e) {
      // 撤销失败必须可见：静默的话用户只会看到"按了没反应"。
      // ⚠ 同 A：这里**不能**用 `setPanelMessage` —— 撤销是出卡之后最常用的操作，
      //   右栏此时通常正挂着卡，清空会把用户已经拿到的解释一起抹掉。
      // ⚠ `refreshUndo()` 留在 catch **之外**且**无条件**执行，这是对的、本次**不改**：
      //   它只读 `canUndo()` 回填 `undoBtn.disabled`，是一次「按当前撤销栈同步按钮置灰」，
      //   ⛔ **不向用户声明任何成功/失败** ⇒ 它不是"把失败刷成成功"的通道。
      //   失败可见性由下面那条 `setPanelNote` 出口承担。
      console.warn(`[ui:reader] 撤销失败：${String(e)}`);
      this.setPanelNote(t('reader.undoInk.01', { e: errText(e) }), 'error');
    }
    this.refreshUndo();
  }

  /** 同步「撤销」按钮的可用态（撤销栈空 ⇒ 置灰 + 撤掉角标小点）。 */
  private refreshUndo(): void {
    if (!this.undoBtn) return;
    const can = this.inkStore?.canUndo() ?? false;
    this.undoBtn.disabled = !can;
    // 批 7：图标带上没有文字写"没东西可撤"，那颗小点就是唯一的提示。
    // 不跟着显隐的话，栈空时仍亮着一颗点，等于告诉用户"可以撤"。
    const dot = this.undoBtn.querySelector<HTMLElement>('[data-role="ink-undo-dot"]');
    if (dot) dot.hidden = !can;
  }

  /** 当前模式（自检用）。 */
  get inkModeNow(): InkMode {
    return this.inkMode;
  }

  /** 已挂手写层的页数（自检用）。 */
  get inkLayerCount(): number {
    return this.inkLayers.length;
  }

  // ── 2026-11-18：书内「套索出卡」整条路线已删除（master 拍板「彻底删」）──────
  //
  // 删掉的东西（一次说清，免得后来人从 git 历史里把它当"被误删的功能"加回来）：
  //   · `fullPagePng` / `explainPdfLasso` / `explainHtmlLasso` / `htmlLassoRoot`
  //     —— 它们存在的唯一目的，是"把用户在书里圈的这块内容送进 AI 解释"。
  //   · `openLassoCard` —— 拖完多边形后出卡的整条链路（含幂等键、inFlight 防重）。
  //   · `toggleLassoNow` / `toggleLassoByShortcut` / `registerPenTarget` —— 三个"进圈选态"的入口。
  //   · `resolvePendingLasso` / `lassoError` / `htmlPayload` —— 只服务上面那条链路的辅助件。
  //   · `openRegionMenu` / `recircle` —— 旧的"点圈先弹菜单"和"重新圈选"。
  //
  // 为什么这么删是**对**的（不是丢功能）：
  //   圈改由**全局圈选**（Alt+1）画 —— 那条路已经把图交给 AI、也已经落好卡；
  //   书里的痕迹只剩"指路"这一个职责：点一下打开那张卡，右键删掉它。
  //   ⇒ 以前"书里自己算一遍多边形、再问一次 AI"是**第二条**出卡路径，
  //     两条路径各算一套坐标/幂等键，正是重复圈选与"圈完没反映"的来源。

  /** 自检用：清空某页批注（走**本页自己的** store，保证内存态与磁盘一致）。 */
  async resetAnnot(page: number): Promise<void> {
    await this.inkStore?.resetPage(page);
  }

  /**
   * 自检用：走**工具栏那颗撤销按钮的同一实现**撤一格。
   *
   * 为什么不让探针直接调 `inkStore.undo()`：`undoInk` 里除了撤销数据，还要
   * 重画笔迹层、刷新文本框/图片/钉点四层——那些才是用户真正看到的。
   * 直接调 store 会绕开重绘，测出来"撤销成功"而屏幕没变（假绿）。
   */
  /**
   * 自检专用：把本页的痕迹接收口**重新登记**上去。
   *
   * 为什么要这一条：生产里同一时刻只有一个阅读页活着，所以「卸载时注销」是对的；
   * 但自检会在同一个页面里先后造几个临时 `Reader`（重进/换书那些场景），
   * 它们卸载时会把全局那一格清成空 —— 于是**主阅读页**虽然还活着，却再也收不到
   * 痕迹事件（表现为"圈了书却没有线"）。这不是生产 bug，是自检自己的脚手架问题，
   * 所以只开一个自检用的口子，不改生产的注销语义。
   */
  reactivateTraceTargetForSelfTest(): void {
    if (this.traceTarget) registerTraceTarget(this.traceTarget);
  }

  /**
   * 自检专用：走**用户按 Ctrl+Z** 那条路撤一次。
   *
   * 为什么不直接在探针里调 `inkStore.undo()`：那样只改了数据、不重绘，
   * 于是"屏幕上那条线还在，判据却说撤掉了" —— 典型的假绿。
   */
  async undoInkForSelfTest(): Promise<void> {
    await this.undoInk();
  }

  /**
   * 自检用：丢掉某页的内存副本并重新读盘，再把画布重绘一遍。
   *
   * ── 为什么需要（2026-11-18 · 书内痕迹改由全局圈选写入）───────────────────
   * `AnnotStore.load` 是"缓存优先"的。而 C 步（全局圈选落回书页）之后，痕迹是由
   * **外部链路直接写盘**的，不经过本页 store 的 `addLasso` ⇒ 不丢缓存就重绘，
   * 读到的还是写之前那一份，圈子看起来"没保存"。
   * 这条既是自检入口，也是 C 步界面刷新要调的那一步的同一实现。
   */
  async reloadAnnot(page: number): Promise<void> {
    if (!this.inkStore) return;
    await this.inkStore.reload(page);
    for (const l of this.inkLayers) {
      if (l.pageNo !== page) continue;
      l.redraw();
    }
  }

  /**
   * 溯源跳回（S8-2）：滚到该卡片对应的那一处并高亮 3 秒。
   *
   * ── 重构步骤 2′：目标从「区域热区」换成「套索圈住的那一页」──────────────
   * 自动检出的绘制块热区已整条删除 ⇒ 卡片只可能由 `openLassoCard` 产出，它传给
   * 卡片的 key 是 `lasso:<page>:<量化多边形>`（见 `openLassoCard`）。
   * **语义没变**：仍是"跳回这张卡的出处并高亮"，只是出处从"页内一块矩形"退到
   * "这一页" —— 套索没有可描边的 DOM 元素（圈子画在手写层 canvas 上），
   * 所以高亮只能落在页元素上。这里如实这么说明，不假装还原了多边形。
   *
   * ── 为什么高亮的是页元素而不是"要点文本" ────────────────────────────
   * 见文件头。一句话：`citations` 里的字原文里没有，跳回的是"这张卡的出处"。
   *
   * ── 为什么 `.hit` 由本页摘、而不是写一条 CSS 动画 ─────────────────────
   * 高亮必须**可断言**（判据是"点完 `.hit` 出现"），动画结束时机由 CSS 决定时
   * 自检读不到确定的状态。由本页用 `HIT_MS` 摘掉，生产与自检走同一条路径。
   *
   * 返回是否找到了目标（自检据此区分"没高亮"与"压根没找到"）。
   */
  jumpToRegion(unitId: string): boolean {
    const host = this.docHost;
    const l = /^lasso:(\d+):/.exec(unitId ?? '');
    if (!host || !l) return false;
    const pageEl = host.querySelector<HTMLElement>(`.study-doc__page[data-page="${l[1]}"]`);
    if (!pageEl) {
      // 找不到必须可见：静默失败的症状是"点依据没反应"，与"高亮太淡看不见"混在一起。
      log(`[ui:reader] 溯源找不到目标页 ${unitId}`);
      return false;
    }
    pageEl.scrollIntoView({ block: 'center', behavior: 'smooth' });
    pageEl.classList.add(HIT_CLASS);
    const tid = setTimeout(() => {
      pageEl.classList.remove(HIT_CLASS);
      this.hitTimers = this.hitTimers.filter((x) => x !== tid);
    }, HIT_MS);
    this.hitTimers.push(tid);
    return true;
  }

  // ★ 2026-11-18「一模一样」批次：读书页的「追问子链」**整条删除**（含 `askFollowUp`）。
  //   追问现在只有一处实现：`CardDetail.ts` 的追问区（调同一份 `ask.ts`），
  //   产物以 `parent_id` 落在库里，重新打开卡片时由 `study_card_children` 列出来。
  //   屏幕上再攒一份 DOM 子链只会变成第三个需要同步的真相。

  /**
   * 本页**已落盘的圈数**（A 系列 9b 自检用）。
   *
   * 为什么需要它：出卡链路里 `appendCard` 是同步、而 `AnnotStore.addLasso` 是**异步**的
   * ⇒ 「卡片数增加了」**不等于**「圈已经落盘」。自检若在那之前去"点已有的圈"，
   * 命中测试读到的是空数组 ⇒ 表现为功能没做（实测踩过，5 轮稳定红）。
   */
  lassoCount(page: number): number {
    return this.inkStore?.lassos(page).length ?? 0;
  }

  /**
   * 卡片位状态（自检用）。
   *
   * 2026-10-22：旧版直接返回 `panelBody.dataset.state`。现在没有常驻面板了，
   * 状态由两处合成，顺序按"最后一次写了什么"：
   *   ① 提示条可见 ⇒ 报提示条的状态（`loading` / `error` / `empty`）——
   *      它是**后写的**（出卡时 `appendCard` 会先 `clearNotice`，所以卡在时它必为空）；
   *   ② 否则有浮层卡 ⇒ `'card'`；
   *   ③ 都没有 ⇒ 空串。
   */
  get panelState(): string {
    const noticeState = this.notice && !this.notice.hidden ? (this.notice.dataset.state ?? '') : '';
    if (noticeState !== '') return noticeState;
    // ⚠ 必须带 `isConnected`：浮层关掉后 `layer.remove()` 只是把它从文档里摘下来，
    //   `this.float` 仍是那个对象。只看"非空"会把"屏幕上已经没有卡"报成 `'card'`
    //   （自检读它就得到过期状态）。
    const live = this.float && this.float.layer.isConnected;
    return live ? 'card' : '';
  }

  // ── 2026-11-18：原来的「区域菜单」整段已删（master 拍板「点痕迹直接开卡 + 右键删除」）──
  //
  // 它曾是"点一下痕迹 → 弹出「打开 / 删除圈选」→ 再点一次"的两跳菜单。
  // 现在点痕迹**一次**就开卡（`regionClickHandler`），删除走右键（`regionContextHandler`
  // → 全应用唯一的 `ContextMenu`）。`RegionMenu.ts` 整个文件随之删除。

  /**
   * 「打开」：把这张卡显示出来（9c-B）。
   *
   * 顺序（不可颠倒，_9_方案 §3-Q3「打开的语义是**瞬时**的」）：
   *   ① 已经开着的浮层里定位（0 IPC，刚出过那张卡时命中）；
   *   ② 不在 ⇒ 调 `study_card_by_code`（9c-A 只读 IPC）取回记忆库那张卡；
   *   ③ 取回后**开一张浮层卡**显示（2026-10-22 起不是"追加到右栏时间线"了）；
   *   ④ 取不到（`CARD_FILE_NOT_FOUND`）⇒ 明确提示（`handleOpenCardError`）。
   * ⚠ 全程不许"点了没反应"：② 先给加载态；④ 非标记错误也必显示。
   */
  private async openCardByCode(code: string | null, page?: number, lasso?: Lasso): Promise<void> {
    if (!await confirmCardLeave()) return;
    if (!code) {
      this.setPanelMessage(
        t('reader.openCardByCode.01'),
        'error',
      );
      return;
    }

    // ① 快路径：浮层里已经有这张卡（刚出过，没关）
    //
    // ★ 2026-11-19：`isConnected` 这道判断是**保险**，别删。
    //   浮层关闭时 `layer.remove()` 只是把它从文档里摘下来，层里的
    //   `.reader__card-item[data-unit-id]` 照样查得到 —— 不判"还挂在文档上"，
    //   就会把"已经被摘掉的旧浮层"当成"卡还开着"，于是静默 return（点了没反应）。
    //   正常路径下 `onClose` 已经把 `this.float` 擦掉了；这里防的是**别的路漏擦**
    //   （例如同步关闭、或以后有人在浮层里换了关闭手法）。
    const sel = `[data-unit-id="${code.replace(/"/g, '\\"')}"]`;
    const liveLayer = this.float && this.float.layer.isConnected ? this.float.body : null;
    const el = liveLayer?.querySelector<HTMLElement>(sel) ?? null;
    if (el) {
      el.scrollIntoView({ block: 'nearest' });
      this.clearNotice();
      return;
    }

    // ② 回退路径：卡不在当前浮层（换会话重进 / 卡已被关掉）⇒ 从记忆库直取（9c-A）
    this.setPanelMessage(t('reader.openCardByCode.02'), 'loading');
    try {
      const card = await studyCardByCode(code);
      // 溯源可用：unitId 重建为产出这张卡的痕迹键（`jumpToRegion` 认 `lasso:` 前缀）。
      const unitId = `lasso:${page ?? 0}:${quantPolyKey(lasso?.polygon ?? [])}`;
      this.last = card;
      // ★ 2026-11-18：`appendCard` 现在是异步的（要先取回卡文件详情再装配）。
      // 不 await 的话，紧接着的 `handleOpenCardError` 会在卡还没画出来时先跑 ——
      // 表现为"报错条和卡同时出现"，而两者本来互斥。
      await this.appendCard(card, unitId);
    } catch (e) {
      this.handleOpenCardError(e);
    }
  }

  /** 「打开」失败的分流：`CARD_FILE_NOT_FOUND` ⇒ 明确提示；其余必显示、绝不静默。 */
  private handleOpenCardError(e: unknown): void {
    const msg = errText(e);
    if (msg.includes('CARD_FILE_NOT_FOUND')) {
      // 该 code 的卡文件已不在磁盘（写卡被内容去重跳过 ⇒ 落库完成但文件缺失，_9_方案 §7-①）
      //
      // ⚠ 2026-11-18：这里原来给一颗「重新圈选」按钮（点了把你扔回书内套索）。
      //   书内套索已删 ⇒ 那颗按钮现在是死路。改成告诉用户**真实可行的下一步**：
      //   用全局快捷键重新圈这块内容（那条路能出卡，也会在书里留下新痕迹）。
      this.setPanelMessage(t('reader.handleOpenCardError.01'), 'error');
      return;
    }
    this.setPanelMessage(t('reader.handleOpenCardError.02', { msg: msg }), 'error');
  }

  /**
   * 「删除圈选」（右键痕迹）：删掉那条痕迹，**卡片保留**。
   *
   * 只删痕迹的理由（方案 §3-Q1）：卡片是 LLM 产物（不可再生）、痕迹是 UI 标记（可再生）；
   * 且后端 L1 位置键按 `region_anchor_id_poly` 命中 ⇒ **重圈同区域直接拿回同一张卡**
   * ⇒ 删痕迹是**完全可逆**的。
   * ⚠ 提示文案必须说清"卡片还在"，否则用户会以为卡也没了（**静默误解**）。
   */
  private async removeRegionMarker(page: number, lasso: Lasso): Promise<void> {
    if (!this.inkStore) return;
    try {
      const ok = await this.inkStore.removeLasso(page, lasso.id);
      // 痕迹变了 ⇒ 把批注层重画一遍（否则画面上那条还在）
      for (const l of this.inkLayers) l.redraw();
      this.refreshUndo();
      if (ok) {
        this.tip(t('reader.removeRegionMarker.01'));
      } else {
        this.setPanelMessage(t('reader.removeRegionMarker.02'), 'error');
      }
    } catch (e) {
      this.setPanelMessage(t('reader.removeRegionMarker.03', { e: errText(e) }), 'error');
    }
  }

  /**
   * 3 秒提示条（方案 Q1 的配套文案要求）。
   *
   * 2026-10-22：旧版 3 秒后把文案复位成「点一下原文里任何一处…」那句常驻空态。
   * 现在没有常驻面板了，所以复位 = **把提示条收起来**（`clearNotice`）。
   */
  private tip(text: string): void {
    this.setPanelMessage(text, 'empty');
    if (this.tipTimer !== null) window.clearTimeout(this.tipTimer);
    this.tipTimer = window.setTimeout(() => {
      this.tipTimer = null;
      this.clearNotice();
    }, 3000);
  }

  /**
   * 收起提示条（空串 + `hidden`）。
   *
   * 为什么要一个专门的出口：`setPanelMessage` 的语义是"把这条提示**换成**那句话"，
   * 而有时要表达的是"没有话要说"（例如卡出完之后）。用空串去调 `setPanelMessage`
   * 会留下一个 `hidden=false` 的空 `<p>`，占掉工具栏下面那一行的高度。
   */
  private clearNotice(): void {
    const n = this.notice;
    if (!n) return;
    n.textContent = '';
    n.hidden = true;
    delete n.dataset.state;
  }

  /**
   * **替换**提示条内容（一次只显示一句话）。
   *
   * ── 2026-10-22 与旧版的语义差异（重要，且是变好）──────────────────────────
   * 旧版它清的是 `panelBody` —— 也就是**卡片位本身**，所以调用它会把右栏里
   * 已经出的卡全部抹掉。改版后提示条与浮层卡是两个容器：
   * 写提示**再也不会弄丢用户手里那张卡**。
   * 于是 `setPanelNote`（追加）原本存在的唯一理由（"别为了报个错把卡弄丢"）
   * 在浮层模型下不再成立，但保留它以免改动点多到无法复核。
   */
  private setPanelMessage(text: string, state: string): void {
    const n = this.notice;
    if (!n) return;
    n.textContent = '';
    const p = document.createElement('p');
    p.className = `reader__card-note reader__card-note--${state}`;
    p.textContent = text;
    n.appendChild(p);
    n.dataset.state = state;
    n.hidden = false;
  }

  /**
   * **追加**一条提示，⛔ 不清掉已经挂着的别的提示。
   *
   * ⛔ 本方法**故意不写** `dataset.state`：追加的常常是"顺带说一句"的次要信息
   *   （撤销失败、落盘失败）。若把它也写成 `'error'`，`panelState` 会把一次
   *   出卡成功报成 error —— 那是自检最容易假红的地方。
   * 📌 可观测形状与 `setPanelMessage` **逐字相同**（同一个 `<p>`、同一组 class、
   *   同一个 `reader__card-note--error` 样式），所以样式与可读性零新增。
   */
  private setPanelNote(text: string, state: string): void {
    const n = this.notice;
    if (!n) return;
    const p = document.createElement('p');
    p.className = `reader__card-note reader__card-note--${state}`;
    p.textContent = text;
    n.appendChild(p);
    n.hidden = false;
  }

  /**
   * 「显示圈选 / 隐藏圈选」（批 6-③，master 拍板「2、对」）。
   *
   * 一个键管三件事，必须**同时**变，漏一件就是"看得见点不动"或"看不见却点得到"：
   *   ① 圈选痕迹画不画（各层 `setShowRegions`）；
   *   ② 圈选点不点得到（同上的 `hitRegionAt` 会跟着返回 `null`）；
   *   ③ 页头那行种类图例显不显（沿用 `reader--show-anchors`，自检 `unit_kind_visible` 钉着它）。
   *
 * ── 2026-11-18「圈选永久保留」修复（拍板 1 开 / 2 按人）────
   * 修复前这里写的是「默认**藏起来**：按一下才摊出来」，而且状态只活在内存里。
   * 真机实测的后果（`probe-lasso-ab.mjs`）：
   *   画圈拖动中像素 1200 → **松手 0.5 秒后 0** → 出卡后仍是 0，
   *   必须再按一次这颗按钮它才以 1327 像素重新冒出来。
   * 用户看到的就是「圈完就没了 / 圈选没有永久保留」（而磁盘上一条没丢）。
   * ⇒ 现在默认**显示**，并且按人记住（`study_annot.showRegions`）。
   */
  private toggleRegions(): void {
    const on = !this.showRegions;
    // 先写偏好（内存立即生效 + 250ms 合并落盘），再让 `applyRegionsPref` 统一改界面 ——
    // 只有这一个入口能改 `showRegions`，避免"按钮改了界面、偏好还是旧值"的分叉。
    setAnnotPrefs({ showRegions: on });
    this.applyRegionsPref();
    const btn = this.regionToggle;
    if (btn) {
      // 批 7：这里原来写 `btn.textContent = on ? '隐藏圈选' : '显示圈选'`。
      // 改成图标按钮之后，那句话会把里面的 `<svg>` 整个冲掉 —— 按一下
      // 按钮就变成一串文字、且再也变不回来（下一页重建才恢复）。
      // ⇒ 文字改为进 `data-tip`（悬停才出现），图案本身不换：一颗"方框"图标
      //   在开/关两种状态下含义相同，换图案反而让人以为换了功能。
      btn.dataset.tip = on ? t('reader.toggleRegions.01') : t('reader.toggleRegions.02');
    }
    this.tip(
      on
        ? t('reader.toggleRegions.03')
        : t('reader.toggleRegions.04'),
    );
  }

  /**
   * 把**偏好里的**「显示圈选」应用到界面（2026-11-18）。
   *
   * 三个入口都会走到这里：
   *   ① 打开文档时（`renderDoc` 里读完偏好之后，建任何手写层之前）；
   *   ② 用户按那颗按钮（`toggleRegions` 写偏好 → 广播 → 这里）；
   *   ③ 别的地方改了偏好（订阅回调、设置页恢复默认）。
   *
   * 它是**幂等**的（同值重复调用不产生重绘：`InkLayer.setShowRegions` 自带同值短路），
   * 所以订阅回调可以无脑调它。
   */
  private applyRegionsPref(): void {
    const on = annotPrefs().showRegions;
    this.showRegions = on;
    this.el.classList.toggle('reader--show-anchors', on);
    for (const l of this.inkLayers) l.setShowRegions(on);
    const btn = this.regionToggle;
    if (btn) {
      btn.setAttribute('aria-pressed', on ? 'true' : 'false');
      btn.dataset.tip = on ? t('reader.applyRegionsPref.01') : t('reader.applyRegionsPref.02');
    }
  }

  // ── 渲染 / 加载 进度指示 ─────────────────────────────────────────────
  /**
   * 刷新进度指示。
   *
   * `total > 0` ⇒ 确定进度（渲染 / 按需加载，总页数已知）；
   * `total === 0` ⇒ 不确定态（**准备阶段**：还没拿到总页数）。
   * ⚠ 重构步骤 2′：原来的第三态「正在识别文字：已识别 N 页」（OCR 阶段）
   *   随 OCR 链一并删除 —— 阅读页不再有任何识别行为。
   */
  /**
   * 进度条与文案。
   *
   * ── 2026-11-19（master「PPT 每次打开都要渲染」）为什么拆成两种 ────────────
   * 原来"读成品页"和"真的重排"共用同一句 **「正在渲染原文」**。可这两件事对用户
   * 的意义完全不同：前者是"我在读上次排好的结果"（本来可以更快），后者是"我需要
   * 排一次，请稍等"。共用一句话的直接后果是 —— master 打开 PPT 看到「正在渲染
   * 原文」，以为程序每次都在重新排，于是来问"为什么每次都要渲染"。
   * **界面不许说假话**：读成品就说「正在打开成品」，重排才说「正在渲染原文」。
   *
   * `phase` 语义：
   *   · `'hit'`  —— 读成品（清单命中、或退回重排之前的那次尝试）
   *   · `'render'` —— 真的重排（`buildProduct`）
   *   · `'lazy'` —— 打开后按需加载剩余页
   *   · `'done'` —— 收起来
   */
  private setProgress(
    phase: 'hit' | 'render' | 'lazy' | 'done',
    done: number,
    total: number,
  ): void {
    this.progressState = { phase, done, total };
    const el = this.progressEl;
    if (!el || !this.progressFill || !this.progressText) return;
    if (phase === 'done') {
      el.hidden = true;
      this.progressText.textContent = '';
      return;
    }
    el.hidden = false;
    if (phase === 'lazy') {
      // 「按需加载」的分母是**总页数**，分子是**已显示** —— 它不会在打开时冲到 100%，
      // 这与"进度条走完就该能用了"的直觉相反，所以文案必须把规则说出来，
      // 否则用户会以为"还没加载完，不能读"。
      const pct = total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 0;
      this.progressFill.style.width = `${pct}%`;
      this.progressFill.dataset.mode = 'determinate';
      this.progressText.textContent =
        t('reader.setProgress.01', { done: done, total: total }) +
        t('reader.setProgress.02');
      return;
    }
    if (phase === 'hit') {
      // 这是**读上次排好的成品**，不是重排 —— 文案必须说实话（见方法注释）。
      //
      // ⚠ 这里**不报分数**：读成品这条路是"先把所有页盒瞬间摆出来、内容滚到再读"，
      // 所以一上来 `done` 就等于 `total`（纸都在了），可真正有字的只有首屏那几页。
      // 报「12/12 页」那一刻其实只有 1 页有内容 —— 那又是一种假话。
      // 真实进度由 `'lazy'` 那条按"已显示几页"来说。
      this.progressFill.style.width = '100%';
      this.progressFill.dataset.mode = 'indeterminate';
      this.progressText.textContent = t('reader.setProgress.03');
      return;
    }
    if (total > 0) {
      const pct = Math.min(100, Math.round((done / total) * 100));
      this.progressFill.style.width = `${pct}%`;
      this.progressFill.dataset.mode = 'determinate';
      this.progressText.textContent = t('reader.setProgress.04', { done: done, total: total, pct: pct });
    } else {
      // 不确定态：进度条走 CSS 动画，文字只说事实
      this.progressFill.style.width = '100%';
      this.progressFill.dataset.mode = 'indeterminate';
      this.progressText.textContent = t('reader.setProgress.05');
    }
  }

  /** 进度快照（自检用）。 */
  get progressSnapshot(): { phase: string; done: number; total: number } {
    return { ...this.progressState };
  }

  /** 路由切走时清理（`Router.cleanupPage` 调它）。 */
  unmount(): void {
    // ── B6：先落盘阅读位置，再拆任何东西 ──────────────────────────────────
    // 必须放在最前面：下面 `this.lazy?.dispose()` 之后页盒还在、但下面
    // `closeFloatCard` 之类的清理会先动 DOM，越晚量越不可靠。
    this.persistReadPosition();
    // ── 摘掉阅读页专属的"去上内距"标记（2026-11-19）──────────────────────
    // `#app-content` 是外壳的常驻节点、不会随本页 DOM 一起消失 ⇒ 不摘的话，
    // 离开阅读页去卡片区/设置页时它们的第一行会贴着顶栏（24px 上内距没了）。
    this.root.classList.remove('app-content--reader');
    // 批 6 第三次修正：拆"横滚时拉回工具栏"的监听（挂在 `#app-content` 上，
    // 而 `#app-content` 是外壳的常驻节点、不会随本页 DOM 一起消失 ⇒ 不摘就会在
    // 下一个阅读页上重复挂一份，且回调里还指着已拆掉的工具栏）。
    if (this.railShiftHandler) {
      this.root.removeEventListener('scroll', this.railShiftHandler);
      this.railShiftHandler = null;
    }
    // 批 2-A：拆缩放监听和防抖定时器（定时器不清的话，离开阅读页后它还会
    // 往 `shelf-store` 里塞一条旧倍率，覆盖用户在新页面上的设置）。
    this.detachZoom();
    // 批 2-B：拆导航面板（缩略图的 `IntersectionObserver` 与 Esc 监听都不会
    // 随 DOM 移除自动断；不拆的话离开阅读页后它们还在观察一堆已摘下来的格子）。
    this.disposeNav();
    // 批 4：退订笔盒偏好。不退订的症状不是崩溃，而是"关掉的阅读页仍然在
    // 改已卸载的 DOM"—— 表现为切几本书之后工具栏上的笔盒图标开始乱闪。
    if (this.inkUnsub) {
      this.inkUnsub();
      this.inkUnsub = null;
    }
    // 批 6-⑥：笔盒"点外面收起来"的监听挂在 document / window 上，DOM 移除带不走它。
    if (this.inkBoxOutsideOff) {
      this.inkBoxOutsideOff();
      this.inkBoxOutsideOff = null;
    }
    // 撤销"切后台补存"的登记：不撤的话，离开阅读页后切后台还会打向已拆的页面
    // （回调里 `this.docPath` 还在、但 DOM 已空，量出来的位置是错的）。
    if (this.backgroundFlusher) {
      unregisterPosFlusher(this.backgroundFlusher);
      this.backgroundFlusher = null;
    }
    // ★ B 步：撤销"全局圈选落回本书"的登记，并把还在等卡的那几条丢掉。
    //   不丢的话，离开这本书之后卡片才落库，那条待定的痕迹会被绑到**新的一本**上
    //   （几何是旧书的，画出来就在错误的页上）。
    if (this.traceTarget) {
      unregisterTraceTarget(this.traceTarget);
      this.traceTarget = null;
    }
    dropAllPending(t('reader.unmount.01'));
    if (this.tipTimer !== null) {
      window.clearTimeout(this.tipTimer);
      this.tipTimer = null;
    }
    // 2026-10-22：`resizeHandler` 已随 `applyLayout` 一起删（没有布局要重判了）。
    // 浮层卡要显式关：它挂在 `this.el` 上、但 Esc 监听挂在 `document` 上 ——
    // `Router` 清空 `#app-content` 拿得走 DOM，拿不走那个监听。
    closeFloatCard(this.el);
    this.float = null;
    // 溯源高亮的摘除计时器必须清：留着它，回调会在 DOM 已被拆掉后去 `classList.remove`
    // （元素已脱离文档、不报错，但计时器会一直吊着）。
    for (const tid of this.hitTimers) clearTimeout(tid);
    this.hitTimers = [];
    // 懒加载的观察器必须拆：卸载后它的回调仍会触发，往已拆的 DOM 里插图不报错，
    // 只会静静漏内存（与本函数里其它计时器同一条纪律）。
    this.lazy?.dispose();
    this.lazy = null;
    // ── 2026-11-19（master「PPT 每次打开都要渲染」）：成品页的按页懒读也要收 ──
    // 它手里同样握着一个 `IntersectionObserver` 和一份"这次打开里取过的图"。
    // 不收 ⇒ ①离开阅读页后观察器回调仍会往已拆的页盒里塞内容；②那些图的
    // data URL 会一直挂在内存里，恰好是 master 明确说过的"不要常驻缓存"。
    if (this.docPath) disposeProductLazy(this.docPath);
    // 手写层：每层的 `ResizeObserver` 与指针监听都要断（它们**不随 DOM 移除自动断**，
    // 与 `lazy.dispose` 完全同一条纪律）。
    for (const l of this.inkLayers) l.dispose();
    this.inkLayers = [];
    // ── 批 9（2026-11-15）：文本框层与浮层基座 ─────────────────────────────
    // 顺序：先拆文本框层（它会关掉自己那个"点外面收编辑"的 document 监听、
    // 落盘未保存的内容），再拆基座（基座只摘自己的 scroll/resize 监听）。
    // 反过来的话 `textboxes.destroy()` 里的 `overlay.detach` 会打在一个
    // 已经 destroy 的基座上 —— 目前不报错，但那是运气，不是设计。
    this.textboxes?.destroy();
    this.textboxes = null;
    // 批 9 · 阶段 3：图片层同一条纪律 —— 它自己也持有 data URL 缓存与
    // 隐藏的 `<input type="file">`（挂在 `document.body` 上，不随页面 DOM 消失）。
    this.images?.destroy();
    this.images = null;
    // 批 10 · 阶段 4：钉点层同一条纪律 —— 它有长按计时器、document 级
    // `contextmenu` / `click` 与一张挂在 body 上的卡片；不拆会留下幽灵计时器，
    // 在下一次进阅读页时对着已摘掉的 DOM 干活。
    this.pins?.destroy();
    this.pins = null;
    this.overlay?.destroy();
    this.overlay = null;
    this.textboxBtn = null;
    this.imageBtn = null;
    this.pinBtn = null;
    // `Ctrl+Z` 是**挂在 document 上**的监听：`Router` 清空 `#app-content` 清不掉它，
    // 不清就会在下一个阅读页上重复撤销。
    if (this.inkKeyHandler) {
      document.removeEventListener('keydown', this.inkKeyHandler);
      this.inkKeyHandler = null;
    }
    // 查看态点圈的 `click` 同理（批 6-③）—— 不摘的话，读完这本书之后
    // 在任何页面上点一下都会去问一遍已经拆掉的手写层。
    if (this.regionClickHandler) {
      document.removeEventListener('click', this.regionClickHandler);
      this.regionClickHandler = null;
    }
    // 批 9：取消文本框选中的 click 监听（同上）。
    if (this.textboxClickHandler) {
      document.removeEventListener('click', this.textboxClickHandler);
      this.textboxClickHandler = null;
    }
    // 2026-11-18：右键痕迹 → 「删除圈选」的 `contextmenu` 监听（同上）。
    // ⚠ 不摘的后果比 click 那条更隐蔽：离开阅读页后，右键任何东西都可能
    //   触发一次"找痕迹"的几何扫描（虽然找不到就 return，但纯属白干）。
    if (this.regionContextHandler) {
      document.removeEventListener('contextmenu', this.regionContextHandler);
      this.regionContextHandler = null;
    }
    // 2026-11-19：悬停变手形那三个监听的退订 + 把光标复原。
    // 光标必须显式复原：否则离开阅读页时手形会留在光标上，而这时屏幕上已经没有痕迹了。
    if (this.traceHoverRaf) {
      window.cancelAnimationFrame(this.traceHoverRaf);
      this.traceHoverRaf = 0;
    }
    this.setTraceHover(false);
    if (this.regionHoverHandler) {
      document.removeEventListener('pointermove', this.regionHoverHandler);
      this.regionHoverHandler = null;
    }
    if (this.regionHoverScrollHandler) {
      document.removeEventListener('scroll', this.regionHoverScrollHandler, { capture: true });
      this.regionHoverScrollHandler = null;
    }
    if (this.regionHoverLeaveHandler) {
      document.removeEventListener('pointerleave', this.regionHoverLeaveHandler);
      this.regionHoverLeaveHandler = null;
    }
    // 2026-11-18：「显示圈选」偏好的订阅必须退订（同 inkUnsub 纪律）。
    // 不退订的后果不是崩溃，而是关掉的阅读页仍会去改已卸载的 canvas
    // （`applyRegionsPref` 里 `inkLayers` 已清空 ⇒ 目前不炸，但那是运气）。
    // 顺带把挂起的写盘落下去：用户刚按完按钮就换书，那次修改不能丢。
    if (this.annotUnsub) {
      this.annotUnsub();
      this.annotUnsub = null;
    }
    flushAnnotPrefs();
    // 批 7：左段溢出观察器要断（它与上面几个同一条纪律 —— `ResizeObserver`
    // 不随 DOM 移除自动断，会一直盯着一个已经摘下来的节点）。
    this.railObserver?.disconnect();
    this.railObserver = null;
    this.railScroll = null;
    this.railRow = null;
    this.colorGroup = null;
    this.sizeGroup = null;
    this.immersiveBtn = null;
    // 批 7：全屏模块的订阅也要退。**必须先摘订阅再 dispose** ——
    // `dispose()` 在沉浸态里会把窗口还原成普通大小，那次还原会回调变更通知，
    // 而通知里写的是 `this.immersiveBtn`（上面刚清成 null），不摘就会在
    // 「关掉阅读页」这一步抛一个空引用。
    onImmersiveChange(null);
    void disposeImmersive().catch((e) => {
      log(`[ui:reader] 退出沉浸失败：${String(e)}`);
    });
    // 9e（T22）：`shown` 已删 —— `inFlight` 是实例级瞬态，随实例一起消失，
    // 稳态判定（落盘 lassos 扫描）在重进后由 `load(page)` 重新灌入，无需清理。
  }
}

// ★ 2026-11-18「一模一样」批次：`sourceNote`（"复用记忆库 / 本次新生成"那行文案）**已删除**。
//   它服务的 `tags` 行与卡下方那一行只存在于旧的简化卡（`.study-card`）。
//   现在书里的卡就是卡片区那张卡：来源信息由卡片文件的 `origin` 字段经 `typeBadge()`,
//   以「圈选卡 / 术语卡…」的小字挂在卡头 —— 那才是**同一处**真相。
//   若要再显示"这张卡是不是复用来的"，必须加在卡片区那套组件里，不要在书店另起一行。

/** 取路径末段（Windows 与 POSIX 分隔符都认），用作标题。 */
function baseName(p: string): string {
  const parts = p.split(/[\\/]/);
  return parts[parts.length - 1] || p;
}
