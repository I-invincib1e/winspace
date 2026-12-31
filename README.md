# INV Island

A standalone, local-only Windows 11 x64 Dynamic-Island-style utility written in Rust. Keep an eye on active Windows media playback and a focus timer, manage quick files and ephemeral notes, and hot-reload declarative TOML skins without stealing keyboard focus from your editor or blocking browser tabs.

![Liquid Glass Overview at 150% DPI](docs/evidence/liquid/liquid-overview.png)

## Visual Redesign (`--liquid`, Experimental)

The experimental **Liquid Glass** presentation layer (`--liquid`) preserves the existing RC3 (`0.1`) and opt-in workspace card (`--cards`) paths intact while replacing crossfaded fixed boxes with:

- **Single-Pass Shared-Element Transitions:** Persistent element identities (`MediaArtwork`, `MediaTitle`, `MediaPlayback`, `MediaArtist`, `MediaProgress`, `FocusActionPrimary`, etc.) morph continuously across layout states with zero duplicated artwork or titles.
- **Content-Driven Geometry & Stabilized Measurement:** Width and height adapt continuously to measured text, controls, monitor work-area bounds, and DPI (`100%–200%`), with hysteresis absorbing minor metadata jitter.
- **Organic SDF Morphing & Click-Through Split Gaps:** Multi-primitive smooth-union signed distance fields (`Primary <-> Secondary`) form cohesive liquid bridges when spinning out Focus timers and separate cleanly with a click-through gap.
- **Adaptive Liquid Glass Material & Opaque Fallback:** Dark optical glass (`#08090B`) with directional rim highlights, artwork-derived ambient glow, pointer-responsive specular illumination, and clean high-contrast monochrome/light-wallpaper legibility.
- **Progressive Disclosure Navigation & Honest Controls:** Replaced the permanent bottom text bar with a contextual icon dock and `...` context drawer (`Paste` / `Copy` / `Clear` / `Hide 10 min`), plus read-only live meters alongside real `Volume mixer` and `Bluetooth` Settings shortcuts.

### Before (`0.1` / `--cards`) vs. After (`--liquid`)

![Paired Before vs After Comparison at 150% DPI](docs/evidence/liquid/before-vs-after.png)

### Morphing, Split Physics & Materials

| Compact -> Expanded Morph (`0–400 ms`) | Music + Focus Liquid Split (`0–400 ms`) |
|---|---|
| ![Compact to Expanded Morph Sheet](docs/evidence/liquid/liquid-motion-sheet.png) | ![Music and Focus Split Sheet](docs/evidence/liquid/liquid-split-sheet.png) |

| Optical Glass vs. Opaque Fallback | Monochrome, Light Backdrop & 175–200% DPI |
|---|---|
| ![Liquid Glass Materials and Backdrops](docs/evidence/liquid/liquid-materials.png) | ![Monochrome, Light Desktop, and High-DPI Verification](docs/evidence/liquid/liquid-monochrome-light.png) |

### Full End-to-End Music + Focus Journey (`150% DPI`)

![Full Music and Focus Lifecycle Strip](docs/evidence/liquid/journey/liquid-150.png)

> Legacy `0.1` Obsidian and Monochrome UI preview:
>
> ![Obsidian and Monochrome UI preview](docs/evidence/rc3/rc3-preview.png)

---

## Repository Layout

| Path | Purpose |
|---|---|
| `src/` | Portable core state/timer/skin/interaction model (`lib.rs`, `timer.rs`, `interaction.rs`, `replay.rs`, `skin.rs`) and Windows 11 host + Liquid Glass engine (`src/desktop/`, `src/desktop/liquid/`) |
| `skins/` | Bundled `Obsidian` (artwork-tinted translucent glass) and `Monochrome` (opaque high-contrast) skin presets |
| `examples/` | Silent Windows SMTC test media source (`session.rs`) |
| `tests/` | Live desktop hover, focus, corner hit-testing, DPI, and power-state regression test (`window.rs`) |
| `tools/` | Packaging (`package-m5.ps1`), Liquid preview/MP4 exporters (`preview-liquid.ps1`, `liquid-journey.py`), private-desktop UIA harness (`private-m5.py`, `check-liquid.ps1`), and profiler (`profile-p2.py`) |
| `docs/` | Product specs, Phase 2 notes, RC3 acceptance, and **Phase 3 Liquid Glass docs & visuals** (`docs/phase3/`, `docs/evidence/liquid/`) |
| `dist/` | Local portable release archives and extracted binaries (gitignored) |

---

## Quick Start

### Launch Modes (Windows 11 x64 MSVC)

Prepend bundled import libraries if building directly with MSVC on Windows:

```powershell
$env:LIB = "c:\Rex\Invland\.cargo\m0-libs;$env:LIB"
```

