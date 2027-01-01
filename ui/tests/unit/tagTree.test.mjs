// 分层标签的树（技术方案 §33）：`/` 分段建树、合成中间层、含子孙合计。

import assert from "node:assert/strict";
import { test } from "node:test";

import { buildTagTree, tagDescendantCount } from "../../src/notes/tagTree.ts";

test("顶层标签按输入顺序成根；父标签的 children 是它的子孙", () => {
  const tags = [
    { id: "t-ai", name: "AI", notes: 2 },
    { id: "t-hw", name: "AI/硬件", notes: 3 },
    { id: "t-gpu", name: "AI/硬件/GPU", notes: 1 },
    { id: "t-write", name: "写作", notes: 4 },
  ];
  const roots = buildTagTree(tags);
  assert.deepEqual(
    roots.map((r) => r.key),
    ["AI", "写作"],
  );
  const ai = roots[0];
  assert.equal(ai.id, "t-ai");
  assert.equal(ai.notes, 2);
  assert.equal(ai.total, 6, "含子孙合计：2 + 3 + 1");
  assert.equal(ai.children.length, 1);
  assert.equal(ai.children[0].key, "AI/硬件");
  assert.equal(ai.children[0].name, "硬件", "显示名是末段");
  assert.equal(ai.children[0].depth, 1);
  assert.equal(ai.children[0].total, 4);
  assert.equal(ai.children[0].children[0].key, "AI/硬件/GPU");
  assert.equal(ai.children[0].children[0].total, 1);
  assert.equal(roots[1].total, 4);
});

test("只有子标签、没有同名父标签时合成分组节点（id 为 null，只作分组）", () => {
  const roots = buildTagTree([{ id: "t-hw", name: "AI/硬件", notes: 3 }]);
  assert.equal(roots.length, 1);
  const ai = roots[0];
  assert.equal(ai.key, "AI");
  assert.equal(ai.id, null, "合成的中间层没有真实标签 id");
  assert.equal(ai.notes, 0);
  assert.equal(ai.total, 3);
  assert.equal(ai.children.length, 1);
  assert.equal(ai.children[0].id, "t-hw");
  assert.equal(ai.children[0].total, 3);
});

test("多层：A/B/C 一起合成 A、A/B；空名字与空标签清单安全", () => {
  const roots = buildTagTree([{ id: "t-c", name: "A/B/C", notes: 5 }]);
  assert.equal(roots[0].key, "A");
  assert.equal(roots[0].id, null);
  assert.equal(roots[0].total, 5);
  assert.equal(roots[0].children[0].key, "A/B");
  assert.equal(roots[0].children[0].id, null);
  assert.equal(roots[0].children[0].children[0].name, "C");
  assert.deepEqual(buildTagTree([]), []);
  assert.deepEqual(buildTagTree([{ id: "x", name: "  ", notes: 1 }]), []);
});

test("tagDescendantCount：按 / 段数子孙（含更深后代），不误伤字符串前缀", () => {
  const tags = [
    { name: "AI" },
    { name: "AI/硬件" },
    { name: "AI/硬件/GPU" },
    { name: "AI/软件" },
    { name: "AIO" },
  ];
  assert.equal(tagDescendantCount(tags, "AI"), 3);
  assert.equal(tagDescendantCount(tags, "AI/硬件"), 1);
  assert.equal(tagDescendantCount(tags, "AIO"), 0);
  assert.equal(tagDescendantCount(tags, "写作"), 0);
});
