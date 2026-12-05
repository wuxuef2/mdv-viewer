# mdv — a Markdown reader for the agent workflow

<p><b>English</b> · <a href="DESIGN.zh-CN.md">简体中文</a> (the Chinese copy keeps the longer narrative)</p>

> Design record. The first half is what was planned; §11 is what actually had to change once the thing ran.

---

## 0. TL;DR

| | |
|---|---|
| **Shape** | Native desktop window (Windows first), system WebView2 for layout, Rust for all logic |
| **Stack** | `wry` + `tao`, comrak, syntect-free highlighting, notify, SQLite-free state |
| **Frontend** | Zero framework, zero npm, zero build step: one HTML, one JS, one CSS |
| **Killer features** | ① block-level incremental rendering + scroll anchoring ② the file tree ③ selection → `@path:lines` quote |
| **Budget** | binary < 15MB, cold start < 300ms, resident < 200MB, 0% idle CPU |
| **MVP** | core value in ~1.5 days |

**The goal is not "a small VS Code". It is: read better than VS Code's Markdown preview, at an order of magnitude less weight.** Keep the "good", drop the "heavy".

---

## 1. "Too heavy" as hard constraints

"Too heavy" is not an adjective; it quantifies into five constraints that drive every later decision.

| # | Dimension | VS Code today | Budget here | Why it matters |
|---|---|---|---|---|
| C1 | Cold start | 1.5–3s | **< 300 ms** | The agent just finished; you want the conclusion now |
| C2 | Resident memory | 400MB–1GB, ~10 processes | **100–200MB** | It should stay running to catch new reports |
| C3 | Disk | 400MB+, grows with extensions | **< 15MB, no extension surface** | It should be a `less`, not a platform |
| C4 | Mental load | editor / workspace / extensions / settings | **only reading** | You no longer edit code; 90% of the IDE is noise |
| C5 | Automation | waiting for the IDE to wake up | **`mdv x.md` forwards to a resident instance, < 100ms** | An agent can just end with `mdv report.md` |

One honest caveat up front: **C2 is a 3–6x win, not 10x**, because any WebView2-based layout costs a webview process. The order-of-magnitude wins are startup, disk and mental load — which happen to be the parts you complain about.

---

## 2. How this workflow differs from VS Code

VS Code's Markdown preview assumes **you are writing and the preview is a by-product**. Three consequences, all of which this workflow hits:

| # | The assumption | Reality here | Consequence |
|---|---|---|---|
| 1 | The file is static, refresh on demand | The agent is **writing it right now, while you read** | Manual refresh, jumping pages, half-written flicker |
| 2 | The document is "the one I opened" | A dozen reports a day, scattered under `reports/` | Needs an inbox, not an Open dialog |
| 3 | Reading is the end | Reading is followed by **a reply** | Needs a way to turn a selection into a pasteable quote |

Existing options, ruled out one by one: the VS Code preview itself (1GB editor to read 2000 words), Typora/Obsidian (editor or knowledge-base shaped, no directory watching, no streaming), browser extensions (refresh, no filesystem), `glow`/`mdcat` (no mermaid, no math, no wide tables), generic Markdown viewers (all assume static single files).

**The only real differentiation: it knows these documents are written by an agent, are alive, change, and need answering.** Everything else only has to be "no worse than VS Code".

---

## 3. Requirements

### P0 — without these it does not exist

| # | Requirement | Acceptance |
|---|---|---|
| R1 | **Instant open, resident** | Single instance; `mdv path` forwards; hotkey < 100ms |
| R2 | **File tree** | A browsable tree of the root, expandable to any depth, reports changed since last opened marked unread; quick open as its fuzzy search box |
| R3 | **Stable streaming render** | Block-level updates while the file grows; no jump, no flicker; scrolling up pauses follow and shows "↓ N updates" |
| R4 | **Good rendering** | Full GFM, code highlighting, mermaid, KaTeX, graceful degradation instead of blank space |
| R5 | **Keyboard-first** | Outline, in-document search, `j/k` `d/u` `g/G`, `[`/`]`, `f`, `y` |
| R6 | **Quote back-reference** | Selection → `@reports/x.md:142-158` plus a quote block on the clipboard |
| R7 | **Position memory** | Reopen where you left off, anchored by content, not pixels |

