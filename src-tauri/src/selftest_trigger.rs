// KMP · 自检的「非 env」触发口（T17）
//
// ── 为什么需要它 ────────────────────────────────────────────────────────────
// 所有自检原先**只由环境变量**触发（`KMP_*_SELFTEST=1`）。而 Android 上
// `am start` **没法给 app 设 env**，代码里也没有任何文件 / intent / getprop 触发口
// ⇒ **平板上跑不了任何自检** ⇒ 真机判据（如 T12 的"看 api_key 落盘形态"）缺触发手段。
//
// ── 为什么选「标记文件」而不是「getprop」──────────────────────────────────
// （两条都评估过，卡里让我判断并说明理由）
//   ① **判据里有一条"触发口在桌面上有效"**。`getprop` 走 NDK 的 `__system_property_get`，
//      **Windows 上根本没有** ⇒ 那条判据在桌面**没法验**。标记文件在两端行为一致。
//   ② 标记文件**不需要任何新依赖、也不需要 NDK API**（卡 §8 明令"拿不到的别猜"）。
//   ③ 平板侧我们构建/验证的都是 **debug** APK（`_apk.sh` → `assembleArm64Debug`），
//      `adb shell run-as` 可用 ⇒ 写标记文件没有障碍。
//   ④ 安全上，**debug 范围反而是对的**：自检触发口对**生产包**开放是风险不是功能
//      （卡 §4.3 第一个问题问的就是"会不会被生产环境误触发"）。
//
// ── ★ 红线：不许让自检写用户真实 vault / DB ────────────────────────────────
// 本项目自检的隔离（`KMP_STUDY_PAGES_ROOT` 等）**也是 env 注入的** ⇒ `am start` 设不了
// ⇒ 平板上如果不做处理，自检会直接写真实数据。
//
// 本模块的解法是**把"隔离根"变成触发文件的必填项**：
//   · 触发文件里必须给出 `KMP_VAULT_ROOT` / `KMP_APP_DATA` / `KMP_DB_PATH` 三个根；
//   · **缺任何一个 ⇒ 拒绝执行**（只记日志、保留文件、不动任何数据）。
// ⇒ 「触发自检」与「声明隔离范围」在**同一个动作**里完成，不可能只做前一半。
//   （这正是本项目那条纪律：约束要移到行动发生点，不要指望写在别处被记住。）
//
// ── 为什么必须在 `init_v2_storage()` **之前**应用 ──────────────────────────
// 那个函数一开库就把 DB 路径定死了。晚一步，`KMP_DB_PATH` 就不生效 ⇒
// 自检会写进**用户真实 DB**。所以调用点钉在它前面（见 lib.rs 里的注释）。

use std::path::PathBuf;

/// 触发文件名（放在 App 数据根下，与 `settings.json` 同级）。
pub const TRIGGER_FILE: &str = "run-selftest";
/// 命中后改名到此名 ⇒ **一次性**（重复启动不会反复跑自检），同时留下"上次跑过"的痕迹。
pub const DONE_FILE: &str = "run-selftest.done";
/// 只接受 `KMP_` 前缀的键 —— 别让一个触发文件能改 `PATH` 之类的进程级环境。
const ALLOWED_PREFIX: &str = "KMP_";
/// **必须**给出的隔离根。缺任何一个就拒绝执行（红线）。
///
/// ⚠ T25 补充：光有这三个**不够**。`settings_path()` 的默认是
///   `%LOCALAPPDATA%/kmp/settings.json`，**它并不派生自 `app_data_dir()`** ——
///   而 Android 启动时 `bind_app_data_root` 早就把 `KMP_SETTINGS_PATH` 设成**真实**目录了；
///   触发口随后只改 `KMP_APP_DATA` ⇒ settings 那条**仍指向真实位置** ⇒
///   **自检写设置会逃逸**（T21 在平板上实测到的就是这一条）。
///   ⇒ 所以除了下面这三个，还要把[`DERIVED_ROOTS`]里那些"派生根"**钉进隔离区**。
/// ⚠ 那三个之外**还必须有 `KMP_SETTINGS_PATH`** —— 它是唯一一个
///   **默认值不派生自隔离区**的根（默认 `%LOCALAPPDATA%/kmp/settings.json`）。
///   其余派生根（见 [`DERIVED_ROOTS`]）默认都派生自 `KMP_APP_DATA` / `KMP_VAULT_ROOT`，
///   那三个一给就在区内了 —— 但 settings 不在 ⇒ **它必须显式声明，否则拒跑**。
const REQUIRED_ISOLATION: [&str; 4] = [
    "KMP_VAULT_ROOT",
    "KMP_APP_DATA",
    "KMP_DB_PATH",
    "KMP_SETTINGS_PATH",
];

