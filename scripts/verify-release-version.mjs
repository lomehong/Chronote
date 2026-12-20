// 发布前校验：tag（vX.Y.Z）必须与 tauri.conf.json、根 Cargo.toml workspace、ui/package.json 的版本一致。
// 用法：node scripts/verify-release-version.mjs v0.2.0

import { readFileSync } from "node:fs";

const tag = (process.argv[2] ?? "").trim();
const match = /^v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/.exec(tag);
if (!match) {
  console.error(`发布 tag 必须形如 vX.Y.Z（当前：${tag || "（空）"}）`);
  process.exit(1);
}
const expected = match[1];

const tauri = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
const cargo = readFileSync("Cargo.toml", "utf8");
const cargoVersion = /\[workspace\.package\][\s\S]*?^\s*version\s*=\s*"([^"]+)"/m.exec(cargo)?.[1];
const pkg = JSON.parse(readFileSync("ui/package.json", "utf8"));

const checks = [
  ["src-tauri/tauri.conf.json version", tauri.version],
  ["Cargo.toml [workspace.package] version", cargoVersion],
  ["ui/package.json version", pkg.version],
];
let bad = false;
for (const [name, actual] of checks) {
  if (actual !== expected) {
    console.error(`版本不一致：${name} = ${actual ?? "（未找到）"}，tag 期望 ${expected}`);
    bad = true;
  }
}
if (bad) process.exit(1);
console.log(`版本一致：${expected}（tag ${tag}）`);
