//! Diff mode: read the repository's uncommitted changes and render them.
//!
//! This is deliberately *not* a general diff viewer. It answers one question --
//! "what did the agent just change?" -- and it answers it in the window you are
//! already reading in, without switching to an IDE.
//!
//! It shells out to `git diff` rather than computing diffs itself: git already
//! knows about renames, modes, binary files and the user's `.gitattributes`, and
//! a second implementation would disagree with it sooner or later.
//!
//! Refreshing is incremental: the rendered blocks go through the same
//! block-level diff and scroll anchoring as a Markdown report, so while an agent
//! keeps editing, the hunk you are reading stays put.

use anyhow::{bail, Context, Result};
use mdv_core::diff;
use mdv_core::diff::{DiffLine, FileDiff, FileStatus, Hunk, LineKind};
use mdv_core::{Block, OutlineItem, Patch};
use std::path::{Path, PathBuf};
use std::process::Command;

/// How many context lines to ask git for. Three is the familiar default and
/// usually enough to recognise the enclosing function.
const CONTEXT: &str = "-U3";

pub struct DiffView {
    /// Repository root, also what the file watcher watches.
    pub repo: PathBuf,
    /// Human-readable revision label ("working tree", "staged", or a rev).
    pub label: String,
    /// Label plus the repository name, for the tab strip. Two repository views
    /// (`--staged` and not, or two repositories) must not both read "working tree".
    pub title: String,
    pub staged: bool,
    pub path: Option<String>,
    pub blocks: Vec<Block>,
    pub outline: Vec<OutlineItem>,
    pub rev: u64,
}

impl DiffView {
    /// Resolve the repository and produce the first render.
    ///
    /// `start` may be any directory inside the repository (usually the working
    /// directory); git tells us the actual root.
    pub fn load(start: &Path, staged: bool, path: Option<String>, label: String) -> Result<Self> {
        let repo = repo_root(start)?;
        let text = run_git(&repo, staged, path.as_deref())?;
        let mut parsed = diff::parse(&text);
        // `git diff` never shows untracked files, and "the agent created a new
        // file" is exactly the case a reviewer must not miss.
        if !staged {
            append_untracked(&mut parsed, &repo, path.as_deref());
        }
        let (blocks, outline) = diff::render(&parsed, &label);
        let title = format!("{label} · {}", repo_name(&repo));

        Ok(DiffView {
            repo,
            label,
            title,
            staged,
            path,
            blocks,
            outline,
            rev: 0,
        })
    }

    pub fn blocks_html(&self) -> Vec<&str> {
        self.blocks.iter().map(|b| b.html.as_str()).collect()
    }

