# INV Island

A standalone, local-only Windows 11 x64 Dynamic-Island-style utility written in Rust. Keep an eye on your active Windows media session and a focus timer, control playback, and hot-reload declarative TOML skins without stealing keyboard focus from your editor or blocking browser tabs.

![Obsidian and Monochrome UI preview](docs/evidence/rc3/rc3-preview.png)

## Repository Layout

| Path | Purpose |
|---|---|
| `src/` | Portable core state/timer/skin model (`lib.rs`, `timer.rs`, `interaction.rs`, `replay.rs`, `skin.rs`) and Windows 11 desktop host (`src/desktop/`) |
| `skins/` | Bundled `Obsidian` (artwork-tinted translucent glass) and `Monochrome` (opaque high-contrast) skin presets |
| `examples/` | Silent Windows SMTC test media source (`session.rs`) |
| `tests/` | Live desktop hover, focus, corner hit-testing, DPI, and power-state regression test (`window.rs`) |
| `tools/` | Packaging, preview generation, UI Automation, benchmark, recovery, and acceptance test harnesses |
| `docs/` | Product requirements, architecture, decisions, handoff notes, Phase 2 plan, milestones, and test evidence |
| `dist/` | Local portable release archives and extracted binaries (gitignored) |

## Quick Start

### Run the Packaged Candidate
Run the extracted Windows x64 binary directly (`dist/INV-Island-0.1.0-rc.3-windows-x64/inv-island.exe`) or follow [docs/PORTABLE.md](docs/PORTABLE.md).

### Build & Test (Windows 11 x64 MSVC)
```powershell
cargo fmt --check
cargo clippy --all-targets --offline --locked -- -D warnings
cargo test --offline --locked
cargo build --release --offline --locked
```

### Try the opt-in cards

Exit any running copy from the tray. Run the current source build from the repository root.

```powershell
cargo run --release --offline --locked -- --cards
```

Click the island body to pin it or choose **Keyboard controls** in the tray. **Activity** keeps the focus timer and **Hide 10 min** handy, **Controls** opens shortcuts to Windows **Volume mixer** and **Bluetooth**, **Shelf** stages up to 8 local files via Explorer drag-and-drop or **Paste file**, and **Notes** provides an ephemeral 2,000-byte scratchpad (both wipe on lock or exit). Playback and the timer continue while hidden; choose **Show** in the tray to return early.

Launch without `--cards` to return to the standard layout. The packaged RC3 stays unchanged. See the [preview and test results](docs/milestones/P2-4-cards.md).

### Other build options

Optional Phase 2 Skydive tray launcher feature:
```powershell
cargo test --offline --locked --features skydive
```

Package a static-CRT portable ZIP:
```powershell
powershell -NoProfile -File tools/package-m5.ps1
```

## Documentation

- **Requirements & Plan:** [docs/PRD.md](docs/PRD.md) · [docs/IMPLEMENTATION-PLAN.md](docs/IMPLEMENTATION-PLAN.md)
- **Current Status & Handoff:** [docs/HANDOFF.md](docs/HANDOFF.md) · [docs/RC3-acceptance.md](docs/RC3-acceptance.md) · [docs/DECISIONS.md](docs/DECISIONS.md)
- **Phase 2 & Option C Assistant:** [docs/PHASE-2.md](docs/PHASE-2.md) · [docs/PHASE-2-research.md](docs/PHASE-2-research.md) · [docs/OPTION-C-SPEC.md](docs/OPTION-C-SPEC.md)
- **Milestone History & Daily Log:** [docs/milestones/](docs/milestones/M5-rc3-ui.md) · [docs/milestones/M5-daily-review.md](docs/milestones/M5-daily-review.md)
