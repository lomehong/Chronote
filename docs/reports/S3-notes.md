# S3 笔记 · 验收记录

- 日期：2026-12-20
- 切片：S3 笔记（技术方案 §13）
- 对应验收：AC-13、AC-14、AC-15、AC-16、AC-17、AC-36（另含关闭窗口前落盘）
- 结论：**自动化全过；真机走查通过（主走查 86 / 86 + 关闭窗口前落盘补充 11 / 11，共 97 项断言）**

> 本文件只追加，不改写历史结论。未验的写「未验」。

## 1. 本轮落地

| 范围 | 落点 | 说明 |
| --- | --- | --- |
| `chronote-core` | 新增 `views/notes.rs`；`crates/chronote-core/tests/contract.rs`、`fixtures/contract/` | 笔记列表口径：`live_notes`（未在回收站的笔记，更新时间倒序、同时间 id 倒序）、`excerpt_of`（正文摘要：空白折叠、最多 40 个标量、截断加省略号）、`NoteListRow` / `NotesView`；`NoteSearchHit` 移到 core（与 `Note` / `NoteSummary` 同处契约）。夹具新增 `note.json`、`notes_view.json`、`note_search_hit.json`；`contract.rs` 11 项；`views.rs` 新增 2 项（列表排序 / 摘录规则） |
| `chronote-storage` | `notes.rs`（`list_note_excerpts`）、`links.rs`、`lib.rs` | 复用 S0 的笔记 CRUD、`update_note`（自动保存空转不写库、不动 `updated_at`）、`trash_note`、`search_notes`（标题 + 正文 LIKE、转义、片段）、`get_note`。新增 `list_note_excerpts`：按需返回每条笔记的正文摘录（正文仍**不进快照**）；`NoteSearchHit` 改为复用 core 类型。存储测试 38 项（新增摘录 1 项） |
| `chronote-markdown` | 无改动（S0 的受限渲染器与 14 项对照测试直接接入） | 白名单元素、四级以上标题降 h3、图片只留替代文字、链接仅 http/https、原始 HTML 丢弃、勾选列表渲染为禁用复选框 |
| `src-tauri` | `commands.rs`、`lib.rs`、`Cargo.toml`、根 `Cargo.toml` | 新增命令：`view_notes`（core 顺序 + 存储摘录拼成列表）、`note_get`（按需加载正文；不存在 / 回收站返回 `not_found`）、`note_search`（只读）、`note_create`、`note_update`（自动保存；`changed=false` 不重建快照）、`note_trash`、`note_preview`（调用 `chronote-markdown::render`）、`open_external_link`（Rust 侧再校验仅 http/https，经 `tauri-plugin-opener` 交给系统浏览器；仅用户点击时触发）。依赖新增 `chronote-markdown`、`tauri-plugin-opener = "2"`（workspace 统一声明）。capability **未新增权限**（外链只经 Rust 命令调用，前端不直接持有 opener 权限）。**仅调试构建**额外注册测试钩子：`debug_set_fail_note_save`（让 `note_update` 返回 storage 错误，验证 AC-15）、`debug_set_dry_open_external` / `debug_take_opened_external`（外链试运行：记录 URL 不拉起浏览器，验证链接点击拦截）；发布构建不包含这三个命令 |
| 前端共享层 | `contract.ts`、`ipc.ts`、`FloatLayer.tsx` | 契约镜像新增 `Note`、`NoteListRow`、`NotesView`、`NoteSearchHit`；IPC 封装新增 `viewNotes` / `noteGet` / `noteSearch` / `noteCreate` / `noteUpdate` / `noteTrash` / `notePreview` / `openExternalLink`；菜单浮层支持自定义无障碍名称（笔记菜单为「笔记操作」） |
| 笔记页 `ui/src/notes/` | `NotesPage.tsx`、`autosave.ts` | 三栏：侧栏 \| 笔记列表 280 \| 编辑器。列表栏：标题「笔记」+ 计数「N 篇」+「＋ 新建笔记」、搜索框（清空按钮）、行高 64（标题 + 正文摘录 / 搜索片段 + 右上相对时间；未命名笔记斜体）；空列表 / 搜索无结果 / 未选中三套引导；行间 ↑↓ 移动焦点。编辑器：标题 22/28 输入（底部强调线）、工具行（编辑 \| 预览分段、字数 · ● 保存状态、⋯ 菜单）、上限说明行、正文 16/27（编辑 = 自动增高 textarea、一屏内滚；预览 = 后端受限 HTML，链接点击拦截交系统打开、禁止勾选）。`autosave.ts` 放纯规则（Unicode 标量计数、标题 200 / 正文 100,000 上限提示、展示标题、「已保存 / 未保存 / 保存中… / 保存失败，内容尚未写入本机 · 重试 / 超出上限，无法保存」文案），供单测 |
| 应用编排 `ui/src/app/App.tsx` | 笔记会话（以 ref 为同步真相 + state 镜像）、自动保存状态机、离开保护 | 1 秒防抖自动保存；每次输入递增版本号，保存携带发起时版本号，成功返回时若期间有新输入则仍是「未保存」并重新计时；保存期间编辑器保持可用；失败保留草稿与重试入口；继续输入回到「未保存」自动重试。`limitMessage` 命中时不发起保存（不截断已保存内容、不显示已保存）。`flushNote`（立即保存到最新版本成功或失败）用于切换笔记 / 新建 / 离开笔记页 / 关闭窗口；失败弹「内容尚未写入本机」三选：重试 / 取消离开 / 放弃修改…（放弃再经「放弃未保存的修改？」二次确认，默认焦点「继续编辑」）。切到预览不触发保存、不离开编辑状态；预览按草稿正文渲染并缓存。笔记 ⋯ 菜单「移入回收站」走确认面板（确认后丢弃该笔记草稿并清空选中，不删关联）。编辑区 Esc 焦点移到工具行当前模式分段 |
| 样式 | `tokens.css`、新增 `notes.css`、`markdown.css`、`main.tsx` | 取值按 `ui-design-v0.3.md` §7.4：新增令牌 `--fs-note-item/--lh-note-item`、`--fs-md-h1/h2/h3`、`--fs-code/--lh-code`；选中行整条强调色（标题 / 摘录 / 时间转白）；保存状态圆点（绿 / 橙 / 蓝脉冲 / 红，reduced-motion 关闭动画）；Markdown 预览（标题 24/19/16、行内代码 14 等宽、引用、代码块、14px 圆形禁用复选框、任务项不显示列表圆点）；窄窗口 < 880px 时收紧编辑器左右让位仍保持三栏 |
| 前端单测 | `contract.test.mjs`、新增 `notes.test.mjs` | 契约 12 项（新增 `Note` / `NoteListRow` / `NotesView` / `NoteSearchHit` 字段集与 3 个夹具）；笔记规则 4 项（标量计数、上限边界、展示标题、状态文案）；格式 9、分组 5、图标 2、主题 1 → 共 33 项 |

