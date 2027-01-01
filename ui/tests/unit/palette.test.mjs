// 命令面板的纯逻辑（技术方案 §26.1）：命令的匹配与排序、结果列表的拼装、命令清单。

import test from "node:test";
import assert from "node:assert/strict";
import {
  buildPaletteItems,
  commandScore,
  containsAsciiCi,
  movePaletteSelection,
  rankCommands,
  searchTokens,
  NOTE_LIMIT,
  TASK_LIMIT,
} from "../../src/palette/paletteLogic.ts";
import { buildPaletteCommands } from "../../src/app/paletteCommands.ts";

/** @type {import("../../src/palette/paletteLogic.ts").PaletteCommand[]} */
const commands = [
  { id: "a", label: "前往今日", keywords: ["今天"], run: () => {} },
  { id: "b", label: "新建任务", keywords: ["添加任务"], run: () => {} },
  { id: "c", label: "前往助手", keywords: ["AI", "对话"], run: () => {} },
  { id: "d", label: "Appearance", keywords: [], run: () => {} },
];
/**
 * @param {import("../../src/palette/paletteLogic.ts").PaletteCommand[]} list
 * @returns {string[]}
 */
const ids = (list) => list.map((command) => command.id);

test("containsAsciiCi 与核心层同一个语义：ASCII 不分大小写，其余逐字相等", () => {
  assert.equal(containsAsciiCi("写 Rust 周报", "rust"), true);
  assert.equal(containsAsciiCi("RUST", "  rust "), false);
  assert.equal(containsAsciiCi("中文ABC测试", "abc"), true);
  // 非 ASCII 字母不折叠大小写（与核心层 contains_ascii_ci 一致）
  assert.equal(containsAsciiCi("Äpfel", "äpfel"), false);
  assert.equal(containsAsciiCi("Äpfel", "pfel"), true);
  assert.equal(containsAsciiCi("任何", ""), true);
  assert.equal(containsAsciiCi("短", "更长的词"), false);
});

test("searchTokens 按空白拆词，空查询不过滤", () => {
  assert.deepEqual(searchTokens("  新建   任务 "), ["新建", "任务"]);
  assert.deepEqual(searchTokens(""), []);
  assert.deepEqual(searchTokens("   "), []);
});

test("commandScore：名称开头 > 名称包含 > 只在关键字里；所有词都要命中", () => {
  assert.equal(commandScore("", commands[0]), 0, "空查询：全部保留");
  assert.equal(commandScore("前往", commands[0]), 3, "名称开头");
  assert.equal(commandScore("往今", commands[0]), 2, "中间的子串");
  assert.equal(commandScore("前日", commands[0]), null, "不是连续子串");
  assert.equal(commandScore("今日", commands[0]), 2, "名称包含");
  assert.equal(commandScore("今天", commands[0]), 1, "只在关键字里");
  assert.equal(commandScore("前往 今日", commands[0]), 2, "取最弱的词");
  assert.equal(commandScore("前往 任务", commands[0]), null, "有一个词不命中就不命中");
  assert.equal(commandScore("RUST", commands[0]), null);
  assert.equal(commandScore("appearance", commands[3]), 3, "ASCII 不分大小写");
  assert.equal(commandScore("ai", commands[2]), 1, "关键字不分大小写");
});

test("rankCommands：分高的在前，同分保持原来的顺序", () => {
  // 「今天」只在 a 的关键字里；「新建」是 b 的名称开头
  assert.deepEqual(ids(rankCommands("新建", commands)), ["b"]);
  assert.deepEqual(ids(rankCommands("", commands)), ["a", "b", "c", "d"]);
  const mixed = [
    { id: "contains", label: "打开设置：外观主题", run: () => {} },
    { id: "start", label: "主题切换", run: () => {} },
    { id: "keyword", label: "外观", keywords: ["主题"], run: () => {} },
    { id: "start2", label: "主题深色", run: () => {} },
  ];
  assert.deepEqual(ids(rankCommands("主题", mixed)), ["start", "start2", "contains", "keyword"]);
});

