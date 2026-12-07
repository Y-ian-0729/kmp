// KMP 学习区 · 图片渲染器（批3）
//
// 「原文即界面」在图片/扫描件上的落点：**显示原图本身**，不缩放成缩略图、
// 不裁切、不加水印。批4 的热区会叠在这张图上（`position:relative` 的容器 + 绝对定位热区）。
//
// ⚠ 本文件唯一的关键决定：为什么用 **data: URL** 而不是 `URL.createObjectURL`
//   本项目 CSP 是 `img-src 'self' data:` —— **`blob:` 不在其中**。
//   `createObjectURL` 产出 `blob:`，会被 CSP **静默**拦掉（不抛错，图片就是不显示）。
//   而 `convertFileSrc`（Tauri 的 asset 协议）指向 `http://asset.localhost`，
//   同样不在 `img-src` 里 —— 且放开它要改 CSP，本批明令不许动 CSP。
//   ⇒ 只剩 `data:` 一条路。代价是 base64 让字节膨胀约 1/3，对单张图片可接受。
//
// ⚠ 图片没有文字层 ⇒ `text` 恒为空串，判据1（片段命中率）对图片不适用，
//   由判据4 的 `imgOk`（原图是否真的解码出像素）覆盖。

import { t } from '../../locale';

export interface ImageRenderOutcome {
  /** 恒为 `""`（见文件头：图片没有文字层） */
  text: string;
  /** 原图是否真的解码出像素（`naturalWidth > 0`）。这是判据4 对图片的"非空"判据。 */
  imgOk: boolean;
  /** 嗅探出的 MIME（写进交付证据，便于解释"为什么这张图不显示"） */
  mime: string;
}

/**
 * 从**魔数**嗅探图片 MIME，而不是从文件扩展名。
 *
 * 为什么不信扩展名：`study_doc_bytes` 只给字节，不给扩展名；
 * 而扩展名本来也不可信（`.png` 里装 JPEG 是常见事）。
 * 浏览器只认字节，这里就按浏览器的方式认。
 */
export function sniffImageMime(bytes: ArrayBuffer): string {
  const b = new Uint8Array(bytes);
  const at = (i: number) => b[i] ?? -1;
  if (at(0) === 0x89 && at(1) === 0x50 && at(2) === 0x4e && at(3) === 0x47) return "image/png";
  if (at(0) === 0xff && at(1) === 0xd8 && at(2) === 0xff) return "image/jpeg";
  if (at(0) === 0x47 && at(1) === 0x49 && at(2) === 0x46 && at(3) === 0x38) return "image/gif";
  if (at(0) === 0x42 && at(1) === 0x4d) return "image/bmp";
  // RIFF....WEBP
  if (
    at(0) === 0x52 && at(1) === 0x49 && at(2) === 0x46 && at(3) === 0x46 &&
    at(8) === 0x57 && at(9) === 0x45 && at(10) === 0x42 && at(11) === 0x50
  ) {
    return "image/webp";
  }
  // TIFF（小端 II*\0 / 大端 MM\0*）
  if (at(0) === 0x49 && at(1) === 0x49 && at(2) === 0x2a) return "image/tiff";
  if (at(0) === 0x4d && at(1) === 0x4d && at(2) === 0x00 && at(3) === 0x2a) return "image/tiff";
  // 认不出来时退回 PNG —— 不猜具体类型，但至少给浏览器一个能解析的声明。
  // 真正的问题（"这不是一张图"）会在 img 的 error 事件里暴露，而不是被这里掩盖。
  return "image/png";
}

/** ArrayBuffer → base64（分块，避免 `String.fromCharCode(...整块)` 撑爆调用栈）。 */
export function toBase64(bytes: ArrayBuffer): string {
  const view = new Uint8Array(bytes);
  const CHUNK = 0x8000; // 32KB：足够大（少次字符串拼接），又远小于参数个数上限
  let binary = "";
  for (let i = 0; i < view.length; i += CHUNK) {
    binary += String.fromCharCode(...view.subarray(i, i + CHUNK));
  }
  return btoa(binary);
}

export async function renderImage(
  container: HTMLElement,
  bytes: ArrayBuffer,
): Promise<ImageRenderOutcome> {
  const mime = sniffImageMime(bytes);
  const img = document.createElement("img");
  img.className = "study-doc__image";
  // alt 是原文缺失时的替代文本，不是装饰：图片加载失败时用户仍要知道这里本该有张图。
  img.alt = t('imager.renderImage.01');
  img.decoding = "sync";

  const imgOk = await new Promise<boolean>((resolve) => {
    img.addEventListener("load", () => resolve(img.naturalWidth > 0 && img.naturalHeight > 0), {
      once: true,
    });
    img.addEventListener("error", () => resolve(false), { once: true });
    // 先挂监听再设 src —— 反了的话（src 命中缓存时）load 可能在监听前就触发，永远等不到。
    img.src = `data:${mime};base64,${toBase64(bytes)}`;
    container.appendChild(img);
  });

  return { text: container.textContent ?? "", imgOk, mime };
}
