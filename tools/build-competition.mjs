/**
 * 参赛交付版的唯一打包入口：`node tools/build-competition.mjs`
 *
 * ── 这个脚本存在的唯一理由 ────────────────────────────────────────────
 * 安装包生成脚本（NSIS 模板与 WiX 的 main.wxs）会把**所有被识别为 bin 的东西**
 * 都打进安装目录。本项目除了主程序，还有 `src-tauri/src/bin/` 下的一套实机自检
 * 工具 —— 它会**合成真实鼠标键盘输入**，绝不能出现在评委机器的安装目录里。
 *
 * ── 为什么不能用"打包前把 exe 删掉"（试过了，失败） ────────────────────
 * bundler 先按 bin 清单生成 wxs/nsi 里的 `File` 条目，再去取文件；文件被删 ⇒
 * `light.exe : error LGHT0103 : The system cannot find the file '...kmp_e2e.exe'`
 * 或 `when getting size of ...kmp_e2e.exe`。⇒ 必须让它**压根不是一个 bin**。
 *
 * ── 为什么光注释 Cargo.toml 的 [[bin]] 也不够（试过了，失败） ──────────
 * Tauri 打包器**不读** Cargo.toml 的 target 清单，它直接扫目录：
 * tauri-cli `src/interface/rust.rs` 的 `fn get_binaries` 里有
 *   `let mut binaries_paths = std::fs::read_dir(tauri_dir.join("src/bin"))`
 * ——把 `src/bin/` 里每一项的 `file_stem` 当成一个 bin。
 * 本项目 `src/bin/` 下既有 `kmp_e2e.rs`，**又有同名的子目录 `kmp_e2e/`**（模块文件），
 * 两样都会被算成名为 `kmp_e2e` 的 bin。所以必须把**整个 src/bin 目录**挪走。
 *
 * ── 做法 ──────────────────────────────────────────────────────────────
 * 打包前：① `src-tauri/src/bin` 整个改名成 `src-tauri/src/bin.parked`；
 *         ② `Cargo.toml` 里那段显式 `[[bin]] name = "kmp_e2e"` 声明注释掉
 *            （不注释的话 cargo 会报 `couldn't read src/bin/kmp_e2e.rs`）。
 * 打包后：不论成功失败，在 `finally` 里把两处都还原。
 * 整个过程只碰**编译期可见性**：源文件内容一字不改，目录改名可逆；
 * 脚本被打断时 `.parked` 与 `.competition-bak` 仍在原地，重跑脚本会自动先还原。
 *
 * 环境变量：
 *   KMP_PROBE=1        只打印 cargo 眼里的 bin 清单，不打包
 *   KMP_BUNDLE_ONLY=1  只跑打包这步（复用已编译的 kmp-app.exe，不重编译）
 *   KMP_SKIP_PROBE_PUBLISH=1  跳过探针发布（排障用；正常不许跳）
 *
 * ── 2026-11-10 方案一：打包前必须先打探针 ──────────────────────────────
 * 病灶：改动前 `bundle.resources` 里没有探针，安装目录里根本没有 KmpProbe.exe，
 * 于是 Rust 侧只能"从安装目录向上 5 层递归找"，而 `D:\Desktop\KMP` 向上第 3 层
 * 就是 `D:\` ⇒ 每次冷启扫 22.7 万目录（实测 111s），看门狗首拉同步阻塞，
 * 表现为"刚打开软件圈选必弹『探针未响应』，等几分钟才恢复"。
 * 修法：打包前把探针发布到 `src-tauri/resources/KmpProbe/`，由 tauri.conf.json
 * 的 `bundle.resources` 打进安装包；Rust 侧 `kmp_dirs::probe_exe()` 第一档直连。
 * 发布失败**必须中止**——否则会交付一个"探针永远起不来"的包。
 *
 * 打包产物落在 `src-tauri/target/release/bundle/`。
 */
