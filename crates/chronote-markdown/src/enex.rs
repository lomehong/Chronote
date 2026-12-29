//! 印象笔记 / Evernote 导出文件（`.enex`，技术方案 §29）的解析，以及导入笔记的组装。
//!
//! `.enex` 是 XML：根元素 `en-export` 下每条笔记一个 `note`（标题、ENML 正文、创建 / 更新时间、标签、
//! 属性、资源）。资源是 base64 大块，这里**流式**读、只取类型与文件名，数据本身不进内存。
//! 认的是内容不是扩展名：印象笔记导出的 `.notes` 也是这个结构。
//!
//! `content` 的 `encoding` 属性说明正文的编码：没有是 ENML 原文；`base64:aes` 是印象笔记 2022 年起的
//! 加密导出（密钥不公开，除了印象笔记谁都读不了）——整个文件按文件级错误拒绝，绝不能把密文当正文。
//!
//! 导出的时间格式是 `YYYYMMDDTHHMMSSZ`（UTC）；这里只换成时简用的 RFC 3339 毫秒 `Z` 写法，
//! 不引 chrono——超出日历范围的值交给调用方兜底。

use std::fmt;
use std::io::BufRead;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::enml::{
    enml_to_markdown, is_web_url, markdown_link, push_ref, tag_attr, tag_name, EnexResource,
    EnmlError,
};

/// 一个导出文件（印象笔记里通常对应一个笔记本）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnexExport {
    /// 导出程序自报的身份，如 `Evernote/Windows`；只用于诊断
    pub application: Option<String>,
    pub notes: Vec<EnexNote>,
}

/// 导出文件里的一条笔记：正文还是 ENML 原文，时间是导出文件里的原串。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnexNote {
    pub title: String,
    pub content_enml: String,
    pub created_raw: Option<String>,
    pub updated_raw: Option<String>,
    pub tags: Vec<String>,
    pub author: Option<String>,
    pub source_url: Option<String>,
    pub resources: Vec<EnexResource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnexError {
    /// 根元素不是 `en-export`：不是印象笔记 / Evernote 的导出文件
    NotEnex(String),
    /// 不是良构的 XML，或读取失败
    Malformed(String),
    /// 笔记正文是加密的（`content encoding="base64:aes"`）：印象笔记的加密导出，密钥不公开
    Encrypted,
    /// 笔记正文用了这里不认的编码（很老的客户端导出的 `base64` 等）
    UnsupportedEncoding(String),
}

impl fmt::Display for EnexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EnexError::NotEnex(root) => {
                write!(
                    f,
                    "不是印象笔记 / Evernote 导出的文件（根元素是 `<{root}>`）"
                )
            }
            EnexError::Malformed(why) => write!(f, "导出文件不是合法的 XML：{why}"),
            EnexError::Encrypted => {
                write!(f, "笔记正文是加密的（印象笔记的加密导出，.notes）")
            }
            EnexError::UnsupportedEncoding(encoding) => {
                write!(f, "笔记正文用了读不了的编码（{encoding}）")
            }
        }
    }
}

impl std::error::Error for EnexError {}

