//! chronote-agent：时简 Chronote 的 rig-harness headless 助手进程。
//!
//! 由应用壳（chronote.exe）按需拉起：
//! - 启动时绑定 127.0.0.1 随机端口，向 stdout 打印一行握手 JSON
//!   `{"port":<port>,"token":"<64 位 hex>"}`；
//! - 模型循环、会话日志（rig-memory DirStore）、上下文压缩、效果日志由 rig-harness 提供；
//! - 工具定义与执行经应用壳工具网关（只读回环 + Bearer Token）交回应用壳，
//!   写事务与高风险确认卡片仍由应用壳统一处理；
//! - 流式文字与工具活动事件 POST 回应用壳 `/event`，前端保持零网络。

#![forbid(unsafe_code)]

mod bridge;
mod config;
mod prompt;
mod remote_tools;
mod runtime;

use std::io::Write;

use bevy_app::prelude::*;
use rig_harness::prelude::{AppCliExt, ExitWhenUnread, Front, Home, KeepRunning, RigHome};
use rig_harness::{HeadlessPlugins, RigHarnessPlugins};
use serde_json::json;

use crate::bridge::{start_http, HttpShared};
use crate::config::AgentConfig;
use crate::runtime::ChronoteAgentPlugin;

fn main() -> AppExit {
    let config = match AgentConfig::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[chronote-agent] 配置无效：{error}");
            std::process::exit(1);
        }
    };
    let shared = HttpShared::new();
    let endpoint = match start_http(shared.clone()) {
        Ok(endpoint) => endpoint,
        Err(error) => {
            eprintln!("[chronote-agent] 启动回环接口失败：{error}");
            std::process::exit(1);
        }
    };
    // 握手必须在任何 rig 日志输出之前：应用壳读取 stdout 第一行解析端口与 Token。
    if writeln!(
        std::io::stdout(),
        "{}",
        json!({ "port": endpoint.port, "token": endpoint.token })
    )
    .and_then(|_| std::io::stdout().flush())
    .is_err()
    {
        eprintln!("[chronote-agent] 无法写出握手信息");
        std::process::exit(1);
    }

    let mut app = App::new();
    app.set_error_handler(rig_harness::error::warn);
    app.add_front(Front::new("chronote-agent").on_terminal());
    app.add_front(Front::new("chronote-agent").headless());
    // rig 的家（每次运行的 scratch / 日志）放在应用自己的数据目录，不写用户主目录 ~/.rig。
    app.insert_resource(RigHome(Home::at(config.data_dir.join("agent").join("rig"))));
    app.add_plugins((HeadlessPlugins, RigHarnessPlugins));
    app.add_plugins(ChronoteAgentPlugin::new(config, shared));
    // 常驻语义：空闲不退出，stdout 没人读也不退出（输出面是应用壳的回环接口）。
    app.world_mut().remove_resource::<ExitWhenUnread>();
    app.world_mut().spawn(KeepRunning);
    rig_harness::run(app)
}
