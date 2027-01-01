// Rust 命令（IPC）的前端封装（技术方案 9.3）。前端不直接读写数据库或文件系统。

import { invoke } from "@tauri-apps/api/core";
import type {
  AgentConfirmation,
  AgentSettings,
  AgentUiState,
  AutoBackupStatus,
  BackupCounts,
  BackupCreated,
  BackupRestored,
  CaptureSettings,
  DiagnosticsExported,
  EnexImportReport,
  EvernoteCatalog,
  LinkOutcome,
  NewTask,
  Note,
  Notebook,
  NoteExported,
  NoteLinksView,
  NotePreview,
  NoteRevision,
  NoteRevisionSummary,
  NoteSearchHit,
  NoteSummary,
  NotesExported,
  NotesView,
  PlanDay,
  PlanWeek,
  ReviewView,
  SettingsInfo,
  SettingsOpenRequest,
  StartupStatus,
  Task,
  TaskLinksView,
  TaskQuery,
  TasksView,
  ThemePref,
  TodayView,
  TrashView,
  UpdateStatus,
  Workspace,
} from "./contract.ts";

/** Rust 命令 Err 的序列化形状：带代码的结构，前端据此显示文案、不解析字符串。 */
export interface IpcError {
  /** "validation" | "not_found" | "storage" | ... */
  code: string;
  message: string;
  /** 校验错误的字段名："title" | "description" | "body" */
  field?: string;
  rule?: string;
}

/** 把 invoke 的拒绝值归一为 IpcError（命令返回的结构化错误原样保留，其余兜底为 storage）。 */
export function toIpcError(err: unknown): IpcError {
  if (err && typeof err === "object" && "code" in err && "message" in err) {
    const e = err as { code: unknown; message: unknown; field?: unknown; rule?: unknown };
    return {
      code: String(e.code),
      message: String(e.message),
      field: typeof e.field === "string" ? e.field : undefined,
      rule: typeof e.rule === "string" ? e.rule : undefined,
    };
  }
  if (err instanceof Error) return { code: "storage", message: err.message };
  return { code: "storage", message: String(err) };
}

/** 全量摘要：启动时与恢复后调用一次。 */
export function workspaceSnapshot(): Promise<Workspace> {
  return invoke<Workspace>("workspace_snapshot");
}

/** 今日投影：主窗口启动时、写命令成功后与切回今日页时调用。 */
export function viewToday(): Promise<TodayView> {
  return invoke<TodayView>("view_today");
}

/** 任务页投影：筛选条件变化与写命令成功后调用。 */
export function viewTasks(query: TaskQuery): Promise<TasksView> {
  return invoke<TasksView>("view_tasks", { query });
}

/** 计划页日视图投影：日期或视图变化、写命令成功后调用。 */
export function viewPlanDay(date: string): Promise<PlanDay> {
  return invoke<PlanDay>("view_plan_day", { date });
}

/** 计划页周视图投影：日期或视图变化、写命令成功后调用。 */
export function viewPlanWeek(date: string): Promise<PlanWeek> {
  return invoke<PlanWeek>("view_plan_week", { date });
}

/** 回顾投影：一段连续自然日 [from, to] 的三个列表与摘要（口径在 core）。 */
export function viewReview(from: string, to: string): Promise<ReviewView> {
  return invoke<ReviewView>("view_review", { from, to });
}

/** 新建任务（返回受影响对象的最新全量字段）。 */
export function taskCreate(input: NewTask): Promise<Task> {
  return invoke<Task>("task_create", { input });
}

/** 改任务标题与描述（详情显式保存）。 */
export function taskUpdate(id: string, title: string, description: string): Promise<Task> {
  return invoke<Task>("task_update", { id, title, description });
}

/** 完成（done = true）或重新打开（done = false）。 */
export function taskSetStatus(id: string, done: boolean): Promise<Task> {
  return invoke<Task>("task_set_status", { id, done });
}

/** 改期（date = "YYYY-MM-DD"）或取消安排（date = null）。 */
export function taskSetDate(id: string, date: string | null): Promise<Task> {
  return invoke<Task>("task_set_date", { id, date });
}

