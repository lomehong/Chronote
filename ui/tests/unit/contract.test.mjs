// 契约一致性（技术方案 9.3）：Rust chronote-core 的 serde 类型 → fixtures/contract/*.json；
// ui/src/shared/contract.ts 是手工镜像。这里两件事都查：
// 1) 夹具里的键集合与 TS 接口声明逐字段一致；
// 2) 夹具里的值形状符合接口（类型、可空、枚举、日期格式）。

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const ROOT = join(import.meta.dirname, "..", "..", "..");
const FIXTURES = join(ROOT, "fixtures", "contract");
const CONTRACT_TS = readFileSync(join(ROOT, "ui", "src", "shared", "contract.ts"), "utf8");

/** 从 contract.ts 的 `export interface Name { ... }` 里取出字段名（忽略注释行）。 */
function interfaceFields(name) {
  const match = new RegExp(`export interface ${name} \\{([\\s\\S]*?)\\n\\}`).exec(CONTRACT_TS);
  assert.ok(match, `contract.ts 里找不到 interface ${name}`);
  return match[1]
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line && !line.startsWith("//") && !line.startsWith("/*") && !line.startsWith("*"))
    .map((line) => /^(\w+)\s*[?:]/.exec(line)?.[1])
    .filter(Boolean)
    .sort();
}

const loadFixture = (name) => JSON.parse(readFileSync(join(FIXTURES, name), "utf8"));
const ISO_DATE = /^\d{4}-\d{2}-\d{2}$/;
const UTC_STAMP = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;

function checkTaskRow(row, where) {
  assert.deepEqual(Object.keys(row).sort(), interfaceFields("TaskRow"), `${where}: 键集合与 TaskRow 不一致`);
  assert.equal(typeof row.id, "string");
  assert.equal(typeof row.title, "string");
  assert.ok(row.status === "todo" || row.status === "done", `${where}: status 枚举`);
  assert.ok(row.planned_date === null || ISO_DATE.test(row.planned_date), `${where}: planned_date`);
  assert.ok(row.completed_at === null || UTC_STAMP.test(row.completed_at), `${where}: completed_at`);
  assert.match(row.created_at, UTC_STAMP, `${where}: created_at`);
  assert.match(row.updated_at, UTC_STAMP, `${where}: updated_at`);
  assert.equal(typeof row.linked_notes, "number");
  assert.ok(Number.isInteger(row.linked_notes) && row.linked_notes >= 0);
  // 数据库不变量在契约样本上的体现：done 当且仅当 completed_at 非空
  assert.equal(row.status === "done", row.completed_at !== null, `${where}: done ⇔ completed_at`);
}

function checkTask(task, where) {
  assert.deepEqual(Object.keys(task).sort(), interfaceFields("Task"), `${where}: 键集合与 Task 不一致`);
  assert.equal(typeof task.id, "string");
  assert.equal(typeof task.title, "string");
  assert.equal(typeof task.description, "string");
  assert.ok(task.status === "todo" || task.status === "done", `${where}: status 枚举`);
  assert.ok(task.planned_date === null || ISO_DATE.test(task.planned_date), `${where}: planned_date`);
  assert.ok(task.completed_at === null || UTC_STAMP.test(task.completed_at), `${where}: completed_at`);
  assert.match(task.created_at, UTC_STAMP, `${where}: created_at`);
  assert.match(task.updated_at, UTC_STAMP, `${where}: updated_at`);
  assert.ok(task.deleted_at === null || UTC_STAMP.test(task.deleted_at), `${where}: deleted_at`);
  assert.equal(task.status === "done", task.completed_at !== null, `${where}: done ⇔ completed_at`);
}

