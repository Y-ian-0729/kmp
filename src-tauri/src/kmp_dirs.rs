// KMP V2 唯一路径来源（指令六十七 T01，替代 5 套 cards_dir/index_dir 与全部绝对路径硬编码）。
// 取值优先级统一为：环境变量 > 设置项 > 系统应用数据目录（%LOCALAPPDATA%\kmp）。
// 硬性约定：本文件与全项目源码不得出现字面旧路径/绝对盘符路径（自检 grep 须 0 命中）。
// 旧数据目录由运行时 env KMP_VAULT_ROOT / 设置 vault_path 显式指向，代码内不预设默认值。

use std::path::PathBuf;

/// 应用数据根（%LOCALAPPDATA%\kmp；可被 KMP_APP_DATA 覆盖）。
pub fn app_data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_APP_DATA") {
        return PathBuf::from(d);
    }
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("kmp")
}

/// ★ 把「本平台的应用数据根」注入 `KMP_APP_DATA`（**移动端必需**，2026-09-30 批Android-4）。
///
/// 为什么必须有它：上面的取值链 `KMP_APP_DATA > LOCALAPPDATA > "."` 里，
/// 后两档都是**桌面**概念。Android/iOS 上 `LOCALAPPDATA` 不存在 ⇒ 落到 `"."`，
/// 而移动端 App 的 cwd 是 `/`（不可写）⇒ 实测后果是
/// `[STORAGE][v2] unable to open database file: ./kmp/kmp-v2.db`、
/// `vault_root 下无 .obsidian 目录: ./kmp/vault`、日志文件写不出来 ——
/// **全部静默失败**（每处都只记一条日志就继续跑）。
///
/// 注入之后，本函数以下的**全部派生**一次性都对了（db_path / vault_root 兜底 /
/// backup_dir / screenshots_dir / export_dir / index_dir / ball_pos_path /
/// study-* 缓存 / 日志目录）—— 因为它们都从 `app_data_dir()` 这一个函数派生。
///
/// ⚠ **必须同时设 `KMP_SETTINGS_PATH`**：`settings::settings_path()`
///   （settings.rs:155）**不走本模块**，它自己抄了一遍 `LOCALAPPDATA` 逻辑。
///   只设 `KMP_APP_DATA` 的表现是「存储全好了，但设置页改完重启回默认值」——
///   半修状态比全坏更难查。
///
/// ⚠ **不设 `KMP_VAULT_ROOT`**：它的优先级是 `env > 设置项 vault_path > 默认`
///   （vault_io.rs:62）。设了 env 就把设置页的 vault_path 变成**假开关**。
///   不设时默认正好是 `app_data_dir()/vault`，就是想要的落点。
///
/// ⚠ 调用时机：必须在**任何一次 `app_data_dir()` 之前**。见 lib.rs 注入处的说明。
///
/// ⚠ 本函数在桌面端**不会被调用**（只有移动端分支调它），但仍然**无条件编译**：
///   它里面的路径校验如果只在 Android 构建里生效，写错了要等一次十几分钟的交叉编译
///   才能发现。代价是桌面端多一条 dead_code 警告，故显式声明意图。
#[allow(dead_code)]
pub fn bind_app_data_root(dir: &std::path::Path) -> Result<(), String> {
    if dir.as_os_str().is_empty() {
        return Err("[DIRS] 数据根为空".into());
    }
    if !dir.is_absolute() {
        return Err(format!("[DIRS] 数据根必须是绝对路径，收到 {}", dir.display()));
    }
    let root = dir.to_path_buf();
    ensure_dir(&root);
    // ⚠ 这里用 set_var（进程级）而不是加一个 OnceLock：`app_data_dir()` 本来就是
    //   **每次调用都重新读 env**，所以注入之后所有派生点自动跟上，不需要任何缓存失效逻辑；
    //   而且 `KMP_APP_DATA` 是**既有的**覆盖通道（自检/隔离一直在用它），
    //   复用它可以避免出现「两套覆盖机制谁优先」的新问题。
    std::env::set_var("KMP_APP_DATA", &root);
    std::env::set_var("KMP_SETTINGS_PATH", root.join("settings.json"));
    Ok(())
}

/// 截图目录（旧名 captures；可被 KMP_SCREENSHOT_DIR 覆盖）。
pub fn screenshots_dir() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_SCREENSHOT_DIR") {
        return PathBuf::from(d);
    }
    app_data_dir().join("captures")
}

