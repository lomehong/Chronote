// 主窗口右下角的在线升级进度提示（自动检查 → 自动下载 → 自动安装 → 重启）。
// 只展示进行中的状态与最近一次错误；"已是最新"等结果只在设置·更新里显示。

import type { UpdateStatus } from "./contract.ts";
import { Icon } from "./icons.tsx";
import { updateProgressPct, updateStatusText } from "../settings/updates.ts";

export function UpdateToast({
  status,
  dismissed,
  onDismiss,
}: {
  status: UpdateStatus;
  dismissed: boolean;
  onDismiss: () => void;
}) {
  const active =
    status.state === "available" || status.state === "downloading" || status.state === "installing";
  const error = status.state === "error";
  // 自动检查失败只记录在设置·更新里，不打扰主窗口；手动检查或安装阶段失败才提示。
  if (!active && !(error && !dismissed && status.manual)) return null;
  const pct = updateProgressPct(status);
  return (
    <div
      className={error ? "update-toast is-error" : "update-toast"}
      role={error ? "alert" : "status"}
      aria-live="polite"
      data-update-toast
      data-state={status.state}
    >
      <span className="update-toast-icon" aria-hidden="true">
        {error ? <Icon name="warn" /> : <span className="spinner" />}
      </span>
      <div className="update-toast-body">
        <span className="update-toast-title">{error ? "更新未完成" : "应用更新"}</span>
        <span className="update-toast-text">{updateStatusText(status)}</span>
        {!error && pct !== null && (status.state === "downloading" || status.state === "installing") ? (
          <span className="update-bar" aria-hidden="true">
            <span style={{ width: `${pct}%` }} />
          </span>
        ) : null}
      </div>
      {error ? (
        <button type="button" className="ibtn" aria-label="关闭更新提示" data-action="dismiss-update" onClick={onDismiss}>
          <Icon name="close" small />
        </button>
      ) : null}
    </div>
  );
}
