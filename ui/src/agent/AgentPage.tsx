// 助手页（Agent 扩展）：与内置模型对话、展示工具调用轨迹与错误。
// 所有网络与工具执行都在 Rust 后端完成；这里只负责呈现与键盘交互，不直接联网。
// 移入回收站 / 永久删除等高危工具会由后端发 `agent-confirmation` 事件，在主窗口弹出确认卡片。
// 版式见 ui-design S23：对话是居中一列的「文档」；工具栏只有对话切换与「更多」两个入口。

import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import type { AgentToolDetail, AgentUiState } from "../shared/contract.ts";
import { autoGrow, isImeComposing } from "../shared/dom.ts";
import { pickSavePath } from "../shared/fileDialogs.ts";
import type { MenuItem } from "../shared/FloatLayer.tsx";
import type { NoteLinkRef } from "../shared/noteLinks.ts";
import type { NoteTitleCandidate } from "./noteRefLinks.ts";
import { fmtStamp } from "../shared/format.ts";
import { Glyph, Icon } from "../shared/icons.tsx";
import { MARKDOWN_FILTERS } from "../shared/markdownExport.ts";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { AgentThread } from "./AgentThread.tsx";
import { isRetryActivity, livePhase, reduceLive, toolCallName, type LiveEntry } from "./liveTranscript.ts";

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

export interface AgentPageProps {
  onOpenSettings: (view: string | null) => void;
  /** 应用壳的弹出菜单（从触发点展开、Esc 收、方向键移动）：对话切换与「更多」都用它。 */
  openMenu: (
    anchor: HTMLElement,
    items: MenuItem[],
    onSelect: (action: string) => void,
    label: string,
  ) => void;
  /** 笔记链接（技术方案 §32）：点击回答里的 chronote-note:// 链接，跳到对应笔记（含章节 / 文字定位）。
   * 返回失败文案（引用不存在 / 在回收站）——由助手页自己的通知条显示（App 的通知条不在本页）。 */
  onOpenNoteLink: (ref: NoteLinkRef) => string | null;
  /** 标题兜底用的活笔记清单（快照里未在回收站的 id + 标题） */
  noteTitles: readonly NoteTitleCandidate[];
}

