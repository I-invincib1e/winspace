# Phase 2 rendering and scheduling optimization (P2.3)

**28 December 2026 · Windows 11 x64 · Experimental builds only**

This milestone records the paired CPU text-mask cache benchmark and the completed stall, artwork, control, and frame-anchoring fixes on top of the [backdrop scanline pass](P2-2-motion.md). Live paired benchmarking stopped after the text pass per owner request ("no more live animations" on the active desktop); artwork, control/symbol, and frame-anchoring changes are verified by headless bit-for-bit pixel parity and unit tests.

## Stall diagnosis

Inspecting [the baseline full profile](../evidence/phase2/p2-3-full.json) alongside per-frame `profile` + `frame` stderr captures on `ba06667` isolated three distinct causes behind the `117.461 ms` (`track_during_resize`) and `99.169 ms` (`125%` DPI sweep) tail intervals:

1. **Joined expand/collapse span in `track_during_resize`.** `run_track_mid_resize` in [profile-p2.py](../../tools/profile-p2.py) slices expand and collapse into a single trace rather than separate traces. Feeding `interval_stats` a synthetic expand+100 ms idle+collapse trace reproduces `max_ms = 100.0`, explaining how `p2-3-full.json` showed a `117.461 ms` motion interval when `total_us.max` was only `31.363 ms`.
2. **GDI `CreateFontW` and `UpdateLayeredWindow` blocking spikes.** Even when median `text_us` was ~`1.1 ms`, live runs hit `14.176 ms` `text_us` (`87.710 ms` in `p2-3-full.json`) during per-frame `CreateFontW`/`DeleteObject` churn, and `28–36 ms` `submit_us` (`UpdateLayeredWindow`) / `21.6 ms` `surf_us` (`CreateDIBSection`) OS spikes.
3. **First-frame collapse interval jump (`12.0–14.3 ms`).** On `ba06667`, `message_loop` in [mod.rs](../../src/desktop/mod.rs) set `next_frame = now + period` *after* the synchronous `Update` click had already spent ~`4–5.6 ms` rendering Frame 0, pushing Frame 1's submission `frame0_render + 6.944 ms + timer_jitter` later.

## Text and font mask caching (paired comparison)

[paint.rs](../../src/desktop/paint.rs) now caches 8-bit CPU alpha text masks (`TextMaskCache`, capped at 32 entries, cleared on DPI changes, hide, lock, suspend, and exit), uses a stack `[u16; 128]` UTF-16 buffer, and batches any cache misses onto a single tight scratch DIB with deduplicated `FontBatch` handles released before return (`gdi_post = 1`). Skipping per-frame full-size `mask_dc`/`mask_bitmap` creation eliminates ~35% of `surf_us` overhead on cache hits. [raster.rs](../../src/desktop/paint/raster.rs) reads `u8` mask slices directly in `Raster::ink`.

The [paired text trials](../evidence/phase2/p2-3-text-paired.json) ran on the same Ryzen 5 5500H / 1920 × 1080 @ 144 Hz / 125% Balanced host in **A, B, B, A** order (`A` = text cache, `B` = `ba06667`), 15 cycles each at 100%/150% DPI, 30 cycles at 125% DPI, and 30 instant Monochrome cycles:

| Skin and scale | B text (µs) | A text (µs) | B max text (µs) | A max text (µs) | B total (µs) | A total (µs) | B p95 (ms) | A p95 (ms) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Obsidian 100% | 1,229 / 1,090 | 3 / 3 | 13,351 / 35,155 | 1,951 / 1,682 | 4,172.5 / 3,848 | 2,679 / 2,495 | 10.697 / 9.107 | 8.214 / 8.411 |
| Obsidian 125% | 1,098.5 / 1,103.5 | 4.0 / 4.0 | 15,581 / 24,255 | 1,320 / 1,185 | 5,050.0 / 5,107.5 | 4,015.0 / 3,939.0 | 9.291 / 12.421 | 9.136 / 8.813 |
| Obsidian 150% | 1,147 / 777 | 3 / 3.5 | 2,480 / 1,965 | 1,350 / 2,193 | 6,278 / 4,723 | 5,396 / 5,284.0 | 13.859 / 12.399 | 8.893 / 8.806 |
| Monochrome 125% | 944.0 / 838.5 | 3.0 / 2.0 | 1,333 / 1,047 | 1,246 / 937 | 3,240.5 / 2,836.5 | 2,833.5 / 2,008.5 | Instant | Instant |

