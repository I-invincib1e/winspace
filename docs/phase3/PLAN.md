# Phase 3 Execution Plan · INV Island `--liquid`

**Lead Architect:** Agent 0 · **Design Spec:** [DESIGN.md](DESIGN.md) · **Baseline Commit:** `dd121c8` (`1920x1080 @ 144 Hz`, Windows 11 26H2, Ryzen 5 5500H + Radeon Graphics / RTX 2050)

---

## 1. Objectives & Targets Beyond Baseline (`dd121c8`)

1. **Performance (`144 Hz` / `6.94 ms` target headroom across `96 / 120 / 144 DPI`):**
   - Baseline (`B1/B2` live private desktop): `total_ms` p95 was `7.25–9.00 ms` (`96 DPI`), `10.94–11.46 ms` (`120 DPI`), `13.63–13.79 ms` (`144 DPI`), with `alloc_kb` p95 `47.0 / 70.4 / 100.1 KB` (max `1,858 KB`).
   - Phase 3 target: eliminate per-frame GDI text scaling misses & per-pixel shader `exp()` hotspots, add `ArtOverlay` caching + dual-bubble `interior_spans_x` + `P2.3` fast element paths, and reduce `120` & `144 DPI` `raster_ms` p95 cleanly below `6.94 ms` (`frame p95 <= 6.9 ms` at `96/120 DPI`, dramatic reduction at `144 DPI`) while keeping `idle_cpu_pct = 0.0%`, `idle_redraws = 0`, `gdi_post = 1`, and `alloc_kb` steady & free of MB spikes.
2. **Visual Quality Fixes Identified by Agents 1 & 5:**
   - Eliminate dark charcoal text bruises during fade-in/fade-out (`liquid-150.png` `00.65 s` / `08.12 s`, `liquid-motion-sheet.png` `150–180 ms`) caused by full-weight black `shadow` under low-opacity text.
   - Retire `MediaWaveform` cleanly before `MediaPrevious` emerges (`90–120 ms`), fix jagged L-shaped expanded-Focus merge (`06.07 s`) & `"Night Signal"` brief drop (`06.15 s`), stop `CompletionCheck` (`✓`) from escaping below the pill (`ElementId::CompletionCheck` instead of reusing detached `FocusIndicator`), and keep mint Accent `Done` + leading `✓`.
   - Fix `Controls` card alignment (`ControlBrightnessIcon`), device chip truncation, `Mixer`/`Bluetooth` pill & icon distinction, timeline caption legibility, concentric compact `24x24` artwork radius, and crisp `0.8 DIP` light-backdrop border.
3. **Accessibility, UX & Honesty Fixes Identified by Agent 4:**
   - Expose `ContextMenuTrigger` (`⋯`, via `Action::ContextMenu`) and disabled buttons cleanly in UIA.
   - Make `LiquidHost` authoritative for keyboard `Tab` / `Enter` / `Space` / `Escape` / `Ctrl+Tab` (eliminate stale `w.ui.panel` fallback focus bugs).
   - Remove fake interactivity from unbacked sliders/mute/output chips (`#08.E` compliance: read-only live meters alongside genuine `OpenMixer` & `OpenBluetooth` controls) until live Windows volume/brightness/seek adapters exist.
   - Fix reversed Focus button Tab order (`FocusActionPrimary` before `FocusActionSecondary`), narrow-screen overlaps, `StabilizeWidth` font key separation, GDI-measured Note wrap, and `[interaction]` `hover_delay`/`collapse_delay` wiring.
4. **Complete Multi-Agent Visual & Benchmark Evidence:**
   - Generate paired side-by-side **Before-vs-After** visual comparison (`0.1` / `--cards` vs `--liquid`), `175%/200% DPI` checks, Monochrome/Opaque 8-state & Light-backdrop comparisons, normal + `0.25x` MP4 journey outputs, and live desktop `--liquid` verification.

---

