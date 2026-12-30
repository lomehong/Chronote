// 回答渲染后的《标题》兜底（技术方案 §32）：助手没写显式链接、只在文字里用《标题》提到某篇笔记时，
// 渲染完成后把这些出现包成可点的笔记链接。只做精确匹配（shared/noteLinks.findTitleRefs）；
// 代码块 / 行内代码 / 已有的链接里不处理，避免误转。薄 DOM 层，纯匹配在 shared/noteLinks.ts。

import { findTitleRefs } from "../shared/noteLinks.ts";

/** 可兜底的活笔记（调用方从快照取：未在回收站的 `id` + `title`）。 */
export interface NoteTitleCandidate {
  id: string;
  name: string;
}

/**
 * 在 root 的文字节点里把《库中活笔记的精确标题》包成 `<a class="note-ref" data-note-id>`。
 * 返回包起来的链接个数。重复调用安全：已包成链接的文字在 `a` 里，不会被再次处理。
 */
export function linkifyNoteTitlesInDom(root: Element, titles: readonly NoteTitleCandidate[]): number {
  if (titles.length === 0) return 0;
  if (root.tagName === "CODE" || root.tagName === "PRE" || root.tagName === "A") return 0;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      const parent = (node as Text).parentElement;
      if (!parent) return NodeFilter.FILTER_REJECT;
      return parent.closest("code, pre, a") === null ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
    },
  });
  // 先收集再改：splitText 会改变遍历中的节点结构
  const nodes: Text[] = [];
  let current = walker.nextNode();
  while (current) {
    nodes.push(current as Text);
    current = walker.nextNode();
  }
  let wrapped = 0;
  for (const node of nodes) {
    const text = node.textContent ?? "";
    if (!text.includes("《")) continue;
    const refs = findTitleRefs(text, titles);
    // 从后往前包：前面的下标不受 splitText 影响
    for (const ref of refs.reverse()) {
      const tail = node.splitText(ref.end);
      const mid = tail.splitText(0);
      const anchor = document.createElement("a");
      anchor.className = "note-ref";
      anchor.dataset.noteId = ref.id;
      anchor.textContent = mid.textContent ?? "";
      node.parentNode?.replaceChild(anchor, mid);
      wrapped += 1;
    }
  }
  return wrapped;
}
