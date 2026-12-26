# 在线升级与发布流程

时简 Chronote 自 S10 起内置在线升级（基于官方 `tauri-plugin-updater`，Windows x64 NSIS；2026-12-24 起为 `2.14.1`，见技术方案 §24.1）：

- **自动检测**：应用启动后约 4 秒自动检查一次（之后每 6 小时一次），也可在 设置 → 关于 的版本号旁手动「检查更新」（2026-12-26 起「更新」分区并入「关于」，自动检查固定开启，见 ui-design S21）。
- **自动完成升级**：发现更高版本 → 下载并显示进度 → 校验 minisign 签名 → 请求主窗口完成未保存编辑 → 启动 NSIS 安装器（passive，仅进度条、无需点击）→ 安装完成后安装器自动重启新版本。
- **安全**：更新清单来自固定官方端点 `https://github.com/lomehong/Chronote/releases/latest/download/latest.json`（HTTPS），安装包必须通过内嵌公钥（`src-tauri/tauri.conf.json` → `plugins.updater.pubkey`）的签名校验；前端不直接联网。

> 应用只访问 GitHub Releases 公开端点（只读取公开清单与安装包，不上传任务、笔记或任何本地数据）。自动检查固定开启；此前可在 设置 → 更新 关闭自动检查的开关自 2026-12-26 起删除（更新并入关于页，ui-design S21）。

---

## 1. 签名密钥（重要，仅保存在本机与 GitHub Secrets）

更新签名密钥对已于 2026-12-20 生成在本机：

- 私钥：`%USERPROFILE%\.tauri\chronote.key`（**绝不提交到仓库、不要粘贴到聊天 / Issue**）
- 公钥：`%USERPROFILE%\.tauri\chronote.key.pub`（内容已写入 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`）
- 私钥当前**无密码**（生成时 `-p ""`）；对应 GitHub secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 可留空 / 不设置。

**启用 GitHub Release 发布前，所有者需要做一次**：

1. 打开 `%USERPROFILE%\.tauri\chronote.key`，复制完整文件内容；
2. 在 GitHub 仓库 `Settings → Secrets and variables → Actions` 新增 Repository secret：
   - `TAURI_SIGNING_PRIVATE_KEY` = 私钥文件完整内容；
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` = 留空（可不创建）。
3. 把私钥文件备份到安全位置（密码管理器 / 离线备份）。

注意：
- **丢失私钥** → 无法再为已安装的客户端签发可验证的新版本（只能让用户手动重装）。
- **泄露私钥** → 任何人都能伪造更新包；应立即用 `npx --prefix ui tauri signer generate` 生成新密钥对，把新公钥写入 `tauri.conf.json`，并用**旧私钥**先发布一个包含新公钥的过渡版本，之后的版本用新私钥签名。
- 如需为私钥加密码：用 `npx --prefix ui tauri signer generate -p "<密码>" ...` 重新生成；同时替换 `tauri.conf.json` 的 `pubkey` 与两个 GitHub secrets。旧客户端不会信任新公钥，因此改钥需要走上述过渡版本或让用户重装。

---

## 2. 发布新版本（GitHub Actions）

工作流：`.github/workflows/release.yml`（tag `v*` 或手动 `workflow_dispatch` + tag 输入）。

### 步骤

1. **同步升级三处版本号（必须一致，否则流程会在版本校验步骤失败）**：
   - 根 `Cargo.toml` → `[workspace.package].version`
   - `src-tauri/tauri.conf.json` → `version`
   - `ui/package.json` → `version`（以及 `ui/package-lock.json` 顶层版本，可用 `npm --prefix ui install --package-lock-only` 同步）
   - 运行一次 `cargo check -p chronote --jobs 2` 让 `Cargo.lock` 里的 `chronote` 版本同步。
   - 例如从 `0.1.0` 升到 `0.2.0`。
