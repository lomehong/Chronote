# S10 在线升级 · 验收记录

- 日期：2026-12-20
- 范围：所有者要求「增加在线升级功能，实现自动检测升级和自动完成升级」（`docs/product-design-v0.1.md` 未修改；扩展说明见 `docs/technical-design-v0.1.md` §17、`docs/release-update.md`、`docs/ui-design-v0.3.md` S10 节）
- 结论：**自动检查 → 下载 → 签名校验 → 保存协调 → 安装器启动 → 自动重启流程落地并真机验证通过（22 / 22 断言）；签名发布构建成功；未验项已列明**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| 更新插件与配置 | `Cargo.toml`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` | `tauri-plugin-updater = "=2.10.1"`（`default-features = false, features = ["native-tls", "zip"]`，复用 reqwest 0.13 native-tls / schannel），`url = "2"`、`tokio = { version = "1", features = ["time"] }`；`bundle.createUpdaterArtifacts = true`；`plugins.updater`：内嵌公钥、官方端点 `https://github.com/lomehong/Chronote/releases/latest/download/latest.json`、`windows.installMode = "passive"`；未开启 `dangerousInsecureTransportProtocol`（release 拒绝非 HTTPS）；无新增 capabilities（前端不直接调用插件命令） |
| 更新流程（后端） | `src-tauri/src/updater.rs`、`src-tauri/src/state.rs`、`src-tauri/src/lib.rs`、`src-tauri/src/commands.rs` | `AppState` 新增 `update: Mutex<UpdateStatus>` 与 `update_running: AtomicBool`；状态机 `idle / checking / up_to_date / available / downloading / installing / error`，每次变化 `emit("update-status")`；命令 `updates_get_status` / `updates_set_auto` / `updates_check`；`updater::init` 读取 `meta.updates_auto`（默认开启）与 `meta.updates_last_check_at`，启动 4 秒后首次自动检查、之后每 6 小时一次（进入恢复向导时跳过）；流程：`check()` → 有更新则 `download()`（插件内校验 minisign 签名、120ms / 百分比节流进度事件）→ 安装前调用共享 `flush_main_window(app)`（从原 `flush_main` 命令提取）完成主窗口未保存编辑协调 → 用户取消 / 保存失败则中止安装（`update_cancelled`，状态 error，不退出不丢草稿）→ `install()` 启动 passive NSIS 安装器（`/P /R /UPDATE`）并由插件退出当前进程（非 Windows / 测试桩返回后 `app.restart()`）；自动检查失败只记录状态（`manual = false`），手动检查 / 安装失败才以 `IpcError` 返回；仅调试构建读取 `CHRONOTE_UPDATE_ENDPOINT / PUBKEY / INITIAL_DELAY_MS / INTERVAL_MS` 供自动化验证 |
| 设置窗口 · 更新 | `ui/src/settings/SettingsApp.tsx`、`ui/src/settings/updates.ts`、`ui/src/styles/updates.css`、`ui/src/styles/tokens.css`、`ui/src/styles/shell.css`、`ui/src/shared/icons.tsx` | 侧栏新增第六节「更新」（绿色图标块 `--tile-update-*` + 新字形 `g-update`）；「当前版本」卡（版本、来源、自动更新复选框 `.cb` 持久化）；「更新状态」卡（状态点 / spinner、状态文案、4px 进度条、更新说明、最近检查时间、错误详情、「检查更新」按钮进行中禁用）；订阅 `update-status` 事件；关于页版本一致 |
| 主窗口进度提示 | `ui/src/shared/UpdateToast.tsx`、`ui/src/app/App.tsx`、`ui/src/styles/updates.css` | 右下角 `.update-toast`（18px 边距、圆角 14、上浮淡入、reduced-motion 降级）：`available / downloading / installing` 显示 spinner + 版本 + 百分比 + 已下载 / 总大小 + 进度条；`error` 仅在手动触发时显示并可关闭；自动检查失败不弹主窗口（只显示在设置·更新）；启动读取状态并订阅事件 |
| 前端契约与单测 | `ui/src/shared/contract.ts`、`ui/src/shared/ipc.ts`、`ui/tests/unit/updates.test.mjs`、`ui/tests/unit/contract.test.mjs`、`ui/tests/unit/icons.test.mjs` | `UpdateStatus` 契约镜像（12 字段）、3 个 IPC 封装；`updates.test.mjs` 4 项；contract 新增 `UpdateStatus` 字段集合 1 项；图标测试加入 `g-update` |
| 签名密钥 | `%USERPROFILE%\.tauri\chronote.key` / `.key.pub`（**仓库外，不入库**） | 2026-12-20 用 `tauri signer generate --ci` 生成（无密码）；公钥写入 `src-tauri/tauri.conf.json`；**所有者需将私钥内容加入 GitHub Secret `TAURI_SIGNING_PRIVATE_KEY`**（`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 可空）后 Release workflow 才能签名发布；丢失 / 泄露处置见 `docs/release-update.md` |
| 发布流水线与脚本 | `.github/workflows/release.yml`、`scripts/verify-release-version.mjs`、`scripts/make-latest-json.mjs` | tag `v*` / workflow_dispatch：校验 tag 与 `Cargo.toml` / `tauri.conf.json` / `ui/package.json` 版本一致 → 前端 check / build、Rust fmt / clippy / test / 结构守卫 → `npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches`（`CARGO_BUILD_JOBS=2` + 签名 secrets）→ 用真实 `.sig` 生成 `latest.json`（`windows-x86_64`：signature + 指向该 tag release 资产的 url）→ `softprops/action-gh-release@v2` 发布正式 Release（安装包 + `.sig` + `latest.json`） |
| 文档 | `docs/release-update.md`（新）、`docs/technical-design-v0.1.md` §17（追加）、`docs/ui-design-v0.3.md` S10 节（追加）、`README.md`、`AGENTS.md`、`SECURITY.md` | 发布 / 密钥 / 排查步骤；技术方案、界面设计追加；README 功能、隐私说明（默认自动检查 GitHub Releases 公开端点，仅读公开清单 / 安装包、不上传本地数据；可在设置关闭）、测试数与文档索引；AGENTS 切片状态与网络边界更新 |

### 1.1 升级前置条件与所有者操作

1. 将 `%USERPROFILE%\.tauri\chronote.key` 的完整内容保存为 GitHub 仓库 Secret `TAURI_SIGNING_PRIVATE_KEY`（`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 留空 / 不创建）；备份私钥到安全位置。
2. 发布新版本：同步修改根 `Cargo.toml` `[workspace.package].version`、`src-tauri/tauri.conf.json` `version`、`ui/package.json` `version`（并运行 `cargo check -p chronote --jobs 2` 同步 `Cargo.lock`），提交并推送 `main`，再推送 tag（如 `v0.2.0`）。
3. Release workflow 发布正式 GitHub Release 后，已安装的客户端（默认开启自动更新）会在启动后 / 手动检查时自动完成升级。
4. 当前仓库版本仍为 `0.1.0`，尚未发布任何 GitHub Release；因此在真实发布前，应用自动检查会因 `latest.json` 404 记录错误（不弹主窗口，仅设置·更新可见），属预期。

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **122 通过 / 0 失败 / 1 忽略**：`chronote`（src-tauri）**8**（agent 2、mcp 2、tools 2、updater 2）；chronote-core 53；chronote-markdown 14；chronote-storage **47 + 1 忽略**（release 性能探针） |
| `bash scripts/structure-guards.sh` | 通过（unsafe / 纯 crate 不依赖 Tauri / `ui/src` 零网络 / capabilities / 依赖声明 / 字体） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **59 项**（S10 新增 5 项：updates 4 + contract 1；当前工作树含 S9 新增 8 项与并发品牌测试 2 项） |
| `npm --prefix ui run build` | 通过：`ui/dist`（JS 399.7 KB、CSS 129.1 KB） |
| 签名 NSIS 发布构建 | `CARGO_BUILD_JOBS=2 TAURI_SIGNING_PRIVATE_KEY=%USERPROFILE%\.tauri\chronote.key npx --prefix ui tauri build --bundles nsis --features custom-protocol --ci --ignore-version-mismatches` 成功：`Chronote_0.1.0_x64-setup.exe`（7.10 MiB）+ `Chronote_0.1.0_x64-setup.exe.sig`（436 字节，含 `version:0.1.0` 受信注释） |
| 发布脚本 | `verify-release-version.mjs v0.1.0` 通过、`v0.2.0` 按预期失败（三处版本不匹配）；`make-latest-json.mjs` 用真实 `.sig` 生成合法 `latest.json`（`platforms.windows-x86_64.url` 指向 `releases/download/v0.1.0/Chronote_0.1.0_x64-setup.exe`） |

