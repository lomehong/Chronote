// 本地数据读取 / 搜索中的轻量状态：保留页面骨架，不把等待误呈现为空数据。
export function LoadingState({ label, compact = false }: { label: string; compact?: boolean }) {
  return (
    <div className={compact ? "loading-state loading-state--compact" : "loading-state"} role="status" aria-live="polite">
      <span className="spinner" aria-hidden="true" />
      <span>{label}</span>
    </div>
  );
}
