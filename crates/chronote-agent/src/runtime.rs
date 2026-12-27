//! rig-harness 运行时装配：模型、根助手、会话存储、压缩、远端工具、回合与流式事件。

use std::io::Read;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use bevy_app::prelude::*;
use bevy_ecs::prelude::*;
use rig_core::completion::{AssistantContent, Message};
use rig_core::conversation::Author;
use rig_core::conversation::Conversation as CoreConversation;
use rig_core::message::AssistantMessage;
use rig_ecs::agent::StopTurn;
use rig_ecs::model::ModelRefused;
use rig_ecs::session_log::SessionStore;
// ActiveTurn / StopReached 来自 rig_harness::prelude（rig_ecs::prelude 再导出）。
use rig_harness::prelude::*;
use serde::Serialize;
use serde_json::{json, Value};

use crate::bridge::{EventSink, HttpShared};
use crate::config::{build_models, AgentConfig};
use crate::prompt::{self, Capabilities};
use crate::remote_tools;

pub const ROOT_AGENT_ID: &str = "chronote-assistant";

/// 会话「已经见过」的工具清单落盘位置（`<dataDir>/agent/tools-seen.txt`，一行一个工具名）。
/// 与 rig 会话目录分开：清空对话由应用壳一并删除；用它判断旧会话是否需要能力变化提示。
const TOOLS_SEEN_FILE: &str = "tools-seen.txt";

/// 一条用户消息最多自动纠正一次，避免模型反复拒绝时来回循环。
const MAX_WEB_CORRECTIONS: u8 = 1;

#[derive(Resource, Clone)]
struct ConfigRes(AgentConfig);

#[derive(Resource, Clone)]
struct SharedHttp(HttpShared);

#[derive(Resource, Clone)]
struct Events(EventSink);

#[derive(Resource, Default)]
struct RootAgent(Option<Entity>);

#[derive(Resource, Default)]
struct CurrentDate(String);

#[derive(Resource, Default)]
struct TurnState(Option<PendingTurn>);

/// StopTurn 已到达根助手（回合已移除）——停止回合收尾的信号。
/// 流式中的停止会把回合实体直接 despawn：TurnOutcome / Settled 都不会写，
/// rig 的官方「回合没了」信号就是 StopReached（技术方案 §27 停止回合）。
#[derive(Resource, Default)]
struct StopObserved(bool);

/// 本次进程注册成功的工具名（应用壳已按开关过滤）；读取清单失败时为空。
#[derive(Resource, Default)]
struct RegisteredTools(Vec<String>);

/// 注册的工具清单对应的联网 / 浏览器能力。
#[derive(Resource, Clone, Copy, Default)]
struct CapsRes(Capabilities);

/// 旧会话还没见过的工具清单变化：`(提示文本, 当前清单)`，只在下一条用户消息前注入一次。
#[derive(Resource, Default)]
struct CapabilityNotice(Option<(String, Vec<String>)>);

struct PendingTurn {
    reply: Sender<Value>,
    entries: Vec<DisplayEntry>,
    next_message_index: usize,
    /// 本回合（含纠正前的回合）是否调用过联网工具。
    web_tool_called: bool,
    /// 已经自动纠正过几次。
    corrections: u8,
    /// 纠正前被搁置的模型回答：纠正成功就丢弃，纠正失败再放回去。
    set_aside: Vec<DisplayEntry>,
}

#[derive(Clone, Debug, Serialize)]
struct DisplayEntry {
    role: String,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_name: Option<String>,
}

enum TurnEnd {
    Answered(String),
    Failed(String),
    Stopped,
}

pub struct ChronoteAgentPlugin {
    config: AgentConfig,
    shared: HttpShared,
}

impl ChronoteAgentPlugin {
    pub fn new(config: AgentConfig, shared: HttpShared) -> Self {
        Self { config, shared }
    }
}

