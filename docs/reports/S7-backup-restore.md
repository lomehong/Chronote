# S7 备份与恢复 · 验收记录

- 日期：2026-12-20
- 切片：S7 备份与恢复（技术方案 §13）
- 对应验收：AC-31、AC-32、AC-33、AC-34、AC-35（另含跨窗口 `flushOrAsk()`、§7.5 数据无法打开恢复向导）
- 结论：**自动化全过；真机走查通过（108 / 108 项断言）**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| 备份 / 恢复核心 `chronote-storage` | `backup.rs`、`db.rs`、`error.rs` | 备份文件 UTF-8（无 BOM）JSON：`format` / `version` / `app` / `created_at` / `counts` / `data` / `checksum`；**规范化序列化**（任务、笔记按 `id` 升序，关联按 `(task_id, note_id)` 升序，字段顺序固定），校验和为 `data` 规范化紧凑 JSON 的 SHA-256（小写十六进制）。`inspect_backup` 按 7.3 六步：可读 / ≤256 MB / 无 BOM / 合法 JSON → `format` → `version = 1`（否则 `unsupported_version`）→ 把解析出的 `data` 重新规范化算校验和比对（不匹配 → `invalid_backup`「文件已损坏，校验和不匹配。」）→ 字段齐全、类型、状态⇔完成时间、长度上限（复用 core 校验）、时间戳 UTC 毫秒 `Z`、数量统计一致 → id 不重复、关联两端存在、同一对不重复。`create_backup` 在一个读事务里取三表一致快照（含回收站与正文）；写目标目录临时文件 → `flush` + `sync_all` → 改名（Windows 下覆盖已有目标先移除再改名），任一步失败删除临时文件且不写 `meta.last_backup_at`；成功后写 `last_backup_at`。`restore_backup` 再次检查文件 → 有恢复前路径时先生成当前数据备份（失败停止，不改库）→ 单事务清空三表并按备份原样写入全部记录（含 `deleted_at`、完成时间、关联）→ 提交后写 `meta.last_restore_at`。新增 `StorageError::InvalidBackup` / `UnsupportedVersion`（代码 `invalid_backup` / `unsupported_version`）。`Db::open` 对已存在文件先用**只读连接**做 `PRAGMA quick_check` 再打开读写连接 / 设 PRAGMA / 迁移，损坏文件在改任何字节之前被识别；`quarantine_database_files` 把 `chronote.db*` 改名为 `chronote.db.corrupt-<时间戳>*`（同名冲突追加 `-2`…，不覆盖旧保留文件；中途失败尽力回滚改名）。新增依赖 `sha2`、`serde_json`（storage 正常运行依赖）全部在根 `Cargo.toml` 声明一次 |
| 应用壳 `src-tauri` | `commands.rs`、`state.rs`、`lib.rs`、`capabilities/main.json`、`capabilities/settings.json`、`Cargo.toml` | 新增命令：`backup_create(path)`（返回路径 / 完成时间 / 数量）；`backup_inspect(path)`（只读，返回数量）；`backup_restore(path, skip_pre_restore?)`（生成恢复前备份默认同目录 `chronote-before-restore-YYYYMMDD-HHMMSS.json`（本地时间，冲突加 `-2`…）；替换后重建快照并广播 `workspace-restored`）；`startup_status`（是否进入恢复向导 + 已保留的原文件名）；`flush_main` / `flush_respond`（跨窗口 `flushOrAsk()`：向主窗口发 `flush-request` 带 request_id，等待主窗口回应是否允许继续，300 秒超时按取消）；`focus_main_window`（主窗口需用户处理未保存修改时带到前台）。`lib.rs` 启动：有旧数据库文件但打开 / 自检 / 迁移失败 → 改名保留原文件 → 新建空库 → 记录恢复信息；数据目录为空照常首次建库。接入 `tauri-plugin-dialog`（前端经 dialog 插件打开保存 / 打开对话框，路径传后端），权限逐项：设置窗口 `dialog:allow-open` / `dialog:allow-save`，主窗口（恢复向导）`dialog:allow-open`；无 `core:default`、无通配。调试构建（仅 debug handler，发布不含）新增钩子：`debug_set_fail_backup`、`debug_set_fail_pre_restore`、`debug_set_backup_delay`、`debug_set_dialog_path` / `debug_take_dialog_path`（自动化注入下一次文件对话框路径，绕开无法由 CDP 驱动的原生系统对话框；发布构建前端调用被拒后自动回退到真实对话框） |
| 前端契约与 IPC | `shared/contract.ts`、`shared/ipc.ts`、`settings/backup.ts`、`settings/dialogs.ts` | 新增 `BackupCounts` / `BackupCreated` / `BackupRestored` / `StartupStatus` 与 `backupCreate` / `backupInspect` / `backupRestore` / `startupStatus` / `flushMain` / `flushRespond` / `focusMainWindow`；`backupFileName(date)` = `chronote-backup-YYYYMMDD-HHMMSS.json`（本地时间）；`pickBackupSavePath` / `pickBackupOpenPath` 封装 dialog 插件（调试构建先取预设路径，取不到走系统对话框） |
| 设置窗口数据管理 `settings/SettingsApp.tsx`、`styles/overlays.css` | 卡片与向导 | 数据管理新增两张卡片：**完整备份**（说明 + 强调按钮「完整备份…」）与**从备份恢复**（说明 + 标准按钮「从备份恢复…」）。备份流程：保存对话框（取消不动作）→ `flushMain()`（取消 → 提示「已取消备份 / 主窗口还有未保存的修改尚未处理。」）→ 进行中面板「正在备份…」（**staticBackdrop**：Esc / 遮罩不关闭，无按钮）→「备份完成」（路径 `.path` + 完成时间，默认焦点「知道了」，刷新最近备份时间）或「备份失败」（原因 + 最近备份时间未变说明，默认焦点「重试」，重试重新走保存对话框）。恢复流程：「从备份恢复」说明面板（默认焦点「取消」）→ 系统打开对话框 → `flushMain()` →「正在检查备份…」→ 确认面板「从备份恢复？」（检查通过清单：任务 N 个其中回收站 n 个 / 笔记 N 篇其中回收站 n 篇 / 关联 N 条全部完整 + 橙色警告「将替换当前数据，不进行合并。恢复前会先为当前数据生成一份恢复前备份。」，默认焦点「取消」）或「无法恢复这个备份」（红色原因 +「当前数据没有发生任何变化。可以换一个备份文件再试。」，关闭 / 选择其他文件…）→「正在恢复…」→「恢复完成」（恢复前备份路径 +「页面将回到今日。」，知道了关闭设置窗口）或「恢复失败」（原因 +「当前数据保持不变，可以继续使用。」，知道了）。`SheetView` 新增 `staticBackdrop`；开始备份 / 恢复时清除旧提示条 |
| 主窗口接入 `app/App.tsx` | 跨窗口保存、恢复后回到今日、恢复向导 | 监听 `flush-request`：主窗口有未提交的任务详情 → 弹「保存修改？」（保存 / 不保存 / 取消，保存失败保持面板并返回 `false`）；笔记页有未保存内容 → 先 `flushNote()`，失败弹「内容尚未写入本机」（重试 / 取消离开 / 放弃修改…二次确认）；保存成功或放弃 → 回应允许；任一取消 / Esc / 遮罩关闭 → 回应取消。监听 `workspace-restored`：清空详情、笔记会话、筛选与弹层，重读快照 / 今日 / 任务 / 笔记列表，进入今日页并显示提示「已从备份恢复 / 当前数据是备份时的内容。」。启动先读 `startup_status()`；`recovery_required` 时渲染恢复向导（`recovery/RecoveryWizard.tsx`、`styles/recovery.css`，沿用 v0.3 令牌与居中卡片）：说明原文件已改名保留并列出文件名，提供「退出」与「从备份恢复…」；向导内走检查 → 确认（说明当前为空数据集、无需生成恢复前备份）→ 恢复 →「恢复完成 / 知道了」后重读数据进入今日页并提示；「退出」销毁主窗口退出应用 |
| 前端单测 | `tests/unit/contract.test.mjs`、`tests/unit/backup.test.mjs` | 契约新增四个接口字段集断言；备份文件默认命名（本地时间 / 跨年 / 补零）1 项 → 共 44 项 |

