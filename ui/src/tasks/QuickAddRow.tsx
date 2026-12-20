// 内联新建行（Reminders 式；ui-design v0.3 §7.1、§7.2）：一张 44 高小卡，
// Enter 提交、输入法组字中的回车不提交；空标题 / 超限在卡下红字提示并保留输入。

import type { KeyboardEvent } from "react";
import { isImeComposing } from "../shared/dom.ts";
import { relDay } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";

export interface QuickAddRowProps {
  placeholder: string;
  ariaLabel: string;
  text: string;
  error: string;
  /** fixed：日期固定（今日「今天」）；pick：可点开日历的日期胶囊（任务页） */
  dateMode: "fixed" | "pick";
  fixedLabel?: string;
  date: string | null;
  today: string;
  onTextChange: (value: string) => void;
  onSubmit: () => void;
  onPickDate?: (anchor: HTMLElement) => void;
  onEscape?: () => void;
}

export function QuickAddRow(props: QuickAddRowProps) {
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (isImeComposing(e)) return;
    if (e.key === "Enter") {
      e.preventDefault();
      props.onSubmit();
    } else if (e.key === "Escape" && props.onEscape && e.currentTarget.value === "") {
      e.preventDefault();
      props.onEscape();
    }
  };

  return (
    <>
      <div className={props.error ? "qa is-invalid" : "qa"} data-quick-add>
        <Icon name="plus" />
        <input
          className="qa-input"
          data-qrow-input
          placeholder={props.placeholder}
          aria-label={props.ariaLabel}
          aria-describedby="qrow-err"
          aria-invalid={props.error ? true : undefined}
          autoComplete="off"
          value={props.text}
          onChange={(e) => props.onTextChange(e.target.value)}
          onKeyDown={onKeyDown}
        />
        {props.dateMode === "fixed" ? (
          <span className="chip" style={{ pointerEvents: "none" }}>
            {props.fixedLabel ?? "今天"}
          </span>
        ) : (
          <button
            type="button"
            className="chip"
            data-qrow-date
            aria-label="选择计划日期"
            onClick={(e) => props.onPickDate?.(e.currentTarget)}
          >
            {props.date ? relDay(props.date, props.today) : "未安排"}
          </button>
        )}
        <button type="button" className="btn btn--primary btn--sm" data-qrow-submit onClick={props.onSubmit}>
          创建
        </button>
      </div>
      <p className="qa-err" id="qrow-err" role="alert" hidden={!props.error}>
        {props.error}
      </p>
    </>
  );
}
