# Rebuild Liquid Glass PNG contact sheets from rendered BGRA frames at 150% DPI.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$base = Join-Path $root 'target/liquid-preview'
$outDir = Join-Path $root 'docs/evidence/liquid'
New-Item -Force -ItemType Directory -Path $base | Out-Null
New-Item -Force -ItemType Directory -Path $outDir | Out-Null
Get-ChildItem -LiteralPath $base -Filter '*.bgra' -ErrorAction SilentlyContinue | Remove-Item -Force

$previous = $env:INV_LIQUID_PREVIEW
$oldLib = $env:LIB
Push-Location -LiteralPath $root
try {
    $env:INV_LIQUID_PREVIEW = $base
    $env:LIB = (Join-Path $root '.cargo/m0-libs') + ';' + $oldLib
    cargo test --locked --offline --bin inv-island desktop::liquid::tests
    if ($LASTEXITCODE -ne 0) { throw 'Liquid rendering tests failed' }
} finally {
    $env:INV_LIQUID_PREVIEW = $previous
    $env:LIB = $oldLib
    Pop-Location
}

function Load-BgraBitmap([string]$Prefix) {
    $files = @(Get-ChildItem -LiteralPath $base -Filter "$Prefix-*.bgra")
    if ($files.Count -ne 1) {
        throw "Expected one BGRA frame for '$Prefix', found $($files.Count)"
    }
    $file = $files[0]
    $parts = $file.BaseName.Split('-')
    $width = [int]$parts[-2]
    $height = [int]$parts[-1]
    $format = [Drawing.Imaging.PixelFormat]::Format32bppPArgb
    $bitmap = [Drawing.Bitmap]::new($width, $height, $format)
    $area = [Drawing.Rectangle]::new(0, 0, $width, $height)
    $bits = $bitmap.LockBits($area, [Drawing.Imaging.ImageLockMode]::WriteOnly, $format)
    try {
        $bytes = [IO.File]::ReadAllBytes($file.FullName)
        [Runtime.InteropServices.Marshal]::Copy($bytes, 0, $bits.Scan0, $width * $height * 4)
    } finally {
        $bitmap.UnlockBits($bits)
    }
    return $bitmap
}

function Draw-CardFrame([Drawing.Graphics]$g, [string]$Prefix, [string]$Caption, [int]$CenterX, [int]$CenterY, [Drawing.Font]$LabelFont, [Drawing.Brush]$TextBrush, [bool]$DrawPattern = $false) {
    $bmp = Load-BgraBitmap $Prefix
    try {
        $captionOffset = 6
        if ($DrawPattern) {
            $padX = 24
            $padY = 14
            $rx = [int]($CenterX - $bmp.Width / 2 - $padX)
            $ry = [int]($CenterY - $bmp.Height / 2 - $padY)
            $rw = $bmp.Width + $padX * 2
            $rh = $bmp.Height + $padY * 2
            $grad = [Drawing.Drawing2D.LinearGradientBrush]::new(
                [Drawing.Point]::new($rx, $ry),
                [Drawing.Point]::new($rx + $rw, $ry + $rh),
                [Drawing.Color]::FromArgb(255, 62, 108, 184),
                [Drawing.Color]::FromArgb(255, 212, 92, 132)
            )
            try {
                $g.FillRectangle($grad, $rx, $ry, $rw, $rh)
                $stripePen = [Drawing.Pen]::new([Drawing.Color]::FromArgb(90, 255, 255, 255), 8)
                try {
                    $g.SetClip([Drawing.Rectangle]::new($rx, $ry, $rw, $rh))
                    for ($sx = $rx - $rh; $sx -lt ($rx + $rw + $rh); $sx += 28) {
                        $g.DrawLine($stripePen, $sx, $ry + $rh, $sx + $rh, $ry)
                    }
                    $g.ResetClip()
                } finally { $stripePen.Dispose() }
            } finally { $grad.Dispose() }
            $captionOffset = $padY + 8
        }
        $dx = [int]($CenterX - $bmp.Width / 2)
        $dy = [int]($CenterY - $bmp.Height / 2)
        $g.DrawImageUnscaled($bmp, $dx, $dy)
        $sizeText = "$Caption ($($bmp.Width)x$($bmp.Height))"
        $sz = $g.MeasureString($sizeText, $LabelFont)
        $g.DrawString($sizeText, $LabelFont, $TextBrush, ($CenterX - $sz.Width / 2), ($dy + $bmp.Height + $captionOffset))
    } finally {
        $bmp.Dispose()
    }
}

$titleFont = [Drawing.Font]::new('Segoe UI Semibold', 24, [Drawing.GraphicsUnit]::Pixel)
$subFont = [Drawing.Font]::new('Segoe UI', 15, [Drawing.GraphicsUnit]::Pixel)
$labelFont = [Drawing.Font]::new('Segoe UI', 13, [Drawing.GraphicsUnit]::Pixel)
$bgBrush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#14171D'))
$lightText = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#F3F5F8'))
$mutedText = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#9EA7B8'))
$dividerPen = [Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml('#2A303C'), 1)

