// KMP Windows DPAPI 加密辅助模块（指令六十三）
// 唯一职责：api_key 的加解密。落盘侧（settings.rs 写）与判读侧（judge_lib.rs 读）共用，
// 保证"明文 key 任何时刻都不进 settings.json / 日志 / 回执 / 自检 / 调试输出"。
// 仅本机本用户能解（CryptProtectData 默认 CurrentUser scope + CRYPTPROTECT_UI_FORBIDDEN 禁止 UI 弹窗）。
// 本模块随 judge_lib（lib crate）编译，亦经 kmp_judge::dpapi 暴露给 bin crate 使用。

#[cfg(windows)]
use std::ptr;

#[cfg(windows)]
use windows_sys::Win32::Foundation::LocalFree;
#[cfg(windows)]
use windows_sys::Win32::Security::Cryptography::{
    CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData,
};

/// 用当前 Windows 用户密钥加密明文（DPAPI），返回密文字节。
/// 失败返回 Err（含系统错误码），绝不把明文写进任何错误文本。
#[cfg(windows)]
pub fn dpapi_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let mut out_blob: CRYPT_INTEGER_BLOB = std::mem::zeroed();
        let ok = CryptProtectData(
            &in_blob,
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        );
        if ok == 0 {
            return Err(format!(
                "[DPAPI] CryptProtectData 失败 errno={}",
                std::io::Error::last_os_error()
            ));
        }
        let out = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
        LocalFree(out_blob.pbData as *mut core::ffi::c_void);
        Ok(out)
    }
}

/// 用当前 Windows 用户密钥解密密文（DPAPI），返回明文字节。
/// 解密失败（非本用户/数据损坏）返回 Err → 上层按"未配置"对待。
#[cfg(windows)]
pub fn dpapi_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: cipher.len() as u32,
            pbData: cipher.as_ptr() as *mut u8,
        };
        let mut out_blob: CRYPT_INTEGER_BLOB = std::mem::zeroed();
        let ok = CryptUnprotectData(
            &in_blob,
            ptr::null_mut(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        );
        if ok == 0 {
            return Err(format!(
                "[DPAPI] CryptUnprotectData 失败 errno={}",
                std::io::Error::last_os_error()
            ));
        }
        let out = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
        LocalFree(out_blob.pbData as *mut core::ffi::c_void);
        Ok(out)
    }
}

/// 自检双向验证：encrypt → decrypt == 原文；且密文 != 原文（走了真加密）。
#[cfg(windows)]
pub fn dpapi_selftest() -> Result<bool, String> {
    let plain = b"kmp-dpapi-selftest-plaintext";
    let ct = dpapi_encrypt(plain)?;
    let pt = dpapi_decrypt(&ct)?;
    Ok(pt == plain && ct != plain)
}

// ─────────────────────────────────────────────────────────────
// base64（指令六十三：settings.json 以 base64 密文形态存储 judge_api_key。
// base64 crate 非现有依赖（不加新依赖），此处内置最小实现，仅服务 api_key 密文通道。
// ─────────────────────────────────────────────────────────────

/// base64 编码（标准字母表 + 补齐 ''='），返回 ASCII 字符串。
// ─────────────────────────────────────────────────────────────
// 非 Windows：**可插拔**的加密实现登记表（T12 · 9d-B，2026-09-30）
// ─────────────────────────────────────────────────────────────
//
// 为什么是"登记表"而不是直接在这里写 JNI：
//   拿 Android Context 的正路是 tao 的 `main_android_context()`，而**本 crate 刻意
//   不依赖 tauri**（`judge_selftest`"只编 judge 不编 GUI"就靠这个）⇒ 这里拿不到 JavaVM。
//   于是本文件只保留"登记表"，能 JNI 的实现由**主 crate**（`src/keystore_jni.rs`）
//   在移动端启动时登记进来。
//
// ★ 一条刻意的设计：**未登记 = Err，绝不返回原文**
//   这就是「失败不降级」的实质。配合两个调用点本来就正确的契约 ——
//   `settings.rs:548` 加密失败即 `return Err`（**不写盘**）、
//   `:583` 解密失败即 `None`（当作未配置）—— 只要这里如实返回 Err，
//   就自动得到"宁可报错也不静默降级"。

