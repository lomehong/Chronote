// 笔记摘要变化后，笔记本 / 标签的活笔记计数怎么更新（§31 的本地补丁；§35 改成增量）。
// 口径与后端 load_workspace 一致：笔记本计数 = 归属它的未回收笔记数，标签计数 = 贴着这个名字的未回收笔记数
// （都只算直接归属，不含子孙——父标签的合计在 tagTree 里算）。

import type { NotebookSummary, NoteSummary, TagSummary } from "../shared/contract.ts";

export interface StructureCounts {
  notebooks: NotebookSummary[];
  tags: TagSummary[];
}

/** 全量重算：保留原有的笔记本 / 标签行（名字、id 不变），只按当前的笔记摘要重算计数。 */
export function recountStructure(
  notebooks: readonly NotebookSummary[],
  tags: readonly TagSummary[],
  notes: readonly NoteSummary[],
): StructureCounts {
  const live = notes.filter((n) => n.deleted_at === null);
  return {
    notebooks: notebooks.map((nb) => ({
      ...nb,
      notes: live.filter((n) => n.notebook_id === nb.id).length,
    })),
    tags: tags.map((t) => ({
      ...t,
      notes: live.filter((n) => (n.tags ?? []).includes(t.name)).length,
    })),
  };
}

/**
 * 增量版：只看这一篇笔记「旧摘要 → 新摘要」的差值，给它涉及的那一两个笔记本 / 标签加减计数。
 * - 归属、标签、回收状态都没变（比如一次普通的正文保存）→ 返回的数组与传入的是**同一个对象**，
 *   依赖它们的 memo（侧栏、标签树）不会重算；
 * - 有变化 → 只替换受影响的那几行，其余行保持引用；
 * - 遇到本地列表里没有的笔记本 / 标签 id → 返回 null，由调用方退回全量重算。
 *
 * 结果与 recountStructure 在原笔记数组上算出来的完全一致（计数就是各篇活笔记贡献的和）。
 */
export function patchStructureCounts(
  prev: StructureCounts,
  old: NoteSummary | null,
  next: NoteSummary,
): StructureCounts | null {
  const wasLive = old !== null && old.deleted_at === null;
  const isLive = next.deleted_at === null;
  const liveChanged = wasLive !== isLive;

  // 归属为空的摘要不属于任何笔记本（与 filter 里 `n.notebook_id === nb.id` 的判定一致）
  const oldNotebook = old?.notebook_id ?? "";
  const nextNotebook = next.notebook_id ?? "";
  const notebookDelta = new Map<string, number>();
  if (old === null || liveChanged || oldNotebook !== nextNotebook) {
    if (wasLive && oldNotebook !== "") {
      if (!prev.notebooks.some((nb) => nb.id === oldNotebook)) return null;
      notebookDelta.set(oldNotebook, (notebookDelta.get(oldNotebook) ?? 0) - 1);
    }
    if (isLive && nextNotebook !== "") {
      if (!prev.notebooks.some((nb) => nb.id === nextNotebook)) return null;
      notebookDelta.set(nextNotebook, (notebookDelta.get(nextNotebook) ?? 0) + 1);
    }
  }

  const tagDelta = new Map<string, number>();
  const tagsChanged =
    old === null || liveChanged || !sameNames(old.tags, next.tags);
  if (tagsChanged) {
    if (wasLive && old) {
      for (const name of new Set(old.tags ?? [])) {
        if (!prev.tags.some((t) => t.name === name)) return null;
        tagDelta.set(name, (tagDelta.get(name) ?? 0) - 1);
      }
    }
    if (isLive) {
      for (const name of new Set(next.tags ?? [])) {
        if (!prev.tags.some((t) => t.name === name)) return null;
        tagDelta.set(name, (tagDelta.get(name) ?? 0) + 1);
      }
    }
  }

  // 地图里 ±1 抵消成 0 的也要从「受影响」里剔除，这样数组里的行才能保持引用
  const applyNotebooks = () =>
    prev.notebooks.map((nb) => {
      const d = notebookDelta.get(nb.id) ?? 0;
      return d === 0 ? nb : { ...nb, notes: nb.notes + d };
    });
  const applyTags = () =>
    prev.tags.map((t) => {
      const d = tagDelta.get(t.name) ?? 0;
      return d === 0 ? t : { ...t, notes: t.notes + d };
    });
  const anyNotebook = [...notebookDelta.values()].some((d) => d !== 0);
  const anyTag = [...tagDelta.values()].some((d) => d !== 0);
  return {
    notebooks: anyNotebook ? applyNotebooks() : prev.notebooks,
    tags: anyTag ? applyTags() : prev.tags,
  };
}

/** 与 listRows.sameNames 同义：标签名逐项相等（顺序也一致）。 */
function sameNames(a?: readonly string[], b?: readonly string[]): boolean {
  const x = a ?? [];
  const y = b ?? [];
  return x.length === y.length && x.every((name, i) => name === y[i]);
}
