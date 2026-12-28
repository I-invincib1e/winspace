//! Opt-in profiling instrumentation and deterministic synthetic workload driver
//! for Phase 2 measurement. Compiles to zero-cost stubs unless `--features profile`
//! is enabled, and remains dormant unless `--profile` is passed on the CLI.

#[cfg(feature = "profile")]
mod imp {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::{Cell, RefCell};
    use std::io::{self, BufRead, Write};
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Instant;

    use inv_island::{Completion, Media, Playback, TimerAction, Transport, View};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_GDIOBJECTS_PEAK, GR_USEROBJECTS, GetCurrentProcess, GetCurrentThreadId,
        GetGuiResources,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP, WM_CLOSE};

    use super::super::media::{EDGE, Key, Pixels, Update};
    use crate::skin::Preset;

    pub const COMMAND: u32 = WM_APP + 7;

    static UI_THREAD_ID: AtomicU32 = AtomicU32::new(0);
    static ALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
    static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
    static REALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
    static DEALLOC_COUNT: AtomicU64 = AtomicU64::new(0);

    struct CountingAlloc;

    #[global_allocator]
    static GLOBAL: CountingAlloc = CountingAlloc;

    #[inline]
    fn is_ui_thread() -> bool {
        let target = UI_THREAD_ID.load(Ordering::Relaxed);
        target != 0 && unsafe { GetCurrentThreadId() } == target
    }

    // SAFETY: Delegates directly to `std::alloc::System` and updates relaxed
    // counters only on the designated UI thread without allocating or locking.
    unsafe impl GlobalAlloc for CountingAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if is_ui_thread() {
                ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
                ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
            }
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            if is_ui_thread() {
                ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
                ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
            }
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if is_ui_thread() {
                DEALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            }
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            if is_ui_thread() {
                REALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
                if new_size > layout.size() {
                    ALLOC_BYTES.fetch_add((new_size - layout.size()) as u64, Ordering::Relaxed);
                }
            }
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[derive(Clone, Copy, Default)]
    pub struct AllocSnap {
        pub allocs: u64,
        pub bytes: u64,
        pub reallocs: u64,
        pub deallocs: u64,
    }

    impl AllocSnap {
        pub fn now() -> Self {
            Self {
                allocs: ALLOC_COUNT.load(Ordering::Relaxed),
                bytes: ALLOC_BYTES.load(Ordering::Relaxed),
                reallocs: REALLOC_COUNT.load(Ordering::Relaxed),
                deallocs: DEALLOC_COUNT.load(Ordering::Relaxed),
            }
        }

        pub fn delta(self, earlier: Self) -> Self {
            Self {
                allocs: self.allocs.saturating_sub(earlier.allocs),
                bytes: self.bytes.saturating_sub(earlier.bytes),
                reallocs: self.reallocs.saturating_sub(earlier.reallocs),
                deallocs: self.deallocs.saturating_sub(earlier.deallocs),
            }
        }
    }

    #[derive(Clone, Copy, Default)]
    pub enum Reason {
        #[default]
        Update = 0,
        Frame = 1,
        Hover = 2,
        Rescale = 3,
    }

    #[derive(Clone, Copy, Default)]
    pub struct Probe {
        pub reason: Reason,
        pub view_tag: u8,
        pub dpi: i32,
        pub width_px: i32,
        pub height_px: i32,
        pub animating: u8,
        pub outgoing: u8,
        pub solid: u8,
        pub has_cover: u8,
        pub start_time: Option<Instant>,
        pub start_alloc: AllocSnap,
        pub update_us: u64,
        pub update_alloc: u64,
        pub geo_us: u64,
        pub surf_us: u64,
        pub text_us: u64,
        pub text_alloc: u64,
        pub raster_us: u64,
        pub raster_alloc: u64,
        pub backdrop_us: u64,
        pub shapes_us: u64,
        pub ink_us: u64,
        pub submit_us: u64,
        pub uia_us: u64,
        pub uia_alloc: u64,
        pub gdi_pre: u32,
        pub gdi_mid: u32,
        pub gdi_post: u32,
        pub gdi_peak: u32,
        pub user_handles: u32,
    }

    pub enum StdinCommand {
        Track {
            id: u32,
            cover: bool,
            playing: bool,
            artist: bool,
        },
        ClearMedia,
        Timer(TimerAction),
        Tick,
        Pointer(inv_island::Pointer),
        Skin(Preset),
        Dpi(i32),
        Quit,
    }

    thread_local! {
        static EPOCH: Cell<Option<Instant>> = const { Cell::new(None) };
        static STDIN_MODE: Cell<bool> = const { Cell::new(false) };
        static STDIN_RX: RefCell<Option<Receiver<StdinCommand>>> = const { RefCell::new(None) };
        static PENDING_PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) };
        static SYNTHETIC_KEY: Cell<Key> = const { Cell::new(Key { generation: 1, revision: 0 }) };
    }

    pub fn init() {
        UI_THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        let profile = std::env::args_os().any(|arg| arg == "--profile");
        let stdin = std::env::args_os().any(|arg| arg == "--profile-stdin");
        STDIN_MODE.set(stdin);
        if profile {
            EPOCH.set(Some(Instant::now()));
            let _ = writeln!(
                io::stderr(),
                "profile_hdr,ts_us,reason,view,w_px,h_px,dpi,anim,out,solid,cover,total_us,update_us,geo_us,surf_us,text_us,raster_us,backdrop_us,shapes_us,ink_us,submit_us,uia_us,alloc_n,realloc_n,alloc_b,upd_alloc,txt_alloc,rst_alloc,uia_alloc,gdi_pre,gdi_mid,gdi_post,gdi_peak,user_obj"
            );
        }
    }

    #[inline]
    pub fn active() -> bool {
        EPOCH.get().is_some()
    }

    #[inline]
    pub fn stdin_mode() -> bool {
        STDIN_MODE.get()
    }

    #[inline]
    pub fn gdi_objects() -> u32 {
        unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) }
    }

    #[inline]
    pub fn gdi_peak() -> u32 {
        unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS_PEAK) }
    }

    #[inline]
    pub fn user_objects() -> u32 {
        unsafe { GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS) }
    }

    pub fn view_tag(view: View<'_>) -> u8 {
        match view {
            View::Hidden => 0,
            View::Idle => 1,
            View::Music(_) => 2,
            View::Focus(_) => 3,
            View::MusicAndFocus(_, _) => 4,
            View::Expanded { .. } => 5,
            View::Complete(Completion::Alert(_)) => 6,
            View::Complete(Completion::Mark(_)) => 7,
            View::Hud(_) => 8,
        }
    }

    pub fn begin(_reason: Reason) -> Option<(Instant, AllocSnap)> {
        if !active() {
            return None;
        }
        Some((Instant::now(), AllocSnap::now()))
    }

    pub fn stage_update(start: Option<(Instant, AllocSnap)>) {
        let Some((t0, a0)) = start else { return };
        let a1 = AllocSnap::now();
        let d = a1.delta(a0);
        PENDING_PROBE.with_borrow_mut(|slot| {
            *slot = Some(Probe {
                reason: Reason::Update,
                start_time: Some(t0),
                start_alloc: a0,
                update_us: t0.elapsed().as_micros() as u64,
                update_alloc: d.allocs + d.reallocs,
                ..Probe::default()
            });
        });
    }

    pub fn begin_present(reason: Reason) -> Option<Probe> {
        if !active() {
            return None;
        }
        let mut probe = PENDING_PROBE
            .with_borrow_mut(|slot| slot.take())
            .unwrap_or_else(|| Probe {
                reason,
                start_time: Some(Instant::now()),
                start_alloc: AllocSnap::now(),
                ..Probe::default()
            });
        if matches!(reason, Reason::Hover | Reason::Rescale) {
            probe.reason = reason;
        }
        probe.gdi_pre = gdi_objects();
        Some(probe)
    }

    pub fn begin_frame(advance_us: u64, start: Option<(Instant, AllocSnap)>) -> Option<Probe> {
        let (t0, a0) = start?;
        Some(Probe {
            reason: Reason::Frame,
            start_time: Some(t0),
            start_alloc: a0,
            geo_us: advance_us,
            gdi_pre: gdi_objects(),
            ..Probe::default()
        })
    }

    pub fn clear_pending() {
        if active() {
            PENDING_PROBE.with_borrow_mut(|slot| *slot = None);
        }
    }

    pub fn finish(mut probe: Probe) {
        let Some(epoch) = EPOCH.get() else { return };
        let Some(t0) = probe.start_time else { return };
        probe.gdi_post = gdi_objects();
        probe.gdi_peak = gdi_peak();
        probe.user_handles = user_objects();
        let total_us = t0.elapsed().as_micros() as u64;
        let alloc = AllocSnap::now().delta(probe.start_alloc);
        let ts_us = epoch.elapsed().as_micros() as u64;
        let _ = writeln!(
            io::stderr(),
            "profile,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            ts_us,
            probe.reason as u8,
            probe.view_tag,
            probe.width_px,
            probe.height_px,
            probe.dpi,
            probe.animating,
            probe.outgoing,
            probe.solid,
            probe.has_cover,
            total_us,
            probe.update_us,
            probe.geo_us,
            probe.surf_us,
            probe.text_us,
            probe.raster_us,
            probe.backdrop_us,
            probe.shapes_us,
            probe.ink_us,
            probe.submit_us,
            probe.uia_us,
            alloc.allocs,
            alloc.reallocs,
            alloc.bytes,
            probe.update_alloc,
            probe.text_alloc,
            probe.raster_alloc,
            probe.uia_alloc,
            probe.gdi_pre,
            probe.gdi_mid,
            probe.gdi_post,
            probe.gdi_peak,
            probe.user_handles,
        );
    }

    fn synthetic_cover(seed: u32) -> Pixels {
        let mut data = Vec::with_capacity(EDGE * EDGE * 4);
        let shift = (seed.wrapping_mul(53) % 255) as f32;
        for y in 0..EDGE {
            for x in 0..EDGE {
                let (u, v) = (x as f32 / EDGE as f32, y as f32 / EDGE as f32);
                let b = ((80. + 140. * u + shift * 0.3) % 255.) as u8;
                let g = ((50. + 160. * v + shift * 0.5) % 255.) as u8;
                let r = ((120. + 110. * (1. - u) + shift * 0.7) % 255.) as u8;
                data.extend([b, g, r, 255]);
            }
        }
        data.into()
    }

    fn parse_command(line: &str) -> Option<StdinCommand> {
        let parts: Vec<_> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["track", id, cover, playing, artist] => Some(StdinCommand::Track {
                id: id.parse().ok()?,
                cover: *cover != "0",
                playing: *playing != "0",
                artist: *artist != "0",
            }),
            ["clear_media"] => Some(StdinCommand::ClearMedia),
            ["timer", "start"] => Some(StdinCommand::Timer(TimerAction::Start)),
            ["timer", "start5"] => Some(StdinCommand::Timer(TimerAction::StartFive)),
            ["timer", "pause"] => Some(StdinCommand::Timer(TimerAction::Pause)),
            ["timer", "resume"] => Some(StdinCommand::Timer(TimerAction::Resume)),
            ["timer", "cancel"] => Some(StdinCommand::Timer(TimerAction::Cancel)),
            ["tick"] => Some(StdinCommand::Tick),
            ["pointer", "enter"] => Some(StdinCommand::Pointer(inv_island::Pointer::Enter)),
            ["pointer", "leave"] => Some(StdinCommand::Pointer(inv_island::Pointer::Leave)),
            ["pointer", "click"] => Some(StdinCommand::Pointer(inv_island::Pointer::BodyClick)),
            ["pointer", "outside"] => {
                Some(StdinCommand::Pointer(inv_island::Pointer::OutsideClick))
            }
            ["skin", "obsidian"] => Some(StdinCommand::Skin(Preset::Obsidian)),
            ["skin", "monochrome"] => Some(StdinCommand::Skin(Preset::Monochrome)),
            ["dpi", value] => Some(StdinCommand::Dpi(value.parse().ok()?)),
            ["quit"] => Some(StdinCommand::Quit),
            _ => None,
        }
    }

    pub fn start_stdin(hwnd: HWND) {
        if !stdin_mode() {
            return;
        }
        let (tx, rx): (Sender<StdinCommand>, Receiver<StdinCommand>) = mpsc::channel();
        STDIN_RX.with_borrow_mut(|slot| *slot = Some(rx));
        let target = hwnd as isize;
        let _ = thread::Builder::new()
            .name("profile-stdin".into())
            .spawn(move || {
                let stdin = io::stdin();
                for line in stdin.lock().lines().map_while(Result::ok) {
                    if let Some(cmd) = parse_command(line.trim()) {
                        let quit = matches!(cmd, StdinCommand::Quit);
                        if tx.send(cmd).is_err() {
                            break;
                        }
                        unsafe { PostMessageW(target as HWND, COMMAND, 0, 0) };
                        if quit {
                            break;
                        }
                    }
                }
            });
    }

    pub fn take_commands() -> Vec<StdinCommand> {
        STDIN_RX.with_borrow_mut(|slot| {
            slot.as_ref()
                .map(|rx| rx.try_iter().collect())
                .unwrap_or_default()
        })
    }

    pub fn apply_synthetic_track(
        ui: &mut super::super::controller::Controller,
        clock: &impl inv_island::Clock,
        id: u32,
        cover: bool,
        playing: bool,
        artist: bool,
    ) {
        let mut key = SYNTHETIC_KEY.get();
        key.revision += 1;
        SYNTHETIC_KEY.set(key);
        let media = Media {
            title: format!("Synthetic Track {id:02} — Sample Playback"),
            artist: artist.then(|| format!("Synthetic Artist {id:02}")),
            playback: if playing {
                Playback::Playing
            } else {
                Playback::Paused
            },
            supported: vec![
                Transport::Previous,
                Transport::Play,
                Transport::Pause,
                Transport::Next,
            ],
        };
        ui.receive(clock, Update::Snapshot(key, Some(media)));
        if cover {
            ui.receive(clock, Update::Cover(key, synthetic_cover(id)));
        }
    }

    pub fn clear_synthetic_media(
        ui: &mut super::super::controller::Controller,
        clock: &impl inv_island::Clock,
    ) {
        let mut key = SYNTHETIC_KEY.get();
        key.generation += 1;
        key.revision = 0;
        SYNTHETIC_KEY.set(key);
        ui.receive(clock, Update::Snapshot(key, None));
    }

    pub fn close_window(hwnd: HWND) {
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
    }
}

