//! What the wearer's holes take: each time someone finishes inside, once, with how much and in which hole, for the
//! SPS stats. It works without a pregnancy. Where one runs, it decides for the sockets that count for it, by its own
//! rule and its question, so both always say the same.

use super::{Action, Engine};
use crate::depth::{Zone, ZoneKind};
use crate::finish::{Came, Finish, AGAIN, MANY, NEAR_MS};
use crate::close::Swallowed;
use crate::pregnancy::{oral, vaginal, Plan};

/// Someone was in this long ago at most, for one more to be there.
const IN_USE: i64 = 5_000;
/// Kept to be corrected or answered.
const KEEP: usize = 16;

#[derive(Debug, Default)]
struct Hole {
    name: String,
    /// The pregnancy decides about this one.
    preg: bool,
    depth: f32,
    finish: Finish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Counted,
    /// The wearer was asked.
    Waits,
    Refused,
}

/// The last one, to correct it when more becomes known.
#[derive(Debug)]
struct Last {
    at: i64,
    /// When the session it belongs to began.
    start: i64,
    hole: String,
    ml: f64,
    /// Their avatar said how much.
    told: bool,
    state: State,
}

#[derive(Debug, Default)]
pub(super) struct Taken {
    holes: Vec<Hole>,
    /// The last ones, the newest at the end.
    lasts: Vec<Last>,
    /// The pregnancy just counted what their avatar said.
    heard: bool,
}

impl Taken {
    /// The last one, while it is about the same finish.
    fn last(&mut self, now: i64) -> Option<&mut Last> {
        self.lasts.last_mut().filter(|l| (0..AGAIN).contains(&(now - l.at)))
    }

    /// Where one more went right after another: a hole in use that took the fewest so far.
    fn next(&self, now: i64) -> Option<usize> {
        let took = |h: &Hole| self.lasts.iter().filter(|l| l.hole == h.name && (0..AGAIN).contains(&(now - l.at))).count();
        let rank = |h: &(usize, &Hole)| (std::cmp::Reverse(took(h.1)), h.1.finish.last_in(), vaginal(&h.1.name));
        self.holes.iter().enumerate().filter(|h| h.1.finish.near(IN_USE, now)).max_by_key(rank).map(|h| h.0)
    }

    /// Other sockets, or another avatar.
    pub fn forget_holes(&mut self) {
        self.holes.clear();
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Which one most likely took it: where it looks like an ending, else where someone was last, else the deepest.
    /// `preg`: only those the pregnancy decides about, or only the others.
    fn pick(&self, preg: Option<bool>, now: i64) -> Option<usize> {
        let here = |h: &(usize, &Hole)| preg.is_none_or(|p| p == h.1.preg) && h.1.finish.near(NEAR_MS, now);
        let rank = |h: &(usize, &Hole)| (h.1.finish.ended(now), h.1.finish.last_in(), (h.1.depth * 1000.0) as u32, vaginal(&h.1.name));
        self.holes.iter().enumerate().filter(here).max_by_key(rank).map(|h| h.0)
    }
}

impl Engine {
    /// Called every ~50 ms while the stats are on, after the pregnancy had its look.
    pub(super) fn taken_watch(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) {
        let preg = self.preg_decides();
        let sockets = || zones.iter().zip(depths).filter(|(z, _)| z.kind == ZoneKind::Socket);
        if self.taken.holes.is_empty() {
            self.taken.holes = sockets().map(|(z, _)| Hole { name: z.name.clone(), ..Hole::default() }).collect();
        }
        let mut done = false;
        for (i, (z, d)) in sockets().enumerate() {
            let by_preg = preg && self.counts(z);
            let Some(h) = self.taken.holes.get_mut(i) else { break };
            (h.preg, h.depth) = (by_preg, d[1].clamp(0.0, 1.0));
            if h.finish.step(h.depth, &Plan::default(), now) && !by_preg {
                done = true;
            }
        }
        // They want no guessing, and this one may as well be about the hole next to it.
        if preg && self.plan().came == Came::Param && self.taken.holes.iter().any(|h| h.preg && h.finish.near(NEAR_MS, now)) {
            return;
        }
        if let Some(i) = self.taken.pick(Some(false), now).filter(|_| done) {
            let ml = self.some_inside();
            self.taken_in(out, i, ml, false, false, now);
        }
    }

