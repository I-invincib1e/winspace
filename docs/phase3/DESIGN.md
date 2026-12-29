# INV Island Phase 3 · Design & Interaction Specification (`--liquid`)

**Status:** Wave 1 Design Baseline · **Date:** 29 December 2026  
**Scope:** Visual system, interaction contract, state matrix, DPI geometry, typography, adaptive materials, motion choreography, accessibility, and honest visual critique guiding Waves 2–6.  
**References:** [PRD](../PRD.md) · [Liquid Audit](../LIQUID-AUDIT.md) · [RC3 Preview](../evidence/rc3/rc3-preview.png) · [P2 Motion](../evidence/phase2/p2-2-motion.png) · [P2 Cards](../evidence/phase2/p2-4-cards.png) · [Liquid Overview](../evidence/liquid/liquid-overview.png) · [Liquid Motion Sheet](../evidence/liquid/liquid-motion-sheet.png) · [Liquid Split Sheet](../evidence/liquid/liquid-split-sheet.png) · [Liquid Materials](../evidence/liquid/liquid-materials.png) · [Liquid 150% Journey](../evidence/liquid/journey/liquid-150.png)

---

## 0. Design Synthesis & North Star

INV Island occupies a uniquely constrained desktop niche: a **non-disruptive, glanceable floating capsule** anchored at the top-center of a Windows 11 workspace that must feel alive without ever stealing keyboard focus from an active editor or occluding browser tabs.

This specification synthesizes three external interaction lineages under Windows 11's Win32 layered-window architecture:

1. **Apple Liquid Glass (macOS Tahoe / iOS 26 HIG):**
   - **Functional separation:** Glass belongs strictly to the floating control chrome hovering above the desktop canvas, never competing with primary content inside apps.
   - **Optical behavior:** Real-time edge refraction, directional Fresnel rims, and pointer-responsive specular highlights treat the capsule as a cohesive optical lens rather than a flat alpha-blended box.
   - **Concentricity:** Nested controls, artwork thumbnails, and pills derive their corner radii proportionally from their outer enclosure (`r_inner = max(0, r_outer - inset)`) so curves share optical centers.
2. **Apple Dynamic Island & macOS Notch Utilities (*Alcove*, *Canopy*, *NotchPixel*):**
   - **Glanceable compact states** split cleanly when concurrent Live Activities coexist (Media + Focus), reserving full controls for deliberate dwell (`250 ms`) or click-pinning.
   - **Single-identity continuity:** Track title, artwork, and playback state remain continuous across Compact, Pulse, Split, and Expanded views—never crossfading two copies of the same label.
3. **Organic Metaball & Surface-Tension Physics:**
   - **Viscosity & pinching:** Polynomial smooth-union SDFs (`smin_poly`) model liquid cohesion. Expanding shells stretch and pinch cleanly at a critical separation threshold (`0.65..0.90`) into independent bubbles with an exact zero-alpha click-through gap.
   - **Zero-capture privacy constraint:** Because continuous desktop screen capture (`BitBlt`/`DXGI`) is barred by privacy and idle-CPU budgets, INV Island renders **internal optical refraction** driven by SDF normals and locally decoded album artwork rather than sampling underlying desktop pixels.

---

## 1. Visual Design System

### 1.1 Core Color Tokens (Obsidian Liquid Default)

`LiquidTheme::resolve` maps the bundled Obsidian skin (`#090A0C`, `#F6F7FA`, `#9BE5C9`) to calibrated dark optical glass tokens (stored internally as Win32 BGR `COLORREF`, listed below in standard `#RRGGBB` sRGB):

| Token | Hex (`#RRGGBB`) | Role | Contrast / Usage Rule |
|---|---|---|---|
| **Base Surface** | `#08090B` | Primary glass substrate (`base_surface`) | Rendered at `0.94` alpha in Adaptive Glass mode; `1.00` alpha in Opaque fallback. |
| **Secondary Surface** | `#121316` | Elevated control pills, shelf chips, note well, top gradient glaze (`secondary_surface`) | Blended `0.24 * (1 - v)^2` toward top edge and `+0.10` on hover acknowledgment. |
| **Primary Text** | `#F5F5F7` | Titles, active timer digits, clock, primary button text (`primary_text`) | Contrast against `#08090B`: **18.2 : 1** (exceeds 7:1 AAA). |
| **Secondary Text** | `#A1A1AA` | Artist name, inactive status, muted metadata (`secondary_text`) | Contrast against `#08090B`: **7.5 : 1**; avoid thin 11 DIP strokes at low alpha over bright cover tints. |
| **Accent** | `#93E8C9` | Mint focal accent: waveform bars, slider fills, focus ring, completion check, active CTAs (`accent`) | Contrast against `#08090B`: **13.5 : 1**. On solid accent pills (`Done`, `Start 25 min`), use `#08090B` dark ink (`contrasting_accent_ink`). |
| **Specular Highlight** | `#FFFFFF` | Fresnel rim, top specular glaze, pointer spotlight, active thumb (`highlight`) | Modulated at `0.02–0.52` alpha along SDF edges and key-light vectors `(nx + ny)`. |
| **Shadow** | `#000000` | Ambient + contact drop shadows, lower shell depth, text readability cast (`shadow`) | Used in dual-stage backdrop shadow (`7.0 DIP` ambient + `2.2 DIP` contact) and `0.30` text legibility cast in glass mode. |

### 1.2 TOML Skin Contract Compatibility

User skins in `%LOCALAPPDATA%/INVIsland/skins/<Name>/skin.toml` validate:
- **Required v1 sections:** `[palette]` (6-digit `#RRGGBB`, foreground/background contrast `>= 4.5:1`), `[layout]` (`radius` `0..32`, `offset_x`, `show_artwork`), `[motion]` (`duration_ms` `0..400`).
- **Optional `--liquid` extensions:**
  - `[material]`: `opacity` (`0.55..1.0`, default `0.94`), `tint_strength` (`0.78`), `edge_highlight` (`0.85`), `reflection_strength` (`0.65`), `glass_mode` (`adaptive | glass | opaque`, default `adaptive`), `shadow_strength` (`0.75`).
  - `[geometry]`: `minimum_width` (`92`), `maximum_width` (`420`), `padding` (`14`), `corner_curvature` (`0.88`), `bubble_spacing` (`10`), `surface_tension` (`0.65`).
  - `[interaction]`: `hover_delay` (`250 ms`), `collapse_delay` (`400 ms`), `proximity_response` (`0.75`), `split_activities` (`true`).
  - `[motion]` physics overrides: `stiffness` (`320.0`), `damping` (`28.0`), `mass` (`1.0`), `settle_threshold` (`0.25`), `reduced_motion` (`Option<bool>`).

### 1.3 Dark Optical Glass Rules

When `opaque_fallback == false`, each pixel inside `eval(x, y).distance <= 0` runs through a 6-stage optical glass pipeline:

