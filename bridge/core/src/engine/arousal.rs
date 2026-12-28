//! The Z Arousal Framework: an avatar add-on that keeps how aroused the wearer is, 0 to 1, raises it while they
//! are touched, and lets them climax near the top. Nyamote reads it and tells it what it can't feel itself.
//! Its own engine does the raising, so the sensitivity set on the avatar stays.

use nyamote_protocol::prefabs::words;
use nyamote_protocol::value::{ParamKind, Value};
use serde::{Deserialize, Serialize};

use super::cum::plain;
use super::{Action, Engine};

/// From here on it is a climax.
const TOP: f32 = 0.95;
/// Toys that viewers use don't bring it further.
const EDGE: f32 = 0.9;
const IN: f32 = 0.05;
/// Version 2 never goes below this with its erection locked.
const KEPT: f32 = 0.51;
/// Several climaxes this close are one.
const ONCE: i64 = 60_000;
const LOAD_GRACE: i64 = 5_000;
/// After a finish it stays up this long before "calm down" lowers it.
const AFTER: i64 = 8_000;
/// How often the framework is told again that they are touched.
const AGAIN: i64 = 250;
const LATELY: i64 = 30_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArousalSettings {
    pub enabled: bool,
    /// A climax of the avatar counts as the wearer finishing.
    pub count: bool,
    /// The wearer finishing makes the avatar climax.
    pub finish: bool,
    /// Back to zero after a finish.
    pub calm: bool,
    /// SPS depth arouses.
    pub depth: bool,
    /// Toys that viewers use arouse.
    pub toys: bool,
}

