// IPC 契约类型的手工镜像（技术方案 9.3）。
// Rust 侧 chronote-core 的 serde 类型是唯一来源；一致性由 fixtures/contract/*.json 与
// tests/unit/contract.test.mjs 守住：改了 Rust 类型就更新夹具，再同步这里。

export type TaskStatus = "todo" | "done";
export type TaskStatusFilter = "todo" | "all" | "done";

/** 任务（全量字段；快照与写命令返回的受影响对象） */
export interface Task {
  id: string;
  title: string;
  description: string;
  status: TaskStatus;
  /** 本地日历日期 YYYY-MM-DD；无计划日期为 null */
  planned_date: string | null;
  /** UTC RFC 3339（毫秒精度、Z 结尾）；未完成为 null */
  completed_at: string | null;
  created_at: string;
  updated_at: string;
  /** 非空 = 已移入回收站 */
  deleted_at: string | null;
}

/** 任务列表行：今日、任务页、计划、回顾共用（4.3：不含描述） */
export interface TaskRow {
  id: string;
  title: string;
  status: TaskStatus;
  planned_date: string | null;
  completed_at: string | null;
  created_at: string;
  updated_at: string;
  /** 可见关联笔记数量（不含回收站内的笔记） */
  linked_notes: number;
}

/** 笔记摘要（不含正文；快照、列表、搜索用） */
export interface NoteSummary {
  id: string;
  title: string;
  /** 所属笔记本 id；空（JSON 里缺省）= 默认笔记本的旧备份语义，界面按快照的 notebooks 解析 */
  notebook_id?: string;
  /** 标签名，按名字排序；空（JSON 里缺省）= 没有标签 */
  tags?: string[];
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
}

/** 笔记全文（含正文；按需经 note_get 加载，不进快照） */
export interface Note {
  id: string;
  title: string;
  /** Markdown 原文；最多 100,000 标量；原样保存 */
  body: string;
  /** 所属笔记本 id；空（JSON 里缺省）= 默认笔记本的旧备份语义 */
  notebook_id?: string;
  /** 标签名，按名字排序；空（JSON 里缺省）= 没有标签 */
  tags?: string[];
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
}

/** 笔记本全文（notebook_create 返回用） */
export interface Notebook {
  id: string;
  name: string;
  created_at: string;
}

/** 笔记本摘要（快照用）：notes 是其中未进回收站的笔记条数；按名字排序 */
export interface NotebookSummary {
  id: string;
  name: string;
  notes: number;
}

/** 标签摘要（快照用）：notes 是贴着它的未回收笔记条数；按名字排序 */
export interface TagSummary {
  id: string;
  name: string;
  notes: number;
}

/** 笔记的历史版本（某一时刻保存过的标题与正文；当前内容在 `Note` 里，不重复保存） */
export interface NoteRevision {
  id: string;
  note_id: string;
  title: string;
  body: string;
  /** 这一版当时写入的时间（UTC RFC 3339 毫秒精度 Z 结尾） */
  created_at: string;
}

/** 历史版本摘要（列表用，不含完整正文） */
export interface NoteRevisionSummary {
  id: string;
  note_id: string;
  title: string;
  created_at: string;
  /** 正文摘录：空白折叠、最多 40 标量、截断加省略号；空正文为空串 */
  excerpt: string;
  /** 正文长度（Unicode 标量） */
  chars: number;
}

/** 笔记列表行（P-04）：摘要字段 + 正文摘录（不含完整正文） */
export interface NoteListRow {
  id: string;
  title: string;
  /** 所属笔记本 id；空（JSON 里缺省）= 默认笔记本的旧备份语义 */
  notebook_id?: string;
  /** 标签名，按名字排序；空（JSON 里缺省）= 没有标签 */
  tags?: string[];
  created_at: string;
  updated_at: string;
  /** 正文摘录：空白折叠、最多 40 标量、截断加省略号；空正文为空串 */
  excerpt: string;
}

/** 笔记页默认列表：未在回收站、更新时间倒序 */
export interface NotesView {
  rows: NoteListRow[];
}

/** 笔记搜索结果：摘要 + 正文片段 */
export interface NoteSearchHit {
  note: NoteSummary;
  snippet: string;
}

/** 任务 ↔ 笔记关联 */
export interface Link {
  task_id: string;
  note_id: string;
  created_at: string;
}

