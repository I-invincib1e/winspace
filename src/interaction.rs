use std::time::Duration;

pub(super) const DEFAULT_ENTER: Duration = Duration::from_millis(250);
pub(super) const DEFAULT_LEAVE: Duration = Duration::from_millis(400);

/// A click on a control dispatches that control's action instead of BodyClick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
    Enter,
    Leave,
    BodyClick,
    OutsideClick,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Interaction {
    #[default]
    Compact,
    ExpandingAt(Duration),
    Hovered,
    CollapsingAt(Duration),
    Pinned,
}

impl Interaction {
    #[allow(dead_code)]
    pub fn apply(&mut self, now: Duration, pointer: Pointer) {
        self.apply_with(now, pointer, DEFAULT_ENTER, DEFAULT_LEAVE);
    }

    pub fn apply_with(
        &mut self,
        now: Duration,
        pointer: Pointer,
        enter_delay: Duration,
        leave_delay: Duration,
    ) {
        use Pointer::*;
        *self = match (*self, pointer) {
            (Self::Compact, Enter) => Self::ExpandingAt(now + enter_delay),
            (Self::ExpandingAt(_), Leave) => Self::Compact,
            (Self::Hovered, Leave) => Self::CollapsingAt(now + leave_delay),
            (Self::CollapsingAt(_), Enter) => Self::Hovered,
            (Self::Pinned, BodyClick) | (_, OutsideClick) => Self::Compact,
            (_, BodyClick) => Self::Pinned,
            _ => *self,
        };
    }

    pub fn reconcile(&mut self, now: Duration) {
        *self = match *self {
            Self::ExpandingAt(at) if now >= at => Self::Hovered,
            Self::CollapsingAt(at) if now >= at => Self::Compact,
            _ => *self,
        };
    }

    pub fn expanded(self) -> bool {
        matches!(self, Self::Hovered | Self::CollapsingAt(_) | Self::Pinned)
    }

    pub fn deadline(self) -> Option<Duration> {
        match self {
            Self::ExpandingAt(at) | Self::CollapsingAt(at) => Some(at),
            _ => None,
        }
    }
}
