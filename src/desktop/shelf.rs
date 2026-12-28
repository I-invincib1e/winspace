//! Only a single, fully qualified local file reference may cross the drop boundary.
#![allow(non_snake_case)]
use std::cell::Cell;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use super::{Uptime, WINDOW, dispatch, update};
use inv_island::{Event, ShelfItem};
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::core::{Ref, Result, implement};
use windows_sys::Win32::Foundation::HWND as RawWindow;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW, QueryDosDeviceW,
};
use windows_sys::Win32::UI::Shell::{
    DragQueryFileW, HDROP, ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems,
};
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

pub struct Registration(RawWindow);
impl Registration {
    pub fn start(hwnd: RawWindow) -> Result<Self> {
        // The UI thread already owns a single-threaded COM apartment. Balance
        // the additional OLE initialization even when registration fails.
        unsafe {
            OleInitialize(None)?;
            let target: IDropTarget = Target {
                hwnd,
                active: Cell::new(false),
            }
            .into();
            if let Err(e) = RegisterDragDrop(HWND(hwnd), &target) {
                OleUninitialize();
                return Err(e);
            }
        }
        Ok(Self(hwnd))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(HWND(self.0));
            OleUninitialize();
        }
    }
}

fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

#[implement(IDropTarget)]
struct Target {
    hwnd: RawWindow,
    active: Cell<bool>,
}

