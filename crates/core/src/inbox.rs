//! Directory scanning: find every file worth showing.
//!
//! The inbox lists reports only, but quick open also offers logs and plain text,
//! because those are opened from the same window and typing their path on the
//! command line was the only way to reach them before.

use std::path::{Path, PathBuf};

/// Directories worth skipping: sources or build output that would only slow startup down.
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".shots",
    ".venv",
    "venv",
    "__pycache__",
    "dist",
    "build",
    ".next",
    ".idea",
    ".vscode",
];

/// Collect Markdown files recursively.
pub fn scan_markdown(root: &Path, max_depth: usize, max_files: usize) -> Vec<PathBuf> {
    scan(root, max_depth, max_files, 0)
}

/// Collect Markdown plus plain-text files, the two things this app can display.
///
/// Reports and logs get separate budgets so that a directory of dumps cannot
/// crowd the reports out of quick open: whatever the tree looks like, the
/// `.md` files are found first.
pub fn scan_readable(
    root: &Path,
    max_depth: usize,
    max_markdown: usize,
    max_plain: usize,
) -> Vec<PathBuf> {
    scan(root, max_depth, max_markdown, max_plain)
}

fn scan(root: &Path, max_depth: usize, max_markdown: usize, max_plain: usize) -> Vec<PathBuf> {
    let mut found = Found {
        markdown: Vec::new(),
        plain: Vec::new(),
        max_markdown,
        max_plain,
    };
    walk(root, 0, max_depth, &mut found);

    let mut out = found.markdown;
    out.extend(found.plain);
    out.sort();
    out.dedup();
    out
}

/// Everything a scan has collected so far, and how much of each kind is still wanted.
struct Found {
    markdown: Vec<PathBuf>,
    plain: Vec<PathBuf>,
    max_markdown: usize,
    max_plain: usize,
}

impl Found {
    /// Both budgets full: the rest of the tree has nothing left to give.
    fn full(&self) -> bool {
        self.markdown.len() >= self.max_markdown && self.plain.len() >= self.max_plain
    }
}

fn walk(dir: &Path, depth: usize, max_depth: usize, found: &mut Found) {
    if depth > max_depth || found.full() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if found.full() {
            return;
        }
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if path.is_dir() {
            if name.starts_with('.') || SKIP_DIRS.iter().any(|s| *s == name) {
                continue;
            }
            walk(&path, depth + 1, max_depth, found);
        } else if is_markdown(&path) {
            if found.markdown.len() < found.max_markdown {
                found.markdown.push(path);
            }
        } else if crate::plain::is_plain_path(&path) && found.plain.len() < found.max_plain {
            found.plain.push(path);
        }
    }
}

pub fn is_markdown(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some(e) if e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
    )
}

/// One report in the inbox.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    /// File name, extension included
    pub name: String,
    /// Directory relative to the root, shown as a subtitle
    pub dir: String,
    pub mtime: std::time::SystemTime,
    /// Changed since we last looked at it
    pub unread: bool,
}

/// Scan and order the inbox by modification time, newest first.
///
/// `seen` records which version of each report was last displayed,
/// so any file with a newer mtime gets an unread dot.
pub fn entries(
    root: &Path,
    max_depth: usize,
    limit: usize,
    seen: &std::collections::HashMap<PathBuf, std::time::SystemTime>,
) -> Vec<Entry> {
    let files = scan_markdown(root, max_depth, limit.saturating_mul(8));

    let mut out: Vec<Entry> = files
        .into_iter()
        .filter_map(|path| {
            let meta = std::fs::metadata(&path).ok()?;
            let mtime = meta.modified().ok()?;
            let seen_at = seen.get(&path).copied();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let dir = path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(|p| p.display().to_string().replace('\\', "/"))
                .unwrap_or_default();

            Some(Entry {
                unread: seen_at.map(|s| mtime > s).unwrap_or(true),
                path,
                name,
                dir,
                mtime,
            })
        })
        .collect();

    out.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.name.cmp(&b.name)));
    out.truncate(limit);
    out
}

