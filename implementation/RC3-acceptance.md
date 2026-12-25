# INV Island 0.1 · PRD acceptance

**25 December 2026 · Windows 11 x64 · 0.1.0-rc.3 · Release on hold**

**Coding with music passed Invi’s manual check on 25 December 2026.** The [PRD](../INV-Island-PRD.md) specifies ten requirements and a 25-minute scenario. The report confirms the workflow. The precise build, elapsed time and individual scenario steps were not recorded in that report. Reconcile any missing details before signing off the full matrix.

| Requirement | RC3 evidence | Remaining acceptance check |
|---|---|---|
| R1 · Single instance and exit | Untested with Explorer. Isolated launches exited cleanly | Launch twice on the normal desktop. Confirm one pill and tray icon, then Exit removes both and stops the process |
| R2 · Editor focus and tab clicks | Manual coding with music passed. All 300 automated foreground edits passed without media. The earlier automated music trial was interrupted | Confirm same-caret typing across controls and real tab clicks beside the pill and through a transparent corner |
| R3 · Windows-selected player | Partial. Stale-command rejection passed | Switch browser and desktop players, time the metadata update from event receipt against one second and check the control target |
| R4 · Partial media support | Component tests passed for disabled controls, fallback title and cover, late artwork and timer survival | Recheck missing metadata, unsupported controls and loss of a real selected session on the packaged binary |
| R5 · Focus timer | Partial. Fake-clock boundaries, simulated wake, extension and automated timer controls passed | Check actual sleep and wake while running and paused, a single completion, and exit during a session |
| R6 · Coexistence | Manual coding with music passed. Timer and media state tests passed, including repeated extension and Done | Check which parts of the 25-minute scenario below the manual session covered, including latest-track restoration. Verify rapid +5 separately |
| R7 · Live skins | Partial. Both presets, subsecond replacement, invalid input and fallback recovery passed in tests | Time a live colour edit and verify the tray names the invalid key or line on RC3, then repair without restarting |
| R8 · Visibility and scaling | Partial. Ten full-screen fixture cycles and a Chrome video transition passed. Offscreen renders passed at 100%, 125%, 150% and 200% | Check physical display scaling, monitor removal and lock/unlock. Retain hide, hit testing and automatic return as regressions |
| R9 · Local operation | Partial. Muted local playback, timer and skin reload passed together | Run disconnected with the Windows media broker. Trace network calls and check for clipboard access, media history and persistent cover cache |
| R10 · Accessibility and shortcuts | Partial. Keyboard traversal, motion logic and 25 private-desktop UI Automation cycles passed | Use keyboard-only controls, Escape, visible focus, Windows reduced motion and Flow Launcher while expanded |

## Foreground and recovery evidence

Invi reported a successful manual coding session with music after the automated trials. Keep that result separate from the RC3 executable traces below. The five-day diary counts only documented daily sessions.

- The [foreground rehearsal](evidence/m5-rc3-foreground.jsonl) completed in 300.13 seconds without media controls. All 300 edits and caret checks passed. The disposable Windows editor held the foreground, its 9,356 characters matched, and typing after Done worked.
- The [music-enabled attempt](evidence/m5-rc3-foreground-music.jsonl) showed Pause media and Next at Start. Another window held foreground 10.968 seconds later. The guard stopped typing. RC3 was outside the foreground at that check. The cause is unknown. The harness checks for enabled Play or Pause controls and cannot establish audibility, continuous playback or real player commands.
- Both [first](evidence/m5-rc3-recovery.jsonl) and [repeat](evidence/m5-rc3-recovery-2.jsonl) recovery runs passed five cycles each at 125%, covering foreground changes and resizing out of full screen. In the [Chrome recording](evidence/m5-rc3-chrome-recovery.jsonl), maximizing kept the island visible. Full-screen video hid it and the hit test reached Chrome. On leaving full screen the island returned in 24.6 ms and received the hit. The [earlier RC2 visibility issue](M5-rc2-live.md#foreground-typing-result) did not recur in those cases.

## Release scenario

Start the normal 25-minute timer while coding with a Windows-selected music player. Pause, resume and switch tracks through the island, change the live skin, and test browser tab clicks. Confirm typing stays at the intended caret, music continues through completion and Done restores the latest track. Keep personal text, media titles and audio out of test logs.

## Performance and delivery

- [Portable motion trace](evidence/rc3-portable-motion.json) passed the submission target at 125% on a private desktop. Across 30 cycles the 95th percentile was 13.376 ms, with zero intervals over 33 ms. Only one launch was measured. Displayed frame timing, five-launch startup, idle CPU, memory before and after 100 expansions and idle presentation remain open for RC3.
- [Checks](evidence/rc3-checks.log), [UI Automation](evidence/rc3-uia.log) and [native previews](M5-rc3-ui.md) identify the evidence. The [earlier release record](M5-portable-release.md) explains the toolchain provenance issue. Verify build inputs and test on clean Windows before distributing. The CRT linker warning concerned missing debug symbols.
- The proposed matte-black appearance evolved into a dark, translucent Obsidian skin. Monochrome is solid. Confirm the visual choice with the owner. The PRD’s Rust learning goal still needs an owner walkthrough. Deferred features await the [five-session review](M5-daily-review.md).

## Candidate identity

Source snapshot `9ff7f1c` was committed after packaging. These hashes identify the actual files tested. The archive is local under `dist/`.

| Artifact | SHA-256 |
|---|---|
| `INV-Island-0.1.0-rc.3-windows-x64.zip` | `738dc7e33dcffc2376acc0142f8741e3189975a98bb0ede9789b6d431e8f1fce` |
| Extracted `inv-island.exe` | `14c78b0599955f471f9dba79fbf0c10f8a2fd805797ea71d3cc850bfe5a876f0` |
