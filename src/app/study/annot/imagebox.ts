// KMP 学习区 · 可拖动 / 缩放 / 旋转的插图（批 9 · 2026-11-15）
//
// 结构与文本框完全同构：`OverlayLayer` 负责"钉在纸上"（滚动/缩放跟随），
// 本文件负责"图本身"（拖动、缩放手柄、旋转手柄、删除）。
//
// ── 四条几何纪律（每一条都是踩过的坑，不要"简化"）────────────────────────
// ① **位置存中心点**（`anchor: 'center'`）。旋转是绕中心转的；若按左上角存，
//    转 90° 之后整张图会被甩到别处（左上角不在旋转中心上，转到旋转半径上了）。
//    顺带的好处：存中心点时，"平移"与"旋转"两件事完全解耦 —— 屏幕上的位移
//    直接加到中心点即可，**不需要做逆旋转**（这是中心点坐标系的性质，
//    不是少写了代码）。
// ② **缩放改 `width/height`，不用 `transform: scale`**。这是项目硬规矩
//    （`zoom.ts:23` 的注释）：`scale` 会让位图按视觉放大而清晰度不跟着变，
//    而且会把 1px 边框一起放大成 3px。唯一允许用 transform 的地方是旋转。
// ③ **缩放时"对角钉死"**。拖右下角要让左上角不动，否则图会一边长大一边
//    飘走（手感像在拽一张湿纸）。因为存的是中心点、宽高从中心两侧一起长，
//    所以必须**同时把中心点按旋转后的方向挪半个增量**。公式见 `bindScale`。
// ④ **旋转用 `atan2` 并且要把角度归一化到 `[-180, 180)`**。不归一化的话
//    跨过 ±180° 会跳一整圈，手感是"转到一半突然翻面"。
//
// ── 为什么图片只存路径、不存字节 ─────────────────────────────────────────
// 见 `annot.rs` 里 `ImageBox` 的注释：批注 JSON 每次改动都要整份重写，
// 塞 2MB 的 base64 进去等于"每挪一下图就要写 2MB 盘"。
// ⇒ 字节落 `study_root()/media/<sha1>.<ext>`（`images::materialize_bytes`
//   按内容寻址，同一张图插两次只占一份），JSON 里只留路径。
//
// ── 显示为什么走 `data:` URL ──────────────────────────────────────────────
// CSP 只允许 `img-src 'self' data:`（`tauri.conf.json:84`），
// `blob:` 与 `file://` 都会被拦。所以用 `study_media_data_url` 把文件读成
// `data:image/png;base64,...` 直接塞给 `<img>`。

import { iconSvg } from '../../icons';
import { studyMediaDataUrl, studyMediaSaveImage } from '../ipc';
import type { AnnotStore, ImageBox } from './annot-store';
import type { OverlayLayer } from './overlay';
import { errText, t } from "../../locale";

/** 新插一张图默认占页宽的比例。 */
const NEW_IMAGE_W = 0.42;

/** 判定"是点击还是拖动"的位移阈值（沿用 `ink-layer.ts` 的 6px）。 */
const DRAG_THRESHOLD_PX = 6;

/** 缩放手柄能拖到的最小/最大宽度（页宽比例）—— 防止拖成 2px 或整页那么大。 */
const MIN_IMAGE_W = 0.05;
const MAX_IMAGE_W = 2.5;

interface MountedPage {
  pageEl: HTMLElement;
  els: Map<string, HTMLElement>;
}

interface DragState {
  pointerId: number;
  startX: number;
  startY: number;
  pageRect: DOMRect;
  box: ImageBox;
  moved: boolean;
  snapshotted: boolean;
}

interface ScaleState extends DragState {
  /** 起始时的宽高比（`h_px / w_px`），缩放过程中保持不变。 */
  aspect: number;
}

