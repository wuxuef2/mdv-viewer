//! mdv: a Markdown report reader built for the agent era.
//!
//! It does four things:
//!   1. render a .md file well;
//!   2. update it block by block as the file changes, **without interrupting reading**;
//!   3. keep several reports open in tabs, with VS Code muscle memory;
//!   4. press y on a selection to copy an `@path:lines` quote back to the agent.

mod assoc;
mod diffview;
mod i18n;
mod plainview;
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

/// Scan depth and file cap for quick open: enough to be useful, small enough not to stall startup.
const SCAN_DEPTH: usize = 4;
const SCAN_LIMIT: usize = 3000;
/// Plain-text files quick open offers on top of the reports. A log lives next to
/// the report that talks about it, so both belong in the same picker; the cap
/// keeps a directory of dumps from slowing the scan down.
const PLAIN_LIMIT: usize = 2000;
/// Source files quick open offers, on top of reports and plain text. A source tree
/// is much bigger than a directory of logs, and its own budget keeps it from
/// pushing the reports out of the list.
const CODE_LIMIT: usize = 3000;

/// How many closed tabs Ctrl+Shift+T can walk back through
const CLOSED_LIMIT: usize = 20;

/// Events posted from background threads to the UI thread.
enum UserEvent {
    /// A file's content changed (already coalesced)
    Changed(PathBuf),
    /// Raw JSON body from the frontend's postMessage
    Ipc(String),
    /// Another mdv process handed us its files (empty = just bring the window forward)
    OpenPaths(Vec<PathBuf>),
    /// Something was added or removed on disk (refresh the tree)
    DirChanged,
    /// A file is being dragged over the window (true) or has left it (false)
    DragHover(bool),
}

struct Tab {
    id: u64,
    content: TabContent,
}

/// A tab is a Markdown report, a line-oriented text file (a log, `.txt`, `.jsonl`,
/// or source code), or a repository's uncommitted changes. No renderer knows about
/// the others; the tab only has to answer the handful of questions the rest of the
/// app asks.
enum TabContent {
    Markdown(Doc),
    Plain(plainview::PlainDoc),
    Diff(diffview::DiffView),
}

impl Tab {
    fn path(&self) -> &Path {
        match &self.content {
            TabContent::Markdown(d) => &d.path,
            TabContent::Plain(p) => &p.path,
            TabContent::Diff(d) => &d.repo,
        }
    }

    fn title(&self) -> &str {
        match &self.content {
            TabContent::Markdown(d) => &d.title,
            TabContent::Plain(p) => &p.title,
            TabContent::Diff(d) => &d.title,
        }
    }

    fn rev(&self) -> u64 {
        match &self.content {
            TabContent::Markdown(d) => d.rev,
            TabContent::Plain(p) => p.rev,
            TabContent::Diff(d) => d.rev,
        }
    }

    fn tail_draft(&self) -> bool {
        matches!(&self.content, TabContent::Markdown(d) if d.tail_draft)
    }

    fn blocks_html(&self) -> Vec<&str> {
        match &self.content {
            TabContent::Markdown(d) => d.blocks_html(),
            TabContent::Plain(p) => p.blocks_html(),
            TabContent::Diff(d) => d.blocks_html(),
        }
    }

    /// Line ranges of the blocks, for a Markdown tab. The other views address a line by
    /// its number in the pane, so they need nothing here.
    fn block_lines(&self) -> Option<Vec<[u32; 2]>> {
        match &self.content {
            TabContent::Markdown(d) => Some(d.blocks.iter().map(|b| [b.line_start, b.line_end]).collect()),
            _ => None,
        }
    }

    fn outline(&self) -> &[mdv_core::OutlineItem] {
        match &self.content {
            TabContent::Markdown(d) => &d.outline,
            TabContent::Plain(p) => &p.outline,
            TabContent::Diff(d) => &d.outline,
        }
    }

    fn is_diff(&self) -> bool {
        matches!(&self.content, TabContent::Diff(_))
    }

    /// A source file rather than a log: the frontend hides the outline pane for one.
    fn is_code(&self) -> bool {
        matches!(&self.content, TabContent::Plain(p) if p.kind == plainview::Kind::Code)
    }

    /// Bring the tab up to date from disk. A patch comes back only when what is
    /// on screen actually changed.
    fn reload(&mut self) -> Result<Option<Patch>> {
        match &mut self.content {
            TabContent::Markdown(d) => d.reload_from_disk().map_err(anyhow::Error::from),
            TabContent::Plain(p) => Ok(p.reload()),
            TabContent::Diff(d) => Ok(d.refresh()),
        }
    }
}

struct App {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    /// Files already being watched, so we do not watch twice
    watched: HashSet<PathBuf>,
    /// Candidate list for quick open
    catalog: Vec<PathBuf>,
    /// How each catalog entry is shown in quick open, index for index. A second
    /// vector rather than a struct because the label is display policy: the scan
    /// produces paths, `relative_to_root` decides what they read like.
    labels: Vec<String>,
    /// Scan root: what the tree lists, and what relative paths are relative to
    root: PathBuf,
    /// Which version of each report was last displayed; newer means unread
    seen: HashMap<PathBuf, SystemTime>,
    /// Reports closed in this session, oldest first; Ctrl+Shift+T pops the newest
    closed: Vec<PathBuf>,
}

impl App {
    fn new(root: PathBuf, catalog: Vec<PathBuf>, labels: Vec<String>) -> Self {
        App {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            watched: HashSet::new(),
            catalog,
            labels,
            root,
            seen: HashMap::new(),
            closed: Vec::new(),
        }
    }

    /// Record that this report has been seen.
    fn mark_seen(&mut self, path: &Path) {
        if let Ok(meta) = std::fs::metadata(path) {
            if let Ok(mtime) = meta.modified() {
                self.seen.insert(path.to_path_buf(), mtime);
            }
        }
    }

    /// Count the document on screen as read.
    ///
    /// Every way of arriving at a tab -- a click, Ctrl+Tab, quick open -- means the
    /// reader is looking at it, so every one of them clears the unread dot. One method,
    /// because a route that forgot to would leave a dot on the file being read.
    fn mark_active_seen(&mut self) {
        if let Some(path) = self.active_tab().map(|t| t.path().to_path_buf()) {
            self.mark_seen(&path);
        }
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn active_id(&self) -> Option<u64> {
        self.tabs.get(self.active).map(|t| t.id)
    }

    /// Open a report, or focus it if already open. Returns whether a tab was created.
    fn open(&mut self, path: PathBuf) -> bool {
        if let Some(idx) = self.tabs.iter().position(|t| same_file(t.path(), &path)) {
            self.active = idx;
            return false;
        }
        // The extension picks the renderer, once, at open time. Sniffing content
        // would make the same file render differently depending on its first line.
        let content = if is_text_file(&path) {
            match plainview::PlainDoc::open(&path) {
                Ok(p) => TabContent::Plain(p),
                Err(e) => {
                    eprintln!("cannot open {}: {e}", path.display());
                    return false;
                }
            }
        } else {
            match Doc::open(&path) {
                Ok(d) => TabContent::Markdown(d),
                Err(e) => {
                    eprintln!("cannot open {}: {e}", path.display());
                    return false;
                }
            }
        };

        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab { id, content });
        self.active = self.tabs.len() - 1;
        true
    }