test("buildPaletteItems：命令 → 任务 → 笔记，后两路各取前 5 条", () => {
  const tasks = Array.from({ length: 8 }, (_, i) => ({ id: `t${i}`, title: `任务 ${i}` }));
  const notes = Array.from({ length: 7 }, (_, i) => ({
    id: `n${i}`,
    title: i === 0 ? "" : `笔记 ${i}`,
    snippet: i === 1 ? `片段 ${i}` : "",
  }));
  const items = buildPaletteItems(commands, tasks, notes);
  assert.deepEqual(
    items.map((item) => item.kind),
    [...Array(4).fill("command"), ...Array(TASK_LIMIT).fill("task"), ...Array(NOTE_LIMIT).fill("note")],
  );
  assert.equal(items[0].run, commands[0].run, "命令带上自己的 run");
  const firstTask = items[commands.length];
  assert.equal(firstTask.kind, "task");
  assert.equal(firstTask.id, "t0");
  const lastTask = items[commands.length + TASK_LIMIT - 1];
  assert.equal(lastTask.kind, "task");
  assert.equal(lastTask.id, `t${TASK_LIMIT - 1}`);
  const firstNote = items[commands.length + TASK_LIMIT];
  assert.equal(firstNote.kind === "note" && firstNote.label, "未命名笔记", "空标题显示为「未命名笔记」");
  assert.equal(firstNote.hint, null, "没有片段时 hint 为 null");
  const secondNote = items[commands.length + TASK_LIMIT + 1];
  assert.equal(secondNote.kind, "note");
  assert.equal(secondNote.label, "笔记 1");
  assert.equal(secondNote.hint, "片段 1", "有片段时带上片段");
  const thirdNote = items[commands.length + TASK_LIMIT + 2];
  assert.equal(thirdNote.kind, "note");
  assert.equal(thirdNote.hint, null, "只有标题命中（没有片段）时 hint 为 null");
});

test("movePaletteSelection：首尾循环，没有可选项时停在 0", () => {
  assert.equal(movePaletteSelection(0, 3, "ArrowDown"), 1);
  assert.equal(movePaletteSelection(2, 3, "ArrowDown"), 0);
  assert.equal(movePaletteSelection(0, 3, "ArrowUp"), 2);
  assert.equal(movePaletteSelection(2, 3, "Home"), 0);
  assert.equal(movePaletteSelection(1, 3, "End"), 2);
  assert.equal(movePaletteSelection(4, 3, "ArrowDown"), 0, "越界的下标先夹回来");
  assert.equal(movePaletteSelection(2, 0, "ArrowDown"), 0);
});

test("buildPaletteCommands：二十三条命令，id 不重复，每条都调到对应的处理函数", () => {
  const calls = [];
  const list = buildPaletteCommands({
    gotoPage: (page) => calls.push(`goto:${page}`),
    newTask: () => calls.push("new-task"),
    newNote: () => calls.push("new-note"),
    openCapture: () => calls.push("capture"),
    focusSearch: () => calls.push("focus-search"),
    setTheme: (theme) => calls.push(`theme:${theme}`),
    openSettings: (view) => calls.push(`settings:${view}`),
    createSnapshotNow: () => calls.push("snapshot"),
    openShortcuts: () => calls.push("shortcuts"),
    saveCurrentSearch: () => calls.push("save-search"),
    manageSavedSearches: () => calls.push("manage-saved-searches"),
  });
  assert.equal(list.length, 23);
  assert.equal(new Set(list.map((command) => command.id)).size, list.length, "id 不重复");
  for (const command of list) command.run();
  assert.deepEqual(calls, [
    "goto:today", "goto:tasks", "goto:plan", "goto:notes", "goto:review", "goto:agent",
    "new-task", "new-note", "capture", "focus-search",
    "theme:light", "theme:dark", "theme:system",
    "settings:general", "settings:data", "settings:trash", "settings:appearance", "settings:agent", "settings:about",
    "save-search", "manage-saved-searches", "snapshot", "shortcuts",
  ]);
  // 几个常见的说法都能搜到对应的那一条
  assert.deepEqual(ids(rankCommands("备份", list)), ["settings:data", "snapshot-now"]);
  assert.deepEqual(ids(rankCommands("主题", list)), ["theme:light", "theme:dark", "theme:system", "settings:appearance"]);
  assert.deepEqual(ids(rankCommands("AI", list)), ["goto:agent", "settings:agent"]);
  // 「更新 / 升级」并进关于（2026-12-26）：只有关于这一条
  assert.deepEqual(ids(rankCommands("更新", list)), ["settings:about"]);
  assert.deepEqual(ids(rankCommands("升级", list)), ["settings:about"]);
  // §33：已保存的搜索两条命令
  assert.deepEqual(ids(rankCommands("智能视图", list)), ["save-search", "manage-saved-searches"]);
});
