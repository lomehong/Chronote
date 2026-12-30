// 对话区（ui-design S23）：用户的话是右侧的强调色气泡；助手的回答没有气泡，像短文一样排在页面上；
// 连续的工具调用收成过程线（Trail.tsx）。复制 / 重新生成挂在回答下方——最后一条常驻，其余悬停出现。

import { useMemo, useState, type ReactNode } from "react";
import type { AgentDisplayMessage, AgentToolDetail } from "../shared/contract.ts";
import { fmtStamp } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { AgentMarkdown } from "./AgentMarkdown.tsx";
import type { LiveEntry } from "./liveTranscript.ts";
import type { NoteLinkRef } from "../shared/noteLinks.ts";
import type { NoteTitleCandidate } from "./noteRefLinks.ts";
import { Trail } from "./Trail.tsx";
import { buildThread, regenerateAnchor, type ThreadBlock } from "./threadModel.ts";

interface Props {
  messages: AgentDisplayMessage[];
  live: LiveEntry[];
  toolDetails: AgentToolDetail[];
  truncated: boolean;
  /** 回合进行中：过程线展开并报告进度 */
  busy: boolean;
  elapsed: number;
  /** 还没有任何消息时显示在对话容器里的内容（空状态） */
  empty: ReactNode;
  onRegenerate: () => void;
  onOpenLink: (href: string) => void;
  /** 笔记链接（技术方案 §32）：跳到对应笔记（含章节 / 文字定位） */
  onOpenNoteLink: (ref: NoteLinkRef) => void;
  /** 标题兜底用的活笔记清单 */
  noteTitles: readonly NoteTitleCandidate[];
}

export function AgentThread({
  messages,
  live,
  toolDetails,
  truncated,
  busy,
  elapsed,
  empty,
  onRegenerate,
  onOpenLink,
  onOpenNoteLink,
  noteTitles,
}: Props) {
  const blocks = useMemo(() => buildThread(messages, live, toolDetails), [messages, live, toolDetails]);
  // 「重新生成」只挂在最后一条回答（或错误）上：后端重跑的就是最后一轮。
  const anchor = regenerateAnchor(blocks);
  const lastIndex = blocks.length - 1;
  // 对话容器（role="log"）始终在：读屏软件依赖一个一直存在的 live region，空状态也放在它里面。
  if (blocks.length === 0) {
    return (
      <div className="agent-thread" role="log" aria-label="与助手的对话">
        {empty}
      </div>
    );
  }
  return (
    <div className="agent-thread" role="log" aria-label="与助手的对话">
      {truncated ? (
        <p className="agent-truncated" data-field="display-truncated">
          较早的消息已不再显示
        </p>
      ) : null}
      {blocks.map((block, index) => {
        if (block.kind === "trail") {
          return (
            <Trail
              key={block.key}
              summary={block.summary}
              steps={block.steps}
              live={block.live}
              isTail={busy && index === lastIndex}
              elapsed={elapsed}
              onOpenLink={onOpenLink}
            />
          );
        }
        if (block.kind === "user") {
          return <UserMessage key={block.key} block={block} />;
        }
        if (block.kind === "error") {
          return <ErrorNote key={block.key} block={block} last={index === anchor && !busy} onRegenerate={onRegenerate} />;
        }
        return (
          <AssistantMessage
            key={block.key}
            block={block}
            last={index === anchor}
            showRegenerate={index === anchor && !busy}
            onRegenerate={onRegenerate}
            onOpenLink={onOpenLink}
            onOpenNoteLink={onOpenNoteLink}
            noteTitles={noteTitles}
          />
        );
      })}
    </div>
  );
}

function UserMessage({ block }: { block: Extract<ThreadBlock, { kind: "user" }> }) {
  return (
    <div className="agent-msg agent-msg--user" data-role={block.createdAt === null ? "user-live" : "user"}>
      <div className="agent-bubble">{block.text}</div>
      {block.createdAt === null ? null : (
        <Actions time={fmtStamp(block.createdAt)}>
          <CopyAction text={block.text} />
        </Actions>
      )}
    </div>
  );
}

function AssistantMessage({
  block,
  last,
  showRegenerate,
  onRegenerate,
  onOpenLink,
  onOpenNoteLink,
  noteTitles,
}: {
  block: Extract<ThreadBlock, { kind: "assistant" }>;
  last: boolean;
  showRegenerate: boolean;
  onRegenerate: () => void;
  onOpenLink: (href: string) => void;
  onOpenNoteLink: (ref: NoteLinkRef) => void;
  noteTitles: readonly NoteTitleCandidate[];
}) {
  const live = block.live;
  return (
    <div
      className={last ? "agent-msg agent-msg--assistant is-last" : "agent-msg agent-msg--assistant"}
      data-role={live ? "assistant-stream" : "assistant"}
      aria-live={live ? "polite" : undefined}
    >
      <AgentMarkdown
        text={block.text}
        noteTitles={noteTitles}
        onOpenNoteLink={onOpenNoteLink}
        onOpenExternalLink={onOpenLink}
      />
      {live ? null : (
        <Actions time={fmtStamp(block.createdAt ?? "")}>
          <CopyAction text={block.text} />
          {showRegenerate ? <RegenerateAction onRegenerate={onRegenerate} /> : null}
        </Actions>
      )}
    </div>
  );
}

function ErrorNote({ block, last, onRegenerate }: { block: Extract<ThreadBlock, { kind: "error" }>; last: boolean; onRegenerate: () => void }) {
  return (
    <div className={last ? "agent-msg agent-msg--error is-last" : "agent-msg agent-msg--error"} data-role="error">
      <p className="agent-note" role="alert">
        <Icon name="warn" small />
        <span className="agent-note-body">
          <span>{block.title}</span>
          {block.detail ? <span className="agent-note-detail">{block.detail}</span> : null}
        </span>
      </p>
      <Actions time={null}>
        <CopyAction text={block.text} />
        {last ? <RegenerateAction onRegenerate={onRegenerate} /> : null}
      </Actions>
    </div>
  );
}

/** 消息下方的操作行：悬停或聚焦时出现；最后一条回答上常驻。 */
function Actions({ time, children }: { time: string | null; children: ReactNode }) {
  return (
    <div className="agent-actions">
      {children}
      {time ? <span className="agent-time num">{time}</span> : null}
    </div>
  );
}

function CopyAction({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = (): void => {
    void navigator.clipboard
      .writeText(text)
      .then(() => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1200);
      })
      .catch(() => {});
  };
  return (
    <button
      type="button"
      className={copied ? "agent-action is-done" : "agent-action"}
      data-action="agent-copy"
      onClick={copy}
    >
      {copied ? "已复制" : "复制"}
    </button>
  );
}

function RegenerateAction({ onRegenerate }: { onRegenerate: () => void }) {
  return (
    <button type="button" className="agent-action" data-action="agent-regenerate" onClick={onRegenerate}>
      重新生成
    </button>
  );
}
