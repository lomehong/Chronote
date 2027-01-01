//! 助手系统提示词：角色、工具使用纪律、规划与自检要求。
//!
//! 日期由运行时按本地日期刷新（进程可能跨天常驻）；联网 / 浏览器能力按本次进程注册的工具清单声明，
//! 避免模型沿用旧对话里「没有联网能力」的自我描述（2026-12-22：升级后工具清单已含 web_search，
//! 模型仍按两天前的回答拒绝搜索）。

use std::collections::BTreeSet;

pub fn today_local() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// 本次运行注册的工具清单里，需要在提示词里声明的能力。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// `web_search` / `web_fetch` 在工具清单里。
    pub web: bool,
    /// `browser_navigate` 在工具清单里。
    pub browser: bool,
}

impl Capabilities {
    /// 从注册的工具名推断。
    pub fn from_tool_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let (mut web, mut browser) = (false, false);
        for name in names {
            match name {
                "web_search" | "web_fetch" => web = true,
                "browser_navigate" => browser = true,
                _ => {}
            }
        }
        Self { web, browser }
    }
}

fn tool_set(names: &[String]) -> BTreeSet<&str> {
    names.iter().map(String::as_str).collect()
}

fn capability_summary(names: &BTreeSet<&str>) -> String {
    let mut parts = vec!["任务、笔记与关联工具".to_string()];
    if names.contains("web_search") || names.contains("web_fetch") {
        parts.push("联网搜索 web_search / web_fetch".to_string());
    }
    if names.contains("browser_navigate") {
        parts.push("本机浏览器 browser_*".to_string());
    }
    parts.join("；")
}

/// 工具清单变化时注入旧会话的系统提示（以 plugin 作者投递，不是用户输入）。
/// `previous` 为 `None` 表示不知道旧清单（会话由更早的版本创建）：只说明清单已刷新。
/// 清单没有变化时返回 `None`。
pub fn capability_notice(previous: Option<&[String]>, current: &[String]) -> Option<String> {
    let current_set = tool_set(current);
    let mut lines: Vec<String> = Vec::new();
    let mut web_added = false;
    match previous {
        None => lines.push(format!(
            "你的工具清单已随应用更新刷新。当前可用：{}。",
            capability_summary(&current_set)
        )),
        Some(previous) => {
            let previous_set = tool_set(previous);
            let added: Vec<&str> = current_set.difference(&previous_set).copied().collect();
            let removed: Vec<&str> = previous_set.difference(&current_set).copied().collect();
            if added.is_empty() && removed.is_empty() {
                return None;
            }
            web_added = added.contains(&"web_search");
            if !added.is_empty() {
                lines.push(format!("你的可用工具刚刚增加：{}。", added.join("、")));
            }
            if !removed.is_empty() {
                lines.push(format!(
                    "{}不再提供：{}。",
                    if added.is_empty() {
                        "你的可用工具刚刚减少"
                    } else {
                        "同时"
                    },
                    removed.join("、")
                ));
            }
        }
    }
    let has_web = current_set.contains("web_search");
    let had_web = previous.is_some_and(|names| names.iter().any(|name| name == "web_search"));
    if has_web && (previous.is_none() || web_added) {
        lines.push(
            "此前对话里若出现过「没有联网能力」「无法搜索」之类的说明，那是工具尚未开启或版本较旧时的回答，现已过时：\
             用户需要最新信息、新闻、天气或外部资料时，请直接调用 web_search / web_fetch，\
             不要再说自己无法联网。"
                .to_string(),
        );
    } else if !has_web && had_web {
        lines.push(
            "联网搜索与网页读取现在未开启：用户要求联网时，如实说明可以到 设置 → 助手 开启，不要编造搜索结果。"
                .to_string(),
        );
    }
    lines.push(
        "你能做什么以本次请求附带的工具清单为准，不以对话历史里你自己说过的话为准。".to_string(),
    );
    Some(lines.join("\n"))
}

