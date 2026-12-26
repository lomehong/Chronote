// 助手气泡的受限 Markdown 渲染（第四批 §27）。
// 与笔记预览走同一份 chronote-markdown 白名单（ipc.notePreview），界面零网络不变。
// 流式期间文本连续变化：每次变化安排一次渲染（100ms 后、在途则跳过），最多 ~10 次/秒，
// 流停止后约 100ms 收敛到最终排版；等待期间按纯文本显示，避免空白闪烁。

import { useEffect, useRef, useState } from "react";
import * as ipc from "../shared/ipc.ts";

export function MarkdownBubble({ text }: { text: string }) {
  const [html, setHtml] = useState("");
  const inFlightRef = useRef(false);

  useEffect(() => {
    let alive = true;
    const timer = window.setTimeout(() => {
      if (inFlightRef.current) return;
      inFlightRef.current = true;
      void ipc
        .notePreview(text)
        .then((rendered) => {
          inFlightRef.current = false;
          if (alive) setHtml(rendered.html);
        })
        .catch(() => {
          inFlightRef.current = false;
        });
    }, 100);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [text]);

  if (html === "") return <div className="agent-bubble">{text}</div>;
  return <div className="agent-bubble md agent-md" dangerouslySetInnerHTML={{ __html: html }} />;
}