impl Default for ArousalSettings {
    fn default() -> Self {
        Self { enabled: false, count: true, finish: true, calm: true, depth: false, toys: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ArousalLive {
    /// The avatar has it.
    pub found: bool,
    /// In steps of 5 percent.
    pub pct: u8,
    /// The wearer locked it.
    pub locked: bool,
}

#[derive(Debug, Default)]
pub(super) struct Arousal {
    level: Option<String>,
    lock: Option<String>,
    touch: Option<String>,
    /// "Prevent Orgasms", and in version 2 "Lock Erection".
    cap: Option<String>,
    keep: Option<String>,
    /// The sensors of the framework, one for each part.
    parts: Vec<String>,
    loaded_at: Option<i64>,
    /// VRChat told of a climax since the last tick.
    climax: bool,
    /// The last finish, whoever noticed it.
    last: Option<i64>,
    /// When to calm down, and whether the climax was ours.
    calm_at: Option<i64>,
    ours: bool,
    /// We say that they are touched.
    touching: bool,
    touch_at: i64,
    live: ArousalLive,
}

impl Engine {
    pub(super) fn arousal_loaded(&mut self) {
        self.arousal = Arousal { live: self.arousal.live.clone(), ..Arousal::default() };
    }

    pub(super) fn refresh_arousal(&mut self) {
        let z = &mut self.arousal;
        (z.level, z.lock, z.touch, z.cap, z.keep, z.parts) = Default::default();
        let Some(a) = self.avatar.as_ref().filter(|_| self.integ.settings.adult.arousal.enabled) else { return };
        // Its versions write the same names with other capitals.
        let named = |name: &str, kind| a.params.values().find(|p| p.kind == kind && p.access.writable() && plain(&p.name).eq_ignore_ascii_case(name)).map(|p| p.name.clone());
        z.level = named("ZArousal", ParamKind::Float);
        z.lock = named("ZLockArousal", ParamKind::Bool);
        z.cap = named("SoftCap", ParamKind::Bool);
        z.keep = named("ZLockErection", ParamKind::Bool);
        z.touch = named("ZisStimulated", ParamKind::Bool);
        z.parts = a.params.values().filter(|p| p.kind == ParamKind::Bool && plain(&p.name).starts_with("ZisStimulated") && words(plain(&p.name)).len() > 2).map(|p| p.name.clone()).collect();
    }

    /// How aroused the avatar is, if it keeps that.
    pub(super) fn aroused(&self) -> Option<f32> {
        let v = self.avatar_value(self.arousal.level.as_ref()?)?.as_f32();
        v.is_finite().then_some(v.clamp(0.0, 1.0))
    }

    /// A value from VRChat. What we or a viewer set never comes by here as a change.
    pub(super) fn arousal_param(&mut self, name: &str, before: Option<Value>, value: Value) {
        if self.arousal.level.as_deref() == Some(name) && value.as_f32() >= TOP && before.is_some_and(|b| b.as_f32() < TOP) {
            self.arousal.climax = true;
        }
    }

    /// The wearer finished, noticed in another way.
    pub(super) fn arousal_came(&mut self, out: &mut Vec<Action>, now: i64) {
        let cfg = &self.integ.settings.adult.arousal;
        let Some(level) = self.arousal.level.clone().filter(|_| cfg.enabled) else { return };
        let (finish, locked) = (cfg.finish, self.arousal_locked() || self.arousal_on(&self.arousal.cap));
        let new = self.arousal.last.is_none_or(|t| now - t >= ONCE);
        if new && finish && !locked && !self.safe_mode && self.safety == 0 && self.aroused().is_some_and(|v| v < TOP) {
            self.own_set(out, &level, Value::Float(1.0));
            self.arousal.ours = true;
        }
        if new {
            self.arousal.last = Some(now);
            self.arousal.calm_at = Some(now + AFTER);
        }
    }

    fn arousal_on(&self, name: &Option<String>) -> bool {
        name.as_ref().and_then(|l| self.avatar_value(l)).is_some_and(|v| v.as_f32() > 0.5)
    }

    fn arousal_locked(&self) -> bool {
        self.arousal_on(&self.arousal.lock)
    }

    /// Called every ~50 ms. True when the window has something new to show.
    pub(super) fn arousal_tick(&mut self, out: &mut Vec<Action>, deepest: f32, now: i64) -> bool {
        let cfg = self.integ.settings.adult.arousal.clone();
        let loaded = *self.arousal.loaded_at.get_or_insert(now);
        let stop = !cfg.enabled || self.safe_mode || self.safety != 0;
        if std::mem::take(&mut self.arousal.climax) && cfg.enabled && now - loaded >= LOAD_GRACE && self.arousal.last.is_none_or(|t| now - t >= ONCE) {
            self.arousal.last = Some(now);
            self.arousal.calm_at = Some(now + AFTER);
            self.react.spent = true;
            self.close_came(out);
            if cfg.count {
                let more = self.vore_boost() > 1.0;
                self.sps_said(out, now, None);
                if self.cum.plug_at().is_some_and(|t| now - t <= LATELY) {
                    self.sire_said(out, now, None);
                }
                self.cum_start(out, false, more, None);
            }
        }
        // One we started ends at once when it has to stop.
        if self.arousal.calm_at.is_some_and(|t| now >= t || (stop && self.arousal.ours)) {
            let lower = self.arousal.ours && stop || cfg.enabled && cfg.calm && !self.arousal_locked();
            self.arousal.calm_at = None;
            if let (true, Some(level)) = (lower, self.arousal.level.clone()) {
                let rest = if self.arousal_on(&self.arousal.keep) { KEPT } else { 0.0 };
                self.own_set(out, &level, Value::Float(rest));
            }
            self.arousal.ours = false;
        }
        self.arousal_touch(out, &cfg, deepest, stop, now);
        let live = ArousalLive {
            found: self.arousal.level.is_some(),
            pct: self.aroused().map_or(0, |v| (v * 20.0).round() as u8 * 5),
            locked: self.arousal_locked(),
        };
        let new = live != self.arousal.live;
        if new {
            self.arousal.live = live.clone();
            self.status.integrations.arousal = live;
        }
        new
    }

    /// Tell the framework that they are touched, while a toy runs or someone is in.
    fn arousal_touch(&mut self, out: &mut Vec<Action>, cfg: &ArousalSettings, deepest: f32, stop: bool, now: i64) {
        let Some(name) = self.arousal.touch.clone() else { return };
        let toy = cfg.toys && self.viewer_toys() > 0.0 && self.aroused().is_some_and(|v| v < EDGE);
        let hot = self.kink_arousal().is_some_and(|most| self.aroused().is_some_and(|v| v < most));
        // Not while it calms down after a finish.
        let want = !stop && !self.arousal_locked() && self.arousal.calm_at.is_none() && (toy || hot || cfg.depth && deepest > IN);
        let is = self.avatar_value(&name).is_some_and(|v| v.as_f32() > 0.5);
        if want {
            // One of its own sensors letting go takes ours away too.
            if !is && (0..AGAIN).contains(&(now - self.arousal.touch_at)) {
                return;
            }
            if !is {
                self.arousal.touch_at = now;
                self.arousal.touching = true;
                self.own_set(out, &name, Value::Bool(true));
            }
        } else if std::mem::take(&mut self.arousal.touching) && is {
            self.arousal_let_go(out, &name);
        }
    }

    /// Unless one of its own sensors feels something.
    fn arousal_let_go(&mut self, out: &mut Vec<Action>, name: &str) {
        if !self.arousal.parts.iter().any(|p| self.avatar_value(p).is_some_and(|v| v.as_f32() > 0.5)) {
            self.own_set(out, name, Value::Bool(false));
        }
    }

    pub fn arousal_end(&mut self, out: &mut Vec<Action>) {
        if let (true, Some(name)) = (std::mem::take(&mut self.arousal.touching), self.arousal.touch.clone()) {
            self.arousal_let_go(out, &name);
        }
        if let (true, Some(level)) = (std::mem::take(&mut self.arousal.ours), self.arousal.level.clone()) {
            self.own_set(out, &level, Value::Float(0.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, male, ready};
    use super::super::OscOut;
    use super::*;
    use crate::integrations::IntegrationSettings;
    use ParamKind::{Bool, Float};

    const PLUG: &str = "OGB/Pen/P/PenOthers";
    const FRAMEWORK: &[(&str, ParamKind)] = &[
        (PLUG, Float), ("ZArousal", Float), ("Zlockarousal", Bool), ("ZisStimulated", Bool), ("ZisStimulatedDick", Bool), ("ZisStimulatedAss", Bool),
        ("ResetArousal", Bool), ("OrgasmFlag", Bool), ("SoftCap", Bool), ("ZLockErection", Bool), ("Cock_Throb", Bool),
    ];

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(change: impl Fn(&mut IntegrationSettings)) -> Self {
            let mut s = IntegrationSettings::default();
            (s.adult.arousal.enabled, s.adult.sps.enabled) = (true, true);
            male(&mut s);
            change(&mut s);
            let mut e = ready();
            e.set_integrations(s);
            e.on_avatar(desc_with(FRAMEWORK));
            let mut r = Self { e, now: 1_790_000_000_000 };
            r.run(6);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<(String, f32)> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.now += 50;
                out.extend(self.e.sps_tick(self.now).0);
            }
            sent(out)
        }

        /// The avatar changes it by itself.
        fn level(&mut self, v: f32) {
            self.e.on_param("ZArousal", Value::Float(v));
        }

        fn deep(&mut self, v: f32) {
            self.e.on_param(PLUG, Value::Float(v));
        }

        fn came(&mut self) -> u64 {
            u64::from(self.e.sps_view(self.now).total.came)
        }

        fn toy(&mut self, l: f32) {
            match l > 0.0 {
                true => self.e.integ.toy_levels.insert(("intiface:0".into(), 0), l),
                false => self.e.integ.toy_levels.remove(&("intiface:0".into(), 0)),
            };
        }
    }

    fn sent(out: Vec<Action>) -> Vec<(String, f32)> {
        out.into_iter().filter_map(|a| match a { Action::Osc(OscOut::Param { name, value }) => Some((name, value.as_f32())), _ => None }).collect()
    }

    fn only(l: &[(String, f32)], name: &str) -> Vec<f32> {
        l.iter().filter(|(n, _)| n == name).map(|(_, v)| *v).collect()
    }

    #[test]
    fn a_climax_counts_once_and_then_it_calms_down() {
        let mut r = Rig::new(|_| ());
        r.deep(0.8);
        r.run(1);
        r.level(0.9);
        r.run(1);
        assert_eq!(r.came(), 0);
        r.level(1.0);
        r.run(1);
        assert_eq!(r.came(), 1);
        r.level(0.94);
        r.level(0.96);
        assert_eq!(only(&r.run(10), "ZArousal"), [0.0]);
        assert_eq!(r.came(), 1);

        let mut r = Rig::new(|s| (s.adult.arousal.count, s.adult.arousal.calm) = (false, false));
        r.deep(0.8);
        r.run(1);
        r.level(1.0);
        assert!(only(&r.run(10), "ZArousal").is_empty());
        assert_eq!(r.came(), 0);
    }

    #[test]
    fn a_viewer_setting_it_never_counts() {
        let mut r = Rig::new(|_| ());
        r.deep(0.8);
        r.run(1);
        // As `apply_set` leaves it, and then the avatar moves it a little.
        r.e.own_set(&mut Vec::new(), "ZArousal", Value::Float(1.0));
        r.level(1.0);
        r.level(0.99);
        r.run(1);
        assert_eq!(r.came(), 0);
    }

    #[test]
    fn finishing_makes_the_avatar_climax_unless_it_is_locked() {
        let mut r = Rig::new(|_| ());
        let mut out = Vec::new();
        r.e.arousal_came(&mut out, r.now);
        r.e.arousal_came(&mut out, r.now);
        assert_eq!(only(&sent(out), "ZArousal"), [1.0]);
        assert_eq!(only(&r.run(9), "ZArousal"), [0.0]);
        assert_eq!(r.came(), 0, "ours is no second one");
        r.run(60);
        r.e.on_param("Zlockarousal", Value::Bool(true));
        let mut out = Vec::new();
        r.e.arousal_came(&mut out, r.now);
        assert!(out.is_empty() && only(&r.run(9), "ZArousal").is_empty());
    }

    #[test]
    fn its_own_switches_win() {
        let mut r = Rig::new(|_| ());
        r.e.on_param("SoftCap", Value::Bool(true));
        let mut out = Vec::new();
        r.e.arousal_came(&mut out, r.now);
        assert!(out.is_empty(), "no orgasm while they are prevented");
        let mut r = Rig::new(|_| ());
        r.e.on_param("ZLockErection", Value::Bool(true));
        r.e.arousal_came(&mut Vec::new(), r.now);
        assert_eq!(only(&r.run(9), "ZArousal"), [0.51]);
    }

    #[test]
    fn safety_mode_ends_ours_at_once() {
        let mut r = Rig::new(|s| s.adult.arousal.calm = false);
        r.e.arousal_came(&mut Vec::new(), r.now);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.run(1), "ZArousal"), [0.0]);
        r.now += ONCE;
        let mut out = Vec::new();
        r.e.arousal_came(&mut out, r.now);
        assert!(out.is_empty());
    }

    #[test]
    fn toys_and_depth_arouse_and_let_go() {
        let mut r = Rig::new(|_| ());
        r.toy(0.5);
        r.deep(0.8);
        assert!(only(&r.run(2), "ZisStimulated").is_empty(), "off until switched on");
        let mut r = Rig::new(|s| (s.adult.arousal.toys, s.adult.arousal.depth) = (true, true));
        r.toy(0.5);
        assert_eq!(only(&r.run(2), "ZisStimulated"), [1.0]);
        r.level(0.92);
        assert_eq!(only(&r.run(1), "ZisStimulated"), [0.0], "a viewer's toy stops short of a climax");
        r.deep(0.8);
        assert_eq!(only(&r.run(1), "ZisStimulated"), [1.0]);
        // A sensor of the framework let go.
        r.e.on_param("ZisStimulated", Value::Bool(false));
        assert_eq!(only(&r.run(1), "ZisStimulated"), [1.0]);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.run(1), "ZisStimulated"), [0.0]);
        r.e.set_safe_mode(false);
        r.level(0.2);
        r.run(1);
        r.e.on_param("ZisStimulatedAss", Value::Bool(true));
        r.deep(0.0);
        r.toy(0.0);
        assert!(only(&r.run(1), "ZisStimulated").is_empty(), "someone still touches them");
    }

