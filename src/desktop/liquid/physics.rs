//! Frame-rate-independent damped spring physics engine and shared-element track reconciler.
use crate::skin::Skin;

use super::super::panel::Artwork;
use super::types::{
    AnimatedElement, BubbleAssignment, ElementId, ElementKind, FRect, HoverZone, LiquidElement,
    LiquidScene, MotionSnapshot, PointerState, SurfaceSpec,
};

/// Maximum time delta integrated per step (50 ms) to prevent giant frame jumps after stalls.
const MAX_DT_SECS: f64 = 0.05;
/// Threshold around critical damping (`zeta == 1.0`) for branch selection.
const CRIT_EPS: f64 = 1e-6;
/// Normalized settle tolerance for dimensionless 0..1 channels (opacity, scale, weights).
const NORM_SETTLE_THRESHOLD: f64 = 0.002;
/// Fine DIP settle tolerance for micro-parallax content offset.
const OFFSET_SETTLE_THRESHOLD: f64 = 0.02;
/// Retiring element opacity threshold below which the track is pruned.
const RETIRE_OPACITY_CUTOFF: f32 = 0.01;
/// Initial emergence scale for newly appearing elements.
const EMERGE_INITIAL_SCALE: f64 = 0.92;
/// Secondary bubble merge cutoff where `secondary` detaches cleanly.
const MERGE_SEPARATION_CUTOFF: f64 = 0.02;

// Overdamped element bounds spring constants: zeta = 41 / (2 * sqrt(380)) ~= 1.0516 >= 1.0.
const ELEMENT_BASE_STIFFNESS: f64 = 380.0;
const ELEMENT_DAMPING_FACTOR: f64 = 41.0;

#[derive(Clone, Copy, Debug)]
struct Spring {
    value: f64,
    target: f64,
    velocity: f64,
    stiffness: f64,
    damping: f64,
    mass: f64,
    settle_threshold: f64,
}

impl Spring {
    fn new(value: f64, stiffness: f64, damping: f64, mass: f64, settle_threshold: f64) -> Self {
        Self {
            value,
            target: value,
            velocity: 0.0,
            stiffness: stiffness.max(1.0),
            damping: damping.max(0.0),
            mass: mass.max(0.01),
            settle_threshold: settle_threshold.max(1e-5),
        }
    }

    fn set_params(&mut self, stiffness: f64, damping: f64, mass: f64, settle_threshold: f64) {
        self.stiffness = stiffness.max(1.0);
        self.damping = damping.max(0.0);
        self.mass = mass.max(0.01);
        self.settle_threshold = settle_threshold.max(1e-5);
    }

    fn set_target(&mut self, target: f64) {
        self.target = target;
    }

    fn snap(&mut self, value: f64) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    fn snap_to_target(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
    }

    #[inline]
    fn omega_n(&self) -> f64 {
        (self.stiffness / self.mass).sqrt()
    }

    #[inline]
    fn damping_ratio(&self) -> f64 {
        self.damping / (2.0 * (self.stiffness * self.mass).sqrt())
    }

    fn is_settled(&self) -> bool {
        let omega_n = self.omega_n().max(1.0);
        (self.value - self.target).abs() <= self.settle_threshold
            && self.velocity.abs() <= self.settle_threshold * omega_n
    }

    /// Exact analytical damped harmonic oscillator integration over `dt` seconds.
    fn step(&mut self, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            if self.is_settled() {
                self.snap_to_target();
            }
            return;
        }
        let y0 = self.value - self.target;
        let v0 = self.velocity;
        if y0 == 0.0 && v0 == 0.0 {
            return;
        }

        let omega_n = self.omega_n();
        let zeta = self.damping_ratio();

        let (y, v) = if (zeta - 1.0).abs() <= CRIT_EPS {
            let exp = (-omega_n * dt).exp();
            let b = v0 + omega_n * y0;
            ((y0 + b * dt) * exp, (v0 - omega_n * b * dt) * exp)
        } else if zeta < 1.0 - CRIT_EPS {
            let sigma = zeta * omega_n;
            let omega_d = omega_n * (1.0 - zeta * zeta).sqrt();
            let exp = (-sigma * dt).exp();
            let a = y0;
            let b = (v0 + sigma * y0) / omega_d;
            let (sin_d, cos_d) = (omega_d * dt).sin_cos();
            let y = exp * (a * cos_d + b * sin_d);
            let v = exp * (v0 * cos_d - (sigma * b + omega_d * a) * sin_d);
            (y, v)
        } else {
            let root = (zeta * zeta - 1.0).sqrt();
            let gamma = omega_n * root;
            let r2 = -omega_n * (zeta + root);
            // r1 * r2 == omega_n^2 avoids catastrophic cancellation for large zeta.
            let r1 = (omega_n * omega_n) / r2;
            let inv_2gamma = 0.5 / gamma;
            let c1 = (v0 - r2 * y0) * inv_2gamma;
            let c2 = (r1 * y0 - v0) * inv_2gamma;
            let e1 = (r1 * dt).exp();
            let e2 = (r2 * dt).exp();
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };

        self.value = self.target + y;
        self.velocity = v;

        if self.is_settled() {
            self.snap_to_target();
        }
    }
}

#[derive(Clone, Debug)]
struct SurfaceSprings {
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    radius: Spring,
}

impl SurfaceSprings {
    fn new(spec: SurfaceSpec, k: f64, c: f64, m: f64, thresh: f64) -> Self {
        Self {
            x: Spring::new(f64::from(spec.rect.x), k, c, m, thresh),
            y: Spring::new(f64::from(spec.rect.y), k, c, m, thresh),
            w: Spring::new(f64::from(spec.rect.w), k, c, m, thresh),
            h: Spring::new(f64::from(spec.rect.h), k, c, m, thresh),
            radius: Spring::new(f64::from(spec.corner_radius), k, c, m, thresh),
        }
    }

    fn set_target(&mut self, spec: SurfaceSpec, k: f64, c: f64, m: f64, thresh: f64) {
        self.x.set_params(k, c, m, thresh);
        self.y.set_params(k, c, m, thresh);
        self.w.set_params(k, c, m, thresh);
        self.h.set_params(k, c, m, thresh);
        self.radius.set_params(k, c, m, thresh);

        self.x.set_target(f64::from(spec.rect.x));
        self.y.set_target(f64::from(spec.rect.y));
        self.w.set_target(f64::from(spec.rect.w));
        self.h.set_target(f64::from(spec.rect.h));
        self.radius.set_target(f64::from(spec.corner_radius));
    }

    fn snap_to(&mut self, spec: SurfaceSpec) {
        self.x.snap(f64::from(spec.rect.x));
        self.y.snap(f64::from(spec.rect.y));
        self.w.snap(f64::from(spec.rect.w));
        self.h.snap(f64::from(spec.rect.h));
        self.radius.snap(f64::from(spec.corner_radius));
    }

    fn snap_to_target(&mut self) {
        self.x.snap_to_target();
        self.y.snap_to_target();
        self.w.snap_to_target();
        self.h.snap_to_target();
        self.radius.snap_to_target();
    }

    fn step(&mut self, dt: f64) {
        self.x.step(dt);
        self.y.step(dt);
        self.w.step(dt);
        self.h.step(dt);
        self.radius.step(dt);
    }

    fn is_settled(&self) -> bool {
        self.x.is_settled()
            && self.y.is_settled()
            && self.w.is_settled()
            && self.h.is_settled()
            && self.radius.is_settled()
    }

    fn to_spec(&self) -> SurfaceSpec {
        SurfaceSpec {
            rect: FRect::new(
                self.x.value as f32,
                self.y.value as f32,
                (self.w.value as f32).max(0.0),
                (self.h.value as f32).max(0.0),
            ),
            corner_radius: (self.radius.value as f32).max(0.0),
        }
    }
}

#[derive(Clone, Debug)]
struct ElementTrack {
    element: LiquidElement,
    x: Spring,
    y: Spring,
    w: Spring,
    h: Spring,
    opacity: Spring,
    scale: Spring,
    press_compression: Spring,
    emerged: bool,
    retiring: bool,
}

impl ElementTrack {
    fn bounds_spring_params(skin: &Skin, contracting: bool) -> (f64, f64, f64, f64) {
        let base_ratio =
            f64::from(skin.motion_physics.stiffness) / f64::from(skin.motion_physics.mass.max(0.2));
        let skin_scale = (base_ratio / 320.0).clamp(0.4, 2.5);
        // On expand/morph, keep k slightly gentler than the shell so the outer
        // glass leads content slightly; on contract, tuck content in ahead of the shell.
        let k = if contracting { 440.0 } else { 290.0 } * skin_scale;
        // Preserve zeta = 41 / (2 * sqrt(380)) ~= 1.0516 >= 1.0 (zero overshoot).
        let c = (ELEMENT_DAMPING_FACTOR / ELEMENT_BASE_STIFFNESS.sqrt()) * k.sqrt();
        let thresh = f64::from(skin.motion_physics.settle_threshold).max(0.01);
        (k, c, 1.0, thresh)
    }

    fn opacity_spring_params(skin: &Skin, retiring: bool, id: ElementId) -> (f64, f64) {
        let base_ratio =
            f64::from(skin.motion_physics.stiffness) / f64::from(skin.motion_physics.mass.max(0.2));
        let skin_scale = (base_ratio / 320.0).clamp(0.4, 2.5);
        let k = if retiring {
            if id == ElementId::MediaWaveform {
                4000.0
            } else {
                1350.0
            }
        } else {
            460.0
        } * skin_scale;
        let c = 2.04 * k.sqrt();
        (k, c)
    }

    fn scale_spring_params(skin: &Skin) -> (f64, f64) {
        let base_ratio =
            f64::from(skin.motion_physics.stiffness) / f64::from(skin.motion_physics.mass.max(0.2));
        let skin_scale = (base_ratio / 320.0).clamp(0.4, 2.5);
        let k = 420.0 * skin_scale;
        let c = 2.04 * k.sqrt();
        (k, c)
    }

    fn press_spring_params(pressed: bool) -> (f64, f64) {
        if pressed {
            (1200.0, 70.0)
        } else {
            (900.0, 52.0)
        }
    }

    fn new(
        element: LiquidElement,
        start_bounds: FRect,
        skin: &Skin,
        pressed: bool,
        contracting: bool,
    ) -> Self {
        let (bk, bc, bm, bthresh) = Self::bounds_spring_params(skin, contracting);
        let (ok, oc) = Self::opacity_spring_params(skin, false, element.id);
        let (sk, sc) = Self::scale_spring_params(skin);
        let (pk, pc) = Self::press_spring_params(pressed);

        let mut x = Spring::new(f64::from(start_bounds.x), bk, bc, bm, bthresh);
        let mut y = Spring::new(f64::from(start_bounds.y), bk, bc, bm, bthresh);
        let mut w = Spring::new(f64::from(start_bounds.w), bk, bc, bm, bthresh);
        let mut h = Spring::new(f64::from(start_bounds.h), bk, bc, bm, bthresh);
        x.set_target(f64::from(element.bounds.x));
        y.set_target(f64::from(element.bounds.y));
        w.set_target(f64::from(element.bounds.w));
        h.set_target(f64::from(element.bounds.h));

        let opacity = Spring::new(0.0, ok, oc, 1.0, NORM_SETTLE_THRESHOLD);
        let mut scale = Spring::new(EMERGE_INITIAL_SCALE, sk, sc, 1.0, NORM_SETTLE_THRESHOLD);
        scale.set_target(1.0);
        let mut press_compression = Spring::new(0.0, pk, pc, 1.0, NORM_SETTLE_THRESHOLD);
        press_compression.set_target(if pressed { 1.0 } else { 0.0 });

        Self {
            element,
            x,
            y,
            w,
            h,
            opacity,
            scale,
            press_compression,
            emerged: false,
            retiring: false,
        }
    }

