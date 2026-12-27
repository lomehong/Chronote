//! ENML（印象笔记 / Evernote 的笔记正文，XML）→ Markdown（技术方案 §29）。
//!
//! 只输出本 crate 渲染器支持的语法：段落、一至三级标题、有序 / 无序 / 勾选列表、引用、代码块、行内代码、
//! 加粗、斜体、http(s) 链接与 GFM 表格。时简不收附件：图片与附件不落盘，正文里留一行占位文字；
//! 下划线、删除线、上下标、颜色与字号一律退成纯文字。
//!
//! 笔记正文在时简里就是 Markdown 源码，所以转义按「够用就行」：只转在当前上下文里会被当成 Markdown
//! 语法的东西。渲染器会把原始 HTML 整段丢掉，正文里的 `<div>` 字样必须转义。
//!
//! 做法：先把 ENML 解析成一棵很小的 DOM（单条笔记，体量有限），再分「块 → 行内」两段递归输出。

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use quick_xml::XmlVersion;

/// 一条笔记附带的资源（图片 / 附件）：只取类型与文件名，数据本身不读。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnexResource {
    /// MIME 类型，如 `image/png`
    pub mime: String,
    /// 导出文件里记录的文件名；可能没有
    pub file_name: Option<String>,
}

/// ENML 不是良构的 XML。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnmlError {
    Malformed(String),
}

impl fmt::Display for EnmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EnmlError::Malformed(why) => write!(f, "笔记正文不是合法的 XML：{why}"),
        }
    }
}

impl std::error::Error for EnmlError {}

/// 一条笔记正文的转换结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkdownOut {
    pub markdown: String,
    /// 正文里没能导入的图片与附件个数
    pub attachments: usize,
}

/// 把一条笔记的 ENML 正文转成 Markdown。`resources` 是这条笔记在导出文件里附带的资源，
/// 只用来给正文里的占位文字配上文件名。
pub fn enml_to_markdown(enml: &str, resources: &[EnexResource]) -> Result<MarkdownOut, EnmlError> {
    let root = parse_dom(enml)?;
    let mut ctx = Ctx {
        resources,
        media_seen: HashMap::new(),
        attachments: 0,
    };
    let markdown = to_markdown(&blocks(&root.children, &mut ctx));
    Ok(MarkdownOut {
        markdown,
        attachments: ctx.attachments,
    })
}

/// 把一段纯文字安全地写进 Markdown（每行各自折叠空白并转义；用于结构化转换失败时的兜底）。
pub fn escape_plain_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() {
            out.push('\n');
            continue;
        }
        let collapsed = collapse_ws(line);
        push_escaped(&mut out, &collapsed, true, Flags::default());
        out.push('\n');
    }
    out.trim_matches('\n').to_string()
}

/// 写一个 Markdown 链接。`text` 是**已经转义好**的行内 Markdown（空着就用网址本身当文字）；
/// 目标里的空格、括号与尖括号按 CommonMark 处理，避免把链接截断。
pub fn markdown_link(text: &str, url: &str) -> String {
    let url = url.trim();
    let text = text.replace("\\\n", " ").replace('\n', " ");
    let text = text.trim();
    let text = if text.is_empty() {
        escape_plain_text(url)
    } else {
        text.to_string()
    };
    let needs_angle = url.contains(['(', ')', '<', '>', ' ', '\t', '\n', '\r']);
    let target = if needs_angle {
        let mut escaped = String::with_capacity(url.len());
        for ch in url.chars() {
            match ch {
                '<' => escaped.push_str("\\<"),
                '>' => escaped.push_str("\\>"),
                '\n' | '\r' => {}
                _ => escaped.push(ch),
            }
        }
        format!("<{escaped}>")
    } else {
        url.to_string()
    };
    format!("[{text}]({target})")
}

// ---------------------------------------------------------------------------------------------
// 很小的 DOM
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Node {
    Text(String),
    Element(Element),
}

#[derive(Debug, Clone)]
struct Element {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
}

impl Element {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// `style` 里某个属性的值（属性名大小写不敏感；值已转小写）。
    fn style_value(&self, prop: &str) -> Option<String> {
        let style = self.attr("style")?;
        style.split(';').find_map(|part| {
            let (name, value) = part.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case(prop)
                .then(|| value.trim().to_lowercase())
        })
    }

    fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(el) => Some(el),
            Node::Text(_) => None,
        })
    }
}

fn element_from(tag: &BytesStart) -> Element {
    Element {
        name: tag_name(tag),
        attrs: tag_attrs(tag),
        children: Vec::new(),
    }
}

/// 开始标签里的名字（小写、不带命名空间前缀）。
pub(crate) fn tag_name(tag: &BytesStart) -> String {
    let name: &str = tag.name().local_name().into_inner();
    name.to_ascii_lowercase()
}