### 1.1 过程中发现并修正的问题

- **`tauri-plugin-dialog` 最新版 2.9.0 要求 rustc 1.94，本机是 1.93.0**：Cargo 解析失败；将根 `Cargo.toml` 固定为 `tauri-plugin-dialog = "=2.6.0"`（对应插件 JS 包 2.9.0 可正常调用 2.6 插件命令）。`tauri-plugin-fs` 随依赖树解析为 2.7.1，可在 1.93 下编译。
- **损坏数据库检测前不能改写原文件**：最初 `Db::open` 直接开读写连接后 `quick_check`，测试发现 SQLite 在打开损坏库时会清掉伪造的 `-wal` / `-shm` 文件（无法原样保留）。改为对已存在文件先用**只读连接**做 `quick_check`，通过后才开读写连接并设置 PRAGMA / 迁移；测试确认损坏的 db / wal / shm 均原样改名保留。
- **AC-31 恢复前备份的计数**：测试初稿把恢复前备份的检查结果误当成备份文件的数量；修正为恢复前备份保存的是“被替换前的当前数据”的数量（4 任务 / 2 笔记 / 1 关联 / 2 回收站任务 / 1 回收站笔记）。
- **e2e 焦点断言竞态**：面板切换后 React effect 聚焦晚于标题出现；e2e 等待标题后再等 120ms 读取焦点（应用行为无问题）。
- **e2e 最近备份时间对照用了第一次备份的时间戳**：后续两次成功备份已刷新 `last_backup_at`；改为对照 AC-33 / 恢复前的最后一次备份时间，并增加“第三次备份刷新最近备份时间”断言。

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **114 通过 / 0 失败**：chronote-core 53（contract 15、domain 22、views 16）；chronote-markdown 14；chronote-storage **47**（原 39 + 备份 8）；src-tauri 0；文档测试 0 |
| `bash scripts/structure-guards.sh` | 通过（新增 `dialog:allow-open` / `dialog:allow-save` 逐项权限，仍无 `core:default` / 通配 / deny；依赖版本只在根 `Cargo.toml`） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **44 项**（契约 16、备份 1、格式 10、分组 5、图标 2、关联 2、笔记 4、回顾 3、主题 1） |
| `npm --prefix ui run build` | 通过：`ui/dist`（JS 362.9 KB、CSS 118.1 KB、字体 2.88 MB） |
| `cargo build -p chronote --features custom-protocol --jobs 2` | 通过（串行、`--jobs 2`） |

