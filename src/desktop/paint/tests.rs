use std::time::Duration;

use super::super::{media::EDGE, panel::Artwork};
use super::*;
use crate::skin::Preset;
use inv_island::{Completion, CompletionId, Countdown, Media, Playback, View};

// Synthetic artwork keeps both the test and the optional preview independent
// of personal media, desktop contents and Windows session availability.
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

fn pixels(view: Geometry, panel: &Panel, feedback: Feedback, skin: &Skin) -> Vec<u32> {
    let mut data = Vec::new();
    render(view, panel, feedback, skin, |_, size, buf| {
        assert_eq!(buf.len(), (size.cx * size.cy) as usize);
        data.extend_from_slice(buf);
        Ok(())
    })
    .unwrap();
    data
}

fn pixels_layers(
    view: Geometry,
    panel: &Panel,
    outgoing: Option<&Panel>,
    feedback: Feedback,
    skin: &Skin,
) -> Vec<u32> {
    let mut data = Vec::new();
    render_layers(view, panel, outgoing, feedback, skin, |_, size, buf| {
        assert_eq!(buf.len(), (size.cx * size.cy) as usize);
        data.extend_from_slice(buf);
        Ok(())
    })
    .unwrap();
    data
}

fn preview(name: &str, width: usize, height: usize, data: &[u32]) {
    if let Some(dir) = std::env::var_os("INV_UI_PREVIEW") {
        let file = format!("{name}-{width}-{height}.bgra");
        let bytes: Vec<_> = data.iter().flat_map(|p| p.to_le_bytes()).collect();
        std::fs::write(std::path::Path::new(&dir).join(file), bytes).unwrap();
    }
}

#[test]
fn workspace_motion_story() {
    use inv_island::{Card, Event, FakeClock, Island, NoteEdit, Pointer, ShelfItem};
    let skin = Skin::parse(Preset::Obsidian.source()).unwrap();
    let cover = sample_cover();
    let mut clock = FakeClock::default();
    let mut island = Island::default();
    let panel = |model: &Island| {
        Panel::workspace(
            model.view(),
            &model.details(),
            model.pinned(),
            Some(cover.clone()),
            "09:41",
            false,
            None,
        )
        .unwrap()
    };
    let mut current = panel(&island);
    let mut geometry = Geometry::new(120, current.size);
    let mut previous = None;
    let message = "Send the cover study tomorrow.";
    let export = std::env::var_os("INV_CARDS_MOTION");
    for i in 0..265 {
        if i > 0 {
            clock.advance(Duration::from_millis(40));
        }
        let now = Duration::from_millis(i * 40);
        let event = match i {
            16 => {
                island.dispatch(
                    &clock,
                    Event::MediaChanged(Some(Media {
                        title: "Night Signal".into(),
                        artist: Some("Nova Vale".into()),
                        playback: Playback::Playing,
                        supported: vec![Transport::Pause],
                    })),
                );
                Event::MediaPulse
            }
            98 => Event::ShelfDrag(true),
            125 => Event::ShelfDrop(vec![ShelfItem {
                name: "Cover study.png".into(),
                path: r"C:\Test\Cover study.png".into(),
                size_bytes: 560312,
                is_dir: false,
            }]),
            160 => Event::SelectCard(Card::Note),
            168 => Event::NoteFocus(true),
            170..=210 if ((i - 170) as usize) < message.len() => Event::NoteEdit(NoteEdit::Insert(
                message.as_bytes()[(i - 170) as usize] as char,
            )),
            226 => Event::Pointer(Pointer::OutsideClick),
            249 => Event::MediaChanged(None),
            _ => Event::Tick,
        };
        island.dispatch(&clock, event);
        let mut next = panel(&island);
        if island.details().media_pulse {
            next.pulse((i * 40 / 64) as u8);
        }
        if next.size != current.size {
            geometry.animate_to(next.size, now, skin.motion(false));
            previous = Some(current);
        }
        current = next;
        geometry.advance(now);
        if !geometry.animating() {
            previous = None;
        }
        assert!(geometry.size.width <= 372 && geometry.size.height <= 200);
        if let Some(path) = &export {
            let data = pixels_layers(
                geometry,
                &current,
                previous.as_ref(),
                Feedback::default(),
                &skin,
            );
            let width = geometry.px(geometry.size.width);
            let height = geometry.px(geometry.size.height);
            let bytes: Vec<_> = data.iter().flat_map(|p| p.to_le_bytes()).collect();
            let file = format!("frame-{i:03}-{width}-{height}.bgra");
            std::fs::write(std::path::Path::new(path).join(file), bytes).unwrap();
        }
    }
    assert!(!geometry.animating());
    assert_eq!(current.buttons.len(), 2);
    assert!(island.next_deadline().is_none());
}

