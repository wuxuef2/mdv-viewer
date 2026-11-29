//! mdv 的纯逻辑内核。没有任何 UI / 窗口依赖，可以被单元测试直接驱动。
//!
//! 分工：本 crate 负责「Markdown → 块 → HTML → 指令序列」，
//! 前端只负责「把指令贴进 DOM」和「保持滚动位置」。

pub mod block;
pub mod doc;
pub mod inbox;
pub mod patch;
pub mod quote;
pub mod watch;

pub use block::{Block, BlockKind, Child, ListItems, OutlineItem, Parsed};
pub use doc::Doc;
pub use inbox::{Entry, entries};
pub use patch::{InnerOp, Op, Patch};
