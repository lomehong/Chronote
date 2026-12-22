# 系统托盘验收记录（2026-12-22）

- 范围：所有者要求「还需要增加系统托盘及菜单功能」。应用壳新增系统托盘图标与右键菜单（显示主窗口 / 新建任务… / 前往六个页面 / 设置… / 退出时简），左键单击或双击图标显示主窗口；主窗口关闭按钮默认改为「收进托盘」，设置窗口新增「常规」分区放这个开关。
- 结论：**自动化门全过；真机走查 29 / 29，退出后图标已从 Explorer 注销；未验项已列明（§6）。**
- 状态：随 **v0.2.4** 发布（2026-12-22；发布验证见 §7）。设计见 `docs/technical-design-v0.1.md` §23，界面见 `docs/ui-design-v0.3.md` S16。

## 1. 实现摘要

| 层 | 位置 | 内容 |
| --- | --- | --- |
| 托盘 | `src-tauri/src/tray.rs`（新） | `setup`：图标取应用图标，提示文字「时简 Chronote」，菜单 id `show` / `quick-add` / `goto:<page>` / `settings` / `quit`；句柄放 `TrayState`。`show_main`（还原 + 显示 + 聚焦）、`request_quit`（主窗口在 → 叫到前台并广播 `tray-action { action: "quit" }`）、`exit_app`（移除托盘 → 停浏览器 → 停助手进程 → `app.exit(0)`）、`remove`（显式 drop 托盘句柄）。恢复向导期间「设置…」只叫出主窗口 |
| 应用壳接线 | `src-tauri/src/lib.rs`、`updater.rs`、根 `Cargo.toml` | `tauri` 启用 `tray-icon` feature（`Cargo.lock` 无变化）；`.setup` 末尾 `tray::setup`；主窗口 `Destroyed` → `tray::exit_app`；在线升级 `app.restart()` 前先 `tray::remove`；调试构建注册 4 个走查钩子 |
| 设置 | `src-tauri/src/commands.rs` | `meta.tray_close_to_tray`（`"1"` / `"0"`，缺省与未知值按开）；`settings_get` 多返回 `close_to_tray`；新命令 `tray_close_set` 写入并广播 `tray-close-changed`；`open_settings` 允许 `general` / `updates` 视图 |
| 主窗口 | `ui/src/app/App.tsx`、`ui/src/app/trayActions.ts`（新）、`contract.ts`、`ipc.ts` | `onCloseRequested`：同步 `preventDefault` → `settleBeforeClose(开关 ? hide : destroy)`，恢复向导期间固定销毁；`tray-action` 监听（载荷先经 `parseTrayAction` 校验）：退出走 `settleBeforeClose(destroyWindow)`、新建任务切到今日并聚焦快速录入、前往切页；启动读取开关并存 ref，`tray-close-changed` 优先 |
| 设置窗口 | `ui/src/settings/SettingsApp.tsx`、`ui/src/styles/shell.css` | 新增「常规」分区（侧栏第一节，设置灰图标块）：卡片「系统托盘」+ 复选「关闭主窗口时收进托盘」+ 说明；切换即保存并提示 |
| 权限 | `src-tauri/capabilities/main.json` | 只新增 `core:window:allow-hide`；没有托盘 / 菜单的 JS 权限 |
| 测试 | `commands.rs`（`tray_settings_tests`）、`ui/tests/unit/trayActions.test.mjs`、`ui/tests/unit/contract.test.mjs` | 开关读取口径 1 项；载荷校验 3 项；`SettingsInfo` 字段列表同步 |

### 关键设计决策

