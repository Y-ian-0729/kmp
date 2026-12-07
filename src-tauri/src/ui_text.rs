//! Rust 侧**唯一**的界面文案出口 —— 只放「Rust 自己画、前端拿不到」的那几串字。
//!
//! ── 为什么需要这个模块（而不是让前端来翻）──────────────────────────────
//! 界面上 99% 的文案在 `src/app/i18n/` 的 8 份字典里，由 `t()` 查。但有三处
//! **前端根本碰不到**：
//!   · 系统托盘的三项菜单（`MenuItem::with_id` 建的原生菜单项，不是 DOM）；
//!   · 托盘 tooltip（`TrayIcon::set_tooltip`，悬停时由 Shell 画）；
//!   · 四个窗口的**标题**（`tauri.conf.json` 里写死的明文，Alt+Tab / 任务栏看到的就是它）。
//! 这三处都在 Rust 进程里建成，前端既不能改也收不到事件。所以要么在 Rust 里再存
//! 一份这几个词的译本，要么它们永远是中文。
//!
//! ── 为什么只有这么几个词（不做全量）────────────────────────────────────
//! 全量在 Rust 里复制 8 份字典是**两份真源**，必然漂移（改了一条忘了另一条，
//! 而且没人会发现）。这里只覆盖上面三类**没有前端替代品**的字符串 —— 19 条。
//! 其余任何文案都该走 `src/app/i18n/`。
//!
//! ── 与前端字典的一致性 ────────────────────────────────────────────────
//! 术语取自 `docs/i18n/glossary.md`（记忆库 = 悬浮球 / 会话面板 等条目），
//! 且窗口标题一律以 `KMP` 开头：`kmp_e2e` 的窗口定位是**按标题子串**找的
//! （`src-tauri/src/bin/kmp_e2e.rs` 的 `win::find`），前缀保住 "KMP" 才不会
//! 让任何按 `KMP` 搜的脚本在换语言后扑空。
//!
//! ── 语言码从哪来 ──────────────────────────────────────────────────────
//! **前端传解析后的 `LocaleCode`**（`currentLocale()`），不传 `'system'`。
//! 理由：`'system'` 的解析在前端（`navigator.language` → 8 档闭集），Rust 侧
//! 再实现一遍就得新增 `windows-sys` 的 `Win32_Globalization` feature、还得让
//! 两套解析规则永远一致 —— 那是自找的第二个真源。前端已经算完并把真正生效的
//! 语种传下来，这里只做查表。

/// 语言闭集（与 `settings::LOCALES` 一字不差，顺序也一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    ZhCn,
    En,
    Ja,
    Ko,
    Th,
    De,
    Es,
    Fr,
}

impl Lang {
    /// 从 `settings::LOCALES` 里的字样解析。
    ///
    /// **认不出就落 `ZhCn`**：这是中文应用（`settings::LOCALES` 的第一项就是
    /// `zh-CN`，理由见那里的注释），兜底回中文比兜底回英文更不突兀；而且这条路径
    /// 只在"前端传了个不该出现的串"时才会走到，正常启动永远命中前 8 个分支。
    pub fn parse(code: &str) -> Lang {
        match code {
            "en" => Lang::En,
            "ja" => Lang::Ja,
            "ko" => Lang::Ko,
            "th" => Lang::Th,
            "de" => Lang::De,
            "es" => Lang::Es,
            "fr" => Lang::Fr,
            // "zh-CN" / "system" / 其它一律中文
            _ => Lang::ZhCn,
        }
    }

