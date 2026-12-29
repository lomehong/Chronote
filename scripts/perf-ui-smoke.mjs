// UI 性能冒烟（P0 可重复验收，docs/reports/perf-optimization-2026-12-21.md §2）：
// 用 debug 构建写 10,000 任务 / 1,000 笔记的种子到临时数据目录，再用 release 构建通过 WebView2 CDP
// 测冷启动、页面切换、打开长笔记、输入到绘制、搜索、历史版本与备份创建的 p95，并对照性能预算给出 PASS / FAIL。
//
// 用法（先按 AGENTS.md 构建好 debug 与 release 两套双 exe；不要和其它 cargo 命令并行）：
//   node scripts/perf-ui-smoke.mjs
// 环境变量：CHRONOTE_DEBUG_EXE / CHRONOTE_RELEASE_EXE / CHRONOTE_RELEASE_AGENT 覆盖可执行文件路径，
//           CHRONOTE_PERF_CDP_PORT 覆盖 CDP 端口（默认 9336）。
// 只用临时数据目录（结束后删除），不触碰真实用户数据；不修改任何构建产物。
//
// 口径说明（2026-12-25）：v0.2.4 起打开已有笔记默认停在预览（编辑框不挂载），所以
//   - 「打开长笔记」量到正文呈现为止（默认流程下就是预览渲染完成）；输入类指标量之前先切到编辑模式；
//   - 「切到编辑模式」单独记一项（不设预算，只用于发现回退）；
//   - 写完种子后把临时库里的快速捕获关掉：否则测量的这几分钟里应用会真的占着全局热键 Ctrl+Shift+Space。

import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const targetDir = (() => {
  try {
    return JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], { cwd: ROOT, stdio: ["ignore", "pipe", "ignore"] })).target_directory;
  } catch {
    return null;
  }
})();
if (!targetDir) {
  console.error("找不到 cargo target 目录（cargo metadata 失败）——可用 CHRONOTE_DEBUG_EXE / CHRONOTE_RELEASE_EXE 显式指定");
  process.exit(2);
}
const DEBUG_EXE = process.env.CHRONOTE_DEBUG_EXE ?? path.join(targetDir, "debug", "chronote.exe");
const RELEASE_EXE = process.env.CHRONOTE_RELEASE_EXE ?? path.join(targetDir, "release", "chronote.exe");
const RELEASE_AGENT = process.env.CHRONOTE_RELEASE_AGENT ?? path.join(targetDir, "release", "chronote-agent.exe");
const CDP_PORT = Number(process.env.CHRONOTE_PERF_CDP_PORT ?? 9336);
for (const exe of [DEBUG_EXE, RELEASE_EXE, RELEASE_AGENT]) {
  if (!fs.existsSync(exe)) {
    console.error(`找不到 ${exe}——先构建 debug 与 release 两套双 exe`);
    process.exit(2);
  }
}
const DATA_DIR = fs.mkdtempSync(path.join(os.tmpdir(), "chronote-perf-ui-"));
const BACKUP = path.join(DATA_DIR, "perf-backup.json");

/** 性能预算（ms，p95；来源见 docs/performance-optimization-plan.md 与实施报告）。键与 record() 的名字一致。 */
const BUDGET = {
  notes_page_switch: 300,
  open_100k_note: 200,
  input_to_paint_100k: 50,
  input_to_paint_5k: 50,
  notes_search_including_debounce: 300,
  // 计划 P6 的预算是「暖打开历史列表 ≤100 ms」；9 万字完整预览不是计划预算，这里只设宽上限用于发现回退（实测 85–125 ms）。
  history_open_10_revisions: 100,
  history_full_preview_10_revisions: 200,
};

const samples = {};
let app = null;
let cdp = null;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitFor(desc, fn, timeout = 30000, interval = 16) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try {
      const v = await fn();
      if (v) return v;
      last = v;
    } catch (e) {
      last = e.message;
    }
    await sleep(interval);
  }
  throw new Error(`waitFor ${desc}: ${String(last).slice(0, 160)}`);
}
function p95(values) {
  const s = [...values].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.ceil(s.length * 0.95) - 1)];
}
function stats(values) {
  const s = [...values].sort((a, b) => a - b);
  return `n=${s.length} min=${s[0].toFixed(1)} median=${s[Math.floor(s.length / 2)].toFixed(1)} p95=${p95(values).toFixed(1)} max=${s[s.length - 1].toFixed(1)} ms`;
}
function record(name, values) {
  samples[name] = values;
  const budget = BUDGET[name];
  const verdict = budget === undefined ? "" : p95(values) <= budget ? ` PASS(≤${budget})` : ` FAIL(>${budget})`;
  console.log(`PERF ${name}: ${stats(values)}${verdict}`);
}