/** 关联操作结果：新建了关系，或这一对本来就已经关联（5.3-4：不报错、仍只有一条） */
export type LinkOutcome = "linked" | "already_linked";

/** 任务详情的「关联笔记」区（4.8）：可见关联笔记（更新时间倒序）+ 回收站隐藏计数 */
export interface TaskLinksView {
  notes: NoteSummary[];
  hidden_notes: number;
}

/** 反向链接面板里的一行（§33）：链到这篇的另一篇笔记；broken = 来源笔记在回收站（或已找不到） */
export interface LinkedNote {
  /** note_links 行 id（解除链接时用） */
  link_id: string;
  /** 来源笔记 id（链到这篇的那篇） */
  note_id: string;
  /** 锚（`h=…` / `t=…`；无锚为空串） */
  anchor: string;
  broken: boolean;
}

/** 未链接提及的种类（§33）：裸标题出现 / 《标题》书名号引用 */
export type MentionKind = "title" | "bracketed";

/** 未链接提及（§33）：另一篇笔记正文里出现了这篇的标题、但没建链接 */
export interface NoteMention {
  note_id: string;
  kind: MentionKind;
  /** 命中处前后一小段原文（【】包住命中） */
  excerpt: string;
}

/** 笔记关联条（4.8 + §33）：可见关联任务（未完成在前、已完成在后）+ 回收站隐藏计数；
 *  笔记互链两组（反向链接 / 未链接提及）为空时后端不序列化这两个字段 */
export interface NoteLinksView {
  tasks: Task[];
  hidden_tasks: number;
  /** 链接到这篇的笔记（来自 note_links 索引，§33） */
  note_links?: LinkedNote[];
  /** 提到了这篇但还没链接的笔记（待整理清单，§33） */
  mentions?: NoteMention[];
}

/** 内存快照（全部任务全列、笔记摘要、全部关联，含回收站对象；笔记本 / 标签含活笔记计数） */
export interface Workspace {
  tasks: Task[];
  notes: NoteSummary[];
  links: Link[];
  /** 笔记本（按名字排序；JSON 里为空时缺省） */
  notebooks?: NotebookSummary[];
  /** 标签（按名字排序；JSON 里为空时缺省） */
  tags?: TagSummary[];
}

/** 今日投影（P-01，技术方案 4.2）：三组互斥，均排除回收站对象 */
export interface TodayView {
  /** 今天（本地日期）YYYY-MM-DD */
  date: string;
  /** 今日待办：未完成且计划日期 = 今天 */
  due: TaskRow[];
  /** 待续任务：未完成且计划日期 < 今天 */
  carried: TaskRow[];
  /** 今日已完成：已完成且完成时间的本地日期 = 今天 */
  done: TaskRow[];
}

/** 任务页筛选条件（4.3）：状态 × 未安排 × 标题搜索，取交集 */
export interface TaskQuery {
  status: TaskStatusFilter;
  unscheduled: boolean;
  search: string;
}

/** 任务页投影（P-02） */
export interface TasksView {
  /** 全部未在回收站任务里：未完成数、已完成数（与筛选无关） */
  open_count: number;
  done_count: number;
  /** 满足筛选的任务行；未完成在前、已完成在后，各自按默认顺序 */
  rows: TaskRow[];
}

/** 新建任务的输入（只要求标题；描述与计划日期可省） */
export interface NewTask {
  title: string;
  description: string;
  planned_date: string | null;
}

/** 计划页日视图投影（P-03，4.4）：计划日期 = date 的未在回收站任务，分未完成 / 已完成 */
export interface PlanDay {
  /** YYYY-MM-DD */
  date: string;
  open: TaskRow[];
  done: TaskRow[];
}

/** 主题偏好：跟随系统（默认）/ 浅色 / 深色 */
export type ThemePref = "system" | "light" | "dark";

/** 设置窗口的数据管理 / 外观 / 常规 / 关于所需信息（应用壳命令 settings_get） */
export interface SettingsInfo {
  theme: ThemePref;
  /** 数据目录完整路径 */
  data_dir: string;
  schema_version: string;
  /** 最近一次完整备份成功时间（UTC RFC 3339）；尚未备份为 null */
  last_backup_at: string | null;
  app_version: string;
  /** 关闭主窗口时收进系统托盘（默认开；技术方案 §23）。关掉后点关闭即退出应用 */
  close_to_tray: boolean;
  /** 笔记页侧栏（笔记本 / 标签栏）开合记忆（技术方案 §34）；null = 从未设置，按窗口宽度默认 */
  notes_rail_open: boolean | null;
  /** 笔记本栏宽度记忆（技术方案 §34）；null = 从未设置，用默认 190 */
  notes_rail_width: number | null;
}

