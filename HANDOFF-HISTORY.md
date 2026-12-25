# INV Island handoff archive

Historical notes through the RC3 review, before Git initialization. Start with [the current handoff](HANDOFF.md).

**0.1.0-rc.3 is available for local testing. Shipping is on hold.** Verify the [portable Windows x64 ZIP](dist/INV-Island-0.1.0-rc.3-windows-x64.zip) against its [checksum](dist/INV-Island-0.1.0-rc.3-windows-x64.zip.sha256). Exit earlier instances from the tray, extract the ZIP and run `inv-island.exe`. See the [portable guide](implementation/PORTABLE.md).

[UI preview](implementation/evidence/rc3-preview.png) · [RC3 review and test record](implementation/M5-rc3-ui.md) · [Release blockers](implementation/M5-rc3-ui.md#remaining-checks)

RC3 retains the glass renderer with more restrained highlights and a solid high-contrast option. The portable build passed 25 isolated accessibility cycles. The 95th percentile over 30 open/close cycles was 13.376 ms. The live coding session, physical device checks and release verification remain open. There was no Git metadata in the workspace, so the ZIP and executable checksums identify the tested candidate.

## Earlier RC2 evidence

[Acceptance results and release blockers](implementation/M5-portable-release.md) · [Technical decisions](DECISIONS.md) · [Five-session review](implementation/M5-daily-review.md)

In the [manual walkthrough](implementation/M5-rc2-live.md), the tester confirmed both tab clicks, island playback actions, track return and Done. The probe confirmed completion and missed the reported playback controls. In the [foreground typing test](implementation/M5-rc2-live.md#foreground-typing-result), all four hover checks passed and 18 saved checkpoints showed the expected caret with media controls available. The editor lost focus after 4 minutes 18 seconds. Continuous typing through Done and automatic restoration after full screen remain open.

RC2 rechecks the cursor before hover transitions and preserves a pointer pin when assistive focus changes. The revised probe passed 25 cycles and 100 timer actions. Both five-minute idle samples remained on the clock. Launch with `--test-focus-5m` for the shortened coding check. A normal launch retains the 25-minute timer.

In the separate automated run, the five-minute timer completed in 300.104 seconds. All 300 edits kept thread activation, keyboard focus and the expected caret, with all 9,356 characters intact. The private desktop had no system foreground grant, physical pointer or Explorer tray. The muted local video played, but Windows did not select its session. See the [RC2 evidence and remaining blockers](implementation/M5-portable-release.md) for outstanding interaction, accessibility, display, power, offline and distribution checks.

| Area | Files |
|---|---|
| Static runtime and verified ZIP | `tools/package-m5.ps1`, `tools/setup-m0.ps1`, `Cargo.toml`, `Cargo.lock` |
| Frame timing and measurements | `src/desktop/mod.rs`, `tools/benchmark-m5.py` |
| Automated acceptance | `tools/private-m5.py`, `examples/session.rs`, `tools/session-m5.py`, `tools/inspect-m5.ps1`, `tools/check-m4-uia.ps1`, `tests/window.rs` |
| Interactive desktop | `tools/live-m5.py`, `tools/foreground-m5.py`, [RC2 results](implementation/M5-rc2-live.md) |
| Results | `implementation/evidence/`, [M5 record](implementation/M5-portable-release.md) |

## Previous M4 handoff

**M4 implemented. M5 has not started.** [Windows checks and skin recovery](implementation/M4-skins-accessibility.md) · [Design decisions](DECISIONS.md)

Run `target\release\inv-island.exe`. Choose **Obsidian** or **Monochrome** from the tray. **Open skin folder** leads to `%LOCALAPPDATA%\INVIsland\skins`. Edit the selected folder’s `skin.toml`. A failed edit keeps the last valid appearance and reports the problem in the tray. **Restore default skin** saves a numbered backup of modified Obsidian settings before restoring the bundled file. Use **Exit** to stop the app.

| Change | Files |
|---|---|
| Skin format, presets and dependencies | `src/skin.rs`, `skins/Obsidian/skin.toml`, `skins/Monochrome/skin.toml`, `Cargo.toml`, `Cargo.lock`, `src/main.rs` |
| Reload, selection, recovery and event loop | `src/desktop/skins.rs`, `src/desktop/tray.rs`, `src/desktop/mod.rs` |
| Windows UI Automation, artwork layout, palette and motion | `src/desktop/accessibility.rs`, `src/desktop/controller.rs`, `src/desktop/panel.rs`, `src/desktop/paint.rs`, `src/desktop/geometry.rs` |
| Verification | `src/desktop/tests.rs`, `tests/window.rs`, `tools/check-m4-uia.ps1`, tests next to the parser and loader |

Release `0.1.0-m4` has executable SHA-256 `abc1e9e823c939004cafac537c2a424243ad490643c271bd7fe5754ac8d8513c`. Formatting, Clippy, 41 tests in both profiles and the release build passed. The opt-in window regression passed on rerun. UI Automation, keyboard focus restoration, Flow Launcher and live skin recovery passed. The test processes were closed.

The local player worked under network restrictions using its own metadata. Windows session selection worked separately on the interactive desktop. The fully disconnected desktop check remains open. Reduced motion was tested with zero duration and a simulated preference. The actual Windows animation setting stayed enabled. M3’s physical checks remain pending.

## Previous M3 handoff

**M3 implemented. Physical verification remains open.** [Test results and replay steps](implementation/M3-windows-integration.md) · [Windows design decisions](DECISIONS.md)

Launch `target\release\inv-island.exe`. Windows chooses the active media source. With no session, hover over the idle clock to start a timer. The tray provides visibility, keyboard controls and Exit. The app was closed after testing.

Release `0.1.0-m3` has SHA-256 `3d8e0a9710d79d46eba96a5fd9d8627c14f1010b32c4313d0b478b0fb5697b47`. There is no Git commit ID.

| Change | Files |
|---|---|
| Session selection, callbacks, transport checks and thumbnail decoding | `src/desktop/media.rs`, `src/desktop/media/artwork.rs` |
| Island, tray, input, display and power events | `src/desktop/mod.rs`, `src/desktop/controller.rs`, `src/desktop/input.rs`, `src/desktop/geometry.rs`, `src/desktop/tray.rs` |
| Artwork and disabled buttons | `src/desktop/panel.rs`, `src/desktop/paint.rs` |
| Windows dependencies and optional local linker setup | `Cargo.toml`, `Cargo.lock`, `tools/setup-m0.ps1`. The helper now uses an absolute import path for Cargo dependency build scripts |
| Regression tests and silent Windows test player | `src/desktop/tests.rs`, `tests/window.rs`, `examples/session.rs` and tests beside the adapter and decoder |

Formatting, Clippy, 34 tests in both profiles and the release build passed. The opt-in window check passed on rerun. The island updated within one second in both directions between Chrome and the Windows desktop test player. During full-screen playback, the island hid and a hit test at its former position reached Chrome. The desktop player used a real Windows session with synthetic content.

The physical test pass is pending. This run kept the monitor at 125% and used simulated changes for 100% and 150%, display removal, lock, suspend and resume. M4 has not started.

## Previous M2 handoff

**Ready for Invi’s M2 review.** [Results and commands](implementation/M2-interactive-island.md) · [Desktop replay](implementation/M2-replay.mp4) · [Renderer decision](DECISIONS.md)

Release `0.1.0-m2` has executable SHA-256 `7ca548d56a437f24fe5defa1ab362999b5bc1ca2a5c0c0b51b003826d55e25da`. The workspace has no Git commit ID.

| Change | Files |
|---|---|
| Build, entry point, pin access and timed hide | `Cargo.toml`, `Cargo.lock`, `src/main.rs`, `src/lib.rs` |
| Windows event loop, focus, input and tray | `src/desktop/mod.rs`, `src/desktop/input.rs`, `src/desktop/tray.rs` |
| Mock tracks, controls, layout, motion and drawing | `src/desktop/controller.rs`, `src/desktop/panel.rs`, `src/desktop/geometry.rs`, `src/desktop/paint.rs`. These modules supersede the M0 probe and paint files |
| Regression checks | `src/desktop/tests.rs`, `tests/window.rs` |
| Results and links | `implementation/M2-interactive-island.md`, `implementation/M2-replay.mp4`, `implementation/M0-window-experiment.md`, `DECISIONS.md`, `HANDOFF.md` |

Formatting, Clippy, both 25-test runs, the opt-in Windows test and release build passed. The final desktop replay verified Tab, Shift+Tab, Enter, Escape, caret restoration, tray actions, Flow Launcher and corner clicks. Full-length timer boundaries used a fake clock. The app exited after testing. M3-01, following the Windows-selected media session, awaits milestone review.

## Previous M1 handoff

**Ready for Invi’s M1 review.** Build `0.1.0-m1` passed all 20 portable checks in debug, release and a standalone Rust test build. The [M1 results](implementation/M1-state-model.md) include commands, the library fingerprint and the replay trace. The workspace has no Git commit ID.

| Change | Files |
|---|---|
| Portable model, owned events and borrowed views | `src/lib.rs`, `src/timer.rs`, `src/interaction.rs` |
| Fake clock, event playback and tests | `src/replay.rs`, `src/tests.rs` |
| Version and Windows-only dependency | `Cargo.toml`, `Cargo.lock` |
| Platform entry point and existing M0 window code | `src/main.rs`, `src/probe.rs` |
| Evidence and decisions | `implementation/M1-state-model.md`, `DECISIONS.md`, `HANDOFF.md` |

Formatting, Clippy and the release build passed. The opt-in M0 pointer test was skipped during this portable run. Review the [completion timing](DECISIONS.md#m1--24-december-2026--completion-timing) before M2. The next planned task is M2-01, application and tray lifetime.

## Previous M0 handoff

**Ready for Invi’s M0 review.** The [results and commands](implementation/M0-window-experiment.md#windows-results), [recording](implementation/M0-replay.mp4) and [renderer decision](DECISIONS.md) cover the Windows experiment.

Build `0.1.0-m0` is identified by executable SHA-256 `89210f3af3d34642e7673ade68794005c3e493350187dd5bd1bee16f717e300c`. The workspace has no Git repository or commit ID.

| Change | Files |
|---|---|
| Rust project and reproducible dependency versions | `Cargo.toml`, `Cargo.lock`, `.gitignore` |
| Window, hover deadlines, simulated controls and artwork | `src/main.rs`, `src/paint.rs` |
| Interactive desktop regression test | `tests/window.rs` |
| Optional local build setup | `tools/setup-m0.ps1` |
| M0 evidence and review | `implementation/M0-window-experiment.md`, `implementation/M0-replay.mp4`, `DECISIONS.md`, `HANDOFF.md` |

Formatting, Clippy, test compilation, the opt-in desktop test and release builds passed. The missing MSVC linker was resolved locally. Windows Notepad supplied the caret evidence after Notepad++ failed to launch. The test process exited. Review the recorded synthetic R2 result before authorizing M1.
