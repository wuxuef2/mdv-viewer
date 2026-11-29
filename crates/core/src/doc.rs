//! Document state machine: holds the current blocks and turns "file changed" into a Patch.

use crate::block::{self, Block, OutlineItem};
use crate::patch::Patch;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Doc {
    pub path: PathBuf,
    pub rev: u64,
    pub blocks: Vec<Block>,
    /// Heading outline, updated with the content
    pub outline: Vec<OutlineItem>,
    pub title: String,
    /// Whether the tail is still being written (source does not end with a newline)
    pub tail_draft: bool,
    /// Byte count from the last read, for a fast "nothing changed" check
    pub last_len: u64,
    pub last_mtime: Option<SystemTime>,
}

impl Doc {
    pub fn open(path: impl Into<PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        let src = std::fs::read_to_string(&path)?;
        let meta = std::fs::metadata(&path).ok();
        let mut doc = Self::from_src(path, &src, 0);
        doc.last_len = meta.as_ref().map(|m| m.len()).unwrap_or(src.len() as u64);
        doc.last_mtime = meta.and_then(|m| m.modified().ok());
        Ok(doc)
    }

    fn from_src(path: PathBuf, src: &str, rev: u64) -> Self {
        let parsed = block::parse(src);
        Doc {
            title: parsed.title.unwrap_or_else(|| fallback_title(&path)),
            blocks: parsed.blocks,
            outline: parsed.outline,
            tail_draft: parsed.tail_draft,
            path,
            rev,
            last_len: 0,
            last_mtime: None,
        }
    }

    /// Reread from disk. Returns `None` when nothing really changed (hottest path: do as little as possible).
    pub fn reload_from_disk(&mut self) -> std::io::Result<Option<Patch>> {
        let meta = std::fs::metadata(&self.path)?;
        let mtime = meta.modified().ok();

        // Same size and mtime: return without even reading
        // Note: mtime resolution is coarse on some filesystems, so both must match to skip
        if meta.len() == self.last_len && mtime == self.last_mtime && self.last_mtime.is_some() {
            return Ok(None);
        }

        // Read bytes and handle UTF-8 boundaries; a failed read (file being truncated) waits for next time
        let bytes = std::fs::read(&self.path)?;
        let src = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                // Rarely we land mid-character (the file is being written),
                // so fall back to lossy decoding: one replacement char beats losing the document
                String::from_utf8_lossy(e.as_bytes()).into_owned()
            }
        };

        self.last_len = meta.len();
        self.last_mtime = mtime;

        Ok(self.apply_src(&src))
    }

    /// Merge new source into the state and produce a Patch (`None` when nothing changed).
    pub fn apply_src(&mut self, src: &str) -> Option<Patch> {
        let parsed = block::parse(src);

        let blocks_same = self.blocks.len() == parsed.blocks.len()
            && self
                .blocks
                .iter()
                .zip(parsed.blocks.iter())
                .all(|(a, b)| a.hash == b.hash);

        if blocks_same {
            if self.tail_draft == parsed.tail_draft {
                return None;
            }
            // Only the draft flag changed (a newline was added at the end): no ops, the frontend flips a class
            self.tail_draft = parsed.tail_draft;
            return Some(Patch {
                rev: self.rev,
                ops: Vec::new(),
                tail_draft: self.tail_draft,
                total: self.blocks.len(),
                outline: None,
            });
        }

        let ops = crate::patch::diff(&self.blocks, &parsed.blocks);
        // Send the outline only when it changed, instead of retransmitting dozens of headings per frame
        let outline = if self.outline != parsed.outline {
            Some(parsed.outline.clone())
        } else {
            None
        };

        self.rev += 1;
        self.rev = self.rev.max(1);
        self.blocks = parsed.blocks;
        self.outline = parsed.outline;
        self.tail_draft = parsed.tail_draft;
        if let Some(t) = parsed.title {
            self.title = t;
        }

        Some(Patch {
            rev: self.rev,
            ops,
            tail_draft: self.tail_draft,
            total: self.blocks.len(),
            outline,
        })
    }

    /// Full payload of the document, for a complete render on the frontend.
    pub fn blocks_html(&self) -> Vec<&str> {
        self.blocks.iter().map(|b| b.html.as_str()).collect()
    }
}

fn fallback_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("untitled")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_apply_produces_ops_from_empty() {
        let mut d = Doc::from_src(PathBuf::from("t.md"), "", 0);
        let p = d.apply_src("# 标题\n\n正文\n").expect("should change");
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(p.rev, 1);
        assert!(matches!(p.ops[0], crate::Op::Ins { .. }));
    }

    #[test]
    fn identical_content_is_noop() {
        let mut d = Doc::from_src(PathBuf::from("t.md"), "# a\n", 0);
        assert!(d.apply_src("# a\n").is_none());
    }

    #[test]
    fn tail_draft_toggle_emits_empty_patch() {
        let mut d = Doc::from_src(PathBuf::from("t.md"), "# a\n\n正在写", 0);
        assert!(d.tail_draft);
        let p = d.apply_src("# a\n\n正在写\n").expect("draft flag changes");
        assert!(!p.tail_draft);
        assert!(p.ops.is_empty(), "content unchanged; only the draft flag flipped");
        assert_eq!(p.rev, 0, "revision must not bump when content is unchanged");
    }

    #[test]
    fn streaming_grows_rev_per_change() {
        let mut d = Doc::from_src(PathBuf::from("r.md"), "", 0);
        let mut src = String::new();
        let mut last = 0;
        for i in 0..5 {
            src.push_str(&format!("- 行 {i}\n"));
            if let Some(p) = d.apply_src(&src) {
                assert!(p.rev > last);
                last = p.rev;
            }
        }
        assert_eq!(last, 5);
    }

    #[test]
    fn title_falls_back_to_filename() {
        let d = Doc::from_src(PathBuf::from("C:/r/audit-report.md"), "没有标题的正文\n", 0);
        assert_eq!(d.title, "audit-report");
    }
}
