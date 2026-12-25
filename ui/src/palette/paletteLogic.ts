// 命令面板的纯逻辑（技术方案 §26.1）：命令的匹配与排序、结果列表的拼装。不碰 DOM，node:test 可测。
// 任务与笔记的匹配不在这里——它们经 Rust 命令（view_tasks / note_search）在核心层与存储层判定，
// 这里只是把三路结果按「命令 → 任务 → 笔记」拼起来（口径只有一处权威，技术方案 §4.1）。

import { trayMenuMove, type TrayMenuKey } from "../tray/trayMenuRows.ts";

export interface PaletteCommand {
  id: string;
  /** 显示名称，也是主要的匹配文本 */
  label: string;
  /** 额外的匹配词（别名、同义说法），不显示 */
  keywords?: readonly string[];
  run: () => void;
}

export interface PaletteTask {
  id: string;
  title: string;
}

export interface PaletteNote {
  id: string;
  title: string;
  /** 正文片段（后端给出）；只有标题命中时可能为空 */
  snippet: string;
}

export type PaletteKind = "command" | "task" | "note";

export type PaletteItem =
  | { kind: "command"; id: string; label: string; hint: null; run: () => void }
  | { kind: "task"; id: string; label: string; hint: string | null }
  | { kind: "note"; id: string; label: string; hint: string | null };

/** 任务与笔记各最多显示几条。 */
export const TASK_LIMIT = 5;
export const NOTE_LIMIT = 5;

const GROUP_LABELS: Record<PaletteKind, string> = {
  command: "命令",
  task: "任务",
  note: "笔记",
};

export function groupLabel(kind: PaletteKind): string {
  return GROUP_LABELS[kind];
}

/** 与核心层搜索同一个语义（`contains_ascii_ci`）：ASCII 字母不区分大小写，其余字符逐字相等。 */
export function containsAsciiCi(haystack: string, needle: string): boolean {
  const h = haystack.length;
  const n = needle.length;
  if (n === 0) return true;
  if (n > h) return false;
  const fold = (ch: string): string => (ch >= "A" && ch <= "Z" ? ch.toLowerCase() : ch);
  for (let start = 0; start + n <= h; start++) {
    let same = true;
    for (let offset = 0; offset < n; offset++) {
      if (fold(haystack[start + offset]) !== fold(needle[offset])) {
        same = false;
        break;
      }
    }
    if (same) return true;
  }
  return false;
}

function startsWithAsciiCi(haystack: string, needle: string): boolean {
  return containsAsciiCi(haystack.slice(0, needle.length), needle);
}

/** 查询按空白拆成若干词；空查询返回空数组（不过滤）。 */
export function searchTokens(query: string): string[] {
  return query.trim().split(/\s+/).filter(Boolean);
}

/** 单个词的命中强度：名称开头 3、名称包含 2、只在关键字里 1、不命中 null。 */
function tokenScore(token: string, command: PaletteCommand): number | null {
  if (containsAsciiCi(command.label, token)) {
    return startsWithAsciiCi(command.label, token) ? 3 : 2;
  }
  return command.keywords?.some((keyword) => containsAsciiCi(keyword, token)) ? 1 : null;
}

/** 命令与查询的匹配分：所有词都要命中，取最弱的那个词的强度；不命中返回 null。 */
export function commandScore(query: string, command: PaletteCommand): number | null {
  const tokens = searchTokens(query);
  if (tokens.length === 0) return 0;
  let weakest = 4;
  for (const token of tokens) {
    const score = tokenScore(token, command);
    if (score === null) return null;
    weakest = Math.min(weakest, score);
  }
  return weakest;
}

/** 过滤并排序命令：分高的在前，同分保持清单原来的顺序。 */
export function rankCommands(query: string, commands: readonly PaletteCommand[]): PaletteCommand[] {
  return commands
    .map((command, index) => ({ command, index, score: commandScore(query, command) }))
    .filter((entry): entry is { command: PaletteCommand; index: number; score: number } => entry.score !== null)
    .sort((a, b) => b.score - a.score || a.index - b.index)
    .map((entry) => entry.command);
}

/** 拼装结果列表：命令（已排序）→ 任务 → 笔记，后两路各取前几条。 */
export function buildPaletteItems(
  commands: readonly PaletteCommand[],
  tasks: readonly PaletteTask[],
  notes: readonly PaletteNote[],
): PaletteItem[] {
  return [
    ...commands.map(
      (command): PaletteItem => ({ kind: "command", id: command.id, label: command.label, hint: null, run: command.run }),
    ),
    ...tasks.slice(0, TASK_LIMIT).map(
      (task): PaletteItem => ({ kind: "task", id: task.id, label: task.title, hint: null }),
    ),
    ...notes.slice(0, NOTE_LIMIT).map(
      (note): PaletteItem => ({
        kind: "note",
        id: note.id,
        label: note.title === "" ? "未命名笔记" : note.title,
        hint: note.snippet === "" ? null : note.snippet,
      }),
    ),
  ];
}

/** 列表里高亮的移动（↑ ↓ Home End，首尾循环）；没有可选项时停在 0。与托盘菜单同一个函数。 */
export function movePaletteSelection(index: number, count: number, key: TrayMenuKey): number {
  return trayMenuMove(index, count, key);
}
