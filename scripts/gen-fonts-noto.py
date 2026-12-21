#!/usr/bin/env python3
"""把 Noto Sans SC 可变字体子集化成**单个** woff2（由 scripts/gen-fonts.mjs --regen-noto 调用，也可手动运行）。

为什么不再用 fontsource 的 unicode-range 切片（2026-12-21 性能优化）：
  Google 按字频把常用汉字分散在几十个切片里，正文每隔几个字就要在切片之间切换字体；
  Blink 的行布局代价 ≈ 行数 × 字体运行段数，长中文（≥ 2 万字的段落 / 预览）因此呈超线性变慢
  （9 万字预览一次布局 ~750 ms）。合成单文件后同样的文本 ~10–60 ms，字形与排版不变。

做法与 scripts/gen-fonts.mjs 的口径一致：码点集合 = fontsource 切片里编号 ≥ 50 的各片 + latin 片的并集
（砍掉的最生僻七千多字仍由系统字体兜底）。字形数据来自 Google Fonts 仓库里同一版本的完整可变字体
（下面的 SHA-256 锁定，下载后缓存到 scripts/.font-cache/）。

依赖：Python 3.9+、fontTools、brotli（python -m pip install fonttools brotli）。只在改字体版本时运行，CI 不跑。
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import sys
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UI = os.path.join(ROOT, "ui")
NOTO = os.path.join(UI, "node_modules", "@fontsource-variable", "noto-sans-sc")
OUT_DIR = os.path.join(UI, "public", "fonts")
OUT_FONT = os.path.join(OUT_DIR, "NotoSansSC-common.woff2")
OUT_SIDECAR = os.path.join(OUT_DIR, "NotoSansSC-common.json")
CACHE = os.path.join(ROOT, "scripts", ".font-cache")
FULL_NAME = "NotoSansSC-VF.ttf"

# google/fonts 仓库里 NotoSansSC[wght].ttf 的最后一次提交（2022-12-09 hotfix2）即 fontsource v41 所用版本；
# 两个镜像指向同一文件，内容以 SHA-256 为准。
FULL_COMMIT = "2894aab31764f10f29c421bdfd2340d3b382d384"
FULL_URLS = [
    f"https://cdn.jsdelivr.net/gh/google/fonts@{FULL_COMMIT}/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf",
    f"https://raw.githubusercontent.com/google/fonts/{FULL_COMMIT}/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf",
]
FULL_SHA256 = "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da"
# fontsource 切片里实际保留的 OpenType 特性（kern / halt / palt / vert …），子集化时原样保留。
LAYOUT_FEATURES = ["ccmp", "halt", "kern", "liga", "locl", "mark", "palt", "vert", "vhal", "vkrn", "vpal", "vrt2"]
NOTO_MIN_CHUNK = 50


def sha256_of(path: str) -> str:
    with open(path, "rb") as fh:
        return hashlib.sha256(fh.read()).hexdigest()


def parse_faces(css_path: str) -> list[dict]:
    css = open(css_path, encoding="utf-8").read()
    faces = []
    for body in css.split("@font-face")[1:]:
        file_m = re.search(r"url\(\./files/([^)]+\.woff2)\)", body)
        weight_m = re.search(r"font-weight:\s*([^;]+)", body)
        if file_m and weight_m:
            faces.append({"file": file_m.group(1), "weight": weight_m.group(1).strip()})
    return faces


def chunk_name(file_name: str) -> str | None:
    match = re.search(r"noto-sans-sc-\[?([a-z0-9-]+?)\]?-wght-normal", file_name)
    return match.group(1) if match else None


def ensure_full_font() -> str:
    os.makedirs(CACHE, exist_ok=True)
    cached = os.path.join(CACHE, FULL_NAME)
    if os.path.exists(cached) and sha256_of(cached) == FULL_SHA256:
        return cached
    last_error: Exception | None = None
    for url in FULL_URLS:
        try:
            print(f"下载完整字体：{url}")
            with urllib.request.urlopen(url, timeout=600) as resp:
                data = resp.read()
        except Exception as error:  # noqa: BLE001 - 逐个镜像尝试
            last_error = error
            continue
        if hashlib.sha256(data).hexdigest() != FULL_SHA256:
            last_error = RuntimeError(f"{url} 的 SHA-256 与锁定值不符")
            continue
        with open(cached, "wb") as fh:
            fh.write(data)
        return cached
    raise SystemExit(f"完整字体下载失败：{last_error}")


def main() -> int:
    try:
        import brotli  # noqa: F401
        from fontTools import subset
        from fontTools.ttLib import TTFont
    except ImportError as error:
        raise SystemExit(f"缺少依赖（{error.name}）：python -m pip install fonttools brotli") from error

    package = json.load(open(os.path.join(NOTO, "package.json"), encoding="utf-8"))
    chunks = [
        face
        for face in parse_faces(os.path.join(NOTO, "index.css"))
        if (name := chunk_name(face["file"])) is not None and (name == "latin" or (name.isdigit() and int(name) >= NOTO_MIN_CHUNK))
    ]
    if len(chunks) < 40:
        raise SystemExit(f"思源黑体切片数不对（{len(chunks)}）——包的切法变了，先核对再生成")
    codepoints: set[int] = set()
    for face in chunks:
        slice_font = TTFont(os.path.join(NOTO, "files", face["file"]))
        codepoints |= set(slice_font.getBestCmap().keys())
        slice_font.close()
    weights = {face["weight"] for face in chunks}
    if len(weights) != 1:
        raise SystemExit(f"切片字重声明不一致：{sorted(weights)}")

    full = ensure_full_font()
    options = subset.Options()
    options.flavor = "woff2"
    options.layout_features = LAYOUT_FEATURES
    options.notdef_outline = True
    options.recommended_glyphs = True
    font = subset.load_font(full, options)
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=codepoints)
    subsetter.subset(font)
    os.makedirs(OUT_DIR, exist_ok=True)
    subset.save_font(font, OUT_FONT, options)

    built = TTFont(OUT_FONT)
    covered = set(built.getBestCmap().keys())
    missing = codepoints - covered
    if missing:
        raise SystemExit(f"子集化后缺少 {len(missing)} 个码点（首个 U+{min(missing):04X}）——完整字体与切片版本不一致")
    sidecar = {
        "fontsourceVersion": package["version"],
        "weight": chunks[0]["weight"],
        "codepoints": len(codepoints),
        "glyphs": len(built.getGlyphOrder()),
        "sha256": sha256_of(OUT_FONT),
        "bytes": os.path.getsize(OUT_FONT),
        "sourceCommit": FULL_COMMIT,
        "sourceSha256": FULL_SHA256,
        "layoutFeatures": LAYOUT_FEATURES,
    }
    with open(OUT_SIDECAR, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(sidecar, fh, ensure_ascii=False, indent=2)
        fh.write("\n")
    print(
        f"Noto Sans SC Variable {package['version']}：{len(codepoints)} 码点 / {sidecar['glyphs']} 字形 → "
        f"{sidecar['bytes'] / 1048576:.2f} MB 单文件（sha256 {sidecar['sha256'][:12]}…）"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