interface RotateState {
  pointerId: number;
  /** 中心点在**屏幕**上的坐标（像素）。 */
  cx: number;
  cy: number;
  /** 按下那一刻指针相对中心的方位角（弧度）。 */
  startAngle: number;
  startRot: number;
  moved: boolean;
  snapshotted: boolean;
}

/**
 * 插图层。`Reader` 只跟这几个方法打交道。
 */
export class ImageBoxLayer {
  private readonly pages = new Map<number, MountedPage>();
  private selected: { page: number; id: string } | null = null;
  private destroyed = false;
  /** 文件路径 → data URL。同一张图只读一次盘（同页多份引用也只读一次）。 */
  private readonly urls = new Map<string, string>();
  /** 路径 → 原始宽高比（宽/高）。读图之后才知道，用来算高度。 */
  private readonly aspects = new Map<string, number>();
  private fileInput: HTMLInputElement | null = null;

  constructor(
    private readonly overlay: OverlayLayer,
    private readonly store: AnnotStore,
    /** 保存后回调（刷新撤销按钮）。 */
    private readonly onChanged: () => void,
    /** 一条给用户看的短提示（复用 `Reader.tip`）。 */
    private readonly tip: (text: string) => void,
  ) {}

  /** 挂载一页的图。幂等；页元素换了会重挂锚点（同 `textbox.ts` 的原因）。 */
  async mountPage(pageNo: number, pageEl: HTMLElement): Promise<void> {
    if (this.destroyed) return;
    const existing = this.pages.get(pageNo);
    if (existing) {
      if (existing.pageEl !== pageEl) {
        existing.pageEl = pageEl;
        for (const [id, el] of existing.els) {
          const box = this.store.images(pageNo).find((b) => b.id === id);
          if (box) this.overlay.attach(el, pageEl, this.toOverlay(pageNo, el, box));
        }
        this.overlay.syncNow();
      }
      return;
    }
    const mounted: MountedPage = { pageEl, els: new Map() };
    this.pages.set(pageNo, mounted);
    let boxes: ImageBox[] = [];
    try {
      const p = await this.store.load(pageNo);
      boxes = p.images ?? [];
    } catch {
      // 读不到就当没有图。**不要**弹错：进页面看到一屏红字比没图更糟。
      boxes = [];
    }
    if (this.destroyed || this.pages.get(pageNo) !== mounted) return;
    for (const box of boxes) void this.createEl(pageNo, pageEl, box);
    this.overlay.syncNow();
  }

  /** 卸载一页（`Reader` 目前不用，留给以后懒加载回收）。 */
  unmountPage(pageNo: number): void {
    const m = this.pages.get(pageNo);
    if (!m) return;
    for (const el of m.els.values()) {
      this.overlay.detach(el);
      el.remove();
    }
    m.els.clear();
    this.pages.delete(pageNo);
  }

  /** 清掉并重建全部已挂载页（撤销 / 重置之后调）。 */
  async refreshAll(): Promise<void> {
    if (this.destroyed) return;
    const pageEls = new Map<number, HTMLElement>();
    for (const [no, m] of this.pages) pageEls.set(no, m.pageEl);
    this.selected = null;
    for (const no of Array.from(this.pages.keys())) this.unmountPage(no);
    for (const [no, el] of pageEls) await this.mountPage(no, el);
  }

