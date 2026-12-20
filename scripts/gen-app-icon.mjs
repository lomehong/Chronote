import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";

const ROOT = join(import.meta.dirname, "..");
const BRAND = join(ROOT, "assets", "brand");
const FILES = [
  ["app-icon.png", "src-tauri/icons/app-icon.png"],
  ["sizes/32x32.png", "src-tauri/icons/32x32.png"],
  ["sizes/128x128.png", "src-tauri/icons/128x128.png"],
  ["sizes/256x256.png", "src-tauri/icons/128x128@2x.png"],
  ["icon.ico", "src-tauri/icons/icon.ico"],
  ["app-icon.svg", "ui/public/brand/app-icon.svg"],
  ["logo-light.png", "ui/public/brand/logo-light.png"],
  ["logo-dark.png", "ui/public/brand/logo-dark.png"],
  ["favicon.svg", "ui/public/favicon.svg"],
  ["favicon.ico", "ui/public/favicon.ico"],
];

for (const [source, target] of FILES) {
  const output = join(ROOT, target);
  mkdirSync(dirname(output), { recursive: true });
  copyFileSync(join(BRAND, source), output);
}

console.log(`已同步时简折页品牌资源（${FILES.length} 个文件）。`);