function checkNoteSummary(note, where) {
  // notebook_id / tags 是可选字段（旧快照没有，缺省时不序列化）：只要求必有字段齐、不出现未知字段
  const fields = interfaceFields("NoteSummary");
  for (const key of Object.keys(note)) {
    assert.ok(fields.includes(key), `${where}: 出现未知字段 ${key}`);
  }
  for (const key of ["id", "title", "created_at", "updated_at", "deleted_at"]) {
    assert.ok(Object.keys(note).includes(key), `${where}: 缺少字段 ${key}`);
  }
  assert.equal(typeof note.id, "string");
  assert.equal(typeof note.title, "string");
  assert.match(note.created_at, UTC_STAMP, `${where}: created_at`);
  assert.match(note.updated_at, UTC_STAMP, `${where}: updated_at`);
  assert.ok(note.deleted_at === null || UTC_STAMP.test(note.deleted_at), `${where}: deleted_at`);
  assert.equal("body" in note, false, `${where}: 笔记摘要不含正文`);
}

function checkLink(link, where) {
  assert.deepEqual(Object.keys(link).sort(), interfaceFields("Link"), `${where}: 键集合与 Link 不一致`);
  assert.equal(typeof link.task_id, "string");
  assert.equal(typeof link.note_id, "string");
  assert.match(link.created_at, UTC_STAMP, `${where}: created_at`);
}

function checkTodayView(view, where) {
  assert.deepEqual(Object.keys(view).sort(), interfaceFields("TodayView"), `${where}: 键集合与 TodayView 不一致`);
  assert.match(view.date, ISO_DATE, `${where}: date`);
  for (const key of ["due", "carried", "done"]) {
    assert.ok(Array.isArray(view[key]), `${where}: ${key} 应为数组`);
    view[key].forEach((row, i) => checkTaskRow(row, `${where}.${key}[${i}]`));
  }
}

function checkTasksView(view, where) {
  assert.deepEqual(Object.keys(view).sort(), interfaceFields("TasksView"), `${where}: 键集合与 TasksView 不一致`);
  assert.ok(Number.isInteger(view.open_count) && view.open_count >= 0);
  assert.ok(Number.isInteger(view.done_count) && view.done_count >= 0);
  assert.ok(Array.isArray(view.rows));
  view.rows.forEach((row, i) => checkTaskRow(row, `${where}.rows[${i}]`));
}

