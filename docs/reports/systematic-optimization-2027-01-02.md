# 系统性优化验收记录（2027-01-02；第二轮，Rust 侧；v0.5.4 发布）

技术方案 §36。所有者要求「用 Rust 优化相关的 skill 对项目再做一轮系统性优化」。做法与上一轮（§35）相同：**先量后改、改完再量**，不改口径、不改界面、不改 schema / 备份版本（仍是 v4）、不加命令与工具（35 个不变）、**不新增任何依赖**（`Cargo.toml` / `Cargo.lock` 无改动）；只去掉量出来的开销。每一项都有改前 / 改后同一台机器、同一份数据、同一套探针的对照（各 3 轮取中位数）；量过没改善的如实写在 §5；量出来但属于别的问题的写在 §6。

方法来自 `rust-router` → `m10-performance`（先量、别猜；算法 > 数据结构 > 分配 > 缓存）。这一轮最有价值的一课是**第一个假设被数据推翻**：原以为搜索慢在 SQLite 的 LIKE 匹配，准备把扫描搬到 Rust；探针一量，Rust 流式扫描反而比 LIKE 慢 30%，而「只把正文从溢出页读出来、不做任何匹配」就要 120 ms——成本在读页，不在匹配。换成连接级 `mmap_size` 之后，所有读正文路径直接砍半。见 §3。

## 0. 概要

| 层 | 改了什么 | 实测（改前 → 改后，release，中位数） |
| --- | --- | --- |
| 存储 | 连接开 `mmap_size`（主连接 + 启动自检的只读连接）；库文件变长后惰性重映射（`Db::refresh_mmap`） | `search_notes` 5000 篇只命中 1 条 115–122 → **66–68 ms**（−43%）；未链接提及冷扫 129–139 → **80–86 ms**（−37%）；冷页缓存下的 `load_workspace` 9.6 → **7.5 ms**（−22%）；85 MB 库的 `quick_check` 73–77 → **4.1 ms**（−94%） |
| 存储 | `search_notes_limited`（助手 `list_notes`）从「count + 分页各扫一遍 LIKE」改成一遍（id 投影上的窗口计数），总数仍精确 | 5000 篇未命中 230–264 → **65–75 ms**（−71%）；命中全部 24.7–27.5 → **5.7–5.9 ms**（−79%） |
| 存储 | `list_note_excerpts` 一遍拼装：不再把整张缓存 clone 进中间表、末尾逐个 `remove`；整表 `retain` 只在条数不一致时做 | 缓存热 2.5–3.0 → **1.3–1.5 ms**（−48%，每次保存后的 `view_notes` 都付这一笔） |
| 存储 | 未链接提及回到模块头注释写的流式全扫（借用正文、同一个 `str::find`），粗筛从「ASCII 不区分大小写的 LIKE」变成与精确判定一致；标题改两列查询不为拿标题读整篇正文 | 同上 −37% 里约 6 个百分点来自这一项（同一轮对照 68.7 → 60.7 ms，−12%） |
| 应用壳 | Markdown 导出不再逐文件 `sync_all`（`write_text_atomic_nosync`；temp + rename 的原子性保留；备份与每日本地快照照旧 sync） | 300 个文件 851–900 → **76–89 ms**（−90%；导出 2562 篇从约 7 s 到约 0.7 s） |

数据规模：存储层探针 1,000 任务 / 5,000 篇（正文约 14 KB/篇、共 71 MB；活笔记一半带 2 个标签），与上一轮同一份种子。所有者真实库 2,562 篇，按缩放探针插值，搜索从约 85 ms 到约 40 ms、助手限量搜索未命中从约 125 ms 到约 30 ms。

## 1. 怎么量的