```powershell
# Standard RC3 release
cargo run --release --offline --locked

# Experimental Liquid Glass presentation & interaction layer
cargo run --release --offline --locked -- --liquid

# Legacy opt-in workspace cards (Activity, Controls, Shelf, Notes)
cargo run --release --offline --locked -- --cards
```

Or run the packaged portable RC3 binary directly (`dist/INV-Island-0.1.0-rc.3-windows-x64/inv-island.exe`) per [docs/PORTABLE.md](docs/PORTABLE.md).

### Build, Test & Regenerate Visual Evidence

```powershell
cargo fmt --check
cargo clippy --all-targets --offline --locked -- -D warnings
cargo test --offline --locked
cargo build --release --offline --locked

# Regenerate contact sheets & 100%/125%/150% 1x/0.25x journey MP4s
.\tools\preview-liquid.ps1
python -B tools\liquid-journey.py
```

Latest verified checks after final edit:
- `cargo fmt --check` & `cargo clippy --all-targets --offline --locked -- -D warnings`: **0 warnings / pass**
- `cargo test --offline --locked`: **134 passed, 0 failed, 3 ignored** (`24` lib + `110` bin; `desktop::skins::tests` and interactive `tests/window.rs` require external test media / live pointer movement)
- `96 / 120 / 144 DPI` (`100% / 125% / 150%`) private-desktop UIA verification (`tools/private-m5.py` + `tools/check-liquid.ps1` under `--features profile`):
  - **96 DPI (`1129` frames):** `total_ms p50 = 2.003 / p95 = 3.006`, `0/1129 > 6.94 ms`, `10 px` gap, `56` UIA samples (`exit = 0`)
  - **120 DPI (`1036` frames):** `total_ms p50 = 3.234 / p95 = 5.504`, `25/1036 > 6.94 ms`, `12 px` gap, `37` UIA samples (`exit = 0`)
  - **144 DPI (`1114` frames):** `total_ms p50 = 3.831 / p95 = 5.315`, `0/1114 > 6.94 ms`, `15 px` gap, `51` UIA samples (`exit = 0`)

### Skin Customization (`TOML`)

Existing skins remain backwards-compatible and support live reload with optional Liquid Glass sections in `skins/*.toml`:

- `[material]`: `opacity`, `tint_strength`, `edge_highlight`, `reflection_strength`, `glass_mode`, `shadow_strength`
- `[motion]`: `stiffness`, `damping`, `mass`, `settle_threshold`, `reduced_motion`
- `[geometry]`: `minimum_width`, `maximum_width`, `padding`, `corner_curvature`, `bubble_spacing`, `surface_tension`
- `[interaction]`: `hover_delay`, `collapse_delay`, `proximity_response`, `split_activities`

### Other Build Options

```powershell
# Optional Phase 2 Skydive tray launcher feature
cargo test --offline --locked --features skydive

# Option C: Lean native Rust Voice, Vision & Guarded Control Assistant
cargo test --offline --locked --features assistant
cargo run --release --offline --locked --features assistant -- --liquid
# Or open directly on the Assistant card:
cargo run --release --offline --locked --features assistant -- --assistant

# Package a static-CRT portable ZIP
powershell -NoProfile -File tools/package-m5.ps1
```

---

## Documentation

- **Phase 3 Liquid Glass:** [docs/phase3/DESIGN.md](docs/phase3/DESIGN.md) · [docs/phase3/PLAN.md](docs/phase3/PLAN.md) · [docs/phase3/CONTRACTS.md](docs/phase3/CONTRACTS.md) · [docs/phase3/DECISIONS.md](docs/phase3/DECISIONS.md) · [docs/phase3/STATUS.md](docs/phase3/STATUS.md)
- **Visual Journey Notes:** [docs/evidence/liquid/journey/README.md](docs/evidence/liquid/journey/README.md)
- **Requirements & Plan:** [docs/PRD.md](docs/PRD.md) · [docs/IMPLEMENTATION-PLAN.md](docs/IMPLEMENTATION-PLAN.md)
- **Current Status & Handoff:** [docs/HANDOFF.md](docs/HANDOFF.md) · [docs/RC3-acceptance.md](docs/RC3-acceptance.md) · [docs/DECISIONS.md](docs/DECISIONS.md)
- **Phase 2 & Option C Assistant:** [docs/PHASE-2.md](docs/PHASE-2.md) · [docs/PHASE-2-research.md](docs/PHASE-2-research.md) · [docs/OPTION-C-SPEC.md](docs/OPTION-C-SPEC.md)
- **Milestone History & Daily Log:** [docs/milestones/](docs/milestones/M5-rc3-ui.md) · [docs/milestones/M5-daily-review.md](docs/milestones/M5-daily-review.md)
