//! Toy patterns between two wearers in game (SPEC "Toy patterns"). The sender's avatar says a number from the
//! server while their pattern plays, and the other bridge reports hearing it, for its own wearer only. The
//! server looks whether that wearer allowed the sender, and then sends levels like a viewer's: sharing, Safety
//! mode, the panel lock and the wearer's maximum hold as always. Not hearing the number ends it.

use nyamote_protocol::bridge::{BridgeMsg, NoticeLevel, PatternBy, PatternShape, PATTERN_POINTS, PATTERN_SLOTS};
use nyamote_protocol::value::Value;
use serde::Serialize;

use super::{Action, Engine};
use crate::nearby::Signal;

/// The number is said again this often.
const AGAIN: i64 = 8_000;
/// The server answers within this.
const PATIENCE: i64 = 10_000;
/// Two reports of a number are this far apart.
const HEARD_GAP: i64 = 2_000;
/// The server ends a pattern in time. If it doesn't, the bridge does.
const SLACK: i64 = 15_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PatternSent {
    pub slot: u8,
    pub name: String,
    /// Who feels it now.
    pub on: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PatternLive {
    /// The wearer's own that plays for others.
    pub sent: Option<PatternSent>,
    /// Someone else's on the wearer's toys.
    pub by: Option<PatternBy>,
    /// The saved ones, for what the bridge plays by itself.
    pub saved: Vec<(i64, String)>,
}

#[derive(Debug, Default)]
pub(super) struct Patterns {
    pub shapes: Vec<PatternShape>,
    pub live: PatternLive,
    code: Option<u16>,
    /// The number is said next then, or without one yet: the wait for it is over.
    next: i64,
    heard_at: i64,
    /// `by` ends then at the latest.
    until: i64,
    now: i64,
}

impl Engine {
    fn patterns_on(&self) -> bool {
        let n = &self.integ.settings.nearby;
        n.enabled && n.patterns && self.connected && !self.safe_mode && self.safety == 0
    }

    pub(super) fn on_patterns(&mut self, mut list: Vec<PatternShape>) {
        list.truncate(200);
        list.retain(|p| !p.steps.is_empty());
        for p in &mut list {
            p.steps.truncate(PATTERN_POINTS);
            p.name = crate::vore::clean_name(&p.name);
        }
        self.patterns.live.saved = list.iter().map(|p| (p.id, p.name.clone())).collect();
        self.patterns.shapes = list;
    }

    pub(super) fn pattern_shape(&self, id: i64) -> Option<&PatternShape> {
        self.patterns.shapes.iter().find(|p| p.id == id)
    }

    /// Whether someone else's may play on the wearer's toys now.
    fn patterns_felt(&self) -> bool {
        self.patterns_on() && self.devices_allowed() && !self.body_quiet() && !self.status.integrations.toys.is_empty()
    }

    /// The menu's number changed: 1 to 6 for a pattern, one more for stop, 0 when the button is let go.
    pub(super) fn pattern_param(&mut self, before: Option<Value>, value: Value, out: &mut Vec<Action>) {
        let n = value.as_f32();
        if before.is_none_or(|b| b.as_f32() == n) || n < 1.0 {
            return;
        }
        self.pattern_send(out, Some(n as u8).filter(|n| (1..=PATTERN_SLOTS).contains(n)));
    }

    pub(super) fn pattern_send(&mut self, out: &mut Vec<Action>, slot: Option<u8>) {
        let was = std::mem::take(&mut self.patterns.live.sent).is_some();
        self.patterns.code = None;
        let Some(slot) = slot else {
            if was {
                self.server(out, BridgeMsg::PatternSend { slot: None });
            }
            return;
        };
        if !self.patterns_on() || !self.nearby.live.ready {
            let body = if self.nearby.live.ready { "Turn on \"Toy patterns\" under Avatar Comms first." } else { "It needs \"Talk to other avatars\" from our Unity package." };
            return self.notice(out, NoticeLevel::Warn, "No pattern sent".into(), body.into());
        }
        self.patterns.live.sent = Some(PatternSent { slot, name: String::new(), on: Vec::new() });
        self.patterns.next = self.patterns.now + PATIENCE;
        self.server(out, BridgeMsg::PatternSend { slot: Some(slot) });
    }

    /// The wearer ends what someone plays on their toys. Works always.
    pub(super) fn pattern_refuse(&mut self, out: &mut Vec<Action>) {
        if self.patterns.live.by.take().is_some() {
            out.extend(self.stop_toys());
            self.server(out, BridgeMsg::PatternStop);
        }
    }

    pub(super) fn on_pattern_code(&mut self, code: Option<u16>, name: &str, on: &[String]) {
        let p = &mut self.patterns;
        let Some(sent) = p.live.sent.as_mut() else { return };
        if code.is_none() {
            (p.live.sent, p.code) = (None, None);
            return;
        }
        sent.name = crate::vore::clean_name(name);
        sent.on = on.iter().map(|n| crate::vore::clean_name(n)).filter(|n| !n.is_empty()).take(20).collect();
        if p.code != code {
            (p.code, p.next) = (code, 0);
        }
    }

    pub(super) fn on_pattern_plays(&mut self, out: &mut Vec<Action>, by: Option<PatternBy>) {
        let by = by.map(|b| PatternBy { name: crate::vore::clean_name(&b.name), pattern: crate::vore::clean_name(&b.pattern) });
        if let Some(b) = &by {
            let title = format!("{} plays a pattern on your toys", self.meet_name(&b.name));
            self.notice(out, NoticeLevel::Info, title, b.pattern.clone());
            self.patterns.until = self.patterns.now + i64::from(self.pattern_secs()) * 1000 + SLACK;
        }
        self.patterns.live.by = by;
    }

    fn pattern_secs(&self) -> u16 {
        u16::from(self.integ.settings.nearby.pattern_min.clamp(1, 30)) * 60
    }

    pub(super) fn pattern_heard(&mut self, out: &mut Vec<Action>, code: u16) {
        let now = self.patterns.now;
        // The wearer's own can come back from a mirror avatar.
        if code == 0 || self.patterns.code == Some(code) || !self.patterns_felt() || now - self.patterns.heard_at < HEARD_GAP {
            return;
        }
        self.patterns.heard_at = now;
        let secs = self.pattern_secs();
        self.server(out, BridgeMsg::PatternHeard { code, secs });
    }

    pub(super) fn pattern_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        self.patterns.now = now;
        if self.patterns.live.by.is_some() && (!self.patterns_felt() || now >= self.patterns.until) {
            self.pattern_refuse(out);
        }
        if self.patterns.live.sent.is_none() {
            return;
        }
        if !self.patterns_on() || !self.nearby.live.ready {
            return self.pattern_send(out, None);
        }
        if now < self.patterns.next {
            return;
        }
        if let Some(code) = self.patterns.code {
            self.patterns.next = now + AGAIN;
            self.near_say(Signal::Pattern(code));
        } else {
            self.pattern_send(out, None);
            self.notice(out, NoticeLevel::Warn, "No answer from the server".into(), "Try again in a moment.".into());
        }
    }

    /// The server is gone, and with it what played.
    pub(super) fn patterns_lost(&mut self) {
        (self.patterns.live, self.patterns.code) = (PatternLive::default(), None);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nyamote_protocol::bridge::ServerMsg;
    use nyamote_protocol::value::ParamKind;

    use super::super::integ::vibe;
    use super::super::meet::MeetCmd;
    use super::super::tests::{desc_with, ready};
    use super::super::{OscOut, StopReason, Vrc};
    use super::*;
    use crate::integrations::{Event, ToySource};
    use crate::nearby::{NearbySettings, Voice, IN, OUT, PATTERN};

    const T0: i64 = 1_790_000_000_000;

    struct Rig {
        e: Engine,
        now: i64,
        other: Voice,
    }

    impl Rig {
        fn new(change: impl Fn(&mut NearbySettings)) -> Self {
            let mut e = ready();
            let mut s = e.integrations().clone();
            (s.nearby.enabled, s.nearby.patterns) = (true, true);
            (s.adult.toys.enabled, s.adult.toys.max_level) = (true, 40);
            change(&mut s.nearby);
            e.set_vrchat(Vrc::Files);
            e.set_integrations(s);
            let names: Vec<String> = (0..8).flat_map(|i| [format!("{OUT}{i}"), format!("{IN}{i}")]).collect();
            let mut params: Vec<(&str, ParamKind)> = names.iter().map(|n| (n.as_str(), ParamKind::Bool)).collect();
            params.push((PATTERN, ParamKind::Int));
            e.on_avatar(desc_with(&params));
            e.on_param(PATTERN, Value::Int(0));
            e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![vibe("bp:0")] }, Instant::now());
            let mut r = Self { e, now: T0, other: Voice::default() };
            r.run(1);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<Action> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.now += 50;
                if let Some(b) = self.other.tick(self.now) {
                    for i in 0..8 {
                        self.e.on_param(&format!("{IN}{i}"), Value::Bool(b >> i & 1 == 1));
                    }
                }
                out.extend(self.e.sps_tick(self.now).0);
            }
            out
        }

        fn press(&mut self, n: i32) -> Vec<Action> {
            let out = self.e.on_param(PATTERN, Value::Int(n));
            assert!(self.e.on_param(PATTERN, Value::Int(0)).iter().all(|a| !matches!(a, Action::Server(BridgeMsg::PatternSend { .. }))));
            out
        }

        fn server(&mut self, m: ServerMsg) -> Vec<Action> {
            self.e.on_server(m, Instant::now())
        }
    }

    fn sent(out: &[Action]) -> Vec<BridgeMsg> {
        out.iter().filter_map(|a| if let Action::Server(m @ (BridgeMsg::PatternSend { .. } | BridgeMsg::PatternHeard { .. } | BridgeMsg::PatternStop)) = a { Some(m.clone()) } else { None }).collect()
    }

    fn says(out: &[Action]) -> usize {
        // Every message begins with the step mark 1: line 6 on, line 7 off.
        out.iter().filter(|a| matches!(a, Action::Osc(OscOut::Param { name, value: Value::Bool(true) }) if *name == format!("{OUT}7"))).count()
    }

    fn code(code: Option<u16>) -> ServerMsg {
        ServerMsg::PatternCode { code, name: "Wave".into(), on: vec!["Bo".into()] }
    }

    fn plays() -> ServerMsg {
        ServerMsg::PatternPlays { by: Some(PatternBy { name: "Ash".into(), pattern: "Wave".into() }) }
    }

    #[test]
    fn a_menu_button_sends_a_pattern_until_stop() {
        let mut r = Rig::new(|_| {});
        assert_eq!(sent(&r.press(2)), [BridgeMsg::PatternSend { slot: Some(2) }]);
        assert_eq!(says(&r.run(3)), 0, "no number yet");
        r.server(code(Some(700)));
        assert!(says(&r.run(30)) > 6, "again and again");
        assert_eq!(r.e.patterns.live.sent.as_ref().map(|s| (s.name.as_str(), s.on.len())), Some(("Wave", 1)));
        assert_eq!(sent(&r.press(i32::from(PATTERN_SLOTS) + 1)), [BridgeMsg::PatternSend { slot: None }]);
        r.run(8);
        assert_eq!(says(&r.run(20)), 0);
        assert!(sent(&r.press(7)).is_empty(), "nothing to stop");
        // The server ends it: played once, or an empty button.
        r.press(1);
        r.server(code(Some(701)));
        r.server(code(None));
        assert!(r.e.patterns.live.sent.is_none());
        // No answer.
        r.press(1);
        assert_eq!(sent(&r.run(12)), [BridgeMsg::PatternSend { slot: None }]);
        // Odd numbers from the avatar.
        assert!(sent(&r.press(-3)).is_empty() && sent(&r.press(200)).is_empty());
    }

    #[test]
    fn someone_elses_number_is_only_reported_while_toys_may_run() {
        let mut r = Rig::new(|n| n.pattern_min = 5);
        r.other.say(Signal::Pattern(700));
        let out = r.run(6);
        assert_eq!(sent(&out), [BridgeMsg::PatternHeard { code: 700, secs: 300 }]);
        assert!(!out.iter().any(|a| matches!(a, Action::Toy { .. })), "a signal alone moves nothing");
        for off in 0..8 {
            let mut r = Rig::new(|n| match off {
                0 => n.enabled = false,
                1 => n.patterns = false,
                _ => {}
            });
            match off {
                2 => drop(r.e.set_safe_mode(true)),
                3 => drop(r.e.set_safety(1, true)),
                4 => drop(r.e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(true))),
                5 => drop(r.e.set_sharing(false, StopReason::Wearer)),
                6 => drop(r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![] }, Instant::now())),
                7 => r.e.preg_vrc_safe(true),
                _ => {}
            }
            r.other.say(Signal::Pattern(700));
            assert!(sent(&r.run(8)).is_empty(), "{off}");
        }
        assert_eq!((NearbySettings::default().patterns, NearbySettings::default().pattern_min), (false, 2));
    }

    #[test]
    fn the_wearers_maximum_holds_and_they_can_always_end_it() {
        let toys = |out: &[Action]| out.iter().filter_map(|a| if let Action::Toy { level, .. } = a { Some(*level) } else { None }).collect::<Vec<_>>();
        let level = || ServerMsg::ToyLevel { toy: "bp:0".into(), function: 0, level: 1.0 };
        let mut r = Rig::new(|_| {});
        r.server(plays());
        assert_eq!(toys(&r.server(level())), [0.4]);
        let out = r.e.meet_command(MeetCmd::PatternStop);
        assert_eq!((toys(&out), sent(&out)), (vec![0.0], vec![BridgeMsg::PatternStop]));
        assert!(sent(&r.e.meet_command(MeetCmd::PatternStop)).is_empty());
        // Turned off meanwhile.
        r.server(plays());
        r.server(level());
        let mut s = r.e.integrations().clone();
        s.nearby.patterns = false;
        r.e.set_integrations(s);
        let out = r.run(1);
        assert_eq!((toys(&out), sent(&out)), (vec![0.0], vec![BridgeMsg::PatternStop]));
        // A server that never ends it.
        let mut r = Rig::new(|n| n.pattern_min = 1);
        r.server(plays());
        r.server(level());
        assert!(sent(&r.run(60)).is_empty());
        assert_eq!(toys(&r.run(20)), [0.0]);
        // The server says it is over, or goes away.
        r.server(plays());
        r.server(ServerMsg::PatternPlays { by: None });
        assert!(r.e.patterns.live.by.is_none());
        r.server(plays());
        r.e.on_disconnected(super::super::Link::Connecting);
        assert_eq!(r.e.patterns.live, PatternLive::default());
    }
}
