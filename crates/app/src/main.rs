//! mdv —— 面向 agent 工作流的 Markdown 报告阅读器。
//!
//! 只做四件事：
//!   1. 把一个 .md 文件渲染得好看；
//!   2. 文件在变化时，按块增量更新，且**不打断阅读**；
//!   3. 多个报告用标签页并排开工（操作习惯对齐 VS Code）；
//!   4. 选中一段文字，按 y 复制成 `@path:行号` 引用，粘回给 agent。

mod single;
mod web;

use anyhow::Result;
use clap::Parser;
use mdv_core::doc::Doc;
use mdv_core::inbox;
use mdv_core::patch::Patch;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

/// 快速打开的扫描深度与文件数上限 —— 够用，且不会在巨型仓库里卡住启动。
const SCAN_DEPTH: usize = 4;
const SCAN_LIMIT: usize = 3000;
/// 收件箱最多列这么多份
const INBOX_LIMIT: usize = 60;

/// 从后台线程投递到 UI 线程的事件。
enum UserEvent {
    /// 某个文件的内容变了（已防抖）
    Changed(PathBuf),
    /// 前端 postMessage 过来的消息体（JSON）
    Ipc(String),
    /// 另一个 mdv 进程把手上的文件交接过来了（空列表 = 只是叫我把窗口拿到前面）
    OpenPaths(Vec<PathBuf>),
    /// 报告目录里有增删（用于刷新收件箱）
    DirChanged,
}

struct Tab {
    id: u64,
    doc: Doc,
}

struct App {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    /// 已经起了监听的文件，避免重复监听
    watched: HashSet<PathBuf>,
    /// 快速打开用的候选清单
    catalog: Vec<PathBuf>,
    /// 扫描根目录（显示相对路径用）
    root: PathBuf,
    /// 每份报告「我上次看到的是哪个版本」，比它新就是未读
    seen: HashMap<PathBuf, SystemTime>,
    /// 收件箱内容（按 mtime 倒序）
    entries: Vec<mdv_core::Entry>,
}

impl App {
    fn new(root: PathBuf, catalog: Vec<PathBuf>) -> Self {
        App {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            watched: HashSet::new(),
            catalog,
            root,
            seen: HashMap::new(),
            entries: Vec::new(),
        }
    }

    /// 重扫目录，刷新收件箱。
    fn refresh_inbox(&mut self) {
        self.entries = mdv_core::entries(&self.root, SCAN_DEPTH, INBOX_LIMIT, &self.seen);
    }

    /// 记下「这份报告我看到过了」。
    fn mark_seen(&mut self, path: &Path) {
        if let Ok(meta) = std::fs::metadata(path) {
            if let Ok(mtime) = meta.modified() {
                self.seen.insert(path.to_path_buf(), mtime);
            }
        }
    }

    fn active_doc(&self) -> Option<&Doc> {
        self.tabs.get(self.active).map(|t| &t.doc)
    }

    fn active_id(&self) -> Option<u64> {
        self.tabs.get(self.active).map(|t| t.id)
    }

    /// 打开（或聚焦已有的）一份报告，返回是否新建。
    fn open(&mut self, path: PathBuf) -> bool {
        if let Some(idx) = self.tabs.iter().position(|t| t.doc.path == path) {
            self.active = idx;
            return false;
        }
        match Doc::open(&path) {
            Ok(doc) => {
                let id = self.next_id;
                self.next_id += 1;
                self.tabs.push(Tab { id, doc });
                self.active = self.tabs.len() - 1;
                true
            }
            Err(e) => {
                eprintln!("无法打开 {}: {e}", path.display());
                false
            }
        }
    }

