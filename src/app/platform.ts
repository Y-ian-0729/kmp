// KMP app · 运行平台判定（**唯一实现**）
//
// ── 为什么要有这个文件 ─────────────────────────────────────────────────────
// 平台结论此前在 `pages/Settings.ts` 里**自己抄了一份**（模块级 `platformIsAndroid`）。
// 现在 TopBar（徽章文案）与设置页（快捷键区块）都要用它 ⇒ 若各抄一份，两处迟早分叉：
// 症状是「设置页已经说清平板没有全局热键，顶栏却还写着『圈选就绪 · 长按 Alt+`』」
// 这种**同屏自相矛盾**。⇒ 收敛到这里一份，谁要谁 import。
//
// ── 判据为什么是后端 `platform_info()` 而不是 UA ──────────────────────────
// UA 会变、可改（`Settings.ts` 的既有注释已写明这条纪律）。`platform_info()` 返回的是
// **编译期 `cfg!`**（`lib.rs`），是"这个二进制到底为哪个平台编的"的事实来源。
//
// ── 为什么要缓存 ──────────────────────────────────────────────────────────
// 徽章在 `renderTopBar()` 里就要决定文案，而那是**同步**函数；`invoke` 是异步的。
// 缓存成 Promise ⇒ 同一进程只探一次，且谁都可以 await 同一份结论。
//
// ⚠ 失败按**桌面**处理：桌面是默认形态，误判成平板会改错文案/多灰掉控件，
//   误判成桌面只是保持改动前的行为（不会更糟）。

import { invoke } from '@tauri-apps/api/core';

/** 平台结论（`android=true` 表示这是 Android 平板构建）。 */
export interface PlatformInfo {
  android: boolean;
  desktop: boolean;
  os: string;
}

const DESKTOP: PlatformInfo = { android: false, desktop: true, os: 'unknown' };

/** 已探到的结论（供 `platformNow()` 同步读）。 */
let resolved: PlatformInfo | null = null;

/** 探一次，全进程复用（**不要**在别处再 invoke 一遍）。 */
let inflight: Promise<PlatformInfo> | null = null;

export function getPlatform(): Promise<PlatformInfo> {
  if (!inflight) {
    inflight = invoke<Partial<PlatformInfo>>('platform_info')
      .then((p) => {
        resolved = {
          android: p?.android === true,
          desktop: p?.desktop === true,
          os: typeof p?.os === 'string' ? p.os : 'unknown',
        };
        return resolved;
      })
      .catch((e) => {
        // 取不到**必须留痕**：静默回落会让"平台上判错了"永远查不出来。
        console.error('[platform] platform_info 失败，按桌面处理:', e);
        resolved = DESKTOP;
        return DESKTOP;
      });
  }
  return inflight;
}

/**
 * 同步读**已缓存**的结论；还没探到 ⇒ null。
 *
 * 调用方（同步渲染路径）据此决定要不要"先按桌面画、探到再纠正"——
 * 这与 `Settings.ts` 原先"先定平台再渲染字段"是同一个纪律的两个面：
 * **不能**在平台未知时就断言一个平板专属结论。
 */
export function platformNow(): PlatformInfo | null {
  return resolved;
}

/**
 * 同步读「当前是不是平板」——**还没探到 ⇒ false（按桌面处理）**。
 *
 * 这是给**同步渲染路径**判断「这颗按钮在平板上该不该画」用的糖：
 * 与 `platformNow()` 的区别只有一处 —— 调用方不必再写一遍 `now ? now.android : false`
 * 的三元，也不必自己缓存一次探针结果（那等于又抄了一份平台判定）。
 *
 * ⚠ 想让它尽早有值，就在模块顶部调一次 `warmPlatform()`（见 `image-lightbox.ts`）。
 * ⚠ 语义仍是「平台未知按桌面」：未知时返回 false，宁可在平板上多显示一帧，
 *   也不要因为一次异步没回来就把桌面用户能用的按钮藏掉。
 */
export function isAndroidSync(): boolean {
  return resolved?.android === true;
}

/** 主动预热（可选；不调也不影响正确性，只是让同步读更早拿到值）。 */
export function warmPlatform(): void {
  void getPlatform();
}
