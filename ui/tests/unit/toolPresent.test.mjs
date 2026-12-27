import assert from "node:assert/strict";
import { test } from "node:test";

import {
  clip,
  isWebUrl,
  shortReason,
  toolDetailModel,
  toolLabel,
  toolStepView,
  trailSummary,
} from "../../src/agent/toolPresent.ts";

const detail = (name, args, result, ok = true) => ({ name, args, ok, result });

test("工具的系统名翻成动词；同一个工具按参数说不同的话", () => {
  assert.equal(toolLabel("web_search"), "搜索网页");
  assert.equal(toolLabel("set_task_status", { status: "done" }), "完成任务");
  assert.equal(toolLabel("set_task_status", { status: "todo" }), "重开任务");
  assert.equal(toolLabel("set_task_date", { planned_date: "2026-12-28" }), "安排任务");
  assert.equal(toolLabel("set_task_date", { planned_date: null }), "取消安排");
  assert.equal(toolLabel("browser_scroll", { direction: "down" }), "向下滚动页面");
  // 没收录的工具：系统名原样显示，不猜测
  assert.equal(toolLabel("some_new_tool"), "some_new_tool");
});

test("一步 = 动词 + 对象 + 结果：搜索说关键词与条数，读网页说网址与字数，失败说原因", () => {
  const search = toolStepView(
    "web_search",
    detail("web_search", { query: "深圳天气预报一周" }, JSON.stringify({ count: 5, results: [{ title: "a" }, { title: "b" }] })),
  );
  assert.deepEqual(search, {
    label: "搜索网页",
    objectText: "「深圳天气预报一周」",
    outcome: "2 条结果",
    failed: false,
  });

  const page = toolStepView(
    "web_fetch",
    detail("web_fetch", { url: "https://www.weather.com.cn/weather/101280601.shtml" }, JSON.stringify({ title: "t", text: "字".repeat(3000) })),
  );
  assert.equal(page.objectText, "www.weather.com.cn/weather/101280601.shtml");
  assert.equal(page.outcome, "3000 字");

  const failed = toolStepView(
    "web_fetch",
    detail("web_fetch", { url: "https://www.weather.com.cn/x" }, "网页返回 HTTP 403:https://www.weather.com.cn/x", false),
  );
  assert.deepEqual({ outcome: failed.outcome, failed: failed.failed }, { outcome: "失败：网页返回 HTTP 403", failed: true });

  assert.equal(toolStepView("browser_close", detail("browser_close", {}, JSON.stringify({ closed: true }))).outcome, "已关闭");
  assert.equal(
    toolStepView("list_tasks", detail("list_tasks", {}, JSON.stringify({ total: 0, returned: 0, tasks: [] }))).outcome,
    "0 个任务",
  );
  assert.equal(
    toolStepView("list_notes", detail("list_notes", {}, JSON.stringify({ total: 40, returned: 20, notes: new Array(20).fill({}) }))).outcome,
    "20 篇笔记（共 40）",
  );
});

test("只有 ID 的调用从结果里找标题；升级前的旧记录没有明细时退回原有摘要", () => {
  const got = toolStepView(
    "get_task",
    detail("get_task", { task_id: "01a2b22b-0000-4000-8000-000000000000" }, JSON.stringify({ task: { title: "买菜" }, linked_notes: [] })),
  );
  assert.equal(got.objectText, "「买菜」");
  assert.equal(got.outcome, "没有关联笔记");

  assert.deepEqual(toolStepView("web_search", null, "5 条结果"), {
    label: "搜索网页",
    objectText: "5 条结果",
    outcome: "",
    failed: false,
  });
  assert.deepEqual(toolStepView("web_fetch", null, "失败：超时"), {
    label: "读取网页",
    objectText: "",
    outcome: "失败：超时",
    failed: true,
  });
});

