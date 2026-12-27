# INV Island · Next session

**28 December 2026 · P2.2 motion implemented · P2.3 backdrop optimization verified**

Read the [RC3 acceptance matrix](RC3-acceptance.md) and [PRD sections 1, 4 and 7](PRD.md). M0–M4 and M5 (`0.1.0-rc.3`) are implemented and verified across unit, offscreen, private-desktop, and live Explorer-desktop suites. Keep the `0.1` release candidate separate from experimental Phase 2 builds.

The [Phase 2 plan](PHASE-2.md) prioritizes motion/rendering profiling (`P2.1–P2.3`) and Mac-inspired controls (`P2.4`). [P2.0 Skydive](milestones/P2-skydive.md) (`611b088`) and [P2.1 Profiling](milestones/P2-1-profile.md) are complete. After Phase 2 finishes, the next major feature direction is native Rust voice + screen vision + desktop control (`Option C`, model-agnostic DOIT/Skydive architecture).

## Resume here

1. Continue **P2.3** from the [motion and rendering measurements](milestones/P2-2-motion.md). Compare one renderer change at a time with `tools/profile-p2.py --compare-exe`. Check shape drawing, text masks and unchanged regions during timer ticks. Keep the existing simple surface lifetime unless measurements justify a cache.
2. Investigate the long intervals during track changes (117.461 ms maximum) and the 125% sweep (99.169 ms maximum). Correlate phase and submission timestamps. Verify displayed animation and real pointer reversals on the primary monitor. Synthetic DPI and submission times cover only part of the interaction contract.
3. Complete any remaining physical-only RC3 checks (real sleep/wake, physical 100%/150% DPI & monitor removal, offline broker trace, and clean-Windows distribution verification) before tagging `0.1.0`.
4. After Phase 2 completes, design and build **Option C** (native Rust WASAPI voice, DXGI/GDI screen vision, `SendInput` + UIA control, cursor overlay, and `PolicyEngine` approval layer with swappable LLM/STT/TTS providers).

## What to trust

- `main` holds `0.1.0-rc.3` plus Phase 2 planning (`09259f5`), opt-in Skydive (`611b088`), manual-pass record (`50719cf`), and `docs/` reorganization.
- The [P2.1 baseline](evidence/phase2/p2-1-baseline.json) recorded 42.62 ms median startup, 0.013–0.026% idle CPU and 16.86 ms p95 for 30 media + focus cycles at 125%. Its DPI sweep ended the preceding track test on a placeholder. Use the new verified-cover runs for comparisons across DPI.
- Motion commits `4338a3f` and `b49d1fc` use native-scale layers, absolute frame deadlines and clipped control bounds. See the [frame samples](evidence/phase2/p2-2-motion.png) and [measurement notes](milestones/P2-2-motion.md) before comparing builds.
- The [full profile](evidence/phase2/p2-3-full.json) for `d4ba0da` recorded 8.812 ms p95 across 30 media + focus + cover cycles at 125%, 25.84 ms median startup and five clock submissions in each 300 s idle window. The [paired comparison](evidence/phase2/p2-3-paired.json) confirmed lower backdrop cost at all three scales. Both skins passed ten private UI Automation cycles each.

## Working files

Core portable state lives in `src/lib.rs`, `src/timer.rs`, `src/interaction.rs`, `src/replay.rs`, and `src/skin.rs`. Windows integration lives in `src/desktop/`. Documentation and evidence live under `docs/` ([README](../README.md)).

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked`, and `cargo build --release --offline --locked`. The [packager](../tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
