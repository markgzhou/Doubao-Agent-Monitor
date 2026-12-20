# 探针3：真实点击托盘菜单某一项（菜单为模态，点击落在菜单外只会关闭菜单，不会误触其他窗口）
# 用法：tray-click.ps1 -Item 0|1|2|3   (0=打开主界面 1=开始监控 2=暂停监控 3=退出程序)
param([int]$Item = 2, [string]$ProcName = "doubao-agent-monitor")

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
if (-not ("TrayProbe3" -as [type])) {
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
[StructLayout(LayoutKind.Sequential)]
public struct RECT3 { public int Left, Top, Right, Bottom; }
public class TrayProbe3 {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT3 r);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out RECT3 p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr FindWindowW(string cls, string title);

  public static IntPtr FindByClass(uint pid, string cls) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid) return true;
      var c = new StringBuilder(256); GetClassNameW(h, c, 256);
      if (c.ToString() == cls) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
  public static List<IntPtr> FindMenus(uint pid) {
    var res = new List<IntPtr>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid) return true;
      var c = new StringBuilder(256); GetClassNameW(h, c, 256);
      if (c.ToString() == "#32768") res.Add(h);
      return true;
    }, IntPtr.Zero);
    return res;
  }
}
'@
}

$proc = Get-Process $ProcName -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $proc) { Write-Output "process not running"; exit 1 }
$pid32 = [uint32]$proc.Id
$trayHwnd = [TrayProbe3]::FindByClass($pid32, "tray_icon_app")
if ($trayHwnd -eq [IntPtr]::Zero) { Write-Output "tray window not found"; exit 1 }

# 1) 记住原光标位置，把光标挪到主窗口内部（这样即使菜单提前关闭，点击也落在本程序窗口上，无害）
$old = New-Object RECT3
[void][TrayProbe3]::GetCursorPos([ref]$old)
$mainHwnd = [TrayProbe3]::FindByClass($pid32, "Tauri Window")
$safeX = 400; $safeY = 600
if ($mainHwnd -ne [IntPtr]::Zero) {
  $wr = New-Object RECT3
  [void][TrayProbe3]::GetWindowRect($mainHwnd, [ref]$wr)
  if (($wr.Right - $wr.Left) -gt 40) { $safeX = $wr.Left + 60; $safeY = $wr.Top + 60 }
}
[void][TrayProbe3]::SetCursorPos($safeX, $safeY)
Start-Sleep -Milliseconds 150

# 2) 触发右键菜单
[void][TrayProbe3]::PostMessageW($trayHwnd, 6002, [IntPtr]2, [IntPtr]0x0205)
Start-Sleep -Milliseconds 800
$menus = [TrayProbe3]::FindMenus($pid32)
if ($menus.Count -eq 0) { Write-Output "no menu appeared"; exit 3 }
$mr = New-Object RECT3
[void][TrayProbe3]::GetWindowRect($menus[0], [ref]$mr)
$mw = $mr.Right - $mr.Left; $mh = $mr.Bottom - $mr.Top
Write-Output ("menu at ({0},{1}) {2}x{3}" -f $mr.Left, $mr.Top, $mw, $mh)

# 3) 按“4 项 + 1 条分隔线”的固定布局算目标项中心
$lineH = 25.0
$sep   = 6.0
$yTop  = $mr.Top + 2 + ($lineH / 2)
$y = $yTop + ($Item * $lineH)
if ($Item -ge 3) { $y = $y + $sep }
$cx = $mr.Left + [int]($mw / 2)
$cy = [int]$y
Write-Output "click item=$Item at ($cx,$cy)"

[void][TrayProbe3]::SetCursorPos($cx, $cy)
Start-Sleep -Milliseconds 120
[TrayProbe3]::mouse_event(0x0002, 0, 0, 0, [IntPtr]::Zero)  # LEFTDOWN
Start-Sleep -Milliseconds 60
[TrayProbe3]::mouse_event(0x0004, 0, 0, 0, [IntPtr]::Zero)  # LEFTUP
Start-Sleep -Milliseconds 700

# 4) 清理：恢复光标，确认菜单已消失
[void][TrayProbe3]::SetCursorPos($old.Left, $old.Top)
Write-Output ("menus left=" + ([TrayProbe3]::FindMenus($pid32)).Count)
$p2 = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
Write-Output ("process alive=" + [bool]$p2)
