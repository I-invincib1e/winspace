# INV Island · Liquid Glass Research & Architecture Audit (Stage 1)

**28 December 2026 · Branch `main` (`2668bc1`) · Pre-implementation audit for `--liquid`**

This document satisfies `#02. Mandatory Research and Audit` and `#14. Stage 1` before building the experimental `--liquid` presentation and interaction layer.

---

## 1. Current Architecture Summary

- **Portable state core (`src/lib.rs`, `src/timer.rs`, `src/interaction.rs`):** `#![forbid(unsafe_code)]`, event-driven state machine (`Island::dispatch`), sleep-inclusive timer, visibility suppression (`hidden | until | locked | full_screen`), hover/leave/pin transitions (`250 ms` / `400 ms`), and workspace state (`Card`, `ShelfItem`, `NoteEdit`, `HudKind`).
- **Windows lifecycle & integrations (`src/desktop/`):**
  - `mod.rs`: `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED` window on UI thread, `CreateWaitableTimerExW` high-resolution one-shot frame grid during motion (`0` wakeups at rest), WinRT SMTC media + cover worker (`media.rs`), live TOML skin watcher (`skins.rs`), OLE `IDropTarget` (`shelf.rs`), explicit clipboard (`clipboard.rs`), WinEvent foreground fullscreen hook (`input.rs`), UI Automation provider (`accessibility.rs`), and tray menu (`tray.rs`).
- **Current renderer (`src/desktop/panel.rs`, `panel/workspace.rs`, `geometry.rs`, `paint.rs`, `paint/raster.rs`):**
  - `Panel::build` / `Panel::workspace` constructs a static list of hardcoded DIP rects (`96×28`, `216×36`, `264×36`, `144×36`, `372×76`, `372×144`, `372×192`, etc.).
  - `Geometry` interpolates a single cubic Hermite `[width, height]` curve over `180 ms` and holds `out_alpha` / `in_alpha` crossfading between `0.35..0.65` (`63–117 ms`).
  - `paint.rs` allocates a top-down 32-bit DIB, fills a single rounded-rect `Raster::backdrop`, draws both outgoing and incoming `Panel`s, composites cached 8-bit GDI text masks (`TEXT_CACHE`), submits via `UpdateLayeredWindow(ULW_ALPHA)`, and deletes the temporary DIB/DC (`gdi_post == 1`).

---

## 2. Root Cause of 60–120 ms Transition Defects

Inspecting [docs/evidence/phase2/p2-2-motion.png](evidence/phase2/p2-2-motion.png) alongside [src/desktop/paint.rs](../src/desktop/paint.rs) (`render_profiled`) and [src/desktop/geometry.rs](../src/desktop/geometry.rs) (`Geometry::layer_origin` / `advance`):

1. **Whole-layout dual-layer rendering:** `Window::update` stores the prior layout in `window.previous` (`Panel`), and `render_profiled` iterates over **both** `(old, outgoing_alpha)` and `(panel, incoming_alpha)` during `CROSSFADE_START..=CROSSFADE_END` (`0.35..=0.65`, i.e., **`63 ms` to `117 ms`** of a `180 ms` transition).
2. **Divergent layer origins (`Geometry::layer_origin`):**
   - Outgoing compact media (`panel.divider == false` with media buttons) is pinned to `y = extra = shell_height - compact_height` (bottom edge).
   - Incoming expanded media (`panel.divider == true`) is pinned to `y = 0` (top edge), centered horizontally (`x = (shell_width - 372)/2`).
   - Result at `60–120 ms`: **two album covers**, **two `"Night Signal"` titles**, **two pause buttons**, and **bottom-row clipping** (`"Focus timer"` / `"Start 25 min"` sliced by the shell bottom while `shell_height < 144`).
3. **Additional structural limitations:**
   - **Single-shape backdrop:** `Raster::backdrop` only evaluates one `rounded_depth(x, y, w, h, radius)` rectangle; it cannot form an organic bulge, stretching liquid bridge, or split into two click-through bubbles.
   - **Hardcoded layout boxes:** Fixed DIP sizes (`96`, `216`, `264`, `372`) ignore short vs. long titles and rely on a permanent `44 DIP` labelled footer (`Activity | Controls | Shelf | Notes | Hide 10 min`).
   - **Single Hermite curve:** No spring physics, pointer proximity response, press compression, or space-gated secondary element emergence.

---

## 3. Rendering Architecture Trade-Offs: CPU SDF `UpdateLayeredWindow` vs Direct2D / DirectComposition