## 2. File Ownership Matrix (Zero Conflicts in Parallel Waves)

| Role | Strictly Owned Files | Shared Coordination |
|---|---|---|
| **Agent 0 (Lead Architect)** | `docs/phase3/{PLAN,CONTRACTS,STATUS,DECISIONS}.md`, `src/desktop/liquid/types.rs`, `src/desktop/panel.rs` (only `Action::ContextMenu`), final integration & live release launch | Approves all cross-module signature additions; sole coordinator resolving conflicts |
| **Agent 1 (Design & UX)** | `docs/phase3/DESIGN.md` (Wave 1 complete; Wave 5 independent visual review notes appended to `DESIGN.md`) | Read-only review on `docs/evidence/liquid/**` and generated sheets |
| **Agent 2 (Graphics & Material)** | `src/desktop/liquid/material.rs`, `src/desktop/paint.rs` (CPU cache/batching & `probe` breakdown hooks) | Consumes `SdfShape::interior_spans_x` & `ElementId::ControlBrightnessIcon` from Wave 2 contracts |
| **Agent 3 (Motion & SDF)** | `src/desktop/liquid/physics.rs`, `src/desktop/liquid/sdf.rs` | Exposes `SdfShape::interior_spans_x`, `eval_distance`, `PhysicsEngine::sync_pointer_only`, `step_into` |
| **Agent 4 (UI, Layout & Integration)** | `src/desktop/liquid/layout.rs`, `src/desktop/liquid/bridge.rs`, `src/desktop/accessibility.rs`, `src/desktop/controller.rs`, `src/desktop/mod.rs`, `src/skin.rs`, `src/interaction.rs` | Wires `Action::ContextMenu`, `ControlBrightnessIcon`, `CompletionCheck`, `sync_pointer_only`, `step_into`, honest slider policy |
| **Agent 5 (Performance & QA)** | `src/desktop/liquid/tests.rs`, `src/desktop/liquid/journey.rs`, `tools/preview-liquid.ps1`, `tools/check-liquid.ps1`, `tools/profile-p2.py`, `tools/liquid-journey.py`, `docs/evidence/liquid/before-vs-after.png` | Independent evaluator in Waves 3, 5, 6; sole owner of final benchmark & pixel/UIA audit |

---

## 3. Execution Waves

- **Wave 1 (Research & Baseline):** Complete across Agents 0–5 (`dd121c8` audited, `DESIGN.md` authored, Wave 1 A/B benchmark & defects captured).
- **Wave 2 (Contracts):** Current wave — freeze `PLAN.md`, `CONTRACTS.md`, `STATUS.md`, `DECISIONS.md`, `Action::ContextMenu`, and `ElementId::ControlBrightnessIcon`.
- **Wave 3 (Parallel Implementation):** Dispatch Agents 2, 3, and 4 in parallel on their disjoint file sets to execute performance, motion/SDF, material/visual, layout, and UIA/focus fixes.
- **Wave 4 (Integration & Before/After Tooling):** Agent 0 integrates `mod.rs`/`bridge.rs` build cleanliness; Agent 5 implements tightened `tests.rs` + `journey.rs` + paired `before-vs-after.png` generator + `preview-liquid.ps1` / `check-liquid.ps1` updates.
- **Wave 5 (Independent Review):** Agent 1 conducts visual inspection across regenerated sheets (including before-vs-after & `150%`/`175%`/`200%`); Agent 5 runs full strict Clippy/fmt/test/release-profile A/B benchmark and challenges any remaining regressions or allocations. Agent 0 resolves any findings.
- **Wave 6 (Final Verification, Docs & Live `--liquid` Launch):** Refresh `HANDOFF.md` / `docs/HANDOFF.md` / `docs/phase3/STATUS.md` & `DECISIONS.md`, ensure `target\release\inv-island.exe` matches final tree, launch `--liquid` non-disruptively on live desktop for interactive check, and deliver the 9-part consolidated report.
