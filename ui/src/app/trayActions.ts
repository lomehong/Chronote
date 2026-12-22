// 托盘动作解析（技术方案 §23）：应用壳 `tray.rs` 经 `tray-action` 事件送来的载荷，
// 与其它 IPC 载荷一样不信任形状，进入 App 之前先校验。

import type { TrayAction } from "../shared/contract.ts";

/** 「前往」子菜单可到达的页面，与应用侧 `PageId` 一致。 */
export const TRAY_PAGES = ["today", "tasks", "plan", "notes", "review", "agent"] as const;

export type TrayPage = (typeof TRAY_PAGES)[number];

function isTrayPage(value: unknown): value is TrayPage {
  return typeof value === "string" && (TRAY_PAGES as readonly string[]).includes(value);
}

/** 载荷合法时返回规范化后的动作（丢掉多余字段），否则返回 null。 */
export function parseTrayAction(payload: unknown): TrayAction | null {
  if (!payload || typeof payload !== "object") return null;
  const action = (payload as { action?: unknown }).action;
  if (action === "quick-add" || action === "quit") return { action };
  if (action === "goto") {
    const page = (payload as { page?: unknown }).page;
    return isTrayPage(page) ? { action, page } : null;
  }
  return null;
}
