// 任务页展示分组（ui-design v0.3 §7.2）：只做展示分段；筛选与排序由后端投影决定。

import test from "node:test";
import assert from "node:assert/strict";
import { taskSections } from "../../src/tasks/grouping.ts";

const row = (id, status, planned) => ({
  id, title: id, status, planned_date: planned, completed_at: status === "done" ? "2026-12-20T01:00:00.000Z" : null,
  created_at: "2026-12-18T00:00:00.000Z", updated_at: "2026-12-18T00:00:00.000Z", linked_notes: 0,
});
const view = (rows) => ({ open_count: rows.filter((r) => r.status === "todo").length, done_count: rows.filter((r) => r.status === "done").length, rows });

test("默认（未完成、无搜索）：未安排 / 有日期 两段", () => {
  const rows = [row("a", "todo", null), row("b", "todo", "2026-12-20"), row("c", "todo", null), row("d", "todo", "2026-12-21")];
  const { flat, sections } = taskSections(view(rows), { status: "todo", unscheduled: false, search: "" });
  assert.equal(flat, false);
  assert.deepEqual(sections.map((s) => [s.key, s.title, s.rows.map((r) => r.id), s.showDate]), [
    ["undated", "未安排", ["a", "c"], false],
    ["dated", "有日期", ["b", "d"], true],
  ]);
});

test("全部：未安排 / 有日期 / 已完成 三段；只保留非空段", () => {
  const rows = [row("b", "todo", "2026-12-20"), row("d1", "done", null), row("d2", "done", "2026-12-19")];
  const { sections } = taskSections(view(rows), { status: "all", unscheduled: false, search: "" });
  assert.deepEqual(sections.map((s) => [s.key, s.title, s.rows.map((r) => r.id)]), [
    ["dated", "有日期", ["b"]],
    ["done", "已完成", ["d1", "d2"]],
  ]);
});

test("已完成筛选：只有已完成一段", () => {
  const rows = [row("b", "todo", "2026-12-20"), row("d1", "done", null)];
  const { sections } = taskSections(view(rows), { status: "done", unscheduled: false, search: "" });
  assert.deepEqual(sections.map((s) => [s.key, s.title, s.rows.map((r) => r.id)]), [["done", "已完成", ["d1"]]]);
});

test("有搜索或未安排筛选：平铺一张卡（showDate）", () => {
  const rows = [row("a", "todo", null), row("b", "todo", "2026-12-20"), row("d", "done", null)];
  // 只含空白字符的搜索等于未搜索（与后端 normalize_query 一致）：仍按分组展示
  const ws = taskSections(view(rows), { status: "todo", unscheduled: false, search: "  " });
  assert.equal(ws.flat, false);
  for (const filter of [
    { status: "todo", unscheduled: false, search: "a" },
    { status: "todo", unscheduled: true, search: "" },
    { status: "all", unscheduled: true, search: "" },
  ]) {
    const withSearch = filter.search.trim() !== "" ? rows.filter((r) => r.id.includes(filter.search.trim())) : rows;
    const { flat, sections } = taskSections(view(withSearch), filter);
    assert.equal(flat, true, JSON.stringify(filter));
    assert.equal(sections.length, 1);
    assert.equal(sections[0].key, "flat");
    assert.deepEqual(sections[0].rows.map((r) => r.id), withSearch.map((r) => r.id), "保持后端给的顺序");
    assert.equal(sections[0].showDate, true);
  }
});

test("空结果：不产生空段", () => {
  assert.deepEqual(taskSections(view([]), { status: "todo", unscheduled: false, search: "" }).sections, []);
  assert.deepEqual(taskSections(view([]), { status: "all", unscheduled: false, search: "zzz" }).sections[0].rows, []);
});
