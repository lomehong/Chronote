// 任务页（P-02，ui-design v0.3 §7.2）：状态分段 × 未安排筛选 × 标题搜索，取交集。
// 空列表（还没有任务）与搜索无结果分别呈现，后者提供清空入口，不把无结果解释为数据丢失。

import type { TaskQuery, TasksView } from "../shared/contract.ts";
import { Icon } from "../shared/icons.tsx";
import { LoadingState } from "../shared/LoadingState.tsx";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { Segmented } from "../shared/Segmented.tsx";
import { taskSections } from "./grouping.ts";
import { QuickAddRow } from "./QuickAddRow.tsx";
import { TaskItem } from "./TaskItem.tsx";
import { VIRTUAL_ROW_H, VirtualRows } from "./VirtualRows.tsx";

export interface TasksQrow {
  open: boolean;
  text: string;
  date: string | null;
  /** 用户清除了日期胶囊（覆盖自动识别结果） */
  dateCleared: boolean;
  err: string;
}

export interface TasksPageProps {
  view: TasksView | null;
  filter: TaskQuery;
  today: string;
  hasDetail: boolean;
  qrow: TasksQrow;
  onFilterChange: (next: TaskQuery) => void;
  onQrowText: (value: string) => void;
  onQrowSubmit: () => void;
  onQrowPickDate: (anchor: HTMLElement) => void;
  onQrowClearDate: () => void;
  onQrowClose: () => void;
  onNewTask: () => void;
  onClearSearch: () => void;
  onClearAll: () => void;
  onToggle: (id: string, done: boolean) => void;
  onOpen: (id: string, trigger: HTMLElement) => void;
  onMenu: (id: string, anchor: HTMLElement) => void;
  notice: Notice | null;
  onCloseNotice: () => void;
}

const STATUS_OPTIONS = [
  { value: "todo" as const, label: "未完成" },
  { value: "all" as const, label: "全部" },
  { value: "done" as const, label: "已完成" },
];

export function TasksPage(props: TasksPageProps) {
  const { view, filter } = props;
  const searching = filter.search !== "";

  const body = () => {
    if (!view) return <LoadingState label="正在读取任务…" />;
    const noTasks = view.open_count + view.done_count === 0;
    const qrow = props.qrow.open ? (
      <QuickAddRow
        placeholder="要做什么？"
        ariaLabel="新建任务"
        text={props.qrow.text}
        error={props.qrow.err}
        dateMode="pick"
        date={props.qrow.date}
        today={props.today}
        dateCleared={props.qrow.dateCleared}
        onTextChange={props.onQrowText}
        onSubmit={props.onQrowSubmit}
        onPickDate={props.onQrowPickDate}
        onClearDate={props.onQrowClearDate}
        onEscape={props.onQrowClose}
      />
    ) : null;

    if (noTasks && !props.qrow.open) {
      return (
        <div className="empty">
          <Icon name="tasks" />
          <p className="empty-title">还没有任务</p>
          <p className="empty-text">先把手头的事情记下来，日期可以以后再安排。</p>
          <div className="empty-actions">
            <button type="button" className="btn btn--primary btn--sm" onClick={props.onNewTask}>
              新建任务
            </button>
          </div>
        </div>
      );
    }

    if (view.rows.length === 0 && !props.qrow.open) {
      const q = filter.search.trim();
      return (
        <div className="empty">
          <Icon name="search" />
          <p className="empty-title">没有匹配的任务</p>
          <p className="empty-text">
            {`没有找到符合当前筛选${q ? `或「${q}」` : ""}的任务。任务没有被删除。`}
          </p>
          <div className="empty-actions">
            <button type="button" className="btn btn--sm" onClick={props.onClearAll}>
              清空筛选与搜索
            </button>
          </div>
        </div>
      );
    }

    const { flat, sections } = taskSections(view, filter);
    const renderList = (rows: TasksView["rows"], showDate: boolean, ariaLabel?: string) => (
      <VirtualRows
        items={rows}
        ariaLabel={ariaLabel}
        renderRow={(task, index) => (
          <TaskItem
            key={task.id}
            task={task}
            today={props.today}
            showDate={showDate}
            onToggle={props.onToggle}
            onOpen={props.onOpen}
            onMenu={props.onMenu}
            style={{ top: index * VIRTUAL_ROW_H }}
            virtualFirst={index === 0}
          />
        )}
      />
    );

    return (
      <>
        {qrow}
        {flat ? (
          view.rows.length > 0 ? (
            renderList(view.rows, true, "任务列表")
          ) : null
        ) : (
          sections.map((section) => (
            <section className="group" key={section.key}>
              <h2 className="group-title">
                <span>{section.title}</span>
                <span className="count num">{section.rows.length}</span>
              </h2>
              {renderList(section.rows, section.showDate, section.title)}
            </section>
          ))
        )}
      </>
    );
  };

  return (
    <section className={props.hasDetail ? "page has-detail" : "page"} aria-labelledby="h-tasks">
      <div className="toolbar" data-tauri-drag-region>
        <h1 className="page-title" id="h-tasks">
          任务
        </h1>
        <span className="page-sub num" id="tasks-sub">
          {view ? `未完成 ${view.open_count} · 已完成 ${view.done_count}` : ""}
        </span>
        <span className="spacer" />
        <Segmented
          label="按状态筛选"
          options={STATUS_OPTIONS}
          value={filter.status}
          onChange={(status) => props.onFilterChange({ ...filter, status })}
        />
        <button
          type="button"
          className="chip"
          id="chip-unscheduled"
          aria-pressed={filter.unscheduled}
          onClick={() => props.onFilterChange({ ...filter, unscheduled: !filter.unscheduled })}
        >
          未安排
        </button>
        <span className="search" id="tasks-search">
          <Icon name="search" />
          <input
            id="tasks-q"
            placeholder="搜索标题与描述"
            aria-label="搜索任务的标题与描述"
            autoComplete="off"
            value={filter.search}
            onChange={(e) => props.onFilterChange({ ...filter, search: e.target.value })}
          />
          <button
            type="button"
            className="ibtn"
            id="tasks-clear-q"
            aria-label="清空搜索"
            hidden={!searching}
            onClick={props.onClearSearch}
          >
            <Icon name="close" small />
          </button>
        </span>
        <button type="button" className="btn btn--primary btn--sm" data-action="new-task" onClick={props.onNewTask}>
          <Icon name="plus" />
          新建
        </button>
      </div>
      <div className="page-scroll">
        <div className="content" id="tasks-body">
          <NoticeBar notice={props.notice} onClose={props.onCloseNotice} />
          {body()}
        </div>
      </div>
    </section>
  );
}
