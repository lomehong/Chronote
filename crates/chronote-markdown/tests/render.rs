//! Markdown 白名单对照表（技术方案 8.1、AC-14、AC-36）。

use chronote_markdown::render;

fn check(md: &str, expected: &str) {
    assert_eq!(render(md), expected, "输入：{md:?}");
}

#[test]
fn empty_input() {
    check("", "");
}

#[test]
fn paragraphs_and_breaks() {
    check("一段正文", "<p>一段正文</p>\n");
    check("第一段\n\n第二段", "<p>第一段</p>\n<p>第二段</p>\n");
    // 软换行保留为换行符；硬换行输出 <br>
    check("a\nb", "<p>a\nb</p>\n");
    check("a  \nb", "<p>a<br>\nb</p>\n");
    check("a\\\nb", "<p>a<br>\nb</p>\n");
}

#[test]
fn headings_one_to_three_kept_and_four_to_six_demoted_to_three() {
    check("# 一级", "<h1>一级</h1>\n");
    check("## 二级", "<h2>二级</h2>\n");
    check("### 三级", "<h3>三级</h3>\n");
    check("#### 四级", "<h3>四级</h3>\n");
    check("##### 五级", "<h3>五级</h3>\n");
    check("###### 六级", "<h3>六级</h3>\n");
    // 标题属性扩展不开启：{#id} 按字面文字输出
    check("# 标题 {#id}", "<h1>标题 {#id}</h1>\n");
}

#[test]
fn emphasis_strong_inline_code() {
    check(
        "**粗** 与 *斜* 与 `code`",
        "<p><strong>粗</strong> 与 <em>斜</em> 与 <code>code</code></p>\n",
    );
    check("***都有***", "<p><em><strong>都有</strong></em></p>\n");
    // 行内代码内容转义
    check(
        "`<b> & </b>`",
        "<p><code>&lt;b&gt; &amp; &lt;/b&gt;</code></p>\n",
    );
}

#[test]
fn lists_unordered_ordered_nested() {
    check("- 一\n- 二\n", "<ul>\n<li>一</li>\n<li>二</li>\n</ul>\n");
    check("1. 一\n2. 二\n", "<ol>\n<li>一</li>\n<li>二</li>\n</ol>\n");
    // 有序列表从 1 以外的数字开始：保留 start
    check(
        "3. 三\n4. 四\n",
        "<ol start=\"3\">\n<li>三</li>\n<li>四</li>\n</ol>\n",
    );
    check(
        "- 外层\n  - 内层\n",
        "<ul>\n<li>外层<ul>\n<li>内层</li>\n</ul>\n</li>\n</ul>\n",
    );
}

#[test]
fn task_list_renders_disabled_checkboxes() {
    let html = render("- [ ] 待办\n- [x] 完成\n");
    assert!(html.starts_with("<ul>\n<li><input type=\"checkbox\" disabled"));
    assert!(html.contains("<li><input type=\"checkbox\" disabled> 待办</li>"));
    assert!(html.contains("<li><input type=\"checkbox\" disabled checked> 完成</li>"));
    assert!(
        !html.contains("type=\"checkbox\" data"),
        "不应带任何交互绑定"
    );
    assert!(
        !html.contains("<input type=\"checkbox\">"),
        "复选框一律 disabled"
    );
    // 勾选列表只是展示，不产生应用任务（渲染器不接触任务类型）
    check(
        "- [ ] 一项\n",
        "<ul>\n<li><input type=\"checkbox\" disabled> 一项</li>\n</ul>\n",
    );
}

#[test]
fn blockquote_and_code_blocks() {
    check("> 引用", "<blockquote>\n<p>引用</p>\n</blockquote>\n");
    check(
        "```\nlet a = 1 < 2 && b;\n```\n",
        "<pre><code>let a = 1 &lt; 2 &amp;&amp; b;\n</code></pre>\n",
    );
    check(
        "    indented <code>\n",
        "<pre><code>indented &lt;code&gt;\n</code></pre>\n",
    );
    // 语言标记不输出为属性（白名单只有 <pre><code>）
    check(
        "```rust\nfn main() {}\n```\n",
        "<pre><code>fn main() {}\n</code></pre>\n",
    );
}