    fn index_of_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn close(&mut self, id: u64) {
        if let Some(idx) = self.index_of_id(id) {
            self.tabs.remove(idx);
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len().saturating_sub(1);
            } else if idx < self.active {
                self.active -= 1;
            }
        }
    }

    fn activate(&mut self, id: u64) {
        if let Some(idx) = self.index_of_id(id) {
            self.active = idx;
        }
    }

    /// 切到下一个/上一个标签（Ctrl+Tab 的循环语义）。
    fn cycle(&mut self, forward: bool) {
        if self.tabs.is_empty() {
            return;
        }
        let n = self.tabs.len();
        self.active = if forward {
            (self.active + 1) % n
        } else {
            (self.active + n - 1) % n
        };
    }

    fn tab_id_for_path(&self, path: &Path) -> Option<u64> {
        self.tabs
            .iter()
            .find(|t| t.doc.path == path)
            .map(|t| t.id)
    }
}

/// 命令行接口。`--version` / `--help` 由 clap 直接处理，不会走到开窗口。
#[derive(clap::Parser)]
#[command(
    name = "mdv",
    version,
    about = "面向 agent 工作流的 Markdown 报告阅读器",
    after_help = "已在运行时，再次执行会把文件交给已开的窗口，不会弹新窗。"
)]
struct Cli {
    /// 要打开的 Markdown 文件（可给多个）；给目录则打开其中最新的一份
    #[arg(value_name = "PATH")]
    paths: Vec<PathBuf>,
}

