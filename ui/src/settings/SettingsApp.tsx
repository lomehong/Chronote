// 设置独立窗口（P-06，ui-design v0.3 §7.7）：侧栏四节（数据管理 / 回收站 / 外观 / 关于）+ 内容区。
// 与主窗口共用后端命令；主题经 theme-changed 广播即时同步，回收站恢复 / 永久删除经 workspace-changed 通知主窗口刷新。

import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  AgentProvider,
  AgentSettings,
  AutoBackupStatus,
  BackupCounts,
  CaptureSettings,
  EnexImportReport,
  EvernoteCatalog,
  SettingsInfo,
  SettingsOpenRequest,
  ThemePref,
  TrashNoteRow,
  UpdateStatus,
  TrashTaskRow,
  TrashView,
} from "../shared/contract.ts";
import {
  DEFAULT_CAPTURE_HOTKEY,
  hotkeyStatusText,
  hotkeyTextFromEvent,
  hotkeyTokens,
} from "../capture/hotkeyLabel.ts";
import { isShown } from "../shared/dom.ts";
import { fmtStamp, fmtStampFull } from "../shared/format.ts";
import { Icon, Glyph, Sprite } from "../shared/icons.tsx";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { Segmented } from "../shared/Segmented.tsx";
import { ShortcutsSheet } from "../shared/ShortcutsSheet.tsx";
import { isEditableTarget, isShortcutHelpKey } from "../shared/keymap.ts";
import { SheetView, type SheetModel } from "../shared/Sheet.tsx";
import { WindowControls } from "../app/WindowControls.tsx";
import { pickBackupOpenPath, pickBackupSavePath, pickDiagnosticsSavePath, pickEnexOpenPaths } from "./dialogs.ts";
import { pickDirectoryPath } from "../shared/fileDialogs.ts";
import { confirmActionLabel, confirmLines, doneLines, nothingToImportText } from "./enexImport.ts";
import { interruptedText, notebookSummary } from "./evernoteImport.ts";
import { EvernoteImportProgress } from "./EvernoteImportProgress.tsx";
import { fmtBytes, isUpdateBusy, updateStatusText } from "./updates.ts";

type SettingsView = "general" | "data" | "trash" | "appearance" | "agent" | "about";
type TrashKind = "task" | "note";

const NAV: { id: SettingsView; label: string; glyph: string }[] = [
  { id: "general", label: "常规", glyph: "settings" },
  { id: "data", label: "数据管理", glyph: "data" },
  { id: "trash", label: "回收站", glyph: "trash" },
  { id: "appearance", label: "外观", glyph: "palette" },
  { id: "agent", label: "助手", glyph: "agent" },
  { id: "about", label: "关于", glyph: "info" },
];

const THEMES: { value: ThemePref; label: string }[] = [
  { value: "system", label: "跟随系统" },
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
];

const TRASH_KINDS: { value: TrashKind; label: string }[] = [
  { value: "task", label: "任务" },
  { value: "note", label: "笔记" },
];

const PROVIDERS: { value: AgentProvider; label: string }[] = [
  { value: "openai", label: "OpenAI 兼容" },
  { value: "anthropic", label: "Anthropic" },
];

const providerLabel = (provider: string): string =>
  provider === "anthropic" ? "Anthropic" : "OpenAI 兼容";

function isView(v: unknown): v is SettingsView {
  return (
    v === "general" ||
    v === "data" ||
    v === "trash" ||
    v === "appearance" ||
    v === "agent" ||
    v === "about"
  );
}

function isKind(v: unknown): v is TrashKind {
  return v === "task" || v === "note";
}

function focusFirst(selector: string): boolean {
  const el = document.querySelector<HTMLElement>(selector);
  if (el && isShown(el)) {
    el.focus();
    return true;
  }
  return false;
}