    /// Re-run git diff and produce a patch, or `None` when nothing changed.
    pub fn refresh(&mut self) -> Option<Patch> {
        let text = match run_git(&self.repo, self.staged, self.path.as_deref()) {
            Ok(t) => t,
            // A transient failure (file locked, mid-rebase) must not wipe the view.
            Err(e) => {
                eprintln!("git diff failed: {e}");
                return None;
            }
        };

        let mut parsed = diff::parse(&text);
        if !self.staged {
            append_untracked(&mut parsed, &self.repo, self.path.as_deref());
        }
        let (blocks, outline) = diff::render(&parsed, &self.label);

        let same = self.blocks.len() == blocks.len()
            && self
                .blocks
                .iter()
                .zip(blocks.iter())
                .all(|(a, b)| a.hash == b.hash);

        if same && self.outline == outline {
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

    /// Counts for the window title: `3 files  +42 −17`.
    pub fn summary(&self) -> (usize, u32, u32) {
        let parsed = summarise(&self.blocks);
        parsed
    }
}

/// The summary block carries the counts; recompute them from the outline instead
/// of keeping a second copy of the parsed diff around.
fn summarise(blocks: &[Block]) -> (usize, u32, u32) {
    let mut files = 0;
    let mut add = 0;
    let mut del = 0;
    for b in blocks {
        if b.html.starts_with("<div class=\"dhead\">") {
            files += 1;
        }
        // The summary block is the only one with both counters in one tag pair.
        if let Some(rest) = b.html.split("<span class=\"dcounts\">").nth(1) {
            if let Some(cell) = rest.split("</span>").next() {
                for part in ["dadd\">+", "ddel\">\u{2212}"] {
                    if let Some(idx) = find_number(cell, part) {
                        if part.starts_with("dadd") {
                            add += idx;
                        } else {
                            del += idx;
                        }
                    }
                }
            }
        }
    }
    (files, add, del)
}

fn find_number(cell: &str, marker: &str) -> Option<u32> {
    let start = cell.find(marker)? + marker.len();
    let digits: String = cell[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// The last path component of the repository, for the tab strip.
fn repo_name(repo: &Path) -> String {
    repo.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| repo.display().to_string())
}

/// `git rev-parse --show-toplevel`
pub fn repo_root(start: &Path) -> Result<PathBuf> {    let out = Command::new("git")
        .current_dir(start)
        .arg("rev-parse")
        .arg("--show-toplevel")
        .output()
        .context("could not run git; is it installed?")?;

    if !out.status.success() {
        bail!(
            "not a git repository: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(PathBuf::from(path))
}

/// Files larger than this are treated as binary for display purposes: nobody
/// reads a 2MB "added" file in a diff view, and rendering it would stall.
const MAX_UNTRACKED_BYTES: usize = 512 * 1024;

/// Append synthetic "added" entries for untracked files.
///
/// `git diff` reports nothing for them because they are not in the index yet.
/// Rather than mutating the index with `git add -N` (surprising side effect),
/// read the files and synthesise the same shape git would have produced.
fn append_untracked(parsed: &mut diff::ParsedDiff, repo: &Path, filter: Option<&str>) {
    for rel in untracked_files(repo) {
        if let Some(f) = filter {
            if !rel.starts_with(f) {
                continue;
            }
        }
        if parsed.files.iter().any(|f| f.new_path.as_deref() == Some(&rel)) {
            continue;
        }
        if let Some(file) = synthesize_added(repo, &rel) {
            parsed.files.push(file);
        }
    }
}

fn untracked_files(repo: &Path) -> Vec<String> {
    let out = match Command::new("git")
        .current_dir(repo)
        .arg("-c")
        .arg("core.quotepath=false")
        .arg("ls-files")
        .arg("--others")
        .arg("--exclude-standard")
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };

    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.replace('\\', "/"))
        .collect()
}

fn synthesize_added(repo: &Path, rel: &str) -> Option<FileDiff> {
    let bytes = std::fs::read(repo.join(rel)).ok()?;

    // A NUL byte in the first block is git's own binary heuristic.
    let binary = bytes.iter().take(8000).any(|b| *b == 0);
    if binary || bytes.len() > MAX_UNTRACKED_BYTES {
        return Some(FileDiff {
            old_path: None,
            new_path: Some(rel.to_string()),
            status: FileStatus::Binary,
            hunks: Vec::new(),
            additions: 0,
            deletions: 0,
        });
    }

    let text = String::from_utf8(bytes).ok()?;
    let lines: Vec<DiffLine> = text
        .lines()
        .enumerate()
        .map(|(i, l)| DiffLine {
            kind: LineKind::Add,
            old_no: None,
            new_no: Some(i as u32 + 1),
            text: l.to_string(),
        })
        .collect();

    let count = lines.len() as u32;
    let hunks = if count == 0 {
        Vec::new()
    } else {
        vec![Hunk {
            old_start: 0,
            old_count: 0,
            new_start: 1,
            new_count: count,
            section: String::new(),
            lines,
        }]
    };

    Some(FileDiff {
        old_path: None,
        new_path: Some(rel.to_string()),
        status: FileStatus::Added,
        hunks,
        additions: count,
        deletions: 0,
    })
}

fn run_git(repo: &Path, staged: bool, path: Option<&str>) -> Result<String> {    let mut cmd = Command::new("git");
    cmd.current_dir(repo)
        // -c core.quotepath=false keeps non-ASCII paths readable in the output.
        .arg("-c")
        .arg("core.quotepath=false")
        .arg("--no-pager")
        .arg("diff")
        .arg("--no-color")
        .arg("--no-ext-diff")
        .arg("--find-renames")
        .arg(CONTEXT);

    if staged {
        cmd.arg("--cached");
    }
    // Against HEAD so staged and unstaged changes show up together.
    if !staged {
        cmd.arg("HEAD");
    }

    cmd.arg("--");
    if let Some(p) = path {
        cmd.arg(p);
    }

    let out = cmd.output().context("could not run git diff")?;
    if !out.status.success() {
        bail!(
            "git diff failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_files_and_lines() {
        let text = "\
diff --git a/a.go b/a.go
--- a/a.go
+++ b/a.go
@@ -1,1 +1,2 @@
-a
+A
+B
diff --git a/b.go b/b.go
--- a/b.go
+++ b/b.go
@@ -1,1 +1,1 @@
-c
+C
";
        let parsed: mdv_core::diff::ParsedDiff = diff::parse(text);
        let (blocks, _) = diff::render(&parsed, "working tree");
        let (files, add, del) = summarise(&blocks);
        assert_eq!(files, 2);
        assert_eq!((add, del), (3, 2));
    }

    #[test]
    fn find_number_reads_the_counter() {
        let cell = "<b class=\"dadd\">+42</b><b class=\"ddel\">\u{2212}17</b>";
        assert_eq!(find_number(cell, "dadd\">+"), Some(42));
        assert_eq!(find_number(cell, "ddel\">\u{2212}"), Some(17));
        assert_eq!(find_number("nothing", "dadd\">+"), None);
    }
}
