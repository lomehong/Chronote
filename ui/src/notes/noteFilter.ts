// 笔记页的范围筛选（§31；§33 起加分层标签前缀匹配与日期筛选，纯客户端）：笔记本 × 标签 × 日期。
// 口径说明：列表与搜索的排序、全文搜索都在存储层 / core 定好，这里只按范围筛、不重排。
// 行上的 notebook_id / tags 在旧数据（v0.2.11 之前的 JSON）里可能缺省 —— 视为「无归属、无标签」。

import { localDateOf } from "../shared/format.ts";

/** 笔记行的最小形状（NoteListRow / NoteSummary / Note 都满足）。 */
export interface NoteScopeRow {
  id: string;
  title: string;
  /** 所属笔记本 id；缺省（旧 JSON）= 无归属 */
  notebook_id?: string;
  /** 标签名；缺省（旧 JSON）= 没有标签 */
  tags?: string[];
  /** UTC 时间戳（日期筛选用）；缺省视为没有日期 */
  created_at?: string;
  updated_at?: string;
}

/** 日期筛选的维度（§33）：按更新时间还是创建时间 */
export type NoteDateField = "updated" | "created";

/** 日期筛选的预设（§33）：任意时间 / 本年 / 去年 / 自定义区间 */
export type NoteDateKind = "any" | "thisYear" | "lastYear" | "custom";

/** 日期筛选（§33，纯客户端按本地日历日期过滤） */
export interface NoteDateFilter {
  field: NoteDateField;
  kind: NoteDateKind;
  /** custom：起始本地日期 YYYY-MM-DD（含；空串 = 不限） */
  from: string;
  /** custom：结束本地日期 YYYY-MM-DD（含；空串 = 不限） */
  to: string;
}

/** 不筛日期（缺省） */
export const NO_DATE_FILTER: NoteDateFilter = { field: "updated", kind: "any", from: "", to: "" };

/** 把来路不明的对象（已保存搜索里的 date 字段）收敛成合法的 NoteDateFilter。 */
export function normalizeDateFilter(raw: unknown): NoteDateFilter {
  const o = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const field: NoteDateField = o.field === "created" ? "created" : "updated";
  const kind: NoteDateKind =
    o.kind === "thisYear" || o.kind === "lastYear" || o.kind === "custom" ? o.kind : "any";
  const iso = (v: unknown): string =>
    typeof v === "string" && /^\d{4}-\d{2}-\d{2}$/.test(v) ? v : "";
  return { field, kind, from: iso(o.from), to: iso(o.to) };
}

/** 日期筛选是否生效（kind 不是「任意时间」）。 */
export function dateFilterActive(date: NoteDateFilter | undefined): boolean {
  return !!date && date.kind !== "any";
}

/** 日期筛选的面板文案：`任意时间` / `本年（按更新）` / `2026-01-01 ~ 2026-02-01（按创建）`。 */
export function dateFilterLabel(date: NoteDateFilter | undefined, _today: string): string {
  if (!date || date.kind === "any") return "任意时间";
  const base =
    date.kind === "thisYear"
      ? "本年"
      : date.kind === "lastYear"
        ? "去年"
        : date.from !== "" && date.to !== ""
          ? `${date.from} ~ ${date.to}`
          : date.from !== ""
            ? `${date.from} 起`
            : date.to !== ""
              ? `截至 ${date.to}`
              : "自定义";
  return `${base}（按${date.field === "created" ? "创建" : "更新"}）`;
}

/** 一篇笔记是否落在日期筛选内。`today` 是本地今天 YYYY-MM-DD（本年 / 去年按它算）。 */
export function noteInDateFilter(
  row: { created_at?: string; updated_at?: string },
  date: NoteDateFilter,
  today: string,
): boolean {
  if (date.kind === "any") return true;
  const stamp = date.field === "created" ? row.created_at : row.updated_at;
  if (!stamp) return false;
  const day = localDateOf(stamp);
  if (date.kind === "thisYear") return today !== "" && day.slice(0, 4) === today.slice(0, 4);
  if (date.kind === "lastYear") {
    if (today === "") return false;
    return day.slice(0, 4) === String(Number(today.slice(0, 4)) - 1);
  }
  if (date.from !== "" && day < date.from) return false;
  if (date.to !== "" && day > date.to) return false;
  return true;
}

/** 分层标签（§33）：标签 `tag` 是否落在选中的标签范围 `scopeTag` 内——相等，或按 `/` 段是其子孙。
 *  选父标签 `AI` 命中 `AI/硬件`；选 `AI/硬` 不命中 `AI/硬件`（按段匹配，不做字符串前缀）。 */
export function tagInScope(tag: string, scopeTag: string): boolean {
  return tag === scopeTag || tag.startsWith(`${scopeTag}/`);
}

/** 当前范围：null = 全部。tagName 是标签名（行上带的是名字不是 id）。 */
export interface NoteScope {
  notebookId: string | null;
  tagName: string | null;
  /** 日期筛选（§33）；缺省 = 任意时间 */
  date?: NoteDateFilter;
}

/** 是否命中当前范围（单个行的判定，供过滤与高亮复用）。 */
export function noteInScope(row: NoteScopeRow, scope: NoteScope, today = ""): boolean {
  if (scope.notebookId !== null && (row.notebook_id ?? "") !== scope.notebookId) {
    return false;
  }
  if (scope.tagName !== null && !(row.tags ?? []).some((tag) => tagInScope(tag, scope.tagName!))) {
    return false;
  }
  if (scope.date && !noteInDateFilter(row, scope.date, today)) {
    return false;
  }
  return true;
}

/** 按范围过滤；顺序保持输入顺序（排序已在后端定好）。 */
export function filterNotes<Row extends NoteScopeRow>(
  rows: readonly Row[],
  scope: NoteScope,
  today = "",
): Row[] {
  if (scope.notebookId === null && scope.tagName === null && !dateFilterActive(scope.date)) {
    return [...rows];
  }
  return rows.filter((row) => noteInScope(row, scope, today));
}

/** 列表头的范围说明：`全部笔记`、`笔记本名`、`#标签名`；组合用「 · 」连（只选标签时不带前缀）。
 *  选了有子标签的父标签时加「（含子标签）」（§33）。日期筛选在单独的日历芯片里显示。 */
export function scopeLabel(
  scope: NoteScope,
  notebooks: readonly { id: string; name: string }[],
  tags: readonly { name: string }[] = [],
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
    const hasChildren = tags.some((t) => t.name.startsWith(`${scope.tagName}/`));
    parts.push(hasChildren ? `#${scope.tagName}（含子标签）` : `#${scope.tagName}`);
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
