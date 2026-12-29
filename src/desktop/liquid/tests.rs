use std::collections::HashSet;

use inv_island::{
    AudioDevice, AudioStatus, Card, Completion, CompletionId, Countdown, Details, Event, FakeClock,
    Media, MediaTimeline, NoteEdit, Playback, Pointer, PowerStatus, PrivacyStatus, ShelfItem,
    SystemStats, TimerAction, Transport, View,
};
use windows_sys::Win32::Foundation::RECT;

use super::super::controller::Controller;
use super::super::media::{EDGE, Key, Update};
use super::super::paint::measure_text_px;
use super::super::panel::{Action, Artwork, Font};
use super::bridge::{LiquidHit, LiquidHost, LiquidRelease, anchor_canvas, next_card};
use super::layout::build_scene;
use super::material::render_liquid;
use super::physics::PhysicsEngine;
use super::sdf::SdfShape;
use super::types::*;
use crate::skin::{GlassMode, Preset, Skin};
#[path = "journey.rs"]
mod journey;

const TRANSITION_STAMPS_MS: [u64; 11] = [0, 30, 60, 90, 120, 150, 180, 220, 260, 320, 400];
const MARGIN_DIP: f32 = 20.0;

fn test_screen() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

fn test_work() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    }
}

fn sample_cover() -> Artwork {
    let mut data = Vec::with_capacity(EDGE * EDGE * 4);
    for y in 0..EDGE {
        for x in 0..EDGE {
            let (u, v) = (x as f32 / EDGE as f32, y as f32 / EDGE as f32);
            let sky = [
                (141. - 53. * v) as u8,
                (73. + 150. * v) as u8,
                (183. + 100. * v) as u8,
                255,
            ];
            let color = if v > 0.9 - u * 0.23 + (u * 12.).sin() * 0.026 {
                [56, 24, 26, 255]
            } else if v > 0.65 + u * 0.21 + (u * 9.).sin() * 0.03 {
                [95, 47, 70, 255]
            } else if v > 0.56 + (u * 8.).cos() * 0.065 {
                [115, 66, 137, 255]
            } else if (u - 0.64).powi(2) + (v - 0.4).powi(2) < 0.038 {
                [176, 239, 255, 255]
            } else {
                sky
            };
            data.extend(color);
        }
    }
    Artwork::Cover(data.into())
}

fn sample_media(title: &str, artist: Option<&str>) -> Media {
    Media {
        title: title.into(),
        artist: artist.map(str::to_owned),
        playback: Playback::Playing,
        supported: vec![
            Transport::Previous,
            Transport::Play,
            Transport::Pause,
            Transport::Next,
        ],
    }
}

fn default_details() -> (AudioStatus, Vec<ShelfItem>) {
    let audio = AudioStatus {
        available: true,
        volume: 68,
        muted: false,
        devices: vec![
            AudioDevice {
                id: "dev0".into(),
                name: "Studio Monitors".into(),
                active: true,
            },
            AudioDevice {
                id: "dev1".into(),
                name: "AirPods Pro".into(),
                active: false,
            },
            AudioDevice {
                id: "dev2".into(),
                name: "HDMI Display".into(),
                active: false,
            },
        ],
    };
    let shelf = vec![
        ShelfItem {
            name: "Cover study.png".into(),
            path: r"C:\Test\Cover study.png".into(),
            size_bytes: 560_312,
            is_dir: false,
        },
        ShelfItem {
            name: "Release plan.md".into(),
            path: r"C:\Test\Release plan.md".into(),
            size_bytes: 14_200,
            is_dir: false,
        },
    ];
    (audio, shelf)
}

fn measure_dip(dpi: i32, font: Font, text: &str) -> (f32, f32) {
    let (w, h) = measure_text_px(dpi, font, text);
    (px_to_dip(w as f32, dpi), px_to_dip(h as f32, dpi))
}

fn render_snapshot(
    snap: &MotionSnapshot,
    pointer: PointerState,
    theme: &LiquidTheme,
    skin: &Skin,
    backdrop: WallpaperBackdrop,
    dpi: i32,
) -> (SdfShape, CanvasFrame, Vec<u32>) {
    let shape = SdfShape::from_snapshot(snap, skin);
    let canvas = anchor_canvas(
        test_screen(),
        test_work(),
        &shape,
        MARGIN_DIP,
        skin.offset_x,
        dpi,
    );
    let count = canvas.width_px.max(1) as usize * canvas.height_px.max(1) as usize;
    let mut pixels = vec![0u32; count];
    render_liquid(
        &mut pixels,
        canvas,
        snap,
        &shape,
        pointer,
        theme,
        skin,
        backdrop,
    )
    .unwrap();
    (shape, canvas, pixels)
}

fn write_preview(name: &str, canvas: CanvasFrame, data: &[u32]) {
    if let Some(dir) = std::env::var_os("INV_LIQUID_PREVIEW") {
        let file = format!("{name}-{}-{}.bgra", canvas.width_px, canvas.height_px);
        let bytes: Vec<u8> = data.iter().flat_map(|p| p.to_le_bytes()).collect();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(std::path::Path::new(&dir).join(file), bytes).unwrap();
    }
}

