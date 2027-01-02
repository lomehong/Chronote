// 应用外壳与状态编排（S1 任务与今日 + S2 计划 + S3 笔记 + S4 双向关联 + S5 回顾）。
// 不引入路由库与状态库；业务判定全部经 Rust 命令（投影 / 写命令），前端只保存：
// 页面、筛选条件、计划页视图与锚点、快照、最近一次投影、详情编辑缓冲、内联新建行、
// 笔记编辑会话（草稿 + 保存状态机）与覆盖层状态。

import { useEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  AgentConfirmation,
  Note,
  NoteLinksView,
  NoteRevisionSummary,
  NoteSearchHit,
  NoteSummary,
  NotebookSummary,
  NotesView,
  PlanDay,
  PlanWeek,
  ReviewView,
  StartupStatus,
  TagSummary,
  Task,
  TaskLinksView,
  TaskQuery,
  TaskRow,
  TasksView,
  TodayView,
  TrayAction,
  UpdateStatus,
  Workspace,
} from "../shared/contract.ts";
import { isShown, setCaretEnd } from "../shared/dom.ts";
import { CommandPalette } from "../palette/CommandPalette.tsx";
import type { PaletteItem } from "../palette/paletteLogic.ts";
import {
  FloatLayer,
  type FloatState,
  type LinkCandidate,
  type MenuItem,
  type MenuPoint,
  type StructureCandidate,
} from "../shared/FloatLayer.tsx";
import { addDays, fmtMD, fmtMDW, localDateOf, relDay, weekStart, weekday } from "../shared/format.ts";
import { pickSavePath } from "../shared/fileDialogs.ts";
import { MARKDOWN_FILTERS, markdownFileName } from "../shared/markdownExport.ts";
import { Sprite } from "../shared/icons.tsx";
import { AgentPage } from "../agent/AgentPage.tsx";
import { isLinked, matchesTitle } from "../shared/links.ts";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import type { Notice } from "../shared/NoticeBar.tsx";
import { SheetView, type SheetModel } from "../shared/Sheet.tsx";
import { ShortcutsSheet } from "../shared/ShortcutsSheet.tsx";
import { UpdateToast } from "../shared/UpdateToast.tsx";
import { type ShortcutAction } from "../shared/keymap.ts";
import { handleGlobalKey } from "./globalKeys.ts";

/** 稳定的空数组：让 useMemo 依赖在快照没带结构时保持不变。 */
const EMPTY_NOTEBOOKS: NotebookSummary[] = [];
const EMPTY_TAGS: TagSummary[] = [];
const EMPTY_TAG_NAMES: string[] = [];
import { EMPTY_NOTE_SESSION, NotesPage, type NoteSessionView } from "../notes/NotesPage.tsx";
import { NoteHistoryBody, type NoteHistorySelection } from "../notes/NoteHistory.tsx";
import { isNoteLinkHref, parseNoteLinkHref, type NoteLinkRef } from "../shared/noteLinks.ts";
import type { NoteTitleCandidate } from "../agent/noteRefLinks.ts";
import { TagManagerBody } from "../notes/TagManager.tsx";
import { ManageSearchesBody, SaveSearchBody } from "../notes/SavedSearches.tsx";
import { locateInPreview, type PreviewLocate } from "../notes/locateInPreview.ts";
import {
  NO_DATE_FILTER,
  dateFilterLabel,
  filterNotes,
  noteInScope,
  notebookNameOf,
  scopeLabel,
  type NoteDateFilter,
  type NoteScope,
} from "../notes/noteFilter.ts";
import {
  describeSavedSearch,
  newSavedSearchId,
  parseSavedSearches,
  serializeSavedSearches,
  type SavedSearch,
  type SavedSearchState,
} from "../notes/savedSearches.ts";
import { displayTitle, limitMessage, type NoteSaveState } from "../notes/autosave.ts";
import { reuseNoteRows } from "../notes/listRows.ts";
import { patchStructureCounts, recountStructure } from "../notes/noteSummaryPatch.ts";
import { NoteSearchScheduler } from "../notes/searchScheduler.ts";
import {
  noteListMenuItems,
  notebookMenuItems,
  noteMenuItems,
  railMenuItems,
  savedSearchMenuItems,
  tagMenuItems,
} from "../notes/contextMenu.ts";
import { useStableCallback } from "../shared/useStableCallback.ts";
import { PlanPage, type PlanViewMode } from "../plan/PlanPage.tsx";
import { TaskDetail } from "../tasks/TaskDetail.tsx";
import { TasksPage } from "../tasks/TasksPage.tsx";
import { parseQuickDate } from "../tasks/quickDate.ts";
import type { TasksQrow } from "../tasks/TasksPage.tsx";
import { TodayPage } from "../today/TodayPage.tsx";
import { ReviewPage } from "../review/ReviewPage.tsx";
import { reviewRange, type ReviewRangeMode } from "../review/range.ts";
import { RecoveryWizard } from "../recovery/RecoveryWizard.tsx";
import { Sidebar, type PageId } from "./Sidebar.tsx";
import { parseTrayAction } from "./trayActions.ts";
import { buildPaletteCommands } from "./paletteCommands.ts";
import { WindowControls } from "./WindowControls.tsx";

interface Qrow {
  text: string;
  date: string | null;
  err: string;
}

interface DetailState {
  id: string;
  draftTitle: string;
  draftDescription: string;
  errors: { title?: string; description?: string };
}

type FocusSpec =
  | { kind: "menu"; id: string }
  | { kind: "detailPick" }
  | { kind: "reviewAction"; id: string }
  | { kind: "none" };

const DEFAULT_FILTER: TaskQuery = { status: "todo", unscheduled: false, search: "" };

const EMPTY_QROW: Qrow = { text: "", date: null, err: "" };

