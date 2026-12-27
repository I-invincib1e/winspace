# INV Island 0.1 · PRD acceptance

**26 December 2026 · Windows 11 x64 · 0.1.0-rc.3 · Local acceptance largely verified; physical hardware/offline gates open**

**Coding with music passed Invi’s ~20-minute manual `0.1.0-rc.3` check on 25 December 2026.** On 26 December 2026, automated Explorer-desktop verification (`tests/window.rs`, `check-m4-uia.ps1`, `session-m5.py --smoke`, `private-m5.py benchmark`, and live local playback tests) passed against the extracted RC3 executable (`SHA-256: 14c78b05...e5a876f0`).

| Requirement | RC3 evidence | Remaining acceptance check |
|---|---|---|
| R1 · Single instance and exit | **Pass.** Double-launch exited 0 with 1 window and 1 tray icon ([smoke](evidence/rc3/m5-rc3-smoke.jsonl) + standalone probe); Invi confirmed manual tray **Exit** stopped the process (`0` processes left) | None for local Windows 11 |
| R2 · Editor focus and tab clicks | **Pass (20-min manual + automated).** Live [window test](../tests/window.rs) (`2.62 s`), 300 foreground edits without media, [smoke](evidence/rc3/m5-rc3-smoke.jsonl) hover/typing/Chrome transparent-corner tab click (`[492, 12]`), and Invi’s ~20-min manual music session all preserved editor focus and tab clicks | Optional full 25-min timed repeat if strict 25-min duration is required |
| R3 · Windows-selected player | **Partial.** [Smoke](evidence/rc3/m5-rc3-smoke.jsonl) switched Chrome → Desktop A in `432.5 ms`; stale-command rejection passed in unit tests. Pausing Desktop A selected a pre-existing system `other` session | Retest browser ↔ desktop switching with no background `other` media session active |
| R4 · Partial media support | **Partial.** Component tests passed; live [smoke](evidence/rc3/m5-rc3-smoke.jsonl) confirmed placeholder cover, disabled Prev/Next, and timer survival (`24:49`) after Desktop A quit (background `other` session kept music row visible) | Recheck `Unknown title` and return to timer-only compact size with no background `other` player |
| R5 · Focus timer | **Partial.** Fake-clock boundaries, simulated wake, [live UIA](../tools/check-m4-uia.ps1) (3 cycles), [private UIA](evidence/rc3/rc3-uia.log) (25 cycles), and `tests/window.rs` suspend/resume passed | Check real physical sleep/wake (running & paused) and tray **Exit** mid-timer |
| R6 · Coexistence | **Pass (20-min manual) + unit/smoke.** Invi confirmed music survived completion, **Done** restored the latest track, and rapid **+5** worked in the ~20-min RC3 pass; state/controller tests passed | None unless requiring a documented 25-min log |
| R7 · Live skins | **Pass.** Live [smoke](evidence/rc3/m5-rc3-smoke.jsonl) swapped Monochrome (`23.3 ms`, `#000000`) ↔ Obsidian, exposed `layout.radius` and `Line ...` in the tray menu on invalid edits while preserving the prior appearance, and restored cleanly; [local playback reload](../src/desktop/skins.rs) passed in `2.06 s` | None for local Windows 11 |
| R8 · Visibility and scaling | **Partial.** 10 full-screen recovery cycles, Chrome video fullscreen (`24.6 ms` return), [smoke](evidence/rc3/m5-rc3-smoke.jsonl) fullscreen, `tests/window.rs` (`96`/`120`/`144` DPI + lock/suspend), and offscreen renders (`100–200%`) passed | Check physical 100% / 150% Windows scaling, physical `Win+L` lock/unlock, and physical display removal |
| R9 · Local operation | **Partial.** `isolated_local_playback` passed (`1.96 s`); [smoke](evidence/rc3/m5-rc3-smoke.jsonl) observed `0` network endpoints and only `skins/*` files in `%LOCALAPPDATA%` | Run fully disconnected (network adapters off) with the Windows media broker |
| R10 · Accessibility and shortcuts | **Pass.** [Smoke](evidence/rc3/m5-rc3-smoke.jsonl) verified `Tab`/`Enter`/`Space`/`Escape` focus return, Flow Launcher (`Alt+Space`) while expanded + focus restoration, and 25 private + 3 live UIA cycles; reduced motion tested in unit tests | Spot-check Windows **Animation effects** toggle off manually if desired |

## Foreground and recovery evidence

Invi confirmed a ~20-minute manual coding session with music on `0.1.0-rc.3` (25 December 2026) covering same-caret typing, browser tab clicks beside the pill and through the transparent corner, music continuing through completion, **Done** restoring the latest track, and rapid **+5**. Keep that owner report separate from the executable traces below. The five-day diary counts only documented daily sessions.

