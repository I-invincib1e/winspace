use inv_island::{Card, Clock, Event, Island, NoteEdit, Pointer, SHELF_CAP, ShelfItem, View};

use super::media::{Intent, Key, Update};
use super::panel::{Action, Artwork, Panel};

#[derive(Clone, Copy)]
pub enum SystemChange {
    Lock,
    Unlock,
    Suspend,
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    VolumeMixer,
    Bluetooth,
}

#[cfg(feature = "assistant")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistantCommand {
    ToggleMic,
    ToggleScreen,
    FocusPrompt,
    EditPrompt(NoteEdit),
    Send,
    Approve,
    Deny,
}

pub enum Command {
    Media(Intent),
    Settings(SettingsPage),
    Edit,
    CopyNote(String),
    PasteNote,
    PasteFile,
    Reveal(ShelfItem),
    #[cfg(feature = "assistant")]
    Assistant(AssistantCommand),
}

pub struct Controller {
    pub appearance: super::skins::Snapshot,
    pub model: Island,
    pub key: Key,
    artwork: Artwork,
    locked: bool,
    suspended: bool,
    pub panel: Option<Panel>,
    pub focus: Option<usize>,
    keep_pin_on_blur: bool,
    cards: bool,
    settings_failed: bool,
    status: Option<&'static str>,
    high_surrogate: Option<u16>,
    #[cfg(feature = "assistant")]
    pub assistant_view: crate::assistant::AssistantView,
    #[cfg(feature = "assistant")]
    pub assistant_edits: Vec<NoteEdit>,
}

impl Controller {
    pub fn new() -> Self {
        let appearance = super::skins::Snapshot::default();
        let mut model = Island::default();
        model.set_interaction_delays(
            appearance.skin.hover_delay(),
            appearance.skin.collapse_delay(),
        );
        Self {
            appearance,
            model,
            key: Key::default(),
            artwork: Artwork::Placeholder,
            locked: false,
            suspended: false,
            panel: None,
            focus: None,
            keep_pin_on_blur: false,
            cards: false,
            settings_failed: false,
            status: None,
            high_surrogate: None,
            #[cfg(feature = "assistant")]
            assistant_view: crate::assistant::AssistantView::default(),
            #[cfg(feature = "assistant")]
            assistant_edits: Vec::new(),
        }
    }

    pub fn apply_skin_interaction(&mut self) {
        self.model.set_interaction_delays(
            self.appearance.skin.hover_delay(),
            self.appearance.skin.collapse_delay(),
        );
    }

    pub fn settings_failed(&self) -> bool {
        self.settings_failed
    }