export function SettingsApp({ initialInfo }: { initialInfo: SettingsInfo | null }) {
  const [view, setView] = useState<SettingsView>("data");
  const [trashKind, setTrashKind] = useState<TrashKind>("task");
  const [info, setInfo] = useState<SettingsInfo | null>(initialInfo);
  const [trash, setTrash] = useState<TrashView | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [sheet, setSheet] = useState<SheetModel | null>(null);
  const [sheetOut, setSheetOut] = useState<SheetModel | null>(null);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [agentCfg, setAgentCfg] = useState<AgentSettings | null>(null);
  const [agentProvider, setAgentProvider] = useState<AgentProvider>("openai");
  const [agentBase, setAgentBase] = useState("");
  const [agentModel, setAgentModel] = useState("");
  const [agentKey, setAgentKey] = useState("");
  const [agentCtx, setAgentCtx] = useState("");
  const [agentPort, setAgentPort] = useState(String(3939));
  const [agentBusy, setAgentBusy] = useState("");
  const agentOpRef = useRef(false);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus | null>(null);
  // 本地快照的状态（技术方案 §25.2）：进入数据管理时读取，开关 / 立即创建后更新。
  const [autoBackup, setAutoBackup] = useState<AutoBackupStatus | null>(null);
  const [trayPending, setTrayPending] = useState(false);
  // 快速捕获的设置与热键状态（技术方案 §26.2）：进入常规时读取，改开关 / 热键后更新。
  const [capture, setCapture] = useState<CaptureSettings | null>(null);
  const [capturePending, setCapturePending] = useState(false);
  // 热键录制框正在等用户按下新的组合键（点一下录制框开始，Esc 或失焦取消）。
  const [captureRecording, setCaptureRecording] = useState(false);

  const sheetRef = useRef<SheetModel | null>(null);
  const sheetRestoreRef = useRef<HTMLElement | null>(null);
  const busyRef = useRef(false);
  const focusQueue = useRef<Array<{ fn: () => boolean | void; tries: number }>>([]);
  const viewRef = useRef(view);
  const trashKindRef = useRef(trashKind);
  const shortcutsRef = useRef(shortcutsOpen);
  viewRef.current = view;
  trashKindRef.current = trashKind;
  shortcutsRef.current = shortcutsOpen;

  const focusSoon = (fn: () => boolean | void): void => {
    focusQueue.current.push({ fn, tries: 0 });
  };

  // 渲染提交后执行排队的焦点动作；目标尚未出现时保留到下一次提交（最多 12 次）。
  useEffect(() => {
    const queue = focusQueue.current;
    if (queue.length === 0) return;
    focusQueue.current = [];
    const retry: typeof queue = [];
    for (const item of queue) {
      try {
        if (item.fn() === false && item.tries < 12) retry.push({ fn: item.fn, tries: item.tries + 1 });
      } catch {
        // 目标已不在 DOM 中：忽略
      }
    }
    if (retry.length > 0) focusQueue.current = [...retry, ...focusQueue.current];
  });

  const refreshInfo = async (): Promise<void> => {
    try {
      setInfo(await ipc.settingsGet());
    } catch (e) {
      setNotice({ kind: "error", title: "读取设置失败", body: toIpcError(e).message });
    }
  };

  const refreshTrash = async (): Promise<void> => {
    try {
      setTrash(await ipc.viewTrash());
    } catch (e) {
      setNotice({ kind: "error", title: "读取回收站失败", body: toIpcError(e).message });
    }
  };

  // 启动：取待处理的打开请求（从「前往回收站」或主窗口打开时指定的分区 / 类型）。
  useEffect(() => {
    let disposed = false;
    const unsubs: Array<() => void> = [];
    const track = (p: Promise<() => void>): void => {
      void p
        .then((fn) => {
          if (disposed) fn();
          else unsubs.push(fn);
        })
        .catch((e: unknown) => {
          console.warn("注册设置窗口事件失败", e);
        });
    };
    const applyRequest = (req: SettingsOpenRequest | null | undefined): void => {
      if (!req) return;
      if (isView(req.view)) setView(req.view);
      if (isKind(req.trash_kind)) setTrashKind(req.trash_kind);
    };
    track(
      listen<SettingsOpenRequest>("settings-open", (event) => {
        applyRequest(event.payload);
      }),
    );
    track(
      listen<string>("theme-changed", (event) => {
        const t = event.payload;
        if (t === "system" || t === "light" || t === "dark") {
          setInfo((prev) => (prev ? { ...prev, theme: t } : prev));
        }
      }),
    );
    // 「关闭主窗口时收进托盘」经 tray_close_set 广播：设置窗口与主窗口同步。
    track(
      listen<boolean>("tray-close-changed", (event) => {
        const enabled = event.payload === true;
        setInfo((prev) => (prev ? { ...prev, close_to_tray: enabled } : prev));
      }),
    );
    // 主窗口里移入回收站 / 恢复 / 永久删除也会改共享数据：回收站视图保持同步。
    track(
      listen("workspace-changed", () => {
        if (viewRef.current === "trash") void refreshTrash();
      }),
    );
    track(
      listen<UpdateStatus>("update-status", (event) => {
        setUpdateStatus(event.payload);
      }),
    );
    void ipc
      .settingsTakeOpen()
      .then((req) => {
        if (!disposed) applyRequest(req);
      })
      .catch(() => {
        // 首次启动（非主窗口打开）时没有待取请求
      });
    return () => {
      disposed = true;
      for (const fn of unsubs) fn();
    };
  }, []);

  // 切换分区时按需读取：回收站视图 / 数据管理（最近备份时间）/ 外观 / 常规（托盘开关、快速捕获）/ 关于（更新状态）。
  useEffect(() => {
    setNotice(null);
    if (view === "trash") void refreshTrash();
    else if (view === "data" || view === "appearance" || view === "general") {
      void refreshInfo();
      if (view === "data") void refreshAutoBackup();
      if (view === "general") void refreshCapture();
    }
    else if (view === "agent") void refreshAgentSettings(true);
    else if (view === "about") {
      void refreshInfo();
      void refreshUpdateStatus();
    }
  }, [view]);

  // ---------- 面板（永久删除确认 / 备份与恢复向导） ----------
  const closeSheet = (): void => {
    const current = sheetRef.current;
    if (current?.staticBackdrop) return;
    const restore = sheetRestoreRef.current;
    sheetRestoreRef.current = null;
    sheetRef.current = null;
    setSheet(null);
    if (current) {
      setSheetOut(current);
      window.setTimeout(() => {
        setSheetOut((out) => (out === current ? null : out));
      }, 180);
    }
    if (restore && restore.isConnected && isShown(restore)) {
      restore.focus();
    } else {
      focusSoon(() => {
        if (focusFirst('.settings-body [data-action="purge-item"]')) return true;
        if (focusFirst('.settings-body #trash-kind-seg [role="radio"][aria-checked="true"]')) return true;
        return false;
      });
    }
  };

  const openSheet = (model: SheetModel): void => {
    const active = document.activeElement;
    sheetRestoreRef.current = active instanceof HTMLElement ? active : null;
    setSheetOut(null);
    sheetRef.current = model;
    setSheet(model);
  };

  /** 向导内部换一张面板：不播退场动画，保留最初触发入口用于关闭后焦点回位。 */
  const swapSheet = (model: SheetModel): void => {
    setSheetOut(null);
    sheetRef.current = model;
    setSheet(model);
  };

  const runSheetAction = async (action: string): Promise<void> => {
    const model = sheetRef.current;
    if (!model) return;
    let keep = false;
    try {
      const result = await model.onAction(action);
      keep = result === false;
    } catch (e) {
      setNotice({ kind: "error", title: "操作失败", body: toIpcError(e).message });
    }
    if (!keep && sheetRef.current === model) closeSheet();
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (shortcutsRef.current) return;
      if (isShortcutHelpKey(e) && !isEditableTarget(document.activeElement)) {
        e.preventDefault();
        setShortcutsOpen(true);
        return;
      }
      if (e.key === "Escape" && sheetRef.current) {
        if (sheetRef.current.staticBackdrop) return;
        e.preventDefault();
        closeSheet();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  // ---------- 数据管理 ----------
  const copyPath = async (): Promise<void> => {
    const dir = info?.data_dir ?? "";
    if (!dir) return;
    try {
      await navigator.clipboard.writeText(dir);
      setNotice({ kind: "info", title: "已复制数据路径" });
    } catch {
      setNotice({ kind: "error", title: "无法访问剪贴板", body: "请手动选择路径复制。" });
    }
  };

  // ---------- 外观 ----------
  const onThemeKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>): void => {
    const delta = e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : 0;
    if (delta === 0) return;
    e.preventDefault();
    const cur = THEMES.findIndex((t) => t.value === info?.theme);
    const next = THEMES[(Math.max(0, cur) + delta + THEMES.length) % THEMES.length];
    if (!next) return;
    void selectTheme(next.value).then(() => {
      document.querySelector<HTMLElement>(`.theme-card[data-value="${next.value}"]`)?.focus();
    });
  };

  const selectTheme = async (pref: ThemePref): Promise<void> => {
    if (info?.theme === pref) return;
    try {
      const saved = await ipc.themeSet(pref);
      setInfo((prev) => (prev ? { ...prev, theme: saved } : prev));
    } catch (e) {
      setNotice({ kind: "error", title: "切换主题失败", body: toIpcError(e).message });
    }
  };

  /** 「关闭主窗口时收进托盘」（技术方案 §23）：保存后应用壳广播 tray-close-changed，主窗口立即采用。 */
  const toggleCloseToTray = async (next: boolean): Promise<void> => {
    if (trayPending) return;
    setNotice(null);
    setTrayPending(true);
    try {
      const saved = await ipc.trayCloseSet(next);
      setInfo((prev) => (prev ? { ...prev, close_to_tray: saved } : prev));
      setNotice({
        kind: "info",
        title: saved ? "关闭主窗口时将收进托盘" : "关闭主窗口时将直接退出",
        body: saved
          ? "点关闭按钮后应用留在系统托盘；右键托盘图标选「退出时简」才会退出。"
          : "点关闭按钮会保存好未保存的内容并退出应用。",
      });
    } catch (e) {
      setNotice({ kind: "error", title: "保存托盘设置失败", body: toIpcError(e).message });
      await refreshInfo();
    } finally {
      setTrayPending(false);
    }
  };

  // ---------- 快速捕获（技术方案 §26.2） ----------
  const refreshCapture = async (): Promise<void> => {
    try {
      setCapture(await ipc.captureSettingsGet());
    } catch (e) {
      setNotice({ kind: "error", title: "读取快速捕获设置失败", body: toIpcError(e).message });
    }
  };

  /** 保存开关与热键：应用壳随即注销旧的、注册新的，返回实际状态（无效 / 被占用都如实显示在卡片里）。 */
  const saveCapture = async (enabled: boolean, hotkey: string): Promise<void> => {
    if (capturePending) return;
    setNotice(null);
    setCapturePending(true);
    try {
      setCapture(await ipc.captureSettingsSet(enabled, hotkey));
    } catch (e) {
      setNotice({ kind: "error", title: "保存快速捕获设置失败", body: toIpcError(e).message });
      await refreshCapture();
    } finally {
      setCapturePending(false);
    }
  };

  /** 录制框里的按键：带修饰键的组合键就是新的热键；Esc 取消录制；其余按键（含只按修饰键）继续等。 */
  const onCaptureHotkeyKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>): void => {
    if (!captureRecording) return;
    if (e.key === "Escape") {
      e.preventDefault();
      setCaptureRecording(false);
      return;
    }
    const hotkey = hotkeyTextFromEvent(e.nativeEvent);
    if (hotkey === null) return;
    e.preventDefault();
    setCaptureRecording(false);
    void saveCapture(capture?.enabled ?? true, hotkey);
  };

  /** 打开捕获窗（与热键同一条路径），让用户马上试。 */
  const tryCapture = (): void => {
    void ipc.captureOpen().catch((e: unknown) => {
      setNotice({ kind: "error", title: "无法打开快速捕获", body: toIpcError(e).message });
    });
  };

  // ---------- 回收站 ----------
  const restoreItem = async (kind: TrashKind, id: string, title: string): Promise<void> => {
    try {
      if (kind === "task") await ipc.taskRestore(id);
      else await ipc.noteRestore(id);
      await refreshTrash();
      setNotice({ kind: "info", title: `已恢复「${title}」`, body: "它会按当前状态回到相应的页面。" });
      focusSoon(() => {
        if (focusFirst('.settings-body [data-action="restore-item"]')) return true;
        if (focusFirst('.settings-body #trash-kind-seg [role="radio"][aria-checked="true"]')) return true;
        return false;
      });
    } catch (e) {
      setNotice({ kind: "error", title: "恢复失败", body: toIpcError(e).message });
    }
  };

  const confirmPurge = (kind: TrashKind, id: string, title: string): void => {
    const what = kind === "task" ? "任务" : "笔记";
    openSheet({
      title: `永久删除「${title}」？`,
      body: (
        <>
          <p>此操作不可恢复。只会删除这个{what}及其关联，不会删除另一端的对象。</p>
          <p>之前保存的完整备份仍可恢复整个数据集，但这不等于撤销这一项删除。</p>
        </>
      ),
      autofocus: "cancel",
      actions: [
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "永久删除", kind: "danger", action: "ok" },
      ],
      onAction: async (action) => {
        if (action !== "ok") return;
        try {
          if (kind === "task") await ipc.taskPurge(id);
          else await ipc.notePurge(id);
          await refreshTrash();
          setNotice({ kind: "info", title: `已永久删除「${title}」。` });
          focusSoon(() => {
            if (focusFirst('.settings-body [data-action="purge-item"]')) return true;
            if (focusFirst('.settings-body #trash-kind-seg [role="radio"][aria-checked="true"]')) return true;
            return false;
          });
        } catch (e) {
          setNotice({ kind: "error", title: "永久删除失败", body: toIpcError(e).message });
        }
      },
    });
  };


  // ---------- 备份与恢复（S7） ----------
  const staticSheet = (title: string, text: string): SheetModel => ({
    title,
    body: (
      <div className="sheet-progress" role="status" aria-live="polite">
        <span className="spinner" aria-hidden="true" />
        <span>{text}</span>
      </div>
    ),
    staticBackdrop: true,
    actions: [],
    onAction: () => {},
  });

  const startBackup = async (): Promise<void> => {
    if (busyRef.current) return;
    setNotice(null);
    busyRef.current = true;
    try {
      let path: string | null = null;
      try {
        path = await pickBackupSavePath();
      } catch (e) {
        setNotice({ kind: "error", title: "无法选择保存位置", body: toIpcError(e).message });
        return;
      }
      if (!path) return;
      let allowed = false;
      try {
        allowed = await ipc.flushMain();
      } catch (e) {
        setNotice({ kind: "error", title: "备份失败", body: toIpcError(e).message });
        return;
      }
      if (!allowed) {
        setNotice({ kind: "info", title: "已取消备份", body: "主窗口还有未保存的修改尚未处理。" });
        return;
      }
      openSheet(staticSheet("正在备份…", "正在生成完整备份，请稍候。"));
      try {
        const res = await ipc.backupCreate(path);
        await refreshInfo();
        swapSheet({
          title: "备份完成",
          body: (
            <>
              <p>已保存到：</p>
              <p className="path">{res.path}</p>
              <p className="meta">{`完成时间：${fmtStampFull(res.created_at)}`}</p>
            </>
          ),
          autofocus: "ok",
          actions: [{ label: "知道了", kind: "primary", action: "ok" }],
          onAction: () => {
            focusSoon(() => focusFirst('.settings-body [data-action="backup"]'));
          },
        });
      } catch (e) {
        await refreshInfo();
        const err = toIpcError(e);
        swapSheet({
          title: "备份失败",
          body: (
            <>
              <p className="bad">{err.message}</p>
              <p>最近一次备份成功时间没有改变，目标位置不会留下无效的备份文件。</p>
            </>
          ),
          autofocus: "retry",
          actions: [
            { label: "知道了", kind: "secondary", action: "ok" },
            { label: "重试", kind: "primary", action: "retry" },
          ],
          onAction: (action) => {
            if (action === "retry") {
              closeSheet();
              void startBackup();
              return;
            }
            focusSoon(() => focusFirst('.settings-body [data-action="backup"]'));
          },
        });
      }
    } finally {
      busyRef.current = false;
    }
  };

  const confirmRestoreSheet = (path: string, counts: BackupCounts): SheetModel => ({
    title: "从备份恢复？",
    body: (
      <>
        <p>检查通过：</p>
        <ul className="check-list">
          <li>
            <Icon name="check" small />
            <span>{`任务 ${counts.tasks} 个，其中回收站 ${counts.trashed_tasks} 个`}</span>
          </li>
          <li>
            <Icon name="check" small />
            <span>{`笔记 ${counts.notes} 篇，其中回收站 ${counts.trashed_notes} 篇`}</span>
          </li>
          <li>
            <Icon name="check" small />
            <span>{`历史版本 ${counts.note_revisions} 个`}</span>
          </li>
          <li>
            <Icon name="check" small />
            <span>{`关联 ${counts.links} 条，全部完整`}</span>
          </li>
        </ul>
        <p className="warn">将替换当前数据，不进行合并。恢复前会先为当前数据生成一份恢复前备份。</p>
      </>
    ),
    autofocus: "cancel",
    actions: [
      { label: "取消", kind: "secondary", action: "cancel" },
      { label: "继续恢复", kind: "primary", action: "go" },
    ],
    onAction: (action) => {
      if (action === "go") void runRestore(path);
    },
  });

  const runRestore = async (path: string): Promise<void> => {
    if (busyRef.current) return;
    busyRef.current = true;
    try {
      swapSheet(staticSheet("正在恢复…", "正在为当前数据生成恢复前备份，然后整体替换。"));
      try {
        const res = await ipc.backupRestore(path, false);
        swapSheet({
          title: "恢复完成",
          body: (
            <>
              <p>恢复前备份已保存到：</p>
              <p className="path">{res.pre_restore_backup_path ?? ""}</p>
              <p className="meta">页面将回到今日。</p>
            </>
          ),
          autofocus: "ok",
          actions: [{ label: "知道了", kind: "primary", action: "ok" }],
          onAction: () => {
            void getCurrentWindow().close();
          },
        });
      } catch (e) {
        const err = toIpcError(e);
        swapSheet({
          title: "恢复失败",
          body: (
            <>
              <p className="bad">{err.message}</p>
              <p>当前数据保持不变，可以继续使用。</p>
            </>
          ),
          autofocus: "ok",
          actions: [{ label: "知道了", kind: "secondary", action: "ok" }],
          onAction: () => {
            focusSoon(() => focusFirst('.settings-body [data-action="restore"]'));
          },
        });
      }
    } finally {
      busyRef.current = false;
    }
  };

  const chooseBackupAndInspect = async (): Promise<void> => {
    if (busyRef.current) return;
    busyRef.current = true;
    try {
      let path: string | null = null;
      try {
        path = await pickBackupOpenPath();
      } catch (e) {
        setNotice({ kind: "error", title: "无法选择备份文件", body: toIpcError(e).message });
        return;
      }
      if (!path) return;
      let allowed = false;
      try {
        allowed = await ipc.flushMain();
      } catch (e) {
        closeSheet();
        setNotice({ kind: "error", title: "恢复失败", body: toIpcError(e).message });
        return;
      }
      if (!allowed) {
        closeSheet();
        setNotice({ kind: "info", title: "已取消恢复", body: "主窗口还有未保存的修改尚未处理。" });
        return;
      }
      swapSheet(staticSheet("正在检查备份…", "正在检查格式、版本与关联完整性。"));
      try {
        const counts = await ipc.backupInspect(path);
        swapSheet(confirmRestoreSheet(path, counts));
      } catch (e) {
        const err = toIpcError(e);
        swapSheet({
          title: "无法恢复这个备份",
          body: (
            <>
              <p className="bad">{err.message}</p>
              <p>当前数据没有发生任何变化。可以换一个备份文件再试。</p>
            </>
          ),
          autofocus: "close",
          actions: [
            { label: "关闭", kind: "secondary", action: "close" },
            { label: "选择其他文件…", kind: "primary", action: "again" },
          ],
          onAction: (action) => {
            if (action === "again") {
              closeSheet();
              startRestore();
            }
          },
        });
      }
    } finally {
      busyRef.current = false;
    }
  };

  const startRestore = (): void => {
    if (busyRef.current) return;
    setNotice(null);
    openSheet({
      title: "从备份恢复",
      body: <p>选择备份文件后，会先检查格式、版本与关联完整性。检查通过才会询问是否替换。</p>,
      autofocus: "cancel",
      actions: [
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "选择备份文件…", kind: "primary", action: "choose" },
      ],
      onAction: (action) => {
        if (action !== "choose") return;
        void chooseBackupAndInspect();
        return false;
      },
    });
  };

  // ---------- 从印象笔记导入（技术方案 §29，界面 S24） ----------
  const importCheckList = (lines: string[]): ReactNode => (
    <ul className="check-list">
      {lines.map((line) => (
        <li key={line}>
          <Icon name="check" small />
          <span>{line}</span>
        </li>
      ))}
    </ul>
  );

  const confirmImportSheet = (paths: string[], report: EnexImportReport): SheetModel => ({
    title: "从印象笔记导入？",
    body: (
      <>
        <p>将加入时简的笔记列表：</p>
        {importCheckList(confirmLines(report))}
        <p>导入的笔记保留原来的创建与更新时间，按原时间排在笔记列表里。</p>
      </>
    ),
    autofocus: "cancel",
    actions: [
      { label: "取消", kind: "secondary", action: "cancel" },
      { label: confirmActionLabel(report), kind: "primary", action: "go" },
    ],
    onAction: (action) => {
      if (action === "go") void runImport(paths);
    },
  });

  const nothingToImportSheet = (report: EnexImportReport): SheetModel => ({
    title: "没有新的笔记可导入",
    body: <p>{nothingToImportText(report)}</p>,
    autofocus: "close",
    actions: [
      { label: "知道了", kind: "secondary", action: "close" },
      { label: "选择其他文件…", kind: "primary", action: "again" },
    ],
    onAction: (action) => {
      if (action === "again") {
        closeSheet();
        void startImport();
      }
    },
  });

  /** 导入失败：原因 + 「时简里的笔记没有任何变化」；第二条按钮默认回到选文件。 */
  const importFailedSheet = (
    message: string,
    againLabel = "选择其他文件…",
    onAgain: () => void = () => void startImport(),
  ): SheetModel => ({
    title: "导入失败",
    body: (
      <>
        <p className="bad">{message}</p>
        <p>时简里的笔记没有任何变化。</p>
      </>
    ),
    autofocus: "close",
    actions: [
      { label: "关闭", kind: "secondary", action: "close" },
      { label: againLabel, kind: "primary", action: "again" },
    ],
    onAction: (action) => {
      if (action === "again") {
        closeSheet();
        onAgain();
      }
    },
  });

  /** 导入完成：条数清单 +「去笔记页看看」；文件导入与账号导入共用。
   *  `interruptedNote` 有值时是「先导到这里」（账号导入被限流中止，已导入的都保留着）。 */
  const importDoneSheet = (report: EnexImportReport, interruptedNote?: string): SheetModel => ({
    title: interruptedNote ? "先导到这里" : "导入完成",
    body: (
      <>
        {importCheckList(doneLines(report))}
        {interruptedNote ? <p className="warn">{interruptedNote}</p> : null}
      </>
    ),
    autofocus: "notes",
    actions: [
      { label: "知道了", kind: "secondary", action: "close" },
      { label: "去笔记页看看", kind: "primary", action: "notes" },
    ],
    onAction: async (action) => {
      if (action !== "notes") return;
      // 主窗口切到笔记页并到前台；设置窗口用不着了，一并关掉
      try {
        await ipc.gotoPage("notes");
      } catch {
        // 切不了页也只是留在设置里
      }
      void getCurrentWindow().close();
    },
  });

  /** 选文件 → 解析（试运行）→ 确认。对话框里取消不做任何事。 */
  const startImport = async (): Promise<void> => {
    if (busyRef.current) return;
    setNotice(null);
    busyRef.current = true;
    try {
      let paths: string[] | null = null;
      try {
        paths = await pickEnexOpenPaths();
      } catch (e) {
        setNotice({ kind: "error", title: "无法选择文件", body: toIpcError(e).message });
        return;
      }
      if (!paths) return;
      openSheet(staticSheet("正在读取…", "正在解析所选的印象笔记导出文件。"));
      try {
        const report = await ipc.notesImportEnex(paths, true);
        swapSheet(report.new_notes > 0 ? confirmImportSheet(paths, report) : nothingToImportSheet(report));
      } catch (e) {
        swapSheet(importFailedSheet(toIpcError(e).message));
      }
    } finally {
      busyRef.current = false;
    }
  };

  const runImport = async (paths: string[]): Promise<void> => {
    if (busyRef.current) return;
    busyRef.current = true;
    try {
      swapSheet(staticSheet("正在导入…", "正在把笔记写进时简。"));
      let report: EnexImportReport;
      try {
        report = await ipc.notesImportEnex(paths, false);
      } catch (e) {
        swapSheet(importFailedSheet(toIpcError(e).message));
        return;
      }
      swapSheet(importDoneSheet(report));
    } finally {
      busyRef.current = false;
    }
  };

  // ---------- 从印象笔记账号导入（技术方案 §30，界面 S25） ----------
  // 开发者 Token 不进组件状态：它只存在于输入框与几张面板的闭包里，面板一换就没了（不保存）。

  /** Token 面板：说明 + 密码式输入框（与 API Key 同款，不受控）+ 行内错误；回车即连接。
   *  `token` 是连接失败后带回来重新填进输入框的值，免得再粘贴一次。 */
  const evernoteTokenSheet = (error: string | null, token: string): SheetModel => ({
    title: "从印象笔记账号导入",
    body: (
      <>
        <p>
          登录印象笔记网页版，在「开发者 Token」页面（app.yinxiang.com/api/DeveloperToken.action）生成一个
          Token，粘贴到下面。Token 只用于这次导入，不会保存。
        </p>
        <label className="set-field">
          <span className="set-label">开发者 Token</span>
          <input
            className="field"
            id="evernote-token"
            type="password"
            defaultValue={token}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                evernoteConnect(e.currentTarget.value);
              }
            }}
            onInput={() => {
              // 一开始打字就把上一次的错误清掉（输入框不受控，换面板不会动它的内容）
              if (error) swapSheet(evernoteTokenSheet(null, token));
            }}
            placeholder="S=s…"
            autoComplete="off"
            spellCheck={false}
          />
        </label>
        {error ? <p className="bad">{error}</p> : null}
      </>
    ),
    actions: [
      { label: "取消", kind: "secondary", action: "cancel" },
      { label: "连接", kind: "primary", action: "connect" },
    ],
    onAction: (action) => {
      if (action !== "connect") return;
      const value = document.querySelector<HTMLInputElement>("#evernote-token")?.value ?? "";
      evernoteConnect(value);
    },
  });

  const startAccountImport = (): void => {
    openSheet(evernoteTokenSheet(null, ""));
    focusSoon(() => focusFirst("#evernote-token"));
  };

  /** 连接印象笔记：成功就进笔记本面板，失败把原因写在 Token 面板里（Token 留在输入框里）。 */
  const evernoteConnect = (token: string): void => {
    if (busyRef.current) return;
    const trimmed = token.trim();
    if (!trimmed) {
      swapSheet(evernoteTokenSheet("请先粘贴开发者 Token。", token));
      return;
    }
    busyRef.current = true;
    swapSheet(staticSheet("正在连接印象笔记…", "正在用这个 Token 读取笔记本清单。"));
    void (async () => {
      try {
        const catalog = await ipc.evernoteNotebooks(trimmed);
        if (catalog.notebooks.length === 0) {
          swapSheet({
            title: "没有可导入的笔记本",
            body: <p>这个印象笔记账号里没有笔记。</p>,
            autofocus: "close",
            actions: [{ label: "知道了", kind: "secondary", action: "close" }],
            onAction: () => {},
          });
          return;
        }
        swapSheet(
          evernoteNotebookSheet(catalog, new Set(catalog.notebooks.map((nb) => nb.guid)), trimmed),
        );
      } catch (e) {
        swapSheet(evernoteTokenSheet(toIpcError(e).message, trimmed));
        focusSoon(() => focusFirst("#evernote-token"));
      } finally {
        busyRef.current = false;
      }
    })();
  };

  /** 笔记本面板：勾选列表 + 汇总。按钮文字是固定的——勾选变化时重新换入这张面板，
   *  SheetView 只在标题或按钮变化时才重新聚焦，这样焦点不会从勾选框跳走。 */
  const evernoteNotebookSheet = (
    catalog: EvernoteCatalog,
    selected: ReadonlySet<string>,
    token: string,
  ): SheetModel => ({
    title: "选择要导入的笔记本",
    body: (
      <>
        <p>共 {catalog.total} 条笔记。勾选要导入的笔记本（回收站里的不导）：</p>
        <ul className="pick-list">
          {catalog.notebooks.map((nb) => (
            <li key={nb.guid}>
              <label className="pick-row">
                <input
                  type="checkbox"
                  className="cb"
                  checked={selected.has(nb.guid)}
                  onChange={() => {
                    const next = new Set(selected);
                    if (next.has(nb.guid)) next.delete(nb.guid);
                    else next.add(nb.guid);
                    swapSheet(evernoteNotebookSheet(catalog, next, token));
                  }}
                />
                <span className="pick-name">{nb.name}</span>
                <span className="meta">{nb.notes} 条</span>
              </label>
            </li>
          ))}
        </ul>
        <p className="meta">{notebookSummary(catalog, selected)}</p>
      </>
    ),
    actions: [
      { label: "取消", kind: "secondary", action: "cancel" },
      { label: "导入所选", kind: "primary", action: "go" },
    ],
    autofocus: "go",
    onAction: (action) => {
      if (action !== "go") return;
      const picked = catalog.notebooks.filter((nb) => selected.has(nb.guid)).map((nb) => nb.guid);
      if (picked.length === 0) return false;
      void runAccountImport(token, picked);
    },
  });

  /** 下载并导入所选笔记本：进行中面板不可关闭，结束后换成完成 / 失败面板（Token 随面板一起丢掉）。 */
  const runAccountImport = async (token: string, notebooks: string[]): Promise<void> => {
    if (busyRef.current) return;
    busyRef.current = true;
    swapSheet({
      title: "正在导入…",
      body: <EvernoteImportProgress />,
      staticBackdrop: true,
      actions: [],
      onAction: () => {},
    });
    try {
      const report = await ipc.notesImportEvernote(token, notebooks);
      swapSheet(
        importDoneSheet(report, report.interrupted ? interruptedText(report) : undefined),
      );
    } catch (e) {
      swapSheet(importFailedSheet(toIpcError(e).message, "重新开始", startAccountImport));
    } finally {
      busyRef.current = false;
    }
  };

  // ---------- 助手 / 本地 MCP（可选扩展） ----------
  const applyAgentCfg = (cfg: AgentSettings, resetForm: boolean): void => {
    setAgentCfg(cfg);
    if (resetForm) {
      setAgentProvider(cfg.provider);
      setAgentBase(cfg.base_url);
      setAgentModel(cfg.model);
      setAgentKey("");
      setAgentCtx(cfg.context_window == null ? "" : String(cfg.context_window));
      setAgentPort(String(cfg.mcp_port));
    } else {
      setAgentPort(String(cfg.mcp_port));
    }
  };

  const refreshAgentSettings = async (resetForm: boolean): Promise<void> => {
    try {
      const cfg = await ipc.agentSettingsGet();
      applyAgentCfg(cfg, resetForm);
    } catch (e) {
      setNotice({ kind: "error", title: "读取助手设置失败", body: toIpcError(e).message });
    }
  };

  const copyValue = async (text: string, title: string): Promise<void> => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setNotice({ kind: "info", title });
    } catch {
      setNotice({ kind: "error", title: "无法访问剪贴板", body: "请手动选择文本复制。" });
    }
  };

  const saveAgent = async (): Promise<void> => {
    if (agentOpRef.current) return;
    setNotice(null);
    agentOpRef.current = true;
    setAgentBusy("save");
    try {
      const key = agentKey.trim() === "" ? null : agentKey;
      const cfg = await ipc.agentSettingsSet(agentProvider, agentBase, agentModel, key, false, agentCtx);
      applyAgentCfg(cfg, true);
      setNotice({
        kind: "info",
        title: "已保存模型配置",
        body: cfg.configured
          ? `当前使用 ${providerLabel(cfg.provider)} · ${cfg.model}`
          : "还需要保存 API Key 才能使用助手。",
      });
    } catch (e) {
      setNotice({ kind: "error", title: "保存失败", body: toIpcError(e).message });
    } finally {
      agentOpRef.current = false;
      setAgentBusy("");
    }
  };

  const clearAgentKey = async (): Promise<void> => {
    const cfg = agentCfg;
    if (!cfg || agentOpRef.current) return;
    setNotice(null);
    agentOpRef.current = true;
    setAgentBusy("save");
    try {
      const next = await ipc.agentSettingsSet(cfg.provider, cfg.base_url, cfg.model, null, true, agentCtx);
      applyAgentCfg(next, true);
      setNotice({ kind: "info", title: "已清除保存的 API Key", body: "内置助手在重新填写并保存 Key 之前不可用。" });
    } catch (e) {
      setNotice({ kind: "error", title: "清除失败", body: toIpcError(e).message });
    } finally {
      agentOpRef.current = false;
      setAgentBusy("");
    }
  };

  const testAgent = async (): Promise<void> => {
    if (agentOpRef.current) return;
    if (!agentCfg?.configured) {
      setNotice({ kind: "info", title: "尚未配置", body: "请先保存模型配置与 API Key，再测试连接。" });
      return;
    }
    setNotice(null);
    agentOpRef.current = true;
    setAgentBusy("test");
    try {
      const result = await ipc.agentTestConnection();
      setNotice({ kind: "info", title: "连接测试通过", body: result });
    } catch (e) {
      setNotice({ kind: "error", title: "连接测试失败", body: toIpcError(e).message });
    } finally {
      agentOpRef.current = false;
      setAgentBusy("");
    }
  };

  const applyMcp = async (enabled: boolean): Promise<void> => {
    if (agentOpRef.current) return;
    const port = Number(agentPort);
    if (!Number.isInteger(port) || port < 1024 || port > 65535) {
      setNotice({ kind: "error", title: "端口不合法", body: "MCP 端口需为 1024-65535 之间的整数。" });
      return;
    }
    setNotice(null);
    agentOpRef.current = true;
    setAgentBusy("mcp");
    try {
      const cfg = await ipc.mcpConfigSet(enabled, port);
      applyAgentCfg(cfg, false);
      setNotice({
        kind: "info",
        title: enabled ? "已启用本地 MCP 接入" : "已停用本地 MCP 接入",
        body: enabled
          ? `仅监听 127.0.0.1:${cfg.mcp_port}，请让客户端携带下方 Bearer Token。`
          : "本地端口已关闭，旧连接不可再调用。",
      });
    } catch (e) {
      setNotice({ kind: "error", title: "MCP 操作失败", body: toIpcError(e).message });
      await refreshAgentSettings(false);
    } finally {
      agentOpRef.current = false;
      setAgentBusy("");
    }
  };

  const regenerateMcpToken = async (): Promise<void> => {
    if (agentOpRef.current) return;
    setNotice(null);
    agentOpRef.current = true;
    setAgentBusy("mcp");
    try {
      const cfg = await ipc.mcpRegenerateToken();
      applyAgentCfg(cfg, false);
      setNotice({ kind: "info", title: "已重置 MCP Token", body: "旧 Token 立即失效，请更新客户端配置。" });
    } catch (e) {
      setNotice({ kind: "error", title: "重置 Token 失败", body: toIpcError(e).message });
      await refreshAgentSettings(false);
    } finally {
      agentOpRef.current = false;
      setAgentBusy("");
    }
  };

  const copyBridgeConfig = async (): Promise<void> => {
    const cfg = agentCfg;
    if (!cfg) return;
    const text = JSON.stringify(
      { mcpServers: { chronote: { command: cfg.bridge_exe, args: ["--mcp-bridge"] } } },
      null,
      2,
    );
    await copyValue(text, "已复制 MCP 客户端配置（stdio）");
  };

  const applyAgentTools = async (webEnabled: boolean, browserEnabled: boolean): Promise<void> => {
    if (agentOpRef.current) return;
    setNotice(null);
    agentOpRef.current = true;
    setAgentBusy("tools");
    try {
      const cfg = await ipc.agentToolsSet(webEnabled, browserEnabled);
      applyAgentCfg(cfg, false);
      setNotice({
        kind: "info",
        title: "已保存联网与浏览器设置",
        body: `${cfg.web_enabled ? "联网搜索与网页读取已开启" : "联网搜索与网页读取已关闭"}；${cfg.browser_enabled ? "本机浏览器操作已开启" : "本机浏览器操作已关闭"}。`,
      });
    } catch (e) {
      setNotice({ kind: "error", title: "保存联网与浏览器设置失败", body: toIpcError(e).message });
      await refreshAgentSettings(false);
    } finally {
      agentOpRef.current = false;
      setAgentBusy("");
    }
  };

  // ---------- 在线升级（2026-12-26 所有者定稿：关于页只留版本号 + 检查更新链接；自动检查固定开启） ----------
  const refreshUpdateStatus = async (): Promise<void> => {
    try {
      setUpdateStatus(await ipc.updatesGetStatus());
    } catch (e) {
      setNotice({ kind: "error", title: "读取更新状态失败", body: toIpcError(e).message });
    }
  };

  const checkUpdates = async (): Promise<void> => {
    if (isUpdateBusy(updateStatus)) return;
    setNotice(null);
    try {
      setUpdateStatus(await ipc.updatesCheck());
    } catch {
      // 失败状态经 update-status 事件送达（state=error），这里刷新兜底；文字由关于页的状态行显示。
      await refreshUpdateStatus();
    }
  };

  /** 更新失败时的降级入口（技术方案 §24.1）：到发布页面手动下载安装包或回滚旧版本。 */
  const openReleasesPage = async (): Promise<void> => {
    try {
      await ipc.updatesOpenReleasesPage();
    } catch (e) {
      setNotice({ kind: "error", title: "无法打开发布页面", body: toIpcError(e).message });
    }
  };

  // ---------- 本地快照与诊断信息（技术方案 §25.2 / §25.3） ----------
  const refreshAutoBackup = async (): Promise<void> => {
    try {
      setAutoBackup(await ipc.autoBackupStatusGet());
    } catch (e) {
      setNotice({ kind: "error", title: "读取本地快照状态失败", body: toIpcError(e).message });
    }
  };

  const toggleAutoBackup = async (next: boolean): Promise<void> => {
    setNotice(null);
    try {
      setAutoBackup(await ipc.autoBackupEnabledSet(next));
    } catch (e) {
      setNotice({ kind: "error", title: "保存本地快照设置失败", body: toIpcError(e).message });
      await refreshAutoBackup();
    }
  };

  const runAutoBackupNow = async (): Promise<void> => {
    if (busyRef.current) return;
    setNotice(null);
    busyRef.current = true;
    try {
      setAutoBackup(await ipc.autoBackupRunNow());
      setNotice({ kind: "info", title: "本地快照已创建" });
    } catch (e) {
      setNotice({ kind: "error", title: "创建本地快照失败", body: toIpcError(e).message });
      await refreshAutoBackup();
    } finally {
      busyRef.current = false;
    }
    focusSoon(() => focusFirst('.settings-body [data-action="auto-backup-now"]'));
  };

  const exportDiagnostics = async (): Promise<void> => {
    if (busyRef.current) return;
    setNotice(null);
    busyRef.current = true;
    try {
      const path = await pickDiagnosticsSavePath();
      if (!path) return;
      const res = await ipc.diagnosticsExport(path);
      setNotice({
        kind: "info",
        title: "诊断信息已导出",
        body: `已保存到 ${res.path}（${fmtBytes(res.bytes)}）${
          res.warnings.length > 0 ? `；有 ${res.warnings.length} 项没能收集，见文件里的 collection_warnings` : ""
        }`,
      });
    } catch (e) {
      setNotice({ kind: "error", title: "导出诊断信息失败", body: toIpcError(e).message });
    } finally {
      busyRef.current = false;
    }
    focusSoon(() => focusFirst('.settings-body [data-action="export-diagnostics"]'));
  };

  /** 把全部笔记各导出成一个 Markdown 文件（技术方案 §26.3）：选文件夹 → 后端写出；取消对话框不做任何事。 */
  const exportAllMarkdown = async (): Promise<void> => {
    if (busyRef.current) return;
    setNotice(null);
    busyRef.current = true;
    try {
      const dir = await pickDirectoryPath({ title: "选择导出笔记的文件夹" });
      if (dir === null) return;
      const exported = await ipc.notesExportAll(dir);
      setNotice({
        kind: "info",
        title: "已导出全部笔记",
        body: `共 ${exported.files.length} 篇，保存在 ${exported.dir}`,
      });
    } catch (e) {
      setNotice({ kind: "error", title: "导出失败", body: toIpcError(e).message });
    } finally {
      busyRef.current = false;
    }
    focusSoon(() => focusFirst('.settings-body [data-action="export-markdown-all"]'));
  };

  const autoBackupText = !autoBackup
    ? "正在读取…"
    : autoBackup.last_error
      ? `最近一次失败：${autoBackup.last_error}`
      : autoBackup.last_day
        ? `最近一次：${autoBackup.last_day}；现有 ${autoBackup.files.length} 份。`
        : "还没有创建过。";

  // ---------- 内容 ----------
  let body: ReactNode = null;
  if (view === "general") {
    body = (
      <>
        <div className="set-card">
          <h3>系统托盘</h3>
          <label className="update-auto">
            <input
              type="checkbox"
              className="cb"
              data-action="tray-close"
              checked={info?.close_to_tray ?? true}
              disabled={!info || trayPending}
              onChange={(e) => void toggleCloseToTray(e.target.checked)}
            />
            <span className="update-auto-copy">
              <strong>关闭主窗口时收进托盘</strong>
              <span className="meta settings-note">
                开启后，点窗口的关闭按钮只会把主窗口收进系统托盘（任务栏右下角；新图标可能收在「^」隐藏图标里，可以把它拖到常显区），应用继续在后台运行。左键点托盘图标，或右键菜单选「显示主窗口」可以再打开；右键菜单选「退出时简」才会真正退出，退出前会先处理未保存的内容。关闭这项后，点关闭按钮就直接退出。
              </span>
            </span>
          </label>
        </div>
        <p className="meta settings-note">托盘右键菜单：显示主窗口、新建任务、前往（今日 / 任务 / 计划 / 笔记 / 回顾 / 助手）、设置、退出。</p>
        <div className="set-card" data-card="capture">
          <h3>快速捕获</h3>
          <label className="update-auto">
            <input
              type="checkbox"
              className="cb"
              data-action="capture-enabled"
              checked={capture?.enabled ?? true}
              disabled={!capture || capturePending}
              onChange={(e) => void saveCapture(e.target.checked, capture?.hotkey ?? DEFAULT_CAPTURE_HOTKEY)}
            />
            <span className="update-auto-copy">
              <strong>启用快速捕获</strong>
              <span className="meta settings-note">
                在任何一个应用里按下热键，弹出一个小输入框；写一句、回车就记到「今天」。句子里带日期（如「周五 交报告」）会自动安排到那天。按 Esc 收起。
              </span>
            </span>
          </label>
          <div className="capture-hotkey-row">
            <span className="capture-hotkey-label">热键</span>
            <button
              type="button"
              className={`btn btn--sm capture-hotkey${captureRecording ? " is-recording" : ""}`}
              data-action="capture-hotkey"
              aria-label="快速捕获的热键，点击后按下新的组合键"
              disabled={!capture || capturePending}
              onClick={() => setCaptureRecording(true)}
              onKeyDown={onCaptureHotkeyKeyDown}
              onBlur={() => setCaptureRecording(false)}
            >
              {captureRecording ? (
                "请按下新的组合键…"
              ) : capture ? (
                <span className="shortcut-keys">
                  {hotkeyTokens(capture.hotkey).map((token, i) => (
                    <span className="kbd" key={`${token}-${i}`}>
                      {token}
                    </span>
                  ))}
                </span>
              ) : (
                "…"
              )}
            </button>
            {capture && capture.hotkey !== DEFAULT_CAPTURE_HOTKEY ? (
              <button
                type="button"
                className="btn btn--sm btn--plain"
                data-action="capture-hotkey-reset"
                disabled={capturePending}
                onClick={() => void saveCapture(capture.enabled, DEFAULT_CAPTURE_HOTKEY)}
              >
                恢复默认
              </button>
            ) : null}
            <button
              type="button"
              className="btn btn--sm"
              data-action="capture-try"
              disabled={!capture || !capture.enabled}
              onClick={tryCapture}
            >
              试一下
            </button>
          </div>
          <p
            className={`meta settings-note capture-status${
              capture && (capture.status.state === "invalid" || capture.status.state === "taken") ? " is-error" : ""
            }`}
            data-role="capture-status"
            role="status"
          >
            {capture ? hotkeyStatusText(capture.status) : "正在读取…"}
          </p>
        </div>
      </>
    );
  } else if (view === "data") {
    body = (
      <>
        <div className="set-card">
          <dl className="kv">
            <dt>数据位置</dt>
            <dd>
              <div className="row-inline">
                <span className="path" data-field="data-dir">
                  {info?.data_dir ?? "…"}
                </span>
                <button type="button" className="btn btn--sm" data-action="copy-path" onClick={() => void copyPath()}>
                  <Icon name="copy" small />
                  复制路径
                </button>
              </div>
            </dd>
            <dt>最近备份</dt>
            <dd id="last-backup">{info?.last_backup_at ? fmtStampFull(info.last_backup_at) : "尚未备份"}</dd>
          </dl>
        </div>
        <div className="set-card">
          <h3>完整备份</h3>
          <p>备份包含全部任务、笔记、历史版本、关联与回收站，保存在你选择的位置。备份是手工操作，请妥善保管文件。</p>
          <div className="actions">
            <button type="button" className="btn btn--primary" data-action="backup" onClick={() => void startBackup()}>
              <Icon name="backup" small />
              完整备份…
            </button>
          </div>
        </div>
        <div className="set-card">
          <h3>本地快照</h3>
          <p>每天自动在数据目录里留一份完整备份，只保留最近 7 份，不需要记得去点。应用升级、新代码每天接触你的数据，这一份是最近的退路。</p>
          <label className="update-auto">
            <input
              type="checkbox"
              className="cb"
              data-action="auto-backup"
              checked={autoBackup?.enabled ?? true}
              disabled={!autoBackup}
              onChange={(e) => void toggleAutoBackup(e.target.checked)}
            />
            <span className="update-auto-copy">
              <strong>每天自动创建本地快照</strong>
              <span className="meta settings-note" data-field="auto-backup-status">
                {autoBackupText}
              </span>
            </span>
          </label>
          <div className="actions">
            <button
              type="button"
              className="btn"
              data-action="auto-backup-now"
              disabled={!autoBackup}
              onClick={() => void runAutoBackupNow()}
            >
              立即创建快照
            </button>
          </div>
          <p className="meta settings-note" data-field="auto-backup-dir">
            {`位置：${autoBackup?.dir ?? "…"}。快照是普通的备份文件，可以用下面的「从备份恢复…」恢复；关掉开关后不再创建新的，已有的不会删。`}
          </p>
        </div>
        <div className="set-card">
          <h3>从备份恢复</h3>
          <p>恢复前会先检查文件，再为当前数据生成一份恢复前备份，最后整体替换当前数据。不会合并。</p>
          <div className="actions">
            <button type="button" className="btn" data-action="restore" onClick={() => startRestore()}>
              <Icon name="restore-file" small />
              从备份恢复…
            </button>
          </div>
        </div>
        <div className="set-card">
          <h3>导出为 Markdown</h3>
          <p>把全部笔记各存成一个 .md 文件（第一行是标题）到你选择的文件夹。只保存到你指定的位置，不会上传；不含历史版本、关联与回收站里的笔记。文件夹里已有的文件不会被覆盖，重名时自动加序号。</p>
          <div className="actions">
            <button
              type="button"
              className="btn"
              data-action="export-markdown-all"
              onClick={() => void exportAllMarkdown()}
            >
              <Icon name="doc" small />
              导出全部笔记…
            </button>
          </div>
        </div>
        <div className="set-card">
          <h3>从印象笔记导入</h3>
          <p>选印象笔记 / Evernote 导出的 .enex 文件（每个笔记本一个，可多选），或者用印象笔记的开发者 Token 直接从账号导入。印象笔记 2022 年起导出的 .notes 是加密的，时简读不了。笔记保留原来的创建与更新时间，笔记本和标签记在正文末尾；图片和附件不会导入，正文里会留一行说明。</p>
          <div className="actions">
            <button
              type="button"
              className="btn"
              data-action="import-enex"
              onClick={() => void startImport()}
            >
              <Icon name="doc" small />
              导入笔记…
            </button>
            <button
              type="button"
              className="btn"
              data-action="import-evernote"
              onClick={startAccountImport}
            >
              <Icon name="external" small />
              用 Token 导入…
            </button>
          </div>
        </div>
        <div className="set-card">
          <h3>诊断信息</h3>
          <p>把版本、数据概况、更新与助手设置、最近的日志整理成一个文件，方便排查问题。只保存到你指定的位置，不会上传；不含 API Key，也不含任务与笔记内容。</p>
          <div className="actions">
            <button
              type="button"
              className="btn"
              data-action="export-diagnostics"
              onClick={() => void exportDiagnostics()}
            >
              <Icon name="info" small />
              导出诊断信息…
            </button>
          </div>
        </div>
      </>
    );
  } else if (view === "trash") {
    const rows: Array<TrashTaskRow | TrashNoteRow> =
      trashKind === "task" ? (trash?.tasks ?? []) : (trash?.notes ?? []);
    const what = trashKind === "task" ? "任务" : "笔记";
    body = (
      <>
        <div id="trash-kind-seg">
          <Segmented label="回收站对象类型" options={TRASH_KINDS} value={trashKind} onChange={setTrashKind} />
        </div>
        {trash ? (
          rows.length > 0 ? (
            <ul className="trash-list" aria-label={`回收站${what}`}>
              {rows.map((row) => {
                const untitled = trashKind === "note" && row.title === "未命名笔记";
                return (
                  <li key={row.id} className={untitled ? "trash-row is-untitled" : "trash-row"}>
                    <span className="trash-title">{row.title}</span>
                    <span className="meta num">{`删除于 ${fmtStamp(row.deleted_at)}`}</span>
                    <span className="spacer" />
                    <button
                      type="button"
                      className="btn btn--plain btn--sm"
                      data-action="restore-item"
                      data-id={row.id}
                      onClick={() => void restoreItem(trashKind, row.id, row.title)}
                    >
                      恢复
                    </button>
                    <button
                      type="button"
                      className="btn btn--plain btn--sm btn--danger"
                      data-action="purge-item"
                      data-id={row.id}
                      onClick={() => confirmPurge(trashKind, row.id, row.title)}
                    >
                      永久删除
                    </button>
                  </li>
                );
              })}
            </ul>
          ) : (
            <div className="card trash-card">
              <div className="empty">
                <Icon name="trash" />
                <p className="empty-title">回收站是空的</p>
                <p className="empty-text">{`移入回收站的${what}会显示在这里。`}</p>
              </div>
            </div>
          )
        ) : null}
        <p className="meta settings-note">回收站不会自动清空。永久删除不可恢复，但之前保存的完整备份仍可恢复整个数据集。</p>
      </>
    );
  } else if (view === "appearance") {
    body = (
      <>
        <div className="group-title settings-sub">主题</div>
        <div className="theme-cards" role="radiogroup" aria-label="主题" onKeyDown={onThemeKeyDown}>
          {THEMES.map((t) => (
            <button
              key={t.value}
              type="button"
              role="radio"
              aria-checked={info?.theme === t.value}
              className="theme-card"
              data-value={t.value}
              onClick={() => void selectTheme(t.value)}
            >
              <span className="theme-check">
                <Icon name="check" />
              </span>
              <span className={`theme-thumb theme-thumb--${t.value}`}>
                <span className="tw-side" />
                <span className="tw-body" />
              </span>
              <span className="theme-name">{t.label}</span>
            </button>
          ))}
        </div>
        <p className="meta settings-note">跟随系统时取 Windows 的应用模式。切换不用重启，所有界面一起换。</p>
      </>
    );
  } else if (view === "agent") {
    body = (
      <>
        {agentCfg ? (
          <>
            <div className="set-card">
              <h3>模型配置</h3>
              <p>
                内置助手通过你配置的模型端点对话并调用本机工具。只有在这里保存配置并在助手页发送消息后才会向该端点发起请求；对话内容与工具结果会发送到该端点。联网搜索 / 网页读取与本机浏览器可在下方单独关闭。
              </p>
              <div className="set-form">
                <div className="set-field">
                  <span className="set-label">提供方</span>
                  <div id="agent-provider-seg">
                    <Segmented
                      label="模型提供方"
                      options={PROVIDERS}
                      value={agentProvider}
                      onChange={(next) => {
                        if (next === agentProvider) return;
                        setAgentProvider(next);
                        setAgentBase("");
                        setAgentModel("");
                        setAgentKey("");
                      }}
                    />
                  </div>
                </div>
                <div className="set-field">
                  <span className="set-label">常用预设</span>
                  <div className="preset-row" id="agent-presets">
                    {(agentCfg?.presets ?? []).map((preset) => (
                      <button
                        key={preset.id}
                        type="button"
                        className="btn btn--plain btn--sm preset-chip"
                        data-action={`agent-preset-${preset.id}`}
                        disabled={agentBusy !== ""}
                        onClick={() => {
                          if (agentProvider !== "openai") {
                            setAgentProvider("openai");
                            setAgentKey("");
                          }
                          setAgentBase(preset.base_url);
                          setAgentModel(preset.model);
                        }}
                      >
                        {preset.name}
                      </button>
                    ))}
                  </div>
                  <p className="meta set-hint">
                    点一下填入 Base URL 与示例模型名，都可改。Ollama 需本机已启动并拉取过模型；本地地址建议加入系统代理的绕过名单。
                  </p>
                </div>
                <label className="set-field">
                  <span className="set-label">Base URL</span>
                  <input
                    className="field"
                    id="agent-base-url"
                    value={agentBase}
                    onChange={(e) => setAgentBase(e.target.value)}
                    placeholder={`留空使用默认（${agentCfg.default_base_url}）`}
                    autoComplete="off"
                    spellCheck={false}
                  />
                </label>
                <label className="set-field">
                  <span className="set-label">模型</span>
                  <input
                    className="field"
                    id="agent-model"
                    value={agentModel}
                    onChange={(e) => setAgentModel(e.target.value)}
                    placeholder={`留空使用默认（${agentCfg.default_model}）`}
                    autoComplete="off"
                    spellCheck={false}
                  />
                </label>
                <label className="set-field">
                  <span className="set-label">API Key</span>
                  <input
                    className="field"
                    id="agent-api-key"
                    type="password"
                    value={agentKey}
                    onChange={(e) => setAgentKey(e.target.value)}
                    placeholder={
                      agentCfg.has_api_key
                        ? `已保存（${agentCfg.api_key_hint ?? "••••"}），留空保持不变`
                        : "输入 API Key"
                    }
                    autoComplete="off"
                    spellCheck={false}
                  />
                </label>
                <label className="set-field">
                  <span className="set-label">上下文窗口（tokens）</span>
                  <input
                    className="field"
                    id="agent-context-window"
                    value={agentCtx}
                    inputMode="numeric"
                    onChange={(e) => setAgentCtx(e.target.value)}
                    placeholder="留空 = 不设置（长对话不自动压缩）"
                    autoComplete="off"
                    spellCheck={false}
                  />
                </label>
                <p className="meta set-hint">
                  API Key 只保存在本机数据库，不写入备份，也不会回显明文。保存后可以点「测试连接」验证端点是否可用。
                </p>
              </div>
              <div className="actions">
                <button
                  type="button"
                  className="btn btn--primary"
                  data-action="agent-save"
                  disabled={agentBusy !== ""}
                  onClick={() => void saveAgent()}
                >
                  {agentBusy === "save" ? "保存中…" : "保存配置"}
                </button>
                <button
                  type="button"
                  className="btn"
                  data-action="agent-test"
                  disabled={agentBusy !== "" || !agentCfg.configured}
                  onClick={() => void testAgent()}
                >
                  {agentBusy === "test" ? "测试中…" : "测试连接"}
                </button>
                {agentCfg.has_api_key ? (
                  <button
                    type="button"
                    className="btn btn--plain btn--danger"
                    data-action="agent-clear-key"
                    disabled={agentBusy !== ""}
                    onClick={() => void clearAgentKey()}
                  >
                    清除已保存的 Key
                  </button>
                ) : null}
              </div>
              <p className="meta settings-note" data-field="agent-status">
                {agentCfg.configured
                  ? `当前状态：已配置（${providerLabel(agentCfg.provider)} · ${agentCfg.model}）`
                  : "当前状态：尚未配置（需要保存模型配置与 API Key）"}
              </p>
            </div>
            <div className="set-card" data-card="agent-tools">
              <h3>联网与浏览器</h3>
              <p>
                开启后，内置助手可以联网搜索、读取公开网页正文，并操作一个助手专用的本机浏览器。浏览器使用独立配置目录，不会读取你日常浏览器的标签页、书签与登录态；关闭后助手不再看到对应工具，已启动的助手浏览器会立即关闭。
              </p>
              <div className="set-form">
                <label className="update-auto">
                  <span className="cb-hit">
                    <input
                      type="checkbox"
                      className="cb"
                      data-field="web-enabled"
                      checked={agentCfg.web_enabled}
                      disabled={agentBusy !== ""}
                      onChange={(e) => void applyAgentTools(e.target.checked, agentCfg.browser_enabled)}
                    />
                  </span>
                  <span className="update-auto-copy">
                    <strong>联网搜索与网页读取</strong>
                    <span className="meta settings-note">
                      web_search（必应搜索摘要）与 web_fetch（读取公开网页正文）；联网请求跟随系统代理，不访问本机或内网地址。
                    </span>
                  </span>
                </label>
                <label className="update-auto">
                  <span className="cb-hit">
                    <input
                      type="checkbox"
                      className="cb"
                      data-field="browser-enabled"
                      checked={agentCfg.browser_enabled && !!agentCfg.browser_available}
                      disabled={agentBusy !== "" || !agentCfg.browser_available}
                      onChange={(e) => void applyAgentTools(agentCfg.web_enabled, e.target.checked)}
                    />
                  </span>
                  <span className="update-auto-copy">
                    <strong>本机浏览器操作</strong>
                    <span className="meta settings-note">
                      {agentCfg.browser_available
                        ? `browser_navigate / snapshot / click / type / scroll / close；已检测到 ${agentCfg.browser_available}。`
                        : "未检测到本机 Microsoft Edge 或 Google Chrome，浏览器工具暂不可用。"}
                    </span>
                  </span>
                </label>
              </div>
              <p className="meta settings-note" data-field="agent-tools-status">
                {`当前状态：${agentCfg.web_enabled ? "联网工具已开启" : "联网工具已关闭"} · ${
                  !agentCfg.browser_enabled
                    ? "浏览器工具已关闭"
                    : agentCfg.browser_available
                      ? "浏览器工具已开启"
                      : "浏览器工具已开启（未检测到浏览器）"
                }`}
              </p>
            </div>
            <div className="set-card">
              <h3>本地 MCP 接入</h3>
              <p>
                让本机其他 Agent / MCP 客户端通过本机回环地址读写时简。Agent 可直接创建、修改、完成任务与笔记；移入回收站、永久删除等高风险操作会在主窗口弹出确认卡片，拒绝或超时不执行。
              </p>
              <div className="set-form">
                <div className="set-field">
                  <span className="set-label">服务状态</span>
                  <div className="row-inline mcp-status" data-field="mcp-status">
                    <span className={agentCfg.mcp_running ? "status-dot is-on" : "status-dot"} aria-hidden="true" />
                    <span data-field="mcp-status-text">
                      {agentCfg.mcp_running
                        ? `运行中 · 127.0.0.1:${agentCfg.mcp_port}`
                        : agentCfg.mcp_enabled
                          ? "已启用但未运行（端口可能被占用）"
                          : "未启用"}
                    </span>
                  </div>
                </div>
                <label className="set-field set-field--port">
                  <span className="set-label">端口（1024-65535）</span>
                  <input
                    className="field"
                    id="mcp-port"
                    type="number"
                    min={1024}
                    max={65535}
                    value={agentPort}
                    onChange={(e) => setAgentPort(e.target.value)}
                  />
                </label>
                <div className="actions">
                  <button
                    type="button"
                    className={agentCfg.mcp_enabled ? "btn" : "btn btn--primary"}
                    data-action="mcp-toggle"
                    disabled={agentBusy !== ""}
                    onClick={() => void applyMcp(!agentCfg.mcp_enabled)}
                  >
                    {agentBusy === "mcp" ? "处理中…" : agentCfg.mcp_enabled ? "停用并关闭端口" : "启用本地 MCP"}
                  </button>
                  {agentCfg.mcp_enabled ? (
                    <button
                      type="button"
                      className="btn"
                      data-action="mcp-apply-port"
                      disabled={agentBusy !== ""}
                      onClick={() => void applyMcp(true)}
                    >
                      应用端口
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="btn btn--plain"
                    data-action="mcp-regen"
                    disabled={agentBusy !== ""}
                    onClick={() => void regenerateMcpToken()}
                  >
                    重置 Token
                  </button>
                </div>
              </div>
              <dl className="kv mcp-kv">
                <dt>本机端点</dt>
                <dd>
                  <div className="row-inline">
                    <span className="path" data-field="mcp-url">
                      {agentCfg.mcp_url}
                    </span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      data-action="mcp-copy-url"
                      onClick={() => void copyValue(agentCfg.mcp_url, "已复制本机端点")}
                    >
                      <Icon name="copy" small />
                      复制
                    </button>
                  </div>
                </dd>
                <dt>Bearer Token</dt>
                <dd>
                  <div className="row-inline">
                    <span className="path path--token" data-field="mcp-token">
                      {agentCfg.mcp_token || "（启用后生成）"}
                    </span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      data-action="mcp-copy-token"
                      disabled={!agentCfg.mcp_token}
                      onClick={() => void copyValue(agentCfg.mcp_token, "已复制 MCP Token")}
                    >
                      <Icon name="copy" small />
                      复制 Token
                    </button>
                  </div>
                </dd>
                <dt>stdio 启动命令</dt>
                <dd>
                  <div className="row-inline">
                    <span className="path" data-field="mcp-bridge-command">
                      {agentCfg.bridge_command}
                    </span>
                    <button
                      type="button"
                      className="btn btn--sm"
                      data-action="mcp-copy-bridge"
                      onClick={() => void copyValue(agentCfg.bridge_command, "已复制 stdio 启动命令")}
                    >
                      <Icon name="copy" small />
                      复制
                    </button>
                  </div>
                </dd>
              </dl>
              <div className="actions">
                <button
                  type="button"
                  className="btn btn--sm"
                  data-action="mcp-copy-config"
                  disabled={!agentCfg.bridge_exe}
                  onClick={() => void copyBridgeConfig()}
                >
                  复制 MCP 客户端配置（stdio）
                </button>
              </div>
              <p className="meta settings-note">
                仅监听本机 127.0.0.1，请求必须携带 Bearer Token；只把 Token 交给你信任的本机客户端。停用后端口立即关闭；修改设置无需重启应用。
              </p>
            </div>
          </>
        ) : (
          <div className="set-card">
            <p>正在读取助手设置…</p>
          </div>
        )}
      </>
    );
  } else {
    // 关于（2026-12-26 所有者定稿，ui-design S21）：品牌卡 + 版本号旁一个「检查更新」链接。
    // 自动检查固定开启（无开关，`updates_set_auto` 已删除）；检查结果以一行小字反馈，只在本页出现。
    const st = updateStatus;
    const busy = isUpdateBusy(st);
    body = (
      <>
        <div className="set-card">
          <div className="about-brand">
            <img className="about-logo about-logo-light" src="/brand/logo-light.png" alt="时简 Chronote" width={360} height={160} />
            <img className="about-logo about-logo-dark" src="/brand/logo-dark.png" alt="时简 Chronote" width={360} height={160} />
          </div>
          <dl className="kv about-kv">
            <dt>版本</dt>
            <dd>
              {info ? info.app_version : "…"}
              <button
                type="button"
                className="btn btn--plain btn--sm about-check"
                data-action="check-updates"
                disabled={busy}
                onClick={() => void checkUpdates()}
              >
                {st?.state === "checking" ? "检查中…" : "检查更新"}
              </button>
            </dd>
            <dt>数据</dt>
            <dd>数据保存在本机。除你在「助手」里主动配置的模型端点，以及开启后才会发起的联网搜索 / 网页读取外，应用不联网、不上传任务或笔记；本地 MCP 仅监听 127.0.0.1。</dd>
          </dl>
          {st && st.state !== "idle" ? (
            <p
              className={`meta settings-note about-update-line${st.state === "error" ? " is-error" : ""}`}
              data-field="update-status"
              data-state={st.state}
              role="status"
            >
              {updateStatusText(st)}
              {st.state === "error" ? (
                <button
                  type="button"
                  className="btn btn--plain btn--sm"
                  data-action="update-releases"
                  onClick={() => void openReleasesPage()}
                >
                  打开发布页面
                </button>
              ) : null}
            </p>
          ) : null}
          <p className="about-motto">记有所归，行有所序</p>
        </div>
      </>
    );
  }

  return (
    <>
      <Sprite />
      <div className="settings-shell">
        <WindowControls />
      <div className="settings-layout">
        <aside className="settings-side">
          <div className="titlebar" data-tauri-drag-region="deep">
            <span className="brand-name">设置</span>
          </div>
          <nav className="nav-list settings-nav" aria-label="设置分区">
            {NAV.map((entry) => {
              const active = view === entry.id;
              return (
                <button
                  key={entry.id}
                  type="button"
                  className={active ? "nav-item active" : "nav-item"}
                  data-value={entry.id}
                  aria-label={entry.label}
                  aria-current={active ? "page" : undefined}
                  onClick={() => setView(entry.id)}
                >
                  <span className="nav-tile">
                    <Glyph name={entry.glyph} />
                  </span>
                  <span className="nav-label">{entry.label}</span>
                </button>
              );
            })}
          </nav>
        </aside>
        <div className="settings-main">
          <header className="settings-toolbar" data-tauri-drag-region="deep">
            <h2 className="page-title" id="settings-title">{NAV.find((entry) => entry.id === view)?.label}</h2>
          </header>
          <main className="settings-body" id="settings-body" aria-labelledby="settings-title">
            <NoticeBar notice={notice} onClose={() => setNotice(null)} />
            {body}
          </main>
        </div>
      </div>
        {sheet || sheetOut ? (
          <div className="sheet-host">
            <SheetView
              model={(sheet ?? sheetOut) as SheetModel}
              closing={!sheet}
              onAction={(action) => void runSheetAction(action)}
              onScrim={closeSheet}
            />
          </div>
        ) : null}
        {shortcutsOpen ? <ShortcutsSheet onClose={() => setShortcutsOpen(false)} /> : null}
      </div>
    </>
  );
}
