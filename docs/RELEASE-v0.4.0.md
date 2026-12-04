<p><b>English</b> · <a href="https://github.com/wuxuef2/mdv-viewer/blob/main/docs/RELEASE-v0.4.0.zh-CN.md">简体中文</a></p>

> A Markdown report viewer in Rust, built for reading agent-generated reports.

You no longer write code by hand, but you still have to read everything your agent produces. mdv is the reading terminal for that job.

**v0.4.0 is the release that turns reading into navigation.** Until now a report was a thing you scrolled: the report said the retry logic lives in `services/pay/retry.go:142`, and you scrolled until you found line 142. Now that sentence is a link, the headings stay pinned as you read, `Ctrl+Shift+O` jumps to a section by name, and a 10 MB log shows where its errors are on the scrollbar.

Two smaller additions came with it, both about the edges of reading. mdv can now **create a Markdown file and let you write in it** -- `Ctrl+N`, a textarea, autosave, back to reading with `Ctrl+E` -- for the long message you have to send a colleague. And `mdv --register` makes **double-clicking a `.md` in Explorer open it here**, without an administrator or an installer.

---

## New in v0.4.0

### Every reference is a link

- A `path:line` reference -- in inline code, in a table, in a sentence -- is a link. Click `services/pay/retry.go:142` and the file opens in a tab with that line marked; `142-158` marks the range. Its folder becomes the tree's root, so the neighbourhood is one click away.
- Relative references resolve against the folder being read, then the report's own folder, then the working directory, so a report written next to the code works as well as one written from the repository root. A reference to something that is not there says so.
- References are recognised in inline code, tables and prose, and deliberately **not** inside a code fence: a path in a fence is text being read. `http://host:8080` is not a reference either.

### Navigation

- **`Ctrl+Shift+O` jumps to a heading by name**, filtered as you type, each row carrying its line number.
- **The current heading stays pinned** under the breadcrumb, with its parents as clickable crumbs.
- **`Ctrl+Shift+E` puts the keyboard in the file tree**: arrows walk and fold, Enter opens, Escape hands the keyboard back to the document.
- **Logs show their errors on the scrollbar**: a tick per error and warning, clickable; `F8` / `Shift+F8` walk them.
- **An empty `Ctrl+P` lists what you read last**, before the rest of the tree.
- **`mdv` restores the tabs you had open**, not just the last one.

### Reading comfort

- **`Ctrl+=` / `Ctrl+-` / `Ctrl+0`** zoom the whole window (80%-200%), remembered.
- **`Alt+Z`** wraps long code lines, remembered. Off by default: code keeps the columns its author typed.
- **Find has options**: `Alt+C` match case, `Alt+W` whole word, `Alt+R` regular expression.

### Writing, when you have to

