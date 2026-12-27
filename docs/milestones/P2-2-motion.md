# Phase 2 motion and backdrop rendering

**27–28 December 2026 · Windows 11 x64 · Experimental builds only**

## Backdrop comparison

The [paired trials](../evidence/phase2/p2-3-paired.json) ran A (`b49d1fc`), B (`d4ba0da`), B and A in fresh processes without concurrent builds. Each pass used 30 cycles at 125%, 15 each at 100% and 150%, then 30 instant Monochrome cycles at 125%. The table pairs the first two runs and reverses the final two for comparison. The numbers in each cell are separate run medians or percentiles.

| Skin and scale | A backdrop (µs) | B backdrop (µs) | Reduction | A submission p95 (ms) | B submission p95 (ms) |
|---|---:|---:|---:|---:|---:|
| Obsidian 100% | 1,194 / 1,138 | 724 / 745 | 39.4% / 34.5% | 8.523 / 8.601 | 8.626 / 9.049 |
| Obsidian 125% | 1,622.5 / 1,622.5 | 1,268.5 / 1,157 | 21.8% / 28.7% | 8.738 / 9.062 | 9.018 / 9.034 |
| Obsidian 150% | 2,257 / 2,561 | 1,555 / 1,538 | 31.1% / 39.9% | 12.136 / 13.764 | 11.145 / 11.498 |
| Monochrome 125% | 1,340 / 1,519.5 | 9 / 9 | 99.3% / 99.4% | Instant | Instant |

Keep the scanline change. It reduced median time spent drawing the expanded backdrop in every pair. Submission p95 improved consistently at 150%, varied little at 125% and rose slightly at 100%. Across the paired animated trials, A had five intervals over 33 ms and B had six. Further work should investigate occasional stalls and the cost of drawing artwork and controls.

## Motion and resource checks

The [full optimized run](../evidence/phase2/p2-3-full.json) met the **16.7 ms p95 submission target** in each workload below. Timing varied, including long individual stalls. The [pre-optimization run](../evidence/phase2/p2-2-motion.json) overlapped other build work and its 30-cycle p95 reached 23.419 ms with 22 intervals over 33 ms. Use the paired comparison above to evaluate the renderer change.

| Optimized workload | Intervals | Median (ms) | p95 (ms) | Max (ms) | Over 16.7 ms | Over 33 ms |
|---|---:|---:|---:|---:|---:|---:|
| Idle, 30 cycles at 125% | 1,558 | 6.975 | 7.945 | 31.722 | 1 | 0 |
| Music + focus + cover, 30 cycles at 125% | 1,566 | 6.947 | 8.812 | 12.702 | 0 | 0 |
| Same scene, 100 cycles at 125% | 5,228 | 6.959 | 8.498 | 17.766 | 1 | 0 |
| DPI sweep, 15 cycles at 100% | 720 | 7.027 | 11.494 | 49.703 | 12 | 2 |
| DPI sweep, 15 cycles at 125% | 661 | 7.230 | 14.979 | 99.169 | 21 | 5 |
| DPI sweep, 15 cycles at 150% | 680 | 7.136 | 14.039 | 29.969 | 8 | 0 |
| Track changes during resize, 10 cycles | 455 | 7.032 | 14.950 | 117.461 | 14 | 4 |

All 30 reversals occurred during motion. The 22, 90 and 155 ms reversal trials recorded 7.604, 8.334 and 8.110 ms p95 respectively, with no interval over 16.7 ms. A [shorter run of the same binary](../evidence/phase2/p2-3-scanlines.json) recorded 8.714 ms and 9.065 ms p95 across 30 and 100 cycles respectively, including a 77.819 ms interval.

Median startup was **25.84 ms** across five launches. After a 60 s warmup, the first 300 s idle window recorded five submissions, one in the first minute, and no measurable CPU time. The second 300 s window after the workloads matched it. Private memory peaked at 1.352 and 1.457 MiB during those windows. Sampled private memory during the 100-cycle run went from 1.586 to 1.535 MiB and all 12 resting samples recorded one GDI handle.

