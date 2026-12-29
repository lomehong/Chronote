// 笔记页的范围筛选（§31，纯客户端）：笔记本 × 标签的组合过滤与界面文案。
// 口径说明：列表与搜索的排序、全文搜索都在存储层 / core 定好，这里只按范围筛、不重排。
// 行上的 notebook_id / tags 在旧数据（v0.2.11 之前的 JSON）里可能缺省 —— 视为「无归属、无标签」。

/** 笔记行的最小形状（NoteListRow / NoteSummary / Note 都满足）。 */
export interface NoteScopeRow {
  id: string;
  title: string;
  /** 所属笔记本 id；缺省（旧 JSON）= 无归属 */
  notebook_id?: string;
  /** 标签名；缺省（旧 JSON）= 没有标签 */
  tags?: string[];
}

/** 当前范围：null = 全部。tagName 是标签名（行上带的是名字不是 id）。 */
export interface NoteScope {
  notebookId: string | null;
  tagName: string | null;
}

/** 是否命中当前范围（单个行的判定，供过滤与高亮复用）。 */
export function noteInScope(row: NoteScopeRow, scope: NoteScope): boolean {
  if (scope.notebookId !== null && (row.notebook_id ?? "") !== scope.notebookId) {
    return false;
  }
  if (scope.tagName !== null && !(row.tags ?? []).includes(scope.tagName)) {
    return false;
  }
  return true;
}

/** 按范围过滤；顺序保持输入顺序（排序已在后端定好）。 */
export function filterNotes<Row extends NoteScopeRow>(
  rows: readonly Row[],
  scope: NoteScope,
): Row[] {
  if (scope.notebookId === null && scope.tagName === null) {
    return [...rows];
  }
  return rows.filter((row) => noteInScope(row, scope));
}

/** 列表头的范围说明：`全部笔记`、`笔记本名`、`#标签名`；组合用「 · 」连（只选标签时不带前缀）。 */
export function scopeLabel(
  scope: NoteScope,
  notebooks: readonly { id: string; name: string }[],
): string {
  if (scope.notebookId === null && scope.tagName === null) {
    return "全部笔记";
  }
  const parts: string[] = [];
  if (scope.notebookId !== null) {
    const notebook = notebooks.find((nb) => nb.id === scope.notebookId);
    parts.push(notebook ? notebook.name : "笔记本");
  }
  if (scope.tagName !== null) {
    parts.push(`#${scope.tagName}`);
  }
  return parts.join(" · ");
}

/** 新建笔记的目标笔记本：选中了笔记本就进它；选「全部」或按标签筛时进默认笔记本。
 *  默认笔记本缺失（异常数据）时回落到第一个笔记本。 */
export function targetNotebookId(
  scope: NoteScope,
  notebooks: readonly { id: string; name: string }[],
): string | null {
  if (scope.notebookId !== null) return scope.notebookId;
  return notebooks[0]?.id ?? null;
}

/** 笔记本显示名：按 id 找不到（如刚删除）时显示占位。 */
export function notebookNameOf(
  notebookId: string | null | undefined,
  notebooks: readonly { id: string; name: string }[],
): string {
  if (!notebookId) return "";
  return notebooks.find((nb) => nb.id === notebookId)?.name ?? "笔记本";
}