/// 备份根（Vault 外，防扫描污染；可被 KMP_BACKUP_DIR 覆盖）。
pub fn backup_dir() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_BACKUP_DIR") {
        return PathBuf::from(d);
    }
    app_data_dir().join("backup")
}

/// 导出目录（SQLite → Markdown 导出留口）。
pub fn export_dir() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_EXPORT_DIR") {
        return PathBuf::from(d);
    }
    app_data_dir().join("export")
}

/// 索引/自检输出目录（env KMP_VAULT_INDEX > **Vault 根下的 `_assets/_index`** > app_data 兜底）。
///
/// ⚠ 2026-09-22 修：原实现的文档注释写着「设置 vault 索引」，但代码**从不读 `vault_path`**，
/// 直接退到 `app_data/_assets/_index` ⇒ 与 `cards_dir()`（走 `vault_root()`）**分裂成两处**：
/// 卡片在 Vault 里、索引却在 AppData。
/// 后果可见：M8 回填读的是 AppData 那份，一旦那个位置被动过就报
/// 「读 registry 失败 … 系统找不到指定的文件」，而卡片其实好端端地在 Vault 里。
///
/// 现在与 `cards_dir()` 同构 —— **索引与卡片永远在同一个 Vault 根下**。
pub fn index_dir() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_VAULT_INDEX") {
        return PathBuf::from(d);
    }
    if let Some(r) = vault_root() {
        return r.join("_assets").join("_index");
    }
    app_data_dir().join("_assets").join("_index")
}

/// V2 数据库文件路径。
pub fn db_path() -> PathBuf {
    if let Ok(d) = std::env::var("KMP_DB_PATH") {
        return PathBuf::from(d);
    }
    app_data_dir().join("kmp-v2.db")
}

/// 出货词库文件 `kmp-wn.db` 的位置（**找不到就返回 None，功能静默关闭**）。
///
/// 为什么不用 Tauri 的 `resource_dir()`：它要 `AppHandle`，而本文件是纯函数层，
/// 且**安卓上它返回 `asset://localhost/` URI 而不是文件路径**（实测
/// `tauri-2.11.5/src/path/desktop.rs:227`），sqlite 打不开。
///
/// 取值顺序（前三档都是"文件真的在那儿"才认）：
/// 1. env `KMP_WORDNET_DB` —— 自检/探针用来指向测试库；
/// 2. 可执行文件旁边的 `resources/kmp-wn.db` —— **装好的 App 走这档**
///    （`tauri.conf.json` 的 `bundle.resources` 把它打到 ```<安装目录>/resources/```）；
/// 3. 源码树 `src-tauri/resources/kmp-wn.db` —— **cargo run / cargo test 走这档**
///    （开发态没有 bundle 那一步，资源不会被搬去 target/debug）；
/// 4. 应用数据目录 `kmp-wn.db` —— 留给以后"用户自己放一份"的口子。
///
/// ⚠ 安卓/iOS 走下面另一个分支：从 App 私有目录找（首次启动由 Kotlin 从 assets 拷出）。
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn wordnet_db_path() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("KMP_WORDNET_DB") {
        let p = PathBuf::from(d);
        return if p.is_file() { Some(p) } else { None };
    }
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("resources").join("kmp-wn.db"));
            // Windows 安装包有时把资源放在 exe 同级的 resources 上一层
            if let Some(up) = dir.parent() {
                cands.push(up.join("resources").join("kmp-wn.db"));
            }
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        cands.push(PathBuf::from(manifest).join("resources").join("kmp-wn.db"));
    }
    cands.push(app_data_dir().join("kmp-wn.db"));
    cands.into_iter().find(|p| p.is_file())
}

