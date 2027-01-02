// 页面顶部的提示条（成功 / 操作结果 / 错误）。错误用 role=alert，其余 role=status（ui-design §10）。

import { Icon } from "./icons.tsx";

export interface Notice {
  kind: "info" | "error";
  title: string;
  body?: string;
  /** 可选操作（如加载失败时的「重试」） */
  actionLabel?: string;
  onAction?: () => void;
}

export function NoticeBar({ notice, onClose }: { notice: Notice | null; onClose: () => void }) {
  if (!notice) return null;
  const error = notice.kind === "error";
  return (
    <div className={error ? "notice is-error" : "notice"} role={error ? "alert" : "status"}>
      <Icon name={error ? "warn" : "info"} />
      <span className="notice-copy">
        <span className="nt">{notice.title}</span>
        {notice.body ? <span className="nb">{notice.body}</span> : null}
      </span>
      {notice.actionLabel && notice.onAction ? (
        <button type="button" className="btn btn--sm" onClick={notice.onAction}>
          {notice.actionLabel}
        </button>
      ) : null}
      <button type="button" className="ibtn" aria-label="关闭提示" onClick={onClose}>
        <Icon name="close" />
      </button>
    </div>
  );
}