    /// Add a repository view as a tab.
    ///
    /// Deliberately not `open`: that dedupes by path and picks a renderer by
    /// extension, neither of which applies here, and two views of the same
    /// repository (`--staged` and not) are legitimate tabs to have side by side.
    fn open_diff(&mut self, view: diffview::DiffView) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab {
            id,
            content: TabContent::Diff(view),
        });
        self.active = self.tabs.len() - 1;
    }

    fn index_of_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn close(&mut self, id: u64) {
        if let Some(idx) = self.index_of_id(id) {
            // A repository view has no file to reopen: it is a question about the
            // repository, not a document, so it stays out of the closed stack.
            if !self.tabs[idx].is_diff() {
                let path = self.tabs[idx].path().to_path_buf();
                push_closed(&mut self.closed, path);
            }
            self.tabs.remove(idx);
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len().saturating_sub(1);
            } else if idx < self.active {
                self.active -= 1;
            }
        }
    }

    /// Bring back the most recently closed report. Returns the path it reopened.
    ///
    /// A closed entry whose file is gone, or which is open again by other means,
    /// is skipped rather than making the whole keypress fail.
    fn reopen(&mut self) -> Option<PathBuf> {
        while let Some(path) = self.closed.pop() {
            if !path.is_file() || self.tabs.iter().any(|t| same_file(t.path(), &path)) {
                continue;
            }
            if self.open(path.clone()) {
                return Some(path);
            }
        }
        None
    }

    fn activate(&mut self, id: u64) {
        if let Some(idx) = self.index_of_id(id) {
            self.active = idx;
        }
    }

    /// Move to the next or previous tab, wrapping around like Ctrl+Tab.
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
            .find(|t| t.path() == path)
            .map(|t| t.id)
    }
}

/// Remember a closed report, newest last.
///
/// Closing the same file again moves its entry up instead of stacking a duplicate:
/// otherwise one Ctrl+Shift+T would appear to do nothing at all.
fn push_closed(closed: &mut Vec<PathBuf>, path: PathBuf) {
    closed.retain(|p| *p != path);
    closed.push(path);
    if closed.len() > CLOSED_LIMIT {
        closed.remove(0);
    }
}

/// Command line interface. `--version` and `--help` are handled by clap and never open a window.
#[derive(clap::Parser)]
#[command(
    name = "mdv",
    version,
    about = "A Markdown report viewer built for the agent era",
    after_help = "If an instance is already running this hands the files to it instead of opening a new window.\nRun `mdv --register` once to make double-clicking a .md open it here."
)]
struct Cli {
    /// Show the repository's uncommitted changes instead of a Markdown report
    #[arg(long)]
    diff: bool,

    /// With --diff: show only staged changes
    #[arg(long)]
    staged: bool,

    /// With --diff: limit to a path inside the repository
    #[arg(long, value_name = "PATH")]
    path: Option<String>,

    /// Register mdv as the handler for Markdown files, then exit (per-user, no admin);
    /// double-clicking a .md then opens it here
    #[arg(long)]
    register: bool,

    /// Undo --register
    #[arg(long)]
    unregister: bool,

    /// With --register/--unregister: comma separated extensions, no dots
    /// (default "md,markdown")
    #[arg(long, value_name = "LIST")]
    ext: Option<String>,

    /// Files to open: a report, a log or a source file (several allowed);
    /// a directory opens its newest report
    #[arg(value_name = "PATH")]
    paths: Vec<PathBuf>,
}