/// 安卓/iOS：词库从 **App 私有目录**里找（由 `MainActivity.kt` 首次启动时从 APK
/// 的 assets 里拷出来）。
///
/// ★ 2026-10-23（master m00450「待定2：把词库带上安卓」）── 这里原来恒返回 `None`。
///
/// 为什么必须"先拷出来"：安卓上 `bundle.resources` 的资源是 **APK 内的 assets**，
/// Tauri 的 `resource_dir()` 返回的是 `asset://localhost/` 这类 URI 前缀而不是文件
/// 路径（`tauri-2.11.5/src/path/desktop.rs:227`、`PathPlugin.kt:20`），sqlite 打不开。
/// 官方文档的原话是「copy the contents out manually」——
/// 所以拷贝这一步在 Kotlin 侧做（`MainActivity.kt` 的 `ensureWordnetDb()`），
/// 这里只负责**在文件真的存在时**把它交给词库。
///
/// ⚠ 路径必须与 Kotlin 侧**逐字一致**：`Context.getDataDir()` 即应用私有数据根，
///   **不是** `filesDir`（那个多一层 `/files`）。两边不一致的症状极其隐蔽 ——
///   词库明明拷进去了，Rust 永远找不到、静默不分类。
///   与 `app_data_dir()` 的关系：启动时 `bind_app_data_root()` 已把
///   `KMP_APP_DATA` 设成 `app.path().app_data_dir()`，而安卓上它解析到同一个
///   `getDataDir()`（`tauri-2.11.5/src/path/android.rs:137`）⇒ 直接复用 `app_data_dir()`
///   就是"两边写死成同一处"，不用另抄一份路径拼装逻辑。
///
/// 文件不存在（老版本 App 没拷过 / 拷贝失败）⇒ 返回 `None`，词库功能静默关闭，
/// 学科退化成"只用模型给的 card_domain"（这是 App 一直以来的行为，不会更差）。
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn wordnet_db_path() -> Option<PathBuf> {
    let p = app_data_dir().join("kmp-wn.db");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// 出货学科名词树 `domain-tree.json` 的位置（**找不到就返回 None，功能静默关闭**）。
///
/// 指令一百零五（2026-11-11，master 拍板"树应该是应用自带的"）：树是**产品自带的骨架**，
/// 29 个学科 / 4661 个专业名词，随安装包出货（`tauri.conf.json` 的 `bundle.resources`）。
/// 用户机上**不造树、不联网**，只是把这份固定内容读进库。
///
/// 取值顺序与 `wordnet_db_path()` **逐条对齐**（同一个坑不能踩两次）：
/// 1. env `KMP_DOMAIN_TREE` —— 自检 / 单测用来指向测试树；
/// 2. 可执行文件旁边的 `resources/domain-tree.json` —— **装好的 App 走这档**；
/// 3. 源码树 `src-tauri/resources/domain-tree.json` —— **cargo run / cargo test 走这档**
///    （开发态没有 bundle 那一步，资源不会被搬去 target/debug）；
/// 4. 应用数据目录 `domain-tree.json` —— 留一个"用户想换一份"的口子。
///
/// ⚠ 与词库同一理由不用 `resource_dir()`：它要 `AppHandle`，且安卓上返回
///   `asset://localhost/` URI 而不是文件路径。
///
/// ★ 2026-11-20（master 拍板「①=A 平板也要有学科树」）── 安卓/iOS 走下面另一个分支，
///   与 `wordnet_db_path()` 完全同一套办法：首次启动由 Kotlin 从 APK 的 assets 拷出。
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn domain_tree_path() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("KMP_DOMAIN_TREE") {
        let p = PathBuf::from(d);
        return if p.is_file() { Some(p) } else { None };
    }
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("resources").join("domain-tree.json"));
            // 安装包有时把资源放在 exe 同级的 resources 上一层（与词库同款兜底）
            if let Some(up) = dir.parent() {
                cands.push(up.join("resources").join("domain-tree.json"));
            }
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        cands.push(PathBuf::from(manifest).join("resources").join("domain-tree.json"));
    }
    cands.push(app_data_dir().join("domain-tree.json"));
    cands.into_iter().find(|p| p.is_file())
}

