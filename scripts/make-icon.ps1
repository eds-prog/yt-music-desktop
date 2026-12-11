# Draws the app icon (gradient disc with a white eighth note on a dark rounded square)
# at every size Windows asks for and packs them into assets\icon.ico (PNG entries).
param([string]$Out = (Join-Path $PSScriptRoot '..\assets\icon.ico'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function New-Rounded([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure(); $p
}

function New-IconPng([int]$s) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'; $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'
    $g.Clear([System.Drawing.Color]::Transparent)

    # dark rounded square
    $bg = New-Rounded 0 0 $s $s ($s * 0.22)
    $g.FillPath((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 22, 20, 34))), $bg)

    # gradient disc
    $m = $s * 0.12; $dsz = $s - 2 * $m
    $rect = New-Object System.Drawing.RectangleF $m, $m, $dsz, $dsz
    $grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, ([System.Drawing.Color]::FromArgb(255, 124, 77, 255)), ([System.Drawing.Color]::FromArgb(255, 255, 64, 160)), 45.0
    $g.FillEllipse($grad, $rect)

    # eighth note: head, stem, flag
    $white = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::White)
    $hw = $s * 0.20; $hh = $s * 0.15
    $hx = $s * 0.33; $hy = $s * 0.60
    $st = [System.Drawing.Drawing2D.GraphicsState]$g.Save()
    $g.TranslateTransform($hx + $hw / 2, $hy + $hh / 2); $g.RotateTransform(-20)
    $g.FillEllipse($white, -$hw / 2, -$hh / 2, $hw, $hh)
    $g.Restore($st)
    $sw = [math]::Max(1.0, $s * 0.055)
    $sx = $hx + $hw - $sw * 0.9; $top = $s * 0.25
    $g.FillRectangle($white, [float]$sx, [float]$top, [float]$sw, [float]($hy + $hh * 0.45 - $top))
    $flag = New-Object System.Drawing.Drawing2D.GraphicsPath
    $flag.AddBezier([float]($sx + $sw), [float]$top, [float]($sx + $s * 0.14), [float]($top + $s * 0.06), [float]($sx + $s * 0.22), [float]($top + $s * 0.14), [float]($sx + $s * 0.16), [float]($top + $s * 0.27))
    $flag.AddBezier([float]($sx + $s * 0.16), [float]($top + $s * 0.27), [float]($sx + $s * 0.17), [float]($top + $s * 0.17), [float]($sx + $s * 0.10), [float]($top + $s * 0.13), [float]($sx + $sw), [float]($top + $s * 0.12))
    $flag.CloseFigure()
    $g.FillPath($white, $flag)

    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    , $ms.ToArray()
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$pngs = foreach ($s in $sizes) { , (New-IconPng $s) }

New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
$fs = [System.IO.File]::Create($Out)
$w = New-Object System.IO.BinaryWriter $fs
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $len = $pngs[$i].Length
    $w.Write([byte]($s % 256)); $w.Write([byte]($s % 256)); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32); $w.Write([uint32]$len); $w.Write([uint32]$offset)
    $offset += $len
}
foreach ($p in $pngs) { $w.Write($p) }
$w.Close()
# a preview to look at
[System.IO.File]::WriteAllBytes((Join-Path (Split-Path $Out) 'icon-256.png'), $pngs[-1])
"wrote $Out"