/// 开始标签里的全部属性（名字小写；值已解实体，开 `escape-html` 后 `&nbsp;` 这类也认）。
fn tag_attrs(tag: &BytesStart) -> Vec<(String, String)> {
    tag.attributes()
        .flatten()
        .filter_map(|attr| {
            let name: &str = attr.key.as_ref();
            let value = attr.normalized_value(XmlVersion::Implicit1_0).ok()?;
            Some((name.to_ascii_lowercase(), value.into_owned()))
        })
        .collect()
}

/// 开始标签里的某个属性。
pub(crate) fn tag_attr(tag: &BytesStart, key: &str) -> Option<String> {
    tag_attrs(tag)
        .into_iter()
        .find_map(|(name, value)| (name == key).then_some(value))
}

/// `&…;`：字符引用与（开 `escape-html` 后的）HTML 命名实体解析成字符，其余原样保留。
pub(crate) fn push_ref(text: &mut String, r: &quick_xml::events::BytesRef) -> Result<(), String> {
    let name = r.xml10_content();
    match r.resolve_char_ref() {
        Ok(Some(ch)) => text.push(ch),
        Ok(None) => match resolve_predefined_entity(&name) {
            Some(resolved) => text.push_str(resolved),
            None => {
                // DTD 里没有的实体原样保留，不让一条笔记因此丢掉
                text.push('&');
                text.push_str(&name);
                text.push(';');
            }
        },
        Err(e) => return Err(e.to_string()),
    }
    Ok(())
}

fn current<'a>(stack: &'a mut [Element], root: &'a mut Element) -> &'a mut Element {
    stack.last_mut().unwrap_or(root)
}

/// ENML 由各家客户端生成，未必严格配对：结束标签不核对名字、多余的忽略、没闭合的按文档结尾处理。
fn parse_dom(enml: &str) -> Result<Element, EnmlError> {
    let mut reader = Reader::from_reader(enml.as_bytes());
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_unmatched_ends = true;
    let mut root = Element {
        name: String::new(),
        attrs: Vec::new(),
        children: Vec::new(),
    };
    let mut stack: Vec<Element> = Vec::new();
    let mut text = String::new();
    let mut buf = Vec::new();
    loop {
        let event = match reader.read_event_into(&mut buf) {
            Ok(event) => event,
            Err(e) => return Err(EnmlError::Malformed(e.to_string())),
        };
        match event {
            Event::Start(tag) => {
                flush_text(&mut stack, &mut root, &mut text);
                stack.push(element_from(&tag));
            }
            Event::Empty(tag) => {
                flush_text(&mut stack, &mut root, &mut text);
                let el = element_from(&tag);
                current(&mut stack, &mut root)
                    .children
                    .push(Node::Element(el));
            }
            Event::End(_) => {
                flush_text(&mut stack, &mut root, &mut text);
                if let Some(done) = stack.pop() {
                    current(&mut stack, &mut root)
                        .children
                        .push(Node::Element(done));
                }
            }
            Event::Text(t) => text.push_str(&t.xml10_content()),
            Event::CData(c) => text.push_str(&c.xml10_content()),
            Event::GeneralRef(r) => push_ref(&mut text, &r).map_err(EnmlError::Malformed)?,
            Event::Eof => break,
            Event::Decl(_) | Event::DocType(_) | Event::Comment(_) | Event::PI(_) => {}
        }
    }
    while let Some(done) = stack.pop() {
        root.children.push(Node::Element(done));
    }
    Ok(root)
}

fn flush_text(stack: &mut [Element], root: &mut Element, text: &mut String) {
    if text.is_empty() {
        return;
    }
    let taken = std::mem::take(text);
    current(stack, root).children.push(Node::Text(taken));
}

// ---------------------------------------------------------------------------------------------
// 块与行内
// ---------------------------------------------------------------------------------------------

const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "en-note",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "html",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];

fn is_block(name: &str) -> bool {
    BLOCK_TAGS.contains(&name)
}

/// 只含行内内容（文字、`br` 与各种行内标签）的元素可以当成一个段落。
fn has_only_inline(el: &Element) -> bool {
    el.elements().all(|child| !is_block(&child.name))
}

fn refs(nodes: &[Node]) -> Vec<&Node> {
    nodes.iter().collect()
}

#[derive(Debug, Default)]
struct Ctx<'a> {
    resources: &'a [EnexResource],
    /// 每种 MIME 类型的 `en-media` 已经出现过几次：导出文件里资源按出现顺序排列，按类型依次对上
    media_seen: HashMap<String, usize>,
    attachments: usize,
}

#[derive(Clone, Copy, Default)]
struct Emph {
    bold: bool,
    italic: bool,
}

#[derive(Clone, Copy, Default)]
struct Flags {
    /// 链接里面不能再套链接
    in_link: bool,
    /// 表格单元格里 `|` 要转义
    in_table: bool,
    /// 标题与单元格里 `br` 不换行
    single_line: bool,
}

#[derive(Default)]
struct Inline {
    text: String,
    /// 段落一开头就是 `en-todo`：这个段落会成为一个勾选列表项
    todo: Option<bool>,
}

