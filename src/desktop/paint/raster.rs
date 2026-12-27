//! Paint liquid-glass surfaces and glyphs into a top-down, premultiplied BGRA
//! canvas. Each shape is clipped to its own bounds. Distances are in device
//! pixels unless multiplied by `dip`.
use std::f32::consts::{PI, TAU};
use windows_sys::Win32::Foundation::{POINT, RECT};

use super::super::media::EDGE;
use super::super::panel::{Artwork, Symbol};
use crate::skin::{Color, Skin};
use inv_island::Transport;

type Rgb = [f32; 3];
/// Premultiplied colour: `[red, green, blue, alpha]`, colour 0–255, alpha 0–1.
type Premul = [f32; 4];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ControlKind {
    Clear,
    Prominent,
    Accent,
    Disabled,
}

/// Colours that appear to be caught inside the glass. Artwork supplies its own
/// two-tone ambience; palette-only skins fall back to the accent and light.
#[derive(Clone, Copy)]
pub(super) struct Ambient {
    primary: Rgb,
    secondary: Rgb,
    primary_gain: f32,
    secondary_gain: f32,
}

impl Ambient {
    pub fn new(artwork: Option<&Artwork>, skin: &Skin) -> Self {
        let accent = channels(skin.accent);
        let foreground = channels(skin.foreground);
        let fallback_amount = 0.58 + 0.32 * chroma(accent);
        let fallback = Self {
            primary: accent,
            secondary: mix(accent, foreground, 0.35),
            primary_gain: 0.13 * fallback_amount,
            secondary_gain: 0.09 * fallback_amount,
        };
        let Some(Artwork::Cover(pixels)) = artwork else {
            return fallback;
        };
        let Some((a, b)) = cover_tones(pixels) else {
            return fallback;
        };
        let amount = (0.72 + 0.32 * chroma(a).max(chroma(b))).min(1.);
        Self {
            primary: a,
            secondary: b,
            primary_gain: 0.27 * amount,
            secondary_gain: 0.20 * amount,
        }
    }

    /// Blend two ambience palettes so the glass tint crossfades with the
    /// content layers instead of switching at the midpoint.
    pub fn between(a: Self, b: Self, weight: f32) -> Self {
        let t = weight.clamp(0., 1.);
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
fn white() -> Rgb {
    [255., 255., 255.]
}

#[inline]
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0., 1.);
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
    if high <= 0. { 0. } else { (high - low) / high }
}

#[inline]
fn light_theme(color: Color) -> bool {
    let c = channels(color);
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] > 150.
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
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
    (n & 0x00ff_ffff) as f32 / 16_777_215.
}

#[inline]
fn load(pixel: u32) -> Premul {
    [
        ((pixel >> 16) & 255) as f32,
        ((pixel >> 8) & 255) as f32,
        (pixel & 255) as f32,
        (pixel >> 24) as f32 / 255.,
    ]
}

#[inline]
fn store(pixel: Premul) -> u32 {
    let a = pixel[3].clamp(0., 1.);
    let byte = (a * 255. + 0.5) as u32;
    let ceiling = byte as f32;
    let r = pixel[0].clamp(0., ceiling).round() as u32;
    let g = pixel[1].clamp(0., ceiling).round() as u32;
    let b = pixel[2].clamp(0., ceiling).round() as u32;
    (byte.min(255) << 24) | (r << 16) | (g << 8) | b
}

/// Composite a straight colour over premultiplied `dst`.
#[inline]
fn over(dst: &mut Premul, color: Rgb, alpha: f32) {
    let a = alpha.clamp(0., 1.);
    if a <= 0. {
        return;
    }
    let inv = 1. - a;
    dst[0] = color[0] * a + dst[0] * inv;
    dst[1] = color[1] * a + dst[1] * inv;
    dst[2] = color[2] * a + dst[2] * inv;
    dst[3] = a + dst[3] * inv;
}

/// Composite premultiplied `src` over premultiplied `dst`.
#[inline]
fn over_premul(dst: &mut Premul, src: Rgb, alpha: f32) {
    let a = alpha.clamp(0., 1.);
    if a <= 0. {
        return;
    }
    let inv = 1. - a;
    dst[0] = src[0] + dst[0] * inv;
    dst[1] = src[1] + dst[1] * inv;
    dst[2] = src[2] + dst[2] * inv;
    dst[3] = a + dst[3] * inv;
}

#[inline]
fn scale_alpha(pixel: &mut Premul, coverage: f32) {
    let c = coverage.clamp(0., 1.);
    for value in pixel.iter_mut() {
        *value *= c;
    }
}

/// Distance from a pixel centre to the edge of a rounded rectangle. Positive
/// values are inside, negative values outside.
#[inline]
fn rounded_depth(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.);
    let qx = (x - w * 0.5).abs() - (w * 0.5 - r);
    let qy = (y - h * 0.5).abs() - (h * 0.5 - r);
    -(length(qx.max(0.), qy.max(0.)) + qx.max(qy).min(0.) - r)
}

