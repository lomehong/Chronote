// 集中维护的键盘快捷键清单：`?` 速查面板与各窗口的按键分发共用这一份，避免文案与实现漂移。

export interface ShortcutItem {
  /** 按键逐项展示；同一项内多个键表示「或」。组合键写成一枚按键帽（`Ctrl+N`），不要拆成两项 */
  keys: string[];
  label: string;
}

export interface ShortcutGroup {
  id: string;
  title: string;
  items: ShortcutItem[];
}

/** 修饰键快捷键的动作（技术方案 §25.4、§26.1）。`goto:<page>` 的页面 id 与侧栏 `PageId` 同名。 */
export type ShortcutAction = "new-task" | `goto:${string}` | "toggle-note-mode" | "focus-search" | "open-palette";

export interface ShortcutDef {
  /** 速查面板里显示的按键帽 */
  keys: string[];
  /** 匹配用：不带修饰键的按键名（小写） */
  key: string;
  action: ShortcutAction;
  label: string;
}

const PAGE_LABELS: Record<string, string> = {
  today: "今日",
  tasks: "任务",
  plan: "计划",
  notes: "笔记",
  review: "回顾",
  agent: "助手",
};

/** Ctrl+1 … Ctrl+6 对应的页面，顺序与侧栏一致。 */
export const SHORTCUT_PAGES: readonly string[] = ["today", "tasks", "plan", "notes", "review", "agent"];

/**
 * 修饰键快捷键清单：速查面板的文案与按键分发共用这一份。Ctrl 与 Meta 同义；输入法组字中不响应。
 * 命令面板（技术方案 §26.1）也只是这张表里的一行。
 */
export const SHORTCUTS: readonly ShortcutDef[] = [
  { keys: ["Ctrl+N"], key: "n", action: "new-task", label: "新建任务（聚焦快速录入）" },
  ...SHORTCUT_PAGES.map((page, index) => ({
    keys: [`Ctrl+${index + 1}`],
    key: String(index + 1),
    action: `goto:${page}` as ShortcutAction,
    label: `前往${PAGE_LABELS[page] ?? page}`,
  })),
  { keys: ["Ctrl+E"], key: "e", action: "toggle-note-mode", label: "笔记切换编辑 / 预览" },
  { keys: ["Ctrl+F"], key: "f", action: "focus-search", label: "聚焦搜索" },
  { keys: ["Ctrl+K"], key: "k", action: "open-palette", label: "打开命令面板" },
];

export const SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    id: "global",
    title: "全局",
    items: [
      ...SHORTCUTS.map((shortcut) => ({ keys: [...shortcut.keys], label: shortcut.label })),
      { keys: ["?"], label: "打开 / 关闭这张快捷键速查" },
      { keys: ["Esc"], label: "关闭面板、弹出层或任务详情；取消当前编辑" },
      { keys: ["Tab"], label: "移动焦点；在面板内循环" },
      { keys: ["Shift+Tab"], label: "反向移动焦点" },
      { keys: ["Enter"], label: "提交新建任务、激活按钮或打开当前项" },
      { keys: ["↑", "↓", "←", "→"], label: "在列表、菜单、日历与主题卡之间移动" },
    ],
  },
  {
    id: "quick-add",
    title: "快速录入",
    items: [
      { keys: ["Enter"], label: "创建任务（输入法组字中的回车不提交）" },
      { keys: ["Esc"], label: "任务页新建行为空时收起" },
      { keys: ["今天", "明天", "周五", "下周一", "12月25日"], label: "在任务页新建行输入这些日期词，自动识别计划日期" },
    ],
  },
  {
    id: "detail-notes",
    title: "任务详情与笔记",
    items: [
      { keys: ["Esc"], label: "关闭任务详情；有未保存修改时先询问" },
      { keys: ["Esc"], label: "在笔记编辑区把焦点移到工具行" },
    ],
  },
  {
    id: "settings",
    title: "设置窗口",
    items: [
      { keys: ["←", "→", "↑", "↓"], label: "在外观主题卡之间切换并保存" },
      { keys: ["?"], label: "打开 / 关闭这张快捷键速查" },
    ],
  },
];

/** 输入控件内的按键不当作全局快捷键（例如在任务标题里输入问号）。 */
export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  return target.isContentEditable;
}

/** 是否按下了不带修饰键的 `?`。 */
export function isShortcutHelpKey(e: {
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
}): boolean {
  return e.key === "?" && !e.ctrlKey && !e.metaKey && !e.altKey;
}

/** 按键事件里与快捷键判定有关的字段。 */
export interface ShortcutKeyEvent {
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  isComposing?: boolean;
}

/** 这个按键事件对应的快捷键动作；不是清单里的组合键时返回 null。 */
export function matchShortcut(e: ShortcutKeyEvent): ShortcutAction | null {
  if (e.isComposing || e.altKey || e.shiftKey) return null;
  if (!(e.ctrlKey || e.metaKey)) return null;
  const pressed = e.key.toLowerCase();
  const found = SHORTCUTS.find((shortcut) => shortcut.key === pressed);
  return found ? found.action : null;
}