- **`Ctrl+N`** (or the **+** beside the sidebar's 文件 head) creates `name.md` in the folder the tree is showing and opens it in a **draft pad**: raw Markdown in a textarea, the tree still beside it. `Ctrl+E` toggles writing and reading; `Ctrl+S` saves and a second after your last keystroke it autosaves, so closing the window cannot lose a paragraph.
- It is for the message you have to send, not for maintaining documents: any Markdown tab can be drafted in, while a log, a source file or a repository view refuses. A name that already exists is opened rather than truncated, and a name without `.md` gets one.

### Double-clicking a .md

- **`mdv --register`** makes mdv the handler for `.md` and `.markdown` (or any list, via `--ext`). It writes per-user keys under `HKCU\Software\Classes` through `reg.exe` -- no administrator, no installer, no new dependency -- and registers the executable it was run from.
- Since Windows 8 the *default* handler of an extension is guarded by a `UserChoice` hash no application may write, so the command sets the default only where Windows has no choice recorded yet and prints the one-click reminder for when it does.
- Launched by Explorer, a console application used to flash a black window beside the reader. mdv now hides a console it owns and leaves a shell's console alone, which is what keeps `--help` and `--register` readable in a terminal.

## Install

Download `mdv-v0.4.0-win64.zip`, unzip, run `mdv.exe`. Nothing to install.

Needs Windows 10/11 with the system WebView2 (already present by default).

```powershell
mdv report.md                      # open one report
mdv src\main.rs                    # open the code it talks about
mdv a.md b.md                      # two tabs
mdv app.log                        # logs get the level/error treatment
mdv --diff                         # what the agent just changed
mdv reports\                       # the newest report in that directory
mdv --register                     # double-clicking a .md opens it here from now on
```

While it is running, `mdv other.md` adds the file to the existing window and exits in 61ms.

## Measured

| Metric | Value |
|---|---|
| Cold start (process start → window handle, median of 5) | **183 ms** |
| Binary (release, LTO + strip, mermaid included) | **3.86 MB** |
| Unit tests | **144** (100 core + 44 app) |

Being precise about "lightweight": startup (seconds → milliseconds), disk (400MB → 4MB) and mental load (an IDE → a reader) are an order of magnitude better. Memory is only 2–4× better, because rendering is delegated to Chromium — which is what buys mermaid, Chinese typography and text selection for free.

## Keys

| Key | Action |
|---|---|
| `j` / `k` | Scroll by a line |
| `d` / `u` | Half a screen |
| `Space` | Full screen |
| `g` / `G` | Top / bottom (and resume following) |
| `f` | Toggle follow mode |
| `y` | Copy the selection as a quote |
| `/` or `Ctrl+F` | Find in document (`Alt+C` / `Alt+W` / `Alt+R` for case, word, regex) |
| `Ctrl+P` | Quick open: reports, logs, source files, recent files |
| `Ctrl+Shift+O` | Jump to a heading by name |
| `Ctrl+Shift+E` | Keyboard into the file tree |
| `Ctrl+N` / `Ctrl+E` / `Ctrl+S` | New draft / draft pad / save the draft |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom |
| `Alt+Z` | Wrap long code lines |
| `F8` / `Shift+F8` | Next / previous error or warning in a log |
| `Ctrl+B` | Show/hide the sidebar |
| `Ctrl+W` | Close the current tab |
| `Ctrl+Shift+T` | Reopen the last closed tab |
| `Ctrl+Tab` | Cycle tabs |
| `Alt+←` / `Alt+→` | Back / forward through reading positions |
| `Ctrl+R` | Force reload |

## Stack

Rust with `wry`/`tao` on the system WebView2, **built by cargo alone**: no npm, no node_modules, no frontend bundler. The frontend is a handful of static files inlined into the binary with `include_str!`.

mermaid's 5.49MB bundle is gzip-embedded (1.59MB) and only decompressed when a diagram actually appears, so startup is unaffected. The file association is written through `reg.exe` and the shell notification is one hand-written `extern` declaration, so registering a file type did not cost a registry crate.

## Known limitations

- **No symbol outline for source files**: `Ctrl+F` is how you find a name in a long file, and the outline pane is hidden rather than left empty. Colour comes from the vendored highlight.js, so a language it does not carry (PowerShell, Dart) opens flat.
- **No split view yet**: a report and a diff cannot sit side by side; that is the next big iteration, in its own release.
- **No KaTeX yet**: `$x$` shows as unrendered monospaced text.
- **Writing is a draft pad, not an editor**: no toolbar, no WYSIWYG, no live preview while typing -- and if something else rewrites the file while the pad is open, leaving the pad writes yours over it rather than merging.
- **`--register` registers the exe you ran it from**: move the exe and run it again. On a machine where Windows already has a `.md` default recorded, one click in *Open with → Always* is still needed.
- No revision history, no PDF export, no global hotkey.

## Checksums

This release ships a `.sha256` file. Verify with:

```powershell
Get-FileHash .\mdv-v0.4.0-win64.zip -Algorithm SHA256
```
