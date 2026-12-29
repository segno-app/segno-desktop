//! The push connection: connecting, reconnecting, polling meanwhile, signed out (REQ-SES-04, 06 to 08; §11.1, §11.3).

use super::Steady;

const FIRST_RETRY_MS: u64 = 1_000;
const LONGEST_RETRY_MS: u64 = 60_000;
/// A shorter interruption is not shown.
const SHOW_AFTER_MS: u64 = 5_000;
/// A connection attempt that says nothing is given up after this time.
const ATTEMPT_MS: u64 = 15_000;
const POLL_QUEUES_MS: u64 = 60_000;
const POLL_PAGE_MS: u64 = 300_000;
/// The push channel's "signed out" (§11.1).
const CLOSED_SIGNED_OUT: u16 = 1008;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The app starts, or the user presses Try Again.
    Connect,
    /// `hello` arrived.
    Hello { heartbeat_ms: u64 },
    /// A ping or an event arrived.
    Heard,
    /// The connection ended or could not be made. `code` is the close code, if there was one.
    Closed { code: Option<u16>, why: Why },
    /// The computer woke, or the network came back.
    Woke,
    /// Segno refused the token on any request.
    Unauthorized,
    /// The moment of `next_time` has come.
    Time,
}

/// Why Segno cannot be reached, for the text on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    NoAnswer,
    /// It answers, but with a server error.
    ServerError,
    /// It refuses this app because the versions do not fit (REQ-SES-09).
    WrongVersion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Opens a new push connection. An older one is dropped, and nothing it still says counts.
    Open,
    /// Drops the connection or the attempt.
    Drop,
    PollQueues,
    PollPage,
    Show(Connection),
}

/// What the app shows about the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Connecting,
    Online,
    /// It was online and is trying again. The pages stay usable.
    Reconnecting,
    /// Never online since the start. The app offers Try Again.
    Unreachable(Why),
    SignedOut,
}

#[derive(Debug)]
enum State {
    Idle,
    Opening { until: Steady },
    Up { heartbeat_ms: u64, heard: Steady },
    Waiting { until: Steady },
    SignedOut,
}

#[derive(Debug)]
pub struct Link {
    state: State,
    shown: Connection,
    /// Attempts that failed since the connection was last up.
    failed: u32,
    was_up: bool,
    /// Why the last attempt failed.
    why: Why,
    /// Set while the connection is down.
    down: Option<Down>,
    random: u64,
}

#[derive(Debug, Clone, Copy)]
struct Down {
    since: Steady,
    queues_at: Steady,
    page_at: Steady,
}

fn after(now: Steady, ms: u64) -> Steady {
    Steady(now.0 + ms)
}

impl Link {
    /// `seed` spreads the retries of several devices. The same seed gives the same times again.
    pub fn new(seed: u64) -> Self {
        Self {
            state: State::Idle,
            shown: Connection::Connecting,
            failed: 0,
            was_up: false,
            why: Why::NoAnswer,
            down: None,
            random: seed | 1,
        }
    }

    pub fn is_up(&self) -> bool {
        matches!(self.state, State::Up { .. })
    }

    /// Ends an active connection whose server advertised incompatible `apiVersions` (REQ-SES-09).
    /// Transitions immediately to `Connection::Unreachable(Why::WrongVersion)` without background retries
    /// until the user explicitly tries again (`Event::Connect`).
    pub fn incompatible(&mut self) -> Vec<Effect> {
        let mut effects = vec![Effect::Drop];
        self.state = State::Idle;
        self.was_up = false;
        self.down = None;
        self.why = Why::WrongVersion;
        let next = Connection::Unreachable(Why::WrongVersion);
        if next != self.shown {
            self.shown = next;
            effects.push(Effect::Show(next));
        }
        effects
    }

    pub fn handle(&mut self, now: Steady, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        if matches!(self.state, State::SignedOut) {
            return effects;
        }
        match event {
            Event::Connect | Event::Woke => {
                self.failed = 0;
                self.open(now, &mut effects);
            }
            Event::Hello { heartbeat_ms } => {
                if matches!(self.state, State::Opening { .. }) {
                    self.state = State::Up { heartbeat_ms, heard: now };
                    self.failed = 0;
                    self.down = None;
                    // The page is read again after an outage; the live view comes by itself (§7.9.3).
                    if std::mem::replace(&mut self.was_up, true) {
                        effects.push(Effect::PollPage);
                    }
                }
            }
            Event::Heard => {
                if let State::Up { heard, .. } = &mut self.state {
                    *heard = now;
                }
            }
            Event::Closed { code: Some(CLOSED_SIGNED_OUT), .. } | Event::Unauthorized => {
                self.state = State::SignedOut;
                effects.push(Effect::Drop);
            }
            Event::Closed { why, .. } => {
                if matches!(self.state, State::Opening { .. } | State::Up { .. }) {
                    self.wait(now, why);
                }
            }
            Event::Time => self.time(now, &mut effects),
        }
        if !matches!(self.state, State::SignedOut) {
            self.poll(now, &mut effects);
        }
        self.show(now, &mut effects);
        effects
    }

