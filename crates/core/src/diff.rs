//! Unified diff parsing and rendering.
//!
//! Reading a diff is a different shape of reading than prose: you scan for
//! additions and removals, you jump between hunks, and the useful coordinate is
//! a source line, not a paragraph. So this module does not go through Markdown at
//! all -- it turns `git diff` output straight into blocks, which lets the
//! existing incremental-rendering and scroll-anchoring machinery carry it.
//!
//! What it produces:
//!
//! * one block per file header (path, status, +/- counts)
//! * one block per hunk (a table with dual line numbers and word-level marks)
//! * an outline where files are level 1 and hunks are level 2, so the sidebar
//!   doubles as hunk navigation
//!
//! Word-level marking pairs deletion and addition lines inside a change run and
//! highlights only the words that differ, which is the difference between
//! "reading a diff" and "squinting at two nearly identical lines".

use crate::block::{Block, BlockKind, OutlineItem};
use similar::{ChangeTag, TextDiff};
use xxhash_rust::xxh3::xxh3_64;

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Binary,
}

impl FileStatus {
    fn label(self) -> &'static str {
        match self {
            FileStatus::Modified => "modified",
            FileStatus::Added => "added",
            FileStatus::Deleted => "deleted",
            FileStatus::Renamed => "renamed",
            FileStatus::Binary => "binary",
        }
    }
}

/// One line inside a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Del,
    /// `\ No newline at end of file`
    Marker,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    /// Text after the closing `@@`, usually the enclosing function signature.
    pub section: String,
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    /// `@@ -140,14 +140,22 @@ func ...`
    pub fn header(&self) -> String {
        format!(
            "@@ -{},{} +{},{} @@",
            self.old_start, self.old_count, self.new_start, self.new_count
        )
    }
}

#[derive(Debug, Clone)]
pub struct FileDiff {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub status: FileStatus,
    pub hunks: Vec<Hunk>,
    pub additions: u32,
    pub deletions: u32,
}

impl FileDiff {
    /// The path to show, preferring the new side (deleted files only have an old one).
    pub fn display_path(&self) -> &str {
        self.new_path
            .as_deref()
            .or(self.old_path.as_deref())
            .unwrap_or("(unknown)")
    }

    fn was_renamed(&self) -> bool {
        matches!((&self.old_path, &self.new_path), (Some(a), Some(b)) if a != b)
    }
}

#[derive(Debug, Default)]
pub struct ParsedDiff {
    pub files: Vec<FileDiff>,
}

impl ParsedDiff {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn totals(&self) -> (u32, u32) {
        self.files
            .iter()
            .fold((0, 0), |(a, d), f| (a + f.additions, d + f.deletions))
    }
}

/* ------------------------------------------------------------------ parsing */

