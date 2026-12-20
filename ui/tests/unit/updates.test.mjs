// 在线升级状态展示辅助：进度百分比、字节格式化与各阶段文案。

import test from "node:test";
import assert from "node:assert/strict";
import { fmtBytes, isUpdateBusy, updateProgressPct, updateStatusText } from "../../src/settings/updates.ts";

const base = {
  current_version: "0.1.0",
  auto_update: true,
  state: "idle",
  available_version: null,
  notes: null,
  downloaded_bytes: 0,
  total_bytes: null,
  progress: null,
  message: "尚未检查更新",
  last_checked_at: null,
  last_error: null,
  manual: false,
};

test("fmtBytes 格式化 B / KB / MB 与非法值", () => {
  assert.equal(fmtBytes(0), "0 B");
  assert.equal(fmtBytes(-5), "0 B");
  assert.equal(fmtBytes(512), "512 B");
  assert.equal(fmtBytes(2048), "2.0 KB");
  assert.equal(fmtBytes(5 * 1024 * 1024), "5.0 MB");
  assert.equal(fmtBytes(Number.NaN), "0 B");
});

test("updateProgressPct 优先 progress，其次下载字节比，并夹在 0..100", () => {
  assert.equal(updateProgressPct({ ...base, progress: 0.426 }), 43);
  assert.equal(updateProgressPct({ ...base, progress: 1.5 }), 100);
  assert.equal(updateProgressPct({ ...base, progress: -0.2 }), 0);
  assert.equal(updateProgressPct({ ...base, downloaded_bytes: 50, total_bytes: 200 }), 25);
  assert.equal(updateProgressPct({ ...base, total_bytes: 0 }), null);
  assert.equal(updateProgressPct(null), null);
});

test("isUpdateBusy 只在检查 / 下载 / 安装阶段为真", () => {
  for (const state of ["checking", "downloading", "installing"]) {
    assert.equal(isUpdateBusy({ ...base, state }), true, state);
  }
  for (const state of ["idle", "up_to_date", "available", "error"]) {
    assert.equal(isUpdateBusy({ ...base, state }), false, state);
  }
  assert.equal(isUpdateBusy(null), false);
});

test("updateStatusText 覆盖各状态并包含版本与进度", () => {
  assert.equal(updateStatusText({ ...base, state: "checking" }), "正在检查更新…");
  assert.equal(updateStatusText({ ...base, state: "up_to_date" }), "当前已是最新版本");
  assert.equal(
    updateStatusText({ ...base, state: "available", available_version: "0.2.0" }),
    "发现新版本 v0.2.0，准备自动更新…",
  );
  const downloading = updateStatusText({
    ...base,
    state: "downloading",
    available_version: "0.2.0",
    downloaded_bytes: 512 * 1024,
    total_bytes: 1024 * 1024,
    progress: 0.5,
  });
  assert.equal(downloading, "正在下载更新 v0.2.0 · 50% · 512.0 KB / 1.0 MB");
  assert.equal(
    updateStatusText({ ...base, state: "installing", message: "正在安装更新 v0.2.0，应用即将重启…" }),
    "正在安装更新 v0.2.0，应用即将重启…",
  );
  assert.equal(
    updateStatusText({ ...base, state: "error", last_error: "签名校验失败" }),
    "签名校验失败",
  );
});
