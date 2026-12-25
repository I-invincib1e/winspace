# INV Island · Next session

**25 December 2026 · RC3 acceptance open · Separate Phase 2 Skydive pilot**

Read the [RC3 acceptance matrix](implementation/RC3-acceptance.md) and [PRD sections 1, 4 and 7](INV-Island-PRD.md). M0–M4 are implemented. The M0 prompt at the end of the PRD is historical. Keep the release candidate and pilot separate.

The [Phase 2 plan](PHASE-2.md) prioritizes motion, performance and a small set of Mac-inspired controls. [Open Skydive](implementation/P2-skydive.md) is the only assistant action in the opt-in build. Invi verified it from the live tray menu. Commit `611b088` covers the Rust changes, build instructions and test results. Ordinary builds and the RC3 archive have no launcher.

## Resume here

1. Invi manually passed coding with music. Reconcile the build, duration and steps covered against the RC3 matrix. Check only outstanding items. The [foreground harness](tools/foreground-m5.py) is an optional five-minute regression.
2. Work through the remaining hardware, offline, accessibility, performance and packaging checks. Coordinate disruptive checks with the user first. Retain the automatic full-screen recovery regression.
3. Use the [five-day review](implementation/M5-daily-review.md) for recurring workflow issues. For Phase 2, measure motion and resource use on the same machine before tuning.

## What to trust

- Git source baseline `9ff7f1c` on `main` captured the project after RC3 was built. The package hashes identify the tested binary. ZIPs, recordings, machine-specific Cargo settings and build output remain local.
- [RC3 review](implementation/M5-rc3-ui.md) and [preview](implementation/evidence/rc3-preview.png) cover the native glass renderer, opaque Monochrome, timer ring, typography and control feedback. Debug and release each passed 49 standard tests. Isolated playback passed. The packaged binary passed 25 UI Automation cycles and the motion target on a private desktop.
- [RC3 observations](implementation/RC3-acceptance.md#foreground-and-recovery-evidence) through `79b5ffa` include a complete foreground rehearsal without media, an interrupted automated music trial and successful full-screen recovery. The later manual music check passed.

## Working files

Rust state lives in `src/lib.rs` and `src/timer.rs`. Windows events enter `src/desktop/mod.rs`. The controller builds panels, the renderer draws them, and UI Automation shares their control bounds. See [decisions](DECISIONS.md), [portable instructions](implementation/PORTABLE.md) and [older handoffs](HANDOFF-HISTORY.md) as needed.

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked` and `cargo build --release --offline --locked` on a configured Windows MSVC host. The [packager](tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
