# AGENTS.md

Working conventions for this repository. **Read this before changing code.**
These rules are not stylistic preferences; they are what keeps a bilingual,
comment-documented Rust project coherent.

## Language rules

| Where | Language | Why |
|---|---|---|
| Code comments (`.rs`, `.js`, `.css`, `.py`, `.ps1`) | **English** | the repo is public and read by contributors |
| Commit messages | **English** | same, and it keeps `git log` uniform |
| Documentation (`*.md`) | **English primary + `*.zh-CN.md` pair** | see below |
| Application UI strings | **zh + en, both required** | `web/i18n.js` (frontend) and `crates/app/src/i18n.rs` (Rust) |
| Test fixtures (`"# 标题..."`, CJK assertions) | **Chinese** | they exist to prove CJK handling works |
| Developer diagnostics (`eprintln!`, `console.error`, `--help`) | **English** | read by developers, not end users |

Do not "helpfully" translate test fixtures into English, and do not drop a
language from the UI. The two middle rows are deliberate.

**The two dictionaries must stay in sync**: adding a user-visible string means
adding it to both `web/i18n.js` (zh and en) and, if Rust emits it, to `t()` in
`crates/app/src/i18n.rs`. A missing key renders as the key itself, which is
intentional so gaps are visible rather than silently blank.

## Commit messages

[Conventional Commits](https://www.conventionalcommits.org/), English only:

```
type(scope): imperative subject, no trailing period, under ~72 chars

Why this change exists, what was broken before, and anything a reviewer
would otherwise ask. Wrap at 80 columns.
```

- Scopes in use: `core`, `app`, `web`, `ui`, `docs`, `test`, `chore`.
- One logical change per commit; the history is meant to be readable and bisectable.
- If a change fixes something a test caught, name it (e.g. "a unit test caught it").

## Documentation

Every reader-facing document exists twice, cross-linked at the top with
`English · 简体中文`:

```
README.md            README.zh-CN.md
CHANGELOG.md         CHANGELOG.zh-CN.md
DESIGN.md            DESIGN.zh-CN.md
docs/PUBLISHING.md   docs/PUBLISHING.zh-CN.md
docs/RELEASE-*.md    docs/RELEASE-*.zh-CN.md
```

When you change one side, change the other in the same commit.

## Verifying a change

```powershell
cargo test                                                    # 137 unit tests (100 core + 37 app)
node --check web/app.js                                       # syntax only, no bundle step
powershell -ExecutionPolicy Bypass -File scripts\live-test.ps1  # streaming acceptance run
cargo build --release                                         # also proves rc.exe icon generation
```

`scripts/live-test.ps1` opens a window and writes to a file while it is being
read; it is the only way to verify the follow-mode and scroll-anchoring claims.

## Architecture in one paragraph

`mdv-core` converts Markdown into top-level blocks, each rendered to HTML with a
content-only hash; a diff over those hashes produces cursor instructions
(`keep` / `del` / `ins`, plus a nested `inner` level for list items) that the
frontend applies to the DOM. Rust never touches pixels; the frontend never
interprets Markdown. Everything else — tabs, the file tree, outline, mermaid,
single instance, diff mode — is built on that one pipeline.

## Windows gotchas that cost real time here

- **PowerShell 5.1 reads BOM-less `.ps1` files as ANSI.** A Chinese string
  literal inside such a script breaks the parser. Either save with a UTF-8 BOM or
  keep the script ASCII-only (`scripts/publish.ps1` is ASCII for this reason).
- **`Get-Content -Raw` + `Set-Content -Encoding UTF8` double-corrupts UTF-8.**
  Use an editor, or an API where the encoding is explicit. This is why the repo
  now has `scripts/apply_cmtmap.py` instead of shell one-liners.
- **`cl.exe` is not on PATH, but `rc.exe` is available** in the Windows SDK, which
  is why `crates/app/build.rs` calls `rc.exe` and hands the `.res` to the linker
  instead of depending on `embed-resource`.
- Python text-mode `read_text`/`write_text` rewrites `\n` as `\r\n` on Windows.
  That silently broke the line-matching tool in this repo; use
  `read_bytes`/`write_bytes` whenever a byte-exact comparison matters.
- A spawned GUI process keeps the parent's stdout pipe open; redirect its stdio or
  the calling shell hangs.

## Constraints

- No npm, no `node_modules`, no frontend bundler. The frontend is five static
  files inlined with `include_str!`.
- No new runtime dependency without a sentence in the commit message explaining
  what it buys (`flate2` exists only to fit mermaid into the binary; `clap` only
  for `--version` / `--help`).
- Keep the release binary under ~5MB and cold start under ~350ms; both are
  measured, not asserted.

## Publishing

`scripts/publish.ps1` does the whole flow. It needs `GITHUB_TOKEN` for the two
API calls that SSH cannot do (create the repository, upload release assets).
See `docs/PUBLISHING.md`.
