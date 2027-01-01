// 图标集（ui-design v0.3 §3.3、§5）。由原型精灵迁入：
// - 线性图标：24 网格、线宽 2 的圆头线性（.icon 16px / .icon-sm 13px / 空状态 32px）。
// - 侧栏图标块字形 g-*：实心 / 粗字形 14px，切空处用 var(--glyph-cut) 露出图标块底色。
// 所有图标是装饰性的（aria-hidden），可操作元素另有文本名称。

export function Sprite() {
  return (
    <svg style={{ display: "none" }} aria-hidden="true">
      <symbol id="i-today" viewBox="0 0 24 24"><circle cx="12" cy="12" r="4"/><path d="M12 2.8v2.2M12 19v2.2M2.8 12H5M19 12h2.2M5.5 5.5l1.6 1.6M16.9 16.9l1.6 1.6M5.5 18.5l1.6-1.6M16.9 7.1l1.6-1.6"/></symbol>
      <symbol id="i-tasks" viewBox="0 0 24 24"><path d="m4 6.6 1.5 1.5L8.6 4.9M4 12.1l1.5 1.5 3.1-3.2M4 17.6l1.5 1.5 3.1-3.2M11.6 7h8.4M11.6 12.5h8.4M11.6 18h8.4"/></symbol>
      <symbol id="i-plan" viewBox="0 0 24 24"><rect x="4" y="5.5" width="16" height="14" rx="2.5"/><path d="M4 10h16M8 3.5v4M16 3.5v4"/></symbol>
      <symbol id="i-notes" viewBox="0 0 24 24"><rect x="5" y="3.5" width="14" height="17" rx="2.5"/><path d="M9 3.5v17M12.5 8.5h3.5M12.5 12h3.5"/></symbol>
      <symbol id="i-review" viewBox="0 0 24 24"><path d="M4.5 12a7.5 7.5 0 1 0 2.3-5.4L4.5 8.8"/><path d="M4.5 4.5v4.3h4.3"/><path d="M12 8.5V12l2.4 1.5"/></symbol>
      <symbol id="i-history" viewBox="0 0 24 24"><path d="M4.5 12a7.5 7.5 0 1 0 2.3-5.4L4.5 8.8"/><path d="M4.5 4.5v4.3h4.3"/><path d="M12 8.5V12l2.4 1.5"/></symbol>
      <symbol id="i-settings" viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></symbol>
      <symbol id="i-plus" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></symbol>
      <symbol id="i-search" viewBox="0 0 24 24"><circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/></symbol>
      <symbol id="i-close" viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></symbol>
      <symbol id="i-chevron-down" viewBox="0 0 24 24"><path d="m6 9 6 6 6-6"/></symbol>
      <symbol id="i-chevron-left" viewBox="0 0 24 24"><path d="m15 6-6 6 6 6"/></symbol>
      <symbol id="i-chevron-right" viewBox="0 0 24 24"><path d="m9 6 6 6-6 6"/></symbol>
      <symbol id="i-more" viewBox="0 0 24 24"><circle cx="5.5" cy="12" r="1.7" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.7" fill="currentColor" stroke="none"/><circle cx="18.5" cy="12" r="1.7" fill="currentColor" stroke="none"/></symbol>
      <symbol id="i-doc" viewBox="0 0 24 24"><path d="M7 3.5h7L18.5 8v12a1 1 0 0 1-1 1h-10a1 1 0 0 1-1-1v-15a1 1 0 0 1 1-1Z"/><path d="M14 3.5V8h4.5"/></symbol>
      <symbol id="i-trash" viewBox="0 0 24 24"><path d="M5 7h14M10 7V5h4v2M7 7l1 13h8l1-13M10 11v5M14 11v5"/></symbol>
      <symbol id="i-restore" viewBox="0 0 24 24"><path d="M4.5 12a7.5 7.5 0 1 1 2.3 5.4"/><path d="M4.5 19.5v-4.3h4.3"/></symbol>
      <symbol id="i-link" viewBox="0 0 24 24"><path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/></symbol>
      <symbol id="i-check" viewBox="0 0 24 24"><path d="m5.5 12.5 4.2 4.2L18.5 8"/></symbol>
      <symbol id="i-warn" viewBox="0 0 24 24"><path d="M12 4 3.5 19h17L12 4Z"/><path d="M12 10v4.5M12 17.2v.3"/></symbol>
      <symbol id="i-back" viewBox="0 0 24 24"><path d="M19 12H5M11 6l-6 6 6 6"/></symbol>
      <symbol id="i-external" viewBox="0 0 24 24"><path d="M14 5h5v5M19 5l-8 8"/><path d="M17 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1h5"/></symbol>
      <symbol id="i-copy" viewBox="0 0 24 24"><rect x="8.5" y="8.5" width="11.5" height="11.5" rx="2"/><path d="M15.5 5.5v-1a2 2 0 0 0-2-2h-8a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h1"/></symbol>
      <symbol id="i-backup" viewBox="0 0 24 24"><path d="M12 4v10.5M7.5 10.5 12 15l4.5-4.5"/><path d="M4.5 19.5h15"/></symbol>
      <symbol id="i-restore-file" viewBox="0 0 24 24"><path d="M12 15V4.5M7.5 8.5 12 4l4.5 4.5"/><path d="M4.5 19.5h15"/></symbol>
      <symbol id="i-min" viewBox="0 0 24 24"><path d="M6 12h12"/></symbol>
      <symbol id="i-max" viewBox="0 0 24 24"><rect x="6" y="6" width="12" height="12" rx="1.5"/></symbol>
      <symbol id="i-eye" viewBox="0 0 24 24"><path d="M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6Z"/><circle cx="12" cy="12" r="2.8"/></symbol>
      <symbol id="i-pencil" viewBox="0 0 24 24"><path d="m5 19 2.5-7L16 3.5a1.8 1.8 0 0 1 2.5 0l2 2a1.8 1.8 0 0 1 0 2.5L12 16.5 5 19Z"/><path d="m13.5 5.5 5 5"/></symbol>
      <symbol id="i-palette" viewBox="0 0 24 24"><path d="M12 3.5a8.5 8.5 0 1 0 0 17c1.4 0 2-.8 2-1.7 0-1.3-1.2-1.6-1.2-2.6 0-.8.7-1.4 1.6-1.4h1.6a4.5 4.5 0 0 0 4.5-4.5c0-3.7-3.6-6.8-8.5-6.8Z"/><circle cx="8" cy="10" r="1.1" fill="currentColor" stroke="none"/><circle cx="12" cy="7.5" r="1.1" fill="currentColor" stroke="none"/><circle cx="16" cy="10" r="1.1" fill="currentColor" stroke="none"/></symbol>
      <symbol id="i-info" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.7v.3"/></symbol>
      <symbol id="i-inbox" viewBox="0 0 24 24"><path d="M4 13.5 6.5 5h11L20 13.5V18a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-4.5Z"/><path d="M4 13.5h5l1 2.5h4l1-2.5h5"/></symbol>
      <symbol id="i-keyboard" viewBox="0 0 24 24"><rect x="3" y="6" width="18" height="12" rx="2.5"/><path d="M7 10h.01M10.3 10h.01M13.7 10h.01M17 10h.01M7 13.5h.01M17 13.5h.01M10 13.5h4"/></symbol>
      <symbol id="i-agent" viewBox="0 0 24 24"><path d="m11 3.5 1.9 5.1 5.1 1.9-5.1 1.9L11 17.5l-1.9-5.1L4 10.5l5.1-1.9L11 3.5Z"/><path d="m18.5 15 .8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8.8-2.2Z"/></symbol>
      <symbol id="i-send" viewBox="0 0 24 24"><path d="M12 19V5M6 11l6-6 6 6"/></symbol>
      <symbol id="i-stop" viewBox="0 0 24 24"><rect x="6.5" y="6.5" width="11" height="11" rx="2"/></symbol>
      <symbol id="i-book" viewBox="0 0 24 24"><path d="M19 3.5H7A2.5 2.5 0 0 0 4.5 6v12A2.5 2.5 0 0 0 7 20.5h12"/><path d="M19 3.5v17"/><path d="M4.5 18A2.5 2.5 0 0 1 7 15.5h12"/></symbol>
      <symbol id="i-calendar" viewBox="0 0 24 24"><rect x="4" y="5.5" width="16" height="14.5" rx="2"/><path d="M4 10h16M8 3.5v4M16 3.5v4"/></symbol>
      <symbol id="i-tag" viewBox="0 0 24 24"><path d="M4 10.4V5a1 1 0 0 1 1-1h5.4L20 13.6 13.6 20 4 10.4Z"/><circle cx="8.6" cy="8.6" r="1.4" fill="currentColor" stroke="none"/></symbol>
      <symbol id="g-today" viewBox="0 0 24 24">
      <circle cx="12" cy="12" r="4.1" fill="currentColor"/>
      <path d="M12 3.1v2.2M12 18.7v2.2M3.1 12h2.2M18.7 12h2.2M5.7 5.7l1.55 1.55M16.75 16.75l1.55 1.55M5.7 18.3l1.55-1.55M16.75 7.25l1.55-1.55" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round"/>
      </symbol>
      <symbol id="g-tasks" viewBox="0 0 24 24">
      <path d="m4.2 6.7 1.7 1.7 3.3-3.5M4.2 12.3l1.7 1.7 3.3-3.5M4.2 17.9l1.7 1.7 3.3-3.5M12.4 6.6h7.4M12.4 12.2h7.4M12.4 17.8h7.4" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round"/>
      </symbol>
      <symbol id="g-plan" viewBox="0 0 24 24">
      <rect x="7.1" y="2.6" width="2.1" height="4.8" rx="1.05" fill="currentColor"/>
      <rect x="14.8" y="2.6" width="2.1" height="4.8" rx="1.05" fill="currentColor"/>
      <rect x="3.8" y="4.8" width="16.4" height="15.8" rx="3.4" fill="currentColor"/>
      <path d="M3.8 8.2A3.4 3.4 0 0 1 7.2 4.8h9.6a3.4 3.4 0 0 1 3.4 3.4v2H3.8v-2Z" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="8.4" cy="13.8" r="1.3" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="12" cy="13.8" r="1.3" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="15.6" cy="13.8" r="1.3" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="8.4" cy="17.2" r="1.3" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="12" cy="17.2" r="1.3" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      </symbol>
      <symbol id="g-notes" viewBox="0 0 24 24">
      <rect x="4.6" y="3.2" width="14.8" height="17.6" rx="3.2" fill="currentColor"/>
      <rect x="8.5" y="3.2" width="1.6" height="17.6" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <rect x="11.8" y="7.8" width="5.2" height="1.6" rx=".8" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <rect x="11.8" y="11.4" width="5.2" height="1.6" rx=".8" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <rect x="11.8" y="15" width="3.2" height="1.6" rx=".8" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      </symbol>
      <symbol id="g-review" viewBox="0 0 24 24">
      <path d="M4.3 12a7.7 7.7 0 1 0 2.3-5.5L4.3 8.7" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round"/>
      <path d="M4.3 4.2v4.5h4.5" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round"/>
      <path d="M12 7.9V12l2.9 1.8" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round"/>
      </symbol>
      <symbol id="g-settings" viewBox="0 0 24 24">
      <path d="M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z" fill="currentColor"/>
      </symbol>
      <symbol id="g-data" viewBox="0 0 24 24">
      <rect x="3.4" y="4" width="17.2" height="4.8" rx="1.8" fill="currentColor"/>
      <path d="M4.8 10.2h14.4v7.6a2.6 2.6 0 0 1-2.6 2.6H7.4a2.6 2.6 0 0 1-2.6-2.6v-7.6Z" fill="currentColor"/>
      <path d="M12 12.2v4.6M9.8 14.8 12 17l2.2-2.2" fill="none" stroke="var(--glyph-cut, rgba(0,0,0,.28))" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round"/>
      </symbol>
      <symbol id="g-trash" viewBox="0 0 24 24">
      <rect x="4.4" y="6.4" width="15.2" height="2.3" rx="1.15" fill="currentColor"/>
      <path d="M9 6.2V4.9A1.7 1.7 0 0 1 10.7 3.2h2.6A1.7 1.7 0 0 1 15 4.9v1.3" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round"/>
      <path d="M6.4 10.4h11.2l-.85 8.4a2.2 2.2 0 0 1-2.2 2H9.45a2.2 2.2 0 0 1-2.2-2l-.85-8.4Z" fill="currentColor"/>
      <path d="M10 12.9v4.4M14 12.9v4.4" fill="none" stroke="var(--glyph-cut, rgba(0,0,0,.28))" strokeWidth="1.9" strokeLinecap="round"/>
      </symbol>
      <symbol id="g-palette" viewBox="0 0 24 24">
      <path d="M12 3.4a8.6 8.6 0 1 0 0 17.2c1.5 0 2.1-.8 2.1-1.75 0-1.3-1.2-1.65-1.2-2.65 0-.85.7-1.45 1.65-1.45h1.6a4.6 4.6 0 0 0 4.6-4.6c0-3.8-3.7-6.75-8.75-6.75Z" fill="currentColor"/>
      <circle cx="7.9" cy="10.2" r="1.25" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="12" cy="7.6" r="1.25" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="16.1" cy="10.2" r="1.25" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      </symbol>
      <symbol id="g-info" viewBox="0 0 24 24">
      <circle cx="12" cy="12" r="8.7" fill="currentColor"/>
      <rect x="10.9" y="10.7" width="2.2" height="6" rx="1.1" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="12" cy="7.7" r="1.35" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      </symbol>
      <symbol id="g-keys" viewBox="0 0 24 24">
      <rect x="2.9" y="5.4" width="18.2" height="13.2" rx="3.1" fill="currentColor"/>
      <circle cx="7.6" cy="9.6" r="1.25" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="12" cy="9.6" r="1.25" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="16.4" cy="9.6" r="1.25" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <circle cx="7.6" cy="13.4" r="1.25" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <rect x="10.7" y="12.5" width="8.2" height="1.8" rx=".9" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      <rect x="7.4" y="15.5" width="9.2" height="1.5" rx=".75" fill="var(--glyph-cut, rgba(0,0,0,.28))"/>
      </symbol>
      {/* 命令面板：提示符 + 光标（技术方案 §26.1）。注意 g-palette 是「外观」，这里叫 g-command */}
      <symbol id="g-command" viewBox="0 0 24 24">
      <rect x="2.9" y="4.6" width="18.2" height="14.8" rx="3.4" fill="currentColor"/>
      <path d="m7.5 9.3 2.9 2.7-2.9 2.7M12.4 14.9h4.1" fill="none" stroke="var(--glyph-cut, rgba(0,0,0,.28))" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"/>
      </symbol>
      <symbol id="g-agent" viewBox="0 0 24 24">
      <path d="M10.8 2.9 13 8.8l5.9 2.2-5.9 2.2-2.2 5.9-2.2-5.9L2.7 11l5.9-2.2 2.2-5.9Z" fill="currentColor"/>
      <path d="m18.2 14.2 1 2.7 2.7 1-2.7 1-1 2.7-1-2.7-2.7-1 2.7-1 1-2.7Z" fill="currentColor"/>
      </symbol>
      <symbol id="g-update" viewBox="0 0 24 24">
      <path d="M19.4 12.2a7.4 7.4 0 0 1-12.9 4.8" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"/>
      <path d="M4.6 11.8a7.4 7.4 0 0 1 12.9-4.8" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"/>
      <path d="M17.9 3.1v4.4h-4.4M6.1 20.9v-4.4h4.4" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round"/>
      </symbol>
    </svg>
  );
}

export function Icon({ name, small = false, className }: { name: string; small?: boolean; className?: string }) {
  const cls = ["icon", small ? "icon-sm" : "", className ?? ""].filter(Boolean).join(" ");
  return (
    <svg className={cls} aria-hidden="true">
      <use href={`#i-${name}`} />
    </svg>
  );
}

export function Glyph({ name }: { name: string }) {
  return (
    <svg className="glyph" aria-hidden="true">
      <use href={`#g-${name}`} />
    </svg>
  );
}
