//! 文件监听 + 防抖。
//!
//! 两个必须处理好的现实问题：
//!   1. agent 可能用「写临时文件 + rename」的原子替换 → 我们收到的是
//!      Remove/Create 而不是 Modify，所以**监听父目录**比监听文件本身可靠；
//!   2. 一次保存会连发好几个事件 → 必须防抖，否则每写一个字都要解析一遍。

use notify::{Event, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// 防抖窗口：停止收到事件后等这么久才真正触发。
const QUIET: Duration = Duration::from_millis(150);

/// 关键：连续写入时（agent 每几十毫秒写一次），「等到静默」永远不会发生。
/// 必须给合并窗口封顶，否则界面会在整个写入期间冻住 —— 这恰恰是最该"活"的时候。
const MAX_COALESCE: Duration = Duration::from_millis(400);

/// 在后台线程里监听 `target`（文件或其所在目录），防抖后调用 `on_change`。
///
/// 监听器本身被移进后台线程保活，函数的返回值即可丢弃。
pub fn spawn_debounced<F>(target: &Path, on_change: F) -> notify::Result<()>
where
    F: Fn() + Send + 'static,
{
    spawn(target, false, on_change)
}

/// 递归版本：用于监听整个报告目录，发现新出现的报告。
pub fn spawn_debounced_recursive<F>(target: &Path, on_change: F) -> notify::Result<()>
where
    F: Fn() + Send + 'static,
{
    spawn(target, true, on_change)
}

fn spawn<F>(target: &Path, recursive: bool, on_change: F) -> notify::Result<()>
where
    F: Fn() + Send + 'static,
{
    let (tx, rx) = channel::<Event>();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(ev) = res {
            // 接收端可能已退出（程序关闭），忽略发送失败
            let _ = tx.send(ev);
        }
    })?;

    // 监听父目录而不是文件：这样哪怕文件被 rename 替换掉也还能收到事件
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
            // 把 watcher 移进线程：它一旦被 drop，事件流就断了
            let _alive = watcher;

            loop {
                match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(ev) => {
                        if !interesting(&ev, want_file.as_deref()) {
                            continue;
                        }
                        // 合并突发事件：静默 150ms 就收手，
                        // 但无论如何不超过 400ms —— 持续写入时也要定期刷新画面。
                        let start = Instant::now();
                        loop {
                            let elapsed = start.elapsed();
                            if elapsed >= MAX_COALESCE {
                                break;
                            }
                            let wait = QUIET.min(MAX_COALESCE - elapsed);
                            if rx.recv_timeout(wait).is_err() {
                                break; // 静默了，或者通道断了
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

fn interesting(ev: &Event, want_file: Option<&std::ffi::OsStr>) -> bool {
    use notify::EventKind;

    match ev.kind {
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any => {}
        _ => return false,
    }

    // 事件可能不带路径（某些平台的部分事件类型）
    if ev.paths.is_empty() {
        return true;
    }

    ev.paths.iter().any(|p| {
        // 临时文件通常以 .tmp / ~ 结尾，忽略掉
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
                // rename 替换的场景下，目标文件可能一时不匹配，用扩展名兜底
                    || (is_markdown(p) && p.file_name() == Some(want))
            }
            None => is_markdown(p),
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
        assert!(!interesting(&e, None));
    }

    #[test]
    fn accepts_markdown_create() {
        let e = ev(
            notify::EventKind::Create(CreateKind::File),
            vec!["reports/a.md"],
        );
        assert!(interesting(&e, None));
    }

    #[test]
    fn ignores_temp_files() {
        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec![".a.md.tmp"],
        );
        assert!(!interesting(&e, None));
    }

    #[test]
    fn filters_by_target_filename() {
        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec!["dir/other.md"],
        );
        assert!(!interesting(&e, Some(OsStr::new("target.md"))));

        let e = ev(
            notify::EventKind::Modify(ModifyKind::Any),
            vec!["dir/target.md"],
        );
        assert!(interesting(&e, Some(OsStr::new("target.md"))));
    }
}
