// 笔记历史版本面板内容（在 App 的 Sheet 中渲染）：
// 左侧为版本列表（按时间倒序，选中最新一条），右侧为选中版本的安全渲染预览。
// 恢复动作由 App 的 Sheet onAction 执行（恢复前会先保存当前未保存草稿；恢复动作本身可撤销）。

import { useEffect, useState } from "react";
import type { NoteRevision, NoteRevisionSummary } from "../shared/contract.ts";
import { fmtStamp, fmtStampFull } from "../shared/format.ts";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { displayTitle } from "./autosave.ts";

/** App 与面板共享的当前选中项（恢复动作读取它）。 */
export interface NoteHistorySelection {
  noteId: string;
  selected: NoteRevisionSummary | null;
}

export function NoteHistoryBody({
  noteId,
  items,
  selectionRef,
}: {
  noteId: string;
  items: NoteRevisionSummary[];
  selectionRef: { current: NoteHistorySelection | null };
}) {
  const [selectedId, setSelectedId] = useState<string | null>(items[0]?.id ?? null);
  const [revision, setRevision] = useState<NoteRevision | null>(null);
  const [previewHtml, setPreviewHtml] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    selectionRef.current = { noteId, selected: items.find((item) => item.id === selectedId) ?? null };
  }, [noteId, items, selectedId, selectionRef]);

  useEffect(() => {
    if (!selectedId) {
      setRevision(null);
      setPreviewHtml("");
      setError("");
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError("");
    setPreviewHtml("");
    void (async () => {
      try {
        const rev = await ipc.noteRevisionGet(noteId, selectedId);
        if (cancelled) return;
        setRevision(rev);
        const rendered = await ipc.notePreview(rev.body);
        if (cancelled) return;
        setPreviewHtml(rendered.html);
      } catch (e) {
        if (!cancelled) setError(toIpcError(e).message);
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [noteId, selectedId]);

  if (items.length === 0) {
    return (
      <p className="note-history-empty" data-role="note-history-empty">
        还没有历史版本。修改并保存笔记后，保存前的内容会自动出现在这里；每篇笔记最多保留最近 50 个版本。
      </p>
    );
  }

  return (
    <div className="note-history" data-role="note-history">
      <div className="note-history-list" role="listbox" aria-label="历史版本列表">
        {items.map((item) => {
          const selected = item.id === selectedId;
          return (
            <button
              key={item.id}
              type="button"
              role="option"
              aria-selected={selected}
              className={selected ? "note-history-item is-selected" : "note-history-item"}
              data-revision-id={item.id}
              onClick={() => setSelectedId(item.id)}
            >
              <span className="note-history-item-title">{displayTitle(item.title)}</span>
              <span className="note-history-item-meta num">
                {`${fmtStamp(item.created_at)} · ${item.chars} 字`}
              </span>
              <span className="note-history-item-excerpt">{item.excerpt || "（空正文）"}</span>
            </button>
          );
        })}
      </div>
      <div className="note-history-preview">
        {error ? (
          <p className="note-preview-err" role="alert">{`读取版本失败：${error}`}</p>
        ) : loading ? (
          <p className="note-history-loading">正在读取…</p>
        ) : revision ? (
          <>
            <div className="note-history-preview-head">
              <strong>{displayTitle(revision.title)}</strong>
              <span className="num">{fmtStampFull(revision.created_at)}</span>
            </div>
            <div
              className="note-history-markdown md"
              data-role="note-history-preview"
              dangerouslySetInnerHTML={{ __html: previewHtml }}
            />
          </>
        ) : null}
      </div>
    </div>
  );
}
