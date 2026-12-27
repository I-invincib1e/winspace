# M2. Interactive island, tray and timer

[Implementation plan](../IMPLEMENTATION-PLAN.md) · [Previous milestone](M1-state-model.md) · [Next milestone](M3-windows-integration.md)

Build the day-to-day interaction loop on the chosen renderer using an in-process mock media source. Use the production state transitions and event boundary throughout this milestone.

## M2 results · 24 December 2026

**25 automated tests passed in debug and release.** The opt-in Windows desktop test also passed. The [28-second replay](M2-replay.mp4) shows keyboard mode and focus restoration first, followed by pointer actions and Chrome tab checks at 00:13.

| Baseline | Observed |
|---|---|
| Build | `inv-island 0.1.0-m2`, Windows x64 release |
| Executable SHA-256 | `7ca548d56a437f24fe5defa1ab362999b5bc1ca2a5c0c0b51b003826d55e25da` |
| Desktop | Windows 11 26H2 build 26300.10251, primary display 1920 × 1080, 120 DPI (125%) |
| Applications | Chrome 159.0.8154.113 with nine local editor tabs in a temporary profile, Flow Launcher with Alt+Space |

### Run and operate

From the workspace root, build and launch with PowerShell.

```powershell
cargo build --release --locked
.\target\release\inv-island.exe
```

Hover for 250 ms to expand. Click the body to pin, then click again or outside to dismiss. **Start 25 min** starts focus. **Pause**, **Resume** and **Cancel** act on the timer. At completion, **Done** acknowledges the session and **+5 min** starts one extension. After eight seconds, click anywhere on the compact checkmark pill to acknowledge.

Open the mint waveform icon in the Windows tray, including the hidden icons area. The menu offers **Hide** or **Show**, **Hide for 10 minutes**, **Keyboard controls**, **Mock media** and **Exit**. Mock media starts enabled. Turn it off to see the idle clock or focus-only view. The three tracks simulate playback and use generated record artwork.

### Live Windows checks

| Check | Result | Observation |
|---|---|---|
| M2-01 · R1 | Pass | A second launch returned code 0. The original window and tray icon stayed active. Exit returned code 0, removed the window and icon, and left zero island processes. |
| M2-01 · Visibility | Pass | Both hide commands removed the input surface. Show restored the running focus timer at 24:58 after hiding at 25:00. Keyboard controls could also reveal the hidden island. |
| M2-02 · Layout and R2 | Pass | Idle measured 120 × 35 px, music 270 × 45, focus 180 × 45, combined 330 × 45. Detail measured 465 × 180 with music and 465 × 95 without it. Hover reversal and the non-activating pointer path passed. |
| M2-02 · Animated hit testing | Pass | 53 samples across 11 intermediate sizes during expansion routed all four corners to Chrome and the centre to the island. Each sample used matching bounds before and after probing. The opt-in test also checks collapse. |
| M2-03 · Timer and mock playback | Pass | Switched tracks and artwork. Previous became disabled on Amber Skies. Started at 25:00, paused at 24:59, checked that the digits stayed fixed for 1.25 seconds, resumed and cancelled. |
| M2-03 · Playback during focus | Pass | In a separate replay with a local Tk text field, paused from the combined pill, selected Previous and resumed playback. The timer stayed active. The field retained caret 7 and the next character advanced it to 8 inside the brackets. |
| M2-04 · Keyboard and caret | Pass | Tab and Shift+Tab moved the visible focus ring and skipped the disabled action. Enter activated controls. Escape returned the same Chrome text area to caret 8. Typing the next character advanced it to 9 inside the existing brackets. |
| M2-04 · Pin and outside click | Pass | A pinned view remained expanded after pointer departure. The outside click collapsed the view and moved the editor caret from 9 to 16. |
| M2-04 · Flow Launcher | Pass | Alt+Space activated the running Flow Launcher process while the pinned island remained 465 × 180 px. |

The browser replay started each case on tab 1. With music and focus visible, upper-left, upper-right and outside clicks selected tabs 5, 7 and 7 respectively. Expanded, the same checks selected tabs 4, 7 and 7. All six clicks reached Chrome.

### Repeat the keyboard walkthrough