### P1 — what makes it pleasant daily

Revision snapshots and a diff view; anchor jumps and footnote back-links; themes; PDF export; a recent-reports palette.

### P2

Full-text search across reports; paragraph annotations; custom CSS and keybindings.

### Non-goals (explicitly not built)

No rich editing -- the draft pad writes plain Markdown and nothing else (no formatting, no preview-on-the-side); no note vault, no cloud sync, no plugin system, no more than ten tabs, no mobile.

---

## 4. Stack

### 4.1 Candidates

| Option | Cold start | Resident RSS | Artifact | Rendering | Effort | Verdict |
|---|---|---|---|---|---|---|
| **A. Tauri 2 + WebView2** | 150–300ms | 100–200MB | 8–15MB | ★★★★★ | low | recommended on paper |
| B. `wry` bare webview | 130–280ms | 90–180MB | 6–10MB | ★★★★★ | medium | **what shipped** |
| C. native `egui` | 60–120ms | 30–70MB | 5–10MB | ★★☆ | high | rejected (§4.3) |
| D. `ratatui` TUI | 15ms | 5MB | 3MB | ★☆ | medium | only for terminal-only users |

### 4.2 Why the frontend stays primitive

The key decision is **not letting the React/Vite/TypeScript ecosystem in**. The frontend is `web/index.html`, `web/app.js`, `web/style.css`; `include_str!` inlines them. Because:

1. **Rust generates the HTML** — Markdown → AST → per-block HTML all happens in Rust; the frontend only patches the DOM and handles keys.
2. **Highlighting is a Rust concern**, not a few hundred KB of JS.
3. Only mermaid and KaTeX must be JS, and both load on demand.
4. The build is `cargo` and nothing else. **The mental lightness matters as much as the physical one.**

### 4.3 Why not pure egui

It is the lightest (30–70MB, 5MB binary), and it was rejected because **you read Chinese technical reports**:

- `egui` has no real rich-text layout: CJK line breaking, mixed CJK/Latin spacing and justification all show the seams.
- `egui_commonmark` handles **tables** (no auto column widths, no horizontal scroll, no sticky headers) and nested lists weakly.
- **mermaid is impossible** without a JS engine; **KaTeX is impossible** without either pixel-level redrawing or an embedded WebView (which is option A with a worse architecture).
- Text selection, copy-as-rich-text, find-in-page and scroll inertia would all be hand-built.

**Conclusion: the core requirement is "reads well", so hand layout to a real layout engine.** Rust replaces the logic layer (watching, incremental parsing, indexing, state), which is exactly where Rust is strongest.

### 4.4 Rendering: comrak, and not `markdown_to_html`

The AST must be walked manually, for three reasons: `sourcepos` (cite line ranges), block-level diff (replace only changed nodes), and per-kind handling (mermaid, language badges, table wrappers).

comrak is chosen for full GFM coverage with `AstNode.sourcepos` always available. The catch, discovered while reading its source: `format_document` validates and only formats a *document's* children, but `html::format_document_with_formatter` runs the formatter on **the node you pass**, so any top-level child can be rendered as a root — no re-parsing, and document-level reference/footnote definitions stay resolvable.

---

## 5. Architecture

```
background threads                    UI thread (tao event loop)
  notify watcher ── coalesce ──┐
                               ├─> mdv-core: reparse -> diff -> Patch
  single-instance listener ────┤
                               └─> evaluate_script(patch) ---> WebView2
                                          <--- ipc postMessage ---
```

**The boundary**: Rust emits "HTML strings plus block metadata" and never touches pixels; JS only patches the DOM and keeps the scroll, and never interprets Markdown. Honouring that boundary makes both sides testable.

Responsibilities:

