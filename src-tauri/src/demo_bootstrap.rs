//! 参赛交付版首启动预置（**只在 `--features competition` 下编译**）。
//!
//! 为什么要这个模块：判读/联网搜索两个 key 在正式版里是 **DPAPI 加密**落盘的，
//! 而 DPAPI 绑「当前机器 + 当前 Windows 用户」—— 密文拷到评委机器上解不开。
//! 所以交付包不能带密文，只能带**明文种子**：首启动时用评委机器自己的 DPAPI
//! 重新加密写盘。写完就不再需要明文，故整段只在第一次运行跑一次（标记文件）。
//!
//! 明文种子用 `obfstr!` 在**编译期**打散：产物里没有连续的 key 字符串，
//! 静态搜 `sk-` / 特征前缀都搜不到，只能靠动态调试在内存里抓。
//!
//! ★ 2026-10-23 master 明确要求（原话）：「我要求就把我开发用的应用里的配置
//!   一模一样的放到交付包里，不要改配置」。因此本模块写入的每一个字段值，
//!   都逐字取自 master 开发机上的 `%LOCALAPPDATA%\kmp\settings.json`（含其
//!   备份 `settings.json.bak-vaultpath-20260930-221409` 佐证），**不是我推导的**。
//!   唯一例外是 `vault_path`：那是 master D 盘上的绝对路径，评委机上不存在，
//!   必须留空 —— 留空后 `vault_io::vault_root()` 落到 `<数据根>/vault`，
//!   而数据根已经钉在**安装目录**下（见 `bind_demo_data_root`），
//!   所以记忆库也自动跟着落在安装目录里（master m00279 第 3 条的要求）。
//!
//! ★ 2026-11-23 master 第二版要求（原话）：「设置和key都要和调试版的一模一样，
//!   只是不要圈选数据，且存储位置设置为安装的目录下」。据此有两处改变：
//!   ①`DEMO_*` 示范卡片/示范库的预置**整段删除**（不再随包带演示数据）；
//!   ②数据根从 `%LOCALAPPDATA%\KMP-Demo` 改为**安装目录**下的同名子目录。

use std::path::{Path, PathBuf};

use obfstr::obfstring as o;

/// 标记文件：存在即表示「本机已经预置过」，不再覆盖用户后来改的设置。
const MARKER: &str = "competition-demo.done";

/// 参赛版专属数据目录名（落在**安装目录**下的这个子目录里）。
///
/// 为什么不用安装目录本身：安装目录里放的是程序文件（`KMP.exe`、`resources\`、
/// `uninstall.exe`），数据混进去会让「卸载后想留数据」「重装后想清数据」都变得没法做；
/// 更要命的是 NSIS 的 currentUser 默认安装目录是 `%LOCALAPPDATA%\KMP`，而 Windows
/// 路径大小写不敏感 ⇒ 它**就是**开发机/正式版的历史数据目录 `%LOCALAPPDATA%\kmp`。
/// 若把数据根设成安装目录本身，装到自己机器上就会直接覆盖开发库的
/// `settings.json` / `kmp-v2.db`（不可逆）。
///
/// 换一个真正不同的名字（`KMP-Demo`）就同时解决了两件事：与程序文件分离、
/// 与 `kmp` 目录逐字节不同（不能靠改大小写来区分 —— `kmp` 与 `KMP` 是同一个目录）。
///
/// 评委会看到的效果也因此变干净：装在一台「以前装过 KMP」的机器上，也不会继承
/// 那份老数据（老数据库里的卡片、老设置里的 `vault_path`），
/// 不会出现「圈选一个新词，回答的却是旧卡片」。
const DEMO_DATA_DIR: &str = "KMP-Demo";

/// 判读模型名 —— 逐字取自 master 开发机（日志硬证据见
/// `%LOCALAPPDATA%\kmp\kmp-20261123.log`：
/// `[JUDGE][phase=prewarm] API 连通性验证通过 ... model=deepseek-flash`）。
///
/// ⚠ 不要「顺手升级」成 `deepseek-v4-flash-vision-exp`：master 的原话是
///   「一模一样」。2026-11-23 实测 `deepseek-flash` 本身就能读图
///   （喂 8×8 测试图后准确描述了图形），vision-exp 并非必需。
const JUDGE_MODEL: &str = "deepseek-flash";