test("contract.ts 的字段与 Rust 夹具一致", () => {
  assert.deepEqual(interfaceFields("TaskRow"), [
    "completed_at", "created_at", "id", "linked_notes", "planned_date", "status", "title", "updated_at",
  ]);
  assert.deepEqual(interfaceFields("Task"), [
    "completed_at", "created_at", "deleted_at", "description", "id", "planned_date", "status", "title", "updated_at",
  ]);
  assert.deepEqual(interfaceFields("NoteSummary"), ["created_at", "deleted_at", "id", "notebook_id", "tags", "title", "updated_at"]);
  assert.deepEqual(interfaceFields("Link"), ["created_at", "note_id", "task_id"]);
  assert.deepEqual(interfaceFields("Workspace"), ["links", "notebooks", "notes", "tags", "tasks"]);
  assert.deepEqual(interfaceFields("TodayView"), ["carried", "date", "done", "due"]);
  assert.deepEqual(interfaceFields("TaskQuery"), ["search", "status", "unscheduled"]);
  assert.deepEqual(interfaceFields("TasksView"), ["done_count", "open_count", "rows"]);
  assert.deepEqual(interfaceFields("NewTask"), ["description", "planned_date", "title"]);
  assert.deepEqual(interfaceFields("PlanDay"), ["date", "done", "open"]);
  assert.deepEqual(interfaceFields("PlanWeek"), ["days", "end", "start"]);
  assert.deepEqual(interfaceFields("Note"), ["body", "created_at", "deleted_at", "id", "notebook_id", "tags", "title", "updated_at"]);
  assert.deepEqual(interfaceFields("NoteRevision"), ["body", "created_at", "id", "note_id", "title"]);
  assert.deepEqual(interfaceFields("NoteRevisionSummary"), ["chars", "created_at", "excerpt", "id", "note_id", "title"]);
  assert.deepEqual(interfaceFields("NoteListRow"), ["created_at", "excerpt", "id", "notebook_id", "tags", "title", "updated_at"]);
  assert.deepEqual(interfaceFields("NotesView"), ["rows"]);
  assert.deepEqual(interfaceFields("NoteSearchHit"), ["note", "snippet"]);
  assert.deepEqual(interfaceFields("TaskLinksView"), ["hidden_notes", "notes"]);
  assert.deepEqual(interfaceFields("NoteLinksView"), ["hidden_tasks", "mentions", "note_links", "tasks"]);
  assert.deepEqual(interfaceFields("TrashTaskRow"), ["deleted_at", "id", "title"]);
  assert.deepEqual(interfaceFields("TrashNoteRow"), ["deleted_at", "id", "title"]);
  assert.deepEqual(interfaceFields("TrashView"), ["notes", "tasks"]);
  // SettingsInfo 由应用壳（src-tauri）定义、不进出 core 夹具：close_to_tray 随系统托盘加入（技术方案 §23），
  // 与 Rust `SettingsInfo` 的 serde 字段逐一对应。
  assert.deepEqual(interfaceFields("SettingsInfo"), [
    "app_version", "close_to_tray", "data_dir", "last_backup_at", "notes_rail_open", "notes_rail_width", "schema_version", "theme",
  ]);
  assert.deepEqual(interfaceFields("SettingsOpenRequest"), ["trash_kind", "view"]);
  assert.deepEqual(interfaceFields("ReviewSummary"), ["completed_tasks", "created_notes", "pending_plans"]);
  assert.deepEqual(interfaceFields("ReviewView"), ["completed_tasks", "created_notes", "from", "pending_plans", "summary", "to"]);
  assert.deepEqual(interfaceFields("BackupCounts"), ["links", "note_links", "note_revisions", "note_tags", "notebooks", "notes", "tags", "tasks", "trashed_notes", "trashed_tasks"]);
  assert.deepEqual(interfaceFields("BackupCreated"), ["counts", "created_at", "path"]);
  assert.deepEqual(interfaceFields("BackupRestored"), ["counts", "pre_restore_backup_path", "restored_at"]);
  assert.deepEqual(interfaceFields("StartupStatus"), ["quarantined_files", "recovery_required"]);
});

test("today_view.json 符合 TodayView 契约", () => {
  const view = loadFixture("today_view.json");
  checkTodayView(view, "today_view");
  assert.equal(view.date, "2026-12-20");
  assert.deepEqual(view.due.map((r) => r.id), ["t_due_1", "t_due_2"]);
  assert.deepEqual(view.carried.map((r) => r.id), ["t_carried"]);
  assert.deepEqual(view.done.map((r) => r.id), ["t_done_1", "t_done_2"]);
  assert.equal(view.due[0].linked_notes, 1);
  assert.equal(view.carried[0].linked_notes, 1);
});

test("today_view_empty.json 是空数据目录启动时的形状", () => {
  const view = loadFixture("today_view_empty.json");
  checkTodayView(view, "today_view_empty");
  assert.deepEqual(view, { date: "2026-12-20", due: [], carried: [], done: [] });
});

test("task.json 符合 Task 契约（含描述）", () => {
  const task = loadFixture("task.json");
  checkTask(task, "task");
  assert.equal(task.id, "t_sample");
  assert.equal(task.status, "todo");
  assert.equal(task.planned_date, "2026-12-20");
  assert.equal(task.description, "把第三章的要点抄下来\n并标注页码");
  assert.equal(task.deleted_at, null);
});