    fn update_target(
        &mut self,
        element: LiquidElement,
        skin: &Skin,
        pressed: bool,
        contracting: bool,
    ) {
        let (bk, bc, bm, bthresh) = Self::bounds_spring_params(skin, contracting);
        let (ok, oc) = Self::opacity_spring_params(skin, false, element.id);
        let (sk, sc) = Self::scale_spring_params(skin);
        let (pk, pc) = Self::press_spring_params(pressed);

        self.x.set_params(bk, bc, bm, bthresh);
        self.y.set_params(bk, bc, bm, bthresh);
        self.w.set_params(bk, bc, bm, bthresh);
        self.h.set_params(bk, bc, bm, bthresh);
        self.x.set_target(f64::from(element.bounds.x));
        self.y.set_target(f64::from(element.bounds.y));
        self.w.set_target(f64::from(element.bounds.w));
        self.h.set_target(f64::from(element.bounds.h));

        self.opacity.set_params(ok, oc, 1.0, NORM_SETTLE_THRESHOLD);
        self.scale.set_params(sk, sc, 1.0, NORM_SETTLE_THRESHOLD);
        self.scale.set_target(1.0);

        self.press_compression
            .set_params(pk, pc, 1.0, NORM_SETTLE_THRESHOLD);
        self.press_compression
            .set_target(if pressed { 1.0 } else { 0.0 });

        self.retiring = false;
        self.element = element;
    }

    fn mark_retiring(&mut self, anchor_bounds: Option<FRect>, skin: &Skin) {
        let (bk, bc, bm, bthresh) = Self::bounds_spring_params(skin, true);
        let (ok, oc) = Self::opacity_spring_params(skin, true, self.element.id);
        let (sk, sc) = Self::scale_spring_params(skin);
        let (pk, pc) = Self::press_spring_params(false);

        self.retiring = true;
        self.emerged = false;
        self.opacity.set_params(ok, oc, 1.0, NORM_SETTLE_THRESHOLD);
        self.opacity.set_target(0.0);
        self.scale.set_params(sk, sc, 1.0, NORM_SETTLE_THRESHOLD);
        self.scale.set_target(EMERGE_INITIAL_SCALE);
        self.press_compression
            .set_params(pk, pc, 1.0, NORM_SETTLE_THRESHOLD);
        self.press_compression.set_target(0.0);

        if let Some(target_rect) = anchor_bounds {
            self.x.set_params(bk, bc, bm, bthresh);
            self.y.set_params(bk, bc, bm, bthresh);
            self.w.set_params(bk, bc, bm, bthresh);
            self.h.set_params(bk, bc, bm, bthresh);
            // Retiring labels keep their readable box until the ink is gone.
            let target_rect = self.current_bounds().lerp(target_rect, 0.08);
            self.x.set_target(f64::from(target_rect.x));
            self.y.set_target(f64::from(target_rect.y));
            self.w.set_target(f64::from(target_rect.w));
            self.h.set_target(f64::from(target_rect.h));
        }
    }

    fn update_space_gate(
        &mut self,
        current_shell: (f64, f64),
        target_shell: (f64, f64),
        reduced: bool,
    ) {
        if self.retiring {
            return;
        }
        let min_w = f64::from(self.element.min_shell_width);
        let min_h = f64::from(self.element.min_shell_height);
        let b = self.element.bounds;
        let (width, height) = if self.element.bubble == BubbleAssignment::Primary {
            // Check the furthest edge, not just the label's own width. Keep
            // this invariant across pulse/timeline refreshes mid-transition.
            (2.0 * b.x.abs().max(b.right().abs()), b.bottom())
        } else {
            (b.w, b.h)
        };
        let req_w = min_w.max(f64::from(width).min(target_shell.0 * 0.96));
        let req_h = min_h.max(f64::from(height).min(target_shell.1 * 0.96));
        let fits = |(sw, sh): (f64, f64)| {
            (req_w <= 0.0 || sw >= req_w - 1e-5) && (req_h <= 0.0 || sh >= req_h - 1e-5)
        };
        let explicit_fits = |(sw, sh): (f64, f64)| {
            (min_w <= 0.0 || sw >= min_w - 1e-5) && (min_h <= 0.0 || sh >= min_h - 1e-5)
        };
        let current_ready = fits(current_shell);
        let target_ready = explicit_fits(target_shell);

        if reduced {
            self.emerged = current_ready;
            self.opacity.snap(if current_ready { 1.0 } else { 0.0 });
            return;
        }

        if !self.emerged {
            if current_ready {
                self.emerged = true;
                if matches!(
                    self.element.id,
                    ElementId::FocusActionPrimary | ElementId::FocusActionSecondary
                ) && self.element.min_shell_height > 0.0
                    && f64::from(self.element.bounds.y) >= 16.0
                    && self.opacity.value <= f64::from(RETIRE_OPACITY_CUTOFF)
                    && (self.y.value - f64::from(self.element.bounds.y)).abs() < 2.0
                {
                    // Start a gentle downward emergence glide once completion room exists
                    // rather than finishing the swap entrance invisibly at opacity 0.
                    self.y
                        .snap(f64::from((self.element.bounds.y - 10.0).max(4.0)));
                }
                self.opacity.set_target(1.0);
            } else if self.opacity.value <= f64::from(RETIRE_OPACITY_CUTOFF) {
                self.opacity.snap(0.0);
            } else {
                self.opacity.set_target(0.0);
            }
        } else if !target_ready && !current_ready {
            self.emerged = false;
            self.opacity.set_target(0.0);
        } else {
            self.opacity.set_target(1.0);
        }
    }

    fn step(&mut self, dt: f64) {
        self.x.step(dt);
        self.y.step(dt);
        self.w.step(dt);
        self.h.step(dt);
        self.opacity.step(dt);
        self.scale.step(dt);
        self.press_compression.step(dt);
    }

    fn snap_all(&mut self) {
        self.x.snap_to_target();
        self.y.snap_to_target();
        self.w.snap_to_target();
        self.h.snap_to_target();
        self.opacity.snap_to_target();
        self.scale.snap_to_target();
        self.press_compression.snap_to_target();
    }

    fn is_settled(&self) -> bool {
        !self.retiring
            && self.x.is_settled()
            && self.y.is_settled()
            && self.w.is_settled()
            && self.h.is_settled()
            && self.opacity.is_settled()
            && self.scale.is_settled()
            && self.press_compression.is_settled()
    }

    fn current_bounds(&self) -> FRect {
        FRect::new(
            self.x.value as f32,
            self.y.value as f32,
            (self.w.value as f32).max(0.0),
            (self.h.value as f32).max(0.0),
        )
    }

    fn to_animated(&self) -> AnimatedElement {
        AnimatedElement {
            element: self.element.clone(),
            bounds: self.current_bounds(),
            opacity: (self.opacity.value as f32).clamp(0.0, 1.0),
            scale: (self.scale.value as f32).max(0.0),
            press_compression: (self.press_compression.value as f32).clamp(0.0, 1.0),
            retiring: self.retiring,
        }
    }
}

#[inline]
fn has_outgoing_text(tracks: &[ElementTrack]) -> bool {
    tracks.iter().any(|t| {
        t.retiring
            && t.opacity.value > 0.06
            && matches!(t.element.id, ElementId::DormantTime | ElementId::MediaTitle)
    })
}

#[inline]
fn blocked_by_outgoing_text(track: &ElementTrack, outgoing_text: bool) -> bool {
    outgoing_text
        && !track.retiring
        && !track.emerged
        && matches!(
            track.element.id,
            ElementId::DormantTime
                | ElementId::DormantMark
                | ElementId::MediaTitle
                | ElementId::MediaWaveform
        )
}

/// Frame-rate-independent physics engine and shared-element reconciler for `--liquid`.
pub struct PhysicsEngine {
    visible: bool,
    target_visible: bool,
    last_time_ms: Option<f64>,
    last_track_revision: u64,
    last_ambient_artwork: Option<Artwork>,
    previous_artwork: Option<Artwork>,
    current_artwork: Option<Artwork>,

    primary: SurfaceSprings,
    target_primary: SurfaceSpec,
    secondary: Option<SurfaceSprings>,
    target_secondary: Option<SurfaceSpec>,
    secondary_merging: bool,

    bubble_separation: Spring,
    surface_tension: Spring,
    base_surface_tension: f64,
    hover_ack: Spring,
    proximity_glow: Spring,
    highlight_intensity: Spring,
    blur_approx: Spring,
    artwork_size: Spring,
    content_opacity: Spring,
    content_offset_x: Spring,
    content_offset_y: Spring,
    artwork_swap: Spring,
    ambient_weight: Spring,
    drop_receptive: Spring,
    completion_flash: Spring,

    tracks: Vec<ElementTrack>,
}

