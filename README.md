<p align="center">
  <img src="assets/icon-256.png" width="112" alt="mdv">
</p>

<h1 align="center">mdv</h1>

<p align="center">A Markdown report viewer built for the agent era</p>

<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a></p>

You no longer write code by hand, but you still have to read everything your agent produces. mdv is the reading terminal for that job.

![tabs, file tree and outline](docs/screenshot-tabs.png)

## What it solves

| The pain | What mdv does |
|---|---|
| Starting a 1GB editor to read 2000 words | A small standalone window, 217ms cold start |
| The agent is writing; the page either freezes or jumps around | **Block-level and list-item-level incremental rendering + scroll anchoring**, so reading survives a live file |
| Getting yanked away mid-read | Follows the tail only when you are near it; scroll up and it stops, showing just a "↓ N updates" pill |
| A 3000-line report with no map | **Outline** sidebar, highlights the current section, click to jump |
| A dozen reports a day, scattered over folders | **File tree** sidebar: browse anything under the root, reports changed since you last looked marked unread |
| Comparing several reports | **Tabs**, each remembering its own reading position |
| Reports containing flowcharts | **mermaid rendered inline**, falling back to source on syntax errors |
| "The report is ready" | `mdv report.md` lands in the **already-open window** (61ms), no new window |
| A failed command's 4000 lines of output | **Log view**: errors tinted, in the outline, and stack frames grouped under the error that threw them |
| The report is not enough; you need the code itself | **Any source file as a tab** (`mdv src/main.rs`): numbered, syntax coloured, watched |
| Replying means retyping context | Select text, press `y` → an `@path:lines` quote on the clipboard |

## Measured

Windows 11, Rust 1.100, WebView2 158:

| Metric | Value |
|---|---|
| Cold start (process start → window handle, median of 5) | **183 ms** |
| Binary (release, LTO + strip, mermaid included) | **3.86 MB** |
| A 10 MB log file rendered | **127 ms** |
| Second launch forwarding | **61 ms**, process count stays at 1 |
| Resident private memory | **233 MB** (37 in mdv, 196 in WebView2 children) |
| Frontend build chain | none (no npm, no node_modules, no bundler) |

**Being precise about "lightweight":** what is an order of magnitude lighter than VS Code is the **startup** (seconds → milliseconds), the **disk footprint** (400MB → 3MB) and the **mental load** (an IDE → a reader).

Memory is only 2–4x lighter, not 10x, because rendering is delegated to Chromium — which is what buys mermaid, Chinese typography and text selection for free. If memory ever becomes the top priority, the only effective move is native painting (egui, 30–70MB), at the cost of rebuilding all of that. See `DESIGN.md` §4.3 and §11.10.

mermaid's bundle is 5.49MB, which would multiply the binary. It is **gzip-embedded (1.59MB) and only decompressed when a diagram appears**, so startup is unaffected.

## Build and run

```powershell
cargo build --release
.\target\release\mdv.exe report.md
```

Requires Rust stable with the MSVC toolchain; at runtime it uses the system WebView2 (present by default on Windows 10/11).

Compiling the exe icon calls `rc.exe` from the Windows SDK (installed with Visual Studio). If it is missing you get a warning and the build still succeeds.

**No npm, no node_modules, no frontend build step.** The frontend is three static files (`web/index.html`, `web/app.js`, `web/style.css`) inlined into the binary with `include_str!`.

### Usage

```powershell
mdv report.md                      # open one report
mdv a.md b.md c.md                 # open three tabs
mdv src\main.rs                    # open a source file
mdv reports\                       # open the newest report in that directory
mdv                                # reopen what the last launch opened
mdv --register                     # double-clicking a .md opens it here from now on
```

**Single instance:** while mdv is running, `mdv other.md` does not open a new window. It adds the file to the existing window, switches to it and exits (61ms). That is exactly what an agent should call when it finishes a report.

**With no arguments, `mdv` reopens where the last launch pointed**: the same file, or the same folder -- and a folder means its newest report, exactly as `mdv <folder>` does, with the file tree and quick open rooted there. So a run that ends in one directory and a session that starts in another still land in the same place. The first launch, and a remembered path that has since been deleted or renamed, fall back to the newest report in the current directory. An explicit argument always wins, `--diff` on its own still opens only the repository view, and a bare `mdv` while a window is already open just brings it forward.

