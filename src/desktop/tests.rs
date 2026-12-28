use std::time::Duration;

use inv_island::{CompletionId, Event, FakeClock, Playback, Pointer, TimerAction, Transport, View};
use windows_sys::Win32::Foundation::POINT;

use super::controller::Controller;
use super::media::{EDGE, Key, Update};
use super::panel::Artwork;
use inv_island::{Card, Media};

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
use super::panel::{Action, Bounds, Button, Panel, Size};

fn panel(ui: &Controller) -> &Panel {
    ui.panel.as_ref().expect("visible panel")
}

fn step(ui: &mut Controller, clock: &FakeClock, event: Event) {
    ui.model.dispatch(clock, event);
    ui.refresh("09:30");
}

fn press(ui: &mut Controller, clock: &FakeClock, action: Action) {
    if let Some(super::controller::Command::Media(intent)) = ui.activate(clock, action) {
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
fn live_metadata_changes_expand_temporarily_and_ignore_repeated_snapshots() {
    let mut clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    let song = Media {
        title: "Horizon".into(),
        artist: None,
        playback: Playback::Playing,
        supported: vec![Transport::Pause],
    };
    let key = Key {
        generation: 1,
        revision: 1,
    };
    ui.receive_live(&clock, Update::Snapshot(key, Some(song.clone())));
    ui.refresh("");
    assert_eq!(panel(&ui).size.width, 320);
    assert_eq!(ui.model.next_deadline(), Some(Duration::from_millis(2400)));
    clock.advance(Duration::from_secs(1));
    ui.receive_live(&clock, Update::Snapshot(key, Some(song.clone())));
    clock.advance(Duration::from_millis(1400));
    step(&mut ui, &clock, Event::Tick);
    assert_eq!(panel(&ui).size.width, 216);
    assert!(ui.model.next_deadline().is_none());
    let mut paused = song.clone();
    paused.playback = Playback::Paused;
    ui.receive_live(&clock, Update::Snapshot(key, Some(paused)));
    assert!(ui.model.details().media_pulse);
    ui.enter_keyboard(&clock);
    ui.receive_live(&clock, Update::Snapshot(key, Some(song.clone())));
    assert!(!ui.model.details().media_pulse);
    assert_eq!(panel(&ui).size.width, 372);
    let mut regular = Controller::new();
    regular.receive_live(&clock, Update::Snapshot(key, Some(song)));
    regular.refresh("");
    assert_eq!(panel(&regular).size.width, 216);
    assert!(!regular.can_drop());
}

#[test]
fn dragging_morphs_the_island_and_stale_file_actions_cannot_target_another_file() {
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    step(&mut ui, &clock, Event::ShelfDrag(true));
    assert_eq!(panel(&ui).size.height, 60);
    step(&mut ui, &clock, Event::ShelfDrag(false));
    assert_eq!(ui.model.view(), View::Idle);
    let file = |name: &str| inv_island::ShelfItem {
        name: name.into(),
        path: format!("C:\\Test\\{name}"),
        size_bytes: 34,
        is_dir: false,
    };
    assert!(ui.stage(&clock, file("report.md")));
    assert!(ui.on_card(Card::Shelf));
    assert!(!ui.stage(&clock, file("REPORT.md")));
    assert!(ui.stage(&clock, file("second.txt")));
    ui.refresh("");
    let rev = ui.model.details().shelf_revision;
    assert!(
        matches!(ui.activate(&clock,Action::ShelfReveal(0,rev)),Some(super::controller::Command::Reveal(item)) if item.name=="report.md")
    );
    press(&mut ui, &clock, Action::ShelfRemove(0, rev));
    assert!(ui.activate(&clock, Action::ShelfReveal(0, rev)).is_none());
    press(&mut ui, &clock, Action::ShelfRemove(0, rev));
    assert_eq!(ui.model.details().shelf[0].name, "second.txt");
    ui.dismiss(&clock);
    ui.refresh("12:34");
    assert!(panel(&ui).labels.iter().all(|l| !l.text.contains("second")));
    press(&mut ui, &clock, Action::Jump(Card::Shelf));
    assert!(ui.on_card(Card::Shelf));
    step(&mut ui, &clock, Event::Locked(true));
    assert!(!ui.stage(&clock, file("private.pdf")));
    assert!(ui.model.details().shelf.is_empty());
}

#[test]
fn note_requires_focus_and_handles_surrogates_navigation_paste_and_lock() {
    use inv_island::NoteEdit;
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.enter_keyboard(&clock);
    press(&mut ui, &clock, Action::Card(Card::Note));
    ui.input_char(&clock, 65);
    assert!(ui.model.details().note.is_empty());
    step(&mut ui, &clock, Event::NoteFocus(true));
    for c in "A🌙C".encode_utf16() {
        ui.input_char(&clock, c);
    }
    ui.edit(&clock, NoteEdit::Left);
    ui.input_char(&clock, 8);
    ui.input_char(&clock, 66);
    ui.input_char(&clock, 13);
    assert_eq!(ui.model.details().note, "AB\nC");
    ui.edit(&clock, NoteEdit::Home);
    ui.edit(&clock, NoteEdit::Delete);
    ui.edit(&clock, NoteEdit::End);
    ui.edit(&clock, NoteEdit::Paste(" café".into()));
    assert_eq!(ui.model.details().note, "B\nC café");
    ui.edit(&clock, NoteEdit::Paste("🟣".repeat(2100)));
    assert!(ui.model.details().note.len() <= inv_island::NOTE_CAP);
    ui.dismiss(&clock);
    ui.refresh("11:01");
    assert!(
        panel(&ui)
            .buttons
            .iter()
            .any(|b| b.action == Action::Jump(Card::Note))
    );
    assert!(panel(&ui).labels.iter().all(|l| !l.text.contains("café")));
    press(&mut ui, &clock, Action::Jump(Card::Note));
    assert!(ui.on_card(Card::Note));
    assert!(!ui.editing());
    ui.feedback(Card::Note, "Try tray Keyboard controls");
    ui.refresh("");
    assert!(
        panel(&ui)
            .labels
            .iter()
            .any(|l| l.text == "Try tray Keyboard controls")
    );
    assert!(matches!(
        ui.activate(&clock, Action::NoteEditFocus),
        Some(super::controller::Command::Edit)
    ));
    ui.refresh("");
    assert!(
        panel(&ui)
            .labels
            .iter()
            .all(|l| l.text != "Try tray Keyboard controls")
    );
    step(&mut ui, &clock, Event::Locked(true));
    assert!(ui.model.details().note.is_empty());
    assert_eq!(ui.model.details().caret, 0);
}

#[test]
fn cards_are_opt_in_and_only_available_while_pinned() {
    for (cards, diagnostic) in [(false, false), (true, true), (false, true), (true, false)] {
        let mut clock = FakeClock::default();
        let mut ui = Controller::new();
        ui.configure(cards, diagnostic);
        step(&mut ui, &clock, Event::Pointer(Pointer::Enter));
        clock.advance(Duration::from_millis(250));
        step(&mut ui, &clock, Event::Tick);
        let hover = panel(&ui).clone();
        assert_eq!(hover.size.height, 76);
        assert_eq!(hover.buttons.len(), 1);
        let start = if diagnostic {
            TimerAction::StartFive
        } else {
            TimerAction::Start
        };
        assert_eq!(hover.buttons[0].action, Action::Timer(start));
        press(&mut ui, &clock, Action::HideTen);
        assert_eq!(panel(&ui), &hover);
        step(&mut ui, &clock, Event::Pointer(Pointer::BodyClick));
        if cards && !diagnostic {
            assert_eq!(panel(&ui).size.height, 120);
            assert_eq!(panel(&ui).buttons.len(), 6);
            assert_eq!(panel(&ui).buttons[5].action, Action::HideTen);
        } else {
            assert_eq!(panel(&ui), &hover);
        }
    }
}

#[test]
fn settings_are_explicit_retryable_and_retire_when_the_card_closes() {
    use super::controller::{Command, SettingsPage};
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.enter_keyboard(&clock);
    assert!(ui.activate(&clock, Action::OpenMixer).is_none());
    ui.tab(false);
    ui.tab(false);
    assert_eq!(ui.selected(), Some(Action::Card(Card::Controls)));
    enter(&mut ui, &clock);
    assert_eq!(panel(&ui).active_card, Card::Controls);
    assert_eq!(panel(&ui).buttons.len(), 7);
    assert!(
        ui.activate(&clock, Action::Timer(TimerAction::Start))
            .is_none()
    );
    assert!(matches!(
        ui.model.view(),
        View::Expanded { focus: None, .. }
    ));
    for (action, expected) in [
        (Action::OpenMixer, SettingsPage::VolumeMixer),
        (Action::OpenBluetooth, SettingsPage::Bluetooth),
    ] {
        assert!(
            matches!(ui.activate(&clock, action), Some(Command::Settings(page)) if page == expected)
        );
        ui.settings_result(&clock, false);
        ui.refresh("");
        assert!(
            panel(&ui)
                .labels
                .iter()
                .any(|l| l.text.contains("Try again"))
        );
        assert!(ui.model.pinned());
    }
    ui.settings_result(&clock, true);
    ui.refresh("09:41");
    assert!(ui.focus.is_none());
    assert_eq!(ui.model.view(), View::Idle);
    assert!(ui.activate(&clock, Action::OpenBluetooth).is_none());
    ui.enter_keyboard(&clock);
    assert_eq!(panel(&ui).active_card, Card::Activity);
    assert_eq!(ui.selected(), Some(Action::Timer(TimerAction::Start)));
}

#[test]
fn controls_keep_keyboard_selection_when_a_player_appears_or_leaves() {
    let clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.enter_keyboard(&clock);
    press(&mut ui, &clock, Action::Card(Card::Controls));
    assert_eq!(ui.selected(), Some(Action::OpenMixer));
    ui.tab(false);
    assert_eq!(ui.selected(), Some(Action::OpenBluetooth));
    let key = Key {
        generation: 1,
        revision: 1,
    };
    track(&clock, &mut ui, key, "Night Signal", Playback::Playing);
    assert_eq!(ui.selected(), Some(Action::OpenBluetooth));
    assert_eq!(panel(&ui).size.height, 188);
    ui.receive(&clock, Update::Snapshot(key, None));
    ui.refresh("");
    assert_eq!(ui.selected(), Some(Action::OpenBluetooth));
    assert_eq!(panel(&ui).size.height, 120);
    ui.dismiss(&clock);
    ui.refresh("09:41");
    assert_eq!(ui.model.view(), View::Idle);
    assert!(ui.activate(&clock, Action::OpenBluetooth).is_none());
    ui.enter_keyboard(&clock);
    assert_eq!(panel(&ui).active_card, Card::Activity);
}

#[test]
fn quick_hide_returns_to_compact_with_a_paused_timer_at_ten_minutes() {
    let mut clock = FakeClock::default();
    let mut ui = Controller::new();
    ui.configure(true, false);
    ui.enter_keyboard(&clock);
    press(&mut ui, &clock, Action::Timer(TimerAction::Start));
    clock.advance(Duration::from_secs(30));
    press(&mut ui, &clock, Action::Timer(TimerAction::Pause));
    press(&mut ui, &clock, Action::Card(Card::Controls));
    press(&mut ui, &clock, Action::HideTen);
    clock.advance(Duration::from_millis(599_999));
    step(&mut ui, &clock, Event::Tick);
    assert!(ui.panel.is_none());
    clock.advance(Duration::from_millis(1));
    step(&mut ui, &clock, Event::Tick);
    assert!(matches!(ui.model.view(), View::Focus(t) if t.paused && t.seconds == 1470));
    assert!(ui.focus.is_none() && !ui.model.pinned());
    assert_eq!(ui.model.next_deadline(), None);
    step(&mut ui, &clock, Event::Pointer(Pointer::BodyClick));
    assert_eq!(panel(&ui).active_card, Card::Activity);
}

#[test]
fn quick_hide_preserves_playback_and_respects_early_show_and_suppression() {
    let mut clock = FakeClock::default();
    let mut ui = music(&clock);
    ui.configure(true, false);
    ui.enter_keyboard(&clock);
    press(&mut ui, &clock, Action::Timer(TimerAction::Start));
    ui.tab(true);
    assert_eq!(ui.selected(), Some(Action::HideTen));
    enter(&mut ui, &clock);
    assert!(ui.panel.is_none() && ui.focus.is_none() && !ui.model.pinned());
    assert_eq!(ui.model.next_deadline(), Some(Duration::from_secs(600)));
    clock.advance(Duration::from_secs(10));
    step(&mut ui, &clock, Event::Show);
    assert!(matches!(ui.model.view(), View::MusicAndFocus(m, t)
        if m.playback == Playback::Playing && t.seconds == 1490));
    clock.advance(Duration::from_secs(1000));
    step(&mut ui, &clock, Event::Pointer(Pointer::BodyClick));
    press(&mut ui, &clock, Action::Card(Card::Controls));
    press(&mut ui, &clock, Action::HideTen);
    step(&mut ui, &clock, Event::FullScreen(true));
    clock.advance(Duration::from_secs(600));
    assert_eq!(ui.model.dispatch(&clock, Event::Tick), None);
    assert_eq!(ui.model.view(), View::Hidden);
    assert_eq!(
        ui.model.dispatch(&clock, Event::FullScreen(false)),
        Some(CompletionId(1))
    );
    assert_eq!(ui.model.dispatch(&clock, Event::Tick), None);
    ui.refresh("");
    press(
        &mut ui,
        &clock,
        Action::Timer(TimerAction::Done(CompletionId(1))),
    );
    assert!(matches!(ui.model.view(), View::Music(m) if m.playback == Playback::Playing));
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

    // Reduced motion also commits a different target mid-transition.
    let mut mid = Geometry::new(96, small);
    mid.animate_to(large, Duration::ZERO, Duration::from_millis(180));
    mid.advance(Duration::from_millis(60));
    assert!(mid.animating());
    assert_ne!(mid.size, small);
    assert_ne!(mid.size, large);
    mid.animate_to(small, Duration::from_millis(60), Duration::ZERO);
    assert_eq!(mid.size, small);
    assert_eq!(mid.alpha, 255);
    assert_eq!(mid.outgoing_alpha(), 0.);
    assert_eq!(mid.incoming_alpha(), 1.);
    assert!(!mid.outgoing());
    assert!(!mid.animating());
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
    assert_eq!(g.alpha, 255);
    assert!((g.outgoing_alpha() - 0.5).abs() < 0.001);
    assert!((g.incoming_alpha() - 0.5).abs() < 0.001);
    assert_eq!(g.size.width, 294);
    let (content, origin) = g.fit(expanded);
    assert_eq!(content.dpi(), 120, "layers stay at native pixel scale");
    let bounds = (g.px(g.size.width), g.px(g.size.height));
    let mut clipped = 0;
    let mut interactive = 0;
    for button in &expanded.buttons {
        let r = content.rect(button.bounds);
        let point = POINT {
            x: origin.x + (r.left + r.right) / 2,
            y: origin.y + (r.top + r.bottom) / 2,
        };
        let visible = (0..bounds.0).contains(&point.x) && (0..bounds.1).contains(&point.y);
        if visible {
            interactive += 1;
            assert_eq!(g.hit(expanded, point), Hit::Control(button.action));
        } else {
            clipped += 1;
            assert_eq!(
                g.hit(expanded, point),
                Hit::Disabled,
                "clipped controls outside the animated shell stay clear"
            );
        }
    }
    assert!(interactive > 0 && clipped > 0);
    g.advance(Duration::from_millis(180));
    assert!(!g.animating());
    assert_eq!(g.alpha, 255);
    assert_eq!(g.size, expanded.size);
    let (content, origin) = g.fit(expanded);
    for button in &expanded.buttons {
        let r = content.rect(button.bounds);
        let point = POINT {
            x: origin.x + (r.left + r.right) / 2,
            y: origin.y + (r.top + r.bottom) / 2,
        };
        assert_eq!(g.hit(expanded, point), Hit::Control(button.action));
    }
}

#[test]
fn only_visible_buttons_have_accessible_and_clickable_bounds_during_resize() {
    let clock = FakeClock::default();
    let mut ui = music(&clock);
    let compact = panel(&ui).clone();
    step(&mut ui, &clock, Event::Pointer(Pointer::BodyClick));
    let expanded = panel(&ui);
    let duration = Duration::from_millis(180);
    for dpi in [96, 120, 144] {
        let mut g = Geometry::new(dpi, compact.size);
        g.animate_to(expanded.size, Duration::ZERO, duration);
        for ms in [0, 18, 72, 90, 105, 162, 180] {
            g.advance(Duration::from_millis(ms));
            let origin = g.layer_origin(expanded);
            for button in &expanded.buttons {
                let r = g.rect(button.bounds);
                let width = g.px(g.size.width);
                let height = g.px(g.size.height);
                let bounds = g.button_rect(expanded, button);
                if ms < 90 || origin.y + r.top >= height || origin.x + r.left >= width {
                    assert!(bounds.is_none());
                    continue;
                }
                let clipped = bounds.expect("visible button");
                assert_eq!(clipped.right, (origin.x + r.right).min(width));
                assert_eq!(clipped.bottom, (origin.y + r.bottom).min(height));
                let point = POINT {
                    x: (clipped.left + clipped.right) / 2,
                    y: (clipped.top + clipped.bottom) / 2,
                };
                assert_eq!(g.hit(expanded, point), Hit::Control(button.action));
            }
        }
    }
}

#[test]
fn reversals_retarget_size_and_weights_without_jumps_or_overshoot() {
    let compact = Size {
        width: 264,
        height: 36,
    };
    let expanded = Size {
        width: 372,
        height: 144,
    };
    let duration = Duration::from_millis(180);
    let start = Duration::from_millis(500);
    for fraction in [0.1f32, 0.5, 0.9] {
        let mut g = Geometry::new(120, compact);
        g.animate_to(expanded, start, duration);
        g.advance(start + duration.mul_f32(fraction));
        let size_before = g.size;
        let out_before = g.outgoing_alpha();
        let in_before = g.incoming_alpha();
        assert!((out_before + in_before - 1.).abs() < 0.001);

        let reverse_at = start + duration.mul_f32(fraction);
        g.animate_to(compact, reverse_at, duration);
        assert_eq!(g.size, size_before, "reversal at {fraction}");
        assert_eq!(g.outgoing_size(), expanded);
        assert!((g.outgoing_alpha() - in_before).abs() < 0.001);
        assert!((g.incoming_alpha() - out_before).abs() < 0.001);

        let mut last_width = g.size.width;
        for step in 1..=20 {
            g.advance(reverse_at + Duration::from_millis(step * 9));
            assert!(
                (compact.width..=expanded.width).contains(&g.size.width)
                    && (compact.height..=expanded.height).contains(&g.size.height),
                "reversal at {fraction} left the work area: {:?}",
                g.size
            );
            assert!(
                g.size.width <= last_width,
                "reversal at {fraction} step {step} moved away from target"
            );
            last_width = g.size.width;
            assert!((g.outgoing_alpha() + g.incoming_alpha() - 1.).abs() < 0.001);
        }
        g.advance(reverse_at + duration);
        assert_eq!(g.size, compact);
        assert!(!g.animating());
        assert!(!g.outgoing());
        assert_eq!(g.alpha, 255);
    }
}

#[test]
fn retargeting_during_resize_keeps_layers_and_weights_continuous() {
    let compact = Size {
        width: 264,
        height: 36,
    };
    let expanded = Size {
        width: 372,
        height: 144,
    };
    let intermediate = Size {
        width: 200,
        height: 80,
    };
    let duration = Duration::from_millis(180);
    let mut g = Geometry::new(144, compact);
    g.animate_to(expanded, Duration::ZERO, duration);
    g.advance(Duration::from_millis(90));
    let size = g.size;
    let out = g.outgoing_alpha();
    let incoming = g.incoming_alpha();

    // A new content update aimed at the same layout keeps the existing fade.
    g.animate_to(expanded, Duration::from_millis(90), duration);
    assert_eq!(g.size, size);
    assert_eq!(g.outgoing_size(), compact);
    assert!((g.outgoing_alpha() - out).abs() < 0.001);
    assert!((g.incoming_alpha() - incoming).abs() < 0.001);

    // A third layout inherits the dominant layer instead of resetting opacity.
    g.animate_to(intermediate, Duration::from_millis(90), duration);
    assert_eq!(g.size, size);
    assert!((g.outgoing_alpha() + g.incoming_alpha() - 1.).abs() < 0.001);
    g.advance(Duration::from_millis(270));
    assert_eq!(g.size, intermediate);
    assert!(!g.animating());
}

#[test]
fn departing_layer_is_not_interactive_and_action_changes_cancel_a_press() {
    let clock = FakeClock::default();
    let old_action = Action::Timer(TimerAction::Start);
    let mut old = Panel::new(264, 36);
    old.buttons.push(Button {
        bounds: Bounds(180, 4, 72, 28),
        action: old_action,
        enabled: true,
    });
    let new = Panel::new(96, 28);
    let mut window = super::Window {
        drop_target: None,
        ui: music(&clock),
        adapter: None,
        loader: None,
        reduced: false,
        tracker: None,
        geometry: Geometry::new(120, old.size),
        previous: Some(old.clone()),
        inside: true,
        hot: None,
        pressed: None,
        return_to: std::ptr::null_mut(),
    };
    window.ui.panel = Some(new.clone());
    window
        .geometry
        .animate_to(new.size, Duration::ZERO, Duration::from_millis(180));
    window.geometry.advance(Duration::from_millis(20));
    assert!(window.geometry.outgoing(), "outgoing alpha still dominates");
    let body = POINT { x: 100, y: 15 };
    assert_eq!(window.hit(body), Hit::Body);
    window.pointer(body, true);
    assert_eq!(window.pointer(body, false).0, Some(Hit::Body));
    let r = Geometry::new(120, old.size).rect(old.buttons[0].bounds);
    let departing = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    assert_eq!(
        window.hit(departing),
        Hit::Disabled,
        "the visible outgoing button receives no click"
    );
    assert_eq!(window.pointer(departing, true), (None, false));
    let (released, repaint) = window.pointer(departing, false);
    assert_eq!(released, Some(Hit::Disabled));
    assert!(!repaint);

    // Switch to a settled active button, press it, then change its action
    // before release: the stale press is cancelled rather than activating.
    let action = Action::Timer(TimerAction::Pause);
    let mut active = new.clone();
    active.buttons.push(Button {
        bounds: Bounds(10, 2, 40, 24),
        action,
        enabled: true,
    });
    window.geometry = Geometry::new(120, active.size);
    window.previous = None;
    window.ui.panel = Some(active.clone());
    let r = window.geometry.rect(active.buttons[0].bounds);
    let inside = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    assert_eq!(window.hit(inside), Hit::Control(action));
    assert!(window.pointer(inside, true).1, "press repaints immediately");
    assert_eq!(window.pressed, Some(Hit::Control(action)));
    active.buttons[0].action = Action::Timer(TimerAction::Resume);
    window.ui.panel = Some(active);
    assert_eq!(window.pointer(inside, false).0, None);
    assert_eq!(window.pressed, None);
}

#[test]
fn frame_grid_skips_missed_slots_and_uses_display_cadence() {
    use std::time::Instant;
    assert_eq!(super::frame_period(60), Duration::from_nanos(16_666_666));
    assert_eq!(super::frame_period(144), Duration::from_nanos(6_944_444));
    assert_eq!(super::frame_period(0), super::frame_period(60));
    assert_eq!(super::timeout_millis(Duration::from_micros(1)), 1);
    assert_eq!(super::timeout_millis(Duration::from_millis(17)), 17);

    let period = super::frame_period(60);
    let origin = Instant::now();
    let due = origin + period;
    assert_eq!(
        super::next_grid_deadline(due, due, period),
        due + period,
        "a deadline consumed on time schedules the next slot"
    );
    let late = due + Duration::from_millis(20);
    let next = super::next_grid_deadline(due, late, period);
    assert_eq!(next, origin + period + period + period);
    assert!(next > late);
    let stalled = due + Duration::from_millis(200);
    let skipped = super::next_grid_deadline(due, stalled, period);
    assert!(skipped > stalled);
    assert!(skipped <= stalled + period);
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

#[test]
fn first_frame_deadline_anchors_to_dispatch_start() {
    use std::time::Instant;

    let dispatch_start = Instant::now();
    let period = super::frame_period(144);
    let fast_frame0_end = dispatch_start + Duration::from_micros(3_500);
    assert_eq!(
        super::next_grid_deadline(dispatch_start, fast_frame0_end, period),
        dispatch_start + period
    );
    let slow_frame0_end = dispatch_start + period + Duration::from_micros(1_200);
    assert_eq!(
        super::next_grid_deadline(dispatch_start, slow_frame0_end, period),
        dispatch_start + period + period
    );
}
