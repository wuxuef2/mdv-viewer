# Publishing status

<p><b>English</b> · <a href="PUBLISHING.zh-CN.md">简体中文</a></p>

## Where things stand

v0.2.0 is the current release.

| Item | Status |
|---|---|
| Repository | ✅ <https://github.com/wuxuef2/mdv-viewer> (public) |
| Code | ✅ pushed — `main` tracks `origin/main` |
| Tags | ✅ `v0.1.0`, `v0.2.0` pushed |
| Release artifacts | ✅ built locally: `dist/mdv-v0.2.0-win64.zip` + `.sha256` |
| Release notes | ✅ `docs/RELEASE-v0.2.0.md` |
| **GitHub Release (v0.2.0)** | ❌ **not published yet** — needs one of the two routes below |

The code is fully published; only the Release *object* and its binary asset are missing. Creating a Release and uploading an asset go through the GitHub API, which an SSH key cannot do.

v0.1.0's Release is still the one on the releases page, so its binary predates the local diff view, syntax highlighting, theme switching, log view, find, link handling and copy button. Publishing v0.2.0 supersedes it; consider marking v0.1.0 or deleting it if the old binary confuses anyone.

---

## Route A: two clicks (no token)

1. Open <https://github.com/wuxuef2/mdv-viewer/releases/new?tag=v0.2.0>
2. Title: `mdv v0.2.0`
3. Body: paste the contents of [`docs/RELEASE-v0.2.0.md`](RELEASE-v0.2.0.md)
4. Attach these two files from `dist\`:
   - `mdv-v0.2.0-win64.zip`
   - `mdv-v0.2.0-win64.zip.sha256`
5. Publish

## Route B: let the script do it

```powershell
$env:GITHUB_TOKEN = "ghp_xxxxxxxx"     # classic, with the repo scope
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1 -SkipRepoCreate -SkipPush -Version v0.2.0
```

It packages, creates the Release and uploads the zip plus its checksum. Without a token it still packages everything and prints the manual steps.

---

## Publishing a later release

```powershell
# 1. bump the version in Cargo.toml, update CHANGELOG (both languages)
# 2. write docs/RELEASE-v<ver>.md and its .zh-CN.md pair
# 3. tag and push
git tag -a v0.2.1 -m "mdv v0.2.1"
git push origin main && git push origin v0.2.1
# 4. publish the Release (route A or B above, with the new tag and notes)
```

## Right after publishing

- Repository description: the script sets an English one; edit on the web if you prefer.
- Topics: `rust` `markdown` `viewer` `wry` `webview2` `agent` `ai-coding`
- The README already points at `assets/icon-256.png`, so the icon renders on the repo page.
