use std::io;
use std::time::Duration;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};

use super::panel::{Action, Bounds, Button, Panel, Size};

// The old and new layouts crossfade briefly around the midpoint while the
// shell itself resizes continuously.
const CROSSFADE_START: f32 = 0.35;
const CROSSFADE_END: f32 = 0.65;

#[derive(Clone, Copy)]
struct Transition {
    start: Duration,
    duration: Duration,
    from: [f32; 2],
    to: [f32; 2],
    // Initial velocity in layout units per millisecond, carried across a
    // mid-transition retarget so a reversal never jumps or resets abruptly.
    velocity: [f32; 2],
    out0: f32,
    in0: f32,
}

#[derive(Clone, Copy)]
pub struct Geometry {
    dpi: i32,
    pub size: Size,
    pub alpha: u8,
    transition: Option<Transition>,
    position: [f32; 2],
    velocity: [f32; 2],
    out_alpha: f32,
    in_alpha: f32,
    out_panel: Size,
    in_panel: Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Body,
    Disabled,
    Control(Action),
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Geometry {
    pub fn new(dpi: i32, size: Size) -> Self {
        Self {
            dpi,
            size,
            alpha: 255,
            transition: None,
            position: [size.width as f32, size.height as f32],
            velocity: [0.; 2],
            out_alpha: 0.,
            in_alpha: 1.,
            out_panel: size,
            in_panel: size,
        }
    }

    fn complete(&mut self, size: Size, position: [f32; 2]) {
        self.size = size;
        self.position = position;
        self.velocity = [0.; 2];
        self.transition = None;
        self.out_alpha = 0.;
        self.in_alpha = 1.;
        self.out_panel = size;
        self.in_panel = size;
        self.alpha = 255;
    }

    pub fn animate_to(&mut self, size: Size, now: Duration, duration: Duration) {
        // Sample the current curve at the retarget instant so reversals start
        // from the continuous size, opacity weights and velocity.
        self.advance(now);
        let target = [size.width as f32, size.height as f32];
        if duration.is_zero() {
            self.complete(size, target);
            return;
        }
        let delta = [target[0] - self.position[0], target[1] - self.position[1]];
        if delta[0].abs() < 0.001 && delta[1].abs() < 0.001 {
            self.complete(size, target);
            return;
        }
        let transitioning = self.transition.is_some();
        // Keep both layer weights continuous across a retarget. Reversing back
        // to the outgoing layout swaps the layers instead of restarting the
        // crossfade; a third layout inherits the currently dominant layer.
        let (out_panel, out0, in0) = if transitioning {
            if size == self.out_panel {
                (self.in_panel, self.in_alpha, self.out_alpha)
            } else if size == self.in_panel {
                (self.out_panel, self.out_alpha, self.in_alpha)
            } else if self.out_alpha > self.in_alpha {
                (self.out_panel, self.out_alpha, 1. - self.out_alpha)
            } else {
                (self.in_panel, self.in_alpha, 1. - self.in_alpha)
            }
        } else {
            (self.size, 1., 0.)
        };
        let duration_ms = duration.as_secs_f32() * 1000.0;
        let mut velocity = self.velocity;
        for (axis, velocity) in velocity.iter_mut().enumerate() {
            // Bound the carried tangent to the monotone Hermite interval so a
            // retarget never overshoots its destination or leaves the shell.
            let span = delta[axis].abs();
            let limit = 3. * span;
            let tangent = *velocity * duration_ms;
            let tangent = if delta[axis] >= 0. {
                tangent.clamp(0., limit)
            } else {
                tangent.clamp(-limit, 0.)
            };
            *velocity = tangent / duration_ms;
        }
        self.out_panel = out_panel;
        self.in_panel = size;
        self.out_alpha = out0;
        self.in_alpha = in0;
        self.alpha = 255;
        self.transition = Some(Transition {
            start: now,
            duration,
            from: self.position,
            to: target,
            velocity,
            out0,
            in0,
        });
    }

    pub fn animating(&self) -> bool {
        self.transition.is_some()
    }

    /// True while the outgoing layer is the dominant, fading layer.
    pub fn outgoing(&self) -> bool {
        self.transition.is_some() && self.out_alpha > self.in_alpha
    }

    pub fn outgoing_alpha(self) -> f32 {
        self.out_alpha
    }

    pub fn incoming_alpha(self) -> f32 {
        self.in_alpha
    }

    /// Layout size of the layer fading out during the current transition.
    pub fn outgoing_size(self) -> Size {
        self.out_panel
    }

    /// Native-scale layout origin for a layer inside the resizing shell.
    /// Keep the expanded header at the top. The compact player follows
    /// the bottom edge so the two titles don't crossfade over each other.
    pub fn layer_origin(self, panel: &Panel) -> POINT {
        let extra = self.px(self.size.height) - self.px(panel.size.height);
        POINT {
            x: (self.px(self.size.width) - self.px(panel.size.width)) / 2,
            y: if panel.divider {
                0
            } else if extra > 0
                && panel
                    .buttons
                    .iter()
                    .any(|b| matches!(b.action, Action::Media(_)))
            {
                extra
            } else {
                extra / 2
            },
        }
    }

    pub fn advance(&mut self, now: Duration) {
        let Some(t) = self.transition else { return };
        let elapsed = now.saturating_sub(t.start);
        if elapsed >= t.duration {
            let size = Size {
                width: t.to[0].round().max(0.) as i32,
                height: t.to[1].round().max(0.) as i32,
            };
            self.complete(size, t.to);
            return;
        }
        let s = elapsed.as_secs_f32() / t.duration.as_secs_f32();
        let s2 = s * s;
        let s3 = s2 * s;
        let h00 = 2. * s3 - 3. * s2 + 1.;
        let h10 = s3 - 2. * s2 + s;
        let h01 = -2. * s3 + 3. * s2;
        let dh00 = 6. * s2 - 6. * s;
        let dh10 = 3. * s2 - 4. * s + 1.;
        let dh01 = -6. * s2 + 6. * s;
        let duration_ms = t.duration.as_secs_f32() * 1000.;
        for axis in 0..2 {
            let p0 = t.from[axis];
            let p1 = t.to[axis];
            let m0 = t.velocity[axis] * duration_ms;
            self.position[axis] = (h00 * p0 + h10 * m0 + h01 * p1).max(0.);
            self.velocity[axis] = (dh00 * p0 + dh10 * m0 + dh01 * p1) / duration_ms;
        }
        self.size = Size {
            width: self.position[0].round().max(0.) as i32,
            height: self.position[1].round().max(0.) as i32,
        };
        let crossfade = smoothstep(CROSSFADE_START, CROSSFADE_END, s);
        self.out_alpha = t.out0 * (1. - crossfade);
        self.in_alpha = t.in0 + (1. - t.in0) * crossfade;
        self.alpha = 255;
    }

    pub fn px(self, dip: i32) -> i32 {
        (dip * self.dpi + 48) / 96
    }

    /// Device pixels per layout unit, used for sub-pixel glass thickness.
    pub fn dip(self) -> f32 {
        self.dpi as f32 / 96.
    }

    pub fn dpi(self) -> i32 {
        self.dpi
    }

    pub fn rect(self, Bounds(x, y, width, height): Bounds) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + width),
            bottom: self.px(y + height),
        }
    }

    // Draw and hit-test at native pixel scale inside the resizing shell. The
    // shell's rounded backdrop clips the layer to the visible shape.
    pub fn fit(self, panel: &Panel) -> (Self, POINT) {
        let content = Self::new(self.dpi, panel.size);
        let origin = self.layer_origin(panel);
        (content, origin)
    }

    /// Window-local bounds shared by pointer input and UI Automation. The
    /// incoming layout can extend beyond the shell or still be invisible.
    pub fn button_rect(self, panel: &Panel, button: &Button) -> Option<RECT> {
        if self.outgoing() {
            return None;
        }
        self.clipped_rect(panel, button)
    }

    fn clipped_rect(self, panel: &Panel, button: &Button) -> Option<RECT> {
        let origin = self.layer_origin(panel);
        let bounds = if panel.buttons.len() == 1
            && matches!(
                button.action,
                Action::Timer(inv_island::TimerAction::Done(_))
            ) {
            // The compact completion mark is one large dismissal target.
            Bounds(0, 0, panel.size.width, panel.size.height)
        } else {
            button.bounds
        };
        let r = self.rect(bounds);
        let clipped = RECT {
            left: (origin.x + r.left).max(0),
            top: (origin.y + r.top).max(0),
            right: (origin.x + r.right).min(self.px(self.size.width)),
            bottom: (origin.y + r.bottom).min(self.px(self.size.height)),
        };
        (clipped.left < clipped.right && clipped.top < clipped.bottom).then_some(clipped)
    }

    pub fn hit(self, panel: &Panel, point: POINT) -> Hit {
        let width = self.px(self.size.width);
        let height = self.px(self.size.height);
        if point.x < 0 || point.y < 0 || point.x >= width || point.y >= height {
            return Hit::Disabled;
        }
        let (content, origin) = self.fit(panel);
        let x = point.x - origin.x;
        let y = point.y - origin.y;
        let layer_width = content.px(panel.size.width);
        let layer_height = content.px(panel.size.height);
        // The active layer is clipped by the animated shell. Points outside it
        // belong to the fading/background area and must not dispatch input.
        if x < 0 || y < 0 || x >= layer_width || y >= layer_height {
            return Hit::Disabled;
        }
        if self.outgoing() && panel.size != self.out_panel {
            return Hit::Disabled;
        }
        for button in &panel.buttons {
            if let Some(rect) = self.clipped_rect(panel, button)
                && (rect.left..rect.right).contains(&point.x)
                && (rect.top..rect.bottom).contains(&point.y)
            {
                return if button.enabled && !self.outgoing() {
                    Hit::Control(button.action)
                } else {
                    Hit::Disabled
                };
            }
        }
        Hit::Body
    }

    pub fn position(self, offset_x: i32) -> io::Result<POINT> {
        let info = primary_info()?;
        Ok(self.anchor(info.rcMonitor, info.rcWork, offset_x))
    }

    pub fn anchor(self, screen: RECT, work: RECT, offset_x: i32) -> POINT {
        let width = self.px(self.size.width);
        let height = self.px(self.size.height);
        let offset =
            (i64::from(offset_x) * i64::from(self.dpi) + 48 * i64::from(offset_x.signum())) / 96;
        let center = screen.left + (screen.right - screen.left - width) / 2;
        POINT {
            x: (i64::from(center) + offset).clamp(
                i64::from(work.left),
                i64::from((work.right - width).max(work.left)),
            ) as i32,
            y: (screen.top + self.px(8)).clamp(work.top, (work.bottom - height).max(work.top)),
        }
    }

    pub fn rescale(&mut self, dpi: i32) {
        self.dpi = dpi;
    }
}

fn primary() -> HMONITOR {
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

pub fn primary_info() -> io::Result<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(primary(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

pub fn primary_dpi() -> i32 {
    let (mut x, mut y) = (0, 0);
    unsafe {
        if GetDpiForMonitor(primary(), MDT_EFFECTIVE_DPI, &mut x, &mut y) >= 0 && x > 0 {
            x as i32
        } else {
            GetDpiForSystem() as i32
        }
    }
}
