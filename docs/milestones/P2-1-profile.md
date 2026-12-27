# Phase 2 · P2.1 Baseline Profile

**27 December 2026 · Windows 11 x64 (`26H2` build `26300.10251`) · Release `--features profile`**

Baseline CPU, memory, UI-thread heap allocations, GDI handle counts, frame intervals, and per-phase render timings captured before any **P2.2** motion or **P2.3** optimization edits. See the [raw benchmark JSON](../evidence/phase2/p2-1-baseline.json), [profiler runner](../../tools/profile-p2.py), and [instrumentation module](../../src/desktop/profile.rs).

## Environment & Build Identity

| Property | Measured value |
|---|---|
| CPU | AMD Ryzen 5 5500H with Radeon Graphics (`8` logical processors) |
| GPU | AMD Radeon(TM) Graphics |
| RAM | `13.86 GiB` |
| OS | Windows 10 Home Single Language `26H2` (`26300.10251`) |
| Display & Scaling | `1920 × 1080 @ 144 Hz`, `120 DPI` (`125%` scale) |
| Power plan | Balanced (`381b4222-f694-41f0-9685-ff5bb260df2e`) |
| Reduced motion | Off (`SPI_GETCLIENTAREAANIMATION = true`) |
| Profile build | `cargo build --release --offline --locked --features profile` · SHA-256 `acc6be6c1dd929accde1a18c62639c7ce5ea4cfe64efb060cc2b7a0c7b300ef1` |
| RC3 parity binary | `dist/INV-Island-0.1.0-rc.3-windows-x64/inv-island.exe` · SHA-256 `14c78b0599955f471f9dba79fbf0c10f8a2fd805797ea71d3cc850bfe5a876f0` |

## Instrumentation Design

All instrumentation lives in [src/desktop/profile.rs](../../src/desktop/profile.rs) behind `--features profile` and activates only when `--profile` is passed on the CLI (leaving default `0.1` builds untouched):

- **Timings (µs):** `update_us` (`Controller::refresh`, `Panel::build`, scheduling), `geo_us` (`geometry.advance`, `view.position`, `view.fit`), `surf_us` (`CreateCompatibleDC` × 2, `CreateDIBSection` × 2, `PatBlt`, and GDI teardown), `text_us` (`draw_text_mask` including `CreateFontW`/`DrawTextW`/`DeleteObject` + `GdiFlush`), `raster_us` (broken into `backdrop_us`, `shapes_us`, `ink_us`), `submit_us` (`UpdateLayeredWindow`), and `uia_us` (`TREE.publish`).
- **Allocations & GDI handles:** `#[global_allocator]` wrapper counting UI-thread `alloc`, `alloc_zeroed`, `realloc`, `dealloc`, and bytes; `GetGuiResources` sampling `GR_GDIOBJECTS` (`pre`, `mid`, `post`), `GR_GDIOBJECTS_PEAK`, and `GR_USEROBJECTS`.
- **Privacy:** `--profile-stdin` feeds synthetic titles and procedural 96×96 cover pixels directly to `Controller::receive` without touching Windows media sessions, clipboard, or disk. No personal strings or titles appear in traces.

## CPU, Memory, Startup & Handle Stability

| Workload | Duration | CPU (`s` / `%`) | Median USS | Peak USS | Commit med | GDI rest / mid / peak | Submissions |
|---|---:|---:|---:|---:|---:|---:|---:|
| Startup (5 launches) | — | — | — | — | — | — | `56.2, 42.62, 37.74, 35.55, 57.36 ms` (med **`42.62 ms`**) |
| Idle before (`60s` warmup + `300s`) | `300.002 s` | `0.625 s` / **`0.0260%`** | `1.379 MiB` | `1.859 MiB` | `2.594 MiB` | `1` / `5` / `8` | `172` (`17` in first 60s)¹ |
| 100 expansions (`264×36 ↔ 372×144` + Cover) | `44.799 s` | `8.828 s` / `2.4633%` | `2.078 → 2.117 MiB` | `2.133 MiB` | `2.824 → 2.863 MiB` | `1` / `5` / `8` | `2,699` intervals |
| Idle after workloads (`5s` settle + `300s`) | `300.001 s` | `0.313 s` / **`0.0130%`** | `1.285 MiB` | `1.957 MiB` | `2.941 MiB` | `1` / `5` / `8` | `69` (`65` in first 60s; `4` in last 240s)¹ |
| Clean `60s` quiet-cursor verification | `60.002 s` | `0.109 s` / `0.0228%` | `1.773 MiB` | `1.859 MiB` | `2.512 MiB` | `1` / `5` / `8` | `33` (`1` min tick + `1` hover cycle)² |

