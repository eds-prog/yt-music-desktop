# Installs YT Music (ytm_webview) for this Windows user: no administrator needed.
#   %LOCALAPPDATA%\Programs\YT Music   the exe and the uninstaller
#   Start menu > YT Music              shortcut
#   Settings > Apps                    an entry to uninstall it
# The sign-in and settings stay in %LOCALAPPDATA%\ytm_webview, so updating keeps them.
param([switch]$Desktop)
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'target\release\ytm_webview.exe'
if (-not (Test-Path $exe)) { throw "build it first: cargo build --release ($exe not found)" }
$dest = Join-Path $env:LOCALAPPDATA 'Programs\YT Music'
$target = Join-Path $dest 'ytm_webview.exe'
$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

# a running copy holds the exe: close it the normal way first, so WebView2 saves its state
$running = Get-Process ytm_webview -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $target }
foreach ($p in $running) {
    Write-Host 'Closing the running YT Music...'
    $null = $p.CloseMainWindow()
    if (-not $p.WaitForExit(10000)) { Stop-Process -Id $p.Id -Force }
}

New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $exe $target -Force
Copy-Item (Join-Path $PSScriptRoot 'uninstall.ps1') (Join-Path $dest 'uninstall.ps1') -Force

$shell = New-Object -ComObject WScript.Shell
function New-Shortcut($path) {
    $l = $shell.CreateShortcut($path)
    $l.TargetPath = $target
    $l.WorkingDirectory = $dest
    $l.IconLocation = "$target,0"
    $l.Description = 'YouTube Music in a light window'
    $l.Save()
}
$programs = [Environment]::GetFolderPath('Programs')
New-Shortcut (Join-Path $programs 'YT Music.lnk')
if ($Desktop) { New-Shortcut (Join-Path ([Environment]::GetFolderPath('Desktop')) 'YT Music.lnk') }

$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\YTMusicWebView'
New-Item -Path $key -Force | Out-Null
$size = [int]((Get-Item $target).Length / 1KB)
$props = @{
    DisplayName     = 'YT Music'
    DisplayVersion  = $version
    Publisher       = 'ytm_webview (personal build)'
    DisplayIcon     = "$target,0"
    InstallLocation = $dest
    UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$dest\uninstall.ps1`""
}
foreach ($k in $props.Keys) { Set-ItemProperty -Path $key -Name $k -Value $props[$k] }
Set-ItemProperty -Path $key -Name EstimatedSize -Value $size -Type DWord
Set-ItemProperty -Path $key -Name NoModify -Value 1 -Type DWord
Set-ItemProperty -Path $key -Name NoRepair -Value 1 -Type DWord

Write-Host "Installed YT Music $version in $dest"
