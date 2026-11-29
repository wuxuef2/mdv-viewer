//! 块级 diff：把「旧块序列 → 新块序列」编译成前端可顺序执行的指令。
//!
//! 指令是**游标式**的：前端维护一个游标，`keep` 推进、`del` 删除、`ins` 插入，
//! 三条指令就足以表达任意变化，前端实现只需十几行。
//!
//! `inner` 是第二级：列表块内部按 `<li>` 做增量更新。
//! 没有它的话，agent 往列表里追加一条就要重渲染整个列表 —— 大列表上既费又丢选区。

use crate::block::{Block, Child, ListItems, OutlineItem};
use serde::Serialize;
use similar::{capture_diff_slices, Algorithm, DiffOp};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Op {
    /// 跳过 n 个未变化的块
    Keep { n: usize },
    /// 删除当前游标处的 n 个块
    Del { n: usize },
    /// 在游标处插入这些块的 HTML
    Ins { blocks: Vec<String> },
    /// 在游标处**块内部**做增量更新，不推进游标
    Inner { ops: Vec<InnerOp> },
}

/// 容器块内部的指令，游标语义与块级一致。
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
    /// 末尾是否处于「正在写入」状态
    pub tail_draft: bool,
    /// 应用完这些指令后应有的块数量。前端据此自检，不一致就请求整篇重载。
    pub total: usize,
    /// 大纲变了才带上（流式写入时标题经常变化，但每次重发全部大纲就太浪费）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<OutlineItem>>,
}

/// 计算把 `old` 变成 `new` 所需的指令序列。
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
                // 一对一的容器块替换 → 退化成块内增量更新
                if old_len == 1 && new_len == 1 {
                    if let Some(inner) = try_inner_diff(&old[old_index], &new[new_index]) {
                        ops.push(Op::Inner { ops: inner });
                        continue;
                    }
                }
                ops.push(Op::Del { n: old_len });
                // 删除后游标停在原处，紧接着插入即为「原位置替换」
                ops.push(Op::Ins {
                    blocks: collect(new, new_index, new_len),
                });
            }
        }
    }

    ops
}

/// 两个块都是同构列表时，只在块内做 diff。
fn try_inner_diff(old: &Block, new: &Block) -> Option<Vec<InnerOp>> {
    let (a, b) = (old.items.as_ref()?, new.items.as_ref()?);
    // 结构变了（<ul> 变 <ol>、start 变了）就只能整块换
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

/// 应用指令序列（测试用：验证 diff 的正确性，前端的实现必须与之等价）。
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
                    .expect("inner 指令只能作用于可拆分的列表块");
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

    /// 核心不变量：对任意两篇文档，diff + apply 必须得到新文档。
    fn check(old_src: &str, new_src: &str) {
        let old = parse(old_src).blocks;
        let new = parse(new_src).blocks;
        let ops = diff(&old, &new);
        let got = apply_html(&old, &ops);
        assert_eq!(got, htmls(&new), "diff 应用后应与新文档一致");
    }

    #[test]
    fn append_one_block() {
        check("# a\n", "# a\n\n新的一段\n");
    }

    #[test]
    fn append_incremental_lines() {
        // 模拟 agent 逐行追加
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

    /// 关键不变量：删掉上面的一块，**下面的一块必须原封不动**。
    /// 行号变了但内容没变，就不该重渲染 —— 否则滚动锚定无从谈起。
    #[test]
    fn deleting_a_block_above_does_not_touch_blocks_below() {
        let old = parse("# a\n\nB\n\nC\n").blocks;
        let new = parse("# a\n\nC\n").blocks;

        assert_eq!(new[1].line_start, 3, "C 的位置确实变了");
        assert_eq!(old[2].line_start, 5);

        assert_eq!(
            diff(&old, &new),
            vec![Op::Keep { n: 1 }, Op::Del { n: 1 }, Op::Keep { n: 1 }],
            "只有中间那块被删，首尾两块都应 keep"
        );
    }

    /// 同上：改上面一块，下面一块只应该是 keep。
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

    /// 流式场景：上面正在改、下面正在追加，仍然只产生局部指令。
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

    /// 二级 diff：往松散列表追加一条，应当只在块内插入一个 <li>。
    #[test]
    fn appending_to_a_list_is_an_inner_update() {
        let old = parse("- a\n\n- b\n").blocks;
        let new = parse("- a\n\n- b\n\n- c\n").blocks;

        assert_eq!(old.len(), 1, "松散列表是一个块");
        assert!(old[0].items.is_some());

        let ops = diff(&old, &new);
        assert_eq!(
            ops,
            vec![Op::Inner {
                ops: vec![InnerOp::Keep { n: 2 }, InnerOp::Ins { items: vec![new[0].items.as_ref().unwrap().items[2].html.clone()] }]
            }],
            "只应追加一个 <li>，而不是整块替换"
        );
        assert_eq!(apply_html(&old, &ops), htmls(&new));
    }

    /// 改列表中间一条，前后两项都应保持原样。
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

    /// 结构变化（无序变有序）时不能走二级 diff，必须整块换。
    #[test]
    fn structure_change_falls_back_to_block_replace() {
        let old = parse("- a\n- b\n").blocks;
        let new = parse("1. a\n2. b\n").blocks;
        let ops = diff(&old, &new);
        assert!(
            ops.iter().any(|o| matches!(o, Op::Ins { .. })),
            "结构变了就应该整块替换"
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