try {
    # 1. Overview Sheet
    $overview = [Drawing.Bitmap]::new(1440, 1020)
    $g = [Drawing.Graphics]::FromImage($overview)
    try {
        $g.Clear([Drawing.ColorTranslator]::FromHtml('#14171D'))
        $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $g.DrawString('INV Island — Liquid Glass Overview', $titleFont, $lightText, 36, 24)
        $g.DrawString('Windows 11  |  --liquid  |  150% DPI (144)', $subFont, $mutedText, 1080, 30)
        $g.DrawLine($dividerPen, 36, 68, 1404, 68)

        Draw-CardFrame $g 'compact-music' 'Compact Music' 360 155 $labelFont $mutedText $false
        Draw-CardFrame $g 'split-music-focus' 'Split Music + Focus' 1080 155 $labelFont $mutedText $false
        Draw-CardFrame $g 'expanded-music' 'Expanded Media + Focus' 360 390 $labelFont $mutedText $false
        Draw-CardFrame $g 'controls' 'Controls Card' 1080 410 $labelFont $mutedText $false
        Draw-CardFrame $g 'file-shelf' 'File Shelf' 360 725 $labelFont $mutedText $false
        Draw-CardFrame $g 'quick-notes' 'Quick Notes' 1080 715 $labelFont $mutedText $false
        Draw-CardFrame $g 'completion' 'Completion Alert' 720 925 $labelFont $mutedText $false

        $overview.Save((Join-Path $outDir 'liquid-overview.png'), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $g.Dispose()
        $overview.Dispose()
    }

    # 2. Motion Sheet (expand 0..400 ms)
    $stamps = @(0, 30, 60, 90, 120, 150, 180, 220, 260, 320, 400)
    $motion = [Drawing.Bitmap]::new(1920, 1660)
    $g = [Drawing.Graphics]::FromImage($motion)
    try {
        $g.Clear([Drawing.ColorTranslator]::FromHtml('#14171D'))
        $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $g.DrawString('INV Island — Compact to Expanded Transition', $titleFont, $lightText, 40, 24)
        $g.DrawString('Shared-Element Morph  |  0..400 ms  |  150% DPI', $subFont, $mutedText, 1480, 30)
        $g.DrawLine($dividerPen, 40, 68, 1880, 68)

        for ($i = 0; $i -lt $stamps.Count; $i++) {
            $ms = $stamps[$i]
            $col = $i % 3
            $row = [int][Math]::Floor($i / 3)
            $cx = 340 + $col * 620
            $cy = 250 + $row * 380
            $tag = ('expand-{0:D3}' -f $ms)
            Draw-CardFrame $g $tag "t = $ms ms" $cx $cy $labelFont $mutedText $false
        }
        $motion.Save((Join-Path $outDir 'liquid-motion-sheet.png'), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $g.Dispose()
        $motion.Dispose()
    }

    # 3. Split Sheet (split 0..400 ms)
    $split = [Drawing.Bitmap]::new(1680, 820)
    $g = [Drawing.Graphics]::FromImage($split)
    try {
        $g.Clear([Drawing.ColorTranslator]::FromHtml('#14171D'))
        $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $g.DrawString('INV Island — Music + Focus Split Transition', $titleFont, $lightText, 36, 24)
        $g.DrawString('Liquid Surface Separation  |  0..400 ms  |  150% DPI', $subFont, $mutedText, 1210, 30)
        $g.DrawLine($dividerPen, 36, 68, 1644, 68)

        for ($i = 0; $i -lt $stamps.Count; $i++) {
            $ms = $stamps[$i]
            $col = $i % 3
            $row = [int][Math]::Floor($i / 3)
            $cx = 280 + $col * 560
            $cy = 175 + $row * 165
            $tag = ('split-{0:D3}' -f $ms)
            Draw-CardFrame $g $tag "t = $ms ms" $cx $cy $labelFont $mutedText $false
        }
        $split.Save((Join-Path $outDir 'liquid-split-sheet.png'), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $g.Dispose()
        $split.Dispose()
    }

    # 4. Materials & Wallpapers Sheet
    $materials = [Drawing.Bitmap]::new(1440, 910)
    $g = [Drawing.Graphics]::FromImage($materials)
    try {
        $g.Clear([Drawing.ColorTranslator]::FromHtml('#14171D'))
        $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $g.DrawString('INV Island — Liquid Glass Materials & Backdrops', $titleFont, $lightText, 36, 24)
        $g.DrawString('Adaptive Glass vs Opaque Fallback  |  Dark & Light Desktops', $subFont, $mutedText, 950, 30)
        $g.DrawLine($dividerPen, 36, 68, 1404, 68)

        Draw-CardFrame $g 'dark-wallpaper' 'Dark Desktop Backdrop' 370 250 $labelFont $mutedText $false
        Draw-CardFrame $g 'light-wallpaper' 'Light Desktop Backdrop' 1070 250 $labelFont $mutedText $false
        Draw-CardFrame $g 'material-glass' 'Adaptive Glass (Translucent)' 370 650 $labelFont $mutedText $true
        Draw-CardFrame $g 'material-opaque' 'Opaque Fallback (High Contrast)' 1070 650 $labelFont $mutedText $true

        $materials.Save((Join-Path $outDir 'liquid-materials.png'), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $g.Dispose()
        $materials.Dispose()
    }
} finally {
    $dividerPen.Dispose()
    $mutedText.Dispose()
    $lightText.Dispose()
    $bgBrush.Dispose()
    $labelFont.Dispose()
    $subFont.Dispose()
    $titleFont.Dispose()
}
