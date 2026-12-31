//! What reaches the haptic vest: viewers' touches, and what the wearer picked to feel on their body.

use super::{Action, Engine};
use crate::integrations::vest::{At, VestCmd, VestLink};
use crate::integrations::xsoverlay::Topic;
use nyamote_protocol::bridge::{Vest, MAX_VEST_TOUCH, VEST_SPOTS};
use nyamote_protocol::prefabs::CounterKind;

/// This close to a finish it pulses, so far apart.
const NEAR: f64 = 0.8;
const EACH: i64 = 1_200;

#[derive(Debug, Default)]
pub(super) struct Felt {
    /// Kicks and contractions now, 0 to 1.
    pub kick: f64,
    pats: bool,
    boops: bool,
    /// Told to the vest last: the heart, the belly, the depth.
    heart: u16,
    belly: u8,
    deep: u8,
    /// A viewer touched since the last quiet.
    touched: bool,
    /// The next heavy pulse.
    pulse_at: i64,
    /// Something from the Kinks card was felt since then.
    pub pressed: bool,
}

impl Engine {
    fn vest_ready(&self) -> bool {
        self.integ.settings.vest.enabled && self.status.integrations.vest == VestLink::Ready
    }

    /// Something may be felt on it now.
    pub(super) fn vest_feels(&self) -> bool {
        self.vest_ready() && !self.body_quiet()
    }

    /// Nothing may be felt now, whatever it comes from: no shock, no toy, no vest.
    pub(super) fn body_quiet(&self) -> bool {
        self.body_still() || self.on_break() || self.caring()
    }

    pub(super) fn body_still(&self) -> bool {
        self.safe_mode || self.panel_lock || self.safety != 0 || self.preg.more.vrc_safe || self.status.integrations.asleep
    }

    pub(super) fn vest_listed(&self) -> Option<Vest> {
        let v = &self.integ.settings.vest;
        (self.vest_ready() && v.max_level > 0).then(|| Vest { name: v.kind.name().into() })
    }

    pub(super) fn vest_link(&mut self, out: &mut Vec<Action>, link: VestLink) {
        if !self.integ.settings.vest.enabled && link != VestLink::NoApp {
            return;
        }
        let was = std::mem::replace(&mut self.status.integrations.vest, link);
        let name = self.integ.settings.vest.kind.name();
        match (was, link) {
            (VestLink::Ready, VestLink::Ready) => {}
            (_, VestLink::Ready) => self.vr(out, Topic::Vest, 30, "Vest connected", name),
            (VestLink::Ready, _) => self.vr(out, Topic::Vest, 30, "Vest disconnected", name),
            _ => {}
        }
        self.push_integrations(out);
    }

    pub(super) fn on_vest_touch(&mut self, mut spots: Vec<u8>, level: u8) -> Vec<Action> {
        let mut out = Vec::new();
        spots.retain(|s| usize::from(*s) < VEST_SPOTS);
        spots.truncate(MAX_VEST_TOUCH);
        if !self.devices_allowed() || self.safety != 0 || self.vest_listed().is_none() || spots.is_empty() || level == 0 {
            return out;
        }
        if !std::mem::replace(&mut self.felt.touched, true) {
            self.vr(&mut out, Topic::Vest, 60, "Viewers touch your vest", "");
        }
        out.push(Action::Vest(VestCmd::Touch { spots, level: level.min(100) }));
        out
    }

    /// The wearer tries it from the window: once over the chest.
    pub fn vest_test(&mut self) -> Vec<Action> {
        if !self.vest_ready() {
            return Vec::new();
        }
        vec![Action::Vest(VestCmd::Touch { spots: vec![0, 1, 2, 3, 4, 5, 6, 7], level: 100 })]
    }

    /// A headpat or a boop was counted.
    pub(super) fn vest_count(&mut self, kind: CounterKind) {
        match kind {
            CounterKind::Headpat => self.felt.pats = true,
            CounterKind::Boop => self.felt.boops = true,
            CounterKind::Thrust => {}
        }
    }

    /// Viewers' touches end with sharing, a safety trigger or safety mode.
    pub(super) fn vest_quiet(&mut self, out: &mut Vec<Action>) {
        let pressed = std::mem::take(&mut self.felt.pressed);
        if std::mem::take(&mut self.felt.touched) || pressed {
            out.push(Action::Vest(VestCmd::Quiet));
        }
    }

