//! A small Segno, written from the contract: leases, their expiry and return, routing, transfer and versions
//! (§7.6, §7.9.4 to §7.9.9). Everything else about Segno is tested against the real one.

use std::collections::HashMap;

use segno_client::machine::{
    holder::{Body, Cause, Write},
    lane::Press,
};
use serde_json::{Value, json};

/// Songs of a minute, and some so long that Segno's credit for a song it ended itself does not decide (§7.9.13).
pub fn length(song: &str) -> u64 {
    if "afkcm".contains(song) { 240_000 } else { 60_000 }
}

const RENEW: u64 = 30_000;
const TTL: u64 = 70_000;
const RESULT: u64 = 6_000;
const COMMAND_LIFE: u64 = 5_000;
const GRACE: u64 = 5_000;
const WINDOW: u64 = 600_000;
/// Segno's clock starts here, so its times differ from the clients'.
const EPOCH: u64 = 1_797_912_000_000;

#[derive(Clone)]
struct Queue {
    items: Vec<String>,
    index: usize,
    ms: u64,
    at: u64,
    state: &'static str,
    finished: bool,
    version: u64,
    /// The version step of the last expiry, which does not count for its holder.
    expiry_step: Option<u64>,
    played: Option<(u64, usize)>,
}

#[derive(Clone, Debug)]
struct Lease {
    id: String,
    device: usize,
    queue: String,
    granted: u64,
    expires: u64,
}

struct Pending {
    id: String,
    from: usize,
    to: usize,
    until: u64,
    /// The lease a routed start brought.
    lease: Option<String>,
    takeover: Option<Lease>,
}

/// A play as Segno counts it: song, device, start, and what it heard so far.
struct Count {
    device: usize,
    song: String,
    began: u64,
    heard: u64,
    last: (u64, u64),
    counted: bool,
}

pub struct Segno {
    now: u64,
    count: u64,
    queues: HashMap<String, Queue>,
    live: String,
    lease: Option<Lease>,
    expired: Vec<Lease>,
    pending: Vec<Pending>,
    last_player: Option<(usize, u64)>,
    /// `None` while the push channel is open, else since when it is closed.
    away: [Option<u64>; 2],
    answered: HashMap<String, Value>,
    playing: Option<Count>,
    pub log: Vec<String>,
    pub plays: Vec<(String, usize, u64)>,
    /// What goes out on the push channels: device, type, data.
    pub out: Vec<(usize, &'static str, Value)>,
}

fn time(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(i64::try_from(EPOCH + ms).unwrap()).unwrap().to_string()
}

pub fn stamp(now: u64) -> u64 {
    EPOCH + now
}

pub fn name(device: usize) -> String {
    format!("d{device}")
}

impl Segno {
    pub fn new() -> Self {
        let mut segno = Self {
            now: 0,
            count: 0,
            queues: HashMap::new(),
            live: String::new(),
            lease: None,
            expired: Vec::new(),
            pending: Vec::new(),
            last_player: None,
            away: [Some(0); 2],
            answered: HashMap::new(),
            playing: None,
            log: Vec::new(),
            plays: Vec::new(),
            out: Vec::new(),
        };
        segno.make_queue("abcde");
        segno
    }

    fn id(&mut self, kind: &str) -> String {
        self.count += 1;
        format!("{kind}_{}", self.count)
    }

    fn make_queue(&mut self, songs: &str) {
        let id = self.id("q");
        let queue = Queue {
            items: songs.chars().map(String::from).collect(),
            index: 0,
            ms: 0,
            at: self.now,
            state: "paused",
            finished: false,
            version: 1,
            expiry_step: None,
            played: None,
        };
        self.queues.insert(id.clone(), queue);
        self.live = id;
    }

    fn queue(&mut self) -> &mut Queue {
        self.queues.get_mut(&self.live).unwrap()
    }

    fn place(&self, id: &str) -> u64 {
        let queue = &self.queues[id];
        let moved = if queue.state == "playing" { self.now - queue.at } else { 0 };
        (queue.ms + moved).min(length(&queue.items[queue.index]))
    }