### 2.1 Rust 单测补充（`updater::tests` 2 项）

- 默认 `UpdateStatus`：`current_version = env!("CARGO_PKG_VERSION")`、`state = "idle"`、`auto_update = true`、无错误。
- 延迟配置边界：默认 / 调试覆盖后的检查间隔 ≥ 1s、首次检查延迟 ≤ 60s。

### 2.2 前端单测补充（`updates.test.mjs` 4 项 + contract 1 项）

- `fmtBytes`：0 / 负数 / NaN → `0 B`；B / KB / MB 保留一位小数。
- `updateProgressPct`：优先 `progress`，夹在 0..100；无 `progress` 时退回 `downloaded_bytes / total_bytes`；`total_bytes = 0` 或空状态返回 `null`。
- `isUpdateBusy`：仅 `checking / downloading / installing` 为真。
- `updateStatusText`：各状态文案；下载中拼出版本、百分比与 `已下载 / 总大小`；错误优先显示 `last_error`。
- contract：`UpdateStatus` 12 个字段集合（含 `manual`）。

## 3. 真机更新流程走查（22 项断言通过）

环境：Windows 11 x64，debug 应用壳 `chronote.exe`；独立 `CHRONOTE_DATA_DIR` 临时数据目录（不触碰真实 `%LOCALAPPDATA%\com.chronote.app\` SQLite 数据）；本地 mock 更新源（Node HTTP）提供 `latest.json` 与安装包；安装包使用**临时编译的假安装器 exe**（运行后把收到的参数写入 marker 文件）并用**项目更新私钥**签名；调试环境变量 `CHRONOTE_UPDATE_ENDPOINT` 指向 mock 源、`CHRONOTE_UPDATE_INITIAL_DELAY_MS` 缩短首次自动检查延迟。结果：**22 PASS / 0 FAIL**。

### 3.1 自动检测 → 自动下载 → 校验 → 安装器启动（7 项）

- 全新数据目录启动应用（自动更新默认开启，未做任何点击）：约 0.9 秒后自动请求 mock `latest.json`（宣告 `0.2.0`），主窗口右下角出现更新提示条（`data-state` 为 available / downloading / installing），文案包含 `0.2.0`。
- 捕获下载中状态：文案含「正在下载更新 v0.2.0」与百分比，显示 `.update-bar` 进度条；截图见 §4（20% · 26.1 KB / 130.5 KB）。
- 下载完成且签名校验通过后，插件启动假安装器并退出应用：进程自动退出（脚本等待 `exitCode` 非空）；假安装器写入的参数包含 `/P`（passive）、`/R`（重启）、`/UPDATE`（更新模式）与 `/ARGS`。
- mock 源收到 1 次清单请求与 1 次安装包下载请求；主窗口 0 console.error、0 页面异常。

### 3.2 签名不匹配被拒绝（5 项）

- mock 源宣告 `0.2.0`，但 `signature` 使用另一份文件的有效签名（与下载的安装包不匹配）。
- 应用完成清单与安装包下载后校验失败：应用继续运行、不退出；安装器 marker 不存在（未执行安装）。
- 自动检查失败不弹主窗口错误提示（`UpdateToast` 不显示）；打开设置窗口 → 更新 → 状态为 `error`，错误详情显示「下载或校验更新失败 …」（含签名校验失败原始信息）。

### 3.3 手动检查已是最新 + 自动更新开关持久化（6 项）

- mock 源宣告与当前相同的 `0.1.0`：设置 → 更新 显示当前版本 `v0.1.0`，自动更新复选框默认勾选；点击「检查更新」→ 状态行「当前已是最新版本」、顶部提示「当前已是最新版本」、mock 源收到请求；截图见 §4。
- 取消勾选自动更新 → 提示「已关闭自动更新」，开关为未勾选；关闭设置、退出应用，用同一数据目录重启 → 设置 → 更新 中自动更新复选框仍为未勾选（`meta.updates_auto = "0"` 持久化）。

### 3.4 未保存修改保护（4 项）

- 在今日页新建任务「更新保护测试」，打开详情把标题改为「更新保护测试（未保存）」但不保存（存在未提交草稿）。
- 设置 → 更新 点击「检查更新」（mock 源提供已签名的 `0.2.0`）：下载完成后后端 `flush_main_window` 向主窗口发 `flush-request`，主窗口弹出「保存修改？」三选面板，面板显示未保存标题「更新保护测试（未保存）」。
- 点击「取消」：设置窗口提示「更新未安装」并显示原因；应用未退出、安装器 marker 不存在；主窗口详情草稿仍为「更新保护测试（未保存）」；设置·更新状态为 `error`。数据保护路径验证通过。

## 4. 证据

- [主窗口更新进度提示：正在下载更新 v0.2.0 · 20% · 26.1 KB / 130.5 KB（深色）](assets/S10-update-progress.png)
- [设置 · 更新：当前版本 / 自动更新开关 / 当前已是最新版本（深色）](assets/S10-settings-updates.png)
- 本地签名发布构建产物（仓库外）：`%USERPROFILE%\.cargo\shared-target\release\bundle\nsis\Chronote_0.1.0_x64-setup.exe`（本机 Cargo target 目录配置） 与 `.exe.sig`（未安装到本机，仅验证构建与签名）。

## 5. 偏差、边界与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 真实 GitHub Release 在线升级 | **未验** | 尚未发布任何 GitHub Release，也未把私钥加入 GitHub Secrets；自动化用本地 mock 更新源 + 项目私钥签名的假安装器验证完整「检测 → 下载 → 验签 → 保存协调 → 启动安装器 → 退出」链路。首次真实发版后需再做一次在线升级实测（安装旧版 → 发布新版 → 启动自动升级 / 重启后版本变化） |
| 真实 NSIS 安装覆盖并重启 | **未验**（安装器已构建，参数已验） | 本地构建出带签名的 NSIS 安装包（7.10 MiB）与 `.exe.sig`，但未在本机实际执行安装以免改动系统；更新流程用假安装器验证了 `/P /R /UPDATE` 参数与应用退出；真实安装器覆盖安装与 `/R` 自动重启留待首次发版 |
| GitHub Actions Release workflow | **未验**（本地等价步骤通过） | `.github/workflows/release.yml` 已落地，本地执行了版本校验脚本、签名 `tauri build` 与 `make-latest-json.mjs`；云端首次运行及 `softprops/action-gh-release@v2` 上传、GitHub `/releases/latest/download/latest.json` 解析未验；需先配置 secret |
| 自动更新默认开启与「默认离线」表述 | 行为变化，已更新文档 | S9 之前文档写「默认离线」；S10 起默认开启自动更新，启动后会访问 GitHub Releases 公开端点读取 `latest.json`（发现更新才下载安装包），不发送任何本地数据；可在 设置 → 更新 关闭。README / AGENTS / SECURITY / 技术方案 §17 已更新说明，S9 历史报告不改写 |
| 6 小时周期自动检查 | **未验**（首次启动检查已验） | 自动循环逻辑为首次延迟 4 秒后执行、随后 `sleep(6h)`；未做 6 小时等待测试（调试可用 `CHRONOTE_UPDATE_INTERVAL_MS` 覆盖，但自动化只验证了首次自动检查） |
| 自动检查失败的表现 | 已验（签名错误场景） | 自动检查 / 下载失败仅在状态与 设置 → 更新 中记录，不弹主窗口错误提示；无网络 / 404（尚未发版）同为该路径，未单独真机断言网络不可达 |
| 非 Windows / 其它安装包 | 未实现 / 未验 | 产品为 Windows 10 / 11 x64（NSIS）；未生成 MSI 或其它平台包，`latest.json` 只含 `windows-x86_64` |
| 现有品牌/并发改动 | 工作树同时有另一会话的品牌改造（`ui/public/brand/`、图标等）；S10 未回滚 | 最终门禁基于当前工作树；S10 截图包含已就位的品牌图标与侧栏 |
| 既有 S9 真机 E2E | 未在 S10 后复跑 | S9 的 70 项真机脚本在 S9 阶段通过；S10 后运行了全部 Rust（122 + 1 忽略）与前端 59 项单测、结构守卫、clippy、debug / release 构建与更新 e2e 22 项；S9 e2e 脚本未重跑 |

## 6. 验收结论

- 在线升级已实现：默认启动 4 秒后自动检查 GitHub Releases 最新版本（之后每 6 小时），发现更新自动下载、校验 minisign 签名、协调主窗口保存未保存编辑、启动 passive NSIS 安装器并自动重启；设置 → 更新 提供自动更新开关、手动检查与状态 / 进度 / 错误详情；主窗口右下角显示下载 / 安装进度。
- 安全与数据保护：固定 HTTPS 官方端点 + 内置公钥签名校验；前端保持零网络；安装前复用跨窗口保存握手，用户取消不安装、不退出、不丢草稿；自动检查失败不打扰主窗口。
- 验证：Rust **122 通过 + 1 忽略**、前端 **59 项**、clippy / fmt / 结构守卫 / 前端构建通过；签名 NSIS 发布构建与 `latest.json` 脚本通过；真机更新流程走查 **22 / 22 断言通过**。未验项（真实 GitHub Release 在线升级、真实 NSIS 覆盖安装重启、Release workflow 云端运行、6 小时周期、非 Windows）已在 §5 列明；启用发布前需所有者把本机私钥 `%USERPROFILE%\.tauri\chronote.key` 加入 GitHub Secret `TAURI_SIGNING_PRIVATE_KEY`。

## 7. 首次真实发布记录（2026-12-20 追加，不改写上文历史结论）

- 所有者已将更新私钥内容加入 GitHub Secret `TAURI_SIGNING_PRIVATE_KEY`，并明确要求「现在就提交全部并发布 v0.1.0」。
- 提交与推送：`main` 提交 `f0eb3c5`（S9、S10 与并发品牌更新一并提交，112 个文件），已推送至 `https://github.com/lomehong/Chronote.git`；附注 tag `v0.1.0` 指向 `f0eb3c5`。
- GitHub Actions：
  - `CI`（run `50609737853`，push `main`）：**success**。
  - `Release`（run `50609749093`，push `v0.1.0`）：**success**；前端检查 / 构建、Rust fmt / clippy / test、结构守卫、版本校验、签名 NSIS 构建（`Build bundled NSIS installer and updater signature`）、`Prepare latest.json`、`Publish GitHub Release` 全部步骤通过。唯一提示为 GitHub Actions 对 `actions/checkout@v4` / `actions/setup-node@v4` / `softprops/action-gh-release@v2` 的 Node.js 20 弃用告警（被 GitHub 强制以 Node 24 运行，不影响结果）。
