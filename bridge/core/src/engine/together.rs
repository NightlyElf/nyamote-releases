//! Partners who are close to each other in game are "linked": both avatars show a crystal. See SPEC "Meeting in
//! game". The server keeps who is linked; the avatars only say a number the server made up. A link ends when one
//! of the two leaves the world, changes to an avatar without the parts, or can't be reached any more.

use std::ops::Range;

use nyamote_protocol::bridge::BridgeMsg;
use nyamote_protocol::value::Value;
use rand::Rng;
use serde::Serialize;

use super::{Action, Engine, OscOut, Vrc};
use crate::nearby::{Signal, LINKED};

/// The number is said this often, and never quite at the same time as the avatar next to it.
const AGAIN: Range<i64> = 15_000..25_000;
/// A new one is said after this.
const SOON: Range<i64> = 1_000..6_000;
/// Someone else says something: it waits this long and looks again.
const BUSY: Range<i64> = 500..3_000;
/// The same number is reported once in this time. Both sensors can hear it.
const HEARD_GAP: i64 = 10_000;
/// Another avatar, or VRChat itself, has this long to come back before the links end.
const LOADING: i64 = 20_000;
/// The avatar's parameter is written again at most this often, when something else changed it.
const WRITE_GAP: i64 = 1_000;
const MAX_NAMES: usize = 50;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TogetherLive {
    /// Partners close by can link with the wearer now.
    pub ready: bool,
    /// The avatar has the crystal.
    pub crystal: bool,
    pub linked: Vec<String>,
}

#[derive(Debug)]
pub(super) struct Together {
    pub live: TogetherLive,
    code: Option<u16>,
    next: i64,
    heard: Vec<(u16, i64)>,
    /// What the server knows: whether the avatar can link, and "Unlink when far". `None` on a new connection.
    sent: Option<(bool, bool)>,
    /// The avatar could link at the last tick.
    could: bool,
    /// The links ended here, which the server may not know.
    broke: bool,
    /// Another world, since the last tick.
    moved: bool,
    /// Between two worlds.
    away: bool,
    /// The avatar or VRChat isn't there since then.
    lost_at: Option<i64>,
    /// What was written to the avatar, and when.
    wrote: (bool, i64),
    now: i64,
}

impl Default for Together {
    fn default() -> Self {
        Self {
            live: TogetherLive::default(),
            code: None,
            next: 0,
            heard: Vec::new(),
            sent: None,
            could: false,
            // Nobody knows where the wearer was before the bridge started.
            broke: true,
            moved: false,
            away: false,
            lost_at: None,
            wrote: (false, 0),
            now: 0,
        }
    }
}

impl Engine {
    /// The number to say now and then, or none.
    pub(super) fn on_together_code(&mut self, code: Option<u16>) {
        let t = &mut self.together;
        if t.code.is_none() {
            t.next = t.now + rand::thread_rng().gen_range(SOON);
        }
        t.code = code.filter(|c| *c != 0);
    }

    /// The partners linked with the wearer now.
    pub(super) fn on_together(&mut self, names: &[String]) {
        self.together.live.linked = names.iter().map(|n| crate::vore::clean_name(n)).filter(|n| !n.is_empty()).take(MAX_NAMES).collect();
    }

    /// The wearer left a world (`away`), or is in one.
    pub(super) fn together_moved(&mut self, away: bool) {
        (self.together.moved, self.together.away) = (true, away);
    }

    /// Someone is here with the wearer, so they are in a world, whatever else the log said.
    pub(super) fn together_arrived(&mut self) {
        self.together.away = false;
    }

    /// A new connection: the server is told again.
    pub(super) fn together_unsent(&mut self) {
        self.together.sent = None;
    }

    pub(super) fn together_lost(&mut self) {
        let t = &mut self.together;
        (t.code, t.sent) = (None, None);
        t.live.linked.clear();
    }

    pub(super) fn together_heard(&mut self, out: &mut Vec<Action>, code: u16) {
        let t = &mut self.together;
        let now = t.now;
        t.heard.retain(|h| (0..HEARD_GAP).contains(&(now - h.1)));
        // Without a number of one's own there is no partner to link with. The own one can come back from a mirror avatar.
        if code == 0 || !t.live.ready || t.code.is_none_or(|c| c == code) || t.heard.iter().any(|h| h.0 == code) {
            return;
        }
        t.heard.push((code, now));
        self.server(out, BridgeMsg::TogetherHeard { code });
    }