    /// Takes the extrapolated place as the written one.
    fn fix_place(&mut self, id: &str) {
        let (ms, now) = (self.place(id), self.now);
        let queue = self.queues.get_mut(id).unwrap();
        (queue.ms, queue.at) = (ms, now);
    }

    fn json(&self, id: &str, for_device: Option<usize>) -> Value {
        let queue = &self.queues[id];
        let lease = self.lease.as_ref().filter(|lease| lease.queue == id);
        json!({ "id": id, "items": queue.items, "albumIds": queue.items, "currentIndex": queue.index, "positionMs": queue.ms,
            "positionMsAt": self.place(id), "state": queue.state, "finished": queue.finished, "version": queue.version,
            "playedAt": queue.played.map(|(at, _)| time(at)),
            "playedBy": queue.played.map(|(_, device)| json!({ "deviceId": name(device) })),
            "lease": lease.map(|lease| Self::lease_json(lease, for_device == Some(lease.device))) })
    }

    fn lease_json(lease: &Lease, own: bool) -> Value {
        json!({ "leaseId": own.then_some(&lease.id), "deviceId": name(lease.device), "deviceName": name(lease.device),
            "renewMs": RENEW, "grantedAt": time(lease.granted), "expiresAt": time(lease.expires) })
    }

    pub fn view(&self, device: Option<usize>) -> Value {
        json!({ "queue": self.json(&self.live, device), "devices": [] })
    }

    pub fn read(&self, id: &str, device: usize) -> Option<Value> {
        self.queues.get(id)?;
        let mut queue = self.json(id, Some(device));
        let songs = self.queues[id]
            .items
            .iter()
            .map(|song| (song.clone(), json!({ "id": song, "durationMs": length(song) })));
        queue["songs"] = songs.collect::<serde_json::Map<_, _>>().into();
        Some(queue)
    }

    fn publish(&mut self) {
        let view = self.view(None);
        self.out.extend([0, 1].map(|device| (device, "live", view.clone())));
    }

    fn present(&self, device: usize) -> bool {
        self.away[device].is_none_or(|since| self.now < since + GRACE)
    }

    pub fn connected(&mut self, now: u64, device: usize) {
        self.pass(now);
        self.away[device] = None;
        self.publish();
    }

    pub fn gone(&mut self, now: u64, device: usize) {
        self.pass(now);
        self.away[device].get_or_insert(now);
    }

    /// Everything Segno does by its own clock.
    pub fn pass(&mut self, now: u64) {
        self.now = now;
        if self.lease.as_ref().is_some_and(|lease| lease.expires <= now) {
            let lease = self.lease.take().unwrap();
            self.fix_place(&lease.queue);
            let queue = self.queues.get_mut(&lease.queue).unwrap();
            (queue.state, queue.version) = ("paused", queue.version + 1);
            queue.expiry_step = Some(queue.version);
            self.last_player = Some((lease.device, now));
            self.expired.push(lease);
            self.publish();
        }
        while let Some(place) = self.pending.iter().position(|pending| pending.until <= now) {
            let pending = self.pending.remove(place);
            self.fail(pending, "no_answer");
        }
    }

    fn fail(&mut self, pending: Pending, reason: &str) {
        if let Some(lease) = &pending.lease
            && self
                .lease
                .as_ref()
                .is_some_and(|held| held.id == *lease && self.queues[&held.queue].state != "playing")
        {
            self.lease = None;
            self.queue().version += 1;
            self.publish();
        }
        self.out.push((pending.from, "failed", json!({ "commandId": pending.id, "reason": reason })));
    }

    fn stop(&mut self, lease: &Lease, reason: &str) {
        let data = json!({ "commandId": "stop", "queueId": lease.queue, "action": "stop",
            "args": { "leaseId": lease.id, "reason": reason }, "expiresAt": time(self.now + COMMAND_LIFE) });
        self.out.push((lease.device, "command", data));
    }

