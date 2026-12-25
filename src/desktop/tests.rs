use std::time::Duration;

use inv_island::{CompletionId, Event, FakeClock, Playback, Pointer, TimerAction, Transport, View};
use windows_sys::Win32::Foundation::POINT;

use super::controller::Controller;
use super::media::{EDGE, Key, Update};
use super::panel::Artwork;
use inv_island::Media;

fn track(clock: &FakeClock, ui: &mut Controller, key: Key, title: &str, playback: Playback) {
    use Transport::*;
    let mut supported = vec![Play, Pause, Next];
    if title != "Amber Skies" {
        supported.push(Previous);
    }
    ui.receive(
        clock,
        Update::Snapshot(
            key,
            Some(Media {
                title: title.into(),
                artist: None,
                playback,
                supported,
            }),
        ),
    );
    ui.refresh("09:30");
}

fn music(clock: &FakeClock) -> Controller {
    let mut ui = Controller::new();
    track(
        clock,
        &mut ui,
        Key {
            generation: 1,
            revision: 1,
        },
        "Night Signal",
        Playback::Playing,
    );
    ui
}
use super::geometry::{Geometry, Hit};
use super::panel::{Action, Panel, Size};

fn panel(ui: &Controller) -> &Panel {
    ui.panel.as_ref().expect("visible panel")
}

fn step(ui: &mut Controller, clock: &FakeClock, event: Event) {
    ui.model.dispatch(clock, event);
    ui.refresh("09:30");
}

fn press(ui: &mut Controller, clock: &FakeClock, action: Action) {
    if let Some(intent) = ui.activate(clock, action) {
        assert_eq!(intent.generation, ui.key.generation);
        let mut key = ui.key;
        let mut playback = Playback::Playing;
        match intent.command {
            Transport::Next => key.revision += 1,
            Transport::Pause => playback = Playback::Paused,
            Transport::Play => {}
            Transport::Previous => panic!("disabled control dispatched"),
        }
        track(
            clock,
            ui,
            key,
            if key.revision == 1 {
                "Night Signal"
            } else {
                "Amber Skies"
            },
            playback,
        );
    }
    ui.refresh("09:30");
}

fn enter(ui: &mut Controller, clock: &FakeClock) {
    let action = ui.selected().expect("a focused control");
    press(ui, clock, action);
}

#[test]
fn wake_and_unlock_reveal_expiry_once_after_video_or_preserve_a_pause() {
    use super::controller::SystemChange::*;
    use inv_island::Completion;
    let mut clock = FakeClock::default();
    let mut running = music(&clock);
    let mut paused = music(&clock);
    for ui in [&mut running, &mut paused] {
        step(ui, &clock, Event::Timer(TimerAction::Start));
    }
    clock.advance(Duration::from_secs(7));
    step(&mut paused, &clock, Event::Timer(TimerAction::Pause));
    for ui in [&mut running, &mut paused] {
        ui.lifecycle(&clock, Suspend, false);
        ui.lifecycle(&clock, Lock, false);
    }
    clock.advance(Duration::from_secs(1800));
    for ui in [&mut running, &mut paused] {
        ui.lifecycle(&clock, Resume, false);
        assert_eq!(ui.model.view(), View::Hidden);
        ui.lifecycle(&clock, Unlock, true);
        assert_eq!(ui.model.view(), View::Hidden);
        ui.lifecycle(&clock, Resume, false);
    }
    assert!(
        matches!(paused.model.view(), View::MusicAndFocus(_, t) if t.paused && t.seconds == 1493)
    );
    assert_eq!(
        running.model.view(),
        View::Complete(Completion::Alert(CompletionId(1)))
    );
    clock.advance(Duration::from_secs(8));
    running.lifecycle(&clock, Resume, false);
    assert_eq!(
        running.model.view(),
        View::Complete(Completion::Mark(CompletionId(1)))
    );
    step(
        &mut running,
        &clock,
        Event::Timer(TimerAction::Done(CompletionId(1))),
    );
    running.lifecycle(&clock, Resume, false);
    assert!(matches!(running.model.view(), View::Music(_)));
}