#[test]
fn workspace_previews_fit_all_scales_and_keep_clickable_controls_separate() {
    use super::super::geometry::Hit;
    use inv_island::{Card, Event, FakeClock, Island, NoteEdit, ShelfItem};
    let clock = FakeClock::default();
    for preset in Preset::ALL {
        let skin = Skin::parse(preset.source()).unwrap();
        let snap = |island: &Island, scene: &str| {
            let panel = Panel::workspace(
                island.view(),
                &island.details(),
                island.pinned(),
                Some(sample_cover()),
                "09:41",
                false,
                None,
            )
            .unwrap();
            assert!(panel.size.height <= 200 && panel.size.width <= 372);
            for dpi in [96, 120, 144] {
                let geo = Geometry::new(dpi, panel.size);
                let data = pixels(geo, &panel, Feedback::default(), &skin);
                let w = geo.px(panel.size.width) as usize;
                let h = geo.px(panel.size.height) as usize;
                assert_eq!(data[0], 0);
                for (i, b) in panel.buttons.iter().enumerate() {
                    let r = geo.rect(b.bounds);
                    assert!(
                        r.left >= 0 && r.top >= 0 && r.right <= w as i32 && r.bottom <= h as i32
                    );
                    if b.enabled {
                        assert_eq!(
                            geo.hit(
                                &panel,
                                POINT {
                                    x: (r.left + r.right) / 2,
                                    y: (r.top + r.bottom) / 2
                                }
                            ),
                            Hit::Control(b.action)
                        );
                    }
                    for other in &panel.buttons[..i] {
                        let q = geo.rect(other.bounds);
                        assert!(
                            r.right <= q.left
                                || r.left >= q.right
                                || r.bottom <= q.top
                                || r.top >= q.bottom,
                            "{scene}"
                        );
                    }
                }
                preview(
                    &format!("workspace-{}-{dpi}-{scene}", skin.name),
                    w,
                    h,
                    &data,
                );
            }
        };
        let mut island = Island::default();
        island.dispatch(&clock, Event::ShelfDrag(true));
        snap(&island, "drop");
        island.dispatch(&clock, Event::ShelfDrag(false));
        island.dispatch(&clock, Event::Pointer(inv_island::Pointer::BodyClick));
        island.dispatch(&clock, Event::SelectCard(Card::Shelf));
        snap(&island, "empty");
        let files = [
            "Color study.png",
            "Release plan.md",
            "Sunset.jpg",
            "Session.wav",
            "Poster.pdf",
            "Cover art.svg",
            "Ideas.txt",
            "Timeline.csv",
        ];
        for (i, name) in files.into_iter().enumerate() {
            island.dispatch(
                &clock,
                Event::ShelfDrop(vec![ShelfItem {
                    name: name.into(),
                    path: format!("C:\\Test\\{name}"),
                    size_bytes: 152400,
                    is_dir: false,
                }]),
            );
            if i == 0 {
                snap(&island, "one");
            }
            if i == 3 {
                snap(&island, "shelf");
            }
        }
        snap(&island, "full");
        island.dispatch(&clock, Event::SelectCard(Card::Note));
        island.dispatch(&clock, Event::NoteFocus(true));
        island.dispatch(
            &clock,
            Event::NoteEdit(NoteEdit::Paste(
                "Try the warm palette for the cover.\nCheck text at 125% before export.".into(),
            )),
        );
        snap(&island, "notes");
        island.dispatch(&clock, Event::Pointer(inv_island::Pointer::OutsideClick));
        snap(&island, "compact");
        island.dispatch(
            &clock,
            Event::MediaChanged(Some(Media {
                title: "Night Signal".into(),
                artist: Some("Nova Vale".into()),
                playback: Playback::Playing,
                supported: vec![Transport::Pause],
            })),
        );
        island.dispatch(&clock, Event::MediaPulse);
        snap(&island, "playing");
    }
}

