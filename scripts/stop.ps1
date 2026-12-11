# Stop ytm_webview and its WebView2 processes (a force-killed host leaves them running).
Get-Process ytm_webview -ErrorAction SilentlyContinue | Stop-Process -Force
Get-CimInstance Win32_Process |
    Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'ytm_webview\\webview' } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
Start-Sleep -Seconds 2
