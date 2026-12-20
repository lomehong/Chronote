// 数据无法正常打开时的恢复向导（技术方案 7.5）：不删除原数据，提示原文件已改名保留；
// 两个选项：从备份恢复（空库，跳过恢复前备份）/ 退出。沿用面板（sheet）交互与键盘规则。

import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { BackupCounts } from "../shared/contract.ts";
import { Icon, Sprite } from "../shared/icons.tsx";
import * as ipc from "../shared/ipc.ts";
import { toIpcError } from "../shared/ipc.ts";
import { NoticeBar, type Notice } from "../shared/NoticeBar.tsx";
import { SheetView, type SheetModel } from "../shared/Sheet.tsx";
import { WindowControls } from "../app/WindowControls.tsx";
import { pickBackupOpenPath } from "../settings/dialogs.ts";

function staticSheet(title: string, text: string): SheetModel {
  return {
    title,
    body: (
      <div className="sheet-progress" role="status" aria-live="polite">
        <span className="spinner" aria-hidden="true" />
        <span>{text}</span>
      </div>
    ),
    staticBackdrop: true,
    actions: [],
    onAction: () => {},
  };
}

export function RecoveryWizard({
  quarantined,
  onRestored,
}: {
  quarantined: string[];
  onRestored: () => void;
}) {
  const [sheet, setSheetState] = useState<SheetModel | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const sheetRef = useRef<SheetModel | null>(null);
  const busyRef = useRef(false);

  const setSheet = (model: SheetModel | null): void => {
    sheetRef.current = model;
    setSheetState(model);
  };

  const closeSheet = (): void => {
    if (sheetRef.current?.staticBackdrop) return;
    setSheet(null);
  };

  const runSheetAction = async (action: string): Promise<void> => {
    const model = sheetRef.current;
    if (!model) return;
    let keep = false;
    try {
      const result = await model.onAction(action);
      keep = result === false;
    } catch (e) {
      setNotice({ kind: "error", title: "操作失败", body: toIpcError(e).message });
    }
    if (!keep && sheetRef.current === model) closeSheet();
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === "Escape" && sheetRef.current) {
        if (sheetRef.current.staticBackdrop) return;
        e.preventDefault();
        closeSheet();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  const exitApp = (): void => {
    void getCurrentWindow().destroy();
  };

  const confirmSheet = (path: string, counts: BackupCounts): SheetModel => ({
    title: "从备份恢复？",
    body: (
      <>
        <p>检查通过：</p>
        <ul className="check-list">
          <li>
            <Icon name="check" small />
            <span>{`任务 ${counts.tasks} 个，其中回收站 ${counts.trashed_tasks} 个`}</span>
          </li>
          <li>
            <Icon name="check" small />
            <span>{`笔记 ${counts.notes} 篇，其中回收站 ${counts.trashed_notes} 篇`}</span>
          </li>
          <li>
            <Icon name="check" small />
            <span>{`关联 ${counts.links} 条，全部完整`}</span>
          </li>
        </ul>
        <p className="warn">将替换当前数据，不进行合并。当前为空数据集，无需生成恢复前备份。</p>
      </>
    ),
    autofocus: "cancel",
    actions: [
      { label: "取消", kind: "secondary", action: "cancel" },
      { label: "继续恢复", kind: "primary", action: "go" },
    ],
    onAction: (action) => {
      if (action === "go") void runRestore(path);
    },
  });

  const runRestore = async (path: string): Promise<void> => {
    if (busyRef.current) return;
    busyRef.current = true;
    try {
      setSheet(staticSheet("正在恢复…", "正在整体替换当前数据。"));
      try {
        await ipc.backupRestore(path, true);
        setSheet({
          title: "恢复完成",
          body: <p>已从备份恢复。当前数据是备份时的内容，页面将回到今日。</p>,
          autofocus: "ok",
          actions: [{ label: "知道了", kind: "primary", action: "ok" }],
          onAction: () => {
            onRestored();
          },
        });
      } catch (e) {
        const err = toIpcError(e);
        setSheet({
          title: "恢复失败",
          body: (
            <>
              <p className="bad">{err.message}</p>
              <p>当前数据保持不变。可以换一个备份文件再试。</p>
            </>
          ),
          autofocus: "close",
          actions: [
            { label: "关闭", kind: "secondary", action: "close" },
            { label: "选择其他文件…", kind: "primary", action: "again" },
          ],
          onAction: (action) => {
            if (action === "again") {
              closeSheet();
              startPick();
            }
          },
        });
      }
    } finally {
      busyRef.current = false;
    }
  };

  const chooseAndInspect = async (): Promise<void> => {
    if (busyRef.current) return;
    busyRef.current = true;
    try {
      let path: string | null = null;
      try {
        path = await pickBackupOpenPath();
      } catch (e) {
        setNotice({ kind: "error", title: "无法选择备份文件", body: toIpcError(e).message });
        return;
      }
      if (!path) return;
      setSheet(staticSheet("正在检查备份…", "正在检查格式、版本与关联完整性。"));
      try {
        const counts = await ipc.backupInspect(path);
        setSheet(confirmSheet(path, counts));
      } catch (e) {
        const err = toIpcError(e);
        setSheet({
          title: "无法恢复这个备份",
          body: (
            <>
              <p className="bad">{err.message}</p>
              <p>当前数据没有发生任何变化。可以换一个备份文件再试。</p>
            </>
          ),
          autofocus: "close",
          actions: [
            { label: "关闭", kind: "secondary", action: "close" },
            { label: "选择其他文件…", kind: "primary", action: "again" },
          ],
          onAction: (action) => {
            if (action === "again") {
              closeSheet();
              startPick();
            }
          },
        });
      }
    } finally {
      busyRef.current = false;
    }
  };

  const startPick = (): void => {
    if (busyRef.current) return;
    setSheet({
      title: "从备份恢复",
      body: <p>选择备份文件后，会先检查格式、版本与关联完整性。检查通过后才会替换当前的空数据。</p>,
      autofocus: "cancel",
      actions: [
        { label: "取消", kind: "secondary", action: "cancel" },
        { label: "选择备份文件…", kind: "primary", action: "choose" },
      ],
      onAction: (action) => {
        if (action !== "choose") return;
        void chooseAndInspect();
        return false;
      },
    });
  };

  return (
    <>
      <Sprite />
      <div className="recovery-shell" data-tauri-drag-region>
        <WindowControls />
        <div className="recovery-center">
          <div className="recovery-card">
            <div className="recovery-badge" aria-hidden="true">
              <Icon name="warn" />
            </div>
            <h1 id="recovery-title">数据无法正常打开</h1>
            <p>时简无法打开之前的数据文件。原文件已改名保留，没有被删除或覆盖：</p>
            {quarantined.length > 0 ? (
              <ul className="recovery-files" aria-label="已保留的原数据文件">
                {quarantined.map((name) => (
                  <li key={name}>
                    <span className="path">{name}</span>
                  </li>
                ))}
              </ul>
            ) : null}
            <p>当前已打开一个新的空数据集。你可以从之前的完整备份恢复，或退出应用。</p>
            <div className="recovery-actions">
              <button type="button" className="btn" data-action="recovery-exit" onClick={exitApp}>
                退出
              </button>
              <button type="button" className="btn btn--primary" data-action="recovery-restore" onClick={startPick}>
                <Icon name="restore-file" small />
                从备份恢复…
              </button>
            </div>
          </div>
        </div>
        <NoticeBar notice={notice} onClose={() => setNotice(null)} />
        {sheet ? (
          <div className="sheet-host">
            <SheetView
              model={sheet}
              closing={false}
              onAction={(action) => void runSheetAction(action)}
              onScrim={closeSheet}
            />
          </div>
        ) : null}
      </div>
    </>
  );
}