/**
 * 托盘菜单动作：应用壳 `tray.rs` 经 `tray-action` 事件送达主窗口。
 * `page` 与 `PageId` 的取值一致；载荷进入 App 前先经 `parseTrayAction` 校验并规范化。
 */
export type TrayAction =
  | { action: "quick-add" }
  | { action: "goto"; page: "today" | "tasks" | "plan" | "notes" | "review" | "agent" }
  | { action: "quit" };

/** 打开设置窗口的请求（窗口已存在时经 settings-open 事件送达） */
export interface SettingsOpenRequest {
  view: string | null;
  trash_kind: string | null;
}

/** 回收站任务行（技术方案 6）：按删除时间倒序 */
export interface TrashTaskRow {
  id: string;
  title: string;
  deleted_at: string;
}

/** 回收站笔记行：空标题显示「未命名笔记」 */
export interface TrashNoteRow {
  id: string;
  title: string;
  deleted_at: string;
}

/** 回收站视图（P-06 回收站） */
export interface TrashView {
  tasks: TrashTaskRow[];
  notes: TrashNoteRow[];
}

/** 回顾摘要三数字（= 三个列表条数；按当前记录统计） */
export interface ReviewSummary {
  completed_tasks: number;
  created_notes: number;
  pending_plans: number;
}

/** 回顾投影（P-05，4.5）：一段连续自然日 [from, to] 的三个列表与三个摘要数字 */
export interface ReviewView {
  /** YYYY-MM-DD */
  from: string;
  to: string;
  /** 范围内完成、当前仍为已完成且未在回收站的任务；按完成日期倒序、组内完成时间倒序 */
  completed_tasks: TaskRow[];
  /** 范围内创建且未在回收站的笔记；创建时间倒序（范围内修改旧笔记不计入） */
  created_notes: NoteSummary[];
  /** 未完成且计划日期在范围内的任务；计划日期升序 */
  pending_plans: TaskRow[];
  summary: ReviewSummary;
}

/** 计划页周视图投影（P-03）：anchor 所在自然周（周一至周日），days 恒为 7 天 */
export interface PlanWeek {
  /** 周一 YYYY-MM-DD */
  start: string;
  /** 周日 YYYY-MM-DD */
  end: string;
  days: PlanDay[];
}

/** 备份记录数量（备份文件 counts、检查结果与恢复完成提示共用） */
export interface BackupCounts {
  tasks: number;
  notes: number;
  links: number;
  trashed_tasks: number;
  trashed_notes: number;
  /** 笔记历史版本数量（v0.2.2 起；读取旧备份时后端补 0） */
  note_revisions: number;
  /** 笔记本数量（备份 v3 起；读取旧备份时后端补 0） */
  notebooks: number;
  /** 标签数量（备份 v3 起） */
  tags: number;
  /** 笔记 ↔ 标签关系数量（备份 v3 起） */
  note_tags: number;
  /** 笔记 ↔ 笔记链接数量（备份 v4 起，§33） */
  note_links: number;
}

/** 完整备份成功的结果 */
export interface BackupCreated {
  /** 备份文件完整路径 */
  path: string;
  /** 完成时间（UTC RFC 3339 毫秒精度） */
  created_at: string;
  counts: BackupCounts;
}

/** 从备份恢复成功的结果 */
export interface BackupRestored {
  /** 恢复前备份的保存路径；数据无法打开后的恢复向导（空库）跳过时为 null */
  pre_restore_backup_path: string | null;
  restored_at: string;
  counts: BackupCounts;
}

/** 启动状态：数据无法打开时进入恢复向导（原文件已改名保留在原处） */
export interface StartupStatus {
  recovery_required: boolean;
  quarantined_files: string[];
}

/** Agent 模型提供方：OpenAI 兼容（Chat Completions）/ Anthropic（Messages） */
export type AgentProvider = "openai" | "anthropic";