test("过程线摘要：一步说清对象，多步只列动词并计数，超过三种收成「等」", () => {
  const step = (label, objectText = "") => ({ label, objectText, outcome: "", failed: false });
  assert.equal(trailSummary([step("搜索网页", "「深圳天气」")]), "搜索网页 「深圳天气」");
  assert.equal(trailSummary([step("搜索网页", "「a」"), step("读取网页"), step("搜索网页", "「b」")]), "搜索网页 ×2、读取网页");
  assert.equal(trailSummary([step("a"), step("b"), step("c"), step("d")]), "a、b、c 等");
  assert.equal(trailSummary([]), "处理中");
});

test("明细：参数翻成字段名，搜索结果排成列表，网页正文排成可读文本，其余留原始数据", () => {
  const search = toolDetailModel(
    detail(
      "web_search",
      { query: "深圳天气" },
      JSON.stringify({
        count: 2,
        note: "以上是摘要",
        results: [
          { title: "深圳市_百度百科", url: "https://baike.baidu.com/item/x", snippet: "深圳&amp;气候" },
          { title: "t2", url: "", snippet: "" },
        ],
      }),
    ),
  );
  assert.deepEqual(search.params, [{ label: "关键词", value: "深圳天气", mono: false }]);
  assert.equal(search.result.kind, "search");
  assert.equal(search.result.note, "以上是摘要");
  assert.deepEqual(search.result.items[0], {
    title: "深圳市_百度百科",
    url: "https://baike.baidu.com/item/x",
    host: "baike.baidu.com",
    snippet: "深圳&气候",
  });

  const page = toolDetailModel(
    detail("web_fetch", { url: "https://a.b/c", max_chars: 8000 }, JSON.stringify({ title: "标题", text: "正文", truncated: true })),
  );
  assert.deepEqual(
    page.params.map((row) => row.label),
    ["网址", "最多字符"],
  );
  assert.deepEqual(page.result, { kind: "text", note: "", title: "标题", text: "正文", truncated: true });

  const snapshot = toolDetailModel(
    detail("browser_snapshot", {}, JSON.stringify({ text: "x", elements: ['[1] 链接 "首页"', "[2] 输入框"] })),
  );
  assert.deepEqual(snapshot.result, {
    kind: "list",
    note: "",
    items: ['[1] 链接 "首页"', "[2] 输入框"],
    more: 0,
  });

  const status = toolDetailModel(detail("set_task_status", { task_id: "01a2b22b-0000-4000-8000-000000000000", status: "done" }, JSON.stringify({ title: "买菜", status: "done" })));
  assert.deepEqual(status.params, [
    { label: "任务 ID", value: "01a2b22b-0000-4000-8000-000000000000", mono: true },
    { label: "状态", value: "已完成", mono: false },
  ]);

  const overview = toolDetailModel(detail("workspace_overview", {}, JSON.stringify({ today: "2026-12-27", due_today: 1 })));
  assert.deepEqual(overview.params, []);
  assert.equal(overview.result.kind, "json");

  const failed = toolDetailModel(detail("web_fetch", { url: "https://a.b" }, "任务不存在：x", false));
  assert.equal(failed.failed, true);
  assert.equal(failed.reason, "任务不存在：x");
});

test("结果被网关截断、JSON 不完整时，尽量把正文抢救出来", () => {
  const raw = '{"url":"https://a.b/c","title":"标题","text":"正文继续\\n换行';
  const model = toolDetailModel(detail("web_fetch", { url: "https://a.b/c" }, raw));
  assert.equal(model.result.kind, "text");
  assert.equal(model.result.text, "正文继续\n换行");
  assert.equal(model.result.truncated, true);
  assert.equal(model.rawResult, raw);
});

test("原因清理、链接判定、截断", () => {
  assert.equal(shortReason("失败：连接超时：https://x.y/z"), "连接超时");
  assert.equal(isWebUrl("https://a.b"), true);
  assert.equal(isWebUrl("javascript:alert(1)"), false);
  assert.equal(clip("字字字字字", 3), "字字字…");
  assert.equal(clip("短", 3), "短");
});
