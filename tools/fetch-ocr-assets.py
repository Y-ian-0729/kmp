#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""把 OCR 运行资产从**本机已装的 Python 包**里取出来，落到 `src-tauri/assets/ocr/`。

── 为什么不从 GitHub / HuggingFace 下载 ─────────────────────────────────
① 本机到 github.com 抖动大（实测均值 272 ms、最差 1114 ms，11 倍），构建期下载是最脆的一环；
② 这些资产**本机已经有了**（rapidocr-onnxruntime 与 onnxruntime 两个 wheel 里），
   从本地取 = 快、可复现、零网络。
③ 与 `kmp_images::materialize_bytes` 的内容寻址同一思路：**资产来源明确、可校验**。

资产清单（≈31 MB，**不入库**）：
    onnxruntime.dll                  ~18.4 MB   ONNX Runtime 1.30.0（`ort` 动态加载它）
    onnxruntime_providers_shared.dll  ~0.1 MB   随 ORT 一起
    ch_PP-OCRv3_det_infer.onnx        ~2.4 MB   文本检测（DB）
    ch_PP-OCRv3_rec_infer.onnx       ~10.7 MB   文本识别（CRNN+CTC）
    assets.json                                 清单 + sha256（供运行时自检与"冻结"版本判定）

⚠ **字符集不需要单独文件**：它内嵌在 rec 模型的 metadata 里
   （`get_modelmeta().custom_metadata_map['character']`），Rust 侧同样读得到。

用法：
    python tools/fetch-ocr-assets.py            # 从本地 site-packages 取
    python tools/fetch-ocr-assets.py --from <dir>   # 从指定目录取（换机时用）
"""
import argparse
import hashlib
import io
import json
import os
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
DEST = os.path.join(HERE, "..", "assets", "ocr")

# 资产名 → 在源目录里的相对路径（允许多个候选）
# 资产名 → (包名, 包内相对路径)
WANTED = {
    "onnxruntime.dll": ("onnxruntime", "capi/onnxruntime.dll"),
    "onnxruntime_providers_shared.dll": ("onnxruntime", "capi/onnxruntime_providers_shared.dll"),
    "ch_PP-OCRv3_det_infer.onnx": ("rapidocr_onnxruntime", "models/ch_PP-OCRv3_det_infer.onnx"),
    "ch_PP-OCRv3_rec_infer.onnx": ("rapidocr_onnxruntime", "models/ch_PP-OCRv3_rec_infer.onnx"),
}


def auto_sources():
    r"""**直接问模块自己住在哪**（比猜 site-packages 稳）。

    实测坑：这个 venv 下 `site.getsitepackages()` 返回的是 venv 根
    （`...\envs\default`），而包实际在 `...\envs\default\Lib\site-packages`
    —— 按前者找会得到"四个资产全缺"，看起来像没装。
    改成 import 后取 `__file__` 的父目录，与"包在哪"永远一致。
    """
    dirs = {}
    try:
        import onnxruntime
        dirs['onnxruntime'] = os.path.dirname(os.path.abspath(onnxruntime.__file__))
    except Exception as e:
        print('  ! onnxruntime 不可导入:', e)
    try:
        import rapidocr_onnxruntime
        dirs['rapidocr_onnxruntime'] = os.path.dirname(os.path.abspath(rapidocr_onnxruntime.__file__))
    except Exception as e:
        print('  ! rapidocr_onnxruntime 不可导入:', e)
    return dirs


def sha256(path):
    h = hashlib.sha256()
    with io.open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--from", dest="src", default=None, help="源目录（含 onnxruntime/ 与 rapidocr_onnxruntime/）")
    ap.add_argument("--force", action="store_true")
    args = ap.parse_args()

    if args.src:
        # 手工指定时，仍按"包目录"结构找
        roots = {'onnxruntime': os.path.join(args.src, 'onnxruntime'),
                 'rapidocr_onnxruntime': os.path.join(args.src, 'rapidocr_onnxruntime')}
    else:
        roots = auto_sources()
    for k, v in roots.items():
        print('  包 %-22s -> %s%s' % (k, v, '' if os.path.isdir(v) else '   （不存在）'))
    if not roots:
        print("!! 一个包都找不到", file=sys.stderr)
        return 2

    dest = os.path.abspath(DEST)
    os.makedirs(dest, exist_ok=True)

    manifest = {}
    missing = []
    for name, (pkg, rel) in WANTED.items():
        found = None
        root = roots.get(pkg)
        if root:
            p = os.path.join(root, rel.replace("/", os.sep))
            if os.path.isfile(p):
                found = p
        if not found:
            missing.append(name)
            continue
        out = os.path.join(dest, name)
        if os.path.exists(out) and not args.force and os.path.getsize(out) == os.path.getsize(found):
            print("  = 已存在且同尺寸，跳过", name)
        else:
            shutil.copyfile(found, out)
            print("  + 复制", name, "%.1f MB" % (os.path.getsize(out) / 1048576.0))
        manifest[name] = {"sha256": sha256(out), "bytes": os.path.getsize(out),
                          "from": found}

    # 清单落盘：运行时自检与"冻结版本"判定都读它
    man_path = os.path.join(dest, "assets.json")
    with io.open(man_path, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps({"assets": manifest, "note": "由 tools/fetch-ocr-assets.py 生成；不入库，可随时重建"},
                           ensure_ascii=False, indent=1) + "\n")
    print("清单 ->", os.path.relpath(man_path, HERE))

    if missing:
        print("\n!! 缺以下资产（源目录里没找到）：", file=sys.stderr)
        for m in missing:
            print("   ", m, file=sys.stderr)
        print("   提示：先把 rapidocr-onnxruntime 与 onnxruntime 装上（pip install rapidocr-onnxruntime）",
              file=sys.stderr)
        return 3
    print("\nOK 资产齐备")
    return 0


if __name__ == "__main__":
    sys.exit(main())
