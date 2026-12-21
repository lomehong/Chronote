// 发布资产验证（docs/release-update.md §2「发布后」）：下载某个正式版的安装包、.sig 与 latest.json 到一个空目录后运行——
//   gh release download vX.Y.Z --dir <空目录>
//   node scripts/verify-release.mjs X.Y.Z <空目录>
// 校验：安装包 minisign 签名（Ed25519 over BLAKE2b-512，公钥取自 src-tauri/tauri.conf.json 的 updater.pubkey）与
// trusted comment 全局签名、latest.json 的版本 / 平台条目 / 签名 / 下载地址，以及安装包（7z 可选）里是否含双 exe。
// 只读文件、不联网；任何一项失败退出码为 1。

import { createHash, createPublicKey, verify } from "node:crypto";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const VERSION = process.argv[2];
const DIR = process.argv[3];
if (!VERSION || !DIR || !fs.existsSync(DIR)) {
  console.error("用法：node scripts/verify-release.mjs X.Y.Z <已用 gh release download 下载好资产的目录>");
  process.exit(2);
}
const EXE = path.join(DIR, `Chronote_${VERSION}_x64-setup.exe`);
const SIG = `${EXE}.sig`;
const LATEST = path.join(DIR, "latest.json");
const conf = JSON.parse(fs.readFileSync(path.join(ROOT, "src-tauri", "tauri.conf.json"), "utf8"));
const results = [];
const check = (name, ok, detail = "") => {
  results.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"} ${name} ${detail}`);
};
for (const file of [EXE, SIG, LATEST]) {
  if (!fs.existsSync(file)) {
    console.error(`缺少 ${file}`);
    process.exit(2);
  }
}

const data = fs.readFileSync(EXE);
const sha256 = createHash("sha256").update(data).digest("hex");
console.log(`安装包 ${data.length} 字节 sha256 ${sha256}`);

// .sig 是 base64(minisign 签名文件)；tauri.conf.json 的 pubkey 是 base64(minisign 公钥文件)。
const lines = (b64) => Buffer.from(b64, "base64").toString("utf8").split(/\r?\n/).map((l) => l.trim());
const sigLines = lines(fs.readFileSync(SIG, "utf8").trim());
const signature = Buffer.from(sigLines.find((l) => l && !l.includes("comment:")), "base64").subarray(10); // 2 算法 + 8 key id + 64 签名
const pubLine = lines(conf.plugins.updater.pubkey).find((l) => l && !l.includes("comment:"));
const pubRaw = Buffer.from(pubLine, "base64").subarray(10); // 2 算法 + 8 key id + 32 Ed25519 公钥
const key = createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), pubRaw]), format: "der", type: "spki" });
// minisign 默认对文件的 BLAKE2b-512 摘要签名（签名行首 "ED"），不是原始字节。
const valid = verify(null, createHash("blake2b512").update(data).digest(), key, signature);
check("安装包 minisign 签名", valid);
const trustedIdx = sigLines.findIndex((l) => l.startsWith("trusted comment:"));
const comment = sigLines[trustedIdx].slice("trusted comment:".length).trim();
check("trusted comment 全局签名", verify(null, Buffer.concat([signature, Buffer.from(comment, "utf8")]), key, Buffer.from(sigLines[trustedIdx + 1], "base64")), comment);

const latest = JSON.parse(fs.readFileSync(LATEST, "utf8"));
const platform = latest.platforms["windows-x86_64"] ?? null;
check("latest.json 版本", latest.version === VERSION, String(latest.version));
if (conf.version !== VERSION) console.log(`提示：tauri.conf.json 当前版本是 ${conf.version}，与被验证的 ${VERSION} 不同（旧版资产复核时属正常）`);
check("latest.json 含 windows-x86_64", !!platform);
if (platform) {
  const latestSig = lines(platform.signature).find((l) => l && !l.includes("comment:"));
  check("latest.json 签名与 .sig 一致", latestSig === sigLines.find((l) => l && !l.includes("comment:")));
  check("latest.json 下载地址指向该 tag 的安装包", platform.url.endsWith(`/releases/download/v${VERSION}/Chronote_${VERSION}_x64-setup.exe`), platform.url);
}

const sevenZip = ["C:/Program Files/7-Zip/7z.exe", "C:/Program Files (x86)/7-Zip/7z.exe"].find((p) => fs.existsSync(p));
if (sevenZip) {
  const listing = execFileSync(sevenZip, ["l", EXE], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  const names = new Set(listing.split(/\r?\n/).map((l) => (l.trim().split(/\s+/).pop() ?? "").split(/[\\/]/).pop() ?? ""));
  check("安装包含 chronote.exe 与 chronote-agent.exe", names.has("chronote.exe") && names.has("chronote-agent.exe"));
} else {
  console.log("SKIP 未找到 7z，未列出安装包内容");
}

const failed = results.filter((ok) => !ok).length;
console.log(failed === 0 ? `全部通过（${results.length} 项）` : `${failed} 项失败`);
process.exit(failed === 0 ? 0 : 1);
