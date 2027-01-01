//! Headpat, boop and thrust counters. Headpats and boops come from contact sensors on the avatar.
//! Thrusts come from SPS depth (our own stroke detection) or, on an avatar without SPS, from a thrust
//! counter prefab's number. The bridge counts and sends what it counted; the server keeps the totals.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{BridgeMsg, Count};
use nyamote_protocol::prefabs::{self, CounterKind};
use nyamote_protocol::value::{ParamKind, Value};
use serde::Serialize;

use super::{plain, Action, Engine};
use crate::integrations::xsoverlay::Topic;

/// A counter as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CounterLive {
    pub kind: CounterKind,
    /// Counted since the bridge started.
    pub session: u32,
    /// What it counts from on this avatar: a parameter name, or "SPS". `None`: nothing to count from.
    pub source: Option<String>,
}

/// How a watched parameter feeds a counter.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Feed {
    /// A sensor (bool or float): a touch is a rise above one half.
    Edge(CounterKind),
    /// A counter number (int): each step up is a count.
    Number(CounterKind),
}

/// Counts at most this many from one jump of a counter number, so a reset or a wrap is not a burst.
const MAX_STEP: i32 = 5;
/// A stroke counts once the depth rose this much above the last low point...
const RISE: f32 = 0.08;
/// ...and is past this depth.
const MIN_DEPTH: f32 = 0.05;
/// The next stroke may start once the depth fell this much below the high point.
const FALL: f32 = 0.06;
/// Counts go to the server at most this often.
const SEND_EVERY: Duration = Duration::from_secs(1);

/// Finds strokes in a depth signal: one count per rise, with hysteresis so jitter is not a stroke.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Strokes {
    /// Waiting for the depth to rise (true) or to fall back (false).
    rising: bool,
    low: f32,
    high: f32,
}

impl Default for Strokes {
    fn default() -> Self {
        Self { rising: true, low: 0.0, high: 0.0 }
    }
}

impl Strokes {
    /// The depth now; true when a stroke just counted.
    pub(crate) fn feed(&mut self, depth: f32) -> bool {
        if self.rising {
            self.low = self.low.min(depth);
            if depth - self.low >= RISE && depth > MIN_DEPTH {
                self.rising = false;
                self.high = depth;
                return true;
            }
        } else {
            self.high = self.high.max(depth);
            if self.high - depth >= FALL {
                self.rising = true;
                self.low = depth;
            }
        }
        false
    }
}

/// Counter state kept by the engine.
#[derive(Debug, Default)]
pub(super) struct Counters {
    /// Parameters on this avatar that feed a counter.
    watch: HashMap<String, Feed>,
    /// Where each counter reads from on this avatar, by `CounterKind as usize`.
    sources: [Option<String>; 3],
    /// Thrusts come from the depth of the deepest SPS zone.
    sps: bool,
    strokes: Strokes,
    last: [Option<Instant>; 3],
    session: [u32; 3],
    /// Counted but not sent yet.
    unsent: [u32; 3],
    sent_at: Option<Instant>,
    /// A round number was just reached: news for XSOverlay.
    reached: Option<CounterKind>,
}

/// 10, 25, 50, 100, then every hundred.
fn milestone(before: u32, now: u32) -> bool {
    [10, 25, 50].iter().any(|m| before < *m && now >= *m) || before / 100 < now / 100
}

fn idx(kind: CounterKind) -> usize {
    kind as usize
}