/// 安卓/iOS：学科名词树从 **App 私有目录**里找（由 `MainActivity.kt` 首次启动时从
/// APK 的 assets 里拷出来）。
///
/// ★ 2026-11-20（master 拍板「平板上学科树要真能用」）── 这里原来与词库一样没有安卓
/// 分支，于是安卓上恒返回 `None` ⇒ `domain_tree::bootstrap()` 打一行
/// 「未找到随包学科树，学科树功能关闭」就静默降级。
///
/// 为什么不能直接在 assets 里读：安卓上 `bundle.resources` 的资源是 **APK 内的 assets**，
/// Tauri 的 `resource_dir()` 返回 `asset://localhost/` 这类 URI 前缀而不是文件路径，
/// 而 `domain_tree.rs` 是用 `std::fs::read_to_string()` 读的 ⇒ 读不到。
/// 官方文档原话是「copy the contents out manually」—— 拷贝在 Kotlin 侧做
/// （`MainActivity.kt` 的 `ensureBundledResources()`），这里只负责**在文件真的存在时**
/// 把它交给学科树。
///
/// ⚠ 路径必须与 Kotlin 侧**逐字一致**：`Context.getDataDir()` 即应用私有数据根，
///   **不是** `filesDir`。两边不一致的症状极隐蔽 —— 文件明明拷进去了、Rust 永远找不到，
///   表现为「功能静默关闭」。与 `wordnet_db_path()` 共用同一条 `app_data_dir()` 就对了。
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn domain_tree_path() -> Option<PathBuf> {
    let p = app_data_dir().join("domain-tree.json");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// 出货学科卡正文 `subject-cards.json` 的位置（**找不到就返回 None，功能静默关闭**）。
///
/// 指令一百零七（2026-11-12，master 拍板"随包预置、用户装好就有"）：
/// 29 个学科各一段说明，随安装包出货（`tauri.conf.json` 的 `bundle.resources`）。
/// 用户机上**不生成、不联网**，只是把这份固定内容读进库。
///
/// 取值顺序与 `domain_tree_path()` **逐条对齐**（同一个坑不能踩两次）：
/// 1. env `KMP_SUBJECT_CARDS` —— 自检 / 单测用来指向测试文件；
/// 2. 可执行文件旁边的 `resources/subject-cards.json` —— 装好的 App 走这档；
/// 3. 上一级的 `resources/subject-cards.json` —— 某些安装器把资源放在 exe 同级的上一层；
/// 4. 源码树 `src-tauri/resources/subject-cards.json` —— cargo run / cargo test 走这档；
/// 5. 应用数据目录 `subject-cards.json` —— 留一个"用户想换一份"的口子。
///
/// 文件不存在 ⇒ 返回 None ⇒ 学科卡功能静默关闭，图谱照常（只是学科点还是老样子）。
///
/// ★ 2026-11-20（master 拍板）── 安卓/iOS 走下面另一个分支，与 `domain_tree_path()`
///   同一套办法：首次启动由 Kotlin 从 assets 拷到 App 私有目录。
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn subject_cards_path() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("KMP_SUBJECT_CARDS") {
        let p = PathBuf::from(d);
        return if p.is_file() { Some(p) } else { None };
    }
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("resources").join("subject-cards.json"));
            if let Some(up) = dir.parent() {
                cands.push(up.join("resources").join("subject-cards.json"));
            }
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        cands.push(PathBuf::from(manifest).join("resources").join("subject-cards.json"));
    }
    cands.push(app_data_dir().join("subject-cards.json"));
    cands.into_iter().find(|p| p.is_file())
}

/// 安卓/iOS：学科卡正文从 **App 私有目录**里找（由 `MainActivity.kt` 首次启动时从
/// APK 的 assets 里拷出来）。
///
/// ★ 2026-11-20（master 拍板「平板上学科卡也要真能用」）── 理由与 `domain_tree_path()`
/// 的安卓分支逐字相同（assets 不是文件路径、`std::fs` 读不到、必须靠 Kotlin 先拷出来）。
///
/// ⚠ 与 Kotlin 侧的 `dataDir` 必须一致，不要写成 `filesDir`。
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn subject_cards_path() -> Option<PathBuf> {
    let p = app_data_dir().join("subject-cards.json");
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// 「关键词向量」模型的资产目录（**四件套必须在同一个目录里**）。
///
/// 指令一百零九（2026-11-12，master m08856 拍板"打进去"）：
/// 本机自己算关键词向量，不联网。要的东西一共 34.26 MB，四件：
/// - `model_quantized.onnx` —— 微调 + int8 量化后的 bge-small-zh（512 维、4 层）；
/// - `onnxruntime.dll` —— ONNX 运行库（11.0 MB，版本 1.20.1，满足 `ort` 要求的 API 17）；
/// - `vocab.txt` —— BERT 词表 21128 条（分词器自己实现，不引 `tokenizers` crate）；
/// - `config.json` —— 只用来读 `hidden_size`，方便以后换模型时不改代码。
///
/// 为什么返回的是**目录**而不是某个文件：四件必须配套，缺一件整个功能都不能用；
/// 上层 `keyword_embed::bootstrap()` 拿到目录后自己逐个查，缺哪个就报哪个（日志里能看出来）。
///
/// 取值顺序与 `domain_tree_path()` / `subject_cards_path()` **逐条对齐**：
/// 1. env `KMP_EMBED_DIR` —— 自检 / 单测 / 想换一份模型时用；
/// 2. 可执行文件旁边的 `resources/embed/` —— 装好的 App 走这档；
/// 3. 上一级的 `resources/embed/` —— 个别安装器的资源布局；
/// 4. 源码树 `src-tauri/resources/embed/` —— cargo run / cargo test 走这档；
/// 5. 应用数据目录 `embed/` —— 留一个"用户想换模型"的口子。
///
/// **判定标准是"目录里真的有模型文件"**，不是"目录存在" ——
/// 空目录（比如打包漏了资源只建了文件夹）必须当作找不到，否则功能会假装可用然后每次算向量都失败。
pub fn embed_dir() -> Option<PathBuf> {
    fn usable(dir: &PathBuf) -> bool {
        dir.join("model_quantized.onnx").is_file() && dir.join("vocab.txt").is_file()
    }
    if let Ok(d) = std::env::var("KMP_EMBED_DIR") {
        let p = PathBuf::from(d);
        return if usable(&p) { Some(p) } else { None };
    }
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("resources").join("embed"));
            if let Some(up) = dir.parent() {
                cands.push(up.join("resources").join("embed"));
            }
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        cands.push(PathBuf::from(manifest).join("resources").join("embed"));
    }
    cands.push(app_data_dir().join("embed"));
    cands.into_iter().find(|p| usable(p))
}

