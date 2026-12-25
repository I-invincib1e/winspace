# Rebuild the contact sheet using the actual Windows renderer at 150%.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot
$base = Join-Path $root 'target/ui-preview'
$previous = $env:INV_UI_PREVIEW
$oldLib = $env:LIB
Push-Location -LiteralPath $root
try {
    $env:INV_UI_PREVIEW = (New-Item -Force -ItemType Directory -Path $base).FullName
    $env:LIB = (Join-Path $root '.cargo/m0-libs') + ';' + $oldLib
    cargo test --locked --offline --bin inv-island desktop::paint
    if ($LASTEXITCODE -ne 0) { throw 'Rendering test failed' }
} finally {
    $env:INV_UI_PREVIEW = $previous
    $env:LIB = $oldLib
    Pop-Location
}
function Draw-Island([string]$Skin,[string]$View,[int]$X,[int]$Y) {
    $files = @(Get-ChildItem -LiteralPath $base -Filter "$Skin-144-$View-*.bgra")
    if ($files.Count -ne 1) { throw "Expected one $Skin $View render" }
    $file = $files[0]
    $dims = $file.BaseName.Split('-')
    $width = [int]$dims[-2]
    $height = [int]$dims[-1]
    $format = [Drawing.Imaging.PixelFormat]::Format32bppPArgb
    $bitmap = [Drawing.Bitmap]::new($width, $height, $format)
    try {
        $area = [Drawing.Rectangle]::new(0,0,$width,$height)
        $bits = $bitmap.LockBits($area,[Drawing.Imaging.ImageLockMode]::WriteOnly,$format)
        try {
            [Runtime.InteropServices.Marshal]::Copy([IO.File]::ReadAllBytes($file.FullName),0,$bits.Scan0,$width*$height*4)
        } finally { $bitmap.UnlockBits($bits) }
        $g.DrawImageUnscaled($bitmap, [int]($X-$width/2), [int]($Y-$height/2))
    } finally { $bitmap.Dispose() }
}
$sheet = [Drawing.Bitmap]::new(1280, 900)
$g = [Drawing.Graphics]::FromImage($sheet)
$title = [Drawing.Font]::new('Segoe UI Semibold',27,[Drawing.GraphicsUnit]::Pixel)
$label = [Drawing.Font]::new('Segoe UI',19,[Drawing.GraphicsUnit]::Pixel)
try {
    $g.Clear([Drawing.ColorTranslator]::FromHtml('#EEF0F3'))
    $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
    $g.DrawString('INV Island', $title, [Drawing.Brushes]::Black, 38, 24)
    $g.DrawString('Windows 11   /   RC3   /   150%', $label, [Drawing.Brushes]::DimGray, 974, 32)
    $g.DrawLine([Drawing.Pens]::LightGray, 42, 90, 1238, 90)
    $g.DrawLine([Drawing.Pens]::LightGray, 640, 122, 640, 858)
    foreach ($skin in 'Obsidian','Monochrome') {
        $x = if ($skin -eq 'Obsidian') {320} else {960}
        $g.DrawString($skin, $title, [Drawing.Brushes]::Black, ($x-282), 116)
        Draw-Island $skin clock ($x-204) 200
        Draw-Island $skin together ($x+81) 200
        Draw-Island $skin player $x 365
        Draw-Island $skin keyboard $x 604
        Draw-Island $skin complete ($x-81) 779
        Draw-Island $skin mark ($x+205) 779
    }
    $g.DrawString('Native renders with sample metadata and artwork', $label, [Drawing.Brushes]::DimGray, 38, 846)
    $sheet.Save((Join-Path $root 'implementation/evidence/rc3-preview.png'),[Drawing.Imaging.ImageFormat]::Png)
} finally {
    $label.Dispose()
    $title.Dispose()
    $g.Dispose()
    $sheet.Dispose()
}