// 已保存的搜索 / 智能视图（§33，纯逻辑）：把「搜索词 + 笔记本 + 标签 + 日期」的组合存成一个命名视图。
// 存在 `meta.saved_searches`（JSON 数组文本），后端只校验形状；这里的解析对坏数据容错（丢弃不合法项）。

import {
  dateFilterActive,
  dateFilterLabel,
  normalizeDateFilter,
  type NoteDateFilter,
} from "./noteFilter.ts";

/** 一个已保存的搜索。 */
export interface SavedSearch {
  id: string;
  name: string;
  /** 搜索词（空串 = 不按词搜；恢复时写回搜索框，走正常的搜索调度） */
  query: string;
  /** 笔记本 id；null = 不限 */
  notebookId: string | null;
  /** 标签名（分层标签按前缀包含子标签）；null = 不限 */
  tagName: string | null;
  date: NoteDateFilter;
}

/** 当前笔记页的筛选状态（用来判断某个已保存搜索是否正生效 -> 侧栏高亮）。 */
export interface SavedSearchState {
  query: string;
  notebookId: string | null;
  tagName: string | null;
  date: NoteDateFilter;
}

/** 解析 meta.saved_searches 的文本；坏 JSON、非数组、不合法项一律丢弃（不抛异常）。 */
export function parseSavedSearches(text: string): SavedSearch[] {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return [];
  }
  if (!Array.isArray(raw)) return [];
  const out: SavedSearch[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const o = item as Record<string, unknown>;
    const id = typeof o.id === "string" ? o.id.trim() : "";
    const name = typeof o.name === "string" ? o.name.trim() : "";
    if (id === "" || name === "") continue;
    out.push({
      id,
      name,
      query: typeof o.query === "string" ? o.query : "",
      notebookId: typeof o.notebookId === "string" && o.notebookId !== "" ? o.notebookId : null,
      tagName: typeof o.tagName === "string" && o.tagName !== "" ? o.tagName : null,
      date: normalizeDateFilter(o.date),
    });
  }
  return out;
}

/** 序列化成写入 meta.saved_searches 的 JSON 文本。 */
export function serializeSavedSearches(list: readonly SavedSearch[]): string {
  return JSON.stringify(
    list.map((s) => ({
      id: s.id,
      name: s.name,
      query: s.query,
      notebookId: s.notebookId,
      tagName: s.tagName,
      date: normalizeDateFilter(s.date),
    })),
  );
}

function dateKey(date: NoteDateFilter): string {
  return [date.field, date.kind, date.from, date.to].join("|");
}

/** 已保存的搜索是否与当前筛选状态完全一致（用于侧栏高亮）。 */
export function matchesSavedSearch(saved: SavedSearch, current: SavedSearchState): boolean {
  return (
    saved.query === current.query &&
    saved.notebookId === current.notebookId &&
    saved.tagName === current.tagName &&
    dateKey(saved.date) === dateKey(current.date)
  );
}

/** 已保存搜索的一行说明（侧栏 tooltip 与管理面板）：`工作 · #AI · 本年（按更新） · 搜“复盘”`。 */
export function describeSavedSearch(
  saved: SavedSearch,
  notebooks: readonly { id: string; name: string }[],
): string {
  const parts: string[] = [];
  if (saved.notebookId !== null) {
    const notebook = notebooks.find((nb) => nb.id === saved.notebookId);
    parts.push(notebook ? notebook.name : "已删除的笔记本");
  }
  if (saved.tagName !== null) parts.push(`#${saved.tagName}`);
  if (dateFilterActive(saved.date)) parts.push(dateFilterLabel(saved.date, ""));
  if (saved.query.trim() !== "") parts.push(`搜“${saved.query.trim()}”`);
  return parts.length > 0 ? parts.join(" · ") : "全部笔记";
}

/** 新建一个已保存搜索的 id（本地生成即可，后端不校验格式）。 */
export function newSavedSearchId(): string {
  return `s-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}
