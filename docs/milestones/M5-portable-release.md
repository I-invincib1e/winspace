# M5. Portable release candidate

[Implementation plan](../IMPLEMENTATION-PLAN.md) · [Previous milestone](M4-skins-accessibility.md)

Package one identifiable Windows 11 x64 release candidate, exercise the full workflow and record comparable performance and acceptance evidence.

## M5 · 25 December 2026 · RC3

**Local testing only.** [Portable Windows x64 ZIP](../../dist/INV-Island-0.1.0-rc.3-windows-x64.zip) · [Checksum](../../dist/INV-Island-0.1.0-rc.3-windows-x64.zip.sha256) · [Native preview](../evidence/rc3/rc3-preview.png) · [UI review, evidence and outstanding checks](M5-rc3-ui.md)

RC3 supersedes the previous UI. Its motion and UI Automation checks ran on a private Windows desktop. The longer RC2 performance runs and manual walkthrough below apply only to that earlier executable.

## M5 follow-up · 25 December 2026 · RC2

See the [live five-minute test record](M5-rc2-live.md) for normal desktop observations and the guided steps. The performance and coding figures below come from the separate isolated runs.

**Hold for verification.** [Portable Windows x64 ZIP](../../dist/archive/INV-Island-0.1.0-rc.2-windows-x64.zip) · [SHA-256](../../dist/archive/INV-Island-0.1.0-rc.2-windows-x64.zip.sha256) · [Launch and removal guide](../PORTABLE.md)

This section covers `0.1.0-rc.2`. The earlier RC1 evidence below is historical. Its full-screen, media, keyboard and shell results do not certify this replacement. RC2 retains the 25-minute default. Only the test launch with `--test-focus-5m` offers **Start 5 min**. There was no extension in this five-minute run.

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| ZIP | 432,823 | `92eb5315715c1b5ea3c80c11546a986e8bca7f515592c8320bb4c7b0a0b94167` |
| Extracted executable | 1,007,616 | `4220aebaa92c702ca6e2ab1bc4e5404c17a8c9151eb6fd061d2f0464db83eb51` |

### Hover and accessibility

- The host samples the live cursor target before a pending hover can resize the window. The state model now accepts a late reversal before committing the transition. A stale leave after re-entry re-arms tracking. The [model tests](../../src/tests.rs) cover both directions and both sides of the deadlines.
- The controller keeps a pointer pin when temporary keyboard or UI Automation focus ends. An explicit dismissal still closes it. The [controller regressions](../../src/desktop/tests.rs) exercise repeated focus acquisition, blur with and without a pin, timer actions and the five-minute boundary. The initial RC1 traces cannot establish a unique cause for every earlier failure.
- The [first isolated probe](../evidence/rc2/m5-rc2-access.log) read missing button properties. A [diagnostic run](../evidence/rc2/m5-rc2-retired.log) identified an unavailable element after Invoke. The [revised probe](../../tools/check-m4-uia.ps1) waits for the old control to retire, then requires the expected new control. It checks names, roles, nonempty bounds and matching enabled and keyboard-focusable states from a cached snapshot.
- **25 consecutive cycles passed** on the extracted binary. Each posted a stale mouse move, checked that the compact layout persisted after 490 ms, pinned the panel, invoked Start, Pause, Resume and Cancel, verified Start returned and released the pin. [100 successful Invokes](../evidence/rc2/m5-rc2-uia.log). A private desktop has no physical pointer, so this tests rejection of a stale message. It does not exercise a real pointer crossing the boundary.
- [Formatting, Clippy and Rust tests](../evidence/rc2/m5-rc2-checks.json) passed. All 44 tests passed in each of the debug, release and static-runtime release runs. An artwork shutdown test also runs a child process. The child result is included in the 44.

### Isolated performance

The [benchmark](../evidence/rc2/m5-rc2-benchmark.json) ran from 09:30:31 through 09:42:20 IST on the same Windows 11 x64 host at 125% scaling and Balanced power. The temporary desktop stayed separate from the user's input desktop. The desktop had no Explorer tray. `--test-desktop` allows startup in that case. Normal launch still requires the icon. The host CPU, GPU and media services remained shared. These figures measure the app's work on a non-displayed desktop.

