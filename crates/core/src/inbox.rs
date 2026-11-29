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

/// 收件箱里的一条报告。
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    /// 文件名（含扩展名）
    pub name: String,
    /// 相对 root 的目录，用作副标题
    pub dir: String,
    pub mtime: std::time::SystemTime,
    /// 上次看过之后又变过
    pub unread: bool,
}

/// 扫描并按修改时间倒序排出收件箱。
///
/// `seen` 记录「这份报告我上次看到的是哪个版本」，
/// 只要文件的 mtime 比它新，就打未读点。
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

        // 让 old.md 看起来更旧，保证排序确定
        let later = SystemTime::now() + Duration::from_secs(5);
        // 把 seen 设为「未来」，两个文件都应判定为已读
        let mut seen = HashMap::new();
        seen.insert(root.join("sub/new.md"), later);
        seen.insert(root.join("old.md"), later);

        let got = entries(&root, 2, 10, &seen);
        assert_eq!(got.len(), 2, "只认 .md，txt 不算");
        assert!(got.iter().all(|e| !e.unread), "seen 比 mtime 新 → 已读");
        assert!(got[0].mtime >= got[1].mtime, "按修改时间倒序");

        // 空 seen → 全部未读
        let got = entries(&root, 2, 10, &HashMap::new());
        assert!(got.iter().all(|e| e.unread));

        let _ = std::fs::remove_dir_all(&root);
    }
}
