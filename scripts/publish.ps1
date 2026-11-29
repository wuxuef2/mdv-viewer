# Publish mdv to GitHub
#
# Everything except two API calls can run without credentials:
#   * git push over SSH  -> works (key is authorised)
#   * create repo        -> needs a token (or a manual click on github.com)
#   * create release +
#     upload the zip     -> needs a token (or a manual click on github.com)
#
# Usage:
#   $env:GITHUB_TOKEN = "ghp_xxx"
#   .\scripts\publish.ps1
#
#   # or, if the repo already exists and you only need the release:
#   .\scripts\publish.ps1 -SkipRepoCreate
#
# Token needs the classic "repo" scope (or a fine-grained token with
# Contents + Administration write).

[CmdletBinding()]
param(
    [string]$Token   = $env:GITHUB_TOKEN,
    [string]$Owner   = "wuxuef2",
    [string]$Repo    = "mdv-viewer",
    [string]$Version = "v0.1.0",
    [switch]$SkipRepoCreate,
    [switch]$SkipPush,
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $root

function Step($msg) { Write-Host "==> $msg" -ForegroundColor Cyan }
function Ok($msg)   { Write-Host "    $msg" -ForegroundColor Green }
function Fail($msg) { Write-Host "    $msg" -ForegroundColor Red }

function Invoke-Api {
    param([string]$Method, [string]$Url, [string]$BodyFile, [string]$OutputFile)

    $curlArgs = @("-sS", "--max-time", "180", "-X", $Method, "-H", "Authorization: Bearer $Token",
                  "-H", "Accept: application/vnd.github+json",
                  "-H", "X-GitHub-Api-Version: 2022-11-28",
                  "-H", "User-Agent: mdv-publish", "-w", "%{http_code}")
    if ($BodyFile)   { $curlArgs += @("-H", "Content-Type: application/json", "--data-binary", "@$BodyFile") }
    if ($OutputFile) { $curlArgs += @("-o", $OutputFile) } else { $curlArgs += @("-o", "NUL") }
    $curlArgs += $Url

    $code = & curl.exe @curlArgs
    return [int]$code
}

function Write-Json($obj, [string]$path) {
    $json = $obj | ConvertTo-Json -Depth 8 -Compress
    [System.IO.File]::WriteAllText($path, $json, [System.Text.UTF8Encoding]::new($false))
}

# ---------------------------------------------------------------- preflight
Step "preflight"
if (-not $Token -and -not $SkipRepoCreate) {
    Fail "no token. Set `$env:GITHUB_TOKEN (classic scope: repo), or create the repo by hand and rerun with -SkipRepoCreate."
    exit 2
}

$notesPath = Join-Path $root "docs\RELEASE-$Version.md"
if (-not (Test-Path $notesPath)) { Fail "missing release notes: $notesPath"; exit 2 }
Ok "notes: $notesPath"

$stage = Join-Path $root "dist\mdv-$Version-win64"

if (-not $NoBuild) {
    Step "build (release)"
    & cargo build --release
    if ($LASTEXITCODE -ne 0) { Fail "cargo build failed"; exit 1 }
    Ok "built target\release\mdv.exe"
}

Step "package"
if (Test-Path (Join-Path $root "dist")) { Remove-Item (Join-Path $root "dist") -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null
Copy-Item "target\release\mdv.exe" (Join-Path $stage "mdv.exe")
Copy-Item "README.md", "README.zh-CN.md", "LICENSE", "CHANGELOG.md", "CHANGELOG.zh-CN.md", "AGENTS.md" $stage

$zip = Join-Path $root "dist\mdv-$Version-win64.zip"
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
$hashFile = "$zip.sha256"
[System.IO.File]::WriteAllText($hashFile, "$hash  mdv-$Version-win64.zip`r`n", [System.Text.UTF8Encoding]::new($false))
Ok ("zip {0:N2} MB  sha256 {1}" -f ((Get-Item $zip).Length / 1MB), $hash.Substring(0, 16))
Get-ChildItem $stage | ForEach-Object { Ok ("  {0,-14} {1,8:N1} KB" -f $_.Name, ($_.Length / 1KB)) }

# ---------------------------------------------------------------- repo
$repoExists = $false
if (-not $SkipRepoCreate) {
    Step "repo $Owner/$Repo"
    $tmp = Join-Path $env:TEMP "mdv-repo-check.json"
    $code = Invoke-Api -Method GET -Url "https://api.github.com/repos/$Owner/$Repo" -OutputFile $tmp
    if ($code -eq 200) {
        $repoExists = $true
        Ok "already exists"
    } elseif ($code -eq 404) {
        $bodyFile = Join-Path $env:TEMP "mdv-repo-body.json"
        Write-Json @{
            name        = $Repo
            # ASCII only: PowerShell 5.1 reads BOM-less scripts as ANSI and a
            # Chinese literal here would break the parser. Change it on the web
            # afterwards if you want a Chinese description.
            description = "A lightweight Markdown report viewer in Rust, built for reading agent-generated reports"
            private     = $false
            has_issues  = $true
            has_wiki    = $false
        } $bodyFile
        $code = Invoke-Api -Method POST -Url "https://api.github.com/user/repos" -BodyFile $bodyFile -OutputFile $tmp
        if ($code -ne 201) { Fail "create repo failed (HTTP $code): $(Get-Content $tmp -Raw)"; exit 1 }
        $repoExists = $true
        Ok "created public repo"
    } else {
        Fail "repo lookup failed (HTTP $code) - is the token valid?"
        exit 1
    }
}

# ---------------------------------------------------------------- push
if (-not $SkipPush) {
    Step "push (ssh)"
    $env:GIT_SSH_COMMAND = "ssh -o StrictHostKeyChecking=no -o ConnectTimeout=20"
    $origin = git remote get-url origin 2>$null
    if (-not $origin) {
        git remote add origin "git@github.com:$Owner/$Repo.git"
        Ok "added origin ssh"
    } elseif ($origin -notmatch [regex]::Escape("$Owner/$Repo")) {
        Ok "existing origin: $origin (leaving as is)"
    }

    & git push -u origin main
    if ($LASTEXITCODE -ne 0) { Fail "push main failed - does the repo exist and is the ssh key authorised?"; exit 1 }
    & git push origin $Version
    if ($LASTEXITCODE -ne 0) { Fail "push tag failed"; exit 1 }
    Ok "main + $Version pushed"
}

# ---------------------------------------------------------------- release
if (-not $Token) {
    Step "release (skipped: no token)"
    Fail "repo and code are up; the Release itself still needs either an API token or two clicks on the web page."
    Ok "  1. open https://github.com/$Owner/$Repo/releases/new?tag=$Version"
    Ok "  2. title: mdv $Version    body: paste docs/RELEASE-$Version.md"
    Ok "  3. attach: $zip  and  $hashFile"
    exit 3
}

Step "release $Version"
$tmp = Join-Path $env:TEMP "mdv-release.json"
$bodyFile = Join-Path $env:TEMP "mdv-release-body.json"
$notes = Get-Content $notesPath -Raw
Write-Json @{ tag_name = $Version; name = "mdv $Version"; body = $notes; draft = $false; prerelease = $false } $bodyFile

$code = Invoke-Api -Method POST -Url "https://api.github.com/repos/$Owner/$Repo/releases" -BodyFile $bodyFile -OutputFile $tmp
if ($code -ne 201) {
    # 422 usually means the release already exists - reuse it instead of failing
    if ($code -eq 422) {
        Ok "release already exists, reusing"
        $existing = Get-Content $tmp -Raw | ConvertFrom-Json
        $code = Invoke-Api -Method GET -Url "https://api.github.com/repos/$Owner/$Repo/releases/tags/$Version" -OutputFile $tmp
        if ($code -ne 200) { Fail "cannot fetch existing release (HTTP $code)"; exit 1 }
    } else {
        Fail "create release failed (HTTP $code): $(Get-Content $tmp -Raw)"; exit 1
    }
}

$release = Get-Content $tmp -Raw | ConvertFrom-Json
$uploadUrl = $release.upload_url -replace '\{.*\}$', ''
Ok "release #$($release.id)"

Step "upload assets"
foreach ($file in @($zip, $hashFile)) {
    $name = [System.IO.Path]::GetFileName($file)
    $url = "$uploadUrl?name=$name"
    $code = & curl.exe -sS --max-time 600 -X POST -H "Authorization: Bearer $Token" `
        -H "Content-Type: application/octet-stream" -H "User-Agent: mdv-publish" `
        --data-binary "@$file" -o NUL -w "%{http_code}" $url
    if ([int]$code -eq 201) { Ok "uploaded $name" } else { Fail "upload $name failed (HTTP $code)" }
}

Step "done"
Ok "https://github.com/$Owner/$Repo/releases/tag/$Version"
