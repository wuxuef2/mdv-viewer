//! Directory scanning: find every file worth showing.
//!
//! The inbox lists reports only, but quick open also offers logs, plain text and
//! source code, because those are opened from the same window and typing their
//! path on the command line was the only way to reach them before.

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

/// How many files of each kind one scan may collect.
///
/// Every kind has its own budget so that, whatever the tree looks like, the
/// reports are found first: a directory of dumps or a large source tree must not
/// crowd the `.md` files out of quick open.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub markdown: usize,
    pub plain: usize,
    pub code: usize,
}

/// Collect Markdown files recursively.
pub fn scan_markdown(root: &Path, max_depth: usize, max_files: usize) -> Vec<PathBuf> {
    scan(
        root,
        max_depth,
        Budget {
            markdown: max_files,
            plain: 0,
            code: 0,
        },
    )
}

/// Collect everything this window can display: Markdown, plain text and source code.
///
/// Reports and the two line-oriented kinds get separate budgets, so a directory
/// of dumps cannot crowd the reports out of quick open.
pub fn scan_readable(root: &Path, max_depth: usize, budget: Budget) -> Vec<PathBuf> {
    scan(root, max_depth, budget)
}

fn scan(root: &Path, max_depth: usize, budget: Budget) -> Vec<PathBuf> {
    let mut found = Found {
        markdown: Vec::new(),
        plain: Vec::new(),
        code: Vec::new(),
        budget,
    };
    walk(root, 0, max_depth, &mut found);

    let mut out = found.markdown;
    out.extend(found.plain);
    out.extend(found.code);
    out.sort();
    out.dedup();
    out
}

/// Everything a scan has collected so far, and how much of each kind is still wanted.
struct Found {
    markdown: Vec<PathBuf>,
    plain: Vec<PathBuf>,
    code: Vec<PathBuf>,
    budget: Budget,
}

impl Found {
    /// Every budget full: the rest of the tree has nothing left to give.
    fn full(&self) -> bool {
        self.markdown.len() >= self.budget.markdown
            && self.plain.len() >= self.budget.plain
            && self.code.len() >= self.budget.code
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
            if found.markdown.len() < found.budget.markdown {
                found.markdown.push(path);
            }
        } else if crate::plain::is_plain_path(&path) {
            if found.plain.len() < found.budget.plain {
                found.plain.push(path);
            }
        } else if crate::code::is_code_path(&path) {
            if found.code.len() < found.budget.code {
                found.code.push(path);
            }
        }
    }
}

pub fn is_markdown(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some(e) if e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
    )
}

/// Everything this window can show: a report, or one of the line-oriented kinds
/// (a log, plain text, source code).
///
/// Every entry point that takes a path -- a drop, a path typed into quick open --
/// asks the same question, and the answer must not drift between them: a file one
/// entrance refuses and another renders as mojibake is a bug either way.
pub fn is_displayable(p: &Path) -> bool {
    is_markdown(p) || crate::plain::is_plain_path(p) || crate::code::is_code_path(p)
}

/// The most recently modified report directly inside `dir`.
///
/// A bare `mdv`, a dropped folder and a folder path typed into quick open all mean
/// the same thing: open the newest report in there.
pub fn newest_markdown(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;

    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_markdown(&path) {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, p)| p)
}

