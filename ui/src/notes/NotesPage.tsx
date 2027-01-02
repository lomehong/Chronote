// 笔记页（P-04，ui-design v0.3 §7.4）：三栏 = 笔记本 / 标签栏（§31，可收起） | 笔记列表 280 | 编辑器（占满余宽）。
// 列表、搜索、保存状态机、离开保护与关联操作由 App 编排；这里只负责呈现与输入。

import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import type { NoteLinksView, NoteListRow, NoteSearchHit, NotesView, NotebookSummary, TagSummary, Task } from "../shared/contract.ts";
import { autoGrow } from "../shared/dom.ts";
import { localDateOf, relDay } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { LoadingState } from "../shared/LoadingState.tsx";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { Segmented } from "../shared/Segmented.tsx";
import { charCount, saveStatusInfo, type NoteSaveState } from "./autosave.ts";
import { dateFilterActive, type NoteDateFilter } from "./noteFilter.ts";
import { projectListRows, type NoteListDisplayRow as ListRow } from "./listRows.ts";
import { describeSavedSearch, matchesSavedSearch, type SavedSearch, type SavedSearchState } from "./savedSearches.ts";
import { buildTagTree, type TagTreeNode } from "./tagTree.ts";
import type { MenuPoint } from "../shared/FloatLayer.tsx";
import { isContextMenuKey, menuPointFromMouse } from "./contextMenu.ts";

/** WebView2（Chromium 123+）支持 CSS `field-sizing: content`：textarea 高度随内容原生变化，不再用脚本测量。 */
const NATIVE_FIELD_SIZING = typeof CSS !== "undefined" && CSS.supports("field-sizing", "content");

/** 当前选中笔记的编辑会话（草稿 + 保存状态 + 预览缓存）。 */
export interface NoteSessionView {
  id: string | null;
  loaded: boolean;
  mode: "edit" | "preview";
  title: string;
  body: string;
  /** 最近一次成功写入本机的标题 / 正文（放弃未保存修改时恢复到这里） */
  baseTitle: string;
  baseBody: string;
  save: NoteSaveState;
  /** 本地上限提示（空串 = 未超限） */
  limit: string;
  previewHtml: string;
  /** previewHtml 对应的正文快照；与当前正文不同则需要重新渲染 */
  previewFor: string | null;
  previewError: string;
  previewPending: boolean;
  /** 预览里被降级的内容说明（图片 / 原始 HTML；表格自技术方案 §26.4 起正常渲染）；与 previewHtml 一同产生 */
  previewNotices: string[];
}

export const EMPTY_NOTE_SESSION: NoteSessionView = {
  id: null,
  loaded: false,
  mode: "edit",
  title: "",
  body: "",
  baseTitle: "",
  baseBody: "",
  save: "saved",
  limit: "",
  previewHtml: "",
  previewFor: null,
  previewError: "",
  previewPending: false,
  previewNotices: [],
};

type ContextMenuHandler = (anchor: HTMLElement, point?: MenuPoint) => void;
type ObjectContextMenuHandler = (id: string, anchor: HTMLElement, point?: MenuPoint) => void;

export interface NotesPageProps {
  today: string;
  query: string;
  view: NotesView | null;
  hits: NoteSearchHit[] | null;
  /** 未在回收站的笔记总数（侧栏计数；与筛选无关） */
  totalNotes: number;
  /** 当前范围文案（scopeLabel 算好；「全部笔记」「工作」「#核心」…）与范围内条数 */
  scopeText: string;
  scopedCount: number;
  /** 笔记本 / 标签（快照里的摘要，带活笔记计数）与当前范围 */
  notebooks: NotebookSummary[];
  tags: TagSummary[];
  railOpen: boolean;
  /** 当前范围（侧栏高亮与范围芯片用） */
  activeNotebookId: string | null;
  activeTagId: string | null;
  /** 正在就地重命名的笔记本 id；null = 没有（重命名入口在行内 more 菜单，App 打开） */
  renamingNotebookId: string | null;
  session: NoteSessionView;
  /** 当前笔记的笔记本 id 与名字（空 = 无归属的旧数据，显示默认）与标签 */
  sessionNotebookId: string | null;
  sessionNotebookName: string;
  sessionTags: string[];
  notice: Notice | null;
  /** 来源任务（从任务进入本笔记时仍在工作区）；null = 不显示来源返回 */
  originTask: Task | null;
  /** 关联条投影（view_note_links；null = 尚未加载） */
  links: NoteLinksView | null;
  onCloseNotice: () => void;
  onQueryChange: (q: string) => void;
  onCompositionChange: (composing: boolean) => void;
  onClearSearch: () => void;
  onNewNote: () => void;
  onSelectNote: (id: string) => void;
  onTitleChange: (value: string) => void;
  onBodyChange: (value: string) => void;
  onModeChange: (mode: "edit" | "preview") => void;
  onRetry: () => void;
  onNoteMenu: (anchor: HTMLElement) => void;
  onNoteContextMenu: ObjectContextMenuHandler;
  onNoteListContextMenu: ContextMenuHandler;
  onOpenHistory: () => void;
  onPreviewClick: (e: MouseEvent<HTMLDivElement>) => void;
  onOriginBack: () => void;
  onOpenLinkedTask: (taskId: string, trigger: HTMLElement) => void;
  onToggleLinkedTask: (taskId: string, done: boolean) => void;
  onUnlinkTask: (taskId: string) => void;
  onLinkExisting: (anchor: HTMLElement) => void;
  onNewLinkedTask: (anchor: HTMLElement) => void;
  onGotoTrash: () => void;
  // ---------- 笔记本 / 标签（§31） ----------
  onToggleRail: () => void;
  /** 笔记本栏宽度记忆（§34）：上次退出时的宽度；null = 未设置，用默认 190 */
  initialRailWidth: number | null;
  /** 拖宽结束（松开分隔线）后提交一次，App 写 meta 记忆 */
  onRailWidthCommit: (width: number) => void;
  onSelectNotebook: (id: string | null) => void;
  onSelectTag: (id: string | null) => void;
  onNotebookMenu: ObjectContextMenuHandler;
  onRailContextMenu: ContextMenuHandler;
  onTagContextMenu: ObjectContextMenuHandler;
  onSavedSearchContextMenu: ObjectContextMenuHandler;
  /** 返回错误文案（null = 成功；成功后 App 刷新快照） */
  onCreateNotebook: (name: string) => Promise<string | null>;
  onRenameNotebook: (id: string, name: string) => Promise<string | null>;
  onRenameNotebookCancel: () => void;
  onManageTags: () => void;
  onPickNotebook: (anchor: HTMLElement) => void;
  onPickTags: (anchor: HTMLElement) => void;
  onRemoveTag: (tag: string) => void;
  // ---------- 笔记互链与提及（§33） ----------
  /** 反向链接 / 提及里显示对面笔记的标题（id → 标题；含回收站里的） */
  noteTitles: Record<string, string>;
  onOpenBacklink: (noteId: string, anchor: string) => void;
  onUnlinkNoteLink: (linkId: string, sourceNoteId: string) => void;
  onConvertMention: (sourceNoteId: string) => void;
  // ---------- 日期筛选与已保存的搜索（§33） ----------
  dateFilter: NoteDateFilter;
  /** 日期筛选的芯片文案（dateFilterLabel 算好） */
  dateLabel: string;
  onOpenDateFilter: (anchor: HTMLElement) => void;
  onClearDateFilter: () => void;
  savedSearches: SavedSearch[];
  /** 当前筛选状态（与已保存的搜索比对高亮） */
  savedState: SavedSearchState;
  onApplySavedSearch: (id: string) => void;
  onSaveCurrentSearch: () => void;
  onManageSavedSearches: () => void;
}

