mod raster;
#[cfg(test)]
mod tests;

use std::io;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows_sys::core::w;

use super::geometry::Geometry;
use super::panel::{Action, Bounds, Button, Font, Panel};
use super::profile;
use crate::skin::{Color, Skin};
use inv_island::{TimerAction, Transport};
use raster::{Ambient, ControlKind, Raster};

#[derive(Clone, Copy, Default)]
pub struct Feedback {
    pub focus: Option<usize>,
    pub hot: Option<Action>,
    pub pressed: Option<Action>,
}

fn inset(r: RECT, amount: i32) -> RECT {
    RECT {
        left: r.left + amount,
        top: r.top + amount,
        right: r.right - amount,
        bottom: r.bottom - amount,
    }
}

/// Draw one label in white onto the black coverage surface. The returned
/// coverage is coloured and composited later, which keeps text out of GDI's
/// alpha channel and lets the glass underneath stay translucent.
fn text(dc: HDC, view: Geometry, mut rect: RECT, value: &str, font: Font, center: bool) {
    let (size, weight, display) = match font {
        Font::Title => (16, FW_SEMIBOLD, true),
        Font::Body => (14, FW_SEMIBOLD, false),
        Font::Muted | Font::Status => (13, FW_NORMAL, false),
        Font::Clock | Font::Digits => (17, FW_SEMIBOLD, true),
        Font::Countdown => (20, FW_SEMIBOLD, true),
        Font::Symbol(_) => return,
    };
    let face = if display {
        w!("Segoe UI Variable Display")
    } else {
        w!("Segoe UI Variable Text")
    };
    let mut flags = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
    if center {
        flags |= DT_CENTER;
    }
    let wide: Vec<_> = value.encode_utf16().collect();
    // Short secondary labels such as "Focus complete" have a tight fixed
    // slot. Let them step down a pixel at a time instead of showing an
    // ellipsis; long titles and artist names still truncate as before.
    let mut height = view.px(size);
    let minimum = view.px(11);
    // SAFETY: The selected font is restored before disposal. DrawTextW and
    // GetTextExtentPoint32W read the borrowed slice for this call only. The
    // mask is white on black, and the host never shows it directly.
    unsafe {
        loop {
            let handle = CreateFontW(
                -height,
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                face,
            );
            let old = SelectObject(dc, handle);
            if font == Font::Status && height > minimum {
                let mut extent = SIZE::default();
                GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut extent);
                if extent.cx > rect.right - rect.left {
                    SelectObject(dc, old);
                    DeleteObject(handle);
                    height -= 1;
                    continue;
                }
            }
            SetTextColor(dc, 0x00ff_ffff);
            if matches!(font, Font::Clock | Font::Digits | Font::Countdown) && wide.len() == 5 {
                // The colon and four digit cells keep their positions even if
                // Windows substitutes a font with proportional numerals.
                let colon = (height * 26 + 50) / 100;
                let cell = ((height * 57 + 50) / 100).min((rect.right - rect.left - colon) / 4);
                if center {
                    rect.left += (rect.right - rect.left - 4 * cell - colon) / 2;
                }
                for (i, ch) in wide.iter().enumerate() {
                    rect.right = rect.left + if i == 2 { colon } else { cell };
                    DrawTextW(
                        dc,
                        ch,
                        1,
                        &mut rect,
                        DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
                    );
                    rect.left = rect.right;
                }
            } else {
                DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut rect, flags);
            }
            SelectObject(dc, old);
            DeleteObject(handle);
            break;
        }
    }
}

#[derive(Clone, Copy)]
struct Style {
    kind: ControlKind,
    foreground: Color,
    inset: i32,
    hot: bool,
    pressed: bool,
}

