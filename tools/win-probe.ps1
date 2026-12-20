# 探针4：窗口/单实例/退出的端到端检查
# 用法: win-probe.ps1 -Action close|open|second|exit|state
param([string]$Action = "state", [string]$ProcName = "doubao-agent-monitor")

if (-not ("WP" -as [type])) {
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public class WP {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  public static IntPtr Find(uint pid, string cls) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h,l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid) return true;
      var c = new StringBuilder(128); GetClassNameW(h,c,128);
      if (c.ToString() == cls) { found = h; return false; }
      return true; }, IntPtr.Zero);
    return found;
  }
}
'@
}

$procs = @(Get-Process $ProcName -ErrorAction SilentlyContinue)
if ($procs.Count -eq 0) { "process: none"; "window: -"; "tray: -"; exit 0 }
$p = $procs[0]
$pid32 = [uint32]$p.Id
$w = [WP]::Find($pid32, "Tauri Window")
$t = [WP]::Find($pid32, "tray_icon_app")

switch ($Action) {
  "close" {
    [void][WP]::PostMessageW($w, 0x0010, [IntPtr]0, [IntPtr]0)   # WM_CLOSE
    Start-Sleep -Milliseconds 2200
    "after close -> window visible=" + [WP]::IsWindowVisible($w) + " process alive=" + [bool](Get-Process -Id $p.Id -ErrorAction SilentlyContinue) + " tray alive=" + ($t -ne [IntPtr]::Zero -and [WP]::IsWindowVisible($t) -eq $false -or ($t -ne [IntPtr]::Zero))
  }
  "open" {
    # 模拟托盘左键单击（不弹菜单，只打开主界面）
    [void][WP]::PostMessageW($t, 6002, [IntPtr]2, [IntPtr]0x0202)   # WM_LBUTTONUP
    Start-Sleep -Milliseconds 900
    "after tray left click -> window visible=" + [WP]::IsWindowVisible($w)
  }
  "second" {
    Start-Process -FilePath (Join-Path $PSScriptRoot "..\src-tauri\target\debug\doubao-agent-monitor.exe")
    Start-Sleep -Seconds 3
    "process count=" + (@(Get-Process $ProcName -ErrorAction SilentlyContinue)).Count + " window visible=" + [WP]::IsWindowVisible($w)
  }
  "exit" {
    Start-Sleep -Milliseconds 100
    "exit test 由 tray-click.ps1 -Item 3 触发"
  }
  default {
    "process count=" + $procs.Count + " pid=" + $p.Id
    "window found=" + ($w -ne [IntPtr]::Zero) + " visible=" + [WP]::IsWindowVisible($w)
    "tray window found=" + ($t -ne [IntPtr]::Zero)
  }
}
