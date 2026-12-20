# S6 回收站与设置窗口 · 验收记录

- 日期：2026-12-20
- 切片：S6 回收站与设置窗口（技术方案 §13）
- 对应验收：AC-28、AC-29、AC-30（另含主题三选持久化与跨窗口同步、隐藏关联「前往回收站」入口、设置窗口四节）
- 结论：**自动化全过；真机走查通过（61 / 61 项断言）**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| `chronote-core` | `tests/contract.rs`、`fixtures/contract/trash_view.json` | 回收站投影在 S0 已就绪（`views::trash::view_trash`：任务 / 笔记分别按删除时间倒序；空标题笔记显示「未命名笔记」）。新增契约夹具 `trash_view.json`；`contract.rs` 15 项 |
| `src-tauri` | `commands.rs`、`lib.rs`、`state.rs`、`capabilities/settings.json` | 新增命令：`view_trash`；`task_restore` / `note_restore`（只清 `deleted_at`，重建快照，广播 `workspace-changed`）；`task_purge` / `note_purge`（只删所选对象及其关联，另一端保留；先校验对象在回收站内，否则 `conflict` / `not_found`，提交后重建快照并广播 `workspace-changed`）；`settings_get`（数据目录、库结构版本、`meta.theme`、`meta.last_backup_at`、应用版本）；`theme_set`（校验 `system / light / dark`，写 `meta.theme`（单事务），广播 `theme-changed`）；`open_settings(view, trash_kind)`（异步命令：已有设置窗口则唤起并广播 `settings-open`；否则创建 900×640、最小 700×460 的无边框「设置」独立窗口，待处理视图 / 回收站类型暂存状态由窗口启动后经 `settings_take_open` 取走）；`settings_take_open`。`task_trash` / `note_trash` 也广播 `workspace-changed` 让设置窗口回收站视图即时同步。主窗口销毁时退出应用（设置窗口一并关闭，不留在后台）。设置窗口权限单独列在 `capabilities/settings.json`（逐项：窗口按钮 / 拖动区 / 事件监听；无 `core:default`、无通配） |
| 前端入口 `ui/src/main.tsx`、`shared/theme.ts` | 双窗口 + 主题控制 | 同一前端入口按窗口标签渲染主应用或设置窗口；启动时先读 `settings_get`（首帧用 localStorage 缓存 `chronote-theme-pref` 防闪色）再渲染；监听 `theme-changed` 即时切换 `<html data-theme>`（所有窗口），跟随系统时监听系统模式变化；`format.ts` 新增 `fmtStampFull`（`YYYY 年 M 月 D 日 HH:MM`） |
| 设置独立窗口 `ui/src/settings/SettingsApp.tsx`、`styles/settings.css` | 四节侧栏 + 内容区 | 侧栏 220 材质：标题「设置」、四节彩色图标块（数据管理 / 回收站 / 外观 / 关于，选中整条强调色）、复用窗口按钮；内容贴 22 32 32。**数据管理**：数据位置（13 等宽路径 + 复制路径按钮）与最近一次备份成功时间（尚未备份 / 完整时间）；**回收站**：分段「任务 \| 笔记」、44 高行（标题 + 删除于时间 + 恢复 + 永久删除红字）、空态、底部说明（不会自动清空、备份仍可恢复整个数据集）；**外观**：三张 176 宽主题卡（跟随系统 / 浅色 / 深色，92 高小窗预览缩略图，预览取色用 `--tw-*` 令牌，选中 2px 强调环 + 右上角对勾），点选即时生效并写库；**关于**：时简 Chronote、版本 0.1.0（首版）、数据保存在本机 / 不联网说明、标语，不放功能开关。永久删除确认复用 `SheetView`（标题、不可恢复说明、默认焦点取消、Esc 取消、Tab 循环）；恢复 / 永久删除后局部提示条与焦点回位 |
| 主窗口接入 `App.tsx`、`Sidebar.tsx`、`TaskDetail.tsx`、`NotesPage.tsx` | 设置入口、隐藏提示入口、实时同步 | 侧栏底部齿轮变为真实按钮（打开设置窗口）；任务详情与笔记关联条的隐藏提示新增「前往回收站」按钮（打开设置窗口并定位到回收站，且按对象类型预选任务 / 笔记分段）；主窗口监听 `workspace-changed`：设置窗口恢复 / 永久删除后重读快照、刷新当前页投影与笔记列表，隐藏提示、关联胶囊、侧栏计数即时更新；移除 `App` 内的主题初始化（统一由入口按持久化偏好处理） |
| 前端单测 | `contract.test.mjs`、`format.test.mjs` | 契约 16 项（新增 `TrashTaskRow` / `TrashNoteRow` / `TrashView`、`SettingsInfo`、`SettingsOpenRequest` 字段集与 `trash_view.json` 夹具）；格式 10 项（新增 `fmtStampFull`）；其余不变 → 共 43 项 |

