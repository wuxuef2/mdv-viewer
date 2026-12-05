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
//!
//! Source files reuse the row grid but none of the log reading: they are rendered
//! by `crate::code`, and share only these helpers.

use crate::block::{Block, BlockKind, OutlineItem};
use std::fmt::Write as _;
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

/// Is this word a level token?
///
/// Dispatch is on the length first, then on one or two case-insensitive comparisons:
/// this runs once per word of every line, and a 200k-line log is the biggest thing
/// this window opens. The obvious version -- lowercase the word into a fresh String
/// and `match` on it -- allocated once per word, which is most of the cost of
/// classifying a log.
fn level_word(word: &[u8]) -> Option<Level> {
    let is = |kw: &str| word.eq_ignore_ascii_case(kw.as_bytes());

    match word.len() {
        3 => is("log").then_some(Level::Info),
        4 => {
            if is("fail") {
                Some(Level::Error)
            } else if is("warn") {
                Some(Level::Warn)
            } else if is("info") {
                Some(Level::Info)
            } else {
                None
            }
        }
        5 => {
            if is("error") || is("fatal") || is("panic") {
                Some(Level::Error)
            } else if is("debug") || is("trace") {
                Some(Level::Info)
            } else {
                None
            }
        }
        6 => {
            if is("errors") || is("failed") {
                Some(Level::Error)
            } else if is("notice") {
                Some(Level::Info)
            } else {
                None
            }
        }
        7 => {
            if is("failure") {
                Some(Level::Error)
            } else if is("warning") {
                Some(Level::Warn)
            } else if is("verbose") {
                Some(Level::Info)
            } else {
                None
            }
        }
        8 => {
            if is("failures") || is("panicked") {
                Some(Level::Error)
            } else if is("warnings") {
                Some(Level::Warn)
            } else {
                None
            }
        }
        _ => None,
    }
}