#[test]
fn pinned_card_controls_fit_both_skins_and_match_their_hit_bounds() {
    use super::super::geometry::Hit;
    use inv_island::Card;
    let media = Media {
        title: "Night Signal".into(),
        artist: Some("Nova Vale".into()),
        playback: Playback::Playing,
        supported: vec![Transport::Previous, Transport::Pause, Transport::Next],
    };
    for preset in Preset::ALL {
        let skin = Skin::parse(preset.source()).unwrap();
        for player in [None, Some(&media)] {
            let state = View::Expanded {
                media: player,
                focus: None,
                actions: &[TimerAction::Start],
            };
            for (card, failed) in [
                (Card::Activity, false),
                (Card::Controls, false),
                (Card::Controls, true),
            ] {
                let cover = skin.show_artwork.then(sample_cover);
                let panel =
                    Panel::build_with(state, None, cover, "", Some((card, failed))).unwrap();
                assert_eq!(panel.size.width, 372);
                assert_eq!(panel.size.height, if player.is_some() { 188 } else { 120 });
                for dpi in [96, 120, 144] {
                    let view = Geometry::new(dpi, panel.size);
                    let width = view.px(panel.size.width) as usize;
                    let height = view.px(panel.size.height) as usize;
                    let data = pixels(view, &panel, Feedback::default(), &skin);
                    assert_eq!(data[0], 0);
                    assert_eq!(data[width * height - 1], 0);
                    for (index, button) in panel.buttons.iter().enumerate() {
                        let r = view.button_rect(&panel, button).unwrap();
                        let point = POINT {
                            x: (r.left + r.right) / 2,
                            y: (r.top + r.bottom) / 2,
                        };
                        assert_eq!(view.hit(&panel, point), Hit::Control(button.action));
                        assert_ne!(data[point.y as usize * width + point.x as usize], 0);
                        for other in &panel.buttons[..index] {
                            let b = view.rect(other.bounds);
                            assert!(
                                r.left >= b.right
                                    || r.right <= b.left
                                    || r.top >= b.bottom
                                    || r.bottom <= b.top
                            );
                        }
                    }
                    let name = if failed {
                        "error"
                    } else if card == Card::Activity {
                        "activity"
                    } else {
                        "controls"
                    };
                    let scene = if player.is_some() { "music" } else { "idle" };
                    preview(
                        &format!("cards-{}-{dpi}-{scene}-{name}", skin.name),
                        width,
                        height,
                        &data,
                    );
                }
            }
        }
    }
}