    /// The pregnancy noticed one; `asks`: the wearer has to say so first.
    pub(super) fn taken_by_preg(&mut self, out: &mut Vec<Action>, ml: f64, told: bool, asks: bool, now: i64) {
        if let Some(i) = self.taken.pick(Some(true), now) {
            // Otherwise it was noticed before, and what they said has yet to correct that.
            self.taken.heard = self.taken_in(out, i, ml, told, asks, now) && told;
        }
    }

    /// One more went into a hole that the pregnancy doesn't decide about.
    pub(super) fn taken_elsewhere(&self, now: i64) -> bool {
        self.taken.next(now).is_some_and(|i| !self.taken.holes[i].preg)
    }

    /// False when it was noticed already.
    fn taken_in(&mut self, out: &mut Vec<Action>, hole: usize, ml: f64, told: bool, asks: bool, now: i64) -> bool {
        // One finish, however many holes and ways it was noticed in. Only their avatar can tell that it was two.
        self.taken.holes.iter_mut().for_each(|h| _ = h.finish.said(now));
        if self.taken.last(now).is_some_and(|l| !told || !l.told) {
            return false;
        }
        let on = self.integ.settings.adult.sps.enabled;
        let Some(start) = self.sps.book.now.as_ref().filter(|_| on).map(|n| n.start) else { return false };
        let state = if asks { State::Waits } else { State::Counted };
        let hole = self.taken.holes[hole].name.clone();
        if !asks {
            self.taken_write(out, start, &hole, 1, ml);
        }
        self.taken.lasts.retain(|l| l.state == State::Waits || (0..AGAIN).contains(&(now - l.at)));
        if self.taken.lasts.len() < KEEP {
            self.taken.lasts.push(Last { at: now, start, hole, ml, told, state });
        }
        true
    }

    /// The answer to the question whether someone finished inside, or none came.
    pub(super) fn taken_answer(&mut self, out: &mut Vec<Action>, yes: bool) {
        let mut all = Vec::new();
        for l in self.taken.lasts.iter_mut().filter(|l| l.state == State::Waits) {
            l.state = if yes { State::Counted } else { State::Refused };
            all.push((l.start, l.hole.clone(), l.ml));
        }
        for (start, hole, ml) in all.into_iter().filter(|_| yes) {
            self.taken_write(out, start, &hole, 1, ml);
        }
    }

    /// The avatar of whoever is inside says that they finished, with this much. What was just counted for the same one
    /// gets the right amount; any after that is one more. The pregnancy heard it first.
    pub(super) fn taken_told(&mut self, out: &mut Vec<Action>, ml: f64, now: i64) {
        if std::mem::take(&mut self.taken.heard) || !self.taken.holes.iter().any(|h| h.finish.near(NEAR_MS, now)) {
            return;
        }
        if let Some(l) = self.taken.last(now).filter(|l| !l.told) {
            let more = ml - l.ml;
            (l.ml, l.told) = (ml, true);
            if l.state == State::Counted {
                let (start, hole) = (l.start, l.hole.clone());
                self.taken_write(out, start, &hole, 0, more);
            }
        } else if self.taken.lasts.iter().filter(|l| l.told && (0..AGAIN).contains(&(now - l.at))).count() >= MANY {
            // Said too often to be true.
        } else if let Some(i) = self.taken.next(now).filter(|_| self.taken.last(now).is_some()).or_else(|| self.taken.pick(None, now)) {
            self.taken_in(out, i, ml, true, false, now);
        }
    }

