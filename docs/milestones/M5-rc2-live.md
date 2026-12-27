# M5 · RC2 live coding check

**25 December 2026, IST** · [Candidate and release gates](M5-portable-release.md) · [Initial setup](../evidence/rc2/m5-rc2-live.jsonl) · [Live countdown](../evidence/rc2/m5-rc2-live-resumed.jsonl)

The extracted executable matched RC2 SHA-256 `4220aebaa92c702ca6e2ab1bc4e5404c17a8c9151eb6fd061d2f0464db83eb51`. It launched at 09:52:32 on the normal Windows desktop at 125% with `--test-focus-5m`. Normal tray initialization succeeded. The start control still requires a click.

### Five-minute walkthrough

Keep a scratch file open and play music in your usual player. Check that the island shows the expected track. Sweep the pointer quickly across it, then hold over it for half a second. The quick pass should leave it compact. The sustained hover should open the panel.

| Time left | Action | Expected observation |
|---|---|---|
| 05:00 | Put the caret in the scratch file, click **Start 5 min**, move away and type | Text continues at the same caret without a refocus click |
| 04:00 | Pause and resume playback on the island, then type | The player responds, the timer keeps running and typing stays in the editor |
| 03:00 | Use Next if enabled | The correct title and artwork or placeholder appear. Type again without clicking the editor |
| 02:00 | Intentionally switch to the browser. Click a tab beside the pill and, if aligned, through a transparent corner | The intended tab receives each click. Return to the editor |
| 01:00 | Continue coding and watch for unwanted expansion or lost input | Music and countdown coexist without pulling focus |
| 00:00 | Choose **Done** when the alert appears or click the completion mark | The latest track returns, music continues and typing still works |

### How observations are recorded

The [read-only observer](../../tools/live-m5.py) samples the visible controls and countdown on the verified window. It records broad foreground categories and state changes. It cannot prove what was typed, where the caret landed or whether audio was audible. Those require the tester's observations. The observer sends no playback, mouse or keyboard actions. No document text, media titles or audio are saved.

### Results