- `txt_alloc` dropped from `14.0` (`9.5` Monochrome) to **`0.0`** median.
- Expanded `surf_us` median dropped from `187–238 µs` to **`123–166 µs`** on hit frames because the text DIB is omitted when cached.
- Remaining `16.7 ms` / `33 ms` motion tails in `A` coincided with DWM `submit_us` (`16.7–22.9 ms`) and `surf_us` (`2.7–4.1 ms`) spikes on `UpdateLayeredWindow` / `CreateDIBSection`.
- `cached_text_masks_match_uncached_gdi_across_views_and_motion` in [paint/tests.rs](../../src/desktop/paint/tests.rs) asserts byte-for-byte equality against uncached GDI `DrawTextW` across compact, expanded, focus-only, alert completion, both skins, all four DPIs (`96`, `120`, `144`, `192`), and mid-crossfade animation frames.

## Remaining P2.3 code changes (headless verified)

1. **Artwork & cover-tone caching (`shapes_us` + `Ambient`).** [raster.rs](../../src/desktop/paint/raster.rs) caches `cover_tones` (cap 4) and pre-laminated `Cover` / `Placeholder` overlays (`ArtCache`, cap 8) keyed with `Weak<[u8]>`. Whenever a cover `Arc<[u8]>` drops (track swap, session loss, or placeholder view), `prune_dead` immediately drops expired entries without holding source pixels alive; `opaque` packed pixels bypass float unpack/repack on opaque interior pixels at `blend >= 1.0`. `artwork_and_ambient_caches_match_uncached_pixels` verifies exact pixel equality and weak cleanup across all DPIs, skins, and crossfade blends.
2. **Control & symbol optimizations.** `Raster::control` exits early on disabled controls, skips `rounded_depth` inside the central rectangle during outer glow, hoists row-constant `top` fills and alphas out of the inner pixel loop, and stores opaque interior fills directly at full blend. `Raster::symbol` computes `Timer` ring annulus coverage first and runs `atan2` once per ring pixel instead of three times per square pixel. `optimized_controls_and_symbols_match_reference_pixels` verifies bit-for-bit equality against the reference formulas.
3. **First-frame deadline anchor & cache lifecycle.** `message_loop` in [mod.rs](../../src/desktop/mod.rs) captures `anchor = Instant::now()` before dispatching a message that initiates motion from rest and schedules Frame 1 via `next_grid_deadline(anchor, now, period)` (`first_frame_deadline_anchors_to_dispatch_start`), absorbing Frame-0 render latency cleanly. `paint::clear_caches()` clears all cached masks and artwork overlays on hide, lock (`WTS_SESSION_LOCK`), suspend (`PBT_APMSUSPEND`), and `WM_DESTROY`.
4. **Surface lifetime kept simple.** Per [PHASE-2.md](../PHASE-2.md), reusable output DIB sections were left unimplemented because `surf_us` is down to `123–166 µs` at `1` GDI handle at rest (`gdi_post = 1`) and avoiding live animation runs prevents paired A/B measurement of DWM submission tradeoffs.

## Headless verification

Run after the final edits:

- `cargo fmt --check` — passed.
- `cargo clippy --all-targets --offline --locked -- -D warnings` (default, `--features profile`, `--features skydive,profile`) — passed with zero warnings.
- `cargo test --offline --locked` — `21` lib + `39` bin passed (`0` failed; `3` ignored across bin/integration: `isolated_local_playback`, `local_playback_timer_and_reload`, `live_window_preserves_focus_and_excludes_corners`).
- `cargo test --offline --locked --features profile` — `21` lib + `39` bin passed (`0` failed; same `3` ignored).
- `cargo test --offline --locked --features skydive` — `21` lib + `42` bin passed (`0` failed; `4` ignored including `windows_accepts_skydive_activation`).
- `cargo build --release --offline --locked` — passed.