/// 流式解析一个 `.enex`。单条笔记里的坏数据（缺时间、缺标题）不算错误，照常返回；
/// 根元素不对、XML 本身坏掉、或正文是加密 / 不认的编码才算失败（后两种读到第一个 `content`
/// 的开始标签就返回，不必把后面的密文读完）。
pub fn parse_enex(mut reader: impl BufRead) -> Result<EnexExport, EnexError> {
    let mut xml = Reader::from_reader(&mut reader);
    xml.config_mut().check_end_names = false;
    xml.config_mut().allow_unmatched_ends = true;
    let mut export = EnexExport::default();
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut note = EnexNote::default();
    let mut resource: Option<EnexResource> = None;
    let mut seen_root = false;
    let mut buf = Vec::new();
    loop {
        let event = match xml.read_event_into(&mut buf) {
            Ok(event) => event,
            Err(e) => return Err(EnexError::Malformed(e.to_string())),
        };
        match event {
            Event::Start(tag) => {
                let name = tag_name(&tag);
                if !seen_root {
                    if name != "en-export" {
                        return Err(EnexError::NotEnex(name));
                    }
                    seen_root = true;
                    export.application = tag_attr(&tag, "application");
                }
                text.clear();
                if stack.len() == 2
                    && stack[0] == "en-export"
                    && stack[1] == "note"
                    && name == "content"
                {
                    if let Some(encoding) = tag_attr(&tag, "encoding").filter(|e| !e.is_empty()) {
                        return Err(if encoding == "base64:aes" {
                            EnexError::Encrypted
                        } else {
                            EnexError::UnsupportedEncoding(encoding)
                        });
                    }
                }
                if stack.len() == 1 && name == "note" {
                    note = EnexNote::default();
                } else if stack.len() == 2 && name == "resource" {
                    resource = Some(EnexResource {
                        mime: String::new(),
                        file_name: None,
                    });
                }
                stack.push(name);
            }
            Event::Empty(_) => {}
            Event::End(_) => {
                let Some(name) = stack.pop() else {
                    continue;
                };
                let value = std::mem::take(&mut text);
                let path = format!("{}/{}", stack.join("/"), name);
                capture(&path, value.trim(), &mut note, &mut resource, &mut export);
            }
            Event::Text(t) => text.push_str(&t.xml10_content()),
            Event::CData(c) => text.push_str(&c.xml10_content()),
            Event::GeneralRef(r) => push_ref(&mut text, &r).map_err(EnexError::Malformed)?,
            Event::Eof => break,
            Event::Decl(_) | Event::DocType(_) | Event::Comment(_) | Event::PI(_) => {}
        }
    }
    if !seen_root {
        return Err(EnexError::NotEnex(String::new()));
    }
    Ok(export)
}

/// 一个元素收尾时，把它的文字按所在位置记进当前笔记 / 资源。
fn capture(
    path: &str,
    value: &str,
    note: &mut EnexNote,
    resource: &mut Option<EnexResource>,
    export: &mut EnexExport,
) {
    match path {
        "en-export/note/title" => note.title = value.to_string(),
        "en-export/note/content" => note.content_enml = value.to_string(),
        "en-export/note/created" => {
            note.created_raw = (!value.is_empty()).then(|| value.to_string())
        }
        "en-export/note/updated" => {
            note.updated_raw = (!value.is_empty()).then(|| value.to_string())
        }
        "en-export/note/tag" => {
            if !value.is_empty() {
                note.tags.push(value.to_string());
            }
        }
        "en-export/note/note-attributes/author" => {
            note.author = (!value.is_empty()).then(|| value.to_string())
        }
        "en-export/note/note-attributes/source-url" => {
            note.source_url = (!value.is_empty()).then(|| value.to_string())
        }
        "en-export/note/resource/mime" => {
            if let Some(res) = resource.as_mut() {
                res.mime = value.to_string();
            }
        }
        "en-export/note/resource/resource-attributes/file-name" => {
            if let Some(res) = resource.as_mut() {
                res.file_name = (!value.is_empty()).then(|| value.to_string());
            }
        }
        "en-export/note/resource" => {
            if let Some(res) = resource.take() {
                if !res.mime.is_empty() {
                    note.resources.push(res);
                }
            }
        }
        "en-export/note" => {
            if let Some(res) = resource.take() {
                if !res.mime.is_empty() {
                    note.resources.push(res);
                }
            }
            export.notes.push(std::mem::take(note));
        }
        _ => {}
    }
}

/// 导出文件里的时间 `YYYYMMDDTHHMMSSZ` → 时简的 RFC 3339 毫秒 `Z`（`2020-09-12T08:00:00.000Z`）。
/// 格式或范围不对返回 `None`，由调用方兜底。
pub fn enex_stamp(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() != 16 || bytes[8] != b'T' || bytes[15] != b'Z' {
        return None;
    }
    let digits = |from: usize, to: usize| -> Option<u32> {
        let slice = &bytes[from..to];
        if !slice.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(slice).ok()?.parse().ok()
    };
    let year = digits(0, 4)?;
    let month = digits(4, 6).filter(|m| (1..=12).contains(m))?;
    let day = digits(6, 8).filter(|d| (1..=31).contains(d))?;
    let hour = digits(9, 11).filter(|h| *h <= 23)?;
    let minute = digits(11, 13).filter(|m| *m <= 59)?;
    let second = digits(13, 15).filter(|s| *s <= 59)?;
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z"
    ))
}

