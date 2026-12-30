// 笔记链接的预览定位（技术方案 §32）：在渲染好的笔记预览里定位章节标题或一句原文，
// 滚动过去并高亮。薄 DOM 层；预览是 `#note-preview`（渲染后的受限 HTML，没有标题 id 可用，
// 所以按标题文字与文字节点查找）。空正文时预览里只有占位段落，任何定位都是 miss。

/** 引用里的定位信息：章节标题（`#h=`）或一句原文（`#t=`）。 */
export interface PreviewLocate {
  heading?: string;
  text?: string;
}

export type LocateOutcome = "hit" | "miss" | "no-preview";

const LOCATE_HIT_MS = 2400;

export function locateInPreview(ref: PreviewLocate): LocateOutcome {
  const preview = document.getElementById("note-preview");
  if (!preview) return "no-preview";
  if (ref.heading !== undefined) return locateHeading(preview, ref.heading);
  if (ref.text !== undefined) return locateText(preview, ref.text);
  return "miss";
}

function collapse(s: string): { compact: string; map: number[] } {
  let compact = "";
  const map: number[] = [];
  for (let i = 0; i < s.length; i += 1) {
    const ch = s[i];
    if (/\s/.test(ch)) continue;
    compact += ch;
    map.push(i);
  }
  return { compact, map };
}

function norm(s: string | null): string {
  return (s ?? "").replace(/\s+/g, " ").trim();
}

function flashAndScroll(el: Element, block: ScrollLogicalPosition): void {
  el.classList.add("locate-hit");
  window.setTimeout(() => el.classList.remove("locate-hit"), LOCATE_HIT_MS);
  el.scrollIntoView({ block, behavior: "auto" });
}

function locateHeading(preview: Element, heading: string): LocateOutcome {
  const headings = Array.from(preview.querySelectorAll("h1, h2, h3"));
  const want = norm(heading);
  if (want === "") return "miss";
  // 先精确匹配章节标题；没有再找「包含」的
  let hit = headings.find((h) => norm(h.textContent) === want);
  if (!hit) hit = headings.find((h) => norm(h.textContent).includes(want));
  if (!hit) return "miss";
  flashAndScroll(hit, "start");
  return "hit";
}

function locateText(preview: Element, excerpt: string): LocateOutcome {
  const { compact } = collapse(excerpt);
  if (compact === "") return "miss";
  // 优先：单个文字节点内命中（能把高亮精确包住那几个字）
  const walker = document.createTreeWalker(preview, NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      const parent = (node as Text).parentElement;
      return parent ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
    },
  });
  let node = walker.nextNode() as Text | null;
  while (node) {
    const { compact: nodeCompact, map } = collapse(node.data);
    const at = nodeCompact.indexOf(compact);
    if (at !== -1) {
      const start = map[at];
      const end = map[at + compact.length - 1] + 1;
      const len = end - start;
      // 先切出 [start..) 再从其中切掉 [end..)，right 就是命中的那段
      const right = node.splitText(start);
      right.splitText(len);
      const span = document.createElement("span");
      span.className = "locate-hit";
      span.textContent = right.data;
      right.replaceWith(span);
      span.scrollIntoView({ block: "center", behavior: "auto" });
      window.setTimeout(() => span.classList.remove("locate-hit"), LOCATE_HIT_MS);
      return "hit";
    }
    node = walker.nextNode() as Text | null;
  }
  // 退而求其次：文字被行内样式拆散在多个节点里——找文本包含它的段落级元素，滚到那里
  const blocks = Array.from(preview.querySelectorAll("p, li, h1, h2, h3, blockquote, td, th"));
  const block = blocks.find((b) => collapse(b.textContent ?? "").compact.includes(compact));
  if (block) {
    flashAndScroll(block, "center");
    return "hit";
  }
  return "miss";
}
