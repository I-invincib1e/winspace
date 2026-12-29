//! Dark optical liquid glass material shader and single-pass shared-element compositor (`--liquid`).
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use std::io;
use std::sync::{Arc, Weak};

use inv_island::Transport;

use super::super::media::EDGE;
use super::super::paint;
use super::super::panel::{Artwork, Font, Symbol};
use super::sdf::SdfShape;
use super::types::{
    AnimatedElement, CanvasFrame, ControlEmphasis, ElementId, ElementKind, FRect, LiquidTheme,
    MotionSnapshot, PointerState, WallpaperBackdrop, dip_to_px, px_to_dip,
};
use crate::skin::{Color, Skin};

type Rgb = [f32; 3];
type Premul = [f32; 4];

struct AmbientEntry {
    source: Weak<[u8]>,
    tones: (Rgb, Rgb),
    stamp: u64,
}

struct LiquidCache {
    clock: u64,
    ambient: Vec<AmbientEntry>,
    cov_scratch: Vec<f32>,
}

impl LiquidCache {
    const fn new() -> Self {
        Self {
            clock: 0,
            ambient: Vec::new(),
            cov_scratch: Vec::new(),
        }
    }

    fn prune_dead(&mut self) {
        self.ambient.retain(|e| e.source.strong_count() > 0);
    }

    fn tones(&mut self, pixels: &Arc<[u8]>) -> Option<(Rgb, Rgb)> {
        self.prune_dead();
        let ptr = Arc::as_ptr(pixels);
        if let Some(entry) = self
            .ambient
            .iter_mut()
            .find(|e| std::ptr::eq(e.source.as_ptr(), ptr))
        {
            self.clock = self.clock.wrapping_add(1);
            entry.stamp = self.clock;
            return Some(entry.tones);
        }
        let tones = cover_tones(pixels)?;
        if self.ambient.len() >= 8
            && let Some((oldest, _)) = self.ambient.iter().enumerate().min_by_key(|(_, e)| e.stamp)
        {
            self.ambient.swap_remove(oldest);
        }
        self.clock = self.clock.wrapping_add(1);
        self.ambient.push(AmbientEntry {
            source: Arc::downgrade(pixels),
            tones,
            stamp: self.clock,
        });
        Some(tones)
    }
}

struct GlassLuts {
    spot: Vec<f32>,
    au: Vec<f32>,
    bu: Vec<f32>,
}

impl GlassLuts {
    const fn new() -> Self {
        Self {
            spot: Vec::new(),
            au: Vec::new(),
            bu: Vec::new(),
        }
    }

    fn clear_and_shrink(&mut self) {
        self.spot.clear();
        self.spot.shrink_to_fit();
        self.au.clear();
        self.au.shrink_to_fit();
        self.bu.clear();
        self.bu.shrink_to_fit();
    }
}

thread_local! {
    static LIQUID_CACHE: RefCell<LiquidCache> = const { RefCell::new(LiquidCache::new()) };
    static GLASS_LUTS: RefCell<GlassLuts> = const { RefCell::new(GlassLuts::new()) };
}

pub fn clear_caches() {
    LIQUID_CACHE.with_borrow_mut(|c| {
        c.ambient.clear();
        c.cov_scratch.clear();
        c.cov_scratch.shrink_to_fit();
    });
    GLASS_LUTS.with_borrow_mut(GlassLuts::clear_and_shrink);
    paint::clear_caches();
}

#[derive(Clone, Copy)]
struct Ambient {
    primary: Rgb,
    secondary: Rgb,
    primary_gain: f32,
    secondary_gain: f32,
}

impl Ambient {
    fn from_artwork(artwork: Option<&Artwork>, theme: &LiquidTheme) -> Self {
        let tones = match artwork {
            Some(Artwork::Cover(pixels)) => LIQUID_CACHE.with_borrow_mut(|c| c.tones(pixels)),
            _ => {
                LIQUID_CACHE.with_borrow_mut(LiquidCache::prune_dead);
                None
            }
        };
        let accent = channels(theme.accent);
        let secondary = channels(theme.secondary_surface);
        let fallback_amount = 0.50 + 0.30 * chroma(accent);
        let fallback = Self {
            primary: accent,
            secondary: mix(accent, secondary, 0.45),
            primary_gain: 0.10 * fallback_amount,
            secondary_gain: 0.07 * fallback_amount,
        };
        let Some((a, b)) = tones else {
            return fallback;
        };
        let amount = (0.72 + 0.32 * chroma(a).max(chroma(b))).min(1.0);
        Self {
            primary: a,
            secondary: b,
            primary_gain: 0.25 * amount,
            secondary_gain: 0.19 * amount,
        }
    }

    fn between(a: Self, b: Self, weight: f32) -> Self {
        let t = weight.clamp(0.0, 1.0);
        Self {
            primary: mix(a.primary, b.primary, t),
            secondary: mix(a.secondary, b.secondary, t),
            primary_gain: a.primary_gain + (b.primary_gain - a.primary_gain) * t,
            secondary_gain: a.secondary_gain + (b.secondary_gain - a.secondary_gain) * t,
        }
    }
}

#[inline]
fn channels(color: Color) -> Rgb {
    [
        (color.0 & 255) as f32,
        ((color.0 >> 8) & 255) as f32,
        ((color.0 >> 16) & 255) as f32,
    ]
}

#[inline]
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn chroma(c: Rgb) -> f32 {
    let high = c[0].max(c[1]).max(c[2]);
    let low = c[0].min(c[1]).min(c[2]);
    if high <= 0.0 {
        0.0
    } else {
        (high - low) / high
    }
}