fn assert_premultiplied_and_clear_corners(
    pixels: &[u32],
    canvas: CanvasFrame,
    backdrop: WallpaperBackdrop,
    label: &str,
) {
    let w = canvas.width_px as usize;
    let h = canvas.height_px as usize;
    assert_eq!(pixels.len(), w * h, "{label}: pixel buffer size mismatch");
    for (idx, &p) in pixels.iter().enumerate() {
        let a = p >> 24;
        let r = (p >> 16) & 255;
        let g = (p >> 8) & 255;
        let b = p & 255;
        assert!(
            r <= a && g <= a && b <= a,
            "{label}: non-premultiplied pixel at {idx}: {p:#010x}"
        );
    }
    if backdrop == WallpaperBackdrop::Transparent && w > 1 && h > 1 {
        for corner in [0, w - 1, w * (h - 1), w * h - 1] {
            assert_eq!(
                pixels[corner] >> 24,
                0,
                "{label}: expected transparent corner at {corner}, got {:#010x}",
                pixels[corner]
            );
        }
    }
}

fn assert_unique_scene_ids(elements: &[LiquidElement], ctx: &str) {
    let mut seen = HashSet::new();
    for el in elements {
        assert!(
            seen.insert(el.id),
            "{ctx}: duplicate ElementId {:?} in scene",
            el.id
        );
    }
}

fn assert_unique_snapshot_ids(elements: &[AnimatedElement], ctx: &str) {
    let mut seen = HashSet::new();
    for anim in elements {
        assert!(
            seen.insert(anim.element.id),
            "{ctx}: duplicate ElementId {:?} in snapshot",
            anim.element.id
        );
    }
}

fn assert_no_text_clipping(snap: &MotionSnapshot, ctx: &str) {
    for anim in &snap.elements {
        if anim.opacity <= 0.25 || anim.retiring {
            continue;
        }
        if let ElementKind::Label { text, .. } = &anim.element.kind {
            if text.is_empty() {
                continue;
            }
            let surface = match anim.element.bubble {
                BubbleAssignment::Primary => snap.primary.rect,
                BubbleAssignment::Secondary => {
                    snap.secondary
                        .expect("secondary label requires secondary surface")
                        .rect
                }
            };
            assert!(
                anim.bounds.w > 0.0 && anim.bounds.h > 0.0,
                "{ctx}: zero-sized label {:?} ({text:?})",
                anim.element.id
            );
            assert!(
                anim.bounds.x >= surface.x - 1.0
                    && anim.bounds.right() <= surface.right() + 1.0
                    && anim.bounds.y >= surface.y - 1.0
                    && anim.bounds.bottom() <= surface.bottom() + 1.0,
                "{ctx}: label {:?} ({text:?}) clipped bounds={:?} outside surface={:?}",
                anim.element.id,
                anim.bounds,
                surface
            );
        }
    }
}

#[test]
fn canvas_preserves_fractional_anchors_and_clamps_the_glass_before_padding() {
    let screen = RECT {
        left: -1919,
        top: -240,
        right: 0,
        bottom: 840,
    };
    let work = RECT {
        left: -1880,
        top: -210,
        right: -20,
        ..screen
    };
    let ui = Controller::new();
    for dpi in [96, 120, 144] {
        let mut host = LiquidHost::new(dpi);
        host.sync_from_controller(&ui, "09:41", true, 0.0, dpi);
        let shape = host.shape.as_ref().unwrap();
        let body = shape.bounding_dip(0.0);
        for offset in [i32::MIN, 5, i32::MAX] {
            let canvas = anchor_canvas(screen, work, shape, MARGIN_DIP, offset, dpi);
            let x = canvas.screen_pos[0] as f32 - dip_to_px(canvas.origin_dip[0], dpi);
            let y = canvas.screen_pos[1] as f32 - dip_to_px(canvas.origin_dip[1], dpi);
            let left = x + dip_to_px(body.x, dpi);
            let right = x + dip_to_px(body.right(), dpi);
            let top = y + dip_to_px(body.y, dpi);
            let x_error = match offset {
                i32::MIN => left - work.left as f32,
                i32::MAX => right - work.right as f32,
                _ => x - (screen.left as f32 * 0.5 + dip_to_px(5.0, dpi)),
            };
            assert!(
                x_error.abs() < 0.001,
                "DPI {dpi}, offset {offset}, x error {x_error}"
            );
            assert!((top - work.top as f32).abs() < 0.001);
            let margin = dip_to_px(MARGIN_DIP, dpi);
            assert!(left - canvas.screen_pos[0] as f32 >= margin - 0.001);
            assert!((canvas.screen_pos[0] + canvas.width_px) as f32 - right >= margin - 0.001);
        }
    }
}

