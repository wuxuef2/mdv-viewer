//! Plain-text rendering: logs, `.txt`, `.jsonl`, anything that is not Markdown.
//!
//! A log is not a document. Markdown would merge the soft line breaks, eat the
//! indentation of a stack trace, and turn a line that happens to start with
//! `1.` into a list. So logs get their own renderer: one block per N lines, each
//! line kept verbatim, with a level tint and a line number you can click.
//!
//! Blocks are what make this work at scale: a 200k-line log becomes 1000 blocks,
//! which the existing incremental patch and scroll anchoring handle exactly like
//! a Markdown report. Line numbers are the reference: `@path:41` pasted back into
//! a prompt means the same thing here as it does in a diff.

use crate::block::{Block, BlockKind, OutlineItem};
use std::path::Path;
use xxhash_rust::xxh3::xxh3_64;

/// Lines per block. Small enough that a patch stays cheap, large enough that a
/// long log does not become thousands of DOM nodes to diff.
pub const LINES_PER_BLOCK: usize = 120;

/// How many error lines the outline will carry. Beyond this the outline stops
/// being navigation and becomes a second copy of the log.
const MAX_OUTLINE_ERRORS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
    Plain,
}

impl Level {
    /// Classify by the usual log level words. Deliberately loose: agents emit
    /// `ERROR`, `error:`, `[error]`, `level=error`, and all of them should tint.
    pub fn of(line: &str) -> Level {
        let lower = line.to_ascii_lowercase();
        if has_word(&lower, "error") || has_word(&lower, "fatal") || has_word(&lower, "panic")
            || has_word(&lower, "fail")
        {
            Level::Error
        } else if has_word(&lower, "warn") {
            Level::Warn
        } else if has_word(&lower, "info") || has_word(&lower, "debug") || has_word(&lower, "trace") {
            Level::Info
        } else {
            Level::Plain
        }
    }

    fn class(self) -> &'static str {
        match self {
            Level::Error => "plog-err",
            Level::Warn => "plog-warn",
            Level::Info => "plog-info",
            Level::Plain => "plog-plain",
        }
    }
}

