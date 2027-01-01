//! Sweat: the avatar's sweat slider follows what the wearer goes through. Made for RealSweat, whose drops, steam and
//! breath all go by one amount; any other slider can be picked. Its own Auto Mode wins, unless the wearer lets us
//! switch it off meanwhile. The wearer's own amount is the least, and comes back when it ends.

use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::ParamKind;
use serde::{Deserialize, Serialize};

use super::cum::plain;
use super::hold::Who;
use super::{Action, Engine};

const AMOUNT: &str = "Cooki/SweatAmount";
const AUTO: &str = "Cooki/SweatAuto";
const SHOWN: &str = "Cooki/SweatEnable";

/// Between two values sent.
const EVERY: i64 = 500;
/// From dry to soaked, and dry again, in seconds.
const BUILDS: f64 = 90.0;
const DRIES: f64 = 240.0;
/// How wet growing makes them, and being in heat.
const GROWS: f64 = 0.7;
const HEAT: f64 = 0.5;
/// The heart starts it at this many beats a minute, and more than this many add nothing.
const CALM: f64 = 95.0;
const RACING: f64 = 175.0;
/// This tall and up is hard work, and this tall the most of it.
const GIANT: f64 = 3.0;
const HUGE: f64 = 30.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SweatSettings {
    pub enabled: bool,
    /// Empty: found by name.
    pub param: String,
    /// The most, in percent.
    pub most: u8,
    pub heart: bool,
    /// Growing, and being a giant.
    pub grow: bool,
    pub heat: bool,
    /// How close they are.
    pub aroused: bool,
    /// The pace of SPS.
    pub pace: bool,
    /// Their feet are tickled.
    pub tickled: bool,
    /// Switch its Auto Mode off while we do it.
    pub over_auto: bool,
}

impl Default for SweatSettings {
    fn default() -> Self {
        Self { enabled: false, param: String::new(), most: 100, heart: true, grow: false, heat: false, aroused: false, pace: false, tickled: false, over_auto: false }
    }
}

/// What the window shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SweatLive {
    /// The slider on this avatar.
    pub param: Option<String>,
    /// Its own Auto Mode is on, and does it.
    pub auto: bool,
    /// The wearer switched the sweat off in their menu.
    pub hidden: bool,
    /// How much of it is ours, in steps of 5 percent.
    pub pct: u8,
}

#[derive(Debug, Default)]
pub(super) struct Sweat {
    pub live: SweatLive,
    auto: Option<String>,
    shown: Option<String>,
    /// 0 to 1, before the wearer's most.
    wet: f64,
    at: i64,
    sent_at: i64,
    /// The stream wants this much.
    pub push: f64,
}

