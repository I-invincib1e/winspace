mod raster;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::io;
use std::ptr::null_mut;
use std::rc::Rc;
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum FontKind {
    Title,
    Body,
    Muted,
    Status,
    Caption,
    NoteBody,
    Clock,
    Digits,
    Countdown,
}

impl FontKind {
    fn from(font: Font) -> Option<Self> {
        match font {
            Font::Title => Some(Self::Title),
            Font::Body => Some(Self::Body),
            Font::Muted => Some(Self::Muted),
            Font::Status => Some(Self::Status),
            Font::Caption => Some(Self::Caption),
            Font::NoteBody => Some(Self::NoteBody),
            Font::Clock => Some(Self::Clock),
            Font::Digits => Some(Self::Digits),
            Font::Countdown => Some(Self::Countdown),
            Font::Symbol(_) => None,
        }
    }
}

#[derive(Clone)]
struct CachedMask {
    width: usize,
    height: usize,
    alpha: Rc<[u8]>,
}

struct MaskEntry {
    width: i32,
    height: i32,
    kind: FontKind,
    center: bool,
    text: String,
    stamp: u64,
    alpha: Rc<[u8]>,
}

const TEXT_CACHE_CAP: usize = 32;

struct TextMaskCache {
    dpi: i32,
    clock: u64,
    entries: Vec<MaskEntry>,
}

impl TextMaskCache {
    const fn new() -> Self {
        Self {
            dpi: 0,
            clock: 0,
            entries: Vec::new(),
        }
    }

    fn reset_for_dpi(&mut self, dpi: i32) {
        if self.dpi != dpi {
            self.entries.clear();
            self.dpi = dpi;
        }
    }

    fn get(
        &mut self,
        w: i32,
        h: i32,
        kind: FontKind,
        center: bool,
        text: &str,
    ) -> Option<CachedMask> {
        let entry = self.entries.iter_mut().find(|e| {
            e.width == w && e.height == h && e.kind == kind && e.center == center && e.text == text
        })?;
        self.clock = self.clock.wrapping_add(1);
        entry.stamp = self.clock;
        Some(CachedMask {
            width: w as usize,
            height: h as usize,
            alpha: Rc::clone(&entry.alpha),
        })
    }

    fn insert(
        &mut self,
        w: i32,
        h: i32,
        kind: FontKind,
        center: bool,
        text: &str,
        alpha: Rc<[u8]>,
    ) {
        if let Some(existing) = self.entries.iter_mut().find(|e| {
            e.width == w && e.height == h && e.kind == kind && e.center == center && e.text == text
        }) {
            self.clock = self.clock.wrapping_add(1);
            existing.stamp = self.clock;
            existing.alpha = alpha;
            return;
        }
        if self.entries.len() >= TEXT_CACHE_CAP
            && let Some((oldest, _)) = self.entries.iter().enumerate().min_by_key(|(_, e)| e.stamp)
        {
            self.entries.swap_remove(oldest);
        }
        self.clock = self.clock.wrapping_add(1);
        self.entries.push(MaskEntry {
            width: w,
            height: h,
            kind,
            center,
            text: text.to_owned(),
            stamp: self.clock,
            alpha,
        });
    }
}

#[allow(dead_code)]
pub(super) fn measure_text_px(dpi: i32, font: Font, value: &str) -> (i32, i32) {
    let Some((size, weight, display)) = text_spec(font) else {
        return (0, 0);
    };
    let px = (size * dpi + 48) / 96;
    if matches!(font, Font::Clock | Font::Digits | Font::Countdown) && value.len() == 5 {
        let colon = (px * 26 + 50) / 100;
        let cell = (px * 57 + 50) / 100;
        return (4 * cell + colon, px);
    }
    let wide: Vec<u16> = value.encode_utf16().collect();
    if wide.is_empty() {
        return (0, px);
    }
    // SAFETY: Creates a temporary memory DC, selects the font briefly for
    // measurement, and cleans up both before returning.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return (0, px);
        }
        let mut fonts = FontBatch::new();
        let (handle, transient) = fonts.get(px, weight, display);
        let old = SelectObject(dc, handle);
        let mut extent = SIZE::default();
        GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut extent);
        SelectObject(dc, old);
        if transient && !handle.is_null() {
            DeleteObject(handle);
        }
        drop(fonts);
        DeleteDC(dc);
        (extent.cx, extent.cy.max(px))
    }
}

