//! Organic signed-distance-field geometry and surface-tension morphing for `--liquid`.
use crate::skin::Skin;

use super::types::{BubbleAssignment, FRect, MotionSnapshot, SdfSample, SurfaceSpec};

const INTERIOR_SPAN_EPS: f32 = 1.0e-3;
const ROW_BOUNDS_EPS: f32 = 1.0e-4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InteriorSpans {
    pub primary: Option<(f32, f32)>,
    pub secondary: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct RoundedBox {
    cx: f32,
    cy: f32,
    hx: f32,
    hy: f32,
    r: f32,
}

impl RoundedBox {
    fn from_spec(spec: SurfaceSpec, corner_curvature: f32) -> Option<Self> {
        if spec.rect.w <= 0.05 || spec.rect.h <= 0.05 {
            return None;
        }
        let hx = spec.rect.w * 0.5;
        let hy = spec.rect.h * 0.5;
        let min_half = hx.min(hy);
        let r = (spec.corner_radius.max(0.0) * corner_curvature.clamp(0.0, 1.0)).min(min_half);
        Some(Self {
            cx: spec.rect.x + hx,
            cy: spec.rect.y + hy,
            hx,
            hy,
            r,
        })
    }

    #[inline]
    fn min_dim(self) -> f32 {
        (self.hx.min(self.hy)) * 2.0
    }

    #[inline]
    fn rect(self) -> FRect {
        FRect::new(
            self.cx - self.hx,
            self.cy - self.hy,
            self.hx * 2.0,
            self.hy * 2.0,
        )
    }

    /// Exact signed distance and analytical unit gradient for a rounded box.
    #[inline]
    fn eval(self, x: f32, y: f32) -> (f32, [f32; 2]) {
        let dx = x - self.cx;
        let dy = y - self.cy;
        let sx = if dx < 0.0 { -1.0 } else { 1.0 };
        let sy = if dy < 0.0 { -1.0 } else { 1.0 };

        let qx = dx.abs() - (self.hx - self.r);
        let qy = dy.abs() - (self.hy - self.r);

        if qx > 0.0 && qy > 0.0 {
            let len = (qx * qx + qy * qy).sqrt();
            if len > 1e-6 {
                let inv = 1.0 / len;
                (len - self.r, [sx * qx * inv, sy * qy * inv])
            } else {
                (
                    -self.r,
                    [
                        sx * std::f32::consts::FRAC_1_SQRT_2,
                        sy * std::f32::consts::FRAC_1_SQRT_2,
                    ],
                )
            }
        } else if qx > qy {
            (qx - self.r, [sx, 0.0])
        } else {
            (qy - self.r, [0.0, sy])
        }
    }

    /// Exact signed distance without computing or normalizing gradients.
    #[inline]
    fn eval_distance(self, x: f32, y: f32) -> f32 {
        let qx = (x - self.cx).abs() - (self.hx - self.r);
        let qy = (y - self.cy).abs() - (self.hy - self.r);
        if qx > 0.0 && qy > 0.0 {
            let len = (qx * qx + qy * qy).sqrt();
            if len > 1e-6 { len - self.r } else { -self.r }
        } else {
            qx.max(qy) - self.r
        }
    }

    #[inline]
    fn raw_interior_span_x(self, y_dip: f32, min_depth: f32) -> Option<(f32, f32)> {
        let min_depth = min_depth.max(0.0);
        let dy = (y_dip - self.cy).abs();
        if dy > self.hy - min_depth - INTERIOR_SPAN_EPS {
            return None;
        }
        let margin_x = if dy <= self.hy - self.r {
            min_depth + INTERIOR_SPAN_EPS
        } else if self.r > min_depth {
            let qy = dy - (self.hy - self.r);
            let rem = ((self.r - min_depth).powi(2) - qy * qy).max(0.0).sqrt();
            self.r - rem + INTERIOR_SPAN_EPS
        } else {
            return None;
        };
        if self.hx <= margin_x {
            return None;
        }
        let left = self.cx - (self.hx - margin_x);
        let right = self.cx + (self.hx - margin_x);
        (left < right).then_some((left, right))
    }

    #[inline]
    fn row_bounds_x(self, y_dip: f32, margin: f32) -> Option<(f32, f32)> {
        let m = margin.max(0.0) + ROW_BOUNDS_EPS;
        let dy = (y_dip - self.cy).abs();
        if dy > self.hy + m {
            return None;
        }
        let half_w = if dy <= self.hy - self.r {
            self.hx + m
        } else {
            let qy = dy - (self.hy - self.r);
            let outer_r = self.r + m;
            let ext = (outer_r * outer_r - qy * qy).max(0.0).sqrt();
            (self.hx - self.r) + ext
        };
        Some((self.cx - half_w, self.cx + half_w))
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    if (edge1 - edge0).abs() <= 1e-6 {
        return if value >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Polynomial smooth minimum returning `(smin_distance, blend_h)` where `blend_h`
/// is `1.0` when `d1` dominates (`d1 <= d2 - k`) and `0.0` when `d2` dominates.
/// Its exact partial derivatives are `∂smin/∂d1 = h` and `∂smin/∂d2 = 1.0 - h`.
#[inline]
fn smin_poly(d1: f32, d2: f32, k: f32) -> (f32, f32) {
    if k <= 1e-5 {
        let h = if d1 <= d2 { 1.0 } else { 0.0 };
        return (d1.min(d2), h);
    }
    let h = (0.5 + 0.5 * (d2 - d1) / k).clamp(0.0, 1.0);
    let d = d2 + (d1 - d2) * h - k * h * (1.0 - h);
    (d, h)
}

/// Surface-tension neck envelope across bubble separation `[0.0, 1.0]`:
/// zero when fully merged (`0.0`) so overlapping pills never bulge, peaks during
/// active split stretch (`0.2..=0.65`), and tapers smoothly to `0.0` over
/// `0.65..=0.90` so the liquid bridge pinches off cleanly before full separation.
#[inline]
fn tension_envelope(separation: f32) -> f32 {
    let sep = separation.clamp(0.0, 1.0);
    let rise = smoothstep(0.0, 0.20, sep);
    let fall = 1.0 - smoothstep(0.65, 0.90, sep);
    rise * fall
}

#[inline]
fn union_bulge_pad(edge_gap: f32, k: f32) -> f32 {
    if k > 1e-5 && edge_gap < k {
        let rem = k - edge_gap;
        (rem * rem) / (4.0 * k)
    } else {
        0.0
    }
}

#[inline]
fn clamp_span_against(
    span: (f32, f32),
    self_cx: f32,
    y_dip: f32,
    other: RoundedBox,
    k: f32,
    min_depth: f32,
) -> Option<(f32, f32)> {
    let gap_clamp = (k - min_depth.max(0.0)).max(0.0) + INTERIOR_SPAN_EPS;
    if (y_dip - other.cy).abs() >= other.hy + gap_clamp {
        return Some(span);
    }
    let (mut left, mut right) = span;
    if self_cx <= other.cx {
        right = right.min(other.cx - other.hx - gap_clamp);
    } else {
        left = left.max(other.cx + other.hx + gap_clamp);
    }
    (left < right).then_some((left, right))
}

#[inline]
fn union_span(a: Option<(f32, f32)>, b: Option<(f32, f32)>) -> Option<(f32, f32)> {
    match (a, b) {
        (Some((al, ar)), Some((bl, br))) => Some((al.min(bl), ar.max(br))),
        (Some(s), None) | (None, Some(s)) => Some(s),
        (None, None) => None,
    }
}

#[inline]
fn intersect_span(a: Option<(f32, f32)>, b: Option<(f32, f32)>) -> Option<(f32, f32)> {
    let ((al, ar), (bl, br)) = (a?, b?);
    let l = al.max(bl);
    let r = ar.min(br);
    (l < r).then_some((l, r))
}

/// Analytical C1-continuous SDF describing single or dual-bubble liquid island geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SdfShape {
    visible: bool,
    primary: RoundedBox,
    secondary: Option<RoundedBox>,
    k: f32,
}

impl SdfShape {
    pub fn from_snapshot(snap: &MotionSnapshot, skin: &Skin) -> Self {
        let curvature = skin.geometry.corner_curvature.clamp(0.0, 1.0);
        let primary = RoundedBox::from_spec(snap.primary, curvature);
        let secondary = snap
            .secondary
            .and_then(|sec| RoundedBox::from_spec(sec, curvature));

        let (visible, primary, secondary) = match (snap.visible, primary, secondary) {
            (false, _, _) => (false, RoundedBox::default(), None),
            (true, Some(p), s) => (true, p, s),
            (true, None, Some(s)) => (true, s, None),
            (true, None, None) => (false, RoundedBox::default(), None),
        };

        let k = if let Some(sec) = secondary {
            let min_dim = primary.min_dim().min(sec.min_dim());
            let tension = snap.surface_tension.clamp(0.0, 1.0);
            tension * (min_dim * 0.65) * tension_envelope(snap.bubble_separation)
        } else {
            0.0
        };

        Self {
            visible,
            primary,
            secondary,
            k,
        }
    }

    pub fn bounding_dip(&self, margin_dip: f32) -> FRect {
        if !self.visible {
            return FRect::default();
        }
        let m = margin_dip.max(0.0);
        let p = self.primary.rect();
        let Some(sec) = self.secondary else {
            return FRect::new(p.x - m, p.y - m, p.w + m * 2.0, p.h + m * 2.0);
        };
        let s = sec.rect();
        let min_x = p.x.min(s.x);
        let min_y = p.y.min(s.y);
        let max_x = p.right().max(s.right());
        let max_y = p.bottom().max(s.bottom());

        let pad_l = union_bulge_pad((p.x - s.x).abs(), self.k);
        let pad_t = union_bulge_pad((p.y - s.y).abs(), self.k);
        let pad_r = union_bulge_pad((p.right() - s.right()).abs(), self.k);
        let pad_b = union_bulge_pad((p.bottom() - s.bottom()).abs(), self.k);

        let left = min_x - pad_l - m;
        let top = min_y - pad_t - m;
        let right = max_x + pad_r + m;
        let bottom = max_y + pad_b + m;
        FRect::new(left, top, right - left, bottom - top)
    }

    /// Returns disjoint horizontal DIP intervals inside `primary` (`primary_weight == 1.0`)
    /// and `secondary` (`secondary_weight == 1.0`) where `eval(x, y).distance <= -min_depth`.
    pub fn interior_spans_x(&self, y_dip: f32, min_depth: f32) -> InteriorSpans {
        if !self.visible {
            return InteriorSpans::default();
        }
        let raw_p = self.primary.raw_interior_span_x(y_dip, min_depth);
        let Some(sec) = self.secondary else {
            return InteriorSpans {
                primary: raw_p,
                secondary: None,
            };
        };
        let raw_s = sec.raw_interior_span_x(y_dip, min_depth);
        InteriorSpans {
            primary: raw_p.and_then(|s| {
                clamp_span_against(s, self.primary.cx, y_dip, sec, self.k, min_depth)
            }),
            secondary: raw_s.and_then(|s| {
                clamp_span_against(s, sec.cx, y_dip, self.primary, self.k, min_depth)
            }),
        }
    }

    /// Horizontal DIP interval inside the primary bubble where `eval(x, y).distance <= -min_depth`,
    /// `primary_weight == 1.0`, and `secondary_weight == 0.0`.
    #[inline]
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn single_interior_span_x(&self, y_dip: f32, min_depth: f32) -> Option<(f32, f32)> {
        self.interior_spans_x(y_dip, min_depth).primary
    }

    /// Signed distance only (`< 0` inside, `> 0` outside) without normalizing gradients.
    #[inline]
    pub fn eval_distance(&self, x_dip: f32, y_dip: f32) -> f32 {
        if !self.visible {
            return 1.0e6;
        }
        let d1 = self.primary.eval_distance(x_dip, y_dip);
        let Some(sec) = self.secondary else {
            return d1;
        };
        let d2 = sec.eval_distance(x_dip, y_dip);
        smin_poly(d1, d2, self.k).0
    }

    /// Combined active row bounding X interval across primary/secondary/bridge for pruning.
    pub fn active_row_x_bounds(&self, y_dip: f32, margin_dip: f32) -> Option<(f32, f32)> {
        if !self.visible {
            return None;
        }
        let m = margin_dip.max(0.0);
        let span_p = self.primary.row_bounds_x(y_dip, m);
        let Some(sec) = self.secondary else {
            return span_p;
        };
        let span_s = sec.row_bounds_x(y_dip, m);
        let combined = union_span(span_p, span_s);
        if self.k <= 1e-5 {
            return combined;
        }
        // Outside either box, smin_poly(d1, d2, k) <= m requires both d1, d2 < m + k
        // and min(d1, d2) <= m + 0.25 * k.
        let bridge_k = intersect_span(
            self.primary.row_bounds_x(y_dip, m + self.k),
            sec.row_bounds_x(y_dip, m + self.k),
        );
        let bridge_q = union_span(
            self.primary.row_bounds_x(y_dip, m + 0.25 * self.k),
            sec.row_bounds_x(y_dip, m + 0.25 * self.k),
        );
        union_span(combined, intersect_span(bridge_k, bridge_q))
    }

    pub fn eval(&self, x_dip: f32, y_dip: f32) -> SdfSample {
        if !self.visible {
            return SdfSample {
                distance: 1.0e6,
                normal: [0.0, -1.0],
                primary_weight: 0.0,
                secondary_weight: 0.0,
            };
        }
        let (d1, g1) = self.primary.eval(x_dip, y_dip);
        let Some(sec) = self.secondary else {
            return SdfSample {
                distance: d1,
                normal: g1,
                primary_weight: 1.0,
                secondary_weight: 0.0,
            };
        };

        let (d2, g2) = sec.eval(x_dip, y_dip);
        let (distance, h) = smin_poly(d1, d2, self.k);
        let w1 = h;
        let w2 = 1.0 - h;
        let gx = w1 * g1[0] + w2 * g2[0];
        let gy = w1 * g1[1] + w2 * g2[1];
        let len2 = gx * gx + gy * gy;
        let normal = if len2 > 1.0e-12 {
            let inv = len2.sqrt().recip();
            [gx * inv, gy * inv]
        } else if d1 <= d2 {
            g1
        } else {
            g2
        };

        SdfSample {
            distance,
            normal,
            primary_weight: w1,
            secondary_weight: w2,
        }
    }

    pub fn hit_surface(&self, x_dip: f32, y_dip: f32) -> Option<BubbleAssignment> {
        if !self.visible {
            return None;
        }
        let sample = self.eval(x_dip, y_dip);
        if sample.distance > 0.0 {
            return None;
        }
        if self.secondary.is_some() && sample.secondary_weight > sample.primary_weight {
            Some(BubbleAssignment::Secondary)
        } else {
            Some(BubbleAssignment::Primary)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot_with(
        primary: SurfaceSpec,
        secondary: Option<SurfaceSpec>,
        separation: f32,
        surface_tension: f32,
    ) -> MotionSnapshot {
        MotionSnapshot {
            visible: true,
            primary,
            secondary,
            bubble_separation: separation,
            surface_tension,
            hover_ack: 0.0,
            proximity_glow: 0.0,
            highlight_intensity: 0.0,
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

    #[test]
    fn single_capsule_and_corner_curvature_blend_smoothly() {
        let mut skin = Skin::default();
        skin.geometry.corner_curvature = 1.0;
        let capsule = SurfaceSpec {
            rect: FRect::new(-72.0, 0.0, 144.0, 36.0),
            corner_radius: 18.0,
        };
        let snap = snapshot_with(capsule, None, 0.0, 0.65);
        let shape = SdfShape::from_snapshot(&snap, &skin);

        assert!((shape.eval(0.0, 18.0).distance + 18.0).abs() < 1e-4);
        assert!(shape.eval(0.0, 0.0).distance.abs() < 1e-4);
        assert!(shape.eval(72.0, 18.0).distance.abs() < 1e-4);
        assert!(shape.eval(72.0, 0.0).distance > 7.0);
        assert_eq!(
            shape.hit_surface(0.0, 18.0),
            Some(BubbleAssignment::Primary)
        );
        assert_eq!(shape.hit_surface(72.0, 0.0), None);

        // Sweeping corner_curvature smoothly varies corner distance without jumps.
        let mut prev_dist = f32::NEG_INFINITY;
        for step in 0..=10 {
            skin.geometry.corner_curvature = step as f32 / 10.0;
            let rounded = SdfShape::from_snapshot(&snap, &skin);
            let d = rounded.eval(71.5, 0.5).distance;
            assert!(
                d >= prev_dist - 1e-5,
                "corner distance should grow monotonically with curvature: {prev_dist} -> {d}"
            );
            prev_dist = d;
        }
        skin.geometry.corner_curvature = 0.0;
        assert!(
            SdfShape::from_snapshot(&snap, &skin)
                .eval(71.5, 0.5)
                .distance
                < 0.0
        );
        skin.geometry.corner_curvature = 1.0;
        assert!(
            SdfShape::from_snapshot(&snap, &skin)
                .eval(71.5, 0.5)
                .distance
                > 0.0
        );
    }

    #[test]
    fn smooth_union_forms_liquid_bridge_and_pinches_off_cleanly() {
        let mut skin = Skin::default();
        skin.geometry.corner_curvature = 1.0;
        let primary = SurfaceSpec {
            rect: FRect::new(-100.0, 0.0, 120.0, 36.0),
            corner_radius: 18.0,
        };
        // Positioned 8 DIP to the right of primary so bridge forms at peak tension
        // and pinches off completely when k tapers to zero.
        let secondary = SurfaceSpec {
            rect: FRect::new(28.0, 0.0, 36.0, 36.0),
            corner_radius: 18.0,
        };
        let bridge_point = (24.0, 18.0);

        let mid_snap = snapshot_with(primary, Some(secondary), 0.45, 0.75);
        let mid_shape = SdfShape::from_snapshot(&mid_snap, &skin);
        let mid_eval = mid_shape.eval(bridge_point.0, bridge_point.1);
        assert!(
            mid_eval.distance < 0.0,
            "liquid bridge should connect bubbles at separation 0.45 (d={})",
            mid_eval.distance
        );
        assert!((mid_eval.primary_weight - 0.5).abs() < 1e-4);
        assert!((mid_eval.secondary_weight - 0.5).abs() < 1e-4);

        let mut prev_k = 0.0f32;
        let mut saw_peak = false;
        for step in 0..=40 {
            let sep = step as f32 / 40.0;
            let snap = snapshot_with(primary, Some(secondary), sep, 0.75);
            let shape = SdfShape::from_snapshot(&snap, &skin);
            if (0.20..=0.65).contains(&sep) {
                assert!(
                    shape.k > 10.0,
                    "peak k expected at sep={sep}, got {}",
                    shape.k
                );
                saw_peak = true;
            }
            if sep >= 0.90 {
                assert!(
                    shape.k.abs() < 1e-5,
                    "k should vanish by sep=0.90, got {}",
                    shape.k
                );
                assert!(
                    shape.eval(bridge_point.0, bridge_point.1).distance > 3.5,
                    "bridge should be pinched off at sep={sep}"
                );
            }
            if step > 0 {
                assert!(
                    (shape.k - prev_k).abs() < 4.5,
                    "k must vary smoothly across separation steps ({prev_k} -> {})",
                    shape.k
                );
            }
            prev_k = shape.k;
        }
        assert!(saw_peak);

        // At separation == 0.0 when secondary overlaps primary's cap, k == 0 prevents bulge.
        let overlapped = SurfaceSpec {
            rect: FRect::new(-16.0, 0.0, 36.0, 36.0),
            corner_radius: 18.0,
        };
        let merged =
            SdfShape::from_snapshot(&snapshot_with(primary, Some(overlapped), 0.0, 0.8), &skin);
        assert!(merged.eval(20.0, 18.0).distance.abs() < 1e-4);
    }

    #[test]
    fn analytical_gradient_is_unit_length_c1_and_symmetric() {
        let mut skin = Skin::default();
        skin.geometry.corner_curvature = 1.0;
        let left = SurfaceSpec {
            rect: FRect::new(-64.0, 0.0, 60.0, 36.0),
            corner_radius: 18.0,
        };
        let right = SurfaceSpec {
            rect: FRect::new(4.0, 0.0, 60.0, 36.0),
            corner_radius: 18.0,
        };
        let snap = snapshot_with(left, Some(right), 0.42, 0.8);
        let shape = SdfShape::from_snapshot(&snap, &skin);

        let eps = 1e-3;
        for iy in -4..=22 {
            let y = iy as f32 * 2.0 + 0.37;
            for ix in -35..=35 {
                let x = ix as f32 * 2.0 + 0.19;
                let s = shape.eval(x, y);
                let norm_len = (s.normal[0] * s.normal[0] + s.normal[1] * s.normal[1]).sqrt();
                assert!(
                    (norm_len - 1.0).abs() < 1e-4,
                    "gradient not unit length at ({x}, {y}): {norm_len}"
                );
                assert!((s.primary_weight + s.secondary_weight - 1.0).abs() < 1e-5);

                // Verify analytical gradient matches finite differences away from deep medial axis.
                if s.distance > -14.0 {
                    let gx = (shape.eval(x + eps, y).distance - shape.eval(x - eps, y).distance)
                        / (2.0 * eps);
                    let gy = (shape.eval(x, y + eps).distance - shape.eval(x, y - eps).distance)
                        / (2.0 * eps);
                    let g_len = (gx * gx + gy * gy).sqrt();
                    if g_len > 0.25 {
                        let ngx = gx / g_len;
                        let ngy = gy / g_len;
                        assert!(
                            (s.normal[0] - ngx).abs() < 5e-3 && (s.normal[1] - ngy).abs() < 5e-3,
                            "gradient mismatch at ({x},{y}): analytical={:?}, numeric=[{ngx},{ngy}]",
                            s.normal
                        );
                    }
                }

                // Exact left-right mirror symmetry across x = 0.
                let mirror = shape.eval(-x, y);
                assert!((s.distance - mirror.distance).abs() < 1e-4);
                assert!((s.normal[0] + mirror.normal[0]).abs() < 1e-4);
                assert!((s.normal[1] - mirror.normal[1]).abs() < 1e-4);
                assert!((s.primary_weight - mirror.secondary_weight).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn hit_surface_returns_none_in_split_gap_and_bounds_enclose_surface() {
        let mut skin = Skin::default();
        skin.geometry.corner_curvature = 1.0;
        let primary = SurfaceSpec {
            rect: FRect::new(-90.0, 0.0, 120.0, 36.0),
            corner_radius: 18.0,
        };
        let secondary = SurfaceSpec {
            rect: FRect::new(42.0, 0.0, 36.0, 36.0),
            corner_radius: 18.0,
        };

        let split =
            SdfShape::from_snapshot(&snapshot_with(primary, Some(secondary), 1.0, 0.65), &skin);
        assert_eq!(
            split.hit_surface(-30.0, 18.0),
            Some(BubbleAssignment::Primary)
        );
        assert_eq!(
            split.hit_surface(60.0, 18.0),
            Some(BubbleAssignment::Secondary)
        );
        // Transparent 12 DIP gap between x=30 and x=42 must return None.
        for x in [31.0, 36.0, 41.0] {
            assert!(split.eval(x, 18.0).distance > 0.0);
            assert_eq!(split.hit_surface(x, 18.0), None);
        }

        // Bounding box at margin 0 must strictly contain every point with distance <= 0.0,
        // even when smin bulges around overlapping aligned edges.
        let close_sec = SurfaceSpec {
            rect: FRect::new(-10.0, 0.0, 40.0, 36.0),
            corner_radius: 18.0,
        };
        let bulging =
            SdfShape::from_snapshot(&snapshot_with(primary, Some(close_sec), 0.4, 1.0), &skin);
        let bounds = bulging.bounding_dip(0.0);
        for iy in -20..=56 {
            let y = iy as f32;
            for ix in -100..=50 {
                let x = ix as f32;
                if bulging.eval(x, y).distance <= 0.0 {
                    assert!(
                        bounds.contains(x, y),
                        "point ({x}, {y}) inside SDF escaped bounding_dip {bounds:?}"
                    );
                }
            }
        }
    }

    fn verify_interior_spans_for_shape(shape: &SdfShape, min_depth: f32, label: &str) {
        let bounds = shape.bounding_dip(2.0);
        let steps_y = 60;
        for iy in 0..=steps_y {
            let y = bounds.y - 1.0 + (bounds.h + 2.0) * (iy as f32 / steps_y as f32);
            let spans = shape.interior_spans_x(y, min_depth);
            assert_eq!(shape.single_interior_span_x(y, min_depth), spans.primary);

            let check_span = |span: Option<(f32, f32)>, expect_primary: bool| {
                let Some((x0, x1)) = span else {
                    return;
                };
                assert!(x0 < x1, "{label}: empty span ({x0}, {x1}) at y={y}");
                for i in 0..=16 {
                    let t = i as f32 / 16.0;
                    let x = x0 + (x1 - x0) * t;
                    let s = shape.eval(x, y);
                    let d = shape.eval_distance(x, y);
                    assert_eq!(
                        d.to_bits(),
                        s.distance.to_bits(),
                        "{label}: eval_distance not bit-exact at ({x}, {y})"
                    );
                    assert!(
                        s.distance <= -min_depth,
                        "{label}: span ({x0}, {x1}) violated depth <= -{min_depth} at ({x}, {y}): d={}",
                        s.distance
                    );
                    if expect_primary {
                        assert_eq!(
                            s.primary_weight, 1.0,
                            "{label}: primary_weight != 1.0 at ({x}, {y}): {}",
                            s.primary_weight
                        );
                        assert_eq!(s.secondary_weight, 0.0);
                    } else {
                        assert_eq!(
                            s.secondary_weight, 1.0,
                            "{label}: secondary_weight != 1.0 at ({x}, {y}): {}",
                            s.secondary_weight
                        );
                        assert_eq!(s.primary_weight, 0.0);
                    }
                }
            };
            check_span(spans.primary, true);
            check_span(spans.secondary, false);
        }
    }

    #[test]
    fn interior_spans_x_matches_eval_bit_exact_and_covers_curved_corners_and_both_bubbles() {
        let mut skin = Skin::default();
        skin.geometry.corner_curvature = 1.0;

        // 1. Single rounded pill: circle-chord corner rows must exceed square corner clamp.
        let pill = SurfaceSpec {
            rect: FRect::new(-90.0, 0.0, 180.0, 36.0),
            corner_radius: 18.0,
        };
        let single = SdfShape::from_snapshot(&snapshot_with(pill, None, 0.0, 0.65), &skin);
        verify_interior_spans_for_shape(&single, 5.25, "single-pill-5.25");
        verify_interior_spans_for_shape(&single, 1.5, "single-pill-1.5");
        let corner_row = single.interior_spans_x(8.0, 5.25).primary.unwrap();
        let square_only_width = 2.0 * (90.0 - 18.0);
        assert!(
            corner_row.1 - corner_row.0 > square_only_width + 10.0,
            "circle-chord corner span should expand width past square cap: {corner_row:?}"
        );

        // 2. Sharp-cornered pill (b.r = 0 < min_depth).
        let mut sharp_skin = skin.clone();
        sharp_skin.geometry.corner_curvature = 0.0;
        let sharp = SdfShape::from_snapshot(&snapshot_with(pill, None, 0.0, 0.65), &sharp_skin);
        verify_interior_spans_for_shape(&sharp, 5.25, "sharp-pill-5.25");

        // 3. Split dual bubbles (left-of-right) with k == 0, k <= min_depth, and k > min_depth.
        let primary = SurfaceSpec {
            rect: FRect::new(-100.0, 0.0, 120.0, 36.0),
            corner_radius: 18.0,
        };
        let secondary = SurfaceSpec {
            rect: FRect::new(30.0, 0.0, 80.0, 36.0),
            corner_radius: 18.0,
        };
        for &(sep, tension, min_depth) in &[
            (1.0, 0.75, 5.25),
            (0.75, 0.65, 5.25),
            (0.45, 0.85, 5.25),
            (0.45, 0.85, 1.5),
            (0.0, 0.75, 5.25),
        ] {
            let shape = SdfShape::from_snapshot(
                &snapshot_with(primary, Some(secondary), sep, tension),
                &skin,
            );
            verify_interior_spans_for_shape(
                &shape,
                min_depth,
                &format!("dual-sep={sep}-depth={min_depth}"),
            );
            let center_spans = shape.interior_spans_x(18.0, min_depth);
            assert!(center_spans.primary.is_some());
            assert!(center_spans.secondary.is_some());
        }

        // 4. Symmetric reversed ordering (primary to the right of secondary).
        let rev =
            SdfShape::from_snapshot(&snapshot_with(secondary, Some(primary), 0.45, 0.85), &skin);
        verify_interior_spans_for_shape(&rev, 5.25, "reversed-dual-5.25");
        let rev_center = rev.interior_spans_x(18.0, 5.25);
        assert!(rev_center.primary.is_some());
        assert!(rev_center.secondary.is_some());

        // 5. Tall secondary overlapping vertically below primary: below primary + gap_clamp,
        //    secondary spans run unobstructed across the full secondary width.
        let tall_sec = SurfaceSpec {
            rect: FRect::new(30.0, 0.0, 120.0, 90.0),
            corner_radius: 24.0,
        };
        let unequal =
            SdfShape::from_snapshot(&snapshot_with(primary, Some(tall_sec), 0.45, 0.85), &skin);
        verify_interior_spans_for_shape(&unequal, 5.25, "unequal-tall-sec");
        assert!(unequal.interior_spans_x(70.0, 5.25).primary.is_none());
        assert!(unequal.interior_spans_x(70.0, 5.25).secondary.is_some());
    }

    #[test]
    fn eval_distance_and_active_row_x_bounds_cover_every_surface_and_bridge_point() {
        let mut skin = Skin::default();
        skin.geometry.corner_curvature = 1.0;

        let hidden = SdfShape::from_snapshot(
            &MotionSnapshot {
                visible: false,
                ..snapshot_with(SurfaceSpec::default(), None, 0.0, 0.65)
            },
            &skin,
        );
        assert_eq!(hidden.eval_distance(0.0, 0.0), 1.0e6);
        assert_eq!(hidden.active_row_x_bounds(0.0, 4.0), None);
        assert_eq!(hidden.interior_spans_x(0.0, 1.5), InteriorSpans::default());

        let primary = SurfaceSpec {
            rect: FRect::new(-100.0, 0.0, 120.0, 36.0),
            corner_radius: 18.0,
        };
        let tall_sec = SurfaceSpec {
            rect: FRect::new(28.0, 0.0, 110.0, 90.0),
            corner_radius: 24.0,
        };
        for &(sep, margin) in &[(0.45, 0.0), (0.45, 2.0), (0.45, 8.0), (1.0, 2.0)] {
            let shape =
                SdfShape::from_snapshot(&snapshot_with(primary, Some(tall_sec), sep, 0.85), &skin);
            let bbox = shape.bounding_dip(margin + 4.0);
            for iy in 0..=110 {
                let y = -12.0 + iy as f32;
                let row_bounds = shape.active_row_x_bounds(y, margin);
                for ix in -120..=155 {
                    let x = ix as f32;
                    let sample = shape.eval(x, y);
                    let dist = shape.eval_distance(x, y);
                    assert_eq!(dist.to_bits(), sample.distance.to_bits());
                    if dist <= margin {
                        let (rx0, rx1) = row_bounds.unwrap_or_else(|| {
                            panic!(
                                "sep={sep} margin={margin}: missing row_bounds at ({x}, {y}) dist={dist}"
                            )
                        });
                        assert!(
                            x >= rx0 && x <= rx1,
                            "sep={sep} margin={margin}: point ({x}, {y}) dist={dist} outside ({rx0}, {rx1})"
                        );
                    }
                }
                let _ = bbox;
            }
            assert_eq!(shape.active_row_x_bounds(-25.0, margin), None);
            assert_eq!(shape.active_row_x_bounds(110.0, margin), None);
            if sep >= 0.99 {
                let low_row = shape.active_row_x_bounds(75.0, 2.0).unwrap();
                assert!(
                    low_row.0 >= 25.0,
                    "row below short primary should tightly bound tall secondary: {low_row:?}"
                );
            }
        }
    }
}
