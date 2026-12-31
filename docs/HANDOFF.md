# INV Island · Next Session

**Updated:** 30 December 2026 · See [root HANDOFF.md](../HANDOFF.md), [Phase 3 Status](phase3/STATUS.md), and [Phase 3 Decisions](phase3/DECISIONS.md).

Phase 3 (`--liquid`) Visual Redesign is verified across `96`, `120`, and `144 DPI`, and **Option C (`--features assistant`, `src/assistant/`)** is now implemented behind `--features assistant`, while default `0.1` and opt-in `--cards` remain intact.

## Resume Here

1. **Commit/push Option C implementation (if ready):** Stage `Cargo.toml`, `src/`, `README.md`, `HANDOFF.md`, `docs/HANDOFF.md`, and `docs/OPTION-C-SPEC.md` on top of `654fa8c` (keeping local `AGENTS.md` untracked).
2. **Manual interactive checks on live desktop (`cargo run --release --offline --locked --features assistant -- --liquid` or `--assistant`):**
   - Test Option C end-to-end with your real microphone + `OPENAI_API_KEY` / `GEMINI_API_KEY` / local Ollama: voice push-to-talk + `PrivacyStatus.mic` dot, screen capture (`Screen: On/Off`), `PolicyEngine` approval + mint reticle + `SendInput`, and `Esc` cancel / `Win+L` buffer wipe.
   - Check real desktop glass contrast, pointer specular lighting, click-through split gap, real SMTC media sessions, Explorer OLE file drop onto Shelf, and physical RC3 / `0.1.0` release gates in [RC3-acceptance.md](RC3-acceptance.md).
3. **Optional next engineering scope:**
   - Wire real OS write adapters for Volume/Mute/OutputDevice/Brightness/SMTC seek (`ADR-02` currently keeps those sliders read-only while `OpenMixer` & `OpenBluetooth` remain live).
   - Package portable release ZIP (`tools/package-m5.ps1`) and decide whether to promote `--liquid` over `0.1`.

## Current Verified Snapshot

- **Assistant Release binary (`--release --features assistant`):** `target\release\inv-island.exe` (`SHA-256: 1ECD36E9DBD942F8D0BFC27105100C6ADF679F5AECFF924A1C6CF7D89001AA11`)
- **Automated suite (`cargo test --offline --locked` / `--features assistant` / `--all-features`):** `134 passed` (default) / `158 passed` (`assistant`) / `161 passed` (`all-features`), `0` warnings across strict Clippy (`default` & `--all-features`).
- **Private-desktop `check-liquid` (`--features profile`):**
  - `96 DPI`: `total_ms p50=2.003 / p95=3.006`, `over_6_94ms=0/1129`, `56` UIA samples
  - `120 DPI`: `total_ms p50=3.234 / p95=5.504`, `over_6_94ms=25/1036`, `37` UIA samples
  - `144 DPI`: `total_ms p50=3.831 / p95=5.315`, `over_6_94ms=0/1114`, `51` UIA samples

## Key Working Paths

- Core portable model & skins: `src/{lib.rs, timer.rs, interaction.rs, replay.rs, skin.rs}`
- Liquid Glass pipeline: `src/desktop/liquid/{mod.rs, types.rs, layout.rs, physics.rs, sdf.rs, material.rs, bridge.rs, journey.rs, tests.rs}`
- Desktop host & legacy cards: `src/desktop/{mod.rs, controller.rs, accessibility.rs, paint.rs, panel.rs, media.rs, shelf.rs, clipboard.rs, skins.rs, profile.rs}`
- Tooling & visual evidence: `tools/`, `docs/phase3/`, `docs/evidence/liquid/`
