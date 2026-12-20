// 任务行（今日三组与任务页共用）：圆形完成控件 18px、标题按钮、右侧元信息与 ⋯ 菜单。
// 点击标题打开详情；点击完成控件切换状态，两种操作不互相触发（产品 6.2）。

import type { CSSProperties, KeyboardEvent } from "react";
import type { TaskRow } from "../shared/contract.ts";
import { fmtMD, localDateOf, relDay } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";

export interface TaskItemProps {
  task: TaskRow;
  today: string;
  /** 待续任务：行右侧加「待续」橙标签 + 「计划于 X 月 X 日」 */
  overdue?: boolean;
  /** 显示日期：未完成显示相对日 / 未安排；已完成显示「完成于 …」 */
  showDate?: boolean;
  onToggle: (id: string, done: boolean) => void;
  onOpen: (id: string, trigger: HTMLElement) => void;
  onMenu: (id: string, anchor: HTMLElement) => void;
  /** 窗口化列表：绝对定位的 top；首行不画上分隔线 */
  style?: CSSProperties;
  virtualFirst?: boolean;
}

/** ↑ / ↓ 在同一列表的任务行之间移动焦点（到行标题）。 */
function moveRowFocus(e: KeyboardEvent<HTMLElement>): void {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const row = e.currentTarget.closest(".row");
  const parent = row?.parentElement;
  if (!row || !parent) return;
  const rows = Array.from(parent.querySelectorAll<HTMLElement>(":scope > .row")).filter(
    (r) => r.querySelector(".row-title") !== null,
  );
  const index = rows.indexOf(row as HTMLElement);
  const next = rows[index + (e.key === "ArrowDown" ? 1 : -1)];
  if (next) {
    e.preventDefault();
    next.querySelector<HTMLElement>(".row-title")?.focus();
  }
}

export function TaskItem({ task, today, overdue = false, showDate = false, onToggle, onOpen, onMenu, style, virtualFirst = false }: TaskItemProps) {
  const done = task.status === "done";
  return (
    <li className={`${done ? "row task-row is-done" : "row task-row"}${virtualFirst ? " is-vfirst" : ""}`} style={style}>
      <label className="cb-hit">
        <input
          type="checkbox"
          className="cb"
          data-toggle-id={task.id}
          checked={done}
          onChange={(e) => onToggle(task.id, e.target.checked)}
          onKeyDown={moveRowFocus}
          aria-label={`${done ? "重新打开" : "完成"}：${task.title}`}
        />
      </label>
      <button
        type="button"
        className="row-title"
        data-open-id={task.id}
        onClick={(e) => onOpen(task.id, e.currentTarget)}
        onKeyDown={moveRowFocus}
      >
        {task.title}
      </button>
      <span className="row-meta">
        {overdue && task.planned_date ? (
          <>
            <span className="tag tag--amber">待续</span>
            <span className="meta num">计划于 {fmtMD(task.planned_date)}</span>
          </>
        ) : null}
        {showDate ? (
          done && task.completed_at ? (
            <span className="meta num">完成于 {relDay(localDateOf(task.completed_at), today)}</span>
          ) : (
            <span className="meta num">{task.planned_date ? relDay(task.planned_date, today) : "未安排"}</span>
          )
        ) : null}
        {task.linked_notes > 0 ? (
          <span className="link-count" aria-label={`${task.linked_notes} 篇关联笔记`}>
            <Icon name="doc" />
            <span className="num">{task.linked_notes}</span>
          </span>
        ) : null}
        <button
          type="button"
          className="ibtn row-more"
          data-menu-id={task.id}
          aria-label={`更多操作：${task.title}`}
          onClick={(e) => onMenu(task.id, e.currentTarget)}
        >
          <Icon name="more" />
        </button>
      </span>
    </li>
  );
}
