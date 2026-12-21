// 字体资源生成器（ui-design v0.3 §4）。
//
// 源是 ui 的两个开发依赖（都精确锁版）：@fontsource-variable/inter 与 @fontsource-variable/noto-sans-sc，
// 都是 SIL OFL 1.1。产出两样东西：
//   ui/public/fonts/InterVariable-latin.woff2        拉丁与数字（可变字重 100–900）
//   ui/public/fonts/NotoSansSC-common.woff2          中文：**单个**子集文件（可变字重），覆盖 fontsource 切片编号 ≥ 50 + latin 的全部码点
//   ui/src/styles/fonts.css                          @font-face 声明（Noto 只声明一条、不带 unicode-range）
// 许可证原文一并拷到 ui/public/fonts/。
//
// 为什么中文不再按字频切片（2026-12-21 性能优化，docs/reports/perf-optimization-2026-12-21.md）：
//   切片把常用汉字分散在几十个 unicode-range 子集里，正文每隔几个字就要切换字体，Blink 的行布局代价
//   ≈ 行数 × 字体运行段数，几万字的长段落 / 预览因此呈超线性变慢（9 万字预览一次布局 ~750 ms）。
//   单文件同样的文本 ~10–60 ms；码点集合、字形、排版完全不变，只是不再按需分片加载。
//
// 改字体版本：改 ui/package.json 里的版本号、`npm --prefix ui ci`，再 `node scripts/gen-fonts.mjs --regen-noto`
// （--regen-noto 会调用 scripts/gen-fonts-noto.py 用完整字体重新子集化；需要 Python + fontTools + brotli，
// 平时运行只校验已入库的子集文件与 sidecar，不需要 Python）。只改样式则直接 `node scripts/gen-fonts.mjs`。

import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join } from "node:path";

const ROOT = join(import.meta.dirname, "..");
const UI = join(ROOT, "ui");
const OUT = join(UI, "public", "fonts");
const INTER = join(UI, "node_modules", "@fontsource-variable", "inter");
const NOTO = join(UI, "node_modules", "@fontsource-variable", "noto-sans-sc");
const NOTO_FONT = join(OUT, "NotoSansSC-common.woff2");
const NOTO_SIDECAR = join(OUT, "NotoSansSC-common.json");
const REGEN_NOTO = process.argv.includes("--regen-noto");

for (const dir of [INTER, NOTO]) {
  if (!existsSync(join(dir, "index.css"))) {
    console.error(`找不到 ${dir}——先 npm --prefix ui ci`);
    process.exit(1);
  }
}

/** 把 fontsource 的一份 @font-face 样式表拆成 { file, weight, range }。 */
function parseFaces(cssPath) {
  const css = readFileSync(cssPath, "utf8");
  return css
    .split("@font-face")
    .slice(1)
    .map((body) => ({
      file: /url\(\.\/files\/([^)]+\.woff2)\)/.exec(body)?.[1],
      weight: /font-weight:\s*([^;]+)/.exec(body)?.[1].trim(),
      range: /unicode-range:\s*([^;]+)/.exec(body)?.[1].trim(),
    }))
    .filter((face) => face.file && face.range && face.weight);
}

const size = (file) => statSync(file).size;
const mb = (bytes) => `${(bytes / 1048576).toFixed(2)} MB`;
const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

function version(dir) {
  return JSON.parse(readFileSync(join(dir, "package.json"), "utf8")).version;
}

// 只清理本脚本管理的产物；已入库的 Noto 单文件子集保留（缺失或版本不符时才重新生成）。
for (const name of ["InterVariable-latin.woff2", "LICENSE-Inter.txt", "LICENSE-NotoSansSC.txt"]) {
  rmSync(join(OUT, name), { force: true });
}
rmSync(join(OUT, "noto-sans-sc"), { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });

/** 读取并校验 Noto 子集 sidecar；返回 null 表示需要重新生成。 */
function notoSidecar() {
  if (!existsSync(NOTO_FONT) || !existsSync(NOTO_SIDECAR)) return null;
  const sidecar = JSON.parse(readFileSync(NOTO_SIDECAR, "utf8"));
  if (sidecar.fontsourceVersion !== version(NOTO)) {
    console.error(`Noto 子集来自 fontsource ${sidecar.fontsourceVersion}，当前安装的是 ${version(NOTO)}——需要 --regen-noto`);
    return null;
  }
  if (sidecar.sha256 !== sha256(NOTO_FONT)) {
    console.error("NotoSansSC-common.woff2 与 sidecar 记录的 SHA-256 不符——文件被改动过，需要 --regen-noto");
    return null;
  }
  return sidecar;
}

let sidecar = notoSidecar();
if (!sidecar) {
  if (!REGEN_NOTO) {
    console.error("缺少可用的 Noto 单文件子集：运行 node scripts/gen-fonts.mjs --regen-noto（需要 Python + fontTools + brotli）");
    process.exit(1);
  }
  const result = spawnSync("python", [join(ROOT, "scripts", "gen-fonts-noto.py")], { stdio: "inherit" });
  if (result.status !== 0) process.exit(result.status ?? 1);
  sidecar = notoSidecar();
  if (!sidecar) process.exit(1);
}

let css = `/* 由 scripts/gen-fonts.mjs 生成——不要手改。Inter Variable ${version(INTER)} · Noto Sans SC Variable ${version(NOTO)}，
   都是 SIL OFL 1.1（许可证在 ui/public/fonts/）。设计依据见 docs/ui-design-v0.3.md §4。
   Noto 是单个子集文件（${sidecar.codepoints} 码点）：不再按 unicode-range 分片，原因见 scripts/gen-fonts.mjs 头注。 */
`;
let total = 0;

// ---------- Inter：拉丁与数字 ----------
const inter = parseFaces(join(INTER, "index.css")).find((face) => face.file === "inter-latin-wght-normal.woff2");
if (!inter) throw new Error("inter 包里没有 latin 可变字重子集");
copyFileSync(join(INTER, "files", inter.file), join(OUT, "InterVariable-latin.woff2"));
copyFileSync(join(INTER, "LICENSE"), join(OUT, "LICENSE-Inter.txt"));
total += size(join(OUT, "InterVariable-latin.woff2"));
css += `@font-face{font-family:"Inter Variable";font-style:normal;font-weight:${inter.weight};font-display:block;` +
  `src:url("/fonts/InterVariable-latin.woff2") format("woff2-variations");unicode-range:${inter.range}}\n`;

// ---------- 思源黑体：单个子集文件（由 gen-fonts-noto.py 产出并校验） ----------
copyFileSync(join(NOTO, "LICENSE"), join(OUT, "LICENSE-NotoSansSC.txt"));
total += size(NOTO_FONT);
css += `@font-face{font-family:"Noto Sans SC Variable";font-style:normal;font-weight:${sidecar.weight};font-display:block;` +
  `src:url("/fonts/NotoSansSC-common.woff2") format("woff2-variations")}\n`;

mkdirSync(join(UI, "src", "styles"), { recursive: true });
writeFileSync(join(UI, "src", "styles", "fonts.css"), css);
console.log(`字体已生成：Inter latin + 思源黑体单文件（${sidecar.codepoints} 码点 / ${sidecar.glyphs} 字形），共 ${mb(total)}；fonts.css 已更新`);
