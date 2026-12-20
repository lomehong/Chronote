// 快速录入的轻量日期解析（只解析计划日期，不改其它字段）。
// 纯函数：输入原文 + 今天（本地日历 "YYYY-MM-DD"）→ 去掉日期词后的标题、识别到的日期与高亮区间。
//
// 识别范围刻意保持克制：今天 / 明天 / 后天、周五 / 星期五 / 礼拜五（可带 本 / 这 / 下 / 下下）、
// M 月 D 日 / YYYY 年 M 月 D 日。日期词必须位于开头或空白之后，并以结尾、空白或常见标点结束，
// 避免把「明天会更好」这类正常标题误判成日期。

import { addDays, isoOf, parseIsoDate } from "../shared/format.ts";

export interface QuickDateMatch {
  /** 原文中的起止下标（UTF-16），用于输入框内联高亮 */
  start: number;
  end: number;
  /** 匹配到的日期词原文 */
  text: string;
  /** 解析出的计划日期 "YYYY-MM-DD" */
  date: string;
}

export interface QuickDateResult {
  /** 去掉日期词后的任务标题（未识别到日期时等于原文） */
  title: string;
  date: string | null;
  match: QuickDateMatch | null;
}

const WEEKDAY_MAP: Record<string, number> = {
  一: 1,
  二: 2,
  三: 3,
  四: 4,
  五: 5,
  六: 6,
  日: 0,
  天: 0,
  "1": 1,
  "2": 2,
  "3": 3,
  "4": 4,
  "5": 5,
  "6": 6,
  "7": 0,
};

// 日期词：前置边界（开头或空白）+ 词 + 后置边界（结尾、空白或标点）。
const DATE_TOKEN_RE =
  /(^|\s)(今天|明天|后天|(?:(?:下下|下|本|这)?(?:周|星期|礼拜)[一二三四五六日天1-7])|(?:(?:\d{4})年)?\d{1,2}月\d{1,2}[日号])(?=$|\s|[，。,.!?！？；;、])/g;

function makeIso(year: number, month: number, day: number): string | null {
  if (year < 1000 || year > 9999 || month < 1 || month > 12 || day < 1 || day > 31) return null;
  const date = new Date(year, month - 1, day);
  if (date.getFullYear() !== year || date.getMonth() !== month - 1 || date.getDate() !== day) return null;
  return isoOf(date);
}

function resolveWeekday(prefix: string, target: number, today: string): string {
  const base = parseIsoDate(today);
  const dow = base.getDay();
  const mondayOffset = -((dow + 6) % 7);
  if (prefix === "下" || prefix === "下下") {
    const weeks = prefix === "下" ? 1 : 2;
    const monday = addDays(today, mondayOffset + weeks * 7);
    return addDays(monday, (target + 6) % 7);
  }
  if (prefix === "本" || prefix === "这") {
    // 本周 / 这周：固定落在本周一至周日（可能已经过去）
    return addDays(addDays(today, mondayOffset), (target + 6) % 7);
  }
  // 无前缀：最近的即将到来的一天（今天算今天）
  const delta = (target - dow + 7) % 7;
  return addDays(today, delta);
}

function resolveMonthDay(token: string, today: string): string | null {
  const m = /^(?:(\d{4})年)?(\d{1,2})月(\d{1,2})[日号]$/.exec(token);
  if (!m) return null;
  const month = Number(m[2]);
  const day = Number(m[3]);
  if (month < 1 || month > 12 || day < 1 || day > 31) return null;
  const explicitYear = m[1] ? Number(m[1]) : null;
  const todayYear = parseIsoDate(today).getFullYear();
  if (explicitYear !== null) return makeIso(explicitYear, month, day);
  const candidate = makeIso(todayYear, month, day);
  if (!candidate) return null;
  // 今年已经过去了：顺延到明年（例如 12 月时说「1 月 5 日」）
  if (candidate < today) return makeIso(todayYear + 1, month, day);
  return candidate;
}

function resolveToken(token: string, today: string): string | null {
  if (token === "今天") return today;
  if (token === "明天") return addDays(today, 1);
  if (token === "后天") return addDays(today, 2);
  const wd = /^(下下|下|本|这)?(?:周|星期|礼拜)([一二三四五六日天1-7])$/.exec(token);
  if (wd) {
    const target = WEEKDAY_MAP[wd[2] ?? ""];
    if (target === undefined) return null;
    return resolveWeekday(wd[1] ?? "", target, today);
  }
  return resolveMonthDay(token, today);
}

/** 解析输入文本里的最后一个日期词（没有则原样返回）。 */
export function parseQuickDate(text: string, today: string): QuickDateResult {
  if (!text || !today) return { title: text, date: null, match: null };
  let chosen: { start: number; end: number; text: string; date: string } | null = null;
  DATE_TOKEN_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = DATE_TOKEN_RE.exec(text)) !== null) {
    const lead = m[1] ?? "";
    const token = m[2] ?? "";
    if (!token) continue;
    const start = m.index + lead.length;
    const end = start + token.length;
    const date = resolveToken(token, today);
    if (date) chosen = { start, end, text: token, date };
    if (m[0].length === 0) DATE_TOKEN_RE.lastIndex += 1;
  }
  if (!chosen) return { title: text, date: null, match: null };
  const before = text.slice(0, chosen.start);
  const after = text.slice(chosen.end);
  const title = `${before}${after}`.replace(/\s{2,}/g, " ").trim();
  return { title, date: chosen.date, match: chosen };
}

/** 生效的计划日期：手动选择的日期优先；显式清除后不使用自动识别结果。 */
export function effectiveQuickDate(
  parsed: QuickDateResult,
  explicitDate: string | null,
  dateCleared: boolean,
): string | null {
  if (explicitDate) return explicitDate;
  if (dateCleared) return null;
  return parsed.date;
}