export function AgentPage({ onOpenSettings, openMenu, onOpenNoteLink, noteTitles }: AgentPageProps) {
  /** 失效引用的失败文案显示在本页通知条上（App 的通知条不在助手页）。 */
  const openNoteLink = (ref: NoteLinkRef): void => {
    const failure = onOpenNoteLink(ref);
    if (failure) setNotice({ kind: "error", title: failure });
  };
  const [state, setState] = useState<AgentUiState | null>(null);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  // 本回合已用时（秒）：busy 期间每秒走一格，结束归零（第四批 §27 耗时显示）。
  const [elapsed, setElapsed] = useState(0);
  // 回合进行中的实时对话：发送即显示用户消息，文字与工具调用按到达顺序入列；结束时换成后端的正式消息。
  const [live, setLive] = useState<LiveEntry[]>([]);
  // 本回合的工具执行明细（第四批 §27）：网关按顺序广播，实时工具行按顺序配对。
  const [toolDetails, setToolDetails] = useState<AgentToolDetail[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const streamBufRef = useRef("");
  const streamRafRef = useRef<number | null>(null);
  const busyRef = useRef(false);
  // 回合是否「开着门」收实时事件。回合结束时事件通道里可能还有最后一个文字增量没到，
  // 不设防它会在结束后被画成一条只有一个字的幽灵回答——所以关闸要同步做，不能等下一次渲染。
  const turnOpenRef = useRef(false);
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
        if (!turnOpenRef.current) return;
        if (typeof event.payload !== "string" || event.payload.trim() === "") return;
        if (isRetryActivity(event.payload)) {
          // 模型刚才否认了联网能力，后端正在纠正重试：这一回合已流出的助手文字作废（工具行保留）。
          flushStream();
          setLive((cur) => reduceLive(cur, { type: "retry" }));
          return;
        }
        const tool = toolCallName(event.payload);
        if (tool !== null) {
          // 工具调用开始：先落下已到达的文字，再记一行工具（之前的文字留着，之后的文字另起一段）。
          flushStream();
          setLive((cur) => reduceLive(cur, { type: "tool", name: tool }));
        }
      }),
    );
    track(
      listen<{ kind?: unknown; text?: unknown }>("agent-stream", (event) => {
        if (!turnOpenRef.current) return;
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
      listen<AgentToolDetail>("agent-tool-detail", (event) => {
        if (!turnOpenRef.current) return;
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
  }, [messageCount, busy, live, toolDetails]);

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

  /** 回合开始时的共同准备：清空实时条目与明细，立刻显示用户消息，开始接收实时事件。 */
  const beginTurn = useCallback(
    (userText: string): void => {
      turnOpenRef.current = true;
      setNotice(null);
      setBusy(true);
      setToolDetails([]);
      flushStream();
      setLive(reduceLive([], { type: "send", text: userText }));
    },
    [flushStream],
  );

  /** 回合结束：实时条目整体换成后端的正式消息；同步关闸，迟到的流事件不再入列。 */
  const endTurn = useCallback(
    (): void => {
      turnOpenRef.current = false;
      flushStream();
      streamBufRef.current = "";
      setLive([]);
      setBusy(false);
    },
    [flushStream],
  );

  const send = async (): Promise<void> => {
    if (busy || !state?.configured) return;
    const text = draft.trim();
    if (!text) return;
    beginTurn(text);
    setDraft("");
    if (inputRef.current) inputRef.current.style.height = "auto";
    try {
      const next = await ipc.agentSendMessage(text);
      setState(next);
    } catch (e) {
      const err = toIpcError(e);
      setNotice({ kind: "error", title: "发送失败", body: err.message });
      // 后端没有记下这条消息：草稿放回输入框。
      setDraft((cur) => (cur === "" ? text : cur));
      if (err.code === "agent_not_configured") void refresh();
    } finally {
      endTurn();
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
      setNotice({ kind: "error", title: "新建对话失败", body: toIpcError(e).message });
    }
  };

  const switchSession = async (sessionId: string): Promise<void> => {
    if (busy || sessionId === state?.active_session) return;
    setNotice(null);
    try {
      const next = await ipc.agentSessionSwitch(sessionId);
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "切换对话失败", body: toIpcError(e).message });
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
      setNotice({ kind: "error", title: "删除对话失败", body: toIpcError(e).message });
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
    beginTurn(lastUser.text);
    try {
      const next = await ipc.agentRegenerate();
      setState(next);
    } catch (e) {
      setNotice({ kind: "error", title: "重新生成失败", body: toIpcError(e).message });
      await refresh();
    } finally {
      endTurn();
    }
  };

  const activeSession =
    state?.sessions.find((session) => session.id === state.active_session) ?? null;
  const openSessionMenu = (anchor: HTMLElement): void => {
    if (!state) return;
    // 当前对话还是空的：没有可新建的东西（否则空对话会攒一串，标题还和这项同名）。
    const activeIsEmpty = (activeSession?.message_count ?? 0) === 0;
    const items: MenuItem[] = [
      ...state.sessions.map((session) => ({
        label: session.title,
        action: session.id,
        icon: session.id === state.active_session ? "check" : undefined,
        meta: fmtStamp(session.updated_at),
      })),
      {
        label: "新对话",
        action: "new",
        icon: "plus",
        disabled: activeIsEmpty,
        separatorBefore: state.sessions.length > 0,
      },
    ];
    openMenu(
      anchor,
      items,
      (action) => {
        if (action === "new") void newSession();
        else void switchSession(action);
      },
      "对话",
    );
  };

  const openMoreMenu = (anchor: HTMLElement): void => {
    const items: MenuItem[] = [
      { label: "导出对话…", action: "export", disabled: messageCount === 0 },
      { label: "模型设置…", action: "settings" },
      { label: "清空对话", action: "clear", disabled: messageCount === 0, danger: true, separatorBefore: true },
      { label: "删除这个对话", action: "delete", disabled: !state || state.sessions.length === 0, danger: true },
    ];
    openMenu(
      anchor,
      items,
      (action) => {
        if (action === "export") void exportConversation();
        else if (action === "settings") onOpenSettings("agent");
        else if (action === "clear") void clear();
        else if (action === "delete") void deleteSession();
      },
      "助手操作",
    );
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

  /** 回答与工具结果里的链接交给系统浏览器（ui/src 零网络；命令侧只放行网页协议）。 */
  const openLink = (href: string): void => {
    ipc.openExternalLink(href).catch((e: unknown) => {
      setNotice({ kind: "error", title: "无法打开链接", body: toIpcError(e).message });
    });
  };

  const configured = !!state?.configured;
  // 单条消息接近上限时显示计数（第四批 §27）；后端在 > 8000 时拒绝。
  const draftCount = [...draft].length;
  const phase = busy ? livePhase(live) : null;
  const lastLive = live[live.length - 1];
  // 过程线是最后一块时，进度（执行中 / 其后的思考）显示在过程线上，输入栏不重复。
  const statusInTrail = busy && lastLive?.role === "tool";
  const statusText =
    phase !== null && !statusInTrail ? (phase === "thinking" ? "正在思考" : "正在回复") : null;
  const sessionTitle = activeSession?.title ?? "新对话";

  return (
    <section className="page agent-page" aria-labelledby="h-agent">
      <div className="toolbar" data-tauri-drag-region>
        <h1 className="page-title" id="h-agent">
          助手
        </h1>
        <span className="page-sub" title={configured && state ? state.model : undefined}>
          {configured && state ? state.model : "未配置模型"}
        </span>
        <span className="spacer" />
        {configured && state ? (
          <div className="agent-toolbar-actions">
            <button
              type="button"
              className="btn btn--sm agent-session"
              data-action="agent-session-menu"
              data-agent-session-select
              data-session-id={state.active_session}
              aria-haspopup="menu"
              aria-label={`对话：${sessionTitle}。切换或新建对话`}
              disabled={busy}
              onClick={(e) => openSessionMenu(e.currentTarget)}
            >
              <span className="agent-session-title">{sessionTitle}</span>
              <Icon name="chevron-down" small />
            </button>
            <button
              type="button"
              className="ibtn"
              data-action="agent-more"
              data-tip="更多操作"
              aria-label="更多操作"
              aria-haspopup="menu"
              disabled={busy}
              onClick={(e) => openMoreMenu(e.currentTarget)}
            >
              <Icon name="more" />
            </button>
          </div>
        ) : null}
      </div>
      <div className="page-scroll" ref={scrollRef}>
        <div className="agent-content">
          <div className="agent-column">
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
              <AgentThread
                messages={state.messages}
                live={live}
                toolDetails={toolDetails}
                truncated={state.display_truncated}
                busy={busy}
                elapsed={elapsed}
                empty={
                  <div className="agent-empty">
                    <span className="agent-hero" aria-hidden="true">
                      <Glyph name="agent" />
                    </span>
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
                }
                onRegenerate={() => void regenerate()}
                onOpenLink={openLink}
                onOpenNoteLink={openNoteLink}
                noteTitles={noteTitles}
              />
            )}
          </div>
        </div>
      </div>
      {configured ? (
        <div className="agent-composer">
          <div className="agent-column">
            <div className="agent-input-box">
              {/* 回合进行中也能先起草下一条（send 有 busy 守卫，不会误发）；占位提示换成进行中的说法。 */}
              <textarea
                ref={inputRef}
                className="agent-input"
                data-agent-input
                rows={1}
                placeholder={busy ? "可以先写下一条，等这回合结束再发…" : "交给助手一件事…"}
                title="Enter 发送，Shift+Enter 换行"
                aria-label="给助手的消息"
                value={draft}
                onChange={(e) => {
                  setDraft(e.target.value);
                  autoGrow(e.currentTarget);
                }}
                onKeyDown={onComposerKey}
              />
              <div className="agent-input-foot">
                <div className="agent-scenarios">
                  {SCENARIOS.map((scenario) => (
                    <button
                      key={scenario.id}
                      type="button"
                      className="chip"
                      data-action={`agent-scenario-${scenario.id}`}
                      disabled={busy}
                      onClick={() => pickSuggestion(scenario.prompt)}
                    >
                      {scenario.label}
                    </button>
                  ))}
                </div>
                <span className="spacer" />
                {statusText !== null ? (
                  <span className="agent-status" role="status" aria-live="polite" data-agent-activity>
                    <span className="spinner" aria-hidden="true" />
                    <span data-agent-activity-text>
                      {statusText}
                      {elapsed > 0 ? `（${elapsed}s）` : ""}
                    </span>
                  </span>
                ) : null}
                {draftCount > 7000 ? (
                  <span
                    className={`agent-draft-count num${draftCount > 8000 ? " is-over" : ""}`}
                    data-field="draft-count"
                  >
                    {draftCount}/8000
                  </span>
                ) : null}
                {busy ? (
                  <button
                    type="button"
                    className="agent-send is-stop"
                    data-action="agent-stop"
                    aria-label="停止"
                    data-tip="停止"
                    onClick={stop}
                  >
                    <Icon name="stop" />
                  </button>
                ) : (
                  <button
                    type="button"
                    className="agent-send"
                    data-action="agent-send"
                    aria-label="发送"
                    data-tip="发送"
                    disabled={draft.trim() === ""}
                    onClick={() => void send()}
                  >
                    <Icon name="send" />
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      ) : null}
    </section>
  );
}