#[test]
fn skin_swap_reclaims_artwork_space_and_keeps_keyboard_and_timer() {
    use crate::skin::{Preset, Skin};
    let clock = FakeClock::default();
    let mut ui = music(&clock);
    ui.enter_keyboard(&clock);
    ui.tab(true);
    enter(&mut ui, &clock);
    let focus = ui.selected();
    assert!(panel(&ui).artwork.is_some());
    let width = panel(&ui).labels[0].bounds.2;
    ui.appearance.skin = Skin::parse(Preset::Monochrome.source()).unwrap();
    ui.refresh("");
    assert!(panel(&ui).artwork.is_none());
    assert!(panel(&ui).labels[0].bounds.2 > width);
    assert_eq!(ui.selected(), focus);
    ui.dismiss(&clock);
    ui.refresh("");
    assert!(panel(&ui).artwork.is_none());
    assert!(matches!(ui.model.view(), View::MusicAndFocus(_,t) if t.seconds==1500));
}

#[test]
fn reduced_motion_finishes_an_active_transition_and_skips_new_frames() {
    let skin = crate::skin::Skin::default();
    let small = Size {
        width: 96,
        height: 28,
    };
    let large = Size {
        width: 372,
        height: 76,
    };
    let mut g = Geometry::new(120, small);
    g.animate_to(large, Duration::ZERO, skin.motion(false));
    g.advance(Duration::from_millis(50));
    assert!(g.animating());
    g.animate_to(large, Duration::from_millis(50), skin.motion(true));
    assert_eq!(g.size, large);
    assert_eq!(g.alpha, 255);
    assert!(!g.animating());
    g.animate_to(small, Duration::from_millis(51), skin.motion(true));
    assert_eq!(g.size, small);
    assert!(!g.outgoing());
    assert!(!g.animating());
}

#[test]
fn keyboard_can_extend_and_acknowledge_focus_completion() {
    let mut clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.enter_keyboard(&clock);
    enter(&mut ui, &clock);
    clock.advance(Duration::from_secs(1500));
    step(&mut ui, &clock, Event::Tick);
    let names = |ui: &Controller| panel(ui).buttons[ui.focus.unwrap()].name();
    assert_eq!(names(&ui), "Dismiss focus completion");
    ui.tab(false);
    assert_eq!(names(&ui), "Extend focus by 5 minutes");
    enter(&mut ui, &clock);
    clock.advance(Duration::from_secs(300));
    step(&mut ui, &clock, Event::Tick);
    ui.tab(true);
    assert_eq!(names(&ui), "Dismiss focus completion");
    enter(&mut ui, &clock);
    assert_eq!(names(&ui), "Start 25 minute focus timer");
}

#[test]
fn automation_blur_keeps_the_pointer_pin_and_does_not_retire_cancel() {
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    step(&mut ui, &clock, Event::Pointer(Pointer::BodyClick));
    for action in [
        TimerAction::Start,
        TimerAction::Pause,
        TimerAction::Resume,
        TimerAction::Cancel,
    ] {
        ui.enter_keyboard(&clock);
        ui.enter_keyboard(&clock);
        ui.blur(&clock);
        ui.refresh("");
        assert!(ui.focus.is_none());
        assert!(ui.model.pinned());
        assert!(
            panel(&ui)
                .buttons
                .iter()
                .any(|b| b.action == Action::Timer(action))
        );
        press(&mut ui, &clock, Action::Timer(action));
    }
    ui.dismiss(&clock);
    assert!(!ui.model.pinned());
    ui.enter_keyboard(&clock);
    ui.blur(&clock);
    assert!(!ui.model.pinned());
}

