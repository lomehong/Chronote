// 文件选择 / 保存对话框的公共部分（技术方案 9.3：前端经 dialog 插件打开，路径传给后端）。
// 调试构建下后端可预设下一次「对话框返回值」，让真机自动化走通真实的保存 / 打开流程而不弹系统窗口；
// 发布构建没有该命令（invoke 被拒绝后忽略），始终打开系统对话框。
// 备份 / 诊断信息 / Markdown 导出都用这里：各功能只提供标题、默认文件名与类型过滤。

import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";

export interface FileFilter {
  name: string;
  extensions: string[];
}

export interface SavePathOptions {
  title: string;
  /** 默认文件名（可带目录） */
  defaultPath: string;
  filters: FileFilter[];
}

export interface OpenPathOptions {
  title: string;
  filters: FileFilter[];
}

export interface DirectoryPathOptions {
  title: string;
  defaultPath?: string;
}

async function injectedDialogPath(): Promise<string | null> {
  try {
    const value = await invoke<string | null>("debug_take_dialog_path");
    return typeof value === "string" ? value : null;
  } catch {
    return null;
  }
}

/** 「保存」对话框：返回要写入的文件路径；取消返回 null。 */
export async function pickSavePath(options: SavePathOptions): Promise<string | null> {
  const injected = await injectedDialogPath();
  if (injected !== null) return injected;
  const picked = await save(options);
  return typeof picked === "string" ? picked : null;
}

/** 「打开文件」对话框（单选）；取消返回 null。 */
export async function pickOpenPath(options: OpenPathOptions): Promise<string | null> {
  const injected = await injectedDialogPath();
  if (injected !== null) return injected;
  const picked = await open({
    title: options.title,
    multiple: false,
    directory: false,
    filters: options.filters,
  });
  return typeof picked === "string" ? picked : null;
}

/** 「打开文件」对话框（可多选）；取消返回 null。调试钩子预设的是单个路径，包成一个元素。 */
export async function pickOpenPaths(options: OpenPathOptions): Promise<string[] | null> {
  const injected = await injectedDialogPath();
  if (injected !== null) return [injected];
  const picked = await open({
    title: options.title,
    multiple: true,
    directory: false,
    filters: options.filters,
  });
  if (picked === null) return null;
  const list = Array.isArray(picked) ? picked : [picked];
  const paths = list.filter((item): item is string => typeof item === "string" && item !== "");
  return paths.length > 0 ? paths : null;
}

/** 选择一个文件夹（技术方案 §26.3「导出全部笔记」用）；取消返回 null。 */
export async function pickDirectoryPath(options: DirectoryPathOptions): Promise<string | null> {
  const injected = await injectedDialogPath();
  if (injected !== null) return injected;
  const picked = await open({
    title: options.title,
    multiple: false,
    directory: true,
    defaultPath: options.defaultPath,
  });
  return typeof picked === "string" ? picked : null;
}
