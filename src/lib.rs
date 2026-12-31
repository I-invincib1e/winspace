//! Portable INV Island state. The caller supplies elapsed time and owns the event loop.
#![forbid(unsafe_code)]

mod interaction;
mod replay;
mod timer;

use std::time::Duration;

use interaction::Interaction;
use timer::Timer;

pub use interaction::Pointer;
pub use replay::{FakeClock, Frame, OutOfOrder, replay};
pub use timer::{Completion, CompletionId, Countdown, TimerAction};

/// Time since a fixed origin. Running time includes machine sleep.
pub trait Clock {
    fn now(&self) -> Duration;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Playback {
    Playing,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Previous,
    Play,
    Pause,
    Next,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub title: String,
    pub artist: Option<String>,
    pub playback: Playback,
    pub supported: Vec<Transport>,
}

impl Media {
    pub fn controls(&self) -> impl Iterator<Item = Transport> + '_ {
        self.supported.iter().copied().filter(|action| {
            !matches!(
                (self.playback, action),
                (Playback::Playing, Transport::Play) | (Playback::Paused, Transport::Pause)
            )
        })
    }
}

/// Active card displayed when the island is expanded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Card {
    #[default]
    Activity,
    Controls,
    Shelf,
    Note,
    #[cfg(feature = "assistant")]
    Assistant,
}

/// Short-lived compact overlay triggered by system events or file drag-over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudKind {
    Volume {
        percent: u8,
        muted: bool,
    },
    Brightness {
        percent: u8,
    },
    Power {
        percent: Option<u8>,
        charging: bool,
        ac: bool,
    },
    ShelfDrop {
        count: usize,
    },
}

/// Camera and microphone hardware-use indicator state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PrivacyStatus {
    pub camera: bool,
    pub mic: bool,
}

/// Active player timeline snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MediaTimeline {
    pub position_ms: u64,
    pub duration_ms: u64,
    pub seekable: bool,
}

/// Power adapter and battery state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PowerStatus {
    pub known: bool,
    pub ac: bool,
    pub charging: bool,
    pub percent: Option<u8>,
}

/// Audio output device summary for the Controls card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub active: bool,
}

/// Master output volume and available output endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioStatus {
    pub available: bool,
    pub volume: u8,
    pub muted: bool,
    pub devices: Vec<AudioDevice>,
}

/// Lightweight CPU and memory telemetry sampled while Controls is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SystemStats {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    pub ram_used_tenths_gb: u16,
    pub ram_total_tenths_gb: u16,
}

/// Local file reference staged on the Dropover-style File Shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfItem {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

/// Incremental edits for the ephemeral Quick Scratchpad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteEdit {
    Insert(char),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Paste(String),
    NewLine,
    Replace(String),
    Clear,
}

/// Borrowed snapshot of Dynamic Island card, telemetry, shelf, and scratchpad state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details<'a> {
    pub card: Card,
    pub privacy: PrivacyStatus,
    pub timeline: Option<MediaTimeline>,
    pub power: PowerStatus,
    pub audio: &'a AudioStatus,
    pub brightness: Option<u8>,
    pub stats: SystemStats,
    pub shelf: &'a [ShelfItem],
    pub shelf_revision: u64,
    pub shelf_drag_over: bool,
    pub note: &'a str,
    pub note_editing: bool,
    pub caret: usize,
    pub media_pulse: bool,
}

const HUD_DURATION: Duration = Duration::from_millis(1600);
pub const SHELF_CAP: usize = 8;
pub const NOTE_CAP: usize = 2000;

