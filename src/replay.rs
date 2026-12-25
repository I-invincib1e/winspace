use std::time::Duration;

use crate::{Clock, CompletionId, Event, Island};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FakeClock {
    now: Duration,
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        self.now
    }
}

impl FakeClock {
    pub fn advance(&mut self, by: Duration) {
        self.now += by;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub at: Duration,
    pub state: Island,
    pub revealed: Option<CompletionId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfOrder {
    pub previous: Duration,
    pub requested: Duration,
}

/// One frame per input, preserving order for equal timestamps. Include Tick
/// for scheduled callbacks or jump straight to Wake to simulate sleep.
pub fn replay(
    events: impl IntoIterator<Item = (Duration, Event)>,
) -> Result<Vec<Frame>, OutOfOrder> {
    let mut clock = FakeClock::default();
    let mut state = Island::default();
    let mut frames = Vec::new();
    for (at, event) in events {
        let elapsed = at.checked_sub(clock.now()).ok_or(OutOfOrder {
            previous: clock.now(),
            requested: at,
        })?;
        clock.advance(elapsed);
        let revealed = state.dispatch(&clock, event);
        frames.push(Frame {
            at,
            state: state.clone(),
            revealed,
        });
    }
    Ok(frames)
}
