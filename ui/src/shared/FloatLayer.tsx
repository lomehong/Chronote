// 弹出层（菜单 / 日历 / 新建任务表单 / 安排已有任务选择器 / 关联已有对象选择器 / 新建关联任务弹层；
// 从触发点展开；ui-design v0.3 §7.3、§7.4、§7.8、§9）。
// 定位：贴着触发元素下方 4px，放不下翻到上方；transform-origin 指向触发点（@starting-style 缩放展开）。
// 键盘：Esc 收起与方向键移动由 App 的全局键盘处理；表单自己处理 Enter 提交与 Tab 表单内循环。

import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import type { TaskRow } from "./contract.ts";
import { isImeComposing, setCaretEnd } from "./dom.ts";
import { dateFilterLabel, NO_DATE_FILTER, type NoteDateFilter, type NoteDateKind } from "../notes/noteFilter.ts";
import { fmtMDW, isoOf, parseIsoDate, relDay } from "./format.ts";
import { Icon } from "./icons.tsx";
import { computeMenuPlacement } from "./menuPlacement.ts";

export interface MenuItem {
  label: string;
  action: string;
  disabled?: boolean;
  danger?: boolean;
  separatorBefore?: boolean;
  /** 行首图标（Icon 名）：菜单里只要有一项带图标，各行就都留出图标位对齐 */
  icon?: string;
  /** 行右侧的说明文字（时间、计数） */
  meta?: string;
}

export interface MenuPoint {
  x: number;
  y: number;
}

export interface MenuFloat {
  kind: "menu";
  anchor: HTMLElement;
  /** 鼠标右键时按指针位置展开；键盘 / more 按钮仍按触发元素展开。 */
  point?: MenuPoint;
  /** 无障碍名称；缺省「任务操作」 */
  label?: string;
  items: MenuItem[];
  onSelect: (action: string) => void;
  onClose: (restoreFocus: boolean) => void;
}

export interface CalendarFloat {
  kind: "calendar";
  anchor: HTMLElement;
  selected: string | null;
  today: string;
  onPick: (iso: string) => void;
  onClose: (restoreFocus: boolean) => void;
}

/** 笔记列表的日期筛选（§33）：任意时间 / 本年 / 去年 / 自定义区间 + 按更新时间 / 创建时间（纯客户端过滤）。 */
export interface NoteDateFloat {
  kind: "noteDate";
  anchor: HTMLElement;
  today: string;
  filter: NoteDateFilter;
  onApply: (filter: NoteDateFilter) => void;
  onClose: (restoreFocus: boolean) => void;
}

/** 计划格「+」的新建任务表单（日期钉在格子上；草稿由 App 持有以便校验失败保留输入）。 */
export interface NewTaskFloat {
  kind: "newTask";
  anchor: HTMLElement;
  date: string;
  text: string;
  error: string;
  onText: (text: string) => void;
  /** 提交创建；父级负责关闭浮层或把校验错误写回 error */
  onSubmit: () => Promise<void>;
  onClose: (restoreFocus: boolean) => void;
}

/** 安排已有任务选择器：候选来自后端投影（未安排且未完成），查询变化时重新请求。 */
export interface ScheduleFloat {
  kind: "schedule";
  anchor: HTMLElement;
  /** 目标日期 YYYY-MM-DD（从工具栏打开默认为今天，从某一天打开为该日） */
  target: string;
  /** 目标日期固定（从某一天进入）：显示纯文本；否则显示可点开日历的日期胶囊 */
  targetFixed: boolean;
  today: string;
  query: string;
  /** null = 首次加载中 */
  rows: TaskRow[] | null;
  onQueryChange: (query: string) => void;
  onPick: (row: TaskRow) => void;
  onChangeTarget: (chip: HTMLElement) => void;
  onClose: (restoreFocus: boolean) => void;
}

/** 关联选择器的一行候选（已关联的只展示「已关联」，不可再选——7.4-2、5.3-4）。 */
export interface LinkCandidate {
  id: string;
  title: string;
  meta: string;
  linked: boolean;
}

