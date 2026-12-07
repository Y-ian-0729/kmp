//! 把一张图片放进系统剪贴板（Windows / CF_DIB）。
//!
//! ── 为什么不用现成的 ────────────────────────────────────────────────────
//! 前端 `navigator.clipboard.write()`（`ClipboardItem` 带 `image/png`）在 WebView2 里
//! **依赖焦点与权限**：悬浮窗是 `focusable` 且常驻置顶，用户点完「复制」切走窗口就失败；
//! 而且失败是静默的 —— 用户会以为复制成功了。剪贴板是**系统能力**，放在 Rust 侧最稳：
//! 不依赖页面焦点、不依赖 CSP、也不需要新增 npm 包。
//!
//! ── 为什么自己拼 DIB 而不是加 `arboard` ──────────────────────────────────
//! `arboard` 会在依赖图里新增 3 个 crate（`clipboard-win` 等），而本机 `windows-sys`
//! **本来就是直接依赖**，剪贴板 API（`Win32_System_DataExchange`）与全局内存
//! （`Win32_System_Memory`）只是两个 feature 开关 ⇒ 零新依赖、零 lock churn。
//!
//! ── 约定：写 **CF_DIB**（不写 CF_BITMAP / CF_DIBV5）──────────────────────
//! CF_DIB 是「裸 BITMAPINFOHEADER + 像素」，不带 BMP 文件头，是各软件（微信、Word、
//! 截图工具）兼容面最广的一种。像素 **32 位 BGRA、自下而上**（DIB 的原生方向）。
//! 剪贴板里有 DIB 时，系统/软件会自己完成透明与缩放，不需要我们做。
//!
//! ⚠ 所有权：`SetClipboardData` 成功后，裸块归**系统**所有，**绝不能**再 `GlobalFree`
//!   （那会把剪贴板里的内容当场弄坏）；只有失败路径才释放。