#[cfg(not(feature = "profile"))]
#[allow(dead_code)]
mod imp {
    use std::time::Instant;
    use windows_sys::Win32::Foundation::HWND;

    #[derive(Clone, Copy, Default)]
    pub struct AllocSnap;

    impl AllocSnap {
        #[inline]
        pub fn now() -> Self {
            Self
        }
    }

    #[derive(Clone, Copy, Default)]
    pub enum Reason {
        #[default]
        Update,
        Frame,
        Hover,
        Rescale,
    }

    #[derive(Clone, Copy, Default)]
    pub struct Probe {
        pub view_tag: u8,
        pub dpi: i32,
        pub width_px: i32,
        pub height_px: i32,
        pub animating: u8,
        pub outgoing: u8,
        pub solid: u8,
        pub has_cover: u8,
        pub geo_us: u64,
        pub surf_us: u64,
        pub text_us: u64,
        pub text_alloc: u64,
        pub raster_us: u64,
        pub raster_alloc: u64,
        pub backdrop_us: u64,
        pub shapes_us: u64,
        pub ink_us: u64,
        pub submit_us: u64,
        pub uia_us: u64,
        pub uia_alloc: u64,
        pub gdi_mid: u32,
    }

    #[inline]
    pub fn init() {}
    #[inline]
    pub fn active() -> bool {
        false
    }
    #[inline]
    pub fn stdin_mode() -> bool {
        false
    }
    #[inline]
    pub fn gdi_objects() -> u32 {
        0
    }
    #[inline]
    pub fn view_tag(_: inv_island::View<'_>) -> u8 {
        0
    }
    #[inline]
    pub fn begin(_: Reason) -> Option<(Instant, AllocSnap)> {
        None
    }
    #[inline]
    pub fn stage_update(_: Option<(Instant, AllocSnap)>) {}
    #[inline]
    pub fn begin_present(_: Reason) -> Option<Probe> {
        None
    }
    #[inline]
    pub fn begin_frame(_: u64, _: Option<(Instant, AllocSnap)>) -> Option<Probe> {
        None
    }
    #[inline]
    pub fn clear_pending() {}
    #[inline]
    pub fn finish(_: Probe) {}
    #[inline]
    pub fn start_stdin(_: HWND) {}
}

pub use imp::*;
