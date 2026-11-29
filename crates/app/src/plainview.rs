//! Line-oriented text tabs: logs, `.txt`, `.jsonl` -- and source code.
//!
//! The renderers live in `mdv_core::plain` (a log) and `mdv_core::code` (source);
//! this module owns the file handling, which is where the real decisions are:
//! **how much of the file to read**, and **from which end**. Both kinds then go
//! through the same block diff, so a source file being edited while you read it
//! updates in place exactly like a report.

use anyhow::{Context, Result};
use mdv_core::{code, plain, Block, OutlineItem, Patch};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Only a log's tail is read.
///
/// Reading 400MB to show the last screen is the wrong trade, and the useful end
/// of a log is its end. 8MB is far more than anyone scrolls and keeps both the
/// parse and the DOM small.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

/// A source file is read from the top, and 4MB is already about 100k lines.
///
/// The opposite trade from a log: a file's imports, types and reason for existing
/// are at the start, and the tail of an oversized generated file is the least
/// interesting part of it.
pub const MAX_CODE_BYTES: usize = 4 * 1024 * 1024;

/// Which renderer a line-oriented tab uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A log or plain text: level tinting, timestamps, an outline of errors.
    Log,
    /// Source code: the same line grid, none of the log semantics, syntax colours.
    Code,
}

pub struct PlainDoc {
    pub path: PathBuf,
    pub title: String,
    pub kind: Kind,
    pub blocks: Vec<Block>,
    pub outline: Vec<OutlineItem>,
    pub rev: u64,
}

impl PlainDoc {
    pub fn open(path: &Path) -> Result<Self> {
        let kind = kind_of(path);
        let (text, skipped) = read(path, kind)?;
        let (blocks, outline) = render(kind, path, &text, skipped);

        Ok(PlainDoc {
            path: path.to_path_buf(),
            title: title_of(path, kind),
            kind,
            blocks,
            outline,
            rev: 0,
        })
    }

    pub fn blocks_html(&self) -> Vec<&str> {
        self.blocks.iter().map(|b| b.html.as_str()).collect()
    }

    /// Re-read the file and produce a patch, or `None` when nothing changed.
    /// Follows the same block diff as a Markdown report, so a log or a source
    /// file being written to still anchors on the block you are reading.
    pub fn reload(&mut self) -> Option<Patch> {
        let (text, skipped) = match read(&self.path, self.kind) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("reload failed {}: {e}", self.path.display());
                return None;
            }
        };

        let (blocks, outline) = render(self.kind, &self.path, &text, skipped);
        let same = self.blocks.len() == blocks.len()
            && self
                .blocks
                .iter()
                .zip(blocks.iter())
                .all(|(a, b)| a.hash == b.hash);

        if same {
            return None;
        }

        let ops = mdv_core::patch::diff(&self.blocks, &blocks);
        self.rev += 1;
        self.blocks = blocks;
        self.outline = outline;

        Some(Patch {
            rev: self.rev,
            ops,
            tail_draft: false,
            total: self.blocks.len(),
            outline: Some(self.outline.clone()),
        })
    }
}

/// Source code is recognised by extension; everything else this module handles is
/// the log renderer's.
fn kind_of(path: &Path) -> Kind {
    if code::is_code_path(path) {
        Kind::Code
    } else {
        Kind::Log
    }
}

/// The tab title.
///
/// A log is named by its stem (`agent.log` -> "agent", the `.log` says nothing);
/// a source file keeps its extension, because `mod.rs` and `mod.py` are different
/// files and the extension is part of how you refer to them.
fn title_of(path: &Path, kind: Kind) -> String {
    let name = match kind {
        Kind::Log => path.file_stem(),
        Kind::Code => path.file_name(),
    };
    name.and_then(|s| s.to_str()).unwrap_or_default().to_string()
}

fn render(kind: Kind, path: &Path, text: &str, skipped: usize) -> (Vec<Block>, Vec<OutlineItem>) {
    match kind {
        Kind::Log => plain::render(text, skipped),
        Kind::Code => code::render(text, skipped, code::language(path)),
    }
}

fn read(path: &Path, kind: Kind) -> Result<(String, usize)> {
    match kind {
        Kind::Log => read_tail(path),
        Kind::Code => read_head(path),
    }
}

/// Read the last `MAX_BYTES` of a file as text.
///
/// Returns the number of bytes skipped so the view can say so instead of
/// pretending the file starts here. Invalid UTF-8 becomes replacement characters
/// rather than an error: logs do contain junk, and refusing to show them is worse.
fn read_tail(path: &Path) -> Result<(String, usize)> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    let len = file.metadata()?.len() as usize;
    let skipped = len.saturating_sub(MAX_BYTES);

    if skipped > 0 {
        file.seek(SeekFrom::Start(skipped as u64))?;
    }

    let mut buf = Vec::with_capacity(MAX_BYTES.min(len));
    file.read_to_end(&mut buf)?;

    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if skipped > 0 {
        // The cut almost certainly lands mid-line; drop that partial line so the
        // first row is not half a sentence.
        if let Some(nl) = text.find('\n') {
            text.drain(..=nl);
        }
    }

    Ok((text, skipped))
}