fn main() -> Result<()> {
    let args = Cli::parse().paths;

    // 命令行上真实存在的文件
    let arg_files: Vec<PathBuf> = args.iter().filter(|p| p.is_file()).cloned().collect();

    // 已经有实例在跑 → 把文件交给它，自己安静退出。
    // 这样 agent 收尾时一句 `mdv report.md`，报告直接出现在正在看的窗口里。
    if single::try_handoff(&arg_files) {
        return Ok(());
    }

    let root = scan_root(&args);
    let catalog = inbox::scan_markdown(&root, SCAN_DEPTH, SCAN_LIMIT);

    let mut app = App::new(root, catalog);

    // 命令行给了几个文件就开几个标签；没给就打开当前目录里最新的那份
    if arg_files.is_empty() {
        if let Some(p) = resolve_target(&args) {
            app.open(p);
        }
    } else {
        for f in arg_files {
            app.open(f);
        }
    }

    // 启动就打开的报告天然算「看过了」，否则自己带着未读点很奇怪
    let opened: Vec<PathBuf> = app.tabs.iter().map(|t| t.doc.path.clone()).collect();
    for p in &opened {
        app.mark_seen(p);
    }

    let mut builder = EventLoopBuilder::<UserEvent>::with_user_event();
    let event_loop = builder.build();

    let window = WindowBuilder::new()
        .with_title("mdv")
        .with_window_icon(app_icon())
        .with_inner_size(LogicalSize::new(1280.0, 920.0))
        .with_min_inner_size(LogicalSize::new(620.0, 380.0))
        .build(&event_loop)?;

    // IPC：JS → Rust。转发到事件循环，保证所有文档状态只在 UI 线程被碰。
    let ipc_proxy = event_loop.create_proxy();
    let webview_builder = WebViewBuilder::new()
        .with_html(web::page())
        .with_devtools(cfg!(debug_assertions))
        // 关掉 WebView2 的浏览器快捷键（Ctrl+P 打印、F5 刷新…），
        // 否则它们会被浏览器层吞掉，页面收不到 —— 我们要的是应用而不是浏览器。
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        });
    #[cfg(target_os = "windows")]
    let webview_builder = {
        use wry::WebViewBuilderExtWindows;
        webview_builder.with_browser_accelerator_keys(false)
    };
    let webview = webview_builder.build(&window)?;

    // 给已打开的标签各起一个监听
    for tab in &app.tabs {
        let path = tab.doc.path.clone();
        let proxy = event_loop.create_proxy();
        let fired = path.clone();
        if let Err(e) = mdv_core::watch::spawn_debounced(&path, move || {
            let _ = proxy.send_event(UserEvent::Changed(fired.clone()));
        }) {
            eprintln!("监听失败（仍可阅读，只是不会自动刷新）: {e}");
        }
    }
    app.watched.extend(app.tabs.iter().map(|t| t.doc.path.clone()));

    // 运行期新开标签时要用它起监听（闭包里拿不到 EventLoop，只能提前持有）
    let changed_proxy = event_loop.create_proxy();

    // 报告目录有增删时刷新收件箱（递归，才看得见新建的子目录）
    let dir_proxy = event_loop.create_proxy();
    if let Err(e) = mdv_core::watch::spawn_debounced_recursive(&app.root, move || {
        let _ = dir_proxy.send_event(UserEvent::DirChanged);
    }) {
        eprintln!("收件箱监听失败（仍可快速打开）: {e}");
    }
    app.refresh_inbox();

    // 单实例转发：后来的 mdv 进程把文件交给我们
    let open_proxy = event_loop.create_proxy();
    if single::spawn_server(move |paths| {
        let _ = open_proxy.send_event(UserEvent::OpenPaths(paths));
    })
    .is_none()
    {
        eprintln!("单实例转发不可用（每次启动都会开新窗口）");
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

            Event::UserEvent(UserEvent::Changed(path)) => {
                let Some(id) = app.tab_id_for_path(&path) else {
                    return;
                };
                let Some(idx) = app.index_of_id(id) else { return };
                let is_active = idx == app.active;

                let patch = match app.tabs[idx].doc.reload_from_disk() {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("重载失败 {}: {e}", path.display());
                        return;
                    }
                };

                if is_active {
                    if let Some(p) = patch {
                        debug_patch(&p);
                        push(&webview, &patch_js(&p));
                    }
                }
                // 正在看的这份就是已读；别的报告变了就在收件箱里打未读点
                if is_active {
                    app.mark_seen(&path);
                }
                app.refresh_inbox();
                push(&webview, &inbox_js(&app));
                // 标题可能变了（agent 改了一级标题），标签栏要跟上
                push(&webview, &state_js(&app));
                window.set_title(&window_title(&app));
            }

            Event::UserEvent(UserEvent::DirChanged) => {
                app.refresh_inbox();
                push(&webview, &inbox_js(&app));
            }

            Event::UserEvent(UserEvent::OpenPaths(paths)) => {
                if paths.is_empty() {
                    // 只是叫我把窗口拿到前面来
                    window.set_visible(true);
                    window.set_focus();
                    return;
                }
                for p in paths {
                    app.open(p.clone());
                    spawn_watch(&mut app, changed_proxy.clone(), &p);
                    app.mark_seen(&p);
                }
                app.refresh_inbox();
                push(&webview, &inbox_js(&app));
                push(&webview, &state_js(&app));
                push(&webview, &open_js(&app));
                window.set_title(&window_title(&app));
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
                    Some("ready") => {
                        app.refresh_inbox();
                        push(&webview, &inbox_js(&app));
                        push(&webview, &state_js(&app));
                        push(&webview, &open_js(&app));
                        window.set_title(&window_title(&app));
                    }

                    Some("open") => {
                        let Some(path) = value.get("path").and_then(|p| p.as_str()) else {
                            return;
                        };
                        let path = PathBuf::from(path);
                        app.open(path.clone());
                        spawn_watch(&mut app, changed_proxy.clone(), &path);
                        app.mark_seen(&path);
                        app.refresh_inbox();
                        push(&webview, &inbox_js(&app));
                        push(&webview, &state_js(&app));
                        push(&webview, &open_js(&app));
                        window.set_title(&window_title(&app));
                    }

                    Some("activate") => {
                        if let Some(id) = value.get("id").and_then(|v| v.as_u64()) {
                            app.activate(id);
                            if let Some(p) = app.active_doc().map(|d| d.path.clone()) {
                                app.mark_seen(&p);
                            }
                            app.refresh_inbox();
                            push(&webview, &inbox_js(&app));
                            push(&webview, &state_js(&app));
                            push(&webview, &open_js(&app));
                            window.set_title(&window_title(&app));
                        }
                    }

                    Some("close") => {
                        if let Some(id) = value.get("id").and_then(|v| v.as_u64()) {
                            app.close(id);
                            push(&webview, &state_js(&app));
                            if !app.tabs.is_empty() {
                                push(&webview, &open_js(&app));
                            }
                            window.set_title(&window_title(&app));
                        }
                    }

                    Some("next") | Some("prev") => {
                        let forward = value.get("cmd").and_then(|c| c.as_str()) == Some("next");
                        app.cycle(forward);
                        push(&webview, &state_js(&app));
                        push(&webview, &open_js(&app));
                        window.set_title(&window_title(&app));
                    }

                    Some("reload") => {
                        if let Some(d) = app.tabs.get_mut(app.active).map(|t| &mut t.doc) {
                            if let Ok(Some(p)) = d.reload_from_disk() {
                                debug_patch(&p);
                                push(&webview, &patch_js(&p));
                            }
                        }
                        app.refresh_inbox();
                        push(&webview, &inbox_js(&app));
                    }

                    Some("resync") => {
                        push(&webview, &open_js(&app));
                    }

                    Some("quick") => {
                        let q = value
                            .get("query")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        let hits = inbox::match_paths(&app.catalog, q, 40);
                        let items: Vec<serde_json::Value> = hits
                            .iter()
                            .map(|p| {
                                serde_json::json!({
                                    "path": display_path(p),
                                    "name": p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                                    "dir": display_path(p.parent().unwrap_or(&app.root)),
                                })
                            })
                            .collect();
                        push(
                            &webview,
                            &format!("window.mdv.quick({})", js_of(&items)),
                        );
                    }

                    Some("need-mermaid") => {
                        // 文档里出现了 mermaid 块才注入，避免每次启动都解析 5.5MB 脚本
                        match web::mermaid_js() {
                            Some(js) => {
                                push(&webview, js);
                                push(&webview, "window.mdv.mermaidLoaded()");
                            }
                            None => push(
                                &webview,
                                &format!(
                                    "window.mdv.toast({})",
                                    js_string("图表渲染器解压失败")
                                ),
                            ),
                        }
                    }

                    Some("copy") => {
                        let text = value
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or_default()
                            .to_string();
                        let msg = match clipboard.as_mut().map(|c| c.set_text(text)) {
                            Some(Ok(())) => "已复制引用，粘回给 agent 即可",
                            _ => "复制失败（剪贴板不可用）",
                        };
                        push(&webview, &format!("window.mdv.toast({})", js_string(msg)));
                    }

                    Some("quote") => {
                        // 行号由 Rust 用当前文档状态权威地查，
                        // 前端只报「第几块」——这样行号永远不会过期。
                        let idx = value
                            .get("index")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as usize);
                        let sel = value
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or_default();

                        let payload = match (app.active_doc(), idx) {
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
                        push(&webview, &format!("window.mdv.toast({})", js_string(msg)));
                    }

                    Some(other) => eprintln!("未知 IPC 命令: {other}"),
                    None => {}
                }
            }

            _ => {}
        }
    });
}