const MODE_OPTIONS: { value: "edit" | "preview"; label: string }[] = [
  { value: "edit", label: "编辑" },
  { value: "preview", label: "预览" },
];

const RAIL_WIDTH_MIN = 150;
const RAIL_WIDTH_MAX = 420;
const RAIL_WIDTH_STEP = 16;

/** ↑ / ↓ 在同一列表的笔记行之间移动焦点（不选中；Enter 才打开）。 */
/** 笔记列表的一行：memo 化，选中 / 输入 / 自动保存时不重渲染上千行无关笔记。 */
const NoteListItem = memo(
  function NoteListItem({
    row,
    selected,
    today,
    index,
    total,
    onSelect,
    onMenu,
  }: {
    row: ListRow;
    selected: boolean;
    today: string;
    index: number;
    total: number;
    onSelect: (id: string) => void;
    onMenu: ObjectContextMenuHandler;
  }) {
    const untitled = row.title.trim() === "";
    return (
      <button
        type="button"
        className={untitled ? "note-item is-untitled" : "note-item"}
        data-note-id={row.id}
        data-note-index={index}
        aria-haspopup="menu"
        aria-current={selected ? "true" : undefined}
        aria-posinset={index + 1}
        aria-setsize={total}
        onClick={() => onSelect(row.id)}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          onMenu(row.id, event.currentTarget, menuPointFromMouse(event));
        }}
        onKeyDown={(event) => {
          if (!isContextMenuKey(event)) return;
          event.preventDefault();
          event.stopPropagation();
          onMenu(row.id, event.currentTarget);
        }}
      >
        <span className="note-item-title">{untitled ? "未命名笔记" : row.title}</span>
        <span className="note-item-meta">{row.meta}</span>
        <span className="note-item-time num">{relDay(localDateOf(row.updatedAt), today)}</span>
      </button>
    );
  },
  (prev, next) =>
    prev.row === next.row &&
    prev.selected === next.selected &&
    prev.today === next.today &&
    prev.index === next.index &&
    prev.total === next.total,
);

