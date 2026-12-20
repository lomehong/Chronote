// 快速录入轻量日期解析（任务页）：今天 / 明天 / 后天 / 周X / 下周一 / M 月 D 日；只改计划日期。

import test from "node:test";
import assert from "node:assert/strict";
import { effectiveQuickDate, parseQuickDate } from "../../src/tasks/quickDate.ts";

const TODAY = "2026-12-20"; // 周日

test("今天 / 明天 / 后天", () => {
  assert.deepEqual(parseQuickDate("今天 复盘", TODAY), {
    title: "复盘",
    date: TODAY,
    match: { start: 0, end: 2, text: "今天", date: TODAY },
  });
  const tomorrow = parseQuickDate("写报告 明天", TODAY);
  assert.equal(tomorrow.title, "写报告");
  assert.equal(tomorrow.date, "2026-12-21");
  assert.deepEqual(tomorrow.match, { start: 4, end: 6, text: "明天", date: "2026-12-21" });
  const dayAfter = parseQuickDate("后天 交作业", TODAY);
  assert.equal(dayAfter.title, "交作业");
  assert.equal(dayAfter.date, "2026-12-22");
});

test("日期词必须独立成词，不误伤正常标题", () => {
  assert.deepEqual(parseQuickDate("明天会更好", TODAY), { title: "明天会更好", date: null, match: null });
  assert.deepEqual(parseQuickDate("写明天的报告", TODAY), { title: "写明天的报告", date: null, match: null });
  assert.deepEqual(parseQuickDate("", TODAY), { title: "", date: null, match: null });
  assert.deepEqual(parseQuickDate("普通任务", TODAY), { title: "普通任务", date: null, match: null });
});

test("周X / 星期X / 礼拜X 与 本周 / 下周 / 下下周", () => {
  // 今天周日：周五 = 即将到来的 12-25
  const fri = parseQuickDate("周五 开会", TODAY);
  assert.equal(fri.title, "开会");
  assert.equal(fri.date, "2026-12-25");
  // 今天就是周日：周日/星期天 = 今天
  assert.equal(parseQuickDate("星期日 休息", TODAY).date, TODAY);
  assert.equal(parseQuickDate("礼拜天 休息", TODAY).date, TODAY);
  // 下周一 = 2026-12-21；下下周五 = 2027-01-01
  assert.equal(parseQuickDate("下周一 交材料", TODAY).date, "2026-12-21");
  assert.equal(parseQuickDate("下下周五 体检", TODAY).date, "2027-01-01");
  // 本周一是已经过去的 2026-12-14；这周日是今天
  assert.equal(parseQuickDate("本周一 补记", TODAY).date, "2026-12-14");
  assert.equal(parseQuickDate("这周日 休息", TODAY).date, TODAY);
});

test("M 月 D 日 / YYYY 年 M 月 D 日：过期顺延明年，非法日期不解析", () => {
  const passed = parseQuickDate("1月5日 续费", TODAY);
  assert.equal(passed.title, "续费");
  assert.equal(passed.date, "2027-01-05");
  const future = parseQuickDate("12月25日 圣诞", TODAY);
  assert.equal(future.title, "圣诞");
  assert.equal(future.date, "2026-12-25");
  const explicit = parseQuickDate("2027年1月1日 跨年", TODAY);
  assert.equal(explicit.title, "跨年");
  assert.equal(explicit.date, "2027-01-01");
  const bad = parseQuickDate("2月30日 无效", TODAY);
  assert.deepEqual(bad, { title: "2月30日 无效", date: null, match: null });
  const badMonth = parseQuickDate("13月1日 无效", TODAY);
  assert.equal(badMonth.date, null);
});

test("日期胶囊可覆盖或清除自动识别结果", () => {
  const parsed = parseQuickDate("写报告 明天", TODAY);
  assert.equal(effectiveQuickDate(parsed, null, false), "2026-12-21");
  assert.equal(effectiveQuickDate(parsed, "2026-12-31", false), "2026-12-31");
  assert.equal(effectiveQuickDate(parsed, null, true), null);
});