impl Plugin for ChronoteAgentPlugin {
    fn build(&self, app: &mut App) {
        let events = EventSink::start(&self.config);
        app.insert_resource(ConfigRes(self.config.clone()));
        app.insert_resource(SharedHttp(self.shared.clone()));
        app.insert_resource(Events(events));
        app.init_resource::<RootAgent>();
        app.init_resource::<CurrentDate>();
        app.init_resource::<TurnState>();
        app.init_resource::<StopObserved>();
        app.init_resource::<RegisteredTools>();
        app.init_resource::<CapsRes>();
        app.init_resource::<CapabilityNotice>();
        if let Some(wake) = app.world().get_resource::<Wake>() {
            self.shared.set_wake(wake.clone());
        }
        // RigHarnessPlugins 已放入默认空 Models；在恢复会话前原地注入当前提供方配置。
        match build_models(&self.config) {
            Ok((models, _reference)) => {
                if let Some(mut existing) = app.world_mut().get_resource_mut::<Models>() {
                    existing.0 = models.0;
                } else {
                    app.world_mut().insert_resource(models);
                }
            }
            Err(error) => eprintln!("[chronote-agent] 模型连接配置失败：{error}"),
        }
        // 会话日志（rig-memory DirStore）：每个助手会话一个子目录（第四批 §27 多会话），
        // 跨进程重启恢复对话；清空 / 删除会话由应用壳停进程并删对应目录。
        let sessions_dir = self
            .config
            .data_dir
            .join("agent")
            .join("sessions")
            .join(&self.config.session_id);
        if let Err(error) = std::fs::create_dir_all(&sessions_dir) {
            eprintln!("[chronote-agent] 无法创建会话目录：{error}");
        }
        eprintln!("[chronote-agent] 会话目录：{}", sessions_dir.display());
        let store: Arc<dyn rig_memory::Store> = match rig_memory::DirStore::open(&sessions_dir) {
            Ok(store) => Arc::new(store),
            Err(error) => {
                eprintln!("[chronote-agent] 打开会话存储失败，退回内存存储：{error}");
                Arc::new(rig_memory::MemoryStore::default())
            }
        };
        app.insert_resource(SessionStore(store));
        // harness 原生能力：上下文压缩 + 效果日志。
        app.add_plugins(rig_basics::compaction::CompactionPlugin);
        app.add_plugins(rig_basics::telemetry::effect_log::EffectLogPlugin);
        // 停止回合的收尾信号（§27）：StopReached = StopTurn 已把根助手的回合移除。
        // 单助手进程只有根助手一个回合来源，事件字段不可读也无妨。
        app.add_observer(
            |_trigger: On<StopReached>, mut observed: ResMut<StopObserved>| {
                observed.0 = true;
            },
        );
        if self.config.parent_pipe {
            spawn_parent_pipe_watchdog();
        }
        app.add_systems(
            Startup,
            (
                capture_wake,
                register_tools,
                setup_agent,
                plan_capability_notice,
            )
                .chain(),
        );
        app.add_systems(
            Update,
            (check_cancel, drain_say, refresh_prompt_date).before(AgentLoop),
        );
        app.add_systems(
            Update,
            (collect_stream_deltas, tool_activity)
                .chain()
                .after(AgentLoop),
        );
        app.add_systems(
            PostUpdate,
            (collect_tool_results, scan_conversation, finalize_turn).chain(),
        );
    }
}

fn spawn_parent_pipe_watchdog() {
    let spawned = std::thread::Builder::new()
        .name("chronote-agent-parent-pipe".to_string())
        .spawn(|| {
            let mut stdin = std::io::stdin();
            let mut buffer = [0u8; 64];
            loop {
                match stdin.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => continue,
                }
            }
            // 父进程退出（stdin 管道关闭）后自行退出，避免留下孤儿进程。
            std::process::exit(0);
        });
    if spawned.is_err() {
        eprintln!("[chronote-agent] 无法启动父进程看护线程");
    }
}

