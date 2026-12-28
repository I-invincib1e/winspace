# INV Island · Next session

**28 December 2026 · Phase 2 considered complete by owner · Option C spec ready for 4-agent parallel build**

Read the [Option C Spec](OPTION-C-SPEC.md) first, alongside [DECISIONS](DECISIONS.md) and [RC3 acceptance](RC3-acceptance.md). M0–M4, `0.1.0-rc.3`, and Phase 2 (`P2.0–P2.4` through `5fb8fbb`) are complete per owner direction (`28 December 2026`). Keep `0.1.0-rc.3` isolated under `dist/` while building Option C behind `--features assistant`.

## Resume here

1. **Confirm & start Option C ([OPTION-C-SPEC.md](OPTION-C-SPEC.md)):**
   - **Step 0 (Coordinator):** Add `[features] assistant` to `Cargo.toml` (using only cached `windows` `0.62.2` features—zero new crates) and scaffold shared types in `src/assistant/mod.rs`.
   - **Step 1 (4 parallel agents on disjoint files):** Launch **Agent 1** (`voice.rs`), **Agent 2** (`vision.rs`), **Agent 3** (`control.rs` + `overlay.rs`), and **Agent 4** (`json.rs` + `provider.rs` + `policy.rs`) per section 4 of [OPTION-C-SPEC.md](OPTION-C-SPEC.md).
   - **Step 2 (Coordinator integration):** Wire `Card::Assistant` / `--assistant` into `src/lib.rs`, `src/desktop/mod.rs`, `src/desktop/controller.rs`, and `src/desktop/panel/`, connect `PrivacyStatus.mic` and lock/exit wipes, and verify all feature combinations.
2. **Deferred manual/physical gates (do when ready to sign off `0.1.0` or promote `--cards`):**
   - Live interactive `--cards` smoke (`Shelf` OLE drag-and-drop, `Quick note`, `Volume mixer` / `Bluetooth`, `MediaPulse`, `Win+L` wipe) and `2b690bf` `--features profile` timings.
   - Remaining physical RC3 checks in [RC3-acceptance.md](RC3-acceptance.md) (real sleep/wake, physical 100%/150% DPI & monitor removal, offline broker trace, clean-Windows package test) and the [five-session daily review](milestones/M5-daily-review.md).

## What to trust

- `main` (`5fb8fbb` plus today's Option C spec/doc update) holds `0.1.0-rc.3`, `docs/` reorganization (`7197e28`), P2.2 motion/scheduling (`4338a3f`, `b49d1fc`), backdrop scanlines (`d4ba0da`, `ba06667`), P2.3 optimizations (`cc45327`), P2.4 workspace cards (`2a9c529`, `c44170b`, `2b690bf`), and verified P2.4 UIA logs & previews (`5fb8fbb`).
- **Verified on `5fb8fbb` (28 December 2026):** `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo build --release --offline --locked` (`SHA-256: 0ce77bad1dca50f370002ff484dfca22ce10cbadf32a37572d037ba35a073504`), **`76`** default tests (`24` lib + `52` bin; `3` ignored; `desktop::shelf::tests` require running outside AppContainer sandbox for local `QueryDosDeviceW`), **`79`** `--features skydive` tests (`4` ignored), offscreen `workspace_previews_fit_all_scales_and_keep_clickable_controls_separate` & `workspace_motion_story`, and [P2.4 private-desktop UIA](evidence/phase2/p2-4-uia.log) across `Obsidian` & `Monochrome` (3 cycles each for standard and `--cards`).
- Note that [P2.4 paired timings](evidence/phase2/p2-4-paired.json) and [P2.3 text paired comparison](evidence/phase2/p2-3-text-paired.json) were recorded on `2a9c529` / `cc45327` prior to `2b690bf`.

## Working files

Core portable state lives in `src/lib.rs`, `src/timer.rs`, `src/interaction.rs`, `src/replay.rs`, and `src/skin.rs`. Windows integration lives in `src/desktop/` (`shelf.rs` and `clipboard.rs` for Shelf/Notes; `panel/workspace.rs` for workspace cards). Option C modules will live under `src/assistant/`. Documentation and evidence live under `docs/` ([README](../README.md)).

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked`, and `cargo build --release --offline --locked` (run outside the AppContainer sandbox when exercising `desktop::shelf::tests`). The [packager](../tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
