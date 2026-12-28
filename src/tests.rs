use super::*;
use Event::{FullScreen, Hide, HideForTenMinutes, Locked, MediaChanged, Show, Tick, Timer, Wake};
use Pointer::{BodyClick, Enter, Leave, OutsideClick};
use TimerAction::{Cancel, Done, Extend, Pause, Resume, Start};

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn sec(value: u64) -> Duration {
    Duration::from_secs(value)
}

fn track(title: &str) -> Media {
    Media {
        title: title.into(),
        artist: Some("Nova Vale".into()),
        playback: Playback::Playing,
        supported: vec![Transport::Play, Transport::Pause, Transport::Next],
    }
}

fn running(seconds: u64) -> Countdown {
    Countdown {
        seconds,
        total_seconds: 1500,
        paused: false,
    }
}

fn pointer(event: Pointer) -> Event {
    Event::Pointer(event)
}

#[test]
fn media_and_focus_are_independent_in_all_four_compact_views() {
    let clock = FakeClock::default();
    let mut island = Island::default();
    let song = track("Night Signal");
    assert_eq!(island.view(), View::Idle);
    assert_eq!(island.next_deadline(), None);
    island.dispatch(&clock, MediaChanged(Some(song.clone())));
    assert_eq!(island.view(), View::Music(&song));
    assert_eq!(island.next_deadline(), None);
    island.dispatch(&clock, Timer(Start));
    assert_eq!(island.view(), View::MusicAndFocus(&song, running(1500)));
    island.dispatch(&clock, MediaChanged(None));
    assert_eq!(island.view(), View::Focus(running(1500)));
    island.dispatch(&clock, Timer(Cancel));
    assert_eq!(island.view(), View::Idle);
}

#[test]
fn expanded_rows_follow_media_capabilities_and_timer_buttons_do_not_unpin() {
    let clock = FakeClock::default();
    let mut island = Island::default();
    island.dispatch(&clock, pointer(BodyClick));
    assert_eq!(
        island.view(),
        View::Expanded {
            media: None,
            focus: None,
            actions: &[Start]
        }
    );
    let mut song = track("Signal");
    assert_eq!(
        song.controls().collect::<Vec<_>>(),
        [Transport::Pause, Transport::Next]
    );
    song.playback = Playback::Paused;
    song.artist = None;
    island.dispatch(&clock, MediaChanged(Some(song.clone())));
    island.dispatch(&clock, Timer(Start));
    assert_eq!(
        island.view(),
        View::Expanded {
            media: Some(&song),
            focus: Some(running(1500)),
            actions: &[Pause, Cancel],
        }
    );
    assert_eq!(
        song.controls().collect::<Vec<_>>(),
        [Transport::Play, Transport::Next]
    );
    island.dispatch(&clock, Timer(Pause));
    assert_eq!(
        island.view(),
        View::Expanded {
            media: Some(&song),
            focus: Some(Countdown {
                seconds: 1500,
                total_seconds: 1500,
                paused: true
            }),
            actions: &[Resume, Cancel],
        }
    );
    island.dispatch(&clock, Timer(Cancel));
    island.dispatch(&clock, pointer(OutsideClick));
    assert_eq!(island.view(), View::Music(&song));
}

#[test]
fn exact_expiry_precedes_late_buttons_and_duplicate_wake() {
    let mut clock = FakeClock::default();
    let mut island = Island::default();
    clock.advance(ms(215));
    island.dispatch(&clock, Timer(Start));
    clock.advance(ms(1_499_999));
    assert_eq!(island.dispatch(&clock, Tick), None);
    assert_eq!(island.view(), View::Focus(running(1)));
    assert_eq!(island.next_deadline(), Some(ms(1_500_215)));
    clock.advance(ms(1));
    let id = island.dispatch(&clock, Timer(Pause)).unwrap();
    assert_eq!(island.view(), View::Complete(Completion::Alert(id)));
    for event in [Wake, Tick, Timer(Cancel), Timer(Start)] {
        assert_eq!(island.dispatch(&clock, event), None);
        assert_eq!(island.view(), View::Complete(Completion::Alert(id)));
    }
}