#[test]
fn short_release_check_uses_a_real_five_minute_deadline() {
    let mut clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.model = inv_island::Island::five_minute_test();
    ui.enter_keyboard(&clock);
    let start = panel(&ui).buttons[0];
    assert_eq!(start.name(), "Start 5 minute focus timer");
    assert_eq!(start.caption(), "Start 5 min");
    enter(&mut ui, &clock);
    clock.advance(Duration::from_secs(299));
    assert_eq!(ui.model.dispatch(&clock, Event::Tick), None);
    clock.advance(Duration::from_secs(1));
    assert_eq!(
        ui.model.dispatch(&clock, Event::Tick),
        Some(CompletionId(1))
    );
    assert_eq!(ui.model.dispatch(&clock, Event::Tick), None);
}

#[test]
fn session_changes_leave_keyboard_focus_on_the_timer() {
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.enter_keyboard(&clock);
    let start = Some(Action::Timer(TimerAction::Start));
    assert_eq!(ui.selected(), start);
    track(
        &clock,
        &mut ui,
        Key {
            generation: 1,
            revision: 1,
        },
        "New",
        Playback::Playing,
    );
    assert_eq!(ui.selected(), start);
    ui.receive(
        &clock,
        Update::Snapshot(
            Key {
                generation: 2,
                revision: 0,
            },
            None,
        ),
    );
    ui.refresh("");
    assert_eq!(ui.selected(), start);
}

#[test]
fn keyboard_skips_disabled_controls_wraps_and_preserves_focus_across_toggles() {
    let clock = FakeClock::default();
    let mut ui = music(&clock);
    ui.enter_keyboard(&clock);
    assert_eq!(ui.selected(), Some(Action::Media(Transport::Previous)));
    ui.tab(false);
    enter(&mut ui, &clock);
    assert_eq!(ui.selected(), Some(Action::Media(Transport::Play)));
    enter(&mut ui, &clock);
    ui.tab(false);
    enter(&mut ui, &clock);
    assert_eq!(ui.key.revision, 2);
    assert!(!panel(&ui).buttons[0].enabled);
    press(&mut ui, &clock, Action::Media(Transport::Previous));
    assert_eq!(ui.key.revision, 2);
    ui.tab(false);
    assert_eq!(ui.selected(), Some(Action::Timer(TimerAction::Start)));
    ui.tab(false);
    assert_eq!(ui.selected(), Some(Action::Media(Transport::Pause)));
    ui.tab(true);
    enter(&mut ui, &clock);
    assert_eq!(ui.selected(), Some(Action::Timer(TimerAction::Pause)));
    enter(&mut ui, &clock);
    assert_eq!(ui.selected(), Some(Action::Timer(TimerAction::Resume)));
    enter(&mut ui, &clock);
    ui.tab(false);
    assert_eq!(ui.selected(), Some(Action::Timer(TimerAction::Cancel)));
    enter(&mut ui, &clock);
    ui.dismiss(&clock);
    ui.refresh("");
    assert_eq!(ui.focus, None);
    assert!(matches!(ui.model.view(), View::Music(_)));
}

#[test]
fn compact_combinations_and_timed_return_share_a_running_timer() {
    let mut clock = FakeClock::default();
    let mut ui = music(&clock);
    assert_eq!(panel(&ui).size.width, 216);
    ui.receive(
        &clock,
        Update::Snapshot(
            Key {
                generation: 2,
                revision: 0,
            },
            None,
        ),
    );
    ui.refresh("09:30");
    assert_eq!(
        panel(&ui).size,
        Size {
            width: 96,
            height: 28
        }
    );
    assert_eq!(panel(&ui).labels[1].text, "09:30");
    ui.enter_keyboard(&clock);
    enter(&mut ui, &clock);
    ui.dismiss(&clock);
    ui.refresh("");
    assert_eq!(panel(&ui).size.width, 144);
    assert_eq!(panel(&ui).labels[1].text, "25:00");
    step(&mut ui, &clock, Event::Hide);
    step(&mut ui, &clock, Event::HideForTenMinutes);
    clock.advance(Duration::from_secs(599));
    step(&mut ui, &clock, Event::Tick);
    assert!(ui.panel.is_none());
    clock.advance(Duration::from_secs(1));
    step(&mut ui, &clock, Event::Tick);
    assert_eq!(panel(&ui).labels[1].text, "15:00");
    track(
        &clock,
        &mut ui,
        Key {
            generation: 3,
            revision: 1,
        },
        "New",
        Playback::Playing,
    );
    ui.refresh("");
    assert_eq!(
        panel(&ui).size,
        Size {
            width: 264,
            height: 36
        }
    );
    assert!(panel(&ui).labels.iter().any(|label| label.text == "15:00"));
}

