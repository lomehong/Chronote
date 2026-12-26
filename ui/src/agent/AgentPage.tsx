// 助手页（Agent 扩展）：与内置模型对话、展示工具调用轨迹与错误。
// 所有网络与工具执行都在 Rust 后端完成；这里只负责呈现与键盘交互，不直接联网。
// 移入回收站 / 永久删除等高危工具会由后端发 `agent-confirmation` 事件，在主窗口弹出确认卡片。

import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import type { AgentDisplayMessage, AgentToolDetail, AgentUiState } from "../shared/contract.ts";
import { autoGrow, isImeComposing } from "../shared/dom.ts";
import { pickSavePath } from "../shared/fileDialogs.ts";
import { fmtStamp } from "../shared/format.ts";
import { Icon } from "../shared/icons.tsx";
import { MARKDOWN_FILTERS } from "../shared/markdownExport.ts";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import {
  isRetryActivity,
  reduceLive,
  toolCallName,
  type LiveEntry,
} from "./liveTranscript.ts";
import { MarkdownBubble } from "./MarkdownBubble.tsx";

const SUGGESTIONS = [
  "把明天的报告整理成任务",
  "今天还有哪些任务没完成？",
  "新建一篇笔记，并关联到明天的任务",
];

// 场景化入口（第四批 §27）：点一下填入预制提示词（可改再发送）；产出不自动落库。
const SCENARIOS: { id: string; label: string; prompt: string }[] = [
  {
    id: "briefing",
    label: "今日简报",
    prompt:
      "请给我今日简报：先用 workspace_overview 看今天整体情况，再按「今天要做什么 / 有什么拖期 / 最近动态」三段给我一份简短简报。",
  },
  {
    id: "weekly",
    label: "周回顾草稿",
    prompt:
      "请起草一份周回顾草稿：用 get_review 拿最近七天的数据，总结完成了什么、还有哪些待继续，并给下周提出建议。只起草，不要创建或修改任何任务与笔记。",
  },
];

const providerName = (provider: string): string => (provider === "anthropic" ? "Anthropic" : "OpenAI 兼容");

/** 历史工具行（第四批 §27）：有明细时可点击展开参数与结果。 */
function ToolMessageRow({ message }: { message: AgentDisplayMessage }) {
  const [open, setOpen] = useState(false);
  const detail = message.detail ?? null;
  const failed = message.text.startsWith("失败");
  return (
    <div className={`${failed ? "agent-tool is-failed" : "agent-tool"}${open ? " is-open" : ""}`} data-role="tool">
      <button
        type="button"
        className="agent-tool-main"
        data-action="agent-tool-toggle"
        disabled={detail === null}
        aria-expanded={open}
        onClick={() => setOpen((cur) => !cur)}
      >
        <span className="agent-tool-name">{message.tool_name ?? "工具"}</span>
        <span className="agent-tool-text">{message.text}</span>
        {detail ? <Icon name="chevron-down" small /> : null}
      </button>
      {open && detail ? <ToolDetailPanel detail={detail} /> : null}
      <CopyButton getText={() => (detail ? detail.result : message.text)} />
    </div>
  );
}

/** 悬停出现的复制按钮（第四批 §27）：气泡与工具行各一个；复制成功短暂变成对勾。 */
function CopyButton({ getText }: { getText: () => string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      className={`agent-copy${copied ? " is-done" : ""}`}
      data-action="agent-copy"
      aria-label="复制内容"
      title="复制"
      onClick={(e) => {
        e.stopPropagation();
        void navigator.clipboard
          .writeText(getText())
          .then(() => {
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1200);
          })
          .catch(() => {});
      }}
    >
      <Icon name={copied ? "check" : "copy"} small />
    </button>
  );
}