#[test]
fn native_panels_scale_with_clear_corners_and_luminous_glass_centres() {
    use TimerAction::*;
    use Transport::{Next, Play, Previous};
    let media = Media {
        title: "Night Signal".into(),
        artist: Some("Nova Vale".into()),
        playback: Playback::Playing,
        supported: vec![Previous, Play, Transport::Pause, Next],
    };
    let long = Media {
        title: "Late night at the edge of the world".into(),
        playback: Playback::Paused,
        ..media.clone()
    };
    let timer = Countdown {
        seconds: 814,
        total_seconds: 1500,
        paused: false,
    };
    let paused = Countdown {
        paused: true,
        ..timer
    };
    let cases = [
        ("clock", View::Idle),
        ("music", View::Music(&media)),
        ("focus", View::Focus(timer)),
        ("paused", View::Focus(paused)),
        ("together", View::MusicAndFocus(&media, timer)),
        ("long", View::MusicAndFocus(&long, paused)),
        (
            "ready",
            View::Expanded {
                media: None,
                focus: None,
                actions: &[Start],
            },
        ),
        (
            "running",
            View::Expanded {
                media: None,
                focus: Some(timer),
                actions: &[TimerAction::Pause, Cancel],
            },
        ),
        (
            "start",
            View::Expanded {
                media: Some(&media),
                focus: None,
                actions: &[Start],
            },
        ),
        (
            "player",
            View::Expanded {
                media: Some(&media),
                focus: Some(timer),
                actions: &[TimerAction::Pause, Cancel],
            },
        ),
        (
            "keyboard",
            View::Expanded {
                media: Some(&long),
                focus: Some(paused),
                actions: &[Resume, Cancel],
            },
        ),
        (
            "complete",
            View::Complete(Completion::Alert(CompletionId(1))),
        ),
        ("mark", View::Complete(Completion::Mark(CompletionId(1)))),
    ];
    for preset in Preset::ALL {
        let skin = Skin::parse(preset.source()).unwrap();
        for (name, state) in cases {
            let art = skin.show_artwork.then(|| {
                if name == "keyboard" {
                    Artwork::Placeholder
                } else {
                    sample_cover()
                }
            });
            let panel = Panel::build(state, art, "09:41").unwrap();
            for dpi in [96, 120, 144, 192] {
                let view = Geometry::new(dpi, panel.size);
                let (width, height) = (
                    view.px(panel.size.width) as usize,
                    view.px(panel.size.height) as usize,
                );
                let feedback = Feedback {
                    focus: (name == "keyboard").then_some(3),
                    ..Feedback::default()
                };
                let data = pixels(view, &panel, feedback, &skin);
                preview(&format!("{}-{dpi}-{name}", skin.name), width, height, &data);
                for i in [0, width - 1, width * (height - 1), width * height - 1] {
                    assert_eq!(data[i], 0, "{name} at {dpi} DPI corner pixel {i}");
                }
                let centre = &data[height / 2 * width..(height / 2 + 1) * width];
                let weakest = centre[2..width - 2]
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, p)| *p >> 24)
                    .map(|(i, p)| (i + 2, *p >> 24))
                    .unwrap_or((0, 0));
                assert!(
                    weakest.1 >= 220,
                    "{name} at {dpi} DPI keeps a substantial glass body: x={} alpha={} ",
                    weakest.0,
                    weakest.1
                );
                if preset == Preset::Monochrome {
                    assert!(centre[2..width - 2].iter().all(|p| p >> 24 == 255));
                    assert!(
                        data.iter()
                            .all(|p| p & 255 == (p >> 8) & 255 && p & 255 == (p >> 16) & 255)
                    );
                } else {
                    assert!(
                        centre[2..width - 2].iter().any(|p| p >> 24 < 252),
                        "{name} at {dpi} DPI lets some backdrop through the glass"
                    );
                }
                assert!(
                    data.iter()
                        .all(|p| [0, 8, 16].iter().all(|shift| (p >> shift) & 255 <= p >> 24))
                );
                assert!(
                    data.iter().any(|&p| {
                        let red = (p >> 16) & 255;
                        let green = (p >> 8) & 255;
                        let blue = p & 255;
                        p >> 24 >= 250 && red.max(green).max(blue) >= 220
                    }),
                    "{name} at {dpi} DPI keeps bright specular highlights"
                );
            }
        }
    }
}

