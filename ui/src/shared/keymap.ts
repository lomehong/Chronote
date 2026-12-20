// 集中维护的键盘快捷键清单：`?` 速查面板与各窗口的按键分发共用这一份，避免文案与实现漂移。

export interface ShortcutItem {
  /** 按键 / 组合键逐项展示；同一项内多个键表示「或」 */
  keys: string[];
  label: string;
}

export interface ShortcutGroup {
  id: string;
  title: string;
  items: ShortcutItem[];
}

export const SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    id: "global",
    title: "全局",
    items: [
      { keys: ["?"], label: "打开 / 关闭这张快捷键速查" },
      { keys: ["Esc"], label: "关闭面板、弹出层或任务详情；取消当前编辑" },
      { keys: ["Tab"], label: "移动焦点；在面板内循环" },
      { keys: ["Shift", "Tab"], label: "反向移动焦点" },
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