1. **Vertical Glass Base:** Blend `base_surface` (`#08090B`) toward `secondary_surface` (`#121316`) near the top (`0.24 * (1 - v)^2`) plus hover-lift (`+0.10 * hover_ack`).
2. **Internal Dual-Lobe Ambient Light:** Two Gaussian lobes at UV `(0.14, 0.40)` and `(0.86, 0.66)` emit primary/secondary tones sampled from cover artwork (or muted accent fallback when no artwork is active). Clamped at `0.32` / `0.24` mix so dark text contrast never degrades.
3. **Normal-Offset Edge Refraction (`depth_dip < 5.0`):** Within `5.0 DIP` of the boundary, sample coordinates shift inward along the analytical SDF gradient `-(nx, ny) * rim_refract * 4.5 DIP`, amplifying edge chroma (`refract_boost <= 1.34`) to simulate thickened curved lens edges.
4. **Directional Top Glaze & Lower Depth:** Exponential top sheen (`exp(-7.5 * v)`) concentrated around `u = 0.24`, paired with lower-edge darkening (`smoothstep(0.68, 1.0, v) * 0.10`).
5. **Fresnel Specular Rim & Inner Return:** Top-left key light (`0.5 - 0.38 * (nx + ny)`) illuminates the outer `1.35 DIP` rim (`<= 0.52` strength) while an inner return bounce (`depth_dip < 4.0`) catches opposite-edge reflected light.
6. **Pointer Spotlight & Micro-Dither:** Within `96 DIP` (`d2 < 9216`), a `34 DIP` core / `48 DIP` rim spotlight tracks `pointer.scene_pos`; a `±0.75` LSB deterministic hash eliminates 8-bit banding across subtle dark gradients.

### 1.4 Opaque & High-Contrast Fallback Rules

`LiquidTheme::resolve` sets `opaque_fallback = true` automatically when **any** of the following holds:
- `[material].glass_mode == "opaque"`,
- Windows `EnableTransparency` registry value equals `0`,
- Foreground-to-background WCAG contrast `< 7.0` (stricter than the `4.5:1` loader floor to protect translucent surfaces), or
- Monochrome high-contrast preset (`#000000` / `#FFFFFF` with `accent == foreground`).

In `opaque_fallback`:
- **Opacity:** Forced to `1.00` (zero background bleed-through).
- **Surface Shading:** Solid flat `base_surface` with zero ambient artwork lobes, zero internal refraction, and zero text cast shadows (`shadow_on = 0.0`).
- **Crisp Perimeter:** `1.25 DIP` analytical hairline border in `primary_text` (`0.24` mix, rising to `0.69` in `accent` during drop-receptive or completion glow).
- **Solid Control Fills:** Subtle controls render solid `secondary_surface`; prominent controls mix `10–18%` foreground.

### 1.5 Concentric Geometry Rules

To maintain Liquid Glass geometric harmony, nested elements inside rounded surfaces must respect concentric radii:

$$r_{\text{inner}} = \max\left(r_{\min},\; r_{\text{outer}} - \text{inset}\right)$$

| Container | Outer Radius (`r_outer`) | Inset (`DIP`) | Target Inner Radius (`r_inner`) |
|---|---|---|---|
| Compact Music (`h = 36`) | `18.0` | `6.0` (artwork `24×24`) | **`12.0 DIP`** (Wave 2 upgrade from current tight radius) |
| Expanded Music (`h ~ 160`) | `~24.8` | `14.0` (artwork `52×52`) | **`10.8–12.0 DIP`** |
| Media Pulse (`h = 58`) | `~24.8` | `8.0` (artwork `42×42`) | **`14.0–16.0 DIP`** |
| Pinned Dock / Chips | `~24.8` | `14.0` | **`8.0–12.0 DIP`** (`ShelfChip` `8.0`, `NoteSurface` `10.0`) |

---

## 2. Interaction Specifications

INV Island enforces a strict **non-disruptive pointer contract**: the window carries `WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED`, ignores `WM_MOUSEACTIVATE` (`MA_NOACTIVATE`), and passes `alpha == 0` pixels natively through to Windows.

| Phase | Trigger & Timing | Visual & Physics Behavior | State / Focus Contract |
|---|---|---|---|
| **Approach (Proximity)** | Pointer enters `20 DIP` canvas margin (`CANVAS_MARGIN_DIP = 20.0`) | `proximity = (1 - max(dist, 0) / 20) * proximity_response`. Smoothly wakes Fresnel rim intensity (`+10%`) and pointer specular spotlight before contact. | Does **not** trigger expand timer (`ExpandingAt`), does **not** steal focus. |
| **Raw Contact** | Pointer crosses `sdf.distance <= 0` (`HoverZone::Primary` or `Secondary`) | Immediate `hover_ack` (`80–140 ms`, `k=680, c=47`) lifts top surface tone (`+0.10`), boosts edge highlight (`+18%`), enables `±1.5 DIP` micro-parallax. | Enters `ExpandingAt(now + 250 ms)`. Card must **not** jump open before dwell completes. |
| **Enter Dwell** | Pointer remains on surface for **`250 ms`** (`hover_delay`) | `Interaction::reconcile` transitions `ExpandingAt -> Hovered`. Outer glass expands first (`0.88x` spring), unlocking space-gated controls. | Editor retains keyboard focus. |
| **Hover Confirmation** | Pointer rests over an enabled interactive control (`LiquidHit::Control`) | Control receives hot-state fill (`Borderless`: `0.09` highlight tint; `Subtle`/`Prominent`: brighter top rim + `+0.08` lift). | UIA & pointer share identical `FRect` bounds clipped to SDF interior. |
| **Press Compression** | `WM_LBUTTONDOWN` on control (`pressed_hit = Some`) | Press spring (`k=1200, c=70`, **`~50–70 ms`**) compresses control bounds toward center (`scale = 1 - compression_depth * press_compression`, *Wave 2 target: `0.04` compression instead of current `0.07` to keep glyph masks crisp*). | Action fires only on matching `WM_LBUTTONUP` inside same control. |
| **Leave Grace** | Pointer exits surface (`sdf.distance > 0`) | If hovered (unpinned), enters `CollapsingAt(now + 400 ms)` (`collapse_delay`). If traversing the transparent `10 DIP` split gap between Primary and Secondary bubbles while `Expanded`, keep expanded state until `400 ms` grace expires. | Prevents flicker during sloppy mouse travel or split-bubble crossing. |
| **Interruption Reversal** | `Leave` during `ExpandingAt`, or `Enter` during `CollapsingAt` | Model cancels pending deadline immediately (`ExpandingAt -> Compact` or `CollapsingAt -> Hovered`). Analytical spring solver preserves current `(value, velocity)` and reverses seamlessly with **zero teleporting**. | Zero duplicate elements; retiring tracks resurrect in place by `ElementId`. |
| **Split Hover** | `MusicAndFocus` active with `split_activities = true` and `!pinned` | Hovering `HoverZone::Primary` expands **only** Music (`Secondary` remains `80–114×36` compact capsule). Hovering `HoverZone::Secondary` expands **only** Focus (`184–260×90`) while Music stays compact (`36 DIP` tall). | Independent zones prevent oversized double-expanded cards while glancing. |
| **Progressive Disclosure** | `BodyClick` on glass body (not on a control) | Pins island open (`Interaction::Pinned`) and unlocks the **icon dock** (`DockButton(0..3)` for Activity, Controls, Shelf, Notes) + `⋯` (`ContextMenuTrigger`). Clicking `⋯` opens the contextual drawer (`Hide 10 min`, plus Note `Paste / Copy / Clear` when on Notes). | Clicking outside (`OutsideClick`) or clicking body again unpins and collapses both context drawer and expanded shell. |

---

## 3. State Transition Matrix

Priority order (highest wins): **Manual Hide / Lock / Fullscreen Suppression** > **OLE File Drag-Over (`ShelfDrop`)** > **Focus Completion (`Alert` -> `Mark`)** > **Pinned / Hover Expanded** > **Compact Activity** > **Dormant**.