/** 设置窗口 · 助手分区：模型配置与本地 MCP 接入状态（API Key 只返回是否已保存与尾号提示） */
export interface AgentSettings {
  provider: AgentProvider;
  base_url: string;
  default_base_url: string;
  model: string;
  default_model: string;
  has_api_key: boolean;
  api_key_hint: string | null;
  configured: boolean;
  mcp_enabled: boolean;
  mcp_running: boolean;
  mcp_port: number;
  mcp_token: string;
  /** 本地 MCP 端点（仅本机回环地址） */
  mcp_url: string;
  /** 当前应用可执行文件路径（stdio 桥配置用） */
  bridge_exe: string;
  /** 复制给只支持命令的 MCP 客户端的启动命令 */
  bridge_command: string;
  /** 联网搜索与网页读取工具（S13，默认开启） */
  web_enabled: boolean;
  /** 本机浏览器操作工具（S13，默认开启） */
  browser_enabled: boolean;
  /** 自定义模型的上下文窗口（tokens，第四批 §27）；null = 未设置（长对话不自动压缩） */
  context_window: number | null;
  /** 常用模型预设（第四批 §27）：点一下填 Base URL 与示例模型名；URL 由壳侧下发 */
  presets: AgentPreset[];
  /** 检测到的本机浏览器名称（Microsoft Edge / Google Chrome）；未检测到为 null */
  browser_available: string | null;
}

/** 常用模型预设（第四批 §27） */
export interface AgentPreset {
  id: string;
  name: string;
  base_url: string;
  model: string;
}

/** 工具行的执行明细（第四批 §27）：完整参数与结果，随会话持久化，历史回合也能展开 */
export interface AgentToolDetail {
  name: string;
  args: unknown;
  /** 结果文本（成功为 JSON 紧凑串，失败为错误信息），截到 8 KiB */
  result: string;
  ok: boolean;
}

/** 内置助手对话里的一条展示消息 */
export interface AgentDisplayMessage {
  id: string;
  /** user / assistant / tool / error */
  role: "user" | "assistant" | "tool" | "error";
  text: string;
  tool_name?: string | null;
  detail?: AgentToolDetail | null;
  created_at: string;
}

/** 高风险操作确认卡片（内置助手与本地 MCP 共用）：允许后才执行移入回收站 / 永久删除 */
export interface AgentConfirmation {
  id: string;
  /** assistant（内置助手）或 mcp（本地 MCP 客户端） */
  source: string;
  tool: string;
  title: string;
  detail: string;
  created_at: string;
}

/** 助手会话列表的摘要（第四批 §27，不含消息） */
export interface AgentSessionSummary {
  id: string;
  /** 本会话第一条用户消息的前 20 个字符 */
  title: string;
  created_at: string;
  updated_at: string;
  message_count: number;
}

/** 助手页状态 */
export interface AgentUiState {
  configured: boolean;
  provider: string;
  model: string;
  messages: AgentDisplayMessage[];
  /** 展示记录被裁剪过：较早的消息不再显示（第四批 §27） */
  display_truncated: boolean;
  /** 全部会话（第四批 §27），最近用过的在前（排序在后端定） */
  sessions: AgentSessionSummary[];
  active_session: string;
  pending: AgentConfirmation[];
}

/** 在线升级状态（设置·更新 / 主窗口进度提示共用；前端经事件 update-status 与命令读取） */
export interface UpdateStatus {
  current_version: string;
  auto_update: boolean;
  /** idle | checking | up_to_date | available | downloading | installing | error */
  state: string;
  available_version: string | null;
  notes: string | null;
  downloaded_bytes: number;
  total_bytes: number | null;
  /** 0..1；总大小未知时为 null */
  progress: number | null;
  message: string;
  last_checked_at: string | null;
  last_error: string | null;
  /** 本次检查 / 安装是否由用户手动触发（自动检查失败不弹主窗口错误提示） */
  manual: boolean;
}

/** 笔记预览的渲染结果（命令 note_preview）：受限 HTML + 原文里被降级的内容说明 */
export interface NotePreview {
  html: string;
  /** 可直接显示的中文说明（图片 / 原始 HTML）；没有降级内容时为空 */
  notices: string[];
}

