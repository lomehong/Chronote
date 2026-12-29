// 标签管理面板内容（在 App 的 Sheet 中渲染，§31）：
// 全部标签（按名字排序）+ 活笔记计数；每行可重命名（就地输入）与删除。
// 写操作经回调走 App（ipc + 刷新快照），这里只排状态与输入；错误就地显示，不弹窗。
// 新建标签不在面板里：给笔记加标签时就地创建（笔记面板的「标签」选择器）。

import { useRef, useState, type KeyboardEvent } from "react";
import type { TagSummary } from "../shared/contract.ts";

export interface TagManagerProps {
  /** 实时读快照里的标签（动作成功后本地重渲染就会跟上） */
  getTags: () => TagSummary[];
  /** 返回错误文案（null = 成功）；成功后 App 会刷新快照 */
  onRename: (id: string, name: string) => Promise<string | null>;
  onDelete: (id: string) => Promise<string | null>;
}

export function TagManagerBody({ getTags, onRename, onDelete }: TagManagerProps) {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [tick, setTick] = useState(0);
  const editRef = useRef<HTMLInputElement>(null);
  const tags = getTags();
  void tick;

  const commitRename = async (): Promise<void> => {
    if (!editingId) return;
    const message = await onRename(editingId, draft);
    if (message) {
      setError(message);
      editRef.current?.focus();
      return;
    }
    setError("");
    setEditingId(null);
    setDraft("");
    setTick((t) => t + 1);
  };

  const onEditKeyDown = (e: KeyboardEvent<HTMLInputElement>): void => {
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
    if (e.key === "Enter") {
      e.preventDefault();
      void commitRename();
    } else if (e.key === "Escape") {
      e.preventDefault();
      setEditingId(null);
      setDraft("");
      setError("");
    }
  };

  return (
    <div className="tag-manager" id="tag-manager">
      {error ? (
        <p className="tag-manager-error" role="alert">
          {error}
        </p>
      ) : null}
      {tags.length === 0 ? (
        <p className="tag-manager-empty">还没有标签。在笔记面板给笔记加上标签，它就会出现在这里。</p>
      ) : null}
      <ul className="tag-manager-list">
        {tags.map((tag) =>
          editingId === tag.id ? (
            <li key={tag.id} className="tag-manager-row is-editing">
              <input
                ref={editRef}
                className="tag-manager-input"
                value={draft}
                aria-label="新的标签名"
                autoComplete="off"
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={onEditKeyDown}
              />
              <button type="button" className="btn btn--primary btn--sm" onClick={() => void commitRename()}>
                保存
              </button>
              <button
                type="button"
                className="btn btn--sm"
                onClick={() => {
                  setEditingId(null);
                  setDraft("");
                  setError("");
                }}
              >
                取消
              </button>
            </li>
          ) : (
            <li key={tag.id} className="tag-manager-row" data-tag-id={tag.id}>
              <span className="tag-manager-name">{tag.name}</span>
              <span className="count num">{`${tag.notes} 篇`}</span>
              <span className="spacer" />
              <button
                type="button"
                className="btn btn--plain btn--sm"
                onClick={() => {
                  setEditingId(tag.id);
                  setDraft(tag.name);
                  setError("");
                  requestAnimationFrame(() => editRef.current?.select());
                }}
              >
                重命名
              </button>
              <button
                type="button"
                className="btn btn--plain btn--sm is-danger"
                onClick={() =>
                  void onDelete(tag.id).then((message) => {
                    setError(message ?? "");
                    setTick((t) => t + 1);
                  })
                }
              >
                删除
              </button>
            </li>
          ),
        )}
      </ul>
    </div>
  );
}