#[inline]
fn luma(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    if (edge1 - edge0).abs() <= 1e-6 {
        return if value >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

#[inline]
fn hash(x: i32, y: i32) -> f32 {
    let mut n = (x as u32)
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add((y as u32).wrapping_mul(0x85eb_ca77));
    n ^= n >> 15;
    n = n.wrapping_mul(0x2c1b_3c6d);
    n ^= n >> 12;
    n = n.wrapping_mul(0x297a_2d39);
    n ^= n >> 15;
    (n & 0x00ff_ffff) as f32 / 16_777_215.0
}

#[inline]
fn load(pixel: u32) -> Premul {
    [
        ((pixel >> 16) & 255) as f32,
        ((pixel >> 8) & 255) as f32,
        (pixel & 255) as f32,
        (pixel >> 24) as f32 / 255.0,
    ]
}

#[inline]
fn store(pixel: Premul) -> u32 {
    let a = pixel[3].clamp(0.0, 1.0);
    let byte = (a * 255.0 + 0.5) as u32;
    let ceiling = byte as f32;
    let r = pixel[0].clamp(0.0, ceiling).round() as u32;
    let g = pixel[1].clamp(0.0, ceiling).round() as u32;
    let b = pixel[2].clamp(0.0, ceiling).round() as u32;
    (byte.min(255) << 24) | (r << 16) | (g << 8) | b
}

#[inline]
fn over(dst: &mut Premul, color: Rgb, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    dst[0] = color[0] * a + dst[0] * inv;
    dst[1] = color[1] * a + dst[1] * inv;
    dst[2] = color[2] * a + dst[2] * inv;
    dst[3] = a + dst[3] * inv;
}

#[inline]
fn over_premul(dst: &mut Premul, src: Rgb, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    dst[0] = src[0] + dst[0] * inv;
    dst[1] = src[1] + dst[1] * inv;
    dst[2] = src[2] + dst[2] * inv;
    dst[3] = a + dst[3] * inv;
}

#[inline]
fn rounded_depth(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let qx = (x - w * 0.5).abs() - (w * 0.5 - r);
    let qy = (y - h * 0.5).abs() - (h * 0.5 - r);
    -(length(qx.max(0.0), qy.max(0.0)) + qx.max(qy).min(0.0) - r)
}

#[inline]
fn rounded_normal(x: f32, y: f32, w: f32, h: f32, radius: f32) -> (f32, f32) {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let cx = x - w * 0.5;
    let cy = y - h * 0.5;
    let qx = cx.abs() - (w * 0.5 - r);
    let cy_abs = cy.abs();
    let qy = cy_abs - (h * 0.5 - r);
    let sx = if cx < 0.0 { -1.0 } else { 1.0 };
    let sy = if cy < 0.0 { -1.0 } else { 1.0 };
    if qx > 0.0 && qy > 0.0 {
        let len = length(qx, qy).max(1e-5);
        (sx * qx / len, sy * qy / len)
    } else if qx > qy {
        (sx, 0.0)
    } else {
        (0.0, sy)
    }
}

#[inline]
fn lit(normal: (f32, f32)) -> f32 {
    (0.5 - 0.35 * (normal.0 + normal.1)).clamp(0.0, 1.0)
}

#[inline]
fn stroke(x: f32, y: f32, a: (f32, f32), b: (f32, f32), width: f32) -> f32 {
    let (px, py) = (x - a.0, y - a.1);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let denom = dx * dx + dy * dy;
    if denom <= 1e-6 {
        return (width * 0.5 + 0.5 - length(px, py)).clamp(0.0, 1.0);
    }
    let t = ((px * dx + py * dy) / denom).clamp(0.0, 1.0);
    (width * 0.5 + 0.5 - length(px - dx * t, py - dy * t)).clamp(0.0, 1.0)
}

#[inline]
fn triangle(x: f32, y: f32, base: f32, tip: f32, half_height: f32) -> f32 {
    let slope = half_height / (tip - base);
    (x - base).min((tip - x) * slope - y.abs()) + 0.5
}

#[inline]
fn pause_glyph(x: f32, y: f32, r: f32) -> f32 {
    stroke(
        x.abs(),
        y,
        (0.36 * r, -0.62 * r),
        (0.36 * r, 0.62 * r),
        (0.30 * r).max(2.0),
    )
}

fn cover_tones(pixels: &[u8]) -> Option<(Rgb, Rgb)> {
    if pixels.len() != EDGE * EDGE * 4 {
        return None;
    }
    let mut top = [0.0f32; 4];
    let mut bottom = [0.0f32; 4];
    for j in (2..EDGE).step_by(4) {
        for i in (2..EDGE).step_by(4) {
            let offset = (j * EDGE + i) * 4;
            let [b, g, r, a] = pixels[offset..offset + 4].try_into().ok()?;
            if a < 96 {
                continue;
            }
            let af = f32::from(a) / 255.0;
            let red = (f32::from(r) / af).min(255.0);
            let green = (f32::from(g) / af).min(255.0);
            let blue = (f32::from(b) / af).min(255.0);
            let tone = [red, green, blue];
            let high = red.max(green).max(blue);
            let low = red.min(green).min(blue);
            let weight = 0.08 + (high - low) / 255.0 * 0.75 + chroma(tone) * 0.25;
            let bucket = if i + j < EDGE { &mut top } else { &mut bottom };
            bucket[0] += weight;
            bucket[1] += red * weight;
            bucket[2] += green * weight;
            bucket[3] += blue * weight;
        }
    }
    let tone = |sum: [f32; 4]| -> Option<Rgb> {
        (sum[0] > 0.05).then(|| [sum[1] / sum[0], sum[2] / sum[0], sum[3] / sum[0]])
    };
    match (tone(top), tone(bottom)) {
        (Some(a), Some(b)) => Some((a, b)),
        (Some(a), None) | (None, Some(a)) => Some((a, a)),
        _ => None,
    }
}

fn contrasting_accent_ink(theme: &LiquidTheme, skin: &Skin) -> Color {
    if skin.on_accent.contrast(theme.accent) >= 4.5 {
        return skin.on_accent;
    }
    let candidates = [theme.base_surface, Color(0x08090b), Color(0xffffff)];
    candidates
        .into_iter()
        .max_by(|a, b| {
            a.contrast(theme.accent)
                .partial_cmp(&b.contrast(theme.accent))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(Color(0x08090b))
}

fn wallpaper_pixel(backdrop: WallpaperBackdrop, col: usize, row: usize, w: usize, h: usize) -> Rgb {
    let u = (col as f32 + 0.5) / w.max(1) as f32;
    let v = (row as f32 + 0.5) / h.max(1) as f32;
    let dither = (hash(col as i32, row as i32) - 0.5) * 1.2;
    let base = match backdrop {
        WallpaperBackdrop::Transparent => [0.0, 0.0, 0.0],
        WallpaperBackdrop::DarkDesktop => {
            let grad = mix([20.0, 24.0, 32.0], [32.0, 39.0, 52.0], 0.55 * u + 0.45 * v);
            let glow = (-((u - 0.35).powi(2) / 0.18 + (v - 0.25).powi(2) / 0.22)).exp() * 0.16;
            mix(grad, [56.0, 74.0, 102.0], glow)
        }
        WallpaperBackdrop::LightDesktop => {
            let grad = mix(
                [234.0, 238.0, 244.0],
                [210.0, 219.0, 230.0],
                0.4 * u + 0.6 * v,
            );
            let glow = (-((u - 0.65).powi(2) / 0.22 + (v - 0.20).powi(2) / 0.20)).exp() * 0.18;
            mix(grad, [246.0, 249.0, 253.0], glow)
        }
    };
    [
        (base[0] + dither).clamp(0.0, 255.0),
        (base[1] + dither).clamp(0.0, 255.0),
        (base[2] + dither).clamp(0.0, 255.0),
    ]
}

#[derive(Clone, Copy)]
struct GlassPassParams {
    base_rgb: Rgb,
    sec_rgb: Rgb,
    accent_rgb: Rgb,
    highlight_rgb: Rgb,
    shadow_rgb: Rgb,
    primary_text_rgb: Rgb,
    light_surface: bool,
    ambient: Ambient,
    cursor_drive: f32,
    inv_sigma2: f32,
    tint_scale: f32,
    glass_opacity: f32,
    hover_lift: f32,
    drop_amt: f32,
    flash_amt: f32,
    hi_gain: f32,
    edge_highlight: f32,
    reflection_strength: f32,
    shadow_strength: f32,
    pointer_x: f32,
    pointer_y: f32,
    opaque_fallback: bool,
}

#[derive(Clone, Copy)]
struct RowGlassValues {
    base_v: Rgb,
    top_glaze_v: f32,
    av_row: f32,
    bv_row: f32,
    lower_depth_v: f32,
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn shade_glass_interior_color(
    p: &GlassPassParams,
    row_v: &RowGlassValues,
    lobe_a: f32,
    lobe_b: f32,
    top_spot: f32,
    split_a: f32,
    split_b: f32,
    refract_boost: f32,
    x_dip: f32,
    y_dip: f32,
    col: usize,
    row: usize,
) -> (Rgb, f32) {
    let mut color = mix(
        row_v.base_v,
        p.ambient.primary,
        (lobe_a * p.ambient.primary_gain * split_a * refract_boost * p.tint_scale).clamp(0.0, 0.32),
    );
    color = mix(
        color,
        p.ambient.secondary,
        (lobe_b * p.ambient.secondary_gain * split_b * refract_boost * p.tint_scale)
            .clamp(0.0, 0.24),
    );

    let top_glaze = row_v.top_glaze_v * (0.022 + 0.055 * top_spot);
    color = mix(color, p.highlight_rgb, top_glaze.clamp(0.0, 0.16));
    color = mix(color, p.shadow_rgb, row_v.lower_depth_v);

    let mut rim_spot = 0.0f32;
    if p.cursor_drive > 0.002 {
        let dx = x_dip - p.pointer_x;
        let dy = y_dip - p.pointer_y;
        let d2 = dx * dx + dy * dy;
        if d2 < 9216.0 {
            let spot = (-d2 / (34.0 * 34.0)).exp();
            rim_spot = (-d2 / (48.0 * 48.0)).exp();
            let spec_color = mix(p.highlight_rgb, p.accent_rgb, 0.14);
            let spec_alpha = spot * 0.15 * p.cursor_drive * p.reflection_strength.max(0.35);
            color = mix(color, spec_color, spec_alpha.clamp(0.0, 0.28));
        }
    }
    let _ = (col, row);
    (color, rim_spot)
}

#[inline]
fn finish_glass_color(
    mut color: Rgb,
    p: &GlassPassParams,
    rim: f32,
    col: usize,
    row: usize,
) -> Rgb {
    if p.drop_amt > 0.002 {
        color = mix(
            color,
            p.accent_rgb,
            (p.drop_amt * (0.05 + rim * 0.30)).clamp(0.0, 0.38),
        );
    }
    if p.flash_amt > 0.002 {
        color = mix(
            color,
            p.accent_rgb,
            (p.flash_amt * (0.12 + rim * 0.34)).clamp(0.0, 0.46),
        );
    }
    let grain = (hash(col as i32, row as i32) - 0.5) * 1.5;
    [
        (color[0] + grain).clamp(0.0, 255.0),
        (color[1] + grain).clamp(0.0, 255.0),
        (color[2] + grain).clamp(0.0, 255.0),
    ]
}

#[allow(clippy::too_many_arguments)]
fn render_backdrop_and_glass(
    pixels: &mut [u32],
    glass_cov: &mut [f32],
    canvas: CanvasFrame,
    snap: &MotionSnapshot,
    shape: &SdfShape,
    pointer: PointerState,
    theme: &LiquidTheme,
    skin: &Skin,
    backdrop: WallpaperBackdrop,
) {
    let w = canvas.width_px as usize;
    let h = canvas.height_px as usize;
    if w == 0 || h == 0 {
        return;
    }

    if backdrop == WallpaperBackdrop::Transparent {
        pixels.fill(0);
        glass_cov.fill(0.0);
        if !snap.visible {
            return;
        }
    }

    // Anchor artwork illumination to the player as the timer moves independently.
    let bbox = snap.primary.rect;
    let eval_bbox = shape.bounding_dip(2.0);
    let shadow_bbox = shape.bounding_dip(18.0);

    let prev_amb = Ambient::from_artwork(snap.previous_artwork.as_ref(), theme);
    let curr_amb = Ambient::from_artwork(snap.current_artwork.as_ref(), theme);
    let ambient = Ambient::between(prev_amb, curr_amb, snap.ambient_weight);

    let base_rgb = channels(theme.base_surface);
    let sec_rgb = channels(theme.secondary_surface);
    let accent_rgb = channels(theme.accent);
    let highlight_rgb = channels(theme.highlight);
    let shadow_rgb = channels(theme.shadow);
    let primary_text_rgb = channels(theme.primary_text);
    let light_surface = luma(base_rgb) > 140.0;

    let cursor_drive = snap
        .proximity_glow
        .max(pointer.proximity)
        .max(if pointer.inside_canvas { 0.45 } else { 0.0 })
        * skin.interaction.proximity_response.clamp(0.0, 1.0);
    let sigma = 0.34 + 0.12 * snap.blur_approx.clamp(0.0, 1.0);
    let inv_sigma2 = 1.0 / (sigma * sigma);

    let params = GlassPassParams {
        base_rgb,
        sec_rgb,
        accent_rgb,
        highlight_rgb,
        shadow_rgb,
        primary_text_rgb,
        light_surface,
        ambient,
        cursor_drive,
        inv_sigma2,
        tint_scale: theme.tint_strength.clamp(0.0, 1.0),
        glass_opacity: theme.opacity.clamp(0.55, 1.0),
        hover_lift: snap.hover_ack.clamp(0.0, 1.0),
        drop_amt: snap.drop_receptive.clamp(0.0, 1.0),
        flash_amt: snap.completion_flash.clamp(0.0, 1.0),
        hi_gain: 0.85 + 0.15 * snap.highlight_intensity.clamp(0.0, 1.0),
        edge_highlight: theme.edge_highlight,
        reflection_strength: theme.reflection_strength,
        shadow_strength: theme.shadow_strength,
        pointer_x: pointer.scene_pos[0],
        pointer_y: pointer.scene_pos[1],
        opaque_fallback: theme.opaque_fallback,
    };

    let (row_start, row_end, col_start, col_end) = if backdrop == WallpaperBackdrop::Transparent {
        let rs = (dip_to_px(eval_bbox.y - canvas.origin_dip[1], canvas.dpi).floor() as i32 - 1)
            .clamp(0, h as i32) as usize;
        let re = (dip_to_px(eval_bbox.bottom() - canvas.origin_dip[1], canvas.dpi).ceil() as i32
            + 1)
        .clamp(0, h as i32) as usize;
        let cs = (dip_to_px(eval_bbox.x - canvas.origin_dip[0], canvas.dpi).floor() as i32 - 1)
            .clamp(0, w as i32) as usize;
        let ce = (dip_to_px(eval_bbox.right() - canvas.origin_dip[0], canvas.dpi).ceil() as i32 + 1)
            .clamp(0, w as i32) as usize;
        if rs >= re || cs >= ce {
            return;
        }
        (rs, re, cs, ce)
    } else {
        (0, h, 0, w)
    };

    let inv_bw = 1.0 / bbox.w.max(1.0);
    let inv_bh = 1.0 / bbox.h.max(1.0);
    let px_step_dip = 96.0 / (canvas.dpi.max(1) as f32);
    let x_dip_first = canvas.origin_dip[0] + px_to_dip(col_start as f32 + 0.5, canvas.dpi);
    let rim_target = if params.light_surface {
        params.primary_text_rgb
    } else {
        params.highlight_rgb
    };
    let solid_opaque_px = store([
        params.base_rgb[0],
        params.base_rgb[1],
        params.base_rgb[2],
        1.0,
    ]);

    GLASS_LUTS.with_borrow_mut(|luts| {
        let cols_len = col_end - col_start;
        luts.spot.clear();
        luts.au.clear();
        luts.bu.clear();
        luts.spot.reserve(cols_len);
        luts.au.reserve(cols_len);
        luts.bu.reserve(cols_len);
        if !params.opaque_fallback {
            for local in 0..cols_len {
                let x_dip = x_dip_first + (local as f32) * px_step_dip;
                let u = ((x_dip - bbox.x) * inv_bw).clamp(0.0, 1.0);
                luts.spot.push((-((u - 0.24) * (u - 0.24) / 0.08)).exp());
                luts.au
                    .push((-((u - 0.14) * (u - 0.14) * params.inv_sigma2)).exp());
                luts.bu
                    .push((-((u - 0.86) * (u - 0.86) * params.inv_sigma2)).exp());
            }
        }

        let inv_step = 1.0 / px_step_dip;
        for row in row_start..row_end {
            let y_dip = canvas.origin_dip[1] + px_to_dip(row as f32 + 0.5, canvas.dpi);
            let row_off = row * w;
            let in_eval_y = snap.visible && y_dip >= eval_bbox.y && y_dip <= eval_bbox.bottom();
            let in_shadow_y = backdrop != WallpaperBackdrop::Transparent
                && snap.visible
                && y_dip >= shadow_bbox.y
                && y_dip <= shadow_bbox.bottom();

            let v = ((y_dip - bbox.y) * inv_bh).clamp(0.0, 1.0);
            let row_v = RowGlassValues {
                base_v: mix(
                    params.base_rgb,
                    params.sec_rgb,
                    (0.24 * (1.0 - v).powi(2) + 0.10 * params.hover_lift).clamp(0.0, 0.45),
                ),
                top_glaze_v: (-7.5 * v).exp() * params.reflection_strength,
                av_row: (-((v - 0.40) * (v - 0.40) / 0.55)).exp(),
                bv_row: (-((v - 0.66) * (v - 0.66) / 0.55)).exp(),
                lower_depth_v: (smoothstep(0.68, 1.0, v) * 0.10 * params.shadow_strength)
                    .clamp(0.0, 0.42),
            };

            let (fast_c0, fast_c1) = if backdrop == WallpaperBackdrop::Transparent && in_eval_y {
                let min_d = if params.opaque_fallback { 1.5 } else { 5.25 };
                if let Some((sx0, sx1)) = shape.single_interior_span_x(y_dip, min_d) {
                    let c0 = (((sx0 - x_dip_first) * inv_step).ceil() as i32 + col_start as i32)
                        .clamp(col_start as i32, col_end as i32)
                        as usize;
                    let c1 =
                        (((sx1 - x_dip_first) * inv_step).floor() as i32 + 1 + col_start as i32)
                            .clamp(c0 as i32, col_end as i32) as usize;
                    (c0, c1)
                } else {
                    (col_end, col_end)
                }
            } else {
                (col_end, col_end)
            };

            for col in col_start..col_end {
                if col >= fast_c0 && col < fast_c1 {
                    let idx = row_off + col;
                    glass_cov[idx] = 1.0;
                    if params.opaque_fallback {
                        pixels[idx] = solid_opaque_px;
                    } else {
                        let local = col - col_start;
                        let x_dip = x_dip_first + (local as f32) * px_step_dip;
                        let (base_color, _) = shade_glass_interior_color(
                            &params,
                            &row_v,
                            luts.au[local] * row_v.av_row,
                            luts.bu[local] * row_v.bv_row,
                            luts.spot[local],
                            1.0,
                            0.55,
                            1.0,
                            x_dip,
                            y_dip,
                            col,
                            row,
                        );
                        let color = finish_glass_color(base_color, &params, 0.0, col, row);
                        let ga = params.glass_opacity;
                        pixels[idx] = store([color[0] * ga, color[1] * ga, color[2] * ga, ga]);
                    }
                    continue;
                }

                let idx = row_off + col;
                let local = col - col_start;
                let x_dip = x_dip_first + (local as f32) * px_step_dip;

                let mut dst: Premul = match backdrop {
                    WallpaperBackdrop::Transparent => [0.0; 4],
                    WallpaperBackdrop::DarkDesktop | WallpaperBackdrop::LightDesktop => {
                        let wp = wallpaper_pixel(backdrop, col, row, w, h);
                        let mut p = [wp[0], wp[1], wp[2], 1.0];
                        if in_shadow_y && x_dip >= shadow_bbox.x && x_dip <= shadow_bbox.right() {
                            let s_amb = shape.eval(x_dip, y_dip - 3.2);
                            let s_contact = shape.eval(x_dip, y_dip - 1.0);
                            let amb_alpha = (-s_amb.distance.max(0.0) / 7.0).exp()
                                * params.shadow_strength
                                * if backdrop == WallpaperBackdrop::DarkDesktop {
                                    0.44
                                } else {
                                    0.25
                                };
                            let contact_alpha = (-s_contact.distance.max(0.0) / 2.2).exp()
                                * params.shadow_strength
                                * if backdrop == WallpaperBackdrop::DarkDesktop {
                                    0.28
                                } else {
                                    0.16
                                };
                            over(
                                &mut p,
                                params.shadow_rgb,
                                (amb_alpha + contact_alpha).clamp(0.0, 0.72),
                            );
                        }
                        p
                    }
                };

                if !in_eval_y || x_dip < eval_bbox.x || x_dip > eval_bbox.right() {
                    glass_cov[idx] = 0.0;
                    pixels[idx] = if backdrop == WallpaperBackdrop::Transparent {
                        0
                    } else {
                        store(dst)
                    };
                    continue;
                }

                let sample = shape.eval(x_dip, y_dip);
                let dist_px = dip_to_px(sample.distance, canvas.dpi);
                let cov = (0.5 - dist_px).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    glass_cov[idx] = 0.0;
                    pixels[idx] = if backdrop == WallpaperBackdrop::Transparent {
                        0
                    } else {
                        store(dst)
                    };
                    continue;
                }

                glass_cov[idx] = cov;
                let depth_dip = (-sample.distance).max(0.0);

                if params.opaque_fallback {
                    let mut color = params.base_rgb;
                    if depth_dip < 1.25 {
                        let rim = 1.0 - smoothstep(0.0, 1.25, depth_dip);
                        let border_rgb = if params.drop_amt > 0.05 || params.flash_amt > 0.05 {
                            params.accent_rgb
                        } else {
                            params.primary_text_rgb
                        };
                        let strength = 0.24 + 0.45 * params.drop_amt.max(params.flash_amt);
                        color = mix(color, border_rgb, rim * strength);
                    }
                    over(&mut dst, color, cov);
                    pixels[idx] = store(dst);
                    continue;
                }

                let nx = sample.normal[0];
                let ny = sample.normal[1];
                let rim_refract = 1.0 - smoothstep(0.0, 5.0, depth_dip);
                let (lobe_a, lobe_b, refract_boost) = if rim_refract > 1e-4 {
                    let u_r = ((x_dip - nx * rim_refract * 4.5 - bbox.x) * inv_bw).clamp(0.0, 1.0);
                    let v_r = ((y_dip - ny * rim_refract * 4.5 - bbox.y) * inv_bh).clamp(0.0, 1.0);
                    let la = (-((u_r - 0.14).powi(2) * params.inv_sigma2
                        + (v_r - 0.40).powi(2) / 0.55))
                        .exp();
                    let lb = (-((u_r - 0.86).powi(2) * params.inv_sigma2
                        + (v_r - 0.66).powi(2) / 0.55))
                        .exp();
                    (la, lb, 1.0 + rim_refract * 0.34)
                } else {
                    (
                        luts.au[local] * row_v.av_row,
                        luts.bu[local] * row_v.bv_row,
                        1.0,
                    )
                };

                let split_a = 0.55 + 0.45 * sample.primary_weight;
                let split_b = 0.55 + 0.45 * sample.secondary_weight;
                let (mut color, rim_spot) = shade_glass_interior_color(
                    &params,
                    &row_v,
                    lobe_a,
                    lobe_b,
                    luts.spot[local],
                    split_a,
                    split_b,
                    refract_boost,
                    x_dip,
                    y_dip,
                    col,
                    row,
                );

                let key_lit = (0.5 - 0.38 * (nx + ny)).clamp(0.0, 1.0);
                if depth_dip < 5.2 {
                    let inner_shadow = (1.0 - smoothstep(0.0, 5.2, depth_dip))
                        * (1.0 - key_lit)
                        * 0.24
                        * params.shadow_strength;
                    color = mix(color, params.shadow_rgb, inner_shadow.clamp(0.0, 0.42));
                }
                // A shallow internal return opposite the key follows the SDF normal.
                // Its footprint stays inside the analytical edge band.
                if depth_dip < 4.0 {
                    let band = (1.0 - ((depth_dip - 2.1) * 0.58).abs()).max(0.0);
                    let bounce = (0.32 * nx + 0.68 * ny).max(0.0);
                    let tint = mix(params.ambient.secondary, rim_target, 0.32);
                    color = mix(
                        color,
                        tint,
                        band * band * bounce * 0.17 * params.reflection_strength,
                    );
                }
                let rim = 1.0 - smoothstep(0.0, 1.35, depth_dip);
                if rim > 0.0 {
                    let rim_strength = rim
                        * ((0.065 + 0.27 * key_lit) * params.edge_highlight * params.hi_gain
                            + rim_spot
                                * 0.24
                                * params.cursor_drive
                                * params.edge_highlight.max(0.35));
                    color = mix(color, rim_target, rim_strength.clamp(0.0, 0.52));
                }

                color = finish_glass_color(color, &params, rim, col, row);
                over(&mut dst, color, params.glass_opacity * cov);
                pixels[idx] = store(dst);
            }
        }
    });
}

struct FrameTarget<'a> {
    pixels: &'a mut [u32],
    glass_cov: &'a [f32],
    width: usize,
    height: usize,
    dpi: i32,
    dip: f32,
    origin_dip: [f32; 2],
}

impl FrameTarget<'_> {
    #[inline]
    fn to_px_x(&self, x_dip: f32) -> f32 {
        dip_to_px(x_dip - self.origin_dip[0], self.dpi)
    }

    #[inline]
    fn to_px_y(&self, y_dip: f32) -> f32 {
        dip_to_px(y_dip - self.origin_dip[1], self.dpi)
    }

    #[inline]
    fn px_rect_f(&self, r: FRect) -> (f32, f32, f32, f32) {
        (
            self.to_px_x(r.x),
            self.to_px_y(r.y),
            dip_to_px(r.w, self.dpi),
            dip_to_px(r.h, self.dpi),
        )
    }

    fn shade_rect(
        &mut self,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
        pad_px: i32,
        sample: impl Fn(f32, f32, Premul) -> Premul,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let start_col = (x0.floor() as i32 - pad_px).clamp(0, self.width as i32);
        let end_col = ((x0 + w).ceil() as i32 + pad_px).clamp(0, self.width as i32);
        let start_row = (y0.floor() as i32 - pad_px).clamp(0, self.height as i32);
        let end_row = ((y0 + h).ceil() as i32 + pad_px).clamp(0, self.height as i32);
        for row in start_row..end_row {
            let py = row as f32 + 0.5 - y0;
            let line = row as usize * self.width;
            for col in start_col..end_col {
                let idx = line + col as usize;
                let mask = self.glass_cov[idx];
                if mask <= 0.0 {
                    continue;
                }
                let px = col as f32 + 0.5 - x0;
                let dst = load(self.pixels[idx]);
                let out = sample(px, py, dst);
                if mask >= 1.0 {
                    self.pixels[idx] = store(out);
                } else {
                    let blended = [
                        dst[0] + (out[0] - dst[0]) * mask,
                        dst[1] + (out[1] - dst[1]) * mask,
                        dst[2] + (out[2] - dst[2]) * mask,
                        dst[3] + (out[3] - dst[3]) * mask,
                    ];
                    self.pixels[idx] = store(blended);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn composite_mask(
        &mut self,
        mask: &[u8],
        mask_w: usize,
        mask_h: usize,
        left: i32,
        top: i32,
        color: Color,
        opacity: f32,
        shadow: f32,
    ) {
        if opacity <= 0.0 || mask_w == 0 || mask_h == 0 || mask.len() < mask_w * mask_h {
            return;
        }
        let ink = channels(color);
        let offset = ((self.dip * 0.8).round() as i32).max(1);
        let start_col = left.clamp(0, self.width as i32);
        let end_col = (left + mask_w as i32).clamp(0, self.width as i32);
        let start_row = top.clamp(0, self.height as i32);
        let end_row = (top + mask_h as i32).clamp(0, self.height as i32);
        for row in start_row..end_row {
            let mr = (row - top) as usize;
            let mask_row = mr * mask_w;
            let above_row =
                (shadow > 0.0 && mr >= offset as usize).then(|| (mr - offset as usize) * mask_w);
            let line = row as usize * self.width;
            for col in start_col..end_col {
                let idx = line + col as usize;
                let clip = self.glass_cov[idx];
                if clip <= 0.0 {
                    continue;
                }
                let mc = (col - left) as usize;
                let a = mask[mask_row + mc];
                let a_above = above_row.map_or(0, |r| mask[r + mc]);
                if a == 0 && a_above == 0 {
                    continue;
                }
                let alpha = opacity * clip;
                let cov = a as f32 * (1.0 / 255.0) * alpha;
                let cast = a_above as f32 * (1.0 / 255.0) * shadow * alpha;
                let mut d = load(self.pixels[idx]);
                over(&mut d, [0.0, 0.0, 0.0], cast);
                over(&mut d, ink, cov);
                self.pixels[idx] = store(d);
            }
        }
    }
}

fn scaled_rect(b: FRect, scale: f32, press_compression: f32) -> FRect {
    let s = (scale * (1.0 - 0.07 * press_compression.clamp(0.0, 1.0))).max(0.01);
    let w = b.w * s;
    let h = b.h * s;
    FRect::new(b.cx() - w * 0.5, b.cy() - h * 0.5, w, h)
}

fn draw_focus_ring(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    corner_radius_px: f32,
    theme: &LiquidTheme,
    opacity: f32,
) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    let dip = target.dip;
    let gap = (2.2 * dip).max(2.0);
    let ring_w = (1.45 * dip).max(1.4);
    let pad = (gap + ring_w + 2.5 * dip).ceil() as i32;
    let rw = w + gap * 2.0;
    let rh = h + gap * 2.0;
    let ring_r = (corner_radius_px + gap).min(rw.min(rh) * 0.5);
    let ring_ink = mix(channels(theme.primary_text), channels(theme.accent), 0.55);
    let accent = channels(theme.accent);
    target.shade_rect(x0, y0, w, h, pad, |px, py, mut dst| {
        let depth = rounded_depth(px + gap, py + gap, rw, rh, ring_r);
        let band =
            smoothstep(-0.5, 0.5, depth) * (1.0 - smoothstep(ring_w - 0.5, ring_w + 0.5, depth));
        if band > 0.0 {
            over(&mut dst, ring_ink, band * 0.94 * opacity);
        }
        if !theme.opaque_fallback && depth < 0.5 {
            let halo = ((depth - 0.5) / (2.0 * dip)).exp()
                * smoothstep(-(pad as f32), 0.0, depth)
                * 0.25
                * opacity;
            over(&mut dst, accent, halo);
        }
        dst
    });
}

#[allow(clippy::too_many_arguments)]
fn sample_artwork(
    artwork: &Artwork,
    u: f32,
    v: f32,
    px: f32,
    py: f32,
    w: f32,
    h: f32,
    dip: f32,
    theme: &LiquidTheme,
) -> Premul {
    let accent = channels(theme.accent);
    let highlight = channels(theme.highlight);
    let bg = channels(theme.base_surface);
    match artwork {
        Artwork::Cover(pixels) if pixels.len() == EDGE * EDGE * 4 => {
            let at = |p: f32| (p * EDGE as f32 - 0.5).clamp(0.0, (EDGE - 1) as f32);
            let (sx, sy) = (at(u), at(v));
            let (iu, iv) = (sx as usize, sy as usize);
            let sample_px = |i: usize, j: usize| -> Premul {
                let off = (j.min(EDGE - 1) * EDGE + i.min(EDGE - 1)) * 4;
                let [b, g, r, a] = [
                    pixels[off],
                    pixels[off + 1],
                    pixels[off + 2],
                    pixels[off + 3],
                ];
                [
                    f32::from(r),
                    f32::from(g),
                    f32::from(b),
                    f32::from(a) / 255.0,
                ]
            };
            let line = |row: usize| -> Premul {
                let (p, q) = (sample_px(iu, row), sample_px(iu + 1, row));
                let t = sx.fract();
                [
                    p[0] + (q[0] - p[0]) * t,
                    p[1] + (q[1] - p[1]) * t,
                    p[2] + (q[2] - p[2]) * t,
                    p[3] + (q[3] - p[3]) * t,
                ]
            };
            let (top, bottom) = (line(iv), line(iv + 1));
            let ty = sy.fract();
            let mut g: Premul = [0.0; 4];
            over_premul(
                &mut g,
                [
                    top[0] + (bottom[0] - top[0]) * ty,
                    top[1] + (bottom[1] - top[1]) * ty,
                    top[2] + (bottom[2] - top[2]) * ty,
                ],
                top[3] + (bottom[3] - top[3]) * ty,
            );
            let radius = w.min(h) * 0.29;
            let depth = rounded_depth(px, py, w, h, radius);
            let normal = rounded_normal(px, py, w, h, radius);
            let key_lit = lit(normal);
            let sheen = (-((u - 0.28) / 0.36).powi(2) - ((v - 0.12) / 0.25).powi(2)).exp() * 0.16
                + (1.0 - smoothstep(0.0, 0.42, v)) * 0.04;
            over(&mut g, highlight, sheen);
            over(&mut g, [0.0, 0.0, 0.0], smoothstep(0.64, 1.0, v) * 0.15);
            over(
                &mut g,
                [0.0, 0.0, 0.0],
                (1.0 - smoothstep(0.0, 3.8 * dip, depth)) * (1.0 - key_lit) * 0.24,
            );
            let rim_key = (1.0 - smoothstep(0.0, 1.5 * dip, depth)).max(0.0).powf(1.3);
            over(
                &mut g,
                mix([0.0, 0.0, 0.0], highlight, 0.35 + 0.65 * key_lit),
                rim_key * (0.18 + 0.50 * key_lit),
            );
            g
        }
        _ => {
            // Vinyl disc placeholder
            let cx = px - w * 0.5;
            let cy = py - h * 0.5;
            let radius = w.min(h) * 0.5;
            let dist = length(cx, cy);
            let depth = radius - dist;
            let nx = cx / radius.max(1.0);
            let ny = cy / radius.max(1.0);
            let key_lit = (0.5 - 0.35 * (nx + ny)).clamp(0.0, 1.0);
            let mut g: Premul = [0.0; 4];
            let reflection = (1.0 - (0.82 * cx + 0.57 * cy).abs() / radius.max(1.0) * 2.0).max(0.0);
            let groove = (dist * 2.8).cos() * 0.045;
            let body = mix(
                mix(bg, [0.0, 0.0, 0.0], 0.30),
                accent,
                (0.10 + reflection * reflection * 0.28 + groove).clamp(0.0, 1.0),
            );
            over(&mut g, body, 1.0);
            let counter = (1.0 - (-0.55 * cx + 0.83 * cy).abs() / radius.max(1.0) * 2.0).max(0.0);
            over(
                &mut g,
                mix(accent, highlight, 0.55),
                counter * counter * 0.11,
            );
            over(
                &mut g,
                mix(accent, highlight, 0.25),
                (1.0 - smoothstep(0.0, 2.0 * dip, depth)) * (0.28 + 0.36 * key_lit),
            );
            let label = (0.395 * radius - dist + 0.5).clamp(0.0, 1.0);
            over(&mut g, mix(accent, highlight, 0.10), label);
            over(&mut g, highlight, label * reflection * 0.20);
            let label_edge = 1.0 - smoothstep(0.5, 1.5 * dip, (dist - 0.395 * radius).abs());
            over(
                &mut g,
                mix(bg, [0.0, 0.0, 0.0], 0.3),
                label_edge.clamp(0.0, 1.0) * 0.28,
            );
            over(&mut g, bg, (0.105 * radius - dist + 0.5).clamp(0.0, 1.0));
            let spindle = 1.0 - smoothstep(0.4, 1.4 * dip, (dist - 0.105 * radius).abs());
            over(&mut g, accent, spindle.clamp(0.0, 1.0) * 0.55);
            let rim_key = (1.0 - smoothstep(0.0, 1.5 * dip, depth)).max(0.0).powf(1.3);
            over(
                &mut g,
                mix([0.0, 0.0, 0.0], highlight, 0.30 + 0.70 * key_lit),
                rim_key * (0.18 + 0.56 * key_lit),
            );
            g
        }
    }
}

fn draw_artwork(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    artwork: &Artwork,
    snap: &MotionSnapshot,
    theme: &LiquidTheme,
    opacity: f32,
) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    let side = w.min(h);
    if side <= 0.5 {
        return;
    }
    let dip = target.dip;
    let curr = snap.current_artwork.as_ref().unwrap_or(artwork);
    let prev = snap.previous_artwork.as_ref();
    let swap = snap.artwork_swap.clamp(0.0, 1.0);
    let crossfade = prev.filter(|_| swap < 1.0);
    let is_circle = matches!(curr, Artwork::Placeholder) && crossfade.is_none();
    let radius = if is_circle { side * 0.5 } else { side * 0.29 };

    target.shade_rect(x0, y0, w, h, 1, |px, py, mut dst| {
        let depth = if is_circle {
            side * 0.5 - length(px - w * 0.5, py - h * 0.5)
        } else {
            rounded_depth(px, py, w, h, radius)
        };
        let cov = (depth + 0.5).clamp(0.0, 1.0) * opacity;
        if cov <= 0.0 {
            return dst;
        }
        let u = (px / w).clamp(0.0, 1.0);
        let v = (py / h).clamp(0.0, 1.0);
        let c_px = sample_artwork(curr, u, v, px, py, w, h, dip, theme);
        let sampled = if let Some(p_art) = crossfade {
            let p_px = sample_artwork(p_art, u, v, px, py, w, h, dip, theme);
            [
                p_px[0] + (c_px[0] - p_px[0]) * swap,
                p_px[1] + (c_px[1] - p_px[1]) * swap,
                p_px[2] + (c_px[2] - p_px[2]) * swap,
                p_px[3] + (c_px[3] - p_px[3]) * swap,
            ]
        } else {
            c_px
        };
        over_premul(
            &mut dst,
            [sampled[0] * cov, sampled[1] * cov, sampled[2] * cov],
            sampled[3] * cov,
        );
        dst
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_control_chrome(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    emphasis: ControlEmphasis,
    hot: bool,
    pressed: bool,
    focused: bool,
    theme: &LiquidTheme,
    opacity: f32,
) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let radius = (h * 0.5).min(w * 0.5);
    if focused {
        draw_focus_ring(target, rect, radius, theme, opacity);
    }
    if emphasis == ControlEmphasis::Disabled {
        return;
    }
    if emphasis == ControlEmphasis::Borderless && !hot && !pressed {
        return;
    }

    let dip = target.dip;
    let accent = channels(theme.accent);
    let fg = channels(theme.primary_text);
    let sec = channels(theme.secondary_surface);
    let base_bg = channels(theme.base_surface);
    let hl = channels(theme.highlight);
    let lift: f32 = if pressed {
        -0.02
    } else if hot {
        0.08
    } else {
        0.0
    };

    target.shade_rect(x0, y0, w, h, 1, |px, py, mut dst| {
        let depth = rounded_depth(px, py, w, h, radius);
        let cov = (depth + 0.5).clamp(0.0, 1.0) * opacity;
        if cov <= 0.0 {
            return dst;
        }
        let top = 1.0 - (py / h).clamp(0.0, 1.0);
        match emphasis {
            ControlEmphasis::Borderless => {
                let alpha = if pressed { 0.05 } else { 0.09 } * cov;
                over(
                    &mut dst,
                    if theme.opaque_fallback { sec } else { hl },
                    alpha,
                );
            }
            ControlEmphasis::Subtle => {
                if theme.opaque_fallback {
                    let fill = if hot { mix(sec, hl, 0.08) } else { sec };
                    over(&mut dst, fill, cov);
                } else {
                    let fill_alpha = (0.055 + 0.035 * top + lift.max(0.0)).clamp(0.0, 0.25);
                    over(&mut dst, mix(sec, hl, 0.35), fill_alpha * cov);
                    if depth < 1.6 * dip {
                        let key = lit(rounded_normal(px, py, w, h, radius));
                        let rim = 1.0 - smoothstep(0.0, 1.3 * dip, depth);
                        over(&mut dst, hl, rim * (0.05 + 0.14 * key) * cov);
                    }
                }
            }
            ControlEmphasis::Prominent => {
                if theme.opaque_fallback {
                    let fill = mix(sec, fg, if hot { 0.18 } else { 0.10 });
                    over(&mut dst, fill, cov);
                } else {
                    let tone = mix(fg, accent, 0.28);
                    let fill_alpha = (0.12 + 0.07 * top + lift).clamp(0.02, 0.35);
                    over(&mut dst, tone, fill_alpha * cov);
                    if depth < 2.2 * dip {
                        let key = lit(rounded_normal(px, py, w, h, radius));
                        let rim = 1.0 - smoothstep(0.0, 1.3 * dip, depth);
                        over(&mut dst, hl, rim * (0.08 + 0.26 * key) * cov);
                    }
                }
            }
            ControlEmphasis::Accent => {
                let fill = if theme.opaque_fallback {
                    accent
                } else {
                    let edge_dark = if pressed { 0.12 } else { 0.06 };
                    let c = mix(accent, base_bg, edge_dark * (1.0 - top));
                    mix(c, hl, (0.05 * top * top + lift.max(0.0)).clamp(0.0, 0.24))
                };
                over(&mut dst, fill, cov);
                if !theme.opaque_fallback && depth < 2.0 * dip {
                    let key = lit(rounded_normal(px, py, w, h, radius));
                    let rim = 1.0 - smoothstep(0.0, 1.25 * dip, depth);
                    over(&mut dst, hl, rim * (0.08 + 0.22 * key) * cov);
                }
            }
            ControlEmphasis::Disabled => {}
        }
        dst
    });
}

fn draw_transport_glyph(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    command: Transport,
    color: Color,
    opacity: f32,
    shadow: bool,
) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    let side = w.min(h);
    if side <= 1.0 {
        return;
    }
    let glyph_side = (side * 0.48).min(20.0 * target.dip).max(8.0 * target.dip);
    let r = glyph_side * 0.5;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let ink = channels(color);
    let dip = target.dip;
    let glyph = |gx: f32, gy: f32| -> f32 {
        match command {
            Transport::Pause => pause_glyph(gx, gy, r),
            Transport::Play => triangle(gx, gy, -0.46 * r, 0.66 * r, 0.62 * r).clamp(0.0, 1.0),
            Transport::Next | Transport::Previous => {
                let x = if command == Transport::Next { gx } else { -gx };
                let arrow = triangle(x, gy, -0.64 * r, 0.30 * r, 0.58 * r).clamp(0.0, 1.0);
                let bar = stroke(
                    x,
                    gy,
                    (0.64 * r, -0.62 * r),
                    (0.64 * r, 0.62 * r),
                    (0.24 * r).max(1.8),
                );
                arrow.max(bar)
            }
        }
    };

    target.shade_rect(x0, y0, w, h, 1, |px, py, mut dst| {
        let gx = px - cx;
        let gy = py - cy;
        let fill = glyph(gx, gy);
        let cast = if shadow {
            glyph(gx, gy - 0.75 * dip) * 0.30
        } else {
            0.0
        };
        if cast <= 0.0 && fill <= 0.0 {
            return dst;
        }
        over(&mut dst, [0.0, 0.0, 0.0], cast * opacity);
        over(&mut dst, ink, fill * opacity);
        dst
    });
}

fn draw_symbol(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    symbol: Symbol,
    theme: &LiquidTheme,
    opacity: f32,
) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    let r = w.min(h) * 0.5;
    if r <= 0.5 {
        return;
    }
    let cx = w * 0.5;
    let cy = h * 0.5;
    let accent = channels(theme.accent);
    let ink = channels(theme.primary_text);
    let track = mix(channels(theme.base_surface), ink, 0.30);
    let dip = target.dip;
    let shadow_gain = if theme.opaque_fallback { 0.0 } else { 0.28 };

    target.shade_rect(x0, y0, w, h, 2, |px, py, mut dst| {
        let x = px - cx;
        let y = py - cy;
        match symbol {
            Symbol::Signal => {
                let bars = |bx: f32, by: f32| -> f32 {
                    let col = (bx / (r * 0.43)).round().clamp(-2.0, 2.0);
                    let bh = [0.14, 0.45, 0.76, 0.33, 0.08][(col as i32 + 2) as usize] * r;
                    let dx = bx - col * r * 0.43;
                    let bw = (0.14 * r).max(1.05);
                    (bw + 0.5 - length(dx, (by.abs() - bh).max(0.0))).clamp(0.0, 1.0)
                };
                over(
                    &mut dst,
                    [0.0, 0.0, 0.0],
                    bars(x, y - 0.65 * dip) * shadow_gain * opacity,
                );
                over(&mut dst, accent, bars(x, y) * opacity);
            }
            Symbol::Check => {
                let a = (-0.69 * r, 0.0);
                let b = (-0.2 * r, 0.48 * r);
                let c = (0.72 * r, -0.5 * r);
                let sw = (0.25 * r).max(1.9);
                let check = |cx_p: f32, cy_p: f32, extra: f32| -> f32 {
                    stroke(cx_p, cy_p, a, b, sw + extra).max(stroke(cx_p, cy_p, b, c, sw + extra))
                };
                if !theme.opaque_fallback {
                    over(&mut dst, accent, check(x, y, 2.6 * dip) * 0.18 * opacity);
                }
                over(
                    &mut dst,
                    [0.0, 0.0, 0.0],
                    check(x, y - 0.7 * dip, 0.0) * shadow_gain * opacity,
                );
                over(&mut dst, accent, check(x, y, 0.0) * opacity);
            }
            Symbol::Volume { muted, level } => {
                let body = |vx: f32, vy: f32| -> f32 {
                    let box_dist = ((vx + 0.42 * r).abs() - 0.18 * r).max(vy.abs() - 0.24 * r);
                    let cone_t = ((vx + 0.28 * r) / (0.36 * r)).clamp(0.0, 1.0);
                    let cone_h = 0.24 * r + cone_t * 0.34 * r;
                    let cone_x = (vx + 0.10 * r).abs() - 0.18 * r;
                    let cone_dist = cone_x.max(vy.abs() - cone_h);
                    let shape = (0.5 - box_dist.min(cone_dist)).clamp(0.0, 1.0);
                    if muted {
                        shape
                    } else {
                        let arc_dist = length(vx - 0.04 * r, vy);
                        let mut waves = 0.0f32;
                        if vx > 0.08 * r && level > 0 {
                            let w1 = (0.14 * r).max(1.15);
                            waves = waves.max(
                                (w1 * 0.5 + 0.5 - (arc_dist - 0.38 * r).abs()).clamp(0.0, 1.0),
                            );
                            if level >= 45 {
                                waves = waves.max(
                                    (w1 * 0.5 + 0.5 - (arc_dist - 0.65 * r).abs()).clamp(0.0, 1.0),
                                );
                            }
                        }
                        shape.max(waves)
                    }
                };
                over(
                    &mut dst,
                    [0.0, 0.0, 0.0],
                    body(x, y - 0.55 * dip) * shadow_gain * opacity,
                );
                over(&mut dst, ink, body(x, y) * opacity);
                if muted {
                    let slash = stroke(
                        x,
                        y,
                        (-0.55 * r, -0.55 * r),
                        (0.65 * r, 0.55 * r),
                        (0.16 * r).max(1.4),
                    );
                    over(&mut dst, accent, slash * opacity);
                }
            }
            Symbol::Brightness => {
                let disc = (0.34 * r + 0.5 - length(x, y)).clamp(0.0, 1.0);
                let rw = (0.13 * r).max(1.15);
                let r0 = 0.54 * r;
                let r1 = 0.80 * r;
                let diag = std::f32::consts::FRAC_1_SQRT_2;
                let rays = stroke(x, y, (0.0, -r1), (0.0, -r0), rw)
                    .max(stroke(x, y, (0.0, r0), (0.0, r1), rw))
                    .max(stroke(x, y, (-r1, 0.0), (-r0, 0.0), rw))
                    .max(stroke(x, y, (r0, 0.0), (r1, 0.0), rw))
                    .max(stroke(
                        x,
                        y,
                        (-r1 * diag, -r1 * diag),
                        (-r0 * diag, -r0 * diag),
                        rw,
                    ))
                    .max(stroke(
                        x,
                        y,
                        (r0 * diag, -r0 * diag),
                        (r1 * diag, -r1 * diag),
                        rw,
                    ))
                    .max(stroke(
                        x,
                        y,
                        (-r1 * diag, r1 * diag),
                        (-r0 * diag, r0 * diag),
                        rw,
                    ))
                    .max(stroke(
                        x,
                        y,
                        (r0 * diag, r0 * diag),
                        (r1 * diag, r1 * diag),
                        rw,
                    ));
                let shape = disc.max(rays);
                over(
                    &mut dst,
                    [0.0, 0.0, 0.0],
                    shape * (shadow_gain * 0.85) * opacity,
                );
                over(&mut dst, accent, shape * opacity);
            }
            Symbol::Power { charging } => {
                let pw = (0.16 * r).max(1.4);
                let bolt = stroke(x, y, (0.20 * r, -0.72 * r), (-0.28 * r, 0.04 * r), pw)
                    .max(stroke(
                        x,
                        y,
                        (-0.28 * r, 0.04 * r),
                        (0.28 * r, -0.04 * r),
                        pw,
                    ))
                    .max(stroke(
                        x,
                        y,
                        (0.28 * r, -0.04 * r),
                        (-0.20 * r, 0.72 * r),
                        pw,
                    ));
                over(&mut dst, [0.0, 0.0, 0.0], bolt * shadow_gain * opacity);
                over(
                    &mut dst,
                    if charging { accent } else { ink },
                    bolt * opacity,
                );
            }
            Symbol::Shelf => {
                let sw = (0.15 * r).max(1.3);
                let arrow = stroke(x, y, (0.0, -0.68 * r), (0.0, 0.18 * r), sw)
                    .max(stroke(x, y, (-0.30 * r, -0.10 * r), (0.0, 0.20 * r), sw))
                    .max(stroke(x, y, (0.30 * r, -0.10 * r), (0.0, 0.20 * r), sw));
                let tray = stroke(x, y, (-0.64 * r, 0.22 * r), (-0.64 * r, 0.56 * r), sw)
                    .max(stroke(
                        x,
                        y,
                        (-0.64 * r, 0.56 * r),
                        (0.64 * r, 0.56 * r),
                        sw,
                    ))
                    .max(stroke(x, y, (0.64 * r, 0.56 * r), (0.64 * r, 0.22 * r), sw));
                over(
                    &mut dst,
                    [0.0, 0.0, 0.0],
                    arrow.max(tray) * shadow_gain * opacity,
                );
                over(&mut dst, accent, arrow * opacity);
                over(&mut dst, ink, tray * opacity);
            }
            Symbol::PrivacyDot(rgb) => {
                let c = channels(Color(rgb));
                let dist = length(x, y);
                let core = (0.68 * r + 0.5 - dist).clamp(0.0, 1.0);
                let glow = ((r - dist) / r.max(1.0)).clamp(0.0, 1.0) * 0.32;
                over(&mut dst, c, glow * opacity);
                over(&mut dst, c, core * opacity);
            }
            Symbol::Wave(_) | Symbol::Pulse(_) => {
                let playing = !matches!(symbol, Symbol::Wave(false));
                let bars = |bx: f32, by: f32| -> f32 {
                    let idx = (bx / (r * 0.45) + 1.5).round().clamp(0.0, 3.0) as usize;
                    let col = idx as f32 - 1.5;
                    let bh = if let Symbol::Pulse(phase) = symbol {
                        [0.22, 0.40, 0.77, 0.58, 0.37, 0.67, 0.80, 0.47]
                            [(phase as usize + idx * 3) % 8]
                    } else if playing {
                        [0.35, 0.78, 0.52, 0.65][idx]
                    } else {
                        [0.22, 0.22, 0.22, 0.22][idx]
                    } * r;
                    let dx = bx - col * r * 0.45;
                    let bw = (0.14 * r).max(1.05);
                    (bw + 0.5 - length(dx, (by.abs() - bh).max(0.0))).clamp(0.0, 1.0)
                };
                over(
                    &mut dst,
                    if playing { accent } else { ink },
                    bars(x, y) * opacity,
                );
            }
            Symbol::Timer(timer) => {
                let dist = length(x, y);
                let ring_w = (0.17 * r).max(1.75);
                let band = |d: f32, outer: f32, thickness: f32| -> f32 {
                    let inner = outer - thickness;
                    (d - inner + 0.5)
                        .clamp(0.0, 1.0)
                        .min((outer - d + 0.5).clamp(0.0, 1.0))
                };
                let bloom_cov = band(dist, r + 1.0 * dip, ring_w + 2.0 * dip);
                let arc_cov = band(dist, r, ring_w);
                if bloom_cov > 0.0 || arc_cov > 0.0 {
                    let remaining = timer.map_or(1.0, |t| {
                        (t.seconds as f32 / t.total_seconds.max(1) as f32).clamp(0.0, 1.0)
                    });
                    let prog = if remaining >= 1.0 {
                        1.0
                    } else if remaining <= 0.0 {
                        0.0
                    } else {
                        // Signed distance to arc [0, end_angle] measured symmetrically from arc
                        // midpoint eliminates the 12-o'clock atan2 wrap seam completely.
                        let end_angle = TAU * remaining;
                        let half_span = 0.5 * end_angle;
                        let angle = x.atan2(-y).rem_euclid(TAU);
                        let delta = (angle - half_span + PI).rem_euclid(TAU) - PI;
                        let arc_sdf_px = (half_span - delta.abs()) * dist.max(1.0);
                        (arc_sdf_px + 0.5).clamp(0.0, 1.0)
                    };
                    if bloom_cov > 0.0 && !theme.opaque_fallback {
                        over(&mut dst, accent, bloom_cov * prog * 0.20 * opacity);
                    }
                    if arc_cov > 0.0 {
                        over(
                            &mut dst,
                            [0.0, 0.0, 0.0],
                            arc_cov * (1.0 - prog) * 0.24 * opacity,
                        );
                        over(&mut dst, track, arc_cov * 0.90 * opacity);
                        over(&mut dst, accent, arc_cov * prog * opacity);
                    }
                }
                let mark =
                    |mx: f32, my: f32| -> f32 {
                        if timer.is_some_and(|t| t.paused) {
                            pause_glyph(mx, my, r * 0.49)
                        } else {
                            let hw = (0.12 * r).max(1.35);
                            let hands = stroke(mx, my, (0.0, -0.48 * r), (0.0, 0.0), hw)
                                .max(stroke(mx, my, (0.0, 0.0), (0.32 * r, 0.17 * r), hw));
                            let hub = ((0.13 * r).max(1.15) + 0.5 - length(mx, my)).clamp(0.0, 1.0);
                            hands.max(hub)
                        }
                    };
                over(
                    &mut dst,
                    [0.0, 0.0, 0.0],
                    mark(x, y - 0.55 * dip) * shadow_gain * opacity,
                );
                over(&mut dst, ink, mark(x, y) * opacity);
            }
        }
        dst
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_slider(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    fill: u16,
    use_accent: bool,
    thumb: bool,
    focused: bool,
    theme: &LiquidTheme,
    opacity: f32,
) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    if w <= 1.0 || h <= 0.5 {
        return;
    }
    let dip = target.dip;
    let bar_h = h.min((5.5 * dip).max(4.0));
    let bar_y_off = (h - bar_h) * 0.5;
    let bar_r = bar_h * 0.5;
    if focused {
        draw_focus_ring(target, rect, (h * 0.5).max(bar_r), theme, opacity);
    }

    let accent = channels(theme.accent);
    let fg = channels(theme.primary_text);
    let base_bg = channels(theme.base_surface);
    let fill_color = if use_accent {
        accent
    } else {
        mix(fg, base_bg, 0.42)
    };
    let track_color = mix(fg, base_bg, 0.84);
    let frac = f32::from(fill.min(1000)) / 1000.0;
    let fill_x = w * frac;
    let thumb_r = (h * 0.46).max(3.6 * dip);
    let thumb_cx = fill_x.clamp(
        thumb_r.min(w * 0.5),
        (w - thumb_r).max(thumb_r.min(w * 0.5)),
    );
    let thumb_cy = h * 0.5;
    let pad = (thumb_r * 0.5 + 2.0 * dip).ceil() as i32;

    target.shade_rect(x0, y0, w, h, pad, |px, py, mut dst| {
        let depth = rounded_depth(px, py - bar_y_off, w, bar_h, bar_r);
        let track_cov = (depth + 0.5).clamp(0.0, 1.0) * opacity;
        if track_cov > 0.0 {
            over(&mut dst, track_color, track_cov * 0.68);
            let prog = (fill_x - px + 0.5).clamp(0.0, 1.0);
            if prog > 0.0 {
                over(&mut dst, fill_color, track_cov * prog);
            }
            if !theme.opaque_fallback {
                let rim = (1.0 - smoothstep(0.0, 1.0 * dip, depth)) * 0.12;
                over(&mut dst, fg, track_cov * rim);
            }
        }
        if thumb {
            let td = length(px - thumb_cx, py - thumb_cy);
            let tcov = (thumb_r + 0.5 - td).clamp(0.0, 1.0) * opacity;
            if tcov > 0.0 {
                if !theme.opaque_fallback {
                    let tshadow = (thumb_r + 1.4 * dip
                        - length(px - thumb_cx, py - thumb_cy - 0.7 * dip))
                    .clamp(0.0, 1.0)
                        * 0.28
                        * opacity;
                    over(&mut dst, [0.0, 0.0, 0.0], tshadow);
                }
                over(&mut dst, fg, tcov);
            }
        }
        dst
    });
}

fn draw_divider(target: &mut FrameTarget<'_>, rect: FRect, theme: &LiquidTheme, opacity: f32) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    if w <= 1.0 {
        return;
    }
    let dip = target.dip;
    let fg = channels(theme.primary_text);
    let bg = channels(theme.base_surface);
    let light = luma(bg) > 140.0;
    let line_ink = if light { mix(fg, bg, 0.35) } else { fg };
    let line_y = h * 0.5;
    let thick = (1.0 * dip).max(1.0);
    let pad = (2.0 * dip).ceil() as i32;
    target.shade_rect(x0, y0, w, h.max(1.0), pad, |px, py, mut dst| {
        let u = (px / w).clamp(0.0, 1.0);
        let fade = (u * PI).sin().max(0.0).powf(0.8) * opacity;
        let line = smoothstep(line_y - 0.5 * thick - 0.5, line_y - 0.5 * thick + 0.5, py)
            * (1.0 - smoothstep(line_y + 0.5 * thick - 0.5, line_y + 0.5 * thick + 0.5, py));
        let cast = smoothstep(line_y + 0.5 * thick - 0.5, line_y + 0.5 * thick + 0.5, py)
            * (1.0 - smoothstep(line_y + 0.5 * thick + 0.5, line_y + 0.5 * thick + 1.5, py));
        if !theme.opaque_fallback {
            over(
                &mut dst,
                [0.0, 0.0, 0.0],
                cast * fade * if light { 0.08 } else { 0.20 },
            );
        }
        over(
            &mut dst,
            line_ink,
            line * fade * if light { 0.20 } else { 0.16 },
        );
        dst
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_label_text(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    text: &str,
    font: Font,
    center: bool,
    color: Color,
    opacity: f32,
    shadow: f32,
    cacheable: bool,
) -> io::Result<()> {
    if text.is_empty() || matches!(font, Font::Symbol(_)) || opacity <= 0.002 {
        return Ok(());
    }
    let left = target.to_px_x(rect.x).round() as i32;
    let top = target.to_px_y(rect.y).round() as i32;
    let w_px = dip_to_px(rect.w, target.dpi).round() as i32;
    let h_px = dip_to_px(rect.h, target.dpi).round() as i32;
    if w_px <= 0 || h_px <= 0 {
        return Ok(());
    }
    if let Some(mask) = paint::text_mask(target.dpi, w_px, h_px, font, center, text, cacheable)? {
        target.composite_mask(
            &mask.alpha,
            mask.width,
            mask.height,
            left,
            top,
            color,
            opacity,
            shadow,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_shelf_chip(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    name: &str,
    ext: &str,
    size_label: &str,
    is_dir: bool,
    hot: bool,
    pressed: bool,
    focused: bool,
    theme: &LiquidTheme,
    opacity: f32,
) -> io::Result<()> {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    if w <= 2.0 || h <= 2.0 {
        return Ok(());
    }
    let dip = target.dip;
    let corner_r = (8.0 * dip).min(h * 0.45);
    if focused {
        draw_focus_ring(target, rect, corner_r, theme, opacity);
    }
    let sec = channels(theme.secondary_surface);
    let hl = channels(theme.highlight);
    let accent = channels(theme.accent);
    let badge_tint = if is_dir {
        mix(accent, [245.0, 185.0, 95.0], 0.55)
    } else {
        mix(accent, [120.0, 175.0, 245.0], 0.35)
    };
    let icon_pad = (5.0 * dip).max(4.0);
    let icon_size = (h - icon_pad * 2.0).clamp(10.0 * dip, 18.0 * dip);
    let icon_cx = icon_pad + icon_size * 0.5;
    let icon_cy = h * 0.5;
    let icon_r = icon_size * 0.5;

    target.shade_rect(x0, y0, w, h, 1, |px, py, mut dst| {
        let depth = rounded_depth(px, py, w, h, corner_r);
        let cov = (depth + 0.5).clamp(0.0, 1.0) * opacity;
        if cov <= 0.0 {
            return dst;
        }
        let bg_alpha = if theme.opaque_fallback {
            1.0
        } else if pressed {
            0.44
        } else if hot {
            0.66
        } else {
            0.52
        };
        let fill = if hot && !pressed {
            mix(sec, hl, 0.06)
        } else {
            sec
        };
        over(&mut dst, fill, bg_alpha * cov);
        if !theme.opaque_fallback && depth < 1.2 * dip {
            let rim = 1.0 - smoothstep(0.0, 1.0 * dip, depth);
            over(&mut dst, hl, rim * if hot { 0.14 } else { 0.07 } * cov);
        }

        // File-type thumbnail badge on the left of the chip.
        let bx = px - (icon_cx - icon_r);
        let by = py - (icon_cy - icon_r);
        let b_depth = rounded_depth(bx, by, icon_size, icon_size, 4.0 * dip);
        let b_cov = (b_depth + 0.5).clamp(0.0, 1.0) * cov;
        if b_cov > 0.0 {
            over(&mut dst, badge_tint, 0.22 * b_cov);
            let gx = px - icon_cx;
            let gy = py - icon_cy;
            let gcov = if is_dir {
                let body = 0.5
                    - ((gx.abs() - 0.52 * icon_r).max((gy - 0.08 * icon_r).abs() - 0.36 * icon_r));
                let tab = 0.5
                    - (((gx + 0.20 * icon_r).abs() - 0.28 * icon_r)
                        .max((gy + 0.32 * icon_r).abs() - 0.14 * icon_r));
                body.max(tab).clamp(0.0, 1.0)
            } else {
                let page = (0.5 - ((gx.abs() - 0.36 * icon_r).max(gy.abs() - 0.46 * icon_r)))
                    .clamp(0.0, 1.0);
                let line1 = stroke(
                    gx,
                    gy,
                    (-0.18 * icon_r, -0.10 * icon_r),
                    (0.18 * icon_r, -0.10 * icon_r),
                    1.1 * dip,
                );
                let line2 = stroke(
                    gx,
                    gy,
                    (-0.18 * icon_r, 0.14 * icon_r),
                    (0.14 * icon_r, 0.14 * icon_r),
                    1.1 * dip,
                );
                (page - line1.max(line2) * 0.65).clamp(0.0, 1.0)
            };
            over(&mut dst, badge_tint, gcov * 0.90 * cov);
        }
        dst
    });

    // Clipped filename + extension / size tag (`cacheable = false`).
    let icon_dip = px_to_dip(icon_size, target.dpi);
    let pad_dip = 5.0;
    let tag_raw = if !ext.is_empty() {
        ext.trim_start_matches('.').to_ascii_uppercase()
    } else {
        size_label.to_owned()
    };
    let show_tag = !tag_raw.is_empty() && rect.w >= 110.0;
    let tag_w = if show_tag {
        (tag_raw.chars().count().min(6) as f32 * 6.5 + 10.0).clamp(26.0, 48.0)
    } else {
        0.0
    };
    let text_x = rect.x + pad_dip + icon_dip + 6.0;
    let gap = if show_tag { 4.0 } else { 0.0 };
    let text_w = (rect.right() - pad_dip - tag_w - gap - text_x).max(0.0);
    let display_name = if show_tag && !is_dir && !ext.is_empty() {
        name.rsplit_once('.')
            .filter(|(stem, e)| !stem.is_empty() && !e.is_empty())
            .map_or(name, |(stem, _)| stem)
    } else {
        name
    };
    if text_w > 8.0 {
        draw_label_text(
            target,
            FRect::new(text_x, rect.y, text_w, rect.h),
            display_name,
            Font::Muted,
            false,
            theme.primary_text,
            opacity,
            if theme.opaque_fallback { 0.0 } else { 0.25 },
            false,
        )?;
    }
    if show_tag && tag_w > 8.0 {
        draw_label_text(
            target,
            FRect::new(rect.right() - pad_dip - tag_w, rect.y, tag_w, rect.h),
            &tag_raw,
            Font::Caption,
            true,
            theme.secondary_text,
            opacity,
            0.0,
            false,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_note_surface(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    lines: &[String],
    placeholder: bool,
    editing: bool,
    focused: bool,
    theme: &LiquidTheme,
    opacity: f32,
) -> io::Result<()> {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    if w <= 2.0 || h <= 2.0 {
        return Ok(());
    }
    let dip = target.dip;
    let corner_r = (8.0 * dip).min(h * 0.35);
    if focused {
        draw_focus_ring(target, rect, corner_r, theme, opacity);
    }

    let sec = channels(theme.secondary_surface);
    let shadow = channels(theme.shadow);
    let hl = channels(theme.highlight);
    let accent = channels(theme.accent);
    let border_rgb = if editing { accent } else { hl };
    let border_alpha = if editing { 0.55 } else { 0.10 };
    let well_rgb = if theme.opaque_fallback {
        sec
    } else {
        mix(shadow, sec, 0.45)
    };

    target.shade_rect(x0, y0, w, h, 1, |px, py, mut dst| {
        let depth = rounded_depth(px, py, w, h, corner_r);
        let cov = (depth + 0.5).clamp(0.0, 1.0) * opacity;
        if cov <= 0.0 {
            return dst;
        }
        over(
            &mut dst,
            well_rgb,
            if theme.opaque_fallback { 1.0 } else { 0.42 } * cov,
        );
        if depth < 1.2 * dip {
            let rim = 1.0 - smoothstep(0.0, 1.05 * dip, depth);
            over(&mut dst, border_rgb, rim * border_alpha * cov);
        }
        dst
    });

    let pad_x = 11.0;
    let pad_y = 7.0;
    let line_h = 17.0;
    let content_w = (rect.w - pad_x * 2.0).max(0.0);
    if content_w <= 4.0 {
        return Ok(());
    }
    if placeholder {
        let text = lines
            .first()
            .map(String::as_str)
            .unwrap_or("Click here to write…");
        draw_label_text(
            target,
            FRect::new(rect.x + pad_x, rect.y + pad_y, content_w, line_h),
            text,
            Font::Muted,
            false,
            theme.secondary_text,
            opacity,
            0.0,
            false,
        )?;
    } else {
        for (i, line) in lines.iter().enumerate() {
            let y = rect.y + pad_y + i as f32 * line_h;
            if y + 4.0 >= rect.bottom() {
                break;
            }
            let lh = line_h.min(rect.bottom() - y);
            draw_label_text(
                target,
                FRect::new(rect.x + pad_x, y, content_w, lh),
                line,
                Font::NoteBody,
                false,
                theme.primary_text,
                opacity,
                if theme.opaque_fallback { 0.0 } else { 0.24 },
                false,
            )?;
        }
    }
    Ok(())
}

fn draw_note_glyph(
    target: &mut FrameTarget<'_>,
    rect: FRect,
    color: Color,
    accent_color: Color,
    accented: bool,
    opacity: f32,
    shadow: bool,
) {
    let (x0, y0, w, h) = target.px_rect_f(rect);
    let r = (w.min(h) * 0.30).max(2.0);
    if r <= 1.0 {
        return;
    }
    let cx = w * 0.5;
    let cy = h * 0.5;
    let ink = channels(color);
    let line_ink = if accented {
        channels(accent_color)
    } else {
        ink
    };
    let sw = (0.20 * r).max(1.25);

    target.shade_rect(x0, y0, w, h, 1, |px, py, mut dst| {
        let gx = px - cx;
        let gy = py - cy;
        let page = stroke(gx, gy, (-0.52 * r, -0.68 * r), (0.52 * r, -0.68 * r), sw)
            .max(stroke(
                gx,
                gy,
                (0.52 * r, -0.68 * r),
                (0.52 * r, 0.68 * r),
                sw,
            ))
            .max(stroke(
                gx,
                gy,
                (0.52 * r, 0.68 * r),
                (-0.52 * r, 0.68 * r),
                sw,
            ))
            .max(stroke(
                gx,
                gy,
                (-0.52 * r, 0.68 * r),
                (-0.52 * r, -0.68 * r),
                sw,
            ));
        let lines = stroke(gx, gy, (-0.24 * r, -0.18 * r), (0.24 * r, -0.18 * r), sw).max(stroke(
            gx,
            gy,
            (-0.24 * r, 0.20 * r),
            (0.14 * r, 0.20 * r),
            sw,
        ));
        if shadow {
            over(&mut dst, [0.0, 0.0, 0.0], page.max(lines) * 0.24 * opacity);
        }
        over(&mut dst, ink, page * opacity);
        over(&mut dst, line_ink, lines * opacity);
        dst
    });
}

fn element_tier(el: &AnimatedElement) -> u8 {
    match &el.element.kind {
        ElementKind::Divider => 0,
        ElementKind::NoteSurface { .. }
        | ElementKind::ShelfChip { .. }
        | ElementKind::Slider { .. } => 1,
        ElementKind::Button { .. }
        | ElementKind::Transport { .. }
        | ElementKind::Artwork { .. } => 2,
        ElementKind::Symbol { .. } | ElementKind::Label { .. } => 3,
    }
}

fn render_element(
    target: &mut FrameTarget<'_>,
    el: &AnimatedElement,
    snap: &MotionSnapshot,
    pointer: PointerState,
    theme: &LiquidTheme,
    skin: &Skin,
) -> io::Result<()> {
    let opacity = el.opacity.clamp(0.0, 1.0);
    if opacity <= 0.002 {
        return Ok(());
    }
    let rect = scaled_rect(el.bounds, el.scale, el.press_compression);
    if rect.w <= 0.05 || rect.h <= 0.05 {
        return Ok(());
    }

    let id = el.element.id;
    let is_hot = !el.retiring && el.element.enabled && pointer.hot == Some(id);
    let is_pressed = is_hot && pointer.pressed == Some(id);
    let is_focused = !el.retiring && pointer.focused == Some(id);
    let settled_text =
        !el.retiring && (el.scale - 1.0).abs() < 0.01 && el.press_compression.abs() < 0.01;
    let shadow_on = if theme.opaque_fallback { 0.0 } else { 0.30 };

    match &el.element.kind {
        ElementKind::Artwork { artwork, .. } => {
            draw_artwork(target, rect, artwork, snap, theme, opacity);
        }
        ElementKind::Label {
            text,
            font,
            center,
            muted,
        } => {
            let color = if *muted || matches!(font, Font::Muted) {
                theme.secondary_text
            } else if matches!(font, Font::Caption) {
                theme.primary_text.mix(theme.secondary_text, 30)
            } else {
                theme.primary_text
            };
            let cacheable = settled_text
                && !matches!(font, Font::NoteBody)
                && !matches!(id, ElementId::ShelfItem(_));
            draw_label_text(
                target, rect, text, *font, *center, color, opacity, shadow_on, cacheable,
            )?;
        }
        ElementKind::Transport { command, emphasis } => {
            let eff = if !el.element.enabled {
                ControlEmphasis::Disabled
            } else {
                *emphasis
            };
            draw_control_chrome(
                target, rect, eff, is_hot, is_pressed, is_focused, theme, opacity,
            );
            let ink = match eff {
                ControlEmphasis::Accent => contrasting_accent_ink(theme, skin),
                ControlEmphasis::Disabled => theme.secondary_text.mix(theme.base_surface, 40),
                _ => {
                    if is_hot {
                        theme.highlight
                    } else {
                        theme.primary_text
                    }
                }
            };
            let glyph_shadow = !theme.opaque_fallback && eff != ControlEmphasis::Accent;
            draw_transport_glyph(target, rect, *command, ink, opacity, glyph_shadow);
        }
        ElementKind::Button {
            label,
            icon,
            emphasis,
            show_label,
        } => {
            let eff = if !el.element.enabled {
                ControlEmphasis::Disabled
            } else {
                *emphasis
            };
            if matches!(id, ElementId::PageDot(_)) && !*show_label && icon.is_none() {
                let (x0, y0, w, h) = target.px_rect_f(rect);
                let dot_r = w.min(h) * 0.5;
                let dot_color = match eff {
                    ControlEmphasis::Accent => channels(theme.accent),
                    _ => channels(theme.secondary_text),
                };
                if is_focused {
                    draw_focus_ring(target, rect, dot_r, theme, opacity);
                }
                target.shade_rect(x0, y0, w, h, 1, |px, py, mut dst| {
                    let cov = (rounded_depth(px, py, w, h, dot_r) + 0.5).clamp(0.0, 1.0) * opacity;
                    if cov > 0.0 {
                        let a = if eff == ControlEmphasis::Accent {
                            0.95
                        } else {
                            0.42
                        };
                        over(&mut dst, dot_color, cov * a);
                    }
                    dst
                });
                return Ok(());
            }

            draw_control_chrome(
                target, rect, eff, is_hot, is_pressed, is_focused, theme, opacity,
            );
            let fg_ink = match eff {
                ControlEmphasis::Accent => contrasting_accent_ink(theme, skin),
                ControlEmphasis::Disabled => theme.secondary_text.mix(theme.base_surface, 40),
                ControlEmphasis::Borderless if !is_hot => {
                    theme.primary_text.mix(theme.secondary_text, 40)
                }
                _ => theme.primary_text,
            };

            let has_text = *show_label && !label.is_empty();
            if let Some(sym) = icon {
                let icon_rect = if has_text {
                    let side = (rect.h * 0.58).min(16.0);
                    let pad = (rect.h * 0.24).max(4.0);
                    FRect::new(rect.x + pad, rect.cy() - side * 0.5, side, side)
                } else {
                    let side = rect.w.min(rect.h) * 0.62;
                    FRect::new(rect.cx() - side * 0.5, rect.cy() - side * 0.5, side, side)
                };
                draw_symbol(target, icon_rect, *sym, theme, opacity);
            } else if !has_text {
                draw_note_glyph(
                    target,
                    rect,
                    fg_ink,
                    theme.accent,
                    eff == ControlEmphasis::Subtle || is_hot,
                    opacity,
                    !theme.opaque_fallback,
                );
            }
            if has_text {
                let text_rect = if icon.is_some() {
                    let side = (rect.h * 0.58).min(16.0);
                    let pad = (rect.h * 0.24).max(4.0);
                    let left = rect.x + pad + side + 4.0;
                    FRect::new(left, rect.y, (rect.right() - pad - left).max(0.0), rect.h)
                } else {
                    rect
                };
                let font = if rect.h <= 25.0 {
                    Font::Caption
                } else if rect.h <= 31.0 {
                    Font::Muted
                } else {
                    Font::Body
                };
                let txt_shadow = if eff == ControlEmphasis::Accent {
                    0.0
                } else {
                    shadow_on
                };
                draw_label_text(
                    target,
                    text_rect,
                    label,
                    font,
                    icon.is_none(),
                    fg_ink,
                    opacity,
                    txt_shadow,
                    settled_text,
                )?;
            }
        }
        ElementKind::Symbol { symbol } => {
            draw_symbol(target, rect, *symbol, theme, opacity);
        }
        ElementKind::Slider {
            fill,
            accent,
            thumb,
        } => {
            draw_slider(
                target, rect, *fill, *accent, *thumb, is_focused, theme, opacity,
            );
        }
        ElementKind::ShelfChip {
            name,
            ext,
            size_label,
            is_dir,
        } => {
            draw_shelf_chip(
                target, rect, name, ext, size_label, *is_dir, is_hot, is_pressed, is_focused,
                theme, opacity,
            )?;
        }
        ElementKind::Divider => {
            draw_divider(target, rect, theme, opacity);
        }
        ElementKind::NoteSurface {
            lines,
            placeholder,
            editing,
        } => {
            draw_note_surface(
                target,
                rect,
                lines,
                *placeholder,
                *editing,
                is_focused,
                theme,
                opacity,
            )?;
        }
    }
    Ok(())
}

/// Render the SDF liquid glass island and all shared elements into a premultiplied BGRA buffer.
#[allow(clippy::too_many_arguments)]
pub fn render_liquid(
    pixels: &mut [u32],
    canvas: CanvasFrame,
    snap: &MotionSnapshot,
    shape: &SdfShape,
    pointer: PointerState,
    theme: &LiquidTheme,
    skin: &Skin,
    backdrop: WallpaperBackdrop,
) -> io::Result<()> {
    if canvas.width_px <= 0 || canvas.height_px <= 0 {
        return Ok(());
    }
    let w = canvas.width_px as usize;
    let h = canvas.height_px as usize;
    let count = w
        .checked_mul(h)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "canvas size overflow"))?;
    if pixels.len() < count {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "pixel buffer smaller than canvas frame",
        ));
    }

    if !snap.visible {
        if backdrop == WallpaperBackdrop::Transparent {
            pixels[..count].fill(0);
        } else {
            for row in 0..h {
                let line = row * w;
                for col in 0..w {
                    let wp = wallpaper_pixel(backdrop, col, row, w, h);
                    pixels[line + col] = store([wp[0], wp[1], wp[2], 1.0]);
                }
            }
        }
        return Ok(());
    }

    let mut glass_cov = LIQUID_CACHE.with_borrow_mut(|c| {
        let mut buf = std::mem::take(&mut c.cov_scratch);
        buf.resize(count, 0.0);
        buf
    });

    let result = (|| -> io::Result<()> {
        render_backdrop_and_glass(
            &mut pixels[..count],
            &mut glass_cov[..count],
            canvas,
            snap,
            shape,
            pointer,
            theme,
            skin,
            backdrop,
        );

        let mut order: Vec<usize> = (0..snap.elements.len()).collect();
        order.sort_by_key(|&i| {
            let el = &snap.elements[i];
            (element_tier(el), u8::from(!el.retiring), i)
        });

        let mut target = FrameTarget {
            pixels: &mut pixels[..count],
            glass_cov: &glass_cov[..count],
            width: w,
            height: h,
            dpi: canvas.dpi,
            dip: dip_to_px(1.0, canvas.dpi),
            origin_dip: canvas.origin_dip,
        };

        for idx in order {
            render_element(&mut target, &snap.elements[idx], snap, pointer, theme, skin)?;
        }
        Ok(())
    })();

    LIQUID_CACHE.with_borrow_mut(|c| {
        c.cov_scratch = glass_cov;
    });

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::liquid::types::{BubbleAssignment, LiquidElement, SurfaceSpec};
    use inv_island::Countdown;

    fn make_cover(r: u8, g: u8, b: u8) -> Artwork {
        let mut data = Vec::with_capacity(EDGE * EDGE * 4);
        for _ in 0..(EDGE * EDGE) {
            data.extend([b, g, r, 255]);
        }
        Artwork::Cover(data.into())
    }

    fn base_snapshot(
        primary: SurfaceSpec,
        secondary: Option<SurfaceSpec>,
        sep: f32,
    ) -> MotionSnapshot {
        MotionSnapshot {
            visible: true,
            primary,
            secondary,
            bubble_separation: sep,
            surface_tension: 0.65,
            hover_ack: 0.0,
            proximity_glow: 0.0,
            highlight_intensity: 0.5,
            blur_approx: 0.0,
            artwork_size: 24.0,
            content_opacity: 1.0,
            content_offset: [0.0, 0.0],
            artwork_swap: 1.0,
            ambient_weight: 1.0,
            drop_receptive: 0.0,
            completion_flash: 0.0,
            previous_artwork: None,
            current_artwork: None,
            elements: Vec::new(),
            settled: true,
        }
    }

    fn canvas_for(shape: &SdfShape, margin_dip: f32, dpi: i32) -> CanvasFrame {
        let b = shape.bounding_dip(margin_dip);
        CanvasFrame {
            dpi,
            margin_dip,
            origin_dip: [b.x, b.y],
            width_px: dip_to_px(b.w, dpi).ceil() as i32,
            height_px: dip_to_px(b.h, dpi).ceil() as i32,
            screen_pos: [0, 0],
        }
    }

    #[test]
    fn transparent_backdrop_has_exact_zero_alpha_at_corners_and_split_gap() {
        let mut skin = Skin::default();
        skin.geometry.corner_curvature = 1.0;
        let theme = LiquidTheme::resolve(&skin, true);
        assert!(!theme.opaque_fallback);

        let primary = SurfaceSpec {
            rect: FRect::new(-90.0, 0.0, 120.0, 36.0),
            corner_radius: 18.0,
        };
        let secondary = SurfaceSpec {
            rect: FRect::new(42.0, 0.0, 36.0, 36.0),
            corner_radius: 18.0,
        };
        let snap = base_snapshot(primary, Some(secondary), 1.0);
        let shape = SdfShape::from_snapshot(&snap, &skin);
        let canvas = canvas_for(&shape, 8.0, 96);
        let mut pixels = vec![0xdead_beef; (canvas.width_px * canvas.height_px) as usize];

        render_liquid(
            &mut pixels,
            canvas,
            &snap,
            &shape,
            PointerState::default(),
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
        )
        .unwrap();

        let w = canvas.width_px as usize;
        let h = canvas.height_px as usize;
        for row in 0..h {
            let y_dip = canvas.origin_dip[1] + px_to_dip(row as f32 + 0.5, canvas.dpi);
            for col in 0..w {
                let x_dip = canvas.origin_dip[0] + px_to_dip(col as f32 + 0.5, canvas.dpi);
                let dist_px = dip_to_px(shape.eval(x_dip, y_dip).distance, canvas.dpi);
                let px = pixels[row * w + col];
                if dist_px > 0.5 {
                    assert_eq!(
                        px, 0,
                        "expected 0x0000_0000 outside SDF at ({x_dip}, {y_dip})"
                    );
                }
            }
        }

        // Specifically verify corners and midpoint gap between separated islands are transparent.
        let sample_px = |x_dip: f32, y_dip: f32| -> u32 {
            let c = dip_to_px(x_dip - canvas.origin_dip[0], canvas.dpi).floor() as usize;
            let r = dip_to_px(y_dip - canvas.origin_dip[1], canvas.dpi).floor() as usize;
            pixels[r * w + c]
        };
        assert_eq!(
            sample_px(-89.5, 0.5) >> 24,
            0,
            "rounded corner must be alpha==0"
        );
        assert_eq!(
            sample_px(36.0, 18.0) >> 24,
            0,
            "split bubble gap must be alpha==0"
        );
        assert!(
            sample_px(-30.0, 18.0) >> 24 > 180,
            "primary interior must be visible"
        );
        assert!(
            sample_px(60.0, 18.0) >> 24 > 180,
            "secondary interior must be visible"
        );
    }

    #[test]
    fn opaque_fallback_produces_solid_255_interior_and_clean_edges() {
        let mut skin = Skin::default();
        skin.material.glass_mode = crate::skin::GlassMode::Opaque;
        let theme = LiquidTheme::resolve(&skin, true);
        assert!(theme.opaque_fallback);

        let snap = base_snapshot(
            SurfaceSpec {
                rect: FRect::new(-72.0, 0.0, 144.0, 36.0),
                corner_radius: 18.0,
            },
            None,
            0.0,
        );
        let shape = SdfShape::from_snapshot(&snap, &skin);
        let canvas = canvas_for(&shape, 6.0, 96);
        let mut pixels = vec![0u32; (canvas.width_px * canvas.height_px) as usize];

        render_liquid(
            &mut pixels,
            canvas,
            &snap,
            &shape,
            PointerState::default(),
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
        )
        .unwrap();

        let w = canvas.width_px as usize;
        let cx = dip_to_px(0.0 - canvas.origin_dip[0], canvas.dpi) as usize;
        let cy = dip_to_px(18.0 - canvas.origin_dip[1], canvas.dpi) as usize;
        assert_eq!(pixels[cy * w + cx] >> 24, 255);
        assert_eq!(pixels[0] >> 24, 0);
    }

    #[test]
    fn pointer_specular_shifts_brightness_toward_cursor() {
        let skin = Skin::default();
        let theme = LiquidTheme::resolve(&skin, true);
        let snap = base_snapshot(
            SurfaceSpec {
                rect: FRect::new(-120.0, 0.0, 240.0, 44.0),
                corner_radius: 22.0,
            },
            None,
            0.0,
        );
        let shape = SdfShape::from_snapshot(&snap, &skin);
        let canvas = canvas_for(&shape, 4.0, 96);
        let w = canvas.width_px as usize;

        let render_at_cursor = |cx_dip: f32| -> Vec<u32> {
            let mut buf = vec![0u32; (canvas.width_px * canvas.height_px) as usize];
            let ptr = PointerState {
                inside_canvas: true,
                scene_pos: [cx_dip, 22.0],
                proximity: 1.0,
                ..PointerState::default()
            };
            render_liquid(
                &mut buf,
                canvas,
                &snap,
                &shape,
                ptr,
                &theme,
                &skin,
                WallpaperBackdrop::Transparent,
            )
            .unwrap();
            buf
        };

        let left_lit = render_at_cursor(-80.0);
        let right_lit = render_at_cursor(80.0);
        let luma_at = |buf: &[u32], x_dip: f32| -> f32 {
            let c = dip_to_px(x_dip - canvas.origin_dip[0], canvas.dpi) as usize;
            let r = dip_to_px(22.0 - canvas.origin_dip[1], canvas.dpi) as usize;
            let p = load(buf[r * w + c]);
            p[0] + p[1] + p[2]
        };

        assert!(
            luma_at(&left_lit, -80.0) > luma_at(&right_lit, -80.0),
            "left interior should be brighter when cursor is on left"
        );
        assert!(
            luma_at(&right_lit, 80.0) > luma_at(&left_lit, 80.0),
            "right interior should be brighter when cursor is on right"
        );
    }

    #[test]
    fn dark_and_light_wallpaper_previews_render_cleanly_and_clip_elements() {
        let skin = Skin::default();
        let theme = LiquidTheme::resolve(&skin, true);
        let mut snap = base_snapshot(
            SurfaceSpec {
                rect: FRect::new(-90.0, 0.0, 180.0, 40.0),
                corner_radius: 20.0,
            },
            None,
            0.0,
        );
        // Deliberately push a divider and label right to the edge to ensure SDF clipping holds.
        snap.elements = vec![
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::Divider,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-90.0, 19.0, 180.0, 2.0),
                    action: None,
                    accessible_name: "Divider",
                    enabled: false,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Divider,
                },
                bounds: FRect::new(-90.0, 19.0, 180.0, 2.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::FocusStatus,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-60.0, 4.0, 120.0, 32.0),
                    action: None,
                    accessible_name: "Focus",
                    enabled: false,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Label {
                        text: "Focus 24:59".into(),
                        font: Font::Body,
                        center: true,
                        muted: false,
                    },
                },
                bounds: FRect::new(-60.0, 4.0, 120.0, 32.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
        ];

        let shape = SdfShape::from_snapshot(&snap, &skin);
        let canvas = canvas_for(&shape, 12.0, 96);
        let count = (canvas.width_px * canvas.height_px) as usize;
        let mut dark = vec![0u32; count];
        let mut light = vec![0u32; count];

        render_liquid(
            &mut dark,
            canvas,
            &snap,
            &shape,
            PointerState::default(),
            &theme,
            &skin,
            WallpaperBackdrop::DarkDesktop,
        )
        .unwrap();
        render_liquid(
            &mut light,
            canvas,
            &snap,
            &shape,
            PointerState::default(),
            &theme,
            &skin,
            WallpaperBackdrop::LightDesktop,
        )
        .unwrap();

        assert!(dark.iter().all(|&p| (p >> 24) == 255));
        assert!(light.iter().all(|&p| (p >> 24) == 255));
        assert!(
            luma(load(light[0])[..3].try_into().unwrap())
                > luma(load(dark[0])[..3].try_into().unwrap())
        );
    }

    #[test]
    fn track_change_crossfade_blends_smoothly_and_clear_caches_purges_weak_entries() {
        clear_caches();
        let skin = Skin::default();
        let theme = LiquidTheme::resolve(&skin, true);
        let red_art = make_cover(220, 40, 40);
        let blue_art = make_cover(40, 80, 230);

        let art_rect = FRect::new(-24.0, 4.0, 48.0, 48.0);
        let mut snap = base_snapshot(
            SurfaceSpec {
                rect: FRect::new(-40.0, 0.0, 80.0, 56.0),
                corner_radius: 18.0,
            },
            None,
            0.0,
        );
        snap.previous_artwork = Some(red_art.clone());
        snap.current_artwork = Some(blue_art.clone());
        snap.elements = vec![AnimatedElement {
            element: LiquidElement {
                id: ElementId::MediaArtwork,
                bubble: BubbleAssignment::Primary,
                bounds: art_rect,
                action: None,
                accessible_name: "Artwork",
                enabled: false,
                min_shell_width: 0.0,
                min_shell_height: 0.0,
                anchor: None,
                kind: ElementKind::Artwork {
                    artwork: blue_art.clone(),
                    track_revision: 2,
                },
            },
            bounds: art_rect,
            opacity: 1.0,
            scale: 1.0,
            press_compression: 0.0,
            retiring: false,
        }];

        let shape = SdfShape::from_snapshot(&snap, &skin);
        let canvas = canvas_for(&shape, 4.0, 96);
        let w = canvas.width_px as usize;
        let cx = dip_to_px(0.0 - canvas.origin_dip[0], canvas.dpi) as usize;
        let cy = dip_to_px(28.0 - canvas.origin_dip[1], canvas.dpi) as usize;

        let render_swap = |swap: f32| -> Premul {
            let mut s = snap.clone();
            s.artwork_swap = swap;
            s.ambient_weight = swap;
            let mut buf = vec![0u32; (canvas.width_px * canvas.height_px) as usize];
            render_liquid(
                &mut buf,
                canvas,
                &s,
                &shape,
                PointerState::default(),
                &theme,
                &skin,
                WallpaperBackdrop::Transparent,
            )
            .unwrap();
            load(buf[cy * w + cx])
        };

        let at_0 = render_swap(0.0);
        let at_half = render_swap(0.5);
        let at_1 = render_swap(1.0);
        assert!(at_0[0] > at_0[2], "swap=0 should show red cover");
        assert!(at_1[2] > at_1[0], "swap=1 should show blue cover");
        assert!(
            at_half[0] > at_1[0] && at_half[2] > at_0[2],
            "swap=0.5 should blend red & blue"
        );

        LIQUID_CACHE.with_borrow(|c| assert!(!c.ambient.is_empty()));
        drop(red_art);
        drop(blue_art);
        drop(snap);
        // Weak references drop automatically on prune, and clear_caches empties everything.
        LIQUID_CACHE.with_borrow_mut(|c| {
            c.prune_dead();
            assert!(c.ambient.is_empty());
        });

        let temp_art = make_cover(10, 200, 10);
        let _ = Ambient::from_artwork(Some(&temp_art), &theme);
        LIQUID_CACHE.with_borrow(|c| assert_eq!(c.ambient.len(), 1));
        clear_caches();
        LIQUID_CACHE.with_borrow(|c| {
            assert!(c.ambient.is_empty());
            assert!(c.cov_scratch.is_empty());
        });
    }

    #[test]
    fn composite_elements_and_timer_ring_12_oclock_seam_render_cleanly() {
        let skin = Skin::default();
        let theme = LiquidTheme::resolve(&skin, true);
        let mut snap = base_snapshot(
            SurfaceSpec {
                rect: FRect::new(-186.0, 0.0, 372.0, 180.0),
                corner_radius: 22.0,
            },
            None,
            0.0,
        );
        let timer = Countdown {
            seconds: 1125,
            total_seconds: 1500,
            paused: false,
        };
        snap.elements = vec![
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::FocusIndicator,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-164.0, 14.0, 32.0, 32.0),
                    action: None,
                    accessible_name: "Timer",
                    enabled: false,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Symbol {
                        symbol: Symbol::Timer(Some(timer)),
                    },
                },
                bounds: FRect::new(-164.0, 14.0, 32.0, 32.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::MediaPlayback,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-120.0, 12.0, 36.0, 36.0),
                    action: None,
                    accessible_name: "Play",
                    enabled: true,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Transport {
                        command: Transport::Play,
                        emphasis: ControlEmphasis::Prominent,
                    },
                },
                bounds: FRect::new(-120.0, 12.0, 36.0, 36.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::FocusActionPrimary,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-76.0, 14.0, 110.0, 32.0),
                    action: None,
                    accessible_name: "Start 25 min",
                    enabled: true,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Button {
                        label: "Start 25 min".into(),
                        icon: None,
                        emphasis: ControlEmphasis::Accent,
                        show_label: true,
                    },
                },
                bounds: FRect::new(-76.0, 14.0, 110.0, 32.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::MediaProgress,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-164.0, 58.0, 328.0, 10.0),
                    action: None,
                    accessible_name: "Progress",
                    enabled: true,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Slider {
                        fill: 620,
                        accent: true,
                        thumb: true,
                    },
                },
                bounds: FRect::new(-164.0, 58.0, 328.0, 10.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::ShelfItem(0),
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-164.0, 76.0, 328.0, 26.0),
                    action: None,
                    accessible_name: "File",
                    enabled: true,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::ShelfChip {
                        name: "Quarterly_Report_Final.pdf".into(),
                        ext: "pdf".into(),
                        size_label: "1.4 MB".into(),
                        is_dir: false,
                    },
                },
                bounds: FRect::new(-164.0, 76.0, 328.0, 26.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
            AnimatedElement {
                element: LiquidElement {
                    id: ElementId::NoteContent,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-164.0, 110.0, 328.0, 56.0),
                    action: None,
                    accessible_name: "Note",
                    enabled: true,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::NoteSurface {
                        lines: vec!["Secret ephemeral note".into()],
                        placeholder: false,
                        editing: true,
                    },
                },
                bounds: FRect::new(-164.0, 110.0, 328.0, 56.0),
                opacity: 1.0,
                scale: 1.0,
                press_compression: 0.0,
                retiring: false,
            },
        ];

        let shape = SdfShape::from_snapshot(&snap, &skin);
        let canvas = canvas_for(&shape, 6.0, 96);
        let mut pixels = vec![0u32; (canvas.width_px * canvas.height_px) as usize];
        let ptr = PointerState {
            inside_canvas: true,
            scene_pos: [-50.0, 25.0],
            hot: Some(ElementId::MediaPlayback),
            focused: Some(ElementId::FocusActionPrimary),
            ..PointerState::default()
        };

        render_liquid(
            &mut pixels,
            canvas,
            &snap,
            &shape,
            ptr,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
        )
        .unwrap();

        // Check 12 o'clock top pixel of Timer progress ring (remaining = 0.75) has smooth accent coverage
        // rather than dropping out at atan2 wraparound.
        let w = canvas.width_px as usize;
        let ring_top_x = dip_to_px(-148.0 - canvas.origin_dip[0], canvas.dpi).floor() as usize;
        let ring_top_y = dip_to_px(15.5 - canvas.origin_dip[1], canvas.dpi).floor() as usize;
        let top_px = load(pixels[ring_top_y * w + ring_top_x]);
        assert!(
            top_px[1] > 120.0,
            "12 o'clock timer ring pixel should be lit by accent green, got {top_px:?}"
        );

        // Verify DockButton(3) (Notes icon-less button with show_label: false) renders visible icon ink.
        let mut dock_snap = base_snapshot(
            SurfaceSpec {
                rect: FRect::new(-40.0, 0.0, 80.0, 40.0),
                corner_radius: 14.0,
            },
            None,
            0.0,
        );
        dock_snap.elements.push(AnimatedElement {
            element: LiquidElement {
                id: ElementId::DockButton(3),
                bubble: BubbleAssignment::Primary,
                bounds: FRect::new(-15.0, 8.0, 30.0, 24.0),
                action: None,
                accessible_name: "Notes",
                enabled: true,
                min_shell_width: 0.0,
                min_shell_height: 0.0,
                anchor: None,
                kind: ElementKind::Button {
                    label: "Notes".into(),
                    icon: None,
                    emphasis: ControlEmphasis::Borderless,
                    show_label: false,
                },
            },
            bounds: FRect::new(-15.0, 8.0, 30.0, 24.0),
            opacity: 1.0,
            scale: 1.0,
            press_compression: 0.0,
            retiring: false,
        });
        let dock_shape = SdfShape::from_snapshot(&dock_snap, &skin);
        let dock_canvas = canvas_for(&dock_shape, 4.0, 96);
        let mut with_dock = vec![0u32; (dock_canvas.width_px * dock_canvas.height_px) as usize];
        render_liquid(
            &mut with_dock,
            dock_canvas,
            &dock_snap,
            &dock_shape,
            PointerState::default(),
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
        )
        .unwrap();
        dock_snap.elements.clear();
        let mut without_dock = vec![0u32; (dock_canvas.width_px * dock_canvas.height_px) as usize];
        render_liquid(
            &mut without_dock,
            dock_canvas,
            &dock_snap,
            &dock_shape,
            PointerState::default(),
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
        )
        .unwrap();
        assert_ne!(
            with_dock, without_dock,
            "Notes dock button must render visible glyph"
        );
    }
}
