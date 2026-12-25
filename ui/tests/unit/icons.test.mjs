// 图标集自检：侧栏 / 页面引用到的图标名都能在精灵里找到；侧栏图标块字形只增不丢。

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const SRC = join(import.meta.dirname, "..", "..", "src");
const icons = readFileSync(join(SRC, "shared", "icons.tsx"), "utf8");

const symbolIds = new Set([...icons.matchAll(/<symbol id="([^"]+)"/g)].map((m) => m[1]));

test("精灵里的 id 不重复（重复的 id 会让后一个字形永远用不上）", () => {
  const all = [...icons.matchAll(/<symbol id="([^"]+)"/g)].map((m) => m[1]);
  assert.equal(new Set(all).size, all.length, `重复的字形：${all.filter((id, i) => all.indexOf(id) !== i).join(", ")}`);
});

test("精灵包含侧栏六个分区字形与设置窗口四节字形", () => {
  for (const id of [
    "g-today", "g-tasks", "g-plan", "g-notes", "g-review", "g-settings",
    "g-data", "g-trash", "g-palette", "g-info", "g-update", "g-command",
  ]) {
    assert.ok(symbolIds.has(id), `缺少字形 ${id}`);
  }
});

test("Sidebar 与页面引用的图标都存在", () => {
  const sidebar = readFileSync(join(SRC, "app", "Sidebar.tsx"), "utf8");
  const glyphNames = [...sidebar.matchAll(/glyph: "([^"]+)"/g)].map((m) => `g-${m[1]}`);
  // 侧栏底部直接写死的 Glyph（命令面板入口）
  glyphNames.push(...[...sidebar.matchAll(/<Glyph name="([^"]+)"/g)].map((m) => `g-${m[1]}`));
  glyphNames.push("g-settings");
  assert.ok(glyphNames.length >= 6);
  for (const id of glyphNames) assert.ok(symbolIds.has(id), `Sidebar 引用了不存在的字形 ${id}`);

  const sources = [
    ["today/TodayPage.tsx", readFileSync(join(SRC, "today", "TodayPage.tsx"), "utf8")],
    ["review/ReviewPage.tsx", readFileSync(join(SRC, "review", "ReviewPage.tsx"), "utf8")],
    ["app/WindowControls.tsx", readFileSync(join(SRC, "app", "WindowControls.tsx"), "utf8")],
    ["palette/CommandPalette.tsx", readFileSync(join(SRC, "palette", "CommandPalette.tsx"), "utf8")],
  ];
  const used = [];
  for (const [file, text] of sources) {
    for (const m of text.matchAll(/<Icon name="([^"]+)"/g)) used.push([file, `i-${m[1]}`]);
    // 清单里写死的图标名（如命令面板按种类选的图标）
    for (const m of text.matchAll(/: "(keyboard|tasks|notes|search)" \}/g)) used.push([file, `i-${m[1]}`]);
  }
  assert.ok(used.length >= 5);
  for (const [file, id] of used) assert.ok(symbolIds.has(id), `${file} 引用了不存在的图标 ${id}`);
});
