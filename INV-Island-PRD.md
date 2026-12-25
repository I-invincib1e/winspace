# INV Island | Product requirements

**Draft 0.1 · 24 December 2026 · Owner: Rushikesh Pawar (Invi)**  
Working name and proposed first release. Rust is decided. The renderer, performance budgets and visual defaults remain open to evidence.

## 1. Product promise

While writing code, Invi can glance at the current track and remaining focus time, pause music, and return to typing without losing the editor cursor. He can change the island’s appearance by editing a text file while it runs. Flow Launcher keeps search and command execution.

**First release test.** Complete a 25-minute coding session with music playing. Switch tracks, change the skin and dismiss the timer without opening the music app, losing input focus, or blocking a browser tab. If the island gets in the way, that is a release issue.

**Learning goal.** Invi can trace a media event from Windows through Rust state to the screen, explain ownership at the thread boundary and add a skin setting with a regression test.

## 2. Scope and decisions

| Decision | Proposed default | Rationale |
|---|---|---|
| Platform | Windows 11 x64, primary display | Test one daily-use setup first. Confirm the actual build and scaling in M0. |
| Delivery | Portable release build with tray menu | Easy to test and remove. Startup is manual. |
| Foundation | Standalone Rust application | Learn Rust and own the rendering and skin behaviour. WinNotch remains a reference. |
| Visuals | Floating matte-black pill with one accent | Make text legible against both light and dark wallpaper. Glass is optional later. |
| Data | Local settings, transient media and timer state | No account, cloud service or credentials required. |

**Deferred.** File shelf, notifications, battery alerts, agent status, live lyrics, scripting, multiple simultaneous islands and a Cortana-style assistant. Revisit after five daily sessions. Record each interruption, missed action and unwanted expansion before choosing the next feature.

**Out of scope for 0.1.** Search indexing, taskbar replacement, lock-screen modification, game overlays, Windows process injection, administrator privileges and online AI services. GPT Work and Antigravity are development tools only.

## 3. Interaction contract

Dimensions are starting values in device-independent pixels. Anchor the top centre 8 units below the screen edge. Expand downwards around the same horizontal centre. Clamp to the work area.

| State | Initial size | Visible information and actions |
|---|---|---|
| Idle | 96 × 28 | Small accent mark and time. Hover reveals a focus action. |
| Music | 216 × 36 | Artwork, truncated title and playback indicator. |
| Focus | 144 × 36 | Remaining minutes and seconds, with a pause indicator. |
| Music + focus | 264 × 36 | Artwork and shortened title on the left, stable timer on the right. |
| Expanded | 372 × up to 200 | Title, artist, supported transport controls and timer actions. Hide unused rows. |
| Focus complete | 264 × 44 | Done and +5 min. After 8 seconds reduce to a visible completion mark until acknowledged. |
| Hidden | No surface | No input interception. Keep the timer running. |

- Hover for 250 ms to expand. Leave for 400 ms to collapse. Cancel pending transitions on reversal. Clicking the body pins it open until a second click or an outside click. Buttons consume their own clicks.
- Keep the editor active during passive updates and pointer media actions. Offer an explicit keyboard mode from the tray with Tab, Enter and Escape. Restore previous focus on close. Leave Flow Launcher’s configured shortcut untouched.
- Animate size and opacity together over roughly 180 ms. Respect reduced motion by switching instantly. Use fixed-width timer digits and text alternatives for icons. Do not use colour alone to indicate pause or completion.
- Tray actions include Show/Hide, Hide for 10 minutes, Keyboard controls, Open skin folder, Restore default skin and Exit. When maximised windows crowd the top edge, offer an adjustable horizontal offset.
- Priority is manual hide or lock, then full-screen suppression, then completion, then pinned or hover detail, then compact activity. Suppression clears pin and hover. Preserve the underlying activities. If a timer expires while hidden, show completion once on return. No competing event may restart a dismissed alert.

## 4. Required behaviours and acceptance checks

All rows are required for 0.1. Record pass, fail or untested with the build identifier.

| ID | Requirement | Reproducible check |
|---|---|---|
| R1 | Single instance and clean exit | Launch twice. Only one island and tray icon remain. Exit removes both and stops the process. |
| R2 | Non-disruptive window | Type in an editor, hover and pause music, then type again. Text lands at the same cursor. Click a tab outside the visible shape, including a transparent corner. It receives the click. |
| R3 | Follow the Windows-selected media session | Test a browser and a desktop player. Switch the selected session. Show its metadata within one second of receiving the event. Never send a stale command to the previous player. |
| R4 | Handle partial media support | Disable unavailable actions. Use placeholder artwork and a fallback title. On session loss clear metadata and leave the timer intact. A late artwork result must be discarded. |
| R5 | Focus timer | Start 25 minutes, pause, resume, cancel and extend. Use a test clock for boundaries. Sleep counts as elapsed time while running. Paused time never counts. Reconcile on wake and emit completion once. Exit clears the session. |
| R6 | Coexisting activities | Run the first release test. Music continues through timer completion. Done restores the latest track. +5 starts a single five-minute extension even on rapid clicks. |
| R7 | Live skins | Load both bundled skins, edit a colour, then save invalid TOML. Apply valid updates within one second. Keep the previous valid view on error and expose the offending key or line in the tray. |
| R8 | Visibility and scaling | Test 100%, 125% and 150% scaling, display removal, lock/unlock and a full-screen video. Hide for a foreground full-screen app on the island display and restore on exit. No invisible click target remains. |
| R9 | Local operation | With networking disabled, run a local track, timer and skin reload. Verify no app-initiated network calls, media history, clipboard reads or persistent artwork cache. |
| R10 | Accessibility and shortcuts | Operate all primary controls by keyboard. Verify focus visibility, accessible action names, instant reduced-motion transitions and Flow Launcher activation while the island is expanded. |