**Partial result.** The manual countdown completed. In the [separate foreground typing test](#foreground-typing-result) the editor stayed focused for 4 minutes 18 seconds. All 18 saved checkpoints showed the expected caret and an enabled media control. Focus changed before completion. A full five-minute coding pass remains open.

The tester watched the manual countdown without coding. The following observations apply to that walkthrough.

| Tester feedback | Assessment |
|---|---|
| Both browser tab clicks worked, including the transparent corner | Passed by tester report. Tab targets were outside the observer's scope |
| Done worked | Confirmed by the tester and the change from completion to an available Start button |
| Pause, Play and Next worked on RC2’s island and the track returned | Passed by tester report. The observer saw no enabled media controls during the countdown and found the clock after dismissal. The discrepancy remains unresolved |
| Watched the countdown | No foreground coding or caret test. Intentional short and sustained hover remain unverified in this run |

### Setup

The initial six-minute setup window ended before the tester started the timer. It is excluded from the countdown measurements.

- The tester initially confirmed music was playing and the correct track was visible.
- A subsequent window check showed the compact clock (120 × 35 pixels) and no controls. A separate Windows media manager query returned no selected session. The reason the session disappeared was not established.
- From 09:53:55 to 09:59:55 the observer saved 36 periodic or changed-state snapshots. RC2 remained visible. No expanded view, enabled playback control, countdown or completion was detected. The observer then stopped. At 10:00:07 RC2 was still responding, and the Windows media manager again reported no selected session. RC2 was left running for the tester.

### Live countdown

The tester confirmed starting the timer on the same RC2 instance. The observer reconnected at 10:06:57 with 04:33 remaining. In the live log, `start` marks the first observed countdown reading. The preceding roughly 27 seconds were not captured.

| Check | Observed result |
|---|---|
| Countdown | All 27 saved countdown readings decreased, from 04:33 to 00:08. The completion control appeared about 10:11:31, **273.186 seconds after the first reading**. This interval is consistent with the time left at reconnection |
| Dismissal | The completion control cleared 5.972 seconds later. **Start 5 min** was available in the expanded panel at 10:11:37. A follow-up check found the compact clock at 120 × 35 pixels. RC2 remained responsive |
| Foreground and hover | All 964 foreground samples through completion were classified as browser. None showed the island in front. No expanded panel was sampled during the countdown. These observations cannot distinguish browser-based coding from other browser use or confirm tab hit targets |
| Music | The pill measured 180 × 45 pixels during the run, consistent with the timer-only layout at 125%. No enabled Play, Pause or Next action was observed. Windows reported no selected media session at 10:07 and 10:10 and again after completion. This does not establish whether music was audible |

### Foreground automation on the same RC2 instance

After the walkthrough the tester asked for automated typing and hover checks. The [foreground test](../../tools/foreground-m5.py) opens a disposable native Windows edit control, moves the pointer over the island and invokes named timer buttons through UI Automation. It requires the scratch window to be foreground, active and focused before each character. It sends character messages only to its own control. It sends no playback commands. A focus loss stops typing and closes the test editor.

| Attempt | Observation |
|---|---|
| [Preflight](../evidence/rc2/m5-rc2-foreground.jsonl) and [editor setup](../evidence/rc2/m5-rc2-foreground-2.jsonl) | RC2 was hidden. The test could not establish the start screen and did not start a countdown. A separate Windows query reported Playing |
| [10:17 trial](../evidence/rc2/m5-rc2-foreground-3.jsonl) | After a foreground recheck, the compact player exposed Pause media. An 85.5 ms pointer visit stayed compact. A sustained visit expanded the panel, Start showed 05:00 and the panel collapsed after the pointer left. The scratch editor retained focus through these steps. The last saved caret was 1,451 at about 45 seconds. Typing stopped about 48 seconds after Start when the editor lost foreground or focus |
| [10:19 retry](../evidence/rc2/m5-rc2-foreground-4.jsonl) | The test matched the interrupted countdown at 03:02 before cancelling it. An 85.9 ms visit stayed compact. The panel expanded on sustained hover and collapsed on leave. Start and the first insertion kept focus. About four seconds after Start the editor lost focus. RC2 was hidden and was not the foreground window when checked. The last Windows input was 125 ms earlier. The source of the focus change is unknown |
| [10:21 retry](../evidence/rc2/m5-rc2-foreground-5.jsonl) | The prior countdown matched at 03:09. The editor lost focus about 11 seconds into the new trial as the tester was confirming availability. Windows reported fresh input. RC2 was visible and outside the foreground |

Each retry matched the previous test's expected remaining time before cancelling the interrupted timer. The failed attempts are excluded from the five-minute measurements. The tester then confirmed the desktop was available for an uninterrupted run.

**Visibility finding.** RC2 was still hidden one second after the scratch editor came to the foreground during setup. The harness requested the same foreground recheck used by RC2's window event handler before proceeding. Automatic restoration requires a separate regression check. The observations do not identify what took focus during the interrupted trials.

**Measurement note.** In the first attempt, the probe expected the compact countdown at the end of the accessible label. RC2 puts the timer before the track in the combined view. The [probe](../../tools/inspect-m5.ps1) now reads that layout separately. The original logs are unchanged.

### Foreground typing result

The [longest attempt](../evidence/rc2/m5-rc2-foreground-6.jsonl) ran on the normal desktop at 125% with the same verified binary. The harness cleared the prior trial at 04:36 and invoked Start at about 10:22:07. The editor lost focus at about 10:26:26. No timed attempt was resumed or combined with another to count as five minutes.

| Check | Result |
|---|---|
| Foreground typing with media | **Partial.** All 18 checkpoints from 05:00 through 00:45 showed the scratch editor active, focused and in front, with Pause media enabled. Each logged selection matched the expected offset in the [source file](../../tools/benchmark-m5.py) with Windows line endings. The last saved checkpoint was edit 256 at caret 7,987. Audio was not sampled |
| Pointer hover | **Passed in this run.** The 85.6 and 85.7 ms visits stayed compact. Sustained visits before Start and two minutes into typing expanded in 467.5 and 466.1 ms and collapsed in 425.3 and 425.7 ms. The editor kept focus through all four visits |
| Interruption | The first deactivation was 258.405 seconds after the recorded Start state. At the next check the island was visible and outside the foreground, with 78 ms since Windows input. The event does not identify the cause. Typing stopped, the scratch window closed and no text was redirected |
| End of session | **Unverified.** The harness did not reach the 300-edit text comparison, completion or post-Done typing. A [separate check](../evidence/rc2/m5-rc2-foreground-finish.jsonl) skipped opening another editor because the desktop was busy. At 10:27:24 the foreground client covered the primary monitor, RC2 was hidden and the process was responsive. This later observation does not establish what caused focus loss |

### Remaining blockers

1. Complete one uninterrupted foreground run with a selected player, all 300 edits, exact text and caret checks, and typing after Done. Check playback actions, title and artwork changes, tab clicks and return to the latest track together with typing. The manual and automated evidence cover different parts of that sequence.
2. Verify automatic restoration after leaving full screen without sending a recheck. Repeat media selection and restoration to resolve the difference between the walkthrough report and the observer. No defect has been attributed to a specific player.
3. Keep the [other release gates](M5-portable-release.md#remaining-release-blockers) open, including keyboard and accessibility checks, the default 25-minute flow, physical hardware coverage, disconnected operation, displayed performance, verified build inputs and clean-machine testing.
