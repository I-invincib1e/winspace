//! On-demand DXGI/GDI screen capture, self-exclusion masking, and JPEG encoding (Agent 2).
#![allow(dead_code)]

use std::ptr::null_mut;

use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
use windows::Storage::Streams::{
    Buffer, DataReader, IBuffer, IRandomAccessStream, InMemoryRandomAccessStream,
    InputStreamOptions,
};
use windows::Win32::Foundation::{HMODULE, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{IUnknown, Interface};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{MAX_IMAGE_DIM, ScreenFrame};

struct RawCapture {
    bgra: Vec<u8>,
    width: u32,
    height: u32,
    screen_rect: [i32; 4],
}

/// Scales `(w, h)` proportionally so the longest edge is at most `max_edge`.
pub fn scale_dimensions(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    if w == 0 || h == 0 || max_edge == 0 || (w <= max_edge && h <= max_edge) {
        return (w.max(1), h.max(1));
    }
    if w >= h {
        let h2 = ((u64::from(h) * u64::from(max_edge) + u64::from(w) / 2) / u64::from(w)).max(1);
        (max_edge, h2 as u32)
    } else {
        let w2 = ((u64::from(w) * u64::from(max_edge) + u64::from(h) / 2) / u64::from(h)).max(1);
        (w2 as u32, max_edge)
    }
}

fn axis_span(i: u32, src: u32, dst: u32) -> (u32, u32) {
    let s0 = (u64::from(i) * u64::from(src) / u64::from(dst)) as u32;
    let s1 = ((u64::from(i) + 1) * u64::from(src) / u64::from(dst))
        .max(u64::from(s0) + 1)
        .min(u64::from(src)) as u32;
    (s0, s1)
}

/// Masks `exclude_rect` (screen coords) to `[0, 0, 0, 255]` and downscales BGRA8 to `max_edge`.
pub fn mask_and_downscale_bgra(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    screen_origin: [i32; 2],
    exclude_rect: Option<[i32; 4]>,
    max_edge: u32,
) -> (Vec<u8>, u32, u32) {
    let Some(expected) = (src_w as usize)
        .checked_mul(src_h as usize)
        .and_then(|px| px.checked_mul(4))
        .filter(|&n| n > 0 && src.len() >= n)
    else {
        return (Vec::new(), 0, 0);
    };
    let ex = exclude_rect.and_then(|[l, t, r, b]| {
        let map = |v: i32, o: i32, lim: u32| {
            (i64::from(v) - i64::from(o)).clamp(0, i64::from(lim)) as u32
        };
        let (x0, y0) = (
            map(l, screen_origin[0], src_w),
            map(t, screen_origin[1], src_h),
        );
        let (x1, y1) = (
            map(r, screen_origin[0], src_w),
            map(b, screen_origin[1], src_h),
        );
        (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1])
    });

    let (dst_w, dst_h) = scale_dimensions(src_w, src_h, max_edge);
    if dst_w == src_w && dst_h == src_h {
        let mut out = src[..expected].to_vec();
        if let Some([x0, y0, x1, y1]) = ex {
            for y in y0..y1 {
                for x in x0..x1 {
                    let off = (y as usize * src_w as usize + x as usize) * 4;
                    out[off..off + 4].copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        }
        return (out, dst_w, dst_h);
    }

    let mut out = vec![0u8; dst_w as usize * dst_h as usize * 4];
    for dy in 0..dst_h {
        let (sy0, sy1) = axis_span(dy, src_h, dst_h);
        for dx in 0..dst_w {
            let (sx0, sx1) = axis_span(dx, src_w, dst_w);
            let count = u64::from(sx1 - sx0) * u64::from(sy1 - sy0);
            let mut sum = [0u64; 4];
            for sy in sy0..sy1 {
                let in_y = ex.is_some_and(|[_, y0, _, y1]| sy >= y0 && sy < y1);
                let row = sy as usize * src_w as usize;
                for sx in sx0..sx1 {
                    if in_y && ex.is_some_and(|[x0, _, x1, _]| sx >= x0 && sx < x1) {
                        sum[3] += 255;
                    } else {
                        let off = (row + sx as usize) * 4;
                        for (acc, &v) in sum.iter_mut().zip(&src[off..off + 4]) {
                            *acc += u64::from(v);
                        }
                    }
                }
            }
            let dst_off = (dy as usize * dst_w as usize + dx as usize) * 4;
            for (dst, acc) in out[dst_off..dst_off + 4].iter_mut().zip(sum) {
                *dst = ((acc + count / 2) / count) as u8;
            }
        }
    }
    (out, dst_w, dst_h)
}

/// Encodes a tightly packed BGRA8 buffer as an in-memory JPEG via `Graphics_Imaging`.
pub fn encode_bgra_jpeg(bgra: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    struct WinRtGuard(bool);
    impl Drop for WinRtGuard {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: Balanced with a successful RoInitialize after WinRT objects drop.
                unsafe { RoUninitialize() };
            }
        }
    }
    let valid = (w as usize)
        .checked_mul(h as usize)
        .and_then(|p| p.checked_mul(4))
        .is_some_and(|n| n > 0 && n == bgra.len());
    if !valid {
        return Err(format!("invalid BGRA buffer ({w}x{h}, len {})", bgra.len()));
    }
    // SAFETY: Initializes WinRT MTA; ignores RPC_E_CHANGED_MODE without uninitializing.
    let _guard = match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        Ok(()) => WinRtGuard(true),
        Err(e) if e.code() == RPC_E_CHANGED_MODE => WinRtGuard(false),
        Err(e) => return Err(format!("RoInitialize failed: {e}")),
    };
    encode_bgra_jpeg_winrt(bgra, w, h).map_err(|e| format!("WinRT JPEG encode: {e}"))
}