/// 向量模型名 —— 同样逐字取自 master 开发机。
///
/// ⚠ 它配在 `judge_provider=deepseek` 的 base 下，而 DeepSeek 接口清单里没有
///   `/embeddings` ⇒ 嵌入调用会失败、L3 语义去重回落为关键词。**这是 master
///   开发时的真实状态**（他机器上就是 `embedding-3`），故照抄，不做「优化」。
const EMBED_MODEL: &str = "embedding-3";

fn log(msg: &str) {
    crate::log(&format!("[DEMO] {msg}"));
}

/// 安装目录：可执行文件所在的那一层（`<安装目录>\KMP.exe` → `<安装目录>`）。
///
/// 只在 `--features competition` 的发布包里走这里；开发态 `cargo run` 会落到
/// `target\debug`，但那条路径下这个 feature 正常不会被启用。
fn install_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent().map(|p| p.to_path_buf())
}

/// 目录是否真的能写。**必须实测**，不能只看 `create_dir_all` 返回 Ok ——
/// 装进 `Program Files`（perMachine 模式）时，创建可能被虚拟化/重定向糊弄过去，
/// 真正写文件才报错。探针文件写完立即删掉，不留垃圾。
fn dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe");
    let ok = std::fs::write(&probe, b"1").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// 把整台程序的数据根钉到**安装目录下的 `KMP-Demo` 子目录**。
///
/// **必须在 `run()` 的最开头调用**，且早于任何一次 `app_data_dir()` /
/// `settings_path()` —— 否则那一次读写就已经落在老目录里了。已知的抢跑点：
/// `run()` 里第一行 `crate::log()`、以及 tauri 初始化**之前**的
/// `settings::migrate_judge_timeout_if_legacy()`（它会在老目录里写回设置）。
///
/// 显式设了 `KMP_APP_DATA` 时**照旧尊重它**（自检/隔离一直用这条通道，
/// 强行覆盖会让「检查与使用之间必然有窗口」那段 TOCTOU 教训重演）。
///
/// 安装目录不可写时（例如被装进 `Program Files`）退回 `%LOCALAPPDATA%\KMP-Demo`，
/// 保证程序还能用 —— 宁可位置不对，也不能让评委看到一启动就写不进数据库。
pub fn bind_demo_data_root() {
    let preset = std::env::var("KMP_APP_DATA")
        .ok()
        .filter(|v| !v.trim().is_empty());
    if let Some(p) = preset {
        log(&format!("数据根由 KMP_APP_DATA 指定，保持不动: {p}"));
        return;
    }

    if let Some(install) = install_dir() {
        let dir = install.join(DEMO_DATA_DIR);
        if dir_writable(&dir) {
            match crate::kmp_dirs::bind_app_data_root(&dir) {
                Ok(()) => log(&format!("数据根已钉在安装目录: {}", dir.display())),
                Err(e) => log(&format!("钉数据根失败（将退回默认目录）: {e}")),
            }
            return;
        }
        log(&format!("安装目录不可写，改落用户目录: {}", dir.display()));
    } else {
        log("无法解析安装目录（current_exe 取不到父目录）");
    }

    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let fallback = PathBuf::from(base).join(DEMO_DATA_DIR);
    match crate::kmp_dirs::bind_app_data_root(&fallback) {
        Ok(()) => log(&format!("数据根已钉在用户目录: {}", fallback.display())),
        Err(e) => log(&format!("钉数据根失败（将退回默认目录）: {e}")),
    }
}

