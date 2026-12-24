#!/usr/bin/env bash
# 结构守卫（技术方案 §12.4）。每次报“完成”前运行：bash scripts/structure-guards.sh
#
# 1) 全仓 .rs 不出现 unsafe（注释行除外）；
# 2) chronote-core / chronote-storage / chronote-markdown 的依赖树里没有 tauri；
# 3) ui/src 不出现 fetch(、XMLHttpRequest、http:// / https:// 字面量（无允许名单）；
# 4) capability 文件不含 :deny-，权限逐项列出（不用 *:default 默认集合，窗口逐项列出、不用通配）；
# 5) 依赖版本只在根 Cargo.toml 的 [workspace.dependencies] 声明一次，成员 crate 只写 workspace = true；
# 6) 字体：fonts.css 引用的每个分片都在 ui/public/fonts，两份 OFL 许可证随字体入库，tokens.css 引用字体族；
# 7) 外联 HTTP 跟随系统代理（应用壳依赖图里 reqwest 启用 system-proxy），回环客户端显式 no_proxy()；
# 8) IPC 命令名对齐：界面里 invoke 的每个命令都注册在 lib.rs 的 generate_handler! 里（debug_* 只能在调试清单），
#    发布清单里的每个命令都有界面调用（防止注册了却前端漏接）。
set -euo pipefail
cd "$(dirname "$0")/.."

fail() { echo "FAIL: $*" >&2; exit 1; }

