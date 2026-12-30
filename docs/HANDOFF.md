# INV Island · Next Session

**Updated:** 30 December 2026 · See [root HANDOFF.md](../HANDOFF.md), [Phase 3 Status](phase3/STATUS.md), and [Phase 3 Decisions](phase3/DECISIONS.md).

Phase 3 (`--liquid`) Visual Redesign is complete and verified across `96`, `120`, and `144 DPI` (`0/1129`, `25/1036`, and `0/1114` frames over `6.94 ms`), while default `0.1` and opt-in `--cards` remain intact.

## Resume Here

1. **Commit/push final verification & handoff polish (if ready):** Stage updated `src/desktop/liquid/physics.rs`, `HANDOFF.md`, `docs/HANDOFF.md`, `docs/phase3/{STATUS.md, DECISIONS.md}`, and `README.md` on top of `81fc39e` (keeping local `AGENTS.md` untracked and `.mp4` / `dist/` / `target/` ignored).
2. **Manual interactive checks on live desktop (`target\release\inv-island.exe --liquid`):**
   - Check real desktop glass contrast, pointer specular lighting, click-through split gap, real SMTC media sessions, Explorer OLE file drop onto Shelf, Quick note caret editing, and `Win+L` lock wipe.
   - Check physical RC3 / `0.1.0` release gates in [RC3-acceptance.md](RC3-acceptance.md) (physical sleep/wake, monitor hotplug, offline media broker trace, clean-Windows portable ZIP via [tools/package-m5.ps1](../tools/package-m5.ps1)).
3. **Optional next engineering scope:**
   - Wire real OS write adapters for Volume/Mute/OutputDevice/Brightness/SMTC seek (`ADR-02` currently keeps those sliders read-only while `OpenMixer` & `OpenBluetooth` remain live).
   - Start **Option C (`--features assistant`)** per [OPTION-C-SPEC.md](OPTION-C-SPEC.md).

## Current Verified Snapshot

- **Release binary:** `target\release\inv-island.exe` (`SHA-256: 313BC63E66545B983A76727F5F7C5A71F4E5C6BE234A684A01F8FC4C81158D9E`)
- **Automated suite (`cargo test --offline --locked`):** `134 passed, 0 failed, 3 ignored` (`cargo clippy --all-targets --offline --locked -- -D warnings`: `0` warnings).
- **Private-desktop `check-liquid` (`--features profile`):**
  - `96 DPI`: `total_ms p50=2.003 / p95=3.006`, `over_6_94ms=0/1129`, `56` UIA samples
  - `120 DPI`: `total_ms p50=3.234 / p95=5.504`, `over_6_94ms=25/1036`, `37` UIA samples
  - `144 DPI`: `total_ms p50=3.831 / p95=5.315`, `over_6_94ms=0/1114`, `51` UIA samples

## Key Working Paths

- Core portable model & skins: `src/{lib.rs, timer.rs, interaction.rs, replay.rs, skin.rs}`
- Liquid Glass pipeline: `src/desktop/liquid/{mod.rs, types.rs, layout.rs, physics.rs, sdf.rs, material.rs, bridge.rs, journey.rs, tests.rs}`
- Desktop host & legacy cards: `src/desktop/{mod.rs, controller.rs, accessibility.rs, paint.rs, panel.rs, media.rs, shelf.rs, clipboard.rs, skins.rs, profile.rs}`
- Tooling & visual evidence: `tools/`, `docs/phase3/`, `docs/evidence/liquid/`
