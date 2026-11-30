#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""KMP · 把 `android-keystore/*.kt` 幂等同步进 `gen/android/`（T8 · 9d-A）。

为什么需要这个脚本
------------------
`kmp-app/src-tauri/gen/` 被 `.gitignore:15` 整个忽略、**未纳管 git**
⇒ 把胶水源码直接写在 `gen/` 里，下次 `tauri android init` 重生成就没了。
（这不是假设：`generated/Rust.kt` 的 `loadLibrary` 名就这么丢过一次 ——
`_42_交接_平板端Phase1.md` §6 坑 2 记着"本次是**手工**把 `Rust.kt:18` 改成
`loadLibrary(\"kmp_app_lib\")`"，而本脚本首次运行时磁盘上又是 `kmp_judge` 了。）

所以：**源码真源在仓库内**（`android-keystore/`），`gen/` 只当构建产物；
本脚本负责把真源刷过去，并顺手把"手工改、会被重生成抹掉"的那个名字**校验**出来。

它做三件事
----------
1. 把 `android-keystore/*.kt` 拷到 `gen/android/app/src/main/java/com/kmp/app/`。
   **只碰这个目录里由 `android-keystore/` 派生的那些文件名**，其它一概不碰
   （那是 Tauri 生成的文件，不是我们的）。
2. 校验拷过去的每个 `.kt` 的 `package` 行是 `com.kmp.app`
   （包名写错 = 运行时 `ClassNotFoundException`，编译期看不出来）。
3. 校验 `generated/Rust.kt` 的 `System.loadLibrary("X")` 里 X == `Cargo.toml` 的
   `[lib] name`。**期望值取自 Cargo.toml（单一真源），不硬编码** ——
   写死一个名字就等于把"改名"这件事又变回手工同步。

幂等
----
内容一致就**不写盘**。跑两次结果相同：第二次全部报"已一致"。
`--check` 只报告、不落盘，发现漂移或校验失败则退出码非 0（可当门禁）。

退出码
-----
    0  OK（--check 下 = 无漂移且校验通过）
    1  校验失败（Rust.kt 的 loadLibrary 名不符 / 包名不符）
    2  环境不满足（gen/android 没初始化、真源目录不存在等）

用法
----
    python src-tauri/sync-android-src.py            # 同步 + 校验
    python src-tauri/sync-android-src.py --check    # 只检查（CI / 门禁）