| Module | Role |
|---|---|
| `block` | Markdown → top-level blocks, HTML, line ranges, outline, list items |
| `patch` | block diff → cursor instructions; list items get a nested diff |
| `doc` | reread → cheap change detection → Patch |
| `watch` | notify plus a coalescing window |
| `inbox` | one directory at a time for the tree; the readable-file catalog and the fuzzy ranking quick open uses |
| `plain` | log / plain-text rows: level tinting, timestamps, an error outline |
| `code` | source files: numbered rows, the grammar to colour them, no log reading |
| `quote` | selection → `@path:lines` |
| `single` | hand files to the resident instance, then exit |

---

## 6. Key mechanisms

### 6.1 Change detection: full reparse, block reuse

Incremental *parsing* is rejected: block boundaries depend on context (lists nest, fences must pair, tables need headers), and correctness costs far more than it saves. Instead: **full reparse (cheap) + block-level hash reuse (where the cost actually is)**. Parsing 1MB takes 5–15ms, so a 150–400ms coalescing window makes CPU usage invisible.

**Draft tail**: if the source does not end with a newline, the last block is still being written. It gets a class and, critically, never triggers mermaid rendering.

### 6.2 Patch protocol

Cursor-based: `keep n` advances, `del n` deletes, `ins [html]` inserts. Three instructions express any change, and the frontend implementation is about fifteen lines. `inner` is the second level, for list items, and does not advance the cursor.

The patch also carries `total`, so the frontend can verify it ends up with the expected number of blocks and ask for a full reload instead of silently diverging.

### 6.3 Scroll anchoring

Never `innerHTML = wholeArticle`: that loses the scroll position, loses the selection, flickers, and re-renders every diagram. Instead the block at the top of the viewport is captured before the patch and pinned back afterwards. Two details make it work: anchor on **a block, not a pixel**, and use `behavior: 'instant'` — smooth scrolling during streaming looks like a seizure.

### 6.4 Follow mode

`tail -f` semantics: within 120px of the bottom, follow; scroll up beyond that, stop and show "↓ N updates"; `f`, or the pill, resumes. The subtle part: only **real user input** may end follow mode. The browser's own scroll compensation fires `scroll` events too, and treating those as "the user scrolled up" freezes the view at the top.

### 6.5 Position memory

Line numbers change on every edit, so storing `scrollTop` is meaningless. Store the top block's hash plus a ratio inside it; if the hash is gone, fall back to the nearest heading.

### 6.6 Quote back-reference

```
@reports/2026-02-03-audit.md:142-158
> the retry loop here multiplies traffic on 5xx,
> suggests exponential backoff with a ceiling.
```

The agent can locate those lines without you restating context. **This single feature is the difference between "a nice Markdown viewer" and "part of the agent workflow".**

### 6.7 Sidebar: a file tree, and quick open as its search box

The sidebar was an inbox: a flat list of recent reports, newest first, with unread dots. It answered "which report is new" and nothing else -- a code file was invisible there, and a report filed three directories down could not be reached without Ctrl+P. It is now a file tree, one directory at a time, folders first, alphabetical: exactly what the filesystem holds, expandable to any depth, with an unread dot kept on reports changed since they were last opened. The tree is loaded lazily (one `read_dir` per expand) so a repository is browsable without paying for a deep scan at startup, and it is refreshed after a debounced filesystem change.

Quick open stops being a substring filter and becomes the tree's search box: a fuzzy subsequence match (`csplain` finds `crates/core/src/plain.rs`) with bonuses for word starts, consecutive runs and a hit inside the file name, and the matched characters highlighted so a surprising hit explains itself. A pasted absolute path still wins over every fuzzy hit.

### 6.8 Performance budget

First paint of 1MB under 150ms; `content-visibility: auto` as free virtualization for large documents; under 50ms per patch; 0% idle CPU.

### 6.9 Source files: code, not a log

