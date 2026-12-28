# INV Island · Next session

**28 December 2026 · P2.4 `--cards` (`Activity`, `Controls`, `Shelf`, `Notes`) verified in unit/offscreen/UIA · Ready for interactive testing & next feature step**

Read the [RC3 acceptance matrix](RC3-acceptance.md) and [PRD sections 1, 4 and 7](PRD.md). M0–M4 and M5 (`0.1.0-rc.3`) are implemented and verified across unit, offscreen, private-desktop, and live Explorer-desktop suites. Keep the `0.1` release candidate separate from experimental Phase 2 builds.

The [Phase 2 plan](PHASE-2.md) prioritizes motion/rendering profiling (`P2.1–P2.3`) and Mac-inspired controls (`P2.4`). [P2.0 Skydive](milestones/P2-skydive.md) (`611b088`), [P2.1 Profiling](milestones/P2-1-profile.md), [P2.2 Motion + P2.3 Backdrop](milestones/P2-2-motion.md), and [P2.3 Optimization](milestones/P2-3-optimize.md) are complete, and [P2.4 Workspace Cards](milestones/P2-4-cards.md) (`2b690bf`) now wires **Activity**, **Controls**, **Shelf** (OLE `IDropTarget`), **Notes**, compact jump chips, and **Media Pulse** behind `--cards`. After Phase 2 finishes, the next major feature direction is native Rust voice + screen vision + desktop control (`Option C`, model-agnostic DOIT/Skydive architecture).

## Resume here

1. **Interactive `--cards` test & P2.5 comparison:** Launch `cargo run --release --offline --locked -- --cards` and manually verify Explorer OLE drag-and-drop onto **Shelf**, **Reveal**, **Quick note** editing/copy/paste, **MediaPulse** on real track transitions, **Volume mixer** / **Bluetooth** Settings handoff, `Win+L` lock clearing, and typing at the editor caret after `Escape` / `Quick Hide` + tray **Show**. Record `2b690bf` paired `--features profile` timings if profiling `Shelf`/`Notes`.
2. **0.1 baseline & daily log:** Fill out the [five-session daily review](milestones/M5-daily-review.md) and complete the remaining physical-only RC3 checks (real sleep/wake, physical 100%/150% DPI & monitor removal, offline broker trace, and clean-Windows distribution test) before tagging `0.1.0` or deciding on `--cards` promotion.
3. **Quick Focus (`P2.4`) or Option C (`P3`):** Decide whether to add `[25 min] [15 min] [5 min]` Quick Focus to `Activity` (currently still a proposal in [PHASE-2.md](PHASE-2.md)) or begin designing **Option C** (native Rust WASAPI voice, DXGI/GDI screen vision, `SendInput` + UIA control, cursor overlay, and `PolicyEngine` approval layer with swappable LLM/STT/TTS providers).

## What to trust

- `main` holds `0.1.0-rc.3`, `docs/` reorganization (`7197e28`), P2.2 motion/scheduling (`4338a3f`, `b49d1fc`), backdrop scanlines (`d4ba0da`, `ba06667`), P2.3 optimizations (`cc45327`), P2.4 cards (`2a9c529`, `c44170b`, `2b690bf`), and today's updated docs, previews, and UIA evidence (`p2-4-uia.log`).
- **Verified on 28 December 2026:** `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo build --release --offline --locked` (`SHA-256: 0ce77bad1dca50f370002ff484dfca22ce10cbadf32a37572d037ba35a073504`), **`76`** default tests (`24` lib + `52` bin; `3` ignored; `desktop::shelf::tests` require running outside AppContainer sandbox for local `QueryDosDeviceW`), **`79`** `--features skydive` tests (`4` ignored), offscreen `workspace_previews_fit_all_scales_and_keep_clickable_controls_separate` & `workspace_motion_story`, and [P2.4 private-desktop UIA](evidence/phase2/p2-4-uia.log) across `Obsidian` & `Monochrome` (3 cycles each for standard and `--cards`).
- Note that [P2.4 paired timings](evidence/phase2/p2-4-paired.json) and [P2.3 text paired comparison](evidence/phase2/p2-3-text-paired.json) were recorded on `2a9c529` / `cc45327` prior to `2b690bf`.

## Working files

Core portable state lives in `src/lib.rs`, `src/timer.rs`, `src/interaction.rs`, `src/replay.rs`, and `src/skin.rs`. Windows integration lives in `src/desktop/` (`shelf.rs` and `clipboard.rs` for Shelf/Notes; `panel/workspace.rs` for workspace cards). Documentation and evidence live under `docs/` ([README](../README.md)).

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked`, and `cargo build --release --offline --locked`. The [packager](../tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
