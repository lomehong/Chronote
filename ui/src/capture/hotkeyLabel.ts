// 快速捕获的热键文本（技术方案 §26.2）：设置里的录制框把按键事件写成应用壳能解析的文本
// （`src-tauri/src/capture.rs` 的 parse_hotkey），再把文本拆成一行键帽。纯函数，node:test 可测。
//
// 文本格式与 global-hotkey 的解析规则一致：`修饰键 + 主键`，修饰键在前、主键恰好一个、不分大小写；
// 字母 / 数字用单字符（K、1），其余用按键名（Space、F4、ArrowUp……）。没有修饰键的组合由应用壳拒绝
// （单个按键注册成全局热键会让这个键在所有程序里都用不了），这里直接不生成。

import type { CaptureHotkeyStatus } from "../shared/contract.ts";

export interface HotkeyKeyEvent {
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
  /** KeyboardEvent.code（KeyK / Digit1 / Space / F4 …） */
  code: string;
  /** 输入法组字中 */
  isComposing?: boolean;
}

/** 修饰键在文本里的固定顺序与名称。 */
const MODIFIERS: readonly (readonly [flag: "ctrlKey" | "altKey" | "shiftKey" | "metaKey", name: string])[] = [
  ["ctrlKey", "Ctrl"],
  ["altKey", "Alt"],
  ["shiftKey", "Shift"],
  ["metaKey", "Super"],
];

/** 缺省热键：与应用壳 `capture.rs` 的 `DEFAULT_HOTKEY` 同一个值（设置里的「恢复默认」用它）。 */
export const DEFAULT_CAPTURE_HOTKEY = "Ctrl+Shift+Space";

/** 修饰键本身的 code：按下它们只是在组合，还不算一次完整的按键。 */
export function isModifierCode(code: string): boolean {
  return /^(Control|Shift|Alt|Meta)(Left|Right)$/.test(code);
}

/**
 * 应用壳认得的非字母数字按键名（DOM 的 `code` 与 keyboard-types 的 `Code` 同名）。
 * 不在表里的键（输入法专用键、生僻的多媒体键）不拿来当热键——录制框里按下它们没有反应。
 */
const NAMED_KEYS: ReadonlySet<string> = new Set([
  "Space",
  "Tab",
  "Enter",
  "Backspace",
  "Delete",
  "Insert",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Escape",
  "PrintScreen",
  "ScrollLock",
  "Pause",
  "CapsLock",
  "NumLock",
  "Backquote",
  "Minus",
  "Equal",
  "BracketLeft",
  "BracketRight",
  "Backslash",
  "Semicolon",
  "Quote",
  "Comma",
  "Period",
  "Slash",
  "NumpadAdd",
  "NumpadSubtract",
  "NumpadMultiply",
  "NumpadDivide",
  "NumpadDecimal",
  "NumpadEnter",
  "NumpadEqual",
  ...Array.from({ length: 10 }, (_, i) => `Numpad${i}`),
  ...Array.from({ length: 12 }, (_, i) => `F${i + 1}`),
]);

/** 按键名 → 文本里写的主键：字母、数字用单字符，其余原样；不认得的返回 null。 */
export function hotkeyKeyName(code: string): string | null {
  const letter = /^Key([A-Z])$/.exec(code);
  if (letter) return letter[1];
  const digit = /^Digit([0-9])$/.exec(code);
  if (digit) return digit[1];
  return NAMED_KEYS.has(code) ? code : null;
}

/**
 * 按键事件 → 热键文本（如 `Ctrl+Shift+K`）。
 * 没有修饰键、只按了修饰键、组字中、主键认不得，都返回 null（录制框继续等）。
 */
export function hotkeyTextFromEvent(event: HotkeyKeyEvent): string | null {
  if (event.isComposing) return null;
  if (isModifierCode(event.code)) return null;
  const held = MODIFIERS.filter(([flag]) => event[flag]).map(([, name]) => name);
  if (held.length === 0) return null;
  const key = hotkeyKeyName(event.code);
  if (key === null) return null;
  return [...held, key].join("+");
}

/** 修饰键在键帽上的显示（Windows 上 Super 就是 Win 键）。 */
const MODIFIER_LABELS: Readonly<Record<string, string>> = {
  CONTROL: "Ctrl",
  CTRL: "Ctrl",
  COMMANDORCONTROL: "Ctrl",
  COMMANDORCTRL: "Ctrl",
  CMDORCTRL: "Ctrl",
  CMDORCONTROL: "Ctrl",
  OPTION: "Alt",
  ALT: "Alt",
  SHIFT: "Shift",
  COMMAND: "Win",
  CMD: "Win",
  SUPER: "Win",
  META: "Win",
};

/** 主键在键帽上的显示；不在表里的原样显示。 */
const KEY_LABELS: Readonly<Record<string, string>> = {
  SPACE: "空格",
  ESCAPE: "Esc",
  ARROWUP: "↑",
  ARROWDOWN: "↓",
  ARROWLEFT: "←",
  ARROWRIGHT: "→",
  PRINTSCREEN: "PrtSc",
  BACKSPACE: "Bksp",
};

/** 文本 → 键帽数组（设置界面显示用）：`Ctrl+Shift+Space` → ["Ctrl", "Shift", "空格"]；空文本返回空数组。 */
export function hotkeyTokens(text: string): string[] {
  if (text.trim() === "") return [];
  return text.split("+").map((raw) => {
    const part = raw.trim();
    const upper = part.toUpperCase();
    if (upper in MODIFIER_LABELS) return MODIFIER_LABELS[upper];
    // 字母 / 数字：录制框写的是单字符（K、1）；兼容按键名写法（KeyK、Digit1）与任何大小写。
    const letter = /^(?:KEY)?([A-Z])$/.exec(upper);
    if (letter) return letter[1];
    const digit = /^(?:DIGIT)?([0-9])$/.exec(upper);
    if (digit) return digit[1];
    return KEY_LABELS[upper] ?? part;
  });
}

/** 热键状态在设置里的说明（可直接显示）。`reason` 是应用壳给出的中文说明，原样带上。 */
export function hotkeyStatusText(status: CaptureHotkeyStatus): string {
  switch (status.state) {
    case "active":
      return "热键已生效：在任意应用里按下即可呼出。";
    case "off":
      return "快速捕获已关闭。";
    case "invalid":
      return `无法使用这个组合键：${status.reason}`;
    case "taken":
      return status.reason;
  }
}
