# INV Island · Next session

**M5 only · 25 December 2026 · RC3 built · Release on hold**

Read the [RC3 acceptance matrix](implementation/RC3-acceptance.md) and [PRD sections 1, 4 and 7](INV-Island-PRD.md). M0–M4 are implemented. The M0 prompt at the end of the PRD is historical. Avoid new features until acceptance is complete.

The [Phase 2 proposal](PHASE-2.md) and [Apple and Mac research](implementation/PHASE-2-research.md) are for the review after 0.1. Finish M5 and the [five daily sessions](implementation/M5-daily-review.md) before choosing a feature.

## Resume here

1. Verify the RC3 hashes in the matrix. On a quiet Windows desktop, rehearse with `--test-focus-5m` and the [foreground harness](tools/foreground-m5.py) using `--require-music`. This checks for media controls, including paused playback. Confirm the intended track is playing separately.
2. Then run the PRD’s normal **25-minute** coding session with music, track changes, skin reload, browser clicks and typing after Done. Record results against RC3. Coordinate disruptive checks with the user first.
3. Work through the remaining hardware, offline, accessibility and performance checks in the matrix. Keep the automatic full-screen recovery test as a regression.

## What to trust

- Git source baseline `9ff7f1c` on `main` captured the project after RC3 was built. The package hashes identify the tested binary. ZIPs, recordings, machine-specific Cargo settings and build output remain local.
- [RC3 review](implementation/M5-rc3-ui.md) and [preview](implementation/evidence/rc3-preview.png) cover the native glass renderer, opaque Monochrome, timer ring, typography and control feedback. Debug and release each passed 49 standard tests. Isolated playback passed. The packaged binary passed 25 UI Automation cycles and the motion target on a private desktop.
- [RC3 observations](implementation/RC3-acceptance.md#foreground-and-recovery-evidence) through `79b5ffa` include a complete foreground rehearsal without media, an interrupted music trial and successful full-screen recovery. The music workflow remains open.

## Working files

Rust state lives in `src/lib.rs` and `src/timer.rs`. Windows events enter `src/desktop/mod.rs`. The controller builds panels, the renderer draws them, and UI Automation shares their control bounds. See [decisions](DECISIONS.md), [portable instructions](implementation/PORTABLE.md) and [older handoffs](HANDOFF-HISTORY.md) as needed.

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked` and `cargo build --release --offline --locked` on a configured Windows MSVC host. The [packager](tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
