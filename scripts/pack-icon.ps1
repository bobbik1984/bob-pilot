# Developer-only PNG to multi-resolution ICO conversion. Builds use the checked-in ICO.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$repo = Split-Path -Parent $PSScriptRoot
$img = [Drawing.Image]::FromFile((Join-Path $repo 'docs/assets/bob-pilot.png'))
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
        $bmp = [Drawing.Bitmap]::new($n,$n,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [Drawing.Graphics]::FromImage($bmp)
        $png = [IO.MemoryStream]::new()
        try {
            $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::Half
            $g.DrawImage($img,0,0,$n,$n)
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
        } finally { $png.Dispose(); $g.Dispose(); $bmp.Dispose() }
    }
    foreach ($icon in $icons) { $writer.Write([byte[]]$icon) }
    [IO.File]::WriteAllBytes((Join-Path $repo 'rust/assets/bob-pilot.ico'),$stream.ToArray())
} finally { $writer.Dispose(); $stream.Dispose(); $img.Dispose() }
