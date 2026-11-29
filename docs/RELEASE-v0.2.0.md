<p><b>English</b> · <a href="https://github.com/wuxuef2/mdv-viewer/blob/main/docs/RELEASE-v0.2.0.zh-CN.md">简体中文</a></p>

> A Markdown report viewer in Rust, built for reading agent-generated reports.

You no longer write code by hand, but you still have to read everything your agent produces. mdv is the reading terminal for that job.

**v0.2.0 is the release that makes a failed run readable.** Until now a `.log` was shown as text; a traceback, a pytest assertion or a shell `command not found` looked exactly like ordinary output. Now they are errors: tinted, in the outline, with the stack frames grouped under the error that threw them.

---

## New in v0.2.0

### Logs

- **Failing command output is recognised as errors** -- Python tracebacks, `ModuleNotFoundError:`, `AssertionError` (including pytest's `E` marker), Rust's `assertion ... failed`, `command not found`, PowerShell's `is not recognized as`, `npm ERR!`, `error TS2304`, a nonzero `exit status`.
- **Stack frames belong to the error above them**: they keep its colour and stay out of the outline, so a 30-line traceback reads as one block instead of 30 alarms.
- Precision is deliberate. An explicit level token still wins, so a `WARN` that quotes `permission denied` stays a warning, and `--ignore-shader-error=1` still reads as `Info`.
- Still only the tail 8MB of a huge log is read, announced at the top of the view.

### Reading

- **Quick open finds logs** (`Ctrl+P`): `.log` / `.txt` / `.jsonl` sit in the same list as the reports. Before this a log could only be opened from the command line.
- **Back and forward** (`Alt+←` / `Alt+→`): back through the tabs you visited, and back to the passage you jumped away from via the outline or a footnote.
- **Reopen a closed tab** (`Ctrl+Shift+T`, 20 deep): an accidental `Ctrl+W` is no longer the end of that file.
- **Drop a file on the window**: a folder opens the newest report inside it. The window lights up as a drop target while a file is over it.

## Install

Download `mdv-v0.2.0-win64.zip`, unzip, run `mdv.exe`. Nothing to install.

Needs Windows 10/11 with the system WebView2 (already present by default).

```powershell
mdv report.md                      # open one report
mdv a.md b.md                      # two tabs
mdv app.log                        # logs get the level/error treatment
mdv --diff                         # what the agent just changed
mdv reports\                       # the newest report in that directory
mdv                                # the newest .md here
```

While it is running, `mdv other.md` adds the file to the existing window and exits in 61ms.

## Measured

| Metric | Value |
|---|---|
| Cold start (process start → window handle, median of 5) | **217 ms** |
| Binary (release, LTO + strip, mermaid included) | **3.75 MB** |
| A 10 MB log file rendered | **127 ms** |
| Unit tests | **109** (83 core + 26 app) |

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
| `Ctrl+P` | Quick open: reports, logs and plain text |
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

- **No KaTeX yet**: `$x$` shows as unrendered monospaced text (the delimiters are drawn back through CSS)
- **No split view**: a report and a diff cannot sit side by side yet; that is the next big iteration, in its own release
- **No global hotkey** yet; use the taskbar or single-instance forwarding
- No revision history, no PDF export

## Checksums

This release ships a `.sha256` file. Verify with:

```powershell
Get-FileHash .\mdv-v0.2.0-win64.zip -Algorithm SHA256
```