#[test]
fn pause_preserves_fractional_remaining_time_across_sleep() {
    let frames = replay([
        (ms(0), Timer(Start)),
        (ms(1250), Timer(Pause)),
        (sec(90_000), Wake),
        (sec(90_001), Timer(Resume)),
        (ms(90_001_749), Tick),
        (ms(90_001_750), Tick),
        (ms(91_499_750), Wake),
    ])
    .unwrap();
    assert_eq!(
        frames[1].state.view(),
        View::Focus(Countdown {
            seconds: 1499,
            total_seconds: 1500,
            paused: true
        })
    );
    assert_eq!(frames[1].state.view(), frames[2].state.view());
    assert_eq!(frames[2].state.next_deadline(), None);
    assert_eq!(frames[3].state.next_deadline(), Some(ms(90_001_750)));
    assert_eq!(frames[4].state.view(), View::Focus(running(1499)));
    assert_eq!(frames[5].state.view(), View::Focus(running(1498)));
    assert_eq!(frames[6].revealed, Some(CompletionId(1)));
}

#[test]
fn cancelled_sessions_stay_cancelled_after_the_old_deadline() {
    for action in [Tick, Timer(Pause)] {
        let frames = replay([
            (sec(0), Timer(Start)),
            (sec(45), action),
            (sec(46), Timer(Cancel)),
            (sec(47), Timer(Resume)),
            (sec(5000), Wake),
        ])
        .unwrap();
        assert_eq!(frames[4].state.view(), View::Idle);
        assert_eq!(frames[4].state.next_deadline(), None);
        assert!(frames.iter().all(|frame| frame.revealed.is_none()));
    }
}

#[test]
fn late_wake_shows_one_alert_then_a_persistent_mark() {
    let id = CompletionId(1);
    let frames = replay([
        (sec(0), Timer(Start)),
        (sec(9000), Wake),
        (sec(9000), Wake),
        (ms(9_007_999), Tick),
        (sec(9008), Tick),
        (sec(9999), MediaChanged(Some(track("New")))),
        (sec(10_000), Timer(Done(id))),
        (sec(10_001), Wake),
    ])
    .unwrap();
    assert_eq!(frames[1].revealed, Some(id));
    assert!(frames[2..].iter().all(|frame| frame.revealed.is_none()));
    assert_eq!(
        frames[3].state.view(),
        View::Complete(Completion::Alert(id))
    );
    assert_eq!(frames[3].state.next_deadline(), Some(sec(9008)));
    assert_eq!(frames[4].state.view(), View::Complete(Completion::Mark(id)));
    assert_eq!(frames[5].state.view(), frames[4].state.view());
    assert_eq!(frames[5].state.next_deadline(), None);
    assert_eq!(frames[7].state.view(), View::Music(&track("New")));
}

#[test]
fn rapid_extension_is_exactly_five_minutes_and_stale_actions_are_inert() {
    let first = CompletionId(1);
    let second = CompletionId(2);
    let frames = replay([
        (sec(0), Timer(Start)),
        (sec(1500), Tick),
        (sec(1501), Timer(Extend(first))),
        (sec(1501), Timer(Extend(first))),
        (sec(1502), Timer(Extend(first))),
        (sec(1801), Tick),
        (sec(1802), Timer(Extend(first))),
        (sec(1803), Timer(Done(first))),
        (sec(1804), Timer(Done(second))),
        (sec(1804), Timer(Extend(second))),
    ])
    .unwrap();
    let extension = |seconds| {
        View::Focus(Countdown {
            total_seconds: 300,
            ..running(seconds)
        })
    };
    assert_eq!(frames[2].state.view(), extension(300));
    assert_eq!(frames[3].state, frames[2].state);
    assert_eq!(frames[4].state.view(), extension(299));
    assert_eq!(frames[5].revealed, Some(second));
    assert_eq!(
        frames[7].state.view(),
        View::Complete(Completion::Alert(second))
    );
    assert_eq!(frames[9].state.view(), View::Idle);
}