| ID | State | Surface Topology | Dimensions (`DIP`, `@100%`) | Visible Elements | Transitions & Triggers |
|---|---|---|---|---|---|
| **A** | **Dormant** (`View::Idle`) | Single capsule | `w`: `92–120` (content-driven), `h`: `28`, `r`: `14` | `DormantMark` (`Signal` icon), `DormantTime` (`HH:MM` `Clock`), optional `PrivacyDot(0..n)` | Hover `250 ms` or Click -> Expanded Focus prompt (`Start 25 min`); Media play -> **B**; Timer start -> Focus; Drag file -> **F (Drop)**. |
| **B** | **Compact Music** (`View::Music`) | Single capsule (`36` compact; `58` pulse) | Compact: `w`: `130–420`, `h`: `36`, `r`: `18`<br>Pulse (`media_pulse`): `w`: `170–420`, `h`: `58`, `r`: `~24.8` | Compact: `MediaArtwork` (`24×24`), `MediaTitle`, `MediaWaveform`, `MediaPlayback` (`28×28`)<br>Pulse: `42×42` artwork, `MediaTitle`, `MediaWaveform`, `MediaArtist`, `36×36` toggle | Hover `250 ms` / Pin -> **C**; Start focus -> **D** (Split) or Merged; Media stops -> **A**. |
| **C** | **Expanded Music** (`View::Expanded` + `Card::Activity`) | Single rounded card | `w`: `344–420`, `h`: `~128–196` (`+34` dock when pinned, `+32` context) | `MediaArtwork` (`52×52`), `MediaTitle`, `MediaArtist`, `MediaPrevious/Playback/Next`, timeline (`MediaElapsed`, `MediaProgress`, `MediaRemaining`), `Divider`, Focus prompt (`Start 25 min`), optional `DockButton(0..3)` + `⋯` | Leave `400 ms` (if unpinned) -> **B**; Click `Start 25 min` -> **D** (Split if unpinned, Merged if pinned); Click dock tabs -> **E / F / G**. |
| **D** | **Split Music + Focus** (`View::MusicAndFocus`, `!pinned`) | **Dual bubble** (`Primary` + `10 DIP` gap + `Secondary`) | Rest: Primary `w×36` + `10` gap + Secondary `80–114×36`<br>Hover Primary: Expanded Music (`w` capped so Secondary fits) + compact Focus<br>Hover Secondary: Compact Music + Focus `184–260×90` | Primary: Compact or Expanded Music (no focus row)<br>Secondary (compact): `FocusIndicator`, `FocusRemaining` (`25:00`)<br>Secondary (expanded): `FocusIndicator`, `FocusStatus` (`Focus`/`Paused`), `FocusRemaining`, `Pause/Resume`, `Cancel` | Pin (`BodyClick`) -> Merged Music+Focus card (`!split`); Timer expires -> **H (Merge)**; Cancel timer -> **B**; Media stops -> Focus capsule. |
| **E** | **Quick Controls** (`Card::Controls`) | Single card | `w`: `368–420`, `h`: `148–244` (brightness & devices conditional) | `ControlMute` (`28×28`) + `ControlVolume`, optional `ControlBrightness` (`details.brightness.is_some()`), up to 3 `ControlDevice(0..2)` chips, `ControlMixer`, `ControlBluetooth`, `ControlStats` (`CPU/RAM/Power`), `Divider`, Dock + `⋯` | Dock / `Ctrl+Tab` -> **C / F / G**; Outside click / `Esc` -> Collapse to active compact state (**A / B / D**). |
| **F** | **File Shelf & Drop-Receptive** (`Card::Shelf` / `ShelfDrop`) | Single card (`drop_receptive` glow on drag) | Shelf: `w`: `368`, `h`: `134–250` (0 items `56`, 1 item `42`, `2..8` items 2-col grid)<br>Drop: `w`: `~256–320`, `h`: `~68–76` | Header `Shelf n/8`, `ShelfPaste`, `ShelfClear`; empty `ShelfDropZone` or 2-col `ShelfChip` (`38 DIP`) + `ShelfRemove` (`×`); `Divider`, Dock + `⋯`. Drop state: `ShelfDropZone` + `accent` rim bloom (`drop_receptive = 1.0`). | OLE `DragEnter` from Explorer -> immediate `ShelfDrop` (`drop_receptive = 1`); Drop -> adds item & opens **F**; Lock/Exit -> wipes shelf. |
| **G** | **Quick Notes** (`Card::Note`) | Single card | `w`: `368`, `h`: `148–230` (surface `52–96 DIP` for 2–4 lines) | `NoteHeader` (`Quick note`), `NoteStatus` (`Clears on lock` / `N/2000` / `Esc to finish`), `NoteContent` (`NoteSurface` + caret), `Divider`, Dock + `⋯` (`Paste | Copy | Clear | Hide 10 min`) | Click `NoteContent` -> keyboard focus + edit mode; `Esc` -> end editing & restore previous app; Lock/Exit -> wipes note. |
| **H** | **Completion + Merge** (`View::Complete`) | Dual -> Single merge (if music) or Single alert | Alert: `w`: `~260–340`, `h`: `44`<br>Mark (after 8 s): `w`: `~120`, `h`: `32`<br>Music+Completion: stacked rows (`h`: `~92`) | Standalone Alert (`completion_glow = true`): `CompletionCheck`, `"Focus complete"`, accent `Done`, subtle `+5 min`.<br>After 8 s (`Mark`): `CompletionCheck`, `Done`.<br>With Music (`music_completion`): smooth-union merge (`280–420 ms`), Music top row + completion bottom row. | `Done` -> clears alert & returns to **A / B**; `+5 min` -> restarts 5:00 Focus timer (**D** or Focus); `8 s` timeout -> `Alert` compresses to `Mark`. |

---

## 4. Layout Measurements & DPI Scaling

### 4.1 Exact DPI Scaling Formulas

All internal coordinates in `layout.rs`, `physics.rs`, `sdf.rs`, and `bridge.rs` operate in **Scene DIPs** (device-independent pixels anchored at `(0.0, 0.0)` = horizontal monitor center + `offset_x`, `8.0 DIP` below screen top):

$$\text{px}(\text{dip}, \text{dpi}) = \text{dip} \times \frac{\text{dpi}}{96.0}, \qquad \text{dip}(\text{px}, \text{dpi}) = \text{px} \times \frac{96.0}{\max(\text{dpi}, 48)}$$

| Windows Scale | DPI | Scale Factor (`dpi/96`) | Top Anchor (`8 DIP`) | Canvas Margin (`20 DIP`) | Compact Pill Height (`36 DIP`) | Pill Corner Radius (`18 DIP`) | Split Gap (`10 DIP`) | Min Control (`28 DIP`) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **100%** | `96` | `1.00×` | `8 px` | `20 px` | `36 px` | `18.0 px` | `10 px` | `28 px` |
| **125%** | `120` | `1.25×` | `10 px` | `25 px` | `45 px` | `22.5 px` | `12–13 px` (`12.5`) | `35 px` |
| **150%** | `144` | `1.50×` | `12 px` | `30 px` | `54 px` | `27.0 px` | `15 px` | `42 px` |
| **175%** | `168` | `1.75×` | `14 px` | `35 px` | `63 px` | `31.5 px` | `17–18 px` (`17.5`) | `49 px` |
| **200%** | `192` | `2.00×` | `16 px` | `40 px` | `72 px` | `36.0 px` | `20 px` | `56 px` |

### 4.2 Fractional Scene Anchoring (`anchor_canvas`)