enum Block {
    Paragraph {
        text: String,
        todo: Option<bool>,
    },
    Heading(u8, String),
    List {
        ordered: bool,
        start: u32,
        items: Vec<ListItem>,
    },
    Quote(Vec<Block>),
    Code(String),
    Table {
        header: Vec<Cell>,
        rows: Vec<Vec<Cell>>,
    },
}

struct ListItem {
    checked: Option<bool>,
    /// 条目的第一段（可以含硬换行）
    text: String,
    /// 条目里其余的块（嵌套列表、后续段落）
    blocks: Vec<Block>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    None,
    Left,
    Center,
    Right,
}

struct Cell {
    text: String,
    align: Align,
}

/// 把一组节点排成块序列；夹在块之间的零散行内内容各成一个段落。
fn blocks(nodes: &[Node], ctx: &mut Ctx) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut run: Vec<&Node> = Vec::new();
    for node in nodes {
        if let Node::Element(el) = node {
            if is_block(&el.name) {
                out.extend(paragraph(&run, ctx));
                run.clear();
                out.extend(block_of(el, ctx));
                continue;
            }
        }
        run.push(node);
    }
    out.extend(paragraph(&run, ctx));
    out
}

fn paragraph(nodes: &[&Node], ctx: &mut Ctx) -> Option<Block> {
    let rendered = inline(nodes, ctx, Emph::default(), Flags::default());
    let text = tidy_lines(&rendered.text);
    if is_blank(&text) && rendered.todo.is_none() {
        return None;
    }
    Some(Block::Paragraph {
        text,
        todo: rendered.todo,
    })
}

/// 只有空白与硬换行符号的段落等于空段落（Evernote 用空的 `<div><br/></div>` 当段间距）。
fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || c == '\\')
}

fn single_line_text(nodes: &[Node], ctx: &mut Ctx) -> String {
    let rendered = inline(
        &refs(nodes),
        ctx,
        Emph::default(),
        Flags {
            single_line: true,
            ..Flags::default()
        },
    );
    rendered.text.replace('\n', " ").trim().to_string()
}

fn block_of(el: &Element, ctx: &mut Ctx) -> Vec<Block> {
    match el.name.as_str() {
        "hr" => Vec::new(),
        "pre" => vec![Block::Code(pre_text(el))],
        "blockquote" => vec![Block::Quote(blocks(&el.children, ctx))],
        "table" => table(el, ctx),
        "ul" => vec![list(el, ctx, false)],
        "ol" => vec![list(el, ctx, true)],
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = (el.name.as_bytes()[1] - b'0').min(3);
            let text = single_line_text(&el.children, ctx);
            if is_blank(&text) {
                Vec::new()
            } else {
                vec![Block::Heading(level, text)]
            }
        }
        "dl" => {
            let mut out = Vec::new();
            for child in el.elements() {
                if matches!(child.name.as_str(), "dt" | "dd") {
                    out.extend(paragraph(&refs(&child.children), ctx));
                } else if is_block(&child.name) {
                    out.extend(block_of(child, ctx));
                }
            }
            out
        }
        // 只有 `blocks()` 会把块元素送到这里；走到下面的是没被单独列出的容器元素
        _ if is_block(&el.name) => container(el, ctx),
        _ => Vec::new(),
    }
}

fn container(el: &Element, ctx: &mut Ctx) -> Vec<Block> {
    if el.style_value("-en-codeblock").is_some_and(|v| v == "true") {
        return vec![Block::Code(codeblock_text(el))];
    }
    if has_only_inline(el) {
        return paragraph(&refs(&el.children), ctx).into_iter().collect();
    }
    blocks(&el.children, ctx)
}

fn list(el: &Element, ctx: &mut Ctx, ordered: bool) -> Block {
    let start = el
        .attr("start")
        .and_then(|raw| raw.trim().parse::<u32>().ok())
        .unwrap_or(1);
    let mut items: Vec<ListItem> = Vec::new();
    for child in el.elements() {
        match child.name.as_str() {
            "li" => items.push(list_item(child, ctx)),
            // 直接挂在列表下面的子列表：并进上一条
            "ul" | "ol" => {
                let sub = block_of(child, ctx);
                match items.last_mut() {
                    Some(last) => last.blocks.extend(sub),
                    None => items.push(ListItem {
                        checked: None,
                        text: String::new(),
                        blocks: sub,
                    }),
                }
            }
            _ => {}
        }
    }
    Block::List {
        ordered,
        start,
        items,
    }
}