2. 提交版本变更并推送 `main`（确保 CI 通过）。
3. **过一遍发布检查单**：`docs/release-checklist.md` 里自动化驱动不了的项（真实鼠标右键托盘、关闭收进托盘、窗口边框、原生对话框、已安装版本的覆盖安装与自动重启）必须由所有者真人确认，任何一项没确认就不打 tag——v0.2.4 的托盘卡死就是这样发出去的（技术方案 §23.7、§24.6）。
4. 推送 tag：`git tag v0.2.0 && git push origin v0.2.0`（或在 Actions 页面手动触发 Release workflow 并输入 tag）。
5. 工作流会：
   - 运行前端 `npm ci / check / build`；
   - 运行 `cargo fmt --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`cargo test --workspace --jobs 2`、结构守卫；
   - 先 `cargo build --release -p chronote-agent --jobs 2`（构建 rig-harness 助手进程），用 `cargo metadata` 取 target 目录并把 `chronote-agent.exe` 拷到 `src-tauri/binaries/`；
   - 执行 `npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches --config src-tauri/tauri.bundle.conf.json`（带上签名 secrets；`CARGO_BUILD_JOBS=2`；`tauri.bundle.conf.json` 把 `chronote-agent.exe` 作为资源装到安装目录根）；
   - 产物：`target/release/bundle/nsis/Chronote_<version>_x64-setup.exe` 与同名 `.sig`；
   - 用 `scripts/make-latest-json.mjs` 生成 `latest.json`（`windows-x86_64`：`signature` + `url` 指向该 tag 的 release 资产）；
   - 用 `softprops/action-gh-release@v2` 创建/更新**正式发布**的 GitHub Release，上传安装包、`.sig` 与 `latest.json`。

> `--ignore-version-mismatches` 用于跳过 Tauri CLI 对 JS 包与 Rust crate 小版本差的拦截（Rust `tauri` / `tauri-plugin-dialog` 固定在当前验证过的版本；构建产物不受影响）。Rust 工具链为 `1.98.1`（见 `rust-toolchain.toml`）。

### 发布后

- 确保该 Release 不是 draft / prerelease（`/releases/latest/` 只解析最新正式版）。推送 tag 自动创建的 Release 默认即为正式版。
- 已安装且开启自动更新的客户端会在下次启动后（或最多 6 小时内 / 手动检查时）发现新版本并自动升级。
- 验证发布：打开 `https://github.com/lomehong/Chronote/releases/latest/download/latest.json` 应返回 JSON，且 `platforms.windows-x86_64.url` 指向的安装包可下载。
- 资产复核（2026-12-21 起）：`gh release download vX.Y.Z --dir <空目录>` 后运行 `node scripts/verify-release.mjs X.Y.Z <空目录>`——校验安装包 minisign 签名（Ed25519 over BLAKE2b-512，公钥取自 `tauri.conf.json`）与 trusted comment 全局签名、`latest.json` 的版本 / 签名 / 下载地址，以及安装包内是否含 `chronote.exe` 与 `chronote-agent.exe`（需要 7z，没有则跳过这一项）；任何一项失败退出码为 1。

---

## 3. 应用内行为

- **设置 → 关于 ·「检查更新」**（2026-12-26 起更新并入关于页并收敛为极简入口，ui-design S21；此前的独立「更新」分区、自动更新开关与状态卡删除）：
  - 版本号旁的行内「检查更新」链接：手动触发一次「检查 → 自动下载 → 校验 → 协调保存 → 安装 → 重启」；检查中显示「检查中…」并禁用；
  - 检查结果以品牌卡下一行小字反馈：已是最新「当前已是最新版本」；发现新版本 / 下载进度沿用后端文案；失败红色一行（原因自带重试与手动下载提示）+ 行内「打开发布页面」按钮（手动下载安装包 / 回滚旧版本，见 §6）；安装失败的错误码仍是 `update_install_failed`，应用继续以当前版本运行；
  - `meta.updates_last_check_at` 记录最近一次检查时间（不进入备份）；自动检查固定开启（`meta.updates_auto` 缺省开的口径保留，不再有界面开关）。
- **主窗口右下角进度提示**：发现更新 / 下载中（百分比 + 已下载 / 总大小 + 进度条）/ 安装中 / 手动触发的错误；自动检查失败不会弹主窗口错误提示（错误只显示在 设置 → 关于 的状态行）。
- **安装前保存协调**：安装前通过既有 `flush_main_window` 向主窗口发 `flush-request`：
  - 主窗口没有未保存编辑 → 直接继续安装并退出重启；
  - 任务详情或笔记有未保存编辑 → 弹出保存 / 取消三选（与备份 / 恢复相同）；保存成功则继续安装；若用户取消或保存失败 → **中止本次安装**，状态变为 error（「更新未安装：主窗口还有未保存的修改未被处理」），不丢草稿、不启动安装器。
