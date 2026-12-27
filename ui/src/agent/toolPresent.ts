// 工具调用的呈现层（纯逻辑，便于单测）：把「工具名 + 参数 + 结果」翻成给人看的话。
// 只负责展示——哪些对象进列表、怎么排，这些口径仍只在核心层，这里不做任何业务判定。

import type { AgentToolDetail } from "../shared/contract.ts";

/** 工具的系统名 → 界面上的动词。系统名（web_search 之类）不出现在对话里。 */
const TOOL_LABELS: Record<string, string> = {
  get_today: "查看今日",
  workspace_overview: "概览工作区",
  list_tasks: "列出任务",
  get_task: "查看任务",
  list_notes: "列出笔记",
  get_note: "读取笔记",
  get_plan: "查看计划",
  get_review: "查看回顾",
  create_task: "新建任务",
  update_task: "修改任务",
  set_task_status: "更新任务状态",
  set_task_date: "安排任务",
  create_note: "新建笔记",
  update_note: "修改笔记",
  list_note_revisions: "查看笔记历史",
  get_note_revision: "读取笔记历史",
  restore_note_revision: "恢复笔记历史",
  web_search: "搜索网页",
  web_fetch: "读取网页",
  browser_navigate: "打开网页",
  browser_snapshot: "读取页面元素",
  browser_click: "点击页面元素",
  browser_type: "在页面输入",
  browser_scroll: "滚动页面",
  browser_close: "关闭浏览器",
  link_task_note: "关联任务与笔记",
  unlink_task_note: "解除关联",
  create_task_linked: "新建任务并关联",
  restore_task: "从回收站恢复任务",
  restore_note: "从回收站恢复笔记",
  trash_task: "移任务到回收站",
  trash_note: "移笔记到回收站",
  purge_task: "永久删除任务",
  purge_note: "永久删除笔记",
};

/** 参数值在界面上的说法（按键名分）。 */
const VALUE_LABELS: Record<string, Record<string, string>> = {
  status: { done: "已完成", todo: "未完成", all: "全部" },
  mode: { day: "按日", week: "按周" },
  direction: { up: "向上", down: "向下", left: "向左", right: "向右" },
};

/** 参数名 → 界面上的字段名。没收录的键原样显示。 */
const PARAM_LABELS: Record<string, string> = {
  title: "标题",
  description: "描述",
  body: "正文",
  query: "关键词",
  url: "网址",
  search: "搜索词",
  status: "状态",
  planned_date: "计划日期",
  planned_from: "计划从",
  planned_to: "计划到",
  date: "日期",
  from: "从",
  to: "到",
  mode: "模式",
  task_id: "任务 ID",
  note_id: "笔记 ID",
  revision_id: "版本 ID",
  limit: "数量",
  count: "数量",
  include_trashed: "含回收站",
  max_chars: "最多字符",
  index: "元素编号",
  text: "文本",
  submit: "按回车提交",
  direction: "方向",
  pages: "页数",
};

/** 返回结果里的数组字段 → 「N 个什么」。 */
const ARRAY_UNITS: Array<[string, string]> = [
  ["tasks", "个任务"],
  ["notes", "篇笔记"],
  ["revisions", "个版本"],
  ["linked_notes", "篇关联笔记"],
  ["linked_tasks", "个关联任务"],
  ["completed_tasks", "个已完成"],
  ["due", "件今日待办"],
  ["elements", "个元素"],
];

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function asArray(value: unknown): unknown[] | null {
  return Array.isArray(value) ? value : null;
}

function firstString(rec: Record<string, unknown> | null, keys: string[]): string | null {
  for (const key of keys) {
    const value = rec?.[key];
    if (typeof value === "string" && value.trim() !== "") return value.trim();
  }
  return null;
}

/** 按字符截断，超出部分换成省略号。 */
export function clip(text: string, max: number): string {
  const chars = [...text];
  if (chars.length <= max) return text;
  return `${chars.slice(0, max).join("").trimEnd()}…`;
}

function parseJson(raw: string): unknown {
  try {
    return JSON.parse(raw) as unknown;
  } catch {
    return undefined;
  }
}

function prettyJson(value: unknown): string {
  try {
    return JSON.stringify(value, null, 2) ?? "";
  } catch {
    return String(value);
  }
}

function isUuidLike(text: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(text);
}

