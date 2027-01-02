export interface MenuAnchorRect {
  left: number;
  right: number;
  top: number;
  bottom: number;
  width: number;
  height: number;
}

export interface MenuPlacement {
  left: number;
  top: number;
  originX: number;
  originY: "top" | "bottom";
}

/** 菜单贴触发元素 / 鼠标点展开；右缘收进窗口，底部不足时向上翻。 */
export function computeMenuPlacement(
  anchor: MenuAnchorRect,
  point: { x: number; y: number } | undefined,
  menuWidth: number,
  menuHeight: number,
  viewportWidth: number,
  viewportHeight: number,
): MenuPlacement {
  const rect = point
    ? { left: point.x, right: point.x, top: point.y, bottom: point.y, width: 0, height: 0 }
    : anchor;
  const left = Math.max(8, Math.min(rect.left, viewportWidth - menuWidth - 8));
  // 锚点下方留 4px 缝；鼠标右键不留缝——菜单左上角就在指针位置（Windows / macOS 右键菜单的惯例，S31.2）
  const gap = point ? 0 : 4;
  let top = rect.bottom + gap;
  let below = true;
  if (top + menuHeight > viewportHeight - 8) {
    top = Math.max(8, rect.top - menuHeight - gap);
    below = false;
  }
  return {
    left,
    top,
    originX: Math.min(Math.max(rect.left + rect.width / 2 - left, 0), menuWidth),
    originY: below ? "top" : "bottom",
  };
}
