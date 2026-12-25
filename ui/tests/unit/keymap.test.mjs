// 快捷键速查与按键判定：`?` 在不带修饰键时触发，输入框内不拦截；修饰键快捷键（技术方案 §25.4）走同一份清单。

import test from "node:test";
import assert from "node:assert/strict";
import {
  SHORTCUT_GROUPS,
  SHORTCUTS,
  isShortcutHelpKey,
  matchShortcut,
} from "../../src/shared/keymap.ts";

test("快捷键清单包含全局 / 快速录入 / 详情与笔记 / 设置四组且每组有条目", () => {
  assert.deepEqual(
    SHORTCUT_GROUPS.map((g) => g.id),
    ["global", "quick-add", "detail-notes", "settings"],
  );
  for (const group of SHORTCUT_GROUPS) {
    assert.ok(group.title.length > 0);
    assert.ok(group.items.length >= 2, `${group.id} 至少两条`);
    for (const item of group.items) {
      assert.ok(item.keys.length > 0 && item.keys.every((k) => k.length > 0));
      assert.ok(item.label.length > 0);
    }
  }
  const allKeys = SHORTCUT_GROUPS.flatMap((g) => g.items.flatMap((i) => i.keys));
  assert.ok(allKeys.includes("?"));
  assert.ok(allKeys.includes("Esc"));
  assert.ok(allKeys.includes("Enter"));
});

test("isShortcutHelpKey 只认不带修饰键的问号", () => {
  assert.equal(isShortcutHelpKey({ key: "?" }), true);
  assert.equal(isShortcutHelpKey({ key: "?", shiftKey: true }), true);
  assert.equal(isShortcutHelpKey({ key: "?", ctrlKey: true }), false);
  assert.equal(isShortcutHelpKey({ key: "?", metaKey: true }), false);
  assert.equal(isShortcutHelpKey({ key: "?", altKey: true }), false);
  assert.equal(isShortcutHelpKey({ key: "/" }), false);
});

test("修饰键快捷键清单：N、1～6、E、F、K 共十项，页面顺序与侧栏一致", () => {
  assert.deepEqual(
    SHORTCUTS.map((s) => s.keys.join("+")),
    ["Ctrl+N", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5", "Ctrl+6", "Ctrl+E", "Ctrl+F", "Ctrl+K"],
  );
  assert.deepEqual(
    SHORTCUTS.map((s) => s.action),
    ["new-task", "goto:today", "goto:tasks", "goto:plan", "goto:notes", "goto:review", "goto:agent", "toggle-note-mode", "focus-search", "open-palette"],
  );
  for (const shortcut of SHORTCUTS) assert.ok(shortcut.label.length > 0);
  // 速查面板里同一项的多个键表示「或」：组合键必须是一枚按键帽，不能拆成「Ctrl」「N」两项。
  for (const shortcut of SHORTCUTS) {
    assert.equal(shortcut.keys.length, 1, shortcut.label);
    assert.equal(shortcut.keys[0].toLowerCase(), `ctrl+${shortcut.key}`, shortcut.label);
  }
  const global = SHORTCUT_GROUPS.find((g) => g.id === "global");
  assert.deepEqual(global.items.find((i) => i.label === "反向移动焦点")?.keys, ["Shift+Tab"]);
});

test("matchShortcut：Ctrl 与 Meta 同义，Alt / Shift / 组字中 / 无修饰键都不匹配", () => {
  assert.equal(matchShortcut({ key: "n", ctrlKey: true }), "new-task");
  assert.equal(matchShortcut({ key: "N", ctrlKey: true }), "new-task");
  assert.equal(matchShortcut({ key: "n", metaKey: true }), "new-task");
  assert.equal(matchShortcut({ key: "1", ctrlKey: true }), "goto:today");
  assert.equal(matchShortcut({ key: "6", ctrlKey: true }), "goto:agent");
  assert.equal(matchShortcut({ key: "e", ctrlKey: true }), "toggle-note-mode");
  assert.equal(matchShortcut({ key: "f", ctrlKey: true }), "focus-search");
  assert.equal(matchShortcut({ key: "k", ctrlKey: true }), "open-palette");
  assert.equal(matchShortcut({ key: "K", metaKey: true }), "open-palette");
  for (const event of [
    { key: "n" },
    { key: "n", ctrlKey: true, shiftKey: true },
    { key: "n", ctrlKey: true, altKey: true },
    { key: "n", ctrlKey: true, isComposing: true },
    { key: "7", ctrlKey: true },
    { key: "p", ctrlKey: true },
    { key: "n", altKey: true },
  ]) {
    assert.equal(matchShortcut(event), null, JSON.stringify(event));
  }
});

test("速查面板的全局分组列出全部修饰键快捷键（文案与实现同一份清单）", () => {
  const global = SHORTCUT_GROUPS.find((g) => g.id === "global");
  for (const shortcut of SHORTCUTS) {
    const item = global.items.find((i) => i.label === shortcut.label);
    assert.ok(item, `速查面板缺少：${shortcut.label}`);
    assert.deepEqual(item.keys, shortcut.keys);
  }
});
