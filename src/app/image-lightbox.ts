// 图片预览弹层（共享组件）
//
// 两处要用同一份：悬浮会话窗口里的**圈选截图**、卡片详情里的**圈选截图**。
// 抽出来的理由与 CardDetail 一样 —— 不产生第二套「点开看图」的实现。
//
// ── 为什么样式写在 JS 里而不是 CSS 文件 ──────────────────────────────────
// 悬浮窗（`panel.html`）的样式是**内联 `<style>`**，主窗（`index.html`）用的是
// `src/styles.css` —— 两个窗口没有共享样式表。把这几行内联进组件，
// 两个窗口都能用，且不需要为了一个弹层去改 19 万字节的 styles.css。
//
// ── 复制为什么走 Rust 而不是 `navigator.clipboard` ──────────────────────
// WebView2 的 `ClipboardItem` 写图片**依赖页面焦点与权限**：悬浮窗失去焦点
// （用户点回文档）就失败，而且失败是**静默**的 —— 用户以为复制成功了。
// `copy_image_to_clipboard` 在 Rust 侧写系统剪贴板（CF_DIB），不依赖焦点。

import { invoke } from "@tauri-apps/api/core";
import { log } from "./log";
import { isAndroidSync, warmPlatform } from "./platform";
import { t } from './locale';

let overlay: HTMLDivElement | null = null;
let styled = false;

// ── 2026-10-22（平板适配）：「复制图片」在平板上**根本没有实现** ──────────────
// 后端 `copy_image_to_clipboard` 的非 Windows 分支直接返回
// `Err("当前平台暂不支持复制图片")`（`src-tauri/src/clipboard_img.rs`），
// 所以这颗按钮在平板上点一次只会变「复制失败」—— 那是长在界面上的假按钮。
//
// 按纪律「做不到的不要留假按钮」⇒ 平板上**不画这颗按钮**，只留「关闭」。
// 桌面行为一个字不变（仍然是 Rust 写系统剪贴板）。
//
// ⚠ 判定走 `platform.ts` 的唯一实现（`isAndroidSync()`），不在这里抄 UA。
//   `warmPlatform()` 让探针尽早发出 —— 否则第一次打开预览时可能还没探到，
//   会按桌面画出一颗"下一秒点就报复制失败"的按钮。
warmPlatform();

const STYLE_ID = "kmp-image-lightbox-style";

function ensureStyle(): void {
  if (styled) return;
  styled = true;
  if (document.getElementById(STYLE_ID)) return;
  const st = document.createElement("style");
  st.id = STYLE_ID;
  st.textContent = `
.img-lb{position:fixed;inset:0;z-index:2147483000;background:rgba(12,14,18,.82);
  display:flex;align-items:center;justify-content:center;padding:28px;box-sizing:border-box;
  backdrop-filter:blur(3px);animation:kmpLbIn .12s ease-out}
@keyframes kmpLbIn{from{opacity:0}to{opacity:1}}
.img-lb__img{max-width:100%;max-height:calc(100% - 56px);object-fit:contain;
  border-radius:8px;box-shadow:0 18px 60px rgba(0,0,0,.55);background:#fff;
  -webkit-user-select:none;user-select:none}
.img-lb__bar{position:absolute;top:12px;right:12px;display:flex;gap:8px}
.img-lb__btn{appearance:none;border:1px solid rgba(255,255,255,.28);
  background:rgba(28,32,40,.82);color:#fff;font:inherit;font-size:13px;
  padding:7px 14px;border-radius:999px;cursor:pointer;min-height:32px}
.img-lb__btn:hover{background:rgba(48,54,66,.95)}
.img-lb__btn:focus-visible{outline:2px solid #7cc4ff;outline-offset:2px}
.img-lb__btn[disabled]{opacity:.6;cursor:default}
`;
  document.head.appendChild(st);
}

function closeLightbox(): void {
  overlay?.remove();
  overlay = null;
}

/**
 * 打开图片预览。
 *
 * @param src  `data:` URL 或普通 URL（两者 CSP 都放行：`img-src 'self' data:`）
 * @param alt  读屏用的别名
 */
export function openImageLightbox(src: string, alt = t('lightbox.openImageLightbox.01')): void {
  if (!src) return;
  ensureStyle();
  closeLightbox();

  const wrap = document.createElement("div");
  wrap.className = "img-lb";
  wrap.setAttribute("role", "dialog");
  wrap.setAttribute("aria-modal", "true");
  wrap.setAttribute("aria-label", t('lightbox.openImageLightbox.02', { alt: alt }));

  const img = document.createElement("img");
  img.className = "img-lb__img";
  img.src = src;
  img.alt = alt;
  wrap.appendChild(img);

  const bar = document.createElement("div");
  bar.className = "img-lb__bar";

  // 平板上不画「复制图片」（后端无实现，见文件头的说明）；桌面照旧画。
  if (!isAndroidSync()) {
    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "img-lb__btn";
    copyBtn.textContent = t('lightbox.openImageLightbox.03');
    copyBtn.addEventListener("click", () => {
      if (copyBtn.disabled) return;
      copyBtn.disabled = true;
      const label = copyBtn.textContent ?? t('lightbox.label.01');
      // 「复制成功」必须是**真的调用成功**才说，不许先改成成功再兜底（§N.「不许编造」）。
      void invoke("copy_image_to_clipboard", { dataUrl: src }).then(
        () => {
          copyBtn.textContent = t('lightbox.openImageLightbox.04');
          window.setTimeout(() => {
            copyBtn.textContent = label;
            copyBtn.disabled = false;
          }, 1200);
        },
        (e) => {
          log(`[lightbox] 复制图片失败: ${String(e)}`);
          copyBtn.textContent = t('lightbox.openImageLightbox.05');
          window.setTimeout(() => {
            copyBtn.textContent = label;
            copyBtn.disabled = false;
          }, 1600);
        }
      );
    });
    bar.appendChild(copyBtn);
  }

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "img-lb__btn";
  closeBtn.textContent = t('lightbox.openImageLightbox.06');
  closeBtn.addEventListener("click", closeLightbox);

  bar.appendChild(closeBtn);
  wrap.appendChild(bar);

  // 点背景关闭，点图本身不关（放大看细节时不要误关）
  wrap.addEventListener("click", (e) => {
    if (e.target === wrap) closeLightbox();
  });
  wrap.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeLightbox();
    }
  });

  overlay = wrap;
  document.body.appendChild(wrap);
  // 打开后把焦点给「关闭」：键盘用户要能 Tab 到「复制」也能一键退出
  closeBtn.focus();
}

/** 给一个 `<img>` 挂上「点开预览」行为（面板截图与卡片截图共用）。 */
export function bindImagePreview(img: HTMLImageElement, alt = img.alt || t('lightbox.bindImagePreview.01')): void {
  img.style.cursor = "zoom-in";
  img.tabIndex = 0;
  img.setAttribute("role", "button");
  if (!img.getAttribute("aria-label")) img.setAttribute("aria-label", t('lightbox.bindImagePreview.02', { alt: alt }));
  const open = () => openImageLightbox(img.src, alt);
  img.addEventListener("click", open);
  img.addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      open();
    }
  });
}
