import assert from "node:assert/strict";
import { test } from "node:test";

import {
  dateFilterActive,
  dateFilterLabel,
  filterNotes,
  NO_DATE_FILTER,
  notebookNameOf,
  noteInDateFilter,
  noteInScope,
  normalizeDateFilter,
  scopeLabel,
  tagInScope,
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

// ---------- §33 分层标签：父标签前缀匹配（按 `/` 分段） ----------
test("tagInScope：相等或按段为子孙；不做字符串前缀", () => {
  assert.equal(tagInScope("AI", "AI"), true);
  assert.equal(tagInScope("AI/硬件", "AI"), true);
  assert.equal(tagInScope("AI/硬件/GPU", "AI"), true);
  assert.equal(tagInScope("AI/硬件", "AI/硬件"), true);
  assert.equal(tagInScope("AI/硬件", "AI/硬"), false);
  assert.equal(tagInScope("AIO", "AI"), false);
  assert.equal(tagInScope("AI", "AI/硬件"), false);
});

test("选父标签范围：命中带子标签的笔记", () => {
  const hrows = [
    { id: "a", title: "甲", notebook_id: "nb-work", tags: ["AI"] },
    { id: "b", title: "乙", notebook_id: "nb-work", tags: ["AI/硬件"] },
    { id: "c", title: "丙", notebook_id: "nb-work", tags: ["AI/硬件/GPU"] },
    { id: "d", title: "丁", notebook_id: "nb-work", tags: ["AIO"] },
    { id: "e", title: "戊", notebook_id: "nb-work", tags: ["写作/AI"] },
  ];
  assert.deepEqual(
    filterNotes(hrows, { notebookId: null, tagName: "AI" }).map((r) => r.id),
    ["a", "b", "c"],
  );
  assert.deepEqual(
    filterNotes(hrows, { notebookId: null, tagName: "AI/硬件" }).map((r) => r.id),
    ["b", "c"],
  );
  assert.deepEqual(
    filterNotes(hrows, { notebookId: null, tagName: "AI/硬件/GPU" }).map((r) => r.id),
    ["c"],
  );
  assert.deepEqual(
    filterNotes(hrows, { notebookId: null, tagName: "AI/硬" }).map((r) => r.id),
    [],
  );
});

test("scopeLabel：父标签加「（含子标签）」，叶子不加", () => {
  const tags = [{ name: "AI" }, { name: "AI/硬件" }, { name: "写作" }];
  assert.equal(scopeLabel({ notebookId: null, tagName: "AI" }, notebooks, tags), "#AI（含子标签）");
  assert.equal(scopeLabel({ notebookId: null, tagName: "AI/硬件" }, notebooks, tags), "#AI/硬件");
  assert.equal(scopeLabel({ notebookId: null, tagName: "写作" }, notebooks, tags), "#写作");
  assert.equal(
    scopeLabel({ notebookId: "nb-work", tagName: "AI" }, notebooks, tags),
    "工作 · #AI（含子标签）",
  );
  // 不传 tags 时保持旧行为
  assert.equal(scopeLabel({ notebookId: null, tagName: "AI" }, notebooks), "#AI");
});

// ---------- §33 日期筛选（纯客户端，按本地日历日期） ----------
// 用「本地正午」构造时间戳，让 localDateOf 在任何时区都落回同一天
// （CI 的 runner 是 UTC，开发机是东八区——测试不能写死某个时区）
const localStamp = (y, m, d) => new Date(y, m - 1, d, 12, 0, 0).toISOString();
const dated = [
  { id: "n_now", title: "今年", created_at: localStamp(2026, 6, 1), updated_at: localStamp(2027, 1, 1) },
  { id: "n_2026", title: "去年", created_at: localStamp(2025, 3, 1), updated_at: localStamp(2026, 6, 1) },
  { id: "n_2025", title: "前年", created_at: localStamp(2024, 12, 1), updated_at: localStamp(2025, 12, 31) },
];

test("noteInDateFilter：本年 / 去年按本地年份；updated 与 created 各查各的", () => {
  const today = "2027-01-01";
  const thisYear = { field: "updated", kind: "thisYear", from: "", to: "" };
  assert.deepEqual(
    filterNotes(dated, { notebookId: null, tagName: null, date: thisYear }, today).map((r) => r.id),
    ["n_now"],
  );
  const lastYear = { field: "updated", kind: "lastYear", from: "", to: "" };
  assert.deepEqual(
    filterNotes(dated, { notebookId: null, tagName: null, date: lastYear }, today).map((r) => r.id),
    ["n_2026"],
  );
  // 按创建时间：n_now 创建于 2026-06（去年），n_2026 创建于 2025-03（前年）—— 与按更新时间的结果不同
  const createdLastYear = { field: "created", kind: "lastYear", from: "", to: "" };
  assert.deepEqual(
    filterNotes(dated, { notebookId: null, tagName: null, date: createdLastYear }, today).map((r) => r.id),
    ["n_now"],
  );
  assert.equal(noteInDateFilter(dated[0], { field: "created", kind: "thisYear", from: "", to: "" }, today), false);
  assert.equal(noteInDateFilter(dated[0], { field: "updated", kind: "thisYear", from: "", to: "" }, today), true);
  assert.equal(noteInDateFilter(dated[1], { field: "created", kind: "thisYear", from: "", to: "" }, today), false);
  assert.equal(noteInDateFilter(dated[1], { field: "updated", kind: "thisYear", from: "", to: "" }, today), false);
  assert.equal(noteInDateFilter(dated[1], { field: "updated", kind: "lastYear", from: "", to: "" }, today), true);
});

test("noteInDateFilter：自定义区间两端含；空端不限；缺日期不算命中", () => {
  const custom = { field: "updated", kind: "custom", from: "2025-01-01", to: "2026-06-01" };
  const got = filterNotes(dated, { notebookId: null, tagName: null, date: custom }, "2027-01-01").map((r) => r.id);
  assert.deepEqual(got, ["n_2026", "n_2025"], "n_2025 的本地更新时间是 2025-12-31；n_2026 的本地更新时间是 2026-06-01（两端都含）");
  const onlyFrom = { field: "updated", kind: "custom", from: "2026-12-01", to: "" };
  assert.deepEqual(
    filterNotes(dated, { notebookId: null, tagName: null, date: onlyFrom }, "2027-01-01").map((r) => r.id),
    ["n_now"],
  );
  const onlyTo = { field: "updated", kind: "custom", from: "", to: "2025-06-01" };
  assert.deepEqual(
    filterNotes(dated, { notebookId: null, tagName: null, date: onlyTo }, "2027-01-01").map((r) => r.id),
    [],
  );
  assert.equal(noteInDateFilter({}, custom, "2027-01-01"), false, "没有时间戳的行不命中日期筛选");
  // 日期筛选与笔记本 / 标签取交集
  const scoped = [
    { id: "a", title: "甲", notebook_id: "nb-work", tags: ["核心"], updated_at: localStamp(2027, 1, 1) },
    { id: "b", title: "乙", notebook_id: "nb-life", tags: ["核心"], updated_at: localStamp(2027, 1, 1) },
  ];
  assert.deepEqual(
    filterNotes(scoped, { notebookId: "nb-work", tagName: "核心", date: { field: "updated", kind: "thisYear", from: "", to: "" } }, "2027-01-01").map((r) => r.id),
    ["a"],
  );
});

test("dateFilterActive / dateFilterLabel / normalizeDateFilter", () => {
  assert.equal(dateFilterActive(undefined), false);
  assert.equal(dateFilterActive(NO_DATE_FILTER), false);
  assert.equal(dateFilterActive({ ...NO_DATE_FILTER, kind: "thisYear" }), true);
  assert.equal(dateFilterLabel(NO_DATE_FILTER, "2027-01-01"), "任意时间");
  assert.equal(dateFilterLabel({ field: "updated", kind: "thisYear", from: "", to: "" }, "2027-01-01"), "本年（按更新）");
  assert.equal(dateFilterLabel({ field: "created", kind: "lastYear", from: "", to: "" }, "2027-01-01"), "去年（按创建）");
  assert.equal(
    dateFilterLabel({ field: "updated", kind: "custom", from: "2026-01-01", to: "2026-02-01" }, "2027-01-01"),
    "2026-01-01 ~ 2026-02-01（按更新）",
  );
  assert.equal(
    dateFilterLabel({ field: "updated", kind: "custom", from: "2026-01-01", to: "" }, "2027-01-01"),
    "2026-01-01 起（按更新）",
  );
  assert.deepEqual(normalizeDateFilter(undefined), NO_DATE_FILTER);
  assert.deepEqual(normalizeDateFilter({ field: "created", kind: "custom", from: "2026-01-01", to: "坏" }), {
    field: "created",
    kind: "custom",
    from: "2026-01-01",
    to: "",
  });
  assert.deepEqual(normalizeDateFilter({ field: "x", kind: "y", from: 1, to: null }), NO_DATE_FILTER);
});
