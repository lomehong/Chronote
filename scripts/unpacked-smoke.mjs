// 解包版冒烟（技术方案 §25.6）：把 NSIS 安装包解开（或直接给一个含两个 exe 的目录），
// 用临时数据目录与回环调试端口启动，经 WebView2 CDP 确认：主窗口就绪、数据能打开且可写、
// 助手进程能拉起、版本号正确，最后经托盘「退出」正常结束。只证明「装得上、起得来、能干活」，
// 不替代发布检查单里的真人确认项。
//
// 用法：
//   node scripts/unpacked-smoke.mjs --installer <Chronote_X.Y.Z_x64-setup.exe> [--version X.Y.Z]
//   node scripts/unpacked-smoke.mjs --dir <含 chronote.exe 与 chronote-agent.exe 的目录> [--version X.Y.Z]
// 退出码：全部通过 0；有任何失败 1。
//
// 注意：应用是单实例。同一标识符的实例已经在运行时（例如所有者日常开着的 Chronote），
// 被测的 exe 一启动就会把已有窗口叫到前台然后自己退出——这种情况会如实报成 FAIL/SKIP，所以
// 本机上的解包冒烟要先退出已安装的 Chronote；在 CI 机器上没有这个问题。
import { spawn, execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";

const NL = String.fromCharCode(10);
const args = process.argv.slice(2);
const opt = (name) => {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : null;
};
const installer = opt("--installer");
const dirArg = opt("--dir");
const expectedVersion = opt("--version");
const timeoutMs = Number(opt("--timeout") ?? 90000);
if (!installer && !dirArg) {
  console.error("用法：unpacked-smoke.mjs --installer <setup.exe> | --dir <目录> [--version X.Y.Z]");
  process.exit(2);
}

const results = [];
const check = (name, ok, detail = "") => {
  results.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"} ${name} ${detail}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitFor(desc, fn, timeout = timeoutMs, interval = 150) {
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
  throw new Error(`等待「${desc}」超时：${String(last).slice(0, 200)}`);
}
const alive = (pid) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
const freePort = () =>
  new Promise((res, rej) => {
    const srv = net.createServer();
    srv.listen(0, "127.0.0.1", () => {
      const { port } = srv.address();
      srv.close(() => res(port));
    });
    srv.on("error", rej);
  });
const findFiles = (root, name) => {
  const found = [];
  const walk = (dir, depth) => {
    if (depth > 4) return;
    let entries = [];
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full, depth + 1);
      else if (entry.name.toLowerCase() === name) found.push(full);
    }
  };
  walk(root, 0);
  return found;
};
const sevenZip = () => {
  for (const candidate of [
    "C:/Program Files/7-Zip/7z.exe",
    "C:/Program Files (x86)/7-Zip/7z.exe",
  ]) {
    if (fs.existsSync(candidate)) return candidate;
  }
  const onPath = spawnSync("7z", ["i"], { stdio: "ignore" });
  return onPath.status === 0 || onPath.status === null ? "7z" : null;
};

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
      try {
        this.ws.send(JSON.stringify({ id, method, params }));
      } catch (e) {
        this.pending.delete(id);
        reject(e);
      }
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
  async call(cmd, cmdArgs = {}) {
    return this.eval(
      `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(cmdArgs)}).then((v) => ({ ok: true, value: v, error: null }), (e) => ({ ok: false, value: null, error: e && typeof e === "object" ? e : { message: String(e) } }))`,
    );
  }
  async invoke(cmd, cmdArgs = {}) {
    const r = await this.call(cmd, cmdArgs);
    if (!r || !r.ok) throw new Error(`invoke ${cmd}: ${r?.error?.message ?? "error"}`);
    return r.value;
  }
  close() {
    try {
      this.ws?.close();
    } catch {
      /* ignore */
    }
  }
}

const work = fs.mkdtempSync(path.join(os.tmpdir(), "chronote-unpacked-smoke-"));
const dataDir = path.join(work, "data");
fs.mkdirSync(dataDir);
const stderrPath = path.join(work, "app.stderr.log");
let proc = null;
let cdp = null;

