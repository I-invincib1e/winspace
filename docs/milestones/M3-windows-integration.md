# M3. Windows media and lifecycle

[Implementation plan](../IMPLEMENTATION-PLAN.md) · [Previous milestone](M2-interactive-island.md) · [Next milestone](M4-skins-accessibility.md)

Connect the interactive island to the Windows-selected media session and the laptop’s desktop lifecycle.

## M3 results · 24 December 2026

**Implemented through M3-05. The hardware checks remain open.** The release build starts with the Windows selection or the idle clock. The M2 mock toggle has been removed. Use the tray’s Exit command to shut down. No M4 changes were made.

| Run details | Value |
|---|---|
| Windows | Windows 11 26H2 build 26300.10251, one 1920 × 1080 display at 120 DPI (125%) |
| Players | Chrome 159.0.8154.113 playing a local silent test video and the [desktop test player](../../examples/session.rs) publishing a real Windows System Media Transport Controls session. The desktop fixture supplies metadata and acknowledges buttons without playing audio |
| Build | `0.1.0-m3` x64 release. Final executable SHA-256 `3d8e0a9710d79d46eba96a5fd9d8627c14f1010b32c4313d0b478b0fb5697b47`. This workspace has no Git commit ID |

### Live Windows observations

| Check | Result |
|---|---|
| R3 · Browser to desktop | **351 ms** from starting the desktop fixture to seeing “Desktop A” in the island |
| R3 · Desktop to browser | **35 ms** from requesting the fixture pause to seeing “Browser Test” in the island. Closing Chrome also returned to the desktop player |
| R3 · Playback | Play and Pause worked in both players. Chrome reported the requested state within 219 ms of each click in the timed run. The desktop fixture received Next and changed to “Desktop B”. Previous was disabled and sent no event. Foreground HWND stayed unchanged across pointer controls |
| R4 · Partial metadata | The island showed Chrome’s icon and a 320 × 180 test image cropped to a square. The next track had no cover and showed the record placeholder. A blank title displayed “Unknown title”. Ending the last session left a 180 × 45 timer showing 24:58 |
| R8 · Full-screen video | Chrome’s video entered full screen on the primary display. The island disappeared and the centre hit at its old location resolved to Chrome. The island returned within 31 ms of leaving full screen in the timed run |
| R8 · Window and focus | The opt-in hover check initially timed out on resize. A rerun with size diagnostics passed for the idle clock, expansion to 465 × 95, collapse, four transparent corners, foreground retention and process exit. The timeout’s cause was not established |

Timing began before triggering the Windows change and ended at the first matching title pixels. These are single-run upper bounds on event-to-display latency, including capture and polling. An independent query of the Windows current session confirmed the selection in each direction. In an earlier attempt, starting Chrome second left Windows on the desktop source. The timed run started Chrome first. The browser and desktop checks used an M3 release build before final shutdown, focus and lifecycle refinements. The final binary was checked separately with a live media row and no playback commands.

### Display and sleep coverage

Windows stayed at 125% throughout. The tests delivered `WM_DPICHANGED` with a suggested rectangle to the running island. The final media window stayed centred, retained transparent corners and returned to its original size. The idle measurements came from the opt-in window test.

| Simulated scale | Idle pixels | Media pixels | Media origin |
|---|---|---|---|
| 100% | 96 × 28 | 216 × 36 | 852, 8 |
| 125% | 120 × 35 | 270 × 45 | 825, 10 |
| 150% | 144 × 42 | 324 × 54 | 798, 12 |