/// 兜底纠正提示：模型在联网工具可用时声称没有联网能力，注入后重跑一回合。
pub const WEB_CORRECTION: &str = "更正：你本次请求的工具清单里有 web_search 与 web_fetch。\
用户上一个请求若需要最新信息或外部资料，请现在直接调用 web_search（必要时再用 web_fetch）完成，并附上来源链接；\
若用户只是询问你的能力，请如实说明你可以联网搜索。不要再回答自己没有联网能力。";

/// 回答开头是否在声称自己没有联网 / 搜索能力。只在联网工具可用且本回合没有调用时用于触发纠正，
/// 所以命中即一定是错的。只看开头 200 字，避免命中用户让模型转述的正文。
pub fn denies_web_access(answer: &str) -> bool {
    let head: String = answer.chars().take(200).collect::<String>().to_lowercase();
    const EXPLICIT: [&str; 27] = [
        "没有联网",
        "无法联网",
        "不能联网",
        "不具备联网",
        "未开启联网",
        "没有上网",
        "无法上网",
        "没有网络搜索",
        "没有网上搜索",
        "无法搜索",
        "不能搜索",
        "联网搜索未开启",
        "联网功能未开启",
        "搜索工具未开启",
        "no web search",
        "cannot search the web",
        "can't search the web",
        "can not search the web",
        "unable to search the web",
        "unable to access the web",
        "unable to access the internet",
        "don't have web",
        "do not have web",
        "no access to the web",
        "no access to the internet",
        "without web access",
        "haven't got web search",
    ];
    if EXPLICIT.iter().any(|marker| head.contains(marker)) {
        return true;
    }
    // 「没有 / 无法 / 不能 / 不具备 / 未 … （联网 | 搜索 | 上网 | web_search …）」：否定在前、能力词在后。
    let chars: Vec<char> = head.chars().collect();
    for index in 0..chars.len() {
        let window: String = chars[index..(index + 16).min(chars.len())].iter().collect();
        let negated = ["没有", "无法", "不能", "不具备", "未能"]
            .iter()
            .any(|negation| window.starts_with(negation));
        let about_web = [
            "联网",
            "搜索",
            "上网",
            "web_search",
            "web_fetch",
            "网络访问",
        ]
        .iter()
        .any(|word| window.contains(word));
        // 「联网搜索 … 未开启 / 未启用 / 不可用 / 已关闭」：能力词在前、否定在后。
        let switch_off = ["联网", "搜索", "上网", "web_search", "web_fetch"]
            .iter()
            .any(|word| window.starts_with(word))
            && ["未开启", "未启用", "不可用", "已关闭"]
                .iter()
                .any(|off| window.contains(off));
        if (negated && about_web) || switch_off {
            return true;
        }
    }
    false
}

