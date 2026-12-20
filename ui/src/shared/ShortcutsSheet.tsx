// `?` 快捷键速查面板（自顶滑下，与确认面板同语言；ui-design v0.3 §7.8、§9）。
// 打开后焦点进入面板；Esc 或再按 ? 关闭；Tab 在面板内循环；点击遮罩关闭。

import { useEffect, useRef, type KeyboardEvent } from "react";
import { Icon } from "./icons.tsx";
import { SHORTCUT_GROUPS, isShortcutHelpKey } from "./keymap.ts";

export function ShortcutsSheet({ onClose }: { onClose: () => void }) {
  const panelRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent): void => {
      if (e.key === "Escape" || isShortcutHelpKey(e)) {
        e.preventDefault();
        e.stopPropagation();
        closeRef.current();
      }
    };
    document.addEventListener("keydown", onKey, true);
    panelRef.current?.focus();
    return () => document.removeEventListener("keydown", onKey, true);
  }, []);

  const trapTab = (e: KeyboardEvent<HTMLDivElement>): void => {
    if (e.key !== "Tab") return;
    const box = panelRef.current;
    if (!box) return;
    const items = Array.from(
      box.querySelectorAll<HTMLElement>('button, [href], [tabindex]:not([tabindex="-1"])'),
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
    <div className="shortcuts-host">
      <div className="scrim shortcuts-scrim" onClick={onClose} />
      <div
        ref={panelRef}
        className="shortcuts-panel"
        role="dialog"
        aria-modal="true"
        aria-labelledby="shortcuts-title"
        tabIndex={-1}
        onKeyDown={trapTab}
      >
        <div className="shortcuts-head">
          <h2 className="sheet-title" id="shortcuts-title">
            快捷键
          </h2>
          <button type="button" className="ibtn" aria-label="关闭快捷键" data-action="close-shortcuts" onClick={onClose}>
            <Icon name="close" />
          </button>
        </div>
        <div className="shortcuts-groups">
          {SHORTCUT_GROUPS.map((group) => (
            <section className="shortcuts-group" key={group.id}>
              <h3>{group.title}</h3>
              <dl className="shortcuts-list">
                {group.items.map((item, index) => (
                  <div className="shortcuts-row" key={`${group.id}-${index}`}>
                    <dt>
                      {item.keys.map((key, i) => (
                        <span key={`${key}-${i}`} className="shortcut-keys">
                          {i > 0 ? <span className="shortcut-or">/</span> : null}
                          <kbd className="kbd">{key}</kbd>
                        </span>
                      ))}
                    </dt>
                    <dd>{item.label}</dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
        <p className="shortcuts-foot">输入文字时，问号会正常输入到文本框里。</p>
      </div>
    </div>
  );
}