A source file could go through the log renderer -- both are lines in blocks -- and for most lines it would look right. The exceptions are exactly the lines that matter: a line containing `ERROR` or `Failed` would be tinted as a failure, and an indented line beginning with `at ` would be treated as a stack frame. So source files get their own renderer (`mdv-core::code`): the same line grid, none of the log reading, plus the grammar name carried on each block.

Three consequences worth keeping:

1. **Read the head, not the tail.** A log's interesting end is its end; a source file's is its start. Oversized source keeps the first 4MB and says how much was dropped -- the opposite trade from the 8MB log tail.
2. **Colour per block, on approach.** Colour comes from the vendored highlight.js, which highlights a whole string rather than a line. Each 120-line block is highlighted in one pass and then cut back into rows (reopening whatever span a newline split), so multi-line comments and docstrings keep their colour; the work happens only when a block comes near the viewport, so a 100k-line generated file opens as fast as a 100-line one.
3. **No outline.** Hunks (diff) and error lines (logs) are things the renderer already knows; function boundaries are not, without a real parser per language. An empty pane is more honest than a wrong outline, so the pane is hidden for a source file.

---

## 7. Layout

```
crates/core/     pure logic, no UI deps, 100 tests
crates/app/      wry + tao shell, tabs, single instance, icon resources
web/             zero-build frontend
assets/          icon and its generator
```

Dependencies: `wry`, `tao`, `comrak` (default features off — the default pulls in clap and oniguruma), `notify`, `similar`, `xxhash-rust`, `serde`, `clap`, `arboard`, `flate2`, `png`-free icon handling.

---

## 8. Milestones (as planned)

| Stage | Content | Estimate |
|---|---|---|
| M0 | Window, comrak rendering, typography | 0.5d |
| M1 | Watch, block diff, anchoring, follow | 1d |
| M2 | Inbox, position memory, hotkey | 1d |
| M3 | Highlighting, mermaid, KaTeX, outline | 1d |
| M4 | Quote, keys | 0.5d |

**M0 + M1 is the whole value proposition, about 1.5 days.** If you only build two days' worth, build M0 + M1 + M4.

---

## 9. Pitfalls (ranked by how likely you hit them)

1. **UTF-8 boundary truncation** when reading incrementally by byte.
2. **Unclean Windows file events**: an atomic write-and-rename surfaces as Remove + Create, so compare file identity, not just mtime.
3. **WebView2 init dominates cold start**; a resident window with a hidden `show()` solves it.
4. **mermaid is the single most expensive thing**; never run it on draft blocks or unchanged ones.
5. **CJK line breaking** needs `line-break: strict`, or punctuation lands at line starts.
6. **Block id stability**: never derive ids from positions.
7. **Tauri 2 plugin versions must share an MSRV** — get `cargo build` green before writing features.
8. **`/` search**: use the platform's find, do not hand-roll it.
9. **Frameless windows**: skip them; the system title bar saves two days.

---

## 10. The trade-off in one line

| Given up | Gained |
|---|---|
| Pure-Rust rendering (egui) | Chinese typography, mermaid, math, text selection |
| A frontend framework | `node_modules` disappears; the build is `cargo` |
| Incremental Markdown parsing | Ten times simpler, provably correct, ~0 performance cost |
| Editing | A sharp product boundary |

**Rendering to Chromium, logic to Rust, complexity to the command line.**

---

## 11. Postscript: what actually changed once it ran

### 11.1 Tauri became wry + tao

github.com is unreachable from this machine, and the Tauri CLI is a large binary crate that contradicts "the build is cargo only". What `wry` loses (single instance, hotkey, tray, installers) had to be hand-built; most of that is still unbuilt, and none of it blocks reading a report.

### 11.2 Block hashes must not include line numbers (a unit test caught it)

The first version rendered `data-lines="142-158"` into the block HTML and hashed that. Delete one section in the middle and every block below changes line numbers, so every hash changes, so the whole document re-renders — block-level diffing evaporates and anchoring breaks because the anchor block itself is replaced. Fixed by hashing content only and letting Rust resolve line numbers at quote time, which also removes any chance of stale line numbers.