During split/merge or liquid neck bulging, the outer bounding box of the SDF union shifts leftward/rightward/downward asymmetrically. To prevent **1 px text jitter** on stationary elements (as previously seen on frame 178 at 120 DPI), `anchor_canvas`:
1. Computes the unclamped body bounds in DIPs (`shape.bounding_dip(0.0)`).
2. Clamps the Scene anchor `(desired_scene_x_px, desired_scene_y_px)` strictly inside `rcWork`.
3. Expands by `margin_dip` (`20.0 DIP`) and rounds **outer window edges outward** (`floor` on left/top, `ceil` on right/bottom).
4. Stores fractional `origin_dip = px_to_dip(first - anchor, dpi)` so every internal element maps back to invariant physical pixel rows regardless of secondary bubble movement.

### 4.3 Content-Driven Bounds & Split Budgeting

- **Global clamp:** `width` is clamped to `[max(skin.minimum_width, 64), min(skin.maximum_width, work_width_dip - 32)]` (default `[92, 420]` DIP).
- **Symmetric split safety:** In `Split Music + Focus`, the primary card's maximum width shrinks to `work_width_dip - 32 - (sec_w + bubble_spacing) * 2` so Primary remains monitor-centered while Secondary (`sec_w`) + `10 DIP` gap fit inside the work area without shifting the island center or clipping off the right display edge.

### 4.4 Hysteresis & Fixed-Width Reservation

- **Text width hysteresis (`HYSTERESIS_THRESHOLD_DIP = 6.0`):** `LayoutHysteresis` caches `title_width_dip` and `artist_width_dip`, updating shell width targets only when measured string width shifts by `>= 6.0 DIP`. This prevents micro-twitching across dynamic track refreshes.
- **Digit stability:** Clock (`Font::Clock`), compact timer (`Font::Digits`), and expanded countdown (`Font::Countdown`) measure fixed templates (`"88:88"` or `"888:88"` when `seconds >= 6000`) with `DT_TABULAR` / fixed advance; timeline bounds reserve `"-88:88"`.
- **State-label reservation:** The split Focus card measures `max("Focus", "Paused")` and `max("Pause", "Resume", "Cancel")` so toggling pause never shifts `Cancel` horizontally.

### 4.5 Hit-Target Minimums & Exact Click-Through Gaps

| Element Class | Current Size (`DIP`) | Wave 2–6 Target Minimum (`DIP`) | Notes |
|---|---|---|---|
| Expanded Play/Pause (`MediaPlayback`) | `38 × 38` | `>= 36 × 36` | Meets comfortable desktop & touch-hybrid target. |
| Expanded Prev/Next, Primary Pill Buttons | `32 × 32` / `30 h` | `>= 32 × 28` | Good hit target; keep `>= 4 DIP` inter-button spacing. |
| Compact Play/Pause, Mute, Context Trigger | `28 × 28` / `28 × 24` | `>= 28 × 28` | Upgrade `ContextMenuTrigger` / `DockButton` (`30×24`) height from `24` -> `28 DIP` (`>= 42 px` at 150%). |
| Shelf Remove (`×`), Context Chips (`Paste/Copy/Clear`) | `22 × 22` / `24 h` | `>= 26 × 26` / `28 h` | **Fix in Wave 3:** `22×22` `×` and `24 DIP` height chips are cramped for rapid mouse clicks. |
| `PageDot` (if used) | `8 × 8` | Expand hit box to `20 × 20` | Keep visual dot `6–8 DIP` while expanding interactive bounds. |

- **Click-through guarantee:** `LiquidHost::hit_test` and `point_on_surface` evaluate `shape.hit_surface(x_dip, y_dip)`. Any pixel with `sdf.distance > 0.0` (including rounded corners, the `20 DIP` shadow/glow halo, and every column inside the `10 DIP` split gap once `sep >= 0.90`) produces `alpha == 0` in the layered DIB and returns `LiquidHit::Disabled`, letting Windows pass clicks cleanly to the underlying editor or browser tab.

---

## 5. Typography Hierarchy

All text is rendered on CPU via GDI `DrawTextW` into cached 8-bit alpha masks (`TEXT_CACHE`, max 32 entries per DPI) and composited over the glass surface with `composite_mask`:

| `Font` Variant | Size (`DIP`) | Weight | Tabular | Ink Token | Glass Shadow | Primary Usage |
|---|---:|---|---|---|---|---|
| `Countdown` | `20` | Semibold (`600`) | Yes | `#F5F5F7` (`primary_text`) | `0.30` | Expanded Focus card large remaining timer (`24:59`). |
| `Clock` / `Digits` | `17` | Semibold (`600`) | Yes | `#F5F5F7` (`primary_text`) | `0.30` | Dormant time (`09:41`), compact/split Focus timer (`25:00`). |
| `Title` | `16` | Semibold (`600`) | No | `#F5F5F7` (`primary_text`) | `0.30` | Track title, card headers (`Quick note`, `Shelf 2/8`, `Focus timer`). |
| `Body` | `14` | Semibold (`600`) | No | `#F5F5F7` (`#08090B` on Accent) | `0.30` (`0.0` on Accent) | Primary action buttons (`Start 25 min`, `Pause`, `Done`, `+5 min`, `Paste file`). |
| `Muted` | `13` | Regular (`400`) | No | `#A1A1AA` (`secondary_text`) | `0.30` | Artist name, secondary status (`Focus`, `Paused`), medium button captions (`<= 31 DIP`). |
| `Status` | `13` | Regular (`400`) | No | `#F5F5F7` (`primary_text`) | `0.30` | Completion alert label (`Focus complete`) and compact status messages. |
| `NoteBody` | `12` | Regular (`400`) | No | `#F5F5F7` (`primary_text`) | `0.30` | Dynamic multi-line Quick Note content (excluded from `TEXT_CACHE`). |
| `Caption` | `11` | Regular (`400`) | No | `70% #F5F5F7 + 30% #A1A1AA` (or `#A1A1AA` if `muted`) | `0.30` | Timeline timestamps (`00:52`, `-02:43`), CPU/RAM telemetry, small dock/context chips (`<= 25 DIP`). |

**Typography Rules for Waves 2–6:**
- **Cache safety:** `settled_text` caches masks only when `!retiring && |scale - 1.0| < 0.01 && press_compression < 0.01` so mid-animation scaling never pollutes `TEXT_CACHE`.
- **Contrast floor on tinted glass:** Never pass `muted: true` (`#A1A1AA`) to `11 DIP` `Caption` labels (`MediaElapsed`, `MediaRemaining`, `NoteStatus`). Use unmuted `Caption` (`~#DCDCE0`, `>= 11:1` over `#08090B` and `>= 8:1` over bright cover tints) so timestamps stay effortlessly legible.
- **Opaque fallback text:** Disable the `0.30` vertical shadow (`shadow_on = 0.0`) whenever `opaque_fallback == true` for crisp vector-like edge clarity in Monochrome/High-Contrast mode.

---

## 6. Material References & Adaptive Tinting

### 6.1 Material Comparison: Pre-Redesign (`rc3` / `p2`) vs. `--liquid`

