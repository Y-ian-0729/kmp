#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""门禁 · Tauri 命令参数键名两端对账（前端 invoke 的键 vs 后端 #[tauri::command] 参数名）。

为什么需要这道门禁
------------------
tauri-macros 把每个参数名转成 **lowerCamelCase** 作为 IPC 键名：
    tauri-macros-2.6.3/src/command/wrapper.rs:51   默认 argument_case = ArgumentCase::Camel
    tauri-macros-2.6.3/src/command/wrapper.rs:506  key = key.to_lower_camel_case()
    tauri-2.11.5/src/ipc/command.rs:97             v.get(self.key)  —— 精确单键查找，缺了就报
                                                   "command <name> missing required key <key>"
于是后端 `fn f(topic_id: i64)` 必须由前端传 `{ topicId }`，传 `{ topic_id }` 会**运行时**失败。

这类断裂的检出率是 **0**：
  · `cargo build` / `tsc` / `eslint` 全部看不见（跨语言、无类型连接）
  · 单测直接调 `*_inner`，绕过了 IPC 层
  · 既有的 UI 自检全都只传**单词键**（payload / page / point / command）—— 单词键两种
    写法等价，天然不构成证据
所以必须有一道专门的静态对账。2026-09-23 首次跑出 **10 处**（全在 Graph.ts）。

2026-09-30 追加第二道门禁：**命令注册对账** —— `generate_handler![]` 漏注册一个命令时，
`cargo build` / `tsc` 都看不见，症状只在运行时表现为 `command not found`。本脚本现在
同时断言「每个 `#[tauri::command]` 都在 handler 列表里」（见文件尾）。

用法
----
    python tools/audit_invoke_keys.py            # 有差异 -> 退出码 1（可当门禁）
    python tools/audit_invoke_keys.py --list     # 顺带打印全部匹配项
