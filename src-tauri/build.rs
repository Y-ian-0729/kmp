use std::path::Path;
use std::process::Command;

/// 构建期把「我是哪个 commit 编出来的」编进二进制。
///
/// 存在理由（实测痛点）：用户曾长期在跑一个 3.5 小时前的旧构建却不自知 ——
/// 仓库里同时存在多个 `target/debug/kmp-app.exe`（不同仓库/工作树各一份），
/// 文件名完全相同，无任何办法分辨当前运行的是哪一版。
/// 现在启动日志第一行、托盘提示、`kmp-cli version` 都会报出 commit，
/// 于是「我在跑哪一版」从**靠记忆**变成**靠自证**。
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let commit = git(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_else(|| "unknown".into());
    // 只把**已跟踪文件的改动**算作 dirty：未跟踪文件（临时产物、个人脚本）不影响构建产物，
    // 若把它们也算进去，这个标志会恒为真、从而失去信号价值。
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let branch = git(&["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_else(|| "unknown".into());

    println!("cargo:rustc-env=KMP_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=KMP_BUILD_BRANCH={branch}");
    println!(
        "cargo:rustc-env=KMP_BUILD_DIRTY={}",
        if dirty { "dirty" } else { "clean" }
    );

    // 让 commit 变化能真正触发重编。
    //
    // ★ 踩过的坑：只监听 `.git/HEAD` **不够**。提交/合并/切分支只改
    //   `refs/heads/<branch>`（或 packed-refs），而 `.git/HEAD` 文件本身的内容始终是
    //   `ref: refs/heads/<branch>`、mtime 不变 → cargo 认为 build.rs 的输入没变、
    //   不重跑 → 嵌入的是**旧 commit**。实测：engine 已到 8357068，二进制仍报 e16ea12。
    //   一个会撒谎的版本号比没有版本号更糟，所以这里把 ref 文件与 packed-refs 一并监听。
    println!("cargo:rerun-if-changed=build.rs");
    let git_dir = git(&["rev-parse", "--absolute-git-dir"]);
    let common_dir = git(&["rev-parse", "--git-common-dir"]);
    if let Some(gd) = &git_dir {
        println!("cargo:rerun-if-changed={gd}/HEAD");
    }
    // refs 实际落在 common dir（linked worktree 下与 git_dir 不同）
    let refs_root = common_dir
        .clone()
        .map(std::path::PathBuf::from)
        .map(|p| {
            if p.is_absolute() {
                p
            } else {
                // --git-common-dir 可能是相对路径（相对仓库根）
                let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
                std::path::PathBuf::from(manifest).join(p)
            }
        })
        .or_else(|| git_dir.clone().map(std::path::PathBuf::from));
    if let Some(root) = refs_root {
        println!("cargo:rerun-if-changed={}/packed-refs", root.display());
        if !branch.is_empty() && branch != "HEAD" {
            println!(
                "cargo:rerun-if-changed={}/refs/heads/{}",
                root.display(),
                branch
            );
        }
    }

    // ── 前端产物也是构建输入（Cycle 36 实测）──────────────────────────────
    //
    // `tauri.conf.json` 里的 `beforeBuildCommand: "pnpm build"` **只有 Tauri CLI
    // （`tauri dev` / `tauri build`）才会执行**。而本项目的验收流程是
    // `pnpm build && cargo build` —— 裸 `cargo build` 既不会重建前端，
    // **也不会发现 dist 变了**：`dist/` 不在任何 `rerun-if-changed` 里，
    // 于是 cargo 认为"无事发生"，直接把**上一次编译时读到的资源**留在二进制里。
    //
    // 后果与上面那条 commit 的坑**完全同源**：`pnpm build` 之后跑 `cargo build`，
    // **版本号是新的、界面是旧的** —— 又一条"会撒谎的版本号"。
    //
    // 实测记录（精确到做了什么）：
    //   · 只改 dist（追加 200KB 不可压缩数据）+ `cargo build`（**已声明 dist 为输入后**）
    //     → 体积 +155648 字节、md5 改变 ⇒ 确实会重嵌；
    //   · 同一实验在**声明之前**做（追加 4000 字节并 touch 源码）→ 体积 0 变化。
    //     ⚠️ 那个"0 变化"**不能单独作为证据**：dist 在常量池里是压缩存储，
    //        4000 字节高度可压缩数据经压缩 + 页对齐后可能真的不改变文件大小。
    //        换 200KB **不可压缩随机数据**才拿到可判读的信号。
    //   方法学：**验证"有没有变"时，扰动必须大于对齐/压缩的噪声底**；
    //           debug 二进制因**增量编译**不可复现 → **md5 不能当等价判据，体积才是**。
    //
    // ⚠️ 必须**逐个文件**声明：cargo 的 `rerun-if-changed=<目录>` 只监听该目录项本身，
    //    不递归到子目录 —— 只写 `dist/` 会漏掉 `dist/assets/*`（恰是会变的那部分）。
    fn watch_dir(dir: &std::path::Path, depth: u32) {
        if depth > 4 {
            return;
        }
        println!("cargo:rerun-if-changed={}", dir.display());
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    watch_dir(&p, depth + 1);
                } else {
                    println!("cargo:rerun-if-changed={}", p.display());
                }
            }
        }
    }
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let dist = std::path::Path::new(&manifest_dir).join("../dist");
    if dist.is_dir() {
        watch_dir(&dist, 0);
    } else {
        // ── 干净 clone 上没有 dist/（Cycle 37 实测）────────────────────────────
        // `tauri::generate_context!()` 在**宏展开期**就要求 `frontendDist` 指向的
        // 路径存在，否则直接 proc macro panic：
        //     help: message: The `frontendDist` configuration is set to
        //     `"../dist"` but this path doesn't exist
        // 于是「刚 clone 下来想跑 `cargo test --lib`」这条最短路径会失败，
        // 而它本不该有前置条件：单元测试根本不加载前端。
        //
        // 这里塞一个占位 index.html 让宏过得去，并**明确告诉**使用者它是占位。
        // 真实构建（`pnpm build`）会清空并重写 dist，占位不会混进产物。
        let _ = std::fs::create_dir_all(&dist);
        let stub = dist.join("index.html");
        let _ = std::fs::write(
            &stub,
            "<!doctype html><meta charset=\"utf-8\"><title>KMP</title>\
             <p>占位文件：未执行前端构建（pnpm build）。",
        );
        println!(
            "cargo:warning=dist/ 不存在，已放占位页 {}。\
             单元测试不受影响；要真正运行应用请先 `pnpm build`。",
            stub.display()
        );
    }

    // ── 测试目标缺少 comctl32 v6 清单（2026-09-23 实测踩坑）────────────────────
    // 现象：`cargo test --test <name>` 的可执行文件以 0xC0000139
    //       (STATUS_ENTRYPOINT_NOT_FOUND) 退出，**一个字节的输出都没有** ——
    //       看起来像"测试没跑"，实际是 Windows 加载器在 main() 之前就失败了。
    // 证据：PE 导入表比对 —— 集成测试 exe 导入 comctl32.dll，bin 单元测试 exe 不导入。
    // 原因：tauri 的窗口代码静态引用 comctl32 v6 的导出（TaskDialogIndirect 等）；
    //       没有清单时 Windows 装载 comctl32 **v5**，找不到这些导出 → 加载失败。
    //       主程序有清单（tauri-winres 注入），**测试目标没有** ——
    //       cargo 的 `rustc-link-arg` 不作用于 test target。
    // 上游同款解法：tauri-2.11.5/build.rs:487 `embed_manifest_for_tests`
    //       （只在 tauri 自己的 workspace 下启用，下游 crate 要自己补）。
    // ⚠ 必须用 `-tests` 变体：写成 `rustc-link-arg` 会连产品二进制一起改。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let tests_manifest =
            std::path::Path::new(&manifest_dir).join("tests-windows-manifest.xml");
        println!("cargo:rerun-if-changed={}", tests_manifest.display());
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTINPUT:{}",
            tests_manifest.display()
        );
    }

    // ── 自检门禁（B1 · 2026-10-11，审计报告 §11.2 B1 / 决策 D1-a）──────────────
    //
    // 发一个自定义 cfg `kmp_selftest`，门禁整条自检链路（命令注册 / ENV 分发 /
    // 触发文件口）。判定：**debug 或显式 --features selftest** ⇒ 开。
    //
    // 为什么判定放 build.rs 而不是 `Cargo.toml` 的 `default = [..., "selftest"]`：
    //   Cargo **不能**按 profile 改变 default feature —— 写进 default 就等于
    //   debug 要的东西一并漏进 release，那不叫门禁。build.rs 看得见 profile。
    //
    // 为什么**必须**让 debug 默认开（本设计最硬的约束）：
    //   `start-kmp.cmd:59` 是裸 `cargo build`（debug、不带 --features），而仓库里
    //   60+ 个脚本驱动 `target\debug\kmp-app.exe` 并靠 `KMP_*_SELFTEST=1` 触发
    //   ⇒ debug 一旦默认关，全部既有运行期自检会**静默退化成空操作** ——
    //   比编译失败更糟（红变绿）。
    //
    // 实测（cargo 1.98.1，_scratch/cfgtest）：
    //   · debug                       → CARGO_CFG_DEBUG_ASSERTIONS=Ok("")   ⇒ ON
    //   · release                     → CARGO_CFG_DEBUG_ASSERTIONS=NotPresent ⇒ OFF
    //   · release --features selftest → CARGO_FEATURE_SELFTEST=Ok("1")      ⇒ ON
    //   ★ 同时实测：`CARGO_CFG_TEST` 在 `cargo test` 下**也是 NotPresent**
    //     ⇒ 不能靠它把「cargo test --release」救回来（详见 B1 阶段二的说明）。
    //
    // ⚠ `cargo::rustc-check-cfg` 必须有，否则每个 `#[cfg(kmp_selftest)]` 都报
    //   `unexpected_cfgs`（rustc 1.80+ 默认开）。实测加了它就零告警。
    // ⚠ 用 `cargo::`（双冒号）形式；单冒号在 1.77+ 报 unknown key。
    let selftest_on = std::env::var("CARGO_CFG_DEBUG_ASSERTIONS").is_ok()
        || std::env::var("CARGO_FEATURE_SELFTEST").is_ok();
    if selftest_on {
        println!("cargo:rustc-cfg=kmp_selftest");
    }
    println!("cargo::rustc-check-cfg=cfg(kmp_selftest)");

    // ── 探针 exe：构建时自动准备（2026-11-12，master 拍板「方案二」）──────────
    ensure_probe_exe(&manifest_dir);

    // ── 参赛版的密钥种子（2026-11-24，代码评审发现「key 明文入库」后改）────
    emit_competition_secrets(&manifest_dir);

    tauri_build::build()
}