fn style(button: Button, compact: bool, feedback: Feedback, skin: &Skin) -> Style {
    use ControlKind::*;
    let (kind, foreground, inset) = match button.action {
        Action::Media(_) if compact => (Prominent, skin.foreground, 3),
        Action::Media(Transport::Play | Transport::Pause) => (Prominent, skin.foreground, 0),
        Action::Media(_) => (Clear, skin.foreground, 1),
        Action::Timer(TimerAction::Cancel | TimerAction::Extend(_)) => (Clear, skin.foreground, 0),
        Action::Timer(_) => (Accent, skin.on_accent, 0),
    };
    let hot = feedback.hot == Some(button.action);
    let pressed = hot && feedback.pressed == Some(button.action);
    if !button.enabled {
        return Style {
            kind: Disabled,
            foreground: skin.foreground.mix(skin.background, 62),
            inset,
            hot: false,
            pressed: false,
        };
    }
    Style {
        kind,
        foreground,
        inset: inset + i32::from(pressed),
        hot,
        pressed,
    }
}

fn button(raster: &mut Raster<'_>, view: Geometry, button: Button, style: Style, focused: bool) {
    let bounds = view.rect(button.bounds);
    let rect = inset(bounds, view.px(style.inset));
    raster.control(rect, style.kind, style.hot, style.pressed, focused);
    if let Action::Media(command) = button.action {
        let side = view.px(match button.bounds.2 {
            32 => 15,
            36 => 18,
            _ => 20,
        });
        let x = (bounds.left + bounds.right - side) / 2;
        let y = (bounds.top + bounds.bottom - side) / 2;
        raster.transport(
            RECT {
                left: x,
                top: y,
                right: x + side,
                bottom: y + side,
            },
            command,
            style.foreground,
        );
    }
}

fn shapes(raster: &mut Raster<'_>, view: Geometry, panel: &Panel, feedback: Feedback) {
    if let Some(artwork) = &panel.artwork {
        let rect = if panel.divider {
            Bounds(16, 14, 52, 52)
        } else {
            Bounds(7, 6, 24, 24)
        };
        raster.artwork(view.rect(rect), artwork);
    }
    if panel.divider {
        raster.divider(view.rect(Bounds(20, 77, 332, 1)));
    }
    for label in &panel.labels {
        if let Font::Symbol(symbol) = label.font {
            raster.symbol(view.rect(label.bounds), symbol);
        }
    }
    for (i, b) in panel.buttons.iter().enumerate() {
        let style = style(*b, panel.size.height == 36, feedback, raster.skin);
        button(raster, view, *b, style, feedback.focus == Some(i));
    }
}

fn draw_text_mask(dc: HDC, view: Geometry, panel: &Panel) {
    for label in &panel.labels {
        if matches!(label.font, Font::Symbol(_)) {
            continue;
        }
        text(
            dc,
            view,
            view.rect(label.bounds),
            &label.text,
            label.font,
            matches!(label.font, Font::Clock | Font::Digits),
        );
    }
    for b in &panel.buttons {
        if let Action::Timer(_) = b.action {
            text(dc, view, view.rect(b.bounds), b.caption(), Font::Body, true);
        }
    }
}

fn label_ink(font: Font, skin: &Skin) -> (Color, f32) {
    match font {
        Font::Muted => (skin.muted, 0.34),
        Font::Status => (skin.foreground, 0.34),
        Font::Digits => (skin.highlight, 0.44),
        Font::Symbol(_) => (skin.foreground, 0.),
        Font::Title | Font::Body | Font::Clock | Font::Countdown => (skin.foreground, 0.42),
    }
}

pub fn draw(
    hwnd: HWND,
    view: Geometry,
    panel: &Panel,
    outgoing: Option<&Panel>,
    feedback: Feedback,
    skin: &Skin,
    mut probe: Option<&mut profile::Probe>,
) -> io::Result<()> {
    let t_pos = probe.is_some().then(std::time::Instant::now);
    let position = view.position(skin.offset_x)?;
    if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_pos) {
        p.geo_us += t0.elapsed().as_micros() as u64;
    }
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: view.alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    render_profiled(
        view,
        panel,
        outgoing,
        feedback,
        skin,
        probe,
        |dc, size, _| {
            // SAFETY: The DIB stays selected for the entire synchronous copy.
            let result = unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    null_mut(),
                    &position,
                    &size,
                    dc,
                    &POINT::default(),
                    0,
                    &blend,
                    ULW_ALPHA,
                )
            };
            if result == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        },
    )
}