## 2. 自动化门（2026-12-20，最终代码）

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all --check` | 通过 |
| `cargo clippy --workspace --all-targets --jobs 2 -- -D warnings` | 通过（0 警告） |
| `cargo test --workspace --jobs 2` | **99 通过 / 0 失败**：chronote-core 47（contract 11、domain 22、views 14）；chronote-markdown 14；chronote-storage 38；src-tauri 0；文档测试 0 |
| `bash scripts/structure-guards.sh` | 通过（unsafe / 依赖方向 / 前端零网络 / capabilities / 依赖版本 / 字体） |
| `npm --prefix ui run check` | 通过：`tsc --noEmit`、`eslint .`、`node --test` **33 项**（契约 12、格式 9、分组 5、图标 2、笔记 4、主题 1） |
| `npm --prefix ui run build` | 通过：`ui/dist` 约 3.5 MB（JS 315.4 KB、CSS 106.4 KB、字体 2.88 MB） |
| `cargo build -p chronote --features custom-protocol --jobs 2` | 通过（debug 内嵌 `ui/dist`；构建前等待另一会话的 cargo 空闲，未并行） |

### 2.1 本轮新增的自动化覆盖

- **契约夹具（core）**：`Note`（标题去首尾空白、多行正文、可空 `deleted_at`）、`NotesView`（只列未删除笔记、摘录 40 标量 + 省略号、不含完整正文）、`NoteSearchHit`（摘要 + 片段）。
- **列表口径与摘录（core views）**：未在回收站、更新时间倒序、同时间 id 倒序兜底；摘录空白折叠、40 标量边界、增补平面字符按 1 个标量计。
- **存储**：`list_note_excerpts` 每条笔记的正文摘录（多行折叠、空正文为空串）。
- **笔记规则（UI 单测）**：`charCount`（增补平面字符算 1）、`limitMessage`（标题 200 / 正文 100,000 边界、空白、正文优先）、`displayTitle`、`saveStatusInfo` 四态 + 超限文案 / 语气 / 重试。
- **既有测试继续把关**：`chronote-markdown` 14 项白名单对照；存储 5 项搜索测试（标题 / 正文匹配、转义、只读不改 `updated_at`）、笔记空转不写库（`changed=false`）、上限拒绝且不截断；core 笔记编辑与空转。

## 3. 真机验证（自动化驱动，非纯手工）

环境：Windows 11 x64（10.0.26300），WebView2 运行时；`chronote.exe`（debug + `custom-protocol`，内嵌 `ui/dist`）。`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9335`，Node WebSocket 脚本经 CDP 驱动真实输入 / 键盘 / 点击，模拟深浅主题与 860×760 窄窗口并抓图。测试前 `%LOCALAPPDATA%\com.chronote.app` 已清空。

**汇总：主走查 86 / 86 项断言通过；关闭窗口前落盘补充 11 / 11 项通过（共 97 项）；0 页面异常；0 `console.error`；0 外部网络请求**；所有正常关闭窗口退出码均为 0。

### 3.1 AC 对照（真机）

| 验收 | 真机核对结果 |
| --- | --- |
| AC-13 笔记页无笔记 → 新建、输入正文并等待保存 | 空库进入笔记页：列表空态「还没有笔记 / 新建一篇，或在任务详情里为任务直接新建。」+「新建笔记」；右侧引导「开始记录 / 第一篇笔记可以从一句话开始。」（不自动创建欢迎笔记）。点新建 → 空笔记立即入库（已保存 · 0 字），焦点在标题输入框；列表行显示斜体「未命名笔记」+「空笔记」+「今天」，侧栏 / 列表计数 1。输入标题与正文后立即显示「未保存」，350ms 内不发起保存（防抖 1 秒）；MutationObserver 捕获的真实状态轨迹为 `未保存 → 保存中… → 已保存`；保存成功后显示「N 字 · 已保存」，列表标题 / 摘录同步，`updated_at` 晚于创建时间且库中保存完整内容 |
| AC-14 受限 Markdown 预览与返回编辑 | 正文含 h1 / h2 / 四级标题、粗体、斜体、行内代码、代码块、引用、无序 / 有序列表、勾选列表、链接、图片、脚本与原始 HTML。切到「预览」：编辑框隐藏、预览可见、仍为「未保存」（预览不触发保存、不离开编辑状态），随后 1 秒自动保存照常完成。预览 DOM：h1 / h2 正常、四级标题为 h3；strong / em / 行内代码 / `pre code` / blockquote / ol / ul 齐全；勾选列表为 2 个**禁用**复选框（未勾选 / 已勾选），点击不改变状态（不生成任务）；仅 http/https 链接输出 `<a>`，`javascript:` 链接降为纯文字；切回编辑正文与原标题原样不变 |
| AC-15 保存失败时离开编辑页 | 用调试钩子让 `note_update` 返回 storage 错误：1 秒后状态变「保存失败，内容尚未写入本机 · 重试」（`role=alert`），草稿保留、库中仍是旧内容；点重试仍失败则保持失败；解除故障后重试成功写库。再次故障并立即点侧栏「今日」：请求被拦截、留在笔记页，弹「内容尚未写入本机」三选（重试 / 取消离开 / 放弃修改…，默认焦点「取消离开」）；取消离开 → 草稿保留；面板内重试仍失败 → 面板保持；放弃修改… → 二次确认「放弃未保存的修改？」（继续编辑 / 放弃修改，默认焦点「继续编辑」）；继续编辑 → 草稿仍在；确认放弃 → 离开到今日页，库中保持上次成功保存的内容，回到笔记页草稿已恢复。再次故障后点重试且解除故障 → 保存最新内容并离开 |
| AC-16 标题与正文搜索、只读 | 三篇笔记（读书笔记 / 会议纪要 / 随手记）：默认列表更新时间倒序。搜索 `rust` 同时命中正文含 `RUST` 的会议纪要与代码块含 `rust` 的读书笔记（ASCII 大小写不敏感）；首尾空白忽略；`会议` 命中标题、`书架` 命中正文且片段含匹配上下文；`zzz` 显示「没有找到匹配的笔记 / 没有找到标题或正文包含「zzz」的笔记。笔记没有被删除。」+「清空搜索」，清空后恢复默认列表并聚焦搜索框。打开搜索结果不改变搜索条件；搜索与打开前后三篇笔记的 `updated_at` 与正文完全一致（只读） |
| AC-17 正文达到上限 | 正文填入 100,001 个字符：工具行下出现红色说明「正文超过 100,000 个字符的上限（当前 100,001 个），无法保存。请删减后重试；已保存的正文没有被改动。」，状态变为「100,001 字 · 超出上限，无法保存」（`role=alert`，无重试按钮）；超过 1.3 秒不发起保存，库中正文未被截断或覆盖；此时离开被阻止并给三选；删减回上限内说明消失、自动保存成功且库中为完整 Markdown。标题填 201 个字符：提示「笔记标题最多 200 个字符（当前 201 个），无法保存。」且不保存，恢复后自动保存 |
| AC-36 脚本 / 外部资源不执行、不自动访问 | 预览 DOM 中无 `<script>`、无 `<img>`；`window.__xss` 未被定义；原始 HTML 文本不出现（`<script…>`、`onerror` 被整体丢弃）；图片只剩余替代文字「替代文字」；打开与渲染预览期间性能资源条目中无任何 `example.com` 或其它外部请求。点击预览里的合法链接：应用内未导航（仍是 `tauri.localhost`），经 `open_external_link` 校验后交给系统打开（调试试运行记录到 `https://example.com/path`，未真的拉起浏览器）；直接调用 `open_external_link` 传 `javascript:` 被后端以 `validation` 拒绝 |
| 关闭窗口前落盘（S3 退出条件，补充走查 11 项） | 有未保存修改时点窗口关闭按钮：先拦截并立即保存。保存失败（调试故障）→ 窗口保持打开，弹「内容尚未写入本机」三选（默认焦点「取消离开」）；取消离开 → 窗口仍在、草稿保留；解除故障在面板内重试 → 保存成功后窗口才真正关闭（退出码 0），重启后内容已持久。有未保存修改、无故障时直接关闭 → 自动落盘后退出（退出码 0），重启后最新内容持久 |
| 其他真机核对 | 新建第二 / 三篇笔记并自动保存；有未保存修改时点「新建笔记」先落盘当前笔记再新建并聚焦标题；空标题 + 正文的「未命名笔记」保存与展示；笔记 ⋯ 菜单（无障碍名称「笔记操作」、危险项「移入回收站」、Esc 收菜单并回焦）；移入回收站确认（Esc 取消保留；确认后列表移除、选中清空显示「选择一篇笔记」引导、侧栏计数 4 → 3、`note_get` 返回 `not_found`、搜索不命中）；编辑区 Esc 焦点移到工具行当前模式分段且内容不丢；列表 ↑↓ 移动焦点不改变选中；窄窗口 860×760：侧栏 60 + 列表 280 + 编辑器 520、无横向溢出；深浅主题截图；重启后侧栏计数、列表顺序、未命名笔记、Markdown 正文（含追加段落）与预览持久，回收站笔记不出现；今日 / 任务页回归正常 |