#[test]
fn content_driven_width_scaling_and_artwork_recentering() {
    let skin = Skin::default();
    let cover = sample_cover();
    let (audio, _) = default_details();
    let details = Details {
        card: Card::Activity,
        privacy: PrivacyStatus::default(),
        timeline: None,
        power: PowerStatus::default(),
        audio: &audio,
        brightness: Some(75),
        stats: SystemStats::default(),
        shelf: &[],
        shelf_revision: 0,
        shelf_drag_over: false,
        note: "",
        note_editing: false,
        caret: 0,
        media_pulse: false,
    };

    let short = sample_media("Hi", None);
    let long = sample_media(
        "Midnight Reflections at the Northern Observatory Suite",
        Some("Nova Vale Ensemble"),
    );

    let mut hyst_short = LayoutHysteresis::default();
    let mut hyst_long = LayoutHysteresis::default();
    let mut measure = |font: Font, text: &str| measure_dip(144, font, text);

    let short_scene = build_scene(
        &mut hyst_short,
        &LayoutInput {
            view: View::Music(&short),
            details: &details,
            pinned: false,
            hover_zone: HoverZone::None,
            artwork: Some(&cover),
            clock_text: "09:41",
            skin: &skin,
            dpi: 144,
            work_width_dip: 1280.0,
            track_revision: 1,
            active_device: Some(0),
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        },
        &mut measure,
    );
    let long_scene = build_scene(
        &mut hyst_long,
        &LayoutInput {
            view: View::Music(&long),
            details: &details,
            pinned: false,
            hover_zone: HoverZone::None,
            artwork: Some(&cover),
            clock_text: "09:41",
            skin: &skin,
            dpi: 144,
            work_width_dip: 1280.0,
            track_revision: 2,
            active_device: Some(0),
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        },
        &mut measure,
    );

    assert_unique_scene_ids(&short_scene.elements, "short_scene");
    assert_unique_scene_ids(&long_scene.elements, "long_scene");
    assert!(
        short_scene.primary.rect.w < long_scene.primary.rect.w,
        "short={} must be narrower than long={}",
        short_scene.primary.rect.w,
        long_scene.primary.rect.w
    );
    assert!(short_scene.primary.rect.w >= skin.geometry.minimum_width as f32);
    assert!(long_scene.primary.rect.w <= skin.geometry.maximum_width as f32);
    assert!(short_scene.primary.rect.cx().abs() < 1.0);
    assert!(long_scene.primary.rect.cx().abs() < 1.0);

    // Artwork removal reclaims space and keeps the shell centered around x = 0.
    let mut no_art_skin = skin.clone();
    no_art_skin.show_artwork = false;
    let mut hyst_no_art = LayoutHysteresis::default();
    let no_art_scene = build_scene(
        &mut hyst_no_art,
        &LayoutInput {
            view: View::Music(&long),
            details: &details,
            pinned: false,
            hover_zone: HoverZone::None,
            artwork: None,
            clock_text: "09:41",
            skin: &no_art_skin,
            dpi: 144,
            work_width_dip: 1280.0,
            track_revision: 2,
            active_device: Some(0),
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        },
        &mut measure,
    );
    assert!(
        !no_art_scene
            .elements
            .iter()
            .any(|e| e.id == ElementId::MediaArtwork)
    );
    let title_with_art = long_scene
        .elements
        .iter()
        .find(|e| e.id == ElementId::MediaTitle)
        .unwrap();
    let title_no_art = no_art_scene
        .elements
        .iter()
        .find(|e| e.id == ElementId::MediaTitle)
        .unwrap();
    let offset_with_art = title_with_art.bounds.x - long_scene.primary.rect.x;
    let offset_no_art = title_no_art.bounds.x - no_art_scene.primary.rect.x;
    assert!(
        offset_no_art < offset_with_art,
        "title offset should move left when artwork is removed: with={offset_with_art} without={offset_no_art}"
    );
    assert!(no_art_scene.primary.rect.cx().abs() < 1.0);

    // Idle clock hysteresis stays stable across minute digits.
    let mut hyst_idle = LayoutHysteresis::default();
    let idle_a = build_scene(
        &mut hyst_idle,
        &LayoutInput {
            view: View::Idle,
            details: &details,
            pinned: false,
            hover_zone: HoverZone::None,
            artwork: None,
            clock_text: "11:11",
            skin: &skin,
            dpi: 144,
            work_width_dip: 1280.0,
            track_revision: 0,
            active_device: None,
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        },
        &mut measure,
    );
    let idle_b = build_scene(
        &mut hyst_idle,
        &LayoutInput {
            view: View::Idle,
            details: &details,
            pinned: false,
            hover_zone: HoverZone::None,
            artwork: None,
            clock_text: "08:58",
            skin: &skin,
            dpi: 144,
            work_width_dip: 1280.0,
            track_revision: 0,
            active_device: None,
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        },
        &mut measure,
    );
    assert!((idle_a.primary.rect.w - idle_b.primary.rect.w).abs() < 1.0);
}