"""

import io
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))          # .../kmp-app/src-tauri
SRC_DIR = os.path.join(HERE, "android-keystore")
PKG_REL = os.path.join("gen", "android", "app", "src", "main", "java", "com", "kmp", "app")
DST_DIR = os.path.join(HERE, PKG_REL)
RUST_KT = os.path.join(DST_DIR, "generated", "Rust.kt")
CARGO_TOML = os.path.join(HERE, "Cargo.toml")
APP_SRC_DIR = os.path.join(HERE, "android-app")                    # 应用级真源（T35 · Q1）
MANIFEST = os.path.join(HERE, "gen", "android", "app", "src", "main", "AndroidManifest.xml")
MANIFEST_FRAG = os.path.join(APP_SRC_DIR, "AndroidManifest.fragment.xml")
EXPECT_PACKAGE = "com.kmp.app"

LOADLIB_RE = re.compile(r'System\.loadLibrary\(\s*"([^"]+)"\s*\)')
PKG_LINE_RE = re.compile(r'^\s*package\s+([\w.]+)\s*$', re.M)

# ★ T35 修正：service 必须**整块**搬（含 foregroundServiceType 与子元素）。
#   原实现只搬 android:name + android:exported ⇒ 声明出的 service **没有
#   foregroundServiceType** ⇒ targetSdk 34+ 时前台服务根本起不来
#   （MissingForegroundServiceTypeException，而且**编译期全绿**）。
#   ⚠ 不能写成 `<service\b.*?(?:/>|</service>)`：非贪婪会在子元素
#     `<property ... />` 的 `/>` 处提前截断。
SVC_BLOCK_RE = re.compile(r'<service\b[^>]*/>|<service\b[^>]*>.*?</service>', re.S)
# ★ 2026-10-17（P2）：与 service 同规则的 `<receiver>` 块（P2 的临时触发入口）。
#   之前只搬 service ⇒ 写在片段里的 receiver 会**静默丢掉**，症状是
#   「广播发出去毫无反应」，看起来像代码没写对，其实根本没进 manifest。
#   ⚠ 与 SVC_BLOCK_RE 同样的坑：不能用 `.*?(?:/>|</receiver>)`，
#   非贪婪会在子元素（`<intent-filter>` 里没有自闭合标签，但 `<action ... />` 有）
#   的 `/>` 处提前截断。
RCV_BLOCK_RE = re.compile(r'<receiver\b[^>]*/>|<receiver\b[^>]*>.*?</receiver>', re.S)
USES_PERM_RE = re.compile(r'<uses-permission\s+android:name="([^"]+)"\s*/>')


def _declares(text, tag, name):
    """text 里是否已声明 `<tag ... android:name="name">`。

    用正则而不是 `name in text`：后者会把**注释里的示例**当成已声明
    （T35 实测踩过：片段注释里的 4 行被真插进了 manifest）。
    """
    return re.search(r'<%s\b[^>]*android:name="%s"' % (tag, re.escape(name)), text) is not None


def _reindent(block, base):
    """把多行 XML 块整体重排到 base 缩进，**保留块内相对缩进**。"""
    lines = [l for l in block.split("\n") if l.strip()]
    if not lines:
        return base + block.strip()
    common = min(len(l) - len(l.lstrip()) for l in lines)
    return "\n".join(base + l[common:] for l in lines)


def read_bytes(p):
    with open(p, "rb") as f:
        return f.read()


def lib_name_from_cargo(path):
    """取 `[lib]` 段的 `name = "..."`。

    只认 `[lib]` 段内 —— `[package] name` 也在文件里，按第一个 `name =` 抓会抓错
    （那会把 crate 名 `kmp-app` 当成 .so 名，正是本脚本要防的那类错）。
    """
    text = io.open(path, encoding="utf-8", errors="replace").read()
    in_lib = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_lib = stripped == "[lib]"
            continue
        if in_lib:
            m = re.match(r'\s*name\s*=\s*"([^"]+)"', line)
            if m:
                return m.group(1)
    return None


def main(argv):
    check_only = "--check" in argv

    for d, why in ((SRC_DIR, "胶水源码目录"), (os.path.join(HERE, "gen", "android"), "gen/android")):
        if not os.path.isdir(d):
            print("[错误] 找不到%s：%s" % (why, d))
            if why == "gen/android":
                print("       ⇒ 先初始化 Android 工程：npx tauri android init")
            return 2
    if not os.path.isdir(DST_DIR):
        print("[错误] 找不到 Java 包目录：%s" % DST_DIR)
        print("       ⇒ gen/android 结构不完整，先跑 npx tauri android init")
        return 2

    problems = []
    drifted = []

    # ── ① 同步 *.kt ──────────────────────────────────────────────────────
    names = sorted(n for n in os.listdir(SRC_DIR) if n.endswith(".kt"))
    if not names:
        print("[错误] %s 下没有 .kt 文件" % SRC_DIR)
        return 2

    print("同步 %s → %s" % (os.path.relpath(SRC_DIR, HERE), PKG_REL.replace(os.sep, "/")))
    for name in names:
        src = os.path.join(SRC_DIR, name)
        dst = os.path.join(DST_DIR, name)
        raw = read_bytes(src)

        # ② 顺带校验包名：写错包名 = 运行时 ClassNotFoundException，编译期无感。
        m = PKG_LINE_RE.search(raw.decode("utf-8", "replace"))
        got_pkg = m.group(1) if m else "(无 package 行)"
        if got_pkg != EXPECT_PACKAGE:
            problems.append("%s 的 package 是 `%s`，期望 `%s`" % (name, got_pkg, EXPECT_PACKAGE))
            print("  [包名不符] %s → %s（期望 %s）" % (name, got_pkg, EXPECT_PACKAGE))
            continue

        if not os.path.exists(dst):
            action = "新增"
        elif read_bytes(dst) == raw:
            action = "已一致"
        else:
            action = "更新"
            drifted.append(name)

        if action == "已一致":
            print("  %-24s 已一致（%d 字节，未写盘）" % (name, len(raw)))
        elif check_only:
            print("  %-24s 待%s（--check：未写盘）" % (name, action))
        else:
            with open(dst, "wb") as f:
                f.write(raw)          # 原样字节，不做任何转码
            print("  %-24s %s（%d 字节）" % (name, action, len(raw)))

    # ── ③ 校验 Rust.kt 的 loadLibrary 名 ─────────────────────────────────
    #
    # 为什么必须校验：这行取的是**第一次 init 时** Cargo.toml 的 `[lib] name`，
    # 之后改名 `tauri android init` **不会重写已存在的生成文件**（实测），
    # 于是 `.so` 名与 Java 侧要加载的名字对不上 ⇒ 启动即 UnsatisfiedLinkError。
    # 而这个文件在 `gen/` 里（未纳管 git），手工改的结果随时可能被重生成抹掉。
    expect_lib = lib_name_from_cargo(CARGO_TOML)
    if not expect_lib:
        problems.append("无法从 %s 的 [lib] 段读到 name" % CARGO_TOML)
        print("  [错误] 读不到 Cargo.toml 的 [lib] name")
    elif not os.path.exists(RUST_KT):
        problems.append("找不到 %s（gen/android 未初始化？）" % RUST_KT)
        print("  [错误] 找不到 generated/Rust.kt")
    else:
        text = io.open(RUST_KT, encoding="utf-8", errors="replace").read()
        found = LOADLIB_RE.findall(text)
        if len(found) != 1:
            problems.append("Rust.kt 里 System.loadLibrary(...) 命中 %d 次（期望 1）" % len(found))
            print("  [错误] Rust.kt 的 loadLibrary 命中 %d 次" % len(found))
        elif found[0] != expect_lib:
            problems.append(
                "Rust.kt loadLibrary(\"%s\") 与 Cargo.toml [lib] name「%s」不符"
                % (found[0], expect_lib)
            )
            print('  [校验失败] generated/Rust.kt 载入 "%s"，但 Cargo.toml [lib] name = "%s"'
                  % (found[0], expect_lib))
            print('             修法：把 Rust.kt 的 System.loadLibrary("%s") 改成 "%s"'
                  % (found[0], expect_lib))
            print("             （该文件在 gen/ 内、未纳管 git，会被 tauri android init 抹掉 ⇒ 这是手工步骤）")
        else:
            print('  校验 Rust.kt：loadLibrary("%s") 与 Cargo.toml [lib] name 一致' % found[0])

    # ── ③' T35 · Q1：应用级源码（`android-app/`）与 manifest 片段 ─────────
    #
    # 为什么要把这两样也纳管：`gen/` 未纳管 git 且镜像会排除它 ⇒ 直接改 gen/ 的东西
    #   下次 `tauri android init` 就没了（`MainActivity.kt` 与 manifest 都是这类）。
    #
    # ⚠ manifest **只加不减、绝不整文件覆盖**：它是 Tauri 生成的，整份覆盖会把 Tauri
    #   之后新增的 activity / provider / 插件权限一起抹掉。所以走"片段插入"。
    if os.path.isdir(APP_SRC_DIR):
        for fn in sorted(os.listdir(APP_SRC_DIR)):
            if not fn.endswith(".kt"):
                continue
            src_p = os.path.join(APP_SRC_DIR, fn)
            dst_p = os.path.join(DST_DIR, fn)
            data = read_bytes(src_p)
            text = data.decode("utf-8", "replace")
            pkgs = PKG_LINE_RE.findall(text)
            if pkgs != [EXPECT_PACKAGE]:
                problems.append("%s 的 package 行是 %r（期望 %r）" % (fn, pkgs, EXPECT_PACKAGE))
                print("  [包名不符] %s → %s（期望 %s）" % (fn, pkgs[0] if pkgs else "(无)", EXPECT_PACKAGE))
            old = read_bytes(dst_p) if os.path.exists(dst_p) else None
            if old == data:
                print("  %-24s 已一致（%d 字节，未写盘）" % (fn, len(data)))
            elif check_only:
                drifted.append(fn)
                print("  %-24s 待同步（--check：未写盘）" % fn)
            else:
                with open(dst_p, "wb") as f:
                    f.write(data)
                print("  %-24s %s（%d 字节）" % (fn, "新增" if old is None else "更新", len(data)))

        # manifest 片段：幂等插入（同名 `android:name` 已存在就跳过）
        if os.path.exists(MANIFEST) and os.path.exists(MANIFEST_FRAG):
            mtext = io.open(MANIFEST, encoding="utf-8", newline="").read()
            mnl = "\r\n" if "\r\n" in mtext else "\n"
            frag = io.open(MANIFEST_FRAG, encoding="utf-8").read()
            # ⚠⚠ 必须**先剥掉 XML 注释块**再抽元素：
            #   否则片段里“注释掉的示例”会被当成真声明插进 manifest。
            #   2026-10-01 实测踩到：把注释里的 <service .NotifyService> 真插了进去，
            #   而那个 Kotlin 类还不存在 ⇒ 会把 Android 构建搞坏（“只加不减”也救不了）。
            frag = re.sub(r"<!--.*?-->", "", frag, flags=re.S)
            want_perm = USES_PERM_RE.findall(frag)
            # ★ 整块拿（不只取名字）—— 见 SVC_BLOCK_RE 的注释
            want_svc = []
            for _m in SVC_BLOCK_RE.finditer(frag):
                _blk = _m.group(0)
                _nm = re.search(r'android:name="([^"]+)"', _blk)
                if _nm:
                    want_svc.append((_nm.group(1), _blk))
            # ★ 2026-10-17（P2）：receiver 与 service **同规则**（整块搬、按名幂等）
            want_rcv = []
            for _m in RCV_BLOCK_RE.finditer(frag):
                _blk = _m.group(0)
                _nm = re.search(r'android:name="([^"]+)"', _blk)
                if _nm:
                    want_rcv.append((_nm.group(1), _blk))
            added = []
            for name in want_perm:
                if _declares(mtext, "uses-permission", name):
                    continue
                ms = list(re.finditer(r"^\s*<uses-permission[^\n]*\n", mtext, re.M))
                if ms:
                    at = ms[-1].end()
                else:
                    mm = re.search(r"<manifest[^>]*>" + re.escape(mnl), mtext)
                    at = mm.end() if mm else None
                if at is None:
                    problems.append("manifest 里找不到可插入 uses-permission 的位置")
                    continue
                mtext = mtext[:at] + '    <uses-permission android:name="%s" />' % name + mnl + mtext[at:]
                added.append("perm:" + name)
            for name, block in want_svc:
                if _declares(mtext, "service", name):
                    continue
                at = mtext.rfind("</application>")
                if at == -1:
                    problems.append("manifest 里找不到 </application>")
                    continue
                # ★ 整块原样插入（含 foregroundServiceType 与子元素），
                #   只做缩进归一 —— 手写一份「等价」XML 迟早会和片段分叉。
                mtext = (mtext[:at] + _reindent(block, "        ").replace("\n", mnl)
                         + mnl + "    " + mtext[at:])
                added.append("service:" + name)
            for name, block in want_rcv:
                if _declares(mtext, "receiver", name):
                    continue
                at = mtext.rfind("</application>")
                if at == -1:
                    problems.append("manifest 里找不到 </application>")
                    continue
                mtext = (mtext[:at] + _reindent(block, "        ").replace("\n", mnl)
                         + mnl + "    " + mtext[at:])
                added.append("receiver:" + name)
            if added:
                if check_only:
                    drifted.append("AndroidManifest.xml")
                    print("  %-24s 待插入 %d 项（--check：未写盘）" % ("AndroidManifest.xml", len(added)))
                else:
                    io.open(MANIFEST, "w", encoding="utf-8", newline="").write(mtext)
                    print("  %-24s 已插入 %d 项：%s" % ("AndroidManifest.xml", len(added), ", ".join(added)))
            else:
                print("  %-24s 已一致（片段内无待插入项）" % "AndroidManifest.xml")
            # ★ 守卫：`launchMode="singleTask"` 是"点通知不会开出第二个主窗"的根据 ⇒
            #   本脚本只加不减，这一条必须仍然在。丢了要当场报出来（不是等人去发现）。
            # ★ 守卫（T35 续做新增）：前台服务必须带 android:foregroundServiceType ——
            #   Android 14+ 对 targetSdk>=34 强制，缺了前台服务直接起不来，
            #   而且是**运行时**才抛（编译期全绿）。
            #
            # ⚠ 2026-10-17 收窄：本守卫的**本意是"前台服务"**，不是"所有 service"。
            #   无障碍服务（`android:permission="android.permission.BIND_ACCESSIBILITY_SERVICE"`）
            #   由**系统绑定**、生命周期由用户在设置里开关决定，它**从不** `startForeground()`
            #   ⇒ 给它写 foregroundServiceType 是错的。
            #   不收窄的话，加一个合法的无障碍服务会让这条守卫**误报**（假红）——
            #   而假红比没有更糟：下次真缺类型时，人会以为"又是那条误报"。
            FGS_BOUND_RE = 'android:permission="android.permission.BIND_'
            for _m in SVC_BLOCK_RE.finditer(mtext):
                _blk = _m.group(0)
                if FGS_BOUND_RE in _blk:
                    # 系统绑定型 service（无障碍等）：不要求 foregroundServiceType
                    continue
                if "android:foregroundServiceType" not in _blk:
                    problems.append("manifest 里有 <service> 未声明 android:foregroundServiceType")
                    print("  [错误] manifest 有 service 缺 foregroundServiceType（Android 14+ 起不来）")
            if 'android:launchMode="singleTask"' not in mtext:
                problems.append("AndroidManifest.xml 丢了 android:launchMode=\"singleTask\"")
                print("  [错误] manifest 里没有 launchMode=\"singleTask\" —— 点通知会开出第二个主窗")
        elif not os.path.exists(MANIFEST):
            print("  （跳过 manifest：gen/android 未初始化）")

        # ── ③'' 2026-10-17：`res/xml/` 也要纳管 ────────────────────────────
        #
        # 为什么：无障碍服务的 `capabilities`（含 `canTakeScreenshot`）在 API 里
        #   **只读**，值只能来自 `res/xml/` 里的配置文件。
        #   而 `res/` 同样在 `gen/` 内、未纳管 git ⇒ 放那里会被 `tauri android init`
        #   冲掉，症状是"圈选昨天还能用，今天截图就失败"（编译期全绿、运行时才炸）。
        #
        # ⚠ 只同步**我们自己的**那几个文件名（白名单），**绝不整目录镜像**：
        #   `res/xml/` 里还有 Tauri 生成的 `file_paths.xml`，那是它的地界。
        RES_SRC = os.path.join(APP_SRC_DIR, "res", "xml")
        RES_DST = os.path.join(HERE, "gen", "android", "app", "src", "main", "res", "xml")
        RES_FILES = ["kmp_accessibility_service.xml"]
        if os.path.isdir(RES_SRC):
            if not os.path.isdir(RES_DST):
                if check_only:
                    drifted.append("res/xml")
                    print("  %-24s 待创建目录（--check：未写盘）" % "res/xml/")
                else:
                    os.makedirs(RES_DST)
                    print("  %-24s 新建目录" % "res/xml/")
            for fn in RES_FILES:
                sp = os.path.join(RES_SRC, fn)
                if not os.path.exists(sp):
                    problems.append("缺少真源 %s" % os.path.join("android-app/res/xml", fn))
                    print("  [错误] 找不到 %s" % os.path.join("android-app/res/xml", fn))
                    continue
                dp = os.path.join(RES_DST, fn)
                data = read_bytes(sp)
                old = read_bytes(dp) if os.path.exists(dp) else None
                if old == data:
                    print("  %-24s 已一致（%d 字节，未写盘）" % ("res/xml/" + fn, len(data)))
                elif check_only:
                    drifted.append("res/xml/" + fn)
                    print("  %-24s 待同步（--check：未写盘）" % ("res/xml/" + fn))
                else:
                    with open(dp, "wb") as f:
                        f.write(data)
                    print("  %-24s %s（%d 字节）" % ("res/xml/" + fn, "新增" if old is None else "更新", len(data)))

    print("")
    if problems:
        print("✗ 同步完成但有 %d 处问题：" % len(problems))
        for p in problems:
            print("   - %s" % p)
        return 1
    if check_only and drifted:
        print("✗ --check：有 %d 个文件与真源不一致（%s）" % (len(drifted), ", ".join(drifted)))
        return 1
    print("✓ 同步完成，校验通过。")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