    /// Ends every other lease, also remembered ones, and gives a new one.
    fn grant(&mut self, device: usize) -> Lease {
        let queue = self.live.clone();
        if let Some(held) = self.lease.take()
            && held.device != device
        {
            self.credit(RENEW + 2_000);
            self.stop(&held, "resumed_elsewhere");
        }
        for old in std::mem::take(&mut self.expired) {
            if old.device != device && self.present(old.device) {
                self.stop(&old, "resumed_elsewhere");
            }
        }
        self.cancel_transfer(Some(device));
        let id = self.id("ls");
        let lease = Lease { id, device, queue, granted: self.now, expires: self.now + TTL };
        self.lease = Some(lease.clone());
        lease
    }

    fn cancel_transfer(&mut self, grantee: Option<usize>) {
        if let Some(place) = self.pending.iter().position(|pending| pending.takeover.is_some()) {
            let pending = self.pending.remove(place);
            let lease = pending.takeover.clone().unwrap();
            if Some(lease.device) == grantee {
                self.out.push((pending.from, "done", json!({ "commandId": pending.id })));
            } else {
                self.stop(&lease, "transfer_cancelled");
                self.out.push((
                    pending.from,
                    "failed",
                    json!({ "commandId": pending.id, "reason": "superseded" }),
                ));
            }
        }
    }

    fn target(&self, presser: usize) -> usize {
        if let Some(lease) = &self.lease
            && self.present(lease.device)
        {
            return lease.device;
        }
        match self.last_player {
            Some((device, since)) if self.present(device) && self.now < since + WINDOW => device,
            _ => presser,
        }
    }

    fn route(&mut self, id: &str, from: usize, to: usize, action: &str, args: &Value, lease: Option<&Lease>) {
        let data = json!({ "commandId": id, "queueId": self.live, "action": action, "args": args,
            "version": self.queues[&self.live].version, "lease": lease.map(|lease| Self::lease_json(lease, true)),
            "playback": (action == "takeover").then_some(args),
            "from": { "deviceId": name(from), "deviceName": name(from) }, "expiresAt": time(self.now + COMMAND_LIFE) });
        self.out.push((to, "command", data));
        let brings = lease.filter(|_| action != "takeover").map(|lease| lease.id.clone());
        let takeover = lease.filter(|_| action == "takeover").cloned();
        self.pending.push(Pending {
            id: id.into(),
            from,
            to,
            until: self.now + RESULT,
            lease: brings,
            takeover,
        });
    }

    fn sent(&self, id: &str, to: usize) -> Value {
        json!({ "commandId": id, "outcome": "sent", "target": { "deviceId": name(to), "deviceName": name(to) } })
    }

    /// Plays the live queue by the Play rule.
    fn start(&mut self, device: usize, id: &str, routed: &str, args: &Value) -> Value {
        let to = if args["target"] == "here" { device } else { self.target(device) };
        if to == device {
            let holds =
                self.lease.as_ref().is_some_and(|lease| lease.device == device && lease.queue == self.live);
            let lease = if holds { self.lease.clone().unwrap() } else { self.grant(device) };
            self.last_player = None;
            let now = self.now;
            let live = self.live.clone();
            self.fix_place(&live);
            let ms = self.queues[&live].ms;
            if self.queues[&live].state != "playing"
                && let Some(count) = &mut self.playing
            {
                // What passed while nobody played is no progress.
                count.last = (now, ms);
            }
            let queue = self.queue();
            // A grant for playing here says that it plays.
            (queue.played, queue.state, queue.finished) = (Some((now, device)), "playing", false);
            queue.version += 1;
            self.publish();
            return json!({ "commandId": id, "outcome": "play_here", "lease": Self::lease_json(&lease, true),
                "queue": self.json(&self.live, Some(device)) });
        }
        let holds = self.lease.as_ref().is_some_and(|lease| lease.device == to && lease.queue == self.live);
        let lease = (!holds).then(|| self.grant(to));
        if lease.is_some() {
            self.queue().version += 1;
            self.publish();
        }
        self.route(id, device, to, routed, args, lease.as_ref());
        self.sent(id, to)
    }