| Dimension | Pre-Redesign (`rc3-preview.png`, `p2-2`, `p2-4`) | Current `--liquid` (`liquid-overview.png`, `liquid-materials.png`) |
|---|---|---|
| **Container Geometry** | Single rigid rounded box (`rounded_depth`); hard static sizes (`96×28`, `216×36`, `372×144`). | C1-continuous multi-primitive SDF (`SdfShape`) supporting organic stretching, smooth-union necks, and split bubbles. |
| **Transition Compositor** | Dual `Panel` crossfade (`0.35..0.65`) with opposing top/bottom anchors—producing severe **60–120 ms ghosting & clipping** (`p2-2-motion.png`). | Single-pass `ElementId` shared-element reconciler; every element renders once per frame (`liquid-motion-sheet.png`). |
| **Surface Material** | Matte dark rectangle with subtle horizontal/vertical linear falloff. | Optical dark glass (`0.94` alpha): normal-offset edge refraction (`4.5 DIP`), Fresnel rim, dual-lobe artwork glow, pointer spotlight. |
| **Navigation & Chrome** | Permanent `44 DIP` 5-pill text footer (`Activity \| Controls \| Shelf \| Notes \| Hide 10 min`) on every card (`p2-4-cards.png`). | Hover reveals only active task controls; click-pinning reveals compact 4-icon dock + `⋯` context drawer (`Hide 10 min` / Note actions). |
| **Light/Dark Wallpaper Legibility** | Verified only on light `#F2F4F8` backdrop (`rc3-preview.png`) in static matte dark/black. | Verified on both dark (`#1C2331`) and light (`#E6EDF5`) wallpapers + busy diagonal stripe pattern (`liquid-materials.png`). |

### 6.2 Dark vs. Light Backdrop Legibility Rules

- **Dark Desktop Backdrops:** Keep `opacity = 0.94`, `shadow_strength = 0.75` (`0.44` ambient + `0.28` contact shadow), and full top-left specular rim (`<= 0.52` white). This separates the `#08090B` obsidian capsule cleanly from dark charcoal wallpapers.
- **Light Desktop Backdrops:** `0.94` obsidian maintains `> 13:1` internal text contrast even against pure `#FFFFFF`, while `0.25` ambient + `0.16` contact drop shadows prevent floating detachment. **Wave 2 enhancement:** on light wallpapers (or near bright regions where white Fresnel rims can look soft), blend a crisp `0.8 DIP` dark outer-edge anti-aliased boundary (`10–14%` `#000000`) just outside the inner white rim so the glass capsule edge retains razor-sharp definition against white browsers/editors.
- **Adaptive Cover Tinting:** `cover_tones` extracts dominant primary/secondary colors from `96×96` BGRA cover pixels and crossfades `ambient_weight` over `400–700 ms` (`k=90, c=19`). Primary-only glow anchoring (`snap.primary.rect`) prevents cover colors from leaking onto the detached Focus bubble during split mode.

---

## 7. Motion Choreography

Motion is driven by exact analytical integration of damped harmonic oscillators (`Spring::step`, capped at `MAX_DT_SECS = 0.05 s`) scheduled on a high-resolution `CreateWaitableTimerExW` grid locked to display refresh rate, dropping to **zero wakeups at rest**.

### 7.1 Channel Timing & Spring Parameters

| Channel | Target Feel (`ms`) | Spring (`k`, `c`, `m`) | Damping Ratio ($\zeta$) | Role |
|---|---|---|---|---|
| **Press compression** | `50–90 ms` | Down: `k=1200, c=70`<br>Release: `k=900, c=52` | `1.01` / `0.87` | Tactile instant press feedback; snaps back crisply on release. |
| **Hover ack / Proximity glow** | `80–140 ms` | `k=680, c=47, m=1.0` | `0.90` | Immediate surface brightness & specular response on approach/hit. |
| **Compact morph** | `160–240 ms` | `k=320, c=28, m=1.0` | `0.78` | Dormant <-> Compact Music <-> Focus size shifts with subtle organic settle. |
| **Outer shell expand** | `240–340 ms` | `0.88×` (`k=281.6, c=26.3`) | `0.78` | **Outer-shell lead:** expands slightly faster initially than inner overdamped bounds (`k=290, zeta=1.05`). |
| **Outer shell contract** | `200–300 ms` | `0.85×` (`k=272.0, c=25.8`) | `0.78` | **Inward tuck:** inner elements run at `k=440, zeta=1.05` so content tucks in *ahead* of the shrinking shell. |
| **Element bounds / Micro-parallax** | `180–280 ms` | Expand: `k=290`<br>Contract: `k=440` | `1.05` (overdamped) | Zero overshoot on text and buttons so labels never bounce or clip past rims. |
| **Element opacity & emergence** | `110–180 ms` | Enter: `k=460`<br>Retire: `k=1350` | `1.02` | Retiring items clear out ~3× faster than entering items (`EMERGE_INITIAL_SCALE = 0.92`). |
| **Liquid split & merge** | `280–420 ms` | `Secondary`: `0.85×` (`k=272`)<br>Separation: `k=160, c=24` (split) / `k=200, c=26.8` (merge) | `0.95` | Governs bubble travel and `smin_poly` smooth-union neck tension. |
| **Artwork crossfade** | `220–320 ms` | `k=240, c=31` | `1.00` | Smooth crossfade between `previous_artwork` and `current_artwork` on `track_revision` change. |
| **Ambient tint shift** | `400–700 ms` | `k=90, c=19` | `1.00` | Slow atmospheric glow shift so rapid track skips never strobe. |

### 7.2 Space-Gated Secondary Reveal & Split/Merge Stages

- **Space-Gated Reveal (`update_space_gate`):** Secondary elements (`MediaArtist`, `MediaPrevious`, `MediaNext`, `MediaProgress`, `FocusActionPrimary`, `DockButton`) remain at `opacity = 0` until the interpolated shell exceeds `(min_shell_width, min_shell_height)` and contains their furthest boundary (`2 * max(|x|, |right|)` in Primary).
- **4-Stage Liquid Split (`0 -> 400 ms`):**
  1. **Budding (`sep 0.0..0.20`):** Secondary bubble spawns at Primary's right edge as a circle (`w = h = 36 DIP`); `tension_envelope` ramps `smin_poly` smoothing `k` upward.
  2. **Meniscus Neck (`sep 0.20..0.65`):** `k` peaks (`~0.65 * 36 * 0.87`), creating a cohesive concave liquid bridge joining both capsules.
  3. **Pinch-Off (`sep 0.65..0.90`):** `tension_envelope` tapers `k -> 0`; the neck thins and snaps cleanly around `~220 ms` (frames `174–175`).
  4. **Separated Rest (`sep > 0.90`):** `k == 0`, establishing an exact `10 DIP` `alpha == 0` click-through gap.
- **Liquid Merge (`music_completion` / `Split -> Compact`):** Secondary reverses smoothly back toward Primary's right edge, reforms the smooth-union neck (`surface_tension` boosts `+0.22 * 4*sep*(1-sep)`), and detaches cleanly once `bubble_separation <= 0.02`.

---

## 8. Accessibility Requirements

1. **UI Automation (`src/desktop/accessibility.rs` & `LiquidHost::uia_buttons`):**
   - Expose **only** enabled, non-retiring interactive elements whose `opacity > 0.25` and whose center lies inside `shape.hit_surface(cx, cy)`.
   - Compute exact integer screen `UiaRect` from floating-point `FRect` via `canvas.origin_dip` + `dpi`, clipped to canvas bounds. During split/merge animations, UIA bounding boxes must track moving bubbles continuously (`46 / 45 / 33` samples verified across 96/120/144 DPI).
   - Provide descriptive `accessible_name` strings (e.g., `"Play media"`, `"Start 25 minute focus timer"`, `"Show Controls card"`, `"Paste clipboard into note"`, `"More options"`), and retire element IDs immediately on action/session change so stale Invoke calls never trigger a replacement control.
   - Root UIA window name (`uia_name`) summarizes active state (`"INV Island, Night Signal, 25:00"` or `"INV Island, Focus complete"`).
