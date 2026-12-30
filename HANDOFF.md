# INV Island · Handoff & Verification State

**Updated:** 30 December 2026 · **Base Push:** `81fc39e` (plus final `physics.rs` emergence-threshold polish & doc cleanup) · **Release Binary (`--offline --locked --release`):** `target\release\inv-island.exe` (`SHA-256: 313BC63E66545B983A76727F5F7C5A71F4E5C6BE234A684A01F8FC4C81158D9E`)

See [README.md](README.md), [docs/HANDOFF.md](docs/HANDOFF.md), [docs/phase3/STATUS.md](docs/phase3/STATUS.md), and [docs/phase3/DECISIONS.md](docs/phase3/DECISIONS.md).

## Current State

- Experimental `--liquid` Liquid Glass presentation layer (`src/desktop/liquid/`) is complete behind `--liquid`, while default `0.1` and opt-in `--cards` remain intact.
- In `src/desktop/liquid/physics.rs` (`ElementTrack::update_space_gate`), `FocusActionPrimary` and `FocusActionSecondary` initiate their `-14 DIP` emergence glide once completion height room opens (`opacity <= RETIRE_OPACITY_CUTOFF`), preventing early invisible settling before `BoundingRectangle` stabilizes during secondary bubble merge.
- All three `5-minute` private-desktop UIA/DWM verification runs (`96`, `120`, and `144 DPI`), full default tests, clippy, contact sheet exports, and MP4 exports pass on the latest code.

## Verified Post-Final-Edit Checks

- `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`: **pass (`0` warnings)**.
- `cargo test --offline --locked`: **134 passed, 0 failed, 3 ignored** (`24` lib + `110` bin; external test media / interactive desktop pointer tests remain ignored).
- `tools\preview-liquid.ps1` (`13` tests) & `tools\liquid-journey.py`: regenerated all PNG contact sheets and `100/125/150%` (`1x`/`0.25x`, `552` frames) MP4s under [docs/evidence/liquid/](docs/evidence/liquid/).
- Private-desktop UIA + profiler checks (`tools/private-m5.py` + `tools/check-liquid.ps1` with `--features profile` release build):
  - **96 DPI (`100%`):** **PASS (`1129` frames)** — `10 px` click-through split gap, `56` UIA merge samples (`2` distinct `Done` rects), `total_ms p50=2.003 / p95=3.006 / max=6.681`, `0/1129 > 6.94 ms`, `text_us p50=3 / p95=5`, `alloc_kb p50=0.42 / p95=3.29`, `interval_ms p50=6.956 / p95=7.592`, `0 > 16.7 ms`.
  - **120 DPI (`125%`):** **PASS (`1036` frames)** — `12 px` split gap, `37` UIA merge samples (`2` distinct `Done` rects), `total_ms p50=3.234 / p95=5.504` (`25/1036 > 6.94 ms`), `text_us p50=3 / p95=7`, `alloc_kb p50=0.42 / p95=5.83`, `interval_ms p50=6.987 / p95=9.873`.
  - **144 DPI (`150%`):** **PASS (`1114` frames)** — `15 px` split gap, `51` UIA merge samples (`2` distinct `Done` rects), `total_ms p50=3.831 / p95=5.315 / max=6.693`, `0/1114 > 6.94 ms`, `text_us p50=3 / p95=5`, `alloc_kb p50=0.42 / p95=7.66`, `interval_ms p50=6.960 / p95=7.720`, `0 > 16.7 ms`.

## Remaining Interactive & Future Work

1. **Owner live-desktop inspection (`target\release\inv-island.exe --liquid`):** Visually check live wallpaper translucency, pointer specular response, split-bubble click-through, live SMTC track changes, Explorer OLE file drop onto Shelf, and `Win+L` lock wipe on an interactive desktop without automated desktop hijacking.
2. **Optional next milestones:** Real OS write backends (`ADR-02` for CoreAudio/WMI brightness/SMTC seek), `0.1.0` physical RC3 release gates ([docs/RC3-acceptance.md](docs/RC3-acceptance.md)), or Option C (`--features assistant`, [docs/OPTION-C-SPEC.md](docs/OPTION-C-SPEC.md)).

## Constraints

- Always prepend `.cargo\m0-libs` to `$env:LIB` for MSVC builds on Windows (`rust-lld` / import libs).
- Run unsandboxed (`BypassSandbox: false` fails `desktop::shelf::tests` due to AppContainer `QueryDosDeviceW` isolation).
- Do not synthesize mouse input or capture screenshots on the active desktop automatically.
