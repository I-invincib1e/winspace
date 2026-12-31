use std::collections::HashSet;
use std::time::Duration;

use inv_island::{
    AudioDevice, AudioStatus, Card, Completion, CompletionId, Countdown, Details, Event, FakeClock,
    HudKind, Media, MediaTimeline, NoteEdit, Playback, Pointer, PowerStatus, PrivacyStatus,
    SHELF_CAP, ShelfItem, SystemStats, TimerAction, Transport, View,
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
    shape: &SdfShape,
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
        // Verify full-surface zero-alpha outside the rendered SDF (corners, perimeter & split gap).
        for row in 0..h {
            let y_dip = canvas.origin_dip[1] + px_to_dip(row as f32 + 0.5, canvas.dpi);
            let row_off = row * w;
            for col in 0..w {
                let px = pixels[row_off + col];
                if px != 0 {
                    let x_dip = canvas.origin_dip[0] + px_to_dip(col as f32 + 0.5, canvas.dpi);
                    let dist_px = dip_to_px(shape.eval(x_dip, y_dip).distance, canvas.dpi);
                    assert!(
                        dist_px <= 1.0,
                        "{label}: non-zero pixel {px:#010x} outside SDF (dist_px={dist_px:.2}) at px=({col},{row}) dip=({x_dip:.2},{y_dip:.2})"
                    );
                }
            }
        }
    } else if backdrop != WallpaperBackdrop::Transparent {
        assert!(
            pixels.iter().all(|&p| (p >> 24) == 255),
            "{label}: opaque wallpaper backdrop must remain alpha=255 everywhere"
        );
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

fn assert_no_text_clipping(snap: &MotionSnapshot, shape: &SdfShape, ctx: &str) {
    for anim in &snap.elements {
        if anim.opacity <= 0.25 || anim.retiring {
            continue;
        }
        let check_element = match &anim.element.kind {
            ElementKind::Label { text, .. } => !text.is_empty(),
            ElementKind::Button { .. }
            | ElementKind::Symbol { .. }
            | ElementKind::ShelfChip { .. }
            | ElementKind::NoteSurface { .. }
            | ElementKind::Transport { .. }
            | ElementKind::Slider { .. }
            | ElementKind::Artwork { .. } => true,
            ElementKind::Divider => false,
        };
        if !check_element {
            continue;
        }
        let surface = match anim.element.bubble {
            BubbleAssignment::Primary => snap.primary.rect,
            BubbleAssignment::Secondary => {
                snap.secondary
                    .expect("secondary element requires secondary surface")
                    .rect
            }
        };
        assert!(
            anim.bounds.w > 0.0 && anim.bounds.h > 0.0,
            "{ctx}: zero-sized element {:?}",
            anim.element.id
        );
        assert!(
            anim.bounds.x >= surface.x - 1.0
                && anim.bounds.right() <= surface.right() + 1.0
                && anim.bounds.y >= surface.y - 1.0
                && anim.bounds.bottom() <= surface.bottom() + 1.0,
            "{ctx}: element {:?} clipped bounds={:?} outside surface={:?}",
            anim.element.id,
            anim.bounds,
            surface
        );
        let dist = shape.eval(anim.bounds.cx(), anim.bounds.cy()).distance;
        assert!(
            dist <= 0.5,
            "{ctx}: element {:?} center ({:.2}, {:.2}) outside SDF (distance={dist:.2}, bounds={:?}, surface={surface:?})",
            anim.element.id,
            anim.bounds.cx(),
            anim.bounds.cy(),
            anim.bounds
        );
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

        let (shape, canvas, pixels) = render_snapshot(
            &snap,
            pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            144,
        );
        assert_no_text_clipping(&snap, &shape, &ctx);
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            &shape,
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

        let (shape, canvas, pixels) = render_snapshot(
            snap,
            host.pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            144,
        );
        for anim in &snap.elements {
            if anim.opacity <= 0.25 || anim.retiring {
                continue;
            }
            if matches!(&anim.element.kind, ElementKind::Label { text, .. } if text.is_empty()) {
                continue;
            }
            let d = shape.eval(anim.bounds.cx(), anim.bounds.cy()).distance;
            assert!(
                d <= 0.5,
                "{ctx}: active element {:?} escaped glass SDF (distance={d:.2})",
                anim.element.id
            );
        }
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            &shape,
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
    assert_no_text_clipping(snap, &shape, "split@settled");
    assert_premultiplied_and_clear_corners(
        &pixels,
        canvas,
        &shape,
        WallpaperBackdrop::Transparent,
        "split@settled",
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

        let (shape, _, pixels) = render_snapshot(
            snap,
            host.pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            dpi,
        );
        assert_no_text_clipping(snap, &shape, &format!("dpi-{dpi}"));
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            &shape,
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
            if btn.enabled {
                let matched = snap
                    .elements
                    .iter()
                    .find(|a| {
                        a.element.enabled
                            && (a.element.action == Some(btn.action)
                                || matches!(
                                    (a.element.id, btn.action),
                                    (ElementId::PageDot(_), Action::Card(_))
                                ))
                    })
                    .unwrap();
                assert_eq!(
                    host.hit_test(cx, cy),
                    LiquidHit::Control(matched.element.id, matched.element.action),
                    "dpi {dpi}: hit_test at ({cx}, {cy}) should match {:?}",
                    btn.action
                );
            } else {
                assert_eq!(
                    host.hit_test(cx, cy),
                    LiquidHit::Disabled,
                    "dpi {dpi}: disabled {:?} must hit-test as Disabled",
                    btn.action
                );
            }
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

    let (glass_shape, glass_canvas, glass_px) = render_snapshot(
        snap,
        host.pointer,
        &glass_theme,
        &glass_skin,
        WallpaperBackdrop::Transparent,
        144,
    );
    let (opaque_shape, opaque_canvas, opaque_px) = render_snapshot(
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
        &glass_shape,
        WallpaperBackdrop::Transparent,
        "material-glass",
    );
    assert_premultiplied_and_clear_corners(
        &opaque_px,
        opaque_canvas,
        &opaque_shape,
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

    let (dark_shape, dark_canvas, dark_px) = render_snapshot(
        snap,
        host.pointer,
        &glass_theme,
        &glass_skin,
        WallpaperBackdrop::DarkDesktop,
        144,
    );
    let (light_shape, light_canvas, light_px) = render_snapshot(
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
        &dark_shape,
        WallpaperBackdrop::DarkDesktop,
        "dark-wallpaper",
    );
    assert_premultiplied_and_clear_corners(
        &light_px,
        light_canvas,
        &light_shape,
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
        let (shape, canvas, pixels) = render_snapshot(
            snap,
            host.pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            144,
        );
        assert_no_text_clipping(snap, &shape, name);
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            &shape,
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

    // 7b. Music + Completion Alert folded card
    let mut mc_ui = make_controller();
    let mc_key = Key {
        generation: 1,
        revision: 1,
    };
    mc_ui.receive_live(
        &clock,
        Update::Snapshot(
            mc_key,
            Some(sample_media("Night Signal", Some("Nova Vale"))),
        ),
    );
    let Artwork::Cover(mc_cov) = sample_cover() else {
        unreachable!()
    };
    mc_ui.receive_live(&clock, Update::Cover(mc_key, mc_cov));
    mc_ui
        .model
        .dispatch(&clock, Event::Timer(TimerAction::StartFive));
    let mut mc_clock = FakeClock::default();
    mc_clock.advance(std::time::Duration::from_secs(300));
    mc_ui.model.dispatch(&mc_clock, Event::Tick);
    let mc_host = render_host("music-completion", &mc_ui);
    assert!(
        mc_host
            .snapshot
            .as_ref()
            .unwrap()
            .elements
            .iter()
            .any(|e| e.element.id == ElementId::CompletionCheck)
    );
}

#[test]
fn controls_shelf_notes_hud_context_drawer_and_uia_ordering() {
    let skin = Skin::default();
    let theme = LiquidTheme::resolve(&skin, true);
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let (audio, shelf_items) = default_details();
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
    ui.model.dispatch(
        &clock,
        Event::AudioChanged {
            status: audio,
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

    // Verify HUD variants render cleanly with no clipping or fake UIA controls.
    for (tag, hud_event) in [
        (
            "hud-vol",
            Event::AudioChanged {
                status: AudioStatus {
                    available: true,
                    volume: 46,
                    muted: false,
                    devices: Vec::new(),
                },
                notify: true,
            },
        ),
        (
            "hud-mute",
            Event::AudioChanged {
                status: AudioStatus {
                    available: true,
                    volume: 0,
                    muted: true,
                    devices: Vec::new(),
                },
                notify: true,
            },
        ),
        (
            "hud-bright",
            Event::BrightnessChanged {
                percent: Some(62),
                notify: true,
            },
        ),
        (
            "hud-power",
            Event::PowerChanged {
                status: PowerStatus {
                    known: true,
                    ac: false,
                    charging: false,
                    percent: Some(64),
                },
                notify: true,
            },
        ),
        ("hud-drop", Event::ShelfDrag(true)),
    ] {
        let mut hud_ui = Controller::new();
        hud_ui.configure(true, false);
        hud_ui.model.dispatch(&clock, hud_event);
        assert!(matches!(
            hud_ui.model.view(),
            View::Hud(
                HudKind::Volume { .. }
                    | HudKind::Brightness { .. }
                    | HudKind::Power { .. }
                    | HudKind::ShelfDrop { .. }
            )
        ));
        let mut host = LiquidHost::new(144);
        host.sync_from_controller(&hud_ui, "09:41", true, 0.0, 144);
        let snap = host.snapshot.as_ref().unwrap();
        assert_unique_snapshot_ids(&snap.elements, tag);
        let (shape, canvas, pixels) = render_snapshot(
            snap,
            host.pointer,
            &theme,
            &skin,
            WallpaperBackdrop::Transparent,
            144,
        );
        assert_no_text_clipping(snap, &shape, tag);
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            &shape,
            WallpaperBackdrop::Transparent,
            tag,
        );
        assert!(
            host.uia_buttons().is_empty(),
            "{tag}: HUD must have no UIA buttons"
        );
    }

    // Pin expanded view and verify animated transitions across Activity -> Controls -> Shelf -> Notes.
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    let mut host = LiquidHost::new(144);
    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);

    let mut sim_ms = 0.0;
    for card in [Card::Controls, Card::Shelf, Card::Note, Card::Activity] {
        ui.model.dispatch(&clock, Event::SelectCard(card));
        host.sync_from_controller(&ui, "09:41", false, sim_ms, 144);
        for _ in 0..8 {
            sim_ms += 40.0;
            host.step_frame(&skin, false, sim_ms, 144);
            let snap = host.snapshot.as_ref().unwrap();
            let ctx = format!("card-{card:?}@{sim_ms:.0}ms");
            assert_unique_snapshot_ids(&snap.elements, &ctx);
            let (shape, canvas, pixels) = render_snapshot(
                snap,
                host.pointer,
                &theme,
                &skin,
                WallpaperBackdrop::Transparent,
                144,
            );
            assert_no_text_clipping(snap, &shape, &ctx);
            assert_premultiplied_and_clear_corners(
                &pixels,
                canvas,
                &shape,
                WallpaperBackdrop::Transparent,
                &ctx,
            );
        }
        while host.is_animating() && sim_ms < 5000.0 {
            sim_ms += 16.0;
            host.step_frame(&skin, false, sim_ms, 144);
        }
    }

    // Verify Action::ContextMenu exposure & toggle on Card::Note, including IsEnabled true/false.
    ui.model.dispatch(&clock, Event::SelectCard(Card::Note));
    host.sync_from_controller(&ui, "09:41", true, sim_ms, 144);
    let initial_uia = host.uia_buttons();
    let ctx_btn = initial_uia
        .iter()
        .find(|(b, _)| b.action == Action::ContextMenu)
        .expect("Action::ContextMenu must be exposed in UIA when pinned");
    assert!(ctx_btn.0.enabled);
    assert_eq!(ctx_btn.0.name(), "More options and navigation");
    assert_eq!(ctx_btn.0.caption(), "More");
    assert!(!initial_uia.iter().any(|(b, _)| matches!(
        b.action,
        Action::NotePaste | Action::NoteCopy | Action::NoteClear | Action::HideTen
    )));

    // Toggle open via keyboard focus activation.
    host.set_focused(Some(ElementId::ContextMenuTrigger));
    assert_eq!(host.focused_action(), Some(Action::ContextMenu));
    assert_eq!(
        host.activate_focused(),
        Some(LiquidRelease::ToggleContextMenu)
    );
    assert!(host.context_open);
    host.sync_from_controller(&ui, "09:41", true, sim_ms + 16.0, 144);

    let open_empty_uia = host.uia_buttons();
    let find_uia = |buttons: &[(super::super::panel::Button, RECT)], act: Action| {
        buttons
            .iter()
            .find(|(b, _)| b.action == act)
            .map(|(b, _)| b.enabled)
    };
    assert_eq!(find_uia(&open_empty_uia, Action::NotePaste), Some(true));
    assert_eq!(find_uia(&open_empty_uia, Action::NoteCopy), Some(false));
    assert_eq!(find_uia(&open_empty_uia, Action::NoteClear), Some(false));
    assert_eq!(find_uia(&open_empty_uia, Action::HideTen), Some(true));

    // Populate note -> NoteCopy & NoteClear become enabled in UIA.
    ui.model.dispatch(
        &clock,
        Event::NoteEdit(NoteEdit::Paste("Verify UIA state".into())),
    );
    host.sync_from_controller(&ui, "09:41", true, sim_ms + 32.0, 144);
    let open_filled_uia = host.uia_buttons();
    assert_eq!(find_uia(&open_filled_uia, Action::NoteCopy), Some(true));
    assert_eq!(find_uia(&open_filled_uia, Action::NoteClear), Some(true));

    // Close context drawer via Escape helper -> drawer actions retire.
    assert!(host.close_context_menu());
    host.sync_from_controller(&ui, "09:41", true, sim_ms + 48.0, 144);
    assert!(
        !host
            .uia_buttons()
            .iter()
            .any(|(b, _)| matches!(b.action, Action::NotePaste | Action::HideTen))
    );

    // Shelf UIA IsEnabled true/false checks across empty, partial, and full states.
    ui.model.dispatch(&clock, Event::SelectCard(Card::Shelf));
    host.sync_from_controller(&ui, "09:41", true, sim_ms + 64.0, 144);
    let shelf_empty_uia = host.uia_buttons();
    assert_eq!(find_uia(&shelf_empty_uia, Action::ShelfPaste), Some(true));
    assert_eq!(find_uia(&shelf_empty_uia, Action::ShelfClear), Some(false));

    ui.model.dispatch(&clock, Event::ShelfDrop(shelf_items));
    host.sync_from_controller(&ui, "09:41", true, sim_ms + 80.0, 144);
    let shelf_some_uia = host.uia_buttons();
    assert_eq!(find_uia(&shelf_some_uia, Action::ShelfPaste), Some(true));
    assert_eq!(find_uia(&shelf_some_uia, Action::ShelfClear), Some(true));

    let extra: Vec<ShelfItem> = (2..SHELF_CAP)
        .map(|i| ShelfItem {
            name: format!("extra_{i}.txt"),
            path: format!("C:\\Test\\extra_{i}.txt"),
            size_bytes: 1024,
            is_dir: false,
        })
        .collect();
    ui.model.dispatch(&clock, Event::ShelfDrop(extra));
    host.sync_from_controller(&ui, "09:41", true, sim_ms + 96.0, 144);
    let shelf_full_uia = host.uia_buttons();
    assert_eq!(find_uia(&shelf_full_uia, Action::ShelfPaste), Some(false));
    assert_eq!(find_uia(&shelf_full_uia, Action::ShelfClear), Some(true));

    // FocusActionPrimary must precede FocusActionSecondary in UIA and Tab order
    // across running Focus expanded card and Completion::Alert.
    let mut focus_ui = Controller::new();
    focus_ui.configure(true, false);
    focus_ui
        .model
        .dispatch(&clock, Event::Timer(TimerAction::Start));
    focus_ui
        .model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    let mut focus_host = LiquidHost::new(144);
    focus_host.sync_from_controller(&focus_ui, "09:41", true, 0.0, 144);
    let focus_uia = focus_host.uia_buttons();
    let p_idx = focus_uia
        .iter()
        .position(|(b, _)| b.action == Action::Timer(TimerAction::Pause))
        .expect("Pause action in UIA");
    let c_idx = focus_uia
        .iter()
        .position(|(b, _)| b.action == Action::Timer(TimerAction::Cancel))
        .expect("Cancel action in UIA");
    assert!(
        p_idx < c_idx,
        "FocusActionPrimary (Pause) must precede FocusActionSecondary (Cancel) in UIA ({p_idx} vs {c_idx})"
    );
    assert_eq!(
        focus_host.tab_elements(None, false),
        Some(ElementId::FocusActionPrimary)
    );
    assert_eq!(
        focus_host.tab_elements(Some(ElementId::FocusActionPrimary), false),
        Some(ElementId::FocusActionSecondary)
    );

    let mut comp_ui = Controller::new();
    comp_ui.configure(true, false);
    comp_ui
        .model
        .dispatch(&clock, Event::Timer(TimerAction::StartFive));
    let mut comp_clock = FakeClock::default();
    comp_clock.advance(Duration::from_secs(300));
    let cid = comp_ui
        .model
        .dispatch(&comp_clock, Event::Tick)
        .expect("completion id");
    let mut comp_host = LiquidHost::new(144);
    comp_host.sync_from_controller(&comp_ui, "09:41", true, 0.0, 144);
    let comp_uia = comp_host.uia_buttons();
    let done_idx = comp_uia
        .iter()
        .position(|(b, _)| b.action == Action::Timer(TimerAction::Done(cid)))
        .expect("Done action in UIA");
    let ext_idx = comp_uia
        .iter()
        .position(|(b, _)| b.action == Action::Timer(TimerAction::Extend(cid)))
        .expect("Extend action in UIA");
    assert!(
        done_idx < ext_idx,
        "FocusActionPrimary (Done) must precede FocusActionSecondary (+5 min) in UIA ({done_idx} vs {ext_idx})"
    );
}

#[test]
fn honest_non_fake_sliders_and_controls_contract() {
    let skin = Skin::default();
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let (audio, _) = default_details();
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
    ui.model.dispatch(
        &clock,
        Event::TimelineChanged(Some(MediaTimeline {
            position_ms: 48_000,
            duration_ms: 210_000,
            seekable: true,
        })),
    );
    ui.model.dispatch(
        &clock,
        Event::AudioChanged {
            status: audio,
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
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));

    let mut host = LiquidHost::new(144);
    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);
    let snap = host.snapshot.as_ref().unwrap();
    let canvas = host.canvas.unwrap();
    let progress = snap
        .elements
        .iter()
        .find(|a| a.element.id == ElementId::MediaProgress)
        .expect("MediaProgress present");
    assert_eq!(progress.element.action, None);
    assert!(!progress.element.enabled);
    assert!(matches!(
        progress.element.kind,
        ElementKind::Slider { thumb: false, .. }
    ));
    let p_rect = progress
        .bounds
        .to_px_rect(canvas.origin_dip[0], canvas.origin_dip[1], canvas.dpi);
    assert_eq!(
        host.hit_test(
            (p_rect.left + p_rect.right) / 2,
            (p_rect.top + p_rect.bottom) / 2
        ),
        LiquidHit::Body(BubbleAssignment::Primary),
        "unbacked MediaProgress must not produce Control hit / IDC_HAND"
    );
    assert!(
        !host
            .uia_buttons()
            .iter()
            .any(|(b, _)| b.action == Action::Seek)
    );

    // Switch to Card::Controls and verify unbacked meters vs real OpenMixer/OpenBluetooth.
    ui.model.dispatch(&clock, Event::SelectCard(Card::Controls));
    host.sync_from_controller(&ui, "09:41", true, 16.0, 144);
    let ctrl_snap = host.snapshot.as_ref().unwrap();
    let ctrl_canvas = host.canvas.unwrap();

    let find_el = |id: ElementId| {
        ctrl_snap
            .elements
            .iter()
            .find(|a| a.element.id == id)
            .unwrap_or_else(|| panic!("missing {id:?}"))
    };
    let mute = find_el(ElementId::ControlMute);
    let vol = find_el(ElementId::ControlVolume);
    let bright_icon = find_el(ElementId::ControlBrightnessIcon);
    let bright = find_el(ElementId::ControlBrightness);
    let dev0 = find_el(ElementId::ControlDevice(0));
    let mixer = find_el(ElementId::ControlMixer);
    let bt = find_el(ElementId::ControlBluetooth);

    for unbacked in [mute, vol, bright, dev0] {
        assert_eq!(
            unbacked.element.action, None,
            "{:?} must emit action: None",
            unbacked.element.id
        );
        assert!(
            !unbacked.element.enabled,
            "{:?} must emit enabled: false",
            unbacked.element.id
        );
        let r = unbacked.bounds.to_px_rect(
            ctrl_canvas.origin_dip[0],
            ctrl_canvas.origin_dip[1],
            ctrl_canvas.dpi,
        );
        assert_eq!(
            host.hit_test((r.left + r.right) / 2, (r.top + r.bottom) / 2),
            LiquidHit::Body(BubbleAssignment::Primary),
            "unbacked {:?} must hit-test as Body, not Control",
            unbacked.element.id
        );
    }
    assert!(matches!(
        vol.element.kind,
        ElementKind::Slider { thumb: false, .. }
    ));
    assert!(matches!(
        bright.element.kind,
        ElementKind::Slider { thumb: false, .. }
    ));
    assert!(
        (vol.bounds.x - bright.bounds.x).abs() < 0.5,
        "Volume ({}) and Brightness ({}) sliders must align horizontally",
        vol.bounds.x,
        bright.bounds.x
    );
    assert!(
        (mute.bounds.x - bright_icon.bounds.x).abs() < 0.5,
        "Mute ({}) and BrightnessIcon ({}) must align in icon column",
        mute.bounds.x,
        bright_icon.bounds.x
    );

    for (real, expected_act) in [(mixer, Action::OpenMixer), (bt, Action::OpenBluetooth)] {
        assert_eq!(real.element.action, Some(expected_act));
        assert!(real.element.enabled);
        let r = real.bounds.to_px_rect(
            ctrl_canvas.origin_dip[0],
            ctrl_canvas.origin_dip[1],
            ctrl_canvas.dpi,
        );
        assert_eq!(
            host.hit_test((r.left + r.right) / 2, (r.top + r.bottom) / 2),
            LiquidHit::Control(real.element.id, Some(expected_act))
        );
        assert!(
            host.uia_buttons()
                .iter()
                .any(|(b, _)| b.action == expected_act && b.enabled)
        );
    }
    let _ = skin;
}

#[test]
fn sync_pointer_only_host_clear_and_skin_delay_wiring() {
    let skin = Skin::default();
    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let (audio, _) = default_details();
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
    ui.model.dispatch(
        &clock,
        Event::AudioChanged {
            status: audio,
            notify: false,
        },
    );
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));

    let mut host = LiquidHost::new(144);
    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);
    let scene = host.scene.as_ref().unwrap().clone();
    let mut physics = PhysicsEngine::new();
    physics.sync(&scene, PointerState::default(), &skin, true, 0.0);
    let mut snap = physics.snapshot();
    let cap_before = snap.elements.capacity();
    let ptr_before = snap.elements.as_ptr();
    let len_before = snap.elements.len();

    let play_el = scene
        .elements
        .iter()
        .find(|e| e.id == ElementId::MediaPlayback)
        .unwrap();
    let hover_ptr = PointerState {
        inside_canvas: true,
        scene_pos: [play_el.bounds.cx(), play_el.bounds.cy()],
        proximity: 0.85,
        hover_zone: HoverZone::Primary,
        hot: Some(ElementId::MediaPlayback),
        pressed: Some(ElementId::MediaPlayback),
        focused: Some(ElementId::MediaPlayback),
    };
    physics.sync_pointer_only(hover_ptr, &skin, false, 16.0);
    for step in 2..=12 {
        physics.step(f64::from(step) * 16.0, &skin, false);
        physics.snapshot_into(&mut snap);
        assert_eq!(snap.elements.capacity(), cap_before);
        assert_eq!(snap.elements.as_ptr(), ptr_before);
        assert_eq!(snap.elements.len(), len_before);
    }
    assert!(snap.hover_ack > 0.85);
    assert!(snap.proximity_glow > 0.0);
    let pressed_track = snap
        .elements
        .iter()
        .find(|a| a.element.id == ElementId::MediaPlayback)
        .unwrap();
    assert!(pressed_track.press_compression > 0.8);

    // LiquidHost pointer hover + press + clear() hysteresis/cache purge.
    let canvas = host.canvas.unwrap();
    let px = dip_to_px(play_el.bounds.cx() - canvas.origin_dip[0], canvas.dpi).round() as i32;
    let py = dip_to_px(play_el.bounds.cy() - canvas.origin_dip[1], canvas.dpi).round() as i32;
    assert!(host.update_pointer(px, py, true, &skin));
    assert_eq!(host.pointer.hot, Some(ElementId::MediaPlayback));
    assert!(host.press(px, py).is_some());
    host.context_open = true;
    assert!(!host.hysteresis.last_title.is_empty());
    assert!(host.hysteresis.title_width_dip > 0.0);

    host.clear();
    assert!(host.scene.is_none());
    assert!(host.snapshot.is_none());
    assert!(host.shape.is_none());
    assert!(host.canvas.is_none());
    assert!(!host.context_open);
    assert!(!host.is_visible());
    assert!(!host.is_animating());
    assert_eq!(host.pointer.hot, None);
    assert_eq!(host.pointer.pressed, None);
    assert_eq!(host.pointer.focused, None);
    assert!(!host.pointer.inside_canvas);
    assert_eq!(host.pointer.hover_zone, HoverZone::None);
    assert!(host.hysteresis.last_title.is_empty());
    assert_eq!(host.hysteresis.title_width_dip, 0.0);
    assert!(host.hysteresis.last_artist.is_empty());
    assert_eq!(host.hysteresis.artist_width_dip, 0.0);

    // Verify TOML skin hover_delay & collapse_delay drive interaction timers.
    let custom_toml = format!(
        "{}\n[interaction]\nhover_delay = 120\ncollapse_delay = 180\n",
        Preset::Obsidian.source()
    );
    let custom_skin = Skin::parse(&custom_toml).unwrap();
    assert_eq!(custom_skin.interaction.hover_delay, 120);
    assert_eq!(custom_skin.interaction.collapse_delay, 180);

    let mut delay_clock = FakeClock::default();
    let mut delay_ui = Controller::new();
    delay_ui.configure(true, false);
    delay_ui.appearance.skin = custom_skin;
    delay_ui.refresh("09:41");

    delay_ui
        .model
        .dispatch(&delay_clock, Event::Pointer(Pointer::Enter));
    assert_eq!(
        delay_ui.model.next_deadline(),
        Some(Duration::from_millis(120))
    );
    delay_clock.advance(Duration::from_millis(119));
    delay_ui.model.dispatch(&delay_clock, Event::Tick);
    assert!(!matches!(delay_ui.model.view(), View::Expanded { .. }));
    delay_clock.advance(Duration::from_millis(1));
    delay_ui.model.dispatch(&delay_clock, Event::Tick);
    assert!(matches!(delay_ui.model.view(), View::Expanded { .. }));

    delay_ui
        .model
        .dispatch(&delay_clock, Event::Pointer(Pointer::Leave));
    assert_eq!(
        delay_ui.model.next_deadline(),
        Some(Duration::from_millis(300))
    );
    delay_clock.advance(Duration::from_millis(179));
    delay_ui.model.dispatch(&delay_clock, Event::Tick);
    assert!(matches!(delay_ui.model.view(), View::Expanded { .. }));
    delay_clock.advance(Duration::from_millis(1));
    delay_ui.model.dispatch(&delay_clock, Event::Tick);
    assert_eq!(delay_ui.model.view(), View::Idle);
}

#[test]
fn high_dpi_175_200_monochrome_light_and_micro_state_exports() {
    let obsidian = Skin::default();
    let mono = Skin::parse(Preset::Monochrome.source()).unwrap();
    let mono_theme = LiquidTheme::resolve(&mono, true);
    let light_theme = LiquidTheme::resolve(&obsidian, true);
    assert!(mono_theme.opaque_fallback);
    assert_eq!(mono_theme.opacity, 1.0);

    let cover = sample_cover();
    let media = sample_media("Night Signal", Some("Nova Vale"));
    let (audio, shelf_items) = default_details();
    let clock = FakeClock::default();

    let make_state_controller = || {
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

    // 1. High-DPI 175% (168) and 200% (192) previews + UIA/Tab verification.
    for (dpi, name) in [(168, "preview-175"), (192, "preview-200")] {
        let mut ui = make_state_controller();
        ui.model
            .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
        let mut host = LiquidHost::new(dpi);
        host.sync_from_controller(&ui, "09:41", true, 0.0, dpi);
        let snap = host.snapshot.as_ref().unwrap();
        let (shape, canvas, pixels) = render_snapshot(
            snap,
            host.pointer,
            &light_theme,
            &obsidian,
            WallpaperBackdrop::Transparent,
            dpi,
        );
        assert_no_text_clipping(snap, &shape, name);
        assert_premultiplied_and_clear_corners(
            &pixels,
            canvas,
            &shape,
            WallpaperBackdrop::Transparent,
            name,
        );
        assert!(!host.uia_buttons().is_empty());
        write_preview(name, canvas, &pixels);
    }

    // Helper generating all 8 core states for Monochrome opaque & Light Desktop overviews.
    let render_eight_states =
        |prefix: &str, skin_ref: &Skin, theme_ref: &LiquidTheme, backdrop: WallpaperBackdrop| {
            let export_one = |suffix: &str, ui: &mut Controller| {
                ui.appearance.skin = skin_ref.clone();
                let mut host = LiquidHost::new(144);
                host.sync_from_controller(ui, "09:41", true, 0.0, 144);
                let snap = host.snapshot.as_ref().unwrap();
                let tag = format!("{prefix}-{suffix}");
                assert_unique_snapshot_ids(&snap.elements, &tag);
                let (shape, canvas, pixels) =
                    render_snapshot(snap, host.pointer, theme_ref, skin_ref, backdrop, 144);
                assert_no_text_clipping(snap, &shape, &tag);
                assert_premultiplied_and_clear_corners(&pixels, canvas, &shape, backdrop, &tag);
                write_preview(&tag, canvas, &pixels);
            };

            let mut dormant = Controller::new();
            dormant.configure(true, false);
            export_one("1-dormant", &mut dormant);

            let mut compact = make_state_controller();
            export_one("2-compact-music", &mut compact);

            let mut expanded = make_state_controller();
            expanded
                .model
                .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
            export_one("3-expanded-music", &mut expanded);

            let mut split = make_state_controller();
            split
                .model
                .dispatch(&clock, Event::Timer(TimerAction::Start));
            export_one("4-split-music-focus", &mut split);

            let mut controls = make_state_controller();
            controls
                .model
                .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
            controls
                .model
                .dispatch(&clock, Event::SelectCard(Card::Controls));
            export_one("5-controls", &mut controls);

            let mut shelf = make_state_controller();
            shelf
                .model
                .dispatch(&clock, Event::ShelfDrop(shelf_items.clone()));
            export_one("6-shelf", &mut shelf);

            let mut notes = make_state_controller();
            notes
                .model
                .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
            notes.model.dispatch(&clock, Event::SelectCard(Card::Note));
            notes.model.dispatch(&clock, Event::NoteFocus(true));
            notes.model.dispatch(
                &clock,
                Event::NoteEdit(NoteEdit::Paste(
                    "Ship Liquid Glass refraction pass.\nVerify high-DPI contact sheet.".into(),
                )),
            );
            export_one("7-notes", &mut notes);

            let mut complete = Controller::new();
            complete.configure(true, false);
            complete
                .model
                .dispatch(&clock, Event::Timer(TimerAction::StartFive));
            let mut c_clock = FakeClock::default();
            c_clock.advance(Duration::from_secs(300));
            let _ = complete.model.dispatch(&c_clock, Event::Tick);
            export_one("8-completion", &mut complete);
        };

    render_eight_states("mono", &mono, &mono_theme, WallpaperBackdrop::Transparent);
    render_eight_states(
        "light",
        &obsidian,
        &light_theme,
        WallpaperBackdrop::LightDesktop,
    );

    // Micro-states: open context drawer, shelf drag-receptive, hover+focus ring, volume HUD.
    let mut ctx_ui = make_state_controller();
    ctx_ui
        .model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    ctx_ui.model.dispatch(&clock, Event::SelectCard(Card::Note));
    ctx_ui.model.dispatch(
        &clock,
        Event::NoteEdit(NoteEdit::Paste("Context drawer actions".into())),
    );
    let mut ctx_host = LiquidHost::new(144);
    ctx_host.sync_from_controller(&ctx_ui, "09:41", true, 0.0, 144);
    ctx_host.context_open = true;
    ctx_host.sync_from_controller(&ctx_ui, "09:41", true, 0.0, 144);
    let ctx_snap = ctx_host.snapshot.as_ref().unwrap();
    assert!(
        ctx_snap
            .elements
            .iter()
            .any(|e| e.element.id == ElementId::ContextHide),
        "open context drawer must expose ContextHide + note clipboard controls"
    );
    let (ctx_shape, ctx_canvas, ctx_px) = render_snapshot(
        ctx_snap,
        ctx_host.pointer,
        &light_theme,
        &obsidian,
        WallpaperBackdrop::Transparent,
        144,
    );
    assert_no_text_clipping(ctx_snap, &ctx_shape, "micro-context-drawer");
    assert_premultiplied_and_clear_corners(
        &ctx_px,
        ctx_canvas,
        &ctx_shape,
        WallpaperBackdrop::Transparent,
        "micro-context-drawer",
    );
    write_preview("micro-context-drawer", ctx_canvas, &ctx_px);

    let mut drop_ui = make_state_controller();
    drop_ui.model.dispatch(&clock, Event::ShelfDrag(true));
    let mut drop_host = LiquidHost::new(144);
    drop_host.sync_from_controller(&drop_ui, "09:41", true, 0.0, 144);
    let drop_snap = drop_host.snapshot.as_ref().unwrap();
    let (drop_shape, drop_canvas, drop_px) = render_snapshot(
        drop_snap,
        drop_host.pointer,
        &light_theme,
        &obsidian,
        WallpaperBackdrop::Transparent,
        144,
    );
    assert_no_text_clipping(drop_snap, &drop_shape, "micro-shelf-drop");
    assert_premultiplied_and_clear_corners(
        &drop_px,
        drop_canvas,
        &drop_shape,
        WallpaperBackdrop::Transparent,
        "micro-shelf-drop",
    );
    write_preview("micro-shelf-drop", drop_canvas, &drop_px);

    let mut hover_ui = make_state_controller();
    hover_ui
        .model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));
    let mut hover_host = LiquidHost::new(144);
    hover_host.sync_from_controller(&hover_ui, "09:41", true, 0.0, 144);
    let hover_canvas = hover_host.canvas.unwrap();
    let play_bounds = hover_host
        .snapshot
        .as_ref()
        .unwrap()
        .elements
        .iter()
        .find(|a| a.element.id == ElementId::MediaPlayback)
        .unwrap()
        .bounds;
    let hx = dip_to_px(
        play_bounds.cx() - hover_canvas.origin_dip[0],
        hover_canvas.dpi,
    )
    .round() as i32;
    let hy = dip_to_px(
        play_bounds.cy() - hover_canvas.origin_dip[1],
        hover_canvas.dpi,
    )
    .round() as i32;
    hover_host.update_pointer(hx, hy, true, &obsidian);
    hover_host.set_focused(Some(ElementId::FocusActionPrimary));
    hover_host.sync_pointer(&obsidian, true, 16.0);
    let hover_snap = hover_host.snapshot.as_ref().unwrap();
    let (hover_shape, hover_c, hover_px) = render_snapshot(
        hover_snap,
        hover_host.pointer,
        &light_theme,
        &obsidian,
        WallpaperBackdrop::Transparent,
        144,
    );
    assert_no_text_clipping(hover_snap, &hover_shape, "micro-hover-focus");
    assert_premultiplied_and_clear_corners(
        &hover_px,
        hover_c,
        &hover_shape,
        WallpaperBackdrop::Transparent,
        "micro-hover-focus",
    );
    write_preview("micro-hover-focus", hover_c, &hover_px);

    let mut hud_ui = Controller::new();
    hud_ui.configure(true, false);
    hud_ui.model.dispatch(
        &clock,
        Event::AudioChanged {
            status: AudioStatus {
                available: true,
                volume: 62,
                muted: false,
                devices: Vec::new(),
            },
            notify: true,
        },
    );
    let mut hud_host = LiquidHost::new(144);
    hud_host.sync_from_controller(&hud_ui, "09:41", true, 0.0, 144);
    let hud_snap = hud_host.snapshot.as_ref().unwrap();
    let (hud_shape, hud_canvas, hud_px) = render_snapshot(
        hud_snap,
        hud_host.pointer,
        &light_theme,
        &obsidian,
        WallpaperBackdrop::Transparent,
        144,
    );
    assert_no_text_clipping(hud_snap, &hud_shape, "micro-hud-volume");
    assert_premultiplied_and_clear_corners(
        &hud_px,
        hud_canvas,
        &hud_shape,
        WallpaperBackdrop::Transparent,
        "micro-hud-volume",
    );
    write_preview("micro-hud-volume", hud_canvas, &hud_px);
}

