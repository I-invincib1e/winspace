# INV Island · Next session

**28 December 2026 · P2.2 motion & P2.3 optimizations verified · Ready for P2.4 review or private-desktop re-profile**

Read the [RC3 acceptance matrix](RC3-acceptance.md) and [PRD sections 1, 4 and 7](PRD.md). M0–M4 and M5 (`0.1.0-rc.3`) are implemented and verified across unit, offscreen, private-desktop, and live Explorer-desktop suites. Keep the `0.1` release candidate separate from experimental Phase 2 builds.

The [Phase 2 plan](PHASE-2.md) prioritizes motion/rendering profiling (`P2.1–P2.3`) and Mac-inspired controls (`P2.4`). [P2.0 Skydive](milestones/P2-skydive.md) (`611b088`), [P2.1 Profiling](milestones/P2-1-profile.md), [P2.2 Motion + P2.3 Backdrop](milestones/P2-2-motion.md), and [P2.3 Optimization](milestones/P2-3-optimize.md) are complete. After Phase 2 finishes, the next major feature direction is native Rust voice + screen vision + desktop control (`Option C`, model-agnostic DOIT/Skydive architecture).

## Resume here

1. Review [P2.4 Quick Controls](PHASE-2.md#p24-implementation-if-quick-focus-wins) against the daily-use signals before implementing UI changes (and optionally run one non-intrusive `tools/private-m5.py` full profile on a private desktop if post-artwork/control numbers are needed in JSON).
2. Complete any remaining physical-only RC3 checks (real sleep/wake, physical 100%/150% DPI & monitor removal, offline broker trace, and clean-Windows distribution verification) before tagging `0.1.0`.
3. After Phase 2 completes, design and build **Option C** (native Rust WASAPI voice, DXGI/GDI screen vision, `SendInput` + UIA control, cursor overlay, and `PolicyEngine` approval layer with swappable LLM/STT/TTS providers).

## What to trust

- `main` holds `0.1.0-rc.3` plus Phase 2 planning (`09259f5`), opt-in Skydive (`611b088`), manual-pass record (`50719cf`), `docs/` reorganization, P2.2 motion/scheduling (`4338a3f`, `b49d1fc`), backdrop scanlines (`d4ba0da`, `ba06667`), and P2.3 text/artwork/control optimizations.
- The [P2.3 text paired comparison](evidence/phase2/p2-3-text-paired.json) recorded `text_us` falling from `1,090–1,229 µs` (`13.4–35.2 ms` max) to `3–4 µs` (`<= 2.2 ms` max), `txt_alloc` dropping from `14` to `0`, and `gdi_post = 1`.
- Artwork (`ART_CACHE` with `Weak` eviction), `control`/`symbol` scanline & trig optimizations, `dispatch_start` Frame-1 anchoring, and hide/lock/destroy cache clearing are verified by headless byte-for-byte pixel and deadline unit tests (`60` default + `--features profile` tests passing).

## Working files

Core portable state lives in `src/lib.rs`, `src/timer.rs`, `src/interaction.rs`, `src/replay.rs`, and `src/skin.rs`. Windows integration lives in `src/desktop/`. Documentation and evidence live under `docs/` ([README](../README.md)).

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked`, and `cargo build --release --offline --locked`. The [packager](../tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
