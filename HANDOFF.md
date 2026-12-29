# INV Island · Experimental Liquid Glass

## Goal and acceptance criteria

Verify the complete dormant → music → hovered player → detached and independently expanded timer → completion merge → dormant journey using the Rust `--liquid` renderer, stable element identities, accurate hits and settled idle frames at 96, 120 and 144 DPI.

## Completed changes

- Verified the experimental Liquid changes against `main` at `2668bc1`.
- Native frame review exposed a one-pixel jump in the stationary player at 120 and 144 DPI. In `src/desktop/liquid/bridge.rs`, `anchor_canvas` now clamps the scene anchor and rounds only the outside edges of the window. Painting, hit testing and UI Automation share the fractional inset. `src/desktop/liquid/journey.rs` checks four screen-space label positions for frames 161–197. `src/desktop/liquid/tests.rs` covers fractional centering and work-area clamping with negative monitor coordinates and extreme offsets.
- Completed the private Windows journey at all three scales. src/desktop/liquid/bridge.rs `sync_from_controller` now waits for the model's 250 ms dwell and keeps the expanded bubble through the 400 ms leave grace. src/desktop/liquid/journey.rs checks timing, button centers against actual hit actions every frame, and media and timer action availability during completion. tools/liquid-journey.py now samples timer opening at frame 267. Regenerated the three sheets and six local MP4s.
- tools/private-m5.py now supports `liquid` via tools/check-liquid.ps1. src/desktop/mod.rs uses the last window-local message position during pending dwell checks only with the profile feature, private test harness, Liquid and profile stdin enabled. The test uses WindowFromPoint, real time and a live UI Automation client on an unswitched desktop. See [results and reproduction commands](docs/evidence/liquid/journey/README.md).
- src/lib.rs `completion_media`, src/desktop/controller.rs `activate_liquid`, src/desktop/liquid/bridge.rs `sync_from_controller`, `hit_test` and `uia_buttons` keep visible media and transferred controls through expiry and dismissal.
- src/desktop/liquid/layout.rs `build_scene`, `build_expanded_music_card`, `build_music_and_focus_split`, `music_completion` handle measured player geometry, contextual controls and independent unpinned timer hover even when the model is expanded.
- src/desktop/liquid/physics.rs `sync`, `reconcile_elements`, `advance`, `update_space_gate` launch the droplet from the timer ring, bind its motion to the surface and stagger text. src/desktop/liquid/sdf.rs `single_interior_span_x` extends the primary fast path. src/desktop/liquid/material.rs `render_backdrop_and_glass` anchors light to the player with an internal edge reflection.
- src/desktop/liquid/tests.rs and src/desktop/liquid/journey.rs add `music_focus_journey`. tools/liquid-journey.py packages raw frames in docs/evidence/liquid/journey/ as liquid-{100,125,150}.png and matching -1x.mp4 and -0.25x.mp4. MP4s are local and ignored by the existing Git rules.

## Checks and actual results

- With .cargo/m0-libs prepended to LIB, `cargo fmt --check`, `git diff --check`, `cargo clippy --all-targets --offline --locked -- -D warnings` and the same with `--features skydive,profile` before `--` passed. `cargo build --release --offline --locked` passed. Git issued CRLF normalization warnings only.
- Before the fix, `music_focus_journey` failed with “DPI 120, frame 178: player moved during split” (elapsed-time top moved from 103 to 102). After the fix all four labels retained the same visible pixel bounds during the split at all three DPIs.
- Three fresh five-minute private desktop runs passed after the canvas change. At 96, 120 and 144 DPI, click-through gap widths were 10, 12 and 15 px. UIA reported 16, 22 and 10 distinct Done rectangles. Application animation frame p95 was 5.306, 7.679 and 10.754 ms. The last two exceed a 144 Hz interval.
- `cargo test --offline --locked` passed 117 with 3 ignored, `--features skydive` 120 with 4 ignored, `--features profile` 117 with 3 ignored. `cargo test --release --offline --locked --bin inv-island desktop::liquid::` passed 40. `tools/preview-liquid.ps1` refreshed all four 150% preview sheets. No interactive desktop tests.
- Reproduce in PowerShell with `$env:LIB = (Join-Path (Get-Location) '.cargo/m0-libs') + ';' + $env:LIB`, `$env:INV_LIQUID_JOURNEY = 'target/liquid-journey'`, `cargo test --offline --locked --release --bin inv-island music_focus_journey -- --nocapture` and `python tools/liquid-journey.py` (Pillow, imageio-ffmpeg).
- Refreshed 552 offscreen release frames per DPI. Median/p95 render ms were 1.589/3.968, 3.166/6.540 and 3.761/9.607. Both speeds decode to identical frames at 60 and 15 fps (9.2 and 36.8 seconds). The first fully transparent gap is at frame 175 for 96 DPI and 174 for 120 and 144 DPI. The masks rejoin at frame 362.
- Reviewed frames 162–180 and 360–380 using Windows OCR, native pixel color maps and uncompressed source comparisons. Refreshed the six local native sheets and added a local [frame viewer](target/liquid-review/index.html) in the ignored target directory. Headless Chromium reproduced all 120 decoded PNGs pixel for pixel at each of 100%, 125% and 150% browser scaling. The review files are local and will be lost on `cargo clean`.
- **Display availability on 28 December 2026.** Read-only Windows queries found one active console session (session 1), one built-in 1920 × 1080 display at 144 Hz and one DWM process in that session. Session 0 was disconnected. No isolated interactive Windows display was accessible. The local viewer and six MP4s were present, but the chat image tool returned a placeholder. The active desktop was untouched and no completed tests were repeated.

## Remaining work and first action

Resume only when a separate interactive Windows display with independent input and DWM presentation is available. Keep the active desktop untouched. Three checks remain at 96, 120 and 144 DPI.

1. **Full-color visual review.** Open `target/liquid-review/index.html` on the isolated display. Step through Timer split and Completion with the arrow keys, or review the existing normal and quarter-speed MP4s in `docs/evidence/liquid/journey/`. Check label stability, separation and the completion merge.
2. **Physical pointer travel.** With `--liquid` running on the isolated display, move the physical pointer from the player across the gap to the detached timer and back. Check hover dwell, leave grace, independent expansion and control targeting.
3. **DWM presentation cadence.** Measure actual presented frame intervals during the same journey. Record the display refresh rate, frame pacing and missed refreshes at each scale. The existing raster, `UpdateLayeredWindow` submission and UI Automation timings cannot establish when frames appeared on screen.

## Constraints and lessons learned

Work solo. Keep the experimental flag, existing changes and privacy protections. Do not capture or interact with the active desktop. Do not repeat completed tests, including the private timer runs and programmatic frame review. The demo uses synthetic artwork and a fake clock to skip the timer wait. Use fixed offscreen monitor bounds for exports. Using the host screen center caused framing drift and FFmpeg input timestamp scaling alone shortened the final frame.