#[test]
fn exit_clears_transient_state_and_ignores_queued_callbacks() {
    let frames = replay([
        (sec(0), MediaChanged(Some(track("Signal")))),
        (sec(1), Timer(Start)),
        (sec(2), pointer(BodyClick)),
        (sec(3), Event::Exit),
        (sec(1501), Wake),
        (sec(1502), MediaChanged(Some(track("Late")))),
        (sec(1503), Show),
    ])
    .unwrap();
    let exited = &frames[3].state;
    assert_eq!(
        exited,
        &Island {
            exited: true,
            ..Island::default()
        }
    );
    assert_eq!(frames[6].state, *exited);
    assert_eq!(exited.view(), View::Hidden);
    assert_eq!(exited.next_deadline(), None);
}

#[test]
fn hover_and_leave_deadlines_are_inclusive_and_ignore_duplicate_edges() {
    let frames = replay([
        (ms(0), pointer(Enter)),
        (ms(249), pointer(Enter)),
        (ms(250), Tick),
        (ms(300), pointer(Leave)),
        (ms(699), pointer(Leave)),
        (ms(700), Tick),
    ])
    .unwrap();
    assert_eq!(frames[1].state.view(), View::Idle);
    assert_eq!(frames[1].state.next_deadline(), Some(ms(250)));
    assert!(matches!(frames[2].state.view(), View::Expanded { .. }));
    assert_eq!(frames[4].state.view(), frames[2].state.view());
    assert_eq!(frames[4].state.next_deadline(), Some(ms(700)));
    assert_eq!(frames[5].state.view(), View::Idle);
    assert_eq!(frames[5].state.next_deadline(), None);
}

#[test]
fn late_pointer_reversal_prevents_a_stale_resize_in_either_direction() {
    let frames = replay([
        (ms(0), pointer(Enter)),
        (ms(300), pointer(Leave)),
        (ms(301), Tick),
        (ms(310), pointer(Enter)),
        (ms(560), Tick),
        (ms(580), pointer(Leave)),
        (ms(1050), pointer(Enter)),
        (ms(1051), Tick),
    ])
    .unwrap();
    assert_eq!(frames[2].state.view(), View::Idle);
    assert!(!frames[2].state.hover_pending());
    assert!(matches!(frames[7].state.view(), View::Expanded { .. }));
    assert!(!frames[7].state.hover_pending());
}

#[test]
fn reversing_either_hover_transition_cancels_the_pending_deadline() {
    let frames = replay([
        (ms(0), pointer(Enter)),
        (ms(249), pointer(Leave)),
        (ms(250), Tick),
        (ms(300), pointer(Enter)),
        (ms(550), Tick),
        (ms(551), pointer(Leave)),
        (ms(950), pointer(Enter)),
        (ms(951), Tick),
    ])
    .unwrap();
    assert_eq!(frames[2].state.view(), View::Idle);
    assert_eq!(frames[2].state.next_deadline(), None);
    assert!(matches!(frames[7].state.view(), View::Expanded { .. }));
    assert_eq!(frames[7].state.next_deadline(), None);
}

#[test]
fn pin_survives_departure_until_second_body_or_outside_click() {
    for click in [BodyClick, OutsideClick] {
        let frames = replay([
            (ms(0), pointer(Enter)),
            (ms(250), pointer(BodyClick)),
            (ms(270), pointer(Leave)),
            (ms(900), Tick),
            (ms(901), pointer(click)),
        ])
        .unwrap();
        assert!(matches!(frames[3].state.view(), View::Expanded { .. }));
        assert_eq!(frames[4].state.view(), View::Idle);
    }
}

