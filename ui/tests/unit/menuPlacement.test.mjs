import test from "node:test";
import assert from "node:assert/strict";
import { computeMenuPlacement } from "../../src/shared/menuPlacement.ts";

const anchor = { left: 100, right: 180, top: 80, bottom: 112, width: 80, height: 32 };

test("more 按钮：默认在触发元素下方，原点指向元素中心", () => {
  assert.deepEqual(computeMenuPlacement(anchor, undefined, 208, 180, 1200, 760), {
    left: 100,
    top: 116,
    originX: 40,
    originY: "top",
  });
});

test("右键：菜单左上角就在鼠标点上（不留缝），右缘自动收进窗口", () => {
  assert.deepEqual(computeMenuPlacement(anchor, { x: 1170, y: 200 }, 208, 180, 1200, 760), {
    left: 984,
    top: 200,
    originX: 186,
    originY: "top",
  });
});

test("底部空间不足时向上翻，且最小边距为 8px", () => {
  // 向上翻时底边贴着鼠标点（不留缝）：740 - 240 = 500
  assert.deepEqual(computeMenuPlacement(anchor, { x: 20, y: 740 }, 208, 240, 1200, 760), {
    left: 20,
    top: 500,
    originX: 0,
    originY: "bottom",
  });
  assert.deepEqual(computeMenuPlacement(anchor, { x: 2, y: 100 }, 208, 180, 1200, 760).left, 8);
});
