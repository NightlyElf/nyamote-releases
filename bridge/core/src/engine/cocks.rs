//! The cocks on the wearer's avatar, each with its own finish: two in at once, in one person or in two, are counted
//! apart. Which ones are on shows in their contacts: see [`Cock::notice`].

use super::sps::Shot;
use super::{Action, Engine};
use crate::depth::{Trace, Zone, ZoneKind, UNMEASURED};
use crate::finish::Finish;
use crate::species::Wear;

/// Of several at once, avatars nearby hear this many apart.
const TELL: usize = 4;
/// More than this many are not followed.
const MOST: usize = 8;
/// It was in someone this long ago at most, for a finish to be in them.
const LATELY: i64 = 30_000;
const IN: f32 = 0.05;
/// Something this close to the base of one cock is close to the others there too; one that feels nothing of it for this
/// long is off.
const CLOSE: f32 = 0.9;
const QUIET_MS: i64 = 1_000;
/// A contact that has not moved for this long is stuck.
const STUCK: i64 = 2_000;

#[derive(Debug, Default)]
pub(super) struct Cock {
    /// As the avatar calls its plug. Empty when none of them is a cock: then this one follows all plugs together.
    pub name: String,
    /// For the stats, and for the tries at getting someone pregnant.
    pub finish: Finish,
    pub sire: Finish,
    /// How deep it is now, by the wearer themself and in someone else.
    pub depth: [f32; 2],
    /// Whether it is on, once something said so.
    pub on: Option<bool>,
    felt: Trace,
    moved_at: i64,
    quiet: i64,
    /// Its size was measured on this avatar.
    sized: bool,
    /// When it was last in someone else.
    out_at: Option<i64>,
}

impl Cock {
    pub fn lately(&self, now: i64) -> bool {
        self.out_at.is_some_and(|t| now - t <= LATELY)
    }

    /// A plug that is off has no contacts: what feels something is on. Newer plugs also measure their size, only while
    /// they are on, so it is nothing, or still what it was built with. With older ones, silence next to another cock that
    /// is touched says it. `close`: what those feel most of each kind.
    fn notice(&mut self, felt: Trace, sized: bool, close: &[f32; 5], dt: i64, now: i64) {
        let feels = felt.felt.iter().flatten().any(|v| *v > 0.0);
        if felt != self.felt {
            (self.felt, self.moved_at) = (felt, now);
        }
        if feels {
            self.quiet = 0;
        }
        self.sized |= felt.size.is_some_and(|s| s > 0.0 && s != UNMEASURED);
        let sized = sized || self.sized;
        self.on = if feels && now - self.moved_at < STUCK {
            Some(true)
        } else if let Some(s) = felt.size.filter(|_| sized) {
            Some(s > 0.0 && s != UNMEASURED)
        } else {
            let silent = felt.felt.iter().zip(close).any(|(mine, other)| *mine == Some(0.0) && *other >= CLOSE);
            self.quiet += if silent && !feels { dt } else { 0 };
            if self.quiet >= QUIET_MS { Some(false) } else { self.on }
        };
    }
}

impl Engine {
    /// Those on the avatar worn now, or last, that can be on. Empty when no plug is a cock.
    pub(super) fn my_cocks(&self) -> Vec<String> {
        let body = self.body();
        self.all_cocks().iter().filter(|n| body.is_none_or(|b| !b.without(n))).take(MOST).cloned().collect()
    }

    /// The avatar or the settings changed. One that stays keeps what was followed so far.
    pub(super) fn refresh_cocks(&mut self) {
        let mut names = self.my_cocks();
        self.sps.follow_cocks(names.iter().cloned().collect());
        if names.is_empty() {
            names.push(String::new());
        }
        let mut old = std::mem::take(&mut self.sps.cocks);
        // The same name on another avatar is another one.
        if let Some(a) = self.avatar.as_ref().filter(|a| a.id != self.sps.cocks_of) {
            self.sps.cocks_of = a.id.clone();
            old.iter_mut().for_each(|c| (c.on, c.felt, c.quiet, c.sized) = (None, Trace::default(), 0, false));
        }
        let kept = |name: String| match old.iter().position(|c| c.name == name) {
            Some(i) => old.swap_remove(i),
            None => Cock { name, ..Cock::default() },
        };
        self.sps.cocks = names.into_iter().map(kept).collect();
    }

