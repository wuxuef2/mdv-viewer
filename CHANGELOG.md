# Changelog

<p><b>English</b> · <a href="CHANGELOG.zh-CN.md">简体中文</a></p>

## Unreleased — a reading pass over the code

Nothing new to look at. This is a review of what was already there: bugs that only
show up at the edges, the hot paths that a streaming report or a 200k-line log walks
through hundreds of times a minute, and the repository's own hygiene.

### Fixed

- **Closing the last tab left its document on screen.** The empty state was only pushed
  when a tab remained, so the last Ctrl+W cleared the tab strip and left the report
  you had just closed filling the window.
- **A link with an anchor went nowhere.** `[see the findings](other.md#findings)` was
  resolved as a file literally named `other.md#findings`; the reference is a URL, so the
  `#fragment` and any query are now dropped and `%20`-style escapes are decoded before
  the file system is asked. A link to `报告.md` written as `%E6%8A%A5%E5%91%8A.md` opens
  too.
- **An "N updates" pill survived a tab switch.** The counter describes the document
  that just left, so a switch showed a number for updates the reader never saw arrive.
  It is reset with the rest of the per-document state, which now also means the empty
  page forgets the previous document's path and block lines.
- **A missing translation rendered as `?`** instead of the key, contradicting both the
  function's own comment and the rule the frontend dictionary follows. A gap now shows
  the key on screen, where it gets noticed.
- **The list splitter could underflow its depth counter** on markup it did not expect
  (a `</li>` with no `<li` before it). It now falls back to replacing the whole block
  instead of panicking in a debug build.
- **The sidebar did not reveal the document you opened.** A report opened from quick
  open, a `path:line` reference or the command line could sit under folders nobody had
  expanded, so the highlighted row was off screen. The folders above it are expanded --
  never folded -- and only when the tree is already showing them.
- **`Ctrl+N` and `Ctrl+Shift+E` did nothing visible with the sidebar collapsed**: the
  caret went into the file-name box or the tree, both of which were hidden. Both
  shortcuts now bring the sidebar back first.
- **`.gitignore` was half UTF-8 and half GBK**, the exact corruption `AGENTS.md` warns
  about, and `assets/__pycache__/*.pyc` was committed. Both are gone; the ignore file is
  ASCII-safe English now, with bytecode and OS metadata listed.

### Faster

- **Log and source rows are no longer built with one `String` per line.** The row
  renderer writes into the block's buffer and escapes in place, so a 200k-line log
  allocates once per 120-line block instead of twice per line.
- **Classifying a log line no longer allocates.** It lowercased every word into a fresh
  `String` to compare it against nine level names; it now compares bytes, dispatching on
  the word's length first. This is the innermost loop of opening a big log.
- **Quick open allocates once per keystroke, not once per candidate.** The query is
  split into characters once instead of once per file in the catalog, and a cheap
  length check rejects most candidates before they are decoded at all.
- **The pinned heading is redrawn only when the heading chain changes**, and the
  breadcrumb's height is written only when it moves. Both used to rebuild DOM and
  invalidate style on every animation frame of a scroll.
- **The outline pane is scrolled only when the active row moves**, and the scrollbar's
  error marks are rebuilt only for a log -- a report paid for a full-document selector
  scan and a measurement pass on every patch to find out it had no rows to mark.
- **Sidebar refreshes are coalesced.** A streaming report announces "something changed"
  with every patch; a tree with a dozen open folders used to relist all of them several
  times a second.
- **A tab payload is no longer copied twice** on its way to the page: the U+2028/U+2029
  escape pass now scans first and only builds a new string if it finds one.
- **The environment is read once** for `MDV_DEBUG` instead of on every patch.

### Tidier

- The three pushes that follow any change to the tab set -- strip, document, window
  title -- became one helper, which is what makes the "closing the last tab" bug
  impossible to repeat; the ten hand-written `window.mdv.toast(...)` formats became one.
- `Ctrl+Tab` now counts the tab it lands on as read, like clicking it does, so a report
  reached by cycling stops carrying an unread dot.
- The scan keeps reports first, then plain text, then source, as `match_paths`
  documented; sorting the whole catalog alphabetically had quietly put `Cargo.toml`
  above the report that talks about it.
- Developer diagnostics are English throughout (one Chinese `eprintln!` was left in the
  single-instance code), and a `Cargo.toml` comment that was Chinese is too.

## v0.4.0 — jump to anything, and write when you have to

Everything since v0.3.0. Reading a report used to be linear: you scrolled, and when the report pointed at code you scrolled until you found the line. This release makes it a map -- every heading, every `path:line` reference and every error in a log is a place you can go to -- and adds the two things that were missing around it: a way to write a short Markdown draft, and a way to make double-clicking a `.md` open this window.

### Hand a file to someone else

