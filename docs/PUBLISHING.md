# Publishing status and the one step left

<p><b>English</b> · <a href="PUBLISHING.zh-CN.md">简体中文</a></p>

## Current state

| Item | Status |
|---|---|
| Code | full history, working tree clean, comments in English, commit messages in English |
| Tag | `v0.1.0` on HEAD |
| Remote | `origin = git@github.com:wuxuef2/mdv-viewer.git` (SSH) |
| SSH auth | ✅ works (`Hi wuxuef2! You've successfully authenticated`) |
| GitHub repository | ❌ **does not exist** — `mdv-viewer` returns 404 |
| Release artifacts | ✅ `dist/mdv-v0.1.0-win64.zip` (2.35 MB) plus `.sha256` |
| Release notes | ✅ `docs/RELEASE-v0.1.0.md` |
| One-command script | ✅ `scripts/publish.ps1` (dry-run verified: packaging, no-token message, manual steps) |

**Why it is blocked**: `git push` can only push to a repository that already exists, while "create a repository" and "upload release assets" are GitHub **API** operations. An SSH key cannot do either.

So exactly **two API calls** remain:

1. `POST /user/repos` — create `wuxuef2/mdv-viewer` (public)
2. `POST /repos/.../releases` plus `POST uploads.github.com/.../assets` — publish the Release and attach the zip

---

## Route A: give the script a token

```powershell
$env:GITHUB_TOKEN = "ghp_xxxxxxxx"     # classic, with the repo scope
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1
```

It builds, packages, creates the repository if needed, pushes `main` and `v0.1.0` over SSH, creates the Release and uploads the zip and its `.sha256`.

To only redo the Release (repository already exists):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1 -SkipRepoCreate -SkipPush
```

## Route B: two clicks on the web

1. Open <https://github.com/new>
   - Repository name: `mdv-viewer`
   - **Public**
   - Do **not** add a README, .gitignore or license (that would make the first push conflict)
2. Tell me when it exists. Pushing code and tags needs no token:

```powershell
git push -u origin main
git push origin v0.1.0
```

3. Publish the Release (this needs a click because uploading assets goes through the API):

   Open <https://github.com/wuxuef2/mdv-viewer/releases/new?tag=v0.1.0>

   - Title: `mdv v0.1.0`
   - Body: paste `docs/RELEASE-v0.1.0.md`
   - Attach `dist/mdv-v0.1.0-win64.zip` and `dist/mdv-v0.1.0-win64.zip.sha256`

---

## Manual commands (if you skip the script)

```powershell
cd C:\Users\huangwenjun\Documents\wuxuef\viewer

# 1. create the repository (web page, or the API)
# 2. push
git push -u origin main
git push origin v0.1.0

# 3. package (the script already produced one; redo it if needed)
cargo build --release
$stage = "dist\mdv-v0.1.0-win64"
New-Item -ItemType Directory -Path $stage -Force | Out-Null
Copy-Item "target\release\mdv.exe" $stage
Copy-Item README.md, LICENSE, CHANGELOG.md $stage
Compress-Archive -Path $stage -DestinationPath "dist\mdv-v0.1.0-win64.zip" -Force
Get-FileHash "dist\mdv-v0.1.0-win64.zip" -Algorithm SHA256
```

## Worth doing right after publishing

- Repository description (the script sets an English one; edit it on the web if you prefer)
- Topics: `rust` `markdown` `viewer` `wry` `webview2` `agent` `ai-coding`
- The README points at `assets/icon-256.png`, so the icon appears automatically once public
