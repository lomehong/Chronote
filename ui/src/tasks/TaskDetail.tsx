// 任务详情栏（ui-design v0.3 §7.6，340px；窄窗口与笔记页为整宽独立层并显示返回键）。
// 标题与描述是显式提交的编辑缓冲；状态、计划日期与关联笔记即时操作。

import { useEffect, useRef } from "react";
import type { Task, TaskLinksView } from "../shared/contract.ts";
import { autoGrow, setCaretEnd } from "../shared/dom.ts";
import { fmtMDW, fmtStamp } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { displayTitle } from "../notes/autosave.ts";

export interface DetailErrors {
  title?: string;
  description?: string;
}

export interface TaskDetailProps {
  task: Task;
  draftTitle: string;
  draftDescription: string;
  errors: DetailErrors;
  dirty: boolean;
  today: string;
  /** 笔记页上的任务详情为独立层（整块覆盖主区，顶部显示返回键）—— ui-design §7.6 */
  isLayer: boolean;
  /** 关联笔记区（view_task_links 投影；null = 尚未加载） */
  links: TaskLinksView | null;
  onDraftChange: (field: "title" | "description", value: string) => void;
  onSave: () => void;
  onCancel: () => void;
  onClose: () => void;
  onToggle: () => void;
  onDateToday: () => void;
  onDateClear: () => void;
  onDatePick: (anchor: HTMLElement) => void;
  onTrash: () => void;
  onOpenNote: (noteId: string, trigger: HTMLElement) => void;
  onLinkExisting: (anchor: HTMLElement) => void;
  onNewNote: () => void;
  onGotoTrash: () => void;
}

