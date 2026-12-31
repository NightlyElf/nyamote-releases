//! The balls empty when the wearer comes, a step with each rope, and fill up again while they rest. It needs no cum
//! effect. The size the wearer picked is the full one. `vore_move` moves the slider, together with all that swells.

use std::collections::VecDeque;

use rand::Rng;

use super::{Action, Engine};
use crate::shape::Part;
use crate::species::Body;
use crate::spstats::Reserve;

/// Ropes of a full humanoid, at least and at most.
const ROPES: [f64; 2] = [6.0, 10.0];
/// So many always, and never more.
const LEAST: f64 = 2.0;
const MOST: f64 = 24.0;
/// This much of them is left when they come with nothing in there.
const DRY: f64 = 0.35;
/// Seconds between two ropes: the first ones, and the last.
const GAPS: [f64; 2] = [0.6, 1.4];
const GAP: f64 = 0.4;
/// The seconds of a cum effect that change nothing.
const USUAL: f64 = 5.0;
/// One rope makes them smaller within this long, in ms.
const DROP: f64 = 300.0;
/// Several signs within this long are one finish.
const ONCE: i64 = 10_000;
/// What was sent this long ago at most may still come back, and what comes this soon after loading isn't the wearer's.
const ECHO: i64 = 2_000;
const LOADS: i64 = 10_000;
/// While something is only tried out, they are full again after this long.
const TRIED: i64 = 20_000;

/// Coming, right now.
#[derive(Debug)]
struct Run {
    from: f64,
    start: i64,
    /// When each rope leaves, in ms after the start, and what is in there after it.
    ropes: Vec<(f64, f64)>,
}

impl Run {
    fn level(&self, now: i64) -> f64 {
        let ms = (now - self.start) as f64;
        let mut is = self.from;
        for (at, left) in &self.ropes {
            is += (left - is) * ((ms - at) / DROP).clamp(0.0, 1.0);
        }
        is
    }

    fn end(&self) -> i64 {
        self.start + (self.ropes.last().map_or(0.0, |r| r.0) + DROP) as i64
    }

    fn over(&self, now: i64) -> bool {
        now < self.start || now >= self.end()
    }
}

#[derive(Debug, Default)]
pub(super) struct Balls {
    /// They came: how full they were.
    came: Option<f64>,
    run: Option<Run>,
    came_at: Option<i64>,
    now: i64,
    loaded_at: Option<i64>,
    /// What went to the slider lately.
    sent: VecDeque<(i64, f32)>,
    /// Nothing else moves the slider now.
    alone: bool,
    /// The wearer picked another size, and it isn't saved yet.
    picked: bool,
}

/// How many ropes, at least and at most. `much`: by their species. `secs`: how long the cum effect runs.
fn count(full: f64, much: f64, secs: Option<f64>) -> [u32; 2] {
    let more = much.max(0.0).sqrt().clamp(0.5, 3.0) * (DRY + (1.0 - DRY) * full.clamp(0.0, 1.0)) * secs.map_or(1.0, |s| (s / USUAL).clamp(0.5, 2.0));
    let most = secs.map_or(MOST, |s| (s / GAP).floor()).clamp(LEAST, MOST);
    let hi = (ROPES[1] * more).round().clamp(LEAST, most);
    // Where the time is too short for all, it still isn't the same number each time.
    let lo = (ROPES[0] * more).round().clamp(LEAST, (hi * ROPES[0] / ROPES[1]).round().max(LEAST));
    [lo as u32, hi as u32]
}

/// When each of them leaves, and what is left then. The first ones are the biggest and the quickest.
fn plan(n: u32, from: f64, secs: Option<f64>) -> Vec<(f64, f64)> {
    let n = n.max(1);
    let each = secs.map_or((GAPS[0] + GAPS[1]) / 2.0, |s| (s / f64::from(n)).max(GAP));
    let spread = ((GAPS[1] - GAPS[0]) / (GAPS[1] + GAPS[0])).min(1.0 - GAP / each).max(0.0);
    let part = |i: u32| f64::from(i) / f64::from((n - 1).max(1));
    let size = |i: u32| 1.0 - 0.6 * part(i);
    let all: f64 = (0..n).map(size).sum();
    let (mut at, mut out_of) = (0.0, 0.0);
    (0..n)
        .map(|i| {
            out_of += size(i);
            let rope = (at * 1000.0, if i + 1 == n { 0.0 } else { from * (1.0 - out_of / all) });
            at += each * (1.0 + spread * (2.0 * part(i) - 1.0));
            rope
        })
        .collect()
}

