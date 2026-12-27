# INV Island · Next session

**27 December 2026 · P2.1 baseline profiled & recorded · Ready for P2.2 motion and scheduling**

Read the [RC3 acceptance matrix](RC3-acceptance.md) and [PRD sections 1, 4 and 7](PRD.md). M0–M4 and M5 (`0.1.0-rc.3`) are implemented and verified across unit, offscreen, private-desktop, and live Explorer-desktop suites. Keep the `0.1` release candidate separate from experimental Phase 2 builds.

The [Phase 2 plan](PHASE-2.md) prioritizes motion/rendering profiling (`P2.1–P2.3`) and Mac-inspired controls (`P2.4`). [P2.0 Skydive](milestones/P2-skydive.md) (`611b088`) and [P2.1 Profiling](milestones/P2-1-profile.md) are complete. After Phase 2 finishes, the next major feature direction is native Rust voice + screen vision + desktop control (`Option C`, model-agnostic DOIT/Skydive architecture).

## Resume here

1. Implement **P2.2** per [PHASE-2.md](PHASE-2.md): improve [geometry.rs](../src/desktop/geometry.rs), [paint.rs](../src/desktop/paint.rs), and [mod.rs](../src/desktop/mod.rs) together (continuous retargeted mid-transition reversals, crossfade/native-scale text clarity, and absolute frame-deadline scheduling instead of post-render `10 ms` wait) and verify at `100%`, `125%`, and `150%`.
2. Proceed to **P2.3** optimizing the measured [P2.1 bottlenecks](milestones/P2-1-profile.md) (`backdrop` + `shapes` rasterization, `text` GDI font/mask churn, `1 Hz` tick redraws, and bounded reusable DIB surfaces) one change per A/B comparison against [p2-1-baseline.json](evidence/phase2/p2-1-baseline.json).
3. Complete any remaining physical-only RC3 checks (real sleep/wake, physical 100%/150% DPI & monitor removal, offline broker trace, and clean-Windows distribution verification) before tagging `0.1.0`.
4. After Phase 2 completes, design and build **Option C** (native Rust WASAPI voice, DXGI/GDI screen vision, `SendInput` + UIA control, cursor overlay, and `PolicyEngine` approval layer with swappable LLM/STT/TTS providers).

## What to trust

- `main` holds `0.1.0-rc.3` plus Phase 2 planning (`09259f5`), opt-in Skydive (`611b088`), manual-pass record (`50719cf`), and `docs/` reorganization.
- **Verified on 27 December 2026 (P2.1):** [src/desktop/profile.rs](../src/desktop/profile.rs) (`--features profile`) + [tools/profile-p2.py](../tools/profile-p2.py) captured the full baseline in [p2-1-baseline.json](evidence/phase2/p2-1-baseline.json), confirming `42.62 ms` startup, `0.013–0.026%` idle CPU, `1.29–2.13 MiB` USS, `1` GDI handle at rest across 100 expansions, and identifying CPU rasterization (`67%`), GDI text (`17%`), and post-render `10 ms` wait scheduling (`16.86 ms` p95 at 125%, `22.00 ms` p95 at 150% for Media+Focus+Cover) as the top bottlenecks.

## Working files

Core portable state lives in `src/lib.rs`, `src/timer.rs`, `src/interaction.rs`, `src/replay.rs`, and `src/skin.rs`. Windows integration lives in `src/desktop/`. Documentation and evidence live under `docs/` ([README](../README.md)).

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked`, and `cargo build --release --offline --locked`. The [packager](../tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
