// 命令面板（技术方案 §26.1；ui-design v0.3 S20.1）：Ctrl+K 打开；输入即过滤命令，并同时搜索任务与笔记。
// 与快捷键速查同一个自顶滑下的面板；面板开着时全局按键分发不工作（globalKeys.ts），按键都由这里的输入框接管。
// 选中之后做什么由 App 决定（onPick）：先收起面板，再执行命令 / 打开任务或笔记。

import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { NoteSearchScheduler } from "../notes/searchScheduler.ts";
import { isImeComposing } from "../shared/dom.ts";
import { Icon } from "../shared/icons.tsx";
import * as ipc from "../shared/ipc.ts";
import type { TrayMenuKey } from "../tray/trayMenuRows.ts";
import {
  buildPaletteItems,
  groupLabel,
  movePaletteSelection,
  rankCommands,
  type PaletteCommand,
  type PaletteItem,
  type PaletteKind,
  type PaletteNote,
  type PaletteTask,
} from "./paletteLogic.ts";

const LIST_ID = "palette-list";
const NAV_KEYS: readonly TrayMenuKey[] = ["ArrowDown", "ArrowUp", "Home", "End"];
const KIND_ICON: Record<PaletteKind, string> = { command: "keyboard", task: "tasks", note: "notes" };

interface PaletteGroup {
  kind: PaletteKind;
  label: string;
  /** 第一项在完整列表里的下标 */
  start: number;
  items: PaletteItem[];
}

/** 把「命令 → 任务 → 笔记」的平铺列表按种类分组（同类连续出现时归为一组）。 */
function groupItems(items: PaletteItem[]): PaletteGroup[] {
  const groups: PaletteGroup[] = [];
  items.forEach((item, index) => {
    const last = groups[groups.length - 1];
    if (last && last.kind === item.kind) {
      last.items.push(item);
    } else {
      groups.push({ kind: item.kind, label: groupLabel(item.kind), start: index, items: [item] });
    }
  });
  return groups;
}

