use std::io;
use std::ptr::{null, null_mut};

use super::skins::Snapshot;
use crate::skin::Preset;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

pub const CALLBACK: u32 = WM_APP + 1;
pub const VISIBILITY: usize = 1;
pub const TEMPORARY_HIDE: usize = 2;
pub const KEYBOARD: usize = 3;
pub const EXIT: usize = 5;
pub const OBSIDIAN: usize = 6;
pub const MONOCHROME: usize = 7;
pub const FOLDER: usize = 8;
pub const RESTORE: usize = 9;
const KEY_SELECT: u32 = NIN_SELECT | 1;

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

pub fn install(hwnd: HWND) -> io::Result<()> {
    // A mint pill with three dark waveform bars, in a 32-bit BGRA icon.
    let mut pixels = [0u32; 32 * 32];
    let mut mask = [0xffu8; 32 * 4];
    for y in 0..32i32 {
        for x in 0..32i32 {
            let dx = x - x.clamp(10, 21);
            let dy = y - 16;
            if dx * dx + dy * dy <= 100 {
                let bar = match x {
                    9..=11 | 20..=22 => dy.abs() <= 3,
                    14..=16 => dy.abs() <= 6,
                    _ => false,
                };
                let index = (y * 32 + x) as usize;
                pixels[index] = if bar { 0xff090a0c } else { 0xff9be5c9 };
                mask[index / 8] &= !(0x80 >> (index % 8));
            }
        }
    }
    // SAFETY: The two bitmaps live through CreateIcon. Explorer copies the
    // icon during NIM_ADD, so the local HICON can then be destroyed.
    unsafe {
        let icon = CreateIcon(
            null_mut(),
            32,
            32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr().cast(),
        );
        if icon.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut data = icon_data(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.hIcon = icon;
        data.uCallbackMessage = CALLBACK;
        for (slot, value) in data.szTip.iter_mut().zip("INV Island".encode_utf16()) {
            *slot = value;
        }
        let added = Shell_NotifyIconW(NIM_ADD, &data);
        DestroyIcon(icon);
        if added == 0 {
            return Err(io::Error::other("Unable to add the INV Island tray icon"));
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if Shell_NotifyIconW(NIM_SETVERSION, &data) == 0 {
            remove(hwnd);
            return Err(io::Error::other("Unable to configure tray events"));
        }
    }
    Ok(())
}

pub fn remove(hwnd: HWND) {
    unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd)) };
}

pub fn describe(hwnd: HWND, appearance: &Snapshot) {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_TIP | NIF_SHOWTIP;
    let text = format!(
        "INV Island — {}",
        appearance.error.as_ref().unwrap_or(&appearance.skin.name)
    );
    for (slot, value) in data.szTip.iter_mut().take(127).zip(text.encode_utf16()) {
        *slot = value;
    }
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

pub fn requested(lp: LPARAM) -> bool {
    matches!(lp as u16 as u32, WM_CONTEXTMENU | NIN_SELECT | KEY_SELECT)
}

pub fn popup(hwnd: HWND, point: POINT, visible: bool, appearance: &Snapshot) -> usize {
    // SAFETY: The menu and static UTF-16 labels outlive TrackPopupMenu's
    // nested message loop. TPM_RETURNCMD returns the chosen entry directly.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let visibility = if visible { w!("&Hide") } else { w!("&Show") };
        AppendMenuW(menu, MF_STRING, VISIBILITY, visibility);
        AppendMenuW(menu, MF_STRING, TEMPORARY_HIDE, w!("Hide for &10 minutes"));
        AppendMenuW(menu, MF_STRING, KEYBOARD, w!("&Keyboard controls"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        if let Some(error) = &appearance.error {
            let text = format!("{} — {error}", appearance.preset.folder());
            let wide: Vec<_> = text
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect::<String>()
                .replace('&', "&&")
                .encode_utf16()
                .chain(Some(0))
                .collect();
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, wide.as_ptr());
        }
        let check = |preset| {
            if appearance.preset == preset {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            }
        };
        AppendMenuW(
            menu,
            MF_STRING | check(Preset::Obsidian),
            OBSIDIAN,
            w!("&Obsidian"),
        );
        AppendMenuW(
            menu,
            MF_STRING | check(Preset::Monochrome),
            MONOCHROME,
            w!("&Monochrome"),
        );
        AppendMenuW(menu, MF_STRING, FOLDER, w!("Open skin &folder"));
        AppendMenuW(menu, MF_STRING, RESTORE, w!("&Restore default skin"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, EXIT, w!("E&xit"));
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        choice as usize
    }
}
