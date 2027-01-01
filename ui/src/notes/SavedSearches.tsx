// 已保存的搜索 / 智能视图的保存与管理面板（在 App 的 Sheet 中渲染，§33）。
// SaveSearchBody：给当前「搜索词 + 笔记本 + 标签 + 日期」起个名字存下来；
// ManageSearchesBody：列出全部已保存的搜索，可应用或删除。

import { useEffect, useRef, useState } from "react";
import type { NotebookSummary } from "../shared/contract.ts";
import { describeSavedSearch, type SavedSearch } from "./savedSearches.ts";

export interface SaveSearchBodyProps {
  /** 建议的名字（打开时光标全选，用户可改） */
  defaultName: string;
  /** 当前筛选的一句话说明 */
  summary: string;
  /** 保存：返回错误文案（null = 成功） */
  onSave: (name: string) => Promise<string | null>;
  onDone: () => void;
}

export function SaveSearchBody({ defaultName, summary, onSave, onDone }: SaveSearchBodyProps) {
  const [name, setName] = useState(defaultName);
  const [error, setError] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const submit = async (): Promise<void> => {
    const message = await onSave(name);
    if (message) {
      setError(message);
      inputRef.current?.focus();
      return;
    }
    setError("");
    onDone();
  };

  return (
    <div className="save-search-form" id="save-search-form">
      <p className="save-search-summary" data-search-summary>{`当前筛选：${summary}`}</p>
      <input
        ref={inputRef}
        id="save-search-name"
        className="save-search-input"
        placeholder="给这个视图起个名字"
        aria-label="视图名字"
        autoComplete="off"
        value={name}
        onChange={(e) => {
          setName(e.target.value);
          setError("");
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          if (e.key === "Enter") {
            e.preventDefault();
            void submit();
          }
        }}
      />
      {error ? (
        <p className="save-search-error" role="alert">
          {error}
        </p>
      ) : null}
      <div className="save-search-actions">
        <button
          type="button"
          className="btn btn--primary btn--sm"
          data-action="save-search-confirm"
          onClick={() => void submit()}
        >
          保存视图
        </button>
      </div>
    </div>
  );
}

export interface ManageSearchesBodyProps {
  getSaves: () => SavedSearch[];
  notebooks: NotebookSummary[];
  onApply: (id: string) => void;
  onDelete: (id: string) => Promise<string | null>;
}

export function ManageSearchesBody({ getSaves, notebooks, onApply, onDelete }: ManageSearchesBodyProps) {
  const [error, setError] = useState("");
  const [tick, setTick] = useState(0);
  void tick;
  const saves = getSaves();

  return (
    <div className="saved-manager" id="saved-manager">
      {error ? (
        <p className="tag-manager-error" role="alert">
          {error}
        </p>
      ) : null}
      {saves.length === 0 ? (
        <p className="tag-manager-empty">
          还没有已保存的搜索。在笔记页选好范围后点侧栏「已保存的搜索」旁的 +，或在命令面板搜「保存当前搜索」。
        </p>
      ) : null}
      <ul className="saved-manager-list">
        {saves.map((saved) => (
          <li key={saved.id} className="saved-manager-row" data-saved-row={saved.id}>
            <div className="saved-manager-info">
              <span className="saved-manager-name">{saved.name}</span>
              <span className="saved-manager-desc">{describeSavedSearch(saved, notebooks)}</span>
            </div>
            <button
              type="button"
              className="btn btn--sm"
              data-action="apply-saved"
              onClick={() => onApply(saved.id)}
            >
              应用
            </button>
            <button
              type="button"
              className="btn btn--plain btn--sm is-danger"
              data-action="delete-saved"
              onClick={() =>
                void onDelete(saved.id).then((message) => {
                  setError(message ?? "");
                  setTick((t) => t + 1);
                })
              }
            >
              删除
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