### 2.1 新增自动化覆盖（chronote-storage `tests::backup_test`，8 项）

1. `backup_roundtrip_restores_exact_data_and_pre_restore_is_restorable`（AC-31）：任务（未完成 / 已完成 / 有计划日期 / 回收站）、笔记（含正文 / 空标题可空 / 回收站）、关联及回收站关系；备份文件结构（format / version / app / created_at / counts / checksum / 规范化排序 / 无 BOM / 正文）；成功后 `last_backup_at`；修改当前数据（新增任务、改笔记、移入回收站、解除关联）后恢复：快照与笔记逐项回到备份时，`last_restore_at` 写入，恢复前备份保存修改后的数据、检查通过、再次恢复可回到修改后的状态，且恢复前备份不冒充手动备份（`last_backup_at` 不变）。
2. `backup_empty_dataset_and_restore_empty_overwrites`：空库备份 / 检查 / 用空备份覆盖当前数据。
3. `inspect_checks_format_version_checksum_fields_and_links`（AC-32）：不可读、非法 JSON、带 BOM、format 错误、版本 2（`unsupported_version` 且含版本号）、校验和不匹配（`invalid_backup`「校验和不匹配」）、状态与完成时间不一致、非法时间戳、标题首尾空白、正文超 100,000、关联指向不存在任务 / 笔记、任务 id 重复、重复关联（均在重算校验和后触发字段 / 关联校验）；所有被拒恢复不生成恢复前备份、不写 `last_restore_at`、当前快照与笔记逐项不变。
4. `inspect_recanonicalizes_reordered_input_before_checksum`：仅打乱 `data` 三个数组顺序（不改内容与校验和）仍通过检查并可恢复。
5. `backup_failure_cleans_temp_keeps_last_backup_at_and_leaves_no_file`（AC-34）：临时文件写完同步后注入失败 → 目标无文件、目录无 `.tmp` 残留、`last_backup_at` 不更新；目标为目录（真实 IO 失败）同样清理且不更新时间；随后成功备份更新 `last_backup_at`，再次成功可覆盖已有目标文件。
6. `restore_pre_restore_backup_failure_stops_and_keeps_current_data`（AC-33）：注入恢复前备份失败与真实 IO 失败（恢复前路径被目录占用）均停止恢复、当前快照 / 笔记不变、不写 `last_restore_at`、无临时文件残留。
7. `restore_transaction_failure_rolls_back_all_changes`：事务内清空三表并写入任务后注入失败 → 回滚，当前任务 / 笔记 / 关联 / 正文完整。
8. `corrupt_database_is_detected_before_modification_and_quarantined`（§7.5）：损坏库 `Db::open` 失败且不改写原文件；`chronote.db*` 三个文件改名保留、内容不变；二次同名时间戳不覆盖旧文件（追加 `-2`）；改名后新库可正常建立。