- GitHub Release：`https://github.com/lomehong/Chronote/releases/tag/v0.1.0`（名称「时简 Chronote v0.1.0」，`publishedAt = 2026-12-20T10:04:38Z`，非 draft、非 prerelease），包含 3 个资产：
  - `Chronote_0.1.0_x64-setup.exe`（7,441,721 字节）
  - `Chronote_0.1.0_x64-setup.exe.sig`（436 字节）
  - `latest.json`（717 字节）
- 官方清单端点实测：`https://github.com/lomehong/Chronote/releases/latest/download/latest.json` 返回 `version = "0.1.0"`、`platforms.windows-x86_64.url` 指向 `https://github.com/lomehong/Chronote/releases/download/v0.1.0/Chronote_0.1.0_x64-setup.exe`；下载的 `.sig` 与 `latest.json` 的 `signature` 内容一致（去除首尾空白后字符串相等，base64 解码均为同一 minisign 签名；受信注释含 `file:Chronote_0.1.0_x64-setup.exe` 与 `version:0.1.0`）；安装包 URL `HEAD` 返回 200，`content-length = 7441721` 与 Release 资产大小一致。
- 状态更新：§5 中「Release workflow 云端运行」「GitHub `/releases/latest/download/latest.json` 解析」「真实发布资产可下载」「`.sig` 与清单签名一致」现已验证通过。
- 仍未验（需后续版本 / 真机安装）：
  - **真实自动升级全链路**：本版本即当前最新版，客户端对真实端点只会得到「已是最新」；从已安装的 `v0.1.0` 自动升级到更高版本（例如将三处版本号升到 `0.1.1` 并推送 `v0.1.1` tag 后，在已安装旧版的机器上验证自动检测 → 下载验签 → passive NSIS 覆盖安装 → 自动重启后版本变化）**未验**。
  - 真实 NSIS 安装器对已安装应用的 passive 覆盖安装与 `/R` 自动重启**未验**（本机未执行实际安装以免改动系统）。
  - 6 小时周期自动检查、非 Windows 平台**未验**。

