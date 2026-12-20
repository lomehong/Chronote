// 字体资源生成器（ui-design v0.3 §4）。
//
// 源是 ui 的两个开发依赖（都精确锁版）：@fontsource-variable/inter 与 @fontsource-variable/noto-sans-sc，
// 都是 SIL OFL 1.1。这里从 node_modules 里挑出要随安装包发的那部分，产出三样东西：
//   ui/public/fonts/InterVariable-latin.woff2        拉丁与数字（可变字重 100–900）
//   ui/public/fonts/noto-sans-sc/<编号>.woff2        中文：按 unicode-range 切的子集（可变字重）
//   ui/src/styles/fonts.css                          @font-face 声明（带 unicode-range：页面用到哪片才取哪片）
// 许可证原文一并拷到 ui/public/fonts/。
//
// 思源黑体的切片按字频编号：119 是最常用的一片（一中新月），编号越小越生僻。只取编号 ≥ 50 的（NOTO_MIN_CHUNK）：
// 约 2.7 MB；砍掉的 1.5 MB 是最生僻的七千多字，由系统自带的微软雅黑兜底（--font-ui 的回退链）。
// 不要按文件顺序砍尾巴——顺序不是字频。
//
// 改字体版本：改 ui/package.json 里的版本号、`npm --prefix ui ci`，再 `node scripts/gen-fonts.mjs`。

import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const UI = join(import.meta.dirname, "..", "ui");
const OUT = join(UI, "public", "fonts");
const INTER = join(UI, "node_modules", "@fontsource-variable", "inter");
const NOTO = join(UI, "node_modules", "@fontsource-variable", "noto-sans-sc");
const NOTO_MIN_CHUNK = 50;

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

rmSync(OUT, { recursive: true, force: true });
mkdirSync(join(OUT, "noto-sans-sc"), { recursive: true });

let css = `/* 由 scripts/gen-fonts.mjs 生成——不要手改。Inter Variable ${version(INTER)} · Noto Sans SC Variable ${version(NOTO)}，
   都是 SIL OFL 1.1（许可证在 ui/public/fonts/）。设计依据见 docs/ui-design-v0.3.md §4。 */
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

// ---------- 思源黑体：常用切片 ----------
const faces = parseFaces(join(NOTO, "index.css"));
const chunks = faces.filter((face) => {
  const name = /noto-sans-sc-([a-z0-9-]+?)-wght-normal/.exec(face.file)?.[1];
  return name === "latin" || (/^\d+$/.test(name ?? "") && Number(name) >= NOTO_MIN_CHUNK);
});
if (chunks.length < 40) throw new Error(`思源黑体切片数不对（${chunks.length}）——包的切法变了，先核对再发`);
for (const face of chunks) {
  const name = /noto-sans-sc-(?:\[)?([a-z0-9-]+?)(?:\])?-wght-normal/.exec(face.file)[1];
  const target = `${name}.woff2`;
  copyFileSync(join(NOTO, "files", face.file), join(OUT, "noto-sans-sc", target));
  total += size(join(OUT, "noto-sans-sc", target));
  css += `@font-face{font-family:"Noto Sans SC Variable";font-style:normal;font-weight:${face.weight};font-display:block;` +
    `src:url("/fonts/noto-sans-sc/${target}") format("woff2-variations");unicode-range:${face.range}}\n`;
}
copyFileSync(join(NOTO, "LICENSE"), join(OUT, "LICENSE-NotoSansSC.txt"));

mkdirSync(join(UI, "src", "styles"), { recursive: true });
writeFileSync(join(UI, "src", "styles", "fonts.css"), css);
const files = readdirSync(join(OUT, "noto-sans-sc")).length;
console.log(`字体已生成：Inter latin + 思源黑体 ${files} 片（编号 ≥ ${NOTO_MIN_CHUNK}），共 ${mb(total)}；fonts.css 已更新`);

function version(dir) {
  return JSON.parse(readFileSync(join(dir, "package.json"), "utf8")).version;
}