/// True when the word appears as a word, not inside another one (`terror` must
/// not count as `error`).
fn has_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(pos) = haystack[from..].find(needle) {
        let start = from + pos;
        let end = start + needle.len();
        let before_ok = start == 0 || !is_word_byte(bytes[start - 1]);
        let after_ok = end >= bytes.len() || !is_word_byte(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// A leading timestamp, wrapped so it can be dimmed: `2026-02-03T14:22:01.118Z`,
/// `[14:22:01]`, `14:22:01.118`.
fn split_timestamp(line: &str) -> (Option<&str>, &str) {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];

    if let Some(close) = trimmed.strip_prefix('[').and_then(|r| r.find(']')) {
        // Keep the brackets in the stamp: the row must stay a faithful copy of
        // the line, the span only changes how it is coloured.
        let stamp = &trimmed[..close + 2];
        if stamp.contains(':') {
            return (Some(stamp), &line[indent.len() + close + 2..]);
        }
    }

    let digits = trimmed
        .find(|c: char| !(c.is_ascii_digit() || "-:T.Z+".contains(c)))
        .unwrap_or(trimmed.len());
    if digits >= 8 && trimmed[..digits].contains(':') {
        return (Some(&trimmed[..digits]), &line[indent.len() + digits..]);
    }

    (None, line)
}

/// True for a stack-frame line (`  at foo (bar.go:12)`, `\tFile "x", line 3`).
fn is_trace(line: &str) -> bool {
    let t = line.trim_start();
    if t.len() == line.len() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    lower.starts_with("at ")
        || lower.starts_with("file \"")
        || lower.starts_with("goroutine ")
        || t.starts_with("...")
}

/// Split a document into blocks plus an outline made of the error lines.
///
/// `skipped_bytes` is what the caller cut off the head of the file; it is shown
/// as a header block so the reader knows the log does not start here.
pub fn render(text: &str, skipped_bytes: usize) -> (Vec<Block>, Vec<OutlineItem>) {
    let mut blocks: Vec<Block> = Vec::new();
    let mut outline: Vec<OutlineItem> = Vec::new();

    if skipped_bytes > 0 {
        let note = format!(
            "<div class=\"pnote\"><span data-i18n-key=\"plain.truncated\"></span>\
             <span class=\"pnum\">{:.1} MB</span></div>",
            skipped_bytes as f64 / (1024.0 * 1024.0)
        );
        push_block(&mut blocks, note, 0, 0);
    }

    let lines: Vec<&str> = text.lines().collect();
    for (chunk_index, chunk) in lines.chunks(LINES_PER_BLOCK).enumerate() {
        let first_line = chunk_index * LINES_PER_BLOCK + 1;
        let block_index = blocks.len();

        let mut html = String::with_capacity(chunk.len() * 96);
        html.push_str("<div class=\"pblock\">");
        for (offset, line) in chunk.iter().enumerate() {
            let number = first_line + offset;
            let level = Level::of(line);
            let (stamp, rest) = split_timestamp(line);
            let trace = is_trace(line);

            html.push_str(&format!(
                "<div class=\"pline {} {}\" data-n=\"{}\">\
                 <a class=\"dno plno\" data-line=\"{}\">{}</a>\
                 <span class=\"ptext\">",
                level.class(),
                if trace { "plog-trace" } else { "" },
                number,
                number,
                number
            ));
            if let Some(stamp) = stamp {
                html.push_str(&format!("<span class=\"pts\">{}</span>", esc(stamp)));
            }
            html.push_str(&esc(rest));
            html.push_str("</span></div>");
        }
        html.push_str("</div>");

        if level_is_worth_navigating(chunk) && outline.len() < MAX_OUTLINE_ERRORS {
            for (offset, line) in chunk.iter().enumerate() {
                if Level::of(line) == Level::Error {
                    let number = first_line + offset;
                    outline.push(OutlineItem {
                        level: 2,
                        text: format!("L{number}  {}", truncate(line, 90)),
                        line: number as u32,
                        block: block_index,
                    });
                    if outline.len() >= MAX_OUTLINE_ERRORS {
                        break;
                    }
                }
            }
        }

        let last_line = first_line + chunk.len() - 1;
        push_block(&mut blocks, html, first_line as u32, last_line as u32);
    }

    (blocks, outline)
}

fn level_is_worth_navigating(chunk: &[&str]) -> bool {
    chunk.iter().any(|l| Level::of(l) == Level::Error)
}

fn truncate(line: &str, max: usize) -> String {
    let trimmed = line.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let cut: String = trimmed.chars().take(max).collect();
    format!("{cut}…")
}

fn push_block(blocks: &mut Vec<Block>, html: String, line_start: u32, line_end: u32) {
    let hash = xxh3_64(html.as_bytes());
    blocks.push(Block {
        html,
        hash,
        kind: BlockKind::Other,
        line_start,
        line_end,
        items: None,
    });
}

/// Extensions rendered as plain text.
///
/// A fixed list, not content sniffing: the same file must not render differently
/// depending on whether its first line happens to look like Markdown.
pub fn is_plain_path(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()),
        Some(e) if matches!(
            e.as_str(),
            "log" | "txt" | "text" | "out" | "err" | "jsonl" | "ndjson" | "csv" | "tsv" | "trace"
                | "dump"
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_extensions_are_recognised_case_insensitively() {
        assert!(is_plain_path(Path::new("runs/agent.log")));
        assert!(is_plain_path(Path::new("R.LOG")));
        assert!(is_plain_path(Path::new("out.txt")));
        assert!(is_plain_path(Path::new("events.jsonl")));
        assert!(!is_plain_path(Path::new("report.md")));
        assert!(!is_plain_path(Path::new("Makefile")));
    }

    #[test]
    fn level_matches_whole_words_only() {
        assert_eq!(Level::of("2026 ERROR boom"), Level::Error);
        assert_eq!(Level::of("level=error msg"), Level::Error);
        assert_eq!(Level::of("[warn] slow"), Level::Warn);
        assert_eq!(Level::of("INFO ok"), Level::Info);
        assert_eq!(Level::of("terror of the deep"), Level::Plain);
        assert_eq!(Level::of("plain line"), Level::Plain);
    }

    #[test]
    fn every_line_becomes_its_own_row_with_a_number() {
        let text = "one\ntwo\nthree\n";
        let (blocks, _) = render(text, 0);
        assert_eq!(blocks.len(), 1);
        let html = &blocks[0].html;
        assert_eq!(html.matches("class=\"pline").count(), 3);
        assert!(html.contains("data-n=\"1\""));
        assert!(html.contains("data-n=\"3\""));
        assert!(html.contains(">one<"));
    }

    #[test]
    fn indentation_and_markup_are_preserved_but_escaped() {
        let text = "  at foo\n<b>hi</b>\n";
        let (blocks, _) = render(text, 0);
        let html = &blocks[0].html;
        assert!(html.contains("plog-trace"), "stack frames are marked");
        assert!(html.contains("&lt;b&gt;hi&lt;/b&gt;"));
    }

    #[test]
    fn timestamps_are_split_from_the_message() {
        let text = "2026-02-03T14:22:01.118Z INFO run start\n[14:22:02] tail\n";
        let (blocks, _) = render(text, 0);
        let html = &blocks[0].html;
        assert!(html.contains("<span class=\"pts\">2026-02-03T14:22:01.118Z</span>"));
        assert!(html.contains("<span class=\"pts\">[14:22:02]</span>"));
        assert!(html.contains(">run start<") || html.contains(" INFO run start"));
    }

    #[test]
    fn error_lines_land_in_the_outline() {
        let text = "INFO ok\nERROR broke\nINFO ok\n";
        let (_, outline) = render(text, 0);
        assert_eq!(outline.len(), 1);
        assert_eq!(outline[0].line, 2);
        assert!(outline[0].text.starts_with("L2"));
        assert!(outline[0].text.contains("ERROR broke"));
    }

    #[test]
    fn long_logs_are_chunked_into_several_blocks() {
        let text = (0..(LINES_PER_BLOCK * 2 + 5))
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (blocks, _) = render(&text, 0);
        assert_eq!(blocks.len(), 3);
        // The third block must continue the numbering, not restart it.
        assert!(blocks[2].html.contains(&format!("data-n=\"{}\"", LINES_PER_BLOCK * 2 + 1)));
    }

    #[test]
    fn truncation_is_announced() {
        let (blocks, _) = render("tail only\n", 12 * 1024 * 1024);
        assert_eq!(blocks.len(), 2);
        assert!(blocks[0].html.contains("data-i18n-key=\"plain.truncated\""));
        assert!(blocks[1].html.contains("tail only"));
    }

    #[test]
    fn empty_input_renders_nothing_rather_than_a_broken_block() {
        let (blocks, outline) = render("", 0);
        assert!(blocks.is_empty());
        assert!(outline.is_empty());
    }
}