fn list_item(el: &Element, ctx: &mut Ctx) -> ListItem {
    // 开头的行内内容是条目的第一段；其余的块缩进挂在它下面
    let head_len = el
        .children
        .iter()
        .take_while(|node| match node {
            Node::Element(child) => !is_block(&child.name),
            Node::Text(_) => true,
        })
        .count();
    let head = inline(
        &refs(&el.children[..head_len]),
        ctx,
        Emph::default(),
        Flags::default(),
    );
    let mut text = tidy_lines(&head.text);
    let mut checked = head.todo;
    let mut tail = blocks(&el.children[head_len..], ctx);
    // 条目里只有块、没有开头的文字：第一段当条目的正文
    let mut first_paragraph: Option<(String, Option<bool>)> = None;
    if is_blank(&text) && checked.is_none() {
        if let Some(Block::Paragraph { text: first, todo }) = tail.first_mut() {
            first_paragraph = Some((std::mem::take(first), *todo));
        }
    }
    if let Some((first, first_todo)) = first_paragraph {
        tail.remove(0);
        checked = checked.or(first_todo);
        text = first;
    }
    ListItem {
        checked,
        text,
        blocks: tail,
    }
}

fn table(el: &Element, ctx: &mut Ctx) -> Vec<Block> {
    fn cells_of(row: &Element) -> Vec<&Element> {
        row.elements()
            .filter(|cell| matches!(cell.name.as_str(), "td" | "th"))
            .collect()
    }
    let mut rows: Vec<Vec<&Element>> = Vec::new();
    let mut out: Vec<Block> = Vec::new();
    for child in el.elements() {
        match child.name.as_str() {
            "tr" => rows.push(cells_of(child)),
            "tbody" | "thead" | "tfoot" => {
                for row in child.elements().filter(|c| c.name == "tr") {
                    rows.push(cells_of(row));
                }
            }
            "caption" => out.extend(container(child, ctx)),
            _ => {}
        }
    }
    if rows.is_empty() {
        return out;
    }
    let simple = rows
        .iter()
        .flatten()
        .all(|cell| spans_one(cell) && has_only_inline(cell));
    if !simple {
        // 有合并单元格或块级内容的表格退成一段一行
        for row in rows {
            let parts: Vec<String> = row
                .iter()
                .map(|cell| single_line_text(&cell.children, ctx))
                .filter(|text| !text.is_empty())
                .collect();
            if !parts.is_empty() {
                out.push(Block::Paragraph {
                    text: parts.join(" · "),
                    todo: None,
                });
            }
        }
        return out;
    }
    let to_row = |row: &[&Element], ctx: &mut Ctx| -> Vec<Cell> {
        row.iter()
            .map(|cell| Cell {
                text: {
                    let rendered = inline(
                        &refs(&cell.children),
                        ctx,
                        Emph::default(),
                        Flags {
                            in_table: true,
                            single_line: true,
                            ..Flags::default()
                        },
                    );
                    rendered.text.replace('\n', " ").trim().to_string()
                },
                align: align_of(cell),
            })
            .collect()
    };
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut header = to_row(&rows[0], ctx);
    let mut body: Vec<Vec<Cell>> = rows[1..].iter().map(|row| to_row(row, ctx)).collect();
    // 短行补空单元格，长行截到表头的列数
    for cells in std::iter::once(&mut header).chain(body.iter_mut()) {
        cells.truncate(columns);
        cells.resize_with(columns, || Cell {
            text: String::new(),
            align: Align::None,
        });
    }
    out.push(Block::Table { header, rows: body });
    out
}

/// `colspan` / `rowspan` 没写或为 1 才算简单单元格。
fn spans_one(cell: &Element) -> bool {
    ["colspan", "rowspan"]
        .iter()
        .all(|key| cell.attr(key).is_none_or(|raw| raw.trim() == "1"))
}

fn align_of(cell: &Element) -> Align {
    let value = cell
        .attr("align")
        .map(str::to_lowercase)
        .or_else(|| cell.style_value("text-align"));
    match value.as_deref() {
        Some("left") => Align::Left,
        Some("center") => Align::Center,
        Some("right") => Align::Right,
        _ => Align::None,
    }
}

// ---------------------------------------------------------------------------------------------
// 行内
// ---------------------------------------------------------------------------------------------

fn inline(nodes: &[&Node], ctx: &mut Ctx, emph: Emph, flags: Flags) -> Inline {
    let mut out = Inline::default();
    for node in nodes {
        match node {
            Node::Text(raw) => {
                let collapsed = collapse_ws(raw);
                if collapsed.is_empty() {
                    continue;
                }
                let line_start = out.text.is_empty() || out.text.ends_with('\n');
                let piece: &str = if line_start {
                    let trimmed = collapsed.trim_start_matches(' ');
                    if trimmed.is_empty() {
                        continue;
                    }
                    trimmed
                } else {
                    &collapsed
                };
                push_escaped(&mut out.text, piece, line_start, flags);
            }
            Node::Element(el) => inline_element(el, ctx, emph, flags, &mut out),
        }
    }
    out
}