#[allow(dead_code)]
pub(super) struct TextMask {
    pub width: usize,
    pub height: usize,
    pub alpha: Rc<[u8]>,
}

#[allow(dead_code)]
pub(super) fn text_mask(
    dpi: i32,
    w: i32,
    h: i32,
    font: Font,
    center: bool,
    value: &str,
    cacheable: bool,
) -> io::Result<Option<TextMask>> {
    let Some(kind) = FontKind::from(font) else {
        return Ok(None);
    };
    if w <= 0 || h <= 0 {
        return Ok(None);
    }
    if let Some(hit) = TEXT_CACHE.with_borrow_mut(|cache| {
        cache.reset_for_dpi(dpi);
        cache.get(w, h, kind, center, value)
    }) {
        return Ok(Some(TextMask {
            width: hit.width,
            height: hit.height,
            alpha: hit.alpha,
        }));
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
    unsafe {
        let mask_dc = CreateCompatibleDC(null_mut());
        if mask_dc.is_null() {
            return Err(io::Error::last_os_error());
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
            return Err(error);
        }
        let old_mask = SelectObject(mask_dc, mask_bitmap);
        SetBkMode(mask_dc, TRANSPARENT as i32);
        PatBlt(mask_dc, 0, 0, w, h, BLACKNESS);
        let mut fonts = FontBatch::new();
        let view = Geometry::new(
            dpi,
            super::panel::Size {
                width: 0,
                height: 0,
            },
        );
        let rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        text(mask_dc, &mut fonts, view, rect, value, font, center);
        GdiFlush();
        let src = std::slice::from_raw_parts(mask_bits.cast::<u32>(), w as usize * h as usize);
        let alpha: Rc<[u8]> = src
            .iter()
            .map(|&p| (p & 255) as u8)
            .collect::<Vec<_>>()
            .into();
        if cacheable && font != Font::NoteBody {
            TEXT_CACHE.with_borrow_mut(|cache| {
                cache.reset_for_dpi(dpi);
                cache.insert(w, h, kind, center, value, Rc::clone(&alpha));
            });
        }
        drop(fonts);
        SelectObject(mask_dc, old_mask);
        DeleteObject(mask_bitmap);
        DeleteDC(mask_dc);
        Ok(Some(TextMask {
            width: w as usize,
            height: h as usize,
            alpha,
        }))
    }
}

#[allow(dead_code)]
pub(super) fn submit_pixels(
    hwnd: HWND,
    position: POINT,
    width: i32,
    height: i32,
    source_alpha: u8,
    pixels: &[u32],
    mut probe: Option<&mut profile::Probe>,
) -> io::Result<()> {
    if width <= 0 || height <= 0 || pixels.len() < width as usize * height as usize {
        return Ok(());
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
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: source_alpha,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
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
        let count = width as usize * height as usize;
        std::slice::from_raw_parts_mut(bits.cast::<u32>(), count).copy_from_slice(&pixels[..count]);
        if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_surf) {
            p.surf_us += t0.elapsed().as_micros() as u64;
        }
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let t_sub = probe.is_some().then(std::time::Instant::now);
        let ok = UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &position,
            &size,
            dc,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        );
        if let (Some(p), Some(t0)) = (probe.as_deref_mut(), t_sub) {
            p.submit_us = t0.elapsed().as_micros() as u64;
        }
        let t_drop = probe.is_some().then(std::time::Instant::now);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        if let (Some(p), Some(t0)) = (probe, t_drop) {
            p.surf_us += t0.elapsed().as_micros() as u64;
        }
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

thread_local! {
    static TEXT_CACHE: RefCell<TextMaskCache> = const { RefCell::new(TextMaskCache::new()) };
}

pub fn clear_caches() {
    TEXT_CACHE.with_borrow_mut(|c| c.entries.clear());
    raster::clear_caches();
}

struct FontBatch {
    slots: [(i32, u32, bool, HFONT); 8],
    len: usize,
}

impl FontBatch {
    const fn new() -> Self {
        Self {
            slots: [(0, 0, false, null_mut()); 8],
            len: 0,
        }
    }

    /// Borrow or create an `HFONT` valid for the lifetime of this batch so every
    /// handle is deleted before the frame returns (`gdi_post == 1` at rest).
    unsafe fn get(&mut self, height: i32, weight: u32, display: bool) -> (HFONT, bool) {
        if let Some(&(_, _, _, h)) = self.slots[..self.len]
            .iter()
            .find(|&&(eh, ew, ed, _)| eh == height && ew == weight && ed == display)
        {
            return (h, false);
        }
        let face = if display {
            w!("Segoe UI Variable Display")
        } else {
            w!("Segoe UI Variable Text")
        };
        let handle = unsafe {
            CreateFontW(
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
            )
        };
        if self.len < self.slots.len() && !handle.is_null() {
            self.slots[self.len] = (height, weight, display, handle);
            self.len += 1;
            (handle, false)
        } else {
            (handle, true)
        }
    }
}

impl Drop for FontBatch {
    fn drop(&mut self) {
        for &(_, _, _, handle) in &self.slots[..self.len] {
            if !handle.is_null() {
                // SAFETY: Every cached font is deselected before the batch drops.
                unsafe { DeleteObject(handle) };
            }
        }
    }
}

fn text_spec(font: Font) -> Option<(i32, u32, bool)> {
    match font {
        Font::Title => Some((16, FW_SEMIBOLD, true)),
        Font::Body => Some((14, FW_SEMIBOLD, false)),
        Font::Muted | Font::Status => Some((13, FW_NORMAL, false)),
        Font::Caption => Some((11, FW_NORMAL, false)),
        Font::NoteBody => Some((12, FW_NORMAL, false)),
        Font::Clock | Font::Digits => Some((17, FW_SEMIBOLD, true)),
        Font::Countdown => Some((20, FW_SEMIBOLD, true)),
        Font::Symbol(_) => None,
    }
}

fn button_font(button: Button) -> Font {
    match button.action {
        Action::ShelfClear | Action::Card(_) | Action::HideTen | Action::Jump(_) => Font::Muted,
        _ => Font::Body,
    }
}

/// Draw one label in white onto the black coverage surface. The returned
/// coverage is coloured and composited later, which keeps text out of GDI's
/// alpha channel and lets the glass underneath stay translucent.
fn text(
    dc: HDC,
    fonts: &mut FontBatch,
    view: Geometry,
    mut rect: RECT,
    value: &str,
    font: Font,
    center: bool,
) {
    let Some((size, weight, display)) = text_spec(font) else {
        return;
    };
    let mut flags = if font == Font::NoteBody {
        DT_LEFT | DT_TOP | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX
    } else {
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX
    };
    if center && font != Font::NoteBody {
        flags |= DT_CENTER;
    }
    let mut stack = [0u16; 128];
    let mut spill = Vec::new();
    let mut len = 0usize;
    for unit in value.encode_utf16() {
        if len < stack.len() {
            stack[len] = unit;
            len += 1;
        } else {
            if spill.is_empty() {
                spill.extend_from_slice(&stack);
            }
            spill.push(unit);
        }
    }
    let wide: &[u16] = if spill.is_empty() {
        &stack[..len]
    } else {
        &spill
    };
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
            let (handle, transient) = fonts.get(height, weight, display);
            let old = SelectObject(dc, handle);
            if font == Font::Status && height > minimum {
                let mut extent = SIZE::default();
                GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut extent);
                if extent.cx > rect.right - rect.left {
                    SelectObject(dc, old);
                    if transient && !handle.is_null() {
                        DeleteObject(handle);
                    }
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
            if transient && !handle.is_null() {
                DeleteObject(handle);
            }
            break;
        }
    }
}