test("workspace.json 符合 Workspace 契约（任务全列、笔记摘要、关联）", () => {
  const workspace = loadFixture("workspace.json");
  for (const key of Object.keys(workspace)) {
    assert.ok(interfaceFields("Workspace").includes(key), `Workspace 出现未知字段 ${key}`);
  }
  for (const key of ["tasks", "notes", "links"]) {
    assert.ok(Object.keys(workspace).includes(key), `Workspace 缺少字段 ${key}`);
  }
  assert.equal(workspace.tasks.length, 9);
  workspace.tasks.forEach((task, i) => checkTask(task, `workspace.tasks[${i}]`));
  assert.equal(workspace.notes.length, 2);
  workspace.notes.forEach((note, i) => checkNoteSummary(note, `workspace.notes[${i}]`));
  assert.equal(workspace.links.length, 3);
  workspace.links.forEach((link, i) => checkLink(link, `workspace.links[${i}]`));
  // 快照含回收站对象（带 deleted_at）
  assert.ok(workspace.tasks.some((t) => t.deleted_at !== null));
  assert.ok(workspace.notes.some((n) => n.deleted_at !== null));
});

test("tasks_view.json 符合 TasksView 契约（全部：未完成在前、已完成在后）", () => {
  const view = loadFixture("tasks_view.json");
  checkTasksView(view, "tasks_view");
  assert.equal(view.open_count, 5);
  assert.equal(view.done_count, 3);
  assert.deepEqual(view.rows.map((r) => r.id), [
    "t_carried", "t_due_1", "t_due_2", "t_future", "t_someday", "t_done_1", "t_done_2", "t_done_yesterday",
  ]);
  assert.ok(view.rows.every((r) => r.id !== "t_trashed"), "回收站任务不进列表");
});

test("task_query.json 是 Rust TaskQuery 的序列化形状（前端入参镜像）", () => {
  const query = loadFixture("task_query.json");
  assert.deepEqual(Object.keys(query).sort(), interfaceFields("TaskQuery"));
  assert.deepEqual(query, { status: "todo", unscheduled: true, search: " 读书 " });
});

function checkPlanDay(day, where) {
  assert.deepEqual(Object.keys(day).sort(), interfaceFields("PlanDay"), `${where}: 键集合与 PlanDay 不一致`);
  assert.match(day.date, ISO_DATE, `${where}: date`);
  for (const key of ["open", "done"]) {
    assert.ok(Array.isArray(day[key]), `${where}: ${key} 应为数组`);
    day[key].forEach((row, i) => {
      checkTaskRow(row, `${where}.${key}[${i}]`);
      assert.equal(row.planned_date, day.date, `${where}.${key}[${i}]: 计划页按原计划日期归组（AC-11）`);
    });
  }
}

test("plan_day.json 符合 PlanDay 契约（日视图：未完成 / 已完成）", () => {
  const day = loadFixture("plan_day.json");
  checkPlanDay(day, "plan_day");
  assert.equal(day.date, "2026-12-20");
  assert.deepEqual(day.open.map((r) => r.id), ["t_due_1", "t_due_2"]);
  assert.deepEqual(day.done.map((r) => r.id), ["t_done_1", "t_done_yesterday"]);
  // 昨天完成、计划日期仍是今天：留在原计划日期，不挪到完成那天（AC-11）
  assert.equal(day.done[1].planned_date, "2026-12-20");
  assert.equal(day.done[1].completed_at, "2026-12-19T15:30:00.000Z");
});