- **基线**：先用未改动的代码把 5 个现有探针各跑 3 轮（`perf_probe_snapshot_and_write` / `perf_probe_notes_history_backup` / `perf_probe_note_search_scaling` / `perf_probe_notes_list` / markdown 的 `perf_probe_render_reported_overhead`），再改代码、同一套探针再跑 3 轮。原始日志在仓库外 `F:\cargo-target\walkthroughs\perf-2027-01-02\`（`base-*` / `final-*`）。测量期间不跑编译；所有 cargo 命令 `--jobs 2` 串行。
- **新探针**（都在 `crates/chronote-storage/src/tests/perf_probe_test.rs`，`--ignored` 手动跑，release）：
  - `perf_probe_scan_backends`：搜索 / 限量搜索 / 提及的几种后端并排对照，差分断言结果逐条相同；提及缓存里 100 个目标时保存 10 万字笔记的代价。
  - `perf_probe_scan_matrix`：把 I/O 变量固定住（4 种 PRAGMA 配置）再比后端——把「读页」与「匹配」两项成本分开。
  - `perf_probe_pragmas`：`cache_size` / `mmap_size` 对快照重建、搜索、`quick_check` 的影响，含「打开时(生产)」配置；mmap 的编译期上限。
  - `perf_probe_export_write`：逐文件 `sync_all` 的代价。
  - `perf_probe_core_views`：`view_today` / `view_review` / `view_plan_day` / `view_plan_week` / `workspace_overview` / `view_tasks` 在 1 万任务 / 5000 篇快照上——此前从未单独量过（放在存储 crate 的测试里是因为要用它的种子，被测函数都在 core）。
  - `perf_probe_c3_backup`：1,000 篇 × 15 版（约 242 MB 备份）的创建 / 检查 / 恢复——Plan §4.1 的 C3 此前「未验」（见 §6 为什么不是 50 版）。
- 顺手修了 `perf_probe_notes_history_backup` 里过时的 `"0.2.2"` 版本字面量（→ `env!("CARGO_PKG_VERSION")`）。
- **差分测试**（普通 `#[test]`，CI 常驻）：`limited_search_matches_legacy_double_scan_sql`（旧的双扫 SQL 留在测试里当预言机；查询集含中文、ASCII 大小写、`%` / `_` / `\` 字面量、首尾空白、未命中、命中数少于 / 等于 / 多于 limit、同一更新时间按 id 倒序、回收站排除、标签按名字排序）与 `note_mentions_match_legacy_like_prefilter`（旧的 LIKE 粗筛当预言机；裸标题 / 书名号 / 同一篇两种都有 / ASCII 大小写差异 / 已链接来源 / 自己 / 回收站 / 标题首尾空白）。`file_db_uses_wal_full_sync_foreign_keys_and_exclusive_locking` 多一条 `mmap_size` 断言。
- 两个教训（也写进了 AGENTS §4）：探针种的是**新建库**，Windows 的 `winFetch` 只在第一次取页时按当时的文件大小映射一次，文件后来长到 85 MB 也不扩——「打开时设 mmap」在探针里看起来完全无效，而「运行时重设」有效，差别不在时机而在文件当时的大小；机器负载会让绝对值整体漂 13 倍（一次 `load_workspace` 从 8 ms 变成 118 ms），同一轮里的相对关系仍然可用，跨轮的绝对值不可比。

## 2. 存储（改前 → 改后；同一台机器，release；三轮的中位数）

