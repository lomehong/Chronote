// 从印象笔记账号导入的进行中面板内容（技术方案 §30，界面 S25）：监听进度事件，更新一行字。
// 自包含：面板换进来就开始监听，换出去就停；没收到事件之前显示「正在读取…」。

import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { EvernoteImportProgress } from "../shared/contract.ts";
import { progressText } from "./evernoteImport.ts";

const READING: EvernoteImportProgress = { phase: "reading", done: 0, total: 0, wait_secs: 0 };

export function EvernoteImportProgress() {
  const [state, setState] = useState<{
    progress: EvernoteImportProgress;
    startedAtMs: number | null;
    nowMs: number;
  }>({ progress: READING, startedAtMs: null, nowMs: 0 });

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    listen<EvernoteImportProgress>("evernote-import-progress", (event) => {
      // 下载开始（第一次拿到下载进度）的时刻记下来，估剩余时间用
      setState((prev) => ({
        progress: event.payload,
        startedAtMs: prev.startedAtMs ?? (event.payload.phase === "downloading" ? Date.now() : null),
        nowMs: Date.now(),
      }));
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // 监听注册失败只是少了进度文字，导入本身照常进行
      });
    // 事件之间每秒走一次，剩余时间的估算才会跟着变
    const timer = window.setInterval(() => {
      setState((prev) => (prev.startedAtMs === null ? prev : { ...prev, nowMs: Date.now() }));
    }, 1_000);
    return () => {
      disposed = true;
      unlisten?.();
      window.clearInterval(timer);
    };
  }, []);

  return (
    <div className="sheet-progress" role="status" aria-live="polite">
      <span className="spinner" aria-hidden="true" />
      <span>{progressText(state.progress, state.startedAtMs, state.nowMs || Date.now())}</span>
    </div>
  );
}
