// 备份文件命名（技术方案 §7.1）：默认文件名 chronote-backup-YYYYMMDD-HHMMSS.json（本地时间）。

const pad2 = (n: number): string => String(n).padStart(2, "0");

/** 本地时间戳 YYYYMMDD-HHMMSS。 */
export function fileStamp(date: Date): string {
  const y = date.getFullYear();
  const mo = pad2(date.getMonth() + 1);
  const d = pad2(date.getDate());
  const h = pad2(date.getHours());
  const mi = pad2(date.getMinutes());
  const s = pad2(date.getSeconds());
  return `${y}${mo}${d}-${h}${mi}${s}`;
}

/** 完整备份的默认文件名。 */
export function backupFileName(date: Date): string {
  return `chronote-backup-${fileStamp(date)}.json`;
}