#[test]
fn suppression_clears_pins_hover_and_pending_transitions() {
    for gesture in [BodyClick, Enter] {
        for (hide, show) in [
            (Hide, Show),
            (Locked(true), Locked(false)),
            (FullScreen(true), FullScreen(false)),
        ] {
            let frames = replay([
                (ms(0), pointer(gesture)),
                (ms(100), hide),
                (ms(200), pointer(Enter)),
                (ms(201), pointer(BodyClick)),
                (ms(202), Timer(Start)),
                (ms(999), show),
            ])
            .unwrap();
            assert_eq!(frames[4].state.view(), View::Hidden);
            assert_eq!(frames[4].state.next_deadline(), None);
            assert_eq!(frames[5].state.view(), View::Idle);
        }
    }
}

#[test]
fn timed_hide_expires_after_ten_minutes_and_show_can_end_it_early() {
    let frames = replay([
        (ms(0), Timer(Start)),
        (ms(350), HideForTenMinutes),
        (ms(600_349), Tick),
        (ms(600_350), Tick),
        (sec(601), HideForTenMinutes),
        (sec(602), Show),
    ])
    .unwrap();
    assert_eq!(frames[1].state.next_deadline(), Some(ms(600_350)));
    assert_eq!(frames[2].state.view(), View::Hidden);
    assert_eq!(frames[3].state.view(), View::Focus(running(900)));
    assert_eq!(frames[3].state.next_deadline(), Some(sec(601)));
    assert_eq!(frames[5].state.view(), View::Focus(running(898)));
}

#[test]
fn overlapping_suppression_reveals_pending_completion_only_after_last_clear() {
    let frames = replay([
        (sec(0), Timer(Start)),
        (sec(1490), HideForTenMinutes),
        (sec(1495), Locked(true)),
        (sec(1499), FullScreen(true)),
        (sec(1500), Wake),
        (sec(2090), Tick),
        (sec(2091), Hide),
        (sec(2092), Locked(false)),
        (sec(2093), Show),
        (sec(2094), FullScreen(false)),
    ])
    .unwrap();
    assert_eq!(frames[1].state.next_deadline(), Some(sec(1500)));
    assert_eq!(frames[4].state.next_deadline(), Some(sec(2090)));
    for frame in &frames[1..9] {
        assert_eq!(frame.state.view(), View::Hidden);
        assert_eq!(frame.revealed, None);
    }
    assert_eq!(frames[9].revealed, Some(CompletionId(1)));
    assert_eq!(frames[9].state.next_deadline(), Some(sec(2102)));
}

#[test]
fn hiding_at_expiry_and_rehiding_during_alert_preserve_one_display_window() {
    let frames = replay([
        (sec(0), Timer(Start)),
        (sec(1500), Hide),
        (sec(1600), Show),
        (sec(1602), Hide),
        (sec(1607), Show),
        (sec(1607), Locked(true)),
        (sec(1610), Locked(false)),
    ])
    .unwrap();
    assert_eq!(frames[1].revealed, None);
    assert_eq!(frames[2].revealed, Some(CompletionId(1)));
    assert_eq!(frames[4].revealed, None);
    assert_eq!(frames[4].state.next_deadline(), Some(sec(1608)));
    assert_eq!(
        frames[6].state.view(),
        View::Complete(Completion::Mark(CompletionId(1)))
    );
    assert_eq!(frames[6].revealed, None);
}

#[test]
fn completion_takes_priority_over_pinned_detail_and_keeps_the_latest_track() {
    let frames = replay([
        (sec(0), Timer(Start)),
        (sec(1), pointer(BodyClick)),
        (sec(1500), Tick),
        (sec(1501), MediaChanged(Some(track("Latest")))),
        (sec(1502), Timer(Done(CompletionId(1)))),
    ])
    .unwrap();
    assert_eq!(
        frames[3].state.view(),
        View::Complete(Completion::Alert(CompletionId(1)))
    );
    assert_eq!(
        frames[4].state.view(),
        View::Expanded {
            media: Some(&track("Latest")),
            focus: None,
            actions: &[Start],
        }
    );
}