impl Engine {
    /// Work out what each switched-on counter reads from on the avatar worn now. Called when the avatar
    /// or the settings change.
    pub(super) fn refresh_counters(&mut self) {
        self.refit_settings();
        self.refresh_leash();
        let c = &mut self.counters;
        c.watch.clear();
        c.sps = false;
        c.strokes = Strokes::default();
        c.sources = Default::default();
        self.refresh_sps();
        let c = &mut self.counters;
        let Some(a) = &self.avatar else { return };
        let s = &self.integ.settings;
        for kind in CounterKind::ALL {
            let cfg = s.counter(kind);
            if !cfg.enabled {
                continue;
            }
            let wanted = cfg.param.trim();
            let feed = |kind, p: ParamKind| if p == ParamKind::Int { Feed::Number(kind) } else { Feed::Edge(kind) };
            if !wanted.is_empty() {
                // The wearer named the parameter; it counts only if this avatar has it.
                if let Some(p) = a.params.get(wanted).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(wanted))) {
                    c.watch.insert(p.name.clone(), feed(kind, p.kind));
                    c.sources[idx(kind)] = Some(p.name.clone());
                }
                continue;
            }
            if kind == CounterKind::Thrust {
                // A thrust counter prefab's number wins: it is what the wearer sees counted on the avatar.
                // One that keeps its number in bits (bools) cannot be followed, so SPS counts then.
                let number = a.params.values().find(|p| p.kind == ParamKind::Int && prefabs::is_sensor(kind, &p.name));
                if let Some(p) = number {
                    c.watch.insert(p.name.clone(), Feed::Number(kind));
                    c.sources[idx(kind)] = Some(p.name.clone());
                    continue;
                }
                if !self.sps.zones.is_empty() {
                    c.sps = true;
                    c.sources[idx(kind)] = Some("SPS".into());
                }
                continue;
            }
            let sensors: Vec<_> = a.params.values().filter(|p| prefabs::is_sensor(kind, &p.name)).collect();
            for p in &sensors {
                c.watch.insert(p.name.clone(), feed(kind, p.kind));
            }
            c.sources[idx(kind)] = sensors.first().map(|p| p.name.clone());
        }
    }

    /// A parameter changed: count it if it feeds a counter.
    pub(super) fn count_param(&mut self, name: &str, before: Option<Value>, value: Value, now: Instant) {
        let Some(feed) = self.counters.watch.get(name).copied() else { return };
        let (kind, n) = match feed {
            Feed::Number(kind) => {
                let (Some(Value::Int(b)), Value::Int(v)) = (before, value) else { return };
                (kind, v.saturating_sub(b).clamp(0, MAX_STEP) as u32)
            }
            Feed::Edge(kind) => {
                let was = before.map_or(0.0, Value::as_f32);
                (kind, u32::from(was <= 0.5 && value.as_f32() > 0.5))
            }
        };
        // A counter number already counts once per touch; a sensor may flicker.
        self.counted(kind, n, !matches!(feed, Feed::Number(_)), now);
    }

    /// The depth of the deepest SPS zone now, read on every tick.
    pub(super) fn count_depth(&mut self, deepest: f32, now: Instant) {
        if self.counters.sps && self.counters.strokes.feed(deepest) {
            self.counted(CounterKind::Thrust, 1, true, now);
        }
    }

    pub(super) fn count_news(&mut self, out: &mut Vec<Action>) {
        let Some(kind) = self.counters.reached.take() else { return };
        let title = match kind {
            CounterKind::Headpat => "Headpats",
            CounterKind::Boop => "Boops",
            CounterKind::Thrust => "Thrusts",
        };
        let n = self.counters.session[idx(kind)];
        self.vr(out, Topic::Counters, 5, title, format!("{n} so far"));
    }

    fn counted(&mut self, kind: CounterKind, n: u32, sensor: bool, now: Instant) {
        if n == 0 {
            return;
        }
        let c = &mut self.counters;
        if sensor {
            let gap = Duration::from_millis(kind.cooldown_ms());
            if c.last[idx(kind)].is_some_and(|t| now.duration_since(t) < gap) {
                return;
            }
            c.last[idx(kind)] = Some(now);
        }
        let before = c.session[idx(kind)];
        c.session[idx(kind)] += n;
        self.vest_count(kind);
        if kind == CounterKind::Headpat {
            self.kink_patted(n);
            self.close_felt();
        }
        let c = &mut self.counters;
        if milestone(before, c.session[idx(kind)]) {
            c.reached = Some(kind);
        }
        c.unsent[idx(kind)] += n;
    }

    /// Called on the flush tick: what was counted since the last send, at most once a second.
    pub fn take_counts(&mut self, now: Instant) -> Option<Action> {
        let c = &mut self.counters;
        if !self.connected || c.unsent.iter().all(|n| *n == 0) || c.sent_at.is_some_and(|t| now.duration_since(t) < SEND_EVERY) {
            return None;
        }
        c.sent_at = Some(now);
        let unsent = std::mem::take(&mut c.unsent);
        let counts = CounterKind::ALL
            .into_iter()
            .filter(|k| unsent[idx(*k)] > 0)
            .map(|kind| Count { kind, n: unsent[idx(kind)] })
            .collect();
        Some(Action::Server(BridgeMsg::Counted { counts }))
    }

    /// This session's counts, and what the server doesn't know yet.
    pub(super) fn tally(&self) -> [[u32; 3]; 2] {
        [self.counters.session, self.counters.unsent]
    }

    pub(super) fn set_tally(&mut self, t: [[u32; 3]; 2]) {
        [self.counters.session, self.counters.unsent] = t;
    }

    /// The wearer reset a counter: this session's count and the total on the server.
    pub fn reset_counter(&mut self, kind: CounterKind) -> Vec<Action> {
        let c = &mut self.counters;
        c.session[idx(kind)] = 0;
        c.unsent[idx(kind)] = 0;
        if kind == CounterKind::Headpat {
            self.close_forget_pats();
        }
        let mut out = Vec::new();
        self.server(&mut out, BridgeMsg::CounterReset { kind });
        out
    }

    /// Counters that can count on this avatar, for the panel.
    pub(super) fn counters_listed(&self) -> Vec<CounterKind> {
        CounterKind::ALL.into_iter().filter(|k| self.counters.sources[idx(*k)].is_some()).collect()
    }

    /// The switched-on counters, for the window.
    pub(super) fn counters_live(&self) -> Vec<CounterLive> {
        let c = &self.counters;
        CounterKind::ALL
            .into_iter()
            .filter(|k| self.integ.settings.counter(*k).enabled)
            .map(|kind| CounterLive { kind, session: c.session[idx(kind)], source: c.sources[idx(kind)].clone() })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_count_each_rise_once() {
        let mut s = Strokes::default();
        let depths = [0.0, 0.1, 0.3, 0.32, 0.31, 0.2, 0.1, 0.35, 0.4, 0.38, 0.0, 0.5];
        let counted = depths.iter().filter(|d| s.feed(**d)).count();
        assert_eq!(counted, 3);
    }

    #[test]
    fn round_numbers() {
        assert!(milestone(9, 10) && milestone(24, 27) && milestone(99, 100) && milestone(299, 301));
        assert!(!milestone(10, 11) && !milestone(100, 199));
    }

    #[test]
    fn jitter_is_not_a_stroke() {
        let mut s = Strokes::default();
        assert!(s.feed(0.5));
        let jitter = [0.48, 0.5, 0.47, 0.51, 0.49];
        assert!(!jitter.iter().any(|d| s.feed(*d)));
    }
}