    /// Called every ~50 ms, before anything looks for a finish.
    pub(super) fn cocks_watch(&mut self, zones: &[Zone], depths: &[[f32; 2]], now: i64) {
        let mut cocks = std::mem::take(&mut self.sps.cocks);
        self.cocks_on(&mut cocks, zones, now);
        for c in &mut cocks {
            c.depth = [0.0; 2];
            for (z, d) in zones.iter().zip(depths).filter(|(z, _)| z.kind == ZoneKind::Plug) {
                // Without a cock of theirs, the ones they switched off stay out of it.
                if if c.name.is_empty() { !self.all_cocks().contains(&z.name) } else { c.name == z.name } {
                    c.depth = [c.depth[0].max(d[0]), c.depth[1].max(d[1])];
                }
            }
            if c.depth[1] > IN {
                c.out_at = Some(now);
            }
        }
        self.sps.cocks = cocks;
    }

    fn cocks_on(&mut self, cocks: &mut [Cock], zones: &[Zone], now: i64) {
        let dt = (now - std::mem::replace(&mut self.sps.cocks_at, now)).clamp(0, 250);
        let Some(a) = &self.avatar else { return };
        let get = |n: &str| a.values.get(n).map(|v| v.as_f32());
        let most = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => Some(a.max(b)),
            _ => a.or(b),
        };
        let traces: Vec<Trace> = cocks
            .iter()
            .map(|c| {
                let mine = zones.iter().filter(|z| z.kind == ZoneKind::Plug && z.name == c.name).map(|z| z.trace(get));
                mine.fold(Trace::default(), |all, t| Trace { size: most(all.size, t.size), felt: std::array::from_fn(|i| most(all.felt[i], t.felt[i])) })
            })
            .collect();
        // Until one of them was measured, nothing tells the size it was built with from the real one.
        let sized = traces.iter().filter_map(|t| t.size).any(|s| s > 0.0 && s != UNMEASURED);
        for (i, c) in cocks.iter_mut().enumerate() {
            let others = || traces.iter().enumerate().filter(|(n, _)| *n != i);
            let close = std::array::from_fn(|k| others().filter_map(|(_, t)| t.felt[k]).fold(0.0, f32::max));
            c.notice(traces[i], sized, &close, dt, now);
        }
    }

    /// Whether this one is on, as far as the bridge noticed.
    pub(super) fn cock_on(&self, name: &str) -> Option<bool> {
        self.sps.cocks.iter().find(|c| c.name == name)?.on
    }

    /// What each would come now, in the order of `sps.cocks`.
    pub(super) fn shots(&self, now: i64) -> Vec<Shot> {
        let (body, tall, balls) = (self.body(), self.last_tall(), self.balls_now());
        (0..self.sps.cocks.len()).map(|i| self.shot_of(body, tall, balls, i, now)).collect()
    }

    /// Which come when the wearer says so: all that are on. Two count until one turns out to be off. Three or more are
    /// most likely a set to pick from, so then only those that are surely on, or the first that may be.
    pub(super) fn all_at_once(&self) -> Vec<usize> {
        let body = self.body();
        let is = |c: &Cock| if body.is_some_and(|b| b.cocks.get(&c.name) == Some(&Wear::On)) { Some(true) } else { c.on };
        let all: Vec<Option<bool>> = self.sps.cocks.iter().map(is).collect();
        let pick = |fits: &dyn Fn(Option<bool>) -> bool| (0..all.len()).filter(|i| fits(all[*i])).collect::<Vec<_>>();
        let may = pick(&|on| on != Some(false));
        let sure = pick(&|on| on == Some(true));
        match (all.len(), may.len(), sure.len()) {
            // Something is wrong, or nothing is on while they say so anyway: as if nothing was known.
            (1 | 2, 0, _) => (0..all.len()).collect(),
            (_, 0, _) => vec![0],
            (3.., _, 0) => vec![may[0]],
            (3.., ..) => sure,
            _ => may,
        }
    }

    /// These finished just now: count each, and tell everything that goes by it once. False without a session.
    pub(super) fn cocks_came(&mut self, out: &mut Vec<Action>, which: &[usize], now: i64) -> bool {
        let shots = self.shots(now);
        let done: Vec<(usize, Shot)> = which.iter().filter_map(|i| Some((*i, *shots.get(*i)?))).collect();
        let full = self.balls_full(now);
        let Some(eggs) = Some(&done).filter(|d| !d.is_empty()).and_then(|d| self.sps.came(d, now, self.tunes.now())) else { return false };
        // Whoever has them in hears about each: that is a shot of its own, also in one person.
        let mut given: Vec<(f64, u32)> = done.iter().zip(&eggs).filter(|((i, _), _)| self.sps.cocks[*i].lately(now)).map(|((_, s), eggs)| (s.ml, *eggs)).collect();
        // It takes a few seconds to tell each.
        if given.len() > TELL {
            let rest = given.drain(TELL..).fold((0.0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            let last = &mut given[TELL - 1];
            *last = (last.0 + rest.0, last.1 + rest.1);
        }
        self.near_finished(out, &given);
        self.close_came(out);
        self.balls_came(full);
        let ml = done.iter().map(|(_, s)| s.ml).sum();
        self.musk_came(ml, now);
        self.react_came(ml);
        self.arousal_came(out, now);
        self.vore_spent(out);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::sps::CockLive;
    use super::super::tests::{desc_with, ready, AV};
    use super::super::OscOut;
    use crate::engine::body::CockSeen;
    use super::*;
    use crate::integrations::IntegrationSettings;
    use crate::species::Body;
    use nyamote_protocol::tuning::Tuning;
    use nyamote_protocol::value::{ParamKind, Value};
    use ParamKind::{Bool, Float};

    const A: &str = "OGB/Pen/Big/PenOthers";
    const B: &str = "OGB/Pen/Small/PenOthers";

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(more: &[(&str, ParamKind)], change: impl Fn(&mut IntegrationSettings)) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.adult.sps.enabled = true;
            change(&mut s);
            e.set_integrations(s);
            let mut all = vec![(A, Float), (B, Float), ("OGB/Pen/Finger/PenOthers", Float)];
            all.extend(more);
            e.on_avatar(desc_with(&all));
            let mut r = Self { e, now: 1_790_000_000_000 };
            r.run(6);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<Action> {
            (0..secs * 20)
                .flat_map(|_| {
                    self.now += 50;
                    self.e.sps_tick(self.now).0
                })
                .collect()
        }

        fn set(&mut self, name: &str, v: f32) {
            self.e.on_param(name, Value::Float(v));
        }

        /// Thrusts and a hold that count as a finish for these.
        fn finish(&mut self, plugs: &[&str]) -> Vec<Action> {
            let mut out = Vec::new();
            for d in [0.85, 0.3].repeat(16).into_iter().chain([0.85]) {
                for p in plugs {
                    self.set(p, d);
                }
                for _ in 0..5 {
                    self.now += 50;
                    out.extend(self.e.sps_tick(self.now).0);
                }
            }
            out.extend(self.run(4));
            for p in plugs {
                self.set(p, 0.0);
            }
            out.extend(self.run(3));
            out
        }

        /// How often each came, and all together.
        fn came(&self) -> (u32, u32, u32) {
            let v = self.e.sps_view(self.now);
            let of = |n: &str| v.cocks.iter().find(|c| c.0 == n).map_or(0, |c| c.1.total.came);
            (of("Big"), of("Small"), v.total.came)
        }

        fn live(&self) -> Vec<CockLive> {
            self.e.status().integrations.sps.cocks
        }

        fn body(&mut self, change: impl Fn(&mut Body)) {
            let mut s = self.e.integrations().clone();
            change(s.adult.bodies.entry(AV.into()).or_default());
            self.e.set_integrations(s);
            self.run(1);
        }

        fn said(&mut self) -> (bool, Vec<Action>) {
            let mut out = Vec::new();
            let now = self.now;
            (self.e.sps_said(&mut out, now, None), out)
        }
    }

    fn seen(name: &str, set: Option<Wear>, on: Option<bool>) -> CockSeen {
        CockSeen { name: name.into(), set, on }
    }

    fn state(r: &Rig) -> Vec<Option<bool>> {
        r.e.status().integrations.body.cocks.iter().map(|c| c.on).collect()
    }

    /// The newest layout: each plug measures its size while it is on.
    #[test]
    fn a_plug_that_measures_itself_is_on() {
        const SIZE: [&str; 3] = ["OGB/Plug/A/LengthMult1", "OGB/Plug/B/LengthMult1", "OGB/Plug/C/LengthMult1"];
        let mut r = Rig::new(&[], |_| ());
        r.e.on_avatar(desc_with(&[SIZE.map(|n| (n, Float)), ["OGB/Plug/A/TouchSelf", "OGB/Plug/B/TouchSelf", "OGB/Plug/C/TouchSelf"].map(|n| (n, Float))].concat()));
        r.run(1);
        assert_eq!(state(&r), [None; 3], "nothing was said yet");
        let shot = |r: &Rig| r.e.status().integrations.sps.shot.round();
        // None was measured: these are the numbers they were built with.
        SIZE.iter().for_each(|n| r.set(n, UNMEASURED));
        r.run(1);
        assert_eq!((state(&r), shot(&r)), (vec![None; 3], 125.0));
        r.set(SIZE[0], 0.010_01);
        r.set(SIZE[2], 0.010_01);
        r.run(1);
        assert_eq!((state(&r), shot(&r)), (vec![Some(true), Some(false), Some(true)], 250.0));
        // They swap one, at another size.
        r.set(SIZE[0], 0.0);
        r.set(SIZE[1], 0.02);
        r.run(1);
        assert_eq!(state(&r), [Some(false), Some(true), Some(true)]);
        r.set(SIZE[1], 0.0);
        r.run(1);
        assert_eq!((state(&r), shot(&r)), (vec![Some(false), Some(false), Some(true)], 125.0));
        r.set(SIZE[2], 0.0);
        r.run(1);
        assert_eq!(state(&r), [Some(false); 3]);
        // The next avatar starts over.
        r.e.on_avatar(desc_with(&[(A, Float), (B, Float)]));
        r.run(1);
        assert_eq!(state(&r), [None; 2]);
    }

    #[test]
    fn an_older_one_is_off_when_it_feels_nothing_of_what_the_other_does() {
        const TOUCH: [&str; 2] = ["OGB/Pen/Big/TouchSelf", "OGB/Pen/Small/TouchSelf"];
        let mut r = Rig::new(&TOUCH.map(|n| (n, Float)), |_| ());
        TOUCH.iter().for_each(|n| r.set(n, 0.0));
        r.run(5);
        assert_eq!(state(&r), [None; 2], "no hand came by");
        // Near one of them only: the other may just be too far.
        r.set(TOUCH[0], 0.5);
        r.run(5);
        assert_eq!(state(&r), [Some(true), None]);
        r.set(TOUCH[0], 0.95);
        r.run(1);
        r.set(A, 0.8);
        r.run(2);
        assert_eq!(state(&r), [Some(true), Some(false)]);
        assert!(r.said().0);
        assert_eq!(r.came(), (1, 0, 1));
        // They swap: it feels something, and the other one doesn't any more.
        r.set(A, 0.0);
        r.set(TOUCH[0], 0.0);
        r.set(TOUCH[1], 0.95);
        r.run(2);
        assert_eq!(state(&r), [Some(false), Some(true)]);
        // Both feel it.
        r.set(TOUCH[0], 0.92);
        r.run(1);
        assert_eq!(state(&r), [Some(true); 2]);
        // What the wearer says comes first.
        r.set(TOUCH[1], 0.0);
        r.set(TOUCH[0], 0.95);
        r.run(3);
        assert_eq!((state(&r)[1], r.e.all_at_once()), (Some(false), vec![0]));
        r.body(|b| _ = b.cocks.insert("Small".into(), Wear::On));
        assert_eq!(r.e.all_at_once(), [0, 1]);
    }

    fn on(out: &[Action]) -> Vec<&str> {
        out.iter().filter_map(|a| match a { Action::Osc(OscOut::Param { name, value }) if value.as_f32() > 0.5 && name.contains("Shoot") => Some(name.as_str()), _ => None }).collect()
    }

    #[test]
    fn each_finishes_by_itself() {
        let mut r = Rig::new(&[], |_| ());
        assert_eq!(r.e.status().integrations.body.cocks, [seen("Big", None, None), seen("Small", None, None)], "a finger is none");
        r.finish(&[A]);
        assert_eq!(r.came(), (1, 0, 1));
        let l = r.live();
        assert!(l[0].full < 70 && l[1].full == 100, "only that one is emptier: {l:?}");
        // Right after it, the other one counts too.
        r.finish(&[B]);
        assert_eq!(r.came(), (1, 1, 2));
        r.run(60);
        r.finish(&[A, B]);
        assert_eq!(r.came(), (2, 2, 4));
        let v = r.e.sps_view(r.now);
        assert!((v.total.ml - v.cocks.iter().map(|c| c.1.total.ml).sum::<f64>()).abs() < 0.01);
        assert!(v.total.cocks_ms > 5_000, "both were in at once");
        r.finish(&["OGB/Pen/Finger/PenOthers"]);
        assert_eq!(r.came().2, 4);
    }

    #[test]
    fn saying_it_makes_all_of_them_come() {
        let mut r = Rig::new(&[], |_| ());
        assert!(!r.said().0, "nothing is going on");
        r.set(A, 0.8);
        r.run(1);
        assert!(r.said().0);
        assert_eq!(r.came(), (1, 1, 2), "also the one that is in nobody");
        assert!(!r.said().0, "once a minute");
        assert_eq!(r.came(), (1, 1, 2));
        r.run(61);
        r.set(A, 0.0);
        r.finish(&[A]);
        assert_eq!(r.came(), (2, 1, 3));
        // What was counted a moment ago isn't counted again; the other one is.
        assert!(r.said().0);
        assert_eq!(r.came(), (2, 2, 4));
    }

    #[test]
    fn one_they_switched_off_never_comes() {
        let mut r = Rig::new(&[], |_| ());
        let both = r.e.status().integrations.sps.shot;
        r.body(|b| _ = b.cocks.insert("Small".into(), Wear::Off));
        assert_eq!(r.e.status().integrations.body.cocks, [seen("Big", None, None), seen("Small", Some(Wear::Off), None)]);
        assert_eq!((r.live().len(), r.e.status().integrations.sps.shot), (0, both / 2.0), "one needs no list");
        r.finish(&[B]);
        assert_eq!(r.came(), (0, 0, 0));
        r.set(A, 0.8);
        r.run(1);
        assert!(r.said().0);
        assert_eq!(r.came(), (1, 0, 1));
        // With both off, an automatic figure has none.
        r.body(|b| _ = b.cocks.insert("Big".into(), Wear::Off));
        assert!(!r.e.has_cock());
        r.run(61);
        assert!(!r.said().0);
    }

    #[test]
    fn of_a_set_only_the_used_ones_come() {
        let mut r = Rig::new(&[("OGB/Pen/Third/PenOthers", Float)], |_| ());
        let shot = |r: &Rig| r.e.status().integrations.sps.shot.round();
        assert_eq!((r.live().len(), shot(&r)), (3, 125.0));
        r.set(B, 0.8);
        r.run(1);
        assert!(r.said().0);
        assert_eq!(r.came(), (0, 1, 1));
        // One they said is on counts too.
        r.run(61);
        r.body(|b| _ = b.cocks.insert("Big".into(), Wear::On));
        assert!(r.said().0);
        assert_eq!(r.came(), (1, 2, 3));
    }

    #[test]
    fn two_people_only_while_they_move_apart() {
        let mut r = Rig::new(&[], |_| ());
        r.finish(&[A, B]);
        assert_eq!(r.e.sps_view(r.now).total.pair_ms, 0, "together: that may be one person");
        for n in 0..200 {
            r.set(A, if n / 5 % 2 == 0 { 0.9 } else { 0.2 });
            r.set(B, if n / 8 % 2 == 0 { 0.9 } else { 0.2 });
            r.now += 50;
            r.e.sps_tick(r.now);
        }
        let t = r.e.sps_view(r.now).total;
        assert!(t.pair_ms > 2_000 && t.cocks_ms > t.pair_ms, "{} {}", t.pair_ms, t.cocks_ms);
    }

    #[test]
    fn each_has_its_own_effect_where_the_avatar_has_one() {
        let effects = [("Big_Shoot", Bool), ("Big_Drip", Bool), ("Small_Shoot", Bool), ("Small_Drip", Bool)];
        let set = |s: &mut IntegrationSettings| {
            let e = &mut s.adult.sps.effect;
            (e.on, e.auto, e.voice) = (true, true, true);
        };
        let mut r = Rig::new(&effects, set);
        assert_eq!(r.e.status().integrations.sps.effect.as_deref(), Some("Big_Shoot, Small_Shoot"));
        assert_eq!(on(&r.finish(&[B])), ["Small_Shoot"]);
        r.run(60);
        r.set(A, 0.8);
        r.run(1);
        let mut out = Vec::new();
        assert!(r.e.cum_start(&mut out, true, false, None));
        assert_eq!(on(&out), ["Big_Shoot", "Small_Shoot"]);
        // Both end again.
        let ends = r.run(6);
        assert_eq!(ends.iter().filter(|a| matches!(a, Action::Osc(OscOut::Param { name, value }) if name.contains("Shoot") && value.as_f32() < 0.5)).count(), 2);
        // Started from their menu, it is that one.
        r.run(61);
        let was = r.came();
        r.e.on_param("Small_Shoot", Value::Bool(true));
        r.run(1);
        assert_eq!(r.came(), (was.0, was.1 + 1, was.2 + 1));

        // One effect for both of them, as it was: it is for whichever finishes.
        let mut r = Rig::new(&[("Cock_Shoot", Bool), ("Cock_Drip", Bool)], set);
        assert_eq!(on(&r.finish(&[B])), ["Cock_Shoot"]);
        r.run(61);
        r.set(A, 0.8);
        r.run(1);
        let was = r.came();
        r.e.on_param("Cock_Shoot", Value::Bool(true));
        r.run(1);
        assert_eq!(r.came(), (was.0 + 1, was.1 + 1, was.2 + 2), "from the menu: all of them");
    }

    #[test]
    fn each_one_in_someone_is_a_try() {
        let mut r = Rig::new(&[], |s| (s.adult.pregnancy.enabled, s.adult.pregnancy.plan.sire) = (true, true));
        r.e.try_tuning(Some(Tuning { sire: 100, ..Tuning::default() }));
        let tries = |r: &Rig| r.e.preg.book.others.iter().map(|o| usize::from(o.times)).sum::<usize>();
        r.finish(&[A]);
        assert_eq!(tries(&r), 1);
        r.run(61);
        r.set(A, 0.8);
        r.run(1);
        let now = r.now;
        assert!(r.e.sire_said(&mut Vec::new(), now, None));
        assert_eq!(tries(&r), 2, "the other one is in nobody");
        r.run(61);
        r.set(B, 0.8);
        r.run(1);
        let now = r.now;
        assert!(r.e.sire_said(&mut Vec::new(), now, None));
        assert!(!r.e.sire_said(&mut Vec::new(), now, None));
        assert_eq!(tries(&r), 4);
    }

    #[test]
    fn how_empty_each_is_stays_with_the_wearer() {
        let mut r = Rig::new(&[], |_| ());
        r.finish(&[B]);
        let saved = serde_json::to_string(&r.e.sps.book).unwrap();
        let mut n = Rig::new(&[], |_| ());
        n.e.set_sps_book(serde_json::from_str(&saved).unwrap());
        n.now = r.now;
        n.run(1);
        let l = n.live();
        assert!(l[0].full == 100 && l[1].full < 70, "{l:?}");
        // A file from before that: the first one is as they left it.
        let old: crate::spstats::Book = serde_json::from_str(r#"{"reserve":{"left":0.5,"at":1790000000000}}"#).unwrap();
        let mut n = Rig::new(&[], |_| ());
        n.e.set_sps_book(old);
        n.run(1);
        let l = n.live();
        assert!(l[0].full < 60 && l[1].full == 100, "{l:?}");
    }
}
