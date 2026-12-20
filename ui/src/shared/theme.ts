// 主题接线（ui-design v0.3 §8）：theme 三选（system 默认 / light / dark），
// 生效主题写到 <html data-theme>；深色是 tokens.css 的默认值，浅色由 [data-theme="light"] 覆盖。
// 切换不重启、全部界面一起换。预设置（theme）的读取与持久化随设置窗口切片接入，当前按 system 生效。

export type ThemePref = "system" | "light" | "dark";
export type ThemeMode = "light" | "dark";

const LIGHT_QUERY = "(prefers-color-scheme: light)";

/** 生效主题：system 时取系统应用模式，否则取设置值。 */
export function resolveTheme(pref: ThemePref, systemLight: boolean): ThemeMode {
  if (pref === "light" || pref === "dark") return pref;
  return systemLight ? "light" : "dark";
}

export function systemPrefersLight(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(LIGHT_QUERY).matches
  );
}

/** 把生效主题写到 <html data-theme>，返回生效主题。 */
export function applyTheme(pref: ThemePref): ThemeMode {
  const mode = resolveTheme(pref, systemPrefersLight());
  document.documentElement.dataset.theme = mode;
  return mode;
}

/** 可切换偏好的主题控制器：启动时按设置（或首帧缓存）写 data-theme，之后随设置 / 系统模式即时切换。 */
export interface ThemeController {
  setPref(pref: ThemePref): void;
  dispose(): void;
}

export function createThemeController(initial: ThemePref = "system"): ThemeController {
  let pref: ThemePref = initial;
  applyTheme(pref);
  const media = typeof window.matchMedia === "function" ? window.matchMedia(LIGHT_QUERY) : null;
  const onChange = (): void => {
    if (pref === "system") applyTheme(pref);
  };
  media?.addEventListener("change", onChange);
  return {
    setPref(next: ThemePref): void {
      pref = next;
      applyTheme(pref);
    },
    dispose(): void {
      media?.removeEventListener("change", onChange);
    },
  };
}

/** 首帧按设置写 data-theme，并在跟随系统时监听系统模式变化。返回清理函数。 */
export function initTheme(pref: ThemePref = "system"): () => void {
  const controller = createThemeController(pref);
  return () => controller.dispose();
}