#[test]
fn compact_to_expanded_shared_element_transition() {
    let skin = Skin::default();
    let theme = LiquidTheme::resolve(&skin, true);
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let (audio, _) = default_details();
    let details = Details {
        card: Card::Activity,
        privacy: PrivacyStatus::default(),
        timeline: Some(MediaTimeline {
            position_ms: 48_000,
            duration_ms: 210_000,
            seekable: true,
        }),
        power: PowerStatus::default(),
        audio: &audio,
        brightness: Some(80),
        stats: SystemStats::default(),
        shelf: &[],
        shelf_revision: 0,
        shelf_drag_over: false,
        note: "",
        note_editing: false,
        caret: 0,
        media_pulse: false,
    };

    let mut hyst = LayoutHysteresis::default();
    let mut measure = |font: Font, text: &str| measure_dip(144, font, text);
    let compact = build_scene(
        &mut hyst,
        &LayoutInput {
            view: View::Music(&media),
            details: &details,
            pinned: false,
            hover_zone: HoverZone::None,
            artwork: Some(&cover),
            clock_text: "09:41",
            skin: &skin,
            dpi: 144,
            work_width_dip: 1280.0,
            track_revision: 1,
            active_device: Some(0),
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        },
        &mut measure,
    );
    let expanded = build_scene(
        &mut hyst,
        &LayoutInput {
            view: View::Expanded {
                media: Some(&media),
                focus: None,
                actions: &[TimerAction::Start],
            },
            details: &details,
            pinned: true,
            hover_zone: HoverZone::Primary,
            artwork: Some(&cover),
            clock_text: "09:41",
            skin: &skin,
            dpi: 144,
            work_width_dip: 1280.0,
            track_revision: 1,
            active_device: Some(0),
            settings_failed: false,
            status: None,
            context_open: false,
            media_pulse_phase: None,
        },
        &mut measure,
    );
    assert_unique_scene_ids(&compact.elements, "compact");
    assert_unique_scene_ids(&expanded.elements, "expanded");

    let mut physics = PhysicsEngine::new();
    let pointer = PointerState::default();
    physics.sync(&compact, pointer, &skin, true, 0.0);
    physics.sync(&expanded, pointer, &skin, false, 0.0);

    let mut prev_art_w = 0.0f32;
    let mut prev_art_rect: Option<FRect> = None;
    let mut sim_ms = 0u64;
    for ms in TRANSITION_STAMPS_MS {
        if ms == 0 {
            physics.step(0.0, &skin, false);
        } else {
            while sim_ms < ms {
                sim_ms = (sim_ms + 10).min(ms);
                physics.step(sim_ms as f64, &skin, false);
            }
        }
        let snap = physics.snapshot();
        let ctx = format!("expand@{ms}ms");
        assert_unique_snapshot_ids(&snap.elements, &ctx);
        assert_no_text_clipping(&snap, &ctx);

        let artworks: Vec<&AnimatedElement> = snap
            .elements
            .iter()
            .filter(|a| a.element.id == ElementId::MediaArtwork)
            .collect();
        assert_eq!(artworks.len(), 1, "{ctx}: expected single MediaArtwork");
        let art = artworks[0];
        assert!(!art.retiring && art.opacity > 0.5, "{ctx}: artwork faded");
        if ms > 0 {
            assert!(
                art.bounds.w + 0.5 >= prev_art_w,
                "{ctx}: artwork shrank unexpectedly: prev={prev_art_w} cur={}",
                art.bounds.w
            );
            if let Some(prev) = prev_art_rect {
                let jump = (art.bounds.x - prev.x)
                    .abs()
                    .max((art.bounds.y - prev.y).abs());
                assert!(jump < 32.0, "{ctx}: artwork jumped by {jump} DIP");
            }
        }
        prev_art_w = art.bounds.w;
        prev_art_rect = Some(art.bounds);

        let (_, canvas, pixels) = render_snapshot(
            &snap,
            pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            144,
        );
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            WallpaperBackdrop::Transparent,
            &ctx,
        );
        write_preview(&format!("expand-{ms:03}"), canvas, &pixels);
    }
    assert!(
        prev_art_w
            > compact
                .elements
                .iter()
                .find(|e| e.id == ElementId::MediaArtwork)
                .unwrap()
                .bounds
                .w,
        "artwork should expand during compact -> expanded transition"
    );
}