import { existsSync, renameSync, copyFileSync, readFileSync, writeFileSync, unlinkSync, mkdirSync, rmSync } from "fs";
import { resolve } from "path";
import { spawnSync } from "child_process";

const root = resolve(import.meta.dirname, "..");
const srcDir = resolve(root, "src-tauri", "src");
const binDir = resolve(srcDir, "bin");
const binDirParked = resolve(srcDir, "bin.parked");
const cargoToml = resolve(root, "src-tauri", "Cargo.toml");
const cargoBak = `${cargoToml}.competition-bak`;

// 探针（C#/.NET8）发布：自包含单文件，约 41 MB，自带 .NET 运行时，
// 目标机无需预装 .NET；产物落在 src-tauri/resources/KmpProbe/（tauri resources 根）。
const probeProj = resolve(root, "KmpProbe", "KmpProbe.csproj");
const probeOut = resolve(root, "src-tauri", "resources", "KmpProbe");

/**
 * 发布探针。失败即抛错（由调用方中止打包）。
 * 为什么用 `--self-contained true`：目标机可能没装 .NET 8 桌面运行时，
 * 框架依赖版在那种机器上**永远起不来**（本次问题的隐藏雷之一）。
 */
function publishProbe() {
  if (!existsSync(probeProj)) {
    throw new Error(`找不到探针工程 ${probeProj}`);
  }
  console.log("[competition] 正在发布探针（自包含单文件，约 41 MB，首次较慢）…");
  // 先清空，避免上一次残留的旧 exe 被打进包
  rmSync(probeOut, { recursive: true, force: true });
  mkdirSync(probeOut, { recursive: true });
  const res = spawnSync(
    "dotnet",
    [
      "publish",
      probeProj,
      "-c", "Release",
      "-r", "win-x64",
      "--self-contained", "true",
      "-p:PublishSingleFile=true",
      "-p:EnableCompressionInSingleFile=true",
      "-p:DebugType=None",
      "-p:DebugSymbols=false",
      "-o", probeOut,
    ],
    { cwd: root, stdio: "inherit", shell: true }
  );
  if (res.status !== 0) {
    throw new Error(
      `探针发布失败（退出码 ${res.status}）。中止打包：缺探针的安装包会让用户"刚打开就圈不动"`
    );
  }
  const exe = resolve(probeOut, "KmpProbe.exe");
  if (!existsSync(exe)) {
    throw new Error(`探针发布后仍找不到 ${exe}，中止打包`);
  }
  console.log(`[competition] 探针已就绪 ${exe}`);
}

/**
 * 检查 `src-tauri/secrets.txt` 里的两把 key 是否齐备。缺则**中止打包**。
 *
 * 为什么中止而不是警告：缺 key 的安装包能正常安装、正常启动、界面完全正常，
 * 只在真正圈选或联网搜索时才失败。按本项目的规矩，这属于"最不能交付的那类静默失效"。
 *
 * 为什么用 `KMP_SKIP_SECRETS_CHECK=1` 留一个口子：出内部调试包时不需要真 key。
 * 但必须显式声明 —— 与探针的 `KMP_SKIP_PROBE_PUBLISH` 同一个约定。
 */