## 8. 追加：应用内更新器不读取系统代理（v0.1.0～v0.2.0）与修复（2026-12-20）

本节追加于 §7 之后，不改写上文历史结论。

### 8.1 现象

所有者在已安装 `v0.1.0` 的机器上等待自动升级到 `v0.2.0`：清单检查成功（发现 v0.2.0、取到更新说明），下载阶段失败——「下载或校验更新失败：error sending request for url (https://github.com/lomehong/Chronote/releases/download/v0.2.0/Chronote_0.2.0_x64-setup.exe)」。该机开启了 Windows 系统代理（`127.0.0.1:7897`）。

### 8.2 根因

- `reqwest 0.13` 起「读取系统代理」是可选 feature `system-proxy`（经 `hyper-util/client-proxy-system` 读取 Windows 注册表 `Internet Settings`），根 `Cargo.toml` 未启用。`cargo tree -p chronote -e features -i reqwest` 显示发布构建里 `chronote.exe` 链接的 reqwest 只有 `blocking / json / native-tls / stream`。
- 因此应用壳的更新器与助手连通性测试只认环境变量代理，**不读取 Windows 系统代理**，直连 GitHub。`chronote-agent.exe` 因 rig-core 自带该 feature 不受影响。
- 发布包本身无误：v0.2.0 的 `latest.json`、`.sig`、安装包取回后校验一致（见 §8.5）。
- 该网络实测：直连 GitHub 资源 CDN（`release-assets.githubusercontent.com`）约 50 KB/s 且会停顿，14.9 MB 安装包在更新器原有的 300 秒总超时内下不完；经系统代理约 0.9～2.2 MB/s，数秒到十几秒下完。717 字节的 `latest.json` 直连能挤过去，于是表现为「检查成功、下载失败」。
- 次要问题：原错误文案只有 reqwest 顶层一句话，根因（超时 / 连接被重置）在 `source()` 链里未展示；下载没有重试。

### 8.3 修复（代码在工作树，本节记录时尚未提交、未发布）

| 落点 | 改动 |
| --- | --- |
| 根 `Cargo.toml` | reqwest features 增加 `system-proxy`（应用壳与助手进程共用同一声明） |
| `src-tauri/src/agent_process.rs`、`crates/chronote-agent/src/remote_tools.rs`、`crates/chronote-agent/src/bridge.rs` | 4 处访问 `127.0.0.1` 的回环客户端显式 `.no_proxy()`，避免启用系统代理后被代理接管 |
| `src-tauri/src/updater.rs` | 连接超时 20 秒、连续 60 秒无数据判卡死、总时长 30 分钟兜底（替代 300 秒硬上限）；下载遇网络层错误最多 3 次尝试（间隔 2 / 4 秒，状态显示「下载中断，正在重试（n/3）…」），签名类错误不重试；错误文案展开根因链（`顶层 ← 原因 ← 根因`），网络类错误附「请检查网络或系统代理后重试…」，签名类错误附「安装包未通过内置公钥的签名校验，已拒绝安装…」 |
| `scripts/structure-guards.sh` | 新增第 7 条守卫：`cargo tree` 断言应用壳依赖图里 reqwest 启用 `system-proxy`；回环文件里 `Client::builder()` 与 `.no_proxy()` 数量一致 |
| 单测 | `updater::tests` 新增 `error_chain_lists_each_cause_once`、`network_errors_are_retryable_and_carry_a_hint`、`signature_errors_are_not_retried_and_say_so` |

### 8.4 验证

| 项 | 结果 |
| --- | --- |
| 守卫反向验证 | 临时去掉 `"system-proxy"` → `FAIL: 应用壳（chronote）的 reqwest 未启用 system-proxy…`；恢复后通过 |
| 系统代理路径 A/B（同一探针、不带任何代理环境变量、访问无法解析的 `.invalid` 域名，各重复 2 次） | 修复前的测试二进制：`请求失败：error sending request for url (…)`（直连、DNS 失败，与截图报文一致）；修复后：`502`（请求已交给系统代理，由代理返回） |
| 应用内实测 · 系统代理 | 临时应用标识的调试构建（避免与已安装实例的单实例冲突）、临时数据目录、本地清单指向 GitHub 上的真实 v0.2.0 安装包：真实更新流程两次分别用 **15.2 秒 / 28.2 秒**（含启动与检查）下完全部 14,906,009 字节，止步于签名校验（探针公钥 + 故意破坏的签名双重保险，确保不进入安装），无重试 |
| 应用内实测 · 自动重试 | 本地服务器前两次响应在 256 KB 处断流：状态依次出现「下载中断，正在重试（1/3）…」「（2/3）…」，第 3 次下完 4,194,304 字节，止步于签名校验；服务器恰好收到 3 次请求 |
| 自动化门 | `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`cargo test --workspace --jobs 2` **133 通过 + 1 忽略**（`chronote` 11、`chronote-agent` 8、core 53、markdown 14、storage 47）、`bash scripts/structure-guards.sh`、`npm --prefix ui run check`（60 项）与 `npm --prefix ui run build` 全部通过 |

> 关于回归测试的说明：曾尝试用「环境变量代理 + 本地假代理」做自动化回归，但核对 `hyper-util` 源码后发现环境变量代理无论是否开启 feature 都会被读取，该测试无法区分缺陷是否修复，已删除、不入库；系统代理（注册表）路径无法在不修改用户系统设置的前提下自动化，故由结构守卫（feature 断言）与上表的 A/B、应用内实测覆盖。

### 8.5 发布资产复核（补 §7 遗留的下载类未验项）

- 经系统代理取回 v0.2.0 的 `Chronote_0.2.0_x64-setup.exe`（14,906,009 字节）与 `.sig`（436 字节），SHA-256 与 GitHub API 给出的资产摘要一致（`952fdd92…79c3` / `135b48a6…7e93`）。
- 用 `src-tauri/tauri.conf.json` 内置公钥做 minisign 验签：`verified = true`，密钥 ID 一致，受信注释含 `file:Chronote_0.2.0_x64-setup.exe`、`version:0.2.0`。
- `7z l` 确认发布安装包内同时含 `chronote.exe`（20,184,576 字节）与 `chronote-agent.exe`。

### 8.6 未验与后续

- 修复尚未提交、未发布；v0.1.0 / v0.2.0 已安装客户端的更新器不会读取系统代理，需手动下载安装一次修复版本（或改用代理工具的 TUN / 增强模式）后，后续更新才会跟随系统代理。
- 修复后的「真实下载 → 验签通过 → 安装 → 重启」在线升级全链路**未验**（本轮为不改动本机安装环境，止步于验签）；需在修复版本发布后由已安装旧版的机器实测。

## 9. 追加：v0.2.1 发布记录（2026-12-20）

本节追加于 §8 之后，不改写上文历史结论。

- **提交与 tag**：`main` 提交 `a636365`（`fix(updater): 跟随系统代理并提升下载健壮性（v0.2.1）`，18 个文件：§8.3 的修复、三处版本号与 lockfile 升到 `0.2.1`、文档与守卫）已推送；附注 tag `v0.2.1` 指向 `a636365`。
- **流水线**：
  - `main` CI run `50630481925`：**success**（Windows checks；含新增的第 7 条结构守卫与 133 项 Rust 测试）。
  - Release workflow run `50631256551`：**success**（全部步骤 success：前端检查 / 构建、版本校验、fmt / clippy / 全量测试、结构守卫、签名 NSIS 构建、`Prepare latest.json`、`Publish GitHub Release`）。
- **发布结果**：GitHub Release [v0.2.1](https://github.com/lomehong/Chronote/releases/tag/v0.2.1) 已发布，正式版（非 draft / prerelease），发布时间 `2026-12-20T14:01:09Z`。资产 3 个：
  - `Chronote_0.2.1_x64-setup.exe` — 14,915,306 字节（SHA-256 `03edf793369a1004b4e53f8f5f71c798eca2bedbe6c6ed9f8a92c21813b950df`）；
  - `Chronote_0.2.1_x64-setup.exe.sig` — 436 字节（SHA-256 `01f1da4cf9f4ed9f2e96c9f111636378b7992ef4a701c5e4cb1d910150afd920`）；
  - `latest.json` — 717 字节。
- **清单与签名核对**（经 GitHub API 资产端点取回内容）：
  - `latest.json`：`version = "0.2.1"`，`platforms.windows-x86_64.url` 指向 `https://github.com/lomehong/Chronote/releases/download/v0.2.1/Chronote_0.2.1_x64-setup.exe`，`signature` 与 `.sig` 内容逐字符一致；
  - 经系统代理取回安装包与 `.sig`（`curl -L -x http://127.0.0.1:7897`）：SHA-256 与 GitHub API 资产摘要一致；用 `tauri.conf.json` 内置公钥做 minisign 验签 `verified = true`，密钥 ID 一致，受信注释含 `file:Chronote_0.2.1_x64-setup.exe`、`version:0.2.1`；
  - `7z l` 确认安装包含 `chronote.exe`（20,227,584 字节）与 `chronote-agent.exe`。
- **升级路径提示**：`v0.1.0` / `v0.2.0` 的更新器不读取 Windows 系统代理（§8.2），已安装旧版的机器需手动安装一次 `v0.2.1` 安装包（或使用代理工具的 TUN 模式）才能升级；装上 `v0.2.1` 后，后续版本的更新请求会跟随系统代理，并在慢速网络下自动重试、展开根因。
- **仍未验**：`v0.2.1 → 后续版本` 的「真实下载 → 验签通过 → 安装 → 重启」全链路在线升级（本轮为不改动本机安装环境而止步于验签，应用内实测见 §8.4）；实际 NSIS 安装向导与 passive 覆盖安装重启仍记为「未验」。
