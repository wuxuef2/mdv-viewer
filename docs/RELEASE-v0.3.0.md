<p><b>English</b> · <a href="https://github.com/wuxuef2/mdv-viewer/blob/main/docs/RELEASE-v0.3.0.zh-CN.md">简体中文</a></p>

> A Markdown report viewer in Rust, built for reading agent-generated reports.

You no longer write code by hand, but you still have to read everything your agent produces. mdv is the reading terminal for that job.

**v0.3.0 is the release that lets you read the code itself.** Until now mdv showed you the report about a change, and the change as a diff; the code the report talks about was still a terminal or an editor away. Now any source file opens as a tab -- numbered, syntax coloured, and watched while the agent keeps editing it.

The other change is structural: `mdv --diff` is a tab now, not a mode that takes over the window. That is the first step of the split view, which gets its own release.

---

## New in v0.3.0

### Source files

- **Any source file opens as a tab**: `mdv src\main.rs`, quick open (`Ctrl+P`), a drop, or a link inside a report. One row per line with a clickable number, so `@src/main.rs:41` is a reference you can paste back into a prompt. Clicking a line number copies it -- log line numbers do the same now.
- **Syntax coloured** with the highlight.js already embedded for code blocks: a whole 120-line block is coloured at a time and only when it comes near the viewport, so a 100k-line generated file opens instantly and colours itself as you scroll. Multi-line comments and docstrings keep their colour.
- **Live**: the file is watched, so an agent rewriting the code updates the view in place without moving your scroll position, exactly like a report.
- **Read from the top**: a log's interesting end is its end, a source file's is its start, so an oversized file keeps its head and says how much was left out.
- **Not a log**: code goes through its own renderer, so a line that says `Error` is not tinted as a failure, and a stack frame is not grouped under an error that is not there.
- Quick open and drop accept source files, each kind with its own scan budget so a large `src/` tree cannot crowd the reports out of the list. The inbox stays a list of reports.

### The repository view is a tab

- `mdv --diff` no longer takes over the window: the view sits in the same tab strip as the reports, so you can switch back to what you were reading, and `mdv --diff report.md` gives you both.
- Single-instance forwarding works while a repository view is open: `mdv other.md` adds another tab instead of being ignored.
- The tab and the window title read `<revision> · <repository>` (`working tree · mdv-viewer`), so two repository views can be told apart.

## Install

Download `mdv-v0.3.0-win64.zip`, unzip, run `mdv.exe`. Nothing to install.

Needs Windows 10/11 with the system WebView2 (already present by default).

```powershell
mdv report.md                      # open one report
mdv src\main.rs                    # open the code it talks about
mdv a.md b.md                      # two tabs
mdv app.log                        # logs get the level/error treatment
mdv --diff                         # what the agent just changed
mdv reports\                       # the newest report in that directory
```

While it is running, `mdv other.md` adds the file to the existing window and exits in 61ms.

## Measured

| Metric | Value |
|---|---|
| Cold start (process start → window handle, median of 5) | **217 ms** |
| Binary (release, LTO + strip, mermaid included) | **3.76 MB** |
| Unit tests | **121** (91 core + 30 app) |

Being precise about "lightweight": startup (seconds → milliseconds), disk (400MB → 3MB) and mental load (an IDE → a reader) are an order of magnitude better. Memory is only 2–4x better, because rendering is delegated to Chromium — which is what buys mermaid, Chinese typography and text selection for free.

## Keys

| Key | Action |
|---|---|
| `j` / `k` | Scroll by a line |
| `d` / `u` | Half a screen |
| `Space` | Full screen |
| `g` / `G` | Top / bottom (and resume following) |
| `f` | Toggle follow mode |
| `y` | Copy the selection as a quote |
| `/` or `Ctrl+F` | Find in document |
| `Ctrl+P` | Quick open: reports, logs, plain text and source files |
| `Ctrl+B` | Show/hide the sidebar |
| `Ctrl+W` | Close the current tab |
| `Ctrl+Shift+T` | Reopen the last closed tab |
| `Ctrl+Tab` | Cycle tabs |
| `Alt+←` / `Alt+→` | Back / forward through reading positions |
| `Ctrl+R` | Force reload |

## Stack

Rust with `wry`/`tao` on the system WebView2, **built by cargo alone**: no npm, no node_modules, no frontend bundler. The frontend is a handful of static files inlined into the binary with `include_str!`.

mermaid's 5.49MB bundle is gzip-embedded (1.59MB) and only decompressed when a diagram actually appears, so startup is unaffected.

## Known limitations

- **No symbol outline for source files**: `Ctrl+F` is how you find a name in a long file, and the outline pane is hidden rather than left empty. Colour comes from the vendored highlight.js, so a language it does not carry (PowerShell, Dart) opens flat.
- **No KaTeX yet**: `$x$` shows as unrendered monospaced text (the delimiters are drawn back through CSS)
- **No split view**: a report and a diff cannot sit side by side yet; that is the next big iteration, in its own release
- **No global hotkey** yet; use the taskbar or single-instance forwarding
- No revision history, no PDF export

## Checksums

This release ships a `.sha256` file. Verify with:

```powershell
Get-FileHash .\mdv-v0.3.0-win64.zip -Algorithm SHA256
```
