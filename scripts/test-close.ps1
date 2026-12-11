# Close-question checks on the build in target\release: the X shows the page's own dialog;
# Cancel keeps the window; Hide goes to the tray in audio only and showing again undoes it;
# with the page busy the Windows dialog comes instead; Quit + "don't ask again" quits and
# saves it. Plays a muted song. Saves a screenshot of the dialog to target\close-dialog.png.
# Back up %LOCALAPPDATA%\ytm_webview\settings.txt first: the app saves to it.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W32c {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  // cls "*": any class but a dialog's (PowerShell passes $null to a C# string as "")
  public static IntPtr Find(uint pid, string cls) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      var t = new StringBuilder(64); GetWindowText(h, t, 64); var c = new StringBuilder(64); GetClassName(h, c, 64);
      if (p == pid && t.ToString() == "YT Music" && (cls == "*" ? c.ToString() != "#32770" : c.ToString() == cls)) { found = h; return false; }
      return true; }, IntPtr.Zero);
    return found;
  }
  public struct RECT { public int L, T, R, B; }
}
'@
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'target\release\ytm_webview.exe'
$cdp = Join-Path $PSScriptRoot 'cdp-eval.ps1'
function Eval($js) { & $cdp -Js $js }
function AppPid { [uint32](Get-Process ytm_webview | Where-Object Path -eq $exe | Select-Object -First 1).Id }
function MainWin { [W32c]::Find((AppPid), '*') }
function WinDialog { [W32c]::Find((AppPid), '#32770') }
function State { "visible={0} audioOnly={1} pageDialog={2}" -f [W32c]::IsWindowVisible((MainWin)),
    (Eval "document.documentElement.classList.contains('ytmw-audio-only')"), (Eval "!!document.getElementById('ytmw-dlg')") }
function Close-Window { [void][W32c]::PostMessage((MainWin), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 1 }
function Snap($path) {
    $h = MainWin; [void][W32c]::SetForegroundWindow($h); Start-Sleep -Milliseconds 400
    $r = New-Object W32c+RECT; [void][W32c]::GetWindowRect($h, [ref]$r)
    $bmp = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
    [Drawing.Graphics]::FromImage($bmp).CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size); $bmp.Save($path)
}

$env:YTMW_EXTRA_ARGS = '--remote-debugging-port=9222'
Start-Process $exe | Out-Null
$env:YTMW_EXTRA_ARGS = ''
Start-Sleep 8
Eval "location.href='https://music.youtube.com/watch?v=hT_nvWreIhg'; 'nav'" | Out-Null
Start-Sleep 2
Eval "new Promise(r=>{let n=0;const t=setInterval(()=>{const v=document.querySelector('video');if(v)v.muted=true;if(v&&!v.paused||++n>60){clearInterval(t);setTimeout(()=>{v.muted=true;r('playing muted')},3000)}},250)})"
"start:     " + (State)

Close-Window
"X:         " + (State) + " windowsDialog=" + ((WinDialog) -ne [IntPtr]::Zero)
Snap (Join-Path $root 'target\close-dialog.png')
Eval "document.querySelector('#ytmw-dlg .cancel').click(); 'cancel'" | Out-Null
Start-Sleep 1
"cancel:    " + (State)

Close-Window
Eval "document.querySelector('#ytmw-dlg .opt.primary').click(); 'hide'" | Out-Null
Start-Sleep 5
"hide:      " + (State) + " playing=" + (Eval "!document.querySelector('video').paused")
Start-Process $exe | Out-Null   # second launch: shows the running copy
Start-Sleep 4
"shown:     " + (State)

# page busy for 4 s: the question has to come as a Windows dialog
$job = Start-Job -ScriptBlock { param($c) & $c -Js "(()=>{const t=Date.now();while(Date.now()-t<4000);return 'done'})()" } -ArgumentList $cdp
Start-Sleep 1
Close-Window
Start-Sleep 2
$d = WinDialog
"busy page: windowsDialog=" + ($d -ne [IntPtr]::Zero)
if ($d -ne [IntPtr]::Zero) { [void][W32c]::PostMessage($d, 0x466, [IntPtr]2, [IntPtr]::Zero) }   # its Cancel
Receive-Job $job -Wait | Out-Null; Remove-Job $job
Start-Sleep 2
"after:     " + (State)

Close-Window
Eval "(()=>{const v=document.querySelector('video');v.pause();v.muted=false;document.querySelector('#ytmw-dlg input').click();document.querySelectorAll('#ytmw-dlg .opt')[1].click();return 'quit'})()" | Out-Null
Start-Sleep 3
"quit:      running=" + [bool](Get-Process ytm_webview -ErrorAction SilentlyContinue | Where-Object Path -eq $exe)
"settings:  " + ((Get-Content "$env:LOCALAPPDATA\ytm_webview\settings.txt") -join ' ')
