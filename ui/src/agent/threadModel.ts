// 对话区的结构（纯逻辑，便于单测）：把「已落库的消息 + 回合进行中的实时条目」排成渲染块。
// 连续的工具调用收成一条「过程」线（trail），其余条目按原样、按顺序。

import type { AgentDisplayMessage, AgentToolDetail } from "../shared/contract.ts";
import type { LiveEntry } from "./liveTranscript.ts";
import { trailSummary, toolStepView, type ToolStepView } from "./toolPresent.ts";

export interface TrailStep extends ToolStepView {
  key: string;
  /** 工具的系统名：只给走查与诊断用，不显示 */
  name: string;
  running: boolean;
  /** 来自回合进行中的实时条目 */
  live: boolean;
  detail: AgentToolDetail | null;
}

export type ThreadBlock =
  | { kind: "user"; key: string; text: string; createdAt: string | null }
  | { kind: "assistant"; key: string; text: string; createdAt: string | null; live: boolean }
  | { kind: "error"; key: string; text: string; title: string; detail: string | null }
  | { kind: "trail"; key: string; live: boolean; summary: string; steps: TrailStep[] };

type Item =
  | { kind: "message"; message: AgentDisplayMessage }
  | { kind: "live"; entry: LiveEntry; detail: AgentToolDetail | null };

/** 一条错误的两段：第一行是给用户看的说明，其余是原文（助手进程按行分开交来；旧会话里只有一行英文原文）。 */
export function errorParts(text: string): { title: string; detail: string | null } {
  const cut = text.indexOf("\n");
  if (cut < 0) return { title: text.trim(), detail: null };
  const detail = text.slice(cut + 1).trim();
  return { title: text.slice(0, cut).trim(), detail: detail || null };
}

function toStep(item: Item): TrailStep | null {
  if (item.kind === "message") {
    const { message } = item;
    if (message.role !== "tool") return null;
    const name = message.tool_name ?? "工具";
    const detail = message.detail ?? null;
    return {
      key: message.id,
      name,
      running: false,
      live: false,
      detail,
      ...toolStepView(name, detail, message.text),
    };
  }
  const { entry, detail } = item;
  if (entry.role !== "tool") return null;
  return {
    key: entry.key,
    name: entry.name,
    running: entry.running,
    live: true,
    detail,
    ...toolStepView(entry.name, detail),
  };
}

function toBlock(item: Item): ThreadBlock | null {
  if (item.kind === "message") {
    const { message } = item;
    if (message.role === "user") return { kind: "user", key: message.id, text: message.text, createdAt: message.created_at };
    if (message.role === "assistant") {
      return { kind: "assistant", key: message.id, text: message.text, createdAt: message.created_at, live: false };
    }
    return { kind: "error", key: message.id, text: message.text, ...errorParts(message.text) };
  }
  const { entry } = item;
  if (entry.role === "user") return { kind: "user", key: entry.key, text: entry.text, createdAt: null };
  if (entry.role === "assistant") {
    return { kind: "assistant", key: entry.key, text: entry.text, createdAt: null, live: true };
  }
  return null;
}

export function buildThread(
  messages: AgentDisplayMessage[],
  live: LiveEntry[],
  toolDetails: AgentToolDetail[],
): ThreadBlock[] {
  const items: Item[] = messages.map((message): Item => ({ kind: "message", message }));
  // 实时工具行与本回合的明细按出现顺序配对（网关的广播顺序就是执行顺序）。
  let toolIndex = 0;
  for (const entry of live) {
    const isTool = entry.role === "tool";
    items.push({ kind: "live", entry, detail: isTool ? (toolDetails[toolIndex++] ?? null) : null });
  }
  const blocks: ThreadBlock[] = [];
  let steps: TrailStep[] = [];
  const flush = (): void => {
    if (steps.length === 0) return;
    blocks.push({
      kind: "trail",
      key: `trail-${steps[0].key}`,
      live: steps.some((step) => step.live),
      summary: trailSummary(steps),
      steps,
    });
    steps = [];
  };
  for (const item of items) {
    const step = toStep(item);
    if (step) {
      steps.push(step);
      continue;
    }
    flush();
    const block = toBlock(item);
    if (block) blocks.push(block);
  }
  flush();
  return blocks;
}

/** 「重新生成」挂在哪里：最后一条回答，或（上一轮没产出回答时）最后一条错误。 */
export function regenerateAnchor(blocks: ThreadBlock[]): number {
  return blocks.reduce(
    (found, block, index) =>
      (block.kind === "assistant" && !block.live) || block.kind === "error" ? index : found,
    -1,
  );
}

/** 过程线那一行字。回合进行中且它是最后一块时报告进度（正在做什么、已用时），否则是收起后的摘要。 */
export function trailHeadText(
  trail: { summary: string; steps: TrailStep[] },
  live: boolean,
  isTail: boolean,
  elapsed: number,
): { text: string; busy: boolean } {
  if (!live || !isTail) return { text: trail.summary, busy: false };
  const suffix = elapsed > 0 ? `（${elapsed}s）` : "";
  const running = trail.steps.find((step) => step.running);
  if (!running) return { text: `已做 ${trail.steps.length} 步，正在思考${suffix}`, busy: true };
  const object = running.objectText ? ` ${running.objectText}` : "";
  return { text: `正在${running.label}${object}${suffix}`, busy: true };
}