    /// Whether the finish their avatar just told went into the mouth.
    pub(super) fn taken_oral(&self, ml: u16, now: i64) -> bool {
        let is = |l: &Last| l.told && l.state == State::Counted && l.ml == f64::from(ml) && (0..AGAIN).contains(&(now - l.at));
        self.taken.lasts.iter().rev().find(|l| is(l)).is_some_and(|l| oral(&l.hole))
    }

    fn taken_write(&mut self, out: &mut Vec<Action>, start: i64, hole: &str, times: u32, ml: f64) {
        if self.sps.book.inside(start, hole, times, ml) {
            if times > 0 {
                self.musk_inside(hole, ml);
                self.more_came_in(Some(ml));
            }
            if oral(hole) {
                self.close_swallow(Swallowed { cum: ml, ..Swallowed::default() });
            }
            self.sps_changed(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::tuning::Tuning;
    use nyamote_protocol::value::{ParamKind, Value};

    use super::super::tests::{desc_with, ready};
    use super::super::{PregCmd, UiEvent, Vrc};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use crate::pregnancy::Chance;
    use crate::spstats::Sum;

    const T0: i64 = 1_790_000_000_000;
    const PUSSY: &str = "OGB/Orf/Pussy/PenOthers";
    const ASS: &str = "OGB/Orf/Ass/PenOthers";
    const USED: &str = "OGB/Pen/Cock/PenOthers";
    const TOLD: &str = "CameInside";

    struct Rig {
        e: Engine,
        now: i64,
        out: Vec<Action>,
    }

    impl Rig {
        fn new(change: impl Fn(&mut IntegrationSettings)) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.adult.sps.enabled = true;
            let p = &mut s.adult.pregnancy.plan;
            (p.run, p.sps, p.chance) = (true, true, Chance::Always);
            change(&mut s);
            e.set_vrchat(Vrc::Files);
            e.set_integrations(s);
            e.preg_tick(T0);
            let floats = [PUSSY, ASS, USED, "Pregnancy/Stage"].map(|n| (n, ParamKind::Float));
            e.on_avatar(desc_with(&[&floats[..], &[(TOLD, ParamKind::Bool), ("Pregnancy/AppHeartbeat", ParamKind::Bool)]].concat()));
            // One each time, so the numbers say who counted.
            e.try_tuning(Some(Tuning { inside: [50, 50], ..Tuning::default() }));
            let mut r = Self { e, now: T0, out: Vec::new() };
            r.run(11_000);
            r
        }

        fn run(&mut self, ms: i64) {
            for i in 0..ms / 50 {
                self.now += 50;
                self.out.extend(self.e.sps_tick(self.now).0);
                if i % 10 == 0 {
                    self.out.extend(self.e.preg_tick(self.now));
                }
            }
        }

        fn at(&mut self, zones: &[&str], depth: f32, ms: i64) {
            for z in zones {
                self.e.on_param(z, Value::Float(depth));
            }
            self.run(ms);
        }

        /// Thrusts, then deep and still, then out.
        fn ending(&mut self, zones: &[&str]) {
            for _ in 0..12 {
                self.at(zones, 0.9, 400);
                self.at(zones, 0.3, 400);
            }
            self.at(zones, 0.9, 4_000);
            self.at(zones, 0.0, 3_000);
        }

        fn told(&mut self, ml: f64) {
            self.e.preg_told(&mut self.out, ml, String::new());
            let now = self.now;
            self.e.taken_told(&mut self.out, ml, now);
        }

        fn sum(&self) -> Sum {
            self.e.sps_view(self.now).total
        }

        fn wait(&self) -> Option<(u8, f64)> {
            self.e.slot().and_then(|s| s.wait.as_ref()).map(|w| (w.times, w.ml))
        }

        fn hole(&self, name: &str) -> u32 {
            self.e.sps_view(self.now).zones.iter().find(|z| z.name == name).map_or(0, |z| z.total.creampies)
        }

        fn answer(&mut self, yes: bool) {
            let out = self.e.preg_command(PregCmd::Came { yes, mine: false });
            self.out.extend(out);
        }
    }

    fn off(s: &mut IntegrationSettings) {
        s.adult.pregnancy.enabled = false;
    }

    fn on(s: &mut IntegrationSettings) {
        s.adult.pregnancy.enabled = true;
    }

    #[test]
    fn counted_once_in_the_right_hole_with_or_without_a_pregnancy() {
        for change in [off as fn(&mut IntegrationSettings), on] {
            let mut r = Rig::new(change);
            r.at(&[ASS], 0.4, 2_000);
            r.at(&[ASS], 0.0, 1_000);
            r.ending(&[PUSSY]);
            assert_eq!((r.hole("Pussy"), r.hole("Ass"), r.sum().taken), (1, 0, 50.0));
            assert!(r.out.iter().any(|a| matches!(a, Action::SaveSps(b) if b.now.as_ref().is_some_and(|n| n.sum.creampies == 1))));
            r.run(60_000);
            r.ending(&[ASS]);
            assert_eq!((r.hole("Pussy"), r.hole("Ass"), r.sum().creampies), (1, 1, 2));
            assert_eq!(r.sum().came, 0, "that is the wearer's own");
        }
    }

    #[test]
    fn a_plug_that_touches_two_holes_finishes_once() {
        for change in [off as fn(&mut IntegrationSettings), on] {
            let mut r = Rig::new(change);
            r.ending(&[PUSSY, ASS]);
            assert_eq!((r.hole("Pussy"), r.hole("Ass"), r.sum().creampies), (1, 0, 1));
        }
    }

    #[test]
    fn nothing_for_a_visit_a_plug_or_with_the_stats_off() {
        let mut r = Rig::new(off);
        r.at(&[PUSSY], 0.9, 60_000);
        r.at(&[PUSSY], 0.0, 5_000);
        r.ending(&[USED]);
        assert_eq!((r.sum().creampies, r.sum().came), (0, 1), "the wearer in someone");
        r.run(20_000);
        r.told(80.0);
        assert_eq!(r.sum().creampies, 0, "nobody was in just now");
        let mut r = Rig::new(|s| {
            on(s);
            s.adult.sps.enabled = false;
        });
        r.ending(&[PUSSY]);
        assert_eq!((r.wait(), r.sum()), (Some((1, 50.0)), Sum::default()));
    }

    #[test]
    fn what_their_avatar_says_corrects_the_guess_once() {
        for change in [off as fn(&mut IntegrationSettings), on] {
            let mut r = Rig::new(change);
            r.ending(&[PUSSY]);
            r.told(400.0);
            assert_eq!((r.sum().creampies, r.sum().taken, r.sum().fullest), (1, 400.0, 400.0));
            assert!(r.wait().is_none_or(|w| w == (1, 400.0)));
            // Said first, noticed after: still one.
            r.run(60_000);
            r.at(&[PUSSY], 0.8, 1_000);
            r.told(10.0);
            r.ending(&[PUSSY]);
            assert_eq!((r.sum().creampies, r.sum().taken), (2, 410.0));
            assert!(r.wait().is_none_or(|w| w == (2, 410.0)));
        }
    }

    #[test]
    fn two_cocks_in_one_person_are_two_finishes() {
        for change in [off as fn(&mut IntegrationSettings), on] {
            // Both in the pussy, noticed by the bridge and then said by their avatar.
            let mut r = Rig::new(change);
            r.ending(&[PUSSY]);
            r.told(400.0);
            r.run(8_000);
            r.told(100.0);
            assert_eq!((r.hole("Pussy"), r.sum().taken), (2, 500.0));
            assert!(r.wait().is_none_or(|w| w == (2, 500.0)), "two tries: {:?}", r.wait());
            // Said right at once, with nothing noticed yet; the ending that follows is one of these.
            r.run(61_000);
            r.at(&[PUSSY, ASS], 0.8, 1_000);
            r.told(10.0);
            r.told(20.0);
            assert_eq!((r.hole("Pussy"), r.hole("Ass"), r.sum().taken), (3, 1, 530.0), "one in each");
            assert!(r.wait().is_none_or(|w| w == (3, 510.0)), "only one could: {:?}", r.wait());
            r.ending(&[PUSSY]);
            assert_eq!(r.sum().creampies, 4);
            // Not without end.
            r.run(61_000);
            r.at(&[PUSSY], 0.8, 1_000);
            (0..30).for_each(|_| r.told(1.0));
            assert_eq!(r.sum().creampies, 4 + MANY as u32);
        }
        // One answer is about both.
        for yes in [true, false] {
            let mut r = Rig::new(|s| {
                on(s);
                s.adult.pregnancy.plan.came = Came::Ask;
            });
            r.at(&[PUSSY], 0.8, 1_000);
            r.told(400.0);
            r.told(100.0);
            assert_eq!(r.out.iter().filter(|a| matches!(a, Action::Ui(UiEvent::Came))).count(), 1);
            r.answer(yes);
            assert_eq!((r.hole("Pussy"), r.sum().taken, r.wait()), if yes { (2, 500.0, Some((2, 500.0))) } else { (0, 0.0, None) });
        }
    }

    #[test]
    fn a_question_counts_only_with_a_yes() {
        let ask = |s: &mut IntegrationSettings| {
            on(s);
            s.adult.pregnancy.plan.came = Came::Ask;
        };
        for yes in [Some(true), Some(false), None] {
            let mut r = Rig::new(ask);
            r.ending(&[PUSSY]);
            assert_eq!(r.out.iter().filter(|a| matches!(a, Action::Ui(UiEvent::Came))).count(), 1);
            r.told(400.0);
            assert_eq!((r.sum().creampies, r.wait()), (0, None), "not yet");
            match yes {
                Some(y) => r.answer(y),
                None => r.run(31 * 60_000),
            }
            let want = u32::from(yes == Some(true));
            assert_eq!((r.sum().creampies, r.sum().taken), (want, 400.0 * f64::from(want)), "{yes:?}");
            assert_eq!(r.wait(), (want == 1).then_some((1, 400.0)));
            r.run(30_000);
            r.told(700.0);
            r.answer(true);
            assert_eq!(r.sum().creampies, want, "nobody is in any more");
        }
        // Another hole isn't asked about, and nothing is while there is a baby.
        let mut r = Rig::new(ask);
        r.ending(&[ASS]);
        assert_eq!(r.hole("Ass"), 1);
        r.run(60_000);
        r.e.preg_command(PregCmd::Start { week: 5.0 });
        r.ending(&[PUSSY]);
        assert_eq!((r.hole("Pussy"), r.sum().taken), (1, 100.0));
    }

    #[test]
    fn only_the_wearers_own_sign_when_they_want_that() {
        let mut r = Rig::new(|s| {
            on(s);
            (s.adult.pregnancy.plan.came, s.adult.pregnancy.plan.came_param) = (Came::Param, TOLD.into());
        });
        r.ending(&[PUSSY, ASS]);
        assert_eq!((r.sum().creampies, r.wait()), (0, None));
        r.at(&[PUSSY], 0.8, 500);
        r.e.on_param(TOLD, Value::Bool(false));
        r.e.on_param(TOLD, Value::Bool(true));
        assert_eq!((r.hole("Pussy"), r.wait()), (1, Some((1, 50.0))), "right after a guess that went unused");
    }

    #[test]
    fn a_reset_forgets_the_question() {
        let mut r = Rig::new(|s| {
            on(s);
            s.adult.pregnancy.plan.came = Came::Ask;
        });
        r.ending(&[PUSSY]);
        r.e.sps_reset();
        r.answer(true);
        assert_eq!((r.sum(), r.wait().map(|w| w.0)), (Sum::default(), Some(1)));
    }
}
