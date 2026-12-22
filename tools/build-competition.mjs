/**
 * 参赛交付版的唯一打包入口：`node tools/build-competition.mjs`
 *
 * 实机测试工具已迁移到 examples，打包不再临时修改源码目录或 Cargo.toml。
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
import { existsSync, readFileSync, mkdirSync } from "fs";
import { resolve } from "path";
import { spawnSync } from "child_process";

const root = resolve(import.meta.dirname, "..");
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
  console.log("[competition] 正在发布探针（自包含单文件，首次较慢）…");
  // 只在发布成功且产物存在时继续打包。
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

{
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
        ? ["tauri", "bundle", "--config", "src-tauri/tauri.release.conf.json", "--features", "competition", ...extraArgs]
        : ["tauri", "build", "--config", "src-tauri/tauri.release.conf.json", "--features", "competition", ...extraArgs];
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

}