struct MaskSlots {
    inline: [Option<CachedMask>; 16],
    overflow: Vec<Option<CachedMask>>,
    len: usize,
}

impl MaskSlots {
    const fn new() -> Self {
        Self {
            inline: [const { None }; 16],
            overflow: Vec::new(),
            len: 0,
        }
    }

    fn push(&mut self, mask: Option<CachedMask>) {
        if self.len < self.inline.len() {
            self.inline[self.len] = mask;
        } else {
            self.overflow.push(mask);
        }
        self.len += 1;
    }

    fn get(&self, index: usize) -> Option<&CachedMask> {
        if index < self.inline.len() {
            self.inline[index].as_ref()
        } else {
            self.overflow.get(index - self.inline.len())?.as_ref()
        }
    }
}

struct MaskPlan<'a> {
    slots: MaskSlots,
    misses: Vec<(usize, RECT, Font, FontKind, bool, &'a str)>,
    miss_w: i32,
    miss_h: i32,
}

impl<'a> MaskPlan<'a> {
    fn new() -> Self {
        Self {
            slots: MaskSlots::new(),
            misses: Vec::new(),
            miss_w: 0,
            miss_h: 0,
        }
    }

    fn push(
        &mut self,
        cache: &mut TextMaskCache,
        rect: RECT,
        font: Font,
        center: bool,
        value: &'a str,
    ) {
        let Some(kind) = FontKind::from(font) else {
            return;
        };
        let idx = self.slots.len;
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 {
            self.slots.push(None);
            return;
        }
        if let Some(hit) = cache.get(w, h, kind, center, value) {
            self.slots.push(Some(hit));
        } else {
            self.slots.push(None);
            self.miss_w = self.miss_w.max(w);
            self.miss_h = self.miss_h.max(h);
            self.misses.push((
                idx,
                RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
                font,
                kind,
                center,
                value,
            ));
        }
    }
}