### 11.3 Coalescing needs a hard cap

"Wait for 150ms of quiet" never fires when an agent writes every 60ms: 40 appends produced 2 renders, and the UI froze for the entire write, exactly when it should have felt alive. The window is now capped at 400ms.

### 11.4 Follow mode must ignore the browser's scroll compensation

Otherwise the view silently stops following and drifts back to the top. Only input-driven scrolls within 600ms of real keyboard, wheel or drag input may end follow mode.

### 11.5 Opening a document must not scroll to the bottom

Only a file that is still being written (no trailing newline) follows the tail; a finished report opens at the top.

### 11.6 Outline highlight reference point

"Which block is visible at pixel 4" lags one or two sections behind, because the breadcrumb sits above the content. Compare each heading block's own position against the top of the content viewport instead.

### 11.7 WebView2 swallows Ctrl+P

`with_browser_accelerator_keys(false)` on wry's Windows extension trait hands all keys to the page. This is an app, not a browser.

### 11.8 An IME pollutes filtering

Every pinyin keystroke fired a filter. Handle `compositionstart`/`compositionend` and filter after the commit.

### 11.9 Loose lists used to be one block (fixed)

`- a`, blank line, `- b` parses as a **single** `<ul>`, so appending re-rendered the entire list and destroyed any selection inside it. Fixed with a second-level diff: split into prefix + items + suffix, diff the items, and only touch the changed ones. Depth scanning keeps nested lists intact, `join()` reproduces the original bytes exactly, and a structural change (`<ul>` → `<ol>`) falls back to a block replace. Measured: 24 appends went from `[keep del ins]` to `[keep INNER]`.

### 11.10 Numbers, measured

| Claim | Measured | Verdict |
|---|---|---|
| Cold start | **306 ms** | ✅ on target |
| Binary size | **1.32MB**; **2.96MB** with mermaid; **3.2MB** with the CLI | ✅ far under budget |
| Second-launch forwarding | **61 ms**, one process | ✅ |
| Resident memory | **233MB** private (37 + 196) | ❌ **the 100–200MB estimate was wrong** |
| No flicker or jump while streaming | 40-line replay passes | ✅ |
| "Lighter than VS Code" | memory 2–4x lighter | ⚠️ not an order of magnitude |

About memory, precisely: summed working set (~445MB) overcounts because six WebView2 processes each count the shared Chromium DLL pages; private memory (233MB) is the honest cost, mostly the renderer (84MB) and the GPU/browser processes (65MB). Against VS Code (600MB–1GB with a few extensions), **the order-of-magnitude wins are startup, disk and attention; memory is 2–4x.** If memory ever becomes the top priority, native painting is the only effective move.

### 11.11 Fitting a 5.49MB frontend library into a 3MB binary

gzip-embed it (1.59MB) and inject it only when a document actually contains a mermaid block. Diagrams are rendered only near the viewport: under `content-visibility`, far-away blocks have no layout and mermaid measures them as zero-sized. And mermaid does not throw on a syntax error — it draws its own error graphic, which we detect via `[aria-roledescription="error"]` and replace with the source, since that is more useful to a reader.

### 11.12 Single instance: one port file, three candidates

The natural location is the temp directory, but restricted accounts, sandboxes and CI may not be able to write there — and the failure is **silent**: the second instance cannot find the first, so it opens another window, and nothing explains why. Three candidates (temp → LOCALAPPDATA → cwd), tried in the same order by both sides, plus a handshake so paths never go to an unrelated program that owns the port. Stale files degrade to "become primary".

### 11.13 Conventions

Comments and commit messages are English; the application UI stays Chinese. Docs ship in pairs (`README.md` / `README.zh-CN.md` and so on). Two Windows gotchas cost real time here: PowerShell 5.1 reads BOM-less `.ps1` files as ANSI (Chinese literals break the parser), and `Get-Content -Raw` plus `Set-Content -Encoding UTF8` silently double-corrupts UTF-8 text. Use UTF-8-safe APIs, not the shell's read/write pipeline.