**Quick open** (`Ctrl+P`) filters everything under the scan root by file name or path. Logs, plain text and source files are in the same list as the reports: the `.log` and the `.rs` behind the report you are reading are one keystroke away.

**Paste a complete path** into quick open and Enter opens it, wherever it points: a file outside the scan root, deeper than the scan depth, or of a kind the scan does not index. That row sits first, so Enter hits it; the quotes Explorer's *Copy as path* adds and the trailing space a terminal copy leaves behind are stripped, `./` and `../` are folded away, and a folder resolves to its newest report -- the same rule a dropped folder follows. A path this window cannot render (an image, an archive) is not offered, so pasting one says "no match" rather than showing mojibake. `Ctrl+P` also opens from the find bar, so a file is reachable from wherever you are.

**Drag a file onto the window** to open it as a tab, or a folder to open the newest report inside it. A drop is only accepted for files this window can render (Markdown, logs, plain text, source code, folders); dropping an image or an archive is ignored rather than shown as mojibake.

**Right-click a tab** for what you need to hand a file to someone else, in the place VS Code puts it: *Copy Path* puts the file's absolute path on the clipboard, *Copy Relative Path* puts the path relative to the folder mdv is reading (the form the breadcrumb shows, and the one a colleague with the same tree can use), and *Reveal in File Explorer* opens its folder with the file selected, ready to attach to a chat. Paths come out in the same forward-slash form an `@path:line` reference uses, so they paste into a chat, an explorer address bar or a terminal unchanged. All three act on the tab you right-clicked rather than on the one you are reading, so a background file can be shared without switching to it; a repository view copies and reveals the repository itself, and a file outside the scanned folder gets its absolute path from *Copy Relative Path* too, since `..` chains are not something the receiver can resolve.

### Find

`Ctrl+F` (or `/`) opens a find bar. `Enter` / `Shift+Enter` step through the matches, `Esc` closes it.

Matches are painted with the CSS Custom Highlight API rather than by injecting markup: every incremental update rewrites text nodes, so wrapped `<mark>` elements would be destroyed by the next patch. The ranges are re-computed after each update instead.

It searches the whole rendered document, not just the visible part -- in a log that means every loaded line. The scan stops at 4000 hits so a one-character query cannot freeze the window.

### Logs and plain text

`.log`, `.txt`, `.jsonl` and their friends are not rendered as Markdown: one line stays one line, with a selectable line number.

