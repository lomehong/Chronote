import assert from "node:assert/strict";
import { test } from "node:test";

import {
  TRAY_MENU_ROWS,
  trayMenuFocusables,
  trayMenuMove,
} from "../../src/tray/trayMenuRows.ts";

test("托盘菜单条目：收起时 5 项，展开「前往」后多出 6 个页面且紧跟分组标题", () => {
  const collapsed = trayMenuFocusables(TRAY_MENU_ROWS, false);
  assert.deepEqual(
    collapsed.map((item) => ("id" in item ? item.id : item.label)),
    ["show", "quick-add", "前往", "settings", "quit"],
  );
  const expanded = trayMenuFocusables(TRAY_MENU_ROWS, true);
  assert.equal(expanded.length, 11);
  assert.deepEqual(
    expanded.slice(2, 9).map((item) => ("id" in item ? item.id : item.label)),
    ["前往", "goto:today", "goto:tasks", "goto:plan", "goto:notes", "goto:review", "goto:agent"],
  );
  assert.equal(expanded[9]?.id, "settings");
  assert.equal(expanded[10]?.id, "quit");
});

test("键盘移动：上下首尾循环，Home / End 到两端，没有条目时停在 0", () => {
  assert.equal(trayMenuMove(0, 5, "ArrowUp"), 4);
  assert.equal(trayMenuMove(4, 5, "ArrowDown"), 0);
  assert.equal(trayMenuMove(2, 5, "ArrowDown"), 3);
  assert.equal(trayMenuMove(3, 5, "ArrowUp"), 2);
  assert.equal(trayMenuMove(3, 5, "Home"), 0);
  assert.equal(trayMenuMove(3, 5, "End"), 4);
  assert.equal(trayMenuMove(7, 0, "ArrowDown"), 0);
});
