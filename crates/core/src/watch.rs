//! File watching plus debouncing.
//!
//! Two real-world problems that must be handled:
//!   1. an agent may write a temp file and rename it over the target, which surfaces as
//!      Remove/Create instead of Modify, so watching the **parent directory** beats watching the file;
//!   2. one save fires several events, so we must coalesce or parse on every keystroke.

use notify::{Event, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Quiet window: fire only after this long without new events.
const QUIET: Duration = Duration::from_millis(150);

/// Critical: during continuous writes (an agent writing every few tens of ms) quiet never happens.
/// The coalescing window needs a hard cap, or the UI freezes for the whole write, exactly when it should feel live.
const MAX_COALESCE: Duration = Duration::from_millis(400);

/// Watch `target` (a file or its directory) on a background thread and call `on_change` after coalescing.
///
/// The watcher itself is moved into the thread to stay alive; the return value can be dropped.
pub fn spawn_debounced<F>(target: &Path, on_change: F) -> notify::Result<()>
where
    F: Fn() + Send + 'static,
{
    spawn(target, false, true, on_change)
}

/// Recursive variant, used to notice reports appearing anywhere in the tree.
pub fn spawn_debounced_recursive<F>(target: &Path, on_change: F) -> notify::Result<()>
where
    F: Fn() + Send + 'static,
{
    spawn(target, true, true, on_change)
}

/// Recursive and **not** limited to Markdown.
///
/// Diff mode cares about every file in the repository, so the extension filter
/// that makes the inbox quiet would make it stale. `.git` internals are still
/// ignored: `git diff` itself touches them, and reacting to that would loop.
pub fn spawn_debounced_recursive_all<F>(target: &Path, on_change: F) -> notify::Result<()>
where
    F: Fn() + Send + 'static,
{
    spawn(target, true, false, on_change)
}

fn spawn<F>(target: &Path, recursive: bool, markdown_only: bool, on_change: F) -> notify::Result<()>
where
    F: Fn() + Send + 'static,
{
    let (tx, rx) = channel::<Event>();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(ev) = res {
            // The receiver may be gone (app shutting down); ignore send failures
            let _ = tx.send(ev);
        }
    })?;

    // Watch the parent directory rather than the file, so a rename-and-replace still produces events
    let watch_root: PathBuf = if target.is_dir() {
        target.to_path_buf()
    } else {
        target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    };

    let want_file: Option<std::ffi::OsString> = if target.is_file() || !target.is_dir() {
        target.file_name().map(|n| n.to_os_string())
    } else {
        None
    };

    watcher.watch(
        &watch_root,
        if recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        },
    )?;

    std::thread::Builder::new()
        .name("mdv-watch".into())
        .spawn(move || {
            // Move the watcher into the thread: dropping it would end the event stream
            let _alive = watcher;

            loop {
                match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(ev) => {
                        if !interesting(&ev, want_file.as_deref(), markdown_only) {
                            continue;
                        }
                        // Coalesce the burst: stop after 150ms of quiet,
                        // but never wait more than 400ms, so continuous writes still refresh the view.
                        let start = Instant::now();
                        loop {
                            let elapsed = start.elapsed();
                            if elapsed >= MAX_COALESCE {
                                break;
                            }
                            let wait = QUIET.min(MAX_COALESCE - elapsed);
                            if rx.recv_timeout(wait).is_err() {
                                break; // went quiet, or the channel closed
                            }
                        }
                        on_change();
                    }
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .map_err(|e| notify::Error::generic(&e.to_string()))?;

    Ok(())
}

fn interesting(ev: &Event, want_file: Option<&std::ffi::OsStr>, markdown_only: bool) -> bool {
    use notify::EventKind;

    match ev.kind {
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any => {}
        _ => return false,
    }

    // Some event kinds carry no path on some platforms
    if ev.paths.is_empty() {
        return true;
    }

    ev.paths.iter().any(|p| {
        // `.git` churns constantly and reacting to it would feed back into git itself
        if p.components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case(".git"))
        {
            return false;
        }

        // Ignore temp files, which usually end in .tmp or ~
        let is_tempish = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.starts_with('.') || n.ends_with('~') || n.ends_with(".tmp"))
            .unwrap_or(false);
        if is_tempish {
            return false;
        }

        match want_file {
            Some(want) => {
                p.file_name() == Some(want)
                // During a rename-replace the name may briefly not match; fall back to the extension
                    || (is_markdown(p) && p.file_name() == Some(want))
            }
            None => !markdown_only || is_markdown(p),
        }
    })
}

fn is_markdown(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some(e) if e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, ModifyKind};
    use std::ffi::OsStr;

    fn ev(kind: notify::EventKind, paths: Vec<&str>) -> Event {
        Event {
            kind,
            paths: paths.into_iter().map(PathBuf::from).collect(),
            attrs: Default::default(),
        }
    }

    #[test]
    fn ignores_non_markdown() {
        let e = ev(notify::EventKind::Modify(ModifyKind::Any), vec!["a.txt"]);
        assert!(!interesting(&e, None, true));
    }

    #[test]
    fn accepts_markdown_create() {
        let e = ev(
            notify::EventKind::Create(CreateKind::File),
            vec!["reports/a.md"],
        );
        assert!(interesting(&e, None, true));
    }

    #[test]
    fn ignores_temp_files() {
        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec![".a.md.tmp"],
        );
        assert!(!interesting(&e, None, true));
    }

    #[test]
    fn unfiltered_mode_accepts_any_extension() {
        let e = ev(notify::EventKind::Modify(ModifyKind::Any), vec!["main.go"]);
        assert!(!interesting(&e, None, true), "markdown-only mode ignores it");
        assert!(interesting(&e, None, false), "diff mode must not");
    }

    #[test]
    fn git_internals_are_always_ignored() {
        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec![".git/index"],
        );
        assert!(!interesting(&e, None, false), "reacting to .git would loop");

        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec!["repo/.git/refs/heads/main"],
        );
        assert!(!interesting(&e, None, false));
    }

    #[test]
    fn filters_by_target_filename() {
        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec!["dir/other.md"],
        );
        assert!(!interesting(&e, Some(OsStr::new("target.md")), true));

        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec!["dir/target.md"],
        );
        assert!(interesting(&e, Some(OsStr::new("target.md")), true));
    }
}