impl Default for PhysicsEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsEngine {
    pub fn new() -> Self {
        let def_k = 320.0;
        let def_c = 28.0;
        let def_m = 1.0;
        let def_thresh = 0.25;

        Self {
            visible: false,
            target_visible: false,
            last_time_ms: None,
            last_track_revision: 0,
            last_ambient_artwork: None,
            previous_artwork: None,
            current_artwork: None,

            primary: SurfaceSprings::new(SurfaceSpec::default(), def_k, def_c, def_m, def_thresh),
            target_primary: SurfaceSpec::default(),
            secondary: None,
            target_secondary: None,
            secondary_merging: false,

            bubble_separation: Spring::new(0.0, 160.0, 24.0, 1.0, NORM_SETTLE_THRESHOLD),
            surface_tension: Spring::new(0.65, 220.0, 28.0, 1.0, NORM_SETTLE_THRESHOLD),
            base_surface_tension: 0.65,
            hover_ack: Spring::new(0.0, 680.0, 47.0, 1.0, NORM_SETTLE_THRESHOLD),
            proximity_glow: Spring::new(0.0, 680.0, 47.0, 1.0, NORM_SETTLE_THRESHOLD),
            highlight_intensity: Spring::new(0.85, 420.0, 40.0, 1.0, NORM_SETTLE_THRESHOLD),
            blur_approx: Spring::new(0.0, 240.0, 28.0, 1.0, NORM_SETTLE_THRESHOLD),
            artwork_size: Spring::new(
                0.0,
                ELEMENT_BASE_STIFFNESS,
                ELEMENT_DAMPING_FACTOR,
                1.0,
                def_thresh,
            ),
            content_opacity: Spring::new(0.0, 460.0, 44.0, 1.0, NORM_SETTLE_THRESHOLD),
            content_offset_x: Spring::new(
                0.0,
                ELEMENT_BASE_STIFFNESS,
                ELEMENT_DAMPING_FACTOR,
                1.0,
                OFFSET_SETTLE_THRESHOLD,
            ),
            content_offset_y: Spring::new(
                0.0,
                ELEMENT_BASE_STIFFNESS,
                ELEMENT_DAMPING_FACTOR,
                1.0,
                OFFSET_SETTLE_THRESHOLD,
            ),
            artwork_swap: Spring::new(1.0, 240.0, 31.0, 1.0, NORM_SETTLE_THRESHOLD),
            ambient_weight: Spring::new(0.0, 90.0, 19.0, 1.0, NORM_SETTLE_THRESHOLD),
            drop_receptive: Spring::new(0.0, 420.0, 38.0, 1.0, NORM_SETTLE_THRESHOLD),
            completion_flash: Spring::new(0.0, 360.0, 32.0, 1.0, NORM_SETTLE_THRESHOLD),

            tracks: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    fn effective_reduced(skin: &Skin, reduced: bool) -> bool {
        reduced || skin.motion_physics.reduced_motion == Some(true) || skin.duration.is_zero()
    }

    /// Resolve exterior shell spring constants using uniform frequency time-scaling
    /// so `skin.motion_physics` damping ratio `zeta` is preserved across morph/expand/contract.
    fn primary_spring_params(&self, scene: &LiquidScene, skin: &Skin) -> (f64, f64, f64, f64) {
        let base_k = f64::from(skin.motion_physics.stiffness);
        let base_c = f64::from(skin.motion_physics.damping);
        let mass = f64::from(skin.motion_physics.mass);
        let thresh = f64::from(skin.motion_physics.settle_threshold);

        let current_area = (self.primary.w.value * self.primary.h.value).max(0.0);
        let target_area =
            f64::from(scene.primary.rect.w.max(0.0)) * f64::from(scene.primary.rect.h.max(0.0));

        let speed_scale = if scene.expanded_primary && target_area >= current_area {
            0.88 // ~240-340 ms full expand while leading inner bounds
        } else if !scene.expanded_primary && target_area + 100.0 < current_area {
            0.85 // ~200-300 ms contract while content tucks inward first
        } else {
            1.0 // ~160-240 ms compact morph
        };

        (
            base_k * speed_scale,
            base_c * speed_scale.sqrt(),
            mass,
            thresh,
        )
    }

    fn secondary_spring_params(skin: &Skin) -> (f64, f64, f64, f64) {
        let base_k = f64::from(skin.motion_physics.stiffness);
        let base_c = f64::from(skin.motion_physics.damping);
        let mass = f64::from(skin.motion_physics.mass);
        let thresh = f64::from(skin.motion_physics.settle_threshold);
        let scale = 0.85;
        (base_k * scale, base_c * scale.sqrt(), mass, thresh)
    }

    #[inline]
    fn skin_motion_scale(skin: &Skin) -> f64 {
        let base_ratio =
            f64::from(skin.motion_physics.stiffness) / f64::from(skin.motion_physics.mass.max(0.2));
        (base_ratio / 320.0).clamp(0.02, 16.0)
    }

    fn compute_dt(&mut self, now_ms: f64) -> f64 {
        if !now_ms.is_finite() {
            return 0.0;
        }
        match self.last_time_ms {
            Some(prev) if now_ms < prev => 0.0,
            Some(prev) => {
                self.last_time_ms = Some(now_ms);
                ((now_ms - prev) / 1000.0).clamp(0.0, MAX_DT_SECS)
            }
            None => {
                self.last_time_ms = Some(now_ms);
                0.0
            }
        }
    }

    fn update_secondary_merge_target(&mut self, skin: &Skin) {
        let Some(sec) = &mut self.secondary else {
            return;
        };
        let cur_p = self.primary.to_spec();
        let merge_h = cur_p.rect.h.min(self.target_primary.rect.h).max(0.0);
        let merge_w = merge_h.min(cur_p.rect.w).max(0.0);
        let merge_r = cur_p
            .corner_radius
            .min(merge_h * 0.5)
            .min(merge_w * 0.5)
            .max(0.0);
        let merge_spec = SurfaceSpec {
            rect: FRect::new(cur_p.rect.right() - merge_w, cur_p.rect.y, merge_w, merge_h),
            corner_radius: merge_r,
        };
        let (sk, sc, sm, sthresh) = Self::secondary_spring_params(skin);
        sec.x.set_params(sk, sc, sm, sthresh);
        sec.y.set_params(sk, sc, sm, sthresh);
        let is_tall_or_wide =
            sec.h.value > f64::from(merge_h) + 0.5 || sec.w.value > f64::from(merge_w) + 0.5;
        if is_tall_or_wide {
            let ck = 1800.0 * Self::skin_motion_scale(skin);
            let cc = 2.08 * ck.sqrt();
            sec.w.set_params(ck, cc, 1.0, sthresh);
            sec.h.set_params(ck, cc, 1.0, sthresh);
            sec.radius.set_params(ck, cc, 1.0, sthresh);
        } else {
            sec.w.set_params(sk, sc, sm, sthresh);
            sec.h.set_params(sk, sc, sm, sthresh);
            sec.radius.set_params(sk, sc, sm, sthresh);
        }
        sec.x.set_target(f64::from(merge_spec.rect.x));
        sec.y.set_target(f64::from(merge_spec.rect.y));
        sec.w.set_target(f64::from(merge_spec.rect.w));
        sec.h.set_target(f64::from(merge_spec.rect.h));
        sec.radius.set_target(f64::from(merge_spec.corner_radius));
    }

    fn current_shell_size_for(&self, bubble: BubbleAssignment) -> (f64, f64) {
        match bubble {
            BubbleAssignment::Primary => {
                (self.primary.w.value.max(0.0), self.primary.h.value.max(0.0))
            }
            BubbleAssignment::Secondary => self
                .secondary
                .as_ref()
                .map_or((0.0, 0.0), |s| (s.w.value.max(0.0), s.h.value.max(0.0))),
        }
    }

    fn target_shell_size_for(&self, bubble: BubbleAssignment) -> (f64, f64) {
        match bubble {
            BubbleAssignment::Primary => (
                f64::from(self.target_primary.rect.w.max(0.0)),
                f64::from(self.target_primary.rect.h.max(0.0)),
            ),
            BubbleAssignment::Secondary => self.target_secondary.map_or((0.0, 0.0), |s| {
                (f64::from(s.rect.w.max(0.0)), f64::from(s.rect.h.max(0.0)))
            }),
        }
    }

    fn update_surface_tension_target(&mut self) {
        let sep = self.bubble_separation.value.clamp(0.0, 1.0);
        let bridge = if self.secondary.is_some() {
            4.0 * sep * (1.0 - sep)
        } else {
            0.0
        };
        self.surface_tension
            .set_target((self.base_surface_tension + 0.22 * bridge).clamp(0.0, 1.0));
    }

    fn advance(&mut self, dt: f64, skin: &Skin, reduced: bool) {
        if Self::effective_reduced(skin, reduced) {
            self.snap_all();
            return;
        }
        if dt > 0.0 {
            self.primary.step(dt);
            if self.secondary_merging {
                self.update_secondary_merge_target(skin);
            }
            if let Some(sec) = &mut self.secondary {
                sec.step(dt);
            }
            self.bubble_separation.step(dt);
            let sep_done = self.bubble_separation.is_settled()
                || self.bubble_separation.value <= MERGE_SEPARATION_CUTOFF;
            let sec_done = self.secondary.as_ref().is_none_or(|sec| {
                let p = self.primary.to_spec();
                let s = sec.to_spec();
                let corner_inset = (p.corner_radius - s.corner_radius).max(0.0);
                let inside_primary = s.rect.x >= p.rect.x + corner_inset - 0.25
                    && s.rect.right() <= p.rect.right() - corner_inset + 0.25
                    && s.rect.y >= p.rect.y - 0.25
                    && s.rect.bottom() <= p.rect.bottom() + 0.25;
                sec.is_settled() || inside_primary
            });
            if self.secondary_merging && sep_done && sec_done {
                self.secondary = None;
                self.secondary_merging = false;
                self.bubble_separation.snap(0.0);
            }

            self.update_surface_tension_target();
            self.surface_tension.step(dt);
            self.hover_ack.step(dt);
            self.proximity_glow.step(dt);
            self.highlight_intensity.step(dt);
            self.blur_approx.step(dt);
            self.artwork_size.step(dt);
            self.content_opacity.step(dt);
            self.content_offset_x.step(dt);
            self.content_offset_y.step(dt);
            self.artwork_swap.step(dt);
            self.ambient_weight.step(dt);
            self.drop_receptive.step(dt);
            self.completion_flash.step(dt);

            if self.artwork_swap.is_settled()
                && self.artwork_swap.value >= 1.0 - 1e-4
                && self.ambient_weight.is_settled()
            {
                self.previous_artwork = None;
            }

            let primary_cur = self.current_shell_size_for(BubbleAssignment::Primary);
            let primary_tgt = self.target_shell_size_for(BubbleAssignment::Primary);
            let sec_cur = self.current_shell_size_for(BubbleAssignment::Secondary);
            let sec_tgt = self.target_shell_size_for(BubbleAssignment::Secondary);

            let outgoing_text = has_outgoing_text(&self.tracks);
            for track in &mut self.tracks {
                let (cur, tgt) = match track.element.bubble {
                    BubbleAssignment::Primary => (primary_cur, primary_tgt),
                    BubbleAssignment::Secondary => (sec_cur, sec_tgt),
                };
                if !blocked_by_outgoing_text(track, outgoing_text) {
                    track.update_space_gate(cur, tgt, false);
                }
                track.step(dt);
            }

            self.tracks
                .retain(|t| !(t.retiring && t.opacity.value as f32 <= RETIRE_OPACITY_CUTOFF));

            if !self.target_visible
                && self.visible
                && self.content_opacity.value as f32 <= RETIRE_OPACITY_CUTOFF
                && self.tracks.is_empty()
            {
                self.visible = false;
                self.secondary = None;
                self.secondary_merging = false;
                self.previous_artwork = None;
                self.current_artwork = None;
                self.snap_all();
            }
        }
    }

    fn snap_all(&mut self) {
        self.visible = self.target_visible;
        self.primary.snap_to_target();
        if self.secondary_merging || self.target_secondary.is_none() {
            self.secondary = None;
            self.secondary_merging = false;
            self.bubble_separation.snap(0.0);
        } else if let Some(sec) = &mut self.secondary {
            sec.snap_to_target();
            self.bubble_separation.snap(1.0);
        }
        self.base_surface_tension = self.base_surface_tension.clamp(0.0, 1.0);
        self.surface_tension.snap(self.base_surface_tension);
        self.hover_ack.snap_to_target();
        self.proximity_glow.snap_to_target();
        self.highlight_intensity.snap_to_target();
        self.blur_approx.snap_to_target();
        self.artwork_size.snap_to_target();
        self.content_opacity.snap_to_target();
        self.content_offset_x.snap_to_target();
        self.content_offset_y.snap_to_target();
        self.artwork_swap.snap(1.0);
        self.previous_artwork = None;
        self.ambient_weight.snap_to_target();
        self.drop_receptive.snap_to_target();
        self.completion_flash.snap_to_target();

        if !self.visible {
            self.tracks.clear();
            self.current_artwork = None;
            return;
        }

        self.tracks.retain(|t| !t.retiring);
        let primary_cur = self.current_shell_size_for(BubbleAssignment::Primary);
        let primary_tgt = self.target_shell_size_for(BubbleAssignment::Primary);
        let sec_cur = self.current_shell_size_for(BubbleAssignment::Secondary);
        let sec_tgt = self.target_shell_size_for(BubbleAssignment::Secondary);

        for track in &mut self.tracks {
            let (cur, tgt) = match track.element.bubble {
                BubbleAssignment::Primary => (primary_cur, primary_tgt),
                BubbleAssignment::Secondary => (sec_cur, sec_tgt),
            };
            track.snap_all();
            track.update_space_gate(cur, tgt, true);
        }
    }

    fn update_pointer_channels(&mut self, pointer: PointerState, skin: &Skin) -> (f64, f64) {
        let hover_target = if self.target_visible
            && (pointer.hover_zone != HoverZone::None || pointer.hot.is_some())
        {
            1.0
        } else {
            0.0
        };
        self.hover_ack.set_target(hover_target);

        let prox_target = if self.target_visible {
            (f64::from(pointer.proximity.clamp(0.0, 1.0))
                * f64::from(skin.interaction.proximity_response.clamp(0.0, 1.0)))
            .clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.proximity_glow.set_target(prox_target);

        let highlight_target = if self.target_visible {
            (f64::from(skin.material.edge_highlight.clamp(0.0, 1.0))
                * (1.0 + 0.18 * hover_target + 0.10 * prox_target))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.highlight_intensity.set_target(highlight_target);

        let primary_contracting = f64::from(self.target_primary.rect.w.max(0.0))
            * f64::from(self.target_primary.rect.h.max(0.0))
            + 100.0
            < (self.primary.w.value * self.primary.h.value).max(0.0);
        let (bk, bc, _bm, _bthresh) = ElementTrack::bounds_spring_params(skin, primary_contracting);

        let (ox_target, oy_target) = if self.target_visible
            && pointer.inside_canvas
            && pointer.hover_zone != HoverZone::None
        {
            let focus_rect = match pointer.hover_zone {
                HoverZone::Secondary => self
                    .target_secondary
                    .map_or(self.target_primary.rect, |s| s.rect),
                _ => self.target_primary.rect,
            };
            let dx = f64::from(pointer.scene_pos[0] - focus_rect.cx()) * 0.015;
            let dy = f64::from(pointer.scene_pos[1] - focus_rect.cy()) * 0.015;
            (dx.clamp(-1.5, 1.5), dy.clamp(-1.5, 1.5))
        } else {
            (0.0, 0.0)
        };
        self.content_offset_x
            .set_params(bk, bc, 1.0, OFFSET_SETTLE_THRESHOLD);
        self.content_offset_y
            .set_params(bk, bc, 1.0, OFFSET_SETTLE_THRESHOLD);
        self.content_offset_x.set_target(ox_target);
        self.content_offset_y.set_target(oy_target);
        (bk, bc)
    }

    /// Updates pointer optical/hover/press spring targets without running `reconcile_elements`.
    pub fn sync_pointer_only(
        &mut self,
        pointer: PointerState,
        skin: &Skin,
        reduced: bool,
        now_ms: f64,
    ) {
        let eff_reduced = Self::effective_reduced(skin, reduced);
        let dt = self.compute_dt(now_ms);
        if dt > 0.0 {
            self.advance(dt, skin, reduced);
        }

        if !self.target_visible && !self.visible {
            self.hover_ack.snap(0.0);
            self.proximity_glow.snap(0.0);
            self.content_offset_x.snap(0.0);
            self.content_offset_y.snap(0.0);
            return;
        }

        self.update_pointer_channels(pointer, skin);

        for track in &mut self.tracks {
            if track.retiring {
                continue;
            }
            let pressed = track.element.enabled && pointer.pressed == Some(track.element.id);
            let (pk, pc) = ElementTrack::press_spring_params(pressed);
            track
                .press_compression
                .set_params(pk, pc, 1.0, NORM_SETTLE_THRESHOLD);
            track
                .press_compression
                .set_target(if pressed { 1.0 } else { 0.0 });
        }

        if eff_reduced {
            self.snap_all();
        }
    }

    pub fn sync(
        &mut self,
        scene: &LiquidScene,
        pointer: PointerState,
        skin: &Skin,
        reduced: bool,
        now_ms: f64,
    ) {
        let eff_reduced = Self::effective_reduced(skin, reduced);
        let dt = self.compute_dt(now_ms);
        if self.last_time_ms.is_some() && dt > 0.0 {
            self.advance(dt, skin, reduced);
        }

        if !scene.visible && !self.visible {
            self.target_visible = false;
            self.target_primary = scene.primary;
            self.target_secondary = scene.secondary;
            self.primary.snap_to(scene.primary);
            self.secondary = None;
            self.secondary_merging = false;
            self.tracks.clear();
            self.previous_artwork = None;
            self.current_artwork = None;
            self.last_ambient_artwork = None;
            self.last_track_revision = scene.track_revision;
            self.base_surface_tension = f64::from(skin.geometry.surface_tension).clamp(0.0, 1.0);
            self.surface_tension.snap(self.base_surface_tension);
            self.ambient_weight.snap(0.0);
            self.artwork_swap.snap(1.0);
            self.content_opacity.snap(0.0);
            self.blur_approx.snap(0.0);
            self.artwork_size.snap(0.0);
            self.drop_receptive.snap(0.0);
            self.completion_flash.snap(0.0);
            self.hover_ack.snap(0.0);
            self.proximity_glow.snap(0.0);
            self.content_offset_x.snap(0.0);
            self.content_offset_y.snap(0.0);
            return;
        }

        let becoming_visible = !self.visible && scene.visible;
        if becoming_visible {
            self.visible = true;
            if self.primary.w.value <= 0.0 && !eff_reduced {
                let cx = f64::from(scene.primary.rect.cx());
                let y = f64::from(scene.primary.rect.y);
                self.primary.x.snap(cx);
                self.primary.y.snap(y);
                self.primary.w.snap(0.0);
                self.primary.h.snap(0.0);
                self.primary.radius.snap(0.0);
            }
        }
        self.target_visible = scene.visible;

        // Primary shell target.
        let collapsed_spec = SurfaceSpec {
            rect: FRect::new(scene.primary.rect.cx(), scene.primary.rect.y, 0.0, 0.0),
            corner_radius: 0.0,
        };
        self.target_primary = if scene.visible {
            scene.primary
        } else {
            collapsed_spec
        };
        let (pk, pc, pm, pthresh) = self.primary_spring_params(scene, skin);
        self.primary
            .set_target(self.target_primary, pk, pc, pm, pthresh);

        // Secondary bubble split/merge target.
        let (sk, sc, sm, sthresh) = Self::secondary_spring_params(skin);
        let skin_scale = Self::skin_motion_scale(skin);
        self.target_secondary = if scene.visible { scene.secondary } else { None };
        match self.target_secondary {
            Some(sec_spec) => {
                self.secondary_merging = false;
                // ~320-480 ms separation scaled with skin motion physics
                self.bubble_separation.set_params(
                    160.0 * skin_scale,
                    24.0 * skin_scale.sqrt(),
                    1.0,
                    NORM_SETTLE_THRESHOLD,
                );
                self.bubble_separation.set_target(1.0);
                if let Some(sec) = &mut self.secondary {
                    sec.set_target(sec_spec, sk, sc, sm, sthresh);
                } else {
                    // Nucleate a small droplet around the actual timer ring, not
                    // a duplicate of the full-height expanded player.
                    let body = self.primary.to_spec().rect;
                    let diameter = body.h.min(body.w).min(sec_spec.rect.h).min(36.0);
                    let radius = diameter * 0.5;
                    let ring = self
                        .tracks
                        .iter()
                        .find(|t| t.element.id == ElementId::FocusIndicator && !t.retiring)
                        .map(ElementTrack::current_bounds);
                    let cx = ring.map_or(body.right() - radius, |r| r.cx()).clamp(
                        body.x + radius,
                        (body.right() - radius).max(body.x + radius),
                    );
                    let cy = ring.map_or(body.cy(), |r| r.cy()).clamp(
                        body.y + radius,
                        (body.bottom() - radius).max(body.y + radius),
                    );
                    let start_spec = SurfaceSpec {
                        rect: FRect::new(cx - radius, cy - radius, diameter, diameter),
                        corner_radius: radius,
                    };
                    let mut sec = SurfaceSprings::new(start_spec, sk, sc, sm, sthresh);
                    sec.set_target(sec_spec, sk, sc, sm, sthresh);
                    self.secondary = Some(sec);
                    self.bubble_separation.snap(0.0);
                    self.bubble_separation.set_target(1.0);
                }
            }
            None => {
                if self.secondary.is_some() {
                    self.secondary_merging = true;
                    // ~280-420 ms merge scaled with skin motion physics
                    self.bubble_separation.set_params(
                        200.0 * skin_scale,
                        26.8 * skin_scale.sqrt(),
                        1.0,
                        NORM_SETTLE_THRESHOLD,
                    );
                    self.bubble_separation.set_target(0.0);
                    self.update_secondary_merge_target(skin);
                } else {
                    self.secondary_merging = false;
                    self.bubble_separation.snap(0.0);
                }
            }
        }

        // Surface tension & optical channels.
        self.base_surface_tension = f64::from(skin.geometry.surface_tension).clamp(0.0, 1.0);
        self.update_surface_tension_target();

        let (bk, bc) = self.update_pointer_channels(pointer, skin);

        let blur_target = if !scene.visible {
            0.0
        } else if scene.expanded_primary || scene.expanded_secondary {
            1.0
        } else if scene.elements.len() > 2 {
            0.75
        } else {
            0.45
        };
        self.blur_approx.set_target(blur_target);

        // Artwork size & isolated track_revision crossfade.
        let scene_artwork_info = scene.elements.iter().find_map(|el| {
            if el.id == ElementId::MediaArtwork {
                let size = f64::from(el.bounds.w.max(el.bounds.h).max(0.0));
                let art = match &el.kind {
                    ElementKind::Artwork { artwork, .. } => Some(artwork.clone()),
                    _ => None,
                };
                Some((size, art))
            } else {
                None
            }
        });

        let (art_size_target, new_artwork) = if scene.visible {
            match scene_artwork_info {
                Some((size, art)) => (size, art.or_else(|| scene.ambient_artwork.clone())),
                None => (0.0, scene.ambient_artwork.clone()),
            }
        } else {
            (0.0, None)
        };
        let bthresh = f64::from(skin.motion_physics.settle_threshold).max(0.01);
        self.artwork_size.set_params(bk, bc, 1.0, bthresh);
        self.artwork_size.set_target(art_size_target);

        let rev_changed = scene.track_revision != self.last_track_revision;
        match (&self.current_artwork, &new_artwork) {
            (Some(old_art), Some(next_art)) if rev_changed || old_art != next_art => {
                self.previous_artwork = Some(old_art.clone());
                self.current_artwork = Some(next_art.clone());
                self.artwork_swap.value = 0.0;
                self.artwork_swap.velocity = 0.0;
                self.artwork_swap.set_target(1.0);
            }
            (None, Some(next_art)) => {
                self.previous_artwork = None;
                self.current_artwork = Some(next_art.clone());
                self.artwork_swap.snap(1.0);
            }
            (Some(old_art), None) => {
                if self.ambient_weight.value > NORM_SETTLE_THRESHOLD {
                    self.previous_artwork = Some(old_art.clone());
                } else {
                    self.previous_artwork = None;
                }
                self.current_artwork = None;
                self.artwork_swap.snap(1.0);
            }
            (None, None) => {
                self.artwork_swap.snap(1.0);
            }
            _ => {}
        }

        // Ambient tint weight (400-700 ms).
        if !scene.visible {
            self.ambient_weight.set_target(0.0);
            self.last_ambient_artwork = None;
        } else {
            match &scene.ambient_artwork {
                None => {
                    self.ambient_weight.set_target(0.0);
                    self.last_ambient_artwork = None;
                }
                Some(amb) => {
                    let ambient_changed = self.last_ambient_artwork.as_ref() != Some(amb)
                        || (rev_changed && self.last_ambient_artwork.is_some());
                    if ambient_changed {
                        self.ambient_weight.value = 0.0;
                        self.ambient_weight.velocity = 0.0;
                    }
                    self.ambient_weight.set_target(1.0);
                    self.last_ambient_artwork = Some(amb.clone());
                }
            }
        }
        self.last_track_revision = scene.track_revision;

        self.content_opacity
            .set_target(if scene.visible { 1.0 } else { 0.0 });

        self.drop_receptive
            .set_target(if scene.visible && scene.drop_receptive {
                1.0
            } else {
                0.0
            });
        if scene.visible && scene.completion_glow {
            self.completion_flash
                .set_params(360.0, 32.0, 1.0, NORM_SETTLE_THRESHOLD);
            self.completion_flash.set_target(1.0);
        } else {
            self.completion_flash
                .set_params(140.0, 24.0, 1.0, NORM_SETTLE_THRESHOLD);
            self.completion_flash.set_target(0.0);
        }

        // Reconcile persistent shared-element tracks keyed by ElementId (zero duplication).
        self.reconcile_elements(scene, pointer, skin);

        if eff_reduced {
            self.snap_all();
        }
    }

    fn reconcile_elements(&mut self, scene: &LiquidScene, pointer: PointerState, skin: &Skin) {
        if !scene.visible {
            for track in &mut self.tracks {
                track.mark_retiring(None, skin);
            }
            self.tracks
                .retain(|t| !(t.retiring && t.opacity.value as f32 <= RETIRE_OPACITY_CUTOFF));
            return;
        }

        // Snapshot current track bounds for anchor lookup before mutating tracks.
        let existing_bounds: Vec<(ElementId, FRect)> = self
            .tracks
            .iter()
            .map(|t| (t.element.id, t.current_bounds()))
            .collect();

        let lookup_existing = |id: ElementId| -> Option<FRect> {
            existing_bounds
                .iter()
                .find(|(eid, _)| *eid == id)
                .map(|(_, rect)| *rect)
        };

        let mut old_tracks = std::mem::take(&mut self.tracks);
        let mut reusable: Vec<ElementTrack> = Vec::with_capacity(old_tracks.len());
        let mut retiring_candidates: Vec<ElementTrack> = Vec::new();

        for mut track in old_tracks.drain(..) {
            let still_present = scene.elements.iter().any(|e| e.id == track.element.id);
            if !still_present {
                let anchor_target = track.element.anchor.and_then(|aid| {
                    scene
                        .elements
                        .iter()
                        .find(|e| e.id == aid)
                        .map(|e| e.bounds)
                        .or_else(|| lookup_existing(aid))
                });
                track.mark_retiring(anchor_target, skin);
                retiring_candidates.push(track);
            } else if track.retiring {
                retiring_candidates.push(track);
            } else {
                reusable.push(track);
            }
        }

        // Deduplicate scene elements defensively by ElementId and reconcile in scene order.
        let primary_cur = self.current_shell_size_for(BubbleAssignment::Primary);
        let primary_tgt = self.target_shell_size_for(BubbleAssignment::Primary);
        let sec_cur = self.current_shell_size_for(BubbleAssignment::Secondary);
        let sec_tgt = self.target_shell_size_for(BubbleAssignment::Secondary);
        let primary_contracting =
            primary_tgt.0 * primary_tgt.1 + 100.0 < primary_cur.0 * primary_cur.1;
        let sec_contracting = sec_tgt.0 * sec_tgt.1 + 100.0 < sec_cur.0 * sec_cur.1;

        let outgoing_text = has_outgoing_text(&retiring_candidates);
        let mut seen_ids: Vec<ElementId> = Vec::with_capacity(scene.elements.len());
        let mut active_tracks: Vec<ElementTrack> = Vec::with_capacity(scene.elements.len());

        for elem in &scene.elements {
            if seen_ids.contains(&elem.id) {
                continue;
            }
            seen_ids.push(elem.id);

            let pressed = elem.enabled && pointer.pressed == Some(elem.id);
            let contracting = match elem.bubble {
                BubbleAssignment::Primary => primary_contracting,
                BubbleAssignment::Secondary => sec_contracting,
            };
            let mut track = if let Some(idx) = reusable.iter().position(|t| t.element.id == elem.id)
            {
                let mut existing = reusable.swap_remove(idx);
                let cross_bubble_action_swap = existing.element.bubble != elem.bubble
                    && existing.element.action != elem.action;
                existing.update_target(elem.clone(), skin, pressed, contracting);
                if cross_bubble_action_swap {
                    // Re-anchor cleanly inside the target bubble instead of flying an unrelated
                    // Secondary control (e.g. Cancel) across the empty gap as Primary (+5 min),
                    // while giving a modest vertical glide inside Primary as it opens.
                    existing.emerged = false;
                    existing.opacity.snap(0.0);
                    existing.scale.snap(EMERGE_INITIAL_SCALE);
                    existing.x.snap(f64::from(elem.bounds.x));
                    existing.y.snap(f64::from((elem.bounds.y - 14.0).max(4.0)));
                    existing.w.snap(f64::from(elem.bounds.w));
                    existing.h.snap(f64::from(elem.bounds.h));
                }
                existing
            } else if let Some(idx) = retiring_candidates
                .iter()
                .position(|t| t.element.id == elem.id)
            {
                // Resurrect retiring track seamlessly without duplication or mid-fade opacity snap.
                let mut existing = retiring_candidates.swap_remove(idx);
                let had_visible_presence = existing.opacity.value
                    > f64::from(RETIRE_OPACITY_CUTOFF)
                    && existing.w.value > 0.05
                    && existing.h.value > 0.05;
                existing.update_target(elem.clone(), skin, pressed, contracting);
                if had_visible_presence {
                    existing.emerged = true;
                }
                existing
            } else {
                // A new label must never expand from another label's glyph box.
                // Keep its measured extent and use only a small spatial lead-in, except inside an
                // emerging secondary droplet where new content shares the droplet's live frame.
                let mut start_bounds = elem.bounds;
                if elem.bubble == BubbleAssignment::Secondary
                    && let (Some(sec), Some(sec_target)) = (&self.secondary, self.target_secondary)
                {
                    let sec_cur_rect = sec.to_spec().rect;
                    let dy = elem.bounds.y - sec_target.rect.y;
                    let mut sx = sec_cur_rect.x + (elem.bounds.x - sec_target.rect.x);
                    if elem.bounds.w <= sec_cur_rect.w {
                        sx = sx.clamp(sec_cur_rect.x, sec_cur_rect.right() - elem.bounds.w);
                    } else {
                        sx = sec_cur_rect.cx() - elem.bounds.w * 0.5;
                    }
                    let mut sy = sec_cur_rect.y + dy;
                    if elem.bounds.h <= sec_cur_rect.h {
                        sy = sy.clamp(sec_cur_rect.y, sec_cur_rect.bottom() - elem.bounds.h);
                    } else {
                        sy = sec_cur_rect.cy() - elem.bounds.h * 0.5;
                    }
                    start_bounds = FRect::new(sx, sy, elem.bounds.w, elem.bounds.h);
                } else if let Some(anchor) = elem.anchor.and_then(lookup_existing) {
                    start_bounds.x += (anchor.cx() - elem.bounds.cx()).clamp(-5.0, 5.0);
                    start_bounds.y += (anchor.cy() - elem.bounds.cy()).clamp(-4.0, 4.0);
                }
                ElementTrack::new(elem.clone(), start_bounds, skin, pressed, contracting)
            };
            if elem.bubble == BubbleAssignment::Secondary {
                // Bind the local content to the capsule's exact oscillator.
                // In particular the ring follows the glass through detachment.
                let (k, c, m, eps) = Self::secondary_spring_params(skin);
                for axis in [&mut track.x, &mut track.y, &mut track.w, &mut track.h] {
                    axis.set_params(k, c, m, eps);
                }
            }
            if !blocked_by_outgoing_text(&track, outgoing_text) {
                let (cur, tgt) = match track.element.bubble {
                    BubbleAssignment::Primary => (primary_cur, primary_tgt),
                    BubbleAssignment::Secondary => (sec_cur, sec_tgt),
                };
                track.update_space_gate(cur, tgt, false);
            }
            active_tracks.push(track);
        }

        self.tracks.extend(
            retiring_candidates
                .into_iter()
                .filter(|t| t.opacity.value as f32 > RETIRE_OPACITY_CUTOFF),
        );
        self.tracks.extend(active_tracks);
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn step(&mut self, now_ms: f64, skin: &Skin, reduced: bool) -> MotionSnapshot {
        let dt = self.compute_dt(now_ms);
        self.advance(dt, skin, reduced);
        self.snapshot()
    }

    /// Refills an existing `MotionSnapshot` buffer in-place to reuse outer `Vec` capacity.
    pub fn snapshot_into(&self, out: &mut MotionSnapshot) {
        out.visible = self.visible;
        out.primary = self.primary.to_spec();
        out.secondary = self.secondary.as_ref().map(SurfaceSprings::to_spec);
        out.bubble_separation = (self.bubble_separation.value as f32).clamp(0.0, 1.0);
        out.surface_tension = (self.surface_tension.value as f32).clamp(0.0, 1.0);
        out.hover_ack = (self.hover_ack.value as f32).clamp(0.0, 1.0);
        out.proximity_glow = (self.proximity_glow.value as f32).clamp(0.0, 1.0);
        out.highlight_intensity = (self.highlight_intensity.value as f32).clamp(0.0, 1.0);
        out.blur_approx = (self.blur_approx.value as f32).clamp(0.0, 1.0);
        out.artwork_size = (self.artwork_size.value as f32).max(0.0);
        out.content_opacity = (self.content_opacity.value as f32).clamp(0.0, 1.0);
        out.content_offset = [
            self.content_offset_x.value as f32,
            self.content_offset_y.value as f32,
        ];
        out.artwork_swap = (self.artwork_swap.value as f32).clamp(0.0, 1.0);
        out.ambient_weight = (self.ambient_weight.value as f32).clamp(0.0, 1.0);
        out.drop_receptive = (self.drop_receptive.value as f32).clamp(0.0, 1.0);
        out.completion_flash = (self.completion_flash.value as f32).clamp(0.0, 1.0);
        out.previous_artwork.clone_from(&self.previous_artwork);
        out.current_artwork.clone_from(&self.current_artwork);
        out.elements.clear();
        out.elements.reserve(self.tracks.len());
        for track in &self.tracks {
            out.elements.push(track.to_animated());
        }
        out.settled = self.is_settled();
    }

    pub fn snapshot(&self) -> MotionSnapshot {
        let mut out = MotionSnapshot {
            visible: false,
            primary: SurfaceSpec::default(),
            secondary: None,
            bubble_separation: 0.0,
            surface_tension: 0.0,
            hover_ack: 0.0,
            proximity_glow: 0.0,
            highlight_intensity: 0.0,
            blur_approx: 0.0,
            artwork_size: 0.0,
            content_opacity: 0.0,
            content_offset: [0.0, 0.0],
            artwork_swap: 0.0,
            ambient_weight: 0.0,
            drop_receptive: 0.0,
            completion_flash: 0.0,
            previous_artwork: None,
            current_artwork: None,
            elements: Vec::with_capacity(self.tracks.len()),
            settled: false,
        };
        self.snapshot_into(&mut out);
        out
    }

    pub fn is_settled(&self) -> bool {
        self.visible == self.target_visible
            && !self.secondary_merging
            && self.previous_artwork.is_none()
            && self.primary.is_settled()
            && self
                .secondary
                .as_ref()
                .is_none_or(SurfaceSprings::is_settled)
            && self.bubble_separation.is_settled()
            && self.surface_tension.is_settled()
            && self.hover_ack.is_settled()
            && self.proximity_glow.is_settled()
            && self.highlight_intensity.is_settled()
            && self.blur_approx.is_settled()
            && self.artwork_size.is_settled()
            && self.content_opacity.is_settled()
            && self.content_offset_x.is_settled()
            && self.content_offset_y.is_settled()
            && self.artwork_swap.is_settled()
            && self.ambient_weight.is_settled()
            && self.drop_receptive.is_settled()
            && self.completion_flash.is_settled()
            && self.tracks.iter().all(ElementTrack::is_settled)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::panel::{Font, Symbol};
    use super::super::types::ControlEmphasis;
    use super::*;
    use crate::skin::Preset;
    use inv_island::{Card, Transport};
    use std::collections::HashSet;
    use std::sync::Arc;

    fn make_label(
        id: ElementId,
        text: &str,
        bounds: FRect,
        min_w: f32,
        min_h: f32,
        anchor: Option<ElementId>,
    ) -> LiquidElement {
        LiquidElement {
            id,
            bubble: BubbleAssignment::Primary,
            bounds,
            action: None,
            accessible_name: "label",
            enabled: false,
            min_shell_width: min_w,
            min_shell_height: min_h,
            anchor,
            kind: ElementKind::Label {
                text: text.to_owned(),
                font: Font::Title,
                center: false,
                muted: false,
            },
        }
    }

    fn make_transport(
        id: ElementId,
        command: Transport,
        bounds: FRect,
        min_w: f32,
        min_h: f32,
        anchor: Option<ElementId>,
    ) -> LiquidElement {
        LiquidElement {
            id,
            bubble: BubbleAssignment::Primary,
            bounds,
            action: None,
            accessible_name: "transport",
            enabled: true,
            min_shell_width: min_w,
            min_shell_height: min_h,
            anchor,
            kind: ElementKind::Transport {
                command,
                emphasis: ControlEmphasis::Subtle,
            },
        }
    }

    fn compact_media_scene(rev: u64, artwork: Artwork) -> LiquidScene {
        LiquidScene {
            visible: true,
            primary: SurfaceSpec {
                rect: FRect::new(-110.0, 0.0, 220.0, 38.0),
                corner_radius: 19.0,
            },
            secondary: None,
            split_active: false,
            expanded_primary: false,
            expanded_secondary: false,
            track_revision: rev,
            active_card: Card::Activity,
            active_device: None,
            completion_glow: false,
            drop_receptive: false,
            media_playing: true,
            ambient_artwork: Some(artwork.clone()),
            elements: vec![
                LiquidElement {
                    id: ElementId::MediaArtwork,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-100.0, 8.0, 22.0, 22.0),
                    action: None,
                    accessible_name: "Artwork",
                    enabled: false,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Artwork {
                        artwork,
                        track_revision: rev,
                    },
                },
                make_label(
                    ElementId::MediaTitle,
                    "Track One",
                    FRect::new(-70.0, 10.0, 120.0, 18.0),
                    0.0,
                    0.0,
                    None,
                ),
                make_transport(
                    ElementId::MediaPlayback,
                    Transport::Pause,
                    FRect::new(72.0, 7.0, 24.0, 24.0),
                    0.0,
                    0.0,
                    None,
                ),
            ],
        }
    }

    fn expanded_media_scene(rev: u64, artwork: Artwork) -> LiquidScene {
        LiquidScene {
            visible: true,
            primary: SurfaceSpec {
                rect: FRect::new(-170.0, 0.0, 340.0, 136.0),
                corner_radius: 28.0,
            },
            secondary: None,
            split_active: false,
            expanded_primary: true,
            expanded_secondary: false,
            track_revision: rev,
            active_card: Card::Activity,
            active_device: None,
            completion_glow: false,
            drop_receptive: false,
            media_playing: true,
            ambient_artwork: Some(artwork.clone()),
            elements: vec![
                LiquidElement {
                    id: ElementId::MediaArtwork,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-152.0, 16.0, 52.0, 52.0),
                    action: None,
                    accessible_name: "Artwork",
                    enabled: false,
                    min_shell_width: 0.0,
                    min_shell_height: 0.0,
                    anchor: None,
                    kind: ElementKind::Artwork {
                        artwork,
                        track_revision: rev,
                    },
                },
                make_label(
                    ElementId::MediaTitle,
                    "Track One",
                    FRect::new(-88.0, 18.0, 200.0, 20.0),
                    0.0,
                    0.0,
                    None,
                ),
                make_label(
                    ElementId::MediaArtist,
                    "Artist",
                    FRect::new(-88.0, 42.0, 180.0, 16.0),
                    270.0,
                    80.0,
                    Some(ElementId::MediaTitle),
                ),
                make_transport(
                    ElementId::MediaPrevious,
                    Transport::Previous,
                    FRect::new(-48.0, 96.0, 28.0, 28.0),
                    280.0,
                    100.0,
                    Some(ElementId::MediaPlayback),
                ),
                make_transport(
                    ElementId::MediaPlayback,
                    Transport::Pause,
                    FRect::new(-14.0, 94.0, 32.0, 32.0),
                    0.0,
                    0.0,
                    None,
                ),
                make_transport(
                    ElementId::MediaNext,
                    Transport::Next,
                    FRect::new(24.0, 96.0, 28.0, 28.0),
                    280.0,
                    100.0,
                    Some(ElementId::MediaPlayback),
                ),
                LiquidElement {
                    id: ElementId::MediaProgress,
                    bubble: BubbleAssignment::Primary,
                    bounds: FRect::new(-152.0, 78.0, 304.0, 8.0),
                    action: None,
                    accessible_name: "Progress",
                    enabled: true,
                    min_shell_width: 290.0,
                    min_shell_height: 112.0,
                    anchor: Some(ElementId::MediaArtwork),
                    kind: ElementKind::Slider {
                        fill: 32768,
                        accent: true,
                        thumb: true,
                    },
                },
            ],
        }
    }

    fn run_at_hz(
        compact: &LiquidScene,
        expanded: &LiquidScene,
        skin: &Skin,
        hz: f64,
        total_ms: f64,
    ) -> MotionSnapshot {
        let mut engine = PhysicsEngine::new();
        engine.sync(compact, PointerState::default(), skin, true, 0.0);
        engine.sync(expanded, PointerState::default(), skin, false, 0.0);
        let dt_ms = 1000.0 / hz;
        let mut t = dt_ms;
        let mut snap = engine.snapshot();
        while t <= total_ms + 1e-6 {
            snap = engine.step(t, skin, false);
            t += dt_ms;
        }
        if (t - dt_ms - total_ms).abs() > 1e-5 {
            snap = engine.step(total_ms, skin, false);
        }
        snap
    }

    #[test]
    fn analytical_spring_handles_all_damping_regimes() {
        // Underdamped, critically damped, overdamped converge cleanly without drift.
        for (k, c, m) in [(320.0, 28.0, 1.0), (400.0, 40.0, 1.0), (380.0, 41.0, 1.0)] {
            let mut single = Spring::new(0.0, k, c, m, 0.001);
            single.set_target(100.0);
            for _ in 0..4 {
                single.step(0.05);
            }

            let mut stepped = Spring::new(0.0, k, c, m, 0.001);
            stepped.set_target(100.0);
            for _ in 0..40 {
                stepped.step(0.005);
            }

            assert!(
                (single.value - stepped.value).abs() < 1e-6,
                "k={k}, c={c}: single={} vs stepped={}",
                single.value,
                stepped.value
            );
            assert!(
                (single.velocity - stepped.velocity).abs() < 1e-5,
                "k={k}, c={c}: v_single={} vs v_stepped={}",
                single.velocity,
                stepped.velocity
            );
        }
    }

    #[test]
    fn frame_rate_independent_60_vs_144_hz() {
        let skin = Skin::default();
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let expanded = expanded_media_scene(1, Artwork::Placeholder);

        for &target_ms in &[180.0, 320.0, 500.0] {
            let s60 = run_at_hz(&compact, &expanded, &skin, 60.0, target_ms);
            let s144 = run_at_hz(&compact, &expanded, &skin, 144.0, target_ms);

            assert!(
                (s60.primary.rect.w - s144.primary.rect.w).abs() < 0.05,
                "at {target_ms}ms width mismatch: 60Hz={} vs 144Hz={}",
                s60.primary.rect.w,
                s144.primary.rect.w
            );
            assert!(
                (s60.primary.rect.h - s144.primary.rect.h).abs() < 0.05,
                "at {target_ms}ms height mismatch: 60Hz={} vs 144Hz={}",
                s60.primary.rect.h,
                s144.primary.rect.h
            );
            assert!(
                (s60.primary.corner_radius - s144.primary.corner_radius).abs() < 0.05,
                "at {target_ms}ms radius mismatch"
            );

            let t60 = s60
                .elements
                .iter()
                .find(|e| e.element.id == ElementId::MediaTitle)
                .unwrap();
            let t144 = s144
                .elements
                .iter()
                .find(|e| e.element.id == ElementId::MediaTitle)
                .unwrap();
            assert!(
                (t60.bounds.y - t144.bounds.y).abs() < 0.05
                    && (t60.bounds.w - t144.bounds.w).abs() < 0.05,
                "at {target_ms}ms element bounds mismatch"
            );
        }
    }

    #[test]
    fn mid_transition_reversal_preserves_velocity_and_reverses_smoothly() {
        let skin = Skin::default();
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let expanded = expanded_media_scene(1, Artwork::Placeholder);

        let mut engine = PhysicsEngine::new();
        engine.sync(&compact, PointerState::default(), &skin, true, 0.0);
        engine.sync(&expanded, PointerState::default(), &skin, false, 0.0);

        let mut prev_w = 220.0_f32;
        for step_idx in 1..=5 {
            let snap = engine.step(f64::from(step_idx) * 16.0, &skin, false);
            assert!(snap.primary.rect.w > prev_w);
            prev_w = snap.primary.rect.w;
        }
        let vel_before = engine.primary.w.velocity;
        assert!(vel_before > 0.0);

        // Reverse target back to compact mid-flight at t = 80 ms.
        engine.sync(&compact, PointerState::default(), &skin, false, 80.0);
        assert!(
            (engine.primary.w.velocity - vel_before).abs() < 1e-6,
            "reversal must preserve velocity without discontinuity"
        );
        let w_at_reversal = engine.snapshot().primary.rect.w;

        // With positive outward velocity, the very next frame advances slightly by inertia
        // before smoothly turning around back toward 220.0 without jumping.
        let mut saw_peak = false;
        let mut prev = w_at_reversal;
        let mut reversed = false;
        for step_idx in 6..=40 {
            let snap = engine.step(f64::from(step_idx) * 16.0, &skin, false);
            assert!(
                (snap.primary.rect.w - prev).abs() < 40.0,
                "no sudden jump on reversal"
            );
            if snap.primary.rect.w < prev {
                saw_peak = true;
            }
            if saw_peak && snap.primary.rect.w < w_at_reversal {
                reversed = true;
            }
            prev = snap.primary.rect.w;
        }
        assert!(
            reversed,
            "shell should reverse smoothly toward compact width"
        );
        assert!(engine.is_settled() || (prev - 220.0).abs() < 1.0);
    }

    #[test]
    fn element_bounds_have_zero_overshoot_and_shell_is_restrained() {
        let skin = Skin::default();
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let expanded = expanded_media_scene(1, Artwork::Placeholder);

        let mut engine = PhysicsEngine::new();
        engine.sync(&compact, PointerState::default(), &skin, true, 0.0);
        engine.sync(&expanded, PointerState::default(), &skin, false, 0.0);

        let mut max_shell_w = 0.0_f32;
        let mut max_art_w = 0.0_f32;
        let mut max_title_y = 0.0_f32;

        for i in 1..=60 {
            let snap = engine.step(f64::from(i) * 16.0, &skin, false);
            max_shell_w = max_shell_w.max(snap.primary.rect.w);

            let art = snap
                .elements
                .iter()
                .find(|e| e.element.id == ElementId::MediaArtwork)
                .unwrap();
            assert!(
                art.bounds.w <= 52.0001,
                "ElementTrack.bounds must never overshoot target width (got {})",
                art.bounds.w
            );
            assert!(
                art.bounds.w >= max_art_w - 1e-4,
                "must approach monotonically"
            );
            max_art_w = art.bounds.w;

            let title = snap
                .elements
                .iter()
                .find(|e| e.element.id == ElementId::MediaTitle)
                .unwrap();
            assert!(
                title.bounds.y <= 18.0001,
                "Title bounds.y must not overshoot 18.0 (got {})",
                title.bounds.y
            );
            assert!(title.bounds.y >= max_title_y - 1e-4);
            max_title_y = title.bounds.y;
        }

        // Default Obsidian shell (zeta ~= 0.78) has subtle <= 2.5% inertia, no wild bounce.
        assert!(
            max_shell_w <= 340.0 + (340.0 - 220.0) * 0.03,
            "exterior shell overshoot must remain subtle, got max_w={max_shell_w}"
        );
        assert!(engine.is_settled());
    }

    #[test]
    fn no_element_duplication_and_space_gated_emergence() {
        let skin = Skin::default();
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let expanded = expanded_media_scene(1, Artwork::Placeholder);

        let mut engine = PhysicsEngine::new();
        engine.sync(&compact, PointerState::default(), &skin, true, 0.0);
        engine.sync(&expanded, PointerState::default(), &skin, false, 0.0);

        let mut saw_gated_artist_zero = false;
        let mut saw_artist_emerged = false;

        for i in 1..=60 {
            let snap = engine.step(f64::from(i) * 16.0, &skin, false);
            let mut ids = HashSet::new();
            for elem in &snap.elements {
                assert!(
                    ids.insert(elem.element.id),
                    "duplicate ElementId {:?} found in snapshot",
                    elem.element.id
                );
            }

            if let Some(artist) = snap
                .elements
                .iter()
                .find(|e| e.element.id == ElementId::MediaArtist)
            {
                if snap.primary.rect.w < artist.element.min_shell_width - 1e-4
                    || snap.primary.rect.h < artist.element.min_shell_height - 1e-4
                {
                    assert_eq!(
                        artist.opacity, 0.0,
                        "space-gated element must stay at opacity 0 while shell is {}x{}",
                        snap.primary.rect.w, snap.primary.rect.h
                    );
                    saw_gated_artist_zero = true;
                } else if artist.opacity > 0.5 {
                    saw_artist_emerged = true;
                }
            }
        }
        assert!(saw_gated_artist_zero);
        assert!(saw_artist_emerged);
        assert!(engine.is_settled());

        // Collapse back to compact: verify retiring fade then pruning, zero duplication.
        engine.sync(&compact, PointerState::default(), &skin, false, 1000.0);
        let mut saw_retiring = false;
        for i in 1..=60 {
            let snap = engine.step(1000.0 + f64::from(i) * 16.0, &skin, false);
            let mut ids = HashSet::new();
            for elem in &snap.elements {
                assert!(ids.insert(elem.element.id));
                if elem.retiring {
                    saw_retiring = true;
                }
            }
        }
        assert!(saw_retiring);
        assert!(engine.is_settled());
        assert_eq!(engine.snapshot().elements.len(), compact.elements.len());
    }

    #[test]
    fn track_revision_triggers_artwork_swap_and_ambient_without_duplication() {
        let skin = Skin::default();
        let art1 = Artwork::Cover(Arc::from([10u8; 16]));
        let art2 = Artwork::Cover(Arc::from([90u8; 16]));

        let scene1 = compact_media_scene(1, art1.clone());
        let scene2 = compact_media_scene(2, art2.clone());

        let mut engine = PhysicsEngine::new();
        engine.sync(&scene1, PointerState::default(), &skin, true, 0.0);
        assert!(engine.is_settled());
        assert_eq!(engine.snapshot().artwork_swap, 1.0);
        assert_eq!(engine.snapshot().ambient_weight, 1.0);

        // Revision change triggers isolated crossfade & ambient tint sweep.
        engine.sync(&scene2, PointerState::default(), &skin, false, 10.0);
        let snap_start = engine.snapshot();
        assert_eq!(
            snap_start
                .elements
                .iter()
                .filter(|e| e.element.id == ElementId::MediaArtwork)
                .count(),
            1
        );
        assert_eq!(snap_start.previous_artwork, Some(art1));
        assert_eq!(snap_start.current_artwork, Some(art2.clone()));
        assert_eq!(snap_start.artwork_swap, 0.0);
        assert_eq!(snap_start.ambient_weight, 0.0);
        assert!(!engine.is_settled());

        // Step 200ms: artwork_swap advancing faster than ambient_weight (400-700 ms).
        let mut t = 26.0;
        let mut snap_mid = snap_start;
        while t <= 220.0 {
            snap_mid = engine.step(t, &skin, false);
            t += 16.0;
        }
        assert!(snap_mid.artwork_swap > 0.5 && snap_mid.artwork_swap <= 1.0);
        assert!(snap_mid.ambient_weight > 0.1 && snap_mid.ambient_weight < 0.95);

        // Step until settled (~800ms total).
        while t <= 1200.0 {
            engine.step(t, &skin, false);
            t += 16.0;
        }
        let final_snap = engine.snapshot();
        assert!(engine.is_settled());
        assert_eq!(final_snap.artwork_swap, 1.0);
        assert_eq!(final_snap.ambient_weight, 1.0);
        assert_eq!(final_snap.previous_artwork, None);
        assert_eq!(final_snap.current_artwork, Some(art2));
    }

    #[test]
    fn secondary_bubble_split_merge_and_pointer_channels() {
        let skin = Skin::default();
        let mut single = compact_media_scene(1, Artwork::Placeholder);
        let mut split = compact_media_scene(1, Artwork::Placeholder);
        split.split_active = true;
        split.secondary = Some(SurfaceSpec {
            rect: FRect::new(122.0, 0.0, 44.0, 38.0),
            corner_radius: 19.0,
        });
        split.elements.push(LiquidElement {
            id: ElementId::FocusIndicator,
            bubble: BubbleAssignment::Secondary,
            bounds: FRect::new(134.0, 10.0, 18.0, 18.0),
            action: None,
            accessible_name: "Focus",
            enabled: false,
            min_shell_width: 0.0,
            min_shell_height: 0.0,
            anchor: None,
            kind: ElementKind::Symbol {
                symbol: Symbol::Signal,
            },
        });

        let mut engine = PhysicsEngine::new();
        engine.sync(&single, PointerState::default(), &skin, true, 0.0);

        let ptr = PointerState {
            inside_canvas: true,
            scene_pos: [80.0, 19.0],
            proximity: 0.8,
            hover_zone: HoverZone::Primary,
            hot: Some(ElementId::MediaPlayback),
            pressed: Some(ElementId::MediaPlayback),
            focused: None,
        };
        engine.sync(&split, ptr, &skin, false, 0.0);

        let mut peak_tension = 0.0_f32;
        let mut max_press = 0.0_f32;
        for i in 1..=60 {
            let snap = engine.step(f64::from(i) * 16.0, &skin, false);
            peak_tension = peak_tension.max(snap.surface_tension);
            let pb = snap
                .elements
                .iter()
                .find(|e| e.element.id == ElementId::MediaPlayback)
                .unwrap();
            max_press = max_press.max(pb.press_compression);
        }
        assert!(peak_tension > skin.geometry.surface_tension + 0.05);
        assert!(max_press > 0.9);
        let settled_split = engine.snapshot();
        assert!(engine.is_settled());
        assert!(settled_split.secondary.is_some());
        assert_eq!(settled_split.bubble_separation, 1.0);
        assert!((settled_split.surface_tension - skin.geometry.surface_tension).abs() < 0.01);
        assert!(settled_split.hover_ack > 0.99);
        assert!(
            (settled_split.proximity_glow - 0.8 * skin.interaction.proximity_response).abs() < 0.01
        );

        // Merge back to single pill and release press.
        single.drop_receptive = true;
        engine.sync(&single, PointerState::default(), &skin, false, 1000.0);
        assert!(engine.snapshot().secondary.is_some());
        for i in 1..=60 {
            engine.step(1000.0 + f64::from(i) * 16.0, &skin, false);
        }
        let merged = engine.snapshot();
        assert!(engine.is_settled());
        assert!(merged.secondary.is_none());
        assert_eq!(merged.bubble_separation, 0.0);
        assert_eq!(merged.drop_receptive, 1.0);
    }

    #[test]
    fn reduced_motion_snaps_immediately_and_converges_settled() {
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let expanded = expanded_media_scene(2, Artwork::Placeholder);

        // 1) Explicit `reduced = true`.
        let obsidian = Skin::default();
        let mut engine = PhysicsEngine::new();
        engine.sync(&compact, PointerState::default(), &obsidian, false, 0.0);
        engine.sync(&expanded, PointerState::default(), &obsidian, true, 16.0);
        let snap = engine.snapshot();
        assert!(engine.is_settled());
        assert!(snap.settled);
        assert_eq!(snap.primary, expanded.primary);
        assert_eq!(snap.elements.len(), expanded.elements.len());
        assert!(
            snap.elements
                .iter()
                .all(|e| !e.retiring && e.opacity == 1.0 && e.scale == 1.0)
        );

        // 2) `skin.motion_physics.reduced_motion == Some(true)`.
        let mut skin_reduced = obsidian.clone();
        skin_reduced.motion_physics.reduced_motion = Some(true);
        engine.reset();
        engine.sync(
            &expanded,
            PointerState::default(),
            &skin_reduced,
            false,
            0.0,
        );
        assert!(engine.is_settled());

        // 3) `skin.duration.is_zero()` (Monochrome preset).
        let mono = Skin::parse(Preset::Monochrome.source()).unwrap();
        engine.reset();
        engine.sync(&expanded, PointerState::default(), &mono, false, 0.0);
        assert!(engine.is_settled());
        assert_eq!(engine.snapshot().primary, expanded.primary);
    }

    #[test]
    fn variable_frame_times_and_visibility_cycle_and_completion_flash() {
        let skin = Skin::default();
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let mut expanded = expanded_media_scene(1, Artwork::Placeholder);
        expanded.completion_glow = true;

        // Variable frame steps match 60 Hz at 320 ms.
        let mut e_var = PhysicsEngine::new();
        e_var.sync(&compact, PointerState::default(), &skin, true, 0.0);
        e_var.sync(&expanded, PointerState::default(), &skin, false, 0.0);
        let var_dts = [
            11.0, 23.0, 7.5, 19.0, 14.5, 29.0, 8.0, 17.0, 21.0, 15.0, 12.0, 24.0, 9.0, 18.0, 16.0,
            14.0, 22.0, 15.0, 25.0,
        ];
        let mut t = 0.0;
        for dt in var_dts {
            t += dt;
            e_var.step(t, &skin, false);
        }
        assert!((t - 320.0).abs() < 1e-6);
        let s_var = e_var.snapshot();
        let s_60 = run_at_hz(&compact, &expanded, &skin, 60.0, 320.0);
        assert!((s_var.primary.rect.w - s_60.primary.rect.w).abs() < 0.05);
        assert!((s_var.completion_flash - s_60.completion_flash).abs() < 0.02);
        assert!(s_var.completion_flash > 0.8);

        // Hiding visibility fades out and converges to settled && !visible.
        let mut hidden = expanded.clone();
        hidden.visible = false;
        hidden.completion_glow = false;
        e_var.sync(&hidden, PointerState::default(), &skin, false, 320.0);
        for i in 1..=60 {
            e_var.step(320.0 + f64::from(i) * 16.0, &skin, false);
        }
        assert!(e_var.is_settled());
        assert!(!e_var.snapshot().visible);
        assert!(e_var.snapshot().elements.is_empty());

        // Non-monotonic or NaN timestamps never corrupt state or regress clock.
        e_var.sync(&compact, PointerState::default(), &skin, false, 1000.0);
        let before = e_var.snapshot();
        let after_nan = e_var.step(f64::NAN, &skin, false);
        assert_eq!(after_nan.primary, before.primary);
        let after_back = e_var.step(900.0, &skin, false);
        assert_eq!(after_back.primary, before.primary);
        let after_sub_back = e_var.step(950.0, &skin, false);
        assert_eq!(after_sub_back.primary, before.primary);
    }

    #[test]
    fn sync_pointer_only_and_snapshot_into_avoid_reconcile_and_realloc() {
        let skin = Skin::default();
        let expanded = expanded_media_scene(1, Artwork::Placeholder);
        let compact = compact_media_scene(1, Artwork::Placeholder);

        let mut engine = PhysicsEngine::new();
        engine.sync(&expanded, PointerState::default(), &skin, true, 0.0);
        // Start retiring elements by syncing compact, then test sync_pointer_only keeps them intact.
        engine.sync(&compact, PointerState::default(), &skin, false, 16.0);
        let tracks_cap_before = engine.tracks.capacity();
        let retiring_count_before = engine.tracks.iter().filter(|t| t.retiring).count();
        assert!(retiring_count_before > 0);

        let mut reusable_snap = engine.snapshot();
        let elem_cap = reusable_snap.elements.capacity().max(16);
        reusable_snap.elements.reserve(elem_cap);
        let buf_cap_before = reusable_snap.elements.capacity();

        let ptr = PointerState {
            inside_canvas: true,
            scene_pos: [120.0, 19.0],
            proximity: 0.9,
            hover_zone: HoverZone::Primary,
            hot: Some(ElementId::MediaPlayback),
            pressed: Some(ElementId::MediaPlayback),
            focused: None,
        };
        engine.sync_pointer_only(ptr, &skin, false, 32.0);
        assert_eq!(engine.tracks.capacity(), tracks_cap_before);
        assert_eq!(
            engine.tracks.iter().filter(|t| t.retiring).count(),
            retiring_count_before
        );

        engine.step(48.0, &skin, false);
        engine.snapshot_into(&mut reusable_snap);
        assert_eq!(reusable_snap.elements.capacity(), buf_cap_before);
        let fresh = engine.snapshot();
        assert_eq!(reusable_snap.hover_ack, fresh.hover_ack);
        assert_eq!(reusable_snap.proximity_glow, fresh.proximity_glow);
        assert_eq!(reusable_snap.content_offset, fresh.content_offset);
        assert_eq!(reusable_snap.elements.len(), fresh.elements.len());
        assert!(reusable_snap.hover_ack > 0.05);
        assert!(reusable_snap.proximity_glow > 0.03);
        engine.step(64.0, &skin, false);
        engine.step(80.0, &skin, false);
        engine.snapshot_into(&mut reusable_snap);
        assert!(reusable_snap.hover_ack > 0.3);
        assert!(reusable_snap.proximity_glow > 0.18);
        assert!(reusable_snap.content_offset[0].abs() > 0.05);
        let pb = reusable_snap
            .elements
            .iter()
            .find(|e| e.element.id == ElementId::MediaPlayback)
            .unwrap();
        assert!(pb.press_compression > 0.15);
    }

    #[test]
    fn resurrecting_retiring_track_preserves_opacity_and_immediate_space_gate() {
        let skin = Skin::default();
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let expanded = expanded_media_scene(1, Artwork::Placeholder);

        let mut engine = PhysicsEngine::new();
        engine.sync(&expanded, PointerState::default(), &skin, true, 0.0);

        // Immediate space-gate readiness check: add MediaWaveform on an already wide shell.
        let mut with_wave = expanded.clone();
        with_wave.elements.push(LiquidElement {
            id: ElementId::MediaWaveform,
            bubble: BubbleAssignment::Primary,
            bounds: FRect::new(40.0, 10.0, 16.0, 16.0),
            action: None,
            accessible_name: "Playing",
            enabled: false,
            min_shell_width: 0.0,
            min_shell_height: 0.0,
            anchor: None,
            kind: ElementKind::Symbol {
                symbol: Symbol::Wave(true),
            },
        });
        engine.sync(&with_wave, PointerState::default(), &skin, false, 16.0);
        let wave_track = engine
            .tracks
            .iter()
            .find(|t| t.element.id == ElementId::MediaWaveform)
            .unwrap();
        assert!(
            wave_track.emerged && wave_track.opacity.target == 1.0,
            "newly reconciled track fitting shell must arm opacity immediately"
        );

        // Collapse toward compact so MediaArtist starts retiring mid-fade.
        engine.sync(&compact, PointerState::default(), &skin, false, 32.0);
        let mid_snap = engine.step(64.0, &skin, false);
        let mid_artist = mid_snap
            .elements
            .iter()
            .find(|e| e.element.id == ElementId::MediaArtist)
            .unwrap();
        assert!(mid_artist.retiring);
        let opacity_before_resurrect = mid_artist.opacity;
        assert!(opacity_before_resurrect > 0.25 && opacity_before_resurrect < 0.95);

        // Reverse back to expanded: MediaArtist must NOT snap opacity to 0.0.
        engine.sync(&expanded, PointerState::default(), &skin, false, 64.0);
        let after_resurrect = engine.snapshot();
        let resurrected = after_resurrect
            .elements
            .iter()
            .find(|e| e.element.id == ElementId::MediaArtist)
            .unwrap();
        assert!(!resurrected.retiring);
        assert!(
            (resurrected.opacity - opacity_before_resurrect).abs() < 1e-4,
            "resurrected track snapped opacity: {opacity_before_resurrect} -> {}",
            resurrected.opacity
        );

        let next_step = engine.step(80.0, &skin, false);
        let next_artist = next_step
            .elements
            .iter()
            .find(|e| e.element.id == ElementId::MediaArtist)
            .unwrap();
        assert!(
            next_artist.opacity > 0.2,
            "resurrected track must continue smoothly without dropping to 0: {}",
            next_artist.opacity
        );
    }

    #[test]
    fn slow_skin_merge_completes_without_midair_pop() {
        let mut slow_skin = Skin::default();
        slow_skin.motion_physics.stiffness = 55.0;
        slow_skin.motion_physics.damping = 14.0;
        slow_skin.motion_physics.mass = 2.2;

        let compact = compact_media_scene(1, Artwork::Placeholder);
        let mut split = compact.clone();
        split.split_active = true;
        split.secondary = Some(SurfaceSpec {
            rect: FRect::new(122.0, 0.0, 96.0, 38.0),
            corner_radius: 19.0,
        });
        split.elements.push(LiquidElement {
            id: ElementId::FocusIndicator,
            bubble: BubbleAssignment::Secondary,
            bounds: FRect::new(134.0, 10.0, 18.0, 18.0),
            action: None,
            accessible_name: "Focus",
            enabled: false,
            min_shell_width: 0.0,
            min_shell_height: 0.0,
            anchor: None,
            kind: ElementKind::Symbol {
                symbol: Symbol::Signal,
            },
        });

        let mut engine = PhysicsEngine::new();
        engine.sync(&split, PointerState::default(), &slow_skin, true, 0.0);
        engine.sync(&compact, PointerState::default(), &slow_skin, false, 16.0);

        let mut prev_snap = engine.snapshot();
        let mut t = 32.0;
        let mut detached_cleanly = false;
        while t <= 4000.0 {
            let snap = engine.step(t, &slow_skin, false);
            if let Some(ps) = prev_snap.secondary
                && snap.secondary.is_none()
            {
                let pp = prev_snap.primary;
                let gap = ps.rect.x - pp.rect.right();
                assert!(
                    gap <= 0.5,
                    "slow skin popped secondary in mid-air at t={t}ms with gap={gap}"
                );
                assert!(
                    snap.bubble_separation == 0.0,
                    "separation must be done when secondary detaches"
                );
                detached_cleanly = true;
                break;
            }
            prev_snap = snap;
            t += 16.0;
        }
        assert!(detached_cleanly, "slow skin merge did not complete");
        while !engine.is_settled() && t <= 6000.0 {
            engine.step(t, &slow_skin, false);
            t += 16.0;
        }
        assert!(engine.is_settled());
        assert!(engine.snapshot().secondary.is_none());
    }

    #[test]
    fn music_to_idle_fades_ambient_weight_before_clearing_previous_artwork() {
        let skin = Skin::default();
        let cover = Artwork::Cover(Arc::from([77u8; 16]));
        let music = compact_media_scene(1, cover.clone());
        let idle = LiquidScene {
            visible: true,
            primary: SurfaceSpec {
                rect: FRect::new(-46.0, 0.0, 92.0, 28.0),
                corner_radius: 14.0,
            },
            secondary: None,
            split_active: false,
            expanded_primary: false,
            expanded_secondary: false,
            track_revision: 1,
            active_card: Card::Activity,
            active_device: None,
            completion_glow: false,
            drop_receptive: false,
            media_playing: false,
            ambient_artwork: None,
            elements: vec![make_label(
                ElementId::DormantTime,
                "09:41",
                FRect::new(-18.0, 0.0, 48.0, 28.0),
                0.0,
                0.0,
                None,
            )],
        };

        let mut engine = PhysicsEngine::new();
        engine.sync(&music, PointerState::default(), &skin, true, 0.0);
        assert_eq!(engine.snapshot().ambient_weight, 1.0);
        assert_eq!(engine.snapshot().current_artwork, Some(cover.clone()));

        engine.sync(&idle, PointerState::default(), &skin, false, 16.0);
        let at_start = engine.snapshot();
        assert_eq!(at_start.current_artwork, None);
        assert_eq!(at_start.previous_artwork, Some(cover.clone()));
        assert_eq!(at_start.ambient_weight, 1.0);

        let mid = engine.step(200.0, &skin, false);
        assert_eq!(mid.previous_artwork, Some(cover.clone()));
        assert!(mid.ambient_weight > 0.05 && mid.ambient_weight < 0.95);

        // Repeated Idle sync mid-fade must preserve previous_artwork until settled.
        engine.sync(&idle, PointerState::default(), &skin, false, 216.0);
        assert_eq!(engine.snapshot().previous_artwork, Some(cover));

        let mut t = 232.0;
        while t <= 1600.0 && !engine.is_settled() {
            engine.step(t, &skin, false);
            t += 16.0;
        }
        let end = engine.snapshot();
        assert!(engine.is_settled());
        assert_eq!(end.ambient_weight, 0.0);
        assert_eq!(end.previous_artwork, None);
        assert_eq!(end.current_artwork, None);
    }

    #[test]
    fn media_waveform_fast_retire_and_tall_secondary_merge_choreography() {
        let skin = Skin::default();

        // 1. MediaWaveform retires cleanly within ~80-110 ms before MediaPrevious emerges.
        let mut with_wave = compact_media_scene(1, Artwork::Placeholder);
        with_wave.elements.push(LiquidElement {
            id: ElementId::MediaWaveform,
            bubble: BubbleAssignment::Primary,
            bounds: FRect::new(40.0, 10.0, 16.0, 16.0),
            action: None,
            accessible_name: "Playing",
            enabled: false,
            min_shell_width: 0.0,
            min_shell_height: 0.0,
            anchor: None,
            kind: ElementKind::Symbol {
                symbol: Symbol::Wave(true),
            },
        });
        let expanded = expanded_media_scene(1, Artwork::Placeholder);
        let mut engine = PhysicsEngine::new();
        engine.sync(&with_wave, PointerState::default(), &skin, true, 0.0);
        engine.sync(&expanded, PointerState::default(), &skin, false, 0.0);

        for step_ms in [15.0, 30.0, 45.0, 60.0, 75.0] {
            engine.step(step_ms, &skin, false);
        }
        let at_90 = engine.step(90.0, &skin, false);
        if let Some(wave) = at_90
            .elements
            .iter()
            .find(|e| e.element.id == ElementId::MediaWaveform)
        {
            assert!(
                wave.opacity < 0.05,
                "MediaWaveform should fade below 0.05 by 90 ms, got {}",
                wave.opacity
            );
        }
        let at_120 = engine.step(120.0, &skin, false);
        assert!(
            !at_120
                .elements
                .iter()
                .any(|e| e.element.id == ElementId::MediaWaveform),
            "MediaWaveform should be pruned by 120 ms"
        );

        // 2. Tall expanded secondary Focus card (90 DIP) merging back into compact Music (36 DIP)
        //    must collapse height promptly without leaving an L-shaped boot at ~67 ms.
        let compact = compact_media_scene(1, Artwork::Placeholder);
        let mut tall_split = compact.clone();
        tall_split.primary = SurfaceSpec {
            rect: FRect::new(-105.0, 0.0, 210.0, 36.0),
            corner_radius: 18.0,
        };
        tall_split.split_active = true;
        tall_split.expanded_secondary = true;
        tall_split.secondary = Some(SurfaceSpec {
            rect: FRect::new(115.0, 0.0, 210.0, 90.0),
            corner_radius: 24.0,
        });

        engine.reset();
        engine.sync(&tall_split, PointerState::default(), &skin, true, 0.0);
        let mut target_compact = compact.clone();
        target_compact.primary = tall_split.primary;
        engine.sync(&target_compact, PointerState::default(), &skin, false, 0.0);

        for step_ms in [16.0, 33.0, 50.0] {
            engine.step(step_ms, &skin, false);
        }
        let at_67 = engine.step(67.0, &skin, false);
        let sec_67 = at_67.secondary.unwrap();
        assert!(
            sec_67.rect.h <= 52.0,
            "tall secondary height should tuck down near primary by 67 ms, got {}",
            sec_67.rect.h
        );
        assert!(
            sec_67.rect.w <= 95.0,
            "tall secondary width should tuck down smoothly by 67 ms, got {}",
            sec_67.rect.w
        );
    }
}
