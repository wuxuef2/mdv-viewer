# Publishing status

<p><b>English</b> · <a href="PUBLISHING.zh-CN.md">简体中文</a></p>

## Where things stand

**v0.4.0 is published.**

| Item | Status |
|---|---|
| Repository | ✅ <https://github.com/wuxuef2/mdv-viewer> (public) |
| Code | ✅ pushed — `main` tracks `origin/main` |
| Tags | ✅ `v0.1.0`, `v0.2.0`, `v0.3.0`, `v0.4.0` pushed |
| Release artifacts | ✅ local + uploaded: `mdv-v0.4.0-win64.zip` (2,799,749 B) + `.sha256` |
| Release notes | ✅ `docs/RELEASE-v0.4.0.md` (the release body, 8,076 chars) |
| **GitHub Release (v0.4.0)** | ✅ published — <https://github.com/wuxuef2/mdv-viewer/releases/tag/v0.4.0> |

The zip downloaded back from GitHub is byte-identical to the one in `dist\`
(sha256 `842477374CF26404995F5AF8E2DCF8A2348C9ED43BAC396CCC33C365AB953744`), so the
upload did not re-encode anything.

v0.2.0 and v0.1.0 are still on the releases page. v0.1.0's binary predates the diff
view, syntax highlighting, theme switching, log view, find, link handling, copy
button and source-file reading; consider marking it Pre-release or deleting it so
nobody downloads the old one by mistake.

---

## How the last releases were published (and why not with the script)

`scripts/publish.ps1` builds, packages and pushes correctly, then **stalls at the release step** — ten minutes with no output and no request reaching GitHub. The release is created with two API calls instead, and that path is scripted now. It is what published v0.4.0 as well (token, `release-payload.py`, `POST /releases`, two asset uploads). A token typed into a session is worth revoking afterwards; the release itself is unaffected.

```powershell
python scripts\release-payload.py v0.3.0          # -> %TEMP%\mdv-release-v0.3.0.json

# create the release (HTTP 201 returns the upload_url with the release id)
curl.exe -sS -X POST `
  -H "Authorization: Bearer $env:GITHUB_TOKEN" `
  -H "Accept: application/vnd.github+json" `
  -H "Content-Type: application/json; charset=utf-8" `
  --data-binary "@$env:TEMP\mdv-release-v0.3.0.json" `
  https://api.github.com/repos/wuxuef2/mdv-viewer/releases

# upload each asset to <upload_url>?name=<file name>
curl.exe -sS -X POST -H "Authorization: Bearer $env:GITHUB_TOKEN" `
  -H "Content-Type: application/octet-stream" `
  --data-binary "@dist\mdv-v0.3.0-win64.zip" `
  "https://uploads.github.com/repos/wuxuef2/mdv-viewer/releases/<id>/assets?name=mdv-v0.3.0-win64.zip"
```

That is how v0.3.0 went out: release created, both assets uploaded, under a minute.

Do not build the payload with `ConvertTo-Json` in PowerShell: it mangled the v0.2.0 body twice (the notes were read as ANSI, so the Chinese became mojibake, and the body ended up wrapped in `{"value": ...}`, which GitHub rejects with HTTP 422). That is the whole reason `scripts/release-payload.py` exists.

---

## Route A: two clicks (no token)

1. Open <https://github.com/wuxuef2/mdv-viewer/releases/new?tag=v0.4.0>
2. Title: `mdv v0.4.0`
3. Body: paste the contents of [`docs/RELEASE-v0.4.0.md`](RELEASE-v0.4.0.md)
4. Attach these two files from `dist\`:
   - `mdv-v0.4.0-win64.zip`
   - `mdv-v0.4.0-win64.zip.sha256`
5. Publish

## Route B: let the script do it

```powershell
$env:GITHUB_TOKEN = "ghp_xxxxxxxx"     # classic, with the repo scope
powershell -ExecutionPolicy Bypass -File scripts\publish.ps1 -SkipRepoCreate -SkipPush -Version v0.4.0
```

It packages, creates the Release and uploads the zip plus its checksum. Without a token it still packages everything and prints the manual steps. If its release step stalls again, fall back to the two `curl.exe` calls above — they are known to work on this machine.

---

## Publishing a later release

```powershell
# 1. bump the version in Cargo.toml, update CHANGELOG (both languages)
# 2. write docs/RELEASE-v<ver>.md and its .zh-CN.md pair
# 3. tag and push
git tag -a v0.4.0 -m "mdv v0.4.0"
git push origin main && git push origin v0.4.0
# 4. publish the Release (route A or B above, with the new tag and notes)
```

## Right after publishing

- Repository description: the script sets an English one; edit on the web if you prefer.
- Topics: `rust` `markdown` `viewer` `wry` `webview2` `agent` `ai-coding`
- The README already points at `assets/icon-256.png`, so the icon renders on the repo page.