fn prepare_text_masks(view: Geometry, panel: &Panel, gdi_mid: &mut u32) -> io::Result<MaskSlots> {
    let mut plan = MaskPlan::new();
    TEXT_CACHE.with_borrow_mut(|cache| {
        cache.reset_for_dpi(view.dpi());
        for label in &panel.labels {
            plan.push(
                cache,
                view.rect(label.bounds),
                label.font,
                matches!(label.font, Font::Clock | Font::Digits),
                &label.text,
            );
        }
        for b in &panel.buttons {
            if b.has_caption() {
                plan.push(
                    cache,
                    view.rect(b.bounds),
                    button_font(*b),
                    true,
                    b.caption(),
                );
            }
        }
    });
    let MaskPlan {
        mut slots,
        misses,
        miss_w,
        miss_h,
    } = plan;
    if misses.is_empty() {
        return Ok(slots);
    }

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: miss_w,
            biHeight: -miss_h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: Scratch top-down DIB lives solely for this miss batch and is
    // deselected and deleted before returning, keeping GDI handles at baseline.
    unsafe {
        let mask_dc = CreateCompatibleDC(null_mut());
        if mask_dc.is_null() {
            return Err(io::Error::last_os_error());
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
            return Err(error);
        }
        let old_mask = SelectObject(mask_dc, mask_bitmap);
        SetBkMode(mask_dc, TRANSPARENT as i32);
        let stride = miss_w as usize;
        let src_slice =
            std::slice::from_raw_parts(mask_bits.cast::<u32>(), stride * miss_h as usize);
        let mut fonts = FontBatch::new();
        TEXT_CACHE.with_borrow_mut(|cache| {
            cache.reset_for_dpi(view.dpi());
            for (idx, rect, font, kind, center, value) in misses {
                let rw = rect.right;
                let rh = rect.bottom;
                PatBlt(mask_dc, 0, 0, rw, rh, BLACKNESS);
                text(mask_dc, &mut fonts, view, rect, value, font, center);
                GdiFlush();
                let mut alpha = Vec::with_capacity(rw as usize * rh as usize);
                for y in 0..rh as usize {
                    let row = &src_slice[y * stride..y * stride + rw as usize];
                    alpha.extend(row.iter().map(|&p| (p & 255) as u8));
                }
                let alpha: Rc<[u8]> = alpha.into();
                // Session-only work should leave no old text in the mask cache.
                if font != Font::NoteBody && panel.active_card != inv_island::Card::Shelf {
                    cache.insert(rw, rh, kind, center, value, Rc::clone(&alpha));
                }
                let entry = Some(CachedMask {
                    width: rw as usize,
                    height: rh as usize,
                    alpha,
                });
                if idx < slots.inline.len() {
                    slots.inline[idx] = entry;
                } else {
                    slots.overflow[idx - slots.inline.len()] = entry;
                }
            }
        });
        *gdi_mid = profile::gdi_objects();
        drop(fonts);
        SelectObject(mask_dc, old_mask);
        DeleteObject(mask_bitmap);
        DeleteDC(mask_dc);
    }
    Ok(slots)
}