/** 本地快照（技术方案 §25.2）的状态；Rust 侧在 auto_backup.rs */
export interface AutoBackupStatus {
  enabled: boolean;
  /** 最近一次快照的本地日期 YYYY-MM-DD；从未有过时为 null */
  last_day: string | null;
  /** 快照目录 */
  dir: string;
  /** 现有的快照文件名，新的在前 */
  files: string[];
  /** 最近一次失败的原因；没有失败过为 null */
  last_error: string | null;
}

/** 诊断信息导出（命令 diagnostics_export）的结果；Rust 侧在 diagnostics.rs */
export interface DiagnosticsExported {
  path: string;
  bytes: number;
  /** 收集过程中遇到的、不影响导出的问题 */
  warnings: string[];
}

/** 单篇笔记导出为 Markdown（命令 note_export_markdown）的结果；Rust 侧在 export.rs */
export interface NoteExported {
  path: string;
  /** 写出的字节数（UTF-8，含末尾换行） */
  bytes: number;
}

/** 全部笔记导出为 Markdown（命令 notes_export_all）的结果；Rust 侧在 export.rs */
export interface NotesExported {
  dir: string;
  /** 写出的文件名，按笔记创建时间升序 */
  files: string[];
}

/** 印象笔记导入里的一个导出文件（一个 .enex 通常对应一个笔记本）；Rust 侧在 import.rs */
export interface EnexFileSummary {
  /** 用户选的路径 */
  file: string;
  /** 笔记本名：文件名去掉扩展名 */
  notebook: string;
  /** 文件里可导入的笔记条数 */
  notes: number;
}

/** 从印象笔记导入（命令 notes_import_enex）的结果；试运行与正式导入是同一个形状，Rust 侧在 import.rs */
export interface EnexImportReport {
  files: EnexFileSummary[];
  /** 所有文件里的笔记总条数 */
  total: number;
  /** 这次会导入 / 已经导入的条数 */
  new_notes: number;
  /** 之前导入过（标题 + 创建时间相同）、这次跳过的条数 */
  duplicates: number;
  /** 正文里没能导入的图片与附件总数 */
  attachments_skipped: number;
  /** 标题或正文超长、被截断的条数 */
  truncated: number;
  /** 正文不是合法 XML、退成纯文字导入的条数 */
  plain_text_fallback: number;
  /** 只有账号导入会设：没跑完但已分批写入了一部分（再导一次会接着导）；Rust 侧在 import.rs */
  interrupted?: {
    /** 中止的原因（可直接显示） */
    reason: string;
    /** 还有多少条没导 */
    remaining: number;
  };
}

/** 用开发者 Token 连上印象笔记账号后的一个笔记本（只列有笔记的）；Rust 侧在 import.rs */
export interface EvernoteNotebook {
  guid: string;
  name: string;
  notes: number;
}

/** 命令 evernote_notebooks 的结果：按条数从多到少 */
export interface EvernoteCatalog {
  notebooks: EvernoteNotebook[];
  /** 全部笔记本的笔记总数 */
  total: number;
}

/** 账号导入的进度（事件 evernote-import-progress 的载荷）；Rust 侧在 import.rs */
export interface EvernoteImportProgress {
  /** reading：读笔记本与笔记列表；downloading：逐条取正文；waiting：印象笔记限流，暂停 wait_secs 秒后继续；saving：写库 */
  phase: "reading" | "downloading" | "waiting" | "saving";
  done: number;
  total: number;
  /** 只在 waiting 时有意义：还要等多少秒 */
  wait_secs: number;
}

/** 快速捕获的设置与热键状态（命令 capture_settings_get / capture_settings_set 的返回）；Rust 侧在 capture.rs */
export interface CaptureSettings {
  /** 开关：关着时不注册热键，也不响应 */
  enabled: boolean;
  /** 热键文本（如 Ctrl+Shift+Space）；保存的是什么就返回什么（可能无效） */
  hotkey: string;
  /** 热键此刻的实际状态 */
  status: CaptureHotkeyStatus;
}

/**
 * 热键状态：`active` 已注册生效；`off` 开关关着；`invalid` 组合键无法解析；
 * `taken` 无法注册（多半是被别的程序占用）。`reason` 是可直接展示的中文说明。
 */
export type CaptureHotkeyStatus =
  | { state: "active" }
  | { state: "off" }
  | { state: "invalid"; reason: string }
  | { state: "taken"; reason: string };