fn capture_wake(wake: Res<Wake>, shared: Res<SharedHttp>) {
    shared.0.set_wake(wake.clone());
}

fn register_tools(world: &mut World) {
    let config = world.resource::<ConfigRes>().0.clone();
    match remote_tools::register_remote_tools(world, &config) {
        Ok(names) => {
            eprintln!("[chronote-agent] 已注册 {} 个工具", names.len());
            world.insert_resource(RegisteredTools(names));
        }
        Err(error) => eprintln!("[chronote-agent] 读取工具清单失败：{error}"),
    }
}

fn setup_agent(world: &mut World) {
    let config = world.resource::<ConfigRes>().0.clone();
    let names = world.resource::<RegisteredTools>().0.clone();
    let caps = Capabilities::from_tool_names(names.iter().map(String::as_str));
    let reference = config.model_reference();
    let existing = {
        let mut query = world.query_filtered::<(Entity, &AgentId), With<Agent>>();
        query
            .iter(world)
            .find(|(_, id)| id.0 == ROOT_AGENT_ID)
            .map(|(entity, _)| entity)
    };
    let agent = match existing {
        Some(entity) => entity,
        None => spawn_root(world, AgentId(ROOT_AGENT_ID.to_string()))
            .insert(Name::new(ROOT_AGENT_ID))
            .id(),
    };
    let today = prompt::today_local();
    world.entity_mut(agent).insert((
        Name::new(ROOT_AGENT_ID),
        SystemPrompt(prompt::build_system_prompt(&today, caps)),
        ToolAccess::all(),
    ));
    connect_agent(world, agent, &reference);
    world.resource_mut::<RootAgent>().0 = Some(agent);
    world.resource_mut::<CurrentDate>().0 = today;
    world.insert_resource(CapsRes(caps));
    eprintln!("[chronote-agent] 主助手已装配：{reference}");
}

fn tools_seen_path(config: &AgentConfig) -> std::path::PathBuf {
    config.data_dir.join("agent").join(TOOLS_SEEN_FILE)
}

fn parse_tool_list(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn persist_tools_seen(path: &std::path::Path, names: &[String]) {
    let write = || -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, format!("{}\n", names.join("\n")))
    };
    if let Err(error) = write() {
        eprintln!("[chronote-agent] 无法记录会话已见过的工具清单：{error}");
    }
}

/// 旧会话（恢复出至少一条消息）还没见过当前工具清单时，安排一条能力变化提示；
/// 没有旧会话或清单未变时，直接把当前清单记为「已见过」。
fn plan_capability_notice(world: &mut World) {
    let config = world.resource::<ConfigRes>().0.clone();
    let names = world.resource::<RegisteredTools>().0.clone();
    if names.is_empty() {
        return;
    }
    let root = world.resource::<RootAgent>().0;
    let has_session = root
        .and_then(|agent| world.get::<Conversation>(agent))
        .is_some_and(|conversation| !conversation.messages().is_empty());
    let path = tools_seen_path(&config);
    let seen = std::fs::read_to_string(&path)
        .ok()
        .map(|text| parse_tool_list(&text))
        .filter(|list| !list.is_empty());
    let notice = if has_session {
        prompt::capability_notice(seen.as_deref(), &names)
    } else {
        None
    };
    match notice {
        Some(text) => world.resource_mut::<CapabilityNotice>().0 = Some((text, names)),
        None => persist_tools_seen(&path, &names),
    }
}

fn connect_agent(world: &mut World, agent: Entity, reference: &str) {
    let connected = world
        .get_resource::<Models>()
        .map(|models| models.connect(reference));
    match connected {
        Some(Ok(connection)) => {
            world
                .entity_mut(agent)
                .insert((ModelChoice(reference.to_string()), connection))
                .remove::<ModelRefused>();
        }
        Some(Err(error)) => {
            let why = Models::cannot_use(reference, &error);
            eprintln!("[chronote-agent] 模型连接失败：{why}");
            world
                .entity_mut(agent)
                .insert((ModelChoice(reference.to_string()), ModelRefused(why)));
        }
        None => {
            world
                .entity_mut(agent)
                .insert(ModelChoice(reference.to_string()));
        }
    }
}