function checkSecrets() {
  const file = resolve(root, "src-tauri", "secrets.txt");
  if (process.env.KMP_SKIP_SECRETS_CHECK === "1") {
    console.warn(
      "[competition] ⚠ 已跳过密钥检查（KMP_SKIP_SECRETS_CHECK=1）——" +
        "产物可能没有 API Key，只许内部排障用"
    );
    return;
  }
  if (!existsSync(file)) {
    throw new Error(
      `找不到密钥文件 ${file}\n` +
        `  这个文件不入库，换机器打包时需要手动拷过来。格式（每行一条）：\n` +
        `    judge_api_key=sk-xxxx\n` +
        `    search_api_key=sk-xxxx\n` +
        `  仅出内部调试包时可设 KMP_SKIP_SECRETS_CHECK=1 跳过本检查。`
    );
  }
  const text = readFileSync(file, "utf8").replace(/^\uFEFF/, "");
  const got = {};
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const i = line.indexOf("=");
    if (i < 0) continue;
    got[line.slice(0, i).trim()] = line.slice(i + 1).trim();
  }
  const missing = ["judge_api_key", "search_api_key"].filter((k) => !got[k]);
  if (missing.length) {
    throw new Error(
      `${file} 里缺少：${missing.join("、")}（空值也算缺）\n` +
        `  缺 key 的安装包能装上、能启动，只在圈选/联网时才失败 —— 必须拦住。`
    );
  }
  console.log(
    `[competition] 密钥已就绪：judge_api_key(${got.judge_api_key.length} 字符) ` +
      `search_api_key(${got.search_api_key.length} 字符)`
  );
}

// [[bin]] 块的原文（与 Cargo.toml 里的字节完全一致，含结尾空行）。
const BIN_BLOCK = '[[bin]]\nname = "kmp_e2e"\npath = "src/bin/kmp_e2e.rs"\n';
// 注释后的形态：每个非空行前加 `# `。cargo 视作注释，语义消失但内容可读。
const BIN_BLOCK_PARKED =
  '# [[bin]] name = "kmp_e2e" —— 参赛交付版打包期间临时注释（见 tools/build-competition.mjs）\n' +
  '# 原因：Tauri 打包器会扫 src/bin 目录，把里面的东西都当 bin 打进安装包，\n' +
  '# 而这个 bin 会合成真实鼠标键盘输入，属于开发工具，不能交给评委。\n' +
  '# [[bin]]\n# name = "kmp_e2e"\n# path = "src/bin/kmp_e2e.rs"\n';

if (!existsSync(binDir) && !existsSync(binDirParked)) {
  console.error(`[competition] 找不到 ${binDir}，也无法判断项目状态，中止`);
  process.exit(1);
}
// 上次被打断留下的残留 —— 先恢复，避免把上一次的半成品状态一起打进去。
if (!existsSync(binDir) && existsSync(binDirParked)) {
  renameSync(binDirParked, binDir);
  console.log("[competition] 发现上次遗留的 bin.parked 目录，已恢复");
}
if (existsSync(cargoBak)) {
  copyFileSync(cargoBak, cargoToml);
  unlinkSync(cargoBak);
  console.log("[competition] 发现上次遗留的 Cargo.toml 备份，已恢复");
}

let armed = false;
const cleanup = () => {
  if (!armed) return;
  if (existsSync(binDirParked) && !existsSync(binDir)) {
    renameSync(binDirParked, binDir);
    console.log("[competition] 已恢复 src-tauri/src/bin/ 目录（实机自检工具）");
  }
  if (existsSync(cargoBak)) {
    copyFileSync(cargoBak, cargoToml);
    unlinkSync(cargoBak);
    console.log("[competition] 已恢复 src-tauri/Cargo.toml");
  }
  armed = false;
};
process.on("SIGINT", () => {
  cleanup();
  process.exit(130);
});