/** 笔记本 / 标签栏（§31）：「全部笔记」入口 → 笔记本列表（行内重命名、more 菜单）→ 标签区 → 管理标签。 */
const NotebookRail = memo(
  function NotebookRail({
    notebooks,
    tags,
    totalNotes,
    activeNotebookId,
    activeTagId,
    renamingId,
    onSelectNotebook,
    onSelectTag,
    onNotebookMenu,
    onRailContextMenu,
    onTagContextMenu,
    onSavedSearchContextMenu,
    onCreateNotebook,
    onRenameCommit,
    onRenameCancel,
    onManageTags,
    savedSearches,
    savedState,
    onApplySavedSearch,
    onSaveCurrentSearch,
    onManageSavedSearches,
  }: {
    notebooks: NotebookSummary[];
    tags: TagSummary[];
    totalNotes: number;
    activeNotebookId: string | null;
    activeTagId: string | null;
    renamingId: string | null;
    onSelectNotebook: (id: string | null) => void;
    onSelectTag: (id: string | null) => void;
    onNotebookMenu: ObjectContextMenuHandler;
    onRailContextMenu: ContextMenuHandler;
    onTagContextMenu: ObjectContextMenuHandler;
    onSavedSearchContextMenu: ObjectContextMenuHandler;
    onCreateNotebook: (name: string) => Promise<string | null>;
    onRenameCommit: (id: string, name: string) => Promise<string | null>;
    onRenameCancel: () => void;
    onManageTags: () => void;
    savedSearches: SavedSearch[];
    savedState: SavedSearchState;
    onApplySavedSearch: (id: string) => void;
    onSaveCurrentSearch: () => void;
    onManageSavedSearches: () => void;
  }) {
    const [creating, setCreating] = useState(false);
    const [collapsedTags, setCollapsedTags] = useState<Set<string>>(() => new Set());
    const [draft, setDraft] = useState("");
    const [renameDraft, setRenameDraft] = useState("");
    const [error, setError] = useState("");
    const createRef = useRef<HTMLInputElement>(null);
    const renameRef = useRef<HTMLInputElement>(null);

    useEffect(() => {
      if (creating) createRef.current?.focus();
    }, [creating]);
    useEffect(() => {
      if (renamingId) {
        setRenameDraft(notebooks.find((nb) => nb.id === renamingId)?.name ?? "");
        renameRef.current?.focus();
        renameRef.current?.select();
      }
    }, [renamingId, notebooks]);

    const submitCreate = async (): Promise<void> => {
      const message = await onCreateNotebook(draft);
      if (message) {
        setError(message);
        createRef.current?.focus();
        return;
      }
      setError("");
      setDraft("");
      setCreating(false);
    };

    const submitRename = async (): Promise<void> => {
      if (!renamingId) return;
      const message = await onRenameCommit(renamingId, renameDraft);
      if (message) {
        setError(message);
        renameRef.current?.focus();
        return;
      }
      setError("");
    };

    const railKey = (e: KeyboardEvent<HTMLInputElement>, submit: () => void, cancel: () => void): void => {
      if (e.nativeEvent.isComposing || e.keyCode === 229) return;
      if (e.key === "Enter") {
        e.preventDefault();
        submit();
      } else if (e.key === "Escape") {
        e.preventDefault();
        cancel();
      }
    };

    // 分层标签（§33）：按 `/` 建树、父可折叠；父标签行显示「含子孙」合计
    const tagTree = buildTagTree(tags);
    const renderTagNode = (node: TagTreeNode): ReactNode => {
      const hasChildren = node.children.length > 0;
      const isCollapsed = collapsedTags.has(node.key);
      const selectable = node.id !== null;
      const active = node.id !== null && activeTagId === node.id;
      return (
        <div key={node.key} className="tag-node">
          <div
            className={active ? "rail-row tag-rail-row is-active" : "rail-row tag-rail-row"}
            style={{ paddingLeft: `${8 + node.depth * 14}px` }}
            data-tag-path={node.key}
            data-depth={node.depth}
          >
            {hasChildren ? (
              <button
                type="button"
                className="ibtn tag-toggle"
                data-action="tag-toggle"
                data-tag-path={node.key}
                aria-label={`${isCollapsed ? "展开" : "收起"}子标签：${node.key}`}
                aria-expanded={!isCollapsed}
                onClick={() =>
                  setCollapsedTags((prev) => {
                    const next = new Set(prev);
                    if (next.has(node.key)) next.delete(node.key);
                    else next.add(node.key);
                    return next;
                  })
                }
              >
                <Icon name={isCollapsed ? "chevron-right" : "chevron-down"} small />
              </button>
            ) : (
              <span className="tag-toggle-space" aria-hidden="true" />
            )}
            {selectable ? (
              <button
                type="button"
                className="rail-hit tag-hit"
                data-tag-id={node.id ?? undefined}
                aria-haspopup="menu"
                onClick={() => onSelectTag(activeTagId === node.id ? null : node.id)}
                onContextMenu={(event) => {
                  if (!node.id) return;
                  event.preventDefault();
                  event.stopPropagation();
                  onTagContextMenu(node.id, event.currentTarget, menuPointFromMouse(event));
                }}
                onKeyDown={(event) => {
                  if (!node.id || !isContextMenuKey(event)) return;
                  event.preventDefault();
                  event.stopPropagation();
                  onTagContextMenu(node.id, event.currentTarget);
                }}
                title={hasChildren ? `${node.key}（含子标签，共 ${node.total} 篇）` : node.key}
              >
                <Icon name="tag" small />
                <span className="rail-name">{node.name}</span>
                <span className="count num">{node.total}</span>
              </button>
            ) : (
              <span className="rail-hit tag-group-label" title="分组（没有同名标签）">
                <Icon name="tag" small />
                <span className="rail-name">{node.name}</span>
                <span className="count num">{node.total}</span>
              </span>
            )}
          </div>
          {hasChildren && !isCollapsed ? node.children.map((child) => renderTagNode(child)) : null}
        </div>
      );
    };

    return (
      <nav
        className="notebook-rail"
        id="notebook-rail"
        aria-label="笔记本与标签"
        onContextMenu={(event) => {
          if ((event.target as HTMLElement).closest("input, textarea")) return;
          event.preventDefault();
          const anchor =
            event.currentTarget.querySelector<HTMLElement>('[data-action="new-notebook"]') ?? event.currentTarget;
          onRailContextMenu(anchor, menuPointFromMouse(event));
        }}
      >
        {/* 顶部留白条：无边框窗口的拖动区（点击 / 双击最大化）；只作拖动，不放任何内容 */}
        <div className="rail-drag" data-tauri-drag-region aria-hidden="true" />
        <button
          type="button"
          className={activeNotebookId === null && activeTagId === null ? "rail-row is-active" : "rail-row"}
          data-action="scope-all"
          onClick={() => onSelectNotebook(null)}
        >
          <Icon name="notes" small />
          <span className="rail-name">全部笔记</span>
          <span className="count num">{totalNotes}</span>
        </button>
        <div className="rail-section rail-saved" aria-label="已保存的搜索">
          <div className="rail-heading-row">
            <span className="rail-heading">已保存的搜索</span>
            <button
              type="button"
              className="ibtn rail-mini"
              data-action="save-search"
              aria-label="保存当前搜索为视图"
              title="保存当前搜索为视图"
              onClick={onSaveCurrentSearch}
            >
              <Icon name="plus" small />
            </button>
          </div>
          {savedSearches.map((saved) => {
            const active = matchesSavedSearch(saved, savedState);
            return (
              <button
                key={saved.id}
                type="button"
                className={active ? "rail-row saved-row is-active" : "rail-row saved-row"}
                data-saved-search={saved.id}
                aria-haspopup="menu"
                title={describeSavedSearch(saved, notebooks)}
                onClick={() => onApplySavedSearch(saved.id)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  onSavedSearchContextMenu(saved.id, event.currentTarget, menuPointFromMouse(event));
                }}
                onKeyDown={(event) => {
                  if (!isContextMenuKey(event)) return;
                  event.preventDefault();
                  event.stopPropagation();
                  onSavedSearchContextMenu(saved.id, event.currentTarget);
                }}
              >
                <Icon name="search" small />
                <span className="rail-name">{saved.name}</span>
              </button>
            );
          })}
          {savedSearches.length === 0 ? <span className="rail-empty">没有已保存的视图</span> : null}
          {savedSearches.length > 0 ? (
            <button
              type="button"
              className="rail-row rail-manage-inline"
              data-action="manage-saved"
              onClick={onManageSavedSearches}
            >
              <Icon name="settings" small />
              <span className="rail-name">管理已保存的搜索</span>
            </button>
          ) : null}
        </div>
        {savedSearches.length > 0 ? <div className="rail-sep" role="presentation" /> : null}
        {notebooks.map((nb) =>
          renamingId === nb.id ? (
            <div key={nb.id} className="rail-row is-renaming">
              <input
                ref={renameRef}
                className="rail-input"
                value={renameDraft}
                aria-label="新的笔记本名"
                autoComplete="off"
                onChange={(e) => setRenameDraft(e.target.value)}
                onKeyDown={(e) =>
                  railKey(
                    e,
                    () => void submitRename(),
                    () => {
                      onRenameCancel();
                      setRenameDraft("");
                      setError("");
                    },
                  )
                }
              />
            </div>
          ) : (
            <div
              key={nb.id}
              className={activeNotebookId === nb.id ? "rail-row is-active" : "rail-row"}
              data-notebook-id={nb.id}
              onContextMenu={(event) => {
                event.preventDefault();
                event.stopPropagation();
                const anchor = event.currentTarget.querySelector<HTMLElement>(".rail-hit") ?? event.currentTarget;
                onNotebookMenu(nb.id, anchor, menuPointFromMouse(event));
              }}
            >
              <button
                type="button"
                className="rail-hit"
                aria-haspopup="menu"
                onClick={() => onSelectNotebook(nb.id)}
                onKeyDown={(event) => {
                  if (!isContextMenuKey(event)) return;
                  event.preventDefault();
                  event.stopPropagation();
                  onNotebookMenu(nb.id, event.currentTarget);
                }}
                title={nb.name}
              >
                <Icon name="book" small />
                <span className="rail-name">{nb.name}</span>
                <span className="count num">{nb.notes}</span>
              </button>
              <button
                type="button"
                className="ibtn rail-more"
                aria-label={`笔记本操作：${nb.name}`}
                onClick={(e) => onNotebookMenu(nb.id, e.currentTarget)}
              >
                <Icon name="more" small />
              </button>
            </div>
          ),
        )}
        {creating ? (
          <div className="rail-row is-renaming">
            <input
              ref={createRef}
              className="rail-input"
              placeholder="新笔记本名"
              aria-label="新笔记本名"
              autoComplete="off"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) =>
                railKey(
                  e,
                  () => void submitCreate(),
                  () => {
                    setCreating(false);
                    setDraft("");
                    setError("");
                  },
                )
              }
            />
          </div>
        ) : (
          <button
            type="button"
            className="rail-row rail-add"
            data-action="new-notebook"
            onClick={() => {
              setCreating(true);
              setError("");
            }}
          >
            <Icon name="plus" small />
            <span className="rail-name">新建笔记本</span>
          </button>
        )}
        {error ? (
          <p className="rail-error" role="alert">
            {error}
          </p>
        ) : null}
        <div className="rail-sep" role="presentation" />
        <div className="rail-section" aria-label="标签">
          <span className="rail-heading">标签</span>
          {tagTree.map((node) => renderTagNode(node))}
          {tags.length === 0 ? <span className="rail-empty">还没有标签</span> : null}
        </div>
        <button type="button" className="rail-row rail-manage" data-action="manage-tags" onClick={onManageTags}>
          <Icon name="settings" small />
          <span className="rail-name">管理标签</span>
        </button>
      </nav>
    );
  },
  (prev, next) =>
    prev.notebooks === next.notebooks &&
    prev.tags === next.tags &&
    prev.totalNotes === next.totalNotes &&
    prev.activeNotebookId === next.activeNotebookId &&
    prev.activeTagId === next.activeTagId &&
    prev.renamingId === next.renamingId &&
    prev.onSelectNotebook === next.onSelectNotebook &&
    prev.onSelectTag === next.onSelectTag &&
    prev.onNotebookMenu === next.onNotebookMenu &&
    prev.onRailContextMenu === next.onRailContextMenu &&
    prev.onTagContextMenu === next.onTagContextMenu &&
    prev.onSavedSearchContextMenu === next.onSavedSearchContextMenu &&
    prev.onCreateNotebook === next.onCreateNotebook &&
    prev.onRenameCommit === next.onRenameCommit &&
    prev.onRenameCancel === next.onRenameCancel &&
    prev.onManageTags === next.onManageTags &&
    prev.savedSearches === next.savedSearches &&
    prev.savedState === next.savedState &&
    prev.onApplySavedSearch === next.onApplySavedSearch &&
    prev.onSaveCurrentSearch === next.onSaveCurrentSearch &&
    prev.onManageSavedSearches === next.onManageSavedSearches,
);