/** 工具行的参数 / 结果明细（第四批 §27）：点击行展开，等宽字体展示。 */
function ToolDetailPanel({ detail }: { detail: AgentToolDetail }) {
  const prettyArgs = (() => {
    try {
      return JSON.stringify(detail.args, null, 2);
    } catch {
      return String(detail.args);
    }
  })();
  return (
    <div className="agent-tool-detail" data-role="tool-detail">
      <div className="agent-tool-detail-label">参数</div>
      <pre>{prettyArgs}</pre>
      <div className="agent-tool-detail-label">{detail.ok ? "结果" : "错误"}</div>
      <pre>{detail.result}</pre>
    </div>
  );
}

/** 回合进行中的实时条目（见 liveTranscript.ts）：用户消息、分段流出的助手文字、工具调用行。 */
function LiveRow({ entry, detail }: { entry: LiveEntry; detail: AgentToolDetail | null }) {
  if (entry.role === "tool") {
    return (
      <div className="agent-tool" data-role="tool-live" data-tool-name={entry.name} data-tool-running={entry.running}>
        <span className="agent-tool-name">{entry.name}</span>
        <span className="agent-tool-text">{entry.running ? "执行中…" : "已返回结果"}</span>
        {detail ? <ToolDetailPanel detail={detail} /> : null}
      </div>
    );
  }
  return (
    <div
      className={`agent-msg agent-msg--${entry.role}`}
      data-role={entry.role === "assistant" ? "assistant-stream" : "user-live"}
    >
      {entry.role === "assistant" ? (
        <MarkdownBubble text={entry.text} />
      ) : (
        <div className="agent-bubble">{entry.text}</div>
      )}
    </div>
  );
}

function MessageRow({ message }: { message: AgentDisplayMessage }) {
  if (message.role === "tool") {
    return <ToolMessageRow message={message} />;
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
      {message.role === "assistant" ? (
        <MarkdownBubble text={message.text} />
      ) : (
        <div className="agent-bubble">{message.text}</div>
      )}
      <span className="agent-msg-time num">{fmtStamp(message.created_at)}</span>
      <CopyButton getText={() => message.text} />
    </div>
  );
}