### 2.2 前端单测

- 契约接口字段集新增 `BackupCounts`、`BackupCreated`、`BackupRestored`、`StartupStatus`。
- `backupFileName` / `fileStamp`：本地时间、固定前缀、跨年与补零。

## 3. 真机验证（自动化驱动，非纯手工）

环境：Windows 11 x64，WebView2；`chronote.exe`（debug + `custom-protocol`），`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9335`；Node 24 CDP 脚本同时连接主窗口与设置独立窗口，驱动真实鼠标 / 键盘；原生保存 / 打开对话框在调试构建下经预设路径钩子代替（见 §4）。测试日 2026-12-20。测试前 `%LOCALAPPDATA%\com.chronote.app` 已清空；备份文件写在独立临时目录。

**汇总：108 / 108 项断言通过；0 页面异常；0 `console.error`；0 外部网络请求。**

### 3.1 AC 对照（真机）

| 验收 | 真机核对结果 |
| --- | --- |
| AC-31 完整备份 → 修改 → 恢复 | 原始数据集：3 任务（含 1 已完成、1 回收站）、2 笔记（含 1 回收站、正文 Markdown）、2 关联。数据管理三张卡片（数据位置 + 最近备份 / 完整备份 / 从备份恢复）与样式、说明文字核对；点「完整备份…」→ 进行中面板「正在备份…」（Esc 不关闭）→「备份完成」显示真实路径与完成时间（默认焦点「知道了」）；数据管理「最近备份」更新为完整时间；磁盘备份文件无 BOM、`format=chronote-backup`、`version=1`、`app`、UTC `created_at`、`counts={tasks:3,notes:2,links:2,trashed_tasks:1,trashed_notes:1}`、`checksum` 与 e2e 独立按规范化 JSON 重算的 SHA-256 一致、任务 / 笔记按 id 升序；`backup_inspect` 返回同一数量；目录无 `.tmp` 残留。备份后通过两次真实界面保存（笔记推迟保存 + 详情标题保存）以及 IPC 新增任务、解除关联、任务移入回收站改变数据（4 任务 / 2 笔记 / 1 关联）。点「从备份恢复…」→ 说明面板（默认焦点「取消」）→ 选择备份 →「正在检查备份…」→ 确认面板列出「任务 3 个，其中回收站 1 个 / 笔记 2 篇，其中回收站 1 篇 / 关联 2 条，全部完整」与橙色警告「将替换当前数据，不进行合并。恢复前会先为当前数据生成一份恢复前备份。」→「正在恢复…」→「恢复完成」显示同目录 `chronote-before-restore-YYYYMMDD-HHMMSS.json` 真实路径且文件存在；恢复前备份 `counts={4,2,1,2,1}`、校验和重算一致、`backup_inspect` 通过（可再恢复，存储测试已实际用它恢复回修改后的数据）；主窗口在设置窗口背后已回到今日并提示「已从备份恢复 / 当前数据是备份时的内容。」；恢复后快照与备份时逐项一致（任务字段与回收站状态、笔记摘要、关联两端、被替换掉的新增任务消失、修改过的标题与正文回到备份时）；「最近备份成功时间」不被恢复改变。点「知道了」→ 设置窗口关闭，主窗口停在今日页并保留提示 |
| AC-32 无效 / 不支持版本 | 四类文件经真实界面逐个尝试恢复：非法 JSON →「文件无效：不是合法的 JSON 文件。」；`version = 2` →「版本不支持：这个备份的版本是 2，当前应用支持版本 1。」；篡改数据不改校验和 →「文件已损坏，校验和不匹配。」；伪造指向不存在任务的关联（重算校验和）→「关联不完整：有 1 条关联指向不存在的任务。」。均先显示「正在检查备份…」，再显示「无法恢复这个备份」+ 原因 +「当前数据没有发生任何变化。可以换一个备份文件再试。」，默认焦点「关闭」；「选择其他文件…」回到选择入口；每次被拒后快照逐项与尝试前一致。有效备份在确认面板点「取消」：快照不变、不生成恢复前备份 |
| AC-33 恢复前备份失败 | 确认恢复有效备份后注入恢复前备份失败：先显示「正在恢复…」→「恢复失败」显示「模拟恢复前备份失败（调试）」+「当前数据保持不变，可以继续使用。」，默认焦点「知道了」；当前快照逐项不变、不产生恢复前备份文件、`last_backup_at` 不变 |
| AC-34 完整备份失败 | 注入备份失败：先显示「正在备份…」（Esc 不关闭）→「备份失败」显示原因 +「最近一次备份成功时间没有改变，目标位置不会留下无效的备份文件。」，默认焦点「重试」，含「知道了 / 重试」；关闭后目标文件不存在、目录无 `.tmp`、`last_backup_at` 仍为空、数据管理仍显示「尚未备份」 |
| AC-35 断网核心闭环 + 重启 | 全程 0 外部请求；恢复后主窗口在离线状态下用今日内联新建行新建任务并勾选完成；关闭退出（退出码 0）后读出数据库写入垃圾字节伪造损坏（db / wal / shm），重启应用进入恢复向导「数据无法正常打开」，列出 3 个 `chronote.db.corrupt-*` 文件名，原文件字节完整保留，同时新建空库；经向导「从备份恢复…」→ 说明 → 检查 → 确认（列出数量 +「当前为空数据集，无需生成恢复前备份」）→「正在恢复…」→「恢复完成」→ 回到今日并提示已恢复，数据与备份一致、未生成恢复前备份、损坏原文件仍保留；正常重启不再进入恢复向导且恢复的数据持久存在；再次损坏后启动，点「退出」应用退出码 0 |
| 跨窗口 `flushOrAsk()` | 笔记：主窗口笔记页输入未保存内容并注入保存失败 → 设置窗口点「完整备份…」→ 主窗口弹出「内容尚未写入本机」（重试 / 取消离开 / 放弃修改…，默认焦点取消离开）→ 点「取消离开」→ 设置提示「已取消备份 / 主窗口还有未保存的修改尚未处理。」，不生成文件、不改最近备份时间、草稿仍在；关闭失败注入后再次备份 → 主窗口立即保存最新正文，备份文件包含新正文且校验和有效，状态变为已保存。任务详情：主窗口打开任务详情改标题未保存 → 备份 → 主窗口弹出「保存修改？」→ 取消 → 设置中止备份、不生成文件、详情草稿保留；再次备份 → 点「保存」→ 详情保存并关闭，备份继续完成，备份文件包含新标题且校验和有效 |

