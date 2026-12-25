// 笔记页（P-04，ui-design v0.3 §7.4）：三栏 = 侧栏 | 笔记列表 280 | 编辑器（占满余宽）。
// 列表、搜索、保存状态机、离开保护与关联操作由 App 编排；这里只负责呈现与输入。

import { memo, useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import type { NoteLinksView, NoteSearchHit, NotesView, Task } from "../shared/contract.ts";
import { autoGrow } from "../shared/dom.ts";
import { localDateOf, relDay } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { Segmented } from "../shared/Segmented.tsx";
import { charCount, saveStatusInfo, type NoteSaveState } from "./autosave.ts";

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

export interface NotesPageProps {
  today: string;
  query: string;
  view: NotesView | null;
  hits: NoteSearchHit[] | null;
  /** 未在回收站的笔记总数（列表头计数；与搜索无关） */
  totalNotes: number;
  session: NoteSessionView;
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
  onOpenHistory: () => void;
  onPreviewClick: (e: MouseEvent<HTMLDivElement>) => void;
  onOriginBack: () => void;
  onOpenLinkedTask: (taskId: string, trigger: HTMLElement) => void;
  onToggleLinkedTask: (taskId: string, done: boolean) => void;
  onUnlinkTask: (taskId: string) => void;
  onLinkExisting: (anchor: HTMLElement) => void;
  onNewLinkedTask: (anchor: HTMLElement) => void;
  onGotoTrash: () => void;
}

const MODE_OPTIONS: { value: "edit" | "preview"; label: string }[] = [
  { value: "edit", label: "编辑" },
  { value: "preview", label: "预览" },
];

interface ListRow {
  id: string;
  title: string;
  meta: string;
  updatedAt: string;
}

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
  }: {
    row: ListRow;
    selected: boolean;
    today: string;
    index: number;
    total: number;
    onSelect: (id: string) => void;
  }) {
    const untitled = row.title.trim() === "";
    return (
      <button
        type="button"
        className={untitled ? "note-item is-untitled" : "note-item"}
        data-note-id={row.id}
        data-note-index={index}
        aria-current={selected ? "true" : undefined}
        aria-posinset={index + 1}
        aria-setsize={total}
        onClick={() => onSelect(row.id)}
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

export function NotesPage(props: NotesPageProps) {
  const { session } = props;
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
          ? props.view.rows.map((r) => ({
              id: r.id,
              title: r.title,
              meta: r.excerpt || "空笔记",
              updatedAt: r.updated_at,
            }))
          : null,
    [searching, props.hits, props.view],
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
      />
    ));
  } else if (rows && rows.length === 0) {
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

  return (
    <section className="page notes-page" id="page-notes" aria-labelledby="h-notes">
      <div className="notes-layout">
        <div className="notes-list-pane">
          <div className="notes-list-head" data-tauri-drag-region>
            <div className="row1">
              <h1 className="page-title" id="h-notes">
                笔记
              </h1>
              <span className="count num" id="notes-count">
                {props.totalNotes > 0 ? `${props.totalNotes} 篇` : ""}
              </span>
              <span className="spacer" />
              <button type="button" className="btn btn--sm" data-action="new-note" onClick={props.onNewNote}>
                <Icon name="plus" />
                新建笔记
              </button>
            </div>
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
          <div
            ref={listRef}
            className={virtual ? "notes-list is-virtual" : "notes-list"}
            id="notes-list"
            aria-label="笔记列表"
            onKeyDown={onListKeyDown}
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
              <div className="note-head">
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
            <div className="note-empty" id="note-empty">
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
