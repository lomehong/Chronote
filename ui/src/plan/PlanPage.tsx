// 计划页（P-03，ui-design v0.3 §7.3）：日 / 周两种视图、日期切换、按日新建与「安排已有任务」。
// 分组、排序与范围全部来自后端投影（view_plan_day / view_plan_week）；这里只负责呈现与交互。

import type { KeyboardEvent } from "react";
import type { PlanDay, PlanWeek, TaskRow } from "../shared/contract.ts";
import { addDays, fmtMD, fmtMDW, fmtYearMonth, parseIsoDate, relDay, weekStart, weekday } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { LoadingState } from "../shared/LoadingState.tsx";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { Segmented } from "../shared/Segmented.tsx";
import { QuickAddRow } from "../tasks/QuickAddRow.tsx";
import { TaskItem } from "../tasks/TaskItem.tsx";

export type PlanViewMode = "day" | "week";

export interface PlanPageProps {
  viewMode: PlanViewMode;
  /** 日视图的所选日 / 周视图的锚点（所在周） */
  anchor: string;
  today: string;
  day: PlanDay | null;
  week: PlanWeek | null;
  hasDetail: boolean;
  qrow: { text: string; error: string };
  onQrowText: (value: string) => void;
  onQrowSubmit: () => void;
  onViewChange: (mode: PlanViewMode) => void;
  onShift: (days: number) => void;
  onPickDate: (anchorEl: HTMLElement) => void;
  onToday: () => void;
  onAddTask: (date: string, anchorEl: HTMLElement) => void;
  /** target 为 null 表示从工具栏进入（目标日期默认为今天，可选改）；否则直接安排到该日 */
  onScheduleExisting: (target: string | null, anchorEl: HTMLElement) => void;
  onToggle: (id: string, done: boolean) => void;
  onOpen: (id: string, trigger: HTMLElement) => void;
  onMenu: (id: string, anchor: HTMLElement) => void;
  notice: Notice | null;
  onCloseNotice: () => void;
}

const VIEW_OPTIONS: { value: PlanViewMode; label: string }[] = [
  { value: "day", label: "日" },
  { value: "week", label: "周" },
];

export function PlanPage(props: PlanPageProps) {
  const weekMode = props.viewMode === "week";
  const start = props.week?.start ?? (props.anchor ? weekStart(props.anchor) : "");
  const label = weekMode
    ? start
      ? fmtYearMonth(addDays(start, 3))
      : ""
    : props.anchor
      ? fmtMDW(props.anchor)
      : "";

  let body = null;
  if (weekMode && props.week) {
    body = (
      <div className="week-grid" role="list" aria-label="周视图">
        {props.week.days.map((day) => (
          <DayCell key={day.date} day={day} today={props.today} onAddTask={props.onAddTask} onToggle={props.onToggle} onOpen={props.onOpen} />
        ))}
      </div>
    );
  } else if (!weekMode && props.day) {
    const day = props.day;
    const empty = day.open.length === 0 && day.done.length === 0;
    body = (
      <>
        <QuickAddRow
          placeholder={`在 ${fmtMD(day.date)} 新建任务`}
          ariaLabel="在所选日期新建任务"
          text={props.qrow.text}
          error={props.qrow.error}
          dateMode="fixed"
          fixedLabel={relDay(day.date, props.today)}
          date={null}
          today={props.today}
          onTextChange={props.onQrowText}
          onSubmit={props.onQrowSubmit}
        />
        {day.open.length > 0 ? (
          <section className="group">
            <h2 className="group-title">
              <span>未完成</span>
              <span className="count num">{day.open.length}</span>
            </h2>
            <ul className="card">
              {day.open.map((task) => (
                <TaskItem
                  key={task.id}
                  task={task}
                  today={props.today}
                  onToggle={props.onToggle}
                  onOpen={props.onOpen}
                  onMenu={props.onMenu}
                />
              ))}
            </ul>
          </section>
        ) : null}
        {day.done.length > 0 ? (
          <section className="group">
            <h2 className="group-title">
              <span>已完成</span>
              <span className="count num">{day.done.length}</span>
            </h2>
            <ul className="card">
              {day.done.map((task) => (
                <TaskItem
                  key={task.id}
                  task={task}
                  today={props.today}
                  showDate
                  onToggle={props.onToggle}
                  onOpen={props.onOpen}
                  onMenu={props.onMenu}
                />
              ))}
            </ul>
          </section>
        ) : null}
        {empty ? (
          <div className="empty">
            <Icon name="plan" />
            <p className="empty-title">这一天还没有安排</p>
            <p className="empty-text">在上面新建一个任务，或从「未安排」里挑一个放到这一天。</p>
            <div className="empty-actions">
              <button
                type="button"
                className="btn btn--sm"
                data-action="plan-add-existing"
                data-date={day.date}
                onClick={(e) => props.onScheduleExisting(day.date, e.currentTarget)}
              >
                安排已有任务
              </button>
            </div>
          </div>
        ) : (
          <div className="plan-more">
            <button
              type="button"
              className="btn btn--sm"
              data-action="plan-add-existing"
              data-date={day.date}
              onClick={(e) => props.onScheduleExisting(day.date, e.currentTarget)}
            >
              安排已有任务到这一天
            </button>
          </div>
        )}
      </>
    );
  }

  return (
    <section className={props.hasDetail ? "page has-detail" : "page"} aria-labelledby="h-plan">
      <div className="toolbar" data-tauri-drag-region>
        <h1 className="page-title" id="h-plan">
          计划
        </h1>
        <Segmented label="日视图或周视图" options={VIEW_OPTIONS} value={props.viewMode} onChange={props.onViewChange} />
        <div className="plan-nav">
          <button
            type="button"
            className="ibtn"
            id="plan-prev"
            aria-label={weekMode ? "上一周" : "上一日"}
            onClick={() => props.onShift(weekMode ? -7 : -1)}
          >
            <Icon name="chevron-left" />
          </button>
          <button
            type="button"
            className="btn btn--plain btn--sm"
            id="plan-label-btn"
            data-action="plan-pick"
            aria-label="跳到某一天"
            onClick={(e) => props.onPickDate(e.currentTarget)}
          >
            <span id="plan-label" className="num">
              {label}
            </span>
          </button>
          <button
            type="button"
            className="ibtn"
            id="plan-next"
            aria-label={weekMode ? "下一周" : "下一日"}
            onClick={() => props.onShift(weekMode ? 7 : 1)}
          >
            <Icon name="chevron-right" />
          </button>
        </div>
        <button type="button" className="btn btn--plain btn--sm" id="plan-today-btn" onClick={props.onToday}>
          {weekMode ? "回到本周" : "回到今天"}
        </button>
        <span className="spacer" />
        <button type="button" className="btn btn--sm" data-action="plan-schedule" onClick={(e) => props.onScheduleExisting(null, e.currentTarget)}>
          安排已有任务
        </button>
      </div>
      <div className="page-scroll">
        <div className="content">
          <NoticeBar notice={props.notice} onClose={props.onCloseNotice} />
          <div id="plan-body">{body ?? <LoadingState label="正在读取计划…" />}</div>
        </div>
      </div>
    </section>
  );
}