- Right-clicking a **tab** offers the three entries VS Code puts there: **Copy Path**, **Copy Relative Path** and **Reveal in File Explorer**. The path goes out in the forward-slash form an `@path:line` reference uses, so it pastes into a chat, an explorer address bar or a terminal unchanged; the relative form is the one the breadcrumb shows -- relative to the folder being read, so a colleague with the same tree can use it, with the absolute path as the answer for a file outside that folder; revealing selects the file in its folder, which is where it gets attached to a chat. All three act on the tab that was right-clicked rather than on the active one, so a background file can be shared without switching to it; a repository view copies and reveals the repository itself.
- The menu takes the same keys as a desktop menu: arrows move, Enter runs, Escape leaves, and any other key dismisses it and is left to the page.

### Quick open takes any path

- **Paste a complete path** into `Ctrl+P` and Enter opens it, wherever it points: a file outside the scan root, one deeper than the scan depth, or a kind the scan does not index. The row sits first in the list, so it is what Enter hits. The quotes Explorer's *Copy as path* adds and the trailing space a terminal copy leaves behind are stripped, `./` and `../` are folded away, and a folder resolves to its newest report -- the same rule a dropped folder follows. A path this window cannot render is not offered, so a pasted `.png` is "no match" rather than mojibake.
- `Ctrl+P` now also works while the find bar has focus, so a file is one keystroke away from wherever you are.

### A bare `mdv` reopens where you left off

- With no arguments, **`mdv` opens what the last launch was pointed at**: the same file, or the same folder -- and a folder means its newest report, with the inbox and quick open rooted there. Before this, a bare launch always meant "the newest `.md` in the current directory", which is a guess, and a wrong one when the next run starts somewhere else.
- The first launch, and a remembered path that has since been deleted or renamed, fall back to that guess. An explicit argument wins, `--diff` on its own is still only the repository view, and a bare launch while a window is already open still just raises it.
- It is stored as `"last"` in the same config file as the language and theme, so there is no new file to find or clean up, and a config from an older version keeps loading.

### The sidebar is a file tree, and quick open searches it

- The **inbox** is gone. The sidebar lists the root as a **file tree**: folders first, alphabetical, expandable to any depth, one directory read at a time, so browsing a repository costs nothing at startup. Source files and logs are rows like the reports, which is the point -- a .rs used to be invisible in the sidebar.
- Reports changed since you last opened them still carry the **unread dot**, so "a new report arrived" survives the change; the tree re-lists itself after a debounced filesystem change, and the row of the document on screen is highlighted.
- **Quick open is now the tree's search box**: a fuzzy subsequence match (`csplain` finds `crates/core/src/plain.rs`), with bonuses for word starts, consecutive runs and a hit inside the file name, and the matched characters highlighted so a surprising hit explains itself. Ranking is stable between keystrokes, and a pasted complete path still wins.
### New file, and a draft pad