fn inline_element(el: &Element, ctx: &mut Ctx, emph: Emph, flags: Flags, out: &mut Inline) {
    let before = out.text.chars().last();
    let children = refs(&el.children);
    let take_todo = |out: &mut Inline, inner: &Inline| {
        if out.todo.is_none() {
            out.todo = inner.todo;
        }
    };
    match el.name.as_str() {
        "br" => out
            .text
            .push_str(if flags.single_line { " " } else { "\\\n" }),
        "b" | "strong" | "i" | "em" | "span" | "font" => {
            let mut found = Emph::default();
            match el.name.as_str() {
                "b" | "strong" => found.bold = true,
                "i" | "em" => found.italic = true,
                _ => {
                    if el.style_value("font-weight").is_some_and(|v| {
                        matches!(
                            v.as_str(),
                            "bold" | "bolder" | "600" | "700" | "800" | "900"
                        )
                    }) {
                        found.bold = true;
                    }
                    if el
                        .style_value("font-style")
                        .is_some_and(|v| matches!(v.as_str(), "italic" | "oblique"))
                    {
                        found.italic = true;
                    }
                }
            }
            let inner = inline(
                &children,
                ctx,
                Emph {
                    bold: emph.bold || found.bold,
                    italic: emph.italic || found.italic,
                },
                flags,
            );
            let added = Emph {
                bold: found.bold && !emph.bold,
                italic: found.italic && !emph.italic,
            };
            let wrapped = wrap_emph(&inner.text, added, before);
            take_todo(out, &inner);
            out.text.push_str(&wrapped);
        }
        "code" | "kbd" | "samp" | "tt" | "var" => {
            let code = plain_text(&el.children, " ");
            out.text
                .push_str(&inline_code(collapse_ws(code.trim()).trim()));
        }
        "a" if !flags.in_link && el.attr("href").is_some() => {
            let href = el.attr("href").unwrap_or_default().trim().to_string();
            let inner = inline(
                &children,
                ctx,
                emph,
                Flags {
                    in_link: true,
                    ..flags
                },
            );
            take_todo(out, &inner);
            if is_web_url(&href) {
                out.text.push_str(&markdown_link(&inner.text, &href));
            } else if inner.text.trim().is_empty() {
                // evernote:// 之类的内部链接与 mailto：时简的渲染器只放行 http(s)，只留文字
                let shown = href.strip_prefix("mailto:").unwrap_or(&href);
                push_escaped(&mut out.text, &collapse_ws(shown), false, flags);
            } else {
                out.text.push_str(&inner.text);
            }
        }
        "img" => {
            let alt = el.attr("alt").unwrap_or_default().trim();
            let line_start = out.text.is_empty() || out.text.ends_with('\n');
            push_escaped(&mut out.text, &collapse_ws(alt), line_start, flags);
        }
        "en-todo" => {
            let done = el
                .attr("checked")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"));
            if out.text.is_empty() && out.todo.is_none() {
                out.todo = Some(done);
            } else {
                out.text.push_str(if done { "☑ " } else { "☐ " });
            }
        }
        "en-media" => out.text.push_str(&media_placeholder(el, ctx)),
        "en-crypt" => out.text.push_str("（加密内容未导入）"),
        _ => {
            let inner = inline(&children, ctx, emph, flags);
            take_todo(out, &inner);
            out.text.push_str(&inner.text);
        }
    }
}

/// 给强调加上标记。首尾空白挪到标记外面（`** 粗体 **` 不成强调）；前一个字符是同一种标记时
/// 换一种（`**a****b**` 里连成一串的星号会让解析器分不清开与闭）。
fn wrap_emph(inner: &str, emph: Emph, before: Option<char>) -> String {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return inner.to_string();
    }
    let lead = &inner[..inner.len() - inner.trim_start().len()];
    let trail = &inner[inner.trim_end().len()..];
    let marker_char = if before == Some('*') { '_' } else { '*' };
    let marker: String = match (emph.bold, emph.italic) {
        (true, true) => std::iter::repeat_n(marker_char, 3).collect(),
        (true, false) => std::iter::repeat_n(marker_char, 2).collect(),
        (false, true) => marker_char.to_string(),
        (false, false) => String::new(),
    };
    if marker.is_empty() {
        return inner.to_string();
    }
    format!("{lead}{marker}{trimmed}{marker}{trail}")
}

fn inline_code(content: &str) -> String {
    let longest = content.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence: String = std::iter::repeat_n('`', (longest + 1).max(1)).collect();
    if content.starts_with('`') || content.ends_with('`') {
        format!("{fence} {content} {fence}")
    } else {
        format!("{fence}{content}{fence}")
    }
}

fn media_placeholder(el: &Element, ctx: &mut Ctx) -> String {
    let mime = el
        .attr("type")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let seen = ctx.media_seen.entry(mime.clone()).or_insert(0);
    let resource = ctx
        .resources
        .iter()
        .filter(|r| !mime.is_empty() && r.mime.eq_ignore_ascii_case(&mime))
        .nth(*seen);
    *seen += 1;
    ctx.attachments += 1;
    let label = if mime.starts_with("image/") {
        "图片"
    } else {
        "附件"
    };
    let name = resource
        .and_then(|r| r.file_name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty());
    match name {
        Some(name) => format!("（{label}未导入：{name}）"),
        None => format!("（{label}未导入）"),
    }
}

