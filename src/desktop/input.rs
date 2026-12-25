use std::cell::Cell;
use std::io;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;

pub const RECHECK: u32 = WM_APP + 3;
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    // Opening the tray overflow can give focus to Explorer before the menu opens.
    static ISLAND: Cell<HWND> = const { Cell::new(null_mut()) };
    static LAST_APP: Cell<HWND> = const { Cell::new(null_mut()) };
}

pub struct ForegroundTracker(Vec<HWINEVENTHOOK>);

impl ForegroundTracker {
    pub fn start(island: HWND) -> io::Result<Self> {
        // SAFETY: An out-of-context notification runs on this message thread.
        // The registered free function has static lifetime.
        unsafe {
            remember(GetForegroundWindow());
            let mut tracker = Self(Vec::new());
            ISLAND.set(island);
            for event in [
                EVENT_SYSTEM_FOREGROUND,
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_SYSTEM_MINIMIZEEND,
            ] {
                let hook = SetWinEventHook(
                    event,
                    event,
                    null_mut(),
                    Some(foreground_changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_null() {
                    return Err(io::Error::last_os_error());
                }
                tracker.0.push(hook);
            }
            Ok(tracker)
        }
    }
}

impl Drop for ForegroundTracker {
    fn drop(&mut self) {
        ISLAND.set(null_mut());
        for hook in self.0.drain(..) {
            unsafe { UnhookWinEvent(hook) };
        }
    }
}

unsafe extern "system" fn foreground_changed(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        remember(hwnd);
    } else if object != OBJID_WINDOW || child != 0 || hwnd != unsafe { GetForegroundWindow() } {
        return;
    }
    let island = ISLAND.get();
    if !island.is_null() {
        unsafe { PostMessageW(island, RECHECK, 0, 0) };
    }
}

pub fn covers(client: RECT, screen: RECT) -> bool {
    client.left <= screen.left
        && client.top <= screen.top
        && client.right >= screen.right
        && client.bottom >= screen.bottom
}

// Compare the client area with the entire primary monitor. Invisible resize
// borders on ordinary maximized windows can extend beyond the work area.
pub fn full_screen(island: HWND) -> bool {
    let Ok(info) = super::geometry::primary_info() else {
        return false;
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null()
            || hwnd == island
            || hwnd == GetShellWindow()
            || hwnd == GetDesktopWindow()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
        {
            return false;
        }
        let mut name = [0u16; 128];
        let len = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
        if matches!(
            String::from_utf16_lossy(&name[..len as usize]).as_str(),
            "WorkerW" | "Progman" | "Shell_TrayWnd"
        ) {
            return false;
        }
        let mut client = RECT::default();
        let mut origin = POINT::default();
        if GetClientRect(hwnd, &mut client) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return false;
        }
        client.left += origin.x;
        client.top += origin.y;
        client.right += origin.x;
        client.bottom += origin.y;
        covers(client, info.rcMonitor)
    }
}

fn remember(hwnd: HWND) {
    let mut name = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    if len == 0 {
        return;
    }
    match String::from_utf16_lossy(&name[..len as usize]).as_str() {
        "Shell_TrayWnd"
        | "Shell_SecondaryTrayWnd"
        | "NotifyIconOverflowWindow"
        | "TopLevelWindowForOverflowXamlIsland"
        | "Progman"
        | "WorkerW"
        | "InvIsland" => {}
        _ => LAST_APP.set(hwnd),
    }
}

pub fn previous(hwnd: HWND) -> HWND {
    let current = unsafe { GetForegroundWindow() };
    if current != hwnd {
        remember(current);
    }
    LAST_APP.get()
}

pub fn restore(hwnd: HWND, previous: HWND) {
    // Only return focus if the user hasn't already switched to another app.
    unsafe {
        if GetForegroundWindow() == hwnd
            && IsWindowVisible(previous) != 0
            && IsIconic(previous) == 0
        {
            SetForegroundWindow(previous);
        }
    }
}

pub fn watch_outside_clicks(hwnd: HWND, pinned: bool) -> io::Result<()> {
    // Generic desktop / mouse. Request normal mouse delivery alongside raw
    // button notifications only while pinned, so other apps keep their clicks.
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if pinned {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: if pinned { hwnd } else { null_mut() },
    };
    if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn outside_down(hwnd: HWND, lp: LPARAM) -> bool {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: Called during WM_INPUT while the raw handle is valid. Read the
    // union's mouse member only after checking the copied header.
    unsafe {
        if GetRawInputData(
            lp as HRAWINPUT,
            RID_INPUT,
            (&raw mut input).cast(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        ) == u32::MAX
            || input.header.dwType != RIM_TYPEMOUSE
        {
            return false;
        }
        let flags = input.data.mouse.Anonymous.Anonymous.usButtonFlags as u32;
        let down =
            RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN;
        flags & down != 0 && WindowFromPoint(point(GetMessagePos() as isize)) != hwnd
    }
}

pub fn point(packed: isize) -> POINT {
    POINT {
        x: packed as i16 as i32,
        y: (packed >> 16) as i16 as i32,
    }
}
