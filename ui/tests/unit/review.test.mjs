// 回顾范围与文案（P-05，技术方案 4.5）：最近七天 / 自然周（周一至周日）/ 跨月与跨年。

import test from "node:test";
import assert from "node:assert/strict";
import {
  reviewRange,
  reviewRangeLabel,
  reviewResetLabel,
  reviewShiftLabels,
} from "../../src/review/range.ts";

test("reviewRange 最近七天 = 结束日及之前六天（默认今天）", () => {
  assert.deepEqual(reviewRange("recent7", "2026-12-20", "2026-12-20"), { from: "2026-12-14", to: "2026-12-20" });
  // 跨月：2026-03-02 往前六天是 2026-02-24（2026 非闰年）
  assert.deepEqual(reviewRange("recent7", "2026-03-02", "2026-12-20"), { from: "2026-02-24", to: "2026-03-02" });
  // anchor 为空时用今天
  assert.deepEqual(reviewRange("recent7", "", "2026-12-20"), { from: "2026-12-14", to: "2026-12-20" });
});

test("reviewRange 自然周为周一至周日（跨月 / 跨年）", () => {
  // 2026-12-20 是周日
  assert.deepEqual(reviewRange("week", "2026-12-20", "2026-12-20"), { from: "2026-12-14", to: "2026-12-20" });
  // 2026-12-21 是周一
  assert.deepEqual(reviewRange("week", "2026-12-27", "2026-12-20"), { from: "2026-12-21", to: "2026-12-27" });
  // 跨年：2027-01-01 是周五 → 所在周 2026-12-28 … 2027-01-03
  assert.deepEqual(reviewRange("week", "2027-01-01", "2026-12-20"), { from: "2026-12-28", to: "2027-01-03" });
  // 跨月：2026-09-01 是周二 → 2026-08-31 … 2026-09-06
  assert.deepEqual(reviewRange("week", "2026-09-01", "2026-09-01"), { from: "2026-08-31", to: "2026-09-06" });
});

test("回顾标签与无障碍名称随范围模式变化", () => {
  assert.equal(reviewRangeLabel("2026-12-14", "2026-12-20"), "12 月 14 日 – 12 月 20 日");
  assert.equal(reviewResetLabel("recent7"), "回到最近七天");
  assert.equal(reviewResetLabel("week"), "回到本周");
  assert.deepEqual(reviewShiftLabels("recent7"), { prev: "前七天", next: "后七天" });
  assert.deepEqual(reviewShiftLabels("week"), { prev: "上一周", next: "下一周" });
});
