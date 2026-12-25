use inv_island::{Clock, Event, Island, Pointer, View};

use super::media::{Intent, Key, Update};
use super::panel::{Action, Artwork, Panel};

#[derive(Clone, Copy)]
pub enum SystemChange {
    Lock,
    Unlock,
    Suspend,
    Resume,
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
}

impl Controller {
    pub fn new() -> Self {
        let model = Island::default();
        Self {
            appearance: super::skins::Snapshot::default(),
            model,
            key: Key::default(),
            artwork: Artwork::Placeholder,
            locked: false,
            suspended: false,
            panel: None,
            focus: None,
            keep_pin_on_blur: false,
        }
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

    pub fn refresh(&mut self, time: &str) {
        let artwork = self
            .appearance
            .skin
            .show_artwork
            .then(|| self.artwork.clone());
        let next = Panel::build(self.model.view(), artwork, time);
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

    pub fn dismiss(&mut self, clock: &impl Clock) {
        self.keep_pin_on_blur = false;
        self.focus = None;
        self.model
            .dispatch(clock, Event::Pointer(Pointer::OutsideClick));
    }

    pub fn blur(&mut self, clock: &impl Clock) {
        // UI Automation may acquire focus briefly before Invoke. A user's
        // existing pin belongs to the pointer, not the temporary focus.
        if self.keep_pin_on_blur {
            self.keep_pin_on_blur = false;
            self.focus = None;
        } else {
            self.dismiss(clock);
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

    pub fn activate(&mut self, clock: &impl Clock, action: Action) -> Option<Intent> {
        if !self.panel.as_ref().is_some_and(|panel| {
            panel
                .buttons
                .iter()
                .any(|button| button.enabled && button.action == action)
        }) {
            return None;
        }
        match action {
            Action::Timer(action) => {
                self.model.dispatch(clock, Event::Timer(action));
                None
            }
            Action::Media(command) => Some(Intent {
                generation: self.key.generation,
                command,
            }),
        }
    }

    pub fn idle(&self) -> bool {
        self.model.view() == View::Idle
    }
}