| 探针指标 | 改前（r1 / r2 / r3） | 改后（r1 / r2 / r3） | Δ |
| --- | --- | --- | --- |
| `search_notes` 5000 篇，只命中 1 条 | 122.4 / 116.2 / 114.7 | 65.6 / 68.0 / 68.2 | **−43%** |
| `search_notes` 5000 篇，命中 ≥ 4000 | 152.6 / 138.9 / 139.8 | 79.7 / 80.2 / 80.4 | **−44%** |
| `note_mentions` 5000 篇，冷扫描（200 篇提到目标） | 138.6 / 131.2 / 128.6 | 85.5 / 80.5 / 86.0 | **−37%** |
| `list_note_excerpts` 5000 篇，缓存热 | 3.02 / 2.83 / 2.54 | 1.45 / 1.50 / 1.30 | **−48%** |
| `load_workspace`（1,000 任务 / 5,000 篇） | 6.57 / 6.26 / 6.97 | 6.32 / 6.36 / 6.45 | −4%（噪声内） |
| `load_workspace`（10,000 任务 / 1,000 篇） | 8.85 / 8.97 / 8.75 | 9.06 / 8.94 / 8.78 | 0 |
| 1 万任务的行映射（`q_tasks_plain_mapped`） | 6.14 / 6.05 / 6.18 | 6.04 / 6.18 / 5.92 | 0 |
| 核心任务搜索 | 0.67 / 0.61 / 0.59 | 0.65 / 0.92 / 0.65 | 0 |
| `search_notes` 1,000 篇，高命中 / 无命中 | 30.5 / 30.4 / 31.9 ｜ 22.0 / 22.5 / 22.6 | 15.9 / 15.6 / 16.0 ｜ 13.7 / 13.3 / 13.9 | −49% ｜ −39% |
| 长笔记保存（10 万字，含 fsync） | 5.15 / 5.24 / 5.23 | 5.56 / 5.45 / 5.61 | +6%（写路径不受益；在 15% 规则内） |
| 备份创建（1,000 篇 / 20 版） | 137.5 / 135.9 / 139.6 | 118.2 / 115.6 / 130.9 | −12% |
| 备份恢复（同上） | 458.6 / 458.3 / 511.0 | 438.0 / 459.1 / 449.3 | −3%（噪声内） |
| Markdown 渲染 10 万字 | 1.74 | 1.65 / 1.51 / 1.70 | 0 |

缩放探针（`search_notes` 全量，中位数）：

| 篇数 | 改前 高命中 / 未命中 | 改后 高命中 / 未命中 |
| --- | --- | --- |
| 1,000 | 30.3–35.6 / 22.4–24.0 | 15.7–16.7 / 13.4–13.9 |
| 3,000 | 98.6–99.9 / 71.8–73.2 | 46.5–49.9 / 40.0–41.2 |
| 5,000 | 160.6–176.2 / 118.4–139.4 | 76.1–77.6 / 66.0–70.8 |

限量搜索（`search_notes_limited`，助手 `list_notes` 用）：

| 篇数 | 改前 高命中 / 未命中 | 改后 高命中 / 未命中 |
| --- | --- | --- |
| 1,000 | 6.2 / 42.5 | 2.1–2.3 / 13.4–14.2 |
| 3,000 | 16.8 / 144.7 | 3.8–4.1 / 39.7–41.1 |
| 5,000 | 24.7–27.5 / 233.7–263.8 | 5.7–5.9 / 65.1–74.6 |

只在探针里量的（改前数字来自实现前跑的同一探针）：

| 项目 | 改前 | 改后 |
| --- | --- | --- |
| `PRAGMA quick_check`，85 MB 库 | 73.3 / 77.2 ms | 4.1 / 4.3 ms |
| 导出 300 个约 10 KB 的文件 | 851 / 900 ms | 76 / 89 ms |
| C3（1,000 篇 × 15 版，242 MB）创建 / 检查 / 恢复 | 1206 / 996 / 3305 ms | 1088 / 914 / 2601 ms（恢复 −21%，三轮机器负载不同，只作参考） |

## 3. 证据链：为什么是 mmap，而不是匹配器

`perf_probe_scan_matrix`（5,000 篇，正文 71 MB；每格「中位数」；「只读正文」= 把全部活笔记正文从 SQLite 取出来不做任何匹配）：

| 配置 | 只读正文 | hit-1 SQL / Rust | miss SQL / Rust | hit-all SQL / Rust | 限量·未命中 双扫 / 窗口 / Rust | 提及冷扫 LIKE / Rust |
| --- | --- | --- | --- | --- | --- | --- |
| 默认 | 119.7 | 135.0 / 179.9 | 134.6 / 186.0 | 168.7 / 188.4 | 277.5 / 143.0 / 170.4 | 138.1 / 122.2 |
| mmap=256MB | **55.8** | **71.0** / 79.9 | **72.6** / 76.0 | 91.5 / 78.6 | 135.6 / **68.3** / 70.3 | **71.5** / 62.4 |
| cache=256MB | 130.3 | 126.9 / 148.0 | 115.2 / 122.4 | 139.2 / 130.7 | 241.3 / 119.1 / 128.5 | 119.4 / 112.7 |
| mmap+cache | 60.9 | 69.9 / 76.4 | 70.0 / 75.0 | 89.9 / 83.1 | 144.7 / 70.5 / 73.9 | 73.0 / 62.3 |