/* ---------------- 前端消息 ---------------- */

fn push(webview: &wry::WebView, js: &str) {
    if let Err(e) = webview.evaluate_script(js) {
        eprintln!("evaluate_script 失败: {e}");
    }
}

/// 标签栏状态。
fn state_js(app: &App) -> String {
    let tabs: Vec<serde_json::Value> = app
        .tabs
        .iter()
        .map(|t| {
            serde_json::json!({
                "id": t.id,
                "title": t.doc.title,
                "path": display_path(&t.doc.path),
                "rev": t.doc.rev,
                "streaming": t.doc.tail_draft,
            })
        })
        .collect();

    format!(
        "window.mdv.tabs({}, {})",
        js_of(&tabs),
        app.active_id().unwrap_or(0)
    )
}

/// 收件箱内容。
fn inbox_js(app: &App) -> String {
    let items: Vec<serde_json::Value> = app
        .entries
        .iter()
        .map(|e| {
            serde_json::json!({
                "path": display_path(&e.path),
                "name": e.name,
                "dir": e.dir,
                "unread": e.unread,
                "mtime": e.mtime
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            })
        })
        .collect();
    format!("window.mdv.inbox({})", js_of(&items))
}

/// 当前标签的整篇内容。
fn open_js(app: &App) -> String {
    let Some(t) = app.tabs.get(app.active) else {
        return String::from("window.mdv.empty()");
    };
    let d = &t.doc;

    let payload = serde_json::json!({
        "tabId": t.id,
        "path": display_path(&d.path),
        "relPath": rel_to(&app.root, &d.path),
        "title": &d.title,
        "rev": d.rev,
        "blocks": d.blocks_html(),
        "tailDraft": d.tail_draft,
        "outline": &d.outline,
    });
    format!("window.mdv.open({})", js_of(&payload))
}