function DayCell({
  day,
  today,
  onAddTask,
  onToggle,
  onOpen,
}: {
  day: PlanDay;
  today: string;
  onAddTask: (date: string, anchorEl: HTMLElement) => void;
  onToggle: (id: string, done: boolean) => void;
  onOpen: (id: string, trigger: HTMLElement) => void;
}) {
  const isToday = day.date === today;
  return (
    <div className={isToday ? "day-cell is-today" : "day-cell"} role="listitem" aria-label={fmtMDW(day.date)} data-day={day.date}>
      <div className="day-head">
        <span className="day-wd">{weekday(day.date)}</span>
        <span className="day-num num">{parseIsoDate(day.date).getDate()}</span>
        <button
          type="button"
          className="day-add"
          data-action="plan-add"
          data-date={day.date}
          aria-label={`在 ${fmtMD(day.date)} 新增任务`}
          onClick={(e) => onAddTask(day.date, e.currentTarget)}
        >
          <Icon name="plus" />
        </button>
      </div>
      {day.open.length === 0 && day.done.length === 0 ? (
        <span className="day-empty">无安排</span>
      ) : (
        <>
          {day.open.map((task) => (
            <PlanTask key={task.id} task={task} onToggle={onToggle} onOpen={onOpen} />
          ))}
          {day.done.map((task) => (
            <PlanTask key={task.id} task={task} onToggle={onToggle} onOpen={onOpen} />
          ))}
        </>
      )}
    </div>
  );
}

/** 周视图的紧凑任务行：14px 小圆勾 + 标题（最多两行）；状态切换与打开详情同其他列表。 */
function PlanTask({
  task,
  onToggle,
  onOpen,
}: {
  task: TaskRow;
  onToggle: (id: string, done: boolean) => void;
  onOpen: (id: string, trigger: HTMLElement) => void;
}) {
  const done = task.status === "done";
  return (
    <div className={done ? "plan-task is-done" : "plan-task"}>
      <label className="cb-hit cb-hit--sm">
        <input
          type="checkbox"
          className="cb cb--sm"
          data-toggle-id={task.id}
          checked={done}
          onChange={(e) => onToggle(task.id, e.target.checked)}
          onKeyDown={movePlanFocus}
          aria-label={`${done ? "重新打开" : "完成"}：${task.title}`}
        />
      </label>
      <button
        type="button"
        className="plan-task-title"
        data-open-id={task.id}
        title={task.title}
        onClick={(e) => onOpen(task.id, e.currentTarget)}
        onKeyDown={movePlanFocus}
      >
        {task.title}
      </button>
    </div>
  );
}

/** ↑ / ↓ 在同一天格的任务行之间移动焦点（到行标题）。 */
function movePlanFocus(e: KeyboardEvent<HTMLElement>): void {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const item = e.currentTarget.closest(".plan-task");
  const cell = item?.parentElement;
  if (!item || !cell) return;
  const items = Array.from(cell.querySelectorAll<HTMLElement>(":scope > .plan-task"));
  const index = items.indexOf(item as HTMLElement);
  const next = items[index + (e.key === "ArrowDown" ? 1 : -1)];
  if (next) {
    e.preventDefault();
    next.querySelector<HTMLElement>(".plan-task-title")?.focus();
  }
}
