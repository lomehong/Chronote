// 侧栏（源列表）：品牌顶行 + 聚焦 / 资料两组导航 + 底部设置入口与「数据保存在本机」。
// 分区图标是 22px 彩色圆角图标块（系统设置式），选中行整条填强调色、图标块转白、字形取加深的分区色。

import { Glyph } from "../shared/icons.tsx";

export type PageId = "today" | "tasks" | "plan" | "notes" | "review" | "agent";

export interface NavCounts {
  today: number;
  tasks: number;
  notes: number;
}

interface NavEntry {
  id: PageId;
  label: string;
  glyph: string;
}

const FOCUS_ITEMS: NavEntry[] = [
  { id: "today", label: "今日", glyph: "today" },
  { id: "tasks", label: "任务", glyph: "tasks" },
  { id: "plan", label: "计划", glyph: "plan" },
];

const LIBRARY_ITEMS: NavEntry[] = [
  { id: "notes", label: "笔记", glyph: "notes" },
  { id: "review", label: "回顾", glyph: "review" },
  { id: "agent", label: "助手", glyph: "agent" },
];

export function Sidebar({
  page,
  counts,
  onNavigate,
  onOpenSettings,
  onOpenShortcuts,
  onOpenPalette,
}: {
  page: PageId;
  counts?: NavCounts;
  onNavigate: (page: PageId) => void;
  onOpenSettings: () => void;
  onOpenShortcuts: () => void;
  onOpenPalette: () => void;
}) {
  const countFor = (id: PageId): number => {
    if (!counts) return 0;
    if (id === "today") return counts.today;
    if (id === "tasks") return counts.tasks;
    if (id === "notes") return counts.notes;
    return 0;
  };

  const renderItem = (entry: NavEntry) => {
    const active = page === entry.id;
    const count = countFor(entry.id);
    return (
      <button
        key={entry.id}
        type="button"
        className={active ? "nav-item active" : "nav-item"}
        data-page={entry.id}
        aria-label={entry.label}
        data-tip={entry.label}
        aria-current={active ? "page" : undefined}
        onClick={() => onNavigate(entry.id)}
      >
        <span className="nav-tile">
          <Glyph name={entry.glyph} />
        </span>
        <span className="nav-label">{entry.label}</span>
        <span className="nav-count num">{count > 0 ? count : ""}</span>
      </button>
    );
  };

  return (
    <nav className="sidenav" aria-label="主导航">
      <div className="titlebar" data-tauri-drag-region>
        <img className="brand-icon" src="/brand/app-icon.svg" alt="" width={32} height={32} draggable={false} />
        <span className="brand-copy">
          <span className="brand-name">时简</span>
          <span className="brand-en">CHRONOTE</span>
        </span>
      </div>
      <div className="nav-list">
        <div className="nav-group">聚焦</div>
        {FOCUS_ITEMS.map(renderItem)}
        <div className="nav-group">资料</div>
        {LIBRARY_ITEMS.map(renderItem)}
      </div>
      <div className="nav-foot">
        {/* 命令面板（技术方案 §26.1）：键盘入口是 Ctrl+K，这里给鼠标用户一个同样的入口 */}
        <button
          type="button"
          className="nav-item"
          id="palette-trigger"
          data-action="palette"
          aria-label="命令面板"
          data-tip="命令面板"
          aria-keyshortcuts="Control+k"
          onClick={onOpenPalette}
        >
          <span className="nav-tile">
            <Glyph name="command" />
          </span>
          <span className="nav-label">命令面板</span>
          <span className="nav-key nav-key-wide" aria-hidden="true">Ctrl K</span>
        </button>
        <button type="button" className="nav-item" data-action="shortcuts" aria-label="快捷键" data-tip="快捷键" onClick={onOpenShortcuts}>
          <span className="nav-tile">
            <Glyph name="keys" />
          </span>
          <span className="nav-label">快捷键</span>
          <span className="nav-key" aria-hidden="true">?</span>
        </button>
        {/* 设置是独立窗口（从侧栏底部齿轮打开） */}
        <button type="button" className="nav-item" data-action="open-settings" aria-label="设置" data-tip="设置" onClick={onOpenSettings}>
          <span className="nav-tile">
            <Glyph name="settings" />
          </span>
          <span className="nav-label">设置</span>
        </button>
        <p className="nav-note">数据保存在本机</p>
      </div>
    </nav>
  );
}
