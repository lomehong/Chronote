// 窗口按钮（Windows 惯例在右上；命中区 44 × 32）：最小化 / 最大化 / 关闭。
// 窗口为无边框（decorations: false），拖动由 .titlebar 与 .toolbar 的 data-tauri-drag-region 负责；
// 权限逐项列在 src-tauri/capabilities/main.json。

import { getCurrentWindow } from "@tauri-apps/api/window";
import { Icon } from "../shared/icons.tsx";

export function WindowControls() {
  const run = (action: (w: ReturnType<typeof getCurrentWindow>) => Promise<void>): void => {
    void action(getCurrentWindow());
  };
  return (
    <div className="winbtns">
      <button
        type="button"
        className="wb wb--min"
        data-tip="最小化"
        aria-label="最小化"
        onClick={() => run((w) => w.minimize())}
      >
        <Icon name="min" />
      </button>
      <button
        type="button"
        className="wb wb--max"
        data-tip="最大化"
        aria-label="最大化"
        onClick={() => run((w) => w.toggleMaximize())}
      >
        <Icon name="max" />
      </button>
      <button
        type="button"
        className="wb wb--close"
        data-tip="关闭"
        aria-label="关闭窗口"
        onClick={() => run((w) => w.close())}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