test("plan_week.json 符合 PlanWeek 契约（周一到周日恒 7 天）", () => {
  const week = loadFixture("plan_week.json");
  assert.deepEqual(Object.keys(week).sort(), interfaceFields("PlanWeek"), "键集合与 PlanWeek 不一致");
  assert.equal(week.start, "2026-12-14");
  assert.equal(week.end, "2026-12-20");
  assert.equal(week.days.length, 7);
  const dates = ["2026-12-14", "2026-12-15", "2026-12-16", "2026-12-17", "2026-12-18", "2026-12-19", "2026-12-20"];
  assert.deepEqual(week.days.map((d) => d.date), dates);
  week.days.forEach((day, i) => checkPlanDay(day, `plan_week.days[${i}]`));
  const byDate = Object.fromEntries(week.days.map((d) => [d.date, d]));
  assert.deepEqual(byDate["2026-12-18"].open.map((r) => r.id), ["t_carried"]);
  assert.deepEqual(byDate["2026-12-18"].done.map((r) => r.id), ["t_done_2"]);
  assert.deepEqual(byDate["2026-12-20"].open.map((r) => r.id), ["t_due_1", "t_due_2"]);
  assert.deepEqual(byDate["2026-12-20"].done.map((r) => r.id), ["t_done_1", "t_done_yesterday"]);
  assert.deepEqual(byDate["2026-12-14"], { date: "2026-12-14", open: [], done: [] });
  const allIds = week.days.flatMap((d) => [...d.open, ...d.done].map((r) => r.id));
  assert.ok(!allIds.includes("t_future"), "下周的任务不进本周");
  assert.ok(!allIds.includes("t_someday"), "未安排任务不进周视图");
  assert.ok(!allIds.includes("t_trashed"), "回收站任务不进周视图");
});

test("note.json 符合 Note 契约（含完整正文与可空删除时间）", () => {
  const note = loadFixture("note.json");
  // notebook_id / tags 可选（旧快照没有）：只要求不出现未知字段
  for (const key of Object.keys(note)) {
    assert.ok(interfaceFields("Note").includes(key), `Note 出现未知字段 ${key}`);
  }
  assert.equal(note.id, "n_sample");
  assert.equal(note.title, "读书笔记");
  assert.ok(typeof note.body === "string" && note.body.includes("\n"));
  assert.match(note.created_at, UTC_STAMP);
  assert.match(note.updated_at, UTC_STAMP);
  assert.equal(note.deleted_at, null);
});

test("notes_view.json 符合 NotesView 契约（摘要 + 正文摘录）", () => {
  const view = loadFixture("notes_view.json");
  assert.deepEqual(Object.keys(view).sort(), interfaceFields("NotesView"));
  assert.equal(view.rows.length, 1);
  const row = view.rows[0];
  for (const key of Object.keys(row)) {
    assert.ok(interfaceFields("NoteListRow").includes(key), `NoteListRow 出现未知字段 ${key}`);
  }
  assert.equal(row.id, "n1");
  assert.equal(row.title, "读书笔记");
  assert.match(row.created_at, UTC_STAMP);
  assert.match(row.updated_at, UTC_STAMP);
  assert.ok(row.excerpt.endsWith("…") && Array.from(row.excerpt).length <= 41);
  assert.equal("body" in row, false, "列表行不含完整正文");
});

test("note_search_hit.json 符合 NoteSearchHit 契约（摘要 + 正文片段）", () => {
  const hit = loadFixture("note_search_hit.json");
  assert.deepEqual(Object.keys(hit).sort(), interfaceFields("NoteSearchHit"));
  checkNoteSummary(hit.note, "note_search_hit.note");
  assert.equal(typeof hit.snippet, "string");
  assert.ok(hit.snippet.length > 0);
});

function checkTaskLinksView(view, where) {
  assert.deepEqual(Object.keys(view).sort(), interfaceFields("TaskLinksView"), `${where}: 键集合与 TaskLinksView 不一致`);
  assert.ok(Array.isArray(view.notes));
  view.notes.forEach((note, i) => checkNoteSummary(note, `${where}.notes[${i}]`));
  assert.ok(Number.isInteger(view.hidden_notes) && view.hidden_notes >= 0);
}

