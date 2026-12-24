//! The clocks of the computer, and what they and Segno's clock say about a sleep nobody announced.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::machine::Steady;

/// A difference between two clocks that counts as a gap.
const GAP_MS: u64 = 10_000;

/// Given to the core from outside, so a test can replace it (REQ-LIB-03).
pub trait Clock: Send + Sync {
    /// Never jumps, and also counts while the computer sleeps.
    fn steady(&self) -> Steady;
    /// Milliseconds since 1970, as the computer believes.
    fn wall_ms(&self) -> u64;
}

/// The computer's own clocks.
#[derive(Debug)]
pub struct SystemClock {
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    start: std::time::Instant,
}

// Only on Windows does it have something in it.
#[allow(clippy::derivable_impls)]
impl Default for SystemClock {
    fn default() -> Self {
        Self {
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            start: std::time::Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    /// Rust's `Instant` stands still on Linux and macOS while the computer sleeps. Linux's boot clock does not, and
    /// neither does the clock that macOS calls monotonic.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn steady(&self) -> Steady {
        use rustix::time::{ClockId, clock_gettime};
        #[cfg(target_os = "linux")]
        let time = clock_gettime(ClockId::Boottime);
        #[cfg(target_os = "macos")]
        let time = clock_gettime(ClockId::Monotonic);
        Steady(time.tv_sec.unsigned_abs() * 1000 + time.tv_nsec.unsigned_abs() / 1_000_000)
    }

    /// On Windows `Instant` goes on during a sleep.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn steady(&self) -> Steady {
        Steady(u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX))
    }

    fn wall_ms(&self) -> u64 {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    }
}

/// Notices that another clock ran ahead of the steady one: this computer stood still meanwhile.
///
/// A late answer only makes the difference smaller, so the largest one seen is the true one.
#[derive(Debug, Default)]
pub struct GapWatch {
    largest: Option<i128>,
}

impl GapWatch {
    /// Says whether there was a gap since the last time.
    pub fn observe(&mut self, steady: Steady, other_ms: u64) -> bool {
        let difference = i128::from(other_ms) - i128::from(steady.0);
        let largest = self.largest.unwrap_or(difference);
        self.largest = Some(largest.max(difference));
        difference - largest >= i128::from(GAP_MS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_machine_shows_against_segnos_clock() {
        let mut watch = GapWatch::default();
        assert!(!watch.observe(Steady(1_000), 501_000));
        assert!(!watch.observe(Steady(31_000), 531_000));
        assert!(watch.observe(Steady(31_500), 546_500), "Segno went on for 15 s, this computer did not");
        assert!(!watch.observe(Steady(32_000), 547_000), "only once");
    }

    #[test]
    fn late_answers_are_no_gap() {
        let mut watch = GapWatch::default();
        assert!(!watch.observe(Steady(1_000), 501_000));
        assert!(!watch.observe(Steady(30_000), 510_000), "20 s on the way");
        assert!(!watch.observe(Steady(31_000), 531_000));
    }

    #[test]
    fn the_steady_clock_moves_forward() {
        let clock = SystemClock::default();
        let first = clock.steady();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(clock.steady().since(first) >= 15);
    }
}