#[test]
fn music_and_focus_split_and_merge_with_click_through_gap() {
    let mut skin = Skin::default();
    skin.interaction.split_activities = true;
    let theme = LiquidTheme::resolve(&skin, true);
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let timer = Countdown {
        seconds: 1245,
        total_seconds: 1500,
        paused: false,
    };

    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.receive(
        &clock,
        Update::Snapshot(
            Key {
                generation: 1,
                revision: 1,
            },
            Some(media.clone()),
        ),
    );
    ui.receive(
        &clock,
        Update::Cover(
            Key {
                generation: 1,
                revision: 1,
            },
            match &cover {
                Artwork::Cover(p) => p.clone(),
                Artwork::Placeholder => unreachable!(),
            },
        ),
    );
    ui.appearance.skin = skin.clone();

    let mut host = LiquidHost::new(144);
    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);

    // Trigger split by starting the focus timer.
    ui.model.dispatch(&clock, Event::Timer(TimerAction::Start));
    assert!(matches!(ui.model.view(), View::MusicAndFocus(..)));
    host.sync_from_controller(&ui, "09:41", false, 0.0, 144);
    assert!(host.scene.as_ref().unwrap().split_active);

    let mut sim_ms = 0u64;
    for ms in TRANSITION_STAMPS_MS {
        if ms == 0 {
            assert!(host.step_frame(&skin, false, 0.0, 144));
        } else {
            while sim_ms < ms {
                sim_ms = (sim_ms + 10).min(ms);
                assert!(host.step_frame(&skin, false, sim_ms as f64, 144));
            }
        }
        let snap = host.snapshot.as_ref().unwrap();
        let ctx = format!("split@{ms}ms");
        assert_unique_snapshot_ids(&snap.elements, &ctx);

        let (_, canvas, pixels) = render_snapshot(
            snap,
            host.pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            144,
        );
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            WallpaperBackdrop::Transparent,
            &ctx,
        );
        write_preview(&format!("split-{ms:03}"), canvas, &pixels);
    }

    // Settle completely and verify click-through gap between separated bubbles.
    let mut t = 416.0;
    while host.is_animating() && t <= 1200.0 {
        host.step_frame(&skin, false, t, 144);
        t += 16.0;
    }
    let snap = host.snapshot.as_ref().unwrap();
    assert_no_text_clipping(snap, "split@settled");
    let secondary = snap.secondary.expect("settled split has secondary bubble");
    let primary = snap.primary.rect;
    assert!(
        primary.right() < secondary.rect.x || secondary.rect.right() < primary.x,
        "separated bubbles must have positive horizontal gap: primary={primary:?}, secondary={:?}",
        secondary.rect
    );

    let gap_x_dip = if primary.right() < secondary.rect.x {
        (primary.right() + secondary.rect.x) * 0.5
    } else {
        (secondary.rect.right() + primary.x) * 0.5
    };
    let gap_y_dip = primary.cy();
    let (shape, canvas, pixels) = render_snapshot(
        snap,
        host.pointer,
        &theme,
        &skin,
        WallpaperBackdrop::Transparent,
        144,
    );
    assert!(
        shape.hit_surface(gap_x_dip, gap_y_dip).is_none(),
        "gap midpoint ({gap_x_dip}, {gap_y_dip}) must have hit_surface == None"
    );
    let gap_px = dip_to_px(gap_x_dip - canvas.origin_dip[0], canvas.dpi).round() as i32;
    let gap_py = dip_to_px(gap_y_dip - canvas.origin_dip[1], canvas.dpi).round() as i32;
    assert_eq!(
        pixels[gap_py as usize * canvas.width_px as usize + gap_px as usize] >> 24,
        0,
        "gap pixel ({gap_px}, {gap_py}) must be fully transparent (alpha == 0)"
    );
    assert_eq!(
        host.hit_test(gap_px, gap_py),
        LiquidHit::Disabled,
        "gap pixel must be click-through"
    );

    let p_px = dip_to_px(primary.cx() - canvas.origin_dip[0], canvas.dpi).round() as i32;
    let p_py = dip_to_px(primary.cy() - canvas.origin_dip[1], canvas.dpi).round() as i32;
    assert!(matches!(
        host.hit_test(p_px, p_py),
        LiquidHit::Body(BubbleAssignment::Primary) | LiquidHit::Control(..)
    ));
    let s_px = dip_to_px(secondary.rect.cx() - canvas.origin_dip[0], canvas.dpi).round() as i32;
    let s_py = dip_to_px(secondary.rect.cy() - canvas.origin_dip[1], canvas.dpi).round() as i32;
    assert!(matches!(
        host.hit_test(s_px, s_py),
        LiquidHit::Body(BubbleAssignment::Secondary) | LiquidHit::Control(..)
    ));

    // Merge back when timer cancels.
    let _ = timer;
    ui.model.dispatch(&clock, Event::Timer(TimerAction::Cancel));
    host.sync_from_controller(&ui, "09:41", false, t, 144);
    for step_ms in (0..=400).step_by(40) {
        host.step_frame(&skin, false, t + step_ms as f64, 144);
        let merge_snap = host.snapshot.as_ref().unwrap();
        assert_unique_snapshot_ids(&merge_snap.elements, &format!("merge@{step_ms}"));
    }
    let mut end_t = t + 420.0;
    while host.is_animating() && end_t <= t + 1200.0 {
        host.step_frame(&skin, false, end_t, 144);
        end_t += 16.0;
    }
    assert!(
        host.snapshot.as_ref().unwrap().secondary.is_none(),
        "merged island should collapse secondary bubble"
    );
}

#[test]
fn mid_transition_reversal_and_reduced_motion_snap() {
    let skin = Skin::default();
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.receive(
        &clock,
        Update::Snapshot(
            Key {
                generation: 1,
                revision: 1,
            },
            Some(media),
        ),
    );
    ui.receive(
        &clock,
        Update::Cover(
            Key {
                generation: 1,
                revision: 1,
            },
            match &cover {
                Artwork::Cover(p) => p.clone(),
                Artwork::Placeholder => unreachable!(),
            },
        ),
    );

    let mut host = LiquidHost::new(120);
    host.sync_from_controller(&ui, "09:41", true, 0.0, 120);
    let compact_rect = host.snapshot.as_ref().unwrap().primary.rect;

    // Expand then reverse at 90ms (sub-stepped below MAX_DT_SECS).
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    host.sync_from_controller(&ui, "09:41", false, 0.0, 120);
    for step_ms in (15..=90).step_by(15) {
        host.step_frame(&skin, false, step_ms as f64, 120);
    }
    let mid_rect = host.snapshot.as_ref().unwrap().primary.rect;
    assert!(mid_rect.w > compact_rect.w && mid_rect.h > compact_rect.h);

    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::OutsideClick));
    host.sync_from_controller(&ui, "09:41", false, 90.0, 120);
    let rev_start = host.snapshot.as_ref().unwrap().primary.rect;
    assert!(
        (rev_start.w - mid_rect.w).abs() < 1.0 && (rev_start.h - mid_rect.h).abs() < 1.0,
        "mid-transition reversal must not jump: mid={mid_rect:?}, rev_start={rev_start:?}"
    );

    let mut t = 106.0;
    while host.is_animating() && t <= 1200.0 {
        host.step_frame(&skin, false, t, 120);
        t += 16.0;
    }
    let settled_rect = host.snapshot.as_ref().unwrap().primary.rect;
    assert!(
        (settled_rect.w - compact_rect.w).abs() < 1.0
            && (settled_rect.h - compact_rect.h).abs() < 1.0,
        "reversed transition must return to compact: compact={compact_rect:?}, settled={settled_rect:?}"
    );

    // Reduced motion snaps immediately without animation frames.
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    host.sync_from_controller(&ui, "09:41", true, t, 120);
    assert!(!host.is_animating());
    assert!(host.snapshot.as_ref().unwrap().settled);
    assert_eq!(
        host.snapshot.as_ref().unwrap().primary.rect,
        host.scene.as_ref().unwrap().primary.rect
    );
}