/** 移入回收站。 */
export function taskTrash(id: string): Promise<Task> {
  return invoke<Task>("task_trash", { id });
}

/** 笔记页默认列表：未在回收站的笔记，更新时间倒序（含正文摘录）。 */
export function viewNotes(): Promise<NotesView> {
  return invoke<NotesView>("view_notes");
}

/** 读取笔记全文（含正文）；不存在或已移入回收站返回 not_found。 */
export function noteGet(id: string): Promise<Note> {
  return invoke<Note>("note_get", { id });
}

/** 搜索笔记（标题 + 正文；查询去首尾空白，ASCII 大小写不敏感）；只读。 */
export function noteSearch(query: string): Promise<NoteSearchHit[]> {
  return invoke<NoteSearchHit[]>("note_search", { query });
}

/** 新建笔记（空标题 / 空正文合法）；带 linkTaskId 时为“从任务新建笔记并关联”（单事务，7.2）。
 * `notebookId` 是目标笔记本（§31）：缺省 / 为空时进默认笔记本。 */
export function noteCreate(
  title: string,
  body: string,
  linkTaskId: string | null = null,
  notebookId: string | null = null,
): Promise<Note> {
  return invoke<Note>("note_create", { title, body, linkTaskId, notebookId });
}

// ---------- 笔记本与标签（§31）：移动与改名不动 updated_at ----------

/** 新建笔记本；同名（去首尾空白后）返回 validation 错误。 */
export function notebookCreate(name: string): Promise<Notebook> {
  return invoke<Notebook>("notebook_create", { name });
}

/** 重命名笔记本；同名冲突返回 validation 错误。 */
export function notebookRename(id: string, name: string): Promise<void> {
  return invoke<void>("notebook_rename", { id, name });
}

/** 删除笔记本：里面的笔记（含回收站里的）全部移入默认笔记本；返回移入的条数。 */
export function notebookDelete(id: string): Promise<number> {
  return invoke<number>("notebook_delete", { id });
}

/** 把笔记移到另一个笔记本（不动 updated_at）。 */
export function noteMove(noteId: string, notebookId: string): Promise<NoteSummary> {
  return invoke<NoteSummary>("note_move", { noteId, notebookId });
}

/** 整组替换一篇笔记的标签（不存在的就地创建）；返回最终标签名。 */
export function noteTagsSet(noteId: string, tags: string[]): Promise<string[]> {
  return invoke<string[]>("note_tags_set", { noteId, tags });
}

/** 重命名标签：所有贴着它的笔记跟着变。 */
export function tagRename(id: string, name: string): Promise<void> {
  return invoke<void>("tag_rename", { id, name });
}

/** 删除标签：把它从所有笔记上摘除，不动笔记本身。 */
export function tagDelete(id: string): Promise<void> {
  return invoke<void>("tag_delete", { id });
}

/** 任务详情的「关联笔记」区：可见关联笔记 + 回收站隐藏计数（口径在 core）。 */
export function viewTaskLinks(taskId: string): Promise<TaskLinksView> {
  return invoke<TaskLinksView>("view_task_links", { taskId });
}

/** 笔记关联条：可见关联任务 + 回收站隐藏计数（口径在 core）；§33 起另带反向链接与未链接提及。 */
export function viewNoteLinks(noteId: string): Promise<NoteLinksView> {
  return invoke<NoteLinksView>("view_note_links", { noteId });
}

/** 把来源笔记正文里第一处指向目标笔记的提及（《标题》优先）改成 Markdown 链接（§33）。 */
export function noteLinkAdd(noteId: string, targetId: string): Promise<boolean> {
  return invoke<boolean>("note_link_add", { noteId, targetId });
}

/** 解除一条笔记链接：正文里还原成链接文字（§33）。 */
export function noteLinkRemove(linkId: string): Promise<boolean> {
  return invoke<boolean>("note_link_remove", { linkId });
}

/** 已保存的搜索（§33）：读 meta.saved_searches 的 JSON 文本。 */
export function savedSearchesGet(): Promise<string> {
  return invoke<string>("saved_searches_get");
}