impl Engine {
    /// The slider that empties, when the wearer wants that.
    pub(super) fn balls_slider(&self) -> Option<&str> {
        self.found.slider(Part::Balls).filter(|_| self.integ.settings.adult.sps.reacts.empty && self.sps_cock())
    }

    /// The wearer's own size, in percent, for the window.
    pub(super) fn balls_own(&self) -> Option<u8> {
        let own = self.own_size(self.balls_slider()?)?;
        Some(if own.is_finite() { (own.clamp(0.0, 1.0) * 100.0).round() as u8 } else { 0 })
    }

    /// They come now. `full`: how full they were; the first sign of a finish knows it best.
    pub(super) fn balls_came(&mut self, full: f64) {
        self.balls.came.get_or_insert(full);
    }

    /// How full the cocks they have on are together.
    pub(super) fn balls_full(&self, now: i64) -> f64 {
        let shots = self.shots(now);
        let on: Vec<f64> = self.all_at_once().into_iter().filter_map(|i| Some(shots.get(i)?.full)).collect();
        if on.is_empty() { 1.0 } else { on.iter().sum::<f64>() / on.len() as f64 }
    }

    fn balls_level(&self) -> f64 {
        let (b, kept) = (&self.balls, self.sps.book.drained);
        if let Some(run) = &b.run {
            return run.level(b.now).clamp(0.0, 1.0);
        }
        if self.rehearsing() && b.now >= kept.at {
            return (kept.left + (b.now - kept.at) as f64 / TRIED as f64).clamp(0.0, 1.0);
        }
        let sooner = self.kink_more().1.max(1);
        kept.now(b.now, self.integ.settings.adult.sps.recover_min.clamp(5, 600) / sooner, 0.0)
    }

    /// The slider, and how much of the wearer's own size it shows now. None: all of it.
    pub(super) fn balls_share(&self) -> Option<(String, f32)> {
        let name = self.balls_slider().filter(|_| !self.kink.closing)?;
        // Without knowing the wearer's size it could never come back.
        self.own_size(name)?;
        let least = f64::from(self.integ.settings.adult.sps.reacts.empty_size.min(90)) / 100.0;
        let share = least + (1.0 - least) * self.balls_level();
        (share < 0.999).then(|| (name.to_owned(), share as f32))
    }

    /// Something of it goes on, so the slider has to be looked after.
    pub(super) fn balls_move(&self) -> bool {
        self.balls.came.is_some() || self.balls.picked || self.balls_share().is_some()
    }