export function TaskDetail(props: TaskDetailProps) {
  const { task } = props;
  const done = task.status === "done";
  const titleRef = useRef<HTMLTextAreaElement>(null);
  const descRef = useRef<HTMLTextAreaElement>(null);

  // 打开（或切换到另一个任务）时：把光标放到标题末尾。
  useEffect(() => {
    const el = titleRef.current;
    if (!el) return;
    autoGrow(el);
    el.focus();
    setCaretEnd(el);
  }, [task.id]);

  // 每次渲染后按内容增高两个多行文本框。
  useEffect(() => {
    autoGrow(titleRef.current);
    autoGrow(descRef.current);
  });

  return (
    <aside
      className={["detail", props.isLayer ? "is-layer" : "", props.dirty ? "is-dirty" : ""].filter(Boolean).join(" ")}
      id="detail"
      aria-label="任务详情"
      tabIndex={-1}
    >
      <div className="detail-head">
        <button type="button" className="ibtn detail-back" aria-label="返回" onClick={props.onClose}>
          <Icon name="back" />
        </button>
        <span className="detail-kind">任务</span>
        <button type="button" className="ibtn" aria-label="关闭" data-detail-close onClick={props.onClose}>
          <Icon name="close" />
        </button>
      </div>
      <div className="detail-body">
        <textarea
          ref={titleRef}
          className={props.errors.title ? "detail-title is-invalid" : "detail-title"}
          data-field="title"
          rows={1}
          aria-label="标题"
          aria-invalid={props.errors.title ? true : undefined}
          aria-describedby="dt-title-err"
          placeholder="要做什么？"
          value={props.draftTitle}
          onChange={(e) => props.onDraftChange("title", e.target.value)}
        />
        <p className="qa-err detail-err" id="dt-title-err" role="alert" hidden={!props.errors.title}>
          {props.errors.title ?? ""}
        </p>
        <textarea
          ref={descRef}
          className={props.errors.description ? "detail-desc is-invalid" : "detail-desc"}
          data-field="description"
          rows={1}
          aria-label="描述"
          aria-invalid={props.errors.description ? true : undefined}
          aria-describedby="dt-desc-err"
          placeholder="添加描述…（可选）"
          value={props.draftDescription}
          onChange={(e) => props.onDraftChange("description", e.target.value)}
        />
        <p className="qa-err detail-err" id="dt-desc-err" role="alert" hidden={!props.errors.description}>
          {props.errors.description ?? ""}
        </p>

        <div className="prop">
          <span className="prop-label">状态</span>
          <span className="prop-value">
            <label className="cb-hit cb-hit--sm">
              <input
                type="checkbox"
                className="cb cb--sm"
                data-detail-cb
                checked={done}
                onChange={props.onToggle}
                aria-label={done ? "重新打开" : "完成"}
              />
            </label>
            {done ? "已完成" : "未完成"}
          </span>
          <div className="prop-actions">
            <button
              type="button"
              className="btn btn--plain btn--sm"
              data-detail-toggle-btn
              onClick={props.onToggle}
            >
              {done ? "重新打开" : "标记为已完成"}
            </button>
          </div>
        </div>

        <div className="prop">
          <span className="prop-label">计划日期</span>
          <span className={task.planned_date ? "prop-value" : "prop-value is-unset"}>
            {task.planned_date ? fmtMDW(task.planned_date) : "未安排"}
          </span>
          <div className="prop-actions">
            <button
              type="button"
              className="btn btn--plain btn--sm"
              data-detail-date-today
              disabled={task.planned_date === props.today}
              onClick={props.onDateToday}
            >
              今天
            </button>
            <button
              type="button"
              className="btn btn--plain btn--sm"
              data-detail-date-pick
              onClick={(e) => props.onDatePick(e.currentTarget)}
            >
              选择日期
            </button>
            <button
              type="button"
              className="btn btn--plain btn--sm"
              data-detail-date-clear
              disabled={!task.planned_date}
              onClick={props.onDateClear}
            >
              取消安排
            </button>
          </div>
        </div>

        <div className="prop prop--links">
          <span className="prop-label">关联笔记</span>
          <ul className="link-list" aria-label="关联笔记">
            {props.links
              ? props.links.notes.map((note) => (
                  <li key={note.id}>
                    <button
                      type="button"
                      className="link-item"
                      data-action="open-note"
                      data-note-id={note.id}
                      onClick={(e) => props.onOpenNote(note.id, e.currentTarget)}
                    >
                      <Icon name="doc" />
                      <span>{displayTitle(note.title)}</span>
                    </button>
                  </li>
                ))
              : null}
            {props.links && props.links.hidden_notes > 0 ? (
              <li className="hidden-hint" data-hidden-notes={props.links.hidden_notes}>
                <Icon name="warn" small />
                {`${props.links.hidden_notes} 篇关联笔记在回收站`}
                <button
                  type="button"
                  className="btn btn--plain btn--sm hidden-action"
                  data-action="goto-trash"
                  onClick={props.onGotoTrash}
                >
                  前往回收站
                </button>
              </li>
            ) : null}
            {props.links && props.links.notes.length === 0 && props.links.hidden_notes === 0 ? (
              <li className="link-empty">还没有关联的笔记</li>
            ) : null}
          </ul>
          <div className="prop-actions">
            <button
              type="button"
              className="btn btn--plain btn--sm"
              data-action="detail-link-note"
              onClick={(e) => props.onLinkExisting(e.currentTarget)}
            >
              关联已有笔记
            </button>
            <button
              type="button"
              className="btn btn--plain btn--sm"
              data-action="detail-new-note"
              onClick={props.onNewNote}
            >
              新建笔记
            </button>
          </div>
        </div>

        <p className="meta-line num">
          创建 {fmtStamp(task.created_at)} · 更新 {fmtStamp(task.updated_at)}
        </p>
      </div>
      <div className="detail-foot">
        <button type="button" className="btn btn--plain btn--sm btn--danger" data-detail-trash onClick={props.onTrash}>
          移入回收站
        </button>
        <span className="edit-actions">
          <button type="button" className="btn btn--sm" data-detail-cancel onClick={props.onCancel}>
            取消
          </button>
          <button type="button" className="btn btn--primary btn--sm" data-detail-save onClick={props.onSave}>
            保存
          </button>
        </span>
      </div>
    </aside>
  );
}