/// 导入时的长度上限（产品规则 5.2：标题 200、正文 100,000 个 Unicode 标量；由调用方传入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportLimits {
    pub title_max: usize,
    pub body_max: usize,
}

/// 组装好、可以直接写库的一条导入笔记。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportNote {
    pub title: String,
    pub body: String,
    /// 笔记本名（空字符串 = 没有归属，写库时进默认笔记本）。§31 起进真实结构，不再写进正文。
    pub notebook: String,
    /// 标签名。§31 起进真实结构，不再写进正文。
    pub tags: Vec<String>,
    /// RFC 3339（UTC，毫秒，`Z` 结尾）；导出文件里的时间解析不出来时为 `None`
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    /// 正文里没能导入的图片与附件个数
    pub attachments: usize,
    pub truncated_title: bool,
    pub truncated_body: bool,
}

const TRUNCATED_MARK: &str = "\n\n（正文过长，已截断）";

/// 把一条导出笔记转成时简笔记：ENML → Markdown，笔记本 / 标签作为结构字段带回，
/// 网页剪藏的原文链接保留在正文末尾（内容来源不是结构），按上限截断。
/// ENML 本身不是合法 XML 时返回错误，由调用方决定是否退成纯文字。
pub fn build_import_note(
    note: &EnexNote,
    notebook: &str,
    limits: ImportLimits,
) -> Result<ImportNote, EnmlError> {
    let out = enml_to_markdown(&note.content_enml, &note.resources)?;
    Ok(compose_import_note(
        note,
        notebook,
        &out.markdown,
        out.attachments,
        limits,
    ))
}

/// 用一段已经是 Markdown 的正文组装导入笔记（结构化转换失败、退成纯文字时走这里）。
pub fn compose_import_note(
    note: &EnexNote,
    notebook: &str,
    markdown: &str,
    attachments: usize,
    limits: ImportLimits,
) -> ImportNote {
    let title = truncate_scalars(note.title.trim(), limits.title_max);
    let mut body = markdown.trim().to_string();
    if let Some(link) = source_link_line(note) {
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str(&link);
    }
    let truncated_body = count_scalars(&body) > limits.body_max;
    if truncated_body {
        let keep = limits
            .body_max
            .saturating_sub(count_scalars(TRUNCATED_MARK));
        body = format!("{}{TRUNCATED_MARK}", truncate_scalars(&body, keep));
    }
    ImportNote {
        truncated_title: count_scalars(note.title.trim()) > limits.title_max,
        title,
        notebook: notebook.trim().to_string(),
        tags: note
            .tags
            .iter()
            .map(|tag| tag.trim().replace('\n', " "))
            .filter(|tag| !tag.is_empty())
            .collect(),
        created_at: note.created_raw.as_deref().and_then(enex_stamp),
        updated_at: note.updated_raw.as_deref().and_then(enex_stamp),
        body,
        attachments,
        truncated_body,
    }
}

/// 网页剪藏的原文链接行：`原文链接：[url](url)`；不是公网网址（如印象笔记自己的内部链接）不写。
fn source_link_line(note: &EnexNote) -> Option<String> {
    let url = note
        .source_url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_web_url(u))?;
    Some(format!("原文链接：{}", markdown_link("", url)))
}

/// ENML 原文里 `en-media` 的个数（退成纯文字时没有占位文字可数，用它统计未导入的附件）。
pub fn count_media(enml: &str) -> usize {
    enml.match_indices("<en-media").count()
}

fn count_scalars(text: &str) -> usize {
    text.chars().count()
}