#[test]
fn links_only_http_and_https() {
    check(
        "[示例](https://example.com/a?b=1&c=2)",
        "<p><a href=\"https://example.com/a?b=1&amp;c=2\">示例</a></p>\n",
    );
    check(
        "[大写协议](HTTP://EXAMPLE.COM)",
        "<p><a href=\"HTTP://EXAMPLE.COM\">大写协议</a></p>\n",
    );
    // 标题属性不输出
    check(
        "[x](https://example.com \"标题\")",
        "<p><a href=\"https://example.com\">x</a></p>\n",
    );
    // 其他协议与相对地址、空主机：降为纯文字
    check("[x](javascript:alert(1))", "<p>x</p>\n");
    check("[x](JavaScript:alert(1))", "<p>x</p>\n");
    check(
        "[x](data:text/html,<script>alert(1)</script>)",
        "<p>x</p>\n",
    );
    check("[x](mailto:a@b.c)", "<p>x</p>\n");
    check("[x](vbscript:msgbox(1))", "<p>x</p>\n");
    check("[x](file:///C:/Windows/win.ini)", "<p>x</p>\n");
    check("[x](/relative/path)", "<p>x</p>\n");
    check("[x](//example.com)", "<p>x</p>\n");
    check("[x](http://)", "<p>x</p>\n");
    // 强调在降级链接里保留
    check(
        "[**粗**](javascript:alert(1))",
        "<p><strong>粗</strong></p>\n",
    );
    // 自动链接
    check(
        "<https://example.com>",
        "<p><a href=\"https://example.com\">https://example.com</a></p>\n",
    );
    check("<javascript:alert(1)>", "<p>javascript:alert(1)</p>\n");
}

#[test]
fn links_allow_internal_chronote_note_scheme() {
    // 应用内部笔记链接（技术方案 §32）：前端拦截做应用内跳转，不产生网络行为。
    check(
        "[《笔记》](chronote-note://01ab)",
        "<p><a href=\"chronote-note://01ab\">《笔记》</a></p>\n",
    );
    check(
        "[《笔记》](chronote-note://01ab#h=%E4%BD%BF%E7%94%A8%E6%96%B9%E6%B3%95)",
        "<p><a href=\"chronote-note://01ab#h=%E4%BD%BF%E7%94%A8%E6%96%B9%E6%B3%95\">《笔记》</a></p>\n",
    );
    check(
        "[《笔记》](chronote-note://01ab#t=%E4%B8%80%E5%8F%A5%E5%8E%9F%E6%96%87)",
        "<p><a href=\"chronote-note://01ab#t=%E4%B8%80%E5%8F%A5%E5%8E%9F%E6%96%87\">《笔记》</a></p>\n",
    );
    // 未编码的中文锚也放行（escape_href 自动百分号编码成合法 href）
    check(
        "[《笔记》](chronote-note://01ab#h=使用方法)",
        "<p><a href=\"chronote-note://01ab#h=%E4%BD%BF%E7%94%A8%E6%96%B9%E6%B3%95\">《笔记》</a></p>\n",
    );
    // 大小写不敏感
    check(
        "[x](CHRONOTE-NOTE://01ab)",
        "<p><a href=\"CHRONOTE-NOTE://01ab\">x</a></p>\n",
    );
    // 越界余量：引号 / 尖括号 / 反引号 / 空 —— 降为纯文字
    // （含空格 / 制表符的地址 CommonMark 本就不解析为链接，输出原文）
    check(
        "[x](chronote-note://01ab a)",
        "<p>[x](chronote-note://01ab a)</p>\n",
    );
    check("[x](chronote-note://)", "<p>x</p>\n");
    check("[x](chronote-note://01ab\"onclick=\"x)", "<p>x</p>\n");
    check("[x](chronote-note://01ab<a>)", "<p>x</p>\n");
    check("[x](chronote-note://01ab`x)", "<p>x</p>\n");
    // 伪装前缀：只有恰好 chronote-note:// 才算（例如带多余路径分隔的另一个协议不算）
    check("[x](chronote-notex://01ab)", "<p>x</p>\n");
}

#[test]
fn images_output_alt_text_only() {
    check(
        "![替代文字](https://example.com/a.png)",
        "<p>替代文字</p>\n",
    );
    check(
        "前 ![*斜体* 与 `代码`](https://example.com/a.png) 后",
        "<p>前 斜体 与 代码 后</p>\n",
    );
    check("![](x.png)", "<p></p>\n");
    // 链接里包图片：链接照常（合法协议）+ 替代文字
    check(
        "[![图标](x.png)](https://example.com)",
        "<p><a href=\"https://example.com\">图标</a></p>\n",
    );
    assert!(!render("![a](x.png)").contains("<img"));
}

