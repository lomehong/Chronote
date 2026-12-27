import assert from "node:assert/strict";
import { test } from "node:test";

import { confirmActionLabel, confirmLines, doneLines, nothingToImportText } from "../../src/settings/enexImport.ts";

const report = (extra = {}) => ({
  files: [{ file: "C:/导出/工作.enex", notebook: "工作", notes: 3 }],
  total: 3,
  new_notes: 3,
  duplicates: 0,
  attachments_skipped: 0,
  truncated: 0,
  plain_text_fallback: 0,
  ...extra,
});

test("确认 sheet：只有不为 0 的项才列出，单文件的笔记本名直接写出来", () => {
  assert.deepEqual(confirmLines(report()), ["笔记本：工作", "共 3 条笔记"]);
  assert.deepEqual(
    confirmLines(
      report({
        duplicates: 1,
        attachments_skipped: 2,
        plain_text_fallback: 1,
        files: [
          { file: "a.enex", notebook: "工作", notes: 2 },
          { file: "b.enex", notebook: "生活", notes: 1 },
        ],
      }),
    ),
    ["2 个笔记本：工作、生活", "共 3 条笔记", "其中 1 条之前导入过，将跳过", "2 个图片 / 附件不会导入", "1 条正文不是合法的 XML，会按纯文字导入"],
  );
  assert.equal(confirmActionLabel(report()), "导入 3 条笔记");
  assert.equal(confirmActionLabel(report({ new_notes: 1 })), "导入 1 条笔记");
});

test("完成 sheet：已导入、跳过、附件、截断、纯文字兜底各一行", () => {
  assert.deepEqual(doneLines(report({ new_notes: 1 })), ["已导入 1 条笔记", "来自笔记本：工作"]);
  assert.deepEqual(
    doneLines(report({ new_notes: 2, duplicates: 1, attachments_skipped: 4, truncated: 1, plain_text_fallback: 2 })),
    ["已导入 2 条笔记", "来自笔记本：工作", "跳过 1 条之前导入过的", "4 个图片 / 附件没有导入", "1 条超长，标题或正文被截断", "2 条正文不是合法的 XML，按纯文字导入"],
  );
});

test("没有新笔记：空文件与全部重复的说法不同", () => {
  assert.equal(nothingToImportText(report({ total: 0 })), "所选文件里没有笔记。");
  assert.equal(nothingToImportText(report({ total: 1, new_notes: 0, duplicates: 1 })), "所选文件里的 1 条笔记之前导入过。");
  assert.equal(nothingToImportText(report({ total: 3, new_notes: 0, duplicates: 3 })), "所选文件里的 3 条笔记之前都导入过。");
});
