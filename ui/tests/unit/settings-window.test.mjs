import test from "node:test";
import assert from "node:assert/strict";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { createServer } from "vite";

const UI = join(import.meta.dirname, "..", "..");
// Windows 的 ESM 缓存区分盘符大小写：统一成实际大写盘符，避免 Vite SSR 与测试各加载一份 React。
const RUNTIME_UI = UI.replace(/^([a-z]):/, (_, drive) => `${drive.toUpperCase()}:`);
const runtimeModule = (...segments) => pathToFileURL(join(RUNTIME_UI, ...segments)).href;

test("设置窗口为分区标题提供独立拖动栏，正文与按钮不进入拖动区域", async () => {
  const { createElement } = await import(runtimeModule("node_modules", "react", "index.js"));
  const { renderToStaticMarkup } = await import(runtimeModule("node_modules", "react-dom", "server.js"));
  const server = await createServer({
    root: RUNTIME_UI,
    configFile: join(RUNTIME_UI, "vite.config.ts"),
    cacheDir: join(RUNTIME_UI, "node_modules", ".vite-test-settings"),
    server: { middlewareMode: true, watch: null, hmr: false },
    optimizeDeps: { noDiscovery: true, include: [] },
    appType: "custom",
  });
  try {
    const { SettingsApp } = await server.ssrLoadModule("/src/settings/SettingsApp.tsx");
    const html = renderToStaticMarkup(createElement(SettingsApp, { initialInfo: null }));
    const header = html.match(/<header\b([^>]*)>([\s\S]*?)<\/header>/);
    assert.ok(header, "设置窗口缺少独立标题拖动栏");
    assert.match(header[1], /data-tauri-drag-region="deep"/, "标题子元素应使用 Tauri 子树拖动契约");
    assert.match(header[2], /<h2\b[^>]*id="settings-title"[^>]*>数据管理<\/h2>/);
    assert.equal((html.match(/id="settings-title"/g) ?? []).length, 1);
    const titlebar = html.match(/<div\b([^>]*class="titlebar"[^>]*)>/);
    assert.ok(titlebar);
    assert.match(titlebar[1], /data-tauri-drag-region="deep"/, "左侧设置文字也应可拖动");
    const shell = html.match(/<div\b([^>]*class="settings-shell"[^>]*)>/);
    assert.ok(shell);
    assert.doesNotMatch(shell[1], /data-tauri-drag-region/, "整个设置窗口不能成为拖动区域");
    assert.doesNotMatch(header[2], /<(?:button|input|select|textarea)\b/);
    assert.match(html, /<main\b[^>]*aria-labelledby="settings-title"/);
    assert.match(html, /<button[^>]*data-value="general"[^>]*aria-label="常规"/);
    assert.match(html, /<button\b[^>]*aria-label="关闭窗口"/);
    // 数据管理页有「从印象笔记导入」卡片与两个入口按钮：选文件、用开发者 Token 从账号导入（技术方案 §29 / §30）
    assert.match(html, /<h3>从印象笔记导入<\/h3>/);
    assert.match(html, /<button\b[^>]*data-action="import-enex"/);
    assert.match(html, /<button\b[^>]*data-action="import-evernote"/);
    // 界面里不出现带协议头的地址（技术方案 §30：Token 页面的地址只写主机与路径）
    assert.doesNotMatch(html, /https?:\/\//);
  } finally {
    await server.close();
  }
});