try {
  // ── 1. 整个 src/bin 目录挪走 ────────────────────────────────────────
  renameSync(binDir, binDirParked);
  // ── 2. Cargo.toml 里注释掉 [[bin]] 声明 ─────────────────────────────
  const origToml = readFileSync(cargoToml, "utf8");
  if (!origToml.includes(BIN_BLOCK)) {
    throw new Error(
      "Cargo.toml 里找不到预期的 [[bin]] 块（可能已被改动过），为安全起见中止打包"
    );
  }
  if ((origToml.match(/\[\[bin\]\]/g) ?? []).length !== 1) {
    throw new Error("Cargo.toml 里 [[bin]] 不止一处，拒绝自动改动");
  }
  copyFileSync(cargoToml, cargoBak);
  writeFileSync(cargoToml, origToml.replace(BIN_BLOCK, BIN_BLOCK_PARKED), "utf8");
  armed = true;
  console.log("[competition] 已临时移出 src-tauri/src/bin/（实机自检工具不参与打包）");

  // 诊断开关：KMP_PROBE=1 时只打印 cargo 眼里的 bin target 清单，不真的打包。
  if (process.env.KMP_PROBE === "1") {
    const meta = spawnSync(
      "cargo",
      ["metadata", "--no-deps", "--format-version", "1", "--features", "competition"],
      {
        cwd: resolve(root, "src-tauri"),
        encoding: "utf8",
        shell: true,
        env: { ...process.env, PATH: `D:\\dev\\.cargo\\bin;${process.env.PATH ?? ""}` },
      }
    );
    const json = JSON.parse(meta.stdout ?? "{}");
    const out = [];
    for (const pkg of json.packages ?? []) {
      for (const t of pkg.targets ?? []) {
        if ((t.kind ?? []).includes("bin")) out.push(`${pkg.name}:${t.name}`);
      }
    }
    console.log(`[probe] cargo bin targets = ${JSON.stringify(out)}`);
    console.log(`[probe] src/bin 目录是否已移走：${existsSync(binDirParked) && !existsSync(binDir)}`);
    const hasE2e = out.some((s) => s.endsWith(":kmp_e2e"));
    console.log(`[probe] kmp_e2e 是否仍在 cargo target 清单：${hasE2e}`);
    process.exitCode = hasE2e ? 2 : 0;
  } else {
    // ── 3. 先发布探针（方案一：没有它，安装版冷启会扫全盘 4 分钟）─────────
    //    放在 tauri build 之前：bundle.resources 要按磁盘上真实存在的文件生成清单。
    if (process.env.KMP_SKIP_PROBE_PUBLISH === "1") {
      console.warn(
        "[competition] ⚠ 已跳过探针发布（KMP_SKIP_PROBE_PUBLISH=1）——" +
          "产物可能缺 KmpProbe.exe，只许排障用"
      );
      if (!existsSync(resolve(probeOut, "KmpProbe.exe"))) {
        console.warn("[competition] ⚠ resources/KmpProbe/KmpProbe.exe 不存在，打包极可能失败");
      }
    } else {
      publishProbe();
    }

    // ── 3.5 检查密钥种子（2026-11-24：key 挪出仓库后的配套闸）─────────────
    // 背景：两把 API Key 原先明文写在 `src-tauri/src/demo_bootstrap.rs`（入库文件），
    // 代码评审判为 🔴 blocking。现在 key 只存在于 `src-tauri/secrets.txt`（不入库），
    // build.rs 读它生成到 OUT_DIR。**该文件不存在时不报错**（为了保证新机器能
    // `cargo test`），所以"打出一个没有 key 的包"这件事必须在这里拦——
    // 否则症状是评委装上后，圈选/联网全部失效，而界面上只会显示"未配置"。
    checkSecrets();

    // 额外参数（例如 `-b nsis` 只出 NSIS 安装包）原样转给 tauri 命令。
    const extraArgs = process.argv.slice(2);
    const cmdArgs =
      process.env.KMP_BUNDLE_ONLY === "1"
        ? ["tauri", "bundle", "--features", "competition", ...extraArgs]
        : ["tauri", "build", "--features", "competition", ...extraArgs];
    const res = spawnSync("pnpm", cmdArgs, {
      cwd: root,
      stdio: "inherit",
      shell: true,
      env: {
        ...process.env,
        // 让 cargo 一定能被找到（本机在 D:\dev\.cargo\bin）
        PATH: `D:\\dev\\.cargo\\bin;${process.env.PATH ?? ""}`,
      },
    });
    if (res.status !== 0) {
      console.error(`[competition] 打包失败，退出码 ${res.status}`);
      process.exitCode = res.status ?? 1;
    }
  }
} finally {
  cleanup();
}
