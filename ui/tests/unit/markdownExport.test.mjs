// Markdown 导出的默认文件名（技术方案 §26.3）：与 Rust 侧 export.rs::file_stem 同一套规则。

import test from "node:test";
import assert from "node:assert/strict";
import { exportFileStem, markdownFileName } from "../../src/shared/markdownExport.ts";

test("exportFileStem：普通标题原样使用，做成 .md 文件名", () => {
  assert.equal(exportFileStem("普通标题"), "普通标题");
  assert.equal(markdownFileName("周报"), "周报.md");
});

test("exportFileStem：Windows 不允许的字符与控制字符换成下划线，空白折成一个空格", () => {
  assert.equal(exportFileStem('a/b\\c:d*e?f"g<h>i|j'), "a_b_c_d_e_f_g_h_i_j");
  assert.equal(exportFileStem("制表\t符"), "制表 符");
  assert.equal(exportFileStem("\u0001删除符"), "_删除符");
  assert.equal(exportFileStem("  多个   空格  "), "多个 空格");
});

test("exportFileStem：去掉结尾的点和空格；空标题用「未命名笔记」", () => {
  assert.equal(exportFileStem("结尾有点... "), "结尾有点");
  assert.equal(exportFileStem("..."), "未命名笔记");
  assert.equal(exportFileStem("   "), "未命名笔记");
  assert.equal(exportFileStem(""), "未命名笔记");
  assert.equal(exportFileStem("???"), "___");
});

test("exportFileStem：保留设备名前面加下划线", () => {
  assert.equal(exportFileStem("con"), "_con");
  assert.equal(exportFileStem("COM1"), "_COM1");
  assert.equal(exportFileStem("lpt9"), "_lpt9");
  assert.equal(exportFileStem("console"), "console");
});

test("exportFileStem：截到 80 个字符且不切断字符", () => {
  assert.equal([...exportFileStem("字".repeat(120))].length, 80);
  const mixed = exportFileStem("a".repeat(79) + "é".repeat(10));
  assert.equal([...mixed].length, 80);
  assert.ok(mixed.endsWith("é"));
  // 截断后结尾刚好是空格：仍然去掉
  assert.equal(exportFileStem("b".repeat(79) + " 尾巴"), "b".repeat(79));
});
