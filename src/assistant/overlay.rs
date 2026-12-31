//! Click-through mint target reticle overlay window (Agent 3).
#![allow(dead_code)]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, SIZE, WAIT_FAILED, WAIT_OBJECT_0,
    WAIT_TIMEOUT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HTTRANSPARENT, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostQuitMessage,
    QS_ALLINPUT, RegisterClassExW, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WM_CLOSE, WM_DESTROY, WM_NCHITTEST, WM_QUIT, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_sys::core::{PCWSTR, w};

const RETICLE_EDGE_PX: u32 = 48;
const MINT_R: f32 = 147.0;
const MINT_G: f32 = 232.0;
const MINT_B: f32 = 201.0;

static CLASS_REG: OnceLock<Result<(), String>> = OnceLock::new();

fn class_name() -> PCWSTR {
    w!("InvAssistantReticle")
}

pub fn render_reticle_bgra(edge_px: u32) -> Vec<u8> {
    if edge_px == 0 {
        return Vec::new();
    }
    let edge = edge_px as usize;
    let mut buf = vec![0u8; edge * edge * 4];
    let size = edge_px as f32;
    let center = (size - 1.0) * 0.5;
    let half = size * 0.5;
    let r_outer = half * 0.65;
    let w_outer = (size * 0.038).max(1.0);
    let r_inner = half * 0.30;
    let w_inner = (size * 0.024).max(0.75);
    let r_tick_in = half * 0.44;
    let r_tick_out = half * 0.84;

    for y in 0..edge {
        for x in 0..edge {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = dx.hypot(dy);
            if dist > half - 0.8 {
                continue;
            }
            let outer_dist = (dist - r_outer).abs();
            let outer_cov = (1.0 - (outer_dist - (w_outer - 0.5)).max(0.0)).clamp(0.0, 1.0);
            let halo_cov = (1.0 - outer_dist / (w_outer + 2.4)).clamp(0.0, 1.0);
            let inner_dist = (dist - r_inner).abs();
            let inner_cov = (1.0 - (inner_dist - (w_inner - 0.5)).max(0.0)).clamp(0.0, 1.0);

            let tick_h = (1.0 - (dy.abs() - 0.6).max(0.0)).clamp(0.0, 1.0)
                * (1.0 - (r_tick_in - dx.abs()).max(0.0)).clamp(0.0, 1.0)
                * (1.0 - (dx.abs() - r_tick_out).max(0.0)).clamp(0.0, 1.0);
            let tick_v = (1.0 - (dx.abs() - 0.6).max(0.0)).clamp(0.0, 1.0)
                * (1.0 - (r_tick_in - dy.abs()).max(0.0)).clamp(0.0, 1.0)
                * (1.0 - (dy.abs() - r_tick_out).max(0.0)).clamp(0.0, 1.0);
            let tick_cov = tick_h.max(tick_v);

            let alpha = outer_cov
                .max(inner_cov * 0.62)
                .max(tick_cov * 0.60)
                .max(halo_cov * 0.20)
                .clamp(0.0, 1.0);
            let a = (alpha * 255.0).round() as u8;
            if a == 0 {
                continue;
            }
            let scale = f32::from(a) / 255.0;
            let idx = (y * edge + x) * 4;
            buf[idx] = (MINT_B * scale).round().min(f32::from(a)) as u8;
            buf[idx + 1] = (MINT_G * scale).round().min(f32::from(a)) as u8;
            buf[idx + 2] = (MINT_R * scale).round().min(f32::from(a)) as u8;
            buf[idx + 3] = a;
        }
    }
    buf
}

fn ensure_reticle_class() -> Result<(), String> {
    CLASS_REG
        .get_or_init(|| {
            // SAFETY: Registers the stateless overlay window class once for this module.
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(reticle_wnd_proc),
                hInstance: unsafe { GetModuleHandleW(null()) },
                lpszClassName: class_name(),
                ..Default::default()
            };
            if unsafe { RegisterClassExW(&wc) } == 0 {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS as i32) {
                    return Err(format!("RegisterClassExW failed: {err}"));
                }
            }
            Ok(())
        })
        .clone()
}

unsafe extern "system" fn reticle_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_CLOSE => {
            // SAFETY: Destroys the layered reticle window owned by this thread.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            // SAFETY: Terminates the helper thread message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => {
            // SAFETY: Forwards unhandled messages to default Win32 window proc.
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
    }
}

fn paint_reticle(hwnd: HWND, win_x: i32, win_y: i32, edge: u32) -> Result<(), String> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: edge as i32,
            biHeight: -(edge as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let pixels = render_reticle_bgra(edge);
    // SAFETY: Allocates a temporary top-down DIB section, uploads via UpdateLayeredWindow,
    // and releases GDI objects before returning.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err(format!(
                "CreateCompatibleDC failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            let err = std::io::Error::last_os_error();
            DeleteDC(dc);
            return Err(format!("CreateDIBSection failed: {err}"));
        }
        let old = SelectObject(dc, bitmap);
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
        let pos = POINT { x: win_x, y: win_y };
        let size = SIZE {
            cx: edge as i32,
            cy: edge as i32,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &pos,
            &size,
            dc,
            &src,
            0,
            &blend,
            ULW_ALPHA,
        );
        let err = (ok == 0).then(std::io::Error::last_os_error);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        match err {
            Some(e) => Err(format!("UpdateLayeredWindow failed: {e}")),
            None => Ok(()),
        }
    }
}

