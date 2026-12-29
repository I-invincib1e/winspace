//! Deterministic WM-input equivalent. Only the model clock skips the 25-minute wait.
use super::*;
use std::time::{Duration, Instant};

const END: u32 = 552;

fn point_at(host: &mut LiquidHost, rect: FRect, skin: &Skin) -> (i32, i32) {
    let canvas = host.canvas.unwrap();
    let x = dip_to_px(rect.cx() - canvas.origin_dip[0], canvas.dpi) as i32;
    let y = dip_to_px(rect.cy() - canvas.origin_dip[1], canvas.dpi) as i32;
    host.update_pointer(x, y, true, skin);
    (x, y)
}

fn activate(host: &mut LiquidHost, ui: &mut Controller, clock: &FakeClock, expected: TimerAction) {
    let id = ElementId::FocusActionPrimary;
    let rect = host
        .snapshot
        .as_ref()
        .unwrap()
        .elements
        .iter()
        .find(|el| el.element.id == id && !el.retiring)
        .unwrap()
        .bounds;
    let (x, y) = point_at(host, rect, &ui.appearance.skin);
    let expected = Action::Timer(expected);
    assert_eq!(
        host.press(x, y),
        Some(LiquidHit::Control(id, Some(expected)))
    );
    let LiquidRelease::Action(action) = host.release(x, y) else {
        panic!("missing timer action")
    };
    assert_eq!(action, expected);
    ui.activate_liquid(clock, action);
}