fn main() -> Result<()> {
    // Launched by Explorer -- a double-click on a .md -- we own a console window nobody
    // asked for. A launch from a terminal inherits one that has to stay visible, and the
    // number of processes on the console is what tells the two apart.
    hide_own_console();

    // Resolve the saved state before anything can render or resolve a target.
    i18n::load();
    let cli = Cli::parse();
    let mut args = cli.paths.clone();

    // Registering is a one-shot command with no window: do it before anything can
    // decide to hand off to the running instance.
    if cli.register || cli.unregister {
        let exts = assoc::parse_exts(cli.ext.as_deref());
        let code = if cli.register {
            assoc::register(&exts)
        } else {
            assoc::unregister(&exts)
        };
        std::process::exit(code);
    }

    // Remember what this launch was asked for *before* the hand-off: the window that
    // ends up showing it may be the one already running, but the next bare launch
    // should still land here.
    if !cli.paths.is_empty() {
        remember_target(&cli.paths);
    }

    // An instance is already running: hand it the files and exit quietly.
    // That way `mdv report.md` at the end of an agent run lands in the window you are reading.
    // A bare launch hands over nothing on purpose: it means "bring the window
    // forward", not "open my remembered file again in the window already showing it".
    let handoff: Vec<PathBuf> = cli
        .paths
        .iter()
        .filter(|p| p.is_file())
        .cloned()
        .collect();
    if single::try_handoff(&handoff) {
        return Ok(());
    }

    // No arguments: land where the last launch pointed -- the same file, or the same
    // folder, whose newest report is then opened exactly as `mdv <folder>` would.
    // `--diff` alone is still only the repository view, so it never borrows one.
    if args.is_empty() && !cli.diff {
        // The tabs that were open last time, if they are still there: a reader who
        // closed the window on four reports wants those four back, not the one the
        // last `mdv report.md` happened to name.
        let session: Vec<PathBuf> = i18n::session_paths().into_iter().filter(|p| p.is_file()).collect();
        if !session.is_empty() {
            args = session;
        } else {
            match remembered_target() {
                // Already remembered; rewriting it would be a no-op write on every launch
                Some(prev) => args.push(prev),
                // First launch, or the remembered path has since been deleted or
                // renamed: this folder is the target now.
                None => remember_target(&[]),
            }
        }
    }

    // Files from the command line that actually exist
    let arg_files: Vec<PathBuf> = args.iter().filter(|p| p.is_file()).cloned().collect();

    let root = scan_root(&args);
    // Quick open lists logs and source files too: a report, the log it describes
    // and the code it talks about are read in the same window, and before this a
    // `.log` or a `.rs` could only be opened from the command line.
    let budget = inbox::Budget {
        markdown: SCAN_LIMIT,
        plain: PLAIN_LIMIT,
        code: CODE_LIMIT,
    };
    let catalog = inbox::scan_readable(&root, SCAN_DEPTH, budget);

    let labels: Vec<String> = catalog.iter().map(|p| relative_to_root(&root, p)).collect();
    let mut app = App::new(root, catalog, labels);

    // A repository view is a tab like any other: it can sit next to the report that
    // talks about the change, which is the whole point of the split view later.
    // The working directory decides which repository, so `mdv --diff` works from
    // anywhere inside one.
    if cli.diff {
        let label = if cli.staged {
            i18n::t("diff.staged").to_string()
        } else {
            i18n::t("diff.workingTree").to_string()
        };
        let view = diffview::DiffView::load(Path::new("."), cli.staged, cli.path.clone(), label)?;
        app.open_diff(view);
    }

    // One tab per file argument. With no arguments, open the newest report here --
    // but not when `--diff` asked for a repository view and nothing else, where
    // "the newest report" would be a second, unrequested tab.
    if !arg_files.is_empty() {
        for f in arg_files {
            app.open(f);
        }
    } else if !cli.diff {
        if let Some(p) = resolve_target(&args) {
            app.open(p);
        }
    }

    // Reports opened at startup count as read, otherwise they carry an unread dot themselves
    let opened: Vec<PathBuf> = app
        .tabs
        .iter()
        .filter(|t| !t.is_diff())
        .map(|t| t.path().to_path_buf())
        .collect();
    for p in &opened {
        app.mark_seen(p);
    }
    // The tabs of this launch are the session the next bare launch restores
    remember_session(&app);
    for p in &opened {
        i18n::remember_recent(&absolute_path(p));
    }

    let mut builder = EventLoopBuilder::<UserEvent>::with_user_event();
    let event_loop = builder.build();

    let window = WindowBuilder::new()
        .with_title("mdv")
        .with_window_icon(app_icon())
        .with_inner_size(LogicalSize::new(1280.0, 920.0))
        .with_min_inner_size(LogicalSize::new(620.0, 380.0))
        .build(&event_loop)?;

    // IPC, JS -> Rust. Forwarded to the event loop so all document state is touched on the UI thread only.
    let ipc_proxy = event_loop.create_proxy();
    // Dragging a file onto the window is the no-command-line way in: an agent drops
    // its report on the reader instead of typing a path.
    let drop_proxy = event_loop.create_proxy();
    let webview_builder = WebViewBuilder::new()
        .with_html(web::page())
        .with_devtools(cfg!(debug_assertions))
        .with_drag_drop_handler(move |event| match event {
            // Enter is the hover: it only lights the drop target up. Opening here
            // would fire the moment a file crossed the window edge, and again on drop.
            wry::DragDropEvent::Enter { .. } => {
                let _ = drop_proxy.send_event(UserEvent::DragHover(true));
                true
            }
            wry::DragDropEvent::Over { .. } => true,
            wry::DragDropEvent::Leave => {
                let _ = drop_proxy.send_event(UserEvent::DragHover(false));
                true
            }
            wry::DragDropEvent::Drop { paths, .. } => {
                let _ = drop_proxy.send_event(UserEvent::DragHover(false));
                // Only what this window can actually display; a dropped .png has no
                // sane rendering, and a drop is implicit, unlike an explicit path.
                let usable: Vec<PathBuf> = paths.into_iter().filter(|p| is_droppable(p)).collect();
                if !usable.is_empty() {
                    let _ = drop_proxy.send_event(UserEvent::OpenPaths(usable));
                }
                true
            }
            _ => false,
        })
        // Disable WebView2 browser accelerators (Ctrl+P prints, F5 reloads, Ctrl+= is
        // the browser's own page zoom...): otherwise they are swallowed before the page
        // sees them. This is an app, not a browser, and zoom is ours to own.
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        });
    #[cfg(target_os = "windows")]
    let webview_builder = {
        use wry::WebViewBuilderExtWindows;
        webview_builder.with_browser_accelerator_keys(false)
    };
    let webview = webview_builder.build(&window)?;

    // Start a per-file watcher for every report already open. A repository view has
    // no file of its own: it watches the whole tree, below.
    let mut diff_repos: Vec<PathBuf> = Vec::new();
    for tab in &app.tabs {
        if let TabContent::Diff(d) = &tab.content {
            diff_repos.push(d.repo.clone());
            continue;
        }
        let path = tab.path().to_path_buf();
        let proxy = event_loop.create_proxy();
        let fired = path.clone();
        if let Err(e) = mdv_core::watch::spawn_debounced(&path, move || {
            let _ = proxy.send_event(UserEvent::Changed(fired.clone()));
        }) {
            eprintln!("watch failed (reading still works, no auto refresh): {e}");
        }
    }
    app.watched.extend(
        app.tabs
            .iter()
            .filter(|t| !t.is_diff())
            .map(|t| t.path().to_path_buf()),
    );

    // Needed to start watchers for tabs opened later (the closure has no EventLoop, so hold one)
    let changed_proxy = event_loop.create_proxy();

    // A repository view watches the whole tree -- every extension matters there, a
    // `.go` change is exactly what we want to notice. Otherwise the sidebar only cares
    // about the displayable files under the scan root.
    if diff_repos.is_empty() {
        let dir_proxy = event_loop.create_proxy();
        let root = app.root.clone();
        if let Err(e) = mdv_core::watch::spawn_debounced_recursive(&root, move || {
            let _ = dir_proxy.send_event(UserEvent::DirChanged);
        }) {
            eprintln!("sidebar watch failed (the tree will not refresh itself): {e}");
        }
    } else {
        for repo in &diff_repos {
            let proxy = event_loop.create_proxy();
            let watched = repo.clone();
            if let Err(e) = mdv_core::watch::spawn_debounced_recursive_all(repo, move || {
                let _ = proxy.send_event(UserEvent::DirChanged);
            }) {
                eprintln!(
                    "repository watch failed for {} (no auto refresh): {e}",
                    watched.display()
                );
            }
        }
    }

    // Single-instance forwarding: later mdv processes hand their files to us. A
    // handed-over file is just another tab, even when a repository view is open.
    {
        let open_proxy = event_loop.create_proxy();
        if single::spawn_server(move |paths| {
            let _ = open_proxy.send_event(UserEvent::OpenPaths(paths));
        })
        .is_none()
        {
            eprintln!("single-instance forwarding unavailable; every launch opens a new window");
        }
    }

    let mut clipboard = arboard::Clipboard::new().ok();

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;

        // Everything the frontend needs after the set of tabs, or the active one,
        // changed: the strip, the document, the window title. One place, so a route
        // that forgets one of the three cannot exist. `open_js` answers with the empty
        // page when no tab is left, which is what closing the last one must show.
        let redraw = |app: &App| {
            push(&webview, &state_js(app));
            push(&webview, &open_js(app));
            window.set_title(&window_title(app));
        };

        // Every route that opens a file ends the same way: watch it, count it read,
        // then push the three things the frontend redraws. One place, so a new route
        // cannot forget the tab strip or the window title. The tree needs no push: the
        // frontend clears the row's unread dot when `open` tells it what is current.
        let reveal = |app: &mut App, path: &Path| {
            app.open(path.to_path_buf());
            spawn_watch(app, changed_proxy.clone(), path);
            app.mark_seen(path);
            // Quick open's first screen: what you were reading before the catalog
            i18n::remember_recent(&absolute_path(path));
            remember_session(app);
            redraw(app);
        };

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

                let patch = match app.tabs[idx].reload() {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("reload failed {}: {e}", path.display());
                        return;
                    }
                };

                if is_active {
                    if let Some(p) = patch {
                        debug_patch(&p);
                        push(&webview, &patch_js(&p));
                    }
                }
                // The report being read is read; a change elsewhere earns an unread dot
                if is_active {
                    app.mark_seen(&path);
                }
                push(&webview, TREE_STALE);
                // The title may have changed (an agent edited the H1), so refresh the tab strip
                push(&webview, &state_js(&app));
                window.set_title(&window_title(&app));
            }

            Event::UserEvent(UserEvent::DirChanged) => {
                // Repository changes and sidebar changes arrive as the same event; do
                // both and let whichever has nothing to do be cheap.
                //
                // Every repository view refreshes, but only the visible one pushes a
                // patch: the others are up to date for the moment you switch to them,
                // the same way a changed background report is.
                let active_id = app.active_id();
                for i in 0..app.tabs.len() {
                    if !app.tabs[i].is_diff() {
                        continue;
                    }
                    let is_active = Some(app.tabs[i].id) == active_id;
                    match app.tabs[i].reload() {
                        Ok(Some(p)) => {
                            if is_active {
                                debug_patch(&p);
                                push(&webview, &patch_js(&p));
                            }
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!("repository refresh failed: {e}"),
                    }
                }

                push(&webview, TREE_STALE);
            }

            Event::UserEvent(UserEvent::DragHover(on)) => {
                push(&webview, &format!("window.mdv.dragHover({on})"));
            }

            Event::UserEvent(UserEvent::OpenPaths(paths)) => {
                if paths.is_empty() {
                    // Just a request to bring the window forward
                    window.set_visible(true);
                    window.set_focus();
                    return;
                }
                for p in paths {
                    // A dropped folder opens its newest report, same as `mdv that-folder`
                    if let Some(target) = resolve_target(&[p]) {
                        reveal(&mut app, &target);
                    }
                }
            }

            Event::UserEvent(UserEvent::Ipc(body)) => {
                let value: serde_json::Value = match serde_json::from_str(&body) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("bad IPC payload: {e}");
                        return;
                    }
                };

                match value.get("cmd").and_then(|c| c.as_str()) {
                    Some("ready") => {
                        push(&webview, &format!("window.mdv.lang({}, {})", js_string(i18n::lang().code()), js_string(i18n::pref().code())));
                        // The zoom the last session left behind, applied before the first paint
                        let _ = webview.zoom(i18n::zoom() as f64 / 100.0);
                        push(&webview, &format!("window.mdv.zoom({})", i18n::zoom()));
                        push(&webview, &format!("window.mdv.wrap({})", i18n::wrap()));
                        // Before the first document: a grey-then-colour flash is worse
                        // than waiting 10ms for the highlighter once.
                        if let Some(hl) = web::highlight_js() {
                            push(&webview, hl);
                        }
                        // The tree's first level, before anything else needs it
                        push(&webview, &tree_js(&app, ""));
                        redraw(&app);
                    }

                    Some("open") => {
                        let Some(path) = value.get("path").and_then(|p| p.as_str()) else {
                            return;
                        };
                        reveal(&mut app, Path::new(path));
                    }

                    Some("activate") => {
                        if let Some(id) = value.get("id").and_then(|v| v.as_u64()) {
                            app.activate(id);
                            remember_session(&app);
                            app.mark_active_seen();
                            redraw(&app);
                        }
                    }

                    Some("close") => {
                        if let Some(id) = value.get("id").and_then(|v| v.as_u64()) {
                            app.close(id);
                            remember_session(&app);
                            redraw(&app);
                        }
                    }

                    Some("next") | Some("prev") => {
                        let forward = value.get("cmd").and_then(|c| c.as_str()) == Some("next");
                        app.cycle(forward);
                        // Cycling lands on a tab the same way clicking it does
                        app.mark_active_seen();
                        remember_session(&app);
                        redraw(&app);
                    }

                    Some("reload") => {
                        if let Some(t) = app.tabs.get_mut(app.active) {
                            if let Ok(Some(p)) = t.reload() {
                                debug_patch(&p);
                                push(&webview, &patch_js(&p));
                            }
                        }
                    }

                    Some("resync") => {
                        push(&webview, &open_js(&app));
                    }

                    // One folder of the tree, the one the reader just expanded
                    Some("children") => {
                        let rel = value.get("rel").and_then(|v| v.as_str()).unwrap_or_default();
                        push(&webview, &tree_js(&app, rel));
                    }

                    // A brand new draft: created empty and immediately opened with the
                    // cursor in it, which is what "new file" means to someone about to
                    // write a message to a colleague.
                    Some("new-file") => {
                        let Some(name) = value.get("name").and_then(|v| v.as_str()) else {
                            return;
                        };
                        match create_draft(&app.root, name) {
                            Ok(path) => {
                                reveal(&mut app, &path);
                                push(&webview, "window.mdv.editText(\"\")");
                            }
                            Err(key) => push(&webview, &toast_js(i18n::t(key))),
                        }
                    }

                    // The raw Markdown of the document on screen, for the draft pad.
                    Some("edit") => {
                        let Some(tab) = app.active_tab() else { return };
                        if !matches!(tab.content, TabContent::Markdown(_)) {
                            push(&webview, &toast_js(i18n::t("toast.editOnlyMarkdown")));
                            return;
                        }
                        match std::fs::read_to_string(tab.path()) {
                            Ok(text) => push(
                                &webview,
                                &format!("window.mdv.editText({})", js_string(text)),
                            ),
                            Err(e) => eprintln!("cannot read back {}: {e}", tab.path().display()),
                        }
                    }

                    // Write the draft pad back. Markdown only: a log or a diff is not
                    // text this window may rewrite.
                    Some("save") => {
                        let id = value.get("id").and_then(|v| v.as_u64());
                        let text = value
                            .get("text")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();

                        let editable = tab_for(&app, id).and_then(|tab| {
                            matches!(tab.content, TabContent::Markdown(_))
                                .then(|| tab.path().to_path_buf())
                        });
                        let Some(path) = editable else { return };

                        let msg = match std::fs::write(&path, text) {
                            Ok(()) => {
                                // Writing it is reading it: no unread dot for your own draft
                                app.mark_seen(&path);
                                i18n::t("toast.saved")
                            }
                            Err(e) => {
                                eprintln!("save failed {}: {e}", path.display());
                                i18n::t("toast.saveFailed")
                            }
                        };
                        push(&webview, &toast_js(msg));
                    }

                    Some("quick") => {
                        let q = value
                            .get("query")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();

                        // A pasted path is a stronger request than any fuzzy hit, and it
                        // is the one row that can reach a file the scan never saw: outside
                        // the root, deeper than the scan depth, of a kind it does not
                        // index. It sits first, so Enter opens it without moving anything.
                        let typed = inbox::resolve_query_path(q, &working_dir());

                        // Rows first as paths, so one file cannot be listed twice: the
                        // typed path is absolute, the catalog kept it relative, and the
                        // recent list is absolute too.
                        let mut rows: Vec<(PathBuf, Vec<usize>)> = Vec::new();
                        let mut seen: HashSet<String> = HashSet::new();
                        let mut push_row = |path: &Path, positions: Vec<usize>| {
                            if seen.insert(path_key(path)) {
                                rows.push((path.to_path_buf(), positions));
                            }
                        };

                        if let Some(path) = &typed {
                            push_row(path, Vec::new());
                        }
                        // Nothing typed yet: the files you were reading come before the
                        // catalog's own order, which is a whole tree you have not seen
                        if q.trim().is_empty() {
                            for path in i18n::recent_paths() {
                                if path.is_file() {
                                    push_row(&path, Vec::new());
                                }
                            }
                        }
                        for hit in inbox::match_paths(&app.catalog, &app.labels, q, 40) {
                            push_row(hit.path, hit.positions.clone());
                        }

                        let items: Vec<serde_json::Value> = rows
                            .iter()
                            .map(|(path, positions)| quick_item(&app.root, path, positions))
                            .collect();
                        push(
                            &webview,
                            &format!("window.mdv.quick({})", js_of(&items)),
                        );
                    }

                    Some("need-mermaid") => {
                        // Inject only when a mermaid block shows up, never parse 5.5MB at startup
                        match web::mermaid_js() {
                            Some(js) => {
                                push(&webview, js);
                                push(&webview, "window.mdv.mermaidLoaded()");
                            }
                            None => push(&webview, &toast_js(i18n::t("toast.mermaidFailed"))),
                        }
                    }

                    Some("set-lang") => {
                        let pref = match value.get("value").and_then(|v| v.as_str()) {
                            Some("auto") => i18n::LangPref::Auto,
                            Some("zh") => i18n::LangPref::Zh,
                            Some("en") => i18n::LangPref::En,
                            Some("cycle") => i18n::pref().next(),
                            _ => i18n::pref(),
                        };
                        let lang = i18n::set_pref(pref);
                        push(&webview, &format!("window.mdv.lang({}, {})", js_string(lang.code()), js_string(i18n::pref().code())));
                        window.set_title(&window_title(&app));
                    }

                    // A `path:line` reference in a report: open that file here and land on
                    // that line. Relative references are tried against the scan root, then
                    // the document's own folder, then the working directory -- in that
                    // order, because that is how a report most often writes them.
                    Some("open-ref") => {
                        let raw = value.get("path").and_then(|v| v.as_str()).unwrap_or_default();
                        let line = value.get("line").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                        let end = value
                            .get("end")
                            .and_then(|v| v.as_u64())
                            .map(|n| n as u32)
                            .unwrap_or(line);

                        let mut candidates: Vec<PathBuf> = Vec::new();
                        if Path::new(raw).is_absolute() {
                            candidates.push(PathBuf::from(raw));
                        } else {
                            candidates.push(app.root.join(raw));
                            if let Some(dir) = app.active_tab().map(|t| t.path().parent()) {
                                if let Some(dir) = dir {
                                    candidates.push(dir.join(raw));
                                }
                            }
                            candidates.push(working_dir().join(raw));
                        }

                        match candidates.into_iter().find(|p| p.is_file()) {
                            Some(path) => {
                                reveal(&mut app, &path);
                                push(
                                    &webview,
                                    &format!("window.mdv.gotoLine({line}, {end})"),
                                );
                            }
                            None => push(&webview, &toast_js(i18n::t("toast.refMissing"))),
                        }
                    }
                    // Alt+Z: long code lines either wrap or keep the columns they were
                    // written in, and the choice outlives the window
                    Some("wrap") => {
                        i18n::set_wrap(value.get("on").and_then(|v| v.as_bool()).unwrap_or(false));
                    }
                    // Ctrl+= and Ctrl+-: one page scale for the whole window, so the
                    // article, the tree and the crumb stay in proportion.
                    Some("zoom") => {
                        let level = value.get("level").and_then(|v| v.as_u64()).unwrap_or(100);
                        let level = (level as usize).clamp(i18n::MIN_ZOOM, i18n::MAX_ZOOM);
                        if webview.zoom(level as f64 / 100.0).is_ok() {
                            i18n::set_zoom(level);
                        }
                    }

                    Some("set-theme") => {
                        let next = match value.get("value").and_then(|v| v.as_str()) {
                            Some("auto") => i18n::ThemePref::Auto,
                            Some("light") => i18n::ThemePref::Light,
                            Some("dark") => i18n::ThemePref::Dark,
                            Some("cycle") => i18n::theme().next(),
                            _ => i18n::theme(),
                        };
                        let pref = i18n::set_theme(next);
                        push(&webview, &format!("window.MDV_setTheme({})", js_string(pref.code())));
                    }

                    // The frontend resolved `auto` (only it can see the system
                    // setting) and reports which theme the native frame should use.
                    Some("resolved-theme") => {
                        let light = value.get("value").and_then(|v| v.as_str()) == Some("light");
                        window.set_theme(Some(if light {
                            tao::window::Theme::Light
                        } else {
                            tao::window::Theme::Dark
                        }));
                    }

                    Some("open-external") => {
                        let Some(url) = value.get("url").and_then(|v| v.as_str()) else {
                            return;
                        };
                        // Only hand the shell schemes that cannot execute anything
                        // local. A file: or custom scheme here would be a hole.
                        if !["http://", "https://", "mailto:"]
                            .iter()
                            .any(|p| url.starts_with(p))
                        {
                            eprintln!("refusing to open unsupported url: {url}");
                            return;
                        }
                        #[cfg(target_os = "windows")]
                        {
                            let _ = std::process::Command::new("cmd")
                                .args(["/C", "start", ""])
                                .arg(url)
                                .spawn();
                        }
                    }

                    Some("open-link") => {
                        let Some(href) = value.get("href").and_then(|v| v.as_str()) else {
                            return;
                        };
                        // Relative to the document that contains the link, which is
                        // how a report links to its sibling files.
                        let Some(base) = app
                            .active_tab()
                            .and_then(|t| t.path().parent().map(|p| p.to_path_buf()))
                        else {
                            return;
                        };
                        let Some(target) = link_target(&base, href) else {
                            return;
                        };
                        if !target.is_file() {
                            eprintln!("linked file not found: {}", target.display());
                            return;
                        }
                        if !(inbox::is_markdown(&target) || is_text_file(&target)) {
                            eprintln!("cannot display linked file: {}", target.display());
                            return;
                        }
                        reveal(&mut app, &target);
                    }

                    Some("reopen") => {
                        match app.reopen() {
                            Some(path) => reveal(&mut app, &path),
                            // Silent failure would look like a broken shortcut
                            None => push(&webview, &toast_js(i18n::t("toast.noClosedTab"))),
                        }
                    }

                    Some("copy") => {
                        let text = value
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or_default()
                            .to_string();
                        copy_text(&mut clipboard, &webview, text, "toast.copied");
                    }

                    // A path is the one reference that is not about a line: the same
                    // forward-slash form every `@path:line` uses, so it pastes into a
                    // chat, an explorer address bar or a terminal unchanged.
                    Some("copy-path") => {
                        let id = value.get("id").and_then(|v| v.as_u64());
                        let Some(tab) = tab_for(&app, id) else { return };
                        let text = display_path(&absolute_path(tab.path()));
                        copy_text(&mut clipboard, &webview, text, "toast.pathCopied");
                    }

                    // The form to use when the person you are sending it to has the
                    // same tree checked out: the breadcrumb's own form, so both show
                    // the same string.
                    Some("copy-relative") => {
                        let id = value.get("id").and_then(|v| v.as_u64());
                        let Some(tab) = tab_for(&app, id) else { return };
                        let text = relative_to_root(&app.root, tab.path());
                        copy_text(&mut clipboard, &webview, text, "toast.pathCopied");
                    }

                    // Sharing usually ends with attaching the file to a chat, and
                    // finding it by hand in a deep tree is the slow half of that. The
                    // file manager opening is its own feedback, so only a failed spawn
                    // has anything to say.
                    Some("reveal") => {
                        let id = value.get("id").and_then(|v| v.as_u64());
                        let Some(tab) = tab_for(&app, id) else { return };
                        let path = tab.path().to_path_buf();
                        if !reveal_in_folder(&path) {
                            push(&webview, &toast_js(i18n::t("toast.revealFailed")));
                        }
                    }

                    Some("quote") => {
                        // Rust resolves the line numbers from its current document state,
                        // and the frontend only reports which block. Line numbers can never go stale.
                        let idx = value
                            .get("index")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as usize);
                        let sel = value
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or_default();

                        // Plain-text tabs send the line the selection starts on,
                        // because one block spans 120 lines and the block range
                        // would point at the wrong place.
                        let line = value
                            .get("line")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as u32);

                        let payload = match (app.active_tab(), idx) {
                            (Some(t), Some(i)) => match &t.content {
                                TabContent::Markdown(d) if i < d.blocks.len() => {
                                    let b = &d.blocks[i];
                                    mdv_core::quote::build(
                                        &display_path(&d.path),
                                        b.line_start,
                                        b.line_end,
                                        sel,
                                    )
                                }
                                TabContent::Plain(p) if i < p.blocks.len() => {
                                    let n = line.unwrap_or(p.blocks[i].line_start);
                                    mdv_core::quote::build(&display_path(&p.path), n, n, sel)
                                }
                                _ => sel.to_string(),
                            },
                            _ => sel.to_string(),
                        };

                        let msg = match clipboard.as_mut().map(|c| c.set_text(payload)) {
                            Some(Ok(())) => i18n::t("toast.copied"),
                            _ => i18n::t("toast.copyFailed"),
                        };
                        push(&webview, &toast_js(msg));
                    }

                    Some(other) => eprintln!("unknown IPC command: {other}"),
                    None => {}
                }
            }

            _ => {}
        }
    });
}

