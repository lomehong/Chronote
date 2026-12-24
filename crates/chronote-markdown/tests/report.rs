// render_reported：预览的降级说明（技术方案 §24.5）。html 必须与 render 逐字节相同。

use chronote_markdown::{render, render_reported};

const TABLE_NOTICE: &str = "表格在预览里按纯文本显示";
const IMAGE_NOTICE: &str = "图片只显示替代文字";
const HTML_NOTICE: &str = "原始 HTML 不会显示";

#[test]
fn supported_markdown_has_no_notices() {
    let source = "# 标题\n\n段落有 **粗体**、*斜体*、`行内代码` 与 [链接](https://example.com)。\n\n> 引用\n\n- 列表\n- [x] 勾选\n\n```rust\nfn main() {}\n```\n";
    let rendered = render_reported(source);
    assert!(rendered.notices.is_empty(), "{:?}", rendered.notices);
    assert_eq!(rendered.html, render(source));
}

#[test]
fn tables_are_reported_in_first_seen_order() {
    let source = "| 列一 | 列二 |\n| --- | --- |\n| a | b |\n";
    let rendered = render_reported(source);
    assert_eq!(rendered.notices, vec![TABLE_NOTICE]);
    // 表格没有变成 <table>，按纯文本输出。
    assert!(!rendered.html.contains("<table"));
    assert!(rendered.html.contains("列一"));
    assert_eq!(rendered.html, render(source));
}

#[test]
fn images_raw_html_and_tables_are_each_reported_once() {
    let source = "![示意图](https://example.com/a.png)\n\n<div onclick=\"x()\">原始 HTML</div>\n\n![另一张](b.png)\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n<span>行内 HTML</span>\n";
    let rendered = render_reported(source);
    assert_eq!(
        rendered.notices,
        vec![IMAGE_NOTICE, HTML_NOTICE, TABLE_NOTICE]
    );
    assert_eq!(rendered.html, render(source));
    assert!(rendered.html.contains("示意图"));
    assert!(!rendered.html.contains("<img"));
    assert!(!rendered.html.contains("<div"));
}

#[test]
fn code_blocks_and_examples_inside_them_are_not_reported() {
    // 代码块里的图片 / HTML / 表格写法是用户要展示的字面内容，渲染器原样输出在 <code> 里，不算降级。
    let source = "```\n![图](a.png)\n<div>x</div>\n| a | b |\n| - | - |\n```\n\n行内 `![图](a.png)` 也一样。\n";
    let rendered = render_reported(source);
    assert!(rendered.notices.is_empty(), "{:?}", rendered.notices);
    assert_eq!(rendered.html, render(source));
}

#[test]
fn empty_input_renders_nothing() {
    let rendered = render_reported("");
    assert_eq!(rendered, chronote_markdown::Rendered::default());
}

#[test]
fn every_report_is_non_empty_chinese_text() {
    let source = "| a | b |\n| - | - |\n![图](a.png)\n\n<b>x</b>\n";
    for notice in render_reported(source).notices {
        assert!(!notice.trim().is_empty());
        assert!(!notice.is_ascii());
    }
}

/// 手动性能探针：`render_reported` 为了给出降级说明要把 Markdown 多解析一遍，量一下这一遍的代价
/// （发布检查单里的 `perf-ui-smoke` 没法跑时的替代证据）。
/// 运行：cargo test --release -p chronote-markdown --jobs 2 perf_probe -- --ignored --nocapture
#[test]
#[ignore = "性能探针：需 --ignored 手动运行（release）"]
fn perf_probe_render_reported_overhead() {
    fn median(values: &mut [f64]) -> f64 {
        values.sort_by(|a, b| a.total_cmp(b));
        values[values.len() / 2]
    }
    let paragraph =
        "这是一段用于性能测试的中文正文，包含 **粗体**、`行内代码` 与 [链接](https://example.com/a)。\n\n";
    println!("render 与 render_reported 的中位耗时（毫秒，各 20 次）");
    for chars in [1_000_usize, 9_000, 100_000] {
        let mut source = String::new();
        while source.chars().count() < chars {
            source.push_str(paragraph);
        }
        for _ in 0..3 {
            std::hint::black_box(render(&source));
            std::hint::black_box(render_reported(&source));
        }
        let mut plain = Vec::new();
        let mut reported = Vec::new();
        for _ in 0..20 {
            let start = std::time::Instant::now();
            std::hint::black_box(render(&source));
            plain.push(start.elapsed().as_secs_f64() * 1000.0);
            let start = std::time::Instant::now();
            std::hint::black_box(render_reported(&source));
            reported.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        let plain_ms = median(&mut plain);
        let reported_ms = median(&mut reported);
        println!(
            "chars≈{chars}: render {plain_ms:.2} ms / render_reported {reported_ms:.2} ms（多 {:.2} ms）",
            reported_ms - plain_ms
        );
    }
}
