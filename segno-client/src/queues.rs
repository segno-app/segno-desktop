//! When the list of earlier queues is read again, so that a menu can show it at once (REQ-QUE-05).

use crate::machine::Steady;

/// Events that come together cause one reading.
const WAIT_MS: u64 = 500;
const AGAIN_MS: u64 = 10_000;

#[derive(Debug, Default)]
pub struct Queues {
    /// Of the list that was read last.
    etag: Option<String>,
    due: Option<Steady>,
    reading: bool,
}

impl Queues {
    /// Whatever happened meanwhile, no event may tell it.
    pub fn connected(&mut self, now: Steady) {
        self.due = Some(now);
    }

    pub fn changed(&mut self, now: Steady) {
        self.due.get_or_insert(Steady(now.0 + WAIT_MS));
    }

    /// When the list is to be read.
    pub fn due(&self) -> Option<Steady> {
        self.due.filter(|_| !self.reading)
    }

    /// Whether to read now, and the `ETag` of what is known.
    pub fn read(&mut self, now: Steady) -> Option<Option<String>> {
        self.due().filter(|due| *due <= now)?;
        self.due = None;
        self.reading = true;
        Some(self.etag.clone())
    }

    pub fn answered(&mut self, etag: Option<String>) {
        self.reading = false;
        self.etag = etag;
    }

    pub fn failed(&mut self, now: Steady) {
        self.reading = false;
        self.due = Some(Steady(now.0 + AGAIN_MS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_that_come_together_cause_one_reading() {
        let mut queues = Queues::default();
        assert_eq!(queues.read(Steady(0)), None);
        queues.changed(Steady(1_000));
        queues.changed(Steady(1_400));
        assert_eq!(queues.read(Steady(1_499)), None);
        assert_eq!(queues.read(Steady(1_500)), Some(None));
        queues.answered(Some("a".into()));
        assert_eq!(queues.due(), None);
    }

    #[test]
    fn a_change_while_it_is_read_is_read_too() {
        let mut queues = Queues::default();
        queues.connected(Steady(0));
        assert_eq!(queues.read(Steady(0)), Some(None));
        queues.changed(Steady(10));
        assert_eq!(queues.read(Steady(900)), None, "never twice at a time");
        queues.answered(Some("a".into()));
        assert_eq!(queues.read(Steady(900)), Some(Some("a".into())));
    }

    #[test]
    fn a_failed_reading_is_tried_again() {
        let mut queues = Queues::default();
        queues.connected(Steady(0));
        queues.read(Steady(0));
        queues.failed(Steady(100));
        assert_eq!(queues.due(), Some(Steady(10_100)));
        queues.connected(Steady(200));
        assert_eq!(queues.due(), Some(Steady(200)), "a new connection does not wait");
    }
}
