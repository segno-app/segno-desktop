//! Pauses when the sound output in use goes away, such as headphones that are pulled out (REQ-SND-09). libmpv goes on
//! with the next output then, which may be the loudspeakers, and tells nobody.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    mem,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use gtk::glib;
use libpulse_binding::{
    callbacks::ListResult,
    context::{
        Context, FlagSet, State,
        introspect::{CardInfo, SinkInfo},
        subscribe::InterestMaskSet,
    },
    def::{DevicePortType, PortAvailable},
    proplist::properties::DEVICE_BUS,
};
use libpulse_glib_binding::Mainloop;

/// Before the next try, when the sound server is not there.
const RETRY: Duration = Duration::from_secs(5);

/// The desktop may name the next output first, and take the old one away only then. Whoever changes the output and pulls the old one out within that time gets a pause too many,
/// which is better than one too few.
const MOMENT: Duration = Duration::from_secs(1);
/// The same for a sink that is gone while its card is still there. Bluetooth may let the card go last.
const LONG_MOMENT: Duration = Duration::from_secs(5);

/// What the sound server plays to while there is no output at all.
const STAND_IN: &str = "auto_null";

/// Follows the sound server, PipeWire or PulseAudio.
pub struct OutputWatch {
    server: RefCell<Option<Server>>,
    outputs: RefCell<Outputs>,
    is_reading: Cell<bool>,
    /// Something changed during a read.
    is_stale: Cell<bool>,
    /// The sound server does not answer, and the log says so.
    is_missing: Cell<bool>,
    lost: Box<dyn Fn()>,
}

/// The connection goes before its main loop.
struct Server {
    context: Context,
    _mainloop: Mainloop,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.context.set_state_callback(None);
        self.context.set_subscribe_callback(None);
        self.context.disconnect();
    }
}

impl OutputWatch {
    /// `lost` is called for each output in use that went away, but not when the user changes the output.
    pub fn new(lost: impl Fn() + 'static) -> Rc<Self> {
        let watch = Rc::new(Self {
            server: RefCell::default(),
            outputs: RefCell::default(),
            is_reading: Cell::default(),
            is_stale: Cell::default(),
            is_missing: Cell::default(),
            lost: Box::new(lost),
        });
        watch.connect();
        watch
    }

    fn connect(self: &Rc<Self>) {
        let server = Mainloop::new(None).and_then(|mainloop| {
            let mut context = Context::new(&mainloop, crate::names::APP_NAME)?;
            let changed = self.later(Self::state_changed);
            context.set_state_callback(Some(Box::new(changed)));
            context.connect(None, FlagSet::NOAUTOSPAWN, None).ok()?;
            Some(Server { context, _mainloop: mainloop })
        });
        if server.is_none() {
            self.retry();
        }
        self.server.replace(server);
    }

