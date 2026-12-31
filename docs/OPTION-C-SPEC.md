# Option C · Lean Native Rust Assistant Spec (Skydive Built-In)

**30 December 2026 · Implemented behind `--features assistant` (`src/assistant/`, `Card::Assistant`) · 4 Parallel Agents Complete**

Build native Rust voice, screen vision, model-agnostic AI routing, and guarded desktop control directly inside INV Island behind `--features assistant` (leaving `0.1` and `--cards` untouched when disabled).

---

## 1. Anti-Bloat Rules (Leanship Guardrails)

- **Zero new crates in `Cargo.lock`:** Use only already-cached `windows` (`0.62.2`), `windows-sys` (`0.61.2`), `windows-core` (`0.62.2`), `serde`, `toml`, and `std` (`--offline --locked` continues to work with zero downloads).
- **No async runtime:** Dedicated worker threads + `std::sync::mpsc` + `PostMessageW`, matching `src/desktop/media.rs` and `src/desktop/skins.rs`.
- **Hard code budget (~1,400–1,800 LOC total):** Each parallel module targets `200–380` lines with single-purpose helpers and deterministic unit tests.
- **Explicit triggers only:** No always-on microphone wake word, no background screenshot polling, no arbitrary shell/PowerShell execution tool in v1, and no persistent chat logs on disk.
- **Privacy & focus preserved:** Activate `PrivacyStatus.mic` / capture indicator only during active requests, exclude INV Island's own HWND from screen captures, redact `IsPassword` UIA fields, and read API keys from environment variables (`INV_ASSISTANT_API_KEY` / `OPENAI_API_KEY` / `GEMINI_API_KEY`) rather than committing secrets.

---

## 2. Architecture & Shared Contract

```text
User (Push-to-Talk / Type in Assistant Card)
   │
   ├─► [1] voice.rs ──► 16kHz Mono PCM WAV (WASAPI) ──► Provider STT ──► Prompt
   │                                                                        │
   ├─► [2] vision.rs ─► Scaled JPEG + Bounds (DXGI/GDI) ───────────────────►│
   │                                                                        ▼
   ├─► [3] control.rs ─► Foreground UIA Tree (redacted) ──────────► [4] provider.rs (WinHTTP + JSON)
   │         ▲                                                              │
   │         │ (only if Approved)                                           ▼
   │   overlay.rs (mint reticle) ◄─── [4] policy.rs (Risk Gate + User Approve/Deny in Island)
   │
   └─► [1] voice.rs (Optional spoken reply via API audio or WinRT SpeechSynthesizer)
```

### Cargo Features (`Cargo.toml`, gated under `assistant`)
Add `assistant` feature pulling only cached Windows modules (keeping `Cargo.lock` unchanged):
- `windows/Win32_Media_Audio` (WASAPI capture & render)
- `windows/Media_SpeechSynthesis` (offline local TTS fallback)
- `windows/Win32_Graphics_Dxgi`, `windows/Win32_Graphics_Dxgi_Common`, `windows/Win32_Graphics_Direct3D`, `windows/Win32_Graphics_Direct3D11` (DXGI Desktop Duplication, with `Win32_Graphics_Gdi` fallback + existing `Graphics_Imaging` JPEG/PNG encoding)
- `windows/Win32_Networking_WinHttp` (native HTTPS client with Windows TLS & proxy)
- Existing `windows/Win32_UI_Accessibility` and `windows-sys/Win32_UI_Input_KeyboardAndMouse` (`SendInput`)

---

## 3. Scope Freeze (v1 vs Deferred)

| In Scope (Option C v1) | Explicitly Out of Scope (Deferred) |
|---|---|
| Push-to-talk WASAPI mic capture (max 30 s) + playback/local TTS | Continuous wake-word listening or VAD daemon |
| On-demand primary-display / active-window capture (max 1280 px JPEG) | Video streaming, multi-monitor stitching, OCR pipeline |
| Foreground UIA snapshot (`<= 40` nodes, depth `<= 4`, password-redacted) | Full-desktop tree dumps or background accessibility spying |
| Typed desktop actions: `Click`, `DoubleClick`, `Scroll`, `TypeText`, `Shortcut`, `WaitMs` | Arbitrary `cmd.exe` / PowerShell execution or file deletion tools |
| Mint click-through target cursor overlay (`~600 ms` preview + click) | Complex drawing annotations or multi-step autonomous loops > 8 steps |
| Swappable `OpenAI`-compatible (`/v1/*`, Ollama/Groq/OpenAI) & `Gemini` REST adapters | Streaming WebSocket realtime API, multi-agent chat threads, history DB |
| `PolicyEngine` risk tiers (`Observe`, `Confirm`, `Blocked`) with island Approve/Deny + `Esc` abort | Unattended background execution without confirmation |

---

## 4. Execution Plan: Step 0 + 4 Parallel Agents

