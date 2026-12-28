# INV Island · Phase 2

**Phase 2 · Marked complete by owner (28 December 2026) · Transitioning to [Option C Spec](OPTION-C-SPEC.md)**

> [!NOTE]
> On 28 December 2026, Invi closed Phase 2 after `5fb8fbb` (`P2.0–P2.4` implemented and verified across unit, offscreen, and private-desktop UIA suites) to move directly to **Option C** ([OPTION-C-SPEC.md](OPTION-C-SPEC.md)). Live `--cards` interactive smoke, `P2.5` comparison/packaging, the [five-day review](milestones/M5-daily-review.md), and remaining physical `0.1` acceptance gates remain open on paper and can be revisited before tagging `0.1.0` or `0.2`.

**Open Skydive** is available in the [opt-in Windows tray build](milestones/P2-skydive.md). Invi confirmed the live menu launches it directly. This is the only assistant integration in scope. Keep the compact island dedicated to playback and focus. Opening an external app always takes an explicit command.

Invi also manually passed coding with music. The [0.1 acceptance matrix](RC3-acceptance.md) tracks remaining Windows, performance and delivery evidence. Keep that release separate from experimental builds. The [PRD](PRD.md) remains unchanged.

## Delivery order

```mermaid
flowchart TD
    S["P2.0 · Skydive tray pilot verified"] --> A["P2.1 · Measure the existing animation"]
    A --> B["P2.2 · Improve transitions and text clarity"]
    B --> C["P2.3 · Optimize the measured bottleneck"]
    C --> D{"Motion and resource targets met?"}
    D -->|No| A
    D -->|Yes| E["Review Mac-inspired controls with Invi"]
    E --> F["P2.4 · Try Quick Hide and Windows audio shortcuts with --cards"]
    R["0.1 acceptance and five daily sessions"] --> G
    F --> G["P2.5 · Compare and package a 0.2 candidate"]
```

| Step | Implementation work | Evidence required |
|---|---|---|
| P2.0 · Direct access | Feature-gated **Open Skydive** in the tray. Suppress duplicate launch requests and offer a retry after failure. | [Passed locally](milestones/P2-skydive.md). Retest on a clean machine and after ChatGPT updates. |
| P2.1 · Profile | Use the same hardware, scale, power mode, release settings and workload for baseline and changes. Add opt-in timings around geometry, rasterization, text and submission. Count allocations and GDI handles. | [Baseline recorded](milestones/P2-1-profile.md) ([raw JSON](evidence/phase2/p2-1-baseline.json)). CPU, memory, allocations, GDI handles and frame intervals measured across idle, 30 open/close cycles, 100 expansions, timer ticks, track changes, rapid reversals and 100%/125%/150% DPI. |
| P2.2 · Motion | Retarget the [resize](../src/desktop/geometry.rs), crossfade [native layers](../src/desktop/paint.rs) and schedule [frame deadlines](../src/desktop/mod.rs) against display cadence. | [Native frame samples and submission timings](milestones/P2-2-motion.md) at 100%, 125% and 150%. Check perceived motion and displayed frames separately. |
| P2.3 · Optimize | Start with the largest measured cost. Try one change per comparison. Keep only repeatable improvements. | [Backdrop comparison](milestones/P2-2-motion.md) and [P2.3 stall, text, artwork, and control optimizations](milestones/P2-3-optimize.md) recorded (`text_us` `1.1 ms -> 3–4 µs` paired, artwork/controls/Frame-1 anchor headless pixel-exact verified). |
| P2.4 · Quick controls | [Opt-in cards](milestones/P2-4-cards.md) wire Activity (`Quick Hide`), Controls (Windows Volume mixer & Bluetooth), OLE `Shelf`, `Quick note`, jump chips, and `MediaPulse` under `--cards`. | Compare each action against the [daily log](milestones/M5-daily-review.md). Test live desktop interactions (OLE drag/drop, clipboard, Settings handoff, lock wipe) with both skins, keyboard, mouse, reduced motion, and Flow Launcher. |
| P2.5 · Release review | Run the original R1–R10 checks on the candidate, including local operation with no assistant installed. Keep launch actions separate from offline workloads. | Record build identity, before/after results, observed regressions, owner decision and rollback instructions. |

## Motion and rendering contract

RC3 scales the active layout and swaps content halfway through an opacity dip. Its private-desktop trace measured **13.376 ms p95 between submissions** at 125%. Phase 2 keeps the shell's opacity constant and crossfades native-scale content. The P2.1 workload with music, focus and cover art is the reference for performance comparisons.