/// 首启动预置入口。**任何一步失败都只记日志、绝不 panic** ——
/// 预置失败最多是「评委看到没配 key 的界面」，不该把启动拖死。
///
/// ⚠ 2026-11-23：这里原先还有 `seed_demo_cards` / `seed_demo_db` 两步
///   （把随包的 8 张认知卡片与一个演示数据库拷进记忆库）。master 明确要求
///   「不要圈选数据」，两步连同它们依赖的 `resource_subdir` 一并删除，
///   `tauri.conf.json` 的 `bundle.resources` 里对应三项也同时摘掉 ——
///   只删代码不删资源的话，安装包还会白拷 0.3 MB，且日后容易被人「顺手接回去」。
pub fn bootstrap_once() {
    let app_data = crate::kmp_dirs::app_data_dir();
    let marker = app_data.join(MARKER);
    if marker.is_file() {
        log("已预置过（标记文件存在），跳过");
        return;
    }
    if let Err(e) = std::fs::create_dir_all(&app_data) {
        log(&format!("创建数据目录失败，放弃预置: {e}"));
        return;
    }

    let settings_ok = seed_settings();
    let vault_ok = ensure_vault_dirs(&app_data);

    // 只有全部落成才写标记：中途失败下次启动会自动重试。
    if settings_ok && vault_ok {
        let _ = std::fs::write(
            &marker,
            format!(
                "seeded_at_unix={}\n",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0)
            ),
        );
        log("预置完成");
    } else {
        log(&format!(
            "预置未全部完成 settings_ok={settings_ok} vault_ok={vault_ok}（下次启动重试）"
        ));
    }
}

/// 把 master 开发机上的配置**原样**写入，外加两个 key。
///
/// 全部走 `update_settings`，由它负责 DPAPI 加密与掩码返回 —— 本模块不自己碰加密。
///
/// 下面每一行的值都对应 master 机器上 `settings.json` 的实际值，注释里标了出处，
/// 便于日后核对「是不是被谁又改过」。
fn seed_settings() -> bool {
    let mut ok = true;

    // ── 判读：DeepSeek（master 开发时用的那条链路）────────────────────
    ok &= set("judge_provider", serde_json::json!("deepseek"));
    ok &= set(
        "judge_base_url",
        serde_json::json!(obfstr_url_judge()),
    );
    ok &= set("judge_model_name", serde_json::json!(JUDGE_MODEL));
    ok &= set("judge_embedded_model_name", serde_json::json!(EMBED_MODEL));
    ok &= set("judge_timeout_ms", serde_json::json!(60000));
    ok &= set("judge_retries", serde_json::json!(2));
    ok &= set("judge_vision_enabled", serde_json::json!(true));
    ok &= set("judge_disable_thinking", serde_json::json!(true));
    // 明文只在内存里过一瞬：update_settings 里立刻 DPAPI 加密。
    ok &= set("judge_api_key", serde_json::json!(judge_api_key()));

    // ── 联网搜索：博查 ───────────────────────────────────────────────
    ok &= set("search_provider", serde_json::json!("bocha"));
    ok &= set(
        "search_base_url",
        serde_json::json!(obfstr_url_search()),
    );
    ok &= set("search_enabled", serde_json::json!(true));
    ok &= set("search_top_k", serde_json::json!(3));
    ok &= set("search_timeout_ms", serde_json::json!(2500));
    ok &= set("search_api_key", serde_json::json!(search_api_key()));

    // ── 其余与 master 开发机一致的字段 ───────────────────────────────
    //
    // ⚠ 2026-11-16：这里原先还写 `model_provider` / `study_formula_latex` /
    //   `theme` / `ui_language` 四个字段，它们已作为**零读取者的假字段**整项删除
    //   （master 拍板「4 个假字段删掉」）。再写会让 `update_settings` 白名单闸拒绝
    //   ⇒ `ok` 变成 false ⇒ 标记文件写不进去，首启动引导每次开机重跑一遍。
    ok &= set("auto_recall", serde_json::json!(true));
    ok &= set("recall_top_k", serde_json::json!(5));
    ok &= set("prompt_variant", serde_json::json!("standard"));
    ok &= set("prompt_custom", serde_json::json!(""));
    ok &= set("hotkey", serde_json::json!("Alt+1"));
    ok &= set("domain_link_enabled", serde_json::json!(false));
    // ⚠ 2026-11-11：这里原先还写 `wordnet_enabled: true`，但该字段已作为假开关删除
    //   （master m04197）—— 它不在白名单里了，再写会让 `ok` 变成 false、卡住标记文件。
    // ⚠ master 机器上还有 `study_anchor_policy: "balanced"`，但该字段**不在**
    //   `SETTINGS_WHITELIST` 里（`update_settings` 会直接拒绝），它只是历史遗留的
    //   只读字段，写了也存不进去 —— 故此处不写，避免它把 ok 拉成 false 卡住标记文件。
    ok &= set("relation_mode", serde_json::json!("confirm"));
    ok &= set("mask_style", serde_json::json!("double"));
    ok &= set("answer_bg_link", serde_json::json!("tail"));
    ok &= set("ball_enabled", serde_json::json!(true));
    ok &= set("local_ocr_enabled", serde_json::json!(false));

    // ── 2026-11-23 补齐：以下 7 组都是 master 开发机上有、而旧种子没写的 ──
    // 旧种子不写它们时，程序会用 `settings.rs::default_settings()` 的**出厂默认**，
    // 那些默认与 master 的实际值不同 ⇒ 界面手感、圈选形状、书架外观都会「不一样」。
    // 逐字取自 `%LOCALAPPDATA%\kmp\settings.json`。
    ok &= set("lasso_mode", serde_json::json!("rect"));
    ok &= set("lasso_mode_hotkey", serde_json::json!("Alt+2"));
    ok &= set("similar_threshold", serde_json::json!("0.70"));
    ok &= set("study_shelf", serde_json::json!(study_shelf_truth()));
    ok &= set("study_ink", serde_json::json!(study_ink_truth()));
    ok &= set("study_appearance", serde_json::json!(study_appearance_truth()));
    ok &= set("study_annot", serde_json::json!(study_annot_truth()));

    // 记忆库路径：master 机器上是 `D:\...\KMP-Handover\...\knowledge-vault`，
    // 那是他本机的绝对路径，评委机上不存在 ⇒ 必须留空。
    // 留空后 `vault_io::vault_root()` 落到 `<数据根>/vault`，而数据根已在安装目录下，
    // 于是记忆库文件（卡片 md、_assets 索引）也都落在安装目录里 ——
    // 这正是 master m00279 第 3 条「知识库都默认放在安装目录下」要的效果。
    ok &= set("vault_path", serde_json::json!(""));

    ok
}

