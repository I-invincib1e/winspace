# INV Island · Next session

**Latest Liquid verification** — See the [private desktop results](evidence/liquid/journey/README.md) and [current handoff](../HANDOFF.md). These supersede the earlier Liquid build, test counts and live launch checklist below. Keep the renderer opt-in.

**28 December 2026 · Experimental `--liquid` Liquid Glass redesign implemented & verified · Option C spec preserved**

See [Liquid Audit](LIQUID-AUDIT.md), [DECISIONS](DECISIONS.md), and [Option C Spec](OPTION-C-SPEC.md). Default `0.1` (`inv-island.exe`) and `--cards` paths remain intact; the new Liquid Glass renderer, SDF morphing engine, spring physics, content-driven layout, extended skin config, and visual contact sheets live behind `--liquid`.

## Resume here

1. **Review / promote `--liquid` or layer Option C ([OPTION-C-SPEC.md](OPTION-C-SPEC.md)):**
   - **Visual evidence (`150% DPI`):** Regenerate anytime with `powershell -NoProfile -ExecutionPolicy Bypass -File tools\preview-liquid.ps1` and inspect [liquid-overview.png](evidence/liquid/liquid-overview.png), [liquid-motion-sheet.png](evidence/liquid/liquid-motion-sheet.png), [liquid-split-sheet.png](evidence/liquid/liquid-split-sheet.png), and [liquid-materials.png](evidence/liquid/liquid-materials.png).
   - **Live launch check:** Run `target\release\inv-island.exe --liquid` interactively to evaluate dark optical glass, hover/proximity microinteractions, split Music+Focus click-through gaps, and optional TOML `[material]`/`[motion]`/`[geometry]`/`[interaction]` tuning; record a `0.25x` screen video if slow-motion video playback evidence is wanted alongside the PNG contact sheets.
   - **Option C (`--features assistant`):** Ready to start per [OPTION-C-SPEC.md](OPTION-C-SPEC.md) (`voice.rs`, `vision.rs`, `control.rs` + `overlay.rs`, `json.rs` + `provider.rs` + `policy.rs`) once ready.
2. **Deferred manual/physical gates (do when ready to sign off `0.1.0`):**
   - Live interactive `--cards` smoke (`Shelf` OLE drag-and-drop, `Quick note`, `Volume mixer` / `Bluetooth`, `MediaPulse`, `Win+L` wipe) and `2b690bf` `--features profile` timings.
   - Remaining physical RC3 checks in [RC3-acceptance.md](RC3-acceptance.md) (real sleep/wake, physical 100%/150% DPI & monitor removal, offline broker trace, clean-Windows package test) and the [five-session daily review](milestones/M5-daily-review.md).

## What to trust

- **Experimental `--liquid` working tree (uncommitted on top of `2668bc1`):** `src/desktop/liquid/{mod.rs, types.rs, layout.rs, physics.rs, sdf.rs, material.rs, bridge.rs, tests.rs}`, extended skin schema in `src/skin.rs`, hooks in `src/desktop/{mod.rs, controller.rs, accessibility.rs, paint.rs}`, `tools/preview-liquid.ps1`, [LIQUID-AUDIT.md](LIQUID-AUDIT.md), and 4 regenerated evidence sheets under [docs/evidence/liquid/](evidence/liquid/).
- **Verified checks on final tree (`28 December 2026`):**
  - `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, and `cargo clippy --all-targets --offline --locked --features skydive,profile -- -D warnings` (all exited `0`).
  - `cargo build --release --offline --locked` (`target\release\inv-island.exe` SHA-256: `14AC24242CC7E82FFCD54835A796D3BE7787D7E597263B93F8D3981DD6EA3C9C`).
  - `cargo test --offline --locked` outside AppContainer sandbox: **`115 passed; 0 failed; 3 ignored`** (`24` lib + `91` bin including **`38`** `desktop::liquid` tests and `desktop::shelf::tests`; `2` MP4 media fixture tests and `1` interactive window test ignored).
  - `cargo test --offline --locked --features skydive`: **`118 passed; 0 failed; 4 ignored`**.
  - `cargo test --offline --locked --features profile`: **`115 passed; 0 failed; 3 ignored`**.
  - Offscreen preview generator `tools\preview-liquid.ps1` (`7` `desktop::liquid::tests`, `0.45 s`).
  - Private-desktop `--features profile` A/B comparison (`120 DPI`, Obsidian, 20 Music+Focus+Cover cycles): `--liquid` `0.0%` idle CPU, `0` idle redraws, `2.562 MiB` idle / `6.523 MiB` post-workload USS, `1` GDI handle, `5.935 ms` p50 / `11.67 ms` p95 frame time (`7.59 ms` p50 / `15.075 ms` p95 intervals).

## Working files

Core portable state lives in `src/lib.rs`, `src/timer.rs`, `src/interaction.rs`, `src/replay.rs`, and `src/skin.rs`. Windows integration lives in `src/desktop/` (`liquid/` for the `--liquid` presentation/physics/SDF/material pipeline; `shelf.rs` and `clipboard.rs` for Shelf/Notes; `panel/workspace.rs` for legacy `--cards`). Documentation and evidence live under `docs/` ([README](../README.md)).

Run `git status -sb` first. Use `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo test --offline --locked`, and `cargo build --release --offline --locked` (run outside the AppContainer sandbox when exercising `desktop::shelf::tests`). The [packager](../tools/package-m5.ps1) refuses to overwrite an existing ZIP. The local branch tracks `origin/main`.
