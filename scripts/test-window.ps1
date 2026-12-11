# Window checks for the running app: place/size memory, mini player, close to tray.
# Needs the app started with YTMW_EXTRA_ARGS=--remote-debugging-port=9222 (for the mini step).
param([switch]$Restore, [switch]$Mini)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W32 {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static IntPtr Find(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); var sb = new StringBuilder(64); GetWindowText(h, sb, 64);
      if (p == pid && sb.ToString() == title) { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
  public struct RECT { public int L, T, R, B; }
}
'@
$exe = Join-Path (Split-Path $PSScriptRoot) 'target\release\ytm_webview.exe'
$cdp = Join-Path $PSScriptRoot 'cdp-eval.ps1'
function Get-Win { $p = Get-Process ytm_webview -ErrorAction Stop | Select-Object -First 1; [W32]::Find([uint32]$p.Id, 'YT Music') }
function Show-Rect($label, $h) {
    $r = New-Object W32+RECT; [void][W32]::GetWindowRect($h, [ref]$r)
    $top = ([W32]::GetWindowLong($h, -20) -band 8) -ne 0
    "{0}: x={1} y={2} w={3} h={4} topmost={5} visible={6}" -f $label, $r.L, $r.T, ($r.R - $r.L), ($r.B - $r.T), $top, [W32]::IsWindowVisible($h)
}
function Start-App {
    $env:YTMW_EXTRA_ARGS = '--remote-debugging-port=9222'
    Start-Process $exe | Out-Null
    $env:YTMW_EXTRA_ARGS = ''
    Start-Sleep 12
}

if ($Restore) {
    $h = Get-Win
    [void][W32]::SetWindowPos($h, [IntPtr]::Zero, 200, 150, 1100, 700, 0x0014)
    Start-Sleep 1
    Show-Rect 'moved to' $h
    [void][W32]::SendMessage($h, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)   # WM_CLOSE: to the tray, saves
    Start-Sleep 2
    'saved: ' + ((Get-Content "$env:LOCALAPPDATA\ytm_webview\settings.txt") -join ' ')
    & (Join-Path $PSScriptRoot 'stop.ps1')
    Start-App
    Show-Rect 'after restart' (Get-Win)
}
if ($Mini) {
    $h = Get-Win
    Show-Rect 'before mini' $h
    [void](& $cdp -Js "window.__ytmw.toggleMini(); 'ok'"); Start-Sleep 2
    Show-Rect 'mini on' $h
    [void](& $cdp -Js "window.__ytmw.toggleMini(); 'ok'"); Start-Sleep 2
    Show-Rect 'mini off' $h
}
