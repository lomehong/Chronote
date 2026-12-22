// 托盘右键菜单窗口（技术方案 §23.2）。应用自己的无边框小窗口，代替 Win32 原生弹出菜单：
// 原生菜单在主线程里跑阻塞式的模态循环，菜单一出异常整个应用卡死（v0.2.4 实际发生）。
//
// - 打开：应用壳发 `tray-menu-open`（每次右键都会发），界面复位：收起「前往」、焦点到第一项。
// - 选中：`tray_menu_select(id)`，应用壳先收起窗口再执行动作（与原生菜单时期相同的 id）。
// - 关闭：Esc；失焦由应用壳处理（点到了别处）；从后台应用弹出时可能拿不到焦点，那时靠
//   「指针移出」+ 定时检查关闭，避免小窗口留在屏幕上。
// - 高度：内容变化（展开 / 收起）时把高度报给应用壳，窗口随之调整并保持贴在托盘图标上方。
import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { Icon, Sprite } from "../shared/icons.tsx";
import * as ipc from "../shared/ipc.ts";
import {
  TRAY_MENU_ROWS,
  trayMenuFocusables,
  trayMenuMove,
  type TrayMenuFocusable,
  type TrayMenuKey,
  type TrayMenuRow,
} from "./trayMenuRows.ts";

const POINTER_LEAVE_MS = 450;
const WATCH_INTERVAL_MS = 600;
// 一直没拿到焦点、指针也从未进入过菜单：给用户这么长时间把指针移过来，之后自动收起。
const NEVER_ENGAGED_MS = 6000;

