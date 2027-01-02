import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { join } from "node:path";
import {
  isContextMenuKey,
  menuPointFromMouse,
  noteListMenuItems,
  notebookMenuItems,
  noteMenuItems,
  railMenuItems,
  savedSearchMenuItems,
  tagMenuItems,
} from "../../src/notes/contextMenu.ts";

const actions = (items) => items.map((item) => item.action);

test("笔记本与笔记菜单：命令完整、危险项沉底并带分隔", () => {
  assert.deepEqual(actions(notebookMenuItems()), ["new-note", "rename", "delete"]);
  assert.equal(notebookMenuItems().at(-1).danger, true);
  assert.equal(notebookMenuItems().at(-1).separatorBefore, true);
  assert.deepEqual(actions(noteMenuItems()), ["open", "move", "tags", "export", "trash"]);
  assert.equal(noteMenuItems().at(-1).danger, true);
  assert.equal(noteMenuItems().at(-1).separatorBefore, true);
});

test("标签、已保存视图与空白区菜单按上下文收敛", () => {
  assert.deepEqual(actions(tagMenuItems()), ["filter", "manage"]);
  assert.deepEqual(actions(savedSearchMenuItems()), ["apply", "manage"]);
  assert.deepEqual(actions(noteListMenuItems()), ["new-note"]);
  assert.deepEqual(actions(railMenuItems(false)), ["new-notebook", "new-note", "manage-tags"]);
  assert.deepEqual(actions(railMenuItems(true)), ["new-notebook", "new-note", "manage-tags", "manage-saved"]);
});

test("所有菜单图标都在应用图标精灵里有定义", () => {
  const sprite = fs.readFileSync(join(import.meta.dirname, "..", "..", "src", "shared", "icons.tsx"), "utf8");
  const items = [notebookMenuItems(), noteMenuItems(), tagMenuItems(), savedSearchMenuItems(), railMenuItems(true), noteListMenuItems()].flat();
  for (const item of items) {
    if (item.icon) assert.ok(sprite.includes(`id="i-${item.icon}"`), `缺少图标 ${item.icon}`);
  }
});

test("鼠标坐标与标准键盘入口", () => {
  assert.deepEqual(menuPointFromMouse({ clientX: 120, clientY: 240 }), { x: 120, y: 240 });
  assert.equal(isContextMenuKey({ key: "ContextMenu", shiftKey: false }), true);
  assert.equal(isContextMenuKey({ key: "F10", shiftKey: true }), true);
  assert.equal(isContextMenuKey({ key: "F10", shiftKey: false }), false);
  assert.equal(isContextMenuKey({ key: "Enter", shiftKey: true }), false);
});