fn refresh_prompt_date(
    root: Res<RootAgent>,
    caps: Res<CapsRes>,
    mut current: ResMut<CurrentDate>,
    mut prompts: Query<&mut SystemPrompt>,
) {
    let today = prompt::today_local();
    if today == current.0 {
        return;
    }
    if let Some(agent) = root.0 {
        if let Ok(mut system_prompt) = prompts.get_mut(agent) {
            system_prompt.0 = prompt::build_system_prompt(&today, caps.0);
        }
    }
    current.0 = today;
}

/// 把会话截到最后一条用户消息之前（重新生成本回合）。组件整体替换会产生 Change::Reset，
/// 日志折叠后等于截断后的历史；没有用户消息时不动。返回是否截过。
fn truncate_before_last_user(world: &mut World, agent: Entity) -> bool {
    let last_user = world.get::<Conversation>(agent).and_then(|conversation| {
        conversation
            .messages()
            .iter()
            .rposition(|message| matches!(&**message, Message::User { .. }))
    });
    let Some(cut) = last_user else {
        return false;
    };
    let kept: Vec<std::sync::Arc<Message>> = world
        .get::<Conversation>(agent)
        .map(|conversation| conversation.messages()[..cut].to_vec())
        .unwrap_or_default();
    // 直接整体替换（不先 remove）：rig 把「组件插在另一个之上」记为 Change::Reset，
    // remove 后再 insert 会被当成全新会话，旧历史不会被截掉。
    let mut entity = world.entity_mut(agent);
    entity.insert(Conversation(CoreConversation::from_messages(kept)));
    true
}

/// 停止请求（应用壳 `POST /cancel` 置位）：有在途回合时触发 rig 的 StopTurn（User 原因）。
/// rig 会保留已经流出的文字、把未完成的工具调用按停止结算，本回合随后以 Stopped 收尾
/// （内核的「Stopped.」提示走 Notice 通道，不进对话消息，展示层无需过滤）。
/// 排在 drain_say 之前：同一帧先到的停止请求不该砍掉刚投递的消息。
fn check_cancel(world: &mut World) {
    let shared = world.resource::<SharedHttp>().0.clone();
    if !shared.take_cancel() {
        return;
    }
    if !world.resource::<TurnState>().0.is_some() {
        return;
    }
    let Some(agent) = world.resource::<RootAgent>().0 else {
        return;
    };
    eprintln!("[chronote-agent] 收到停止请求，结束当前回合");
    world.commands().trigger(StopTurn::new(agent));
    eprintln!("[chronote-agent] 已触发 StopTurn");
}

