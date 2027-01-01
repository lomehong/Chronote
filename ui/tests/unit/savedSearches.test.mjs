// 已保存的搜索（技术方案 §33）：JSON 容错解析 / 序列化往返 / 匹配高亮 / 说明文案。

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  describeSavedSearch,
  matchesSavedSearch,
  newSavedSearchId,
  parseSavedSearches,
  serializeSavedSearches,
} from "../../src/notes/savedSearches.ts";
import { NO_DATE_FILTER } from "../../src/notes/noteFilter.ts";

const sample = {
  id: "s-1",
  name: "今年要复盘",
  query: "复盘",
  notebookId: "nb-work",
  tagName: "AI",
  date: { field: "updated", kind: "thisYear", from: "", to: "" },
};

test("序列化再解析：往返一致（字段齐全）", () => {
  const text = serializeSavedSearches([sample]);
  assert.deepEqual(parseSavedSearches(text), [sample]);
  // 空清单
  assert.equal(serializeSavedSearches([]), "[]");
  assert.deepEqual(parseSavedSearches("[]"), []);
});

test("解析容错：坏 JSON / 非数组 → []；丢弃缺 id / name 的项，缺省字段收敛为默认", () => {
  assert.deepEqual(parseSavedSearches("not json"), []);
  assert.deepEqual(parseSavedSearches('{"id":"x"}'), []);
  const messy = JSON.stringify([
    { id: "ok", name: "好的" },
    { id: "", name: "缺 id" },
    { id: "x", name: "  " },
    { id: "y", name: "缺省字段", query: 42, notebookId: "", tagName: 7, date: "坏" },
    null,
    "字符串",
  ]);
  const parsed = parseSavedSearches(messy);
  assert.equal(parsed.length, 2);
  assert.deepEqual(parsed[0], { id: "ok", name: "好的", query: "", notebookId: null, tagName: null, date: NO_DATE_FILTER });
  assert.deepEqual(parsed[1], {
    id: "y",
    name: "缺省字段",
    query: "",
    notebookId: null,
    tagName: null,
    date: NO_DATE_FILTER,
  });
});

test("matchesSavedSearch：查询词 / 笔记本 / 标签 / 日期任一处不同即不匹配", () => {
  const current = { query: "复盘", notebookId: "nb-work", tagName: "AI", date: sample.date };
  assert.equal(matchesSavedSearch(sample, current), true);
  assert.equal(matchesSavedSearch(sample, { ...current, query: "复盘 " }), false);
  assert.equal(matchesSavedSearch(sample, { ...current, notebookId: null }), false);
  assert.equal(matchesSavedSearch(sample, { ...current, tagName: "AI/硬件" }), false);
  assert.equal(matchesSavedSearch(sample, { ...current, date: { ...sample.date, kind: "lastYear" } }), false);
  assert.equal(matchesSavedSearch(sample, { ...current, date: { ...sample.date, field: "created" } }), false);
  assert.equal(matchesSavedSearch(sample, { ...current, date: { ...sample.date, from: "2026-01-01" } }), false);
});

test("describeSavedSearch：把范围说成一行人话；缺省 = 全部笔记", () => {
  const notebooks = [{ id: "nb-work", name: "工作" }];
  assert.equal(describeSavedSearch(sample, notebooks), "工作 · #AI · 本年（按更新） · 搜“复盘”");
  assert.equal(
    describeSavedSearch(
      { id: "s-2", name: "空的", query: "", notebookId: null, tagName: null, date: NO_DATE_FILTER },
      notebooks,
    ),
    "全部笔记",
  );
  assert.equal(
    describeSavedSearch(
      {
        id: "s-3",
        name: "自定义",
        query: "",
        notebookId: "gone",
        tagName: null,
        date: { field: "created", kind: "custom", from: "2026-01-01", to: "2026-02-01" },
      },
      notebooks,
    ),
    "已删除的笔记本 · 2026-01-01 ~ 2026-02-01（按创建）",
  );
});

test("newSavedSearchId：非空、带前缀、两次不同", () => {
  const a = newSavedSearchId();
  const b = newSavedSearchId();
  assert.match(a, /^s-/);
  assert.notEqual(a, b);
});