class Cdp {
  constructor(url) {
    this.url = url;
    this.id = 1;
    this.pending = new Map();
  }
  async open() {
    this.ws = new WebSocket(this.url);
    await new Promise((res, rej) => {
      this.ws.addEventListener("open", res, { once: true });
      this.ws.addEventListener("error", rej, { once: true });
    });
    this.ws.addEventListener("message", (ev) => {
      let m;
      try {
        m = JSON.parse(ev.data);
      } catch {
        return;
      }
      if (m.id && this.pending.has(m.id)) {
        const p = this.pending.get(m.id);
        this.pending.delete(m.id);
        if (m.error) p.reject(new Error(m.error.message));
        else p.resolve(m.result);
      }
    });
    await this.send("Runtime.enable");
    return this;
  }
  send(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = this.id++;
      this.pending.set(id, { resolve, reject });
      this.ws.send(JSON.stringify({ id, method, params }));
      setTimeout(() => {
        if (this.pending.has(id)) {
          this.pending.delete(id);
          reject(new Error("cdp timeout " + method));
        }
      }, 60000);
    });
  }
  async eval(expression) {
    const r = await this.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true, userGesture: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result?.value;
  }
  async invoke(cmd, args = {}) {
    const r = await this.eval(
      `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then((v) => ({ ok: true, v }), (e) => ({ ok: false, e: (e && (e.message || String(e))) || "error" }))`,
    );
    if (!r || !r.ok) throw new Error(`invoke ${cmd}: ${r?.e}`);
    return r.v;
  }
  async click(sel) {
    return this.eval(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false; el.click(); return true; })()`);
  }
}

async function targets() {
  return (await fetch(`http://127.0.0.1:${CDP_PORT}/json/list`)).json();
}
async function connectApp() {
  const t = await waitFor("page target", async () => (await targets().catch(() => [])).find((x) => x.type === "page" && x.webSocketDebuggerUrl));
  const c = await new Cdp(t.webSocketDebuggerUrl).open();
  await waitFor("app ready", async () => {
    try {
      return await c.eval(`!!document.querySelector('.app') && !!window.__TAURI_INTERNALS__`);
    } catch {
      return false;
    }
  });
  return c;
}
async function launch(exe) {
  return spawn(exe, [], {
    env: {
      ...process.env,
      CHRONOTE_DATA_DIR: DATA_DIR,
      CHRONOTE_AGENT_EXE: RELEASE_AGENT,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${CDP_PORT} --remote-allow-origins=*`,
    },
    stdio: ["ignore", "ignore", "ignore"],
  });
}
function kill(pid) {
  if (pid) {
    try {
      execFileSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
    } catch {
      /* 已退出 */
    }
  }
}
/** 取原生 value setter 的语句（绕开 React 受控输入的值跟踪，再派发 input 事件）。 */
const setter = (proto) => `const set = Object.getOwnPropertyDescriptor(${proto}.prototype, 'value').set;`;
const longNoteRows = `[...document.querySelectorAll('.note-item')]`;
const openNote = async (match) => {
  await cdp.eval(`(() => { const el = ${longNoteRows}.find((n) => { const t = n.innerText; return ${match}; }); if (el) el.click(); return !!el; })()`);
};
const editorLength = () => cdp.eval(`document.querySelector('textarea[aria-label="笔记正文"]')?.value.length ?? 0`);
/** 正文已经呈现在页面上的字数：编辑框里的，或者预览里的（打开笔记默认停在预览）。 */
const shownLength = () =>
  cdp.eval(`(document.querySelector('textarea[aria-label="笔记正文"]')?.value ?? document.querySelector('#note-preview')?.textContent ?? '').length`);
const MODE_RADIOS = `[...document.querySelectorAll('[role="radiogroup"][aria-label="编辑或预览"] [role="radio"]')]`;
/** 点分段控件里的「编辑」或「预览」；已经是这个模式时不做任何事。 */
const setNoteMode = (label) =>
  cdp.eval(`(() => { const b = ${MODE_RADIOS}.find((x) => x.textContent.trim() === ${JSON.stringify(label)}); if (b && b.getAttribute('aria-checked') !== 'true') b.click(); return !!b; })()`);
const inputOnce = async (suffixExpr) => {
  const t = Date.now();
  await cdp.eval(
    `(async () => { const el = document.querySelector('textarea[aria-label="笔记正文"]'); ${setter("HTMLTextAreaElement")}set.call(el, el.value.slice(0, -7) + (${suffixExpr})); el.dispatchEvent(new Event('input', { bubbles: true })); await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); return true; })()`,
  );
  return Date.now() - t;
};

async function main() {
  // 1) debug 构建写种子（release 构建没有 debug_seed_perf_data）
  app = await launch(DEBUG_EXE);
  cdp = await connectApp();
  console.log("seeded", JSON.stringify(await cdp.invoke("debug_seed_perf_data", { tasks: 10000, notes: 1000 })));
  // 该命令已于 v0.2.8 删除（自动检查固定开启）；调用仅为兼容更旧的调试构建，失败无所谓。
  await cdp.invoke("updates_set_auto", { autoUpdate: false }).catch(() => {});
  // 临时库里没有这条 meta 时快速捕获默认开，应用会真的注册全局热键；测量期间不需要它。
  await cdp.invoke("capture_settings_set", { enabled: false, hotkey: "Ctrl+Shift+Space" }).catch(() => {});
  kill(app.pid);
  app = null;
  cdp.ws.close();
  cdp = null;
  await sleep(800);

  // 2) release 应用冷启动
  const started = Date.now();
  app = await launch(RELEASE_EXE);
  cdp = await connectApp();
  record("cold_process_to_app_ready", [Date.now() - started]);
  const info = await cdp.invoke("settings_get");
  console.log("release version", info.app_version, "schema", info.schema_version);

  // 3) 笔记页切换与列表挂载
  const noteSwitch = [];
  for (let i = 0; i < 10; i++) {
    await cdp.click('button[data-page="today"]');
    await sleep(120);
    const t = Date.now();
    await cdp.click('button[data-page="notes"]');
    await waitFor("notes list", () => cdp.eval(`document.querySelectorAll('.note-item').length > 0`));
    noteSwitch.push(Date.now() - t);
  }
  record("notes_page_switch", noteSwitch);
  console.log("PERF notes_dom_rows:", await cdp.eval(`document.querySelectorAll('.note-item').length`));

  // 4) 打开长笔记（首次之后同一篇再点不重新加载）：量到正文呈现为止——默认停在预览，也就是预览渲染完成。
  const openLong = [];
  for (let i = 0; i < 10; i++) {
    await cdp.click('button[data-page="notes"]');
    await waitFor("notes list", () => cdp.eval(`document.querySelectorAll('.note-item').length > 0`));
    const t = Date.now();
    await openNote("t.includes('长笔记 100k')");
    await waitFor("long note loaded", async () => (await shownLength()) > 90000);
    openLong.push(Date.now() - t);
  }
  record("open_100k_note", openLong);

  // 4b) 预览 → 编辑：编辑框挂载并拿到 10 万字（不设预算，只用于发现回退）
  const editSwitch = [];
  for (let i = 0; i < 10; i++) {
    await setNoteMode("预览");
    await waitFor("preview mode", () => cdp.eval(`document.querySelector('#note-preview') !== null`));
    await waitFor("preview rendered", async () => (await shownLength()) > 90000);
    const t = Date.now();
    await setNoteMode("编辑");
    await waitFor("editor has long note", async () => (await editorLength()) > 90000);
    editSwitch.push(Date.now() - t);
  }
  record("edit_mode_100k_note", editSwitch);

  // 5) 输入到绘制（双 rAF）。长笔记已在 10 万字上限：定长编辑（替换末尾 7 字），追加会超限而无法保存
  const inputLong = [];
  for (let i = 0; i < 20; i++) inputLong.push(await inputOnce(`${i} % 2 ? '性能输入测试甲' : '性能输入测试乙'`));
  record("input_to_paint_100k", inputLong);
  await sleep(1700); // 等自动保存（1000 ms 防抖）落盘，避免离开保护

  // 5b) 普通笔记（约 5k 字）
  await openNote("!t.includes('长笔记 100k')");
  await waitFor("normal note", async () => {
    const n = await shownLength();
    return n > 1000 && n < 20000;
  });
  await setNoteMode("编辑");
  await waitFor("normal note in editor", async () => {
    const n = await editorLength();
    return n > 1000 && n < 20000;
  });
  const inputNormal = [];
  for (let i = 0; i < 20; i++) inputNormal.push(await inputOnce(`${i} % 2 ? '性能输入测试甲' : '性能输入测试乙'`));
  record("input_to_paint_5k", inputNormal);
  await sleep(1700);
  await openNote("t.includes('长笔记 100k')");
  await waitFor("long note again", async () => (await shownLength()) > 90000);
  await setNoteMode("编辑");
  await waitFor("long note in editor again", async () => (await editorLength()) > 90000);
  await sleep(300);

  // 6) 搜索（含 150ms 防抖）
  const searchLatency = [];
  for (let i = 0; i < 10; i++) {
    await cdp.eval(`(() => { const el = document.querySelector('#notes-q'); ${setter("HTMLInputElement")}set.call(el, ''); el.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await waitFor("default list", () => cdp.eval(`document.querySelectorAll('.note-item').length > 0`));
    const t = Date.now();
    await cdp.eval(`(() => { const el = document.querySelector('#notes-q'); ${setter("HTMLInputElement")}set.call(el, '性能'); el.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    await waitFor("search results", () => cdp.eval(`!document.querySelector('#notes-clear-q')?.hidden && document.querySelectorAll('.note-item').length > 0`));
    searchLatency.push(Date.now() - t);
  }
  record("notes_search_including_debounce", searchLatency);

  // 7) 历史版本（先造 10 个版本），量「列表出现」与「完整预览绘制」
  const noteId = await cdp.eval(`document.querySelector('.note-item[aria-current="true"]')?.dataset.noteId || null`);
  if (noteId) {
    for (let i = 0; i < 10; i++) {
      const body = await cdp.eval(`(document.querySelector('textarea[aria-label="笔记正文"]')?.value || '').slice(0, 90000)`);
      await cdp.invoke("note_update", { id: noteId, title: "长笔记 100k 性能测试", body: `${body}\n\n版本 ${i}` });
    }
    const historyOpen = [];
    const historyFull = [];
    for (let i = 0; i < 10; i++) {
      const r = await cdp.eval(
        `(async () => { const t0 = performance.now(); document.querySelector('[data-action="note-history"]').click(); while (document.querySelectorAll('.note-history-item').length < 2) await new Promise((r) => setTimeout(r, 4)); const tItems = performance.now(); while (!document.querySelector('[data-role="note-history-preview"]')) await new Promise((r) => setTimeout(r, 4)); await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); return { items: tItems - t0, full: performance.now() - t0 }; })()`,
      );
      historyOpen.push(r.items);
      historyFull.push(r.full);
      await cdp.click('[data-sheet-action="close"]');
      await waitFor("sheet closed", () => cdp.eval(`!document.querySelector('.sheet')`));
    }
    record("history_open_10_revisions", historyOpen);
    record("history_full_preview_10_revisions", historyFull);
  } else {
    console.log("PERF history skipped: no selected note");
  }

  // 8) 备份创建
  const backupLatency = [];
  for (let i = 0; i < 5; i++) {
    const t = Date.now();
    await cdp.invoke("backup_create", { path: BACKUP });
    backupLatency.push(Date.now() - t);
  }
  record("backup_create_10_revisions", backupLatency);
  console.log("PERF_JSON " + JSON.stringify(samples));
}

let exitCode = 0;
try {
  await main();
} catch (e) {
  console.error("PERF ERROR:", e.stack || e.message || e);
  exitCode = 1;
} finally {
  try {
    cdp?.ws?.close();
  } catch {
    /* 已关闭 */
  }
  kill(app?.pid);
  await sleep(800);
  try {
    fs.rmSync(DATA_DIR, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  } catch {
    /* 临时目录删除失败不影响结果 */
  }
}
const failed = Object.entries(BUDGET).filter(([name, budget]) => Array.isArray(samples[name]) && p95(samples[name]) > budget);
if (failed.length > 0) {
  console.error("PERF 预算未达标: " + failed.map(([name]) => name).join(", "));
  exitCode = 1;
} else if (exitCode === 0) {
  console.log("PERF 全部预算达标");
}
process.exit(exitCode);