/// `study_shelf`（学习区书架外观）—— master 开发机的实际值。
///
/// 与出厂默认的差异：出厂是「按分组/按添加时间/中图标/显示内置」，master 用
/// 「不分组/按阅读进度/小图标/封面用第一页/隐藏内置书/隐藏页数」。
/// 写成函数而不是内联 `json!`：嵌套 `json!` 会撞上宏递归上限（`settings.rs` 同样处理）。
fn study_shelf_truth() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    m.insert("group".into(), serde_json::Value::String("none".into()));
    m.insert("sort".into(), serde_json::Value::String("read".into()));
    m.insert("dir".into(), serde_json::Value::String("desc".into()));
    m.insert("size".into(), serde_json::Value::String("s".into()));
    m.insert("cover".into(), serde_json::Value::String("first".into()));
    m.insert("progress".into(), serde_json::Value::String("pages".into()));
    m.insert("showBuiltin".into(), serde_json::Value::Bool(false));
    m.insert("showPages".into(), serde_json::Value::Bool(false));
    serde_json::Value::Object(m)
}

/// `study_ink`（学习区笔盒）—— master 开发机的实际值。
///
/// 与出厂默认的差异：出厂是黑笔+黄荧光笔+中号；master 用红色细笔+粉色粗荧光笔。
fn study_ink_truth() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    m.insert("tool".into(), serde_json::Value::String("pen".into()));
    m.insert("penColor".into(), serde_json::Value::String("#dc2626".into()));
    m.insert(
        "markerColor".into(),
        serde_json::Value::String("#f472b6".into()),
    );
    m.insert("penSize".into(), serde_json::Value::String("thin".into()));
    m.insert(
        "markerSize".into(),
        serde_json::Value::String("thick".into()),
    );
    m.insert(
        "eraserSize".into(),
        serde_json::Value::String("mid".into()),
    );
    serde_json::Value::Object(m)
}

