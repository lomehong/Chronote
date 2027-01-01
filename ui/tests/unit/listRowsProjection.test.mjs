// §35 默认列表的后端行 → 展示行映射：同一个后端行对象永远得到同一个展示行对象（配合 reuseNoteRows）。

import test from "node:test";
import assert from "node:assert/strict";
import { projectListRows, reuseNoteRows } from "../../src/notes/listRows.ts";

const backend = (id, title, excerpt = "摘要", updatedAt = "2027-01-01T00:00:00.000Z") => ({
  id,
  title,
  excerpt,
  created_at: "2026-12-20T00:00:00.000Z",
  updated_at: updatedAt,
});

test("projectListRows 同一后端行复用展示行，行变化才换对象", () => {
  const cache = new WeakMap();
  const a = backend("a", "A");
  const b = backend("b", "B");
  const first = projectListRows([a, b], cache);
  const again = projectListRows([a, b], cache);
  assert.equal(again[0], first[0]);
  assert.equal(again[1], first[1]);
  // 一次列表刷新：b 的摘录变了（reuseNoteRows 换新对象），a 没变（保持引用）
  const refreshed = reuseNoteRows([a, b], [backend("a", "A"), backend("b", "B", "新摘要")]);
  assert.equal(refreshed[0], a);
  assert.notEqual(refreshed[1], b);
  const after = projectListRows(refreshed, cache);
  assert.equal(after[0], first[0], "a 的展示行不变 → 列表项 memo 跳过");
  assert.notEqual(after[1], first[1], "b 的展示行换新 → 只有这一行重渲染");
  assert.equal(after[1].meta, "新摘要");
});

test("projectListRows 的字段映射与占位文字", () => {
  const cache = new WeakMap();
  const [empty, titled] = projectListRows([backend("e", "", ""), backend("t", "标题", "摘")], cache);
  assert.deepEqual(empty, { id: "e", title: "", meta: "空笔记", updatedAt: "2027-01-01T00:00:00.000Z" });
  assert.equal(titled.meta, "摘");
  assert.deepEqual(projectListRows([], cache), []);
});

test("reuseNoteRows 的标签比较：顺序不同算变化，相同内容不同数组算未变", () => {
  const a = { ...backend("a", "A"), tags: ["x", "y"] };
  const sameOtherArray = reuseNoteRows([a], [{ ...backend("a", "A"), tags: ["x", "y"] }]);
  assert.equal(sameOtherArray[0], a);
  const reordered = reuseNoteRows([a], [{ ...backend("a", "A"), tags: ["y", "x"] }]);
  assert.notEqual(reordered[0], a);
  const missing = reuseNoteRows([a], [backend("a", "A")]);
  assert.notEqual(missing[0], a, "有标签 → 无标签算变化");
  const both = backend("b", "B");
  assert.equal(reuseNoteRows([both], [{ ...backend("b", "B"), tags: [] }])[0], both, "无标签与空数组等价");
});