export function TrayMenuApp() {
  const [expanded, setExpanded] = useState(false);
  const [active, setActive] = useState(0);
  // 每次收到 tray-menu-open 加一：用来在渲染后把焦点放回第一项。
  const [openSeq, setOpenSeq] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);
  const itemRefs = useRef<Array<HTMLElement | null>>([]);
  const pointerInside = useRef(false);
  // 本次打开后指针进入过菜单：此后「没焦点 + 指针不在菜单里」才自动收起。
  const engaged = useRef(false);
  // 这个页面只因为一次右键才被加载：首次打开的时间就是挂载时间。
  const openedAt = useRef(Date.now());
  const leaveTimer = useRef<number | null>(null);

  const items = trayMenuFocusables(TRAY_MENU_ROWS, expanded);

  const choose = useCallback((item: TrayMenuFocusable): void => {
    if (item.kind === "group") {
      setExpanded((value) => !value);
      return;
    }
    void ipc.trayMenuSelect(item.id).catch(() => {
      // 选中失败（不应发生）：收起菜单，不留一个点不动的窗口。
      void ipc.trayMenuClose().catch(() => {});
    });
  }, []);

  const close = useCallback((): void => {
    void ipc.trayMenuClose().catch(() => {});
  }, []);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    let watchdog = 0;
    void ipc.trayMenuReady().catch(() => {});
    listen("tray-menu-open", () => {
      setExpanded(false);
      setActive(0);
      setOpenSeq((value) => value + 1);
      openedAt.current = Date.now();
      engaged.current = false;
      pointerInside.current = false;
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((e: unknown) => {
        console.warn("注册托盘菜单打开监听失败", e);
      });
    // 没有焦点时收不到失焦事件：定时看一眼，指针不在菜单里就收起。
    watchdog = window.setInterval(() => {
      if (document.hasFocus() || pointerInside.current) return;
      if (engaged.current || Date.now() - openedAt.current > NEVER_ENGAGED_MS) close();
    }, WATCH_INTERVAL_MS);
    return () => {
      disposed = true;
      window.clearInterval(watchdog);
      if (leaveTimer.current !== null) window.clearTimeout(leaveTimer.current);
      unlisten?.();
    };
  }, [close]);

  // 焦点跟随当前项（roving focus：条目本身不可 Tab 到达，由脚本聚焦）。
  useEffect(() => {
    itemRefs.current[active]?.focus({ preventScroll: true });
  }, [active, openSeq, expanded]);

  // 内容高度变化时报告给应用壳（展开 / 收起「前往」）。
  useEffect(() => {
    const root = rootRef.current;
    if (!root || typeof ResizeObserver === "undefined") return;
    let frame = 0;
    const report = (height: number): void => {
      window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        void ipc.trayMenuResize(Math.ceil(height)).catch(() => {});
      });
    };
    report(root.getBoundingClientRect().height);
    const observer = new ResizeObserver((entries) => {
      const entry = entries[entries.length - 1];
      if (entry) report(entry.contentRect.height);
    });
    observer.observe(root);
    return () => {
      window.cancelAnimationFrame(frame);
      observer.disconnect();
    };
  }, []);

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>): void => {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
      return;
    }
    const current = items[active];
    switch (e.key) {
      case "ArrowDown":
      case "ArrowUp":
      case "Home":
      case "End":
        e.preventDefault();
        setActive(trayMenuMove(active, items.length, e.key as TrayMenuKey));
        return;
      case "ArrowRight":
        if (current?.kind === "group") {
          e.preventDefault();
          setExpanded(true);
        }
        return;
      case "ArrowLeft":
        if (expanded) {
          e.preventDefault();
          setExpanded(false);
        }
        return;
      case "Enter":
      case " ":
        if (current) {
          e.preventDefault();
          choose(current);
        }
        return;
      default:
    }
  };

  // 渲染顺序与 items 一致：按下标把元素交给 itemRefs。
  let index = -1;
  const rowNode = (row: TrayMenuRow): ReactNode => {
    if (row.kind === "sep") return <div className="menu-sep" role="separator" key={`sep-${index}`} />;
    const at = ++index;
    const group = row.kind === "group";
    const item = group
      ? { kind: "group" as const, label: row.label }
      : { kind: "item" as const, id: row.id, label: row.label };
    const danger = !group && row.id === "quit";
    return (
      <button
        key={group ? "group" : row.id}
        type="button"
        role="menuitem"
        aria-expanded={group ? expanded : undefined}
        tabIndex={-1}
        className={`menu-item${group ? " tray-menu-group" : ""}${at === active ? " is-active" : ""}${
          danger ? " is-danger" : ""
        }`}
        data-tray-menu-id={group ? "group" : row.id}
        ref={(el) => {
          itemRefs.current[at] = el;
        }}
        onMouseEnter={() => {
          setActive(at);
          if (group) setExpanded(true);
        }}
        onClick={() => choose(item)}
      >
        {row.label}
        {group ? (
          <Icon
            name={expanded ? "chevron-down" : "chevron-right"}
            small
            className="tray-menu-chevron"
          />
        ) : null}
      </button>
    );
  };
  const childNode = (child: { id: string; label: string }): ReactNode => {
    const at = ++index;
    return (
      <button
        key={child.id}
        type="button"
        role="menuitem"
        tabIndex={-1}
        className={`menu-item tray-menu-child${at === active ? " is-active" : ""}`}
        data-tray-menu-id={child.id}
        ref={(el) => {
          itemRefs.current[at] = el;
        }}
        onMouseEnter={() => setActive(at)}
        onClick={() => choose({ kind: "child", id: child.id, label: child.label })}
      >
        {child.label}
      </button>
    );
  };

  const nodes: ReactNode[] = [];
  for (const row of TRAY_MENU_ROWS) {
    nodes.push(rowNode(row));
    if (row.kind === "group" && expanded) {
      for (const child of row.children) nodes.push(childNode(child));
    }
  }

  return (
    <div
      className="menu tray-menu"
      role="menu"
      aria-label="时简托盘菜单"
      ref={rootRef}
      onKeyDown={onKeyDown}
      onMouseEnter={() => {
        pointerInside.current = true;
        engaged.current = true;
        if (leaveTimer.current !== null) {
          window.clearTimeout(leaveTimer.current);
          leaveTimer.current = null;
        }
      }}
      onMouseLeave={() => {
        pointerInside.current = false;
        if (document.hasFocus()) return;
        if (leaveTimer.current !== null) window.clearTimeout(leaveTimer.current);
        leaveTimer.current = window.setTimeout(() => {
          leaveTimer.current = null;
          if (!pointerInside.current && !document.hasFocus()) close();
        }, POINTER_LEAVE_MS);
      }}
    >
      <Sprite />
      {nodes}
    </div>
  );
}