#[test]
fn completion_masks_hover_deadlines_but_preserves_timed_show() {
    let frames = replay([
        (sec(0), Timer(Start)),
        (sec(1500), Tick),
        (sec(1501), pointer(Enter)),
        (sec(1508), Tick),
        (sec(1509), pointer(Leave)),
        (sec(1510), HideForTenMinutes),
        (sec(2110), Tick),
    ])
    .unwrap();
    assert_eq!(frames[2].state.next_deadline(), Some(sec(1508)));
    assert_eq!(frames[4].state.next_deadline(), None);
    assert_eq!(frames[5].state.next_deadline(), Some(sec(2110)));
    assert_eq!(
        frames[6].state.view(),
        View::Complete(Completion::Mark(CompletionId(1)))
    );
    assert_eq!(frames[6].revealed, None);
}

#[test]
fn next_deadline_chooses_the_earliest_visible_change() {
    let frames = replay([
        (ms(0), Timer(Start)),
        (ms(100), pointer(Enter)),
        (ms(350), Tick),
        (ms(800), pointer(Leave)),
        (ms(1000), Tick),
        (ms(1200), Tick),
        (ms(1300), Hide),
    ])
    .unwrap();
    let deadlines: Vec<_> = frames
        .iter()
        .map(|frame| frame.state.next_deadline())
        .collect();
    assert_eq!(
        deadlines,
        [1000, 350, 1000, 1000, 1200, 2000, 1_500_000].map(|n| Some(ms(n)))
    );
}

#[test]
fn replay_rejects_backwards_time() {
    assert_eq!(
        replay([(sec(10), Tick), (sec(9), Tick)]),
        Err(OutOfOrder {
            previous: sec(10),
            requested: sec(9)
        })
    );
}

#[test]
fn replay_hidden_expiry_is_deterministic() {
    let script = [
        (sec(0), MediaChanged(Some(track("First")))),
        (sec(0), Timer(Start)),
        (ms(100), pointer(Enter)),
        (ms(350), Tick),
        (sec(1400), Hide),
        (sec(1450), MediaChanged(Some(track("Second")))),
        (sec(1500), Tick),
        (sec(1510), Wake),
        (sec(1530), Show),
        (sec(1530), Tick),
        (sec(1531), Timer(Done(CompletionId(1)))),
        (sec(1532), MediaChanged(Some(track("Third")))),
    ];
    let frames = replay(script.clone()).unwrap();
    assert_eq!(frames, replay(script).unwrap());
    assert_eq!(
        frames[1].state.view(),
        View::MusicAndFocus(&track("First"), running(1500))
    );
    assert!(matches!(frames[3].state.view(), View::Expanded { .. }));
    assert!(
        frames[4..8]
            .iter()
            .all(|frame| frame.state.view() == View::Hidden)
    );
    let reveals: Vec<_> = frames
        .iter()
        .filter_map(|f| f.revealed.map(|id| (f.at, id)))
        .collect();
    assert_eq!(reveals, [(sec(1530), CompletionId(1))]);
    assert_eq!(frames[10].state.view(), View::Music(&track("Second")));
    assert_eq!(frames[11].state.view(), View::Music(&track("Third")));
    for frame in frames {
        println!(
            "{:?}  {:?}  revealed={:?}  next={:?}",
            frame.at,
            frame.state.view(),
            frame.revealed,
            frame.state.next_deadline()
        );
    }
}

