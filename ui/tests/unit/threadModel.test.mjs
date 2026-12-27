import assert from "node:assert/strict";
import { test } from "node:test";

import { buildThread, errorParts, regenerateAnchor, trailHeadText } from "../../src/agent/threadModel.ts";

const message = (id, role, extra = {}) => ({
  id,
  role,
  text: "",
  tool_name: null,
  created_at: "2026-12-27T00:00:00.000Z",
  ...extra,
});

test("连续的工具调用收成一条过程线，前后的消息顺序不变", () => {
  const blocks = buildThread(
    [
      message("u1", "user", { text: "查天气" }),
      message("t1", "tool", { tool_name: "web_search" }),
      message("t2", "tool", { tool_name: "web_fetch" }),
      message("a1", "assistant", { text: "多云" }),
    ],
    [],
    [],
  );
  assert.deepEqual(
    blocks.map((block) => block.kind),
    ["user", "trail", "assistant"],
  );
  assert.equal(blocks[1].summary, "搜索网页、读取网页");
  assert.deepEqual(
    blocks[1].steps.map((step) => step.name),
    ["web_search", "web_fetch"],
  );
  assert.equal(blocks[1].live, false);
  assert.deepEqual(blocks[0], { kind: "user", key: "u1", text: "查天气", createdAt: "2026-12-27T00:00:00.000Z" });
});

test("文字与工具交错时各成一段：文字 → 过程线 → 文字", () => {
  const blocks = buildThread(
    [message("u1", "user"), message("a1", "assistant", { text: "我先查一下" }), message("t1", "tool", { tool_name: "list_tasks" }), message("a2", "assistant", { text: "一共 2 件" })],
    [],
    [],
  );
  assert.deepEqual(
    blocks.map((block) => block.kind),
    ["user", "assistant", "trail", "assistant"],
  );
});

test("回合进行中：实时工具行按出现顺序配上明细，执行中 / 已返回如实反映", () => {
  const live = [
    { key: "0-user", role: "user", text: "查" },
    { key: "1-assistant", role: "assistant", text: "好的" },
    { key: "2-tool", role: "tool", name: "web_search", running: false },
    { key: "3-tool", role: "tool", name: "browser_navigate", running: true },
  ];
  const details = [
    { name: "web_search", args: { query: "x" }, ok: true, result: JSON.stringify({ results: [{ title: "a" }] }) },
    { name: "browser_navigate", args: { url: "https://a.b" }, ok: true, result: "{}" },
  ];
  const blocks = buildThread([], live, details);
  assert.deepEqual(
    blocks.map((block) => block.kind),
    ["user", "assistant", "trail"],
  );
  const trail = blocks[2];
  assert.equal(trail.live, true);
  assert.deepEqual(
    trail.steps.map((step) => [step.name, step.running, step.detail?.name ?? null, step.objectText, step.outcome]),
    [
      ["web_search", false, "web_search", "「x」", "1 条结果"],
      ["browser_navigate", true, "browser_navigate", "a.b", ""],
    ],
  );
  assert.equal(trail.summary, "搜索网页、打开网页");
});

test("「重新生成」挂在最后一条回答上；上一轮没有回答时挂在错误上", () => {
  assert.equal(regenerateAnchor(buildThread([message("u1", "user"), message("a1", "assistant"), message("u2", "user"), message("a2", "assistant")], [], [])), 3);
  assert.equal(regenerateAnchor(buildThread([message("u1", "user"), message("e1", "error")], [], [])), 1);
  assert.equal(regenerateAnchor(buildThread([message("u1", "user")], [], [])), -1);
});

test("错误分成两段：第一行是给用户看的说明，其余是原文；旧会话的单行原文原样当说明", () => {
  const raw = "The model call failed: HttpError: Http connection failed";
  assert.deepEqual(errorParts(`连不上模型接口，请检查网络、系统代理与 Base URL\n${raw}`), {
    title: "连不上模型接口，请检查网络、系统代理与 Base URL",
    detail: raw,
  });
  assert.deepEqual(errorParts(raw), { title: raw, detail: null });
  assert.deepEqual(errorParts("本次回复已停止。"), { title: "本次回复已停止。", detail: null });
  const [block] = buildThread([message("e1", "error", { text: `模型响应超时，请稍后重试\n${raw}` })], [], []);
  assert.deepEqual([block.kind, block.title, block.detail], ["error", "模型响应超时，请稍后重试", raw]);
  assert.equal(block.text, `模型响应超时，请稍后重试\n${raw}`);
});

test("过程线那一行：回合进行中且在末尾时报告进度与已用时，否则是摘要", () => {
  const trail = { summary: "搜索网页 ×2", steps: [{ running: false }, { running: true, label: "读取网页", objectText: "「a.b」" }] };
  assert.deepEqual(trailHeadText(trail, false, true, 5), { text: "搜索网页 ×2", busy: false });
  assert.deepEqual(trailHeadText(trail, true, false, 5), { text: "搜索网页 ×2", busy: false });
  assert.deepEqual(trailHeadText(trail, true, true, 5), { text: "正在读取网页 「a.b」（5s）", busy: true });
  assert.deepEqual(trailHeadText({ summary: "s", steps: [{ running: true, label: "搜索网页", objectText: "" }] }, true, true, 0), {
    text: "正在搜索网页",
    busy: true,
  });
  assert.deepEqual(trailHeadText({ summary: "s", steps: [{ running: false }] }, true, true, 2), { text: "已做 1 步，正在思考（2s）", busy: true });
});
