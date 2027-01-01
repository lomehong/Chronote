// 分层标签的树（§33，纯逻辑）：标签名里的 `/` 表示层级（`主题/子主题`）。
// 数据层不改表、也不生成中间层标签行；这里从扁平标签清单建出可折叠的树：
//   - 只有 "AI/硬件" 没有 "AI" 时，合成一个 id 为 null 的分组节点 "AI"；
//   - `notes` 是直接贴着该标签的笔记数，`total` 是「含子孙」的合计（父标签显示它）。
// 输入顺序沿用快照的标签顺序（按名字码点排序），所以兄弟节点天然有序。

export interface TagLike {
  id: string;
  name: string;
  notes: number;
}

export interface TagTreeNode {
  /** 完整路径（如 "AI/硬件"），树的 key */
  key: string;
  /** 末段显示名 */
  name: string;
  /** 真实标签 id；只有子标签、自身没有标签行的中间层为 null（只作分组，不可选范围） */
  id: string | null;
  /** 直接贴着这个标签的活笔记数 */
  notes: number;
  /** 含全部子孙的笔记数合计 */
  total: number;
  depth: number;
  children: TagTreeNode[];
}

/** 把扁平标签清单建成分层树（按 `/` 分段）。 */
export function buildTagTree(tags: readonly TagLike[]): TagTreeNode[] {
  const roots: TagTreeNode[] = [];
  const byKey = new Map<string, TagTreeNode>();

  const ensure = (key: string, depth: number): TagTreeNode => {
    const found = byKey.get(key);
    if (found) return found;
    const slash = key.lastIndexOf("/");
    const node: TagTreeNode = {
      key,
      name: slash === -1 ? key : key.slice(slash + 1),
      id: null,
      notes: 0,
      total: 0,
      depth,
      children: [],
    };
    byKey.set(key, node);
    if (depth === 0) {
      roots.push(node);
    } else {
      ensure(key.slice(0, slash), depth - 1).children.push(node);
    }
    return node;
  };

  for (const tag of tags) {
    if (tag.name.trim() === "") continue;
    const depth = tag.name.split("/").length - 1;
    const node = ensure(tag.name, depth);
    node.id = tag.id;
    node.notes = tag.notes;
  }

  const finish = (node: TagTreeNode): number => {
    let total = node.notes;
    for (const child of node.children) total += finish(child);
    node.total = total;
    return total;
  };
  for (const root of roots) finish(root);
  return roots;
}

/** `name` 名下有多少个子标签（`name/…`，含更深的后代）：标签管理里重命名父标签时提示级联数量。 */
export function tagDescendantCount(tags: readonly { name: string }[], name: string): number {
  const prefix = `${name}/`;
  return tags.filter((t) => t.name.startsWith(prefix)).length;
}