- **`Ctrl+N`** (or the **+** beside the sidebar's 文件 head) creates `name.md` in the folder the tree is showing and opens it in a **draft pad**: raw Markdown in a textarea, the tree still beside it. `Ctrl+E` toggles between writing and reading, and `Ctrl+S` saves -- a second after your last keystroke it also autosaves, so closing the window cannot lose a paragraph.
- It is for the message you have to send, not for maintaining documents: any Markdown tab can be drafted in, while a log, a source file or a repository view refuses. An existing name is opened rather than truncated, and a name without `.md` gets one -- the pad writes Markdown and nothing else.
- A draft is a real file: the tree lists it, a bare `mdv` reopens it, and sending it to someone is attaching it. This is the first thing in mdv that writes, so the DESIGN non-goal now reads "no rich editing" instead of "no Markdown editing".


### Double-clicking a .md, and no console flash

- **`mdv --register`** makes mdv the handler for `.md` and `.markdown` (or any list, via `--ext`), so double-clicking a report in Explorer opens it here. It writes per-user keys under `HKCU\Software\Classes` through `reg.exe` -- no administrator, no installer, no new dependency -- and registers the executable it was run from.
- Windows has guarded an extension's *default* handler with a `UserChoice` hash since version 8, and no application may write it. So the command registers the ProgID, the open command and the extension's `OpenWithProgids`, sets the default only where Windows has no choice recorded yet, and prints the one-click reminder for the case where it does.
- mdv is a console application (`--help`, `--version` and `--register` print in the terminal). Launched by Explorer it used to flash a black console window next to the reader; it now hides a console it owns and leaves a shell's console alone, which is what keeps terminal output readable.
### References in a report are links

- A `path:line` reference -- in inline code, in a table, in a sentence -- is now a **link**: click `services/pay/retry.go:142` and the file opens in a tab with that line marked, `142-158` marks the range. Relative references are tried against the folder being read, then the report's own folder, then the working directory, so a report written next to the code and one written from the repository root both work. A reference to something that is not there says so instead of silently doing nothing.
- The tooltip is the reference itself, so it can be copied from the status bar before clicking.

### Navigation

- **`Ctrl+Shift+O` jumps to a heading by name**, filtered as you type, each row showing its line number. On a 3000-line report that is the difference between scrolling and arriving.
- **The current heading stays pinned** under the breadcrumb while you read, with its parent headings as clickable crumbs. Long reports stop being a place where you forget which section you are in.
- **`Ctrl+Shift+E` puts the keyboard in the file tree**: arrows walk and fold, Enter opens, Escape hands the keyboard back to the document. The tree was mouse-only, which was a hole in a reader that is otherwise all keys.
- **Logs show their errors on the scrollbar**: a tick per error and warning, red and amber, clickable. `F8` / `Shift+F8` walk them, which is how VS Code walks its problems.
- **An empty `Ctrl+P` lists what you were reading**, most recent first, before the rest of the tree. The list is remembered across restarts.

### Reading comfort

- **`Ctrl+=` / `Ctrl+-` / `Ctrl+0`** zoom the whole window (80%-200%), remembered. The breadcrumb, the tree and the article stay in proportion.
- **`Alt+Z` (or the toolbar button) wraps long code lines.** Off by default: code in a report keeps the columns its author typed until you ask otherwise.
- **Find has options**: `Alt+C` match case, `Alt+W` whole word, `Alt+R` regular expression, with an invalid pattern reported as such instead of "no match".
- **`mdv` restores the tabs you had open**, not just the last one: a session that ended with four reports starts with four tabs. A tab that was deleted in the meantime is dropped quietly.

## v0.3.0 — read the code, not just the report

Everything since v0.2.0. Two things change: any source file can be opened and read as a tab, and the repository view becomes a tab like the reports -- the first step of the split view.


### Source files

- **Any source file opens as a tab**: `mdv src/main.rs`, quick open, or a drop. One row per line with a clickable number, so `@src/main.rs:41` is a reference you can paste back into a prompt. Clicking a line number copies it -- logs get that for free too.
- **Syntax coloured** with the highlight.js that was already embedded for code blocks, applied to a whole 120-line block at a time and only when the block comes near the viewport, so a 100k-line generated file opens instantly. Colouring a block in one pass and re-splitting the markup per line keeps multi-line comments and docstrings coloured.
- **Read from the top, not the tail**: a log's interesting end is its end, a source file's is its start. An oversized file keeps its head and says how much was left out.
- **No log semantics**: source code goes through its own renderer (`mdv-core::code`), so a line that says `Error` is not tinted as a failure, a leading `[14:22:01]` is not dimmed as a timestamp, and stack frames are not grouped. The file is still watched, so an agent editing it updates the view in place.
- Quick open and drop accept source files, each kind with its own scan budget so a large `src/` tree cannot crowd the reports out of the list; the inbox stays a list of reports.
- No symbol outline yet: the outline pane is hidden for a source file rather than left empty. A language the vendored highlighter does not carry (PowerShell, Dart) still opens, numbered and flat.

### Diff opens as a tab

- `mdv --diff` no longer takes over the window: the repository view is a **tab**, so you can switch back to what you were reading, and `mdv --diff report.md` gives you both. The view itself is unchanged (dual line numbers, word-level marks, hunks in the outline, live refresh).
- This is the first step of the split view, which is the next release; the view still fills the content area until then.
- Single-instance forwarding works again while a repository view is open: `mdv other.md` adds the file as another tab instead of being ignored.
- The tab and the window title read `<revision> · <repository>` (`working tree · mdv-viewer`), so two repository views can be told apart.

### Measured

| Metric | Value |
|---|---|
| Cold start (process start → window handle, median of 5) | **217 ms** |
| Binary (release, LTO + strip, mermaid included) | **3.76 MB** |
| Unit tests | **121** (91 core + 30 app) |

## v0.2.0 — logs become readable, and the window learns a few habits

Everything since v0.1.0. The release that makes a *failed run* readable, not just a finished report.

### Logs

- **Script errors, stack traces and assertions are shown as errors**: a `.log` / `.txt` view now recognises the output of a failed command, not just formal log levels. Python tracebacks, `ModuleNotFoundError:`, `AssertionError` (including pytest's `E` marker), Rust's `assertion ... failed`, `command not found`, PowerShell's `is not recognized as`, `npm ERR!`, `error TS2304` and a nonzero `exit status` are all tinted and listed in the outline. A stack frame keeps the colour of the error above it and stays out of the outline, so a 30-line traceback reads as one block.
- Precision is deliberate: an explicit level token still wins over an error shape inside the message, so a `WARN` that quotes `permission denied` stays a warning, and `--ignore-shader-error=1` still stays `Info`.
- Measured cost of the extra scanning: 10 MB / 150k ordinary lines renders in **127 ms**, 2 MB / 80k dense error lines in **103 ms**, one pass over the file.

### Reading

- **Quick open finds logs too**: `Ctrl+P` lists `.log` / `.txt` / `.jsonl` and the other plain-text formats next to the reports, instead of a log being reachable only from the command line. Plain text has its own scan budget, so a directory full of dumps cannot push the `.md` files out of the list.
- **Back and forward**: `Alt+←` / `Alt+→` walk back through the tabs you visited and the passages you jumped to from the outline or a footnote, landing on the spot you left rather than at the top of the file. Closed tabs drop out of the history instead of breaking it.
- **Reopen a closed tab** with `Ctrl+Shift+T`, up to 20 deep. A closed file whose tab is already open again, or whose file has been deleted, is skipped rather than wasting the keypress; with nothing left to restore you get a toast instead of silence.
- **Drop a file on the window** to open it. A folder opens the newest report inside it. The whole window lights up as a drop target while a file is over it, and only files the viewer can render are accepted -- an image or an archive is ignored instead of being shown as mojibake.

### Measured

| Metric | Value |
|---|---|
| Cold start (process start → window handle, median of 5) | **217 ms** |
| Binary (release, LTO + strip, mermaid included) | **3.75 MB** |
| A 10 MB log file rendered | **127 ms** |
| Unit tests | **109** (83 core + 26 app) |

## v0.1.0 — first release

A Markdown report viewer in Rust, built for the "code is no longer hand-written, but the reports still have to be read" workflow.

### Rendering

- **Block-level incremental updates**: a changed file only replaces the blocks that changed, never the whole article.
- **Scroll anchoring**: the block at the top of the viewport is pinned back after every update, so reading while the file grows does not jump.
- **Follow mode**: within 120px of the bottom it follows (`tail -f` semantics); scroll up and it stops, showing only a "↓ N updates" pill.
- **List-item second-level diff**: appending a bullet inserts one `<li>` instead of re-rendering the whole list.

### Reading

- Tabs, each remembering its own reading position; `Ctrl+W` close, `Ctrl+Tab` cycle, `Ctrl+P` quick open.
- **Inbox** sidebar: reports ordered by modification time, unread dots, click to open.
- **Outline** sidebar: highlights the current section while scrolling, click to jump.
- mermaid flowcharts and sequence diagrams rendered inline, degrading to source on syntax errors.
- Full GFM (tables, task lists, footnotes, autolinks) plus Chinese typography (no `justify`, no punctuation at line starts).

### Code

- Code blocks and diff rows are syntax coloured, with a palette tuned for both the dark and the light theme.
- The highlighter is a 40KB gzipped vendored bundle (highlight.js) rather than ~1MB of `syntect`; it runs in the WebView that is already there, so the binary grew by 50KB.
- In diffs, syntax colours and word-level marks coexist: the marks are collected first, the line is coloured, then the marks are re-applied over the result.

### Diff view

- `mdv --diff` renders the repository's uncommitted changes (`--staged`, `--path`): dual line numbers, word-level marks, hunks in the outline, click a line number to copy `@path:line`, and live refresh while files change.
- Untracked files are rendered as additions; running outside a repository is a clean error instead of an empty window.

### Interface

- Light / dark / auto theme toggle in the toolbar, remembered across restarts and applied before first paint. `auto` follows the system theme live; the native title bar follows the choice.
- Find in document with `Ctrl+F` (or `/`): match counter, `Enter` / `Shift+Enter` to step, matches painted through the CSS Custom Highlight API so incremental updates cannot destroy them.


- UI language setting (`auto` / `中文` / `EN`) in the toolbar, persisted across restarts. `auto` follows the system locale; an explicit choice wins; `MDV_LANG` overrides detection.
- The whole interface is bilingual. Switching language repaints the chrome without touching the document, the scroll position or any open tab.

### Workflow

- **Single-instance forwarding**: `mdv report.md` pushes the file into the open window (61ms measured) instead of opening another.
- **Quote back-reference**: select text, press `y`, get `@path:lines` plus a quote block on the clipboard, ready to paste back to the agent.
- `MDV_DEBUG=1` logs the op kind of every incremental update.

### Measured

| Metric | Value |
|---|---|
| Cold start | 306 ms |
| Binary (release, mermaid included) | 3.2 MB |
| Second launch forwarding | 61 ms, process count stays at 1 |
| Resident private memory | 233 MB (37 + 196 in WebView2) |
| Unit tests | 60 |

### Known limitations

- No KaTeX yet: `$x$` shows as unrendered monospaced text.
- No global hotkey and no revision history / diff view yet.

### Stack

Rust with `wry`/`tao` on the system WebView2, built by cargo alone — no npm, no node_modules, no frontend bundler.
