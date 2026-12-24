//! When Now Playing opens by itself (REQ-QUE-11).

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// So long without input, from the moment music plays.
const IN_FRONT: Duration = Duration::from_secs(60);
/// Behind other windows at most so long.
const BEHIND: Duration = Duration::from_secs(15);

pub struct Idle {
    in_front: Duration,
    behind: Duration,
    /// When it opens. Nothing while it may not.
    opens: Cell<Option<Instant>>,
    was_active: Cell<bool>,
}

/// How things stand.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    /// It is wanted, music plays, and it is not open yet.
    pub may: bool,
    /// The window is the one in front.
    pub active: bool,
    /// A dialog, a menu or a list is open over the window.
    pub busy: bool,
}

impl Idle {
    /// `after` instead of a minute, for tests.
    pub fn new(after: Option<Duration>) -> Self {
        let in_front = after.unwrap_or(IN_FRONT);
        Self { in_front, behind: in_front.min(BEHIND), opens: Cell::default(), was_active: Cell::new(true) }
    }

    fn wait(&self) -> Duration {
        if self.was_active.get() { self.in_front } else { self.behind }
    }

    /// A press, a key or the wheel.
    pub fn input(&self, at: Instant) {
        if self.opens.get().is_some() {
            self.opens.set(Some(at + self.wait()));
        }
    }

    /// Says whether it opens now. Asked every other second.
    pub fn is_due(&self, at: Instant, now: Now) -> bool {
        let turned = self.was_active.replace(now.active) != now.active;
        if !now.may {
            self.opens.set(None);
            return false;
        }
        let latest = at + self.wait();
        let opens = match self.opens.get() {
            Some(opens) if turned && !now.active => opens.min(latest),
            Some(opens) if !turned => opens,
            _ => latest,
        };
        let is_due = at >= opens;
        self.opens.set(match () {
            () if is_due && now.busy => Some(latest),
            () if is_due => None,
            () => Some(opens),
        });
        is_due && !now.busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYS: Now = Now { may: true, active: true, busy: false };

    /// Goes from second to second and gives the first one it opens in.
    fn opens(idle: &Idle, start: Instant, from: u64, to: u64, now: Now) -> Option<u64> {
        (from..=to).find(|second| idle.is_due(start + Duration::from_secs(*second), now))
    }

    #[test]
    fn a_minute_counts_from_the_music_on() {
        let (idle, start) = (Idle::new(None), Instant::now());
        assert_eq!(opens(&idle, start, 0, 100, Now { may: false, ..PLAYS }), None);
        assert_eq!(opens(&idle, start, 101, 300, PLAYS), Some(161));
    }

    #[test]
    fn input_begins_the_minute_again() {
        let (idle, start) = (Idle::new(None), Instant::now());
        assert_eq!(opens(&idle, start, 0, 50, PLAYS), None);
        idle.input(start + Duration::from_secs(50));
        assert_eq!(opens(&idle, start, 51, 300, PLAYS), Some(110));
    }

    #[test]
    fn behind_other_windows_it_takes_fifteen_seconds_at_most() {
        let behind = Now { active: false, ..PLAYS };
        for (left_at, expected) in [(10, 25), (55, 60)] {
            let (idle, start) = (Idle::new(None), Instant::now());
            assert_eq!(opens(&idle, start, 0, left_at - 1, PLAYS), None);
            assert_eq!(opens(&idle, start, left_at, 300, behind), Some(expected));
        }
        // Back in front, the whole minute again.
        let (idle, start) = (Idle::new(None), Instant::now());
        assert_eq!(opens(&idle, start, 0, 10, behind), None);
        assert_eq!(opens(&idle, start, 11, 300, PLAYS), Some(71));
    }

    #[test]
    fn it_does_not_open_under_a_menu() {
        let (idle, start) = (Idle::new(None), Instant::now());
        assert_eq!(opens(&idle, start, 0, 70, Now { busy: true, ..PLAYS }), None);
        assert_eq!(opens(&idle, start, 71, 300, PLAYS), Some(120));
    }
}
