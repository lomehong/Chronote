# 时简 Chronote

**单人、本地、离线的桌面任务与笔记应用。** 任务与笔记多对多关联，围绕「今日 / 任务 / 计划 / 笔记 / 回顾」组织一天的工作；数据只保存在本机 SQLite，不联网、不需要账号。

基于 Tauri 2 + Rust + React 19 + TypeScript 构建，面向 Windows 10 / 11 x64，界面为 macOS 风格（系统蓝强调色、深浅两套主题）。

| 回顾 | 设置 · 回收站 | 备份与恢复 |
| --- | --- | --- |
| ![回顾页](docs/reports/assets/S5-review-light.png) | ![设置窗口回收站](docs/reports/assets/S6-settings-trash-light.png) | ![备份完成](docs/reports/assets/S7-backup-done-dark.png) |

## 功能

- **今日**：内联快速录入、今日待办 / 待续任务 / 今日已完成三分组、行内完成、任务详情编辑（标题、描述、计划日期、移入回收站）。
- **任务**：状态分段（未完成 / 全部 / 已完成）、未安排筛选、标题搜索、分段列表；一万行规模下按行高窗口化渲染。
- **计划**：日视图 / 周视图、日期切换与日历选日、按日新建、安排已有任务、改期同一任务不产生副本。
- **笔记**：三栏布局、受限 Markdown 编辑 / 预览、四态自动保存状态机（防抖 1 秒、版本号防旧内容覆盖）、保存失败离开保护、标题与正文搜索、字数上限提示。
- **双向关联**：任务 ↔ 笔记多对多；从任务新建笔记 / 从笔记新建任务并关联（单事务）、关联已有对象、解除关联、来源返回上下文、回收站隐藏关联提示与「前往回收站」。
- **回顾**：最近七天 / 自然周、三张统计卡（完成任务 / 新建笔记 / 待继续计划）、三节列表，按当前记录统计；待继续计划可就地改期或取消安排。
- **回收站与设置**：独立设置窗口（数据管理 / 回收站 / 外观 / 关于）；恢复、永久删除（二次确认，只删所选对象及其关联）；浅色 / 深色 / 跟随系统三选并跨窗口即时生效；回收站不会自动清空。
- **备份与恢复**：完整备份为版本化 JSON + 规范化 SHA-256 校验和；恢复前六步检查（格式 / 版本 / 校验和 / 字段 / 关联完整性 / 数量）；恢复前自动生成恢复前备份，单事务整体替换、不合并；跨窗口保存协调（备份 / 恢复前先完成主窗口未保存编辑）；数据无法打开时不删除原文件，改名保留并进入恢复向导（从备份恢复 / 退出）。
- **体验**：仅键盘可完成主流程（Tab / Shift+Tab / Enter / Esc / 方向键）；窄窗口（最小 820×560）图标侧栏、周视图纵向堆叠、整宽详情层；`prefers-reduced-motion` 支持；无外部网络请求。

## 技术栈与架构

| 层 | 技术 | 位置 |
| --- | --- | --- |
| 领域核心（纯逻辑，不依赖 Tauri） | Rust、chrono、serde | `crates/chronote-core` |
| 存储（SQLite WAL，`BEGIN IMMEDIATE` 事务） | Rust、rusqlite（bundled）、sha2 | `crates/chronote-storage` |
| 受限 Markdown 渲染 | Rust、pulldown-cmark | `crates/chronote-markdown` |
| 桌面应用壳（IPC 命令、状态、窗口、对话框） | Tauri 2、tauri-plugin-single-instance / opener / dialog | `src-tauri` |
| 界面 | React 19、TypeScript、Vite（npm） | `ui` |

依赖方向只能自上而下：

```text
ui ──IPC──▶ src-tauri ──▶ chronote-storage ──▶ chronote-core
                │                                   ▲
                └────▶ chronote-markdown            └─（core 不依赖本仓 crate）
```

- 列表口径只在 `chronote-core` 的投影函数中实现；前端不做业务判定，SQL 不重复写口径（笔记正文 `LIKE` 搜索除外）。
- 每次写操作一个事务，提交成功后才整体替换内存快照；失败时快照不动。
- 时间通过 `Clock` 注入；存储层接收 UTC RFC 3339 毫秒时间戳。

## 环境要求

- Windows 10 / 11 x64，WebView2 Runtime
- Rust 工具链（stable，已验证 1.93.0；MSVC 目标）与 Cargo
- Node.js（已验证 24.x）与 npm
- 注意：`tauri-plugin-dialog` 固定在 `=2.6.0`（2.9.0 需要 rustc 1.94）

## 快速开始

在仓库根目录执行：

```bash
# 1) 安装前端依赖并构建 ui/dist
npm --prefix ui ci
npm --prefix ui run build

# 2) 构建应用壳（内嵌 ui/dist）
cargo build -p chronote --features custom-protocol --jobs 2
```

构建产物为 `chronote.exe`（路径取决于 Cargo target 目录配置），直接运行即可。首次启动为空数据目录，不预置示例数据或欢迎笔记。

