// 备份文件默认命名（技术方案 7.1）：chronote-backup-YYYYMMDD-HHMMSS.json（本地时间）。

import test from "node:test";
import assert from "node:assert/strict";
import { backupFileName, fileStamp } from "../../src/settings/backup.ts";

test("backupFileName 使用本地时间与固定前缀", () => {
  assert.equal(backupFileName(new Date(2026, 11, 20, 13, 4, 5)), "chronote-backup-20261220-130405.json");
  assert.equal(backupFileName(new Date(2027, 0, 2, 0, 0, 0)), "chronote-backup-20270102-000000.json");
  assert.equal(fileStamp(new Date(2026, 8, 1, 9, 59, 59)), "20260901-095959");
});
