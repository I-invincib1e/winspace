# Phase 3 Architecture Decisions

## ADR-01 · Keep CPU Multi-Primitive SDF + `ULW_ALPHA` Over DirectComposition / D3D11
- **Context:** At `120 DPI` (`125%`) and `144 DPI` (`150%`), `dd121c8` measured frame `p95` at `10.94–11.46 ms` and `13.63–13.79 ms` (`raster_ms` p95 `9.91–12.64 ms`), above `6.944 ms` (`144 Hz`), while `windows 0.62.2` features for `Direct2D`/`Direct3D11`/`DirectComposition`/`Dxgi` exist in local cache (`Cargo.lock`).
- **Decision:** Retain CPU SDF + `UpdateLayeredWindow` (`ULW_ALPHA`) and execute targeted CPU optimizations in `material.rs`, `paint.rs`, `sdf.rs`, and `physics.rs`.
- **Rationale & Trade-offs:** DComp swapchains hit-test rectangularly and cannot preserve continuous liquid smooth-union bridges plus transparent `10–15 px` click-through split gaps across two bubbles without multi-HWND orchestration or `SetWindowRgn` races; GPU contexts add `~15–35 MiB` working set vs `1.87 MiB` idle USS and diverge on unswitched `CreateDesktopW` test desktops. Wave 1 profiling proved >70% of `--liquid` `raster_ms` tail comes from avoidable CPU work: uncached `GDI text_mask` churn on `scale < 1.0`, uncached per-frame artwork resampling, per-pixel cursor spotlight `exp()`, and missing secondary/rounded-chord SDF interior spans.

## ADR-02 · Enforce `#08.E` Non-Fake Controls for Unbacked System Sliders
- **Context:** Agent 4 confirmed `Controller::dispatch_action` ([controller.rs](../../src/desktop/controller.rs#L415)) routes `Action::Seek`, `Volume`, `Mute`, `Brightness`, and `OutputDevice(_)` to `_ => None`, whereas `layout.rs` emitted them as clickable (`IDC_HAND`, `Tab`-focusable, thumb-bearing) UI elements.
- **Decision:** Render unbacked meters (`MediaProgress`, `ControlVolume`, `ControlBrightness`, audio device chips) cleanly as read-only live status indicators (`action: None, enabled: false`, no thumb) paired with genuinely working `OpenMixer` and `OpenBluetooth` Windows Settings shortcuts until native CoreAudio/WMI/SMTC-Seek write adapters are built.

## ADR-03 · Authoritative `LiquidHost` Focus & UIA Pipeline
- **Context:** Under `--liquid`, `desktop/mod.rs` built legacy `Panel` side-by-side and fell back to `w.ui.selected()` on `Enter`/`Space`, causing invisible focus after `Ctrl+Tab`, `Escape` on the `⋯` drawer, and missing UIA nodes for `⋯` (`Action: None`) and disabled controls.
- **Decision:** Expose `Action::ContextMenu` in `panel.rs` for UIA/Tab/Invoke parity, emit disabled controls to UIA (`IsEnabled = false`), keep `LiquidHost` authoritative for `--liquid` keyboard focus traversal/activation, and preserve `Panel` untouched for `0.1` / `--cards`.

## ADR-04 · Low-Opacity Shadow Attenuation & Dedicated Completion Identity
- **Context:** Visual inspection (`DESIGN.md` & Agent 5 frame inspection) found two systemic visual defects: (1) full-strength dark drop shadow under low-opacity text produces charcoal bruises (`150–180 ms`, `00.65 s`, `08.12 s`), and (2) `music_completion` reused `ElementId::FocusIndicator` from the detaching secondary bubble, pulling `✓` outside the primary pill border during merge (`frame 364/369`).
- **Decision:** Scale text shadow quadratically with `opacity` (suppressed cleanly below `0.55` opacity) and use `ElementId::CompletionCheck` anchored inside `Primary`, retiring `FocusIndicator` strictly inside the merging secondary bubble.

## ADR-05 · Space-Gated Completion Emergence & `check-liquid` Shutdown Flushing
- **Context:** At `120` & `144 DPI`, `Done` (`FocusActionPrimary`) finished its vertical entrance glide invisibly behind `opacity = 0` before `min_shell_height` opened (`70 DIP`), and `Test-Merge` skips UIA samples while `BoundingRectangle` resizes during secondary merge (`0..~300 ms`), leaving zero pixel motion once `BoundingRectangle` stabilized (`< 2.0 DIP` re-arm gate in `physics.rs` still missed occasionally at `120 DPI`). In addition, un-flushed `StandardInput` before `WaitForExit(3000)` intermittently produced non-zero shutdown status.
- **Decision:** Keep expanded player labels pixel-locked during splits, initiate a `14 DIP` downward emergence glide in `ElementTrack::update_space_gate` whenever room opens for space-gated `FocusActionPrimary | FocusActionSecondary` with `opacity <= RETIRE_OPACITY_CUTOFF`, and flush stdin + emit exit/stderr diagnostics on failure in `tools/check-liquid.ps1`.
- **Verification Summary (Wave 6 Final):** Full post-edit private-desktop `check-liquid` passed at all three DPIs:
  - `96 DPI` (`1129` frames): `10 px` gap, `56` UIA samples (`2` Done rects), `total_ms p50=2.003 / p95=3.006 / max=6.681`, `0/1129 > 6.94 ms`, `text_us p50=3 / p95=5`, `alloc_kb p50=0.42 / p95=3.29`.
  - `120 DPI` (`1036` frames): `12 px` gap, `37` UIA samples (`2` Done rects), `total_ms p50=3.234 / p95=5.504`, `25/1036 > 6.94 ms`, `text_us p50=3 / p95=7`, `alloc_kb p50=0.42 / p95=5.83`.
  - `144 DPI` (`1114` frames): `15 px` gap, `51` UIA samples (`2` Done rects), `total_ms p50=3.831 / p95=5.315 / max=6.693`, `0/1114 > 6.94 ms`, `text_us p50=3 / p95=5`, `alloc_kb p50=0.42 / p95=7.66`.
