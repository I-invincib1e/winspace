# M1. Portable state model

[Implementation plan](../IMPLEMENTATION-PLAN.md) · [Previous milestone](M0-window-experiment.md) · [Next milestone](M2-interactive-island.md)

Represent playback, timer, visibility and interaction independently. Keep time, events and view selection testable without a desktop session.

## M1 results · 24 December 2026

**20 model tests passed in both debug and release.** Tested `inv-island 0.1.0-m1` with Rust and Cargo 1.100.1 on Windows 11 x64. The release library `target/release/libinv_island.rlib` had SHA-256 `9fa0b4523485ed182cffedf7459a17fce95297c782ba5e175810cef894e754a7`.

| Check | Observed result |
|---|---|
| M1-01 · Views | All four compact combinations, missing media, filtered transport controls and expanded timer actions passed. A timer action kept the detail view pinned. |
| M1-02 · Timer | Exact 25-minute expiry, fractional pause and resume, long simulated sleep, duplicate wake, cancellation, exit, rapid +5 and stale completion actions passed. |
| M1-03 · Interaction | Hover at 249/250 ms, departure at 399/400 ms, reversals, pinning, outside clicks, overlapping hide reasons, timed return and alert reduction at 7,999/8,000 ms passed. |
| M1-04 · Replay | Two runs produced identical frames and one reveal. Tests also verified deadline selection and rejection of backwards timestamps. |

### Replay a hidden completion

Run the [recorded scenario](../../src/tests.rs) from the workspace root. The fake clock advances through 25 minutes and 32 seconds of activity in one test.

```powershell
cargo test --lib replay_hidden_expiry_is_deterministic -- --nocapture
```

| Elapsed | Event | Observed view and next deadline |
|---|---|---|
| 00:00 | Select “First”, then start focus | Music and 25:00 remaining. Next digit at 00:01 |
| 00:00.100–00:00.350 | Enter and wait 250 ms | Detail shows “First”, Pause and Cancel |
| 23:20 | Hide | Hidden. Next timer deadline at 25:00 |
| 24:10 | Change to “Second” | Hidden. Timer deadline still 25:00 |
| 25:00 and 25:10 | Expire, then wake | Pending completion stays hidden with no scheduled redraw |
| 25:30 | Show, then process a tick at the same time | Alert 1 appears once. Mark due at 25:38 |
| 25:31 | Acknowledge alert 1 | Music shows “Second” |
| 25:32 | Change to “Third” | Music updates without another alert |

### Verification commands

| Command | Result |
|---|---|
| `cargo fmt --check` | Pass |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | Pass |
| `cargo test --locked --offline` | 20 passed, 0 failed. Cargo skipped the opt-in M0 desktop test |
| `cargo test --release --locked --offline --lib` | 20 passed, 0 failed |
| `cargo build --release --locked --offline` | Pass |
| `rustc --edition=2024 --test src/lib.rs -C linker=rust-lld.exe -L native=.cargo/m0-libs -o target/m1-core-tests.exe` then `.\target\m1-core-tests.exe --quiet` | 20 passed using the standard library and local Windows linker inputs |

The [model tests](../../src/tests.rs) supply portable evidence for R5 and R6. Real suspend and resume, desktop controls and the 25-minute coding session still require Windows integration. The Windows executable launches the M0 probe.

## How events reach a view

[Replay](../../src/replay.rs) advances a fake clock to each supplied timestamp and calls [`Island::dispatch`](../../src/lib.rs). Each dispatch reconciles elapsed deadlines, handles the event and reports a newly visible completion once. [Timer](../../src/timer.rs) and [pointer](../../src/interaction.rs) transitions share that clock. Equal timestamps keep their input order. A `Tick` represents a scheduled callback and a jump to `Wake` represents elapsed sleep.

`Island::view()` borrows the latest track and reads the countdown independently. Changing the track therefore preserves timer progress, and acknowledging completion immediately exposes the latest activity. `next_deadline()` returns the earliest core deadline. The host can schedule a single callback and recompute after any earlier input.

## Implementation tasks

| Task | Depends on | Deliverable | Done when |
|---|---|---|---|
| M1-01 Define state and views | M0 | Separate state for media, timer, visibility and interaction. Define owned event payloads, explicit timestamps and a pure view-selection function | All four compact activity combinations render correctly. Expanded views carry only relevant actions and rows |
| M1-02 Implement timer transitions | M1-01 | Implement start at 25 minutes, pause, resume, cancel, expiry, acknowledgement and one five-minute extension per completion. Use elapsed-time deadlines and a clock interface suitable for fake time and Windows wake reconciliation | Tests cover exact expiry, long time jumps, paused time, cancel, an expiry/wake duplicate and rapid repeated +5. Exit clears transient state |
| M1-03 Resolve interaction and visibility | M1-01, M1-02 | Implement hover and collapse deadlines, reversal, pin and unpin, outside clicks, suppression, temporary hide and a pending completion with a compact mark after eight seconds | Tests cover 249/250 ms and 399/400 ms boundaries, reversal, inside button consumption, clearing pin/hover on suppression, expiry while hidden and dismissal surviving later media events |
| M1-04 Add fake event playback | M1-03 | Replay timestamped media, timer, pointer and lifecycle events through the same reducer the UI will use. Expose the next relevant deadline for event-driven scheduling | A replay covers music and focus together, a track change while hidden, expiry, one reveal and acknowledgement back to the latest track. Replay results are deterministic |

## View selection

```mermaid
flowchart TD
    A["Evaluate current state"] --> B{"Manual hide, timed hide or lock?"}
    B -->|Yes| H["Hidden"]
    B -->|No| C{"Full-screen suppression?"}
    C -->|Yes| H
    C -->|No| D{"Unacknowledged completion?"}
    D -->|Yes| E["Completion alert or compact mark"]
    D -->|No| F{"Pinned or hover detail?"}
    F -->|Yes| G["Expanded"]
    F -->|No| I["Compact · idle, music, focus or both"]
```

Each completion has an identifier for Done and +5. The timer runs through visibility changes. The [M1 decision](../DECISIONS.md#m1--24-december-2026--completion-timing) defines the first reveal and subsequent hides.

**Invi’s Rust exercise.** Trace the four arms of the compact view selector. Predict the view after a paused session loses its track, then check the prediction with a fake event sequence.
