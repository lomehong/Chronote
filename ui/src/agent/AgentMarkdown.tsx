// 助手回答的受限 Markdown 渲染（ui-design S23）。与笔记预览走同一份 chronote-markdown 白名单
// （ipc.notePreview），界面零网络不变。
//
// 流式期间文字连续变化：最多每 RENDER_INTERVAL_MS 渲染一次（连续输出时也能看到排好版的内容，
// 而不是一堆 Markdown 符号）；渲染在途时等它回来再补渲染最新的一段（保证流结束时落在最终排版）。
// 首次渲染之前按纯文本显示，不留空白。

import { useCallback, useEffect, useRef, useState } from "react";
import * as ipc from "../shared/ipc.ts";

const RENDER_INTERVAL_MS = 240;

export function AgentMarkdown({ text }: { text: string }) {
  const [html, setHtml] = useState("");
  // 已渲染成 HTML 的那段文字；与它相同就不必再渲染。
  const renderedRef = useRef<string | null>(null);
  const renderedAtRef = useRef(0);
  const latestRef = useRef(text);
  const inFlightRef = useRef(false);
  const mountedRef = useRef(true);
  latestRef.current = text;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const pump = useCallback(async (): Promise<void> => {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    try {
      while (mountedRef.current) {
        const target = latestRef.current;
        if (renderedRef.current === target) break;
        const rendered = await ipc.notePreview(target);
        if (!mountedRef.current) break;
        renderedRef.current = target;
        renderedAtRef.current = Date.now();
        setHtml(rendered.html);
      }
    } catch {
      // 渲染失败就继续按纯文本显示，文字下次变化再试。
    } finally {
      inFlightRef.current = false;
    }
  }, []);

  useEffect(() => {
    const wait = Math.max(0, RENDER_INTERVAL_MS - (Date.now() - renderedAtRef.current));
    const timer = window.setTimeout(() => void pump(), wait);
    return () => window.clearTimeout(timer);
  }, [text, pump]);

  // 渲染后不能带 pre-wrap：渲染出的 HTML 元素之间的换行符会被画成空行
  // （列表项之间空一大行就是这么来的）；只有纯文本那一帧需要保留换行。
  if (html === "") return <div className="agent-md is-plain">{text}</div>;
  return <div className="agent-md md" dangerouslySetInnerHTML={{ __html: html }} />;
}