/** 保存已保存的搜索：整个 JSON 数组替换写入 meta.saved_searches（§33）。 */
export function savedSearchesSet(json: string): Promise<void> {
  return invoke<void>("saved_searches_set", { json });
}

/** 关联已有对象（幂等：已关联返回 already_linked，不报错）。 */
export function linkAdd(taskId: string, noteId: string): Promise<LinkOutcome> {
  return invoke<LinkOutcome>("link_add", { taskId, noteId });
}

/** 解除关联（只删关系行，不删对象、不改正文）；返回是否真的删掉了一条关系。 */
export function linkRemove(taskId: string, noteId: string): Promise<boolean> {
  return invoke<boolean>("link_remove", { taskId, noteId });
}

/** 从笔记新建任务并关联（计划日期可选，缺省无日期；单事务，7.3）。 */
export function taskCreateLinked(noteId: string, title: string, plannedDate: string | null): Promise<Task> {
  return invoke<Task>("task_create_linked", { noteId, title, plannedDate });
}

/** 保存笔记标题与正文（自动保存）；内容未变时不写库、不动 updated_at。 */
export function noteUpdate(id: string, title: string, body: string): Promise<Note> {
  return invoke<Note>("note_update", { id, title, body });
}

/** 笔记历史版本摘要列表（按时间倒序，不含正文） */
export function noteRevisions(noteId: string): Promise<NoteRevisionSummary[]> {
  return invoke<NoteRevisionSummary[]>("note_revisions", { noteId });
}

/** 读取某个历史版本的完整标题与正文 */
export function noteRevisionGet(noteId: string, revisionId: string): Promise<NoteRevision> {
  return invoke<NoteRevision>("note_revision_get", { noteId, revisionId });
}

/** 把笔记恢复到历史版本；恢复前的当前内容自动记为新的历史版本 */
export function noteRevisionRestore(noteId: string, revisionId: string): Promise<Note> {
  return invoke<Note>("note_revision_restore", { noteId, revisionId });
}

/** 笔记移入回收站。 */
export function noteTrash(id: string): Promise<NoteSummary> {
  return invoke<NoteSummary>("note_trash", { id });
}

/** 把 Markdown 原文渲染为受限安全 HTML（后端白名单渲染，单一安全边界），并带回被降级内容的说明。 */
export function notePreview(markdown: string): Promise<NotePreview> {
  return invoke<NotePreview>("note_preview", { markdown });
}

// ---------- 回收站与设置窗口（S6） ----------

/** 数据目录、库结构版本、主题偏好与最近一次备份成功时间。 */
export function settingsGet(): Promise<SettingsInfo> {
  return invoke<SettingsInfo>("settings_get");
}

/** 保存主题偏好（system / light / dark）并广播到所有窗口。 */
export function themeSet(theme: ThemePref): Promise<ThemePref> {
  return invoke<ThemePref>("theme_set", { theme });
}

/** 保存「关闭主窗口时收进托盘」并广播 `tray-close-changed`（主窗口据此决定关闭是隐藏还是销毁）。 */
export function trayCloseSet(enabled: boolean): Promise<boolean> {
  return invoke<boolean>("tray_close_set", { enabled });
}

/** 保存主窗口位置 / 大小 / 最大化状态到 meta（技术方案 §34）：隐藏或销毁窗口前调用。 */
export function windowGeometrySave(): Promise<void> {
  return invoke<void>("window_geometry_save");
}

/** 保存笔记页布局（技术方案 §34）：侧栏开合与笔记本栏宽度；只传要改的那一项（另一项传 null）。 */
export function notesLayoutSet(railOpen: boolean | null, railWidth: number | null): Promise<void> {
  return invoke<void>("notes_layout_set", { railOpen, railWidth });
}

// 托盘右键菜单窗口（TrayMenuApp）与应用壳的往来：就绪、选中、关闭、按内容报告高度（逻辑像素）。
export function trayMenuReady(): Promise<void> {
  return invoke<void>("tray_menu_ready");
}

export function trayMenuSelect(id: string): Promise<void> {
  return invoke<void>("tray_menu_select", { id });
}

export function trayMenuClose(): Promise<void> {
  return invoke<void>("tray_menu_close");
}

