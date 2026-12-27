// 备份 / 恢复 / 诊断 / 导出 / 印象笔记导入的文件选择对话框（技术方案 9.3：前端经 dialog 插件打开，路径传给后端）。
// 对话框本身与「调试构建下预设返回值」的逻辑在 ui/src/shared/fileDialogs.ts；这里只定各功能的标题、默认文件名与过滤。

import { pickOpenPath, pickOpenPaths, pickSavePath } from "../shared/fileDialogs.ts";
import { backupFileName } from "./backup.ts";

const BACKUP_FILTERS = [{ name: "时简备份", extensions: ["json"] }];
// `.notes` 是印象笔记的导出扩展名：2022 年起导出的正文是加密的，选了会在「导入失败」里说明原因——
// 比在对话框里直接看不见这个文件强（认不认以内容为准，在 Rust 侧判断）
const ENEX_FILTERS = [{ name: "印象笔记导出文件", extensions: ["enex", "notes"] }];

/** 选择完整备份的保存位置；取消返回 null。 */
export async function pickBackupSavePath(): Promise<string | null> {
  return pickSavePath({
    title: "保存完整备份",
    defaultPath: backupFileName(new Date()),
    filters: BACKUP_FILTERS,
  });
}

/** 选择要检查 / 恢复的备份文件；取消返回 null。 */
export async function pickBackupOpenPath(): Promise<string | null> {
  return pickOpenPath({ title: "选择备份文件", filters: BACKUP_FILTERS });
}

/** 选择要导入的印象笔记 / Evernote 导出文件（技术方案 §29，可多选）；取消返回 null。 */
export async function pickEnexOpenPaths(): Promise<string[] | null> {
  return pickOpenPaths({ title: "选择印象笔记导出的笔记", filters: ENEX_FILTERS });
}

function diagnosticsFileName(date: Date): string {
  const pad = (n: number): string => String(n).padStart(2, "0");
  return `chronote-diagnostics-${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}.json`;
}

/** 选择诊断信息的保存位置（技术方案 §25.3）；取消返回 null。 */
export async function pickDiagnosticsSavePath(): Promise<string | null> {
  return pickSavePath({
    title: "保存诊断信息",
    defaultPath: diagnosticsFileName(new Date()),
    filters: [{ name: "诊断信息", extensions: ["json"] }],
  });
}
