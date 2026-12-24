//! 受限 Markdown → 安全 HTML（技术方案 8.1、产品文档 5.2）。
//!
//! 单一安全边界：只输出白名单里的元素，其余语法按降级规则处理——
//! - 四至六级标题降为 `<h3>`；
//! - 图片不输出 `<img>`，只输出替代文字；
//! - 链接仅放行 `http:` / `https:`，其他协议降为纯文字；
//! - 原始 HTML（块级与行内）整体丢弃；
//! - 表格、脚注、删除线、标题属性等扩展不开启解析；
//! - 主题分隔线不在白名单内，不输出。
//!
//! 勾选列表只渲染为禁用的复选框：只是展示，不是应用任务。

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use pulldown_cmark_escape::{escape_href, escape_html};

/// 只开启 tasklist；其余扩展（表格、脚注、删除线、标题属性、GFM 等）一律不开。
fn parser_options() -> Options {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TASKLISTS);
    options
}

/// 把 Markdown 原文渲染为受限的安全 HTML。
pub fn render(markdown: &str) -> String {
    let mut out = String::new();
    let mut state = RenderState::default();
    for event in Parser::new_ext(markdown, parser_options()) {
        state.handle(event, &mut out);
    }
    out
}

/// 渲染结果：安全 HTML，加上原文里被降级处理、用户可能在预览里找不到的内容说明。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rendered {
    pub html: String,
    /// 可直接展示给用户的说明（去重，按在原文中首次出现的顺序）；没有降级内容时为空。
    pub notices: Vec<String>,
}

/// 被降级的内容种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Degradation {
    Table,
    Image,
    RawHtml,
}

impl Degradation {
    fn notice(self) -> &'static str {
        match self {
            Degradation::Table => "表格在预览里按纯文本显示",
            Degradation::Image => "图片只显示替代文字",
            Degradation::RawHtml => "原始 HTML 不会显示",
        }
    }
}

/// 渲染并报告被降级的内容（表格 / 图片 / 原始 HTML）。预览的静默降级由此出声（技术方案 §24.5）：
/// 用户粘贴了一张某不支持的语法时，看得到「少了一块」而不是以为渲染成功。
/// `html` 与 [`render`] 的结果逐字节相同。
pub fn render_reported(markdown: &str) -> Rendered {
    // 表格扩展平时不开（开了就会输出 <table>），所以识别表格靠另开一遍带表格扩展的解析器，而不是正则。
    let mut options = parser_options();
    options.insert(Options::ENABLE_TABLES);
    let mut found: Vec<Degradation> = Vec::new();
    for event in Parser::new_ext(markdown, options) {
        let degradation = match event {
            Event::Start(Tag::Table(_)) => Some(Degradation::Table),
            Event::Start(Tag::Image { .. }) => Some(Degradation::Image),
            Event::Html(_) | Event::InlineHtml(_) => Some(Degradation::RawHtml),
            _ => None,
        };
        if let Some(degradation) = degradation {
            if !found.contains(&degradation) {
                found.push(degradation);
            }
        }
    }
    Rendered {
        html: render(markdown),
        notices: found.iter().map(|d| d.notice().to_string()).collect(),
    }
}

#[derive(Default)]
struct RenderState {
    /// 正处于图片内部（只保留替代文字）。图片不嵌套，这里仍用深度计数稳妥处理。
    image_depth: usize,
    /// 每个已打开链接是否真的输出了 `<a>`（协议不在白名单时降级为纯文字）。
    link_open: Vec<bool>,
}

impl RenderState {
    fn handle(&mut self, event: Event<'_>, out: &mut String) {
        if self.image_depth > 0 {
            self.handle_in_image(event, out);
            return;
        }
        match event {
            Event::Start(tag) => self.start(tag, out),
            Event::End(tag) => self.end(tag, out),
            Event::Text(text) => {
                let _ = escape_html(&mut *out, &text);
            }
            Event::Code(code) => {
                out.push_str("<code>");
                let _ = escape_html(&mut *out, &code);
                out.push_str("</code>");
            }
            // 原始 HTML：整体丢弃，不输出、不转义显示。
            Event::Html(_) | Event::InlineHtml(_) => {}
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => {
                out.push_str("<br>\n");
            }
            // 不在白名单：不输出。
            Event::Rule => {}
            Event::TaskListMarker(checked) => {
                if checked {
                    out.push_str("<input type=\"checkbox\" disabled checked> ");
                } else {
                    out.push_str("<input type=\"checkbox\" disabled> ");
                }
            }
            // 未开启对应扩展时不会出现；出现也不输出。
            Event::FootnoteReference(_) | Event::InlineMath(_) | Event::DisplayMath(_) => {}
        }
    }