1. **读页是地板**：默认配置下只读正文就要 120 ms；LIKE 在地板之上只多约 15 ms（≈4.7 GB/s，SQLite 的 LIKE 并不慢）。把扫描搬到 Rust 没有收益——Rust 流式扫描比 LIKE 慢 30%（每篇正文都要过一次 FFI 边界），即使换成 memchr 单遍迭代的匹配器也一样。**不搬。**
2. **mmap 砍掉的是系统调用**：71 MB 正文分布在约 1.8 万个 4 KB 溢出页上，默认每次都 `ReadFile`；mmap 直接映射 OS 页缓存。所有读正文的路径 −45～55%。`cache_size` 调大反而略差（256 MB 时 130 ms），保持缺省；两者叠加与单开 mmap 一样。
3. **限量搜索的双扫是独立的浪费**：`notes_snapshot_v2` 按 `created_at` 排、服务不了 `ORDER BY updated_at DESC`，分页查询也得全扫，所以未命中时是 2 倍。窗口计数版只多 15 ms（143 vs 135）就拿到精确总数；Rust 两遍版没有额外收益。
4. **提及**：Rust 判定是大小写敏感的 `str::find`，粗筛却用 ASCII 不区分大小写的 LIKE——SQLite 判 LIKE 时同样要把每篇正文装进内存，粗筛不省读；流式全扫快 12%，且不再为大小写不同的标题白取正文。
5. **`quick_check` −94%**：自检读遍每一页，是 mmap 受益最大的路径；启动自检走的是单独的只读连接，所以那条连接也要设。

`perf_probe_pragmas`（最终代码；同一轮）：「打开时(生产)」`load_workspace` 热 7.78 / 冷页缓存 **7.50** ms、搜索 hit-1 冷 **66.5** / 连续 **69.5** ms；「默认」（显式关掉 mmap）7.39 / **9.61** / 125.5 / 125.4；「cache=64MB」8.46 / 11.84 / 141.5 / 125.5；「mmap=256MB」7.46 / 7.55 / 71.1 / 69.7。mmap 的编译期上限 `SQLITE_MAX_MMAP_SIZE` 是 0x7fff0000（请求 4 GiB 夹回 2147418112），`MMAP_BYTES` 直接写这个数。

### 3.1 `Db::refresh_mmap`——文件增长后的重映射

Windows VFS 的 `winFetch` 只在 `pMapRegion == 0` 时按**当时**的文件大小 `winMapfile(-1)` 一次；文件后来变长不会自动扩展映射（只有 `winTruncate`、WAL 头变化触发的 `sqlite3OsUnfetch`、或把 `mmap_size` 设成**不同的值**走 FCNTL 的 `winUnmapfile + winMapfile` 才会重建）。已有的库打开时就是全量映射、新增页先进 WAL 再 checkpoint，几乎不受影响；**新建库 / 首次启动**的映射停在最初的几十 KB。`refresh_mmap` 在读路径入口（`load_workspace` / `search_notes` / `search_notes_limited` / `note_mentions` 冷路径 / `list_note_excerpts` / `capture_backup`）比较文件长度（一次 `metadata` 几微秒），变了就 `mmap_size = 0` 再设回去（几十微秒）。探针里正是靠它「打开时设的 mmap」才与「运行时重设」等价（§1 的教训）。

## 4. 走查与门