#[test]
fn music_survives_completion_rapid_extension_and_done() {
    let mut clock = FakeClock::default();
    let mut ui = music(&clock);
    ui.enter_keyboard(&clock);
    ui.tab(true);
    enter(&mut ui, &clock);
    press(&mut ui, &clock, Action::Media(Transport::Next));
    ui.dismiss(&clock);
    clock.advance(Duration::from_secs(1500));
    step(&mut ui, &clock, Event::Tick);
    assert_eq!(
        panel(&ui).size,
        Size {
            width: 264,
            height: 44
        }
    );
    let extend = panel(&ui).buttons[1].action;
    assert_eq!(extend, Action::Timer(TimerAction::Extend(CompletionId(1))));
    press(&mut ui, &clock, extend);
    press(&mut ui, &clock, extend);
    assert!(matches!(ui.model.view(), View::MusicAndFocus(media, timer)
        if media.playback == Playback::Playing && timer.seconds == 300));
    clock.advance(Duration::from_secs(300));
    step(&mut ui, &clock, Event::Tick);
    press(&mut ui, &clock, extend);
    let done = panel(&ui).buttons[0].action;
    assert_eq!(done, Action::Timer(TimerAction::Done(CompletionId(2))));
    press(&mut ui, &clock, done);
    assert!(matches!(ui.model.view(), View::Music(media)
        if media.title == "Amber Skies" && media.playback == Playback::Playing));
}

#[test]
fn hidden_expiry_marks_once_and_the_checkmark_acknowledges_it() {
    let mut clock = FakeClock::default();
    let mut ui = music(&clock);
    ui.enter_keyboard(&clock);
    ui.tab(true);
    enter(&mut ui, &clock);
    step(&mut ui, &clock, Event::Hide);
    clock.advance(Duration::from_secs(1700));
    step(&mut ui, &clock, Event::Show);
    assert_eq!(panel(&ui).buttons.len(), 2);
    clock.advance(Duration::from_secs(8));
    step(&mut ui, &clock, Event::Tick);
    let mark = panel(&ui);
    assert_eq!(
        mark.size,
        Size {
            width: 96,
            height: 32
        }
    );
    let geometry = Geometry::new(120, mark.size);
    let Hit::Control(action) = geometry.hit(mark, POINT { x: 20, y: 20 }) else {
        panic!("checkmark is not clickable");
    };
    press(&mut ui, &clock, action);
    assert!(matches!(ui.model.view(), View::Music(_)));
}

#[test]
fn motion_shares_control_positions_with_hit_testing_and_ends_at_180_ms() {
    let clock = FakeClock::default();
    let mut ui = music(&clock);
    let mut g = Geometry::new(120, panel(&ui).size);
    step(&mut ui, &clock, Event::Pointer(Pointer::BodyClick));
    let expanded = panel(&ui);
    g.animate_to(expanded.size, Duration::ZERO, Duration::from_millis(180));
    g.advance(Duration::from_millis(90));
    assert!(!g.outgoing());
    assert!(g.alpha < 255);
    assert_eq!(g.size.width, 294);
    let (content, origin) = g.fit(expanded);
    for button in &expanded.buttons {
        let r = content.rect(button.bounds);
        let point = POINT {
            x: origin.x + (r.left + r.right) / 2,
            y: origin.y + (r.top + r.bottom) / 2,
        };
        assert_eq!(g.hit(expanded, point), Hit::Control(button.action));
    }
    g.advance(Duration::from_millis(180));
    assert!(!g.animating());
    assert_eq!(g.alpha, 255);
    assert_eq!(g.size, expanded.size);
}