#[cfg(test)]
mod engine_tests {
    use nyamote_protocol::prefabs::CounterKind;
    use nyamote_protocol::value::{ParamKind, Value};

    use crate::engine::tests::desc_with;
    use crate::engine::Engine;

    fn engine(params: &[(&str, ParamKind)], on: &[CounterKind]) -> Engine {
        let mut e = Engine::new("t", false);
        let mut s = e.integrations().clone();
        s.counters.headpat.enabled = on.contains(&CounterKind::Headpat);
        s.counters.boop.enabled = on.contains(&CounterKind::Boop);
        s.adult.thrust.enabled = on.contains(&CounterKind::Thrust);
        e.set_integrations(s);
        e.on_avatar(desc_with(params));
        e
    }

    fn session(e: &Engine, kind: CounterKind) -> (u32, Option<String>) {
        let c = e.counters_live().into_iter().find(|c| c.kind == kind).unwrap();
        (c.session, c.source)
    }

    #[test]
    fn a_pat_counts_once_per_touch() {
        let mut e = engine(&[("HeadPat", ParamKind::Bool), ("Hat", ParamKind::Bool)], &[CounterKind::Headpat]);
        e.on_param("HeadPat", Value::Bool(true));
        e.on_param("HeadPat", Value::Bool(false));
        // Too soon after the last: one long pat that flickered.
        e.on_param("HeadPat", Value::Bool(true));
        e.on_param("Hat", Value::Bool(true));
        assert_eq!(session(&e, CounterKind::Headpat), (1, Some("HeadPat".into())));
        assert_eq!(e.counters_listed(), vec![CounterKind::Headpat]);
    }

