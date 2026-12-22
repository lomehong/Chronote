// 助手页（Agent 扩展）：与内置模型对话、展示工具调用轨迹与错误。
// 所有网络与工具执行都在 Rust 后端完成；这里只负责呈现与键盘交互，不直接联网。
// 移入回收站 / 永久删除等高危工具会由后端发 `agent-confirmation` 事件，在主窗口弹出确认卡片。

import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import type { AgentDisplayMessage, AgentUiState } from "../shared/contract.ts";
import { autoGrow, isImeComposing } from "../shared/dom.ts";
import { fmtStamp } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";

const SUGGESTIONS = [
  "把明天的报告整理成任务",
  "今天还有哪些任务没完成？",
  "新建一篇笔记，并关联到明天的任务",
];

const providerName = (provider: string): string => (provider === "anthropic" ? "Anthropic" : "OpenAI 兼容");

function MessageRow({ message }: { message: AgentDisplayMessage }) {
  if (message.role === "tool") {
    const failed = message.text.startsWith("失败");
    return (
      <div className={failed ? "agent-tool is-failed" : "agent-tool"} title={message.text} data-role="tool">
        <span className="agent-tool-name">{message.tool_name ?? "工具"}</span>
        <span className="agent-tool-text">{message.text}</span>
      </div>
    );
  }
  if (message.role === "error") {
    return (
      <div className="agent-msg agent-msg--error" data-role="error">
        <div className="agent-bubble" role="alert">
          <Icon name="warn" />
          <span>{message.text}</span>
        </div>
      </div>
    );
  }
  return (
    <div className={`agent-msg agent-msg--${message.role}`} data-role={message.role}>
      <div className="agent-bubble">{message.text}</div>
      <span className="agent-msg-time num">{fmtStamp(message.created_at)}</span>
    </div>
  );
}