# 1) 全仓不写 unsafe（注释行除外）
bad=$(grep -rn --include="*.rs" -E '\bunsafe\b' crates src-tauri/src 2>/dev/null \
  | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' || true)
if [ -n "$bad" ]; then
  fail "出现 unsafe（全仓禁止，注释除外）："$'\n'"$bad"
fi

# 2) 三个纯逻辑 / 存储 crate 的依赖树里没有 tauri
for crate in chronote-core chronote-storage chronote-markdown; do
  if cargo tree -p "$crate" -e normal --prefix none 2>/dev/null | grep -qE '^tauri( |$)'; then
    fail "$crate 的依赖树里出现了 tauri（技术方案 1.3-1）"
  fi
done

# 3) 前端源码不做任何网络访问、不出现 URL 字面量（允许名单：无；技术方案 8.4、12.4-3）
hits=$(grep -rnE 'fetch\(|XMLHttpRequest|https?://' ui/src 2>/dev/null || true)
if [ -n "$hits" ]; then
  fail "ui/src 出现网络访问或 URL 字面量（允许名单为空）："$'\n'"$hits"
fi

# 4) capabilities：不含 deny-，权限逐项列出
cap_report=$(node -e '
const fs = require("fs");
const dir = "src-tauri/capabilities";
if (!fs.existsSync(dir)) { console.log("缺少 src-tauri/capabilities"); process.exit(1); }
const files = fs.readdirSync(dir).filter((f) => f.endsWith(".json"));
if (files.length === 0) { console.log("capabilities 为空"); process.exit(1); }
const bad = [];
for (const f of files) {
  let cap;
  try { cap = JSON.parse(fs.readFileSync(dir + "/" + f, "utf8")); }
  catch (e) { bad.push(`${f}: 不是合法 JSON（${e.message}）`); continue; }
  if (!Array.isArray(cap.windows) || cap.windows.length === 0) bad.push(`${f}: windows 必须逐项列出窗口标签`);
  for (const w of cap.windows ?? []) {
    if (!/^[a-z0-9-]+$/.test(String(w))) bad.push(`${f}: 窗口标签不合法或为通配：${w}`);
  }
  if (!Array.isArray(cap.permissions) || cap.permissions.length === 0) bad.push(`${f}: permissions 必须逐项列出`);
  for (const p of cap.permissions ?? []) {
    const s = String(p);
    if (s.includes(":deny-")) bad.push(`${f}: 不许用 deny-（不按窗口生效，技术方案 8.4）：${s}`);
    if (s === "core:default" || /(^|:)default$/.test(s)) bad.push(`${f}: 权限必须逐项列出，不用默认集合：${s}`);
    if (s.includes("*")) bad.push(`${f}: 不许通配权限：${s}`);
    if (!/^(core:)?[a-z0-9-]+:[a-z0-9-]+(:[a-z0-9-]+)*$/.test(s)) bad.push(`${f}: 权限名不合法：${s}`);
  }
}
if (bad.length > 0) { console.log(bad.join("\n")); process.exit(1); }
' 2>&1) || fail "capabilities 不符合最小权限（技术方案 8.4）："$'\n'"$cap_report"

# 5) 依赖版本只声明一次
dep_report=$(node -e '
const fs = require("fs");
const root = fs.readFileSync("Cargo.toml", "utf8");
const ws = /\[workspace\][\s\S]*?members\s*=\s*\[([\s\S]*?)\]/.exec(root);
if (!ws) { console.log("根 Cargo.toml 找不到 [workspace].members"); process.exit(1); }
const members = [...ws[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
const bad = [];
for (const m of members) {
  const file = m + "/Cargo.toml";
  if (!fs.existsSync(file)) { bad.push(`${file}: 不存在`); continue; }
  const text = fs.readFileSync(file, "utf8");
  if (/^\[workspace\.dependencies\]/m.test(text)) bad.push(`${file}: 成员清单不得声明 [workspace.dependencies]`);
  const lines = text.split(/\r?\n/);
  let section = "";
  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i];
    const line = raw.replace(/#.*$/, "").trim();
    if (!line) continue;
    const sec = /^\[([^\]]+)\]$/.exec(line);
    if (sec) { section = sec[1].trim(); continue; }
    const isDepSection = /(^|\.)dependencies$/.test(section) || section === "dev-dependencies" || section === "build-dependencies";
    if (!isDepSection) continue;
    if (section.startsWith("workspace")) continue;
    const kv = /^([A-Za-z0-9_-]+)\s*=\s*(.+)$/.exec(line);
    if (!kv) { bad.push(`${file}:${i + 1}: 无法解析的依赖行：${line}`); continue; }
    const value = kv[2];
    if (!/workspace\s*=\s*true/.test(value)) bad.push(`${file}:${i + 1}: ${kv[1]} 必须写 workspace = true（版本只在根 Cargo.toml 声明）`);
    if (/\b(version|path|git)\s*=/.test(value)) bad.push(`${file}:${i + 1}: ${kv[1]} 不得在成员清单里写 version / path / git`);
  }
}
const rootCount = (root.match(/^\[workspace\.dependencies\]/gm) || []).length;
if (rootCount !== 1) bad.push(`根 Cargo.toml 应恰有一处 [workspace.dependencies]（当前 ${rootCount}）`);
if (bad.length > 0) { console.log(bad.join("\n")); process.exit(1); }
' 2>&1) || fail "依赖声明不符合约定（技术方案 1.3-5）："$'\n'"$dep_report"

# 6) 字体资源完整（ui-design §4）
font_report=$(node -e '
const fs = require("fs");
const cssPath = "ui/src/styles/fonts.css";
if (!fs.existsSync(cssPath)) { console.log("缺少 ui/src/styles/fonts.css（运行 node scripts/gen-fonts.mjs）"); process.exit(1); }
const css = fs.readFileSync(cssPath, "utf8");
const urls = [...new Set([...css.matchAll(/url\("\/fonts\/([^"]+)"\)/g)].map((m) => m[1]))];
const problems = [];
if (urls.length === 0) problems.push("fonts.css 里没有任何 @font-face 字体");
const missing = urls.filter((p) => !fs.existsSync("ui/public/fonts/" + p));
if (missing.length) problems.push("缺少字体分片：" + missing.join("、"));
const licenses = ["LICENSE-Inter.txt", "LICENSE-NotoSansSC.txt"].filter((p) => !fs.existsSync("ui/public/fonts/" + p));
if (licenses.length) problems.push("缺少许可证：" + licenses.join("、"));
const tokens = fs.readFileSync("ui/src/styles/tokens.css", "utf8");
const families = [...new Set([...css.matchAll(/font-family:"([^"]+)"/g)].map((m) => m[1]))];
const unnamed = families.filter((f) => !tokens.includes("\"" + f + "\""));
if (unnamed.length) problems.push("tokens.css 的 --font-ui 没有引用字体族：" + unnamed.join("、"));
if (problems.length) { console.log(problems.join("\n")); process.exit(1); }
' 2>&1) || fail "字体资源不完整（ui-design §4）："$'\n'"$font_report"

# 7) 外联 HTTP（更新器、模型连通性测试）跟随系统代理：reqwest 0.13 起「读取系统代理」是可选 feature，
#    必须在应用壳自己的依赖图里启用；访问 127.0.0.1 的回环客户端必须显式 no_proxy()。
#    （v0.1.0～v0.2.0 的更新器无视系统代理直连 GitHub，慢速网络下升级失败的回归守卫）
if ! cargo tree -p chronote -e features -i reqwest --depth 1 2>/dev/null | grep -q 'reqwest feature "system-proxy"'; then
  fail "应用壳（chronote）的 reqwest 未启用 system-proxy：应用内更新与助手连通性测试会无视系统代理"
fi
loopback_report=$(node -e '
const fs = require("fs");
const bad = [];
for (const file of ["src-tauri/src/agent_process.rs", "crates/chronote-agent/src/remote_tools.rs", "crates/chronote-agent/src/bridge.rs"]) {
  const text = fs.readFileSync(file, "utf8");
  const builders = (text.match(/reqwest::blocking::Client::builder\(\)/g) || []).length;
  const noProxy = (text.match(/\.no_proxy\(\)/g) || []).length;
  if (builders === 0 || builders !== noProxy) bad.push(`${file}: 回环 reqwest 客户端 ${builders} 个，显式 no_proxy() ${noProxy} 个`);
}
if (bad.length > 0) { console.log(bad.join("\n")); process.exit(1); }
' 2>&1) || fail "回环客户端必须显式 no_proxy()（启用系统代理后不得把 127.0.0.1 的请求送进代理）："$'\n'"$loopback_report"

# 8) IPC 命令名对齐（技术方案 §25.5）：合约镜像靠人肉同步，命令名先由脚本对齐
ipc_report=$(node -e '
  const fs = require("fs");
  const path = require("path");
  const lib = fs.readFileSync("src-tauri/src/lib.rs", "utf8");
  const blocks = [...lib.matchAll(/generate_handler!\[([\s\S]*?)\]\)/g)].map(
    (m) => new Set(m[1].split(",").map((s) => s.trim()).filter(Boolean).map((s) => s.split("::").pop())),
  );
  if (blocks.length !== 2) {
    console.log("lib.rs 里应有调试 / 发布两个 generate_handler! 清单，实际 " + blocks.length + " 个");
    process.exit(1);
  }
  const [debugList, releaseList] = blocks;
  const invoked = new Map();
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (/\.(ts|tsx)$/.test(entry.name)) {
        for (const line of fs.readFileSync(full, "utf8").split(/\r?\n/)) {
          const m = line.match(/\binvoke[^(]*\(\s*"([a-z0-9_]+)"/);
          if (m) invoked.set(m[1], (invoked.get(m[1]) || []).concat(full));
        }
      }
    }
  };
  walk("ui/src");
  const bad = [];
  for (const [name, files] of invoked) {
    if (name.startsWith("debug_")) {
      if (!debugList.has(name)) bad.push(name + ": 调试命令没有注册在调试清单（" + files.join(", ") + "）");
    } else if (!releaseList.has(name)) {
      bad.push(name + ": 界面调用了，但没有注册在发布清单（" + files.join(", ") + "）");
    }
  }
  for (const name of releaseList) if (!invoked.has(name)) bad.push(name + ": 已注册，但界面没有任何调用");
  // debug_* 走查钩子只被真机走查脚本经 CDP 调用，不要求界面里有调用（上面已保证它们不在发布清单里被界面依赖）。
  if (bad.length) {
    console.log(bad.join("\n"));
    process.exit(1);
  }
' 2>&1) || fail "IPC 命令名没有对齐（界面调用的命令 ↔ lib.rs 的 generate_handler! 清单）："$'\n'"$ipc_report"

echo "结构守卫全部通过（unsafe / 依赖方向 / 前端零网络 / capabilities / 依赖版本 / 字体 / 系统代理 / IPC 命令名）"
