// 双向关联的前端小工具（5.3）：只做标识匹配，成员 / 排序口径仍在 chronote-core（view_task_links / view_note_links）。

import type { Link } from "./contract.ts";

/** 某一对任务 ↔ 笔记是否已经关联（5.3-4；与 core `link::is_linked` 同义）。 */
export function isLinked(links: readonly Link[], taskId: string, noteId: string): boolean {
  return links.some((l) => l.task_id === taskId && l.note_id === noteId);
}

/** 选择器标题过滤（7.4-2）：去首尾空白、拉丁字母不区分大小写；空查询匹配全部。 */
export function matchesTitle(title: string, query: string): boolean {
  const q = query.trim().toLowerCase();
  return q === "" || title.toLowerCase().includes(q);
}
