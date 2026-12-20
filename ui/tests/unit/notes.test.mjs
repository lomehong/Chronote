// 笔记保存状态机的纯规则（技术方案 5.3、产品 7.6）：字符计数、上限提示、状态文案。

import test from "node:test";
import assert from "node:assert/strict";
import {
  charCount,
  displayTitle,
  limitMessage,
  NOTE_BODY_MAX,
  NOTE_TITLE_MAX,
  saveStatusInfo,
} from "../../src/notes/autosave.ts";

test("charCount 按 Unicode 标量计数（增补平面字符算 1）", () => {
  assert.equal(charCount(""), 0);
  assert.equal(charCount("abc"), 3);
  assert.equal(charCount("中文"), 2);
  assert.equal(charCount("😀"), 1);
  assert.equal(charCount("a😀中"), 3);
});

test("limitMessage：标题 200 与正文 100,000 的边界", () => {
  assert.equal(NOTE_TITLE_MAX, 200);
  assert.equal(NOTE_BODY_MAX, 100000);
  assert.equal(limitMessage("", ""), "");
  assert.equal(limitMessage("题".repeat(200), ""), "");
  // 标题保存时去首尾空白：带空白的 200 字仍合法
  assert.equal(limitMessage("  " + "题".repeat(200) + "  ", ""), "");
  const titleErr = limitMessage("题".repeat(201), "");
  assert.ok(titleErr.includes("200") && titleErr.includes("201") && titleErr.includes("无法保存"));
  assert.equal(limitMessage("", "文".repeat(100000)), "");
  const bodyErr = limitMessage("", "文".repeat(100001));
  assert.ok(bodyErr.includes("100,000") && bodyErr.includes("100,001"));
  assert.ok(bodyErr.includes("已保存的正文没有被改动"));
  // 正文超限优先于标题超限
  assert.ok(limitMessage("题".repeat(201), "文".repeat(100001)).startsWith("正文超过"));
  // 增补平面字符按标量计
  assert.equal(limitMessage("", "😀".repeat(100000)), "");
  assert.notEqual(limitMessage("", "😀".repeat(100001)), "");
});

test("displayTitle：空标题显示「未命名笔记」", () => {
  assert.equal(displayTitle(""), "未命名笔记");
  assert.equal(displayTitle("   "), "未命名笔记");
  assert.equal(displayTitle("读书笔记"), "读书笔记");
});

test("saveStatusInfo：四态 + 超限的文案、语气与重试", () => {
  assert.deepEqual(saveStatusInfo("saved", false), {
    cls: "save", text: "已保存", tone: "saved", alert: false, retry: false,
  });
  assert.deepEqual(saveStatusInfo("dirty", false), {
    cls: "save is-dirty", text: "未保存", tone: "dirty", alert: false, retry: false,
  });
  assert.deepEqual(saveStatusInfo("saving", false), {
    cls: "save is-saving", text: "保存中…", tone: "saving", alert: false, retry: false,
  });
  assert.deepEqual(saveStatusInfo("failed", false), {
    cls: "save is-failed", text: "保存失败，内容尚未写入本机", tone: "failed", alert: true, retry: true,
  });
  assert.deepEqual(saveStatusInfo("failed", true), {
    cls: "save is-failed", text: "超出上限，无法保存", tone: "limit", alert: true, retry: false,
  });
  // 超限时即使保存状态是 saved 也不显示「已保存」
  assert.equal(saveStatusInfo("saved", true).tone, "limit");
});
