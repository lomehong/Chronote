// 笔记保存状态机的纯规则（技术方案 5.3、产品 7.6）：字符计数、上限提示、展示标题与保存状态文案。
// 计时与 IPC 编排在 App.tsx；这里只放可在单测里直接验证的纯函数。

export const NOTE_TITLE_MAX = 200;
export const NOTE_BODY_MAX = 100_000;

export type NoteSaveState = "saved" | "dirty" | "saving" | "failed";

/** 按 Unicode 标量计数（与 Rust `chars().count()` 一致；增补平面字符算 1 个）。
 * 直接遍历，不为整篇正文分配字符数组（P3）。 */
export function charCount(text: string): number {
  let count = 0;
  for (const _char of text) count += 1;
  return count;
}

/** 本地上限提示：正文优先于标题；空串表示未超限。口径与后端校验一致（标题去首尾空白后计）。 */
export function limitMessage(title: string, body: string): string {
  const bodyCount = charCount(body);
  if (bodyCount > NOTE_BODY_MAX) {
    return `正文超过 ${NOTE_BODY_MAX.toLocaleString("zh-CN")} 个字符的上限（当前 ${bodyCount.toLocaleString("zh-CN")} 个），无法保存。请删减后重试；已保存的正文没有被改动。`;
  }
  const titleCount = charCount(title.trim());
  if (titleCount > NOTE_TITLE_MAX) {
    return `笔记标题最多 ${NOTE_TITLE_MAX} 个字符（当前 ${titleCount} 个），无法保存。`;
  }
  return "";
}

/** 展示标题：空标题显示为「未命名笔记」（产品 5.2）。 */
export function displayTitle(title: string): string {
  return title.trim() === "" ? "未命名笔记" : title;
}

export interface SaveStatusInfo {
  /** 状态元素的 class（save / is-dirty / is-saving / is-failed） */
  cls: string;
  text: string;
  /** 实际展示的语气：超限优先于保存状态 */
  tone: "limit" | NoteSaveState;
  /** 读屏 role=alert（失败 / 超限）或 role=status */
  alert: boolean;
  /** 是否显示「重试」按钮 */
  retry: boolean;
}

/** 保存状态四态 + 超限：保存成功前绝不显示「已保存」（技术方案 5.3-3）。 */
export function saveStatusInfo(save: NoteSaveState, overLimit: boolean): SaveStatusInfo {
  if (overLimit) {
    return { cls: "save is-failed", text: "超出上限，无法保存", tone: "limit", alert: true, retry: false };
  }
  switch (save) {
    case "saved":
      return { cls: "save", text: "已保存", tone: "saved", alert: false, retry: false };
    case "dirty":
      return { cls: "save is-dirty", text: "未保存", tone: "dirty", alert: false, retry: false };
    case "saving":
      return { cls: "save is-saving", text: "保存中…", tone: "saving", alert: false, retry: false };
    case "failed":
      return {
        cls: "save is-failed",
        text: "保存失败，内容尚未写入本机",
        tone: "failed",
        alert: true,
        retry: true,
      };
  }
}