  /**
   * 弹文件选择框，选完就把图插在**屏幕中心**（落在哪一页由调用方决定）。
   *
   * 用隐藏 `<input type="file">` 而不是 Tauri 的 dialog 插件：项目里没装
   * `plugin-dialog`（`package.json` 确认过），而 `Study.ts:286-303` 已经有
   * 一个可用的隐藏 input 范例，照抄即可，不新增依赖。
   */
  async createFromFile(pageNo: number, pageEl: HTMLElement): Promise<void> {
    if (this.destroyed) return;
    const file = await this.pickFile();
    if (!file) return;

    let dataB64 = '';
    try {
      dataB64 = await readAsDataUrl(file);
    } catch (e) {
      this.tip(t('imagebox.createFromFile.01', { e: errText(e) }));
      return;
    }

    let path = '';
    try {
      path = await studyMediaSaveImage(dataB64);
    } catch (e) {
      // 后端会给出人话原因（太大 / 不是图片 / 写入失败），原样转述。
      this.tip(t('imagebox.createFromFile.02', { e: errText(e) }));
      return;
    }
    if (!path) {
      this.tip(t('imagebox.createFromFile.03'));
      return;
    }

    // 位置：屏幕中心换算成页内比例（与 `textbox.ts` 的 `createAt` 同理）。
    const r = pageEl.getBoundingClientRect();
    let cx = 0.5;
    let cy = 0.5;
    if (r.width > 0 && r.height > 0) {
      cx = (window.innerWidth / 2 - r.left) / r.width;
      cy = (window.innerHeight / 2 - r.top) / r.height;
    }
    const w = NEW_IMAGE_W;
    const x = Math.min(1 - w / 2, Math.max(w / 2, cx));
    const y = Math.min(1, Math.max(0, cy));

    const id = await this.store.addImage(pageNo, { x, y, w, rot: 0, file: path });
    const box = this.store.images(pageNo).find((b) => b.id === id);
    if (!box) {
      this.tip(t('imagebox.createFromFile.04'));
      return;
    }
    let mounted = this.pages.get(pageNo);
    if (!mounted) {
      mounted = { pageEl, els: new Map() };
      this.pages.set(pageNo, mounted);
    }
    await this.createEl(pageNo, pageEl, box);
    this.select(pageNo, id);
    this.onChanged();
    this.tip(t('imagebox.createFromFile.05'));
  }

  /** 把 `Reader` 的全局 Delete 键转给这里。返回 true 表示"我处理了"。 */
  handleDeleteKey(): boolean {
    const sel = this.selected;
    if (!sel) return false;
    void this.remove(sel.page, sel.id);
    return true;
  }

  /** 点空白处 = 取消选中（由 `Reader` 的 document 级 click 调）。 */
  clearSelectionUnlessInside(target: Element | null): void {
    if (!target) return;
    if (target.closest('.kmp-imgbox')) return;
    if (target.closest('.reader__toolrail, .reader__notice')) return;
    if (!this.selected) return;
    const el = this.pages.get(this.selected.page)?.els.get(this.selected.id);
    el?.classList.remove('is-selected');
    this.selected = null;
  }