    #[test]
    fn thrusts_follow_a_counter_number_before_sps() {
        let params = [("ThrustCount", ParamKind::Int), ("OGB/Orf/Vag/PenOthers", ParamKind::Float)];
        let mut e = engine(&params, &[CounterKind::Thrust]);
        e.on_param("ThrustCount", Value::Int(3));
        e.on_param("OGB/Orf/Vag/PenOthers", Value::Float(0.6));
        e.sps_tick(1_000);
        assert_eq!(session(&e, CounterKind::Thrust), (3, Some("ThrustCount".into())));
    }

    #[test]
    fn thrusts_from_sps_depth() {
        let mut e = engine(&[("OGB/Orf/Vag/PenOthers", ParamKind::Float)], &[CounterKind::Thrust]);
        for (i, d) in [0.4, 0.42].into_iter().enumerate() {
            e.on_param("OGB/Orf/Vag/PenOthers", Value::Float(d));
            e.sps_tick(1_000 + i as i64 * 50);
        }
        assert_eq!(session(&e, CounterKind::Thrust), (1, Some("SPS".into())));
    }

    #[test]
    fn someone_near_is_not_a_thrust() {
        let (root, tip) = ("OGB/Orf/Vag/PenOthersNewRoot", "OGB/Orf/Vag/PenOthersNewTip");
        let mut e = engine(&[(root, ParamKind::Float), (tip, ParamKind::Float)], &[CounterKind::Thrust]);
        // A 20 cm plug comes and goes in front of the socket, then goes in.
        for (i, t) in [0.3f32, 0.5, 0.7, 0.9, 0.5, 0.9, 0.6, 0.9].into_iter().enumerate() {
            e.on_param(root, Value::Float(t - 0.2 - 0.001 * (i % 3) as f32));
            e.on_param(tip, Value::Float(t));
            e.sps_tick(1_000 + i as i64 * 50);
        }
        assert_eq!(session(&e, CounterKind::Thrust).0, 0);
        e.on_param(root, Value::Float(0.95));
        e.on_param(tip, Value::Float(1.0));
        e.sps_tick(2_000);
        assert_eq!(session(&e, CounterKind::Thrust).0, 1);
    }

    #[test]
    fn no_sensor_no_count() {
        let mut e = engine(&[("Hat", ParamKind::Bool)], &[CounterKind::Boop]);
        e.on_param("Hat", Value::Bool(true));
        assert_eq!(session(&e, CounterKind::Boop), (0, None));
        assert!(e.counters_listed().is_empty());
    }

    #[test]
    fn the_wearers_own_survives_another_upload_and_none_counts_nothing() {
        let mut e = engine(&[("VF9_My/Pat", ParamKind::Bool), ("HeadPat", ParamKind::Bool), ("ThrustCount", ParamKind::Int), ("OGB/Orf/Vag/PenOthers", ParamKind::Float)], &[CounterKind::Headpat, CounterKind::Thrust]);
        let mut pick = |what: &str, name: &str| {
            let mut s = e.integrations().clone();
            s.counters.headpat.param = name.into();
            s.adult.thrust.param = what.into();
            e.set_integrations(s);
            e.on_param("VF9_My/Pat", Value::Bool(true));
            e.on_param("VF9_My/Pat", Value::Bool(false));
            e.on_param("HeadPat", Value::Bool(true));
            e.on_param("HeadPat", Value::Bool(false));
            [CounterKind::Headpat, CounterKind::Thrust].map(|k| session(&e, k))
        };
        let [pats, thrusts] = pick("-", "VF2_My/Pat");
        assert_eq!((pats, thrusts), ((1, Some("VF9_My/Pat".into())), (0, None)));
        assert_eq!(pick("-", "-")[0], (1, None));
    }
}
