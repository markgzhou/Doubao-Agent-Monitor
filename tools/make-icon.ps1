# 生成多尺寸 icon.ico（深色底 + 绿色脉冲环），供托盘与窗口使用
Add-Type -AssemblyName System.Drawing

$outDir = Join-Path $PSScriptRoot '..\src-tauri\icons'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

function New-RoundedPath([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-Frame([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.Clear([System.Drawing.Color]::Transparent)

    $pad = [single]($size * 0.04)
    $r = [single][Math]::Max(1.5, $size * 0.22)
    $path = New-RoundedPath $pad $pad ($size - 2*$pad) ($size - 2*$pad) $r
    $bg = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 10, 14, 20))
    $g.FillPath($bg, $path)

    # 外环（绿色脉冲）
    $cx = $size / 2.0
    $cy = $size / 2.0
    $ringW = [single][Math]::Max(1.0, $size * 0.075)
    $ringR = $size * 0.30
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 34, 197, 94)), $ringW
    $g.DrawEllipse($pen, [single]($cx - $ringR), [single]($cy - $ringR), [single]($ringR * 2), [single]($ringR * 2))

    # 中心实心点
    $dotR = [single][Math]::Max(1.0, $size * 0.135)
    $dot = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 34, 197, 94))
    $g.FillEllipse($dot, [single]($cx - $dotR), [single]($cy - $dotR), [single]($dotR * 2), [single]($dotR * 2))

    # 右上角琥珀色小点（表示「等工具」状态）
    if ($size -ge 24) {
        $sr = [single][Math]::Max(1.0, $size * 0.085)
        $sx = $size * 0.735
        $sy = $size * 0.735
        $amber = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 245, 158, 11))
        $g.FillEllipse($amber, [single]($sx - $sr), [single]($sy - $sr), [single]($sr * 2), [single]($sr * 2))
        $amber.Dispose()
    }

    $pen.Dispose(); $dot.Dispose(); $bg.Dispose(); $g.Dispose()
    return $bmp
}

# 各尺寸转 PNG 字节
$sizes = @(16, 20, 24, 32, 48, 64, 128, 256)
$frames = @()
foreach ($s in $sizes) {
    $bmp = New-Frame $s
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $frames += , @{ size = $s; bytes = $ms.ToArray() }
    if ($s -eq 32) { $bmp.Save((Join-Path $outDir '32x32.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    if ($s -eq 128) { $bmp.Save((Join-Path $outDir '128x128.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    if ($s -eq 256) { $bmp.Save((Join-Path $outDir 'icon.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    $ms.Dispose(); $bmp.Dispose()
}

# 组装 ICO（Vista+ 支持 PNG 帧）
$icoPath = Join-Path $outDir 'icon.ico'
$fs = [System.IO.File]::Create($icoPath)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([UInt16]0)                 # reserved
$bw.Write([UInt16]1)                 # type = icon
$bw.Write([UInt16]$frames.Count)     # count
$offset = 6 + 16 * $frames.Count
foreach ($f in $frames) {
    $sz = $f.size
    $bw.Write([Byte]$(if ($sz -ge 256) { 0 } else { $sz }))
    $bw.Write([Byte]$(if ($sz -ge 256) { 0 } else { $sz }))
    $bw.Write([Byte]0)               # color count
    $bw.Write([Byte]0)               # reserved
    $bw.Write([UInt16]1)             # planes
    $bw.Write([UInt16]32)            # bit count
    $bw.Write([UInt32]$f.bytes.Length)
    $bw.Write([UInt32]$offset)
    $offset += $f.bytes.Length
}
foreach ($f in $frames) { $bw.Write($f.bytes) }
$bw.Flush(); $bw.Dispose(); $fs.Dispose()

Get-ChildItem $outDir | Select-Object Name, Length