    /// 图片内部：只保留替代文字（纯文本，转义后输出），丢弃一切标记。
    fn handle_in_image(&mut self, event: Event<'_>, out: &mut String) {
        match event {
            Event::Start(Tag::Image { .. }) => self.image_depth += 1,
            Event::End(TagEnd::Image) => self.image_depth = self.image_depth.saturating_sub(1),
            Event::Text(text) | Event::Code(text) => {
                let _ = escape_html(out, &text);
            }
            Event::SoftBreak | Event::HardBreak => out.push(' '),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>, out: &mut String) {
        match tag {
            Tag::Paragraph => out.push_str("<p>"),
            Tag::Heading { level, .. } => {
                out.push_str(&format!("<h{}>", heading_tag(level)));
            }
            Tag::BlockQuote(_) => out.push_str("<blockquote>\n"),
            Tag::CodeBlock(CodeBlockKind::Fenced(_)) | Tag::CodeBlock(CodeBlockKind::Indented) => {
                out.push_str("<pre><code>");
            }
            Tag::List(Some(start)) => {
                if start == 1 {
                    out.push_str("<ol>\n");
                } else {
                    out.push_str(&format!("<ol start=\"{start}\">\n"));
                }
            }
            Tag::List(None) => out.push_str("<ul>\n"),
            Tag::Item => out.push_str("<li>"),
            Tag::Emphasis => out.push_str("<em>"),
            Tag::Strong => out.push_str("<strong>"),
            Tag::Link { dest_url, .. } => {
                if is_allowed_url(&dest_url) {
                    out.push_str("<a href=\"");
                    let _ = escape_href(&mut *out, &dest_url);
                    out.push_str("\">");
                    self.link_open.push(true);
                } else {
                    self.link_open.push(false);
                }
            }
            Tag::Image { .. } => self.image_depth += 1,
            // 不在白名单的标签只忽略标记本身，内部文字仍按普通文本处理。
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd, out: &mut String) {
        match tag {
            TagEnd::Paragraph => out.push_str("</p>\n"),
            TagEnd::Heading(level) => {
                out.push_str(&format!("</h{}>\n", heading_tag(level)));
            }
            TagEnd::BlockQuote(_) => out.push_str("</blockquote>\n"),
            TagEnd::CodeBlock => out.push_str("</code></pre>\n"),
            TagEnd::List(true) => out.push_str("</ol>\n"),
            TagEnd::List(false) => out.push_str("</ul>\n"),
            TagEnd::Item => out.push_str("</li>\n"),
            TagEnd::Emphasis => out.push_str("</em>"),
            TagEnd::Strong => out.push_str("</strong>"),
            TagEnd::Link => {
                if self.link_open.pop() == Some(true) {
                    out.push_str("</a>");
                }
            }
            TagEnd::Image => self.image_depth = self.image_depth.saturating_sub(1),
            _ => {}
        }
    }
}

/// 四至六级标题降为三级（U-02）。
fn heading_tag(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 | HeadingLevel::H4 | HeadingLevel::H5 | HeadingLevel::H6 => 3,
    }
}

/// 链接协议白名单：仅 `http://` 与 `https://`（大小写不敏感），且后面必须有主机部分。
fn is_allowed_url(url: &str) -> bool {
    let u = url.trim();
    let rest = if let Some(rest) = strip_prefix_ascii_ci(u, "https://") {
        rest
    } else if let Some(rest) = strip_prefix_ascii_ci(u, "http://") {
        rest
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        s.get(prefix.len()..)
    } else {
        None
    }
}