/// Vault 根（env `KMP_VAULT_ROOT` > 设置 `vault_path`）；两档都不命中时返回 **`None`**
/// ——「默认 fallback」由上层 `vault_io::vault_root()` 负责（它落到 `app_data/vault`）。
/// 用于既有 md 卡只读兼容。
pub fn vault_root() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("KMP_VAULT_ROOT") {
        return Some(PathBuf::from(d));
    }
    if let Some(p) = crate::settings::get_vault_path() {
        return Some(PathBuf::from(p));
    }
    None
}

/// 记卡目录（env KMP_VAULT_CARDS > vault_root 的子目录约定名；未配置返回 None）。
/// 子目录名沿用既有约定（旧 Vault 数据只读兼容，不做迁移）。
pub fn cards_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("KMP_VAULT_CARDS") {
        return Some(PathBuf::from(d));
    }
    vault_root().map(|r| r.join("认知卡片"))
}

/// 确保目录存在（幂等），失败仅记日志不 panic。
pub fn ensure_dir(p: &PathBuf) {
    if let Err(e) = std::fs::create_dir_all(p) {
        // 指令九十六：原先走 tracing::warn!（tracing 全仓仅此一处引用，已移除该依赖），
        // 收回本项目统一日志出口。
        crate::log(&format!("[DIRS] 创建目录失败 {}: {}", p.display(), e));
    }
}

/// 单次扫盘最多进多少个目录（防"向上几层就是整个盘"时无界遍历）。
/// 实测参考：PowerShell 遍历本机 D 盘 22.7 万目录约 111s（≈2000 目录/s），
/// Rust `read_dir` 更快，故 1 万目录在最坏情况下也只是秒级、必然收敛。
const FALLBACK_MAX_DIRS: usize = 10_000;
/// 源码树扫描上限（正常的 `KmpProbe/` 目录只有几十个目录）。
const DEV_MAX_DIRS: usize = 5_000;
/// 递归深度上限（`KmpProbe/bin/Debug/net8.0-…/win-x64` 也才 5 层）。
const MAX_SCAN_DEPTH: usize = 8;

