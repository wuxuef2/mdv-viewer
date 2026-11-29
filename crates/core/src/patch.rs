//! Block-level diff: compile "old blocks -> new blocks" into instructions the frontend can apply in order.
//!
//! Instructions are **cursor-based**: the frontend keeps a cursor; `keep` advances it, `del` deletes,
//! `ins` inserts. Three instructions express any change, and the frontend needs about fifteen lines.
//!
//! `inner` is the second level: incremental updates inside a list, item by item.
//! Without it, appending a bullet re-renders the whole list: costly, and it drops any selection.

use crate::block::{Block, Child, ListItems, OutlineItem};
use serde::Serialize;
use similar::{capture_diff_slices, Algorithm, DiffOp};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Op {
    /// Skip n unchanged blocks
    Keep { n: usize },
    /// Delete n blocks at the cursor
    Del { n: usize },
    /// Insert these blocks' HTML at the cursor
    Ins { blocks: Vec<String> },
    /// Update **inside** the block at the cursor; the cursor does not advance
    Inner { ops: Vec<InnerOp> },
}

/// Instructions for inside a container block; same cursor semantics as block level.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum InnerOp {
    Keep { n: usize },
    Del { n: usize },
    Ins { items: Vec<String> },
}

#[derive(Debug, Clone, Serialize)]
pub struct Patch {
    pub rev: u64,
    pub ops: Vec<Op>,
    /// Whether the tail of the document is still being written
    pub tail_draft: bool,
    /// Block count expected after applying. The frontend checks it and asks for a reload on mismatch.
    pub total: usize,
    /// Only present when the outline changed (headings move during streaming; resending all is wasteful)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<OutlineItem>>,
}

/// Compute the instructions that turn `old` into `new`.
pub fn diff(old: &[Block], new: &[Block]) -> Vec<Op> {
    let a: Vec<u64> = old.iter().map(|b| b.hash).collect();
    let b: Vec<u64> = new.iter().map(|b| b.hash).collect();

    let mut ops: Vec<Op> = Vec::new();

    for op in capture_diff_slices(Algorithm::Myers, &a, &b) {
        match op {
            DiffOp::Equal { len, .. } => push_keep(&mut ops, len),
            DiffOp::Delete { old_len, .. } => ops.push(Op::Del { n: old_len }),
            DiffOp::Insert {
                new_index, new_len, ..
            } => ops.push(Op::Ins {
                blocks: collect(new, new_index, new_len),
            }),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                // One-to-one container replacement: degrade into an in-block update
                if old_len == 1 && new_len == 1 {
                    if let Some(inner) = try_inner_diff(&old[old_index], &new[new_index]) {
                        ops.push(Op::Inner { ops: inner });
                        continue;
                    }
                }
                ops.push(Op::Del { n: old_len });
                // After deleting, the cursor stays put, so inserting right away replaces in place
                ops.push(Op::Ins {
                    blocks: collect(new, new_index, new_len),
                });
            }
        }
    }

    ops
}

/// When both blocks are structurally identical lists, diff inside the block only.
fn try_inner_diff(old: &Block, new: &Block) -> Option<Vec<InnerOp>> {
    let (a, b) = (old.items.as_ref()?, new.items.as_ref()?);
    // Structure changed (ul -> ol, start differs): a whole-block replace is the only option
    if a.prefix != b.prefix || a.suffix != b.suffix {
        return None;
    }
    Some(diff_items(a, b))
}

fn diff_items(a: &ListItems, b: &ListItems) -> Vec<InnerOp> {
    let ha: Vec<u64> = a.items.iter().map(|c| c.hash).collect();
    let hb: Vec<u64> = b.items.iter().map(|c| c.hash).collect();

    let mut ops: Vec<InnerOp> = Vec::new();

    for op in capture_diff_slices(Algorithm::Myers, &ha, &hb) {
        match op {
            DiffOp::Equal { len, .. } => push_inner_keep(&mut ops, len),
            DiffOp::Delete { old_len, .. } => ops.push(InnerOp::Del { n: old_len }),
            DiffOp::Insert {
                new_index, new_len, ..
            } => ops.push(InnerOp::Ins {
                items: collect_items(b, new_index, new_len),
            }),
            DiffOp::Replace {
                old_len,
                new_index,
                new_len,
                ..
            } => {
                ops.push(InnerOp::Del { n: old_len });
                ops.push(InnerOp::Ins {
                    items: collect_items(b, new_index, new_len),
                });
            }
        }
    }

    ops
}

