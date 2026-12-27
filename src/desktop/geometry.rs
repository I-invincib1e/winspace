use std::io;
use std::time::Duration;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};

use super::panel::{Action, Bounds, Panel, Size};

#[derive(Clone, Copy)]
struct Transition {
    start: Duration,
    duration: Duration,
    from: Size,
    to: Size,
    outgoing: bool,
}

#[derive(Clone, Copy)]
pub struct Geometry {
    dpi: i32,
    pub size: Size,
    pub alpha: u8,
    transition: Option<Transition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Body,
    Disabled,
    Control(Action),
}

impl Geometry {
    pub fn new(dpi: i32, size: Size) -> Self {
        Self {
            dpi,
            size,
            alpha: 255,
            transition: None,
        }
    }

    pub fn animate_to(&mut self, size: Size, now: Duration, duration: Duration) {
        if duration.is_zero() {
            self.size = size;
        }
        self.transition = (self.size != size).then_some(Transition {
            start: now,
            duration,
            from: self.size,
            to: size,
            outgoing: true,
        });
        self.alpha = 255;
    }

    pub fn animating(&self) -> bool {
        self.transition.is_some()
    }

    pub fn outgoing(&self) -> bool {
        self.transition.is_some_and(|t| t.outgoing)
    }

    pub fn advance(&mut self, now: Duration) {
        let Some(t) = self.transition else { return };
        let elapsed = now.saturating_sub(t.start);
        if elapsed >= t.duration {
            self.size = t.to;
            self.alpha = 255;
            self.transition = None;
            return;
        }
        let progress = elapsed.as_secs_f32() / t.duration.as_secs_f32();
        self.transition = Some(Transition {
            outgoing: progress < 0.5,
            ..t
        });
        let ease = progress * progress * (3.0 - 2.0 * progress);
        let lerp = |a: i32, b: i32| a + ((b - a) as f32 * ease).round() as i32;
        self.size = Size {
            width: lerp(t.from.width, t.to.width),
            height: lerp(t.from.height, t.to.height),
        };
        self.alpha = (255.0 - 42.0 * (std::f32::consts::PI * progress).sin()) as u8;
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

    // Scale both dimensions together during the handoff between layouts.
    // Pointer routing uses exactly the same transform as the canvas.
    pub fn fit(self, panel: &Panel) -> (Self, POINT) {
        let dpi = self
            .dpi
            .min(self.dpi * self.size.width / panel.size.width)
            .min(self.dpi * self.size.height / panel.size.height);
        let content = Self { dpi, ..self };
        let origin = POINT {
            x: (self.px(self.size.width) - content.px(panel.size.width)) / 2,
            y: (self.px(self.size.height) - content.px(panel.size.height)) / 2,
        };
        (content, origin)
    }

    pub fn hit(self, panel: &Panel, point: POINT) -> Hit {
        let (content, origin) = self.fit(panel);
        let x = point.x - origin.x;
        let y = point.y - origin.y;
        if let [button] = panel.buttons.as_slice()
            && matches!(
                button.action,
                Action::Timer(inv_island::TimerAction::Done(_))
            )
        {
            return Hit::Control(button.action);
        }
        for button in &panel.buttons {
            let rect = content.rect(button.bounds);
            if (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y) {
                return if button.enabled {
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