/// 错误串的固定标记（与 Kotlin 胶水的 `KMP_KEYSTORE_FAIL` 同族；日志/回执按它分流）。
pub const KEYSTORE_ERR_MARKER: &str = "KMP_KEYSTORE_FAIL";

/// 一对加解密函数指针。
///
/// 用函数指针而不是 trait 对象：只有两个函数，且实现**编译期已知**
/// （主 crate 里那对 `#[cfg(target_os = "android")]` 函数），不必上 trait/泛型。
pub struct CipherImpl {
    pub encrypt: fn(&[u8]) -> Result<Vec<u8>, String>,
    pub decrypt: fn(&[u8]) -> Result<Vec<u8>, String>,
}

static IMPL: std::sync::OnceLock<CipherImpl> = std::sync::OnceLock::new();

/// 登记非 Windows 的加解密实现。
///
/// **只允许登记一次**：重复登记返回 Err，而不是静默覆盖 —— 静默覆盖会让
/// "此刻到底在用哪个实现"变成不可知（本项目反复踩的那类缺陷）。
pub fn register_cipher(imp: CipherImpl) -> Result<(), String> {
    IMPL.set(imp).map_err(|_| {
        format!(
            "[{}] 加密实现已登记过，拒绝重复登记（不静默覆盖）",
            KEYSTORE_ERR_MARKER
        )
    })
}

/// 取已登记的实现；未登记 ⇒ **Err**（不是"退回明文"）。
///
/// ⚠ 刻意**不加 `#[cfg(not(windows))]`**：本函数与调用它的 [`cipher_encrypt`] /
///   [`cipher_decrypt`] 都**平台无关**（Windows 上也编、也能被单测覆盖）。
///   真正的平台分叉只有下面那层壳。原因见它们那里的注释。
fn registered() -> Result<&'static CipherImpl, String> {
    IMPL.get().ok_or_else(|| {
        format!(
            "[{}] 未登记加密实现（移动端启动时应由主 crate 的 keystore_jni::register 登记）",
            KEYSTORE_ERR_MARKER
        )
    })
}

/// 走登记表加密。
///
/// **平台无关**是有意的：卡上「未登记即 Err」这条判据要在**桌面层**可判。若把取实现
/// 也 `cfg(not(windows))` 掉，它在 Windows 上根本不编 ⇒ 判据只能"看图说话"。
// ⚠ `CipherImpl` 的 `encrypt`/`decrypt` 是**字段**（函数指针），不是方法 ——
//   所以必须写成 `(impl.encrypt)(..)`；写成 `impl.encrypt(..)` 会被当成方法调用而编译失败。
pub fn cipher_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    (registered()?.encrypt)(plain)
}

/// 走登记表解密（同 [`cipher_encrypt`]）。
pub fn cipher_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
    (registered()?.decrypt)(cipher)
}

// ── 非 Windows 的对外入口（Android / iOS / Linux）─────────────────────────
//
// ⚠ 这两条**不再"原样透传"**（T12 之前是 `Ok(plain.to_vec())` = 等于不加密）。
//   现在：登记了实现就真加密；没登记就**如实报错**。平台分叉只剩这一层转发。
#[cfg(not(windows))]
pub fn dpapi_encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    cipher_encrypt(plain)
}

#[cfg(not(windows))]
pub fn dpapi_decrypt(cipher: &[u8]) -> Result<Vec<u8>, String> {
    cipher_decrypt(cipher)
}

