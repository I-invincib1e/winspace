# M0. Windows baseline and window experiment

[Implementation plan](../IMPLEMENTATION-PLAN.md) · [PRD](../PRD.md) · [Next milestone](M1-state-model.md)

Prove the daily-use window behavior with synthetic content on Windows 11 x64. This milestone is the gate for production UI work.

**M0 result · 24 December 2026** — The synthetic R2 probe passed on Windows 11 at 125% scaling. [Watch the desktop replay](M0-replay.mp4) or read the [renderer decision](../DECISIONS.md).

## Run the prototype

From the project root in PowerShell, run these commands.

```powershell
cargo build --release --locked
.\target\release\inv-island.exe
```

This workspace already has local linker settings. On a fresh x64 Rust MSVC machine with missing Visual Studio build tools, run [`.\tools\setup-m0.ps1`](../../tools/setup-m0.ps1) once before building. It checks the SHA-256 of two Microsoft archives, extracts the required import libraries into `.cargo/m0-libs` and creates a project-local Cargo configuration for Rust's bundled linker. A machine with working MSVC and Windows SDK tooling can use the build commands directly.

Hover for 250 ms to expand. Click the playback icon or **Pause** / **Play** to change the synthetic playback state. Move away for 400 ms to collapse. Hover and click **×** to exit. All text and artwork come from the probe.

## Windows results

| Baseline | Observed |
|---|---|
| Build | `inv-island 0.1.0-m0` release, x64, 139,264 bytes |
| Executable SHA-256 | `89210f3af3d34642e7673ade68794005c3e493350187dd5bd1bee16f717e300c` |
| Test host | Windows 11 26H2 build 26300.10251, primary display 1920 × 1080, 120 DPI (125%) |
| Toolchain | Rust and Cargo 1.100.1, `x86_64-pc-windows-msvc`, `windows-sys` 0.61.2 |
| Linker | The initial build failed to find MSVC `link.exe`. The successful build used `rust-lld.exe`, SDK 10.0.26100.9457 and VC 14.44.35207 import libraries |
| Applications | Windows Notepad with a disposable text file and Chrome 159.0.8154.113 with nine local tabs in a separate test profile |

### Editor focus · pass

The [recording](M0-replay.mp4) starts with Notepad. After typing `a` inside brackets, the caret was at position 89. The same Notepad window stayed in the foreground and its `RichEditD2DPT` control kept focus at position 89 after launch, the compact playback click, expansion, **Play** and **Pause**. The button label visibly changed on each action. Typing `b` while expanded and `c` after collapse advanced the caret to 90 and 91. Reading the saved test file confirmed `focus check  [  abc]  tail` with the trailing text intact.

An attempted Notepad++ 8.9.8.1 launch failed before the probe started. The recorded editor result is for Windows Notepad. An earlier pointer replay stopped when the target moved out from under the cursor. The completed run verified the foreground window, focused control and caret at each checkpoint.

### Browser tab clicks · pass

The Chrome segment starts about 4.4 seconds into the recording. Each case began on tab 1. The replay verified the underlying Chrome window at the target, sent a normal desktop left click and read the resulting active tab title. Coordinates are physical screen pixels. For the expanded checks the tab changed before the 400 ms collapse deadline.

| Pill bounds, right and bottom exclusive | Upper left | Upper right | Outside right |
|---|---|---|---|
| Compact (825, 10)–(1095, 55) | (827, 12) → tab 5 | (1092, 12) → tab 6 | (1110, 16) → tab 6 |
| Expanded (727, 10)–(1192, 135) | (729, 12) → tab 4 | (1189, 12) → tab 7 | (1207, 16) → tab 7 |

### Geometry, timing and exit · pass

