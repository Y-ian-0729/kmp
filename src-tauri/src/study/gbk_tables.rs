//! GBK / GB18030 严格解码（2026-11-12 格式扩展批；2026-11-12 修复）。
//!
//! 【为什么改了】
//!
//! 初版这里是一张"GB2312 区顺序近似"的伪码表：
//!
//!   ch = 0x4E00 + (b0 - 0xB0) * 94 + (b1 - 0xA1)
//!
//! 它只保证"落在汉字区"，**一个字都不对**。实测六组国标码位全部错位：
//! `中(D6D0)`→妄、`文(CEC4)`→大、`学(D1A7)`→宵、`习(CFB0)`→奄、
//! `微(CEA2)`→她、`积(BBFD)`→刷 ⇒ 用户打开一份 GBK 的 txt 就是一屏正确的
//! 汉字外壳、内容是错的，比一屏 `�` 更难发现。
//!
//! 现在改成用 `encoding_rs::GBK`（WHATWG Encoding Standard 的 gb18030 解码器）
//! 直接解。三个理由：
//!
//!   · `encoding_rs 0.8.35` **早就在本项目的依赖图里**（`pdf-extract 0.12.1`
//!     直接依赖它，见 Cargo.lock）⇒ 声明为直接依赖不新增任何下载/编译负担，
//!     与 `sha1` / `base64` / `jni` 同一手法；
//!   · 它是浏览器内核用的同一份实现，Windows 记事本存的 GBK 文件全都对；
//!   · 它的 `decode_without_bom_handling_and_without_replacement` 恰好就是
//!     `parse::read_text_file` 需要的语义：**要么整份合法解出、要么返回 None**，
//!     不用先解再回头检查 `had_errors`。
//!
//! 覆盖范围（全部走同一张嘴）：GB2312 一级/二级汉字、GBK 扩展区、GB18030
//! 四字节区（生僻字与符号）。四字节区原来是打 `〓` 占位的，现在能还原真字。

/// 严格解码 GBK / GB18030 字节串。
///
/// 返回 `None` 的两种情况（调用方据此判定"这份文件不是 GBK"并回退 UTF-8）：
///   · 出现任一非法字节（含 0x7F 作次字节、孤立高位字节、截断的多字节序列）；
///   · 输入是空串。
///
/// 注意：**纯 ASCII 也会"成功解出"** —— 是否把纯 ASCII 认成 GBK 由调用方
/// 决定（`parse::decode_gb18030_strict` 要求至少一个非 ASCII 字节）。
pub fn decode_strict(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    encoding_rs::GBK
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|c| c.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 国标码位必须**逐个对上真字** —— 这是初版伪码表最缺的一条自检。
    #[test]
    fn decodes_real_gb2312_code_points() {
        // 中 文 学 习 微 积
        let cases: &[(&[u8], &str)] = &[
            (&[0xD6, 0xD0], "中"),
            (&[0xCE, 0xC4], "文"),
            (&[0xD1, 0xA7], "学"),
            (&[0xCF, 0xB0], "习"),
            (&[0xCE, 0xA2], "微"),
            (&[0xBB, 0xFD], "积"),
        ];
        for (bytes, want) in cases {
            assert_eq!(
                decode_strict(bytes).as_deref(),
                Some(*want),
                "码位 {bytes:02X?} 应解成「{want}」"
            );
        }
    }

    /// 整句：读进来的就是用户看到的那句话。
    #[test]
    fn decodes_a_whole_sentence() {
        // "中文学习" 的 GBK 字节
        let bytes = [0xD6u8, 0xD0, 0xCE, 0xC4, 0xD1, 0xA7, 0xCF, 0xB0];
        assert_eq!(decode_strict(&bytes).as_deref(), Some("中文学习"));
    }

    /// GBK 扩展区（首字节 0x81..0xAF）里的字也要能还原。
    /// `錒(U+9312)` 的 GBK 码是 0xE9 0xE0 之类，这里用 GB18030 四字节区更稳的样本：
    /// 0x81 0x30 0x81 0x30 = U+0080（四字节线性映射的第一个码位）。
    #[test]
    fn decodes_gb18030_four_byte_range() {
        let got = decode_strict(&[0x81, 0x30, 0x81, 0x30]).expect("四字节区应合法");
        assert_eq!(got.chars().count(), 1);
        assert_eq!(got.chars().next().map(|c| c as u32), Some(0x80));
    }

    /// 非法字节必须整体判负（否则半个文件乱码、半个文件正常，最难查）。
    #[test]
    fn rejects_illegal_bytes() {
        assert_eq!(decode_strict(&[0x81, 0x7F]), None);
        assert_eq!(decode_strict(&[0xFF]), None);
        assert_eq!(decode_strict(&[0xD6]), None); // 截断的双字节
        assert_eq!(decode_strict(&[]), None);
    }
}