### 1.1 过程中发现并修正的问题

- **Windows 上同步命令里创建窗口会卡住**：`open_settings` 最初是同步命令，调用后永不返回（WebView 窗口创建等待主线程）。改为 `async` 命令后正常；真机验证打开 / 唤起 / 重新打开均正常。
- **设置窗口复用同一前端入口时缺少图标精灵**：设置窗口最初未渲染 `<Sprite />`，侧栏图标块与工具图标空白；补上后四节字形与窗口按钮图标正常。
- **主窗口移入回收站时设置窗口回收站列表不刷新**：`task_trash` / `note_trash` 未广播 `workspace-changed`；补广播后双窗口即时一致。

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **106 通过 / 0 失败**：chronote-core 53（contract 15、domain 22、views 16）；chronote-markdown 14；chronote-storage 39；src-tauri 0；文档测试 0 |
| `bash scripts/structure-guards.sh` | 通过（新增 `capabilities/settings.json` 逐项权限；无 `core:default` / 通配 / deny） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **43 项**（契约 16、格式 10、分组 5、图标 2、关联 2、笔记 4、回顾 3、主题 1） |
| `npm --prefix ui run build` | 通过：`ui/dist`（JS 348.5 KB、CSS 116.1 KB、字体 2.88 MB） |
| `cargo build -p chronote --features custom-protocol --jobs 2` | 通过（串行、`--jobs 2`） |

### 2.1 新增自动化覆盖

- **契约夹具（core）**：`TrashView`（回收站任务 / 笔记各一条、删除时间、空标题显示名由 core 处理）。
- **存储既有测试继续把关**：`trash_keeps_links_and_hides_until_both_restored`（AC-29：单方恢复关系仍隐藏，双方恢复后重新显示）、`purge_task_cascades_only_its_links` / `purge_note_cascades_only_its_links`（AC-30）、恢复 / 移入回收站不动 `updated_at`、只写 `deleted_at`。
- **格式（UI 单测）**：`fmtStampFull` 输出「YYYY 年 M 月 D 日 HH:MM」。
- **契约镜像**：`TrashView` / `TrashTaskRow` / `TrashNoteRow` / `SettingsInfo` / `SettingsOpenRequest` 字段集与夹具一致。

## 3. 真机验证（自动化驱动，非纯手工）

环境：Windows 11 x64，WebView2；`chronote.exe`（debug + `custom-protocol`），`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9335`；Node 24 CDP 脚本同时连接主窗口与设置独立窗口，驱动真实鼠标 / 键盘。测试日 2026-12-20。测试前 `%LOCALAPPDATA%\com.chronote.app` 已清空。

**汇总：61 / 61 项断言通过；0 页面异常；0 `console.error`；0 外部网络请求。**

### 3.1 AC 对照（真机）

