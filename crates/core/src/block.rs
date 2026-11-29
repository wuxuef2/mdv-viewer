//! 把 Markdown 切成「顶层块」，每块独立渲染成 HTML。
//!
//! 为什么要自己切块而不是 `markdown_to_html` 一把梭：
//!   1. 需要每块的源码行号（`sourcepos`）→ 引用回注要定位到行；
//!   2. 需要块级 diff → 只替换变化的 DOM 节点，滚动才不跳；
//!   3. 需要按块类型做特殊处理（mermaid、代码语言角标）；
//!   4. 需要提取大纲给侧边栏导航用。

use comrak::nodes::NodeValue;
use comrak::{parse_document, Arena, Node, Options};
use serde::Serialize;
use xxhash_rust::xxh3::xxh3_64;

/// 块类型。只关心需要特殊对待的几种，其余归 `Other`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// 一级标题（用于收件箱列表的标题）
    Heading1,
    Heading,
    Paragraph,
    /// 普通围栏代码块
    Code,
    /// ```mermaid
    Mermaid,
    Table,
    List,
    Quote,
    Rule,
    Other,
}

/// 一个已渲染的顶层块。
#[derive(Debug, Clone)]
pub struct Block {
    /// 块的 HTML（纯内容，前端负责套 `.blk` 外壳）
    pub html: String,
    /// 内容指纹，用于 diff。**不含行号**，行号变化不应触发重渲染。
    pub hash: u64,
    pub kind: BlockKind,
    /// 1-based，源码起止行。生成引用时才用，不进 HTML。
    pub line_start: u32,
    pub line_end: u32,
    /// 容器块拆出来的子项（目前只有列表）。有它才能做块内的二级 diff：
    /// agent 往列表里追加一条时，只插入一个 `<li>`，而不是整块重渲染。
    pub items: Option<ListItems>,
}

/// 容器块的一个子项。
#[derive(Debug, Clone)]
pub struct Child {
    pub hash: u64,
    pub html: String,
}

/// 列表块拆成「前缀 + 若干 <li> + 后缀」，便于按项做增量更新。
#[derive(Debug, Clone)]
pub struct ListItems {
    pub prefix: String,
    pub suffix: String,
    pub items: Vec<Child>,
}

impl ListItems {
    /// 把子项重新拼回完整 HTML（必须与拆分前逐字节相同）。
    pub fn join(&self) -> String {
        let mut s = String::with_capacity(self.prefix.len() + self.suffix.len() + 64);
        s.push_str(&self.prefix);
        for it in &self.items {
            s.push_str(&it.html);
        }
        s.push_str(&self.suffix);
        s
    }
}

/// 把列表 HTML 按顶层 `<li>` 切开。
///
/// 只在深度 0 处切分：嵌套列表的 `<li>` 在更深的层级，不会误切。
/// comrak 输出的 `<li>` 是干净的（文本内容已转义，代码块里的 `<li` 也是转义的），
/// 所以这个扫描是安全的。
pub fn split_list_items(html: &str) -> Option<ListItems> {
    let bytes = html.as_bytes();
    let first = find_byte_seq(bytes, 0, b"<li")?;

    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut last_end = 0usize;
    let mut i = first;

    while i < bytes.len() {
        if bytes[i..].starts_with(b"</li>") {
            depth -= 1;
            i += 5;
            if depth == 0 {
                // 把紧随其后的换行一起收进条目，保证 join() 能逐字节还原
                if bytes.get(i) == Some(&b'\n') {
                    i += 1;
                }
                let piece = &html[start..i];
                last_end = i;
                items.push(Child {
                    hash: xxh3_64(piece.as_bytes()),
                    html: piece.to_string(),
                });
            }
            continue;
        }
        if bytes[i..].starts_with(b"<li") && matches!(bytes.get(i + 3), Some(b'>') | Some(b' ')) {
            if depth == 0 {
                start = i;
            }
            depth += 1;
            i += 3;
            continue;
        }
        i += 1;
    }

    if items.is_empty() || depth != 0 {
        return None;
    }

    Some(ListItems {
        prefix: html[..first].to_string(),
        suffix: html[last_end..].to_string(),
        items,
    })
}

fn find_byte_seq(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from >= hay.len() {
        return None;
    }
    (from..hay.len()).find(|&i| hay[i..].starts_with(needle))
}

/// 侧边栏导航的一项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutlineItem {
    /// 标题级别 1..6
    pub level: u8,
    pub text: String,
    /// 源码行号
    pub line: u32,
    /// 对应的块下标（前端据此滚动）
    pub block: usize,
}

/// 一次解析的完整结果。
#[derive(Debug, Clone)]
pub struct Parsed {
    pub blocks: Vec<Block>,
    /// 第一个一级标题的文字，用作标题
    pub title: Option<String>,
    /// 源码末尾没有换行 → 认为 agent 还在写，最后一块标记为「草稿」
    pub tail_draft: bool,
    /// 标题大纲，按文档顺序
    pub outline: Vec<OutlineItem>,
}