"""
import io
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)  # kmp-app/
BE_SRC = os.path.join(ROOT, "src-tauri", "src")
SEP = chr(92)

SKIP_DIRS = {"node_modules", "dist", "target", ".git", "__pycache__", "captures", "KmpProbe"}


def to_camel(name):
    parts = name.split("_")
    return parts[0] + "".join(p[:1].upper() + p[1:] for p in parts[1:])


def to_snake(name):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def split_top(text):
    """按顶层逗号切分（跳过括号与引号内的逗号）。"""
    out, depth, cur, quote = [], 0, "", None
    for ch in text:
        if quote:
            cur += ch
            if ch == quote:
                quote = None
            continue
        if ch in "\"'":
            quote = ch
            cur += ch
            continue
        if ch in "<([":
            depth += 1
        elif ch in ">)]":
            depth -= 1
        if ch == "," and depth == 0:
            out.append(cur)
            cur = ""
        else:
            cur += ch
    if cur.strip():
        out.append(cur)
    return out


# ── 后端：命令名 -> (期望键, 原始参数名, rename 策略) ────────────────────────
# 注意 `pub(crate) fn` 也是合法的命令写法（本项目 selftest.rs 大量使用），
# 只写 `(?:pub\s+)?` 会漏掉它们 —— 漏掉的后端命令会让对账**静默失去**一侧。
CMD_RE = re.compile(
    r"(?m)^[ \t]*#\[tauri::command([^\]]*)\]\s*"
    r"(?:#\[[^\]]+\]\s*)*"
    r"(?:pub\s*(?:\([^)]*\))?\s*)?"
    r"(?:async\s+)?fn\s+(\w+)\s*(?:<[^>]*>)?\s*\("
)

BE = {}
for dirpath, _, files in os.walk(BE_SRC):
    for fn in files:
        if not fn.endswith(".rs") or ".bak" in fn:
            continue
        text = io.open(os.path.join(dirpath, fn), encoding="utf-8", errors="replace").read()
        for m in CMD_RE.finditer(text):
            attrs, name = m.group(1), m.group(2)
            case = "camelCase"
            rm = re.search(r'rename_all\s*=\s*"(\w+)"', attrs)
            if rm:
                case = rm.group(1)
            i, depth, j = m.end(), 1, m.end()
            while j < len(text) and depth:
                if text[j] == "(":
                    depth += 1
                elif text[j] == ")":
                    depth -= 1
                j += 1
            raw = []
            for a in split_top(text[i : j - 1]):
                mm = re.match(r"(?:mut\s+)?(\w+)\s*:", a.strip())
                if mm and mm.group(1) not in ("state", "_state", "app", "window"):
                    raw.append(mm.group(1))
            conv = to_camel if case == "camelCase" else to_snake
            BE[name] = (sorted(conv(x) for x in raw), raw, case)

# ── 前端：invoke('cmd', { ... }) 的键 ────────────────────────────────────────
def top_keys(body):
    """只取对象字面量的**顶层**键。

    两条必须同时成立的规则，缺一条就会让门禁自己说谎：
      ① 只取顶层 —— `{ payload: { page: 'x' } }` 里内层的 page 不是 IPC 键名；
      ② 只认"键位置" —— 只有紧跟在 `{` 或 `,` 之后的标识符才可能是键。
         第二版漏了这条，把**值表达式里的成员访问**也当成了键：
         `{ edgeId: s.id }` 被读成 `{edgeId, id}`，于是修好之后反而报不匹配。
    """
    keys, depth, quote, i, n = set(), 0, None, 0, len(body)
    expect_key = True
    while i < n:
        ch = body[i]
        if quote:
            if ch == "\\":
                i += 2
                continue
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in "\"'`":
            quote = ch
            i += 1
            continue
        if ch in "{[(":
            depth += 1
            expect_key = False
            i += 1
            continue
        if ch in "}])":
            depth -= 1
            i += 1
            continue
        if depth != 0:
            i += 1
            continue
        if ch in " \t\r\n":
            i += 1
            continue
        if ch == ",":
            expect_key = True
            i += 1
            continue
        if expect_key and (ch.isalpha() or ch in "_$"):
            j = i
            while j < n and (body[j].isalnum() or body[j] in "_$"):
                j += 1
            ident = body[i:j]
            k = j
            while k < n and body[k] in " \t\r\n":
                k += 1
            if k < n and body[k] == ":" and (k + 1 >= n or body[k + 1] != ":"):
                keys.add(ident)  # key: value
            elif k >= n or body[k] in ",}":
                keys.add(ident)  # ES6 shorthand: { id, title }
            i = j
            expect_key = False
            continue
        expect_key = False
        i += 1
    return sorted(keys)


INVOKE_RE = re.compile(r"invoke\s*(?:<[^>]*>)?\s*\(\s*['\"]([a-z_0-9]+)['\"]\s*,\s*\{")
# ⚠ 2026-10-01 由 T38 实测补上：上面的正则**要求第二参数是对象字面量** ⇒
#   `invoke("foo")`（**无参**）整条不进扫描 ⇒ 命令名拼错时 audit/tsc/eslint **三关全绿**，
#   运行时才 `command not found`（症状 = "点得响、关不了"）。
#   ⇒ 无参调用单独用这条扫（不能并进上面那条：下面的配对循环假设 `m.end()-1` 处是 `{`）。
INVOKE_NOPARAM_RE = re.compile(r"invoke\s*(?:<[^>]*>)?\s*\(\s*['\"]([a-z_0-9]+)['\"]\s*\)")
FRONT = []
for dirpath, _, files in os.walk(ROOT):
    parts = dirpath.replace(SEP, "/").split("/")
    if any(p in SKIP_DIRS for p in parts):
        continue
    if "/src/lab" in dirpath.replace(SEP, "/"):
        continue  # lab 用 mock-core 的假 invoke，不接入后端契约
    for fn in files:
        if not fn.endswith((".ts", ".js", ".html")):
            continue
        path = os.path.join(dirpath, fn)
        text = io.open(path, encoding="utf-8", errors="replace").read()
        for m in INVOKE_RE.finditer(text):
            cmd = m.group(1)
            i, depth, j = m.end() - 1, 0, m.end() - 1
            while j < len(text):
                if text[j] == "{":
                    depth += 1
                elif text[j] == "}":
                    depth -= 1
                    if depth == 0:
                        break
                j += 1
            keys = top_keys(text[i + 1 : j])
            line = text[: m.start()].count("\n") + 1
            FRONT.append((cmd, sorted(set(keys)), os.path.relpath(path, ROOT).replace(SEP, "/"), line))
        # ★ 无参 invoke（`invoke("foo")`）—— 上面那条扫不到（见 INVOKE_NOPARAM_RE 注释）
        #   它没有键名 ⇒ keys 恒为空 ⇒ 只会参与"命令名是否存在后端"这一步。
        for m in INVOKE_NOPARAM_RE.finditer(text):
            cmd = m.group(1)
            line = text[: m.start()].count("\n") + 1
            FRONT.append((cmd, [], os.path.relpath(path, ROOT).replace(SEP, "/"), line))

bad, ok, unknown = [], 0, []
for cmd, keys, f, line in FRONT:
    if cmd not in BE:
        unknown.append((cmd, keys, f, line))
        continue
    expected = set(BE[cmd][0])
    got = set(keys)
    if got and not got <= expected:
        bad.append((cmd, BE[cmd][0], BE[cmd][1], keys, f, line))
    else:
        ok += 1

if "--list" in sys.argv:
    for cmd, keys, f, line in FRONT:
        print("  %-28s %s:%s keys=%s" % (cmd, f, line, keys))
    print()

print("后端命令 %d 个 | 前端调用点 %d 处 | 键名匹配 %d | 不匹配 %d | 后端无此命令 %d"
      % (len(BE), len(FRONT), ok, len(bad), len({u[0] for u in unknown})))

if unknown:
    print("\n[提示] 以下调用点的命令名在后端找不到（多为误报：非 invoke 的同名方法，"
          "或本脚本未覆盖的声明写法）—— 人工扫一眼：")
    for cmd, keys, f, line in sorted({(u[0], u[2], u[3], tuple(u[1])) for u in unknown}):
        print("  %-30s %s:%s keys=%s" % (cmd, f, line, list(keys)))

if bad:
    print("\n[失败] 下列调用点的键名与后端参数不符，运行时会报 "
          "`missing required key`：")
    for cmd, expected, raw, keys, f, line in sorted(bad):
        miss = sorted(set(expected) - set(keys))
        print("  %-26s %s:%s" % (cmd, f, line))
        print("      后端参数 %s  ->  期望键 %s" % (raw, expected))
        print("      前端实传 %s   <== 缺/错: %s" % (keys, miss))
    print("\n修法：把前端键名改成后端参数名的 lowerCamelCase 形式。")
    sys.exit(1)

print("\n[通过] 前端 invoke 键名与后端命令参数完全一致。")

# ── 第二道门禁：命令注册对账（2026-09-30，第 4 条静默失效通道）───────────
# 背景（实测证据）：`generate_handler![]` 里漏注册一个命令时，`cargo build`（0 error）、
# `tsc --noEmit`、上面那道键名对账 **三关全都看不见**，症状只在运行时表现为
# `command not found`。本段断言：每个 `#[tauri::command]` 都必须出现在 handler 列表里。
#
# ⚠ 剥离注释是硬要求：第一版探测脚本按顶层逗号切分后**没剥注释**，
#   `// 说明\n  module::func,` 这类"注释行 + 真条目"会让条目解析错位 ⇒ 报出 26 个假阳性。
#   本段实现先把注释（行注释 + 可嵌套块注释）掩成空白，再在"真代码"上提取。


def _comment_spans(text):
    """返回 (start, end) 区间列表：行注释 `//` 与块注释 `/* */`（Rust 可嵌套）。

    ⚠ 只剥注释、**不**碰字符串/字符字面量：Rust 的 `'a` 生命周期与 `'_` 会让"字符串
    掩码"把一大片真代码误判成字面量（实测声明数从 113 掉到 80）。而注释里的伪标记
    才是卡片要求排除的（`#[tauri::command]` 出现在字符串字面量里是荒谬场景）。"""
    spans = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            j = text.find("\n", i)
            end = n if j < 0 else j
            spans.append((i, end))
            i = end
        elif c == "/" and i + 1 < n and text[i + 1] == "*":
            depth, j = 1, i + 2
            while j < n and depth:
                if text[j : j + 2] == "/*":
                    depth += 1
                    j += 2
                elif text[j : j + 2] == "*/":
                    depth -= 1
                    j += 2
                else:
                    j += 1
            spans.append((i, j))
            i = j
        else:
            i += 1
    return spans


def _in_span(pos, spans):
    for s, e in spans:
        if s <= pos < e:
            return True
        if s > pos:
            break
    return False


def _mask_comments(text, spans):
    """把注释区间的字符换成空格（保留长度与换行，行号不漂移）。"""
    chars = list(text)
    for s, e in spans:
        for k in range(s, e):
            if chars[k] not in "\r\n":
                chars[k] = " "
    return "".join(chars)


def _split_top_off(text):
    """同 `split_top`，但每段带起始偏移（供失败时输出 `文件:行号`）。"""
    out, depth, cur, quote, start = [], 0, "", None, 0
    for idx, ch in enumerate(text):
        if quote:
            cur += ch
            if ch == quote:
                quote = None
            continue
        if ch in "\"'":
            quote = ch
            cur += ch
            continue
        if ch in "<([":
            depth += 1
        elif ch in ">)]":
            depth -= 1
        if ch == "," and depth == 0:
            out.append((cur, start))
            cur = ""
            start = idx + 1
        else:
            cur += ch
    if cur.strip():
        out.append((cur, start))
    return out


# ① 声明侧：所有 `#[tauri::command]` 后面紧跟的 fn 名（跳过注释里的伪标记）
declared = {}  # fn 名 -> (相对路径, 行号)
for dirpath, _, files in os.walk(BE_SRC):
    for fn in files:
        if not fn.endswith(".rs") or ".bak" in fn:
            continue
        path = os.path.join(dirpath, fn)
        text = io.open(path, encoding="utf-8", errors="replace").read()
        spans = _comment_spans(text)
        for m in CMD_RE.finditer(text):
            if _in_span(m.start(), spans):
                continue
            name = m.group(2)
            if name in declared:
                continue  # 同名函数多处（cfg 分支等），记第一处即可
            declared[name] = (os.path.relpath(path, ROOT).replace(SEP, "/"),
                              text[: m.start()].count("\n") + 1)

# ② 注册侧：lib.rs 里 `generate_handler![ ... ]` 的条目（配对括号提取，不用"到下一个 ] 为止"）
# ⚠ 括号扫描必须走**掩码文本**：注释里的 `[BUILD]` 这类括号字符会让原始文本的深度失衡
#   （实测吞掉过整个 setup 闭包）。掩码保留长度 ⇒ 偏移/行号在原始文本上仍有效。
lib_path = os.path.join(BE_SRC, "lib.rs")
lib_text = io.open(lib_path, encoding="utf-8", errors="replace").read()
lib_spans = _comment_spans(lib_text)
masked_lib = _mask_comments(lib_text, lib_spans)
registered = {}  # 命令名 -> lib.rs 行号
for hm in re.finditer(r"generate_handler!", masked_lib):
    j = hm.end()
    while j < len(masked_lib) and masked_lib[j] in " \t\r\n":
        j += 1
    if j >= len(masked_lib) or masked_lib[j] != "[":
        continue
    i = j + 1        # content 起点：外层 [ 之后
    depth = 1        # 外层 [ 已计入
    j = i            # 从 content 第一个字符开始扫（否则外层 [ 会被重复计一次）
    while j < len(masked_lib) and depth:
        ch = masked_lib[j]
        if ch == "[":
            depth += 1
        elif ch == "]":
            depth -= 1
        j += 1
    content = lib_text[i : j - 1]  # 配对括号闭合，content 不含最外层 []
    masked = masked_lib[i : j - 1]
    for chunk, off in _split_top_off(masked):
        c = chunk.strip()
        if not c:
            continue
        # ── 剥掉条目上的属性（B1 · 2026-10-11）───────────────────────────────
        # 背景：B1 给 14 条自检命令加了**逐条目** cfg —— 属性一行、命令名一行。
        # 切分后 chunk 里带上了属性行 ⇒ 旧版 `fullmatch` 不匹配 ⇒ 该条目被
        # **静默跳过**（只打一条警告）⇒ 报「差集 14」的**假红**。
        # 属性可能跨多行（`cfg(any(...))` 折行时）⇒ 正则按「`#` 起、配对 `]` 止」整段吃掉。
        # ⚠ 只剥属性，不碰别的写法：剥完仍解析不出名字，照旧 fail-loud。
        c = re.sub(r"#\[[^\[\]]*(?:\[[^\[\]]*\][^\[\]]*)*\]", " ", c).strip()
        if not c:
            print("[警告] 注册条目剥掉属性后为空（已跳过，请人工检查）：%r" % chunk.strip())
            continue
        base = c.split("<", 1)[0].strip()  # 去泛型参数（`cmd::<T>` 之类，本项目暂无用例）
        name = base.rsplit("::", 1)[-1].strip()  # 取路径末段 = 命令名
        if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name):
            print("[警告] 无法解析的注册条目（已跳过，请人工检查）：%r" % c)
            continue
        registered.setdefault(
            name, lib_text[: i + off].count("\n") + 1
        )

missing = sorted(set(declared) - set(registered))  # 声明了却没注册
extra = sorted(set(registered) - set(declared))    # 注册了却没声明

if missing or extra:
    print("\n[失败] 命令注册对账不过（运行时会出现 `command not found`）：")
    for name in missing:
        p, ln = declared[name]
        print("  [未注册] %s:%s %s" % (p, ln, name))
    for name in extra:
        print("  [未声明] src-tauri/src/lib.rs:%s %s" % (registered[name], name))
    print("命令注册对账：声明 %d / 注册 %d / 差集 声明-注册=%d 注册-声明=%d"
          % (len(declared), len(registered), len(missing), len(extra)))
    sys.exit(1)

print("命令注册对账：声明 %d / 注册 %d / 差集 0" % (len(declared), len(registered)))
