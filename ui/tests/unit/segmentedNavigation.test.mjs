import test from "node:test";
import assert from "node:assert/strict";
import { segmentIndexForKey } from "../../src/shared/segmentedNavigation.ts";

test("分段控件：四个方向键循环移动", () => {
  assert.equal(segmentIndexForKey("ArrowRight", 0, 3), 1);
  assert.equal(segmentIndexForKey("ArrowDown", 2, 3), 0);
  assert.equal(segmentIndexForKey("ArrowLeft", 0, 3), 2);
  assert.equal(segmentIndexForKey("ArrowUp", 1, 3), 0);
});

test("分段控件：Home / End 到首尾，其它按键不接管", () => {
  assert.equal(segmentIndexForKey("Home", 2, 3), 0);
  assert.equal(segmentIndexForKey("End", 0, 3), 2);
  assert.equal(segmentIndexForKey("Enter", 1, 3), null);
  assert.equal(segmentIndexForKey("ArrowRight", 0, 0), null);
});

test("分段控件：当前值失效时方向键仍有确定落点", () => {
  assert.equal(segmentIndexForKey("ArrowRight", -1, 3), 0);
  assert.equal(segmentIndexForKey("ArrowLeft", -1, 3), 2);
  assert.equal(segmentIndexForKey("ArrowRight", 9, 3), 0);
});