¹ Because the sandboxed process runs on the interactive desktop without `CreateDesktopW` isolation, desktop pointer crossings near top-center triggered hover expand/collapse cycles during minute 1; in the final 240s of `idle_after_workloads` only `4` submissions occurred (`1` per minute clock tick, zero extra redraws).  
² Verified separately: `1` initial frame + `1` hover open/close cycle (`32` frames at `t = 42.74s–44.86s`) + `1` clock minute tick at `t = 52.53s`.

**Budgets check:** Startup (`42.62 ms < 1,000 ms`), idle CPU (`0.026%` / `0.013% < 0.1%`), private working set (`1.29–1.38 MiB` median, `2.13 MiB` peak `<= 50 MiB`), and handle stability (`gdi_post = 1` across 100 expansions, zero leak) all pass comfortably.

## Motion Intervals Across Workloads (60 Hz = `16.7 ms` target)

| Scenario | Scale | Intervals | Median | p95 | Max | `> 16.7 ms` | `> 33 ms` |
|---|---|---:|---:|---:|---:|---:|---:|
| RC3 baseline parity · Idle (`96×28 ↔ 372×76`, 30 cycles) | 125% | `925` | `11.973 ms` | `13.314 ms` | `37.204 ms` | `3` (0.3%) | `1` |
| Profile build · Idle (`96×28 ↔ 372×76`, 30 cycles) | 125% | `891` | `12.433 ms` | `13.984 ms` | `16.666 ms` | `0` (0.0%) | `0` |
| **Media + Focus + Cover (`264×36 ↔ 372×144`, 30 cycles)** | **125%** | `808` | `13.747 ms` | **`16.860 ms`** | `27.309 ms` | **`46` (5.7%)** | `0` |
| **Media + Focus + Cover (`264×36 ↔ 372×144`, 100 cycles)** | **125%** | `2,699` | `13.626 ms` | **`16.766 ms`** | `98.568 ms` | **`141` (5.2%)** | `4` |
| DPI sweep · Media + Focus + Cover (15 cycles) | 100% (96) | `425` | `13.112 ms` | `14.720 ms` | `18.167 ms` | `2` (0.5%) | `0` |
| DPI sweep · Media + Focus + Cover (15 cycles) | 125% (120) | `423` | `13.202 ms` | `15.629 ms` | `17.013 ms` | `6` (1.4%) | `0` |
| **DPI sweep · Media + Focus + Cover (15 cycles)** | **150% (144)** | `364` | `15.006 ms` | **`22.001 ms`** | `87.482 ms` | **`99` (27.2%)** | `1` |
| Rapid reversal at `22 ms` (~10%, 10 cycles) | 125% | `172` | `12.460 ms` | `14.777 ms` | `37.068 ms` | `6` (3.5%) | `1` |
| Rapid reversal at `90 ms` (~50%, 10 cycles) | 125% | `216` | `13.095 ms` | `14.940 ms` | `26.877 ms` | `5` (2.3%) | `0` |
| Rapid reversal at `155 ms` (~90%, 10 cycles) | 125% | `261` | `13.209 ms` | `15.947 ms` | `18.702 ms` | `3` (1.1%) | `0` |
| Track change mid-resize (`90 ms`, 10 cycles) | 125% | `289` | `13.277 ms` | `16.199 ms` | `67.603 ms` | `11` (3.8%) | `1` |
| Monochrome · Media + Focus (`duration_ms = 0`, 30 cycles) | 125% | `0` | — | — | — | — | — |

**Key motion finding:** While Idle-only animations (`96×28 ↔ 372×76`) stay under `16.7 ms` p95 (`13.3–14.0 ms`), real **Media + Focus + Cover (`264×36 ↔ 372×144`) exceeds the `16.7 ms` budget** at 125% (`16.86 ms` p95 in 30 cycles; `16.77 ms` p95 in 100 cycles) and **drops 27.2% of frames past `16.7 ms` at 150% DPI (`22.00 ms` p95)**.