    /// Called every ~50 ms, before the sliders move.
    pub(super) fn balls_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        self.balls.now = now;
        self.balls.loaded_at.get_or_insert(now);
        self.balls.sent.retain(|s| (0..ECHO).contains(&(now - s.0)));
        let came = self.balls.came.take();
        let stop = self.safe_mode || self.safety != 0 || self.balls_slider().is_none();
        if let Some(end) = self.balls.run.as_ref().filter(|r| stop || r.over(now)).map(Run::end) {
            let left = self.balls_level();
            self.balls.run = None;
            // The PC may have slept since.
            self.sps.book.drained = Reserve { left, at: end.min(now) };
            out.push(Action::SaveSps(Box::new(self.sps.book.clone())));
        }
        let again = self.balls.came_at.is_some_and(|t| (0..ONCE).contains(&(now - t)));
        let Some(full) = came.filter(|_| !stop && !again && self.balls.run.is_none()) else { return };
        let much = self.tune().kind(self.body().map(Body::kind).unwrap_or_default()).much;
        let secs = self.cum_lasts().map(|ms| ms as f64 / 1000.0);
        let [lo, hi] = count(full, much, secs);
        let from = self.balls_level();
        let ropes = plan(rand::thread_rng().gen_range(lo..=hi), from, secs);
        (self.balls.run, self.balls.came_at) = (Some(Run { from, start: now, ropes }), Some(now));
    }

    /// `vore_move` is done: whether only this has the slider, and what it was told.
    pub(super) fn balls_moved(&mut self, alone: bool, sent: Option<f32>) {
        self.balls.alone = alone;
        let now = self.balls.now;
        self.balls.sent.extend(sent.map(|v| (now, v)));
    }

    /// The wearer picked another size, since the last time this was asked.
    pub(super) fn balls_picked(&mut self) -> bool {
        std::mem::take(&mut self.balls.picked)
    }

    /// A parameter from VRChat. The wearer moves the slider while they aren't full: it stays where they put it, and their
    /// full size goes with it.
    pub(super) fn balls_param(&mut self, name: &str, value: f32) {
        let b = &self.balls;
        if !b.alone || !value.is_finite() || self.balls_slider() != Some(name) || b.loaded_at.is_none_or(|t| b.now - t < LOADS) || b.sent.iter().any(|s| (s.1 - value).abs() < 0.02) {
            return;
        }
        let (Some((_, share)), Some(a)) = (self.balls_share(), &self.avatar) else { return };
        let Some(own) = self.vore.book.was.get_mut(&a.id).and_then(|w| w.get_mut(name)) else { return };
        let value = value.clamp(0.0, 1.0);
        if value > share {
            // More than there can be now: then this is full.
            *own = value;
            (self.balls.run, self.sps.book.drained) = (None, Reserve::default());
        } else {
            *own = value / share;
        }
        self.balls.picked = true;
    }

    /// Emptying never makes them bigger than the wearer has them.
    #[cfg(test)]
    pub(super) fn balls_check(&self, out: &[Action]) {
        let share = self.balls_share().map_or(1.0, |s| s.1);
        assert!((0.0..=1.0).contains(&share), "the balls show {share}");
        let (Some(name), Some(a)) = (self.balls_slider(), &self.avatar) else { return };
        let own = self.vore.book.was.get(&a.id).and_then(|w| w.get(name)).copied();
        let Some(own) = own.filter(|_| self.balls.alone && self.holds.top(a, name).is_none()) else { return };
        for x in out {
            if let Action::Osc(super::OscOut::Param { name: n, value }) = x {
                assert!(n != name || value.as_f32() <= own + 0.01, "{n} goes to {value:?}, over the wearer's {own}");
            }
        }
    }

    /// Another avatar, or the same one again.
    pub(super) fn balls_loaded(&mut self) {
        self.balls.loaded_at = None;
        self.balls.sent.clear();
    }

    /// Another book: what went on belongs to the one before.
    pub(super) fn balls_forget(&mut self) {
        (self.balls.came, self.balls.run, self.balls.came_at) = (None, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, ready, AV};
    use super::super::OscOut;
    use super::*;
    use crate::integrations::IntegrationSettings;
    use nyamote_protocol::bridge::VoreKind;
    use nyamote_protocol::value::{ParamKind::{Bool, Float}, Value};

    const PLUG: &str = "OGB/Pen/P/PenOthers";
    const SLIDER: &str = "Cock/BallSize";

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(change: impl Fn(&mut IntegrationSettings)) -> Self {
            Self::with(&[(PLUG, Float), (SLIDER, Float)], change)
        }

        fn with(params: &[(&str, nyamote_protocol::value::ParamKind)], change: impl Fn(&mut IntegrationSettings)) -> Self {
            let mut s = IntegrationSettings::default();
            (s.adult.sps.enabled, s.adult.sps.reacts.empty) = (true, true);
            change(&mut s);
            let mut e = ready();
            e.set_integrations(s);
            e.on_avatar(desc_with(params));
            e.on_param(SLIDER, Value::Float(0.8));
            let mut r = Self { e, now: 1_790_000_000_000 };
            r.run(12.0);
            r.e.on_param(PLUG, Value::Float(0.8));
            r.run(1.0);
            r
        }

        /// What the slider was told.
        fn run(&mut self, secs: f64) -> Vec<f32> {
            (0..(secs * 20.0) as i64)
                .flat_map(|_| {
                    self.now += 50;
                    self.e.sps_tick(self.now).0
                })
                .filter_map(|a| if let Action::Osc(OscOut::Param { name, value }) = a { (name == SLIDER).then(|| value.as_f32()) } else { None })
                .collect()
        }

        fn is(&self) -> f32 {
            self.e.avatar.as_ref().unwrap().values[SLIDER].as_f32()
        }

        fn cum(&mut self) {
            assert!(self.e.sps_said(&mut Vec::new(), self.now, None));
        }

        fn settings(&mut self, f: impl Fn(&mut IntegrationSettings)) {
            let mut s = self.e.integrations().clone();
            f(&mut s);
            self.e.set_integrations(s);
        }

        /// Nobody is with them.
        fn rest(&mut self, mins: i64) {
            self.e.on_param(PLUG, Value::Float(0.0));
            self.now += mins * 60_000;
            self.run(2.0);
        }
    }

    #[test]
    fn they_empty_rope_by_rope_and_fill_up_again() {
        let mut r = Rig::new(|_| {});
        assert!(r.run(5.0).is_empty(), "full: nothing moves");
        r.cum();
        let all = r.run(30.0);
        assert!(all.windows(2).take_while(|w| w[1] > 0.0).all(|w| w[1] <= w[0]), "{all:?}");
        assert!(all.iter().copied().fold(1.0, f32::min) < 0.01 && all.len() >= 6, "{all:?}");
        r.rest(15);
        assert!((0.38..0.43).contains(&r.is()), "half way: {}", r.is());
        assert_eq!(r.e.balls(), Some(0.8), "the amount goes by their own size");
        r.rest(16);
        assert_eq!(r.is(), 0.8);
        assert!(r.e.vore.book.was.is_empty() && r.run(20.0).is_empty(), "and nothing holds it any more");
    }

    #[test]
    fn off_it_stays_and_the_amount_is_the_same() {
        let shots = [false, true].map(|on| {
            let mut r = Rig::new(|s| s.adult.sps.reacts.empty = on);
            r.cum();
            let moved = !r.run(20.0).is_empty();
            assert_eq!(moved, on);
            r.e.shots(r.now)[0].ml
        });
        assert_eq!(shots[0], shots[1]);
    }

    #[test]
    fn how_many_goes_by_how_full_the_species_and_the_effect() {
        assert_eq!(count(1.0, 1.0, None), [6, 10]);
        assert_eq!(count(1.0, 0.6, None), [5, 8]);
        assert_eq!(count(1.0, 4.0, None), [12, 20]);
        assert_eq!(count(1.0, 5.0, None), [13, 22]);
        assert_eq!(count(0.0, 1.0, None), [2, 4]);
        assert_eq!(count(1.0, 1.0, Some(5.0)), [6, 10]);
        assert_eq!(count(1.0, 1.0, Some(10.0)), [12, 20]);
        assert_eq!(count(1.0, 4.0, Some(5.0)), [7, 12], "no room for more, and still not always the same");
        for full in [0.0, 0.3, 1.0, 9.0] {
            for much in [0.0, 0.6, 5.0, 1e9] {
                for secs in [None, Some(0.05), Some(1.0), Some(5.0), Some(27.0), Some(60.0)] {
                    let [lo, hi] = count(full, much, secs);
                    assert!((2..=24).contains(&lo) && lo <= hi && hi <= 24, "{full} {much} {secs:?}: {lo} {hi}");
                    for n in lo..=hi {
                        let p = plan(n, 0.9, secs);
                        assert!(p.len() == n as usize && p[0].0 == 0.0 && p.last().unwrap().1 == 0.0);
                        assert!(p.windows(2).all(|w| w[1].0 - w[0].0 >= 399.0 && w[1].1 < w[0].1), "{p:?}");
                        assert!(secs.is_none_or(|s| s < 0.8 || p.last().unwrap().0 < s * 1000.0), "{secs:?}: {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn they_last_as_long_as_the_effect() {
        let mut r = Rig::with(&[(PLUG, Float), (SLIDER, Float), ("Cock_Shoot", Bool), ("Cock_Stream", Bool)], |s| {
            let c = &mut s.adult.sps.effect;
            (c.on, c.voice, c.secs) = (true, true, 20);
        });
        r.cum();
        assert!(r.e.cum_start(&mut Vec::new(), true, false, None));
        r.run(1.0);
        let last = r.e.balls.run.as_ref().unwrap().ropes.last().unwrap().0;
        assert!((15_000.0..20_000.0).contains(&last), "{last}");
        r.run(15.0);
        assert!(r.is() > 0.0);
        r.run(5.0);
        assert!(r.is() < 0.01);
    }

    #[test]
    fn starting_it_in_the_menu_empties_them() {
        let mut r = Rig::with(&[(PLUG, Float), (SLIDER, Float), ("Cock_Shoot", Bool), ("Cock_Stream", Bool)], |s| s.adult.sps.effect.on = true);
        r.e.on_param("Cock_Shoot", Value::Bool(true));
        r.run(25.0);
        assert!(r.is() < 0.02);
    }

    #[test]
    fn several_signs_are_one_finish() {
        let mut r = Rig::new(|_| {});
        r.cum();
        r.run(1.0);
        let ropes = r.e.balls.run.as_ref().unwrap().ropes.clone();
        r.e.balls_came(1.0);
        r.run(1.0);
        assert_eq!(r.e.balls.run.as_ref().unwrap().ropes, ropes);
        // A later one goes on from where they are.
        r.run(28.0);
        r.rest(10);
        let is = r.is();
        r.e.balls_came(0.5);
        let all = r.run(20.0);
        assert!(all.iter().all(|v| *v <= is + 0.01) && r.is() < 0.02, "{is}: {all:?}");
    }

    #[test]
    fn two_cocks_at_once_are_one_go() {
        let mut r = Rig::with(&[(PLUG, Float), ("OGB/Pen/Q/PenOthers", Float), (SLIDER, Float)], |_| {});
        r.cum();
        r.run(0.1);
        let ropes = r.e.balls.run.as_ref().unwrap().ropes.len();
        assert!((6..=10).contains(&ropes), "{ropes}");
        assert!(r.e.sps.cocks.len() == 2 && r.e.sps.book.now.as_ref().unwrap().sum.came == 2);
    }

    #[test]
    fn another_avatar_is_as_empty() {
        let mut r = Rig::new(|_| {});
        r.cum();
        r.run(25.0);
        let mut other = desc_with(&[(PLUG, Float), ("BallsSize", Float)]);
        other.id = Some("avtr_other".into());
        r.e.on_avatar(other);
        r.e.on_param("BallsSize", Value::Float(1.0));
        r.run(1.0);
        assert!(r.e.avatar.as_ref().unwrap().values["BallsSize"].as_f32() < 0.05);
        // Full again before the first one is back on.
        r.now += 40 * 60_000;
        r.e.on_avatar(desc_with(&[(PLUG, Float), (SLIDER, Float)]));
        r.e.on_param(SLIDER, Value::Float(0.0));
        r.run(1.0);
        assert_eq!(r.is(), 0.8);
    }

    #[test]
    fn some_of_it_can_stay() {
        let mut r = Rig::new(|s| s.adult.sps.reacts.empty_size = 50);
        r.cum();
        r.run(25.0);
        assert!((0.4..0.42).contains(&r.is()), "{}", r.is());
        r.settings(|s| s.adult.sps.reacts.empty = false);
        r.run(1.0);
        assert_eq!(r.is(), 0.8, "off: back at once");
    }

    #[test]
    fn where_the_wearer_puts_it_it_stays() {
        let mut r = Rig::new(|_| {});
        r.cum();
        r.run(25.0);
        r.rest(15);
        let is = r.is();
        // Its own echo is no choice.
        r.e.on_param(SLIDER, Value::Float(is + 0.001));
        r.run(1.0);
        assert!((r.e.balls().unwrap() - 0.8).abs() < 0.001);
        r.run(3.0);
        r.e.on_param(SLIDER, Value::Float(0.2));
        r.run(1.0);
        assert!((r.is() - 0.2).abs() < 0.01 && (0.36..0.42).contains(&r.e.balls().unwrap()), "{} {:?}", r.is(), r.e.balls());
        r.run(3.0);
        // Bigger than they can be now: then that is full.
        r.e.on_param(SLIDER, Value::Float(0.9));
        r.run(5.0);
        assert_eq!((r.is(), r.e.balls()), (0.9, Some(0.9)));
        r.rest(40);
        assert_eq!(r.is(), 0.9);
    }

    #[test]
    fn with_someone_in_there_the_bigger_one_shows() {
        let mut r = Rig::new(|s| {
            (s.adult.vore.enabled, s.adult.vore.cock.on, s.adult.vore.cock.max) = (true, true, 100);
        });
        r.e.on_param(SLIDER, Value::Float(0.4));
        r.run(1.0);
        r.e.vore.book.eat(VoreKind::Cock, "", None, r.now).unwrap();
        r.run(5.0);
        let full = r.is();
        assert!(full > 0.4, "{full}");
        r.cum();
        r.run(25.0);
        assert!(r.is() < full && r.is() > 0.0, "{}", r.is());
        assert!((r.e.balls().unwrap() - 0.4).abs() < 0.001);
        r.rest(40);
        assert!(r.is() >= 0.4 - 0.001);
    }

    #[test]
    fn nothing_to_shrink_and_nothing_to_move() {
        let mut r = Rig::new(|_| {});
        r.e.on_param(SLIDER, Value::Float(0.0));
        r.run(1.0);
        assert_eq!(r.e.balls_own(), Some(0));
        r.cum();
        assert!(r.run(25.0).iter().all(|v| *v == 0.0));
        let mut r = Rig::with(&[(PLUG, Float)], |_| {});
        assert_eq!(r.e.balls_own(), None);
        r.e.balls_came(1.0);
        assert!(r.run(20.0).is_empty() && r.e.balls.run.is_none());
    }

    #[test]
    fn safety_mode_ends_the_ropes() {
        let mut r = Rig::new(|_| {});
        r.cum();
        r.run(1.5);
        r.e.set_safe_mode(true);
        r.run(0.2);
        let is = r.is();
        assert!(is > 0.0);
        let all = r.run(20.0);
        assert!(r.e.balls.run.is_none() && all.iter().all(|v| *v >= is - 0.01), "{is}: {all:?}");
        r.e.balls_came(1.0);
        r.run(1.0);
        assert!(r.e.balls.run.is_none());
    }

    #[test]
    fn closing_and_starting_again() {
        let mut r = Rig::new(|_| {});
        r.cum();
        r.run(25.0);
        assert!(r.is() < 0.02);
        r.e.kink_end();
        let out = r.e.vore_end();
        assert!(r.is() == 0.8 && out.iter().any(|a| matches!(a, Action::SaveVore(b) if b.was.is_empty())));
        // The next time it goes on from there, also with the slider still down after a crash.
        let book = r.e.sps.book.clone();
        let mut n = Rig::new(|_| {});
        n.now = r.now + 60_000;
        n.e.sps.book = book;
        n.e.vore.book.was.entry(AV.into()).or_default().insert(SLIDER.into(), 0.8);
        n.e.on_param(SLIDER, Value::Float(0.0));
        n.run(1.0);
        assert!((0.01..0.1).contains(&n.is()), "{}", n.is());
        n.rest(40);
        assert_eq!(n.is(), 0.8);
    }

    #[test]
    fn viewers_leave_it_alone_until_they_are_full() {
        let mut r = Rig::new(|_| {});
        assert!(!r.e.in_use(SLIDER));
        r.cum();
        r.run(5.0);
        assert!(r.e.in_use(SLIDER));
        r.rest(40);
        assert!(!r.e.in_use(SLIDER));
    }
}
