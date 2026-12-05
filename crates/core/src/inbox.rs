//! Directory scanning: what the file tree lists and what quick open can find.
//!
//! Two different questions with two different shapes. The tree lists one directory at
//! a time, so it is exact and unbounded in depth. Quick open ranks a catalog collected
//! at startup, so it is bounded (depth, budgets) but answers a keystroke instantly;
//! pasting a complete path is the escape hatch for anything the scan never saw.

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

/// Collect everything this window can display: Markdown, plain text and source code.
///
/// Reports and the two line-oriented kinds get separate budgets, so a directory
/// of dumps cannot crowd the reports out of quick open. The kinds keep their order
/// in the result -- reports, then plain text, then source -- because that is the
/// order a palette opened with nothing typed shows.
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

    // Sorted inside each kind, not across them: sorting the whole list would put a
    // `.rs` before the report that talks about it the moment the names say so,
    // which is exactly the order quick open's empty query must not have.
    let mut out = sorted_unique(found.markdown);
    out.extend(sorted_unique(found.plain));
    out.extend(sorted_unique(found.code));
    out
}

fn sorted_unique(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths.dedup();
    paths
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

/// One row of the sidebar tree: a folder to expand, or a file to open.
#[derive(Debug, Clone)]
pub struct Node {
    /// What the row says
    pub name: String,
    /// What to open (a file) or to list (a folder)
    pub path: PathBuf,
    pub is_dir: bool,
    /// A report that changed since it was last shown
    pub unread: bool,
}

/// List one directory for the tree: subfolders first, then the files this window can
/// open, each alphabetical.
///
/// One level at a time, deliberately. A tree built from the startup scan would be
/// wrong the moment an agent writes a file, and making that scan deep enough for any
/// repository would cost the startup time this window does not have to spend.
///
/// `seen` is what makes the unread dot mean "a report changed since you last looked
/// at it": the flat inbox that used to carry that dot is gone, the signal is not.
pub fn children(
    dir: &Path,
    seen: &std::collections::HashMap<PathBuf, std::time::SystemTime>,
) -> Vec<Node> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut dirs: Vec<Node> = Vec::new();
    let mut files: Vec<Node> = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        // Dot files and dot folders are configuration and VCS internals, not reading
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();

        if path.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            dirs.push(Node {
                name,
                path,
                is_dir: true,
                unread: false,
            });
            continue;
        }

        // Only what this window can display: a row that opens into mojibake is worse
        // than no row
        if !is_displayable(&path) {
            continue;
        }
        let unread = is_markdown(&path)
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .map(|mtime| seen.get(&path).map(|seen_at| mtime > *seen_at).unwrap_or(true))
                .unwrap_or(false);
        files.push(Node {
            name,
            path,
            is_dir: false,
            unread,
        });
    }

    // Folders first, then files, each by name -- the order every file tree uses
    dirs.sort_by_cached_key(|n| n.name.to_lowercase());
    files.sort_by_cached_key(|n| n.name.to_lowercase());
    dirs.extend(files);
    dirs
}

/// Is this character the start of a word inside a path?
///
/// The boundary a fuzzy match wants to land on: after a separator, not mid-word.
fn is_boundary(c: char) -> bool {
    matches!(c, '/' | '\\' | '_' | '-' | '.' | ' ')
}

/// Score one candidate against a query, the way the palette filters.
///
/// Subsequence semantics -- `csplain` matches `crates/core/src/plain.rs` -- with the
/// bonuses a path search wants: a character at the start of a segment beats one in
/// the middle of a word, a run of consecutive characters beats the same characters
/// scattered, an exact-case match is worth a little more than a case-folded one, and
/// a match that starts inside the file name beats one that lives in the folders.
///
/// Scanning left to right for each query character is enough here: the query is a few
/// characters long, the candidates are paths, and the bonuses reward the positions a
/// reader would have picked anyway. The returned positions are character indices into
/// `candidate`, which is exactly what the palette highlights.
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<(i32, Vec<usize>)> {
    let wanted: Vec<char> = query.chars().collect();
    score_chars(&wanted, candidate)
}

