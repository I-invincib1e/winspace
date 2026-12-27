# Phase 2 · Open Skydive from the Windows tray

**25 December 2026 · Local pilot · Passed on Invi’s Windows 11 installation**

Invi confirmed that selecting **Open Skydive** from the INV Island tray menu opened Skydive directly. The earlier standalone Windows activation probe also opened the correct surface. The default 0.1 build and the RC3 ZIP remain separate.

## Use the pilot

1. Run [the local pilot](../../dist/phase2-skydive/inv-island.exe). The two builds share the single-instance guard. Exit the running island before switching builds.
2. Right-click the mint INV Island tray icon, including in the hidden-icons menu. Select **Open Skydive**. The menu mnemonic is **D**.
3. Continue in Skydive. ChatGPT owns eligibility, setup, permissions and any task. INV Island supplies no prompt and reads no screen, microphone, editor text or clipboard for this action.

While a launch is pending, reopening the menu shows a disabled **Opening Skydive…**. If Windows rejects the activation, reopen the menu for **Retry Skydive** and a diagnostic. Check for Skydive in the ChatGPT sidebar as described in [OpenAI’s Windows instructions](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows). There is no automatic browser, installer or alternate app launch. To roll back, exit the pilot and run the [original candidate](../RC3-acceptance.md#candidate-identity).

## How it works

The installed ChatGPT package `26.1218.6710.0` registers the application ID `Skydive`. The [Rust launcher](../../src/desktop/skydive.rs) requests the exact [Windows application identity](https://learn.microsoft.com/en-us/windows/configuration/store/find-aumid) `OpenAI.Codex_2p2nqsd0c76g0!Skydive` with [ActivateApplication](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-iapplicationactivationmanager-activateapplication). This identity was observed locally. OpenAI documents the sidebar path and may change the package registration. Retest after updates.

The [tray](../../src/desktop/tray.rs) dispatches a single explicit command. A short-lived worker owns its COM apartment and posts a success bit to the [window thread](../../src/desktop/mod.rs). Opening the menu, hovering, timer ticks and playback never invoke the launcher. Only the selected action intentionally opens another app. No key injection, API credentials, new background service or network client is involved.

## Reproduce on a configured Windows MSVC machine

```powershell
cargo fmt --check
cargo clippy --all-targets --locked --offline --features skydive -- -D warnings
cargo test --locked --offline --features skydive
cargo build --release --locked --offline --features skydive --target-dir target/phase2 --target x86_64-pc-windows-msvc --config "target.x86_64-pc-windows-msvc.rustflags=['-Ctarget-feature=+crt-static','-Cstrip=symbols']"
```

The executable is under `target/phase2/x86_64-pc-windows-msvc/release/`. The local copy in `dist/phase2-skydive/` is ignored by Git. The optional command below actually opens the installed app.

```powershell
cargo test --locked --offline --features skydive --bin inv-island desktop::skydive::tests::windows_accepts_skydive_activation -- --ignored --exact
```

| Check | Result |
|---|---|
| Default build | Formatting, Clippy with warnings denied, all 49 standard tests and release build passed. Three opt-in tests skipped. |
| Skydive build | Formatting, Clippy, all 52 standard tests and static release build passed. Four opt-in tests skipped by default. Missing-ID failure, duplicate requests, retry and native menu states covered. |
| Live activation | Explicit Rust activation test passed separately. Invi verified direct opening from the installed package probe and then from the running pilot’s tray menu. |
| Pilot executable SHA-256 | `227818633c76cae49264d195b9acc5f483340ab1841c0643d74a3e5ce35d4d55` |
| Original RC3 ZIP SHA-256 | `738dc7e33dcffc2376acc0142f8741e3189975a98bb0ede9789b6d431e8f1fce` unchanged |
| Remaining | Check a clean PC without ChatGPT, keyboard invocation, activation during a focus session and future package versions. The missing-ID test uses a synthetic identifier. Existing static CRT debug-symbol warnings remain. |

This local pilot is unsigned. The [0.1 acceptance matrix](../RC3-acceptance.md) is still open. Use the [Phase 2 plan](../PHASE-2.md) for subsequent motion and performance work.