- **Expand and collapse.** Keep the top centre anchored. Start with the skin’s 180 ms default and existing 250/400 ms hover delays. Experiment with a continuous size curve and a brief crossfade of the changing content. Preserve the chosen skin duration. Keep text and icons at native pixel scale where possible, clip to the visible shape and keep the countdown aligned.
- **Reverse mid-transition.** Retarget from the currently displayed size, opacity and velocity. Test pointer reversals at 10%, 50% and 90%, track changes during resize and suppression during a press. Reject abrupt resets, overshoot past the work area and stale click targets.
- **React to input.** Show press feedback by the next rendered frame. Keep the current button stable during a press or cancel it if the action changes. A departing layer must never receive a click. Share the active control bounds with UI Automation. Keep transparent corners clear.
- **Respect motion settings.** Zero duration or reduced motion instantly commits the final layout, including mid-transition. A paused timer, idle clock and static artwork must never start a continuous animation.
- **Profile before caching.** The current renderer allocates a color bitmap, mask and two drawing contexts per render. If allocation is costly, try bounded reusable surfaces with explicit stride, clearing, DPI invalidation and cleanup. If glass or text dominates, measure reuse of unchanged artwork tint or text masks instead. Check color and alpha parity, handle counts after 100 cycles and release of old covers on session loss.
- **Keep input responsive.** Keep the one-shot frame timer. If submission gaps follow render cost, compare scheduling against absolute frame deadlines with waiting a fixed delay after each frame. Skip missed frames, never spin or play catch-up bursts. Leave the frame timer disarmed at rest.

## Mac features adapted to Windows

The [research notes](PHASE-2-research.md) distinguish Apple features from third-party notch apps. Keep familiar Windows interactions available.

| Inspiration | Candidate | What would justify it |
|---|---|---|
| Control Center and menu-bar favorites | A pinned **Audio** menu with Windows Volume mixer and Bluetooth settings. At most one favorite can be promoted into detail. | Frequent trips to settings to switch headsets or adjust a player. The command opens the native page and never changes a device or volume itself. |
| Live Activities and Finder Quick Actions | **Quick Focus** and **Quick Hide**, with only actions that make sense in the current state. | Time lost to a separate timer or a recurring tray detour. |
| Window tiling and Hot Corners | Keep the top edge clear for Windows Snap. Compare click-only expansion with hover when accidental opens recur. | Drag a real window to the Snap bar, use a maximized browser tab and click transparent corners. No blocked gestures or hidden triggers. |
| Quick Look and third-party shelves | Refer to existing Windows preview tools. Consider a separate one-file staging experiment later. | Repeated difficulty moving a file across windows and a separate privacy review. |

## Choosing additional controls

At the [five-session review](milestones/M5-daily-review.md), total interruptions, missed clicks and unwanted expansions. A proposed threshold for adding a control is the same need on at least two days. Choose the most frequent by days, then the most interruptions avoided. Fix reproducible workflow defects first. Record Invi’s decision in [DECISIONS.md](DECISIONS.md). If no need recurs, ship the verified improvements alone.

| Signal from actual use | Smallest experiment | Success specific to this experiment |
|---|---|---|
| Needed a shorter session and resorted to another timer or cancelled early | **Quick Focus** below | Start the intended duration in one activation from detail. No external timer or diagnostic launch. |
| Repeatedly opened the tray to get the pill out of the way for ten minutes | **Quick Hide** pilot | One activation from pinned or keyboard detail hides the surface. Timer and playback continue. Existing tray Show restores it early. |
| Repeatedly navigated Windows Settings to manage audio | **Controls** pilot | Reach the requested Volume mixer or Bluetooth page and return to the same task without losing input. |
| Repeatedly lost a file while switching windows | **File shelf** feasibility only | Stage and locate one local test file without reading contents, altering the original or leaving a reference after clearing. |
| A tab missed a click, a media command went to the wrong app or typing moved | Fix the underlying 0.1 defect first | Reproduce it, add a regression check and verify the correction on Windows. |

## Quick Focus interaction

The example shows the same expanded panel before and after selecting 15 minutes. Without media, omit the first row. The diagram shows action labels, independent of the skin.

```text
Compact while coding      [ cover   Current track   Ⅱ   14:59 ]

Expanded before start     ┌──────────────────────────────────────┐
                          │ cover  Track / Artist      ‹  Ⅱ  ›   │
                          │ Start focus  [25 min][15 min][5 min] │
                          └──────────────────────────────────────┘
Expanded while running    ┌──────────────────────────────────────┐
                          │ cover  Track / Artist      ‹  Ⅱ  ›   │
                          │ ◷  Focus  14:59     [Pause] [Cancel] │
                          └──────────────────────────────────────┘
Completion                [ ✓  Focus complete   Done   +5 min ]
```

- Hover for 250 ms to inspect. Leaving for 400 ms collapses unpinned detail. Pinning and outside clicks work as before. Hover alone never starts a session.
- Keep the existing 372 DIP width and 76 or 144 DIP height. Use the existing timer row. Keep 25 first in visual and keyboard order among the duration choices. Name each action in full for assistive technology, for example “Start 15 minute focus timer”.
- A start replaces all three choices with Pause and Cancel. Pause changes to Resume. Ignore repeated starts and prevent a double-click on a replaced button from cancelling or pausing the new session. Keep the ring relative to the chosen duration.
- Suppression takes priority over completion, then detail, then compact. On expiry while hidden, show completion once when visible. Keep the eight-second alert, persistent mark, Done and single five-minute extension. Done reveals the latest applicable media state.
- Keep preferences and skin schema v1 unchanged. Each new session offers the same choices. No global shortcut, auto-start, telemetry or saved duration history.

