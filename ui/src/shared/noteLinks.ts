// 助手回答里的笔记链接（技术方案 §32）：链接语法解析与《标题》兜底匹配的纯逻辑。
// 链接语法（也是助手提示词里的约定）：
//   [《标题》](chronote-note://<笔记id>)                       —— 跳到笔记
//   [《标题》](chronote-note://<id>#h=<章节标题>)              —— 滚动到该章节标题
//   [《标题》](chronote-note://<id>#t=<一句原文，≤40 字>)       —— 查找该句并滚动高亮
// 锚里的中文允许不编码（markdown 渲染层会转成合法 href），解析时先试解码再回退原文。

/** 一条笔记链接解析后的引用：笔记 id + 可选的章节 / 文字定位。 */
export interface NoteLinkRef {
  id: string;
  /** 章节标题（`#h=`）；与 text 互斥 */
  heading?: string;
  /** 一句原文（`#t=`）；与 heading 互斥 */
  text?: string;
}

const SCHEME = "chronote-note://";

/** 是否是笔记链接（scheme 大小写不敏感；余量合法性交给渲染白名单，这里只认前缀）。 */
export function isNoteLinkHref(href: string): boolean {
  return href.toLowerCase().startsWith(SCHEME);
}

function decodeAnchor(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

/** 解析笔记链接；不是笔记链接或 id 为空返回 null（点击时给出「引用不存在」提示的是调用方）。 */
export function parseNoteLinkHref(href: string): NoteLinkRef | null {
  if (!isNoteLinkHref(href)) return null;
  const rest = href.slice(SCHEME.length);
  const hashAt = rest.indexOf("#");
  const id = (hashAt === -1 ? rest : rest.slice(0, hashAt)).trim();
  if (id === "") return null;
  if (hashAt === -1) return { id };
  const anchor = rest.slice(hashAt + 1);
  if (anchor.startsWith("h=")) {
    const heading = decodeAnchor(anchor.slice(2)).trim();
    return heading === "" ? { id } : { id, heading };
  }
  if (anchor.startsWith("t=")) {
    const text = decodeAnchor(anchor.slice(2)).trim();
    return text === "" ? { id } : { id, text };
  }
  // 未知锚：只当跳到笔记本身，不猜
  return { id };
}

/**
 * 在一段文本里找出《精确标题》的出现区间（含书名号）。用于标题兜底：回答里出现
 * 《某篇笔记的标题》且与库中活笔记标题完全一致时，把它变成链接。
 * 只做精确匹配；同一位置多重名取最长；不做部分匹配，不会误伤普通《成语》式引用。
 * 返回区间按出现顺序排列。
 */
export function findTitleRefs(
  text: string,
  titles: readonly { id: string; name: string }[],
): Array<{ start: number; end: number; id: string }> {
  const byName = new Map<string, string>();
  // 同名多篇取第一篇；先按名字长度降序，同一位置命中更长（更具体）的标题
  for (const entry of [...titles].sort((a, b) => b.name.length - a.name.length)) {
    if (entry.name !== "" && !byName.has(entry.name)) byName.set(entry.name, entry.id);
  }
  const out: Array<{ start: number; end: number; id: string }> = [];
  const open = text.indexOf("《");
  if (open === -1) return out;
  let cursor = open;
  while (cursor < text.length) {
    const openAt = text.indexOf("《", cursor);
    if (openAt === -1) break;
    const closeAt = text.indexOf("》", openAt + 1);
    if (closeAt === -1) break;
    const name = text.slice(openAt + 1, closeAt);
    const id = byName.get(name);
    if (id !== undefined) {
      out.push({ start: openAt, end: closeAt + 1, id });
      cursor = closeAt + 1;
    } else {
      cursor = openAt + 1;
    }
  }
  return out;
}