    pub fn press(&mut self, now: u64, device: usize, id: &str, press: &Press) -> Result<Value, &'static str> {
        self.pass(now);
        if let Some(answer) = self.answered.get(id) {
            let mut answer = answer.clone();
            let held = self.lease.as_ref().map(|lease| lease.id.clone());
            if answer["outcome"] == "play_here" && answer["lease"]["leaseId"].as_str() != held.as_deref() {
                answer = json!({ "commandId": id, "outcome": "applied" });
            }
            return Ok(answer);
        }
        let answer = self.carry_out(device, id, press)?;
        self.answered.insert(id.into(), answer.clone());
        Ok(answer)
    }

    fn carry_out(&mut self, device: usize, id: &str, press: &Press) -> Result<Value, &'static str> {
        let applied = json!({ "commandId": id, "outcome": "applied" });
        let holder = self.lease.as_ref().map(|lease| lease.device).filter(|holder| self.present(*holder));
        let live = self.live.clone();
        Ok(match press {
            Press::Play => self.start(device, id, "play", &json!({})),
            Press::PlayHere => self.start(device, id, "play", &json!({ "target": "here" })),
            Press::Pause => {
                self.cancel_transfer(None);
                let outlived =
                    self.expired.iter().map(|lease| lease.device).find(|device| self.present(*device));
                if let Some(to) = holder.or(outlived) {
                    self.route(id, device, to, "pause", &json!({}), None);
                    return Ok(self.sent(id, to));
                }
                self.expired.clear();
                if let Some(lease) = self.lease.take() {
                    self.fix_place(&live);
                    let queue = self.queue();
                    (queue.state, queue.version) = ("paused", queue.version + 1);
                    self.last_player = Some((lease.device, self.now));
                    self.publish();
                }
                applied
            }
            Press::Next | Press::Previous | Press::Seek { .. } | Press::Jump { .. } => {
                let (action, args) = match press {
                    Press::Next => ("next", json!({})),
                    Press::Previous => ("previous", json!({})),
                    Press::Seek { position_ms } => ("seek", json!({ "positionMs": position_ms })),
                    Press::Jump { index, song_id } => ("jump", json!({ "index": index, "songId": song_id })),
                    _ => unreachable!(),
                };
                if let Some(to) = holder {
                    self.route(id, device, to, action, &args, None);
                    return Ok(self.sent(id, to));
                }
                let ms = self.place(&live);
                let queue = &self.queues[&live];
                let (index, ms) = match press {
                    Press::Next if queue.index + 1 == queue.items.len() => return Err("end_of_queue"),
                    Press::Next => (queue.index + 1, 0),
                    Press::Previous if ms > 3_000 || queue.index == 0 => (queue.index, 0),
                    Press::Previous => (queue.index - 1, 0),
                    Press::Seek { position_ms } => (queue.index, *position_ms),
                    Press::Jump { index, song_id } if queue.items.get(*index) == Some(song_id) => (*index, 0),
                    _ => return Err("index_mismatch"),
                };
                let now = self.now;
                let queue = self.queue();
                (queue.index, queue.ms, queue.at, queue.finished) = (index, ms, now, false);
                queue.version += 1;
                self.publish();
                let mut answer = applied;
                answer["queue"] = self.json(&live, Some(device));
                answer
            }
            Press::Load { index, .. } => {
                self.cancel_transfer(None);
                self.fix_place(&live);
                if self.queues[&live].state == "playing" {
                    self.credit(RENEW + 2_000);
                    self.queue().state = "paused";
                }
                let songs = if self.count.is_multiple_of(2) { "fghij" } else { "klmno" };
                let to = self.target(device);
                self.make_queue(songs);
                self.queue().index = *index;
                if self.lease.as_ref().is_some_and(|lease| lease.device == to) {
                    self.lease = None;
                }
                self.last_player = (to != device).then_some((to, self.now));
                self.start(device, id, "load", &json!({ "index": index, "positionMs": 0 }))
            }
            Press::Transfer { device_id } => {
                let to = usize::from(*device_id == name(1));
                if to == device {
                    self.last_player = None;
                    if self.lease.as_ref().is_some_and(|lease| lease.device != device) {
                        self.credit(RENEW + 2_000);
                        let held = self.lease.take().unwrap();
                        self.stop(&held, "transferred");
                    }
                    return Ok(self.start(device, id, "play", &json!({})));
                }
                if self.lease.as_ref().is_some_and(|lease| lease.device == to) {
                    return Ok(applied);
                }
                if !self.present(to) {
                    return Err("device_offline");
                }
                self.cancel_transfer(None);
                let lease = Lease {
                    id: self.id("ls"),
                    device: to,
                    queue: live.clone(),
                    granted: self.now,
                    expires: self.now + TTL,
                };
                let args =
                    json!({ "currentIndex": self.queues[&live].index, "positionMs": self.place(&live) });
                self.route(id, device, to, "takeover", &args, Some(&lease));
                self.sent(id, to)
            }
            _ => applied,
        })
    }

    pub fn write(&mut self, now: u64, device: usize, write: &Write) -> Result<Value, (&'static str, Value)> {
        self.pass(now);
        let lost = ("lease_lost", Value::Null);
        let refused = write.command.as_ref().is_some_and(|(_, error)| error.is_some());
        let takeover = self
            .pending
            .iter()
            .position(|pending| pending.takeover.as_ref().is_some_and(|lease| lease.id == write.lease_id));
        let mut confirms = false;
        if let Some(place) = takeover {
            let pending = self.pending.remove(place);
            if refused {
                self.out.push((
                    pending.from,
                    "failed",
                    json!({ "commandId": pending.id, "reason": "cannot_play" }),
                ));
                self.publish();
                return Err(lost);
            }
            if let Some(held) = self.lease.take() {
                self.stop(&held, "transferred");
            }
            for old in std::mem::take(&mut self.expired) {
                if old.device != device && self.present(old.device) {
                    self.stop(&old, "transferred");
                }
            }
            self.lease = pending.takeover;
            self.out.push((pending.from, "done", json!({ "commandId": pending.id })));
            confirms = true;
        }
        let returns = self.expired.iter().position(|lease| lease.id == write.lease_id);
        let mut returned = false;
        if let Some(place) = returns {
            let waits = self.pending.iter().any(|pending| pending.takeover.is_some());
            let queue = &self.queues[&write.queue_id];
            let same_player = queue.played.is_some_and(|(_, by)| by == device);
            if self.lease.is_some() || write.queue_id != self.live || !same_player || waits {
                return Err(lost);
            }
            let after_expiry = queue.expiry_step == Some(queue.version);
            let based = write.if_match.is_none_or(|version| {
                version == queue.version || (after_expiry && version + 1 == queue.version)
            });
            if !based {
                return Err(("version_conflict", self.json(&write.queue_id, Some(device))));
            }
            let lease = self.expired.remove(place);
            self.lease = Some(lease);
            returned = true;
        }
        let holds = self.lease.as_ref().is_some_and(|lease| {
            lease.id == write.lease_id && lease.device == device && lease.queue == write.queue_id
        });
        if !holds {
            return Err(lost);
        }
        if let Some((id, error)) = &write.command
            && let Some(place) =
                self.pending.iter().position(|pending| pending.id == *id && pending.to == device)
        {
            let pending = self.pending.remove(place);
            match error {
                Some(error) => {
                    let started = pending.lease.is_some();
                    self.fail(pending, error);
                    if started {
                        return Err(lost);
                    }
                }
                None => self.out.push((pending.from, "done", json!({ "commandId": pending.id }))),
            }
        }
        let id = write.queue_id.clone();
        let version = self.queues[&id].version;
        if !returned && !confirms && write.if_match.is_some_and(|based| based != version) {
            return Err(("version_conflict", self.json(&id, Some(device))));
        }
        let place = match &write.body {
            Body::Track { place, .. } | Body::Paused(Some(place)) | Body::Finished(place) => {
                Some(place.clone())
            }
            _ => None,
        };
        if let Some(place) = &place
            && self.queues[&id].items.get(place.index) != Some(&place.song_id)
        {
            return Err(("index_mismatch", self.json(&id, Some(device))));
        }
        self.count_write(device, &id, write);
        let ended_by = self.now;
        self.fix_place(&id);
        self.lease.as_mut().unwrap().expires = now + TTL;
        let queue = self.queues.get_mut(&id).unwrap();
        if let Some(place) = place {
            (queue.index, queue.ms) = (place.index, place.ms);
        }
        // A lease that comes back plays on, whatever the write says (§7.9.4).
        if returned {
            queue.state = "playing";
        }
        let mut ends = false;
        match &write.body {
            Body::Track { playing, .. } => {
                (queue.state, queue.finished) = (if *playing { "playing" } else { "paused" }, false);
                ends = !playing;
            }
            Body::Seek { ms } => queue.ms = *ms,
            Body::Heartbeat { ms } => {
                queue.ms = *ms;
                if returned {
                    queue.state = "playing";
                }
            }
            Body::Paused(_) => (queue.state, ends) = ("paused", true),
            Body::Playing => queue.state = "playing",
            Body::Finished(_) => (queue.state, queue.finished, ends) = ("stopped", true, true),
        }
        if !matches!(write.body, Body::Heartbeat { .. }) || returned {
            queue.version += 1;
            queue.played = Some((now, device));
            if ends {
                self.cancel_transfer(None);
                self.lease = None;
                self.last_player = Some((device, ended_by));
            }
            self.publish();
        }
        Ok(self.json(&id, Some(device)))
    }

    /// §7.9.13, from the holder's writes.
    fn count_write(&mut self, device: usize, id: &str, write: &Write) {
        let queue = self.queues[id].clone();
        let here = match &write.body {
            Body::Heartbeat { ms } => *ms,
            Body::Paused(Some(place)) | Body::Finished(place) => place.ms,
            Body::Seek { .. } | Body::Paused(None) | Body::Playing => self.place(id),
            Body::Track { place, cause: Cause::Resume, .. } if place.index == queue.index => place.ms,
            Body::Track { .. } => length(&queue.items[queue.index]),
        };
        // Only what was heard while it played counts; an expired lease that comes back credits the outage.
        let returned = matches!(write.body, Body::Heartbeat { .. });
        if queue.state == "playing" || returned || queue.expiry_step == Some(queue.version) {
            self.progress(here);
        }
        if let Body::Track { place, cause, .. } = &write.body {
            let same = self.playing.as_ref().is_some_and(|count| count.song == place.song_id);
            if !(same && *cause == Cause::Resume) {
                self.playing = Some(Count {
                    device,
                    song: place.song_id.clone(),
                    began: self.now,
                    heard: 0,
                    last: (self.now, place.ms),
                    counted: false,
                });
            }
        }
        if let Some(count) = &mut self.playing {
            count.last = (
                self.now,
                match &write.body {
                    Body::Seek { ms } => *ms,
                    Body::Track { place, .. } => place.ms,
                    _ => here,
                },
            );
        }
    }

    fn progress(&mut self, here: u64) {
        let Some(count) = &mut self.playing else { return };
        let elapsed = self.now - count.last.0;
        let more = here.saturating_sub(count.last.1).min(elapsed + 1_000);
        count.heard += more;
        self.log.push(format!("segno: {} +{more} = {}", count.song, count.heard));
        count.last = (self.now, here);
        if count.heard >= length(&count.song) / 2 && !count.counted {
            count.counted = true;
            self.log.push(format!("segno: {} counts", count.song));
            self.plays.push((count.song.clone(), count.device, count.began));
        }
    }

    fn credit(&mut self, longest: u64) {
        if let Some(count) = &self.playing {
            let here = count.last.1 + (self.now - count.last.0).min(longest);
            let end = length(&count.song);
            self.progress(here.min(end));
        }
    }

    pub fn upload(&mut self, now: u64, device: usize, song: &str, started: u64) {
        self.pass(now);
        let twice = |play: &&(String, usize, u64)| {
            play.0 == song && play.1 == device && play.2.abs_diff(started) < 30_000
        };
        if !self.plays.iter().any(|play| twice(&play)) {
            self.plays.push((song.into(), device, started));
        }
    }

    /// Who should sound, and which song.
    pub fn playing(&self) -> Option<(usize, String)> {
        let queue = &self.queues[&self.live];
        let lease = self.lease.as_ref()?;
        (queue.state == "playing").then(|| (lease.device, queue.items[queue.index].clone()))
    }
}