- Compact measured 270 × 45 px and expanded measured 465 × 125 px. Both began 10 px below the top. Their horizontal centres differed by half a pixel due to rounding.
- Four full hover observations took 265–281 ms and one leave took 422 ms, including desktop event delivery and measurement polling. Size changes were instantaneous after the delay. Frame animation remains untested.
- The [interactive test](../../tests/window.rs) verified all four corners at both sizes with `WindowFromPoint`, including the lower corners. It also verified centre hits, foreground preservation, cancellation of a 100 ms visit and a 100 ms departure, and clean close. This test moves and restores the pointer.
- Clicking **×** removed the window and ended the process with exit code 0. A single post-interaction sample showed 10.57 MiB working set and 1.21 MiB private working set. The five-minute idle benchmark belongs to M5.

### Build and repeatable checks

| Command | Result |
|---|---|
| `cargo fmt --check` | Pass |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | Pass |
| `cargo test --locked --offline` | Pass. The interactive test is opt-in and there are zero portable unit tests at M0 |
| `cargo test --release --locked --offline --test window -- --ignored` | Pass, one live desktop test |
| `cargo build --release --locked --offline` | Pass, also repeated with a fresh `--target-dir target/m0-clean` |

The offline commands use cached Rust dependencies. The recorded R2 scenarios use synthetic media. Real-player R2, other display scales, display changes, explicit keyboard mode, accessibility and release performance remain untested.

## Implementation tasks

| Task | Depends on | Deliverable | Done when |
|---|---|---|---|
| M0-01 Establish the baseline | Workspace | Record Windows build and architecture, display and scaling, editor and browser, Rust toolchain and linker availability. Establish a reproducible Cargo build and an identifiable snapshot | A clean release build launches on the test host, or the exact setup blocker and untested checks are recorded |
| M0-02 Build the native probe | M0-01 | Use Rust Windows bindings for a top-centre rounded pill with synthetic text, compact and expanded sizes, hover deadlines, one mock pointer action and a clean exit. Demonstrate passive non-activation and shape-aware input | The probe can expand downward around its centre, respond to the mock action and exit without a remaining window or process |
| M0-03 Replay input and geometry checks | M0-02 | Record an editor-caret and browser-tab test on the real desktop. Check clicks on the visible pill, at a transparent corner inside its rectangular bounds and beyond the window. Repeat compact and expanded | Typed text returns to the same caret after hover and the mock action. Browser tabs receive clicks through transparent or uncovered points. Capture a recording and mark real-media R2 verification for M5 |
| M0-04 Decide the renderer | M0-03 | Record focus behavior, transparent hit testing, scaling, animation timing, memory and implementation complexity. Compare Direct2D/DirectComposition and Slint with the same probe if the initial approach needs a comparison | Decide on the simplest approach that passes the R2 probe and has a workable path to R8 and R10. If candidates fail, record the failing cases and keep production UI work behind this gate |

## Replay geometry

```mermaid
flowchart TD
    A["Editor has the caret"] --> B["Hover to expand"]
    B --> C["Click the mock action on the pill"]
    C --> D["Type at the original caret"]
    D --> E["Position a browser tab below a transparent corner"]
    E --> F["Click the corner and confirm tab selection"]
    F --> G["Repeat for compact and expanded shapes"]
```

Take provisional observations for DPI and explicit keyboard activation during the probe. M3 and M4 own full verification. Use the 250 ms hover and 400 ms leave thresholds from the PRD as the probe defaults, and record timing if the renderer animates the transition.

## Window lifetime

The thread running [`main`](../../src/main.rs) creates the window and waits in `GetMessageW`. Windows delivers input, timers and repaint requests through `DispatchMessageW` to `window_proc`. A thread-local `Cell<Probe>` keeps the small, copyable state on that thread. Each paint borrows a drawing context for the duration of `WM_PAINT`. Clicking **×** calls `DestroyWindow`. The resulting `WM_DESTROY` posts a quit message, which ends the loop and lets Rust return from `main`.

**Invi’s Rust exercise.** Change the first mock title in the [current track list](../../src/desktop/controller.rs), rebuild and check how a longer title fits both widths.