## 5. Skin contract

Ship Obsidian and a high-contrast monochrome alternative. Skins are declarative data. A first example for the active skin under %LOCALAPPDATA%/INVIsland/skins/Obsidian/skin.toml follows.

```toml
schema_version = 1
name = "Obsidian"

[palette]
background = "#090A0C"
foreground = "#F6F7FA"
accent = "#9BE5C9"

[layout]
radius = 18
offset_x = 0
show_artwork = true

[motion]
duration_ms = 180
```

Validate six-digit RGB colours, foreground contrast of at least 4.5 to 1, radius 0–32 and duration 0–400 ms. Clamp offsets to keep controls reachable. Reject unsupported versions and unknown keys with a useful error. Debounce bursts of file changes, parse a complete replacement, then swap atomically. On invalid first launch use embedded defaults and leave the user file intact. No executable skin code or remote resources.

## 6. Engineering plan

Keep the core independent of Windows. Model playback, timer, visibility and interaction separately. A pure function chooses the visible view. A single exclusive enum for music or focus would lose one activity when both are running.

- **Core** owns state transitions, deadlines, priorities and tests with a fake clock.
- **Windows adapter** delivers media, display, sleep and foreground changes. Unsubscribe on shutdown. Isolate unsafe calls and document their lifetime assumptions.
- **UI** owns the window and drawing. Send owned event data to its thread. Decode artwork away from input handling and reject stale results by session and revision.
- **Skin loader** validates data and sends complete immutable settings. The renderer never reads files during drawing.

Prefer event-driven updates. Schedule only the next visible time change or active animation. No continuous idle redraw. Add dependencies only when a milestone needs them.

**Renderer decision.** First try a minimal native window using Rust Windows bindings. Evaluate Direct2D/DirectComposition and Slint against the same compact-to-expanded interaction if needed. Record focus behaviour, transparent hit testing, scaling, animation timing, memory and implementation complexity. Choose the simplest option that passes R2 and supports R8 and R10. If neither passes, report the failing case before building the full UI.

## 7. Performance evidence

These are proposed targets, not measured results. Rust alone guarantees none of them. Use a release build without a debugger. Record commit, CPU, GPU, RAM, Windows build, refresh rate, scaling and power mode.

| Metric | Target | Method |
|---|---|---|
| Idle CPU | Under 0.1% of total machine CPU | After 60 seconds warm-up, sample process CPU time over five idle minutes and normalise by logical processors and elapsed time. |
| Idle memory | At most 50 MiB private working set | Report median and peak during the same interval. Repeat after 100 expansions to investigate growth. |
| Idle graphics | No continuous presentation | Trace 60 seconds with no activity. Explain any redraw beyond clock changes or OS invalidation. |
| Startup | Median below one second | Five launches from process start to first visible frame. Report first launch separately. |
| Motion | 60 Hz baseline | Trace 30 open/close cycles. Report 95th percentile frame interval against 16.7 ms and count frames over 33 ms. Higher refresh is optional. |

A missed target requires an explanation, a measured follow-up or an explicit owner decision. Never report an unmeasured target as passed.

## 8. Milestones and ownership

| Stage | Deliverable | Invi’s Rust exercise | Exit evidence |
|---|---|---|---|
| M0 | Toolchain check and window experiment | Explain the event loop and window lifetime | Renderer decision, recording and R2 results |
| M1 | Pure state model and fake event playback | Write the view-selection function using structs, enums and match | Tests for simultaneous activities, reversal, hiding and expiry |
| M2 | Interactive island with mock media and working timer | Implement timer transitions and borrow state for rendering | R1, R5, R6 and keyboard walkthrough |
| M3 | Real media and Windows lifecycle | Trace ownership of one artwork update | R3, R4 and R8 on Windows |
| M4 | Skin reload and accessibility | Add one validated skin setting | R7, R9 and R10 |
| M5 | Portable release candidate | Profile one bottleneck and explain the result | Full acceptance matrix, benchmark results and removal instructions |

**Working agreement.** Invi owns product choices and reviews each milestone. GPT Work can break down tasks, teach Rust and review diffs. Antigravity can implement one agreed slice and return tests and evidence. Use one active writer per branch. Before switching tools, record the commit, changed files, commands run, failing checks and next task in HANDOFF.md. Keep design decisions in DECISIONS.md. Avoid parallel edits to the same files.

**Definition of done.** Run cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test and cargo build --release. Attach Windows results separately from portable unit tests. Document launch, exit, skin recovery and removal. Keep generated build directories and personal media out of version control.

## 9. First prompt for GPT Work or Antigravity

> Read INV-Island-PRD.md and inspect the repository and available OS. Work on M0 only. Explain the smallest Rust window experiment in beginner-friendly terms. Check the Rust toolchain and Windows build prerequisites. If a Windows host is available, create a minimal floating pill with synthetic content, hover expansion, a clean exit and no media permissions. Test editor focus and transparent corners. Record results and the renderer decision or remaining uncertainty. If running elsewhere, isolate portable logic and give exact Windows verification steps. Mark unrun checks untested. Show the diff, explain ownership of the window and event loop, and leave Invi one small exercise. Stop before M1.

## 10. Design references

- [NotchPixel](https://notchpixel.com/) for compact media controls and simultaneous activities.
- [Canopy for Mac](https://getcanopy.pro/) for artwork hierarchy and spacing.
- [Canopy Desktop](https://canopy.itsol.tech/guides/setup/) for activity-driven visibility.
- [WinNotch](https://github.com/N3uralCreativity/WinNotch) for extension ideas.
- [Flow Launcher](https://www.flowlauncher.com/) as the existing search companion.

These are design references. Use original visuals and independently measured performance.
