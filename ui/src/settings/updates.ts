// 在线升级状态的展示辅助（纯函数）：设置窗口「更新」与主窗口进度提示共用。

import type { UpdateStatus } from "../shared/contract.ts";

export function isUpdateBusy(status: UpdateStatus | null): boolean {
  if (!status) return false;
  return status.state === "checking" || status.state === "downloading" || status.state === "installing";
}

export function updateProgressPct(status: UpdateStatus | null): number | null {
  if (!status) return null;
  if (typeof status.progress === "number" && Number.isFinite(status.progress)) {
    return Math.max(0, Math.min(100, Math.round(status.progress * 100)));
  }
  if (typeof status.total_bytes === "number" && status.total_bytes > 0) {
    return Math.max(0, Math.min(100, Math.round((status.downloaded_bytes / status.total_bytes) * 100)));
  }
  return null;
}

export function fmtBytes(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return "0 B";
  if (n < 1024) return `${Math.round(n)} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

export function updateStatusText(status: UpdateStatus): string {
  switch (status.state) {
    case "idle":
      return status.message || "尚未检查更新";
    case "checking":
      return "正在检查更新…";
    case "up_to_date":
      return "当前已是最新版本";
    case "available":
      return status.available_version
        ? `发现新版本 v${status.available_version}，准备自动更新…`
        : status.message || "发现新版本，准备自动更新…";
    case "downloading": {
      const label = status.available_version ? `v${status.available_version}` : "更新";
      const parts = [`正在下载更新 ${label}`];
      const pct = updateProgressPct(status);
      if (pct !== null) parts.push(`${pct}%`);
      if (typeof status.total_bytes === "number" && status.total_bytes > 0) {
        parts.push(`${fmtBytes(status.downloaded_bytes)} / ${fmtBytes(status.total_bytes)}`);
      }
      return parts.join(" · ");
    }
    case "installing":
      return status.message || "正在安装更新，应用即将重启…";
    case "error":
      return status.last_error || status.message || "更新失败";
    default:
      return status.message || "更新状态未知";
  }
}