#[test]
fn dpi_layouts_96_to_192_hit_testing_uia_and_keyboard_tab_order() {
    let skin = Skin::default();
    let theme = LiquidTheme::resolve(&skin, true);
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.receive(
        &clock,
        Update::Snapshot(
            Key {
                generation: 1,
                revision: 1,
            },
            Some(media),
        ),
    );
    ui.receive(
        &clock,
        Update::Cover(
            Key {
                generation: 1,
                revision: 1,
            },
            match &cover {
                Artwork::Cover(p) => p.clone(),
                Artwork::Placeholder => unreachable!(),
            },
        ),
    );
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));

    for dpi in [96, 120, 144, 168, 192] {
        let mut host = LiquidHost::new(dpi);
        host.sync_from_controller(&ui, "09:41", true, 0.0, dpi);
        let snap = host.snapshot.as_ref().unwrap();
        let canvas = host.canvas.unwrap();
        assert_eq!(canvas.dpi, dpi);
        assert!(canvas.width_px > 0 && canvas.height_px > 0);

        let (_, _, pixels) = render_snapshot(
            snap,
            host.pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            dpi,
        );
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            WallpaperBackdrop::Transparent,
            &format!("dpi-{dpi}"),
        );

        let buttons = host.uia_buttons();
        assert!(!buttons.is_empty(), "dpi {dpi}: expected UIA buttons");
        for (btn, rect) in &buttons {
            assert!(
                rect.left >= 0
                    && rect.top >= 0
                    && rect.right <= canvas.width_px
                    && rect.bottom <= canvas.height_px,
                "dpi {dpi}: UIA rect ({}, {}, {}, {}) out of canvas {}x{}",
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                canvas.width_px,
                canvas.height_px
            );
            let cx = (rect.left + rect.right) / 2;
            let cy = (rect.top + rect.bottom) / 2;
            assert_eq!(
                host.hit_test(cx, cy),
                LiquidHit::Control(
                    snap.elements
                        .iter()
                        .find(|a| a.element.enabled
                            && (a.element.action == Some(btn.action)
                                || matches!(
                                    (a.element.id, btn.action),
                                    (ElementId::PageDot(_), Action::Card(_))
                                )))
                        .unwrap()
                        .element
                        .id,
                    snap.elements
                        .iter()
                        .find(|a| a.element.enabled
                            && (a.element.action == Some(btn.action)
                                || matches!(
                                    (a.element.id, btn.action),
                                    (ElementId::PageDot(_), Action::Card(_))
                                )))
                        .unwrap()
                        .element
                        .action,
                ),
                "dpi {dpi}: hit_test at ({cx}, {cy}) should match {:?}",
                btn.action
            );
        }

        // Keyboard tab forward and backward wrap cleanly.
        let first = host.tab_elements(None, false).expect("first focusable");
        let last = host.tab_elements(None, true).expect("last focusable");
        assert_eq!(host.tab_elements(Some(last), false), Some(first));
        assert_eq!(host.tab_elements(Some(first), true), Some(last));
    }

    // Pointer hover, press, release, context menu toggle, and card cycling.
    let mut host = LiquidHost::new(144);
    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);
    let canvas = host.canvas.unwrap();
    let (_, btn_rect) = host.uia_buttons()[0];
    let bx = (btn_rect.left + btn_rect.right) / 2;
    let by = (btn_rect.top + btn_rect.bottom) / 2;
    assert!(host.update_pointer(bx, by, true, &skin));
    assert!(host.pointer.hot.is_some());
    assert!(host.pointer.proximity > 0.0);
    assert_ne!(host.pointer.hover_zone, HoverZone::None);
    assert!(matches!(host.press(bx, by), Some(LiquidHit::Control(..))));
    assert!(matches!(
        host.release(bx, by),
        LiquidRelease::Action(_) | LiquidRelease::CycleCard(_)
    ));

    // Releasing off-control cancels click.
    assert!(matches!(host.press(bx, by), Some(LiquidHit::Control(..))));
    assert_eq!(host.release(0, 0), LiquidRelease::None);

    // ContextMenuTrigger toggles context_open if present in scene.
    if let Some(trigger) = host
        .snapshot
        .as_ref()
        .unwrap()
        .elements
        .iter()
        .find(|a| a.element.id == ElementId::ContextMenuTrigger && a.element.enabled)
    {
        let r = trigger
            .bounds
            .to_px_rect(canvas.origin_dip[0], canvas.origin_dip[1], canvas.dpi);
        let tx = (r.left + r.right) / 2;
        let ty = (r.top + r.bottom) / 2;
        assert!(host.press(tx, ty).is_some());
        assert_eq!(host.release(tx, ty), LiquidRelease::ToggleContextMenu);
        assert!(host.context_open);
        host.sync_from_controller(&ui, "09:41", true, 16.0, 144);
        assert!(
            host.snapshot
                .as_ref()
                .unwrap()
                .elements
                .iter()
                .any(|a| a.element.id == ElementId::ContextHide)
        );
    }

    assert_eq!(next_card(Card::Activity, false), Card::Controls);
    assert_eq!(next_card(Card::Activity, true), Card::Note);
}

