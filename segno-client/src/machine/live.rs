//! Playback position anchor for smooth UI progress bar interpolation.

use super::Steady;

/// The position at one moment. While `running`, it moves on with the steady clock up to `duration_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    pub position_ms: u64,
    pub at: Steady,
    pub running: bool,
    pub duration_ms: u64,
}

impl Anchor {
    pub fn position(&self, now: Steady) -> u64 {
        let moved = if self.running { now.since(self.at) } else { 0 };
        let position = self.position_ms.saturating_add(moved);
        // A song without a known length has no end to stop at.
        if self.duration_ms == 0 { position } else { position.min(self.duration_ms) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_runs_from_the_arrival_and_stops_at_the_end() {
        let anchor = Anchor { position_ms: 4_000, at: Steady(50_000), running: true, duration_ms: 10_000 };
        assert_eq!(anchor.position(Steady(50_000)), 4_000);
        assert_eq!(anchor.position(Steady(52_500)), 6_500);
        assert_eq!(anchor.position(Steady(90_000)), 10_000);
        assert_eq!(Anchor { running: false, ..anchor }.position(Steady(90_000)), 4_000);
    }
}