### P2.4 implementation if Quick Focus wins

Work in small commits on the accepted baseline. Attach the build ID, commands, evidence and failures to each step. Fix regressions before progressing to the next step.

| Step | Change | Exit check |
|---|---|---|
| A · State | In [timer.rs](../src/timer.rs) model allowed durations as a typed choice. In [lib.rs](../src/lib.rs) select start actions only when idle. Keep extension separate from initial duration. | Fake-clock replays for 300, 900 and 1,500 seconds cover pause, resume, cancel, sleep, expiry while hidden, late input and duplicate completion IDs. A second start never resets a running timer. |
| B · Panel | Add an opt-in `--quick-focus` pilot in [desktop](../src/desktop/mod.rs). Update [panel](../src/desktop/panel.rs) and [controller](../src/desktop/controller.rs) together. Share rectangles and action identity across drawing, pointer input, Tab and UI Automation. | With the flag off, ordinary launch still offers only 25 minutes. Existing `--test-focus-5m` takes precedence and offers only its diagnostic start. Test both flags together. |
| C · Input | Preserve action identity across a media update between press and release. Cancel stale presses. On keyboard start move selection to Pause and require a fresh Enter press. Keep Escape and previous-window restoration. | Test rapid clicks and key repeat, player arrival or loss, long titles, disabled media actions and cancellation. Verify both skins at 100%, 125% and 150% with reduced motion on and off. |
| D · Compare | Run the same editor and browser tasks on the accepted build and the pilot on the same desktop. Repeat [recovery](../tools/recovery-m5.py) and [performance](../tools/benchmark-m5.py) checks alongside real playback. | Record the comparison below. Invi decides whether to promote the row for 0.2. Remove the pilot switch after the decision. Recheck the final packaged build. |

**Test the actual row.** The [foreground harness](../tools/foreground-m5.py) assumes a five-minute diagnostic start. Keep that regression. Add a separate pilot case that locates each duration by its accessible name, invokes it, verifies the initial countdown and types at the same caret. Run once with keyboard controls and once with pointer input. Use the pilot alone for the full 25-minute scenario.

## P2.4 cards and other control experiments

The [opt-in `--cards` pilot](milestones/P2-4-cards.md) (`2b690bf`) wires **Activity** (`Quick Hide`), **Controls** (`Volume mixer` & `Bluetooth`), **File Shelf**, **Quick Note**, compact jump chips, and **Media Pulse** behind `--cards`. **Quick Focus** remains a separate proposal, and the [five-session review](milestones/M5-daily-review.md) still governs promotion into default `0.2`.

**Audio.** Uses a closed set of Windows Settings destinations (`ms-settings:apps-volume`, `ms-settings:bluetooth`) via `ShellExecuteW` only on click. No device polling or global audio hooks.

**Quick Hide.** Reuses `Event::HideForTenMinutes` from the [tray handler](../src/desktop/mod.rs) with a “Hide 10 min” button in the pinned/keyboard card bar.

**File Shelf & Quick Note.** Implemented behind `--cards` in [shelf.rs](../src/desktop/shelf.rs), [clipboard.rs](../src/desktop/clipboard.rs), and [workspace.rs](../src/desktop/panel/workspace.rs): OLE `RegisterDragDrop` / `CF_HDROP` accepts one regular fixed-drive local file per drop, explicit **Paste file** / **Paste** / **Copy** replace clipboard monitoring, **Reveal** uses `SHOpenFolderAndSelectItems`, and both Shelf and Note wipe immediately on lock (`WTS_SESSION_LOCK`) or exit. Live desktop drag-and-drop and Settings handoff checks remain open.

Defer calendar, notifications, battery alerts, agent status, live lyrics, scripting and extra islands. Flow Launcher retains search and commands.

## P2.5 comparison and release criteria

Compare ordinary use on at least two separate pilot days with the five-day baseline. Record counts per session and actions per task. Invi should be able to name the workaround the new control removed. Keep only a feature used voluntarily on both days, with fewer steps for its intended task and no increase in missed actions or unwanted expansions per session.

| Evidence | Accepted 0.1 | Pilot |
|---|---|---|
| Build, machine, scaling, session count and dates | Pending | Pending |
| Voluntary uses, attempted tasks, steps and workarounds | Pending | Pending |
| Focus losses, blocked clicks, wrong actions and unwanted expansions | Pending | Pending |
| R1–R10, offline checks and performance report | Pending | Pending |

Require zero lost keystrokes, blocked clicks, wrong-player commands and accidental starts. Re-run the [PRD checks](PRD.md) including the full 25-minute music session. Verify idle CPU under 0.1%, private working set at most 50 MiB before and after 100 expansions, no continuous idle redraw, median startup under one second and motion p95 against 16.7 ms over 30 cycles. Report intervals over 33 ms and distinguish submissions from displayed frames. Record any miss for investigation and explicit owner review.

If the pilot fails, disable it and keep the accepted portable build. No settings migration or user data cleanup should be necessary.