| Measurement | Observed result |
|---|---|
| Startup | **36.17 ms median**. Five launches took 236.51, 31.55, 29.50, 45.36 and 36.17 ms to the first visible, nonzero window on the private desktop |
| Five-minute idle baseline | After 60 s warm-up, CPU time change was below counter resolution. Private working set median **0.785 MiB**, peak **1.609 MiB** |
| After 100 cycles | CPU time 0.015625 s over 300.002 s and eight logical processors, **0.00065%** of machine capacity. Private working set median **0.914 MiB**, peak **1.090 MiB** |
| Memory change | Median rose 0.129 MiB and peak fell 0.520 MiB. These two observations alone cannot establish a long-term trend |
| Idle drawing | Both windows stayed at 120 × 35 pixels for all 301 samples each. Each recorded exactly five submissions, including one in the first minute |
| Motion | 100 open/close pairs without interruptions. Across 1,009 within-transition intervals in the first 30 pairs, median **11.143 ms**, p95 **11.611 ms**, **zero over 33 ms** |

All measured budgets were met under isolation. Startup is time to a laid-out window and motion is application submission cadence. An unswitched desktop cannot measure actual monitor presentation.

### Automated five-minute coding session

The [session log](../evidence/rc2/m5-rc2-focus.jsonl) covers 09:44:08–09:49:12 IST, including setup and shutdown. The app showed 05:00 at start. Completion appeared after **300.104 seconds** and Done returned to the idle clock. The app exited with status 0.

| Check | Observation |
|---|---|
| Editor content | 300 one-second chunks, 300 correct caret positions. All **9,356 characters** matched the source with Windows line endings. The final document parsed as Python |
| Focus | The editor was the active window on its thread and held keyboard focus for 300 of 300 edits. No deactivation or focus-loss messages were observed. The harness checked both conditions before every character |
| System foreground | **0 of 300**. Windows did not designate this editor as system foreground on the unswitched desktop. Character messages were delivered directly to the focused test control. This leaves physical foreground typing unverified |
| Live skin | A 36 DIP change moved the island 45 pixels in 163 ms. An invalid radius preserved the offset. Restoring the initial skin returned it to the centre in 162.5 ms |
| Media | The local muted video advanced through completion. Windows did not select the test player on this desktop. The harness skipped Pause and Next. The log labels `resumed` and `after next` mark sampling times only. Playback commands, track changes and restoration of music were not verified |

### Live five-minute check

