// 快速捕获窗口（技术方案 §26.2）：独立的小窗口，一行输入框，回车把内容记成今天的任务。
//
// - 打开：应用壳发 `capture-open`（热键、命令面板、设置里的「试一下」都会发）：提示复位、重新取今天、
//   焦点回到输入框（已有的草稿全选，直接输入即替换）。
// - 提交：与主窗口任务页的快速录入同一套日期解析（`quickDate.ts`：「周五 交报告」自动安排到那天），
//   没写日期就记到今天。成功后显示「已添加到…」，约一秒后收起；校验失败红字提示，窗口留着。
// - 收起：Esc、右上角按钮；失焦时输入框为空才收起（有草稿不丢——再按热键会把它叫回来）。
// - 任务经与主窗口相同的 task_create 提交；应用壳发现不是主窗口调用时会广播 workspace-changed，
//   主窗口据此刷新列表。

import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import type { TodayView } from "../shared/contract.ts";
import { fmtMDW, relDay } from "../shared/format.ts";
import { Icon, Sprite } from "../shared/icons.tsx";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { parseQuickDate } from "../tasks/quickDate.ts";

/** 提交成功后「已添加」停留多久再收起。 */
const SAVED_HOLD_MS = 1100;

type Status =
  | { kind: "idle" }
  | { kind: "saved"; text: string }
  | { kind: "error"; message: string };

export function CaptureApp() {
  const [text, setText] = useState("");
  const [status, setStatus] = useState<Status>({ kind: "idle" });
  const [today, setToday] = useState<TodayView | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const textRef = useRef("");
  const todayRef = useRef<TodayView | null>(null);
  const busyRef = useRef(false);
  const hideTimer = useRef<number | null>(null);

  useEffect(() => {
    todayRef.current = today;
  }, [today]);

  const cancelAutoHide = (): void => {
    if (hideTimer.current !== null) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
  };

  const hide = useCallback((): void => {
    cancelAutoHide();
    void ipc.captureHide().catch(() => {});
  }, []);

  const loadToday = useCallback((): void => {
    // 取不到（极少见）时提交的任务不带日期：宁可少一个计划日期，也不拦着记事。
    void ipc
      .viewToday()
      .then(setToday)
      .catch(() => {});
  }, []);

  /** 每次打开：取消还没执行的那次「添加后自动收起」，提示复位，重新取今天（可能跨了午夜）。 */
  const onOpen = useCallback((): void => {
    cancelAutoHide();
    setStatus({ kind: "idle" });
    loadToday();
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [loadToday]);

  // 只在挂载时注册一次；之后用到的处理函数都经 ref 读最新状态。
  useEffect(() => {
    let disposed = false;
    const unsubs: Array<() => void> = [];
    const track = (p: Promise<() => void>): void => {
      // 组件已经卸载才拿到取消函数：立刻取消，不留监听。
      void p
        .then((fn) => {
          if (disposed) fn();
          else unsubs.push(fn);
        })
        .catch(() => {});
    };
    // 等界面用的两个字体加载完再报告就绪。网页字体在加载期间不显示文字（font-display: block），
    // 首次创建窗口时如果立刻显示，会先露出一个没有文字的空壳——而这个窗口只在第一次用时需要等。
    void Promise.all([
      document.fonts.load('16px "Inter Variable"', "Enter"),
      document.fonts.load('16px "Noto Sans SC Variable"', "记下一件事今天"),
    ])
      .then(() => ipc.captureReady())
      .catch(() => ipc.captureReady())
      .catch(() => {});
    loadToday();
    inputRef.current?.focus();
    // 失焦时输入框为空才收起：有草稿就留着（置顶到按 Esc / 回车，或再按热键把它叫回来）。
    const onBlur = (): void => {
      if (!busyRef.current && textRef.current === "") hide();
    };
    window.addEventListener("blur", onBlur);
    track(listen("capture-open", () => onOpen()));
    return () => {
      disposed = true;
      window.removeEventListener("blur", onBlur);
      cancelAutoHide();
      for (const fn of unsubs) fn();
    };
  }, []);

  const submit = async (): Promise<void> => {
    if (busyRef.current) return;
    const raw = textRef.current;
    const todayIso = todayRef.current?.date ?? "";
    const parsed = todayIso ? parseQuickDate(raw, todayIso) : null;
    busyRef.current = true;
    try {
      const task = await ipc.taskCreate({
        title: parsed ? parsed.title : raw,
        description: "",
        planned_date: parsed?.date ?? (todayIso || null),
      });
      textRef.current = "";
      setText("");
      const where = task.planned_date && todayIso ? relDay(task.planned_date, todayIso) : "";
      setStatus({ kind: "saved", text: `已添加到${where}：${task.title}` });
      hideTimer.current = window.setTimeout(() => {
        hideTimer.current = null;
        hide();
      }, SAVED_HOLD_MS);
    } catch (e) {
      // 校验失败（如只写了日期没有标题）或写入失败：留着窗口与输入，红字说明原因。
      setStatus({ kind: "error", message: toIpcError(e).message });
      inputRef.current?.focus();
      inputRef.current?.select();
    } finally {
      busyRef.current = false;
    }
  };

  const onKeyDown = (e: ReactKeyboardEvent<HTMLInputElement>): void => {
    // 输入法组字中的回车是「上屏」，不是提交；组字中的 Esc 是「取消组字」，不收起窗口。
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter") {
      e.preventDefault();
      void submit();
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      hide();
      return;
    }
    // 窗口里只有这一个输入位置：Tab 不把焦点移走。
    if (e.key === "Tab") e.preventDefault();
  };

  const statusText =
    status.kind === "saved"
      ? status.text
      : status.kind === "error"
        ? status.message
        : today
          ? `今天 ${fmtMDW(today.date)} · 「周五 交报告」自动安排`
          : "「周五 交报告」这样的日期词会自动安排";

  return (
    <div className="capture">
      <Sprite />
      <div className="capture-row">
        <Icon name="plus" className="capture-glyph" />
        <input
          id="capture-input"
          className="capture-input"
          ref={inputRef}
          value={text}
          placeholder="记下一件事…"
          aria-label="快速捕获"
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => {
            textRef.current = e.target.value;
            setText(e.target.value);
            // 添加成功后的那一秒里又开始输入：是在记下一件，取消自动收起。
            if (status.kind !== "idle") {
              cancelAutoHide();
              setStatus({ kind: "idle" });
            }
          }}
          onKeyDown={onKeyDown}
        />
        <button
          type="button"
          className="capture-close"
          data-action="capture-close"
          aria-label="收起（Esc）"
          tabIndex={-1}
          // 不让点击抢走输入框的焦点。
          onMouseDown={(e) => e.preventDefault()}
          onClick={hide}
        >
          <Icon name="close" small />
        </button>
      </div>
      <div className="capture-foot">
        <p
          id="capture-status"
          className={`capture-status${status.kind === "saved" ? " is-saved" : status.kind === "error" ? " is-error" : ""}`}
          role="status"
          aria-live="polite"
        >
          {statusText}
        </p>
        <span className="capture-keys" aria-hidden="true">
          <span className="kbd">Enter</span> 添加
          <span className="capture-keys-sep">·</span>
          <span className="kbd">Esc</span> 收起
        </span>
      </div>
    </div>
  );
}