    pub fn status_msg(&self) -> Option<&'static str> {
        self.status
    }

    #[allow(dead_code)]
    pub fn cards_enabled(&self) -> bool {
        self.cards
    }

    pub fn artwork(&self) -> Option<&Artwork> {
        self.appearance.skin.show_artwork.then_some(&self.artwork)
    }

    pub fn active_device(&self) -> Option<u8> {
        self.model
            .details()
            .audio
            .devices
            .iter()
            .take(3)
            .position(|d| d.active)
            .map(|idx| idx as u8)
    }

    pub fn configure(&mut self, cards: bool, diagnostic: bool) {
        self.cards = cards && !diagnostic;
        if diagnostic {
            self.model = Island::five_minute_test();
        }
        self.apply_skin_interaction();
    }

    fn showing_cards(&self) -> bool {
        self.cards && self.model.pinned() && matches!(self.model.view(), View::Expanded { .. })
    }

    pub fn on_card(&self, card: Card) -> bool {
        self.showing_cards() && self.model.details().card == card
    }

    pub fn editing(&self) -> bool {
        #[cfg(feature = "assistant")]
        let assistant_editing = self.on_card(Card::Assistant) && self.assistant_view.editing_prompt;
        #[cfg(not(feature = "assistant"))]
        let assistant_editing = false;
        self.focus.is_some()
            && ((self.on_card(Card::Note) && self.model.details().note_editing)
                || assistant_editing)
    }

    pub fn input_char(&mut self, clock: &impl Clock, unit: u16) {
        if !self.editing() {
            return;
        }
        if (0xd800..=0xdbff).contains(&unit) {
            self.high_surrogate = Some(unit);
            return;
        }
        let high = self.high_surrogate.take();
        let edit = match unit {
            8 => NoteEdit::Backspace,
            13 => NoteEdit::NewLine,
            0..=31 => return,
            _ => {
                let code = match (high, unit) {
                    (Some(h), 0xdc00..=0xdfff) => {
                        0x10000 + ((h as u32 - 0xd800) << 10) + (unit as u32 - 0xdc00)
                    }
                    _ => unit as u32,
                };
                let Some(c) = char::from_u32(code) else {
                    return;
                };
                NoteEdit::Insert(c)
            }
        };
        self.edit(clock, edit);
    }

    pub fn edit(&mut self, clock: &impl Clock, edit: NoteEdit) {
        if self.on_card(Card::Note) {
            self.status = None;
            self.model.dispatch(clock, Event::NoteEdit(edit));
        } else {
            #[cfg(feature = "assistant")]
            if self.on_card(Card::Assistant) {
                self.status = None;
                self.assistant_edits.push(edit);
            }
        }
    }

    pub fn feedback(&mut self, card: Card, msg: &'static str) {
        if self.on_card(card) {
            self.status = Some(msg);
        }
    }

    pub fn can_drop(&self) -> bool {
        self.cards
            && !matches!(self.model.view(), View::Hidden | View::Complete(_))
            && self.model.details().shelf.len() < SHELF_CAP
    }

    pub fn stage(&mut self, clock: &impl Clock, item: ShelfItem) -> bool {
        if !self.can_drop() {
            return false;
        }
        let revision = self.model.details().shelf_revision;
        self.model.dispatch(clock, Event::ShelfDrop(vec![item]));
        let added = self.model.details().shelf_revision != revision;
        self.status = (!added).then_some("Already staged");
        added
    }

    // Session lock and suspend may overlap. Sample full screen before
    // clearing the last gate so an expired timer only alerts when visible.
    pub fn lifecycle(&mut self, clock: &impl Clock, change: SystemChange, full_screen: bool) {
        use SystemChange::*;
        match change {
            Lock => self.locked = true,
            Unlock => self.locked = false,
            Suspend => self.suspended = true,
            Resume => self.suspended = false,
        }
        let hidden = self.locked || self.suspended;
        if hidden {
            self.model.dispatch(clock, Event::Locked(true));
        }
        self.model.dispatch(clock, Event::FullScreen(full_screen));
        if matches!(change, Resume) {
            self.model.dispatch(clock, Event::Wake);
        }
        if !hidden {
            self.model.dispatch(clock, Event::Locked(false));
        }
    }

    pub fn receive(&mut self, clock: &impl Clock, update: Update) {
        match update {
            Update::Snapshot(key, media) => {
                if self.key != key || media.is_none() {
                    self.artwork = Artwork::Placeholder;
                }
                self.key = key;
                self.model.dispatch(clock, Event::MediaChanged(media));
            }
            Update::Cover(key, pixels) if self.key == key => {
                self.artwork = Artwork::Cover(pixels);
            }
            Update::Cover(..) => {}
        }
    }

    pub fn receive_live(&mut self, clock: &impl Clock, update: Update) {
        let pulse = self.cards
            && match (&update, self.model.view()) {
                (
                    Update::Snapshot(_, Some(m)),
                    View::Music(prev) | View::MusicAndFocus(prev, _),
                ) => {
                    m.title != prev.title || m.artist != prev.artist || m.playback != prev.playback
                }
                (Update::Snapshot(_, Some(_)), View::Idle | View::Focus(_)) => true,
                _ => false,
            };
        self.receive(clock, update);
        if pulse {
            self.model.dispatch(clock, Event::MediaPulse);
        }
    }

    pub fn refresh_liquid_state(&mut self) {
        self.apply_skin_interaction();
        if !self.showing_cards() {
            self.settings_failed = false;
            self.status = None;
        }
        if !self.model.details().note_editing {
            #[cfg(feature = "assistant")]
            let keep_surrogate =
                self.on_card(Card::Assistant) && self.assistant_view.editing_prompt;
            #[cfg(not(feature = "assistant"))]
            let keep_surrogate = false;
            if !keep_surrogate {
                self.high_surrogate = None;
            }
        }
        if matches!(self.model.view(), View::Hidden) {
            self.focus = None;
        }
    }

    pub fn refresh(&mut self, time: &str) {
        self.refresh_liquid_state();
        let artwork = self
            .appearance
            .skin
            .show_artwork
            .then(|| self.artwork.clone());
        let view = self.model.view();
        #[cfg(feature = "assistant")]
        let next = if self.showing_cards() && self.model.details().card == Card::Assistant {
            Some(Panel::assistant_panel(
                &self.model.details(),
                &self.assistant_view,
                self.status,
            ))
        } else if self.cards {
            Panel::workspace(
                view,
                &self.model.details(),
                self.model.pinned(),
                artwork,
                time,
                self.settings_failed,
                self.status,
            )
        } else {
            Panel::build(view, artwork, time)
        };
        #[cfg(not(feature = "assistant"))]
        let next = if self.cards {
            Panel::workspace(
                view,
                &self.model.details(),
                self.model.pinned(),
                artwork,
                time,
                self.settings_failed,
                self.status,
            )
        } else {
            Panel::build(view, artwork, time)
        };
        if let Some(index) = self.focus {
            let previous = self.selected();
            self.focus = next.as_ref().and_then(|panel| {
                // A session can appear or disappear above a focused timer row.
                // Retain the action before falling back to a toggle's position.
                if let Some(same) = panel
                    .buttons
                    .iter()
                    .position(|b| b.enabled && Some(b.action) == previous)
                {
                    Some(same)
                } else if panel.buttons.get(index).is_some_and(|b| b.enabled) {
                    Some(index)
                } else {
                    panel.tab(None, false)
                }
            });
        }
        self.panel = next;
    }

    pub fn enter_keyboard(&mut self, clock: &impl Clock) {
        if self.focus.is_none() {
            self.keep_pin_on_blur = self.model.pinned();
        }
        self.model.dispatch(clock, Event::Show);
        if !self.model.pinned() {
            self.model
                .dispatch(clock, Event::Pointer(Pointer::BodyClick));
        }
        self.refresh("");
        self.focus = self.panel.as_ref().and_then(|panel| panel.tab(None, false));
    }

    pub fn enter_keyboard_liquid(&mut self, clock: &impl Clock) {
        if self.focus.is_none() {
            self.keep_pin_on_blur = self.model.pinned();
        }
        self.model.dispatch(clock, Event::Show);
        if !self.model.pinned() {
            self.model
                .dispatch(clock, Event::Pointer(Pointer::BodyClick));
        }
        self.refresh_liquid_state();
        self.panel = None;
        self.focus = (!matches!(self.model.view(), View::Hidden)).then_some(0);
    }

    pub fn dismiss(&mut self, clock: &impl Clock) {
        self.keep_pin_on_blur = false;
        self.focus = None;
        self.model
            .dispatch(clock, Event::Pointer(Pointer::OutsideClick));
    }

    pub fn blur(&mut self, clock: &impl Clock) {
        self.model.dispatch(clock, Event::NoteFocus(false));
        // UI Automation may acquire focus briefly before Invoke. A user's
        // existing pin belongs to the pointer, not the temporary focus.
        if self.keep_pin_on_blur {
            self.keep_pin_on_blur = false;
            self.focus = None;
        } else {
            self.dismiss(clock);
        }
    }

    pub fn finish_note(&mut self, clock: &impl Clock) -> bool {
        if self.keep_pin_on_blur {
            self.blur(clock);
            true
        } else {
            self.model.dispatch(clock, Event::NoteFocus(false));
            false
        }
    }

    pub fn tab(&mut self, backwards: bool) {
        if let Some(panel) = &self.panel {
            self.focus = panel.tab(self.focus, backwards);
        }
    }

    pub fn selected(&self) -> Option<Action> {
        let button = self.panel.as_ref()?.buttons.get(self.focus?)?;
        button.enabled.then_some(button.action)
    }

    pub fn activate(&mut self, clock: &impl Clock, action: Action) -> Option<Command> {
        if !self.panel.as_ref().is_some_and(|panel| {
            panel
                .buttons
                .iter()
                .any(|button| button.enabled && button.action == action)
        }) {
            return None;
        }
        self.dispatch_action(clock, action)
    }

    pub fn activate_liquid(&mut self, clock: &impl Clock, action: Action) -> Option<Command> {
        let dismiss = matches!(action, Action::Timer(inv_island::TimerAction::Done(_)))
            && !self.model.pinned();
        let command = self.dispatch_action(clock, action);
        // The completed bubble owned the hover. Don't reopen the player underneath it.
        if dismiss && !matches!(self.model.view(), View::Complete(_)) {
            self.model
                .dispatch(clock, Event::Pointer(Pointer::OutsideClick));
        }
        command
    }

    fn dispatch_action(&mut self, clock: &impl Clock, action: Action) -> Option<Command> {
        match action {
            Action::Timer(action) => {
                self.model.dispatch(clock, Event::Timer(action));
                None
            }
            Action::Media(command) => Some(Command::Media(Intent {
                generation: self.key.generation,
                command,
            })),
            Action::Card(card) if self.showing_cards() => {
                self.settings_failed = false;
                self.status = None;
                self.model.dispatch(clock, Event::SelectCard(card));
                None
            }
            Action::Jump(card) if self.cards && !self.model.pinned() => {
                self.model
                    .dispatch(clock, Event::Pointer(Pointer::BodyClick));
                self.model.dispatch(clock, Event::SelectCard(card));
                None
            }
            Action::ShelfPaste if self.on_card(Card::Shelf) => Some(Command::PasteFile),
            Action::ShelfReveal(i, _) if self.on_card(Card::Shelf) => self
                .model
                .details()
                .shelf
                .get(i as usize)
                .cloned()
                .map(Command::Reveal),
            Action::ShelfRemove(i, _) if self.on_card(Card::Shelf) => {
                self.status = None;
                self.model.dispatch(clock, Event::ShelfRemove(i as usize));
                None
            }
            Action::ShelfClear if self.on_card(Card::Shelf) => {
                self.status = None;
                self.model.dispatch(clock, Event::ShelfClear);
                None
            }
            Action::NoteEditFocus if self.on_card(Card::Note) => {
                self.status = None;
                Some(Command::Edit)
            }
            Action::NotePaste if self.on_card(Card::Note) => Some(Command::PasteNote),
            Action::NoteCopy if self.on_card(Card::Note) => {
                Some(Command::CopyNote(self.model.details().note.to_owned()))
            }
            Action::NoteClear if self.on_card(Card::Note) => {
                self.edit(clock, NoteEdit::Clear);
                None
            }
            Action::HideTen if self.showing_cards() => {
                self.keep_pin_on_blur = false;
                self.focus = None;
                self.model.dispatch(clock, Event::HideForTenMinutes);
                None
            }
            Action::OpenMixer | Action::OpenBluetooth
                if self.showing_cards() && self.model.details().card == Card::Controls =>
            {
                Some(Command::Settings(if action == Action::OpenMixer {
                    SettingsPage::VolumeMixer
                } else {
                    SettingsPage::Bluetooth
                }))
            }
            #[cfg(feature = "assistant")]
            Action::AssistantMic if self.on_card(Card::Assistant) => {
                Some(Command::Assistant(AssistantCommand::ToggleMic))
            }
            #[cfg(feature = "assistant")]
            Action::AssistantToggleScreen if self.on_card(Card::Assistant) => {
                Some(Command::Assistant(AssistantCommand::ToggleScreen))
            }
            #[cfg(feature = "assistant")]
            Action::AssistantPromptFocus if self.on_card(Card::Assistant) => {
                self.status = None;
                Some(Command::Assistant(AssistantCommand::FocusPrompt))
            }
            #[cfg(feature = "assistant")]
            Action::AssistantSend if self.on_card(Card::Assistant) => {
                Some(Command::Assistant(AssistantCommand::Send))
            }
            #[cfg(feature = "assistant")]
            Action::AssistantApprove if self.on_card(Card::Assistant) => {
                Some(Command::Assistant(AssistantCommand::Approve))
            }
            #[cfg(feature = "assistant")]
            Action::AssistantDeny if self.on_card(Card::Assistant) => {
                Some(Command::Assistant(AssistantCommand::Deny))
            }
            // Layout experiments without a live adapter have no authority
            // to alter the system, touch files or access the clipboard.
            _ => None,
        }
    }

    pub fn settings_result(&mut self, clock: &impl Clock, accepted: bool) {
        if self.showing_cards() && self.model.details().card == Card::Controls {
            self.settings_failed = !accepted;
            if accepted {
                self.dismiss(clock);
            }
        }
    }

    pub fn idle(&self) -> bool {
        self.model.view() == View::Idle
    }
}