export function NotesPage(props: NotesPageProps) {
  const { session } = props;
  // 笔记本 / 标签栏宽度（§31）：拖右缘分隔线调整（150–420px），会话内记忆，默认 190
  const [railWidth, setRailWidth] = useState(props.initialRailWidth ?? 190);
  // 启动异步读到上次宽度后同步一次（此后本地拖动直接改本地状态，松手提交给 App 写 meta）
  useEffect(() => {
    if (props.initialRailWidth !== null) setRailWidth(props.initialRailWidth);
  }, [props.initialRailWidth]);
  const [railDragging, setRailDragging] = useState(false);
  const railDragRef = useRef<{ startX: number; startW: number } | null>(null);
  const onRailResizeDown = (e: ReactPointerEvent<HTMLDivElement>): void => {
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    railDragRef.current = { startX: e.clientX, startW: railWidth };
    setRailDragging(true);
  };
  const onRailResizeMove = (e: ReactPointerEvent<HTMLDivElement>): void => {
    const drag = railDragRef.current;
    if (!drag) return;
    setRailWidth(Math.min(RAIL_WIDTH_MAX, Math.max(RAIL_WIDTH_MIN, drag.startW + e.clientX - drag.startX)));
  };
  const onRailResizeEnd = (): void => {
    railDragRef.current = null;
    setRailDragging(false);
    props.onRailWidthCommit(railWidth);
  };
  // 与拖动同一条宽度写路径：方向键微调，Home / End 到边界，按键后立即持久化。
  const onRailResizeKeyDown = (e: KeyboardEvent<HTMLDivElement>): void => {
    let next: number | null = null;
    if (e.key === "ArrowLeft") next = Math.max(RAIL_WIDTH_MIN, railWidth - RAIL_WIDTH_STEP);
    else if (e.key === "ArrowRight") next = Math.min(RAIL_WIDTH_MAX, railWidth + RAIL_WIDTH_STEP);
    else if (e.key === "Home") next = RAIL_WIDTH_MIN;
    else if (e.key === "End") next = RAIL_WIDTH_MAX;
    if (next === null) return;
    e.preventDefault();
    setRailWidth(next);
    props.onRailWidthCommit(next);
  };
  const searching = props.query.trim() !== "";
  const note = session.id && session.loaded ? session : null;
  const bodyRef = useRef<HTMLTextAreaElement>(null);
  // 编辑模式下正文随内容增高（超过一屏由 .note-body 滚动）。
  // 支持 field-sizing 的 WebView2 由 CSS 原生自适应高度：每次输入只做一次布局；
  // 旧运行时回退到 rAF 里量 scrollHeight（强制同步布局，每帧最多测量一次）。
  useEffect(() => {
    if (session.mode !== "edit" || NATIVE_FIELD_SIZING) return;
    const raf = requestAnimationFrame(() => autoGrow(bodyRef.current));
    return () => cancelAnimationFrame(raf);
  }, [session.mode, session.body]);

  // 默认列表的展示行按后端行对象缓存（§35）：列表刷新时未变的行保持同一个对象，
  // React.memo 的列表项才真的跳得过（以前每次刷新都是 2500 个新对象，可见行全部重渲染）。
  const displayRowCache = useRef(new WeakMap<NoteListRow, ListRow>()).current;
  const rows: ListRow[] | null = useMemo(
    () =>
      searching
        ? props.hits
          ? props.hits.map((h) => ({
              id: h.note.id,
              title: h.note.title,
              meta: h.snippet || "空笔记",
              updatedAt: h.note.updated_at,
            }))
          : null
        : props.view
          ? projectListRows(props.view.rows, displayRowCache)
          : null,
    [searching, props.hits, props.view, displayRowCache],
  );

  const listRef = useRef<HTMLDivElement>(null);
  const rowCount = rows?.length ?? 0;
  const virtual = rowCount > 120;
  const [range, setRange] = useState({ start: 0, end: Math.min(rowCount, 40) });

  // 新查询回到列表顶部并重置窗口；行数变化（保存 / 新建 / 删除）不重置，避免长列表跳动。
  // 滚动时只挂载视口附近行（P3-B）。
  useEffect(() => {
    const el = listRef.current;
    if (el) el.scrollTop = 0;
    setRange({ start: 0, end: Math.min(rowCount, 40) });
  }, [props.query]);

  useEffect(() => {
    const el = listRef.current;
    if (!el || !virtual) return;
    let raf = 0;
    const update = () => {
      raf = 0;
      const first = Math.max(0, Math.floor(el.scrollTop / 66) - 10);
      const last = Math.min(rowCount, Math.ceil((el.scrollTop + el.clientHeight) / 66) + 10);
      setRange((prev) =>
        prev.start === first && prev.end === last ? prev : { start: first, end: last },
      );
    };
    const onScroll = () => {
      if (!raf) raf = requestAnimationFrame(update);
    };
    update();
    el.addEventListener("scroll", onScroll, { passive: true });
    const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver(onScroll) : null;
    observer?.observe(el);
    return () => {
      el.removeEventListener("scroll", onScroll);
      observer?.disconnect();
      if (raf) cancelAnimationFrame(raf);
    };
  }, [virtual, rowCount]);

  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>): void => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp" || !rows) return;
    const item = (e.target as HTMLElement).closest<HTMLElement>(".note-item");
    if (!item) return;
    const index = Number(item.dataset.noteIndex);
    const next = index + (e.key === "ArrowDown" ? 1 : -1);
    if (next < 0 || next >= rows.length) return;
    e.preventDefault();
    const el = listRef.current;
    if (el) {
      const top = next * 66;
      if (top < el.scrollTop || top + 66 > el.scrollTop + el.clientHeight) {
        el.scrollTop = Math.max(0, top - Math.floor(el.clientHeight / 2));
      }
    }
    const focus = () =>
      listRef.current
        ?.querySelector<HTMLElement>(`[data-note-index="${next}"]`)
        ?.focus();
    const target = listRef.current?.querySelector<HTMLElement>(
      `[data-note-index="${next}"]`,
    );
    if (target) {
      target.focus();
    } else {
      setRange({
        start: Math.max(0, next - 10),
        end: Math.min(rows.length, next + 20),
      });
      requestAnimationFrame(focus);
    }
  };


  let listBody: ReactNode = null;
  if (rows && rows.length > 0) {
    const visible = virtual ? rows.slice(range.start, range.end) : rows;
    const startIndex = virtual ? range.start : 0;
    listBody = visible.map((row, i) => (
      <NoteListItem
        key={row.id}
        row={row}
        selected={session.id === row.id}
        today={props.today}
        index={startIndex + i}
        total={rows.length}
        onSelect={props.onSelectNote}
        onMenu={props.onNoteContextMenu}
      />
    ));
  } else if (!rows) {
    listBody = <LoadingState compact label={searching ? "正在搜索笔记…" : "正在读取笔记…"} />;
  } else if (rows.length === 0) {
    if (searching) {
      listBody = (
        <div className="empty">
          <Icon name="search" />
          <p className="empty-title">没有找到匹配的笔记</p>
          <p className="empty-text">{`没有找到标题或正文包含「${props.query.trim()}」的笔记。笔记没有被删除。`}</p>
          <div className="empty-actions">
            <button type="button" className="btn btn--sm" onClick={props.onClearSearch}>
              清空搜索
            </button>
          </div>
        </div>
      );
    } else if (props.activeNotebookId !== null || props.activeTagId !== null || dateFilterActive(props.dateFilter)) {
      listBody = (
        <div className="empty" data-empty="filtered">
          <Icon name="search" />
          <p className="empty-title">当前筛选下没有笔记</p>
          <p className="empty-text">换个筛选条件，或清除范围筛选看全部笔记。</p>
          <div className="empty-actions">
            <button
              type="button"
              className="btn btn--sm"
              data-action="clear-all-filters"
              onClick={() => {
                props.onSelectNotebook(null);
                props.onSelectTag(null);
                props.onClearDateFilter();
              }}
            >
              清除筛选
            </button>
          </div>
        </div>
      );
    } else {
      listBody = (
        <div className="empty">
          <Icon name="notes" />
          <p className="empty-title">还没有笔记</p>
          <p className="empty-text">新建一篇，或在任务详情里为任务直接新建。</p>
          <div className="empty-actions">
            <button type="button" className="btn btn--primary btn--sm" data-action="new-note-empty" onClick={props.onNewNote}>
              新建笔记
            </button>
          </div>
        </div>
      );
    }
  }

  const status = saveStatusInfo(session.save, session.limit !== "");
  const countText = useMemo(
    () => charCount(session.body).toLocaleString("zh-CN"),
    [session.body],
  );
  const linkedTasks = props.links?.tasks ?? [];
  const hiddenTasks = props.links?.hidden_tasks ?? 0;
  const noteLinks = props.links?.note_links ?? [];
  const mentions = props.links?.mentions ?? [];
  const dateActive = dateFilterActive(props.dateFilter);

  return (
    <section className="page notes-page" id="page-notes" aria-labelledby="h-notes">
      <div
        className={props.railOpen ? "notes-layout has-rail" : "notes-layout"}
        style={props.railOpen ? ({ "--notebooks-w": `${railWidth}px` } as CSSProperties) : undefined}
      >
        {props.railOpen ? (
          <div
            className={railDragging ? "rail-resize is-dragging" : "rail-resize"}
            role="separator"
            aria-orientation="vertical"
            aria-label="调整笔记本栏宽度"
            aria-valuemin={RAIL_WIDTH_MIN}
            aria-valuemax={RAIL_WIDTH_MAX}
            aria-valuenow={Math.round(railWidth)}
            aria-valuetext={`${Math.round(railWidth)} 像素`}
            tabIndex={0}
            onKeyDown={onRailResizeKeyDown}
            onPointerDown={onRailResizeDown}
            onPointerMove={onRailResizeMove}
            onPointerUp={onRailResizeEnd}
            onPointerCancel={onRailResizeEnd}
          />
        ) : null}
        {props.railOpen ? (
          <NotebookRail
            notebooks={props.notebooks}
            tags={props.tags}
            totalNotes={props.totalNotes}
            activeNotebookId={props.activeNotebookId}
            activeTagId={props.activeTagId}
            renamingId={props.renamingNotebookId}
            onSelectNotebook={props.onSelectNotebook}
            onSelectTag={props.onSelectTag}
            onNotebookMenu={props.onNotebookMenu}
            onRailContextMenu={props.onRailContextMenu}
            onTagContextMenu={props.onTagContextMenu}
            onSavedSearchContextMenu={props.onSavedSearchContextMenu}
            onCreateNotebook={props.onCreateNotebook}
            onRenameCommit={props.onRenameNotebook}
            onRenameCancel={props.onRenameNotebookCancel}
            onManageTags={props.onManageTags}
            savedSearches={props.savedSearches}
            savedState={props.savedState}
            onApplySavedSearch={props.onApplySavedSearch}
            onSaveCurrentSearch={props.onSaveCurrentSearch}
            onManageSavedSearches={props.onManageSavedSearches}
          />
        ) : null}
        <div className="notes-list-pane">
          <div className="notes-list-head" data-tauri-drag-region>
            <div className="row1">
              <button
                type="button"
                className="ibtn"
                id="notes-rail-toggle"
                aria-label={props.railOpen ? "收起笔记本栏" : "展开笔记本栏"}
                aria-expanded={props.railOpen}
                onClick={props.onToggleRail}
              >
                <Icon name={props.railOpen ? "chevron-left" : "chevron-right"} />
              </button>
              <h1 className="page-title" id="h-notes">
                笔记
              </h1>
              <span className="count num" id="notes-count">
                {props.scopedCount > 0 ? `${props.scopedCount} 篇` : ""}
              </span>
              <span className="spacer" />
              <button type="button" className="btn btn--sm" data-action="new-note" onClick={props.onNewNote}>
                <Icon name="plus" />
                新建笔记
              </button>
            </div>
            {props.activeNotebookId !== null || props.activeTagId !== null || dateActive ? (
              <div className="scope-row">
                {props.activeNotebookId !== null || props.activeTagId !== null ? (
                  <button
                    type="button"
                    className="scope-chip"
                    data-action="clear-scope"
                    title={`${props.scopeText}（点击清除范围筛选）`}
                    onClick={() => {
                      props.onSelectNotebook(null);
                      props.onSelectTag(null);
                    }}
                  >
                    <Icon name="search" small />
                    <span className="scope-chip-name">{props.scopeText}</span>
                    <Icon name="close" small />
                  </button>
                ) : null}
                {dateActive ? (
                  <span className="scope-chip scope-chip--date" data-date-chip>
                    <button
                      type="button"
                      className="scope-chip-main"
                      data-action="edit-date-filter"
                      title={`${props.dateLabel}（点击修改日期筛选）`}
                      onClick={(e) => props.onOpenDateFilter(e.currentTarget)}
                    >
                      <Icon name="calendar" small />
                      <span className="scope-chip-name">{props.dateLabel}</span>
                    </button>
                    <button
                      type="button"
                      className="ibtn scope-chip-clear"
                      data-action="clear-date-filter"
                      aria-label="清除日期筛选"
                      onClick={props.onClearDateFilter}
                    >
                      <Icon name="close" small />
                    </button>
                  </span>
                ) : null}
              </div>
            ) : null}
            <div className="search-row">
              <button
                type="button"
                className={dateActive ? "date-btn is-active" : "date-btn"}
                id="notes-date-btn"
                data-action="note-date-filter"
                aria-label={`日期筛选：${props.dateLabel}`}
                title={`日期筛选：${props.dateLabel}`}
                aria-haspopup="dialog"
                onClick={(e) => props.onOpenDateFilter(e.currentTarget)}
              >
                <Icon name="calendar" small />
              </button>
              <span className="search">
                <Icon name="search" />
                <input
                  id="notes-q"
                  placeholder="搜索标题与正文"
                  aria-label="搜索笔记的标题与正文"
                  autoComplete="off"
                  value={props.query}
                  onChange={(e) => props.onQueryChange(e.target.value)}
                  onCompositionStart={() => props.onCompositionChange(true)}
                  onCompositionEnd={() => props.onCompositionChange(false)}
                />
                <button
                  type="button"
                  className="ibtn"
                  id="notes-clear-q"
                  aria-label="清空搜索"
                  hidden={!searching}
                  onClick={props.onClearSearch}
                >
                  <Icon name="close" small />
                </button>
              </span>
            </div>
          </div>
          <div
            ref={listRef}
            className={virtual ? "notes-list is-virtual" : "notes-list"}
            id="notes-list"
            aria-label="笔记列表"
            onKeyDown={onListKeyDown}
            onContextMenu={(event) => {
              if ((event.target as HTMLElement).closest(".note-item")) return;
              event.preventDefault();
              const anchor =
                event.currentTarget.closest(".notes-list-pane")?.querySelector<HTMLElement>('[data-action="new-note"]') ??
                event.currentTarget;
              props.onNoteListContextMenu(anchor, menuPointFromMouse(event));
            }}
          >
            {virtual ? <div className="note-list-spacer" style={{ height: range.start * 66 }} aria-hidden="true" /> : null}
            {listBody}
            {virtual ? <div className="note-list-spacer" style={{ height: (rowCount - range.end) * 66 }} aria-hidden="true" /> : null}
          </div>
        </div>

        <div className="note-pane" id="note-pane">
          <NoticeBar notice={props.notice} onClose={props.onCloseNotice} />
          {note ? (
            <div className="note-main" id="note-main">
              <div className="note-head" data-tauri-drag-region="deep">
                <div id="note-origin">
                  {props.originTask ? (
                    <button
                      type="button"
                      className="note-origin"
                      data-action="note-origin-back"
                      onClick={props.onOriginBack}
                    >
                      <Icon name="back" small />
                      <span>{`返回任务「${props.originTask.title}」`}</span>
                    </button>
                  ) : null}
                </div>
                <input
                  className="note-title-input"
                  id="note-title"
                  placeholder="未命名笔记"
                  aria-label="笔记标题"
                  autoComplete="off"
                  value={session.title}
                  onChange={(e) => props.onTitleChange(e.target.value)}
                />
              </div>
              <div className="note-structure" id="note-structure">
                <button
                  type="button"
                  className="nb-chip"
                  data-action="pick-notebook"
                  title="移动到其他笔记本"
                  onClick={(e) => props.onPickNotebook(e.currentTarget)}
                >
                  <Icon name="book" small />
                  <span className="nb-chip-name">{props.sessionNotebookName || "默认笔记本"}</span>
                  <Icon name="chevron-down" small />
                </button>
                {props.sessionTags.map((tag) => (
                  <span key={tag} className="tag-chip" data-note-tag={tag}>
                    <span className="tag-chip-name">{tag}</span>
                    <button
                      type="button"
                      className="ibtn"
                      aria-label={`移除标签：${tag}`}
                      onClick={() => props.onRemoveTag(tag)}
                    >
                      <Icon name="close" small />
                    </button>
                  </span>
                ))}
                <button
                  type="button"
                  className="btn btn--plain btn--sm"
                  data-action="pick-tags"
                  onClick={(e) => props.onPickTags(e.currentTarget)}
                >
                  <Icon name="tag" small />
                  标签
                </button>
              </div>
              <div className="note-toolbar" id="note-toolbar">
                <Segmented label="编辑或预览" options={MODE_OPTIONS} value={session.mode} onChange={props.onModeChange} />
                <button
                  type="button"
                  className="btn btn--plain btn--sm"
                  data-action="note-history"
                  onClick={props.onOpenHistory}
                >
                  <Icon name="history" small />
                  历史版本
                </button>
                <span className="spacer" />
                <span
                  className={status.cls}
                  id="note-save"
                  data-save={status.tone}
                  role={status.alert ? "alert" : "status"}
                  aria-live={status.alert ? undefined : "polite"}
                >
                  <span className="count num">{countText} 字</span>
                  <span className="dot" aria-hidden="true" />
                  <span className="save-text">{status.text}</span>
                  {status.retry ? (
                    <button type="button" className="btn btn--plain btn--sm" data-note-retry onClick={props.onRetry}>
                      重试
                    </button>
                  ) : null}
                </span>
                <button
                  type="button"
                  className="ibtn"
                  id="note-menu"
                  aria-label="更多笔记操作"
                  onClick={(e) => props.onNoteMenu(e.currentTarget)}
                >
                  <Icon name="more" />
                </button>
              </div>
              <div className="note-links" id="note-links">
                <span className="links-label">
                  关联任务 <span className="count num">{linkedTasks.length}</span>
                </span>
                {linkedTasks.map((task) => {
                  const done = task.status === "done";
                  return (
                    <span key={task.id} className={done ? "link-chip is-done" : "link-chip"} data-link-chip={task.id}>
                      <label className="cb-hit cb-hit--sm">
                        <input
                          type="checkbox"
                          className="cb cb--sm"
                          data-chip-toggle={task.id}
                          checked={done}
                          onChange={() => props.onToggleLinkedTask(task.id, !done)}
                          aria-label={`${done ? "重新打开" : "完成"}：${task.title}`}
                        />
                      </label>
                      <button
                        type="button"
                        className="link-chip-title"
                        data-action="open-task"
                        data-task-id={task.id}
                        onClick={(e) => props.onOpenLinkedTask(task.id, e.currentTarget)}
                      >
                        {task.title}
                      </button>
                      {task.planned_date ? (
                        <span className="meta num">{relDay(task.planned_date, props.today)}</span>
                      ) : null}
                      <button
                        type="button"
                        className="ibtn"
                        data-action="unlink"
                        data-task-id={task.id}
                        aria-label={`解除关联：${task.title}`}
                        onClick={() => props.onUnlinkTask(task.id)}
                      >
                        <Icon name="close" small />
                      </button>
                    </span>
                  );
                })}
                {hiddenTasks > 0 ? (
                  <span className="hidden-hint" data-hidden-tasks={hiddenTasks}>
                    <Icon name="warn" small />
                    {`${hiddenTasks} 个关联任务在回收站`}
                    <button
                      type="button"
                      className="btn btn--plain btn--sm hidden-action"
                      data-action="goto-trash"
                      onClick={props.onGotoTrash}
                    >
                      前往回收站
                    </button>
                  </span>
                ) : null}
                {noteLinks.length > 0 ? (
                  <div className="note-links-group" data-links-group="backlinks">
                    <span className="links-label">
                      链接到这篇的笔记 <span className="count num">{noteLinks.length}</span>
                    </span>
                    {noteLinks.map((row) => {
                      const title = props.noteTitles[row.note_id] ?? "（已删除的笔记）";
                      return (
                        <span
                          key={row.link_id}
                          className={row.broken ? "link-chip is-broken" : "link-chip"}
                          data-backlink={row.note_id}
                          data-link-id={row.link_id}
                          data-anchor={row.anchor}
                        >
                          <button
                            type="button"
                            className="link-chip-title"
                            data-action="open-backlink"
                            data-note-id={row.note_id}
                            title={row.broken ? `「${title}」在回收站里` : "打开这篇笔记"}
                            onClick={() => props.onOpenBacklink(row.note_id, row.anchor)}
                          >
                            {title}
                          </button>
                          <button
                            type="button"
                            className="ibtn"
                            data-action="unlink-note"
                            data-link-id={row.link_id}
                            aria-label={`解除链接：${title}`}
                            onClick={() => props.onUnlinkNoteLink(row.link_id, row.note_id)}
                          >
                            <Icon name="close" small />
                          </button>
                        </span>
                      );
                    })}
                  </div>
                ) : null}
                {mentions.length > 0 ? (
                  <div className="note-links-group" data-links-group="mentions">
                    <span className="links-label">
                      提到了这篇但未链接 <span className="count num">{mentions.length}</span>
                    </span>
                    <div className="mention-list">
                      {mentions.map((m) => {
                        const title = props.noteTitles[m.note_id] ?? "（已删除的笔记）";
                        return (
                          <div
                            key={m.note_id}
                            className="mention-row"
                            data-mention-note={m.note_id}
                            data-mention-kind={m.kind}
                          >
                            <button
                              type="button"
                              className="mention-source"
                              data-action="open-mention"
                              title="打开这篇笔记"
                              onClick={() => props.onSelectNote(m.note_id)}
                            >
                              {title}
                            </button>
                            <span className="mention-excerpt" title={m.excerpt}>
                              {m.excerpt}
                            </span>
                            <button
                              type="button"
                              className="btn btn--plain btn--sm mention-convert"
                              data-action="convert-mention"
                              onClick={() => props.onConvertMention(m.note_id)}
                            >
                              转为链接
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                ) : null}
                <button
                  type="button"
                  className="btn btn--plain btn--sm"
                  data-action="link-existing"
                  onClick={(e) => props.onLinkExisting(e.currentTarget)}
                >
                  <Icon name="link" small />
                  关联已有任务
                </button>
                <button
                  type="button"
                  className="btn btn--plain btn--sm"
                  data-action="new-task-from-note"
                  onClick={(e) => props.onNewLinkedTask(e.currentTarget)}
                >
                  <Icon name="plus" small />
                  新建关联任务
                </button>
              </div>
              <p className="note-limit" id="note-limit" role="alert" hidden={session.limit === ""}>
                {session.limit}
              </p>
              <div className="note-body">
                {session.mode === "edit" ? (
                  <textarea
                    ref={bodyRef}
                    className="note-editor"
                    id="note-editor"
                    placeholder="从一句话开始…"
                    aria-label="笔记正文"
                    spellCheck={false}
                    rows={1}
                    value={session.body}
                    onChange={(e) => props.onBodyChange(e.target.value)}
                  />
                ) : session.previewError ? (
                  <p className="note-preview-err" role="alert">
                    {`预览生成失败：${session.previewError}`}
                  </p>
                ) : session.previewPending ? null : session.body.trim() === "" ? (
                  // 空正文没有可预览的内容（默认进预览后，从编辑切过来才会看到）。
                  <p className="note-preview-empty" id="note-preview">
                    这篇笔记还没有正文，切到「编辑」开始写。
                  </p>
                ) : (
                  <>
                    {session.previewNotices.length > 0 ? (
                      <p className="note-preview-note" role="note" data-field="preview-notices">
                        {`预览说明：${session.previewNotices.join("；")}`}
                      </p>
                    ) : null}
                    <div
                      className="note-preview md"
                      id="note-preview"
                      aria-label="笔记预览"
                      tabIndex={0}
                      onClick={props.onPreviewClick}
                      dangerouslySetInnerHTML={{ __html: session.previewHtml }}
                    />
                  </>
                )}
              </div>
            </div>
          ) : (
            <div className="note-empty" id="note-empty" data-tauri-drag-region="deep">
              <div className="empty">
                <Icon name="notes" />
                <p className="empty-title">{props.totalNotes > 0 ? "选择一篇笔记" : "开始记录"}</p>
                <p className="empty-text">
                  {props.totalNotes > 0 ? "在左侧选择一篇笔记，或新建一篇。" : "第一篇笔记可以从一句话开始。"}
                </p>
                <div className="empty-actions">
                  <button
                    type="button"
                    className="btn btn--primary btn--sm"
                    data-action="new-note-blank"
                    onClick={props.onNewNote}
                  >
                    新建笔记
                  </button>
                </div>
                {props.totalNotes === 0 ? (
                  // 首用提示（技术方案 §24.5）：把 Markdown 的能力边界提前说清楚，纯文案、不写库。
                  <p className="empty-hint" data-field="notes-empty-hint">
                    <strong>小技巧</strong> 正文支持 Markdown：标题、列表、引用、代码块、链接、表格。图片只显示替代文字。
                  </p>
                ) : null}
              </div>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