    fn open(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        self.go_down(now);
        self.state = State::Opening { until: after(now, ATTEMPT_MS) };
        effects.push(Effect::Open);
    }

    fn time(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        match self.state {
            State::Opening { until } if now >= until => {
                effects.push(Effect::Drop);
                self.wait(now, Why::NoAnswer);
            }
            State::Up { heartbeat_ms, heard } if now >= after(heard, 2 * heartbeat_ms) => {
                effects.push(Effect::Drop);
                self.wait(now, Why::NoAnswer);
            }
            State::Waiting { until } if now >= until => self.open(now, effects),
            _ => {}
        }
    }

    /// Runs with every event: one that comes just as a poll falls due must not make it skip.
    fn poll(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        if let (true, Some(down)) = (self.was_up, &mut self.down) {
            if now >= down.queues_at {
                down.queues_at = after(now, POLL_QUEUES_MS);
                effects.push(Effect::PollQueues);
            }
            if now >= down.page_at {
                down.page_at = after(now, POLL_PAGE_MS);
                effects.push(Effect::PollPage);
            }
        }
    }

    fn wait(&mut self, now: Steady, why: Why) {
        self.go_down(now);
        let longest = (FIRST_RETRY_MS << self.failed.min(6)).min(LONGEST_RETRY_MS);
        self.failed += 1;
        // Between three quarters and the whole time.
        let ms = longest - self.next_random() % (longest / 4);
        self.state = State::Waiting { until: after(now, ms) };
        self.why = why;
    }

    fn go_down(&mut self, now: Steady) {
        self.down.get_or_insert(Down {
            since: now,
            queues_at: after(now, POLL_QUEUES_MS),
            page_at: after(now, POLL_PAGE_MS),
        });
    }

    fn show(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        let connection = match (&self.state, &self.down) {
            (State::SignedOut, _) => Connection::SignedOut,
            (State::Up { .. }, _) => Connection::Online,
            (_, Some(down)) if self.was_up && now >= after(down.since, SHOW_AFTER_MS) => {
                Connection::Reconnecting
            }
            _ if self.was_up => self.shown,
            _ if self.failed > 0 => Connection::Unreachable(self.why),
            _ => Connection::Connecting,
        };
        if connection != self.shown {
            self.shown = connection;
            effects.push(Effect::Show(connection));
        }
    }

    pub fn next_time(&self, now: Steady) -> Option<Steady> {
        let state = match self.state {
            State::Idle | State::SignedOut => return None,
            State::Opening { until } | State::Waiting { until } => until,
            State::Up { heartbeat_ms, heard } => after(heard, 2 * heartbeat_ms),
        };
        let down = self.down.filter(|_| self.was_up);
        let others = down
            .into_iter()
            .flat_map(|down| [down.queues_at, down.page_at, after(down.since, SHOW_AFTER_MS)]);
        others.filter(|time| *time > now).chain([state]).min()
    }

    /// xorshift: good enough to keep devices from retrying in step.
    fn next_random(&mut self) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEAT: u64 = 25_000;

    /// Runs the link on a simulated clock and keeps what it did.
    struct Run {
        link: Link,
        now: Steady,
        wake: Option<Steady>,
        done: Vec<(u64, Effect)>,
    }

    impl Run {
        fn new(seed: u64) -> Self {
            Self { link: Link::new(seed), now: Steady(0), wake: None, done: Vec::new() }
        }

        fn send(&mut self, event: Event) {
            for effect in self.link.handle(self.now, event) {
                self.done.push((self.now.0, effect));
            }
            self.wake = self.link.next_time(self.now);
        }

        /// Lets time pass; every attempt fails when `fail` is set.
        fn pass(&mut self, ms: u64, fail: bool) {
            let end = self.now.0 + ms;
            while let Some(time) = self.wake.filter(|time| time.0 <= end) {
                assert!(time > self.now, "a wake-up in the past would spin");
                self.now = time;
                let before = self.done.len();
                self.send(Event::Time);
                if fail && self.done[before..].iter().any(|(_, effect)| *effect == Effect::Open) {
                    self.now.0 += 1;
                    self.send(Event::Closed { code: None, why: Why::NoAnswer });
                }
            }
            self.now.0 = self.now.0.max(end);
        }

        fn online() -> Self {
            let mut run = Self::new(7);
            run.send(Event::Connect);
            run.send(Event::Hello { heartbeat_ms: BEAT });
            run.done.clear();
            run
        }

        fn times(&self, wanted: &Effect) -> Vec<u64> {
            self.done.iter().filter(|(_, effect)| effect == wanted).map(|(time, _)| *time).collect()
        }

        fn shown(&self) -> Vec<(u64, Connection)> {
            let show = |(time, effect): &(u64, Effect)| match effect {
                Effect::Show(connection) => Some((*time, *connection)),
                _ => None,
            };
            self.done.iter().filter_map(show).collect()
        }
    }

