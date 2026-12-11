# Where the renderer's memory goes: engine alone (about:blank), YouTube Music open, and
# playing (muted, audio only). Starts the installed app with the debug port, so it restarts
# the app; run it while nothing is playing. Restarts the app normally at the end.
$ErrorActionPreference = 'Stop'
$exe = "$env:LOCALAPPDATA\Programs\YT Music\ytm_webview.exe"
$cdp = Join-Path $PSScriptRoot 'cdp-eval.ps1'
$stop = Join-Path $PSScriptRoot 'stop.ps1'
function Eval($js) { & $cdp -Js $js }
function Renderer {
    $r = Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'ytm_webview\\webview' -and $_.CommandLine -match '--type=renderer' }
    $p = Get-Process -Id $r.ProcessId
    $all = Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'ytm_webview\\webview' } | ForEach-Object { (Get-Process -Id $_.ProcessId).PrivateMemorySize64 } | Measure-Object -Sum
    "renderer private={0} MB ws={1} MB | all WebView2 private={2} MB" -f [math]::Round($p.PrivateMemorySize64/1MB), [math]::Round($p.WorkingSet64/1MB), [math]::Round($all.Sum/1MB)
}
function Js { Eval "JSON.stringify({jsHeapMB: Math.round(performance.memory.usedJSHeapSize/1048576), jsHeapTotalMB: Math.round(performance.memory.totalJSHeapSize/1048576), domNodes: document.getElementsByTagName('*').length, scripts: document.scripts.length})" }

& $stop 2>$null
$env:YTMW_EXTRA_ARGS = '--remote-debugging-port=9222 --enable-precise-memory-info'
Start-Process $exe | Out-Null
$env:YTMW_EXTRA_ARGS = ''
Start-Sleep 15
"1. YouTube Music home:  " + (Renderer) + " | " + (Js)

Eval "location.href='https://music.youtube.com/watch?v=hT_nvWreIhg'; 'nav'" | Out-Null
Start-Sleep 2
Eval "new Promise(r=>{let n=0;const t=setInterval(()=>{const v=document.querySelector('video');if(v)v.muted=true;if(v&&!v.paused||++n>60){clearInterval(t);setTimeout(()=>{v.muted=true;r('ok')},3000)}},250)})" | Out-Null
Eval "window.__ytmw.trayAudio(true); 'audio only'" | Out-Null
Start-Sleep 20
"2. playing, audio only: " + (Renderer) + " | " + (Js) + " | quality=" + (Eval "document.querySelector('#movie_player').getPlaybackQuality()")
Eval "(()=>{const v=document.querySelector('video');return JSON.stringify({bufferedSec: v.buffered.length? Math.round(v.buffered.end(v.buffered.length-1)-v.currentTime):0})})()"

Eval "document.querySelector('video').pause(); document.querySelector('video').muted=false; location.href='about:blank'; 'blank'" | Out-Null
Start-Sleep 12
"3. empty page (engine): " + (Renderer)

& $stop 2>$null
Start-Process $exe | Out-Null
"app restarted normally (no debug port)"