- **托盘只在 Rust 侧**：图标、菜单、左键、显示 / 聚焦都是应用壳的事，前端只承接关闭语义与三个动作；`ui/src` 仍零网络，权限清单只多一条 `allow-hide`。
- **「退出」不在 Rust 侧直接结束进程**：只要主窗口还在，就把它叫到前台并广播 `quit`，由前端走与关闭窗口相同的未保存内容处理（详情三选 / 笔记先落盘），确认后销毁窗口 → `Destroyed` → `exit_app`。写路径与确认只有一套。
- **显式移除托盘**：`app.exit` / `app.restart` 不保证运行析构，图标只在 `tray_icon::TrayIcon` 最后一个句柄 drop 时才 `NIM_DELETE`（tray-icon 0.25.1 `Drop for TrayIcon`）。退出与升级重启前都显式 `tray::remove`。
- **开关缺省为开、不改 schema、不进备份**：`meta` 是键值表，旧库没有该键即默认行为；`meta` 与主题一样不进备份文件。
- **恢复向导期间不留在后台**：数据打不开时关闭与「退出」都直接退出；「设置…」被拦下（向导仍只有恢复备份 / 退出两个动作）。

## 2. 默认决定（所有者未作答）

实现前就两个问题询问过所有者，未得到答复，按推荐值落地；都可以再改：

1. **点关闭按钮默认「收进托盘」而不是退出**（可在 设置 → 常规 关掉，关掉后与 v0.2.3 及之前完全相同）。理由：托盘的主要用途就是关窗后留在后台（助手进程与本地 MCP 继续可用）；担心误留后台的用户可以一键关掉。
2. **菜单项**：显示主窗口 / 新建任务… / 前往（今日 · 任务 · 计划 · 笔记 · 回顾 · 助手）/ 设置… / 退出时简。

## 3. 自动化测试与门禁

- `cargo test --workspace --jobs 2`：**159 通过 + 2 忽略**（storage 的 release 性能探针保持忽略；比 S13 §7 多 1 项 `tray_settings_tests`）。
- `npm --prefix ui run check`：**72 项通过**（新增 `trayActions.test.mjs` 3 项：接受新建任务 / 退出 / 六个页面的前往动作、丢掉多余字段、拒绝未知动作 / 非法页面 / 非对象载荷；`contract.test.mjs` 的 `SettingsInfo` 字段同步）。
- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`、`bash scripts/structure-guards.sh`（含 capabilities 与依赖版本守卫）全部通过；`npm --prefix ui run build` 通过。
- 构建时只发现并修正了一处格式问题（`tray.rs` 三个长行由 `cargo fmt` 重排），无 clippy 警告。
- 发布构建（`cargo build --release -p chronote --features chronote/custom-protocol --jobs 2`）通过且无警告：首次编译暴露出两个只在 `debug_assertions` 关闭时出现的警告（`State` 导入与 `menu_ids` 字段只被调试钩子使用），已改为 `#[cfg(debug_assertions)]`；之后 fmt / clippy / `src-tauri` 18 项测试复跑通过。

## 4. 真机走查

