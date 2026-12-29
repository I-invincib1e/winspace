# INV Island decisions

## Phase 4 (Experimental --liquid) · 28 December 2026 · Liquid Glass architecture, SDF morphing & shared-element transition pipeline

Added an experimental opt-in presentation and interaction layer behind `--liquid` (`src/desktop/liquid/`), preserving default `0.1`, `--cards`, and `--test-focus-5m` code paths untouched. See [the Liquid Audit](LIQUID-AUDIT.md).

- **CPU Multi-Primitive SDF + `UpdateLayeredWindow` (`ULW_ALPHA`):** Selected polynomial smooth-union SDF geometry ([sdf.rs](../src/desktop/liquid/sdf.rs)) + CPU optical glass shading ([material.rs](../src/desktop/liquid/material.rs)) over DirectComposition/Direct2D or desktop screen capture. This preserves exact per-pixel `alpha == 0` click-through at corners and across separated Music + Focus islands, requires zero new Cargo crates (`Win32_System_Registry` added to existing `windows-sys` features for `EnableTransparency`), keeps idle GDI handles at `1`, avoids continuous desktop capture, runs identically in headless tests and private Win32 desktops, and degrades cleanly to a high-contrast opaque surface when transparency is disabled or contrast falls below 7:1.
- **Root-Cause Fix for 60–120 ms Transition Defects:** Replaced dual-`Panel` layer crossfading (`Geometry::layer_origin`, where compact views pinned to the bottom edge collided with expanded top-pinned views during `0.35..=0.65`) with persistent `ElementId` identities ([types.rs](../src/desktop/liquid/types.rs)), content-measured layouts + hysteresis ([layout.rs](../src/desktop/liquid/layout.rs)), analytical damped spring physics ([physics.rs](../src/desktop/liquid/physics.rs)), and single-pass space-gated rendering ([material.rs](../src/desktop/liquid/material.rs)). Every element draws at most once per frame.
- **Progressive Disclosure & TOML Skin Extensions:** Replaced the permanent bottom text bar with a compact icon dock and `⋯` contextual disclosure drawer (`Quick Hide`, contextual note Clipboard buttons, theme/skin reload compatibility), while adding validated `[material]`, `[motion]`, `[geometry]`, and `[interaction]` sections to [skin.rs](../src/skin.rs) with backward-compatible defaults.
- **Measured Private-Desktop Performance (`--features profile`, `120 DPI`, Obsidian, 20 Music+Focus cycles):** Eliminating the startup opening sweep (`initial_boot` snap in [bridge.rs](../src/desktop/liquid/bridge.rs)) cut idle redraws from `91` to `0` (`0.0%` idle CPU). Reusing `LiquidHost.pixel_scratch`, hoisting 1D horizontal/vertical Gaussian ambient & glaze LUTs (`GLASS_LUTS`), skipping zero-alpha margin loops, and adding an exact single-bubble interior fast path (`SdfShape::single_interior_span_x`) reduced per-frame heap allocations from `403.15 KB` to `55.53 KB` p50 (`718.40 KB -> 73.68 KB` p95), total frame time from `7.99 ms` to `5.94 ms` p50 (`16.99 ms -> 11.67 ms` p95), raster time from `7.22 ms` to `5.25 ms` p50 (`15.90 ms -> 10.68 ms` p95), and frame interval p95 from `21.65 ms` to `15.08 ms` (`7.59 ms` p50), at `2.562 MiB` idle / `6.523 MiB` post-workload private working set and `1` GDI handle (`standard` baseline on the same host/session: `2.145 / 2.508 MiB` USS, `2.265 ms` p50 / `3.536 ms` p95 `total_ms`, `7.856 ms` p95 interval).

## Phase 3 · 28 December 2026 · Phase 2 closed; Option C lean assistant spec

Invi considered Phase 2 complete (`5fb8fbb`) and directed moving to **Option C** with a lean specification before writing code, structured for **4 parallel agents**. See [OPTION-C-SPEC.md](OPTION-C-SPEC.md).

