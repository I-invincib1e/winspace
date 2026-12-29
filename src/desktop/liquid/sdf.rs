//! Organic signed-distance-field geometry and surface-tension morphing for `--liquid`.
use crate::skin::Skin;

use super::types::{BubbleAssignment, FRect, MotionSnapshot, SdfSample, SurfaceSpec};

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

    /// Horizontal DIP interval inside a single bubble where `eval(x, y).distance <= -min_depth`,
    /// `primary_weight == 1.0`, and `secondary_weight == 0.0`.
    #[inline]
    pub fn single_interior_span_x(&self, y_dip: f32, min_depth: f32) -> Option<(f32, f32)> {
        if !self.visible {
            return None;
        }
        let b = self.primary;
        let dy = (y_dip - b.cy).abs();
        if dy > b.hy - min_depth {
            return None;
        }
        let margin_x = if dy <= b.hy - b.r {
            min_depth
        } else {
            min_depth.max(b.r)
        };
        if b.hx <= margin_x {
            return None;
        }
        let left = b.cx - (b.hx - margin_x);
        let right = b.cx + (b.hx - margin_x);
        // Outside the smooth union's support the primary is exact even
        // during separation. Keep the bridge on the analytical path.
        let right = self
            .secondary
            .map_or(right, |s| right.min(s.cx - s.hx - self.k));
        (left < right).then_some((left, right))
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
}
