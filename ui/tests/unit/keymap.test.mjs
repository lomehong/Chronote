// 快捷键速查与按键判定：`?` 在不带修饰键时触发，输入框内不拦截。

import test from "node:test";
import assert from "node:assert/strict";
import { SHORTCUT_GROUPS, isShortcutHelpKey } from "../../src/shared/keymap.ts";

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
