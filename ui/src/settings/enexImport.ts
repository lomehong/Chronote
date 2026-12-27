// 印象笔记导入的界面文案（技术方案 §29，界面 S24）：把导入报告变成确认 / 完成 sheet 的清单。
// 纯逻辑，便于单测；sheet 本身在 SettingsApp.tsx。

import type { EnexImportReport } from "../shared/contract.ts";

/** 确认 sheet 里的那几行。 */
export function confirmLines(report: EnexImportReport): string[] {
  const lines = [filesLine(report)];
  lines.push(report.total === 1 ? "共 1 条笔记" : `共 ${report.total} 条笔记`);
  if (report.duplicates > 0) {
    lines.push(`其中 ${report.duplicates} 条之前导入过，将跳过`);
  }
  if (report.attachments_skipped > 0) {
    lines.push(`${report.attachments_skipped} 个图片 / 附件不会导入`);
  }
  if (report.plain_text_fallback > 0) {
    lines.push(`${report.plain_text_fallback} 条正文不是合法的 XML，会按纯文字导入`);
  }
  return lines;
}

/** 完成 sheet（正式导入之后）里的那几行；为 0 的项不列。 */
export function doneLines(report: EnexImportReport): string[] {
  const lines = [
    report.new_notes === 1 ? "已导入 1 条笔记" : `已导入 ${report.new_notes} 条笔记`,
    `来自${sourceText(report)}`,
  ];
  if (report.duplicates > 0) {
    lines.push(`跳过 ${report.duplicates} 条之前导入过的`);
  }
  if (report.attachments_skipped > 0) {
    lines.push(`${report.attachments_skipped} 个图片 / 附件没有导入`);
  }
  if (report.truncated > 0) {
    lines.push(`${report.truncated} 条超长，标题或正文被截断`);
  }
  if (report.plain_text_fallback > 0) {
    lines.push(`${report.plain_text_fallback} 条正文不是合法的 XML，按纯文字导入`);
  }
  return lines;
}

/** 来源的说法：「笔记本：工作」或「2 个笔记本：工作、生活」。 */
function sourceText(report: EnexImportReport): string {
  const names = report.files.map((file) => file.notebook);
  if (names.length <= 1) {
    return `笔记本：${names[0] ?? ""}`;
  }
  return `${names.length} 个笔记本：${names.join("、")}`;
}

/** 确认 sheet 的第一行。 */
export function filesLine(report: EnexImportReport): string {
  return sourceText(report);
}

/** 确认 sheet 的主按钮。 */
export function confirmActionLabel(report: EnexImportReport): string {
  return report.new_notes === 1 ? "导入 1 条笔记" : `导入 ${report.new_notes} 条笔记`;
}

/** 没有新笔记时 sheet 里的说明。 */
export function nothingToImportText(report: EnexImportReport): string {
  if (report.total === 0) {
    return "所选文件里没有笔记。";
  }
  return report.duplicates === 1
    ? "所选文件里的 1 条笔记之前导入过。"
    : `所选文件里的 ${report.duplicates} 条笔记之前都导入过。`;
}