fn run(dpi: i32, export: bool) {
    let mut ui = Controller::new();
    ui.configure(true, false);
    let mut clock = FakeClock::default();
    let mut host = LiquidHost::new(dpi);
    let skin = ui.appearance.skin.clone();
    let theme = LiquidTheme::resolve(&skin, true);
    let key = Key {
        generation: 1,
        revision: 1,
    };
    let mut completion = None;
    let mut player_labels = None;
    let mut timings = Vec::new();
    let mut worst_us = 0u128;
    let mut worst_frame = 0u32;
    let mut pixels = Vec::new();
    let mut last_ms = 0;
    let mut frames = export.then(|| {
        use std::io::BufWriter;
        let dir = std::path::PathBuf::from(std::env::var_os("INV_LIQUID_JOURNEY").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        BufWriter::new(std::fs::File::create(dir.join(format!("journey-{dpi}.bgra"))).unwrap())
    });

    for i in 0..END {
        let ms = u64::from(i) * 1000 / 60;
        clock.advance(Duration::from_millis(ms - last_ms));
        last_ms = ms;
        let mut sync = true;
        match i {
            0 => {}
            30 => {
                ui.receive_live(
                    &clock,
                    Update::Snapshot(key, Some(sample_media("Night Signal", Some("Nova Vale")))),
                );
                let Artwork::Cover(cover) = sample_cover() else {
                    unreachable!()
                };
                ui.receive_live(&clock, Update::Cover(key, cover));
                ui.model.dispatch(
                    &clock,
                    Event::TimelineChanged(Some(MediaTimeline {
                        position_ms: 48000,
                        duration_ms: 210000,
                        seekable: true,
                    })),
                );
            }
            90 | 246 => {
                let snap = host.snapshot.as_ref().unwrap();
                let rect = if i == 90 {
                    snap.primary.rect
                } else {
                    snap.secondary.unwrap().rect
                };
                point_at(&mut host, rect, &skin);
                ui.model.dispatch(&clock, Event::Pointer(Pointer::Enter));
            }
            105 | 222 | 261 | 444 => {
                ui.model.dispatch(&clock, Event::Tick);
            }
            162 => activate(&mut host, &mut ui, &clock, TimerAction::Start),
            198 | 420 => {
                if i == 420 {
                    activate(
                        &mut host,
                        &mut ui,
                        &clock,
                        TimerAction::Done(completion.unwrap()),
                    );
                }
                host.update_pointer(0, 0, false, &skin);
                ui.model.dispatch(&clock, Event::Pointer(Pointer::Leave));
            }
            300 => {
                clock.advance(Duration::from_millis(1_496_700));
                ui.model.dispatch(&clock, Event::Tick);
            }
            360 => {
                completion = ui.model.dispatch(&clock, Event::Tick);
                assert!(completion.is_some());
            }
            480 => ui.receive_live(&clock, Update::Snapshot(key, None)),
            _ if (31..105).contains(&i) && i % 4 == 0 => {}
            _ => sync = false,
        }
        let now = f64::from(i) * 1000.0 / 60.0;
        if sync {
            host.sync_from_controller(&ui, "09:41", false, now, dpi);
        } else {
            host.step_frame(&skin, false, now, dpi);
        }
        let snap = host.snapshot.as_ref().unwrap();
        assert_unique_snapshot_ids(&snap.elements, "journey");
        let shape = host.shape.as_ref().unwrap();
        let envelope = shape.bounding_dip(0.0);
        for anim in &snap.elements {
            if anim.retiring || anim.opacity <= 0.05 {
                continue;
            }
            if matches!(&anim.element.kind, ElementKind::Label { text, .. } if text.is_empty()) {
                continue;
            }
            let cx = anim.bounds.cx();
            let cy = anim.bounds.cy();
            let dist = shape.eval(cx, cy).distance;
            assert!(
                dist <= 0.5,
                "DPI {dpi}, frame {i}: active element {:?} center ({cx:.2}, {cy:.2}) escaped glass SDF (dist={dist:.2}, bounds={:?}, primary={:?}, secondary={:?})",
                anim.element.id,
                anim.bounds,
                snap.primary.rect,
                snap.secondary.map(|s| s.rect)
            );
            assert!(
                anim.bounds.x >= envelope.x - 1.5
                    && anim.bounds.right() <= envelope.right() + 1.5
                    && anim.bounds.y >= envelope.y - 1.5
                    && anim.bounds.bottom() <= envelope.bottom() + 1.5,
                "DPI {dpi}, frame {i}: active element {:?} bounds {:?} escaped glass envelope {envelope:?}",
                anim.element.id,
                anim.bounds
            );
        }
        let canvas = anchor_canvas(
            test_screen(),
            test_work(),
            shape,
            MARGIN_DIP,
            skin.offset_x,
            dpi,
        );
        let scene = host.scene.as_ref().unwrap();
        // The timer moves and the glass stretches, but the expanded player's
        // labels must stay on exactly the same screen pixels throughout.
        if (161..198).contains(&i) {
            let positions = [
                ElementId::MediaTitle,
                ElementId::MediaArtist,
                ElementId::MediaElapsed,
                ElementId::MediaRemaining,
            ]
            .map(|id| {
                let bounds = snap
                    .elements
                    .iter()
                    .find(|e| e.element.id == id)
                    .unwrap()
                    .bounds;
                let rect = bounds.to_px_rect(canvas.origin_dip[0], canvas.origin_dip[1], dpi);
                (
                    canvas.screen_pos[0] + rect.left,
                    canvas.screen_pos[1] + rect.top,
                )
            });
            assert_eq!(
                positions,
                *player_labels.get_or_insert(positions),
                "DPI {dpi}, frame {i}: player moved during split"
            );
        }
        // Validate the actual pixel-rounded UIA target throughout the move,
        // including when the action is between its old and new surfaces.
        let buttons = host.uia_buttons();
        for (button, rect) in &buttons {
            let hit = host.hit_test((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
            if button.enabled {
                assert!(
                    matches!(hit, LiquidHit::Control(_, Some(action)) if action == button.action),
                    "DPI {dpi}, frame {i}: {:?} center hit {hit:?}",
                    button.action
                );
            } else {
                assert_eq!(
                    hit,
                    LiquidHit::Disabled,
                    "DPI {dpi}, frame {i}: disabled {:?} hit {hit:?}",
                    button.action
                );
            }
        }
        if (360..420).contains(&i) {
            assert!(
                buttons
                    .iter()
                    .any(|(button, _)| { button.action == Action::Media(Transport::Pause) }),
                "DPI {dpi}, frame {i}: missing media control during completion"
            );
            assert!(!buttons.iter().any(|(button, _)| matches!(
                button.action,
                Action::Timer(TimerAction::Pause | TimerAction::Cancel)
            )));
        }
        if (30..480).contains(&i) {
            for id in [
                ElementId::MediaArtwork,
                ElementId::MediaTitle,
                ElementId::MediaPlayback,
            ] {
                assert!(
                    snap.elements
                        .iter()
                        .any(|a| !a.retiring && a.element.id == id),
                    "missing {id:?} at frame {i}"
                );
            }
        }
        match i {
            154 => assert!(scene.expanded_primary && !scene.split_active),
            162..=197 => assert!(scene.expanded_primary && scene.split_active),
            240 => {
                let secondary = snap.secondary.unwrap().rect;
                assert!(
                    shape
                        .hit_surface((snap.primary.rect.right() + secondary.x) * 0.5, 18.0)
                        .is_none()
                );
            }
            198..=221 => assert!(scene.expanded_primary && scene.split_active),
            246..=260 => assert!(!scene.expanded_secondary && !scene.expanded_primary),
            261..=359 => assert!(scene.expanded_secondary && !scene.expanded_primary),
            360 => assert!(scene.completion_glow && snap.secondary.is_some()),
            416 => {
                assert!(snap.secondary.is_none() && host.uia_name().contains("Focus complete"));
                assert!(buttons.iter().any(|(button, _)| {
                    button.action == Action::Timer(TimerAction::Done(completion.unwrap()))
                }));
            }
            475 => assert!(!scene.expanded_primary && !scene.split_active),
            _ => {}
        }
        if export || i % 12 == 0 {
            pixels.resize((canvas.width_px * canvas.height_px) as usize, 0);
            let start = Instant::now();
            render_liquid(
                &mut pixels,
                canvas,
                snap,
                shape,
                host.pointer,
                &theme,
                &skin,
                WallpaperBackdrop::Transparent,
            )
            .unwrap();
            let elapsed_us = start.elapsed().as_micros();
            if elapsed_us > worst_us {
                worst_us = elapsed_us;
                worst_frame = i;
            }
            timings.push(elapsed_us);
            if let Some(writer) = &mut frames {
                use std::io::Write;
                for v in [
                    canvas.screen_pos[0] - 960,
                    canvas.screen_pos[1],
                    canvas.width_px,
                    canvas.height_px,
                ] {
                    writer.write_all(&v.to_le_bytes()).unwrap();
                }
                let bytes: Vec<_> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
                writer.write_all(&bytes).unwrap();
            }
        }
    }
    assert!(!host.is_animating(), "idle still scheduling frames");
    assert!(matches!(ui.model.view(), View::Idle));
    timings.sort_unstable();
    let over_144hz = timings.iter().filter(|&&us| us > 6944).count();
    let p95_idx = (timings.len() * 95 / 100).min(timings.len().saturating_sub(1));
    println!(
        "DPI {dpi}, {} offscreen samples, render p50={}us p95={}us max={}us (frame {}), >6.94ms={over_144hz}",
        timings.len(),
        timings[timings.len() / 2],
        timings[p95_idx],
        worst_us,
        worst_frame
    );
}

#[test]
fn music_focus_journey() {
    let export = std::env::var_os("INV_LIQUID_JOURNEY").is_some();
    for dpi in [96, 120, 144] {
        run(dpi, export);
    }
}