export function AgentPage({ onOpenSettings }: { onOpenSettings: (view: string | null) => void }) {
  const [state, setState] = useState<AgentUiState | null>(null);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [activity, setActivity] = useState<string | null>(null);
  const [streamText, setStreamText] = useState("");
  const [notice, setNotice] = useState<Notice | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const streamBufRef = useRef("");
  const streamRafRef = useRef<number | null>(null);
  const busyRef = useRef(false);
  busyRef.current = busy;

  const refresh = useCallback(async (): Promise<void> => {
    try {
      const next = await ipc.agentGetState();
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "读取助手状态失败", body: toIpcError(e).message });
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    let disposed = false;
    const unsubs: Array<() => void> = [];
    const track = (p: Promise<() => void>): void => {
      void p
        .then((fn) => {
          if (disposed) fn();
          else unsubs.push(fn);
        })
        .catch((e: unknown) => {
          console.warn("注册助手事件失败", e);
        });
    };
    track(
      listen<string>("agent-activity", (event) => {
        if (typeof event.payload === "string" && event.payload.trim() !== "") {
          // 工具调用开始、或助手进程纠正模型的「没有联网能力」回答时，流式草稿不再属于最终回答：清掉。
          if (event.payload.startsWith("调用工具：") || event.payload.startsWith("重新回答：")) {
            streamBufRef.current = "";
            if (streamRafRef.current !== null) {
              cancelAnimationFrame(streamRafRef.current);
              streamRafRef.current = null;
            }
            setStreamText("");
          }
          setActivity(event.payload);
        }
      }),
    );
    track(
      listen<{ kind?: unknown; text?: unknown }>("agent-stream", (event) => {
        const payload = event.payload;
        if (
          payload &&
          payload.kind === "delta" &&
          typeof payload.text === "string" &&
          payload.text !== ""
        ) {
          // 每帧最多提交一次增量，避免逐片段触发 React 更新（P5）。
          streamBufRef.current += payload.text;
          if (streamRafRef.current === null) {
            streamRafRef.current = requestAnimationFrame(() => {
              streamRafRef.current = null;
              const text = streamBufRef.current;
              streamBufRef.current = "";
              if (text !== "") setStreamText((cur) => cur + text);
            });
          }
        }
      }),
    );
    track(
      listen("agent-activity-done", () => {
        setActivity(null);
      }),
    );
    track(
      listen("agent-settings-changed", () => {
        if (!busyRef.current) void refresh();
      }),
    );
    const onFocus = (): void => {
      if (!busyRef.current) void refresh();
    };
    window.addEventListener("focus", onFocus);
    return () => {
      disposed = true;
      window.removeEventListener("focus", onFocus);
      if (streamRafRef.current !== null) {
        cancelAnimationFrame(streamRafRef.current);
        streamRafRef.current = null;
      }
      streamBufRef.current = "";
      for (const fn of unsubs) fn();
    };
  }, [refresh]);

  const messageCount = state?.messages.length ?? 0;
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messageCount, busy, activity, streamText]);

  const send = async (): Promise<void> => {
    if (busy || !state?.configured) return;
    const text = draft.trim();
    if (!text) return;
    setBusy(true);
    setNotice(null);
    setActivity("正在思考…");
    streamBufRef.current = "";
    if (streamRafRef.current !== null) {
      cancelAnimationFrame(streamRafRef.current);
      streamRafRef.current = null;
    }
    setStreamText("");
    setDraft("");
    if (inputRef.current) inputRef.current.style.height = "auto";
    try {
      const next = await ipc.agentSendMessage(text);
      setState(next);
    } catch (e) {
      const err = toIpcError(e);
      setNotice({ kind: "error", title: "发送失败", body: err.message });
      setDraft((cur) => (cur === "" ? text : cur));
      if (err.code === "agent_not_configured") void refresh();
    } finally {
      streamBufRef.current = "";
      if (streamRafRef.current !== null) {
        cancelAnimationFrame(streamRafRef.current);
        streamRafRef.current = null;
      }
      setBusy(false);
      setActivity(null);
      setStreamText("");
    }
  };

  const clear = async (): Promise<void> => {
    if (busy || messageCount === 0) return;
    setNotice(null);
    try {
      const next = await ipc.agentClearSession();
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "清空对话失败", body: toIpcError(e).message });
    }
  };

  const onComposerKey = (e: KeyboardEvent<HTMLTextAreaElement>): void => {
    if (isImeComposing(e)) return;
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void send();
    }
  };

  const pickSuggestion = (text: string): void => {
    setDraft(text);
    const el = inputRef.current;
    if (el) {
      el.focus();
      window.requestAnimationFrame(() => autoGrow(el));
    }
  };

  const configured = !!state?.configured;

  return (
    <section className="page agent-page" aria-labelledby="h-agent">
      <div className="toolbar" data-tauri-drag-region>
        <h1 className="page-title" id="h-agent">
          助手
        </h1>
        <span className="page-sub">
          {configured && state ? `${providerName(state.provider)} · ${state.model}` : "未配置模型"}
        </span>
        <span className="spacer" />
        <div className="agent-toolbar-actions">
          <button
            type="button"
            className="btn btn--sm"
            data-action="agent-open-settings"
            onClick={() => onOpenSettings("agent")}
          >
            模型设置
          </button>
          <button
            type="button"
            className="btn btn--sm"
            data-action="agent-clear"
            disabled={busy || messageCount === 0}
            onClick={() => void clear()}
          >
            清空对话
          </button>
        </div>
      </div>
      <div className="page-scroll" ref={scrollRef}>
        <div className="content agent-content">
          <NoticeBar notice={notice} onClose={() => setNotice(null)} />
          {state === null ? (
            <div className="agent-empty" aria-busy="true">
              <span className="spinner" aria-hidden="true" />
            </div>
          ) : !configured ? (
            <div className="agent-setup">
              <h2>先连接一个模型</h2>
              <p>
                在 设置 → 助手 里选择模型提供方并填写 Base URL、模型与 API Key，保存后就能在这里对话。没有配置时，应用保持离线。
              </p>
              <p>如果只想让外部 Agent 读写时简，也可以在 设置 → 助手 启用本地 MCP 接入。</p>
              <div className="actions">
                <button
                  type="button"
                  className="btn btn--primary"
                  data-action="agent-setup-open"
                  onClick={() => onOpenSettings("agent")}
                >
                  打开设置 · 助手
                </button>
              </div>
            </div>
          ) : (
            <div className="agent-thread" role="log" aria-label="与助手的对话">
              {state.messages.length === 0 ? (
                <div className="agent-empty">
                  <Icon name="agent" />
                  <p className="empty-title">有什么要安排的？</p>
                  <p className="empty-text">
                    我可以查看今天的安排、创建和整理任务、写笔记并建立关联。移入回收站或永久删除前，会先弹窗让你确认。
                  </p>
                  <div className="agent-suggestions">
                    {SUGGESTIONS.map((text) => (
                      <button
                        key={text}
                        type="button"
                        className="chip"
                        data-agent-suggestion
                        onClick={() => pickSuggestion(text)}
                      >
                        {text}
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                state.messages.map((message) => <MessageRow key={message.id} message={message} />)
              )}
              {busy && streamText !== "" ? (
                <div
                  className="agent-msg agent-msg--assistant"
                  data-role="assistant-stream"
                  aria-live="polite"
                >
                  <div className="agent-bubble">{streamText}</div>
                </div>
              ) : null}
              {busy ? (
                <div className="agent-thinking" role="status" aria-live="polite" data-agent-activity>
                  <span className="spinner" aria-hidden="true" />
                  <span>{activity ?? "正在思考…"}</span>
                </div>
              ) : null}
            </div>
          )}
        </div>
      </div>
      {configured ? (
        <div className="agent-composer">
          <textarea
            ref={inputRef}
            className="agent-input"
            data-agent-input
            rows={1}
            placeholder="交给助手一件事…（Enter 发送，Shift+Enter 换行）"
            aria-label="给助手的消息"
            value={draft}
            disabled={busy}
            onChange={(e) => {
              setDraft(e.target.value);
              autoGrow(e.currentTarget);
            }}
            onKeyDown={onComposerKey}
          />
          <button
            type="button"
            className="btn btn--primary agent-send"
            data-action="agent-send"
            disabled={busy || draft.trim() === ""}
            onClick={() => void send()}
          >
            <Icon name="send" />
            {busy ? "处理中" : "发送"}
          </button>
        </div>
      ) : null}
    </section>
  );
}
