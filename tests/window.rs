#![cfg(windows)]

// This opt-in check moves the pointer on an interactive desktop. It never sends
// clicks or keystrokes to other applications. The recorded replay covers those.
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

struct DesktopProbe {
    child: Child,
    cursor: POINT,
    local: std::path::PathBuf,
}

impl Drop for DesktopProbe {
    fn drop(&mut self) {
        // Also clean up the test's own process on an assertion failure.
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        unsafe { SetCursorPos(self.cursor.x, self.cursor.y) };
        let _ = std::fs::remove_dir_all(&self.local);
    }
}

fn wait_for(description: &str, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "Timed out waiting for {description}"
        );
        sleep(Duration::from_millis(10));
    }
}

fn bounds(window: HWND) -> RECT {
    let mut rect = RECT::default();
    assert_ne!(unsafe { GetWindowRect(window, &mut rect) }, 0);
    rect
}

fn wait_for_size(window: HWND, width: i32, height: i32) {
    let mut last = (0, 0);
    let mut pointer_inside = None;
    wait_for(&format!("animated resize to {width} x {height}"), || {
        let r = bounds(window);
        let mut pointer = POINT::default();
        assert_ne!(unsafe { GetCursorPos(&mut pointer) }, 0);
        let hovering = unsafe { WindowFromPoint(pointer) } == window;
        if pointer_inside != Some(hovering) {
            println!("pointer over island {hovering}");
            pointer_inside = Some(hovering);
        }
        let size = (r.right - r.left, r.bottom - r.top);
        if last != size {
            println!("window {} x {}", size.0, size.1);
            last = size;
        }
        let corners = [
            (r.left + 2, r.top + 2),
            (r.right - 3, r.top + 2),
            (r.left + 2, r.bottom - 3),
            (r.right - 3, r.bottom - 3),
        ];
        let blocked = corners
            .into_iter()
            .find(|&(x, y)| unsafe { WindowFromPoint(POINT { x, y }) == window });
        // Ignore a sample that straddles two different animation frames.
        let after = bounds(window);
        if r.left != after.left
            || r.top != after.top
            || r.right != after.right
            || r.bottom != after.bottom
        {
            return false;
        }
        assert!(
            blocked.is_none(),
            "blocked corner during motion at {blocked:?}"
        );
        (r.right - r.left, r.bottom - r.top) == (width, height)
    });
}

fn check_shape(window: HWND, width: i32, height: i32) {
    let r = bounds(window);
    assert_eq!((r.right - r.left, r.bottom - r.top), (width, height));
    for x in [r.left + 2, r.right - 3] {
        for y in [r.top + 2, r.bottom - 3] {
            assert_ne!(
                unsafe { WindowFromPoint(POINT { x, y }) },
                window,
                "blocked corner at {x},{y}"
            );
        }
    }
    let center = POINT {
        x: r.left + width / 2,
        y: r.top + height / 2,
    };
    assert_eq!(unsafe { WindowFromPoint(center) }, window);
}