fn collect(new: &[Block], start: usize, len: usize) -> Vec<String> {
    new.get(start..start + len)
        .map(|s| s.iter().map(|b| b.html.clone()).collect())
        .unwrap_or_default()
}

fn collect_items(list: &ListItems, start: usize, len: usize) -> Vec<String> {
    list.items
        .get(start..start + len)
        .map(|s| s.iter().map(|c| c.html.clone()).collect())
        .unwrap_or_default()
}

fn push_keep(ops: &mut Vec<Op>, n: usize) {
    if n == 0 {
        return;
    }
    match ops.last_mut() {
        Some(Op::Keep { n: last }) => *last += n,
        _ => ops.push(Op::Keep { n }),
    }
}

fn push_inner_keep(ops: &mut Vec<InnerOp>, n: usize) {
    if n == 0 {
        return;
    }
    match ops.last_mut() {
        Some(InnerOp::Keep { n: last }) => *last += n,
        _ => ops.push(InnerOp::Keep { n }),
    }
}

/// Apply instructions (test helper: proves the diff is right; the frontend must be equivalent).
pub fn apply_html(old: &[Block], ops: &[Op]) -> Vec<String> {
    let mut cur: Vec<String> = old.iter().map(|b| b.html.clone()).collect();
    let mut cursor = 0usize;

    for op in ops {
        match op {
            Op::Keep { n } => cursor += n,
            Op::Del { n } => {
                let end = (cursor + n).min(cur.len());
                cur.drain(cursor..end);
            }
            Op::Ins { blocks } => {
                for (i, h) in blocks.iter().enumerate() {
                    cur.insert(cursor + i, h.clone());
                }
                cursor += blocks.len();
            }
            Op::Inner { ops: inner } => {
                let mut list = crate::block::split_list_items(&cur[cursor])
                    .expect("an inner instruction only applies to a splittable list block");
                let mut c = 0usize;
                for io in inner {
                    match io {
                        InnerOp::Keep { n } => c += n,
                        InnerOp::Del { n } => {
                            let end = (c + n).min(list.items.len());
                            list.items.drain(c..end);
                        }
                        InnerOp::Ins { items } => {
                            for (i, h) in items.iter().enumerate() {
                                list.items.insert(
                                    c + i,
                                    Child {
                                        hash: 0,
                                        html: h.clone(),
                                    },
                                );
                            }
                            c += items.len();
                        }
                    }
                }
                cur[cursor] = list.join();
            }
        }
    }

    cur
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::parse;

    fn htmls(blocks: &[Block]) -> Vec<String> {
        blocks.iter().map(|b| b.html.clone()).collect()
    }

    /// Core invariant: for any two documents, diff + apply must yield the new one.
    fn check(old_src: &str, new_src: &str) {
        let old = parse(old_src).blocks;
        let new = parse(new_src).blocks;
        let ops = diff(&old, &new);
        let got = apply_html(&old, &ops);
        assert_eq!(got, htmls(&new), "applying the diff must reproduce the new document");
    }

    #[test]
    fn append_one_block() {
        check("# a\n", "# a\n\n新的一段\n");
    }

    #[test]
    fn append_incremental_lines() {
        // Simulate an agent appending line by line
        let mut src = String::from("# 报告\n");
        for i in 0..30 {
            src.push_str(&format!("\n- 第 {i} 条\n"));
            check("# 报告\n", &src);
        }
    }

    #[test]
    fn modify_middle_block() {
        check("# a\n\nB\n\nC\n", "# a\n\nB 改过了\n\nC\n");
    }

    #[test]
    fn delete_block() {
        check("# a\n\nB\n\nC\n", "# a\n\nC\n");
    }

    #[test]
    fn replace_whole_document() {
        check("# 旧\n\n旧内容\n", "# 新\n\n新内容\n\n还有一段\n");
    }

    #[test]
    fn identical_yields_single_keep() {
        let old = parse("# a\n\nb\n").blocks;
        let ops = diff(&old, &old);
        assert_eq!(ops, vec![Op::Keep { n: 2 }]);
        let got = apply_html(&old, &ops);
        assert_eq!(got, htmls(&old));
    }

    /// Key invariant: deleting a block above must leave the blocks below **untouched**.
    /// Their line numbers move but their content does not, so they must not re-render; otherwise
    #[test]
    fn deleting_a_block_above_does_not_touch_blocks_below() {
        let old = parse("# a\n\nB\n\nC\n").blocks;
        let new = parse("# a\n\nC\n").blocks;

        assert_eq!(new[1].line_start, 3, "C 的位置确实变了");
        assert_eq!(old[2].line_start, 5);

        assert_eq!(
            diff(&old, &new),
            vec![Op::Keep { n: 1 }, Op::Del { n: 1 }, Op::Keep { n: 1 }],
            "only the middle block is deleted; first and last must stay"
        );
    }

    /// Same as above for an edit: the block below should only be `keep`.
    #[test]
    fn editing_a_block_above_does_not_touch_blocks_below() {
        let old = parse("# a\n\nB\n\nC\n").blocks;
        let new = parse("# a\n\nB 改了\n\nC\n").blocks;

        assert_eq!(
            diff(&old, &new),
            vec![
                Op::Keep { n: 1 },
                Op::Del { n: 1 },
                Op::Ins {
                    blocks: vec![new[1].html.clone()]
                },
                Op::Keep { n: 1 },
            ]
        );
    }

    /// Streaming: editing above while appending below should still yield local instructions only.
    #[test]
    fn streaming_edit_above_and_append_below() {
        let old = parse("# 报告\n\n已完成的部分\n").blocks;
        let new = parse("# 报告\n\n已完成的部分，又补了一句\n\n- 新条目 1\n- 新条目 2\n").blocks;
        let ops = diff(&old, &new);
        let got = apply_html(&old, &ops);
        assert_eq!(got, htmls(&new));
        assert!(
            ops.iter().any(|o| matches!(o, Op::Keep { .. })),
            "顶部标题应被 keep"
        );
    }

    /// Second-level diff: appending to a loose list should insert one <li> inside the block.
    #[test]
    fn appending_to_a_list_is_an_inner_update() {
        let old = parse("- a\n\n- b\n").blocks;
        let new = parse("- a\n\n- b\n\n- c\n").blocks;

        assert_eq!(old.len(), 1, "a loose list is a single block");
        assert!(old[0].items.is_some());

        let ops = diff(&old, &new);
        assert_eq!(
            ops,
            vec![Op::Inner {
                ops: vec![InnerOp::Keep { n: 2 }, InnerOp::Ins { items: vec![new[0].items.as_ref().unwrap().items[2].html.clone()] }]
            }],
            "only one <li> should be appended, not a whole-block replace"
        );
        assert_eq!(apply_html(&old, &ops), htmls(&new));
    }

    /// Editing one item in the middle must leave its neighbours alone.
    #[test]
    fn editing_one_item_keeps_the_others() {
        let old = parse("- a\n- b\n- c\n").blocks;
        let new = parse("- a\n- B 改了\n- c\n").blocks;

        let ops = diff(&old, &new);
        assert!(matches!(ops[0], Op::Inner { .. }));
        match &ops[0] {
            Op::Inner { ops } => {
                assert_eq!(ops[0], InnerOp::Keep { n: 1 });
            }
            _ => unreachable!(),
        }
        assert_eq!(apply_html(&old, &ops), htmls(&new));
    }

    /// A structural change (bullet -> ordered) cannot use the second-level diff; replace the block.
    #[test]
    fn structure_change_falls_back_to_block_replace() {
        let old = parse("- a\n- b\n").blocks;
        let new = parse("1. a\n2. b\n").blocks;
        let ops = diff(&old, &new);
        assert!(
            ops.iter().any(|o| matches!(o, Op::Ins { .. })),
            "a structural change must fall back to a block replace"
        );
        assert_eq!(apply_html(&old, &ops), htmls(&new));
    }

    #[test]
    fn nested_list_streaming_is_consistent() {
        check(
            "- 外层\n  - 内层 a\n  - 内层 b\n",
            "- 外层\n  - 内层 a\n  - 内层 b\n  - 内层 c\n",
        );
    }

    #[test]
    fn ops_serialize_to_expected_shape() {
        let json = serde_json::to_string(&Op::Keep { n: 2 }).unwrap();
        assert_eq!(json, r#"{"op":"keep","n":2}"#);
        let json = serde_json::to_string(&Op::Del { n: 1 }).unwrap();
        assert_eq!(json, r#"{"op":"del","n":1}"#);

        let json = serde_json::to_string(&Op::Ins {
            blocks: vec!["<p>x</p>".into()],
        })
        .unwrap();
        assert_eq!(json, r#"{"op":"ins","blocks":["<p>x</p>"]}"#);

        let json = serde_json::to_string(&Op::Inner {
            ops: vec![InnerOp::Keep { n: 1 }, InnerOp::Ins {
                items: vec!["<li>c</li>\n".into()],
            }],
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"op":"inner","ops":[{"op":"keep","n":1},{"op":"ins","items":["<li>c</li>\n"]}]}"#
        );
    }
}
