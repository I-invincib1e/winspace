use std::time::Duration;

const ENTER: Duration = Duration::from_millis(250);
const LEAVE: Duration = Duration::from_millis(400);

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
    pub fn apply(&mut self, now: Duration, pointer: Pointer) {
        use Pointer::*;
        *self = match (*self, pointer) {
            (Self::Compact, Enter) => Self::ExpandingAt(now + ENTER),
            (Self::ExpandingAt(_), Leave) => Self::Compact,
            (Self::Hovered, Leave) => Self::CollapsingAt(now + LEAVE),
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