/** 关联已有对象选择器（任务侧选笔记 / 笔记侧选任务）：360 宽，搜索 + 34 高候选行 +「新建…」。 */
export interface LinkPickerFloat {
  kind: "linkPicker";
  anchor: HTMLElement;
  /** 要找的对象类型：从任务详情打开 → "note"；从笔记关联条打开 → "task" */
  pick: "note" | "task";
  /** 拥有方 id（pick = "note" → taskId；pick = "task" → noteId） */
  ownerId: string;
  query: string;
  /** null = 加载中 */
  rows: LinkCandidate[] | null;
  onQueryChange: (query: string) => void;
  onPick: (candidate: LinkCandidate) => void;
  /** 「新建笔记… / 新建任务…」 */
  onNew: () => void;
  onClose: (restoreFocus: boolean) => void;
}

/** 新建关联任务弹层（300 宽；从笔记关联条打开；日期可选，默认未安排——7.3）。 */
export interface LinkedTaskFloat {
  kind: "linkedTask";
  anchor: HTMLElement;
  noteId: string;
  today: string;
  text: string;
  /** 计划日期 YYYY-MM-DD；null = 未安排 */
  date: string | null;
  error: string;
  /** date = 弹层内展开日历选择计划日期 */
  mode: "form" | "date";
  onText: (text: string) => void;
  onOpenDate: () => void;
  onPickDate: (iso: string) => void;
  onSubmit: () => Promise<void>;
  onClose: (restoreFocus: boolean) => void;
}

/** 笔记本 / 标签选择器的一行候选（§31）：picked = 已落在当前对象上（选中态，可再点切换）。 */
export interface StructureCandidate {
  id: string;
  title: string;
  meta: string;
  picked: boolean;
}

/** 笔记本 / 标签选择器（§31）：搜索 + 候选行 + 就地新建（名字取当前搜索词），照关联选择器。 */
export interface StructurePickerFloat {
  kind: "structurePicker";
  anchor: HTMLElement;
  /** 目标类型：笔记本 / 标签（只影响文案） */
  pick: "notebook" | "tag";
  query: string;
  /** null = 加载中 */
  rows: StructureCandidate[] | null;
  onQueryChange: (query: string) => void;
  onPick: (candidate: StructureCandidate) => void;
  /** 「新建」：搜索词非空时以它为名字，否则调用方展开自己的命名方式 */
  onNew: (name: string) => void;
  onClose: (restoreFocus: boolean) => void;
}

export type FloatState = MenuFloat | CalendarFloat | NoteDateFloat | NewTaskFloat | ScheduleFloat | LinkPickerFloat | LinkedTaskFloat | StructurePickerFloat;

export function FloatLayer({ float }: { float: FloatState }) {
  const elRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = elRef.current;
    if (!el) return;
    const place = () => {
      const anchor = float.anchor;
      if (!anchor.isConnected) return;
      const point = float.kind === "menu" ? float.point : undefined;
      const r = point
        ? { left: point.x, right: point.x, top: point.y, bottom: point.y, width: 0, height: 0 }
        : anchor.getBoundingClientRect();
      const placement = computeMenuPlacement(
        r,
        point,
        el.offsetWidth,
        el.offsetHeight,
        window.innerWidth,
        window.innerHeight,
      );
      el.style.left = `${placement.left}px`;
      el.style.top = `${placement.top}px`;
      el.style.transformOrigin = `${placement.originX}px ${placement.originY}`;
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [float]);

  let body;
  if (float.kind === "menu") body = <MenuBody elRef={elRef} float={float} />;
  else if (float.kind === "calendar") body = <CalendarBody elRef={elRef} float={float} />;
  else if (float.kind === "noteDate") body = <NoteDateBody elRef={elRef} float={float} />;
  else if (float.kind === "newTask") body = <NewTaskPopBody elRef={elRef} float={float} />;
  else if (float.kind === "schedule") body = <ScheduleBody elRef={elRef} float={float} />;
  else if (float.kind === "linkPicker") body = <LinkPickerBody elRef={elRef} float={float} />;
  else if (float.kind === "structurePicker") body = <StructurePickerBody elRef={elRef} float={float} />;
  else body = <LinkedTaskBody elRef={elRef} float={float} />;

  return (
    <>
      <div
        className="catch"
        onClick={() => float.onClose(true)}
        onContextMenu={(event) => {
          event.preventDefault();
          float.onClose(true);
        }}
      />
      {body}
    </>
  );
}

function MenuBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: MenuFloat;
}) {
  useEffect(() => {
    const box = elRef.current;
    if (!box) return;
    box.querySelector<HTMLElement>('.menu-item:not([aria-disabled="true"])')?.focus();
  }, [float, elRef]);

  const hasIcons = float.items.some((item) => item.icon !== undefined);
  return (
    <div
      ref={elRef}
      className="float menu"
      role="menu"
      aria-label={float.label ?? "任务操作"}
      onContextMenu={(event) => event.preventDefault()}
    >
      {float.items.map((item) => (
        <MenuRow key={item.action} item={item} hasIcons={hasIcons} onSelect={float.onSelect} />
      ))}
    </div>
  );
}

function MenuRow({
  item,
  hasIcons,
  onSelect,
}: {
  item: MenuItem;
  hasIcons: boolean;
  onSelect: (action: string) => void;
}) {
  const button = (
    <button
      type="button"
      role="menuitem"
      className={item.danger ? "menu-item is-danger" : "menu-item"}
      aria-disabled={item.disabled ? "true" : undefined}
      data-menu-action={item.action}
      onClick={() => {
        if (!item.disabled) onSelect(item.action);
      }}
    >
      {hasIcons ? <span className="menu-ico">{item.icon ? <Icon name={item.icon} small /> : null}</span> : null}
      <span className="menu-label">{item.label}</span>
      {item.meta ? <span className="menu-meta num">{item.meta}</span> : null}
    </button>
  );
  if (item.separatorBefore) {
    return (
      <>
        <div className="menu-sep" />
        {button}
      </>
    );
  }
  return button;
}

const WEEK_HEADERS = ["一", "二", "三", "四", "五", "六", "日"] as const;

/** 月历面板（普通日历弹层与新建关联任务弹层的日期模式共用）。 */
function CalendarPanel({
  selected,
  today,
  onPick,
}: {
  selected: string | null;
  today: string;
  onPick: (iso: string) => void;
}) {
  const [view, setView] = useState(() => {
    const base = parseIsoDate(selected ?? today);
    return { y: base.getFullYear(), m: base.getMonth() };
  });

  const first = new Date(view.y, view.m, 1);
  const lead = (first.getDay() + 6) % 7; // 周一为第一列
  const days = new Date(view.y, view.m + 1, 0).getDate();
  const cells: Array<{ iso: string; day: number } | null> = [];
  for (let i = 0; i < lead; i++) cells.push(null);
  for (let d = 1; d <= days; d++) cells.push({ iso: isoOf(new Date(view.y, view.m, d)), day: d });

  const shiftMonth = (delta: number) => {
    setView((v) => {
      const next = new Date(v.y, v.m + delta, 1);
      return { y: next.getFullYear(), m: next.getMonth() };
    });
  };

  return (
    <>
      <div className="cal-head">
        <button type="button" className="ibtn" aria-label="上个月" onClick={() => shiftMonth(-1)}>
          <Icon name="chevron-left" />
        </button>
        <span className="cal-title">
          {view.y} 年 {view.m + 1} 月
        </span>
        <button type="button" className="ibtn" aria-label="下个月" onClick={() => shiftMonth(1)}>
          <Icon name="chevron-right" />
        </button>
      </div>
      <div className="cal-grid">
        {WEEK_HEADERS.map((w) => (
          <span key={w} className="cal-wd">
            {w}
          </span>
        ))}
        {cells.map((cell, index) =>
          cell ? (
            <button
              key={cell.iso}
              type="button"
              className={cell.iso === today ? "cal-day is-today" : "cal-day"}
              data-date={cell.iso}
              aria-selected={cell.iso === selected}
              aria-label={fmtMDW(cell.iso)}
              onClick={() => onPick(cell.iso)}
            >
              {cell.day}
            </button>
          ) : (
            <span key={`blank-${index}`} />
          ),
        )}
      </div>
      <div className="cal-foot">
        <button type="button" className="btn btn--plain btn--sm" onClick={() => onPick(today)}>
          今天
        </button>
      </div>
    </>
  );
}

function CalendarBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: CalendarFloat;
}) {
  useEffect(() => {
    const box = elRef.current;
    if (!box) return;
    const target =
      box.querySelector<HTMLElement>('.cal-day[aria-selected="true"]') ??
      box.querySelector<HTMLElement>(".cal-day.is-today") ??
      box.querySelector<HTMLElement>(".cal-day");
    target?.focus();
  }, [float, elRef]);

  return (
    <div ref={elRef} className="float cal" role="dialog" aria-label="选择日期">
      <CalendarPanel selected={float.selected} today={float.today} onPick={float.onPick} />
    </div>
  );
}

const NOTE_DATE_KINDS: readonly { kind: NoteDateKind; label: string }[] = [
  { kind: "any", label: "任意时间" },
  { kind: "thisYear", label: "本年" },
  { kind: "lastYear", label: "去年" },
  { kind: "custom", label: "自定义区间" },
];

/** 笔记日期筛选面板（§33）：维度（更新 / 创建）× 范围（任意 / 本年 / 去年 / 自定义）。 */
function NoteDateBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: NoteDateFloat;
}) {
  const [draft, setDraft] = useState<NoteDateFilter>(float.filter);
  const [error, setError] = useState("");
  const custom = draft.kind === "custom";
  const invalidCustom = custom && draft.from !== "" && draft.to !== "" && draft.from > draft.to;
  const summary = dateFilterLabel(draft, float.today);

  useEffect(() => {
    elRef.current?.querySelector<HTMLElement>(".note-date-kind .chip.is-on")?.focus();
  }, [elRef]);

  const apply = (): void => {
    if (invalidCustom) {
      setError("起始日期不能晚于结束日期。");
      return;
    }
    setError("");
    float.onApply(draft.kind === "custom" ? draft : { ...draft, from: "", to: "" });
    float.onClose(true);
  };

  return (
    <div ref={elRef} className="float note-date-pop" role="dialog" aria-label="按日期筛选笔记">
      <div className="note-date-head">
        <span className="note-date-title">按日期筛选</span>
        <span className="note-date-summary" data-date-summary>{summary}</span>
      </div>
      <div className="note-date-row note-date-field" role="group" aria-label="按哪个时间">
        <button
          type="button"
          className={draft.field === "updated" ? "chip is-on" : "chip"}
          data-date-field="updated"
          aria-pressed={draft.field === "updated"}
          onClick={() => setDraft((d) => ({ ...d, field: "updated" }))}
        >
          更新时间
        </button>
        <button
          type="button"
          className={draft.field === "created" ? "chip is-on" : "chip"}
          data-date-field="created"
          aria-pressed={draft.field === "created"}
          onClick={() => setDraft((d) => ({ ...d, field: "created" }))}
        >
          创建时间
        </button>
      </div>
      <div className="note-date-row note-date-kind" role="group" aria-label="时间范围">
        {NOTE_DATE_KINDS.map((entry) => (
          <button
            key={entry.kind}
            type="button"
            className={draft.kind === entry.kind ? "chip is-on" : "chip"}
            data-date-kind={entry.kind}
            aria-pressed={draft.kind === entry.kind}
            onClick={() => {
              setDraft((d) => ({ ...d, kind: entry.kind }));
              setError("");
            }}
          >
            {entry.label}
          </button>
        ))}
      </div>
      {custom ? (
        <div className="note-date-custom">
          <label className="note-date-input">
            <span>从</span>
            <input
              id="note-date-from"
              type="date"
              value={draft.from}
              max={draft.to || undefined}
              onChange={(e) => {
                setDraft((d) => ({ ...d, from: e.target.value }));
                setError("");
              }}
            />
          </label>
          <label className="note-date-input">
            <span>到</span>
            <input
              id="note-date-to"
              type="date"
              value={draft.to}
              min={draft.from || undefined}
              onChange={(e) => {
                setDraft((d) => ({ ...d, to: e.target.value }));
                setError("");
              }}
            />
          </label>
        </div>
      ) : null}
      {error ? (
        <p className="note-date-error" role="alert">
          {error}
        </p>
      ) : null}
      <div className="note-date-foot">
        <button
          type="button"
          className="btn btn--plain btn--sm"
          data-action="date-reset"
          onClick={() => {
            float.onApply(NO_DATE_FILTER);
            float.onClose(true);
          }}
        >
          清除筛选
        </button>
        <span className="spacer" />
        <button type="button" className="btn btn--primary btn--sm" data-action="date-apply" onClick={apply}>
          应用
        </button>
      </div>
    </div>
  );
}