export function trayMenuResize(height: number): Promise<void> {
  return invoke<void>("tray_menu_resize", { height });
}

/** 设置窗口启动后取走待处理的打开请求（取后清空）。 */
export function settingsTakeOpen(): Promise<SettingsOpenRequest> {
  return invoke<SettingsOpenRequest>("settings_take_open");
}

/** 打开 / 唤起设置独立窗口；可指定分区与回收站对象类型。 */
export function openSettings(view: string | null = null, trashKind: string | null = null): Promise<void> {
  return invoke<void>("open_settings", { view, trashKind });
}

/** 回收站视图：任务 / 笔记分别按删除时间倒序。 */
export function viewTrash(): Promise<TrashView> {
  return invoke<TrashView>("view_trash");
}

/** 从回收站恢复任务。 */
export function taskRestore(id: string): Promise<Task> {
  return invoke<Task>("task_restore", { id });
}

/** 永久删除回收站里的任务（只删该任务及其关联）。 */
export function taskPurge(id: string): Promise<void> {
  return invoke<void>("task_purge", { id });
}

/** 从回收站恢复笔记。 */
export function noteRestore(id: string): Promise<NoteSummary> {
  return invoke<NoteSummary>("note_restore", { id });
}

/** 永久删除回收站里的笔记（只删该笔记及其关联）。 */
export function notePurge(id: string): Promise<void> {
  return invoke<void>("note_purge", { id });
}

// ---------- 备份与恢复（S7） ----------

/** 完整备份到指定路径（后端写临时文件 + 同步 + 改名；失败不更新最近备份时间）。 */
export function backupCreate(path: string): Promise<BackupCreated> {
  return invoke<BackupCreated>("backup_create", { path });
}

/** 检查备份文件（格式 / 版本 / 校验和 / 字段 / 关联完整性）；只读。 */
export function backupInspect(path: string): Promise<BackupCounts> {
  return invoke<BackupCounts>("backup_inspect", { path });
}

/** 从备份恢复（先生成恢复前备份再整体替换；恢复向导的空库恢复跳过恢复前备份）。 */
export function backupRestore(path: string, skipPreRestore = false): Promise<BackupRestored> {
  return invoke<BackupRestored>("backup_restore", { path, skipPreRestore });
}

/** 启动状态：是否需要进入「数据无法正常打开」恢复向导。 */
export function startupStatus(): Promise<StartupStatus> {
  return invoke<StartupStatus>("startup_status");
}

/** 请主窗口完成待保存编辑（flushOrAsk）；返回是否允许继续备份 / 恢复。 */
export function flushMain(): Promise<boolean> {
  return invoke<boolean>("flush_main");
}

/** 主窗口回应 flush-request。 */
export function flushRespond(requestId: number, allowed: boolean): Promise<void> {
  return invoke<void>("flush_respond", { requestId, allowed });
}

/** 主窗口需要用户处理未保存修改时，把它带到前台。 */
export function focusMainWindow(): Promise<void> {
  return invoke<void>("focus_main_window");
}

/** 打开预览里的外链（后端校验只允许 http / https，交给系统浏览器）。 */
export function openExternalLink(url: string): Promise<void> {
  return invoke<void>("open_external_link", { url });
}

/** 设置窗口 · 助手分区：模型配置与本地 MCP 状态（API Key 不回显明文）。 */
export function agentSettingsGet(): Promise<AgentSettings> {
  return invoke<AgentSettings>("agent_settings_get");
}

/** 保存模型配置；apiKey 为 null 表示不修改已保存的 Key；clearApiKey 为 true 时清除已保存的 Key；
 * contextWindow 传当前输入框内容（空串 = 清除上下文窗口设置）。 */
export function agentSettingsSet(
  provider: string,
  baseUrl: string,
  model: string,
  apiKey: string | null,
  clearApiKey: boolean,
  contextWindow: string,
): Promise<AgentSettings> {
  return invoke<AgentSettings>("agent_settings_set", {
    provider,
    baseUrl,
    model,
    apiKey,
    clearApiKey,
    contextWindow,
  });
}