    /// Whether the avatar can link now, also when nobody is connected.
    fn can_link(&mut self) -> bool {
        let n = &self.integ.settings.nearby;
        let wanted = n.enabled && n.meet && !self.safe_mode && self.safety == 0;
        let gone = self.status.vrchat == Vrc::NotFound;
        let fits = self.nearby.live.ready && !gone;
        // Another avatar is loading: nobody knows yet what it has.
        let loading = gone || self.avatar.as_ref().is_none_or(|a| a.params.is_empty());
        let t = &mut self.together;
        if fits {
            t.lost_at = None;
        }
        let lost = if fits { 0 } else { t.now - *t.lost_at.get_or_insert(t.now) };
        let there = fits || (t.could && loading && (0..LOADING).contains(&lost));
        let moved = std::mem::take(&mut t.moved);
        wanted && there && !t.away && !moved
    }

    pub(super) fn together_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        self.together.now = now;
        let on = self.can_link();
        let n = &self.integ.settings.nearby;
        let (used, far) = (n.enabled && n.meet, on && n.far);
        self.together.live.ready = on && self.connected;
        self.together.could = on;
        self.together.broke |= !on;
        if !self.together.live.ready {
            self.together.code = None;
            self.together.live.linked.clear();
        }
        if self.connected {
            let sent = self.together.sent;
            // On a new connection the server ends old links by itself when nothing is said.
            if std::mem::take(&mut self.together.broke) && sent.map_or(used, |s| s.0) {
                self.together.sent = Some((false, false));
                self.server(out, BridgeMsg::Together { on: false, far: false });
            }
            if on && self.together.sent != Some((true, far)) {
                self.together.sent = Some((true, far));
                self.server(out, BridgeMsg::Together { on: true, far });
            }
        }
        self.together_show(out);
        self.together_say();
    }

    /// The crystal on the avatar.
    fn together_show(&mut self, out: &mut Vec<Action>) {
        let show = !self.together.live.linked.is_empty();
        let t = &mut self.together;
        let has = self.avatar.as_mut().and_then(|a| Some((a.params.get(LINKED).filter(|p| p.access.writable())?.kind, &mut a.values)));
        t.live.crystal = has.is_some();
        let Some((kind, values)) = has else { return };
        let value = Value::Bool(show).coerce(kind);
        if values.get(LINKED) == Some(&value) || (t.wrote.0 == show && (0..WRITE_GAP).contains(&(t.now - t.wrote.1))) {
            return;
        }
        t.wrote = (show, t.now);
        values.insert(LINKED.into(), value);
        out.push(Action::Osc(OscOut::Param { name: LINKED.into(), value }));
    }

    fn together_say(&mut self) {
        let busy = self.near_busy();
        let t = &mut self.together;
        // The PC's clock was set back.
        t.next = t.next.min(t.now + AGAIN.end);
        let Some(code) = t.code.filter(|_| t.live.ready && t.now >= t.next) else { return };
        t.next = t.now + rand::thread_rng().gen_range(if busy { BUSY } else { AGAIN });
        if !busy {
            self.near_say_once(Signal::Together(code));
        }
    }

    /// Nyamote closes: VRChat would keep the crystal, and the partners shouldn't wait.
    pub fn together_end(&mut self, out: &mut Vec<Action>) {
        if self.together.sent.is_some_and(|s| s.0) {
            self.server(out, BridgeMsg::Together { on: false, far: false });
        }
        let shown = self.avatar_value(LINKED).is_some_and(|v| v.as_f32() > 0.5);
        self.together_lost();
        if shown {
            self.together.wrote.1 = 0;
            self.together_show(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nyamote_protocol::bridge::ServerMsg;
    use nyamote_protocol::value::ParamKind::Bool;

    use super::super::tests::{desc_with, ready};
    use super::super::{Link, StopReason};
    use super::*;
    use crate::nearby::{Voice, IN, OUT, WIDE};
    use crate::vrclog::{Instance, LogEvent};

    const T0: i64 = 1_790_000_000_000;
    const ON: BridgeMsg = BridgeMsg::Together { on: true, far: false };
    const OFF: BridgeMsg = BridgeMsg::Together { on: false, far: false };

    struct Rig {
        e: Engine,
        now: i64,
        /// The avatar next to them, and which sensors feel it.
        other: Voice,
        by: &'static [&'static str],
    }

    fn names(crystal: bool) -> Vec<String> {
        let lines = (0..8).flat_map(|i| [format!("{OUT}{i}"), format!("{IN}{i}"), format!("{WIDE}{i}")]);
        lines.filter(|n| crystal || !n.starts_with(WIDE)).chain(crystal.then(|| LINKED.to_owned())).collect()
    }

    fn avatar(names: &[String]) -> nyamote_protocol::oscquery::AvatarDesc {
        desc_with(&names.iter().map(|n| (n.as_str(), Bool)).collect::<Vec<_>>())
    }

    impl Rig {
        fn new() -> Self {
            let mut e = ready();
            let mut s = e.integrations().clone();
            (s.nearby.enabled, s.nearby.meet) = (true, true);
            e.set_vrchat(Vrc::Files);
            e.set_integrations(s);
            e.on_avatar(avatar(&names(true)));
            let mut r = Self { e, now: T0, other: Voice::default(), by: &[WIDE] };
            assert_eq!(sent(&r.run(1)), [OFF, ON], "the bridge just started, so old links are over");
            r
        }

        fn run(&mut self, secs: i64) -> Vec<Action> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.now += 50;
                if let Some(b) = self.other.tick(self.now) {
                    for (i, by) in (0..8).flat_map(|i| self.by.iter().map(move |b| (i, b))) {
                        self.e.on_param(&format!("{by}{i}"), Value::Bool(b >> i & 1 == 1));
                    }
                }
                out.extend(self.e.sps_tick(self.now).0);
            }
            out
        }

        fn server(&mut self, m: ServerMsg) {
            assert!(self.e.on_server(m, Instant::now()).is_empty());
        }

        /// Linked with one partner, with a number to say.
        fn linked() -> Self {
            let mut r = Self::new();
            r.server(ServerMsg::TogetherCode { code: Some(700) });
            r.server(ServerMsg::Together { names: vec!["Fox".into()] });
            assert_eq!(shown(&r.run(1)), [true]);
            r
        }

        fn set(&mut self, f: impl Fn(&mut crate::nearby::NearbySettings)) {
            let mut s = self.e.integrations().clone();
            f(&mut s.nearby);
            self.e.set_integrations(s);
        }
    }

    fn sent(out: &[Action]) -> Vec<BridgeMsg> {
        out.iter().filter_map(|a| if let Action::Server(m @ (BridgeMsg::Together { .. } | BridgeMsg::TogetherHeard { .. })) = a { Some(m.clone()) } else { None }).collect()
    }

    fn shown(out: &[Action]) -> Vec<bool> {
        out.iter().filter_map(|a| if let Action::Osc(OscOut::Param { name, value }) = a { (name == LINKED).then(|| value.as_f32() > 0.5) } else { None }).collect()
    }

    /// How many messages the avatar began.
    fn says(out: &[Action]) -> usize {
        out.iter().filter(|a| matches!(a, Action::Osc(OscOut::Param { name, value: Value::Bool(true) }) if *name == format!("{OUT}6"))).count() / 3
    }

    #[test]
    fn the_crystal_shows_while_someone_is_linked() {
        let mut r = Rig::linked();
        assert!(shown(&r.run(5)).is_empty(), "written once");
        r.server(ServerMsg::Together { names: vec!["Fox".into(), "Bo".into()] });
        assert!(shown(&r.run(1)).is_empty(), "one is enough");
        assert_eq!(r.e.status().integrations.together, TogetherLive { ready: true, crystal: true, linked: vec!["Fox".into(), "Bo".into()] });
        r.server(ServerMsg::Together { names: vec![] });
        assert_eq!(shown(&r.run(1)), [false]);
        // VRChat puts everything back in a new world: it is written again, but never in a hurry.
        r.server(ServerMsg::Together { names: vec!["Fox".into()] });
        r.run(2);
        let mut out = Vec::new();
        for _ in 0..10 {
            r.e.on_param(LINKED, Value::Bool(false));
            r.now += 50;
            out.extend(r.e.sps_tick(r.now).0);
        }
        assert_eq!(shown(&out), [true]);
    }

    #[test]
    fn the_number_is_said_now_and_then_and_makes_way() {
        let mut r = Rig::new();
        assert_eq!(says(&r.run(60)), 0, "none yet");
        r.server(ServerMsg::TogetherCode { code: Some(700) });
        let n = says(&r.run(200));
        assert!((8..=14).contains(&n), "{n}");
        // Someone is saying something all the time.
        for by in [&[IN][..], &[WIDE]] {
            for b in by {
                r.e.on_param(&format!("{b}0"), Value::Bool(true));
            }
            r.run(3);
            assert_eq!(says(&r.run(60)), 0);
            for b in by {
                r.e.on_param(&format!("{b}0"), Value::Bool(false));
            }
            assert!(says(&r.run(10)) >= 1);
        }
        r.server(ServerMsg::TogetherCode { code: None });
        r.run(3);
        assert_eq!(says(&r.run(60)), 0);
        // The clock was set back by a day.
        r.server(ServerMsg::TogetherCode { code: Some(701) });
        r.run(30);
        r.now -= 86_400_000;
        assert!(says(&r.run(60)) >= 1);
    }

    #[test]
    fn a_number_is_reported_once_and_only_when_it_can_matter() {
        let mut r = Rig::new();
        r.other.say(Signal::Together(9));
        assert!(sent(&r.run(8)).is_empty(), "no partner is around");
        r.server(ServerMsg::TogetherCode { code: Some(700) });
        r.by = &[IN, WIDE];
        r.other.say_once(Signal::Together(9));
        assert_eq!(sent(&r.run(4)), [BridgeMsg::TogetherHeard { code: 9 }], "both sensors heard it");
        r.other.say_once(Signal::Together(9));
        assert!(sent(&r.run(4)).is_empty());
        r.run(10);
        r.other.say_once(Signal::Together(9));
        assert_eq!(sent(&r.run(4)).len(), 1);
        // One's own from a mirror avatar, and none.
        r.other.say_once(Signal::Together(700));
        r.other.say_once(Signal::Together(0));
        assert!(sent(&r.run(8)).is_empty());
    }

    #[test]
    fn from_further_away_only_the_link_is_heard() {
        let mut r = Rig::new();
        r.server(ServerMsg::TogetherCode { code: Some(700) });
        r.other.say(Signal::Share(4242));
        r.other.say(Signal::Finish(100));
        r.run(12);
        assert!(r.e.status().integrations.meet.near.is_empty());
        r.by = &[IN, WIDE];
        r.other.say(Signal::Share(4242));
        r.run(8);
        assert_eq!(r.e.status().integrations.meet.near.len(), 1);
    }

    #[test]
    fn whatever_stops_it_ends_the_links_at_once() {
        for stop in 0..5 {
            let mut r = Rig::linked();
            match stop {
                0 => r.set(|n| n.meet = false),
                1 => r.set(|n| n.enabled = false),
                2 => drop(r.e.set_safe_mode(true)),
                3 => drop(r.e.set_safety(1, true)),
                _ => r.e.on_people(LogEvent::Left),
            }
            let out = r.run(1);
            assert_eq!((sent(&out), shown(&out)), (vec![OFF], vec![false]), "{stop}");
            let live = r.e.status().integrations.together;
            assert!(!live.ready && live.linked.is_empty());
            r.other.say(Signal::Together(9));
            let out = r.run(40);
            assert!(sent(&out).is_empty() && says(&out) == 0, "{stop}");
            // Even if the server still says so.
            r.server(ServerMsg::Together { names: vec!["Fox".into()] });
            assert!(shown(&r.run(1)).is_empty(), "{stop}");
        }
        // Only not sharing leaves it alone: it is no panel.
        let mut r = Rig::linked();
        r.e.set_sharing(false, StopReason::Wearer);
        assert!(sent(&r.run(1)).is_empty());
    }

    #[test]
    fn another_world_ends_it_and_begins_anew() {
        let mut r = Rig::linked();
        // Without a word about leaving the last one.
        r.e.on_instance(Instance::Private);
        let out = r.run(1);
        assert_eq!((sent(&out), shown(&out)), (vec![OFF, ON], vec![false]));
        r.e.on_people(LogEvent::Left);
        assert_eq!(sent(&r.run(5)), [OFF]);
        r.e.on_instance(Instance::Private);
        assert_eq!(sent(&r.run(1)), [ON]);
        // The line about the new world was missed.
        r.e.on_people(LogEvent::Left);
        r.run(1);
        r.e.on_people(LogEvent::Player { name: "Bo".into(), id: None, here: true });
        assert_eq!(sent(&r.run(1)), [ON]);
    }

    #[test]
    fn another_avatar_keeps_it_when_it_has_the_parts() {
        let mut r = Rig::linked();
        let other = |names: &[String]| nyamote_protocol::oscquery::AvatarDesc { id: Some("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into()), ..avatar(names) };
        r.e.on_avatar_change("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into());
        assert!(sent(&r.run(5)).is_empty(), "loading");
        r.e.on_avatar(other(&names(true)));
        let out = r.run(1);
        assert_eq!((sent(&out), shown(&out)), (vec![], vec![true]), "the new one shows it too");
        // An older package has no crystal, and links all the same.
        r.e.on_avatar(other(&names(false)));
        assert!(sent(&r.run(1)).is_empty());
        let live = r.e.status().integrations.together;
        assert!(live.ready && !live.crystal && live.linked.len() == 1);
        // One without the parts.
        r.e.on_avatar(other(&["Hat".into()]));
        assert_eq!(sent(&r.run(1)), [OFF]);
        // One that never says what it has, and VRChat closing.
        for closes in [false, true] {
            let mut r = Rig::linked();
            if closes {
                r.e.set_vrchat(Vrc::NotFound);
                r.e.on_avatar_unloaded();
            } else {
                r.e.on_avatar_change("local:x".into());
            }
            assert!(sent(&r.run(15)).is_empty());
            assert_eq!(sent(&r.run(10)), [OFF]);
        }
    }

    #[test]
    fn a_lost_connection_takes_the_crystal_away_and_the_server_hears_what_happened() {
        let mut r = Rig::linked();
        r.e.on_disconnected(Link::Connecting);
        assert_eq!(shown(&r.run(1)), [false]);
        r.e.on_connected();
        assert_eq!(sent(&r.run(1)), [ON], "still here, so the server keeps the link");
        r.e.on_disconnected(Link::Connecting);
        r.e.on_people(LogEvent::Left);
        r.run(1);
        r.e.on_instance(Instance::Private);
        r.run(1);
        r.e.on_connected();
        assert_eq!(sent(&r.run(1)), [OFF, ON], "it was another world");
        // Who never uses it says nothing.
        r.set(|n| n.enabled = false);
        r.run(1);
        r.e.on_disconnected(Link::Connecting);
        r.e.on_connected();
        assert!(sent(&r.run(5)).is_empty());
    }

    #[test]
    fn an_avatar_that_loads_at_the_start_is_not_ready_yet() {
        let mut r = Rig::new();
        r.e.on_avatar(avatar(&["Hat".into()]));
        r.run(1);
        r.e.on_avatar_unloaded();
        assert!(sent(&r.run(10)).is_empty());
        assert!(!r.e.status().integrations.together.ready);
    }

    #[test]
    fn closing_nyamote_leaves_no_crystal_behind() {
        let mut r = Rig::linked();
        let mut out = Vec::new();
        r.e.together_end(&mut out);
        assert_eq!((sent(&out), shown(&out)), (vec![OFF], vec![false]));
        // One that was left on by a crash goes when Nyamote starts again.
        let mut r = Rig::new();
        r.e.on_param(LINKED, Value::Bool(true));
        assert_eq!(shown(&r.run(2)), [false]);
    }

    #[test]
    fn unlink_when_far_is_told_to_the_server() {
        let mut r = Rig::linked();
        r.set(|n| n.far = true);
        assert_eq!(sent(&r.run(1)), [BridgeMsg::Together { on: true, far: true }]);
        r.set(|n| n.far = false);
        assert_eq!(sent(&r.run(1)), [ON]);
        assert_eq!(r.e.status().integrations.together.linked, ["Fox"]);
    }
}