/** 表单内 Tab 循环：焦点不落到遮罩后的页面（输入框 ↔ 取消 ↔ 创建）。 */
function trapTab(elRef: RefObject<HTMLDivElement | null>, e: KeyboardEvent<HTMLDivElement>): void {
  if (e.key !== "Tab") return;
  const box = elRef.current;
  if (!box) return;
  const items = Array.from(box.querySelectorAll<HTMLElement>("input, button")).filter(
    (x) => !x.hasAttribute("disabled"),
  );
  if (items.length === 0) return;
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement;
  if (e.shiftKey && (active === first || !box.contains(active))) {
    e.preventDefault();
    last?.focus();
  } else if (!e.shiftKey && (active === last || !box.contains(active))) {
    e.preventDefault();
    first?.focus();
  }
}

/** 弹出表单（新建任务 / 新建关联任务）的提交按钮忙碌态。 */
function usePopSubmit(onSubmit: () => Promise<void>) {
  const busyRef = useRef(false);
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    try {
      await onSubmit();
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  };
  return { busy, submit };
}

function NewTaskPopBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: NewTaskFloat;
}) {
  const inputRef = useRef<HTMLInputElement>(null);
  const { busy, submit } = usePopSubmit(float.onSubmit);

  useEffect(() => {
    const el = inputRef.current;
    if (!el) return;
    el.focus();
    setCaretEnd(el);
  }, []);

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (isImeComposing(e)) return;
    if (e.key === "Enter") {
      e.preventDefault();
      void submit();
    }
  };

  return (
    <div
      ref={elRef}
      className="float pop-form"
      role="dialog"
      aria-label={`新建任务 · ${fmtMDW(float.date)}`}
      onKeyDown={(e) => trapTab(elRef, e)}
    >
      <div className="pop-title">新建任务 · {fmtMDW(float.date)}</div>
      <input
        ref={inputRef}
        id="pop-title"
        className={float.error ? "field is-invalid" : "field"}
        placeholder="要做什么？"
        aria-label="任务标题"
        autoComplete="off"
        aria-invalid={float.error ? true : undefined}
        aria-describedby="pop-err"
        value={float.text}
        onChange={(e) => float.onText(e.target.value)}
        onKeyDown={onKeyDown}
      />
      <p className="qa-err" id="pop-err" role="alert" hidden={!float.error}>
        {float.error}
      </p>
      <div className="pop-foot">
        <button type="button" className="btn btn--sm" data-action="pop-cancel" onClick={() => float.onClose(true)}>
          取消
        </button>
        <button
          type="button"
          className="btn btn--primary btn--sm"
          data-action="pop-create"
          disabled={busy}
          onClick={() => void submit()}
        >
          创建
        </button>
      </div>
    </div>
  );
}

function LinkedTaskBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: LinkedTaskFloat;
}) {
  const inputRef = useRef<HTMLInputElement>(null);
  const { busy, submit } = usePopSubmit(float.onSubmit);
  const dateMode = float.mode === "date";

  useEffect(() => {
    if (dateMode) {
      const box = elRef.current;
      const target =
        box?.querySelector<HTMLElement>('.cal-day[aria-selected="true"]') ??
        box?.querySelector<HTMLElement>(".cal-day.is-today") ??
        box?.querySelector<HTMLElement>(".cal-day");
      target?.focus();
      return;
    }
    const el = inputRef.current;
    if (!el) return;
    el.focus();
    setCaretEnd(el);
    // 只在形态切换（表单 ↔ 日历）时移动焦点；输入文字时不打断光标。
  }, [dateMode, elRef]);

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (isImeComposing(e)) return;
    if (e.key === "Enter") {
      e.preventDefault();
      void submit();
    }
  };

  if (dateMode) {
    return (
      <div ref={elRef} className="float cal" role="dialog" aria-label="选择计划日期">
        <CalendarPanel selected={float.date} today={float.today} onPick={float.onPickDate} />
      </div>
    );
  }

  return (
    <div
      ref={elRef}
      className="float pop-form"
      role="dialog"
      aria-label="新建关联任务"
      onKeyDown={(e) => trapTab(elRef, e)}
    >
      <div className="pop-title">新建关联任务</div>
      <input
        ref={inputRef}
        id="pop-title"
        className={float.error ? "field is-invalid" : "field"}
        placeholder="要做什么？"
        aria-label="任务标题"
        autoComplete="off"
        aria-invalid={float.error ? true : undefined}
        aria-describedby="pop-err"
        value={float.text}
        onChange={(e) => float.onText(e.target.value)}
        onKeyDown={onKeyDown}
      />
      <p className="qa-err" id="pop-err" role="alert" hidden={!float.error}>
        {float.error}
      </p>
      <button
        type="button"
        className="chip pop-date-chip"
        data-action="pop-date"
        aria-label={`选择计划日期（当前 ${float.date ? relDay(float.date, float.today) : "未安排"}）`}
        onClick={float.onOpenDate}
      >
        {`计划日期：${float.date ? relDay(float.date, float.today) : "未安排"}`}
      </button>
      <div className="pop-foot">
        <button type="button" className="btn btn--sm" data-action="pop-cancel" onClick={() => float.onClose(true)}>
          取消
        </button>
        <button
          type="button"
          className="btn btn--primary btn--sm"
          data-action="pop-create"
          disabled={busy}
          onClick={() => void submit()}
        >
          创建
        </button>
      </div>
    </div>
  );
}

function ScheduleBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: ScheduleFloat;
}) {
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const q = float.query.trim();

  return (
    <div ref={elRef} className="float picker" role="dialog" aria-label="安排已有任务">
      <div className="pop-title">安排已有任务</div>
      <div className="picker-target">
        <span>安排到</span>
        {float.targetFixed ? (
          <strong>{fmtMDW(float.target)}</strong>
        ) : (
          <button
            type="button"
            className="chip"
            data-action="sched-date"
            aria-label={`更改目标日期（当前 ${fmtMDW(float.target)}）`}
            onClick={(e) => float.onChangeTarget(e.currentTarget)}
          >
            {fmtMDW(float.target)}
            <Icon name="chevron-down" small />
          </button>
        )}
      </div>
      <div className="search">
        <Icon name="search" />
        <input
          ref={inputRef}
          id="sched-q"
          placeholder="搜索任务标题与描述"
          aria-label="搜索任务标题与描述"
          autoComplete="off"
          value={float.query}
          onChange={(e) => float.onQueryChange(e.target.value)}
        />
      </div>
      <div className="picker-list" id="sched-list" role="list" aria-label="未安排且未完成的任务">
        {float.rows === null ? null : float.rows.length === 0 ? (
          <div className="picker-empty">
            {q ? (
              <>
                <span>没有找到匹配「{q}」的任务。</span>
                <br />
                <button
                  type="button"
                  className="btn btn--plain btn--sm"
                  data-action="sched-clear"
                  onClick={() => float.onQueryChange("")}
                >
                  清空搜索
                </button>
              </>
            ) : (
              "没有未安排的未完成任务。"
            )}
          </div>
        ) : (
          float.rows.map((row) => (
            <button
              key={row.id}
              type="button"
              className="picker-item"
              data-pick-id={row.id}
              onClick={() => float.onPick(row)}
            >
              <span className="picker-title">{row.title}</span>
              <span className="picker-meta">未安排</span>
            </button>
          ))
        )}
      </div>
      <div className="pop-foot">
        <span className="spacer" />
        <button type="button" className="btn btn--sm" data-action="sched-close" onClick={() => float.onClose(true)}>
          关闭
        </button>
      </div>
    </div>
  );
}

function StructurePickerBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: StructurePickerFloat;
}) {
  const inputRef = useRef<HTMLInputElement>(null);
  const what = float.pick === "notebook" ? "笔记本" : "标签";
  const q = float.query.trim();

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  return (
    <div ref={elRef} className="float picker" role="dialog" aria-label={`选择${what}`}>
      <div className="pop-title">{`选择${what}`}</div>
      <div className="search">
        <Icon name="search" />
        <input
          ref={inputRef}
          id="structure-picker-q"
          placeholder={`搜索${what}`}
          aria-label={`搜索${what}`}
          autoComplete="off"
          value={float.query}
          onChange={(e) => float.onQueryChange(e.target.value)}
          onKeyDown={(e) => {
            // Enter：有精确匹配选它；否则就地新建（名字 = 搜索词）
            if (e.key !== "Enter" || isImeComposing(e)) return;
            e.preventDefault();
            const exact = (float.rows ?? []).find((row) => row.title === q);
            if (exact) float.onPick(exact);
            else if (q) float.onNew(q);
          }}
        />
      </div>
      <div className="picker-list" id="structure-picker-list" role="list" aria-label={`可选择的${what}`}>
        {float.rows === null ? null : float.rows.length === 0 ? (
          <div className="picker-empty">{q ? `没有找到「${q}」。` : `还没有${what}。`}</div>
        ) : (
          float.rows.map((row) => (
            <button
              key={row.id}
              type="button"
              className={row.picked ? "picker-item is-linked" : "picker-item"}
              data-action="pick-structure"
              data-id={row.id}
              onClick={() => float.onPick(row)}
            >
              <span className="picker-title">{row.title}</span>
              <span className="picker-meta">{row.meta}</span>
              {row.picked ? <span className="tag tag--blue">当前</span> : null}
            </button>
          ))
        )}
      </div>
      <div className="pop-foot">
        <button
          type="button"
          className="btn btn--plain btn--sm"
          data-action="structure-new"
          onClick={() => float.onNew(q)}
        >
          {q ? `新建「${q}」` : `新建${what}…`}
        </button>
        <span className="spacer" />
        <button type="button" className="btn btn--sm" data-action="float-x" onClick={() => float.onClose(true)}>
          关闭
        </button>
      </div>
    </div>
  );
}

function LinkPickerBody({
  elRef,
  float,
}: {
  elRef: RefObject<HTMLDivElement | null>;
  float: LinkPickerFloat;
}) {
  const inputRef = useRef<HTMLInputElement>(null);
  const what = float.pick === "note" ? "笔记" : "任务";
  const q = float.query.trim();

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  return (
    <div ref={elRef} className="float picker" role="dialog" aria-label={`关联已有${what}`}>
      <div className="pop-title">关联已有{what}</div>
      <div className="search">
        <Icon name="search" />
        <input
          ref={inputRef}
          id="picker-q"
          placeholder={`搜索${what}标题`}
          aria-label={`搜索${what}标题`}
          autoComplete="off"
          value={float.query}
          onChange={(e) => float.onQueryChange(e.target.value)}
        />
      </div>
      <div className="picker-list" id="picker-list" role="list" aria-label={`可关联的${what}`}>
        {float.rows === null ? null : float.rows.length === 0 ? (
          <div className="picker-empty">
            {q ? (
              <>
                <span>没有找到匹配「{q}」的{what}。</span>
                <br />
                <button
                  type="button"
                  className="btn btn--plain btn--sm"
                  data-action="picker-clear"
                  onClick={() => float.onQueryChange("")}
                >
                  清空搜索
                </button>
              </>
            ) : (
              `还没有可关联的${what}。`
            )}
          </div>
        ) : (
          float.rows.map((row) =>
            row.linked ? (
              <div
                key={row.id}
                className="picker-item is-linked"
                data-id={row.id}
                aria-disabled="true"
              >
                <span className="picker-title">{row.title}</span>
                <span className="picker-meta">{row.meta}</span>
                <span className="tag tag--blue">已关联</span>
              </div>
            ) : (
              <button
                key={row.id}
                type="button"
                className="picker-item"
                data-action="pick-link"
                data-id={row.id}
                onClick={() => float.onPick(row)}
              >
                <span className="picker-title">{row.title}</span>
                <span className="picker-meta">{row.meta}</span>
              </button>
            ),
          )
        )}
      </div>
      <div className="pop-foot">
        <button type="button" className="btn btn--plain btn--sm" data-action="pick-new" onClick={float.onNew}>
          新建{what}…
        </button>
        <span className="spacer" />
        <button type="button" className="btn btn--sm" data-action="float-x" onClick={() => float.onClose(true)}>
          关闭
        </button>
      </div>
    </div>
  );
}