## Per-Phase Breakdown & Identified Rendering Bottlenecks

Median / p95 phase timings (in microseconds) across representative states at `125%` (`120 DPI`) and `150%` (`144 DPI`):

| Workload / State | Total med / p95 | `geo` | `surf` (DIB+DC) | `text` (GDI) | `raster` total | `↳ backdrop` | `↳ shapes` | `↳ ink` | `submit` (ULW) | `uia` | UI allocs / bytes |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Idle `30 cycles` all frames (125%) | `1,967 / 3,433` | `8` | `228` (11.6%) | `285` (14.5%) | `593` (30.2%) | `444` (22.6%) | `30` | `26` | `397` (20.2%) | `106` | `9` (+`2`r) / `3.6 KB` |
| Idle settled `372×76` (`465×95 px`) | `2,854 / 4,031` | `8` | `275` (9.6%) | `275` (9.6%) | `1,687` (59.1%) | `1,068` (37.4%) | `424` (14.9%) | `56` | `398` (13.9%) | `86` | `9` (+`6`r) / `6.2 KB` |
| Media+Focus `30 cycles` all frames (125%) | `3,368 / 6,419` | `10` | `269` (8.0%) | `739` (21.9%) | `1,429` (42.4%) | `938` (27.9%) | `311` (9.2%) | `73` | `425` (12.6%) | `98` | `16` (+`7`r) / `6.2 KB` |
| **Media+Focus settled `372×144` (125%, `465×180 px`)** | **`5,301 / 7,042`** | `10` | `327` (6.2%) | **`886` (16.7%)** | **`3,553` (67.0%)** | **`1,920` (36.2%)** | **`1,301` (24.5%)** | `147` | `213` (4.0%) | `61` | `16` (+`12`r) / `7.1 KB` |
| **Media+Focus settled `372×144` (150%, `558×216 px`)** | **`8,408 / 9,537`** | `9` | `421` (5.0%) | **`963` (11.5%)** | **`6,151` (73.2%)** | **`3,283` (39.0%)** | **`2,290` (27.2%)** | `242` | `497` (5.9%) | `66` | `12–25` / — |
| Monochrome settled `372×144` (125%, opaque) | `4,187 / 4,603` | `2` | `302` (7.2%) | `760` (18.1%) | `2,162` (51.6%) | **`1,275` (30.5%)** | `623` (14.9%) | `160` | `445` (10.6%) | `217` | `33` (+`14`r) / `8.7 KB` |
| Timer tick · Focus `144×36` (125%) | `1,159 / 1,877` | `1` | `153` (13.2%) | `318` (27.4%) | `309` (26.7%) | `185` (16.0%) | `69` (6.0%) | `30` | `117` (10.1%) | `64` | `15` (+`4`r) / `2.9 KB` |
| Timer tick · Music+Focus `264×36` (125%) | `1,814 / 2,427` | `2` | `193` (10.6%) | `501` (27.6%) | `744` (41.0%) | `367` (20.2%) | `239` (13.2%) | `58` | `133` (7.3%) | `58` | `19` (+`5`r) / `5.5 KB` |
| Timer tick · Expanded `372×144` (125%) | `4,671 / 6,495` | `2` | `292` (6.3%) | `921` (19.7%) | `3,055` (65.4%) | `1,643` (35.2%) | `1,197` (25.6%) | `138` | `148` (3.2%) | `62` | `29` (+`14`r) / `8.6 KB` |
| Track change · Compact `216×36` (Cover / Disc) | `1,640 / 1,600` | `1` | `149 / 172` | `346 / 364` | `493 / 511` | `264 / 278` | `157 / 177` | `35 / 42` | `119 / 133` | `233 / 289` | `21.5 / 20` (`78.4 / 4.7 KB`) |
| Track change · Expanded `372×144` (Cover / Disc) | `4,315 / 4,136` | `1` | `244 / 254` | `536 / 533` | `2,956 / 2,934` | `1,658 / 1,643` | `1,089 / 1,110` | `124 / 121` | `134 / 150` | `192 / 203` | `30 / 28` (`81.6 / 7.9 KB`) |

### Ranked Bottlenecks