/// Parse `git diff --no-color` output.
pub fn parse(text: &str) -> ParsedDiff {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut current: Option<FileDiff> = None;
    let mut hunk: Option<Hunk> = None;

    // Position inside the current hunk, used to number lines as we walk them.
    let mut old_no = 0u32;
    let mut new_no = 0u32;

    for raw in text.lines() {
        // A new file section closes whatever we were in.
        if raw.starts_with("diff --git ") {
            flush(&mut current, &mut hunk, &mut files);
            let (a, b) = parse_git_header(raw);
            current = Some(FileDiff {
                old_path: a,
                new_path: b,
                status: FileStatus::Modified,
                hunks: Vec::new(),
                additions: 0,
                deletions: 0,
            });
            continue;
        }

        let Some(file) = current.as_mut() else {
            continue;
        };

        // Hunk header: starts a new hunk.
        if raw.starts_with("@@") {
            flush_hunk(file, &mut hunk);
            if let Some(h) = parse_hunk_header(raw) {
                old_no = h.old_start;
                new_no = h.new_start;
                hunk = Some(h);
            }
            continue;
        }

        // Inside a hunk only body lines matter; anything else ends the hunk.
        if let Some(h) = hunk.as_mut() {
            let first = raw.chars().next();
            match first {
                Some(' ') => {
                    h.lines.push(DiffLine {
                        kind: LineKind::Context,
                        old_no: Some(old_no),
                        new_no: Some(new_no),
                        text: raw[1..].to_string(),
                    });
                    old_no += 1;
                    new_no += 1;
                    continue;
                }
                Some('+') => {
                    h.lines.push(DiffLine {
                        kind: LineKind::Add,
                        old_no: None,
                        new_no: Some(new_no),
                        text: raw[1..].to_string(),
                    });
                    new_no += 1;
                    file.additions += 1;
                    continue;
                }
                Some('-') => {
                    h.lines.push(DiffLine {
                        kind: LineKind::Del,
                        old_no: Some(old_no),
                        new_no: None,
                        text: raw[1..].to_string(),
                    });
                    old_no += 1;
                    file.deletions += 1;
                    continue;
                }
                Some('\\') => {
                    h.lines.push(DiffLine {
                        kind: LineKind::Marker,
                        old_no: None,
                        new_no: None,
                        text: raw.to_string(),
                    });
                    continue;
                }
                _ => {}
            }
            // Not a body line: the hunk is over.
            flush_hunk(file, &mut hunk);
        }

        // File-level metadata.
        if let Some(rest) = raw.strip_prefix("new file mode") {
            let _ = rest;
            file.status = FileStatus::Added;
        } else if raw.starts_with("deleted file mode") {
            file.status = FileStatus::Deleted;
        } else if raw.starts_with("rename from ") {
            file.status = FileStatus::Renamed;
            file.old_path = Some(raw["rename from ".len()..].to_string());
        } else if raw.starts_with("rename to ") {
            file.new_path = Some(raw["rename to ".len()..].to_string());
        } else if raw.starts_with("Binary files ") || raw.starts_with("GIT binary patch") {
            file.status = FileStatus::Binary;
        } else if let Some(rest) = raw.strip_prefix("--- ") {
            file.old_path = normalize_path(rest);
        } else if let Some(rest) = raw.strip_prefix("+++ ") {
            file.new_path = normalize_path(rest);
        }
    }

    flush(&mut current, &mut hunk, &mut files);
    ParsedDiff { files }
}

fn flush(current: &mut Option<FileDiff>, hunk: &mut Option<Hunk>, files: &mut Vec<FileDiff>) {
    if let Some(file) = current.as_mut() {
        flush_hunk(file, hunk);
        files.push(file.clone());
        *current = None;
    }
}

fn flush_hunk(file: &mut FileDiff, hunk: &mut Option<Hunk>) {
    if let Some(h) = hunk.take() {
        if !h.lines.is_empty() {
            file.hunks.push(h);
        }
    }
}

/// `diff --git a/x/y b/x/y` -- paths may contain spaces, so split on the two
/// halves rather than on whitespace.
fn parse_git_header(line: &str) -> (Option<String>, Option<String>) {
    let rest = &line["diff --git ".len()..];
    // Prefer the "b/" half boundary: both halves end with the same path in the
    // common case, so split from the middle.
    if let Some(idx) = rest.find(" b/") {
        let a = rest[..idx].strip_prefix("a/").map(|s| s.to_string());
        let b = rest[idx + 1..].strip_prefix("b/").map(|s| s.to_string());
        (a, b)
    } else {
        (None, None)
    }
}

fn normalize_path(raw: &str) -> Option<String> {
    let path = raw.split('\t').next().unwrap_or(raw).trim();
    if path == "/dev/null" {
        return None;
    }
    let path = path
        .strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path);
    Some(path.to_string())
}