### 3.2 截图证据（测试机系统为深色模式，沿用深色主题截图）

- [设置：数据管理三卡（深色）](assets/S7-settings-data-dark.png)
- [备份完成面板（深色）](assets/S7-backup-done-dark.png)
- [备份失败面板（深色）](assets/S7-backup-fail-dark.png)
- [跨窗口保存：主窗口笔记离开保护（深色）](assets/S7-flush-note-dark.png)
- [恢复确认面板：检查通过 + 替换警告（深色）](assets/S7-restore-confirm-dark.png)
- [恢复完成面板：恢复前备份位置（深色）](assets/S7-restore-done-dark.png)
- [无法恢复这个备份（深色）](assets/S7-restore-invalid-dark.png)
- [恢复失败：保持当前数据不变（深色）](assets/S7-restore-fail-dark.png)
- [主窗口：恢复后回到今日并提示（深色）](assets/S7-restored-today-dark.png)
- [恢复向导：数据无法正常打开（深色）](assets/S7-recovery-wizard-dark.png)
- [恢复向导：恢复完成（深色）](assets/S7-recovery-restore-dark.png)
- [恢复向导完成后回到今日（深色）](assets/S7-recovery-restored-dark.png)

## 4. 偏差、边界与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 系统原生保存 / 打开对话框 | 已接入 `tauri-plugin-dialog`（Rust `=2.6.0` + JS 2.9.0）并在 capabilities 逐项授权；自动化通过调试构建预设路径走通“选择位置 / 选择文件”之后的完整真实流程 | **原生系统对话框本身未由自动化点击**（CDP 无法驱动 WebView 之外的原生窗口）；真实点击系统保存 / 打开 / 取消建议 S8 真机手工走查一次。发布构建无预设路径命令，调用被拒后回退到真实对话框 |
| 版本固定 | `tauri-plugin-dialog = "=2.6.0"` | 最新 2.9.0 要求 rustc 1.94，本机工具链 1.93.0；固定到兼容版本并在根 `Cargo.toml` 声明一次 |
| 备份失败钩子 | 调试钩子在 `backup_create` 写文件前返回失败；“临时文件写完同步后失败”与“目标为目录”的真实 IO 失败清理由存储测试覆盖（`BackupAfterTemp` 注入 + 目录占用） | 真机验证失败文案、不更新最近备份时间、无目标文件 / 无 `.tmp` |
| 进程中断恢复 | 未做真机强杀进程测试；事务整体替换的回滚由 SQLite 事务与存储注入测试（`RestoreAfterTasks`）验证 | 技术方案 §7.4-6：事务回滚由 `BEGIN IMMEDIATE` 事务保证；WAL 设计上保证下次打开回滚未提交事务，未在真机单独演练 |
| 恢复前备份命名冲突 | 同秒重复恢复时后端追加 `-2`、`-3`… 避免覆盖旧恢复前备份；默认名 `chronote-before-restore-YYYYMMDD-HHMMSS.json` | 规范名之外的冲突保护 |
| 恢复前备份与「最近备份」 | 恢复前备份不更新 `meta.last_backup_at`（仅手动「完整备份…」成功才更新）；恢复写 `meta.last_restore_at` | 数据管理只展示最近一次手动完整备份时间；`last_restore_at` 仅入库，未在界面显示 |
| 恢复后的界面状态 | 清空详情 / 笔记会话 / 搜索与筛选，进入今日页并提示；主题（`meta.theme`）与窗口状态不受备份恢复影响 | 备份不含 `meta`、窗口位置与临时搜索条件（产品 7.8） |
| 恢复向导 | 按 v0.3 令牌与 sheet 交互新设计（原型未含该界面）；含原文件清单、退出 / 从备份恢复；空库恢复跳过恢复前备份 | 真机验证损坏库启动、恢复、正常重启与「退出」 |
| 损坏文件改名保留 | `chronote.db*` → `chronote.db.corrupt-<YYYYMMDD-HHMMSS>[-2…]*`（db / wal / shm 同名后缀）；写入前只读自检避免 SQLite 清理日志文件 | 保留文件不自动清理；界面列出文件名，未提供打开所在目录按钮 |
| 仅键盘 | 本轮真机以鼠标 / 键盘混合驱动；面板默认焦点（取消 / 知道了 / 重试 / 关闭）与 Esc 不关闭进行中面板已验证；完整仅键盘走查留 S8 | S8 复核 |
| 测试数据 | 测试创建的 `%LOCALAPPDATA%\com.chronote.app` 与临时备份目录已删除，无残留 `chronote.exe` | 所有者首次启动仍为空库 |

## 5. 下一片（S8 打磨与验收）入口

- 仅键盘完整走查（AC-37：新建任务 → 编辑笔记 → 打开关联 → 完成任务；设置窗口 / 备份恢复 / 恢复向导键盘路径复核；S4 遗留的 sheet 内 Tab 循环与日历方向键单独断言）。
- 窄窗口真实拖拽与 820×560 最小尺寸核对、视觉打磨。
- 性能实测（AC-38）：按技术方案 §10 用种子集（10,000 任务 / 1,000 篇平均 5,000 字符笔记）生成测试库，真机 WebView2 调试端口打点采样 ≥30 次报告 p95（启动、快照重建、页面切换、内存搜索、笔记搜索、写事务、打开 100k 笔记）；超标按后备顺序处理。
- 字体方案最终确认（系统字体栈 / 是否捆绑子集 / 衬线使用复核）；全量回归与最终验收记录；更新各状态表与记忆。
