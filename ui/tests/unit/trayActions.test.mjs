// 托盘动作解析：只接受已知动作与合法页面，多余字段被丢掉，形状不对返回 null。

import test from "node:test";
import assert from "node:assert/strict";
import { parseTrayAction, TRAY_PAGES } from "../../src/app/trayActions.ts";

test("接受新建任务、退出与全部六个页面的前往动作", () => {
  assert.deepEqual(parseTrayAction({ action: "quick-add" }), { action: "quick-add" });
  assert.deepEqual(parseTrayAction({ action: "quit" }), { action: "quit" });
  for (const page of TRAY_PAGES) {
    assert.deepEqual(parseTrayAction({ action: "goto", page }), { action: "goto", page });
  }
  assert.equal(TRAY_PAGES.length, 6);
});

test("丢掉多余字段，不把整份载荷透传进应用状态", () => {
  assert.deepEqual(parseTrayAction({ action: "quick-add", page: "notes", extra: 1 }), {
    action: "quick-add",
  });
});

test("拒绝未知动作、非法页面与非对象载荷", () => {
  assert.equal(parseTrayAction({ action: "goto", page: "settings" }), null);
  assert.equal(parseTrayAction({ action: "goto" }), null);
  assert.equal(parseTrayAction({ action: "destroy" }), null);
  assert.equal(parseTrayAction({ action: 42 }), null);
  assert.equal(parseTrayAction({}), null);
  assert.equal(parseTrayAction(null), null);
  assert.equal(parseTrayAction("quit"), null);
});