1. **CPU Per-Pixel Rasterization (`raster_us`: `64–73%` at `372×144`) — Largest Render Cost:**
   - **`backdrop_us` (`32–39%`, `1.92 ms` at 125% / `3.28 ms` at 150%):** Computes `rounded_depth` (`sqrt`), multi-stop color mixing, `hash()`, and float-to-BGRA `round`/`clamp` on every pixel (`83,700 px` at 125%, `120,528 px` at 150%). Even opaque **Monochrome** (`solid_surface()`) spends **`1.28 ms` (`30.5%`)** in `backdrop()` because it still allocates `columns: Vec`, runs `exp()` falloffs, and runs `rounded_depth` + `store` per interior pixel instead of span-filling interior scanlines.
   - **`shapes_us` (`25–27%`, `1.30 ms` at 125% / `2.29 ms` at 150%):** Re-samples the `96×96` cover in `Ambient::new`, bilinearly samples + laminates the `52×52` cover (`exp`, `powf(1.3)`, `sqrt`, 6 `over` blends/px), computes `atan2` + `sqrt` per pixel for the timer arc, and runs `exp()` outer glow + rim shaders on 5 buttons every frame.
2. **Relative Frame-Wait Scheduling (`src/desktop/mod.rs`):**
   - `message_loop` arms `FRAME_DELAY_100NS` (`10 ms` relative delay) *after* `frame()` finishes rendering, so `frame_interval = render_time + 10 ms + ~1.5 ms timer jitter`. Once render time exceeds `~5.2 ms` (late expansion at 125% and most of expansion at 150%), intervals spill over `16.7 ms` (`16.86 ms` p95 at 125%, `22.00 ms` p95 at 150%).
3. **GDI Text Mask Recreation (`text_us`: `17–23%` during motion, up to `27.6%` on compact ticks):**
   - Every frame allocates UTF-16 `Vec`s (`txt_alloc = 5–14`), creates & deletes up to `6` `HFONT`s (`CreateFontW`/`DeleteObject`), makes up to `10` `DrawTextW` calls (5 individual digit/colon cells for `MM:SS`), and forces `GdiFlush()`.
4. **Per-Frame GDI Surface Allocation (`surf_us`: `5–10%` median, worst tail outliers):**
   - Median cost is modest (`228–334 µs` at 125%, `421 µs` at 150%), proving DIB/DC allocation is **not** the dominant median bottleneck (`raster` and `text` are ~9× larger). However, `CreateDIBSection` zero-commit/teardown produced the single largest tail spike observed (`66.4 ms` max in 100 expansions).
5. **Unchanged-Region Redraws on `1 Hz` Timer Ticks & Allocations (`alloc_n`, `uia_us`):**
   - Every `1 Hz` tick re-renders the entire `372×144` glass backdrop, cover artwork, 5 buttons, and title/artist labels (`4.67 ms` median) just to update `MM:SS` and the timer arc.
   - `TREE.publish()` runs `61–251 µs` and `4–8` heap allocations per frame even when button identities didn't change mid-resize, and `Panel::clone()` + `backdrop()` `columns` + `text()` `encode_utf16` allocate `9–33` blocks (`3.6–8.7 KB`) per frame.
6. **Non-Bottlenecks Verified Clean:** `geo_us` (`1–10 µs`), GDI handle retention (`1` at rest before and after 100 expansions), process USS (`1.38 → 1.29 MiB`), and idle CPU (`0.013–0.026%`) are already well within budget.

## Next Step (**P2.2** & **P2.3**)

1. **P2.2 Motion & Scheduling:** Switch `message_loop` from post-render `10 ms` sleep to an absolute frame deadline (`16.67 ms` / monitor cadence, skipping missed frames without catch-up bursts), replace the midpoint pop/opacity dip with continuous retargeted transitions (`geometry.rs`, `paint.rs`), and verify pixel + slow-motion parity at `100%`, `125%`, and `150%`.
2. **P2.3 Optimize Measured Bottlenecks (one change per A/B comparison against this baseline):**
   - Fast-path `solid_surface()` and interior scanlines in `Raster::backdrop()` (`raster.rs`).
   - Cache/reuse unchanged cover `Ambient` + pre-laminated cover pixels, static backdrop/text layers across `1 Hz` ticks, and bounded reusable DIB surfaces (`paint.rs`).
   - Eliminate per-frame `HFONT` churn and heap `Vec`/`String` allocations in `text()`, `backdrop()`, and `TREE.publish()`.