2. **Keyboard Navigation & Tab Order:**
   - Activated explicitly via tray `Keyboard controls` or `NoteEditFocus` (never hijacking Flow Launcher shortcuts).
   - `Tab` / `Shift+Tab` cycle all interactive visible elements (`tab_elements`) in layout order with wrap-around and a high-contrast `2 DIP` accent focus ring (`draw_focus_ring`).
   - `Enter` / `Space` invoke the focused element; `Ctrl+Tab` / `Ctrl+Shift+Tab` cycle the 4 workspace cards; `Ctrl+C` / `Ctrl+V` work on Note and Shelf (`Ctrl+V` only).
3. **Hierarchical Escape Restoration:**
   - Pressing `Esc` resolves in strict tiers: (1) commit/exit active Quick Note text editing and restore previous focus if entered directly -> (2) close open `⋯` context drawer without collapsing the card -> (3) dismiss keyboard mode & unpin (`dismiss(hwnd, true)`), calling `input::restore` to return focus to `return_to` HWND (unless the user already switched to another foreground app).
4. **Windows System Flags:**
   - **`SPI_GETCLIENTAREAANIMATION` ("Reduce animations" / `reduced_motion`):** Polled on startup and `WM_SETTINGCHANGE`. When `false` (animations disabled) or `skin.duration == 0` or `skin.motion_physics.reduced_motion == Some(true)`, `PhysicsEngine` calls `snap_all()`, skips pulse animations, and transitions instantaneously.
   - **`HKCU\...\Themes\Personalize\EnableTransparency`:** When `0` and `glass_mode == Adaptive`, forces `opaque_fallback = true`.

---

## 9. Design Anti-Patterns & Honest Visual Critique of Current `--liquid` PNGs

### 9.1 Design Anti-Patterns (Must Never Re-Introduce)

- **Dual-panel crossfading (`p2-2-motion.png`):** Never composite old and new `Panel` trees simultaneously with separate origins—produces duplicate titles/artworks and clipped footers.
- **Permanent verbose text footers (`p2-4-cards.png`):** Never reserve `44 DIP` of bottom real estate for 5 wide text buttons on casual hover glances.
- **Continuous desktop capture:** Never `BitBlt`/`DXGI` sample underlying wallpaper pixels continuously to fake blur (violates privacy and idle GPU/CPU budgets).
- **Text-mask cache pollution:** Never insert scaled or pressed glyph masks into `TEXT_CACHE`.
- **Hardcoded rigid box widths:** Never crop short titles in oversized boxes or force `"Focus timer"` layouts when content fits narrower capsules.

### 9.2 Honest Critique of Current `--liquid` Visual Evidence

Inspecting [liquid-150.png](../evidence/liquid/journey/liquid-150.png) (alongside `liquid-100.png` / `liquid-125.png`), [liquid-overview.png](../evidence/liquid/liquid-overview.png), [liquid-motion-sheet.png](../evidence/liquid/liquid-motion-sheet.png), [liquid-split-sheet.png](../evidence/liquid/liquid-split-sheet.png), and [liquid-materials.png](../evidence/liquid/liquid-materials.png) reveals **eight concrete visual defects** and **five evidence gaps** to address in Waves 2–6:

#### Concrete Visual Flaws Observed

1. **Dark/Unreadable Text Silhouettes During Rapid Entry & Exit (`liquid-150.png` `00.65 s`, `08.12 s`; `liquid-motion-sheet.png` `150–180 ms`; `liquid-split-sheet.png` `180 ms`):**
   - In `liquid-150.png` (`00.65 s Music arrives` and `08.12 s Playback ends`), `"Night Signal"` renders as an unreadable **dark charcoal silhouette** against a dimmed translucent pill (`00.65 s` also lacks artwork completely, while `08.12 s` loses artwork/waveform before the title finishes retiring).
   - In `liquid-motion-sheet.png` (`150 ms`, `180 ms`), `"Focus timer"` appears as near-invisible dark ink at `150 ms`, and the `"Start 25 min"` mint button passes through a **muddy dark-green smudge** at `180 ms` (dark text over low-opacity mint fill on dark glass). Similarly, `"25:00"` appears overly dark at `180 ms` in `liquid-split-sheet.png`.
   - *Fix (Waves 2–4):* Suppress text drop-shadow (`shadow_on`) when `opacity < 0.55` (and avoid compositing dark shadow halos over fading glyphs); accelerate the opacity knee once space-gated elements unlock (`opacity` floor ramp `0.25 -> 1.0` faster than `scale` settle); synchronize artwork/waveform/title entrance and retirement in `PulseMusic`.

2. **`MediaWaveform` vs. `MediaPrevious` Icon Collision (`liquid-motion-sheet.png` `90 ms`, `120 ms`):**
   - During Compact -> Expanded morph (`60–150 ms`), `"Night Signal"` stalls near the top while `MediaPrevious` (`|<`) emerges directly on top of the fading green `MediaWaveform` (`|||`) bars at `90 ms` and `120 ms`.
   - Also at `60 ms`, the shell expands downward into a tall empty dark rectangle (`424×179 px`) before the title/artist/timeline start translating down.
   - *Fix (Waves 2–4):* Retire `MediaWaveform` rapidly (`k >= 1800`) *before* `MediaPrevious` emerges, or gate `MediaPrevious` at a wider shell threshold (`min_shell_width` past waveform clearance); anchor `MediaTitle` to begin descending immediately with the shell expansion instead of hovering at the top row at `60 ms`.