  /** 拆掉一切（`Reader.unmount` 必须调）。 */
  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    for (const no of Array.from(this.pages.keys())) this.unmountPage(no);
    this.selected = null;
    this.fileInput?.remove();
    this.fileInput = null;
    this.urls.clear();
    this.aspects.clear();
  }

  // ── 内部 ────────────────────────────────────────────────────────────────

  private pickFile(): Promise<File | null> {
    return new Promise((resolve) => {
      if (!this.fileInput) {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = 'image/*';
        input.hidden = true;
        input.style.display = 'none';
        document.body.appendChild(input);
        this.fileInput = input;
      }
      const input = this.fileInput;
      // 每次重新绑 change，避免上一次的回调残留（用 onchange 不用 addEventListener，
      // 天然就是"只留最后一个"）。
      input.onchange = () => {
        const f = input.files && input.files[0] ? input.files[0] : null;
        input.value = ''; // 允许重复选同一个文件
        resolve(f);
      };
      input.click();
    });
  }

  /**
   * 造一个图元素。**异步**：要先读 data URL 与原始宽高才知道高度。
   */
  private async createEl(pageNo: number, pageEl: HTMLElement, box: ImageBox): Promise<HTMLElement> {
    const el = document.createElement('div');
    el.className = 'kmp-imgbox';
    el.dataset.role = 'kmp-image';
    el.dataset.id = box.id;
    el.tabIndex = 0;

    const img = document.createElement('img');
    img.className = 'kmp-imgbox__img';
    img.alt = t('imagebox.createEl.01');
    img.draggable = false;
    el.appendChild(img);

    // 右下角缩放手柄 + 右上角旋转手柄 + 上方小条（换序/删除）。
    const scale = document.createElement('div');
    scale.className = 'kmp-imgbox__handle kmp-imgbox__handle--scale';
    scale.dataset.role = 'kmp-image-scale';
    el.appendChild(scale);

    const rot = document.createElement('div');
    rot.className = 'kmp-imgbox__handle kmp-imgbox__handle--rotate';
    rot.dataset.role = 'kmp-image-rotate';
    rot.dataset.tip = t('imagebox.createEl.02');
    el.appendChild(rot);

    const bar = document.createElement('div');
    bar.className = 'kmp-imgbox__bar';
    const del = document.createElement('button');
    del.type = 'button';
    del.className = 'kmp-imgbox__del';
    del.dataset.tip = t('imagebox.createEl.03');
    del.setAttribute('aria-label', t('imagebox.createEl.04'));
    del.innerHTML = iconSvg('trash');
    del.addEventListener('click', (e) => {
      e.stopPropagation();
      void this.remove(pageNo, box.id);
    });
    bar.appendChild(del);
    el.appendChild(bar);

    // 旋转时显示当前角度（只在拖动中更新文字，不参与布局判断）。
    const deg = document.createElement('span');
    deg.className = 'kmp-imgbox__deg';
    deg.hidden = true;
    el.appendChild(deg);

    const mounted = this.pages.get(pageNo);
    mounted?.els.set(box.id, el);
    // 旋转由 `overlay.place()` 统一写（它是唯一写行内 transform 的地方）——
    // 这里不要再写一遍，否则两处各写一次，改一处就会不一致。
    this.overlay.attach(el, pageEl, this.toOverlay(pageNo, el, box));

    this.bindPointer(el, pageNo, box.id);
    this.bindScale(el, pageNo, box.id, scale);
    this.bindRotate(el, pageNo, box.id, rot);
    el.addEventListener('dblclick', (e) => {
      // 双击图片没有"编辑"这回事，但双击会误触浏览器全选 —— 挡掉。
      e.preventDefault();
      e.stopPropagation();
    });

    // 读图：先给占位高度，读完再按真实宽高比重排（避免"先压扁再弹开"）。
    void this.loadUrl(box.file).then((url) => {
      if (this.destroyed) return;
      if (!url) {
        el.classList.add('is-broken');
        this.tip(t('imagebox.createEl.05'));
        return;
      }
      img.src = url;
      void img.decode?.().catch(() => undefined);
      this.overlay.update(el, this.toOverlay(pageNo, el, box));
    });

    return el;
  }

  /** 把存档里的 `ImageBox` 换算成浮层基座要的比例矩形（补齐高度与锚点）。 */
  private toOverlay(pageNo: number, el: HTMLElement | null, box: ImageBox) {
    // 高度 = 宽 / 宽高比。宽高比优先用**读到的原始尺寸**；
    // 还没读到就用元素上缓存的 `data-aspect`；都没有就按 4:3 撑一下。
    let aspect = this.aspects.get(box.file) ?? 0;
    if (!aspect) {
      const a = el?.dataset.aspect ? Number(el.dataset.aspect) : 0;
      if (a && Number.isFinite(a)) aspect = a;
    }
    if (!aspect || !Number.isFinite(aspect) || aspect <= 0) aspect = 4 / 3;
    const h = (box.w / aspect) * 1; // 宽与高都用"页宽"作单位（见 overlay.place）
    void pageNo;
    return { x: box.x, y: box.y, w: box.w, h, anchor: 'center' as const, rot: box.rot };
  }

  private async loadUrl(file: string): Promise<string | null> {
    const hit = this.urls.get(file);
    if (hit) return hit;
    try {
      const url = await studyMediaDataUrl(file);
      if (!url) return null;
      this.urls.set(file, url);
      // 顺便量一下原始宽高比（用一张临时 img，不挂到 DOM 上）。
      await new Promise<void>((resolve) => {
        const probe = new Image();
        probe.onload = () => {
          if (probe.naturalHeight > 0) {
            this.aspects.set(file, probe.naturalWidth / probe.naturalHeight);
          }
          resolve();
        };
        probe.onerror = () => resolve();
        probe.src = url;
      });
      return url;
    } catch {
      return null;
    }
  }

  private select(pageNo: number, id: string): void {
    if (this.selected && (this.selected.page !== pageNo || this.selected.id !== id)) {
      this.pages.get(this.selected.page)?.els.get(this.selected.id)?.classList.remove('is-selected');
    }
    this.selected = { page: pageNo, id };
    this.pages.get(pageNo)?.els.get(id)?.classList.add('is-selected');
  }

  /**
   * 拖动（平移）。**不需要逆旋转**：位置存的是中心点，而绕中心旋转时
   * 中心的位移与图的朝向无关 —— 屏幕往右挪 10px，中心点就往右挪 10px，
   * 转多少度都一样。这是中心点坐标系的直接好处（见文件头纪律①）。
   */
  private bindPointer(el: HTMLElement, pageNo: number, id: string): void {
    let drag: DragState | null = null;

    el.addEventListener('pointerdown', (e) => {
      if (!e.isPrimary) return;
      // 手柄自己有 pointerdown，别让拖动抢走（手柄会 stopPropagation，双保险）。
      const t = e.target as Element | null;
      if (t?.closest('.kmp-imgbox__handle')) return;
      if (t?.closest('.kmp-imgbox__bar')) return;
      const box = this.store.images(pageNo).find((b) => b.id === id);
      const pageEl = this.pages.get(pageNo)?.pageEl;
      if (!box || !pageEl) return;
      drag = {
        pointerId: e.pointerId,
        startX: e.clientX,
        startY: e.clientY,
        pageRect: pageEl.getBoundingClientRect(),
        box: { ...box },
        moved: false,
        snapshotted: false,
      };
      // 顺序同 `textbox.ts`：先选中、再捕获；捕获包 try/catch
      // （合成事件可能没有可捕获的 pointerId，抛错会把 select 一起吞掉）。
      this.select(pageNo, id);
      try {
        el.setPointerCapture?.(e.pointerId);
      } catch {
        /* 合成事件可能没有可捕获的 pointerId，拖拽照样能用 */
      }
    });

    el.addEventListener('pointermove', (e) => {
      if (!drag || e.pointerId !== drag.pointerId) return;
      const dx = e.clientX - drag.startX;
      const dy = e.clientY - drag.startY;
      if (!drag.moved && Math.abs(dx) < DRAG_THRESHOLD_PX && Math.abs(dy) < DRAG_THRESHOLD_PX) {
        return;
      }
      if (!drag.moved) {
        drag.moved = true;
        el.classList.add('is-dragging');
      }
      if (!drag.snapshotted) {
        this.store.markUndoPoint(pageNo);
        drag.snapshotted = true;
      }
      const r = drag.pageRect;
      const nx = drag.box.x + dx / Math.max(1, r.width);
      const ny = drag.box.y + dy / Math.max(1, r.height);
      const patch = { x: nx, y: ny };
      this.overlay.update(el, this.toOverlay(pageNo, el, { ...drag.box, ...patch }));
      void this.store.updateImage(pageNo, id, patch, { snapshot: false, flush: false });
    });

    const end = (e: PointerEvent) => {
      if (!drag || e.pointerId !== drag.pointerId) return;
      const moved = drag.moved;
      drag = null;
      el.classList.remove('is-dragging');
      try {
        el.releasePointerCapture?.(e.pointerId);
      } catch {
        /* 已经自己释放了 */
      }
      if (moved) void this.store.flushNow(pageNo).then(() => this.onChanged());
    };
    el.addEventListener('pointerup', end);
    el.addEventListener('pointercancel', end);
  }

  /**
   * 右下角缩放：**对角钉死**。
   *
   * 推导（中心点坐标系，`θ` 为当前旋转角）：
   *   图在**自己**的坐标系里，中心是原点，右下角在 `(+w/2, +h/2)`，
   *   要钉死的左上角在 `(-w/2, -h/2)`。
   *   缩放后左上角在 `(-w'/2, -h'/2)`，要让它不动，中心必须补上
   *   `R(θ) · ((w'-w)/2, (h'-h)/2)`（`R` 是把本体系转到屏幕系的旋转）。
   *   不补这一步的现象：图一边变大一边往右下飘，手感像拽一张湿纸。
   */
  private bindScale(el: HTMLElement, pageNo: number, id: string, handle: HTMLElement): void {
    let st: ScaleState | null = null;

    handle.addEventListener('pointerdown', (e) => {
      if (!e.isPrimary) return;
      e.stopPropagation();
      const box = this.store.images(pageNo).find((b) => b.id === id);
      const pageEl = this.pages.get(pageNo)?.pageEl;
      if (!box || !pageEl) return;
      this.select(pageNo, id);
      const aspect = this.aspects.get(box.file) ?? (Number(el.dataset.aspect) || 4 / 3);
      st = {
        pointerId: e.pointerId,
        startX: e.clientX,
        startY: e.clientY,
        pageRect: pageEl.getBoundingClientRect(),
        box: { ...box },
        moved: false,
        snapshotted: false,
        aspect: aspect > 0 ? aspect : 4 / 3,
      };
      try {
        handle.setPointerCapture?.(e.pointerId);
      } catch {
        /* 合成事件可能没有可捕获的 pointerId */
      }
    });

    handle.addEventListener('pointermove', (e) => {
      if (!st || e.pointerId !== st.pointerId) return;
      if (!st.moved) {
        st.moved = true;
        this.store.markUndoPoint(pageNo);
        st.snapshotted = true;
      }
      const dx = e.clientX - st.startX;
      const dy = e.clientY - st.startY;
      const rad = ((st.box.rot ?? 0) * Math.PI) / 180;
      const cos = Math.cos(rad);
      const sin = Math.sin(rad);
      // 把屏幕位移投到图自己的坐标轴上（逆旋转）。
      const localDx = dx * cos + dy * sin;
      // 从中心往右下方向拖 = 宽高各长两倍位移的一半 ⇒ 宽度增量 = localDx。
      const wPx0 = st.box.w * st.pageRect.width;
      const wPx1 = Math.max(
        MIN_IMAGE_W * st.pageRect.width,
        Math.min(MAX_IMAGE_W * st.pageRect.width, wPx0 + localDx),
      );
      const wNew = wPx1 / Math.max(1, st.pageRect.width);
      const dW = wPx1 - wPx0;
      const dH = dW / st.aspect;
      // 中心点补半个增量（旋转到屏幕系）。
      const shiftXScreen = (dW / 2) * cos - (dH / 2) * sin;
      const shiftYScreen = (dW / 2) * sin + (dH / 2) * cos;
      const nx = st.box.x + shiftXScreen / Math.max(1, st.pageRect.width);
      const ny = st.box.y + shiftYScreen / Math.max(1, st.pageRect.height);
      const patch = { x: nx, y: ny, w: wNew };
      el.dataset.aspect = String(st.aspect);
      this.overlay.update(el, this.toOverlay(pageNo, el, { ...st.box, ...patch }));
      void this.store.updateImage(pageNo, id, patch, { snapshot: false, flush: false });
    });

    const end = (e: PointerEvent) => {
      if (!st || e.pointerId !== st.pointerId) return;
      const moved = st.moved;
      st = null;
      try {
        handle.releasePointerCapture?.(e.pointerId);
      } catch {
        /* 已经自己释放了 */
      }
      if (moved) void this.store.flushNow(pageNo).then(() => this.onChanged());
    };
    handle.addEventListener('pointerup', end);
    handle.addEventListener('pointercancel', end);
  }

  /** 右上角旋转：鼠标相对中心的方位角减去按下时的方位角。 */
  private bindRotate(el: HTMLElement, pageNo: number, id: string, handle: HTMLElement): void {
    let st: RotateState | null = null;

    handle.addEventListener('pointerdown', (e) => {
      if (!e.isPrimary) return;
      e.stopPropagation();
      const box = this.store.images(pageNo).find((b) => b.id === id);
      const pageEl = this.pages.get(pageNo)?.pageEl;
      if (!box || !pageEl) return;
      this.select(pageNo, id);
      const r = pageEl.getBoundingClientRect();
      const cx = r.left + box.x * r.width;
      const cy = r.top + box.y * r.height;
      st = {
        pointerId: e.pointerId,
        cx,
        cy,
        startAngle: Math.atan2(e.clientY - cy, e.clientX - cx),
        startRot: box.rot ?? 0,
        moved: false,
        snapshotted: false,
      };
      try {
        handle.setPointerCapture?.(e.pointerId);
      } catch {
        /* 合成事件可能没有可捕获的 pointerId */
      }
    });

    handle.addEventListener('pointermove', (e) => {
      if (!st || e.pointerId !== st.pointerId) return;
      const now = Math.atan2(e.clientY - st.cy, e.clientX - st.cx);
      let deg = st.startRot + ((now - st.startAngle) * 180) / Math.PI;
      // 归一化到 [-180, 180)：不归一化的话跨过 ±180° 会跳一整圈。
      deg = ((((deg + 180) % 360) + 360) % 360) - 180;
      if (!st.moved && Math.abs(deg - st.startRot) < 1) return;
      if (!st.moved) {
        st.moved = true;
        this.store.markUndoPoint(pageNo);
        st.snapshotted = true;
        const d0 = el.querySelector<HTMLElement>('.kmp-imgbox__deg');
        if (d0) d0.hidden = false;
      }
      const box = this.store.images(pageNo).find((b) => b.id === id);
      if (!box) return;
      this.overlay.update(el, this.toOverlay(pageNo, el, { ...box, rot: deg }));
      void this.store.updateImage(pageNo, id, { rot: deg }, { snapshot: false, flush: false });
      // 角度标签：转的时候给个数字，不然用户不知道转了多少度。
      const label = el.querySelector<HTMLElement>('.kmp-imgbox__deg');
      if (label) label.textContent = `${Math.round(deg)}°`;
    });

    const end = (e: PointerEvent) => {
      if (!st || e.pointerId !== st.pointerId) return;
      const moved = st.moved;
      st = null;
      const label = el.querySelector<HTMLElement>('.kmp-imgbox__deg');
      if (label) label.hidden = true;
      try {
        handle.releasePointerCapture?.(e.pointerId);
      } catch {
        /* 已经自己释放了 */
      }
      if (moved) void this.store.flushNow(pageNo).then(() => this.onChanged());
    };
    handle.addEventListener('pointerup', end);
    handle.addEventListener('pointercancel', end);
  }

  private async remove(pageNo: number, id: string): Promise<void> {
    const ok = await this.store.removeImage(pageNo, id);
    if (!ok) {
      this.tip(t('imagebox.remove.01'));
      return;
    }
    const m = this.pages.get(pageNo);
    const el = m?.els.get(id);
    if (el) {
      this.overlay.detach(el);
      el.remove();
      m?.els.delete(id);
    }
    if (this.selected?.id === id) this.selected = null;
    this.onChanged();
    this.tip(t('imagebox.remove.02'));
  }
}

/** 把 File 读成 data URL（`FileReader` 是唯一不依赖后端就能做的路）。 */
function readAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const fr = new FileReader();
    fr.onload = () => resolve(String(fr.result ?? ''));
    fr.onerror = () => reject(fr.error ?? new Error(t('imagebox.readAsDataUrl.01')));
    fr.readAsDataURL(file);
  });
}