- **Windows messages passed.** The test sent suspend, lock, automatic resume and user resume to the island. The window remained hidden and absent from hit testing until unlock. Unlock and a display-change notification restored the primary anchor. The final passive check passed after correcting the probe to supply the required DPI rectangle.
- **Simulated elapsed time passed.** A 30-minute jump crossed the running timer’s deadline while locked. Full-screen suppression delayed the alert until visible. A duplicate wake left one mark after eight seconds and could not revive an acknowledged alert. A timer paused seven seconds in still had 24:53. The host uses [GetTickCount64 for sleep-inclusive elapsed time](https://learn.microsoft.com/en-us/windows/win32/sysinfo/interrupt-time).
- **Geometry tests passed.** Synthetic primary replacement and restricted work area coordinates exercised re-centring and clamping. A full-screen client on a different display and a maximised client limited to the work area did not suppress the island. Expanded button hit targets matched at all three scales.
- **Still pending by agreement.** Keep this run non-disruptive. Physical sleep and wake, a real workstation lock and unlock, live changes to 100% and 150% in Windows Settings, and physical monitor removal were not performed. The stale-command race, stalled decoder and invalid artwork were simulated. A daily-use third-party desktop player was not tested.

### Build and regression checks

| Command | Result |
|---|---|
| `cargo fmt --check` | Passed |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | Passed |
| `cargo test --locked --offline` | 20 model and 14 Windows tests passed |
| `cargo test --release --locked --offline` | Same 34 passed |
| `cargo test --release --locked --offline --test window -- --ignored --nocapture` | One interactive window test passed on rerun. This test briefly moves and restores the pointer |
| `cargo build --release --locked --offline` | Passed |

The [adapter tests](../../src/desktop/media.rs) exercise a switch before dispatch, a stale generation and capability changes. The [artwork tests](../../src/desktop/media/artwork.rs) reject an invalid stream and verify that an isolated child process exits with a simulated thumbnail read still blocked. The [desktop tests](../../src/desktop/tests.rs) cover late artwork from both a prior player and a prior track, keyboard focus during session changes and overlapping wake conditions. The temporary Chrome profiles, media and captures were removed. The test processes exited.

### Repeat the checks

1. Build the release executable and launch `target\release\inv-island.exe`. With no selected session, hover over the clock to access the timer.
2. Play a local test video in a browser. Run `cargo run --release --locked --example session` in a second terminal. To supply a test cover, append `-- "C:\full\path\cover.png"`. The sample uses a real Windows media session and can become the selected player.
3. Enter `report` to confirm the selected test source. Try the island’s controls. The fixture prints received commands. Use `pause`, `play`, `blank` and `cover` to change its state. Start a focus timer and enter `quit` to close the fixture. End the browser session and check the timer. Exit from the island tray.
4. For a future hardware pass, compare a running countdown before and after sleep, then repeat while paused. Sleep across expiry and check for one alert after unlock. Change Windows scaling, disconnect the primary display, and verify that the island returns to the new work area with clickable corners. Record the actual configuration and outcomes here before closing M3.

## Implementation tasks

| Task | Depends on | Deliverable | Done when |
|---|---|---|---|
| M3-01 Follow the selected session | M2 | Subscribe to Windows session changes and the current session’s metadata and playback updates. Replace subscriptions on selection change and release them on shutdown. Send owned snapshots tagged with a session generation | Browser-to-desktop and desktop-to-browser switch checks update displayed metadata within one second of event receipt. Session loss clears media while preserving timer state |
| M3-02 Route media controls safely | M3-01 | Map the selected session’s capability flags to supported transport controls. Bind each queued UI intent to the selected generation and compare it with the current Windows selection at dispatch. Discard stale intents instead of redirecting them | Unsupported actions are disabled. A queued action from player A is dropped if selection changes to B before dispatch, and a new action goes to B |
| M3-03 Decode artwork and handle partial metadata | M3-01 | Provide placeholder artwork and a fallback title. Decode artwork away from the UI thread and apply results only when session generation and artwork revision still match | Missing, invalid and delayed artwork leave the island responsive. A late result from another session or an older track in the active session is discarded |
| M3-04 Reconcile suspend and wake | M2-03 | Connect suspend/resume notifications and a Windows clock source whose elapsed running time includes sleep. Feed the timer’s existing reducer on wake | Running timers cross the correct boundary while asleep and emit completion once on wake. Paused timers keep the same remaining value. Exit still clears timer state |
| M3-05 Handle desktop visibility and DPI | M2-02, M3-04 | Handle foreground full screen on the island display, lock/unlock, DPI and display topology changes. Re-anchor to the current primary display and clamp to its work area. Remove the input surface during suppression | Verify 100%, 125% and 150%, display removal, lock/unlock and a full-screen video. Return uses current activity and shows any newly elapsed completion once. Hidden areas are clickable by the browser or underlying app |

## Session change and late results

```mermaid
sequenceDiagram
    participant W as Windows media
    participant A as Windows adapter
    participant U as UI event loop
    participant D as Artwork decoder
    W->>A: Select session A
    A->>U: Owned metadata with generation 1
    A->>D: Transfer owned properties for generation 1, revision 1
    W->>A: Select session B
    A->>U: Owned metadata with generation 2
    U->>A: Queued action for generation 1
    Note over A: Current selection is B, so drop action
    D-->>A: Artwork for generation 1, revision 1
    Note over A: Active generation is 2, so discard artwork
    A->>D: Decode generation 2, revision 1
    D-->>A: Owned BGRA pixels
    A-->>U: Matching artwork and key
    Note over U: Check generation and revision again before drawing
```

Document Windows callback and handle lifetime assumptions next to platform code. On shutdown, stop incoming callbacks, make pending work harmless, release subscriptions and verify process exit with a decode in flight.

**Invi’s Rust exercise.** Trace one artwork result from the Windows callback to the worker and UI. Identify every ownership transfer and the stale-result check.
