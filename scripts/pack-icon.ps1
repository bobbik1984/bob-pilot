# Developer-only Windows resource generator. Builds use the checked-in ICO.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$repo = Split-Path -Parent $PSScriptRoot
$ink = [Drawing.Color]::FromArgb(20,25,33)
$paper = [Drawing.Color]::White

function New-PilotIconBitmap([int]$size) {
    # The tip and notch lie on x=y. Reflect a single cubic contour so that
    # the pointer axis always intersects the centre of the north-west dot.
    $half = @(
        @(348,348), @(368,328), @(398,329), @(442,342),
        @(535,369), @(648,404), @(711,431),
        @(772,457), @(771,506), @(719,530),
        @(660,556), @(614,560), @(587,587)
    )
    $points = foreach ($p in $half) { [Drawing.Point]::new($p[0],$p[1]) }
    for ($i=$half.Count-2; $i -ge 0; $i--) {
        $points += [Drawing.Point]::new($half[$i][1],$half[$i][0])
    }
    $path = [Drawing.Drawing2D.GraphicsPath]::new()
    $path.AddBeziers([Drawing.Point[]]$points)
    $path.CloseFigure()
    for ($i=0; $i -lt 8; $i++) {
        $angle = $i * [Math]::PI / 4
        $cx = 512 + 396 * [Math]::Cos($angle)
        $cy = 512 + 396 * [Math]::Sin($angle)
        $path.AddEllipse([single]($cx-85),[single]($cy-85),170.0,170.0)
    }
    # Each silhouette has a narrow contrasting edge, never a common plate.
    $rim = [Math]::Min(30,[Math]::Max(9,900/$size))
    $outline = [Drawing.Pen]::new($ink,[single](2*$rim))
    $outline.LineJoin = [Drawing.Drawing2D.LineJoin]::Round
    $fill = [Drawing.SolidBrush]::new($paper)
    $source = [Drawing.Bitmap]::new(1024,1024)
    $g = [Drawing.Graphics]::FromImage($source)
    $bmp = [Drawing.Bitmap]::new($size,$size)
    $dst = [Drawing.Graphics]::FromImage($bmp)
    try {
        $g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $g.DrawPath($outline,$path)
        $g.FillPath($fill,$path)
        $dst.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $dst.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::Half
        $dst.DrawImage($source,0,0,$size,$size)
        return $bmp
    } finally {
        $dst.Dispose(); $g.Dispose(); $source.Dispose()
        $fill.Dispose(); $outline.Dispose(); $path.Dispose()
    }
}

$sizes = @(16,20,24,28,32,40,48,64,96,128,256)
$icons = @()
$offset = 6 + 16 * $sizes.Count
$stream = [IO.MemoryStream]::new()
$writer = [IO.BinaryWriter]::new($stream)
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    foreach ($n in $sizes) {
        $bmp = New-PilotIconBitmap $n
        $png = [IO.MemoryStream]::new()
        try {
            $bmp.Save($png,[Drawing.Imaging.ImageFormat]::Png)
            $icons += ,$png.ToArray()
            $writer.Write([byte]($n % 256))
            $writer.Write([byte]($n % 256))
            $writer.Write([uint16]0)
            $writer.Write([uint16]1)
            $writer.Write([uint16]32)
            $writer.Write([uint32]$png.Length)
            $writer.Write([uint32]$offset)
            $offset += $png.Length
        } finally { $png.Dispose(); $bmp.Dispose() }
    }
    foreach ($icon in $icons) { $writer.Write([byte[]]$icon) }
    [IO.File]::WriteAllBytes((Join-Path $repo 'rust/assets/bob-pilot.ico'),$stream.ToArray())
} finally { $writer.Dispose(); $stream.Dispose() }