#[cfg(windows)]
fn copy_png_bytes(bytes: &[u8]) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::System::Ole::CF_DIB;

    let img = image::load_from_memory(bytes).map_err(|e| format!("图片解码失败: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as i32, rgba.height() as i32);
    if w <= 0 || h <= 0 {
        return Err("图片尺寸无效".into());
    }
    if w > 30000 || h > 30000 {
        return Err(format!("图片太大（{w}x{h}）"));
    }

    const HDR: usize = 40; // BITMAPINFOHEADER
    let stride = (w as usize) * 4;
    let total = HDR + stride * (h as usize);

    // 头 + 像素一次性装进同一块全局内存（CF_DIB 就是这么约定的）
    let mut buf = vec![0u8; total];
    let put_i32 = |b: &mut [u8], off: usize, v: i32| b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    let put_u16 = |b: &mut [u8], off: usize, v: u16| b[off..off + 2].copy_from_slice(&v.to_le_bytes());
    put_i32(&mut buf, 0, HDR as i32); // biSize
    put_i32(&mut buf, 4, w); // biWidth
    put_i32(&mut buf, 8, h); // biHeight（正数 = 自下而上）
    put_u16(&mut buf, 12, 1); // biPlanes
    put_u16(&mut buf, 14, 32); // biBitCount
    put_i32(&mut buf, 16, 0); // biCompression = BI_RGB
    put_i32(&mut buf, 20, 0); // biSizeImage（BI_RGB 可写 0）
    // 24..40 保持 0：像素密度 / 调色板 / 重要色数

    for y in 0..h as usize {
        let src_row = y; // RGBA 是自上而下
        let dst_row = (h as usize) - 1 - y; // DIB 是自下而上
        for x in 0..w as usize {
            let s = (src_row * (w as usize) + x) * 4;
            let d = HDR + dst_row * stride + x * 4;
            buf[d] = rgba.as_raw()[s + 2]; // B
            buf[d + 1] = rgba.as_raw()[s + 1]; // G
            buf[d + 2] = rgba.as_raw()[s]; // R
            buf[d + 3] = rgba.as_raw()[s + 3]; // A
        }
    }

    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, total);
        if hmem.is_null() {
            return Err("分配剪贴板内存失败".into());
        }
        let dst = GlobalLock(hmem);
        if dst.is_null() {
            GlobalFree(hmem);
            return Err("锁定剪贴板内存失败".into());
        }
        std::ptr::copy_nonoverlapping(buf.as_ptr(), dst as *mut u8, total);
        GlobalUnlock(hmem);

        if OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(hmem);
            return Err("打开剪贴板失败（可能被其他程序占用，请稍后重试）".into());
        }
        // 清空失败也要继续尝试；真正的判据是 SetClipboardData 的返回值
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_DIB as u32, hmem);
        let _ = CloseClipboard();
        if ok.is_null() {
            // 注意：SetClipboardData 失败时所有权仍在我们这边
            GlobalFree(hmem);
            return Err("写入剪贴板失败".into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn copy_png_bytes(_bytes: &[u8]) -> Result<(), String> {
    Err("当前平台暂不支持复制图片".into())
}

/// 把一段**文本**放进系统剪贴板（Windows / CF_UNICODETEXT）。
///
/// 为什么不能继续用前端的 `navigator.clipboard.writeText()`：和本文件开头写的
/// 是同一个坑 —— 悬浮面板是可失焦的常驻置顶窗口，`writeText` 依赖**文档焦点**
/// 与权限；用户点完「导出对照」如果先切走了窗口，或者面板此刻没拿到焦点，
/// 就会抛 `NotAllowedError`。实测（2026-12-08）就是这个现象：按钮点了、
/// 提示「复制失败，系统没让写剪贴板」，而同样的内容用系统剪贴板命令写就成功。
///
/// 只处理文本，不碰图片路径；`CF_UNICODETEXT` 要求 UTF-16 且**以 NUL 结尾**，
/// 长度按字节算（含结尾 NUL），这两点写错就会得到一串乱码或被截断。
#[cfg(windows)]
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    // UTF-16 编码 + 结尾 NUL。`encode_utf16` 不会给结尾 NUL，要自己补。
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.push(0);
    let bytes = units.len() * std::mem::size_of::<u16>();

    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if hmem.is_null() {
            return Err("分配剪贴板内存失败".into());
        }
        let dst = GlobalLock(hmem);
        if dst.is_null() {
            GlobalFree(hmem);
            return Err("锁定剪贴板内存失败".into());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr() as *const u8, dst as *mut u8, bytes);
        GlobalUnlock(hmem);

        if OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(hmem);
            return Err("打开剪贴板失败（可能被其他程序占用，请稍后重试）".into());
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_UNICODETEXT as u32, hmem);
        let _ = CloseClipboard();
        if ok.is_null() {
            // 失败时所有权仍在我们这边（与图片那条路径同一约定）
            GlobalFree(hmem);
            return Err("写入剪贴板失败".into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy_text_to_clipboard(_text: &str) -> Result<(), String> {
    Err("当前平台暂不支持复制文本".into())
}

#[tauri::command]
pub fn copy_text(text: String) -> Result<(), String> {
    if text.is_empty() {
        return Err("没有可复制的内容".into());
    }
    copy_text_to_clipboard(&text)?;
    crate::log(&format!("[CLIPBOARD] 文本已写入剪贴板 chars={}", text.chars().count()));
    Ok(())
}

/// 入参是 `data:image/png;base64,…`（前端从 `selection_screenshot` /
/// `card_asset_data_url` 拿到的就是这种串，直接透传，不用再管文件路径）。
#[tauri::command]
pub fn copy_image_to_clipboard(data_url: String) -> Result<(), String> {
    use base64::Engine as _;
    let s = data_url.trim();
    let comma = s
        .find(',')
        .ok_or_else(|| "图片数据格式不对（缺少 base64 部分）".to_string())?;
    let head = &s[..comma];
    if !head.starts_with("data:image/") {
        return Err("只支持复制图片".into());
    }
    let b64: String = s[comma + 1..].chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.as_bytes())
        .map_err(|e| format!("图片数据解码失败: {e}"))?;
    if bytes.is_empty() {
        return Err("图片数据是空的".into());
    }
    copy_png_bytes(&bytes)?;
    crate::log(&format!("[CLIPBOARD] 图片已写入剪贴板 bytes={}", bytes.len()));
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// 1×1 PNG 的 data URL 必须能被成功写入剪贴板。
    ///
    /// ⚠ 这条测试会**真的动系统剪贴板**（把用户剪贴板内容顶掉）。所以只在
    /// `KMP_CLIPBOARD_TEST=1` 时跑 —— 默认跳过，避免日常 `cargo test` 打断用户。
    #[test]
    fn copy_image_to_clipboard_writes_dib() {
        if std::env::var("KMP_CLIPBOARD_TEST").ok().as_deref() != Some("1") {
            return;
        }
        // 用 image 现编一张 1×1 的 PNG：手写字面量会写错长度，而且测的不该是字节数组。
        let mut png: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([255, 0, 0, 255]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("编码测试 PNG");
        use base64::Engine as _;
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&png)
        );
        copy_image_to_clipboard(url).expect("写剪贴板应当成功");
    }

    /// 非图片 / 空数据必须被拒绝（防「点了复制什么也没发生」）。
    #[test]
    fn rejects_non_image_payload() {
        assert!(copy_image_to_clipboard("data:text/plain;base64,aGk=".into()).is_err());
        assert!(copy_image_to_clipboard("oops".into()).is_err());
        assert!(copy_image_to_clipboard("data:image/png;base64,".into()).is_err());
    }
}