/// 把 HTTP 线程排队的用户消息投给根助手（一次只允许一条在途）。
fn drain_say(world: &mut World) {
    let requests = world.resource::<SharedHttp>().0.drain();
    if requests.is_empty() {
        return;
    }
    let root = world.resource::<RootAgent>().0;
    let events = world.resource::<Events>().0.clone();
    for request in requests {
        let Some(agent) = root else {
            let _ = request.reply.send(json!({
                "ok": false,
                "error": "助手尚未就绪，请稍后重试"
            }));
            continue;
        };
        if world.resource::<TurnState>().0.is_some() {
            let _ = request.reply.send(json!({
                "ok": false,
                "error": "助手正在处理上一条消息"
            }));
            continue;
        }
        if let Some(refused) = world.get::<ModelRefused>(agent) {
            let _ = request.reply.send(json!({
                "ok": false,
                "error": refused.0.clone()
            }));
            continue;
        }
        // 重新生成本回合：把会话截到最后一条用户消息之前（含能力提示等非用户消息一并去掉），
        // 再原样投递同一段文本。组件整体替换会产生 Change::Reset，日志折叠后等于截断后的历史。
        if request.regenerate {
            truncate_before_last_user(world, agent);
        }
        let start_index = world
            .get::<Conversation>(agent)
            .map(|conversation| conversation.messages().len())
            .unwrap_or(0);
        world.resource_mut::<TurnState>().0 = Some(PendingTurn {
            reply: request.reply,
            entries: Vec::new(),
            next_message_index: start_index,
            web_tool_called: false,
            corrections: 0,
            set_aside: Vec::new(),
        });
        events.activity("正在思考…");
        let text = request.text.trim().to_string();
        // 旧会话还没见过当前工具清单（应用升级或开关变化）：先把能力变化提示放进对话，
        // 以 plugin 作者投递且不要求回答（Inform），排在用户消息之前，避免模型沿用
        // 「我没有联网能力」的旧回答。
        let notice = world.resource_mut::<CapabilityNotice>().0.take();
        if let Some((notice_text, names)) = notice {
            world.commands().trigger(Deliver {
                entity: agent,
                message: Incoming::new(notice_text, DeliveryMode::Inform)
                    .with_author(Author::plugin("chronote"))
                    .literal(),
            });
            persist_tools_seen(&tools_seen_path(&world.resource::<ConfigRes>().0), &names);
            eprintln!("[chronote-agent] 已向旧会话注入工具清单变化提示");
        }
        // literal：用户文本以 `/` 开头也原样发给模型，不当作 harness 斜杠命令吞掉。
        world.commands().trigger(Deliver {
            entity: agent,
            message: Incoming::new(text, DeliveryMode::Steer)
                .with_author(Author::user())
                .literal(),
        });
    }
}

fn tool_activity(
    calls: Query<(&ToolRequest, &ForAgent), Added<ToolRequest>>,
    root: Res<RootAgent>,
    events: Res<Events>,
) {
    let Some(agent) = root.0 else {
        return;
    };
    for (request, for_agent) in &calls {
        if for_agent.0 == agent {
            events
                .0
                .activity(format!("调用工具：{}", request.call.function.name.as_str()));
        }
    }
}

fn collect_stream_deltas(
    mut deltas: MessageReader<StreamDelta>,
    root: Res<RootAgent>,
    events: Res<Events>,
) {
    let Some(agent) = root.0 else {
        return;
    };
    for delta in deltas.read() {
        if delta.agent != Some(agent) {
            continue;
        }
        if let StreamEvent::Text { text, .. } = &delta.event {
            events.0.delta(text);
        }
    }
}

fn collect_tool_results(
    results: Query<(&ToolRequest, &ForAgent, &Outcome), Added<Outcome>>,
    root: Res<RootAgent>,
    mut state: ResMut<TurnState>,
) {
    let Some(agent) = root.0 else {
        return;
    };
    let Some(pending) = state.0.as_mut() else {
        return;
    };
    for (request, for_agent, outcome) in &results {
        if for_agent.0 != agent {
            continue;
        }
        let name = request.call.function.name.as_str().to_string();
        if name.starts_with("web_") {
            pending.web_tool_called = true;
        }
        let result = outcome.tool_result();
        let text = if !result.is_success() {
            let detail = result
                .output()
                .as_text()
                .map(str::to_string)
                .or_else(|| result.output().as_json().map(|value| value.to_string()))
                .unwrap_or_else(|| "工具执行失败".to_string());
            format!("失败：{}", truncate_chars(&detail, 400))
        } else if let Some(value) = result.output().as_json() {
            remote_tools::tool_preview(value)
        } else if let Some(text) = result.output().as_text() {
            truncate_chars(text, 240)
        } else {
            "已完成".to_string()
        };
        pending.entries.push(DisplayEntry {
            role: "tool".to_string(),
            text,
            tool_name: Some(name),
        });
    }
}

