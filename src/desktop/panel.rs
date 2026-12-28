use inv_island::{
    Card, Completion, Countdown, Details, HudKind, Media, Playback, TimerAction, Transport, View,
};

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
    Card(Card),
    HideTen,
    Seek,
    Volume,
    Mute,
    Brightness,
    OutputDevice(u8),
    OpenMixer,
    OpenBluetooth,
    ShelfReveal(u8),
    ShelfRemove(u8),
    ShelfClear,
    NoteEditFocus,
    NotePaste,
    NoteCopy,
    NoteClear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Title,
    Body,
    Muted,
    Status,
    Caption,
    NoteBody,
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
    Volume { muted: bool, level: u8 },
    Brightness,
    Power { charging: bool },
    Shelf,
    PrivacyDot(u32),
    Wave(bool),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slider {
    pub bounds: Bounds,
    pub fill: u16,
    pub accent: bool,
    pub thumb: bool,
    pub action: Option<Action>,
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
            Action::Card(Card::Activity) => "Show Activity card",
            Action::Card(Card::Controls) => "Show Controls card",
            Action::Card(Card::Shelf) => "Show File Shelf card",
            Action::Card(Card::Note) => "Show Quick Note card",
            Action::HideTen => "Hide island for 10 minutes",
            Action::Seek => "Media playback progress",
            Action::Volume => "Master output volume",
            Action::Mute => "Toggle audio mute",
            Action::Brightness => "Display brightness",
            Action::OutputDevice(_) => "Select audio output device",
            Action::OpenMixer => "Open Windows Volume Mixer",
            Action::OpenBluetooth => "Open Windows Bluetooth settings",
            Action::ShelfReveal(_) => "Reveal or drag staged file",
            Action::ShelfRemove(_) => "Remove file from shelf",
            Action::ShelfClear => "Clear all staged files",
            Action::NoteEditFocus => "Edit quick note",
            Action::NotePaste => "Paste clipboard into note",
            Action::NoteCopy => "Copy note to clipboard",
            Action::NoteClear => "Clear quick note",
        }
    }

    pub fn has_caption(self) -> bool {
        !matches!(
            self.action,
            Action::Media(_)
                | Action::Seek
                | Action::Volume
                | Action::Brightness
                | Action::Mute
                | Action::OutputDevice(_)
                | Action::ShelfReveal(_)
                | Action::NoteEditFocus
        )
    }

    pub fn is_slider(self) -> bool {
        matches!(
            self.action,
            Action::Seek | Action::Volume | Action::Brightness
        )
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
            Action::Card(Card::Activity) => "Activity",
            Action::Card(Card::Controls) => "Controls",
            Action::Card(Card::Shelf) => "Shelf",
            Action::Card(Card::Note) => "Note",
            Action::HideTen => "Hide 10 min",
            Action::OpenMixer => "Volume mixer",
            Action::OpenBluetooth => "Bluetooth",
            Action::ShelfRemove(_) => "x",
            Action::ShelfClear => "Clear shelf",
            Action::NotePaste => "Paste",
            Action::NoteCopy => "Copy",
            Action::NoteClear => "Clear",
            _ => "",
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
    pub sliders: Vec<Slider>,
    pub artwork: Option<Artwork>,
    pub artwork_bounds: Option<Bounds>,
    pub divider: bool,
    pub divider_y: i32,
    pub active_card: Card,
    pub active_device: Option<u8>,
}

fn digits(timer: Countdown) -> String {
    format!("{:02}:{:02}", timer.seconds / 60, timer.seconds % 60)
}

