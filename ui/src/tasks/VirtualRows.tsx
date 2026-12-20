// 任务页窗口化列表（技术方案 §9.6）：一万行时只挂载可视区附近约几十行。
// 固定行高 36（--row-task）；非可视行用容器总高度撑开滚动条，不引入任何依赖。

import { useEffect, useRef, useState, type ReactNode } from "react";

export const VIRTUAL_ROW_H = 36;
const OVERSCAN = 10;

export function VirtualRows<T>({
  items,
  renderRow,
  ariaLabel,
}: {
  items: T[];
  renderRow: (item: T, index: number) => ReactNode;
  ariaLabel?: string;
}) {
  const total = items.length;
  const ulRef = useRef<HTMLUListElement>(null);
  const [range, setRange] = useState<{ start: number; end: number }>(() => ({
    start: 0,
    end: Math.min(total, OVERSCAN * 2 + 20),
  }));

  useEffect(() => {
    const ul = ulRef.current;
    if (!ul) return;
    const scroller = ul.closest<HTMLElement>(".page-scroll");
    if (!scroller) {
      setRange({ start: 0, end: total });
      return;
    }
    let raf = 0;
    const update = () => {
      raf = 0;
      const ulRect = ul.getBoundingClientRect();
      const scRect = scroller.getBoundingClientRect();
      const ulTopInScroll = scroller.scrollTop + (ulRect.top - scRect.top) - scroller.clientTop;
      const viewStart = scroller.scrollTop - ulTopInScroll;
      const viewEnd = viewStart + scroller.clientHeight;
      const rawFirst = Math.floor(viewStart / VIRTUAL_ROW_H);
      const rawLast = Math.ceil(viewEnd / VIRTUAL_ROW_H);
      if (rawLast <= 0 || rawFirst >= total) {
        setRange((prev) => (prev.start === 0 && prev.end === 0 ? prev : { start: 0, end: 0 }));
        return;
      }
      const start = Math.max(0, Math.min(total, rawFirst - OVERSCAN));
      const end = Math.max(start, Math.min(total, rawLast + OVERSCAN));
      setRange((prev) => (prev.start === start && prev.end === end ? prev : { start, end }));
    };
    const onScroll = () => {
      if (!raf) raf = requestAnimationFrame(update);
    };
    update();
    scroller.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", onScroll);
    const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver(onScroll) : null;
    observer?.observe(scroller);
    return () => {
      scroller.removeEventListener("scroll", onScroll);
      window.removeEventListener("resize", onScroll);
      observer?.disconnect();
      if (raf) cancelAnimationFrame(raf);
    };
  }, [total]);

  const end = Math.min(range.end, total);
  const start = Math.min(range.start, end);
  const visible = items.slice(start, end);

  return (
    <ul
      ref={ulRef}
      className="card vlist"
      style={{ height: total * VIRTUAL_ROW_H }}
      aria-label={ariaLabel}
    >
      {visible.map((item, i) => renderRow(item, start + i))}
    </ul>
  );
}
