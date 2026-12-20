// 内联新建行（Reminders 式；ui-design v0.3 §7.1、§7.2）：一张 44 高小卡，
// Enter 提交、输入法组字中的回车不提交；空标题 / 超限在卡下红字提示并保留输入。
// 日期胶囊可点开日历；任务页还支持轻量日期解析（「写报告 明天」）与内联高亮，胶囊可覆盖 / 清除自动结果。

import { useEffect, useRef, type KeyboardEvent } from "react";
import { isImeComposing } from "../shared/dom.ts";
import { relDay } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { effectiveQuickDate, parseQuickDate } from "./quickDate.ts";

export interface QuickAddRowProps {
  placeholder: string;
  ariaLabel: string;
  text: string;
  error: string;
  /** fixed：日期固定（今日「今天」 / 计划页所选日）；pick：可点开日历的日期胶囊（任务页） */
  dateMode: "fixed" | "pick";
  fixedLabel?: string;
  date: string | null;
  today: string;
  /** 用户显式清除了日期胶囊：不再采用自动识别结果，日期词也保留在标题里 */
  dateCleared?: boolean;
  onTextChange: (value: string) => void;
  onSubmit: () => void;
  onPickDate?: (anchor: HTMLElement) => void;
  onClearDate?: () => void;
  onEscape?: () => void;
}

const EMPTY_PARSE = { title: "", date: null, match: null } as const;

export function QuickAddRow(props: QuickAddRowProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const mirrorInnerRef = useRef<HTMLSpanElement>(null);

  const parsed =
    props.dateMode === "pick" && !props.dateCleared && props.text
      ? parseQuickDate(props.text, props.today)
      : EMPTY_PARSE;
  const effective = props.dateMode === "pick" ? effectiveQuickDate(parsed, props.date, !!props.dateCleared) : null;
  const auto = props.dateMode === "pick" && !props.date && !props.dateCleared && parsed.date !== null;
  const match = parsed.match;

  const syncScroll = (): void => {
    const el = inputRef.current;
    const inner = mirrorInnerRef.current;
    if (el && inner) inner.style.transform = `translateX(${-el.scrollLeft}px)`;
  };
  useEffect(syncScroll);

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
        <span className={match ? "qa-input-wrap has-hl" : "qa-input-wrap"}>
          {match ? (
            <span className="qa-mirror" aria-hidden="true">
              <span className="qa-mirror-inner" ref={mirrorInnerRef}>
                {props.text.slice(0, match.start)}
                <mark className="qa-hl">{props.text.slice(match.start, match.end)}</mark>
                {props.text.slice(match.end)}
              </span>
            </span>
          ) : null}
          <input
            ref={inputRef}
            className="qa-input"
            data-qrow-input
            placeholder={props.placeholder}
            aria-label={props.ariaLabel}
            aria-describedby="qrow-err"
            aria-invalid={props.error ? true : undefined}
            autoComplete="off"
            spellCheck={false}
            value={props.text}
            onChange={(e) => props.onTextChange(e.target.value)}
            onScroll={syncScroll}
            onKeyDown={onKeyDown}
          />
        </span>
        {props.dateMode === "fixed" ? (
          <span className="chip" style={{ pointerEvents: "none" }}>
            {props.fixedLabel ?? "今天"}
          </span>
        ) : (
          <span className="qa-date">
            <button
              type="button"
              className={auto ? "chip is-auto" : "chip"}
              data-qrow-date
              data-auto={auto ? "true" : undefined}
              aria-label={effective ? `计划日期：${relDay(effective, props.today)}，点击更改` : "选择计划日期"}
              onClick={(e) => props.onPickDate?.(e.currentTarget)}
            >
              {effective ? relDay(effective, props.today) : "未安排"}
            </button>
            {effective && props.onClearDate ? (
              <button
                type="button"
                className="ibtn qa-clear-date"
                data-qrow-clear-date
                aria-label="清除计划日期"
                onClick={props.onClearDate}
              >
                <Icon name="close" small />
              </button>
            ) : null}
          </span>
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