/// **派生根**：它们都有环境变量口，但**默认值可能落在隔离区外**。
///
/// 每一项 = (环境变量名, 相对 `app_data` 还是 `vault` 的子路径)。
/// 触发口会把它们**一律钉进隔离区**（文件给了区内的值就尊重；给了区外的值就拒跑）。
///
/// ⚠ 这张表就是"我们列举了哪些"的**唯一出处** —— 它同时被单元测试和运行期逃逸断言使用，
///   所以加一条漏一条都会立刻可见（见 `plan_roots` 的测试）。
const DERIVED_ROOTS: [(&str, Zone, &[&str]); 9] = [
    ("KMP_SETTINGS_PATH", Zone::App, &["settings.json"]),
    ("KMP_VAULT_CARDS", Zone::Vault, &["认知卡片"]),
    ("KMP_VAULT_INDEX", Zone::Vault, &["_assets", "_index"]),
    ("KMP_BACKUP_DIR", Zone::App, &["backup"]),
    ("KMP_SCREENSHOT_DIR", Zone::App, &["captures"]),
    ("KMP_EXPORT_DIR", Zone::App, &["export"]),
    ("KMP_STUDY_PAGES_ROOT", Zone::App, &["study", "pages"]),
    ("KMP_STUDY_OCR_ROOT", Zone::App, &["study", "ocr"]),
    ("KMP_STUDY_ANNOT_ROOT", Zone::App, &["study", "annot"]),
];

/// 派生根挂在哪个隔离根之下。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Zone {
    App,
    Vault,
}

/// 路径是否落在隔离区内（区 = `KMP_APP_DATA` 与 `KMP_VAULT_ROOT` 两个根）。
fn inside_zone(p: &std::path::Path, app: &std::path::Path, vault: &std::path::Path) -> bool {
    // ⚠ 不能用字符串前缀比：`/a/bc` 以 `/a/b` 为前缀但不在它下面。
    //   `Path::starts_with` 是按**组件**比的，正是这里要的语义。
    p.starts_with(app) || p.starts_with(vault)
}

/// **纯函数**：算出"要钉进隔离区的派生根"与"指向区外的逃逸项"。
///
/// 抽成纯函数（查询走 `lookup`）是为了**能被单测覆盖**：不碰真实 env、不碰文件系统。
fn plan_roots(
    lookup: &dyn Fn(&str) -> Option<String>,
    app: &std::path::Path,
    vault: &std::path::Path,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut to_set: Vec<(String, String)> = Vec::new();
    let mut escaped: Vec<String> = Vec::new();
    for (key, zone, parts) in DERIVED_ROOTS {
        let base = match zone {
            Zone::App => app,
            Zone::Vault => vault,
        };
        let mut want = base.to_path_buf();
        for seg in parts {
            want = want.join(seg);
        }
        match lookup(key) {
            Some(cur) if !cur.trim().is_empty() => {
                let curp = std::path::PathBuf::from(cur.trim());
                if inside_zone(&curp, app, vault) {
                    // 文件自己给了一个**在区内**的值 ⇒ 尊重它（可能是有意细分的子目录）
                    to_set.push((key.to_string(), cur.trim().to_string()));
                } else {
                    escaped.push(format!("{key} 指向隔离区外：{}", curp.display()));
                }
            }
            // 没给 ⇒ 钉进隔离区（**这一步才是把洞堵死的动作**）
            _ => to_set.push((key.to_string(), want.to_string_lossy().into_owned())),
        }
    }
    (to_set, escaped)
}

/// 触发文件路径（App 数据根下）。
pub fn trigger_path() -> PathBuf {
    crate::kmp_dirs::app_data_dir().join(TRIGGER_FILE)
}

