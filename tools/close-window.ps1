# 探针6：向主窗口发送 WM_CLOSE（等同于点关闭按钮）
param([string]$ProcName = "doubao-agent-monitor")

if (-not ("CW2" -as [type])) {
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public class CW2 {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  public static IntPtr Find(uint pid, string cls) {
    IntPtr f = IntPtr.Zero;
    EnumWindows((h,l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p != pid) return true; var c = new StringBuilder(128); GetClassNameW(h,c,128);
      if (c.ToString()==cls) { f=h; return false; } return true; }, IntPtr.Zero);
    return f;
  }
}
'@
}

$p = Get-Process $ProcName -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { "not running"; exit 1 }
$w = [CW2]::Find([uint32]$p.Id, "Tauri Window")
[void][CW2]::ShowWindow($w, 1)          # 先确保窗口是显示的（SW_SHOWNORMAL）
Start-Sleep -Milliseconds 250
[void][CW2]::PostMessageW($w, 0x0010, [IntPtr]0, [IntPtr]0)
"close posted"