/// Read a quick-open query as a path instead of as a filter.
///
/// The picker only ever knows what the scan found: a file outside the scan root, one
/// deeper than the scan depth, or one of a kind the scan does not index is invisible
/// to it. A complete path skips the catalog entirely and is resolved against the
/// file system, which is the only way to reach `D:\someone-else\report.md` from a
/// window rooted somewhere else.
///
/// A folder resolves to its newest report (the rule a dropped folder follows), and
/// only a file this window can render resolves at all -- a typed `shot.png` is not
/// "no such file", it is a file quick open has no business offering.
///
/// `base` is what a relative path is resolved against: the working directory for an
/// interactive query. It is a parameter so the tests need no `chdir`.
pub fn resolve_query_path(query: &str, base: &Path) -> Option<PathBuf> {
    // Explorer's "Copy as path" surrounds the path with quotes, and a copy out of a
    // terminal often carries a trailing space or newline. Both are exactly what a
    // paste into the box looks like, so they are stripped before anything resolves.
    let q = query.trim().trim_matches('"').trim();
    if q.is_empty() {
        return None;
    }

    let raw = Path::new(q);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        base.join(raw)
    };
    // `absolute` folds away `.` and `..` without touching the file system, so the tab
    // that opens later shows the path the user meant rather than the one they typed.
    let full = std::path::absolute(&joined).unwrap_or(joined);

    if full.is_file() {
        return is_displayable(&full).then_some(full);
    }
    if full.is_dir() {
        return newest_markdown(&full);
    }
    None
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

    /// A scratch directory inside the workspace: the system temp directory is not
    /// writable in every sandbox this project is developed in.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_complete_path_resolves_a_file_the_scan_never_saw() {
        let root = scratch("quickpath-files");
        std::fs::create_dir_all(root.join("a/b/c/d/e")).unwrap();
        // Deeper than the scan depth, so quick open's catalog cannot contain it
        let deep = root.join("a/b/c/d/e/report.md");
        std::fs::write(&deep, "# deep\n").unwrap();
        std::fs::write(root.join("run.log"), "INFO ok\n").unwrap();
        std::fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("shot.png"), [0x89u8, b'P', b'N', b'G']).unwrap();

        // Absolute, as Explorer's "Copy as path" hands it over
        let quoted = format!("\"{}\"", deep.display());
        assert_eq!(resolve_query_path(&quoted, &root), Some(deep.clone()));
        // ...and with the trailing space a terminal copy leaves behind
        assert_eq!(
            resolve_query_path(&format!("  {} ", deep.display()), &root),
            Some(deep.clone())
        );
        // Relative to the base directory, like the command line
        assert_eq!(
            resolve_query_path("a/b/c/d/e/report.md", &root),
            Some(deep.clone())
        );
        // `..` folds away instead of being carried into the tab's path
        assert_eq!(
            resolve_query_path("a/b/../b/c/d/e/report.md", &root),
            Some(deep.clone())
        );

        // Logs and source files are paths this window renders too
        assert_eq!(
            resolve_query_path("run.log", &root),
            Some(root.join("run.log"))
        );
        assert_eq!(
            resolve_query_path("main.rs", &root),
            Some(root.join("main.rs"))
        );

        // An image is a real file quick open must not pretend it can show
        assert_eq!(resolve_query_path("shot.png", &root), None);
        assert!(!is_displayable(Path::new("shot.png")));
        assert!(is_displayable(Path::new("report.md")));

        // A filter, an empty box and a stale path are all "nothing to resolve"
        assert_eq!(resolve_query_path("report", &root), None);
        assert_eq!(resolve_query_path("missing.md", &root), None);
        assert_eq!(resolve_query_path("", &root), None);
        assert_eq!(resolve_query_path("  \"\"  ", &root), None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_path_resolves_to_its_newest_report() {
        use std::time::{Duration, SystemTime};

        let root = scratch("quickpath-dir");
        std::fs::create_dir_all(root.join("reports/old")).unwrap();
        std::fs::write(root.join("reports/old.md"), "# old\n").unwrap();
        std::fs::write(root.join("reports/new.md"), "# new\n").unwrap();
        // Subdirectories are not "inside" for this purpose, same as `mdv <folder>`
        std::fs::write(root.join("reports/old/deep.md"), "# deep\n").unwrap();

        let now = SystemTime::now();
        let touch = |name: &str, ago: u64| {
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(root.join(name))
                .unwrap();
            file.set_modified(now - Duration::from_secs(ago)).unwrap();
        };
        touch("reports/old.md", 600);
        touch("reports/new.md", 5);

        assert_eq!(
            resolve_query_path("reports", &root),
            Some(root.join("reports/new.md"))
        );

        // A folder with no report in it has nothing to open
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::write(root.join("logs/run.log"), "INFO ok\n").unwrap();
        assert_eq!(resolve_query_path("logs", &root), None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_readable_adds_logs_and_code_without_crowding_out_reports() {
        let root = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();

        std::fs::write(root.join("report.md"), "# report\n").unwrap();
        std::fs::write(root.join("logs/run.log"), "INFO ok\n").unwrap();
        std::fs::write(root.join("logs/tail.txt"), "text\n").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(root.join("shot.png"), [0x89u8, b'P', b'N', b'G']).unwrap();

        // The inbox stays a list of reports: no logs, no source, no stray formats
        let md = scan_markdown(&root, 3, 100);
        assert_eq!(md.len(), 1, "only the .md counts for the inbox");
        assert!(is_markdown(&md[0]));

        // Quick open gets all three kinds
        let every = Budget {
            markdown: 100,
            plain: 100,
            code: 100,
        };
        let all = scan_readable(&root, 3, every);
        assert_eq!(
            all.len(),
            5,
            "report, log, txt, main.rs and Cargo.toml; not the png"
        );
        assert!(all.iter().any(|p| p.ends_with("main.rs")));
        assert!(all.iter().any(|p| p.ends_with("Cargo.toml")));

        // Each budget is independent: running out of one must not cost another kind
        let no_code = scan_readable(
            &root,
            3,
            Budget {
                markdown: 100,
                plain: 100,
                code: 0,
            },
        );
        assert_eq!(no_code.len(), 3, "report and the two plain files");
        assert!(no_code.iter().any(|p| p.ends_with("report.md")));

        let reports_first = scan_readable(
            &root,
            3,
            Budget {
                markdown: 100,
                plain: 1,
                code: 100,
            },
        );
        assert!(
            reports_first.iter().any(|p| p.ends_with("report.md")),
            "the plain-text budget running out must not cost us the report"
        );
        assert!(reports_first.iter().any(|p| p.ends_with("main.rs")));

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
