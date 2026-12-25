// 入口：挂载字体与样式；按窗口标签渲染主应用、设置窗口、托盘右键菜单窗口或快速捕获窗口。
// 主题偏好存在后端 meta（settings_get / theme_set），启动时先取回再渲染；首帧用 localStorage 缓存避免闪色。

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./styles/tokens.css";
import "./styles/fonts.css";
import "./styles/base.css";
import "./styles/controls.css";
import "./styles/shell.css";
import "./styles/detail.css";
import "./styles/plan.css";
import "./styles/notes.css";
import "./styles/markdown.css";
import "./styles/links.css";
import "./styles/review.css";
import "./styles/settings.css";
import "./styles/recovery.css";
import "./styles/agent.css";
import "./styles/updates.css";
import "./styles/overlays.css";
import "./styles/tray-menu.css";
import "./styles/capture.css";
import { App } from "./app/App.tsx";
import { SettingsApp } from "./settings/SettingsApp.tsx";
import { TrayMenuApp } from "./tray/TrayMenuApp.tsx";
import { CaptureApp } from "./capture/CaptureApp.tsx";
import type { SettingsInfo } from "./shared/contract.ts";
import * as ipc from "./shared/ipc.ts";
import { createThemeController, type ThemePref } from "./shared/theme.ts";

const container = document.getElementById("root");
if (!container) throw new Error("找不到 #root 挂载点");

// 未捕获的页面错误交给应用壳写进应用日志（技术方案 §25.1）：崩溃之后至少留下一条记录。
// 只传错误文本，不传任何用户内容；界面零网络不变，这只是一次 IPC。调用失败时静默，
// 并且一定接住 rejection——否则「上报失败」本身又会触发 unhandledrejection，无限循环。
function reportClientError(message: string): void {
  if (!message.trim()) return;
  void ipc.clientLog("error", message.slice(0, 2000)).catch(() => {});
}
window.addEventListener("error", (event) => {
  reportClientError(`${event.message}（${event.filename}:${event.lineno}）`);
});
window.addEventListener("unhandledrejection", (event) => {
  const reason: unknown = event.reason;
  const text =
    reason instanceof Error
      ? `${reason.name}: ${reason.message}`
      : typeof reason === "string"
        ? reason
        : "未处理的 Promise 拒绝";
  reportClientError(text);
});

function cachedTheme(): ThemePref {
  try {
    const raw = localStorage.getItem("chronote-theme-pref");
    if (raw === "system" || raw === "light" || raw === "dark") return raw;
  } catch {
    // 无缓存：按跟随系统
  }
  return "system";
}

function cacheTheme(pref: ThemePref): void {
  try {
    localStorage.setItem("chronote-theme-pref", pref);
  } catch {
    // 缓存失败不影响主题生效
  }
}

async function boot(): Promise<void> {
  const win = getCurrentWindow();
  const controller = createThemeController(cachedTheme());
  let info: SettingsInfo | null = null;
  try {
    info = await ipc.settingsGet();
    controller.setPref(info.theme);
    cacheTheme(info.theme);
  } catch {
    // 读设置失败仍按首帧缓存 / 跟随系统
  }
  void listen<string>("theme-changed", (event) => {
    const next = event.payload;
    if (next === "system" || next === "light" || next === "dark") {
      controller.setPref(next);
      cacheTheme(next);
    }
  }).catch((e: unknown) => {
    console.warn("注册主题同步监听失败", e);
  });
  const isSettings = win.label === "settings";
  const isTrayMenu = win.label === "tray-menu";
  const isCapture = win.label === "capture";
  // 托盘菜单窗口与快速捕获窗口不透明、没有应用底色：窗口背景取浮层色，面板叠在上面。
  if (isTrayMenu) document.body.classList.add("tray-menu-body");
  if (isCapture) document.body.classList.add("capture-body");
  createRoot(container as HTMLElement).render(
    <StrictMode>
      {isTrayMenu ? (
        <TrayMenuApp />
      ) : isCapture ? (
        <CaptureApp />
      ) : isSettings ? (
        <SettingsApp initialInfo={info} />
      ) : (
        <App />
      )}
    </StrictMode>,
  );
}

void boot();
