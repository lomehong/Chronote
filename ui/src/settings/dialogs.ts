// 备份 / 恢复的文件选择对话框（技术方案 9.3：前端经 dialog 插件打开，路径传给后端）。
// 调试构建下后端可预设下一次「对话框返回值」，让真机自动化走通真实保存 / 打开流程而不弹系统窗口；
// 发布构建没有该命令（invoke 被拒绝后忽略），始终打开系统对话框。

import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { backupFileName } from "./backup.ts";

const BACKUP_FILTERS = [{ name: "时简备份", extensions: ["json"] }];

async function injectedDialogPath(): Promise<string | null> {
  try {
    const value = await invoke<string | null>("debug_take_dialog_path");
    return typeof value === "string" ? value : null;
  } catch {
    return null;
  }
}

/** 选择完整备份的保存位置；取消返回 null。 */
export async function pickBackupSavePath(): Promise<string | null> {
  const injected = await injectedDialogPath();
  if (injected !== null) return injected;
  const picked = await save({
    title: "保存完整备份",
    defaultPath: backupFileName(new Date()),
    filters: BACKUP_FILTERS,
  });
  return typeof picked === "string" ? picked : null;
}

/** 选择要检查 / 恢复的备份文件；取消返回 null。 */
export async function pickBackupOpenPath(): Promise<string | null> {
  const injected = await injectedDialogPath();
  if (injected !== null) return injected;
  const picked = await open({
    title: "选择备份文件",
    multiple: false,
    directory: false,
    filters: BACKUP_FILTERS,
  });
  return typeof picked === "string" ? picked : null;
}

function diagnosticsFileName(date: Date): string {
  const pad = (n: number): string => String(n).padStart(2, "0");
  return `chronote-diagnostics-${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}.json`;
}

/** 选择诊断信息的保存位置（技术方案 §25.3）；取消返回 null。 */
export async function pickDiagnosticsSavePath(): Promise<string | null> {
  const injected = await injectedDialogPath();
  if (injected !== null) return injected;
  const picked = await save({
    title: "保存诊断信息",
    defaultPath: diagnosticsFileName(new Date()),
    filters: [{ name: "诊断信息", extensions: ["json"] }],
  });
  return typeof picked === "string" ? picked : null;
}