#[test]
fn opaque_fallback_vs_adaptive_glass_and_wallpapers() {
    let obsidian = Skin::default();
    let mono = Skin::parse(Preset::Monochrome.source()).unwrap();
    assert!(!LiquidTheme::resolve(&obsidian, true).opaque_fallback);
    assert!(LiquidTheme::resolve(&obsidian, false).opaque_fallback);
    assert!(LiquidTheme::resolve(&mono, true).opaque_fallback);

    let mut glass_skin = obsidian.clone();
    glass_skin.material.glass_mode = GlassMode::Glass;
    let mut opaque_skin = obsidian.clone();
    opaque_skin.material.glass_mode = GlassMode::Opaque;

    let glass_theme = LiquidTheme::resolve(&glass_skin, true);
    let opaque_theme = LiquidTheme::resolve(&opaque_skin, true);
    assert!(!glass_theme.opaque_fallback);
    assert!(opaque_theme.opaque_fallback);
    assert_eq!(opaque_theme.opacity, 1.0);

    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.receive(
        &clock,
        Update::Snapshot(
            Key {
                generation: 1,
                revision: 1,
            },
            Some(media),
        ),
    );
    ui.receive(
        &clock,
        Update::Cover(
            Key {
                generation: 1,
                revision: 1,
            },
            match &cover {
                Artwork::Cover(p) => p.clone(),
                Artwork::Placeholder => unreachable!(),
            },
        ),
    );
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));

    let mut host = LiquidHost::new(144);
    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);
    let snap = host.snapshot.as_ref().unwrap();

    let (_, glass_canvas, glass_px) = render_snapshot(
        snap,
        host.pointer,
        &glass_theme,
        &glass_skin,
        WallpaperBackdrop::Transparent,
        144,
    );
    let (_, opaque_canvas, opaque_px) = render_snapshot(
        snap,
        host.pointer,
        &opaque_theme,
        &opaque_skin,
        WallpaperBackdrop::Transparent,
        144,
    );
    assert_premultiplied_and_clear_corners(
        &glass_px,
        glass_canvas,
        WallpaperBackdrop::Transparent,
        "material-glass",
    );
    assert_premultiplied_and_clear_corners(
        &opaque_px,
        opaque_canvas,
        WallpaperBackdrop::Transparent,
        "material-opaque",
    );
    assert_ne!(glass_px, opaque_px);
    let center_row = opaque_canvas.height_px as usize / 2 * opaque_canvas.width_px as usize;
    let cx = opaque_canvas.width_px as usize / 2;
    assert_eq!(opaque_px[center_row + cx] >> 24, 255);
    assert!(glass_px[center_row + cx] >> 24 < 255);

    write_preview("material-glass", glass_canvas, &glass_px);
    write_preview("material-opaque", opaque_canvas, &opaque_px);

    let (_, dark_canvas, dark_px) = render_snapshot(
        snap,
        host.pointer,
        &glass_theme,
        &glass_skin,
        WallpaperBackdrop::DarkDesktop,
        144,
    );
    let (_, light_canvas, light_px) = render_snapshot(
        snap,
        host.pointer,
        &glass_theme,
        &glass_skin,
        WallpaperBackdrop::LightDesktop,
        144,
    );
    assert_premultiplied_and_clear_corners(
        &dark_px,
        dark_canvas,
        WallpaperBackdrop::DarkDesktop,
        "dark-wallpaper",
    );
    assert_premultiplied_and_clear_corners(
        &light_px,
        light_canvas,
        WallpaperBackdrop::LightDesktop,
        "light-wallpaper",
    );
    assert_ne!(dark_px, light_px);
    write_preview("dark-wallpaper", dark_canvas, &dark_px);
    write_preview("light-wallpaper", light_canvas, &light_px);
}

