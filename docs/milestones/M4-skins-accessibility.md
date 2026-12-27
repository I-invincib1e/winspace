# M4. Live skins, accessibility and local operation

[Implementation plan](../IMPLEMENTATION-PLAN.md) · [Previous milestone](M3-windows-integration.md) · [Next milestone](M5-portable-release.md)

Make appearance editable during a session and finish keyboard, assistive technology, motion and local operation checks.

## M4 results · 24 December 2026

**Implemented through M4-04.** The Windows checks used Windows 11 26H2 build 26300.10251, a 1920 × 1080 display at 125% and Flow Launcher 2.1.4. The release executable is `0.1.0-m4`, SHA-256 `abc1e9e823c939004cafac537c2a424243ad490643c271bd7fe5754ac8d8513c`. The workspace has no Git commit ID. A fully disconnected Windows desktop test remains open. M5 has not started.

### Use and recover a skin

1. Run `target\release\inv-island.exe`. The first launch creates the missing skin files under `%LOCALAPPDATA%\INVIsland\skins`. The tray’s **Open skin folder** opens this directory.
2. Choose **Obsidian** or **Monochrome** in the tray. The choice persists in `active.txt`. An absent selection file means Obsidian. The check mark identifies the file being watched. The tooltip reports the loaded name or an error.
3. Edit the selected folder’s `skin.toml` and save. The tray reports a field or line for a bad edit. The island keeps the previous valid appearance. Fixing the file clears the diagnostic. An invalid file on startup leaves the original intact and displays the embedded Obsidian skin.
4. **Restore default skin** writes the bundled Obsidian settings and selects Obsidian. An altered Obsidian file is copied to the next available `skin.toml.bak.N` before replacement. Monochrome edits are preserved. To recover your edits, copy the desired backup over Obsidian’s `skin.toml` and correct any reported error.
5. Use **Keyboard controls** for Tab, Shift+Tab, Enter or Space and Escape. Choose **Exit** to stop the app and watcher. Removing the executable leaves the local skins intact. To remove local settings too, save any wanted edits and remove only the app’s skins directory.

Both [Obsidian](../../skins/Obsidian/skin.toml) and [Monochrome](../../skins/Monochrome/skin.toml) are complete v1 examples. The latter uses black and white, hides artwork and turns off transitions. The tray selects fixed folders. The name in the file is a display label.

| Field | Accepted values |
|---|---|
| `schema_version`, `name` | Integer 1 and a nonempty printable label of up to 64 characters |
| `palette.background`, `foreground`, `accent` | Quoted `#RRGGBB` values. The foreground needs at least 4.5 to 1 contrast against the background. Text on accent buttons uses a readable colour |
| `layout.radius` | 0–32 DIPs, limited to half the current height |
| `layout.offset_x` | Signed integer DIPs from the primary display centre. The final position is clamped inside the current work area |
| `layout.show_artwork` | Boolean. Hiding artwork widens the title and artist area |
| `motion.duration_ms` | 0–400. Zero or a Windows preference for reduced motion makes resizing instant |

The loader limits files to 64 KiB. All fields are required. Unknown keys and malformed TOML are rejected. No script, font file, image path or URL can be configured by a skin.

### R7 · Live skin results

| Check | Observation |
|---|---|
| Save and redraw | A replacement save changed the sampled background from RGB 9, 10, 12 to 19, 39, 62 in **201 ms** in the final tray run. The −60 DIP offset shifted the centre 75 physical pixels to the left. Another edit after recovery took 183 ms |
| Burst of replacement saves | Four successive saves produced the last offset in 163 ms during the instrumented file watcher test. The test asserts a one-second deadline |
| Invalid values and recovery | Radius 45 retained the prior colour and put `layout.radius` in the actual tray menu. The tests also rejected malformed TOML, missing and extra keys, unsupported versions, malformed colours, contrast below 4.5 and out-of-range motion |
| Switch, restart and restore | Monochrome appeared in 22 ms after menu selection. Returning to the broken Obsidian file kept Monochrome visible. Restart used embedded Obsidian and preserved the invalid file byte for byte. Restore saved `skin.toml.bak.1`, restored the bundled file and cleared the tray error |

Timings are individual observations from a local probe. The program used an isolated `LOCALAPPDATA` directory during desktop checks.

### R10 · Accessibility and input

- The [Windows UI Automation client](../../tools/check-m4-uia.ps1) queried the release process. It found named button controls, nonempty screen bounds, and matching enabled and keyboard-focusable states. Previous and Next were disabled for the selected source. Pause media was enabled. Invoking Start, Pause, Resume and Cancel returned to Start. The probe left the player’s controls alone.
- The first client run exposed an automatic focus request before Invoke. Dismissing the panel on a refused focus request invalidated the pending action. The provider now handles its own focus requests and keeps the controls available when Windows denies focus. The independent client passed after this change.
- With a disposable editor active, the tray entered keyboard mode. Tab moved the visible outline from media to the timer. Escape restored foreground and keyboard focus to the editor within 36 ms. Alt+Space opened Flow Launcher while expanded. Escape dismissed it. The probe granted foreground permission from its own editor to reproduce a user-triggered tray activation. Early synthetic attempts without that permission were unreliable.
- Keyboard tests cover enabled media actions, reverse traversal, timer toggles, cancellation, extension and dismissal. The accessibility tree reports paused and complete states in words. A full Narrator walkthrough was not run.
- With Monochrome’s zero duration, both expansion and collapse reached the final bounds by the first 12 ms sample. Tests also forced the reduced-motion branch during an animation and verified full opacity, final size and no new animation. Windows reported animations enabled on this PC. The global setting was left unchanged.
- The opt-in hover regression initially timed out waiting for expansion. A rerun with pointer diagnostics passed focus, animated expansion and collapse, transparent corners, simulated DPI and lifecycle messages, and exit. The initial timeout remains unexplained.