#[test]
fn artwork_and_session_loss_preserve_the_timer_and_reject_late_results() {
    let mut clock = FakeClock::default();
    let mut ui = music(&clock);
    step(&mut ui, &clock, Event::Timer(TimerAction::Start));
    let a = ui.key;
    let b = Key {
        generation: 2,
        revision: 1,
    };
    let next = Key {
        generation: 2,
        revision: 2,
    };
    let pixels = vec![7; EDGE * EDGE * 4];
    track(&clock, &mut ui, b, "Blue", Playback::Playing);
    track(&clock, &mut ui, next, "Red", Playback::Playing);
    for old in [a, b] {
        ui.receive(&clock, Update::Cover(old, pixels.clone().into()));
        ui.refresh("");
        assert_eq!(panel(&ui).artwork, Some(Artwork::Placeholder));
    }
    ui.receive(&clock, Update::Cover(next, pixels.into()));
    track(&clock, &mut ui, next, "Red", Playback::Paused);
    assert!(matches!(panel(&ui).artwork, Some(Artwork::Cover(_))));
    clock.advance(Duration::from_secs(12));
    ui.receive(
        &clock,
        Update::Snapshot(
            Key {
                generation: 3,
                revision: 0,
            },
            None,
        ),
    );
    ui.refresh("");
    assert_eq!(panel(&ui).artwork, None);
    assert!(matches!(ui.model.view(), View::Focus(t) if t.seconds == 1488));
}

#[test]
fn primary_removal_reanchors_and_secondary_full_screen_is_ignored() {
    use windows_sys::Win32::Foundation::RECT;
    let primary = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let secondary = RECT {
        left: -1280,
        top: 0,
        right: 0,
        bottom: 720,
    };
    let work = RECT {
        bottom: 1040,
        ..primary
    };
    assert!(super::input::covers(primary, primary));
    assert!(!super::input::covers(secondary, primary));
    assert!(!super::input::covers(work, primary));
    let mut g = Geometry::new(
        120,
        Size {
            width: 372,
            height: 144,
        },
    );
    assert_eq!(g.anchor(primary, work, 0).x, 727);
    assert_eq!(g.anchor(primary, work, -10).x, 714);
    assert_eq!(g.anchor(primary, work, i32::MAX).x, 1455);
    assert_eq!(g.anchor(primary, work, i32::MIN).x, 0);
    let replacement = RECT {
        left: 0,
        top: 0,
        right: 1280,
        bottom: 720,
    };
    let restricted = RECT {
        top: 50,
        right: 800,
        ..replacement
    };
    g.rescale(144);
    let pos = g.anchor(replacement, restricted, 0);
    assert_eq!((pos.x, pos.y), (242, 50));
}

#[test]
fn dpi_changes_keep_pointer_targets_aligned() {
    let clock = FakeClock::default();
    let mut ui = music(&clock);
    ui.enter_keyboard(&clock);
    let expanded = panel(&ui);
    let mut geometry = Geometry::new(96, expanded.size);
    for (dpi, width, height) in [(96, 372, 144), (120, 465, 180), (144, 558, 216)] {
        geometry.rescale(dpi);
        assert_eq!((geometry.px(372), geometry.px(144)), (width, height));
        for button in &expanded.buttons {
            let r = geometry.rect(button.bounds);
            let center = POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            };
            assert_eq!(geometry.hit(expanded, center), Hit::Control(button.action));
        }
    }
}
