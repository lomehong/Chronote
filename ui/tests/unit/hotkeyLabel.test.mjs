// 快速捕获的热键文本（技术方案 §26.2）：按键事件 → 文本、文本 → 键帽。
// 与应用壳 capture.rs 的解析规则对齐：修饰键在前、恰好一个主键、不分大小写；没有修饰键的不生成。

import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_CAPTURE_HOTKEY,
  hotkeyKeyName,
  hotkeyStatusText,
  hotkeyTextFromEvent,
  hotkeyTokens,
  isModifierCode,
} from "../../src/capture/hotkeyLabel.ts";

/** 只有列出的修饰键按下的按键事件。 */
function key(code, mods = "", isComposing = false) {
  return {
    code,
    ctrlKey: mods.includes("ctrl"),
    altKey: mods.includes("alt"),
    shiftKey: mods.includes("shift"),
    metaKey: mods.includes("meta"),
    isComposing,
  };
}

test("isModifierCode：四个修饰键的左右两枚都算，别的都不算", () => {
  for (const code of ["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight"]) {
    assert.equal(isModifierCode(code), true, code);
  }
  for (const code of ["KeyK", "Space", "Control", "ShiftedKey", "AltGraph"]) {
    assert.equal(isModifierCode(code), false, code);
  }
});

test("hotkeyKeyName：字母与数字用单字符，其余用按键名，不认得的为 null", () => {
  assert.equal(hotkeyKeyName("KeyK"), "K");
  assert.equal(hotkeyKeyName("KeyA"), "A");
  assert.equal(hotkeyKeyName("Digit1"), "1");
  assert.equal(hotkeyKeyName("Space"), "Space");
  assert.equal(hotkeyKeyName("F4"), "F4");
  assert.equal(hotkeyKeyName("ArrowUp"), "ArrowUp");
  assert.equal(hotkeyKeyName("NumpadAdd"), "NumpadAdd");
  assert.equal(hotkeyKeyName("Lang1"), null, "输入法专用键不拿来当热键");
  assert.equal(hotkeyKeyName("MediaPlayPause"), null);
  assert.equal(hotkeyKeyName("F13"), null);
  assert.equal(hotkeyKeyName(""), null);
});

test("hotkeyTextFromEvent：修饰键按 Ctrl、Alt、Shift、Super 的固定顺序写，再接主键", () => {
  assert.equal(hotkeyTextFromEvent(key("KeyK", "ctrl")), "Ctrl+K");
  assert.equal(hotkeyTextFromEvent(key("Space", "ctrl+shift")), "Ctrl+Shift+Space", "缺省热键");
  assert.equal(hotkeyTextFromEvent(key("Digit1", "meta")), "Super+1");
  // 按下修饰键的先后顺序不影响结果。
  assert.equal(hotkeyTextFromEvent(key("KeyK", "shift+meta+alt+ctrl")), "Ctrl+Alt+Shift+Super+K");
  assert.equal(hotkeyTextFromEvent(key("F9", "alt")), "Alt+F9");
  assert.equal(hotkeyTextFromEvent(key("NumpadEnter", "ctrl")), "Ctrl+NumpadEnter");
});

test("hotkeyTextFromEvent：没有修饰键、只按了修饰键、组字中、主键认不得，都返回 null", () => {
  // 单个按键注册成全局热键会让这个键在所有程序里都用不了——应用壳也会拒绝，这里直接不生成。
  assert.equal(hotkeyTextFromEvent(key("Space")), null);
  assert.equal(hotkeyTextFromEvent(key("KeyK")), null);
  assert.equal(hotkeyTextFromEvent(key("ControlLeft", "ctrl")), null, "还在按修饰键");
  assert.equal(hotkeyTextFromEvent(key("ShiftRight", "ctrl+shift")), null);
  assert.equal(hotkeyTextFromEvent(key("KeyK", "ctrl", true)), null, "输入法组字中");
  assert.equal(hotkeyTextFromEvent(key("Lang1", "ctrl")), null);
});

test("hotkeyTokens：文本拆成键帽；Super 显示为 Win，空格 / 方向键 / Esc 用习惯写法", () => {
  assert.deepEqual(hotkeyTokens("Ctrl+Shift+Space"), ["Ctrl", "Shift", "空格"]);
  assert.deepEqual(hotkeyTokens("ctrl+alt+k"), ["Ctrl", "Alt", "K"]);
  assert.deepEqual(hotkeyTokens("Super+Digit1"), ["Win", "1"]);
  assert.deepEqual(hotkeyTokens("Alt+ArrowUp"), ["Alt", "↑"]);
  assert.deepEqual(hotkeyTokens("Ctrl+Escape"), ["Ctrl", "Esc"]);
  assert.deepEqual(hotkeyTokens("Ctrl+F4"), ["Ctrl", "F4"]);
  // 认不出的片段原样显示，不丢。
  assert.deepEqual(hotkeyTokens("Ctrl+NotAKey"), ["Ctrl", "NotAKey"]);
  assert.deepEqual(hotkeyTokens("设置里手改坏了"), ["设置里手改坏了"]);
  assert.deepEqual(hotkeyTokens(""), []);
  assert.deepEqual(hotkeyTokens("   "), []);
});

test("录制框写出的文本与缺省热键一字不差（否则按下缺省组合会被当成一次修改）", () => {
  assert.equal(DEFAULT_CAPTURE_HOTKEY, "Ctrl+Shift+Space");
  assert.equal(hotkeyTextFromEvent(key("Space", "ctrl+shift")), DEFAULT_CAPTURE_HOTKEY);
  assert.deepEqual(hotkeyTokens(DEFAULT_CAPTURE_HOTKEY), ["Ctrl", "Shift", "空格"]);
});

test("hotkeyStatusText：四种状态各有说明，无效 / 被占用时带上应用壳给的中文原因", () => {
  assert.equal(hotkeyStatusText({ state: "active" }), "热键已生效：在任意应用里按下即可呼出。");
  assert.equal(hotkeyStatusText({ state: "off" }), "快速捕获已关闭。");
  assert.equal(
    hotkeyStatusText({ state: "invalid", reason: "「Space」没有修饰键" }),
    "无法使用这个组合键：「Space」没有修饰键",
  );
  const taken = "无法注册 Ctrl+Shift+K：可能已被其它程序占用，请换一个组合键";
  assert.equal(hotkeyStatusText({ state: "taken", reason: taken }), taken);
});