/// 把 `secrets.txt` 里的两把 key 编成**异或打散**的字节数组，生成到 `OUT_DIR`。
///
/// ── 为什么要有这一步（真实事故）──────────────────────────────────────────
/// 这两把 key 原先**明文**写在 `src/demo_bootstrap.rs` 里，而那个文件是入库的。
/// `obfstr!` 只在编译期打散，**源码里仍是明文** ⇒ 只要仓库转公开、换 remote、
/// 或给评委开权限，key 立刻全网可见；而且它已进了 git 历史，删源码也擦不掉。
///
/// ── 现在的形态 ───────────────────────────────────────────────────────────
/// key 只存在于 `src-tauri/secrets.txt`（`.gitignore` 已排除，永不入库）。
/// 打包时本函数读它、异或打散、把**密文数组**写进 `OUT_DIR/secrets_gen.rs`：
///   · 源码树里：一个字符都没有；
///   · `OUT_DIR` 里：只有密文，没有明文；
///   · 二进制里：与原来 `obfstr!` 同等强度的打散。
///
/// ── 与日常编译的关系（这点最重要）────────────────────────────────────────
/// 日常 `cargo build` / `cargo test` **不需要** `secrets.txt`：文件不存在时这里
/// 生成的是返回空串的桩，`demo_bootstrap` 只在 `--features competition` 下才引用
/// 它，两件事互不干扰。缺文件时**不报错**（否则 clone 下来就编不过），
/// 只在真正打参赛包时由 `build-competition.mjs` 前置检查拦一道。
fn emit_competition_secrets(manifest_dir: &str) {
    let src = Path::new(manifest_dir).join("secrets.txt");
    // 让「改了 secrets.txt」能真正触发重编 —— 否则换 key 后打出的还是旧包。
    println!("cargo:rerun-if-changed={}", src.display());

    let out_dir = match std::env::var("OUT_DIR") {
        Ok(d) => Path::new(&d).to_path_buf(),
        Err(_) => return,
    };
    let dst = out_dir.join("secrets_gen.rs");

    // 解析 `名字=值`，忽略空行与 `#` 注释。只在文件里取值，不做任何推导。
    let mut judge = String::new();
    let mut search = String::new();
    if let Ok(text) = std::fs::read_to_string(&src) {
        // 容错 UTF-8 BOM（用记事本或 PowerShell 存过就会带）
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim().to_string();
            match k.trim() {
                "judge_api_key" => judge = v,
                "search_api_key" => search = v,
                _ => {}
            }
        }
    }

    let mut out = String::new();
    out.push_str("// 由 build.rs 自动生成，勿手改。内容来自 src-tauri/secrets.txt（不入库）。\n");
    // `PRESENT` 只在测试与打包前置检查里读，正式编译时没有读取者 ——
    // 不加 allow 的话每次 `cargo check` 都会多一条 `constant PRESENT is never used`。
    out.push_str("#[allow(dead_code)]\n");
    out.push_str(&format!(
        "pub const PRESENT: bool = {};\n",
        if judge.is_empty() && search.is_empty() {
            "false"
        } else {
            "true"
        }
    ));
    out.push_str(&secret_fn("judge_api_key", &judge));
    out.push_str(&secret_fn("search_api_key", &search));

    // 与旧文件内容相同则不重写，避免无谓触发重编。
    let same = std::fs::read_to_string(&dst)
        .map(|old| old == out)
        .unwrap_or(false);
    if !same {
        let _ = std::fs::write(&dst, out);
    }
}