In the [manual check](M5-rc2-live.md#live-countdown), the tester confirmed both browser tab clicks, Done, Pause, Play, Next and track return on the island. Observation began with 04:33 left. The observer confirmed completion and dismissal but saw no enabled playback controls. Windows reported no selected player during those spot checks. The tester watched the countdown without coding.

In [subsequent foreground checks](M5-rc2-live.md#foreground-automation-on-the-same-rc2-instance), Windows reported Playing and RC2 exposed Pause media alongside the timer. The [longest run](M5-rc2-live.md#foreground-typing-result) kept editor focus for **4 minutes 18 seconds**. All 18 saved caret checks matched through edit 256. Both short and both sustained hover checks passed. The editor lost focus before completion. Windows reported recent input and the island was outside the foreground at the next check. The cause remains open. Setup also required a foreground recheck to reveal the hidden island.

### Remaining release blockers

1. **R2, R5, R6 and R10** — Complete all 300 foreground edits and verify the full document and typing after Done. Validate media actions, tab clicks and restoration of the current track in the same workflow. Recheck keyboard entry, Escape, Flow Launcher, assistive focus and the Windows reduced-motion setting. Confirm the normal 25-minute flow before release.
2. **R1, R3, R4 and R7** — Repeat the standard packaged launch and tray exit, browser and desktop selection, controls, artwork, session loss and tray skin-error checks for this binary. The isolated subset and prior RC1 observations are recorded separately.
3. **R5, R8 and R9** — Physical sleep/wake, lock/unlock, real display removal and 100% and 150% scale checks remain open. Reproduce full-screen transitions on RC2 and verify automatic restoration when a windowed editor regains foreground without sending a recheck. A private desktop does not disconnect networking. A fully offline packaged run with the Windows media broker and continuous call tracing remains open.
4. **Distribution** — Confirm the measurements on a displayed desktop, verify the toolchain inputs described below and test the unsigned package on a clean Windows 11 x64 installation before distribution. No package was published.

### Repeat the isolated checks

Prepare the test player and silent local files as listed in the reproduction section below. Use Python 3.12 with pywin32 and psutil. Set `$exe` to the path of the extracted RC2 executable. Use fresh output filenames. Run sequentially with other island instances closed.

```powershell
python -B tools/private-m5.py target/perf.log benchmark $exe target/perf.json
python -B tools/private-m5.py target/access.log access $exe 25
python -B tools/private-m5.py target/focus.log focus $exe target/focus.jsonl
```

The [harness](../../tools/private-m5.py) verifies the desktop name and checks that a child process inherits it. The private desktop is closed after the worker exits. The coding workload sends characters only to its own focused native editor and does not inject global keyboard or mouse input. On a quiet physical desktop, launching `inv-island.exe --test-focus-5m` provides the same five-minute timer with the normal tray.

## Previous RC1 results · 25 December 2026

**Hold for verification.** The [Windows x64 candidate](../../dist/archive/INV-Island-0.1.0-rc.1-windows-x64.zip) is ready for local testing. Extract it and run `inv-island.exe` as a normal user. See the [checksum](../../dist/archive/INV-Island-0.1.0-rc.1-windows-x64.zip.sha256) and [launch, recovery and removal guide](../PORTABLE.md). The ZIP includes both reference skins, README, dependency notices and a file manifest. It contains no media, test tools or user data.

| Identifier | Observed value |
|---|---|
| Version | `0.1.0-rc.1` · x86_64-pc-windows-msvc · Rust 1.100.1 · no Git commit available |
| ZIP | 431,115 bytes · SHA-256 `680ab0e8d7ad26b2db7eeb299a45f9b7d281945b6cda2ce13fdb61478c628e1f` |
| Extracted executable | 996,864 bytes · SHA-256 `f7f3c11359d39630ee351150e0a97462f2794fed0729f9105936ec613750f32f` |
| Machine | AMD Ryzen 5 5500H, 8 logical processors, 13.86 GiB usable RAM. AMD Radeon integrated graphics on primary display, NVIDIA GeForce RTX 2050 also installed |
| Desktop | Windows 11 26H2 build 26300.10251 · 1920 × 1080 · 144 Hz · 120 DPI (125%) · Balanced power plan · no debugger |
| Test apps | Chrome 159.0.8154.113 with a temporary profile, Windows MediaPlayer through the [silent test player](../../examples/session.rs), native multiline EDIT control and Flow Launcher |

The [package script](../../tools/package-m5.ps1) verified the archive by extracting and hashing every listed file. [Build checks](../evidence/rc1/m5-checks.json) passed for formatting, Clippy with warnings denied, a locked offline release build and 41 tests in each of debug and release. The extra one-test result comes from a subprocess checking exit during a stalled artwork read. Three opt-in tests were excluded from the normal count. The tests compile the same sources. Desktop results below use the extracted static-runtime executable.

The optional local linker used rust-lld with pinned Microsoft SDK and CRT libraries. The static link warned about missing library debug symbols. The [PE imports](../evidence/rc1/m5-imports.json) show a Windows GUI binary with no dependency on the Visual C++ redistributable DLLs. There is no publisher signature or clean-machine verification. The checksums identify these exact bytes. Rebuilds need new measurements if the executable changes.

The Visual Studio channel catalog download did not match the advertised size and digest. It was used only to locate the Microsoft package. The downloaded Desktop CRT VSIX matched the SHA-256 in the package URL and [setup helper](../../tools/setup-m0.ps1). The local signature check was inconclusive. Before distribution, repeat the build using a verified toolchain and retest the resulting binary.

### R1–R10 acceptance

**Pass** means the stated scenario was observed on this candidate, with deterministic tests for races and boundaries where indicated. **Untested in full** keeps a release gate open. See the [timed run](../evidence/rc1/m5-session.jsonl), [browser rehearsal](../evidence/rc1/m5-rehearsal.jsonl), [final short run](../evidence/rc1/m5-followup.jsonl) and [interactive test results, including retries](../evidence/rc1/m5-interactive.json).

| Check | Status | Evidence and remaining work |
|---|---|---|
| R1 · Single instance and exit | Pass | Launched without admin rights. Second launch exited 0 with one live window and the original shell icon. Tray Exit stopped the process with status 0. Window and icon queries both returned false afterward |
| R2 · Focus and tabs | Untested in full | The live hover, Pause, Play and typing sequence preserved the caret. The final tab test hit Chrome through the corner and outside the window. Continuous foreground typing with music is still open |
| R3 · Selection | Pass for tested switches | Chrome was selected in rehearsal. Starting the desktop player changed the island and Windows selection to Desktop A within 361 ms, including player startup and UI Automation polling. This bounds the observed end-to-end delay. The callback timestamp was unavailable. Windows sometimes retained the paused desktop player or chose another source. The probe skipped transport on other sources. The stale-intent test rejected commands after a selection change |
| R4 · Partial media | Pass | Previous disabled on A, enabled on B. Blank metadata showed Unknown title. The sampled cover changed from blue to the placeholder. Closing the last fixture in the short run left only the 180 × 45 timer at 24:53. Tests discarded late artwork |
| R5 · Timer | Untested in full | Start, Pause, Resume and Cancel worked by keyboard. The paused display stayed at 24:59, then advanced to 24:58 after resume. The full countdown and extension completed. Fake-clock, exit and simulated power tests passed. Physical sleep and wake remain open |
| R6 · Coexistence | Untested in full | Both completions, rapid +5 and Done worked with silent local video. Perform the acceptance run with authorized music and continuous foreground typing |
| R7 · Skins | Pass | Monochrome and Obsidian displayed the expected black and near-black backgrounds. A valid edit appeared in 168 ms. An out-of-range radius and malformed TOML retained the prior appearance. The tray exposed the offending key and line. Repair took effect without restart |
| R8 · Suppression and scale | Untested in full | Real full-screen Chrome hid the island, Chrome received the hit and the island returned. The packaged window test passed on retry at 125%. Simulated 96, 120 and 144 DPI produced 216 × 36, 270 × 45 and 324 × 54 pixels. Physical 100% and 150%, monitor removal and lock/unlock remain open |
| R9 · Local operation | Untested in full | Restricted local playback, timer and reload passed. The shared desktop broker test passed separately. Network-disabled packaged operation with the broker and continuous call tracing remains open |
| R10 · Accessibility | Pass observed, repeatability open | Tab, Enter, Space and Escape exercised Next, Previous and timer actions. The focused control had a visible light outline and Escape restored editor focus. Flow Launcher opened with Alt+Space while expanded. Monochrome reached expanded size by the first 23 ms observation. Provider names, bounds, availability and timer Invoke passed on retry. Tests cover instant reduced motion, reverse traversal and completion controls. Repeat on a quiet desktop before sign-off |

### Real-time workload and focus limits

The [session harness](../../tools/session-m5.py) started the normal 25-minute timer at about 00:45:07 IST. It inserted the repository benchmark source into a disposable native Windows edit control in 300 chunks, five seconds apart. This used direct edit messages so no text could land in another application. Playback came from two looping muted local test videos. No music was played.

- **Editing** — All 300 caret positions matched. The Python title reader returned only 511 characters, so the original [session log](../evidence/rc1/m5-session.jsonl) records a failed comparison. At 01:10:39, while that same document was still open, a [second read](../evidence/rc1/m5-editor.json) used `WM_GETTEXTLENGTH` and `WM_GETTEXT`. All 9,018 characters matched exactly, parsed as Python, and the first read matched the prefix. The harness now allocates the full buffer.
- **Foreground** — The editor was foreground for 18 of 300 edits. The island was foreground for zero. The editor was active before and after the physical Pause, Play and Next clicks and its selection was unchanged. Direct messages allowed the workload to continue in the background. This run cannot establish uninterrupted foreground typing or identify which application took focus.
- **Media and skins** — At 24:00 remaining, Next switched the selected session from Desktop A to Desktop B. The blue cover changed to the record placeholder. At 21:00 the replacement background and 32 DIP offset appeared in 173.5 ms. At 15:00 an invalid radius retained that colour and 40 px displacement. At 12:30 the original Obsidian colour returned. At 03:30 and 03:00 the title probe returned no recognized fixture name. The probe suppresses other titles. The player was still advancing and Desktop B reappeared.
- **Completion** — The first alert was observed at 1,500.118 s. Two immediate +5 actions yielded 05:00. The second alert arrived after 300.114 s. Done restored Desktop B with no countdown. The player reported playing at all 68 observations across the run, including both alerts. This is sampled playback evidence. The timer and completion clicks were targeted window messages.
- **Browser** — The in-session [corner attempts](../evidence/rc1/m5-tab-attempts.jsonl) did not conclusively establish stacking order. One changed tabs but the solid centre was no longer the hit target. In the [short follow-up](../evidence/rc1/m5-followup.jsonl), the 25-minute timer was running and the solid centre resolved to the island both before and after. The real click at (492, 12), two pixels inside the top-left corner, switched Chrome tabs. A click at (165, 18) outside the window switched back. The fixed editor reader independently matched all 9,018 characters in that run.

### Offline evidence and limitations

In the network-restricted environment the [isolated test](../../src/desktop/skins.rs) advanced the silent file by 1,158 ms, advanced the timer and applied Monochrome. Repeating with the ZIP's static runtime flags advanced playback by 930 ms. These tests used the player's own metadata. On the interactive desktop the same static test with the Windows broker advanced by 1,095 ms after Windows selected the fixture on retry. Host network, display and power settings were left alone. Windows Sandbox was unavailable.

All 68 packaged-process endpoint samples returned zero TCP or UDP endpoints. The source and static import review found no direct network or clipboard calls. The dedicated app directory held only two skin files and the selection file after exit. No media history or persistent artwork cache was observed. Snapshots cannot exclude short-lived calls, dynamic API resolution or broker traffic. No disconnected end-to-end pass is claimed.

### Release blockers and review

1. Repeat R2 and R6 on a quiet desktop with authorized music and an editor in front. Verify the complete workflow in one session. The automated workload, focused control checks and tab test provide separate evidence.
2. Finish the physical sleep/wake, lock/unlock, scaling and display removal checks for R5 and R8. Repeat R9 with networking disabled on an isolated interactive Windows host.
3. Recheck desktop repeatability. The initial short-hover test observed an unexpected expansion. Two accessibility attempts lost the expanded controls before Cancel and another failed the provider-property check. The unchanged probes later passed. The short follow-up also lost keyboard focus and skipped controls while a different player was selected. The cause is unresolved. Repeat the post-expansion idle measurement without competing activity. A quiet period was unavailable when a confirmation run was attempted.
4. Verify the build inputs and review the unsigned package on a clean Windows 11 x64 machine before external distribution. No publishing, signing or automatic startup was performed.

The [five-session review](M5-daily-review.md) is planned immediately after the fifth daily use session. Log interruptions, missed actions and unwanted expansions before considering another feature. This is a local review plan. No calendar invitation was sent.

### Performance on the packaged build

The [complete benchmark](../evidence/rc1/m5-release.json) ran from 00:30:21 to 00:42:13 IST. All five launches used the extracted build. The fifth process warmed for 60 seconds and stayed alive through both 300-second windows and 100 complete expansion and collapse cycles.

| Metric | Result | Interpretation |
|---|---|---|
| Startup | 110.23, 106.10, 88.37, 87.95, 86.70 ms. Median **88.37 ms** | Under 1 s. Process launch to first visible owned window with nonzero layout. First launch was 110.23 ms. System caches were not flushed |
| Idle CPU | **0.0124%** before, **0.0208%** after | Both below 0.1% of machine CPU. CPU time 0.296875 and 0.500000 s divided by measured seconds and 8 logical processors |
| Private working set | Before **1.59 MiB median, 1.92 MiB peak**. After **1.41 MiB median, 2.19 MiB peak** | Below 50 MiB. 301 samples per window at 1 Hz via psutil USS on Windows. Median fell by 0.18 MiB, peak rose by 0.27 MiB. No sustained increase observed in this run |
| Idle graphics | One submission in the first 60 s, five in five minutes. Clock visible at 120 × 35 px in all 301 samples | Minute changes account for the clean baseline. No continuous drawing observed |
| Motion | **11.626 ms p95**, 11.121 ms median, **0 over 33 ms** in 1,014 intervals | Below 16.7 ms. Measured within the first 30 completed open/close pairs. The trace records successful layered-window submissions, excluding dwell time. It cannot measure compositor drops |

The second window included 47 submissions. Its first minute shows 36 frames for an extra opening and closing, then two compact submissions. The island was visible in 286 of 301 samples and both clock and media layouts occurred. This is a mixed-use repeat. It gives a memory observation after the 100 cycles but does not independently establish a quiet idle baseline. The [first attempt](../evidence/rc1/m5-benchmark.json) also saw layout changes and stopped after 30 completed cycles on a transition timeout. Its startup median was 91.20 ms. No samples were pooled.

During the complete run one additional opening reversed at 99 DIPs and returned to 96 DIPs. The harness logged it separately under `motion.interruptions` and retried the pair. The trigger is unknown. Check for a repeat on an untouched desktop before attributing it to a missed input. The [pilot measurements](../evidence/rc1/m5-pilots.json) and [timing decision](../DECISIONS.md) explain the move from a periodic window timer to one-shot waits during motion.

## Reproduce on Windows

Build on Windows 11 x64 with Rust MSVC, the Windows SDK and MSVC libraries. The optional [local setup helper](../../tools/setup-m0.ps1) downloads and checks pinned libraries for a machine without the full toolchain. Cargo dependencies must already be cached for an offline build. Run these commands from the repository root. The packager refuses to overwrite a versioned ZIP. Preserve the previous build before making a new candidate.

```powershell
cargo fetch --locked
.\tools\package-m5.ps1
cargo test --release --locked --offline
cargo build --example session --release --locked --offline
```

For existing packages, set `$exe` to the absolute path of the extracted executable. Check the adjacent ZIP digest and the inner manifest before launching. Close any existing island. Use a quiet interactive desktop, keep the cursor away from the top centre during measurements, and run the checks sequentially. The Python probes use Python 3.12 with psutil and pywin32. The session probe expects Chrome in Program Files and PowerShell with .NET UI Automation. It uses temporary browser and app data directories. Keep unrelated players closed. The probe moves the pointer, tests Alt+Space with Flow Launcher running and opens a disposable Windows editor.

```powershell
python tools/benchmark-m5.py $exe target/benchmark.json
$env:INV_TEST_EXE = $exe
cargo test --release --offline --locked --test window -- --ignored --nocapture
.\tools\check-m4-uia.ps1 -Executable $exe
```

Recreate the silent fixtures under the ignored build directory. Only the browser file needs a silent audio stream for its local media session. These commands use FFmpeg. The optional smoke run exercises the setup without waiting for completion. Choose new log names for subsequent runs.

```powershell
ffmpeg -n -f lavfi -i testsrc2=size=320x180:rate=12 -an -t 23 -c:v libx264 -crf 31 -movflags +faststart target/m5-a.mp4
ffmpeg -n -f lavfi -i testsrc=size=320x180:rate=12 -an -t 31 -c:v libx264 -pix_fmt yuv420p -crf 31 -movflags +faststart target/m5-b.mp4
ffmpeg -n -f lavfi -i color=c=0x2269fc:s=320x180 -frames:v 1 target/m5-cover.png
ffmpeg -n -i target/m5-a.mp4 -f lavfi -i anullsrc=r=44100:cl=mono -shortest -c:v copy -c:a aac -movflags +faststart target/m5-browser.mp4
python tools/session-m5.py $exe target/smoke.jsonl --smoke
python tools/session-m5.py $exe target/coding.jsonl
```

For the restricted test, use a network-isolated environment with the same local SDK, dependencies and a copy of the silent first clip at `target/m4-local.mp4`. Run `cargo test --release --locked --offline --bin inv-island isolated_local_playback -- --ignored --nocapture`. Cargo's offline flag alone restricts Cargo dependency access. To close R9, repeat the packaged workflow on an isolated interactive Windows desktop with the session broker available and trace outbound calls over the whole run.

## Original milestone checklist

| Task | Depends on | Deliverable | Done when |
|---|---|---|---|
| M5-01 Build and package | M4 | Build the portable release with both bundled skins and a short guide for launch, exit, skin recovery and removal. Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `cargo build --release` | All four commands pass. The candidate launches manually from an extracted folder without administrator privileges and removes its tray and window on exit |
| M5-02 Run release acceptance | M5-01 | Record R1–R10 against the packaged candidate, following the PRD’s reproducible checks. Complete the actual 25-minute coding session and run the acknowledgement and extension cases | Record a status and evidence for every row. During the session, switch tracks, edit a skin and dismiss completion with music playing, keep the editor caret and verify browser tabs stay clickable |
| M5-03 Measure release performance | M5-01 | Collect the benchmark results below with a release build outside the debugger. Identify the candidate, commit, CPU, GPU, RAM, Windows build, refresh rate, scaling and power mode | Publish measurements or mark each missing measurement untested. Give each missed target an explanation, measured follow-up or explicit owner decision |
| M5-04 Close and hand off | M5-02, M5-03 | Resolve acceptance failures, rerun affected checks on any replacement candidate and consolidate results, distribution files and removal guidance for Invi’s review | R1–R10 pass on the identified release build before shipping. Carry forward only evidence that remains applicable after changes. Schedule the five-session feedback review |

## Benchmark protocol

| Metric | Proposed target | Method and evidence |
|---|---|---|
| Idle CPU | Under 0.1% of total machine CPU | After 60 s warm-up, sample process CPU time over five idle minutes. Divide the process CPU-time delta by elapsed time and logical processor count |
| Idle memory | At most 50 MiB private working set | Collect median and peak for the same interval. Repeat after 100 expansions and report any persistent growth |
| Idle graphics | No continuous presentation | Trace 60 seconds of inactivity. Account for redraws beyond clock changes and OS invalidation |
| Startup | Median under one second | Measure process start to first visible frame across five launches. Report the first launch separately |
| Motion | 60 Hz baseline | Trace 30 open/close cycles. Report the 95th-percentile frame interval against 16.7 ms and count frames over 33 ms |

## Evidence record

| Field | Record for each acceptance check |
|---|---|
| Requirement and scenario | R1–R10 and the exact reproduction case |
| Candidate and environment | Commit or build identifier and relevant Windows setup, scaling and test applications |
| Status | Pass, fail or untested |
| Observation and evidence | Actual result, recording or log location, or reason the check was untested |

Document how to exit, remove the portable files and optionally delete local settings after backing up custom skins. Keep generated build directories and personal media out of version control. After five daily sessions, review interruptions, missed actions and unwanted expansions before choosing the next feature.

**Invi’s Rust exercise.** Profile one measured bottleneck and explain the result and how you would verify an improvement.
