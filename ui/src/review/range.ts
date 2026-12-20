// 回顾范围（P-05，技术方案 4.5 / 产品 8.1）：最近七天 = 结束日及之前六天；自然周 = 所在周的周一至周日。
// 纯函数（日期只按本地日历处理），供 App 编排与单测使用；列表与数字口径在后端 views::review。

import { addDays, fmtMD, weekStart } from "../shared/format.ts";

export type ReviewRangeMode = "recent7" | "week";

export interface ReviewRange {
  from: string;
  to: string;
}

/** anchor 在「最近七天」里是结束日（默认今天）；在「自然周」里是所在周的任意一天。 */
export function reviewRange(mode: ReviewRangeMode, anchor: string, today: string): ReviewRange {
  if (mode === "week") {
    const start = weekStart(anchor || today);
    return { from: start, to: addDays(start, 6) };
  }
  const end = anchor || today;
  return { from: addDays(end, -6), to: end };
}

/** 工具栏范围标签：`12 月 14 日 – 12 月 20 日`。 */
export function reviewRangeLabel(from: string, to: string): string {
  return `${fmtMD(from)} – ${fmtMD(to)}`;
}

/** 回到默认范围按钮文案。 */
export function reviewResetLabel(mode: ReviewRangeMode): string {
  return mode === "recent7" ? "回到最近七天" : "回到本周";
}

/** 上一段 / 下一段的无障碍名称。 */
export function reviewShiftLabels(mode: ReviewRangeMode): { prev: string; next: string } {
  return mode === "recent7" ? { prev: "前七天", next: "后七天" } : { prev: "上一周", next: "下一周" };
}
