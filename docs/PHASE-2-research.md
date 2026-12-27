# What INV Island can learn from Apple and Mac utilities

**25 December 2026** · Research for the [Phase 2 proposal](PHASE-2.md). These observations come from platform documentation and product descriptions. We have no hands-on Mac measurements or evidence yet that Invi needs a new control.

**Current direction** — Invi verified the [Skydive tray pilot](milestones/P2-skydive.md). Improve motion clarity and rendering cost next. Keep the current track and remaining time visible together. Use the [five-day review](milestones/M5-daily-review.md) to select additional controls.

## Apple’s own interactions

| Reference | What the user does | Implication for INV Island |
|---|---|---|
| [iPhone Dynamic Island](https://support.apple.com/en-gb/guide/iphone/iph28f50d10d/26/ios/26) and [Live Activities design guidance](https://developer.apple.com/design/human-interface-guidelines/live-activities) | Glance at an ongoing task. Compact, minimal and expanded presentations trade detail for space as activities compete. Touch and hold reveals more. Apple recommends time-bounded tasks, legible essentials and discretion with sensitive data. | A focus session has a clear start and end. Preserve the countdown position when the title changes. Let the title truncate first. Keep extra actions out of the compact pill. |
| [Mac Live Activities with iPhone Mirroring](https://support.apple.com/guide/mac-help/control-your-iphone-from-your-mac-mchl444d53a6/mac) | With mirroring set up, click an iPhone activity in the Mac menu bar to inspect it. Click again to open its app through mirroring, or click elsewhere to dismiss detail while the activity stays visible. | Separate dismissal of detail from stopping a task. Retain the Windows body click to pin and unpin. Opening a player on a second click would interrupt typing. |
| [Control Center](https://support.apple.com/guide/mac-help/quickly-change-settings-with-control-center-mchlc9d0e1f2/mac) and [menu bar customization](https://support.apple.com/en-gb/guide/mac-help/mchl4af84660/mac) | Group common settings such as Focus and volume, then move frequently used controls into easier reach. | Count repeated trips to the tray. If temporary hiding is frequent, promote just that command to pinned detail. Windows still owns volume, brightness and system focus settings. |
| [Finder Quick Actions](https://support.apple.com/guide/mac-help/perform-quick-actions-in-the-finder-on-mac-mchl97ff9142/mac) | The selection, file type and enabled extensions determine which commands are available. | Use timer state to choose the row. Offer durations only while idle. Preserve disabled states for unsupported player commands. |
| [Quick Look](https://support.apple.com/guide/mac-help/preview-a-file-mchlgtd_prev01/mac) | Select a file and press Space to inspect its contents without launching a full editor. | Make detail easy to dismiss. Keep Space available to the foreground editor. File rendering would bring a different workload and privacy boundary. |
| [Spotlight actions and Quick Keys](https://support.apple.com/guide/mac-help/take-actions-and-shortcuts-in-spotlight-mchl4953dfeb/mac) | Assign short keys to repeat actions from Spotlight. | Keep Flow Launcher in charge of global search and commands. Give island actions a short, predictable Tab order inside explicit keyboard mode. |
| [Quick Note](https://support.apple.com/guide/notes/create-a-quick-note-apdf028f7034/mac) and [Hot Corners](https://support.apple.com/en-lb/guide/mac-help/mchlp3000/mac) | Invoke note capture from a corner or shortcut. A modifier can make corner activation more deliberate. | Typing a note needs focus and storage. Defer it. A hidden edge trigger would also compete with browser tabs and transparent corners. |

## Motion, quick settings and screen edges

| Source | Application on Windows |
|---|---|
| [Apple motion guidance](https://developer.apple.com/design/human-interface-guidelines/motion) favors short, precise feedback and restraint on frequent interactions. | Keep playback presses immediate. Compare a crossfade of the changing labels with the current midpoint swap. Test interrupted transitions and instant reduced motion. Proposed timings belong to INV Island. |
| [Window tiling on Mac](https://support.apple.com/guide/mac-help/tile-app-windows-mchlef287e5d/27/mac/27) and [Windows Snap](https://support.microsoft.com/en-us/windows/experience/snap-your-windows) both use the top edge during window arrangement. | Treat dragging an editor to the top Snap bar as a regression check. Keep the invisible area between the pill and screen edge free of triggers. |
| [Windows Settings destinations](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-settings) expose Volume mixer through `ms-settings:apps-volume` and Bluetooth through `ms-settings:bluetooth`. | A Control Center style menu can send a deliberate click to either native page. Keep the destination list fixed and let Windows apply the user’s decisions. |

## Where the MacBook notch ideas come from

Apple documents a **menu-bar** surface for mirrored iPhone Live Activities. The following MacBook notch interactions come from independent developers.

| Product | Documented behavior | What to test here |
|---|---|---|
| [Boring Notch](https://github.com/TheBoredTeam/boring.notch/blob/main/README.md) | Combines music controls, a visualizer, calendar, file shelf and system indicators around the notch. | Media and focus already coexist in RC3. A continuously animated visualizer adds redraws, and a calendar would introduce personal data. Keep both out of the first experiment. |
| [Dropover](https://dropoverapp.com/tips) | Drag files to the notch to create a temporary shelf. A Finder shortcut can also create a shelf. | Ask whether users actually lose their place while moving files between windows. If so, test a temporary reference to one local file before tackling transfer or previews. |

## Windows constraints that change the decision

- **Focus and hit testing.** The [foreground evidence](RC3-acceptance.md#foreground-and-recovery-evidence) covers 300 successful edits without media. Another window took foreground during an automated music trial. Invi's subsequent manual coding-with-music check passed. Keep passive controls focus-safe and test intentional app handoffs separately.
- **Cost of another control.** The [panel](../src/desktop/panel.rs) already shares button rectangles between drawing, input and traversal. The [timer](../src/timer.rs) keeps the interval length for the ring. A short-session experiment can reuse both. The current five-minute test launch is diagnostic, so preserve it independently.
- **Cost of a shelf.** The [UI thread](../src/desktop/accessibility.rs) uses apartment-threaded COM. Microsoft’s [RegisterDragDrop documentation](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-registerdragdrop) requires OLE initialization and message processing on the registering thread. Prove initialization, cancellation and cleanup in isolation. [CF_HDROP](https://learn.microsoft.com/windows/win32/shell/clipboard) can convey paths from a drag data object without monitoring the clipboard. A path alone proves neither locality nor safety.
- **Cost of preview.** [PowerToys Peek](https://learn.microsoft.com/windows/powertoys/peek) already offers on-demand file previews on Windows. Leave preview to a dedicated tool. INV Island should run without PowerToys installed.

The [0.1 PRD](PRD.md) owns the Windows interaction timings, dimensions, local operation and performance targets. The proposed durations, prioritization rules and layout in the [plan](PHASE-2.md) are INV Island design choices. Apple does not specify them.
