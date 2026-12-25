use std::time::Duration;

const SESSION: Duration = Duration::from_secs(25 * 60);
const EXTENSION: Duration = Duration::from_secs(5 * 60);
const ALERT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompletionId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerAction {
    Start,
    StartFive,
    Pause,
    Resume,
    Cancel,
    Done(CompletionId),
    Extend(CompletionId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Countdown {
    /// Round up so a running timer never displays 00:00 before it expires.
    pub seconds: u64,
    /// The current interval keeps its length across pause and resume.
    pub total_seconds: u64,
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completion {
    Alert(CompletionId),
    Mark(CompletionId),
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Running {
        end: Duration,
    },
    Paused {
        remaining: Duration,
    },
    // The alert starts on first display, which can be much later than expiry.
    Pending,
    Complete {
        mark_at: Duration,
    },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Timer {
    phase: Phase,
    interval: Duration,
    completions: u64,
}

impl Timer {
    pub fn reconcile(&mut self, now: Duration) {
        if let Phase::Running { end } = self.phase
            && now >= end
        {
            self.completions += 1;
            self.phase = Phase::Pending;
        }
    }

    pub fn reveal(&mut self, now: Duration) -> Option<CompletionId> {
        if self.phase != Phase::Pending {
            return None;
        }
        self.phase = Phase::Complete {
            mark_at: now + ALERT,
        };
        Some(CompletionId(self.completions))
    }

    pub fn apply(&mut self, now: Duration, action: TimerAction) {
        use TimerAction::*;
        self.phase = match (self.phase, action) {
            (Phase::Idle, Start) => self.begin(now, SESSION),
            (Phase::Idle, StartFive) => self.begin(now, EXTENSION),
            (Phase::Running { end }, Pause) => Phase::Paused {
                remaining: end - now,
            },
            (Phase::Paused { remaining }, Resume) => Phase::Running {
                end: now + remaining,
            },
            (Phase::Running { .. } | Phase::Paused { .. }, Cancel) => Phase::Idle,
            (Phase::Complete { .. }, Done(id)) if id.0 == self.completions => Phase::Idle,
            (Phase::Complete { .. }, Extend(id)) if id.0 == self.completions => {
                self.begin(now, EXTENSION)
            }
            _ => self.phase,
        };
        if self.phase == Phase::Idle {
            self.interval = Duration::ZERO;
        }
    }

    fn begin(&mut self, now: Duration, interval: Duration) -> Phase {
        self.interval = interval;
        Phase::Running {
            end: now + interval,
        }
    }

    pub fn completion(self, now: Duration) -> Option<Completion> {
        let Phase::Complete { mark_at } = self.phase else {
            return None;
        };
        let id = CompletionId(self.completions);
        Some(if now < mark_at {
            Completion::Alert(id)
        } else {
            Completion::Mark(id)
        })
    }

    pub fn countdown(self, now: Duration) -> Option<Countdown> {
        let (remaining, paused) = match self.phase {
            Phase::Running { end } => (end - now, false),
            Phase::Paused { remaining } => (remaining, true),
            _ => return None,
        };
        let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0);
        Some(Countdown {
            seconds,
            total_seconds: self.interval.as_secs(),
            paused,
        })
    }

    pub fn next_deadline(self, now: Duration, visible: bool) -> Option<Duration> {
        match self.phase {
            Phase::Running { end } if visible => {
                let fraction = (end - now).subsec_nanos();
                let delay = if fraction == 0 {
                    Duration::from_secs(1)
                } else {
                    Duration::from_nanos(fraction.into())
                };
                Some(now + delay)
            }
            Phase::Running { end } => Some(end),
            Phase::Complete { mark_at } if visible && mark_at > now => Some(mark_at),
            _ => None,
        }
    }
}
