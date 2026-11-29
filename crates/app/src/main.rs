//! mdv —— 面向 agent 工作流的 Markdown 报告阅读器。
//!
//! 只做三件事：
//!   1. 把一个 .md 文件渲染得好看；
//!   2. 文件在变化时，按块增量更新，且**不打断阅读**；
//!   3. 选中一段文字，按 y 复制成 `@path:行号` 引用，粘回给 agent。

mod web;

use anyhow::Result;
use mdv_core::doc::Doc;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

/// 从后台线程投递到 UI 线程的事件。
enum UserEvent {
    /// 文件内容变了（已防抖）
    Changed,
    /// 前端 postMessage 过来的消息体（JSON）
    Ipc(String),
}

fn main() -> Result<()> {
    let target = resolve_target();
    let mut doc = match target.as_ref() {
        Some(p) => match Doc::open(p) {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("无法打开 {}: {e}", p.display());
                None
            }
        },
        None => None,
    };

    let mut builder = EventLoopBuilder::<UserEvent>::with_user_event();
    let event_loop = builder.build();

    let window = WindowBuilder::new()
        .with_title(title_of(doc.as_ref()))
        .with_inner_size(LogicalSize::new(1180.0, 900.0))
        .with_min_inner_size(LogicalSize::new(520.0, 360.0))
        .build(&event_loop)?;

    // IPC：JS → Rust。转发到事件循环，保证所有文档状态只在 UI 线程被碰。
    let ipc_proxy = event_loop.create_proxy();
    let webview = WebViewBuilder::new()
        .with_html(web::page())
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .build(&window)?;

    // 监听：后台线程 → 事件循环
    if let Some(path) = target.as_ref() {
        let watch_proxy = event_loop.create_proxy();
        if let Err(e) = mdv_core::watch::spawn_debounced(path, move || {
            let _ = watch_proxy.send_event(UserEvent::Changed);
        }) {
            eprintln!("监听失败（仍可阅读，只是不会自动刷新）: {e}");
        }
    }

    let mut clipboard = arboard::Clipboard::new().ok();

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }

            Event::UserEvent(UserEvent::Changed) => {
                let Some(d) = doc.as_mut() else { return };
                match d.reload_from_disk() {
                    Ok(Some(patch)) => {
                        if debug_on() {
                            eprintln!(
                                "patch rev={} total={} ops={:?}",
                                patch.rev,
                                patch.total,
                                patch.ops
                            );
                        }
                        let js = format!("window.mdv.patch({})", js_of(&patch));
                        push(&webview, &js);
                        window.set_title(&title_of(Some(d)));
                    }
                    Ok(None) => {
                        if debug_on() {
                            eprintln!("changed but no-op (len={} mtime unchanged?)", d.last_len);
                        }
                    }
                    Err(e) => eprintln!("重载失败: {e}"),
                }
            }

            Event::UserEvent(UserEvent::Ipc(body)) => {
                let value: serde_json::Value = match serde_json::from_str(&body) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("IPC 解析失败: {e}");
                        return;
                    }
                };
                match value.get("cmd").and_then(|c| c.as_str()) {
                    Some("ready") => push(&webview, &open_js(doc.as_ref())),
                    Some("resync") => push(&webview, &open_js(doc.as_ref())),
                    Some("reload") => {
                        if let Some(d) = doc.as_mut() {
                            if let Ok(Some(patch)) = d.reload_from_disk() {
                                push(&webview, &format!("window.mdv.patch({})", js_of(&patch)));
                            }
                        }
                    }
                    Some("copy") => {
                        // 剪贴板放在 Rust 侧：with_html 载入的页面是 about:blank 源，
                        // navigator.clipboard 不一定可用。
                        let text = value
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or_default()
                            .to_string();
                        let msg = match clipboard.as_mut().map(|c| c.set_text(text)) {
                            Some(Ok(())) => "已复制引用，粘回给 agent 即可",
                            _ => "复制失败（剪贴板不可用）",
                        };
                        push(
                            &webview,
                            &format!("window.mdv.toast({})", js_string(msg)),
                        );
                    }
                    Some("quote") => {
                        // 行号由 Rust 用当前文档状态权威地查，
                        // 前端只报「第几块」——这样行号永远不会过期。
                        let idx = value
                            .get("index")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as usize);
                        let sel = value.get("text").and_then(|t| t.as_str()).unwrap_or_default();

                        let payload = match (doc.as_ref(), idx) {
                            (Some(d), Some(i)) if i < d.blocks.len() => {
                                let b = &d.blocks[i];
                                mdv_core::quote::build(
                                    &display_path(&d.path),
                                    b.line_start,
                                    b.line_end,
                                    sel,
                                )
                            }
                            _ => sel.to_string(),
                        };

                        let msg = match clipboard.as_mut().map(|c| c.set_text(payload)) {
                            Some(Ok(())) => "已复制引用，粘回给 agent 即可",
                            _ => "复制失败（剪贴板不可用）",
                        };
                        push(
                            &webview,
                            &format!("window.mdv.toast({})", js_string(msg)),
                        );
                    }
                    Some(other) => eprintln!("未知 IPC 命令: {other}"),
                    None => {}
                }
            }

            _ => {}
        }
    });
}