/// 探针可执行定位（指令六十八 · 不 hardcode 任何 bin 子路径）。
///
/// ★ 方案一（2026-11-10，master 拍板「选 41 MB，现在就动手」）：
///   **先看随包资源，再看源码树，最后才兜底扫盘。**
///
/// 为什么必须改：改动前只有一档「向上 5 层逐层递归扫」。安装版 exe 在
/// `D:\Desktop\KMP\`，向上第 3 层就是 `D:\` ⇒ 每次冷启都递归整个 D 盘
/// （实测 22.7 万目录 / 111 秒），而看门狗首拉是**同步**的 ⇒ 启动后 3~7 分钟
/// 探针才被拉起；期间每次圈选只重试 1.4 秒就放弃 ⇒ 界面上是一片「探针未响应」。
///
/// 取值顺序（前四档都是"文件真的在那儿"才认）：
/// 1. env `KMP_PROBE_EXE` —— 自检/排障显式指定；
/// 2. **随包资源** `<exe 同级>/resources/KmpProbe/KmpProbe.exe` —— **装好的 App 走这档**
///    （`tauri.conf.json` 的 `bundle.resources` 把 `resources/KmpProbe/` 打到
///    `<安装目录>/resources/KmpProbe/`，与 `wordnet_db_path` 的 `resources/kmp-wn.db` 同款）；
/// 3. **源码树** 向上逐层找名为 `KmpProbe` 的目录 —— **cargo run / cargo test 走这档**
///    （覆盖 multi-targeting 的 bin\Debug\…\bin\Release\… 多目录漂移，按 mtime 取最新）；
/// 4. 兜底扫盘（保留旧行为，但加了三道保险：**深度上限、目录数上限、跳过更多重型目录**），
///    仅在前三档都不命中时执行，**必然在有限步数内结束**。
pub fn probe_exe() -> Option<PathBuf> {
    let t0 = std::time::Instant::now();
    // ── 1) env 显式指定 ──────────────────────────────────────────────
    if let Ok(p) = std::env::var("KMP_PROBE_EXE") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            crate::log(&format!("[DIRS][probe] 命中 env KMP_PROBE_EXE {}", pb.display()));
            return Some(pb);
        }
    }
    // ── 2) 随包资源直连（安装版：O(1)，毫秒级）──────────────────────
    for c in bundled_probe_candidates() {
        if c.is_file() {
            crate::log(&format!(
                "[DIRS][probe] 命中随包资源 {} 定位耗时={}ms",
                c.display(),
                t0.elapsed().as_millis()
            ));
            return Some(c);
        }
    }
    // ── 3) 源码树：只在"确实存在 KmpProbe 目录"的那一层下递归 ────────
    let mut best: Option<(PathBuf, std::time::SystemTime)> = None;
    for root in dev_probe_roots() {
        scan_newest_probe_exe(&root, DEV_MAX_DIRS, MAX_SCAN_DEPTH, &mut best);
    }
    if let Some((p, _)) = &best {
        crate::log(&format!(
            "[DIRS][probe] 命中源码树 {} 定位耗时={}ms",
            p.display(),
            t0.elapsed().as_millis()
        ));
        return Some(p.clone());
    }
    // ── 4) 兜底扫盘（有限步数；命中即停，不再扫更大的根）────────────
    for root in ancestor_roots() {
        scan_newest_probe_exe(&root, FALLBACK_MAX_DIRS, MAX_SCAN_DEPTH, &mut best);
        if best.is_some() {
            break;
        }
    }
    match best {
        Some((p, _)) => {
            crate::log(&format!(
                "[DIRS][probe] 兜底扫盘命中 {} 定位耗时={}ms",
                p.display(),
                t0.elapsed().as_millis()
            ));
            Some(p)
        }
        None => {
            crate::log(&format!(
                "[DIRS][probe] 未找到 KmpProbe.exe 定位耗时={}ms（可设 KMP_PROBE_EXE 指定）",
                t0.elapsed().as_millis()
            ));
            None
        }
    }
}

/// 随包资源的探针候选（安装版；`bundle.resources` 里的 `resources/KmpProbe/`）。
fn bundled_probe_candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("resources").join("KmpProbe").join("KmpProbe.exe"));
            v.push(dir.join("KmpProbe").join("KmpProbe.exe"));
            // Windows 安装包有时把资源放在 exe 同级的上一层（与 wordnet_db_path 同款兜底）
            if let Some(up) = dir.parent() {
                v.push(up.join("resources").join("KmpProbe").join("KmpProbe.exe"));
            }
        }
    }
    v
}

/// 开发态的探针目录：只认"祖先层里真的有个叫 `KmpProbe` 的目录"，递归面极小。
fn dev_probe_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(PathBuf::from);
        for _ in 0..5 {
            let Some(d) = dir.take() else { break };
            let cand = d.join("KmpProbe");
            if cand.is_dir() {
                roots.push(cand);
                break;
            }
            dir = d.parent().map(PathBuf::from);
        }
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        let m = PathBuf::from(manifest);
        for cand in [m.join("KmpProbe"), m.join("..").join("KmpProbe")] {
            if cand.is_dir() && !roots.iter().any(|r| r == &cand) {
                roots.push(cand);
            }
        }
    }
    roots
}

/// 兜底扫盘的根：可执行文件向上 5 层（旧行为，仅在 1~3 档全不命中时才走到）。
fn ancestor_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(PathBuf::from);
        for _ in 0..5 {
            if let Some(d) = dir.take() {
                roots.push(d.clone());
                dir = d.parent().map(PathBuf::from);
            }
        }
    }
    roots
}

/// 是否跳过该目录（名字匹配即不进去）。
///
/// 比改动前多跳了 `obj` / `.pnpm-store` / `appdata` / `windowsapps` 等 ——
/// 实测本机 D 盘 `.pnpm-store` 里躺着两套 KmpProbe 源码树，
/// 正是"扫盘越扫越久、还容易挑到别的项目旧 exe"的来源。
fn is_skip_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "node_modules"
            | ".git"
            | "target"
            | "dist"
            | "build"
            | "obj"
            | "_assets"
            | ".pnpm-store"
            | "appdata"
            | "windowsapps"
            | "$recycle.bin"
            | "system volume information"
            | ".cache"
            | ".vs"
            | "vcpkg"
    )
}

