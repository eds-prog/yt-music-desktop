# Memory of ytm_webview and its WebView2 processes (found by the app's data folder, as a
# WebView2 browser process outlives a killed host and is shared by the next one).
$host_ = Get-Process ytm_webview -ErrorAction SilentlyContinue
$web = Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'ytm_webview\\webview' }

$rows = @()
foreach ($h in $host_) {
    $rows += [pscustomobject]@{ Process = 'host (Rust)'; PrivateMB = [math]::Round($h.PrivateMemorySize64 / 1MB); WorkingSetMB = [math]::Round($h.WorkingSet64 / 1MB) }
}
foreach ($p in $web) {
    $pr = Get-Process -Id $p.ProcessId -ErrorAction SilentlyContinue
    if (-not $pr) { continue }
    $type = if ($p.CommandLine -match '--type=([\w-]+)') { $Matches[1] } else { 'browser' }
    if ($p.CommandLine -match '--utility-sub-type=[\w]+\.mojom\.(\w+)') { $type = $Matches[1] }
    $rows += [pscustomobject]@{ Process = $type; PrivateMB = [math]::Round($pr.PrivateMemorySize64 / 1MB); WorkingSetMB = [math]::Round($pr.WorkingSet64 / 1MB) }
}
$rows | Format-Table -AutoSize | Out-String
"processes: {0}   private total: {1} MB   working set total: {2} MB" -f $rows.Count, ($rows | Measure-Object PrivateMB -Sum).Sum, ($rows | Measure-Object WorkingSetMB -Sum).Sum
