> A Markdown report viewer in Rust, built for reading agent-generated reports.

You no longer write code by hand, but you still have to read everything your agent produces. mdv is the reading terminal for that job.

---

## What this release solves

| The pain | What mdv does |
|---|---|
| Starting a 1GB editor to read 2000 words | A small standalone window, 306ms cold start |
| The agent is writing; the page freezes or jumps | **Block-level and list-item-level incremental rendering + scroll anchoring** |
| Getting yanked away mid-read | Follows only near the bottom; scroll up and it stops with a "↓ N updates" pill |
| A 3000-line report with no map | **Outline** sidebar, highlights the current section |
| A dozen reports a day, unsure which are new | **Inbox** sidebar, newest first, unread dots |
| Comparing several reports | **Tabs**, each remembering its own position |
| Reports containing flowcharts | **mermaid rendered inline**, falling back to source |
| "The report is ready" | `mdv report.md` lands in the **already-open window** (61ms) |
| Replying means retyping context | Select text, `y` → an `@path:lines` quote on the clipboard |

## Install

Download `mdv-v0.1.0-win64.zip`, unzip, run `mdv.exe`. Nothing to install.

Needs Windows 10/11 with the system WebView2 (already present by default).

```powershell
mdv report.md                      # open one report
mdv a.md b.md                      # two tabs
mdv reports\                       # the newest report in that directory
mdv                                # the newest .md here
```

While it is running, `mdv other.md` adds the file to the existing window and exits in 61ms.

## Measured

| Metric | Value |
|---|---|
| Cold start (process → window visible) | **306 ms** |
| Binary (release, LTO + strip, mermaid included) | **3.2 MB** |
| Second launch forwarding | **61 ms**, process count stays at 1 |
| Resident private memory | **233 MB** (37 in mdv, 196 in WebView2) |
| Unit tests | **60** |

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
| `Ctrl+P` | Quick open |
| `Ctrl+B` | Show/hide the sidebar |
| `Ctrl+W` | Close the current tab |
| `Ctrl+Tab` | Cycle tabs |

## Stack

Rust with `wry`/`tao` on the system WebView2, **built by cargo alone**: no npm, no node_modules, no frontend bundler. The frontend is three static files inlined into the binary with `include_str!`.

mermaid's 5.49MB bundle is gzip-embedded (1.59MB) and only decompressed when a diagram actually appears, so startup is unaffected.

## Known limitations

- **No KaTeX yet**: `$x$` shows as unrendered monospaced text (the delimiters are drawn back through CSS)
- **No global hotkey** yet; use the taskbar or single-instance forwarding
- No revision history or diff view

## Checksums

This release ships a `.sha256` file. Verify with:

```powershell
Get-FileHash .\mdv-v0.1.0-win64.zip -Algorithm SHA256
```
