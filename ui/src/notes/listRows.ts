// 笔记列表行对象复用（P1）：默认列表刷新时，未变化的行保持同一对象引用，
// 让 React.memo 的列表项跳过重渲染；排序与成员仍完全由后端/core 决定，这里不重排。

import type { NoteListRow } from "../shared/contract.ts";

function sameRow(a: NoteListRow, b: NoteListRow): boolean {
  return (
    a.id === b.id &&
    a.title === b.title &&
    a.created_at === b.created_at &&
    a.updated_at === b.updated_at &&
    a.excerpt === b.excerpt
  );
}

/** 按新列表顺序返回行；字段完全相同的行复用旧对象。 */
export function reuseNoteRows(
  previous: readonly NoteListRow[],
  next: readonly NoteListRow[],
): NoteListRow[] {
  const byId = new Map<string, NoteListRow>();
  for (const row of previous) {
    byId.set(row.id, row);
  }
  return next.map((row) => {
    const old = byId.get(row.id);
    return old && sameRow(old, row) ? old : row;
  });
}
