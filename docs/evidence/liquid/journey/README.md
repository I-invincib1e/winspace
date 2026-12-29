# Liquid Glass private desktop verification

Ran the optimized Windows binary with `--liquid`, synthetic media and a real five-minute focus timer on a fresh, unswitched desktop for each scale. The test changes the app's rendering DPI through the profile driver. It leaves Windows display settings and the physical pointer alone.

## Results

All runs passed. In the table, frame time includes the application work to advance, draw, submit and publish UI Automation (UIA) controls. Submission time measures the call to `UpdateLayeredWindow`. Times are milliseconds for animation frames only.

| DPI | Gap in px | UIA samples during merge | Distinct Done rectangles | Frames | Frame p50 / p95 | Raster p95 | Submit p95 | UIA p95 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 96 | 10 | 46 | 16 | 1,066 | 2.839 / 5.306 | 4.532 | 0.590 | 0.016 |
| 120 | 12 | 45 | 22 | 929 | 4.169 / 7.679 | 6.790 | 0.689 | 0.018 |
| 144 | 15 | 33 | 10 | 799 | 4.252 / 10.754 | 9.287 | 0.826 | 0.021 |

The test scans the window at the bubble midline with `WindowFromPoint`, then sends window-local mouse messages to the verified test process. It checks dwell, travel through the gap, independent timer expansion, leave and re-entry, pause, resume, expiry, the completion announcement, moving UIA bounds and Done. The last frame must settle in the dormant view after removing the track. All three runs used the updated canvas positioning.

These are single-run application timings. An unswitched desktop cannot establish physical pointer behavior or DWM presentation cadence. The 120 and 144 DPI p95 values exceed a 144 Hz frame interval of 6.94 ms. All three p95 values fit a 60 Hz interval of 16.67 ms.

## Reproduce in Windows PowerShell

Run from the project root. Each run takes about five minutes. No external player or pywin32 installation is needed. Keep the runs sequential because the private test instance uses a shared mutex.

```powershell
$env:LIB = (Join-Path (Get-Location) '.cargo/m0-libs') + ';' + $env:LIB
cargo build --offline --locked --release --features profile
if ($LASTEXITCODE) { throw 'Build failed' }
foreach ($dpi in 96,120,144) {
    $log = "target/liquid-$dpi-$([guid]::NewGuid()).log"
    python -B tools/private-m5.py $log liquid target/release/inv-island.exe -Dpi $dpi
    $status = $LASTEXITCODE
    Get-Content -LiteralPath $log
    if ($status) { throw "Liquid check failed at $dpi DPI" }
}
cargo build --offline --locked --release
```

## Offscreen recordings

The [100%](liquid-100.png), [125%](liquid-125.png) and [150%](liquid-150.png) sheets show the shorter title, artwork and 25-minute synthetic clock used by `music_focus_journey`. That test checks every UIA button center against the animated hit target on each of 552 frames per DPI. It skips the long countdown. The window test uses a different synthetic track and exercises pause and resume in real time.

### Native frame review

The first recordings showed a one-pixel vertical jump in the player text as the timer detached. At 120 DPI the elapsed-time label moved from screen row 103 to 102 on frame 178. At 144 DPI the title and artist also shifted. The changing outline of the two bubbles affected how the renderer rounded the position of the whole scene.

[`anchor_canvas`](../../../../src/desktop/liquid/bridge.rs) now keeps the scene anchored and rounds the outer window edges outwards. The [journey test](../../../../src/desktop/liquid/journey.rs) checks the title, artist and both timeline labels against their positions before the split. Their visible pixel bounds also stayed fixed in the new uncompressed frames 161–197 at all three scales.

| DPI | First frame with a fully transparent gap | First rejoined frame | Largest frame mean absolute RGB error (0–255) |
| ---: | ---: | ---: | ---: |
| 96 | 175 | 362 | 1.735 |
| 120 | 174 | 362 | 1.725 |
| 144 | 174 | 362 | 1.705 |

Frame numbers start at zero. At 96 DPI, the narrowest column of the bridge still had five pixels with alpha 3/255 on frame 174. The following frame had eight fully transparent columns. The settled gap in the window test is measured separately.

Both local MP4 speeds decoded to identical RGB frames at each scale. The error measurements compare decoded frames 162–180 and 360–380 inclusive with the uncompressed source. A local headless Chromium viewer displayed all 120 selected frames at one device pixel per source pixel. Its output matched the decoded PNGs at browser scale factors of 1, 1.25 and 1.5. Windows OCR and color maps helped check the moving labels and icons. Direct full-color visual sign-off remains open.

### Rebuild the recordings

To rebuild the evidence, install Pillow and imageio-ffmpeg in the Python environment, then run these commands. The repository ignores local MP4s.

```powershell
$env:INV_LIQUID_JOURNEY = 'target/liquid-journey'
cargo test --offline --locked --release --bin inv-island music_focus_journey -- --nocapture
if ($LASTEXITCODE) { throw 'Journey failed' }
python -B tools/liquid-journey.py
```
