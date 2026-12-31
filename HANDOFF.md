# INV Island · Handoff & Verification State

**Updated:** 30 December 2026 · **Base Push:** `654fa8c` + Option C (`--features assistant`) implementation · **Assistant Release Binary (`--release --features assistant`):** `target\release\inv-island.exe` (`SHA-256: 1ECD36E9DBD942F8D0BFC27105100C6ADF679F5AECFF924A1C6CF7D89001AA11`)

See [README.md](README.md), [docs/HANDOFF.md](docs/HANDOFF.md), [docs/OPTION-C-SPEC.md](docs/OPTION-C-SPEC.md), [docs/phase3/STATUS.md](docs/phase3/STATUS.md), and [docs/phase3/DECISIONS.md](docs/phase3/DECISIONS.md).

## Current State

- Experimental `--liquid` Liquid Glass presentation layer (`src/desktop/liquid/`) and **Option C (`--features assistant`, `src/assistant/`)** are both implemented and verified cleanly while keeping default `0.1` and non-`assistant` builds unchanged.
- `src/assistant/` implements push-to-talk WASAPI `MicRecorder` + TTS (`voice.rs`), DXGI/GDI screen capture + self-HWND blackout mask + WinRT JPEG (`vision.rs`), redacted UIA + bounded `SendInput` + mint `TargetReticle` (`control.rs`, `overlay.rs`), RFC-8259 JSON + WinHTTP OpenAI-compat/Gemini clients + single-use `PolicyEngine` approval tokens (`json.rs`, `provider.rs`, `policy.rs`), and UI-thread worker orchestration (`AssistantHost` in `src/assistant/mod.rs`), exposed on both `--cards`, `--liquid`, Tray `Open &Assistant`, and `--assistant`.
- In `src/desktop/liquid/physics.rs` (`ElementTrack::update_space_gate`), `FocusActionPrimary` and `FocusActionSecondary` initiate their `-14 DIP` emergence glide once completion height room opens (`opacity <= RETIRE_OPACITY_CUTOFF`).

## Verified Post-Final-Edit Checks

- `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, and `cargo clippy --all-targets --offline --locked --all-features -- -D warnings`: **pass (`0` warnings)**.
- `cargo test --offline --locked` (default): **134 passed, 0 failed, 3 ignored** (`24` lib + `110` bin).
- `cargo test --offline --locked --features assistant`: **158 passed, 0 failed, 3 ignored** (`24` lib + `134` bin, incl. `23` `assistant::*` tests and `assistant_card_renders_privacy_controls_and_approval_banner_without_clipping`).
- `cargo test --offline --locked --all-features`: **161 passed, 0 failed, 4 ignored** (`24` lib + `137` bin).
- `tools\preview-liquid.ps1` (`13` tests) & `tools\liquid-journey.py`: regenerated all PNG contact sheets and `100/125/150%` (`1x`/`0.25x`, `552` frames) MP4s under [docs/evidence/liquid/](docs/evidence/liquid/).
- Private-desktop UIA + profiler checks (`tools/private-m5.py` + `tools/check-liquid.ps1` with `--features profile` release build):
  - **96 DPI (`100%`):** **PASS (`1129` frames)** — `10 px` click-through split gap, `56` UIA merge samples (`2` distinct `Done` rects), `total_ms p50=2.003 / p95=3.006 / max=6.681`, `0/1129 > 6.94 ms`, `text_us p50=3 / p95=5`, `alloc_kb p50=0.42 / p95=3.29`, `interval_ms p50=6.956 / p95=7.592`, `0 > 16.7 ms`.
  - **120 DPI (`125%`):** **PASS (`1036` frames)** — `12 px` split gap, `37` UIA merge samples (`2` distinct `Done` rects), `total_ms p50=3.234 / p95=5.504` (`25/1036 > 6.94 ms`), `text_us p50=3 / p95=7`, `alloc_kb p50=0.42 / p95=5.83`, `interval_ms p50=6.987 / p95=9.873`.
  - **144 DPI (`150%`):** **PASS (`1114` frames)** — `15 px` split gap, `51` UIA merge samples (`2` distinct `Done` rects), `total_ms p50=3.831 / p95=5.315 / max=6.693`, `0/1114 > 6.94 ms`, `text_us p50=3 / p95=5`, `alloc_kb p50=0.42 / p95=7.66`, `interval_ms p50=6.960 / p95=7.720`, `0 > 16.7 ms`.

## Remaining Interactive & Future Work

1. **Owner live-desktop inspection (`--liquid` / `--assistant`):** Visually check live wallpaper translucency, pointer specular response, split-bubble click-through, live SMTC track changes, Explorer OLE file drop onto Shelf, `Win+L` lock wipe, AND interactive Option C end-to-end tests with real mic audio + `OPENAI_API_KEY` / `GEMINI_API_KEY` / local Ollama + mint reticle approval execution.
2. **Optional next milestones:** Real OS write backends (`ADR-02` for CoreAudio/WMI brightness/SMTC seek), `0.1.0` physical RC3 release gates ([docs/RC3-acceptance.md](docs/RC3-acceptance.md)), or promoting `--liquid` + packaging via `tools/package-m5.ps1`.

## Constraints

- Always prepend `.cargo\m0-libs` to `$env:LIB` for MSVC builds on Windows (`rust-lld` / import libs).
- Run unsandboxed (`BypassSandbox: false` fails `desktop::shelf::tests` due to AppContainer `QueryDosDeviceW` isolation).
- Do not synthesize mouse input or capture screenshots on the active desktop automatically.
