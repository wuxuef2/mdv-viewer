//! Plain-text tabs: logs, `.txt`, `.jsonl`.
//!
//! The renderer lives in `mdv_core::plain`; this module owns the file handling,
//! which is the part with a real decision in it: **how much of the file to read**.

use anyhow::{Context, Result};
use mdv_core::plain;
use mdv_core::{Block, OutlineItem, Patch};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Only the tail is read.
///
/// Reading 400MB to show the last screen is the wrong trade, and the useful end
/// of a log is its end. 8MB is far more than anyone scrolls and keeps both the
/// parse and the DOM small.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

pub struct PlainDoc {
    pub path: PathBuf,
    pub title: String,
    pub blocks: Vec<Block>,
    pub outline: Vec<OutlineItem>,
    pub rev: u64,
}

impl PlainDoc {
    pub fn open(path: &Path) -> Result<Self> {
        let (text, skipped) = read_tail(path)?;
        let (blocks, outline) = plain::render(&text, skipped);

        Ok(PlainDoc {
            path: path.to_path_buf(),
            title: path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string(),
            blocks,
            outline,
            rev: 0,
        })
    }

    pub fn blocks_html(&self) -> Vec<&str> {
        self.blocks.iter().map(|b| b.html.as_str()).collect()
    }

    /// Re-read the tail and produce a patch, or `None` when nothing changed.
    /// Follows the same block diff as a Markdown report, so a log being written
    /// to still anchors on the block you are reading.
    pub fn reload(&mut self) -> Option<Patch> {
        let (text, skipped) = match read_tail(&self.path) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("reload failed {}: {e}", self.path.display());
                return None;
            }
        };

        let (blocks, outline) = plain::render(&text, skipped);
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
}