/// 是否探针可执行：扩展名 exe（忽略大小写）+ 文件名含 `KmpProbe`。
fn is_probe_exe(p: &std::path::Path) -> bool {
    p.extension()
        .map(|x| x.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
        && p.file_name()
            .map(|n| n.to_string_lossy().contains("KmpProbe"))
            .unwrap_or(false)
}

/// 在 `root` 下做**有界**深度优先，把 mtime 最新的探针 exe 累加进 `best`。
fn scan_newest_probe_exe(
    root: &std::path::Path,
    max_dirs: usize,
    max_depth: usize,
    best: &mut Option<(PathBuf, std::time::SystemTime)>,
) {
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut visited = 0usize;
    while let Some((d, depth)) = stack.pop() {
        visited += 1;
        if visited > max_dirs {
            crate::log(&format!(
                "[DIRS][probe] 扫盘达到上限 {} 个目录，停止（root={}）",
                max_dirs,
                root.display()
            ));
            break;
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let skip = p
                    .file_name()
                    .map(|n| is_skip_dir(&n.to_string_lossy()))
                    .unwrap_or(false);
                if depth < max_depth && !skip {
                    stack.push((p, depth + 1));
                }
            } else if is_probe_exe(&p) {
                let mtime = std::fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                if best.as_ref().map(|(_, t)| mtime > *t).unwrap_or(true) {
                    *best = Some((p, mtime));
                }
            }
        }
    }
}

/// 悬浮球位置文件（指令七十 T03：持久化走 kmp_dirs，虚拟屏坐标，禁止硬编码路径）。
pub fn ball_pos_path() -> PathBuf {
    let dir = app_data_dir().join("ball");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("pos.json")
}

