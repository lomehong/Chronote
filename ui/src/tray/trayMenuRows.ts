// 托盘右键菜单的条目与键盘导航（纯逻辑，便于单测）。界面在 TrayMenuApp.tsx，动作 id 与应用壳 tray.rs 一致：
// show / quick-add / goto:<page> / settings / quit。

export type TrayMenuChild = { id: string; label: string };
export type TrayMenuRow =
  | { kind: "item"; id: string; label: string }
  | { kind: "sep" }
  | { kind: "group"; label: string; children: TrayMenuChild[] };

/** 「前往」的页面：id 与 PageId 一致。 */
export const TRAY_MENU_PAGES: ReadonlyArray<readonly [page: string, label: string]> = [
  ["today", "今日"],
  ["tasks", "任务"],
  ["plan", "计划"],
  ["notes", "笔记"],
  ["review", "回顾"],
  ["agent", "助手"],
];

export const TRAY_MENU_ROWS: readonly TrayMenuRow[] = [
  { kind: "item", id: "show", label: "显示主窗口" },
  { kind: "item", id: "quick-add", label: "新建任务…" },
  { kind: "sep" },
  {
    kind: "group",
    label: "前往",
    children: TRAY_MENU_PAGES.map(([page, label]) => ({ id: `goto:${page}`, label })),
  },
  { kind: "sep" },
  { kind: "item", id: "settings", label: "设置…" },
  { kind: "sep" },
  { kind: "item", id: "quit", label: "退出时简" },
];

/** 可以聚焦 / 选中的条目（分隔线不算）；「前往」展开时它的子项紧跟在它后面。 */
export type TrayMenuFocusable =
  | { kind: "item"; id: string; label: string }
  | { kind: "group"; label: string }
  | { kind: "child"; id: string; label: string };

export function trayMenuFocusables(
  rows: readonly TrayMenuRow[],
  expanded: boolean,
): TrayMenuFocusable[] {
  const out: TrayMenuFocusable[] = [];
  for (const row of rows) {
    if (row.kind === "item") out.push({ kind: "item", id: row.id, label: row.label });
    else if (row.kind === "group") {
      out.push({ kind: "group", label: row.label });
      if (expanded) for (const child of row.children) out.push({ kind: "child", ...child });
    }
  }
  return out;
}

export type TrayMenuKey = "ArrowDown" | "ArrowUp" | "Home" | "End";

/** 方向键 / Home / End 移动焦点：首尾循环。`count` 为 0 时停在 0。 */
export function trayMenuMove(index: number, count: number, key: TrayMenuKey): number {
  if (count <= 0) return 0;
  const current = Math.min(Math.max(index, 0), count - 1);
  switch (key) {
    case "ArrowDown":
      return (current + 1) % count;
    case "ArrowUp":
      return (current + count - 1) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
  }
}
