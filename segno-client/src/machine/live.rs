//! The one accepted live view (REQ-CON-01, REQ-CON-02).

use std::sync::Arc;

use super::Steady;
use crate::api::{LiveView, Queue, QueueState};

/// Where a view came from. It decides which of two views is the newer one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The first view of a push connection. It counts whatever came before, so a restored Segno is followed too.
    Connected {
        event: u64,
    },
    Push {
        event: u64,
    },
    /// An answer to `GET /live`, as of the newest push event that was known when it was asked.
    Read {
        asked_after: u64,
    },
}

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

/// How long the last song of a queue stays while the DJ that follows does not start. Segno gives up after 6 s (§7.9.12).
const HOLD_MS: u64 = 10_000;

#[derive(Debug, Default)]
pub struct Live {
    accepted: Option<Accepted>,
    held: Option<Held>,
    /// The newest push event seen.
    event: u64,
}

#[derive(Debug)]
struct Accepted {
    view: Arc<LiveView>,
    arrived: Steady,
}

/// The end of a queue, still shown while Segno already has the DJ's queue, which does not sound yet (REQ-PLY-10).
#[derive(Debug)]
struct Held {
    /// The accepted view with the finished queue in it.
    view: Arc<LiveView>,
    anchor: Option<Anchor>,
    until: Steady,
}

impl Live {
    /// The view to show. Everything else goes by `view`.
    pub fn shown(&self) -> Option<&Arc<LiveView>> {
        self.held.as_ref().map(|held| &held.view).or(self.view())
    }

    /// The place to show, in the queue of `shown`.
    pub fn shown_anchor(&self) -> Option<Anchor> {
        self.held.as_ref().map_or_else(|| self.anchor(), |held| held.anchor)
    }

    /// Shows the accepted view again when its time has come. Says whether that changed something.
    pub fn let_go(&mut self, now: Steady, sounds_here: bool) -> bool {
        self.held.take_if(|held| sounds_here || now >= held.until).is_some()
    }

    pub fn next_time(&self) -> Option<Steady> {
        self.held.as_ref().map(|held| held.until)
    }

    /// The finished queue instead of the DJ's in this view, as long as that one does not play.
    fn hold(&self, now: Steady, view: &LiveView) -> Option<Held> {
        let (shown, offered) = (self.shown()?, view.queue.as_ref()?);
        let ended = shown.queue.as_ref().filter(|queue| queue.finished && queue.id != offered.id)?;
        let follows = shown.end_of_queue.as_ref()?;
        let waits =
            offered.station.as_ref() == Some(&follows.station_id) && offered.state != QueueState::Playing;
        waits.then(|| Held {
            view: Arc::new(LiveView {
                queue: Some(ended.clone()),
                end_of_queue: shown.end_of_queue.clone(),
                now_playing_album_id: shown.now_playing_album_id.clone(),
                ..view.clone()
            }),
            anchor: self.shown_anchor(),
            until: self.held.as_ref().map_or(Steady(now.0 + HOLD_MS), |held| held.until),
        })
    }

    pub fn view(&self) -> Option<&Arc<LiveView>> {
        self.accepted.as_ref().map(|accepted| &accepted.view)
    }

    pub fn queue(&self) -> Option<&Queue> {
        self.view()?.queue.as_ref()
    }

    /// The newest push event, to be named when `GET /live` is asked.
    pub fn event(&self) -> u64 {
        self.event
    }

    pub fn anchor(&self) -> Option<Anchor> {
        let accepted = self.accepted.as_ref()?;
        let queue = accepted.view.queue.as_ref()?;
        Some(Anchor {
            position_ms: queue.position_ms_at,
            at: accepted.arrived,
            running: queue.state == QueueState::Playing,
            duration_ms: queue.now.as_ref().map_or(0, |now| now.duration_ms),
        })
    }

    /// Takes the view, or drops it when a newer one was there already. Says whether it was taken.
    pub fn offer(&mut self, now: Steady, source: Source, view: LiveView) -> bool {
        let newer = match source {
            Source::Connected { .. } => true,
            Source::Push { event } => event >= self.event && !self.is_older_version(&view),
            Source::Read { asked_after } => asked_after >= self.event && !self.is_older_version(&view),
        };
        if let Source::Connected { event } = source {
            self.event = event;
        }
        if let Source::Push { event } = source {
            self.event = self.event.max(event);
        }
        if newer {
            let is_first = matches!(source, Source::Connected { .. });
            self.held = if is_first { None } else { self.hold(now, &view) };
            self.accepted = Some(Accepted { view: Arc::new(view), arrived: now });
        }
        newer
    }

