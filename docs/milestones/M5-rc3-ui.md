# RC3 UI review

**25 December 2026 · Windows 11 x64 · Local test build**

[Portable ZIP](../../dist/INV-Island-0.1.0-rc.3-windows-x64.zip) · [SHA-256](../../dist/INV-Island-0.1.0-rc.3-windows-x64.zip.sha256) · [Usage and recovery](../PORTABLE.md)

![Obsidian and Monochrome rendered at 150%](../evidence/rc3/rc3-preview.png)

The [preview script](../../tools/preview-m5.ps1) uses the production Windows drawing path with synthetic titles and cover pixels. The two columns show the same states with different skins. The focused Resume button and vinyl placeholder are intentional.

## Findings and changes

- The glass effect brightened playback buttons behind white icons. The revised controls concentrate highlights at their edges. The cover still tints the Obsidian surface. Monochrome now renders fully opaque grayscale with instant transitions.
- The previous label-fitting logic shrank long artist names. Only the completion status now adjusts to its slot. Longer metadata truncates at a consistent size. Fixed numeral cells prevent the colon from shifting when time changes.
- The original glass pass performed repeated exponential calculations for every pixel. The renderer now computes falloff once per column and row and samples a 24 × 24 grid for the cover tint. No extra animation runs at idle.
- Focus rings and text preserve fully transparent pixels. Tests check corner alpha, premultiplied colour channels, hover, press, disabled actions, keyboard focus and colon alignment. The physical click-through test is still required.

## Verification

The ZIP is 465,542 bytes. The extracted executable is 1,073,664 bytes with SHA-256 `14c78b0599955f471f9dba79fbf0c10f8a2fd805797ea71d3cc850bfe5a876f0`. The [package script](../../tools/package-m5.ps1) built the static-runtime candidate, extracted it and verified every packaged file. The linker reported LNK4099 for unavailable CRT debug symbols. Packaging and execution succeeded.

- [Formatting, Clippy and tests](../evidence/rc3/rc3-checks.log) passed. There were 49 standard tests in each of the debug and release runs. The nested artwork worker check is counted once. The separate isolated silent playback, timer and skin-reload test passed in release mode.
- [Native rendering tests](../../src/desktop/paint/tests.rs) exercised 13 states in both bundled skins at 96, 120, 144 and 192 DPI, plus a light custom palette. These are offscreen renders. The light palette is a test fixture.
- [Windows UI Automation](../evidence/rc3/rc3-uia.log) passed 25 consecutive Start, Pause, Resume and Cancel cycles on the extracted binary. The private desktop has no Explorer tray.

### Animation timing

Each run covered 30 open/close cycles on an unswitched desktop at 125%. The first two used the regular release build. The third used the extracted portable executable. These are intervals between successful window submissions. Monitor presentation and input latency require a displayed desktop.

| Run | Intervals | Median | 95th percentile | Over 33 ms |
|---|---:|---:|---:|---:|
| [Before polish](../evidence/rc3/rc3-glass-before.json) | 797 | 13.134 ms | 18.448 ms | 2 |
| [After polish](../evidence/rc3/rc3-glass-after.json) | 941 | 11.814 ms | 13.225 ms | 0 |
| [Portable RC3](../evidence/rc3/rc3-portable-motion.json) | 937 | 11.876 ms | 13.376 ms | 0 |

Run `powershell.exe -NoProfile -File tools/preview-m5.ps1` to regenerate the contact sheet. The motion command is `python tools/private-m5.py target/motion.log benchmark <executable> target/motion.json --pilot`. For accessibility use `python tools/private-m5.py target/access.log access <executable> 25`. Close other instances first.

## Remaining checks

1. Confirm the real tray, hover, click-through corners, keyboard focus, Flow Launcher, artwork changes and session selection on a displayed desktop. Repeat the five-minute foreground coding workflow through Done with music. The [earlier interrupted trial](M5-rc2-live.md#foreground-typing-result) used RC2.
2. Verify automatic restoration after full screen, actual Windows reduced motion, physical scaling, display removal, lock and sleep/wake. Check skin-error recovery from the tray on this binary.
3. Run the full idle, memory and displayed performance protocol and the default 25-minute flow. Perform disconnected testing with the Windows broker, verify build inputs and test the unsigned package on clean Windows before release. See the [M5 plan](M5-portable-release.md#remaining-release-blockers).