/// 读悬浮球位置（不存在/损坏 → None，由调用方回默认位）。
pub fn load_ball_pos() -> Option<(i32, i32)> {
    let raw = std::fs::read_to_string(ball_pos_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some((v.get("x")?.as_i64()? as i32, v.get("y")?.as_i64()? as i32))
}

/// 写悬浮球位置（失败静默）。
pub fn save_ball_pos(x: i32, y: i32) {
    let m = serde_json::json!({ "x": x, "y": y });
    let _ = std::fs::write(ball_pos_path(), serde_json::to_string(&m).unwrap_or_default());
}

/// 会话面板浮窗位置文件（2026-10-23 第 3 批 3.4：面板改成系统浮窗后要能记住位置）。
///
/// ⚠ 与 `ball_pos` **分开存**：球位是"虚拟屏坐标"（Kotlin 侧 SharedPreferences 之外
///   还有这份），面板位是"物理像素左上角 + 屏幕尺寸快照"。两者坐标系不同，
///   合一个文件将来必然被误读。
/// ⚠ 存 `screen`（屏幕物理尺寸）是为了下次打开时能判断"换过屏幕/转过方向了吗"——
///   屏幕变了就回默认右下角，否则会把面板放到屏外（用户会以为"面板坏了打不开"）。
pub fn panel_pos_path() -> PathBuf {
    let dir = app_data_dir().join("panel");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("pos.json")
}

/// 读面板浮窗位置 `(x, y, screen_w, screen_h)`（物理像素；不存在/损坏 → None）。
pub fn load_panel_pos() -> Option<(i32, i32, i32, i32)> {
    let raw = std::fs::read_to_string(panel_pos_path()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some((
        v.get("x")?.as_i64()? as i32,
        v.get("y")?.as_i64()? as i32,
        v.get("screen_w")?.as_i64()? as i32,
        v.get("screen_h")?.as_i64()? as i32,
    ))
}

/// 写面板浮窗位置（失败静默 —— 记不住位置不该让"打开面板"失败）。
pub fn save_panel_pos(x: i32, y: i32, screen_w: i32, screen_h: i32) {
    let m = serde_json::json!({ "x": x, "y": y, "screen_w": screen_w, "screen_h": screen_h });
    let _ = std::fs::write(
        panel_pos_path(),
        serde_json::to_string(&m).unwrap_or_default(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 指令七十 T03：悬浮球位置写读回环（走 kmp_dirs，虚拟屏坐标）。
    ///
    /// ★ B11（2026-10-11）：改写**进程级** `KMP_APP_DATA`，必须取统一 env 租约 ——
    ///   否则与同进程并行的其它用例串台（`cargo test` 默认多线程）。
    #[test]
    fn ball_pos_roundtrip() {
        let _env = crate::vault_io::lease_test_env();
        let tmp = std::env::temp_dir().join(format!("kmp_dirs_test_{}", std::process::id()));
        let _ = std::env::set_var("KMP_APP_DATA", &tmp);
        save_ball_pos(320, 640);
        assert_eq!(load_ball_pos(), Some((320, 640)));
        save_ball_pos(-100, 50);
        assert_eq!(load_ball_pos(), Some((-100, 50)));
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::env::remove_var("KMP_APP_DATA");
    }

    /// 2026-10-23（第 3 批 3.4）：面板浮窗位置写读回环（物理像素 + 屏幕快照）。
    #[test]
    fn panel_pos_roundtrip() {
        let _env = crate::vault_io::lease_test_env();
        let tmp = std::env::temp_dir().join(format!("kmp_panel_pos_{}", std::process::id()));
        let _ = std::env::set_var("KMP_APP_DATA", &tmp);
        assert_eq!(load_panel_pos(), None, "初始必须为空（不许凭空有默认值）");
        save_panel_pos(120, 340, 1600, 2560);
        assert_eq!(load_panel_pos(), Some((120, 340, 1600, 2560)));
        save_panel_pos(0, 0, 1080, 1920);
        assert_eq!(load_panel_pos(), Some((0, 0, 1080, 1920)));
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::env::remove_var("KMP_APP_DATA");
    }

    #[test]
    fn dirs_never_hardcode() {        // 各默认值不得出现字面旧库路径/绝对盘符（白盒回归：防止未来误引入）
        let old_lib = format!("knowledge-{}", "vault");
        let defaults = [
            app_data_dir().to_string_lossy().into_owned(),
            screenshots_dir().to_string_lossy().into_owned(),
            db_path().to_string_lossy().into_owned(),
            backup_dir().to_string_lossy().into_owned(),
        ];
        for d in defaults {
            assert!(!d.contains(&old_lib), "出现旧库字面: {d}");
        }
    }

    /// ★ 方案一（2026-11-10）：随包资源必须是**第一档**（env 之后、源码树之前）。
    ///
    /// 这条断言守的是本次故障的根因：安装版的探针在 `<exe>/resources/KmpProbe/`，
    /// 若定位链不先看它，就会退化成"向上 5 层递归扫盘"（安装版向上第 3 层就是盘符根，
    /// 实测 22.7 万目录 / 111 秒）。
    #[test]
    fn bundled_probe_candidates_prefer_install_resources() {
        let cands = bundled_probe_candidates();
        assert!(!cands.is_empty(), "必须至少给出一档随包候选路径");
        let first = cands[0].to_string_lossy().replace('\\', "/");
        assert!(
            first.ends_with("resources/KmpProbe/KmpProbe.exe"),
            "第一档必须是 <exe同级>/resources/KmpProbe/KmpProbe.exe，实际: {first}"
        );
    }

    /// 兜底扫盘必须有界：跳过名单要覆盖"实测拖慢扫盘"的那几个大目录。
    #[test]
    fn skip_dirs_cover_heavy_dirs() {
        for name in [
            "node_modules",
            "target",
            "obj",
            ".pnpm-store",
            "AppData",
            "WindowsApps",
            "$RECYCLE.BIN",
        ] {
            assert!(is_skip_dir(name), "必须跳过 {name}（否则兜底扫盘会退化）");
        }
        // 正常目录不许被误跳
        for name in ["KmpProbe", "bin", "Debug", "net8.0-windows10.0.19041.0"] {
            assert!(!is_skip_dir(name), "不该跳过 {name}");
        }
    }

    /// 探针识别规则：扩展名 exe（忽略大小写）+ 文件名含 KmpProbe。
    #[test]
    fn is_probe_exe_matches_only_probe() {
        use std::path::Path;
        assert!(is_probe_exe(Path::new("KmpProbe.exe")));
        assert!(is_probe_exe(Path::new("KmpProbe.EXE")));
        assert!(is_probe_exe(Path::new("x/KmpProbe/bin/Debug/KmpProbe.exe")));
        assert!(!is_probe_exe(Path::new("KmpProbe.dll")));
        assert!(!is_probe_exe(Path::new("kmp-app.exe")));
        assert!(!is_probe_exe(Path::new("KmpProbe")));
    }
}
