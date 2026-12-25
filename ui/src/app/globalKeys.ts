// 全局键盘分发（技术方案 §25.7）：从 App.tsx 拆出，逻辑不变。
// 这里不持有任何状态——每次按键时 App 把「当前是什么局面」和「能做什么动作」交进来，
// 本模块只决定这一下按键该由谁处理。新的键盘入口（命令面板）也从这里接入。
//
// 优先级（前者拦住就不再往下走）：
//   助手确认卡片 → 浮层（弹出菜单 / 日历 / 选择器 / 新建表单）→ 面板（Sheet）→ 修饰键快捷键
//   → `?` 速查 → 笔记编辑区 Esc → 任务详情 Esc。
// `?` 速查面板与命令面板（§26.1）开着时这里直接返回：它们各自接管全部按键。

import { isShown } from "../shared/dom.ts";
import { isEditableTarget, isShortcutHelpKey, matchShortcut, type ShortcutAction } from "../shared/keymap.ts";

/** 浮层当前的局面：种类，以及新建关联任务的「表单 / 选日期」模式。 */
export interface GlobalKeyFloat {
  kind: string;
  mode?: string;
}

export interface GlobalKeyDeps {
  /** `?` 速查面板开着时其它按键都交给它 */
  shortcutsOpen: boolean;
  /** 命令面板开着时按键都由它自己的输入框接管（技术方案 §26.1） */
  paletteOpen: boolean;
  /** 等待用户决定的高风险操作（非空时只响应 Esc） */
  confirmations: ReadonlyArray<{ id: string }>;
  /** 当前打开的浮层；没有为 null */
  float: GlobalKeyFloat | null;
  /** 当前打开的面板 */
  sheetOpen: boolean;
  /** 任务详情侧栏是否打开 */
  detailOpen: boolean;
  /** 当前页面 id（与侧栏 `PageId` 同名） */
  page: string;
  answerAgentConfirm: (id: string, allow: boolean) => void;
  closeFloat: (restoreFocus: boolean) => void;
  closeSheet: () => void;
  closeDetail: () => void;
  openShortcuts: () => void;
  /** 修饰键快捷键的动作落地 */
  runShortcut: (action: ShortcutAction) => void;
}

type PickerTarget = HTMLElement;

/** 在 `items` 里把焦点从 `active` 移到方向键所指的下一项。 */
function moveFocus(
  items: PickerTarget[],
  active: HTMLElement | null,
  key: string,
  calendarLike: boolean,
): void {
  if (items.length === 0) return;
  const index = items.indexOf(active as HTMLElement);
  let nextIndex: number;
  if (index < 0) {
    nextIndex = 0;
  } else if (calendarLike) {
    const step = key === "ArrowLeft" ? -1 : key === "ArrowRight" ? 1 : key === "ArrowUp" ? -7 : 7;
    nextIndex = Math.max(0, Math.min(items.length - 1, index + step));
  } else {
    const forward = key === "ArrowDown" || key === "ArrowRight";
    nextIndex = (index + (forward ? 1 : -1) + items.length) % items.length;
  }
  items[nextIndex]?.focus();
}

export function handleGlobalKey(e: KeyboardEvent, deps: GlobalKeyDeps): void {
  if (deps.shortcutsOpen || deps.paletteOpen) return;
  const key = e.key;
  const active = document.activeElement as HTMLElement | null;
  if (deps.confirmations.length > 0) {
    if (key === "Escape") {
      e.preventDefault();
      const first = deps.confirmations[0];
      if (first) deps.answerAgentConfirm(first.id, false);
    }
    return;
  }
  const float = deps.float;
  if (float) {
    if (key === "Escape") {
      e.preventDefault();
      deps.closeFloat(true);
      return;
    }
    // 新建任务 / 新建关联任务表单：Enter 提交与 Tab 表单内循环由表单自己处理。
    if (float.kind === "newTask") return;
    if (float.kind === "linkedTask" && float.mode === "form") return;
    if (key === "Tab") {
      deps.closeFloat(false);
      return;
    }
    if (["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight"].includes(key)) {
      if (float.kind === "schedule" || float.kind === "linkPicker") {
        // 选择器：只在 ↑ ↓ 时移动（输入框内 ← → 留给光标）；从输入框按 ↓ 进第一项、↑ 到末项。
        if (key !== "ArrowDown" && key !== "ArrowUp") return;
        const items = Array.from(document.querySelectorAll<HTMLElement>(".float button.picker-item")).filter((el) =>
          isShown(el),
        );
        if (items.length === 0) return;
        e.preventDefault();
        const index = items.indexOf(active as HTMLElement);
        const nextIndex =
          index < 0
            ? key === "ArrowDown"
              ? 0
              : items.length - 1
            : (index + (key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
        items[nextIndex]?.focus();
        return;
      }
      const calendarLike = float.kind === "calendar" || (float.kind === "linkedTask" && float.mode === "date");
      const selector = float.kind === "menu" ? '.float .menu-item:not([aria-disabled="true"])' : ".float .cal-day";
      const items = Array.from(document.querySelectorAll<HTMLElement>(selector)).filter((el) => isShown(el));
      if (items.length > 0) {
        e.preventDefault();
        moveFocus(items, active, key, calendarLike);
      }
    }
    return;
  }
  if (deps.sheetOpen) {
    if (key === "Escape") {
      e.preventDefault();
      deps.closeSheet();
    }
    return;
  }
  const shortcut = matchShortcut(e);
  if (shortcut) {
    // 修饰键快捷键（技术方案 §25.4）：一律 preventDefault，不给 WebView2 自带的快捷行为留机会。
    e.preventDefault();
    deps.runShortcut(shortcut);
    return;
  }
  if (isShortcutHelpKey(e) && !isEditableTarget(active)) {
    e.preventDefault();
    deps.openShortcuts();
    return;
  }
  if (key === "Escape" && deps.page === "notes" && active?.id === "note-editor") {
    // 笔记编辑区 Esc：焦点移到工具行（当前模式分段），不丢内容（ui-design §9）。
    e.preventDefault();
    const tool = document.querySelector<HTMLElement>('.note-toolbar [role="radio"][aria-checked="true"]');
    if (tool) tool.focus();
    return;
  }
  if (key === "Escape" && deps.detailOpen) {
    // 详情：无未提交修改 → 关闭并把焦点还给触发行；有 → 三选（ui-design §9）。
    e.preventDefault();
    deps.closeDetail();
  }
}
