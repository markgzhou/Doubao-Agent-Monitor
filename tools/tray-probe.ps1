# 探针2：按 tray-icon 的真实消息协议(WM_USER_TRAYICON=6002, lparam=鼠标消息)触发右键菜单，
# 只截图属于本进程的 #32768 弹出菜单窗口，然后关闭菜单。不采集桌面其他内容。
param([string]$ProcName = "doubao-agent-monitor", [string]$Out = "$env:TEMP\dam-tray-menu.png")

Add-Type -AssemblyName System.Drawing
if (-not ("TrayProbe2" -as [type])) {
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

[StructLayout(LayoutKind.Sequential)]
public struct RECT { public int Left, Top, Right, Bottom; }

[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct NOTIFYICONIDENTIFIER2 {
  public uint cbSize; public IntPtr hWnd; public uint uID; public Guid guidItem;
}

public class TrayProbe2 {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("shell32.dll", CharSet=CharSet.Unicode)] public static extern int Shell_NotifyIconGetRect(ref NOTIFYICONIDENTIFIER2 id, out RECT r);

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

  public static string Rect2Str(IntPtr h) {
    RECT r; GetWindowRect(h, out r);
    return (r.Right - r.Left) + "x" + (r.Bottom - r.Top);
  }
}
'@
}

$proc = Get-Process $ProcName -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $proc) { Write-Output "process not running"; exit 1 }
$pid32 = [uint32]$proc.Id
$trayHwnd = [TrayProbe2]::FindByClass($pid32, "tray_icon_app")
if ($trayHwnd -eq [IntPtr]::Zero) { Write-Output "tray window not found"; exit 1 }

$rect = New-Object RECT
$uid = -1
foreach ($u in 0..9) {
  $nid = New-Object NOTIFYICONIDENTIFIER2
  $nid.cbSize = [System.Runtime.InteropServices.Marshal]::SizeOf([type][NOTIFYICONIDENTIFIER2])
  $nid.hWnd = $trayHwnd; $nid.uID = [uint32]$u; $nid.guidItem = [Guid]::Empty
  if ([TrayProbe2]::Shell_NotifyIconGetRect([ref]$nid, [ref]$rect) -eq 0) { $uid = $u; break }
}
if ($uid -lt 0) { Write-Output "icon rect not found"; exit 2 }
Write-Output ("icon rect=({0},{1})-({2},{3}) uid={4}" -f $rect.Left,$rect.Top,$rect.Right,$rect.Bottom,$uid)

# 触发右键菜单：WM_USER_TRAYICON(6002), wparam=图标 id, lparam=WM_RBUTTONUP
[void][TrayProbe2]::PostMessageW($trayHwnd, 6002, [IntPtr]$uid, [IntPtr]0x0205)
Start-Sleep -Milliseconds 900

$menus = [TrayProbe2]::FindMenus($pid32)
Write-Output ("menus=" + $menus.Count)
if ($menus.Count -eq 0) { Write-Output "no menu"; exit 3 }

$mh = $menus[0]
$mr = New-Object RECT
[void][TrayProbe2]::GetWindowRect($mh, [ref]$mr)
$w = $mr.Right - $mr.Left; $h = $mr.Bottom - $mr.Top
Write-Output ("menu rect={0}x{1} visible={2}" -f $w, $h, [TrayProbe2]::IsWindowVisible($mh))

$bmp = New-Object System.Drawing.Bitmap($w, $h)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
$ok = [TrayProbe2]::PrintWindow($mh, $hdc, 0)
$g.ReleaseHdc($hdc); $g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "captured ok=$ok -> $Out"

# 关闭菜单：先发 ESC，仍存在则再发 WM_CANCELMODE
[void][TrayProbe2]::PostMessageW($mh, 0x0100, [IntPtr]0x1B, [IntPtr]0)
Start-Sleep -Milliseconds 300
if ((Get-Process -Id $proc.Id).HasExited) { Write-Output "proc exited?!" }
$still = [TrayProbe2]::FindMenus($pid32)
Write-Output ("menus after esc=" + $still.Count)
if ($still.Count -gt 0) {
  [void][TrayProbe2]::PostMessageW($still[0], 0x001F, [IntPtr]0, [IntPtr]0)  # WM_CANCELMODE
  Start-Sleep -Milliseconds 300
  Write-Output ("menus after cancelmode=" + [TrayProbe2]::FindMenus($pid32).Count)
}