/// 解析触发文件内容 → (键值对, 被拒绝的行说明)。
///
/// 抽成独立函数是为了**能被单测覆盖**（不碰文件系统、不改进程环境）。
///
/// ⚠ **不支持行内注释**：`#` 只在**行首**才是注释，值一律**原样保留** ——
///   否则一个含 `#` 的路径会被悄悄截断（那比啰嗦危险得多）。
fn parse(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let mut vars = Vec::new();
    let mut refused = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else {
            refused.push(format!("第 {} 行没有 '='：{l}", i + 1));
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if !k.starts_with(ALLOWED_PREFIX) {
            refused.push(format!("键 `{k}` 不以 {ALLOWED_PREFIX} 开头（拒绝污染进程环境）"));
            continue;
        }
        if v.is_empty() {
            refused.push(format!("键 `{k}` 的值为空"));
            continue;
        }
        vars.push((k.to_string(), v.to_string()));
    }
    (vars, refused)
}

/// 触发文件是否允许执行：返回缺失的隔离根（空 = 允许）。
fn missing_isolation(vars: &[(String, String)]) -> Vec<&'static str> {
    REQUIRED_ISOLATION
        .iter()
        .copied()
        .filter(|need| !vars.iter().any(|(k, _)| k == need))
        .collect()
}