fn run_reticle_thread(
    x: i32,
    y: i32,
    duration_ms: u32,
    stop_event: &OwnedHandle,
    ready_tx: mpsc::SyncSender<Result<(), String>>,
) {
    if let Err(err) = ensure_reticle_class() {
        let _ = ready_tx.send(Err(err));
        return;
    }
    let edge = RETICLE_EDGE_PX;
    let half = (edge / 2) as i32;
    let win_x = x - half;
    let win_y = y - half;
    let ex_style =
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
    // SAFETY: Creates and owns the click-through layered window on this dedicated thread.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            class_name(),
            w!("INV Target Reticle"),
            WS_POPUP,
            win_x,
            win_y,
            edge as i32,
            edge as i32,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    if hwnd.is_null() {
        let _ = ready_tx.send(Err(format!(
            "CreateWindowExW failed: {}",
            std::io::Error::last_os_error()
        )));
        return;
    }
    if let Err(err) = paint_reticle(hwnd, win_x, win_y, edge) {
        // SAFETY: Destroys failed window on its creating thread.
        unsafe { DestroyWindow(hwnd) };
        let _ = ready_tx.send(Err(err));
        return;
    }
    // SAFETY: Shows window without activating or stealing focus from foreground apps.
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    let _ = ready_tx.send(Ok(()));

    let deadline = Instant::now() + Duration::from_millis(u64::from(duration_ms));
    let wait_handle = stop_event.as_raw_handle();
    let mut msg = MSG::default();
    loop {
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == WM_QUIT {
                return;
            }
            // SAFETY: Dispatches pending messages for the reticle window.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let wait_ms = remaining.as_millis().min(u128::from(u32::MAX)) as u32;
        // SAFETY: Waits for early stop event signal, window message, or timeout.
        let status = unsafe {
            MsgWaitForMultipleObjectsEx(1, &wait_handle, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if status == WAIT_OBJECT_0 || status == WAIT_TIMEOUT || status == WAIT_FAILED {
            break;
        }
    }
    // SAFETY: Destroys the window on its owning thread and drains WM_DESTROY/WM_QUIT.
    unsafe {
        DestroyWindow(hwnd);
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub struct TargetReticle {
    stop_event: Arc<OwnedHandle>,
    thread: Option<JoinHandle<()>>,
}

impl TargetReticle {
    pub fn show_point(x: i32, y: i32, duration_ms: u32) -> Result<Self, String> {
        // SAFETY: Creates a manual-reset, non-signaled Win32 event owned via OwnedHandle.
        let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
        if raw.is_null() {
            return Err(format!(
                "CreateEventW failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `raw` is a newly created kernel event handle.
        let stop_event = Arc::new(unsafe { OwnedHandle::from_raw_handle(raw) });
        let thread_stop = Arc::clone(&stop_event);
        let (tx, rx) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("inv-reticle".into())
            .spawn(move || run_reticle_thread(x, y, duration_ms, &thread_stop, tx))
            .map_err(|e| format!("failed to spawn reticle thread: {e}"))?;

        match rx.recv() {
            Ok(Ok(())) => Ok(Self {
                stop_event,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                let _ = thread.join();
                Err("reticle thread terminated before reporting readiness".into())
            }
        }
    }
}

impl Drop for TargetReticle {
    fn drop(&mut self) {
        // SAFETY: Signals the manual-reset event before joining the reticle thread.
        unsafe { SetEvent(self.stop_event.as_raw_handle()) };
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_reticle_bgra_corners_ring_and_premultiplied_invariant() {
        assert!(render_reticle_bgra(0).is_empty());

        let edge = 48usize;
        let buf = render_reticle_bgra(edge as u32);
        assert_eq!(buf.len(), edge * edge * 4);

        for (x, y) in [(0, 0), (edge - 1, 0), (0, edge - 1), (edge - 1, edge - 1)] {
            let i = (y * edge + x) * 4;
            assert_eq!(
                &buf[i..i + 4],
                &[0, 0, 0, 0],
                "corner ({x}, {y}) must have 0 alpha"
            );
        }

        let mut ring_mint_hits = 0usize;
        for y in 0..edge {
            for x in 0..edge {
                let i = (y * edge + x) * 4;
                let (b, g, r, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
                assert!(
                    b <= a && g <= a && r <= a,
                    "premultiplied invariant broken at ({x},{y})"
                );
                let dist = ((x as f32 - 23.5).hypot(y as f32 - 23.5) - 24.0 * 0.65).abs();
                if dist <= 1.2 && a > 200 && g > b && b > r && r > 0 {
                    ring_mint_hits += 1;
                }
            }
        }
        assert!(
            ring_mint_hits > 20,
            "expected mint pixels along ring radius, got {ring_mint_hits}"
        );
    }
}