- **Zero new Cargo crates:** Gate everything under `--features assistant` using only already-cached `windows` `0.62.2` (`Win32_Media_Audio`, `Media_SpeechSynthesis`, `Win32_Graphics_Dxgi`, `Win32_Graphics_Direct3D11`, `Win32_Networking_WinHttp`, plus existing UIA/imaging/GDI/OLE) and `windows-sys` `0.61.2` (`Win32_UI_Input_KeyboardAndMouse`), with dedicated worker threads + `mpsc` instead of an async runtime.
- **Frozen v1 scope (~1,400–1,800 LOC target):** Explicit push-to-talk WASAPI capture (`<= 30 s`), on-demand DXGI/GDI screen capture (`<= 1280 px` JPEG excluding INV Island's HWND), foreground UIA tree (`<= 40` nodes, passwords redacted), typed `SendInput` actions + click-through mint target reticle, minimal RFC-8259 JSON + WinHTTP OpenAI-compatible/Gemini providers, and `PolicyEngine` approval gate (`Observe` / `Confirm` / `Blocked`) + `Esc` abort. No always-on mic, background screenshot polling, arbitrary shell execution tool, or disk chat history.
- **4-agent partition:** Coordinator defines Cargo features and `src/assistant/mod.rs` first; then 4 parallel agents build `voice.rs`, `vision.rs`, `control.rs` + `overlay.rs`, and `json.rs` + `provider.rs` + `policy.rs` on disjoint files before UI card integration.

## Phase 2 · 28 December 2026 · Opt-in workspace cards (`--cards`: Activity, Controls, Shelf, Notes)

Invi chose to build out the opt-in `--cards` workspace ([P2-4-cards.md](milestones/P2-4-cards.md)), adding **File Shelf**, **Quick Note**, compact jump chips, and a transient **Media Pulse** HUD alongside **Activity** (`Quick Hide`) and **Controls** (`Volume mixer` / `Bluetooth`). Launch without `--cards` and `--test-focus-5m` retain the original `0.1` layout.

- **File Shelf (`src/desktop/shelf.rs`):** Registers an apartment-threaded OLE `IDropTarget` (`RegisterDragDrop`) accepting only a single regular local file reference (`CF_HDROP`) on a fixed drive (`GetDriveTypeW == 3` and `\Device\HarddiskVolume`), rejecting UNC/device/relative paths, reparse points, offline files, shortcuts, and directories. **Reveal** selects the item in Explorer via `SHOpenFolderAndSelectItems` without shell execution, and shelf actions are guarded by `shelf_revision`.
- **Quick Note & Clipboard (`src/desktop/clipboard.rs`, `src/lib.rs`):** Keeps an in-memory 2,000-byte UTF-8 scratchpad with caret navigation (`NoteEdit`), explicit button-driven **Paste** / **Copy** / **Clear** (no clipboard listeners), and an `ACQUIRING_FOCUS` guard in [mod.rs](../src/desktop/mod.rs) so reentrant `WM_KILLFOCUS` during `SetForegroundWindow`/`SetFocus` never aborts keyboard/note entry. Both **Shelf** and **Notes** wipe on `Event::Locked(true)` and `Event::Exit`.
- **UIA transition retry (`tools/check-m4-uia.ps1`):** When a compact media button retires mid-`FindAll` during the `180 ms` transition (`ControlType` and `BoundingRectangle` uncached `null`), `Wait-PanelAction` retries within its `1.2 s` window instead of failing immediately.

## Phase 2 · 28 December 2026 · P2.3 stall diagnosis, CPU mask/artwork caching and frame anchoring

Per-frame GDI font churn (`CreateFontW`/`DeleteObject`) caused up to `35–88 ms` stalls and ~`1.1 ms` median text overhead, while repeated album-art lamination, redundant `Timer` ring `atan2` calls, and per-pixel control shading dominated `shapes_us` (`1.1–2.4 ms`). To remove both without keeping GDI objects alive at rest:

- **CPU text mask cache (`TEXT_CACHE`):** [paint.rs](../src/desktop/paint.rs) caches up to 32 8-bit glyph masks per DPI (stack `[u16; 128]` UTF-16 buffer, batch `FontBatch` + compact scratch DIB on misses only, `gdi_post = 1` always). Omitting the full-surface text DIB on cache hits dropped median `text_us` to `2–4 µs` (`0` text allocations) and `surf_us` by ~35% in [paired trials](evidence/phase2/p2-3-text-paired.json).
- **Weak-keyed artwork cache (`ART_CACHE`):** [raster.rs](../src/desktop/paint/raster.rs) caches `cover_tones` and pre-laminated cover/placeholder overlays keyed via `Weak<[u8]>` so released media covers are purged immediately (`prune_dead`), alongside `paint::clear_caches()` on hide, lock, suspend, and exit.
- **Controls, symbols, and Frame-1 anchor:** `Raster::control` hoists per-row fills/alphas and exits early on disabled buttons; `Raster::symbol` gates `Timer` progress `atan2` to a single evaluation inside the ring annulus. `message_loop` in [mod.rs](../src/desktop/mod.rs) captures `dispatch_start` before a rest-to-motion message and schedules Frame 1 with `next_grid_deadline`, removing the `12–14 ms` Frame-0 latency offset. The per-frame output DIB surface stays uncached so rest GDI handles remain `1`. See [P2.3 notes](milestones/P2-3-optimize.md).

## Phase 2 · 27 December 2026 · P2.1 profiling baseline & post-P2 assistant direction

Opt-in profiling lives behind `--features profile` ([src/desktop/profile.rs](../src/desktop/profile.rs)) and stays inactive unless `--profile` is passed on the CLI, keeping normal `0.1` release builds free of `#[global_allocator]` or timing overhead.

The [P2.1 baseline](milestones/P2-1-profile.md) established on Windows 11 (`1920 × 1080 @ 144 Hz`, `125%` native scale, Balanced power) showed:
- **Budgets met at rest:** `42.62 ms` median startup, `0.013–0.026%` idle CPU, `1.29–1.38 MiB` median USS (`2.13 MiB` peak across 100 expansions), and `1` GDI handle at rest before and after 100 expansions (`8` peak).
- **Motion misses on the full Media+Focus+Cover layout:** Idle transitions (`96×28 ↔ 372×76`) held `13.98 ms` p95 (`0` over `16.7 ms`), whereas `264×36 ↔ 372×144` with cover artwork hit **`16.86 ms` p95** (`46/808` > `16.7 ms`) at `125%` and **`22.00 ms` p95** (`99/364` > `16.7 ms`) at `150%`.
- **Ranked render cost at `372×144` (`125%`, `5.30 ms` median / `7.04 ms` p95):** CPU rasterization (`3.55 ms`, **`67.0%`** — `backdrop` `1.92 ms` + `shapes` `1.30 ms`), GDI text (`0.89 ms`, **`16.7%`**), per-frame DIB/DC allocation (`0.33 ms`, **`6.2%`**, with `66.4 ms` max tail spike), and `UpdateLayeredWindow` (`0.21 ms`, `4.0%`), combined with the post-render relative `10 ms` waitable timer in [mod.rs](../src/desktop/mod.rs).

**Sequencing:** Complete Phase 2 (`P2.2` motion/scheduling, `P2.3` bottleneck optimization, `P2.4–P2.5`) first. After Phase 2 completes, implement full native Rust voice + vision + desktop control (`Option C` — WASAPI audio, GDI/DXGI capture, `SendInput` + UIA, cursor overlay, and `PolicyEngine` approval gate with model-agnostic providers) as INV Island's built-in Skydive.

## Phase 2 · 25 December 2026 · Skydive tray pilot

Invi chose Skydive as the sole assistant shortcut and verified the [live tray action](milestones/P2-skydive.md). Commit `611b088` keeps it behind the `skydive` Cargo feature. Windows resolves one installed application identity on demand. The island sends no prompt, reads no clipboard and creates no assistant history. An explicit launch may change focus. The original music and timer controls retain their editor-focus contract.

Next, measure animation and rendering costs before adding more controls. Compare [Phase 2 experiments](PHASE-2.md) against the unchanged RC3 evidence. Treat the [manual coding-with-music pass](RC3-acceptance.md) as owner evidence alongside the earlier test logs.

## M5 · RC3 · Rendering and compatibility

The [RC3 visual review](milestones/M5-rc3-ui.md) retains the artwork-tinted surface from the UI upgrade. Obsidian uses a dark, slightly translucent backing and light on its perimeter. The renderer derives the tint from local cover pixels and never captures the desktop. Monochrome stays opaque and grayscale. A custom foreground/background pair below 7:1 also uses a solid backing, while the existing 4.5:1 validation rule for skin files stays unchanged.

The [renderer](../src/desktop/paint/raster.rs) computes the horizontal and vertical light falloff separately. The geometry and button rectangles still drive both drawing and input. Glow, focus and text passes cannot turn fully transparent pixels into click targets. The [timer](../src/timer.rs) carries its interval through pause and resume so the progress arc can distinguish a new five-minute extension from five minutes remaining in a regular session.

## M5 · RC2 · Hover, accessibility and isolated verification

Apply a pointer reversal before committing a pending hover resize. The [window](../src/desktop/mod.rs) checks the live cursor target when handling mouse messages and before an update can commit the pending transition. Re-entering before an old leave arrives re-arms tracking. The 250 ms entry and 400 ms departure delays are unchanged. The [controller](../src/desktop/controller.rs) remembers an existing pointer pin when keyboard or accessibility focus enters the panel. Losing temporary focus releases the focus outline but leaves that pin intact. Escape, an outside click or another body click can still dismiss the panel.

The [accessibility check](../tools/check-m4-uia.ps1) observed `ElementNotAvailableException` when inspecting a replaced button. Invoke queues an action. Its return alone does not establish that the UI has published the next set of controls. The check now waits for retirement of the invoked element, reads a cached set of properties and requires the correct next enabled action. Both waits are bounded. No action is invoked twice to recover from a timeout.

The [private desktop harness](../tools/private-m5.py) creates a temporary Windows desktop, checks that it is separate from the input desktop and never switches to it. Its `--test-desktop` launch permits a missing Explorer tray. The `--test-focus-5m` flag selects a five-minute start action with matching display and accessibility labels. Real elapsed time still drives countdown and completion. Ordinary launches keep the tray requirement and 25-minute start. [RC2 results](milestones/M5-portable-release.md) distinguish thread focus from system foreground and frame submissions from monitor presentation.

## M5 · 25 December 2026 · Portable build and animation timing

The [packaging script](../tools/package-m5.ps1) builds the x64 MSVC target with a static C runtime and checks the archive after extraction. A normal release build on this host depended on `VCRUNTIME140.dll`. The explicit target keeps the packaging flags off build scripts. The ZIP contains a launch and removal guide, the executable, reference skins, dependency notices and file hashes. The adjacent ZIP checksum identifies the exact package. These checks do not authenticate the publisher. Keep this unsigned candidate local until [release acceptance](milestones/M5-portable-release.md) is complete.

The first development pilot measured 692 intervals during 30 expansion and collapse cycles. A nominal 15 ms window timer delivered a **26.356 ms p95**, with seven gaps over 33 ms. The [UI loop](../src/desktop/mod.rs) now arms a high-resolution one-shot timer during motion and waits for messages at the same time. An unavailable timer falls back to a timed message wait. Animation uses a monotonic clock with submillisecond resolution. The focus timer still uses sleep-inclusive uptime. Idle windows wait for input and model deadlines without a frame timer.

Repeating the pilot on the same machine gave **12.384 ms p95** across 960 intervals, with no gap over 33 ms. These were separate development binaries. The [release benchmark](../tools/benchmark-m5.py) measures the extracted build separately. Its optional `--trace-frames` stream contains only the successful submission time, dimensions and motion flag. It measures application submissions, so it cannot establish the monitor's actual presentation cadence.

## M4 · 24 December 2026 · Local skins and assistive technology

The tray selects one of two fixed skin folders. A small local `active.txt` file remembers that choice. The [skin parser](../src/skin.rs) uses a strict TOML schema and calculates readable colours before publishing a complete skin. The [loader](../src/desktop/skins.rs) watches the directory tree so renaming a replacement file into place works. It waits for 140 ms of quiet before reloading. The UI swaps a validated snapshot from the worker’s channel. An invalid edit only updates the diagnostic. Restore keeps numbered backups of modified Obsidian files.

The [UI Automation provider](../src/desktop/accessibility.rs) uses the same buttons and drawing transform as pointer input. It publishes screen rectangles and action names. A retired button or prior media generation cannot invoke its replacement. The provider passes control IDs to the UI thread and releases its lock before notifying Windows. A refused focus request leaves the control available for a following Invoke.

Read Windows client-area animation preferences on startup and settings changes. Reduced motion takes precedence over the skin duration and immediately completes an active transition. See the [M4 results and limitations](milestones/M4-skins-accessibility.md).

## M3 · 24 December 2026 · Windows sessions and visibility

The [media adapter](../src/desktop/media.rs) owns the Windows session manager and event registrations on one multithreaded WinRT worker. Windows callbacks queue events. Replacing a selection releases its old registrations. A command carries the displayed generation, and the adapter reads current capabilities and compares the selected COM object again at dispatch. This protects against selection changes while a click is queued. The player’s playback event determines the new indicator.

The [decoder](../src/desktop/media/artwork.rs) takes ownership of the Windows properties, crops and scales the cover to 96 × 96 pixels, and returns shared BGRA bytes. The session generation changes with the player and the revision changes with the track. Both the adapter and UI check the pair. The UI never opens a thumbnail stream. Only the adapter can notify the window. Destruction stops the adapter and joins its thread while a slow decoder loses its return channel. No artwork is written to disk.

The [window](../src/desktop/mod.rs) tracks foreground client bounds against the primary monitor, uses the monitor’s work area and receives DPI, display, lock and power messages. Lock and suspend remain separate until both clear. The timer keeps its original sleep-inclusive deadline. The window is hidden during suppression so hit testing reaches the underlying application. See the [measurements and hardware checks still open](milestones/M3-windows-integration.md).

## M2 · 24 December 2026 · Interactive Windows host

Keep the M1 model as the source for view selection, countdowns and deadlines. The [Windows host](../src/desktop/mod.rs) schedules the next model deadline, the next clock minute when idle and short frame updates during a resize. The [panel](../src/desktop/panel.rs) defines control positions and tab order. The tray’s Mock media toggle makes all compact views reachable.

The initial animation changed the window region and size in two calls. A desktop check caught a corner intercepting input as the size changed. The [renderer](../src/desktop/paint.rs) now submits the GDI bitmap, position, size and opacity together through `UpdateLayeredWindow`. Zero-alpha corners pass clicks through. Drawing and pointer checks share the same scaling and centring during the 180 ms transition. See the [replay and results](milestones/M2-interactive-island.md).

Passive pointer controls preserve editor focus. Choosing Keyboard controls explicitly activates the island. The host remembers the last application window across the tray popup, returns focus on Escape and respects an intervening switch to another application. Mouse button notifications run while pinned so the original outside click reaches its destination.

## M1 · 24 December 2026 · Completion timing

Use elapsed time that includes sleep. A running session stores an absolute deadline. Pausing stores the exact remaining duration. The view rounds up to whole seconds so the last fraction of a second still displays 00:01.

An expired timer enters a pending state. The first visible dispatch emits its identifier once and starts an eight-second alert. A later hide keeps the original deadline. Returning after that deadline shows the completion mark until acknowledgement. Done and +5 apply only to the matching completion. A second click from a previous alert cannot extend or dismiss a newer session.

The [deterministic replay](milestones/M1-state-model.md#replay-a-hidden-completion) records the first-reveal interpretation from the roadmap. While hidden, the model schedules expiry or timed return and skips per-second countdown updates.

## M0 · 24 December 2026 · Native Windows probe

Use a Rust Win32 popup with a native rounded region and GDI drawing as the initial renderer. The [M0 desktop evidence](milestones/M0-window-experiment.md#windows-results) demonstrates the required passive focus and hit testing on the primary display at 125%.

- `WS_EX_NOACTIVATE`, `SW_SHOWNOACTIVATE`, `SWP_NOACTIVATE` and `MA_NOACTIVATE` keep pointer actions from taking the editor's keyboard focus.
- `SetWindowRgn` gives Windows one shape for drawing and hit testing. Windows owns the region after a successful call. The probe releases it if the call fails.
- One message loop, two hover timers and a small paint module cover M0. Drawing uses synthetic data and occurs on paint requests. The prototype resizes instantly. The measured private working set was 1.21 MiB in a single sample.

The production decision depends on further evidence. Recompute geometry and input regions on display and DPI changes for R8. For R10, test an explicitly activated keyboard mode, focus restoration and accessible names for the custom-drawn actions. Compare Direct2D/DirectComposition and Slint with the same replay if animation quality, input alignment or accessibility proves inadequate. Both alternatives remain unevaluated.