fn truncate_scalars(text: &str, max: usize) -> String {
    if count_scalars(text) <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<EnexExport, EnexError> {
        parse_enex(text.as_bytes())
    }

    fn limits() -> ImportLimits {
        ImportLimits {
            title_max: 10,
            body_max: 60,
        }
    }

    #[test]
    fn enex_stamp_converts_the_export_format_and_rejects_rubbish() {
        assert_eq!(
            enex_stamp("20200912T080000Z").as_deref(),
            Some("2020-09-12T08:00:00.000Z")
        );
        assert_eq!(
            enex_stamp("20180305T093000Z").as_deref(),
            Some("2018-03-05T09:30:00.000Z")
        );
        assert_eq!(enex_stamp("20201312T080000Z"), None, "13 月");
        assert_eq!(enex_stamp("20200912T086000Z"), None, "60 分");
        assert_eq!(enex_stamp("2020912 080000"), None);
        assert_eq!(enex_stamp(""), None);
    }

    #[test]
    fn parse_reads_notes_and_skips_resource_payloads() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE en-export SYSTEM "http://xml.evernote.com/pub/evernote-export2.dtd">
<en-export export-date="20261220T120000Z" application="Evernote/Windows" version="10.10">
  <note>
    <title>周会 &amp; 记录</title>
    <content><![CDATA[<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE en-note SYSTEM "x"><en-note><div>正文</div></en-note>]]></content>
    <created>20180305T093000Z</created>
    <updated>20200912T080000Z</updated>
    <tag>工作</tag>
    <tag>会议</tag>
    <note-attributes>
      <author>me@example.com</author>
      <source>mail.mp</source>
    </note-attributes>
    <resource>
      <data encoding="base64">AAAA</data>
      <mime>image/png</mime>
      <resource-attributes><file-name>白板.png</file-name></resource-attributes>
      <recognition><![CDATA[<?xml version="1.0"?><recoIndex>]]></recognition>
    </resource>
    <resource><data encoding="base64">BBBB</data><mime>application/pdf</mime></resource>
  </note>
  <note>
    <title>网页剪藏</title>
    <content><![CDATA[<?xml version="1.0"?><en-note><div>正文 2</div></en-note>]]></content>
    <created>20211001T235959Z</created><updated>20211002T000000Z</updated>
    <note-attributes><source-url>https://example.com/a?b=1&amp;c=2</source-url></note-attributes>
  </note>
</en-export>"#;
        let export = parse(text).expect("enex");
        assert_eq!(export.application.as_deref(), Some("Evernote/Windows"));
        assert_eq!(export.notes.len(), 2);
        let first = &export.notes[0];
        assert_eq!(first.title, "周会 & 记录");
        assert_eq!(first.created_raw.as_deref(), Some("20180305T093000Z"));
        assert_eq!(first.updated_raw.as_deref(), Some("20200912T080000Z"));
        assert_eq!(first.tags, ["工作", "会议"]);
        assert_eq!(first.author.as_deref(), Some("me@example.com"));
        assert!(first.source_url.is_none());
        assert_eq!(
            first.resources,
            [
                EnexResource {
                    mime: "image/png".into(),
                    file_name: Some("白板.png".into())
                },
                EnexResource {
                    mime: "application/pdf".into(),
                    file_name: None
                },
            ]
        );
        assert!(
            first.content_enml.starts_with("<?xml"),
            "{}",
            first.content_enml
        );
        assert!(first.content_enml.ends_with("</en-note>"));
        assert!(!first.content_enml.contains("AAAA"), "资源数据不进正文");
        assert_eq!(
            export.notes[1].source_url.as_deref(),
            Some("https://example.com/a?b=1&c=2")
        );
    }

    #[test]
    fn parse_rejects_files_that_are_not_enex() {
        assert_eq!(
            parse("<html><body>x</body></html>"),
            Err(EnexError::NotEnex("html".into()))
        );
        assert_eq!(parse(""), Err(EnexError::NotEnex(String::new())));
        // 标签没闭合是容错的；真正坏掉的（非法字符引用）才报错
        assert!(matches!(
            parse("<en-export><note><title>甲&#xZZ;</title></note></en-export>"),
            Err(EnexError::Malformed(_))
        ));
    }

    #[test]
    fn parse_refuses_encrypted_content_without_reading_the_ciphertext() {
        // 印象笔记 2022 年起的 .notes：正文是 base64:aes 密文。读到开始标签就返回，不看 CDATA。
        let encrypted =
            "<en-export><note><title>甲</title><content encoding=\"base64:aes\"><![CDATA[";
        assert_eq!(parse(encrypted), Err(EnexError::Encrypted));
        let err = parse(
            r#"<en-export><note><title>甲</title><content encoding="base64:aes"><![CDATA[RU5D]]></content><created>20200101T000000Z</created></note></en-export>"#,
        )
        .expect_err("加密");
        assert_eq!(err, EnexError::Encrypted);
        assert!(err.to_string().contains("加密"), "{err}");
        // 别的编码（很老的客户端的 base64）同样不猜，明确报错
        assert_eq!(
            parse(
                r#"<en-export><note><content encoding="base64">PCFE</content></note></en-export>"#
            ),
            Err(EnexError::UnsupportedEncoding("base64".into()))
        );
        // 空的 encoding 属性按普通导出算
        let export = parse(r#"<en-export><note><content encoding=""><![CDATA[<en-note><div>甲</div></en-note>]]></content></note></en-export>"#)
            .expect("plain");
        assert_eq!(export.notes.len(), 1);
        assert!(export.notes[0].content_enml.contains("<en-note>"));
    }

    #[test]
    fn parse_tolerates_unclosed_tags() {
        let export = parse("<en-export><note><title>没闭合</note></en-export>").expect("tolerant");
        assert_eq!(export.notes.len(), 1);
        assert_eq!(export.notes[0].title, "没闭合");
    }

    #[test]
    fn build_import_note_composes_body_structure_and_stamps() {
        let export = parse(
            r#"<en-export><note><title>标题</title><content><![CDATA[<?xml version="1.0"?><en-note><div>第一段</div><div><en-todo checked="true"/>待办</div></en-note>]]></content><created>20200912T080000Z</created><updated>20210101T000000Z</updated><tag>甲</tag><tag>乙</tag><note-attributes><source-url>https://example.com/p</source-url></note-attributes></note></en-export>"#,
        )
        .expect("enex");
        let note = build_import_note(
            &export.notes[0],
            "工作",
            ImportLimits {
                title_max: 200,
                body_max: 100_000,
            },
        )
        .expect("enml");
        assert_eq!(note.title, "标题");
        // 笔记本 / 标签进结构字段，不再写进正文；原文链接保留在正文末尾
        assert_eq!(note.notebook, "工作");
        assert_eq!(note.tags, ["甲", "乙"]);
        assert_eq!(
            note.body,
            "第一段\n\n- [x] 待办\n\n原文链接：[https://example.com/p](https://example.com/p)"
        );
        assert_eq!(note.created_at.as_deref(), Some("2020-09-12T08:00:00.000Z"));
        assert_eq!(note.updated_at.as_deref(), Some("2021-01-01T00:00:00.000Z"));
        assert_eq!(note.attachments, 0);
        assert!(!note.truncated_title && !note.truncated_body);
    }

    #[test]
    fn compose_truncates_long_titles_and_bodies() {
        let export = parse(
            r#"<en-export><note><title>一二三四五六七八九十十一十二</title><content><![CDATA[<?xml version="1.0"?><en-note><div>甲</div></en-note>]]></content></note></en-export>"#,
        )
        .expect("enex");
        let note = compose_import_note(&export.notes[0], "", "甲", 3, limits());
        assert_eq!(note.title, "一二三四五六七八九十");
        assert!(note.truncated_title);
        assert_eq!(note.body, "甲", "没有页脚行，正文就是正文");
        assert!(note.notebook.is_empty());
        assert!(note.tags.is_empty());
        assert!(!note.truncated_body);
        assert_eq!(note.attachments, 3);
        assert!(note.created_at.is_none() && note.updated_at.is_none());

        let long = "字".repeat(80);
        let note = compose_import_note(&export.notes[0], "", &long, 0, limits());
        assert!(note.truncated_body);
        assert_eq!(note.body.chars().count(), limits().body_max);
        assert!(note.body.ends_with("（正文过长，已截断）"));
    }

    #[test]
    fn notebook_is_trimmed_and_source_link_only_for_web_urls() {
        let export = parse(
            r#"<en-export><note><content><![CDATA[<?xml version="1.0"?><en-note><div>正文</div></en-note>]]></content><note-attributes><source-url>evernote:///view/1/</source-url></note-attributes></note></en-export>"#,
        )
        .expect("enex");
        let note = compose_import_note(&export.notes[0], "  工作  ", "正文", 0, limits());
        assert_eq!(
            note.body, "正文",
            "印象笔记内部链接不是网址，不写原文链接行"
        );
        assert_eq!(note.notebook, "工作", "笔记本名去首尾空白");
        assert_eq!(note.title, "");
    }

    #[test]
    fn count_media_counts_placeholders_in_raw_enml() {
        assert_eq!(
            count_media("<en-note><en-media type=\"image/png\"/><en-media/></en-note>"),
            2
        );
        assert_eq!(count_media(""), 0);
    }
}