fn encode_bgra_jpeg_winrt(bgra: &[u8], w: u32, h: u32) -> windows::core::Result<Vec<u8>> {
    let ras: IRandomAccessStream = InMemoryRandomAccessStream::new()?.cast()?;
    {
        let enc = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &ras)?.join()?;
        enc.SetPixelData(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            w,
            h,
            96.0,
            96.0,
            bgra,
        )?;
        enc.FlushAsync()?.join()?;
    }
    let total_size = ras.Size()?;
    let mut out = Vec::with_capacity(usize::try_from(total_size).unwrap_or(0));
    let mut offset = 0u64;
    while offset < total_size {
        let req = u32::try_from(total_size - offset).unwrap_or(u32::MAX);
        let ibuf: IBuffer = Buffer::Create(req)?.cast()?;
        let read_buf = ras
            .GetInputStreamAt(offset)?
            .ReadAsync(&ibuf, req, InputStreamOptions::None)?
            .join()?;
        let got = read_buf.Length()?;
        if got == 0 {
            break;
        }
        let reader = DataReader::FromBuffer(&read_buf)?;
        let start = out.len();
        out.resize(start + got as usize, 0);
        reader.ReadBytes(&mut out[start..])?;
        offset += u64::from(got);
    }
    Ok(out)
}

/// Captures the primary desktop (DXGI with GDI fallback), blacks out `exclude_hwnd`,
/// scales to `<= MAX_IMAGE_DIM`, and returns an in-memory JPEG `ScreenFrame`.
pub fn capture_desktop_excluding(
    exclude_hwnd: isize,
    include_window_title: bool,
) -> Result<ScreenFrame, String> {
    let raw = match capture_dxgi() {
        Ok(Some(raw)) => raw,
        _ => capture_gdi()?,
    };
    let (scaled, width, height) = mask_and_downscale_bgra(
        &raw.bgra,
        raw.width,
        raw.height,
        [raw.screen_rect[0], raw.screen_rect[1]],
        query_exclude_rect(exclude_hwnd),
        MAX_IMAGE_DIM,
    );
    if width == 0 || height == 0 {
        return Err("captured desktop buffer was empty".into());
    }
    Ok(ScreenFrame {
        jpeg_bytes: encode_bgra_jpeg(&scaled, width, height)?,
        width,
        height,
        screen_rect: raw.screen_rect,
        target_title: foreground_title(exclude_hwnd, include_window_title),
    })
}

