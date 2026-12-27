// 过程线（ui-design S23）：一回合里连续的工具调用收成一行，展开后是带竖轨的步骤；
// 每一步再点开才是明细（参数 / 结果 / 原始数据）。
// 回合进行中默认展开，看得见每一步在做什么；结束后收起成一句摘要——过程退场，回答留在页面上。

import { useState } from "react";
import { Icon, Glyph } from "../shared/icons.tsx";
import {
  charCount,
  clip,
  isWebUrl,
  toolDetailModel,
  type ResultView,
  type ToolDetailModel,
} from "./toolPresent.ts";
import { trailHeadText, type TrailStep } from "./threadModel.ts";

interface TrailProps {
  summary: string;
  steps: TrailStep[];
  live: boolean;
  /** 回合进行中且它是最后一块：这一行同时报告进度与已用时 */
  isTail: boolean;
  elapsed: number;
  onOpenLink: (href: string) => void;
}

export function Trail({ summary, steps, live, isTail, elapsed, onOpenLink }: TrailProps) {
  const [open, setOpen] = useState(live);
  const head = trailHeadText({ summary, steps }, live, isTail, elapsed);
  return (
    <div className="agent-trail" data-role="trail">
      <button
        type="button"
        className="agent-trail-head"
        aria-expanded={open}
        onClick={() => setOpen((cur) => !cur)}
      >
        <span className="agent-trail-mark" aria-hidden="true">
          {head.busy ? <span className="spinner" /> : <Glyph name="agent" />}
        </span>
        <span className="agent-trail-summary" data-agent-activity-text={head.busy ? "" : undefined}>
          {head.text}
        </span>
        {steps.length > 1 ? <span className="agent-trail-count num">{steps.length} 步</span> : null}
        <Icon name="chevron-down" small />
      </button>
      {open ? (
        <ol className="agent-steps">
          {steps.map((step) => (
            <TrailStepRow key={step.key} step={step} onOpenLink={onOpenLink} />
          ))}
        </ol>
      ) : null}
    </div>
  );
}

function TrailStepRow({ step, onOpenLink }: { step: TrailStep; onOpenLink: (href: string) => void }) {
  const [open, setOpen] = useState(false);
  const canOpen = step.detail !== null;
  const model = open && step.detail ? toolDetailModel(step.detail) : null;
  return (
    <li
      className={step.failed ? "agent-step is-failed" : "agent-step"}
      data-role={step.live ? "tool-live" : "tool"}
      data-tool-name={step.name}
      data-tool-running={step.live ? String(step.running) : undefined}
    >
      <button
        type="button"
        className="agent-step-row"
        aria-expanded={canOpen ? open : undefined}
        disabled={!canOpen}
        onClick={() => setOpen((cur) => !cur)}
      >
        <span className="agent-step-label">{step.label}</span>
        <span className="agent-step-object">{step.objectText}</span>
        <span className="agent-step-outcome">{step.running ? "执行中…" : step.outcome}</span>
        {canOpen ? <Icon name="chevron-down" small className="agent-step-chev" /> : null}
      </button>
      {open && model && step.detail ? (
        <ToolDetail model={model} rawResult={step.detail.result} onOpenLink={onOpenLink} />
      ) : null}
    </li>
  );
}

