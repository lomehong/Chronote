import test from "node:test";
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

const UI = join(import.meta.dirname, "..", "..");
const ROOT = join(UI, "..");

test("侧栏实际渲染选中的品牌图标，资源与母版一致", async () => {
  const server = await createServer({
    root: UI,
    configFile: join(UI, "vite.config.ts"),
    cacheDir: join(UI, "node_modules", ".vite-test-brand"),
    server: { middlewareMode: true, watch: null, hmr: false },
    optimizeDeps: { noDiscovery: true, include: [] },
    appType: "custom",
  });
  try {
    const { Sidebar } = await server.ssrLoadModule("/src/app/Sidebar.tsx");
    const html = renderToStaticMarkup(createElement(Sidebar, {
      page: "today",
      onNavigate() {},
      onOpenSettings() {},
      onOpenShortcuts() {},
    }));
    assert.ok(/<img\b[^>]*src="\/brand\/app-icon\.svg"/.test(html), "侧栏缺少选中的品牌图标");
    assert.ok(/<img\b[^>]*alt=""/.test(html), "品牌图标应避免重复朗读名称");
    assert.match(html, /<button[^>]*aria-label="今日"[^>]*data-tip="今日"/, "折叠导航需要独立名称与提示");
    assert.match(html, /<button[^>]*aria-label="设置"[^>]*data-tip="设置"/, "折叠后的设置入口同样需要名称");
    assert.deepEqual(
      readFileSync(join(UI, "public", "brand", "app-icon.svg")),
      readFileSync(join(ROOT, "assets", "brand", "app-icon.svg")),
    );
  } finally {
    await server.close();
  }
});

test("图标生成命令复制选中资源且不清除无关文件", () => {
  const dir = mkdtempSync(join(tmpdir(), "chronote-brand-test-"));
  const expected = [
    ["app-icon.png", "app-icon.png", "selected-master"],
    ["sizes/32x32.png", "32x32.png", "selected-32"],
    ["sizes/128x128.png", "128x128.png", "selected-128"],
    ["sizes/256x256.png", "128x128@2x.png", "selected-256"],
    ["icon.ico", "icon.ico", "selected-windows"],
  ];
  const frontend = [
    ["app-icon.svg", "brand/app-icon.svg", "selected-vector"],
    ["logo-light.png", "brand/logo-light.png", "selected-light-logo"],
    ["logo-dark.png", "brand/logo-dark.png", "selected-dark-logo"],
    ["favicon.svg", "favicon.svg", "selected-favicon-vector"],
    ["favicon.ico", "favicon.ico", "selected-favicon-windows"],
  ];
  try {
    mkdirSync(join(dir, "scripts"), { recursive: true });
    mkdirSync(join(dir, "assets", "brand", "sizes"), { recursive: true });
    mkdirSync(join(dir, "src-tauri", "icons"), { recursive: true });
    copyFileSync(join(ROOT, "scripts", "gen-app-icon.mjs"), join(dir, "scripts", "gen-app-icon.mjs"));
    for (const [source, target, value] of expected) {
      writeFileSync(join(dir, "assets", "brand", source), value);
      writeFileSync(join(dir, "src-tauri", "icons", target), "previous-placeholder");
    }
    for (const [source, , value] of frontend) {
      writeFileSync(join(dir, "assets", "brand", source), value);
    }
    writeFileSync(join(dir, "src-tauri", "icons", "keep.txt"), "unrelated");
    const result = spawnSync(process.execPath, [join(dir, "scripts", "gen-app-icon.mjs")], { encoding: "utf8" });
    assert.equal(result.status, 0, result.stderr);
    for (const [, target, value] of expected) {
      assert.ok(readFileSync(join(dir, "src-tauri", "icons", target)).equals(Buffer.from(value)), `${target} 未使用选中资源`);
    }
    for (const [, target, value] of frontend) {
      assert.equal(readFileSync(join(dir, "ui", "public", target), "utf8"), value);
    }
    assert.equal(readFileSync(join(dir, "src-tauri", "icons", "keep.txt"), "utf8"), "unrelated");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