/* ---------------- messages to the frontend ---------------- */

/// Ask the frontend to re-list the folders it has open.
///
/// The tree is loaded a directory at a time, so Rust knows which folders exist but
/// not which ones the reader has expanded. Saying "something on disk changed" and
/// letting the frontend re-request what it is showing keeps that state in one place.
const TREE_STALE: &str = "window.mdv.treeStale()";

fn push(webview: &wry::WebView, js: &str) {
    if let Err(e) = webview.evaluate_script(js) {
        eprintln!("evaluate_script failed: {e}");
    }
}

/// Tab strip state.
fn state_js(app: &App) -> String {
    let tabs: Vec<serde_json::Value> = app
        .tabs
        .iter()
        .map(|t| {
            serde_json::json!({
                "id": t.id,
                "title": t.title(),
                "path": display_path(t.path()),
                "rev": t.rev(),
                "streaming": t.tail_draft(),
            })
        })
        .collect();

    format!(
        "window.mdv.tabs({}, {})",
        js_of(&tabs),
        app.active_id().unwrap_or(0)
    )
}

/// One level of the sidebar tree, for the folder the frontend asked about.
///
/// `rel` is that folder's path relative to the scan root (empty for the root itself)
/// and doubles as the key the frontend expands on, so rows travel as relative
/// strings: a file row still carries the path `open` needs, and the folder rows carry
/// what the next `children` request needs.
fn tree_js(app: &App, rel: &str) -> String {
    let dir = if rel.is_empty() {
        app.root.clone()
    } else {
        app.root.join(rel)
    };

    let nodes: Vec<serde_json::Value> = inbox::children(&dir, &app.seen)
        .iter()
        .map(|node| {
            let node_rel = if rel.is_empty() {
                node.name.clone()
            } else {
                format!("{rel}/{}", node.name)
            };
            serde_json::json!({
                "name": node.name,
                "rel": node_rel,
                "dir": node.is_dir,
                "path": display_path(&node.path),
                "unread": node.unread,
            })
        })
        .collect();

    format!("window.mdv.tree({}, {})", js_string(rel), js_of(&nodes))
}