/// comrak 解析选项。GFM 全开 + 针对中文报告的几项关键开关。
pub fn options() -> Options<'static> {
    let mut o = Options::default();

    // 技术报告里最常用的一批 GFM 扩展
    o.extension.table = true;
    o.extension.tasklist = true;
    o.extension.strikethrough = true;
    o.extension.autolink = true;
    o.extension.footnotes = true;
    o.extension.description_lists = true;
    o.extension.alerts = true; // GitHub 风格 > [!NOTE]
    o.extension.math_dollars = true; // $x$ / $$x$$
    o.extension.math_code = true; // `$x$`

    // 中文排版关键项：不做 CJK 友好强调处理的话，
    // 「中文**加粗**中文」这类写法在某些版本上会被吃掉边界。
    o.extension.cjk_friendly_emphasis = true;

    // 不要 smart（把 -- 变成破折号、引号变弯引号），会破坏报告里的命令行文本
    o.parse.smart = false;

    o
}

/// 解析整篇 Markdown，切成顶层块。
pub fn parse(src: &str) -> Parsed {
    let opts = options();
    let arena = Arena::new();
    let root = parse_document(&arena, src, &opts);

    let mut blocks: Vec<Block> = Vec::new();
    let mut title: Option<String> = None;
    let mut outline: Vec<OutlineItem> = Vec::new();

    for (index, node) in root.children().enumerate() {
        let (line_start, line_end, kind, heading_level) = {
            let data = node.data();
            let level = match &data.value {
                NodeValue::Heading(h) => Some(h.level),
                _ => None,
            };
            (
                data.sourcepos.start.line as u32,
                data.sourcepos.end.line as u32,
                kind_of(&data.value),
                level,
            )
        };

        if let Some(level) = heading_level {
            let text = text_of(node).trim().to_string();
            if !text.is_empty() {
                if level == 1 && title.is_none() {
                    title = Some(text.clone());
                }
                outline.push(OutlineItem {
                    level,
                    text,
                    line: line_start,
                    block: index,
                });
            }
        }

        let inner = render_node(node, &opts);
        // 指纹只针对**内容**：行号是位置信息，不能进哈希，
        // 否则删掉一段就会让后面所有块的哈希失效、整篇重渲染。
        let hash = xxh3_64(inner.as_bytes());

        blocks.push(Block {
            items: if kind == BlockKind::List {
                split_list_items(&inner)
            } else {
                None
            },
            html: inner,
            hash,
            kind,
            line_start,
            line_end,
        });
    }

    Parsed {
        blocks,
        title,
        tail_draft: !src.is_empty() && !src.ends_with('\n'),
        outline,
    }
}

/// 渲染单个节点为 HTML。
///
/// 关键点：`format_document_with_formatter` 的遍历器会把**传入的根节点本身**
/// 交给 formatter，所以可以直接把任意顶层子节点当根渲染，
/// 既不用重新解析，也不会丢掉文档级的引用/脚注定义。
fn render_node<'a>(node: Node<'a>, opts: &Options<'static>) -> String {
    let mut out = String::new();
    let plugins = comrak::options::Plugins::default();
    match comrak::html::format_document_with_formatter(
        node,
        opts,
        &mut out,
        &plugins,
        comrak::html::format_node_default,
        (),
    ) {
        Ok(()) => out,
        Err(_) => String::from("<p class=\"mdv-error\">（此块渲染失败）</p>"),
    }
}

fn kind_of(v: &NodeValue) -> BlockKind {
    match v {
        NodeValue::Heading(h) => {
            if h.level == 1 {
                BlockKind::Heading1
            } else {
                BlockKind::Heading
            }
        }
        NodeValue::Paragraph => BlockKind::Paragraph,
        NodeValue::CodeBlock(cb) => {
            let info = cb.info.trim();
            let lang = info.split_whitespace().next().unwrap_or("");
            if lang.eq_ignore_ascii_case("mermaid") {
                BlockKind::Mermaid
            } else {
                BlockKind::Code
            }
        }
        NodeValue::Table(_) => BlockKind::Table,
        NodeValue::List(_) => BlockKind::List,
        NodeValue::BlockQuote => BlockKind::Quote,
        NodeValue::ThematicBreak(_) => BlockKind::Rule,
        _ => BlockKind::Other,
    }
}