export function App() {
  const [page, setPage] = useState<PageId>("today");
  const [snapshot, setSnapshot] = useState<Workspace | null>(null);
  const [todayView, setTodayView] = useState<TodayView | null>(null);
  const [tasksView, setTasksView] = useState<TasksView | null>(null);
  const [filter, setFilter] = useState<TaskQuery>(DEFAULT_FILTER);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [detail, setDetail] = useState<DetailState | null>(null);
  const [collapsedDone, setCollapsedDone] = useState(true);
  const [qrowToday, setQrowToday] = useState<Qrow>(EMPTY_QROW);
  const [qrowTasks, setQrowTasks] = useState<TasksQrow>({ open: false, text: "", date: null, dateCleared: false, err: "" });
  const [qrowPlan, setQrowPlan] = useState<{ text: string; err: string }>({ text: "", err: "" });
  const [planView, setPlanView] = useState<PlanViewMode>("week");
  const [planAnchor, setPlanAnchor] = useState("");
  const [planDay, setPlanDay] = useState<PlanDay | null>(null);
  const [planWeek, setPlanWeek] = useState<PlanWeek | null>(null);
  const [reviewRangeMode, setReviewRangeMode] = useState<ReviewRangeMode>("recent7");
  const [reviewAnchor, setReviewAnchor] = useState("");
  const [reviewView, setReviewView] = useState<ReviewView | null>(null);
  const [notesView, setNotesView] = useState<NotesView | null>(null);
  const [notesQuery, setNotesQuery] = useState("");
  const [noteHits, setNoteHits] = useState<NoteSearchHit[] | null>(null);
  const [noteSession, setNoteSession] = useState<NoteSessionView>(EMPTY_NOTE_SESSION);
  // 笔记本与标签（§31）：侧栏开关与当前范围；renamingNotebookId 由 more 菜单置位、侧栏就地输入。
  const [railOpen, setRailOpen] = useState(
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? !window.matchMedia("(max-width: 1099px)").matches
      : true,
  );
  const [activeNotebookId, setActiveNotebookId] = useState<string | null>(null);
  const [activeTagId, setActiveTagId] = useState<string | null>(null);
  // §33：日期筛选（纯客户端）与已保存的搜索（meta.saved_searches 的 JSON 数组）
  const [dateFilter, setDateFilter] = useState<NoteDateFilter>(NO_DATE_FILTER);
  const [savedSearches, setSavedSearches] = useState<SavedSearch[]>([]);
  // 笔记本栏宽度记忆（§34）：启动从 settings 读，拖宽结束时由 NotesPage 提交回来一起写 meta。
  const [railWidthSaved, setRailWidthSaved] = useState(190);
  const [renamingNotebookId, setRenamingNotebookId] = useState<string | null>(null);
  const structurePickRef = useRef<{ pick: "notebook" | "tag"; noteId: string } | null>(null);
  // 来源返回：从任务进入笔记时记下来源任务与笔记；搜索暂存串（S4）。
  const [noteOrigin, setNoteOrigin] = useState<{ taskId: string; noteId: string } | null>(null);
  // 关联区投影（口径在 core 的 view_task_links / view_note_links）；带对象 id 防止切换瞬间串数据。
  const [noteLinks, setNoteLinks] = useState<{ noteId: string; view: NoteLinksView } | null>(null);
  const [taskLinks, setTaskLinks] = useState<{ taskId: string; view: TaskLinksView } | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  // 启动状态：数据无法打开时进入恢复向导（null = 尚未读取）。
  const [startup, setStartup] = useState<StartupStatus | null>(null);
  const [sheet, setSheet] = useState<SheetModel | null>(null);
  const [sheetOut, setSheetOut] = useState<SheetModel | null>(null);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  /** 打开命令面板之前焦点在哪：面板收起时还回去 */
  const paletteRestoreRef = useRef<HTMLElement | null>(null);
  const [agentConfirms, setAgentConfirms] = useState<AgentConfirmation[]>([]);
  const agentConfirmsRef = useRef<AgentConfirmation[]>([]);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus | null>(null);
  const [updateDismissed, setUpdateDismissed] = useState(false);
  const [float, setFloat] = useState<FloatState | null>(null);

  // ---------- 最新值引用（给一次性注册的全局事件监听用） ----------
  const snapshotRef = useRef(snapshot);
  const todayRef = useRef(todayView);
  const pageRef = useRef(page);
  const filterRef = useRef(filter);
  const detailRef = useRef(detail);
  const sheetRef = useRef(sheet);
  const floatRef = useRef(float);
  const qrowTodayRef = useRef(qrowToday);
  const qrowTasksRef = useRef(qrowTasks);
  const qrowPlanRef = useRef(qrowPlan);
  const planViewRef = useRef(planView);
  const planAnchorRef = useRef(planAnchor);
  const reviewRangeRef = useRef<ReviewRangeMode>("recent7");
  const reviewAnchorRef = useRef("");
  const reviewSeqRef = useRef(0);
  // 笔记会话以 ref 为同步真相（保存状态机在 await 之间读写），同时镜像到 state 供渲染。
  const noteRef = useRef<NoteSessionView>(EMPTY_NOTE_SESSION);
  const notesQueryRef = useRef("");
  const savedSearchesRef = useRef<SavedSearch[]>([]);
  const notesComposingRef = useRef(false);
  const runNotesSearchRef = useRef<(query: string) => Promise<void>>(async () => {});
  const notesSearchSchedulerRef = useRef<NoteSearchScheduler | null>(null);
  const noteTimerRef = useRef<number | null>(null);
  const noteVerRef = useRef(0);
  const noteLoadSeqRef = useRef(0);
  const noteSaveChainRef = useRef<Promise<void> | null>(null);
  const notesSeqRef = useRef(0);
  const noteBusyRef = useRef(false);
  const noteOriginRef = useRef<{ taskId: string; noteId: string } | null>(null);
  const noteHistoryRef = useRef<NoteHistorySelection | null>(null);
  const noteStashRef = useRef("");
  const linkPickerSeqRef = useRef(0);
  const linkCandidatesRef = useRef<Array<{ id: string; title: string; meta: string }>>([]);
  const linkBusyRef = useRef(false);
  const detailTriggerRef = useRef<string | null>(null);
  const sheetRestoreRef = useRef<HTMLElement | null>(null);
  const pendingIds = useRef<Set<string>>(new Set());
  const submittingRef = useRef(false);
  const popBusyRef = useRef(false);
  const tasksSeqRef = useRef(0);
  const planSeqRef = useRef(0);
  const schedSeqRef = useRef(0);
  const loadedRef = useRef(false);
  const focusQueue = useRef<Array<{ fn: () => boolean | void; tries: number }>>([]);
  const pendingFlushRef = useRef<number | null>(null);
  const startupRef = useRef<StartupStatus | null>(null);
  // 「关闭主窗口时收进托盘」：启动时从设置读取（读取前按默认开），设置窗口改动后经 tray-close-changed 同步。
  const closeToTrayRef = useRef(true);
  const handlersRef = useRef<{
    keydown: (e: KeyboardEvent) => void;
    onCloseRequested: (event: { preventDefault(): void }) => void;
    workspaceChanged: () => void;
    flushRequest: (id: number) => void;
    restored: () => void;
    confirmation: (info: AgentConfirmation) => void;
    confirmationClosed: (id: string) => void;
    trayAction: (action: TrayAction) => void;
  }>({
    keydown: () => {},
    onCloseRequested: () => {},
    workspaceChanged: () => {},
    flushRequest: () => {},
    restored: () => {},
    confirmation: () => {},
    confirmationClosed: () => {},
    trayAction: () => {},
  });

  const detailTask =
    detail && snapshot
      ? (snapshot.tasks.find((t) => t.id === detail.id && t.deleted_at === null) ?? null)
      : null;
  const detailDirty =
    !!detail &&
    !!detailTask &&
    (detail.draftTitle !== detailTask.title || detail.draftDescription !== detailTask.description);
  const detailLinkId = detail && detailTask ? detail.id : null;

  snapshotRef.current = snapshot;
  todayRef.current = todayView;
  pageRef.current = page;
  filterRef.current = filter;
  detailRef.current = detail;
  sheetRef.current = sheet;
  floatRef.current = float;
  agentConfirmsRef.current = agentConfirms;
  qrowTodayRef.current = qrowToday;
  qrowTasksRef.current = qrowTasks;
  qrowPlanRef.current = qrowPlan;
  planViewRef.current = planView;
  planAnchorRef.current = planAnchor;
  reviewRangeRef.current = reviewRangeMode;
  reviewAnchorRef.current = reviewAnchor;
  noteOriginRef.current = noteOrigin;
  const detailDirtyRef = useRef(detailDirty);
  detailDirtyRef.current = detailDirty;

  // 渲染提交后执行排队的焦点动作（聚焦新挂载的行、输入框、按钮）。
  // 异步流程里排队的动作可能被较早的一次提交提前消费（那时目标 DOM 还没挂载）：
  // 回调返回 false 表示「目标还没出现」，保留到下一次提交再试（最多重试 12 次）。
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

  // ---------- 小工具 ----------
  const focusSoon = (fn: () => boolean | void): void => {
    focusQueue.current.push({ fn, tries: 0 });
  };

  const focusFirst = (selector: string): boolean => {
    const el = document.querySelector<HTMLElement>(selector);
    if (el && isShown(el)) {
      el.focus();
      return true;
    }
    return false;
  };

  const focusQrow = (): void => {
    const el = document.querySelector<HTMLInputElement>(".page [data-qrow-input]");
    if (el) {
      el.focus();
      setCaretEnd(el);
    }
  };

  const showError = (title: string, message: string): void => {
    setNotice({ kind: "error", title, body: message });
  };

  // Agent 高风险操作确认卡片（内置助手与本地 MCP 共用；允许 / 拒绝都会唤醒后端等待线程）。
  const answerAgentConfirm = async (id: string, approved: boolean): Promise<void> => {
    setAgentConfirms((prev) => prev.filter((item) => item.id !== id));
    try {
      await ipc.agentResolveConfirmation(id, approved);
    } catch (e) {
      const err = toIpcError(e);
      if (err.code !== "not_found") showError("无法回应确认", err.message);
    }
  };

  const taskById = (id: string | null | undefined): Task | null => {
    if (!id) return null;
    return snapshotRef.current?.tasks.find((t) => t.id === id && t.deleted_at === null) ?? null;
  };

  const applyTask = (task: Task): void => {
    const prev = snapshotRef.current;
    if (!prev) return;
    const exists = prev.tasks.some((t) => t.id === task.id);
    const tasks = exists ? prev.tasks.map((t) => (t.id === task.id ? task : t)) : [...prev.tasks, task];
    const next = { ...prev, tasks };
    snapshotRef.current = next;
    setSnapshot(next);
  };

  /** 关联类写命令提交后重新读取全量快照（任务 / 笔记摘要 / 关联）；同步更新 ref 供后续流程立即使用。 */
  const refreshSnapshot = async (): Promise<void> => {
    const ws = await ipc.workspaceSnapshot();
    snapshotRef.current = ws;
    setSnapshot(ws);
  };

  // ---------- 面板（sheet） ----------
  const closeSheet = (): void => {
    const current = sheetRef.current;
    // 面板被 Esc / 遮罩意外关闭时，若正等待主窗口回应设置窗口的保存请求，按取消处理。
    const pendingFlush = pendingFlushRef.current;
    pendingFlushRef.current = null;
    if (pendingFlush !== null) {
      void ipc.flushRespond(pendingFlush, false).catch(() => {});
    }
    const restore = sheetRestoreRef.current;
    sheetRestoreRef.current = null;
    sheetRef.current = null;
    noteHistoryRef.current = null;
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
        if (focusFirst(".page .row-title")) return;
        focusQrow();
      });
    }
  };

  const openSheet = (model: SheetModel): void => {
    closeFloat(false);
    const active = document.activeElement;
    sheetRestoreRef.current = active instanceof HTMLElement ? active : null;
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
      showError("操作失败", toIpcError(e).message);
    }
    if (!keep && sheetRef.current === model) closeSheet();
  };

  // ---------- 弹出层（菜单 / 日历） ----------
  const closeFloat = (restore = true): void => {
    const current = floatRef.current;
    if (!current) {
      setFloat(null);
      return;
    }
    floatRef.current = null;
    setFloat(null);
    if (!restore) return;
    focusSoon(() => {
      const anchor = current.anchor;
      if (anchor && anchor.isConnected && isShown(anchor)) {
        anchor.focus();
        return;
      }
      if (focusFirst(".page .row-title")) return;
      if (focusFirst(".page .plan-task-title")) return;
      if (focusFirst('.page [data-action="plan-schedule"]')) return;
      focusQrow();
    });
  };

  const openCalendar = (
    anchor: HTMLElement,
    selected: string | null,
    onPick: (iso: string) => void,
  ): void => {
    const today = todayRef.current?.date ?? "";
    if (!today) return;
    setFloat({
      kind: "calendar",
      anchor,
      selected,
      today,
      onPick: (iso) => {
        closeFloat(false);
        onPick(iso);
      },
      onClose: (restore) => closeFloat(restore),
    });
  };

  const rowAnchorFor = (id: string): HTMLElement | null => {
    const menuBtn = document.querySelector<HTMLElement>(`.page [data-menu-id="${id}"]`);
    if (menuBtn && isShown(menuBtn)) return menuBtn;
    const titleBtn = document.querySelector<HTMLElement>(`.page [data-open-id="${id}"]`);
    return titleBtn && isShown(titleBtn) ? titleBtn : null;
  };

  // ---------- 投影读取与刷新 ----------
  const refreshTasks = async (query: TaskQuery): Promise<void> => {
    const seq = ++tasksSeqRef.current;
    try {
      const view = await ipc.viewTasks(query);
      if (seq === tasksSeqRef.current) setTasksView(view);
    } catch (e) {
      if (seq === tasksSeqRef.current) showError("读取任务失败", toIpcError(e).message);
    }
  };

  /** 计划页投影：日 / 周由后端投影决定范围与排序；用序号丢弃过期响应。 */
  const refreshPlan = async (view: PlanViewMode, anchor: string): Promise<void> => {
    if (!anchor) return;
    const seq = ++planSeqRef.current;
    try {
      if (view === "day") {
        const value = await ipc.viewPlanDay(anchor);
        if (seq === planSeqRef.current) setPlanDay(value);
      } else {
        const value = await ipc.viewPlanWeek(anchor);
        if (seq === planSeqRef.current) setPlanWeek(value);
      }
    } catch (e) {
      if (seq === planSeqRef.current) showError("读取计划失败", toIpcError(e).message);
    }
  };

  /** 回顾投影：范围（from / to）由模式与锚点决定，列表与数字口径在后端。用序号丢弃过期响应。 */
  const refreshReview = async (mode: ReviewRangeMode, anchor: string): Promise<void> => {
    const today = todayRef.current?.date || "";
    if (!today) return;
    const { from, to } = reviewRange(mode, anchor || today, today);
    const seq = ++reviewSeqRef.current;
    try {
      const view = await ipc.viewReview(from, to);
      if (seq === reviewSeqRef.current) setReviewView(view);
    } catch (e) {
      if (seq === reviewSeqRef.current) showError("读取回顾失败", toIpcError(e).message);
    }
  };

  const refreshViews = async (): Promise<void> => {
    try {
      const tv = await ipc.viewToday();
      setTodayView(tv);
      // 任务页投影可能有一万行：只在当前就在任务页时重新请求（切回任务页时 applySwitch 会刷新）。
      if (pageRef.current === "tasks") await refreshTasks(filterRef.current);
      if (pageRef.current === "plan") {
        const anchor = planAnchorRef.current || tv.date;
        await refreshPlan(planViewRef.current, anchor);
      }
      if (pageRef.current === "review") {
        await refreshReview(reviewRangeRef.current, reviewAnchorRef.current || tv.date);
      }
    } catch (e) {
      showError("刷新列表失败", toIpcError(e).message);
    }
  };

  const retryLoad = (): void => {
    setLoadError(null);
    setReloadKey((k) => k + 1);
  };

  // ---------- 写操作：完成 / 重开 ----------
  const doToggleRow = async (id: string, done: boolean): Promise<void> => {
    if (pendingIds.current.has(id)) return;
    pendingIds.current.add(id);
    const all = Array.from(document.querySelectorAll<HTMLElement>(".page [data-toggle-id]")).filter((el) =>
      isShown(el),
    );
    const index = all.findIndex((el) => el.getAttribute("data-toggle-id") === id);
    const nextId = index >= 0 ? all[index + 1]?.getAttribute("data-toggle-id") ?? null : null;
    const prevId = index > 0 ? all[index - 1]?.getAttribute("data-toggle-id") ?? null : null;
    try {
      const task = await ipc.taskSetStatus(id, done);
      applyTask(task);
      await refreshViews();
      focusSoon(() => {
        if (focusFirst(`.page [data-toggle-id="${id}"]`)) return;
        if (nextId && focusFirst(`.page [data-toggle-id="${nextId}"]`)) return;
        if (prevId && focusFirst(`.page [data-toggle-id="${prevId}"]`)) return;
        if (focusFirst(".page [data-toggle-id]")) return;
        focusQrow();
      });
    } catch (e) {
      showError(done ? "完成失败" : "重新打开失败", toIpcError(e).message);
      focusSoon(() => {
        focusFirst(`.page [data-toggle-id="${id}"]`);
      });
    } finally {
      pendingIds.current.delete(id);
    }
  };

  // ---------- 写操作：改期 / 取消安排 ----------
  const applyFocusSpec = (spec: FocusSpec): void => {
    if (spec.kind === "reviewAction") {
      const id = spec.id;
      focusSoon(() => {
        if (focusFirst(`.page [data-action="reschedule"][data-id="${id}"]`)) return;
        if (focusFirst('.page [data-action="reschedule"]')) return;
        if (focusFirst(".page .row-title")) return;
        if (focusFirst("#review-today-btn")) return;
      });
      return;
    }
    if (spec.kind === "detailPick") {
      focusSoon(() => {
        focusFirst(".detail [data-detail-date-pick]");
      });
      return;
    }
    if (spec.kind === "menu") {
      const id = spec.id;
      focusSoon(() => {
        if (focusFirst(`.page [data-menu-id="${id}"]`)) return;
        if (focusFirst(`.page [data-open-id="${id}"]`)) return;
        if (focusFirst(".page .row-title")) return;
        if (focusFirst(".page .plan-task-title")) return;
        if (focusFirst('.page [data-action="plan-add"], .page [data-action="plan-schedule"]')) return;
        focusQrow();
      });
    }
  };

  const doSetDate = async (
    id: string,
    date: string | null,
    focusSpec: FocusSpec,
    /** 成功提示的替代文案（例如回顾页的「安排到今天」不说「改期」） */
    successTitle?: string,
  ): Promise<void> => {
    const before = taskById(id);
    if (!before) return;
    if ((before.planned_date ?? null) === date) {
      setNotice({ kind: "info", title: "日期没有变化" });
      applyFocusSpec(focusSpec);
      return;
    }
    const title = before.title;
    try {
      const task = await ipc.taskSetDate(id, date);
      applyTask(task);
      await refreshViews();
      setNotice({
        kind: "info",
        title:
          successTitle ??
          (date ? `已改期到 ${fmtMD(date)}（${weekday(date)}）` : `已取消安排「${title}」的日期`),
      });
    } catch (e) {
      showError("改期失败", toIpcError(e).message);
    }
    applyFocusSpec(focusSpec);
  };

  // ---------- 写操作：新建（内联新建行） ----------
  const submitQuickAdd = async (where: "today" | "tasks" | "plan"): Promise<void> => {
    if (submittingRef.current) return;
    const q =
      where === "today" ? qrowTodayRef.current : where === "tasks" ? qrowTasksRef.current : qrowPlanRef.current;
    const rawText = q.text;
    const todayIso = todayRef.current?.date ?? "";
    const parsed =
      where === "tasks" && !qrowTasksRef.current.dateCleared ? parseQuickDate(rawText, todayIso) : null;
    const text = parsed ? parsed.title : rawText;
    const planned =
      where === "today"
        ? (todayIso || null)
        : where === "plan"
          ? (planAnchorRef.current || todayIso || null)
          : (qrowTasksRef.current.date ?? parsed?.date ?? null);
    submittingRef.current = true;
    try {
      const task = await ipc.taskCreate({ title: text, description: "", planned_date: planned });
      applyTask(task);
      await refreshViews();
      if (where === "today") {
        setQrowToday((prev) => ({ text: prev.text === text ? "" : prev.text, date: null, err: "" }));
      } else if (where === "tasks") {
        setQrowTasks((prev) => ({
          ...prev,
          text: prev.text === rawText ? "" : prev.text,
          date: prev.text === rawText ? null : prev.date,
          dateCleared: prev.text === rawText ? false : prev.dateCleared,
          err: "",
        }));
      } else {
        setQrowPlan((prev) => ({ text: prev.text === text ? "" : prev.text, err: "" }));
      }
      setNotice({
        kind: "info",
        title: `已创建「${task.title}」`,
        body: task.planned_date ? `计划日期为 ${fmtMD(task.planned_date)}` : "尚未安排日期",
      });
      focusSoon(focusQrow);
    } catch (e) {
      const err = toIpcError(e);
      if (err.code === "validation" && err.field === "title") {
        if (where === "today") setQrowToday((prev) => ({ ...prev, err: err.message }));
        else if (where === "tasks") setQrowTasks((prev) => ({ ...prev, err: err.message }));
        else setQrowPlan((prev) => ({ ...prev, err: err.message }));
        focusSoon(() => {
          const el = document.querySelector<HTMLInputElement>(".page [data-qrow-input]");
          el?.focus();
          setCaretEnd(el);
        });
      } else {
        showError("创建任务失败", err.message);
      }
    } finally {
      submittingRef.current = false;
    }
  };

  // ---------- 计划页：视图 / 日期切换、按日新建、安排已有任务 ----------
  const applyPlanAnchor = (iso: string): void => {
    planAnchorRef.current = iso;
    setPlanAnchor(iso);
    void refreshPlan(planViewRef.current, iso);
  };

  const changePlanView = (next: PlanViewMode): void => {
    planViewRef.current = next;
    setPlanView(next);
    const anchor = planAnchorRef.current || todayRef.current?.date || "";
    if (!anchor) return;
    if (!planAnchorRef.current) {
      planAnchorRef.current = anchor;
      setPlanAnchor(anchor);
    }
    void refreshPlan(next, anchor);
  };

  const planShift = (days: number): void => {
    const anchor = planAnchorRef.current || todayRef.current?.date || "";
    if (anchor) applyPlanAnchor(addDays(anchor, days));
  };

  const planToday = (): void => {
    const today = todayRef.current?.date ?? "";
    if (today) applyPlanAnchor(today);
  };

  const planPickDate = (anchorEl: HTMLElement): void => {
    const current = planAnchorRef.current || todayRef.current?.date || "";
    openCalendar(anchorEl, current, (iso) => {
      applyPlanAnchor(iso);
      focusSoon(() => {
        focusFirst("#plan-label-btn");
      });
    });
  };

  /** 周视图日格「+」：新建任务表单浮层（日期钉在该日，AC-09）。 */
  const openPlanNewTask = (date: string, anchorEl: HTMLElement): void => {
    closeFloat(false);
    const next: FloatState = {
      kind: "newTask",
      anchor: anchorEl,
      date,
      text: "",
      error: "",
      onText: (text) => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "newTask") return;
        const updated: FloatState = { ...cur, text, error: "" };
        floatRef.current = updated;
        setFloat(updated);
      },
      onSubmit: async () => {
        if (popBusyRef.current) return;
        const cur = floatRef.current;
        if (!cur || cur.kind !== "newTask") return;
        popBusyRef.current = true;
        try {
          const task = await ipc.taskCreate({ title: cur.text, description: "", planned_date: cur.date });
          applyTask(task);
          const target = cur.date;
          closeFloat(false);
          await refreshViews();
          setNotice({
            kind: "info",
            title: `已创建「${task.title}」`,
            body: `计划日期为 ${fmtMD(target)}`,
          });
          focusSoon(() => {
            if (focusFirst(`.page [data-action="plan-add"][data-date="${target}"]`)) return;
            if (focusFirst(".page .plan-task-title")) return;
            focusFirst('.page [data-action="plan-schedule"]');
          });
        } catch (e) {
          const err = toIpcError(e);
          const latest = floatRef.current;
          if (latest && latest.kind === "newTask") {
            const updated: FloatState = { ...latest, error: err.message };
            floatRef.current = updated;
            setFloat(updated);
            focusSoon(() => {
              const el = document.querySelector<HTMLInputElement>(".float #pop-title");
              el?.focus();
              setCaretEnd(el);
            });
          } else {
            showError("创建任务失败", err.message);
          }
        } finally {
          popBusyRef.current = false;
        }
      },
      onClose: (restore) => closeFloat(restore),
    };
    floatRef.current = next;
    setFloat(next);
  };

  /** 安排已有任务：候选为「未安排且未完成」任务（经 view_tasks 投影，口径与排序由后端决定）。 */
  const loadScheduleRows = async (query: string): Promise<void> => {
    const seq = ++schedSeqRef.current;
    try {
      const view = await ipc.viewTasks({ status: "todo", unscheduled: true, search: query });
      if (seq !== schedSeqRef.current) return;
      const cur = floatRef.current;
      if (cur && cur.kind === "schedule") {
        const updated: FloatState = { ...cur, rows: view.rows };
        floatRef.current = updated;
        setFloat(updated);
      }
    } catch (e) {
      if (seq === schedSeqRef.current) showError("读取未安排任务失败", toIpcError(e).message);
    }
  };

  const doSchedule = async (row: TaskRow, target: string): Promise<void> => {
    if (pendingIds.current.has(row.id)) return;
    pendingIds.current.add(row.id);
    const anchor = floatRef.current?.anchor ?? null;
    try {
      const task = await ipc.taskSetDate(row.id, target);
      applyTask(task);
      closeFloat(false);
      await refreshViews();
      setNotice({ kind: "info", title: `已把「${task.title}」安排到 ${fmtMDW(target)}` });
      focusSoon(() => {
        if (anchor && anchor.isConnected && isShown(anchor)) {
          anchor.focus();
          return;
        }
        if (focusFirst(".page .row-title")) return;
        if (focusFirst(".page .plan-task-title")) return;
        if (focusFirst('.page [data-action="plan-schedule"]')) return;
        focusQrow();
      });
    } catch (e) {
      showError("安排失败", toIpcError(e).message);
    } finally {
      pendingIds.current.delete(row.id);
    }
  };

  const openScheduleTargetCalendar = (chip: HTMLElement): void => {
    const cur = floatRef.current;
    if (!cur || cur.kind !== "schedule") return;
    const saved = cur;
    // 选择器切到日历后芯片会随选择器卸载：日历改挂在选择器原本的触发点上（仍连接）。
    const anchor = saved.anchor.isConnected ? saved.anchor : chip;
    openCalendar(anchor, cur.target, (iso) => {
      const updated: FloatState = { ...saved, target: iso, rows: saved.rows };
      floatRef.current = updated;
      setFloat(updated);
      focusSoon(() => {
        if (focusFirst('.float [data-action="sched-date"]')) return;
        focusFirst("#sched-q");
      });
    });
  };

  const openSchedulePicker = (target: string | null, anchorEl: HTMLElement): void => {
    closeFloat(false);
    const today = todayRef.current?.date ?? "";
    // 从某一天进入 → 直接安排到该日；从工具栏进入 → 目标默认为今天，可在选择器内改日期。
    const targetDate = target ?? today;
    if (!targetDate) return;
    const next: FloatState = {
      kind: "schedule",
      anchor: anchorEl,
      target: targetDate,
      targetFixed: target !== null,
      today,
      query: "",
      rows: null,
      onQueryChange: (query) => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "schedule") return;
        const cleared = query === "" && cur.query !== "";
        const updated: FloatState = { ...cur, query };
        floatRef.current = updated;
        setFloat(updated);
        void loadScheduleRows(query);
        if (cleared) {
          focusSoon(() => {
            focusFirst("#sched-q");
          });
        }
      },
      onPick: (row) => {
        const cur = floatRef.current;
        if (cur && cur.kind === "schedule") void doSchedule(row, cur.target);
      },
      onChangeTarget: (chip) => openScheduleTargetCalendar(chip),
      onClose: (restore) => closeFloat(restore),
    };
    schedSeqRef.current++;
    floatRef.current = next;
    setFloat(next);
    void loadScheduleRows("");
  };

  // ---------- 回顾页（P-05，S5）：范围切换、改期 / 取消安排、打开任务 / 笔记 ----------
  const changeReviewRange = (mode: ReviewRangeMode): void => {
    reviewRangeRef.current = mode;
    setReviewRangeMode(mode);
    const anchor = reviewAnchorRef.current || todayRef.current?.date || "";
    if (anchor && anchor !== reviewAnchorRef.current) {
      reviewAnchorRef.current = anchor;
      setReviewAnchor(anchor);
    }
    void refreshReview(mode, anchor);
  };

  const reviewShift = (days: number): void => {
    const base = reviewAnchorRef.current || todayRef.current?.date || "";
    if (!base) return;
    const anchor = addDays(base, days);
    reviewAnchorRef.current = anchor;
    setReviewAnchor(anchor);
    void refreshReview(reviewRangeRef.current, anchor);
  };

  const reviewReset = (): void => {
    const today = todayRef.current?.date || "";
    if (!today) return;
    reviewAnchorRef.current = today;
    setReviewAnchor(today);
    void refreshReview(reviewRangeRef.current, today);
  };

  const reviewReschedule = (taskId: string, anchorEl: HTMLElement): void => {
    const task = taskById(taskId);
    openCalendar(anchorEl, task?.planned_date ?? null, (iso) => {
      void doSetDate(taskId, iso, { kind: "reviewAction", id: taskId });
    });
  };

  const reviewUnschedule = (taskId: string): void => {
    void doSetDate(taskId, null, { kind: "reviewAction", id: taskId });
  };

  /** 回顾页就地「安排到今天」（技术方案 §24.4）：与任务菜单里的同名动作同一条写路径，提示文案不同。 */
  const reviewScheduleToday = (taskId: string): void => {
    const today = todayRef.current?.date || "";
    if (!today) return;
    void doSetDate(
      taskId,
      today,
      { kind: "reviewAction", id: taskId },
      `已安排到今天（${fmtMD(today)}，${weekday(today)}）`,
    );
  };

  const openReviewNote = (noteId: string): void => {
    withNoteGuard(() => {
      applySwitch("notes");
      clearNoteOrigin();
      void loadNote(noteId, null);
      focusSoon(() => {
        const el = document.querySelector<HTMLInputElement>(".note-title-input");
        if (!el || !isShown(el)) return false;
        el.focus();
        return true;
      });
    });
  };

  // ---------- 笔记（P-04，S3）：列表 / 搜索、自动保存状态机（技术方案 5.3）与离开保护（5.4） ----------
  const summaryOf = (note: Note): NoteSummary => ({
    id: note.id,
    title: note.title,
    notebook_id: note.notebook_id,
    tags: note.tags,
    created_at: note.created_at,
    updated_at: note.updated_at,
    deleted_at: note.deleted_at,
  });

  const applyNoteSummary = (note: NoteSummary): void => {
    const prev = snapshotRef.current;
    if (!prev) return;
    const oldIndex = prev.notes.findIndex((n) => n.id === note.id);
    const old = oldIndex >= 0 ? prev.notes[oldIndex] : null;
    const notes = oldIndex >= 0
      ? prev.notes.map((n, i) => (i === oldIndex ? note : n))
      : [...prev.notes, note];
    // 本地补丁也要带上笔记本 / 标签的活笔记计数（§31），否则侧栏计数要等下次整读快照才对。
    // §35：先按这一篇的差值增量改计数——归属 / 标签 / 回收状态没变（普通保存）时数组引用不变，
    // 侧栏与标签树的 memo 才跳得过；遇到本地没有的笔记本 / 标签才退回全量重算。
    const prevNotebooks = prev.notebooks ?? EMPTY_NOTEBOOKS;
    const prevTags = prev.tags ?? EMPTY_TAGS;
    const structure =
      patchStructureCounts({ notebooks: prevNotebooks, tags: prevTags }, old, note) ??
      recountStructure(prevNotebooks, prevTags, notes);
    const next = { ...prev, notes, notebooks: structure.notebooks, tags: structure.tags };
    snapshotRef.current = next;
    setSnapshot(next);
  };

  const updateNote = (patch: Partial<NoteSessionView>): void => {
    const next: NoteSessionView = { ...noteRef.current, ...patch };
    noteRef.current = next;
    setNoteSession(next);
  };

  const clearNoteTimer = (): void => {
    if (noteTimerRef.current !== null) {
      window.clearTimeout(noteTimerRef.current);
      noteTimerRef.current = null;
    }
  };

  const scheduleNoteSave = (delay = 1000): void => {
    clearNoteTimer();
    noteTimerRef.current = window.setTimeout(() => {
      noteTimerRef.current = null;
      void performSave();
    }, delay);
  };

  /** 请求后端渲染当前草稿正文的受限 Markdown HTML（预览不离开编辑状态，也不触发保存）。 */
  const requestPreview = (body: string): void => {
    const cur = noteRef.current;
    if (!cur.id) return;
    if (cur.previewFor === body && cur.previewHtml !== "") {
      updateNote({ mode: "preview", previewPending: false, previewError: "" });
      return;
    }
    updateNote({
      mode: "preview",
      previewPending: true,
      previewError: "",
      previewHtml: "",
      previewFor: null,
      previewNotices: [],
    });
    void ipc
      .notePreview(body)
      .then((rendered) => {
        const latest = noteRef.current;
        if (!latest.id || latest.body !== body) return;
        updateNote({
          previewHtml: rendered.html,
          previewFor: body,
          previewPending: false,
          previewError: "",
          previewNotices: rendered.notices,
        });
      })
      .catch((e: unknown) => {
        const latest = noteRef.current;
        if (!latest.id || latest.body !== body) return;
        updateNote({ previewPending: false, previewError: toIpcError(e).message, previewNotices: [] });
      });
  };

  const changeNoteMode = (mode: "edit" | "preview"): void => {
    if (!noteRef.current.id) return;
    if (mode === "preview") {
      requestPreview(noteRef.current.body);
    } else {
      updateNote({ mode: "edit" });
    }
  };

  const loadNotesDefault = async (): Promise<void> => {
    const seq = ++notesSeqRef.current;
    try {
      const v = await ipc.viewNotes();
      if (seq === notesSeqRef.current) {
        setNotesView((prev) => ({ rows: reuseNoteRows(prev?.rows ?? [], v.rows) }));
      }
    } catch (e) {
      if (seq === notesSeqRef.current) showError("读取笔记列表失败", toIpcError(e).message);
    }
  };

  const runNotesSearch = async (query: string): Promise<void> => {
    const seq = ++notesSeqRef.current;
    try {
      const hits = await ipc.noteSearch(query);
      if (seq === notesSeqRef.current) setNoteHits(hits);
    } catch (e) {
      if (seq === notesSeqRef.current) showError("搜索笔记失败", toIpcError(e).message);
    }
  };

  /** 列表刷新：默认按核心顺序的未删除笔记；有搜索条件时刷新搜索结果（不改变查询）。 */
  runNotesSearchRef.current = runNotesSearch;
  if (!notesSearchSchedulerRef.current) {
    notesSearchSchedulerRef.current = new NoteSearchScheduler(
      (query) => runNotesSearchRef.current(query),
    );
  }

  useEffect(() => {
    if (page !== "notes") {
      notesSearchSchedulerRef.current?.cancel();
      notesSeqRef.current += 1;
    }
  }, [page]);

  const refreshNotes = async (): Promise<void> => {
    const q = notesQueryRef.current;
    const scheduler = notesSearchSchedulerRef.current;
    if (q.trim() === "") {
      scheduler?.cancel();
      setNoteHits(null);
      await loadNotesDefault();
    } else {
      await scheduler?.runNow(q);
    }
  };

  // ---------- 笔记本与标签（§31）----------

  /** 结构写命令后：重读快照（侧栏计数、芯片条）+ 刷新当前列表（行的归属 / 标签变了会影响范围筛选）。 */
  const reloadStructure = async (): Promise<void> => {
    try {
      const ws = await ipc.workspaceSnapshot();
      snapshotRef.current = ws;
      setSnapshot(ws);
    } catch (e) {
      showError("刷新数据失败", toIpcError(e).message);
    }
    void refreshNotes();
  };

  const toggleNotesRail = (): void => {
    const next = !railOpen;
    setRailOpen(next);
    void ipc.notesLayoutSet(next, null).catch(() => {});
  };
  const selectNotebookScope = useStableCallback((id: string | null): void => setActiveNotebookId(id));
  const selectTagScope = useStableCallback((id: string | null): void => setActiveTagId(id));

  // ---------- 笔记互链、未链接提及、日期筛选与已保存的搜索（§33）----------
  /** 反向链接 / 提及里显示对面笔记的标题（id → 标题；含回收站里的） */
  const noteTitleMap = useMemo<Record<string, string>>(() => {
    const map: Record<string, string> = {};
    for (const n of snapshot?.notes ?? []) map[n.id] = n.title;
    return map;
  }, [snapshot]);

  /** 点反向链接芯片：跳到来源笔记。复用回答链接的整套（离开保护 / 清范围）。
   *  注意锚（#h= / #t=）是来源笔记指向「这篇」的章节 / 原句，在来源那篇里没有意义——只跳笔记本身。 */
  const openBacklink = (noteId: string, _anchor: string): void => {
    const ref = parseNoteLinkHref(`chronote-note://${noteId}`);
    if (!ref) return;
    const failure = openNoteLink(ref);
    if (failure) setNotice({ kind: "error", title: "无法打开笔记链接", body: failure });
  };

  /** 解除一条笔记链接（§33）：来源笔记正文里那处 Markdown 链接还原成文字，旧内容记历史版本。 */
  const unlinkNoteLink = (linkId: string, sourceNoteId: string): void => {
    withNoteGuard(() => {
      void (async () => {
        try {
          const changed = await ipc.noteLinkRemove(linkId);
          if (!changed) return;
          await reloadStructure();
          if (noteRef.current.id === sourceNoteId) {
            // 自链接：当前打开的正是来源笔记，正文变了要重读
            await loadNote(sourceNoteId, null);
          }
          setNotice({ kind: "info", title: "已解除链接", body: "正文里的链接已还原成文字，旧版本记在历史版本里。" });
        } catch (e) {
          showError("解除链接失败", toIpcError(e).message);
        }
      })();
    });
  };

  /** 把提及改成链接（§33）：改写来源笔记正文，旧内容记历史版本。 */
  const convertMention = (sourceNoteId: string): void => {
    const targetId = noteRef.current.id;
    if (!targetId) return;
    withNoteGuard(() => {
      void (async () => {
        try {
          const changed = await ipc.noteLinkAdd(sourceNoteId, targetId);
          await reloadStructure();
          if (changed) {
            setNotice({ kind: "info", title: "已转为链接", body: "来源笔记正文里的那处提及已改为链接，旧版本记在历史版本里。" });
          } else {
            setNotice({ kind: "info", title: "没有可转换的提及", body: "来源笔记里已经找不到那处标题文字（可能刚被改过）。" });
          }
        } catch (e) {
          showError("转为链接失败", toIpcError(e).message);
        }
      })();
    });
  };

  const clearDateFilter = (): void => setDateFilter(NO_DATE_FILTER);

  /** 打开日期筛选弹出面板（日期芯片 / 搜索框旁的日历按钮）。 */
  const openDateFilter = (anchor: HTMLElement): void => {
    setFloat({
      kind: "noteDate",
      anchor,
      today: todayView?.date ?? "",
      filter: dateFilter,
      onApply: (next) => setDateFilter(next),
      onClose: (restore) => closeFloat(restore),
    });
  };

  /** 当前笔记页的筛选状态（保存视图 / 高亮已保存项用）。 */
  const currentSearchState = (): SavedSearchState => {
    const ws = snapshotRef.current;
    const tagName = activeTagId ? (ws?.tags ?? []).find((t) => t.id === activeTagId)?.name ?? null : null;
    return {
      query: notesQueryRef.current.trim(),
      notebookId: activeNotebookId,
      tagName,
      date: dateFilter,
    };
  };

  /** 写 meta.saved_searches（整个数组替换）并更新本地清单；返回错误文案（null = 成功）。 */
  const saveSavedSearches = async (next: SavedSearch[]): Promise<string | null> => {
    try {
      await ipc.savedSearchesSet(serializeSavedSearches(next));
      savedSearchesRef.current = next;
      setSavedSearches(next);
      return null;
    } catch (e) {
      return toIpcError(e).message;
    }
  };

  /** 应用一个已保存的搜索：恢复搜索词、笔记本、标签范围与日期筛选。 */
  const applySavedSearch = useStableCallback((id: string): void => {
    const saved = savedSearchesRef.current.find((s) => s.id === id);
    if (!saved) return;
    const ws = snapshotRef.current;
    const notebookOk =
      saved.notebookId !== null && (ws?.notebooks ?? []).some((nb) => nb.id === saved.notebookId);
    setActiveNotebookId(notebookOk ? saved.notebookId : null);
    const tag = saved.tagName !== null ? (ws?.tags ?? []).find((t) => t.name === saved.tagName) : undefined;
    setActiveTagId(tag?.id ?? null);
    setDateFilter(saved.date);
    applyNotesQuery(saved.query);
  });

  /** 打开「保存当前搜索为视图」面板（侧栏 + 按钮 / 命令面板）。 */
  const openSaveSearchSheet = useStableCallback((): void => {
    const state = currentSearchState();
    const summary = describeSavedSearch(
      { id: "", name: "", ...state },
      snapshotRef.current?.notebooks ?? [],
    );
    const defaultName = state.query !== "" ? state.query : `视图 ${savedSearchesRef.current.length + 1}`;
    openSheet({
      title: "保存当前搜索为视图",
      body: (
        <SaveSearchBody
          defaultName={defaultName}
          summary={summary}
          onSave={async (rawName) => {
            const name = rawName.trim();
            if (name === "") return "给这个视图起个名字。";
            if (savedSearchesRef.current.some((s) => s.name === name)) return "已有同名视图，换个名字。";
            const item: SavedSearch = { id: newSavedSearchId(), name, ...state };
            return saveSavedSearches([...savedSearchesRef.current, item]);
          }}
          onDone={() => closeSheet()}
        />
      ),
      actions: [{ label: "取消", kind: "secondary", action: "cancel" }],
      onAction: () => true,
    });
  });

  /** 打开已保存的搜索管理面板（可应用 / 删除）。 */
  const openSavedSearchesManager = useStableCallback((): void => {
    openSheet({
      title: "管理已保存的搜索",
      body: (
        <ManageSearchesBody
          getSaves={() => savedSearchesRef.current}
          notebooks={snapshotRef.current?.notebooks ?? []}
          onApply={(id) => {
            applySavedSearch(id);
            closeSheet();
          }}
          onDelete={async (id) => saveSavedSearches(savedSearchesRef.current.filter((s) => s.id !== id))}
        />
      ),
      actions: [{ label: "完成", kind: "primary", action: "close" }],
      onAction: () => true,
    });
  });

  // ---------- 回答里的笔记链接（技术方案 §32）----------
  /** 标题兜底用的活笔记清单（传给 AgentPage → AgentMarkdown）。 */
  const liveNoteTitles = useMemo<NoteTitleCandidate[]>(
    () =>
      (snapshot?.notes ?? [])
        .filter((n) => n.deleted_at === null)
        .map((n) => ({ id: n.id, name: n.title })),
    [snapshot],
  );

  /** 预览渲染就绪后定位（轮询 noteRef 的会话状态；预览是异步渲染的）。 */
  const locateWhenPreviewReady = (locate: PreviewLocate, attempt = 0): void => {
    const session = noteRef.current;
    const rendered =
      session.loaded &&
      session.mode === "preview" &&
      !session.previewPending &&
      session.previewFor === session.body;
    if (!rendered) {
      if (attempt < 20) {
        window.setTimeout(() => locateWhenPreviewReady(locate, attempt + 1), 250);
        return;
      }
      setNotice({ kind: "error", title: "预览还没准备好", body: "没能定位到引用的章节或文字，请在笔记里查看。" });
      return;
    }
    if (locateInPreview(locate) === "miss") {
      const what = locate.heading !== undefined ? `章节「${locate.heading}」` : "引用的那句原文";
      setNotice({ kind: "error", title: `没找到${what}`, body: "笔记里没有这段内容（可能已改动）。" });
    }
  };

  /** 回答里的 chronote-note:// 链接：跳到对应笔记（含章节 / 文字定位）。
   * 返回失败文案（非 null）时由调用方在当前页显示——此时还在助手页，App 的通知条看不见；
   * 定位失败的提示发生在已切到笔记页之后，仍走 setNotice。 */
  const openNoteLink = (ref: NoteLinkRef): string | null => {
    const note = snapshotRef.current?.notes.find((n) => n.id === ref.id);
    if (!note) {
      return "引用的笔记不存在或已删除——回答里链接的这篇笔记已经不在时简里了。";
    }
    if (note.deleted_at !== null) {
      return `「${note.title}」在回收站里。先把这篇笔记从回收站恢复，再从回答里的链接打开。`;
    }
    withNoteGuard(() => {
      // 挪开挡路的筛选：范围里看不到这篇才清范围；有搜索词才清搜索
      if (!noteInScope(note, notesScope, todayView?.date ?? "")) {
        setActiveNotebookId(null);
        setActiveTagId(null);
        setDateFilter(NO_DATE_FILTER);
      }
      if (notesQueryRef.current.trim() !== "") {
        notesQueryRef.current = "";
        setNotesQuery("");
        setNoteHits(null);
      }
      applySwitch("notes");
      clearNoteOrigin();
      const locate: PreviewLocate | null =
        ref.heading !== undefined
          ? { heading: ref.heading }
          : ref.text !== undefined
            ? { text: ref.text }
            : null;
      if (noteRef.current.id === ref.id) {
        // 这篇已开着：确保在预览模式再定位
        if (noteRef.current.mode !== "preview") changeNoteMode("preview");
        if (locate) locateWhenPreviewReady(locate);
      } else {
        void loadNote(ref.id, null).then(() => {
          if (locate) locateWhenPreviewReady(locate);
        });
      }
    });
    return null;
  };

  /** 结构选择器的候选：快照里的笔记本 / 标签按搜索词过滤；picked = 已落在当前笔记上。 */
  const buildStructureRows = (pick: "notebook" | "tag", noteId: string, query: string): StructureCandidate[] => {
    const ws = snapshotRef.current;
    const q = query.trim().toLowerCase();
    const note = ws?.notes.find((n) => n.id === noteId) ?? null;
    if (pick === "notebook") {
      return (ws?.notebooks ?? [])
        .filter((nb) => q === "" || nb.name.toLowerCase().includes(q))
        .map((nb) => ({
          id: nb.id,
          title: nb.name,
          meta: `${nb.notes} 篇`,
          picked: (note?.notebook_id ?? "") === nb.id,
        }));
    }
    return (ws?.tags ?? [])
      .filter((t) => q === "" || t.name.toLowerCase().includes(q))
      .map((t) => ({
        id: t.id,
        title: t.name,
        meta: `${t.notes} 篇`,
        picked: (note?.tags ?? []).includes(t.name),
      }));
  };

  const moveNoteToNotebook = async (noteId: string, notebookId: string): Promise<void> => {
    try {
      await ipc.noteMove(noteId, notebookId);
      await reloadStructure();
    } catch (e) {
      showError("移动笔记失败", toIpcError(e).message);
    }
  };

  const setNoteTags = async (noteId: string, names: string[]): Promise<void> => {
    try {
      await ipc.noteTagsSet(noteId, names);
      await reloadStructure();
    } catch (e) {
      showError("保存标签失败", toIpcError(e).message);
    }
  };

  /** 笔记面板的笔记本 / 标签选择器（照关联选择器：搜索 + 就地新建）。 */
  const openStructurePicker = (pick: "notebook" | "tag", anchorEl: HTMLElement, targetNoteId?: string): void => {
    const noteId = targetNoteId ?? noteRef.current.id;
    if (!noteId) return;
    closeFloat(false);
    structurePickRef.current = { pick, noteId };
    const next: FloatState = {
      kind: "structurePicker",
      anchor: anchorEl,
      pick,
      query: "",
      rows: buildStructureRows(pick, noteId, ""),
      onQueryChange: (query) => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "structurePicker") return;
        const updated: FloatState = {
          ...cur,
          query,
          rows: buildStructureRows(pick, noteId, query),
        };
        floatRef.current = updated;
        setFloat(updated);
      },
      onPick: (candidate) => {
        closeFloat(false);
        const target = structurePickRef.current;
        if (!target) return;
        if (target.pick === "notebook") {
          const currentNb = snapshotRef.current?.notes.find((n) => n.id === target.noteId)?.notebook_id ?? "";
          if (candidate.id !== currentNb) {
            void moveNoteToNotebook(target.noteId, candidate.id);
          }
        } else {
          // 已有标签再点 = 摘除；没有 = 加上
          const current = snapshotRef.current?.notes.find((n) => n.id === target.noteId)?.tags ?? [];
          const names = candidate.picked
            ? current.filter((t) => t !== candidate.title)
            : [...current, candidate.title];
          void setNoteTags(target.noteId, names);
        }
      },
      onNew: (name) => {
        closeFloat(false);
        const target = structurePickRef.current;
        const trimmed = name.trim();
        if (!target || trimmed === "") return;
        void (async () => {
          try {
            if (target.pick === "notebook") {
              const created = await ipc.notebookCreate(trimmed);
              await ipc.noteMove(target.noteId, created.id);
            } else {
              const current = snapshotRef.current?.notes.find((n) => n.id === target.noteId)?.tags ?? [];
              await ipc.noteTagsSet(target.noteId, [...current, trimmed]);
            }
            await reloadStructure();
          } catch (e) {
            showError(target.pick === "notebook" ? "新建笔记本失败" : "新建标签失败", toIpcError(e).message);
          }
        })();
      },
      onClose: (restore) => closeFloat(restore),
    };
    floatRef.current = next;
    setFloat(next);
  };

  /** 笔记本行的 more / 右键菜单：新建、重命名与删除；右键不会改动当前范围。 */
  const openNotebookMenu = useStableCallback((id: string, anchor: HTMLElement, point?: MenuPoint): void => {
    const nb = snapshotRef.current?.notebooks?.find((x) => x.id === id);
    if (!nb) return;
    setFloat({
      kind: "menu",
      anchor,
      point,
      label: `笔记本操作：${nb.name}`,
      items: notebookMenuItems(),
      onSelect: (action) => {
        closeFloat(false);
        if (action === "new-note") {
          // 从哪个笔记本新建，就进入哪个笔记本；其它范围也不能把新笔记藏起来。
          setActiveNotebookId(id);
          setActiveTagId(null);
          setDateFilter(NO_DATE_FILTER);
          createNoteWithTarget(id);
        } else if (action === "rename") {
          setRenamingNotebookId(id);
        } else if (action === "delete") {
          confirmNotebookDelete(id);
        }
      },
      onClose: (restore) => closeFloat(restore),
    });
  });

  /** 删除笔记本：里面的笔记（含回收站）移入默认笔记本；确认面板说清去向。 */
  const confirmNotebookDelete = (id: string): void => {
    const nb = snapshotRef.current?.notebooks?.find((x) => x.id === id);
    if (!nb) return;
    openSheet({
      title: "删除笔记本？",
      body: (
        <p>
          {`「${nb.name}」里的 ${nb.notes} 篇笔记（含回收站里的）将移入默认笔记本，笔记本本身删除。笔记不会被丢掉。`}
        </p>
      ),
      actions: [
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "删除笔记本", kind: "danger", action: "ok" },
      ],
      autofocus: "cancel",
      onAction: async (action) => {
        if (action !== "ok") return;
        try {
          const moved = await ipc.notebookDelete(id);
          setActiveNotebookId((cur) => (cur === id ? null : cur));
          setRenamingNotebookId((cur) => (cur === id ? null : cur));
          await reloadStructure();
          setNotice({ kind: "info", title: `已删除「${nb.name}」`, body: `${moved} 篇笔记移入了默认笔记本。` });
        } catch (e) {
          showError("删除笔记本失败", toIpcError(e).message);
        }
      },
    });
  };

  /** 侧栏的创建 / 重命名提交：返回错误文案（null = 成功），输入框留在原地显示错误。 */
  const createNotebook = useStableCallback(async (name: string): Promise<string | null> => {
    try {
      await ipc.notebookCreate(name);
      await reloadStructure();
      return null;
    } catch (e) {
      return toIpcError(e).message;
    }
  });

  const renameNotebook = useStableCallback(async (id: string, name: string): Promise<string | null> => {
    try {
      await ipc.notebookRename(id, name);
      setRenamingNotebookId(null);
      await reloadStructure();
      return null;
    } catch (e) {
      return toIpcError(e).message;
    }
  });

  const cancelRenameNotebook = useStableCallback((): void => setRenamingNotebookId(null));

  /** 标签管理面板（在 sheet 里）：改名 / 删除走 ipc，成功后刷新快照。 */
  const openTagManager = useStableCallback((): void => {
    openSheet({
      title: "管理标签",
      body: (
        <TagManagerBody
          getTags={() => snapshotRef.current?.tags ?? []}
          onRename={async (id, name) => {
            try {
              await ipc.tagRename(id, name);
              await reloadStructure();
              return null;
            } catch (e) {
              return toIpcError(e).message;
            }
          }}
          onDelete={async (id) => {
            try {
              await ipc.tagDelete(id);
              await reloadStructure();
              return null;
            } catch (e) {
              return toIpcError(e).message;
            }
          }}
        />
      ),
      actions: [{ label: "完成", kind: "primary", action: "close" }],
      onAction: () => true,
    });
  });

  const applyNotesQuery = (value: string): void => {
    notesQueryRef.current = value;
    setNotesQuery(value);
    // 立即让旧响应失效；新查询由调度器防抖 / 排队。
    notesSeqRef.current += 1;
    const scheduler = notesSearchSchedulerRef.current;
    if (value.trim() === "") {
      scheduler?.cancel();
      setNoteHits(null);
      if (!notesComposingRef.current) void loadNotesDefault();
    } else if (!notesComposingRef.current) {
      scheduler?.schedule(value);
    }
  };

  const setNotesComposing = (composing: boolean): void => {
    notesComposingRef.current = composing;
    if (composing) return;
    const q = notesQueryRef.current;
    if (q.trim() === "") {
      void loadNotesDefault();
    } else {
      void notesSearchSchedulerRef.current?.runNow(q);
    }
  };

  const clearNotesSearch = (): void => {
    applyNotesQuery("");
    focusSoon(() => {
      focusFirst("#notes-q");
    });
  };

  /**
   * 打开已有笔记。默认进预览（2026-12-22 所有者决定：先读后改）；
   * 显式要求聚焦标题 / 正文（新建并关联后直接写）、或正文为空（没有可预览的内容）时进编辑。
   */
  const loadNote = async (id: string, focus: "title" | "body" | null = null): Promise<void> => {
    const seq = ++noteLoadSeqRef.current;
    try {
      const note = await ipc.noteGet(id);
      if (seq !== noteLoadSeqRef.current) return;
      clearNoteTimer();
      noteVerRef.current++;
      const mode: "edit" | "preview" = focus !== null || note.body.trim() === "" ? "edit" : "preview";
      updateNote({
        id: note.id,
        loaded: true,
        mode,
        title: note.title,
        body: note.body,
        baseTitle: note.title,
        baseBody: note.body,
        save: "saved",
        limit: "",
        previewHtml: "",
        previewFor: null,
        previewError: "",
        previewPending: false,
        previewNotices: [],
      });
      if (mode === "preview") requestPreview(note.body);
      if (focus === "title") {
        focusSoon(() => {
          const el = document.querySelector<HTMLInputElement>(".note-title-input");
          if (!el || !isShown(el)) return false;
          el.focus();
          setCaretEnd(el);
          return true;
        });
      } else if (focus === "body") {
        focusSoon(() => {
          const el = document.querySelector<HTMLTextAreaElement>("#note-editor");
          if (!el || !isShown(el)) return false;
          el.focus();
          setCaretEnd(el);
          return true;
        });
      }
    } catch (e) {
      if (seq !== noteLoadSeqRef.current) return;
      const err = toIpcError(e);
      if (err.code === "not_found") {
        updateNote({ ...EMPTY_NOTE_SESSION });
        void refreshNotes();
      } else {
        showError("读取笔记失败", err.message);
      }
    }
  };

  /** 文本变化：版本号递增、本地校验上限；1 秒防抖后自动保存（超限时不发起保存）。 */
  const changeNoteField = (field: "title" | "body", value: string): void => {
    const cur = noteRef.current;
    if (!cur.id) return;
    noteVerRef.current++;
    const title = field === "title" ? value : cur.title;
    const body = field === "body" ? value : cur.body;
    const limit = limitMessage(title, body);
    const save: NoteSaveState = cur.save === "saving" ? "saving" : "dirty";
    updateNote({ title, body, limit, save });
    clearNoteTimer();
    if (limit === "") scheduleNoteSave(1000);
  };

  /**
   * 发起一次保存（技术方案 5.3）：
   * - 携带发起时的版本号；返回时若期间有新输入 → 仍是未保存并重新计时（不会拿旧内容冒充已保存）；
   * - 保存期间编辑器保持可用；失败保留草稿与版本；超限不发请求。
   */
  const performSave = async (): Promise<"saved" | "superseded" | "failed"> => {
    clearNoteTimer();
    const cur = noteRef.current;
    if (!cur.id) return "saved";
    if (cur.limit !== "") {
      updateNote({ save: "failed" });
      return "failed";
    }
    if (cur.save === "saved") return "saved";
    if (noteSaveChainRef.current) {
      await noteSaveChainRef.current;
      return performSave();
    }
    const id = cur.id;
    const v = noteVerRef.current;
    const title = cur.title;
    const body = cur.body;
    updateNote({ save: "saving" });
    let result: "saved" | "superseded" | "failed" = "failed";
    const run = (async () => {
      try {
        const note = await ipc.noteUpdate(id, title, body);
        const latest = noteRef.current;
        if (latest.id !== id) {
          result = "saved";
          return;
        }
        applyNoteSummary(summaryOf(note));
        void refreshNotes();
        const base = { baseTitle: note.title, baseBody: note.body };
        if (noteVerRef.current === v) {
          updateNote({ ...base, save: "saved", limit: "" });
          result = "saved";
        } else {
          const lim = limitMessage(latest.title, latest.body);
          if (lim !== "") {
            updateNote({ ...base, limit: lim, save: "failed" });
            result = "failed";
          } else {
            updateNote({ ...base, save: "dirty", limit: "" });
            scheduleNoteSave(1000);
            result = "superseded";
          }
        }
      } catch (e) {
        const err = toIpcError(e);
        const latest = noteRef.current;
        if (latest.id !== id) {
          result = "failed";
          return;
        }
        if (err.code === "validation") {
          updateNote({ limit: err.message, save: "failed" });
        } else if (noteVerRef.current === v) {
          updateNote({ save: "failed" });
        } else {
          // 保存期间又有新输入：保持未保存并重新计时（相当于自动重试最新内容）。
          updateNote({ save: "dirty" });
          scheduleNoteSave(1000);
        }
        result = "failed";
      }
    })();
    noteSaveChainRef.current = run.then(() => undefined);
    try {
      await run;
    } finally {
      noteSaveChainRef.current = null;
    }
    return result;
  };

  /** 立即保存到「最新版本已写入」或失败（离开保护用）：期间有新输入则继续保存，直到成功或失败。 */
  const flushNote = async (attempt = 0): Promise<boolean> => {
    if (attempt > 25) return false;
    const cur = noteRef.current;
    if (!cur.id) return true;
    if (cur.save === "saved" && cur.limit === "") return true;
    const r = await performSave();
    if (r === "saved") return true;
    if (r === "superseded") return flushNote(attempt + 1);
    return false;
  };

  /** 把笔记恢复到历史版本：先把当前未保存草稿落盘（进入历史），再恢复；恢复前的内容也会自动记为历史版本。 */
  const restoreNoteRevision = async (noteId: string, revisionId: string): Promise<boolean> => {
    const saved = await flushNote();
    if (!saved) {
      showError("恢复历史版本失败", "当前笔记还有未能保存的修改，请先处理保存失败后重试。");
      return false;
    }
    if (noteRef.current.id !== noteId) return false;
    try {
      const note = await ipc.noteRevisionRestore(noteId, revisionId);
      if (noteRef.current.id !== noteId) return false;
      clearNoteTimer();
      noteVerRef.current++;
      // 恢复后保持用户当前所在的模式：预览里恢复就继续看预览，编辑里恢复就继续编辑。
      const mode = noteRef.current.mode;
      updateNote({
        id: note.id,
        loaded: true,
        mode,
        title: note.title,
        body: note.body,
        baseTitle: note.title,
        baseBody: note.body,
        save: "saved",
        limit: "",
        previewHtml: "",
        previewFor: null,
        previewError: "",
        previewPending: false,
        previewNotices: [],
      });
      applyNoteSummary(note);
      void refreshNotes();
      if (mode === "preview") requestPreview(note.body);
      setNotice({
        kind: "info",
        title: "已恢复历史版本",
        body: "恢复前的内容已自动保存为历史版本，可随时再次恢复。",
      });
      return true;
    } catch (e) {
      showError("恢复历史版本失败", toIpcError(e).message);
      return false;
    }
  };

  /** 打开历史版本面板：拉取当前笔记的历史版本（按时间倒序），默认选中最新一条。 */
  const openNoteHistory = async (): Promise<void> => {
    const noteId = noteRef.current.id;
    if (!noteId) return;
    let items: NoteRevisionSummary[];
    try {
      items = await ipc.noteRevisions(noteId);
    } catch (e) {
      showError("读取历史版本失败", toIpcError(e).message);
      return;
    }
    if (noteRef.current.id !== noteId) return;
    noteHistoryRef.current = null;
    openSheet({
      title: "历史版本",
      wide: true,
      body: <NoteHistoryBody noteId={noteId} items={items} selectionRef={noteHistoryRef} />,
      autofocus: "close",
      actions: [
        { label: "关闭", kind: "secondary", action: "close" },
        { label: "恢复此版本", kind: "primary", action: "restore" },
      ],
      onAction: async (action) => {
        if (action !== "restore") return;
        const sel = noteHistoryRef.current;
        if (!sel || sel.noteId !== noteId || !sel.selected) {
          setNotice({
            kind: "info",
            title: "没有可恢复的历史版本",
            body: "修改并保存笔记后，旧版本会自动留在这里。",
          });
          return false;
        }
        return await restoreNoteRevision(noteId, sel.selected.id);
      },
    });
  };

  const discardNoteEdits = (): void => {
    clearNoteTimer();
    noteVerRef.current++;
    const cur = noteRef.current;
    if (!cur.id) return;
    const mode = cur.mode;
    updateNote({
      title: cur.baseTitle,
      body: cur.baseBody,
      save: "saved",
      limit: "",
      previewHtml: "",
      previewFor: null,
      previewError: "",
      previewPending: false,
      previewNotices: [],
    });
    if (mode === "preview") requestPreview(cur.baseBody);
  };

  /** 保存失败时阻止静默离开：重试 / 取消离开 / 放弃修改…（放弃需再次确认，技术方案 5.4）。 */
  const askNoteUnsaved = (next: () => void, onCancel?: () => void): void => {
    const name = displayTitle(noteRef.current.title);
    openSheet({
      title: "内容尚未写入本机",
      body: (
        <p>
          「<strong>{name}</strong>」的修改还没有保存。可以重试，留在本页继续编辑，或放弃未保存的修改。
        </p>
      ),
      autofocus: "stay",
      actions: [
        { label: "重试", kind: "primary", action: "retry" },
        { label: "取消离开", kind: "secondary", action: "stay" },
        { label: "放弃修改…", kind: "danger", action: "discard" },
      ],
      onAction: async (action) => {
        if (action === "retry") {
          const ok = await flushNote();
          if (ok) {
            next();
            return;
          }
          return false;
        }
        if (action === "stay") {
          onCancel?.();
          return;
        }
        if (action === "discard") {
          confirmNoteDiscard(next, onCancel);
          return false;
        }
      },
    });
  };

  const confirmNoteDiscard = (next: () => void, onCancel?: () => void): void => {
    openSheet({
      title: "放弃未保存的修改？",
      body: <p>丢弃后无法找回这次未保存的修改。已经保存的内容不受影响。</p>,
      autofocus: "stay",
      actions: [
        { label: "继续编辑", kind: "secondary", action: "stay" },
        { label: "放弃修改", kind: "danger", action: "discard" },
      ],
      onAction: (action) => {
        if (action !== "discard") {
          if (action === "stay") onCancel?.();
          return;
        }
        discardNoteEdits();
        next();
      },
    });
  };

  /** 笔记页内的离开保护：有待保存内容先立即保存；失败则弹三选，不静默离开。 */
  const withNoteGuard = (next: () => void): void => {
    if (pageRef.current !== "notes") {
      next();
      return;
    }
    const cur = noteRef.current;
    if (!cur.id || (cur.save === "saved" && cur.limit === "")) {
      next();
      return;
    }
    void flushNote().then((ok) => {
      if (ok) next();
      else askNoteUnsaved(next);
    });
  };

  const selectNote = useStableCallback((id: string): void => {
    if (noteRef.current.id === id) return;
    withNoteGuard(() => {
      clearNoteOrigin();
      void loadNote(id, null);
    });
  });

  const createNoteWithTarget = (notebookId: string | null): void => {
    withNoteGuard(() => {
      clearNoteOrigin();
      if (noteBusyRef.current) return;
      noteBusyRef.current = true;
      void (async () => {
        try {
          const note = await ipc.noteCreate("", "", null, notebookId);
          applyNoteSummary(summaryOf(note));
          clearNoteTimer();
          noteLoadSeqRef.current++;
          noteVerRef.current++;
          updateNote({
            id: note.id,
            loaded: true,
            mode: "edit",
            title: note.title,
            body: note.body,
            baseTitle: note.title,
            baseBody: note.body,
            save: "saved",
            limit: "",
            previewHtml: "",
            previewFor: null,
            previewError: "",
            previewPending: false,
            previewNotices: [],
          });
          // 新笔记是空标题 / 空正文：清掉会隐藏它的搜索条件，让它在列表里可见并高亮。
          if (notesQueryRef.current !== "") {
            notesQueryRef.current = "";
            setNotesQuery("");
            setNoteHits(null);
            void loadNotesDefault();
          } else {
            void loadNotesDefault();
          }
          focusSoon(() => {
            const el = document.querySelector<HTMLInputElement>(".note-title-input");
            el?.focus();
            setCaretEnd(el);
          });
        } catch (e) {
          showError("新建笔记失败", toIpcError(e).message);
        } finally {
          noteBusyRef.current = false;
        }
      })();
    });
  };

  const createNote = (): void => createNoteWithTarget(notesScope.notebookId);

  const undoNoteTrash = async (id: string, title: string): Promise<void> => {
    try {
      const restored = await ipc.noteRestore(id);
      applyNoteSummary(restored);
      void refreshNotes();
      setNotice({ kind: "info", title: `已恢复「${title}」`, body: "笔记回到了列表里。" });
    } catch (e) {
      showError("撤销失败", toIpcError(e).message);
    }
  };

  const confirmNoteTrash = (id: string): void => {
    const cur = noteRef.current.id === id ? noteRef.current : null;
    const summary = snapshotRef.current?.notes.find((n) => n.id === id) ?? null;
    const rawTitle = cur ? cur.title : (summary?.title ?? "");
    const title = displayTitle(rawTitle);
    openSheet({
      title: "移入回收站？",
      body: (
        <p>
          「<strong>{title}</strong>」会从工作区隐藏，关联内容不会被删除。之后可以在回收站恢复。
        </p>
      ),
      autofocus: "cancel",
      actions: [
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "移入回收站", kind: "primary", action: "ok" },
      ],
      onAction: async (action) => {
        if (action !== "ok") return;
        // 已明确移入回收站：放弃该笔记尚未保存的草稿（不让自动保存把它写回去）。
        if (noteRef.current.id === id) {
          clearNoteTimer();
          noteVerRef.current++;
        }
        try {
          const trashed = await ipc.noteTrash(id);
          applyNoteSummary(trashed);
          if (noteRef.current.id === id) {
            noteLoadSeqRef.current++;
            noteVerRef.current++;
            clearNoteOrigin();
            updateNote({ ...EMPTY_NOTE_SESSION });
          }
          void refreshNotes();
          setNotice({
            kind: "info",
            title: `已将「${title}」移入回收站`,
            actionLabel: "撤销",
            onAction: () => void undoNoteTrash(id, title),
          });
          focusSoon(() => {
            if (focusFirst(".note-item")) return;
            if (focusFirst(".note-list-pane [data-action='new-note']")) return;
            focusFirst(".note-pane [data-action='new-note-blank']");
          });
        } catch (e) {
          showError("移入回收站失败", toIpcError(e).message);
        }
      },
    });
  };

  /** 把当前笔记导出为 Markdown（技术方案 §26.3）：先把待保存的内容落盘，再选保存位置；取消对话框不做任何事。 */
  const exportNoteMarkdown = async (): Promise<void> => {
    const id = noteRef.current.id;
    if (!id) return;
    const saved = await flushNote();
    if (!saved) {
      showError("导出失败", "当前笔记还有未能保存的修改，请先处理保存失败后重试。");
      return;
    }
    if (noteRef.current.id !== id) return;
    const path = await pickSavePath({
      title: "导出为 Markdown",
      defaultPath: markdownFileName(noteRef.current.title),
      filters: MARKDOWN_FILTERS,
    });
    if (path === null || noteRef.current.id !== id) return;
    try {
      const exported = await ipc.noteExportMarkdown(id, path);
      setNotice({ kind: "info", title: "已导出为 Markdown", body: exported.path });
    } catch (e) {
      showError("导出失败", toIpcError(e).message);
    }
  };

  /** 右键导出不必切走当前编辑页；只有导出当前笔记时才需要先 flush 草稿。 */
  const exportNoteMarkdownById = async (id: string): Promise<void> => {
    if (noteRef.current.id === id) {
      await exportNoteMarkdown();
      return;
    }
    const summary = snapshotRef.current?.notes.find((note) => note.id === id && note.deleted_at === null);
    if (!summary) return;
    const path = await pickSavePath({
      title: "导出为 Markdown",
      defaultPath: markdownFileName(summary.title),
      filters: MARKDOWN_FILTERS,
    });
    if (path === null) return;
    try {
      const exported = await ipc.noteExportMarkdown(id, path);
      setNotice({ kind: "info", title: "已导出为 Markdown", body: exported.path });
    } catch (e) {
      showError("导出失败", toIpcError(e).message);
    }
  };

  const openNoteMenu = (anchor: HTMLElement): void => {
    setFloat({
      kind: "menu",
      anchor,
      label: "笔记操作",
      items: [
        { label: "导出为 Markdown…", action: "export" },
        { label: "移入回收站", action: "trash", danger: true },
      ],
      onSelect: (action) => {
        closeFloat(false);
        if (action === "export") {
          void exportNoteMarkdown();
        } else if (action === "trash") {
          const id = noteRef.current.id;
          if (id) confirmNoteTrash(id);
        }
      },
      onClose: (restore) => closeFloat(restore),
    });
  };

  /** 笔记列表右键 / 键盘菜单：所有动作都绑定被触发的 id，不静默切换当前编辑页。 */
  const openNoteContextMenu = useStableCallback((id: string, anchor: HTMLElement, point?: MenuPoint): void => {
    const summary = snapshotRef.current?.notes.find((note) => note.id === id && note.deleted_at === null);
    if (!summary) return;
    setFloat({
      kind: "menu",
      anchor,
      point,
      label: `笔记操作：${displayTitle(summary.title)}`,
      items: noteMenuItems(),
      onSelect: (action) => {
        closeFloat(false);
        if (action === "open") selectNote(id);
        else if (action === "move") openStructurePicker("notebook", anchor, id);
        else if (action === "tags") openStructurePicker("tag", anchor, id);
        else if (action === "export") void exportNoteMarkdownById(id);
        else if (action === "trash") confirmNoteTrash(id);
      },
      onClose: (restore) => closeFloat(restore),
    });
  });

  const openRailContextMenu = useStableCallback((anchor: HTMLElement, point?: MenuPoint): void => {
    setFloat({
      kind: "menu",
      anchor,
      point,
      label: "笔记本栏操作",
      items: railMenuItems(savedSearchesRef.current.length > 0),
      onSelect: (action) => {
        closeFloat(false);
        if (action === "new-notebook") {
          document.querySelector<HTMLElement>('[data-action="new-notebook"]')?.click();
        } else if (action === "new-note") {
          createNote();
        } else if (action === "manage-tags") {
          openTagManager();
        } else if (action === "manage-saved") {
          openSavedSearchesManager();
        }
      },
      onClose: (restore) => closeFloat(restore),
    });
  });

  const openNoteListContextMenu = useStableCallback((anchor: HTMLElement, point?: MenuPoint): void => {
    setFloat({
      kind: "menu",
      anchor,
      point,
      label: "笔记列表操作",
      items: noteListMenuItems(),
      onSelect: () => {
        closeFloat(false);
        createNote();
      },
      onClose: (restore) => closeFloat(restore),
    });
  });

  const openTagContextMenu = useStableCallback((id: string, anchor: HTMLElement, point?: MenuPoint): void => {
    const tag = snapshotRef.current?.tags?.find((item) => item.id === id);
    if (!tag) return;
    setFloat({
      kind: "menu",
      anchor,
      point,
      label: `标签操作：${tag.name}`,
      items: tagMenuItems(),
      onSelect: (action) => {
        closeFloat(false);
        if (action === "filter") selectTagScope(id);
        else if (action === "manage") openTagManager();
      },
      onClose: (restore) => closeFloat(restore),
    });
  });

  const openSavedSearchContextMenu = useStableCallback((id: string, anchor: HTMLElement, point?: MenuPoint): void => {
    const saved = savedSearchesRef.current.find((item) => item.id === id);
    if (!saved) return;
    setFloat({
      kind: "menu",
      anchor,
      point,
      label: `已保存的搜索：${saved.name}`,
      items: savedSearchMenuItems(),
      onSelect: (action) => {
        closeFloat(false);
        if (action === "apply") applySavedSearch(id);
        else if (action === "manage") openSavedSearchesManager();
      },
      onClose: (restore) => closeFloat(restore),
    });
  });

  const handlePreviewClick = (e: ReactMouseEvent<HTMLDivElement>): void => {
    const anchor = (e.target as HTMLElement).closest("a");
    if (!anchor) return;
    e.preventDefault();
    const href = anchor.getAttribute("href") ?? "";
    if (!href) return;
    // 正文里的笔记链接（§33）：应用内跳转（含章节 / 文字定位），不走系统浏览器
    if (isNoteLinkHref(href)) {
      const ref = parseNoteLinkHref(href);
      if (!ref) return;
      const failure = openNoteLink(ref);
      if (failure) setNotice({ kind: "error", title: "无法打开笔记链接", body: failure });
      return;
    }
    void ipc.openExternalLink(href).catch((err: unknown) => showError("无法打开链接", toIpcError(err).message));
  };

  // ---------- 双向关联（S4）：关联选择器、两个方向的“新建并关联”、解除、来源返回 ----------
  const setNoteOriginBoth = (origin: { taskId: string; noteId: string } | null): void => {
    noteOriginRef.current = origin;
    setNoteOrigin(origin);
  };

  /** 离开来源上下文（从列表选了别的笔记 / 新建空白笔记 / 离开笔记页）：来源按钮与暂存搜索一起清掉。 */
  const clearNoteOrigin = (): void => {
    noteStashRef.current = "";
    if (noteOriginRef.current) setNoteOriginBoth(null);
  };

  /**
   * 从任务进入某篇笔记（6.5、7.2）：记下来源任务；若有会隐藏目标的搜索条件，暂时清除并记下（返回来源时恢复）。
   * 调用前须已完成离开保护（withNoteGuard / 详情未保存处理）。
   */
  const loadNoteFromTask = (taskId: string, noteId: string, focus: "title" | "body" | null): void => {
    setNoteOriginBoth({ taskId, noteId });
    const q = notesQueryRef.current;
    if (q.trim() !== "") {
      noteStashRef.current = q;
      notesQueryRef.current = "";
      setNotesQuery("");
      setNoteHits(null);
      void loadNotesDefault();
    } else {
      noteStashRef.current = "";
    }
    void loadNote(noteId, focus);
  };

  /** 选择器候选行：已关联行带「已关联」标记；标题过滤在前端同步做（候选列表已一次载入）。 */
  const buildLinkRows = (pick: "note" | "task", ownerId: string, query: string): LinkCandidate[] => {
    const links = snapshotRef.current?.links ?? [];
    return linkCandidatesRef.current
      .filter((c) => matchesTitle(c.title, query))
      .map((c) => ({
        ...c,
        linked: pick === "note" ? isLinked(links, ownerId, c.id) : isLinked(links, c.id, ownerId),
      }));
  };

  const openLinkPicker = (pick: "note" | "task", ownerId: string, anchorEl: HTMLElement): void => {
    closeFloat(false);
    const seq = ++linkPickerSeqRef.current;
    linkCandidatesRef.current = [];
    const next: FloatState = {
      kind: "linkPicker",
      anchor: anchorEl,
      pick,
      ownerId,
      query: "",
      rows: null,
      onQueryChange: (query) => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "linkPicker") return;
        const cleared = query === "" && cur.query !== "";
        const updated: FloatState = {
          ...cur,
          query,
          rows: cur.rows === null ? null : buildLinkRows(cur.pick, cur.ownerId, query),
        };
        floatRef.current = updated;
        setFloat(updated);
        if (cleared) {
          focusSoon(() => {
            focusFirst("#picker-q");
          });
        }
      },
      onPick: (candidate) => {
        void pickLink(candidate);
      },
      onNew: () => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "linkPicker") return;
        if (cur.pick === "note") {
          createNoteFromTask(cur.ownerId);
        } else {
          const anchor =
            document.querySelector<HTMLElement>(".page .note-links [data-action='new-task-from-note']") ?? cur.anchor;
          closeFloat(false);
          openNewLinkedTaskPop(cur.ownerId, anchor);
        }
      },
      onClose: (restore) => closeFloat(restore),
    };
    floatRef.current = next;
    setFloat(next);
    void (async () => {
      try {
        const today = todayRef.current?.date ?? "";
        let cands: Array<{ id: string; title: string; meta: string }>;
        if (pick === "note") {
          const view = await ipc.viewNotes();
          cands = view.rows.map((r) => ({
            id: r.id,
            title: displayTitle(r.title),
            meta: `更新于 ${relDay(localDateOf(r.updated_at), today)}`,
          }));
        } else {
          // 任务候选：口径与排序复用 view_tasks（全部未删除任务；标题搜索与任务页一致）。
          const view = await ipc.viewTasks({ status: "all", unscheduled: false, search: "" });
          cands = view.rows.map((r) => ({
            id: r.id,
            title: r.title,
            meta: r.status === "done" ? "已完成" : r.planned_date ? relDay(r.planned_date, today) : "未安排",
          }));
        }
        if (seq !== linkPickerSeqRef.current) return;
        linkCandidatesRef.current = cands;
        const cur = floatRef.current;
        if (cur && cur.kind === "linkPicker" && cur.pick === pick && cur.ownerId === ownerId) {
          const updated: FloatState = { ...cur, rows: buildLinkRows(pick, ownerId, cur.query) };
          floatRef.current = updated;
          setFloat(updated);
        }
      } catch (e) {
        if (seq === linkPickerSeqRef.current) {
          showError(pick === "note" ? "读取笔记失败" : "读取任务失败", toIpcError(e).message);
        }
      }
    })();
  };

  /** 在选择器里选中一个候选：关联（幂等）→ 刷新快照 → 该行变为「已关联」，焦点移到下一个未关联项或搜索框。 */
  const pickLink = async (candidate: LinkCandidate): Promise<void> => {
    const cur = floatRef.current;
    if (!cur || cur.kind !== "linkPicker" || candidate.linked || linkBusyRef.current) return;
    linkBusyRef.current = true;
    const { pick, ownerId } = cur;
    const taskId = pick === "note" ? ownerId : candidate.id;
    const noteId = pick === "note" ? candidate.id : ownerId;
    try {
      await ipc.linkAdd(taskId, noteId);
      await refreshSnapshot();
      const latest = floatRef.current;
      if (latest && latest.kind === "linkPicker") {
        const updated: FloatState = {
          ...latest,
          rows: buildLinkRows(latest.pick, latest.ownerId, latest.query),
        };
        floatRef.current = updated;
        setFloat(updated);
        focusSoon(() => {
          const list = document.querySelector<HTMLElement>(".float #picker-list");
          if (!list) return true;
          const picked = list.querySelector<HTMLElement>(`.picker-item[data-id="${candidate.id}"]`);
          if (!picked || picked.tagName !== "DIV") return false; // 等待该行渲染为「已关联」
          const all = Array.from(list.querySelectorAll<HTMLElement>(".picker-item"));
          const pos = all.findIndex((el) => el.getAttribute("data-id") === candidate.id);
          const next = all.slice(pos + 1).find((el) => el.tagName === "BUTTON");
          if (next) {
            next.focus();
            return true;
          }
          document.querySelector<HTMLInputElement>("#picker-q")?.focus();
          return true;
        });
      }
    } catch (e) {
      showError("关联失败", toIpcError(e).message);
    } finally {
      linkBusyRef.current = false;
    }
  };

  /** 新建关联任务弹层（7.3）：标题 + 可选计划日期（默认未安排）；与笔记的关联在同一事务里提交。 */
  const openNewLinkedTaskPop = (noteId: string, anchorEl: HTMLElement): void => {
    closeFloat(false);
    const today = todayRef.current?.date ?? "";
    const next: FloatState = {
      kind: "linkedTask",
      anchor: anchorEl,
      noteId,
      today,
      text: "",
      date: null,
      error: "",
      mode: "form",
      onText: (text) => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "linkedTask") return;
        const updated: FloatState = { ...cur, text, error: "" };
        floatRef.current = updated;
        setFloat(updated);
      },
      onOpenDate: () => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "linkedTask") return;
        const updated: FloatState = { ...cur, mode: "date" };
        floatRef.current = updated;
        setFloat(updated);
      },
      onPickDate: (iso) => {
        const cur = floatRef.current;
        if (!cur || cur.kind !== "linkedTask") return;
        const updated: FloatState = { ...cur, date: iso, mode: "form" };
        floatRef.current = updated;
        setFloat(updated);
      },
      onSubmit: async () => {
        if (popBusyRef.current) return;
        const cur = floatRef.current;
        if (!cur || cur.kind !== "linkedTask") return;
        popBusyRef.current = true;
        try {
          let task: Task;
          try {
            task = await ipc.taskCreateLinked(cur.noteId, cur.text, cur.date);
          } catch (e) {
            const err = toIpcError(e);
            const latest = floatRef.current;
            if (latest && latest.kind === "linkedTask") {
              if (err.code === "validation" && err.field === "title") {
                const updated: FloatState = { ...latest, mode: "form", error: err.message };
                floatRef.current = updated;
                setFloat(updated);
                focusSoon(() => {
                  const el = document.querySelector<HTMLInputElement>(".float #pop-title");
                  el?.focus();
                  if (el) setCaretEnd(el);
                });
              } else {
                showError("创建任务失败", err.message);
              }
            } else {
              showError("创建任务失败", err.message);
            }
            return;
          }
          try {
            await refreshSnapshot();
          } catch (e) {
            showError("刷新数据失败", toIpcError(e).message);
          }
          closeFloat(false);
          await refreshViews();
          setNotice({
            kind: "info",
            title: `已创建「${task.title}」`,
            body: `${task.planned_date ? `计划日期为 ${fmtMD(task.planned_date)}` : "尚未安排日期"}，并关联到当前笔记`,
          });
          focusSoon(() => {
            if (focusFirst(`.page .link-chip-title[data-task-id="${task.id}"]`)) return;
            if (focusFirst(".page .note-links [data-action='new-task-from-note']")) return;
            focusFirst(".note-title-input");
          });
        } finally {
          popBusyRef.current = false;
        }
      },
      onClose: (restore) => closeFloat(restore),
    };
    floatRef.current = next;
    setFloat(next);
  };

  /** 笔记关联条的小圆勾：完成 / 重新打开关联任务（不离开笔记；完成不锁定笔记）。 */
  const toggleLinkedTask = async (taskId: string, done: boolean): Promise<void> => {
    if (pendingIds.current.has(taskId)) return;
    pendingIds.current.add(taskId);
    try {
      const task = await ipc.taskSetStatus(taskId, done);
      applyTask(task);
      await refreshViews();
    } catch (e) {
      showError(done ? "完成失败" : "重新打开失败", toIpcError(e).message);
    } finally {
      pendingIds.current.delete(taskId);
    }
    focusSoon(() => {
      focusFirst(`.page .link-chip input[data-chip-toggle="${taskId}"]`);
    });
  };

  /** 解除关联确认（7.4-4、5.3-2）：只解除关系，不删对象、不改正文。 */
  const confirmUnlink = (taskId: string): void => {
    const noteId = noteRef.current.id;
    if (!noteId) return;
    const task = taskById(taskId);
    if (!task) return;
    const noteTitle = displayTitle(noteRef.current.title);
    const taskTitle = task.title;
    openSheet({
      title: "解除关联？",
      body: (
        <p>
          只解除「<strong>{taskTitle}</strong>」与「<strong>{noteTitle}</strong>」之间的关联。不删除任务或笔记，也不修改笔记正文。
        </p>
      ),
      autofocus: "cancel",
      actions: [
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "解除关联", kind: "primary", action: "ok" },
      ],
      onAction: async (action) => {
        if (action !== "ok") return;
        try {
          await ipc.linkRemove(taskId, noteId);
          await refreshSnapshot();
          setNotice({ kind: "info", title: "已解除关联", body: "任务和笔记都还在。" });
          const remaining = (snapshotRef.current?.links ?? []).find((l) => l.note_id === noteId);
          focusSoon(() => {
            if (
              remaining &&
              focusFirst(`.page .link-chip[data-link-chip="${remaining.task_id}"] .ibtn[data-action='unlink']`)
            ) {
              return true;
            }
            if (focusFirst(".page .note-links [data-action='link-existing']")) return true;
            return false;
          });
        } catch (e) {
          showError("解除关联失败", toIpcError(e).message);
        }
      },
    });
  };

  /** 在笔记页打开任务详情（独立层）或替换当前层里的任务；有未保存修改先三选。 */
  const openTaskLayer = (taskId: string, triggerSel: string): void => {
    const current = detailRef.current;
    if (current && current.id === taskId) {
      focusDetailTitle();
      return;
    }
    const load = (): void => loadDetail(taskId, triggerSel);
    if (current && detailDirtyRef.current) askDetailDiscard(load, false);
    else load();
  };

  /** 任务详情里点击关联笔记：进入该笔记（来源 = 该任务）；笔记页上的详情层则收起后进入。 */
  const openLinkedNote = (taskId: string, noteId: string): void => {
    const d = detailRef.current;
    if (!d || d.id !== taskId) return;
    const onNotesLayer = pageRef.current === "notes";
    const proceed = (): void => {
      if (onNotesLayer) {
        if (noteRef.current.id === noteId) {
          // 点的就是当前这篇：收起详情层，回到笔记与对应的关联胶囊。
          detailTriggerRef.current = null;
          detailRef.current = null;
          setDetail(null);
          focusSoon(() => {
            if (focusFirst(`.page .link-chip-title[data-task-id="${taskId}"]`)) return;
            focusFirst(".page .note-title-input");
          });
          return;
        }
        detailTriggerRef.current = null;
        detailRef.current = null;
        setDetail(null);
        withNoteGuard(() => {
          loadNoteFromTask(taskId, noteId, null);
          focusSoon(() => {
            focusFirst(".page .note-title-input");
          });
        });
      } else {
        withNoteGuard(() => {
          applySwitch("notes");
          loadNoteFromTask(taskId, noteId, null);
          focusSoon(() => {
            focusFirst(".page .note-title-input");
          });
        });
      }
    };
    if (detailDirtyRef.current) askDetailDiscard(proceed, false);
    else proceed();
  };

  /** 笔记页来源返回：恢复暂存搜索，并把来源任务详情作为独立层打开（不离开笔记）。 */
  const backToOriginTask = (): void => {
    const origin = noteOriginRef.current;
    if (!origin) return;
    if (!taskById(origin.taskId)) return;
    const stashed = noteStashRef.current;
    if (stashed.trim() !== "") {
      noteStashRef.current = "";
      applyNotesQuery(stashed);
    }
    openTaskLayer(origin.taskId, '.page [data-action="note-origin-back"]');
  };

  /** 从任务新建笔记并关联（7.2）：新笔记默认取任务标题、正文为空；成功后进入笔记页并显示来源返回。 */
  const doCreateNoteFromTask = async (taskId: string): Promise<void> => {
    if (noteBusyRef.current) return;
    const task = taskById(taskId);
    if (!task) return;
    noteBusyRef.current = true;
    try {
      let note: Note;
      try {
        note = await ipc.noteCreate(task.title, "", taskId);
      } catch (e) {
        showError("新建笔记失败", toIpcError(e).message);
        return;
      }
      try {
        await refreshSnapshot();
      } catch (e) {
        showError("刷新数据失败", toIpcError(e).message);
      }
      closeFloat(false);
      if (pageRef.current !== "notes") {
        applySwitch("notes");
      } else if (detailRef.current) {
        // 笔记页上的详情层：收起层后再进入新笔记。
        detailTriggerRef.current = null;
        detailRef.current = null;
        setDetail(null);
      }
      loadNoteFromTask(taskId, note.id, "body");
      setNotice({
        kind: "info",
        title: `已新建笔记并关联到「${task.title}」`,
        body: "标题可以随时修改。",
      });
    } finally {
      noteBusyRef.current = false;
    }
  };

  const createNoteFromTask = (taskId: string): void => {
    const run = (): void => {
      withNoteGuard(() => {
        void doCreateNoteFromTask(taskId);
      });
    };
    if (detailRef.current && detailDirtyRef.current) askDetailDiscard(run, false);
    else run();
  };

  // ---------- 移入回收站（确认面板） ----------
  const undoTaskTrash = async (id: string, title: string): Promise<void> => {
    try {
      const restored = await ipc.taskRestore(id);
      applyTask(restored);
      await refreshViews();
      setNotice({ kind: "info", title: `已恢复「${title}」`, body: "任务回到了原来的列表。" });
    } catch (e) {
      showError("撤销失败", toIpcError(e).message);
    }
  };

  const confirmTrash = (id: string): void => {
    const task = taskById(id);
    if (!task) return;
    const title = task.title;
    openSheet({
      title: "移入回收站？",
      body: (
        <p>
          「<strong>{title}</strong>」会从工作区隐藏，关联内容不会被删除。之后可以在回收站恢复。
        </p>
      ),
      autofocus: "cancel",
      actions: [
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "移入回收站", kind: "primary", action: "ok" },
      ],
      onAction: async (action) => {
        if (action !== "ok") return;
        try {
          const trashed = await ipc.taskTrash(id);
          applyTask(trashed);
          await refreshViews();
          if (detailRef.current?.id === id) {
            detailTriggerRef.current = null;
            setDetail(null);
          }
          setNotice({
            kind: "info",
            title: `已将「${title}」移入回收站`,
            actionLabel: "撤销",
            onAction: () => void undoTaskTrash(id, title),
          });
        } catch (e) {
          showError("移入回收站失败", toIpcError(e).message);
        }
      },
    });
  };

  const openTaskMenu = (id: string, anchor: HTMLElement): void => {
    const task = taskById(id);
    if (!task) return;
    const today = todayRef.current?.date ?? "";
    const items: MenuItem[] = [
      { label: "安排到今天", action: "today", disabled: task.planned_date === today },
      { label: "选择日期…", action: "pick" },
      { label: "取消安排", action: "unschedule", disabled: !task.planned_date },
      { label: "移入回收站", action: "trash", danger: true, separatorBefore: true },
    ];
    setFloat({
      kind: "menu",
      anchor,
      items,
      onSelect: (action) => {
        if (action === "today") {
          closeFloat(false);
          void doSetDate(id, today, { kind: "menu", id });
        } else if (action === "pick") {
          closeFloat(false);
          const target = rowAnchorFor(id) ?? anchor;
          const planned = taskById(id)?.planned_date ?? null;
          openCalendar(target, planned, (iso) => {
            void doSetDate(id, iso, { kind: "menu", id });
          });
        } else if (action === "unschedule") {
          closeFloat(false);
          void doSetDate(id, null, { kind: "menu", id });
        } else if (action === "trash") {
          closeFloat(false);
          confirmTrash(id);
        }
      },
      onClose: (restore) => closeFloat(restore),
    });
  };

  // ---------- 任务详情：编辑缓冲与未提交修改三选（AC-06） ----------
  const focusDetailTitle = (): void => {
    focusSoon(() => {
      const el = document.querySelector<HTMLTextAreaElement>(".detail [data-field='title']");
      if (!el || !isShown(el)) return false;
      el.focus();
      setCaretEnd(el);
      return true;
    });
  };

  const reallyCloseDetail = (restoreFocus: boolean): void => {
    const triggerSel = detailTriggerRef.current;
    detailTriggerRef.current = null;
    setDetail(null);
    if (restoreFocus) {
      focusSoon(() => {
        if (triggerSel && focusFirst(triggerSel)) return;
        if (pageRef.current === "notes") {
          if (focusFirst(".page .note-title-input")) return;
          if (focusFirst(".page .note-item")) return;
        }
        if (focusFirst(".page .row-title")) return;
        if (focusFirst(".page .plan-task-title")) return;
        if (focusFirst('.page [data-action="plan-schedule"]')) return;
        focusQrow();
      });
    }
  };

  const saveDraft = async (): Promise<boolean> => {
    const d = detailRef.current;
    if (!d) return true;
    try {
      const task = await ipc.taskUpdate(d.id, d.draftTitle, d.draftDescription);
      applyTask(task);
      await refreshViews();
      setDetail((prev) =>
        prev && prev.id === task.id
          ? { ...prev, draftTitle: task.title, draftDescription: task.description, errors: {} }
          : prev,
      );
      return true;
    } catch (e) {
      const err = toIpcError(e);
      if (err.code === "validation" && (err.field === "title" || err.field === "description")) {
        const field = err.field as "title" | "description";
        setDetail((prev) => (prev ? { ...prev, errors: { ...prev.errors, [field]: err.message } } : prev));
        focusSoon(() => {
          const el = document.querySelector<HTMLTextAreaElement>(`.detail [data-field="${field}"]`);
          el?.focus();
        });
        return false;
      }
      showError("保存失败", err.message);
      if (err.code === "not_found") {
        reallyCloseDetail(false);
        void refreshViews();
      }
      return false;
    }
  };

  const askDetailDiscard = (
    next: () => void,
    restoreFocus = true,
    onCancel?: () => void,
  ): void => {
    const d = detailRef.current;
    if (!d) {
      next();
      return;
    }
    const name = d.draftTitle.trim() || "未命名任务";
    openSheet({
      title: "保存修改？",
      body: (
        <p>
          「<strong>{name}</strong>」有尚未保存的修改。
        </p>
      ),
      autofocus: "cancel",
      actions: [
        { label: "不保存", kind: "ghost", action: "discard", lead: true },
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "保存", kind: "primary", action: "save" },
      ],
      onAction: async (action) => {
        if (action === "cancel") {
          onCancel?.();
          return;
        }
        if (action === "save") {
          const ok = await saveDraft();
          if (!ok) return false;
        }
        reallyCloseDetail(restoreFocus);
        next();
      },
    });
  };

  const loadDetail = (id: string, triggerSel: string): void => {
    const task = taskById(id);
    if (!task) return;
    detailTriggerRef.current = triggerSel;
    setFloat(null);
    setDetail({ id, draftTitle: task.title, draftDescription: task.description, errors: {} });
    focusDetailTitle();
  };

  const openTask = (id: string, trigger: HTMLElement): void => {
    const current = detailRef.current;
    if (current && current.id === id) {
      focusDetailTitle();
      return;
    }
    const triggerSel = `.page [data-open-id="${trigger.dataset.openId ?? id}"]`;
    if (current && detailDirtyRef.current) {
      askDetailDiscard(() => loadDetail(id, triggerSel));
    } else {
      loadDetail(id, triggerSel);
    }
  };

  const closeDetail = (): void => {
    if (!detailRef.current) return;
    if (detailDirtyRef.current) askDetailDiscard(() => reallyCloseDetail(true));
    else reallyCloseDetail(true);
  };

  const cancelDetailEdit = (): void => {
    const task = taskById(detailRef.current?.id);
    if (!task) return;
    setDetail((prev) =>
      prev ? { ...prev, draftTitle: task.title, draftDescription: task.description, errors: {} } : prev,
    );
    focusSoon(() => {
      const el = document.querySelector<HTMLTextAreaElement>(".detail [data-field='title']");
      el?.focus();
    });
  };

  const toggleDetail = async (): Promise<void> => {
    const id = detailRef.current?.id;
    if (!id) return;
    const task = taskById(id);
    if (!task) return;
    const nextDone = task.status !== "done";
    if (pendingIds.current.has(id)) return;
    pendingIds.current.add(id);
    try {
      const updated = await ipc.taskSetStatus(id, nextDone);
      applyTask(updated);
      await refreshViews();
    } catch (e) {
      showError(nextDone ? "完成失败" : "重新打开失败", toIpcError(e).message);
    } finally {
      pendingIds.current.delete(id);
    }
    focusSoon(() => {
      focusFirst(".detail [data-detail-toggle-btn]");
    });
  };

  // ---------- 任务页筛选与内联新建行 ----------
  const changeFilter = (next: TaskQuery): void => {
    setFilter(next);
  };

  const clearSearch = (): void => {
    setFilter((f) => ({ ...f, search: "" }));
    focusSoon(() => {
      focusFirst("#tasks-q");
    });
  };

  const clearAll = (): void => {
    setFilter({ ...DEFAULT_FILTER });
    focusSoon(() => {
      focusFirst("#tasks-q");
    });
  };

  const openTasksQrow = (): void => {
    setQrowTasks((q) => ({ ...q, open: true }));
    focusSoon(focusQrow);
  };

  const closeTasksQrow = (): void => {
    setQrowTasks({ open: false, text: "", date: null, dateCleared: false, err: "" });
    focusSoon(() => {
      focusFirst('.page [data-action="new-task"]');
    });
  };

  const onQrowPickDate = (anchor: HTMLElement): void => {
    openCalendar(anchor, qrowTasksRef.current.date, (iso) => {
      setQrowTasks((q) => ({ ...q, date: iso, dateCleared: false, err: "" }));
      focusSoon(() => {
        focusFirst(".page [data-qrow-date]");
      });
    });
  };

  const onQrowClearDate = (): void => {
    setQrowTasks((q) => ({ ...q, date: null, dateCleared: true, err: "" }));
    focusSoon(() => {
      focusFirst(".page [data-qrow-date]");
    });
  };

  // ---------- 设置窗口入口（S6） ----------
  const openSettingsWindow = (view: string | null = null, trashKind: string | null = null): void => {
    void ipc.openSettings(view, trashKind).catch((e: unknown) => showError("无法打开设置", toIpcError(e).message));
  };

  /** 设置窗口恢复 / 永久删除对象后（workspace-changed 事件）：重新读快照并按当前页刷新列表。 */
  const applyExternalWorkspaceChange = async (): Promise<void> => {
    try {
      await refreshSnapshot();
      await refreshViews();
      if (pageRef.current === "notes") await refreshNotes();
    } catch (e) {
      showError("刷新数据失败", toIpcError(e).message);
    }
  };

  /** 回应设置窗口的保存请求：true 继续备份 / 恢复，false 取消。 */
  const respondFlush = (requestId: number, allowed: boolean): void => {
    if (pendingFlushRef.current === requestId) pendingFlushRef.current = null;
    void ipc.flushRespond(requestId, allowed).catch(() => {});
  };

  /**
   * 设置窗口开始备份 / 恢复前的跨窗口 flushOrAsk()（技术方案 5.4）：
   * 主窗口有未提交的任务详情修改或未保存的笔记时，先弹保存 / 放弃 / 取消；
   * 保存成功或放弃后继续，取消则让设置窗口中止备份 / 恢复。
   */
  const handleFlushRequest = (requestId: number): void => {
    const respond = (allowed: boolean): void => respondFlush(requestId, allowed);
    const proceedWithNote = (): void => {
      const cur = noteRef.current;
      if (pageRef.current === "notes" && cur.id && (cur.save !== "saved" || cur.limit !== "")) {
        void flushNote().then((ok) => {
          if (ok) respond(true);
          else askNoteUnsaved(() => respond(true), () => respond(false));
        });
      } else {
        respond(true);
      }
    };
    const detailDirtyNow = !!detailRef.current && detailDirtyRef.current;
    const noteDirtyNow =
      pageRef.current === "notes" &&
      !!noteRef.current.id &&
      (noteRef.current.save !== "saved" || noteRef.current.limit !== "");
    if (!detailDirtyNow && !noteDirtyNow) {
      respond(true);
      return;
    }
    pendingFlushRef.current = requestId;
    void ipc.focusMainWindow().catch(() => {});
    if (detailDirtyNow) {
      askDetailDiscard(() => proceedWithNote(), true, () => respond(false));
    } else {
      proceedWithNote();
    }
  };

  /** 恢复成功后（workspace-restored 事件）：清空详情 / 笔记会话与筛选，重读数据并回到今日页。 */
  const applyExternalRestore = async (): Promise<void> => {
    if (startupRef.current?.recovery_required) return; // 恢复向导自行完成切换
    clearNoteTimer();
    noteVerRef.current++;
    noteLoadSeqRef.current++;
    clearNoteOrigin();
    noteRef.current = EMPTY_NOTE_SESSION;
    setNoteSession(EMPTY_NOTE_SESSION);
    detailRef.current = null;
    setDetail(null);
    detailTriggerRef.current = null;
    floatRef.current = null;
    setFloat(null);
    sheetRef.current = null;
    setSheet(null);
    setSheetOut(null);
    pendingFlushRef.current = null;
    setCollapsedDone(true);
    setQrowToday(EMPTY_QROW);
    setQrowTasks({ open: false, text: "", date: null, dateCleared: false, err: "" });
    setQrowPlan({ text: "", err: "" });
    filterRef.current = DEFAULT_FILTER;
    setFilter(DEFAULT_FILTER);
    notesQueryRef.current = "";
    setNotesQuery("");
    setNoteHits(null);
    setActiveNotebookId(null);
    setActiveTagId(null);
    setDateFilter(NO_DATE_FILTER);
    setPage("today");
    pageRef.current = "today";
    try {
      const [ws, tv] = await Promise.all([ipc.workspaceSnapshot(), ipc.viewToday()]);
      snapshotRef.current = ws;
      setSnapshot(ws);
      setTodayView(tv);
      // 恢复替换了整个库（含 meta）：已保存的搜索跟着回到备份里的那份
      void ipc
        .savedSearchesGet()
        .then((text) => {
          const list = parseSavedSearches(text);
          savedSearchesRef.current = list;
          setSavedSearches(list);
        })
        .catch(() => {
          // 忽略：按当前内存清单处理
        });
      setNotice({ kind: "info", title: "已从备份恢复", body: "当前数据是备份时的内容。" });
    } catch (e) {
      showError("刷新数据失败", toIpcError(e).message);
    }
  };

  const finishRecovery = (): void => {
    const cleared: StartupStatus = { recovery_required: false, quarantined_files: [] };
    startupRef.current = cleared;
    setStartup(cleared);
    void applyExternalRestore();
  };

  // ---------- 页面切换（详情有未提交修改时先走三选） ----------
  const applySwitch = (next: PageId): void => {
    setNotice(null);
    floatRef.current = null;
    setFloat(null);
    if (next !== "notes") clearNoteOrigin();
    if (detailRef.current) {
      detailTriggerRef.current = null;
      setDetail(null);
    }
    detailRef.current = null;
    setPage(next);
    pageRef.current = next;
    if (next === "today") {
      void ipc
        .viewToday()
        .then(setTodayView)
        .catch((e: unknown) => showError("读取今日失败", toIpcError(e).message));
    } else if (next === "tasks") {
      void refreshTasks(filterRef.current);
    } else if (next === "plan") {
      const anchor = planAnchorRef.current || todayRef.current?.date || "";
      if (anchor && anchor !== planAnchorRef.current) {
        planAnchorRef.current = anchor;
        setPlanAnchor(anchor);
      }
      void refreshPlan(planViewRef.current, anchor);
    } else if (next === "notes") {
      void refreshNotes();
    } else if (next === "review") {
      const anchor = reviewAnchorRef.current || todayRef.current?.date || "";
      if (anchor && anchor !== reviewAnchorRef.current) {
        reviewAnchorRef.current = anchor;
        setReviewAnchor(anchor);
      }
      void refreshReview(reviewRangeRef.current, anchor);
    }
  };

  const switchPage = (next: PageId): void => {
    if (next === pageRef.current) return;
    const proceed = (): void => {
      if (detailRef.current && detailDirtyRef.current) {
        askDetailDiscard(() => applySwitch(next), false);
      } else {
        applySwitch(next);
      }
    };
    // 离开笔记页前先完成待保存内容的保存；失败时弹三选，不静默离开（技术方案 5.4）。
    withNoteGuard(proceed);
  };

  /** 聚焦当前页的快速录入行；目标还没出现时返回 false（留给下一次提交重试）。 */
  const focusQrowInput = (): boolean => {
    const el = document.querySelector<HTMLInputElement>(".page [data-qrow-input]");
    if (!el || !isShown(el)) return false;
    el.focus();
    setCaretEnd(el);
    return true;
  };

  /** 修饰键快捷键的动作落地（技术方案 §25.4）；清单在 keymap.ts，这里负责分发。
   *  注意 `focusSoon` 排的动作只在渲染提交之后执行：不改状态的分支必须直接聚焦，否则什么都不会发生。 */
  const runShortcut = (action: ShortcutAction): void => {
    if (action === "new-task") {
      // 今日 / 任务 / 计划页：聚焦快速录入行（任务页的新建行要先展开）；其它页先切到今日（经离开保护）。
      const current = pageRef.current;
      if (current === "tasks") openTasksQrow();
      else if (current === "today" || current === "plan") {
        // 录入行已经在页面上：直接聚焦。
        if (!focusQrowInput()) focusSoon(focusQrowInput);
      } else {
        switchPage("today");
        focusSoon(focusQrowInput);
      }
      return;
    }
    if (action === "toggle-note-mode") {
      const session = noteRef.current;
      if (pageRef.current === "notes" && session.id) changeNoteMode(session.mode === "edit" ? "preview" : "edit");
      return;
    }
    if (action === "focus-search") {
      const current = pageRef.current;
      if (current !== "tasks" && current !== "notes") {
        switchPage("tasks");
        focusSoon(() => focusFirst("#tasks-q"));
        return;
      }
      // 各页面始终挂在 DOM 里（非活动页只是隐藏），按 id 直接定位当前页的搜索框。
      focusFirst(current === "notes" ? "#notes-q" : "#tasks-q");
      return;
    }
    if (action === "open-palette") {
      openPalette();
      return;
    }
    switchPage(action.slice("goto:".length) as PageId);
  };

  // ---------- 命令面板（技术方案 §26.1） ----------
  /** 面板本身的按键、搜索与列表在 ui/src/palette；这里只负责打开、收起，以及选中之后做什么。 */
  const openPalette = (): void => {
    paletteRestoreRef.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setPaletteOpen(true);
  };

  /** 收起面板；`restoreFocus` 为真时把焦点还给打开它的入口（执行命令时不还，由命令自己决定焦点去哪）。 */
  const closePalette = (restoreFocus: boolean): void => {
    setPaletteOpen(false);
    if (!restoreFocus) return;
    const target = paletteRestoreRef.current;
    if (!target || !target.isConnected) return;
    focusSoon(() => {
      target.focus();
      return true;
    });
  };

  /** 侧栏「命令面板」按钮：从面板打开的任务详情关闭后，焦点回到这里。 */
  const PALETTE_TRIGGER = "#palette-trigger";

  const pickPalette = (item: PaletteItem): void => {
    // 先收起面板再执行：命令里的聚焦、切页与离开保护的询问都不会被面板挡住。
    closePalette(false);
    if (item.kind === "command") {
      item.run();
    } else if (item.kind === "task") {
      // 任务详情在哪个页面都能打开（详情层是全局的），不切页。
      openTaskLayer(item.id, PALETTE_TRIGGER);
    } else {
      openReviewNote(item.id);
    }
  };

  const openCaptureWindow = (): void => {
    void ipc.captureOpen().catch((e: unknown) => {
      showError("无法打开快速捕获", toIpcError(e).message);
    });
  };

  const paletteCommands = buildPaletteCommands({
    gotoPage: (next) => switchPage(next),
    newTask: () => runShortcut("new-task"),
    newNote: createNote,
    openCapture: openCaptureWindow,
    focusSearch: () => runShortcut("focus-search"),
    setTheme: (theme) => {
      void ipc.themeSet(theme).catch((e: unknown) => {
        showError("切换外观失败", toIpcError(e).message);
      });
    },
    openSettings: (view) => openSettingsWindow(view),
    createSnapshotNow: () => {
      setNotice(null);
      void ipc
        .autoBackupRunNow()
        .then(() => setNotice({ kind: "info", title: "本地快照已创建" }))
        .catch((e: unknown) => {
          showError("创建本地快照失败", toIpcError(e).message);
        });
    },
    openShortcuts: () => setShortcutsOpen(true),
    saveCurrentSearch: openSaveSearchSheet,
    manageSavedSearches: openSavedSearchesManager,
  });

  // ---------- 全局键盘 ----------
  // 分派逻辑在 globalKeys.ts（技术方案 §25.7）：这里只把「当前是什么局面、能做什么动作」交出去。
  const handleGlobalKeyDown = (e: KeyboardEvent): void => {
    const currentFloat = floatRef.current;
    handleGlobalKey(e, {
      shortcutsOpen,
      paletteOpen,
      confirmations: agentConfirmsRef.current,
      float: currentFloat
        ? { kind: currentFloat.kind, mode: "mode" in currentFloat ? currentFloat.mode : undefined }
        : null,
      sheetOpen: sheetRef.current !== null,
      detailOpen: detailRef.current !== null,
      page: pageRef.current,
      answerAgentConfirm,
      closeFloat,
      closeSheet,
      closeDetail,
      openShortcuts: () => setShortcutsOpen(true),
      runShortcut,
    });
  };

  // ---------- 窗口关闭：详情未提交三选（产品 7.6）；笔记先完成待保存内容（技术方案 5.4） ----------
  // 关闭去向由设置「关闭主窗口时收进托盘」决定（技术方案 §23）：开 → 处理完未保存内容后隐藏窗口
  // （应用留在托盘）；关 → 销毁窗口，应用随之退出。托盘菜单「退出」固定走销毁。
  const destroyWindow = (): void => {
    // 销毁前把窗口位置 / 大小写进 meta（技术方案 §34）：托盘「退出」走销毁路径，
    // 窗口没了以后事件侧的保存读不到窗口。保存失败不拦退出（防抖保存通常已留有最近位置）。
    void (async () => {
      try {
        await ipc.windowGeometrySave();
      } catch {
        // 同下
      }
      getCurrentWindow().destroy();
    })();
  };
  const hideToTray = (): void => {
    void (async () => {
      try {
        await ipc.windowGeometrySave();
      } catch {
        // 保存失败不拦收进托盘
      }
      try {
        await getCurrentWindow().hide();
      } catch (e: unknown) {
        // 收进托盘失败（不应发生）：未保存内容已经处理完，退回到与「开关关闭」相同的销毁，不让关闭按钮失效。
        console.warn("收进托盘失败，改为退出", e);
        getCurrentWindow().destroy();
      }
    })();
  };
  /** 详情未提交 → 三选；笔记未保存 → 先保存，失败再三选；都处理完再执行 finish。可能弹出面板等待用户选择。 */
  const settleBeforeClose = (finish: () => void): void => {
    if (detailRef.current && detailDirtyRef.current) {
      askDetailDiscard(finish, false);
      return;
    }
    const note = noteRef.current;
    if (pageRef.current === "notes" && note.id && (note.save !== "saved" || note.limit !== "")) {
      void flushNote().then((ok) => {
        if (ok) finish();
        else askNoteUnsaved(finish);
      });
      return;
    }
    finish();
  };
  const onCloseRequested = (event: { preventDefault(): void }): void => {
    // 必须在任何异步处理之前同步阻止默认关闭；收尾统一由 settleBeforeClose 完成（隐藏或销毁）。
    event.preventDefault();
    // 恢复向导期间不收进托盘：数据打不开时留在后台没有意义，关闭即退出（与向导自己的「退出」按钮一致）。
    const inRecovery = startupRef.current?.recovery_required === true;
    settleBeforeClose(!inRecovery && closeToTrayRef.current ? hideToTray : destroyWindow);
  };
  /** 托盘菜单「退出」：与关闭窗口相同的未保存内容处理，但结尾固定是销毁窗口。 */
  const quitRequested = (): void => {
    settleBeforeClose(destroyWindow);
  };
  // 托盘菜单动作（应用壳已先把窗口叫到前台）。
  const onTrayAction = (action: TrayAction): void => {
    if (action.action === "quit") {
      quitRequested();
      return;
    }
    // 恢复向导期间不切换页面（向导有自己的退出按钮）。
    if (startupRef.current?.recovery_required) return;
    if (action.action === "quick-add") {
      switchPage("today");
      // 切页可能先经过离开保护；目标没挂载时保留到下一次提交再聚焦。
      focusSoon(() => focusFirst(".page [data-qrow-input]"));
      return;
    }
    switchPage(action.page);
  };
  handlersRef.current.keydown = handleGlobalKeyDown;
  handlersRef.current.onCloseRequested = onCloseRequested;
  handlersRef.current.trayAction = onTrayAction;
  handlersRef.current.workspaceChanged = () => {
    void applyExternalWorkspaceChange();
  };
  handlersRef.current.flushRequest = (id: number) => handleFlushRequest(id);
  handlersRef.current.restored = () => {
    void applyExternalRestore();
  };
  handlersRef.current.confirmation = (info: AgentConfirmation) => {
    setAgentConfirms((prev) => (prev.some((item) => item.id === info.id) ? prev : [...prev, info]));
  };
  handlersRef.current.confirmationClosed = (id: string) => {
    setAgentConfirms((prev) => prev.filter((item) => item.id !== id));
  };

  // ---------- 副作用 ----------
  useEffect(() => {
    let cancelled = false;
    setLoadError(null);
    void (async () => {
      try {
        // 启动只取首屏需要的快照与今日投影；任务页投影在切换到任务页时再取（避免一启动就传一万行）。
        const [ws, tv] = await Promise.all([ipc.workspaceSnapshot(), ipc.viewToday()]);
        if (cancelled) return;
        loadedRef.current = true;
        setSnapshot(ws);
        setTodayView(tv);
      } catch (e) {
        if (!cancelled) setLoadError(toIpcError(e).message);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [reloadKey]);

  useEffect(() => {
    if (!loadedRef.current) return;
    void refreshTasks(filter);
    // 只在筛选条件变化时重新请求投影。
  }, [filter]);

  // 关联区投影（口径在 core）：快照变化（写命令提交 / 关联变化）或当前对象变化时重新读取。
  useEffect(() => {
    if (!snapshot || !detailLinkId) {
      setTaskLinks(null);
      return;
    }
    let cancelled = false;
    void ipc
      .viewTaskLinks(detailLinkId)
      .then((view) => {
        if (!cancelled) setTaskLinks({ taskId: detailLinkId, view });
      })
      .catch((e: unknown) => {
        if (!cancelled) showError("读取关联笔记失败", toIpcError(e).message);
      });
    return () => {
      cancelled = true;
    };
  }, [snapshot, detailLinkId]);

  useEffect(() => {
    const id = noteSession.id;
    if (!snapshot || !id) {
      setNoteLinks(null);
      return;
    }
    let cancelled = false;
    void ipc
      .viewNoteLinks(id)
      .then((view) => {
        if (!cancelled) setNoteLinks({ noteId: id, view });
      })
      .catch((e: unknown) => {
        if (!cancelled) showError("读取关联任务失败", toIpcError(e).message);
      });
    return () => {
      cancelled = true;
    };
  }, [snapshot, noteSession.id]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => handlersRef.current.keydown(e);
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  // 在线升级状态：启动时读取一次，之后由 update-status 事件推送（自动检查 / 下载 / 安装进度）。
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    listen<UpdateStatus>("update-status", (event) => {
      setUpdateStatus(event.payload);
      if (event.payload.state !== "error") setUpdateDismissed(false);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((e: unknown) => {
        console.warn("注册更新状态监听失败", e);
      });
    void ipc
      .updatesGetStatus()
      .then((status) => {
        if (!disposed) setUpdateStatus(status);
      })
      .catch(() => {
        // 读取失败不影响主流程
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    getCurrentWindow()
      .onCloseRequested(async (event) => {
        handlersRef.current.onCloseRequested(event);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((e: unknown) => {
        console.warn("注册关闭请求监听失败", e);
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // 「关闭主窗口时收进托盘」：启动时读取一次；设置窗口改动后经 tray-close-changed 同步。
  // 读取完成前按默认（开）处理；若事件先于读取结果到达，以事件为准（读取结果不再覆盖）。
  useEffect(() => {
    let disposed = false;
    let changedByEvent = false;
    let unlisten: (() => void) | null = null;
    listen<boolean>("tray-close-changed", (event) => {
      changedByEvent = true;
      closeToTrayRef.current = event.payload === true;
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((e: unknown) => {
        console.warn("注册托盘设置监听失败", e);
      });
    void ipc
      .settingsGet()
      .then((info) => {
        if (!disposed && !changedByEvent) closeToTrayRef.current = info.close_to_tray;
      })
      .catch(() => {
        // 读取失败保持默认（开）
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // 笔记页布局记忆（技术方案 §34）：侧栏开合与笔记本栏宽度，启动读一次；读不到按默认。
  useEffect(() => {
    let disposed = false;
    void ipc
      .settingsGet()
      .then((info) => {
        if (disposed) return;
        if (info.notes_rail_open !== null) setRailOpen(info.notes_rail_open);
        if (info.notes_rail_width !== null) setRailWidthSaved(info.notes_rail_width);
      })
      .catch(() => {
        // 读取失败保持默认（matchMedia / 190）
      });
    return () => {
      disposed = true;
    };
  }, []);

  // 系统托盘菜单动作（新建任务 / 前往页面 / 退出）：载荷先经 parseTrayAction 校验。
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    listen<unknown>("tray-action", (event) => {
      const action = parseTrayAction(event.payload);
      if (action) handlersRef.current.trayAction(action);
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((e: unknown) => {
        console.warn("注册托盘动作监听失败", e);
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // 启动状态：数据无法正常打开时进入恢复向导（技术方案 7.5）。
  useEffect(() => {
    let cancelled = false;
    void ipc
      .startupStatus()
      .then((status) => {
        if (cancelled) return;
        startupRef.current = status;
        setStartup(status);
      })
      .catch(() => {
        if (cancelled) return;
        const normal: StartupStatus = { recovery_required: false, quarantined_files: [] };
        startupRef.current = normal;
        setStartup(normal);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // 设置窗口的保存请求 / 从备份恢复完成广播（S7）。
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
          console.warn("注册备份事件失败", e);
        });
    };
    track(listen<number>("flush-request", (event) => handlersRef.current.flushRequest(event.payload)));
    track(listen("workspace-restored", () => handlersRef.current.restored()));
    return () => {
      disposed = true;
      for (const fn of unsubs) fn();
    };
  }, []);

  // Agent 高风险操作确认：监听后端确认请求 / 超时关闭，并在启动时补取可能错过的待确认项。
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
          console.warn("注册 Agent 确认事件失败", e);
        });
    };
    track(
      listen<AgentConfirmation>("agent-confirmation", (event) => handlersRef.current.confirmation(event.payload)),
    );
    track(
      listen<string>("agent-confirmation-closed", (event) => handlersRef.current.confirmationClosed(event.payload)),
    );
    void ipc
      .agentPendingConfirmations()
      .then((list) => {
        if (disposed) return;
        setAgentConfirms((prev) => {
          const merged = [...prev];
          for (const item of list) {
            if (!merged.some((x) => x.id === item.id)) merged.push(item);
          }
          return merged;
        });
      })
      .catch(() => {
        // 后端尚未就绪或没有待确认项
      });
    return () => {
      disposed = true;
      for (const fn of unsubs) fn();
    };
  }, []);

  // 已保存的搜索（§33）：启动读一次 meta.saved_searches；读不到按空清单处理，不影响笔记页。
  useEffect(() => {
    let cancelled = false;
    void ipc
      .savedSearchesGet()
      .then((text) => {
        if (cancelled) return;
        const list = parseSavedSearches(text);
        savedSearchesRef.current = list;
        setSavedSearches(list);
      })
      .catch(() => {
        // 忽略：按空清单处理
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // 设置窗口里的恢复 / 永久删除会改共享数据：监听 workspace-changed 后重读快照与列表。
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    listen("workspace-changed", () => handlersRef.current.workspaceChanged())
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((e: unknown) => {
        console.warn("注册数据变更监听失败", e);
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // ---------- 笔记本与标签的派生（§31）：范围筛选纯客户端，排序仍在后端 ----------
  const notebooks = snapshot?.notebooks ?? EMPTY_NOTEBOOKS;
  const noteTags = snapshot?.tags ?? EMPTY_TAGS;
  const activeTagName = activeTagId ? (noteTags.find((t) => t.id === activeTagId)?.name ?? null) : null;
  const notesScope = useMemo<NoteScope>(
    () => ({ notebookId: activeNotebookId, tagName: activeTagName, date: dateFilter }),
    [activeNotebookId, activeTagName, dateFilter],
  );
  const todayStr = todayView?.date ?? "";
  const scopedNotesView = useMemo(
    () => (notesView ? { rows: filterNotes(notesView.rows, notesScope, todayStr) } : null),
    [notesView, notesScope, todayStr],
  );
  const scopedNoteHits = useMemo(
    () => (noteHits ? noteHits.filter((h) => noteInScope(h.note, notesScope, todayStr)) : null),
    [noteHits, notesScope, todayStr],
  );
  const notesScopeText = scopeLabel(notesScope, notebooks, noteTags);
  const notesDateLabel = dateFilterLabel(dateFilter, todayStr);
  const savedSearchState = useMemo<SavedSearchState>(
    () => ({ query: notesQuery.trim(), notebookId: activeNotebookId, tagName: activeTagName, date: dateFilter }),
    [notesQuery, activeNotebookId, activeTagName, dateFilter],
  );
  const scopedNotesCount =
    notesQueryRef.current.trim() !== ""
      ? (scopedNoteHits?.length ?? 0)
      : (scopedNotesView?.rows.length ?? 0);
  // 当前笔记的归属与标签（芯片条显示；快照字段，随 reloadStructure 同步）
  const sessionSummary =
    noteSession.id && snapshot
      ? (snapshot.notes.find((n) => n.id === noteSession.id) ?? null)
      : null;
  const sessionNotebookId = sessionSummary?.notebook_id ?? null;
  const sessionNotebookName = notebookNameOf(sessionSummary?.notebook_id, notebooks);
  const sessionTagsList = sessionSummary?.tags ?? EMPTY_TAG_NAMES;
  // ---------- 渲染 ----------
  if (startup === null) {
    return (
      <>
        <Sprite />
        <div className="boot-screen" aria-busy="true" />
      </>
    );
  }
  if (startup.recovery_required) {
    return <RecoveryWizard quarantined={startup.quarantined_files} onRestored={finishRecovery} />;
  }
  const today = todayView?.date ?? "";
  const pageNotice: Notice | null = loadError
    ? {
        kind: "error",
        title: "无法读取本机数据",
        body: loadError,
        actionLabel: "重试",
        onAction: retryLoad,
      }
    : notice;
  const closeNotice = (): void => {
    setNotice(null);
    if (loadError) setLoadError(null);
  };

  const counts = {
    today: todayView ? todayView.due.length + todayView.carried.length : 0,
    tasks: snapshot
      ? snapshot.tasks.filter((t) => t.deleted_at === null && t.status === "todo").length
      : (tasksView?.open_count ?? 0),
    notes: snapshot ? snapshot.notes.filter((n) => n.deleted_at === null).length : 0,
  };


  const hasDetail = !!detail && !!detailTask;
  const detailId = detail?.id ?? null;
  const originTask =
    noteOrigin && snapshot && noteSession.id === noteOrigin.noteId
      ? (snapshot.tasks.find((t) => t.id === noteOrigin.taskId && t.deleted_at === null) ?? null)
      : null;
  const noteLinksView = noteLinks && noteLinks.noteId === noteSession.id ? noteLinks.view : null;
  const taskLinksView = taskLinks && detailId && taskLinks.taskId === detailId ? taskLinks.view : null;

  let pageContent: ReactNode;
  if (page === "today") {
    pageContent = (
      <TodayPage
        view={todayView}
        hasDetail={hasDetail}
        collapsedDone={collapsedDone}
        onToggleCollapsedDone={() => setCollapsedDone((c) => !c)}
        qrow={{ text: qrowToday.text, error: qrowToday.err }}
        onQrowText={(v) => setQrowToday((q) => ({ ...q, text: v, err: "" }))}
        onQrowSubmit={() => void submitQuickAdd("today")}
        onToggle={(id, done) => void doToggleRow(id, done)}
        onOpen={openTask}
        onMenu={openTaskMenu}
        onNavigateTasks={() => switchPage("tasks")}
        notice={pageNotice}
        onCloseNotice={closeNotice}
      />
    );
  } else if (page === "tasks") {
    pageContent = (
      <TasksPage
        view={tasksView}
        filter={filter}
        today={today}
        hasDetail={hasDetail}
        qrow={qrowTasks}
        onFilterChange={changeFilter}
        onQrowText={(v) => setQrowTasks((q) => ({ ...q, text: v, err: "" }))}
        onQrowSubmit={() => void submitQuickAdd("tasks")}
        onQrowPickDate={onQrowPickDate}
        onQrowClearDate={onQrowClearDate}
        onQrowClose={closeTasksQrow}
        onNewTask={openTasksQrow}
        onClearSearch={clearSearch}
        onClearAll={clearAll}
        onToggle={(id, done) => void doToggleRow(id, done)}
        onOpen={openTask}
        onMenu={openTaskMenu}
        notice={pageNotice}
        onCloseNotice={closeNotice}
      />
    );
  } else if (page === "plan") {
    const planDayView = planAnchor && planDay && planDay.date === planAnchor ? planDay : null;
    const planWeekView = planAnchor && planWeek && planWeek.start === weekStart(planAnchor) ? planWeek : null;
    pageContent = (
      <PlanPage
        viewMode={planView}
        anchor={planAnchor || today}
        today={today}
        day={planDayView}
        week={planWeekView}
        hasDetail={hasDetail}
        qrow={{ text: qrowPlan.text, error: qrowPlan.err }}
        onQrowText={(v) => setQrowPlan((q) => ({ ...q, text: v, err: "" }))}
        onQrowSubmit={() => void submitQuickAdd("plan")}
        onViewChange={changePlanView}
        onShift={planShift}
        onPickDate={planPickDate}
        onToday={planToday}
        onAddTask={openPlanNewTask}
        onScheduleExisting={openSchedulePicker}
        onToggle={(id, done) => void doToggleRow(id, done)}
        onOpen={openTask}
        onMenu={openTaskMenu}
        notice={pageNotice}
        onCloseNotice={closeNotice}
      />
    );
  } else if (page === "notes") {
    pageContent = (
      <NotesPage
        today={today}
        query={notesQuery}
        view={scopedNotesView}
        hits={scopedNoteHits}
        totalNotes={counts.notes}
        scopeText={notesScopeText}
        scopedCount={scopedNotesCount}
        notebooks={notebooks}
        tags={noteTags}
        railOpen={railOpen}
        activeNotebookId={activeNotebookId}
        activeTagId={activeTagId}
        renamingNotebookId={renamingNotebookId}
        sessionNotebookId={sessionNotebookId}
        sessionNotebookName={sessionNotebookName}
        sessionTags={sessionTagsList}
        session={noteSession}
        notice={pageNotice}
        originTask={originTask}
        links={noteLinksView}
        onCloseNotice={closeNotice}
        onQueryChange={applyNotesQuery}
        onCompositionChange={setNotesComposing}
        onClearSearch={clearNotesSearch}
        onNewNote={createNote}
        onSelectNote={selectNote}
        onTitleChange={(v) => changeNoteField("title", v)}
        onBodyChange={(v) => changeNoteField("body", v)}
        onModeChange={changeNoteMode}
        onRetry={() => void performSave()}
        onNoteMenu={openNoteMenu}
        onNoteContextMenu={openNoteContextMenu}
        onNoteListContextMenu={openNoteListContextMenu}
        onOpenHistory={() => void openNoteHistory()}
        onPreviewClick={handlePreviewClick}
        onOriginBack={backToOriginTask}
        onOpenLinkedTask={(taskId) => {
          if (!taskById(taskId)) return;
          openTaskLayer(taskId, `.page .link-chip-title[data-task-id="${taskId}"]`);
        }}
        onToggleLinkedTask={(taskId, done) => void toggleLinkedTask(taskId, done)}
        onUnlinkTask={confirmUnlink}
        onLinkExisting={(anchor) => {
          const id = noteRef.current.id;
          if (id) openLinkPicker("task", id, anchor);
        }}
        onNewLinkedTask={(anchor) => {
          const id = noteRef.current.id;
          if (id) openNewLinkedTaskPop(id, anchor);
        }}
        onGotoTrash={() => openSettingsWindow("trash", "task")}
        onToggleRail={toggleNotesRail}
        initialRailWidth={railWidthSaved}
        onRailWidthCommit={(width) => {
          setRailWidthSaved(width);
          void ipc.notesLayoutSet(null, width).catch(() => {});
        }}
        onSelectNotebook={selectNotebookScope}
        onSelectTag={selectTagScope}
        onNotebookMenu={openNotebookMenu}
        onRailContextMenu={openRailContextMenu}
        onTagContextMenu={openTagContextMenu}
        onSavedSearchContextMenu={openSavedSearchContextMenu}
        onCreateNotebook={createNotebook}
        onRenameNotebook={renameNotebook}
        onRenameNotebookCancel={cancelRenameNotebook}
        onManageTags={openTagManager}
        onPickNotebook={(anchor) => openStructurePicker("notebook", anchor)}
        onPickTags={(anchor) => openStructurePicker("tag", anchor)}
        onRemoveTag={(tag) => {
          const id = noteRef.current.id;
          if (!id) return;
          const current = snapshotRef.current?.notes.find((n) => n.id === id)?.tags ?? [];
          void setNoteTags(
            id,
            current.filter((t) => t !== tag),
          );
        }}
        noteTitles={noteTitleMap}
        onOpenBacklink={openBacklink}
        onUnlinkNoteLink={unlinkNoteLink}
        onConvertMention={convertMention}
        dateFilter={dateFilter}
        dateLabel={notesDateLabel}
        onOpenDateFilter={openDateFilter}
        onClearDateFilter={clearDateFilter}
        savedSearches={savedSearches}
        savedState={savedSearchState}
        onApplySavedSearch={applySavedSearch}
        onSaveCurrentSearch={openSaveSearchSheet}
        onManageSavedSearches={openSavedSearchesManager}
      />
    );
  } else if (page === "agent") {
    // 助手页的对话切换与「更多」复用应用壳的弹出菜单（从触发点展开、Esc 收、方向键移动）。
    pageContent = (
      <AgentPage
        onOpenSettings={(view) => openSettingsWindow(view)}
        openMenu={(anchor, items, onSelect, label) =>
          setFloat({
            kind: "menu",
            anchor,
            label,
            items,
            onSelect: (action) => {
              closeFloat(false);
              onSelect(action);
            },
            onClose: (restore) => closeFloat(restore),
          })
        }
        onOpenNoteLink={openNoteLink}
        noteTitles={liveNoteTitles}
      />
    );
  } else {
    const rangeNow = today ? reviewRange(reviewRangeMode, reviewAnchor || today, today) : null;
    pageContent = (
      <ReviewPage
        today={today}
        rangeMode={reviewRangeMode}
        from={rangeNow?.from ?? ""}
        to={rangeNow?.to ?? ""}
        view={reviewView}
        hasDetail={hasDetail}
        notice={pageNotice}
        onCloseNotice={closeNotice}
        onRangeModeChange={changeReviewRange}
        onShift={(days) => reviewShift(days)}
        onReset={reviewReset}
        onOpenTask={openTask}
        onTaskMenu={openTaskMenu}
        onToggle={(id, done) => void doToggleRow(id, done)}
        onOpenNote={openReviewNote}
        onReschedule={reviewReschedule}
        onScheduleToday={reviewScheduleToday}
        onUnschedule={reviewUnschedule}
      />
    );
  }

  return (
    <>
      <Sprite />
      <div className="frame">
        <WindowControls />
        <div className="app">
          <Sidebar
            page={page}
            counts={counts}
            onNavigate={switchPage}
            onOpenSettings={() => openSettingsWindow()}
            onOpenShortcuts={() => setShortcutsOpen(true)}
            onOpenPalette={openPalette}
          />
          <main className="main">
            {pageContent}
            {detail && detailTask ? (
              <TaskDetail
                key={detail.id}
                task={detailTask}
                draftTitle={detail.draftTitle}
                draftDescription={detail.draftDescription}
                errors={detail.errors}
                dirty={detailDirty}
                today={today}
                isLayer={page === "notes"}
                links={taskLinksView}
                onDraftChange={(field, value) =>
                  setDetail((prev) =>
                    prev
                      ? {
                          ...prev,
                          draftTitle: field === "title" ? value : prev.draftTitle,
                          draftDescription: field === "description" ? value : prev.draftDescription,
                          errors: { ...prev.errors, [field]: undefined },
                        }
                      : prev,
                  )
                }
                onSave={() => void saveDraft()}
                onCancel={cancelDetailEdit}
                onClose={closeDetail}
                onToggle={() => void toggleDetail()}
                onDateToday={() => {
                  if (detailId) void doSetDate(detailId, today, { kind: "detailPick" });
                }}
                onDateClear={() => {
                  if (detailId) void doSetDate(detailId, null, { kind: "detailPick" });
                }}
                onDatePick={(anchor) =>
                  openCalendar(anchor, detailTask.planned_date, (iso) => {
                    const id = detailRef.current?.id;
                    if (id) void doSetDate(id, iso, { kind: "detailPick" });
                  })
                }
                onTrash={() => {
                  if (detailId) confirmTrash(detailId);
                }}
                onOpenNote={(noteId) => {
                  const id = detailRef.current?.id;
                  if (id) openLinkedNote(id, noteId);
                }}
                onLinkExisting={(anchor) => {
                  const id = detailRef.current?.id;
                  if (id) openLinkPicker("note", id, anchor);
                }}
                onNewNote={() => {
                  const id = detailRef.current?.id;
                  if (id) createNoteFromTask(id);
                }}
                onGotoTrash={() => openSettingsWindow("trash", "note")}
              />
            ) : null}
          </main>
        </div>
        {(agentConfirms[0] ?? null) ? (
          (() => {
            const confirm = agentConfirms[0] as AgentConfirmation;
            const purge = confirm.tool.startsWith("purge_");
            return (
              <div className="sheet-host">
                <SheetView
                  model={{
                    title: confirm.source === "mcp" ? "MCP 客户端请求执行操作" : "助手请求执行操作",
                    body: (
                      <>
                        <p>
                          <strong>{confirm.title}</strong>
                        </p>
                        <p>{confirm.detail}</p>
                        <p className="meta">
                          {`来源：${confirm.source === "mcp" ? "本地 MCP 客户端" : "内置助手"} · 工具：${confirm.tool}`}
                        </p>
                      </>
                    ),
                    autofocus: "deny",
                    actions: [
                      { label: "拒绝", kind: "secondary", action: "deny" },
                      { label: purge ? "允许并永久删除" : "允许", kind: purge ? "danger" : "primary", action: "allow" },
                    ],
                    onAction: () => {},
                  }}
                  closing={false}
                  onAction={(action) => void answerAgentConfirm(confirm.id, action === "allow")}
                  onScrim={() => void answerAgentConfirm(confirm.id, false)}
                />
              </div>
            );
          })()
        ) : sheet || sheetOut ? (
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
        {paletteOpen ? (
          <CommandPalette commands={paletteCommands} onPick={pickPalette} onClose={closePalette} />
        ) : null}
        {updateStatus ? (
          <UpdateToast
            status={updateStatus}
            dismissed={updateDismissed}
            onDismiss={() => setUpdateDismissed(true)}
          />
        ) : null}
      </div>
      {float ? <FloatLayer float={float} /> : null}
    </>
  );
}