/// Full contents of the active tab.
/// The first line of every block of a Markdown document; empty for the other views,
/// which address lines directly.
fn line_starts(t: &Tab) -> Vec<[u32; 2]> {
    t.block_lines().unwrap_or_default()
}

fn open_js(app: &App) -> String {
    let Some(t) = app.tabs.get(app.active) else {
        return String::from("window.mdv.empty()");
    };

    // A repository view has no file path of its own: the crumb shows the revision
    // label ("working tree") and the absolute path underneath is the repository.
    let (path, rel) = match &t.content {
        TabContent::Diff(d) => (display_path(&d.repo), d.label.clone()),
        _ => (display_path(t.path()), relative_to_root(&app.root, t.path())),
    };

    let mut payload = serde_json::json!({
        "tabId": t.id,
        "path": path,
        "relPath": rel,
        "title": t.title(),
        "rev": t.rev(),
        "blocks": t.blocks_html(),
        "tailDraft": t.tail_draft(),
        "outline": t.outline(),
        "plain": matches!(t.content, TabContent::Plain(_)),
        "code": t.is_code(),
        // Where each block starts, so "src/x.rs:142" in a report can land on the block
        // that line is in. Sent every time: it is one number per block.
        "lineStarts": line_starts(t),
    });

    // The summary line is what makes a diff view a diff view for the frontend; its
    // presence also selects the wider layout.
    if let TabContent::Diff(d) = &t.content {
        let (files, add, del) = d.summary();
        payload["diff"] = serde_json::json!({ "files": files, "add": add, "del": del });
    }

    format!("window.mdv.open({})", js_of(&payload))
}

