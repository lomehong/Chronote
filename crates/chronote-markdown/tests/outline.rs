//! `outline`（技术方案 §33）：从原始 Markdown 取标题大纲，层级保真（h4–h6 不降）。

use chronote_markdown::{outline, OutlineHeading};

fn h(level: u8, text: &str) -> OutlineHeading {
    OutlineHeading {
        level,
        text: text.to_string(),
    }
}

#[test]
fn keeps_original_levels_one_to_six_in_order() {
    let body = "# 一级\n\n正文\n\n### 三级\n\n###### 六级\n\n## 二级\n";
    assert_eq!(
        outline(body),
        vec![h(1, "一级"), h(3, "三级"), h(6, "六级"), h(2, "二级")]
    );
}

#[test]
fn skips_code_blocks_and_takes_inline_text_only() {
    let body = "## 用法 `note` 与 **强调**\n\n```\n# 代码里的注释不是标题\n```\n\n#   多余   空白  \n\n#\n\n普通段落";
    let got = outline(body);
    assert_eq!(got, vec![h(2, "用法 note 与 强调"), h(1, "多余 空白")]);
}

#[test]
fn headings_with_links_and_escapes_keep_text() {
    let body = "## [标题](https://example.com) 与 \\# 号\n\n## 第二行\n继续文字\n";
    let got = outline(body);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].text, "标题 与 # 号");
    assert_eq!(
        got[1].text, "第二行",
        "ATX 标题到行尾为止，下一行段落不算标题"
    );
}

#[test]
fn no_headings_returns_empty() {
    assert!(outline("").is_empty());
    assert!(outline("只有正文，没有 `# 标题`。").is_empty());
}
