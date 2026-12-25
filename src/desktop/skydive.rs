//! Opt-in Windows launch only. No account, prompt, clipboard or app state access.
use std::cell::Cell;
use std::thread;

use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    AO_NOERRORUI, ApplicationActivationManager, IApplicationActivationManager,
};
use windows::core::{PCWSTR, Result, w};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const FINISHED: u32 = WM_APP + 6;
const SKYDIVE: PCWSTR = w!("OpenAI.Codex_2p2nqsd0c76g0!Skydive");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    Opening,
    Unavailable,
}

thread_local! {
    // Read and updated only on the window thread, including inside a nested menu loop.
    static STATUS: Cell<Status> = const { Cell::new(Status::Ready) };
}

pub fn status() -> Status {
    STATUS.get()
}

fn begin() -> bool {
    STATUS.replace(Status::Opening) != Status::Opening
}

pub fn finish(accepted: bool) {
    if status() == Status::Opening {
        STATUS.set(if accepted {
            Status::Ready
        } else {
            Status::Unavailable
        });
    }
}

// A cold app start can take seconds. Keep it off the input and animation thread.
pub fn open(hwnd: HWND) {
    if !begin() {
        return;
    }
    let target = hwnd as isize;
    if thread::Builder::new()
        .name("skydive-launch".into())
        .spawn(move || {
            let accepted = activate(SKYDIVE).is_ok();
            // SAFETY: post only a boolean, never a borrowed pointer or COM object.
            // If the island has exited there is no result to deliver.
            unsafe { PostMessageW(target as HWND, FINISHED, usize::from(accepted), 0) };
        })
        .is_err()
    {
        finish(false);
    }
}

fn activate(id: PCWSTR) -> Result<()> {
    // SAFETY: This worker owns its COM apartment. The manager is released
    // before uninitializing on both success and failure. Windows resolves
    // the installed package by identity, with no executable path or arguments.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let manager: Result<IApplicationActivationManager> =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER);
        let result =
            manager.and_then(|app| app.ActivateApplication(id, PCWSTR::null(), AO_NOERRORUI));
        CoUninitialize();
        result.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_request_at_a_time_and_failure_allows_retry() {
        assert_eq!(status(), Status::Ready);
        assert!(begin());
        assert!(!begin());
        assert_eq!(status(), Status::Opening);
        finish(false);
        assert_eq!(status(), Status::Unavailable);
        assert!(begin());
        finish(true);
        assert_eq!(status(), Status::Ready);
        finish(false);
        assert_eq!(status(), Status::Ready);
    }

    #[test]
    fn missing_target_fails_without_opening_a_fallback() {
        assert!(activate(w!("INVIsland.Nonexistent_0000000000000!Missing")).is_err());
    }

    #[test]
    #[ignore = "opens the installed Skydive application on the interactive desktop"]
    fn windows_accepts_skydive_activation() {
        activate(SKYDIVE).expect("Windows did not accept Skydive activation");
    }
}