- The [foreground rehearsal](evidence/rc3/m5-rc3-foreground.jsonl) completed in 300.13 seconds without media controls. All 300 edits and caret checks passed. The disposable Windows editor held the foreground, its 9,356 characters matched, and typing after Done worked.
- The [music-enabled attempt](evidence/rc3/m5-rc3-foreground-music.jsonl) showed Pause media and Next at Start. Another window (`Qt6121QWindowIcon`) held foreground 10.968 seconds later. The guard stopped typing.
- Both [first](evidence/rc3/m5-rc3-recovery.jsonl) and [repeat](evidence/rc3/m5-rc3-recovery-2.jsonl) recovery runs passed five cycles each at 125%, covering foreground changes and resizing out of full screen. In the [Chrome recording](evidence/rc3/m5-rc3-chrome-recovery.jsonl), maximizing kept the island visible. Full-screen video hid it and the hit test reached Chrome. On leaving full screen the island returned in 24.6 ms and received the hit.
- Live [RC3 smoke run](evidence/rc3/m5-rc3-smoke.jsonl) (`43.25 s`, Explorer desktop, `120` DPI) verified single-instance duplicate exit, Chrome full-screen hide/restore, browser-to-desktop switch (`432.5 ms`), live hover/caret typing, Monochrome/Obsidian swap + tray error keys/lines, keyboard traversal + `Escape` focus restoration, Flow Launcher `Alt+Space` while expanded, Chrome transparent-corner tab click (`[492, 12]`), `0` network endpoints, and tray **Exit** cleanup. (Desktop `pause`/`play`/`next` fixture steps were skipped because a background system `other` media session took selection when Desktop A paused.)

## Release scenario

Start the normal 25-minute timer while coding with a Windows-selected music player. Pause, resume and switch tracks through the island, change the live skin, and test browser tab clicks. Confirm typing stays at the intended caret, music continues through completion and Done restores the latest track. Keep personal text, media titles and audio out of test logs.

## Performance and delivery

- [Portable motion trace](evidence/rc3/rc3-portable-motion.json) passed the submission target at 125% on a private desktop (`937` intervals over 30 cycles, `13.376 ms` p95, `0` over 33 ms, single `46.77 ms` launch).
- [Full private-desktop benchmark](evidence/rc3/m5-rc3-benchmark.json) ran on the same extracted `inv-island.exe` at 125% (`120` DPI, Balanced power, `8` logical processors) with a paused Windows media session holding the `270 × 45` px compact music layout (`301/301` visible samples, `0` interruptions):
  - **Startup (5 launches):** `51.76`, `48.14`, `27.41`, `28.33`, `28.35 ms`; median **`28.35 ms`** (first launch `51.76 ms`).
  - **Idle CPU & memory:** `0.0%` measured CPU (`0.0 s` delta) over both 300 s windows; private working set **`1.906 MiB` median / `2.305 MiB` peak** before 100 expand/collapse cycles and **`1.633 MiB` median / `1.723 MiB` peak** after.
  - **Idle graphics:** `0` submissions in the first 60 s and across all 300 s in both windows (`sizes: [[270, 45]]`).
  - **Motion (100 cycles completed; first 30 measured, 857 intervals):** `12.771 ms` median, **`14.881 ms` p95**, **`1` interval over 33 ms** (`53.584 ms` during the first expansion after the initial idle window).
- **Displayed-desktop** performance (live startup, idle, and compositor/displayed frame timing) remains open for RC3.
- [Checks](evidence/rc3/rc3-checks.log), [UI Automation](evidence/rc3/rc3-uia.log) and [native previews](milestones/M5-rc3-ui.md) identify the evidence. The [earlier release record](milestones/M5-portable-release.md) explains the toolchain provenance issue. Verify build inputs and test on clean Windows before distributing. The CRT linker warning concerned missing debug symbols.
- The proposed matte-black appearance evolved into a dark, translucent Obsidian skin. Monochrome is solid. Confirm the visual choice with the owner. The PRD’s Rust learning goal still needs an owner walkthrough. Deferred features await the [five-session review](milestones/M5-daily-review.md).

## Candidate identity

Source snapshot `9ff7f1c` was committed after packaging. These hashes identify the actual files tested. The archive is local under `dist/`.

| Artifact | SHA-256 |
|---|---|
| `INV-Island-0.1.0-rc.3-windows-x64.zip` | `738dc7e33dcffc2376acc0142f8741e3189975a98bb0ede9789b6d431e8f1fce` |
| Extracted `inv-island.exe` | `14c78b0599955f471f9dba79fbf0c10f8a2fd805797ea71d3cc850bfe5a876f0` |