impl Level {
    /// Classify a log line.
    ///
    /// Three signals, in this order:
    ///
    /// 1. a capitalised error word anywhere in the line, because `Failed` and
    ///    `ERROR` do appear mid-message. Lowercase ones do not count: command
    ///    lines contain things like `--ignore-shader-error=1`, and tinting those
    ///    red is worse than missing them;
    /// 2. an explicit level token near the start of the line (`:Warning:`,
    ///    `INFO`, `[error]`) -- real logs put the level there, and this is what
    ///    keeps a line that merely *mentions* an error from lighting up. It wins
    ///    over an error shape inside the message: a `WARN` line that quotes
    ///    `permission denied` is still a warning;
    /// 3. an error shape, for output that carries no level at all: a Python
    ///    traceback head, an `AssertionError`, `command not found`, a nonzero
    ///    exit status. Raw command output is most of what an agent writes.
    ///
    /// A real POPO client log produced both a miss (`Warning` was not matched by
    /// a whole-word check) and a false positive (`--ignore-shader-error`), which
    /// is why this is not a substring search.
    pub fn of(line: &str) -> Level {
        const HEAD: usize = 64;

        let bytes = line.as_bytes();
        let mut head_level: Option<Level> = None;
        let mut strong_error = false;
        let mut strong_warn = false;
        let mut i = 0;

        while i < bytes.len() {
            if !bytes[i].is_ascii_alphabetic() {
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &bytes[start..i];

            if let Some(lv) = level_word(word) {
                if head_level.is_none() && start < HEAD {
                    head_level = Some(lv);
                }
                let capitalised = word[0].is_ascii_uppercase();
                match lv {
                    // `panic` is idiomatically lowercase, so it does not need case.
                    Level::Error if capitalised || word.eq_ignore_ascii_case(b"panic") => {
                        strong_error = true
                    }
                    Level::Warn if capitalised => strong_warn = true,
                    _ => {}
                }
            }
        }

        if strong_error {
            return Level::Error;
        }
        if let Some(lv) = head_level {
            return lv;
        }
        if bad_shape(line) {
            return Level::Error;
        }
        if strong_warn {
            return Level::Warn;
        }
        Level::Plain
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

/// How much of a line the shape search reads. Every idiom below puts its tell near
/// the start, and a log of 200k four-kilobyte JSON records is not worth scanning
/// twice end to end.
const SHAPE_WINDOW: usize = 200;

/// `line` cut to at most `max` bytes on a char boundary.
fn head(line: &str, max: usize) -> &str {
    if line.len() <= max {
        return line;
    }
    let mut end = max;
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    &line[..end]
}

fn starts_ignore_ascii_case(hay: &str, needle: &str) -> bool {
    hay.len() >= needle.len() && hay.as_bytes()[..needle.len()].eq_ignore_ascii_case(needle.as_bytes())
}

fn contains_ignore_ascii_case(hay: &str, needle: &str) -> bool {
    hay.len() >= needle.len()
        && hay
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

/// Output that is an error without saying so: exceptions, assertions, shell
/// complaints, nonzero exits.
///
/// Everything here is a phrase or a prefix rather than a bare word, because a log
/// is full of sentences *about* errors ("0 errors found", "retrying after
/// error"). `no syntax errors` is the reason `syntax error` only matches when it
/// continues into `near` / `at` / `in`.
fn bad_shape(line: &str) -> bool {
    let t = head(line.trim_start(), SHAPE_WINDOW);

    // pytest echoes the failing assertion behind an `E` marker: `E   AssertionError:
    // assert 1 == 2`. Two spaces of padding keeps an ordinary line that starts with
    // a capital E from lighting up.
    if t.starts_with('E') && t[1..].bytes().take_while(|b| *b == b' ').count() >= 2 {
        return true;
    }

    // Case-sensitive first: a capitalised type name is what Python, Go and JS throw,
    // and `ValueError:` is a far tighter signal than a lowercased search.
    if let Some(colon) = t.find(':') {
        let name = &t[..colon];
        let ident = name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
        let ends_saying_error = name.ends_with("Error") || name.ends_with("Exception");
        if ident && name.starts_with(|c: char| c.is_ascii_uppercase()) && ends_saying_error {
            return true;
        }
    }

    const PREFIXES: &[&str] = &[
        "traceback (most recent call last)",
        "exception in thread",
        "caused by:",
        "uncaught ",
        "assertion",
        "assertionerror",
        "cannot find module",
        "module not found",
        "fatal error",
    ];
    if PREFIXES.iter().any(|p| starts_ignore_ascii_case(t, p)) {
        return true;
    }

    const PHRASES: &[&str] = &[
        "command not found",
        "is not recognized as a",
        "permission denied",
        "no such file or directory",
        "segmentation fault",
        "core dumped",
        "unhandled exception",
        "cannot find module",
        "module not found",
        "npm err!",
        "invalid syntax",
        "syntax error near",
        "syntax error at",
        "syntax error in",
        "parse error",
        "assertion failed",
        "error ts", // TypeScript: "src/x.ts(3,1): error TS2304: ..."
    ];
    if PHRASES.iter().any(|p| contains_ignore_ascii_case(t, p)) {
        return true;
    }

    // `exit status 1`, `exited with code 2`: a nonzero exit is a failure, zero is not
    nonzero_exit(t)
}

fn nonzero_exit(text: &str) -> bool {
    const KEYS: &[&str] = &["exit status ", "exit code ", "exited with code "];
    for key in KEYS {
        let mut from = 0;
        while let Some(found) = text.get(from..).and_then(|rest| {
            rest.as_bytes()
                .windows(key.len())
                .position(|w| w.eq_ignore_ascii_case(key.as_bytes()))
        }) {
            let after = from + found + key.len();
            let digits: String = text[after..]
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if digits.bytes().any(|b| b != b'0') {
                return true;
            }
            from = after.max(from + 1);
        }
    }
    false
}

/// The five characters that matter inside a text row. Shared with `code`, which
/// renders the same row shape and must escape it identically.
pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    push_escaped(&mut out, text);
    out
}

/// Append `text` to `out` with the same escaping as [`esc`], without the temporary.
///
/// Every row of a log or a source file goes through here, so this is the one place
/// in the renderer where an allocation per line is worth avoiding: it copies each
/// run of ordinary characters in one `push_str` instead of building a String per
/// line only to append it.
pub(crate) fn push_escaped(out: &mut String, text: &str) {
    let mut last = 0;
    for (i, ch) in text.char_indices() {
        let replacement = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            _ => continue,
        };
        out.push_str(&text[last..i]);
        out.push_str(replacement);
        last = i + ch.len_utf8();
    }
    out.push_str(&text[last..]);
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
///
/// A frame is a *continuation* of the error above it, which is why this is a
/// separate answer from the level: the level says "this line is the error", the
/// frame says "this line belongs to one".
fn is_trace(line: &str) -> bool {
    let t = line.trim_start();

    // PowerShell's error record: `At line:1 char:1` then a run of `+ ...` lines.
    // Not indented, but unmistakably the body of one error.
    if starts_ignore_ascii_case(t, "at line:") || t.starts_with("+ ") {
        return true;
    }
    if t.len() == line.len() {
        return false;
    }

    starts_ignore_ascii_case(t, "at ")
        || starts_ignore_ascii_case(t, "file \"")
        || starts_ignore_ascii_case(t, "goroutine ")
        || t.starts_with("...")
        // Python points at the failing token under its own source line
        || t.starts_with('^')
        // Rust numbers its frames: `   0: std::panicking::begin_panic`
        || numbered_frame(t)
}

fn numbered_frame(t: &str) -> bool {
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    digits > 0 && t[digits..].starts_with(": ") && t[..digits].len() < 4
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
    // A frame belongs to the error above it. Tracked across chunks, because a
    // traceback can straddle the 120-line boundary.
    let mut after_error = false;
    for (chunk_index, chunk) in lines.chunks(LINES_PER_BLOCK).enumerate() {
        let first_line = chunk_index * LINES_PER_BLOCK + 1;
        let block_index = blocks.len();

        // One classification per line: rendering, the outline and the frame grouping
        // all ask the same question, and answering it is not free on a big log.
        let levels: Vec<Level> = chunk.iter().map(|l| Level::of(l)).collect();

        let mut html = String::with_capacity(chunk.len() * 96);
        html.push_str("<div class=\"pblock\">");
        for (offset, line) in chunk.iter().enumerate() {
            let number = first_line + offset;
            let level = levels[offset];
            let (stamp, rest) = split_timestamp(line);
            let trace = is_trace(line);
            // The error's own row is loud; its frames keep the hue and drop the weight,
            // so a 30-line traceback reads as one block rather than 30 alarms.
            let error_frame = trace && after_error;
            after_error = level == Level::Error || error_frame;

            let trace_class = match (trace, error_frame) {
                (false, _) => "",
                (true, false) => "plog-trace",
                (true, true) => "plog-trace plog-trace-err",
            };

            let _ = write!(
                html,
                "<div class=\"pline {} {}\" data-n=\"{}\"><a class=\"dno plno\" data-line=\"{}\">{}</a><span class=\"ptext\">",
                level.class(), trace_class, number, number, number
            );
            if let Some(stamp) = stamp {
                html.push_str("<span class=\"pts\">");
                push_escaped(&mut html, stamp);
                html.push_str("</span>");
            }
            push_escaped(&mut html, rest);
            html.push_str("</span></div>");
        }
        html.push_str("</div>");

        if levels.contains(&Level::Error) && outline.len() < MAX_OUTLINE_ERRORS {
            for (offset, line) in chunk.iter().enumerate() {
                if levels[offset] == Level::Error {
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

fn truncate(line: &str, max: usize) -> String {
    let trimmed = line.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let cut: String = trimmed.chars().take(max).collect();
    format!("{cut}…")
}

/// A rendered block plus its content hash. Shared with `code`: both views are
/// lines in blocks, and the block diff only cares about the hash.
pub(crate) fn push_block(blocks: &mut Vec<Block>, html: String, line_start: u32, line_end: u32) {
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
    fn level_reads_the_explicit_token_first() {
        assert_eq!(Level::of("2026 ERROR boom"), Level::Error);
        assert_eq!(Level::of("level=error msg"), Level::Error);
        assert_eq!(Level::of("[warn] slow"), Level::Warn);
        assert_eq!(Level::of("INFO ok"), Level::Info);
        assert_eq!(Level::of("plain line"), Level::Plain);
        assert_eq!(Level::of("terror of the deep"), Level::Plain);
    }

    #[test]
    fn real_logo_lines_from_a_popop_client_log() {
        // A whole-word check missed this one entirely.
        assert_eq!(
            Level::of("[Module]:Warning:Plugins has duplicated Names, please check the config"),
            Level::Warn
        );
        // Capitalised failure wins over the Verbose token.
        assert_eq!(
            Level::of(
                "[2026-11-25 20:52:34.736031][Client]:Verbose:SetProcessDpiAwarenessContext Failed, error code is  5"
            ),
            Level::Error
        );
        // ...but a flag that merely contains "error" must not light up.
        assert_eq!(
            Level::of(
                "[2026-11-25 20:52:34.779471][Messiah]:Info:Command line: --shader-log-level=6 --dx12 --ignore-shader-error=1"
            ),
            Level::Info
        );
        // This format carries no level word at all.
        assert_eq!(Level::of("[19:17:44.068] M Exec util init: RtUtiler"), Level::Plain);
        // Go panics are lowercase and must still count.
        assert_eq!(Level::of("panic: runtime error: index out of range"), Level::Error);
    }

    /// Verbatim lines from a real client log: the one that must NOT be an error,
    /// and the one that must.
    #[test]
    fn verbatim_lines_from_the_real_client_log() {
        let info_line = "[2026-11-25 20:52:34.779471][Messiah]:Info:Command line:  --shader-log-level=6 --dx12 --start=Python --use-pso-precache=1 --ignore-shader-error=1 --python-args=innerdesktop; --fulldump";
        let fail_line = "[2026-11-25 20:52:34.736031][Client]:Verbose:SetProcessDpiAwarenessContext Failed, error code is  5";
        let err_line = "[2026-11-25 20:52:48.491306][Messiah]:Error:[Streamline]: DLSS_G is not supported. Error type: eErrorNoSupportedAdapterFound";
        assert_eq!(Level::of(&info_line), Level::Info, "command line mentions -error- but is Info");
        assert_eq!(Level::of(&fail_line), Level::Error, "Failed is a real failure");
        assert_eq!(Level::of(&err_line), Level::Error, "Error level token");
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

    /// Raw output, the kind an agent writes when it shows you what a command said.
    /// None of these lines carries a level token.
    #[test]
    fn script_errors_are_recognised_without_a_level_token() {
        // Python
        assert_eq!(Level::of("Traceback (most recent call last):"), Level::Error);
        assert_eq!(
            Level::of("ModuleNotFoundError: No module named 'requests'"),
            Level::Error
        );
        assert_eq!(Level::of("    raise ValueError('boom')"), Level::Plain);
        // Node / JS
        assert_eq!(Level::of("TypeError: x is not a function"), Level::Error);
        assert_eq!(Level::of("Error: Cannot find module 'left-pad'"), Level::Error);
        assert_eq!(Level::of("Uncaught ReferenceError: foo is not defined"), Level::Error);
        // Go
        assert_eq!(Level::of("panic: runtime error: index out of range"), Level::Error);
        // Java
        assert_eq!(
            Level::of("Exception in thread \"main\" java.lang.NullPointerException"),
            Level::Error
        );
        assert_eq!(Level::of("Caused by: java.io.FileNotFoundException: x"), Level::Error);
    }

    #[test]
    fn assertions_are_errors() {
        assert_eq!(Level::of("AssertionError: assert 1 == 2"), Level::Error);
        assert_eq!(Level::of("AssertionError [ERR_ASSERTION]: 1 == 2"), Level::Error);
        assert_eq!(Level::of("assertion `left == right` failed"), Level::Error);
        assert_eq!(Level::of("thread 'main' panicked at src/main.rs:3:5:"), Level::Error);
        // Rust's follow-up line explains the panic; it is not a new error itself
        assert_eq!(Level::of("  left: 1"), Level::Plain);
        // pytest's E marker: the assertion is echoed behind it
        assert_eq!(Level::of("E       AssertionError: assert [0.05] == [0.05, 0.1]"), Level::Error);
        assert_eq!(Level::of("E         Right contains one more item: 0.2"), Level::Error);
        assert_eq!(Level::of("Expected 3 items"), Level::Plain, "a capital E alone is not a marker");
    }

    #[test]
    fn shell_and_exit_failures_are_errors() {
        assert_eq!(Level::of("bash: line 3: foo: command not found"), Level::Error);
        assert_eq!(Level::of("sh: 1: python3: not found"), Level::Plain, "no tell in this form");
        assert_eq!(
            Level::of("zsh: permission denied: ./run.sh"),
            Level::Error
        );
        assert_eq!(
            Level::of("At line:1 char:1"),
            Level::Plain,
            "a location line alone is not the error"
        );
        assert_eq!(
            Level::of("Get-ChildItem : The term 'x' is not recognized as a name of a cmdlet"),
            Level::Error
        );
        assert_eq!(Level::of("npm ERR! code ENOENT"), Level::Error);
        assert_eq!(Level::of("src/index.ts(3,1): error TS2304: Cannot find name 'x'."), Level::Error);
        // A nonzero exit is a failure; a zero exit is not
        assert_eq!(Level::of("exit status 1"), Level::Error);
        assert_eq!(Level::of("command exited with code 2"), Level::Error);
        assert_eq!(Level::of("exit status 0"), Level::Plain);
        assert_eq!(Level::of("  File \"x.py\", line 3, in <module>"), Level::Plain);
        assert_eq!(Level::of("    process exited with code 0"), Level::Plain);
    }

    /// The false positives matter more than the misses: a reader who sees red on
    /// ordinary output stops trusting the colour.
    ///
    /// Note the pre-existing rule this deliberately does not touch: a level word in
    /// the first 64 columns sets the line's level, so a summary like `Errors: 0` still
    /// reads as an error. That rule is what makes `[Client]:Verbose:...` work.
    #[test]
    fn ordinary_lines_stay_ordinary() {
        assert_eq!(Level::of("checking /etc/hosts"), Level::Plain);
        assert_eq!(Level::of("no such thing as a free lunch"), Level::Plain);
        assert_eq!(Level::of("loaded 42 files from services/payment"), Level::Plain);
        assert_eq!(Level::of("retry policy: exponential backoff"), Level::Plain);
        assert_eq!(Level::of("assert the invariant, then continue"), Level::Plain);
        assert_eq!(Level::of("[2026-11-25 20:52:34.779471][Messiah]:Info:Command line: --ignore-shader-error=1"), Level::Info);
        // An explicit level is the authority for its own line: a warning that quotes
        // an error stays a warning
        assert_eq!(
            Level::of("2026-02-03T14:22:01Z WARN retry attempt 3 failed err=\"permission denied\""),
            Level::Warn
        );
    }

    #[test]
    fn stack_frames_inherit_the_error_above_them() {
        let text = "Traceback (most recent call last):\n  File \"x.py\", line 3, in <module>\n    import y\nModuleNotFoundError: No module named 'y'\n";
        let (blocks, outline) = render(text, 0);
        let html = &blocks[0].html;

        assert!(html.contains("plog-err"), "the traceback head is red");
        assert!(
            html.contains("plog-trace plog-trace-err"),
            "the File frame under it keeps the error hue"
        );
        // The head and the final exception are places worth jumping to
        assert!(outline.iter().any(|o| o.line == 1));
        assert!(outline.iter().any(|o| o.line == 4));
        assert!(!outline.iter().any(|o| o.line == 2), "frames are not outline entries");
    }

    #[test]
    fn a_frame_after_no_error_is_just_a_frame() {
        let text = "INFO server ready\n  at bootstrap (main.go:12)\n";
        let (blocks, _) = render(text, 0);
        let html = &blocks[0].html;
        assert!(html.contains("plog-trace"), "still marked as a frame");
        assert!(!html.contains("plog-trace-err"), "but not tinted as part of an error");
    }

    #[test]
    fn a_rust_backtrace_is_frames_under_an_error() {
        let text = "thread 'main' panicked at src/main.rs:3:5:\n   0: std::panicking::begin_panic\n   1: mdv::main\n";
        let (blocks, _) = render(text, 0);
        let html = &blocks[0].html;
        assert!(html.contains("plog-err"));
        assert_eq!(
            html.matches("plog-trace plog-trace-err").count(),
            2,
            "both numbered frames belong to the panic"
        );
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