- **安装**：Windows NSIS 安装器以 `passive` 模式运行（`/P /R /UPDATE /ARGS …`，仅显示进度条、完成后自动重启）；`tauri-plugin-updater` 在启动安装器后退出当前进程。退出前的收尾（移除托盘图标、关闭助手浏览器、停掉助手进程——后者是安装器要覆盖的文件）挂在更新器的 `on_before_exit` 钩子上（技术方案 §24.1）。
- **安装器没能启动**（插件 2.11.0 起）：`install()` 返回错误而不是静默退出——应用继续运行，托盘图标被恢复，设置里显示原因。**v0.2.5 及之前用的是 2.10.1**：安装器没起来时应用直接关闭，没有更新也没有任何提示；再启动应用即可继续使用。
- **恢复向导期间不自动升级**：数据无法打开进入恢复向导时跳过自动检查，避免在恢复数据前重启。
- **网络**：
  - 更新请求跟随系统代理（Windows 系统代理设置及其绕过列表，或 `HTTP_PROXY` 等环境变量）。**v0.2.0 及之前的版本不读取 Windows 系统代理**，只认环境变量，会直连 GitHub（见 §5）。
  - 超时：连接 20 秒、连续 60 秒收不到数据判定卡死；总时长仅以 30 分钟兜底——慢速但持续推进的下载不会被掐断（旧版为 300 秒总时长硬上限）。
  - 下载遇到网络层错误（连接失败 / 超时 / 被重置 / 非 2xx）自动重试，最多 3 次，状态显示「下载中断，正在重试（n/3）…」；签名校验失败不重试。
  - 错误详情展开根因（如 `… ← operation timed out`）；网络类错误附排查提示，签名校验失败会明确说明安装包已被拒绝安装。
- **调试专用环境变量（仅 `debug_assertions` 构建生效，发布构建不读取）**：
  - `CHRONOTE_UPDATE_ENDPOINT`：覆盖检查端点（调试构建允许本地 `http://127.0.0.1` mock）；
  - `CHRONOTE_UPDATE_PUBKEY`：覆盖校验公钥；
  - `CHRONOTE_UPDATE_INITIAL_DELAY_MS`：首次自动检查延迟（上限 60s）；
  - `CHRONOTE_UPDATE_INTERVAL_MS`：自动检查间隔（≥1s，≤6h）。

---

## 4. 手工构建与签名（可选）

```powershell
# 1) 构建前端
npm --prefix ui ci
npm --prefix ui run build
# 2) 构建助手进程（rig-harness）并放到打包资源目录（CARGO_BUILD_JOBS=2 控制并发）
$env:CARGO_BUILD_JOBS = "2"
cargo build --release -p chronote-agent --jobs 2
$targetDir = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
New-Item -ItemType Directory -Force -Path src-tauri\binaries | Out-Null
Copy-Item -LiteralPath (Join-Path $targetDir "release\chronote-agent.exe") -Destination src-tauri\binaries\chronote-agent.exe -Force
# 3) 带 updater 签名构建 NSIS（需要本机私钥）
$env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\chronote.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches --config src-tauri/tauri.bundle.conf.json
# 4) 生成 latest.json（按实际 tag / 资产名替换）
node scripts/make-latest-json.mjs --version 0.1.0 --tag v0.1.0 `
  --sig "C:\Users\<你>\.cargo\shared-target\release\bundle\nsis\Chronote_0.1.0_x64-setup.exe.sig" `
  --asset Chronote_0.1.0_x64-setup.exe --notes "时简 Chronote v0.1.0" --out latest.json
```

- 不带 `TAURI_SIGNING_PRIVATE_KEY` 的 `cargo build -p chronote-agent -p chronote --features chronote/custom-protocol --jobs 2` 仍可用于本地调试（不生成安装包 / 更新签名；两个 exe 同目录即可运行）；`tauri build` 开启 `createUpdaterArtifacts` 后必须提供签名私钥，且安装包打包需要 `src-tauri/binaries/chronote-agent.exe`（`src-tauri/build.rs` 会尝试从 target 自动补一份，缺失时仅 warning；正式发布前由上面步骤保证）。
- `scripts/verify-release-version.mjs <tag>` 校验 tag 与三处版本号一致；`scripts/make-latest-json.mjs` 只依赖 Node 标准库。
- 生成 `latest.json` 需把其中的 `url` 对应的安装包与 `latest.json` 一起上传到同一 tag 的 GitHub Release（工作流已自动完成）。

---

## 5. 排查