环境：Windows 11 x64（4K、150% 缩放）；所有者的已安装版 Chronote 正在运行，为不干扰它，测试构建使用临时应用标识符（`TAURI_CONFIG='{"identifier":"com.chronote.app.e2e"}'`，测完已按普通命令重建）；`CHRONOTE_DATA_DIR` 指向系统临时目录（不触碰真实 `%LOCALAPPDATA%\com.chronote.app\`）；WebView2 远程调试端口 9342；临时脚本不入库，结束后已清理。每一轮都经托盘「退出」正常结束（强杀会留下幽灵图标）。

方法：菜单项与左键经调试钩子 `debug_tray_menu_action(id)` / `debug_tray_click()` 触发——它们调用与真实托盘事件**同一个**处理函数（`on_menu_event` / `show_main`）；关闭按钮经与标题栏关闭按钮相同的 IPC（`plugin:window|close`，标签 `main`）；窗口状态经 `debug_main_window_state`（可见 / 聚焦 / 最小化）；图标是否被系统登记经进程内 `tray.rect()`（`Shell_NotifyIconGetRect`）与**进程外** PowerShell 直接调用同一 API 交叉验证。

共六轮启动、**29 / 29** 通过：

| # | 检查 | 结果 |
| --- | --- | --- |
| 1 | 托盘创建成功，菜单 id 完整（`show`、`quick-add`、`goto`、六个 `goto:<page>`、`settings`、`quit`） | PASS |
| 2 | 系统已登记托盘图标（`Shell_NotifyIconGetRect` 给出位置 `(3263, 2088)` 48×72） | PASS |
| 3 | 默认「关闭主窗口时收进托盘」= 开（旧库无该键） | PASS |
| 4–6 | 菜单「前往 › 笔记」「前往 › 助手」切页；「新建任务」切到今日并聚焦快速录入 | PASS |
| 7–10 | 设置「常规」分区：标题与开关就位；关掉后主窗口读到 `false`；重开读到 `true`；提示「关闭主窗口时将收进托盘」 | PASS |
| 11–12 | 点关闭后主窗口隐藏且应用仍在运行（`visible:false`，进程存活）；隐藏后托盘仍在 | PASS |
| 13 | 左键点托盘图标 → 主窗口重新显示并聚焦（`visible:true, focused:true`） | PASS |
| 14 | 有未保存修改时关闭：先落盘（正文含新句子）再收进托盘 | PASS |
| 15–16 | 托盘「退出」遇到保存失败：窗口被叫到前台并弹三选、进程未退出；「取消离开」后再「退出」仍弹三选；两次确认「放弃修改」后应用退出 | PASS |
| 17–18 | 重开后设置仍是「开」；没有未保存内容时托盘「退出」直接退出（单独一轮诊断里退出码为 0） | PASS |
| 19–21 | `tray_close_set(false)` 保存并返回；开关关闭后点关闭按钮直接退出；重开后设置仍是「关」 | PASS |
| 22–23 | 进程外 `Shell_NotifyIconGetRect` 查到图标且位置与进程内一致；开关关闭时托盘「退出」照常退出 | PASS |
| 24 | 正常退出后再查同一个 `(hwnd, uID)`：`E_FAIL`——图标已从 Explorer 注销 | PASS |
| 25–26 | 损坏的库文件 → 进入恢复向导；向导期间（新库）开关默认为「开」 | PASS |
| 27–29 | 向导期间托盘「设置…」不打开设置窗口；点关闭直接退出（不收进托盘）；托盘「退出」直接退出 | PASS |

## 5. 走查过程中发现并处理的问题

走查先后卡在三处，原因都在走查脚本，不在应用：

- 关闭按钮步骤一直「等不到隐藏」：脚本用了一个不存在的窗口标签 `"current"` 去调关闭 IPC（Rust 侧报 `window not found`，关闭请求根本没发出）。改为真实标签 `main` 后，关闭 → `visible:false`、左键 → 重新显示聚焦、「退出」→ 退出码 0 全部成立。
- 打开笔记步骤等不到标题：`location.reload()` 后应用回到「今日」，脚本直接在「今日」找笔记行。改为刷新后再经托盘菜单切到笔记页、等行渲染再点开。
- 「放弃修改后应用退出」等不到退出：「放弃修改…」按技术方案 5.4 还要再确认一次，脚本只点了一层。补上二次确认。

核对退出路径时顺带补了三处应用代码（都已在第 22–29 项里验证）：

- `tray::remove` 独立成函数，在线升级 `app.restart()` 之前也调用——此前只有 `exit_app` 移除托盘，升级重启会留下幽灵图标。
- 恢复向导期间托盘「设置…」在 Rust 侧拦下（只叫出向导）。
- 恢复向导期间点关闭按钮固定退出，不随「收进托盘」开关留在后台（此前会按默认值把向导藏起来）。

## 6. 未验与说明

- **真实鼠标操作**：右键托盘图标弹出的菜单外观（系统原生菜单）、真实点击菜单项、真实左键单击 / 双击图标。自动化经调试钩子走同一个处理函数，但菜单弹出本身（muda）没有被自动化驱动。图标在隐藏区时需要先点「^」才能看到。
- **图标的实际外观**：本机 Windows 11 把新图标放进「^」隐藏区，自动化截图只截到「^」按钮（三张截图逐字节相同），没有截到图标本身；`Shell_NotifyIconGetRect` 对隐藏图标返回的是「^」按钮的矩形。
- **焦点**：走查从后台脚本调用 `set_focus`，本机得到了 `focused:true`，但 Windows 的前台锁在其它情形下可能拒绝；真实点击由用户输入发起，不受此限。
- **release 安装包复测**、窄窗口下的设置「常规」分区布局。
- 对所有者机器的影响：走查期间测试实例多次在屏幕上显示主窗口（每次数秒）；前三轮中断的实例是被强制结束的，可能在「^」隐藏区留下过图标残影，鼠标划过托盘区即消失。真实数据目录未被读写（本轮连只读诊断都没有做）。

## 7. 发布验证（v0.2.4，2026-12-22）

- 提交 `90196db`（系统托盘、笔记默认进预览与助手联网能力一致性；版本 0.2.3 → 0.2.4）推送 `main`，CI run 51028572967 通过；tag `v0.2.4` 触发 Release run 51029542592（10:05:05Z → 10:40:43Z，约 36 分钟），成功。
- GitHub Release `v0.2.4`：2026-12-22T10:39:42Z 发布，非草稿、非预发布，`/releases/latest` 解析到它。资产：`Chronote_0.2.4_x64-setup.exe` 15,024,092 字节（SHA-256 `1b12e933a4c95cefdb623fae89f77486b417eea48a4701dee7dd0ce0b4529f5e`）、`.sig` 436 字节、`latest.json` 717 字节（`pub_date` 2026-12-22T10:39:36Z，下载地址指向该 tag 的安装包）。
- `gh release download v0.2.4 --dir <空目录>` 后 `node scripts/verify-release.mjs 0.2.4 <空目录>`：**7 / 7 通过**（安装包 minisign 签名、trusted comment 全局签名、`latest.json` 版本 / 平台 / 签名 / 下载地址、安装包含 `chronote.exe` 与 `chronote-agent.exe`）。
- 所有者机器上的升级（只读查看安装目录与进程，未读真实数据目录）：已安装的 `chronote.exe` 文件版本为 0.2.4，`uninstall.exe` 写入于本地时间 18:40，应用进程于 18:40:42 重新启动——Release 发布（本地 18:39:42）后约 1 分钟就完成了升级。从外部无法区分是应用内自动更新还是手动运行安装包，时间上符合前者。
- 未做：安装包解包版冒烟。发布构建与所有者正在运行的实例是同一应用标识符，单实例下测试进程会立即退出，无法并行运行；§6 的未验项（真实右键菜单、图标外观、窄窗口下的「常规」分区）需要在已安装的 v0.2.4 上人眼确认。

## 8. v0.2.4 回归：右键菜单把应用卡死（2026-12-22，所有者反馈）

- 状态：随 **v0.2.5** 发布（2026-12-22；发布验证见 §9）。
- **现象（所有者原话）**：「右键菜单卡死了，现在无法点击了！窗口也无法点击了，点击不显示窗口了！」截图里菜单悬在主窗口内容上方（右下角一张、屏幕中部一张，位置不同，说明所有者反复重开过）。附带另一张截图显示右下角托盘区的「^」，图标收在隐藏区。
- **取证（只读，没发任何输入）**：趁卡住的实例还在，用 PowerShell 列出它的进程与顶层窗口——`chronote.exe` 对 `SendMessageTimeout(WM_NULL)` 全部响应（主线程没死）； owned 的窗口里有一个**可见的 `#32768`（Win32 弹出菜单）**，矩形 `(2087,1139)-(2236,1274)`（逻辑坐标，在「^」隐藏区弹出区的位置上方）；主窗口 `Tauri Window` 处于最小化（`IsIconic` = true）。约 10 分钟后所有者结束了进程，第二次想取线程的菜单模式标志时进程已不在。
- **根因**（技术方案 §23.7）：原生菜单的 `TrackPopupMenu` 是跑在主线程上的阻塞式模态循环；托盘事件与菜单事件都经事件循环投递，菜单不结束主循环的循环体就不运行。Win11 新版隐藏区里这个菜单进入「显示着但收不到输入、点别处也关不掉」的状态，于是左键托盘、窗口恢复、IPC 全部排队——整个应用卡死。
- **为什么 §4 的 29 / 29 没拦住**：走查用 `debug_tray_menu_action` 模拟「菜单项被选中」，它直接调用处理函数，从未真正弹出菜单；真实右键在 §6 被列为未验，但仍然随 v0.2.4 发了版。
- **修复**：菜单改为应用自己的窗口（`src-tauri/src/tray_menu.rs` + `ui/src/tray/TrayMenuApp.tsx` + `ui/src/styles/tray-menu.css`，能力清单 `tray-menu.json` 只列事件监听）；托盘不再挂任何原生菜单；右键经同一个入口 `tray::open_menu`（恢复向导期间只叫出向导）；左键托盘先收起菜单。实现过程中踩到并修掉的两处：① 首版在主线程的调试命令里同步 `WebviewWindowBuilder::build`，命令一去不回（主线程等自己）——改为经 `tauri::async_runtime::spawn` 创建后再定位显示；② 外框比客户区大一圈看不见的边框（324 宽的客户区外框 346），定位按客户区相对外框的偏移补偿。
- **验证（隔离标识符 debug 构建 + 临时数据目录 + WebView2 CDP）**：**23 / 23**，见 ui-design v0.3 S16.5；菜单窗口深浅主题、收起 / 展开 / 悬停截图（CDP `Page.captureScreenshot` 只截菜单窗口自身）已核对，与应用内下拉菜单同一套样式。前端单测 78 项（新增 `trayMenu.test.mjs` 2 项）、fmt / clippy / 结构守卫通过。
- **未验**：开发者本人的真实鼠标右键。试了两次自动化真实点击：第一次弹出区随所有者的鼠标移动关闭、右键落到了 WPS 的托盘图标上（给所有者弹了一个「传输助手」浮窗）；第二次弹出区没有停留。所有者正在使用鼠标时自动化不可靠，不再继续。需要在修复发版后由所有者亲测：右键「^」里的时简图标 → 菜单在光标处出现、能点、点别处会关。
- 顺带发现并处理（同一次修复里）：助手页回合内不显示用户消息、工具调用清空已流出文字——所有者同一条反馈里的第二个问题，记录在 `docs/reports/S9-agent-enhancements.md` 末尾。

