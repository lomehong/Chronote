// 设置独立窗口（P-06，ui-design v0.3 §7.7）：侧栏四节（数据管理 / 回收站 / 外观 / 关于）+ 内容区。
// 与主窗口共用后端命令；主题经 theme-changed 广播即时同步，回收站恢复 / 永久删除经 workspace-changed 通知主窗口刷新。

import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  BackupCounts,
  SettingsInfo,
  SettingsOpenRequest,
  ThemePref,
  TrashNoteRow,
  TrashTaskRow,
  TrashView,
} from "../shared/contract.ts";
import { isShown } from "../shared/dom.ts";
import { fmtStamp, fmtStampFull } from "../shared/format.ts";
import { Icon, Glyph, Sprite } from "../shared/icons.tsx";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { Segmented } from "../shared/Segmented.tsx";
import { SheetView, type SheetModel } from "../shared/Sheet.tsx";
import { WindowControls } from "../app/WindowControls.tsx";
import { pickBackupOpenPath, pickBackupSavePath } from "./dialogs.ts";

type SettingsView = "data" | "trash" | "appearance" | "about";
type TrashKind = "task" | "note";

const NAV: { id: SettingsView; label: string; glyph: string }[] = [
  { id: "data", label: "数据管理", glyph: "data" },
  { id: "trash", label: "回收站", glyph: "trash" },
  { id: "appearance", label: "外观", glyph: "palette" },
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

function isView(v: unknown): v is SettingsView {
  return v === "data" || v === "trash" || v === "appearance" || v === "about";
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

  const sheetRef = useRef<SheetModel | null>(null);
  const sheetRestoreRef = useRef<HTMLElement | null>(null);
  const busyRef = useRef(false);
  const focusQueue = useRef<Array<{ fn: () => boolean | void; tries: number }>>([]);
  const viewRef = useRef(view);
  const trashKindRef = useRef(trashKind);
  viewRef.current = view;
  trashKindRef.current = trashKind;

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
    // 主窗口里移入回收站 / 恢复 / 永久删除也会改共享数据：回收站视图保持同步。
    track(
      listen("workspace-changed", () => {
        if (viewRef.current === "trash") void refreshTrash();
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

  // 切换分区时按需读取：回收站视图 / 数据管理（最近备份时间）/ 外观。
  useEffect(() => {
    setNotice(null);
    if (view === "trash") void refreshTrash();
    else if (view === "data" || view === "appearance") void refreshInfo();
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

  // ---------- 内容 ----------
  let body: ReactNode = null;
  if (view === "data") {
    body = (
      <>
        <h2 className="page-title" id="settings-title">
          数据管理
        </h2>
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
          <p>备份包含全部任务、笔记、关联与回收站，保存在你选择的位置。备份是手工操作，请妥善保管文件。</p>
          <div className="actions">
            <button type="button" className="btn btn--primary" data-action="backup" onClick={() => void startBackup()}>
              <Icon name="backup" small />
              完整备份…
            </button>
          </div>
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
      </>
    );
  } else if (view === "trash") {
    const rows: Array<TrashTaskRow | TrashNoteRow> =
      trashKind === "task" ? (trash?.tasks ?? []) : (trash?.notes ?? []);
    const what = trashKind === "task" ? "任务" : "笔记";
    body = (
      <>
        <h2 className="page-title" id="settings-title">
          回收站
        </h2>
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
        <h2 className="page-title" id="settings-title">
          外观
        </h2>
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
  } else {
    body = (
      <>
        <h2 className="page-title" id="settings-title">
          关于
        </h2>
        <div className="set-card">
          <div className="about-name">
            时简<span>Chronote</span>
          </div>
          <dl className="kv about-kv">
            <dt>版本</dt>
            <dd>{info ? `${info.app_version}（首版）` : "…"}</dd>
            <dt>数据</dt>
            <dd>数据保存在本机。本应用不联网，不上传任务、笔记或任何个人内容。</dd>
          </dl>
          <p className="about-motto">记有所归，行有所序</p>
        </div>
      </>
    );
  }

  return (
    <>
      <Sprite />
      <div className="settings-shell" data-tauri-drag-region>
        <WindowControls />
      <div className="settings-layout">
        <aside className="settings-side">
          <div className="titlebar" data-tauri-drag-region>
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
        <main className="settings-body" id="settings-body">
          <NoticeBar notice={notice} onClose={() => setNotice(null)} />
          {body}
        </main>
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
      </div>
    </>
  );
}
