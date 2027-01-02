// 今日（P-01，ui-design v0.3 §7.1）：内联新建行 + 三个互斥分组。
// 今日已完成默认折叠；三组都空时显示空状态（不强迫创建示例数据）。

import type { TaskRow, TodayView } from "../shared/contract.ts";
import { fmtMDW } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { LoadingState } from "../shared/LoadingState.tsx";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { QuickAddRow } from "../tasks/QuickAddRow.tsx";
import { TaskItem } from "../tasks/TaskItem.tsx";

export interface TodayPageProps {
  view: TodayView | null;
  hasDetail: boolean;
  collapsedDone: boolean;
  onToggleCollapsedDone: () => void;
  qrow: { text: string; error: string };
  onQrowText: (value: string) => void;
  onQrowSubmit: () => void;
  onToggle: (id: string, done: boolean) => void;
  onOpen: (id: string, trigger: HTMLElement) => void;
  onMenu: (id: string, anchor: HTMLElement) => void;
  onNavigateTasks: () => void;
  notice: Notice | null;
  onCloseNotice: () => void;
}

type RowHandlers = Pick<TodayPageProps, "onToggle" | "onOpen" | "onMenu">;

export function TodayPage(props: TodayPageProps) {
  const { view } = props;
  const isEmpty =
    view !== null && view.due.length === 0 && view.carried.length === 0 && view.done.length === 0;

  return (
    <section className={props.hasDetail ? "page has-detail" : "page"} aria-labelledby="h-today">
      <div className="toolbar" data-tauri-drag-region>
        <h1 className="page-title" id="h-today">
          今日
        </h1>
        {view ? <span className="page-sub">{fmtMDW(view.date)}</span> : null}
      </div>
      <div className="page-scroll">
        <div className="content">
          <NoticeBar notice={props.notice} onClose={props.onCloseNotice} />
          {view ? (
            <>
              <QuickAddRow
                placeholder="记下今天要做的事"
                ariaLabel="新建今天的任务"
                text={props.qrow.text}
                error={props.qrow.error}
                dateMode="fixed"
                fixedLabel="今天"
                date={null}
                today={view.date}
                onTextChange={props.onQrowText}
                onSubmit={props.onQrowSubmit}
              />
              <TaskGroup
                name="今日待办"
                rows={view.due}
                today={view.date}
                handlers={props}
              />
              <TaskGroup
                name="待续任务"
                rows={view.carried}
                today={view.date}
                overdue
                handlers={props}
              />
              <TaskGroup
                name="今日已完成"
                rows={view.done}
                today={view.date}
                showDate
                collapsible
                collapsed={props.collapsedDone}
                onToggleCollapsed={props.onToggleCollapsedDone}
                handlers={props}
              />
              {isEmpty ? (
                <div className="empty">
                  <Icon name="inbox" />
                  <p className="empty-title">今天还没有安排</p>
                  <p className="empty-text">在上面记下一件事，或到任务页把收集的事情安排到今天。</p>
                  <div className="empty-actions">
                    <button type="button" className="btn btn--plain btn--sm" onClick={props.onNavigateTasks}>
                      前往任务页安排
                    </button>
                  </div>
                  {/* 首用提示（技术方案 §24.5）：纯文案，不写库。 */}
                  <p className="empty-hint" data-field="today-empty-hint">
                    <strong>小技巧</strong> 在任务页的新建行里写「周五 交报告」，日期会自动识别；按 ? 键查看全部快捷键。
                  </p>
                </div>
              ) : null}
            </>
          ) : (
            <LoadingState label="正在读取今日安排…" />
          )}
        </div>
      </div>
    </section>
  );
}

function TaskGroup({
  name,
  rows,
  today,
  overdue = false,
  showDate = false,
  collapsible = false,
  collapsed = false,
  onToggleCollapsed,
  handlers,
}: {
  name: string;
  rows: TaskRow[];
  today: string;
  overdue?: boolean;
  showDate?: boolean;
  collapsible?: boolean;
  collapsed?: boolean;
  onToggleCollapsed?: () => void;
  handlers: RowHandlers;
}) {
  if (rows.length === 0) return null;
  return (
    <section className={collapsed ? "group is-collapsed" : "group"}>
      <h2 className="group-title">
        {collapsible ? (
          <button
            type="button"
            className="group-toggle"
            data-group-toggle
            aria-expanded={!collapsed}
            onClick={onToggleCollapsed}
          >
            <Icon name="chevron-down" small />
            <span>{name}</span>
            <span className="count num">{rows.length}</span>
          </button>
        ) : (
          <>
            <span>{name}</span>
            <span className="count num">{rows.length}</span>
          </>
        )}
      </h2>
      <ul className="card">
        {rows.map((task) => (
          <TaskItem
            key={task.id}
            task={task}
            today={today}
            overdue={overdue}
            showDate={showDate}
            onToggle={handlers.onToggle}
            onOpen={handlers.onOpen}
            onMenu={handlers.onMenu}
          />
        ))}
      </ul>
    </section>
  );
}
