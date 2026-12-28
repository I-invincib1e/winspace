//! Explicit user actions only. No clipboard subscription or history.
use inv_island::{NOTE_CAP, ShelfItem};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;

struct Open;
impl Open {
    fn try_open(hwnd: HWND) -> Option<Self> {
        (unsafe { OpenClipboard(hwnd) } != 0).then(|| Self)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

pub fn file(hwnd: HWND) -> Option<ShelfItem> {
    let _clipboard = Open::try_open(hwnd)?;
    unsafe { super::shelf::from_drop(GetClipboardData(CF_HDROP.0.into())) }
}

pub fn paste(hwnd: HWND) -> Option<String> {
    let _clipboard = Open::try_open(hwnd)?;
    // Copy a bounded UTF-16 prefix while the clipboard owns this handle.
    unsafe {
        let data = GetClipboardData(CF_UNICODETEXT.0.into());
        if data.is_null() {
            return None;
        }
        let len = (GlobalSize(data) / 2).min(NOTE_CAP * 2);
        let buf = GlobalLock(data).cast::<u16>();
        if buf.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(buf, len);
        let end = units.iter().position(|&c| c == 0).unwrap_or(len);
        let text = String::from_utf16_lossy(&units[..end]);
        GlobalUnlock(data);
        (!text.is_empty()).then(|| text.replace("\r\n", "\n").replace('\r', "\n"))
    }
}

pub fn copy(hwnd: HWND, note: &str) -> bool {
    let Some(_clipboard) = Open::try_open(hwnd) else {
        return false;
    };
    let units: Vec<u16> = note
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    // Allocate and fill before replacing clipboard contents. Windows takes
    // ownership only if SetClipboardData succeeds.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if mem.is_null() {
            return false;
        }
        let dst = GlobalLock(mem).cast::<u16>();
        if !dst.is_null() {
            std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
            GlobalUnlock(mem);
            if EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT.0.into(), mem).is_null() {
                return true;
            }
        }
        GlobalFree(mem);
        false
    }
}
