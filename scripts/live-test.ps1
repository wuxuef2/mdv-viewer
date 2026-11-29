# mdv streaming acceptance test
#
# Replays real "an agent writes a file while you read it" traffic to check two things:
#   Scenario A: the file is still being written (no trailing newline) -> follow the tail like tail -f
#   Scenario B: reading a finished report -> appending must **not** disturb reading, only show "N updates"
#
# Usage: pwsh -File scripts/live-test.ps1
#       pwsh -File scripts/live-test.ps1 -Lines 80 -IntervalMs 40

param(
    [int]$Lines = 40,
    [int]$IntervalMs = 60,
    [string]$OutDir = ".shots"
)

$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $root
$OutDir = Join-Path $root $OutDir
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$exe = Join-Path $root "target\debug\mdv.exe"
if (!(Test-Path $exe)) { throw "run cargo build first: $exe not found" }

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class MdvShot {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
}
"@
[void][MdvShot]::SetProcessDPIAware()

function Save-Shot([string]$name) {
    $p = Get-Process mdv -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$p) { Write-Output "  [shot] mdv is not running"; return }
    $h = $p.MainWindowHandle
    [void][MdvShot]::SetForegroundWindow($h)
    Start-Sleep -Milliseconds 350
    $r = New-Object MdvShot+RECT
    [void][MdvShot]::GetWindowRect($h, [ref]$r)
    $w = $r.Right - $r.Left; $ht = $r.Bottom - $r.Top
    if ($w -le 0 -or $ht -le 0) { Write-Output "  [shot] invalid window rect"; return }
    $bmp = New-Object System.Drawing.Bitmap $w, $ht
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size $w, $ht))
    $path = Join-Path $OutDir "$name.png"
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    Write-Output "  [shot] $path"
}

function Start-Mdv([string]$file) {
    Get-Process mdv -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    Start-Process -FilePath $exe `
        -ArgumentList $file `
        -WorkingDirectory $root `
        -RedirectStandardOutput (Join-Path $OutDir "mdv.out.log") `
        -RedirectStandardError  (Join-Path $OutDir "mdv.err.log") | Out-Null
    Start-Sleep -Seconds 3
    $p = Get-Process mdv -ErrorAction SilentlyContinue | Select-Object -First 1
    if (!$p) { throw "mdv did not start; see $OutDir\mdv.err.log" }
    Write-Output "  [proc] pid=$($p.Id) mem=$([math]::Round($p.WorkingSet64/1MB,1))MB"
}

$live = Join-Path $root "reports\live.md"

# ---------------- Scenario A: file still being written, should follow ----------------
Write-Output "== Scenario A: a document being written (no trailing newline -> follow mode) =="
$head = "# 实时生成的审计报告`n`n审计器已启动，正在扫描 services/payment ……`n`n结论正在生成中"
[System.IO.File]::WriteAllText($live, $head, [System.Text.UTF8Encoding]::new($false))
Start-Mdv "reports\live.md"
Save-Shot "02-follow-start"

for ($i = 1; $i -le $Lines; $i++) {
    [System.IO.File]::AppendAllText($live, "`n`n- 第 $i 条：已检查模块 mod_$i 的依赖关系", [System.Text.UTF8Encoding]::new($false))
    Start-Sleep -Milliseconds $IntervalMs
    if ($i -eq [math]::Floor($Lines / 2)) { Save-Shot "03-follow-mid" }
}
Start-Sleep -Milliseconds 800
Save-Shot "04-follow-end"

$p = Get-Process mdv -ErrorAction SilentlyContinue | Select-Object -First 1
Write-Output "  [alive] $([bool]$p)"
Write-Output "  [file]  $([System.IO.File]::ReadAllText($live).Length) chars"

# ---------------- Scenario B: reading a finished report, appends must not disturb ----------------
Write-Output "== Scenario B: appending while reading (should stay put and show the update pill) =="
$read = Join-Path $root "reports\reading.md"
$base = [System.IO.File]::ReadAllText((Join-Path $root "reports\demo.md"))
[System.IO.File]::WriteAllText($read, $base, [System.Text.UTF8Encoding]::new($false))
Start-Mdv "reports\reading.md"
Save-Shot "05-read-before"

for ($i = 1; $i -le 6; $i++) {
    [System.IO.File]::AppendAllText($read, "`n`n## 追加的第 $i 段`n`n这一段是在你阅读时写进来的，不应该把画面拽走。`n", [System.Text.UTF8Encoding]::new($false))
    Start-Sleep -Milliseconds 250
}
Start-Sleep -Milliseconds 800
Save-Shot "06-read-after"

$p = Get-Process mdv -ErrorAction SilentlyContinue | Select-Object -First 1
Write-Output "  [alive] $([bool]$p)"

Write-Output ""
Write-Output "== stderr (only libpng icon warnings expected) =="
Get-Content (Join-Path $OutDir "mdv.err.log") -ErrorAction SilentlyContinue |
    Where-Object { $_ -notmatch 'libpng warning' } |
    Select-Object -First 15
Write-Output "== done =="