/** 明细：失败原因 → 参数（字段名 + 值）→ 结果（按形状排成列表 / 正文 / 原始数据）→ 复制与原始数据。 */
function ToolDetail({
  model,
  rawResult,
  onOpenLink,
}: {
  model: ToolDetailModel;
  rawResult: string;
  onOpenLink: (href: string) => void;
}) {
  const [showRaw, setShowRaw] = useState(false);
  const [copied, setCopied] = useState(false);
  const hasResult = !model.failed && model.result.kind !== "json";
  const showSeparator = model.params.length > 0 && hasResult;
  const copy = (): void => {
    void navigator.clipboard
      .writeText(rawResult)
      .then(() => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1200);
      })
      .catch(() => {});
  };
  return (
    <div className="agent-tool-detail" data-role="tool-detail">
      {model.failed ? (
        <p className="agent-tool-reason">
          <Icon name="warn" small />
          <span>{model.reason}</span>
        </p>
      ) : null}
      {model.params.length > 0 ? (
        <dl className="agent-kv">
          {model.params.map((row) => (
            <div className="agent-kv-row" key={row.label}>
              <dt>{row.label}</dt>
              <dd className={row.mono ? "is-mono" : undefined}>{row.value}</dd>
            </div>
          ))}
        </dl>
      ) : null}
      {showSeparator ? <div className="agent-tool-sep" /> : null}
      {!model.failed ? <ResultBlock view={model.result} onOpenLink={onOpenLink} /> : null}
      <div className="agent-tool-foot">
        <button
          type="button"
          className={copied ? "agent-action is-done" : "agent-action"}
          data-action="agent-copy"
          onClick={copy}
        >
          {copied ? "已复制" : "复制结果"}
        </button>
        {model.result.kind !== "json" ? (
          <button
            type="button"
            className="agent-action"
            aria-expanded={showRaw}
            onClick={() => setShowRaw((cur) => !cur)}
          >
            {showRaw ? "收起原始数据" : "原始数据"}
          </button>
        ) : null}
      </div>
      {showRaw ? (
        <pre className="agent-raw">{`参数\n${model.rawArgs}\n\n结果\n${model.rawResult}`}</pre>
      ) : null}
    </div>
  );
}

/** 正文只先给开头，太长的由人决定要不要展开。 */
const TEXT_PREVIEW_CHARS = 600;

function ResultBlock({ view, onOpenLink }: { view: ResultView; onOpenLink: (href: string) => void }) {
  switch (view.kind) {
    case "search":
      return (
        <div className="agent-result">
          {view.note ? <p className="agent-result-note">{view.note}</p> : null}
          <ul className="agent-result-list">
            {view.items.map((item, index) => (
              <li className="agent-result-item" key={`${index}-${item.url}`}>
                {isWebUrl(item.url) ? (
                  <a
                    className="agent-result-title"
                    href={item.url}
                    onClick={(e) => {
                      e.preventDefault();
                      onOpenLink(item.url);
                    }}
                  >
                    {item.title}
                  </a>
                ) : (
                  <span className="agent-result-title">{item.title}</span>
                )}
                {item.host ? <span className="agent-result-url">{item.host}</span> : null}
                {item.snippet ? <span className="agent-result-snippet">{item.snippet}</span> : null}
              </li>
            ))}
          </ul>
        </div>
      );
    case "list":
      return (
        <div className="agent-result">
          {view.note ? <p className="agent-result-note">{view.note}</p> : null}
          <ul className="agent-result-list">
            {view.items.map((line, index) => (
              <li className="agent-result-item" key={`${index}-${line}`}>
                <span className="agent-result-title">{line}</span>
              </li>
            ))}
            {view.more > 0 ? <li className="agent-result-more">还有 {view.more} 条，见原始数据</li> : null}
          </ul>
        </div>
      );
    case "text":
      return <TextResult view={view} />;
    case "json":
      return (
        <div className="agent-result">
          <p className="agent-result-note">原始数据</p>
          <pre className="agent-raw">{view.pretty}</pre>
        </div>
      );
  }
}

function TextResult({ view }: { view: Extract<ResultView, { kind: "text" }> }) {
  const [expanded, setExpanded] = useState(false);
  const tooLong = [...view.text].length > TEXT_PREVIEW_CHARS;
  const shown = tooLong && !expanded ? clip(view.text, TEXT_PREVIEW_CHARS) : view.text;
  return (
    <div className="agent-result">
      {view.title ? <p className="agent-result-title">{view.title}</p> : null}
      {view.note ? <p className="agent-result-note">{view.note}</p> : null}
      {view.truncated ? <p className="agent-result-note">内容过长，这里只是截取到的一部分。</p> : null}
      <pre className="agent-result-text">{shown}</pre>
      {tooLong ? (
        <button
          type="button"
          className="agent-action"
          aria-expanded={expanded}
          onClick={() => setExpanded((cur) => !cur)}
        >
          {expanded ? "只看开头" : `展开全文（${charCount(view.text)}）`}
        </button>
      ) : null}
    </div>
  );
}