async function run() {
  // ---------- 定位两个 exe ----------
  let appExe = null;
  let agentExe = null;
  if (installer) {
    const exe7z = sevenZip();
    if (!exe7z) throw new Error("找不到 7z，无法解开安装包（安装 7-Zip 或放到 PATH）");
    const outDir = path.join(work, "unpacked");
    fs.mkdirSync(outDir);
    execFileSync(exe7z, ["x", "-y", `-o${outDir}`, path.resolve(installer)], { stdio: "ignore" });
    const apps = findFiles(outDir, "chronote.exe");
    const agents = findFiles(outDir, "chronote-agent.exe");
    check("安装包解开后能找到 chronote.exe 与 chronote-agent.exe", apps.length > 0 && agents.length > 0, `${apps.length} / ${agents.length} 个`);
    // 两者必须在同一目录（应用按「自己所在目录」找助手进程）。
    appExe = apps.find((app) => agents.some((agent) => path.dirname(agent) === path.dirname(app))) ?? apps[0];
    agentExe = agents.find((agent) => appExe && path.dirname(agent) === path.dirname(appExe)) ?? null;
    if (appExe && agentExe) {
      const bytes = fs.statSync(appExe).size;
      check("两个 exe 同目录", true, path.dirname(appExe));
      check("chronote.exe 不是零字节", bytes > 1_000_000, `${bytes} 字节`);
    }
  } else {
    appExe = findFiles(path.resolve(dirArg), "chronote.exe")[0] ?? null;
    agentExe = findFiles(path.resolve(dirArg), "chronote-agent.exe")[0] ?? null;
    check("目录里有 chronote.exe 与 chronote-agent.exe", !!appExe && !!agentExe);
  }
  if (!appExe) throw new Error("没有可启动的 chronote.exe");

  // ---------- 启动（不设 CHRONOTE_AGENT_EXE：验证应用能在自己旁边找到助手进程）----------
  const cdpPort = await freePort();
  proc = spawn(appExe, [], {
    env: {
      ...process.env,
      CHRONOTE_DATA_DIR: dataDir,
      CHRONOTE_UPDATE_ENDPOINT: "http://127.0.0.1:9/latest.json",
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${cdpPort} --remote-allow-origins=*`,
    },
    stdio: ["ignore", "ignore", "pipe"],
  });
  proc.on("error", () => {});
  const errLog = fs.createWriteStream(stderrPath, { flags: "a" });
  proc.stderr.pipe(errLog);
  const pid = proc.pid;
  const targets = async () => (await fetch(`http://127.0.0.1:${cdpPort}/json/list`)).json();

  let target = null;
  try {
    target = await waitFor(
      "WebView2 调试端口与页面目标",
      async () => (await targets().catch(() => [])).find((x) => x.type === "page" && x.webSocketDebuggerUrl) ?? null,
      Math.min(timeoutMs, 45000),
    );
  } catch (e) {
    const exited = !alive(pid);
    throw new Error(
      `${e.message}${NL}${exited ? "应用已经退出：通常是同标识符的另一个实例正在运行（单实例），或安装包缺文件 / 启动即崩。" : "应用还在运行但调试端口没出现：这台机器可能没有 WebView2 运行时。"}`,
    );
  }
  if (!alive(pid)) throw new Error("应用启动后立刻退出：通常是同标识符的另一个实例正在运行（单实例）");
  cdp = await new Cdp(target.webSocketDebuggerUrl).open();
  await waitFor("主窗口就绪", () => cdp.eval(`!!document.querySelector(".app") && !!window.__TAURI_INTERNALS__`).catch(() => false));
  check("主窗口加载完成", true);

  // ---------- 数据能打开且可写 ----------
  const startup = await cdp.invoke("startup_status");
  check("数据能打开（没有进入恢复向导）", startup.recovery_required === false);
  const settings = await cdp.invoke("settings_get");
  const versionFromName = (installer ? path.basename(installer) : "").match(/_(\d+\.\d+\.\d+)_x64-setup\.exe$/);
  const expected = expectedVersion ?? (versionFromName ? versionFromName[1] : null);
  check(
    "应用版本与安装包一致",
    !expected || settings.app_version === expected,
    `应用 ${settings.app_version}${expected ? ` / 期望 ${expected}` : ""}`,
  );
  // 自动检查固定开启（v0.2.8 起没有开关，`updates_set_auto` 命令已删除）；更新端点在启动时就指向了不可达的本机地址，不会真的联网。
  const today = new Date();
  const iso = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
  const task = await cdp.invoke("task_create", {
    input: { title: "解包冒烟：临时任务", description: "", planned_date: iso },
  });
  const view = await cdp.invoke("view_today");
  check("能建任务并在今日视图里读到（数据库可写）", view.due.some((row) => row.id === task.id));

  // ---------- 助手进程能拉起（模型地址不可达，但进程应当启动并返回错误）----------
  await cdp.invoke("agent_settings_set", {
    provider: "openai",
    baseUrl: "http://127.0.0.1:9/v1",
    model: "smoke-unreachable-model",
    apiKey: "sk-smoke-0000000000000000",
    clearApiKey: false,
  });
  const sent = await cdp.call("agent_send_message", { text: "冒烟：拉起助手进程" });
  const agentError = sent?.error?.message ?? "";
  check(
    "助手进程能拉起（找不到 chronote-agent.exe 才算失败）",
    !/找不到助手进程/.test(agentError),
    sent.ok ? "模型竟返回了" : agentError.slice(0, 70),
  );

  // ---------- 正常退出 ----------
  await cdp.invoke("debug_tray_menu_action", { id: "quit" }).catch(() => cdp.invoke("tray_menu_select", { id: "quit" }));
  await waitFor("应用退出", () => !alive(pid), 20000, 200);
  cdp.close();
  cdp = null;
  check("经托盘「退出」正常结束", !alive(pid), `退出码 ${proc.exitCode}`);
}

let failed = false;
try {
  await run();
} catch (e) {
  failed = true;
  console.error("SMOKE ERROR:", e.stack || e.message || e);
  results.push(false);
} finally {
  await sleep(500);
  cdp?.close();
  if (proc && alive(proc.pid)) {
    try {
      execFileSync("taskkill", ["/PID", String(proc.pid), "/T", "/F"], { stdio: "ignore" });
    } catch {
      /* ignore */
    }
  }
  try {
    console.log(`应用日志：${path.join(dataDir, "logs", "app.log")}`);
    const log = fs.readFileSync(path.join(dataDir, "logs", "app.log"), "utf8");
    console.log(log.split(/\r?\n/).slice(-12).join(NL));
  } catch {
    /* 没有日志就什么都不打印 */
  }
  try {
    fs.rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  } catch {
    /* ignore */
  }
}
console.log(`SUMMARY ${results.filter(Boolean).length}/${results.length}`);
process.exit(results.every(Boolean) && !failed ? 0 : 1);