// Offscreen tests and the live window use exactly the same pixel path: CPU
// glass material, vector glyphs, then GDI text masks composited in colour.
#[cfg_attr(not(test), allow(dead_code))]
fn render(
    view: Geometry,
    panel: &Panel,
    feedback: Feedback,
    skin: &Skin,
    submit: impl FnOnce(HDC, SIZE, &[u32]) -> io::Result<()>,
) -> io::Result<()> {
    render_layers(view, panel, None, feedback, skin, submit)
}

#[cfg_attr(not(test), allow(dead_code))]
fn render_layers(
    view: Geometry,
    panel: &Panel,
    outgoing: Option<&Panel>,
    feedback: Feedback,
    skin: &Skin,
    submit: impl FnOnce(HDC, SIZE, &[u32]) -> io::Result<()>,
) -> io::Result<()> {
    render_profiled(view, panel, outgoing, feedback, skin, None, submit)
}

fn render_profiled(
    view: Geometry,
    panel: &Panel,
    outgoing: Option<&Panel>,
    feedback: Feedback,
    skin: &Skin,
    mut probe: Option<&mut profile::Probe>,
    submit: impl FnOnce(HDC, SIZE, &[u32]) -> io::Result<()>,
) -> io::Result<()> {
    let width = view.px(view.size.width);
    let height = view.px(view.size.height);
    if let Some(p) = probe.as_deref_mut() {
        p.width_px = width;
        p.height_px = height;
        p.dpi = view.dpi();
        p.animating = u8::from(view.animating());
        p.outgoing = u8::from(view.outgoing());
        p.solid = u8::from(skin.solid_surface());
        p.has_cover = u8::from(matches!(
            panel.artwork,
            Some(super::panel::Artwork::Cover(_))
        ));
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: Both top-down DIBs hold width * height BGRA pixels and remain
    // selected until their bitmaps are deleted. All GDI text is flushed to the
    // mask before its coverage is read; submitted pixels are owned by the DIB.
    unsafe {
        let t_surf = probe.is_some().then(std::time::Instant::now);
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            let error = io::Error::last_os_error();
            DeleteDC(dc);
            return Err(error);
        }
        let old = SelectObject(dc, bitmap);
        let mask_dc = CreateCompatibleDC(null_mut());
        if mask_dc.is_null() {
            let error = io::Error::last_os_error();
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            return Err(error);
        }
        let mut mask_bits = null_mut();
        let mask_bitmap = CreateDIBSection(
            mask_dc,
            &info,
            DIB_RGB_COLORS,
            &mut mask_bits,
            null_mut(),
            0,
        );
        if mask_bitmap.is_null() {
            let error = io::Error::last_os_error();
            DeleteDC(mask_dc);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            return Err(error);
        }
        let old_mask = SelectObject(mask_dc, mask_bitmap);
        if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_surf) {
            p.surf_us += t0.elapsed().as_micros() as u64;
        }

        let count = width as usize * height as usize;
        let a_raster = probe.is_some().then(profile::AllocSnap::now);
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), count);
        pixels.fill(0);
        let passive = Feedback::default();
        let layers = match outgoing {
            Some(old) => [
                (old, view.outgoing_alpha(), passive),
                (panel, view.incoming_alpha(), feedback),
            ],
            None => [(panel, 1., feedback), (panel, 0., passive)],
        };
        let mut raster_total = 0u64;
        {
            let mut canvas = Raster {
                pixels,
                width: width as usize,
                height: height as usize,
                origin: POINT::default(),
                dip: view.dip(),
                skin,
                blend: 1.,
            };
            let radius = (height as f32 * 0.5).min(view.px(skin.radius) as f32);
            let ambient = match outgoing {
                Some(old) => Ambient::between(
                    Ambient::new(old.artwork.as_ref(), skin),
                    Ambient::new(panel.artwork.as_ref(), skin),
                    view.incoming_alpha(),
                ),
                None => Ambient::new(panel.artwork.as_ref(), skin),
            };
            let t_bd = probe.is_some().then(std::time::Instant::now);
            canvas.backdrop(radius, ambient);
            if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_bd) {
                let us = t0.elapsed().as_micros() as u64;
                p.backdrop_us += us;
                raster_total += us;
            }
            for (layer, weight, layer_feedback) in layers {
                if weight <= 1. / 255. {
                    continue;
                }
                let (content, origin) = view.fit(layer);
                let t_text = probe.is_some().then(std::time::Instant::now);
                let a_text = probe.is_some().then(profile::AllocSnap::now);
                PatBlt(mask_dc, 0, 0, width, height, BLACKNESS);
                SetBkMode(mask_dc, TRANSPARENT as i32);
                SetViewportOrgEx(mask_dc, origin.x, origin.y, null_mut());
                draw_text_mask(mask_dc, content, layer);
                SetViewportOrgEx(mask_dc, 0, 0, null_mut());
                GdiFlush();
                if let (Some(p), Some(t0), Some(a0)) = (probe.as_deref_mut(), t_text, a_text) {
                    p.text_us += t0.elapsed().as_micros() as u64;
                    let a1 = profile::AllocSnap::now();
                    #[cfg(feature = "profile")]
                    {
                        let d = a1.delta(a0);
                        p.text_alloc += d.allocs + d.reallocs;
                    }
                    #[cfg(not(feature = "profile"))]
                    let _ = a0;
                    #[cfg(not(feature = "profile"))]
                    let _ = a1;
                    p.gdi_mid = profile::gdi_objects();
                }
                canvas.origin = origin;
                canvas.blend = weight;
                let t_sh = probe.is_some().then(std::time::Instant::now);
                shapes(&mut canvas, content, layer, layer_feedback);
                if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_sh) {
                    let us = t0.elapsed().as_micros() as u64;
                    p.shapes_us += us;
                    raster_total += us;
                }
                let t_ink = probe.is_some().then(std::time::Instant::now);
                // Borrow only after GDI has flushed this layer. The next
                // layer clears and writes to the same mask bitmap.
                let mask = std::slice::from_raw_parts(mask_bits.cast::<u32>(), count);
                for label in &layer.labels {
                    if matches!(label.font, Font::Symbol(_)) {
                        continue;
                    }
                    let (ink, shadow) = label_ink(label.font, skin);
                    canvas.ink(
                        mask,
                        width as usize,
                        content.rect(label.bounds),
                        ink,
                        shadow,
                    );
                }
                for b in &layer.buttons {
                    if let Action::Timer(_) = b.action {
                        let style = style(*b, false, layer_feedback, skin);
                        let shadow = if style.kind == ControlKind::Accent {
                            0.
                        } else {
                            0.36
                        };
                        canvas.ink(
                            mask,
                            width as usize,
                            content.rect(b.bounds),
                            style.foreground,
                            shadow,
                        );
                    }
                }
                if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_ink) {
                    let us = t0.elapsed().as_micros() as u64;
                    p.ink_us += us;
                    raster_total += us;
                }
            }
        }
        if let (Some(p), Some(a0)) = (probe.as_deref_mut(), a_raster) {
            p.raster_us = raster_total;
            let a1 = profile::AllocSnap::now();
            #[cfg(feature = "profile")]
            {
                let d = a1.delta(a0);
                p.raster_alloc = d.allocs + d.reallocs;
            }
            #[cfg(not(feature = "profile"))]
            let _ = a0;
            #[cfg(not(feature = "profile"))]
            let _ = a1;
        }
        let output = std::slice::from_raw_parts(bits.cast::<u32>(), count);
        let t_sub = probe.is_some().then(std::time::Instant::now);
        let result = submit(
            dc,
            SIZE {
                cx: width,
                cy: height,
            },
            output,
        );
        if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_sub) {
            p.submit_us = t0.elapsed().as_micros() as u64;
        }
        let t_drop = probe.is_some().then(std::time::Instant::now);
        SelectObject(mask_dc, old_mask);
        DeleteObject(mask_bitmap);
        DeleteDC(mask_dc);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        if let (Some(p), Some(t0)) = (probe, t_drop) {
            p.surf_us += t0.elapsed().as_micros() as u64;
        }
        result
    }
}