pub(crate) fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && lower.chars().nth("http://".len()).is_some()
}

// ---------------------------------------------------------------------------------------------
// 文字
// ---------------------------------------------------------------------------------------------

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{0C}')
}

/// 按 HTML 规则折叠空白：连续的空格 / 制表 / 换行算一个空格，首尾的空白各留一个（不间断空格不动）。
fn collapse_ws(raw: &str) -> Cow<'_, str> {
    if !raw.chars().any(is_ws) {
        return Cow::Borrowed(raw);
    }
    let body = raw.trim_matches(is_ws);
    let mut folded = String::with_capacity(raw.len());
    if body.len() != raw.len() && raw.starts_with(is_ws) {
        folded.push(' ');
    }
    let pieces: Vec<&str> = body
        .split(is_ws)
        .filter(|piece| !piece.is_empty())
        .collect();
    folded.push_str(&pieces.join(" "));
    if body.len() != raw.len() && raw.ends_with(is_ws) {
        folded.push(' ');
    }
    Cow::Owned(folded)
}

/// `&` 后面像不像一个实体引用（`&amp;` / `&#123;` / `&#x1F;`）。
fn entity_like(rest: &str) -> bool {
    let Some(semi) = rest.find(';') else {
        return false;
    };
    if semi == 0 || semi > 32 {
        return false;
    }
    let name = &rest[..semi];
    if let Some(digits) = name.strip_prefix('#') {
        let digits = digits.strip_prefix(['x', 'X']).unwrap_or(digits);
        return !digits.is_empty() && digits.chars().all(|c| c.is_ascii_hexdigit());
    }
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric())
}

/// 写入一段（已折叠空白的）文字并做最小限度的 Markdown 转义。`at_line_start` 为真时，
/// 连行首会被当成块语法的字符一起转义。
fn push_escaped(out: &mut String, s: &str, at_line_start: bool, flags: Flags) {
    if at_line_start && !s.is_empty() {
        let first = s.chars().next().unwrap_or_default();
        let mut skip = 0;
        if first.is_ascii_digit() {
            // 有序列表：`1.` / `1)` 后面是空格或行尾
            let digits = s.bytes().take_while(u8::is_ascii_digit).count();
            let after: Vec<char> = s[digits..].chars().take(2).collect();
            if matches!(after.first(), Some('.') | Some(')'))
                && matches!(after.get(1), None | Some(' '))
            {
                out.push_str(&s[..digits]);
                out.push('\\');
                if let Some(mark) = after.first() {
                    out.push(*mark);
                }
                skip = digits + after.first().map_or(0, |c| c.len_utf8());
            }
        }
        if skip == 0 {
            let next = s.chars().nth(1);
            let bullet_like = matches!(first, '-' | '+') && next == Some(' ');
            let heading_like = first == '#'
                && s.chars().take(7).any(|c| c == ' ')
                && s.chars().take_while(|c| *c == '#').count() <= 6;
            let setext = first == '=' && s.chars().all(|c| c == '=');
            if bullet_like || heading_like || first == '>' || setext {
                out.push('\\');
            }
        }
        escape_run(out, &s[skip..], flags);
        return;
    }
    escape_run(out, s, flags);
}

fn escape_run(out: &mut String, s: &str, flags: Flags) {
    let mut index = 0;
    while index < s.len() {
        let rest = &s[index..];
        let ch = rest.chars().next().unwrap_or_default();
        let next = rest.chars().nth(1);
        match ch {
            '\\' => out.push_str("\\\\"),
            '*' => out.push_str("\\*"),
            '_' => out.push_str("\\_"),
            '`' => out.push_str("\\`"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            // 渲染器会把原始 HTML 整段丢掉：看着像标签 / 注释 / 自动链接的 `<` 才转义
            '<' if next
                .is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')) =>
            {
                out.push_str("\\<");
            }
            '&' if entity_like(&rest[1..]) => out.push_str("\\&"),
            '|' if flags.in_table => out.push_str("\\|"),
            _ => out.push(ch),
        }
        index += ch.len_utf8();
    }
}

/// 元素里的纯文字（不解 Markdown，只收标签之间的文字）；`br` 记成 `br` 参数给的字符串。
fn plain_text(nodes: &[Node], br: &str) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Element(el) => {
                if el.name == "br" {
                    out.push_str(br);
                } else {
                    out.push_str(&plain_text(&el.children, br));
                }
            }
        }
    }
    out
}

fn pre_text(el: &Element) -> String {
    plain_text(&el.children, "\n")
        .trim_matches(['\n', '\r'])
        .to_string()
}