/// 收集一个节点子树里的纯文本（用于取标题和大纲）。
fn text_of(node: Node<'_>) -> String {
    let mut s = String::new();
    for n in node.descendants() {
        match &n.data().value {
            NodeValue::Text(t) => s.push_str(t),
            NodeValue::Code(c) => s.push_str(&c.literal),
            NodeValue::LineBreak | NodeValue::SoftBreak => s.push(' '),
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_top_level_blocks() {
        let src = "# 标题\n\n第一段\n\n- a\n- b\n\n```rust\nfn main(){}\n```\n";
        let p = parse(src);
        assert_eq!(p.blocks.len(), 4, "标题/段落/列表/代码 共 4 块");
        assert_eq!(p.blocks[0].kind, BlockKind::Heading1);
        assert_eq!(p.blocks[3].kind, BlockKind::Code);
        assert_eq!(p.title.as_deref(), Some("标题"));
        assert!(!p.tail_draft);
    }

    #[test]
    fn block_line_numbers_point_at_source() {
        let src = "# 标题\n\n第一段\n\n```rust\nfn main(){}\n```\n";
        let p = parse(src);
        assert_eq!(p.blocks[0].line_start, 1);
        assert_eq!(p.blocks[2].line_start, 5, "代码块从第 5 行开始");
        assert_eq!(p.blocks[2].line_end, 7);
    }

    #[test]
    fn detects_mermaid() {
        let src = "```mermaid\ngraph TD;\nA-->B;\n```\n";
        let p = parse(src);
        assert_eq!(p.blocks[0].kind, BlockKind::Mermaid);
    }

    #[test]
    fn tail_draft_when_no_trailing_newline() {
        let p = parse("正在写入的一行");
        assert!(p.tail_draft);
        let p = parse("已经写完的一行\n");
        assert!(!p.tail_draft);
    }

    #[test]
    fn gfm_table_and_tasklist_render() {
        let src = "| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] 已完成\n- [ ] 未完成\n";
        let p = parse(src);
        assert_eq!(p.blocks[0].kind, BlockKind::Table);
        assert!(p.blocks[0].html.contains("<table>"));
        assert!(p.blocks[1].html.contains("type=\"checkbox\""));
    }

    #[test]
    fn cjk_emphasis_survives() {
        let p = parse("这是**加粗**的中文\n");
        assert!(p.blocks[0].html.contains("<strong>加粗</strong>"));
    }

    #[test]
    fn hashes_are_stable_for_identical_content() {
        let a = parse("- x\n- y\n");
        let b = parse("- x\n- y\n");
        assert_eq!(a.blocks[0].hash, b.blocks[0].hash);
    }

    #[test]
    fn outline_records_levels_text_and_block_index() {
        let src = "# 一\n\n正文\n\n## 一节\n\n### 小节\n\n## 二节\n";
        let p = parse(src);
        assert_eq!(p.outline.len(), 4);
        assert_eq!(p.outline[0].level, 1);
        assert_eq!(p.outline[0].text, "一");
        assert_eq!(p.outline[0].block, 0);
        assert_eq!(p.outline[1].level, 2);
        assert_eq!(p.outline[1].text, "一节");
        assert_eq!(p.outline[1].block, 2, "正文是一块，所以一节在第 3 块");
        assert_eq!(p.outline[2].level, 3);
        assert_eq!(p.outline[3].text, "二节");
    }

    #[test]
    fn outline_keeps_inline_markup_out_of_the_label() {
        let p = parse("## 用 `comrak` 解析 **AST**\n");
        assert_eq!(p.outline[0].text, "用 comrak 解析 AST");
    }

    #[test]
    fn document_without_headings_has_empty_outline() {
        let p = parse("就是一段话，没有标题。\n");
        assert!(p.outline.is_empty());
    }

    #[test]
    fn list_items_split_and_rejoin_exactly() {
        let p = parse("- a\n\n- b\n\n- c\n");
        let items = p.blocks[0].items.as_ref().expect("列表块应可拆分");
        assert_eq!(items.items.len(), 3);
        assert_eq!(items.join(), p.blocks[0].html, "拆了必须能原样拼回去");
    }

    #[test]
    fn nested_lists_stay_inside_one_item() {
        let p = parse("- 外层\n  - 内层 a\n  - 内层 b\n");
        let items = p.blocks[0].items.as_ref().unwrap();
        assert_eq!(items.items.len(), 1, "嵌套列表属于外层那一个 <li>");
        assert_eq!(items.join(), p.blocks[0].html);
    }

    #[test]
    fn ordered_list_split_preserves_attributes() {
        let p = parse("3. a\n4. b\n");
        let items = p.blocks[0].items.as_ref().unwrap();
        assert_eq!(items.items.len(), 2);
        assert!(items.prefix.contains("<ol"), "前缀应保留有序列表的 start");
        assert_eq!(items.join(), p.blocks[0].html);
    }

    #[test]
    fn non_list_blocks_have_no_items() {
        let p = parse("# 标题\n\n段落\n");
        assert!(p.blocks[0].items.is_none());
        assert!(p.blocks[1].items.is_none());
    }
}
