import assert from "node:assert/strict";
import { test } from "node:test";

import {
  filterNotes,
  notebookNameOf,
  noteInScope,
  scopeLabel,
  targetNotebookId,
} from "../../src/notes/noteFilter.ts";

const notebooks = [
  { id: "nb-work", name: "工作" },
  { id: "nb-life", name: "生活" },
];

const rows = [
  { id: "n1", title: "甲", notebook_id: "nb-work", tags: ["核心", "待整理"] },
  { id: "n2", title: "乙", notebook_id: "nb-life", tags: ["核心"] },
  { id: "n3", title: "丙", notebook_id: "nb-work" },
  // 旧 JSON 缺省字段：无归属、无标签
  { id: "n4", title: "丁" },
];

test("全部范围：原样返回（顺序不变）", () => {
  const all = filterNotes(rows, { notebookId: null, tagName: null });
  assert.deepEqual(all.map((r) => r.id), ["n1", "n2", "n3", "n4"]);
});

test("按笔记本筛：只有归属该笔记本的行", () => {
  const work = filterNotes(rows, { notebookId: "nb-work", tagName: null });
  assert.deepEqual(work.map((r) => r.id), ["n1", "n3"]);
  // 旧数据没有归属：不落在任何一个笔记本筛选里
  assert.deepEqual(filterNotes(rows, { notebookId: "nb-life", tagName: null }).map((r) => r.id), ["n2"]);
});

test("按标签筛（按名匹配）；与笔记本取交集", () => {
  const core = filterNotes(rows, { notebookId: null, tagName: "核心" });
  assert.deepEqual(core.map((r) => r.id), ["n1", "n2"]);
  const both = filterNotes(rows, { notebookId: "nb-work", tagName: "核心" });
  assert.deepEqual(both.map((r) => r.id), ["n1"]);
});

test("noteInScope：缺省字段按无归属 / 无标签判定", () => {
  assert.equal(noteInScope(rows[3], { notebookId: null, tagName: null }), true);
  assert.equal(noteInScope(rows[3], { notebookId: "nb-work", tagName: null }), false);
  assert.equal(noteInScope(rows[2], { notebookId: null, tagName: "核心" }), false);
});

test("scopeLabel：全部 / 笔记本 / 标签 / 组合；找不到的笔记本给占位", () => {
  assert.equal(scopeLabel({ notebookId: null, tagName: null }, notebooks), "全部笔记");
  assert.equal(scopeLabel({ notebookId: "nb-work", tagName: null }, notebooks), "工作");
  assert.equal(scopeLabel({ notebookId: null, tagName: "核心" }, notebooks), "#核心");
  assert.equal(scopeLabel({ notebookId: "nb-life", tagName: "核心" }, notebooks), "生活 · #核心");
  assert.equal(scopeLabel({ notebookId: "gone", tagName: null }, notebooks), "笔记本");
});

test("targetNotebookId：选中笔记本用它；全部 / 标签范围用默认（第一个）笔记本", () => {
  assert.equal(targetNotebookId({ notebookId: "nb-life", tagName: null }, notebooks), "nb-life");
  assert.equal(targetNotebookId({ notebookId: null, tagName: "核心" }, notebooks), "nb-work");
  assert.equal(targetNotebookId({ notebookId: null, tagName: null }, notebooks), "nb-work");
  // 异常数据：没有任何笔记本时给 null（由调用方决定兜底）
  assert.equal(targetNotebookId({ notebookId: null, tagName: null }, []), null);
});

test("notebookNameOf：命中返回名字；缺省 / 找不到给空或占位", () => {
  assert.equal(notebookNameOf("nb-work", notebooks), "工作");
  assert.equal(notebookNameOf(null, notebooks), "");
  assert.equal(notebookNameOf(undefined, notebooks), "");
  assert.equal(notebookNameOf("gone", notebooks), "笔记本");
});
