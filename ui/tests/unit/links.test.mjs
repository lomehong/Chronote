// 关联小工具（5.3、7.4）：关系去重判定与选择器标题过滤。

import test from "node:test";
import assert from "node:assert/strict";
import { isLinked, matchesTitle } from "../../src/shared/links.ts";

test("isLinked 判断某一对任务与笔记是否已关联（方向敏感）", () => {
  const links = [{ task_id: "t1", note_id: "n1", created_at: "2026-12-20T00:00:00.000Z" }];
  assert.equal(isLinked(links, "t1", "n1"), true);
  assert.equal(isLinked(links, "t1", "n2"), false);
  assert.equal(isLinked(links, "t2", "n1"), false);
  assert.equal(isLinked([], "t1", "n1"), false);
});

test("matchesTitle 去首尾空白、拉丁字母不区分大小写、空查询匹配全部", () => {
  assert.equal(matchesTitle("Rust 读书笔记", ""), true);
  assert.equal(matchesTitle("Rust 读书笔记", "   "), true);
  assert.equal(matchesTitle("Rust 读书笔记", "rust"), true);
  assert.equal(matchesTitle("Rust 读书笔记", "  RUST "), true);
  assert.equal(matchesTitle("Rust 读书笔记", "读书"), true);
  assert.equal(matchesTitle("Rust 读书笔记", "会议"), false);
  assert.equal(matchesTitle("", "x"), false);
});