#[test]
fn light_skins_keep_glass_depth_and_clear_corners() {
    let source = Preset::Obsidian
        .source()
        .replace("name = \"Obsidian\"", "name = \"Daylight\"")
        .replace("#090A0C", "#F4F1EA")
        .replace("#F6F7FA", "#1B1D21")
        .replace("#9BE5C9", "#0E7C66");
    let skin = Skin::parse(&source).unwrap();
    let media = Media {
        title: "Morning Light".into(),
        artist: Some("Daybreak".into()),
        playback: Playback::Playing,
        supported: vec![Transport::Previous, Transport::Pause, Transport::Next],
    };
    let timer = Countdown {
        seconds: 300,
        total_seconds: 1500,
        paused: false,
    };
    let panel = Panel::build(
        View::Expanded {
            media: Some(&media),
            focus: Some(timer),
            actions: &[TimerAction::Pause, TimerAction::Cancel],
        },
        Some(sample_cover()),
        "",
    )
    .unwrap();
    for dpi in [96, 120, 144, 192] {
        let view = Geometry::new(dpi, panel.size);
        let (width, height) = (
            view.px(panel.size.width) as usize,
            view.px(panel.size.height) as usize,
        );
        let data = pixels(view, &panel, Feedback::default(), &skin);
        preview(&format!("Daylight-{dpi}-player"), width, height, &data);
        for i in [0, width - 1, width * (height - 1), width * height - 1] {
            assert_eq!(data[i], 0, "light glass corner {i} at {dpi} DPI");
        }
        let centre = &data[height / 2 * width..(height / 2 + 1) * width];
        assert!(
            centre[2..width - 2].iter().all(|p| p >> 24 >= 240),
            "light glass stays legible at {dpi} DPI"
        );
        assert!(
            centre[2..width - 2].iter().any(|p| p >> 24 < 255),
            "light glass still lets the backdrop through at {dpi} DPI"
        );
        assert!(
            data.iter().any(|&p| {
                let top = ((p >> 16) & 255).max((p >> 8) & 255).max(p & 255);
                p >> 24 >= 250 && top >= 240
            }),
            "light glass keeps a bright specular keyline at {dpi} DPI"
        );
    }
}

#[test]
fn mouse_and_keyboard_feedback_are_distinct_and_disabled_actions_stay_dim() {
    let media = Media {
        title: "A".into(),
        artist: None,
        playback: Playback::Paused,
        supported: vec![Transport::Play],
    };
    let panel = Panel::build(
        View::Expanded {
            media: Some(&media),
            focus: None,
            actions: &[TimerAction::Start],
        },
        None,
        "",
    )
    .unwrap();
    let view = Geometry::new(120, panel.size);
    let (width, height) = (
        view.px(panel.size.width) as usize,
        view.px(panel.size.height) as usize,
    );
    let skin = Skin::default();
    let paint = |feedback| pixels(view, &panel, feedback, &skin);
    let base = paint(Feedback::default());
    preview("Obsidian-120-states-base", width, height, &base);
    let mut feedback = Feedback {
        hot: Some(panel.buttons[0].action),
        ..Feedback::default()
    };
    assert_eq!(paint(feedback), base);
    feedback.pressed = feedback.hot;
    assert_eq!(
        paint(feedback),
        base,
        "disabled controls ignore hover and press"
    );
    feedback.hot = Some(panel.buttons[1].action);
    feedback.pressed = None;
    let hot = paint(feedback);
    assert_ne!(hot, base);
    preview("Obsidian-120-states-hot", width, height, &hot);
    feedback.pressed = feedback.hot;
    let pressed = paint(feedback);
    assert_ne!(pressed, hot);
    preview("Obsidian-120-states-pressed", width, height, &pressed);
    let keyboard = paint(Feedback {
        focus: Some(1),
        ..Feedback::default()
    });
    assert_ne!(keyboard, base);
    assert_ne!(keyboard, hot);
    preview("Obsidian-120-states-focus", width, height, &keyboard);

    // The same Previous control, now supported, must be visibly brighter than
    // its disabled rendering. Compare the brightest glyph pixel in its bounds.
    let enabled_media = Media {
        supported: vec![Transport::Previous, Transport::Play, Transport::Next],
        ..media
    };
    let enabled_panel = Panel::build(
        View::Expanded {
            media: Some(&enabled_media),
            focus: None,
            actions: &[TimerAction::Start],
        },
        None,
        "",
    )
    .unwrap();
    let enabled = pixels(view, &enabled_panel, Feedback::default(), &skin);
    let brightness = |data: &[u32], bounds: Bounds| {
        let rect = view.rect(bounds);
        let mut peak = 0u32;
        for y in rect.top.max(0)..rect.bottom.min(height as i32) {
            for x in rect.left.max(0)..rect.right.min(width as i32) {
                let p = data[y as usize * width + x as usize];
                let top = ((p >> 16) & 255).max((p >> 8) & 255).max(p & 255);
                peak = peak.max(top);
            }
        }
        peak
    };
    let disabled_peak = brightness(&base, panel.buttons[0].bounds);
    let enabled_peak = brightness(&enabled, enabled_panel.buttons[0].bounds);
    assert!(
        disabled_peak + 40 < enabled_peak,
        "disabled glyph should stay dim: disabled={disabled_peak} enabled={enabled_peak}"
    );
}

