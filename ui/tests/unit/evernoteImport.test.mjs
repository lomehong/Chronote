import { test } from "node:test";
import assert from "node:assert/strict";
import { interruptedText, notebookSummary, progressText, selectedNotes } from "../../src/settings/evernoteImport.ts";

const catalog = {
  total: 120,
  notebooks: [
    { guid: "a", name: "工作", notes: 100 },
    { guid: "b", name: "生活", notes: 20 },
  ],
};

test("笔记本面板：所选条数与汇总一句", () => {
  assert.equal(selectedNotes(catalog, new Set(["a", "b"])), 120);
  assert.equal(selectedNotes(catalog, new Set(["b"])), 20);
  assert.equal(selectedNotes(catalog, new Set(["不存在的"])), 0);
  assert.equal(notebookSummary(catalog, new Set(["a", "b"])), "已选 2 个笔记本 · 120 条笔记");
  assert.equal(notebookSummary(catalog, new Set(["b"])), "已选 1 个笔记本 · 20 条笔记");
  assert.equal(notebookSummary(catalog, new Set()), "还没有勾选要导入的笔记本");
});

test("进行中面板：三个阶段的一行字", () => {
  assert.equal(progressText({ phase: "reading", done: 0, total: 0, wait_secs: 0 }, null, 0), "正在读取笔记本与笔记列表…");
  assert.equal(progressText({ phase: "saving", done: 0, total: 0, wait_secs: 0 }, null, 0), "正在把笔记写进时简…");
  assert.equal(
    progressText({ phase: "downloading", done: 0, total: 0, wait_secs: 0 }, null, 0),
    "所选的笔记之前都导入过，没有要下载的",
  );
});

test("进行中面板：限流暂停时说还要等多久", () => {
  assert.equal(
    progressText({ phase: "waiting", done: 300, total: 2562, wait_secs: 45 }, null, 0),
    "印象笔记限制了请求频率，45 秒后继续…（已下载 300 / 2562）",
  );
  assert.equal(
    progressText({ phase: "waiting", done: 300, total: 2562, wait_secs: 723 }, null, 0),
    "印象笔记限制了请求频率，约 13 分钟后继续…（已下载 300 / 2562）",
  );
});

test("进行中面板：剩余时间只在估得准的时候说", () => {
  const down = (done, total) => ({ phase: "downloading", done, total });
  // 还不知道什么时候开跑、或不足 20 条：不估
  assert.equal(progressText(down(50, 100), null, 0), "正在下载笔记 50 / 100");
  assert.equal(progressText(down(5, 100), 0, 60_000), "正在下载笔记 5 / 100");
  // 开跑不足 3 秒：不估
  assert.equal(progressText(down(40, 100), 1_000, 3_000), "正在下载笔记 40 / 100");
  // 40 条用了 20 秒 → 每条半秒 → 剩 60 条约 30 秒
  assert.equal(progressText(down(40, 100), 0, 20_000), "正在下载笔记 40 / 100（约剩 30 秒）");
  // 40 条用了 40 秒 → 剩 120 条约 120 秒 → 说成 2 分钟
  assert.equal(progressText(down(40, 160), 0, 40_000), "正在下载笔记 40 / 160（约剩 2 分钟）");
  // 估出来不足 5 秒：不说
  assert.equal(progressText(down(99, 100), 0, 99_000), "正在下载笔记 99 / 100");
});

test("限流中止：说明已导入的保留着、还剩多少", () => {
  const report = {
    files: [{ file: "工作", notebook: "工作", notes: 100 }],
    total: 2562,
    new_notes: 300,
    duplicates: 0,
    attachments_skipped: 12,
    truncated: 0,
    plain_text_fallback: 0,
    interrupted: { reason: "印象笔记限制了请求频率，请过 61 分钟左右再试。", remaining: 2262 },
  };
  assert.equal(
    interruptedText(report),
    "印象笔记限制了请求频率，请过 61 分钟左右再试。 已导入的笔记都保留着。还剩 2262 条没导，等恢复后再导一次会接着导（只导没导过的）。",
  );
  assert.equal(
    interruptedText({ ...report, interrupted: { ...report.interrupted, remaining: 0 } }),
    "印象笔记限制了请求频率，请过 61 分钟左右再试。 已导入的笔记都保留着。",
    "没有剩余时不说「接着导」",
  );
  const complete = { ...report, interrupted: undefined };
  assert.equal(interruptedText(complete), "");
});