fn patch_js(p: &Patch) -> String {
    format!("window.mdv.patch({})", js_of(p))
}

fn debug_patch(p: &Patch) {
    if std::env::var_os("MDV_DEBUG").is_some() {
        let kinds: Vec<&str> = p
            .ops
            .iter()
            .map(|o| match o {
                mdv_core::Op::Keep { .. } => "keep",
                mdv_core::Op::Del { .. } => "del",
                mdv_core::Op::Ins { .. } => "ins",
                mdv_core::Op::Inner { .. } => "INNER",
            })
            .collect();
        eprintln!(
            "patch rev={} total={} ops=[{}]",
            p.rev,
            p.total,
            kinds.join(" ")
        );
    }
}

fn window_title(app: &App) -> String {
    match app.active_doc() {
        Some(d) => format!("{} — mdv", d.title),
        None => String::from("mdv"),
    }
}

/* ---------------- 工具 ---------------- */

/// 窗口图标：assets 里预渲染好的 64x64 原始 RGBA（省掉一个 PNG 解码依赖）。
fn app_icon() -> Option<tao::window::Icon> {
    const RGBA: &[u8] = include_bytes!("../../../assets/icon-rgba.bin");
    tao::window::Icon::from_rgba(RGBA.to_vec(), 64, 64).ok()
}

/// Windows 路径统一成正斜杠，这样 `@path:行号` 粘给 agent 时更通用。
fn display_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

fn rel_to(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .map(display_path)
        .unwrap_or_else(|_| display_path(p))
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

/* ---------------- 监听 ---------------- */

fn spawn_watch(
    app: &mut App,
    proxy: tao::event_loop::EventLoopProxy<UserEvent>,
    path: &Path,
) {
    let key = path.to_path_buf();
    if !app.watched.insert(key.clone()) {
        return;
    }
    let p = key.clone();
    if let Err(e) = mdv_core::watch::spawn_debounced(&key, move || {
        let _ = proxy.send_event(UserEvent::Changed(p.clone()));
    }) {
        eprintln!("监听失败 {}（仍可阅读，只是不会自动刷新）: {e}", key.display());
        app.watched.remove(&key);
    }
}

/* ---------------- 目标文件解析 ---------------- */

/// 扫描根目录：命令行给的是文件就取它的父目录，是目录就用它本身，否则当前目录。
fn scan_root(args: &[PathBuf]) -> PathBuf {
    match args.first() {
        Some(p) => {
            if p.is_dir() {
                p.clone()
            } else {
                p.parent()
                    .filter(|d| !d.as_os_str().is_empty())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."))
            }
        }
        None => PathBuf::from("."),
    }
}

fn resolve_target(args: &[PathBuf]) -> Option<PathBuf> {
    match args.first() {
        Some(p) => {
            if p.is_file() {
                Some(p.clone())
            } else if p.is_dir() {
                newest_markdown(p)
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
        if !path.is_file() || !inbox::is_markdown(&path) {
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
        assert_eq!(display_path(Path::new(r"C:\r\audit.md")), "C:/r/audit.md");
    }

    #[test]
    fn js_string_escapes_quotes() {
        assert_eq!(js_string("a\"b"), r#""a\"b""#);
    }

    #[test]
    fn rel_path_strips_root() {
        let root = Path::new(r"C:\w\reports");
        assert_eq!(rel_to(root, Path::new(r"C:\w\reports\a.md")), "a.md");
        // 不在根目录下时保留绝对路径
        assert_eq!(rel_to(root, Path::new(r"D:\x.md")), "D:/x.md");
    }
}
