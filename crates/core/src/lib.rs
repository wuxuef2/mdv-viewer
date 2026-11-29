//! The pure-logic core of mdv. No UI or window dependencies, so unit tests drive it directly.
//!
//! Division of labour: this crate turns Markdown into blocks, HTML and patch
//! instructions; the frontend only applies them to the DOM and keeps the scroll position.

pub mod block;
pub mod code;
pub mod diff;
pub mod doc;
pub mod inbox;
pub mod patch;
pub mod plain;
pub mod quote;
pub mod watch;

pub use block::{Block, BlockKind, Child, ListItems, OutlineItem, Parsed};
pub use doc::Doc;
pub use inbox::{Entry, entries};
pub use patch::{InnerOp, Op, Patch};