**Step 0 (Coordinator Setup before spawning agents):**
1. Add `[features] assistant = [...]` to [Cargo.toml](../Cargo.toml) using only cached Windows features above.
2. Create `src/assistant/mod.rs` with the shared types (`AudioClip`, `ScreenFrame`, `UiNode`, `ActionPlan`, `DesktopAction`, `RiskLevel`, `AssistantConfig`) and worker message enums so all 4 agents compile cleanly against one frozen contract.
3. Add `#[cfg(feature = "assistant")] mod assistant;` to [src/main.rs](../src/main.rs).

**Step 1 (4 Agents in parallel on strictly disjoint files):**

| Agent | Owned Files | Scope & Key APIs | Target LOC | Required Unit Tests (No Live Mic/Net Needed) |
|---|---|---|---:|---|
| **Agent 1 · Voice & Audio** | `src/assistant/voice.rs` | WASAPI `IMMDeviceEnumerator` / `IAudioCaptureClient` (`16 kHz` 16-bit mono PCM → WAV bytes, `30 s` hard cap, RMS meter, cancel flag); `speak()` via WAV playback or `SpeechSynthesizer`; clean COM teardown. | ~260–320 | WAV RIFF header/size math, float/i16 PCM resampling/clamping, RMS level calc, max-duration truncation. |
| **Agent 2 · Screen Vision** | `src/assistant/vision.rs` | Primary screen / foreground rect capture via DXGI Desktop Duplication (`IDXGIOutputDuplication`) with automatic GDI `BitBlt` fallback; downscale to `<= 1280 px`; exclude INV Island HWND rect; encode in-memory JPEG via `BitmapEncoder` (`Graphics_Imaging`). | ~240–300 | Aspect-preserving downscale math, self-HWND blackout/exclusion rect, synthetic BGRA → JPEG encoding magic bytes (`FF D8 FF`). |
| **Agent 3 · Control & Overlay** | `src/assistant/control.rs`, `src/assistant/overlay.rs` | Foreground UIA tree walk (`<= 40` controls, `IsPassword` redacted); `SendInput` executor (`Click`, `DoubleClick`, `Scroll`, `TypeText` Unicode, `Shortcut`); click-through layered reticle window (`WS_EX_LAYERED \| WS_EX_TRANSPARENT \| WS_EX_NOACTIVATE \| WS_EX_TOPMOST`) at `(x, y)` for `~600 ms`. | ~300–360 | Screen-bounds clamping, self-HWND click refusal, password node redaction, `SendInput` `INPUT` array construction. |
| **Agent 4 · Providers, JSON & Policy** | `src/assistant/json.rs`, `src/assistant/provider.rs`, `src/assistant/policy.rs` | Minimal RFC-8259 JSON parser/writer (`json.rs`); `WinHttp` HTTPS client + `Provider` trait (`OpenAiCompat` & `Gemini`) for STT/vision-action/TTS; `PolicyEngine` assigning `Observe` / `Confirm` / `Blocked` + single-use approval token & `max 8` steps. | ~360–440 | JSON escape/parse/round-trip fuzz cases, OpenAI & Gemini request/response parsing with fixture payloads, `PolicyEngine` risk tiers & stale/mismatched token rejection. |

---

## 5. Integration Pass & Acceptance Criteria (Coordinator After Agents Finish)

1. **Wire UI & Lifecycle (`src/lib.rs`, `src/desktop/mod.rs`, `src/desktop/controller.rs`, `src/desktop/panel/`):**
   - Add `Card::Assistant` (or compact `--assistant` HUD) showing: **Hold/Click Mic**, **Type prompt**, **Include Screen** toggle, streaming/pending status, **PolicyEngine Approval Banner** (`[Approve]` `[Deny]` with target coordinates + reticle preview), spoken/text answer, and **Esc** immediate cancel.
   - Hook `PrivacyStatus.mic` when WASAPI capture is active, clear assistant buffers on `Event::Locked(true)` and `Event::Exit`, and keep default builds (without `--features assistant`) unchanged.
2. **Verification & Definition of Done for Option C v1:**
   - `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, `cargo clippy --all-targets --offline --locked --all-features -- -D warnings`, `cargo test --offline --locked` (**134 passed; 0 failed; 3 ignored**), `cargo test --offline --locked --features assistant` (**158 passed; 0 failed; 3 ignored**), and `cargo test --offline --locked --all-features` (**161 passed; 0 failed; 4 ignored**) all pass.
   - `cargo build --release --offline --locked --features assistant` builds cleanly (`SHA-256: 1ECD36E9DBD942F8D0BFC27105100C6ADF679F5AECFF924A1C6CF7D89001AA11`).
   - Still open for interactive live-desktop hardware/credential validation: real microphone WASAPI speech transcription & live OpenAI/Gemini/local Ollama key round-trip, live `TargetReticle` + `SendInput` approval flow against real third-party windows, and real `Win+L` lock wipe on an active desktop.
