// 生成 Tauri Updater 的 latest.json（Windows x64 NSIS）。
// 用法：
//   node scripts/make-latest-json.mjs --version 0.2.0 --tag v0.2.0 \
//     --sig target/release/bundle/nsis/Chronote_0.2.0_x64-setup.exe.sig \
//     --asset Chronote_0.2.0_x64-setup.exe --out latest.json [--notes "..."]
// 下载地址默认指向 https://github.com/<GITHUB_REPOSITORY>/releases/download/<tag>/<asset>。

import { readFileSync, writeFileSync } from "node:fs";

function arg(name, fallback = "") {
  const index = process.argv.indexOf(`--${name}`);
  return index >= 0 && process.argv[index + 1] !== undefined ? process.argv[index + 1] : fallback;
}

const version = arg("version");
const tag = arg("tag", version ? `v${version}` : "");
const sigPath = arg("sig");
const asset = arg("asset");
const out = arg("out", "latest.json");
const notes = arg("notes", "");
const repo = process.env.GITHUB_REPOSITORY || "lomehong/Chronote";
const server = process.env.GITHUB_SERVER_URL || "https://github.com";

if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error(`--version 不合法：${version}`);
  process.exit(1);
}
if (!/^v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(tag)) {
  console.error(`--tag 不合法：${tag}`);
  process.exit(1);
}
if (!sigPath || !asset) {
  console.error("缺少 --sig 或 --asset");
  process.exit(1);
}
const signature = readFileSync(sigPath, "utf8").trim();
if (!signature) {
  console.error("签名文件为空");
  process.exit(1);
}
const url = `${server}/${repo}/releases/download/${tag}/${asset}`;
const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  platforms: {
    "windows-x86_64": {
      signature,
      url,
    },
  },
};
writeFileSync(out, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
console.log(`已生成 ${out}：v${version} -> ${url}`);