Errors are found in three ways, in this order. A **capitalised error word** anywhere in the line counts (`Failed`, `ERROR`) — lowercase ones do not, because command lines contain things like `--ignore-shader-error=1`. An **explicit level token** near the start of the line wins over both others, so a `WARN` line that quotes `permission denied` stays a warning. Failing those, the **shape of the line** decides: a Python traceback head, `ModuleNotFoundError:`, an `AssertionError` (including pytest's `E` marker), Rust's `assertion ... failed`, `command not found`, PowerShell's `is not recognized as`, `npm ERR!`, `error TS2304`, or a nonzero `exit status`.

A stack frame is a continuation, not a new error: frames keep the colour of the error above them and stay out of the outline, so a 30-line traceback reads as one block instead of 30 alarms.

Only the tail 8MB of a huge log is read, announced at the top of the view.

### Source code

Sometimes the report about a change is not enough and you need the code itself. Any source file opens as a tab:

```powershell
mdv src\main.rs
```

- **Numbered lines**: one row per line, so `@src/main.rs:41` is a reference you can paste back into a prompt, exactly like a diff's line numbers. Click a line number to copy it.
- **Syntax coloured** with the same vendored highlighter and palette as code blocks, applied per 120-line block and only when the block comes near the viewport -- a 100k-line generated file opens instantly and colours itself as you scroll.
- **Live**: the file is watched, so an agent rewriting the code updates the view without moving your scroll position, the same as a report.
- **Read from the top**: a log's interesting end is its end, a source file's is its start, so an oversized file keeps its head and says how much was left out.
- **No log semantics**: a line that says `Error` is not tinted as a failure, because in code it usually is not. Level colouring belongs to logs.

Source files are in the file tree, in quick open (`Ctrl+P`) and can be dropped on the window. Quick open keeps their scan budget separate, so a large `src/` tree cannot push the reports out of the list.

There is no symbol outline or folding yet -- `Ctrl+F` is how you find a name in a long file. Colour comes from the vendored highlight.js and its 36 grammars (listed in `web/vendor/README.md`); a language it does not carry (PowerShell, Dart) still opens, numbered and flat.

### Double-clicking a .md (Windows)

`mdv --register` makes mdv the handler for `.md` and `.markdown`, so a double-click in Explorer opens the file here instead of in whatever used to open it:

```powershell
mdv --register                     # .md and .markdown
mdv --register --ext md,log,txt    # any list you like
mdv --unregister                   # undo, with the same --ext
```

It writes per-user keys under `HKEY_CURRENT_USER\Software\Classes` (`mdv.Markdown`, its `shell\open\command`, and each extension's `OpenWithProgids`), so no administrator is needed and nothing is installed. It registers *the executable you ran it from*: move the exe and run it again.

Two things worth knowing. Windows 8 and later protect the default handler of an extension with a `UserChoice` hash no application may write, so when a default is already recorded, mdv still appears in **Open with** and one click on *Always use this app* finishes the job -- `--register` prints that reminder. And because mdv is a console application, launched from Explorer it would otherwise flash a black window beside the reader; it hides the console it owns and leaves a terminal's console alone, which is what keeps `mdv --help` and `--register` readable when you do run them from one.
### Following a reference

A report that talks about code names the place: `services/pay/retry.go:142`. That is a link now. Click it and the file opens in a tab with the line marked -- `:142-158` marks the range -- and its folder becomes the tree's root, so the neighbourhood is one click away. Relative references are resolved against the folder being read, then the report's own folder, then the working directory, which is what makes a report written next to the code work as well as one written from the repository root. A reference to a file that is not there says so instead of doing nothing.

References are recognised in inline code, in tables and in prose, and deliberately **not** inside a code block: a path inside a fence is text being read, not a target. `http://host:8080` is not a reference either.
### Drafting

Sometimes the thing you have to write is not a report: a long message to a colleague, a checklist, the paragraph you will paste into a chat. `Ctrl+N` -- or the **+** beside the sidebar's 文件 head -- creates `name.md` in the folder the tree is showing and puts you in the **draft pad**: the raw Markdown in a textarea, the tree still beside it.

- `Ctrl+S` saves, and a second after your last keystroke it autosaves, so closing the window cannot lose a paragraph.
- `Ctrl+E` goes back to reading -- the same file, rendered -- and `Ctrl+E` again returns to the pad. Any Markdown tab can be opened this way; a log, a source file or a repository view refuses, because those are read here, not rewritten.
- A draft is a **real file**: the tree lists it, a bare `mdv` reopens it, and sending it to someone is attaching it. A name that already exists is opened rather than truncated, and a name without `.md` gets one.
- While the pad is open the textarea is the truth: if something else rewrites that file meanwhile, leaving the pad writes yours over it. Going back to reading follows the file on disk again.

What it is not: a rich editor. No formatting toolbar, no WYSIWYG, no live preview while typing -- the pad is plain text and the renderer takes over when you leave it. That is the point: the window stays a reader that can also hold a notepad.
### Theme

![Dark theme](docs/screenshot-dark.png)

The toolbar's sun/moon button cycles `auto -> light -> dark`. `auto` follows the operating system and follows it live if you switch the system theme; an explicit choice wins over it. The native title bar follows along.

The choice is remembered in the same config file as the language, and it is baked into the page at start-up, so there is no flash of the wrong theme.

### UI language

The toolbar's rightmost button shows `自动 / 中文 / EN`; click it to cycle. `auto` follows the system locale, an explicit choice wins over it, and the setting is remembered across restarts.

The preference lives in `%LOCALAPPDATA%\mdv\config.json`, falling back to next-to-the-executable and then the working directory when that is not writable. `MDV_LANG=zh` or `MDV_LANG=en` overrides auto-detection.

Document content is never touched — only the interface chrome switches language.

## Diff mode

![Diff mode: dual line numbers, word-level marks, hunks in the outline](docs/screenshot-diff.png)

```powershell
mdv --diff                  # everything uncommitted, against HEAD
mdv --diff --staged         # staged only
mdv --diff --path services  # limit to a subdirectory
```

This answers "what did the agent just change?" in the window you are already reading in. It reads; it does not edit, so it is not a replacement for an IDE diff.

It opens as a **tab**, so it lives in the same strip as the reports it talks about, and `mdv --diff report.md` gives you both.

What it gives you:

- **Dual line numbers** (old and new), so a reference is unambiguous
- **Word-level marks**: only the words that actually differ are highlighted, not whole lines
- **Syntax coloured** for the common languages, in both themes
- **Hunks in the outline**, so the sidebar doubles as navigation in a 40-hunk change
- **Click a line number** to copy `@path:line` for pasting back into a prompt; deleted lines say so
- **Live**: the repository is watched, so the view follows an agent's edits within ~150ms without moving your scroll position
- **Untracked files included** -- `git diff` never shows them, and "a new file appeared" is exactly what must not be missed

Limits, stated plainly: unified only (side-by-side is the next release), read-only, no hunk folding, and it shows uncommitted work against `HEAD`. For "what changed in this PR", use GitHub or ask the agent to write a report.

### Keys

| Key | Action |
|---|---|
| `j` / `k` | Scroll by a line |
| `d` / `u` | Half a screen |
| `Space` / `Shift+Space` | Full screen |
| `g` / `G` | Top / bottom (and resume following) |
| `f` | Toggle follow mode |
| `y` | Copy the selection as an `@path:lines` quote |
| `Ctrl+P` | Quick open: reports, logs, source files, and the files you read last (an empty query lists them) |
| `Ctrl+B` | Show/hide the sidebar |
| `Ctrl+W` | Close the current tab |
| `Ctrl+Shift+T` | Reopen the last closed tab (up to 20 back) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle tabs |
| `Alt+←` / `Alt+→` | Back / forward through reading positions: earlier tabs, and the passages you jumped to from the outline or a footnote |
| `Ctrl+N` | New Markdown draft in the folder the sidebar is showing |
| `Ctrl+E` | Draft pad: raw Markdown to write in, and back to reading |
| `Ctrl+S` | Save the draft (it also autosaves a second after you stop typing) |
| `Ctrl+R` | Force reload |

## Layout

```
crates/core/     pure logic, no UI dependencies, 91 unit tests
  block.rs       Markdown -> top-level blocks (HTML, line ranges, outline, list items)
  patch.rs       block diff plus list-item second-level diff -> cursor instructions
  doc.rs         reread -> change detection -> Patch
  quote.rs       selection -> @path:lines quote
  watch.rs       notify plus a coalescing window (150ms quiet, 400ms cap)
  plain.rs       log / plain-text rows (levels, timestamps, error outline)
  code.rs        source files: numbered rows plus the grammar to colour them
  inbox.rs       one directory at a time for the tree; the catalog and fuzzy ranking for quick open

crates/app/      wry + tao shell, IPC, tab management, single-instance forwarding
  single.rs      hands files to the resident instance, then exits
  build.rs       compiles assets/icon.ico into the exe with rc.exe
web/             framework-free frontend: DOM updates, scroll position, mermaid, keys
  vendor/        the gzip-embedded mermaid bundle
assets/          application icon (generated by make_icon.py, tiered per size)
```

Data flow:

```
file changes -> notify (coalesced) -> reparse -> block hash diff -> instructions
             -> WebView2 replaces only the changed blocks (lists only changed <li>)
             -> the block at the top of the viewport is pinned back in place
```

## Conventions

Working conventions live in **[AGENTS.md](AGENTS.md)** ([中文](AGENTS.zh-CN.md)) and are the source of truth for anyone touching this repo:

- **Code comments, commit messages and developer diagnostics are English**; the interface ships in both Chinese and English; the CJK test fixtures stay Chinese on purpose.
- Commit messages follow Conventional Commits, one logical change per commit.
- Every reader-facing document ships as an English/Chinese pair, cross-linked at the top; changing one side means changing the other in the same commit.
- Comments are not retyped by hand when translating: `scripts/apply_cmtmap.py` applies an exact-line map (`scripts/cmtmap-*.json`) so the code is provably untouched.

## Diagnostics

```powershell
$env:MDV_DEBUG = "1"      # log rev / total / op kinds per update (INNER = in-block update)
$env:MDV_PORT_FILE = "C:\tmp\mdv-port.txt"   # override the single-instance port file
```

## Known limitations

- **No KaTeX yet**: `$x$` renders as unrendered monospaced text (the delimiters are drawn back through CSS).
- **No global hotkey** yet; use the taskbar or single-instance forwarding.
- No revision history or diff view.

## Verifying

```powershell
cargo test                                                  # 144 unit tests (100 core + 44 app)
powershell -ExecutionPolicy Bypass -File scripts\live-test.ps1   # real streaming acceptance run
```
