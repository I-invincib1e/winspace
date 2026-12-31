mod accessibility;
mod clipboard;
mod controller;
mod geometry;
mod input;
mod liquid;
mod media;
mod paint;
mod panel;
mod profile;
mod shelf;
mod skins;
#[cfg(feature = "skydive")]
mod skydive;
#[cfg(test)]
mod tests;
mod tray;

use std::cell::{Cell, RefCell};
use std::io::{self, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use inv_island::{Card, Clock, Event, NoteEdit, Pointer};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CancelWaitableTimer, CreateMutexW,
    CreateWaitableTimerExW, INFINITE, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

use crate::skin::Preset;
use controller::{Command, Controller, SettingsPage, SystemChange};
use geometry::{Geometry, Hit};
use panel::Panel;

const DEADLINE: usize = 1;
const FALLBACK_REFRESH_HZ: u32 = 60;

fn frame_period(refresh_hz: u32) -> Duration {
    let hz = if (24..=1000).contains(&refresh_hz) {
        refresh_hz
    } else {
        FALLBACK_REFRESH_HZ
    };
    Duration::from_nanos(1_000_000_000 / u64::from(hz))
}

fn display_refresh_hz() -> u32 {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: A current-settings query writes into the sized DEVMODEW.
    let ok = unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut mode) };
    if ok != 0 { mode.dmDisplayFrequency } else { 0 }
}

// Advance one absolute frame grid step beyond `now`, skipping any missed
// slots so a slow frame never triggers a catch-up burst.
fn next_grid_deadline(due: Instant, now: Instant, period: Duration) -> Instant {
    if period.is_zero() || due > now {
        return due;
    }
    let behind = now.saturating_duration_since(due).as_nanos();
    let period_ns = period.as_nanos().max(1);
    let steps = (behind / period_ns + 1).min(u128::from(u32::MAX)) as u32;
    let advance = period.checked_mul(steps).unwrap_or(period);
    due.checked_add(advance).unwrap_or(now + period)
}

fn wait_ticks(delay: Duration) -> i64 {
    let ticks = delay
        .as_nanos()
        .saturating_add(99)
        .div_euclid(100)
        .clamp(1, i64::MAX as u128);
    -(ticks as i64)
}

fn timeout_millis(delay: Duration) -> u32 {
    delay
        .as_nanos()
        .saturating_add(999_999)
        .div_euclid(1_000_000)
        .clamp(1, u32::MAX as u128) as u32
}

fn motion_now() -> Duration {
    MOTION_START.with(Instant::elapsed)
}

// Cancellation can leave an already-expired auto-reset timer signaled, which
// would make the next wait return immediately. Consume that stale signal so a
// fresh animation starts on a quiet timer.
unsafe fn stop_timer(handle: HANDLE) {
    unsafe {
        CancelWaitableTimer(handle);
        WaitForSingleObject(handle, 0);
    }
}

struct Uptime;
impl Clock for Uptime {
    fn now(&self) -> Duration {
        // Tick count includes suspend and ignores wall clock changes.
        Duration::from_millis(unsafe { GetTickCount64() })
    }
}

struct Window {
    ui: Controller,
    drop_target: Option<shelf::Registration>,
    adapter: Option<media::Adapter>,
    loader: Option<skins::Loader>,
    reduced: bool,
    tracker: Option<input::ForegroundTracker>,
    geometry: Geometry,
    previous: Option<Panel>,
    inside: bool,
    hot: Option<panel::Action>,
    pressed: Option<Hit>,
    return_to: HWND,
}

impl Window {
    fn new() -> Self {
        let geometry = Geometry::new(
            geometry::primary_dpi(),
            panel::Size {
                width: 96,
                height: 28,
            },
        );
        Self {
            ui: Controller::new(),
            drop_target: None,
            adapter: None,
            loader: None,
            reduced: reduced_motion(),
            tracker: None,
            geometry,
            previous: None,
            inside: false,
            hot: None,
            pressed: None,
            return_to: null_mut(),
        }
    }

    fn hit(&self, point: POINT) -> Hit {
        // A second body click can reverse a resize immediately. While the
        // old layout dominates, its buttons are inert and mask the body.
        let panel = if self.geometry.outgoing() {
            &self.previous
        } else {
            &self.ui.panel
        };
        panel
            .as_ref()
            .map_or(Hit::Disabled, |p| self.geometry.hit(p, point))
    }

    fn pointer(&mut self, point: POINT, down: bool) -> (Option<Hit>, bool) {
        let hit = self.hit(point);
        let action = match hit {
            Hit::Control(action) => Some(action),
            _ => None,
        };
        if down {
            self.pressed = Some(hit);
            let changed = self.hot != action;
            self.hot = action;
            (None, changed || action.is_some())
        } else {
            let pressed = self.pressed.take();
            let click = pressed.filter(|pressed| *pressed == hit);
            let changed = self.hot != action;
            self.hot = action;
            let repaint = changed || matches!(pressed, Some(Hit::Control(_)));
            (click, repaint)
        }
    }
}

// Single UI thread. Release mutable borrows before Win32 calls that can dispatch
// nested messages (painting, changing focus, displaying menus or resizing).
thread_local! {
    static WINDOW: RefCell<Window> = RefCell::new(Window::new());
    static LIQUID: RefCell<Option<liquid::bridge::LiquidHost>> = const { RefCell::new(None) };
    static LIQUID_ACTIVE: Cell<bool> = const { Cell::new(false) };
    // A non-input desktop cannot supply GetCursorPos. Retain the last local
    // test message in screen coordinates for the deadline recheck after resize.
    #[cfg(feature = "profile")]
    static TEST_CURSOR: Cell<Option<POINT>> = const { Cell::new(None) };
    static TREE: accessibility::Tree = accessibility::Tree::default();
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static MOTION_START: Instant = Instant::now();
    static TRACE: Cell<Option<Instant>> = const { Cell::new(None) };
    static ACQUIRING_FOCUS: Cell<bool> = const { Cell::new(false) };
    #[cfg(feature = "assistant")]
    static ASSISTANT: RefCell<Option<crate::assistant::AssistantHost>> = const { RefCell::new(None) };
}

fn liquid_enabled() -> bool {
    LIQUID_ACTIVE.get()
}

fn private_harness() -> bool {
    std::env::args_os().any(|a| a == "--test-desktop")
        && std::env::var("INV_M5_DESKTOP").is_ok_and(|v| v.starts_with("INV-Test-"))
}

fn single_instance() -> io::Result<Option<OwnedHandle>> {
    // SAFETY: CreateMutexW returns an owned kernel handle, including on duplicate launch.
    unsafe {
        // The unswitched harness must coexist with a user's running copy.
        let name = if private_harness() {
            w!("Local\\INVIsland.TestDesktop")
        } else {
            w!("Local\\INVIsland.Desktop")
        };
        let raw = CreateMutexW(null(), 0, name);
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let duplicate = GetLastError() == ERROR_ALREADY_EXISTS;
        let handle = OwnedHandle::from_raw_handle(raw);
        Ok((!duplicate).then_some(handle))
    }
}

pub fn run() -> io::Result<()> {
    profile::init();
    if std::env::args_os().any(|arg| arg == "--trace-frames") {
        TRACE.set(Some(Instant::now()));
    }
    let Some(_instance) = single_instance()? else {
        return Ok(());
    };
    let _apartment = accessibility::Apartment::start()?;
    // SAFETY: The class, callback, hook, window and message loop share a thread.
    // Initialization failures also destroy the window and its notification icon.
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0 {
            return Err(io::Error::last_os_error());
        }
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("InvIsland"),
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            class.lpszClassName,
            w!("INV Island"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = message_loop(hwnd);
        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
        result
    }
}

fn reduced_motion() -> bool {
    let mut animate = 0i32;
    // SPI returns a Win32 BOOL. Prefer instant transitions if unavailable.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0) };
    animate == 0
}

