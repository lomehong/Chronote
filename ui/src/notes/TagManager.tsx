// 标签管理面板内容（在 App 的 Sheet 中渲染，§31；§33 起按 `/` 分层显示）：
// 全部标签（按树形顺序）+ 活笔记计数（父标签显示含子孙合计）；每行可重命名（就地输入）与删除。
// 重命名父标签会级联改写所有子孙（后端事务里完成），输入时提示将同时重命名几个子标签。
// 「按年份批量删除」只处理名字恰好是 4 位数字的顶层标签（导入时留下的年份），两段式确认，不会自动执行。
// 写操作经回调走 App（ipc + 刷新快照），这里只排状态与输入；错误就地显示，不弹窗。
// 新建标签不在面板里：给笔记加标签时就地创建（笔记面板的「标签」选择器）。

import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import type { TagSummary } from "../shared/contract.ts";
import { buildTagTree, tagDescendantCount, type TagTreeNode } from "./tagTree.ts";

export interface TagManagerProps {
  /** 实时读快照里的标签（动作成功后本地重渲染就会跟上） */
  getTags: () => TagSummary[];
  /** 返回错误文案（null = 成功）；成功后 App 会刷新快照 */
  onRename: (id: string, name: string) => Promise<string | null>;
  onDelete: (id: string) => Promise<string | null>;
}

/** 名字恰好是 4 位数字的顶层标签（导入时留下的年份标签；只是数据，不自动删，这里给批量入口）。 */
function isYearTag(tag: TagSummary): boolean {
  return /^\d{4}$/.test(tag.name);
}

export function TagManagerBody({ getTags, onRename, onDelete }: TagManagerProps) {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const [tick, setTick] = useState(0);
  const [confirmYears, setConfirmYears] = useState(false);
  const editRef = useRef<HTMLInputElement>(null);
  const tags = getTags();
  void tick;

  // 按树形顺序展开成行（父在前、子缩进）；总计取含子孙的合计
  const ordered: Array<{ tag: TagSummary; depth: number; total: number }> = [];
  const walk = (nodes: TagTreeNode[]): void => {
    for (const node of nodes) {
      if (node.id !== null) {
        const tag = tags.find((t) => t.id === node.id);
        if (tag) ordered.push({ tag, depth: node.depth, total: node.total });
      }
      walk(node.children);
    }
  };
  walk(buildTagTree(tags));

  const yearTags = tags.filter(isYearTag);
  const editingTag = editingId ? tags.find((t) => t.id === editingId) : null;
  const cascadeCount = editingTag ? tagDescendantCount(tags, editingTag.name) : 0;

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

  const deleteOne = async (id: string): Promise<void> => {
    const message = await onDelete(id);
    setError(message ?? "");
    setTick((t) => t + 1);
  };

  const purgeYears = async (): Promise<void> => {
    setError("");
    let failure = "";
    for (const tag of yearTags) {
      const message = await onDelete(tag.id);
      if (message) {
        failure = message;
        break;
      }
    }
    setConfirmYears(false);
    setError(failure);
    setTick((t) => t + 1);
  };

  let listBody: ReactNode = null;
  if (ordered.length === 0) {
    listBody = (
      <p className="tag-manager-empty">还没有标签。在笔记面板给笔记加上标签，它就会出现在这里。</p>
    );
  } else {
    listBody = (
      <ul className="tag-manager-list">
        {ordered.map(({ tag, depth, total }) =>
          editingId === tag.id ? (
            <li
              key={tag.id}
              className="tag-manager-row is-editing"
              data-tag-id={tag.id}
              style={{ paddingLeft: `${6 + depth * 16}px` }}
            >
              <input
                ref={editRef}
                className="tag-manager-input"
                value={draft}
                aria-label="新的标签名"
                autoComplete="off"
                onChange={(e) => setDraft(e.target.value)}
                onKeyDown={onEditKeyDown}
              />
              {cascadeCount > 0 ? (
                <span className="tag-manager-cascade" data-cascade={cascadeCount}>
                  {`将同时重命名 ${cascadeCount} 个子标签`}
                </span>
              ) : null}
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
            <li
              key={tag.id}
              className="tag-manager-row"
              data-tag-id={tag.id}
              data-depth={depth}
              style={{ paddingLeft: `${6 + depth * 16}px` }}
            >
              <span className="tag-manager-name" title={tag.name}>
                {tag.name}
              </span>
              <span className="count num" title={total !== tag.notes ? `含子标签共 ${total} 篇` : undefined}>
                {`${total} 篇`}
              </span>
              <span className="spacer" />
              <button
                type="button"
                className="btn btn--plain btn--sm"
                onClick={() => {
                  setEditingId(tag.id);
                  setDraft(tag.name);
                  setError("");
                  setConfirmYears(false);
                  requestAnimationFrame(() => editRef.current?.select());
                }}
              >
                重命名
              </button>
              <button
                type="button"
                className="btn btn--plain btn--sm is-danger"
                onClick={() => void deleteOne(tag.id)}
              >
                删除
              </button>
            </li>
          ),
        )}
      </ul>
    );
  }

  return (
    <div className="tag-manager" id="tag-manager">
      {error ? (
        <p className="tag-manager-error" role="alert">
          {error}
        </p>
      ) : null}
      {listBody}
      {yearTags.length > 0 ? (
        <div className="tag-manager-foot">
          {confirmYears ? (
            <div className="tag-manager-bulk is-confirm" data-year-confirm>
              <span className="tag-manager-bulk-text">
                {`确认删除 ${yearTags.length} 个年份标签？只从笔记上摘掉标签，不删笔记。`}
              </span>
              <button
                type="button"
                className="btn btn--plain btn--sm is-danger"
                data-action="purge-year-tags-confirm"
                onClick={() => void purgeYears()}
              >
                确认删除
              </button>
              <button
                type="button"
                className="btn btn--sm"
                data-action="purge-year-tags-cancel"
                onClick={() => setConfirmYears(false)}
              >
                取消
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="btn btn--plain btn--sm is-danger"
              data-action="purge-year-tags"
              onClick={() => setConfirmYears(true)}
            >
              {`按年份批量删除（${yearTags.length} 个）`}
            </button>
          )}
        </div>
      ) : null}
    </div>
  );
}
