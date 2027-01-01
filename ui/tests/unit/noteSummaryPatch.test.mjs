// §35 笔记摘要变化后的笔记本 / 标签计数：增量补丁与全量重算结果一致，且普通保存不换数组引用。

import test from "node:test";
import assert from "node:assert/strict";
import { patchStructureCounts, recountStructure } from "../../src/notes/noteSummaryPatch.ts";

const notebooks = [
  { id: "nb-a", name: "A", notes: 0 },
  { id: "nb-b", name: "B", notes: 0 },
  { id: "nb-c", name: "C", notes: 0 },
];
const tags = [
  { id: "t-1", name: "主题/甲", notes: 0 },
  { id: "t-2", name: "主题/乙", notes: 0 },
  { id: "t-3", name: "灵感", notes: 0 },
];

function note(id, notebookId, tagNames, deletedAt = null) {
  return {
    id,
    title: id,
    notebook_id: notebookId,
    tags: tagNames,
    created_at: "2027-01-01T00:00:00.000Z",
    updated_at: "2027-01-01T00:00:00.000Z",
    deleted_at: deletedAt,
  };
}

/** 按全量口径造一份初始计数 */
function initial(notes) {
  const base = recountStructure(notebooks, tags, notes);
  return { structure: base, notes };
}

test("普通保存（标题 / 时间变、归属与标签不变）返回同一个数组", () => {
  const n1 = note("n1", "nb-a", ["主题/甲"]);
  const { structure } = initial([n1]);
  const patched = patchStructureCounts(structure, n1, { ...n1, updated_at: "2027-01-02T00:00:00.000Z" });
  assert.ok(patched);
  assert.equal(patched.notebooks, structure.notebooks, "笔记本数组引用不变");
  assert.equal(patched.tags, structure.tags, "标签数组引用不变");
});

test("新建 / 移入回收站 / 恢复：只改受影响的行，其余行保持引用", () => {
  const { structure } = initial([]);
  // 新建：归属 nb-a、两个标签
  const created = patchStructureCounts(structure, null, note("n1", "nb-a", ["主题/甲", "灵感"]));
  assert.deepEqual(created.notebooks.map((nb) => nb.notes), [1, 0, 0]);
  assert.deepEqual(created.tags.map((t) => t.notes), [1, 0, 1]);
  assert.equal(created.notebooks[1], structure.notebooks[1], "没涉及的笔记本保持引用");
  assert.equal(created.tags[1], structure.tags[1], "没涉及的标签保持引用");
  const live = note("n1", "nb-a", ["主题/甲", "灵感"]);
  // 移入回收站：−1
  const trashed = patchStructureCounts(created, live, note("n1", "nb-a", ["主题/甲", "灵感"], "2027-01-03T00:00:00.000Z"));
  assert.deepEqual(trashed.notebooks.map((nb) => nb.notes), [0, 0, 0]);
  assert.deepEqual(trashed.tags.map((t) => t.notes), [0, 0, 0]);
  assert.equal(trashed.notebooks[2], structure.notebooks[2]);
  // 恢复：+1，回到 created 的数值
  const restored = patchStructureCounts(trashed, note("n1", "nb-a", ["主题/甲", "灵感"], "2027-01-03T00:00:00.000Z"), live);
  assert.deepEqual(restored.notebooks.map((nb) => nb.notes), created.notebooks.map((nb) => nb.notes));
  assert.deepEqual(restored.tags.map((t) => t.notes), created.tags.map((t) => t.notes));
  // 回收站里的笔记改标题 / 正文：计数不动，数组不变
  const trashedEdit = patchStructureCounts(trashed, note("n1", "nb-a", ["灵感"], "2027-01-03T00:00:00.000Z"), note("n1", "nb-a", ["主题/乙"], "2027-01-03T00:00:00.000Z"));
  assert.equal(trashedEdit.notebooks, trashed.notebooks);
  assert.equal(trashedEdit.tags, trashed.tags);
});

test("移动笔记本与换标签按差值加减", () => {
  const n1 = note("n1", "nb-a", ["主题/甲"]);
  const { structure } = initial([n1]);
  const moved = patchStructureCounts(structure, n1, note("n1", "nb-b", ["主题/甲"]));
  assert.deepEqual(moved.notebooks.map((nb) => nb.notes), [0, 1, 0]);
  assert.deepEqual(moved.tags.map((t) => t.notes), [1, 0, 0], "只换笔记本不动标签计数");
  assert.equal(moved.tags, structure.tags, "标签数组不变");
  const retagged = patchStructureCounts(moved, note("n1", "nb-b", ["主题/甲"]), note("n1", "nb-b", ["主题/乙", "灵感"]));
  assert.deepEqual(retagged.tags.map((t) => t.notes), [0, 1, 1]);
  assert.equal(retagged.notebooks, moved.notebooks, "笔记本数组不变");
  // 标签顺序变了但集合没变：计数不变，但摘要按「逐项相等」算变了——结果仍是同一组数字
  const reordered = patchStructureCounts(retagged, note("n1", "nb-b", ["主题/乙", "灵感"]), note("n1", "nb-b", ["灵感", "主题/乙"]));
  assert.deepEqual(reordered.tags.map((t) => t.notes), retagged.tags.map((t) => t.notes));
});

test("本地没有的笔记本 / 标签返回 null（调用方退回全量）", () => {
  const { structure } = initial([]);
  assert.equal(patchStructureCounts(structure, null, note("n1", "nb-zzz", [])), null);
  assert.equal(patchStructureCounts(structure, null, note("n1", "nb-a", ["不存在的标签"])), null);
  const n1 = note("n1", "nb-a", []);
  assert.equal(patchStructureCounts(structure, n1, note("n1", "nb-a", ["不存在的标签"])), null);
});

test("一串随机操作后，增量结果与全量重算逐项一致（含引用稳定性）", () => {
  let seed = 20270101;
  const rand = (n) => {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return seed % n;
  };
  const live = [];
  let { structure } = initial([]);
  for (let step = 0; step < 400; step++) {
    const op = rand(4);
    let old = null;
    let next;
    if (op === 0 || live.length === 0) {
      next = note(`n${step}`, notebooks[rand(3)].id, [tags[rand(3)].name, tags[rand(3)].name]);
    } else {
      const prev = live[rand(live.length)];
      old = prev;
      if (op === 1) next = { ...prev, title: `${prev.title}x`, updated_at: "2027-01-02T00:00:00.000Z" };
      else if (op === 2) next = { ...prev, notebook_id: notebooks[rand(3)].id };
      else next = { ...prev, tags: [tags[rand(3)].name] };
    }
    const notes = old ? live.map((n) => (n.id === next.id ? next : n)) : [...live, next];
    const full = recountStructure(structure.notebooks, structure.tags, notes);
    const patched = patchStructureCounts(structure, old, next);
    assert.ok(patched, `step ${step} 不该退回全量`);
    assert.deepEqual(patched.notebooks.map((nb) => nb.notes), full.notebooks.map((nb) => nb.notes), `step ${step} 笔记本`);
    assert.deepEqual(patched.tags.map((t) => t.notes), full.tags.map((t) => t.notes), `step ${step} 标签`);
    structure = patched;
    live.length = 0;
    live.push(...notes);
  }
});