function checkNoteLinksView(view, where) {
  // §33：note_links / mentions 为空时后端不序列化（skip_serializing_if），所以只要求必选字段齐全、不出现未知键
  const allowed = interfaceFields("NoteLinksView");
  const keys = Object.keys(view);
  assert.ok(keys.every((k) => allowed.includes(k)), `${where}: 出现未知键 ${keys.join(",")}`);
  assert.ok("tasks" in view && "hidden_tasks" in view, `${where}: 缺少必选字段`);
  assert.ok(Array.isArray(view.tasks));
  view.tasks.forEach((task, i) => checkTask(task, `${where}.tasks[${i}]`));
  assert.ok(Number.isInteger(view.hidden_tasks) && view.hidden_tasks >= 0);
  if ("note_links" in view) {
    assert.ok(Array.isArray(view.note_links), `${where}.note_links 必须是数组`);
    view.note_links.forEach((row, i) => {
      assert.deepEqual(Object.keys(row).sort(), ["anchor", "broken", "link_id", "note_id"], `${where}.note_links[${i}] 字段`);
      assert.equal(typeof row.link_id, "string");
      assert.equal(typeof row.note_id, "string");
      assert.equal(typeof row.anchor, "string");
      assert.equal(typeof row.broken, "boolean");
    });
  }
  if ("mentions" in view) {
    assert.ok(Array.isArray(view.mentions), `${where}.mentions 必须是数组`);
    view.mentions.forEach((row, i) => {
      assert.deepEqual(Object.keys(row).sort(), ["excerpt", "kind", "note_id"], `${where}.mentions[${i}] 字段`);
      assert.equal(typeof row.note_id, "string");
      assert.ok(row.kind === "title" || row.kind === "bracketed", `${where}.mentions[${i}].kind`);
      assert.equal(typeof row.excerpt, "string");
    });
  }
}

test("task_links_view.json 符合 TaskLinksView 契约（可见关联笔记 + 隐藏计数）", () => {
  const view = loadFixture("task_links_view.json");
  checkTaskLinksView(view, "task_links_view");
  assert.deepEqual(view.notes.map((n) => n.id), ["n1"]);
  assert.equal(view.hidden_notes, 1);
  assert.ok(view.notes.every((n) => n.deleted_at === null), "可见关联不含回收站笔记");
});

test("note_links_view.json 符合 NoteLinksView 契约（可见关联任务 + 隐藏计数）", () => {
  const view = loadFixture("note_links_view.json");
  checkNoteLinksView(view, "note_links_view");
  assert.deepEqual(view.tasks.map((t) => t.id), ["t_carried", "t_due_1"]);
  assert.equal(view.hidden_tasks, 0);
  assert.ok(view.tasks.every((t) => t.deleted_at === null), "可见关联不含回收站任务");
});

test("review_view.json 符合 ReviewView 契约（三列表 + 摘要数字 = 列表条数）", () => {
  const view = loadFixture("review_view.json");
  assert.deepEqual(Object.keys(view).sort(), interfaceFields("ReviewView"), "键集合与 ReviewView 不一致");
  assert.match(view.from, ISO_DATE);
  assert.match(view.to, ISO_DATE);
  assert.ok(Array.isArray(view.completed_tasks));
  view.completed_tasks.forEach((row, i) => checkTaskRow(row, `review_view.completed_tasks[${i}]`));
  assert.ok(Array.isArray(view.created_notes));
  view.created_notes.forEach((note, i) => checkNoteSummary(note, `review_view.created_notes[${i}]`));
  assert.ok(Array.isArray(view.pending_plans));
  view.pending_plans.forEach((row, i) => checkTaskRow(row, `review_view.pending_plans[${i}]`));
  assert.deepEqual(Object.keys(view.summary).sort(), interfaceFields("ReviewSummary"));
  assert.equal(view.summary.completed_tasks, view.completed_tasks.length);
  assert.equal(view.summary.created_notes, view.created_notes.length);
  assert.equal(view.summary.pending_plans, view.pending_plans.length);
  assert.deepEqual(view.completed_tasks.map((r) => r.id), ["t_done_1", "t_done_2", "t_done_yesterday"]);
  assert.deepEqual(view.created_notes.map((n) => n.id), ["n1"]);
  assert.deepEqual(view.pending_plans.map((r) => r.id), ["t_carried", "t_due_1", "t_due_2"]);
  assert.deepEqual(view.summary, { completed_tasks: 3, created_notes: 1, pending_plans: 3 });
});