#[test]
fn raw_html_is_dropped_entirely() {
    // 块级原始 HTML：整体丢弃（标签与内部文字都不输出）
    check("<script>alert(1)</script>", "");
    check("<div>\n<b>not markdown</b>\n</div>\n", "");
    check("<img src=x onerror=alert(1)>", "");
    // 行内原始 HTML：标签丢弃，标签之间的 Markdown 文字保留
    check("a <span onclick=\"alert(1)\">b</span> c", "<p>a b c</p>\n");
    check("前<b>粗</b>后", "<p>前粗后</p>\n");
    // 行内原始 HTML 标签整段丢弃：既不保留 <a>，也不保留 javascript: 链接；中间的文字按普通文本留下
    let raw_link = render("<a href=\"javascript:alert(1)\">点我</a>");
    assert_eq!(raw_link, "<p>点我</p>\n");
    assert!(!raw_link.contains("href") && !raw_link.contains("javascript"));
    // 行内上下文里 <script> 标签被丢弃；中间的文字只是普通文本（不经 HTML 解析），不构成脚本
    let html = render("Hello <script>alert(1)</script> world");
    assert!(!html.contains("<script"));
    assert_eq!(html, "<p>Hello alert(1) world</p>\n");
}

#[test]
fn text_is_escaped_and_entities_are_not_markup() {
    check("1 < 2 & 3 > 2", "<p>1 &lt; 2 &amp; 3 &gt; 2</p>\n");
    // 实体按文字处理（解码后再转义），不会变成真实标签
    check("&lt;b&gt; &amp;", "<p>&lt;b&gt; &amp;</p>\n");
    let html = render("&lt;script&gt;alert(1)&lt;/script&gt;");
    assert_eq!(html, "<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>\n");
    assert!(!html.contains("<script>"));
}

#[test]
fn href_is_attribute_escaped() {
    let html = render("[click](https://example.com/\"onmouseover=\"alert(1))");
    assert!(
        html.starts_with("<p><a href=\"https://example.com/"),
        "得到：{html}"
    );
    assert!(
        !html.contains("\" onmouseover=\""),
        "属性必须被转义：{html}"
    );
    assert!(
        !html.contains("onmouseover=\"alert"),
        "不能出现可执行属性：{html}"
    );
    assert!(html.ends_with("</a></p>\n"));
}

#[test]
fn extensions_are_not_enabled() {
    // 删除线不开启：按字面文字
    check("~~删掉~~", "<p>~~删掉~~</p>\n");
    // 脚注不开启
    let fn_html = render("文字[^1]\n\n[^1]: 注");
    assert!(!fn_html.contains("footnote"));
    // 主题分隔线不在白名单内：不输出 <hr>
    check("a\n\n---\n\nb", "<p>a</p>\n<p>b</p>\n");
}

#[test]
fn gfm_tables_are_rendered() {
    // 基本结构：thead 里是带 scope 的 th，tbody 里是 td（技术方案 §26.4）。
    check(
        "| 列一 | 列二 |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n",
        "<table>\n<thead>\n<tr><th scope=\"col\">列一</th><th scope=\"col\">列二</th></tr>\n\
         </thead>\n<tbody>\n<tr><td>1</td><td>2</td></tr>\n<tr><td>3</td><td>4</td></tr>\n\
         </tbody>\n</table>\n",
    );
    // 只有表头、没有数据行
    check(
        "| a |\n| - |\n",
        "<table>\n<thead>\n<tr><th scope=\"col\">a</th></tr>\n</thead>\n<tbody>\n</tbody>\n</table>\n",
    );
    // 缺分隔行的「伪表格」不是表格：仍是普通段落
    let text = render("| a | b |\n| 1 | 2 |");
    assert!(!text.contains("<table"), "{text}");
    assert!(text.contains("| a | b |"));
}

#[test]
fn table_alignment_is_expressed_with_classes_not_inline_styles() {
    let table =
        render("| 左 | 中 | 右 | 默认 |\n| :--- | :---: | ---: | --- |\n| a | b | c | d |\n");
    assert!(
        table.contains("<th scope=\"col\" class=\"md-a-left\">左</th>"),
        "{table}"
    );
    assert!(
        table.contains("<th scope=\"col\" class=\"md-a-center\">中</th>"),
        "{table}"
    );
    assert!(
        table.contains("<th scope=\"col\" class=\"md-a-right\">右</th>"),
        "{table}"
    );
    assert!(table.contains("<th scope=\"col\">默认</th>"), "{table}");
    assert!(table.contains("<td class=\"md-a-left\">a</td>"), "{table}");
    assert!(
        table.contains("<td class=\"md-a-center\">b</td>"),
        "{table}"
    );
    assert!(table.contains("<td class=\"md-a-right\">c</td>"), "{table}");
    assert!(table.contains("<td>d</td>"), "{table}");
    assert!(!table.contains("style="), "对齐不写内联样式：{table}");
}

