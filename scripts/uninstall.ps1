# Removes YT Music (ytm_webview). -All also deletes the sign-in and settings.
param([switch]$All)
$ErrorActionPreference = 'Continue'

$dest = Join-Path $env:LOCALAPPDATA 'Programs\YT Music'
$data = Join-Path $env:LOCALAPPDATA 'ytm_webview'

foreach ($p in Get-Process ytm_webview -ErrorAction SilentlyContinue) {
    $null = $p.CloseMainWindow()
    if (-not $p.WaitForExit(10000)) { Stop-Process -Id $p.Id -Force }
}
# WebView2 processes of this app, if any outlived it
Get-CimInstance Win32_Process |
    Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'ytm_webview\\webview' } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }

foreach ($lnk in @(
        (Join-Path ([Environment]::GetFolderPath('Programs')) 'YT Music.lnk'),
        (Join-Path ([Environment]::GetFolderPath('Desktop')) 'YT Music.lnk'))) {
    if (Test-Path $lnk) { Remove-Item $lnk -Force }
}
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\YTMusicWebView' -Recurse -Force -ErrorAction SilentlyContinue
if ($All -and (Test-Path $data)) { Remove-Item $data -Recurse -Force }

# the script runs from the folder it deletes: remove it from a second process once this ends
Start-Process -WindowStyle Hidden powershell.exe -ArgumentList @(
    '-NoProfile', '-Command', "Start-Sleep 2; Remove-Item -LiteralPath '$dest' -Recurse -Force")
Write-Host 'YT Music removed.' $(if (-not $All) { "Sign-in and settings kept in $data (run with -All to delete them)." })