#[cfg(feature = "assistant")]
#[test]
fn assistant_card_renders_privacy_controls_and_approval_banner_without_clipping() {
    use super::super::panel::Panel;
    let clock = FakeClock::default();
    let obsidian = Skin::default();
    let theme = LiquidTheme::resolve(&obsidian, true);

    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.model.dispatch(&clock, Event::Show);
    ui.model
        .dispatch(&clock, Event::Pointer(Pointer::BodyClick));

    // Activity drawer exposes ContextAssistant when `--features assistant` is built.
    let mut host = LiquidHost::new(144);
    host.context_open = true;
    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);
    let act_snap = host.snapshot.as_ref().unwrap();
    assert!(
        act_snap
            .elements
            .iter()
            .any(|e| e.element.id == ElementId::ContextAssistant
                && e.element.action == Some(Action::Card(Card::Assistant))),
        "context drawer must expose Assistant navigation pill"
    );

    // Switch to Card::Assistant with live mic privacy dot, typed prompt, and Policy approval banner.
    host.context_open = false;
    ui.model
        .dispatch(&clock, Event::SelectCard(Card::Assistant));
    ui.model.dispatch(
        &clock,
        Event::PrivacyChanged(PrivacyStatus {
            camera: false,
            mic: true,
        }),
    );
    ui.assistant_view = crate::assistant::AssistantView {
        status: "Approve action?".into(),
        prompt: "Click Continue button".into(),
        caret: 21,
        editing_prompt: true,
        answer: String::new(),
        include_screen: true,
        mic_active: true,
        busy: false,
        approval_summary: Some("Click Continue".into()),
        target_coords: Some((640, 360)),
    };
    ui.enter_keyboard_liquid(&clock);
    assert!(ui.editing());
    ui.refresh("09:41");
    let panel = ui.panel.as_ref().expect("--cards assistant panel");
    assert_eq!(panel.active_card, Card::Assistant);
    assert!(
        panel
            .buttons
            .iter()
            .any(|b| b.action == Action::AssistantApprove && b.enabled)
            && panel
                .buttons
                .iter()
                .any(|b| b.action == Action::AssistantDeny && b.enabled)
    );

    host.sync_from_controller(&ui, "09:41", true, 0.0, 144);
    let snap = host.snapshot.as_ref().unwrap();
    assert!(
        snap.elements
            .iter()
            .any(|e| e.element.id == ElementId::PrivacyDot(1)),
        "active mic must publish PrivacyDot(1)"
    );
    assert!(
        snap.elements
            .iter()
            .any(|e| e.element.id == ElementId::AssistantApprove && e.element.enabled)
            && snap
                .elements
                .iter()
                .any(|e| e.element.id == ElementId::AssistantDeny && e.element.enabled),
        "approval banner must expose Approve and Deny buttons"
    );

    let uia = host.uia_buttons();
    for (btn, rect) in &uia {
        if matches!(
            btn.action,
            Action::AssistantMic
                | Action::AssistantToggleScreen
                | Action::AssistantSend
                | Action::AssistantApprove
                | Action::AssistantDeny
        ) {
            let cx = (rect.left + rect.right) / 2;
            let cy = (rect.top + rect.bottom) / 2;
            assert!(
                matches!(host.hit_test(cx, cy), LiquidHit::Control(_, Some(a)) if a == btn.action),
                "assistant button {:?} center ({cx},{cy}) must hit-test inside glass",
                btn.action
            );
        }
    }

    let (shape, canvas, px) = render_snapshot(
        snap,
        host.pointer,
        &theme,
        &obsidian,
        WallpaperBackdrop::Transparent,
        144,
    );
    assert_no_text_clipping(snap, &shape, "assistant-card-approval");
    assert_premultiplied_and_clear_corners(
        &px,
        canvas,
        &shape,
        WallpaperBackdrop::Transparent,
        "assistant-card-approval",
    );

    // Ensure Panel::assistant_panel also compiles cleanly with live text answer state.
    let mut ans_view = ui.assistant_view.clone();
    ans_view.approval_summary = None;
    ans_view.answer = "Notepad window active at (120, 80).".into();
    let ans_panel = Panel::assistant_panel(&ui.model.details(), &ans_view, None);
    assert!(ans_panel.size.height > 150);
}
