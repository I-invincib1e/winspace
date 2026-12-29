# Phase 3 Shared Interfaces & Architectural Contracts

**Baseline Commit:** `dd121c8` · **Feature Boundary:** Experimental UI stays strictly opt-in behind `--liquid` (`0.1` and `--cards` unchanged). Zero new Cargo crates in `Cargo.lock`.

---

## 1. End-to-End Pipeline Mapping

```text
OS Events (WinEvent / SMTC / Tray / Skins / Pointer / Keyboard / Timer / OLE Drop)
   │  src/desktop/mod.rs
   ▼
Application State
   │  inv_island::Island (src/lib.rs, src/timer.rs, src/interaction.rs) + Controller (src/desktop/controller.rs)
   ▼
Content Measurement & Target Scene
   │  layout::build_scene (src/desktop/liquid/layout.rs) + LayoutHysteresis -> LiquidScene
   ▼
Motion & Surface-Tension Engine
   │  PhysicsEngine (src/desktop/liquid/physics.rs) -> MotionSnapshot
   ▼
Implicit SDF Geometry
   │  SdfShape::from_snapshot (src/desktop/liquid/sdf.rs) -> C1 distance, normals & dual-bubble interior spans
   ▼
Single-Pass Optical Material Compositor
   │  material::render_liquid (src/desktop/liquid/material.rs) + paint::text_mask / scratch batch (src/desktop/paint.rs)
   ▼
Native Windows Presentation, Input & UIA
   └─ paint::submit_pixels (ULW_ALPHA) + LiquidHost::hit_test / tab_elements + accessibility::publish_liquid
```

---

## 2. Frozen Cross-Module Interfaces (Wave 2)

### A. Shared Enums & Identities (`src/desktop/panel.rs` & `src/desktop/liquid/types.rs`)
1. `panel::Action::ContextMenu`:
   - `Button::name()` -> `"More options and navigation"`
   - `Button::caption()` -> `"More"`
   - Handled in `LiquidHost::activate_focused()` / `release()` and `mod.rs` to toggle the progressive-disclosure context drawer (`context_open`). Non-liquid `Controller::dispatch_action` ignores it (`_ => None`).
2. `liquid::types::ElementId::ControlBrightnessIcon`:
   - Emitted in `layout::build_controls_card` ahead of `ControlBrightness` so Volume and Brightness slider tracks share horizontal alignment (`Controls` icon column = `rect.x + pad`, track `x = rect.x + pad + 34.0`).
3. `liquid::types::ElementId::CompletionCheck` & `CompletionLabel`:
   - Completion states (`build_complete` and `music_completion`) **MUST** use `ElementId::CompletionCheck` (never reuse `ElementId::FocusIndicator` from the detaching/merging secondary timer bubble) anchored safely inside `Primary`.

### B. SDF Fast-Path Contract (`src/desktop/liquid/sdf.rs`, Owner: Agent 3 -> Consumer: Agent 2)
```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InteriorSpans {
    pub primary: Option<(f32, f32)>,
    pub secondary: Option<(f32, f32)>,
}

impl SdfShape {
    /// Returns disjoint horizontal DIP intervals inside `primary` (`primary_weight == 1.0`)
    /// and `secondary` (`secondary_weight == 1.0`) where `eval(x, y).distance <= -min_depth`.
    pub fn interior_spans_x(&self, y_dip: f32, min_depth: f32) -> InteriorSpans;

    /// Signed distance only (`< 0` inside, `> 0` outside) without normalizing gradients.
    #[inline]
    pub fn eval_distance(&self, x_dip: f32, y_dip: f32) -> f32;

    /// Combined active row bounding X interval across primary/secondary/bridge for pruning.
    pub fn active_row_x_bounds(&self, y_dip: f32, margin_dip: f32) -> Option<(f32, f32)>;
}
```
- Existing `SdfShape::single_interior_span_x` remains intact (or delegates to `interior_spans_x(y_dip, min_depth).primary`) so existing tests keep compiling cleanly.

