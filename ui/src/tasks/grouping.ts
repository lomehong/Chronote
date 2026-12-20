// 任务页的展示分组（ui-design v0.3 §7.2）：只做展示分段，筛选与排序由后端视图投影决定。
// - 无搜索、无「未安排」筛选：未完成按日期分成「未安排 / 有日期」两段；已完成单独成段；
// - 有搜索或「未安排」筛选：平铺成一张卡。

import type { TaskQuery, TaskRow, TasksView } from "../shared/contract.ts";

export interface TaskSection {
  key: string;
  title: string;
  rows: TaskRow[];
  showDate: boolean;
}

export function taskSections(
  view: TasksView,
  filter: TaskQuery,
): { flat: boolean; sections: TaskSection[] } {
  const searching = filter.search.trim() !== "";
  if (searching || filter.unscheduled) {
    return { flat: true, sections: [{ key: "flat", title: "", rows: view.rows, showDate: true }] };
  }
  const open = view.rows.filter((r) => r.status === "todo");
  const done = view.rows.filter((r) => r.status === "done");
  const sections: TaskSection[] = [];
  if (filter.status !== "done") {
    const undated = open.filter((r) => r.planned_date === null);
    const dated = open.filter((r) => r.planned_date !== null);
    if (undated.length > 0) {
      sections.push({ key: "undated", title: "未安排", rows: undated, showDate: false });
    }
    if (dated.length > 0) {
      sections.push({ key: "dated", title: "有日期", rows: dated, showDate: true });
    }
  }
  if (filter.status !== "todo" && done.length > 0) {
    sections.push({ key: "done", title: "已完成", rows: done, showDate: true });
  }
  return { flat: false, sections };
}
