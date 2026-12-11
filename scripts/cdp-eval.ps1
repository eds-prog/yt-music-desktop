# Evaluates JavaScript in the running app's page through the DevTools protocol.
# -Method/-Params sends any other DevTools command instead (e.g. -Method HeapProfiler.collectGarbage).
# The app must run with YTMW_EXTRA_ARGS=--remote-debugging-port=9222 (localhost only).
param([string]$Js, [string]$Method, [string]$Params = '{}', [int]$Port = 9222)
$ErrorActionPreference = 'Stop'

$targets = Invoke-RestMethod "http://127.0.0.1:$Port/json"
$page = $targets | Where-Object { $_.type -eq 'page' -and $_.url -like 'https://music.youtube.com*' } | Select-Object -First 1
if (-not $page) { throw "no music.youtube.com page on port $Port" }

$ws = New-Object System.Net.WebSockets.ClientWebSocket
$ct = [Threading.CancellationToken]::None
$ws.ConnectAsync([Uri]$page.webSocketDebuggerUrl, $ct).Wait()
if ($Method) {
    $msg = '{"id":1,"method":"' + $Method + '","params":' + $Params + '}'
} elseif ($Js) {
    $msg = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $Js; returnByValue = $true; awaitPromise = $true } } | ConvertTo-Json -Depth 5 -Compress
} else { throw "give -Js or -Method" }
$bytes = [Text.Encoding]::UTF8.GetBytes($msg)
$ws.SendAsync([ArraySegment[byte]]$bytes, 'Text', $true, $ct).Wait()

$buf = New-Object byte[] 1048576
$sb = New-Object Text.StringBuilder
do {
    $r = $ws.ReceiveAsync([ArraySegment[byte]]$buf, $ct).Result
    [void]$sb.Append([Text.Encoding]::UTF8.GetString($buf, 0, $r.Count))
} until ($r.EndOfMessage)
$ws.Dispose()
$res = $sb.ToString() | ConvertFrom-Json
if ($res.error) { throw "DevTools error: $($res.error.message)" }
if ($Method) { return ($res.result | ConvertTo-Json -Compress -Depth 5) }
if ($res.result.exceptionDetails) { throw "JS error: $($res.result.exceptionDetails.exception.description)" }
$res.result.result.value
