// 日期格式化（ui-design v0.3 §7.1）：按本地日历日期处理，不随测试机时区漂移。

import test from "node:test";
import assert from "node:assert/strict";
import { addDays, fmtMD, fmtMDW, fmtStamp, fmtStampFull, fmtYearMonth, isoOf, localDateOf, parseIsoDate, relDay, weekStart, weekday } from "../../src/shared/format.ts";

test("fmtMDW 输出「M 月 D 日 周X」", () => {
  // 2026-12-20 是周日
  assert.equal(fmtMDW("2026-12-20"), "12 月 20 日 周日");
  assert.equal(fmtMD("2026-01-03"), "1 月 3 日");
  assert.equal(weekday("2026-12-14"), "周一");
  assert.equal(weekday("2026-12-19"), "周六");
});

test("parseIsoDate 按本地日期构造，日期分量不偏移", () => {
  const d = parseIsoDate("2026-12-20");
  assert.equal(d.getFullYear(), 2026);
  assert.equal(d.getMonth(), 11);
  assert.equal(d.getDate(), 20);
  assert.equal(d.getHours(), 0);
});

test("relDay 今天 / 昨天 / 明天 / 其余日期", () => {
  const today = "2026-12-20";
  assert.equal(relDay("2026-12-20", today), "今天");
  assert.equal(relDay("2026-12-19", today), "昨天");
  assert.equal(relDay("2026-12-21", today), "明天");
  assert.equal(relDay("2026-12-17", today), "12 月 17 日");
  assert.equal(relDay("2026-12-24", today), "12 月 24 日");
  // 跨月 / 跨年
  assert.equal(relDay("2026-12-31", "2027-01-01"), "昨天");
  assert.equal(relDay("2027-01-01", "2026-12-31"), "明天");
  assert.equal(relDay("2027-01-02", "2026-12-31"), "1 月 2 日");
});

test("localDateOf 把 UTC 时间戳折算成本地日历日期", () => {
  // 用本地时间构造再转成 ISO（UTC），无论测试机在哪个时区都应折回同一天。
  const localMorning = new Date(2026, 11, 20, 9, 30, 0, 0);
  assert.equal(localDateOf(localMorning.toISOString()), "2026-12-20");
  const localLateNight = new Date(2026, 11, 20, 23, 59, 59, 0);
  assert.equal(localDateOf(localLateNight.toISOString()), "2026-12-20");
  const localNewYear = new Date(2027, 0, 1, 0, 0, 1, 0);
  assert.equal(localDateOf(localNewYear.toISOString()), "2027-01-01");
});

test("addDays 按本地日历加减（跨月 / 跨年）", () => {
  assert.equal(addDays("2026-12-20", -6), "2026-12-14");
  assert.equal(addDays("2026-12-20", 1), "2026-12-21");
  assert.equal(addDays("2026-12-31", 1), "2027-01-01");
  assert.equal(addDays("2027-01-01", -1), "2026-12-31");
  assert.equal(addDays("2026-03-01", -1), "2026-02-28");
  assert.equal(addDays("2028-03-01", -1), "2028-02-29");
});

test("fmtStamp 输出「M 月 D 日 HH:MM」", () => {
  const at = (h, mi) => new Date(2026, 11, 20, h, mi, 0).toISOString();
  assert.equal(fmtStamp(at(9, 5)), "12 月 20 日 09:05");
  assert.equal(fmtStamp(at(18, 40)), "12 月 20 日 18:40");
  assert.equal(fmtStamp(new Date(2027, 0, 2, 0, 0, 0).toISOString()), "1 月 2 日 00:00");
});

test("isoOf 与 parseIsoDate 互逆", () => {
  assert.equal(isoOf(parseIsoDate("2026-12-20")), "2026-12-20");
});

test("fmtStampFull 输出「YYYY 年 M 月 D 日 HH:MM」", () => {
  const local = new Date(2026, 11, 20, 14, 5, 0, 0);
  assert.equal(fmtStampFull(local.toISOString()), "2026 年 12 月 20 日 14:05");
});

test("weekStart 返回所在自然周的周一（跨月 / 跨年）", () => {
  // 2026-12-20 是周日 → 本周一 12-14
  assert.equal(weekStart("2026-12-20"), "2026-12-14");
  assert.equal(weekStart("2026-12-14"), "2026-12-14");
  assert.equal(weekStart("2026-12-16"), "2026-12-14");
  assert.equal(weekStart("2026-12-19"), "2026-12-14");
  // 2027-01-01 是周五 → 2026-12-28
  assert.equal(weekStart("2027-01-01"), "2026-12-28");
  assert.equal(weekStart("2027-01-03"), "2026-12-28");
  assert.equal(weekStart("2027-01-04"), "2027-01-04");
});

test("fmtYearMonth 输出「YYYY 年 M 月」", () => {
  assert.equal(fmtYearMonth("2026-12-20"), "2026 年 12 月");
  assert.equal(fmtYearMonth("2027-01-01"), "2027 年 1 月");
  assert.equal(fmtYearMonth("2026-01-01"), "2026 年 1 月");
});