/// Callbacks transfer owned snapshots. A missing session clears only the media row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    MediaChanged(Option<Media>),
    MediaPulse,
    TimelineChanged(Option<MediaTimeline>),
    AudioChanged { status: AudioStatus, notify: bool },
    BrightnessChanged { percent: Option<u8>, notify: bool },
    PowerChanged { status: PowerStatus, notify: bool },
    PrivacyChanged(PrivacyStatus),
    StatsChanged(SystemStats),
    SelectCard(Card),
    ShelfDrag(bool),
    ShelfDrop(Vec<ShelfItem>),
    ShelfRemove(usize),
    ShelfClear,
    NoteFocus(bool),
    NoteEdit(NoteEdit),
    Timer(TimerAction),
    Pointer(Pointer),
    Hide,
    HideForTenMinutes,
    Show,
    Locked(bool),
    FullScreen(bool),
    Tick,
    Wake,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View<'a> {
    Hidden,
    Idle,
    Music(&'a Media),
    Focus(Countdown),
    MusicAndFocus(&'a Media, Countdown),
    Hud(HudKind),
    Expanded {
        media: Option<&'a Media>,
        focus: Option<Countdown>,
        actions: &'static [TimerAction],
    },
    Complete(Completion),
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Visibility {
    hidden: bool,
    until: Option<Duration>,
    locked: bool,
    full_screen: bool,
}

impl Visibility {
    fn suppressed(&self) -> bool {
        self.hidden || self.until.is_some() || self.locked || self.full_screen
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Island {
    now: Duration,
    short_focus: bool,
    media: Option<Media>,
    timeline: Option<MediaTimeline>,
    timer: Timer,
    visibility: Visibility,
    interaction: Interaction,
    card: Card,
    hud: Option<(HudKind, Duration)>,
    privacy: PrivacyStatus,
    audio: AudioStatus,
    brightness: Option<u8>,
    power: PowerStatus,
    stats: SystemStats,
    shelf: Vec<ShelfItem>,
    shelf_revision: u64,
    shelf_drag_over: bool,
    note: String,
    note_editing: bool,
    caret: usize,
    pulse_until: Option<Duration>,
    hover_delay: Option<Duration>,
    collapse_delay: Option<Duration>,
    exited: bool,
}

impl Island {
    /// Configure hover enter and leave collapse delays cleanly while preserving `Default` identity.
    pub fn set_interaction_delays(&mut self, hover_delay: Duration, collapse_delay: Duration) {
        self.hover_delay = Some(hover_delay);
        self.collapse_delay = Some(collapse_delay);
    }

    /// Opt-in duration for the real-time release check. Normal launches use 25 minutes.
    pub fn five_minute_test() -> Self {
        Self {
            short_focus: true,
            ..Self::default()
        }
    }

    pub fn hover_pending(&self) -> bool {
        self.interaction.deadline().is_some()
    }

    pub fn pinned(&self) -> bool {
        self.interaction == Interaction::Pinned
    }

    /// Preserve the playing track underneath an active, visible completion.
    pub fn completion_media(&self) -> Option<&Media> {
        if matches!(self.view(), View::Complete(_)) {
            self.media.as_ref()
        } else {
            None
        }
    }

    /// Current snapshot of cards, system telemetry, shelf, and scratchpad state.
    pub fn details(&self) -> Details<'_> {
        Details {
            card: self.card,
            privacy: self.privacy,
            timeline: self.timeline,
            power: self.power,
            audio: &self.audio,
            brightness: self.brightness,
            stats: self.stats,
            shelf: &self.shelf,
            shelf_revision: self.shelf_revision,
            shelf_drag_over: self.shelf_drag_over,
            note: &self.note,
            note_editing: self.note_editing,
            caret: self.caret,
            media_pulse: self.pulse_until.is_some(),
        }
    }

    /// Timer deadlines precede input. A pointer reversal cancels an uncommitted
    /// hover even when the host delivers the edge late.
    pub fn dispatch(&mut self, clock: &impl Clock, event: Event) -> Option<CompletionId> {
        if self.exited {
            return None;
        }
        let now = clock.now().max(self.now);
        self.now = now;
        self.timer.reconcile(now);
        if self.visibility.until.is_some_and(|until| now >= until) {
            self.visibility.until = None;
        }
        if self.hud.is_some_and(|(_, until)| now >= until) {
            self.hud = None;
        }
        if self.pulse_until.is_some_and(|until| now >= until) {
            self.pulse_until = None;
        }

        match event {
            Event::MediaChanged(media) => {
                if media.is_none() {
                    self.timeline = None;
                    self.pulse_until = None;
                }
                self.media = media;
            }
            Event::MediaPulse => {
                if matches!(self.view(), View::Music(_) | View::MusicAndFocus(..)) {
                    self.pulse_until = Some(now + Duration::from_millis(2400));
                }
            }
            Event::TimelineChanged(timeline) => {
                self.timeline = if self.media.is_some() { timeline } else { None };
            }
            Event::AudioChanged { status, notify } => {
                if notify && !self.visibility.suppressed() && !self.interaction.expanded() {
                    self.hud = Some((
                        HudKind::Volume {
                            percent: status.volume.min(100),
                            muted: status.muted,
                        },
                        now + HUD_DURATION,
                    ));
                }
                self.audio = status;
            }
            Event::BrightnessChanged { percent, notify } => {
                if notify
                    && let Some(pct) = percent
                    && !self.visibility.suppressed()
                    && !self.interaction.expanded()
                {
                    self.hud = Some((
                        HudKind::Brightness {
                            percent: pct.min(100),
                        },
                        now + HUD_DURATION,
                    ));
                }
                self.brightness = percent.map(|p| p.min(100));
            }
            Event::PowerChanged { status, notify } => {
                if notify
                    && status.known
                    && !self.visibility.suppressed()
                    && !self.interaction.expanded()
                {
                    self.hud = Some((
                        HudKind::Power {
                            percent: status.percent,
                            charging: status.charging,
                            ac: status.ac,
                        },
                        now + HUD_DURATION,
                    ));
                }
                self.power = status;
            }
            Event::PrivacyChanged(privacy) => self.privacy = privacy,
            Event::StatsChanged(stats) => self.stats = stats,
            Event::SelectCard(card) if !self.visibility.suppressed() => {
                self.card = card;
                if card != Card::Note {
                    self.note_editing = false;
                }
            }
            Event::ShelfDrag(dragging) if !self.visibility.suppressed() => {
                self.shelf_drag_over = dragging;
                if dragging {
                    self.pulse_until = None;
                } else if matches!(self.hud, Some((HudKind::ShelfDrop { .. }, _))) {
                    self.hud = None;
                }
            }
            Event::ShelfDrop(items) if !self.visibility.suppressed() => {
                self.shelf_drag_over = false;
                if matches!(self.hud, Some((HudKind::ShelfDrop { .. }, _))) {
                    self.hud = None;
                }
                let mut added = false;
                for item in items {
                    if self.shelf.len() >= SHELF_CAP {
                        break;
                    }
                    if !self
                        .shelf
                        .iter()
                        .any(|existing| existing.path.eq_ignore_ascii_case(&item.path))
                    {
                        self.shelf.push(item);
                        added = true;
                    }
                }
                if added {
                    self.shelf_revision = self.shelf_revision.wrapping_add(1);
                    self.card = Card::Shelf;
                    self.note_editing = false;
                    self.interaction = Interaction::Pinned;
                }
            }
            Event::ShelfRemove(idx) if !self.visibility.suppressed() => {
                if idx < self.shelf.len() {
                    self.shelf.remove(idx);
                    self.shelf_revision = self.shelf_revision.wrapping_add(1);
                }
            }
            Event::ShelfClear => {
                self.shelf.clear();
                self.shelf_revision = self.shelf_revision.wrapping_add(1);
            }
            Event::NoteFocus(editing) if !self.visibility.suppressed() => {
                self.note_editing = editing && self.pinned() && self.card == Card::Note;
            }
            Event::NoteEdit(edit) if !self.visibility.suppressed() => {
                if self.interaction.expanded() && self.card == Card::Note {
                    self.edit_note(edit);
                }
            }
            Event::Hide => {
                self.visibility.hidden = true;
                self.visibility.until = None;
            }
            Event::HideForTenMinutes => {
                self.visibility.hidden = false;
                self.visibility.until = Some(now + Duration::from_secs(10 * 60));
            }
            Event::Show => {
                self.visibility.hidden = false;
                self.visibility.until = None;
            }
            Event::Locked(locked) => {
                self.visibility.locked = locked;
                if locked {
                    self.shelf.clear();
                    self.shelf_revision = self.shelf_revision.wrapping_add(1);
                    self.note.clear();
                    self.caret = 0;
                    self.shelf_drag_over = false;
                    self.note_editing = false;
                    self.privacy = PrivacyStatus::default();
                    self.hud = None;
                }
            }
            Event::FullScreen(full_screen) => self.visibility.full_screen = full_screen,
            Event::Exit => {
                *self = Self {
                    exited: true,
                    ..Self::default()
                };
                return None;
            }
            Event::Timer(action) if !self.visibility.suppressed() => self.timer.apply(now, action),
            Event::Pointer(pointer) if !self.visibility.suppressed() => {
                self.interaction.apply_with(
                    now,
                    pointer,
                    self.hover_delay.unwrap_or(interaction::DEFAULT_ENTER),
                    self.collapse_delay.unwrap_or(interaction::DEFAULT_LEAVE),
                );
            }
            Event::SelectCard(_)
            | Event::ShelfDrag(_)
            | Event::ShelfDrop(_)
            | Event::ShelfRemove(_)
            | Event::NoteFocus(_)
            | Event::NoteEdit(_)
            | Event::Timer(_)
            | Event::Pointer(_)
            | Event::Tick
            | Event::Wake => {}
        }

        if self.visibility.suppressed() {
            self.pulse_until = None;
            self.interaction = Interaction::Compact;
            self.card = Card::Activity;
            self.hud = None;
            self.shelf_drag_over = false;
            self.note_editing = false;
            return None;
        }
        self.interaction.reconcile(now);
        if !self.interaction.expanded() {
            self.card = Card::Activity;
            self.note_editing = false;
        } else {
            self.hud = None;
            self.pulse_until = None;
        }
        if self.timer.completion(now).is_some() {
            self.note_editing = false;
            self.pulse_until = None;
            self.shelf_drag_over = false;
        }
        self.timer.reveal(now)
    }

    fn edit_note(&mut self, edit: NoteEdit) {
        use NoteEdit::*;
        let i = self.caret;
        let left = self.note[..i]
            .char_indices()
            .next_back()
            .map_or(0, |(p, _)| p);
        let right = self.note[i..]
            .chars()
            .next()
            .map_or(i, |c| i + c.len_utf8());
        match edit {
            Clear => {
                self.note.clear();
                self.caret = 0;
            }
            Replace(text) => {
                self.note.clear();
                self.caret = 0;
                self.edit_note(Paste(text));
            }
            Paste(text) => {
                for c in text.chars().filter(|c| *c == '\n' || !c.is_control()) {
                    if self.note.len() + c.len_utf8() > NOTE_CAP {
                        break;
                    }
                    self.note.insert(self.caret, c);
                    self.caret += c.len_utf8();
                }
            }
            _ if !self.note_editing => {}
            Left => self.caret = left,
            Right => self.caret = right,
            Home => self.caret = 0,
            End => self.caret = self.note.len(),
            Backspace => {
                self.note.drain(left..i);
                self.caret = left;
            }
            Delete => {
                self.note.drain(i..right);
            }
            Insert(c) if !c.is_control() && self.note.len() + c.len_utf8() <= NOTE_CAP => {
                self.note.insert(i, c);
                self.caret += c.len_utf8();
            }
            NewLine if self.note.len() < NOTE_CAP => {
                self.note.insert(i, '\n');
                self.caret += 1;
            }
            _ => {}
        }
    }

    /// Pure selection. A renderer can borrow the same view repeatedly without
    /// consuming an alert, advancing time or cloning track metadata.
    pub fn view(&self) -> View<'_> {
        if self.exited || self.visibility.suppressed() {
            return View::Hidden;
        }
        if let Some(completion) = self.timer.completion(self.now) {
            return View::Complete(completion);
        }
        let media = self.media.as_ref();
        let focus = self.timer.countdown(self.now);
        if self.interaction.expanded() {
            use TimerAction::*;
            let actions: &[TimerAction] = match focus {
                None if self.short_focus => &[StartFive],
                None => &[Start],
                Some(countdown) if countdown.paused => &[Resume, Cancel],
                Some(_) => &[Pause, Cancel],
            };
            return View::Expanded {
                media,
                focus,
                actions,
            };
        }
        if self.shelf_drag_over {
            return View::Hud(HudKind::ShelfDrop {
                count: self.shelf.len(),
            });
        }
        if let Some((kind, _)) = self.hud {
            return View::Hud(kind);
        }
        match (media, focus) {
            (None, None) => View::Idle,
            (Some(track), None) => View::Music(track),
            (None, Some(timer)) => View::Focus(timer),
            (Some(track), Some(timer)) => View::MusicAndFocus(track, timer),
        }
    }

    /// Absolute elapsed time for the next core event. Idle wall-clock formatting
    /// belongs to the host, which can combine its own deadline with this one.
    pub fn next_deadline(&self) -> Option<Duration> {
        // Detail can settle on the next input while a completion covers it.
        let detail = match self.timer.completion(self.now) {
            Some(_) => None,
            None => self.interaction.deadline(),
        };
        let hud = if self.timer.completion(self.now).is_some() || self.interaction.expanded() {
            None
        } else {
            self.hud.map(|(_, until)| until)
        };
        [
            self.visibility.until,
            self.pulse_until,
            detail,
            hud,
            self.timer
                .next_deadline(self.now, !self.visibility.suppressed()),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

#[cfg(test)]
mod tests;
