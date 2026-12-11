# What freeing memory while hidden in the tray gains. Plays a muted song in the installed
# app (started with the debug port), hides it to the tray through the close dialog, then
# measures after each step. Restarts the app normally at the end. Run while nothing plays.
# -Exe tests another build; -Auto waits for the app's own cleanup instead of sending it.
param([string]$Exe = "$env:LOCALAPPDATA\Programs\YT Music\ytm_webview.exe", [switch]$Auto)
$ErrorActionPreference = 'Stop'
$exe = $Exe
$installed = "$env:LOCALAPPDATA\Programs\YT Music\ytm_webview.exe"
$cdp = Join-Path $PSScriptRoot 'cdp-eval.ps1'
$stop = Join-Path $PSScriptRoot 'stop.ps1'
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W32p {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("psapi.dll")] public static extern bool EmptyWorkingSet(IntPtr h);
  public static IntPtr Find(uint pid, string cls) { IntPtr f = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var t = new StringBuilder(64); GetWindowText(h, t, 64); var c = new StringBuilder(64); GetClassName(h, c, 64);
      if (p == pid && t.ToString() == "YT Music" && c.ToString() == cls) { f = h; return false; } return true; }, IntPtr.Zero); return f; }
}
'@
function Eval($js) { & $cdp -Js $js }
function Ids { Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -match 'ytm_webview\\webview' } }
# "Memory" in Task Manager is the private working set
function Show-Memory($label) {
    $ids = @(Ids)
    $perf = Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids.ProcessId -contains $_.IDProcess }
    $rend = $ids | Where-Object { $_.CommandLine -match '--type=renderer' }
    $rp = $perf | Where-Object IDProcess -eq $rend.ProcessId
    $priv = ($ids | ForEach-Object { (Get-Process -Id $_.ProcessId).PrivateMemorySize64 } | Measure-Object -Sum).Sum
    $pws = ($perf | Measure-Object WorkingSetPrivate -Sum).Sum
    $heap = Eval "Math.round(performance.memory.usedJSHeapSize/1048576)"
    $playing = Eval "!document.querySelector('video').paused"
    "{0,-28} renderer: TaskMgr={1,4} MB private={2,4} MB | all WebView2: TaskMgr={3,4} MB private={4,4} MB | JS heap={5} MB playing={6}" -f $label,
        [math]::Round($rp.WorkingSetPrivate/1MB), [math]::Round((Get-Process -Id $rend.ProcessId).PrivateMemorySize64/1MB),
        [math]::Round($pws/1MB), [math]::Round($priv/1MB), $heap, $playing
}

& $stop 2>$null
$env:YTMW_EXTRA_ARGS = '--remote-debugging-port=9222 --enable-precise-memory-info'
$p = Start-Process $exe -PassThru
$env:YTMW_EXTRA_ARGS = ''
Start-Sleep 12
Eval "location.href='https://music.youtube.com/watch?v=hT_nvWreIhg'; 'nav'" | Out-Null
Start-Sleep 2
Eval "new Promise(r=>{let n=0;const t=setInterval(()=>{const v=document.querySelector('video');if(v)v.muted=true;if(v&&!v.paused||++n>60){clearInterval(t);setTimeout(()=>{v.muted=true;r('ok')},3000)}},250)})" | Out-Null
Start-Sleep 10
Show-Memory 'visible, playing'

# hide to the tray via the close dialog (button 100 = hide)
[void][W32p]::PostMessage([W32p]::Find([uint32]$p.Id, 'Window Class'), 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
Start-Sleep 1
$d = [W32p]::Find([uint32]$p.Id, '#32770')
if ($d -ne [IntPtr]::Zero) { [void][W32p]::PostMessage($d, 0x466, [IntPtr]100, [IntPtr]::Zero) }
Start-Sleep 30
Show-Memory 'hidden 30 s (today)'

if ($Auto) {
    # the app's own cleanup (20 s after hiding): wait for it
    Start-Sleep 20
    Show-Memory 'hidden 50 s (auto cleanup)'
    Get-Content "$env:LOCALAPPDATA\ytm_webview\ytm_webview.log" | Select-String 'memory|collected' | Select-Object -Last 6 | ForEach-Object { "  log: $_" }
    Start-Sleep 60
    Show-Memory '... 60 s later'
    Eval "(()=>{const v=document.querySelector('video');v.pause();v.muted=false;return 'paused'})()" | Out-Null
    & $stop 2>$null
    Start-Process $installed | Out-Null
    "app restarted normally (no debug port)"
    return
}
& $cdp -Method HeapProfiler.collectGarbage | Out-Null
Start-Sleep 5
Show-Memory '+ JS garbage collection'

& $cdp -Method Memory.simulatePressureNotification -Params '{"level":"critical"}' | Out-Null
Start-Sleep 5
Show-Memory '+ critical memory pressure'

$rend = Ids | Where-Object { $_.CommandLine -match '--type=renderer' }
foreach ($x in @(Ids)) { [void][W32p]::EmptyWorkingSet((Get-Process -Id $x.ProcessId).Handle) }
Start-Sleep 5
Show-Memory '+ working set trimmed'
Start-Sleep 60
Show-Memory '... 60 s later'

Eval "(()=>{const v=document.querySelector('video');v.pause();v.muted=false;return 'paused'})()" | Out-Null
& $stop 2>$null
Start-Process $installed | Out-Null
"app restarted normally (no debug port)"