/// `@@ -140,14 +140,22 @@ section`
fn parse_hunk_header(line: &str) -> Option<Hunk> {
    let rest = line.strip_prefix("@@")?;
    let end = rest.find("@@")?;
    let body = &rest[..end];
    let section = rest[end + 2..].trim().to_string();

    let mut old_start = 0;
    let mut old_count = 1;
    let mut new_start = 0;
    let mut new_count = 1;

    for part in body.split_whitespace() {
        let (sign, nums) = part.split_at(1);
        let mut it = nums.split(',');
        let start: u32 = it.next()?.parse().ok()?;
        let count: u32 = match it.next() {
            Some(c) => c.parse().ok()?,
            None => 1,
        };
        match sign {
            "-" => {
                old_start = start;
                old_count = count;
            }
            "+" => {
                new_start = start;
                new_count = count;
            }
            _ => return None,
        }
    }

    Some(Hunk {
        old_start,
        old_count,
        new_start,
        new_count,
        section,
        lines: Vec::new(),
    })
}

/* ---------------------------------------------------------------- rendering */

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

/// One side of a word-level comparison: text pieces plus whether they changed.
type Spans = Vec<(String, bool)>;

/// Compare two lines word by word.
///
/// Lines without spaces are compared character by character instead: a Chinese
/// comment, or `for{,` would otherwise become a single "word" and the whole line
/// would light up, which tells the reader nothing.
fn word_diff(old: &str, new: &str) -> (Spans, Spans) {
    let by_chars = !old.contains(' ') && !new.contains(' ') && (has_cjk(old) || has_cjk(new));
    let diff = if by_chars {
        TextDiff::from_chars(old, new)
    } else {
        TextDiff::from_words(old, new)
    };

    let mut o: Spans = Vec::new();
    let mut n: Spans = Vec::new();
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Equal => {
                o.push((change.value().to_string(), false));
                n.push((change.value().to_string(), false));
            }
            ChangeTag::Delete => o.push((change.value().to_string(), true)),
            ChangeTag::Insert => n.push((change.value().to_string(), true)),
        }
    }
    (o, n)
}

/// Map a file extension to a highlight.js language name. Unknown extensions
/// return `""`, which tells the frontend to leave the rows uncoloured rather
/// than guess.
fn lang_for(path: &str) -> &'static str {
    let ext = path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "rs" => "rust",
        "go" => "go",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "tsx" => "typescript",
        "py" => "python",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" => "cpp",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "swift" => "swift",
        "sh" | "bash" | "zsh" => "bash",
        "ps1" => "powershell",
        "json" => "json",
        "yml" | "yaml" => "yaml",
        "toml" | "ini" | "cfg" | "conf" => "ini",
        "sql" => "sql",
        "html" | "htm" | "xml" => "xml",
        "css" => "css",
        "scss" => "scss",
        "md" | "markdown" => "markdown",
        "lua" => "lua",
        "dart" => "dart",
        "ex" | "exs" => "elixir",
        _ => "",
    }
}

fn has_cjk(text: &str) -> bool {    text.chars()
        .any(|c| matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}'))
}

fn spans_html(spans: &Spans) -> String {
    let mut out = String::new();
    for (text, changed) in spans {
        if *changed {
            out.push_str("<span class=\"dw\">");
            out.push_str(&esc(text));
            out.push_str("</span>");
        } else {
            out.push_str(&esc(text));
        }
    }
    out
}

