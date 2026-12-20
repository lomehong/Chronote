// 日期格式化（ui-design v0.3 §7.1、§7.6）。一律按本地日历日期处理，不经 UTC 解析 "YYYY-MM-DD"。

const WEEKDAYS = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"] as const;

/** 解析 "YYYY-MM-DD" 为本地日期（避免 new Date(iso) 按 UTC 解析造成偏移）。 */
export function parseIsoDate(iso: string): Date {
  const [year, month, day] = iso.split("-").map(Number);
  return new Date(year ?? 1970, (month ?? 1) - 1, day ?? 1);
}

const pad2 = (n: number): string => String(n).padStart(2, "0");

/** 本地 Date → "YYYY-MM-DD"。 */
export function isoOf(d: Date): string {
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
}

/** "YYYY-MM-DD" 加减天数（按本地日历，跨月 / 跨年 / 夏令时安全）。 */
export function addDays(iso: string, n: number): string {
  const d = parseIsoDate(iso);
  d.setDate(d.getDate() + n);
  return isoOf(d);
}

/** UTC 时间戳 → 本地日历日期 "YYYY-MM-DD"（今日已完成、回顾口径用）。 */
export function localDateOf(stamp: string): string {
  return isoOf(new Date(stamp));
}

/** UTC 时间戳 → 本地 "M 月 D 日 HH:MM"（详情里的创建 / 更新时间）。 */
export function fmtStamp(stamp: string): string {
  const d = new Date(stamp);
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日 ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

/** UTC 时间戳 → 本地 "YYYY 年 M 月 D 日 HH:MM"（最近一次备份成功时间等）。 */
export function fmtStampFull(stamp: string): string {
  const d = new Date(stamp);
  return `${d.getFullYear()} 年 ${fmtStamp(stamp)}`;
}

/** "12 月 20 日" */
export function fmtMD(iso: string): string {
  const d = parseIsoDate(iso);
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

/** "周日" */
export function weekday(iso: string): string {
  return WEEKDAYS[parseIsoDate(iso).getDay()] ?? "";
}

/** "12 月 20 日 周日" */
export function fmtMDW(iso: string): string {
  return `${fmtMD(iso)} ${weekday(iso)}`;
}

/** 相对日：今天 / 昨天 / 明天，其余为 "M 月 D 日"。 */
export function relDay(iso: string, today: string): string {
  if (iso === today) return "今天";
  const day = 86_400_000;
  const diff = Math.round((parseIsoDate(iso).getTime() - parseIsoDate(today).getTime()) / day);
  if (diff === -1) return "昨天";
  if (diff === 1) return "明天";
  return fmtMD(iso);
}

/** 所在自然周的周一（周一为一周之始；与后端周视图范围一致）。 */
export function weekStart(iso: string): string {
  const offset = (parseIsoDate(iso).getDay() + 6) % 7;
  return addDays(iso, -offset);
}

/** "2026 年 12 月"（计划页周视图标签；传入该周任意一天即可）。 */
export function fmtYearMonth(iso: string): string {
  const d = parseIsoDate(iso);
  return `${d.getFullYear()} 年 ${d.getMonth() + 1} 月`;
}
