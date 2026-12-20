// 入口：挂载字体与样式；按窗口标签渲染主应用或设置窗口。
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
import { App } from "./app/App.tsx";
import { SettingsApp } from "./settings/SettingsApp.tsx";
import type { SettingsInfo } from "./shared/contract.ts";
import * as ipc from "./shared/ipc.ts";
import { createThemeController, type ThemePref } from "./shared/theme.ts";

const container = document.getElementById("root");
if (!container) throw new Error("找不到 #root 挂载点");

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
  createRoot(container as HTMLElement).render(
    <StrictMode>{isSettings ? <SettingsApp initialInfo={info} /> : <App />}</StrictMode>,
  );
}

void boot();