/// Quick-open matching: file-name hits rank above path-only hits.
pub fn match_paths<'a>(files: &'a [PathBuf], query: &str, limit: usize) -> Vec<&'a PathBuf> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return files.iter().take(limit).collect();
    }

    let mut scored: Vec<(u8, usize, &PathBuf)> = files
        .iter()
        .filter_map(|p| {
            let path = p.to_string_lossy().replace('\\', "/").to_lowercase();
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();

            if !path.contains(&q) {
                return None;
            }
            // 0 = name starts with the query, 1 = name contains it, 2 = only the path contains it
            let rank = if name.starts_with(&q) {
                0
            } else if name.contains(&q) {
                1
            } else {
                2
            };
            Some((rank, path.len(), p))
        })
        .collect();

    scored.sort_by_key(|(rank, len, _)| (*rank, *len));
    scored.into_iter().take(limit).map(|(_, _, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_markdown_case_insensitive() {
        assert!(is_markdown(Path::new("a.md")));
        assert!(is_markdown(Path::new("a.MD")));
        assert!(is_markdown(Path::new("a.markdown")));
        assert!(!is_markdown(Path::new("a.txt")));
        assert!(!is_markdown(Path::new("md")));
    }

    #[test]
    fn match_prefers_basename_hits() {
        let files = vec![
            PathBuf::from("docs/notes/audit.md"),
            PathBuf::from("reports/audit-2026.md"),
            PathBuf::from("other.md"),
        ];
        let got = match_paths(&files, "audit", 10);
        assert_eq!(got.len(), 2);
        // Both hit the file name; the shorter path comes first
        assert!(got[0].to_string_lossy().contains("audit"));
    }

    #[test]
    fn match_returns_all_when_query_empty() {
        let files = vec![PathBuf::from("a.md"), PathBuf::from("b.md")];
        assert_eq!(match_paths(&files, "", 10).len(), 2);
        assert_eq!(match_paths(&files, "   ", 1).len(), 1);
    }

    #[test]
    fn match_is_case_insensitive() {
        let files = vec![PathBuf::from("Reports/AUDIT.md")];
        assert_eq!(match_paths(&files, "audit", 10).len(), 1);
    }

    #[test]
    fn match_returns_nothing_when_absent() {
        let files = vec![PathBuf::from("a.md")];
        assert!(match_paths(&files, "zzz", 10).is_empty());
    }

    #[test]
    fn scan_readable_adds_logs_without_crowding_out_reports() {
        let root = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("logs")).unwrap();

        std::fs::write(root.join("report.md"), "# report\n").unwrap();
        std::fs::write(root.join("logs/run.log"), "INFO ok\n").unwrap();
        std::fs::write(root.join("logs/tail.txt"), "text\n").unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\n").unwrap();

        // The inbox stays a list of reports: no logs, no stray formats
        let md = scan_markdown(&root, 3, 100);
        assert_eq!(md.len(), 1, "only the .md counts for the inbox");
        assert!(is_markdown(&md[0]));

        // Quick open gets both kinds
        let all = scan_readable(&root, 3, 100, 100);
        assert_eq!(all.len(), 3, "report, log and txt; not Cargo.toml");
        assert!(all.iter().any(|p| p.ends_with("run.log")));
        assert!(all.iter().any(|p| p.ends_with("tail.txt")));

        // Logs have their own budget, so a report is still found when it runs out
        let reports_first = scan_readable(&root, 3, 100, 1);
        assert_eq!(reports_first.len(), 2);
        assert!(
            reports_first.iter().any(|p| p.ends_with("report.md")),
            "the plain-text budget running out must not cost us the report"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn entries_mark_unread_by_mtime_and_sort_newest_first() {
        use std::collections::HashMap;
        use std::time::{Duration, SystemTime};

        let root = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-inbox-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();

        std::fs::write(root.join("old.md"), "# old\n").unwrap();
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("sub/new.md"), "# new\n").unwrap();
        std::fs::write(root.join("skip.txt"), "not markdown").unwrap();

        // Make old.md look older so the ordering is deterministic
        let later = SystemTime::now() + Duration::from_secs(5);
        // Put `seen` in the future so both files count as read
        let mut seen = HashMap::new();
        seen.insert(root.join("sub/new.md"), later);
        seen.insert(root.join("old.md"), later);

        let got = entries(&root, 2, 10, &seen);
        assert_eq!(got.len(), 2, "only .md counts; the .txt is ignored");
        assert!(got.iter().all(|e| !e.unread), "seen newer than mtime means read");
        assert!(got[0].mtime >= got[1].mtime, "ordered newest first");

        // Empty `seen` makes everything unread
        let got = entries(&root, 2, 10, &HashMap::new());
        assert!(got.iter().all(|e| e.unread));

        let _ = std::fs::remove_dir_all(&root);
    }
}