    /// The server's calls come while the connection is in use, so what they lead to waits until it is not.
    fn later(self: &Rc<Self>, then: fn(&Rc<Self>)) -> impl FnMut() + 'static {
        let weak = Rc::downgrade(self);
        move || soon(weak.clone(), then)
    }

    fn state_changed(self: &Rc<Self>) {
        let state = self.server.borrow().as_ref().map(|server| server.context.get_state());
        match state {
            Some(State::Ready) => {
                self.is_missing.set(false);
                if let Some(server) = &mut *self.server.borrow_mut() {
                    let mut changed = self.later(Self::look);
                    server.context.set_subscribe_callback(Some(Box::new(move |_, _, _| changed())));
                    let changes = InterestMaskSet::SERVER | InterestMaskSet::SINK | InterestMaskSet::CARD;
                    server.context.subscribe(changes, |_| {});
                }
                self.look();
            }
            Some(State::Failed | State::Terminated) => {
                self.server.take();
                self.retry();
            }
            _ => {}
        }
    }

    fn retry(self: &Rc<Self>) {
        if !self.is_missing.replace(true) {
            tracing::warn!("the sound server does not answer, so nobody tells when an output goes away");
        }
        // What was there before is not comparable with what comes.
        self.outputs.take();
        self.is_reading.set(false);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(RETRY, move || _ = weak.upgrade().map(|watch| watch.connect()));
    }

    fn look(self: &Rc<Self>) {
        if self.is_reading.get() {
            return self.is_stale.set(true);
        }
        let server = self.server.borrow();
        let Some(server) = server.as_ref().filter(|server| server.context.get_state() == State::Ready) else {
            return;
        };
        self.is_reading.set(true);
        self.is_stale.set(false);
        // They are answered in this order.
        let seen = Rc::new(RefCell::new(Seen::default()));
        let ask = server.context.introspect();
        let into = seen.clone();
        ask.get_server_info(move |server| {
            let mut seen = into.borrow_mut();
            seen.default = server.default_sink_name.as_deref().map(str::to_owned);
            seen.is_whole = true;
        });
        let into = seen.clone();
        ask.get_sink_info_list(move |sink| match sink {
            ListResult::Item(sink) => into.borrow_mut().add_sink(sink),
            ListResult::End => {}
            ListResult::Error => into.borrow_mut().is_whole = false,
        });
        let weak = Rc::downgrade(self);
        ask.get_card_info_list(move |card| match card {
            ListResult::Item(card) => seen.borrow_mut().add_card(card),
            end @ (ListResult::End | ListResult::Error) => {
                let mut seen = seen.take();
                seen.is_whole &= matches!(end, ListResult::End);
                soon(weak.clone(), move |watch| watch.has_seen(&seen));
            }
        });
    }

    fn has_seen(self: &Rc<Self>, seen: &Seen) {
        self.is_reading.set(false);
        tracing::debug!(?seen, "sound outputs");
        // Else what was there before still counts.
        if seen.is_whole && self.outputs.borrow_mut().lost(seen, Instant::now()) {
            tracing::info!("the sound output in use went away");
            (self.lost)();
        }
        if self.is_stale.get() {
            self.look();
        }
    }
}

/// As soon as the main loop is free, before anything is drawn.
fn soon(watch: Weak<OutputWatch>, then: impl FnOnce(&Rc<OutputWatch>) + 'static) {
    let mut then = Some(then);
    glib::idle_add_local_full(glib::Priority::HIGH, move || {
        if let (Some(watch), Some(then)) = (watch.upgrade(), then.take()) {
            then(&watch);
        }
        glib::ControlFlow::Break
    });
}

/// An output as the user knows it.
#[derive(Debug, Clone, PartialEq)]
enum Output {
    /// Of a sound card. Another profile gives the card another sink, so that one does not count.
    Card {
        card: u32,
        /// The socket, if something can be pulled out of it.
        port: Option<String>,
    },
    /// Without a card, such as one in the network.
    Sink(String),
}

/// What the sound server had at one moment.
#[derive(Debug, Default)]
struct Seen {
    /// Everything was answered.
    is_whole: bool,
    /// The name of the default sink, which the app plays to.
    default: Option<String>,
    sinks: HashMap<String, Output>,
    /// With their ports that have nothing plugged in.
    cards: HashMap<u32, HashSet<String>>,
}

