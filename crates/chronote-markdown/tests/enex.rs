//! 印象笔记导出文件的端到端解析：样例在仓库根目录的 `fixtures/enex/`（走查脚本也用同一份）。
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use chronote_markdown::{build_import_note, parse_enex, render_reported, EnexError, ImportLimits};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/enex")
        .join(name)
}

fn open(name: &str) -> BufReader<File> {
    BufReader::new(File::open(fixture(name)).expect("样例文件应当存在"))
}

fn product_limits() -> ImportLimits {
    ImportLimits {
        title_max: 200,
        body_max: 100_000,
    }
}

#[test]
fn parses_a_realistic_notebook_file() {
    let export = parse_enex(open("工作.enex")).expect("enex");
    assert_eq!(export.application.as_deref(), Some("Evernote/Windows"));
    assert_eq!(export.notes.len(), 3);

    let first = build_import_note(&export.notes[0], "工作", product_limits()).expect("enml");
    assert_eq!(first.title, "周会记录：发布安排");
    assert_eq!(
        first.created_at.as_deref(),
        Some("2018-03-05T09:30:00.000Z")
    );
    assert_eq!(
        first.updated_at.as_deref(),
        Some("2020-09-12T08:00:00.000Z")
    );
    assert_eq!(first.attachments, 2);
    // 笔记本 / 标签进结构字段，不再写进正文（技术方案 §31）
    assert_eq!(first.notebook, "工作");
    assert_eq!(first.tags, ["工作", "会议"]);
    assert_eq!(
        first.body,
        [
            "今天\u{00a0}讨论了三件事：",
            "- 发布时间定为**下周一**\n- [x] 通知设计稿\n- [ ] 更新文档\n  - 接口文档\n  - 用户手册",
            "验证命令：",
            "```\ncargo test --jobs 2\necho \"a < b && c\"\n```",
            "参考 [Rust 官网](https://www.rust-lang.org/)，内部链接 点这里。",
            "（图片未导入：白板.png）",
            "（附件未导入：需求说明.pdf）",
            "| 项目 | 负责人 |\n| --- | --- |\n| 发布 | 小王 |",
        ]
        .join("\n\n")
    );

    let second = build_import_note(&export.notes[1], "工作", product_limits()).expect("enml");
    assert_eq!(second.title, "网页剪藏：一篇关于 Rust 的文章");
    assert_eq!(second.attachments, 0);
    assert_eq!(second.notebook, "工作");
    // 网页剪藏的原文链接是内容来源不是结构：保留在正文末尾
    assert_eq!(
        second.body,
        [
            "[原文](https://example.com/rust-article?a=1&b=2)",
            "## 为什么选 Rust",
            "正文里有 \\<div> 字样、\\[方括号\\] 和 \\`反引号\\`。",
            "> 引用一句：\\*不是斜体\\*",
            "第一行\\\n第二行",
            "（加密内容未导入）",
            "原文链接：[https://example.com/rust-article?a=1&b=2](https://example.com/rust-article?a=1&b=2)",
        ]
        .join("\n\n")
    );

    let third = build_import_note(&export.notes[2], "工作", product_limits()).expect("enml");
    assert_eq!(third.title, "");
    assert_eq!(third.body, "只有一句话。");
    assert_eq!(third.notebook, "工作");
    assert_eq!(third.created_at, third.updated_at);
    assert_eq!(
        third.created_at.as_deref(),
        Some("2024-02-29T10:10:10.000Z")
    );
}

#[test]
fn converted_bodies_render_without_degradation() {
    // 转换出来的必须是时简渲染器能原样显示的 Markdown：不能触发「原始 HTML」「图片」这两种降级
    // （那意味着正文被吞掉），列表 / 表格 / 代码块 / 链接都要渲染出来。
    let export = parse_enex(open("工作.enex")).expect("enex");
    for note in &export.notes {
        let built = build_import_note(note, "工作", product_limits()).expect("enml");
        let rendered = render_reported(&built.body);
        assert!(
            rendered.notices.is_empty(),
            "正文：{}\n说明：{:?}",
            built.body,
            rendered.notices
        );
    }
    let first = build_import_note(&export.notes[0], "工作", product_limits()).expect("enml");
    let html = render_reported(&first.body).html;
    for fragment in [
        "<ul>",
        "<li><input type=\"checkbox\" disabled checked> 通知设计稿</li>",
        "<pre><code>cargo test --jobs 2\necho &quot;a &lt; b &amp;&amp; c&quot;\n</code></pre>",
        "<a href=\"https://www.rust-lang.org/\">Rust 官网</a>",
        "（图片未导入：白板.png）",
        "<table>",
        "<th scope=\"col\">项目</th>",
    ] {
        assert!(html.contains(fragment), "缺 {fragment:?}：\n{html}");
    }
    let second = build_import_note(&export.notes[1], "工作", product_limits()).expect("enml");
    let html = render_reported(&second.body).html;
    for fragment in [
        "<h2>为什么选 Rust</h2>",
        "正文里有 &lt;div&gt; 字样、[方括号] 和 `反引号`。",
        "<blockquote>\n<p>引用一句：*不是斜体*</p>",
        "第一行<br>\n第二行",
        "<a href=\"https://example.com/rust-article?a=1&amp;b=2\">https://example.com/rust-article?a=1&amp;b=2</a>",
    ] {
        assert!(html.contains(fragment), "缺 {fragment:?}：\n{html}");
    }
}

#[test]
fn an_empty_notebook_has_no_notes() {
    let export = parse_enex(open("空笔记本.enex")).expect("enex");
    assert_eq!(export.application.as_deref(), Some("印象笔记/Windows"));
    assert!(export.notes.is_empty());
}

#[test]
fn files_that_are_not_enex_are_rejected_with_a_reason() {
    let err = parse_enex(open("不是导出.enex")).expect_err("网页");
    assert_eq!(err, EnexError::NotEnex("html".to_string()));
    assert!(err.to_string().contains("不是印象笔记"));

    let err = parse_enex(open("坏文件.enex")).expect_err("截断的导出");
    assert!(matches!(err, EnexError::Malformed(_)), "{err:?}");
}

#[test]
fn encrypted_notes_exports_are_refused_wholesale() {
    // 印象笔记 2022 年起的 .notes：正文是 base64:aes 密文，密钥不公开——整个文件拒绝，
    // 一条也不导入（真实文件的结构见验收记录：所有笔记都是这个编码）
    let err = parse_enex(open("加密导出.notes")).expect_err("加密导出");
    assert_eq!(err, EnexError::Encrypted);
    assert!(err.to_string().contains("加密"), "{err}");
}

#[test]
fn plain_text_fallback_escapes_markup() {
    use chronote_markdown::{compose_import_note, count_media, escape_plain_text};
    let export = parse_enex(open("工作.enex")).expect("enex");
    let source = &export.notes[0];
    let text = escape_plain_text("<div>甲 &amp; 乙</div>\n*丙*");
    assert_eq!(text, "\\<div>甲 \\&amp; 乙\\</div>\n\\*丙\\*");
    let note = compose_import_note(
        source,
        "工作",
        &text,
        count_media(&source.content_enml),
        product_limits(),
    );
    assert_eq!(note.attachments, 2);
    assert_eq!(note.notebook, "工作");
    assert_eq!(note.tags, ["工作", "会议"]);
    // 退成纯文字的正文同样没有页脚行
    assert!(note
        .body
        .starts_with("\\<div>甲 \\&amp; 乙\\</div>\n\\*丙\\*"));
    assert!(!note.body.contains("来自印象笔记"));
}