fn assistant_text(assistant: &AssistantMessage) -> String {
    assistant
        .content
        .iter()
        .filter_map(|content| match content {
            AssistantContent::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// 失败原因里保留给用户看的原文上限：供应商的错误体可能很长，界面只留开头。
const FAILURE_RAW_MAX_CHARS: usize = 400;

/// 把一回合的失败原因翻成用户能据以行动的一句话。rig 交来的是英文技术信息
/// （`The model call failed: HttpError: …`），直接摆给用户看不懂；第一行是中文说明，
/// 换行之后附上原文的开头备查（对话导出按行引用，界面把两段分开排）。
fn friendly_failure(why: &str) -> String {
    let lower = why.to_ascii_lowercase();
    let head = if lower.contains("context window") {
        "对话超出了模型的上下文窗口，请清空对话或换用窗口更大的模型"
    } else if lower.contains("invalid authentication")
        || lower.contains("401 unauthorized")
        || lower.contains("403 forbidden")
    {
        "模型接口拒绝了凭据，请检查 API Key"
    } else if lower.contains("429")
        || lower.contains("too many requests")
        || lower.contains("rate limit")
        || lower.contains("quota")
    {
        "模型接口限流或额度用尽，请稍后再试"
    } else if lower.contains("404 not found") || lower.contains("urlerror") {
        "模型接口找不到这个地址或模型，请检查 Base URL 与模型名"
    } else if lower.contains("timed out") || lower.contains("timeout") || lower.contains("stalled")
    {
        "模型响应超时，请稍后重试"
    } else if lower.contains("httperror")
        || lower.contains("connection")
        || lower.contains("connect")
        || lower.contains("dns")
        || lower.contains("proxy")
    {
        "连不上模型接口，请检查网络、系统代理与 Base URL"
    } else if lower.contains("json")
        || lower.contains("responseerror")
        || lower.contains("providererror")
    {
        "模型接口返回了意料之外的内容，请检查提供方、Base URL 与模型名是否匹配"
    } else {
        "模型调用失败"
    };
    format!(
        "{head}\n{}",
        truncate_chars(why.trim(), FAILURE_RAW_MAX_CHARS)
    )
}

/// 把会话里新出现的 assistant 文字收进本回合展示条目（工具调用/结果另行收集）。
fn scan_conversation(world: &mut World) {
    let Some(agent) = world.resource::<RootAgent>().0 else {
        return;
    };
    let Some(pending) = world.resource::<TurnState>().0.as_ref() else {
        return;
    };
    let start = pending.next_message_index;
    let Some(conversation) = world.get::<Conversation>(agent) else {
        return;
    };
    let messages = conversation.messages();
    let total = messages.len();
    if total <= start {
        return;
    }
    let mut texts = Vec::new();
    for message in messages.iter().skip(start) {
        if let Message::Assistant(assistant) = &**message {
            let text = assistant_text(assistant);
            if !text.trim().is_empty() {
                texts.push(text);
            }
        }
    }
    if let Some(pending) = world.resource_mut::<TurnState>().0.as_mut() {
        for text in texts {
            pending.entries.push(DisplayEntry {
                role: "assistant".to_string(),
                text,
                tool_name: None,
            });
        }
        pending.next_message_index = total;
    }
}

/// 联网工具可用、本回合没有调用、最终回答却在声称没有联网能力：把这一回合里模型说过的话
/// 搁置，注入一条纠正提示再跑一回合。返回是否已经启动纠正。
fn start_web_correction(world: &mut World, agent: Entity, finished: &[TurnEnd]) -> bool {
    if !world.resource::<CapsRes>().0.web {
        return false;
    }
    let [TurnEnd::Answered(text)] = finished else {
        return false;
    };
    if !prompt::denies_web_access(text) {
        return false;
    }
    {
        let mut state = world.resource_mut::<TurnState>();
        let Some(pending) = state.0.as_mut() else {
            return false;
        };
        if pending.web_tool_called || pending.corrections >= MAX_WEB_CORRECTIONS {
            return false;
        }
        pending.corrections += 1;
        let (texts, rest): (Vec<DisplayEntry>, Vec<DisplayEntry>) =
            std::mem::take(&mut pending.entries)
                .into_iter()
                .partition(|entry| entry.role == "assistant");
        pending.set_aside = texts;
        pending.entries = rest;
    }
    world
        .resource::<Events>()
        .0
        .activity("重新回答：模型刚才误以为没有联网能力，正在重试…");
    world.commands().trigger(Deliver {
        entity: agent,
        message: Incoming::new(prompt::WEB_CORRECTION, DeliveryMode::Steer)
            .with_author(Author::plugin("chronote"))
            .literal(),
    });
    true
}

fn finalize_turn(world: &mut World) {
    scan_conversation(world);
    let Some(agent) = world.resource::<RootAgent>().0 else {
        return;
    };
    let settled_ends: Vec<TurnEnd> = {
        let mut query = world.query_filtered::<(&TurnOutcome, &ForAgent), Added<Settled>>();
        query
            .iter(world)
            .filter(|(_, for_agent)| for_agent.0 == agent)
            .map(|(outcome, _)| match outcome {
                TurnOutcome::Answered(message) => {
                    let text = match message {
                        Message::Assistant(assistant) => assistant_text(assistant),
                        _ => String::new(),
                    };
                    TurnEnd::Answered(text)
                }
                TurnOutcome::Failed(why) => TurnEnd::Failed(why.clone()),
                TurnOutcome::Stopped(_) => TurnEnd::Stopped,
            })
            .collect()
    };
    // 停止回合走不到上面的查询：rig 在流式中停止会把回合实体直接 despawn
    // （TurnOf / ForAgent / TurnOutcome / Settled 都随之消失），官方「回合已移除」的信号
    // 是 StopReached——观察者已把 StopObserved 置位；会话里的部分文字与被砍的工具结果
    // 由 stop() 在移除前写进对话，scan_conversation 已经把它们收进本回合条目。
    let finished: Vec<TurnEnd> = if !settled_ends.is_empty() {
        settled_ends
    } else if world.resource::<StopObserved>().0 {
        vec![TurnEnd::Stopped]
    } else {
        Vec::new()
    };
    if finished.is_empty() {
        return;
    }
    if start_web_correction(world, agent, &finished) {
        return;
    }
    let Some(mut pending) = world.resource_mut::<TurnState>().0.take() else {
        return;
    };
    // 停止信号是一次性的：本回合收尾后清掉，不影响下一回合。
    world.resource_mut::<StopObserved>().0 = false;
    // 纠正回合没有给出回答：把搁置的第一回合回答放回去，不让用户只剩一条错误。
    if pending.corrections > 0
        && finished
            .last()
            .is_some_and(|end| matches!(end, TurnEnd::Failed(_) | TurnEnd::Stopped))
    {
        let mut restored = std::mem::take(&mut pending.set_aside);
        restored.append(&mut pending.entries);
        pending.entries = restored;
    }
    for end in finished {
        match end {
            TurnEnd::Answered(text) => {
                let trimmed = text.trim();
                let already = pending
                    .entries
                    .last()
                    .is_some_and(|entry| entry.role == "assistant" && entry.text.trim() == trimmed);
                if !trimmed.is_empty() && !already {
                    pending.entries.push(DisplayEntry {
                        role: "assistant".to_string(),
                        text: trimmed.to_string(),
                        tool_name: None,
                    });
                } else if trimmed.is_empty()
                    && !pending
                        .entries
                        .iter()
                        .any(|entry| entry.role == "assistant")
                {
                    pending.entries.push(DisplayEntry {
                        role: "assistant".to_string(),
                        text: "（模型没有返回文字）".to_string(),
                        tool_name: None,
                    });
                }
            }
            TurnEnd::Failed(why) => pending.entries.push(DisplayEntry {
                role: "error".to_string(),
                text: friendly_failure(&why),
                tool_name: None,
            }),
            TurnEnd::Stopped => pending.entries.push(DisplayEntry {
                role: "error".to_string(),
                text: "本次回复已停止。".to_string(),
                tool_name: None,
            }),
        }
    }
    let _ = pending.reply.send(json!({
        "ok": true,
        "entries": pending.entries
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_before_last_user_cuts_the_whole_last_turn() {
        let mut world = World::new();
        let agent = world.spawn_empty().id();
        world
            .entity_mut(agent)
            .insert(Conversation(CoreConversation::from_messages([
                Message::user("第一问"),
                Message::Assistant(AssistantMessage::new(vec![AssistantContent::text(
                    "第一答",
                )])),
                Message::user("第二问"),
            ])));
        assert!(truncate_before_last_user(&mut world, agent));
        let kept = world
            .get::<Conversation>(agent)
            .map(|conversation| conversation.messages().len())
            .unwrap_or(usize::MAX);
        assert_eq!(kept, 2);

        // 没有用户消息：不动，返回 false。
        let empty = world.spawn_empty().id();
        world
            .entity_mut(empty)
            .insert(Conversation(CoreConversation::from_messages([
                Message::Assistant(AssistantMessage::new(vec![AssistantContent::text(
                    "只有回答",
                )])),
            ])));
        assert!(!truncate_before_last_user(&mut world, empty));
    }

    #[test]
    fn friendly_failure_leads_with_an_actionable_line_and_keeps_the_raw_reason() {
        let text = friendly_failure(
            "The model call failed: HttpError: Http connection failed: tcp connect error: refused",
        );
        let mut lines = text.lines();
        assert_eq!(
            lines.next(),
            Some("连不上模型接口，请检查网络、系统代理与 Base URL")
        );
        assert_eq!(
            lines.next(),
            Some("The model call failed: HttpError: Http connection failed: tcp connect error: refused")
        );
        assert!(lines.next().is_none());

        assert!(
            friendly_failure("The model call failed: HttpError: HTTP status client error (401 Unauthorized) for url (x)")
                .starts_with("模型接口拒绝了凭据")
        );
        assert!(
            friendly_failure("The conversation does not fit the model's context window: x")
                .starts_with("对话超出了模型的上下文窗口")
        );
        assert!(
            friendly_failure("The model call failed: HttpError: operation timed out")
                .starts_with("模型响应超时")
        );
        assert!(
            friendly_failure("The model call failed: HttpError: HTTP status client error (404 Not Found) for url (x)")
                .starts_with("模型接口找不到这个地址或模型")
        );
        assert!(
            friendly_failure("The model call failed: RequestError: something odd")
                .starts_with("模型调用失败\n")
        );
    }

    #[test]
    fn friendly_failure_truncates_long_provider_bodies() {
        let raw = format!("ProviderError: {}", "细节".repeat(500));
        let text = friendly_failure(&raw);
        let raw_line = text.lines().nth(1).unwrap_or_default();
        assert!(raw_line.ends_with('…'));
        assert!(raw_line.chars().count() <= FAILURE_RAW_MAX_CHARS + 1);
    }

    #[test]
    fn assistant_text_joins_text_blocks_only() {
        let message = AssistantMessage::new(vec![
            AssistantContent::text("第一段"),
            AssistantContent::text("第二段"),
        ]);
        assert_eq!(assistant_text(&message), "第一段\n第二段");
        let empty = AssistantMessage::default();
        assert_eq!(assistant_text(&empty), "");
    }

    #[test]
    fn truncate_chars_keeps_within_limit() {
        let long = "字".repeat(20);
        let cut = truncate_chars(&long, 10);
        assert_eq!(cut.chars().count(), 11);
        assert!(cut.ends_with('…'));
        assert_eq!(truncate_chars("短", 10), "短");
    }
}