fn patch_js(p: &Patch) -> String {
    format!("window.mdv.patch({})", js_of(p))
}

fn debug_patch(p: &Patch) {
    if debug_enabled() {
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

/// Is `MDV_DEBUG` set? Asked once: this is read on every patch, and a lookup of the
/// process environment takes a lock on Windows.
fn debug_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MDV_DEBUG").is_some())
}

fn window_title(app: &App) -> String {
    match app.active_tab() {
        Some(t) if t.title().is_empty() => format!("{} — mdv", i18n::t("title.untitled")),
        Some(t) => format!("{} — mdv", t.title()),
        None => String::from("mdv"),
    }
}

/* ---------------- helpers ---------------- */

/// Window icon: a pre-rendered 64x64 RGBA blob from assets, so no PNG decoder is needed.
fn app_icon() -> Option<tao::window::Icon> {
    const RGBA: &[u8] = include_bytes!("../../../assets/icon-rgba.bin");
    tao::window::Icon::from_rgba(RGBA.to_vec(), 64, 64).ok()
}

/// Normalise Windows paths to forward slashes, so `@path:lines` pastes well everywhere.
fn display_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

/// The absolute form of a path.
///
/// A window started from a folder keeps its paths relative (`./report.md`) because
/// that is what the scan and the command line produced. That form is fine for this
/// process and useless to anything outside it -- a colleague, an explorer window --
/// so anything that leaves the process goes through here first.
fn absolute_path(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Do two paths name the same file?
///
/// A path typed into quick open is absolute, while the catalog keeps the relative
/// path the scan built, so a plain `==` would open one file as two tabs. Comparing
/// the canonical forms settles it; a path that cannot be canonicalised (it does not
/// exist) is only equal to the very same string.
/// A path in the one form that can be compared cheaply: absolute, forward slashes.
///
/// `same_file` canonicalises, which is the right answer for two tabs and far too
/// expensive for the dozens of rows a keystroke walks.
fn path_key(p: &Path) -> String {
    display_path(&absolute_path(p))
}

fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// One row of the quick-open list: what to open, the two labels to show, and where
/// the query matched inside them.
///
/// Shared by the catalog hits and the typed-path row, so a path from either source
/// reads the same way -- an absolute parent directory is what tells you that row came
/// from outside the tree you are browsing. The label the matcher scored is
/// `dir/name`, so the positions are split here rather than in the page: `dirPos`
/// indexes the directory, `namePos` the file name, and the separator between them is
/// dropped.
fn quick_item(root: &Path, path: &Path, positions: &[usize]) -> serde_json::Value {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let dir = path
        .parent()
        .map(|p| relative_to_root(root, p))
        .filter(|d| !d.is_empty() && d != ".")
        .unwrap_or_default();

    let separator = usize::from(!dir.is_empty());
    let name_start = dir.chars().count() + separator;
    let mut dir_pos = Vec::new();
    let mut name_pos = Vec::new();
    for &at in positions {
        if at < name_start {
            // The last character before the name is the separator, when there is one
            if at + separator < name_start {
                dir_pos.push(at);
            }
        } else {
            name_pos.push(at - name_start);
        }
    }

    serde_json::json!({
        "path": display_path(path),
        "name": name,
        "dir": dir,
        "dirPos": dir_pos,
        "namePos": name_pos,
    })
}

/// Hide the console window when this process is the only thing on it.
///
/// mdv is built as a console application so `--help`, `--version` and `--register`
/// print something when run from a terminal. Explorer has no terminal, so a
/// double-click gives the process a console of its own -- a black window next to the
/// reader. If the console has a shell on it, it is not ours to touch.
#[cfg(target_os = "windows")]
fn hide_own_console() {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
        fn GetConsoleWindow() -> *mut c_void;
    }
    #[link(name = "user32")]
    extern "system" {
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
    }

    const SW_HIDE: i32 = 0;
    let mut list = [0u32; 2];
    // SAFETY: the buffer is ours and the length is the buffer's real length
    let attached = unsafe { GetConsoleProcessList(list.as_mut_ptr(), list.len() as u32) };
    if attached != 1 {
        return;
    }
    let hwnd = unsafe { GetConsoleWindow() };
    if !hwnd.is_null() {
        unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
}

#[cfg(not(target_os = "windows"))]
fn hide_own_console() {}
/// What a relative path typed into quick open is relative to: the working directory,
/// because that is what `mdv some/file.md` on the command line would mean.
fn working_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Create an empty draft in the scan root, or hand back the file with that name.
///
/// A draft is a real file, not a buffer: closing the window must not lose it, a bare
/// `mdv` finds it again tomorrow, and sending it to a colleague can be a file rather
/// than a wall of pasted text. It always lands in the root the sidebar is showing --
/// a name with a separator in it is a path, which is a different feature.
///
/// The extension is forced to Markdown: this window can only write Markdown, so a
/// `notes.txt` draft would open in a renderer with no draft pad.
fn create_draft(root: &Path, raw: &str) -> Result<PathBuf, &'static str> {
    let name = raw.trim().trim_matches('"').trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return Err("toast.nameInvalid");
    }

    let lower = name.to_lowercase();
    let file = if lower.ends_with(".md") || lower.ends_with(".markdown") {
        name.to_string()
    } else {
        format!("{name}.md")
    };

    let path = root.join(&file);
    // An existing file is never truncated: opening it is what the reader meant
    if path.exists() {
        return Ok(path);
    }
    std::fs::write(&path, "").map_err(|e| {
        eprintln!("cannot create {}: {e}", path.display());
        "toast.newFileFailed"
    })?;
    Ok(path)
}

/// Where to land when launched with no arguments: the target of the last launch, if
/// it is still on disk.
///
/// A remembered path that was deleted or renamed must not mean an empty window, so
/// the caller falls back to the oldest rule: the newest report in this folder.
fn remembered_target() -> Option<PathBuf> {
    let path = i18n::last_path()?;
    path.exists().then_some(path)
}

/// Remember what this launch was pointed at, for the next bare `mdv`.
///
/// The target rather than the file it resolved to: `mdv some-folder` has to stay a
/// folder, or "the newest report in there" would freeze on today's report. No
/// argument -- or one that does not exist -- means the working directory, which is
/// what the window scans and what a bare launch then reopens.
fn remember_target(args: &[PathBuf]) {
    let target = match args.first() {
        Some(p) if p.exists() => absolute_path(p),
        _ => absolute_path(&working_dir()),
    };
    i18n::set_last_path(Some(&target));
}