#[test]
fn keyboard_and_hover_ink_do_not_expand_the_click_surface() {
    let panel = Panel::build(View::Complete(Completion::Mark(CompletionId(1))), None, "").unwrap();
    let action = panel.buttons[0].action;
    for preset in Preset::ALL {
        let mut skin = Skin::parse(preset.source()).unwrap();
        for radius in [0, 32] {
            skin.radius = radius;
            let view = Geometry::new(120, panel.size);
            let base = pixels(view, &panel, Feedback::default(), &skin);
            assert_eq!(base[0] == 0, radius != 0);
            for feedback in [
                Feedback {
                    hot: Some(action),
                    ..Default::default()
                },
                Feedback {
                    focus: Some(0),
                    ..Default::default()
                },
                Feedback {
                    hot: Some(action),
                    pressed: Some(action),
                    focus: None,
                },
            ] {
                let changed = pixels(view, &panel, feedback, &skin);
                assert_ne!(changed, base);
                assert!(base.iter().zip(changed).all(|(&a, b)| (a == 0) == (b == 0)));
            }
        }
    }
}

#[test]
fn crossfade_blends_native_layers_and_keeps_transparent_corners() {
    let skin = Skin::default();
    let media = Media {
        title: "Night Signal".into(),
        artist: Some("Nova Vale".into()),
        playback: Playback::Playing,
        supported: vec![Transport::Previous, Transport::Pause, Transport::Next],
    };
    let compact = Panel::build(View::Music(&media), Some(sample_cover()), "09:41").unwrap();
    let expanded = Panel::build(
        View::Expanded {
            media: Some(&media),
            focus: None,
            actions: &[TimerAction::Start],
        },
        Some(sample_cover()),
        "",
    )
    .unwrap();
    let duration = Duration::from_millis(180);
    for dpi in [96, 120, 144] {
        let mut view = Geometry::new(dpi, compact.size);
        view.animate_to(expanded.size, Duration::ZERO, duration);
        let start = pixels_layers(view, &expanded, Some(&compact), Feedback::default(), &skin);
        let old_only = pixels_layers(view, &compact, None, Feedback::default(), &skin);
        assert_eq!(
            start, old_only,
            "start matches the outgoing layer at {dpi} DPI"
        );

        view.advance(Duration::from_millis(90));
        assert!(view.outgoing_alpha() > 0.);
        assert!(view.incoming_alpha() > 0.);
        let title = |p: &Panel| {
            let label = p.labels.iter().find(|l| l.text == media.title).unwrap();
            let rect = view.rect(label.bounds);
            let y = view.layer_origin(p).y;
            (y + rect.top, y + rect.bottom)
        };
        assert!(title(&compact).0 >= title(&expanded).1);
        let cross = pixels_layers(view, &expanded, Some(&compact), Feedback::default(), &skin);
        let old_at_mid = pixels_layers(view, &compact, None, Feedback::default(), &skin);
        let new_at_mid = pixels_layers(view, &expanded, None, Feedback::default(), &skin);
        assert_ne!(cross, old_at_mid);
        assert_ne!(cross, new_at_mid);
        let width = view.px(view.size.width) as usize;
        let height = view.px(view.size.height) as usize;
        assert_eq!(cross.len(), width * height);
        for i in [0, width - 1, width * (height - 1), width * height - 1] {
            assert_eq!(cross[i], 0, "crossfade corner {i} at {dpi} DPI");
        }
        assert!(
            cross
                .iter()
                .all(|p| { [0, 8, 16].iter().all(|shift| (p >> shift) & 255 <= p >> 24) })
        );

        view.advance(duration);
        assert!(!view.animating());
        let end = pixels_layers(view, &expanded, Some(&compact), Feedback::default(), &skin);
        let new_only = pixels_layers(view, &expanded, None, Feedback::default(), &skin);
        assert_eq!(end, new_only, "end matches the incoming layer at {dpi} DPI");

        if std::env::var_os("INV_UI_PREVIEW").is_some() {
            let mut motion = Geometry::new(dpi, compact.size);
            motion.animate_to(expanded.size, Duration::ZERO, duration);
            for ms in (0..=180).step_by(10) {
                motion.advance(Duration::from_millis(ms));
                let data = pixels_layers(
                    motion,
                    &expanded,
                    Some(&compact),
                    Feedback::default(),
                    &skin,
                );
                preview(
                    &format!("motion-{dpi}-{ms:03}"),
                    motion.px(motion.size.width) as usize,
                    motion.px(motion.size.height) as usize,
                    &data,
                );
            }
        }
    }
}

