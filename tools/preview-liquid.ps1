# Rebuild Liquid Glass PNG contact sheets, Before-vs-After comparison, and Monochrome/Light/High-DPI evidence from rendered BGRA frames.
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
    $m0Libs = Join-Path $root '.cargo/m0-libs'
    if (Test-Path -LiteralPath $m0Libs) {
        if ($oldLib) { $env:LIB = $m0Libs + ';' + $oldLib }
        else { $env:LIB = $m0Libs }
    }
    cargo test --locked --offline --bin inv-island desktop::liquid::tests
    if ($LASTEXITCODE -ne 0) { throw 'Liquid rendering tests failed' }
} finally {
    $env:INV_LIQUID_PREVIEW = $previous
    $env:LIB = $oldLib
    Pop-Location
}

function Load-BgraBitmap([string]$Prefix) {
    $escaped = [regex]::Escape($Prefix)
    $pattern = "^$escaped-(\d+)-(\d+)\.bgra$"
    $files = @(Get-ChildItem -LiteralPath $base -Filter '*.bgra' | Where-Object { $_.Name -match $pattern })
    if ($files.Count -ne 1) {
        throw "Expected one BGRA frame matching '$pattern', found $($files.Count)"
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

function Load-CropBitmap([string]$RelativePath, [int]$X, [int]$Y, [int]$Width, [int]$Height) {
    $fullPath = Join-Path $root $RelativePath
    if (!(Test-Path -LiteralPath $fullPath)) {
        throw "Missing pre-redesign evidence image: $fullPath"
    }
    $src = [Drawing.Bitmap]::new($fullPath)
    try {
        $cx = [Math]::Max(0, [Math]::Min($X, $src.Width - 1))
        $cy = [Math]::Max(0, [Math]::Min($Y, $src.Height - 1))
        $cw = [Math]::Max(1, [Math]::Min($Width, $src.Width - $cx))
        $ch = [Math]::Max(1, [Math]::Min($Height, $src.Height - $cy))
        $rect = [Drawing.Rectangle]::new($cx, $cy, $cw, $ch)
        return $src.Clone($rect, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    } finally {
        $src.Dispose()
    }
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

function Draw-StackedGroup([Drawing.Graphics]$g, [System.Drawing.Bitmap[]]$Bitmaps, [string[]]$SubCaptions, [int]$PanelX, [int]$PanelY, [int]$PanelW, [int]$PanelH, [string]$Header, [Drawing.Font]$HdrFont, [Drawing.Font]$CapFont, [Drawing.Brush]$HdrBrush, [Drawing.Brush]$CapBrush, [Drawing.Brush]$CardBg, [Drawing.Pen]$BorderPen) {
    $g.FillRectangle($CardBg, $PanelX, $PanelY, $PanelW, $PanelH)
    $g.DrawRectangle($BorderPen, $PanelX, $PanelY, $PanelW, $PanelH)
    $g.DrawString($Header, $HdrFont, $HdrBrush, ($PanelX + 16), ($PanelY + 12))

    $totalContentH = 0
    for ($i = 0; $i -lt $Bitmaps.Count; $i++) {
        $totalContentH += $Bitmaps[$i].Height
        if ($SubCaptions[$i]) { $totalContentH += 20 }
        if ($i -lt $Bitmaps.Count - 1) { $totalContentH += 14 }
    }
    $curY = [int]($PanelY + 42 + [Math]::Max(0, ($PanelH - 54 - $totalContentH) / 2))
    for ($i = 0; $i -lt $Bitmaps.Count; $i++) {
        $bmp = $Bitmaps[$i]
        $dx = [int]($PanelX + ($PanelW - $bmp.Width) / 2)
        $g.DrawImageUnscaled($bmp, $dx, $curY)
        $curY += $bmp.Height
        if ($SubCaptions[$i]) {
            $cap = "$($SubCaptions[$i]) ($($bmp.Width)x$($bmp.Height))"
            $sz = $g.MeasureString($cap, $CapFont)
            $g.DrawString($cap, $CapFont, $CapBrush, ($PanelX + $PanelW / 2 - $sz.Width / 2), ($curY + 3))
            $curY += 20
        }
        $curY += 14
    }
}

$titleFont = [Drawing.Font]::new('Segoe UI Semibold', 24, [Drawing.GraphicsUnit]::Pixel)
$sectionFont = [Drawing.Font]::new('Segoe UI Semibold', 17, [Drawing.GraphicsUnit]::Pixel)
$subFont = [Drawing.Font]::new('Segoe UI', 15, [Drawing.GraphicsUnit]::Pixel)
$labelFont = [Drawing.Font]::new('Segoe UI', 13, [Drawing.GraphicsUnit]::Pixel)
$bgBrush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#14171D'))
$cardSlotBrush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#1B202A'))
$monoSlotBrush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#212733'))
$lightText = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#F3F5F8'))
$accentText = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#93E8C9'))
$warnText = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#F5B895'))
$mutedText = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#9EA7B8'))
$dividerPen = [Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml('#2A303C'), 1)

try {
    # 1. Overview Sheet
    $overview = [Drawing.Bitmap]::new(1440, 1120)
    $g = [Drawing.Graphics]::FromImage($overview)
    try {
        $g.Clear([Drawing.ColorTranslator]::FromHtml('#14171D'))
        $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
        $g.DrawString('INV Island — Liquid Glass Overview', $titleFont, $lightText, 36, 24)
        $g.DrawString('Windows 11  |  --liquid  |  150% DPI (144)', $subFont, $mutedText, 1080, 30)
        $g.DrawLine($dividerPen, 36, 68, 1404, 68)

        Draw-CardFrame $g 'compact-music' 'Compact Music' 360 155 $labelFont $mutedText $false
        Draw-CardFrame $g 'split-music-focus' 'Split Music + Focus' 1080 155 $labelFont $mutedText $false
        Draw-CardFrame $g 'expanded-music' 'Expanded Media + Focus' 360 415 $labelFont $mutedText $false
        Draw-CardFrame $g 'controls' 'Controls Card' 1080 435 $labelFont $mutedText $false
        Draw-CardFrame $g 'file-shelf' 'File Shelf' 360 770 $labelFont $mutedText $false
        Draw-CardFrame $g 'quick-notes' 'Quick Notes' 1080 765 $labelFont $mutedText $false
        Draw-CardFrame $g 'completion' 'Completion Alert' 720 1005 $labelFont $mutedText $false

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

    # 5. Paired Before-vs-After Visual Comparison Sheet
    $pairs = @(
        @{
            Title = '1. Morph Choreography (60 - 120 ms): Dual-Panel Duplication & Clipping vs. Zero-Duplication Morph'
            LeftHeader = 'BEFORE · p2-2-motion.png (60 / 90 / 120 ms @ 150%)'
            RightHeader = 'AFTER · --liquid expand morph (60 / 90 / 120 ms @ 150%)'
            LeftBmps = @(
                (Load-CropBitmap 'docs/evidence/phase2/p2-2-motion.png' 1010 134 392 102),
                (Load-CropBitmap 'docs/evidence/phase2/p2-2-motion.png' 980 396 450 144),
                (Load-CropBitmap 'docs/evidence/phase2/p2-2-motion.png' 952 726 506 182)
            )
            LeftCaps = @('60 ms: stale compact box', '90 ms: duplicated title & buttons', '120 ms: Focus timer clipped at bottom')
            RightBmps = @(
                (Load-BgraBitmap 'expand-060'),
                (Load-BgraBitmap 'expand-090'),
                (Load-BgraBitmap 'expand-120')
            )
            RightCaps = @('t = 60 ms: single-pass shell lead', 't = 90 ms: clean title & artist reveal', 't = 120 ms: zero duplication, space-gated')
        },
        @{
            Title = '2. Compact, Split & Expanded Player: Static Matte Boxes vs. Optical Liquid Glass'
            LeftHeader = 'BEFORE · rc3-preview.png (Obsidian Compact & Expanded)'
            RightHeader = 'AFTER · --liquid (Split Music+Focus & Expanded Media)'
            LeftBmps = @(
                (Load-CropBitmap 'docs/evidence/rc3/rc3-preview.png' 36 168 568 64),
                (Load-CropBitmap 'docs/evidence/rc3/rc3-preview.png' 36 252 568 226)
            )
            LeftCaps = @('RC3 Dormant & Merged Pill', 'RC3 Expanded Media + Focus')
            RightBmps = @(
                (Load-BgraBitmap 'split-music-focus'),
                (Load-BgraBitmap 'expanded-music')
            )
            RightCaps = @('Split dual-bubble + 10 DIP transparent gap', 'Expanded media + timeline + icon dock')
        },
        @{
            Title = '3. Controls & Navigation Chrome: Permanent 44-DIP Footer Bar vs. Aligned Controls & Icon Dock'
            LeftHeader = 'BEFORE · p2-4-cards.png (Permanent Text-Pill Footer)'
            RightHeader = 'AFTER · --liquid Controls (Honest Live Meters + Icon Dock)'
            LeftBmps = @(
                (Load-CropBitmap 'docs/evidence/phase2/p2-4-cards.png' 28 382 566 290)
            )
            LeftCaps = @('Permanent Activity | Controls | Hide 10 min bar')
            RightBmps = @(
                (Load-BgraBitmap 'controls')
            )
            RightCaps = @('Aligned Volume/Brightness, device pills, Mixer & Bluetooth')
        },
        @{
            Title = '4. Workspace Shelf & Notes: Permanent Action Bars vs. Uncluttered Surface + On-Demand Context Drawer'
            LeftHeader = 'BEFORE · p2-4-workspace-cards.png (Shelf 4/8 & Quick Note)'
            RightHeader = 'AFTER · --liquid (File Shelf & Notes with Open ... Drawer)'
            LeftBmps = @(
                (Load-CropBitmap 'docs/evidence/phase2/p2-4-workspace-cards.png' 36 435 568 228),
                (Load-CropBitmap 'docs/evidence/phase2/p2-4-workspace-cards.png' 36 675 568 274)
            )
            LeftCaps = @('Permanent 5-pill footer below Shelf', 'Permanent Paste/Copy/Clear + 5-pill footer')
            RightBmps = @(
                (Load-BgraBitmap 'file-shelf'),
                (Load-BgraBitmap 'micro-context-drawer')
            )
            RightCaps = @('Clean 2-column Shelf chips', 'Notes + on-demand Paste/Copy/Clear/Hide drawer')
        },
        @{
            Title = '5. Completion & Adaptive Backdrops: Static Matte vs. Music Completion & Dark/Light Refraction'
            LeftHeader = 'BEFORE · rc3-preview.png (Completion & Monochrome Matte)'
            RightHeader = 'AFTER · --liquid (Music+Completion & Dark/Light Adaptive Glass)'
            LeftBmps = @(
                (Load-CropBitmap 'docs/evidence/rc3/rc3-preview.png' 36 741 566 76),
                (Load-CropBitmap 'docs/evidence/rc3/rc3-preview.png' 676 252 568 226)
            )
            LeftCaps = @('RC3 Completion Alert + Mark', 'RC3 Monochrome on static #EEF0F3')
            RightBmps = @(
                (Load-BgraBitmap 'music-completion'),
                (Load-BgraBitmap 'light-wallpaper')
            )
            RightCaps = @('Music + Completion Alert (Accent Done + Night Signal)', 'Light desktop crisp rim + shadow separation')
        }
    )

    try {
        $bvaW = 1620
        $colW = 750
        $leftX = 40
        $rightX = 830
        $rowHeights = @()
        $totalH = 110
        foreach ($pair in $pairs) {
            $lh = 60
            for ($i = 0; $i -lt $pair.LeftBmps.Count; $i++) {
                $lh += $pair.LeftBmps[$i].Height + 34
            }
            $rh = 60
            for ($i = 0; $i -lt $pair.RightBmps.Count; $i++) {
                $rh += $pair.RightBmps[$i].Height + 34
            }
            $slotH = [Math]::Max($lh, $rh)
            $rowHeights += $slotH
            $totalH += 36 + $slotH + 26
        }

        $bva = [Drawing.Bitmap]::new($bvaW, $totalH)
        $g = [Drawing.Graphics]::FromImage($bva)
        try {
            $g.Clear([Drawing.ColorTranslator]::FromHtml('#14171D'))
            $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
            $g.DrawString('INV Island — Before (0.1 / --cards) vs. After (--liquid)', $titleFont, $lightText, 40, 24)
            $g.DrawString('Paired Native Evidence  |  150% DPI (144)', $subFont, $mutedText, 1270, 30)
            $g.DrawLine($dividerPen, 40, 68, ($bvaW - 40), 68)

            $curY = 92
            for ($pIdx = 0; $pIdx -lt $pairs.Count; $pIdx++) {
                $pair = $pairs[$pIdx]
                $slotH = $rowHeights[$pIdx]
                $g.DrawString($pair.Title, $sectionFont, $lightText, 40, $curY)
                $panelY = $curY + 32
                Draw-StackedGroup $g $pair.LeftBmps $pair.LeftCaps $leftX $panelY $colW $slotH $pair.LeftHeader $subFont $labelFont $warnText $mutedText $cardSlotBrush $dividerPen
                Draw-StackedGroup $g $pair.RightBmps $pair.RightCaps $rightX $panelY $colW $slotH $pair.RightHeader $subFont $labelFont $accentText $mutedText $cardSlotBrush $dividerPen
                $curY = $panelY + $slotH + 26
            }
            $bva.Save((Join-Path $outDir 'before-vs-after.png'), [Drawing.Imaging.ImageFormat]::Png)
        } finally {
            $g.Dispose()
            $bva.Dispose()
        }
    } finally {
        foreach ($pair in $pairs) {
            foreach ($b in $pair.LeftBmps) { if ($b) { $b.Dispose() } }
            foreach ($b in $pair.RightBmps) { if ($b) { $b.Dispose() } }
        }
    }

    # 6. Monochrome Opaque 8-State + Light Desktop 8-State + Micro-States + 175%/200% DPI Sheet
    $monoTags = @(
        @('mono-1-dormant', '1. Dormant'),
        @('mono-2-compact-music', '2. Compact Music'),
        @('mono-4-split-music-focus', '3. Split Music + Focus'),
        @('mono-3-expanded-music', '4. Expanded Media + Focus'),
        @('mono-5-controls', '5. Controls Card'),
        @('mono-6-shelf', '6. File Shelf'),
        @('mono-7-notes', '7. Quick Notes'),
        @('mono-8-completion', '8. Completion Alert')
    )
    $lightTags = @(
        @('light-1-dormant', '1. Dormant'),
        @('light-2-compact-music', '2. Compact Music'),
        @('light-4-split-music-focus', '3. Split Music + Focus'),
        @('light-3-expanded-music', '4. Expanded Media + Focus'),
        @('light-5-controls', '5. Controls Card'),
        @('light-6-shelf', '6. File Shelf'),
        @('light-7-notes', '7. Quick Notes'),
        @('light-8-completion', '8. Completion Alert')
    )
    $microTags = @(
        @('micro-context-drawer', 'Open ... Context Drawer'),
        @('micro-shelf-drop', 'Shelf Drag-Receptive Glow'),
        @('micro-hover-focus', 'Hover Hot + 2 DIP Focus Ring'),
        @('micro-hud-volume', 'Transient Volume HUD')
    )

    $monoBmps = @()
    $lightBmps = @()
    $microBmps = @()
    $dpi175 = $null
    $dpi200 = $null
    try {
        foreach ($entry in $monoTags) { $monoBmps += Load-BgraBitmap $entry[0] }
        foreach ($entry in $lightTags) { $lightBmps += Load-BgraBitmap $entry[0] }
        foreach ($entry in $microTags) { $microBmps += Load-BgraBitmap $entry[0] }
        $dpi175 = Load-BgraBitmap 'preview-175'
        $dpi200 = Load-BgraBitmap 'preview-200'

        $mlW = 1840
        $colW = 860
        $col1X = 40
        $col2X = 940

        $stateRowHs = @()
        $statesTotalH = 0
        for ($i = 0; $i -lt 8; $i++) {
            $rh = [Math]::Max($monoBmps[$i].Height, $lightBmps[$i].Height) + 52
            $stateRowHs += $rh
            $statesTotalH += $rh + 12
        }
        $microRow0H = [Math]::Max($microBmps[0].Height, $microBmps[1].Height) + 54
        $microRow1H = [Math]::Max($microBmps[2].Height, $microBmps[3].Height) + 54
        $dpiRowH = [Math]::Max($dpi175.Height, $dpi200.Height) + 58

        $mlH = 128 + $statesTotalH + 56 + $microRow0H + 14 + $microRow1H + 56 + $dpiRowH + 40
        $ml = [Drawing.Bitmap]::new($mlW, $mlH)
        $g = [Drawing.Graphics]::FromImage($ml)
        try {
            $g.Clear([Drawing.ColorTranslator]::FromHtml('#14171D'))
            $g.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAliasGridFit
            $g.DrawString('INV Island — Monochrome Opaque, Light Backdrop, Micro-States & High DPI', $titleFont, $lightText, 40, 24)
            $g.DrawString('8-State Verification  |  150% / 175% / 200% DPI', $subFont, $mutedText, 1440, 30)
            $g.DrawLine($dividerPen, 40, 68, ($mlW - 40), 68)

            $g.DrawString('Monochrome High-Contrast Opaque Fallback (150% DPI)', $sectionFont, $accentText, $col1X, 86)
            $g.DrawString('Adaptive Glass on Light Desktop Backdrop (150% DPI)', $sectionFont, $accentText, $col2X, 86)

            $curY = 120
            for ($i = 0; $i -lt 8; $i++) {
                $rh = $stateRowHs[$i]
                $mb = $monoBmps[$i]
                $lb = $lightBmps[$i]

                $g.FillRectangle($monoSlotBrush, $col1X, $curY, $colW, $rh)
                $g.DrawRectangle($dividerPen, $col1X, $curY, $colW, $rh)
                $mx = [int]($col1X + ($colW - $mb.Width) / 2)
                $my = [int]($curY + 12)
                $g.DrawImageUnscaled($mb, $mx, $my)
                $mCap = "$($monoTags[$i][1]) ($($mb.Width)x$($mb.Height))"
                $msz = $g.MeasureString($mCap, $labelFont)
                $g.DrawString($mCap, $labelFont, $mutedText, ($col1X + $colW / 2 - $msz.Width / 2), ($my + $mb.Height + 6))

                $g.FillRectangle($cardSlotBrush, $col2X, $curY, $colW, $rh)
                $g.DrawRectangle($dividerPen, $col2X, $curY, $colW, $rh)
                $lx = [int]($col2X + ($colW - $lb.Width) / 2)
                $ly = [int]($curY + 12)
                $g.DrawImageUnscaled($lb, $lx, $ly)
                $lCap = "$($lightTags[$i][1]) ($($lb.Width)x$($lb.Height))"
                $lsz = $g.MeasureString($lCap, $labelFont)
                $g.DrawString($lCap, $labelFont, $mutedText, ($col2X + $colW / 2 - $lsz.Width / 2), ($ly + $lb.Height + 6))

                $curY += $rh + 12
            }

            $curY += 14
            $g.DrawString('Interactive Micro-States (Context Drawer, Drag-Receptive Glow, Hover + Focus Ring, Volume HUD · 150% DPI)', $sectionFont, $lightText, 40, $curY)
            $curY += 34

            $microRows = @(
                @(@(0, 1), $microRow0H),
                @(@(2, 3), $microRow1H)
            )
            foreach ($rowSpec in $microRows) {
                $idxs = $rowSpec[0]
                $rh = $rowSpec[1]
                for ($c = 0; $c -lt 2; $c++) {
                    $mi = $idxs[$c]
                    $bx = if ($c -eq 0) { $col1X } else { $col2X }
                    $bmp = $microBmps[$mi]
                    $g.FillRectangle($cardSlotBrush, $bx, $curY, $colW, $rh)
                    $g.DrawRectangle($dividerPen, $bx, $curY, $colW, $rh)
                    $dx = [int]($bx + ($colW - $bmp.Width) / 2)
                    $dy = [int]($curY + 12)
                    $g.DrawImageUnscaled($bmp, $dx, $dy)
                    $cap = "$($microTags[$mi][1]) ($($bmp.Width)x$($bmp.Height))"
                    $sz = $g.MeasureString($cap, $labelFont)
                    $g.DrawString($cap, $labelFont, $mutedText, ($bx + $colW / 2 - $sz.Width / 2), ($dy + $bmp.Height + 6))
                }
                $curY += $rh + 14
            }

            $curY += 14
            $g.DrawString('High-DPI Scaling Proof: 175% (168 DPI) vs. 200% (192 DPI) at Native 1:1 Device Pixels', $sectionFont, $lightText, 40, $curY)
            $curY += 34
            $dpiConfigs = @(
                @($dpi175, '175% DPI (168)', $col1X, 820),
                @($dpi200, '200% DPI (192)', 900, 900)
            )
            foreach ($dc in $dpiConfigs) {
                $bmp = $dc[0]
                $label = $dc[1]
                $bx = $dc[2]
                $bw = $dc[3]
                $g.FillRectangle($cardSlotBrush, $bx, $curY, $bw, $dpiRowH)
                $g.DrawRectangle($dividerPen, $bx, $curY, $bw, $dpiRowH)
                $dx = [int]($bx + ($bw - $bmp.Width) / 2)
                $dy = [int]($curY + 12)
                $g.DrawImageUnscaled($bmp, $dx, $dy)
                $cap = "$label ($($bmp.Width)x$($bmp.Height))"
                $sz = $g.MeasureString($cap, $labelFont)
                $g.DrawString($cap, $labelFont, $mutedText, ($bx + $bw / 2 - $sz.Width / 2), ($dy + $bmp.Height + 6))
            }

            $ml.Save((Join-Path $outDir 'liquid-monochrome-light.png'), [Drawing.Imaging.ImageFormat]::Png)
        } finally {
            $g.Dispose()
            $ml.Dispose()
        }
    } finally {
        foreach ($b in $monoBmps) { if ($b) { $b.Dispose() } }
        foreach ($b in $lightBmps) { if ($b) { $b.Dispose() } }
        foreach ($b in $microBmps) { if ($b) { $b.Dispose() } }
        if ($dpi175) { $dpi175.Dispose() }
        if ($dpi200) { $dpi200.Dispose() }
    }
} finally {
    $dividerPen.Dispose()
    $mutedText.Dispose()
    $warnText.Dispose()
    $accentText.Dispose()
    $lightText.Dispose()
    $monoSlotBrush.Dispose()
    $cardSlotBrush.Dispose()
    $bgBrush.Dispose()
    $labelFont.Dispose()
    $subFont.Dispose()
    $sectionFont.Dispose()
    $titleFont.Dispose()
}