fn message_loop(hwnd: HWND) -> io::Result<()> {
    let liquid = std::env::args_os().any(|arg| arg == "--liquid");
    #[cfg(feature = "assistant")]
    let assistant_cli = std::env::args_os().any(|arg| arg == "--assistant");
    #[cfg(not(feature = "assistant"))]
    let assistant_cli = false;
    let cards = std::env::args_os().any(|arg| arg == "--cards") || liquid || assistant_cli;
    let diagnostic = std::env::args_os().any(|arg| arg == "--test-focus-5m");
    WINDOW.with_borrow_mut(|w| w.ui.configure(cards, diagnostic));
    if liquid {
        LIQUID_ACTIVE.set(true);
        LIQUID.with_borrow_mut(|slot| {
            *slot = Some(liquid::bridge::LiquidHost::new(geometry::primary_dpi()));
        });
    }
    #[cfg(feature = "assistant")]
    if !diagnostic {
        ASSISTANT.with_borrow_mut(|slot| {
            *slot = Some(crate::assistant::AssistantHost::new(hwnd as isize));
        });
    }
    if cards && !diagnostic {
        let registration = shelf::Registration::start(hwnd)?;
        WINDOW.with_borrow_mut(|w| w.drop_target = Some(registration));
    }
    // An unswitched test desktop has no Explorer notification area. Keep
    // failures fatal for every regular launch, including packaged users.
    if let Err(error) = tray::install(hwnd) {
        if !std::env::args_os().any(|arg| arg == "--test-desktop") {
            return Err(error);
        }
        eprintln!("Private desktop without Explorer tray: {error}");
    }
    let tracker = input::ForegroundTracker::start(hwnd)?;
    let adapter = (!(profile::stdin_mode() || (private_harness() && cards && !diagnostic)))
        .then(|| media::Adapter::start(hwnd))
        .transpose()?;
    let loader = skins::Loader::start(hwnd);
    profile::start_stdin(hwnd);
    WINDOW.with_borrow_mut(|window| {
        window.tracker = Some(tracker);
        window.adapter = adapter;
        match loader {
            Ok(loader) => window.loader = Some(loader),
            Err(error) => window.ui.appearance.error = Some(error.to_string()),
        }
    });
    describe_skin(hwnd);
    #[cfg(feature = "assistant")]
    if assistant_cli && !diagnostic {
        dispatch(hwnd, Event::Show);
        dispatch(hwnd, Event::Pointer(Pointer::BodyClick));
        dispatch(hwnd, Event::SelectCard(Card::Assistant));
        sync_assistant_ui(hwnd);
    }
    unsafe {
        if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
            return Err(io::Error::last_os_error());
        }
        dispatch(hwnd, Event::FullScreen(input::full_screen(hwnd)));
        // The UI thread owns both the timer and its wait. Only arm it during
        // motion. Waiting for input as well keeps the window responsive, with
        // no global timer-resolution change or continuous wakeups when idle.
        let raw = CreateWaitableTimerExW(
            null(),
            null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS,
        );
        let timer = (!raw.is_null()).then(|| OwnedHandle::from_raw_handle(raw));
        let mut armed = false;
        let mut next_frame: Option<Instant> = None;
        let mut anchor: Option<Instant> = None;
        let mut period = frame_period(display_refresh_hz());
        let mut msg = MSG::default();
        loop {
            let moving = if liquid_enabled() {
                LIQUID.with_borrow(|l| {
                    l.as_ref()
                        .is_some_and(|host| host.is_visible() && host.is_animating())
                })
            } else {
                WINDOW.with_borrow(|w| w.ui.panel.is_some() && w.geometry.animating())
            };
            if !moving {
                if armed {
                    if let Some(handle) = &timer {
                        stop_timer(handle.as_raw_handle());
                    }
                    armed = false;
                }
                next_frame = None;
                anchor = None;
            } else {
                let now = Instant::now();
                let due = *next_frame.get_or_insert_with(|| {
                    period = frame_period(display_refresh_hz());
                    anchor
                        .take()
                        .map_or(now + period, |start| next_grid_deadline(start, now, period))
                });
                if due <= now {
                    if armed {
                        if let Some(handle) = &timer {
                            stop_timer(handle.as_raw_handle());
                        }
                        armed = false;
                    }
                    frame(hwnd);
                    next_frame = Some(next_grid_deadline(due, Instant::now(), period));
                    continue;
                }
                if !armed && let Some(handle) = &timer {
                    let delay = due.saturating_duration_since(Instant::now());
                    let ticks = wait_ticks(delay);
                    armed =
                        SetWaitableTimer(handle.as_raw_handle(), &ticks, 0, None, null(), 0) != 0;
                }
            }
            let timeout = if moving && !armed {
                next_frame.map_or(1, |due| {
                    timeout_millis(due.saturating_duration_since(Instant::now()))
                })
            } else {
                INFINITE
            };
            let status = MsgWaitForMultipleObjectsEx(
                u32::from(armed),
                &raw,
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if status == WAIT_FAILED {
                return Err(io::Error::last_os_error());
            }
            if armed && status == WAIT_OBJECT_0 {
                // The waitable timer consumed one grid deadline; the next
                // iteration renders it at the actual current time.
                armed = false;
                continue;
            }
            if status == WAIT_TIMEOUT {
                // Fallback cadence when no high-resolution timer is available.
                continue;
            }
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                if !moving {
                    anchor = Some(Instant::now());
                }
                // Enter or Space used to activate the editor must not also
                // arrive as the first character in the newly focused note.
                if msg.hwnd != hwnd
                    || msg.message != WM_KEYDOWN
                    || !matches!(msg.wParam as u16, VK_RETURN | VK_SPACE)
                    || WINDOW.with_borrow(|w| w.ui.editing())
                {
                    TranslateMessage(&msg);
                }
                DispatchMessageW(&msg);
            }
        }
    }
}

fn schedule(hwnd: HWND, deadline: Option<Duration>) {
    unsafe {
        KillTimer(hwnd, DEADLINE);
        if let Some(at) = deadline {
            let delay = at
                .saturating_sub(Uptime.now())
                .as_millis()
                .clamp(1, u32::MAX as u128);
            SetTimer(hwnd, DEADLINE, delay as u32, None);
        }
    }
}