| 验收 | 真机核对结果 |
| --- | --- |
| AC-28 任务与笔记已关联 → 将其中一个移入回收站 | 准备 4 对任务 / 笔记与关联。主窗口把「任务甲」移入回收站后：笔记「笔记甲」关联条显示「1 个关联任务在回收站」+「前往回收站」按钮、关联任务 0、无失效胶囊。点「前往回收站」打开独立设置窗口并定位到「回收站 · 任务」（900×640；侧栏四节 + 彩色字形；任务分段选中）；行显示「任务甲 / 删除于 12 月 20 日 14:45 / 恢复 / 永久删除」。点「恢复」：提示「已恢复「任务甲」/ 它会按当前状态回到相应的页面。」，回收站任务空态「回收站是空的 / 移入回收站的任务会显示在这里。」；主窗口无需手动刷新即恢复「任务甲」关联胶囊、隐藏提示消失；快照只清 `deleted_at`、关系保留。主窗口关闭主窗口时设置窗口一并退出（见下） |
| AC-29 两个关联对象都在回收站 → 分别恢复 | 主窗口把「任务乙」和「笔记乙」都移入回收站（关系保留在库中）；设置窗口回收站列表即时同步出「任务乙」。恢复「任务乙」后：主窗口打开任务乙详情，关联笔记仍隐藏并显示「1 篇关联笔记在回收站」+「前往回收站」，无可见关联条目；笔记列表仍不含「笔记乙」。点详情里的「前往回收站」：已打开的设置窗口自动切到「回收站 · 笔记」并列出「笔记乙」；恢复「笔记乙」后：主窗口任务乙详情即时出现「笔记乙」条目、隐藏提示消失；笔记页选中「笔记乙」重新显示「任务乙」胶囊；快照关系仍在 |
| AC-30 对象位于回收站且有关联 → 确认永久删除 | 任务侧：任务丙移入回收站后，设置窗口点「永久删除」→ 确认面板标题「永久删除「任务丙」？」，正文说明不可恢复、只删这个任务及其关联、不删另一端、完整备份仍可恢复整个数据集；默认焦点「取消」；Esc 取消后对象仍在；确认后提示「已永久删除「任务丙」。」，回收站任务空态。主窗口即时刷新：任务丙与其关联消失；笔记丙仍在、正文「笔记丙正文」不变、关联条回到 0 且无隐藏提示/失效胶囊。笔记侧：笔记丁移入回收站后永久删除：确认标题「永久删除「笔记丁」？」，说明只删这个笔记及其关联；确认后提示「已永久删除「笔记丁」。」，回收站笔记空态「回收站是空的 / 移入回收站的笔记会显示在这里。」；另一端任务丁保留，详情关联笔记显示「还没有关联的笔记」、无隐藏提示。守卫：对未在回收站的任务 / 笔记直接调用 `task_purge` / `note_purge` 被拒（`conflict`：只能永久删除回收站里的……） |
| 设置窗口四节 | 侧栏四节（数据管理 / 回收站 / 外观 / 关于）及对应图标块；数据管理显示数据目录完整路径（`…\AppData\Local\com.chronote.app`）与「尚未备份」，点复制路径提示「已复制数据路径」；外观三张 176 宽主题卡（跟随系统 / 浅色 / 深色，带小窗预览缩略图与选中对勾），点「深色」后设置窗口与主窗口同时变深、`meta.theme=dark`、主窗口首帧缓存同步；点「跟随系统」写回 `system`；点「浅色」即时切回浅色并写库；关于页显示「时简 Chronote」、`0.1.0（首版）`、「数据保存在本机。本应用不联网，不上传任务、笔记或任何个人内容。」与标语，无开关；700×460 窄尺寸：侧栏 220 + 内容无横向溢出、主题卡换行 |
| 窗口行为与持久化 | 设置窗口关闭按钮只关设置窗口，主窗口仍在；侧栏齿轮重新打开设置窗口（默认数据管理）；主窗口关闭时（设置窗口仍开着）应用整体退出、退出码 0；重启后主窗口启动即应用持久化的浅色主题（`data-theme=light`、`settings_get.theme=light`），对象 / 关联 / 回收站状态与永久删除结果保持，关联胶囊正常。主窗口移入回收站 / 恢复 / 永久删除后另一窗口列表即时同步（`workspace-changed`） |

### 3.2 截图证据

- [设置：数据管理（浅色）](assets/S6-settings-data-light.png)
- [设置：回收站（浅色，任务行）](assets/S6-settings-trash-light.png)
- [设置：回收站空态](assets/S6-settings-trash-empty-light.png)
- [设置：外观（深色，深色卡选中）](assets/S6-settings-appearance-dark.png)
- [设置：关于（浅色）](assets/S6-settings-about-light.png)
- [设置：700×460 窄尺寸（浅色，外观）](assets/S6-settings-narrow-light.png)
- [永久删除确认面板](assets/S6-purge-confirm-light.png)
- [主窗口：隐藏关联提示 +「前往回收站」](assets/S6-hidden-hint-light.png)