impl Seen {
    fn add_sink(&mut self, sink: &SinkInfo) {
        let Some(name) = sink.name.as_deref() else { return };
        let output = match sink.card {
            Some(card) => {
                // Built-in loudspeakers count as unavailable once headphones are plugged in.
                let port = sink.active_port.as_ref().filter(|port| port.r#type != DevicePortType::Speaker);
                Output::Card { card, port: port.and_then(|port| port.name.as_deref()).map(str::to_owned) }
            }
            None => Output::Sink(name.to_owned()),
        };
        self.add(name, output);
    }

    fn add(&mut self, sink: &str, output: Output) {
        if sink != STAND_IN {
            self.sinks.insert(sink.to_owned(), output);
        }
    }

    fn add_card(&mut self, card: &CardInfo) {
        // A headset's ports only tell its profile, which a call changes. It is gone when its card is.
        let is_bluetooth = card.proplist.get_str(DEVICE_BUS).is_some_and(|bus| bus == "bluetooth");
        let ports = card.ports.iter().filter(|port| !is_bluetooth && port.available == PortAvailable::No);
        let empty = ports.filter_map(|port| port.name.as_deref()).map(str::to_owned).collect();
        self.cards.insert(card.index, empty);
    }

    /// With the name of its sink.
    fn in_use(&self) -> Option<(String, Output)> {
        let (name, output) = self.sinks.get_key_value(self.default.as_ref()?)?;
        self.has(output).then(|| (name.clone(), output.clone()))
    }

    fn has(&self, output: &Output) -> bool {
        match output {
            Output::Card { card, port } => self
                .cards
                .get(card)
                .is_some_and(|empty| port.as_ref().is_none_or(|port| !empty.contains(port))),
            Output::Sink(name) => self.sinks.contains_key(name),
        }
    }
}

/// One that was in use until a moment ago.
#[derive(Debug)]
struct Left {
    sink: String,
    output: Output,
    at: Instant,
    /// Its sink went within the moment.
    lost_sink: bool,
}

/// Tells an output that went away from one that the user changed.
#[derive(Debug, Default)]
struct Outputs {
    last: Option<(String, Output)>,
    /// More than one, because the desktop may change its mind twice in that time.
    left: Vec<Left>,
}

impl Outputs {
    /// True once for each output that went away.
    fn lost(&mut self, seen: &Seen, now: Instant) -> bool {
        let in_use = seen.in_use();
        if self.last != in_use
            && let Some((sink, output)) = mem::replace(&mut self.last, in_use)
        {
            self.left.push(Left { sink, output, at: now, lost_sink: false });
        }
        self.left.retain_mut(|left| {
            let ago = now.duration_since(left.at);
            left.lost_sink |= ago <= MOMENT && !seen.sinks.contains_key(&left.sink);
            ago <= if left.lost_sink { LONG_MOMENT } else { MOMENT }
        });
        let is_lost = self.left.iter().any(|left| !seen.has(&left.output));
        if is_lost {
            self.left.clear();
        }
        is_lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: u32 = 1;
    const HEADSET: u32 = 2;

    fn card(card: u32, port: Option<&str>) -> Output {
        Output::Card { card, port: port.map(str::to_owned) }
    }

    /// `sinks`: the first is the default. `cards`: with their empty sockets.
    fn seen(sinks: &[(&str, Output)], cards: &[(u32, &[&str])]) -> Seen {
        let mut seen = Seen {
            is_whole: true,
            default: sinks.first().map(|(name, _)| (*name).to_owned()),
            ..Seen::default()
        };
        for (name, output) in sinks {
            seen.add(name, output.clone());
        }
        for (card, empty) in cards {
            seen.cards.insert(*card, empty.iter().map(|port| (*port).to_owned()).collect());
        }
        seen
    }

    /// What each of them says, all within a moment.
    fn told(steps: &[Seen]) -> Vec<bool> {
        let (mut outputs, now) = (Outputs::default(), Instant::now());
        steps.iter().map(|seen| outputs.lost(seen, now)).collect()
    }

    fn speakers() -> (&'static str, Output) {
        ("laptop", card(LAPTOP, None))
    }

    fn headset() -> (&'static str, Output) {
        ("headset", card(HEADSET, Some("headphone-output")))
    }

    fn net() -> (&'static str, Output) {
        ("net", Output::Sink("net".into()))
    }

    /// REQ-SND-09.
    #[test]
    fn headphones_pulled_out_of_the_socket_are_lost_once() {
        let plugged = || seen(&[("laptop", card(LAPTOP, Some("headphones")))], &[(LAPTOP, &[])]);
        let pulled = || seen(&[speakers()], &[(LAPTOP, &["headphones"])]);
        assert_eq!(told(&[plugged(), pulled(), pulled()]), [false, true, false]);
        // The socket is empty before the desktop turns to the loudspeakers.
        let between = seen(&[("laptop", card(LAPTOP, Some("headphones")))], &[(LAPTOP, &["headphones"])]);
        assert_eq!(told(&[plugged(), between, pulled()]), [false, true, false]);
        // In again and out again.
        assert_eq!(told(&[plugged(), pulled(), plugged(), pulled()]), [false, true, false, true]);
    }

    /// REQ-SND-09.
    #[test]
    fn a_headset_that_disconnects_is_lost_in_any_order() {
        let both: &[(u32, &[&str])] = &[(LAPTOP, &[]), (HEADSET, &[])];
        let on = || seen(&[headset(), speakers()], both);
        let off = || seen(&[speakers()], &[(LAPTOP, &[])]);
        assert_eq!(told(&[on(), off()]), [false, true]);
        let named_first = seen(&[speakers(), headset()], both);
        assert_eq!(told(&[on(), named_first, off()]), [false, false, true]);
        let sink_first = seen(&[speakers()], both);
        assert_eq!(told(&[on(), sink_first, off()]), [false, false, true]);
        assert_eq!(told(&[on(), seen(&[], &[])]), [false, true], "no other output is left");
    }

    /// REQ-SND-09.
    #[test]
    fn an_output_without_a_card_is_lost_with_its_sink() {
        let cards: &[(u32, &[&str])] = &[(LAPTOP, &[])];
        assert_eq!(told(&[seen(&[net(), speakers()], cards), seen(&[speakers()], cards)]), [false, true]);
    }

    /// REQ-SND-09.
    #[test]
    fn what_the_user_changes_is_not_lost() {
        let both: &[(u32, &[&str])] = &[(LAPTOP, &[]), (HEADSET, &[])];
        let headset_on = || seen(&[headset(), speakers()], both);
        assert_eq!(told(&[headset_on(), seen(&[speakers(), headset()], both)]), [false, false]);
        // Another profile of the same card, and a headset that turns to its call profile.
        let hdmi = seen(&[("hdmi", card(LAPTOP, Some("hdmi")))], &[(LAPTOP, &[])]);
        assert_eq!(told(&[seen(&[speakers()], &[(LAPTOP, &[])]), hdmi]), [false, false]);
        let call = seen(&[("headset-call", card(HEADSET, Some("headset-output"))), speakers()], both);
        assert_eq!(told(&[headset_on(), seen(&[speakers()], both), call]), [false; 3]);
    }

    /// REQ-SND-09.
    #[test]
    fn what_comes_or_was_not_in_use_changes_nothing() {
        let quiet = || seen(&[speakers()], &[(LAPTOP, &["headphones"])]);
        let plugged = seen(&[("laptop", card(LAPTOP, Some("headphones")))], &[(LAPTOP, &["speaker"])]);
        assert_eq!(told(&[quiet(), plugged]), [false, false]);
        let both: &[(u32, &[&str])] = &[(LAPTOP, &["headphones"]), (HEADSET, &[])];
        assert_eq!(told(&[seen(&[speakers(), headset()], both), quiet()]), [false, false]);
    }

    /// REQ-SND-09.
    #[test]
    fn the_stand_in_for_no_output_is_none() {
        let nothing = || seen(&[(STAND_IN, Output::Sink(STAND_IN.into()))], &[]);
        let on = || seen(&[headset()], &[(HEADSET, &[])]);
        assert_eq!(told(&[nothing(), on(), nothing()]), [false, false, true]);
    }

    /// REQ-SND-09: Bluetooth ends the sink first and may keep the card for a while.
    #[test]
    fn a_card_may_follow_its_sink_later() {
        let both: &[(u32, &[&str])] = &[(LAPTOP, &[]), (HEADSET, &[])];
        for named_first in [false, true] {
            let (mut outputs, start) = (Outputs::default(), Instant::now());
            assert!(!outputs.lost(&seen(&[headset(), speakers()], both), start));
            if named_first {
                assert!(!outputs.lost(&seen(&[speakers(), headset()], both), start));
            }
            let soon = start + MOMENT / 2;
            assert!(!outputs.lost(&seen(&[speakers()], both), soon));
            assert!(outputs.lost(&seen(&[speakers()], &[(LAPTOP, &[])]), soon + MOMENT * 2));
        }
    }

    /// REQ-SND-09.
    #[test]
    fn what_was_changed_long_ago_may_go() {
        let both: &[(u32, &[&str])] = &[(LAPTOP, &[]), (HEADSET, &[])];
        let (mut outputs, start) = (Outputs::default(), Instant::now());
        assert!(!outputs.lost(&seen(&[headset(), speakers()], both), start));
        assert!(!outputs.lost(&seen(&[speakers(), headset()], both), start));
        let later = start + MOMENT + Duration::from_millis(1);
        assert!(!outputs.lost(&seen(&[speakers()], &[(LAPTOP, &[])]), later));
    }
}
