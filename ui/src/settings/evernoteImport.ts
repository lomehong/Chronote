// 从印象笔记账号导入（技术方案 §30，界面 S25）的界面文案：笔记本面板的勾选汇总、进行中面板的一行字。
// 纯逻辑，便于单测；面板本身在 SettingsApp.tsx。

import type { EnexImportReport, EvernoteCatalog, EvernoteImportProgress } from "../shared/contract.ts";

/** 账号导入没跑完时面板里的那段话：原因 + 已导入的保留着 + 还剩多少。 */
export function interruptedText(report: EnexImportReport): string {
  const interrupted = report.interrupted;
  if (!interrupted) {
    return "";
  }
  const left =
    interrupted.remaining > 0
      ? `还剩 ${interrupted.remaining} 条没导，等恢复后再导一次会接着导（只导没导过的）。`
      : "";
  return `${interrupted.reason} 已导入的笔记都保留着。${left}`;
}

/** 所选笔记本的笔记总条数。 */
export function selectedNotes(catalog: EvernoteCatalog, selected: ReadonlySet<string>): number {
  return catalog.notebooks
    .filter((nb) => selected.has(nb.guid))
    .reduce((sum, nb) => sum + nb.notes, 0);
}

/** 笔记本面板底部的一句：「已选 3 个笔记本 · 120 条笔记」；一个都没勾时提醒。 */
export function notebookSummary(catalog: EvernoteCatalog, selected: ReadonlySet<string>): string {
  const picked = catalog.notebooks.filter((nb) => selected.has(nb.guid)).length;
  if (picked === 0) {
    return "还没有勾选要导入的笔记本";
  }
  return `已选 ${picked} 个笔记本 · ${selectedNotes(catalog, selected)} 条笔记`;
}

/** 进行中面板的一行字。`startedAtMs` 是下载开始的时刻（第一次收到下载进度时记），估剩余时间用。 */
export function progressText(
  progress: EvernoteImportProgress,
  startedAtMs: number | null,
  nowMs: number,
): string {
  switch (progress.phase) {
    case "reading":
      return "正在读取笔记本与笔记列表…";
    case "saving":
      return "正在把笔记写进时简…";
    case "waiting": {
      const left =
        progress.wait_secs >= 60 ? `约 ${Math.ceil(progress.wait_secs / 60)} 分钟` : `${progress.wait_secs} 秒`;
      return `印象笔记限制了请求频率，${left}后继续…（已下载 ${progress.done} / ${progress.total}）`;
    }
    case "downloading": {
      if (progress.total === 0) {
        return "所选的笔记之前都导入过，没有要下载的";
      }
      const left = remainingText(progress, startedAtMs, nowMs);
      return left
        ? `正在下载笔记 ${progress.done} / ${progress.total}（约剩 ${left}）`
        : `正在下载笔记 ${progress.done} / ${progress.total}`;
    }
  }
}

/** 粗略的剩余时间：至少下完 20 条、开跑 3 秒后才估；估出来不足 5 秒就不说。 */
function remainingText(
  progress: EvernoteImportProgress,
  startedAtMs: number | null,
  nowMs: number,
): string {
  if (startedAtMs === null || progress.done < 20 || progress.done >= progress.total) {
    return "";
  }
  const elapsed = nowMs - startedAtMs;
  if (elapsed < 3_000) {
    return "";
  }
  const seconds = Math.round(((progress.total - progress.done) * elapsed) / progress.done / 1_000);
  if (seconds < 5) {
    return "";
  }
  if (seconds < 60) {
    return `${seconds} 秒`;
  }
  return `${Math.ceil(seconds / 60)} 分钟`;
}