## 4. 偏差、边界与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 数据管理里的「完整备份… / 从备份恢复…」 | 本轮（S6）数据管理只有数据位置 / 复制路径 / 最近一次备份成功时间 | 备份与恢复卡片、向导与失败分支在 S7 接入；不在 S6 放无效按钮 |
| 设置窗口为独立 Tauri 窗口 | 由 `open_settings` 创建（900×640，最小 700×460，无边框，可缩放），同一前端入口按窗口标签渲染 `SettingsApp`；权限单独列在 `capabilities/settings.json` | 关闭设置窗口后重新打开会新建窗口（默认数据管理）；「前往回收站」首次打开经 `settings_take_open`，已打开经 `settings-open` 切换分区与对象类型 |
| 窗口关闭按钮 | 设置窗口复用主窗口的三按钮（最小化 / 最大化 / 关闭） | 原型只有关闭按钮；与主窗口 macOS 风格一致，权限逐项列出 |
| 设置窗口是否最大化 | 允许最大化（三按钮之一） | 内容区随宽度自适应；窄 700×460 核对无横向溢出 |
| 复制路径 | 点击后 `navigator.clipboard.writeText` 成功并提示「已复制数据路径」 | CDP 无法在未聚焦窗口读取系统剪贴板回验，剪贴板实际内容 未验（提示成功依赖写入 Promise 成功）；失败分支提示「无法访问剪贴板，请手动选择路径复制。」 |
| 主窗口与设置窗口的实时同步 | 主窗口移入回收站 / 恢复 / 永久删除广播 `workspace-changed`；设置窗口恢复 / 永久删除后主窗口重读快照并刷新当前页与笔记列表；设置窗口回收站视图同步 | 其他写操作（标题、日期、状态）仍由主窗口自己刷新；设置窗口不显示这些数据，无需同步 |
| 主题持久化 | 存在后端 `meta.theme`（`system / light / dark`）；首帧用 localStorage `chronote-theme-pref` 缓存避免闪色 | 切换即时生效，不重启；跟随系统时监听 `prefers-color-scheme`；重启以 `meta.theme` 为准 |
| 回收站空标题笔记 | 由 core `view_trash` 显示为「未命名笔记」，设置窗口对「未命名笔记」行使用斜体 | 与原型 / S0 口径一致 |
| 仅键盘 | 本轮真机以鼠标驱动（确认面板默认焦点、Esc 取消已验证）；设置窗口完整键盘走查留 S8 | S8 复核 |
| 测试数据 | 测试创建的 `%LOCALAPPDATA%\com.chronote.app` 已删除，无残留 `chronote.exe` | 所有者首次启动仍为空库 |

## 5. 下一片（S7 备份与恢复）入口

- 技术方案 §7 已定备份文件格式（`format/version/app/created_at/counts/data/checksum`，SHA-256 对 `data` 规范化序列化）、校验步骤、恢复前备份、事务替换；IPC `backup_create` / `backup_inspect` / `backup_restore`（文件对话框由前端经 `dialog` 插件打开，路径传后端）；`meta.last_backup_at` 已由 `settings_get` 读取。
- S6 已落的可复用：设置窗口数据管理卡片、`SheetView` 面板流程、`workspace-changed` 广播与主窗口重读快照、主题与设置信息读取。
- S7 待做：备份文件序列化 / 校验 / 写入，`backup_inspect` 检查（格式 / 版本 / 校验和 / 关联完整性 / 数量统计），恢复前备份、事务级整体替换、恢复后重建快照并让主窗口回到今日页；数据管理里的完整备份 / 从备份恢复按钮与进行中 / 成功 / 失败 / 检查通过 / 恢复完成面板；调试故障钩子验证备份 / 恢复前备份 / 恢复失败保持当前数据；AC-31～35（含断网重启核心闭环）。