/// `study_appearance`（深浅色）—— master 开发机是浅色（出厂默认是「跟随系统」）。
fn study_appearance_truth() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    m.insert("theme".into(), serde_json::Value::String("light".into()));
    serde_json::Value::Object(m)
}

/// `study_annot`（批注圈是否常显）—— 与出厂默认相同（都开），仍显式写出，
/// 免得日后有人改默认值时两边悄悄分叉。
fn study_annot_truth() -> serde_json::Value {
    let mut m = serde_json::Map::new();
    m.insert("showRegions".into(), serde_json::Value::Bool(true));
    serde_json::Value::Object(m)
}

fn set(name: &str, value: serde_json::Value) -> bool {
    match crate::settings::update_settings(name.to_string(), value) {
        Ok(_) => true,
        Err(e) => {
            log(&format!("写设置 {name} 失败: {e}"));
            false
        }
    }
}

// ── 密钥种子：由 build.rs 从 `secrets.txt` 生成（该文件不入库）────────────
//
// ⚠ 2026-11-24（代码评审 🔴 blocking 项）：这两把 key 原先**明文**写在这个文件里，
//   而本文件是入库的。`obfstr!` 只在编译期打散，源码里仍是明文 ⇒ 仓库一旦转公开
//   或换 remote，key 立刻泄露；且它已进 git 历史，删源码擦不掉。
//
//   现在改成：key 只存在于 `src-tauri/secrets.txt`（`.gitignore` 已排除），
//   build.rs 读它 → 异或打散 → 生成到 `OUT_DIR/secrets_gen.rs`。本文件里
//   一个字符都没有，git 里也没有。
//
//   `secrets.txt` 不存在时（比如新机器 clone 下来）生成的是空串桩，
//   首启动会把空 key 写进设置 ⇒ 界面显示"未配置"，而不是崩溃。
//   打参赛包前由 `tools/build-competition.mjs` 前置检查拦一道。
include!(concat!(env!("OUT_DIR"), "/secrets_gen.rs"));

fn obfstr_url_judge() -> String {
    o!("https://api.deepseek.com/v1")
}

fn obfstr_url_search() -> String {
    o!("https://api.bochaai.com")
}