#[test]
#[ignore = "moves the pointer on an interactive Windows desktop"]
fn live_window_preserves_focus_and_excludes_corners() {
    // SAFETY: This test runs on its own thread. It only queries desktop geometry
    // and posts WM_CLOSE to a window matched by both class and child process ID.
    unsafe {
        assert_ne!(
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2),
            0
        );
        let mut cursor = POINT::default();
        assert_ne!(GetCursorPos(&mut cursor), 0);
        let foreground = GetForegroundWindow();
        assert!(!foreground.is_null());
        // Test the bundled geometry without touching the user's skin files.
        let local = std::env::temp_dir().join(format!("inv-window-test-{}", std::process::id()));
        std::fs::create_dir(&local).unwrap();
        let executable = std::env::var_os("INV_TEST_EXE")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_inv-island").into());
        let child = Command::new(executable)
            .env("LOCALAPPDATA", &local)
            .spawn()
            .unwrap();
        let mut probe = DesktopProbe {
            child,
            cursor,
            local,
        };
        let x = GetSystemMetrics(SM_CXSCREEN) / 2;
        let outside = GetSystemMetrics(SM_CYSCREEN) / 2;
        assert_ne!(SetCursorPos(x, outside), 0);
        let mut window = null_mut();
        wait_for("the new probe", || {
            window = FindWindowExW(null_mut(), null_mut(), w!("InvIsland"), null());
            while !window.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                if pid == probe.child.id() && IsWindowVisible(window) != 0 {
                    return true;
                }
                window = FindWindowExW(null_mut(), window, w!("InvIsland"), null());
            }
            false
        });
        let dpi = GetDpiForWindow(window) as i32;
        let px = |dip: i32| (dip * dpi + 48) / 96;
        // Allow the initial Windows selection to reach the UI. Never issue
        // transport commands to the user's selected player.
        sleep(Duration::from_millis(500));
        let (width, height, expanded) = if bounds(window).right - bounds(window).left == px(96) {
            (96, 28, 76)
        } else {
            (216, 36, 144)
        };
        let inside = bounds(window).top + px(14);
        check_shape(window, px(width), px(height));
        assert_eq!(GetForegroundWindow(), foreground);

        // A short visit must not expand after the pointer leaves.
        assert_ne!(SetCursorPos(x, inside), 0);
        sleep(Duration::from_millis(100));
        assert_ne!(SetCursorPos(x, outside), 0);
        sleep(Duration::from_millis(350));
        check_shape(window, px(width), px(height));

        assert_ne!(SetCursorPos(x, inside), 0);
        wait_for_size(window, px(372), px(expanded));
        check_shape(window, px(372), px(expanded));
        assert_eq!(GetForegroundWindow(), foreground);

        // Returning before the leave deadline must keep the expanded shape.
        assert_ne!(SetCursorPos(x, outside), 0);
        sleep(Duration::from_millis(100));
        assert_ne!(SetCursorPos(x, inside), 0);
        sleep(Duration::from_millis(450));
        check_shape(window, px(372), px(expanded));
        assert_ne!(SetCursorPos(x, outside), 0);
        wait_for_size(window, px(width), px(height));
        check_shape(window, px(width), px(height));
        assert_eq!(GetForegroundWindow(), foreground);

        // Exercise the actual layered window with synthetic DPI notifications.
        // No display settings are modified. Match the native DPI again at exit.
        for scale in [96, 120, 144, dpi] {
            let suggested = bounds(window);
            SendMessageW(
                window,
                WM_DPICHANGED,
                (scale * 65537) as usize,
                (&raw const suggested) as isize,
            );
            let convert = |dip: i32| (dip * scale + 48) / 96;
            check_shape(window, convert(width), convert(height));
            let r = bounds(window);
            assert_eq!(r.left, (2 * x - convert(width)) / 2);
            println!(
                "DPI {scale}, bounds {} x {} at {},{}",
                r.right - r.left,
                r.bottom - r.top,
                r.left,
                r.top
            );
        }
        let origin = bounds(window);
        let point = POINT {
            x,
            y: origin.top + px(10),
        };
        let hidden = || {
            assert_eq!(IsWindowVisible(window), 0);
            assert_ne!(WindowFromPoint(point), window);
        };
        SendMessageW(window, WM_POWERBROADCAST, PBT_APMSUSPEND as usize, 0);
        hidden();
        SendMessageW(window, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 0);
        SendMessageW(
            window,
            WM_POWERBROADCAST,
            PBT_APMRESUMEAUTOMATIC as usize,
            0,
        );
        hidden();
        SendMessageW(window, WM_POWERBROADCAST, PBT_APMRESUMESUSPEND as usize, 0);
        hidden();
        SendMessageW(window, WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as usize, 0);
        SendMessageW(window, WM_DISPLAYCHANGE, 32, 0);
        check_shape(window, px(width), px(height));
        assert_eq!(GetForegroundWindow(), foreground);
        assert_ne!(PostMessageW(window, WM_CLOSE, 0, 0), 0);
        wait_for("process exit", || probe.child.try_wait().unwrap().is_some());
        assert!(probe.child.wait().unwrap().success());
    }
}