    #[test]
    fn first_connection() {
        let mut run = Run::new(7);
        run.send(Event::Connect);
        run.send(Event::Hello { heartbeat_ms: BEAT });
        assert_eq!(run.done, [(0, Effect::Open), (0, Effect::Show(Connection::Online))]);
    }

    #[test]
    fn retries_double_to_a_minute() {
        let mut run = Run::online();
        run.send(Event::Closed { code: Some(1001), why: Why::NoAnswer });
        run.pass(400_000, true);
        let times = run.times(&Effect::Open);
        let mut last = 0;
        for (time, longest) in times.iter().zip([1, 2, 4, 8, 16, 32, 60, 60, 60]) {
            let waited = time - last;
            assert!((longest * 750..=longest * 1000 + 1).contains(&waited), "{waited} of {longest} s");
            last = *time;
        }
        assert!(times.len() >= 9);
    }

    #[test]
    fn devices_do_not_retry_in_step() {
        let first_retry = |seed| {
            let mut run = Run::new(seed);
            run.send(Event::Connect);
            run.send(Event::Closed { code: None, why: Why::NoAnswer });
            run.wake
        };
        assert_ne!(first_retry(1), first_retry(99));
    }

    #[test]
    fn a_short_interruption_is_not_shown() {
        let mut run = Run::online();
        run.send(Event::Closed { code: None, why: Why::NoAnswer });
        run.pass(1_500, false);
        run.send(Event::Hello { heartbeat_ms: BEAT });
        assert_eq!(run.shown(), []);
        assert_eq!(run.times(&Effect::PollPage).len(), 1, "what changed meanwhile is read");
    }

    #[test]
    fn a_longer_one_is_shown_after_5_s_and_polled() {
        let mut run = Run::online();
        run.send(Event::Closed { code: None, why: Why::NoAnswer });
        run.pass(310_000, true);
        assert_eq!(run.shown(), [(5_000, Connection::Reconnecting)]);
        assert_eq!(run.times(&Effect::PollQueues), [60_000, 120_000, 180_000, 240_000, 300_000]);
        assert_eq!(run.times(&Effect::PollPage), [300_000]);
    }

    #[test]
    fn a_poll_that_falls_due_during_another_event_is_not_lost() {
        let mut run = Run::online();
        run.send(Event::Closed { code: None, why: Why::NoAnswer });
        run.now = Steady(61_000);
        run.send(Event::Woke);
        assert_eq!(run.times(&Effect::PollQueues), [61_000]);
        run.pass(60_000, true);
        assert_eq!(run.times(&Effect::PollQueues), [61_000, 121_000]);
    }

    #[test]
    fn silence_counts_as_down() {
        let mut run = Run::online();
        run.pass(40_000, false);
        run.send(Event::Heard);
        run.pass(49_000, false);
        assert_eq!(run.done, []);
        run.pass(1_000, false);
        assert_eq!(run.done, [(90_000, Effect::Drop)]);
    }

    #[test]
    fn waking_connects_at_once() {
        let mut run = Run::online();
        run.send(Event::Closed { code: None, why: Why::NoAnswer });
        run.pass(100_000, true);
        run.done.clear();
        run.send(Event::Woke);
        assert_eq!(run.times(&Effect::Open), [100_000]);
        run.send(Event::Closed { code: None, why: Why::NoAnswer });
        assert!(run.wake.unwrap().since(run.now) <= FIRST_RETRY_MS, "and starts over with short waits");
    }

    #[test]
    fn an_attempt_that_hangs_is_given_up() {
        let mut run = Run::new(7);
        run.send(Event::Connect);
        run.pass(20_000, false);
        assert_eq!(run.times(&Effect::Drop), [15_000]);
        assert_eq!(run.shown(), [(15_000, Connection::Unreachable(Why::NoAnswer))]);
        assert_eq!(run.times(&Effect::Open).len(), 2);
    }

    #[test]
    fn unreachable_at_the_start_says_why_and_goes_on_trying() {
        let mut run = Run::new(7);
        run.send(Event::Connect);
        run.send(Event::Closed { code: None, why: Why::ServerError });
        assert_eq!(run.shown(), [(0, Connection::Unreachable(Why::ServerError))]);
        run.pass(1_000, false);
        assert_eq!(run.times(&Effect::Open).len(), 2);
        run.send(Event::Connect);
        assert_eq!(run.shown().last().unwrap().1, Connection::Connecting, "Try Again");
        assert_eq!(run.times(&Effect::PollQueues), [0; 0]);
    }

    #[test]
    fn signed_out_ends_everything() {
        for event in [Event::Closed { code: Some(1008), why: Why::NoAnswer }, Event::Unauthorized] {
            let mut run = Run::online();
            run.send(event);
            assert_eq!(run.done, [(0, Effect::Drop), (0, Effect::Show(Connection::SignedOut))]);
            run.send(Event::Woke);
            run.send(Event::Connect);
            assert_eq!((run.done.len(), run.wake), (2, None));
        }
    }
}
