// P1 默认笔记列表行复用：字段未变保持对象引用，顺序仍由后端决定。

import test from "node:test";
import assert from "node:assert/strict";
import { reuseNoteRows } from "../../src/notes/listRows.ts";

function row(id, title, excerpt = "摘要", updatedAt = "2026-12-21T00:00:00.000Z") {
  return {
    id,
    title,
    excerpt,
    created_at: "2026-12-20T00:00:00.000Z",
    updated_at: updatedAt,
  };
}

test("reuseNoteRows 未变行保持引用，变化行替换", () => {
  const a = row("a", "A");
  const b = row("b", "B");
  const next = reuseNoteRows([a, b], [row("b", "B"), row("a", "A"), row("c", "C")]);
  assert.equal(next[0], b, "b 字段未变应复用旧对象");
  assert.equal(next[1], a, "a 字段未变应复用旧对象");
  assert.notEqual(next[2], a);
  assert.equal(next[2].id, "c");
});

test("reuseNoteRows 任一展示字段变化都替换该行", () => {
  const a = row("a", "A");
  const changedTitle = reuseNoteRows([a], [row("a", "A2")]);
  assert.notEqual(changedTitle[0], a);
  const changedExcerpt = reuseNoteRows([a], [row("a", "A", "新摘要")]);
  assert.notEqual(changedExcerpt[0], a);
  const changedTime = reuseNoteRows([a], [row("a", "A", "摘要", "2026-12-21T01:00:00.000Z")]);
  assert.notEqual(changedTime[0], a);
});

test("reuseNoteRows 空旧列表与重复 id 安全", () => {
  const a = row("a", "A");
  assert.deepEqual(reuseNoteRows([], [a]), [a]);
  const duplicate = reuseNoteRows([a], [row("a", "A"), row("a", "A")]);
  assert.equal(duplicate[0], a);
  assert.equal(duplicate[1], a);
});