1. Place the caret inside a line of text. From the tray, choose **Keyboard controls**. The white ring starts on Previous for Night Signal.
2. Press Tab, then Enter twice to pause and play. Tab to Next and press Enter for Amber Skies.
3. Tab to **Start 25 min**, press Enter, then press Enter again to pause. Wait for a second and press Enter to resume.
4. Tab to Cancel. Tab again wraps to the media pause action because Previous is unavailable. Shift+Tab returns to Cancel. Press Enter.
5. Press Escape and continue typing at the original caret.

### Timing and automated evidence

The [controller tests](../../src/desktop/tests.rs) drove the same controls and layout builder with M1’s fake clock. A ten-minute timed hide returned at 15:00. Completion kept the latest track playing, two +5 actions gave one 300-second extension, and Done restored Amber Skies. Hidden expiry produced one alert followed by a clickable mark eight seconds after reveal. Geometry and opacity reached their targets at 180 ms.

| Command | Result |
|---|---|
| `cargo fmt --check` | Pass |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | Pass |
| `cargo test --locked --offline` | 20 model and 5 desktop logic tests passed |
| `cargo test --release --locked --offline` | Same 25 tests passed |
| `cargo test --release --locked --offline --test window -- --ignored` | One [live window test](../../tests/window.rs) passed. This test briefly moves and restores the pointer |
| `cargo build --release --locked --offline` | Pass |

The complete 25-minute expiry and automatic ten-minute return used simulated elapsed time. Real Windows playback, suspend and wake, other display scales and the full daily coding session remain untested in M2.

## Implementation tasks

| Task | Depends on | Deliverable | Done when |
|---|---|---|---|
| M2-01 Add application and tray lifetime | M0, M1 | Wire the app entry point, single-instance guard, one tray icon, Show/Hide, Hide for 10 minutes and Exit. Route tray actions through state and reserve keyboard and skin entries for their implementing tasks | Double launch leaves one island and tray icon. Temporary hide expires while the timer keeps running. Exit removes the tray, closes the window and ends the process |
| M2-02 Draw and hit-test the views | M2-01 | Implement original compact and expanded layouts from the PRD, fixed-width timer digits, conditional rows, downward expansion, work-area clamping and the roughly 180 ms size/opacity animation. Keep the painted shape and input region aligned through redraws and animations | Correct compact combinations and hit testing replay against an editor and browser, including transparent corners and transition frames. Static views present only when needed |
| M2-03 Connect timer and synthetic media actions | M1-04, M2-02 | Provide mock title, artist, artwork, playback and capability changes. Wire visible transport and timer actions, immediate completion handling and a clickable compact completion mark | Rehearsal covers starting, pausing, resuming, cancelling and extending the timer, changing tracks, missing controls, music continuing at expiry, Done returning to the latest track and rapid +5 starting one extension |
| M2-04 Add explicit keyboard mode | M2-03 | Add Keyboard controls in the tray with Tab, Enter and Escape. Track the previously focused window and restore focus when keyboard mode ends. Implement pointer pinning and outside-click dismissal without consuming that outside click | Demonstrate a keyboard walkthrough and editor focus restoration. Passive hover and media button clicks retain the editor caret. Flow Launcher’s configured shortcut still works while expanded |

## Starting dimensions

| View | Size in device-independent pixels | Contents |
|---|---|---|
| Idle | 96 × 28 | Accent and time, with a focus action on hover |
| Music | 216 × 36 | Artwork, truncated title and playback indicator |
| Focus | 144 × 36 | Remaining time and pause indicator |
| Music + focus | 264 × 36 | Music on the left and stable-width timer on the right |
| Expanded | 372 × up to 200 | Title, artist, supported transport controls and timer actions |
| Focus complete | 264 × 44 | Done and +5 min, then a persistent compact completion mark |
| Hidden | No surface | Timer remains active and the window receives no pointer input |

Start 8 DIPs from the top of the primary screen and apply work-area clamping. Connect the adjustable horizontal offset to live settings in M4. M3 adds runtime display changes and real sleep/wake verification. M4 finishes accessible names and reduced-motion integration.

**Invi’s Rust exercise.** Implement one timer transition and explain how rendering borrows view state without taking ownership of it.