| Criterion | DirectComposition + D3D11/D2D + DWM Acrylic | CPU Multi-Primitive SDF + `UpdateLayeredWindow` (Chosen for `--liquid`) |
|---|---|---|
| **Click-through & split bubbles** | DWM backdrop blur (`DWMWA_SYSTEMBACKDROP_TYPE` / `SetWindowCompositionAttribute`) binds to a rectangular/single-region window and requires complex `DComp` visual hit-testing or separate HWNDs for click-through gaps between split islands. | **Exact per-pixel `alpha == 0` hit-testing** via `WS_EX_LAYERED \| ULW_ALPHA`. Transparent space inside rounded corners and **between separated liquid bubbles** passes clicks natively to Windows (`Hit::Disabled`, `alpha == 0`). |
| **Memory & idle resource footprint** | D3D11 + DXGI swapchain + D2D device context typically add `15–35 MiB` working set and GPU driver surfaces. | Existing pipeline runs at **`1.63–2.10 MiB` private working set**, **`0.0%` idle CPU**, **`1` GDI handle at rest**, **`0` leaked handles**. |
| **Private desktop & compatibility** | DComp/D3D11 hardware surfaces can fail or fall back differently on headless/RDP/unswitched test desktops (`CreateDesktopW`). | Runs identically in headless unit tests, private test desktops, and live Explorer desktops; **bit-for-bit deterministic offscreen verification** (`cargo test`). |
| **Privacy & glass realism** | Real DWM backdrop blur exposes underlying desktop pixels to GPU composition (though DWM owns them); attempting custom optical refraction on CPU/GPU via `BitBlt`/`DXGI` requires continuous desktop capture (explicitly disallowed by `#03` privacy/idle rules). | **Simulated optical liquid glass** without continuous desktop capture: SDF distance & analytical `∇sdf` surface normals drive internal artwork light scattering, normal-offset edge refraction of the internal field, directional Fresnel rim, pointer-responsive specular reflection, soft depth shadows, and automatic **opaque fallback** when Windows transparency (`EnableTransparency == 0`) or `glass_mode == Opaque` or contrast `< 7:1` applies. |
| **144 Hz frame budget (`6.94 ms`)** | GPU raster is fast (`< 1 ms`), dominated by DWM commit. | Scanline-bounded SDF (`P2.3` fast interior + cached GDI text masks + cached cover overlays) already runs at **`2.35–3.29 ms` expanded median** (`125%`) and **`7.65–9.14 ms` p95 submissions**. Keeping SDF glass inside that budget preserves 60–144 Hz fluidity with zero new crates. |

**Decision:** Keep `WS_EX_LAYERED` + `UpdateLayeredWindow` (`ULW_ALPHA`), replace dual-`Panel` crossfading with a **single-pass shared-element compositor**, replace single-box `rounded_depth` with an **implicit polynomial smooth-union SDF (`sdf.rs`)**, drive layout from **measured content + hysteresis (`layout.rs`)**, and drive motion with **frame-rate-independent damped springs (`physics.rs`)**.

---

## 4. Existing Performance Baseline (to Preserve or Beat)

From [RC3 acceptance](RC3-acceptance.md) and [P2.1](milestones/P2-1-profile.md) / [P2.3](milestones/P2-3-optimize.md) / [P2.4](milestones/P2-4-cards.md) on `AMD Ryzen 5 5500H`, `Windows 11 x64`, `1920×1080 @ 144 Hz`, `125%` (`120 DPI`), Balanced power:

- **Startup:** `25.84–42.62 ms` median across 5 launches (target `< 1,000 ms`)
- **Idle CPU:** `0.000%–0.026%` (target `< 0.1%`, `0` continuous redraws)
- **Private Working Set:** `1.29–2.10 MiB` median, `≤ 2.31 MiB` peak (target `≤ 50 MiB`)
- **Motion Submissions (p95):** `7.65–9.14 ms` (`125%` Obsidian after P2.3 text cache; target `≤ 16.7 ms`), `text_us` `2–4 µs`, `gdi_post = 1`
- **Test baseline (`2668bc1`):** `76` default standard tests (`24` lib + `52` bin) + `3` ignored (`79` + `4` ignored with `--features skydive`).

---

## 5. Parallel 4-Agent Implementation Plan (`--liquid`)

All new presentation code lives in `src/desktop/liquid/` behind `--liquid`, leaving default `0.1` and `--cards` intact:

1. **Agent 1 (`src/desktop/liquid/layout.rs` + extended `[material]`/`[motion]`/`[geometry]`/`[interaction]` in `src/skin.rs`):** Content-driven geometry with text measurement & hysteresis, persistent `ElementId` scenes across all 8 states (`#08 A–H`), split Music+Focus layout, and progressive-disclosure navigation (`#09`).
2. **Agent 2 (`src/desktop/liquid/physics.rs`):** Frame-rate-independent analytical damped spring solver with velocity preservation, independent channels, shared-element track interpolation (zero duplication!), space-gated emergence, and clean rest settling.
3. **Agent 3 (`src/desktop/liquid/sdf.rs` + `src/desktop/liquid/material.rs`):** Smooth-union SDF shapes (capsule, rounded rect, stretching liquid bridge, separated click-through islands) with C1 analytical gradients, exact SDF hit-testing, optical Liquid Glass shader, pointer-responsive specular highlight, opaque fallback, and single-pass shared-element compositor.
4. **Agent 4 (`src/desktop/liquid/bridge.rs` + `tests.rs` + `--liquid` wiring in `mod.rs`/`controller.rs`/`accessibility.rs` + `tools/preview-liquid.ps1`):** Live `--liquid` desktop loop integration, proximity/press microinteractions, UIA bounds sync across split bubbles, pixel/hit-test verification, and `#15` visual evidence contact sheets (`0–400 ms` + dark/light wallpapers + material comparisons).