#[derive(Clone, Copy)]
struct Style {
    kind: ControlKind,
    foreground: Color,
    inset: i32,
    hot: bool,
    pressed: bool,
}

fn style(button: Button, panel: &Panel, feedback: Feedback, skin: &Skin) -> Style {
    use ControlKind::*;
    let compact = panel.size.height == 36;
    let (kind, foreground, inset) = match button.action {
        Action::Media(_) if compact => (Prominent, skin.foreground, 3),
        Action::Media(Transport::Play | Transport::Pause) => (Prominent, skin.foreground, 0),
        Action::Media(_) => (Clear, skin.foreground, 1),
        Action::Timer(TimerAction::Cancel | TimerAction::Extend(_)) => (Clear, skin.foreground, 0),
        Action::Timer(_) => (Accent, skin.on_accent, 0),
        Action::Card(card) if card == panel.active_card => (Accent, skin.on_accent, 0),
        Action::OutputDevice(idx) if panel.active_device == Some(idx) => {
            (Prominent, skin.foreground, 0)
        }
        _ => (Clear, skin.foreground, 0),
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
    if button.is_slider() {
        return;
    }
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
        let rect = panel.artwork_bounds.unwrap_or({
            if panel.divider {
                Bounds(16, 14, 52, 52)
            } else {
                Bounds(7, 6, 24, 24)
            }
        });
        raster.artwork(view.rect(rect), artwork);
    }
    if panel.divider {
        raster.divider(view.rect(Bounds(20, panel.divider_y, 332, 1)));
    }
    for label in &panel.labels {
        if let Font::Symbol(symbol) = label.font {
            raster.symbol(view.rect(label.bounds), symbol);
        }
    }
    for (i, b) in panel.buttons.iter().enumerate() {
        let style = style(*b, panel, feedback, raster.skin);
        button(raster, view, *b, style, feedback.focus == Some(i));
    }
    for s in &panel.sliders {
        raster.slider(view.rect(s.bounds), s.fill, s.accent, s.thumb);
    }
}

#[cfg(test)]
fn draw_text_mask_legacy(dc: HDC, view: Geometry, panel: &Panel) {
    let mut fonts = FontBatch::new();
    for label in &panel.labels {
        if matches!(label.font, Font::Symbol(_)) {
            continue;
        }
        text(
            dc,
            &mut fonts,
            view,
            view.rect(label.bounds),
            &label.text,
            label.font,
            matches!(label.font, Font::Clock | Font::Digits),
        );
    }
    for b in &panel.buttons {
        if b.has_caption() {
            text(
                dc,
                &mut fonts,
                view,
                view.rect(b.bounds),
                b.caption(),
                button_font(*b),
                true,
            );
        }
    }
}