### 3.2 截图证据

- [笔记页空态](assets/S3-notes-empty.png)
- [编辑（深色）](assets/S3-notes-edit-dark.png) · [编辑（浅色）](assets/S3-notes-edit-light.png)
- [预览（深色）](assets/S3-notes-preview-dark.png) · [预览（浅色）](assets/S3-notes-preview-light.png)
- [搜索（浅色）](assets/S3-notes-search-light.png)
- [正文超限（浅色）](assets/S3-notes-limit-light.png)
- [保存失败离开保护三选](assets/S3-notes-leave-guard-sheet.png)
- [窄窗口（860×760，预览）](assets/S3-notes-narrow.png)

## 4. 偏差、边界与未验

| 项 | 现状 | 说明 |
| --- | --- | --- |
| 新增 `view_notes` 命令 | 技术方案 9.3 的 IPC 表只列了 `note_get` / `note_search`；S3 增加 `view_notes` 返回默认列表（core `views::notes::live_notes` 过滤 / 排序 + 存储 `list_note_excerpts` + core `excerpt_of`） | 正文仍**不进快照**；列表要同时显示标题、摘录与更新时间（ui-design §7.4 行高 64），所以按同一投影模式增加一个只读命令，口径仍在 core |
| `NoteSearchHit` 位置 | 由 storage 移到 `chronote-core::views::notes`（storage 继续 re-export） | 让契约夹具由 core `tests/contract.rs` 统一产出 / 比对 |
| 外链打开方式 | Rust 命令 `open_external_link` 校验协议后调用 `tauri-plugin-opener`；capability 不新增 opener 权限（前端无直接 opener API） | 权限面比「前端拿 opener 权限」更小；只允许 http / https，且只在用户点击预览链接时发生 |
| 调试钩子 | 仅 `cfg(debug_assertions)` 注册 `debug_set_fail_note_save`、`debug_set_dry_open_external`、`debug_take_opened_external` | 用于真机验证 AC-15 与外链点击（不真的拉起浏览器）；发布构建不含 |
| 选中行为 | 进入笔记页不自动选中第一篇（显示「选择一篇笔记」引导） | 产品 6.5「没有选中笔记时显示简短使用引导」；原型因预置种子数据默认选中 n1。新建 / 打开后选中 |
| 关联条 / 来源返回 / 新建关联任务 | 未做（笔记页暂不显示关联区） | 属 S4；「从任务新建笔记」的标题默认取任务标题、正文为空等语义在 S4 接入 |
| 回收站恢复 / 永久删除界面 | 未做 | S3 仅提供笔记 ⋯ 菜单「移入回收站」（确认面板；只写 `deleted_at`，不删行、不删关联）；恢复 / 永久删除 / 清空在 S6 |
| 搜索防抖 | 每次输入即请求 `note_search`（与任务页搜索一致，本地 SQLite 即时返回，序号丢弃过期响应） | 不另加防抖；如 S8 性能实测需要再调整 |
| Markdown 任务列表样式 | 渲染器按白名单只输出 `<li><input type="checkbox" disabled> …`（无 class）；样式用 `.md li:has(> input[type="checkbox"])` 去掉任务项的列表圆点 | 不改变渲染器白名单输出；WebView2 支持 `:has()`，不支持时仅多一个圆点，不影响内容与安全 |
| 保存失败时继续输入 | 保存请求期间有新输入：成功返回时版本号不是最新 → 保持「未保存」并按 1 秒重新计时；失败且期间有新输入 → 回到「未保存」自动重试；无新输入 → 「保存失败…」 | 与「保存成功前不得显示已保存」一致；真机用调试故障验证了失败 / 重试 / 取消离开 / 放弃二次确认，未逐项断言「saving 期间继续输入」的竞态（逻辑在状态机中，S8 可补竞态用例） |
| 仅键盘细节 | 真机已验：编辑区 Esc 回工具行、列表 ↑↓ 移动焦点、菜单 Esc 回焦、sheet 默认焦点与 Esc 取消、新建后聚焦标题 | 笔记页的 Tab 顺序 / 分段方向键 / 预览链接键盘激活（Enter）未逐项真机断言；S8 仅键盘完整走查复核 |
| 窄窗口真机 | 以 CDP 设备指标模拟 860×760 核对 | 真实拖动缩放留 S8 |
| 测试数据 | 真机测试创建的 `%LOCALAPPDATA%\com.chronote.app` 已删除，无残留 `chronote.exe` | 所有者首次启动仍为空库 |
| 运行环境备注 | 另一会话在并行构建另一项目的 cargo；本轮所有 cargo 命令 `--jobs 2`、串行，构建前等待 cargo 空闲 | 未并行跑任何 cargo 或大型前端构建 |

