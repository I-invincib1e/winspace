# P2.4 · Quick Hide and Windows audio settings

**28 December 2026 · Opt-in pilot `2a9c529` · Based on `cc45327`**

Exit any running copy of INV Island. From the repository root run the following command.

```powershell
cargo run --release --offline --locked -- --cards
```

Click the island body to pin it or choose **Keyboard controls** from the tray. Use Tab or Shift+Tab to move, Enter or Space to activate, and Escape to dismiss. The expanded panel starts on **Activity**. Switching to **Controls** keeps the media row and replaces the focus controls with two Windows Settings shortcuts.

![Activity above Controls with media, then Activity above Controls without media. Obsidian is on the left and Monochrome on the right at 150% scale.](../evidence/phase2/p2-4-cards.png)

- **Hide 10 min** on either card uses the tray's timed hide. Playback continues. A running timer keeps counting down and a paused timer stays paused. Choose **Show** in the tray to return early. A completion waits for visibility, including during full screen or lock.
- **Volume mixer** and **Bluetooth** request the [Windows Settings pages](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-settings) via `ms-settings:apps-volume` and `ms-settings:bluetooth`. These are the only launch destinations. The host dismisses the panel when [ShellExecuteW](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shellexecutew) accepts the request. On rejection, the shortcuts remain available with a retry message. INV Island makes no audio changes.
- Both cards use the same 372 × 120 DIP panel, or 372 × 188 DIP with a player. Hover keeps the existing 76 or 144 DIP height. The five-minute diagnostic takes precedence over `--cards`. The larger layout draft, including Shelf, Note, device controls and system indicators, has no active desktop integration.
- To leave the pilot, exit and restart without `--cards`. The flag is per launch. The RC3 archive and skin format are unchanged.

## Verification

The release SHA-256 is `e6cee54631793c9352466340003fb158200cff4df1cc7e05c2def36439487df5`. Formatting, Clippy with warnings denied, and the offline release build passed. Default tests passed 69 with 3 ignored. All features passed 72 with 4 ignored. The ignored tests require live desktop, playback or app activation.

The offscreen suite exercised 36 card renders across both skins, 100%, 125% and 150% scaling, with and without media, including the retry message. It checked hit targets, overlap and transparent corners. All 169 standard renders matched the saved P2.3 backdrop renders byte for byte. The preview uses synthetic media.

[Private-desktop UI Automation](../evidence/phase2/p2-4-uia.log) passed three cycles per skin per mode. The pilot used window-local mouse messages to switch to Controls, checked both accessible shortcut names and retired controls, invoked Activity, exercised the timer and hid the running island. The isolated desktop has no Explorer tray. The Windows URI support query returned `Available` for both destinations. Controller tests simulated acceptance and failure. No test opened Settings or moved the physical pointer.

## Pinned panel timing

The [paired report](../evidence/phase2/p2-4-paired.json) compares one instrumented binary in A, B, B, A order with a synthetic player, artwork and running focus timer. A used the standard 144 DIP panel. B used the 188 DIP Activity card. Each trial verified the actual expanded height. The host ran at 125% and 144 Hz on Balanced power. Each cell lists the two runs in chronological order.

| Skin and scale | Cycles per run | Standard p95 (ms) | Cards p95 (ms) | Standard expanded median (ms) | Cards expanded median (ms) |
|---|---:|---:|---:|---:|---:|
| Obsidian 100% | 15 | 7.531 / 7.696 | 7.811 / 7.568 | 1.72 / 1.98 | 2.69 / 2.29 |
| Obsidian 125% | 30 | 7.670 / 7.650 | 7.782 / 7.797 | 2.35 / 2.27 | 3.28 / 3.29 |
| Obsidian 150% | 15 | 7.782 / 7.770 | 8.526 / 8.212 | 3.26 / 3.00 | 4.65 / 4.74 |
| Monochrome 125% | 30 | Instant | Instant | 1.36 / 1.49 | 1.54 / 1.64 |

The larger panel costs roughly 1 ms more to render at 125%. The p95 column measures intervals between window submissions. Actual display timing remains unmeasured. Seven pilot intervals exceeded 16.7 ms, none exceeded 33 ms and the longest was 31.338 ms. Six standard intervals exceeded 16.7 ms, including one 51.426 ms gap. Both layouts stayed at one GDI handle between cycles with sampled private working sets at or below 2.102 MiB. This comparison covers repeated pinning, with release acceptance and long idle testing still separate.

## Reproduce on an unswitched Windows desktop

Use fresh log filenames for repeat runs. The harness creates each log exclusively.

```powershell
cargo build --release --offline --locked
foreach ($skin in 'Obsidian','Monochrome') {
    foreach ($mode in 'access','cards') {
        python -B tools/private-m5.py "target/p24-$mode-$skin.log" $mode target/release/inv-island.exe 3 $skin
    }
}
cargo build --release --offline --locked --features profile
Copy-Item target/release/inv-island.exe target/p24-profile.exe
cargo build --release --offline --locked
python -B tools/private-m5.py target/p24-profile.log profile target/p24-profile.exe target/p24-paired.json --compare-cards
```

## Still open

Verify the actual Settings destinations and foreground handoff during an interactive session. Check typing at the original caret after Escape and Quick Hide, immediate click-through, tray **Show**, and both skins with reduced motion. Keep the [five baseline sessions](M5-daily-review.md) and [pilot comparison](../PHASE-2.md#p25-comparison-and-release-criteria) separate from automated evidence. Promotion requires a decision after daily use.
