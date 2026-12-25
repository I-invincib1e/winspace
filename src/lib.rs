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

/// Callbacks transfer owned snapshots. A missing session clears only the media row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    MediaChanged(Option<Media>),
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
    timer: Timer,
    visibility: Visibility,
    interaction: Interaction,
    exited: bool,
}

impl Island {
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

        match event {
            Event::MediaChanged(media) => self.media = media,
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
            Event::Locked(locked) => self.visibility.locked = locked,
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
                self.interaction.apply(now, pointer)
            }
            Event::Timer(_) | Event::Pointer(_) | Event::Tick | Event::Wake => {}
        }

        if self.visibility.suppressed() {
            self.interaction = Interaction::Compact;
            return None;
        }
        self.interaction.reconcile(now);
        self.timer.reveal(now)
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
        [
            self.visibility.until,
            detail,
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