/** 助手页初始 / 刷新状态（含对话记录与待确认项）。 */
export function agentGetState(): Promise<AgentUiState> {
  return invoke<AgentUiState>("agent_get_state");
}

/** 清空当前助手的对话与模型上下文。 */
export function agentClearSession(): Promise<AgentUiState> {
  return invoke<AgentUiState>("agent_clear_session");
}

/** 请求停止当前回合（进程没在运行时是 no-op）。 */
export function agentStop(): Promise<void> {
  return invoke<void>("agent_stop");
}

/** 重新生成本回合：删掉最后一轮对话，把同一段用户消息重跑一遍。 */
export function agentRegenerate(): Promise<AgentUiState> {
  return invoke<AgentUiState>("agent_regenerate");
}

/** 把当前对话导出为 Markdown；返回写出的路径。 */
export function agentExportConversation(path: string): Promise<string> {
  return invoke<string>("agent_export_conversation", { path });
}

/** 新建一个助手会话并切过去（第四批 §27）。 */
export function agentSessionNew(): Promise<AgentUiState> {
  return invoke<AgentUiState>("agent_session_new");
}

/** 切换当前助手会话（第四批 §27）。 */
export function agentSessionSwitch(sessionId: string): Promise<AgentUiState> {
  return invoke<AgentUiState>("agent_session_switch", { sessionId });
}

/** 删除一个助手会话（第四批 §27）；删的是当前会话时指针移到第一个剩余会话。 */
export function agentSessionDelete(sessionId: string): Promise<AgentUiState> {
  return invoke<AgentUiState>("agent_session_delete", { sessionId });
}

/** 发送一条用户消息；后端完成模型调用与工具循环后返回最新状态（高危操作会先弹确认卡片）。 */
export function agentSendMessage(text: string): Promise<AgentUiState> {
  return invoke<AgentUiState>("agent_send_message", { text });
}

/** 回应高风险操作确认：允许 / 拒绝。 */
export function agentResolveConfirmation(id: string, approved: boolean): Promise<void> {
  return invoke<void>("agent_resolve_confirmation", { id, approved });
}

/** 重新读取等待中的确认卡片（窗口启动时补取）。 */
export function agentPendingConfirmations(): Promise<AgentConfirmation[]> {
  return invoke<AgentConfirmation[]>("agent_pending_confirmations");
}

/** 用已保存的模型配置发送一次最小请求，验证连通性。 */
export function agentTestConnection(): Promise<string> {
  return invoke<string>("agent_test_connection");
}

/** 启用 / 停用本地 MCP 接入（仅监听 127.0.0.1；启用时按 port 监听并写入桥配置文件）。 */
export function mcpConfigSet(enabled: boolean, port: number): Promise<AgentSettings> {
  return invoke<AgentSettings>("mcp_config_set", { enabled, port });
}

/** 重新生成本机 MCP Token（已启用时用新 Token 重启服务）。 */
export function mcpRegenerateToken(): Promise<AgentSettings> {
  return invoke<AgentSettings>("mcp_regenerate_token");
}

/** 开关内置助手的联网搜索 / 网页读取与本机浏览器工具（关闭浏览器工具会立即关闭助手启动的浏览器）。 */
export function agentToolsSet(webEnabled: boolean, browserEnabled: boolean): Promise<AgentSettings> {
  return invoke<AgentSettings>("agent_tools_set", { webEnabled, browserEnabled });
}

/** 读取当前在线升级状态。 */
export function updatesGetStatus(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("updates_get_status");
}

/** 手动检查更新：发现新版本会自动下载、校验签名并安装（安装前协调主窗口保存）。 */
export function updatesCheck(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("updates_check");
}

/** 在系统浏览器里打开发布页面（更新失败时手动下载安装包 / 回滚旧版本；地址只在 Rust 侧）。 */
export function updatesOpenReleasesPage(): Promise<void> {
  return invoke<void>("updates_open_releases_page");
}

// ---------- 本地快照、诊断信息、页面日志（技术方案 §25） ----------

/** 本地快照的状态：开关、最近快照日期、目录、现有文件、最近一次错误。 */
export function autoBackupStatusGet(): Promise<AutoBackupStatus> {
  return invoke<AutoBackupStatus>("auto_backup_status_get");
}

