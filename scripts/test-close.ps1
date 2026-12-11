# Close-dialog checks on the build in target\release: closing asks, "hide" goes to the tray
# in audio only, showing again undoes it, Cancel keeps the window. Plays a muted song.
# Back up %LOCALAPPDATA%\ytm_webview\settings.txt first: the app saves to it.
# (PowerShell passes $null to a C# string as "", hence "*" for any non-dialog class.)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W32c {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  public static IntPtr Find(uint pid, string title, string cls) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      var t = new StringBuilder(64); GetWindowText(h, t, 64); var c = new StringBuilder(64); GetClassName(h, c, 64);
      if (p == pid && t.ToString() == title && (cls == "*" ? c.ToString() != "#32770" : c.ToString() == cls)) { found = h; return false; }
      return true; }, IntPtr.Zero);
    return found;
  }
}
'@
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'target\release\ytm_webview.exe'
$cdp = Join-Path $PSScriptRoot 'cdp-eval.ps1'
function Eval($js) { & $cdp -Js $js }
function AppPid { [uint32](Get-Process ytm_webview | Where-Object Path -eq $exe | Select-Object -First 1).Id }
function MainWin { [W32c]::Find((AppPid), 'YT Music', '*') }
function State { "visible={0} audioOnly={1}" -f [W32c]::IsWindowVisible((MainWin)), (Eval "document.documentElement.classList.contains('ytmw-audio-only')") }
function Close-AndAnswer($button) {
    [void][W32c]::PostMessage((MainWin), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    $dlg = [IntPtr]::Zero
    foreach ($i in 1..20) { Start-Sleep -Milliseconds 250; $dlg = [W32c]::Find((AppPid), 'YT Music', '#32770'); if ($dlg -ne [IntPtr]::Zero) { break } }
    if ($dlg -eq [IntPtr]::Zero) { return "no dialog" }
    # UI Automation doesn't see a TaskDialog's buttons: click by id with TDM_CLICK_BUTTON
    $ids = @{ Cancel = 2; Ocultar = 100; Cerrar = 101 }
    [void][W32c]::PostMessage($dlg, 0x466, [IntPtr]$ids[$button], [IntPtr]::Zero)
    Start-Sleep 3
    "clicked '$button'"
}

$env:YTMW_EXTRA_ARGS = '--remote-debugging-port=9222'
Start-Process $exe | Out-Null
$env:YTMW_EXTRA_ARGS = ''
Start-Sleep 8
Eval "location.href='https://music.youtube.com/watch?v=hT_nvWreIhg'; 'nav'" | Out-Null
Start-Sleep 2
Eval "new Promise(r=>{let n=0;const t=setInterval(()=>{const v=document.querySelector('video');if(v)v.muted=true;if(v&&!v.paused||++n>60){clearInterval(t);setTimeout(()=>{v.muted=true;r('playing muted')},3000)}},250)})"
"start:   " + (State)
Close-AndAnswer 'Cancel'
"cancel:  " + (State)
Close-AndAnswer 'Ocultar'
Start-Sleep 5
"hidden:  " + (State) + " quality=" + (Eval "document.querySelector('#movie_player').getPlaybackQuality()") + " playing=" + (Eval "!document.querySelector('video').paused")
Start-Process $exe | Out-Null   # second launch: shows the running copy
Start-Sleep 4
"shown:   " + (State)
