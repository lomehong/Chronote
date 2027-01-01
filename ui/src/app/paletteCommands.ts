// 命令面板的命令清单（技术方案 §26.1）：纯函数，把 App 的处理函数配成可搜索的命令。
// 这里不持有状态、不做判定；每个命令只是「一个名字 + 一个要调用的处理函数」。

import type { PaletteCommand } from "../palette/paletteLogic.ts";
import type { ThemePref } from "../shared/contract.ts";
import type { PageId } from "./Sidebar.tsx";

export interface PaletteHandlers {
  gotoPage: (page: PageId) => void;
  /** 聚焦快速录入（任务页先展开新建行） */
  newTask: () => void;
  newNote: () => void;
  /** 打开快速捕获窗 */
  openCapture: () => void;
  focusSearch: () => void;
  setTheme: (theme: ThemePref) => void;
  openSettings: (view: PaletteSettingsView) => void;
  /** 立即创建一份本地快照 */
  createSnapshotNow: () => void;
  openShortcuts: () => void;
  /** 打开「保存当前搜索为视图」面板（§33） */
  saveCurrentSearch: () => void;
  /** 打开已保存的搜索管理面板（§33） */
  manageSavedSearches: () => void;
}

/** 设置窗口的分区 id（与 SettingsApp 的 SettingsView、Rust `open_settings` 的校验一致）。 */
export type PaletteSettingsView =
  | "general"
  | "data"
  | "trash"
  | "appearance"
  | "agent"
  | "about";

const PAGES: readonly { page: PageId; label: string; keywords: readonly string[] }[] = [
  { page: "today", label: "前往今日", keywords: ["切换页面", "今天", "today"] },
  { page: "tasks", label: "前往任务", keywords: ["切换页面", "tasks"] },
  { page: "plan", label: "前往计划", keywords: ["切换页面", "日历", "plan"] },
  { page: "notes", label: "前往笔记", keywords: ["切换页面", "notes"] },
  { page: "review", label: "前往回顾", keywords: ["切换页面", "统计", "review"] },
  { page: "agent", label: "前往助手", keywords: ["切换页面", "AI", "对话", "agent"] },
];

const THEMES: readonly { theme: ThemePref; label: string; keywords: readonly string[] }[] = [
  { theme: "light", label: "外观：浅色", keywords: ["主题", "浅色", "light"] },
  { theme: "dark", label: "外观：深色", keywords: ["主题", "深色", "dark"] },
  { theme: "system", label: "外观：跟随系统", keywords: ["主题", "自动", "system"] },
];

const SETTINGS: readonly { view: PaletteSettingsView; label: string; keywords: readonly string[] }[] = [
  { view: "general", label: "打开设置：常规", keywords: ["偏好设置", "托盘"] },
  { view: "data", label: "打开设置：数据管理", keywords: ["备份", "快照", "导出"] },
  { view: "trash", label: "打开设置：回收站", keywords: ["删除", "trash"] },
  { view: "appearance", label: "打开设置：外观", keywords: ["主题"] },
  { view: "agent", label: "打开设置：助手", keywords: ["模型", "AI", "MCP"] },
  // 2026-12-26 起设置里「更新」并入「关于」：更新 / 升级 / 版本都搜到关于这一条。
  { view: "about", label: "打开设置：关于", keywords: ["版本", "about", "更新", "升级", "update"] },
];

/** 命令清单（顺序即无输入时的显示顺序）。 */
export function buildPaletteCommands(handlers: PaletteHandlers): PaletteCommand[] {
  return [
    ...PAGES.map(
      (entry): PaletteCommand => ({
        id: `goto:${entry.page}`,
        label: entry.label,
        keywords: entry.keywords,
        run: () => handlers.gotoPage(entry.page),
      }),
    ),
    { id: "new-task", label: "新建任务", keywords: ["添加任务", "快速录入"], run: handlers.newTask },
    { id: "new-note", label: "新建笔记", keywords: ["写笔记", "记一笔"], run: handlers.newNote },
    { id: "capture", label: "快速捕获", keywords: ["热键", "捕获", "小窗"], run: handlers.openCapture },
    { id: "focus-search", label: "聚焦搜索", keywords: ["查找"], run: handlers.focusSearch },
    ...THEMES.map(
      (entry): PaletteCommand => ({
        id: `theme:${entry.theme}`,
        label: entry.label,
        keywords: entry.keywords,
        run: () => handlers.setTheme(entry.theme),
      }),
    ),
    ...SETTINGS.map(
      (entry): PaletteCommand => ({
        id: `settings:${entry.view}`,
        label: entry.label,
        keywords: entry.keywords,
        run: () => handlers.openSettings(entry.view),
      }),
    ),
    {
      id: "save-search",
      label: "保存当前搜索为视图…",
      keywords: ["智能视图", "筛选", "保存搜索"],
      run: handlers.saveCurrentSearch,
    },
    {
      id: "manage-saved-searches",
      label: "管理已保存的搜索…",
      keywords: ["智能视图", "删除", "视图"],
      run: handlers.manageSavedSearches,
    },
    { id: "snapshot-now", label: "立即创建本地快照", keywords: ["备份"], run: handlers.createSnapshotNow },
    { id: "shortcuts", label: "打开快捷键速查", keywords: ["快捷键", "帮助", "?"], run: handlers.openShortcuts },
  ];
}