#[test]
fn transient_hud_events_morph_and_expire_without_disturbing_media_or_focus() {
    let mut clock = FakeClock::default();
    let mut island = Island::default();
    let song = track("Pulse");
    island.dispatch(&clock, MediaChanged(Some(song.clone())));
    island.dispatch(&clock, Timer(Start));

    // Initial sync with notify=false stays on MusicAndFocus.
    island.dispatch(
        &clock,
        Event::AudioChanged {
            status: AudioStatus {
                available: true,
                volume: 55,
                muted: false,
                devices: Vec::new(),
            },
            notify: false,
        },
    );
    assert_eq!(island.view(), View::MusicAndFocus(&song, running(1500)));

    // User volume change morphs to Hud for 1600 ms while keeping the 1 Hz timer deadline earliest.
    island.dispatch(
        &clock,
        Event::AudioChanged {
            status: AudioStatus {
                available: true,
                volume: 72,
                muted: false,
                devices: Vec::new(),
            },
            notify: true,
        },
    );
    assert_eq!(
        island.view(),
        View::Hud(HudKind::Volume {
            percent: 72,
            muted: false
        })
    );
    assert_eq!(island.next_deadline(), Some(sec(1)));

    // After 1600 ms the transient HUD clears back to MusicAndFocus.
    clock.advance(ms(1600));
    island.dispatch(&clock, Tick);
    assert_eq!(island.view(), View::MusicAndFocus(&song, running(1499)));

    // Brightness notification works too and does not appear if expanded.
    island.dispatch(
        &clock,
        Event::BrightnessChanged {
            percent: Some(85),
            notify: true,
        },
    );
    assert_eq!(
        island.view(),
        View::Hud(HudKind::Brightness { percent: 85 })
    );
    island.dispatch(&clock, pointer(BodyClick));
    assert!(matches!(island.view(), View::Expanded { .. }));
    assert_eq!(island.next_deadline(), Some(sec(2)));
}

#[test]
fn file_shelf_scratchpad_privacy_and_lock_wipe_enforced() {
    let mut clock = FakeClock::default();
    let mut island = Island::default();
    island.dispatch(
        &clock,
        Event::PrivacyChanged(PrivacyStatus {
            camera: true,
            mic: true,
        }),
    );
    assert!(island.details().privacy.camera && island.details().privacy.mic);

    // Dragging files shows ShelfDrop HUD; dropping stages deduplicated items and pins Shelf card.
    island.dispatch(&clock, Event::ShelfDrag(true));
    assert_eq!(island.view(), View::Hud(HudKind::ShelfDrop { count: 0 }));
    island.dispatch(
        &clock,
        Event::ShelfDrop(vec![
            ShelfItem {
                name: "notes.txt".into(),
                path: r"C:\Work\notes.txt".into(),
                size_bytes: 120,
                is_dir: false,
            },
            ShelfItem {
                name: "notes.txt".into(),
                path: r"c:\work\notes.txt".into(),
                size_bytes: 120,
                is_dir: false,
            },
        ]),
    );
    assert_eq!(island.details().shelf.len(), 1);
    assert_eq!(island.details().card, Card::Shelf);
    assert!(island.pinned());

    // Scratchpad edits only when focused on Note card.
    island.dispatch(&clock, Event::NoteEdit(NoteEdit::Insert('a')));
    assert!(island.details().note.is_empty());
    island.dispatch(&clock, Event::SelectCard(Card::Note));
    island.dispatch(&clock, Event::NoteFocus(true));
    island.dispatch(&clock, Event::NoteEdit(NoteEdit::Insert('h')));
    island.dispatch(&clock, Event::NoteEdit(NoteEdit::Insert('i')));
    assert_eq!(island.details().note, "hi");

    // Locking the session clears the staged files and stops note editing & privacy dots.
    clock.advance(ms(10));
    island.dispatch(&clock, Locked(true));
    assert_eq!(island.view(), View::Hidden);
    assert!(island.details().shelf.is_empty());
    assert!(!island.details().note_editing);
    assert_eq!(island.details().privacy, PrivacyStatus::default());
}

#[test]
fn timeline_clears_with_media_and_hide_for_ten_minutes_suppresses() {
    let mut clock = FakeClock::default();
    let mut island = Island::default();
    let song = track("Orbit");
    island.dispatch(&clock, MediaChanged(Some(song)));
    island.dispatch(
        &clock,
        Event::TimelineChanged(Some(MediaTimeline {
            position_ms: 42_000,
            duration_ms: 180_000,
            seekable: true,
        })),
    );
    assert_eq!(island.details().timeline.unwrap().position_ms, 42_000);
    island.dispatch(&clock, MediaChanged(None));
    assert_eq!(island.details().timeline, None);
    island.dispatch(&clock, HideForTenMinutes);
    assert_eq!(island.view(), View::Hidden);
    clock.advance(Duration::from_secs(600));
    island.dispatch(&clock, Tick);
    assert_eq!(island.view(), View::Idle);
}