#[test]
fn table_cells_follow_the_inline_rules() {
    // 行内元素照常
    let table = render("| a | b |\n| --- | --- |\n| **粗** `码` | [链](https://example.com) |\n");
    assert!(
        table.contains("<td><strong>粗</strong> <code>码</code></td>"),
        "{table}"
    );
    assert!(
        table.contains("<td><a href=\"https://example.com\">链</a></td>"),
        "{table}"
    );
    // 与正文相同的降级：非法协议的链接只剩文字、图片只剩替代文字、原始 HTML 丢弃、文本转义
    let table = render(
        "| a | b | c | d |\n| - | - | - | - |\n| [x](javascript:alert(1)) | ![图](x.png) | <b onclick=\"x()\">粗</b> | 1 < 2 |\n",
    );
    assert!(table.contains("<td>x</td>"), "{table}");
    assert!(table.contains("<td>图</td>"), "{table}");
    assert!(table.contains("<td>粗</td>"), "{table}");
    assert!(table.contains("<td>1 &lt; 2</td>"), "{table}");
    assert!(
        !table.contains("href") && !table.contains("<img") && !table.contains("onclick"),
        "{table}"
    );
}

#[test]
fn table_rows_shorter_or_longer_than_the_header() {
    // 行比表头长：解析器只交出表头那么多个单元格（多出来的在语法阶段就被丢弃），渲染器不会越界。
    let table = render("| a | b |\n| :--- | :--- |\n| 1 | 2 | 3 |\n");
    assert!(
        table.contains("<tr><td class=\"md-a-left\">1</td><td class=\"md-a-left\">2</td></tr>"),
        "{table}"
    );
    assert!(!table.contains(">3<"), "{table}");
    // 行比表头短：缺的单元格由解析器补成空单元格，每行的列数与表头一致。
    let table = render("| a | b | c |\n| - | - | - |\n| 1 |\n");
    assert!(
        table.contains("<tr><td>1</td><td></td><td></td></tr>"),
        "{table}"
    );
    // 代码块里的表格写法是字面内容，不是表格。
    check(
        "```\n| a | b |\n| - | - |\n```\n",
        "<pre><code>| a | b |\n| - | - |\n</code></pre>\n",
    );
}

#[test]
fn whitelist_only_output() {
    // 综合样例：输出里只可能出现白名单标签
    let md = "# 标题\n\n段落 **粗** *斜* `码` [链](https://example.com) ![图](x.png)\n\n> 引\n\n- [x] 项\n  - 子\n\n1. 一\n\n```\ncode\n```\n\n<script>x</script>\n\n| 左 | 中 | 右 | 默认 |\n| :--- | :---: | ---: | --- |\n| **粗** | `码` | [链](https://example.com) | ![图](x.png) |";
    let html = render(md);
    let allowed = [
        "<p>",
        "</p>",
        "<h1>",
        "</h1>",
        "<h2>",
        "</h2>",
        "<h3>",
        "</h3>",
        "<ul>",
        "</ul>",
        "<ol>",
        "</ol>",
        "<li>",
        "</li>",
        "<blockquote>",
        "</blockquote>",
        "<pre>",
        "</pre>",
        "<code>",
        "</code>",
        "<em>",
        "</em>",
        "<strong>",
        "</strong>",
        "<a href=\"",
        "</a>",
        "<br>",
        "<input type=\"checkbox\" disabled>",
        "<input type=\"checkbox\" disabled checked>",
        "<table>",
        "</table>",
        "<thead>",
        "</thead>",
        "<tbody>",
        "</tbody>",
        "<tr>",
        "</tr>",
        "<th scope=\"col\">",
        "<th scope=\"col\" class=\"md-a-left\">",
        "<th scope=\"col\" class=\"md-a-center\">",
        "<th scope=\"col\" class=\"md-a-right\">",
        "</th>",
        "<td>",
        "<td class=\"md-a-left\">",
        "<td class=\"md-a-center\">",
        "<td class=\"md-a-right\">",
        "</td>",
    ];
    let mut rest = html.as_str();
    while let Some(pos) = rest.find('<') {
        rest = &rest[pos..];
        let matched = allowed.iter().find(|tag| rest.starts_with(**tag));
        assert!(
            matched.is_some(),
            "出现非白名单标签：{}",
            &rest[..rest.len().min(40)]
        );
        rest = &rest[matched.unwrap().len()..];
    }
}