/** 保存「每天自动创建本地快照」开关；打开时顺手检查今天该不该做一份。 */
export function autoBackupEnabledSet(enabled: boolean): Promise<AutoBackupStatus> {
  return invoke<AutoBackupStatus>("auto_backup_enabled_set", { enabled });
}

/** 立即创建一份本地快照。 */
export function autoBackupRunNow(): Promise<AutoBackupStatus> {
  return invoke<AutoBackupStatus>("auto_backup_run_now");
}

/** 把诊断信息写到指定位置（不上传；不含 API Key、令牌与任务 / 笔记内容）。 */
export function diagnosticsExport(path: string): Promise<DiagnosticsExported> {
  return invoke<DiagnosticsExported>("diagnostics_export", { path });
}

/** 把页面的未捕获错误交给应用日志（只是一次 IPC，界面仍然零网络）。 */
export function clientLog(level: "info" | "warn" | "error", message: string): Promise<void> {
  return invoke<void>("client_log", { level, message });
}

// ---------- Markdown 导出（技术方案 §26.3） ----------

/** 把一篇笔记写成 Markdown 文件（位置由保存对话框选定；只写这个位置，不上传）。 */
export function noteExportMarkdown(noteId: string, path: string): Promise<NoteExported> {
  return invoke<NoteExported>("note_export_markdown", { noteId, path });
}

/** 把全部笔记各写成一个 .md 文件到指定文件夹（已有的文件不覆盖）。 */
export function notesExportAll(dir: string): Promise<NotesExported> {
  return invoke<NotesExported>("notes_export_all", { dir });
}

// ---------- 印象笔记导入（技术方案 §29） ----------

/** 解析所选的印象笔记导出文件（.enex）并导入其中的笔记；`dryRun` 只解析、数出会导入多少条，不写库。 */
export function notesImportEnex(paths: string[], dryRun: boolean): Promise<EnexImportReport> {
  return invoke<EnexImportReport>("notes_import_enex", { paths, dryRun });
}

/** 让主窗口切到某个页面并叫到前台（导入完成后的「去笔记页看看」）。 */
export function gotoPage(page: "today" | "tasks" | "plan" | "notes" | "review" | "agent"): Promise<void> {
  return invoke<void>("goto_page", { page });
}

// ---------- 从印象笔记账号导入（技术方案 §30） ----------

/** 用开发者 Token 连接印象笔记，读取笔记本清单与条数（只读；Token 不保存）。 */
export function evernoteNotebooks(token: string): Promise<EvernoteCatalog> {
  return invoke<EvernoteCatalog>("evernote_notebooks", { token });
}

/** 从印象笔记账号导入所选笔记本里的笔记（只读；中途出错什么都不写）。进度经 evernote-import-progress 事件推送。 */
export function notesImportEvernote(token: string, notebooks: string[]): Promise<EnexImportReport> {
  return invoke<EnexImportReport>("notes_import_evernote", { token, notebooks });
}

// ---------- 快速捕获（技术方案 §26.2） ----------

/** 读取快速捕获的开关、热键与它此刻的实际状态。 */
export function captureSettingsGet(): Promise<CaptureSettings> {
  return invoke<CaptureSettings>("capture_settings_get");
}

/** 保存开关与热键；后端立即注销旧的、注册新的，并返回实际状态。 */
export function captureSettingsSet(enabled: boolean, hotkey: string): Promise<CaptureSettings> {
  return invoke<CaptureSettings>("capture_settings_set", { enabled, hotkey });
}

/** 显示快速捕获窗（命令面板与设置里的「试一下」调用；打开与热键走同一条路径）。 */
export function captureOpen(): Promise<void> {
  return invoke<void>("capture_open");
}

/** 收起快速捕获窗（页面在提交成功、按 Esc，或输入框为空时失焦后调用）。 */
export function captureHide(): Promise<void> {
  return invoke<void>("capture_hide");
}

/** 页面加载完成后告诉应用壳：此后显示不会露出空白（首次创建窗口时由它补上显示）。 */
export function captureReady(): Promise<void> {
  return invoke<void>("capture_ready");
}