fn capture_dxgi() -> windows::core::Result<Option<RawCapture>> {
    struct FrameGuard<'a>(&'a IDXGIOutputDuplication);
    impl Drop for FrameGuard<'_> {
        fn drop(&mut self) {
            // SAFETY: Releases the frame acquired by AcquireNextFrame.
            unsafe {
                let _ = self.0.ReleaseFrame();
            }
        }
    }
    let (mut device, mut context) = (None, None);
    // SAFETY: Creates a hardware D3D11 device on the primary adapter for desktop duplication.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    let (Some(device), Some(context)) = (device, context) else {
        return Ok(None);
    };
    let output = unsafe { device.cast::<IDXGIDevice>()?.GetAdapter()?.EnumOutputs(0)? };
    let desc = unsafe { output.GetDesc()? };
    if !desc.AttachedToDesktop.as_bool() || desc.Rotation != DXGI_MODE_ROTATION_IDENTITY {
        return Ok(None);
    }
    let r = desc.DesktopCoordinates;
    let (w, h) = (
        r.right.saturating_sub(r.left),
        r.bottom.saturating_sub(r.top),
    );
    if w <= 0 || h <= 0 {
        return Ok(None);
    }
    let (w, h) = (w as u32, h as u32);
    let unk: IUnknown = device.cast()?;
    let dup = unsafe { output.cast::<IDXGIOutput1>()?.DuplicateOutput(&unk)? };

    for _ in 0..2 {
        let (mut info, mut resource) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        unsafe { dup.AcquireNextFrame(50, &mut info, &mut resource)? };
        let _frame_guard = FrameGuard(&dup);
        if info.LastPresentTime == 0 {
            continue;
        }
        let Some(resource) = resource else {
            return Ok(None);
        };
        let tex: ID3D11Texture2D = resource.cast()?;
        let mut td = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut td) };
        let bgra_fmt = matches!(
            td.Format,
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        );
        if td.Width != w || td.Height != h || !bgra_fmt {
            return Ok(None);
        }
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: td.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: i64::from(D3D11_CPU_ACCESS_READ.0) as u32,
            ..Default::default()
        };
        let mut staging = None;
        unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging))? };
        let Some(staging) = staging else {
            return Ok(None);
        };
        let (dst, src): (ID3D11Resource, ID3D11Resource) = (staging.cast()?, tex.cast()?);
        unsafe { context.CopyResource(&dst, &src) };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { context.Map(&dst, 0, D3D11_MAP_READ, 0, Some(&mut mapped))? };
        let (row_bytes, pitch) = (w as usize * 4, mapped.RowPitch as usize);
        let mut bgra = Vec::new();
        if !mapped.pData.is_null() && pitch >= row_bytes {
            bgra.reserve_exact(row_bytes * h as usize);
            let base = mapped.pData.cast::<u8>();
            for y in 0..h as usize {
                // SAFETY: Staging texture mapped for read with RowPitch >= row_bytes.
                bgra.extend_from_slice(unsafe {
                    std::slice::from_raw_parts(base.add(y * pitch), row_bytes)
                });
            }
        }
        // SAFETY: Balances the successful Map on subresource 0.
        unsafe { context.Unmap(&dst, 0) };
        return Ok((!bgra.is_empty()).then_some(RawCapture {
            bgra,
            width: w,
            height: h,
            screen_rect: [r.left, r.top, r.right, r.bottom],
        }));
    }
    Ok(None)
}

fn capture_gdi() -> Result<RawCapture, String> {
    struct GdiScope {
        screen_dc: HDC,
        mem_dc: HDC,
        bitmap: HGDIOBJ,
        prev: HGDIOBJ,
    }
    impl Drop for GdiScope {
        fn drop(&mut self) {
            // SAFETY: Releases GDI handles in reverse acquisition order.
            unsafe {
                if !self.prev.is_null() {
                    SelectObject(self.mem_dc, self.prev);
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
                if !self.mem_dc.is_null() {
                    DeleteDC(self.mem_dc);
                }
                if !self.screen_dc.is_null() {
                    ReleaseDC(null_mut(), self.screen_dc);
                }
            }
        }
    }

    let screen_rect = primary_screen_rect();
    let (w, h) = (
        screen_rect[2].saturating_sub(screen_rect[0]),
        screen_rect[3].saturating_sub(screen_rect[1]),
    );
    if w <= 0 || h <= 0 {
        return Err("invalid GDI screen bounds".into());
    }
    let mut gdi = GdiScope {
        screen_dc: unsafe { GetDC(null_mut()) },
        mem_dc: null_mut(),
        bitmap: null_mut(),
        prev: null_mut(),
    };
    if gdi.screen_dc.is_null() {
        return Err("GetDC(0) failed".into());
    }
    gdi.mem_dc = unsafe { CreateCompatibleDC(gdi.screen_dc) };
    if gdi.mem_dc.is_null() {
        return Err("CreateCompatibleDC failed".into());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    gdi.bitmap =
        unsafe { CreateDIBSection(gdi.mem_dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
    if gdi.bitmap.is_null() || bits.is_null() {
        return Err("CreateDIBSection failed".into());
    }
    gdi.prev = unsafe { SelectObject(gdi.mem_dc, gdi.bitmap) };
    if gdi.prev.is_null() {
        return Err("SelectObject failed".into());
    }
    let ok = unsafe {
        BitBlt(
            gdi.mem_dc,
            0,
            0,
            w,
            h,
            gdi.screen_dc,
            screen_rect[0],
            screen_rect[1],
            SRCCOPY | CAPTUREBLT,
        )
    };
    if ok == 0 {
        return Err("BitBlt failed".into());
    }
    let (width, height) = (w as u32, h as u32);
    let len = width as usize * height as usize * 4;
    // SAFETY: BitBlt populated the top-down 32-bpp DIB of `width * height` pixels.
    let bgra = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), len) }.to_vec();
    Ok(RawCapture {
        bgra,
        width,
        height,
        screen_rect,
    })
}

fn primary_screen_rect() -> [i32; 4] {
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        let r = info.rcMonitor;
        if r.right > r.left && r.bottom > r.top {
            return [r.left, r.top, r.right, r.bottom];
        }
    }
    unsafe {
        [
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        ]
    }
}