impl Engine {
    /// The avatar or the settings changed.
    pub(super) fn refresh_sweat(&mut self) {
        let s = &self.integ.settings.sweat;
        let w = &mut self.sweat;
        (w.live.param, w.auto, w.shown) = (None, None, None);
        let Some(a) = self.avatar.as_ref().filter(|_| s.enabled) else { return };
        let find = |want: &str, kind| {
            let p = a.params.get(want).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(want)))?;
            (p.kind == kind && p.access.writable() && !is_reserved(&p.name)).then(|| p.name.clone())
        };
        let own = s.param.trim();
        if own.is_empty() {
            (w.live.param, w.auto, w.shown) = (find(AMOUNT, ParamKind::Float), find(AUTO, ParamKind::Bool), find(SHOWN, ParamKind::Bool));
        } else {
            w.live.param = find(own, ParamKind::Float);
        }
    }

    /// How hard they work now, 0 to 1: the strongest of what is on.
    fn sweats(&self, now: i64) -> f64 {
        self.works(&self.integ.settings.sweat, now).max(self.sweat.push.clamp(0.0, 1.0))
    }

    /// The same without what the stream asks for.
    pub(super) fn works(&self, s: &SweatSettings, now: i64) -> f64 {
        let i = &self.status.integrations;
        let part = |on: bool, v: f64| if on && v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let heart = i.heart_rate.map_or(0.0, |b| (f64::from(b) - CALM) / (RACING - CALM));
        let tall = self.last_tall().map_or(0.0, f64::from);
        let giant = if tall >= GIANT { 0.3 + 0.3 * (tall / GIANT).ln() / (HUGE / GIANT).ln() } else { 0.0 };
        let size = if self.size_grows() { GROWS.max(giant) } else { giant.min(0.6) };
        let close = self.aroused().map_or(self.react.close, f64::from);
        [
            part(s.heart, heart),
            part(s.grow, size),
            part(s.heat && self.kink.heat, HEAT),
            part(s.aroused, close),
            part(s.pace, f64::from(self.sps.pace(now)) / 90.0),
            part(s.tickled, self.tickled()),
        ]
        .into_iter()
        .fold(0.0, f64::max)
    }

    /// Called every ~50 ms. True when the window has something new to show.
    pub(super) fn sweat_tick(&mut self, out: &mut Vec<Action>, now: i64) -> bool {
        let secs = (now - self.sweat.at).clamp(0, 1000) as f64 / 1000.0;
        self.sweat.at = now;
        let (most, over) = (f64::from(self.integ.settings.sweat.most.min(100)) / 100.0, self.integ.settings.sweat.over_auto);
        let on = self.integ.settings.sweat.enabled && !self.safe_mode && self.safety == 0 && !self.preg.more.vrc_safe;
        // What the wearer has it at, also while we hold it off.
        let own = |name: &Option<String>| {
            let (a, n) = (self.avatar.as_ref()?, name.as_ref()?);
            Some(self.holds.owned(a, n).or_else(|| a.values.get(n).copied())?.as_f32() > 0.5)
        };
        let (auto, hidden) = (own(&self.sweat.auto) == Some(true) && !over, own(&self.sweat.shown) == Some(false));
        let ours = on && !auto && !hidden && self.sweat.live.param.is_some();
        let goal = if ours { self.sweats(now) } else { 0.0 };
        let w = &mut self.sweat;
        w.wet = if ours { w.wet + (goal - w.wet).clamp(-secs / DRIES, secs / BUILDS) } else { 0.0 };
        let wet = w.wet * most;
        let live = SweatLive { param: w.live.param.clone(), auto, hidden, pct: (wet * 20.0).round() as u8 * 5 };
        // Against what the window knows: the slider itself changes without us.
        let new = live != self.status.integrations.sweat;
        w.live = live;
        let runs = wet >= 0.01;
        if new {
            self.status.integrations.sweat = self.sweat.live.clone();
        }
        let (param, switch) = (self.sweat.live.param.clone().filter(|_| runs), self.sweat.auto.clone().filter(|_| runs));
        let Some(a) = self.avatar.as_mut() else { return new };
        let back = self.holds.back(Who::Sweat, a, out, |n| Some(n) != param.as_deref() && Some(n) != switch.as_deref());
        if !(0..EVERY).contains(&(now - self.sweat.sent_at)) {
            self.sweat.sent_at = now;
            if let Some(n) = switch {
                self.holds.set(Who::Sweat, a, out, &n, |_| 0.0, now);
            }
            if let Some(n) = param {
                self.holds.set(Who::Sweat, a, out, &n, |own| own.max(wet as f32), now);
            }
        }
        self.tell_server(back);
        new
    }

    /// The bridge closes: the wearer's own amount again.
    pub fn sweat_end(&mut self, out: &mut Vec<Action>) {
        self.sweat.wet = 0.0;
        if let Some(a) = self.avatar.as_mut() {
            self.holds.back(Who::Sweat, a, out, |_| true);
        }
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::Value;
    use ParamKind::{Bool, Float};

    use super::super::tests::{desc_with, ready, AV};
    use super::super::OscOut;
    use super::*;
    use crate::integrations::IntegrationSettings;

    const T0: i64 = 1_790_000_000_000;

    struct R(Engine, i64);

    fn rig(change: impl Fn(&mut SweatSettings)) -> R {
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        s.sweat.enabled = true;
        change(&mut s.sweat);
        e.set_integrations(s);
        e.on_avatar(desc_with(&[(AMOUNT, Float), (AUTO, Bool), (SHOWN, Bool), ("Shiny", Float)]));
        for (n, v) in [(AMOUNT, Value::Float(0.1)), (AUTO, Value::Bool(false)), (SHOWN, Value::Bool(true)), ("Shiny", Value::Float(0.0))] {
            e.on_param(n, v);
        }
        R(e, T0)
    }

    impl R {
        fn run(&mut self, secs: i64) -> Vec<f32> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.1 += 50;
                out.extend(self.0.sps_tick(self.1).0);
            }
            out.into_iter().filter_map(|a| if let Action::Osc(OscOut::Param { name, value }) = a { (name == AMOUNT).then(|| value.as_f32()) } else { None }).collect()
        }

        fn val(&self, name: &str) -> f32 {
            self.0.avatar_value(name).unwrap().as_f32()
        }

        fn heart(&mut self, bpm: u16) {
            self.0.status.integrations.heart_rate = Some(bpm);
        }
    }

    #[test]
    fn builds_up_slowly_and_dries_to_the_wearers_own() {
        let mut r = rig(|s| s.most = 80);
        r.heart(80);
        assert!(r.run(20).is_empty(), "a calm heart");
        r.heart(200);
        let v = r.run(30);
        assert!(v.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.02) && v.iter().all(|v| *v >= 0.1), "{v:?}");
        assert!((0.2..0.35).contains(&r.val(AMOUNT)), "{}", r.val(AMOUNT));
        r.run(90);
        assert_eq!(r.val(AMOUNT), 0.8, "never over their most");
        assert_eq!(r.0.status.integrations.sweat.pct, 80);
        assert!(r.0.in_use(AMOUNT), "viewers can't move it");
        r.heart(60);
        r.run(120);
        assert!((0.3..0.5).contains(&r.val(AMOUNT)));
        r.run(130);
        assert!(r.val(AMOUNT) == 0.1 && !r.0.in_use(AMOUNT));
    }

    #[test]
    fn its_own_auto_mode_and_switch_win() {
        let mut r = rig(|_| ());
        r.heart(200);
        r.0.on_param(AUTO, Value::Bool(true));
        assert!(r.run(30).is_empty() && r.0.status.integrations.sweat.auto);
        r.0.on_param(AUTO, Value::Bool(false));
        assert!(!r.run(30).is_empty());
        r.0.on_param(SHOWN, Value::Bool(false));
        r.run(1);
        assert!(r.val(AMOUNT) == 0.1 && r.0.status.integrations.sweat.hidden);

        // Unless the wearer lets us. It comes on again afterwards.
        let mut r = rig(|s| s.over_auto = true);
        r.0.on_param(AUTO, Value::Bool(true));
        r.run(2);
        assert_eq!(r.val(AUTO), 1.0, "nothing to sweat about");
        r.heart(200);
        r.run(30);
        assert!(r.val(AUTO) == 0.0 && r.val(AMOUNT) > 0.2);
        r.0.on_param(AUTO, Value::Bool(false));
        r.0.set_safe_mode(true);
        r.run(1);
        assert_eq!((r.val(AUTO), r.val(AMOUNT)), (1.0, 0.1));
    }

    #[test]
    fn ends_at_once_with_everything_that_stops_it() {
        let ends: [fn(&mut R); 4] = [
            |r| drop(r.0.set_safe_mode(true)),
            |r| drop(r.0.set_safety(1, true)),
            |r| drop(r.0.set_integrations(IntegrationSettings::default())),
            |r| r.0.sweat_end(&mut Vec::new()),
        ];
        for (n, end) in ends.into_iter().enumerate() {
            let mut r = rig(|_| ());
            r.heart(200);
            r.run(60);
            assert!(r.val(AMOUNT) > 0.5);
            end(&mut r);
            if n < 3 {
                r.run(1);
            }
            assert_eq!(r.val(AMOUNT), 0.1, "{n}");
        }
    }

    #[test]
    fn every_reason_has_its_switch() {
        for n in 0..5 {
            for on in [false, true] {
                let mut r = rig(|s| (s.heart, s.grow, s.heat, s.aroused, s.pace) = (n == 0 && on, n == 1 && on, n == 2 && on, n == 3 && on, false));
                match n {
                    0 => r.heart(170),
                    1 => drop(r.0.on_param(nyamote_protocol::rules::HEIGHT_PARAM, Value::Float(12.0))),
                    2 => {
                        r.run(1);
                        let mut s = r.0.integrations().clone();
                        (s.adult.kink.enabled, s.adult.kink.heat.on) = (true, true);
                        r.0.set_integrations(s);
                        r.0.kink_command(crate::engine::kink::KinkCmd::Heat { on: true });
                    }
                    3 => r.0.react.close = 1.0,
                    // Only the stream, which has no switch here.
                    _ => r.0.sweat.push = if on { 1.0 } else { 0.0 },
                }
                r.run(20);
                assert_eq!(r.val(AMOUNT) > 0.1, on, "{n}");
            }
        }
    }

    #[test]
    fn another_slider_and_another_avatar() {
        let mut r = rig(|s| s.param = "Shiny".into());
        r.heart(200);
        r.run(30);
        assert!(r.val("Shiny") > 0.2 && r.val(AMOUNT) == 0.1);
        r.0.on_avatar_change("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into());
        r.run(1);
        r.0.on_avatar_change(AV.into());
        r.0.on_avatar(desc_with(&[(AMOUNT, Float), ("Shiny", Float)]));
        r.0.on_param("Shiny", Value::Float(0.3));
        r.heart(60);
        r.run(300);
        assert!(r.val("Shiny") < 0.35, "{}", r.val("Shiny"));
    }
}