fn update(hwnd: HWND, change: impl FnOnce(&mut Controller)) {
    let t_upd = profile::begin(profile::Reason::Update);
    // A leave can still be queued when a timer, media or visibility message
    // advances the model. Confirm the live hit before committing a resize.
    let correction = if WINDOW.with_borrow(|w| w.ui.model.hover_pending()) {
        sample_pointer(hwnd, false)
    } else {
        None
    };
    let now = Uptime.now();
    let mut restore_on_hide = None;
    let liquid = liquid_enabled();
    let (visible, was_visible, changed, deadline, pin_change) = WINDOW.with_borrow_mut(|window| {
        let ui = &mut window.ui;
        let was_visible = if liquid {
            LIQUID.with_borrow(|l| l.as_ref().is_some_and(|h| h.is_visible()))
        } else {
            ui.panel.is_some()
        };
        let old = if liquid { None } else { ui.panel.clone() };
        let old_focus = ui.focus;
        let old_skin = ui.appearance.skin.clone();
        let pinned = ui.model.pinned();
        let generation = ui.key.generation;
        if let Some(edge) = correction {
            ui.model.dispatch(&Uptime, Event::Pointer(edge));
        }
        change(ui);
        // Quick Hide clears keyboard mode before the panel disappears. Later
        // refreshes also clear focus on lock, which must not activate an app.
        if old_focus.is_some() && ui.focus.is_none() {
            restore_on_hide = Some(window.return_to);
        }
        let switched = ui.key.generation != generation;
        if switched {
            window.hot = None;
            window.pressed = None;
            window.previous = None;
        }
        let mut deadline = ui.model.next_deadline();
        let mut time = String::new();
        if ui.idle() {
            let mut local = SYSTEMTIME::default();
            unsafe { GetLocalTime(&mut local) };
            time = format!("{:02}:{:02}", local.wHour, local.wMinute);
            let remaining =
                60_000 - u64::from(local.wSecond) * 1000 - u64::from(local.wMilliseconds);
            let minute = now + Duration::from_millis(remaining);
            deadline = Some(deadline.map_or(minute, |at| at.min(minute)));
        }
        let duration = ui.appearance.skin.motion(window.reduced);
        let pulse = ui.model.details().media_pulse;
        let motion = motion_now();
        if liquid {
            ui.panel = None;
            ui.refresh_liquid_state();
            let visible = !matches!(ui.model.view(), inv_island::View::Hidden);
            if visible && !duration.is_zero() && pulse {
                let beat = now + Duration::from_millis(64);
                deadline = Some(deadline.map_or(beat, |at| at.min(beat)));
            }
            let mut changed = old_focus != ui.focus || old_skin != ui.appearance.skin;
            if visible {
                let dpi = window.geometry.dpi();
                let now_ms = motion.as_secs_f64() * 1000.0;
                let reduced = window.reduced;
                let focus_cleared = old_focus.is_some() && ui.focus.is_none();
                let scene_changed = LIQUID.with_borrow_mut(|l| {
                    let Some(host) = l.as_mut() else {
                        return false;
                    };
                    if focus_cleared {
                        host.set_focused(None);
                    }
                    host.sync_from_controller(ui, &time, reduced, now_ms, dpi)
                });
                if scene_changed || (pulse && !duration.is_zero()) {
                    changed = true;
                }
            } else {
                window.inside = false;
                window.hot = None;
                window.pressed = None;
                window.previous = None;
                ui.focus = None;
                LIQUID.with_borrow_mut(|l| {
                    if let Some(host) = l.as_mut() {
                        host.clear();
                    }
                });
            }
            let pin_change = (pinned != ui.model.pinned()).then_some(ui.model.pinned());
            (visible, was_visible, changed, deadline, pin_change)
        } else {
            ui.refresh(&time);
            if !duration.is_zero()
                && pulse
                && let Some(panel) = ui.panel.as_mut()
                && panel.pulse((now.as_millis() / 64) as u8)
            {
                let beat = now + Duration::from_millis(64);
                deadline = Some(deadline.map_or(beat, |at| at.min(beat)));
            }
            let changed =
                old != ui.panel || old_focus != ui.focus || old_skin != ui.appearance.skin;
            match (&old, &ui.panel) {
                (_, None) => {
                    window.inside = false;
                    window.hot = None;
                    window.pressed = None;
                    window.previous = None;
                    let dpi = window.geometry.dpi();
                    window.geometry = Geometry::new(dpi, window.geometry.size);
                    ui.focus = None;
                }
                (_, Some(panel)) if old.is_none() || (switched && !pulse) => {
                    window.geometry = Geometry::new(geometry::primary_dpi(), panel.size);
                    window.previous = None;
                }
                (Some(before), Some(after)) if before.size != after.size => {
                    window.hot = None;
                    window.pressed = None;
                    let prior = window.previous.clone();
                    window.geometry.animate_to(after.size, motion, duration);
                    window.previous = if switched || !window.geometry.animating() {
                        None
                    } else if window.geometry.outgoing_size() == before.size {
                        Some(before.clone())
                    } else {
                        prior.or_else(|| Some(before.clone()))
                    };
                }
                _ => {}
            }
            if duration.is_zero()
                && let Some(panel) = &ui.panel
            {
                window
                    .geometry
                    .animate_to(panel.size, motion, Duration::ZERO);
                window.previous = None;
            }
            let pin_change = (pinned != ui.model.pinned()).then_some(ui.model.pinned());
            (
                ui.panel.is_some(),
                was_visible,
                changed,
                deadline,
                pin_change,
            )
        }
    });

    schedule(hwnd, deadline);
    if let Some(pinned) = pin_change
        && input::watch_outside_clicks(hwnd, pinned).is_err()
    {
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
        return;
    }
    unsafe {
        if !visible {
            profile::clear_pending();
            TREE.with(|tree| tree.clear());
            paint::clear_caches();
            if let Some(previous) = restore_on_hide {
                input::restore(hwnd, previous);
            }
            ShowWindow(hwnd, SW_HIDE);
        } else if !was_visible {
            profile::stage_update(t_upd);
            redraw_with(hwnd, profile::Reason::Update, None);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else if changed {
            profile::stage_update(t_upd);
            redraw_with(hwnd, profile::Reason::Update, None);
        } else {
            profile::clear_pending();
        }
    }
}

fn present_with(
    hwnd: HWND,
    reason: profile::Reason,
    external_probe: Option<profile::Probe>,
) -> io::Result<()> {
    if liquid_enabled() {
        let mut probe = external_probe.or_else(|| profile::begin_present(reason));
        let t_borrow = probe.is_some().then(Instant::now);
        let (skin, tag, generation, focus_active, visible) = WINDOW.with_borrow(|window| {
            (
                window.ui.appearance.skin.clone(),
                profile::view_tag(window.ui.model.view()),
                window.ui.key.generation,
                window.ui.focus.is_some(),
                !matches!(window.ui.model.view(), inv_island::View::Hidden),
            )
        });
        if let (Some(p), Some(t0)) = (probe.as_mut(), t_borrow) {
            p.geo_us += t0.elapsed().as_micros() as u64;
            p.view_tag = tag;
        }
        if !visible {
            if let Some(p) = probe {
                profile::finish(p);
            }
            return Ok(());
        }
        LIQUID.with_borrow(|l| {
            if let Some(host) = l.as_ref() {
                host.draw(hwnd, &skin, probe.as_mut())
            } else {
                Ok(())
            }
        })?;
        if let Some(start) = TRACE.get() {
            let (w, h, anim) = LIQUID.with_borrow(|l| {
                l.as_ref().map_or((0, 0, false), |host| {
                    let (cw, ch) = host.canvas.map_or((0, 0), |c| (c.width_px, c.height_px));
                    (cw, ch, host.is_animating())
                })
            });
            let _ = writeln!(
                io::stderr(),
                "frame,{},{w},{h},{}",
                start.elapsed().as_micros(),
                u8::from(anim)
            );
        }
        let t_uia = probe.is_some().then(Instant::now);
        let a_uia = probe.is_some().then(profile::AllocSnap::now);
        let (uia_buttons, uia_name, uia_focus) = LIQUID.with_borrow(|l| {
            if let Some(host) = l.as_ref() {
                let buttons = host.uia_buttons();
                let name = host.uia_name();
                let focus = focus_active
                    .then(|| host.uia_focus_index(&buttons))
                    .flatten();
                (buttons, name, focus)
            } else {
                (Vec::new(), String::new(), None)
            }
        });
        TREE.with(|tree| tree.publish_liquid(hwnd, &uia_buttons, uia_focus, uia_name, generation));
        if let (Some(p), Some(t0), Some(a0)) = (probe.as_mut(), t_uia, a_uia) {
            p.uia_us = t0.elapsed().as_micros() as u64;
            let a1 = profile::AllocSnap::now();
            #[cfg(feature = "profile")]
            {
                let d = a1.delta(a0);
                p.uia_alloc = d.allocs + d.reallocs;
            }
            #[cfg(not(feature = "profile"))]
            let _ = (a0, a1);
        }
        if let Some(p) = probe {
            profile::finish(p);
        }
        return Ok(());
    }
    let mut probe = external_probe.or_else(|| profile::begin_present(reason));
    let t_borrow = probe.is_some().then(Instant::now);
    let (geometry, panel, outgoing, feedback, skin, tag) = WINDOW.with_borrow(|window| {
        let outgoing = if window.geometry.animating() && window.geometry.outgoing_alpha() > 0. {
            window.previous.clone()
        } else {
            None
        };
        (
            window.geometry,
            window.ui.panel.clone(),
            outgoing,
            paint::Feedback {
                focus: window.ui.focus,
                hot: window.hot,
                pressed: match window.pressed {
                    Some(Hit::Control(action)) => Some(action),
                    _ => None,
                },
            },
            window.ui.appearance.skin.clone(),
            profile::view_tag(window.ui.model.view()),
        )
    });
    if let (Some(p), Some(t0)) = (probe.as_mut(), t_borrow) {
        p.geo_us += t0.elapsed().as_micros() as u64;
        p.view_tag = tag;
    }
    if let Some(panel) = panel {
        paint::draw(
            hwnd,
            geometry,
            &panel,
            outgoing.as_ref(),
            feedback,
            &skin,
            probe.as_mut(),
        )?;
        // Opt-in measurement of successful layered-window submissions. Never
        // record titles, artwork, input or text. No trace file in normal use.
        if let Some(start) = TRACE.get() {
            let _ = writeln!(
                io::stderr(),
                "frame,{},{},{},{}",
                start.elapsed().as_micros(),
                geometry.size.width,
                geometry.size.height,
                u8::from(geometry.animating())
            );
        }
        let t_uia = probe.is_some().then(Instant::now);
        let a_uia = probe.is_some().then(profile::AllocSnap::now);
        let generation = WINDOW.with_borrow(|w| w.ui.key.generation);
        TREE.with(|tree| tree.publish(hwnd, geometry, &panel, feedback.focus, generation));
        if let (Some(p), Some(t0), Some(a0)) = (probe.as_mut(), t_uia, a_uia) {
            p.uia_us = t0.elapsed().as_micros() as u64;
            let a1 = profile::AllocSnap::now();
            #[cfg(feature = "profile")]
            {
                let d = a1.delta(a0);
                p.uia_alloc = d.allocs + d.reallocs;
            }
            #[cfg(not(feature = "profile"))]
            let _ = (a0, a1);
        }
        if let Some(p) = probe {
            profile::finish(p);
        }
    }
    Ok(())
}

fn redraw(hwnd: HWND) {
    redraw_with(hwnd, profile::Reason::Hover, None);
}

fn redraw_with(hwnd: HWND, reason: profile::Reason, probe: Option<profile::Probe>) {
    if present_with(hwnd, reason, probe).is_err() {
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
    }
}

fn dispatch(hwnd: HWND, event: Event) {
    update(hwnd, |ui| {
        ui.model.dispatch(&Uptime, event);
    });
}

fn frame(hwnd: HWND) {
    if liquid_enabled() {
        let start = profile::begin(profile::Reason::Frame);
        let t_adv = start.as_ref().map(|_| Instant::now());
        let (skin, reduced, dpi) =
            WINDOW.with_borrow(|w| (w.ui.appearance.skin.clone(), w.reduced, w.geometry.dpi()));
        let now_ms = motion_now().as_secs_f64() * 1000.0;
        let visible = LIQUID.with_borrow_mut(|l| {
            l.as_mut()
                .is_some_and(|host| host.step_frame(&skin, reduced, now_ms, dpi))
        });
        let advance_us = t_adv.map_or(0, |t0| t0.elapsed().as_micros() as u64);
        let probe = profile::begin_frame(advance_us, start);
        if visible {
            redraw_with(hwnd, profile::Reason::Frame, probe);
        } else {
            profile::clear_pending();
        }
        return;
    }
    let start = profile::begin(profile::Reason::Frame);
    let t_adv = start.as_ref().map(|_| Instant::now());
    WINDOW.with_borrow_mut(|window| {
        window.geometry.advance(motion_now());
        if !window.geometry.animating() {
            window.previous = None;
        }
    });
    let advance_us = t_adv.map_or(0, |t0| t0.elapsed().as_micros() as u64);
    let probe = profile::begin_frame(advance_us, start);
    redraw_with(hwnd, profile::Reason::Frame, probe);
}

fn sample_pointer(hwnd: HWND, leave_message: bool) -> Option<Pointer> {
    if liquid_enabled() {
        #[cfg(feature = "profile")]
        let (mut point, simulated) = TEST_CURSOR
            .get()
            .map_or((POINT::default(), false), |p| (p, true));
        #[cfg(not(feature = "profile"))]
        let (mut point, simulated) = (POINT::default(), false);
        let on_hwnd = unsafe {
            (simulated || GetCursorPos(&mut point) != 0) && WindowFromPoint(point) == hwnd
        };
        let was_in_canvas =
            LIQUID.with_borrow(|l| l.as_ref().is_some_and(|host| host.pointer.inside_canvas));
        if !simulated && on_hwnd && (!was_in_canvas || leave_message) {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            if unsafe { TrackMouseEvent(&mut track) } == 0 {
                return None;
            }
        }
        let inside = if on_hwnd {
            let mut client = point;
            if unsafe { ScreenToClient(hwnd, &mut client) } != 0 {
                LIQUID.with_borrow(|l| {
                    l.as_ref()
                        .is_some_and(|host| host.point_on_surface(client.x, client.y))
                })
            } else {
                false
            }
        } else {
            false
        };
        if WINDOW.with_borrow(|w| w.inside == inside) {
            return None;
        }
        WINDOW.with_borrow_mut(|window| {
            window.inside = inside;
            window.pressed = None;
        });
        return Some(if inside {
            Pointer::Enter
        } else {
            Pointer::Leave
        });
    }
    let mut point = POINT::default();
    let inside = unsafe { GetCursorPos(&mut point) != 0 && WindowFromPoint(point) == hwnd };
    let changed = WINDOW.with_borrow(|w| w.inside != inside);
    // TrackMouseEvent is one-shot. A stale leave after rapid re-entry
    // consumes the old registration even though the hit is still inside.
    if inside && (changed || leave_message) {
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        if unsafe { TrackMouseEvent(&mut track) } == 0 {
            return None;
        }
    }
    if !changed {
        return None;
    }
    WINDOW.with_borrow_mut(|window| {
        window.inside = inside;
        window.pressed = None;
    });
    Some(if inside {
        Pointer::Enter
    } else {
        Pointer::Leave
    })
}

fn dismiss(hwnd: HWND, restore: bool) {
    let previous = WINDOW.with_borrow(|window| window.return_to);
    update(hwnd, |ui| ui.dismiss(&Uptime));
    if restore {
        input::restore(hwnd, previous);
    }
}

fn activate(hwnd: HWND, action: panel::Action) {
    if liquid_enabled() && action == panel::Action::ContextMenu {
        let (reduced, dpi) = WINDOW.with_borrow(|w| (w.reduced, w.geometry.dpi()));
        let now_ms = motion_now().as_secs_f64() * 1000.0;
        WINDOW.with_borrow(|w| {
            LIQUID.with_borrow_mut(|l| {
                if let Some(host) = l.as_mut() {
                    host.context_open = !host.context_open;
                    host.sync_from_controller(&w.ui, "", reduced, now_ms, dpi);
                }
            });
        });
        redraw(hwnd);
        return;
    }
    let mut command = None;
    update(hwnd, |ui| {
        command = if liquid_enabled() {
            ui.activate_liquid(&Uptime, action)
        } else {
            ui.activate(&Uptime, action)
        };
    });
    match command {
        Some(Command::Media(intent)) => WINDOW.with_borrow(|w| {
            if let Some(adapter) = &w.adapter {
                adapter.control(intent);
            }
        }),
        Some(Command::Settings(page)) => {
            // Shell activation may dispatch nested messages. Never hold a
            // window borrow here or reclaim focus from Windows Settings.
            let accepted = open_settings(hwnd, page);
            update(hwnd, |ui| ui.settings_result(&Uptime, accepted));
        }
        Some(Command::Edit) => {
            let previous = input::previous(hwnd);
            enter_keyboard(hwnd, previous, Some(panel::Action::NoteEditFocus));
            if keyboard_mode() {
                dispatch(hwnd, Event::NoteFocus(true));
            }
        }
        Some(Command::PasteFile) => {
            let item = clipboard::file(hwnd);
            update(hwnd, |ui| {
                if ui.on_card(Card::Shelf) {
                    if let Some(item) = item {
                        ui.stage(&Uptime, item);
                    } else {
                        ui.feedback(Card::Shelf, "Use one local file");
                    }
                }
            });
        }
        Some(Command::Reveal(item)) => {
            let opened = shelf::reveal(&item);
            update(hwnd, |ui| {
                if opened {
                    ui.dismiss(&Uptime);
                } else {
                    ui.feedback(Card::Shelf, "File unavailable");
                }
            });
        }
        #[cfg(feature = "assistant")]
        Some(Command::Assistant(cmd)) => handle_assistant_cmd(hwnd, cmd),
        Some(Command::PasteNote) => {
            let text = clipboard::paste(hwnd);
            update(hwnd, |ui| {
                if let Some(text) = text {
                    ui.edit(&Uptime, NoteEdit::Paste(text));
                } else {
                    ui.feedback(Card::Note, "No text to paste");
                }
            });
        }
        Some(Command::CopyNote(text)) => {
            let copied = clipboard::copy(hwnd, &text);
            update(hwnd, |ui| {
                ui.feedback(
                    Card::Note,
                    if copied {
                        "Copied"
                    } else {
                        "Can't copy right now"
                    },
                )
            });
        }
        None => {}
    }
}

#[cfg(feature = "assistant")]
fn sync_assistant_ui(hwnd: HWND) {
    let on_asst = WINDOW.with_borrow(|w| w.ui.on_card(Card::Assistant));
    let (view, mic_active) = ASSISTANT.with_borrow_mut(|a| {
        if let Some(host) = a.as_mut() {
            if !on_asst {
                host.set_editing(false);
            }
            (Some(host.view()), host.mic_active())
        } else {
            (None, false)
        }
    });
    if let Some(view) = view {
        let mic_changed = WINDOW.with_borrow(|w| w.ui.model.details().privacy.mic != mic_active);
        update(hwnd, |ui| {
            ui.assistant_view = view;
            if mic_changed {
                let mut privacy = ui.model.details().privacy;
                privacy.mic = mic_active;
                ui.model.dispatch(&Uptime, Event::PrivacyChanged(privacy));
            }
        });
    }
}

#[cfg(feature = "assistant")]
fn handle_assistant_cmd(hwnd: HWND, cmd: controller::AssistantCommand) {
    use controller::AssistantCommand::*;
    if matches!(cmd, FocusPrompt) {
        let previous = input::previous(hwnd);
        enter_keyboard(hwnd, previous, Some(panel::Action::AssistantPromptFocus));
        if keyboard_mode() {
            ASSISTANT.with_borrow_mut(|a| {
                if let Some(host) = a.as_mut() {
                    host.set_editing(true);
                }
            });
            sync_assistant_ui(hwnd);
        }
        return;
    }
    ASSISTANT.with_borrow_mut(|a| {
        if let Some(host) = a.as_mut() {
            match cmd {
                ToggleMic => host.toggle_mic(),
                ToggleScreen => host.toggle_screen(),
                FocusPrompt => {}
                EditPrompt(edit) => {
                    if host.edit_prompt(edit) {
                        host.submit_prompt();
                    }
                }
                Send => host.submit_prompt(),
                Approve => host.approve_pending(),
                Deny => host.deny_or_cancel(),
            }
        }
    });
    sync_assistant_ui(hwnd);
}

#[cfg(feature = "assistant")]
fn drain_assistant_edits(hwnd: HWND) {
    let edits = WINDOW.with_borrow_mut(|w| std::mem::take(&mut w.ui.assistant_edits));
    if !edits.is_empty() {
        ASSISTANT.with_borrow_mut(|a| {
            if let Some(host) = a.as_mut() {
                for edit in edits {
                    if host.edit_prompt(edit) {
                        host.submit_prompt();
                    }
                }
            }
        });
        sync_assistant_ui(hwnd);
    }
}

fn open_settings(hwnd: HWND, page: SettingsPage) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let uri = match page {
        SettingsPage::VolumeMixer => w!("ms-settings:apps-volume"),
        SettingsPage::Bluetooth => w!("ms-settings:bluetooth"),
    };
    // SAFETY: The only destinations are static, null-terminated system URIs.
    let result = unsafe { ShellExecuteW(hwnd, w!("open"), uri, null(), null(), SW_SHOWNORMAL) };
    result as isize > 32
}