## 5. 下一片（S4 双向关联）入口

- `chronote-core` 已有 `link`（`visible_notes_for_task`、隐藏关联计数）与 `TaskRow.linked_notes`；`chronote-storage` 已有 `link_add`（幂等 `LinkOutcome::Linked | AlreadyLinked`）、`link_remove`、`create_note_linked` / `create_task_linked`（单事务、故障注入测试），可直接包成 `src-tauri` 命令：`link_add`、`link_remove`、`task_create_linked`、`note_create`（可带 `link_task_id`）。
- S4 待做：任务详情栏「关联笔记」区（列表、隐藏关联提示、关联已有笔记选择器、新建笔记并进入）；笔记页关联条（关联任务胶囊含状态 / 计划日期 / 解除、隐藏关联提示、关联已有任务选择器、新建关联任务弹层）；两个方向「新建并关联」成功后进入目标对象；来源返回（从任务进入笔记 / 从笔记打开任务详情 / 搜索条件暂存与恢复）；AC-18～23、AC-28 相关展示、AC-06 详情未保存与来源返回的衔接。
- 可复用：`FloatLayer` 选择器模式（S2 的安排已有任务选择器与 S4 关联选择器结构相同）、`SheetView`（解除关联确认）、`TaskDetail`、`NoteSessionView` 与 `withNoteGuard`。
## 6. 追加：笔记默认进预览（2026-12-22，所有者要求）

- 规则见 ui-design v0.3 §7.4 / S15，实现见技术方案 §22.4：打开已有笔记默认停在「预览」；新建笔记、任务详情「新建笔记」、正文为空的笔记直接进编辑；历史版本恢复保持当前模式；空正文切到预览显示提示。
- 真机走查（debug 构建 + 临时数据目录 + WebView2 CDP，代码未提交、未发版）**11 / 11**：列表打开有正文的笔记进预览且 Markdown 已渲染（`strong`）；点「编辑」进入编辑；空正文笔记直接进编辑；空正文切预览显示提示；新建笔记进编辑；预览里恢复历史版本仍是预览并显示恢复后的内容；任务详情打开关联笔记进预览且焦点在标题；任务详情「新建笔记」进编辑并聚焦正文；回顾页打开笔记进预览；预览模式下改标题照常自动保存。
- 自动化门：Rust 158 通过 + 2 忽略、前端 69 项、fmt / clippy / 结构守卫 / UI 构建通过。截图未采集；未验：窄窗口（820×560）下的预览布局、release 安装包复测。
- 随 **v0.2.4** 发布（2026-12-22；提交 `90196db`，Release 资产校验 7 / 7，见 `docs/reports/system-tray-2026-12-22.md` §7）。