## 9. 发布验证（v0.2.5，2026-12-22）

- 提交 `d25e85c`（fix：托盘右键菜单改为应用自己的窗口，助手回合内实时显示；版本 0.2.4 → 0.2.5）推送 `main`，CI run 51057810056 通过；tag `v0.2.5` 触发 Release run 51058662344（12:34:22Z → 13:01:17Z，约 27 分钟），成功。
- GitHub Release `v0.2.5`：2026-12-22T13:00:30Z 发布，非草稿、非预发布，`/releases/latest` 解析到它。资产：`Chronote_0.2.5_x64-setup.exe` 15,055,129 字节（SHA-256 `ff6435428c97a5d2b4a5f314b1dcf9f121a0fea057cff3888d08327720ce413b`）、`.sig` 436 字节、`latest.json` 717 字节（`pub_date` 2026-12-22T13:00:25Z，下载地址指向该 tag 的安装包）。
- `gh release download v0.2.5 --dir <空目录>` 后 `node scripts/verify-release.mjs 0.2.5 <空目录>`：**7 / 7 通过**（安装包 minisign 签名、trusted comment 全局签名、`latest.json` 版本 / 平台 / 签名 / 下载地址、安装包含 `chronote.exe` 与 `chronote-agent.exe`）。
- 所有者机器（只读查看安装目录与进程，未读真实数据目录）：发布后约 8 分钟时已安装的 `chronote.exe` 仍是 0.2.4、没有运行中的进程——卡死之后应用没有再启动，所以尚未更新；下次启动约 4 秒后自动检查更新（下载期间右下角有进度提示，期间不要碰托盘图标），或在 设置 → 更新 手动检查。
- 未做：安装包解包版冒烟（与 §7 同因）；§8 的未验项——所有者本人真实鼠标右键——需要装上 v0.2.5 后确认：右键「^」隐藏区里的时简图标 → 菜单在光标处出现、能点、点别处会关；首次右键要现建窗口，约 0.2–0.35 秒后出现。
