//! Footsteps, stomps, hands and mouths at the wearer's feet, and worship. The sensors come from our Unity package and
//! feel anyone's avatar. For feet alone the wearer can let that move a device: each has its own switch, off at first,
//! and works only where a viewer could move it too, below the wearer's maximum. Locks never hear of it.

use std::time::Instant;

use nyamote_protocol::kink::{Feet as FeetSeen, KinkAct, Worship, WorshipNow, MAX_WORSHIP_MIN};
use serde::Serialize;

use super::super::height::Grew;
use super::super::rehearse::Foot;
use super::super::{Action, Engine};
use super::KinkSettings;
use crate::depth::{Zone, ZoneKind};
use crate::feet::{bigger, ratio, weight, Steps, Tread, Under, STOMP, STUCK};
use crate::integrations::vest::{At, VestCmd};
use crate::integrations::xsoverlay::Topic;
use crate::kink::{Felt, StepCfg};
use crate::pregnancy::feet;

const NEAR: &str = "Nyamote/Feet/Near";
const GIANT: &str = "Nyamote/Feet/Giant";
const ON: &str = "Nyamote/Feet/On";
const COCK: &str = "Nyamote/Feet/Cock";
/// At each of the wearer's own feet.
const STEP: [&str; 2] = ["Nyamote/Feet/StepL", "Nyamote/Feet/StepR"];
const REST: [&str; 4] = ["Nyamote/Feet/RubL", "Nyamote/Feet/RubR", "Nyamote/Feet/KissL", "Nyamote/Feet/KissR"];
const JOB: [&str; 2] = ["Nyamote/Feet/JobL", "Nyamote/Feet/JobR"];
/// The wearer's own hands and mouth at someone's feet.
const AT: [&str; 3] = ["Nyamote/Feet/HandL", "Nyamote/Feet/HandR", "Nyamote/Feet/Mouth"];

/// Devices run for this long at most while a foot stays, and then rest.
const RUN: i64 = 30_000;
const RUN_REST: i64 = 10_000;
/// Shocks from feet: one in so long, and so many an hour.
const SHOCK_GAP: i64 = 10_000;
const SHOCK_MOST: usize = 20;
const HOUR: i64 = 3_600_000;
/// The wearer walks: what comes closer is maybe only them, in metres a second and for so long after.
const WALKS: f32 = 0.3;
const WALKED: i64 = 400;
/// Two stomps of the wearer are at least this far apart.
const OWN_GAP: i64 = 3_000;
/// A touch counts after this long, and is over after so long without one.
const TOUCH: i64 = 300;
const LET_GO: i64 = 500;
/// So much of being worshipped makes them grow once.
const PRAISED: i64 = 60_000;
/// Someone's cock in a socket at the feet.
const DEEP: f32 = 0.02;
/// From this share on the reward comes by itself.
const ENOUGH: u8 = 50;
/// The holder has this long to decide.
const DECIDE: i64 = 600_000;

/// For the window.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct FeetLive {
    /// The avatar has the sensors.
    pub found: bool,
    /// Someone stands on them, since then.
    pub under: Option<i64>,
    pub trapped: bool,
    /// Hands or a mouth at their feet, and a foot at a cock.
    pub touched: bool,
    pub job: bool,
    pub worship: Option<WorshipLive>,
    /// The last one, in percent.
    pub done: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorshipLive {
    pub until: i64,
    pub pct: u8,
    /// Right now they are at someone's feet.
    pub now: bool,
}

/// A sensor that has to say yes for a moment, and not forever.
#[derive(Debug, Default)]
struct Touch {
    from: Option<i64>,
    seen: i64,
}

impl Touch {
    fn step(&mut self, on: bool, now: i64) -> bool {
        if on {
            self.from.get_or_insert(now);
            self.seen = now;
        } else if !(0..LET_GO).contains(&(now - self.seen)) {
            self.from = None;
        }
        // Someone who stays that long moves in between, and then it starts again.
        self.from.is_some_and(|f| (TOUCH..5 * STUCK).contains(&(now - f)))
    }
}

#[derive(Debug)]
struct Devotion {
    from: i64,
    until: i64,
    /// Spent at feet, in ms.
    ms: i64,
}

impl Devotion {
    fn pct(&self) -> u8 {
        (self.ms * 100 / (self.until - self.from).max(1)).clamp(0, 100) as u8
    }
}

