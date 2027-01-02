// 回顾页（P-05，ui-design v0.3 §7.5）：范围（最近七天 / 自然周）+ 三张统计卡 + 三节分组卡。
// 范围、列表与摘要数字全部来自后端投影（view_review）；这里只负责呈现与交互。

import type { ReviewView } from "../shared/contract.ts";
import { localDateOf, relDay } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { LoadingState } from "../shared/LoadingState.tsx";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { Segmented } from "../shared/Segmented.tsx";
import { displayTitle } from "../notes/autosave.ts";
import { TaskItem } from "../tasks/TaskItem.tsx";
import { VIRTUAL_ROW_H, VirtualRows } from "../tasks/VirtualRows.tsx";
import {
  reviewRangeLabel,
  reviewResetLabel,
  reviewShiftLabels,
  type ReviewRangeMode,
} from "./range.ts";

export interface ReviewPageProps {
  today: string;
  rangeMode: ReviewRangeMode;
  /** 当前范围（由 App 按模式与锚点计算），用于工具栏标签 */
  from: string;
  to: string;
  view: ReviewView | null;
  hasDetail: boolean;
  notice: Notice | null;
  onCloseNotice: () => void;
  onRangeModeChange: (mode: ReviewRangeMode) => void;
  /** 平移一段（±7 天） */
  onShift: (days: number) => void;
  /** 回到最近七天 / 回到本周（锚点回到今天） */
  onReset: () => void;
  onOpenTask: (id: string, trigger: HTMLElement) => void;
  onTaskMenu: (id: string, anchor: HTMLElement) => void;
  onToggle: (id: string, done: boolean) => void;
  onOpenNote: (noteId: string) => void;
  /** 就地安排到今天（技术方案 §24.4）：走与任务菜单「安排到今天」相同的写路径 */
  onScheduleToday: (taskId: string) => void;
  onReschedule: (taskId: string, anchor: HTMLElement) => void;
  onUnschedule: (taskId: string) => void;
}

const RANGE_OPTIONS: { value: ReviewRangeMode; label: string }[] = [
  { value: "recent7", label: "最近七天" },
  { value: "week", label: "自然周" },
];