/// [`fuzzy_score`] with the query already split into characters.
///
/// `match_paths` ranks thousands of candidates against one query, so the query is
/// split once instead of once per candidate.
fn score_chars(wanted: &[char], candidate: &str) -> Option<(i32, Vec<usize>)> {
    if wanted.is_empty() {
        return Some((0, Vec::new()));
    }
    // A character is at least one byte, so a shorter candidate cannot match whatever
    // it is made of. This rejects most of a large catalog before it is even decoded.
    if candidate.len() < wanted.len() {
        return None;
    }
    let chars: Vec<char> = candidate.chars().collect();
    if chars.len() < wanted.len() {
        return None;
    }

    let mut score = 0;
    let mut positions: Vec<usize> = Vec::with_capacity(wanted.len());
    let mut previous: Option<usize> = None;

    for want in wanted {
        let from = previous.map(|p| p + 1).unwrap_or(0);
        let at = (from..chars.len()).find(|&i| chars[i].eq_ignore_ascii_case(want))?;

        score += 1;
        if at == 0 || is_boundary(chars[at - 1]) {
            score += 8;
        }
        if previous.map(|p| p + 1) == Some(at) {
            score += 6;
        }
        if chars[at] == *want {
            score += 1;
        }
        positions.push(at);
        previous = Some(at);
    }

    // The file name is what a quick-open query is usually about, so a match that
    // starts in it outranks one that only touches the folders above it.
    let name_start = chars
        .iter()
        .rposition(|c| *c == '/')
        .map(|i| i + 1)
        .unwrap_or(0);
    if positions[0] >= name_start {
        score += 10;
    }

    Some((score, positions))
}

/// One ranked quick-open row.
pub struct Hit<'a> {
    pub path: &'a PathBuf,
    pub score: i32,
    /// Character indices into the label passed in for this file
    pub positions: Vec<usize>,
}