/// 预先建好记忆库里的「认知卡片」目录。
///
/// 为什么需要：`vault_io::list_card_paths()` 在目录**不存在**时直接返回 Err
/// （`[VAULT_IO] 卡片目录不存在: ...`），于是新机器首启动打开「卡片」页会看到
/// 「每日新增趋势读取失败」这种报错式提示，而不是干干净净的「暂无卡片」。
/// 真机实测：手工建出这个空目录后，`list_cards` 立刻返回 `[]`、`get_stats` 正常。
/// 交付版要拿去给评委演示，这种一排红字不能留。
///
/// ⚠ 这里只建**空目录**，不往里放任何示范卡片 —— master 要求「不要圈选数据」。
fn ensure_vault_dirs(_app_data: &Path) -> bool {
    let cards = crate::vault_io::cards_dir();
    match std::fs::create_dir_all(&cards) {
        Ok(()) => true,
        Err(e) => {
            log(&format!("创建卡片目录失败 {}: {e}", cards.display()));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    //! 只测「不依赖真实 key / 真实磁盘位置」的那部分：
    //! 标记文件语义、设置种子的字面值。不测 seed_settings —— 那会改真实设置。

    #[test]
    fn marker_name_is_stable() {
        // 标记文件名一旦改动，老用户机器会当成「没预置过」重新写一遍设置，
        // 覆盖掉他后来自己配的 key。所以它必须钉死。
        assert_eq!(super::MARKER, "competition-demo.done");
    }

    #[test]
    fn demo_data_dir_is_not_the_legacy_dir() {
        // 这条断言防的是「改着改着把隔离目录写回 kmp」。
        // 2026-11-23 起数据根改成「安装目录 + 此子目录」，而 NSIS 的 currentUser
        // 默认安装目录正是 `%LOCALAPPDATA%\KMP` —— Windows 路径大小写不敏感，
        // `KMP` 与 `kmp` 是同一个目录，所以子目录名必须逐字节不等于 `kmp`。
        assert_eq!(super::DEMO_DATA_DIR, "KMP-Demo");
        assert_ne!(super::DEMO_DATA_DIR.to_ascii_lowercase(), "kmp");
    }

    #[test]
    fn judge_defaults_match_master_dev_machine() {
        // 这几条钉的是 master 的原话：「把我开发用的应用里的配置一模一样的
        // 放到交付包里，不要改配置」。数值取自他机器上的 settings.json，
        // 任何一次「我觉得这样更好」的改动都会在这里变红。
        assert_eq!(super::obfstr_url_judge(), "https://api.deepseek.com/v1");
        assert_eq!(super::obfstr_url_search(), "https://api.bochaai.com");
        // ── key 不再钉长度（2026-11-24 起）────────────────────────────────
        // 原来这里 `assert_eq!(len(), 35)`，钉的是源码里写死的那两把明文 key。
        // 现在 key 由 build.rs 从 `secrets.txt`（不入库）读出来生成，
        // **新机器 clone 下来没有这个文件**，生成的是空串桩。
        // 若继续硬断言 35，clone 之后 `cargo test` 立刻变红 —— 那是假红：
        // 缺密钥不是代码错。所以改成「要么为空，要么是合法的 sk- 长度」，
        // 真正的「打包必须带 key」由 build-competition.mjs 前置检查负责。
        for (name, got) in [
            ("judge_api_key", super::judge_api_key()),
            ("search_api_key", super::search_api_key()),
        ] {
            let n = got.chars().count();
            assert!(
                n == 0 || (35..=64).contains(&n),
                "{name} 长度异常（{n} 字符）：既不是空桩也不是合法 key"
            );
            if n > 0 {
                assert!(got.starts_with("sk-"), "{name} 不是 sk- 开头的 key");
            }
        }
        // 两把 key 若同时存在，说明 secrets.txt 解析成功 ⇒ PRESENT 必须为真。
        let both = !super::judge_api_key().is_empty() && !super::search_api_key().is_empty();
        assert_eq!(
            super::PRESENT,
            both,
            "PRESENT 与两把 key 的实际存在情况不一致（secrets.txt 可能只解析出一把）"
        );
        // 2026-11-23 修正：模型名按 master 开发机真值钉死（旧种子写成了
        // `deepseek-v4-flash-vision-exp` / `bge-m3`，与他机器上的实际值不符）。
        assert_eq!(super::JUDGE_MODEL, "deepseek-flash");
        assert_eq!(super::EMBED_MODEL, "embedding-3");
    }

    #[test]
    fn study_prefs_are_within_normalizer_closed_sets() {
        // `update_settings` 对 study_* 四组走归一化闭集，越界会被悄悄改回默认值 ——
        // 那样「一模一样」就静默失败了（不会报错，只是值不对）。这里把它们钉住。
        let shelf = super::study_shelf_truth();
        assert_eq!(shelf["group"], "none");
        assert_eq!(shelf["sort"], "read");
        assert_eq!(shelf["dir"], "desc");
        assert_eq!(shelf["size"], "s");
        assert_eq!(shelf["cover"], "first");
        assert_eq!(shelf["progress"], "pages");
        assert_eq!(shelf["showBuiltin"], false);
        assert_eq!(shelf["showPages"], false);

        let ink = super::study_ink_truth();
        assert_eq!(ink["tool"], "pen");
        assert_eq!(ink["penColor"], "#dc2626");
        assert_eq!(ink["markerColor"], "#f472b6");
        assert_eq!(ink["penSize"], "thin");
        assert_eq!(ink["markerSize"], "thick");
        assert_eq!(ink["eraserSize"], "mid");

        assert_eq!(super::study_appearance_truth()["theme"], "light");
        assert_eq!(super::study_annot_truth()["showRegions"], true);
    }
}