export function AgentPage({ onOpenSettings }: { onOpenSettings: (view: string | null) => void }) {
  const [state, setState] = useState<AgentUiState | null>(null);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [activity, setActivity] = useState<string | null>(null);
  // 本回合已用时（秒）：busy 期间每秒走一格，结束归零（第四批 §27 耗时显示）。
  const [elapsed, setElapsed] = useState(0);
  // 回合进行中的实时对话：发送即显示用户消息，文字与工具调用按到达顺序入列；结束时换成后端的正式消息。
  const [live, setLive] = useState<LiveEntry[]>([]);
  // 本回合的工具执行明细（第四批 §27）：网关按顺序广播，实时工具行按下标配对。
  const [toolDetails, setToolDetails] = useState<AgentToolDetail[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const streamBufRef = useRef("");
  const streamRafRef = useRef<number | null>(null);
  const busyRef = useRef(false);
  busyRef.current = busy;

  /** 把缓冲里的文字增量并入实时对话的当前助手段，并取消还没执行的帧回调。 */
  const flushStream = useCallback((): void => {
    if (streamRafRef.current !== null) {
      cancelAnimationFrame(streamRafRef.current);
      streamRafRef.current = null;
    }
    const text = streamBufRef.current;
    streamBufRef.current = "";
    if (text !== "") setLive((cur) => reduceLive(cur, { type: "delta", text }));
  }, []);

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
          if (isRetryActivity(event.payload)) {
            // 模型刚才否认了联网能力，后端正在纠正重试：这一回合已流出的助手文字作废（工具行保留）。
            flushStream();
            setLive((cur) => reduceLive(cur, { type: "retry" }));
          } else {
            const tool = toolCallName(event.payload);
            if (tool !== null) {
              // 工具调用开始：先落下已到达的文字，再记一行工具（之前的文字留着，之后的文字另起一段）。
              flushStream();
              setLive((cur) => reduceLive(cur, { type: "tool", name: tool }));
            }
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
              flushStream();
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
      listen<AgentToolDetail>("agent-tool-detail", (event) => {
        const payload = event.payload;
        if (payload && typeof payload.name === "string" && typeof payload.result === "string") {
          setToolDetails((cur) => [...cur, payload]);
        }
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
  }, [refresh, flushStream]);

  const messageCount = state?.messages.length ?? 0;
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messageCount, busy, activity, live]);

  useEffect(() => {
    if (!busy) {
      setElapsed(0);
      return;
    }
    const start = Date.now();
    const timer = window.setInterval(
      () => setElapsed(Math.floor((Date.now() - start) / 1000)),
      1000,
    );
    return () => window.clearInterval(timer);
  }, [busy]);

  const send = async (): Promise<void> => {
    if (busy || !state?.configured) return;
    const text = draft.trim();
    if (!text) return;
    setBusy(true);
    setNotice(null);
    setActivity("正在思考…");
    setToolDetails([]);
    flushStream();
    // 发送即显示：用户消息先进实时对话，不等整轮结束（后端在回合结束时才把它写进会话）。
    setLive(reduceLive([], { type: "send", text }));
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
      flushStream();
      // 回合结束：实时条目整体换成后端的正式消息（失败时后端没有记下这条消息，草稿已放回输入框）。
      setLive([]);
      setBusy(false);
      setActivity(null);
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

  /** 把当前对话导出为 Markdown（第四批 §27）：先选保存位置，取消对话框不做任何事。 */
  const exportConversation = async (): Promise<void> => {
    if (busy || messageCount === 0) return;
    const now = new Date();
    const pad = (n: number): string => String(n).padStart(2, "0");
    const path = await pickSavePath({
      title: "导出对话",
      defaultPath: `助手对话_${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}.md`,
      filters: MARKDOWN_FILTERS,
    });
    if (path === null) return;
    try {
      const written = await ipc.agentExportConversation(path);
      setNotice({ kind: "info", title: "已导出对话", body: written });
    } catch (e) {
      setNotice({ kind: "error", title: "导出对话失败", body: toIpcError(e).message });
    }
  };

  // ---------- 会话管理（第四批 §27 多会话） ----------
  const newSession = async (): Promise<void> => {
    if (busy) return;
    setNotice(null);
    try {
      const next = await ipc.agentSessionNew();
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "新建会话失败", body: toIpcError(e).message });
    }
  };

  const switchSession = async (sessionId: string): Promise<void> => {
    if (busy || sessionId === state?.active_session) return;
    setNotice(null);
    try {
      const next = await ipc.agentSessionSwitch(sessionId);
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "切换会话失败", body: toIpcError(e).message });
      await refresh();
    }
  };

  const deleteSession = async (): Promise<void> => {
    const active = state?.active_session;
    if (busy || !active) return;
    setNotice(null);
    try {
      const next = await ipc.agentSessionDelete(active);
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "删除会话失败", body: toIpcError(e).message });
      await refresh();
    }
  };

  /** 停止当前回合：后端把已生成的部分照常落会话；失败忽略（进程多半已经不在）。 */
  const stop = (): void => {
    ipc.agentStop().catch(() => {});
  };

  /** 重新生成本回合：后端删掉最后一轮再原样重跑；失败时后端会把删掉的回合放回来，刷新即可。 */
  const regenerate = async (): Promise<void> => {
    if (busy) return;
    const lastUser = [...(state?.messages ?? [])].reverse().find((m) => m.role === "user");
    if (!lastUser) return;
    setNotice(null);
    setBusy(true);
    setActivity("正在思考…");
    setToolDetails([]);
    flushStream();
    setLive(reduceLive([], { type: "send", text: lastUser.text }));
    try {
      const next = await ipc.agentRegenerate();
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "重新生成失败", body: toIpcError(e).message });
      await refresh();
    } finally {
      flushStream();
      setLive([]);
      setBusy(false);
      setActivity(null);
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
  // 单条消息接近上限时显示计数（第四批 §27）；后端在 > 8000 时拒绝。
  const draftCount = [...draft].length;

  return (
    <section className="page agent-page" aria-labelledby="h-agent">
      <div className="toolbar" data-tauri-drag-region>
        <h1 className="page-title" id="h-agent">
          助手
        </h1>
        <span className="page-sub">
          {configured && state ? `${providerName(state.provider)} · ${state.model}` : "未配置模型"}
        </span>
        {configured && state ? (
          <div className="agent-sessions">
            <select
              className="field agent-session-select"
              data-agent-session-select
              aria-label="助手会话"
              value={state.active_session}
              disabled={busy}
              onChange={(e) => void switchSession(e.target.value)}
            >
              {state.sessions.map((session) => (
                <option key={session.id} value={session.id}>
                  {session.title}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="btn btn--sm"
              data-action="agent-session-new"
              disabled={busy}
              onClick={() => void newSession()}
            >
              新对话
            </button>
            <button
              type="button"
              className="btn btn--sm"
              data-action="agent-session-delete"
              disabled={busy || state.sessions.length === 0}
              onClick={() => void deleteSession()}
            >
              删除
            </button>
          </div>
        ) : null}
        <span className="spacer" />
        <div className="agent-toolbar-actions">
          <button
            type="button"
            className="btn btn--sm"
            data-action="agent-regenerate"
            disabled={busy || !state?.messages.some((m) => m.role === "user")}
            onClick={() => void regenerate()}
          >
            重新生成
          </button>
          <button
            type="button"
            className="btn btn--sm"
            data-action="agent-export"
            disabled={busy || messageCount === 0}
            onClick={() => void exportConversation()}
          >
            导出对话…
          </button>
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
              {state.display_truncated ? (
                <p className="agent-truncated" data-field="display-truncated">
                  较早的消息已不再显示
                </p>
              ) : null}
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
                    {SCENARIOS.map((scenario) => (
                      <button
                        key={scenario.id}
                        type="button"
                        className="chip"
                        data-agent-scenario={scenario.id}
                        onClick={() => pickSuggestion(scenario.prompt)}
                      >
                        {scenario.label}
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                state.messages.map((message) => <MessageRow key={message.id} message={message} />)
              )}
              {(() => {
                // 实时工具行与本回合明细按下标配对（网关广播顺序 = 执行顺序）。
                let toolIndex = 0;
                return live.map((entry) => {
                  const detail =
                    entry.role === "tool" ? (toolDetails[toolIndex++] ?? null) : null;
                  return <LiveRow key={entry.key} entry={entry} detail={detail} />;
                });
              })()}
              {busy ? (
                <div className="agent-thinking" role="status" aria-live="polite" data-agent-activity>
                  <span className="spinner" aria-hidden="true" />
                  <span data-agent-activity-text>
                    {activity ?? "正在思考…"}
                    {elapsed > 0 ? `（${elapsed}s）` : ""}
                  </span>
                </div>
              ) : null}
            </div>
          )}
        </div>
      </div>
      {configured ? (
        <div className="agent-composer">
          <div className="agent-scenarios">
            {SCENARIOS.map((scenario) => (
              <button
                key={scenario.id}
                type="button"
                className="btn btn--plain btn--sm"
                data-action={`agent-scenario-${scenario.id}`}
                disabled={busy}
                onClick={() => pickSuggestion(scenario.prompt)}
              >
                {scenario.label}
              </button>
            ))}
          </div>
          {draftCount > 7000 ? (
            <span
              className={`agent-draft-count num${draftCount > 8000 ? " is-over" : ""}`}
              data-field="draft-count"
            >
              {draftCount}/8000
            </span>
          ) : null}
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
          {busy ? (
            <button
              type="button"
              className="btn agent-send"
              data-action="agent-stop"
              onClick={stop}
            >
              <Icon name="stop" />
              停止
            </button>
          ) : (
            <button
              type="button"
              className="btn btn--primary agent-send"
              data-action="agent-send"
              disabled={draft.trim() === ""}
              onClick={() => void send()}
            >
              <Icon name="send" />
              发送
            </button>
          )}
        </div>
      ) : null}
    </section>
  );
}