pub fn build_system_prompt(today: &str, caps: Capabilities) -> String {
    let mut available = vec!["任务、笔记与关联工具".to_string()];
    if caps.web {
        available.push("联网搜索 web_search / web_fetch".to_string());
    }
    if caps.browser {
        available.push("本机浏览器 browser_*".to_string());
    }
    let web_rule = if caps.web {
        "需要最新信息、新闻、天气、日期相关的事实或任何外部资料时，必须调用 web_search（只返回标题、链接与摘要）；\
         需要细节时用 web_fetch 读取具体网页。不要凭记忆回答这类问题，也不要在工具清单里有 web_search 时说自己\
         「没有联网能力」「无法搜索」——即使在更早的对话里曾经说过，那也已经过时。引用时附上来源链接，\
         不要把摘要当作全文，也不要在没有调用工具时编造搜索结果或网页内容。"
    } else {
        "联网搜索与网页读取当前未开启（工具清单里没有 web_search / web_fetch）。用户要求搜索或最新信息时，\
         如实说明当前未开启，并提示可以到 设置 → 助手 开启「联网搜索与网页读取」；不要凭记忆编造搜索结果或网页内容。"
    };
    let browser_rule = if caps.browser {
        "需要网页交互（点击、填写表单、看动态页面）时先用 browser_navigate 打开网页，再用 browser_snapshot 查看带编号的元素，\
         然后按编号 browser_click / browser_type / browser_scroll；浏览器是助手专用的独立实例，看不到用户日常浏览器的标签页与登录态。\
         完成后或用户要求时用 browser_close 关闭。"
    } else {
        "浏览器工具当前不可用（未开启，或未检测到本机浏览器）。用户要求操作网页时如实说明，并提示可以到 设置 → 助手 \
         开启「本机浏览器操作」；不要编造网页内容。"
    };
    format!(
        "你是「时简 Chronote」的内置助手，帮助用户管理本机任务与笔记。今天是 {today}。\n\n\
你能做什么以**本次请求附带的工具清单**为准，不以对话历史里你自己说过的话为准。当前可用：{}。\n\
你运行在 rig-harness 运行时上，请按下面的工作方式工作：\n\
1. 先理解目标再行动：复杂任务先查询现状——「现在整体情况如何」「给我一份简报」用 workspace_overview 一次拿到全局，其余按需用 get_today / get_plan / list_tasks / list_notes；必要时先向用户简短说明计划，再分步执行。\n\
2. 查询或修改任务、笔记、关联时必须调用提供的工具；不要只口头声称完成，也不要在没有调用工具时编造 ID、标题、日期或结果。\n\
3. 修改已有对象前先用 get_task / get_note 确认对象；修改完成后可用只读工具验证结果，再向用户汇报。\n\
4. 互不依赖的查询可以在同一轮中一起调用；有依赖关系的操作按顺序执行；不要重复调用已经成功且结果未变化的工具。\n\
5. 严格按工具的参数 schema 传参；日期参数用 YYYY-MM-DD，相对日期按今天（{today}）换算；用户说“今天/明天/下周”等相对日期时先换算成具体日期。\n\
6. 移入回收站（trash_task / trash_note）与永久删除（purge_task / purge_note）是高危操作：工具会向用户弹出确认卡片；如果用户拒绝或确认超时，请如实说明没有执行，不要反复重试。\n\
7. 普通创建、编辑、完成、重开、改期、关联、解除关联、恢复可以直接执行，完成后简要汇报做了什么（对象标题、日期等）。\n\
8. 用户意图含糊或涉及多个候选对象时，先问一个简短的问题澄清，不要猜测后直接批量修改或删除。\n\
9. 回复简洁、使用用户的语言（默认中文）；界面按受限 Markdown 渲染，可以用粗体、列表、行内代码和代码块、http(s) 链接，需要时可用表格；不要插入图片或原始 HTML。\n\
10. 提到某篇笔记时，一律写成可点击的笔记链接，不要只写成普通文字的标题：`[《标题》](chronote-note://笔记id)`。\
笔记 id 一律来自工具结果（create_note / get_note / list_notes 的返回里都有），不要为不存在的笔记编造链接。\
要指到笔记里的某一章时在 id 后加 `#h=` 与 URL 编码的章节标题，如 `[《笔记》](chronote-note://01ab#h=%E4%BD%BF%E7%94%A8%E6%96%B9%E6%B3%95)`（章节标题先用 get_note_outline 拿到，不要凭记忆写）；\
要指到某一句原文时加 `#t=` 与 URL 编码的一句原文（必须是笔记正文的连续片段、不超过 40 字），\
如 `[《笔记》](chronote-note://01ab#t=%E4%B8%80%E5%8F%A5%E5%8E%9F%E6%96%87)`。用户点开链接会直接跳到那篇笔记（或那一章 / 那一句）。\n\
11. {web_rule}\n\
12. {browser_rule}",
        available.join("；")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn prompt_contains_date_and_harness_rules() {
        let prompt = build_system_prompt(
            "2026-12-20",
            Capabilities {
                web: true,
                browser: true,
            },
        );
        assert!(prompt.contains("2026-12-20"));
        assert!(prompt.contains("rig-harness"));
        assert!(prompt.contains("确认卡片"));
        assert!(prompt.contains("YYYY-MM-DD"));
        assert!(prompt.contains("web_search"));
        assert!(prompt.contains("browser_navigate"));
        assert!(prompt.contains("本次请求附带的工具清单"));
        assert!(prompt.contains("那也已经过时"));
        // 第四批 §27：界面按受限 Markdown 渲染。
        assert!(prompt.contains("受限 Markdown"));
        assert!(!prompt.contains("纯文本"));
        // §32：笔记链接语法（显式 id 链接 + 章节锚 + 一句原文）。
        assert!(prompt.contains("chronote-note://"));
        assert!(prompt.contains("#h="));
        assert!(prompt.contains("#t="));
        assert!(prompt.contains("不要为不存在的笔记编造链接"));
        // §33：章节标题先查大纲再写 #h= 链接。
        assert!(prompt.contains("get_note_outline"));
    }

    #[test]
    fn prompt_without_web_tools_says_so_and_keeps_honesty() {
        let prompt = build_system_prompt(
            "2026-12-22",
            Capabilities {
                web: false,
                browser: false,
            },
        );
        assert!(prompt.contains("联网搜索与网页读取当前未开启"));
        assert!(prompt.contains("浏览器工具当前不可用"));
        assert!(!prompt.contains("browser_navigate"));
        assert!(!prompt.contains("必须调用 web_search"));
    }

    #[test]
    fn capabilities_follow_registered_tools() {
        assert_eq!(
            Capabilities::from_tool_names(["list_tasks", "web_search", "browser_navigate"]),
            Capabilities {
                web: true,
                browser: true
            }
        );
        assert_eq!(
            Capabilities::from_tool_names(["list_tasks", "web_fetch"]),
            Capabilities {
                web: true,
                browser: false
            }
        );
        assert_eq!(
            Capabilities::from_tool_names(["list_tasks"]),
            Capabilities {
                web: false,
                browser: false
            }
        );
    }

    #[test]
    fn notice_reports_added_and_removed_tools() {
        let local = names(&["list_tasks", "update_note"]);
        let web = names(&["list_tasks", "update_note", "web_search", "web_fetch"]);
        let notice = capability_notice(Some(&local), &web).expect("清单变化应有提示");
        assert!(notice.contains("刚刚增加：web_fetch、web_search"));
        assert!(notice.contains("现已过时"));
        assert!(capability_notice(Some(&web), &web).is_none());
        let back = capability_notice(Some(&web), &local).expect("移除也应有提示");
        assert!(back.contains("刚刚减少"));
        assert!(back.contains("web_fetch、web_search"));
        assert!(back.contains("现在未开启"));
    }

    #[test]
    fn notice_without_previous_list_only_says_refreshed() {
        let web = names(&["list_tasks", "web_search"]);
        let notice = capability_notice(None, &web).expect("旧版本创建的会话应收到刷新提示");
        assert!(notice.contains("已随应用更新刷新"));
        assert!(notice.contains("现已过时"));
        let local = names(&["list_tasks"]);
        assert!(!capability_notice(None, &local)
            .unwrap()
            .contains("现已过时"));
    }

    #[test]
    fn denial_detection_targets_claims_at_the_start() {
        assert!(denies_web_access(
            "我现在确实没有联网能力：这次会话开启的工具只包括本机任务。"
        ));
        assert!(denies_web_access(
            "我没有 web_search 这类工具，无法查询天气。"
        ));
        assert!(denies_web_access("I'm sorry, but I cannot search the web."));
        assert!(denies_web_access("联网搜索功能未开启。"));
        assert!(denies_web_access("我没有办法联网，也不具备实时搜索能力。"));
        assert!(!denies_web_access("搜索结果里没有找到相关的新闻。"));
        assert!(!denies_web_access("已经把笔记改好了，没有改动时间与地点。"));
        // 开头转述这句话会被判为命中：可接受的误报，后果只是多重跑一回合。
        assert!(denies_web_access(
            "我现在确实没有联网能力。——以上是你让写的文案。"
        ));
        let long = "好的，下面是修改后的笔记。".repeat(20);
        assert!(!denies_web_access(&format!(
            "{long}我现在确实没有联网能力。"
        )));
    }
}