#[derive(Debug, Default)]
pub(super) struct Feet {
    steps: Steps,
    under: Under,
    /// Only after a second on this avatar: its values come one by one.
    loaded: Option<i64>,
    walked: i64,
    own: Touch,
    own_at: Option<i64>,
    own_on: bool,
    touch: Touch,
    job: Touch,
    at: Touch,
    /// Being worshipped, since the last time it counted.
    praised: i64,
    shocks: Vec<i64>,
    /// Devices run for a foot since then, and rest until then.
    runs: Option<i64>,
    rest: Option<i64>,
    /// The e-stim box runs for a foot.
    estim: bool,
    devotion: Option<Devotion>,
    done: Option<(u8, i64)>,
    ticked: i64,
    pub live: FeetLive,
}

impl Engine {
    fn foot(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.foot_value(n) > 0.5)
    }

    fn foot_value(&self, name: &str) -> f32 {
        let is = self.avatar_value(name).map_or(0.0, |v| v.as_f32());
        let Some((foot, ms)) = self.rehearse_foot() else { return is };
        let says = |names: &[&str]| f32::from(names.contains(&name));
        is.max(match foot {
            // A step of 40 cm in 0.6 s, then 0.4 s still: closer for four steps, and away again.
            Foot::Walk if name == NEAR => {
                let step = |n: i64| 0.3 + 0.13 * [0.0, 1.0, 2.0, 3.0, 4.0, 3.0, 2.0, 1.0][n.rem_euclid(8) as usize];
                let (n, part) = (ms / 1_000, ((ms % 1_000) as f32 / 600.0).min(1.0));
                step(n) + (step(n + 1) - step(n)) * part
            }
            Foot::Stand if name == NEAR => 0.9 + ((ms / 1_000) % 2) as f32 * 0.01,
            Foot::Walk => says(&[GIANT]),
            Foot::Stand => says(&[GIANT, ON]),
            Foot::Rub => says(&[REST[0]]),
            Foot::Job => says(&[COCK]),
            Foot::Kneel => says(&[AT[2]]),
            Foot::Stomp => says(&[STEP[0]]),
        })
    }

    pub(super) fn feet_found(&self) -> bool {
        self.rehearse_foot().is_some() || self.avatar.as_ref().is_some_and(|a| a.values.contains_key(NEAR) && a.values.contains_key(ON))
    }

    /// Another avatar, or VRChat closed: whoever stood there is gone.
    pub(in crate::engine) fn feet_loaded(&mut self) {
        let f = &mut self.kink.feet;
        // The devices end with the next tick, and worship goes on.
        *f = Feet { shocks: std::mem::take(&mut f.shocks), runs: f.runs, rest: f.rest, estim: f.estim, devotion: f.devotion.take(), done: f.done, ticked: f.ticked, live: std::mem::take(&mut f.live), ..Feet::default() };
    }

    /// VRChat closed, and says nothing more about the sensors.
    pub(in crate::engine) fn feet_gone(&mut self) {
        if let Some(a) = self.avatar.as_mut() {
            a.values.retain(|n, _| !n.starts_with("Nyamote/Feet/"));
        }
        self.feet_loaded();
    }

    /// What was made up ends, and nothing of it counts any more.
    pub(in crate::engine) fn feet_end(&mut self) {
        (self.kink.feet.devotion, self.kink.feet.done, self.kink.feet.shocks) = (None, None, Vec::new());
        self.feet_loaded();
    }

    /// Hands, a mouth or a cock at their feet arouse them, where the avatar keeps that.
    pub(in crate::engine) fn feet_arouse(&self) -> bool {
        let l = &self.kink.feet.live;
        self.kink_cfg().is(|k| k.feet.on && k.feet.arousal) && (l.touched || l.job)
    }

    pub(super) fn feet_tick(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, zones: &[Zone], depths: &[[f32; 2]]) {
        let now = self.kink.now;
        let dt = (now - std::mem::replace(&mut self.kink.feet.ticked, now)).clamp(0, 1_000);
        let quiet = self.body_quiet();
        let found = self.feet_found();
        let ready = found && now - *self.kink.feet.loaded.get_or_insert(now) >= 1_000;
        if cfg.is(|c| c.steps.on) && ready && !quiet {
            self.feet_steps(out, &cfg.steps, now);
        } else {
            (self.kink.feet.under, self.kink.feet.steps) = Default::default();
        }
        // A socket with such a name does without our package.
        let socket = zones.iter().zip(depths).any(|(z, d)| z.kind == ZoneKind::Socket && feet(&z.name) && d[1] > DEEP);
        let play = cfg.is(|c| c.feet.on) && !quiet;
        let step = self.foot(&STEP);
        let on = [play && ready && !step && self.foot(&REST), play && (socket || ready && (self.foot(&JOB) || self.foot(&[COCK])))];
        let f = &mut self.kink.feet;
        let (touched, job) = (f.touch.step(on[0], now) && play, f.job.step(on[1], now) && play);
        let at = self.foot(&AT);
        let f = &mut self.kink.feet;
        let at = f.at.step(ready && at, now);
        let size = &mut self.kink.book.size;
        size.feet_ms += if touched { dt } else { 0 };
        size.footjob_ms += if job { dt } else { 0 };
        if touched {
            f.praised += dt;
            if f.praised >= PRAISED {
                f.praised = 0;
                self.grow_for(out, Grew::Worship);
            }
        }
        if (touched || job) && cfg.feet.toys {
            self.feet_toys(out, cfg.feet.power);
        } else if !self.feet_stands() {
            self.feet_rest(out);
        }
        self.worship_tick(out, cfg, at, quiet, dt, now);
        let f = &mut self.kink.feet;
        let live = FeetLive {
            found,
            under: f.under.since(),
            trapped: f.under.trapped(),
            touched,
            job,
            worship: f.devotion.as_ref().map(|d| WorshipLive { until: d.until, pct: d.pct(), now: at }),
            done: f.done.map(|d| d.0),
        };
        if live != f.live {
            // The numbers change with it.
            self.kink.changed |= live.touched != self.kink.feet.live.touched || live.job != self.kink.feet.live.job;
            self.kink.feet.live = live;
            self.kink.shown_at = 0;
        }
    }

    /// A foot stands on them, and that may move something.
    fn feet_stands(&self) -> bool {
        self.kink.feet.under.since().is_some()
    }

    fn feet_steps(&mut self, out: &mut Vec<Action>, cfg: &StepCfg, now: i64) {
        let value = Self::foot_value;
        let speed = value(self, "VelocityMagnitude").abs().max(value(self, "VelocityX").hypot(value(self, "VelocityZ")));
        if speed > WALKS {
            self.kink.feet.walked = now;
        }
        let walks = (0..WALKED).contains(&(now - self.kink.feet.walked));
        let ratio = ratio(self.tall(), self.foot(&[GIANT]));
        let counts = !cfg.bigger || bigger(ratio);
        let near = value(self, NEAR);
        let on = cfg.stomps && counts && self.foot(&[ON]);
        let landed = self.kink.feet.steps.step(near, now);
        let hard = weight(near, ratio);
        if landed && counts && !walks && !self.foot(&[ON]) {
            self.kink.book.size.steps = self.kink.book.size.steps.saturating_add(1);
            self.kink.changed = true;
            self.feet_vest(out, cfg, VestCmd::Press { at: At::Low, level: hard, ms: 250 });
            if cfg.toys && self.kink.buzz.is_none() && self.devices_allowed() && !self.denied() {
                self.kink_run(out, share(cfg.toys_power, hard), Some(Felt::Step), vibes);
            }
            if cfg.estim {
                self.feet_estim(out, share(cfg.estim_power, hard));
            }
            self.feet_shock(out, cfg, hard);
        }
        match self.kink.feet.under.step(on, near, now) {
            Some(Tread::Stomp) => {
                let size = &mut self.kink.book.size;
                size.stomped = size.stomped.saturating_add(1);
                self.kink_news(out, 10, "Stomped", "A foot came down on you.".into());
                self.feet_shock(out, cfg, 100);
                self.kink.changed = true;
            }
            Some(Tread::Trapped) => self.kink_news(out, 10, "Trapped", "You are under a foot.".into()),
            Some(Tread::Off(_)) => self.kink.changed = true,
            None => {}
        }
        if let Some(from) = self.kink.feet.under.since() {
            let size = &mut self.kink.book.size;
            size.trapped_ms = size.trapped_ms.max(now - from);
            if self.feet_runs(now) {
                // One a second, so it ends by itself soon after the foot is gone.
                if (now - from - STOMP).rem_euclid(1_000) < 50 {
                    self.feet_vest(out, cfg, VestCmd::Press { at: At::All, level: hard.max(50), ms: 1_000 });
                    if cfg.estim {
                        self.feet_estim(out, share(cfg.estim_power, 100));
                    }
                }
                if cfg.toys && self.kink.buzz.is_none() && self.devices_allowed() && !self.denied() {
                    self.kink_run(out, cfg.toys_power, Some(Felt::Foot), vibes);
                }
            } else {
                self.feet_off(out);
            }
        }
        // What the wearer does to others. Their size nobody can tell, so they count as usual.
        let own = self.foot(&STEP) && cfg.stomps && (!cfg.bigger || self.rehearse_foot().is_some() || self.tall().is_some_and(|h| bigger(1.0 / crate::feet::ratio(Some(h), false))));
        let f = &mut self.kink.feet;
        let was = std::mem::replace(&mut f.own_on, f.own.step(own, now));
        if f.own_on && !was && !f.own_at.is_some_and(|t| (0..OWN_GAP).contains(&(now - t))) {
            f.own_at = Some(now);
            let size = &mut self.kink.book.size;
            size.stomping = size.stomping.saturating_add(1);
            self.kink.changed = true;
            self.grow_for(out, Grew::Stomp);
        }
    }

    /// While a foot stays, devices run for a while and then rest.
    fn feet_runs(&mut self, now: i64) -> bool {
        let f = &mut self.kink.feet;
        if f.rest.is_some_and(|t| (0..RUN_REST).contains(&(t - now))) {
            return false;
        }
        f.rest = None;
        if now - *f.runs.get_or_insert(now) >= RUN {
            (f.runs, f.rest) = (None, Some(now + RUN_REST - 1));
            return false;
        }
        true
    }

    /// Toys for hands and mouths at the feet.
    fn feet_toys(&mut self, out: &mut Vec<Action>, power: u8) {
        if !self.feet_runs(self.kink.now) {
            return self.feet_off(out);
        }
        if self.kink.buzz.is_none() && self.devices_allowed() && !self.denied() {
            self.kink_run(out, power, Some(Felt::Foot), vibes);
        }
    }

    fn feet_vest(&mut self, out: &mut Vec<Action>, cfg: &StepCfg, cmd: VestCmd) {
        if cfg.vest && self.vest_feels() && self.integ.settings.vest.feels_others() {
            self.felt.pressed = true;
            out.push(Action::Vest(cmd));
        }
    }

    fn feet_estim(&mut self, out: &mut Vec<Action>, power: u8) {
        // Ours goes on, a viewer's stays theirs.
        if self.kink.feet.estim && self.kink.estim.is_some() && self.devices_allowed() {
            self.kink.estim = Some(self.kink.now + 1_100);
            return;
        }
        if self.kink.estim.is_none() && !self.integ.estim_active {
            self.kink_estim(out, power, 1);
            self.kink.feet.estim = self.kink.estim.is_some();
        }
    }

    fn feet_shock(&mut self, out: &mut Vec<Action>, cfg: &StepCfg, hard: u8) {
        let now = self.kink.now;
        let s = &mut self.kink.feet.shocks;
        // Also when the clock was set back.
        s.retain(|t| (0..HOUR).contains(&(now - t)));
        let shocker = cfg.shocker.trim();
        if !cfg.shock || shocker.is_empty() || s.len() >= SHOCK_MOST || s.last().is_some_and(|t| now - t < SHOCK_GAP) {
            return;
        }
        let did = self.on_shock(shocker.to_owned(), cfg.act, share(cfg.power, hard), cfg.ms, Instant::now());
        if did.iter().any(|a| matches!(a, Action::Shock { .. })) {
            self.kink.feet.shocks.push(now);
        }
        out.extend(did);
    }

    /// The foot is gone: so is what it ran.
    fn feet_rest(&mut self, out: &mut Vec<Action>) {
        self.feet_off(out);
        self.kink.feet.runs = None;
    }

    fn feet_off(&mut self, out: &mut Vec<Action>) {
        if self.kink.buzz.as_ref().is_some_and(|b| b.what == Some(Felt::Foot)) {
            self.kink_still(out);
        }
        // A step's own second plays to its end, unless all has to stop.
        if self.kink.estim.is_none() {
            self.kink.feet.estim = false;
        }
        if self.kink.feet.estim && (self.body_quiet() || self.kink.feet.runs.is_some()) {
            self.kink.feet.estim = false;
            self.kink_estim_off(out);
        }
    }

    // ---- worship ----

    pub(super) fn worship_start(&mut self, cfg: &KinkSettings, mins: u8) -> i64 {
        let now = self.kink.now;
        let mins = i64::from(mins.clamp(1, cfg.worship.max_min.clamp(1, MAX_WORSHIP_MIN)));
        self.kink.feet.devotion = Some(Devotion { from: now, until: now + mins * 60_000, ms: 0 });
        self.kink.feet.done = None;
        mins
    }

    /// `judged`: they had all of the time, so it may be decided by itself.
    pub(super) fn worship_over(&mut self, out: &mut Vec<Action>, judged: bool) {
        let Some(d) = self.kink.feet.devotion.take() else { return };
        self.kink.shown_at = 0;
        self.kink.changed = true;
        if !judged {
            return;
        }
        let pct = d.pct();
        let c = self.kink_cfg().clone();
        if c.worship.auto {
            let (deal, what) = if pct >= ENOUGH { (&c.collar.reward, "Your reward") } else { (&c.collar.punish, "Your punishment") };
            self.kink_news(out, 0, "Worship", format!("You did {pct}%. {what}."));
            self.kink_deal(out, deal, true, Instant::now());
        } else {
            self.kink.feet.done = Some((pct, self.kink.now + DECIDE));
            self.kink_news(out, 0, "Worship", format!("Time is up. You did {pct}%."));
        }
    }

    pub(super) fn worship_judged(&mut self) {
        self.kink.feet.done = None;
    }

    fn worship_tick(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, at: bool, quiet: bool, dt: i64, now: i64) {
        if !cfg.is(|c| c.collar.on && c.worship.on) || quiet || !self.devices_allowed() {
            self.worship_over(out, false);
            self.kink.feet.done = None;
            return;
        }
        if self.kink.feet.done.is_some_and(|d| !(0..=DECIDE).contains(&(d.1 - now))) {
            self.kink.feet.done = None;
        }
        let Some(d) = &mut self.kink.feet.devotion else { return };
        if at {
            d.ms += dt;
            self.kink.book.size.worship_ms += dt;
        }
        if now < d.from {
            self.worship_over(out, false);
        } else if now >= d.until {
            self.worship_over(out, true);
        }
    }

    pub(super) fn feet_status(&self, c: &KinkSettings) -> (Option<Worship>, Option<FeetSeen>) {
        let f = &self.kink.feet;
        let worship = (c.collar.on && c.worship.on && (f.live.found || f.devotion.is_some())).then(|| Worship {
            max_min: c.worship.max_min.clamp(1, MAX_WORSHIP_MIN),
            now: f.devotion.as_ref().map(|d| WorshipNow { until: d.until.div_euclid(1000), pct: d.pct() }),
            done: f.done.map(|d| d.0),
        });
        let feet = (c.steps.on && c.steps.show && f.live.found).then_some(FeetSeen { stomped: self.kink.book.size.stomped, trapped: f.under.trapped() });
        (worship, feet)
    }

    /// Which of the holder's buttons it was.
    pub(super) fn worship_act(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, name: &str, act: KinkAct) -> String {
        match act {
            KinkAct::Worship { mins } => {
                let mins = self.worship_start(cfg, mins);
                self.vr(out, Topic::Kinks, 0, "Worship", format!("At their feet for {mins} min."));
                format!("{name} wants worship for {mins} min")
            }
            _ => {
                self.worship_over(out, false);
                format!("{name} ended the worship")
            }
        }
    }
}