/// `-en-codeblock: true` 的 div：Evernote 的代码块，里面每个 div 是一行。
fn codeblock_text(el: &Element) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut pending = String::new();
    for node in &el.children {
        match node {
            Node::Text(text) => pending.push_str(text),
            Node::Element(child) if child.name == "br" => {
                lines.push(std::mem::take(&mut pending).trim_end().to_string());
            }
            Node::Element(child) if matches!(child.name.as_str(), "div" | "p") => {
                if !pending.trim().is_empty() {
                    lines.push(std::mem::take(&mut pending).trim_end().to_string());
                }
                lines.push(plain_text(&child.children, " ").trim_end().to_string());
            }
            Node::Element(child) => pending.push_str(&plain_text(&child.children, " ")),
        }
    }
    if !pending.trim().is_empty() {
        lines.push(pending.trim_end().to_string());
    }
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

/// 去掉每行行尾的空格与首尾空行（硬换行的反斜杠留在行尾）。
fn tidy_lines(text: &str) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| line.trim_end_matches([' ', '\t']).to_string())
        .collect();
    let Some(first) = lines.iter().position(|line| !line.is_empty()) else {
        return String::new();
    };
    let last = lines
        .iter()
        .rposition(|line| !line.is_empty())
        .unwrap_or(first);
    lines[first..=last].join("\n")
}

// ---------------------------------------------------------------------------------------------
// 块 → Markdown
// ---------------------------------------------------------------------------------------------

fn to_markdown(blocks: &[Block]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut index = 0;
    while index < blocks.len() {
        match &blocks[index] {
            Block::Paragraph { todo: Some(_), .. } => {
                // 连续的勾选段落是一条列表
                let mut end = index;
                let mut items = Vec::new();
                while let Some(Block::Paragraph {
                    text,
                    todo: Some(checked),
                }) = blocks.get(end)
                {
                    items.push(ListItem {
                        checked: Some(*checked),
                        text: text.clone(),
                        blocks: Vec::new(),
                    });
                    end += 1;
                }
                parts.push(render_list(false, 1, &items));
                // `index` 已经指向下一段，别再跳过它
                index = end;
                continue;
            }
            Block::Paragraph { text, .. } => parts.push(text.clone()),
            Block::Heading(level, text) => {
                let hashes: String = std::iter::repeat_n('#', *level as usize).collect();
                parts.push(format!("{hashes} {text}"));
            }
            Block::List {
                ordered,
                start,
                items,
            } => parts.push(render_list(*ordered, *start, items)),
            Block::Quote(inner) => {
                let quoted = to_markdown(inner);
                let mut out = String::new();
                for line in quoted.split('\n') {
                    if line.is_empty() {
                        out.push('>');
                    } else {
                        out.push_str("> ");
                        out.push_str(line);
                    }
                    out.push('\n');
                }
                parts.push(out.trim_end_matches('\n').to_string());
            }
            Block::Code(code) => parts.push(fenced(code)),
            Block::Table { header, rows } => parts.push(gfm_table(header, rows)),
        }
        index += 1;
    }
    parts.join("\n\n")
}

fn render_list(ordered: bool, start: u32, items: &[ListItem]) -> String {
    let mut out = String::new();
    for (offset, item) in items.iter().enumerate() {
        let number = u32::try_from(offset).unwrap_or(u32::MAX);
        let marker = if ordered {
            format!("{}.", start.saturating_add(number))
        } else {
            "-".to_string()
        };
        let mut head = format!("{marker} ");
        if let Some(done) = item.checked {
            head.push_str(if done { "[x] " } else { "[ ] " });
        }
        let indent = " ".repeat(marker.chars().count() + 1);
        let mut first = true;
        for line in item.text.split('\n') {
            if first {
                out.push_str(&head);
                first = false;
            } else {
                out.push_str(&indent);
            }
            out.push_str(line.trim_end_matches([' ', '\t']));
            out.push('\n');
        }
        if first {
            // 没有文字的条目：光一个标记
            out.push_str(&marker);
            out.push('\n');
        }
        if !item.blocks.is_empty() {
            for line in to_markdown(&item.blocks).split('\n') {
                if line.is_empty() {
                    out.push('\n');
                } else {
                    out.push_str(&indent);
                    out.push_str(line);
                    out.push('\n');
                }
            }
        }
    }
    out.trim_end_matches('\n').to_string()
}

fn fenced(code: &str) -> String {
    let longest = code
        .lines()
        .map(|line| line.chars().take_while(|c| *c == '`').count())
        .max()
        .unwrap_or(0);
    let fence: String = std::iter::repeat_n('`', (longest + 1).max(3)).collect();
    if code.is_empty() {
        format!("{fence}\n{fence}")
    } else {
        format!("{fence}\n{code}\n{fence}")
    }
}

fn cell_text(cell: &Cell) -> &str {
    &cell.text
}

fn cell_rule(cell: &Cell) -> &str {
    match cell.align {
        Align::None => "---",
        Align::Left => ":--",
        Align::Center => ":-:",
        Align::Right => "--:",
    }
}