- **差分测试**（普通 `#[test]`，CI 常驻）：`limited_search_matches_legacy_double_scan_sql`、`note_mentions_match_legacy_like_prefilter`（旧实现留在测试里当预言机），`file_db_uses_wal_full_sync_foreign_keys_and_exclusive_locking` 多一条 `mmap_size` 断言。`chronote-storage` 94 → **96**。
- **全量门全过**：`cargo fmt --all --check`；`cargo clippy --workspace --all-targets --jobs 2 -- -D warnings`；`cargo test --workspace --jobs 2` **322 项**（应用壳 93、agent 21、core 61、markdown 51、storage 96）；`bash scripts/structure-guards.sh` 八条（`Cargo.toml` / `Cargo.lock` 无改动）；`npm --prefix ui run check`（tsc + eslint + **159** 项单测）；`npm --prefix ui run build`；`cargo clippy -p chronote --release --jobs 2 -- -D warnings`。
- **perf-ui-smoke**（e2e 标识符构建 + 临时数据目录；所有者的 Chronote 与 atoll 同时在跑）：改后两遍 8 项预算 **7 项达标**，`input_to_paint_100k` 中位 86 / 99 ms、p95 102 / 153（预算 50）。**改前构建（HEAD `8bec6b1` = v0.5.3，同时段）中位 84 / p95 127**——一致，是环境所致（v0.5.3 发版当天 81 / 95，当时改前 93），不是回归；它量的是 WebView2 里 10 万字 textarea 的布局，两帧内不触发保存，本轮没有碰这条路径。UI 侧其它指标在 1,000 篇规模下噪声大于本轮的存储层收益：`notes_search_including_debounce` p95 255 / 225（改前 219；历次 265–358）、`backup_create_10_revisions` 112 / 145 ms（改前 118；历次 139–159）、切到笔记页 p95 103 / 149（预算 300）、打开 10 万字 112 / 134、历史全预览 159 / 161。**UI smoke 本轮只作回归哨兵；收益在存储层探针里量**（§2）。
- smoke 用 `TAURI_CONFIG='{"identifier":"com.chronote.app.e2e"}'` 的隔离构建（存在 `F:\cargo-target\e2e-perf\`，含改前 `chronote-release-before.exe`）；测完已按普通命令重建 debug / release 两个 exe。
- 原始日志（仓库外）：`F:\cargo-target\walkthroughs\perf-2027-01-02\`——`base-*`（基线 3 轮）、`evidence-*`（实现前的证据探针）、`c1-*`（codegen-units A/B）、`final-*`（改后 3 轮）、`gate-*`（全量门）、`smoke-*`、`build-*`。
- 所有者明确指示「提交推送发新版」；发布验证见 §4.1。

## 4.1 发布验证（2027-01-02）

所有者明确指示「提交推送发新版」。提交 `2f56879`（perf）、`88c8ccf`（docs）、`dd094bd`（发版 v0.5.4）；推送走直连，tag `v0.5.4`。CI 53238163183 **success**，Release 53238198636 **success**（02:50:45Z → 03:21:03Z，Build signed NSIS release）。`verify-release.mjs 0.5.4`：**7 / 7**——minisign 签名与 trusted comment（version:0.5.4）、latest.json 版本 / windows-x86_64 / 签名一致 / 下载地址指向该 tag、安装包含双 exe；安装包 15,683,678 字节，SHA-256 `7ceb942ed32f7ff99ac35ae851df8819059a4a22b8fbd3aff5458010b5496c71`。解包冒烟本机 3 / 4（等 WebView2 调试端口超时——已安装版单实例在运行，与历次发布相同；解包出的 `chronote.exe` 25,394,688 字节），CI 上同样 3 / 4（步骤日志 SUMMARY 3/4，runner 缺 WebView2 运行时；应用本身已启动并写了每日快照）。发布说明已用 `gh release edit` 写入（含固定两行：数据库结构变更：否；回滚方式：直接覆盖安装 v0.5.3；以及 §6 的已知问题）。发布后几分钟内所有者已安装的应用自动更新到 0.5.4（运行中进程的文件版本已是 0.5.4）——本轮改动已在真实库上生效。资产经代理用 `curl -C -` 从 `releases/download/v0.5.4/` 公开地址下载（`api.github.com` 的资产端点未认证会撞速率限制）。

## 5. 量过但没动的（如实记录）

- **把搜索扫描搬到 Rust**（流式读正文 + memchr 首字节跳跃）：见 §3，比 LIKE 慢 30%；差分断言结果相同，但代价更高。还发现一个陷阱：首字节在中文正文里很密（搜「性能」时满篇「性」），每遇一个候选就重启 `memchr` 的写法会被重启开销吃掉，要单遍迭代——但即使这样也没有收益，因为地板在 I/O。**不加 `memchr` 依赖**。
- **`codegen-units = 1`（只对 workspace 三个 lib crate）**：快照 9.1–9.7 → 8.7–9.2 ms、行映射 6.3–7.1 → 6.0–6.5 ms（−3～4%），全在机器噪声带内，没有 ≥5% 的稳定改善。不加。
- **`cache_size` 调大**：§3 第 2 点，没有帮助。
- **提及摘要窗口化**（不为整篇正文建 `Vec<char>`，与 §35 的片段同一做法）：200 条命中 117 → 115 ms，量不出差别；每条命中约 10 µs。不做。
- **提及缓存失效的逐目标 `SELECT title` 合成 `IN`**：缓存里 100 个目标时保存 10 万字笔记 5.95 → 6.81 ms（+0.9 ms），其中查询约 0.3 ms；典型笔记（5 KB）约 0.1 ms。不做。
- **恢复备份逐行 `prepare` 改预编译**：C3 恢复 2.6–3.3 s，1.6 万行的语句编译约 80 ms（2%）；时间在 242 MB JSON 的解析与写入上（Plan §11 的「备份流式化」，P7 门控）。不做。
- **`update_note` 的多次正文拷贝**（两次读、六次 clone、`summary_of_revision(revision.clone())`）：10 万字保存 5.2–5.6 ms 以 fsync 为主；量了没动。
- **核心投影**（首次有数字，1 万任务 / 5000 篇）：`view_today` 2.7 ms、`view_review` 3.8、`view_plan_day` 0.6、`view_plan_week` 0.5、`workspace_overview` 1.3、**`view_tasks(全部)` 6.4–8.8 ms**（9,729 行各 5 个 String 克隆，再加 IPC 序列化与前端解析）。属于 P7「轻量 / 增量 IPC」门控范围（§6）。
- **`note_save_long` +6%**：写路径不受益于 mmap，映射页被改写时 SQLite 要先拷一份；在 15% 规则内，如实记录。

## 6. 量出来但属于别的问题的（未改，需所有者决定）

- **备份超过 256 MB 时能写出、不能检查 / 恢复**。`MAX_BACKUP_BYTES`（256 MB，技术方案 7.3 步骤 1）只在读取侧（`load_backup`）生效，`create_backup` 与每日本地快照都不检查。Plan §4.1 定义的 C3（1,000 篇 × 50 版）按种子的正文长度是约 750 MB 的备份文件——探针第一次跑就是这样失败的（`inspect: 文件无效：备份文件超过 256 MB`）。所有者当前的真实库（2,562 篇、导入笔记没有历史版本）离这个量级很远，但重度长文用户会撞上：每天写的本地快照全都是不可恢复的。建议创建侧对「将超过可恢复上限」的备份拒绝或至少在设置里警示（fail-closed，与仓库一贯的做法一致）；根因是备份整份读进内存再解析，那是 P7 的「备份流式化」。本轮不改（涉及设计文档定义的口径）。
- **启动时每日本地快照争抢 DB 锁**：`auto_backup::spawn_startup` 启动即持有 DB 锁做一次全量捕获（读出全部正文），首屏的 `view_notes` / `note_get` / `view_note_links` 要等它；1,000 篇约 20–50 ms，真实库可能上百毫秒。mmap 已让这一步快了一截；要再往前得把捕获推迟几秒（行为时序变化），本轮不动。
- **`view_tasks(全部)` 与 IPC 载荷**：§5 末的数字。P7「轻量 / 增量 IPC」的触发条件是「行传输占刷新 ≥30% **且**对应时延目标未达标」——任务页切换 p95 约 50 ms（预算 300 ms）达标，所以不触发；这里只留下证据。