| 现象 | 可能原因 / 处理 |
| --- | --- |
| 启动后无更新提示，设置里显示「检查更新失败」 | 尚未发布任何 GitHub Release（`latest.json` 404）、无网络或代理问题；自动检查失败不弹主窗口提示，只看设置 → 更新 |
| 检查成功但没装 | 远端 `version` 不高于当前版本（semver 比较）；确认三处版本号与 tag 一致 |
| 「下载或校验更新失败」且提到签名（`signature` / key / 签名校验） | 安装包与 `latest.json` 的 `signature` 不匹配，或与内置公钥不匹配（私钥不一致 / 发布资产被替换 / 上传了旧 `.sig`）；检查 GitHub secret 与 `tauri.conf.json` 公钥 |
| 开着系统代理，仍然「下载或校验更新失败：error sending request for url (…)」 | **v0.1.0 / v0.2.0 的应用内更新器不读取 Windows 系统代理**（`reqwest 0.13` 的 `system-proxy` feature 未启用），会直连 GitHub；直连慢或被重置时安装包下不完。处理：手动下载安装一次修复版本（见下两行），之后的更新会跟随系统代理 |
| 旧版（v0.1.0 / v0.2.0）想直接在线升级 | 开启代理工具的 TUN / 增强模式（接管全部流量，等价于透明代理）后再点「检查更新」；或从 [Releases](https://github.com/lomehong/Chronote/releases) 手动下载安装包覆盖安装（数据目录不受影响） |
| 状态显示「下载中断，正在重试（n/3）…」 | 网络层错误后的自动重试，属正常现象；连续 3 次失败才报错，错误详情末尾会给出根因与排查提示 |
| Release workflow 在版本校验失败 | tag 与 `Cargo.toml` / `tauri.conf.json` / `ui/package.json` 版本不一致 |
| Release workflow 报缺少签名 | 未设置 GitHub secret `TAURI_SIGNING_PRIVATE_KEY` |
| 安装前被中止并提示未保存修改 | 主窗口有未保存的任务详情或笔记草稿，保存或放弃后重新检查更新即可 |
| 想测试自动更新但不想发版 | 使用 debug 构建 + `CHRONOTE_UPDATE_ENDPOINT` 指向本地 mock `latest.json`（可参考 S10 验收记录中的假安装器与签名流程） |
| 内置助手发送消息时报「找不到助手进程 chronote-agent.exe」 | 本地调试请先构建 `cargo build -p chronote-agent --jobs 2` 使两个 exe 同目录（`src-tauri/build.rs` 也会从 target 尝试补到 `src-tauri/binaries/`）；安装版请确认 `chronote-agent.exe` 与 `chronote.exe` 同在安装目录根（`tauri.bundle.conf.json` 负责打包） |
| 「安装更新失败：…」而应用没有重启 | 安装器没有启动（例如系统权限确认被取消）。更新没有安装，应用继续以当前版本运行；重新「检查更新」，或在弹出的权限提示里选择允许；仍不行就到发布页面手动下载（见 §6）。v0.2.5 及之前没有这条提示，表现为应用直接关闭 |
| 安装包被 Windows Defender / SmartScreen 拦截或报毒 | 安装包没有代码签名（minisign 签名只用于应用内校验），无签名的 NSIS 包会被启发式误报（[tauri#2486](https://github.com/tauri-apps/tauri/issues/2486)）。先确认安装包来自官方 Release 且 `node scripts/verify-release.mjs` 校验通过，再选择保留 / 放行；确认是误报可提交 Microsoft 安全情报页面 |

---

## 6. 回滚与降级

- **在线升级失败不会损坏现有安装**：下载或签名校验失败不安装；安装器没能启动时应用保持运行（见 §3）。继续用当前版本，稍后重新「检查更新」即可。
- **手动安装 / 回滚**：到 [Releases](https://github.com/lomehong/Chronote/releases) 找到目标版本，下载 `Chronote_<版本>_x64-setup.exe` 直接运行（覆盖安装；数据目录 `%LOCALAPPDATA%\com.chronote.app\` 不动）。回滚前先在 设置 → 数据管理 做一次完整备份。
- **跨数据库结构变更的回滚要小心**：新版本一旦启动过，数据文件可能已被迁移到新的结构版本；旧版本打不开更新的结构，会把数据文件改名保留、新建空库并进入恢复向导（不丢文件，但应用里看不到原来的数据）；旧版本同样读不了新版本导出的备份。这种情况要先恢复**升级前**用旧版本做的备份。目前唯一的结构变更是 v0.2.2 的 v1 → v2（笔记历史版本）：从更新的版本回滚到 v0.2.1 或更早就属于这一类。
- **发布说明固定写两行**：「数据库结构变更：是 / 否」「回滚方式：直接覆盖安装 / 需要先恢复升级前的备份」。