#[inline]
fn rounded_normal(x: f32, y: f32, w: f32, h: f32, radius: f32) -> (f32, f32) {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.);
    let cx = x - w * 0.5;
    let cy = y - h * 0.5;
    let qx = cx.abs() - (w * 0.5 - r);
    let qy = cy.abs() - (h * 0.5 - r);
    let sx = if cx < 0. { -1. } else { 1. };
    let sy = if cy < 0. { -1. } else { 1. };
    if qx > 0. && qy > 0. {
        let len = (qx * qx + qy * qy).sqrt().max(1e-5);
        (sx * qx / len, sy * qy / len)
    } else if qx > qy {
        (sx, 0.)
    } else {
        (0., sy)
    }
}

/// How strongly a rim pixel faces the upper-left light source.
#[inline]
fn lit(normal: (f32, f32)) -> f32 {
    (0.5 - 0.35 * (normal.0 + normal.1)).clamp(0., 1.)
}

/// Two weighted colour clusters split along the cover diagonal.
fn cover_tones(pixels: &[u8]) -> Option<(Rgb, Rgb)> {
    if pixels.len() != EDGE * EDGE * 4 {
        return None;
    }
    let mut top = [0f32; 4];
    let mut bottom = [0f32; 4];
    // A 24 × 24 grid is ample for two large, diffuse colour fields.
    for j in (2..EDGE).step_by(4) {
        for i in (2..EDGE).step_by(4) {
            let offset = (j * EDGE + i) * 4;
            let [b, g, r, a] = pixels[offset..offset + 4].try_into().ok()?;
            if a < 96 {
                continue;
            }
            let af = f32::from(a) / 255.;
            // WinRT artwork is premultiplied; recover straight colour for mixing.
            let (red, green, blue) = (
                (f32::from(r) / af).min(255.),
                (f32::from(g) / af).min(255.),
                (f32::from(b) / af).min(255.),
            );
            let tone = [red, green, blue];
            let high = red.max(green).max(blue);
            let low = red.min(green).min(blue);
            let weight = 0.08 + (high - low) / 255. * 0.75 + chroma(tone) * 0.25;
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

#[inline]
fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// Signed coverage of a round-capped stroke, anti-aliased over one pixel.
fn stroke(x: f32, y: f32, a: (f32, f32), b: (f32, f32), width: f32) -> f32 {
    let (x, y) = (x - a.0, y - a.1);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = ((x * dx + y * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    width * 0.5 + 0.5 - length(x - dx * t, y - dy * t)
}

fn pause(x: f32, y: f32, r: f32) -> f32 {
    stroke(
        x.abs(),
        y,
        (0.36 * r, -0.62 * r),
        (0.36 * r, 0.62 * r),
        (0.30 * r).max(2.0),
    )
}

/// A solid triangle with a vertical base at `base` and its tip on the x axis.
/// `x` and `y` are relative to the glyph centre.
fn triangle(x: f32, y: f32, base: f32, tip: f32, half_height: f32) -> f32 {
    let slope = half_height / (tip - base);
    (x - base).min((tip - x) * slope - y.abs()) + 0.5
}

fn expand(rect: RECT, amount: i32) -> RECT {
    RECT {
        left: rect.left - amount,
        top: rect.top - amount,
        right: rect.right + amount,
        bottom: rect.bottom + amount,
    }
}

/// Blend a premultiplied pixel from `base` toward `out` by `weight`.
#[inline]
fn blend_pixel(base: u32, out: u32, weight: f32) -> u32 {
    if weight >= 1. {
        return out;
    }
    if weight <= 0. {
        return base;
    }
    let mix = |shift: u32| {
        let a = ((base >> shift) & 255) as f32;
        let b = ((out >> shift) & 255) as f32;
        (a + (b - a) * weight + 0.5) as u32
    };
    let alpha = mix(24).min(255);
    let r = mix(16).min(alpha);
    let g = mix(8).min(alpha);
    let b = mix(0).min(alpha);
    (alpha << 24) | (r << 16) | (g << 8) | b
}

pub(super) struct Raster<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
    pub origin: POINT,
    pub dip: f32,
    pub skin: &'a Skin,
    /// Crossfade weight for the layer currently being drawn. The backdrop is
    /// always drawn at full weight; layer shapes and ink use this blend.
    pub blend: f32,
}

impl Raster<'_> {
    /// Visit a content-local rectangle. `sample(x, y, base)` receives pixel
    /// centres local to the rectangle and returns the replacement pixel.
    fn region(&mut self, rect: RECT, sample: impl Fn(f32, f32, u32) -> u32) {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 || self.width == 0 || self.blend <= 0. {
            return;
        }
        let left = rect.left + self.origin.x;
        let top = rect.top + self.origin.y;
        let height = self.pixels.len() / self.width;
        let start_col = left.clamp(0, self.width as i32);
        let end_col = (left + w).clamp(0, self.width as i32);
        let start_row = top.clamp(0, height as i32);
        let end_row = (top + h).clamp(0, height as i32);
        for row in start_row..end_row {
            let y = (row - top) as f32 + 0.5;
            let line = row as usize * self.width;
            for col in start_col..end_col {
                let x = (col - left) as f32 + 0.5;
                let pixel = &mut self.pixels[line + col as usize];
                // A bloom or focus ring must never grow the native hit surface.
                if *pixel != 0 {
                    let base = *pixel;
                    let out = sample(x, y, base);
                    *pixel = blend_pixel(base, out, self.blend);
                }
            }
        }
    }

    fn shade_rounded(
        &mut self,
        rect: RECT,
        radius: f32,
        sample: impl Fn(f32, f32, f32, u32) -> u32,
    ) {
        let w = (rect.right - rect.left) as f32;
        let h = (rect.bottom - rect.top) as f32;
        if w <= 0. || h <= 0. {
            return;
        }
        self.region(rect, |x, y, base| {
            let depth = rounded_depth(x, y, w, h, radius);
            sample(x, y, depth, base)
        });
    }

    fn pill_shade(&mut self, rect: RECT, sample: impl Fn(f32, f32, f32, u32) -> u32) {
        let radius = (rect.bottom - rect.top) as f32 * 0.5;
        self.shade_rounded(rect, radius, sample);
    }

    fn solid_backdrop(&mut self, radius: f32, bg: Rgb) {
        let (w, h) = (self.width as f32, self.height as f32);
        let opaque = store([bg[0], bg[1], bg[2], 1.]);
        self.pixels.fill(opaque);
        // Only the four corners can have partial coverage. Mirror their
        // antialiasing, including fully transparent pixels outside the shell.
        for row in 0..radius.ceil() as usize {
            let y = row as f32 + 0.5;
            for col in 0..radius.ceil() as usize {
                let x = col as f32 + 0.5;
                let depth = rounded_depth(x, y, w, h, radius);
                if depth >= 0.5 {
                    break;
                }
                let a = (depth + 0.5).max(0.);
                let pixel = store([bg[0] * a, bg[1] * a, bg[2] * a, a]);
                for y in [row, self.height - 1 - row] {
                    let offset = y * self.width;
                    self.pixels[offset + col] = pixel;
                    self.pixels[offset + self.width - 1 - col] = pixel;
                }
            }
        }
    }

    pub fn backdrop(&mut self, radius: f32, ambient: Ambient) {
        let radius = radius.clamp(0., self.width.min(self.height) as f32 * 0.5);
        if self.skin.solid_surface() {
            self.solid_backdrop(radius, channels(self.skin.background));
            return;
        }
        self.glass_backdrop::<true>(radius, ambient);
    }

    /// Separate each broad highlight into horizontal and vertical falloff.
    /// This keeps exponentials out of the per-pixel path during resizes.
    fn glass_backdrop<const FAST_INTERIOR: bool>(&mut self, radius: f32, ambient: Ambient) {
        let (w, h) = (self.width as f32, self.height as f32);
        let dip = self.dip;
        let bg = channels(self.skin.background);
        let fg = channels(self.skin.foreground);
        let light = light_theme(self.skin.background);
        let opacity = if light { 0.972 } else { 0.945 };
        let rim_width = (3.5 * dip).max(0.5);
        let primary = ambient.primary_gain;
        let secondary = ambient.secondary_gain;
        let columns: Vec<_> = (0..self.width)
            .map(|x| {
                let u = (x as f32 + 0.5) / w;
                let glow = |centre: f32, extent: f32| (-((u - centre) / extent).powi(2)).exp();
                (
                    glow(0.08, 0.30) * primary,
                    glow(0.92, 0.32) * secondary,
                    glow(0.18, 0.22),
                )
            })
            .collect();
        for (row, line) in self.pixels.chunks_exact_mut(self.width).enumerate() {
            let y = row as f32 + 0.5;
            let v = y / h;
            let base = mix(
                bg,
                fg,
                if light {
                    v * 0.055
                } else {
                    0.015 + 0.042 * (1. - v).powi(2)
                },
            );
            let key = (-3.2 * v * v).exp();
            let fill = (-3.6 * (1. - v).powi(2)).exp();
            let spill = (-8. * v).exp();
            let tint = |(left, right, spot): (f32, f32, f32)| {
                let c = mix(base, ambient.primary, left * key);
                let c = mix(c, ambient.secondary, right * fill);
                mix(c, white(), spill * (0.026 + 0.07 * spot))
            };
            let shade = |col: usize, mut c: Rgb, alpha: f32| {
                let grain = (hash(col as i32, row as i32) - 0.5) * 2.;
                for channel in &mut c {
                    *channel += grain;
                }
                store([c[0] * alpha, c[1] * alpha, c[2] * alpha, alpha])
            };
            // Beyond both the rounded corners and the lit rim, coverage is
            // exactly one. Keep distance and normal evaluation at the edges.
            let edge = radius.max(rim_width).ceil() as usize;
            let (start, end) =
                if FAST_INTERIOR && y.min(h - y) >= rim_width && edge * 2 < self.width {
                    (edge, self.width - edge)
                } else {
                    (0, 0)
                };
            for (i, (pixel, &column)) in line[start..end]
                .iter_mut()
                .zip(&columns[start..end])
                .enumerate()
            {
                *pixel = shade(start + i, tint(column), opacity);
            }
            for col in (0..start).chain(end..self.width) {
                let x = col as f32 + 0.5;
                let depth = rounded_depth(x, y, w, h, radius);
                if depth <= -0.5 {
                    line[col] = 0;
                    continue;
                }
                let mut c = tint(columns[col]);
                if depth < 3.5 * dip {
                    let lightness = lit(rounded_normal(x, y, w, h, radius));
                    let distance = depth / dip;
                    let rim = 1. - smoothstep(0., 1.45, distance);
                    let sheen = 1. - smoothstep(0., 3.5, distance);
                    c = mix(c, white(), sheen * lightness * 0.075);
                    c = mix(
                        c,
                        if light { fg } else { white() },
                        rim * (0.10 + lightness * if light { 0.12 } else { 0.39 }),
                    );
                }
                let alpha = opacity * (depth + 0.5).min(1.);
                line[col] = shade(col, c, alpha);
            }
        }
    }

    /// Draw one glass control: outer liquid glow, keyboard focus ring, body
    /// and specular rim. Interactive states lift the fill and rim.
    pub fn control(
        &mut self,
        rect: RECT,
        kind: ControlKind,
        hot: bool,
        pressed: bool,
        focused: bool,
    ) {
        let w = (rect.right - rect.left) as f32;
        let h = (rect.bottom - rect.top) as f32;
        if w <= 0. || h <= 0. {
            return;
        }
        let dip = self.dip;
        let radius = h * 0.5;
        let light = light_theme(self.skin.background);
        let theme_bg = channels(self.skin.background);
        let accent = channels(self.skin.accent);
        let fg = channels(self.skin.foreground);
        let solid = self.skin.solid_surface();
        if focused {
            let gap = (3.5 * dip).round().max(2.) as i32;
            let ring = expand(rect, gap);
            let rw = (ring.right - ring.left) as f32;
            let rh = (ring.bottom - ring.top) as f32;
            let reach = (3.0 * dip).round().max(2.) as i32;
            let outer = expand(ring, reach);
            let ring_radius = radius + gap as f32;
            let ring_ink = if light { fg } else { mix(fg, white(), 0.55) };
            let ring_w = (1.45 * dip).max(1.5);
            let off_x = (outer.left - ring.left) as f32;
            let off_y = (outer.top - ring.top) as f32;
            self.region(outer, |x, y, base| {
                if base == 0 {
                    return base;
                }
                let lx = x + off_x;
                let ly = y + off_y;
                let depth = rounded_depth(lx, ly, rw, rh, ring_radius);
                let mut d = load(base);
                if depth < 0.5 {
                    let halo = ((depth - 0.5) / (2.2 * dip)).exp() * 0.30;
                    over(&mut d, accent, halo * smoothstep(-reach as f32, 0., depth));
                }
                let band = smoothstep(-0.5, 0.5, depth)
                    * (1. - smoothstep(ring_w - 0.5, ring_w + 0.5, depth));
                over(&mut d, ring_ink, band * 0.96);
                let beyond = (depth - ring_w).max(0.);
                over(
                    &mut d,
                    accent,
                    (-beyond / (1.6 * dip)).exp() * 0.24 * smoothstep(-0.5, 0.5, depth),
                );
                store(d)
            });
        }

        // Glow falls outside the body only; the body pass covers the inside.
        if !solid && matches!(kind, ControlKind::Accent | ControlKind::Prominent) {
            let reach = (8.0 * dip).round().max(6.) as i32;
            let outer = expand(rect, reach);
            let strength = if pressed {
                0.035
            } else if hot {
                0.22
            } else {
                0.09
            };
            let falloff = (2.2 * dip).max(2.);
            let off_x = (outer.left - rect.left) as f32;
            let off_y = (outer.top - rect.top) as f32;
            self.region(outer, |x, y, base| {
                let lx = x + off_x;
                let ly = y + off_y;
                let depth = rounded_depth(lx, ly, w, h, radius);
                // Keep the bloom inside the island silhouette so its corners
                // stay fully transparent for click-through.
                if depth >= 0. || base == 0 {
                    return base;
                }
                let mut d = load(base);
                // `depth` is negative outside the lens, so this decays outward.
                over(&mut d, accent, (depth / falloff).exp() * strength);
                store(d)
            });
        }

        // Keep the centre of each control quiet so icons remain easy to read.
        // Only the perimeter catches the directional light.
        let lift = if pressed {
            0.015
        } else if hot {
            0.10
        } else {
            0.
        };
        let plain_accent = solid || self.skin.on_accent.contrast(self.skin.accent) < 7.;
        self.shade_rounded(rect, radius, |x, y, depth, base| {
            let coverage = (depth + 0.5).clamp(0., 1.);
            if coverage == 0. {
                return base;
            }
            let top = 1. - y / h;
            let mut d = load(base);
            let mut control = d;
            match kind {
                ControlKind::Accent => {
                    let fill = if plain_accent {
                        accent
                    } else {
                        let edge = if pressed { 0.12 } else { 0.07 };
                        let color = mix(accent, theme_bg, edge * (1. - top));
                        mix(color, white(), 0.048 * top * top + lift)
                    };
                    over(&mut control, fill, 1.);
                }
                ControlKind::Clear | ControlKind::Prominent if solid => {
                    over(&mut control, channels(self.skin.surface), 1.);
                }
                ControlKind::Clear | ControlKind::Prominent => {
                    let primary = kind == ControlKind::Prominent;
                    let tone = if primary { mix(fg, accent, 0.42) } else { fg };
                    let amount = if primary {
                        0.135 + 0.09 * top
                    } else {
                        0.038 + 0.045 * top
                    };
                    over(&mut control, tone, amount + lift);
                }
                ControlKind::Disabled => return base,
            }
            if solid && hot {
                // A defined inner edge also works on the white action in
                // Monochrome, where increasing brightness has no effect.
                let edge = if kind == ControlKind::Accent {
                    theme_bg
                } else {
                    fg
                };
                over(
                    &mut control,
                    edge,
                    (1. - smoothstep(0., 2. * dip, depth)) * 0.65,
                );
            } else if !solid && depth < 2.5 * dip {
                let lit = lit(rounded_normal(x, y, w, h, radius));
                let rim = 1. - smoothstep(0., 1.25 * dip, depth);
                let wall = 1. - smoothstep(0., 2.5 * dip, depth);
                over(&mut control, white(), wall * 0.06 * lit);
                over(&mut control, white(), rim * (0.09 + lit * 0.34));
                over(&mut control, [0.; 3], rim * (1. - lit) * 0.21);
            }
            for (out, c) in d.iter_mut().zip(control) {
                *out += (c - *out) * coverage;
            }
            store(d)
        });
    }

    /// A fading glass hairline with a recessed shadow underneath.
    pub fn divider(&mut self, rect: RECT) {
        let dip = self.dip;
        let light = light_theme(self.skin.background);
        let fg = channels(self.skin.foreground);
        let bg = channels(self.skin.background);
        let line_ink = if light { mix(fg, bg, 0.35) } else { fg };
        let thick = 1.;
        let pad = (2.0 * dip).round().max(2.) as i32;
        let outer = RECT {
            left: rect.left,
            top: rect.top - pad,
            right: rect.right,
            bottom: rect.bottom + pad,
        };
        let w = (rect.right - rect.left) as f32;
        let y0 = pad as f32;
        self.region(outer, |x, y, base| {
            let u = (x / w).clamp(0., 1.);
            let fade = (u * PI).sin().powf(0.8);
            let line = smoothstep(y0 - 0.5, y0 + 0.5, y)
                * (1. - smoothstep(y0 + thick - 0.5, y0 + thick + 0.5, y));
            let cast = smoothstep(y0 + thick - 0.5, y0 + thick + 0.5, y)
                * (1. - smoothstep(y0 + thick + 0.5, y0 + thick + 1.5, y));
            let mut d = load(base);
            over(
                &mut d,
                [0., 0., 0.],
                cast * fade * if light { 0.08 } else { 0.22 },
            );
            over(
                &mut d,
                line_ink,
                line * fade * if light { 0.20 } else { 0.19 },
            );
            store(d)
        });
    }

    pub fn artwork(&mut self, rect: RECT, artwork: &Artwork) {
        let dip = self.dip;
        let accent = channels(self.skin.highlight);
        let bg = channels(self.skin.background);
        let w = (rect.right - rect.left) as f32;
        let h = (rect.bottom - rect.top) as f32;
        let side = w.min(h);
        if side <= 0. {
            return;
        }
        match artwork {
            Artwork::Cover(pixels) if pixels.len() == EDGE * EDGE * 4 => {
                let radius = side * 0.29;
                self.shade_rounded(rect, radius, |x, y, depth, base| {
                    let coverage = (depth + 0.5).clamp(0., 1.);
                    if coverage <= 0. {
                        return base;
                    }
                    let u = (x / w).clamp(0., 1.);
                    let v = (y / h).clamp(0., 1.);
                    let normal = rounded_normal(x, y, w, h, radius);
                    let lit = lit(normal);
                    // Bilinear sample of the premultiplied WinRT pixels.
                    let at = |p: f32| (p * EDGE as f32 - 0.5).clamp(0., (EDGE - 1) as f32);
                    let (sx, sy) = (at(u), at(v));
                    let (iu, iv) = (sx as usize, sy as usize);
                    let sample = |i: usize, j: usize| -> Premul {
                        let offset = (j.min(EDGE - 1) * EDGE + i.min(EDGE - 1)) * 4;
                        let [b, g, red, a] = pixels[offset..offset + 4].try_into().unwrap();
                        [
                            f32::from(red),
                            f32::from(g),
                            f32::from(b),
                            f32::from(a) / 255.,
                        ]
                    };
                    let line = |row: usize| -> Premul {
                        let (p, q) = (sample(iu, row), sample(iu + 1, row));
                        let t = sx.fract();
                        [
                            p[0] + (q[0] - p[0]) * t,
                            p[1] + (q[1] - p[1]) * t,
                            p[2] + (q[2] - p[2]) * t,
                            p[3] + (q[3] - p[3]) * t,
                        ]
                    };
                    let (top, bottom) = (line(iv), line(iv + 1));
                    let t = sy.fract();
                    let mut g: Premul = [0.; 4];
                    over_premul(
                        &mut g,
                        [
                            top[0] + (bottom[0] - top[0]) * t,
                            top[1] + (bottom[1] - top[1]) * t,
                            top[2] + (bottom[2] - top[2]) * t,
                        ],
                        top[3] + (bottom[3] - top[3]) * t,
                    );
                    // Glass lamination over the cover: sheen, depth, rim.
                    let sheen = (-((u - 0.28) / 0.36).powi(2) - ((v - 0.12) / 0.25).powi(2)).exp()
                        * 0.17
                        + (1. - smoothstep(0., 0.42, v)) * 0.05;
                    over(&mut g, white(), sheen);
                    over(&mut g, [0., 0., 0.], smoothstep(0.62, 1., v) * 0.16);
                    over(
                        &mut g,
                        [0., 0., 0.],
                        (1. - smoothstep(0., 4.0 * dip, depth)) * (1. - lit) * 0.26,
                    );
                    over(
                        &mut g,
                        mix(accent, white(), 0.6),
                        (1. - smoothstep(0.3 * dip, 3.2 * dip, depth)) * lit * 0.09,
                    );
                    let key = (1. - smoothstep(0., 1.55 * dip, depth)).powf(1.3);
                    over(
                        &mut g,
                        mix([0., 0., 0.], white(), 0.32 + 0.68 * lit),
                        key * (0.20 + 0.56 * lit),
                    );
                    over(
                        &mut g,
                        white(),
                        (-((depth - 2.4 * dip) / (0.55 * dip)).powi(2)).exp() * lit.powi(2) * 0.10,
                    );
                    scale_alpha(&mut g, coverage);
                    let mut d = load(base);
                    over_premul(&mut d, [g[0], g[1], g[2]], g[3]);
                    store(d)
                });
            }
            _ => {
                // A glass vinyl disc with concentric grooves, two reflections
                // and an accent label. The halo lives just outside the disc.
                let reach = (4.0 * dip).round().max(3.) as i32;
                let outer = expand(rect, reach);
                let radius = side * 0.5;
                let off_x = (outer.left - rect.left) as f32;
                let off_y = (outer.top - rect.top) as f32;
                self.region(outer, |px, py, base| {
                    let x = px + off_x;
                    let y = py + off_y;
                    let cx = x - w * 0.5;
                    let cy = y - h * 0.5;
                    let dist = (cx * cx + cy * cy).sqrt();
                    let depth = radius - dist;
                    let coverage = (depth + 0.5).clamp(0., 1.);
                    let mut d = load(base);
                    if coverage <= 0. {
                        if dist < radius + reach as f32 {
                            over(
                                &mut d,
                                accent,
                                (-(dist - radius) / (2.4 * dip)).exp() * 0.20,
                            );
                            return store(d);
                        }
                        return base;
                    }
                    let nx = cx / radius.max(1.);
                    let ny = cy / radius.max(1.);
                    let lit = (0.5 - 0.35 * (nx + ny)).clamp(0., 1.);
                    let mut g: Premul = [0.; 4];
                    let reflection = (1. - (0.82 * cx + 0.57 * cy).abs() / radius * 2.).max(0.);
                    let groove = (dist * 2.9).cos() * 0.045;
                    let body = mix(
                        mix(bg, [0., 0., 0.], 0.30),
                        accent,
                        (0.10 + reflection * reflection * 0.30 + groove).clamp(0., 1.),
                    );
                    over(&mut g, body, 1.);
                    let counter = (1. - (-0.55 * cx + 0.83 * cy).abs() / radius * 2.).max(0.);
                    over(&mut g, mix(accent, white(), 0.55), counter * counter * 0.11);
                    // Rim, label, spindle hole and lamination.
                    over(
                        &mut g,
                        mix(accent, white(), 0.25),
                        (1. - smoothstep(0., 2.0 * dip, depth)) * (0.30 + 0.38 * lit),
                    );
                    let label = (0.395 * radius - dist + 0.5).clamp(0., 1.);
                    over(&mut g, mix(accent, white(), 0.10), label);
                    over(&mut g, white(), label * reflection * 0.20);
                    let label_edge = 1. - smoothstep(0.5, 1.5 * dip, (dist - 0.395 * radius).abs());
                    over(
                        &mut g,
                        mix(bg, [0., 0., 0.], 0.3),
                        label_edge.clamp(0., 1.) * 0.30,
                    );
                    over(&mut g, bg, (0.105 * radius - dist + 0.5).clamp(0., 1.));
                    let spindle = 1. - smoothstep(0.4, 1.4 * dip, (dist - 0.105 * radius).abs());
                    over(&mut g, accent, spindle.clamp(0., 1.) * 0.55);
                    over(
                        &mut g,
                        [0., 0., 0.],
                        (1. - smoothstep(0., 5.0 * dip, depth)) * (1. - lit) * 0.24,
                    );
                    let key = (1. - smoothstep(0., 1.5 * dip, depth)).powf(1.3);
                    over(
                        &mut g,
                        mix([0., 0., 0.], white(), 0.30 + 0.70 * lit),
                        key * (0.18 + 0.62 * lit.powf(1.15)),
                    );
                    over(
                        &mut g,
                        white(),
                        (-((depth - 2.7 * dip) / (0.6 * dip)).powi(2)).exp() * lit.powi(2) * 0.12,
                    );
                    scale_alpha(&mut g, coverage);
                    over_premul(&mut d, [g[0], g[1], g[2]], g[3]);
                    store(d)
                });
            }
        }
    }

    /// Play/pause/skip glyphs with a soft cast shadow so they sit above the
    /// glass lens instead of looking printed onto it.
    pub fn transport(&mut self, rect: RECT, command: Transport, color: Color) {
        let ink = channels(color);
        let dip = self.dip;
        let r = (rect.right - rect.left).min(rect.bottom - rect.top) as f32 * 0.5;
        let glyph = move |x: f32, y: f32| -> f32 {
            match command {
                Transport::Pause => pause(x, y, r),
                Transport::Play => triangle(x, y, -0.46 * r, 0.66 * r, 0.62 * r),
                Transport::Next | Transport::Previous => {
                    let x = if command == Transport::Next { x } else { -x };
                    let arrow = triangle(x, y, -0.64 * r, 0.30 * r, 0.58 * r);
                    let bar = stroke(
                        x,
                        y,
                        (0.64 * r, -0.62 * r),
                        (0.64 * r, 0.62 * r),
                        (0.24 * r).max(1.8),
                    );
                    arrow.max(bar)
                }
            }
        };
        self.pill_shade(rect, |x, y, _depth, base| {
            let (x, y) = (x - r, y - r);
            let fill = glyph(x, y);
            let shadow = glyph(x, y - 0.75 * dip) * 0.32;
            let mut d = load(base);
            over(&mut d, [0., 0., 0.], shadow);
            over(&mut d, ink, fill);
            store(d)
        });
    }

    pub fn symbol(&mut self, rect: RECT, symbol: Symbol) {
        let accent = channels(self.skin.highlight);
        let track = mix(
            channels(self.skin.background),
            channels(self.skin.foreground),
            0.32,
        );
        let ink = channels(self.skin.foreground);
        let dip = self.dip;
        let r = (rect.right - rect.left).min(rect.bottom - rect.top) as f32 * 0.5;
        self.pill_shade(rect, |x, y, _depth, base| {
            let (x, y) = (x - r, y - r);
            let mut d = load(base);
            match symbol {
                Symbol::Signal => {
                    let bars = |px: f32, py: f32| -> f32 {
                        let col = (px / (r * 0.43)).round().clamp(-2., 2.);
                        let height = [0.14, 0.45, 0.76, 0.33, 0.08][(col as i32 + 2) as usize] * r;
                        let dx = px - col * r * 0.43;
                        let width = (0.14 * r).max(1.05);
                        width + 0.5 - length(dx, (py.abs() - height).max(0.))
                    };
                    over(&mut d, [0., 0., 0.], bars(x, y - 0.65 * dip) * 0.30);
                    over(&mut d, accent, bars(x, y));
                }
                Symbol::Check => {
                    let a = (-0.69 * r, 0.);
                    let b = (-0.2 * r, 0.48 * r);
                    let c = (0.72 * r, -0.5 * r);
                    let w = (0.25 * r).max(1.9);
                    let check = |px: f32, py: f32, extra: f32| -> f32 {
                        stroke(px, py, a, b, w + extra)
                            .max(stroke(px, py, b, c, w + extra))
                            .clamp(0., 1.)
                    };
                    over(&mut d, accent, check(x, y, 2.6 * dip) * 0.20);
                    over(&mut d, [0., 0., 0.], check(x, y - 0.7 * dip, 0.) * 0.30);
                    over(&mut d, accent, check(x, y, 0.));
                }
                Symbol::Timer(timer) => {
                    let dist = length(x, y);
                    let width = (0.17 * r).max(1.75);
                    let band = |d: f32, outer: f32, thickness: f32| -> f32 {
                        let inner = outer - thickness;
                        (d - inner + 0.5).clamp(0., 1.) * (outer - d + 0.5).clamp(0., 1.)
                    };
                    let remaining =
                        timer.map_or(1., |t| t.seconds as f32 / t.total_seconds.max(1) as f32);
                    let progress = |px: f32, py: f32| -> f32 {
                        if remaining >= 1. {
                            1.
                        } else if remaining <= 0. {
                            0.
                        } else {
                            let angle = px.atan2(-py).rem_euclid(TAU);
                            ((TAU * remaining - angle) * r + 0.5).clamp(0., 1.)
                        }
                    };
                    // Coloured bloom, recessed groove, then the bright arc.
                    let bloom = band(dist, r + 1.1 * dip, width + 2.1 * dip);
                    over(&mut d, accent, bloom * progress(x, y) * 0.22);
                    over(
                        &mut d,
                        [0., 0., 0.],
                        band(dist, r, width) * (1. - progress(x, y)) * 0.25,
                    );
                    over(&mut d, track, band(dist, r, width) * 0.92);
                    over(&mut d, accent, band(dist, r, width) * progress(x, y));
                    let mark =
                        |px: f32, py: f32| -> f32 {
                            if timer.is_some_and(|t| t.paused) {
                                pause(px, py, r * 0.49)
                            } else {
                                let w = (0.12 * r).max(1.35);
                                let hands = stroke(px, py, (0., -0.48 * r), (0., 0.), w)
                                    .max(stroke(px, py, (0., 0.), (0.32 * r, 0.17 * r), w));
                                hands.max((0.13 * r).max(1.15) + 0.5 - length(px, py))
                            }
                        };
                    over(&mut d, [0., 0., 0.], mark(x, y - 0.55 * dip) * 0.32);
                    over(&mut d, ink, mark(x, y));
                }
            }
            store(d)
        });
    }

    /// Composite a GDI-rendered white-on-black coverage mask in a chosen ink.
    /// `shadow` adds a one-pixel drop below the glyphs for legibility.
    pub fn ink(&mut self, mask: &[u32], mask_width: usize, rect: RECT, color: Color, shadow: f32) {
        if self.blend <= 0. || mask_width == 0 || mask.len() < self.width * self.height {
            return;
        }
        let ink = channels(color);
        let offset = ((self.dip * 0.8).round() as i32).max(1);
        let left = rect.left + self.origin.x;
        let top = rect.top + self.origin.y;
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        let height = self.height.min(self.pixels.len() / self.width) as i32;
        let start_col = left.clamp(0, self.width as i32);
        let end_col = (left + w).clamp(0, self.width as i32);
        let start_row = top.clamp(0, height);
        let end_row = (top + h).clamp(0, height);
        for row in start_row..end_row {
            let line = row as usize * self.width;
            for col in start_col..end_col {
                let m = row as usize * mask_width + col as usize;
                let coverage = (mask[m] & 255) as f32 / 255.;
                let cast = if shadow > 0. && row >= offset {
                    let above = (row - offset) as usize * mask_width + col as usize;
                    (mask[above] & 255) as f32 / 255. * shadow
                } else {
                    0.
                };
                if coverage <= 0. && cast <= 0. {
                    continue;
                }
                let base = self.pixels[line + col as usize];
                if base == 0 {
                    continue;
                }
                let mut d = load(base);
                over(&mut d, [0., 0., 0.], cast);
                over(&mut d, ink, coverage);
                self.pixels[line + col as usize] = blend_pixel(base, store(d), self.blend);
            }
        }
    }
}

#[test]
fn scanlines_match_per_pixel_coverage_and_tint() {
    use crate::skin::Preset;

    let mut solid = Skin::parse(Preset::Monochrome.source()).unwrap();
    solid.background = Color(0x354761);
    solid.foreground = Color(0xaaaabe);
    assert!(solid.solid_surface());
    let mut light = Skin::default();
    std::mem::swap(&mut light.background, &mut light.foreground);
    for skin in [solid, Skin::default(), light] {
        for (width, height, dip) in [(17, 9, 1.), (120, 35, 1.25), (558, 216, 1.5)] {
            for radius in [0., 3., 14.5, 32.] {
                let mut pixels = vec![0xdeadbeef; width * height];
                let mut raster = Raster {
                    pixels: &mut pixels,
                    width,
                    height,
                    dip,
                    skin: &skin,
                    origin: POINT::default(),
                    blend: 1.,
                };
                let ambient = Ambient::new(None, &skin);
                raster.backdrop(radius, ambient);
                let actual = raster.pixels.to_vec();
                if skin.solid_surface() {
                    let [r, g, b] = channels(skin.background);
                    for (i, pixel) in raster.pixels.iter_mut().enumerate() {
                        let x = (i % width) as f32 + 0.5;
                        let y = (i / width) as f32 + 0.5;
                        let depth = rounded_depth(x, y, width as f32, height as f32, radius);
                        let a = (depth + 0.5).clamp(0., 1.);
                        *pixel = store([r * a, g * a, b * a, a]);
                    }
                } else {
                    raster.glass_backdrop::<false>(radius, ambient);
                }
                assert!(actual == raster.pixels, "{width}×{height}, radius {radius}");
            }
        }
    }
}