fn query_exclude_rect(exclude_hwnd: isize) -> Option<[i32; 4]> {
    if exclude_hwnd == 0 {
        return None;
    }
    let (hwnd, mut rect) = (exclude_hwnd as HWND, RECT::default());
    unsafe { IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut rect) != 0 }.then_some([
        rect.left,
        rect.top,
        rect.right,
        rect.bottom,
    ])
}

fn foreground_title(exclude_hwnd: isize, include_window_title: bool) -> String {
    if !include_window_title {
        return "Desktop".to_string();
    }
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_null() || (exclude_hwnd != 0 && fg == exclude_hwnd as HWND) {
        return "Desktop".to_string();
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(fg, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return "Desktop".to_string();
    }
    let title = String::from_utf16_lossy(&buf[..len as usize]);
    let trimmed = title.trim();
    if trimmed.is_empty() {
        "Desktop".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_dimensions_preserves_aspect_ratio() {
        assert_eq!(scale_dimensions(1920, 1080, MAX_IMAGE_DIM), (1280, 720));
        assert_eq!(scale_dimensions(1080, 1920, MAX_IMAGE_DIM), (720, 1280));
        assert_eq!(scale_dimensions(800, 600, MAX_IMAGE_DIM), (800, 600));
        assert_eq!(scale_dimensions(1280, 1280, MAX_IMAGE_DIM), (1280, 1280));
    }

    #[test]
    fn mask_and_downscale_blacks_out_excluded_rect() {
        let mut src = vec![0u8; 8 * 8 * 4];
        for px in src.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[32, 96, 224, 255]);
        }
        let (same, w1, h1) =
            mask_and_downscale_bgra(&src, 8, 8, [100, 50], Some([102, 52, 106, 56]), 16);
        assert_eq!((w1, h1), (8, 8));
        assert_eq!(&same[(3 * 8 + 3) * 4..(3 * 8 + 3) * 4 + 4], &[0, 0, 0, 255]);
        assert_eq!(&same[0..4], &[32, 96, 224, 255]);

        let (down, w2, h2) = mask_and_downscale_bgra(&src, 8, 8, [0, 0], Some([0, 0, 4, 4]), 4);
        assert_eq!((w2, h2), (4, 4));
        assert_eq!(&down[0..4], &[0, 0, 0, 255]);
        assert_eq!(
            &down[(3 * 4 + 3) * 4..(3 * 4 + 3) * 4 + 4],
            &[32, 96, 224, 255]
        );
    }

    #[test]
    fn encode_bgra_jpeg_emits_soi_header() {
        let mut bgra = Vec::with_capacity(32 * 32 * 4);
        for y in 0..32u8 {
            for x in 0..32u8 {
                bgra.extend_from_slice(&[x * 8, y * 8, 128, 255]);
            }
        }
        let jpeg = encode_bgra_jpeg(&bgra, 32, 32).expect("synthetic JPEG encode should succeed");
        assert!(jpeg.len() > 16);
        assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]));
        assert!(encode_bgra_jpeg(&[0u8; 4], 2, 2).is_err());
    }
}
