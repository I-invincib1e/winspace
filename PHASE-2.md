# INV Island · Phase 2 after 0.1

**Proposal for Invi · 25 December 2026 · No implementation started**

**First candidate — Quick Focus.** Choose 5, 15 or 25 minutes in one click from the expanded island while the editor keeps the caret and the track keeps playing. Keep 25 minutes as the primary choice. Leave the compact pill untouched.

The [Apple and Mac research](implementation/PHASE-2-research.md) explains why the extra choices belong in detail. The [0.1 PRD](INV-Island-PRD.md) and [M5 acceptance matrix](implementation/RC3-acceptance.md) still govern the current release. This proposal adds no requirements to 0.1.

## Decide what to build

RC3 is on hold. The five-minute foreground rehearsal passed without media. A separate music trial stopped after 10.968 seconds when another window took foreground. That leaves the core music workflow open. **0 of 5 daily sessions** are recorded as of this proposal.

```mermaid
flowchart TD
    A["Finish M5 and record R1 through R10"] --> C["Review with Invi"]
    B["Five real coding days and issue counts"] --> C
    C --> D{"0.1 accepted and workflow clear?"}
    D -->|No| E["Resolve failures or missing evidence"]
    E --> C
    D -->|Yes| F{"Repeated unmet need?"}
    F -->|Short focus| G["Pilot Quick Focus"]
    F -->|Tray detour| H["Pilot temporary hide"]
    F -->|File handoff| I["Separate feasibility test"]
    F -->|None| J["Keep 0.1 behavior"]
    G --> K["Compare against accepted build"]
    H --> K
    K --> L{"Useful and safe?"}
    L -->|Yes| M["Prepare one 0.2 candidate"]
    L -->|No| J
```

1. **Close 0.1.** Finish the normal 25-minute music and coding scenario, remaining Windows checks and performance measurements. Resolve build provenance, clean-machine delivery and owner review in the matrix. Keep the five-minute harness for rehearsal.
2. **Review real use.** Use the [five-session log](implementation/M5-daily-review.md). First total interruptions, misses and unwanted expansions. Fix reproducible workflow failures before adding controls. Automated workloads cannot fill daily rows.
3. **Pick one problem.** Proposed threshold for this personal tool — the same need on at least two separate days. Choose the most frequent by days, break ties by interruptions avoided, then implementation cost. Record Invi’s decision in [DECISIONS.md](DECISIONS.md). If nothing recurs, keep the current behavior.

| Signal from actual use | Smallest experiment | Success specific to this experiment |
|---|---|---|
| Needed a shorter session and resorted to another timer or cancelled early | **Quick Focus** below | Start the intended duration in one activation from detail. No external timer or diagnostic launch. |
| Repeatedly opened the tray to get the pill out of the way for ten minutes | **Quick Hide** alternative | One activation from pinned or keyboard detail hides the surface. Timer and playback continue. Existing tray Show restores it early. |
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

## Implementation order if Quick Focus wins

Work in small commits on the accepted baseline. Attach the build ID, commands, evidence and failures to each step. Fix regressions before progressing to the next step.

| Step | Change | Exit check |
|---|---|---|
| P2.1 · State | In [timer.rs](src/timer.rs) model allowed durations as a typed choice. In [lib.rs](src/lib.rs) select start actions only when idle. Keep extension separate from initial duration. | Fake-clock replays for 300, 900 and 1,500 seconds cover pause, resume, cancel, sleep, expiry while hidden, late input and duplicate completion IDs. A second start never resets a running timer. |
| P2.2 · Panel | Add an opt-in `--quick-focus` pilot in [desktop](src/desktop/mod.rs). Update [panel](src/desktop/panel.rs) and [controller](src/desktop/controller.rs) together. Share rectangles and action identity across drawing, pointer input, Tab and UI Automation. | With the flag off, ordinary launch still offers only 25 minutes. Existing `--test-focus-5m` takes precedence and offers only its diagnostic start. Test both flags together. |
| P2.3 · Input | Preserve action identity across a media update between press and release. Cancel stale presses. On keyboard start move selection to Pause and require a fresh Enter press. Keep Escape and previous-window restoration. | Test rapid clicks and key repeat, player arrival or loss, long titles, disabled media actions and cancellation. Verify both skins at 100%, 125% and 150% with reduced motion on and off. |
| P2.4 · Compare | Run the same editor and browser tasks on the accepted build and the pilot on the same desktop. Repeat [recovery](tools/recovery-m5.py) and [performance](tools/benchmark-m5.py) checks alongside real playback. | Record the comparison below. Invi decides whether to promote the row for 0.2. Remove the pilot switch after the decision. Recheck the final packaged build. |

**Test the actual row.** The [foreground harness](tools/foreground-m5.py) assumes a five-minute diagnostic start. Keep that regression. Add a separate pilot case that locates each duration by its accessible name, invokes it, verifies the initial countdown and types at the same caret. Run once with keyboard controls and once with pointer input. Use the pilot alone for the full 25-minute scenario.

## Alternatives if the review points elsewhere

**Quick Hide.** Reuse `Event::HideForTenMinutes` from the [tray handler](src/desktop/mod.rs). Show one “Hide 10 min” action only in pinned or keyboard detail. Keep hover geometry stable and the maximum height at 200 DIP. Test immediate pass-through, Escape and focus restoration, early Show and timer expiry while hidden. If the ten minutes end during full screen, wait until suppression clears to display anything.

**File shelf.** Start in a disposable window with synthetic files. Verify OLE initialization, message handling and cleanup against the [Windows research](implementation/PHASE-2-research.md). Accept one explicitly dropped local file reference only on a visible target. Refuse unsafe or ambiguous paths, remote and virtual items, directories and links. Provide an explicit keyboard equivalent before an island trial. Reveal in Explorer only on request. Clear on removal, lock or exit. Never monitor the clipboard, transfer bytes, display a path in compact mode or log paths. Test cancelled drags, missing files and transparent corners. Stop if safe local handling, focus or cancellation cannot be demonstrated. This experiment needs a separate product decision before integration.

Defer notes, notifications, calendar, battery alerts, agent status, live lyrics, scripting and extra islands. Flow Launcher retains search and commands. Reconsider these only with a specific repeated task and a privacy review.

## Decision record for a pilot

Compare ordinary use on at least two separate pilot days with the five-day baseline. Record counts per session and actions per task. Invi should be able to name the workaround the new control removed. Keep only a feature used voluntarily on both days, with fewer steps for its intended task and no increase in missed actions or unwanted expansions per session.

| Evidence | Accepted 0.1 | Pilot |
|---|---|---|
| Build, machine, scaling, session count and dates | Pending | Pending |
| Voluntary uses, attempted tasks, steps and workarounds | Pending | Pending |
| Focus losses, blocked clicks, wrong actions and unwanted expansions | Pending | Pending |
| R1–R10, offline checks and performance report | Pending | Pending |

Require zero lost keystrokes, blocked clicks, wrong-player commands and accidental starts. Re-run the [PRD checks](INV-Island-PRD.md) including the full 25-minute music session. Verify idle CPU under 0.1%, private working set at most 50 MiB before and after 100 expansions, no continuous idle redraw, median startup under one second and motion p95 against 16.7 ms over 30 cycles. Report intervals over 33 ms and distinguish submissions from displayed frames. Record any miss for investigation and explicit owner review.

If the pilot fails, disable it and keep the accepted portable build. No settings migration or user data cleanup should be necessary.