3. **Jagged Step-Silhouette, Missing Title, and Broken Accent Hierarchy During Merge (`liquid-150.png` `06.07 s`, `06.15 s`, `06.75 s`):**
   - At `06.07 s` (`Rejoining`), merging a `90 DIP` tall expanded Focus card directly into a `36 DIP` compact Music pill produces an awkward **"L-shaped boot"** silhouette with the green `✓` floating half-outside the bottom edge of the bridge.
   - At `06.15 s` (`Surface tension`), **`"Night Signal"` disappears completely** beside the artwork while `✓`, `|||`, `||`, `Done`, and `+5 min` rearrange inside a lumpy pinched blob.
   - At `06.75 s` (`Focus complete`), `music_completion` strips `ControlEmphasis::Accent` from `"Done"` (rendering flat plain text instead of the crisp `#93E8C9` mint pill shown in `liquid-overview.png`'s standalone `Completion Alert`) and places `✓` *after* `"Focus complete"` (`Focus complete ✓ Done +5 min`) instead of leading on the left.
   - *Fix (Waves 3–4):* Contract Secondary height smoothly to match Primary's `36–44 DIP` band *before* or faster than horizontal merge; fix `MediaTitle` element continuity across the `music_completion` transition so `"Night Signal"` never drops out at `06.15 s`; preserve `ControlEmphasis::Accent` on `"Done"` and restore leading left `✓` alignment.

4. **Split Budding Edge Clip & Hollow Sausage (`liquid-split-sheet.png` `60–150 ms`; `liquid-150.png` `02.78–02.87 s`):**
   - At `60 ms` (`liquid-split-sheet.png`) and `02.78 s` (`liquid-150.png`), the green timer icon `⏱` is visually clipped right against the outer rounded edge of the emerging neck. From `90–150 ms` (`02.87 s`), it sits inside an empty dark horizontal capsule (`110+ px` wide) with blank space where `"25:00"` hasn't appeared yet, while `smin_poly` swells shell height from `114 px` to `128 px` (`+14 px`).
   - *Fix (Waves 2–4):* Center `FocusIndicator` inside the budding secondary circle until `sec_w >= 48 DIP`, allow `"25:00"` to begin emerging earlier (`sec_w >= 64 DIP`), and cap `tension_envelope` vertical bulge on equal-height `36 DIP` capsules so height doesn't balloon `+14 px` mid-split.

5. **Controls Card Truncation, Misaligned Sliders & Weak Dock Contrast (`liquid-overview.png`):**
   - Two of three audio device names truncate (`"Studio Mon..."`, `"HDMI Displ..."`), and only the active device has a capsule border while `"AirPods Pro"` / `"HDMI Displ..."` look like unstyled floating labels.
   - The **Volume slider** is indented `+36 DIP` after `ControlMute`, while the **Brightness slider** below it starts flush left (`x + pad`), visibly breaking vertical grid alignment.
   - `Mixer` and `Bluetooth` appear as plain text with reused `Volume`/`Wave` icons rather than clear subtle pills, and the active dock tab circle (`Controls`, `Shelf`, `Note`) is barely distinguishable (`0.055–0.09` alpha).
   - *Fix (Wave 3):* Add a leading `28×28` Brightness icon left of the Brightness slider to align both slider tracks vertically; give every output device chip subtle pill chrome (highlighting active with mint dot/border) and widen or cap visible labels to prevent `...` truncation on standard device names; restore subtle pill affordance to `Mixer`/`Bluetooth` (with a proper Bluetooth rune/badge); boost active dock button contrast (`0.16–0.22` fill + subtle `#93E8C9` dot/rim).

6. **Low-Contrast Dim Timeline Labels (`liquid-overview.png`, `liquid-materials.png`):**
   - `00:52`, `-02:43`, and `Esc to finish` use `Font::Caption` (`11 DIP`) with `muted: true` (`#A1A1AA`), reading too dim over cover-tinted glass.
   - *Fix (Wave 2):* Switch `MediaElapsed`, `MediaRemaining`, and `NoteStatus` to unmuted `Caption` (`~#DCDCE0`) for unmistakable legibility.

7. **Cramped Shelf Remove Targets & Missing File Sizes (`liquid-overview.png`):**
   - `ShelfRemove` (`×`) is `22 × 22 DIP` floating `2 DIP` outside chips, and `size_label` (`14 KB`, `2.1 MB`) is hidden whenever an extension exists (`Cover study  PNG` shows no size).
   - *Fix (Wave 3):* Enlarge `×` hit targets to `>= 26 × 26 DIP` integrated inside or flush with the chip row, and show compact `ext · size` metadata (or size tooltip/subline) in 1-item / 2-column chips.

8. **Tight Artwork Corner Concentricity (`liquid-overview.png`, `liquid-motion-sheet.png`):**
   - Compact `24 × 24` artwork sits `6 DIP` inside an `18 DIP` outer pill radius with noticeably tighter corners than concentric `r_in = 12 DIP`.
   - *Fix (Wave 2):* Set compact artwork corner radius to `10–12 DIP` (and expanded `52×52` artwork to `11–12 DIP`) to satisfy Liquid Glass concentricity.

#### Missing Before-vs-After & Edge-Case Visual Evidence (Required in Wave 6)

1. **No side-by-side Before-vs-After comparison sheet** comparing legacy `rc3`/`p2` (`p2-2` 60–120 ms ghosting, `p2-4` permanent 5-button footer) directly against `--liquid` on identical states and backdrops.
2. **No full Monochrome / High-Contrast (`opaque_fallback`) 8-state overview sheet** (currently only 1 panel in `liquid-materials.png` shows opaque mode).
3. **No interactive micro-state sheet** capturing hover-hot buttons, active press compression, `2 DIP` keyboard focus rings, expanded `⋯` context drawer (`Paste | Copy | Clear | Hide 10 min`), empty `Shelf`, `ShelfDrop` glow, and transient `Volume`/`Brightness` HUDs.
4. **No full-state Light Wallpaper (`#FFFFFF` / `#E6EDF5`) legibility matrix** across Dormant, Compact, Split, Controls, Shelf, Note, and Completion (only Expanded Media+Focus was shown on Light Desktop in `liquid-materials.png`).
5. **No `168 DPI (175%)` or `192 DPI (200%)` rendered contact sheets or journey runs** (existing evidence stops at `144 DPI / 150%`).

---

## 10. Recommended Wave 2–6 Priority Action Summary

| Wave | Owner Focus | Concrete Visual & UX Deliverables |
|---|---|---|
| **Wave 2** | Material, Typography & Concentric Polish | Concentric `10–12 DIP` artwork radii; light-wallpaper outer dark hairline rim (`0.8 DIP`); unmuted `Caption` (`00:52`, `-02:43`) contrast lift; suppress text shadow when `opacity < 0.55`; calibrate press compression from `0.07` -> `0.04`. |
| **Wave 3** | Card Layout Fixes (`Controls`, `Shelf`, `Dock`) | Align Brightness slider with Volume via `28×28` leading icon; uniform subtle borders + wider non-truncating output chips; restore `Mixer`/`Bluetooth` pills & distinct Bluetooth glyph; raise active dock highlight + enlarge `DockButton` / `×` hit targets (`>= 26–28 DIP`). |
| **Wave 4** | Motion & Liquid Merge Refinement | Retire `MediaWaveform` before `MediaPrevious` emerges (`90–120 ms`); synchronize `PulseMusic` artwork + title arrival/exit (`00.65 s` / `08.12 s`); center budding `FocusIndicator` & reveal `"25:00"` earlier (`02.87 s`); fix `06.15 s` missing `"Night Signal"`, collapse secondary height smoothly during merge (`06.07 s`), and restore Accent `Done` pill + leading `✓` in `music_completion`. |
| **Wave 5** | Accessibility & High-DPI Verification | Verify `168` (`175%`) & `192` (`200%`) DPI scaling, `Reduce animations`, `EnableTransparency = 0`, UIA live bounds during merge, and keyboard `Tab`/`Esc` flows. |
| **Wave 6** | Complete Visual Evidence Suite | Generate side-by-side Before-vs-After sheet (`rc3`/`p2` vs `--liquid`), 8-state Monochrome/Opaque sheet, interactive micro-state sheet (hover/press/focus/drawer/drop/HUD), 8-state Light/Dark backdrop matrix, and `175%/200%` DPI sheets. |

---

## Wave 5 Independent Visual Review

**Reviewer:** Agent 1 (Design & Interaction Researcher) · **Date:** 29 December 2026 (`16:03` regenerated PNGs)  
**Inspected Evidence (High-Res):** [before-vs-after.png](../evidence/liquid/before-vs-after.png) · [liquid-overview.png](../evidence/liquid/liquid-overview.png) · [liquid-motion-sheet.png](../evidence/liquid/liquid-motion-sheet.png) · [liquid-split-sheet.png](../evidence/liquid/liquid-split-sheet.png) · [liquid-materials.png](../evidence/liquid/liquid-materials.png) · [liquid-monochrome-light.png](../evidence/liquid/liquid-monochrome-light.png)  
*(Note: `docs/evidence/liquid/journey/liquid-*.png` remains timestamped `09:15` from Wave 1 and was not regenerated for Wave 5.)*

### 1. Wave 1 Defect & `#16. Quality Bar` Verification Scorecard

| Audit Area | Verdict | Observed Evidence & Honest Critique |
|---|---|---|
| **`MediaWaveform` vs `MediaPrevious` (`90–120 ms`)** | **PASS** | In `liquid-motion-sheet.png` and `before-vs-after.png`, `MediaWaveform` (`\|\|\|`) fades down to a <5% ghost by `90 ms` and disappears before `MediaPrevious` (`\|<`) emerges at `~150 ms`. The Wave 1 icon collision is completely resolved. |
| **Low-Opacity Text & `120–180 ms` Morph / Split** | **PARTIAL** | The **shadow-halo bruise** (full black cast shadow under fading text) is fixed on primary labels like `"Night Signal"`. However, **low-opacity legibility remains weak** during emergence: (1) `"Nova Vale"` (`90–120 ms`) and `"Focus timer"` (`150 ms`) read as very dim dark charcoal over dark glass; (2) `"Start 25 min"` at `180 ms` composites dark `#08090B` ink over a ~25% opacity mint pill over dark glass, still producing a **muddy dark-green smudge**; (3) in `liquid-split-sheet.png`, `FocusIndicator` no longer clips at `60 ms`, **but** `120 ms` (`457x128`) is still an empty dark sausage right of `⏱`, `"25:00"` enters at `150 ms` as near-invisible dark grey (`~10%` contrast) and remains dim at `180 ms`, and the smooth-union neck still swells height `+14 px` (`114 -> 128 px`) across `60–180 ms`. Also at `60 ms` (`424x179`), expanding into an empty dark lower cavity before `"Nova Vale"`/bar appear feels briefly hollow. |
| **Controls Card (`ControlBrightnessIcon`, Sliders, Devices, `Mixer`/`Bluetooth`, Dock)** | **PARTIAL** | **Fixed:** `ControlBrightnessIcon` aligns Volume and Brightness meters along the exact same column; both meters and `MediaProgress` cleanly omit fake thumbs (`#08.E` honest read-only status); `Studio Monitors`, `AirPods Pro`, and `HDMI Display` no longer truncate with `...`; `Mixer` and `Bluetooth` render as crisp subtle pills with a genuine `ᛒ` Bluetooth rune; active dock buttons have unmistakable contrast. **Remaining flaw:** Under `ControlEmphasis::Disabled`, `draw_control_chrome` skips all chrome (`return;`), stripping pill borders from **all three** audio device items (even active `Studio Monitors` reads as unboxed text + `Activity` 4-bar glyph). |
| **File Shelf (`size_label`, `ShelfRemove`, Drag Glow)** | **FAIL / PARTIAL** | **Fixed:** `Shelf Drag-Receptive Glow (504x186)` displays a crisp accent outline and centered copy; `ShelfRemove` (`×`) hit box widened to `28×28 DIP`. **Broken:** **`size_label` is still completely absent** on all rendered 2-column Shelf chips (`Cover stu... PNG`, `Release plan MD`) across `liquid-overview.png`, `before-vs-after.png`, and `liquid-monochrome-light.png` (`material.rs` gates `show_size` on `w >= 175 DIP`, whereas 2-col chips are `136 DIP`); `"Cover study.png"` still truncates to `"Cover stu..."`; `×` still floats outside the chip boundary; and `Clear` lacks subtle pill parity with `Paste file`. |
| **Quick Notes & Open `⋯` Context Drawer** | **FAIL (Drawer Missing)** | Base Quick Notes (`612x282`) is crisp and well-spaced. **Critical evidence defect:** Both `before-vs-after.png` (§4 `"Notes + on-demand Paste/Copy/Clear/Hide drawer (612x282)"`) and `liquid-monochrome-light.png` (`"Open ... Context Drawer (612x282)"`) render a **closed** `612x282` panel displaying only the note string `"Context drawer actions"`—**no `Paste \| Copy \| Clear \| Hide 10 min` drawer is visible**. Root cause confirmed in `tests.rs` + `bridge.rs`: `LiquidHost::new` starts with `last_card = Card::Activity`, so setting `ctx_host.context_open = true` before the first `sync_from_controller` on `Card::Note` immediately triggers `self.context_open = false`. |
| **Completion Card & `music_completion` Merge** | **PARTIAL (Unverified Merge)** | Standalone `Completion Alert` (`472x126`) passes cleanly across Overview, Monochrome Opaque, and Light Backdrop (leading `✓`, crisp `"Focus complete"`, high-contrast `Done` Accent pill, subtle `+5 min`). **Evidence gap:** Neither the 6 refreshed `16:03` sheets nor an updated `journey/liquid-150.png` renders `music_completion` (`Music + Focus Complete`), leaving `"Night Signal"` preservation, L-shaped merge smoothing, leading `✓`, and Accent `Done` in merged mode **visually unverified in PNG evidence**. |
| **`before-vs-after.png` Clarity** | **PARTIAL** | Paired 5-row comparison clearly proves zero dual-panel ghosting/clipping (`60–120 ms`), split gap vs merged box, cleaner Controls chrome, and Light/Dark adaptive glass. Marred only by the closed `⋯` drawer panel in §4 (mislabeled as open) and the inherited `90–120 ms` dim `"Nova Vale"` / missing Shelf `size_label`. |
| **Materials, Monochrome Opaque, Light Backdrop, Micro-States & `175%/200%` DPI** | **PASS (Except Drawer)** | `liquid-materials.png` confirms clean translucent refraction over busy diagonal stripes vs zero-bleed `Opaque Fallback`, plus crisp `0.8 DIP` dark outer rim + drop shadow on `#E6EDF5`. `liquid-monochrome-light.png` proves **all 8 states** stay crisp in `Monochrome High-Contrast Opaque` and on `Light Desktop Backdrop`, verifies `Hover Hot + 2 DIP Focus Ring` (`MediaPlayback` hot + crisp `2 DIP` ring around `Start 25 min`) and `Transient Volume HUD (378x114)`, and proves pixel-exact `175% (672×389)` and `200% (768×444)` scaling with zero clipping or stroke distortion. |

### 2. Required Wave 5/6 Remediation Items

1. **Fix `⋯` Context Drawer Export & Re-verify Visually:** Sync `ctx_host` once (or apply `Action::ContextMenu` / set `context_open = true` *after* initial card sync) so both `liquid-monochrome-light.png` and `before-vs-after.png` genuinely render the expanded `+32 DIP` `Paste \| Copy \| Clear \| Hide 10 min` drawer (`612×~330 px`).
2. **Display `size_label` in 2-Column Shelf Chips & Un-truncate `"Cover study"`:** Lower or adapt the `175 DIP` `show_size` gate (e.g., compact subline `PNG · 547 KB` or `MD · 13 KB` inside `38–42 DIP` chip height, or widen the chip by integrating `×` inside the chip right edge) so `size_label` actually appears in the 2-column Shelf grid without truncating `"Cover study"` to `"Cover stu..."`.
3. **Fix Remaining Low-Opacity Muddy Emergence (`90–180 ms`):** For `ControlEmphasis::Accent` (`Start 25 min`) at low `opacity < 0.55`, avoid dark `#08090B` ink on low-alpha dark-mint fill (crossfade ink from `primary_text` -> `contrasting_accent_ink` as fill alpha rises, or raise Accent pill opacity floor once unlocked); brighten `Font::Muted` emergence curve (`Nova Vale` at `90–120 ms`, `Focus timer` at `150 ms`) and let `"25:00"` unlock at `~90–120 ms` (`sec_w >= 64 DIP`) so `liquid-split-sheet.png` doesn't show a hollow sausage (`120 ms`) or near-invisible `"25:00"` (`150 ms`).
4. **Restore Subtle Read-Only Badge Framing on Controls Devices:** Render a quiet recessed border (`0.04` fill / hairline) on read-only `ControlDevice` badges (accented slightly on the active device) without interactive hover/cursor lift so `Studio Monitors` / `AirPods Pro` / `HDMI Display` read as intentional device indicators rather than unaligned text.
5. **Render Visual Proof of `music_completion` & Refresh Journey Sheets:** Add `music_completion` to the refreshed PNG evidence (or regenerate `journey/liquid-150.png`) so the Wave 4 merge fixes (`Night Signal` preservation, smooth height collapse, leading `✓`, Accent `Done`) have direct visual sign-off.