### R9 · Local operation and limits

| Evidence | Result |
|---|---|
| Network-restricted test process | The Windows player advanced 1,179 ms through a silent local video, the timer advanced and Monochrome reloaded. The restricted process could not obtain the test player through Windows’ global selection. The isolated test reads the local player’s own metadata and passes it to the controller |
| Interactive Windows session | A separate test using the real session adapter passed with the desktop online. The local video advanced 1,127 ms, the timer counted down and the watcher applied Monochrome. A concurrently running release island showed its combined media and focus view and repainted a skin change in 182 ms |
| Process and files | 186 TCP/UDP endpoint samples for the release island PID over approximately 3.2 seconds found no sockets. The isolated application data root contained only the two skin files after this run. The separate tray recovery run also wrote the selection and one backup |
| Source and dependencies | Reviewed the production file operations and `cargo tree --locked --offline --edges normal`. The host writes skins, selection, temporary replacements and recovery copies. No app code for clipboard reads, media history, network requests or persistent artwork caching was found. Covers are decoded from the player’s stream in memory. The test player ran separately from the monitored executable |

Endpoint sampling can miss short-lived connections. The network restriction and the interactive session were tested separately. Cargo’s offline flag controls package access. It does not disconnect the Windows desktop. **Open verification** is to run the release island with a real selected local player, countdown and skin edit together on a fully disconnected Windows desktop. No network adapter or firewall settings were changed.

### Reproduce the checks

| Command | Result |
|---|---|
| `cargo fmt --check` | Passed |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | Passed |
| `cargo test --locked --offline` | 41 passed, including 20 model and 21 host and skin tests |
| `cargo test --release --locked --offline` | Same 41 passed |
| `cargo build --release --locked --offline` | Passed |
| `cargo test --release --locked --offline --test window -- --ignored --nocapture` | Passed on rerun. Briefly moves and restores the pointer |
| `powershell.exe -NoProfile -File tools\check-m4-uia.ps1` | Passed on a visible desktop with the island initially closed |

The two other opt-in tests need a local silent video in `target`. The following commands recreate the test fixture and run the checks separately. The shared-session test temporarily publishes a player. The isolated test can run in a restricted environment.

```powershell
ffmpeg -f lavfi -i testsrc2=size=320x180:rate=15 -an -t 18 -c:v libx264 -crf 30 -movflags +faststart target/m4-local.mp4
cargo test --release --bin inv-island --locked --offline isolated_local_playback -- --ignored --nocapture
cargo test --release --bin inv-island --locked --offline local_playback_timer_and_reload -- --ignored --nocapture
```

## Implementation tasks

| Task | Depends on | Deliverable | Done when |
|---|---|---|---|
| M4-01 Define and validate skin version 1 | M3 | Embed Obsidian and a high-contrast monochrome skin. Validate required settings, schema version, unknown keys, six-digit RGB, foreground/background contrast ≥4.5 to 1, radius 0–32 and motion duration 0–400 ms. Clamp horizontal offset against the current work area and respect the artwork toggle | Both bundled skins load. Boundary and invalid cases identify a key or line. A reachable local mechanism can select either skin |
| M4-02 Watch, reload and recover | M4-01 | Create the local skin location under `%LOCALAPPDATA%/INVIsland/skins`. Add tray actions for Open skin folder and Restore default skin. Debounce edit bursts, handle replacement saves, parse a full snapshot and atomically replace live settings. Expose useful tray errors | A valid edit applies within one second of saving. Invalid edits retain the last valid skin. Invalid first launch falls back to the embedded skin and preserves the user file. A subsequent valid save clears the diagnostic |
| M4-03 Finish keyboard and accessibility | M2-04, M4-01 | Expose accessible names and action states for primary controls, visible focus and pause/completion cues beyond colour. Read the system’s reduced-motion preference and apply it to active settings. Verify Flow Launcher and prior-focus restoration | Keyboard can operate every primary control. Verify names in the Windows accessibility tree, instant reduced-motion transitions and Flow Launcher activation while expanded |
| M4-04 Verify offline behavior and local data | M3, M4-02 | Exercise a local track, timer and skin reload with networking disabled. Review app-initiated network activity, filesystem writes and code/dependencies for media history, clipboard reads and persistent artwork caching | Evidence covers all parts of R9, including the distinction between a media player’s behavior and the island process |

## Skin reload and recovery

```mermaid
flowchart LR
    A["Active TOML changed"] --> B["Debounce and read a complete file"]
    B --> C{"Parse and validate"}
    C -->|Valid| D["Publish immutable settings"]
    D --> E["UI applies snapshot and clears error"]
    C -->|Invalid| F["Keep current settings or embedded first-launch default"]
    F --> G["Show offending key or line in tray"]
```

The renderer consumes the current snapshot from memory. Keep skin inputs declarative and local. Exercise restore with a malformed active file and verify that the user can return to the bundled default from the tray.

**Invi’s Rust exercise.** Add one version-1 skin setting and a regression test for its invalid boundary. Review the schema change before merging it.