/// Rank the catalog against a query and keep the best `limit`.
///
/// `labels[i]` is how `files[i]` is shown -- root-relative, forward slashes -- so the
/// positions a hit carries index the very string the palette draws. An empty query
/// keeps the catalog's own order (reports, then logs, then source), which is what a
/// palette opened with no typing should show.
pub fn match_paths<'a>(
    files: &'a [PathBuf],
    labels: &[String],
    query: &str,
    limit: usize,
) -> Vec<Hit<'a>> {
    let query = query.trim();
    if query.is_empty() {
        return files
            .iter()
            .take(limit)
            .map(|path| Hit {
                path,
                score: 0,
                positions: Vec::new(),
            })
            .collect();
    }

    let mut hits: Vec<(i32, usize, &'a PathBuf, Vec<usize>)> = Vec::new();
    let wanted: Vec<char> = query.chars().collect();
    for (i, path) in files.iter().enumerate() {
        let Some(label) = labels.get(i) else {
            continue;
        };
        if let Some((score, positions)) = score_chars(&wanted, label) {
            hits.push((score, label.chars().count(), path, positions));
        }
    }

    // Score first, then the shorter label (a flatter tree), then the path itself so
    // the order is stable between keystrokes
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(b.2)));
    hits.into_iter()
        .take(limit)
        .map(|(score, _, path, positions)| Hit {
            path,
            score,
            positions,
        })
        .collect()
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

    /// Build a catalog and its labels the way `main` does: labels are what the
    /// palette draws, so hits can be checked against them directly.
    fn catalog(paths: &[&str]) -> (Vec<PathBuf>, Vec<String>) {
        let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let labels: Vec<String> = files
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        (files, labels)
    }

    #[test]
    fn match_prefers_basename_hits() {
        let (files, labels) = catalog(&[
            "docs/notes/audit.md",
            "reports/audit-2026.md",
            "other.md",
        ]);
        let got = match_paths(&files, &labels, "audit", 10);
        assert_eq!(got.len(), 2, "only the two files that mention audit");
        assert!(
            got[0].path.to_string_lossy().contains("audit"),
            "the file name wins over a folder-only hit"
        );
    }

    #[test]
    fn match_returns_all_when_query_empty() {
        let (files, labels) = catalog(&["a.md", "b.md"]);
        assert_eq!(match_paths(&files, &labels, "", 10).len(), 2);
        assert_eq!(match_paths(&files, &labels, "   ", 1).len(), 1);
    }

    #[test]
    fn match_is_case_insensitive() {
        let (files, labels) = catalog(&["Reports/AUDIT.md"]);
        assert_eq!(match_paths(&files, &labels, "audit", 10).len(), 1);
    }

    #[test]
    fn match_returns_nothing_when_absent() {
        let (files, labels) = catalog(&["a.md"]);
        assert!(match_paths(&files, &labels, "zzz", 10).is_empty());
    }

    #[test]
    fn a_fuzzy_query_matches_a_subsequence_and_says_where() {
        // VS Code's quick open answers `csplain` with `crates/core/src/plain.rs`
        let (score, positions) =
            fuzzy_score("csplain", "crates/core/src/plain.rs").expect("a subsequence");
        assert!(score > 0);
        assert_eq!(positions.len(), 7, "one position per query character");
        // The positions are what the palette highlights, so they must index the label
        let label: Vec<char> = "crates/core/src/plain.rs".chars().collect();
        let hit: String = positions.iter().map(|i| label[*i]).collect();
        assert_eq!(hit.to_lowercase(), "csplain");
    }

    #[test]
    fn a_word_start_beats_a_letter_in_the_middle_of_it() {
        // `pl` at the start of `plain` outranks the same two letters inside `apple`
        let (start, _) = fuzzy_score("pl", "src/plain.rs").unwrap();
        let (middle, _) = fuzzy_score("pl", "src/apple.rs").unwrap();
        assert!(start > middle, "{start} should beat {middle}");
    }

    #[test]
    fn a_consecutive_run_beats_scattered_letters() {
        let (scattered, _) = fuzzy_score("abc", "src/axbxc.rs").unwrap();
        let (run, _) = fuzzy_score("abc", "src/abc.rs").unwrap();
        assert!(run > scattered, "{run} should beat {scattered}");
    }

    #[test]
    fn a_separated_initialism_still_matches() {
        // `abc` should find `a-b-c` even though the letters are not adjacent: each one
        // starts a word, which is exactly what the boundary bonus is for
        let (initials, _) = fuzzy_score("abc", "src/a-b-c.rs").unwrap();
        let (middles, _) = fuzzy_score("abc", "src/xabcx.rs").unwrap();
        assert!(initials > middles, "{initials} should beat {middles}");
    }

    #[test]
    fn a_file_name_hit_beats_a_folder_hit() {
        let (in_name, _) = fuzzy_score("plain", "src/plain.rs").unwrap();
        let (in_folder, _) = fuzzy_score("plain", "plain/src/main.rs").unwrap();
        assert!(in_name > in_folder, "{in_name} should beat {in_folder}");
    }

    #[test]
    fn fuzzy_positions_land_on_the_real_characters() {
        let (_, positions) = fuzzy_score("ab", "src/ab.rs").unwrap();
        assert_eq!(positions, vec![4, 5]);
        assert!(fuzzy_score("ba", "src/ab.rs").is_none(), "order matters");
        assert!(
            fuzzy_score("abcd", "src/ab.rs").is_none(),
            "missing characters"
        );
    }

    #[test]
    fn ranking_is_stable_between_keystrokes() {
        let (files, labels) = catalog(&["b/report.md", "a/report.md"]);
        let got = match_paths(&files, &labels, "report", 10);
        assert_eq!(got.len(), 2);
        // Same score and length: the path breaks the tie, so the list does not shuffle
        assert!(got[0].path < got[1].path);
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
        let root = scratch("scan-test");
        std::fs::create_dir_all(root.join("logs")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();

        std::fs::write(root.join("report.md"), "# report\n").unwrap();
        std::fs::write(root.join("logs/run.log"), "INFO ok\n").unwrap();
        std::fs::write(root.join("logs/tail.txt"), "text\n").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(root.join("shot.png"), [0x89u8, b'P', b'N', b'G']).unwrap();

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

        // The kinds keep their order: this is what an empty quick open lists first,
        // so a source tree must not push the reports down the list
        let tail: Vec<String> = all
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            tail,
            vec!["report.md", "run.log", "tail.txt", "Cargo.toml", "main.rs"],
            "reports, then plain text, then source; alphabetical inside each kind"
        );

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
    fn children_lists_folders_first_then_openable_files() {
        use std::collections::HashMap;
        use std::time::{Duration, SystemTime};

        let root = scratch("tree-test");
        std::fs::create_dir_all(root.join("zeta")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap(); // a build dir, skipped
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("report.md"), "# report\n").unwrap();
        std::fs::write(root.join("run.log"), "INFO ok\n").unwrap();
        std::fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("shot.png"), [0x89u8, b'P', b'N', b'G']).unwrap();
        std::fs::write(root.join(".hidden.md"), "# hidden\n").unwrap();
        std::fs::write(root.join("target/build.md"), "# build\n").unwrap();
        std::fs::write(root.join("zeta/a.md"), "# a\n").unwrap();

        // Every report counts as read: `seen` is in the future
        let later = SystemTime::now() + Duration::from_secs(5);
        let mut seen = HashMap::new();
        seen.insert(root.join("report.md"), later);

        let nodes = children(&root, &seen);
        let names: Vec<&str> = nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["zeta", "main.rs", "report.md", "run.log"],
            "folders first, then files, each alphabetical; the image, the dotfile \
             and the build directory are not rows"
        );
        assert!(nodes[0].is_dir, "zeta is a folder to expand");
        assert!(!nodes[1].is_dir);

        // The unread dot: a report newer than the version last shown
        let report = nodes.iter().find(|n| n.name == "report.md").unwrap();
        assert!(!report.unread, "seen at or after its mtime means read");
        let nodes = children(&root, &HashMap::new());
        assert!(
            nodes.iter().find(|n| n.name == "report.md").unwrap().unread,
            "a report nobody has opened is unread"
        );
        assert!(
            !nodes.iter().find(|n| n.name == "main.rs").unwrap().unread,
            "only reports carry the dot; source is not a report"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
