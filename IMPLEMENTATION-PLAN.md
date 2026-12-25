# INV Island 0.1 implementation plan

**25 December 2026** · The [M5 Windows RC3 candidate](implementation/M5-rc3-ui.md) is built. [Release acceptance](implementation/RC3-acceptance.md) remains open. See the [handoff](HANDOFF.md) and [five-session review](implementation/M5-daily-review.md).

The [product requirements](INV-Island-PRD.md) define the release. The milestone sequence below describes the original plan. Resume at M5 using the current handoff.

The [Phase 2 plan](PHASE-2.md) covers animation, optimization and Mac-inspired controls. The [Skydive pilot](implementation/P2-skydive.md) is opt-in and separate from 0.1. Refer to the [research](implementation/PHASE-2-research.md) and five real coding sessions when choosing additional features.

## Milestone sequence

| Milestone | Chunk | Exit evidence |
|---|---|---|
| [M0](implementation/M0-window-experiment.md) | Establish the Windows baseline and prove the floating window can share a desktop with an editor and browser | Windows environment record, R2 replay and renderer decision |
| [M1](implementation/M1-state-model.md) | Implement the portable state model, fake clock and event playback | Deterministic timer, interaction, visibility and view selection tests |
| [M2](implementation/M2-interactive-island.md) | Build the interactive island, tray and focus timer with simulated media | R1 and R5 checks, simulated R6 rehearsal, keyboard walkthrough |
| [M3](implementation/M3-windows-integration.md) | Integrate Windows media, display, foreground, lock and wake events | R3, R4 and R8 checks with real Windows sessions |
| [M4](implementation/M4-skins-accessibility.md) | Ship live skins, finish accessibility and verify local operation | R7, R9 and R10 checks |
| [M5](implementation/M5-portable-release.md) | Package, measure and run release acceptance | Portable candidate, R1–R10 results, performance evidence and removal guide |

```mermaid
flowchart LR
    A["M0 · Window experiment"] --> B["M1 · Portable state"]
    B --> C["M2 · Interactive island"]
    C --> D["M3 · Windows integration"]
    D --> E["M4 · Skins and accessibility"]
    E --> F["M5 · Portable release"]
```

## Application boundaries

```mermaid
flowchart LR
    Win["Windows media and lifecycle"] --> Adapter["Windows adapter"]
    Adapter -->|Owned events| Loop["UI event loop"]
    Disk["Local TOML"] --> Loader["Skin loader"]
    Loader -->|Validated settings snapshot| Loop
    Worker["Artwork decoder"] -->|Owned image and revision| Loop
    Loop -->|Session and artwork revision| Worker
    Loop -->|Events and time| Core["Portable state and view selection"]
    Core -->|View data and next deadlines| Loop
    Loop --> Surface["Island window and tray"]
    Loop -->|Session-bound media intent| Adapter
```

The UI thread owns application state and the window. Windows callbacks, artwork decoding and skin loading send it owned data. Core transitions receive time and events as inputs so tests can replay races without Windows or real waits. Window handles and platform subscriptions stay in the Windows layer. M0 decides the window and rendering approach. These are component boundaries and can start as modules in one Rust project.

## Acceptance coverage

| Requirement | First meaningful evidence | Release evidence |
|---|---|---|
| R1 Single instance and clean exit | M2-01 | Launch twice and exit the packaged candidate with workers active |
| R2 Non-disruptive window | M0-03 and M2-02 | Repeat editor and browser checks with real media controls |
| R3 Windows-selected session | M3-01 and M3-02 | Switch between browser and desktop players and verify command routing |
| R4 Partial media support | M3-02 and M3-03 | Missing metadata, unsupported controls, late artwork and session loss |
| R5 Focus timer | M1-02, M2-03 and M3-04 | Fake-clock boundaries plus a Windows sleep/wake check |
| R6 Coexisting activities | M2-03 and M5-02 | Real 25-minute coding session and separate acknowledgement and extension cases |
| R7 Live skins | M4-01 and M4-02 | Both bundled skins, valid reload, invalid save and recovery |
| R8 Visibility and scaling | M3-05 | Packaged candidate at 100%, 125% and 150% plus display, full-screen and lock transitions |
| R9 Local operation | M4-04 | Offline local playback, timer and reload with network and local-data evidence |
| R10 Accessibility and shortcuts | M2-04 and M4-03 | Keyboard, focus restoration, accessible names, reduced motion and Flow Launcher |

For each check, record the build identifier, environment, steps, actual result, evidence and **pass**, **fail** or **untested**. Keep portable tests and Windows observations separate. Track renderer and product choices in `DECISIONS.md`. Before switching tools, update `HANDOFF.md` with the commit or build identifier, changed files, commands, failing checks and next task. Use one active writer per branch and have Invi review each exit.

## Decisions to capture as development starts

| Decision | When | Planning default or evidence |
|---|---|---|
| Windows build, editor, browser, desktop player and test display | M0-01 | Record the actual daily-use setup and scaling |
| Window and renderer | M0-04 | Start with Rust Windows bindings and use observed focus, hit testing and scaling to choose |
| Completion while suppressed | M1-03 | Proposed interpretation of “show completion once on return.” If the full alert has never appeared, start its eight-second display on first reveal. Once reduced or acknowledged, subsequent suppression cannot restart it |
| Active skin selection | M4-01 | Provide a local way to switch between both bundled skins and record the chosen mechanism |
| Performance target misses | M5-03 | Record measured follow-up, explanation or owner decision for each miss |

The workspace starts with the PRD and IDE metadata. M0 establishes the Rust project and an identifiable baseline. Source code, renderer selection and check results are development deliverables.