fn pointer_feedback(hwnd: HWND, point: Option<POINT>) {
    let changed = WINDOW.with_borrow_mut(|window| {
        let action = match point.filter(|_| window.inside).map(|p| window.hit(p)) {
            Some(Hit::Control(action)) => Some(action),
            _ => None,
        };
        std::mem::replace(&mut window.hot, action) != action
    });
    if changed {
        redraw(hwnd);
    }
}

fn click(hwnd: HWND, point: POINT, down: bool) {
    if liquid_enabled() {
        let (skin, reduced, dpi, pinned) = WINDOW.with_borrow(|w| {
            (
                w.ui.appearance.skin.clone(),
                w.reduced,
                w.geometry.dpi(),
                w.ui.model.pinned(),
            )
        });
        let now_ms = motion_now().as_secs_f64() * 1000.0;
        if down {
            let hit = LIQUID.with_borrow_mut(|l| {
                l.as_mut().and_then(|host| {
                    let res = host.press(point.x, point.y);
                    host.sync_pointer(&skin, reduced, now_ms);
                    res
                })
            });
            if hit.is_some() {
                redraw(hwnd);
            }
        } else {
            let release = LIQUID.with_borrow_mut(|l| {
                l.as_mut()
                    .map_or(liquid::bridge::LiquidRelease::None, |host| {
                        let res = host.release(point.x, point.y);
                        host.sync_pointer(&skin, reduced, now_ms);
                        res
                    })
            });
            use liquid::bridge::LiquidRelease::*;
            match release {
                None => redraw(hwnd),
                Body(_) if keyboard_mode() => dismiss(hwnd, true),
                Body(_) => dispatch(hwnd, Event::Pointer(Pointer::BodyClick)),
                Action(action) => {
                    if reduced && matches!(action, panel::Action::Media(_)) {
                        redraw(hwnd);
                    }
                    activate(hwnd, action);
                }
                ToggleContextMenu => {
                    WINDOW.with_borrow(|w| {
                        LIQUID.with_borrow_mut(|l| {
                            if let Some(host) = l.as_mut() {
                                host.sync_from_controller(&w.ui, "", reduced, now_ms, dpi);
                            }
                        });
                    });
                    redraw(hwnd);
                }
                CycleCard(card) => {
                    let action = if pinned {
                        panel::Action::Card(card)
                    } else {
                        panel::Action::Jump(card)
                    };
                    activate(hwnd, action);
                }
            }
        }
        return;
    }
    let (click, repaint) = WINDOW.with_borrow_mut(|window| window.pointer(point, down));
    if repaint {
        redraw(hwnd);
    }
    match click {
        Some(Hit::Control(action)) => activate(hwnd, action),
        Some(Hit::Body) if keyboard_mode() => dismiss(hwnd, true),
        Some(Hit::Body) => dispatch(hwnd, Event::Pointer(Pointer::BodyClick)),
        _ => {}
    }
}

