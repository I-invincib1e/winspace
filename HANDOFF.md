# INV Island · Next session

**M5 only · 25 December 2026 · RC3 built · Release on hold**

Read the [RC3 acceptance matrix](implementation/RC3-acceptance.md) and [PRD sections 1, 4 and 7](INV-Island-PRD.md). M0–M4 are implemented. The M0 prompt at the end of the PRD is historical. Avoid new features until acceptance is complete.

## Resume here

1. Verify RC3 against the hashes in the matrix. The [foreground harness](tools/foreground-m5.py) still accepts only RC2. Before using it, support the verified RC3 hash and retain process, window, focus and interrupted-timer safeguards. Keep evidence separate by build.
2. On a quiet Windows desktop, reproduce the earlier issue where the island sometimes stayed hidden after returning from full screen. Test automatic recovery without injecting a recheck. Record whether the editor loses focus and which window is foreground.
3. Use `--test-focus-5m` for a rehearsal. Then run the PRD’s normal **25-minute** coding session with music, track changes, skin reload, browser clicks and typing after Done. Record results against RC3. Coordinate disruptive checks with the user first.

## What to trust

- Git source baseline `9ff7f1c` on `main` captured the project after RC3 was built. The package hashes identify the tested binary. ZIPs, recordings, machine-specific Cargo settings and build output remain local.
- [RC3 review](implementation/M5-rc3-ui.md) and [preview](implementation/evidence/rc3-preview.png) cover the native glass renderer, opaque Monochrome, timer ring, typography and control feedback. Debug and release each passed 49 standard tests. Isolated playback passed. The packaged binary passed 25 UI Automation cycles and the motion target on a private desktop.
- [RC2 history](implementation/M5-rc2-live.md) includes a foreground interruption at 4 min 18 s. Its cause is unresolved. The earlier isolated run cannot certify real editor focus.

## Working files

Rust state lives in `src/lib.rs` and `src/timer.rs`. Windows events enter `src/desktop/mod.rs`. The controller builds panels, the renderer draws them, and UI Automation shares their control bounds. See [decisions](DECISIONS.md), [portable instructions](implementation/PORTABLE.md) and [older handoffs](HANDOFF-HISTORY.md) as needed.

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked` and `cargo build --release --offline --locked` on a configured Windows MSVC host. The [packager](tools/package-m5.ps1) refuses to overwrite an existing ZIP. No remote or public release is configured.
