// 笔记工作区的上下文菜单模型：各区域共享同一浮层，命令按对象收敛，危险项沉底。
import type { MenuItem, MenuPoint } from "../shared/FloatLayer.tsx";

export const notebookMenuItems = (): MenuItem[] => [
  { label: "新建笔记", action: "new-note", icon: "plus" },
  { label: "重命名", action: "rename", icon: "pencil" },
  { label: "删除笔记本", action: "delete", danger: true, icon: "trash", separatorBefore: true },
];

export const noteMenuItems = (): MenuItem[] => [
  { label: "打开笔记", action: "open", icon: "doc" },
  { label: "移动到其他笔记本…", action: "move", icon: "book" },
  { label: "编辑标签…", action: "tags", icon: "tag" },
  { label: "导出为 Markdown…", action: "export", icon: "backup", separatorBefore: true },
  { label: "移入回收站", action: "trash", danger: true, icon: "trash", separatorBefore: true },
];

export const tagMenuItems = (): MenuItem[] => [
  { label: "查看带此标签的笔记", action: "filter", icon: "search" },
  { label: "管理标签", action: "manage", icon: "settings" },
];

export const savedSearchMenuItems = (): MenuItem[] => [
  { label: "应用此视图", action: "apply", icon: "search" },
  { label: "管理已保存的搜索", action: "manage", icon: "settings" },
];

export const railMenuItems = (hasSavedSearches: boolean): MenuItem[] => [
  { label: "新建笔记本", action: "new-notebook", icon: "plus" },
  { label: "新建笔记", action: "new-note", icon: "doc" },
  { label: "管理标签", action: "manage-tags", icon: "settings", separatorBefore: true },
  ...(hasSavedSearches
    ? [{ label: "管理已保存的搜索", action: "manage-saved", icon: "search" } satisfies MenuItem]
    : []),
];

export const noteListMenuItems = (): MenuItem[] => [
  { label: "新建笔记", action: "new-note", icon: "plus" },
];

/** 鼠标右键按指针位置展开；键盘入口仍挂在当前行上。 */
export function menuPointFromMouse(event: { clientX: number; clientY: number }): MenuPoint {
  return { x: event.clientX, y: event.clientY };
}

/** Windows / macOS 键盘的标准上下文菜单入口。 */
export function isContextMenuKey(event: { key: string; shiftKey: boolean }): boolean {
  return event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);
}
