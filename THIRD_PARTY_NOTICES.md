# 第三方组件与许可证说明

时简 Chronote 使用以下开源组件构建。完整的依赖清单与精确版本见根目录的 `Cargo.lock` 与 `ui/package-lock.json`；各组件的许可证原文随其包分发。本文件不是法律意见，仅作归属说明。

## 随应用分发的字体

| 组件 | 用途 | 许可证 | 位置 |
| --- | --- | --- | --- |
| Inter Variable | 拉丁界面字体 | SIL Open Font License 1.1 | `ui/public/fonts/LICENSE-Inter.txt` |
| Noto Sans SC Variable（中文子集） | 中文界面字体 | SIL Open Font License 1.1 | `ui/public/fonts/LICENSE-NotoSansSC.txt` |

## Rust 依赖（`Cargo.lock`）

主要直接依赖及常见许可证（以各 crate 元数据为准）：

| Crate | 用途 | 许可证 |
| --- | --- | --- |
| tauri / tauri-build / tauri-plugin-* | 桌面应用壳、单实例、外链、文件对话框、在线升级、全局热键（快速捕获） | MIT OR Apache-2.0 |
| serde / serde_json | 序列化与 IPC 契约 | MIT OR Apache-2.0 |
| thiserror | 错误类型 | MIT OR Apache-2.0 |
| chrono | 日期与时间 | MIT OR Apache-2.0 |
| uuid | 本地对象 ID | Apache-2.0 OR MIT |
| pulldown-cmark / pulldown-cmark-escape | 受限 Markdown 解析与转义 | MIT |
| rusqlite（bundled SQLite） | 本地存储；SQLite 本身为公有领域 | MIT |
| sha2 | 备份校验和 | MIT OR Apache-2.0 |
| reqwest | 内置 AI 助手按用户配置访问模型端点 | MIT OR Apache-2.0 |
| rig-core / rig-harness / rig-harness-protocol / rig-ecs / rig-basics / rig-memory / rig-tools / rig-cassette | 内置 AI 助手运行时（模型连接、agent 内核、会话存储、上下文压缩、效果日志） | MIT |
| bevy_app / bevy_ecs（经 rig-harness 引入，无渲染） | rig-harness / rig-ecs 的 ECS 与调度底座 | MIT OR Apache-2.0 |
| tiny_http | 应用壳工具网关与助手进程本机回环 HTTP 接口 | MIT OR Apache-2.0 |

传递依赖（tokio、hyper、tower、windows-sys、rustls / native-tls 等）的许可证以 `Cargo.lock` 对应版本为准，通常为 MIT / Apache-2.0 / BSD-3-Clause / ISC / Zlib 等宽松许可证。

## 前端依赖（`ui/package-lock.json`）

| 包 | 用途 | 许可证 |
| --- | --- | --- |
| react / react-dom | 界面渲染 | MIT |
| @tauri-apps/api / @tauri-apps/plugin-dialog / @tauri-apps/cli | Tauri 前端 API 与构建 CLI | MIT OR Apache-2.0 |
| vite / @vitejs/plugin-react | 前端构建 | MIT |
| typescript | 类型检查 | Apache-2.0 |
| eslint / typescript-eslint | 静态检查 | MIT |
| @fontsource-variable/inter / @fontsource-variable/noto-sans-sc | 字体资源（字体本身 OFL 1.1） | MIT（包代码） / OFL 1.1（字体） |

如你分发修改后的二进制，请一并保留上述许可证与归属声明，并核对新增依赖的许可证。
