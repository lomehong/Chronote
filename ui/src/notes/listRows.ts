// 笔记列表行对象复用（P1）：默认列表刷新时，未变化的行保持同一对象引用，
// 让 React.memo 的列表项跳过重渲染；排序与成员仍完全由后端/core 决定，这里不重排。

import type { NoteListRow } from "../shared/contract.ts";

/** 展示行：笔记列表项真正用到的字段。 */
export interface NoteListDisplayRow {
  id: string;
  title: string;
  /** 摘录（空笔记显示占位文字） */
  meta: string;
  updatedAt: string;
}

function sameNames(a?: readonly string[], b?: readonly string[]): boolean {
  const x = a ?? [];
  const y = b ?? [];
  return x.length === y.length && x.every((name, i) => name === y[i]);
}

function sameRow(a: NoteListRow, b: NoteListRow): boolean {
  return (
    a.id === b.id &&
    a.title === b.title &&
    a.created_at === b.created_at &&
    a.updated_at === b.updated_at &&
    a.excerpt === b.excerpt &&
    // 归属与标签变了（移动 / 打标签不改动 updated_at）必须换新对象，否则范围筛选读到旧数据
    (a.notebook_id ?? "") === (b.notebook_id ?? "") &&
    sameNames(a.tags, b.tags)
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

/**
 * 后端行 → 列表展示行（§35）：同一个后端行对象始终映射到同一个展示行对象。
 * 配合 reuseNoteRows（未变的后端行保持引用），列表刷新后只有真正变化的行会换对象，
 * React.memo 的列表项才真的跳得过；WeakMap 以行对象为键，行被换掉后缓存项自然回收。
 */
export function projectListRows(
  rows: readonly NoteListRow[],
  cache: WeakMap<NoteListRow, NoteListDisplayRow>,
): NoteListDisplayRow[] {
  return rows.map((row) => {
    let display = cache.get(row);
    if (!display) {
      display = { id: row.id, title: row.title, meta: row.excerpt || "空笔记", updatedAt: row.updated_at };
      cache.set(row, display);
    }
    return display;
  });
}