test("trash_view.json 符合 TrashView 契约（回收站任务 / 笔记按删除时间倒序）", () => {
  const view = loadFixture("trash_view.json");
  assert.deepEqual(Object.keys(view).sort(), interfaceFields("TrashView"), "键集合与 TrashView 不一致");
  assert.equal(view.tasks.length, 1);
  assert.deepEqual(Object.keys(view.tasks[0]).sort(), interfaceFields("TrashTaskRow"));
  assert.equal(view.tasks[0].id, "t_trashed");
  assert.equal(view.tasks[0].title, "已删的任务");
  assert.match(view.tasks[0].deleted_at, UTC_STAMP);
  assert.equal(view.notes.length, 1);
  assert.deepEqual(Object.keys(view.notes[0]).sort(), interfaceFields("TrashNoteRow"));
  assert.equal(view.notes[0].id, "n2");
  assert.match(view.notes[0].deleted_at, UTC_STAMP);
});

test("Agent 扩展接口字段集合与 IPC 约定一致（TS 手工镜像）", () => {
  assert.deepEqual(interfaceFields("AgentSettings"), [
    "api_key_hint",
    "base_url",
    "bridge_command",
    "bridge_exe",
    "browser_available",
    "browser_enabled",
    "configured",
    "context_window",
    "default_base_url",
    "default_model",
    "has_api_key",
    "mcp_enabled",
    "mcp_port",
    "mcp_running",
    "mcp_token",
    "mcp_url",
    "model",
    "presets",
    "provider",
    "web_enabled",
  ]);
  assert.deepEqual(interfaceFields("AgentPreset"), [
    "base_url",
    "id",
    "model",
    "name",
  ]);
  assert.deepEqual(interfaceFields("AgentDisplayMessage"), [
    "created_at",
    "detail",
    "id",
    "role",
    "text",
    "tool_name",
  ]);
  assert.deepEqual(interfaceFields("AgentConfirmation"), [
    "created_at",
    "detail",
    "id",
    "source",
    "title",
    "tool",
  ]);
  assert.deepEqual(interfaceFields("AgentUiState"), [
    "active_session",
    "configured",
    "display_truncated",
    "messages",
    "model",
    "pending",
    "provider",
    "sessions",
  ]);
  assert.deepEqual(interfaceFields("AgentSessionSummary"), [
    "created_at",
    "id",
    "message_count",
    "title",
    "updated_at",
  ]);
});

test("UpdateStatus 接口字段集合与升级 IPC 约定一致", () => {
  assert.deepEqual(interfaceFields("UpdateStatus"), [
    "auto_update",
    "available_version",
    "current_version",
    "downloaded_bytes",
    "last_checked_at",
    "last_error",
    "manual",
    "message",
    "notes",
    "progress",
    "state",
    "total_bytes",
  ]);
});

test("note_revision.json 符合 NoteRevision 契约", () => {
  const revision = loadFixture("note_revision.json");
  assert.deepEqual(Object.keys(revision).sort(), interfaceFields("NoteRevision"));
  assert.equal(revision.id, "r_sample");
  assert.equal(revision.note_id, "n_sample");
  assert.equal(typeof revision.title, "string");
  assert.equal(typeof revision.body, "string");
  assert.match(revision.created_at, UTC_STAMP);
});

test("note_revision_summary.json 符合 NoteRevisionSummary 契约", () => {
  const summary = loadFixture("note_revision_summary.json");
  assert.deepEqual(Object.keys(summary).sort(), interfaceFields("NoteRevisionSummary"));
  assert.equal(summary.id, "r_sample");
  assert.equal(summary.note_id, "n_sample");
  assert.equal(typeof summary.excerpt, "string");
  assert.ok(summary.excerpt.endsWith("…"), "摘录超长截断加省略号");
  assert.ok(Number.isInteger(summary.chars) && summary.chars >= 0);
  assert.match(summary.created_at, UTC_STAMP);
});