#[test]
fn workspace_cards_shelf_notes_controls_completion_and_preview_exports() {
    let skin = Skin::default();
    let theme = LiquidTheme::resolve(&skin, true);
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let (audio, shelf_items) = default_details();
    let clock = FakeClock::default();

    let make_controller = || {
        let mut ui = Controller::new();
        ui.configure(true, false);
        ui.receive(
            &clock,
            Update::Snapshot(
                Key {
                    generation: 1,
                    revision: 1,
                },
                Some(media.clone()),
            ),
        );
        ui.receive(
            &clock,
            Update::Cover(
                Key {
                    generation: 1,
                    revision: 1,
                },
                match &cover {
                    Artwork::Cover(p) => p.clone(),
                    Artwork::Placeholder => unreachable!(),
                },
            ),
        );
        ui.model.dispatch(
            &clock,
            Event::AudioChanged {
                status: audio.clone(),
                notify: false,
            },
        );
        ui.model.dispatch(
            &clock,
            Event::BrightnessChanged {
                percent: Some(74),
                notify: false,
            },
        );
        ui.model.dispatch(
            &clock,
            Event::PowerChanged {
                status: PowerStatus {
                    known: true,
                    ac: true,
                    charging: false,
                    percent: Some(88),
                },
                notify: false,
            },
        );
        ui.model.dispatch(
            &clock,
            Event::StatsChanged(SystemStats {
                cpu_pct: 18,
                ram_pct: 52,
                ram_used_tenths_gb: 84,
                ram_total_tenths_gb: 160,
            }),
        );
        ui.model.dispatch(
            &clock,
            Event::TimelineChanged(Some(MediaTimeline {
                position_ms: 52_000,
                duration_ms: 215_000,
                seekable: true,
            })),
        );
        ui
    };

    let render_host = |name: &str, ui: &Controller| {
        let mut host = LiquidHost::new(144);
        host.sync_from_controller(ui, "09:41", true, 0.0, 144);
        let snap = host.snapshot.as_ref().unwrap();
        assert_unique_snapshot_ids(&snap.elements, name);
        assert_no_text_clipping(snap, name);
        let (_, canvas, pixels) = render_snapshot(
            snap,
            host.pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            144,
        );
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            WallpaperBackdrop::Transparent,
            name,
        );
        write_preview(name, canvas, &pixels);
        host
    };

    // 1. Compact Music
    let compact_ui = make_controller();
    render_host("compact-music", &compact_ui);

    // 2. Split Music + Focus
    let mut split_ui = make_controller();
    split_ui
        .model
        .dispatch(&clock, Event::Timer(TimerAction::Start));
    let split_host = render_host("split-music-focus", &split_ui);
    assert!(split_host.snapshot.as_ref().unwrap().secondary.is_some());

    // 3. Expanded Music
    let mut expanded_ui = make_controller();
    expanded_ui
        .model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    render_host("expanded-music", &expanded_ui);

    // 4. Controls card
    let mut controls_ui = make_controller();
    controls_ui
        .model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    controls_ui
        .model
        .dispatch(&clock, Event::SelectCard(Card::Controls));
    let controls_host = render_host("controls", &controls_ui);
    assert!(
        controls_host
            .snapshot
            .as_ref()
            .unwrap()
            .elements
            .iter()
            .any(|e| matches!(
                e.element.id,
                ElementId::ControlVolume | ElementId::ControlMixer
            ))
    );

    // 5. File Shelf drag-over + settled shelf
    let mut drag_ui = make_controller();
    drag_ui.model.dispatch(&clock, Event::ShelfDrag(true));
    let mut drag_host = LiquidHost::new(144);
    drag_host.sync_from_controller(&drag_ui, "09:41", true, 0.0, 144);
    assert!(drag_host.scene.as_ref().unwrap().drop_receptive);
    assert!(
        drag_host
            .snapshot
            .as_ref()
            .unwrap()
            .elements
            .iter()
            .any(|e| e.element.id == ElementId::ShelfDropZone)
    );

    let mut shelf_ui = make_controller();
    shelf_ui
        .model
        .dispatch(&clock, Event::ShelfDrop(shelf_items));
    let shelf_host = render_host("file-shelf", &shelf_ui);
    assert!(
        shelf_host
            .snapshot
            .as_ref()
            .unwrap()
            .elements
            .iter()
            .any(|e| e.element.id == ElementId::ShelfItem(0))
    );

    // 6. Quick Notes card
    let mut note_ui = make_controller();
    note_ui
        .model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    note_ui
        .model
        .dispatch(&clock, Event::SelectCard(Card::Note));
    note_ui.model.dispatch(&clock, Event::NoteFocus(true));
    note_ui.model.dispatch(
        &clock,
        Event::NoteEdit(NoteEdit::Paste(
            "Ship Liquid Glass refraction pass.\nVerify 150% DPI contact sheet.".into(),
        )),
    );
    let note_host = render_host("quick-notes", &note_ui);
    assert!(
        note_host
            .snapshot
            .as_ref()
            .unwrap()
            .elements
            .iter()
            .any(|e| e.element.id == ElementId::NoteContent)
    );

    // 7. Completion Alert
    let mut complete_ui = Controller::new();
    complete_ui.configure(true, false);
    complete_ui
        .model
        .dispatch(&clock, Event::Timer(TimerAction::StartFive));
    let mut complete_clock = FakeClock::default();
    complete_clock.advance(std::time::Duration::from_secs(300));
    let completion_id = complete_ui
        .model
        .dispatch(&complete_clock, Event::Tick)
        .unwrap_or(CompletionId(1));
    let _ = Completion::Alert(completion_id);
    let complete_host = render_host("completion", &complete_ui);
    assert!(complete_host.scene.as_ref().unwrap().completion_glow);
}
