import test from "node:test";
import assert from "node:assert/strict";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { createServer } from "vite";

const UI = join(import.meta.dirname, "..", "..");
const RUNTIME_UI = UI.replace(/^([a-z]):/, (_, drive) => `${drive.toUpperCase()}:`);
const runtimeModule = (...segments) => pathToFileURL(join(RUNTIME_UI, ...segments)).href;

test("共享组件：加载态、提示条与分段控件语义", async () => {
  const { createElement } = await import(runtimeModule("node_modules", "react", "index.js"));
  const { renderToStaticMarkup } = await import(runtimeModule("node_modules", "react-dom", "server.js"));
  const server = await createServer({
    root: RUNTIME_UI,
    configFile: join(RUNTIME_UI, "vite.config.ts"),
    cacheDir: join(RUNTIME_UI, "node_modules", ".vite-test-components"),
    server: { middlewareMode: true, watch: null, hmr: false },
    optimizeDeps: { noDiscovery: true, include: [] },
    appType: "custom",
  });
  try {
    const { LoadingState } = await server.ssrLoadModule("/src/shared/LoadingState.tsx");
    const loading = renderToStaticMarkup(createElement(LoadingState, { label: "正在读取任务…" }));
    assert.match(loading, /role="status"/);
    assert.match(loading, /aria-live="polite"/);
    assert.match(loading, /正在读取任务…/);

    const { NoticeBar } = await server.ssrLoadModule("/src/shared/NoticeBar.tsx");
    const notice = renderToStaticMarkup(createElement(NoticeBar, {
      notice: { kind: "error", title: "读取失败", body: "一段会随窄窗口换行的说明", actionLabel: "重试", onAction() {} },
      onClose() {},
    }));
    assert.match(notice, /role="alert"/);
    assert.match(notice, /class="notice-copy"/);
    assert.match(notice, />重试<\/button>/);

    const { Segmented } = await server.ssrLoadModule("/src/shared/Segmented.tsx");
    const segmented = renderToStaticMarkup(createElement(Segmented, {
      label: "测试分段",
      options: [{ value: "a", label: "甲" }, { value: "b", label: "乙" }, { value: "c", label: "丙" }],
      value: "b",
      onChange() {},
    }));
    assert.equal((segmented.match(/tabindex="0"/g) ?? []).length, 1, "仅当前项进入 Tab 序");
    assert.equal((segmented.match(/tabindex="-1"/g) ?? []).length, 2, "其余项由方向键到达");
    assert.match(segmented, /aria-checked="true" tabindex="0"[^>]*>乙<\/button>/);
  } finally {
    await server.close();
  }
});