/// Detailed markup for one line, word-marked when it was paired with its
/// opposite number.
fn line_html(text: &str, marks: Option<(&Spans, &Spans)>, side: Side) -> String {
    match marks {
        Some((o, n)) => {
            let spans = if side == Side::New { n } else { o };
            spans_html(spans)
        }
        None => esc(text),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Old,
    New,
}

/// Build blocks (one per file header, one per hunk) plus the outline.
///
/// Blocks share the Markdown pipeline's shape, so the same incremental patch
/// and scroll anchoring apply: an edit to one hunk re-renders that hunk only.
pub fn render(parsed: &ParsedDiff, revision: &str) -> (Vec<Block>, Vec<OutlineItem>) {
    let mut blocks: Vec<Block> = Vec::new();
    let mut outline: Vec<OutlineItem> = Vec::new();

    let (add, del) = parsed.totals();
    let summary = if parsed.is_empty() {
        // No user-visible English here: the frontend fills `data-i18n-key`.
        String::from("<div class=\"dempty\" data-i18n-key=\"diff.empty\"></div>")
    } else {
        format!(
            "<div class=\"dsummary\"><span class=\"drev\">{}</span>\
             <span class=\"dfiles\">{} file{}</span>\
             <span class=\"dadd\">+{}</span><span class=\"ddel\">\u{2212}{}</span></div>",
            esc(revision),
            parsed.files.len(),
            if parsed.files.len() == 1 { "" } else { "s" },
            add,
            del
        )
    };
    push_block(&mut blocks, summary);

    for file in &parsed.files {
        let index = blocks.len();
        push_block(&mut blocks, file_header_html(file));

        outline.push(OutlineItem {
            level: 1,
            text: file.display_path().to_string(),
            line: file
                .hunks
                .first()
                .map(|h| h.new_start)
                .unwrap_or(0),
            block: index,
        });

        if file.status == FileStatus::Binary {
            push_block(
                &mut blocks,
                String::from("<div class=\"dnote\" data-i18n-key=\"diff.binary\"></div>"),
            );
            continue;
        }

        for hunk in &file.hunks {
            let index = blocks.len();
            let mut title = hunk.header();
            if !hunk.section.is_empty() {
                title.push(' ');
                title.push_str(&hunk.section);
            }

            outline.push(OutlineItem {
                level: 2,
                text: title.clone(),
                line: hunk.new_start,
                block: index,
            });

            push_block(&mut blocks, hunk_html(file, hunk));
        }
    }

    (blocks, outline)
}

fn push_block(blocks: &mut Vec<Block>, html: String) {
    let hash = xxh3_64(html.as_bytes());
    blocks.push(Block {
        html,
        hash,
        kind: BlockKind::Other,
        line_start: 0,
        line_end: 0,
        items: None,
    });
}

fn file_header_html(file: &FileDiff) -> String {
    let mut out = String::from("<div class=\"dhead\">");
    out.push_str(&format!(
        "<span class=\"dstatus dstatus-{}\" data-i18n-key=\"diff.status.{}\"></span>",
        file.status.label(),
        file.status.label()
    ));
    out.push_str(&format!(
        "<span class=\"dpath\">{}</span>",
        esc(file.display_path())
    ));

    if file.was_renamed() {
        out.push_str(&format!(
            "<span class=\"drename\" data-i18n-key=\"diff.renamedFrom\"></span>\
             <span class=\"doldpath\">{}</span>",
            esc(file.old_path.as_deref().unwrap_or(""))
        ));
    }

    out.push_str(&format!(
        "<span class=\"dcounts\"><b class=\"dadd\">+{}</b><b class=\"ddel\">\u{2212}{}</b></span>",
        file.additions, file.deletions
    ));
    out.push_str("</div>");
    out
}

fn hunk_html(file: &FileDiff, hunk: &Hunk) -> String {
    let path = esc(file.display_path());
    let mut out = String::with_capacity(256 + hunk.lines.len() * 160);
    out.push_str(&format!(
        "<div class=\"dhunk\" data-file=\"{}\">{}",
        path,
        esc(&hunk.header())
    ));
    // The enclosing signature belongs on the same line as the range: it is a
    // label for the hunk, not a row of its own.
    if !hunk.section.is_empty() {
        out.push_str(&format!(" <span class=\"dsec\">{}</span>", esc(&hunk.section)));
    }
    out.push_str("</div>");
    // The extension tells the frontend which grammar to highlight the rows with.
    out.push_str(&format!(
        "<table class=\"dtable\" data-lang=\"{}\">",
        esc(lang_for(file.display_path()))
    ));

    // Pair deletions with additions inside each change run so words can be marked.
    let marks = pair_change_runs(&hunk.lines);
    let mut i = 0usize;
    while i < hunk.lines.len() {
        let line = &hunk.lines[i];
        let (row_class, mark) = match line.kind {
            LineKind::Context => ("dr dr-ctx", ""),
            LineKind::Add => ("dr dr-add", "+"),
            LineKind::Del => ("dr dr-del", "-"),
            LineKind::Marker => ("dr dr-marker", ""),
        };

        if line.kind == LineKind::Marker {
            out.push_str(&format!(
                "<tr class=\"{}\"><td class=\"dn\"></td><td class=\"dn\"></td>\
                 <td class=\"dm\"></td><td class=\"dc dmark\">{}</td></tr>",
                row_class,
                esc(&line.text)
            ));
            i += 1;
            continue;
        }

        let side = if line.kind == LineKind::Del {
            Side::Old
        } else {
            Side::New
        };
        let marked = marks.get(&i).map(|(o, n)| (o, n));
        let content = line_html(&line.text, marked, side);

        let old_cell = line
            .old_no
            .map(|n| format!("<a class=\"dno\" data-side=\"old\" data-line=\"{n}\">{n}</a>"))
            .unwrap_or_default();
        let new_cell = line
            .new_no
            .map(|n| format!("<a class=\"dno\" data-side=\"new\" data-line=\"{n}\">{n}</a>"))
            .unwrap_or_default();

        out.push_str(&format!(
            "<tr class=\"{}\" data-file=\"{}\" data-old=\"{}\" data-new=\"{}\">\
             <td class=\"dn\">{}</td><td class=\"dn\">{}</td><td class=\"dm\">{}</td>\
             <td class=\"dc\">{}</td></tr>",
            row_class,
            path,
            line.old_no.map(|n| n.to_string()).unwrap_or_default(),
            line.new_no.map(|n| n.to_string()).unwrap_or_default(),
            old_cell,
            new_cell,
            mark,
            content
        ));
        i += 1;
    }

    out.push_str("</table>");
    out
}

/// For every change run, pair the n-th deletion with the n-th addition and
/// compare their words. Returns a map from line index to the two span lists.
fn pair_change_runs(lines: &[DiffLine]) -> std::collections::HashMap<usize, (Spans, Spans)> {
    let mut out = std::collections::HashMap::new();
    let mut i = 0usize;

    while i < lines.len() {
        if lines[i].kind != LineKind::Del {
            i += 1;
            continue;
        }
        let del_start = i;
        while i < lines.len() && lines[i].kind == LineKind::Del {
            i += 1;
        }
        let del_end = i;
        let add_start = i;
        while i < lines.len() && lines[i].kind == LineKind::Add {
            i += 1;
        }
        let add_end = i;

        let pairs = (del_end - del_start).min(add_end - add_start);
        for k in 0..pairs {
            let (o, n) = word_diff(&lines[del_start + k].text, &lines[add_start + k].text);
            out.insert(del_start + k, (o.clone(), n.clone()));
            out.insert(add_start + k, (o, n));
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
diff --git a/services/payment/retry.go b/services/payment/retry.go
index 3f2a1c9..b7e04d2 100644
--- a/services/payment/retry.go
+++ b/services/payment/retry.go
@@ -140,3 +140,4 @@ func doWithRetry() {
 \tfor {
-\t\tcontinue
+\t\tbackoff *= 2
+\t\treturn nil, ErrRetryExhausted
 \t}
";

    #[test]
    fn parses_files_hunks_and_line_numbers() {
        let p = parse(SAMPLE);
        assert_eq!(p.files.len(), 1);
        let f = &p.files[0];
        assert_eq!(f.display_path(), "services/payment/retry.go");
        assert_eq!(f.status, FileStatus::Modified);
        assert_eq!(f.additions, 2);
        assert_eq!(f.deletions, 1);

        assert_eq!(f.hunks.len(), 1);
        let h = &f.hunks[0];
        assert_eq!((h.old_start, h.old_count, h.new_start, h.new_count), (140, 3, 140, 4));
        assert_eq!(h.section, "func doWithRetry() {");

        // context, del, add, add, context
        assert_eq!(h.lines.len(), 5);
        assert_eq!(h.lines[0].kind, LineKind::Context);
        assert_eq!((h.lines[0].old_no, h.lines[0].new_no), (Some(140), Some(140)));
        assert_eq!(h.lines[1].kind, LineKind::Del);
        assert_eq!((h.lines[1].old_no, h.lines[1].new_no), (Some(141), None));
        assert_eq!(h.lines[2].kind, LineKind::Add);
        assert_eq!((h.lines[2].old_no, h.lines[2].new_no), (None, Some(141)));
        assert_eq!((h.lines[3].old_no, h.lines[3].new_no), (None, Some(142)));
        assert_eq!((h.lines[4].old_no, h.lines[4].new_no), (Some(142), Some(143)));
    }

    #[test]
    fn new_file_is_marked_added_and_old_path_is_none() {
        let text = "\
diff --git a/new.go b/new.go
new file mode 100644
index 0000000..1111111
--- /dev/null
+++ b/new.go
@@ -0,0 +1,2 @@
+package x
+// hi
";
        let p = parse(text);
        let f = &p.files[0];
        assert_eq!(f.status, FileStatus::Added);
        assert_eq!(f.old_path, None);
        assert_eq!(f.new_path.as_deref(), Some("new.go"));
        assert_eq!(f.additions, 2);
        assert_eq!(f.deletions, 0);
    }

    #[test]
    fn deleted_file_keeps_the_old_path() {
        let text = "\
diff --git a/gone.go b/gone.go
deleted file mode 100644
--- a/gone.go
+++ /dev/null
@@ -1,1 +0,0 @@
-package x
";
        let p = parse(text);
        let f = &p.files[0];
        assert_eq!(f.status, FileStatus::Deleted);
        assert_eq!(f.display_path(), "gone.go");
        assert_eq!(f.deletions, 1);
    }

    #[test]
    fn rename_is_detected() {
        let text = "\
diff --git a/old.go b/new.go
similarity index 95%
rename from old.go
rename to new.go
";
        let p = parse(text);
        let f = &p.files[0];
        assert_eq!(f.status, FileStatus::Renamed);
        assert_eq!(f.old_path.as_deref(), Some("old.go"));
        assert_eq!(f.new_path.as_deref(), Some("new.go"));
        assert!(f.was_renamed());
    }

    #[test]
    fn binary_is_flagged() {
        let text = "\
diff --git a/logo.png b/logo.png
index 111..222 100644
Binary files a/logo.png and b/logo.png differ
";
        let p = parse(text);
        assert_eq!(p.files[0].status, FileStatus::Binary);
    }

    #[test]
    fn hunk_header_without_counts_means_one_line() {
        let h = parse_hunk_header("@@ -1 +1 @@").unwrap();
        assert_eq!((h.old_start, h.old_count, h.new_start, h.new_count), (1, 1, 1, 1));
    }

    #[test]
    fn no_newline_marker_becomes_its_own_row() {
        let text = "\
diff --git a/a.go b/a.go
--- a/a.go
+++ b/a.go
@@ -1,1 +1,1 @@
-x
+y
\\ No newline at end of file
";
        let p = parse(text);
        let h = &p.files[0].hunks[0];
        assert_eq!(h.lines.last().unwrap().kind, LineKind::Marker);
    }

    #[test]
    fn multiple_files_and_hunks_stay_separate() {
        let text = "\
diff --git a/a.go b/a.go
--- a/a.go
+++ b/a.go
@@ -1,1 +1,1 @@
-a
+A
@@ -10,1 +10,1 @@
-b
+B
diff --git a/b.go b/b.go
--- a/b.go
+++ b/b.go
@@ -1,1 +1,1 @@
-c
+C
";
        let p = parse(text);
        assert_eq!(p.files.len(), 2);
        assert_eq!(p.files[0].hunks.len(), 2);
        assert_eq!(p.files[1].hunks.len(), 1);
        assert_eq!(p.totals(), (3, 3));
    }

    #[test]
    fn render_emits_a_block_per_header_and_hunk() {
        let p = parse(SAMPLE);
        let (blocks, outline) = render(&p, "working tree");
        // summary + file header + 1 hunk
        assert_eq!(blocks.len(), 3);
        assert_eq!(outline.len(), 2, "file + hunk");
        assert_eq!(outline[0].level, 1);
        assert_eq!(outline[0].text, "services/payment/retry.go");
        assert_eq!(outline[1].level, 2);
        assert!(outline[1].text.starts_with("@@ -140,3 +140,4 @@"));
        assert_eq!(outline[1].line, 140);
    }

    #[test]
    fn rendered_rows_carry_both_line_numbers() {
        let p = parse(SAMPLE);
        let (blocks, _) = render(&p, "wt");
        let hunk = &blocks[2].html;
        assert!(hunk.contains("data-lang=\"go\""), "the grammar comes from the extension");
        assert!(hunk.contains("data-old=\"141\""), "deletion keeps the old number");
        assert!(hunk.contains("data-new=\"141\""), "addition keeps the new number");
        assert!(hunk.contains("dr dr-del"));
        assert!(hunk.contains("dr dr-add"));
    }

    #[test]
    fn html_is_escaped() {
        let text = "\
diff --git a/x.html b/x.html
--- a/x.html
+++ b/x.html
@@ -1,1 +1,1 @@
-<script>alert(1)</script>
+<b>ok</b>
";
        let p = parse(text);
        let (blocks, _) = render(&p, "wt");
        let html = blocks.iter().map(|b| b.html.as_str()).collect::<String>();
        assert!(!html.contains("<script>"), "must not emit raw markup");
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn words_differ_only_where_they_change() {
        let (o, n) = word_diff("let value = 10;", "let value = 20;");
        let old_html = spans_html(&o);
        let new_html = spans_html(&n);
        // Word diff attaches trailing punctuation to the word, so the marked run
        // is "10;" rather than "10" -- same as GitHub.
        assert!(old_html.contains("class=\"dw\">10"));
        assert!(new_html.contains("class=\"dw\">20"));
        // Unchanged words must stay unmarked.
        assert!(!old_html.contains("class=\"dw\">let"));
    }

    #[test]
    fn cjk_lines_fall_back_to_character_diff() {
        let (o, n) = word_diff("这是旧的注释", "这是新的注释");
        assert!(spans_html(&o).contains("<span class=\"dw\">旧</span>"));
        assert!(spans_html(&n).contains("<span class=\"dw\">新</span>"));
    }

    #[test]
    fn unequal_change_runs_leave_the_extras_unpaired() {
        let text = "\
diff --git a/a.go b/a.go
--- a/a.go
+++ b/a.go
@@ -1,1 +1,2 @@
-old
+new1
+new2
";
        let p = parse(text);
        let (blocks, _) = render(&p, "wt");
        let hunk = &blocks[2].html;
        assert!(hunk.contains("new1"));
        assert!(hunk.contains("new2"));
    }

    #[test]
    fn extension_maps_to_a_grammar() {
        assert_eq!(lang_for("a/retry.go"), "go");
        assert_eq!(lang_for("src/main.rs"), "rust");
        assert_eq!(lang_for("web/app.js"), "javascript");
        assert_eq!(lang_for("a.tar.gz"), "", "the last extension wins, and gz is unknown");
        assert_eq!(lang_for("Makefile"), "");
    }

    #[test]
    fn empty_diff_renders_a_placeholder() {        let p = parse("");
        assert!(p.is_empty());
        let (blocks, outline) = render(&p, "working tree");
        assert_eq!(blocks.len(), 1);
        assert!(blocks[0].html.contains("data-i18n-key=\"diff.empty\""));
        assert!(outline.is_empty());
    }
}
