// 少量 DOM 辅助（焦点与文本域高度）。业务状态都在 React 里，这里只处理浏览器本身的行为。

export function isShown(el: Element | null): boolean {
  return !!el && el.getClientRects().length > 0;
}

/** 多行文本框随内容增高（标题 / 描述 / 正文）。 */
export function autoGrow(el: HTMLTextAreaElement | null): void {
  if (!el) return;
  el.style.height = "auto";
  el.style.height = `${el.scrollHeight}px`;
}

/** 把光标移到输入框末尾。 */
export function setCaretEnd(el: HTMLInputElement | HTMLTextAreaElement | null): void {
  if (el && typeof el.setSelectionRange === "function") {
    const n = el.value.length;
    el.setSelectionRange(n, n);
  }
}

/** 输入法组字中的按键（组字过程中的回车不提交）。 */
export function isImeComposing(e: { nativeEvent: { isComposing: boolean; keyCode: number } }): boolean {
  return e.nativeEvent.isComposing || e.nativeEvent.keyCode === 229;
}