/// The tab an IPC command means: the one it names, or the active one when it names
/// none.
///
/// A command naming a tab that has since closed resolves to nothing rather than
/// falling back to the active tab: acting on the wrong file is worse than the
/// keypress doing nothing.
fn tab_for(app: &App, id: Option<u64>) -> Option<&Tab> {
    match id {
        Some(id) => app.index_of_id(id).and_then(|i| app.tabs.get(i)),
        None => app.active_tab(),
    }
}

/// Show a document in the desktop's file manager, selected where the platform can
/// select a file.
///
/// Sharing a report usually ends with attaching it to a chat, and finding it by hand
/// in a deep tree is the slow half of that.
/// Write the open tabs down so the next bare launch can put them back. Diff views are
/// not part of it: they are a repository, not a file, and re-opening one is `--diff`.
fn remember_session(app: &App) {
    let paths: Vec<PathBuf> = app
        .tabs
        .iter()
        .filter(|t| !matches!(t.content, TabContent::Diff(_)))
        .map(|t| absolute_path(t.path()))
        .collect();
    i18n::set_session(&paths);
}

fn reveal_in_folder(path: &Path) -> bool {
    // Explorer resolves a relative path against its own working directory, not ours
    let path = absolute_path(path);
    let mut cmd;

    #[cfg(target_os = "windows")]
    {
        cmd = std::process::Command::new("explorer");
        cmd.arg(explorer_arg(&path));
    }
    #[cfg(target_os = "macos")]
    {
        cmd = std::process::Command::new("open");
        cmd.arg("-R").arg(&path);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // No Linux file manager agrees on a "select this file" argument, so the
        // containing folder is the most this can promise.
        cmd = std::process::Command::new("xdg-open");
        cmd.arg(path.parent().unwrap_or(&path));
    }

    // A file manager that inherited our stdio would hold the parent's pipe open and
    // hang whatever shell launched mdv, so all three streams are cut.
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

/// The argument explorer needs to open `path`'s folder with that file selected.
///
/// `/select,` and the path have to be a single argument, otherwise explorer ignores
/// the switch and merely opens a default window. A directory gets no `/select,`: a
/// repository view means "show me this repository", not "select it in its parent".
#[cfg(target_os = "windows")]
fn explorer_arg(path: &Path) -> std::ffi::OsString {
    if path.is_dir() {
        return path.as_os_str().to_os_string();
    }
    let mut arg = std::ffi::OsString::from("/select,");
    arg.push(path.as_os_str());
    arg
}

/// A path the way this window says it: relative to the scan root when it is under
/// it, absolute when it is not.
///
/// The breadcrumb and Copy Relative Path share this, so the menu hands over exactly
/// the string on screen. Both sides are absolutised first: a bare launch keeps its
/// root as `.` while a pasted path arrives absolute, and `strip_prefix` on two
/// spellings of the same directory would silently answer with the absolute form.
fn relative_to_root(root: &Path, p: &Path) -> String {
    let root = absolute_path(root);
    let path = absolute_path(p);

    match path.strip_prefix(&root) {
        Ok(rel) if !rel.as_os_str().is_empty() => display_path(rel),
        // The root itself: a repository view rooted at the scan root, for instance
        _ if path == root => String::from("."),
        // Outside the root there is no useful relative form: a chain of `..` is not
        // something the person receiving it can resolve, so the absolute path wins.
        _ => display_path(&path),
    }
}

/// The file an `<a href>` in a report points at, resolved against the document's own
/// folder.
///
/// An `href` is a URL, not a path, and two things in it are not part of the path:
/// comrak percent-encodes it (`my report.md` arrives as `my%20report.md`) and a link
/// may name a heading inside the target (`other.md#findings`) or carry a query. Both
/// have to be undone before the file system is asked, or a perfectly good link reads
/// as "not found". Returns `None` when nothing is left to open, which is the case for
/// a bare `#anchor` -- the frontend scrolls those itself.
fn link_target(base: &Path, href: &str) -> Option<PathBuf> {
    let end = href.find(|c| c == '#' || c == '?').unwrap_or(href.len());
    let path = &href[..end];
    if path.is_empty() {
        return None;
    }

    let decoded = percent_decode(path);
    let raw = Path::new(&decoded);
    Some(if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        base.join(raw)
    })
}

/// Decode `%XX` escapes, leaving a stray `%` alone.
///
/// The bytes are decoded, not the characters, because that is what the encoding is:
/// `%E6%8A%A5%E5%91%8A` is one Chinese file name, not three Latin-1 ones.
fn percent_decode(text: &str) -> String {
    if !text.contains('%') {
        return text.to_string();
    }

    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let high = (bytes[i + 1] as char).to_digit(16);
            let low = (bytes[i + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Put `text` on the clipboard and report the outcome.
///
/// Every copy in the app goes through here: the clipboard can be held by another
/// application and refuse the write, and one place to report that is one place to be
/// right about it.
fn copy_text(
    clipboard: &mut Option<arboard::Clipboard>,
    webview: &wry::WebView,
    text: String,
    copied_key: &'static str,
) {
    let msg = match clipboard.as_mut().map(|c| c.set_text(text)) {
        Some(Ok(())) => i18n::t(copied_key),
        _ => i18n::t("toast.copyFailed"),
    };
    push(webview, &toast_js(msg));
}

/// `window.mdv.toast("...")`. Nearly every command that can fail says so this way,
/// and the escaping has to be identical everywhere.
fn toast_js(msg: &str) -> String {
    format!("window.mdv.toast({})", js_string(msg))
}

fn js_of<T: serde::Serialize>(v: &T) -> String {
    let json = serde_json::to_string(v).unwrap_or_else(|_| String::from("null"));
    // JSON is a valid JS expression, but U+2028/U+2029 are line terminators to older
    // engines, so they have to be escaped. The scan comes first because this runs on
    // every payload -- a whole document travels through here on a tab switch -- and
    // the escapes are essentially never present.
    if !json.contains('\u{2028}') && !json.contains('\u{2029}') {
        return json;
    }
    json.replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn js_string<S: AsRef<str>>(s: S) -> String {
    js_of(&s.as_ref())
}

/* ---------------- watching ---------------- */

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
        eprintln!("watch failed {} (reading still works, no auto refresh): {e}", key.display());
        app.watched.remove(&key);
    }
}

/* ---------------- resolving the target ---------------- */

/// Scan root: the parent of a file argument, the directory itself, or the current directory.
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
                inbox::newest_markdown(p)
            } else {
                eprintln!("no such path: {}", p.display());
                None
            }
        }
        None => inbox::newest_markdown(Path::new(".")),
    }
}

/// True for a path the line-oriented renderer handles: a log / plain text file,
/// or source code. The two have different renderers, but every entry point --
/// opening, dropping, following a link -- asks the same question.
fn is_text_file(path: &Path) -> bool {
    mdv_core::plain::is_plain_path(path) || mdv_core::code::is_code_path(path)
}