/// 生成一个「异或密文数组 + 解码函数」的小函数。
///
/// 异或系数固定为 0xA7：不是加密，只是让产物里搜不到连续的 `sk-`。
/// 真正保护 key 的是「它不在源码里、不在 git 里」。
fn secret_fn(name: &str, plain: &str) -> String {
    if plain.is_empty() {
        return format!("pub fn {name}() -> String {{ String::new() }}\n");
    }
    let bytes: Vec<String> = plain
        .bytes()
        .map(|b| format!("0x{:02x}", b ^ 0xA7))
        .collect();
    let upper = name.to_uppercase();
    format!(
        "const {upper}_X: [u8; {n}] = [{b}];\n\
         pub fn {name}() -> String {{\n    \
         {upper}_X.iter().map(|c| (c ^ 0xA7) as u8 as char).collect()\n}}\n",
        upper = upper,
        n = plain.len(),
        b = bytes.join(", "),
        name = name,
    )
}

/// 保证 `resources/KmpProbe/KmpProbe.exe` 在磁盘上，缺了就现场发布一份。
///
/// ── 为什么需要这一步（真实事故）────────────────────────────────────────
/// `tauri.conf.json` 的 `bundle.resources` 里写着 `resources/KmpProbe/KmpProbe.exe`，
/// 但这个目录被 `.gitignore` 排除（探针 41MB，且是生成物）。于是**新机器 clone
/// 下来直接 `cargo build` 会失败**：
///   `resource path 'resources\KmpProbe\KmpProbe.exe' doesn't exist`
/// 而这条错误发生在 tauri_build 里，读起来完全不提"探针"两个字，第二次遇到
/// 的人照样要查半天。
///
/// ── 为什么只做"补齐"，不做"每次重建"────────────────────────────────────
/// 发布一次约 41MB / 十几秒。每 build 都跑等于把增量编译毁掉。
/// 判据：**文件不存在**，或 **源文件比产物新**（改了 Program.cs 却没重新发布，
/// 那会更加隐蔽 —— 编出来的包跑的是旧探针）。
///
/// ── 为什么失败只警告不中断 ────────────────────────────────────────────
/// 没有 `dotnet` 的机器仍然能跑 `cargo build`（探针只在"圈选"时才用到，
/// 而开发期 `KMP_PROBE_EXE` 环境变量可以指过去）。只有真正**打包**时缺件才致命，
/// 那时 tauri_build 自己会报错并中止 —— 不该在 build.rs 里提前制造一个
/// 更难懂的红。
fn ensure_probe_exe(manifest_dir: &str) {
    let root = match Path::new(manifest_dir).parent() {
        Some(p) => p.to_path_buf(),
        None => return,
    };
    let proj = root.join("KmpProbe").join("KmpProbe.csproj");
    let out_dir = Path::new(manifest_dir)
        .join("resources")
        .join("KmpProbe");
    let exe = out_dir.join("KmpProbe.exe");

    // 源文件比产物新 ⇒ 也需要重发（否则会静默用旧探针编包）
    let need = if !exe.is_file() {
        true
    } else {
        let exe_t = std::fs::metadata(&exe).and_then(|m| m.modified()).ok();
        let src_t = [proj.clone(), root.join("KmpProbe").join("Program.cs")]
            .iter()
            .filter(|p| p.is_file())
            .filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
            .max();
        match (exe_t, src_t) {
            (Some(e), Some(s)) => s > e,
            _ => false,
        }
    };

    // 这两个监听是"改了探针源码要重新发布"的触发器：
    // 不监听 Program.cs 的话，改完它 cargo 根本不重跑 build.rs，
    // 于是"源码新、产物旧"这条判据永远等不到执行机会。
    println!("cargo:rerun-if-changed={}", proj.display());
    let program_cs = root.join("KmpProbe").join("Program.cs");
    if program_cs.is_file() {
        println!("cargo:rerun-if-changed={}", program_cs.display());
    }

    if !need {
        return;
    }
    if !proj.is_file() {
        println!(
            "cargo:warning=缺探针工程 {}，跳过自动发布",
            proj.display()
        );
        return;
    }
    println!("cargo:warning=正在发布 KmpProbe.exe（约 41MB，十几秒；只在缺失或源码更新时跑一次）");
    let _ = std::fs::create_dir_all(&out_dir);
    let res = Command::new("dotnet")
        .current_dir(&root)
        .args([
            "publish",
            &proj.display().to_string(),
            "-c",
            "Release",
            "-r",
            "win-x64",
            "--self-contained",
            "true",
            "-p:PublishSingleFile=true",
            "-p:EnableCompressionInSingleFile=true",
            "-p:DebugType=None",
            "-p:DebugSymbols=false",
            "-o",
            &out_dir.display().to_string(),
        ])
        .output();
    match res {
        Ok(o) if o.status.success() && exe.is_file() => {
            println!("cargo:warning=探针已就绪 {}", exe.display());
        }
        Ok(o) => {
            let tail = String::from_utf8_lossy(&o.stderr);
            let tail: String = tail.chars().rev().take(600).collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            println!(
                "cargo:warning=探针发布失败（退出码 {:?}）。开发运行不受影响；\
                 打包前必须补上，否则 tauri 会报 resource path doesn't exist。尾部输出：{tail}",
                o.status.code()
            );
        }
        Err(e) => {
            println!(
                "cargo:warning=调不起 dotnet（{e}）。开发运行不受影响；\
                 打包前请先装 .NET 8 SDK 并手动发布到 {}",
                out_dir.display()
            );
        }
    }
}
