# P2.4 · Opt-in Workspace Cards (`--cards`)

**28 December 2026 · Opt-in pilot `2b690bf` · Release SHA-256 `0ce77bad1dca50f370002ff484dfca22ce10cbadf32a37572d037ba35a073504`**

Exit any running copy of INV Island. From the repository root run the following command.

```powershell
cargo run --release --offline --locked -- --cards
```

Click the island body to pin it or choose **Keyboard controls** from the tray. Use Tab or Shift+Tab (or the mouse wheel over a pinned card) to switch between **Activity**, **Controls**, **Shelf**, and **Notes**, Enter or Space to activate, and Escape to dismiss. When media is playing/paused, compact mode also surfaces **Shelf** / **Notes** jump chips when populated and a transient **Media Pulse** HUD (`320 × 60` DIP) on playback/track transitions.

![Activity above Controls with media, then Activity above Controls without media. Obsidian is on the left and Monochrome on the right at 150% scale.](../evidence/phase2/p2-4-cards.png)

![Compact jump chips, Media Pulse HUD, OLE drop target, Shelf (4/8), and Quick note in Obsidian and Monochrome at 150% scale.](../evidence/phase2/p2-4-workspace-cards.png)

- **Activity & Quick Hide:** **Activity** keeps the focus timer row alongside the media row. **Hide 10 min** on any card reuses the tray's timed hide. Playback continues, a running timer keeps counting down, and tray **Show** returns early.
- **Controls (Windows Settings):** **Volume mixer** and **Bluetooth** request the [Windows Settings pages](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-settings) via `ms-settings:apps-volume` and `ms-settings:bluetooth` using [ShellExecuteW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecutew). INV Island makes no audio or device changes.
- **File Shelf (`Shelf`, up to 8 items):** Accepts one local file per OLE drag-and-drop onto the island (`IDropTarget` + `CF_HDROP`) or an explicit **Paste file** button read from Explorer's clipboard. [shelf.rs](../../src/desktop/shelf.rs) rejects non-fixed drives (`GetDriveTypeW` / `QueryDosDeviceW`), UNC/device paths, reparse points, offline files, shortcuts, and directories; **Reveal** highlights the item in Explorer via `SHOpenFolderAndSelectItems` without executing it, and actions carry `shelf_revision` guards.
- **Quick Note (`Notes`, up to 2,000 bytes):** Ephemeral UTF-8 scratchpad in memory only with caret navigation, explicit **Paste** / **Copy** / **Clear** ([clipboard.rs](../../src/desktop/clipboard.rs)), and `Escape` to leave editing mode. Both **Shelf** and **Notes** clear immediately on Windows lock (`WTS_SESSION_LOCK`) and exit.
- **Scope & flags:** Hover keeps the existing 76 or 144 DIP height (`Activity`/`Controls` use 120 or 188 DIP when pinned; `Shelf` scales dynamically up to 8 chips; `Notes` uses 176 DIP). `--test-focus-5m` takes precedence over `--cards`. Ordinary launches without `--cards` and the `0.1.0-rc.3` archive are unchanged.

## Verification

- **Build & standard suite on `2b690bf`:** `cargo fmt --check`, `cargo clippy --all-targets --offline --locked -- -D warnings`, and `cargo build --release --offline --locked` (`SHA-256: 0ce77bad1dca50f370002ff484dfca22ce10cbadf32a37572d037ba35a073504`) passed. Default tests passed **`76`** (`24` lib + `52` bin; `3` ignored requiring live desktop/video; `2` `desktop::shelf::tests` require running outside the Windows AppContainer sandbox for local-drive `QueryDosDeviceW`). `--features skydive` passed **`79`** (`24` lib + `55` bin; `4` ignored).
- **Offscreen renders:** `workspace_previews_fit_all_scales_and_keep_clickable_controls_separate` and `pinned_card_controls_fit_both_skins_and_match_their_hit_bounds` verified non-overlapping hit targets, scale bounds (`96`, `120`, `144` DPI), and clear corners across both skins; `workspace_motion_story` verified continuous `0..265` step transitions (`<= 372 × 200` DIP).
- **[Private-desktop UI Automation](../evidence/phase2/p2-4-uia.log):** Passed 3 cycles each across `Obsidian` and `Monochrome` for both standard mode and `--cards` (`Activity`, `Controls`, `Shelf`, `Notes` character entry & clearing, timer sequence, and `Quick Hide`). [check-m4-uia.ps1](../../tools/check-m4-uia.ps1) now retries `FindAll` inside its `1.2 s` window when a child button retires mid-transition with uncached properties.

## Pinned panel timing (earlier `Activity`/`Controls` build `e6cee546...df5`)

The [paired report](../evidence/phase2/p2-4-paired.json) compared `Activity` (188 DIP) against the standard 144 DIP panel on `2a9c529` / `c44170b` (A, B, B, A order at `125%`, `144 Hz`, Balanced power):

| Skin and scale | Cycles per run | Standard p95 (ms) | Cards p95 (ms) | Standard expanded median (ms) | Cards expanded median (ms) |
|---|---:|---:|---:|---:|---:|
| Obsidian 100% | 15 | 7.531 / 7.696 | 7.811 / 7.568 | 1.72 / 1.98 | 2.69 / 2.29 |
| Obsidian 125% | 30 | 7.670 / 7.650 | 7.782 / 7.797 | 2.35 / 2.27 | 3.28 / 3.29 |
| Obsidian 150% | 15 | 7.782 / 7.770 | 8.526 / 8.212 | 3.26 / 3.00 | 4.65 / 4.74 |
| Monochrome 125% | 30 | Instant | Instant | 1.36 / 1.49 | 1.54 / 1.64 |

The larger panel cost roughly 1 ms more to render at 125%. Seven pilot intervals exceeded 16.7 ms (max 31.338 ms, none > 33 ms). Paired `--features profile` timings for `Shelf` / `Notes` / `MediaPulse` (`2b690bf`) have not yet been captured.

## Reproduce on an unswitched Windows desktop

Use fresh log filenames for repeat runs. The harness creates each log exclusively.

```powershell
cargo build --release --offline --locked
foreach ($skin in 'Obsidian','Monochrome') {
    foreach ($mode in 'access','cards') {
        python -B tools/private-m5.py "target/p24-$mode-$skin.log" $mode target/release/inv-island.exe 3 $skin
    }
}
```

## Still open

- Verify real Explorer OLE file drag-and-drop onto the island, `Reveal in Explorer`, clipboard paste/copy in `Shelf` and `Notes`, `Quick note` caret typing & focus restoration, `Volume mixer` / `Bluetooth` Settings handoff, `MediaPulse` during real track changes, and lock-screen clearing (`Win+L`) on a live desktop.
- Verify typing at the original editor caret after `Escape` and `Quick Hide`, tray **Show**, and both skins with Windows reduced motion enabled.
- Run paired `--features profile` timing on `2b690bf` (`Shelf` / `Notes` / `MediaPulse`) and complete the [five baseline sessions](M5-daily-review.md) + [pilot comparison](../PHASE-2.md#p25-comparison-and-release-criteria) before deciding whether to promote `--cards` to default.
