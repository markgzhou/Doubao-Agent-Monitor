# 探针5：按窗口内相对坐标点击本程序窗口（坐标与 capture-window.ps1 输出的截图一致）
# 用法: click-window.ps1 -X 331 -Y 135
param([int]$X = 0, [int]$Y = 0, [string]$ProcName = "doubao-agent-monitor")

if (-not ("CW" -as [type])) {
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
[StructLayout(LayoutKind.Sequential)] public struct RECT5 { public int Left, Top, Right, Bottom; }
public class CW {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT5 r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out RECT5 p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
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

$p = Get-Process $ProcName -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { "process not running"; exit 1 }
$h = [CW]::Find([uint32]$p.Id, "Tauri Window")
if ($h -eq [IntPtr]::Zero) { "window not found"; exit 1 }
$r = New-Object RECT5
[void][CW]::GetWindowRect($h, [ref]$r)
# 先把窗口提到前台再点，否则点在别的窗口或只触发激活
[void][CW]::ShowWindow($h, 9)
[void][CW]::SetForegroundWindow($h)
Start-Sleep -Milliseconds 250
$old = New-Object RECT5
[void][CW]::GetCursorPos([ref]$old)
$tx = $r.Left + $X; $ty = $r.Top + $Y
[void][CW]::SetCursorPos($tx, $ty)
Start-Sleep -Milliseconds 150
[CW]::mouse_event(0x0002, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Milliseconds 60
[CW]::mouse_event(0x0004, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Milliseconds 400
[void][CW]::SetCursorPos($old.Left, $old.Top)
"clicked window-relative ($X,$Y) => screen ($tx,$ty)"