/// 命中触发文件就应用；返回一句话说明（调用方写日志）。未命中 ⇒ `None`。
pub fn apply_if_requested() -> Option<String> {
    let p = trigger_path();
    if !p.is_file() {
        return None;
    }
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) => {
            return Some(format!("⚠ 读不到触发文件 {}: {e}", p.display()));
        }
    };
    let (vars, refused) = parse(&text);

    let missing = missing_isolation(&vars);
    if !missing.is_empty() {
        // ★ 红线：隔离根不齐 ⇒ **拒跑**。保留文件（操作者能看到并修），不碰任何数据。
        return Some(format!(
            "⛔ 拒绝执行触发文件（{}）：缺少隔离根 {:?}。\
             自检会写到用户真实 vault/DB —— 这是本项目的红线。文件已保留，未改动任何数据。\
             {}",
            p.display(),
            missing,
            if refused.is_empty() { String::new() } else { format!("（另有 {} 行被拒：{}）", refused.len(), refused.join("；")) }
        ));
    }

    // ── ★ T25：把"派生根"钉进隔离区并做**逃逸断言** ──────────────────────
    //
    // 为什么非做不可：`REQUIRED_ISOLATION` 只保证了"**区**在哪"，而**区内的每条派生根**
    //   都有独立的环境变量口，默认值**未必**在区内 —— 最典型的就是 `KMP_SETTINGS_PATH`
    //   （默认 `%LOCALAPPDATA%/kmp/settings.json`，且 Android 启动时已被 bind 设成真实目录）。
    //   只改 `KMP_APP_DATA` 不动它 ⇒ **自检写设置逃逸到真实配置**（T21 平板实测）。
    //
    // 这里的选择是 **A（收紧）+ 钉根 + 断言** 的组合：
    //   · 区内的值 ⇒ 尊重；区外的值 ⇒ **拒绝执行**（不是悄悄覆盖，避免掩盖现场）；
    //   · 没给的值 ⇒ **钉进区内**（这才是把洞堵死的动作，且不要求操作者记住 9 个变量）。
    let vault_root_p = std::path::PathBuf::from(
        vars.iter()
            .find(|(k, _)| k == "KMP_VAULT_ROOT")
            .map(|(_, v)| v.clone())
            .unwrap_or_default(),
    );
    let app_root_p = std::path::PathBuf::from(
        vars.iter()
            .find(|(k, _)| k == "KMP_APP_DATA")
            .map(|(_, v)| v.clone())
            .unwrap_or_default(),
    );
    let lookup = |k: &str| -> Option<String> {
        vars.iter()
            .find(|(kk, _)| kk == k)
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var(k).ok())
    };
    let (pinned, escaped) = plan_roots(&lookup, &app_root_p, &vault_root_p);
    if !escaped.is_empty() {
        // ★ 红线：有根指向区外 ⇒ **拒跑**。保留文件（操作者能看到并修），不碰任何数据。
        return Some(format!(
            "⛔ 拒绝执行触发文件（{}）：以下根指向隔离区外 ⇒ 自检会写**用户真实数据**：{}。\
             文件已保留，未改动任何数据。",
            p.display(),
            escaped.join("；")
        ));
    }

    // 预建目录：复刻门禁脚本的 `mkdir -p`。
    // 为什么必须：`atomic_write_card` **不创建父目录**、`get_stats` 在卡目录缺失时直接 Err
    //（2026-09-30 实测：不预建 ⇒ 冷跑 49/1）。
    for (k, v) in &vars {
        let base = PathBuf::from(v);
        let target = match k.as_str() {
            "KMP_VAULT_ROOT" => base.join("认知卡片"),
            "KMP_DB_PATH" => match base.parent() {
                Some(par) => par.to_path_buf(),
                None => continue,
            },
            _ => base,
        };
        crate::kmp_dirs::ensure_dir(&target);
    }

    // 顺序：先应用文件显式给的，再应用钉好的派生根（后者覆盖前者里"区外"的部分，
    // 但区外的早已在 `escaped` 里被拒掉 ⇒ 到这里两者不冲突）。
    for (k, v) in &vars {
        std::env::set_var(k, v);
    }
    let mut pinned_keys: Vec<String> = Vec::new();
    for (k, v) in &pinned {
        std::env::set_var(k, v);
        pinned_keys.push(k.clone());
    }

    // 一次性：改名，避免下次启动重复触发。
    let done = p.with_file_name(DONE_FILE);
    let renamed = std::fs::rename(&p, &done).is_ok();
    // ★ 隔离报告：把"本次生效的隔离区 + 被钉住的派生根"写进日志 ——
    //   这样"有没有逃逸"从**事后肉眼发现**变成**当下可见的痕迹**（T25 §4.4）。
    Some(format!(
        "已应用触发文件（{} 个 KMP_* 变量，隔离根齐全）；隔离区 app={} vault={}；已钉住所派生根 {} 个：{}；{}",
        vars.len(),
        app_root_p.display(),
        vault_root_p.display(),
        pinned_keys.len(),
        pinned_keys.join(","),
        if renamed {
            format!("；已改名为 {}（一次性）", done.display())
        } else {
            format!("；⚠ 改名失败（{}），下次启动可能重复触发", done.display())
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 解析：合法行进、非法行拒（不看文件系统、不改环境）。
    ///
    /// ⚠ 注释必须**独占一行**：本格式不支持行内注释（见 `parse` 的文档）。
    ///   第一版把「⇒ 拒」写在值后面 ⇒ `KMP_EMPTY=` 的值变成注释文本、不再是空值
    ///   ⇒ **测试自己先红了**（这条就是它抓出来的，已改）。
    #[test]
    fn parse_accepts_only_kmp_prefixed_keys() {
        let text = "\
# 注释行（行首 # 才是注释）
KMP_VAULT_ROOT=/tmp/v
KMP_APP_DATA=/tmp/a
KMP_DB_PATH=/tmp/a/k.db
# 下面三行都应被拒
PATH=/evil
KMP_EMPTY=
这一行没有等号
";
        let (vars, refused) = parse(text);
        let keys: Vec<&str> = vars.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            vec!["KMP_VAULT_ROOT", "KMP_APP_DATA", "KMP_DB_PATH"],
            "只有 KMP_ 前缀且非空值的行才该进 vars（实得 {keys:?}）"
        );
        assert_eq!(
            refused.len(),
            3,
            "PATH(前缀不符) / 空值 / 无等号 三行都应被拒：{refused:?}"
        );
        assert!(
            refused.iter().any(|r| r.contains("PATH")),
            "必须点名拒掉的键：{refused:?}"
        );
        // 值原样保留：# 在值里不是注释（含 # 的路径不能被截断）
        let (v2, _) = parse("KMP_VAULT_ROOT=/tmp/has#hash");
        assert_eq!(v2[0].1, "/tmp/has#hash", "值里的 # 必须原样保留");
    }

    /// ★ 红线：隔离根不齐 ⇒ `missing_isolation` 必须非空（调用方据此**拒跑**）。
    ///
    /// 这条是 T17 的核心不变量：少了任何一个根，自检就会落到**用户真实 vault/DB**。
    /// 造红法（已做）：把 `missing_isolation` 的 filter 去掉（恒返回空）⇒ 本用例当场红。
    #[test]
    fn missing_isolation_blocks_incomplete_requests() {
        // ⚠ T25：必填根从 3 条升到 4 条（加 `KMP_SETTINGS_PATH`）——
        //   这条样本必须同步加，否则"齐了"其实不齐 ⇒ 本用例会红（它确实红了，改在这里）。
        let ok = vec![
            ("KMP_VAULT_ROOT".to_string(), "/v".to_string()),
            ("KMP_APP_DATA".to_string(), "/a".to_string()),
            ("KMP_DB_PATH".to_string(), "/a/k.db".to_string()),
            ("KMP_SETTINGS_PATH".to_string(), "/a/settings.json".to_string()),
        ];
        assert!(missing_isolation(&ok).is_empty(), "三个根齐了应放行");

        // 少任何一个都不行 —— 这条一旦放松，「自检写真实数据」就回来了。
        for drop in REQUIRED_ISOLATION {
            let partial: Vec<(String, String)> = ok
                .iter()
                .filter(|(k, _)| k.as_str() != drop)
                .cloned()
                .collect();
            assert_eq!(
                missing_isolation(&partial),
                vec![drop],
                "少了 {drop} 必须被拦下"
            );
        }
        assert_eq!(missing_isolation(&[]).len(), 4, "空请求必须四个根全报缺");
    }
    /// `inside_zone` 必须按**路径组件**比，而不是字符串前缀。
    ///
    /// `/tmp/ab` 以字符串前缀 `/tmp/a` 开头，但它**不在** `/tmp/a` 之下。
    /// 用 `starts_with(&str)` 会把逃逸判成安全 —— 那正是这类校验最经典的假绿。
    #[test]
    fn inside_zone_compares_path_components_not_string_prefix() {
        let app = std::path::PathBuf::from("/tmp/iso/app");
        let vault = std::path::PathBuf::from("/tmp/iso/vault");
        assert!(inside_zone(&app.join("settings.json"), &app, &vault));
        assert!(inside_zone(&vault.join("认知卡片"), &app, &vault));
        assert!(!inside_zone(&std::path::PathBuf::from("/tmp/iso"), &app, &vault));
        // ★ 组件语义：`/tmp/iso/ap` 不是 `/tmp/iso/app` 的前缀
        assert!(!inside_zone(
            &std::path::PathBuf::from("/tmp/iso/ap/x"),
            &app,
            &vault
        ));
        assert!(!inside_zone(
            &std::path::PathBuf::from("/tmp/iso/vaults/x"),
            &app,
            &vault
        ));
    }

    /// ★ T25 核心：`plan_roots` 必须**把没给的派生根钉进隔离区**，
    ///   并把**给了但指向区外**的根报成逃逸（调用方据此拒跑）。
    ///
    /// 这条直接对着 T21 在平板上实测到的洞：`KMP_SETTINGS_PATH` 没给时它默认落到
    ///   `%LOCALAPPDATA%/kmp/settings.json`（真实配置），而 Android 的
    ///   `bind_app_data_root` 还会提前把它设成真实目录。
    #[test]
    fn plan_roots_pins_missing_roots_and_flags_escapes() {
        let app = std::path::PathBuf::from("/tmp/iso/app");
        let vault = std::path::PathBuf::from("/tmp/iso/vault");

        // ① 什么都不给 ⇒ 9 条派生根全部被钉进区内，零逃逸
        let none = |_: &str| None;
        let (pinned, escaped) = plan_roots(&none, &app, &vault);
        assert_eq!(pinned.len(), DERIVED_ROOTS.len(), "必须把每条派生根都钉住");
        assert!(escaped.is_empty(), "没给值不该算逃逸：{escaped:?}");
        assert!(
            pinned.iter().any(|(k, v)| k == "KMP_SETTINGS_PATH" && v.contains("settings.json")),
            "settings 必须被钉到 app 区内（这就是 T21 那个洞）：{pinned:?}"
        );
        for (k, v) in &pinned {
            assert!(
                inside_zone(&std::path::PathBuf::from(v), &app, &vault),
                "{k} 被钉到了区外：{v}"
            );
        }

        // ② 给了**区内**的值 ⇒ 尊重它（允许有意细分）
        let inzone = |k: &str| {
            if k == "KMP_EXPORT_DIR" {
                Some("/tmp/iso/app/custom-export".to_string())
            } else {
                None
            }
        };
        let (p2, e2) = plan_roots(&inzone, &app, &vault);
        assert!(e2.is_empty(), "区内的值不该算逃逸：{e2:?}");
        assert!(p2.iter().any(|(k, v)| k == "KMP_EXPORT_DIR" && v == "/tmp/iso/app/custom-export"));

        // ③ 给了**区外**的值 ⇒ 必须报成逃逸（不是悄悄覆盖）
        let outside = |k: &str| {
            if k == "KMP_SETTINGS_PATH" {
                Some("/root/.config/real-settings.json".to_string())
            } else {
                None
            }
        };
        let (_, e3) = plan_roots(&outside, &app, &vault);
        assert_eq!(e3.len(), 1, "必须且只报这一条逃逸：{e3:?}");
        assert!(e3[0].contains("KMP_SETTINGS_PATH"), "{e3:?}");
    }
}