/// 非 Windows 的自检：**真做一次往返**，并要求密文 != 明文。
///
/// 从恒 `Ok(true)` 改成真往返，是因为恒真返回等于没有自检 ——
/// "加密器根本没接上"时它照样绿。未登记 ⇒ Err（与 `dpapi_encrypt` 同口径）。
#[cfg(not(windows))]
pub fn dpapi_selftest() -> Result<bool, String> {
    let plain = b"kmp-keystore-selftest-plaintext";
    let ct = cipher_encrypt(plain)?;
    let pt = cipher_decrypt(&ct)?;
    Ok(pt == plain && ct != plain)
}

pub fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(T[(n >> 6) as usize & 63] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(T[n as usize & 63] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// base64 解码（容忍末尾 = 补齐），失败返回 None。
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// 判断字符串是否属于 base64 字符类（仅字母/数字/+/=，用于自检密文形态断言）。
pub fn is_b64_like(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'=')
        && s.len() % 4 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip() {
        let ok = dpapi_selftest().expect("DPAPI 自检应成功（当前会话用户密钥）");
        assert!(ok, "DPAPI 加解密回环不一致");
    }

    // ── T12 · 9d-B：非 Windows 的登记表 ─────────────────────────────────

    /// 判据「**未登记即 Err**（不降级）」。
    ///
    /// ── 为什么这条能在 **Windows 上**跑 ────────────────────────────────
    /// 卡上明写"桌面层能判的是这条"。但若按最直白的写法（把 `ok_or_else(..)` 直接
    /// 放在 `#[cfg(not(windows))] pub fn dpapi_encrypt` 里），那段代码在 Windows 上
    /// **根本不编** ⇒ 判据只能是"看图说话"。所以本批把"取实现 + 调用"抽成了
    /// **平台无关**的 `registered()` / `cipher_encrypt()` / `cipher_decrypt()`，
    /// 平台分叉只剩一层一行转发。下面测的就是**真实调用路径**。
    ///
    /// 造红法（已做）：把 `registered()` 的 `ok_or_else(..)` 换成"返回一个原样透传的
    /// 实现" ⇒ 下面的 `expect_err` 当场红。
    #[test]
    fn t12_unregistered_cipher_is_err_and_never_returns_plaintext() {
        assert!(
            IMPL.get().is_none(),
            "本用例必须在**未登记**状态下运行（同进程内不应有人先登记过）"
        );

        // ① 未登记 ⇒ Err；且**不是**"原文照抄"，也不回显明文。
        let probe = b"sk-fake-not-a-real-key";
        let e = cipher_encrypt(probe).expect_err("未登记时加密必须报错，而不是返回明文");
        assert!(e.contains(KEYSTORE_ERR_MARKER), "错误串必须含固定标记，实得：{e}");
        assert!(!e.contains("sk-fake"), "错误串不得回显明文，实得：{e}");
        assert!(cipher_decrypt(probe).is_err(), "未登记时解密必须报错");

        // ② 登记一对**可辨认**的替身 ⇒ 必须改走登记的实现（证明读的确实是登记表）。
        fn fake_enc(p: &[u8]) -> Result<Vec<u8>, String> {
            Ok(p.iter().rev().copied().collect())
        }
        fn fake_dec(c: &[u8]) -> Result<Vec<u8>, String> {
            Ok(c.iter().rev().copied().collect())
        }
        register_cipher(CipherImpl { encrypt: fake_enc, decrypt: fake_dec })
            .expect("首次登记应成功");
        let ct = cipher_encrypt(probe).expect("登记后应走登记的实现");
        assert_ne!(ct, probe.to_vec(), "登记后不得再是原文（替身是反转）");
        assert_eq!(cipher_decrypt(&ct).unwrap(), probe.to_vec(), "替身应能往返");

        // ③ 重复登记必须报错（静默覆盖 = "到底在用哪个实现"不可知）。
        assert!(
            register_cipher(CipherImpl { encrypt: fake_enc, decrypt: fake_dec }).is_err(),
            "重复登记必须失败"
        );
    }
}