**Follow-up.** The 125% DPI sweep recorded an 87.710 ms text phase maximum. The track-change run recorded a 117.461 ms interval while its longest measured render took 31.363 ms. The report aggregates phases separately. Capture per-frame timestamps and scheduling delays before assigning a cause to either stall.

## Verification

- The default build passed 56 tests with three ignored. All features passed 59 tests with four ignored. Formatting, Clippy with warnings denied and the offline release build passed.
- The [private desktop UI Automation runs](../evidence/phase2/p2-3-uia.log) passed ten cycles each for Obsidian and Monochrome on the default release build. Each cycle checked timer invocation, retired actions, control containment, stale movement and collapse. The isolated desktop has no Explorer tray.
- These runs leave the portable RC3 build and its [outstanding acceptance checks](../RC3-acceptance.md) unchanged.

## What changed

The island now resizes from its current size and opacity weights. Reversals constrain velocity to prevent overshoot. The one-shot timer follows absolute deadlines at the primary display's refresh rate and skips missed slots. Reduced motion still commits the target immediately.

The [native frames](../evidence/phase2/p2-2-motion.png) show the same 180 ms transition at 100%, 125% and 150%. The compact player follows the lower edge during expansion so its title clears the expanded title. The outgoing controls cannot dispatch actions. A second click on the body can reverse the resize. Once the incoming layer dominates, pointer input and UI Automation use the same clipped rectangles.

The first P2.3 change targets the backdrop. Solid skins fill the interior once and mirror antialiased corners. Glass uses full coverage outside the rim and corner regions, preserving the existing tint, grain and edge shading. The before and after renders matched byte for byte across **169 BGRA files (8,216,213 pixels)**, including 57 motion frames. An additional regression test compares the fast paths to per-pixel shading for light, dark and colored solid skins, odd sizes and fractional radii.

## Measurement method

Both release builds used the same Ryzen 5 5500H, balanced power plan and 1920 × 1080 primary display at 144 Hz and 125% scaling. The test runner created an unswitched Windows desktop with temporary settings, synthetic tracks and synthetic artwork. The DPI sweep changed the app's render scale only. Intervals measure successful layered-window submissions. Compositor timing, physical display scaling and real pointer use remain separate checks.

The [P2.1 baseline](P2-1-profile.md) measured 16.860 ms p95 over 30 media + focus + cover cycles at 125%. Its separate DPI sweep followed a track change without a cover. The updated runner restores the cover, verifies the scale and artwork on each run, and waits for the profiling record after the final frame. Use the new paired runs for cross-scale comparisons.

## Reproduce

Save the two release builds under separate paths. Build A uses `b49d1fc` and build B uses `d4ba0da`. Use the current tools for both. Run one command at a time from the repository root with no other test instance running. The private runner creates a new log and refuses to overwrite an existing one.

```powershell
cargo build --release --locked --offline --features profile
# Save each revision's target/release/inv-island.exe as target/a.exe or target/b.exe.
python -B tools/private-m5.py target/comparison.log profile target/a.exe target/comparison.json --compare-exe target/b.exe
python -B tools/profile-p2.py target/comparison.json --summarize
python -B tools/private-m5.py target/profile.log profile target/b.exe target/profile.json
```

The default profile includes the full idle windows. Add `--warmup-seconds 5 --idle-seconds 30` for the shorter run. To regenerate the raw offscreen frames, set `INV_UI_PREVIEW` to an existing empty folder for each build and run `cargo test --offline --locked --bin inv-island desktop::paint`. The filenames include width and height in pixels. The motion series samples every 10 ms.

For the non-instrumented accessibility check, run the following commands sequentially.

```powershell
cargo build --release --locked --offline
python -B tools/private-m5.py target/obsidian.log access target/release/inv-island.exe 10 Obsidian
python -B tools/private-m5.py target/monochrome.log access target/release/inv-island.exe 10 Monochrome
```