    /// The queue as Segno answered a write of this computer. The push event about it may come later.
    pub fn written(&mut self, now: Steady, queue: Queue) -> bool {
        let known = self.accepted.as_mut();
        let Some(accepted) = known.filter(|accepted| {
            accepted
                .view
                .queue
                .as_ref()
                .is_some_and(|known| known.id == queue.id && known.version < queue.version)
        }) else {
            return false;
        };
        Arc::make_mut(&mut accepted.view).queue = Some(queue);
        accepted.arrived = now;
        true
    }

    /// Versions compare only within one queue.
    fn is_older_version(&self, view: &LiveView) -> bool {
        match (self.queue(), &view.queue) {
            (Some(known), Some(offered)) => known.id == offered.id && offered.version < known.version,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(queue: &str, version: u64) -> LiveView {
        let json = serde_json::json!({
            "queue": { "id": queue, "items": ["so_1"], "currentIndex": 0, "positionMs": 1000, "positionMsAt": 4000,
                       "state": "playing", "version": version, "now": { "songId": "so_1", "durationMs": 10_000 } },
        });
        serde_json::from_value(json).unwrap()
    }

    fn shown(live: &Live) -> (&str, u64) {
        let queue = live.queue().unwrap();
        (&queue.id, queue.version)
    }

    fn live_at(queue: &str, version: u64, event: u64) -> Live {
        let mut live = Live::default();
        assert!(live.offer(Steady(0), Source::Connected { event }, view(queue, version)));
        live
    }

    #[test]
    fn play_on_offers_this_computer_and_the_players_that_are_online() {
        let device = |id: &str, online: bool, can_play: bool| serde_json::json!({ "deviceId": id, "online": online, "isHolder": id == "gone", "canPlay": can_play });
        let devices = [
            device("mac", true, true),
            device("gone", false, true),
            device("script", true, false),
            device("me", false, true),
            device("phone", true, true),
        ];
        let view: LiveView = serde_json::from_value(serde_json::json!({ "devices": devices })).unwrap();
        let ids: Vec<_> = view.players("me").iter().map(|device| device.device_id.as_str()).collect();
        assert_eq!(ids, ["me", "mac", "phone"]);
    }

    /// REQ-CON-09.
    #[test]
    fn a_player_is_lost_when_segno_ended_its_lease() {
        let lost = |queue: &str, last: &str| {
            let mut json = serde_json::to_value(serde_json::json!({
                "queue": { "id": "q", "items": ["so_1"], "currentIndex": 0, "positionMs": 0, "positionMsAt": 0,
                           "state": queue, "version": 1 },
            }))
            .unwrap();
            json["lastPlayer"] = serde_json::json!({ "deviceId": "phone", "online": false, "state": last });
            let view: LiveView = serde_json::from_value(json).unwrap();
            ["me", "phone"].map(|own| view.lost(own).is_some())
        };
        assert_eq!(lost("paused", "dropped"), [true, false], "not this computer itself");
        assert_eq!(lost("paused", "paused"), [false, false]);
        assert_eq!(lost("playing", "dropped"), [false, false]);
    }

    #[test]
    fn older_version_of_the_same_queue_is_dropped() {
        let mut live = live_at("q_1", 7, 10);
        assert!(!live.offer(Steady(0), Source::Push { event: 11 }, view("q_1", 6)));
        assert_eq!(shown(&live), ("q_1", 7));
        assert!(
            live.offer(Steady(0), Source::Push { event: 12 }, view("q_1", 7)),
            "devices may have changed"
        );
    }

    #[test]
    fn another_queue_wins_by_event_not_by_version() {
        let mut live = live_at("q_1", 70, 10);
        assert!(live.offer(Steady(0), Source::Push { event: 11 }, view("q_2", 1)));
        assert!(!live.offer(Steady(0), Source::Push { event: 9 }, view("q_1", 71)));
        assert_eq!(shown(&live), ("q_2", 1));
    }

    #[test]
    fn a_read_overtaken_by_push_is_dropped() {
        let mut live = live_at("q_1", 7, 10);
        let asked_after = live.event();
        assert!(live.offer(Steady(0), Source::Push { event: 11 }, view("q_2", 1)));
        assert!(!live.offer(Steady(0), Source::Read { asked_after }, view("q_1", 8)));
        assert!(live.offer(Steady(0), Source::Read { asked_after: live.event() }, view("q_2", 2)));
        assert_eq!(shown(&live), ("q_2", 2));
    }

    #[test]
    fn a_new_connection_counts_whatever_came_before() {
        let mut live = live_at("q_1", 70, 100);
        assert!(live.offer(Steady(0), Source::Connected { event: 3 }, view("q_1", 5)));
        assert!(live.offer(Steady(0), Source::Push { event: 4 }, view("q_1", 6)));
        assert_eq!(shown(&live), ("q_1", 6));
    }

    /// REQ-PLY-10, §7.9.12: the finished queue, then the DJ's without a sound, then with it.
    #[test]
    fn the_last_song_stays_until_the_dj_plays() {
        let step = |queue: &str, state: &str, follows: bool| {
            let mut view = view(queue, 1);
            let changed = view.queue.as_mut().unwrap();
            changed.state = serde_json::from_value(state.into()).unwrap();
            changed.finished = queue == "album";
            changed.station = (queue != "album").then(|| queue.into());
            view.end_of_queue =
                follows.then(|| serde_json::from_value(serde_json::json!({ "stationId": "dj" })).unwrap());
            view
        };
        let queues = |live: &Live| {
            let shown = live.shown().unwrap().queue.as_ref().unwrap().id.clone();
            (shown, live.queue().unwrap().id.clone())
        };
        let pair = |shown: &str, real: &str| (shown.to_owned(), real.to_owned());
        let push = |live: &mut Live, at: u64, view| {
            assert!(live.offer(Steady(at), Source::Push { event: at }, view))
        };
        let waiting = || {
            let mut live = live_at("album", 1, 0);
            push(&mut live, 1, step("album", "stopped", true));
            let end = live.anchor();
            push(&mut live, 2, step("dj", "paused", false));
            push(&mut live, 5_000, step("dj", "paused", false));
            assert_eq!(queues(&live), pair("album", "dj"));
            assert_eq!(live.shown_anchor(), end);
            assert!(!live.let_go(Steady(10_001), false));
            live
        };

        let mut live = waiting();
        push(&mut live, 6_000, step("dj", "playing", false));
        assert_eq!(queues(&live), pair("dj", "dj"));
        assert_eq!(live.shown_anchor(), live.anchor());
        // It sounds here before Segno's view says so, or never at all.
        for (at, sounds_here) in [(6_000, true), (10_002, false)] {
            let mut live = waiting();
            assert!(live.let_go(Steady(at), sounds_here));
            assert_eq!(queues(&live), pair("dj", "dj"));
        }
        // No DJ after all, something else, or a new connection.
        for (queue, follows) in [("album", false), ("other", false)] {
            let mut live = waiting();
            push(&mut live, 6_000, step(queue, "stopped", follows));
            assert_eq!(queues(&live), pair(queue, queue));
            assert_eq!(live.next_time(), None);
        }
        let mut live = waiting();
        live.offer(Steady(6_000), Source::Connected { event: 1 }, step("dj", "paused", false));
        assert_eq!(queues(&live), pair("dj", "dj"));
    }

    #[test]
    fn position_runs_from_the_arrival_and_stops_at_the_end() {
        let mut live = Live::default();
        live.offer(Steady(50_000), Source::Connected { event: 1 }, view("q_1", 1));
        let anchor = live.anchor().unwrap();
        assert_eq!(anchor.position(Steady(50_000)), 4000);
        assert_eq!(anchor.position(Steady(52_500)), 6500);
        assert_eq!(anchor.position(Steady(90_000)), 10_000);
        assert_eq!(Anchor { running: false, ..anchor }.position(Steady(90_000)), 4000);
    }

    #[test]
    fn unknown_values_are_harmless() {
        let json = r#"{"queue":{"id":"q","currentIndex":0,"positionMs":0,"positionMsAt":0,"version":1,"state":"warping",
            "repeat":"twice","extra":[1]},"devices":[{"deviceId":"d","online":true,"isHolder":false,"canPlay":true,
            "kind":"fridge"}],"playTarget":{"deviceId":null,"deviceName":null,"reason":"here"}}"#;
        let view: LiveView = serde_json::from_str(json).unwrap();
        assert_eq!(view.queue.unwrap().state, QueueState::Paused);
        assert_eq!(view.devices[0].kind, crate::api::Kind::Other);
    }
}