    /// 托盘菜单：打开卡片。
    pub fn tray_open_cards(self) -> &'static str {
        match self {
            Lang::ZhCn => "打开卡片",
            Lang::En => "Open cards",
            Lang::Ja => "カードを開く",
            Lang::Ko => "카드 열기",
            Lang::Th => "เปิดการ์ด",
            Lang::De => "Karten öffnen",
            Lang::Es => "Abrir tarjetas",
            Lang::Fr => "Ouvrir les fiches",
        }
    }

    /// 托盘菜单：设置。
    pub fn tray_settings(self) -> &'static str {
        match self {
            Lang::ZhCn => "设置",
            Lang::En => "Settings",
            Lang::Ja => "設定",
            Lang::Ko => "설정",
            Lang::Th => "การตั้งค่า",
            Lang::De => "Einstellungen",
            Lang::Es => "Ajustes",
            Lang::Fr => "Paramètres",
        }
    }

    /// 托盘菜单：退出。
    pub fn tray_quit(self) -> &'static str {
        match self {
            Lang::ZhCn => "退出",
            Lang::En => "Quit",
            Lang::Ja => "終了",
            Lang::Ko => "종료",
            Lang::Th => "ออก",
            Lang::De => "Beenden",
            Lang::Es => "Salir",
            Lang::Fr => "Quitter",
        }
    }

    /// 托盘 tooltip 的模板（`{}` 依次是热键、构建 commit）。
    ///
    /// ⚠ 「哪里不会点哪里」**不翻** —— 它是产品名的一部分（`productName` 是
    /// `KMP`，但中文全名在 tooltip / 关于里出现）。翻了会变成另一个产品。
    #[allow(clippy::wrong_self_convention)]
    pub fn tray_tooltip(self, hotkey: &str, commit: &str) -> String {
        let fmt = match self {
            Lang::ZhCn => "KMP - 哪里不会点哪里 [热键: {}]\n构建 {}",
            Lang::En => "KMP - 哪里不会点哪里 [Hotkey: {}]\nBuild {}",
            Lang::Ja => "KMP - 哪里不会点哪里 [ホットキー: {}]\nビルド {}",
            Lang::Ko => "KMP - 哪里不会点哪里 [단축키: {}]\n빌드 {}",
            Lang::Th => "KMP - 哪里不会点哪里 [คีย์ลัด: {}]\nบิลด์ {}",
            Lang::De => "KMP - 哪里不会点哪里 [Tastenkürzel: {}]\nBuild {}",
            Lang::Es => "KMP - 哪里不会点哪里 [Atajo: {}]\nCompilación {}",
            Lang::Fr => "KMP - 哪里不会点哪里 [Raccourci : {}]\nBuild {}",
        };
        // `format!` 不吃运行期模板，这里只有两个占位符且位置固定 —— 用
        // `replacen` 分两次替，比 `format!` 拼更省心（也不怕译文里出现花括号）。
        fmt.replacen("{}", hotkey, 1).replacen("{}", commit, 1)
    }

    /// 窗口标题：悬浮球。
    pub fn win_title_ball(self) -> &'static str {
        match self {
            Lang::ZhCn => "KMP 悬浮球",
            Lang::En => "KMP Floating ball",
            Lang::Ja => "KMP フローティングボール",
            Lang::Ko => "KMP 플로팅 볼",
            Lang::Th => "KMP ลูกบอลลอย",
            Lang::De => "KMP Schwebekugel",
            Lang::Es => "KMP Bola flotante",
            Lang::Fr => "KMP Bulle flottante",
        }
    }

    /// 窗口标题：会话面板。
    pub fn win_title_panel(self) -> &'static str {
        match self {
            Lang::ZhCn => "KMP 会话面板",
            Lang::En => "KMP Chat panel",
            Lang::Ja => "KMP チャットパネル",
            Lang::Ko => "KMP 대화 패널",
            Lang::Th => "KMP แผงแชท",
            Lang::De => "KMP Chat-Panel",
            Lang::Es => "KMP Panel de chat",
            Lang::Fr => "KMP Panneau de discussion",
        }
    }

    /// 窗口标题：会话菜单。
    pub fn win_title_ballmenu(self) -> &'static str {
        match self {
            Lang::ZhCn => "KMP 会话菜单",
            Lang::En => "KMP Chat menu",
            Lang::Ja => "KMP チャットメニュー",
            Lang::Ko => "KMP 대화 메뉴",
            Lang::Th => "KMP เมนูแชท",
            Lang::De => "KMP Chatmenü",
            Lang::Es => "KMP Menú de chat",
            Lang::Fr => "KMP Menu de discussion",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8 个语种 × 6 类文案，一条都不许是空串（空串会变成「菜单里一行空白」，
    /// 比中文还糟：中文至少能用）。
    #[test]
    fn no_empty_string_in_any_language() {
        let all = [
            Lang::ZhCn,
            Lang::En,
            Lang::Ja,
            Lang::Ko,
            Lang::Th,
            Lang::De,
            Lang::Es,
            Lang::Fr,
        ];
        for l in all {
            for (what, s) in [
                ("tray_open_cards", l.tray_open_cards()),
                ("tray_settings", l.tray_settings()),
                ("tray_quit", l.tray_quit()),
                ("win_title_ball", l.win_title_ball()),
                ("win_title_panel", l.win_title_panel()),
                ("win_title_ballmenu", l.win_title_ballmenu()),
            ] {
                assert!(!s.trim().is_empty(), "{:?} 的 {} 是空串", l, what);
            }
            assert!(
                !l.tray_tooltip("Alt+1", "abc123").trim().is_empty(),
                "{:?} 的 tray_tooltip 是空串",
                l
            );
        }
    }

    /// 窗口标题必须以 `KMP` 开头 —— `kmp_e2e` 按标题子串定位窗口，
    /// 换语言后前缀没了会让任何 `--title KMP` 的调用扑空。
    #[test]
    fn window_titles_keep_product_prefix() {
        let all = [
            Lang::ZhCn,
            Lang::En,
            Lang::Ja,
            Lang::Ko,
            Lang::Th,
            Lang::De,
            Lang::Es,
            Lang::Fr,
        ];
        for l in all {
            for s in [
                l.win_title_ball(),
                l.win_title_panel(),
                l.win_title_ballmenu(),
            ] {
                assert!(
                    s.starts_with("KMP"),
                    "{:?} 的窗口标题「{}」没有 KMP 前缀",
                    l,
                    s
                );
            }
        }
    }

    /// tooltip 的两个占位符都要真的被替换掉 —— 模板里写错一个 `{}` 就会
    /// 在托盘悬停时原样显示 `{}`，而这条路径没有测试之外的发现方式。
    #[test]
    fn tray_tooltip_substitutes_both_placeholders() {
        let all = [
            Lang::ZhCn,
            Lang::En,
            Lang::Ja,
            Lang::Ko,
            Lang::Th,
            Lang::De,
            Lang::Es,
            Lang::Fr,
        ];
        for l in all {
            let s = l.tray_tooltip("Ctrl+Alt+9", "deadbeef");
            assert!(s.contains("Ctrl+Alt+9"), "{:?} 丢了热键：{}", l, s);
            assert!(s.contains("deadbeef"), "{:?} 丢了构建号：{}", l, s);
            assert!(!s.contains("{}"), "{:?} 还有未替换的占位符：{}", l, s);
        }
    }

    /// `parse` 的闭集与 `settings::LOCALES` / `LOCALE_CHOICES` 对齐。
    #[test]
    fn parse_covers_shipped_locales() {
        assert_eq!(Lang::parse("zh-CN"), Lang::ZhCn);
        assert_eq!(Lang::parse("en"), Lang::En);
        assert_eq!(Lang::parse("ja"), Lang::Ja);
        assert_eq!(Lang::parse("ko"), Lang::Ko);
        assert_eq!(Lang::parse("th"), Lang::Th);
        assert_eq!(Lang::parse("de"), Lang::De);
        assert_eq!(Lang::parse("es"), Lang::Es);
        assert_eq!(Lang::parse("fr"), Lang::Fr);
        // 认不出 / system / 空串都落中文
        assert_eq!(Lang::parse("system"), Lang::ZhCn);
        assert_eq!(Lang::parse(""), Lang::ZhCn);
        assert_eq!(Lang::parse("xx-YY"), Lang::ZhCn);
    }
}
