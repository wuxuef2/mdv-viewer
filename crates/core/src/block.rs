//! Split Markdown into top-level blocks and render each one to HTML independently.
//!
//! Why split by hand instead of calling `markdown_to_html` once:
//!   1. we need each block's source lines (`sourcepos`) to cite them precisely;
//!   2. we need block diffs, so only changed nodes are replaced and the scroll stays put;
//!   3. some kinds need special handling (mermaid, the language badge on code);
//!   4. we need an outline for the sidebar.

use comrak::nodes::NodeValue;
use comrak::{parse_document, Arena, Node, Options};
use serde::Serialize;
use xxhash_rust::xxh3::xxh3_64;

/// What kind of block this is. Only kinds needing special treatment are listed; the rest are `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// A level-1 heading (used as the title in the inbox)
    Heading1,
    Heading,
    Paragraph,
    /// A plain fenced code block
    Code,
    /// ```mermaid
    Mermaid,
    Table,
    List,
    Quote,
    Rule,
    Other,
}

/// A rendered top-level block.
#[derive(Debug, Clone)]
pub struct Block {
    /// The block's HTML (content only; the frontend wraps it in a `.blk` shell)
    pub html: String,
    /// Content fingerprint for the diff. **Line numbers excluded**: shifting them must not cause a re-render.
    pub hash: u64,
    pub kind: BlockKind,
    /// 1-based source line range. Used only when building a quote, never part of the HTML.
    pub line_start: u32,
    pub line_end: u32,
    /// Child items of a container block (lists only for now). These enable the second-level diff:
    /// appending a bullet inserts one `<li>` instead of re-rendering the whole list.
    pub items: Option<ListItems>,
}

/// One child item of a container block.
#[derive(Debug, Clone)]
pub struct Child {
    pub hash: u64,
    pub html: String,
}

/// A list block split into prefix + items + suffix, so items can be updated incrementally.
#[derive(Debug, Clone)]
pub struct ListItems {
    pub prefix: String,
    pub suffix: String,
    pub items: Vec<Child>,
}

impl ListItems {
    /// Reassemble the full HTML. Must be byte-identical to what was split.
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

/// Split list HTML at top-level `<li>` boundaries.
///
/// Only splits at depth 0: nested `<li>` elements live deeper and are left alone.
/// comrak emits clean `<li>` tags (text is escaped, and so is `<li` inside code blocks),
/// which makes this scan safe.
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
            // A stray close tag means the markup is not what this scan assumes (comrak
            // never emits one). Give up on the block instead of underflowing the depth
            // counter -- a whole-block replace is the correct fallback.
            depth = depth.checked_sub(1)?;
            i += 5;
            if depth == 0 {
                // Swallow the following newline so join() reproduces the original bytes.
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

/// One entry in the sidebar outline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutlineItem {
    /// Heading level, 1..6
    pub level: u8,
    pub text: String,
    /// Source line number
    pub line: u32,
    /// Index of the matching block (the frontend scrolls to it)
    pub block: usize,
}

/// Everything one parse produces.
#[derive(Debug, Clone)]
pub struct Parsed {
    pub blocks: Vec<Block>,
    /// Text of the first level-1 heading, used as the document title
    pub title: Option<String>,
    /// No trailing newline means the agent is still writing, so the last block is a draft
    pub tail_draft: bool,
    /// Heading outline, in document order
    pub outline: Vec<OutlineItem>,
}

/// comrak options: all of GFM, plus a few switches that matter for Chinese reports.
pub fn options() -> Options<'static> {
    let mut o = Options::default();

    // The GFM extensions technical reports actually use
    o.extension.table = true;
    o.extension.tasklist = true;
    o.extension.strikethrough = true;
    o.extension.autolink = true;
    o.extension.footnotes = true;
    o.extension.description_lists = true;
    o.extension.alerts = true; // GitHub-style > [!NOTE]
    o.extension.math_dollars = true; // $x$ / $$x$$
    o.extension.math_code = true; // `$x$`

    // Critical for Chinese typography: without CJK-friendly emphasis handling,
    // text like CJK**bold**CJK loses its emphasis boundary in some versions.
    o.extension.cjk_friendly_emphasis = true;

    // No smart punctuation (-- to em dash, straight to curly quotes): it corrupts command lines.
    o.parse.smart = false;

    o
}

/// Parse a whole Markdown document into top-level blocks.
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
        // The fingerprint covers **content only**. Line numbers are positional metadata and must not
        // enter the hash, or deleting one section invalidates every block below and re-renders everything.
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

/// Render a single node to HTML.
///
/// The trick: the walker inside `format_document_with_formatter` hands the **root you passed**
/// to the formatter, so any top-level child can serve as a root directly:
/// no re-parsing, and document-level link or footnote definitions stay resolvable.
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
        Err(_) => String::from("<p class=\"mdv-error\"></p>"),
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

/// Collect plain text from a subtree (used for the title and the outline).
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
        assert_eq!(p.blocks.len(), 4, "heading / paragraph / list / code = 4 blocks");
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
        assert_eq!(p.blocks[2].line_start, 5, "the code block starts on line 5");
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
        assert_eq!(p.outline[1].block, 2, "the body is one block, so section one is block 3");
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
        let items = p.blocks[0].items.as_ref().expect("a list block should be splittable");
        assert_eq!(items.items.len(), 3);
        assert_eq!(items.join(), p.blocks[0].html, "splitting must round-trip exactly");
    }

    #[test]
    fn nested_lists_stay_inside_one_item() {
        let p = parse("- 外层\n  - 内层 a\n  - 内层 b\n");
        let items = p.blocks[0].items.as_ref().unwrap();
        assert_eq!(items.items.len(), 1, "a nested list belongs to the outer <li>");
        assert_eq!(items.join(), p.blocks[0].html);
    }

    #[test]
    fn ordered_list_split_preserves_attributes() {
        let p = parse("3. a\n4. b\n");
        let items = p.blocks[0].items.as_ref().unwrap();
        assert_eq!(items.items.len(), 2);
        assert!(items.prefix.contains("<ol"), "the prefix must keep the ordered-list start");
        assert_eq!(items.join(), p.blocks[0].html);
    }

    #[test]
    fn non_list_blocks_have_no_items() {
        let p = parse("# 标题\n\n段落\n");
        assert!(p.blocks[0].items.is_none());
        assert!(p.blocks[1].items.is_none());
    }
}
