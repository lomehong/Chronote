//! 受限 Markdown → 安全 HTML（技术方案 8.1、产品文档 5.2）。
//!
//! 单一安全边界：只输出白名单里的元素，其余语法按降级规则处理——
//! - 四至六级标题降为 `<h3>`；
//! - 图片不输出 `<img>`，只输出替代文字；
//! - 链接放行 `http:` / `https:`（外链，由系统浏览器打开）与应用内部的
//!   `chronote-note:` 笔记链接（技术方案 §32，前端拦截做应用内跳转，无网络行为）；
//!   其他协议降为纯文字；
//! - 原始 HTML（块级与行内）整体丢弃；
//! - 表格按 GFM 渲染（技术方案 §26.4，2026-12-25 所有者批准）：单元格里只会有行内元素，
//!   走与正文相同的行内规则；对齐用类名表达，不写内联样式；
//! - 脚注、删除线、标题属性等扩展不开启解析；
//! - 主题分隔线不在白名单内，不输出。
//!
//! 勾选列表只渲染为禁用的复选框：只是展示，不是应用任务。
//!
//! 印象笔记 / Evernote 导入（技术方案 §29）也在这个 crate 里：[`enex`] 解析 `.enex` 并组装导入笔记，
//! [`enml`] 把笔记正文 ENML 转成上面这套受限 Markdown。

pub mod enex;
pub mod enml;

pub use enex::{
    build_import_note, compose_import_note, count_media, enex_stamp, parse_enex, EnexError,
    EnexExport, EnexNote, ImportLimits, ImportNote,
};
pub use enml::{enml_to_markdown, escape_plain_text, EnexResource, EnmlError, MarkdownOut};

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use pulldown_cmark_escape::{escape_href, escape_html};

/// 只开启 tasklist 与表格；其余扩展（脚注、删除线、标题属性等）一律不开。
fn parser_options() -> Options {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_TABLES);
    options
}

/// 把 Markdown 原文渲染为受限的安全 HTML。
pub fn render(markdown: &str) -> String {
    render_inner(markdown).html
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
    Image,
    RawHtml,
}

impl Degradation {
    fn notice(self) -> &'static str {
        match self {
            Degradation::Image => "图片只显示替代文字",
            Degradation::RawHtml => "原始 HTML 不会显示",
        }
    }
}

/// 渲染并报告被降级的内容（图片 / 原始 HTML）。预览的静默降级由此出声（技术方案 §24.5）：
/// 用户粘贴了一张某不支持的语法时，看得到「少了一块」而不是以为渲染成功。
/// `html` 与 [`render`] 的结果逐字节相同。
pub fn render_reported(markdown: &str) -> Rendered {
    render_inner(markdown)
}

fn render_inner(markdown: &str) -> Rendered {
    let mut out = String::new();
    let mut state = RenderState::default();
    for event in Parser::new_ext(markdown, parser_options()) {
        state.handle(event, &mut out);
    }
    Rendered {
        html: out,
        notices: state
            .notices
            .iter()
            .map(|notice| notice.to_string())
            .collect(),
    }
}

/// 正在渲染的表格：每一列的对齐方式（来自分隔行）、当前写到第几列、当前行是不是表头。
#[derive(Debug, Clone)]
struct TableState {
    alignments: Vec<Alignment>,
    column: usize,
    head: bool,
}

impl TableState {
    /// 当前单元格的对齐方式；行比表头长时多出来的单元格没有对齐信息。
    fn alignment(&self) -> Alignment {
        self.alignments
            .get(self.column)
            .copied()
            .unwrap_or(Alignment::None)
    }
}

#[derive(Default)]
struct RenderState {
    /// 正处于图片内部（只保留替代文字）。图片不嵌套，这里仍用深度计数稳妥处理。
    image_depth: usize,
    /// 每个已打开链接是否真的输出了 `<a>`（协议不在白名单时降级为纯文字）。
    link_open: Vec<bool>,
    table: Option<TableState>,
    /// 遇到过的降级说明（去重，按首次出现的顺序）。
    notices: Vec<&'static str>,
}

impl RenderState {
    /// 记录一次降级：同一类只记一次，顺序是它在原文中第一次出现的位置。
    fn degrade(&mut self, degradation: Degradation) {
        let notice = degradation.notice();
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }

    fn handle(&mut self, event: Event<'_>, out: &mut String) {
        if self.image_depth > 0 {
            self.handle_in_image(event, out);
            return;
        }
        match event {
            Event::Start(tag) => {
                if let Tag::Image { .. } = tag {
                    self.degrade(Degradation::Image);
                }
                self.start(tag, out);
            }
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
            Event::Html(_) | Event::InlineHtml(_) => self.degrade(Degradation::RawHtml),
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
            // 替代文字里的原始 HTML 同样被丢弃：照常出声。
            Event::Html(_) | Event::InlineHtml(_) => self.degrade(Degradation::RawHtml),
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
            // 表格（GFM）：结构原样输出，单元格里的内容走上面的行内规则。
            Tag::Table(alignments) => {
                self.table = Some(TableState {
                    alignments,
                    column: 0,
                    head: false,
                });
                out.push_str("<table>\n");
            }
            // pulldown-cmark 不为表头行单独发 TableRow：表头自己的 <tr> 在这里开、在 TableHead 结束时关。
            // 万一表头里出现了 TableRow 事件，也不重复开 <tr>。
            Tag::TableHead => {
                if let Some(table) = self.table.as_mut() {
                    table.head = true;
                    table.column = 0;
                }
                out.push_str("<thead>\n<tr>");
            }
            Tag::TableRow => {
                let head = self.table.as_ref().is_some_and(|table| table.head);
                if let Some(table) = self.table.as_mut() {
                    table.column = 0;
                }
                if !head {
                    out.push_str("<tr>");
                }
            }
            Tag::TableCell => {
                let alignment = self
                    .table
                    .as_ref()
                    .map(TableState::alignment)
                    .unwrap_or(Alignment::None);
                let head = self.table.as_ref().is_some_and(|table| table.head);
                if let Some(table) = self.table.as_mut() {
                    table.column += 1;
                }
                out.push_str(if head { "<th scope=\"col\"" } else { "<td" });
                match alignment {
                    Alignment::None => {}
                    Alignment::Left => out.push_str(" class=\"md-a-left\""),
                    Alignment::Center => out.push_str(" class=\"md-a-center\""),
                    Alignment::Right => out.push_str(" class=\"md-a-right\""),
                }
                out.push('>');
            }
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
            TagEnd::TableCell => {
                let head = self.table.as_ref().is_some_and(|table| table.head);
                out.push_str(if head { "</th>" } else { "</td>" });
            }
            TagEnd::TableRow => {
                let head = self.table.as_ref().is_some_and(|table| table.head);
                if !head {
                    out.push_str("</tr>\n");
                }
            }
            TagEnd::TableHead => {
                if let Some(table) = self.table.as_mut() {
                    table.head = false;
                }
                out.push_str("</tr>\n</thead>\n<tbody>\n");
            }
            TagEnd::Table => {
                self.table = None;
                out.push_str("</tbody>\n</table>\n");
            }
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

/// 链接协议白名单：仅 `http://` 与 `https://`（大小写不敏感），且后面必须有主机部分；
/// 以及应用内部的笔记链接 `chronote-note://<笔记id>[#h=章节 | #t=一句原文]`（技术方案 §32）
/// ——它只由前端拦截做应用内跳转，不产生任何网络行为。其余协议降为纯文字。
fn is_allowed_url(url: &str) -> bool {
    let u = url.trim();
    if let Some(rest) = strip_prefix_ascii_ci(u, "chronote-note://") {
        return is_benign_note_link_rest(rest);
    }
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

/// `chronote-note://` 之后的余量：非空，且不含空白、控制字符与引号 / 尖括号 / 反引号
/// （id 与锚的具体格式由前端解析与校验，这里只把明显越界的挡在白名单外）。
fn is_benign_note_link_rest(rest: &str) -> bool {
    !rest.is_empty()
        && !rest.chars().any(|ch| {
            ch.is_whitespace() || ch.is_control() || matches!(ch, '"' | '\'' | '<' | '>' | '`')
        })
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

/// 标题大纲的一条（技术方案 §33）：`level` 是原始 Markdown 的 `#` 个数（1–6，保真——
/// 渲染时 h4–h6 会降成 h3，这里不降）；`text` 是标题文字（行内代码与强调只取文字、空白折叠）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OutlineHeading {
    pub level: u8,
    pub text: String,
}

/// 从原始 Markdown 解析标题大纲（`get_note_outline` 工具与 `note_outline` 命令共用，§33）。
/// 代码块与行内代码里的 `#` 由解析器排除在标题事件外；空标题跳过；按原文顺序返回。
/// 标题文字已折叠空白（与前端 `locateInPreview` 的标题匹配对得上）。
pub fn outline(markdown: &str) -> Vec<OutlineHeading> {
    let mut out = Vec::new();
    let mut current: Option<(u8, String)> = None;
    for event in Parser::new_ext(markdown, parser_options()) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                current = Some((level, String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, text)) = current.take() {
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !text.is_empty() {
                        out.push(OutlineHeading { level, text });
                    }
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, buf)) = current.as_mut() {
                    buf.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, buf)) = current.as_mut() {
                    buf.push(' ');
                }
            }
            _ => {}
        }
    }
    out
}