impl Target {
    fn ready(&self) -> bool {
        (unsafe { IsWindowVisible(self.hwnd) != 0 }) && WINDOW.with_borrow(|w| w.ui.can_drop())
    }
    fn cancel(&self) {
        if self.active.replace(false) {
            dispatch(self.hwnd, Event::ShelfDrag(false));
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // Query only the format here. No file paths are requested before Drop.
        let accept = self.ready()
            && unsafe { (*effect & DROPEFFECT_COPY) == DROPEFFECT_COPY }
            && data
                .as_ref()
                .is_some_and(|o| unsafe { o.QueryGetData(&format()).is_ok() });
        self.active.set(accept);
        if accept {
            dispatch(self.hwnd, Event::ShelfDrag(true));
        }
        unsafe {
            *effect = if accept {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let on = self.active.get()
            && self.ready()
            && WINDOW.with_borrow(|w| w.ui.model.details().shelf_drag_over);
        unsafe {
            *effect = if on {
                *effect & DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.cancel();
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let can_copy = unsafe { (*effect & DROPEFFECT_COPY) == DROPEFFECT_COPY };
        unsafe {
            *effect = DROPEFFECT_NONE;
        }
        if !can_copy || !self.active.get() || !self.ready() {
            self.cancel();
            return Ok(());
        }
        // GetData can reenter the message loop. Recheck suppression and the
        // active drag after returning from the other application.
        let item = data.as_ref().and_then(|obj| {
            let mut medium = unsafe { obj.GetData(&format()).ok()? };
            let item = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
                unsafe { from_drop(medium.u.hGlobal.0) }
            } else {
                None
            };
            unsafe {
                ReleaseStgMedium(&mut medium);
            }
            item
        });
        let mut accepted = false;
        if self.active.replace(false) {
            update(self.hwnd, |ui| {
                if !ui.model.details().shelf_drag_over {
                    return;
                }
                ui.model.dispatch(&Uptime, Event::ShelfDrag(false));
                if let Some(item) = item {
                    // A duplicate is still a handled drop; report COPY so the
                    // source does not present the drop as rejected.
                    accepted = ui.stage(&Uptime, item) || ui.can_drop();
                } else if ui.can_drop() {
                    if !ui.model.pinned() {
                        ui.model
                            .dispatch(&Uptime, Event::Pointer(inv_island::Pointer::BodyClick));
                    }
                    ui.model
                        .dispatch(&Uptime, Event::SelectCard(inv_island::Card::Shelf));
                    ui.feedback(inv_island::Card::Shelf, "Use one local file");
                }
            });
        }
        if accepted {
            unsafe {
                *effect = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }
}

// SAFETY: callers hold the originating storage medium or open clipboard.
pub unsafe fn from_drop(h: HDROP) -> Option<ShelfItem> {
    if h.is_null() || unsafe { DragQueryFileW(h, u32::MAX, null_mut(), 0) } != 1 {
        return None;
    }
    let mut buf = [0u16; 260];
    let len = unsafe { DragQueryFileW(h, 0, null_mut(), 0) } as usize;
    if len == 0
        || len >= buf.len()
        || unsafe { DragQueryFileW(h, 0, buf.as_mut_ptr(), buf.len() as u32) } as usize != len
    {
        return None;
    }
    local(&String::from_utf16(&buf[..len]).ok()?)
}

fn valid_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || path.encode_utf16().count() >= 260
    {
        return false;
    }
    path[3..].split('\\').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        !part.is_empty()
            && !part.ends_with([' ', '.'])
            && !part.contains([':', '/', '?', '*', '"', '<', '>', '|'])
            && !part.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            && !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            && !(stem.chars().count() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.ends_with([
                    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
                ]))
    })
}

pub fn local(path: &str) -> Option<ShelfItem> {
    if !valid_path(path) {
        return None;
    }
    let file = Path::new(path);
    let ext = file
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "lnk" | "url" | "website" | "library-ms" | "search-ms" | "scf"
    ) {
        return None;
    }
    let drive = [path.as_bytes()[0] as u16, 58, 0];
    let root = [drive[0], 58, 92, 0];
    let mut dev = [0u16; 512];
    // Reject mapped, substituted, remote and removable volumes before any metadata call.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != 3
        || unsafe { QueryDosDeviceW(drive.as_ptr(), dev.as_mut_ptr(), dev.len() as u32) } == 0
        || !dev.starts_with(&r"\Device\HarddiskVolume".encode_utf16().collect::<Vec<_>>())
    {
        return None;
    }
    let mut meta = None;
    for part in file.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let info = part.symlink_metadata().ok()?;
        if info.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0 {
            return None;
        }
        meta = Some(info);
    }
    let m = meta?;
    if !m.is_file() {
        return None;
    }
    Some(ShelfItem {
        name: file.file_name()?.to_str()?.to_owned(),
        path: path.to_owned(),
        size_bytes: m.len(),
        is_dir: false,
    })
}

pub fn reveal(item: &ShelfItem) -> bool {
    if local(&item.path).is_none() {
        return false;
    }
    let path: Vec<u16> = item.path.encode_utf16().chain([0]).collect();
    // A PIDL selects the item in Explorer. No shell command or file execution.
    unsafe {
        let id = ILCreateFromPathW(path.as_ptr());
        if id.is_null() {
            return false;
        }
        let hr = SHOpenFolderAndSelectItems(id, 0, null(), 0);
        ILFree(id);
        hr >= 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_regular_local_metadata_and_rejects_ambiguous_targets() {
        for path in [
            r"\\server\file.txt",
            r"\\?\C:\work\file",
            r"C:relative",
            r"C:\a\..\other",
            r"C:\a\.\file",
            r"C:\a\con.txt",
            r"C:\test:stream",
            r"C:\test. ",
            r"C:\shortcut.lnk",
            r"C:\shortcut.url",
            "C:\\x\0y",
        ] {
            assert!(local(path).is_none(), "{path}");
        }
        assert!(local(env!("CARGO_MANIFEST_DIR")).is_none());
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "\\Cargo.toml");
        let file = local(path).expect("workspace is on local disk");
        assert_eq!(file.name, "Cargo.toml");
        assert!(file.size_bytes > 0);
    }

    #[test]
    fn dropfiles_decodes_exactly_one_local_reference_without_a_clipboard() {
        use windows_sys::Win32::Foundation::GlobalFree;
        use windows_sys::Win32::System::Memory::*;
        use windows_sys::Win32::UI::Shell::DROPFILES;
        for count in [1, 2] {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "\\Cargo.toml\0");
            let names: Vec<u16> = path.repeat(count).encode_utf16().chain([0]).collect();
            let offset = std::mem::size_of::<DROPFILES>();
            unsafe {
                let data = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, offset + names.len() * 2);
                let ptr = GlobalLock(data).cast::<u8>();
                assert!(!ptr.is_null());
                let header = ptr.cast::<DROPFILES>();
                (*header).pFiles = offset as u32;
                (*header).fWide = 1;
                std::ptr::copy_nonoverlapping(names.as_ptr(), ptr.add(offset).cast(), names.len());
                GlobalUnlock(data);
                let result = from_drop(data);
                GlobalFree(data);
                assert_eq!(result.is_some(), count == 1);
            }
        }
    }
}