fn keyboard_mode() -> bool {
    WINDOW.with_borrow(|window| window.ui.focus.is_some())
}

fn keyboard(hwnd: HWND, key: u16, repeated: bool) {
    let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
    // AltGr is reported as Ctrl+Alt; leave layout characters to WM_CHAR.
    let alt = unsafe { GetKeyState(VK_MENU as i32) } < 0;
    if ctrl && !alt && matches!(key, 0x43 | 0x56) {
        if !repeated {
            if WINDOW.with_borrow(|w| w.ui.on_card(Card::Note)) {
                activate(
                    hwnd,
                    if key == 0x43 {
                        panel::Action::NoteCopy
                    } else {
                        panel::Action::NotePaste
                    },
                );
            } else {
                #[cfg(feature = "assistant")]
                if key == 0x56
                    && WINDOW.with_borrow(|w| w.ui.on_card(Card::Assistant))
                    && let Some(text) = clipboard::paste(hwnd)
                {
                    handle_assistant_cmd(
                        hwnd,
                        controller::AssistantCommand::EditPrompt(NoteEdit::Paste(text)),
                    );
                }
                if key == 0x56 && WINDOW.with_borrow(|w| w.ui.on_card(Card::Shelf)) {
                    activate(hwnd, panel::Action::ShelfPaste);
                }
            }
        }
        return;
    }
    if ctrl && !alt && key == VK_TAB {
        if !repeated {
            cycle_card(hwnd, unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
        }
        return;
    }
    if WINDOW.with_borrow(|w| w.ui.editing()) {
        let edit = match key {
            VK_LEFT => NoteEdit::Left,
            VK_RIGHT => NoteEdit::Right,
            VK_HOME => NoteEdit::Home,
            VK_END => NoteEdit::End,
            VK_DELETE => NoteEdit::Delete,
            VK_ESCAPE => {
                #[cfg(feature = "assistant")]
                if WINDOW.with_borrow(|w| w.ui.on_card(Card::Assistant)) {
                    handle_assistant_cmd(hwnd, controller::AssistantCommand::Deny);
                    return;
                }
                let mut restore = false;
                update(hwnd, |ui| restore = ui.finish_note(&Uptime));
                if restore {
                    input::restore(hwnd, WINDOW.with_borrow(|w| w.return_to));
                }
                return;
            }
            VK_TAB => {
                #[cfg(feature = "assistant")]
                if WINDOW.with_borrow(|w| w.ui.on_card(Card::Assistant)) {
                    ASSISTANT.with_borrow_mut(|a| {
                        if let Some(host) = a.as_mut() {
                            host.set_editing(false);
                        }
                    });
                    sync_assistant_ui(hwnd);
                    keyboard(hwnd, key, repeated);
                    return;
                }
                dispatch(hwnd, Event::NoteFocus(false));
                keyboard(hwnd, key, repeated);
                return;
            }
            _ => return, // translated WM_CHAR supplies text, Enter and Backspace
        };
        #[cfg(feature = "assistant")]
        if WINDOW.with_borrow(|w| w.ui.on_card(Card::Assistant)) {
            handle_assistant_cmd(hwnd, controller::AssistantCommand::EditPrompt(edit));
            return;
        }
        update(hwnd, |ui| ui.edit(&Uptime, edit));
        return;
    }
    match key {
        VK_TAB => {
            let backwards = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
            if liquid_enabled() {
                let (skin, reduced) =
                    WINDOW.with_borrow(|w| (w.ui.appearance.skin.clone(), w.reduced));
                let now_ms = motion_now().as_secs_f64() * 1000.0;
                let has_focus = LIQUID.with_borrow_mut(|l| {
                    let Some(host) = l.as_mut() else {
                        return false;
                    };
                    let next = host.tab_elements(host.pointer.focused, backwards);
                    host.set_focused(next);
                    host.sync_pointer(&skin, reduced, now_ms);
                    next.is_some()
                });
                WINDOW.with_borrow_mut(|w| {
                    w.ui.focus = has_focus.then_some(0);
                });
                redraw(hwnd);
            } else {
                update(hwnd, |ui| ui.tab(backwards));
            }
        }
        VK_RETURN | VK_SPACE if !repeated => {
            if liquid_enabled() {
                let (reduced, dpi, pinned) =
                    WINDOW.with_borrow(|w| (w.reduced, w.geometry.dpi(), w.ui.model.pinned()));
                let now_ms = motion_now().as_secs_f64() * 1000.0;
                let release =
                    LIQUID.with_borrow_mut(|l| l.as_mut().and_then(|host| host.activate_focused()));
                match release {
                    Some(liquid::bridge::LiquidRelease::ToggleContextMenu) => {
                        WINDOW.with_borrow(|w| {
                            LIQUID.with_borrow_mut(|l| {
                                if let Some(host) = l.as_mut() {
                                    host.sync_from_controller(&w.ui, "", reduced, now_ms, dpi);
                                }
                            });
                        });
                        redraw(hwnd);
                    }
                    Some(liquid::bridge::LiquidRelease::CycleCard(card)) => {
                        let action = if pinned {
                            panel::Action::Card(card)
                        } else {
                            panel::Action::Jump(card)
                        };
                        activate(hwnd, action);
                    }
                    Some(liquid::bridge::LiquidRelease::Action(action)) => {
                        activate(hwnd, action);
                    }
                    _ => {}
                }
            } else if let Some(action) = WINDOW.with_borrow(|w| w.ui.selected()) {
                activate(hwnd, action);
            }
        }
        VK_ESCAPE => {
            #[cfg(feature = "assistant")]
            {
                let cancelled = ASSISTANT.with_borrow_mut(|a| {
                    if let Some(host) = a.as_mut()
                        && host.has_pending_or_active()
                    {
                        host.deny_or_cancel();
                        true
                    } else {
                        false
                    }
                });
                if cancelled {
                    sync_assistant_ui(hwnd);
                    return;
                }
            }
            if liquid_enabled()
                && LIQUID
                    .with_borrow_mut(|l| l.as_mut().is_some_and(|host| host.close_context_menu()))
            {
                let (dpi, reduced) = WINDOW.with_borrow(|w| (w.geometry.dpi(), w.reduced));
                let now_ms = motion_now().as_secs_f64() * 1000.0;
                let has_focus = WINDOW.with_borrow(|w| {
                    LIQUID.with_borrow_mut(|l| {
                        let Some(host) = l.as_mut() else {
                            return false;
                        };
                        host.set_focused(Some(liquid::types::ElementId::ContextMenuTrigger));
                        host.sync_from_controller(&w.ui, "", reduced, now_ms, dpi);
                        host.pointer.focused.is_some()
                    })
                });
                WINDOW.with_borrow_mut(|w| {
                    w.ui.focus = has_focus.then_some(0);
                });
                redraw(hwnd);
            } else {
                dismiss(hwnd, true);
            }
        }
        _ => {}
    }
}

fn cycle_card(hwnd: HWND, backwards: bool) {
    let next = WINDOW.with_borrow(|w| {
        let current = w.ui.model.details().card;
        if !w.ui.on_card(current) {
            return None;
        }
        #[cfg(not(feature = "assistant"))]
        let cards = [Card::Activity, Card::Controls, Card::Shelf, Card::Note];
        #[cfg(feature = "assistant")]
        let cards = [
            Card::Activity,
            Card::Controls,
            Card::Shelf,
            Card::Note,
            Card::Assistant,
        ];
        let pos = cards.iter().position(|&c| c == current)?;
        Some(cards[(pos + if backwards { cards.len() - 1 } else { 1 }) % cards.len()])
    });
    if let Some(card) = next {
        activate(hwnd, panel::Action::Card(card));
        if liquid_enabled() && keyboard_mode() {
            let (skin, reduced) = WINDOW.with_borrow(|w| (w.ui.appearance.skin.clone(), w.reduced));
            let now_ms = motion_now().as_secs_f64() * 1000.0;
            let has_focus = LIQUID.with_borrow_mut(|l| {
                let Some(host) = l.as_mut() else {
                    return false;
                };
                let first = host.tab_elements(None, false);
                host.set_focused(first);
                host.sync_pointer(&skin, reduced, now_ms);
                first.is_some()
            });
            WINDOW.with_borrow_mut(|w| {
                w.ui.focus = has_focus.then_some(0);
            });
            redraw(hwnd);
        }
    }
}

fn describe_skin(hwnd: HWND) {
    let appearance = WINDOW.with_borrow(|window| window.ui.appearance.clone());
    tray::describe(hwnd, &appearance);
}

fn change_skin(request: skins::Request) {
    WINDOW.with_borrow(|window| {
        if let Some(loader) = &window.loader {
            loader.request(request);
        }
    });
}

fn enter_keyboard(hwnd: HWND, previous: HWND, action: Option<panel::Action>) {
    if !keyboard_mode() {
        WINDOW.with_borrow_mut(|window| window.return_to = previous);
    }
    let liquid = liquid_enabled();
    update(hwnd, |ui| {
        if liquid {
            ui.enter_keyboard_liquid(&Uptime);
        } else {
            ui.enter_keyboard(&Uptime);
            if let Some(target) = action
                && let Some(panel) = &ui.panel
            {
                ui.focus = panel
                    .buttons
                    .iter()
                    .position(|b| b.enabled && b.action == target)
                    .or(ui.focus);
            }
        }
    });
    if !keyboard_mode() {
        input::restore(hwnd, previous);
        return;
    }
    if liquid {
        let (skin, reduced) = WINDOW.with_borrow(|w| (w.ui.appearance.skin.clone(), w.reduced));
        let now_ms = motion_now().as_secs_f64() * 1000.0;
        let has_focus = LIQUID.with_borrow_mut(|l| {
            let Some(host) = l.as_mut() else {
                return false;
            };
            let next = action
                .and_then(|a| host.element_for_action(a))
                .or_else(|| host.tab_elements(None, false));
            host.set_focused(next);
            host.sync_pointer(&skin, reduced, now_ms);
            next.is_some()
        });
        WINDOW.with_borrow_mut(|w| {
            w.ui.focus = has_focus.then_some(0);
        });
        redraw(hwnd);
    }
    // Acquiring focus can synchronously deliver WM_KILLFOCUS for an earlier
    // focus state. Let the post-check below decide instead of clearing the
    // keyboard mode we are in the middle of establishing.
    ACQUIRING_FOCUS.set(true);
    let focused = unsafe {
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        // The private test desktop cannot become the input desktop. It still
        // needs real thread-local keyboard focus to accept its WM_CHAR tests.
        GetFocus() == hwnd && (private_harness() || GetForegroundWindow() == hwnd)
    };
    ACQUIRING_FOCUS.set(false);
    if !focused {
        if action == Some(panel::Action::NoteEditFocus) {
            update(hwnd, |ui| {
                ui.blur(&Uptime);
                ui.feedback(Card::Note, "Try tray Keyboard controls");
            });
        } else {
            #[cfg(feature = "assistant")]
            if action == Some(panel::Action::AssistantPromptFocus) {
                update(hwnd, |ui| {
                    ui.blur(&Uptime);
                    ui.feedback(Card::Assistant, "Try tray Keyboard controls");
                });
                return;
            }
            dismiss(hwnd, false);
        }
    }
}

fn menu(hwnd: HWND, point: POINT) {
    let previous = input::previous(hwnd);
    let visible =
        WINDOW.with_borrow(|window| !matches!(window.ui.model.view(), inv_island::View::Hidden));
    let appearance = WINDOW.with_borrow(|w| w.ui.appearance.clone());
    let choice = tray::popup(hwnd, point, visible, &appearance);
    if choice == tray::KEYBOARD {
        enter_keyboard(hwnd, previous, None);
        return;
    }
    input::restore(hwnd, previous);
    match choice {
        tray::VISIBILITY => dispatch(hwnd, if visible { Event::Hide } else { Event::Show }),
        tray::TEMPORARY_HIDE => dispatch(hwnd, Event::HideForTenMinutes),
        #[cfg(feature = "skydive")]
        tray::SKYDIVE => skydive::open(hwnd),
        #[cfg(feature = "assistant")]
        tray::ASSISTANT => {
            update(hwnd, |ui| {
                ui.model.dispatch(&Uptime, Event::Show);
                if !ui.model.pinned() {
                    ui.model
                        .dispatch(&Uptime, Event::Pointer(Pointer::BodyClick));
                }
                ui.model
                    .dispatch(&Uptime, Event::SelectCard(Card::Assistant));
            });
            sync_assistant_ui(hwnd);
            enter_keyboard(hwnd, previous, Some(panel::Action::AssistantPromptFocus));
        }
        tray::OBSIDIAN => change_skin(skins::Request::Select(Preset::Obsidian)),
        tray::MONOCHROME => change_skin(skins::Request::Select(Preset::Monochrome)),
        tray::RESTORE => change_skin(skins::Request::Restore),
        tray::FOLDER => {
            if let Err(e) = skins::open_folder(hwnd) {
                WINDOW.with_borrow_mut(|w| w.ui.appearance.error = Some(e.to_string()));
                describe_skin(hwnd);
            }
        }
        tray::EXIT => unsafe {
            DestroyWindow(hwnd);
        },
        _ => {}
    }
}

fn rescale(hwnd: HWND, dpi: i32) {
    WINDOW.with_borrow_mut(|w| w.geometry.rescale(dpi));
    dispatch(hwnd, Event::FullScreen(input::full_screen(hwnd)));
    redraw_with(hwnd, profile::Reason::Rescale, None);
}

fn lifecycle(hwnd: HWND, change: SystemChange) {
    let full_screen = input::full_screen(hwnd);
    let dpi = geometry::primary_dpi();
    WINDOW.with_borrow_mut(|w| {
        w.geometry.rescale(dpi);
        if matches!(change, SystemChange::Unlock | SystemChange::Resume)
            && let Some(adapter) = &w.adapter
        {
            adapter.refresh();
        }
    });
    #[cfg(feature = "assistant")]
    if matches!(change, SystemChange::Lock) {
        ASSISTANT.with_borrow_mut(|a| {
            if let Some(host) = a.as_mut() {
                host.wipe_sensitive();
            }
        });
    }
    update(hwnd, |ui| ui.lifecycle(&Uptime, change, full_screen));
    #[cfg(feature = "assistant")]
    sync_assistant_ui(hwnd);
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows supplies the live HWND and message-specific parameters on
    // the creating thread. Raw input always passes through DefWindowProc cleanup.
    unsafe {
        match message {
            #[cfg(feature = "assistant")]
            crate::assistant::WM_ASSISTANT_EVENT => {
                let updated = ASSISTANT.with_borrow_mut(|a| {
                    a.as_mut()
                        .is_some_and(crate::assistant::AssistantHost::poll_events)
                });
                if updated {
                    sync_assistant_ui(hwnd);
                }
                return 0;
            }
            #[cfg(feature = "skydive")]
            skydive::FINISHED => {
                skydive::finish(wp != 0);
                return 0;
            }
            #[cfg(feature = "profile")]
            profile::COMMAND => {
                for cmd in profile::take_commands() {
                    use profile::StdinCommand::*;
                    match cmd {
                        Track {
                            id,
                            cover,
                            playing,
                            artist,
                        } => update(hwnd, |ui| {
                            profile::apply_synthetic_track(ui, &Uptime, id, cover, playing, artist)
                        }),
                        ClearMedia => {
                            update(hwnd, |ui| profile::clear_synthetic_media(ui, &Uptime))
                        }
                        Timer(action) => dispatch(hwnd, Event::Timer(action)),
                        Tick => dispatch(hwnd, Event::Tick),
                        Pointer(p) => dispatch(hwnd, Event::Pointer(p)),
                        Skin(preset) => {
                            if let Ok(parsed) = crate::skin::Skin::parse(preset.source()) {
                                update(hwnd, |ui| {
                                    ui.appearance.preset = preset;
                                    ui.appearance.skin = parsed;
                                    ui.appearance.error = None;
                                    ui.apply_skin_interaction();
                                });
                            }
                        }
                        Dpi(dpi) => rescale(hwnd, dpi.clamp(48, 768)),
                        Quit => profile::close_window(hwnd),
                    }
                }
            }
            WM_GETOBJECT if lp as i32 == accessibility::ROOT => {
                return TREE.with(|tree| tree.respond(hwnd, wp, lp));
            }
            accessibility::REQUEST => {
                let action = TREE.with(|tree| tree.action(wp as i32));
                if lp == 1 && (wp == 0 || action.is_some()) && IsWindowVisible(hwnd) != 0 {
                    // A UIA client can request focus immediately before Invoke.
                    // Keep the visible controls intact if Windows declines focus.
                    let previous = input::previous(hwnd);
                    if GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd) != 0 {
                        enter_keyboard(hwnd, previous, action);
                    }
                } else if lp == 0
                    && let Some(action) = action
                {
                    activate(hwnd, action);
                }
            }
            skins::CHANGED => {
                let snapshot = WINDOW.with_borrow(|w| w.loader.as_ref()?.updates.try_iter().last());
                if let Some(snapshot) = snapshot {
                    update(hwnd, |ui| {
                        ui.appearance = snapshot;
                        ui.apply_skin_interaction();
                    });
                    describe_skin(hwnd);
                }
            }
            media::CHANGED => {
                let messages = WINDOW.with_borrow(|w| {
                    w.adapter
                        .as_ref()
                        .map(|adapter| adapter.updates.try_iter().collect::<Vec<_>>())
                        .unwrap_or_default()
                });
                if !messages.is_empty() {
                    update(hwnd, |ui| {
                        for value in messages {
                            ui.receive_live(&Uptime, value);
                        }
                    });
                }
            }
            input::RECHECK => dispatch(hwnd, Event::FullScreen(input::full_screen(hwnd))),
            WM_DPICHANGED => rescale(hwnd, (wp as u16).clamp(48, 768) as i32),
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                let reduced = reduced_motion();
                WINDOW.with_borrow_mut(|w| w.reduced = reduced);
                rescale(hwnd, geometry::primary_dpi());
            }
            WM_WTSSESSION_CHANGE => match wp as u32 {
                WTS_SESSION_LOCK => {
                    paint::clear_caches();
                    LIQUID.with_borrow_mut(|l| {
                        if let Some(host) = l.as_mut() {
                            host.clear();
                        }
                    });
                    lifecycle(hwnd, SystemChange::Lock);
                }
                WTS_SESSION_UNLOCK => lifecycle(hwnd, SystemChange::Unlock),
                _ => {}
            },
            WM_POWERBROADCAST => {
                match wp as u32 {
                    PBT_APMSUSPEND => {
                        paint::clear_caches();
                        LIQUID.with_borrow_mut(|l| {
                            if let Some(host) = l.as_mut() {
                                host.clear();
                            }
                        });
                        lifecycle(hwnd, SystemChange::Suspend);
                    }
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL => {
                        lifecycle(hwnd, SystemChange::Resume)
                    }
                    _ => {}
                }
                return 1;
            }
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_MOUSEWHEEL
                if WINDOW.with_borrow(|w| w.inside && w.ui.on_card(w.ui.model.details().card)) =>
            {
                let delta = (wp >> 16) as i16;
                if delta.unsigned_abs() >= 120 {
                    cycle_card(hwnd, delta > 0);
                } else {
                    return DefWindowProcW(hwnd, message, wp, lp);
                }
            }
            WM_MOUSEMOVE | WM_MOUSELEAVE => {
                let point = (message == WM_MOUSEMOVE).then(|| input::point(lp));
                #[cfg(feature = "profile")]
                if liquid_enabled() && profile::stdin_mode() && private_harness() {
                    TEST_CURSOR.set(
                        point.and_then(|mut p| (ClientToScreen(hwnd, &mut p) != 0).then_some(p)),
                    );
                }
                if liquid_enabled() {
                    let edge = sample_pointer(hwnd, message == WM_MOUSELEAVE);
                    let skin = WINDOW.with_borrow(|w| w.ui.appearance.skin.clone());
                    let (px, py, inside) = match point {
                        Some(p) => (p.x, p.y, true),
                        None => (0, 0, false),
                    };
                    let (needs_redraw, zone_changed) = LIQUID.with_borrow_mut(|l| {
                        l.as_mut().map_or((false, false), |host| {
                            host.stage_pointer(px, py, inside, &skin)
                        })
                    });
                    if let Some(edge) = edge {
                        dispatch(hwnd, Event::Pointer(edge));
                    } else if zone_changed {
                        let (dpi, reduced, clock_text) = WINDOW.with_borrow(|w| {
                            let mut time = String::new();
                            if w.ui.idle() {
                                let mut local = SYSTEMTIME::default();
                                GetLocalTime(&mut local);
                                time = format!("{:02}:{:02}", local.wHour, local.wMinute);
                            }
                            (w.geometry.dpi(), w.reduced, time)
                        });
                        let now_ms = motion_now().as_secs_f64() * 1000.0;
                        WINDOW.with_borrow(|w| {
                            LIQUID.with_borrow_mut(|l| {
                                if let Some(host) = l.as_mut() {
                                    host.sync_from_controller(
                                        &w.ui,
                                        &clock_text,
                                        reduced,
                                        now_ms,
                                        dpi,
                                    );
                                }
                            });
                        });
                        redraw(hwnd);
                    } else if needs_redraw {
                        let reduced = WINDOW.with_borrow(|w| w.reduced);
                        let now_ms = motion_now().as_secs_f64() * 1000.0;
                        LIQUID.with_borrow_mut(|l| {
                            if let Some(host) = l.as_mut() {
                                host.sync_pointer(&skin, reduced, now_ms);
                            }
                        });
                        redraw(hwnd);
                    }
                } else {
                    if let Some(edge) = sample_pointer(hwnd, message == WM_MOUSELEAVE) {
                        dispatch(hwnd, Event::Pointer(edge));
                    }
                    pointer_feedback(hwnd, point);
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP => {
                click(hwnd, input::point(lp), message == WM_LBUTTONDOWN)
            }
            WM_INPUT => {
                if input::outside_down(hwnd, lp) && WINDOW.with_borrow(|w| w.ui.model.pinned()) {
                    dismiss(hwnd, false);
                }
                return DefWindowProcW(hwnd, message, wp, lp);
            }
            WM_TIMER if wp == DEADLINE => dispatch(hwnd, Event::Tick),
            WM_TIMECHANGE => dispatch(hwnd, Event::Tick),
            WM_KEYDOWN if keyboard_mode() => keyboard(hwnd, wp as u16, lp & (1 << 30) != 0),
            WM_CHAR if WINDOW.with_borrow(|w| w.ui.editing()) => {
                update(hwnd, |ui| ui.input_char(&Uptime, wp as u16));
                #[cfg(feature = "assistant")]
                drain_assistant_edits(hwnd);
            }
            WM_KILLFOCUS if keyboard_mode() && !ACQUIRING_FOCUS.get() => {
                #[cfg(feature = "assistant")]
                ASSISTANT.with_borrow_mut(|a| {
                    if let Some(host) = a.as_mut() {
                        host.set_editing(false);
                    }
                });
                update(hwnd, |ui| ui.blur(&Uptime));
                #[cfg(feature = "assistant")]
                sync_assistant_ui(hwnd);
            }
            WM_SETCURSOR => {
                let mut point = POINT::default();
                if GetCursorPos(&mut point) != 0 && ScreenToClient(hwnd, &mut point) != 0 {
                    let is_control = if liquid_enabled() {
                        LIQUID.with_borrow(|l| {
                            l.as_ref().is_some_and(|host| {
                                matches!(
                                    host.hit_test(point.x, point.y),
                                    liquid::bridge::LiquidHit::Control(..)
                                )
                            })
                        })
                    } else {
                        WINDOW.with_borrow(|window| matches!(window.hit(point), Hit::Control(_)))
                    };
                    if is_control {
                        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                        return 1;
                    }
                }
                return DefWindowProcW(hwnd, message, wp, lp);
            }
            tray::CALLBACK if tray::requested(lp) => menu(hwnd, input::point(wp as isize)),
            WM_DESTROY => {
                #[cfg(feature = "assistant")]
                {
                    ASSISTANT.with_borrow_mut(|a| {
                        if let Some(host) = a.as_mut() {
                            host.wipe_sensitive();
                        }
                        *a = None;
                    });
                }
                drop(WINDOW.with_borrow_mut(|w| w.drop_target.take()));
                TREE.with(|tree| tree.clear());
                paint::clear_caches();
                LIQUID.with_borrow_mut(|l| {
                    if let Some(host) = l.as_mut() {
                        host.clear();
                    }
                });
                LIQUID.with_borrow_mut(|l| *l = None);
                LIQUID_ACTIVE.set(false);
                WTSUnRegisterSessionNotification(hwnd);
                drop(
                    WINDOW
                        .with_borrow_mut(|w| (w.tracker.take(), w.adapter.take(), w.loader.take())),
                );
                if WINDOW.with_borrow(|w| w.ui.model.pinned()) {
                    let _ = input::watch_outside_clicks(hwnd, false);
                }
                WINDOW.with_borrow_mut(|window| {
                    window.ui.model.dispatch(&Uptime, Event::Exit);
                });
                tray::remove(hwnd);
                PostQuitMessage(0);
            }
            _ if message != 0 && message == TASKBAR_CREATED.get() => {
                if tray::install(hwnd).is_err() {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                } else {
                    describe_skin(hwnd);
                }
            }
            _ => return DefWindowProcW(hwnd, message, wp, lp),
        }
    }
    0
}