    /// Every tick: what the wearer feels now. `deepest`: how deep something is, 0 to 1.
    pub(super) fn vest_tick(&mut self, out: &mut Vec<Action>, deepest: f32, now: i64) {
        let near = self.aroused().map_or(self.react.close, f64::from);
        if self.integ.settings.vest.close && near >= NEAR && self.vest_feels() && !(0..EACH).contains(&(now - self.felt.pulse_at)) {
            self.felt.pulse_at = now;
            self.felt.pressed = true;
            let level = 30 + ((near - NEAR) / (1.0 - NEAR) * 40.0) as u8;
            out.push(Action::Vest(VestCmd::Press { at: At::Low, level, ms: 400 }));
        }
        let v = &self.integ.settings.vest;
        let live = self.vest_feels();
        let percent = |on: bool, l: f64| if live && on { (l.clamp(0.0, 1.0) * 100.0).round() as u8 } else { 0 };
        let heart = if live && v.heart { self.status.integrations.heart_rate.unwrap_or(0) } else { 0 };
        let others = v.feels_others();
        let struggle = percent(others && self.integ.settings.adult.vore.vest, self.vore.felt);
        let belly = percent(v.feels_kicks() && self.integ.settings.pregnancy_on(), self.felt.kick).max(struggle);
        let deep = percent(others && v.deep, f64::from(deepest));
        let touches = live && others && v.touches;
        let f = &mut self.felt;
        if std::mem::replace(&mut f.heart, heart) != heart {
            out.push(Action::Vest(VestCmd::Heart(heart)));
        }
        if std::mem::replace(&mut f.belly, belly) != belly {
            out.push(Action::Vest(VestCmd::Belly(belly)));
        }
        if std::mem::replace(&mut f.deep, deep) != deep {
            out.push(Action::Vest(VestCmd::Deep(deep)));
        }
        if std::mem::take(&mut f.pats) && touches {
            out.push(Action::Vest(VestCmd::Headpat));
        }
        if std::mem::take(&mut f.boops) && touches {
            out.push(Action::Vest(VestCmd::Boop));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ready;
    use super::*;
    use crate::integrations::Event;
    use nyamote_protocol::bridge::{BridgeMsg, ServerMsg};
    use std::time::Instant;

    #[test]
    fn pulses_close_to_a_finish() {
        for (on, close, want) in [(true, 1.0, 3), (true, 0.5, 0), (false, 1.0, 0)] {
            let mut e = ready();
            let mut s = e.integrations().clone();
            (s.vest.enabled, s.vest.close) = (true, on);
            e.set_integrations(s);
            e.on_integration(Event::Vest(VestLink::Ready), Instant::now());
            e.react.close = close;
            let mut out = Vec::new();
            for n in 0..60 {
                e.vest_tick(&mut out, 0.0, 1_790_000_000_000 + n * 50);
            }
            assert_eq!(out.iter().filter(|a| matches!(a, Action::Vest(VestCmd::Press { .. }))).count(), want);
        }
    }

    fn vested() -> Engine {
        let mut e = ready();
        let mut s = e.integrations().clone();
        s.vest.enabled = true;
        s.vest.heart = true;
        s.vest.deep = true;
        s.heart_rate.enabled = true;
        e.set_integrations(s);
        e
    }

    fn touch(e: &mut Engine, spots: &[u8], level: u8) -> Vec<Action> {
        e.on_server(ServerMsg::VestTouch { spots: spots.to_vec(), level }, Instant::now())
    }

    fn felt(e: &mut Engine, deepest: f32) -> Vec<VestCmd> {
        let mut out = Vec::new();
        e.vest_tick(&mut out, deepest, 0);
        out.into_iter().filter_map(|a| if let Action::Vest(c) = a { Some(c) } else { None }).collect()
    }

    #[test]
    fn viewers_touch_only_a_vest_that_is_there() {
        let mut e = vested();
        assert!(touch(&mut e, &[1], 50).is_empty(), "no vest yet");
        let out = e.on_integration(Event::Vest(VestLink::NoVest), Instant::now());
        assert!(!out.iter().any(|a| matches!(a, Action::Server(_))));
        let out = e.on_integration(Event::Vest(VestLink::Ready), Instant::now());
        assert!(out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Integrations(i)) if i.vest.is_some())), "{out:?}");
        let many: Vec<u8> = (30..60).collect();
        assert_eq!(touch(&mut e, &many, 200), [Action::Vest(VestCmd::Touch { spots: (30..38).collect(), level: 100 })]);
        assert!(touch(&mut e, &[77], 50).is_empty() && touch(&mut e, &[1], 0).is_empty());
        let out = e.set_safe_mode(true);
        assert!(out.contains(&Action::Vest(VestCmd::Quiet)), "{out:?}");
        assert!(touch(&mut e, &[1], 50).is_empty(), "safety mode");
        e.set_safe_mode(false);
        assert_eq!(touch(&mut e, &[1], 50).len(), 1);
        let mut s = e.integrations().clone();
        s.vest.enabled = false;
        let out = e.set_integrations(s);
        assert!(out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Integrations(i)) if i.vest.is_none())), "{out:?}");
        assert!(touch(&mut e, &[1], 50).is_empty());
    }

    #[test]
    fn an_owo_vest_waits_for_a_yes_to_kicks_and_other_avatars() {
        use crate::integrations::vest::VestKind;
        let mut e = vested();
        let mut s = e.integrations().clone();
        (s.vest.kind, s.vest.touches, s.vest.kicks, s.vest.heart, s.adult.vore.vest, s.adult.pregnancy.enabled) = (VestKind::Owo, true, true, false, true, true);
        e.set_integrations(s.clone());
        e.on_integration(Event::Vest(VestLink::Ready), Instant::now());
        let all = |e: &mut Engine| {
            (e.felt.kick, e.vore.felt) = (0.5, 0.3);
            e.vest_count(CounterKind::Boop);
            felt(e, 0.5)
        };
        assert!(all(&mut e).is_empty());
        s.vest.owo_kicks = true;
        e.set_integrations(s.clone());
        assert_eq!(all(&mut e), [VestCmd::Belly(50)]);
        (s.vest.owo_kicks, s.vest.owo_others) = (false, true);
        e.set_integrations(s.clone());
        assert_eq!(all(&mut e), [VestCmd::Belly(30), VestCmd::Deep(50), VestCmd::Boop]);
        // The other kind only vibrates, and goes by its own switches.
        (s.vest.kind, s.vest.owo_others) = (VestKind::Bhaptics, false);
        e.set_integrations(s);
        assert_eq!(all(&mut e), [VestCmd::Belly(50), VestCmd::Boop]);
    }

    #[test]
    fn whatever_stops_the_shocks_stops_what_is_felt() {
        let stops: [(&str, fn(&mut Engine, bool)); 5] = [
            ("safety mode", |e, on| drop(e.set_safe_mode(on))),
            ("a safety trigger", |e, on| drop(e.set_safety(2, on))),
            ("VRChat's Safe Mode", |e, on| drop(e.on_vrchat_safe_mode(on))),
            ("the panel lock", |e, on| drop(e.on_param(nyamote_protocol::rules::PANEL_LOCK, nyamote_protocol::Value::Bool(on)))),
            ("asleep", |e, on| drop(e.on_integration(Event::Sleep(Some(on)), Instant::now()))),
        ];
        for (what, stop) in stops {
            let mut e = vested();
            let mut s = e.integrations().clone();
            s.vest.touches = true;
            s.sleep.enabled = true;
            e.set_integrations(s);
            e.on_integration(Event::Vest(VestLink::Ready), Instant::now());
            e.on_integration(Event::HeartRate(Some(80)), Instant::now());
            assert_eq!(felt(&mut e, 0.5), [VestCmd::Heart(80), VestCmd::Deep(50)]);
            stop(&mut e, true);
            e.vest_count(CounterKind::Boop);
            assert_eq!(felt(&mut e, 0.5), [VestCmd::Heart(0), VestCmd::Deep(0)], "{what}");
            assert!(!e.vest_feels(), "{what}");
            stop(&mut e, false);
            assert_eq!(felt(&mut e, 0.5), [VestCmd::Heart(80), VestCmd::Deep(50)], "{what} is over");
        }
    }

    #[test]
    fn the_wearer_feels_what_they_picked() {
        let mut e = vested();
        assert!(felt(&mut e, 0.5).is_empty(), "no vest yet");
        e.on_integration(Event::Vest(VestLink::Ready), Instant::now());
        e.on_integration(Event::HeartRate(Some(80)), Instant::now());
        assert_eq!(felt(&mut e, 0.5), [VestCmd::Heart(80), VestCmd::Deep(50)]);
        assert!(felt(&mut e, 0.5).is_empty(), "nothing new");
        e.vest_count(CounterKind::Headpat);
        assert!(felt(&mut e, 0.5).is_empty(), "touches are off");
        e.set_safe_mode(true);
        assert_eq!(felt(&mut e, 0.5), [VestCmd::Heart(0), VestCmd::Deep(0)]);
        e.set_safe_mode(false);
        let mut s = e.integrations().clone();
        s.vest.touches = true;
        s.vest.heart = false;
        e.set_integrations(s);
        e.vest_count(CounterKind::Headpat);
        assert_eq!(felt(&mut e, 0.0), [VestCmd::Headpat]);
    }
}