/** 结果里的实体标题（任务 / 笔记）；结果里没有标题时为 null。 */
function titleOf(result: Record<string, unknown> | null): string | null {
  if (!result) return null;
  const task = asRecord(result.task);
  const note = asRecord(result.note);
  const owner = task ?? note ?? result;
  const title = typeof owner.title === "string" ? owner.title : null;
  if (title === null) return null;
  const untitled = owner === note || typeof owner.body === "string";
  return title.trim() === "" && untitled ? "未命名笔记" : title.trim() || null;
}

/** 网址去掉协议头，太长时保留头尾。 */
function shortUrl(url: string): string {
  const bare = url.replace(/^[a-z]+:\/\//i, "").replace(/\/$/, "");
  return bare.length > 64 ? `${bare.slice(0, 48)}…${bare.slice(-12)}` : bare;
}

function scrollLabel(direction: unknown): string {
  const word =
    direction === "up" ? "向上" : direction === "down" ? "向下" : direction === "left" ? "向左" : direction === "right" ? "向右" : "";
  return word ? `${word}滚动页面` : "滚动页面";
}

/** 这一步在做什么（动词）。同一个工具按参数说不同的话：set_task_status 说「完成」或「重开」。 */
export function toolLabel(name: string, args?: unknown): string {
  const a = asRecord(args);
  switch (name) {
    case "set_task_status":
      return a?.status === "done" ? "完成任务" : "重开任务";
    case "set_task_date": {
      const date = a?.planned_date;
      return typeof date === "string" && date !== "" ? "安排任务" : "取消安排";
    }
    case "browser_scroll":
      return scrollLabel(a?.direction);
    default:
      return TOOL_LABELS[name] ?? name;
  }
}

/** 作用对象：取最能说明对象的那个参数（标题 / 关键词 / 网址…），参数里只有 ID 时再从结果里找标题。 */
function toolObject(
  name: string,
  args?: unknown,
  result?: unknown,
): { text: string; quote: boolean } | null {
  const a = asRecord(args);
  const r = asRecord(result);
  switch (name) {
    case "web_fetch":
    case "browser_navigate": {
      const url = firstString(a, ["url"]);
      return url ? { text: shortUrl(url), quote: false } : null;
    }
    case "browser_click":
      return typeof a?.index === "number" ? { text: `第 ${a.index} 号元素`, quote: false } : null;
    case "browser_type":
      return textOr(firstString(a, ["text"]), true);
    case "set_task_date": {
      const date = firstString(a, ["planned_date"]);
      return date ? { text: date, quote: false } : null;
    }
    case "get_review":
    case "get_plan": {
      const from = firstString(a, ["from"]);
      const to = firstString(a, ["to"]) ?? firstString(a, ["date"]);
      return from && to ? { text: from === to ? from : `${from} 至 ${to}`, quote: false } : null;
    }
    default:
      break;
  }
  const own = firstString(a, ["title", "query", "search"]);
  if (own) return { text: clip(own, 60), quote: true };
  const fromResult = titleOf(r);
  return fromResult ? { text: clip(fromResult, 60), quote: true } : null;
}

function textOr(text: string | null, quote: boolean): { text: string; quote: boolean } | null {
  return text ? { text: clip(text, 60), quote } : null;
}

/** 失败原因：去掉前缀与尾随的网址，压成一句话。 */
export function shortReason(raw: string): string {
  const text = raw
    .replace(/^失败[:：]\s*/, "")
    .replace(/[a-z]+:\/\/\S+/gi, "")
    .replace(/[:：]\s*$/, "")
    .replace(/\s+/g, " ")
    .trim();
  return clip(text, 60);
}

/** 字数的说法：「3200 字」「1.2 万字」。 */
export function charCount(text: string): string {
  const count = [...text].length;
  return count >= 10_000 ? `${(count / 10_000).toFixed(1)} 万字` : `${count} 字`;
}

/** 网址的主机名（搜索结果每条只露出这一截，完整网址在链接上）。 */
function hostOf(url: string): string {
  return url.replace(/^[a-z]+:\/\//i, "").split("/")[0] ?? "";
}

/** 成功结果的一句话摘要（「5 条结果」「0 个任务」「已关闭」）；说不出有意义的话时为空串。 */
function outcomeOf(result: unknown): string {
  const r = asRecord(result);
  if (!r) return Array.isArray(result) ? `${result.length} 条` : "";
  const results = asArray(r.results);
  if (results) return `${results.length} 条结果`;
  for (const [key, unit] of ARRAY_UNITS) {
    const items = asArray(r[key]);
    if (!items) continue;
    if (items.length === 0 && key.startsWith("linked_")) return `没有${unit.replace(/^[篇个]/, "")}`;
    const total = typeof r.total === "number" ? r.total : items.length;
    return total > items.length ? `${items.length} ${unit}（共 ${total}）` : `${items.length} ${unit}`;
  }
  const text = firstString(r, ["text", "text_excerpt", "body", "content"]);
  if (text) return charCount(text);
  if (r.clicked === true) return "已点击";
  if (r.closed === true) return "已关闭";
  if (r.closed === false) return "没有打开的浏览器";
  if (r.purged === true) return "已删除";
  if (r.removed === true) return "已解除";
  if (r.removed === false) return "没有这条关联";
  if (typeof r.outcome === "string") return r.outcome === "already_linked" ? "本来就已关联" : "已关联";
  const status = VALUE_LABELS.status[String(r.status)];
  if (typeof r.title === "string" && status) return status;
  if (r.mode !== undefined && r.plan !== undefined) return r.mode === "week" ? "一周" : "一天";
  return "";
}

export interface ToolStepView {
  label: string;
  /** 作用对象，已带引号或已截短；说不出对象时为空串 */
  objectText: string;
  /** 右侧的一句话结果；执行中或没有信息时为空串 */
  outcome: string;
  failed: boolean;
}

/** 一步工具调用的三段话：动词、对象、结果。没有明细（升级前的旧记录）时只能给出动词与原有摘要。 */
export function toolStepView(
  name: string,
  detail: AgentToolDetail | null,
  fallbackText = "",
): ToolStepView {
  const label = toolLabel(name, detail?.args);
  if (!detail) {
    const failed = fallbackText.startsWith("失败");
    return { label, objectText: failed ? "" : fallbackText, outcome: failed ? fallbackText : "", failed };
  }
  const object = toolObject(name, detail.args, parseJson(detail.result));
  if (!detail.ok) {
    const reason = shortReason(detail.result);
    return {
      label,
      objectText: object ? quoted(object) : "",
      outcome: reason ? `失败：${reason}` : "失败",
      failed: true,
    };
  }
  return {
    label,
    objectText: object ? quoted(object) : "",
    outcome: outcomeOf(parseJson(detail.result)),
    failed: false,
  };
}

function quoted(object: { text: string; quote: boolean }): string {
  return object.quote ? `「${object.text}」` : object.text;
}

/** 过程线收起时的一句话：一步说清楚「做了什么、对什么」；多步只列动词并计数。 */
export function trailSummary(steps: ToolStepView[]): string {
  if (steps.length === 0) return "处理中";
  const only = steps[0];
  if (steps.length === 1) return only.objectText ? `${only.label} ${only.objectText}` : only.label;
  const counts = new Map<string, number>();
  for (const step of steps) counts.set(step.label, (counts.get(step.label) ?? 0) + 1);
  const parts = [...counts].map(([label, count]) => (count > 1 ? `${label} ×${count}` : label));
  const shown = parts.slice(0, 3).join("、");
  return parts.length > 3 ? `${shown} 等` : shown;
}

// ---------- 明细（展开一步之后看到的） ----------

export interface SearchItem {
  title: string;
  url: string;
  host: string;
  snippet: string;
}

export type ResultView =
  | { kind: "search"; note: string; items: SearchItem[] }
  | { kind: "list"; note: string; items: string[]; more: number }
  | { kind: "text"; note: string; title: string; text: string; truncated: boolean }
  | { kind: "json"; pretty: string };

export interface ParamRow {
  label: string;
  value: string;
  /** 值是 ID 或结构化数据：用等宽字体 */
  mono: boolean;
}

export interface ToolDetailModel {
  failed: boolean;
  reason: string;
  params: ParamRow[];
  result: ResultView;
  rawArgs: string;
  rawResult: string;
}

function noteOf(r: Record<string, unknown>): string {
  return typeof r.note === "string" ? r.note : "";
}

function decodeEntities(text: string): string {
  return text
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&nbsp;/g, " ");
}

function listItem(item: unknown): string | null {
  if (typeof item === "string") return clip(decodeEntities(item).trim(), 120) || null;
  const rec = asRecord(item);
  if (!rec) return String(item);
  const title = firstString(rec, ["title", "name", "created_at"]);
  return title ? clip(decodeEntities(title), 80) : null;
}

const LIST_LIMIT = 12;

function listView(items: unknown[], note: string): ResultView {
  const shown: string[] = [];
  for (const item of items) {
    const line = listItem(item);
    if (line !== null) shown.push(line);
    if (shown.length >= LIST_LIMIT) break;
  }
  return { kind: "list", note, items: shown, more: Math.max(0, items.length - shown.length) };
}

/** 结果被网关截到 8 KiB、JSON 不完整时，把最关键的那个长文本字段尽量抢救出来。 */
function salvageField(raw: string, keys: string[]): string | null {
  for (const key of keys) {
    const match = new RegExp(`"${key}"\\s*:\\s*"((?:[^"\\\\]|\\\\.)*)`).exec(raw);
    if (!match) continue;
    let captured = match[1] ?? "";
    for (let trim = 0; trim <= 6; trim++) {
      try {
        const decoded = JSON.parse(`"${captured}"`) as string;
        if (typeof decoded === "string") return decoded;
      } catch {
        captured = captured.slice(0, -1);
      }
    }
  }
  return null;
}

function textView(text: string, note: string, title: string, truncated: boolean): ResultView {
  return { kind: "text", note, title, text, truncated };
}

function resultViewOf(raw: string): ResultView {
  const value = parseJson(raw);
  if (value === undefined) {
    const salvaged = salvageField(raw, ["text", "text_excerpt", "body"]);
    const salvagedTitle = salvageField(raw, ["title"]);
    return salvaged !== null
      ? textView(salvaged, "", salvagedTitle ?? "", true)
      : { kind: "json", pretty: raw };
  }
  const r = asRecord(value);
  if (!r) return Array.isArray(value) ? listView(value, "") : { kind: "json", pretty: prettyJson(value) };
  const results = asArray(r.results);
  if (results) {
    return {
      kind: "search",
      note: noteOf(r),
      items: results.slice(0, 10).map((item, index) => {
        const rec = asRecord(item) ?? {};
        const title = firstString(rec, ["title"]) ?? `结果 ${index + 1}`;
        return {
          title: clip(decodeEntities(title), 100),
          url: typeof rec.url === "string" ? rec.url : "",
          host: typeof rec.url === "string" ? hostOf(rec.url) : "",
          snippet: clip(decodeEntities(firstString(rec, ["snippet", "excerpt", "description"]) ?? ""), 200),
        };
      }),
    };
  }
  const elements = asArray(r.elements);
  if (elements && elements.length > 0) return listView(elements, noteOf(r));
  const note = asRecord(r.note);
  if (typeof r.text === "string") {
    return textView(r.text, noteOf(r), firstString(r, ["title"]) ?? "", r.truncated === true);
  }
  if (typeof r.text_excerpt === "string") {
    return textView(r.text_excerpt, noteOf(r), firstString(r, ["title"]) ?? "", true);
  }
  if (note && typeof note.body === "string") {
    return textView(note.body, "", titleOf(r) ?? "", false);
  }
  for (const key of ["tasks", "notes", "revisions", "linked_notes", "linked_tasks", "completed_tasks", "due"]) {
    const items = asArray(r[key]);
    if (!items) continue;
    const note = key === "linked_notes" ? "关联的笔记" : key === "linked_tasks" ? "关联的任务" : "";
    return listView(items, note);
  }
  return { kind: "json", pretty: prettyJson(value) };
}

function paramValue(key: string, value: unknown): { value: string; mono: boolean } {
  if (value === null || value === undefined) return { value: "（无）", mono: false };
  if (typeof value === "string") {
    const special = VALUE_LABELS[key]?.[value];
    if (special) return { value: special, mono: false };
    return { value: clip(value, 600), mono: isUuidLike(value) };
  }
  if (typeof value === "boolean") return { value: value ? "是" : "否", mono: false };
  if (typeof value === "number") return { value: String(value), mono: false };
  return { value: prettyJson(value), mono: true };
}

/** 展开一步后的明细：参数翻成「字段名 + 值」，结果按形状排成列表 / 正文 / 原始数据。 */
export function toolDetailModel(detail: AgentToolDetail): ToolDetailModel {
  const args = asRecord(detail.args) ?? {};
  const params: ParamRow[] = Object.entries(args).map(([key, value]) => ({
    label: PARAM_LABELS[key] ?? key,
    ...paramValue(key, value),
  }));
  const parsed = parseJson(detail.result);
  const rawResult = parsed === undefined ? detail.result : prettyJson(parsed);
  const rawArgs = prettyJson(detail.args);
  if (!detail.ok) {
    return {
      failed: true,
      reason: detail.result.replace(/^失败[:：]\s*/, "").trim(),
      params,
      result: { kind: "json", pretty: "" },
      rawArgs,
      rawResult,
    };
  }
  return { failed: false, reason: "", params, result: resultViewOf(detail.result), rawArgs, rawResult };
}

/** 链接才交给系统浏览器打开（命令侧也只放行网页协议）。 */
export function isWebUrl(url: string): boolean {
  return /^https?:\/\//i.test(url);
}