    #[test]
    fn throbbing_follows_it() {
        let mut r = Rig::new(|s| s.adult.sps.reacts.throb = true);
        assert!(only(&r.run(1), "Cock_Throb").is_empty());
        r.level(0.7);
        assert_eq!(only(&r.run(1), "Cock_Throb"), [1.0]);
        r.level(0.3);
        assert_eq!(only(&r.run(1), "Cock_Throb"), [0.0]);
    }

    #[test]
    fn throbbing_stops_after_a_finish_also_without_calming_down() {
        let set = |s: &mut IntegrationSettings| (s.adult.sps.reacts.throb, s.adult.arousal.calm) = (true, false);
        // The avatar gets there by itself, or Nyamote notices it and sets the level to the top.
        for ours in [false, true] {
            let mut r = Rig::new(set);
            r.deep(0.8);
            r.level(0.7);
            assert_eq!(only(&r.run(1), "Cock_Throb"), [1.0]);
            if ours {
                assert!(r.e.sps_said(&mut Vec::new(), r.now, None));
                assert_eq!(r.e.aroused(), Some(1.0));
            } else {
                r.level(1.0);
            }
            assert_eq!(only(&r.run(20), "Cock_Throb"), [0.0], "{ours}: it stays at the top");
            // It goes down by itself, and up again.
            r.level(0.5);
            assert!(only(&r.run(1), "Cock_Throb").is_empty());
            r.level(0.7);
            assert_eq!(only(&r.run(1), "Cock_Throb"), [1.0]);
        }
    }

    #[test]
    fn nothing_happens_without_the_framework_or_while_off() {
        let mut r = Rig::new(|s| s.adult.arousal.enabled = false);
        r.deep(0.8);
        r.run(1);
        r.level(1.0);
        assert!(r.run(10).is_empty() && !r.e.status.integrations.arousal.found);
        assert_eq!(r.came(), 0);
    }
}
