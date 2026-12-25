use inv_island::{Completion, Countdown, Media, Playback, TimerAction, Transport, View};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds(pub i32, pub i32, pub i32, pub i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Media(Transport),
    Timer(TimerAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Title,
    Body,
    Muted,
    Status,
    Digits,
    Clock,
    Countdown,
    Symbol(Symbol),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    Signal,
    Timer(Option<Countdown>),
    Check,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub bounds: Bounds,
    pub text: String,
    pub font: Font,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Button {
    pub bounds: Bounds,
    pub action: Action,
    pub enabled: bool,
}

impl Button {
    pub fn name(self) -> &'static str {
        use TimerAction::*;
        match self.action {
            Action::Media(Transport::Previous) => "Previous track",
            Action::Media(Transport::Play) => "Play media",
            Action::Media(Transport::Pause) => "Pause media",
            Action::Media(Transport::Next) => "Next track",
            Action::Timer(Start) => "Start 25 minute focus timer",
            Action::Timer(StartFive) => "Start 5 minute focus timer",
            Action::Timer(Pause) => "Pause focus timer",
            Action::Timer(Resume) => "Resume focus timer",
            Action::Timer(Cancel) => "Cancel focus timer",
            Action::Timer(Done(_)) => "Dismiss focus completion",
            Action::Timer(Extend(_)) => "Extend focus by 5 minutes",
        }
    }

    pub fn caption(self) -> &'static str {
        use TimerAction::*;
        match self.action {
            Action::Media(_) => self.name(),
            Action::Timer(Start) => "Start 25 min",
            Action::Timer(StartFive) => "Start 5 min",
            Action::Timer(Pause) => "Pause",
            Action::Timer(Resume) => "Resume",
            Action::Timer(Cancel) => "Cancel",
            Action::Timer(Done(_)) => "Done",
            Action::Timer(Extend(_)) => "+5 min",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Artwork {
    Placeholder,
    Cover(super::media::Pixels),
}

/// The same positions, in DIPs, drive drawing, pointer hit testing and Tab order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    pub size: Size,
    pub labels: Vec<Label>,
    pub buttons: Vec<Button>,
    pub artwork: Option<Artwork>,
    pub divider: bool,
}

fn digits(timer: Countdown) -> String {
    format!("{:02}:{:02}", timer.seconds / 60, timer.seconds % 60)
}

fn toggle(media: &Media) -> Transport {
    match media.playback {
        Playback::Playing => Transport::Pause,
        Playback::Paused => Transport::Play,
    }
}

impl Panel {
    fn new(width: i32, height: i32) -> Self {
        Self {
            size: Size { width, height },
            labels: Vec::new(),
            buttons: Vec::new(),
            artwork: None,
            divider: false,
        }
    }

    fn label(&mut self, bounds: Bounds, text: impl Into<String>, font: Font) {
        self.labels.push(Label {
            bounds,
            text: text.into(),
            font,
        });
    }

    fn timer_button(&mut self, bounds: Bounds, action: TimerAction) {
        self.buttons.push(Button {
            bounds,
            action: Action::Timer(action),
            enabled: true,
        });
    }

    fn media_button(&mut self, bounds: Bounds, media: &Media, command: Transport) {
        self.buttons.push(Button {
            bounds,
            action: Action::Media(command),
            enabled: media.controls().any(|available| command == available),
        });
    }

    pub fn build(view: View<'_>, artwork: Option<Artwork>, time: &str) -> Option<Self> {
        use Font::{Body, Clock, Digits, Muted, Title};
        let panel = match view {
            View::Hidden => return None,
            View::Idle => {
                let mut panel = Self::new(96, 28);
                panel.label(Bounds(12, 5, 18, 18), "", Font::Symbol(Symbol::Signal));
                panel.label(Bounds(33, 0, 53, 28), time, Clock);
                panel
            }
            View::Music(media) | View::MusicAndFocus(media, _) => {
                let mut panel = Self::new(216, 36);
                panel.artwork = artwork;
                let mut toggle_x = 178;
                if let View::MusicAndFocus(_, timer) = view {
                    panel.size.width = 264;
                    toggle_x = 150;
                    panel.label(
                        Bounds(184, 10, 16, 16),
                        if timer.paused { "Focus paused" } else { "" },
                        Font::Symbol(Symbol::Timer(Some(timer))),
                    );
                    panel.label(Bounds(201, 0, 53, 36), digits(timer), Digits);
                }
                let left = if panel.artwork.is_some() { 40 } else { 16 };
                panel.label(Bounds(left, 0, toggle_x - left - 4, 36), &media.title, Body);
                panel.media_button(Bounds(toggle_x, 2, 32, 32), media, toggle(media));
                panel
            }
            View::Focus(timer) => {
                let mut panel = Self::new(144, 36);
                panel.label(
                    Bounds(37, 0, 44, 36),
                    if timer.paused { "Paused" } else { "Focus" },
                    Muted,
                );
                panel.label(Bounds(80, 0, 54, 36), digits(timer), Digits);
                panel.label(
                    Bounds(10, 8, 20, 20),
                    "",
                    Font::Symbol(Symbol::Timer(Some(timer))),
                );
                panel
            }
            View::Expanded {
                media,
                focus,
                actions,
            } => {
                let mut panel = Self::new(372, 76);
                let mut y = 20;
                if let Some(media) = media {
                    panel.size.height = 144;
                    panel.artwork = artwork;
                    panel.divider = true;
                    y = 91;
                    let title_y = if media.artist.is_some() { 17 } else { 27 };
                    let left = if panel.artwork.is_some() { 80 } else { 21 };
                    panel.label(Bounds(left, title_y, 222 - left, 25), &media.title, Title);
                    if let Some(artist) = &media.artist {
                        panel.label(Bounds(left, 42, 222 - left, 21), artist, Muted);
                    }
                    panel.media_button(Bounds(226, 22, 36, 36), media, Transport::Previous);
                    panel.media_button(Bounds(268, 20, 40, 40), media, toggle(media));
                    panel.media_button(Bounds(314, 22, 36, 36), media, Transport::Next);
                }
                panel.label(
                    Bounds(21, y + 1, 34, 34),
                    "",
                    Font::Symbol(Symbol::Timer(focus)),
                );
                if let Some(timer) = focus {
                    panel.label(
                        Bounds(66, y - 3, 100, 18),
                        if timer.paused { "Paused" } else { "Focus" },
                        Muted,
                    );
                    panel.label(Bounds(66, y + 14, 100, 25), digits(timer), Font::Countdown);
                } else {
                    panel.label(Bounds(66, y, 148, 36), "Focus timer", Title);
                }
                for &action in actions {
                    let bounds = match action {
                        TimerAction::Start | TimerAction::StartFive => Bounds(220, y, 132, 36),
                        TimerAction::Cancel => Bounds(274, y, 78, 36),
                        _ => Bounds(174, y, 91, 36),
                    };
                    panel.timer_button(bounds, action);
                }
                panel
            }
            View::Complete(Completion::Alert(id)) => {
                let mut panel = Self::new(264, 44);
                panel.label(Bounds(10, 14, 16, 16), "", Font::Symbol(Symbol::Check));
                panel.label(Bounds(31, 0, 86, 44), "Focus complete", Font::Status);
                panel.timer_button(Bounds(119, 7, 59, 30), TimerAction::Done(id));
                panel.timer_button(Bounds(184, 7, 70, 30), TimerAction::Extend(id));
                panel
            }
            View::Complete(Completion::Mark(id)) => {
                let mut panel = Self::new(96, 32);
                panel.label(Bounds(9, 7, 18, 18), "", Font::Symbol(Symbol::Check));
                panel.timer_button(Bounds(32, 4, 56, 24), TimerAction::Done(id));
                panel
            }
        };
        Some(panel)
    }

    pub fn tab(&self, current: Option<usize>, backwards: bool) -> Option<usize> {
        let count = self.buttons.len();
        (1..=count)
            .map(|step| {
                if backwards {
                    (current.unwrap_or(0) + count - step) % count
                } else {
                    (current.unwrap_or(count - 1) + step) % count
                }
            })
            .find(|&index| self.buttons[index].enabled)
    }
}