fn gfm_table(header: &[Cell], rows: &[Vec<Cell>]) -> String {
    let cells = |cells: &[Cell], map: fn(&Cell) -> &str| -> String {
        cells.iter().map(map).collect::<Vec<_>>().join(" | ")
    };
    let mut out = format!("| {} |\n", cells(header, cell_text));
    out.push_str(&format!("| {} |\n", cells(header, cell_rule)));
    for row in rows {
        out.push_str(&format!("| {} |\n", cells(row, cell_text)));
    }
    out.trim_end_matches('\n').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res(mime: &str, name: &str) -> EnexResource {
        EnexResource {
            mime: mime.to_string(),
            file_name: Some(name.to_string()),
        }
    }

    #[test]
    fn collapse_ws_keeps_single_spaces_and_nbsp() {
        assert_eq!(collapse_ws("a  b"), "a b");
        assert_eq!(collapse_ws("<div> & *b*"), "<div> & *b*");
        assert_eq!(collapse_ws("a\n\t b "), "a b ");
        assert_eq!(collapse_ws("plain"), "plain");
        assert_eq!(collapse_ws("x\u{00a0}\u{00a0}y"), "x\u{00a0}\u{00a0}y");
    }

    #[test]
    fn entity_like_recognises_references() {
        assert!(entity_like("amp;"));
        assert!(entity_like("nbsp;x"));
        assert!(entity_like("#x3c;"));
        assert!(!entity_like("amp"));
        assert!(!entity_like("a b;"));
    }

    #[test]
    fn escape_plain_text_protects_markup() {
        assert_eq!(
            escape_plain_text("<div> & *b* &amp;"),
            "\\<div> & \\*b\\* \\&amp;"
        );
        assert_eq!(
            escape_plain_text("1. 不是列表\n# 不是标题"),
            "1\\. 不是列表\n\\# 不是标题"
        );
    }

    #[test]
    fn markdown_link_escapes_destination_only_when_needed() {
        assert_eq!(
            markdown_link("", "https://a.b/c"),
            "[https://a.b/c](https://a.b/c)"
        );
        assert_eq!(
            markdown_link("看这里", "https://a.b/c?x=(1)"),
            "[看这里](<https://a.b/c?x=(1)>)"
        );
    }

    #[test]
    fn enml_to_markdown_maps_the_common_constructs() {
        let enml = r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE en-note SYSTEM "http://xml.evernote.com/pub/evernote-export2.dtd">
<en-note><div>第一段&nbsp;带<u>下划线</u>与&nbsp;<b>粗体</b>、<i>斜体</i>。</div>
<div><h2 style="--en-heading: true">二级</h2></div>
<ul><li>甲<ol start="3"><li>丙</li></ol></li><li><en-todo checked="true"/>乙</li></ul>
<div><en-todo checked="false"/>独立待办</div><div><en-todo checked="true"/>第二件</div><div>普通段落</div>
<div style="-en-codeblock: true;"><div>let x = 1 &lt; 2;</div><div>println!("{}\n", x);</div></div>
<div>链接 <a href="https://example.com/a?b=1&amp;c=2">例子</a> / <a href="evernote:///view/1/">内部</a> / <a href="mailto:a@b.c"></a></div>
<div><en-media type="image/png" hash="1"/><en-media type="application/pdf" hash="2"/><en-crypt hint="x">AAA</en-crypt></div>
<table><tr><th align="center">A</th><th>B</th></tr><tr><td>a|b</td><td><b>c</b></td></tr></table></en-note>"#;
        let out = enml_to_markdown(
            enml,
            &[
                res("image/png", "截图.png"),
                res("application/pdf", "说明.pdf"),
            ],
        )
        .expect("well-formed");
        assert_eq!(
            out.markdown,
            [
                "第一段\u{00a0}带下划线与\u{00a0}**粗体**、*斜体*。",
                "## 二级",
                "- 甲\n  3. 丙\n- [x] 乙",
                "- [ ] 独立待办\n- [x] 第二件",
                "普通段落",
                "```\nlet x = 1 < 2;\nprintln!(\"{}\\n\", x);\n```",
                "链接 [例子](https://example.com/a?b=1&c=2) / 内部 / a@b.c",
                "（图片未导入：截图.png）（附件未导入：说明.pdf）（加密内容未导入）",
                "| A | B |\n| :-: | --- |\n| a\\|b | **c** |",
            ]
            .join("\n\n"),
        );
        assert_eq!(out.attachments, 2);
    }

    #[test]
    fn enml_to_markdown_reports_malformed_xml() {
        // 标签没闭合是容错的；真正坏掉的（非法字符引用）才报错
        let err = enml_to_markdown("<en-note><div>&#xZZ;</div>", &[]).expect_err("bad char ref");
        assert!(matches!(err, EnmlError::Malformed(_)), "{err:?}");
    }

    #[test]
    fn plain_text_ignores_tags_but_keeps_line_breaks_in_pre() {
        let root = parse_dom("<div>a<b>b</b><br/>c &amp; d<![CDATA[<raw>]]></div>").expect("ok");
        let Node::Element(div) = &root.children[0] else {
            panic!("div");
        };
        assert_eq!(plain_text(&div.children, "\n"), "ab\nc & d<raw>");
    }
}
