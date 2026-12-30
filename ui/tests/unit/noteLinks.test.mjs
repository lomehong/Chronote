import assert from "node:assert/strict";
import { test } from "node:test";

import {
  findTitleRefs,
  isNoteLinkHref,
  parseNoteLinkHref,
} from "../../src/shared/noteLinks.ts";

const titles = [
  { id: "n-work", name: "工作手册" },
  { id: "n-long", name: "knowledge-map.html｜知识地图单页可视化 (2026-12-30)" },
];

test("isNoteLinkHref：只认 chronote-note:// 前缀（大小写不敏感）", () => {
  assert.equal(isNoteLinkHref("chronote-note://01ab"), true);
  assert.equal(isNoteLinkHref("CHRONOTE-NOTE://01ab"), true);
  assert.equal(isNoteLinkHref("https://example.com"), false);
  assert.equal(isNoteLinkHref("chronote-notex://01ab"), false);
  assert.equal(isNoteLinkHref(""), false);
});

test("parseNoteLinkHref：无锚 / 章节锚 / 文字锚 / 未知锚", () => {
  assert.deepEqual(parseNoteLinkHref("chronote-note://01ab"), { id: "01ab" });
  assert.deepEqual(parseNoteLinkHref("CHRONOTE-NOTE://01ab"), { id: "01ab" });
  assert.deepEqual(parseNoteLinkHref("chronote-note://01ab#h=%E4%BD%BF%E7%94%A8"), {
    id: "01ab",
    heading: "使用",
  });
  assert.deepEqual(parseNoteLinkHref("chronote-note://01ab#t=%E4%B8%80%E5%8F%A5%E5%8E%9F%E6%96%87"), {
    id: "01ab",
    text: "一句原文",
  });
  // 未编码的中文锚：解码失败回退原文
  assert.deepEqual(parseNoteLinkHref("chronote-note://01ab#h=使用方法"), {
    id: "01ab",
    heading: "使用方法",
  });
  // 空锚退化为只跳到笔记
  assert.deepEqual(parseNoteLinkHref("chronote-note://01ab#h="), { id: "01ab" });
  assert.deepEqual(parseNoteLinkHref("chronote-note://01ab#t="), { id: "01ab" });
  // 未知锚不猜：只跳到笔记
  assert.deepEqual(parseNoteLinkHref("chronote-note://01ab#foo=1"), { id: "01ab" });
  // 空 id / 非笔记链接 → null
  assert.equal(parseNoteLinkHref("chronote-note://"), null);
  assert.equal(parseNoteLinkHref("chronote-note://#h=使用"), null);
  assert.equal(parseNoteLinkHref("https://example.com"), null);
  assert.equal(parseNoteLinkHref(""), null);
});

test("findTitleRefs：《精确标题》整体成为区间（含书名号）", () => {
  const text = "已经准备好，保存在新笔记《工作手册》里。";
  assert.deepEqual(findTitleRefs(text, titles), [{ start: 12, end: 18, id: "n-work" }]);
});

test("findTitleRefs：长标题（含标点与空格）", () => {
  const text = "保存在《knowledge-map.html｜知识地图单页可视化 (2026-12-30)》里。";
  assert.deepEqual(findTitleRefs(text, titles), [
    { start: 3, end: 3 + titles[1].name.length + 2, id: "n-long" },
  ]);
});

test("findTitleRefs：多处出现、无匹配、无闭合、部分匹配不误伤", () => {
  const two = "《工作手册》在前，《工作手册》在后。";
  const refs = findTitleRefs(two, titles);
  assert.equal(refs.length, 2);
  assert.deepEqual(refs.map((r) => two.slice(r.start, r.end)), ["《工作手册》", "《工作手册》"]);
  // 不是库里的标题：不出区间
  assert.deepEqual(findTitleRefs("《随便什么》", titles), []);
  // 没有闭合书名号：不处理
  assert.deepEqual(findTitleRefs("《工作手册", titles), []);
  // 部分匹配不算：必须完整标题
  assert.deepEqual(findTitleRefs("《工作》", [{ id: "x", name: "工作手册" }]), []);
  // 空标题不参与
  assert.deepEqual(findTitleRefs("《》", [{ id: "x", name: "" }]), []);
  // 同名多篇：按 id 稳定取第一篇（构造上由调用方保证，这里只验证映射生效）
  assert.deepEqual(findTitleRefs("《工作手册》", [{ id: "b", name: "工作手册" }, { id: "a", name: "工作手册" }]), [
    { start: 0, end: 6, id: "b" },
  ]);
});

test("findTitleRefs：同一位置更长的标题优先", () => {
  const ts = [
    { id: "short", name: "周会" },
    { id: "long", name: "周会记录" },
  ];
  const refs = findTitleRefs("见《周会记录》一文", ts);
  assert.equal(refs.length, 1);
  assert.equal(refs[0].id, "long");
  assert.equal(refs[0].start, 1);
  assert.equal(refs[0].end, 7);
});