/// True for a path a drop may open: a readable file, or a folder whose newest
/// report will be opened instead. Dropping something this window cannot display
/// (`x.png`, `archive.zip`) is ignored rather than rendered as mojibake.
///
/// The same rule answers a path typed into quick open, which is why it now lives in
/// `mdv-core`: two entrances that agree by construction beat two that agree by
/// accident.
fn is_droppable(path: &Path) -> bool {
    path.is_dir() || inbox::is_displayable(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_path_uses_forward_slashes() {
        assert_eq!(display_path(Path::new(r"C:\r\audit.md")), "C:/r/audit.md");
    }

    #[test]
    fn a_copied_path_is_absolute_not_relative() {
        // The window can hold `./reports/demo.md`; that is useless to whoever it is
        // sent to, so the clipboard gets the absolute form instead.
        let text = display_path(&absolute_path(Path::new("./reports/demo.md")));
        assert!(!text.starts_with('.'), "{text} must not stay relative");
        assert!(text.ends_with("/reports/demo.md"), "{text} keeps its tail");
        assert!(Path::new(&text).is_absolute(), "{text} must be absolute");
    }

    #[test]
    fn one_file_is_one_tab_however_its_path_is_spelled() {
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-samefile-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "# a\n").unwrap();

        let mut app = App::new(dir.clone(), Vec::new(), Vec::new());
        assert!(app.open(dir.join("a.md")), "the first open creates a tab");
        // A path typed into quick open may be absolute while the catalog's is relative,
        // or spell the same directory with a `.` in it. One file must stay one tab.
        assert!(!app.open(dir.join(".").join("a.md")), "the same file must focus, not duplicate");
        assert_eq!(app.tabs.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_draft_is_a_markdown_file_that_is_never_truncated() {
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-draft-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let draft = create_draft(&dir, "  my draft  ").unwrap();
        assert_eq!(draft, dir.join("my draft.md"), "whitespace trimmed, .md added");
        assert_eq!(std::fs::read_to_string(&draft).unwrap(), "", "a draft starts empty");

        // A Markdown extension is kept as typed; anything else gets `.md` appended, so
        // what opens is always the renderer that has a draft pad
        assert_eq!(create_draft(&dir, "notes.markdown").unwrap(), dir.join("notes.markdown"));
        assert_eq!(create_draft(&dir, "notes.txt").unwrap(), dir.join("notes.txt.md"));

        // An existing file is handed back, never emptied
        std::fs::write(dir.join("keep.md"), "# keep\n").unwrap();
        assert_eq!(create_draft(&dir, "keep.md").unwrap(), dir.join("keep.md"));
        assert_eq!(std::fs::read_to_string(dir.join("keep.md")).unwrap(), "# keep\n");

        // A name with a separator in it is a path, which is a different feature
        assert_eq!(create_draft(&dir, "sub/x.md"), Err("toast.nameInvalid"));
        assert_eq!(create_draft(&dir, "  "), Err("toast.nameInvalid"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `/select,` and the path must be one argument, or explorer opens a default
    /// window and the file that was asked for stays buried.
    #[cfg(target_os = "windows")]
    #[test]
    fn explorer_selects_the_file_and_only_opens_a_folder() {
        assert_eq!(
            explorer_arg(Path::new(r"C:\r\a b\demo.md")),
            std::ffi::OsString::from(r"/select,C:\r\a b\demo.md")
        );

        // A repository view is a directory: it is opened, not selected in its parent
        let dir = std::env::current_dir().unwrap();
        assert_eq!(explorer_arg(&dir), dir.as_os_str().to_os_string());
    }

    #[test]
    fn a_command_can_name_the_tab_it_means() {
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-tabfor-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "# a\n").unwrap();
        std::fs::write(dir.join("b.md"), "# b\n").unwrap();

        let mut app = App::new(dir.clone(), Vec::new(), Vec::new());
        assert!(app.open(dir.join("a.md")));
        assert!(app.open(dir.join("b.md")));
        let a_id = app.tabs[0].id;
        let b_id = app.tabs[1].id;

        // The menu acts on the tab that was right-clicked, not on the active one
        assert_eq!(tab_for(&app, Some(a_id)).map(|t| t.id), Some(a_id));
        assert_eq!(tab_for(&app, None).map(|t| t.id), Some(b_id), "no id means the active tab");

        // A tab that closed meanwhile resolves to nothing, never to the active one
        app.close(a_id);
        assert!(tab_for(&app, Some(a_id)).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn js_string_escapes_quotes() {
        assert_eq!(js_string("a\"b"), r#""a\"b""#);
    }

    #[test]
    fn a_link_names_a_file_not_a_url() {
        let base = Path::new(r"C:\w\reports");

        // A `#fragment` names a heading inside the target, and comrak percent-encodes
        // the href, so a link to `my report.md` arrives as `my%20report.md`.
        assert_eq!(
            link_target(base, "other.md#findings"),
            Some(base.join("other.md")),
            "the anchor is not part of the path"
        );
        assert_eq!(
            link_target(base, "my%20report.md"),
            Some(base.join("my report.md"))
        );
        // Multi-byte escapes are bytes, not characters: one Chinese name, not three Latin-1 ones
        assert_eq!(
            link_target(base, "%E6%8A%A5%E5%91%8A.md"),
            Some(base.join("报告.md"))
        );
        assert_eq!(
            link_target(base, "notes.md?v=2"),
            Some(base.join("notes.md")),
            "a query is not part of the path either"
        );
        assert_eq!(
            link_target(base, r"D:\x\y.md"),
            Some(PathBuf::from(r"D:\x\y.md")),
            "an absolute href is used as it is"
        );

        // A bare anchor is nothing on disk; the frontend scrolls those itself
        assert_eq!(link_target(base, "#section"), None);
        assert_eq!(link_target(base, ""), None);
    }

    #[test]
    fn percent_decoding_leaves_a_stray_percent_alone() {
        assert_eq!(percent_decode("100%25"), "100%");
        assert_eq!(percent_decode("50%"), "50%");
        assert_eq!(percent_decode("a%2"), "a%2", "a truncated escape is text");
        assert_eq!(percent_decode("a%ZZb"), "a%ZZb", "and a bad one is too");
        assert_eq!(percent_decode("plain.md"), "plain.md");
    }

    #[test]
    fn rel_path_strips_root() {
        let root = Path::new(r"C:\w\reports");
        assert_eq!(
            relative_to_root(root, Path::new(r"C:\w\reports\a.md")),
            "a.md"
        );
        assert_eq!(
            relative_to_root(root, Path::new(r"C:\w\reports\deep\a.md")),
            "deep/a.md",
            "subdirectories keep their slash form"
        );
        // Keep the absolute path when the file is outside the root: `..` chains are
        // not something the person receiving the path could resolve
        assert_eq!(relative_to_root(root, Path::new(r"D:\x.md")), "D:/x.md");
        // The root itself has no relative form; a repository view rooted at the scan
        // root copies "." rather than an empty string
        assert_eq!(relative_to_root(root, root), ".");
    }

    #[test]
    fn a_relative_path_survives_a_mismatched_root_spelling() {
        // A bare launch keeps `.` as its root while a pasted path arrives absolute
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(
            relative_to_root(Path::new("."), &cwd.join("reports/a.md")),
            "reports/a.md"
        );
        assert_eq!(
            relative_to_root(&cwd.join("."), Path::new("./reports/a.md")),
            "reports/a.md"
        );
    }

    #[test]
    fn only_displayable_paths_can_be_dropped() {
        assert!(is_droppable(Path::new("reports/audit.md")));
        assert!(is_droppable(Path::new("runs/agent.log")));
        assert!(is_droppable(Path::new("out.txt")));
        assert!(is_droppable(Path::new("src/main.rs")), "source files are readable now");
        assert!(is_droppable(Path::new("Cargo.toml")));
        // A drop this window cannot render is ignored, not shown as mojibake
        assert!(!is_droppable(Path::new("shot.png")));
        assert!(!is_droppable(Path::new("archive.zip")));
        assert!(!is_droppable(Path::new("notes.pdf")));

        // A folder is droppable even though it is not a file: it means "newest report inside"
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("mdv-drop-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(is_droppable(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_report_closed_twice_is_stacked_once() {        let mut closed = Vec::new();
        push_closed(&mut closed, PathBuf::from("a.md"));
        push_closed(&mut closed, PathBuf::from("b.md"));
        push_closed(&mut closed, PathBuf::from("a.md"));

        assert_eq!(
            closed,
            vec![PathBuf::from("b.md"), PathBuf::from("a.md")],
            "re-closing moves the entry up instead of duplicating it"
        );
    }

    #[test]
    fn the_closed_stack_forgets_the_oldest() {
        let mut closed = Vec::new();
        for i in 0..CLOSED_LIMIT + 5 {
            push_closed(&mut closed, PathBuf::from(format!("{i}.md")));
        }

        assert_eq!(closed.len(), CLOSED_LIMIT);
        assert_eq!(closed.first().unwrap(), &PathBuf::from("5.md"));
        assert_eq!(
            closed.last().unwrap(),
            &PathBuf::from(format!("{}.md", CLOSED_LIMIT + 4)),
            "the newest is the one Ctrl+Shift+T opens first"
        );
    }
}