fn clock_ms(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn truncate_name(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    let mut out: String = value.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn toggle(media: &Media) -> Transport {
    match media.playback {
        Playback::Playing => Transport::Pause,
        Playback::Paused => Transport::Play,
    }
}

impl Panel {
    pub(super) fn new(width: i32, height: i32) -> Self {
        Self {
            size: Size { width, height },
            labels: Vec::new(),
            buttons: Vec::new(),
            sliders: Vec::new(),
            artwork: None,
            artwork_bounds: None,
            divider: false,
            divider_y: 77,
            active_card: Card::Activity,
            active_device: None,
        }
    }

    fn label(&mut self, bounds: Bounds, text: impl Into<String>, font: Font) {
        self.labels.push(Label {
            bounds,
            text: text.into(),
            font,
        });
    }

    fn button(&mut self, bounds: Bounds, action: Action, enabled: bool) {
        self.buttons.push(Button {
            bounds,
            action,
            enabled,
        });
    }

    fn timer_button(&mut self, bounds: Bounds, action: TimerAction) {
        self.button(bounds, Action::Timer(action), true);
    }

    fn media_button(&mut self, bounds: Bounds, media: &Media, command: Transport) {
        self.button(
            bounds,
            Action::Media(command),
            media.controls().any(|available| command == available),
        );
    }

    fn slider(
        &mut self,
        bounds: Bounds,
        fill: u16,
        accent: bool,
        thumb: bool,
        action: Option<Action>,
    ) {
        self.sliders.push(Slider {
            bounds,
            fill: fill.min(1000),
            accent,
            thumb,
            action,
        });
    }

    fn append_privacy_dots(&mut self, details: Option<&Details<'_>>) {
        let Some(d) = details else { return };
        let count = i32::from(d.privacy.camera) + i32::from(d.privacy.mic);
        if count == 0 {
            return;
        }
        let base_w = self.size.width;
        let extra = count * 11 + 6;
        self.size.width = base_w + extra;
        let mut x = base_w + 2;
        let y = (self.size.height - 8) / 2;
        if d.privacy.camera {
            self.label(
                Bounds(x, y, 8, 8),
                "",
                Font::Symbol(Symbol::PrivacyDot(0x4ade80)),
            );
            x += 11;
        }
        if d.privacy.mic {
            self.label(
                Bounds(x, y, 8, 8),
                "",
                Font::Symbol(Symbol::PrivacyDot(0xfbbf24)),
            );
        }
    }

    fn append_card_tabs(&mut self, y: i32, height: i32) {
        for (i, card) in [Card::Activity, Card::Controls, Card::Shelf, Card::Note]
            .into_iter()
            .enumerate()
        {
            self.button(
                Bounds(16 + i as i32 * 86, y, 82, height),
                Action::Card(card),
                true,
            );
        }
    }

    pub fn build(view: View<'_>, artwork: Option<Artwork>, time: &str) -> Option<Self> {
        Self::build_with(view, None, artwork, time, None)
    }

    // The live pilot only exposes actions with a Windows handler. Keep the
    // extended layouts separate until their data sources and input are ready.
    fn card_footer(&mut self, card: Card) {
        let y = self.size.height;
        self.size.height += 44;
        self.active_card = card;
        self.button(Bounds(18, y, 100, 30), Action::Card(Card::Activity), true);
        self.button(Bounds(124, y, 100, 30), Action::Card(Card::Controls), true);
        self.button(Bounds(242, y, 112, 30), Action::HideTen, true);
    }

    fn settings_row(&mut self, failed: bool) {
        let y = if self.divider { self.divider_y + 2 } else { 6 };
        self.label(
            Bounds(20, y + 1, 20, 20),
            "",
            Font::Symbol(Symbol::Wave(true)),
        );
        self.label(
            Bounds(48, y, 302, 22),
            if failed {
                "Couldn't open Windows Settings. Try again."
            } else {
                "Windows settings"
            },
            Font::Muted,
        );
        self.button(Bounds(18, y + 24, 165, 34), Action::OpenMixer, true);
        self.button(Bounds(189, y + 24, 165, 34), Action::OpenBluetooth, true);
    }

    pub fn build_with(
        view: View<'_>,
        details: Option<&Details<'_>>,
        artwork: Option<Artwork>,
        time: &str,
        cards: Option<(Card, bool)>,
    ) -> Option<Self> {
        use Font::{Body, Caption, Clock, Digits, Muted, NoteBody, Title};
        let panel = match view {
            View::Hidden => return None,
            View::Hud(kind) => match kind {
                HudKind::Volume { percent, muted } => {
                    let mut panel = Self::new(204, 36);
                    panel.label(
                        Bounds(12, 9, 18, 18),
                        "",
                        Font::Symbol(Symbol::Volume {
                            muted,
                            level: percent,
                        }),
                    );
                    panel.slider(
                        Bounds(38, 15, 114, 6),
                        u16::from(percent) * 10,
                        !muted,
                        false,
                        None,
                    );
                    let text = if muted {
                        "Muted".to_owned()
                    } else {
                        format!("{percent}%")
                    };
                    panel.label(Bounds(156, 0, 40, 36), text, Caption);
                    panel
                }
                HudKind::Brightness { percent } => {
                    let mut panel = Self::new(204, 36);
                    panel.label(Bounds(12, 9, 18, 18), "", Font::Symbol(Symbol::Brightness));
                    panel.slider(
                        Bounds(38, 15, 114, 6),
                        u16::from(percent) * 10,
                        true,
                        false,
                        None,
                    );
                    panel.label(Bounds(156, 0, 40, 36), format!("{percent}%"), Caption);
                    panel
                }
                HudKind::Power {
                    percent,
                    charging,
                    ac,
                } => {
                    let mut panel = Self::new(212, 36);
                    panel.label(
                        Bounds(12, 9, 18, 18),
                        "",
                        Font::Symbol(Symbol::Power {
                            charging: charging || ac,
                        }),
                    );
                    let label = match (percent, charging || ac) {
                        (Some(p), true) => format!("Charging {p}%"),
                        (Some(p), false) => format!("Battery {p}%"),
                        (None, true) => "On AC power".to_owned(),
                        (None, false) => "Battery".to_owned(),
                    };
                    panel.label(Bounds(38, 0, 162, 36), label, Body);
                    panel
                }
                HudKind::ShelfDrop { count } => {
                    let mut panel = Self::new(228, 44);
                    panel.label(Bounds(14, 13, 18, 18), "", Font::Symbol(Symbol::Shelf));
                    let msg = if count == 0 {
                        "Drop to stage on Shelf".to_owned()
                    } else {
                        format!("Drop to add ({count} staged)")
                    };
                    panel.label(Bounds(40, 0, 176, 44), msg, Body);
                    panel
                }
            },
            View::Idle => {
                let mut panel = Self::new(96, 28);
                panel.label(Bounds(12, 5, 18, 18), "", Font::Symbol(Symbol::Signal));
                panel.label(Bounds(33, 0, 53, 28), time, Clock);
                panel.append_privacy_dots(details);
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
                panel.append_privacy_dots(details);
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
                panel.append_privacy_dots(details);
                panel
            }
            View::Expanded {
                media,
                focus,
                actions,
            } => {
                let active_card = details.map_or(Card::Activity, |d| d.card);
                match active_card {
                    Card::Activity => {
                        let has_extras = details.is_some();
                        let mut panel = Self::new(372, if media.is_some() { 144 } else { 76 });
                        panel.active_card = Card::Activity;
                        let mut y = 20;
                        if let Some(media) = media {
                            panel.artwork = artwork;
                            panel.divider = true;
                            if has_extras {
                                panel.artwork_bounds = Some(Bounds(16, 10, 48, 48));
                                panel.divider_y = 77;
                                y = 82;
                                let title_y = if media.artist.is_some() { 10 } else { 20 };
                                let left = if panel.artwork.is_some() { 76 } else { 21 };
                                panel.label(
                                    Bounds(left, title_y, 222 - left, 22),
                                    &media.title,
                                    Title,
                                );
                                if let Some(artist) = &media.artist {
                                    panel.label(Bounds(left, 33, 222 - left, 18), artist, Muted);
                                }
                                panel.media_button(
                                    Bounds(226, 12, 36, 36),
                                    media,
                                    Transport::Previous,
                                );
                                panel.media_button(Bounds(268, 10, 40, 40), media, toggle(media));
                                panel.media_button(Bounds(314, 12, 36, 36), media, Transport::Next);
                                if let Some(tl) = details.and_then(|d| d.timeline)
                                    && tl.duration_ms > 0
                                {
                                    let fill = ((tl.position_ms.min(tl.duration_ms) * 1000)
                                        / tl.duration_ms)
                                        as u16;
                                    panel.slider(
                                        Bounds(16, 61, 250, 10),
                                        fill,
                                        true,
                                        tl.seekable,
                                        tl.seekable.then_some(Action::Seek),
                                    );
                                    if tl.seekable {
                                        panel.button(Bounds(16, 58, 250, 16), Action::Seek, true);
                                    }
                                    panel.label(
                                        Bounds(272, 58, 84, 16),
                                        format!(
                                            "{} / {}",
                                            clock_ms(tl.position_ms),
                                            clock_ms(tl.duration_ms)
                                        ),
                                        Caption,
                                    );
                                } else {
                                    let badge = match details.map(|d| d.privacy) {
                                        Some(p) if p.camera && p.mic => "Cam & Mic active",
                                        Some(p) if p.camera => "Camera active",
                                        Some(p) if p.mic => "Microphone active",
                                        _ => "",
                                    };
                                    if !badge.is_empty() {
                                        panel.label(Bounds(76, 57, 150, 16), badge, Caption);
                                    }
                                }
                            } else {
                                panel.artwork_bounds = Some(Bounds(16, 14, 52, 52));
                                y = 91;
                                let title_y = if media.artist.is_some() { 17 } else { 27 };
                                let left = if panel.artwork.is_some() { 80 } else { 21 };
                                panel.label(
                                    Bounds(left, title_y, 222 - left, 25),
                                    &media.title,
                                    Title,
                                );
                                if let Some(artist) = &media.artist {
                                    panel.label(Bounds(left, 42, 222 - left, 21), artist, Muted);
                                }
                                panel.media_button(
                                    Bounds(226, 22, 36, 36),
                                    media,
                                    Transport::Previous,
                                );
                                panel.media_button(Bounds(268, 20, 40, 40), media, toggle(media));
                                panel.media_button(Bounds(314, 22, 36, 36), media, Transport::Next);
                            }
                        } else if has_extras {
                            y = 9;
                        }
                        if let Some((Card::Controls, failed)) = cards {
                            panel.settings_row(failed);
                            panel.card_footer(Card::Controls);
                            return Some(panel);
                        }
                        let sym_h = if has_extras { 32 } else { 34 };
                        panel.label(
                            Bounds(21, y + 1, sym_h, sym_h),
                            "",
                            Font::Symbol(Symbol::Timer(focus)),
                        );
                        if has_extras {
                            if let Some(timer) = focus {
                                panel.label(
                                    Bounds(60, y - 2, 96, 16),
                                    if timer.paused { "Paused" } else { "Focus" },
                                    Muted,
                                );
                                panel.label(
                                    Bounds(60, y + 12, 96, 22),
                                    digits(timer),
                                    Font::Countdown,
                                );
                            } else {
                                panel.label(Bounds(60, y, 102, 32), "Focus", Title);
                            }
                            for &action in actions {
                                let bounds = match action {
                                    TimerAction::Start | TimerAction::StartFive => {
                                        Bounds(184, y, 118, 32)
                                    }
                                    TimerAction::Cancel => Bounds(250, y, 56, 32),
                                    _ => Bounds(164, y, 80, 32),
                                };
                                panel.timer_button(bounds, action);
                            }
                            panel.button(Bounds(312, y, 44, 32), Action::HideTen, true);
                            panel.append_card_tabs(if media.is_some() { 119 } else { 49 }, 19);
                        } else {
                            if let Some(timer) = focus {
                                panel.label(
                                    Bounds(66, y - 3, 100, 18),
                                    if timer.paused { "Paused" } else { "Focus" },
                                    Muted,
                                );
                                panel.label(
                                    Bounds(66, y + 14, 100, 25),
                                    digits(timer),
                                    Font::Countdown,
                                );
                            } else {
                                panel.label(Bounds(66, y, 148, 36), "Focus timer", Title);
                            }
                            for &action in actions {
                                let bounds = match action {
                                    TimerAction::Start | TimerAction::StartFive => {
                                        Bounds(220, y, 132, 36)
                                    }
                                    TimerAction::Cancel => Bounds(274, y, 78, 36),
                                    _ => Bounds(174, y, 91, 36),
                                };
                                panel.timer_button(bounds, action);
                            }
                        }
                        if cards.is_some() {
                            panel.card_footer(Card::Activity);
                        }
                        panel
                    }
                    Card::Controls => {
                        let d = details.expect("Controls card requires Details");
                        let mut panel = Self::new(372, 192);
                        panel.active_card = Card::Controls;
                        // Volume slider + mute toggle
                        panel.button(Bounds(16, 14, 28, 28), Action::Mute, d.audio.available);
                        panel.label(
                            Bounds(21, 19, 18, 18),
                            "",
                            Font::Symbol(Symbol::Volume {
                                muted: d.audio.muted,
                                level: d.audio.volume,
                            }),
                        );
                        panel.slider(
                            Bounds(52, 23, 258, 10),
                            u16::from(d.audio.volume) * 10,
                            !d.audio.muted && d.audio.available,
                            d.audio.available,
                            d.audio.available.then_some(Action::Volume),
                        );
                        panel.button(Bounds(52, 18, 258, 20), Action::Volume, d.audio.available);
                        panel.label(
                            Bounds(316, 14, 42, 28),
                            if d.audio.muted {
                                "Mute".to_owned()
                            } else if d.audio.available {
                                format!("{}%", d.audio.volume)
                            } else {
                                "N/A".to_owned()
                            },
                            Caption,
                        );
                        // Brightness slider
                        panel.label(Bounds(21, 52, 18, 18), "", Font::Symbol(Symbol::Brightness));
                        let b_val = d.brightness.unwrap_or(0);
                        panel.slider(
                            Bounds(52, 56, 258, 10),
                            u16::from(b_val) * 10,
                            d.brightness.is_some(),
                            d.brightness.is_some(),
                            d.brightness.map(|_| Action::Brightness),
                        );
                        panel.button(
                            Bounds(52, 51, 258, 20),
                            Action::Brightness,
                            d.brightness.is_some(),
                        );
                        panel.label(
                            Bounds(316, 47, 42, 28),
                            d.brightness
                                .map_or_else(|| "N/A".to_owned(), |b| format!("{b}%")),
                            Caption,
                        );
                        // Audio Output device switcher (up to 3 endpoints)
                        if d.audio.devices.is_empty() {
                            panel.label(
                                Bounds(16, 84, 340, 22),
                                "No audio output devices",
                                Caption,
                            );
                        } else {
                            let shown = d.audio.devices.len().min(3);
                            let chip_w = (340 - (shown as i32 - 1) * 6) / shown as i32;
                            for (idx, dev) in d.audio.devices.iter().take(3).enumerate() {
                                let x = 16 + idx as i32 * (chip_w + 6);
                                let bounds = Bounds(x, 82, chip_w, 26);
                                panel.button(bounds, Action::OutputDevice(idx as u8), true);
                                if dev.active {
                                    panel.active_device = Some(idx as u8);
                                }
                                panel.label(
                                    Bounds(x + 6, 82, chip_w - 12, 26),
                                    truncate_name(&dev.name, 14),
                                    Caption,
                                );
                            }
                        }
                        // System telemetry & shortcuts
                        panel.button(Bounds(16, 118, 66, 26), Action::OpenMixer, true);
                        panel.button(Bounds(88, 118, 86, 26), Action::OpenBluetooth, true);
                        let bat = match (
                            d.power.known,
                            d.power.percent,
                            d.power.charging || d.power.ac,
                        ) {
                            (true, Some(p), true) => format!(" · {p}% AC"),
                            (true, Some(p), false) => format!(" · {p}%"),
                            _ => String::new(),
                        };
                        let ram = format!("{:.1}G", f32::from(d.stats.ram_used_tenths_gb) / 10.0);
                        panel.label(
                            Bounds(182, 118, 174, 26),
                            format!("CPU {}% · RAM {ram}{bat}", d.stats.cpu_pct),
                            Caption,
                        );
                        panel.divider = true;
                        panel.divider_y = 154;
                        panel.append_card_tabs(162, 20);
                        panel
                    }
                    Card::Shelf => {
                        let d = details.expect("Shelf card requires Details");
                        let mut panel = Self::new(372, 178);
                        panel.active_card = Card::Shelf;
                        if d.shelf.is_empty() {
                            panel.label(Bounds(164, 24, 44, 34), "", Font::Symbol(Symbol::Shelf));
                            panel.label(
                                Bounds(24, 64, 324, 24),
                                "Drag files here from Explorer",
                                Body,
                            );
                            panel.label(
                                Bounds(24, 90, 324, 20),
                                "Drag a chip out to another app · Wiped on lock",
                                Caption,
                            );
                        } else {
                            for (i, item) in d.shelf.iter().take(8).enumerate() {
                                let col = (i % 2) as i32;
                                let row = (i / 2) as i32;
                                let x = 16 + col * 174;
                                let y = 12 + row * 26;
                                panel.button(
                                    Bounds(x, y, 142, 22),
                                    Action::ShelfReveal(i as u8),
                                    true,
                                );
                                panel.label(
                                    Bounds(x + 6, y, 130, 22),
                                    format!(
                                        "{} · {}",
                                        truncate_name(&item.name, 11),
                                        format_bytes(item.size_bytes)
                                    ),
                                    Caption,
                                );
                                panel.button(
                                    Bounds(x + 144, y, 22, 22),
                                    Action::ShelfRemove(i as u8),
                                    true,
                                );
                            }
                            panel.button(Bounds(274, 118, 82, 22), Action::ShelfClear, true);
                        }
                        panel.divider = true;
                        panel.divider_y = 144;
                        panel.append_card_tabs(150, 20);
                        panel
                    }
                    Card::Note => {
                        let d = details.expect("Note card requires Details");
                        let mut panel = Self::new(372, 178);
                        panel.active_card = Card::Note;
                        panel.button(Bounds(16, 12, 340, 92), Action::NoteEditFocus, true);
                        let body = if d.note.is_empty() && !d.note_editing {
                            "Click here to jot a quick note...".to_owned()
                        } else if d.note_editing {
                            format!("{}|", d.note)
                        } else {
                            d.note.to_owned()
                        };
                        panel.label(Bounds(24, 18, 324, 80), body, NoteBody);
                        panel.button(Bounds(16, 112, 66, 24), Action::NotePaste, true);
                        panel.button(
                            Bounds(88, 112, 66, 24),
                            Action::NoteCopy,
                            !d.note.is_empty(),
                        );
                        panel.button(
                            Bounds(160, 112, 66, 24),
                            Action::NoteClear,
                            !d.note.is_empty(),
                        );
                        panel.label(
                            Bounds(234, 112, 122, 24),
                            if d.note_editing {
                                "Typing · Esc done"
                            } else {
                                "Ephemeral memory"
                            },
                            Caption,
                        );
                        panel.divider = true;
                        panel.divider_y = 144;
                        panel.append_card_tabs(150, 20);
                        panel
                    }
                }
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