> 编译资源提示：所有会编译的 Cargo 命令请显式加 `--jobs 2`，不要并行运行多个 Cargo 构建；开发机曾因 Cargo 高并发导致整机卡死。

## 测试与质量门

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --jobs 2 -- -D warnings
cargo test --workspace --jobs 2
bash scripts/structure-guards.sh
npm --prefix ui run check      # tsc --noEmit + eslint + node --test
npm --prefix ui run build
```

- Rust 工作区测试：**114 通过 / 1 忽略**（`chronote-storage` 的 release 手动性能探针 `perf_probe_snapshot_and_write`；`cargo test --release -p chronote-storage --jobs 2 perf_probe -- --ignored --nocapture`）。
- 前端单测：**44 项**（契约镜像、日期格式、备份命名、分组、图标、关联、笔记自动保存、回顾范围、主题）。
- 结构守卫：禁止 `unsafe`、纯逻辑 crate 不依赖 Tauri、前端零网络、能力逐项授权、依赖版本只在根 `Cargo.toml` 声明、字体分片与许可证齐全。
- 真机走查（WebView2 调试端口 + CDP）覆盖全部验收场景，记录与截图见 [`docs/reports/`](docs/reports/)。性能实测（release，10,000 任务 / 1,000 篇平均 5,000 字符笔记）全部预算内，详见 [`docs/reports/S8-polish-acceptance.md`](docs/reports/S8-polish-acceptance.md)。

## 数据与隐私

- 数据目录：`%LOCALAPPDATA%\com.chronote.app\`（`chronote.db`，SQLite WAL，独占锁 + 单实例）。
- 全部功能离线可用；界面不发起网络请求，不包含账号、同步、云、AI、提醒、协作、附件等功能。
- 笔记 Markdown 预览仅输出白名单元素：原始 HTML 丢弃、图片只保留替代文字、链接仅放行 `http` / `https` 且由系统浏览器打开。
- 备份文件为 UTF-8（无 BOM）JSON，包含全部任务、笔记、关联、时间信息与回收站对象；不含窗口状态、搜索条件与 `meta`。校验与恢复规则见技术方案 §7。

## 目录结构

```text
chronote/
├─ crates/
│  ├─ chronote-core/      领域实体、校验、状态流转、排序、搜索与全部页面投影
│  ├─ chronote-storage/   SQLite 建表 / 迁移、CRUD、事务、快照、备份恢复
│  └─ chronote-markdown/  受限 Markdown → 白名单安全 HTML
├─ src-tauri/             Tauri 2 应用壳：IPC 命令、状态、窗口、能力配置
├─ ui/                    React 19 + TypeScript + Vite 前端（src、tests、public/fonts）
├─ fixtures/contract/     契约夹具（Rust serde 类型 ↔ 前端 TS 镜像）
├─ scripts/               结构守卫、字体 / 图标资源脚本
├─ docs/                  产品、技术、界面设计文档与各切片验收记录
├─ 原型/                  单文件视觉原型（评审用）
├─ AGENTS.md              仓库开发约定与红线
└─ README.md
```

## 文档索引

- [产品设计 v0.1](docs/product-design-v0.1.md) —— 需求权威（规则 5.x～8.x、验收 AC-01～AC-38）
- [技术方案 v0.1](docs/technical-design-v0.1.md) —— 分层、数据模型、事务边界、IPC、备份格式、测试矩阵、实施切片
- [界面设计 v0.3](docs/ui-design-v0.3.md) —— 令牌、字阶、布局、控件、主题、动效与状态表（当前界面权威）
- [单文件原型](原型/chronote-主界面.html) —— 视觉与交互原型
- [验收记录](docs/reports/)：
  - S0 地基：`S0-foundation.md`
  - S1 任务与今日：`S1-tasks-today.md`
  - S2 计划：`S2-plan.md`
  - S3 笔记：`S3-notes.md`
  - S4 双向关联：`S4-links.md`
  - S5 回顾：`S5-review.md`
  - S6 回收站与设置窗口：`S6-trash-settings.md`
  - S7 备份与恢复：`S7-backup-restore.md`
  - S8 打磨与验收（最终）：`S8-polish-acceptance.md`
- [AGENTS.md](AGENTS.md) —— 开发约定、红线、常用命令与切片状态

## 当前状态

版本 `0.1.0`（首版）。实施切片 **S0～S8 全部落地并验收**：Rust 114 项测试（+1 手动性能探针）、前端 44 项单测、结构守卫与真机自动化走查全部通过；产品文档 AC-01～AC-38 逐条核对完成。

## 字体与许可

界面捆绑 **Inter Variable**（拉丁）与 **Noto Sans SC Variable**（中文子集），均采用 SIL Open Font License 1.1；许可证原文随字体位于 `ui/public/fonts/`（`LICENSE-Inter.txt`、`LICENSE-NotoSansSC.txt`）。其余依赖的许可信息见各自包元数据。