### C. Motion Zero-Churn Contract (`src/desktop/liquid/physics.rs`, Owner: Agent 3 -> Consumer: Agent 4)
```rust
impl PhysicsEngine {
    /// Updates pointer optical/hover/press spring targets without running `reconcile_elements`.
    pub fn sync_pointer_only(
        &mut self,
        pointer: PointerState,
        skin: &Skin,
        reduced: bool,
        now_ms: f64,
    );

    /// Refills an existing `MotionSnapshot` buffer in-place to reuse outer `Vec` capacity.
    pub fn snapshot_into(&self, out: &mut MotionSnapshot);
}
```

### D. Graphics & Cache Contract (`src/desktop/liquid/material.rs` & `src/desktop/paint.rs`, Owner: Agent 2)
1. **Settled-Target GDI Keying:** `draw_label_text` keys `TEXT_CACHE` by the logical/target rect size (`element.bounds`) rather than transient `scale` / `press_compression`, using CPU nearest/bilinear resample+composite during emergence/press so `EMERGE_INITIAL_SCALE` (`0.92 -> 1.0`) causes **zero GDI cache misses**.
2. **Digit Atlas / Batched Text Misses:** Repeating timer/clock glyphs (`'0'..'9'`, `':'`, `'-'`) use pre-cached glyph masks or batched scratch DIB creation (`gdi_post == 1` always at rest, `0` leaked GDI handles).
3. **ArtOverlay Weak Cache:** `LIQUID_CACHE` caches pre-laminated artwork/placeholder BGRA overlays keyed by `Weak<[u8]>` + pixel dimensions/theme tokens, purged immediately when covers change or `clear_caches()` runs.
4. **Telemetry Population:** `render_liquid_profiled(...)` (or internal `PaintProbe` helper called by `LiquidHost::draw`) populates `text_us`, `backdrop_us`, `shapes_us`, `ink_us` accurately alongside `raster_us` during `--features profile` runs.

### E. Honest Controls & Accessibility Contract (`layout.rs`, `bridge.rs`, `accessibility.rs`, `mod.rs`, Owner: Agent 4)
1. **No Fake Interactive Controls (`#08.E`):**
   - `MediaProgress`, `ControlVolume`, `ControlBrightness`, `ControlMute`, and `ControlDevice(0..2)` emit **`action: None, enabled: false`** (no thumb on unbacked sliders, no `IDC_HAND`, no Tab stop, no UIA `InvokePattern`) until real OS write adapters are implemented.
   - Real interactive controls on `Controls`: **`OpenMixer`** (`ControlMixer`) and **`OpenBluetooth`** (`ControlBluetooth`).
2. **Authoritative `--liquid` Focus & UIA:**
   - When `liquid_enabled()`, keyboard `Tab`/`Shift+Tab`, `Enter`/`Space`, `Ctrl+Tab`, `Escape`, and arrow/card actions route solely through `LiquidHost` (never falling back to stale legacy `w.ui.panel` buttons).
   - `LiquidHost::uia_buttons()` includes both `enabled: true` interactive controls (`Action::ContextMenu` included) **and** disabled controls (`IsEnabled = false`) consistently with non-liquid UIA, ordered logically left-to-right, top-to-bottom (`FocusActionPrimary` before `FocusActionSecondary`).
3. **Skin Wiring:** `skin.interaction.hover_delay` (`ENTER`) and `collapse_delay` (`LEAVE`) drive dwell/leave timers via `interaction.rs` / `Controller` while preserving `250 ms` / `400 ms` defaults.

---

## 3. Acceptance Gates

1. Zero regressions in non-`--liquid` paths (`cargo test --offline --locked`, `--features skydive`, `--features profile`, `desktop::shelf::tests` outside AppContainer sandbox).
2. `cargo fmt --check`, `git diff --check`, and `cargo clippy --all-targets --offline --locked --features skydive,profile -- -D warnings` pass with `0` warnings.
3. `--liquid` frame `total_ms` p95 improved substantially toward `<= 6.94 ms` (`96/120/144 DPI` measured identically via private-desktop `--features profile`), `alloc_kb` spikes eliminated, `0.0%` idle CPU, `0` idle redraws, `1` GDI handle.
4. Tightened pixel/SDF containment assertions pass across all 8 states, `96–192 DPI`, and all `552` journey frames, with refreshed sheets + paired Before-vs-After visual proof reviewed by Agent 1.
