import assert from "node:assert/strict";
import { test } from "node:test";

import {
  isRetryActivity,
  reduceLive,
  toolCallName,
} from "../../src/agent/liveTranscript.ts";

test("发送后立刻是用户消息；文字增量接到同一段助手文字上", () => {
  let list = reduceLive([], { type: "send", text: "今天有什么安排？" });
  assert.deepEqual(list, [{ key: "0-user", role: "user", text: "今天有什么安排？" }]);
  list = reduceLive(list, { type: "delta", text: "我来" });
  list = reduceLive(list, { type: "delta", text: "查一下。" });
  assert.deepEqual(list, [
    { key: "0-user", role: "user", text: "今天有什么安排？" },
    { key: "1-assistant", role: "assistant", text: "我来查一下。" },
  ]);
  // 空增量不产生条目
  assert.deepEqual(reduceLive(list, { type: "delta", text: "" }), list);
});

test("工具调用另起一行并标记执行中，之后的文字另起一段，之前的文字留着", () => {
  let list = reduceLive([], { type: "send", text: "查任务" });
  list = reduceLive(list, { type: "delta", text: "好的。" });
  list = reduceLive(list, { type: "tool", name: "list_tasks" });
  assert.deepEqual(list, [
    { key: "0-user", role: "user", text: "查任务" },
    { key: "1-assistant", role: "assistant", text: "好的。" },
    { key: "2-tool", role: "tool", name: "list_tasks", running: true },
  ]);
  list = reduceLive(list, { type: "delta", text: "一共 3 件。" });
  assert.deepEqual(list, [
    { key: "0-user", role: "user", text: "查任务" },
    { key: "1-assistant", role: "assistant", text: "好的。" },
    { key: "2-tool", role: "tool", name: "list_tasks", running: false },
    { key: "3-assistant", role: "assistant", text: "一共 3 件。" },
  ]);
  // 连续两个工具：前一个不再执行中
  list = reduceLive(list, { type: "tool", name: "create_task" });
  assert.equal(list.filter((entry) => entry.role === "tool" && entry.running).length, 1);
});

test("「重新回答」撤掉本回合的助手文字，工具行保留", () => {
  let list = reduceLive([], { type: "send", text: "搜一下" });
  list = reduceLive(list, { type: "delta", text: "我没有联网能力。" });
  list = reduceLive(list, { type: "tool", name: "list_tasks" });
  list = reduceLive(list, { type: "retry" });
  assert.deepEqual(list, [
    { key: "0-user", role: "user", text: "搜一下" },
    { key: "2-tool", role: "tool", name: "list_tasks", running: false },
  ]);
  list = reduceLive(list, { type: "delta", text: "找到了。" });
  assert.equal(list[list.length - 1]?.role, "assistant");
  assert.equal(list[list.length - 1]?.text, "找到了。");
});

test("识别活动文字里的工具调用与纠正重试", () => {
  assert.equal(toolCallName("调用工具：web_search"), "web_search");
  assert.equal(toolCallName("调用工具：  list_tasks "), "list_tasks");
  assert.equal(toolCallName("调用工具："), null);
  assert.equal(toolCallName("正在思考…"), null);
  assert.equal(isRetryActivity("重新回答：模型刚才误以为没有联网能力，正在重试…"), true);
  assert.equal(isRetryActivity("调用工具：web_search"), false);
});

test("回合进行到哪一步：思考 / 工具执行中 / 回复", async () => {
  const { livePhase } = await import("../../src/agent/liveTranscript.ts");
  assert.equal(livePhase([]), "thinking");
  let list = reduceLive([], { type: "send", text: "查" });
  assert.equal(livePhase(list), "thinking");
  list = reduceLive(list, { type: "delta", text: "我先" });
  assert.equal(livePhase(list), "streaming");
  list = reduceLive(list, { type: "tool", name: "list_tasks" });
  // 工具执行中：进度显示在过程线上，这里不重复
  assert.equal(livePhase(list), null);
  list = reduceLive(list, { type: "delta", text: "一共" });
  assert.equal(livePhase(list), "streaming");
});