fn label_ink(font: Font, skin: &Skin) -> (Color, f32) {
    match font {
        Font::Muted => (skin.muted, 0.34),
        Font::Status => (skin.foreground, 0.34),
        Font::Caption => (skin.foreground.mix(skin.muted, 25), 0.30),
        Font::NoteBody => (skin.foreground, 0.30),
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

#[cfg(test)]
fn render_layers_uncached(
    view: Geometry,
    panel: &Panel,
    outgoing: Option<&Panel>,
    feedback: Feedback,
    skin: &Skin,
    submit: impl FnOnce(HDC, SIZE, &[u32]) -> io::Result<()>,
) -> io::Result<()> {
    let width = view.px(view.size.width);
    let height = view.px(view.size.height);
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
    unsafe {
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
        let count = width as usize * height as usize;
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
            canvas.backdrop(radius, ambient);
            for (layer, weight, layer_feedback) in layers {
                if weight <= 1. / 255. {
                    continue;
                }
                let (content, origin) = view.fit(layer);
                PatBlt(mask_dc, 0, 0, width, height, BLACKNESS);
                SetBkMode(mask_dc, TRANSPARENT as i32);
                SetViewportOrgEx(mask_dc, origin.x, origin.y, null_mut());
                draw_text_mask_legacy(mask_dc, content, layer);
                SetViewportOrgEx(mask_dc, 0, 0, null_mut());
                GdiFlush();
                canvas.origin = origin;
                canvas.blend = weight;
                shapes(&mut canvas, content, layer, layer_feedback);
                let mask = std::slice::from_raw_parts(mask_bits.cast::<u32>(), count);
                for label in &layer.labels {
                    if matches!(label.font, Font::Symbol(_)) {
                        continue;
                    }
                    let (ink, shadow) = label_ink(label.font, skin);
                    canvas.ink_u32(
                        mask,
                        width as usize,
                        content.rect(label.bounds),
                        ink,
                        shadow,
                    );
                }
                for b in &layer.buttons {
                    if b.has_caption() {
                        let style = style(*b, layer, layer_feedback, skin);
                        let shadow = if style.kind == ControlKind::Accent {
                            0.
                        } else {
                            0.36
                        };
                        canvas.ink_u32(
                            mask,
                            width as usize,
                            content.rect(b.bounds),
                            style.foreground,
                            shadow,
                        );
                    }
                }
            }
        }
        let output = std::slice::from_raw_parts(bits.cast::<u32>(), count);
        let result = submit(
            dc,
            SIZE {
                cx: width,
                cy: height,
            },
            output,
        );
        SelectObject(mask_dc, old_mask);
        DeleteObject(mask_bitmap);
        DeleteDC(mask_dc);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        result
    }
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
    // SAFETY: Top-down DIB holds width * height BGRA pixels and remains selected
    // until deleted. Text coverage masks are rasterized on cache miss in a
    // compact scratch DIB and discarded before returning; submitted pixels are
    // owned by the output DIB.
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
                let mut gdi_mid = 0u32;
                let masks = match prepare_text_masks(content, layer, &mut gdi_mid) {
                    Ok(m) => m,
                    Err(error) => {
                        SelectObject(dc, old);
                        DeleteObject(bitmap);
                        DeleteDC(dc);
                        return Err(error);
                    }
                };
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
                    p.gdi_mid = if gdi_mid != 0 {
                        gdi_mid
                    } else {
                        profile::gdi_objects()
                    };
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
                let mut mask_idx = 0usize;
                for label in &layer.labels {
                    if matches!(label.font, Font::Symbol(_)) {
                        continue;
                    }
                    if let Some(m) = masks.get(mask_idx) {
                        let (ink, shadow) = label_ink(label.font, skin);
                        canvas.ink(
                            &m.alpha,
                            m.width,
                            m.height,
                            content.rect(label.bounds),
                            ink,
                            shadow,
                        );
                    }
                    mask_idx += 1;
                }
                for b in &layer.buttons {
                    if b.has_caption() {
                        if let Some(m) = masks.get(mask_idx) {
                            let style = style(*b, layer, layer_feedback, skin);
                            let shadow = if style.kind == ControlKind::Accent {
                                0.
                            } else {
                                0.36
                            };
                            canvas.ink(
                                &m.alpha,
                                m.width,
                                m.height,
                                content.rect(b.bounds),
                                style.foreground,
                                shadow,
                            );
                        }
                        mask_idx += 1;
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
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        if let (Some(p), Some(t0)) = (probe, t_drop) {
            p.surf_us += t0.elapsed().as_micros() as u64;
        }
        result
    }
}
