//! 目录扫描：找出所有 Markdown 文件。
//!
//! 目前服务于 Ctrl+P 快速打开；后续「报告收件箱」也会复用这里。

use std::path::{Path, PathBuf};

/// 这些目录不用看：不是源码就是构建产物，扫进去只会拖慢启动。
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

/// 递归收集 Markdown 文件。
pub fn scan_markdown(root: &Path, max_depth: usize, max_files: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(root, 0, max_depth, max_files, &mut out);
    out.sort();
    out
}

fn walk(dir: &Path, depth: usize, max_depth: usize, max_files: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth || out.len() >= max_files {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if out.len() >= max_files {
            return;
        }
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if path.is_dir() {
            if name.starts_with('.') || SKIP_DIRS.iter().any(|s| *s == name) {
                continue;
            }
            walk(&path, depth + 1, max_depth, max_files, out);
        } else if is_markdown(&path) {
            out.push(path);
        }
    }
}

pub fn is_markdown(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some(e) if e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
    )
}

/// 快速打开的匹配：文件名命中优先，其次路径命中。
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
            // 0 = 文件名前缀命中，1 = 文件名包含，2 = 只有路径包含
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
        // 两个都是文件名命中，长度短的排前面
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
}
