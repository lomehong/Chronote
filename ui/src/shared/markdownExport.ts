// Markdown 导出（技术方案 §26.3）：保存对话框的默认文件名。
// 与 Rust 侧 export.rs 的 file_stem 是同一套规则（这里只决定「保存」对话框里预填什么，真正的文件由用户确认；
// 「导出全部」的文件名完全由 Rust 侧决定）。纯函数，node:test 可测。

/** 「保存」对话框的类型过滤。 */
export const MARKDOWN_FILTERS = [{ name: "Markdown", extensions: ["md"] }];

/** 文件名里标题部分的最长字符数。 */
const TITLE_MAX_CHARS = 80;

/** Windows 不允许出现在文件名里的字符。 */
const INVALID = /[<>:"/\\|?*]/;

/**
 * 标题 → 文件名里可用的部分：Windows 不允许的字符与控制字符换成 `_`，连续空白折成一个空格，
 * 去掉结尾的点和空格，截到 80 个字符（不切断字符）；空标题用「未命名笔记」，保留设备名前面加 `_`。
 */
export function exportFileStem(title: string): string {
  let out = "";
  let pendingSpace = false;
  for (const ch of title) {
    if ([...out].length >= TITLE_MAX_CHARS) break;
    if (/\s/.test(ch)) {
      pendingSpace = true;
    } else if (INVALID.test(ch) || /[\u0000-\u001f\u007f]/.test(ch)) {
      out += "_";
      pendingSpace = false;
    } else {
      // 折叠出来的空格也算一个字符：放不下就停，不在结尾留一个空格。
      if (pendingSpace && out.length > 0) {
        out += " ";
        if ([...out].length >= TITLE_MAX_CHARS) break;
      }
      pendingSpace = false;
      out += ch;
    }
  }
  const trimmed = out.replace(/[. ]+$/, "");
  if (trimmed === "") return "未命名笔记";
  const upper = trimmed.toUpperCase();
  const reserved = /^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/.test(upper);
  return reserved ? `_${trimmed}` : trimmed;
}

/** 单篇笔记导出的默认文件名：`{标题}.md`。 */
export function markdownFileName(title: string): string {
  return `${exportFileStem(title)}.md`;
}