fn push(webview: &wry::WebView, js: &str) {
    if let Err(e) = webview.evaluate_script(js) {
        eprintln!("evaluate_script 失败: {e}");
    }
}

/// `MDV_DEBUG=1` 时把每次增量更新打到 stderr，用来诊断「画面为什么没动」。
fn debug_on() -> bool {
    std::env::var_os("MDV_DEBUG").is_some()
}

fn open_js(doc: Option<&Doc>) -> String {
    let Some(d) = doc else {
        return String::from("window.mdv.empty()");
    };
    let payload = serde_json::json!({
        "path": display_path(&d.path),
        "title": &d.title,
        "rev": d.rev,
        "blocks": d.blocks_html(),
        "tailDraft": d.tail_draft,
    });
    format!("window.mdv.open({})", js_of(&payload))
}

fn title_of(doc: Option<&Doc>) -> String {
    match doc {
        Some(d) => format!("{} — mdv", d.title),
        None => String::from("mdv"),
    }
}

/// Windows 路径统一成正斜杠，这样 `@path:行号` 粘给 agent 时更通用。
fn display_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

fn js_of<T: serde::Serialize>(v: &T) -> String {
    // JSON 是合法的 JS 表达式，但 U+2028/U+2029 在老引擎里会断行，转义掉更稳
    serde_json::to_string(v)
        .unwrap_or_else(|_| String::from("null"))
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn js_string<S: AsRef<str>>(s: S) -> String {
    js_of(&s.as_ref())
}

/* ---------------- 目标文件解析 ---------------- */

fn resolve_target() -> Option<PathBuf> {
    match std::env::args().nth(1) {
        Some(arg) => {
            let p = PathBuf::from(arg);
            if p.is_file() {
                Some(p)
            } else if p.is_dir() {
                newest_markdown(&p)
            } else {
                eprintln!("路径不存在: {}", p.display());
                None
            }
        }
        None => newest_markdown(Path::new(".")),
    }
}

/// 目录里最近修改的那个 Markdown —— 无参数启动时直接读刚出的报告。
fn newest_markdown(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    let entries = std::fs::read_dir(dir).ok()?;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_md = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some(e) if e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
        );
        if !is_md {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, path));
        }
    }

    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_path_uses_forward_slashes() {
        let p = Path::new(r"C:\r\audit.md");
        assert_eq!(display_path(p), "C:/r/audit.md");
    }

    #[test]
    fn js_string_escapes_quotes() {
        assert_eq!(js_string("a\"b"), r#""a\"b""#);
    }
}