/// Read the first `MAX_CODE_BYTES` of a file as text.
///
/// Invalid UTF-8 is replaced rather than rejected, for the same reason as the log
/// reader: a source file with an odd encoding (or a binary blob in a `.php`) is
/// still better shown approximately than refused.
fn read_head(path: &Path) -> Result<(String, usize)> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    let len = file.metadata()?.len() as usize;
    let take = len.min(MAX_CODE_BYTES);
    let skipped = len - take;

    let mut buf = Vec::with_capacity(take);
    file.take(take as u64).read_to_end(&mut buf)?;
    let mut text = String::from_utf8_lossy(&buf).into_owned();

    if skipped > 0 {
        // Drop the half line at the cut, but only when a whole line survived:
        // a minified file is one enormous line, and showing most of it beats
        // showing nothing at all.
        if let Some(nl) = text.rfind('\n') {
            text.truncate(nl + 1);
        }
    }

    Ok((text, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files go under the workspace `target/` rather than the system temp dir:
    /// temp is not writable in every environment this runs in, and a test that
    /// depends on it fails for reasons unrelated to the code.
    fn temp_file(name: &str, contents: &[u8]) -> PathBuf {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/plain-test"));
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join(name);
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn small_file_is_read_whole() {
        let p = temp_file("mdv-plain-small.log", b"a\nb\nc\n");
        let (text, skipped) = read_tail(&p).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(text, "a\nb\nc\n");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn oversized_file_keeps_only_the_tail_and_drops_the_partial_line() {
        let mut data = vec![b'x'; MAX_BYTES];
        data.extend_from_slice(b"PARTIAL\nlast line\n");
        let p = temp_file("mdv-plain-big.log", &data);

        let (text, skipped) = read_tail(&p).unwrap();
        assert!(skipped > 0);
        assert!(!text.contains("PARTIAL"), "the half line at the cut is dropped");
        assert!(text.ends_with("last line\n"));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn oversized_source_keeps_its_head_and_drops_the_partial_line() {
        let mut data = b"fn first() {}\n".to_vec();
        data.resize(MAX_CODE_BYTES, b'x');
        data.extend_from_slice(b"TAIL-OF-THE-CUT-LINE\nlast line\n");
        let p = temp_file("mdv-code-big.rs", &data);

        let (text, skipped) = read_head(&p).unwrap();
        assert!(skipped > 0);
        assert!(text.starts_with("fn first() {}"), "the head is what survives");
        assert!(!text.contains("TAIL-OF-THE-CUT-LINE"), "the half line is dropped");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn invalid_utf8_is_replaced_not_rejected() {
        let p = temp_file("mdv-plain-bin.log", b"ok\n\xff\xfe bad\n");
        let (text, _) = read_tail(&p).unwrap();
        assert!(text.contains("ok"));
        assert!(text.contains('\u{fffd}'));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn reload_reports_a_patch_only_when_the_file_changed() {
        let p = temp_file("mdv-plain-reload.log", b"one\n");
        let mut doc = PlainDoc::open(&p).unwrap();
        assert_eq!(doc.rev, 0);

        assert!(doc.reload().is_none(), "an unchanged file produces no patch");
        assert_eq!(doc.rev, 0);

        std::fs::write(&p, b"one\ntwo\n").unwrap();
        let patch = doc.reload().expect("changed file must produce a patch");
        assert_eq!(patch.rev, 1);
        assert_eq!(doc.rev, 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn a_source_file_opens_as_code_and_keeps_its_extension_in_the_title() {
        let p = temp_file("mdv-code-tab.rs", b"fn main() {}\n");
        let doc = PlainDoc::open(&p).unwrap();

        assert_eq!(doc.kind, Kind::Code);
        assert_eq!(doc.title, "mdv-code-tab.rs", "`main` and `main.rs` are different tabs");
        assert!(doc.blocks[0].html.contains("data-lang=\"rust\""));
        assert!(doc.outline.is_empty(), "no symbol outline yet");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn a_log_is_still_a_log() {
        let p = temp_file("mdv-log-tab.log", b"ERROR boom\n");
        let doc = PlainDoc::open(&p).unwrap();

        assert_eq!(doc.kind, Kind::Log);
        assert_eq!(doc.title, "mdv-log-tab");
        assert!(!doc.blocks[0].html.contains("data-lang"));
        assert!(doc.blocks[0].html.contains("plog-err"));
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn editing_code_reloads_in_place() {
        let p = temp_file("mdv-code-reload.rs", b"fn a() {}\n");
        let mut doc = PlainDoc::open(&p).unwrap();

        std::fs::write(&p, b"fn a() {}\nfn b() {}\n").unwrap();
        let patch = doc.reload().expect("an edited source file must produce a patch");
        assert_eq!(patch.rev, 1);
        assert!(doc.blocks[0].html.contains("fn b()"));
        assert!(doc.blocks[0].html.contains("data-lang=\"rust\""));
        let _ = std::fs::remove_file(p);
    }
}