export function ReviewPage(props: ReviewPageProps) {
  const { view } = props;
  const shift = reviewShiftLabels(props.rangeMode);
  const label = props.from && props.to ? reviewRangeLabel(props.from, props.to) : "";

  return (
    <section className={props.hasDetail ? "page has-detail" : "page"} id="page-review" aria-labelledby="h-review">
      <div className="toolbar" data-tauri-drag-region>
        <h1 className="page-title" id="h-review">
          回顾
        </h1>
        <Segmented label="回顾范围" options={RANGE_OPTIONS} value={props.rangeMode} onChange={props.onRangeModeChange} />
        <div className="review-nav">
          <button
            type="button"
            className="ibtn"
            id="review-prev"
            aria-label={shift.prev}
            onClick={() => props.onShift(-7)}
          >
            <Icon name="chevron-left" />
          </button>
          <span className="btn btn--plain btn--sm review-label" id="review-label" aria-live="polite">
            {label}
          </span>
          <button
            type="button"
            className="ibtn"
            id="review-next"
            aria-label={shift.next}
            onClick={() => props.onShift(7)}
          >
            <Icon name="chevron-right" />
          </button>
        </div>
        <button
          type="button"
          className="btn btn--plain btn--sm"
          id="review-today-btn"
          data-action="review-reset"
          onClick={props.onReset}
        >
          {reviewResetLabel(props.rangeMode)}
        </button>
        <span className="spacer" />
        <span className="meta" id="review-hint">
          按当前记录统计
        </span>
      </div>
      <div className="page-scroll">
        <div className="content" id="review-content">
          <NoticeBar notice={props.notice} onClose={props.onCloseNotice} />
          {view ? (
            <>
              <div className="stats" aria-label="摘要">
                <div className="stat">
                  <span className="stat-num num" data-stat="completed">
                    {view.summary.completed_tasks}
                  </span>
                  <span className="stat-label">完成任务</span>
                </div>
                <div className="stat">
                  <span className="stat-num num" data-stat="notes">
                    {view.summary.created_notes}
                  </span>
                  <span className="stat-label">新建笔记</span>
                </div>
                <div className="stat">
                  <span className="stat-num num" data-stat="plans">
                    {view.summary.pending_plans}
                  </span>
                  <span className="stat-label">待继续计划</span>
                </div>
              </div>

              <section className="group" aria-label="完成的任务">
                <h2 className="group-title">
                  <span>完成的任务</span>
                  <span className="count num">{view.completed_tasks.length}</span>
                </h2>
                {view.completed_tasks.length > 0 ? (
                  <VirtualRows
                    items={view.completed_tasks}
                    ariaLabel="完成的任务"
                    renderRow={(task, index) => (
                      <TaskItem
                        key={task.id}
                        task={task}
                        today={props.today}
                        showDate
                        onToggle={props.onToggle}
                        onOpen={props.onOpenTask}
                        onMenu={props.onTaskMenu}
                        style={{ top: index * VIRTUAL_ROW_H }}
                        virtualFirst={index === 0}
                      />
                    )}
                  />
                ) : (
                  <div className="empty review-empty">
                    <Icon name="tasks" />
                    <p className="empty-title">这段时间没有完成的任务</p>
                  </div>
                )}
              </section>

              <section className="group" aria-label="新建的笔记">
                <h2 className="group-title">
                  <span>新建的笔记</span>
                  <span className="count num">{view.created_notes.length}</span>
                </h2>
                {view.created_notes.length > 0 ? (
                  <VirtualRows
                    items={view.created_notes}
                    ariaLabel="新建的笔记"
                    renderRow={(note, index) => (
                      <li
                        key={note.id}
                        className={index === 0 ? "row is-vfirst" : "row"}
                        style={{ top: index * VIRTUAL_ROW_H }}
                      >
                        <button
                          type="button"
                          className="row-title"
                          data-note-id={note.id}
                          onClick={() => props.onOpenNote(note.id)}
                        >
                          {displayTitle(note.title)}
                        </button>
                        <span className="row-meta">
                          <span className="meta num">{`创建于 ${relDay(localDateOf(note.created_at), props.today)}`}</span>
                        </span>
                      </li>
                    )}
                  />
                ) : (
                  <div className="empty review-empty">
                    <Icon name="notes" />
                    <p className="empty-title">这段时间没有新建的笔记</p>
                  </div>
                )}
              </section>

              <section className="group" aria-label="待继续的计划">
                <h2 className="group-title">
                  <span>待继续的计划</span>
                  <span className="count num">{view.pending_plans.length}</span>
                </h2>
                {view.pending_plans.length > 0 ? (
                  <VirtualRows
                    items={view.pending_plans}
                    ariaLabel="待继续的计划"
                    renderRow={(task, index) => {
                      const overdue = !!task.planned_date && task.planned_date < props.today;
                      return (
                        <li
                          key={task.id}
                          className={index === 0 ? "row review-plan-row is-vfirst" : "row review-plan-row"}
                          style={{ top: index * VIRTUAL_ROW_H }}
                        >
                          <button
                            type="button"
                            className="row-title"
                            data-open-id={task.id}
                            onClick={(e) => props.onOpenTask(task.id, e.currentTarget)}
                          >
                            {task.title}
                          </button>
                          <span className="row-meta">
                            {overdue ? <span className="tag tag--amber">待续</span> : null}
                            <span className="meta num">{task.planned_date ? relDay(task.planned_date, props.today) : ""}</span>
                            <button
                              type="button"
                              className="btn btn--plain btn--sm"
                              data-action="schedule-today"
                              data-id={task.id}
                              disabled={task.planned_date === props.today}
                              onClick={() => props.onScheduleToday(task.id)}
                            >
                              安排到今天
                            </button>
                            <button
                              type="button"
                              className="btn btn--plain btn--sm"
                              data-action="reschedule"
                              data-id={task.id}
                              onClick={(e) => props.onReschedule(task.id, e.currentTarget)}
                            >
                              改期
                            </button>
                            <button
                              type="button"
                              className="btn btn--plain btn--sm"
                              data-action="unschedule"
                              data-id={task.id}
                              onClick={() => props.onUnschedule(task.id)}
                            >
                              取消安排
                            </button>
                          </span>
                        </li>
                      );
                    }}
                  />
                ) : (
                  <div className="empty review-empty">
                    <Icon name="plan" />
                    <p className="empty-title">这段时间没有待继续的计划</p>
                  </div>
                )}
              </section>
            </>
          ) : (
            <LoadingState label="正在汇总这段记录…" />
          )}
        </div>
      </div>
    </section>
  );
}
