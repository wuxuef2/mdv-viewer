# mdv 流式渲染验收脚本
#
# 用真实的「agent 边写文件」行为来验证两件事：
#   场景 A：文档正在被写（末尾无换行）→ 应当自动跟随到底部，像 tail -f
#   场景 B：在读一份已完成的报告 → 追加内容时**不得打断阅读**，只提示「↓ N 条更新」
#
# 用法：pwsh -File scripts/live-test.ps1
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
if (!(Test-Path $exe)) { throw "先 cargo build：找不到 $exe" }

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
    if (!$p) { Write-Output "  [shot] mdv 不在运行"; return }
    $h = $p.MainWindowHandle
    [void][MdvShot]::SetForegroundWindow($h)
    Start-Sleep -Milliseconds 350
    $r = New-Object MdvShot+RECT
    [void][MdvShot]::GetWindowRect($h, [ref]$r)
    $w = $r.Right - $r.Left; $ht = $r.Bottom - $r.Top
    if ($w -le 0 -or $ht -le 0) { Write-Output "  [shot] 窗口矩形无效"; return }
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
    if (!$p) { throw "mdv 未能启动，看 $OutDir\mdv.err.log" }
    Write-Output "  [proc] pid=$($p.Id) mem=$([math]::Round($p.WorkingSet64/1MB,1))MB"
}

$live = Join-Path $root "reports\live.md"

# ---------------- 场景 A：文档正在被写，应当自动跟随 ----------------
Write-Output "== 场景 A：正在写入的文档（无末尾换行 → 跟随模式）=="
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

# ---------------- 场景 B：在读已完成报告，追加时不得打扰 ----------------
Write-Output "== 场景 B：阅读中追加内容（应停在原位 + 出现「↓ N 条更新」）=="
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
Write-Output "== stderr（应只有 libpng 图标警告）=="
Get-Content (Join-Path $OutDir "mdv.err.log") -ErrorAction SilentlyContinue |
    Where-Object { $_ -notmatch 'libpng warning' } |
    Select-Object -First 15
Write-Output "== 完成 =="
