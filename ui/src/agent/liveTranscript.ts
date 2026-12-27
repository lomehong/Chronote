// 助手回合进行中的「实时对话」（纯逻辑，便于单测）。
//
// 回合结束前，后端还没把这轮的消息写进会话；以前界面在回合里只显示「一段流式草稿 + 一行活动文字」，
// 用户自己发的话要等整轮结束才出现，工具调用一开始还会把已经流出来的文字清掉（2026-12-22 所有者反馈）。
// 现在回合里按事件顺序维护一份实时条目，结束时整体换成后端返回的正式消息：
// - 发送：立刻显示用户消息；
// - 文字增量：接到当前这一段助手文字上（新的一段从工具调用之后开始，之前的文字留着）；
// - 工具调用：追加一行工具记录（正在执行），之后的文字另起一段；
// - 「重新回答」：模型否认联网能力被纠正，撤掉本回合已流出的助手文字（工具行保留，与后端的最终结果一致）。

export type LiveEntry =
  | { key: string; role: "user"; text: string }
  | { key: string; role: "assistant"; text: string }
  | { key: string; role: "tool"; name: string; running: boolean };

export type LiveEvent =
  | { type: "send"; text: string }
  | { type: "delta"; text: string }
  | { type: "tool"; name: string }
  | { type: "retry" };

const TOOL_PREFIX = "调用工具：";
const RETRY_PREFIX = "重新回答：";

/** 活动文字是不是「调用工具：X」，是则返回工具名。 */
export function toolCallName(activity: string): string | null {
  if (!activity.startsWith(TOOL_PREFIX)) return null;
  const name = activity.slice(TOOL_PREFIX.length).trim();
  return name === "" ? null : name;
}

export function isRetryActivity(activity: string): boolean {
  return activity.startsWith(RETRY_PREFIX);
}

/** 条目键：按下标 + 角色生成——同一份列表里唯一；文字增量不换键，React 只重绘那一个气泡。 */
function entryKey(list: LiveEntry[], role: string): string {
  return `${list.length}-${role}`;
}

function settleTools(list: LiveEntry[]): LiveEntry[] {
  return list.map((entry) => (entry.role === "tool" && entry.running ? { ...entry, running: false } : entry));
}

export function reduceLive(list: LiveEntry[], event: LiveEvent): LiveEntry[] {
  switch (event.type) {
    case "send":
      return [{ key: "0-user", role: "user", text: event.text }];
    case "delta": {
      if (event.text === "") return list;
      const last = list[list.length - 1];
      if (last && last.role === "assistant") {
        return [...list.slice(0, -1), { ...last, text: last.text + event.text }];
      }
      // 新的一段文字开始：之前的工具行都不再是「正在执行」。
      return [...settleTools(list), { key: entryKey(list, "assistant"), role: "assistant", text: event.text }];
    }
    case "tool": {
      const last = list[list.length - 1];
      // 没有流出任何文字的空段不留。
      const base = last && last.role === "assistant" && last.text === "" ? list.slice(0, -1) : list;
      const kept = settleTools(base);
      return [...kept, { key: entryKey(kept, "tool"), role: "tool", name: event.name, running: true }];
    }
    case "retry":
      return settleTools(list).filter((entry) => entry.role !== "assistant");
  }
}

/** 回合进行到哪一步（输入栏的状态文字用）：思考 / 回复；工具执行中返回 null——
 * 这时进度显示在过程线上，不重复。 */
export function livePhase(list: LiveEntry[]): "thinking" | "streaming" | null {
  const last = list[list.length - 1];
  if (!last) return "thinking";
  if (last.role === "assistant") return "streaming";
  if (last.role === "tool") return last.running ? null : "thinking";
  return "thinking";
}
