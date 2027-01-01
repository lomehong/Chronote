// 引用稳定的事件回调（§35）：App 在组件体内定义的回调每次渲染都是新函数，会把 memo 子组件的
// props 浅比较整个打穿——笔记页侧栏（笔记本 + 几百个标签）每次按键都整体重渲染就是这么来的。
// 这里让回调的引用永远不变，调用时执行最新一次渲染的闭包；行为与直接定义完全一致。

import { useCallback, useLayoutEffect, useRef } from "react";

export function useStableCallback<A extends unknown[], R>(fn: (...args: A) => R): (...args: A) => R {
  const latest = useRef(fn);
  useLayoutEffect(() => {
    latest.current = fn;
  });
  return useCallback((...args: A) => latest.current(...args), []);
}
