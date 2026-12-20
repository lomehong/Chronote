// 面板（sheet，自顶滑下；ui-design v0.3 §7.8、§9）：确认类对话框。
// 打开后焦点进入面板（autofocus 指定默认按钮，危险 / 放弃类默认在「取消」），Tab 在面板内循环，
// Esc 等于取消（由 App 的全局键盘处理）；关闭后焦点回到触发入口（由 App 恢复）。

import { useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";

export type SheetActionKind = "primary" | "secondary" | "ghost" | "danger";

export interface SheetAction {
  label: string;
  kind: SheetActionKind;
  action: string;
  /** 靠左单独放置（如三选里的「不保存」） */
  lead?: boolean;
}

export interface SheetModel {
  title: string;
  body?: ReactNode;
  actions: SheetAction[];
  /** 打开时聚焦的按钮的 action 名；缺省聚焦面板本身 */
  autofocus?: string;
  /** 进行中面板（如正在备份 / 正在恢复）：点遮罩与 Esc 都不关闭，只能等操作结束 */
  staticBackdrop?: boolean;
  /** 宽面板（如笔记历史版本：列表 + 预览两栏） */
  wide?: boolean;
  /** 返回 false 表示保持打开（例如保存校验失败）；其余情况关闭 */
  onAction: (action: string) => boolean | void | Promise<boolean | void>;
}

const KIND_CLASS: Record<SheetActionKind, string> = {
  primary: "btn--primary",
  secondary: "",
  ghost: "btn--plain",
  danger: "btn--danger",
};

export function SheetView({
  model,
  closing,
  onAction,
  onScrim,
}: {
  model: SheetModel;
  closing: boolean;
  onAction: (action: string) => void;
  onScrim: () => void;
}) {
  const sheetRef = useRef<HTMLDivElement>(null);
  const focusKey = `${model.title}|${model.actions.map((a) => a.action).join(",")}|${closing ? "out" : "in"}`;

  useEffect(() => {
    if (closing) return;
    const box = sheetRef.current;
    if (!box) return;
    const target =
      (model.autofocus
        ? box.querySelector<HTMLElement>(`[data-sheet-action="${model.autofocus}"]`)
        : null) ?? box;
    target.focus();
    // 只在换了一张面板或重新打开时设置初始焦点。
  }, [focusKey]);

  const trapTab = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "Tab") return;
    const box = sheetRef.current;
    if (!box) return;
    const items = Array.from(
      box.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((x) => !x.hasAttribute("disabled") && x.getClientRects().length > 0);
    if (items.length === 0) {
      e.preventDefault();
      box.focus();
      return;
    }
    const first = items[0];
    const last = items[items.length - 1];
    const active = document.activeElement;
    if (e.shiftKey && (active === first || active === box || !box.contains(active))) {
      e.preventDefault();
      last?.focus();
    } else if (!e.shiftKey && (active === last || active === box || !box.contains(active))) {
      e.preventDefault();
      first?.focus();
    }
  };

  return (
    <>
      <div className={closing ? "scrim is-out" : "scrim"} onClick={closing ? undefined : onScrim} />
      <div
        ref={sheetRef}
        className={closing ? (model.wide ? "sheet sheet--wide is-out" : "sheet is-out") : model.wide ? "sheet sheet--wide" : "sheet"}
        role="dialog"
        aria-modal="true"
        aria-labelledby="sheet-title"
        tabIndex={-1}
        onKeyDown={trapTab}
      >
        <h2 className="sheet-title" id="sheet-title">
          {model.title}
        </h2>
        {model.body ? <div className="sheet-body">{model.body}</div> : null}
        <div className="sheet-foot">
          {model.actions.map((a) => {
            const button = (
              <button
                key={a.action}
                type="button"
                className={`btn ${KIND_CLASS[a.kind]}`}
                data-sheet-action={a.action}
                onClick={() => onAction(a.action)}
              >
                {a.label}
              </button>
            );
            return a.lead ? (
              <span className="lead" key={a.action}>
                {button}
              </span>
            ) : (
              button
            );
          })}
        </div>
      </div>
    </>
  );
}