export function CommandPalette({
  commands,
  onPick,
  onClose,
}: {
  commands: readonly PaletteCommand[];
  /** 选中一项：App 先收起面板再执行 */
  onPick: (item: PaletteItem) => void;
  /** 收起面板；`restoreFocus` 为真时把焦点还给打开它的入口（Esc、点遮罩、再按 Ctrl+K），Tab 离开时不还 */
  onClose: (restoreFocus: boolean) => void;
}) {
  const [query, setQuery] = useState("");
  const [tasks, setTasks] = useState<PaletteTask[]>([]);
  const [notes, setNotes] = useState<PaletteNote[]>([]);
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  // 搜索序号：只采纳最新一次查询的结果（与笔记页搜索同一个做法）。
  const seqRef = useRef(0);
  // 搜索调度：与笔记页搜索同一个调度器（150 ms 尾沿防抖、单在途）。
  const [scheduler] = useState(
    () =>
      new NoteSearchScheduler(async (text) => {
        const seq = ++seqRef.current;
        let nextTasks: PaletteTask[] = [];
        let nextNotes: PaletteNote[] = [];
        if (text !== "") {
          try {
            // 口径在 Rust 侧：任务走 view_tasks（标题或描述），笔记走 note_search（标题或正文）。
            const [taskView, noteHits] = await Promise.all([
              ipc.viewTasks({ status: "all", unscheduled: false, search: text }),
              ipc.noteSearch(text),
            ]);
            nextTasks = taskView.rows.map((row) => ({ id: row.id, title: row.title }));
            nextNotes = noteHits.map((hit) => ({
              id: hit.note.id,
              title: hit.note.title,
              snippet: hit.snippet,
            }));
          } catch (e) {
            // 搜索失败不影响命令：命令照样可用，任务与笔记这一轮为空。
            void ipc
              .clientLog("error", `命令面板搜索失败：${e instanceof Error ? e.message : String(e)}`)
              .catch(() => {});
          }
        }
        if (seq !== seqRef.current) return;
        setTasks(nextTasks);
        setNotes(nextNotes);
      }),
  );

  useEffect(() => {
    inputRef.current?.focus();
    return () => {
      scheduler.cancel();
      seqRef.current++;
    };
  }, [scheduler]);

  const trimmed = query.trim();
  const items = useMemo(
    () => buildPaletteItems(rankCommands(trimmed, commands), tasks, notes),
    [trimmed, commands, tasks, notes],
  );
  const groups = useMemo(() => groupItems(items), [items]);
  const activeIndex = items.length === 0 ? 0 : Math.min(active, items.length - 1);

  // 高亮行始终在可视范围内。
  useEffect(() => {
    document.getElementById(`${LIST_ID}-${activeIndex}`)?.scrollIntoView({ block: "nearest" });
  }, [activeIndex, items]);

  const onInput = (e: ChangeEvent<HTMLInputElement>): void => {
    const value = e.target.value;
    setQuery(value);
    setActive(0);
    scheduler.schedule(value.trim());
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>): void => {
    if (isImeComposing(e)) return;
    if (e.key === "Escape") {
      e.preventDefault();
      onClose(true);
      return;
    }
    // 再按一次 Ctrl+K 收起（切换）。
    if (
      (e.ctrlKey || e.metaKey) &&
      !e.shiftKey &&
      !e.altKey &&
      e.key.length === 1 &&
      e.key.toLowerCase() === "k"
    ) {
      e.preventDefault();
      onClose(true);
      return;
    }
    if (e.key === "Tab") {
      // 不拦：焦点自然移到别处，面板收起且不抢回焦点。
      onClose(false);
      return;
    }
    if ((NAV_KEYS as readonly string[]).includes(e.key)) {
      e.preventDefault();
      setActive(movePaletteSelection(activeIndex, items.length, e.key as TrayMenuKey));
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      const item = items[activeIndex];
      if (item) onPick(item);
    }
  };

  // 用鼠标点选项时不让焦点离开输入框（面板收起由 App 负责）。
  const keepFocus = (e: MouseEvent): void => {
    e.preventDefault();
  };

  return (
    <div className="palette-host">
      <div className="scrim palette-scrim" onClick={() => onClose(true)} />
      {/* 面板里处理过的按键不冒泡到全局分发（与速查面板同一个做法）。必须在面板关掉之后再拦：
          面板输入框处理「再按一次 Ctrl+K 收起」时，React 会先同步渲染完（paletteOpen 变回 false），
          同一个按键事件若继续冒泡到 document，会被全局分发当成「打开面板」——面板关了又立刻打开，
          看起来就是 Ctrl+K 关不掉。Esc 不是全局快捷键，所以只有 Ctrl+K 会这样。 */}
      <div
        className="palette-panel"
        role="dialog"
        aria-modal="true"
        aria-label="命令面板"
        onKeyDown={(e) => e.stopPropagation()}
      >
        <div className="palette-search">
          <Icon name="search" small />
          <input
            ref={inputRef}
            className="palette-input"
            role="combobox"
            aria-expanded="true"
            aria-controls={LIST_ID}
            aria-autocomplete="list"
            aria-label="输入命令，或搜索任务与笔记"
            aria-activedescendant={items.length > 0 ? `${LIST_ID}-${activeIndex}` : undefined}
            placeholder="输入命令，或搜索任务与笔记…"
            autoComplete="off"
            spellCheck={false}
            value={query}
            onChange={onInput}
            onKeyDown={onKeyDown}
          />
        </div>
        <div className="palette-list" id={LIST_ID} role="listbox" aria-label="结果">
          {items.length === 0 ? (
            <p className="palette-empty">没有匹配的命令、任务或笔记</p>
          ) : (
            groups.map((group) => (
              <div key={group.kind}>
                <div className="palette-group" aria-hidden="true">
                  {group.label}
                </div>
                {group.items.map((item, offset) => {
                  const index = group.start + offset;
                  const selected = index === activeIndex;
                  return (
                    <button
                      key={`${item.kind}:${item.id}`}
                      type="button"
                      role="option"
                      tabIndex={-1}
                      id={`${LIST_ID}-${index}`}
                      aria-selected={selected}
                      data-kind={item.kind}
                      data-id={item.id}
                      className={selected ? "palette-item is-active" : "palette-item"}
                      onMouseDown={keepFocus}
                      onMouseEnter={() => setActive(index)}
                      onClick={() => onPick(item)}
                    >
                      <Icon name={KIND_ICON[item.kind]} small />
                      <span className="palette-item-label">{item.label}</span>
                      {item.hint === null ? null : <span className="palette-item-hint">{item.hint}</span>}
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>
        <p className="palette-foot" aria-hidden="true">
          ↑ ↓ 选择 · Enter 打开 · Esc 关闭
        </p>
      </div>
    </div>
  );
}
