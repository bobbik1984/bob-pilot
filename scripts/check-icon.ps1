param([Parameter(Mandatory=$true)][string]$Exe,[string]$Preview)
# Verify embedded RT_ICON bytes and actual Windows size selection, without launching the app.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
if (-not ('BobIconProbe' -as [type])) {
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class BobIconProbe {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr LoadLibraryEx(string file, IntPtr h, uint flags);
    [DllImport("kernel32.dll")] public static extern bool FreeLibrary(IntPtr mod);
    [DllImport("kernel32.dll", EntryPoint="FindResourceW")] public static extern IntPtr FindResource(IntPtr mod, IntPtr name, IntPtr kind);
    [DllImport("kernel32.dll")] public static extern IntPtr LoadResource(IntPtr mod, IntPtr res);
    [DllImport("kernel32.dll")] public static extern IntPtr LockResource(IntPtr data);
    [DllImport("kernel32.dll")] public static extern int SizeofResource(IntPtr mod, IntPtr res);
    [DllImport("user32.dll", EntryPoint="LoadImageW")] public static extern IntPtr LoadImage(IntPtr mod, IntPtr id, int kind, int w, int h, int flag);
    [DllImport("user32.dll")] public static extern bool DestroyIcon(IntPtr icon);
}
'@
}
$path = (Resolve-Path -LiteralPath $Exe).Path
$ico = [IO.File]::ReadAllBytes((Join-Path $PSScriptRoot '../rust/assets/bob-pilot.ico'))
$mod = [BobIconProbe]::LoadLibraryEx($path,[IntPtr]::Zero,34)
if ($mod -eq [IntPtr]::Zero) { throw 'Cannot load resources' }
$sheet = [Drawing.Bitmap]::new(760,300)
$g = [Drawing.Graphics]::FromImage($sheet)
try {
    $g.Clear([Drawing.Color]::WhiteSmoke)
    $taskbar = [Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(18,18,18))
    try { $g.FillRectangle($taskbar,380,0,380,300) } finally { $taskbar.Dispose() }
    $count = [BitConverter]::ToUInt16($ico,4)
    $x = 47
    for ($i=0; $i -lt $count; $i++) {
        $pos = 6+16*$i
        $n = [int]$ico[$pos]
        if (!$n) { $n=256 }
        $len = [BitConverter]::ToInt32($ico,$pos+8)
        $off = [BitConverter]::ToInt32($ico,$pos+12)
        $res = [BobIconProbe]::FindResource($mod,[IntPtr]($i+1),[IntPtr]3)
        if ([BobIconProbe]::SizeofResource($mod,$res) -ne $len) { throw "Resource $n missing" }
        $ptr = [BobIconProbe]::LockResource([BobIconProbe]::LoadResource($mod,$res))
        $bytes = [byte[]]::new($len)
        [Runtime.InteropServices.Marshal]::Copy($ptr,$bytes,0,$len)
        if ([Convert]::ToBase64String($bytes) -cne [Convert]::ToBase64String($ico,$off,$len)) { throw "Payload $n differs" }
        $stream = [IO.MemoryStream]::new($bytes)
        $sprite = [Drawing.Bitmap]::new($stream)
        try {
            if ($sprite.GetPixel($n/4,$n/2).A -ne 0 -or $sprite.GetPixel($n/2,$n/2).A -ne 255) {
                throw "Expected a transparent gap and opaque pointer at size $n"
            }
        } finally { $sprite.Dispose(); $stream.Dispose() }
        $h = [BobIconProbe]::LoadImage($mod,[IntPtr]1,1,$n,$n,0)
        if (!$h.ToInt64()) { throw "Windows could not load $n" }
        $icon = [Drawing.Icon]::FromHandle($h)
        try {
            if ($icon.Width -ne $n -or $icon.Height -ne $n) { throw "Size mismatch $n" }
            if ($n -in 16,24,32,48,64,128) {
                foreach ($base in @(0,380)) {
                    if ($n -eq 128) { $g.DrawIcon($icon,($base+126),34) }
                    else { $g.DrawIcon($icon,($base+$x),(219-$n/2)) }
                }
                $x += $n + 25
            }
        } finally { $icon.Dispose(); [void][BobIconProbe]::DestroyIcon($h) }
    }
    if ($Preview) { $sheet.Save($Preview,[Drawing.Imaging.ImageFormat]::Png) }
    "PASS $count embedded icons, bytes, transparency and native sizes"
} finally { $g.Dispose(); $sheet.Dispose(); [void][BobIconProbe]::FreeLibrary($mod) }