fn share(power: u8, hard: u8) -> u8 {
    (u16::from(power.min(100)) * u16::from(hard.min(100))).div_ceil(100) as u8
}

/// Only what vibrates: a squeeze can't follow a step.
fn vibes(function: &str) -> Option<f32> {
    (function == "Vibrate").then_some(1.0)
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::desc_with;
    use super::super::tests::{Rig, TOY};
    use super::*;
    use crate::engine::kink::{Kink, KinkCmd};
    use crate::integrations::coyote::EstimCmd;
    use crate::integrations::{Event, ToySource};
    use crate::kink::Deal;
    use nyamote_protocol::bridge::{EstimLive, ShockAction};
    use nyamote_protocol::kink::Answer;
    use nyamote_protocol::value::{ParamKind, Value};
    use ParamKind::{Bool, Float};

    const SENSORS: &[(&str, ParamKind)] = &[
        (NEAR, Float), (GIANT, Bool), (ON, Bool), (COCK, Bool), (STEP[0], Bool), (STEP[1], Bool), (REST[0], Bool), (REST[2], Bool), (JOB[0], Bool),
        (AT[0], Bool), (AT[2], Bool), ("VelocityMagnitude", Float), ("ZArousal", Float), ("ZisStimulated", Bool), ("OGB/Orf/Steppies/PenOthers", Float),
    ];

    fn rig(change: impl Fn(&mut KinkSettings)) -> Rig {
        let mut r = Rig::new(|k| {
            (k.steps.on, k.steps.bigger, k.feet.on, k.collar.on, k.worship.on) = (true, false, true, true, true);
            change(k);
        });
        r.settings(|s| (s.adult.coyote.enabled, s.adult.coyote.max) = (true, [40, 40]));
        r.e.on_avatar(desc_with(SENSORS));
        r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![super::super::super::integ::vibe(TOY)] }, Instant::now());
        r.run(3);
        r
    }

    /// Every device may be moved by feet.
    fn all(k: &mut KinkSettings) {
        (k.steps.toys, k.steps.vest, k.steps.estim, k.steps.shock) = (true, true, true, true);
        (k.steps.toys_power, k.steps.shocker) = (100, "sh1".into());
        (k.feet.toys, k.feet.power) = (true, 100);
    }

    fn set(r: &mut Rig, name: &str, v: f32) {
        r.e.on_param(name, if v == 0.0 || v == 1.0 && name != NEAR { Value::Bool(v == 1.0) } else { Value::Float(v) });
    }

    /// Someone takes so many steps closer.
    fn walk(r: &mut Rig, steps: i32) -> Vec<Action> {
        let mut out = Vec::new();
        for n in 0..steps {
            for part in 1..=5 {
                r.e.on_param(NEAR, Value::Float(0.3 + 0.12 * (n % 5) as f32 + 0.024 * part as f32));
                out.extend(r.tick());
            }
            out.extend(r.ticks(8));
        }
        out
    }

    fn toys(out: &[Action]) -> Vec<f32> {
        out.iter().filter_map(|a| if let Action::Toy { level, .. } = a { Some(*level) } else { None }).collect()
    }

    fn shocks(out: &[Action]) -> usize {
        out.iter().filter(|a| matches!(a, Action::Shock { .. })).count()
    }

    fn moves(out: &[Action]) -> bool {
        out.iter().any(|a| matches!(a, Action::Toy { .. } | Action::Vest(..) | Action::Shock { .. } | Action::Estim(..)))
    }

    fn book(k: &Kink) -> &crate::kink::SizeStats {
        &k.book.size
    }

    #[test]
    fn steps_count_and_move_nothing_until_they_may() {
        let mut r = rig(|_| ());
        let out = walk(&mut r, 5);
        assert_eq!(book(&r.e.kink).steps, 5);
        assert!(!moves(&out));
        // The wearer walks by themself.
        r.e.on_param("VelocityMagnitude", Value::Float(2.0));
        walk(&mut r, 5);
        assert_eq!(book(&r.e.kink).steps, 5);
        r.e.on_param("VelocityMagnitude", Value::Float(0.0));
        r.run(1);
        // Only someone bigger.
        r.change(|k| k.steps.bigger = true);
        walk(&mut r, 5);
        assert_eq!(book(&r.e.kink).steps, 5);
        set(&mut r, GIANT, 1.0);
        walk(&mut r, 5);
        assert_eq!(book(&r.e.kink).steps, 10);
        r.change(|k| k.steps.on = false);
        walk(&mut r, 5);
        assert_eq!(book(&r.e.kink).steps, 10);
    }

    #[test]
    fn a_step_is_short_on_a_toy_and_below_the_maximum() {
        let mut r = rig(all);
        let out = walk(&mut r, 1);
        let t = toys(&out);
        assert!(t.len() == 2 && t[0] > 0.0 && t[0] <= 0.5 && t[1] == 0.0, "{t:?}");
        assert_eq!(shocks(&out), 1);
        assert!(out.iter().all(|a| !matches!(a, Action::Shock { action, intensity, .. } if *action != ShockAction::Vibrate || *intensity > 30)));
    }

    #[test]
    fn shocks_from_feet_are_rare() {
        let mut r = rig(all);
        let out = walk(&mut r, 20);
        assert_eq!(shocks(&out), 2, "13 seconds");
        let mut n = shocks(&out);
        for _ in 0..60 {
            r.skip(20);
            n += shocks(&walk(&mut r, 1));
        }
        assert_eq!(n, SHOCK_MOST, "an hour");
        r.skip(3_600);
        assert_eq!(shocks(&walk(&mut r, 1)), 1);
    }

    #[test]
    fn a_stomp_runs_the_toys_until_the_foot_lifts() {
        let mut r = rig(all);
        set(&mut r, NEAR, 0.95);
        set(&mut r, ON, 1.0);
        let out = r.run(5);
        assert_eq!(book(&r.e.kink).stomped, 1);
        assert!(r.e.kink.feet.live.trapped && toys(&out).iter().any(|l| *l > 0.0));
        set(&mut r, ON, 0.0);
        let out = r.run(1);
        assert_eq!(toys(&out).last(), Some(&0.0));
        assert!(r.e.integ.toy_levels.is_empty() && !r.e.kink.feet.live.trapped);
        assert!((4_500..5_500).contains(&book(&r.e.kink).trapped_ms));
        assert!(!moves(&r.run(10)));
    }

    fn pause(r: &mut Rig) {
        r.e.show.live.running = true;
        set(r, nyamote_protocol::rules::BREAK, 1.0);
        assert!(r.e.on_break());
    }

    /// Whether the toy runs in each second.
    fn runs(r: &mut Rig, secs: i64) -> Vec<bool> {
        (0..secs)
            .map(|n| {
                // It moves a little, so it isn't stuck.
                r.e.on_param(NEAR, Value::Float(0.9 + (n % 2) as f32 * 0.01));
                r.run(1);
                !r.e.integ.toy_levels.is_empty()
            })
            .collect()
    }

    #[test]
    fn a_foot_that_stays_gives_the_toys_a_rest() {
        let mut r = rig(all);
        set(&mut r, ON, 1.0);
        let on = runs(&mut r, 60);
        assert!(on[2..29].iter().all(|x| *x) && !on[32..39].iter().any(|x| *x) && on[43..60].iter().all(|x| *x), "{on:?}");
        // Then it hangs.
        r.run(61);
        assert!(r.e.integ.toy_levels.is_empty() && r.e.kink.feet.live.under.is_none());
        assert!(!moves(&r.run(120)));
    }

    #[test]
    fn everything_that_stops_devices_stops_feet() {
        let ends: [(&str, fn(&mut Rig)); 8] = [
            ("Safety mode", |r| drop(r.e.set_safe_mode(true))),
            ("the panel lock", |r| set(r, nyamote_protocol::rules::PANEL_LOCK, 1.0)),
            ("a trigger", |r| set(r, "Nyamote/Safety/1", 1.0)),
            ("aftercare", |r| {
                r.change(|k| k.care.on = true);
                r.e.kink_command(KinkCmd::Care { on: true });
            }),
            ("a break", pause),
            ("another avatar", |r| drop(r.e.on_avatar(desc_with(&[("Hat", Bool)])))),
            ("VRChat closed", |r| r.e.set_vrchat(crate::engine::Vrc::NotFound)),
            ("the switch", |r| r.change(|k| k.steps.on = false)),
        ];
        for (what, end) in ends {
            let mut r = rig(all);
            r.e.on_integration(Event::Estim(Some(EstimLive::default())), Instant::now());
            set(&mut r, NEAR, 0.9);
            set(&mut r, ON, 1.0);
            assert!(moves(&r.run(3)) && !r.e.integ.toy_levels.is_empty(), "{what}");
            end(&mut r);
            r.run(1);
            assert!(r.e.integ.toy_levels.is_empty() && !r.e.integ.estim_active && r.e.kink.feet.live.under.is_none(), "{what}");
            let out = r.run(5);
            assert!(!toys(&out).iter().any(|l| *l > 0.0) && shocks(&out) == 0 && !out.iter().any(|a| matches!(a, Action::Estim(EstimCmd::Strength { strength: 1.., .. }))), "{what}");
        }
    }

    #[test]
    fn feet_are_rubbed_and_used() {
        let mut r = rig(|k| (k.feet.toys, k.feet.power) = (true, 100));
        set(&mut r, REST[0], 1.0);
        let out = r.run(4);
        assert!(toys(&out).iter().any(|l| *l > 0.0) && r.e.kink.feet.live.touched);
        assert_eq!(r.val("ZisStimulated"), 0.0, "Z Arousal is off");
        r.settings(|s| s.adult.arousal.enabled = true);
        r.run(1);
        assert_eq!(r.val("ZisStimulated"), 1.0);
        set(&mut r, REST[0], 0.0);
        r.run(1);
        assert!(r.e.integ.toy_levels.is_empty() && r.val("ZisStimulated") == 0.0);
        assert!((4_000..6_500).contains(&book(&r.e.kink).feet_ms), "{}", book(&r.e.kink).feet_ms);
        // Someone they stand on is no foot rub.
        set(&mut r, REST[0], 1.0);
        set(&mut r, STEP[0], 1.0);
        r.run(5);
        assert_eq!(book(&r.e.kink).stomping, 1);
        assert!(book(&r.e.kink).feet_ms < 6_500);
        // A socket by its name does without the package's sensors.
        assert_eq!(book(&r.e.kink).footjob_ms, 0);
        r.e.on_param("OGB/Orf/Steppies/PenOthers", Value::Float(0.5));
        r.run(3);
        assert!(book(&r.e.kink).footjob_ms > 1_500);
    }

    #[test]
    fn worship_counts_and_the_holder_decides() {
        let mut r = rig(|k| (k.worship.max_min, k.collar.reward) = (2, Deal { buzz: 50, ..Deal::default() }));
        let go = KinkAct::Worship { mins: 30 };
        r.act(go, false);
        assert!(r.e.kink.feet.devotion.is_none(), "only the holder");
        r.act(go, true);
        set(&mut r, AT[2], 1.0);
        r.run(30);
        let w = r.e.kink_status().unwrap().worship.unwrap();
        assert!((24..=26).contains(&w.now.unwrap().pct), "{w:?}");
        set(&mut r, AT[2], 0.0);
        let out = r.run(91);
        let w = r.e.kink_status().unwrap().worship.unwrap();
        assert!(w.now.is_none() && (24..=26).contains(&w.done.unwrap()) && toys(&out).is_empty(), "{w:?}");
        assert!((29_000..32_000).contains(&book(&r.e.kink).worship_ms));
        assert!(!toys(&r.act(KinkAct::Reward, true)).is_empty());
        assert_eq!(r.e.kink_status().unwrap().worship.unwrap().done, None);
        r.act(go, true);
        r.run(1);
        r.act(KinkAct::EndWorship, false);
        assert!(r.e.kink.feet.devotion.is_some());
        r.act(KinkAct::EndWorship, true);
        assert!(r.e.kink.feet.devotion.is_none() && r.e.kink.feet.done.is_none(), "stopped is not judged");
        // It ends with who asked for it, and with a break.
        for end in [|r: &mut Rig| drop(r.act(KinkAct::Left, false)), pause] {
            r.run(1);
            r.act(go, true);
            assert!(r.e.kink.feet.devotion.is_some());
            end(&mut r);
            r.run(1);
            assert!(r.e.kink.feet.devotion.is_none());
        }
    }

    #[test]
    fn by_itself_half_is_enough() {
        for (secs, reward) in [(40, true), (20, false)] {
            let mut r = rig(|k| {
                (k.worship.max_min, k.worship.auto) = (1, true);
                k.collar.reward = Deal { buzz: 50, ..Deal::default() };
                k.collar.punish = Deal { shocker: "sh1".into(), ..Deal::default() };
            });
            r.act(KinkAct::Worship { mins: 1 }, true);
            set(&mut r, AT[0], 1.0);
            r.run(secs);
            set(&mut r, AT[0], 0.0);
            let out = r.run(62 - secs);
            assert_eq!((!toys(&out).is_empty(), shocks(&out)), (reward, usize::from(!reward)), "{secs} s");
        }
        // Off by itself: nothing happens.
        let mut r = rig(|k| k.collar.punish = Deal { shocker: "sh1".into(), ..Deal::default() });
        r.act(KinkAct::Worship { mins: 1 }, true);
        assert!(!moves(&r.run(65)));
        assert!(!r.act(KinkAct::Answer { say: Answer::Yes }, true).iter().any(|a| matches!(a, Action::Shock { .. })));
    }

    #[test]
    fn the_right_things_make_them_grow() {
        let mut r = rig(|k| (k.grow.on, k.grow.stomp, k.grow.worship) = (true, 1, 1));
        r.settings(|s| s.height.enabled = true);
        r.e.on_param(crate::engine::HEIGHT_PARAM, Value::Float(1.6));
        r.run(2);
        set(&mut r, STEP[1], 1.0);
        r.run(2);
        assert_eq!(book(&r.e.kink).grown, 1);
        set(&mut r, STEP[1], 0.0);
        set(&mut r, REST[2], 1.0);
        r.run(50);
        assert_eq!(book(&r.e.kink).grown, 1);
        r.run(15);
        assert_eq!(book(&r.e.kink).grown, 2);
    }
}