#[test]
fn status_digits_keep_their_colon_aligned() {
    let skin = Skin::default();
    let panel = Panel::build(View::Idle, None, "11:11").unwrap();
    let wide = Panel::build(View::Idle, None, "08:58").unwrap();
    for dpi in [96, 120, 144, 192] {
        let view = Geometry::new(dpi, panel.size);
        let a = pixels(view, &panel, Feedback::default(), &skin);
        let b = pixels(view, &wide, Feedback::default(), &skin);
        let rect = view.rect(panel.labels[1].bounds);
        let mid = ((rect.left + rect.right) / 2) as usize;
        let width = view.px(panel.size.width) as usize;
        let column = |data: &[u32]| {
            data.chunks_exact(width)
                .map(|row| {
                    row[mid - 1..=mid + 1]
                        .iter()
                        .map(|px| px & 255)
                        .max()
                        .unwrap()
                })
                .collect::<Vec<_>>()
        };
        let first = column(&a);
        assert!(first.iter().any(|&v| v > 150));
        assert_eq!(first, column(&b));
    }
}

#[test]
fn cached_text_masks_match_uncached_gdi_across_views_and_motion() {
    let media = Media {
        title: "Synthetic Track 01 — Very Long Title Truncation Check".into(),
        artist: Some("Synthetic Artist 01".into()),
        playback: Playback::Playing,
        supported: vec![
            Transport::Previous,
            Transport::Play,
            Transport::Pause,
            Transport::Next,
        ],
    };
    let focus = Countdown {
        seconds: 24 * 60 + 58,
        total_seconds: 25 * 60,
        paused: false,
    };
    let compact_idle = Panel::build(View::Idle, None, "09:41").unwrap();
    let compact_media = Panel::build(
        View::MusicAndFocus(&media, focus),
        Some(sample_cover()),
        "24:58",
    )
    .unwrap();
    let expanded = Panel::build(
        View::Expanded {
            media: Some(&media),
            focus: Some(focus),
            actions: &[TimerAction::Pause, TimerAction::Cancel],
        },
        Some(sample_cover()),
        "24:58",
    )
    .unwrap();
    let expanded_start = Panel::build(
        View::Expanded {
            media: None,
            focus: None,
            actions: &[TimerAction::Start],
        },
        None,
        "25:00",
    )
    .unwrap();
    let complete = Panel::build(
        View::Complete(Completion::Alert(CompletionId(1))),
        None,
        "Focus complete",
    )
    .unwrap();

    let uncached =
        |view: Geometry, panel: &Panel, outgoing: Option<&Panel>, fb: Feedback, skin: &Skin| {
            let mut out = Vec::new();
            render_layers_uncached(view, panel, outgoing, fb, skin, |_, _, buf| {
                out.extend_from_slice(buf);
                Ok(())
            })
            .unwrap();
            out
        };

    for preset in [Preset::Obsidian, Preset::Monochrome] {
        let skin = Skin::parse(preset.source()).unwrap();
        for dpi in [96, 120, 144, 192] {
            TEXT_CACHE.with_borrow_mut(|c| c.entries.clear());
            for (p_idx, panel) in [
                &compact_idle,
                &compact_media,
                &expanded,
                &expanded_start,
                &complete,
            ]
            .into_iter()
            .enumerate()
            {
                let view = Geometry::new(dpi, panel.size);
                let fb = Feedback {
                    focus: (!panel.buttons.is_empty()).then_some(0),
                    ..Feedback::default()
                };
                let expected = uncached(view, panel, None, fb, &skin);
                let cold = pixels_layers(view, panel, None, fb, &skin);
                let warm = pixels_layers(view, panel, None, fb, &skin);
                if cold != expected {
                    let w = view.px(view.size.width) as usize;
                    let diffs: Vec<_> = cold
                        .iter()
                        .zip(&expected)
                        .enumerate()
                        .filter(|&(_, (a, b))| a != b)
                        .take(15)
                        .map(|(i, (a, b))| (i % w, i / w, format!("{a:08x}"), format!("{b:08x}")))
                        .collect();
                    let rects: Vec<_> = panel
                        .labels
                        .iter()
                        .map(|l| {
                            (
                                format!("{:?}", l.font),
                                l.text.clone(),
                                view.rect(l.bounds).left,
                                view.rect(l.bounds).top,
                                view.rect(l.bounds).right,
                                view.rect(l.bounds).bottom,
                            )
                        })
                        .collect();
                    let brects: Vec<_> = panel
                        .buttons
                        .iter()
                        .map(|b| {
                            (
                                b.caption(),
                                view.rect(b.bounds).left,
                                view.rect(b.bounds).top,
                                view.rect(b.bounds).right,
                                view.rect(b.bounds).bottom,
                            )
                        })
                        .collect();
                    panic!(
                        "cold mismatch panel={p_idx} dpi={dpi} preset={preset:?} labels={rects:?} buttons={brects:?} first_diffs={diffs:?}"
                    );
                }
                assert_eq!(warm, expected, "warm mismatch at {dpi} DPI ({preset:?})");
            }
            let mut motion = Geometry::new(dpi, compact_media.size);
            motion.animate_to(expanded.size, Duration::ZERO, Duration::from_millis(180));
            motion.advance(Duration::from_millis(90));
            let expected = uncached(
                motion,
                &expanded,
                Some(&compact_media),
                Feedback::default(),
                &skin,
            );
            let actual = pixels_layers(
                motion,
                &expanded,
                Some(&compact_media),
                Feedback::default(),
                &skin,
            );
            assert_eq!(
                actual, expected,
                "crossfade mismatch at {dpi} DPI ({preset:?})"
            );
        }
    }
}
